//! Audio wire protocol (LSA1).
//!
//! Port of `LanScreenShare.Network.Streaming.AudioPacketProtocol`. The
//! 28-byte header is **little-endian** (.NET `BinaryWriter`), followed by the
//! raw PCM payload.

/// Magic of the audio packet ("LSA1").
pub const MAGIC: u32 = 0x4C53_4131;
/// Size of the audio header in bytes.
pub const HEADER_SIZE: usize = 28;
/// Maximum accepted audio payload (10 MiB).
pub const MAX_AUDIO_PAYLOAD_SIZE: usize = 10 * 1024 * 1024;

/// Origin of an audio chunk.
///
/// The wire format is a raw `i16` and the reference casts it without
/// validation, so unknown values are preserved instead of rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioSourceType(i16);

impl AudioSourceType {
    /// System playback capture.
    pub const DESKTOP: Self = Self(0);
    /// Local microphone.
    pub const MICROPHONE: Self = Self(1);
    /// Microphone of the viewer, sent back to the host.
    pub const VIEWER_MICROPHONE: Self = Self(2);

    /// Wraps a raw wire value.
    #[must_use]
    pub fn from_wire(value: i16) -> Self {
        Self(value)
    }

    /// Raw wire value.
    #[must_use]
    pub fn to_wire(self) -> i16 {
        self.0
    }
}

impl Default for AudioSourceType {
    fn default() -> Self {
        Self::DESKTOP
    }
}

/// One captured audio buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedAudioChunk {
    /// Raw PCM bytes.
    pub data: Vec<u8>,
    /// Sample rate in Hz.
    pub sample_rate: i32,
    /// Channel count.
    pub channels: i32,
    /// Bits per sample.
    pub bits_per_sample: i32,
    /// `1` = integer PCM, `3` = IEEE float.
    pub audio_format: i16,
    /// Where the audio came from.
    pub source: AudioSourceType,
    /// Capture timestamp.
    pub timestamp: i64,
}

impl Default for CapturedAudioChunk {
    fn default() -> Self {
        // Mirrors the C# property initializers.
        Self {
            data: Vec::new(),
            sample_rate: 48_000,
            channels: 2,
            bits_per_sample: 32,
            audio_format: 3,
            source: AudioSourceType::DESKTOP,
            timestamp: 0,
        }
    }
}

/// Parsed audio header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioHeader {
    /// Payload length in bytes.
    pub data_length: i32,
    /// Sample rate in Hz.
    pub sample_rate: i32,
    /// Channel count.
    pub channels: i16,
    /// Bits per sample.
    pub bits_per_sample: i16,
    /// `1` = integer PCM, `3` = IEEE float.
    pub audio_format: i16,
    /// Origin of the chunk.
    pub source: AudioSourceType,
    /// Capture timestamp.
    pub timestamp: i64,
}

impl AudioHeader {
    /// Parses and validates an audio header.
    ///
    /// Returns `None` for a short buffer, a bad magic, or a payload length
    /// outside `1..=MAX_AUDIO_PAYLOAD_SIZE`, like the reference.
    #[must_use]
    pub fn parse(header_buffer: &[u8]) -> Option<Self> {
        let header = header_buffer.get(..HEADER_SIZE)?;

        let magic = u32::from_le_bytes(header[0..4].try_into().ok()?);
        if magic != MAGIC {
            return None;
        }
        let data_length = i32::from_le_bytes(header[4..8].try_into().ok()?);
        let payload_len = usize::try_from(data_length).ok()?;
        if payload_len == 0 || payload_len > MAX_AUDIO_PAYLOAD_SIZE {
            return None;
        }

        Some(Self {
            data_length,
            sample_rate: i32::from_le_bytes(header[8..12].try_into().ok()?),
            channels: i16::from_le_bytes(header[12..14].try_into().ok()?),
            bits_per_sample: i16::from_le_bytes(header[14..16].try_into().ok()?),
            audio_format: i16::from_le_bytes(header[16..18].try_into().ok()?),
            source: AudioSourceType::from_wire(i16::from_le_bytes(header[18..20].try_into().ok()?)),
            timestamp: i64::from_le_bytes(header[20..28].try_into().ok()?),
        })
    }
}

