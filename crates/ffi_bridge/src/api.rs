//! Top-level `flutter_rust_bridge`-compatible entry points.
//!
//! Each function here maps directly to a Dart command without leaking protocol
//! internals, cryptography, or platform-specific UI conditionals across FFI.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use device_discovery_domain::discovery::DEFAULT_DISCOVERY_PORT;
use device_trust_domain::sas::PairingCredentials;
use shared_kernel::settings::{AppSettings, TransmissionPreset};
use wireless_display_domain::mode::VirtualDisplayMode;

use crate::dto::{
    CorrespondingSourceDto, DevicePermissionsDto, DiscoveredDeviceDto, LocalIdentityDto,
    PairingStepDto, PlatformCapabilitiesDto, SasChallengeDto, TrustedDeviceDto,
    WirelessDisplayStatusDto,
};
use crate::facade::{CoreFacade, FacadeError};
use crate::pairing::PairingTarget;
use crate::texture::{GpuTextureDescriptor, default_texture_backend};

static GLOBAL_CORE: OnceLock<Arc<CoreFacade>> = OnceLock::new();

/// Initializes (or returns) the process-wide [`CoreFacade`] singleton.
#[must_use]
pub fn init_core(settings_path: PathBuf) -> Arc<CoreFacade> {
    Arc::clone(GLOBAL_CORE.get_or_init(|| Arc::new(CoreFacade::with_settings_path(settings_path))))
}

fn core() -> Arc<CoreFacade> {
    Arc::clone(GLOBAL_CORE.get_or_init(|| {
        let default_path = shared_kernel::platform::config_directory()
            .unwrap_or_else(std::env::temp_dir)
            .join("LanScreenShare")
            .join("settings.json");
        Arc::new(CoreFacade::with_settings_path(default_path))
    }))
}

/// Returns honest capabilities for the current operating system.
#[must_use]
pub fn get_platform_capabilities() -> PlatformCapabilitiesDto {
    core().platform_capabilities()
}

/// Returns AGPL-3.0-only Corresponding Source information.
#[must_use]
pub fn get_corresponding_source() -> CorrespondingSourceDto {
    core().corresponding_source()
}

/// Returns this device's mTLS identity, creating it in the OS secret store on first use.
///
/// # Errors
///
/// Returns [`FacadeError::Identity`] when the secret store is unavailable.
pub fn get_local_identity() -> Result<LocalIdentityDto, FacadeError> {
    crate::identity::local_identity()
}

/// Loads the current application settings.
#[must_use]
pub fn get_settings() -> AppSettings {
    core().settings()
}

/// Saves application settings atomically.
///
/// # Errors
///
/// Returns [`FacadeError::Persistence`] on I/O error.
pub fn save_settings(settings: AppSettings) -> Result<(), FacadeError> {
    core().save_settings(settings)
}

/// Applies a transmission preset and saves the resulting settings.
///
/// # Errors
///
/// Returns [`FacadeError::Persistence`] on I/O error.
pub fn apply_transmission_preset(preset: TransmissionPreset) -> Result<AppSettings, FacadeError> {
    core().apply_preset(preset)
}

/// Validates and registers a manual IP connection target.
///
/// # Errors
///
/// Returns [`FacadeError::InvalidIpAddress`] when `ip` is invalid.
pub fn add_manual_ip(ip: &str, stream_port: u16) -> Result<DiscoveredDeviceDto, FacadeError> {
    core().add_manual_ip_target(ip, stream_port)
}

/// Starts listening for LAN announcements (UDP 5000).
///
/// # Errors
///
/// Returns [`FacadeError::Discovery`] when the port cannot be opened.
pub fn start_discovery() -> Result<(), FacadeError> {
    core().start_discovery(DEFAULT_DISCOVERY_PORT)
}

/// Stops listening for LAN announcements.
pub fn stop_discovery() {
    core().stop_discovery();
}

/// Lists peers announced recently plus manual endpoints.
#[must_use]
pub fn list_discovered_devices() -> Vec<DiscoveredDeviceDto> {
    core().discovered_devices()
}

/// Computes a 6-digit SAS pairing challenge (ADR-001).
///
/// # Errors
///
/// Returns [`FacadeError`] when the certificates or 32-byte nonces are invalid.
pub fn compute_sas(
    peer_name: &str,
    peer_fingerprint: &str,
    credentials: &PairingCredentials<'_>,
) -> Result<SasChallengeDto, FacadeError> {
    core().compute_sas_challenge(peer_name, peer_fingerprint, credentials)
}

/// Connects to a host and gets the code to compare, if it is not trusted yet.
///
/// # Errors
///
/// Returns [`FacadeError::Pairing`] when the host cannot be reached or verified.
pub fn begin_pairing(target: &PairingTarget<'_>) -> Result<PairingStepDto, FacadeError> {
    core().begin_pairing(target)
}

/// Confirms the code and waits for the host's user, then trusts the host.
///
/// # Errors
///
/// Returns [`FacadeError::Pairing`] when the host declines or goes away.
pub fn confirm_pairing() -> Result<TrustedDeviceDto, FacadeError> {
    core().confirm_pairing()
}

/// Drops the pairing in progress.
pub fn cancel_pairing() {
    core().cancel_pairing();
}

/// Lists all trusted devices.
#[must_use]
pub fn list_trusted_devices() -> Vec<TrustedDeviceDto> {
    core().list_trusted_devices()
}

/// Updates granular permissions for a trusted device.
///
/// # Errors
///
/// Returns [`FacadeError::DeviceNotFound`] when the fingerprint is unknown.
pub fn update_device_permissions(
    fingerprint: &str,
    permissions: DevicePermissionsDto,
) -> Result<(), FacadeError> {
    core().update_device_permissions(fingerprint, permissions)
}

/// Revokes a trusted device.
///
/// # Errors
///
/// Returns [`FacadeError::DeviceNotFound`] when the fingerprint is unknown.
pub fn revoke_trusted_device(fingerprint: &str) -> Result<(), FacadeError> {
    core().revoke_device(fingerprint)
}

/// Registers a zero-copy GPU texture surface using the platform's default backend.
#[must_use]
pub fn register_video_texture(width: u32, height: u32) -> GpuTextureDescriptor {
    core().register_video_texture(default_texture_backend(), width, height)
}

/// Starts wireless display projection with `mode`.
///
/// # Errors
///
/// Returns [`FacadeError::UnsupportedDisplayMode`] if `mode` is invalid.
pub fn start_wireless_display(
    mode: VirtualDisplayMode,
) -> Result<WirelessDisplayStatusDto, FacadeError> {
    core().start_wireless_display(mode)
}

/// Stops wireless display projection.
#[must_use]
pub fn stop_wireless_display() -> WirelessDisplayStatusDto {
    core().stop_wireless_display()
}
