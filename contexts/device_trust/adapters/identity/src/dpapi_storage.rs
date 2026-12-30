//! Windows DPAPI (`CurrentUser`) mTLS identity storage adapter.
//!
//! Port of `LanScreenShare.Core.Security.WindowsDpapiIdentityKeyStorage`.
//! Protects the mTLS identity envelope using `CryptProtectData` /
//! `CryptUnprotectData` with `CRYPTPROTECT_UI_FORBIDDEN` and seamlessly
//! migrates legacy `.NET` `identity.pfx.enc` (DPAPI-wrapped PKCS#12) or
//! `identity.pfx.aes` + `identity.key` files when present.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use device_trust_app::ports::{IdentityKeyStorage, IdentityMaterial, StoreError};
use shared_kernel::platform;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};

use crate::certificate::{
    decode_envelope, encode_envelope, generate_identity, io_error, write_atomic_private_file,
};
use crate::legacy_pfx::{import_pkcs12_identity, load_legacy_pfx_aes_identity};

/// DPAPI-backed mTLS identity storage for Windows (`CurrentUser` scope).
#[derive(Debug)]
pub struct WindowsDpapiIdentityKeyStorage {
    storage_path: PathBuf,
    legacy_pfx_enc_path: Option<PathBuf>,
    legacy_pfx_aes_path: Option<PathBuf>,
    legacy_key_path: Option<PathBuf>,
    cached: Mutex<Option<IdentityMaterial>>,
}

impl WindowsDpapiIdentityKeyStorage {
    /// Creates a DPAPI store rooted at `directory` (`identity.dpapi.enc`),
    /// automatically detecting legacy `.NET` `identity.pfx.enc` or
    /// `identity.pfx.aes` + `identity.key` in the same directory.
    pub fn new(directory: impl AsRef<Path>) -> Self {
        let dir = directory.as_ref();
        Self {
            storage_path: dir.join("identity.dpapi.enc"),
            legacy_pfx_enc_path: Some(dir.join("identity.pfx.enc")),
            legacy_pfx_aes_path: Some(dir.join("identity.pfx.aes")),
            legacy_key_path: Some(dir.join("identity.key")),
            cached: Mutex::new(None),
        }
    }

    /// Creates a DPAPI store targeting a specific encrypted file path without
    /// legacy sidecar migration.
    pub fn with_file_path(storage_path: impl AsRef<Path>) -> Self {
        Self {
            storage_path: storage_path.as_ref().to_path_buf(),
            legacy_pfx_enc_path: None,
            legacy_pfx_aes_path: None,
            legacy_key_path: None,
            cached: Mutex::new(None),
        }
    }

    /// Creates a DPAPI store in `%LOCALAPPDATA%\LanScreenShare`.
    #[must_use]
    pub fn with_default_path() -> Self {
        let directory = platform::data_directory()
            .unwrap_or_default()
            .join("LanScreenShare");
        Self::new(directory)
    }

    /// Path of the DPAPI-encrypted identity file.
    #[must_use]
    pub fn storage_path(&self) -> &Path {
        &self.storage_path
    }

    fn load_primary(&self) -> Result<Option<IdentityMaterial>, StoreError> {
        if !self.storage_path.exists() {
            return Ok(None);
        }
        let protected = std::fs::read(&self.storage_path).map_err(|error| io_error(&error))?;
        let plaintext = dpapi_unprotect(&protected)?;
        let material = decode_envelope(&plaintext)?;
        Ok(Some(material))
    }

    fn try_migrate_legacy(&self) -> Result<Option<IdentityMaterial>, StoreError> {
        if let Some(legacy_enc) = self.legacy_pfx_enc_path.as_deref()
            && legacy_enc.exists()
        {
            let protected = std::fs::read(legacy_enc).map_err(|error| io_error(&error))?;
            let pfx_bytes = dpapi_unprotect(&protected)?;
            let material = import_pkcs12_identity(&pfx_bytes, "")?;
            self.save_material(&material)?;
            return Ok(Some(material));
        }

        if let (Some(pfx_aes), Some(key_path)) = (
            self.legacy_pfx_aes_path.as_deref(),
            self.legacy_key_path.as_deref(),
        ) && let Some(material) = load_legacy_pfx_aes_identity(pfx_aes, key_path)?
        {
            self.save_material(&material)?;
            return Ok(Some(material));
        }

        Ok(None)
    }

    fn save_material(&self, material: &IdentityMaterial) -> Result<(), StoreError> {
        let plaintext = encode_envelope(material)?;
        let protected = dpapi_protect(&plaintext)?;
        write_atomic_private_file(&self.storage_path, &protected)
    }
}

impl IdentityKeyStorage for WindowsDpapiIdentityKeyStorage {
    fn get_or_create_identity(&self) -> Result<IdentityMaterial, StoreError> {
        let mut cached = self.cached.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(material) = cached.as_ref() {
            return Ok(material.clone());
        }

        let material = if let Some(existing) = self.load_primary()? {
            existing
        } else if let Some(migrated) = self.try_migrate_legacy()? {
            migrated
        } else {
            let fresh = generate_identity()?;
            self.save_material(&fresh)?;
            fresh
        };

        *cached = Some(material.clone());
        Ok(material)
    }

