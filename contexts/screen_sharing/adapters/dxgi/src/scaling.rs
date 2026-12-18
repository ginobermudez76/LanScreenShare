//! Pure BGRA scaling.
//!
//! The reference resizes with Skia (`SKFilterMode.Linear`) before encoding.
//! This port implements bilinear sampling over tightly packed BGRA rows; it
//! is intentionally a close approximation, not a bit-exact Skia clone.

/// Scales tightly packed BGRA pixels with bilinear sampling.
///
/// Returns an empty buffer when any dimension is zero or when `source` is
/// shorter than `width * height * 4`.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)] // coordinates are clamped first
pub fn scale_bgra_bilinear(
    source: &[u8],
    width: usize,
    height: usize,
    target_width: usize,
    target_height: usize,
) -> Vec<u8> {
    if width == 0 || height == 0 || target_width == 0 || target_height == 0 {
        return Vec::new();
    }
    let Some(source_len) = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
    else {
        return Vec::new();
    };
    if source.len() < source_len {
        return Vec::new();
    }
    if width == target_width && height == target_height {
        return source[..source_len].to_vec();
    }
    let Some(target_len) = target_width
        .checked_mul(target_height)
        .and_then(|pixels| pixels.checked_mul(4))
    else {
        return Vec::new();
    };

    let mut scaled = vec![0_u8; target_len];
    let last_x = width - 1;
    let last_y = height - 1;

    for y in 0..target_height {
        let source_y = (y as f64 + 0.5) * height as f64 / target_height as f64 - 0.5;
        let y0 = source_y.floor().clamp(0.0, last_y as f64);
        let y1 = (y0 + 1.0).min(last_y as f64);
        let weight_y = (source_y - y0).clamp(0.0, 1.0);
        let y0 = y0 as usize;
        let y1 = y1 as usize;

        for x in 0..target_width {
            let source_x = (x as f64 + 0.5) * width as f64 / target_width as f64 - 0.5;
            let x0 = source_x.floor().clamp(0.0, last_x as f64);
            let x1 = (x0 + 1.0).min(last_x as f64);
            let weight_x = (source_x - x0).clamp(0.0, 1.0);
            let x0 = x0 as usize;
            let x1 = x1 as usize;

            let target_offset = (y * target_width + x) * 4;
            for channel in 0..4 {
                let top_left = channel_value(source, width, x0, y0, channel);
                let top_right = channel_value(source, width, x1, y0, channel);
                let bottom_left = channel_value(source, width, x0, y1, channel);
                let bottom_right = channel_value(source, width, x1, y1, channel);

                let top = top_left + (top_right - top_left) * weight_x;
                let bottom = bottom_left + (bottom_right - bottom_left) * weight_x;
                scaled[target_offset + channel] = to_u8(top + (bottom - top) * weight_y);
            }
        }
    }
    scaled
}

fn channel_value(source: &[u8], width: usize, x: usize, y: usize, channel: usize) -> f64 {
    f64::from(source[(y * width + x) * 4 + channel])
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // rounded and clamped to a byte
fn to_u8(value: f64) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn identical_dimensions_return_the_source() {
        let source = [1, 2, 3, 4, 5, 6, 7, 8];

        assert_eq!(scale_bgra_bilinear(&source, 2, 1, 2, 1), source);
    }

    #[test]
    fn solid_colors_survive_down_and_up_scaling() {
        let solid = [10_u8, 20, 30, 255].repeat(4);

        let down = scale_bgra_bilinear(&solid, 2, 2, 1, 1);
        assert_eq!(down, [10, 20, 30, 255]);

        let single = [10_u8, 20, 30, 255];
        let up = scale_bgra_bilinear(&single, 1, 1, 2, 2);
        assert_eq!(up, [10, 20, 30, 255].repeat(4));
    }

    #[test]
    fn downscaling_averages_neighboring_pixels() {
        let source = [
            0, 0, 0, 255, 100, 100, 100, 255, 200, 200, 200, 255, 40, 40, 40, 255,
        ];

        let scaled = scale_bgra_bilinear(&source, 2, 2, 1, 1);

        assert_eq!(scaled, [85, 85, 85, 255]);
    }

    #[test]
    fn invalid_inputs_return_empty_buffers() {
        assert_eq!(scale_bgra_bilinear(&[], 0, 0, 1, 1), Vec::<u8>::new());
        assert_eq!(
            scale_bgra_bilinear(&[1, 2, 3, 4], 1, 1, 0, 1),
            Vec::<u8>::new()
        );
        assert_eq!(scale_bgra_bilinear(&[1, 2], 1, 1, 2, 2), Vec::<u8>::new());
    }
}
