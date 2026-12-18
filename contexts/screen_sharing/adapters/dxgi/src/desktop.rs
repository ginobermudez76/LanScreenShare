//! Secure-desktop classification.
//!
//! Ports the pure decisions of `DesktopSwitchClassifier` from
//! `LanScreenShare.Media/WindowsDesktopManager.cs`. The Win32 calls that open
//! and attach desktops live in the Windows backend.

/// Name of the normal interactive desktop.
pub const DESKTOP_DEFAULT: &str = "Default";

/// Name of the secure logon/UAC desktop.
pub const DESKTOP_WINLOGON: &str = "Winlogon";

/// Name of the screen-saver desktop.
pub const DESKTOP_SCREEN_SAVER: &str = "Screen-saver";

/// Win32 `ERROR_ACCESS_DENIED`.
pub const ERROR_ACCESS_DENIED: u32 = 5;

/// Win32 `ERROR_BUSY`.
pub const ERROR_BUSY: u32 = 170;

/// Outcome of trying to attach the capture thread to the input desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopSwitchOutcome {
    /// The thread was switched to the input desktop.
    Attached,
    /// The thread was already on the input desktop.
    AlreadyAttached,
    /// Opening the desktop was denied (usually a secure desktop).
    AccessDenied,
    /// The thread already owns GUI objects and cannot switch.
    ThreadBusyOrHasGui,
    /// Any other failure.
    Failed,
    /// The platform is not Windows.
    UnsupportedPlatform,
}

/// What the DXGI capture loop should do on the current desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DxgiDesktopDisposition {
    /// Keep capturing.
    CaptureOnDesktop,
    /// A secure desktop is active and cannot be captured: pause.
    PauseUnauthorizedSecureDesktop,
}

/// Whether a desktop name belongs to a secure desktop.
#[must_use]
pub fn is_secure_desktop_name(name: &str) -> bool {
    name.eq_ignore_ascii_case(DESKTOP_WINLOGON) || name.eq_ignore_ascii_case(DESKTOP_SCREEN_SAVER)
}

/// Maps a Win32 error to the reference attach outcome.
#[must_use]
pub fn classify_attach_failure(win32_error: u32) -> DesktopSwitchOutcome {
    match win32_error {
        ERROR_ACCESS_DENIED => DesktopSwitchOutcome::AccessDenied,
        ERROR_BUSY => DesktopSwitchOutcome::ThreadBusyOrHasGui,
        _ => DesktopSwitchOutcome::Failed,
    }
}

/// Decides whether the capture loop can keep running on this desktop.
///
/// A secure desktop that the thread could not attach to must pause capture;
/// anything else (including a secure desktop we did attach to) captures.
#[must_use]
pub fn resolve_dxgi_disposition(
    is_secure_desktop: bool,
    attached_to_input_desktop: bool,
) -> DxgiDesktopDisposition {
    if is_secure_desktop && !attached_to_input_desktop {
        DxgiDesktopDisposition::PauseUnauthorizedSecureDesktop
    } else {
        DxgiDesktopDisposition::CaptureOnDesktop
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secure_desktop_names_are_recognized_case_insensitively() {
        assert!(is_secure_desktop_name("Winlogon"));
        assert!(is_secure_desktop_name("winlogon"));
        assert!(is_secure_desktop_name("SCREEN-SAVER"));
        assert!(!is_secure_desktop_name("Default"));
        assert!(!is_secure_desktop_name(""));
    }

    #[test]
    fn attach_failures_match_the_reference_classification() {
        assert_eq!(
            classify_attach_failure(5),
            DesktopSwitchOutcome::AccessDenied
        );
        assert_eq!(
            classify_attach_failure(170),
            DesktopSwitchOutcome::ThreadBusyOrHasGui
        );
        assert_eq!(classify_attach_failure(87), DesktopSwitchOutcome::Failed);
    }

    #[test]
    fn capture_pauses_only_on_an_unattached_secure_desktop() {
        assert_eq!(
            resolve_dxgi_disposition(true, false),
            DxgiDesktopDisposition::PauseUnauthorizedSecureDesktop
        );
        assert_eq!(
            resolve_dxgi_disposition(true, true),
            DxgiDesktopDisposition::CaptureOnDesktop
        );
        assert_eq!(
            resolve_dxgi_disposition(false, false),
            DxgiDesktopDisposition::CaptureOnDesktop
        );
    }
}
