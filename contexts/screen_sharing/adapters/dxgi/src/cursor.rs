//! Cursor tracking, sprite extraction and compositing.
//!
//! Ports the platform-independent parts of `DxgiOutputSelector.cs`
//! (`CursorSample`, `CursorTrackingState`, `DxgiCursorTracker`) and
//! `CursorSpriteRenderer.cs` (`CursorPixelExtractor`). The GDI capture that
//! feeds the extractor lives in the Windows backend.

/// One observation of the system cursor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorSample {
    /// Whether the cursor is currently shown.
    pub is_visible: bool,
    /// Screen X position of the hotspot.
    pub x: i32,
    /// Screen Y position of the hotspot.
    pub y: i32,
    /// Native cursor handle as an integer.
    pub handle: usize,
}

/// State remembered between cursor observations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorTrackingState {
    /// Last observed X position.
    pub last_x: i32,
    /// Last observed Y position.
    pub last_y: i32,
    /// Last observed cursor handle.
    pub last_handle: usize,
    /// Whether the last observation was inside the captured output.
    pub was_inside: bool,
}

impl CursorTrackingState {
    /// The reference `CursorTrackingState.Initial` value.
    #[must_use]
    pub const fn initial() -> Self {
        Self {
            last_x: i32::MIN,
            last_y: i32::MIN,
            last_handle: 0,
            was_inside: false,
        }
    }
}

impl Default for CursorTrackingState {
    fn default() -> Self {
        Self::initial()
    }
}

/// Decides whether a cursor observation requires redrawing the frame.
///
/// Mirrors `DxgiCursorTracker.ShouldRedrawCursor`, including the single
/// exit frame emitted when the cursor leaves the captured output and the
/// single hide frame when it disappears inside it.
pub fn should_redraw_cursor(
    sample: &CursorSample,
    bounds: &super::output::DxgiOutputRect,
    state: &mut CursorTrackingState,
) -> bool {
    if !sample.is_visible {
        if !state.was_inside {
            return false;
        }
        state.was_inside = false;
        state.last_handle = 0;
        return true;
    }

    let is_inside = bounds.contains(sample.x, sample.y);
    if !is_inside {
        let just_exited = state.was_inside;
        update_state(sample, false, state);
        return just_exited;
    }

    let changed = !state.was_inside
        || sample.x != state.last_x
        || sample.y != state.last_y
        || sample.handle != state.last_handle;
    update_state(sample, true, state);
    changed
}

fn update_state(sample: &CursorSample, is_inside: bool, state: &mut CursorTrackingState) {
    state.was_inside = is_inside;
    state.last_x = sample.x;
    state.last_y = sample.y;
    state.last_handle = sample.handle;
}

/// Cursor masks extracted from the two GDI rendering passes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtractedCursorBuffers {
    /// Premultiplied BGRA color pixels.
    pub color_bgra: Vec<u8>,
    /// Opaque BGRA pixels that must be XOR-blended.
    pub xor_mask_bgra: Vec<u8>,
    /// Whether any XOR pixel was produced.
    pub has_xor_pixels: bool,
    /// Whether any visible pixel was produced.
    pub has_visible_pixels: bool,
}

/// Extracts color and XOR masks from the black/white background passes.
///
/// Port of `CursorPixelExtractor.ExtractDualPassSprites`. The two input
/// buffers hold the same cursor drawn over black and over white.
#[must_use]
pub fn extract_dual_pass_sprites(
    on_black_bgra: &[u8],
    on_white_bgra: &[u8],
    dimensions: (usize, usize),
) -> ExtractedCursorBuffers {
    let (width, height) = dimensions;
    let Some(expected_bytes) = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
    else {
        return ExtractedCursorBuffers::default();
    };
    if expected_bytes == 0 {
        return ExtractedCursorBuffers::default();
    }
    if on_black_bgra.len() < expected_bytes || on_white_bgra.len() < expected_bytes {
        return ExtractedCursorBuffers::default();
    }

    let mut extracted = ExtractedCursorBuffers {
        color_bgra: vec![0; expected_bytes],
        xor_mask_bgra: vec![0; expected_bytes],
        ..ExtractedCursorBuffers::default()
    };

    for offset in (0..expected_bytes).step_by(4) {
        classify_and_write_pixel(on_black_bgra, on_white_bgra, &mut extracted, offset);
    }
    extracted
}

