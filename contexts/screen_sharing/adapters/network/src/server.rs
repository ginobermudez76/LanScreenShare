//! Server-side orchestration of the primary video channel (port 5001).
//!
//! Port of `LanScreenShare.Network.Streaming.TcpStreamServer`:
//! - multi-viewer registry with bounded per-viewer send queues;
//! - session handshake (`PROJECTION_CLAIM` optional → `SESSION_OK` / `ERROR`);
//! - broadcast of `LSS1`/`LSS2` video frames and `LSSP` permission updates;
//! - incoming `LSST` viewer telemetry packets.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use device_trust_domain::handshake::SessionHandshakeMessage;
use device_trust_domain::permissions::EffectiveSessionPermissions;
use network_transport::connection::peer_fingerprint_from_server_stream;
use network_transport::mtls::accept_tls;
use screen_sharing_domain::protocol::{MAGIC_PERMISSIONS, MAX_PAYLOAD_SIZE, VideoHeader};
use screen_sharing_domain::telemetry_packet::{
    StreamTelemetryPacket, TELEMETRY_PACKET_SIZE as TELEMETRY_SIZE,
};
use shared_kernel::ids::{DeviceFingerprint, SessionId};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};

use crate::session_handshake::{
    HandshakeError, server_read_projection_claim, server_send_error, server_send_ok,
};

/// Default TCP port for the primary video channel.
pub const DEFAULT_STREAM_PORT: u16 = 5001;
/// Buffered packets allowed per viewer before dropping a slow viewer.
pub const VIEWER_SEND_BUFFER: usize = 16;

/// Authenticates a connecting viewer and produces its `SESSION_OK` handshake.
pub trait StreamSessionAuthenticator: Send + Sync {
    /// Validates the peer (and optional projection token) and returns the
    /// `SESSION_OK` message or an error reason to send in `ERROR`.
    ///
    /// # Errors
    ///
    /// Returns a human-readable rejection reason to send back in `ERROR`.
    fn authenticate(
        &self,
        peer_fingerprint: &DeviceFingerprint,
        projection_invitation_token: Option<&str>,
    ) -> Result<SessionHandshakeMessage, String>;
}

/// Lifecycle and telemetry events emitted by [`TcpStreamServer`].
#[derive(Clone, Debug, PartialEq)]
pub enum StreamServerEvent {
    /// A viewer completed the session handshake.
    ClientConnected {
        /// Connection identifier.
        client_id: String,
        /// Session identifier.
        session_id: SessionId,
    },
    /// A viewer disconnected or was dropped.
    ClientDisconnected {
        /// Connection identifier.
        client_id: String,
    },
    /// A viewer sent an `LSST` telemetry packet.
    TelemetryReceived {
        /// Connection identifier.
        client_id: String,
        /// Decoded telemetry packet.
        packet: StreamTelemetryPacket,
    },
}

/// Why a viewer connection could not be served.
#[derive(Debug)]
pub enum ServeError {
    /// Session handshake failed or was rejected.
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

struct ViewerContext {
    session_id: SessionId,
    sender: mpsc::Sender<Vec<u8>>,
}

/// Multi-viewer primary video stream server (port 5001).
pub struct TcpStreamServer {
    authenticator: Arc<dyn StreamSessionAuthenticator>,
    events: mpsc::Sender<StreamServerEvent>,
    clients: Arc<Mutex<HashMap<String, ViewerContext>>>,
    next_client_id: AtomicU64,
    require_projection_invitation: AtomicBool,
}

impl TcpStreamServer {
    /// Creates a new stream server.
    pub fn new(
        authenticator: Arc<dyn StreamSessionAuthenticator>,
        events: mpsc::Sender<StreamServerEvent>,
    ) -> Self {
        Self {
            authenticator,
            events,
            clients: Arc::new(Mutex::new(HashMap::new())),
            next_client_id: AtomicU64::new(0),
            require_projection_invitation: AtomicBool::new(false),
        }
    }

    /// Enables or disables requiring a `PROJECTION_CLAIM` frame before `SESSION_OK`.
    pub fn set_require_projection_invitation(&self, required: bool) {
        self.require_projection_invitation
            .store(required, Ordering::SeqCst);
    }

    /// Number of currently connected viewers.
    #[must_use]
    pub fn connected_clients(&self) -> usize {
        self.lock_clients().len()
    }

    /// Accepts mTLS viewer connections on `listener` until `shutdown` signals `true`.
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

