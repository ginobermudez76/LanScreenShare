//! In-place playback volume curve ported from `WasapiAudioPlayerService`.

use audio_domain::protocol::CapturedAudioChunk;

use super::IEEE_FLOAT_FORMAT;

/// Volume at or below which the reference replaces a chunk with silence.
pub const SILENCE_VOLUME: f32 = 0.001;

/// Sample container encoding used for volume scaling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SampleEncoding {
    /// Wire audio format tag (`1` PCM or `3` IEEE float).
    pub audio_format: i16,
    /// Declared bits per sample.
    pub bits_per_sample: i32,
}

impl SampleEncoding {
    /// Reads sample encoding headers from a chunk.
    #[must_use]
    pub const fn from_chunk(chunk: &CapturedAudioChunk) -> Self {
        Self {
            audio_format: chunk.audio_format,
            bits_per_sample: chunk.bits_per_sample,
        }
    }

    /// Whether samples are scaled as 32-bit floats under the reference rules.
    #[must_use]
    pub const fn uses_float_samples(self) -> bool {
        self.audio_format == IEEE_FLOAT_FORMAT || self.bits_per_sample == 32
    }
}

/// Linear playback gain in `[0.0, 1.0]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VolumeLevel(f32);

impl VolumeLevel {
    /// Full-scale unity volume (`1.0`).
    pub const UNITY: Self = Self(1.0);
    /// Muted volume (`0.0`).
    pub const MUTED: Self = Self(0.0);

    /// Clamps `volume` to `[0.0, 1.0]` like `Math.Clamp(volume, 0, 1)`.
    #[must_use]
    pub fn clamped(volume: f32) -> Self {
        Self(volume.clamp(0.0, 1.0))
    }

    /// Underlying `f32` gain.
    #[must_use]
    pub const fn raw(self) -> f32 {
        self.0
    }

    /// Whether the gain is at or below [`SILENCE_VOLUME`].
    #[must_use]
    pub fn is_silent(self) -> bool {
        self.0 <= SILENCE_VOLUME
    }

    /// Whether the gain is within [`SILENCE_VOLUME`] of `1.0`.
    #[must_use]
    pub fn is_unity(self) -> bool {
        (self.0 - 1.0).abs() < SILENCE_VOLUME
    }
}

impl Default for VolumeLevel {
    fn default() -> Self {
        Self::UNITY
    }
}

/// In-place volume, ported from `WasapiAudioPlayerService.ApplyVolume`.
///
/// A volume at or below [`SILENCE_VOLUME`] zeroes the data, a volume within
/// `0.001` of `1.0` leaves it untouched, and anything else scales samples:
/// 32-bit/float streams are scaled as `f32`, everything else as `i16` PCM.
/// Trailing bytes that do not form a whole sample are left untouched, like
/// `MemoryMarshal.Cast`.
pub fn apply_volume(data: &mut [u8], encoding: SampleEncoding, volume: VolumeLevel) {
    SampleBytesMut(data).scale(encoding, volume);
}

struct SampleBytesMut<'a>(&'a mut [u8]);

