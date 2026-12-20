//! `DisplaySignalingMessage` exchange over an async stream.
//!
//! Port of `DisplaySignalingServer`/`DisplaySignalingClient` message I/O:
//! length-prefixed JSON frames (see `network_transport::async_json_frame`).

use network_transport::async_json_frame::{AsyncFrameError, read_json_frame, write_json_frame};
use tokio::io::{AsyncRead, AsyncWrite};
use wireless_display_domain::signaling::{DisplaySignalingMessage, MAX_PAYLOAD_BYTES};

/// Why a signaling message could not be read or written.
#[derive(Debug)]
pub enum ChannelError {
    /// Framing failed.
    Frame(AsyncFrameError),
    /// The JSON payload is not a valid signaling message.
    Json(serde_json::Error),
}

impl std::fmt::Display for ChannelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Frame(error) => write!(f, "signaling frame error: {error}"),
            Self::Json(error) => write!(f, "invalid signaling JSON: {error}"),
        }
    }
}

impl std::error::Error for ChannelError {}

impl From<AsyncFrameError> for ChannelError {
    fn from(error: AsyncFrameError) -> Self {
        Self::Frame(error)
    }
}

impl From<serde_json::Error> for ChannelError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// Signaling channel over any async stream (TLS on port 5005).
pub struct DisplaySignalingChannel<S> {
    stream: S,
}

impl<S> DisplaySignalingChannel<S> {
    /// Wraps an established stream.
    pub fn new(stream: S) -> Self {
        Self { stream }
    }

    /// Returns the underlying stream.
    pub fn into_inner(self) -> S {
        self.stream
    }
}

impl<S> DisplaySignalingChannel<S>
where
    S: AsyncRead + Unpin,
{
    /// Reads the next signaling message.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError`] on I/O failure, an invalid frame or
    /// malformed JSON.
    pub async fn next_message(&mut self) -> Result<DisplaySignalingMessage, ChannelError> {
        let payload = read_json_frame(&mut self.stream, MAX_PAYLOAD_BYTES).await?;
        serde_json::from_slice(&payload).map_err(ChannelError::Json)
    }
}

impl<S> DisplaySignalingChannel<S>
where
    S: AsyncWrite + Unpin,
{
    /// Writes a signaling message.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError`] on I/O failure or when the message exceeds
    /// the 16 KiB frame limit.
    pub async fn send(&mut self, message: &DisplaySignalingMessage) -> Result<(), ChannelError> {
        let json = serde_json::to_vec(message)?;
        write_json_frame(&mut self.stream, &json, MAX_PAYLOAD_BYTES).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use network_transport::json_frame;
    use tokio::io::{AsyncWriteExt, duplex};
    use wireless_display_domain::mode::VirtualDisplayMode;
    use wireless_display_domain::signaling::message_type;

    use super::*;

    #[tokio::test]
    async fn messages_round_trip() {
        let (stream_a, stream_b) = duplex(64 * 1024);
        let mut sender = DisplaySignalingChannel::new(stream_a);
        let mut receiver = DisplaySignalingChannel::new(stream_b);

        let message = DisplaySignalingMessage {
            message_type: message_type::PROJECTION_INVITE.to_owned(),
            session_id: "s-1".to_owned(),
            invitation_token: "token".to_owned(),
            selected_mode: Some(VirtualDisplayMode::default()),
            ..DisplaySignalingMessage::default()
        };
        sender.send(&message).await.unwrap();
        assert_eq!(receiver.next_message().await.unwrap(), message);
    }

    #[tokio::test]
    async fn oversized_message_is_rejected_on_send() {
        let (stream_a, _stream_b) = duplex(1024);
        let mut sender = DisplaySignalingChannel::new(stream_a);
        let message = DisplaySignalingMessage {
            error_message: "x".repeat(MAX_PAYLOAD_BYTES),
            ..DisplaySignalingMessage::default()
        };
        assert!(matches!(
            sender.send(&message).await,
            Err(ChannelError::Frame(_))
        ));
    }

    #[tokio::test]
    async fn malformed_json_is_rejected_on_read() {
        let (mut stream_a, stream_b) = duplex(1024);
        let frame = json_frame::encode(b"not-json", MAX_PAYLOAD_BYTES).unwrap();
        stream_a.write_all(&frame).await.unwrap();

        let mut receiver = DisplaySignalingChannel::new(stream_b);
        assert!(matches!(
            receiver.next_message().await,
            Err(ChannelError::Json(_))
        ));
    }

    #[tokio::test]
    async fn empty_frame_is_rejected_on_read() {
        let (mut stream_a, stream_b) = duplex(64);
        stream_a.write_all(&[0, 0, 0, 0]).await.unwrap();

        let mut receiver = DisplaySignalingChannel::new(stream_b);
        assert!(matches!(
            receiver.next_message().await,
            Err(ChannelError::Frame(_))
        ));
    }
}
