//! LSDC display control packet (binary header + JSON payload).
//!
//! Port of `LanScreenShare.Network.Security.DisplayControlPacketProtocol`,
//! the control channel for wireless display sessions (port 5003), separate
//! from the `LSI2` remote-input packets.
//!
//! Header, 28 bytes, big-endian:
//!
//! ```text
//! 0..4    magic "LSDC" (u32 BE)
//! 4..12   sequence number (u64 BE)
//! 12..20  timestamp (u64 BE)
//! 20..24  message kind (u32 BE)
//! 24..28  payload length (i32 BE)
//! ```

use crate::models::{DisplayControlMessageKind, DisplaySessionControlMessage};

/// Magic of the display control packet ("LSDC").
pub const MAGIC_LSDC: u32 = 0x4C53_4443;
/// Header size, same as the LSI2 packet.
pub const HEADER_SIZE: usize = 28;
/// Maximum JSON payload size.
pub const MAX_PAYLOAD_BYTES: usize = 4096;

/// Parsed display control header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayControlPacketHeader {
    /// Monotonic sequence number.
    pub sequence_number: u64,
    /// Sender timestamp.
    pub timestamp: u64,
    /// Message kind.
    pub kind: DisplayControlMessageKind,
    /// JSON payload length.
    pub payload_length: i32,
}

/// Why a display control packet could not be encoded or parsed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LsdcError {
    /// Not an LSDC packet (also reported for short buffers, like the reference).
    InvalidMagic,
    /// The kind is not defined.
    UnknownKind(u32),
    /// The payload length is not in `1..=MAX_PAYLOAD_BYTES`.
    InvalidPayloadLength(i32),
    /// The JSON payload is larger than the limit.
    PayloadTooLarge(usize),
    /// The JSON payload could not be (de)serialized.
    Json(String),
}

impl std::fmt::Display for LsdcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidMagic => f.write_str("Invalid display control magic."),
            Self::UnknownKind(kind) => write!(f, "Unknown DisplayControlMessageKind: {kind}"),
            Self::InvalidPayloadLength(length) => {
                write!(f, "Invalid display control payload length: {length}")
            }
            Self::PayloadTooLarge(length) => {
                write!(f, "Payload LSDC fuera de límites ({length} bytes).")
            }
            Self::Json(error) => write!(f, "Invalid display control JSON: {error}"),
        }
    }
}

impl std::error::Error for LsdcError {}

/// Whether the buffer starts with a full LSDC header.
#[must_use]
pub fn is_display_control_header(header: &[u8]) -> bool {
    header.len() >= HEADER_SIZE
        && u32::from_be_bytes([header[0], header[1], header[2], header[3]]) == MAGIC_LSDC
}

/// Parses and validates a display control header.
///
/// # Errors
///
/// Returns [`LsdcError::InvalidMagic`] for short buffers or a wrong magic,
/// [`LsdcError::UnknownKind`] for undefined kinds and
/// [`LsdcError::InvalidPayloadLength`] outside `1..=MAX_PAYLOAD_BYTES`.
pub fn parse_header(source: &[u8]) -> Result<DisplayControlPacketHeader, LsdcError> {
    if !is_display_control_header(source) {
        return Err(LsdcError::InvalidMagic);
    }

    let sequence_number = u64::from_be_bytes([
        source[4], source[5], source[6], source[7], source[8], source[9], source[10], source[11],
    ]);
    let timestamp = u64::from_be_bytes([
        source[12], source[13], source[14], source[15], source[16], source[17], source[18],
        source[19],
    ]);
    let raw_kind = u32::from_be_bytes([source[20], source[21], source[22], source[23]]);
    let kind = DisplayControlMessageKind::from_wire(raw_kind);
    if !kind.is_defined() {
        return Err(LsdcError::UnknownKind(raw_kind));
    }
    let payload_length = i32::from_be_bytes([source[24], source[25], source[26], source[27]]);
    let Ok(payload_len_usize) = usize::try_from(payload_length) else {
        return Err(LsdcError::InvalidPayloadLength(payload_length));
    };
    if payload_len_usize == 0 || payload_len_usize > MAX_PAYLOAD_BYTES {
        return Err(LsdcError::InvalidPayloadLength(payload_length));
    }

    Ok(DisplayControlPacketHeader {
        sequence_number,
        timestamp,
        kind,
        payload_length,
    })
}

