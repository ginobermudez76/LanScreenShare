//! A device remembered after a successful pairing.

use shared_kernel::ids::{DeviceFingerprint, DeviceName};

use crate::permissions::DevicePermissions;

/// A paired peer as persisted by the trust store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairedDevice {
    /// Stable device identifier assigned at pairing time.
    pub device_id: String,
    /// Self-reported device name.
    pub device_name: DeviceName,
    /// SHA-256 fingerprint of the device certificate.
    pub public_key_fingerprint: DeviceFingerprint,
    /// Pairing time, Unix epoch milliseconds.
    pub paired_at_ms: i64,
    /// Last successful connection, Unix epoch milliseconds.
    pub last_seen_at_ms: i64,
    /// Revoked devices are refused on reconnect.
    pub is_revoked: bool,
    /// Optional user-chosen name that overrides the self-reported one.
    pub alias: Option<String>,
    /// Persisted permissions, `None` means defaults.
    pub permissions: Option<DevicePermissions>,
}

impl PairedDevice {
    /// Creates a freshly paired, non-revoked device.
    #[must_use]
    pub fn new(
        device_id: impl Into<String>,
        device_name: DeviceName,
        public_key_fingerprint: DeviceFingerprint,
        now_ms: i64,
    ) -> Self {
        Self {
            device_id: device_id.into(),
            device_name,
            public_key_fingerprint,
            paired_at_ms: now_ms,
            last_seen_at_ms: now_ms,
            is_revoked: false,
            alias: None,
            permissions: None,
        }
    }

    /// Permissions to apply, falling back to the defaults.
    #[must_use]
    pub fn effective_permissions(&self) -> DevicePermissions {
        self.permissions.unwrap_or_default()
    }

    /// Name to show in the UI: the alias when set, otherwise the device name.
    #[must_use]
    pub fn display_name(&self) -> &str {
        self.alias
            .as_deref()
            .filter(|alias| !alias.trim().is_empty())
            .unwrap_or_else(|| self.device_name.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device() -> PairedDevice {
        PairedDevice::new(
            "dev-1",
            DeviceName::new("Laptop"),
            DeviceFingerprint::new("SHA256:AA"),
            1_000,
        )
    }

    #[test]
    fn defaults_to_non_revoked_with_all_permissions() {
        let device = device();
        assert!(!device.is_revoked);
        assert_eq!(device.effective_permissions(), DevicePermissions::default());
    }

    #[test]
    fn alias_overrides_display_name_when_non_blank() {
        let mut device = device();
        assert_eq!(device.display_name(), "Laptop");
        device.alias = Some("  ".to_owned());
        assert_eq!(device.display_name(), "Laptop");
        device.alias = Some("Studio".to_owned());
        assert_eq!(device.display_name(), "Studio");
    }
}
