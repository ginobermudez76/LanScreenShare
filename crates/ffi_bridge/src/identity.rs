//! Local mTLS identity exposed to Flutter (ADR-001). Only the public fingerprint leaves Rust.

#[cfg(target_os = "macos")]
use device_trust_app::ports::IdentityKeyStorage;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use device_trust_app::ports::IdentityMaterial;

use crate::dto::LocalIdentityDto;
use crate::facade::FacadeError;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::pairing::PairingFailure;

/// Loads the public part of the identity, creating it on first use.
///
/// # Errors
///
/// Returns [`FacadeError::Identity`] when the secret store rejects the access
/// or this platform has none wired to the bridge yet.
#[cfg(target_os = "macos")]
pub fn local_identity() -> Result<LocalIdentityDto, FacadeError> {
    describe(storage().as_ref())
}

/// Reports that this platform has no identity store wired to the bridge yet.
///
/// # Errors
///
/// Always returns [`FacadeError::Identity`].
#[cfg(not(target_os = "macos"))]
pub fn local_identity() -> Result<LocalIdentityDto, FacadeError> {
    Err(FacadeError::Identity(
        "not available on this platform".to_owned(),
    ))
}

/// Loads the certificate and private key used by mTLS, creating them on first use.
#[cfg(target_os = "macos")]
pub(crate) fn load_material() -> Result<IdentityMaterial, PairingFailure> {
    Ok(storage().get_or_create_identity()?)
}

#[cfg(not(any(target_os = "macos", target_os = "android", target_os = "ios")))]
pub(crate) fn load_material() -> Result<IdentityMaterial, PairingFailure> {
    Err(PairingFailure::Unavailable)
}

#[cfg(target_os = "macos")]
fn storage() -> std::sync::MutexGuard<'static, Box<dyn IdentityKeyStorage>> {
    use std::sync::{LazyLock, Mutex, PoisonError};

    static STORAGE: LazyLock<Mutex<Box<dyn IdentityKeyStorage>>> =
        LazyLock::new(|| Mutex::new(device_trust_identity::default_identity_storage()));

    STORAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(target_os = "macos")]
fn describe(storage: &dyn IdentityKeyStorage) -> Result<LocalIdentityDto, FacadeError> {
    let material = storage
        .get_or_create_identity()
        .map_err(|err| FacadeError::Identity(err.to_string()))?;
    Ok(LocalIdentityDto {
        fingerprint: network_transport::tls::compute_fingerprint(&material.certificate_der),
    })
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #![allow(clippy::unwrap_used)]

    use device_trust_app::ports::{IdentityKeyStorage, IdentityMaterial, StoreError};

    use super::describe;
    use crate::facade::FacadeError;

    struct FakeStorage(Result<IdentityMaterial, StoreError>);

    impl IdentityKeyStorage for FakeStorage {
        fn get_or_create_identity(&self) -> Result<IdentityMaterial, StoreError> {
            self.0.clone()
        }

        fn reset_identity(&self) -> Result<(), StoreError> {
            Ok(())
        }
    }

    #[test]
    fn describes_the_certificate_without_the_private_key() {
        let storage = FakeStorage(Ok(IdentityMaterial {
            certificate_der: b"abc".to_vec(),
            private_key_pkcs8_der: b"secret".to_vec(),
        }));

        assert_eq!(
            describe(&storage).unwrap().fingerprint,
            "SHA256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
        );
    }

    #[test]
    fn reports_keychain_failures() {
        let storage = FakeStorage(Err(StoreError::new("locked")));

        assert!(matches!(
            describe(&storage),
            Err(FacadeError::Identity(message)) if message.contains("locked")
        ));
    }
}
