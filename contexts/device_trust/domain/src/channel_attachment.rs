//! LSAT channel attachment message.
//!
//! Port of `LanScreenShare.Network.Security.ChannelAttachmentMessage`
//! (ADR-001 section 8). Fixed 37-byte frame sent over the secondary ports
//! (audio 5002, control 5003, ...):
//!
//! ```text
//! 0..4    magic "LSAT" (u32 BE)
//! 4..20   session id, 16 bytes in .NET Guid byte order
//! 20..36  token id, 16 raw bytes (from the 32-char lowercase hex)
//! 36      channel byte (1 video, 2 audio, 3 remote control, 4 file transfer)
//! ```
//!
//! The session id uses the .NET `Guid.ToByteArray()` layout, which stores the
//! first three groups little-endian. This module converts to and from the
//! canonical text form so interop with the .NET binaries is exact.

use shared_kernel::channel::ChannelType;
use shared_kernel::ids::{AttachmentTokenId, SessionId};

/// Magic of the attachment frame ("LSAT").
pub const MAGIC: u32 = 0x4C53_4154;
/// Size of the attachment frame.
pub const MESSAGE_SIZE: usize = 37;

/// Fields of an attachment frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelAttachmentPayload {
    /// Session the peer wants to attach to.
    pub session_id: SessionId,
    /// Single-use token id.
    pub token_id: AttachmentTokenId,
    /// Channel to attach.
    pub channel: ChannelType,
}

/// Why an attachment frame could not be encoded or decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentMessageError {
    /// The session id is not a GUID the .NET side would parse.
    InvalidSessionGuid,
    /// The token id is not valid hexadecimal.
    InvalidTokenHex,
    /// The token id does not decode to 16 bytes.
    InvalidTokenLength {
        /// Required length.
        expected: usize,
        /// Decoded length.
        actual: usize,
    },
    /// The frame is shorter than 37 bytes.
    TooShort {
        /// Required size.
        expected: usize,
        /// Given size.
        actual: usize,
    },
    /// The magic is not LSAT.
    InvalidMagic(u32),
    /// The channel byte is not defined.
    UnknownChannelByte(u8),
}

impl std::fmt::Display for AttachmentMessageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSessionGuid => f.write_str("SessionId debe ser un GUID válido."),
            Self::InvalidTokenHex | Self::InvalidTokenLength { .. } => {
                f.write_str("TokenId debe corresponder a 16 bytes (32 caracteres hexadecimales).")
            }
            Self::TooShort { expected, actual } => {
                write!(
                    f,
                    "Attachment frame too short: expected {expected} bytes, got {actual}"
                )
            }
            Self::InvalidMagic(magic) => write!(f, "Invalid attachment magic: 0x{magic:08X}"),
            Self::UnknownChannelByte(byte) => {
                write!(f, "Unknown channel type byte: {byte}")
            }
        }
    }
}

impl std::error::Error for AttachmentMessageError {}

/// Serializes an attachment frame.
///
/// # Errors
///
/// Returns [`AttachmentMessageError`] when the session id is not a GUID or
/// the token id is not exactly 16 bytes of hex.
pub fn serialize(
    payload: &ChannelAttachmentPayload,
) -> Result<[u8; MESSAGE_SIZE], AttachmentMessageError> {
    let guid = parse_dotnet_guid(payload.session_id.as_str())
        .ok_or(AttachmentMessageError::InvalidSessionGuid)?;
    let token =
        hex_decode(payload.token_id.as_str()).ok_or(AttachmentMessageError::InvalidTokenHex)?;
    if token.len() != 16 {
        return Err(AttachmentMessageError::InvalidTokenLength {
            expected: 16,
            actual: token.len(),
        });
    }

    let mut buffer = [0_u8; MESSAGE_SIZE];
    buffer[0..4].copy_from_slice(&MAGIC.to_be_bytes());
    buffer[4..20].copy_from_slice(&guid);
    buffer[20..36].copy_from_slice(&token);
    buffer[36] = channel_to_byte(payload.channel);
    Ok(buffer)
}

