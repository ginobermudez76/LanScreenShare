//! Server-side orchestration of the control channel (port 5003).
//!
//! Port of `LanScreenShare.Network.Streaming.TcpControlServer`:
//! - validates `ChannelType::Control` via `server_handshake` (LSAT);
//! - dispatches incoming `LSI2` input/clipboard/source-switch and `LSDC` display control packets;
//! - broadcasts `LSDC` display control messages to connected peers.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use device_trust_network::attachment::{
    ChannelAttachmentAuthority, HandshakeError, server_handshake,
};
use network_transport::connection::peer_fingerprint_from_server_stream;
use network_transport::mtls::accept_tls;
use remote_control_domain::input::RemoteInputMessage;
use shared_kernel::channel::ChannelType;
use shared_kernel::ids::{DeviceFingerprint, SessionId};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};
use wireless_display_domain::control_packet::{LsdcError, encode_packet};
use wireless_display_domain::models::DisplaySessionControlMessage;

use crate::control_channel::{ControlChannel, ControlEvent};

/// Default TCP port for the remote control channel.
pub const DEFAULT_CONTROL_PORT: u16 = 5003;
/// Buffered outbound control packets per connected peer.
pub const CONTROL_SEND_BUFFER: usize = 32;

/// Events emitted by [`TcpControlServer`].
#[derive(Clone, Debug, PartialEq)]
pub enum ControlServerEvent {
    /// A control peer attached successfully.
    ClientConnected {
        /// Connection identifier.
        client_id: String,
        /// Session identifier.
        session_id: SessionId,
    },
    /// A control peer disconnected.
    ClientDisconnected {
        /// Connection identifier.
        client_id: String,
    },
    /// Remote input event (`LSI2`).
    Input {
        /// Connection identifier.
        client_id: String,
        /// Session identifier.
        session_id: SessionId,
        /// Decoded input message.
        input: RemoteInputMessage,
    },
    /// Clipboard text received from a peer (`LSI2`).
    ClipboardText {
        /// Connection identifier.
        client_id: String,
        /// Session identifier.
        session_id: SessionId,
        /// UTF-8 clipboard text.
        text: String,
    },
    /// Capture source switch request (`LSI2`).
    SelectSource {
        /// Connection identifier.
        client_id: String,
        /// Session identifier.
        session_id: SessionId,
        /// Requested capture source identifier.
        source_id: String,
    },
    /// Wireless display control message (`LSDC`).
    DisplayControl {
        /// Connection identifier.
        client_id: String,
        /// Session identifier.
        session_id: SessionId,
        /// Decoded display control message.
        message: DisplaySessionControlMessage,
    },
}

/// Why a control connection could not be served.
#[derive(Debug)]
pub enum ServeError {
    /// The LSAT attachment handshake failed.
    Handshake(HandshakeError),
}

