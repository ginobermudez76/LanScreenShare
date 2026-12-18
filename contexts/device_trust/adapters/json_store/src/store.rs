//! File-backed paired device store with atomic writes.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use device_trust_app::ports::{PairedDeviceStore, StoreError};
use device_trust_domain::paired_device::PairedDevice;
use device_trust_domain::permissions::DevicePermissions;
use shared_kernel::clock::{Clock, SystemClock};
use shared_kernel::ids::DeviceFingerprint;

use crate::dto::PairedDeviceDto;

/// Default location of `trusted_devices.json`, matching the .NET app data
/// folder per platform.
#[must_use]
pub fn default_file_path() -> PathBuf {
    default_data_directory().map_or_else(
        || PathBuf::from("trusted_devices.json"),
        |directory| {
            directory
                .join("LanScreenShare")
                .join("trusted_devices.json")
        },
    )
}

fn default_data_directory() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
        })
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|home| PathBuf::from(home).join(".local").join("share"))
            })
    }
}

/// JSON-file implementation of [`PairedDeviceStore`].
#[derive(Debug)]
pub struct JsonPairedDeviceStore {
    file_path: PathBuf,
    lock: Mutex<()>,
}

impl JsonPairedDeviceStore {
    /// Creates a store over an explicit file path.
    pub fn new(file_path: impl Into<PathBuf>) -> Self {
        Self {
            file_path: file_path.into(),
            lock: Mutex::new(()),
        }
    }

    /// Creates a store at [`default_file_path`].
    #[must_use]
    pub fn with_default_path() -> Self {
        Self::new(default_file_path())
    }

    /// Path of the backing file.
    #[must_use]
    pub fn file_path(&self) -> &Path {
        &self.file_path
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn query<T>(&self, query: impl FnOnce(&[PairedDevice]) -> T) -> Result<T, StoreError> {
        let _guard = self.lock();
        let devices = self.load()?;
        Ok(query(&devices))
    }

    fn mutate(
        &self,
        mutate: impl FnOnce(&mut Vec<PairedDevice>) -> bool,
    ) -> Result<(), StoreError> {
        let _guard = self.lock();
        let mut devices = self.load()?;
        if mutate(&mut devices) {
            self.save(&devices)?;
        }
        Ok(())
    }

    fn load(&self) -> Result<Vec<PairedDevice>, StoreError> {
        if !self.file_path.exists() {
            return Ok(Vec::new());
        }
        let json = std::fs::read_to_string(&self.file_path).map_err(|error| io_error(&error))?;
        if let Ok(dtos) = serde_json::from_str::<Vec<PairedDeviceDto>>(&json) {
            return Ok(dtos.into_iter().map(PairedDevice::from).collect());
        }
        // Back up the corrupt file instead of overwriting it blindly.
        self.backup_corrupt_file();
        Ok(Vec::new())
    }

    fn backup_corrupt_file(&self) {
        let timestamp = corrupt_timestamp();
        let backup = PathBuf::from(format!("{}.corrupt.{timestamp}", self.file_path.display()));
        let _ = std::fs::copy(&self.file_path, backup);
    }

    fn save(&self, devices: &[PairedDevice]) -> Result<(), StoreError> {
        if let Some(parent) = self.file_path.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                std::fs::create_dir_all(parent).map_err(|error| io_error(&error))?;
            }
        }

        let dtos: Vec<PairedDeviceDto> =
            devices.iter().cloned().map(PairedDeviceDto::from).collect();
        let json = serde_json::to_string_pretty(&dtos).map_err(|error| json_error(&error))?;

        let temp_path = temp_path_for(&self.file_path);
        std::fs::write(&temp_path, json).map_err(|error| io_error(&error))?;
        if let Err(error) = std::fs::rename(&temp_path, &self.file_path) {
            let _ = std::fs::remove_file(&temp_path);
            return Err(io_error(&error));
        }
        Ok(())
    }
}

impl PairedDeviceStore for JsonPairedDeviceStore {
    fn is_device_paired(&self, fingerprint: &DeviceFingerprint) -> Result<bool, StoreError> {
        self.query(|devices| {
            devices
                .iter()
                .any(|device| matches_fingerprint(device, fingerprint))
        })
    }

    fn is_device_revoked(&self, fingerprint: &DeviceFingerprint) -> Result<bool, StoreError> {
        self.query(|devices| {
            devices
                .iter()
                .find(|device| matches_fingerprint(device, fingerprint))
                .is_some_and(|device| device.is_revoked)
        })
    }

    fn get_paired_device(
        &self,
        fingerprint: &DeviceFingerprint,
    ) -> Result<Option<PairedDevice>, StoreError> {
        self.query(|devices| {
            devices
                .iter()
                .find(|device| matches_fingerprint(device, fingerprint))
                .cloned()
        })
    }

    fn get_all_paired_devices(&self) -> Result<Vec<PairedDevice>, StoreError> {
        self.query(<[PairedDevice]>::to_vec)
    }

