//! OS keyring-backed mTLS identity storage (Linux Secret Service & macOS Keychain).
//!
//! Uses a small [`SecretStore`] port so the adapter can be tested deterministically
//! in headless CI without requiring a running D-Bus daemon or macOS login keychain,
//! while production code uses [`OsKeyringSecretStore`] on Linux and macOS.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use device_trust_app::ports::{IdentityKeyStorage, IdentityMaterial, StoreError};

use crate::certificate::{decode_envelope, encode_envelope, generate_identity};
use crate::legacy_pfx::load_legacy_pfx_aes_identity;

/// Service identifier registered in the OS secret store.
pub const KEYRING_SERVICE: &str = "LanScreenShare";
/// Entry account name for the local mTLS identity envelope.
pub const KEYRING_ENTRY: &str = "mtls-identity-v1";

/// Minimal secret backend abstraction implemented by OS keyrings and test fakes.
pub trait SecretStore: Send + Sync {
    /// Reads the stored secret string, or `Ok(None)` if absent.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the underlying keyring cannot be accessed.
    fn get_secret(&self) -> Result<Option<String>, StoreError>;

    /// Persists `secret` in the underlying keyring.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the underlying keyring rejects the write.
    fn set_secret(&self, secret: &str) -> Result<(), StoreError>;

    /// Deletes the stored secret (no-op if already absent).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when deletion fails for a reason other than absence.
    fn delete_secret(&self) -> Result<(), StoreError>;
}

/// Production [`SecretStore`] backed by Linux Secret Service or macOS Keychain.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Clone, Debug)]
pub struct OsKeyringSecretStore {
    service: String,
    entry: String,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl OsKeyringSecretStore {
    /// Creates a store for `(service, entry)`.
    #[must_use]
    pub fn new(service: impl Into<String>, entry: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            entry: entry.into(),
        }
    }

    /// Creates a store using the canonical `LanScreenShare` service and entry names.
    #[must_use]
    pub fn with_default_names() -> Self {
        Self::new(KEYRING_SERVICE, KEYRING_ENTRY)
    }

    fn open_entry(&self) -> Result<keyring::Entry, StoreError> {
        keyring::Entry::new(&self.service, &self.entry)
            .map_err(|error| StoreError::new(format!("cannot open OS keyring entry: {error}")))
    }