/// Encodes a display control packet with its JSON payload.
///
/// # Errors
///
/// Returns [`LsdcError::PayloadTooLarge`] when the JSON payload exceeds
/// [`MAX_PAYLOAD_BYTES`], or [`LsdcError::Json`] when it cannot be serialized.
pub fn encode_packet(
    sequence_number: u64,
    timestamp: u64,
    message: &DisplaySessionControlMessage,
) -> Result<Vec<u8>, LsdcError> {
    let json = serde_json::to_vec(message).map_err(|error| LsdcError::Json(error.to_string()))?;
    if json.is_empty() || json.len() > MAX_PAYLOAD_BYTES {
        return Err(LsdcError::PayloadTooLarge(json.len()));
    }

    let mut packet = Vec::with_capacity(HEADER_SIZE + json.len());
    packet.extend_from_slice(&MAGIC_LSDC.to_be_bytes());
    packet.extend_from_slice(&sequence_number.to_be_bytes());
    packet.extend_from_slice(&timestamp.to_be_bytes());
    packet.extend_from_slice(&message.kind.to_wire().to_be_bytes());
    packet.extend_from_slice(&i32::try_from(json.len()).unwrap_or(i32::MAX).to_be_bytes());
    packet.extend_from_slice(&json);
    Ok(packet)
}

/// Parses the JSON payload of a display control packet.
///
/// # Errors
///
/// Returns [`LsdcError::InvalidPayloadLength`] for an empty or oversized
/// payload and [`LsdcError::Json`] when it does not match the message shape.
pub fn parse_payload(payload: &[u8]) -> Result<DisplaySessionControlMessage, LsdcError> {
    let Ok(length) = i32::try_from(payload.len()) else {
        return Err(LsdcError::InvalidPayloadLength(i32::MAX));
    };
    if length <= 0 || payload.len() > MAX_PAYLOAD_BYTES {
        return Err(LsdcError::InvalidPayloadLength(length));
    }
    serde_json::from_slice(payload).map_err(|error| LsdcError::Json(error.to_string()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::mode::VirtualDisplayMode;

    fn message() -> DisplaySessionControlMessage {
        DisplaySessionControlMessage::mode_change_request(VirtualDisplayMode {
            width: 1920,
            height: 1080,
            refresh_rate_hz: 60,
        })
    }

    #[test]
    fn header_layout_is_big_endian() {
        let packet = encode_packet(7, 1_000, &message()).unwrap();
        assert_eq!(&packet[0..4], b"LSDC");
        assert_eq!(&packet[4..12], &7_u64.to_be_bytes());
        assert_eq!(&packet[12..20], &1_000_u64.to_be_bytes());
        assert_eq!(&packet[20..24], &1_u32.to_be_bytes());
        let json_len = u32::from_be_bytes(packet[24..28].try_into().unwrap());
        assert_eq!(json_len as usize, packet.len() - HEADER_SIZE);
    }

    #[test]
    fn round_trip() {
        let packet = encode_packet(42, 123_456, &message()).unwrap();
        let header = parse_header(&packet).unwrap();
        assert_eq!(header.sequence_number, 42);
        assert_eq!(header.timestamp, 123_456);
        assert_eq!(header.kind, DisplayControlMessageKind::MODE_CHANGE_REQUEST);

        let payload =
            &packet[HEADER_SIZE..HEADER_SIZE + usize::try_from(header.payload_length).unwrap()];
        assert_eq!(parse_payload(payload).unwrap(), message());
    }

    #[test]
    fn rejects_short_or_foreign_headers() {
        assert_eq!(parse_header(&[0_u8; 10]), Err(LsdcError::InvalidMagic));
        let mut packet = encode_packet(1, 2, &message()).unwrap();
        packet[0] = 0;
        assert_eq!(parse_header(&packet), Err(LsdcError::InvalidMagic));
    }

    #[test]
    fn rejects_unknown_kind_and_bad_length() {
        let packet = encode_packet(1, 2, &message()).unwrap();

        let mut unknown_kind = packet.clone();
        unknown_kind[20..24].copy_from_slice(&99_u32.to_be_bytes());
        assert_eq!(parse_header(&unknown_kind), Err(LsdcError::UnknownKind(99)));

        let mut zero_length = packet.clone();
        zero_length[24..28].copy_from_slice(&0_i32.to_be_bytes());
        assert_eq!(
            parse_header(&zero_length),
            Err(LsdcError::InvalidPayloadLength(0))
        );

        let mut negative = packet;
        negative[24..28].copy_from_slice(&(-5_i32).to_be_bytes());
        assert_eq!(
            parse_header(&negative),
            Err(LsdcError::InvalidPayloadLength(-5))
        );
    }

    #[test]
    fn oversized_payload_is_rejected_on_encode() {
        let message =
            DisplaySessionControlMessage::mode_change_rejected("x".repeat(MAX_PAYLOAD_BYTES));
        assert!(matches!(
            encode_packet(1, 2, &message),
            Err(LsdcError::PayloadTooLarge(_))
        ));
    }

    #[test]
    fn invalid_json_payload_is_rejected() {
        assert!(matches!(
            parse_payload(b"not-json"),
            Err(LsdcError::Json(_))
        ));
        assert_eq!(parse_payload(&[]), Err(LsdcError::InvalidPayloadLength(0)));
    }
}
