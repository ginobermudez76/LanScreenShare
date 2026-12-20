//! Control channel packet dispatch (`LSI2` + `LSDC`).
//!
//! Port of the read dispatch of `TcpControlServer.DispatchLsi2PacketAsync` /
//! `HandleDisplayControlPacketAsync`:
//!
//! - 28-byte header read;
//! - `LSDC` magic: parse the display control header, read the JSON payload;
//! - otherwise `LSI2`: parse the input packet; `ClipboardText` and
//!   `SelectSource` carry a UTF-8 text payload whose length is in `key_code`.
//!
//! Authorization (clipboard allowed, source switch allowed, session active)
//! is enforced by the application layer before acting on events; this adapter
//! only decodes the wire.

use remote_control_domain::input::{InputEventType, RemoteInputMessage};
use remote_control_domain::lsi2::{self, Lsi2Error, PACKET_SIZE, write_packet};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use wireless_display_domain::control_packet::{
    self, LsdcError, is_display_control_header, parse_header, parse_payload,
};
use wireless_display_domain::models::DisplaySessionControlMessage;

/// Maximum text payload (same limit as clipboard).
pub const MAX_TEXT_PAYLOAD_BYTES: usize = lsi2::MAX_CLIPBOARD_PAYLOAD_BYTES;

/// Decoded control-channel traffic.
#[derive(Clone, Debug, PartialEq)]
pub enum ControlEvent {
    /// A remote input event.
    Input(RemoteInputMessage),
    /// Clipboard text sent by the peer.
    ClipboardText(String),
    /// The peer asked to switch the capture source.
    SelectSource(String),
    /// Wireless display control message.
    DisplayControl(DisplaySessionControlMessage),
}

/// Why a control packet could not be read or written.
#[derive(Debug)]
pub enum ControlError {
    /// The stream failed or closed.
    Io(std::io::Error),
    /// The `LSI2` packet was invalid.
    Lsi2(Lsi2Error),
    /// The `LSDC` packet was invalid.
    Lsdc(LsdcError),
    /// A text payload length outside `1..=MAX_TEXT_PAYLOAD_BYTES`.
    InvalidTextPayloadLength(i32),
    /// The text payload was not valid UTF-8.
    InvalidUtf8,
}

impl std::fmt::Display for ControlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "control channel I/O error: {error}"),
            Self::Lsi2(error) => write!(f, "LSI2 error: {error}"),
            Self::Lsdc(error) => write!(f, "LSDC error: {error}"),
            Self::InvalidTextPayloadLength(length) => {
                write!(f, "invalid text payload length: {length}")
            }
            Self::InvalidUtf8 => f.write_str("text payload is not valid UTF-8"),
        }
    }
}

impl std::error::Error for ControlError {}

impl From<std::io::Error> for ControlError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<Lsi2Error> for ControlError {
    fn from(error: Lsi2Error) -> Self {
        Self::Lsi2(error)
    }
}

impl From<LsdcError> for ControlError {
    fn from(error: LsdcError) -> Self {
        Self::Lsdc(error)
    }
}

/// Control channel over any async stream (after TLS + attachment).
pub struct ControlChannel<S> {
    stream: S,
}

impl<S> ControlChannel<S> {
    /// Wraps an established stream.
    pub fn new(stream: S) -> Self {
        Self { stream }
    }

    /// Returns the underlying stream.
    pub fn into_inner(self) -> S {
        self.stream
    }
}

