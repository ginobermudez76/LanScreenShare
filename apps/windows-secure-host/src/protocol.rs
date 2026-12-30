//! Port of `LanScreenShare.Media.SecureAgent.SecureAgentProtocol`.
//!
//! Wire framing over Named Pipe (`LanScreenShare.SecureAgent`):
//! - 5-byte header: `type: u8` + `length: u32 LE` (`<= 16 MiB`)
//! - `payload: [u8; length]`
//! - Frame payload (`0x81`): 25-byte LE header (`width`, `height`, `timestamp`,
//!   `host_fps`, `host_frame_time_ms`, `format_byte`) + raw encoded frame bytes.

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Default Named Pipe name for the secure desktop agent.
pub const PIPE_NAME: &str = "LanScreenShare.SecureAgent";
/// Maximum allowed IPC packet payload size (16 MiB).
pub const MAX_PACKET_BYTES: usize = 16 * 1024 * 1024;
const HEADER_BYTES: usize = 5;
const FRAME_HEADER_BYTES: usize = 25;

/// Wire message type byte matching `SecureAgentMessageType` in `.NET`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SecureAgentMessageType {
    /// Start capturing the requested source.
    StartCapture = 0x01,
    /// Stop active capture.
    StopCapture = 0x02,
    /// Update capture profile settings.
    UpdateSettings = 0x03,
    /// Request an immediate H.264 IDR keyframe.
    RequestKeyframe = 0x04,
    /// Set input target geometry.
    SetInputTarget = 0x05,
    /// Inject a remote input event on the secure desktop.
    SimulateInput = 0x06,
    /// Release all injected keys/buttons.
    ReleaseInputs = 0x07,
    /// Health-check ping.
    Ping = 0x08,
    /// Encoded video frame from agent to host.
    Frame = 0x81,
    /// Secure desktop active state notification.
    SecureDesktopState = 0x82,
    /// Agent capture status snapshot.
    StatusSnapshot = 0x83,
    /// Health-check pong.
    Pong = 0x84,
}

impl SecureAgentMessageType {
    /// Decodes a wire byte into a known [`SecureAgentMessageType`].
    #[must_use]
    pub const fn from_wire(byte: u8) -> Option<Self> {
        match byte {
            0x01 => Some(Self::StartCapture),
            0x02 => Some(Self::StopCapture),
            0x03 => Some(Self::UpdateSettings),
            0x04 => Some(Self::RequestKeyframe),
            0x05 => Some(Self::SetInputTarget),
            0x06 => Some(Self::SimulateInput),
            0x07 => Some(Self::ReleaseInputs),
            0x08 => Some(Self::Ping),
            0x81 => Some(Self::Frame),
            0x82 => Some(Self::SecureDesktopState),
            0x83 => Some(Self::StatusSnapshot),
            0x84 => Some(Self::Pong),
            _ => None,
        }
    }
}

/// Framed IPC packet exchanged over the secure agent pipe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecureAgentPacket {
    /// Packet kind.
    pub message_type: SecureAgentMessageType,
    /// Raw payload bytes.
    pub payload: Vec<u8>,
}

/// Binary video frame transferred in a [`SecureAgentMessageType::Frame`] packet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentFrame {
    /// Width in pixels.
    pub width: i32,
    /// Height in pixels.
    pub height: i32,
    /// Capture timestamp in milliseconds.
    pub timestamp: i64,
    /// Current host FPS.
    pub host_fps: i32,
    /// Encoding time in milliseconds.
    pub host_frame_time_ms: i32,
    /// `"h264"` or `"jpeg"`.
    pub format: String,
    /// Raw encoded frame bytes.
    pub data: Vec<u8>,
}

/// Status snapshot JSON payload (`0x83`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AgentStatusSnapshot {
    /// Whether the secure agent is currently capturing.
    pub is_capturing: bool,
    /// Optional encoder description.
    pub active_encoder_description: Option<String>,
    /// Whether hardware encoding is active.
    pub is_hardware_accelerated: bool,
}

/// Why an IPC packet could not be read or written.
#[derive(Debug)]
pub enum ProtocolError {
    /// Stream I/O failure.
    Io(std::io::Error),
    /// Unknown message type byte.
    UnknownMessageType(u8),
    /// Payload exceeds [`MAX_PACKET_BYTES`].
    PayloadTooLarge(usize),
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(err) => write!(f, "secure agent I/O error: {err}"),
            Self::UnknownMessageType(byte) => write!(f, "unknown secure agent type: 0x{byte:02X}"),
            Self::PayloadTooLarge(len) => write!(f, "secure agent payload too large: {len} bytes"),
        }
    }
}

