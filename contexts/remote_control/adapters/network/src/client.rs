//! Client-side orchestration of the control channel (port 5003).
//!
//! Port of `LanScreenShare.Network.Streaming.TcpControlClient` and
//! `ControlClientConnectionOptions`.

use device_trust_domain::channel_attachment::ChannelAttachmentPayload;
use device_trust_domain::token::AttachmentStatus;
use device_trust_network::attachment::{HandshakeError, client_handshake};
use network_transport::connection::{
    ChannelConnectionOptions, ClientTlsStream, connect_tls_with_reconnect,
};
use remote_control_domain::input::{InputEventType, RemoteInputMessage};
use shared_kernel::channel::ChannelType;
use tokio::io::{AsyncRead, AsyncWrite};
use wireless_display_domain::models::DisplaySessionControlMessage;

use crate::control_channel::{ControlChannel, ControlError, ControlEvent};

/// Connection options for [`TcpControlClient`] (default port 5003).
#[derive(Clone)]
pub struct ControlClientConnectionOptions {
    /// Common mTLS, session/token and backoff configuration.
    pub connection: ChannelConnectionOptions,
}

/// Why [`TcpControlClient`] could not connect.
#[derive(Debug)]
pub enum ControlClientError {
    /// Missing `session_id` or `attachment_token` in options.
    MissingAttachmentCredentials,
    /// TCP or mTLS connection failure.
    Io(std::io::Error),
    /// LSAT handshake failed.
    Handshake(HandshakeError),
    /// Server rejected attachment with a non-`Success` status.
    Rejected(AttachmentStatus),
}

impl std::fmt::Display for ControlClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingAttachmentCredentials => {
                f.write_str("control client requires session_id and attachment_token")
            }
            Self::Io(error) => write!(f, "control client I/O error: {error}"),
            Self::Handshake(error) => write!(f, "{error}"),
            Self::Rejected(status) => write!(f, "control channel rejected: {status:?}"),
        }
    }
}

impl std::error::Error for ControlClientError {}

impl From<std::io::Error> for ControlClientError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<HandshakeError> for ControlClientError {
    fn from(error: HandshakeError) -> Self {
        Self::Handshake(error)
    }
}

/// Connected control channel client (port 5003).
pub struct TcpControlClient<S> {
    channel: ControlChannel<S>,
}

impl TcpControlClient<ClientTlsStream> {
    /// Connects over mTLS using `options` (honoring reconnect/backoff) and
    /// attaches `ChannelType::Control`.
    ///
    /// # Errors
    ///
    /// Returns [`ControlClientError`] on missing credentials, network failure,
    /// or handshake rejection.
    pub async fn connect_mtls(
        options: &ControlClientConnectionOptions,
    ) -> Result<Self, ControlClientError> {
        let session_id = options
            .connection
            .session_id
            .clone()
            .ok_or(ControlClientError::MissingAttachmentCredentials)?;
        let token_id = options
            .connection
            .attachment_token
            .clone()
            .ok_or(ControlClientError::MissingAttachmentCredentials)?;

        let stream = connect_tls_with_reconnect(&options.connection).await?;
        let payload = ChannelAttachmentPayload {
            session_id,
            token_id,
            channel: ChannelType::RemoteControl,
        };
        Self::connect_stream(stream, &payload).await
    }
}

impl<S> TcpControlClient<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    /// Performs the LSAT handshake on an already-established stream.
    ///
    /// # Errors
    ///
    /// Returns [`ControlClientError`] if the handshake fails or is rejected.
    pub async fn connect_stream(
        mut stream: S,
        payload: &ChannelAttachmentPayload,
    ) -> Result<Self, ControlClientError> {
        let status = client_handshake(&mut stream, payload).await?;
        if status != AttachmentStatus::Success {
            return Err(ControlClientError::Rejected(status));
        }
        Ok(Self {
            channel: ControlChannel::new(stream),
        })
    }

    /// Sends one `LSI2` remote input packet.
    ///
    /// # Errors
    ///
    /// Returns [`ControlError`] on I/O or codec failure.
    pub async fn send_input(
        &mut self,
        sequence: u64,
        timestamp: u64,
        input: &RemoteInputMessage,
    ) -> Result<(), ControlError> {
        self.channel.send_input(sequence, timestamp, input).await
    }

    /// Sends an `LSI2` text payload (`ClipboardText` or `SelectSource`).
    ///
    /// # Errors
    ///
    /// Returns [`ControlError`] on invalid length or I/O failure.
    pub async fn send_text_payload(
        &mut self,
        meta: (u64, u64),
        event_type: InputEventType,
        text: &str,
    ) -> Result<(), ControlError> {
        self.channel.send_text_payload(meta, event_type, text).await
    }

    /// Sends one `LSDC` display control packet.
    ///
    /// # Errors
    ///
    /// Returns [`ControlError`] on codec or I/O failure.
    pub async fn send_display_control(
        &mut self,
        sequence: u64,
        timestamp: u64,
        message: &DisplaySessionControlMessage,
    ) -> Result<(), ControlError> {
        self.channel
            .send_display_control(sequence, timestamp, message)
            .await
    }

    /// Reads the next `LSI2` or `LSDC` packet from the host.
    ///
    /// # Errors
    ///
    /// Returns [`ControlError`] on I/O failure or malformed packets.
    pub async fn next_event(&mut self) -> Result<ControlEvent, ControlError> {
        self.channel.next_event().await
    }
}