impl<S> ControlChannel<S>
where
    S: AsyncRead + Unpin,
{
    /// Reads and decodes the next control packet.
    ///
    /// # Errors
    ///
    /// Returns [`ControlError`] on I/O failure, invalid packets or invalid
    /// text payloads.
    pub async fn next_event(&mut self) -> Result<ControlEvent, ControlError> {
        let mut header_bytes = [0_u8; PACKET_SIZE];
        self.stream.read_exact(&mut header_bytes).await?;

        if is_display_control_header(&header_bytes) {
            let header = parse_header(&header_bytes)?;
            let length = usize::try_from(header.payload_length)
                .map_err(|_| LsdcError::InvalidPayloadLength(header.payload_length))?;
            let mut payload = vec![0_u8; length];
            self.stream.read_exact(&mut payload).await?;
            return Ok(ControlEvent::DisplayControl(parse_payload(&payload)?));
        }

        let (_, input) = lsi2::read_packet(&header_bytes)?;

        match input.event_type {
            InputEventType::ClipboardText | InputEventType::SelectSource => {
                let text = self.read_text_payload(input.key_code).await?;
                if input.event_type == InputEventType::ClipboardText {
                    Ok(ControlEvent::ClipboardText(text))
                } else {
                    Ok(ControlEvent::SelectSource(text))
                }
            }
            _ => Ok(ControlEvent::Input(input)),
        }
    }

    async fn read_text_payload(&mut self, raw_length: i32) -> Result<String, ControlError> {
        let Ok(length) = usize::try_from(raw_length) else {
            return Err(ControlError::InvalidTextPayloadLength(raw_length));
        };
        if length == 0 || length > MAX_TEXT_PAYLOAD_BYTES {
            return Err(ControlError::InvalidTextPayloadLength(raw_length));
        }

        let mut text_bytes = vec![0_u8; length];
        self.stream.read_exact(&mut text_bytes).await?;
        String::from_utf8(text_bytes).map_err(|_| ControlError::InvalidUtf8)
    }
}

