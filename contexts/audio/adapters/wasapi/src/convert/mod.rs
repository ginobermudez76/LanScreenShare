//! Platform-independent audio math shared by the WASAPI adapter.
//!
//! Responsibilities are separated into cohesive submodules:
//! - [`AudioFormatSpec`] and chunk metadata/timestamp mapping (this module);
//! - [`buffer`]: 80 ms playback overflow policy and buffered-duration math;
//! - [`volume`]: in-place linear gain and mute curve;
//! - [`resample`]: interleaved PCM format, channel, and sample-rate conversion.

pub mod buffer;
pub mod resample;
pub mod volume;

pub use buffer::{BufferDurationMs, MAX_BUFFERED_MS};
pub use resample::convert_interleaved;
pub use volume::{SILENCE_VOLUME, SampleEncoding, VolumeLevel, apply_volume};

use std::time::{SystemTime, UNIX_EPOCH};

use audio_domain::protocol::{AudioSourceType, CapturedAudioChunk};

/// `WAVE_FORMAT_PCM`.
pub const PCM_FORMAT: i16 = 1;
/// `WAVE_FORMAT_IEEE_FLOAT`.
pub const IEEE_FLOAT_FORMAT: i16 = 3;

/// Sample rates the process loopback negotiates, in order.
pub const PROCESS_SAMPLE_RATES: [u32; 2] = [48_000, 44_100];
/// Sample rate assumed when a chunk reports a non-positive one.
pub const DEFAULT_SAMPLE_RATE: u32 = 48_000;

/// Describes one interleaved PCM stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioFormatSpec {
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Channel count (at least one when used).
    pub channels: u16,
    /// Container bits per sample.
    pub bits_per_sample: u16,
    /// `true` for IEEE float samples, `false` for integer PCM.
    pub is_float: bool,
}

impl AudioFormatSpec {
    /// Creates a format description.
    #[must_use]
    pub const fn new(
        sample_rate: u32,
        channels: u16,
        bits_per_sample: u16,
        is_float: bool,
    ) -> Self {
        Self {
            sample_rate,
            channels,
            bits_per_sample,
            is_float,
        }
    }

    /// Creates an IEEE float format.
    #[must_use]
    pub const fn ieee_float(sample_rate: u32, channels: u16, bits_per_sample: u16) -> Self {
        Self::new(sample_rate, channels, bits_per_sample, true)
    }

    /// Creates an integer PCM format.
    #[must_use]
    pub const fn pcm(sample_rate: u32, channels: u16, bits_per_sample: u16) -> Self {
        Self::new(sample_rate, channels, bits_per_sample, false)
    }

    /// Bytes per interleaved frame (`nBlockAlign`).
    #[must_use]
    pub const fn block_align(&self) -> u16 {
        self.channels.saturating_mul(self.bits_per_sample / 8)
    }

    /// Average bytes per second (`nAvgBytesPerSec`).
    #[must_use]
    pub const fn bytes_per_second(&self) -> u32 {
        self.sample_rate.saturating_mul(self.block_align() as u32)
    }

    /// Bytes per interleaved frame as a `usize`.
    #[must_use]
    pub fn frame_bytes(&self) -> usize {
        usize::from(self.block_align())
    }

    /// Wire `AudioFormat` value the reference writes into a chunk header.
    ///
    /// Mirrors `(short)(waveFormat.BitsPerSample == 32 ? 3 : (short)waveFormat.Encoding)`:
    /// 32-bit streams are labelled as IEEE float regardless of integer/float tag.
    #[must_use]
    pub const fn wire_encoding(&self) -> i16 {
        if self.bits_per_sample == 32 || self.is_float {
            IEEE_FLOAT_FORMAT
        } else {
            PCM_FORMAT
        }
    }

    /// Whether sample conversion can decode and encode this format.
    #[must_use]
    pub const fn is_supported(&self) -> bool {
        matches!(
            (self.is_float, self.bits_per_sample),
            (true, 32) | (false, 16)
        )
    }
}

/// Metadata stamped onto a newly captured audio chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapturedChunkMeta {
    /// Captured PCM stream geometry.
    pub format: AudioFormatSpec,
    /// Audio source origin.
    pub source: AudioSourceType,
    /// Capture timestamp in Unix milliseconds.
    pub timestamp: i64,
}

impl CapturedChunkMeta {
    /// Builds capture metadata stamped with `time` converted to Unix milliseconds.
    #[must_use]
    pub fn at_system_time(
        format: AudioFormatSpec,
        source: AudioSourceType,
        time: SystemTime,
    ) -> Self {
        Self {
            format,
            source,
            timestamp: unix_millis(time),
        }
    }
}

/// Describes a chunk the way the capture/playback code reads it.
///
/// Sample rate, channel count and bit depth fall back to the chunk defaults
/// when the sender reports a non-positive value.
#[must_use]
pub fn spec_from_chunk(chunk: &CapturedAudioChunk) -> AudioFormatSpec {
    AudioFormatSpec {
        sample_rate: u32::try_from(chunk.sample_rate).unwrap_or(DEFAULT_SAMPLE_RATE),
        channels: u16::try_from(chunk.channels).unwrap_or(2).max(1),
        bits_per_sample: u16::try_from(chunk.bits_per_sample).unwrap_or(32),
        is_float: chunk.audio_format == IEEE_FLOAT_FORMAT || chunk.bits_per_sample == 32,
    }
}