    fn add_paired_device(&self, device: &PairedDevice) -> Result<(), StoreError> {
        self.mutate(|devices| {
            match devices
                .iter_mut()
                .find(|existing| matches_fingerprint(existing, &device.public_key_fingerprint))
            {
                Some(existing) => *existing = device.clone(),
                None => devices.push(device.clone()),
            }
            true
        })
    }

    fn revoke_device(&self, fingerprint: &DeviceFingerprint) -> Result<(), StoreError> {
        self.mutate(|devices| {
            update_device(devices, fingerprint, |device| device.is_revoked = true)
        })
    }

    fn unrevoke_device(&self, fingerprint: &DeviceFingerprint) -> Result<(), StoreError> {
        self.mutate(|devices| {
            update_device(devices, fingerprint, |device| device.is_revoked = false)
        })
    }

    fn update_last_seen(
        &self,
        fingerprint: &DeviceFingerprint,
        seen_at_ms: Option<i64>,
    ) -> Result<(), StoreError> {
        let seen_at = seen_at_ms.unwrap_or_else(|| SystemClock.now_ms());
        self.mutate(|devices| {
            update_device(devices, fingerprint, |device| {
                device.last_seen_at_ms = seen_at;
            })
        })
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
        let permissions = *permissions;
        self.mutate(|devices| {
            update_device(devices, fingerprint, |device| {
                device.alias = normalized_alias;
                device.permissions = Some(permissions);
            })
        })
    }

    fn remove_device(&self, fingerprint: &DeviceFingerprint) -> Result<(), StoreError> {
        self.mutate(|devices| {
            let before = devices.len();
            devices.retain(|device| !matches_fingerprint(device, fingerprint));
            devices.len() != before
        })
    }

    fn clear_all_devices(&self) -> Result<(), StoreError> {
        self.mutate(|devices| {
            let had_any = !devices.is_empty();
            devices.clear();
            had_any
        })
    }
}

fn matches_fingerprint(device: &PairedDevice, fingerprint: &DeviceFingerprint) -> bool {
    device
        .public_key_fingerprint
        .as_str()
        .eq_ignore_ascii_case(fingerprint.as_str())
}

fn update_device(
    devices: &mut [PairedDevice],
    fingerprint: &DeviceFingerprint,
    transform: impl FnOnce(&mut PairedDevice),
) -> bool {
    match devices
        .iter_mut()
        .find(|device| matches_fingerprint(device, fingerprint))
    {
        Some(device) => {
            transform(device);
            true
        }
        None => false,
    }
}

fn temp_path_for(path: &Path) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    PathBuf::from(format!("{}.tmp.{nanos}", path.display()))
}

fn corrupt_timestamp() -> String {
    let now_ms = SystemClock.now_ms();
    let Ok(datetime) = time::OffsetDateTime::from_unix_timestamp(now_ms.div_euclid(1_000)) else {
        return "unknown".to_owned();
    };
    format!(
        "{:04}{:02}{:02}{:02}{:02}{:02}",
        datetime.year(),
        u8::from(datetime.month()),
        datetime.day(),
        datetime.hour(),
        datetime.minute(),
        datetime.second()
    )
}

fn io_error(error: &std::io::Error) -> StoreError {
    StoreError::new(format!("I/O error: {error}"))
}