fn classify_and_write_pixel(
    on_black: &[u8],
    on_white: &[u8],
    extracted: &mut ExtractedCursorBuffers,
    offset: usize,
) {
    let black = BgrPixel::read(on_black, offset);
    let white = BgrPixel::read(on_white, offset);

    if black.exceeds(white) {
        write_opaque_white(&mut extracted.xor_mask_bgra, offset);
        extracted.has_xor_pixels = true;
        extracted.has_visible_pixels = true;
        return;
    }

    // C# int arithmetic: the sum can be negative and division truncates.
    let delta = (i32::from(white.b) - i32::from(black.b)
        + (i32::from(white.g) - i32::from(black.g))
        + (i32::from(white.r) - i32::from(black.r)))
        / 3;
    let alpha = (255 - delta).clamp(0, 255);
    if alpha == 0 {
        return;
    }

    let alpha = u8::try_from(alpha).unwrap_or(255);
    extracted.color_bgra[offset] = black.b.min(alpha);
    extracted.color_bgra[offset + 1] = black.g.min(alpha);
    extracted.color_bgra[offset + 2] = black.r.min(alpha);
    extracted.color_bgra[offset + 3] = alpha;
    extracted.has_visible_pixels = true;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct BgrPixel {
    b: u8,
    g: u8,
    r: u8,
}

impl BgrPixel {
    fn read(buffer: &[u8], offset: usize) -> Self {
        Self {
            b: buffer[offset],
            g: buffer[offset + 1],
            r: buffer[offset + 2],
        }
    }

    fn exceeds(self, other: Self) -> bool {
        if self.r > other.r {
            return true;
        }
        if self.g > other.g {
            return true;
        }
        self.b > other.b
    }
}

fn write_opaque_white(destination: &mut [u8], offset: usize) {
    destination[offset] = 255;
    destination[offset + 1] = 255;
    destination[offset + 2] = 255;
    destination[offset + 3] = 255;
}

/// A cursor sprite ready to composite into a frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CursorSprite {
    /// Sprite width in pixels.
    pub width: usize,
    /// Sprite height in pixels.
    pub height: usize,
    /// Hotspot X inside the sprite.
    pub hotspot_x: i32,
    /// Hotspot Y inside the sprite.
    pub hotspot_y: i32,
    /// Premultiplied BGRA color pixels.
    pub color_bgra: Vec<u8>,
    /// Optional XOR mask pixels.
    pub xor_mask_bgra: Option<Vec<u8>>,
}

/// Destination rectangle of a cursor sprite inside a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorDest {
    /// Left edge in frame pixels.
    pub left: i32,
    /// Top edge in frame pixels.
    pub top: i32,
    /// Width in frame pixels.
    pub width: i32,
    /// Height in frame pixels.
    pub height: i32,
}

/// Geometry needed to place the cursor in a (possibly scaled) frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorRenderTarget {
    /// Left edge of the captured output in screen coordinates.
    pub screen_left: i32,
    /// Top edge of the captured output in screen coordinates.
    pub screen_top: i32,
    /// Captured output width.
    pub source_width: i32,
    /// Captured output height.
    pub source_height: i32,
    /// Dispatched frame width.
    pub target_width: i32,
    /// Dispatched frame height.
    pub target_height: i32,
}

impl CursorRenderTarget {
    /// Horizontal scale from source to target.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // pixel dimensions are small
    pub fn scale_x(&self) -> f32 {
        self.target_width as f32 / self.source_width.max(1) as f32
    }

    /// Vertical scale from source to target.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // pixel dimensions are small
    pub fn scale_y(&self) -> f32 {
        self.target_height as f32 / self.source_height.max(1) as f32
    }
}

/// Computes where a cursor sprite lands inside a frame.
///
/// Mirrors the destination rectangle of `CursorSpriteRenderer.DrawCursor`.
/// Returns [`None`] when the sample is hidden or the rectangle is empty.
#[must_use]
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)] // cursor geometry is small
pub fn cursor_destination(
    sample: &CursorSample,
    sprite: &CursorSprite,
    target: &CursorRenderTarget,
) -> Option<CursorDest> {
    if !sample.is_visible {
        return None;
    }
    if sprite.width == 0 || sprite.height == 0 {
        return None;
    }

    let width = (sprite.width as f32 * target.scale_x()).round() as i32;
    let height = (sprite.height as f32 * target.scale_y()).round() as i32;
    if width <= 0 || height <= 0 {
        return None;
    }

    let left = ((sample.x - target.screen_left - sprite.hotspot_x) as f32 * target.scale_x())
        .round() as i32;
    let top = ((sample.y - target.screen_top - sprite.hotspot_y) as f32 * target.scale_y()).round()
        as i32;
    Some(CursorDest {
        left,
        top,
        width,
        height,
    })
}

