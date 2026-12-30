//! Mobile-specific identity, Android 14–16 `ForegroundService` planning, and
//! touch input domain models exposed over `crates/ffi_bridge` (ADR-007).

use serde::{Deserialize, Serialize};

/// Secure key-storage backend used for the mTLS ECDSA P-256 identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MobileKeystoreBackend {
    /// `AndroidKeyStore` AES-256-GCM master key wrapping the local identity file.
    AndroidKeyStore,
    /// iOS Keychain shared inside App Group `group.com.lanscreenshare`.
    IosAppGroupKeychain,
}

/// Hostname-independent mobile device identity (ADR-007 § 3.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileDeviceIdentity {
    /// Human-readable device name shown in discovery & pairing UI.
    pub display_name: String,
    /// Locally generated UUID v4 independent of OS hostname.
    pub installation_id: String,
    /// Public key SHA-256 fingerprint (`SHA256:HEX`).
    pub public_key_fingerprint: String,
    /// Hardware-backed keystore protecting the private key.
    pub keystore: MobileKeystoreBackend,
}

/// Android 14–16 (API 34–36) `ForegroundService` configuration plan (ADR-007 § 3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AndroidForegroundServicePlan {
    /// Always `true` when screen sharing via `MediaProjection`.
    pub include_media_projection: bool,
    /// Strictly `true` ONLY when microphone capture is enabled AND `RECORD_AUDIO` is granted.
    pub include_microphone: bool,
    /// Whether the existing `VirtualDisplay` must be resized instead of recreated on rotation.
    pub reuse_single_virtual_display: bool,
}

impl AndroidForegroundServicePlan {
    /// Computes a compliant Android 14–16 `ForegroundService` plan.
    #[must_use]
    pub const fn for_host_session(microphone_requested: bool, record_audio_granted: bool) -> Self {
        Self {
            include_media_projection: true,
            include_microphone: microphone_requested && record_audio_granted,
            reuse_single_virtual_display: true,
        }
    }
}

/// Touch viewer pointer interaction mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TouchInputMode {
    /// Direct tap/drag maps 1:1 to remote screen coordinates.
    DirectTouch,
    /// Relative two-dimensional trackpad movement with tap-to-click.
    VirtualTrackpad,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_fgs_never_requests_microphone_without_both_opt_in_and_grant() {
        let no_mic = AndroidForegroundServicePlan::for_host_session(false, true);
        assert!(no_mic.include_media_projection);
        assert!(!no_mic.include_microphone);
        assert!(no_mic.reuse_single_virtual_display);

        let no_grant = AndroidForegroundServicePlan::for_host_session(true, false);
        assert!(!no_grant.include_microphone);

        let both = AndroidForegroundServicePlan::for_host_session(true, true);
        assert!(both.include_microphone);
    }
}