impl<S> ControlChannel<S>
where
    S: AsyncWrite + Unpin,
{
    /// Writes one `LSI2` input packet.
    ///
    /// # Errors
    ///
    /// Returns [`ControlError`] on I/O failure.
    pub async fn send_input(
        &mut self,
        sequence: u64,
        timestamp: u64,
        input: &RemoteInputMessage,
    ) -> Result<(), ControlError> {
        let mut packet = [0_u8; PACKET_SIZE];
        write_packet(&mut packet, sequence, timestamp, input)?;
        self.write_and_flush(&packet).await
    }

    /// Writes an input packet followed by a UTF-8 text payload (`ClipboardText`
    /// or `SelectSource`; the text length travels in `key_code`).
    ///
    /// # Errors
    ///
    /// Returns [`ControlError::InvalidTextPayloadLength`] for empty or
    /// oversized text, or [`ControlError`] on I/O failure.
    pub async fn send_text_payload(
        &mut self,
        (sequence, timestamp): (u64, u64),
        event_type: InputEventType,
        text: &str,
    ) -> Result<(), ControlError> {
        let bytes = text.as_bytes();
        let Ok(length) = i32::try_from(bytes.len()) else {
            return Err(ControlError::InvalidTextPayloadLength(i32::MAX));
        };
        if bytes.is_empty() || bytes.len() > MAX_TEXT_PAYLOAD_BYTES {
            return Err(ControlError::InvalidTextPayloadLength(length));
        }

        let input = RemoteInputMessage {
            event_type,
            key_code: length,
            ..RemoteInputMessage::new(event_type)
        };
        self.send_input(sequence, timestamp, &input).await?;
        self.write_and_flush(bytes).await
    }

    /// Writes one `LSDC` display control packet.
    ///
    /// # Errors
    ///
    /// Returns [`ControlError`] on I/O failure or an oversized payload.
    pub async fn send_display_control(
        &mut self,
        sequence: u64,
        timestamp: u64,
        message: &DisplaySessionControlMessage,
    ) -> Result<(), ControlError> {
        let packet = control_packet::encode_packet(sequence, timestamp, message)?;
        self.write_and_flush(&packet).await
    }

    async fn write_and_flush(&mut self, bytes: &[u8]) -> Result<(), ControlError> {
        self.stream.write_all(bytes).await?;
        self.stream.flush().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use remote_control_domain::input::RemoteMouseButton;
    use tokio::io::duplex;
    use wireless_display_domain::mode::VirtualDisplayMode;

    use super::*;

    #[tokio::test]
    async fn input_packets_round_trip() {
        let (stream_a, stream_b) = duplex(4096);
        let mut sender = ControlChannel::new(stream_a);
        let mut receiver = ControlChannel::new(stream_b);

        let input = RemoteInputMessage {
            event_type: InputEventType::KeyDown,
            key_code: 0x41,
            button: RemoteMouseButton::LEFT,
            wheel_delta: -120,
            ..RemoteInputMessage::new(InputEventType::KeyDown)
        };
        sender.send_input(7, 1_000, &input).await.unwrap();

        match receiver.next_event().await.unwrap() {
            ControlEvent::Input(parsed) => {
                assert_eq!(parsed.key_code, 0x41);
                assert_eq!(parsed.button, RemoteMouseButton::LEFT);
                assert_eq!(parsed.wheel_delta, -120);
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[tokio::test]
    async fn clipboard_and_source_selection_carry_text() {
        let (stream_a, stream_b) = duplex(4096);
        let mut sender = ControlChannel::new(stream_a);
        let mut receiver = ControlChannel::new(stream_b);

        sender
            .send_text_payload((1, 10), InputEventType::ClipboardText, "hola")
            .await
            .unwrap();
        sender
            .send_text_payload((2, 11), InputEventType::SelectSource, "monitor-2")
            .await
            .unwrap();

        assert_eq!(
            receiver.next_event().await.unwrap(),
            ControlEvent::ClipboardText("hola".to_owned())
        );
        assert_eq!(
            receiver.next_event().await.unwrap(),
            ControlEvent::SelectSource("monitor-2".to_owned())
        );
    }

    #[tokio::test]
    async fn display_control_packets_round_trip() {
        let (stream_a, stream_b) = duplex(4096);
        let mut sender = ControlChannel::new(stream_a);
        let mut receiver = ControlChannel::new(stream_b);

        let message = DisplaySessionControlMessage::mode_change_request(VirtualDisplayMode {
            width: 2560,
            height: 1440,
            refresh_rate_hz: 120,
        });
        sender.send_display_control(3, 20, &message).await.unwrap();

        assert_eq!(
            receiver.next_event().await.unwrap(),
            ControlEvent::DisplayControl(message)
        );
    }

    #[tokio::test]
    async fn invalid_text_length_is_rejected() {
        let (stream_a, stream_b) = duplex(4096);
        let mut sender = ControlChannel::new(stream_a);
        let mut receiver = ControlChannel::new(stream_b);

        let input = RemoteInputMessage {
            event_type: InputEventType::ClipboardText,
            key_code: i32::try_from(MAX_TEXT_PAYLOAD_BYTES).unwrap() + 1,
            ..RemoteInputMessage::new(InputEventType::ClipboardText)
        };
        sender.send_input(1, 1, &input).await.unwrap();

        assert!(matches!(
            receiver.next_event().await,
            Err(ControlError::InvalidTextPayloadLength(_))
        ));
    }

    #[tokio::test]
    async fn invalid_utf8_text_is_rejected() {
        let (stream_a, stream_b) = duplex(4096);
        let mut sender = ControlChannel::new(stream_a);
        let mut receiver = ControlChannel::new(stream_b);

        let input = RemoteInputMessage {
            event_type: InputEventType::ClipboardText,
            key_code: 2,
            ..RemoteInputMessage::new(InputEventType::ClipboardText)
        };
        sender.send_input(1, 1, &input).await.unwrap();
        tokio::io::AsyncWriteExt::write_all(&mut sender.stream, &[0xFF, 0xFE])
            .await
            .unwrap();

        assert!(matches!(
            receiver.next_event().await,
            Err(ControlError::InvalidUtf8)
        ));
    }
}