    fn run_optional<T>(
        &self,
        action: &str,
        op: impl FnOnce(&keyring::Entry) -> Result<T, keyring::Error>,
    ) -> Result<Option<T>, StoreError> {
        let entry = self.open_entry()?;
        match op(&entry) {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(StoreError::new(format!(
                "cannot {action} identity in OS keyring: {error}"
            ))),
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl SecretStore for OsKeyringSecretStore {
    fn get_secret(&self) -> Result<Option<String>, StoreError> {
        self.run_optional("read", keyring::Entry::get_password)
    }

    fn set_secret(&self, secret: &str) -> Result<(), StoreError> {
        let entry = self.open_entry()?;
        entry.set_password(secret).map_err(|error| {
            StoreError::new(format!("cannot save identity to OS keyring: {error}"))
        })
    }

    fn delete_secret(&self) -> Result<(), StoreError> {
        self.run_optional("delete", keyring::Entry::delete_credential)
            .map(|_| ())
    }
}

/// [`IdentityKeyStorage`] backed by any [`SecretStore`], with optional one-time
/// migration from a legacy `.NET` `identity.pfx.aes` + `identity.key` directory.
#[derive(Debug)]
pub struct KeyringIdentityKeyStorage<S: SecretStore> {
    backend: S,
    legacy_dir: Option<PathBuf>,
    cached: Mutex<Option<IdentityMaterial>>,
}

impl<S: SecretStore> KeyringIdentityKeyStorage<S> {
    /// Creates a keyring-backed identity store without legacy file migration.
    #[must_use]
    pub fn new(backend: S) -> Self {
        Self {
            backend,
            legacy_dir: None,
            cached: Mutex::new(None),
        }
    }

    /// Creates a keyring-backed store that migrates `identity.pfx.aes` +
    /// `identity.key` from `legacy_dir` on first use if the keyring is empty.
    pub fn with_legacy_migration(backend: S, legacy_dir: impl AsRef<Path>) -> Self {
        Self {
            backend,
            legacy_dir: Some(legacy_dir.as_ref().to_path_buf()),
            cached: Mutex::new(None),
        }
    }

    fn load_from_backend(&self) -> Result<Option<IdentityMaterial>, StoreError> {
        let Some(secret) = self.backend.get_secret()? else {
            return Ok(None);
        };
        let material = decode_envelope(secret.as_bytes())?;
        Ok(Some(material))
    }

    fn try_migrate_legacy(&self) -> Result<Option<IdentityMaterial>, StoreError> {
        let Some(dir) = self.legacy_dir.as_deref() else {
            return Ok(None);
        };
        let Some(material) =
            load_legacy_pfx_aes_identity(&dir.join("identity.pfx.aes"), &dir.join("identity.key"))?
        else {
            return Ok(None);
        };
        self.save_to_backend(&material)?;
        Ok(Some(material))
    }

    fn save_to_backend(&self, material: &IdentityMaterial) -> Result<(), StoreError> {
        let encoded = encode_envelope(material)?;
        let secret = String::from_utf8(encoded)
            .map_err(|error| StoreError::new(format!("non-UTF-8 identity envelope: {error}")))?;
        self.backend.set_secret(&secret)
    }
}

impl<S: SecretStore> IdentityKeyStorage for KeyringIdentityKeyStorage<S> {
    fn get_or_create_identity(&self) -> Result<IdentityMaterial, StoreError> {
        let mut cached = self.cached.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(material) = cached.as_ref() {
            return Ok(material.clone());
        }

        let material = if let Some(existing) = self.load_from_backend()? {
            existing
        } else if let Some(migrated) = self.try_migrate_legacy()? {
            migrated
        } else {
            let fresh = generate_identity()?;
            self.save_to_backend(&fresh)?;
            fresh
        };

        *cached = Some(material.clone());
        Ok(material)
    }

    fn reset_identity(&self) -> Result<(), StoreError> {
        let mut cached = self.cached.lock().unwrap_or_else(PoisonError::into_inner);
        *cached = None;
        self.backend.delete_secret()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[derive(Default)]
    struct InMemorySecretStore {
        secret: Mutex<Option<String>>,
    }

    impl SecretStore for InMemorySecretStore {
        fn get_secret(&self) -> Result<Option<String>, StoreError> {
            Ok(self.secret.lock().unwrap().clone())
        }

        fn set_secret(&self, secret: &str) -> Result<(), StoreError> {
            *self.secret.lock().unwrap() = Some(secret.to_owned());
            Ok(())
        }

        fn delete_secret(&self) -> Result<(), StoreError> {
            *self.secret.lock().unwrap() = None;
            Ok(())
        }
    }

    #[test]
    fn generates_persists_and_resets_identity_in_secret_store() {
        let backend = InMemorySecretStore::default();
        let store = KeyringIdentityKeyStorage::new(backend);

        let first = store.get_or_create_identity().unwrap();
        assert_eq!(store.get_or_create_identity().unwrap(), first);

        store.reset_identity().unwrap();
        let second = store.get_or_create_identity().unwrap();
        assert_ne!(second.certificate_der, first.certificate_der);
    }

    #[test]
    fn corrupt_keyring_payload_fails_closed() {
        let backend = InMemorySecretStore {
            secret: Mutex::new(Some("{corrupt".to_owned())),
        };
        let store = KeyringIdentityKeyStorage::new(backend);
        assert!(store.get_or_create_identity().is_err());
    }
}
