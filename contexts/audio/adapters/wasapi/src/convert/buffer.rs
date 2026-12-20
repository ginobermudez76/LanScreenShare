//! Playback queue duration and 80 ms overflow policy.

use super::AudioFormatSpec;

/// Buffered audio (ms) above which the reference drops the queue on enqueue.
pub const MAX_BUFFERED_MS: f64 = 80.0;

/// Buffered audio duration in milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BufferDurationMs(pub f64);

impl BufferDurationMs {
    /// Computes the duration of `data` encoded with `format`.
    #[must_use]
    pub fn from_chunk_bytes(data: &[u8], format: AudioFormatSpec) -> Self {
        let bytes_per_second = format.bytes_per_second();
        if bytes_per_second == 0 {
            return Self(0.0);
        }
        #[allow(clippy::cast_precision_loss)] // audio buffers are far below 2^53
        let data_len = data.len() as f64;
        Self(data_len * 1000.0 / f64::from(bytes_per_second))
    }

    /// Underlying `f64` millisecond count.
    #[must_use]
    pub const fn as_f64(self) -> f64 {
        self.0
    }

    /// Truncates to an integer like `(int)TotalMilliseconds`.
    #[must_use]
    pub fn truncated_i32(self) -> i32 {
        if !self.0.is_finite() {
            return 0;
        }
        #[allow(clippy::cast_possible_truncation)] // matches the reference cast
        let truncated = self.0 as i32;
        truncated
    }

    /// Whether the playback queue must be dropped before enqueueing more audio.
    #[must_use]
    pub fn should_clear_buffer(self) -> bool {
        self.0 > MAX_BUFFERED_MS
    }

    /// Adds two buffered durations.
    #[must_use]
    pub fn plus(self, other: Self) -> Self {
        Self(self.0 + other.0)
    }

    /// Subtracts `other`, clamping at zero.
    #[must_use]
    pub fn saturating_sub(self, other: Self) -> Self {
        Self((self.0 - other.0).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_policy_matches_the_80ms_threshold() {
        assert!(!BufferDurationMs(0.0).should_clear_buffer());
        assert!(!BufferDurationMs(MAX_BUFFERED_MS).should_clear_buffer());
        assert!(BufferDurationMs(MAX_BUFFERED_MS + 0.1).should_clear_buffer());
    }

    #[test]
    fn buffered_duration_uses_the_format_byte_rate() {
        let format = AudioFormatSpec::ieee_float(48_000, 2, 32);
        // 384 000 bytes/s: 19 200 bytes are 50 ms.
        let sample = vec![0_u8; 19_200];
        let duration = BufferDurationMs::from_chunk_bytes(&sample, format);
        assert!((duration.as_f64() - 50.0).abs() < f64::EPSILON);
        let truncated = [
            BufferDurationMs(50.9).truncated_i32(),
            BufferDurationMs(-0.5).truncated_i32(),
            BufferDurationMs(f64::NAN).truncated_i32(),
        ];
        assert_eq!(truncated, [50, 0, 0]);
    }
}
