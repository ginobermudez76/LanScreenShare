//! Platform-independent audio math shared by the WASAPI adapter.
//!
//! The Windows backend only performs FFI: every rule that decides which bytes
//! are emitted or played lives here so it can be exercised on Linux:
//!
//! - the wire encoding the reference derives from a `NAudio` wave format;
//! - the in-place volume curve of `WasapiAudioPlayerService`;
//! - the 80 ms buffer overflow policy and buffered-duration math;
//! - interleaved sample conversion (sample type, channel layout, sample rate);
//! - chunk construction and the process-loopback format negotiation values.

use std::time::{SystemTime, UNIX_EPOCH};

use audio_domain::protocol::{AudioSourceType, CapturedAudioChunk};

/// `WAVE_FORMAT_PCM`.
pub const PCM_FORMAT: i16 = 1;
/// `WAVE_FORMAT_IEEE_FLOAT`.
pub const IEEE_FLOAT_FORMAT: i16 = 3;

/// Volume at or below which the reference replaces a chunk with silence.
pub const SILENCE_VOLUME: f32 = 0.001;
/// Buffered audio (ms) above which the reference drops the queue on enqueue.
pub const MAX_BUFFERED_MS: f64 = 80.0;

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
    #[must_use]
    pub const fn wire_encoding(&self) -> i16 {
        wire_encoding(self.bits_per_sample, self.is_float)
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

/// Mirrors `(short)(waveFormat.BitsPerSample == 32 ? 3 : (short)waveFormat.Encoding)`.
///
/// The reference checks 32 bits first, so a 32-bit integer stream is labelled
/// as float too; that quirk is preserved.
#[must_use]
pub const fn wire_encoding(bits_per_sample: u16, is_float: bool) -> i16 {
    if bits_per_sample == 32 || is_float {
        IEEE_FLOAT_FORMAT
    } else {
        PCM_FORMAT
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

/// Builds a [`CapturedAudioChunk`] from raw bytes and a format description.
#[must_use]
pub fn captured_chunk(
    data: Vec<u8>,
    format: AudioFormatSpec,
    source: AudioSourceType,
    timestamp: i64,
) -> CapturedAudioChunk {
    CapturedAudioChunk {
        data,
        sample_rate: i32::try_from(format.sample_rate).unwrap_or(i32::MAX),
        channels: i32::from(format.channels),
        bits_per_sample: i32::from(format.bits_per_sample),
        audio_format: format.wire_encoding(),
        source,
        timestamp,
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

/// `Math.Clamp(volume, 0, 1)` from the reference.
#[must_use]
pub fn clamp_volume(volume: f32) -> f32 {
    volume.clamp(0.0, 1.0)
}

/// In-place volume, ported from `WasapiAudioPlayerService.ApplyVolume`.
///
/// A volume at or below [`SILENCE_VOLUME`] zeroes the data, a volume within
/// `0.001` of `1.0` leaves it untouched, and anything else scales samples:
/// 32-bit/float streams are scaled as `f32`, everything else as `i16` PCM.
/// Trailing bytes that do not form a whole sample are left untouched, like
/// `MemoryMarshal.Cast`.
pub fn apply_volume(data: &mut [u8], audio_format: i16, bits_per_sample: i32, volume: f32) {
    if volume <= SILENCE_VOLUME {
        data.fill(0);
        return;
    }

    if (volume - 1.0).abs() < SILENCE_VOLUME {
        return;
    }

    if audio_format == IEEE_FLOAT_FORMAT || bits_per_sample == 32 {
        apply_float_volume(data, volume);
    } else {
        apply_pcm16_volume(data, volume);
    }
}

fn apply_float_volume(data: &mut [u8], volume: f32) {
    for sample in data.chunks_exact_mut(4) {
        let value = f32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]) * volume;
        sample.copy_from_slice(&value.to_le_bytes());
    }
}

fn apply_pcm16_volume(data: &mut [u8], volume: f32) {
    for sample in data.chunks_exact_mut(2) {
        let value = i16::from_le_bytes([sample[0], sample[1]]);
        let scaled = (f64::from(value) * f64::from(volume)).round_ties_even();
        let clamped = scaled.clamp(f64::from(i16::MIN), f64::from(i16::MAX));
        #[allow(clippy::cast_possible_truncation)] // clamped to the i16 range
        let scaled = clamped as i16;
        sample.copy_from_slice(&scaled.to_le_bytes());
    }
}

/// Duration in milliseconds of `data_len` bytes of `format`.
#[must_use]
pub fn chunk_duration_ms(data_len: usize, format: AudioFormatSpec) -> f64 {
    let bytes_per_second = format.bytes_per_second();
    if bytes_per_second == 0 {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss)] // audio buffers are far below 2^53
    let data_len = data_len as f64;
    data_len * 1000.0 / f64::from(bytes_per_second)
}

/// Truncates a millisecond duration to an integer like `(int)TotalMilliseconds`.
#[must_use]
pub fn truncate_millis(millis: f64) -> i32 {
    if !millis.is_finite() {
        return 0;
    }
    #[allow(clippy::cast_possible_truncation)] // matches the reference cast
    let truncated = millis as i32;
    truncated
}

/// Whether the playback queue must be dropped before enqueueing more audio.
#[must_use]
pub fn should_clear_buffer(buffered_ms: f64) -> bool {
    buffered_ms > MAX_BUFFERED_MS
}

/// Converts interleaved samples between formats: sample type, channel layout
/// and sample rate.
///
/// Returns `None` when either format is not supported by
/// [`AudioFormatSpec::is_supported`] (only 16-bit PCM and 32-bit float are).
/// Same-rate, same-layout, same-type conversions round-trip exactly.
#[must_use]
pub fn convert_interleaved(
    data: &[u8],
    from: AudioFormatSpec,
    to: AudioFormatSpec,
) -> Option<Vec<u8>> {
    if !from.is_supported() || !to.is_supported() {
        return None;
    }
    if from == to {
        // Skip the decode/encode round trip so the common path is bit exact.
        return Some(data.to_vec());
    }
    let samples = decode_samples(data, from)?;
    let from_channels = usize::from(from.channels.max(1));
    let to_channels = usize::from(to.channels.max(1));
    let remixed = remix_channels(&samples, from_channels, to_channels);
    let resampled = resample(&remixed, to_channels, from.sample_rate, to.sample_rate);
    encode_samples(&resampled, to)
}

fn decode_samples(data: &[u8], format: AudioFormatSpec) -> Option<Vec<f32>> {
    match (format.is_float, format.bits_per_sample) {
        (true, 32) => Some(
            data.chunks_exact(4)
                .map(|sample| f32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]))
                .collect(),
        ),
        (false, 16) => Some(
            data.chunks_exact(2)
                .map(|sample| f32::from(i16::from_le_bytes([sample[0], sample[1]])) / 32_768.0)
                .collect(),
        ),
        _ => None,
    }
}

