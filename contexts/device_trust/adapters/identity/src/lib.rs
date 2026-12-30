//! mTLS identity storage adapters for every supported platform.
//!
//! - **Windows**: [`WindowsDpapiIdentityKeyStorage`] (`CryptProtectData` /
//!   `CryptUnprotectData`, `CurrentUser` scope, migrating legacy `identity.pfx.enc`
//!   and `identity.pfx.aes`).
//! - **Linux / macOS**: [`KeyringIdentityKeyStorage`] backed by
//!   [`OsKeyringSecretStore`] (Secret Service / macOS Keychain), migrating legacy
//!   `identity.pfx.aes` + `identity.key`.
//! - **Fallback / portable**: [`FileIdentityKeyStorage`] (DER files with `0600`
//!   permissions on Unix and legacy `.pfx.aes` migration).

pub mod certificate;
#[cfg(windows)]
pub mod dpapi_storage;
pub mod file_storage;
pub mod keyring_storage;
pub mod legacy_pfx;

use device_trust_app::ports::IdentityKeyStorage;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use shared_kernel::platform;

#[cfg(windows)]
pub use dpapi_storage::WindowsDpapiIdentityKeyStorage;
pub use file_storage::FileIdentityKeyStorage;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use keyring_storage::OsKeyringSecretStore;
pub use keyring_storage::{KeyringIdentityKeyStorage, SecretStore};

/// Creates the recommended OS-native [`IdentityKeyStorage`] for the active platform.
#[must_use]
pub fn default_identity_storage() -> Box<dyn IdentityKeyStorage> {
    #[cfg(windows)]
    {
        Box::new(WindowsDpapiIdentityKeyStorage::with_default_path())
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let legacy_dir = platform::data_directory()
            .unwrap_or_default()
            .join("LanScreenShare");
        Box::new(KeyringIdentityKeyStorage::with_legacy_migration(
            OsKeyringSecretStore::with_default_names(),
            legacy_dir,
        ))
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        Box::new(FileIdentityKeyStorage::with_default_path())
    }
}
