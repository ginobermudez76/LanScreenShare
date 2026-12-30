//! Server-side orchestration of the file transfer channel (port 5004).
//!
//! Port of `LanScreenShare.Network.Streaming.TcpFileTransferServer`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use device_trust_network::attachment::{
    ChannelAttachmentAuthority, HandshakeError, server_handshake,
};
use network_transport::connection::peer_fingerprint_from_server_stream;
use network_transport::mtls::accept_tls;
use shared_kernel::channel::ChannelType;
use shared_kernel::ids::{DeviceFingerprint, SessionId};
use tokio::io::{AsyncRead, AsyncWrite, WriteHalf};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};

use crate::session::{
    AllowAllTransfers, FileTransferAuthorizer, FileTransferPeerSession, FileTransferSessionEvent,
    SessionConfig, SessionError,
};

/// Default TCP port for the file transfer channel.
pub const DEFAULT_FILE_TRANSFER_PORT: u16 = 5004;

/// Events emitted by [`TcpFileTransferServer`].
#[derive(Clone, Debug, PartialEq)]
pub enum FileTransferServerEvent {
    /// A peer attached successfully.
    ClientConnected {
        /// Connection identifier.
        client_id: String,
        /// Session identifier.
        session_id: SessionId,
    },
    /// A peer disconnected.
    ClientDisconnected {
        /// Connection identifier.
        client_id: String,
    },
    /// Session-level transfer progress, completion or error.
    Transfer {
        /// Connection identifier.
        client_id: String,
        /// Underlying transfer event.
        event: FileTransferSessionEvent,
    },
}

/// Why a connection could not be served.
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

struct RegisteredClient {
    session_id: SessionId,
    cancel_tx: watch::Sender<bool>,
}

/// Multi-client file transfer server (port 5004).
pub struct TcpFileTransferServer {
    authority: Arc<dyn ChannelAttachmentAuthority>,
    authorizer: Arc<dyn FileTransferAuthorizer>,
    download_dir: PathBuf,
    events: mpsc::Sender<FileTransferServerEvent>,
    clients: Arc<Mutex<HashMap<String, RegisteredClient>>>,
    next_client_id: AtomicU64,
}

impl TcpFileTransferServer {
    /// Creates a server saving inbound files into `download_dir`.
    pub fn new(
        authority: Arc<dyn ChannelAttachmentAuthority>,
        download_dir: PathBuf,
        events: mpsc::Sender<FileTransferServerEvent>,
    ) -> Self {
        Self {
            authority,
            authorizer: Arc::new(AllowAllTransfers),
            download_dir,
            events,
            clients: Arc::new(Mutex::new(HashMap::new())),
            next_client_id: AtomicU64::new(0),
        }
    }

    /// Installs a custom authorization policy checked on every incoming offer.
    #[must_use]
    pub fn with_authorizer(mut self, authorizer: Arc<dyn FileTransferAuthorizer>) -> Self {
        self.authorizer = authorizer;
        self
    }

    /// Number of currently attached clients.
    #[must_use]
    pub fn connected_clients(&self) -> usize {
        self.lock_clients().len()
    }

    /// Accepts mTLS connections on `listener` until `shutdown` signals `true`.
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

    /// Serves one authenticated stream: validates `ChannelType::FileTransfer`
    /// via `LSAT` and runs the disk-backed [`FileTransferPeerSession`] loop.
    ///
    /// # Errors
    ///
    /// Returns [`ServeError::Handshake`] when the attachment handshake fails.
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
            ChannelType::FileTransfer,
            &peer_fingerprint,
            self.authority.as_ref(),
        )
        .await?;

        let client_id = format!(
            "ft-client-{}",
            self.next_client_id.fetch_add(1, Ordering::SeqCst)
        );
        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        self.lock_clients().insert(
            client_id.clone(),
            RegisteredClient {
                session_id: session_id.clone(),
                cancel_tx,
            },
        );
        let _ = self
            .events
            .send(FileTransferServerEvent::ClientConnected {
                client_id: client_id.clone(),
                session_id: session_id.clone(),
            })
            .await;

        let (reader, writer) = tokio::io::split(stream);
        let (session_tx, session_rx) = mpsc::channel(32);
        let forwarder = spawn_event_forwarder(client_id.clone(), session_rx, self.events.clone());

        let mut config = SessionConfig::new(self.download_dir.clone());
        config.authorizer = Arc::clone(&self.authorizer);
        let session = FileTransferPeerSession::new(writer, config, session_tx);

        tokio::select! {
            _ = session.run_incoming_loop(reader) => {}
            _ = cancel_rx.changed() => {}
        }

        drop(session);
        let _ = forwarder.await;
        self.lock_clients().remove(&client_id);
        let _ = self
            .events
            .send(FileTransferServerEvent::ClientDisconnected { client_id })
            .await;

        Ok(session_id)
    }

    /// Sends a file on an already-established server-side session helper.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] if local I/O or channel writes fail.
    pub async fn send_file_on_session<S>(
        session: &FileTransferPeerSession<WriteHalf<S>>,
        transfer_id: &str,
        file_path: &Path,
    ) -> Result<bool, SessionError>
    where
        S: AsyncWrite + Unpin + Send + 'static,
    {
        session.send_file(transfer_id, file_path).await
    }

    /// Disconnects all clients attached to `session_id`.
    pub fn terminate_session(&self, session_id: &SessionId) {
        let mut clients = self.lock_clients();
        clients.retain(|_, client| {
            if client.session_id == *session_id {
                let _ = client.cancel_tx.send(true);
                false
            } else {
                true
            }
        });
    }

    fn lock_clients(&self) -> MutexGuard<'_, HashMap<String, RegisteredClient>> {
        self.clients.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn spawn_event_forwarder(
    client_id: String,
    mut rx: mpsc::Receiver<FileTransferSessionEvent>,
    tx: mpsc::Sender<FileTransferServerEvent>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(event) = rx.recv().await {
            if tx
                .send(FileTransferServerEvent::Transfer {
                    client_id: client_id.clone(),
                    event,
                })
                .await
                .is_err()
            {
                break;
            }
        }
    })
}