fn encode_samples(samples: &[f32], format: AudioFormatSpec) -> Option<Vec<u8>> {
    match (format.is_float, format.bits_per_sample) {
        (true, 32) => {
            let mut output = Vec::with_capacity(samples.len() * 4);
            for sample in samples {
                output.extend_from_slice(&sample.to_le_bytes());
            }
            Some(output)
        }
        (false, 16) => {
            let mut output = Vec::with_capacity(samples.len() * 2);
            for sample in samples {
                let scaled = f64::from(sample.clamp(-1.0, 1.0)) * 32_767.0;
                #[allow(clippy::cast_possible_truncation)] // clamped to the i16 range
                let scaled = scaled.round_ties_even() as i16;
                output.extend_from_slice(&scaled.to_le_bytes());
            }
            Some(output)
        }
        _ => None,
    }
}

#[allow(clippy::cast_precision_loss)] // channel counts are tiny
fn remix_channels(samples: &[f32], from_channels: usize, to_channels: usize) -> Vec<f32> {
    if from_channels == to_channels || from_channels == 0 {
        return samples.to_vec();
    }
    let frames = samples.len() / from_channels;
    let mut output = Vec::with_capacity(frames * to_channels);
    for frame in samples.chunks_exact(from_channels) {
        if to_channels == 1 {
            // Downmix to mono by averaging, so no channel is lost.
            let sum: f32 = frame.iter().sum();
            output.push(sum / from_channels as f32);
        } else {
            // Upmix (or reorder) by cycling through the source channels.
            for channel in 0..to_channels {
                output.push(frame[channel % from_channels]);
            }
        }
    }
    output
}

