//! JSON shapes of the .NET `trusted_devices.json` file.
//!
//! Kept separate from the domain so the persisted format is an explicit
//! contract: `PascalCase` names, ISO-8601 timestamps and numeric access mode.

use device_trust_domain::paired_device::PairedDevice;
use device_trust_domain::permissions::{DeviceAccessMode, DevicePermissions};
use shared_kernel::ids::{DeviceFingerprint, DeviceName};

use crate::dotnet_timestamp::DotNetTimestamp;

/// Permissions as serialized by `System.Text.Json`.
#[allow(clippy::struct_excessive_bools)] // mirrors the wire permission flags
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct DevicePermissionsDto {
    /// `DeviceAccessMode` as a number (`0` = `Auto`, `1` = `AskEveryTime`).
    pub access_mode: i32,
    /// Allow remote control.
    pub allow_remote_control: bool,
    /// Allow switching the capture source.
    pub allow_source_switch: bool,
    /// Allow clipboard sync.
    pub allow_clipboard_sync: bool,
    /// Allow file transfer.
    pub allow_file_transfer: bool,
}

impl Default for DevicePermissionsDto {
    fn default() -> Self {
        Self::from(DevicePermissions::default())
    }
}

impl From<DevicePermissions> for DevicePermissionsDto {
    fn from(permissions: DevicePermissions) -> Self {
        Self {
            access_mode: match permissions.access_mode {
                DeviceAccessMode::Auto => 0,
                DeviceAccessMode::AskEveryTime => 1,
            },
            allow_remote_control: permissions.allow_remote_control,
            allow_source_switch: permissions.allow_source_switch,
            allow_clipboard_sync: permissions.allow_clipboard_sync,
            allow_file_transfer: permissions.allow_file_transfer,
        }
    }
}

impl From<DevicePermissionsDto> for DevicePermissions {
    fn from(dto: DevicePermissionsDto) -> Self {
        Self {
            // The reference casts any number to the enum; only 1 is meaningful.
            access_mode: if dto.access_mode == 1 {
                DeviceAccessMode::AskEveryTime
            } else {
                DeviceAccessMode::Auto
            },
            allow_remote_control: dto.allow_remote_control,
            allow_source_switch: dto.allow_source_switch,
            allow_clipboard_sync: dto.allow_clipboard_sync,
            allow_file_transfer: dto.allow_file_transfer,
        }
    }
}

/// One paired device as serialized by `System.Text.Json`.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct PairedDeviceDto {
    /// Stable device id.
    pub device_id: String,
    /// Self-reported name.
    pub device_name: String,
    /// Certificate fingerprint.
    pub public_key_fingerprint: String,
    /// Pairing time.
    pub paired_at: DotNetTimestamp,
    /// Last connection time.
    pub last_seen_at: DotNetTimestamp,
    /// Revoked flag.
    pub is_revoked: bool,
    /// User alias.
    pub alias: Option<String>,
    /// Persisted permissions (`null` when never configured).
    pub permissions: Option<DevicePermissionsDto>,
}

impl From<PairedDevice> for PairedDeviceDto {
    fn from(device: PairedDevice) -> Self {
        Self {
            device_id: device.device_id,
            device_name: device.device_name.as_str().to_owned(),
            public_key_fingerprint: device.public_key_fingerprint.as_str().to_owned(),
            paired_at: DotNetTimestamp(device.paired_at_ms),
            last_seen_at: DotNetTimestamp(device.last_seen_at_ms),
            is_revoked: device.is_revoked,
            alias: device.alias,
            permissions: device.permissions.map(DevicePermissionsDto::from),
        }
    }
}

impl From<PairedDeviceDto> for PairedDevice {
    fn from(dto: PairedDeviceDto) -> Self {
        Self {
            device_id: dto.device_id,
            device_name: DeviceName::new(dto.device_name),
            public_key_fingerprint: DeviceFingerprint::new(dto.public_key_fingerprint),
            paired_at_ms: dto.paired_at.0,
            last_seen_at_ms: dto.last_seen_at.0,
            is_revoked: dto.is_revoked,
            alias: dto.alias,
            permissions: dto.permissions.map(DevicePermissions::from),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn permissions_round_trip() {
        let permissions = DevicePermissions {
            access_mode: DeviceAccessMode::AskEveryTime,
            allow_remote_control: false,
            allow_source_switch: true,
            allow_clipboard_sync: false,
            allow_file_transfer: true,
        };
        let dto = DevicePermissionsDto::from(permissions);
        assert_eq!(dto.access_mode, 1);
        assert_eq!(DevicePermissions::from(dto), permissions);
    }

    #[test]
    fn unknown_access_mode_falls_back_to_auto() {
        let dto = DevicePermissionsDto {
            access_mode: 99,
            ..DevicePermissionsDto::default()
        };
        assert_eq!(
            DevicePermissions::from(dto).access_mode,
            DeviceAccessMode::Auto
        );
    }

    #[test]
    fn device_round_trip() {
        let device = PairedDevice {
            device_id: "dev-1".to_owned(),
            device_name: DeviceName::new("Laptop"),
            public_key_fingerprint: DeviceFingerprint::new("SHA256:AA"),
            paired_at_ms: 1_000,
            last_seen_at_ms: 2_000,
            is_revoked: true,
            alias: Some("Studio".to_owned()),
            permissions: Some(DevicePermissions::default()),
        };
        assert_eq!(
            PairedDevice::from(PairedDeviceDto::from(device.clone())),
            device
        );
    }

    #[test]
    fn omitted_permission_flags_default_to_true_while_preserving_explicit_false() {
        let partial: DevicePermissionsDto =
            serde_json::from_str(r#"{"AccessMode":1,"AllowClipboardSync":false}"#).unwrap();
        assert_eq!(partial.access_mode, 1);
        assert!(partial.allow_remote_control);
        assert!(partial.allow_source_switch);
        assert!(!partial.allow_clipboard_sync);
        assert!(partial.allow_file_transfer);
    }
}
