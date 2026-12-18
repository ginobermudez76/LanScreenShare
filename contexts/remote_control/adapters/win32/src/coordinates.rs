//! Pure coordinate and flag mapping for the Win32 input adapter.
//!
//! Platform-independent on purpose: these rules are testable on Linux even
//! though they are used by the Windows backend.

use remote_control_domain::input::RemoteMouseButton;

/// `MOUSEEVENTF_MOVE`.
pub const MOUSEEVENTF_MOVE: u32 = 0x0001;
/// `MOUSEEVENTF_LEFTDOWN`.
pub const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
/// `MOUSEEVENTF_LEFTUP`.
pub const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
/// `MOUSEEVENTF_RIGHTDOWN`.
pub const MOUSEEVENTF_RIGHTDOWN: u32 = 0x0008;
/// `MOUSEEVENTF_RIGHTUP`.
pub const MOUSEEVENTF_RIGHTUP: u32 = 0x0010;
/// `MOUSEEVENTF_MIDDLEDOWN`.
pub const MOUSEEVENTF_MIDDLEDOWN: u32 = 0x0020;
/// `MOUSEEVENTF_MIDDLEUP`.
pub const MOUSEEVENTF_MIDDLEUP: u32 = 0x0040;
/// `MOUSEEVENTF_WHEEL`.
pub const MOUSEEVENTF_WHEEL: u32 = 0x0800;
/// `KEYEVENTF_KEYUP`.
pub const KEYEVENTF_KEYUP: u32 = 0x0002;

/// Maps a normalized coordinate to a pixel index in `0..=size-1`.
///
/// Mirrors the reference exactly: clamp to `0..=1`, extend by
/// `max(1, size - 1)`, multiply in `f32` and round half to even.
#[must_use]
pub fn normalized_to_pixel(normalized: f32, size: i32) -> i32 {
    let clamped = normalized.clamp(0.0, 1.0);
    let extent = i32::max(1, size - 1);
    #[allow(clippy::cast_precision_loss)] // screen extents are far below 2^24
    let extent = extent as f32;
    let product = clamped * extent;
    #[allow(clippy::cast_possible_truncation)] // rounded value is within the extent
    {
        f64::from(product).round_ties_even() as i32
    }
}

/// Rounds a relative delta half to even, like `(int)Math.Round(value)`.
#[must_use]
pub fn rounded_relative(value: f32) -> i32 {
    #[allow(clippy::cast_possible_truncation)] // mouse deltas are small
    {
        f64::from(value).round_ties_even() as i32
    }
}

/// `MOUSEEVENTF_*` flag for a button press, `None` for unknown buttons.
#[must_use]
pub fn mouse_button_down_flag(button: RemoteMouseButton) -> Option<u32> {
    match button {
        RemoteMouseButton::LEFT => Some(MOUSEEVENTF_LEFTDOWN),
        RemoteMouseButton::RIGHT => Some(MOUSEEVENTF_RIGHTDOWN),
        RemoteMouseButton::MIDDLE => Some(MOUSEEVENTF_MIDDLEDOWN),
        _ => None,
    }
}

/// `MOUSEEVENTF_*` flag for a button release, `None` for unknown buttons.
#[must_use]
pub fn mouse_button_up_flag(button: RemoteMouseButton) -> Option<u32> {
    match button {
        RemoteMouseButton::LEFT => Some(MOUSEEVENTF_LEFTUP),
        RemoteMouseButton::RIGHT => Some(MOUSEEVENTF_RIGHTUP),
        RemoteMouseButton::MIDDLE => Some(MOUSEEVENTF_MIDDLEUP),
        _ => None,
    }
}

/// Whether a key code can be injected (`1..=0xFF`, like the reference).
#[must_use]
pub fn is_valid_key_code(key_code: i32) -> bool {
    (1..=0xFF).contains(&key_code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_to_pixel_covers_edges_and_clamps() {
        assert_eq!(normalized_to_pixel(0.0, 1280), 0);
        assert_eq!(normalized_to_pixel(1.0, 1280), 1279);
        assert_eq!(normalized_to_pixel(-1.0, 1280), 0);
        assert_eq!(normalized_to_pixel(2.0, 1280), 1279);
    }

    #[test]
    fn normalized_to_pixel_rounds_half_to_even_like_dotnet() {
        // 0.5 * 1279 = 639.5 -> 640 (even)
        assert_eq!(normalized_to_pixel(0.5, 1280), 640);
        // 0.5 * 1 = 0.5 -> 0 (even), the reference Math.Round(0.5) is 0
        assert_eq!(normalized_to_pixel(0.5, 1), 0);
        // A zero-size source still yields a usable extent of 1.
        assert_eq!(normalized_to_pixel(1.0, 0), 1);
    }

    #[test]
    fn relative_deltas_round_half_to_even() {
        assert_eq!(rounded_relative(-25.4), -25);
        assert_eq!(rounded_relative(40.5), 40);
        assert_eq!(rounded_relative(41.5), 42);
    }

    #[test]
    fn mouse_flags_match_win32_constants() {
        assert_eq!(
            mouse_button_down_flag(RemoteMouseButton::LEFT),
            Some(0x0002)
        );
        assert_eq!(mouse_button_up_flag(RemoteMouseButton::LEFT), Some(0x0004));
        assert_eq!(
            mouse_button_down_flag(RemoteMouseButton::RIGHT),
            Some(0x0008)
        );
        assert_eq!(mouse_button_up_flag(RemoteMouseButton::RIGHT), Some(0x0010));
        assert_eq!(
            mouse_button_down_flag(RemoteMouseButton::MIDDLE),
            Some(0x0020)
        );
        assert_eq!(
            mouse_button_up_flag(RemoteMouseButton::MIDDLE),
            Some(0x0040)
        );
        assert_eq!(mouse_button_down_flag(RemoteMouseButton::NONE), None);
    }

    #[test]
    fn key_codes_are_limited_to_a_byte() {
        assert!(!is_valid_key_code(0));
        assert!(is_valid_key_code(1));
        assert!(is_valid_key_code(0xFF));
        assert!(!is_valid_key_code(0x100));
        assert!(!is_valid_key_code(-1));
    }
}
