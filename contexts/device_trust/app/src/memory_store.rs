//! In-memory paired device store.
//!
//! Useful for tests, tooling and desktop demo mode. Production adapters
//! (DPAPI, Keychain, keyring, JSON file) implement the same port.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use device_trust_domain::paired_device::PairedDevice;
use device_trust_domain::permissions::DevicePermissions;
use shared_kernel::clock::{Clock, SystemClock};
use shared_kernel::ids::DeviceFingerprint;

use crate::ports::{PairedDeviceStore, StoreError};

/// Thread-safe in-memory implementation of [`PairedDeviceStore`].
#[derive(Debug, Default)]
pub struct MemoryPairedDeviceStore {
    devices: Mutex<HashMap<String, PairedDevice>>,
}

fn normalized_key(fingerprint: &DeviceFingerprint) -> String {
    fingerprint.as_str().trim().to_ascii_uppercase()
}

impl MemoryPairedDeviceStore {
    /// Creates an empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts a device (test convenience).
    pub fn insert(&self, device: PairedDevice) {
        let key = normalized_key(&device.public_key_fingerprint);
        self.lock().insert(key, device);
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, PairedDevice>> {
        self.devices.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn update(&self, fingerprint: &DeviceFingerprint, transform: impl FnOnce(&mut PairedDevice)) {
        let key = normalized_key(fingerprint);
        if let Some(device) = self.lock().get_mut(&key) {
            transform(device);
        }
    }
}

impl PairedDeviceStore for MemoryPairedDeviceStore {
    fn is_device_paired(&self, fingerprint: &DeviceFingerprint) -> Result<bool, StoreError> {
        Ok(self.lock().contains_key(&normalized_key(fingerprint)))
    }

    fn is_device_revoked(&self, fingerprint: &DeviceFingerprint) -> Result<bool, StoreError> {
        Ok(self
            .lock()
            .get(&normalized_key(fingerprint))
            .is_some_and(|device| device.is_revoked))
    }

    fn get_paired_device(
        &self,
        fingerprint: &DeviceFingerprint,
    ) -> Result<Option<PairedDevice>, StoreError> {
        Ok(self.lock().get(&normalized_key(fingerprint)).cloned())
    }

    fn get_all_paired_devices(&self) -> Result<Vec<PairedDevice>, StoreError> {
        let mut devices: Vec<PairedDevice> = self.lock().values().cloned().collect();
        devices.sort_by(|left, right| {
            normalized_key(&left.public_key_fingerprint)
                .cmp(&normalized_key(&right.public_key_fingerprint))
        });
        Ok(devices)
    }

    fn add_paired_device(&self, device: &PairedDevice) -> Result<(), StoreError> {
        let key = normalized_key(&device.public_key_fingerprint);
        self.lock().insert(key, device.clone());
        Ok(())
    }

    fn revoke_device(&self, fingerprint: &DeviceFingerprint) -> Result<(), StoreError> {
        self.update(fingerprint, |device| device.is_revoked = true);
        Ok(())
    }

    fn unrevoke_device(&self, fingerprint: &DeviceFingerprint) -> Result<(), StoreError> {
        self.update(fingerprint, |device| device.is_revoked = false);
        Ok(())
    }

    fn update_last_seen(
        &self,
        fingerprint: &DeviceFingerprint,
        seen_at_ms: Option<i64>,
    ) -> Result<(), StoreError> {
        let seen_at = seen_at_ms.unwrap_or_else(|| SystemClock.now_ms());
        self.update(fingerprint, |device| device.last_seen_at_ms = seen_at);
        Ok(())
    }

    fn update_device_settings(
        &self,
        fingerprint: &DeviceFingerprint,
        alias: Option<&str>,
        permissions: &DevicePermissions,
    ) -> Result<(), StoreError> {
        let normalized_alias = alias
            .map(str::trim)
            .filter(|alias| !alias.is_empty())
            .map(str::to_owned);
        self.update(fingerprint, |device| {
            device.alias = normalized_alias;
            device.permissions = Some(*permissions);
        });
        Ok(())
    }

    fn remove_device(&self, fingerprint: &DeviceFingerprint) -> Result<(), StoreError> {
        self.lock().remove(&normalized_key(fingerprint));
        Ok(())
    }

    fn clear_all_devices(&self) -> Result<(), StoreError> {
        self.lock().clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use shared_kernel::ids::DeviceName;

    fn fingerprint() -> DeviceFingerprint {
        DeviceFingerprint::new("SHA256:AA")
    }

    fn device() -> PairedDevice {
        PairedDevice::new("dev-1", DeviceName::new("Laptop"), fingerprint(), 1_000)
    }

    #[test]
    fn crud_lifecycle() {
        let store = MemoryPairedDeviceStore::new();
        assert!(!store.is_device_paired(&fingerprint()).unwrap());

        store.insert(device());
        assert!(store.is_device_paired(&fingerprint()).unwrap());
        assert!(!store.is_device_revoked(&fingerprint()).unwrap());

        store.revoke_device(&fingerprint()).unwrap();
        assert!(store.is_device_revoked(&fingerprint()).unwrap());
        store.unrevoke_device(&fingerprint()).unwrap();
        assert!(!store.is_device_revoked(&fingerprint()).unwrap());

        store
            .update_device_settings(
                &fingerprint(),
                Some("  Studio  "),
                &DevicePermissions::default(),
            )
            .unwrap();
        let updated = store.get_paired_device(&fingerprint()).unwrap().unwrap();
        assert_eq!(updated.alias.as_deref(), Some("Studio"));

        store.update_last_seen(&fingerprint(), Some(42)).unwrap();
        assert_eq!(
            store
                .get_paired_device(&fingerprint())
                .unwrap()
                .unwrap()
                .last_seen_at_ms,
            42
        );

        store.remove_device(&fingerprint()).unwrap();
        assert_eq!(store.get_all_paired_devices().unwrap(), Vec::new());
    }

    #[test]
    fn blank_alias_is_normalized_to_none() {
        let store = MemoryPairedDeviceStore::new();
        store.insert(device());
        store
            .update_device_settings(&fingerprint(), Some("   "), &DevicePermissions::default())
            .unwrap();
        assert_eq!(
            store
                .get_paired_device(&fingerprint())
                .unwrap()
                .unwrap()
                .alias,
            None
        );
    }
}