#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
// Frame indices are audio-sized (far below 2^53) and fit in usize.
fn resample(samples: &[f32], channels: usize, from_rate: u32, to_rate: u32) -> Vec<f32> {
    if from_rate == to_rate || from_rate == 0 || to_rate == 0 || channels == 0 {
        return samples.to_vec();
    }
    let frames = samples.len() / channels;
    if frames == 0 {
        return Vec::new();
    }

    let output_frames = usize::try_from(
        u64::try_from(frames).unwrap_or(u64::MAX) * u64::from(to_rate) / u64::from(from_rate),
    )
    .unwrap_or(0);
    let ratio = f64::from(from_rate) / f64::from(to_rate);
    let mut output = Vec::with_capacity(output_frames * channels);

    for output_index in 0..output_frames {
        let position = output_index as f64 * ratio;
        let base = position.floor() as usize;
        let fraction = (position - base as f64) as f32;
        let next = (base + 1).min(frames - 1);
        for channel in 0..channels {
            let first = samples[base * channels + channel];
            let second = samples[next * channels + channel];
            output.push(first + (second - first) * fraction);
        }
    }
    output
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn float_bytes(samples: &[f32]) -> Vec<u8> {
        samples
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect()
    }

    fn pcm16_bytes(samples: &[i16]) -> Vec<u8> {
        samples
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect()
    }

    fn decode_float(data: &[u8]) -> Vec<f32> {
        data.chunks_exact(4)
            .map(|sample| f32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]))
            .collect()
    }

    fn decode_pcm16(data: &[u8]) -> Vec<i16> {
        data.chunks_exact(2)
            .map(|sample| i16::from_le_bytes([sample[0], sample[1]]))
            .collect()
    }

    #[test]
    fn wire_encoding_matches_the_reference_rule() {
        // 32 bits wins over the actual encoding, like the C# ternary.
        assert_eq!(wire_encoding(32, false), IEEE_FLOAT_FORMAT);
        assert_eq!(wire_encoding(32, true), IEEE_FLOAT_FORMAT);
        assert_eq!(wire_encoding(16, true), IEEE_FLOAT_FORMAT);
        assert_eq!(wire_encoding(16, false), PCM_FORMAT);
        assert_eq!(wire_encoding(24, false), PCM_FORMAT);
    }

    #[test]
    fn format_geometry_matches_the_process_loopback_request() {
        // WAVEFORMATEXTENSIBLE: 2 channels * 32 bits = 8 byte frames.
        let format = AudioFormatSpec::ieee_float(48_000, 2, 32);
        assert_eq!(format.block_align(), 8);
        assert_eq!(format.bytes_per_second(), 384_000);
        assert_eq!(format.frame_bytes(), 8);
        assert_eq!(format.wire_encoding(), IEEE_FLOAT_FORMAT);

        let fallback = AudioFormatSpec::ieee_float(44_100, 2, 32);
        assert_eq!(fallback.block_align(), 8);
        assert_eq!(fallback.bytes_per_second(), 352_800);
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
        let spec = spec_from_chunk(&chunk);
        assert!(spec.is_float, "32 bits is treated as float");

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
        assert_eq!(spec.sample_rate, DEFAULT_SAMPLE_RATE);
        assert_eq!(spec.channels, 1);
        assert_eq!(spec.bits_per_sample, 0);
    }

    #[test]
    fn captured_chunk_maps_every_header_field() {
        let format = AudioFormatSpec::ieee_float(48_000, 2, 32);
        let chunk = captured_chunk(vec![1, 2, 3, 4], format, AudioSourceType::DESKTOP, 42);
        assert_eq!(chunk.data, vec![1, 2, 3, 4]);
        assert_eq!(chunk.sample_rate, 48_000);
        assert_eq!(chunk.channels, 2);
        assert_eq!(chunk.bits_per_sample, 32);
        assert_eq!(chunk.audio_format, IEEE_FLOAT_FORMAT);
        assert_eq!(chunk.source, AudioSourceType::DESKTOP);
        assert_eq!(chunk.timestamp, 42);
    }

    #[test]
    fn timestamps_match_unix_epoch_milliseconds() {
        assert_eq!(unix_millis(UNIX_EPOCH), 0);
        assert_eq!(
            unix_millis(UNIX_EPOCH + std::time::Duration::from_millis(1_500)),
            1_500
        );
        assert_eq!(
            unix_millis(UNIX_EPOCH - std::time::Duration::from_millis(500)),
            -500
        );
        // Sub-millisecond precision is truncated, like ToUnixTimeMilliseconds.
        assert_eq!(
            unix_millis(UNIX_EPOCH + std::time::Duration::from_micros(1_999)),
            1
        );
    }

    #[test]
    fn volume_is_clamped() {
        assert_eq!(clamp_volume(-1.0), 0.0);
        assert_eq!(clamp_volume(0.5), 0.5);
        assert_eq!(clamp_volume(2.0), 1.0);
        assert!(clamp_volume(f32::NAN).is_nan());
    }

    #[test]
    fn float_volume_scales_each_sample() {
        let mut data = float_bytes(&[0.5, -0.5, 2.0]);
        apply_volume(&mut data, IEEE_FLOAT_FORMAT, 32, 0.5);
        assert_eq!(decode_float(&data), vec![0.25, -0.25, 1.0]);
    }

    #[test]
    fn pcm16_volume_rounds_half_to_even() {
        let mut data = pcm16_bytes(&[3, 5, 1, -3]);
        apply_volume(&mut data, PCM_FORMAT, 16, 0.5);
        // Math.Round(1.5) = 2, Math.Round(2.5) = 2, Math.Round(0.5) = 0,
        // Math.Round(-1.5) = -2.
        assert_eq!(decode_pcm16(&data), vec![2, 2, 0, -2]);
    }

    #[test]
    fn pcm16_volume_clips_to_the_sample_range() {
        let mut data = pcm16_bytes(&[20_000, -20_000]);
        apply_volume(&mut data, PCM_FORMAT, 16, 2.0);
        assert_eq!(decode_pcm16(&data), vec![i16::MAX, i16::MIN]);
    }

    #[test]
    fn thirty_two_bit_integer_data_is_scaled_as_float() {
        // The reference decides by bit depth, not by the declared encoding.
        let mut data = float_bytes(&[0.5, -0.5]);
        apply_volume(&mut data, PCM_FORMAT, 32, 0.5);
        assert_eq!(decode_float(&data), vec![0.25, -0.25]);
    }

    #[test]
    fn inaudible_volume_silences_the_chunk() {
        let mut floats = float_bytes(&[0.5, -0.5]);
        apply_volume(&mut floats, IEEE_FLOAT_FORMAT, 32, SILENCE_VOLUME);
        assert_eq!(floats, vec![0; floats.len()]);

        let mut pcm = pcm16_bytes(&[100, -100]);
        apply_volume(&mut pcm, PCM_FORMAT, 16, 0.0);
        assert_eq!(pcm, vec![0; pcm.len()]);
    }

    #[test]
    fn unity_volume_leaves_the_chunk_untouched() {
        let original = float_bytes(&[0.5, -0.5, 0.123_456]);
        let mut data = original.clone();
        apply_volume(&mut data, IEEE_FLOAT_FORMAT, 32, 0.999_5);
        assert_eq!(data, original);
    }

    #[test]
    fn volume_ignores_trailing_partial_samples() {
        let mut data = float_bytes(&[0.5]);
        data.push(0xAA);
        apply_volume(&mut data, IEEE_FLOAT_FORMAT, 32, 0.5);
        assert_eq!(data[4], 0xAA);
        assert_eq!(decode_float(&data[..4]), vec![0.25]);
    }

    #[test]
    fn buffer_policy_matches_the_80ms_threshold() {
        assert!(!should_clear_buffer(0.0));
        assert!(!should_clear_buffer(MAX_BUFFERED_MS));
        assert!(should_clear_buffer(MAX_BUFFERED_MS + 0.1));
    }

    #[test]
    fn buffered_duration_uses_the_format_byte_rate() {
        let format = AudioFormatSpec::ieee_float(48_000, 2, 32);
        // 384 000 bytes/s: 19 200 bytes are 50 ms.
        assert!((chunk_duration_ms(19_200, format) - 50.0).abs() < f64::EPSILON);
        assert_eq!(truncate_millis(50.9), 50);
        assert_eq!(truncate_millis(-0.5), 0);
        assert_eq!(truncate_millis(f64::NAN), 0);
    }

    #[test]
    fn identical_formats_round_trip_exactly() {
        let format = AudioFormatSpec::ieee_float(48_000, 2, 32);
        let samples = [0.25_f32, -0.5, 0.75, 1.0, -1.0, 0.0];
        let data = float_bytes(&samples);
        let converted = convert_interleaved(&data, format, format).unwrap();
        assert_eq!(converted, data);

        let pcm = AudioFormatSpec::pcm(48_000, 1, 16);
        let data = pcm16_bytes(&[0, 1, -1, i16::MAX, i16::MIN]);
        assert_eq!(convert_interleaved(&data, pcm, pcm).unwrap(), data);
    }

    #[test]
    fn pcm16_mono_is_upmixed_to_float_stereo() {
        let from = AudioFormatSpec::pcm(48_000, 1, 16);
        let to = AudioFormatSpec::ieee_float(48_000, 2, 32);
        let converted = convert_interleaved(&pcm16_bytes(&[16_384, -32_768]), from, to).unwrap();
        assert_eq!(decode_float(&converted), vec![0.5, 0.5, -1.0, -1.0]);
    }

    #[test]
    fn stereo_is_downmixed_to_mono_by_averaging() {
        let from = AudioFormatSpec::ieee_float(48_000, 2, 32);
        let to = AudioFormatSpec::ieee_float(48_000, 1, 32);
        let converted = convert_interleaved(&float_bytes(&[0.25, 0.75]), from, to).unwrap();
        assert_eq!(decode_float(&converted), vec![0.5]);
    }

    #[test]
    fn resampling_preserves_duration() {
        let from = AudioFormatSpec::ieee_float(48_000, 1, 32);
        let to = AudioFormatSpec::ieee_float(24_000, 1, 32);
        let input = float_bytes(&[0.0, 1.0, 0.0, -1.0]);
        let converted = convert_interleaved(&input, from, to).unwrap();
        // 4 frames at 48 kHz are 2 frames at 24 kHz.
        assert_eq!(converted.len(), 2 * 4);
        let samples = decode_float(&converted);
        // Linear interpolation at positions 0 and 2.
        assert_eq!(samples, vec![0.0, 0.0]);
    }

    #[test]
    fn float_stereo_is_converted_to_pcm16() {
        let from = AudioFormatSpec::ieee_float(48_000, 2, 32);
        let to = AudioFormatSpec::pcm(48_000, 2, 16);
        let converted = convert_interleaved(&float_bytes(&[0.5, -1.0]), from, to).unwrap();
        // 0.5 * 32767 = 16383.5 rounds half to even: 16384.
        assert_eq!(decode_pcm16(&converted), vec![16_384, -32_767]);
    }

    #[test]
    fn unsupported_formats_are_rejected() {
        let unsupported = AudioFormatSpec::pcm(48_000, 2, 24);
        let supported = AudioFormatSpec::ieee_float(48_000, 2, 32);
        assert_eq!(convert_interleaved(&[0; 8], unsupported, supported), None);
        assert_eq!(convert_interleaved(&[0; 8], supported, unsupported), None);
    }
}