impl SampleBytesMut<'_> {
    fn scale(&mut self, encoding: SampleEncoding, volume: VolumeLevel) {
        if volume.is_silent() {
            self.0.fill(0);
            return;
        }
        if volume.is_unity() {
            return;
        }
        if encoding.uses_float_samples() {
            self.scale_f32(volume);
        } else {
            self.scale_pcm16(volume);
        }
    }

    fn scale_f32(&mut self, volume: VolumeLevel) {
        let gain = volume.raw();
        for sample in self.0.chunks_exact_mut(4) {
            let value = f32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]) * gain;
            sample.copy_from_slice(&value.to_le_bytes());
        }
    }

    fn scale_pcm16(&mut self, volume: VolumeLevel) {
        let gain = f64::from(volume.raw());
        for sample in self.0.chunks_exact_mut(2) {
            let value = i16::from_le_bytes([sample[0], sample[1]]);
            let scaled = (f64::from(value) * gain).round_ties_even();
            let clamped = scaled.clamp(f64::from(i16::MIN), f64::from(i16::MAX));
            #[allow(clippy::cast_possible_truncation)] // clamped to the i16 range
            let scaled = clamped as i16;
            sample.copy_from_slice(&scaled.to_le_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::PCM_FORMAT;
    use super::*;

    struct TestBuffer(Vec<u8>);

    impl TestBuffer {
        fn from_f32<const N: usize>(samples: [f32; N]) -> Self {
            Self(samples.into_iter().flat_map(f32::to_le_bytes).collect())
        }

        fn from_pcm16<const N: usize>(samples: [i16; N]) -> Self {
            Self(samples.into_iter().flat_map(i16::to_le_bytes).collect())
        }

        fn to_f32(&self) -> Vec<f32> {
            self.0
                .chunks_exact(4)
                .map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
                .collect()
        }

        fn to_pcm16(&self) -> Vec<i16> {
            self.0
                .chunks_exact(2)
                .map(|s| i16::from_le_bytes([s[0], s[1]]))
                .collect()
        }
    }

    #[test]
    fn volume_is_clamped() {
        let clamped = [
            VolumeLevel::clamped(-1.0).raw(),
            VolumeLevel::clamped(0.5).raw(),
            VolumeLevel::clamped(2.0).raw(),
        ];
        assert_eq!(clamped, [0.0, 0.5, 1.0]);
        assert!(VolumeLevel::clamped(f32::NAN).raw().is_nan());
    }

    #[test]
    fn float_volume_scales_each_sample() {
        let mut buf = TestBuffer::from_f32([0.5, -0.5, 2.0]);
        let encoding = SampleEncoding {
            audio_format: IEEE_FLOAT_FORMAT,
            bits_per_sample: 32,
        };
        apply_volume(&mut buf.0, encoding, VolumeLevel::clamped(0.5));
        assert_eq!(buf.to_f32(), vec![0.25, -0.25, 1.0]);
    }

    #[test]
    fn pcm16_volume_rounds_half_to_even_and_clips_range() {
        let mut buf = TestBuffer::from_pcm16([3, 5, 1, -3]);
        let encoding = SampleEncoding {
            audio_format: PCM_FORMAT,
            bits_per_sample: 16,
        };
        apply_volume(&mut buf.0, encoding, VolumeLevel::clamped(0.5));
        assert_eq!(buf.to_pcm16(), vec![2, 2, 0, -2]);

        let mut overdrive = TestBuffer::from_pcm16([20_000, -20_000]);
        apply_volume(&mut overdrive.0, encoding, VolumeLevel(2.0));
        assert_eq!(overdrive.to_pcm16(), vec![i16::MAX, i16::MIN]);
    }

    #[test]
    fn thirty_two_bit_integer_data_is_scaled_as_float() {
        let mut buf = TestBuffer::from_f32([0.5, -0.5]);
        let encoding = SampleEncoding {
            audio_format: PCM_FORMAT,
            bits_per_sample: 32,
        };
        apply_volume(&mut buf.0, encoding, VolumeLevel::clamped(0.5));
        assert_eq!(buf.to_f32(), vec![0.25, -0.25]);
    }

    #[test]
    fn inaudible_volume_silences_the_chunk() {
        let mut floats = TestBuffer::from_f32([0.5, -0.5]);
        let float_encoding = SampleEncoding {
            audio_format: IEEE_FLOAT_FORMAT,
            bits_per_sample: 32,
        };
        apply_volume(
            &mut floats.0,
            float_encoding,
            VolumeLevel::clamped(SILENCE_VOLUME),
        );
        assert_eq!(floats.0, vec![0; floats.0.len()]);

        let mut pcm = TestBuffer::from_pcm16([100, -100]);
        let pcm_encoding = SampleEncoding {
            audio_format: PCM_FORMAT,
            bits_per_sample: 16,
        };
        apply_volume(&mut pcm.0, pcm_encoding, VolumeLevel::MUTED);
        assert_eq!(pcm.0, vec![0; pcm.0.len()]);
    }

    #[test]
    fn unity_volume_and_trailing_partial_bytes_stay_untouched() {
        let original = TestBuffer::from_f32([0.5, -0.5, 0.123_456]);
        let mut unity = TestBuffer(original.0.clone());
        let encoding = SampleEncoding {
            audio_format: IEEE_FLOAT_FORMAT,
            bits_per_sample: 32,
        };
        apply_volume(&mut unity.0, encoding, VolumeLevel::clamped(0.999_5));
        assert_eq!(unity.0, original.0);

        let mut partial = TestBuffer::from_f32([0.5]);
        partial.0.push(0xAA);
        apply_volume(&mut partial.0, encoding, VolumeLevel::clamped(0.5));
        assert_eq!(
            (partial.0[4], TestBuffer(partial.0[..4].to_vec()).to_f32()),
            (0xAA, vec![0.25])
        );
    }
}
