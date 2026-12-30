//! Stateful application facade exposed over FFI to `apps/flutter_client`.

use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use device_trust_domain::sas::{PairingCredentials, compute_sas};
use shared_kernel::settings::{AppSettings, SettingsStore, TransmissionPreset};
use tokio::sync::broadcast;
use wireless_display_domain::mode::{VirtualDisplayMode, VirtualDisplayModeValidator};

use crate::discovery::DiscoveryService;
use crate::dto::{
    CaptureSourceDto, CoreEvent, CorrespondingSourceDto, DevicePermissionsDto, DiscoveredDeviceDto,
    FileTransferItemDto, PlatformCapabilitiesDto, SasChallengeDto, StreamTelemetryDto,
    TrustedDeviceDto, WirelessDisplayStatusDto,
};
use crate::texture::{GpuTextureDescriptor, TextureBackend, TextureSurfaceRegistry};

/// Capacity of the reactive broadcast channel towards Flutter.
const EVENT_CHANNEL_CAPACITY: usize = 64;

/// Error returned by FFI facade commands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FacadeError {
    /// Provided IP address is not a valid IPv4 or IPv6 literal.
    InvalidIpAddress(String),
    /// Requested virtual display mode is outside supported bounds.
    UnsupportedDisplayMode,
    /// Target device fingerprint was not found.
    DeviceNotFound(String),
    /// Settings could not be persisted to disk.
    Persistence(String),
    /// The local mTLS identity is unavailable on this device.
    Identity(String),
    /// LAN discovery could not listen on its UDP port.
    Discovery(String),
}

impl std::fmt::Display for FacadeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidIpAddress(ip) => write!(f, "invalid IP address: {ip}"),
            Self::UnsupportedDisplayMode => {
                f.write_str("virtual display mode is outside supported bounds")
            }
            Self::DeviceNotFound(fp) => write!(f, "trusted device not found: {fp}"),
            Self::Identity(msg) => write!(f, "local identity error: {msg}"),
            Self::Discovery(msg) => write!(f, "LAN discovery error: {msg}"),
            Self::Persistence(msg) => write!(f, "settings persistence error: {msg}"),
        }
    }
}

impl std::error::Error for FacadeError {}

struct CoreState {
    settings: AppSettings,
    trusted: Vec<TrustedDeviceDto>,
    sources: Vec<CaptureSourceDto>,
    active_source_id: Option<String>,
    telemetry: StreamTelemetryDto,
    transfers: Vec<FileTransferItemDto>,
    wireless_display: WirelessDisplayStatusDto,
}

/// Form-factor-agnostic Rust facade consumed by `apps/flutter_client`.
pub struct CoreFacade {
    store: SettingsStore,
    state: Mutex<CoreState>,
    discovery: DiscoveryService,
    textures: TextureSurfaceRegistry,
    events: broadcast::Sender<CoreEvent>,
}

impl CoreFacade {
    /// Initializes the facade using `settings_path` for `AppSettings` storage.
    #[must_use]
    pub fn with_settings_path(settings_path: PathBuf) -> Self {
        let store = SettingsStore::new(settings_path, None);
        let settings = store.load();
        let (events, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY);

        let supported_modes = vec![
            VirtualDisplayMode {
                width: 1920,
                height: 1080,
                refresh_rate_hz: 60,
            },
            VirtualDisplayMode {
                width: 2560,
                height: 1440,
                refresh_rate_hz: 60,
            },
            VirtualDisplayMode {
                width: 2560,
                height: 1440,
                refresh_rate_hz: 120,
            },
        ];

        Self {
            store,
            state: Mutex::new(CoreState {
                settings,
                trusted: Vec::new(),
                sources: Vec::new(),
                active_source_id: None,
                telemetry: StreamTelemetryDto::default(),
                transfers: Vec::new(),
                wireless_display: WirelessDisplayStatusDto {
                    active: false,
                    active_mode: None,
                    supported_modes,
                },
            }),
            discovery: DiscoveryService::default(),
            textures: TextureSurfaceRegistry::new(),
            events,
        }
    }

    /// Subscribes to reactive [`CoreEvent`] notifications.
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> {
        self.events.subscribe()
    }

    /// Returns honest OS capabilities for the current build target (ADR-004 / ADR-007).
    #[must_use]
    pub fn platform_capabilities(&self) -> PlatformCapabilitiesDto {
        PlatformCapabilitiesDto {
            platform: std::env::consts::OS.to_owned(),
            supports_host_capture: true,
            supports_incoming_remote_control: !cfg!(target_os = "ios"),
            supports_wireless_display_receiver: true,
            supports_virtual_display_host: cfg!(any(
                target_os = "windows",
                target_os = "linux",
                target_os = "macos"
            )),
        }
    }

