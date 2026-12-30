//! Client-side orchestration of the primary video channel (port 5001).
//!
//! Port of `LanScreenShare.Network.Streaming.TcpStreamClient`.

use device_trust_domain::handshake::SessionHandshakeMessage;
use network_transport::connection::{
    ChannelConnectionOptions, ClientTlsStream, connect_tls_with_reconnect,
};
use screen_sharing_domain::telemetry_packet::StreamTelemetryPacket;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};

use crate::session_handshake::{HandshakeError, client_handshake};
use crate::video_channel::{ChannelError, VideoChannel, VideoChannelEvent};

/// Connection options for [`TcpStreamClient`] (default port 5001).
#[derive(Clone)]
pub struct StreamClientConnectionOptions {
    /// Common mTLS and reconnect/backoff options.
    pub connection: ChannelConnectionOptions,
    /// Optional wireless display projection invitation token to claim.
    pub projection_invitation_token: Option<String>,
}

/// Why [`TcpStreamClient`] failed to connect.
#[derive(Debug)]
pub enum StreamClientError {
    /// TCP or mTLS connection error.
    Io(std::io::Error),
    /// Session handshake error or rejection.
    Handshake(HandshakeError),
}

impl std::fmt::Display for StreamClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "stream client I/O error: {error}"),
            Self::Handshake(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for StreamClientError {}

impl From<std::io::Error> for StreamClientError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<HandshakeError> for StreamClientError {
    fn from(error: HandshakeError) -> Self {
        Self::Handshake(error)
    }
}

/// Viewer-side client on the primary video channel (5001).
pub struct TcpStreamClient<S> {
    channel: VideoChannel<S>,
    handshake: SessionHandshakeMessage,
}

impl TcpStreamClient<ClientTlsStream> {
    /// Connects over mTLS using `options` (honoring reconnect/backoff) and
    /// executes the primary session handshake.
    ///
    /// # Errors
    ///
    /// Returns [`StreamClientError`] on network or handshake failure.
    pub async fn connect_mtls(
        options: &StreamClientConnectionOptions,
    ) -> Result<Self, StreamClientError> {
        let stream = connect_tls_with_reconnect(&options.connection).await?;
        Self::connect_stream(stream, options.projection_invitation_token.as_deref()).await
    }
}

impl<S> TcpStreamClient<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    /// Executes the primary session handshake on an established stream.
    ///
    /// # Errors
    ///
    /// Returns [`StreamClientError::Handshake`] when the host rejects or closes
    /// the connection.
    pub async fn connect_stream(
        mut stream: S,
        projection_invitation_token: Option<&str>,
    ) -> Result<Self, StreamClientError> {
        let handshake = client_handshake(&mut stream, projection_invitation_token).await?;
        Ok(Self {
            channel: VideoChannel::new(stream),
            handshake,
        })
    }

    /// Returns the `SESSION_OK` handshake negotiated with the host.
    #[must_use]
    pub fn handshake(&self) -> &SessionHandshakeMessage {
        &self.handshake
    }

    /// Reads the next video frame, permissions update, or end-of-stream marker.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError`] on I/O failure or malformed frames.
    pub async fn next_event(&mut self) -> Result<VideoChannelEvent, ChannelError> {
        self.channel.next_event().await
    }

    /// Sends a 32-byte `LSST` telemetry packet back to the host.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if writing or flushing fails.
    pub async fn send_telemetry(&mut self, packet: &StreamTelemetryPacket) -> std::io::Result<()> {
        let bytes = packet.serialize();
        let stream = self.channel.stream_mut();
        stream.write_all(&bytes).await?;
        stream.flush().await
    }
}
