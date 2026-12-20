//! LSI2 remote-control packet codec.
//!
//! Port of `LanScreenShare.Network.Security.Lsi2ControlPacket`
//! (ADR-001 section 10). Fixed 28-byte packet, **big-endian**:
//!
//! ```text
//! 0..4    magic "LSI2" (u32 BE)
//! 4..12   sequence number (u64 BE)
//! 12..20  timestamp (u64 BE)
//! 20      event type (u8)
//! 21      mouse button (u8)
//! 22..24  wheel delta (i16 BE)
//! 24..28  payload: key code (i32 BE) | relative deltas (2 x i16 BE) | absolute coords (2 x u16 BE)
//! ```
//!
//! LSI1 packets are rejected explicitly, without fallback.

use crate::input::{InputEventType, RemoteInputMessage, RemoteMouseButton};

/// Magic of the LSI2 packet ("LSI2").
pub const MAGIC_LSI2: u32 = 0x4C53_4932;
/// Magic of the legacy LSI1 packet ("LSI1").
pub const MAGIC_LSI1_LEGACY: u32 = 0x4C53_4931;
/// Size of an LSI2 packet.
pub const PACKET_SIZE: usize = 28;
/// Size of a legacy LSI1 packet.
pub const LEGACY_PACKET_SIZE: usize = 20;
/// Maximum clipboard payload accepted by the control channel (256 KiB).
pub const MAX_CLIPBOARD_PAYLOAD_BYTES: usize = 256 * 1024;

/// Sequence number and timestamp of a received packet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lsi2PacketHeader {
    /// Monotonic sequence number.
    pub sequence_number: u64,
    /// Sender timestamp.
    pub timestamp: u64,
}

/// Why a packet could not be written or read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lsi2Error {
    /// The source is shorter than the 4-byte magic.
    PacketTooShort,
    /// An LSI1 legacy packet was received; it is strictly rejected.
    LegacyProtocolRejected,
    /// The magic is not LSI2.
    InvalidMagic(u32),
    /// The magic is LSI2 but the packet is shorter than 28 bytes.
    IncompletePacket {
        /// Required size.
        expected: usize,
        /// Received size.
        actual: usize,
    },
    /// The destination buffer is too small to write a packet.
    BufferTooSmall {
        /// Required size.
        required: usize,
        /// Given size.
        actual: usize,
    },
}

impl std::fmt::Display for Lsi2Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PacketTooShort => f.write_str("PacketTooShort"),
            Self::LegacyProtocolRejected => f.write_str(
                "BadProtocolVersion: LSI1 legacy clients are strictly rejected (ADR-001 Sec 10)",
            ),
            Self::InvalidMagic(magic) => write!(f, "InvalidMagic: 0x{magic:08X}"),
            Self::IncompletePacket { expected, actual } => {
                write!(
                    f,
                    "IncompletePacket: expected {expected} bytes, got {actual}"
                )
            }
            Self::BufferTooSmall { required, actual } => {
                write!(
                    f,
                    "BufferTooSmall: expected at least {required} bytes, got {actual}"
                )
            }
        }
    }
}

impl std::error::Error for Lsi2Error {}

/// Writes an LSI2 packet into `destination`.
///
/// # Errors
///
/// Returns [`Lsi2Error::BufferTooSmall`] when `destination` is shorter than
/// [`PACKET_SIZE`].
pub fn write_packet(
    destination: &mut [u8],
    sequence_number: u64,
    timestamp: u64,
    input: &RemoteInputMessage,
) -> Result<(), Lsi2Error> {
    let Some(packet) = destination.get_mut(..PACKET_SIZE) else {
        return Err(Lsi2Error::BufferTooSmall {
            required: PACKET_SIZE,
            actual: destination.len(),
        });
    };

    packet[0..4].copy_from_slice(&MAGIC_LSI2.to_be_bytes());
    packet[4..12].copy_from_slice(&sequence_number.to_be_bytes());
    packet[12..20].copy_from_slice(&timestamp.to_be_bytes());
    packet[20] = input.event_type.to_wire();
    packet[21] = input.button.to_wire();
    packet[22..24].copy_from_slice(&input.wheel_delta.to_be_bytes());

    let encoded_payload = PayloadBytes::encode(input);
    packet[24..28].copy_from_slice(&encoded_payload.0);
    Ok(())
}

/// Reads an LSI2 packet.
///
/// # Errors
///
/// Returns [`Lsi2Error`] for short buffers, legacy LSI1 magic, wrong magic or
/// incomplete packets, mirroring the reference validation order.
pub fn read_packet(source: &[u8]) -> Result<(Lsi2PacketHeader, RemoteInputMessage), Lsi2Error> {
    let packet = PacketSource(source).validate()?;

    let header = Lsi2PacketHeader {
        sequence_number: u64::from_be_bytes([
            packet[4], packet[5], packet[6], packet[7], packet[8], packet[9], packet[10],
            packet[11],
        ]),
        timestamp: u64::from_be_bytes([
            packet[12], packet[13], packet[14], packet[15], packet[16], packet[17], packet[18],
            packet[19],
        ]),
    };

    let event_type = InputEventType::from_wire(packet[20]);
    let mut message = RemoteInputMessage::new(event_type);
    message.button = RemoteMouseButton::from_wire(packet[21]);
    message.wheel_delta = i16::from_be_bytes([packet[22], packet[23]]);
    PayloadBytes([packet[24], packet[25], packet[26], packet[27]]).decode_into(&mut message);

    Ok((header, message))
}

