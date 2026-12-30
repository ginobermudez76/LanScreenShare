//! Shared X.509 identity generation, validation, atomic I/O, and envelope codec.

use std::path::{Path, PathBuf};

use device_trust_app::ports::{IdentityMaterial, StoreError};
use rcgen::{
    CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, KeyPair, KeyUsagePurpose,
};
use serde::{Deserialize, Serialize};
use shared_kernel::hex;

/// Compact JSON envelope used when persisting [`IdentityMaterial`] inside
/// encrypted OS stores (DPAPI, Keychain, Secret Service).
#[derive(Debug, Serialize, Deserialize)]
struct IdentityEnvelope {
    version: u8,
    certificate_der_hex: String,
    private_key_pkcs8_der_hex: String,
}

/// Encodes [`IdentityMaterial`] into a UTF-8 JSON envelope after validation.
///
/// # Errors
///
/// Returns [`StoreError`] if the material is invalid or cannot be serialized.
pub fn encode_envelope(material: &IdentityMaterial) -> Result<Vec<u8>, StoreError> {
    validate_identity_material(material)?;
    let envelope = IdentityEnvelope {
        version: 1,
        certificate_der_hex: hex::encode_lower(&material.certificate_der),
        private_key_pkcs8_der_hex: hex::encode_lower(&material.private_key_pkcs8_der),
    };
    serde_json::to_vec(&envelope)
        .map_err(|error| StoreError::new(format!("cannot encode identity envelope: {error}")))
}

/// Decodes and validates [`IdentityMaterial`] from an envelope produced by [`encode_envelope`].
///
/// # Errors
///
/// Returns [`StoreError`] if the JSON, hex encoding, or key/certificate pair is invalid.
pub fn decode_envelope(bytes: &[u8]) -> Result<IdentityMaterial, StoreError> {
    let envelope: IdentityEnvelope = serde_json::from_slice(bytes)
        .map_err(|error| StoreError::new(format!("invalid identity envelope JSON: {error}")))?;
    if envelope.version != 1 {
        return Err(StoreError::new(format!(
            "unsupported identity envelope version: {}",
            envelope.version
        )));
    }
    let certificate_der = hex::decode(&envelope.certificate_der_hex)
        .ok_or_else(|| StoreError::new("invalid certificate hex in envelope"))?;
    let private_key_pkcs8_der = hex::decode(&envelope.private_key_pkcs8_der_hex)
        .ok_or_else(|| StoreError::new("invalid private key hex in envelope"))?;
    let material = IdentityMaterial {
        certificate_der,
        private_key_pkcs8_der,
    };
    validate_identity_material(&material)?;
    Ok(material)
}

/// Generates a fresh ECDSA P-256 self-signed mTLS identity certificate.
///
/// # Errors
///
/// Returns [`StoreError`] if key generation or certificate signing fails.
pub fn generate_identity() -> Result<IdentityMaterial, StoreError> {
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

    let certificate = params
        .self_signed(&key_pair)
        .map_err(|error| StoreError::new(format!("cannot create identity certificate: {error}")))?;

    Ok(IdentityMaterial {
        certificate_der: certificate.der().to_vec(),
        private_key_pkcs8_der: key_pair.serialize_der(),
    })
}

/// Validates that `material` contains a well-formed X.509 certificate matching its private key.
///
/// # Errors
///
/// Returns [`StoreError`] if DER parsing fails or the public keys do not match.
pub fn validate_identity_material(material: &IdentityMaterial) -> Result<(), StoreError> {
    let key_pair = KeyPair::try_from(material.private_key_pkcs8_der.as_slice())
        .map_err(|error| StoreError::new(format!("invalid identity private key DER: {error}")))?;
    let (trailing, certificate) = x509_parser::parse_x509_certificate(&material.certificate_der)
        .map_err(|error| StoreError::new(format!("invalid identity certificate DER: {error}")))?;
    if !trailing.is_empty() {
        return Err(StoreError::new(
            "invalid identity certificate DER: unexpected trailing bytes",
        ));
    }
    if certificate.public_key().raw != key_pair.public_key_der() {
        return Err(StoreError::new(
            "identity certificate public key does not match private key",
        ));
    }
    Ok(())
}

/// Writes `contents` atomically to `destination` with restrictive user-only permissions on Unix.
///
/// # Errors
///
/// Returns [`StoreError`] on directory creation, write, or atomic rename failure.
pub fn write_atomic_private_file(destination: &Path, contents: &[u8]) -> Result<(), StoreError> {
    if let Some(directory) = destination.parent()
        && !directory.as_os_str().is_empty()
    {
        std::fs::create_dir_all(directory).map_err(|error| io_error(&error))?;
        restrict_directory(directory)?;
    }

    let staged = staged_path(destination);
    if let Err(error) = write_private_file(&staged, contents) {
        let _ = std::fs::remove_file(&staged);
        return Err(error);
    }
    if let Err(error) = std::fs::rename(&staged, destination) {
        let _ = std::fs::remove_file(&staged);
        return Err(io_error(&error));
    }
    Ok(())
}

/// Writes `contents` to `path` with `0600` permissions on Unix and flushes to disk.
///
/// # Errors
///
/// Returns [`StoreError`] on any I/O error.
pub fn write_private_file(path: &Path, contents: &[u8]) -> Result<(), StoreError> {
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
        file.sync_all().map_err(|error| io_error(&error))?;
    }
    #[cfg(not(unix))]
    {
        use std::io::Write;

        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
            .map_err(|error| io_error(&error))?;
        file.write_all(contents).map_err(|error| io_error(&error))?;
        file.sync_all().map_err(|error| io_error(&error))?;
    }
    Ok(())
}

/// Restricts `directory` to `0700` on Unix.
///
/// # Errors
///
/// Returns [`StoreError`] if changing permissions fails on Unix.
#[cfg(unix)]
pub fn restrict_directory(directory: &Path) -> Result<(), StoreError> {
    use std::os::unix::fs::PermissionsExt;

    std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700))
        .map_err(|error| io_error(&error))
}

/// No-op on non-Unix platforms (Windows relies on user-profile NTFS ACLs).
///
/// # Errors
///
/// Always returns `Ok(())`.
#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
pub fn restrict_directory(_directory: &Path) -> Result<(), StoreError> {
    Ok(())
}

/// Returns a process-scoped temporary path next to `destination`.
#[must_use]
pub fn staged_path(destination: &Path) -> PathBuf {
    let mut os = destination.as_os_str().to_os_string();
    os.push(format!(".{}.tmp", std::process::id()));
    PathBuf::from(os)
}

/// Wraps an I/O error into [`StoreError`].
#[must_use]
pub fn io_error(error: &std::io::Error) -> StoreError {
    StoreError::new(format!("I/O error: {error}"))
}

fn machine_name() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "unknown".to_owned())
        .replace(' ', "-")
}
