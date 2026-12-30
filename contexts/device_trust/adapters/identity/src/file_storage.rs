//! DER-file identity storage with optional legacy `.pfx.aes` migration.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use device_trust_app::ports::{IdentityKeyStorage, IdentityMaterial, StoreError};
use shared_kernel::platform;

use crate::certificate::{
    generate_identity, io_error, restrict_directory, staged_path, validate_identity_material,
    write_private_file,
};
use crate::legacy_pfx::load_legacy_pfx_aes_identity;

/// Stores the identity certificate and private key as DER files.
#[derive(Debug)]
pub struct FileIdentityKeyStorage {
    certificate_path: PathBuf,
    key_path: PathBuf,
    legacy_pfx_aes_path: PathBuf,
    legacy_key_path: PathBuf,
    cached: Mutex<Option<IdentityMaterial>>,
}

impl FileIdentityKeyStorage {
    /// Creates a store rooted at `directory`.
    pub fn new(directory: impl AsRef<Path>) -> Self {
        let directory = directory.as_ref();
        Self {
            certificate_path: directory.join("identity.crt.der"),
            key_path: directory.join("identity.key.der"),
            legacy_pfx_aes_path: directory.join("identity.pfx.aes"),
            legacy_key_path: directory.join("identity.key"),
            cached: Mutex::new(None),
        }
    }

    /// Creates a store in the platform application data directory.
    #[must_use]
    pub fn with_default_path() -> Self {
        let directory = platform::data_directory()
            .unwrap_or_default()
            .join("LanScreenShare");
        Self::new(directory)
    }

    /// Path of the certificate file.
    #[must_use]
    pub fn certificate_path(&self) -> &Path {
        &self.certificate_path
    }

    /// Path of the private key file.
    #[must_use]
    pub fn key_path(&self) -> &Path {
        &self.key_path
    }

    fn load(&self) -> Result<Option<IdentityMaterial>, StoreError> {
        let cert_exists = self.certificate_path.exists();
        let key_exists = self.key_path.exists();
        if !cert_exists && !key_exists {
            return Ok(None);
        }
        if !cert_exists || !key_exists {
            return Err(StoreError::new(
                "incomplete identity on disk: missing certificate or private key file",
            ));
        }
        let certificate_der =
            std::fs::read(&self.certificate_path).map_err(|error| io_error(&error))?;
        let private_key_pkcs8_der =
            std::fs::read(&self.key_path).map_err(|error| io_error(&error))?;
        let material = IdentityMaterial {
            certificate_der,
            private_key_pkcs8_der,
        };
        validate_identity_material(&material)?;
        Ok(Some(material))
    }

    fn try_migrate_legacy(&self) -> Result<Option<IdentityMaterial>, StoreError> {
        let Some(material) =
            load_legacy_pfx_aes_identity(&self.legacy_pfx_aes_path, &self.legacy_key_path)?
        else {
            return Ok(None);
        };
        self.save(&material)?;
        Ok(Some(material))
    }

    fn save(&self, material: &IdentityMaterial) -> Result<(), StoreError> {
        validate_identity_material(material)?;
        if let Some(directory) = self.certificate_path.parent() {
            std::fs::create_dir_all(directory).map_err(|error| io_error(&error))?;
            restrict_directory(directory)?;
        }

        let staged_key = staged_path(&self.key_path);
        let staged_cert = staged_path(&self.certificate_path);

        let stage_result = write_private_file(&staged_key, &material.private_key_pkcs8_der)
            .and_then(|()| write_private_file(&staged_cert, &material.certificate_der));
        if let Err(error) = stage_result {
            let _ = std::fs::remove_file(&staged_key);
            let _ = std::fs::remove_file(&staged_cert);
            return Err(error);
        }

        if let Err(error) = std::fs::rename(&staged_key, &self.key_path) {
            let _ = std::fs::remove_file(&staged_key);
            let _ = std::fs::remove_file(&staged_cert);
            return Err(io_error(&error));
        }
        if let Err(error) = std::fs::rename(&staged_cert, &self.certificate_path) {
            let _ = std::fs::remove_file(&staged_cert);
            let _ = std::fs::remove_file(&self.key_path);
            return Err(io_error(&error));
        }
        Ok(())
    }
}

