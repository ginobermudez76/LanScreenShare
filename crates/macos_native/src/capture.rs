//! `ScreenCaptureKit` (`SCStreamConfiguration`) capture adapter for macOS 13+.

use serde::{Deserialize, Serialize};

use crate::permissions::MacOsPrivacyPermissions;

/// Pixel format configured on `SCStreamConfiguration`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScreenCapturePixelFormat {
    /// 32-bit BGRA (`kCVPixelFormatType_32BGRA`).
    Bgra32,
    /// Bi-planar 4:2:0 YCbCr (`kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange`).
    Nv12,
}

/// Configuration for a `ScreenCaptureKit` stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenCaptureKitConfig {
    /// Output width in pixels.
    pub width: u32,
    /// Output height in pixels.
    pub height: u32,
    /// Target frames per second (`1..=120`).
    pub target_fps: u32,
    /// Pixel format.
    pub pixel_format: ScreenCapturePixelFormat,
    /// Whether `ScreenCaptureKit` also captures macOS system audio.
    pub captures_audio: bool,
}

impl ScreenCaptureKitConfig {
    /// Returns whether resolution and FPS are within supported bounds.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        if self.width < 16 || self.height < 16 {
            return false;
        }
        (1..=120).contains(&self.target_fps)
    }
}

impl Default for ScreenCaptureKitConfig {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            target_fps: 60,
            pixel_format: ScreenCapturePixelFormat::Bgra32,
            captures_audio: true,
        }
    }
}

/// Why `ScreenCaptureKit` could not start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenCaptureKitError {
    /// macOS Screen Recording TCC permission has not been granted.
    ScreenRecordingPermissionDenied,
    /// Resolution or FPS outside valid range.
    InvalidConfiguration,
}

impl std::fmt::Display for ScreenCaptureKitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ScreenRecordingPermissionDenied => {
                f.write_str("macOS Screen Recording permission is required")
            }
            Self::InvalidConfiguration => f.write_str("invalid ScreenCaptureKit stream geometry"),
        }
    }
}

impl std::error::Error for ScreenCaptureKitError {}

/// Stateful `ScreenCaptureKit` adapter enforcing TCC permission checks.
pub struct ScreenCaptureKitAdapter {
    config: ScreenCaptureKitConfig,
    running: bool,
}

impl ScreenCaptureKitAdapter {
    /// Creates a stopped adapter with `config`.
    #[must_use]
    pub const fn new(config: ScreenCaptureKitConfig) -> Self {
        Self {
            config,
            running: false,
        }
    }

    /// Starts capture if macOS Screen Recording permission is granted and geometry is valid.
    ///
    /// # Errors
    ///
    /// Returns [`ScreenCaptureKitError`] when permission is missing or config is invalid.
    pub fn start(
        &mut self,
        permissions: MacOsPrivacyPermissions,
    ) -> Result<(), ScreenCaptureKitError> {
        if !permissions.can_capture_screen() {
            return Err(ScreenCaptureKitError::ScreenRecordingPermissionDenied);
        }
        if !self.config.is_valid() {
            return Err(ScreenCaptureKitError::InvalidConfiguration);
        }
        self.running = true;
        Ok(())
    }

    /// Stops capture.
    pub fn stop(&mut self) {
        self.running = false;
    }

    /// Whether capture is active.
    #[must_use]
    pub const fn is_running(&self) -> bool {
        self.running
    }

    /// Active stream configuration.
    #[must_use]
    pub const fn config(&self) -> ScreenCaptureKitConfig {
        self.config
    }
}
