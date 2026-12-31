//! Safe JSON-RPC dispatcher invoked by the C-ABI boundary (`c_abi.rs`).
//!
//! Exposes [`crate::api`] operations over a single versioned JSON request/response
//! envelope so Dart (`dart:ffi`) can call the Rust core with zero extra crates.

use serde::{Deserialize, Serialize};
use shared_kernel::settings::{AppSettings, TransmissionPreset};
use wireless_display_domain::mode::VirtualDisplayMode;

use crate::api;
use crate::dto::DevicePermissionsDto;
use crate::pairing::PairingTarget;

/// Transmission preset wire variant accepted by JSON-RPC.
#[derive(Clone, Copy, Debug, Deserialize)]
pub enum RpcPreset {
    /// Highest visual fidelity.
    Quality,
    /// Balanced latency and quality.
    Balanced,
    /// Lowest latency.
    Speed,
}

impl From<RpcPreset> for TransmissionPreset {
    fn from(value: RpcPreset) -> Self {
        match value {
            RpcPreset::Quality => Self::Quality,
            RpcPreset::Balanced => Self::Balanced,
            RpcPreset::Speed => Self::Speed,
        }
    }
}

/// Incoming JSON command envelope from Flutter (`dart:ffi`).
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum RpcRequest {
    /// Returns platform capabilities for the current OS.
    GetPlatformCapabilities,
    /// Returns AGPL-3.0-only Corresponding Source metadata.
    GetCorrespondingSource,
    /// Returns this device's public mTLS identity.
    GetLocalIdentity,
    /// Loads persisted settings.
    GetSettings,
    /// Persists settings atomically.
    SaveSettings {
        /// Settings payload to save.
        settings: Box<AppSettings>,
    },
    /// Applies a transmission preset (`Quality`, `Balanced`, `Speed`).
    ApplyPreset {
        /// Preset variant.
        preset: RpcPreset,
    },
    /// Validates and adds a manual IP endpoint.
    AddManualIp {
        /// Target IPv4/IPv6 address.
        ip: String,
        /// Stream port (default 5001).
        stream_port: u16,
    },
    /// Starts listening for LAN announcements.
    StartDiscovery,
    /// Stops listening for LAN announcements.
    StopDiscovery,
    /// Lists discovered and manual devices.
    ListDiscoveredDevices,
    /// Connects to a host and returns the code to compare (blocking).
    BeginPairing {
        /// Target IPv4/IPv6 address.
        ip: String,
        /// Stream port (default 5001).
        stream_port: u16,
        /// Name shown in the device list.
        name: String,
    },
    /// Confirms the code and waits for the host's user (blocking).
    ConfirmPairing,
    /// Drops the pairing in progress.
    CancelPairing,
    /// Lists trusted devices.
    ListTrustedDevices,
    /// Updates granular permissions for one trusted device.
    UpdateDevicePermissions {
        /// SHA-256 device fingerprint.
        fingerprint: String,
        /// Updated permission flags.
        permissions: DevicePermissionsDto,
    },
    /// Revokes a trusted device by fingerprint.
    RevokeDevice {
        /// SHA-256 device fingerprint.
        fingerprint: String,
    },
    /// Registers a zero-copy GPU texture surface.
    RegisterVideoTexture {
        /// Surface width in pixels.
        width: u32,
        /// Surface height in pixels.
        height: u32,
    },
    /// Starts wireless display projection.
    StartWirelessDisplay {
        /// Target display mode.
        mode: VirtualDisplayMode,
    },
    /// Stops wireless display projection.
    StopWirelessDisplay,
}

/// Outgoing JSON response envelope returned to Flutter.
#[derive(Clone, Debug, Serialize)]
pub struct RpcResponse<T: Serialize> {
    /// Whether the command succeeded.
    pub ok: bool,
    /// Serialized result payload on success.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    /// Error message on failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Executes one JSON-encoded [`RpcRequest`] and returns a JSON-encoded [`RpcResponse`].
#[must_use]
pub fn dispatch_json_command(request_json: &str) -> String {
    let request = match serde_json::from_str::<RpcRequest>(request_json) {
        Ok(req) => req,
        Err(err) => return error_json(format!("invalid_request: {err}")),
    };
    handle_request(request)
}

fn handle_request(request: RpcRequest) -> String {
    match request {
        RpcRequest::GetPlatformCapabilities => ok_json(api::get_platform_capabilities()),
        RpcRequest::GetCorrespondingSource => ok_json(api::get_corresponding_source()),
        RpcRequest::GetLocalIdentity => result_json(api::get_local_identity()),
        RpcRequest::GetSettings => ok_json(api::get_settings()),
        RpcRequest::SaveSettings { settings } => result_json(api::save_settings(*settings)),
        RpcRequest::ApplyPreset { preset } => {
            result_json(api::apply_transmission_preset(preset.into()))
        }
        RpcRequest::AddManualIp { ip, stream_port } => {
            result_json(api::add_manual_ip(&ip, stream_port))
        }
        RpcRequest::StartDiscovery => result_json(api::start_discovery()),
        RpcRequest::StopDiscovery => {
            api::stop_discovery();
            ok_json(())
        }
        RpcRequest::ListDiscoveredDevices => ok_json(api::list_discovered_devices()),
        RpcRequest::BeginPairing {
            ip,
            stream_port,
            name,
        } => result_json(api::begin_pairing(&PairingTarget {
            ip: &ip,
            port: stream_port,
            name: &name,
        })),
        RpcRequest::ConfirmPairing => result_json(api::confirm_pairing()),
        RpcRequest::CancelPairing => {
            api::cancel_pairing();
            ok_json(())
        }
        RpcRequest::ListTrustedDevices => ok_json(api::list_trusted_devices()),
        RpcRequest::UpdateDevicePermissions {
            fingerprint,
            permissions,
        } => result_json(api::update_device_permissions(&fingerprint, permissions)),
        RpcRequest::RevokeDevice { fingerprint } => {
            result_json(api::revoke_trusted_device(&fingerprint))
        }
        RpcRequest::RegisterVideoTexture { width, height } => {
            ok_json(api::register_video_texture(width, height))
        }
        RpcRequest::StartWirelessDisplay { mode } => result_json(api::start_wireless_display(mode)),
        RpcRequest::StopWirelessDisplay => ok_json(api::stop_wireless_display()),
    }
}

fn ok_json<T: Serialize>(value: T) -> String {
    let envelope = RpcResponse {
        ok: true,
        data: Some(value),
        error: None,
    };
    serde_json::to_string(&envelope)
        .unwrap_or_else(|_| r#"{"ok":false,"error":"serialization_failed"}"#.to_owned())
}

fn result_json<T: Serialize, E: std::fmt::Display>(result: Result<T, E>) -> String {
    match result {
        Ok(value) => ok_json(value),
        Err(err) => error_json(err.to_string()),
    }
}

fn error_json(message: String) -> String {
    let envelope: RpcResponse<()> = RpcResponse {
        ok: false,
        data: None,
        error: Some(message),
    };
    serde_json::to_string(&envelope)
        .unwrap_or_else(|_| r#"{"ok":false,"error":"serialization_failed"}"#.to_owned())
}