#[derive(Clone, Copy)]
struct PacketSource<'a>(&'a [u8]);

impl<'a> PacketSource<'a> {
    fn validate(self) -> Result<&'a [u8], Lsi2Error> {
        let source = self.0;
        if source.len() < 4 {
            return Err(Lsi2Error::PacketTooShort);
        }
        let magic = u32::from_be_bytes([source[0], source[1], source[2], source[3]]);
        if magic == MAGIC_LSI1_LEGACY {
            return Err(Lsi2Error::LegacyProtocolRejected);
        }
        if magic != MAGIC_LSI2 {
            return Err(Lsi2Error::InvalidMagic(magic));
        }
        source
            .get(..PACKET_SIZE)
            .ok_or(Lsi2Error::IncompletePacket {
                expected: PACKET_SIZE,
                actual: source.len(),
            })
    }
}

#[derive(Clone, Copy)]
struct CoordinateScalar(f32);

impl CoordinateScalar {
    fn pack_relative(self) -> i16 {
        let rounded = f64::from(self.0).round_ties_even();
        let clamped = rounded.clamp(f64::from(i16::MIN), f64::from(i16::MAX));
        #[allow(clippy::cast_possible_truncation)] // clamped into i16 range
        {
            clamped as i16
        }
    }

    fn pack_absolute(self) -> u16 {
        // The reference multiplies in f32 and rounds the widened f64 with
        // banker's rounding; reproduce exactly.
        let scaled = f64::from(self.0 * 65535.0_f32).round_ties_even();
        let clamped = scaled.clamp(0.0, 65535.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            clamped as u16
        }
    }
}

#[derive(Clone, Copy)]
struct PayloadBytes([u8; 4]);