    /// Returns `AGPL-3.0-only` license and Corresponding Source metadata (AGPL §§ 6 & 13).
    #[must_use]
    pub fn corresponding_source(&self) -> CorrespondingSourceDto {
        CorrespondingSourceDto {
            spdx_license: env!("CARGO_PKG_LICENSE").to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            repository_url: env!("CARGO_PKG_REPOSITORY").to_owned(),
        }
    }

    /// Returns the current [`AppSettings`].
    #[must_use]
    pub fn settings(&self) -> AppSettings {
        self.lock().settings.clone()
    }

    /// Persists updated [`AppSettings`] atomically and emits `SettingsUpdated`.
    ///
    /// # Errors
    ///
    /// Returns [`FacadeError::Persistence`] if writing to disk fails.
    pub fn save_settings(&self, settings: AppSettings) -> Result<(), FacadeError> {
        self.store
            .save(&settings)
            .map_err(|err| FacadeError::Persistence(err.to_string()))?;
        self.lock().settings = settings.clone();
        let _ = self.events.send(CoreEvent::SettingsUpdated(settings));
        Ok(())
    }

    /// Applies a named transmission preset (`quality`, `balanced`, `speed`, `custom`)
    /// and persists the updated settings.
    ///
    /// # Errors
    ///
    /// Returns [`FacadeError::Persistence`] if writing to disk fails.
    pub fn apply_preset(&self, preset: TransmissionPreset) -> Result<AppSettings, FacadeError> {
        let updated = {
            let mut guard = self.lock();
            guard.settings.apply_preset(preset);
            guard.settings.clone()
        };
        self.save_settings(updated.clone())?;
        Ok(updated)
    }

    /// Validates a manual IP target and records it in the discovered list.
    ///
    /// # Errors
    ///
    /// Returns [`FacadeError::InvalidIpAddress`] when `ip` is not a valid IP literal.
    pub fn add_manual_ip_target(
        &self,
        ip: &str,
        stream_port: u16,
    ) -> Result<DiscoveredDeviceDto, FacadeError> {
        let parsed: IpAddr = ip
            .trim()
            .parse()
            .map_err(|_| FacadeError::InvalidIpAddress(ip.to_owned()))?;
        let device = DiscoveredDeviceDto {
            name: format!("Manual ({parsed})"),
            ip_address: parsed.to_string(),
            stream_port,
            is_hosting: true,
            is_wireless_display_receiver: false,
        };
        self.discovery.add_manual(device.clone());
        let _ = self
            .events
            .send(CoreEvent::DevicesDiscovered(self.discovered_devices()));
        Ok(device)
    }

    /// Starts listening for LAN announcements on UDP `port`.
    ///
    /// # Errors
    ///
    /// Returns [`FacadeError::Discovery`] when the port cannot be opened.
    pub fn start_discovery(&self, port: u16) -> Result<(), FacadeError> {
        self.discovery
            .start(port)
            .map_err(|err| FacadeError::Discovery(err.to_string()))
    }

    /// Stops listening for LAN announcements.
    pub fn stop_discovery(&self) {
        self.discovery.stop();
    }

    /// Lists peers announced recently plus manual endpoints.
    #[must_use]
    pub fn discovered_devices(&self) -> Vec<DiscoveredDeviceDto> {
        self.discovery.devices()
    }

    /// Computes a 6-digit SAS pairing challenge (ADR-001) from both peer
    /// certificates and 32-byte nonces.
    ///
    /// # Errors
    ///
    /// Returns [`FacadeError::Persistence`] if SAS credentials are invalid.
    pub fn compute_sas_challenge(
        &self,
        peer_name: &str,
        peer_fingerprint: &str,
        credentials: &PairingCredentials<'_>,
    ) -> Result<SasChallengeDto, FacadeError> {
        let sas =
            compute_sas(1, credentials).map_err(|err| FacadeError::Persistence(err.to_string()))?;
        Ok(SasChallengeDto {
            peer_name: peer_name.to_owned(),
            peer_fingerprint: peer_fingerprint.to_owned(),
            sas_code: sas.formatted,
        })
    }

    /// Adds or replaces a trusted device entry.
    pub fn upsert_trusted_device(&self, device: TrustedDeviceDto) {
        let mut guard = self.lock();
        guard
            .trusted
            .retain(|existing| existing.fingerprint != device.fingerprint);
        guard.trusted.push(device);
    }