/// Serializes a full audio packet (header + payload).
#[must_use]
pub fn serialize_packet(
    chunk: &CapturedAudioChunk,
    override_source: Option<AudioSourceType>,
) -> Vec<u8> {
    let source = override_source.unwrap_or(chunk.source);
    let mut packet = Vec::with_capacity(HEADER_SIZE + chunk.data.len());

    packet.extend_from_slice(&MAGIC.to_le_bytes());
    packet.extend_from_slice(
        &i32::try_from(chunk.data.len())
            .unwrap_or(i32::MAX)
            .to_le_bytes(),
    );
    packet.extend_from_slice(&chunk.sample_rate.to_le_bytes());
    #[allow(clippy::cast_possible_truncation)] // wire format is 16-bit by contract
    {
        packet.extend_from_slice(&(chunk.channels as i16).to_le_bytes());
        packet.extend_from_slice(&(chunk.bits_per_sample as i16).to_le_bytes());
    }
    packet.extend_from_slice(&chunk.audio_format.to_le_bytes());
    packet.extend_from_slice(&source.to_wire().to_le_bytes());
    packet.extend_from_slice(&chunk.timestamp.to_le_bytes());
    packet.extend_from_slice(&chunk.data);

    packet
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn golden_vector_matches_reference_layout() {
        // Cross-checked with Python struct.pack('<Iiihhhhq') + payload.
        let chunk = CapturedAudioChunk {
            data: vec![1, 2, 3, 4],
            sample_rate: 48_000,
            channels: 2,
            bits_per_sample: 16,
            audio_format: 1,
            source: AudioSourceType::DESKTOP,
            timestamp: 123_456,
        };
        let packet = serialize_packet(&chunk, Some(AudioSourceType::MICROPHONE));
        assert_eq!(
            packet,
            hex("3141534c0400000080bb0000020010000100010040e201000000000001020304")
        );
    }

    #[test]
    fn override_source_wins_and_empty_data_is_header_only() {
        let chunk = CapturedAudioChunk {
            data: vec![1, 2, 3, 4],
            sample_rate: 48_000,
            channels: 2,
            bits_per_sample: 16,
            audio_format: 1,
            source: AudioSourceType::DESKTOP,
            timestamp: 123_456,
        };
        let packet = serialize_packet(&chunk, Some(AudioSourceType::MICROPHONE));
        let header = AudioHeader::parse(&packet).unwrap();
        assert_eq!(header.source, AudioSourceType::MICROPHONE);

        let empty = CapturedAudioChunk {
            data: Vec::new(),
            ..CapturedAudioChunk::default()
        };
        assert_eq!(serialize_packet(&empty, None).len(), HEADER_SIZE);
    }

    #[test]
    fn malformed_headers_are_rejected() {
        let valid = serialize_packet(&CapturedAudioChunk::default(), None);

        assert!(AudioHeader::parse(&[0_u8; HEADER_SIZE - 1]).is_none());

        let mut bad_magic = valid.clone();
        bad_magic[0] = 0;
        assert!(AudioHeader::parse(&bad_magic).is_none());

        let mut zero_len = valid;
        zero_len[4..8].copy_from_slice(&0_i32.to_le_bytes());
        assert!(AudioHeader::parse(&zero_len).is_none());
    }

    #[test]
    fn unknown_source_values_round_trip() {
        let source = AudioSourceType::from_wire(42);
        assert_eq!(source.to_wire(), 42);
    }

    fn hex(value: &str) -> Vec<u8> {
        (0..value.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&value[index..index + 2], 16).unwrap())
            .collect()
    }
}