/// Builds a [`CapturedAudioChunk`] from raw bytes and capture metadata.
#[must_use]
pub fn captured_chunk(data: Vec<u8>, meta: CapturedChunkMeta) -> CapturedAudioChunk {
    CapturedAudioChunk {
        data,
        sample_rate: i32::try_from(meta.format.sample_rate).unwrap_or(i32::MAX),
        channels: i32::from(meta.format.channels),
        bits_per_sample: i32::from(meta.format.bits_per_sample),
        audio_format: meta.format.wire_encoding(),
        source: meta.source,
        timestamp: meta.timestamp,
    }
}

/// Milliseconds since the Unix epoch, like `DateTimeOffset.UtcNow.ToUnixTimeMilliseconds`.
///
/// Truncates toward zero for times before the epoch, matching .NET's total
/// milliseconds conversion.
#[must_use]
pub fn unix_millis(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(elapsed) => i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX),
        Err(error) => -i64::try_from(error.duration().as_millis()).unwrap_or(i64::MAX),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_encoding_matches_the_reference_rule() {
        // 32 bits wins over the actual encoding, like the C# ternary.
        let actual = [
            AudioFormatSpec::pcm(48_000, 2, 32).wire_encoding(),
            AudioFormatSpec::ieee_float(48_000, 2, 32).wire_encoding(),
            AudioFormatSpec::ieee_float(48_000, 2, 16).wire_encoding(),
            AudioFormatSpec::pcm(48_000, 2, 16).wire_encoding(),
            AudioFormatSpec::pcm(48_000, 2, 24).wire_encoding(),
        ];
        assert_eq!(
            actual,
            [
                IEEE_FLOAT_FORMAT,
                IEEE_FLOAT_FORMAT,
                IEEE_FLOAT_FORMAT,
                PCM_FORMAT,
                PCM_FORMAT,
            ]
        );
    }

    #[test]
    fn format_geometry_matches_the_process_loopback_request() {
        let format = AudioFormatSpec::ieee_float(48_000, 2, 32);
        assert_eq!(
            (
                format.block_align(),
                format.bytes_per_second(),
                format.frame_bytes(),
                format.wire_encoding()
            ),
            (8, 384_000, 8, IEEE_FLOAT_FORMAT)
        );

        let fallback = AudioFormatSpec::ieee_float(44_100, 2, 32);
        assert_eq!(
            (fallback.block_align(), fallback.bytes_per_second()),
            (8, 352_800)
        );
    }

    #[test]
    fn chunk_spec_preserves_the_reference_quirks() {
        let chunk = CapturedAudioChunk {
            sample_rate: 48_000,
            channels: 2,
            bits_per_sample: 32,
            audio_format: PCM_FORMAT,
            ..CapturedAudioChunk::default()
        };
        assert!(
            spec_from_chunk(&chunk).is_float,
            "32 bits is treated as float"
        );

        let pcm = CapturedAudioChunk {
            bits_per_sample: 16,
            audio_format: PCM_FORMAT,
            ..CapturedAudioChunk::default()
        };
        assert!(!spec_from_chunk(&pcm).is_float);

        let invalid = CapturedAudioChunk {
            sample_rate: -1,
            channels: 0,
            bits_per_sample: 0,
            ..CapturedAudioChunk::default()
        };
        let spec = spec_from_chunk(&invalid);
        assert_eq!(
            (spec.sample_rate, spec.channels, spec.bits_per_sample),
            (DEFAULT_SAMPLE_RATE, 1, 0)
        );
    }

    #[test]
    fn captured_chunk_maps_every_header_field() {
        let format = AudioFormatSpec::ieee_float(48_000, 2, 32);
        let meta = CapturedChunkMeta::at_system_time(
            format,
            AudioSourceType::DESKTOP,
            UNIX_EPOCH + std::time::Duration::from_millis(42),
        );
        let chunk = captured_chunk(vec![1, 2, 3, 4], meta);
        assert_eq!(
            chunk,
            CapturedAudioChunk {
                data: vec![1, 2, 3, 4],
                sample_rate: 48_000,
                channels: 2,
                bits_per_sample: 32,
                audio_format: IEEE_FLOAT_FORMAT,
                source: AudioSourceType::DESKTOP,
                timestamp: 42,
            }
        );
    }

    #[test]
    fn timestamps_match_unix_epoch_milliseconds() {
        let actual = [
            unix_millis(UNIX_EPOCH),
            unix_millis(UNIX_EPOCH + std::time::Duration::from_millis(1_500)),
            unix_millis(UNIX_EPOCH - std::time::Duration::from_millis(500)),
            unix_millis(UNIX_EPOCH + std::time::Duration::from_micros(1_999)),
        ];
        assert_eq!(actual, [0, 1_500, -500, 1]);
    }
}