    /// Serves one authenticated viewer stream until disconnect.
    ///
    /// # Errors
    ///
    /// Returns [`ServeError::Handshake`] when authentication or framing fails.
    pub async fn serve_connection<S>(
        &self,
        mut stream: S,
        peer_fingerprint: DeviceFingerprint,
    ) -> Result<SessionId, ServeError>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let invitation_token = if self.require_projection_invitation.load(Ordering::SeqCst) {
            let claim = server_read_projection_claim(&mut stream).await?;
            Some(claim.projection_invitation_token)
        } else {
            None
        };

        let handshake = match self
            .authenticator
            .authenticate(&peer_fingerprint, invitation_token.as_deref())
        {
            Ok(message) => {
                server_send_ok(&mut stream, &message).await?;
                message
            }
            Err(reason) => {
                let _ = server_send_error(&mut stream, &reason).await;
                return Err(ServeError::Handshake(HandshakeError::Rejected(reason)));
            }
        };

        let session_id = SessionId::new(handshake.session_id);
        let client_id = format!(
            "viewer-{}",
            self.next_client_id.fetch_add(1, Ordering::SeqCst)
        );
        let (reader, writer) = tokio::io::split(stream);
        let (sender, receiver) = mpsc::channel(VIEWER_SEND_BUFFER);

        self.lock_clients().insert(
            client_id.clone(),
            ViewerContext {
                session_id: session_id.clone(),
                sender,
            },
        );
        let _ = self
            .events
            .send(StreamServerEvent::ClientConnected {
                client_id: client_id.clone(),
                session_id: session_id.clone(),
            })
            .await;

        let writer_task = spawn_writer_task(writer, receiver);
        self.pump_incoming_telemetry(&client_id, reader).await;

        self.lock_clients().remove(&client_id);
        writer_task.abort();
        let _ = self
            .events
            .send(StreamServerEvent::ClientDisconnected { client_id })
            .await;

        Ok(session_id)
    }

    async fn pump_incoming_telemetry<R>(&self, client_id: &str, mut reader: R)
    where
        R: AsyncRead + Unpin,
    {
        let mut buf = [0_u8; TELEMETRY_SIZE];
        while reader.read_exact(&mut buf).await.is_ok() {
            if let Some(packet) = StreamTelemetryPacket::try_parse(&buf)
                && self
                    .events
                    .send(StreamServerEvent::TelemetryReceived {
                        client_id: client_id.to_owned(),
                        packet,
                    })
                    .await
                    .is_err()
            {
                break;
            }
        }
    }

    /// Broadcasts one video frame to every connected viewer, dropping saturated
    /// viewers. Returns the number of viewers that remained deliverable.
    pub fn broadcast_frame(&self, header: &VideoHeader, data: &[u8]) -> usize {
        if data.is_empty() || data.len() > MAX_PAYLOAD_SIZE {
            return self.connected_clients();
        }
        let mut packet =
            Vec::with_capacity(screen_sharing_domain::protocol::HEADER_SIZE + data.len());
        packet.extend_from_slice(&header.serialize());
        packet.extend_from_slice(data);
        self.broadcast_raw(&packet)
    }

    /// Broadcasts an `LSSP` effective-permissions update to all viewers.
    pub fn broadcast_permissions(&self, permissions: EffectiveSessionPermissions) -> usize {
        let packet = encode_permissions_packet(permissions);
        self.broadcast_raw(&packet)
    }

    /// Sends an `LSSP` effective-permissions update to viewers belonging to `session_id`.
    pub fn send_permissions_to_session(
        &self,
        session_id: &SessionId,
        permissions: EffectiveSessionPermissions,
    ) -> usize {
        let packet = encode_permissions_packet(permissions);
        let mut clients = self.lock_clients();
        let mut delivered = 0;
        clients.retain(|_, ctx| {
            if ctx.session_id != *session_id {
                return true;
            }
            if ctx.sender.try_send(packet.clone()).is_ok() {
                delivered += 1;
                true
            } else {
                false
            }
        });
        delivered
    }

    /// Disconnects all viewers attached to `session_id`.
    pub fn terminate_session(&self, session_id: &SessionId) {
        self.lock_clients()
            .retain(|_, ctx| ctx.session_id != *session_id);
    }

    fn broadcast_raw(&self, packet: &[u8]) -> usize {
        let mut clients = self.lock_clients();
        clients.retain(|_, ctx| ctx.sender.try_send(packet.to_vec()).is_ok());
        clients.len()
    }

    fn lock_clients(&self) -> MutexGuard<'_, HashMap<String, ViewerContext>> {
        self.clients.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn encode_permissions_packet(permissions: EffectiveSessionPermissions) -> Vec<u8> {
    let header = VideoHeader {
        magic: MAGIC_PERMISSIONS,
        data_length: 0,
        width: i32::from(permissions.to_bitmask()),
        ..VideoHeader::default()
    };
    header.serialize().to_vec()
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
