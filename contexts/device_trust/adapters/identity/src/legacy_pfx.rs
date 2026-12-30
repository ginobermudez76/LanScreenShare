//! Legacy `.NET` `.pfx.aes` and PKCS#12 (`.pfx`) identity migration reader.
//!
//! Imports mTLS identities created by:
//! - `CrossPlatformIdentityKeyStorage.cs` (`identity.pfx.aes` + `identity.key`,
//!   AES-256-GCM layout: `Nonce (12 bytes) || Tag (16 bytes) || Ciphertext`);
//! - `WindowsDpapiIdentityKeyStorage.cs` (`identity.pfx.enc`, DPAPI-wrapped PKCS#12).
//!
//! Importing preserves the exact leaf certificate DER and PKCS#8 private key DER
//! so paired peers keep trusting the existing `SHA256:HEX` fingerprint after
//! upgrading from `.NET` to Rust.

use std::path::Path;

use device_trust_app::ports::{IdentityMaterial, StoreError};
use p12_keystore::KeyStore;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};

use crate::certificate::{io_error, validate_identity_material};

const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const AES_256_KEY_LEN: usize = 32;

/// Decrypts a `.NET` `CrossPlatformIdentityKeyStorage` `.pfx.aes` blob using `master_key`.
///
/// Expected layout: `Nonce (12 bytes) || Tag (16 bytes) || Ciphertext`.
///
/// # Errors
///
/// Returns [`StoreError`] when the key length is not 32 bytes, the payload is
/// shorter than 28 bytes, or AES-256-GCM authentication fails.
pub fn decrypt_legacy_pfx_aes(encrypted: &[u8], master_key: &[u8]) -> Result<Vec<u8>, StoreError> {
    if master_key.len() != AES_256_KEY_LEN {
        return Err(StoreError::new(format!(
            "legacy identity master key must be {AES_256_KEY_LEN} bytes, got {}",
            master_key.len()
        )));
    }
    if encrypted.len() < NONCE_LEN + TAG_LEN {
        return Err(StoreError::new(
            "legacy .pfx.aes file is truncated or corrupt",
        ));
    }

    let nonce_bytes: [u8; NONCE_LEN] = encrypted[..NONCE_LEN]
        .try_into()
        .map_err(|_| StoreError::new("invalid AES-GCM nonce length"))?;
    let tag = &encrypted[NONCE_LEN..NONCE_LEN + TAG_LEN];
    let ciphertext = &encrypted[NONCE_LEN + TAG_LEN..];

    let unbound = UnboundKey::new(&AES_256_GCM, master_key)
        .map_err(|_| StoreError::new("invalid AES-256-GCM key"))?;
    let key = LessSafeKey::new(unbound);

    let mut in_out = Vec::with_capacity(ciphertext.len() + tag.len());
    in_out.extend_from_slice(ciphertext);
    in_out.extend_from_slice(tag);

    let plaintext = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::empty(),
            &mut in_out,
        )
        .map_err(|_| {
            StoreError::new("AES-256-GCM decryption failed for legacy .pfx.aes identity")
        })?;

    Ok(plaintext.to_vec())
}

/// Extracts [`IdentityMaterial`] from a raw PKCS#12 (`.pfx`) archive.
///
/// `.NET`'s `IdentityCertificateFactory` exports PKCS#12 with an empty password.
///
/// # Errors
///
/// Returns [`StoreError`] when the archive cannot be parsed, contains no
/// private key / leaf certificate pair, or fails key-certificate validation.
pub fn import_pkcs12_identity(
    pfx_bytes: &[u8],
    password: &str,
) -> Result<IdentityMaterial, StoreError> {
    let keystore = KeyStore::from_pkcs12(pfx_bytes, password).map_err(|error| {
        StoreError::new(format!("cannot parse legacy PKCS#12 identity: {error}"))
    })?;

    let (_, key_chain) = keystore
        .private_key_chain()
        .ok_or_else(|| StoreError::new("legacy PKCS#12 archive contains no private key chain"))?;

    let leaf_cert = key_chain
        .chain()
        .first()
        .ok_or_else(|| StoreError::new("legacy PKCS#12 key chain contains no leaf certificate"))?;

    let material = IdentityMaterial {
        certificate_der: leaf_cert.as_der().to_vec(),
        private_key_pkcs8_der: key_chain.key().to_vec(),
    };
    validate_identity_material(&material)?;
    Ok(material)
}

