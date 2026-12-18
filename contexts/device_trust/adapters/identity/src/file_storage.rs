//! DER-file identity storage.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use device_trust_app::ports::{IdentityKeyStorage, IdentityMaterial, StoreError};
use rcgen::{
    CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, KeyPair, KeyUsagePurpose,
};
use shared_kernel::platform;

/// Stores the identity certificate and private key as DER files.
#[derive(Debug)]
pub struct FileIdentityKeyStorage {
    certificate_path: PathBuf,
    key_path: PathBuf,
    cached: Mutex<Option<IdentityMaterial>>,
}

impl FileIdentityKeyStorage {
    /// Creates a store rooted at `directory`.
    pub fn new(directory: impl AsRef<Path>) -> Self {
        let directory = directory.as_ref();
        Self {
            certificate_path: directory.join("identity.crt.der"),
            key_path: directory.join("identity.key.der"),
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
        if !self.certificate_path.exists() || !self.key_path.exists() {
            return Ok(None);
        }
        let certificate_der =
            std::fs::read(&self.certificate_path).map_err(|error| io_error(&error))?;
        let private_key_pkcs8_der =
            std::fs::read(&self.key_path).map_err(|error| io_error(&error))?;
        Ok(Some(IdentityMaterial {
            certificate_der,
            private_key_pkcs8_der,
        }))
    }

    fn generate_identity() -> Result<IdentityMaterial, StoreError> {
        let key_pair = KeyPair::generate()
            .map_err(|error| StoreError::new(format!("cannot generate identity key: {error}")))?;

        let common_name = format!("LanScreenShare-{}", machine_name());
        let mut params = CertificateParams::new(vec![common_name.clone()])
            .map_err(|error| StoreError::new(format!("invalid certificate params: {error}")))?;
        let mut distinguished_name = DistinguishedName::new();
        distinguished_name.push(DnType::CommonName, common_name);
        params.distinguished_name = distinguished_name;
        params.key_usages = vec![
            KeyUsagePurpose::DigitalSignature,
            KeyUsagePurpose::KeyEncipherment,
        ];
        params.extended_key_usages = vec![
            ExtendedKeyUsagePurpose::ServerAuth,
            ExtendedKeyUsagePurpose::ClientAuth,
        ];
        let now = time::OffsetDateTime::now_utc();
        params.not_before = now - time::Duration::minutes(5);
        params.not_after = now + time::Duration::days(2 * 365);

        let certificate = params.self_signed(&key_pair).map_err(|error| {
            StoreError::new(format!("cannot create identity certificate: {error}"))
        })?;

        Ok(IdentityMaterial {
            certificate_der: certificate.der().to_vec(),
            private_key_pkcs8_der: key_pair.serialize_der(),
        })
    }

    fn save(&self, material: &IdentityMaterial) -> Result<(), StoreError> {
        if let Some(directory) = self.certificate_path.parent() {
            std::fs::create_dir_all(directory).map_err(|error| io_error(&error))?;
            restrict_directory(directory)?;
        }
        write_private_file(&self.key_path, &material.private_key_pkcs8_der)?;
        write_private_file(&self.certificate_path, &material.certificate_der)?;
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
        } else {
            let material = Self::generate_identity()?;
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

fn machine_name() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "unknown".to_owned())
        .replace(' ', "-")
}

fn write_private_file(path: &Path, contents: &[u8]) -> Result<(), StoreError> {
    // Create with restrictive permissions from the start on Unix.
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;

        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .map_err(|error| io_error(&error))?;
        file.write_all(contents).map_err(|error| io_error(&error))?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, contents).map_err(|error| io_error(&error))?;
    }
    Ok(())
}

#[cfg(unix)]
fn restrict_directory(directory: &Path) -> Result<(), StoreError> {
    use std::os::unix::fs::PermissionsExt;

    std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700))
        .map_err(|error| io_error(&error))
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)] // same signature as the Unix implementation
fn restrict_directory(_directory: &Path) -> Result<(), StoreError> {
    Ok(())
}

fn io_error(error: &std::io::Error) -> StoreError {
    StoreError::new(format!("I/O error: {error}"))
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
        // DER SEQUENCE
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

        // The new identity is persisted, not only cached.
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
}