/// Parses an attachment frame.
///
/// # Errors
///
/// Returns [`AttachmentMessageError`] for short frames, bad magic or an
/// unknown channel byte.
pub fn try_deserialize(data: &[u8]) -> Result<ChannelAttachmentPayload, AttachmentMessageError> {
    if data.len() < MESSAGE_SIZE {
        return Err(AttachmentMessageError::TooShort {
            expected: MESSAGE_SIZE,
            actual: data.len(),
        });
    }

    let magic = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
    if magic != MAGIC {
        return Err(AttachmentMessageError::InvalidMagic(magic));
    }

    let guid: [u8; 16] = data[4..20]
        .try_into()
        .map_err(|_| AttachmentMessageError::TooShort {
            expected: MESSAGE_SIZE,
            actual: data.len(),
        })?;
    let session_id = SessionId::new(format_dotnet_guid(&guid));
    let token_id = AttachmentTokenId::new(hex_encode_lower(&data[20..36]));
    let channel =
        channel_from_byte(data[36]).ok_or(AttachmentMessageError::UnknownChannelByte(data[36]))?;

    Ok(ChannelAttachmentPayload {
        session_id,
        token_id,
        channel,
    })
}

fn channel_to_byte(channel: ChannelType) -> u8 {
    match channel {
        ChannelType::Video => 1,
        ChannelType::Audio => 2,
        ChannelType::RemoteControl => 3,
        ChannelType::FileTransfer => 4,
    }
}

fn channel_from_byte(byte: u8) -> Option<ChannelType> {
    match byte {
        1 => Some(ChannelType::Video),
        2 => Some(ChannelType::Audio),
        3 => Some(ChannelType::RemoteControl),
        4 => Some(ChannelType::FileTransfer),
        _ => None,
    }
}

/// Parses a .NET GUID text form (`N`, `D`, `B` or `P`) into its canonical
/// 16 bytes. The `X` form is not supported.
fn parse_dotnet_guid(value: &str) -> Option<[u8; 16]> {
    let trimmed = value.trim();
    let inner = trimmed
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .or_else(|| {
            trimmed
                .strip_prefix('(')
                .and_then(|rest| rest.strip_suffix(')'))
        })
        .unwrap_or(trimmed);

    let joined = if inner.len() == 36 {
        let groups: Vec<&str> = inner.split('-').collect();
        let lengths: Vec<usize> = groups.iter().map(|group| group.len()).collect();
        if lengths != [8, 4, 4, 4, 12] {
            return None;
        }
        groups.concat()
    } else if inner.len() == 32 {
        inner.to_owned()
    } else {
        return None;
    };

    let canonical = hex_decode(&joined)?;
    let canonical: [u8; 16] = canonical.try_into().ok()?;

    // .NET stores Data1/Data2/Data3 little-endian on the wire.
    Some([
        canonical[3],
        canonical[2],
        canonical[1],
        canonical[0],
        canonical[5],
        canonical[4],
        canonical[7],
        canonical[6],
        canonical[8],
        canonical[9],
        canonical[10],
        canonical[11],
        canonical[12],
        canonical[13],
        canonical[14],
        canonical[15],
    ])
}

/// Formats canonical 16 bytes as the .NET GUID `D` form (lowercase).
fn format_dotnet_guid(wire: &[u8; 16]) -> String {
    use std::fmt::Write;

    let canonical = [
        wire[3], wire[2], wire[1], wire[0], wire[5], wire[4], wire[7], wire[6], wire[8], wire[9],
        wire[10], wire[11], wire[12], wire[13], wire[14], wire[15],
    ];

    let mut formatted = String::with_capacity(36);
    for (index, byte) in canonical.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            formatted.push('-');
        }
        let _ = write!(formatted, "{byte:02x}");
    }
    formatted
}

