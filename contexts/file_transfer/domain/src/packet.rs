//! LSFT file-transfer packet format.
//!
//! Port of `LanScreenShare.Network.Streaming.FileTransferPacket`. Every
//! packet is a 9-byte **big-endian** header followed by a payload:
//!
//! ```text
//! 0..4  magic "LSSF" (u32 BE)
//! 4     packet type (u8)
//! 5..9  payload length (u32 BE)
//! 9..   payload
//! ```
//!
//! Control packets (`Offer`, `Accept`, `Reject`, `Complete`, `Cancel`) carry
//! JSON payloads; `Chunk` packets carry `16-byte transfer GUID + i64 BE
//! offset + raw data`.
//!
//! JSON note: `System.Text.Json` escapes non-ASCII characters while
//! `serde_json` emits UTF-8 directly. Both sides accept either form, so the
//! bytes differ but the protocol stays compatible.

use serde::de::Deserialize;
use serde::{Deserialize as DeriveDeserialize, Serialize};
use shared_kernel::dotnet_guid;

/// Magic of the file transfer packet ("LSSF").
pub const MAGIC: u32 = 0x4C53_5346;
/// Size of the packet header.
pub const HEADER_SIZE: usize = 9;
/// Maximum chunk payload (256 KiB).
pub const MAX_PAYLOAD_SIZE: usize = 256 * 1024;
/// Maximum JSON control or unknown packet payload (64 KiB).
pub const MAX_CONTROL_PAYLOAD_SIZE: usize = 64 * 1024;
/// Default chunk size (64 KiB).
pub const DEFAULT_CHUNK_SIZE: usize = 64 * 1024;
/// Bytes before the raw data in a chunk payload: 16 GUID + 8 offset.
pub const CHUNK_PREFIX_SIZE: usize = 24;

/// Kind of LSFT packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileTransferPacketType {
    /// The sender proposes a file.
    Offer,
    /// The receiver accepts.
    Accept,
    /// The receiver rejects.
    Reject,
    /// A file chunk.
    Chunk,
    /// Transfer finished.
    Complete,
    /// Transfer cancelled.
    Cancel,
    /// A value not defined by the protocol; preserved for forward compatibility.
    Other(u8),
}

impl FileTransferPacketType {
    /// Decodes the wire byte.
    #[must_use]
    pub fn from_wire(value: u8) -> Self {
        match value {
            1 => Self::Offer,
            2 => Self::Accept,
            3 => Self::Reject,
            4 => Self::Chunk,
            5 => Self::Complete,
            6 => Self::Cancel,
            other => Self::Other(other),
        }
    }

    /// Encodes the wire byte.
    #[must_use]
    pub fn to_wire(self) -> u8 {
        match self {
            Self::Offer => 1,
            Self::Accept => 2,
            Self::Reject => 3,
            Self::Chunk => 4,
            Self::Complete => 5,
            Self::Cancel => 6,
            Self::Other(other) => other,
        }
    }
}

/// Parsed packet header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PacketHeader {
    /// Packet kind.
    pub packet_type: FileTransferPacketType,
    /// Payload length in bytes.
    pub payload_length: u32,
}

/// Parsed chunk payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkPayload<'a> {
    /// Transfer GUID in canonical text form.
    pub transfer_id: String,
    /// Byte offset of this chunk in the file.
    pub offset: i64,
    /// Chunk data.
    pub data: &'a [u8],
}

/// Why an LSFT packet could not be encoded or decoded.
#[derive(Debug)]
pub enum PacketError {
    /// The transfer id is not a GUID.
    InvalidTransferGuid,
    /// The magic is not LSSF.
    InvalidMagic(u32),
    /// The buffer is shorter than the header.
    HeaderTooShort {
        /// Required size.
        expected: usize,
        /// Given size.
        actual: usize,
    },
    /// A chunk payload is shorter than its 24-byte prefix.
    ChunkPayloadTooShort {
        /// Required size.
        expected: usize,
        /// Given size.
        actual: usize,
    },
    /// A chunk payload exceeds [`MAX_PAYLOAD_SIZE`].
    ChunkPayloadTooLarge {
        /// Actual payload length (prefix + data).
        length: usize,
        /// Allowed maximum.
        max: usize,
    },
    /// The JSON payload is invalid.
    Json(serde_json::Error),
}

impl std::fmt::Display for PacketError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidTransferGuid => f.write_str("transfer id must be a GUID"),
            Self::InvalidMagic(magic) => write!(f, "invalid file transfer magic: 0x{magic:08X}"),
            Self::HeaderTooShort { expected, actual } => {
                write!(
                    f,
                    "file transfer header too short: expected {expected} bytes, got {actual}"
                )
            }
            Self::ChunkPayloadTooShort { expected, actual } => {
                write!(
                    f,
                    "chunk payload too short: expected {expected} bytes, got {actual}"
                )
            }
            Self::ChunkPayloadTooLarge { length, max } => {
                write!(
                    f,
                    "chunk payload too large: {length} bytes exceeds {max} byte limit"
                )
            }
            Self::Json(error) => write!(f, "invalid JSON payload: {error}"),
        }
    }
}

