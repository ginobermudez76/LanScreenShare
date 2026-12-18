//! BGRA stride handling and the reference dimension math.
//!
//! GPU staging textures are pitched: each row may be wider than
//! `width * 4`. These helpers repack rows into a tight buffer and reproduce
//! `ScreenCaptureServiceBase.ComputeTargetDimension`/`NeedsResize`.

/// Bytes per BGRA pixel.
pub const BGRA_PIXEL_BYTES: usize = 4;

/// Minimum resolution scale accepted by the reference.
pub const MIN_RESOLUTION_SCALE: f64 = 0.25;

/// Maximum resolution scale accepted by the reference.
pub const MAX_RESOLUTION_SCALE: f64 = 1.0;

/// Tightly packed row size for a BGRA image, or [`None`] on overflow.
#[must_use]
pub const fn bgra_row_bytes(width: usize) -> Option<usize> {
    width.checked_mul(BGRA_PIXEL_BYTES)
}

/// Copies `height` rows of `width` BGRA pixels from a pitched source.
///
/// The result is tightly packed (`width * 4` bytes per row). Rows that do not
/// fit in `source` are left zeroed, and a zero pitch produces an all-zero
/// buffer, so malformed metadata can never panic the capture thread.
#[must_use]
pub fn copy_bgra_rows(source: &[u8], row_pitch: usize, width: usize, height: usize) -> Vec<u8> {
    let Some(row_bytes) = bgra_row_bytes(width) else {
        return Vec::new();
    };
    let Some(total) = row_bytes.checked_mul(height) else {
        return Vec::new();
    };
    if total == 0 {
        return Vec::new();
    }

    let mut packed = vec![0_u8; total];
    if row_pitch == 0 {
        return packed;
    }

    for row in 0..height {
        let Some(source_start) = row.checked_mul(row_pitch) else {
            break;
        };
        let Some(source_end) = source_start.checked_add(row_bytes) else {
            break;
        };
        if source_end > source.len() {
            break;
        }
        let Some(destination_start) = row.checked_mul(row_bytes) else {
            break;
        };
        packed[destination_start..destination_start + row_bytes]
            .copy_from_slice(&source[source_start..source_end]);
    }
    packed
}

/// Resolution scale after the reference's clamp and percent quantization.
///
/// `ScreenCaptureServiceBase.ResolutionScale` stores whole percentages, so
/// `0.505` behaves like `0.51` and anything above `0.995` behaves like `1.0`.
#[must_use]
pub fn normalize_resolution_scale(scale: f64) -> f64 {
    if !scale.is_finite() {
        return MAX_RESOLUTION_SCALE;
    }
    (scale.clamp(MIN_RESOLUTION_SCALE, MAX_RESOLUTION_SCALE) * 100.0).round_ties_even() / 100.0
}

/// Reference `ComputeTargetDimension`: custom target first, then scaling.
///
/// The result is always even (`& ~1`) so video encoders see 4:2:0-friendly
/// dimensions. A scale outside `(0.2, 0.99)` means "no resize".
#[must_use]
#[allow(clippy::cast_possible_truncation)] // positive pixel dimensions
pub fn compute_target_dimension(custom_target: i32, original: i32, scale: f64) -> i32 {
    if custom_target > 0 {
        return custom_target & !1;
    }
    if scale > 0.2 && scale < 0.99 {
        return ((f64::from(original) * scale) as i32) & !1;
    }
    0
}

/// Reference `NeedsResize`: both targets must be positive and differ.
#[must_use]
pub fn needs_resize(target_width: i32, target_height: i32, width: i32, height: i32) -> bool {
    target_width > 0 && target_height > 0 && (target_width != width || target_height != height)
}

/// Final frame dimensions after applying a profile.
#[must_use]
pub fn scale_dimensions(
    width: i32,
    height: i32,
    scale: f64,
    custom_target_width: i32,
    custom_target_height: i32,
) -> (i32, i32) {
    let target_width = compute_target_dimension(custom_target_width, width, scale);
    let target_height = compute_target_dimension(custom_target_height, height, scale);
    if needs_resize(target_width, target_height, width, height) {
        (target_width, target_height)
    } else {
        (width, height)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn tight_rows_are_copied_verbatim() {
        let source = [1, 2, 3, 4, 5, 6, 7, 8];
        assert_eq!(copy_bgra_rows(&source, 8, 2, 1), source);
    }

    #[test]
    fn padded_rows_drop_the_stride_padding() {
        let source = [
            1, 2, 3, 4, 5, 6, 7, 8, 0xAA, 0xBB, 0xCC, 0xDD, 9, 10, 11, 12, 13, 14, 15, 16, 0xAA,
            0xBB, 0xCC, 0xDD,
        ];

        let packed = copy_bgra_rows(&source, 12, 2, 2);

        assert_eq!(
            packed,
            [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
        );
    }

    #[test]
    fn short_sources_leave_the_missing_rows_zeroed() {
        let source = [9, 9, 9, 9];

        let packed = copy_bgra_rows(&source, 4, 1, 3);

        assert_eq!(packed, [9, 9, 9, 9, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn zero_dimensions_or_pitch_produce_safe_buffers() {
        assert_eq!(copy_bgra_rows(&[1, 2, 3, 4], 4, 0, 1), Vec::<u8>::new());
        assert_eq!(copy_bgra_rows(&[1, 2, 3, 4], 4, 1, 0), Vec::<u8>::new());
        assert_eq!(copy_bgra_rows(&[1, 2, 3, 4], 0, 1, 1), [0, 0, 0, 0]);
    }

    #[test]
    fn resolution_scale_is_clamped_and_quantized_to_percent() {
        assert!((normalize_resolution_scale(1.5) - 1.0).abs() < f64::EPSILON);
        assert!((normalize_resolution_scale(0.1) - 0.25).abs() < f64::EPSILON);
        assert!((normalize_resolution_scale(0.505) - 0.5).abs() < f64::EPSILON);
        assert!((normalize_resolution_scale(0.996) - 1.0).abs() < f64::EPSILON);
        assert!((normalize_resolution_scale(f64::NAN) - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn target_dimension_prefers_custom_then_scale_and_forces_even() {
        assert_eq!(compute_target_dimension(101, 1920, 0.5), 100);
        assert_eq!(compute_target_dimension(0, 1920, 0.5), 960);
        assert_eq!(compute_target_dimension(0, 1919, 0.5), 958);
        assert_eq!(compute_target_dimension(0, 1920, 1.0), 0);
        assert_eq!(compute_target_dimension(0, 1920, 0.2), 0);
        assert_eq!(compute_target_dimension(0, 1920, 0.99), 0);
    }

    #[test]
    fn scale_dimensions_keeps_native_size_when_nothing_changes() {
        assert_eq!(scale_dimensions(1920, 1080, 1.0, 0, 0), (1920, 1080));
        assert_eq!(scale_dimensions(1920, 1080, 0.5, 0, 0), (960, 540));
        assert_eq!(scale_dimensions(1920, 1080, 0.5, 640, 0), (640, 540));
        assert_eq!(scale_dimensions(1920, 1080, 1.0, 1920, 1080), (1920, 1080));
    }
}