fn hex_decode(value: &str) -> Option<Vec<u8>> {
    if value.len() % 2 != 0 {
        return None;
    }
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let high = char::from(pair[0]).to_digit(16)?;
        let low = char::from(pair[1]).to_digit(16)?;
        let Ok(byte) = u8::try_from((high << 4) | low) else {
            return None;
        };
        decoded.push(byte);
    }
    Some(decoded)
}

fn hex_encode_lower(bytes: &[u8]) -> String {
    use std::fmt::Write;

    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(encoded, "{byte:02x}");
    }
    encoded
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const SESSION: &str = "12345678-90ab-cdef-1234-567890abcdef";
    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    fn payload(channel: ChannelType) -> ChannelAttachmentPayload {
        ChannelAttachmentPayload {
            session_id: SessionId::new(SESSION),
            token_id: AttachmentTokenId::new(TOKEN),
            channel,
        }
    }

    #[test]
    fn golden_vector_matches_dotnet_guid_layout() {
        // Cross-checked with Python uuid.bytes_le + struct.pack('>I').
        let frame = serialize(&payload(ChannelType::Audio)).unwrap();
        assert_eq!(
            frame.to_vec(),
            hex("4c53415478563412ab90efcd1234567890abcdef0123456789abcdef0123456789abcdef02")
        );
        assert_eq!(frame[4..20], hex("78563412ab90efcd1234567890abcdef")[..]);
    }

    #[test]
    fn round_trip_for_every_channel() {
        for channel in [
            ChannelType::Video,
            ChannelType::Audio,
            ChannelType::RemoteControl,
            ChannelType::FileTransfer,
        ] {
            let input = payload(channel);
            let frame = serialize(&input).unwrap();
            assert_eq!(frame.len(), MESSAGE_SIZE);
            assert_eq!(try_deserialize(&frame).unwrap(), input);
        }
    }

    #[test]
    fn guid_formats_accepted_by_dotnet_parse() {
        let expected = serialize(&payload(ChannelType::Video)).unwrap();
        for variant in [
            SESSION.to_owned(),
            SESSION.replace('-', ""),
            format!("{{{SESSION}}}"),
            format!("({SESSION})"),
        ] {
            let mut input = payload(ChannelType::Video);
            input.session_id = SessionId::new(variant);
            assert_eq!(serialize(&input).unwrap(), expected);
        }
    }

    #[test]
    fn truncated_frame_is_rejected() {
        let error = try_deserialize(&[0_u8; 36]).unwrap_err();
        assert_eq!(
            error,
            AttachmentMessageError::TooShort {
                expected: MESSAGE_SIZE,
                actual: 36
            }
        );
    }

    #[test]
    fn invalid_magic_is_rejected() {
        let mut frame = serialize(&payload(ChannelType::Audio)).unwrap();
        frame[0] = 0xFF;
        assert!(matches!(
            try_deserialize(&frame),
            Err(AttachmentMessageError::InvalidMagic(_))
        ));
    }

    #[test]
    fn unknown_channel_byte_is_rejected() {
        let mut frame = serialize(&payload(ChannelType::FileTransfer)).unwrap();
        frame[36] = 99;
        assert_eq!(
            try_deserialize(&frame),
            Err(AttachmentMessageError::UnknownChannelByte(99))
        );
    }

    #[test]
    fn invalid_session_guid_is_rejected() {
        let mut input = payload(ChannelType::Video);
        input.session_id = SessionId::new("not-a-guid");
        assert_eq!(
            serialize(&input),
            Err(AttachmentMessageError::InvalidSessionGuid)
        );
    }

    #[test]
    fn invalid_token_is_rejected() {
        let mut input = payload(ChannelType::Video);
        input.token_id = AttachmentTokenId::new("0123");
        assert_eq!(
            serialize(&input),
            Err(AttachmentMessageError::InvalidTokenLength {
                expected: 16,
                actual: 2
            })
        );

        input.token_id = AttachmentTokenId::new("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz");
        assert_eq!(
            serialize(&input),
            Err(AttachmentMessageError::InvalidTokenHex)
        );
    }

    fn hex(value: &str) -> Vec<u8> {
        hex_decode(value).unwrap()
    }
}
