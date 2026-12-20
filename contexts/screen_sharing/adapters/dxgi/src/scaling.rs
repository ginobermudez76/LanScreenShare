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
    source_size: (usize, usize),
    target_size: (usize, usize),
) -> Vec<u8> {
    let (width, height) = source_size;
    let (target_width, target_height) = target_size;
    let Some((source_len, target_len)) =
        validate_bilinear_buffers(source, source_size, target_size)
    else {
        return Vec::new();
    };
    if width == target_width && height == target_height {
        return source[..source_len].to_vec();
    }

    let mut scaled = vec![0_u8; target_len];
    for y in 0..target_height {
        let (y0, y1, weight_y) = bilinear_axis(y, height, target_height);
        for x in 0..target_width {
            let (x0, x1, weight_x) = bilinear_axis(x, width, target_width);
            let target_offset = (y * target_width + x) * 4;
            blend_bilinear_pixel(
                source,
                width,
                ((x0, x1, weight_x), (y0, y1, weight_y)),
                &mut scaled[target_offset..target_offset + 4],
            );
        }
    }
    scaled
}

fn validate_bilinear_buffers(
    source: &[u8],
    (width, height): (usize, usize),
    (target_width, target_height): (usize, usize),
) -> Option<(usize, usize)> {
    if [width, height, target_width, target_height].contains(&0) {
        return None;
    }
    let source_len = width.checked_mul(height)?.checked_mul(4)?;
    if source.len() < source_len {
        return None;
    }
    let target_len = target_width.checked_mul(target_height)?.checked_mul(4)?;
    Some((source_len, target_len))
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn bilinear_axis(coord: usize, src_len: usize, dst_len: usize) -> (usize, usize, f64) {
    let last = src_len - 1;
    let src = (coord as f64 + 0.5) * src_len as f64 / dst_len as f64 - 0.5;
    let i0 = src.floor().clamp(0.0, last as f64);
    let i1 = (i0 + 1.0).min(last as f64);
    let weight = (src - i0).clamp(0.0, 1.0);
    (i0 as usize, i1 as usize, weight)
}

fn blend_bilinear_pixel(
    source: &[u8],
    width: usize,
    ((x0, x1, weight_x), (y0, y1, weight_y)): ((usize, usize, f64), (usize, usize, f64)),
    dst: &mut [u8],
) {
    let tl = &source[(y0 * width + x0) * 4..];
    let tr = &source[(y0 * width + x1) * 4..];
    let bl = &source[(y1 * width + x0) * 4..];
    let br = &source[(y1 * width + x1) * 4..];
    for channel in 0..4 {
        let top =
            f64::from(tl[channel]) + (f64::from(tr[channel]) - f64::from(tl[channel])) * weight_x;
        let bottom =
            f64::from(bl[channel]) + (f64::from(br[channel]) - f64::from(bl[channel])) * weight_x;
        dst[channel] = to_u8(top + (bottom - top) * weight_y);
    }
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

        assert_eq!(scale_bgra_bilinear(&source, (2, 1), (2, 1)), source);
    }

    #[test]
    fn solid_colors_survive_down_and_up_scaling() {
        let solid = [10_u8, 20, 30, 255].repeat(4);

        let down = scale_bgra_bilinear(&solid, (2, 2), (1, 1));
        assert_eq!(down, [10, 20, 30, 255]);

        let single = [10_u8, 20, 30, 255];
        let up = scale_bgra_bilinear(&single, (1, 1), (2, 2));
        assert_eq!(up, [10, 20, 30, 255].repeat(4));
    }

    #[test]
    fn downscaling_averages_neighboring_pixels() {
        let source = [
            0, 0, 0, 255, 100, 100, 100, 255, 200, 200, 200, 255, 40, 40, 40, 255,
        ];

        let scaled = scale_bgra_bilinear(&source, (2, 2), (1, 1));

        assert_eq!(scaled, [85, 85, 85, 255]);
    }

    #[test]
    fn invalid_inputs_return_empty_buffers() {
        assert_eq!(scale_bgra_bilinear(&[], (0, 0), (1, 1)), Vec::<u8>::new());
        assert_eq!(
            scale_bgra_bilinear(&[1, 2, 3, 4], (1, 1), (0, 1)),
            Vec::<u8>::new()
        );
        assert_eq!(
            scale_bgra_bilinear(&[1, 2], (1, 1), (2, 2)),
            Vec::<u8>::new()
        );
    }
}