impl std::error::Error for PacketError {}

/// DTO of an offer packet.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, DeriveDeserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct FileTransferOfferDto {
    /// Transfer identifier.
    pub transfer_id: String,
    /// Name of the file.
    pub file_name: String,
    /// Size in bytes.
    pub file_size: i64,
}

/// DTO of an accept packet.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, DeriveDeserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct FileTransferAcceptDto {
    /// Transfer identifier.
    pub transfer_id: String,
}

/// DTO of a reject packet.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, DeriveDeserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct FileTransferRejectDto {
    /// Transfer identifier.
    pub transfer_id: String,
    /// Why it was rejected.
    pub reason: String,
}

/// DTO of a completion packet.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, DeriveDeserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct FileTransferCompleteDto {
    /// Transfer identifier.
    pub transfer_id: String,
}

/// DTO of a cancel packet.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, DeriveDeserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct FileTransferCancelDto {
    /// Transfer identifier.
    pub transfer_id: String,
    /// Why it was cancelled.
    pub reason: String,
}

/// Encodes a packet header.
#[must_use]
pub fn encode_header(
    packet_type: FileTransferPacketType,
    payload_length: u32,
) -> [u8; HEADER_SIZE] {
    let mut header = [0_u8; HEADER_SIZE];
    header[0..4].copy_from_slice(&MAGIC.to_be_bytes());
    header[4] = packet_type.to_wire();
    header[5..9].copy_from_slice(&payload_length.to_be_bytes());
    header
}

/// Parses a packet header.
///
/// # Errors
///
/// Returns [`PacketError`] for short buffers or a bad magic.
pub fn parse_header(bytes: &[u8]) -> Result<PacketHeader, PacketError> {
    if bytes.len() < HEADER_SIZE {
        return Err(PacketError::HeaderTooShort {
            expected: HEADER_SIZE,
            actual: bytes.len(),
        });
    }
    let magic = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if magic != MAGIC {
        return Err(PacketError::InvalidMagic(magic));
    }
    Ok(PacketHeader {
        packet_type: FileTransferPacketType::from_wire(bytes[4]),
        payload_length: u32::from_be_bytes([bytes[5], bytes[6], bytes[7], bytes[8]]),
    })
}

/// Encodes a full chunk packet.
///
/// # Errors
///
/// Returns [`PacketError::InvalidTransferGuid`] when `transfer_id` is not a
/// GUID.
pub fn encode_chunk_packet(
    transfer_id: &str,
    offset: i64,
    data: &[u8],
) -> Result<Vec<u8>, PacketError> {
    let guid = dotnet_guid::parse(transfer_id).ok_or(PacketError::InvalidTransferGuid)?;
    let total_payload =
        CHUNK_PREFIX_SIZE
            .checked_add(data.len())
            .ok_or(PacketError::ChunkPayloadTooLarge {
                length: usize::MAX,
                max: MAX_PAYLOAD_SIZE,
            })?;
    if total_payload > MAX_PAYLOAD_SIZE {
        return Err(PacketError::ChunkPayloadTooLarge {
            length: total_payload,
            max: MAX_PAYLOAD_SIZE,
        });
    }
    let Ok(payload_length) = u32::try_from(total_payload) else {
        return Err(PacketError::ChunkPayloadTooLarge {
            length: total_payload,
            max: MAX_PAYLOAD_SIZE,
        });
    };

    let mut packet = Vec::with_capacity(HEADER_SIZE + total_payload);
    packet.extend_from_slice(&encode_header(
        FileTransferPacketType::Chunk,
        payload_length,
    ));
    packet.extend_from_slice(&guid);
    packet.extend_from_slice(&offset.to_be_bytes());
    packet.extend_from_slice(data);
    Ok(packet)
}

/// Parses a chunk payload (without the 9-byte header).
///
/// # Errors
///
/// Returns [`PacketError::ChunkPayloadTooShort`] when the payload is shorter
/// than the 24-byte prefix.
pub fn parse_chunk_payload(payload: &[u8]) -> Result<ChunkPayload<'_>, PacketError> {
    if payload.len() < CHUNK_PREFIX_SIZE {
        return Err(PacketError::ChunkPayloadTooShort {
            expected: CHUNK_PREFIX_SIZE,
            actual: payload.len(),
        });
    }
    let mut guid = [0_u8; 16];
    guid.copy_from_slice(&payload[0..16]);
    let offset = i64::from_be_bytes([
        payload[16],
        payload[17],
        payload[18],
        payload[19],
        payload[20],
        payload[21],
        payload[22],
        payload[23],
    ]);
    Ok(ChunkPayload {
        transfer_id: dotnet_guid::format(&guid),
        offset,
        data: &payload[CHUNK_PREFIX_SIZE..],
    })
}