fn json_error(error: &serde_json::Error) -> StoreError {
    StoreError::new(format!("JSON error: {error}"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::atomic::{AtomicU64, Ordering};

    use device_trust_domain::paired_device::PairedDevice;
    use shared_kernel::ids::DeviceName;

    use super::*;

    struct TempStore {
        directory: PathBuf,
        store: JsonPairedDeviceStore,
    }

    impl TempStore {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let directory = std::env::temp_dir().join(format!(
                "lss-json-store-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::SeqCst)
            ));
            std::fs::create_dir_all(&directory).unwrap();
            let store = JsonPairedDeviceStore::new(directory.join("trusted_devices.json"));
            Self { directory, store }
        }
    }

    impl Drop for TempStore {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }

    fn device(fingerprint: &str) -> PairedDevice {
        PairedDevice::new(
            "dev-1",
            DeviceName::new("Laptop"),
            DeviceFingerprint::new(fingerprint),
            1_000,
        )
    }

    #[test]
    fn crud_lifecycle_persists_between_instances() {
        let temp = TempStore::new();
        let fingerprint = DeviceFingerprint::new("SHA256:AA");

        assert!(!temp.store.is_device_paired(&fingerprint).unwrap());
        temp.store.add_paired_device(&device("SHA256:AA")).unwrap();
        assert!(temp.store.is_device_paired(&fingerprint).unwrap());
        assert!(!temp.store.is_device_revoked(&fingerprint).unwrap());

        temp.store.revoke_device(&fingerprint).unwrap();
        assert!(temp.store.is_device_revoked(&fingerprint).unwrap());
        temp.store.unrevoke_device(&fingerprint).unwrap();
        assert!(!temp.store.is_device_revoked(&fingerprint).unwrap());

        temp.store
            .update_device_settings(
                &fingerprint,
                Some("  Studio  "),
                &DevicePermissions::default(),
            )
            .unwrap();
        temp.store.update_last_seen(&fingerprint, Some(42)).unwrap();

        // A second instance reads the same file.
        let reopened = JsonPairedDeviceStore::new(temp.store.file_path());
        let stored = reopened.get_paired_device(&fingerprint).unwrap().unwrap();
        assert_eq!(stored.alias.as_deref(), Some("Studio"));
        assert_eq!(stored.last_seen_at_ms, 42);

        reopened.remove_device(&fingerprint).unwrap();
        assert!(!reopened.is_device_paired(&fingerprint).unwrap());
    }

    #[test]
    fn fingerprint_matching_is_case_insensitive() {
        let temp = TempStore::new();
        temp.store
            .add_paired_device(&device("SHA256:AbCd"))
            .unwrap();
        assert!(
            temp.store
                .is_device_paired(&DeviceFingerprint::new("sha256:abcd"))
                .unwrap()
        );
        temp.store
            .revoke_device(&DeviceFingerprint::new("SHA256:ABCD"))
            .unwrap();
        assert!(
            temp.store
                .is_device_revoked(&DeviceFingerprint::new("sha256:abcd"))
                .unwrap()
        );
    }

    #[test]
    fn reads_the_reference_dotnet_json_format() {
        let temp = TempStore::new();
        let json = r#"[
  {
    "DeviceId": "dev-1",
    "DeviceName": "Laptop-Trusted",
    "PublicKeyFingerprint": "SHA256:112233445566778899AABBCCDDEEFF00112233445566778899AABBCCDDEEFF00",
    "PairedAt": "2026-11-19T15:17:58.1234567Z",
    "LastSeenAt": "2026-11-20T10:00:00Z",
    "IsRevoked": false,
    "Alias": "Studio",
    "Permissions": {
      "AccessMode": 1,
      "AllowRemoteControl": true,
      "AllowSourceSwitch": false,
      "AllowClipboardSync": true,
      "AllowFileTransfer": false
    }
  }
]"#;
        std::fs::write(temp.store.file_path(), json).unwrap();

        let devices = temp.store.get_all_paired_devices().unwrap();
        assert_eq!(devices.len(), 1);
        let stored = &devices[0];
        assert_eq!(stored.device_name.as_str(), "Laptop-Trusted");
        assert_eq!(stored.alias.as_deref(), Some("Studio"));
        assert_eq!(stored.paired_at_ms, 1_795_101_478_123);
        let permissions = stored.effective_permissions();
        assert_eq!(
            permissions.access_mode,
            device_trust_domain::permissions::DeviceAccessMode::AskEveryTime
        );
        assert!(!permissions.allow_source_switch);
    }

    #[test]
    fn writes_the_reference_dotnet_json_format() {
        let temp = TempStore::new();
        temp.store
            .add_paired_device(&PairedDevice {
                permissions: Some(DevicePermissions {
                    allow_remote_control: false,
                    ..DevicePermissions::default()
                }),
                ..device("SHA256:AA")
            })
            .unwrap();

        let json = std::fs::read_to_string(temp.store.file_path()).unwrap();
        assert!(json.contains("\"DeviceId\": \"dev-1\""));
        assert!(json.contains("\"PublicKeyFingerprint\": \"SHA256:AA\""));
        assert!(json.contains("\"PairedAt\": \"1970-01-01T00:00:01.000Z\""));
        assert!(json.contains("\"AccessMode\": 0"));
        assert!(json.contains("\"AllowRemoteControl\": false"));
        assert!(json.contains("\"Alias\": null"));
    }

    #[test]
    fn corrupt_file_is_backed_up_and_treated_as_empty() {
        let temp = TempStore::new();
        std::fs::write(temp.store.file_path(), "{not json").unwrap();

        assert_eq!(temp.store.get_all_paired_devices().unwrap(), Vec::new());

        let backups: Vec<PathBuf> = std::fs::read_dir(&temp.directory)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.contains(".corrupt."))
            })
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(std::fs::read_to_string(&backups[0]).unwrap(), "{not json");
    }

    #[test]
    fn atomic_write_leaves_only_the_target_file() {
        let temp = TempStore::new();
        temp.store.add_paired_device(&device("SHA256:AA")).unwrap();

        let entries: Vec<PathBuf> = std::fs::read_dir(&temp.directory)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .collect();
        assert_eq!(entries, vec![temp.store.file_path().to_path_buf()]);
    }

    #[test]
    fn updates_missing_device_do_not_create_the_file() {
        let temp = TempStore::new();
        temp.store
            .revoke_device(&DeviceFingerprint::new("SHA256:missing"))
            .unwrap();
        assert!(!temp.store.file_path().exists());
    }
}
