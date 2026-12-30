//! Client-side orchestration of the file transfer channel (port 5004).
//!
//! Port of `LanScreenShare.Network.Streaming.TcpFileTransferClient` and
//! `FileTransferClientConnectionOptions`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use device_trust_domain::channel_attachment::ChannelAttachmentPayload;
use device_trust_domain::token::AttachmentStatus;
use device_trust_network::attachment::{HandshakeError, client_handshake};
use network_transport::connection::{
    ChannelConnectionOptions, ClientTlsStream, connect_tls_with_reconnect,
};
use shared_kernel::channel::ChannelType;
use tokio::io::{AsyncRead, AsyncWrite, WriteHalf};
use tokio::sync::mpsc;

use crate::session::{
    FileTransferPeerSession, FileTransferSessionEvent, SessionConfig, SessionError,
};

/// Connection options for [`TcpFileTransferClient`] (default port 5004).
#[derive(Clone)]
pub struct FileTransferClientConnectionOptions {
    /// Common mTLS, session/token and backoff configuration.
    pub connection: ChannelConnectionOptions,
    /// Directory where incoming files are stored.
    pub download_dir: PathBuf,
}

/// Why [`TcpFileTransferClient`] could not connect.
#[derive(Debug)]
pub enum ClientError {
    /// Missing `session_id` or `attachment_token` in options.
    MissingAttachmentCredentials,
    /// TCP or TLS connection failed.
    Io(std::io::Error),
    /// LSAT handshake failed.
    Handshake(HandshakeError),
    /// Server rejected attachment with a non-`Success` status.
    Rejected(AttachmentStatus),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingAttachmentCredentials => {
                f.write_str("file transfer client requires session_id and attachment_token")
            }
            Self::Io(error) => write!(f, "file transfer client I/O error: {error}"),
            Self::Handshake(error) => write!(f, "{error}"),
            Self::Rejected(status) => write!(f, "file transfer channel rejected: {status:?}"),
        }
    }
}

impl std::error::Error for ClientError {}

impl From<std::io::Error> for ClientError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<HandshakeError> for ClientError {
    fn from(error: HandshakeError) -> Self {
        Self::Handshake(error)
    }
}

/// Connected file transfer client running a background receive loop.
pub struct TcpFileTransferClient<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    session: Arc<FileTransferPeerSession<WriteHalf<S>>>,
    reader_task: tokio::task::JoinHandle<()>,
}

impl TcpFileTransferClient<ClientTlsStream> {
    /// Connects over mTLS using `options` (including reconnect/backoff) and
    /// attaches `ChannelType::FileTransfer`.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] on missing credentials, network failure, or
    /// handshake rejection.
    pub async fn connect_mtls(
        options: &FileTransferClientConnectionOptions,
        events: mpsc::Sender<FileTransferSessionEvent>,
    ) -> Result<Self, ClientError> {
        let session_id = options
            .connection
            .session_id
            .clone()
            .ok_or(ClientError::MissingAttachmentCredentials)?;
        let token_id = options
            .connection
            .attachment_token
            .clone()
            .ok_or(ClientError::MissingAttachmentCredentials)?;

        let stream = connect_tls_with_reconnect(&options.connection).await?;
        let payload = ChannelAttachmentPayload {
            session_id,
            token_id,
            channel: ChannelType::FileTransfer,
        };
        Self::connect_stream(stream, &payload, options.download_dir.clone(), events).await
    }
}

impl<S> TcpFileTransferClient<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    /// Performs the LSAT handshake on `stream` and starts the background
    /// incoming packet loop.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the handshake fails or is rejected.
    pub async fn connect_stream(
        mut stream: S,
        payload: &ChannelAttachmentPayload,
        download_dir: PathBuf,
        events: mpsc::Sender<FileTransferSessionEvent>,
    ) -> Result<Self, ClientError> {
        let status = client_handshake(&mut stream, payload).await?;
        if status != AttachmentStatus::Success {
            return Err(ClientError::Rejected(status));
        }

        let (reader, writer) = tokio::io::split(stream);
        let session = Arc::new(FileTransferPeerSession::new(
            writer,
            SessionConfig::new(download_dir),
            events,
        ));
        let reader_session = Arc::clone(&session);
        let reader_task = tokio::spawn(async move {
            let _ = reader_session.run_incoming_loop(reader).await;
        });

        Ok(Self {
            session,
            reader_task,
        })
    }

    /// Streams `file_path` to the peer in 64 KiB chunks.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] on local file I/O or channel write failures.
    pub async fn send_file(
        &self,
        transfer_id: &str,
        file_path: &Path,
    ) -> Result<bool, SessionError> {
        self.session.send_file(transfer_id, file_path).await
    }

    /// Stops the background reader task and closes the client session.
    pub fn disconnect(self) {
        self.reader_task.abort();
    }
}

impl<S> Drop for TcpFileTransferClient<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    fn drop(&mut self) {
        self.reader_task.abort();
    }
}
