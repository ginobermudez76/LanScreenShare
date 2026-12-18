//! Virtual display mode and its supported limits.
//!
//! Port of `VirtualDisplayMode` and `VirtualDisplayModeValidator` from
//! `LanScreenShare.Core.Display.VirtualDisplayModels`.

use serde::{Deserialize, Serialize};

/// Resolution and refresh rate of a virtual monitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct VirtualDisplayMode {
    /// Width in pixels.
    pub width: i32,
    /// Height in pixels.
    pub height: i32,
    /// Refresh rate in Hz.
    pub refresh_rate_hz: i32,
}

impl Default for VirtualDisplayMode {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            refresh_rate_hz: 60,
        }
    }
}

/// Supported limits for virtual display modes.
pub struct VirtualDisplayModeValidator;

impl VirtualDisplayModeValidator {
    /// Minimum width.
    pub const MIN_WIDTH: i32 = 640;
    /// Maximum width.
    pub const MAX_WIDTH: i32 = 3840;
    /// Minimum height.
    pub const MIN_HEIGHT: i32 = 480;
    /// Maximum height.
    pub const MAX_HEIGHT: i32 = 2160;
    /// Minimum refresh rate.
    pub const MIN_REFRESH_RATE_HZ: i32 = 30;
    /// Maximum refresh rate.
    pub const MAX_REFRESH_RATE_HZ: i32 = 120;

    /// Whether a mode is within the supported limits.
    #[must_use]
    pub fn is_supported(mode: &VirtualDisplayMode) -> bool {
        (Self::MIN_WIDTH..=Self::MAX_WIDTH).contains(&mode.width)
            && (Self::MIN_HEIGHT..=Self::MAX_HEIGHT).contains(&mode.height)
            && (Self::MIN_REFRESH_RATE_HZ..=Self::MAX_REFRESH_RATE_HZ)
                .contains(&mode.refresh_rate_hz)
    }

    /// Picks the preferred mode if supported, otherwise the largest supported
    /// advertised mode (area first, then refresh rate).
    ///
    /// Ties keep the first advertised mode, like the stable `OrderByDescending`
    /// of the reference.
    #[must_use]
    pub fn select_best_supported_mode(
        advertised_modes: &[VirtualDisplayMode],
        preferred: Option<VirtualDisplayMode>,
    ) -> Option<VirtualDisplayMode> {
        let valid: Vec<VirtualDisplayMode> = advertised_modes
            .iter()
            .copied()
            .filter(Self::is_supported)
            .collect();
        if valid.is_empty() {
            return None;
        }

        if let Some(target) = preferred {
            if valid.contains(&target) {
                return Some(target);
            }
        }

        let key = |mode: &VirtualDisplayMode| {
            (
                i64::from(mode.width) * i64::from(mode.height),
                mode.refresh_rate_hz,
            )
        };
        let mut best = valid[0];
        for mode in &valid[1..] {
            if key(mode) > key(&best) {
                best = *mode;
            }
        }
        Some(best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(width: i32, height: i32, refresh_rate_hz: i32) -> VirtualDisplayMode {
        VirtualDisplayMode {
            width,
            height,
            refresh_rate_hz,
        }
    }

    #[test]
    fn defaults_to_full_hd_60() {
        assert_eq!(VirtualDisplayMode::default(), mode(1920, 1080, 60));
    }

    #[test]
    fn validates_each_dimension() {
        assert!(VirtualDisplayModeValidator::is_supported(&mode(
            1920, 1080, 60
        )));
        assert!(VirtualDisplayModeValidator::is_supported(&mode(
            640, 480, 30
        )));
        assert!(VirtualDisplayModeValidator::is_supported(&mode(
            3840, 2160, 120
        )));
        assert!(!VirtualDisplayModeValidator::is_supported(&mode(
            639, 1080, 60
        )));
        assert!(!VirtualDisplayModeValidator::is_supported(&mode(
            1920, 479, 60
        )));
        assert!(!VirtualDisplayModeValidator::is_supported(&mode(
            1920, 1080, 29
        )));
        assert!(!VirtualDisplayModeValidator::is_supported(&mode(
            1920, 1080, 121
        )));
    }

    #[test]
    fn prefers_the_requested_mode_when_supported() {
        let advertised = [mode(1920, 1080, 60), mode(2560, 1440, 60)];
        assert_eq!(
            VirtualDisplayModeValidator::select_best_supported_mode(
                &advertised,
                Some(mode(1920, 1080, 60))
            ),
            Some(mode(1920, 1080, 60))
        );
    }

    #[test]
    fn picks_largest_area_then_refresh_rate() {
        let advertised = [
            mode(1920, 1080, 60),
            mode(2560, 1440, 60),
            mode(2560, 1440, 120),
        ];
        assert_eq!(
            VirtualDisplayModeValidator::select_best_supported_mode(&advertised, None),
            Some(mode(2560, 1440, 120))
        );
    }

    #[test]
    fn returns_none_without_supported_modes() {
        assert_eq!(
            VirtualDisplayModeValidator::select_best_supported_mode(&[mode(100, 100, 10)], None),
            None
        );
    }

    #[test]
    fn unsupported_preference_falls_back_to_best_advertised() {
        let advertised = [mode(1280, 720, 60)];
        assert_eq!(
            VirtualDisplayModeValidator::select_best_supported_mode(
                &advertised,
                Some(mode(100, 100, 10))
            ),
            Some(mode(1280, 720, 60))
        );
    }
}
