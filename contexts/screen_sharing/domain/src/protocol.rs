//! Video wire protocol (the LSS family).
//!
//! Port of `LanScreenShare.Network.Streaming.VideoPacketProtocol`. The
//! 32-byte header is **little-endian** because the reference writes it with
//! .NET `BinaryWriter`. Do not "fix" the endianness: it is part of the wire
//! contract and must stay interoperable with the .NET binaries.
//!
//! Frame magics:
//!
//! - `LSS1`: JPEG frame
//! - `LSS2`: H.264 frame
//! - `LSS0`: end of stream
//! - `LSSP`: permissions update

/// Magic for a JPEG frame ("LSS1").
pub const MAGIC_JPEG: u32 = 0x4C53_5331;
/// Magic for an H.264 frame ("LSS2").
pub const MAGIC_H264: u32 = 0x4C53_5332;
/// Magic for end of stream ("LSS0").
pub const MAGIC_END: u32 = 0x4C53_5330;
/// Magic for a permissions update ("LSSP").
pub const MAGIC_PERMISSIONS: u32 = 0x4C53_5350;
/// Size of the video header in bytes.
pub const HEADER_SIZE: usize = 32;
/// Maximum accepted payload size (50 MiB).
pub const MAX_PAYLOAD_SIZE: usize = 50 * 1024 * 1024;

/// Fields carried by the 32-byte video header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VideoHeader {
    /// Frame magic (see the `MAGIC_*` constants).
    pub magic: u32,
    /// Payload length in bytes.
    pub data_length: i32,
    /// Frame width in pixels.
    pub width: i32,
    /// Frame height in pixels.
    pub height: i32,
    /// Capture timestamp.
    pub timestamp: i64,
    /// Encoder FPS at capture time.
    pub host_fps: i32,
    /// Frame time in milliseconds.
    pub host_frame_time_ms: i32,
}

impl VideoHeader {
    /// Serializes the header in the little-endian wire layout.
    #[must_use]
    pub fn serialize(self) -> [u8; HEADER_SIZE] {
        let mut buffer = [0_u8; HEADER_SIZE];
        buffer[0..4].copy_from_slice(&self.magic.to_le_bytes());
        buffer[4..8].copy_from_slice(&self.data_length.to_le_bytes());
        buffer[8..12].copy_from_slice(&self.width.to_le_bytes());
        buffer[12..16].copy_from_slice(&self.height.to_le_bytes());
        buffer[16..24].copy_from_slice(&self.timestamp.to_le_bytes());
        buffer[24..28].copy_from_slice(&self.host_fps.to_le_bytes());
        buffer[28..32].copy_from_slice(&self.host_frame_time_ms.to_le_bytes());
        buffer
    }

    /// Parses a header from the start of `buffer`.
    ///
    /// Mirrors the reference: only the length is validated here; callers
    /// decide what to do with unknown magics via [`Self::is_valid_frame_magic`].
    #[must_use]
    pub fn parse(buffer: &[u8]) -> Option<Self> {
        let header = buffer.get(..HEADER_SIZE)?;
        Some(Self {
            magic: u32::from_le_bytes(header[0..4].try_into().ok()?),
            data_length: i32::from_le_bytes(header[4..8].try_into().ok()?),
            width: i32::from_le_bytes(header[8..12].try_into().ok()?),
            height: i32::from_le_bytes(header[12..16].try_into().ok()?),
            timestamp: i64::from_le_bytes(header[16..24].try_into().ok()?),
            host_fps: i32::from_le_bytes(header[24..28].try_into().ok()?),
            host_frame_time_ms: i32::from_le_bytes(header[28..32].try_into().ok()?),
        })
    }

    /// Whether the magic identifies a media frame (JPEG or H.264).
    #[must_use]
    pub fn is_valid_frame_magic(magic: u32) -> bool {
        magic == MAGIC_JPEG || magic == MAGIC_H264
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn golden_vector_matches_reference_layout() {
        // Cross-checked with Python struct.pack('<Iiiiqii').
        let header = VideoHeader {
            magic: MAGIC_H264,
            data_length: 4096,
            width: 1920,
            height: 1080,
            timestamp: 987_654_321,
            host_fps: 60,
            host_frame_time_ms: 3,
        };
        assert_eq!(
            header.serialize().to_vec(),
            hex("3253534c001000008007000038040000b168de3a000000003c00000003000000")
        );
    }

    #[test]
    fn round_trip_preserves_fields() {
        let input = VideoHeader {
            magic: MAGIC_H264,
            data_length: 4096,
            width: 1920,
            height: 1080,
            timestamp: 987_654_321,
            host_fps: 60,
            host_frame_time_ms: 3,
        };
        assert_eq!(VideoHeader::parse(&input.serialize()), Some(input));
    }

    #[test]
    fn short_buffer_is_rejected() {
        assert_eq!(VideoHeader::parse(&[0_u8; HEADER_SIZE - 1]), None);
    }

    #[test]
    fn frame_magic_validation() {
        assert!(VideoHeader::is_valid_frame_magic(MAGIC_JPEG));
        assert!(VideoHeader::is_valid_frame_magic(MAGIC_H264));
        assert!(!VideoHeader::is_valid_frame_magic(MAGIC_END));
        assert!(!VideoHeader::is_valid_frame_magic(MAGIC_PERMISSIONS));
    }

    fn hex(value: &str) -> Vec<u8> {
        (0..value.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&value[index..index + 2], 16).unwrap())
            .collect()
    }
}
