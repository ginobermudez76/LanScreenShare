//! Length-prefixed JSON frames (4-byte big-endian length + UTF-8 payload).
//!
//! Port of the framing in `LanScreenShare.Network.Streaming.StreamConnectionHelper`
//! (`WriteJsonFrameAsync` / `ReadJsonFrameAsync`). The socket I/O stays in
//! transport adapters; this module owns the pure byte-level validation so the
//! same rules apply on every platform.

/// Size of the big-endian length prefix.
pub const LENGTH_PREFIX_SIZE: usize = 4;

/// Why a frame could not be encoded or decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// The payload is larger than the configured limit.
    PayloadTooLarge {
        /// Payload size.
        length: usize,
        /// Configured limit.
        max: usize,
    },
    /// The payload is empty; the reference rejects zero-length frames.
    EmptyPayload,
    /// The declared length exceeds the configured limit.
    LengthExceedsLimit {
        /// Declared length.
        length: u32,
        /// Configured limit.
        max: usize,
    },
    /// The frame does not contain the declared payload.
    Incomplete {
        /// Declared payload length.
        expected: usize,
        /// Bytes actually present.
        actual: usize,
    },
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PayloadTooLarge { length, max } => {
                write!(
                    f,
                    "signaling frame exceeds the {max}-byte limit ({length} bytes)"
                )
            }
            Self::EmptyPayload => f.write_str("signaling frame length cannot be zero"),
            Self::LengthExceedsLimit { length, max } => {
                write!(
                    f,
                    "invalid signaling length ({length} bytes), limit {max} bytes"
                )
            }
            Self::Incomplete { expected, actual } => {
                write!(
                    f,
                    "incomplete frame: expected {expected} payload bytes, got {actual}"
                )
            }
        }
    }
}

impl std::error::Error for FrameError {}

/// Encodes a length-prefixed frame.
///
/// # Errors
///
/// Returns [`FrameError::EmptyPayload`] when `payload` is empty, or
/// [`FrameError::PayloadTooLarge`] when `payload` exceeds `max_bytes` or
/// `u32::MAX`.
pub fn encode(payload: &[u8], max_bytes: usize) -> Result<Vec<u8>, FrameError> {
    if payload.is_empty() {
        return Err(FrameError::EmptyPayload);
    }
    if payload.len() > max_bytes {
        return Err(FrameError::PayloadTooLarge {
            length: payload.len(),
            max: max_bytes,
        });
    }
    let Ok(length) = u32::try_from(payload.len()) else {
        return Err(FrameError::PayloadTooLarge {
            length: payload.len(),
            max: max_bytes,
        });
    };
    let mut frame = Vec::with_capacity(LENGTH_PREFIX_SIZE + payload.len());
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(payload);
    Ok(frame)
}

/// Decodes a length-prefixed frame, returning the payload slice.
///
/// # Errors
///
/// Returns [`FrameError`] for empty or oversized declared lengths and for
/// truncated frames.
pub fn decode(frame: &[u8], max_bytes: usize) -> Result<&[u8], FrameError> {
    if frame.len() < LENGTH_PREFIX_SIZE {
        return Err(FrameError::Incomplete {
            expected: LENGTH_PREFIX_SIZE,
            actual: frame.len(),
        });
    }
    let length = u32::from_be_bytes([frame[0], frame[1], frame[2], frame[3]]);
    if length == 0 {
        return Err(FrameError::EmptyPayload);
    }
    let Ok(length_usize) = usize::try_from(length) else {
        return Err(FrameError::LengthExceedsLimit {
            length,
            max: max_bytes,
        });
    };
    if length_usize > max_bytes {
        return Err(FrameError::LengthExceedsLimit {
            length,
            max: max_bytes,
        });
    }
    let available = &frame[LENGTH_PREFIX_SIZE..];
    if available.len() < length_usize {
        return Err(FrameError::Incomplete {
            expected: length_usize,
            actual: available.len(),
        });
    }
    Ok(&available[..length_usize])
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const MAX: usize = 16 * 1024;

    #[test]
    fn round_trip() {
        let payload = br#"{"Type":"SESSION_OK"}"#;
        let frame = encode(payload, MAX).unwrap();
        assert_eq!(
            &frame[..4],
            &[0, 0, 0, u8::try_from(payload.len()).unwrap()]
        );
        assert_eq!(decode(&frame, MAX).unwrap(), payload);
    }

    #[test]
    fn oversized_payload_is_rejected_on_encode() {
        let payload = vec![0_u8; MAX + 1];
        assert_eq!(
            encode(&payload, MAX),
            Err(FrameError::PayloadTooLarge {
                length: MAX + 1,
                max: MAX
            })
        );
    }

    #[test]
    fn empty_payload_is_rejected_on_encode() {
        assert_eq!(encode(b"", MAX), Err(FrameError::EmptyPayload));
    }

    #[test]
    fn zero_length_is_rejected_on_decode() {
        assert_eq!(decode(&[0, 0, 0, 0], MAX), Err(FrameError::EmptyPayload));
    }

    #[test]
    fn declared_length_over_limit_is_rejected() {
        let mut frame = vec![0_u8; 4];
        frame[..4].copy_from_slice(&(u32::try_from(MAX).unwrap() + 1).to_be_bytes());
        assert!(matches!(
            decode(&frame, MAX),
            Err(FrameError::LengthExceedsLimit { .. })
        ));
    }

    #[test]
    fn truncated_frame_is_rejected() {
        let frame = [0_u8, 0, 0, 10, 1, 2];
        assert_eq!(
            decode(&frame, MAX),
            Err(FrameError::Incomplete {
                expected: 10,
                actual: 2
            })
        );
    }

    #[test]
    fn short_prefix_is_rejected() {
        assert!(matches!(
            decode(&[1, 2], MAX),
            Err(FrameError::Incomplete { .. })
        ));
    }
}