    fn reset_identity(&self) -> Result<(), StoreError> {
        let mut cached = self.cached.lock().unwrap_or_else(PoisonError::into_inner);
        *cached = None;
        if self.storage_path.exists() {
            std::fs::remove_file(&self.storage_path).map_err(|error| io_error(&error))?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum DpapiDirection {
    Protect,
    Unprotect,
}

/// Encrypts `plaintext` with Windows DPAPI (`CurrentUser`, no UI).
///
/// # Errors
///
/// Returns [`StoreError`] if the input exceeds `u32::MAX` or `CryptProtectData` fails.
pub fn dpapi_protect(plaintext: &[u8]) -> Result<Vec<u8>, StoreError> {
    run_dpapi(plaintext, DpapiDirection::Protect)
}

/// Decrypts `ciphertext` with Windows DPAPI (`CurrentUser`, no UI).
///
/// # Errors
///
/// Returns [`StoreError`] if the input exceeds `u32::MAX` or `CryptUnprotectData` fails.
pub fn dpapi_unprotect(ciphertext: &[u8]) -> Result<Vec<u8>, StoreError> {
    run_dpapi(ciphertext, DpapiDirection::Unprotect)
}

fn run_dpapi(input: &[u8], direction: DpapiDirection) -> Result<Vec<u8>, StoreError> {
    let input_len = u32::try_from(input.len())
        .map_err(|_| StoreError::new("DPAPI payload exceeds 4 GiB limit"))?;
    let input_blob = CRYPT_INTEGER_BLOB {
        cbData: input_len,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut output_blob = CRYPT_INTEGER_BLOB::default();

    // SAFETY: `input_blob` points to valid read-only memory for the duration of
    // the call and `output_blob` is allocated by DPAPI and freed in `copy_and_free_blob`.
    #[allow(unsafe_code)]
    let result = unsafe {
        match direction {
            DpapiDirection::Protect => CryptProtectData(
                &raw const input_blob,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut output_blob,
            ),
            DpapiDirection::Unprotect => CryptUnprotectData(
                &raw const input_blob,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut output_blob,
            ),
        }
    };

    result.map_err(|error| {
        let context = match direction {
            DpapiDirection::Protect => "DPAPI CryptProtectData failed",
            DpapiDirection::Unprotect => {
                "DPAPI CryptUnprotectData failed (corrupt file or changed user credentials)"
            }
        };
        StoreError::new(format!("{context}: {error}"))
    })?;
    Ok(copy_and_free_blob(output_blob))
}

fn copy_and_free_blob(blob: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    if blob.pbData.is_null() || blob.cbData == 0 {
        return Vec::new();
    }
    // SAFETY: `blob.pbData` was allocated by `CryptProtectData`/`CryptUnprotectData`
    // with `blob.cbData` valid bytes and must be released with `LocalFree`.
    #[allow(unsafe_code)]
    unsafe {
        let slice = std::slice::from_raw_parts(blob.pbData, blob.cbData as usize);
        let copied = slice.to_vec();
        let _ = LocalFree(HLOCAL(blob.pbData.cast()));
        copied
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::atomic::{AtomicU64, Ordering};

    use ring::digest::{SHA256, digest};

    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "lss-dpapi-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::SeqCst)
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn creates_reloads_and_resets_dpapi_identity() {
        let temp = TempDir::new();
        let store = WindowsDpapiIdentityKeyStorage::new(&temp.0);

        let first = store.get_or_create_identity().unwrap();
        assert!(store.storage_path().exists());

        let reopened = WindowsDpapiIdentityKeyStorage::new(&temp.0);
        assert_eq!(reopened.get_or_create_identity().unwrap(), first);

        reopened.reset_identity().unwrap();
        assert!(!store.storage_path().exists());

        let second = reopened.get_or_create_identity().unwrap();
        assert_ne!(second.certificate_der, first.certificate_der);
    }

    #[test]
    fn corrupted_dpapi_blob_fails_closed_without_regenerating() {
        let temp = TempDir::new();
        let store = WindowsDpapiIdentityKeyStorage::new(&temp.0);
        std::fs::write(store.storage_path(), b"not-a-valid-dpapi-blob").unwrap();

        assert!(store.get_or_create_identity().is_err());
        assert_eq!(
            std::fs::read(store.storage_path()).unwrap(),
            b"not-a-valid-dpapi-blob"
        );
    }

    #[test]
    fn migrates_legacy_dotnet_dpapi_pfx_preserving_fingerprint() {
        let temp = TempDir::new();
        let original = generate_identity().unwrap();
        let expected_fp = digest(&SHA256, &original.certificate_der);

        let pfx = crate::legacy_pfx::tests::build_test_pkcs12(&original);
        let protected_pfx = dpapi_protect(&pfx).unwrap();
        std::fs::write(temp.0.join("identity.pfx.enc"), protected_pfx).unwrap();

        let store = WindowsDpapiIdentityKeyStorage::new(&temp.0);
        let migrated = store.get_or_create_identity().unwrap();
        assert_eq!(
            digest(&SHA256, &migrated.certificate_der).as_ref(),
            expected_fp.as_ref()
        );
        assert!(store.storage_path().exists());
    }
}