impl std::error::Error for ProtocolError {}

impl From<std::io::Error> for ProtocolError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

/// Encodes an [`AgentFrame`] into the 25-byte LE binary header + data layout.
#[must_use]
pub fn encode_frame_payload(frame: &AgentFrame) -> Vec<u8> {
    let mut buf = Vec::with_capacity(FRAME_HEADER_BYTES + frame.data.len());
    buf.extend_from_slice(&frame.width.to_le_bytes());
    buf.extend_from_slice(&frame.height.to_le_bytes());
    buf.extend_from_slice(&frame.timestamp.to_le_bytes());
    buf.extend_from_slice(&frame.host_fps.to_le_bytes());
    buf.extend_from_slice(&frame.host_frame_time_ms.to_le_bytes());
    let format_byte = u8::from(frame.format.eq_ignore_ascii_case("h264"));
    buf.push(format_byte);
    buf.extend_from_slice(&frame.data);
    buf
}

/// Decodes an [`AgentFrame`] from a [`SecureAgentMessageType::Frame`] payload.
#[must_use]
pub fn decode_frame_payload(payload: &[u8]) -> Option<AgentFrame> {
    if payload.len() < FRAME_HEADER_BYTES {
        return None;
    }
    let width = i32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
    let height = i32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
    let timestamp = i64::from_le_bytes([
        payload[8],
        payload[9],
        payload[10],
        payload[11],
        payload[12],
        payload[13],
        payload[14],
        payload[15],
    ]);
    let host_fps = i32::from_le_bytes([payload[16], payload[17], payload[18], payload[19]]);
    let host_frame_time_ms =
        i32::from_le_bytes([payload[20], payload[21], payload[22], payload[23]]);
    let format = if payload[24] == 1 { "h264" } else { "jpeg" }.to_owned();
    Some(AgentFrame {
        width,
        height,
        timestamp,
        host_fps,
        host_frame_time_ms,
        format,
        data: payload[FRAME_HEADER_BYTES..].to_vec(),
    })
}

/// Writes one framed [`SecureAgentPacket`] to `writer`.
///
/// # Errors
///
/// Returns [`ProtocolError`] if the payload is too large or I/O fails.
pub async fn write_packet<W: AsyncWrite + Unpin>(
    writer: &mut W,
    packet: &SecureAgentPacket,
) -> Result<(), ProtocolError> {
    if packet.payload.len() > MAX_PACKET_BYTES {
        return Err(ProtocolError::PayloadTooLarge(packet.payload.len()));
    }
    let Ok(len_u32) = u32::try_from(packet.payload.len()) else {
        return Err(ProtocolError::PayloadTooLarge(packet.payload.len()));
    };
    let mut header = [0_u8; HEADER_BYTES];
    header[0] = packet.message_type as u8;
    header[1..5].copy_from_slice(&len_u32.to_le_bytes());
    writer.write_all(&header).await?;
    if !packet.payload.is_empty() {
        writer.write_all(&packet.payload).await?;
    }
    writer.flush().await?;
    Ok(())
}

/// Reads one framed [`SecureAgentPacket`] from `reader`.
///
/// # Errors
///
/// Returns [`ProtocolError`] on EOF, unknown message type, oversized length, or I/O failure.
pub async fn read_packet<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<SecureAgentPacket, ProtocolError> {
    let mut header = [0_u8; HEADER_BYTES];
    reader.read_exact(&mut header).await?;
    let message_type = SecureAgentMessageType::from_wire(header[0])
        .ok_or(ProtocolError::UnknownMessageType(header[0]))?;
    let length = usize::try_from(u32::from_le_bytes([
        header[1], header[2], header[3], header[4],
    ]))
    .map_err(|_| ProtocolError::PayloadTooLarge(usize::MAX))?;
    if length > MAX_PACKET_BYTES {
        return Err(ProtocolError::PayloadTooLarge(length));
    }
    let mut payload = vec![0_u8; length];
    if length > 0 {
        reader.read_exact(&mut payload).await?;
    }
    Ok(SecureAgentPacket {
        message_type,
        payload,
    })
}
