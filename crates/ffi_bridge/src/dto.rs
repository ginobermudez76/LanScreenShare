//! FFI-safe DTOs exchanged between the Rust core and `apps/flutter_client`.

use device_trust_domain::permissions::DevicePermissions;
use serde::{Deserialize, Serialize};
use shared_kernel::settings::AppSettings;
use wireless_display_domain::mode::VirtualDisplayMode;

/// Target device form factor reported by the Flutter shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FormFactor {
    /// Windows, Linux, or macOS desktop window.
    Desktop,
    /// Large touch screen (iPad / Android tablet, `>= 840 dp`).
    Tablet,
    /// Compact touch screen (phone, `< 840 dp`).
    Phone,
}

/// Explicit capability declaration per platform (ADR-004 / ADR-007).
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformCapabilitiesDto {
    /// Platform name (`windows`, `linux`, `macos`, `android`, `ios`).
    pub platform: String,
    /// Whether this device can act as a screen-sharing host.
    pub supports_host_capture: bool,
    /// Whether incoming remote input injection is permitted by the OS.
    pub supports_incoming_remote_control: bool,
    /// Whether this device can act as a wireless display receiver (port 5005).
    pub supports_wireless_display_receiver: bool,
    /// Whether this device can create virtual extended displays as a host.
    pub supports_virtual_display_host: bool,
}

/// Public part of this device's mTLS identity. The private key never crosses FFI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalIdentityDto {
    /// Canonical `SHA256:<HEX>` certificate fingerprint.
    pub fingerprint: String,
}

/// Peer discovered on the LAN or added manually by IP.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredDeviceDto {
    /// Visible device name.
    pub name: String,
    /// IPv4/IPv6 address.
    pub ip_address: String,
    /// Primary video stream port (default 5001).
    pub stream_port: u16,
    /// Whether the peer is currently hosting a stream.
    pub is_hosting: bool,
    /// Whether the peer accepts wireless display invitations (port 5005).
    pub is_wireless_display_receiver: bool,
}

/// Granular per-device permissions mirroring `DevicePermissions`.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicePermissionsDto {
    /// Remote keyboard/mouse control.
    pub allow_remote_control: bool,
    /// Switching the active capture monitor/window.
    pub allow_source_switch: bool,
    /// Bidirectional file transfer (LSFT).
    pub allow_file_transfer: bool,
    /// Explicit clipboard synchronization.
    pub allow_clipboard_sync: bool,
}

impl From<DevicePermissions> for DevicePermissionsDto {
    fn from(value: DevicePermissions) -> Self {
        Self {
            allow_remote_control: value.allow_remote_control,
            allow_source_switch: value.allow_source_switch,
            allow_file_transfer: value.allow_file_transfer,
            allow_clipboard_sync: value.allow_clipboard_sync,
        }
    }
}

impl From<DevicePermissionsDto> for DevicePermissions {
    fn from(value: DevicePermissionsDto) -> Self {
        Self {
            allow_remote_control: value.allow_remote_control,
            allow_source_switch: value.allow_source_switch,
            allow_file_transfer: value.allow_file_transfer,
            allow_clipboard_sync: value.allow_clipboard_sync,
            ..Self::default()
        }
    }
}

/// Paired/trusted peer record shown in the trust management view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustedDeviceDto {
    /// SHA-256 certificate fingerprint (`SHA256:...`).
    pub fingerprint: String,
    /// Display name.
    pub name: String,
    /// Whether the device has been revoked.
    pub is_revoked: bool,
    /// Granular permissions granted to this peer.
    pub permissions: DevicePermissionsDto,
}

/// SAS 6-digit pairing verification challenge (ADR-001).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SasChallengeDto {
    /// Peer display name.
    pub peer_name: String,
    /// Peer certificate SHA-256 fingerprint.
    pub peer_fingerprint: String,
    /// 6-digit SAS code formatted as `XXX-XXX`.
    pub sas_code: String,
}

/// Outcome of asking a host for a connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingStepDto {
    /// Code to compare, or `None` when both devices already trust each other.
    pub challenge: Option<SasChallengeDto>,
}

/// Selectable monitor or application window capture source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureSourceDto {
    /// Stable source identifier.
    pub id: String,
    /// Human-readable label (e.g. `Monitor 1 (1920x1080)`).
    pub label: String,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Whether this source is the primary display.
    pub is_primary: bool,
}

/// Live viewer/host telemetry snapshot rendered in the HUD overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamTelemetryDto {
    /// Measured render FPS.
    pub fps: u32,
    /// Round-trip latency in milliseconds.
    pub rtt_ms: u32,
    /// Audio-video drift in milliseconds.
    pub av_drift_ms: i32,
    /// Dropped frames counter.
    pub dropped_frames: u32,
    /// Connected viewer count (when hosting).
    pub connected_viewers: u32,
}

/// State of one active or completed file transfer item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileTransferItemDto {
    /// Transfer identifier (GUID).
    pub transfer_id: String,
    /// Sanitized file name.
    pub file_name: String,
    /// Bytes transferred so far.
    pub bytes_transferred: u64,
    /// Total file size in bytes.
    pub total_bytes: u64,
    /// `true` for upload, `false` for download.
    pub is_upload: bool,
    /// Current status (`in_progress`, `completed`, `failed`, `cancelled`).
    pub status: String,
}

/// Wireless display projection state for the UI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WirelessDisplayStatusDto {
    /// Whether a projection is active.
    pub active: bool,
    /// Active virtual display mode, if any.
    pub active_mode: Option<VirtualDisplayMode>,
    /// Supported preset modes.
    pub supported_modes: Vec<VirtualDisplayMode>,
}

/// AGPL-3.0-only license and Corresponding Source notice (AGPL §§ 6 & 13).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorrespondingSourceDto {
    /// SPDX identifier (`AGPL-3.0-only`).
    pub spdx_license: String,
    /// Application version.
    pub version: String,
    /// Canonical repository URL for Corresponding Source.
    pub repository_url: String,
}

/// Reactive events pushed from the Rust core to Flutter over a stream.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CoreEvent {
    /// Updated settings persisted to disk.
    SettingsUpdated(AppSettings),
    /// Updated list of discovered LAN devices.
    DevicesDiscovered(Vec<DiscoveredDeviceDto>),
    /// Updated live stream telemetry.
    TelemetryUpdated(StreamTelemetryDto),
    /// Updated file transfer item.
    FileTransferUpdated(FileTransferItemDto),
    /// Updated wireless display projection state.
    WirelessDisplayUpdated(WirelessDisplayStatusDto),
}