/// Composites a cursor sprite into a BGRA frame.
///
/// The color pass uses premultiplied source-over blending and the XOR pass
/// uses a difference blend, matching the Skia pipeline of the reference.
/// Sampling is nearest-neighbor instead of Skia's linear filter.
pub fn blit_cursor(
    frame: &mut [u8],
    frame_size: (usize, usize),
    sprite: &CursorSprite,
    destination: CursorDest,
) {
    let (frame_width, frame_height) = frame_size;
    if !can_blit_cursor(frame, frame_size, sprite, destination) {
        return;
    }

    for dy in 0..destination.height {
        let Some(frame_y) = mapped_frame_coord(destination.top, dy, frame_height) else {
            continue;
        };
        let sprite_y = sprite_index(dy, destination.height, sprite.height);

        for dx in 0..destination.width {
            let Some(frame_x) = mapped_frame_coord(destination.left, dx, frame_width) else {
                continue;
            };
            let sprite_x = sprite_index(dx, destination.width, sprite.width);
            let frame_offset = (frame_y * frame_width + frame_x) * 4;
            blit_cursor_pixel(frame, frame_offset, sprite, (sprite_x, sprite_y));
        }
    }
}

fn can_blit_cursor(
    frame: &[u8],
    (frame_width, frame_height): (usize, usize),
    sprite: &CursorSprite,
    destination: CursorDest,
) -> bool {
    if sprite.width == 0 || sprite.height == 0 {
        return false;
    }
    if destination.width <= 0 || destination.height <= 0 {
        return false;
    }
    let Some(frame_len) = frame_width
        .checked_mul(frame_height)
        .and_then(|pixels| pixels.checked_mul(4))
    else {
        return false;
    };
    frame.len() >= frame_len
}

fn mapped_frame_coord(origin: i32, delta: i32, limit: usize) -> Option<usize> {
    let coord = origin
        .checked_add(delta)
        .and_then(|v| usize::try_from(v).ok())?;
    (coord < limit).then_some(coord)
}

fn blit_cursor_pixel(
    frame: &mut [u8],
    frame_offset: usize,
    sprite: &CursorSprite,
    (sprite_x, sprite_y): (usize, usize),
) {
    let source_offset = (sprite_y * sprite.width + sprite_x) * 4;
    let (Some(source_pixel), Some(frame_pixel)) = (
        sprite.color_bgra.get(source_offset..source_offset + 4),
        frame.get_mut(frame_offset..frame_offset + 4),
    ) else {
        return;
    };
    blend_source_over(frame_pixel, source_pixel);

    if let Some(xor_pixel) = sprite
        .xor_mask_bgra
        .as_deref()
        .and_then(|mask| mask.get(source_offset..source_offset + 4))
    {
        blend_difference(frame_pixel, xor_pixel);
    }
}

fn sprite_index(offset: i32, destination_size: i32, sprite_size: usize) -> usize {
    let offset = u64::try_from(offset).unwrap_or(0);
    let destination_size = u64::try_from(destination_size).unwrap_or(1).max(1);
    let sprite_size = u64::try_from(sprite_size).unwrap_or(0);
    usize::try_from(offset * sprite_size / destination_size).unwrap_or(0)
}

fn blend_source_over(destination: &mut [u8], source: &[u8]) {
    blend_pixel(destination, source, |src, dst, _alpha, inverse| {
        src + (dst * inverse + 127) / 255
    });
}

fn blend_difference(destination: &mut [u8], source: &[u8]) {
    blend_pixel(destination, source, |src, dst, alpha, inverse| {
        let difference = src.abs_diff(dst);
        (difference * alpha + dst * inverse + 127) / 255
    });
}