impl PayloadBytes {
    const SENTINEL: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];

    fn encode(input: &RemoteInputMessage) -> Self {
        if input.event_type.is_key_or_command() {
            return Self(input.key_code.to_be_bytes());
        }
        let x = CoordinateScalar(input.normalized_x);
        let y = CoordinateScalar(input.normalized_y);
        if input.event_type == InputEventType::MouseMoveRelative {
            let xb = x.pack_relative().to_be_bytes();
            let yb = y.pack_relative().to_be_bytes();
            return Self([xb[0], xb[1], yb[0], yb[1]]);
        }
        if input.normalized_x < 0.0 || input.normalized_y < 0.0 {
            return Self(Self::SENTINEL);
        }
        let xb = x.pack_absolute().to_be_bytes();
        let yb = y.pack_absolute().to_be_bytes();
        Self([xb[0], xb[1], yb[0], yb[1]])
    }

    fn decode_into(self, message: &mut RemoteInputMessage) {
        let payload = self.0;
        if message.event_type.is_key_or_command() {
            message.key_code = i32::from_be_bytes(payload);
            return;
        }
        if message.event_type == InputEventType::MouseMoveRelative {
            message.normalized_x = f32::from(i16::from_be_bytes([payload[0], payload[1]]));
            message.normalized_y = f32::from(i16::from_be_bytes([payload[2], payload[3]]));
            return;
        }
        if payload == Self::SENTINEL {
            message.normalized_x = -1.0;
            message.normalized_y = -1.0;
        } else {
            let packed_x = u16::from_be_bytes([payload[0], payload[1]]);
            let packed_y = u16::from_be_bytes([payload[2], payload[3]]);
            message.normalized_x = f32::from(packed_x) / 65535.0;
            message.normalized_y = f32::from(packed_y) / 65535.0;
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn encode_packet(input: &RemoteInputMessage, header: Lsi2PacketHeader) -> [u8; PACKET_SIZE] {
        let mut buffer = [0_u8; PACKET_SIZE];
        write_packet(&mut buffer, header.sequence_number, header.timestamp, input).unwrap();
        buffer
    }

    #[test]
    fn golden_vectors_match_reference_wire_layout() {
        // Cross-checked with Python struct.pack (big-endian, banker's rounding).
        let cases = [
            (
                RemoteInputMessage {
                    event_type: InputEventType::MouseMove,
                    normalized_x: 0.5432,
                    normalized_y: 0.8765,
                    ..RemoteInputMessage::default()
                },
                Lsi2PacketHeader {
                    sequence_number: 42,
                    timestamp: 1_234_567_890,
                },
                HexLiteral("4c534932000000000000002a00000000499602d2010000008b0fe061"),
            ),
            (
                RemoteInputMessage {
                    event_type: InputEventType::MouseMoveRelative,
                    normalized_x: -35.0,
                    normalized_y: 82.0,
                    ..RemoteInputMessage::default()
                },
                Lsi2PacketHeader {
                    sequence_number: 12,
                    timestamp: 3456,
                },
                HexLiteral("4c534932000000000000000c0000000000000d8007000000ffdd0052"),
            ),
        ];

        for (input, header, expected_hex) in cases {
            assert_eq!(
                encode_packet(&input, header).to_vec(),
                expected_hex.decode()
            );
        }
    }

    #[test]
    fn mouse_move_round_trip_preserves_fields() {
        let input = RemoteInputMessage {
            event_type: InputEventType::MouseMove,
            normalized_x: 0.5432,
            normalized_y: 0.8765,
            ..RemoteInputMessage::default()
        };
        let expected_header = Lsi2PacketHeader {
            sequence_number: 42,
            timestamp: 1_234_567_890,
        };
        let packet = encode_packet(&input, expected_header);
        let (header, parsed) = read_packet(&packet).unwrap();
        assert_eq!(
            (header, parsed.event_type),
            (expected_header, InputEventType::MouseMove)
        );
        assert!((parsed.normalized_x - input.normalized_x).abs() < 0.001);
        assert!((parsed.normalized_y - input.normalized_y).abs() < 0.001);
    }

    #[test]
    fn exact_payload_events_round_trip_without_loss() {
        let cases = [
            (
                Lsi2PacketHeader {
                    sequence_number: 12,
                    timestamp: 3456,
                },
                RemoteInputMessage {
                    event_type: InputEventType::MouseMoveRelative,
                    normalized_x: -35.0,
                    normalized_y: 82.0,
                    ..RemoteInputMessage::default()
                },
            ),
            (
                Lsi2PacketHeader {
                    sequence_number: 100,
                    timestamp: 200,
                },
                RemoteInputMessage {
                    event_type: InputEventType::KeyDown,
                    key_code: 0x41,
                    ..RemoteInputMessage::default()
                },
            ),
            (
                Lsi2PacketHeader {
                    sequence_number: 777,
                    timestamp: 888,
                },
                RemoteInputMessage {
                    event_type: InputEventType::SecureDesktopState,
                    key_code: 21,
                    ..RemoteInputMessage::default()
                },
            ),
        ];

        for (expected_header, expected_message) in cases {
            let packet = encode_packet(&expected_message, expected_header);
            let (header, parsed) = read_packet(&packet).unwrap();
            assert_eq!((header, parsed), (expected_header, expected_message));
        }
    }

    #[test]
    fn legacy_lsi1_magic_is_rejected_without_fallback() {
        let mut buffer = [0_u8; PACKET_SIZE];
        buffer[0..4].copy_from_slice(b"LSI1");
        assert_eq!(read_packet(&buffer), Err(Lsi2Error::LegacyProtocolRejected));
    }

    #[test]
    fn invalid_magic_is_reported() {
        let mut buffer = [0_u8; PACKET_SIZE];
        buffer[0] = 0xFF;
        assert_eq!(
            read_packet(&buffer),
            Err(Lsi2Error::InvalidMagic(0xFF00_0000))
        );
    }

    #[test]
    fn short_packets_are_rejected_in_reference_order() {
        assert_eq!(read_packet(&[0_u8; 2]), Err(Lsi2Error::PacketTooShort));

        let mut buffer = [0_u8; PACKET_SIZE];
        buffer[0..4].copy_from_slice(&MAGIC_LSI2.to_be_bytes());
        assert_eq!(
            read_packet(&buffer[..10]),
            Err(Lsi2Error::IncompletePacket {
                expected: PACKET_SIZE,
                actual: 10
            })
        );
    }

    #[test]
    fn write_rejects_short_destination() {
        let error = write_packet(&mut [0_u8; 10], 1, 1, &RemoteInputMessage::default());
        assert_eq!(
            error,
            Err(Lsi2Error::BufferTooSmall {
                required: PACKET_SIZE,
                actual: 10
            })
        );
    }

    #[test]
    fn coordinate_edge_cases_round_trip_with_reference_rules() {
        // Negative absolute coordinates pack as 0xFFFF sentinel -> (-1.0, -1.0);
        // relative coordinates round half to even (40.5 -> 40, 41.5 -> 42).
        let cases = [
            (
                InputEventType::MouseMove,
                (-1.0_f32, -1.0_f32),
                (-1.0_f32, -1.0_f32),
            ),
            (
                InputEventType::MouseMoveRelative,
                (40.5, 41.5),
                (40.0, 42.0),
            ),
        ];

        for (event_type, (in_x, in_y), expected) in cases {
            let input = RemoteInputMessage {
                event_type,
                normalized_x: in_x,
                normalized_y: in_y,
                ..RemoteInputMessage::default()
            };
            let packet = encode_packet(&input, Lsi2PacketHeader::default());
            let (_, parsed) = read_packet(&packet).unwrap();
            assert_eq!((parsed.normalized_x, parsed.normalized_y), expected);
        }
    }

    #[derive(Clone, Copy)]
    struct HexLiteral(&'static str);

    impl HexLiteral {
        fn decode(self) -> Vec<u8> {
            (0..self.0.len())
                .step_by(2)
                .map(|index| u8::from_str_radix(&self.0[index..index + 2], 16).unwrap())
                .collect()
        }
    }
}