/// Loads and migrates a `.NET` `identity.pfx.aes` + `identity.key` pair from disk.
///
/// Returns `Ok(None)` when neither legacy file exists. Returns an error
/// (fail-closed per ADR-001) when only one file exists or decryption/parsing fails.
///
/// # Errors
///
/// Returns [`StoreError`] on missing companion file, I/O error, decryption
/// failure, or invalid PKCS#12 content.
pub fn load_legacy_pfx_aes_identity(
    pfx_aes_path: &Path,
    key_path: &Path,
) -> Result<Option<IdentityMaterial>, StoreError> {
    let pfx_exists = pfx_aes_path.exists();
    let key_exists = key_path.exists();
    if !pfx_exists && !key_exists {
        return Ok(None);
    }
    if !pfx_exists || !key_exists {
        return Err(StoreError::new(
            "incomplete legacy identity on disk: missing identity.pfx.aes or identity.key",
        ));
    }

    let encrypted = std::fs::read(pfx_aes_path).map_err(|error| io_error(&error))?;
    let master_key = std::fs::read(key_path).map_err(|error| io_error(&error))?;
    let pfx_bytes = decrypt_legacy_pfx_aes(&encrypted, &master_key)?;
    let material = import_pkcs12_identity(&pfx_bytes, "")?;
    Ok(Some(material))
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used)]

    use p12_keystore::{Certificate, PrivateKeyChain};
    use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
    use ring::digest::{SHA256, digest};

    use super::*;
    use crate::certificate::generate_identity;

    fn encrypt_dotnet_aes_gcm_layout(plaintext: &[u8], key_bytes: &[u8; 32]) -> Vec<u8> {
        let nonce_bytes = [0x11_u8; NONCE_LEN];
        let unbound = UnboundKey::new(&AES_256_GCM, key_bytes).unwrap();
        let key = LessSafeKey::new(unbound);

        let mut buffer = plaintext.to_vec();
        let tag = key
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce_bytes),
                Aad::empty(),
                &mut buffer,
            )
            .unwrap();

        let mut output = Vec::with_capacity(NONCE_LEN + TAG_LEN + buffer.len());
        output.extend_from_slice(&nonce_bytes);
        output.extend_from_slice(tag.as_ref());
        output.extend_from_slice(&buffer);
        output
    }

    pub(crate) fn build_test_pkcs12(material: &IdentityMaterial) -> Vec<u8> {
        let cert = Certificate::from_der(&material.certificate_der).unwrap();
        let chain = PrivateKeyChain::new(
            material.private_key_pkcs8_der.clone(),
            vec![0x01, 0x02, 0x03, 0x04],
            vec![cert],
        );
        let mut keystore = KeyStore::new();
        keystore.add_entry(
            "lanscreenshare",
            p12_keystore::KeyStoreEntry::PrivateKeyChain(chain),
        );
        keystore.writer("").write().unwrap()
    }

    #[test]
    fn migrates_dotnet_pfx_aes_preserving_exact_fingerprint() {
        let original = generate_identity().unwrap();
        let expected_fp = digest(&SHA256, &original.certificate_der);
        let pfx = build_test_pkcs12(&original);
        let master_key = [0x42_u8; 32];
        let encrypted = encrypt_dotnet_aes_gcm_layout(&pfx, &master_key);

        let decrypted = decrypt_legacy_pfx_aes(&encrypted, &master_key).unwrap();
        assert_eq!(decrypted, pfx);

        let imported = import_pkcs12_identity(&decrypted, "").unwrap();
        assert_eq!(imported.certificate_der, original.certificate_der);
        assert_eq!(
            digest(&SHA256, &imported.certificate_der).as_ref(),
            expected_fp.as_ref()
        );
    }

    #[test]
    fn rejects_corrupted_tag_or_short_blob_fail_closed() {
        let master_key = [0x24_u8; 32];
        assert!(decrypt_legacy_pfx_aes(&[0_u8; 27], &master_key).is_err());

        let mut encrypted = encrypt_dotnet_aes_gcm_layout(b"dummy-pfx", &master_key);
        encrypted[NONCE_LEN] ^= 0xFF;
        assert!(decrypt_legacy_pfx_aes(&encrypted, &master_key).is_err());
    }
}