/// Encodes a control packet with a JSON payload.
///
/// # Errors
///
/// Returns [`PacketError::Json`] when the DTO cannot be serialized.
pub fn encode_json_packet<T: Serialize>(
    packet_type: FileTransferPacketType,
    dto: &T,
) -> Result<Vec<u8>, PacketError> {
    let json = serde_json::to_vec(dto).map_err(PacketError::Json)?;
    let payload_length = u32::try_from(json.len()).unwrap_or(u32::MAX);

    let mut packet = Vec::with_capacity(HEADER_SIZE + json.len());
    packet.extend_from_slice(&encode_header(packet_type, payload_length));
    packet.extend_from_slice(&json);
    Ok(packet)
}

/// Decodes a JSON control payload.
///
/// # Errors
///
/// Returns [`PacketError::Json`] when the payload does not match `T`.
pub fn parse_json_payload<'a, T: Deserialize<'a>>(payload: &'a [u8]) -> Result<T, PacketError> {
    serde_json::from_slice(payload).map_err(PacketError::Json)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const TRANSFER: &str = "12345678-90ab-cdef-1234-567890abcdef";

    #[test]
    fn header_layout_is_big_endian() {
        let header = encode_header(FileTransferPacketType::Chunk, 0x0102_0304);
        assert_eq!(header, [0x4C, 0x53, 0x53, 0x46, 4, 1, 2, 3, 4]);
        let parsed = parse_header(&header).unwrap();
        assert_eq!(
            parsed,
            PacketHeader {
                packet_type: FileTransferPacketType::Chunk,
                payload_length: 0x0102_0304
            }
        );
    }

    #[test]
    fn header_rejects_bad_magic_and_short_buffers() {
        assert!(matches!(
            parse_header(&[0_u8; 8]),
            Err(PacketError::HeaderTooShort { .. })
        ));
        let mut header = encode_header(FileTransferPacketType::Offer, 0);
        header[0] = 0;
        assert!(matches!(
            parse_header(&header),
            Err(PacketError::InvalidMagic(_))
        ));
    }

    #[test]
    fn chunk_round_trip_with_empty_and_non_empty_data() {
        let packet = encode_chunk_packet(TRANSFER, 0, &[1, 2, 3]).unwrap();
        let header = parse_header(&packet).unwrap();
        assert_eq!(header.packet_type, FileTransferPacketType::Chunk);
        assert_eq!(header.payload_length as usize, CHUNK_PREFIX_SIZE + 3);
        let payload = parse_chunk_payload(&packet[HEADER_SIZE..]).unwrap();
        assert_eq!(payload.transfer_id, TRANSFER);
        assert_eq!(payload.offset, 0);
        assert_eq!(payload.data, &[1, 2, 3]);

        let empty = encode_chunk_packet(TRANSFER, 3, &[]).unwrap();
        let payload = parse_chunk_payload(&empty[HEADER_SIZE..]).unwrap();
        assert_eq!(payload.offset, 3);
        assert_eq!(payload.data, &[] as &[u8]);
    }

    #[test]
    fn chunk_uses_dotnet_guid_layout() {
        let packet = encode_chunk_packet(TRANSFER, 0, &[]).unwrap();
        assert_eq!(
            &packet[HEADER_SIZE..HEADER_SIZE + 16],
            &[
                0x78, 0x56, 0x34, 0x12, 0xab, 0x90, 0xef, 0xcd, 0x12, 0x34, 0x56, 0x78, 0x90, 0xab,
                0xcd, 0xef
            ]
        );
    }

    #[test]
    fn invalid_transfer_guid_is_rejected() {
        assert!(matches!(
            encode_chunk_packet("not-a-guid", 0, &[]),
            Err(PacketError::InvalidTransferGuid)
        ));
    }

    #[test]
    fn truncated_chunk_payload_is_rejected() {
        assert!(matches!(
            parse_chunk_payload(&[0_u8; 23]),
            Err(PacketError::ChunkPayloadTooShort { .. })
        ));
    }

    #[test]
    fn offer_json_matches_system_text_json_layout() {
        let dto = FileTransferOfferDto {
            transfer_id: "t1".to_owned(),
            file_name: "a.bin".to_owned(),
            file_size: 10,
        };
        let packet = encode_json_packet(FileTransferPacketType::Offer, &dto).unwrap();
        assert_eq!(packet[4], 1);
        assert_eq!(
            std::str::from_utf8(&packet[HEADER_SIZE..]).unwrap(),
            r#"{"TransferId":"t1","FileName":"a.bin","FileSize":10}"#
        );
        let parsed: FileTransferOfferDto = parse_json_payload(&packet[HEADER_SIZE..]).unwrap();
        assert_eq!(parsed, dto);
    }

    #[test]
    fn missing_json_properties_fall_back_to_defaults() {
        // System.Text.Json leaves missing properties at their defaults.
        let parsed: FileTransferRejectDto = parse_json_payload(br#"{"TransferId":"t1"}"#).unwrap();
        assert_eq!(parsed.transfer_id, "t1");
        assert_eq!(parsed.reason, "");
    }
}
