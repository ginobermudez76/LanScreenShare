//! macOS TCC privacy permissions (`ScreenRecording`, `Accessibility`, `Microphone`).

use serde::{Deserialize, Serialize};

/// Deep-link URL to macOS Screen Recording privacy settings.
pub const SCREEN_RECORDING_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
/// Deep-link URL to macOS Accessibility privacy settings.
pub const ACCESSIBILITY_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
/// Deep-link URL to macOS Microphone privacy settings.
pub const MICROPHONE_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone";

/// Snapshot of macOS TCC permissions required by host features.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacOsPrivacyPermissions {
    /// Required for `ScreenCaptureKit` screen/window capture.
    pub screen_recording_granted: bool,
    /// Required for `CGEvent` incoming remote keyboard/mouse injection.
    pub accessibility_granted: bool,
    /// Optional; required only when capturing microphone audio.
    pub microphone_granted: bool,
}

impl MacOsPrivacyPermissions {
    /// Returns whether host screen streaming can start.
    #[must_use]
    pub const fn can_capture_screen(&self) -> bool {
        self.screen_recording_granted
    }

    /// Returns whether incoming `LSI2` remote control can be injected via `CGEvent`.
    #[must_use]
    pub const fn can_inject_input(&self) -> bool {
        self.accessibility_granted
    }
}
