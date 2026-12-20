//! Interleaved PCM sample type, channel layout, and sample-rate conversion.

use super::AudioFormatSpec;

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
    let from_channels = usize::from(from.channels.max(1));
    let to_channels = usize::from(to.channels.max(1));

    InterleavedSamples::decode(RawPcmBytes(data), from)?
        .remix(ChannelRemix {
            from_channels,
            to_channels,
        })
        .resample(ResampleSpec {
            channels: to_channels,
            from_rate: from.sample_rate,
            to_rate: to.sample_rate,
        })
        .encode(to)
}

#[derive(Clone, Copy)]
struct RawPcmBytes<'a>(&'a [u8]);

#[derive(Clone, Copy)]
struct ChannelRemix {
    from_channels: usize,
    to_channels: usize,
}

#[derive(Clone, Copy)]
struct ResampleSpec {
    channels: usize,
    from_rate: u32,
    to_rate: u32,
}

impl ResampleSpec {
    fn requires_resampling(self) -> bool {
        if self.channels == 0 || self.from_rate == self.to_rate {
            return false;
        }
        self.from_rate > 0 && self.to_rate > 0
    }
}

struct InterleavedSamples(Vec<f32>);

impl InterleavedSamples {
    fn decode(raw: RawPcmBytes<'_>, format: AudioFormatSpec) -> Option<Self> {
        match (format.is_float, format.bits_per_sample) {
            (true, 32) => Some(Self(
                raw.0
                    .chunks_exact(4)
                    .map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
                    .collect(),
            )),
            (false, 16) => Some(Self(
                raw.0
                    .chunks_exact(2)
                    .map(|s| f32::from(i16::from_le_bytes([s[0], s[1]])) / 32_768.0)
                    .collect(),
            )),
            _ => None,
        }
    }

    #[allow(clippy::cast_precision_loss)] // channel counts are tiny
    fn remix(self, remix: ChannelRemix) -> Self {
        if remix.from_channels == remix.to_channels || remix.from_channels == 0 {
            return self;
        }
        let frames = self.0.len() / remix.from_channels;
        let mut output = Vec::with_capacity(frames * remix.to_channels);
        for frame in self.0.chunks_exact(remix.from_channels) {
            if remix.to_channels == 1 {
                let sum: f32 = frame.iter().sum();
                output.push(sum / remix.from_channels as f32);
            } else {
                for channel in 0..remix.to_channels {
                    output.push(frame[channel % remix.from_channels]);
                }
            }
        }
        Self(output)
    }

    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    fn resample(self, spec: ResampleSpec) -> Self {
        if !spec.requires_resampling() {
            return self;
        }
        let frames = self.0.len() / spec.channels;
        if frames == 0 {
            return Self(Vec::new());
        }

        let output_frames = usize::try_from(
            u64::try_from(frames).unwrap_or(u64::MAX) * u64::from(spec.to_rate)
                / u64::from(spec.from_rate),
        )
        .unwrap_or(0);
        let ratio = f64::from(spec.from_rate) / f64::from(spec.to_rate);
        let mut output = Vec::with_capacity(output_frames * spec.channels);

        for output_index in 0..output_frames {
            let position = output_index as f64 * ratio;
            let base = position.floor() as usize;
            let fraction = (position - base as f64) as f32;
            let next = (base + 1).min(frames - 1);
            for channel in 0..spec.channels {
                let first = self.0[base * spec.channels + channel];
                let second = self.0[next * spec.channels + channel];
                output.push(first + (second - first) * fraction);
            }
        }
        Self(output)
    }

