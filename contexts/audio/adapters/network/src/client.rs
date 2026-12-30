//! Client-side orchestration of the audio channel (port 5002).
//!
//! Port of `LanScreenShare.Network.Streaming.TcpAudioClient` and
//! `AudioClientConnectionOptions`.

use audio_domain::protocol::CapturedAudioChunk;
use device_trust_domain::channel_attachment::ChannelAttachmentPayload;
use device_trust_domain::token::AttachmentStatus;
use device_trust_network::attachment::{HandshakeError, client_handshake};
use network_transport::connection::{
    ChannelConnectionOptions, ClientTlsStream, connect_tls_with_reconnect,
};
use shared_kernel::channel::ChannelType;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::channel::{AudioChannel, ChannelError};

/// Default TCP port for the audio channel.
pub const DEFAULT_AUDIO_PORT: u16 = 5002;

/// Connection options for [`TcpAudioClient`] (default port 5002).
#[derive(Clone)]
pub struct AudioClientConnectionOptions {
    /// Common mTLS, session/token and backoff configuration.
    pub connection: ChannelConnectionOptions,
}

/// Why [`TcpAudioClient`] could not connect.
#[derive(Debug)]
pub enum AudioClientError {
    /// Missing `session_id` or `attachment_token` in options.
    MissingAttachmentCredentials,
    /// TCP or mTLS connection failure.
    Io(std::io::Error),
    /// LSAT handshake failed.
    Handshake(HandshakeError),
    /// Server rejected attachment with a non-`Success` status.
    Rejected(AttachmentStatus),
}

impl std::fmt::Display for AudioClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingAttachmentCredentials => {
                f.write_str("audio client requires session_id and attachment_token")
            }
            Self::Io(error) => write!(f, "audio client I/O error: {error}"),
            Self::Handshake(error) => write!(f, "{error}"),
            Self::Rejected(status) => write!(f, "audio channel rejected: {status:?}"),
        }
    }
}

impl std::error::Error for AudioClientError {}

impl From<std::io::Error> for AudioClientError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<HandshakeError> for AudioClientError {
    fn from(error: HandshakeError) -> Self {
        Self::Handshake(error)
    }
}

/// Connected audio channel client (port 5002).
pub struct TcpAudioClient<S> {
    channel: AudioChannel<S>,
}

impl TcpAudioClient<ClientTlsStream> {
    /// Connects over mTLS using `options` (including reconnect/backoff) and
    /// attaches `ChannelType::Audio`.
    ///
    /// # Errors
    ///
    /// Returns [`AudioClientError`] on missing credentials, network failure, or
    /// handshake rejection.
    pub async fn connect_mtls(
        options: &AudioClientConnectionOptions,
    ) -> Result<Self, AudioClientError> {
        let session_id = options
            .connection
            .session_id
            .clone()
            .ok_or(AudioClientError::MissingAttachmentCredentials)?;
        let token_id = options
            .connection
            .attachment_token
            .clone()
            .ok_or(AudioClientError::MissingAttachmentCredentials)?;

        let stream = connect_tls_with_reconnect(&options.connection).await?;
        let payload = ChannelAttachmentPayload {
            session_id,
            token_id,
            channel: ChannelType::Audio,
        };
        Self::connect_stream(stream, &payload).await
    }
}

impl<S> TcpAudioClient<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    /// Performs the LSAT handshake on an already-established stream.
    ///
    /// # Errors
    ///
    /// Returns [`AudioClientError`] if the handshake fails or is rejected.
    pub async fn connect_stream(
        mut stream: S,
        payload: &ChannelAttachmentPayload,
    ) -> Result<Self, AudioClientError> {
        let status = client_handshake(&mut stream, payload).await?;
        if status != AttachmentStatus::Success {
            return Err(AudioClientError::Rejected(status));
        }
        Ok(Self {
            channel: AudioChannel::new(stream),
        })
    }

    /// Reads the next audio chunk from the host.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError`] on I/O failure or invalid LSA1 frames.
    pub async fn read_chunk(&mut self) -> Result<CapturedAudioChunk, ChannelError> {
        self.channel.read_chunk().await
    }

    /// Writes an audio chunk to the host (e.g. viewer microphone).
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError`] on I/O failure.
    pub async fn write_chunk(&mut self, chunk: &CapturedAudioChunk) -> Result<(), ChannelError> {
        self.channel.write_chunk(chunk).await
    }
}