fn blend_pixel(
    destination: &mut [u8],
    source: &[u8],
    channel_blend: impl Fn(u32, u32, u32, u32) -> u32,
) {
    let alpha = u32::from(source[3]);
    if alpha == 0 {
        return;
    }
    let inverse = 255 - alpha;
    for channel in 0..3 {
        let blended = channel_blend(
            u32::from(source[channel]),
            u32::from(destination[channel]),
            alpha,
            inverse,
        );
        destination[channel] = u8::try_from(blended.min(255)).unwrap_or(255);
    }
    let blended_alpha = alpha + (u32::from(destination[3]) * inverse + 127) / 255;
    destination[3] = u8::try_from(blended_alpha.min(255)).unwrap_or(255);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::output::DxgiOutputRect;

    #[test]
    fn cursor_moving_outside_emits_single_exit_frame_then_skips() {
        let bounds = DxgiOutputRect::new(1920, 0, 1920, 1080);
        let mut state = CursorTrackingState::initial();
        let arrow = CursorSample {
            is_visible: true,
            x: 2100,
            y: 400,
            handle: 101,
        };
        let i_beam = CursorSample {
            handle: 202,
            ..arrow
        };

        let enter_inside = should_redraw_cursor(&arrow, &bounds, &mut state);
        let unchanged_inside = should_redraw_cursor(&arrow, &bounds, &mut state);
        let shape_changed_inside = should_redraw_cursor(&i_beam, &bounds, &mut state);
        let exit_sample = CursorSample { x: 500, ..i_beam };
        let first_exit = should_redraw_cursor(&exit_sample, &bounds, &mut state);
        let moving_in_monitor_1 = should_redraw_cursor(
            &CursorSample {
                x: 650,
                y: 420,
                ..arrow
            },
            &bounds,
            &mut state,
        );

        assert_eq!(
            (
                enter_inside,
                shape_changed_inside,
                first_exit,
                unchanged_inside,
                moving_in_monitor_1
            ),
            (true, true, true, false, false)
        );
    }

    #[test]
    fn cursor_hiding_inside_emits_single_hide_frame() {
        let bounds = DxgiOutputRect::new(0, 0, 1920, 1080);
        let mut state = CursorTrackingState::initial();
        let arrow = CursorSample {
            is_visible: true,
            x: 100,
            y: 100,
            handle: 101,
        };

        assert!(should_redraw_cursor(&arrow, &bounds, &mut state));
        let hidden = CursorSample::default();
        assert!(should_redraw_cursor(&hidden, &bounds, &mut state));
        assert!(!should_redraw_cursor(&hidden, &bounds, &mut state));
    }

    #[test]
    fn dual_pass_extraction_separates_transparent_color_and_xor_i_beam() {
        // 3 pixels: [0] transparent, [1] opaque green, [2] monochrome XOR inversion.
        let on_black = [0, 0, 0, 255, 0, 200, 0, 255, 255, 255, 255, 255];
        let on_white = [255, 255, 255, 255, 0, 200, 0, 255, 0, 0, 0, 255];

        let extracted = extract_dual_pass_sprites(&on_black, &on_white, (3, 1));

        assert!(extracted.has_visible_pixels);
        assert!(extracted.has_xor_pixels);
        assert_eq!(&extracted.color_bgra[0..4], &[0, 0, 0, 0]);
        assert_eq!(&extracted.color_bgra[4..8], &[0, 200, 0, 255]);
        assert_eq!(&extracted.xor_mask_bgra[8..12], &[255, 255, 255, 255]);
    }

    #[test]
    fn dual_pass_extraction_rejects_empty_or_short_buffers() {
        let empty = extract_dual_pass_sprites(&[], &[], (0, 0));
        assert!(!empty.has_visible_pixels);

        let short = extract_dual_pass_sprites(&[1, 2], &[1, 2], (2, 2));
        assert!(!short.has_visible_pixels);
    }

    fn sprite_from_pixels(
        on_black: &[u8],
        on_white: &[u8],
        dimensions: (usize, usize),
    ) -> CursorSprite {
        let extracted = extract_dual_pass_sprites(on_black, on_white, dimensions);
        CursorSprite {
            width: dimensions.0,
            height: dimensions.1,
            hotspot_x: 0,
            hotspot_y: 0,
            xor_mask_bgra: extracted.has_xor_pixels.then_some(extracted.xor_mask_bgra),
            color_bgra: extracted.color_bgra,
        }
    }

    fn composite(background: [u8; 4], sprite: &CursorSprite) -> [u8; 4] {
        let mut frame = background;
        blit_cursor(
            &mut frame,
            (1, 1),
            sprite,
            CursorDest {
                left: 0,
                top: 0,
                width: 1,
                height: 1,
            },
        );
        frame
    }

    #[test]
    fn sprite_composites_over_dark_and_light_backgrounds_like_the_reference() {
        let on_black = [0, 0, 0, 255, 0, 200, 0, 255, 255, 255, 255, 255];
        let on_white = [255, 255, 255, 255, 0, 200, 0, 255, 0, 0, 0, 255];

        let transparent = sprite_from_pixels(&on_black[0..4], &on_white[0..4], (1, 1));
        let green = sprite_from_pixels(&on_black[4..8], &on_white[4..8], (1, 1));
        let xor = sprite_from_pixels(&on_black[8..12], &on_white[8..12], (1, 1));

        assert_eq!(composite([0, 0, 0, 255], &transparent), [0, 0, 0, 255]);
        assert_eq!(composite([0, 0, 0, 255], &green), [0, 200, 0, 255]);
        assert_eq!(composite([0, 0, 0, 255], &xor), [255, 255, 255, 255]);

        assert_eq!(
            composite([255, 255, 255, 255], &transparent),
            [255, 255, 255, 255]
        );
        assert_eq!(composite([255, 255, 255, 255], &green), [0, 200, 0, 255]);
        assert_eq!(composite([255, 255, 255, 255], &xor), [0, 0, 0, 255]);
    }

    #[test]
    fn full_dual_pass_sprite_composites_over_dark_and_light_backgrounds() {
        let on_black = [0, 0, 0, 255, 0, 200, 0, 255, 255, 255, 255, 255];
        let on_white = [255, 255, 255, 255, 0, 200, 0, 255, 0, 0, 0, 255];
        let sprite = sprite_from_pixels(&on_black, &on_white, (3, 1));
        let destination = CursorDest {
            left: 0,
            top: 0,
            width: 3,
            height: 1,
        };

        let mut dark = [0_u8, 0, 0, 255].repeat(3);
        blit_cursor(&mut dark, (3, 1), &sprite, destination);
        assert_eq!(&dark[0..4], &[0, 0, 0, 255]);
        assert_eq!(&dark[4..8], &[0, 200, 0, 255]);
        assert_eq!(&dark[8..12], &[255, 255, 255, 255]);

        let mut light = [255_u8, 255, 255, 255].repeat(3);
        blit_cursor(&mut light, (3, 1), &sprite, destination);
        assert_eq!(&light[0..4], &[255, 255, 255, 255]);
        assert_eq!(&light[4..8], &[0, 200, 0, 255]);
        assert_eq!(&light[8..12], &[0, 0, 0, 255]);
    }

    #[test]
    fn half_transparent_white_blends_toward_the_background() {
        let sprite = CursorSprite {
            width: 1,
            height: 1,
            color_bgra: vec![128, 128, 128, 128],
            ..CursorSprite::default()
        };

        assert_eq!(composite([0, 0, 0, 255], &sprite), [128, 128, 128, 255]);
        assert_eq!(
            composite([255, 255, 255, 255], &sprite),
            [255, 255, 255, 255]
        );
    }

    #[test]
    fn blit_clips_to_the_frame_and_scales_by_nearest_neighbor() {
        let sprite = CursorSprite {
            width: 1,
            height: 1,
            color_bgra: vec![255, 0, 0, 255],
            ..CursorSprite::default()
        };
        let mut frame = vec![0u8; 2 * 2 * 4];

        blit_cursor(
            &mut frame,
            (2, 2),
            &sprite,
            CursorDest {
                left: 1,
                top: 1,
                width: 4,
                height: 4,
            },
        );

        assert_eq!(&frame[(2 + 1) * 4..(2 + 1) * 4 + 4], &[255, 0, 0, 255]);
        assert_eq!(&frame[0..4], &[0, 0, 0, 0]);
    }

    #[test]
    fn destination_accounts_for_hotspot_and_scale() {
        let sprite = CursorSprite {
            width: 10,
            height: 10,
            hotspot_x: 2,
            hotspot_y: 3,
            ..CursorSprite::default()
        };
        let sample = CursorSample {
            is_visible: true,
            x: 102,
            y: 203,
            handle: 1,
        };
        let target = CursorRenderTarget {
            screen_left: 100,
            screen_top: 200,
            source_width: 200,
            source_height: 100,
            target_width: 100,
            target_height: 50,
        };

        let dest = cursor_destination(&sample, &sprite, &target).unwrap();

        assert_eq!(
            dest,
            CursorDest {
                left: 0,
                top: 0,
                width: 5,
                height: 5,
            }
        );
        assert!((target.scale_x() - 0.5).abs() < f32::EPSILON);
        assert!((target.scale_y() - 0.5).abs() < f32::EPSILON);
    }
}