impl IdentityKeyStorage for FileIdentityKeyStorage {
    fn get_or_create_identity(&self) -> Result<IdentityMaterial, StoreError> {
        let mut cached = self.cached.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(material) = cached.as_ref() {
            return Ok(material.clone());
        }

        let material = if let Some(material) = self.load()? {
            material
        } else if let Some(migrated) = self.try_migrate_legacy()? {
            migrated
        } else {
            let material = generate_identity()?;
            self.save(&material)?;
            material
        };

        *cached = Some(material.clone());
        Ok(material)
    }

    fn reset_identity(&self) -> Result<(), StoreError> {
        let mut cached = self.cached.lock().unwrap_or_else(PoisonError::into_inner);
        *cached = None;
        for path in [&self.certificate_path, &self.key_path] {
            if path.exists() {
                std::fs::remove_file(path).map_err(|error| io_error(&error))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    struct TempDirectory(PathBuf);

    impl TempDirectory {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "lss-identity-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::SeqCst)
            ));
            let _ = std::fs::remove_dir_all(&path);
            Self(path)
        }
    }

    impl Drop for TempDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn creates_and_reloads_the_same_identity() {
        let temp = TempDirectory::new();
        let store = FileIdentityKeyStorage::new(&temp.0);

        let material = store.get_or_create_identity().unwrap();
        assert_ne!(material.certificate_der, Vec::<u8>::new());
        assert_ne!(material.private_key_pkcs8_der, Vec::<u8>::new());
        assert_eq!(material.certificate_der[0], 0x30);

        let reopened = FileIdentityKeyStorage::new(&temp.0);
        assert_eq!(reopened.get_or_create_identity().unwrap(), material);
    }

    #[cfg(unix)]
    #[test]
    fn files_are_user_only() {
        use std::os::unix::fs::PermissionsExt;

        let temp = TempDirectory::new();
        let store = FileIdentityKeyStorage::new(&temp.0);
        store.get_or_create_identity().unwrap();

        let directory_mode = std::fs::metadata(&temp.0).unwrap().permissions().mode() & 0o777;
        assert_eq!(directory_mode, 0o700);
        for path in [store.certificate_path(), store.key_path()] {
            let mode = std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{} must be user-only", path.display());
        }
    }

    #[test]
    fn reset_regenerates_a_different_identity() {
        let temp = TempDirectory::new();
        let store = FileIdentityKeyStorage::new(&temp.0);

        let first = store.get_or_create_identity().unwrap();
        store.reset_identity().unwrap();
        assert!(!store.certificate_path().exists());
        assert!(!store.key_path().exists());

        let second = store.get_or_create_identity().unwrap();
        assert_ne!(first.certificate_der, second.certificate_der);

        let reopened = FileIdentityKeyStorage::new(&temp.0);
        assert_eq!(reopened.get_or_create_identity().unwrap(), second);
    }

    #[test]
    fn cached_identity_is_returned_without_rereading() {
        let temp = TempDirectory::new();
        let store = FileIdentityKeyStorage::new(&temp.0);
        let material = store.get_or_create_identity().unwrap();

        std::fs::remove_file(store.certificate_path()).unwrap();
        assert_eq!(store.get_or_create_identity().unwrap(), material);
    }

    #[test]
    fn truncated_or_partial_identity_on_disk_is_rejected_without_caching() {
        let temp = TempDirectory::new();
        let store = FileIdentityKeyStorage::new(&temp.0);
        let valid = store.get_or_create_identity().unwrap();

        std::fs::write(store.certificate_path(), &valid.certificate_der[..12]).unwrap();

        let reopened = FileIdentityKeyStorage::new(&temp.0);
        assert!(reopened.get_or_create_identity().is_err());
        assert!(reopened.get_or_create_identity().is_err());
    }
}