    /// Lists all trusted devices.
    #[must_use]
    pub fn list_trusted_devices(&self) -> Vec<TrustedDeviceDto> {
        self.lock().trusted.clone()
    }

    /// Updates granular permissions for a trusted device.
    ///
    /// # Errors
    ///
    /// Returns [`FacadeError::DeviceNotFound`] if the fingerprint is unknown.
    pub fn update_device_permissions(
        &self,
        fingerprint: &str,
        permissions: DevicePermissionsDto,
    ) -> Result<(), FacadeError> {
        let mut guard = self.lock();
        let Some(device) = guard
            .trusted
            .iter_mut()
            .find(|item| item.fingerprint.eq_ignore_ascii_case(fingerprint))
        else {
            return Err(FacadeError::DeviceNotFound(fingerprint.to_owned()));
        };
        device.permissions = permissions;
        Ok(())
    }

    /// Marks a trusted device as revoked.
    ///
    /// # Errors
    ///
    /// Returns [`FacadeError::DeviceNotFound`] if the fingerprint is unknown.
    pub fn revoke_device(&self, fingerprint: &str) -> Result<(), FacadeError> {
        let mut guard = self.lock();
        let Some(device) = guard
            .trusted
            .iter_mut()
            .find(|item| item.fingerprint.eq_ignore_ascii_case(fingerprint))
        else {
            return Err(FacadeError::DeviceNotFound(fingerprint.to_owned()));
        };
        device.is_revoked = true;
        Ok(())
    }

    /// Registers a zero-copy GPU video texture surface for the Flutter viewer.
    #[must_use]
    pub fn register_video_texture(
        &self,
        backend: TextureBackend,
        width: u32,
        height: u32,
    ) -> GpuTextureDescriptor {
        self.textures.register(backend, width, height)
    }

    /// Updates the available capture sources and selects the primary source if unset.
    pub fn set_capture_sources(&self, sources: Vec<CaptureSourceDto>) {
        let mut guard = self.lock();
        if guard.active_source_id.is_none() {
            guard.active_source_id = sources
                .iter()
                .find(|s| s.is_primary)
                .or_else(|| sources.first())
                .map(|s| s.id.clone());
        }
        guard.sources = sources;
    }

    /// Returns the current capture sources and active selection.
    #[must_use]
    pub fn capture_sources(&self) -> (Vec<CaptureSourceDto>, Option<String>) {
        let guard = self.lock();
        (guard.sources.clone(), guard.active_source_id.clone())
    }

    /// Publishes an updated telemetry snapshot to subscribers.
    pub fn publish_telemetry(&self, telemetry: StreamTelemetryDto) {
        self.lock().telemetry = telemetry;
        let _ = self.events.send(CoreEvent::TelemetryUpdated(telemetry));
    }

    /// Records or updates a file transfer item and emits `FileTransferUpdated`.
    pub fn upsert_file_transfer(&self, item: FileTransferItemDto) {
        let mut guard = self.lock();
        guard
            .transfers
            .retain(|existing| existing.transfer_id != item.transfer_id);
        guard.transfers.push(item.clone());
        drop(guard);
        let _ = self.events.send(CoreEvent::FileTransferUpdated(item));
    }

    /// Activates wireless display projection with `mode` after domain validation.
    ///
    /// # Errors
    ///
    /// Returns [`FacadeError::UnsupportedDisplayMode`] when `mode` is outside limits.
    pub fn start_wireless_display(
        &self,
        mode: VirtualDisplayMode,
    ) -> Result<WirelessDisplayStatusDto, FacadeError> {
        if !VirtualDisplayModeValidator::is_supported(&mode) {
            return Err(FacadeError::UnsupportedDisplayMode);
        }
        let status = {
            let mut guard = self.lock();
            guard.wireless_display.active = true;
            guard.wireless_display.active_mode = Some(mode);
            guard.wireless_display.clone()
        };
        let _ = self
            .events
            .send(CoreEvent::WirelessDisplayUpdated(status.clone()));
        Ok(status)
    }

    /// Stops wireless display projection.
    #[must_use]
    pub fn stop_wireless_display(&self) -> WirelessDisplayStatusDto {
        let status = {
            let mut guard = self.lock();
            guard.wireless_display.active = false;
            guard.wireless_display.active_mode = None;
            guard.wireless_display.clone()
        };
        let _ = self
            .events
            .send(CoreEvent::WirelessDisplayUpdated(status.clone()));
        status
    }

    fn lock(&self) -> MutexGuard<'_, CoreState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