impl std::fmt::Display for ServeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Handshake(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ServeError {}

impl From<HandshakeError> for ServeError {
    fn from(error: HandshakeError) -> Self {
        Self::Handshake(error)
    }
}

struct ControlClientContext {
    session_id: SessionId,
    sender: mpsc::Sender<Vec<u8>>,
}

/// Multi-client control channel server (port 5003).
pub struct TcpControlServer {
    authority: Arc<dyn ChannelAttachmentAuthority>,
    events: mpsc::Sender<ControlServerEvent>,
    clients: Arc<Mutex<HashMap<String, ControlClientContext>>>,
    next_client_id: AtomicU64,
    allow_display_control: AtomicBool,
}

impl TcpControlServer {
    /// Creates a new control server.
    pub fn new(
        authority: Arc<dyn ChannelAttachmentAuthority>,
        events: mpsc::Sender<ControlServerEvent>,
    ) -> Self {
        Self {
            authority,
            events,
            clients: Arc::new(Mutex::new(HashMap::new())),
            next_client_id: AtomicU64::new(0),
            allow_display_control: AtomicBool::new(false),
        }
    }

    /// Enables or disables dispatching `LSDC` display control messages.
    pub fn set_allow_display_control(&self, allow: bool) {
        self.allow_display_control.store(allow, Ordering::SeqCst);
    }

    /// Number of currently attached control peers.
    #[must_use]
    pub fn connected_clients(&self) -> usize {
        self.lock_clients().len()
    }

    /// Accepts mTLS control connections on `listener` until `shutdown` signals `true`.
    pub async fn run_mtls_listener(
        self: &Arc<Self>,
        listener: TcpListener,
        tls_config: Arc<rustls::ServerConfig>,
        mut shutdown: watch::Receiver<bool>,
    ) {
        loop {
            let accept_result = tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        break;
                    }
                    continue;
                }
                result = accept_tls(&listener, Arc::clone(&tls_config)) => result,
            };

            let Ok((stream, _addr)) = accept_result else {
                continue;
            };
            let Some(fingerprint) = peer_fingerprint_from_server_stream(&stream) else {
                continue;
            };
            let server = Arc::clone(self);
            tokio::spawn(async move {
                let _ = server.serve_connection(stream, fingerprint).await;
            });
        }
    }

    /// Serves one authenticated stream: validates `ChannelType::Control` via
    /// `server_handshake`, then pumps `LSI2` and `LSDC` events until EOF.
    ///
    /// # Errors
    ///
    /// Returns [`ServeError::Handshake`] when attachment fails.
    pub async fn serve_connection<S>(
        &self,
        mut stream: S,
        peer_fingerprint: DeviceFingerprint,
    ) -> Result<SessionId, ServeError>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let session_id = server_handshake(
            &mut stream,
            ChannelType::RemoteControl,
            &peer_fingerprint,
            self.authority.as_ref(),
        )
        .await?;

        let client_id = format!(
            "ctrl-client-{}",
            self.next_client_id.fetch_add(1, Ordering::SeqCst)
        );
        let (reader, writer) = tokio::io::split(stream);
        let (sender, receiver) = mpsc::channel(CONTROL_SEND_BUFFER);

        self.lock_clients().insert(
            client_id.clone(),
            ControlClientContext {
                session_id: session_id.clone(),
                sender,
            },
        );
        let _ = self
            .events
            .send(ControlServerEvent::ClientConnected {
                client_id: client_id.clone(),
                session_id: session_id.clone(),
            })
            .await;

        let writer_task = spawn_writer_task(writer, receiver);
        self.pump_control_events(&client_id, &session_id, reader)
            .await;

        self.lock_clients().remove(&client_id);
        writer_task.abort();
        let _ = self
            .events
            .send(ControlServerEvent::ClientDisconnected { client_id })
            .await;

        Ok(session_id)
    }

    async fn pump_control_events<R>(&self, client_id: &str, session_id: &SessionId, reader: R)
    where
        R: AsyncRead + Unpin,
    {
        let mut channel = ControlChannel::new(reader);
        while let Ok(event) = channel.next_event().await {
            let server_event = match event {
                ControlEvent::Input(input) => Some(ControlServerEvent::Input {
                    client_id: client_id.to_owned(),
                    session_id: session_id.clone(),
                    input,
                }),
                ControlEvent::ClipboardText(text) => Some(ControlServerEvent::ClipboardText {
                    client_id: client_id.to_owned(),
                    session_id: session_id.clone(),
                    text,
                }),
                ControlEvent::SelectSource(source_id) => Some(ControlServerEvent::SelectSource {
                    client_id: client_id.to_owned(),
                    session_id: session_id.clone(),
                    source_id,
                }),
                ControlEvent::DisplayControl(message) => {
                    if self.allow_display_control.load(Ordering::SeqCst) {
                        Some(ControlServerEvent::DisplayControl {
                            client_id: client_id.to_owned(),
                            session_id: session_id.clone(),
                            message,
                        })
                    } else {
                        None
                    }
                }
            };

            if let Some(ev) = server_event
                && self.events.send(ev).await.is_err()
            {
                break;
            }
        }
    }

    /// Broadcasts an `LSDC` display control message to every attached peer.
    ///
    /// # Errors
    ///
    /// Returns [`LsdcError`] if the message cannot be encoded.
    pub fn broadcast_display_control(
        &self,
        sequence: u64,
        timestamp: u64,
        message: &DisplaySessionControlMessage,
    ) -> Result<usize, LsdcError> {
        let packet = encode_packet(sequence, timestamp, message)?;
        let mut clients = self.lock_clients();
        clients.retain(|_, ctx| ctx.sender.try_send(packet.clone()).is_ok());
        Ok(clients.len())
    }

    /// Disconnects every control peer attached to `session_id`.
    pub fn terminate_session(&self, session_id: &SessionId) {
        self.lock_clients()
            .retain(|_, ctx| ctx.session_id != *session_id);
    }

    fn lock_clients(&self) -> MutexGuard<'_, HashMap<String, ControlClientContext>> {
        self.clients.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn spawn_writer_task<W>(
    mut writer: W,
    mut receiver: mpsc::Receiver<Vec<u8>>,
) -> tokio::task::JoinHandle<()>
where
    W: AsyncWrite + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        while let Some(packet) = receiver.recv().await {
            if writer.write_all(&packet).await.is_err() {
                break;
            }
            let _ = writer.flush().await;
        }
    })
}