    fn encode(&self, format: AudioFormatSpec) -> Option<Vec<u8>> {
        match (format.is_float, format.bits_per_sample) {
            (true, 32) => {
                let mut output = Vec::with_capacity(self.0.len() * 4);
                for sample in &self.0 {
                    output.extend_from_slice(&sample.to_le_bytes());
                }
                Some(output)
            }
            (false, 16) => {
                let mut output = Vec::with_capacity(self.0.len() * 2);
                for sample in &self.0 {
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
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    struct EncodedAudio(Vec<u8>);

    impl EncodedAudio {
        fn f32<const N: usize>(samples: [f32; N]) -> Self {
            Self(samples.into_iter().flat_map(f32::to_le_bytes).collect())
        }

        fn pcm16<const N: usize>(samples: [i16; N]) -> Self {
            Self(samples.into_iter().flat_map(i16::to_le_bytes).collect())
        }

        fn decode_f32(&self) -> Vec<f32> {
            self.0
                .chunks_exact(4)
                .map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
                .collect()
        }

        fn decode_pcm16(&self) -> Vec<i16> {
            self.0
                .chunks_exact(2)
                .map(|s| i16::from_le_bytes([s[0], s[1]]))
                .collect()
        }
    }

    #[test]
    fn identical_formats_round_trip_exactly() {
        let format = AudioFormatSpec::ieee_float(48_000, 2, 32);
        let float_data = EncodedAudio::f32([0.25, -0.5, 0.75, 1.0, -1.0, 0.0]);
        assert_eq!(
            convert_interleaved(&float_data.0, format, format).unwrap(),
            float_data.0
        );

        let pcm = AudioFormatSpec::pcm(48_000, 1, 16);
        let pcm_data = EncodedAudio::pcm16([0, 1, -1, i16::MAX, i16::MIN]);
        assert_eq!(
            convert_interleaved(&pcm_data.0, pcm, pcm).unwrap(),
            pcm_data.0
        );
    }

    #[test]
    fn pcm16_mono_is_upmixed_to_float_stereo() {
        let from = AudioFormatSpec::pcm(48_000, 1, 16);
        let to = AudioFormatSpec::ieee_float(48_000, 2, 32);
        let input = EncodedAudio::pcm16([16_384, -32_768]);
        let converted = EncodedAudio(convert_interleaved(&input.0, from, to).unwrap());
        assert_eq!(converted.decode_f32(), vec![0.5, 0.5, -1.0, -1.0]);
    }

    #[test]
    fn stereo_is_downmixed_to_mono_by_averaging() {
        let from = AudioFormatSpec::ieee_float(48_000, 2, 32);
        let to = AudioFormatSpec::ieee_float(48_000, 1, 32);
        let input = EncodedAudio::f32([0.25, 0.75]);
        let converted = EncodedAudio(convert_interleaved(&input.0, from, to).unwrap());
        assert_eq!(converted.decode_f32(), vec![0.5]);
    }

    #[test]
    fn resampling_preserves_duration() {
        let from = AudioFormatSpec::ieee_float(48_000, 1, 32);
        let to = AudioFormatSpec::ieee_float(24_000, 1, 32);
        let input = EncodedAudio::f32([0.0, 1.0, 0.0, -1.0]);
        let converted = EncodedAudio(convert_interleaved(&input.0, from, to).unwrap());
        assert_eq!(
            (converted.0.len(), converted.decode_f32()),
            (8, vec![0.0, 0.0])
        );
    }

    #[test]
    fn float_stereo_is_converted_to_pcm16() {
        let from = AudioFormatSpec::ieee_float(48_000, 2, 32);
        let to = AudioFormatSpec::pcm(48_000, 2, 16);
        let input = EncodedAudio::f32([0.5, -1.0]);
        let converted = EncodedAudio(convert_interleaved(&input.0, from, to).unwrap());
        assert_eq!(converted.decode_pcm16(), vec![16_384, -32_767]);
    }

    #[test]
    fn unsupported_formats_are_rejected() {
        let unsupported = AudioFormatSpec::pcm(48_000, 2, 24);
        let supported = AudioFormatSpec::ieee_float(48_000, 2, 32);
        assert_eq!(
            (
                convert_interleaved(&[0; 8], unsupported, supported),
                convert_interleaved(&[0; 8], supported, unsupported),
            ),
            (None, None)
        );
    }
}
