//! TLS peer certificate validation (ADR-001 section 7).
//!
//! Only the policy-free structural checks live here: certificate period, key
//! strength, required EKU and the canonical fingerprint. Whether a device is
//! paired, revoked or allowed to pair provisionally is delegated to a
//! [`PeerTrustPolicy`], implemented by the device trust context.
//!
//! This module is the pure core that the rustls adapters (server/client
//! verifiers) will call; it does no I/O and needs no TLS session.

use sha2::{Digest, Sha256};
use x509_parser::prelude::{FromDer, X509Certificate};

/// EKU OID for TLS server authentication.
pub const SERVER_AUTH_OID: &str = "1.3.6.1.5.5.7.3.1";
/// EKU OID for TLS client authentication.
pub const CLIENT_AUTH_OID: &str = "1.3.6.1.5.5.7.3.2";

const RSA_OID: &str = "1.2.840.113549.1.1.1";
const EC_OID: &str = "1.2.840.10045.2.1";
const MIN_RSA_BITS: usize = 2048;
const MIN_EC_BITS: usize = 256;

/// Trust decisions owned by the device trust context.
pub trait PeerTrustPolicy: Send + Sync {
    /// Whether the device with this fingerprint is revoked.
    fn is_device_revoked(&self, fingerprint: &str) -> bool;
    /// Whether the device with this fingerprint is paired.
    fn is_device_paired(&self, fingerprint: &str) -> bool;
    /// Whether a provisional pairing challenge was confirmed out of band.
    fn confirm_provisional_pairing(&self, fingerprint: &str, certificate_der: &[u8]) -> bool;
}

/// Validated peer certificate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerCertificate {
    /// Canonical `SHA256:<HEX>` fingerprint.
    pub fingerprint: String,
    /// Subject distinguished name, for diagnostics.
    pub subject: String,
}

/// Why a peer certificate was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CertificateValidation {
    /// The bytes are not a parseable X.509 certificate.
    MalformedCertificate,
    /// Outside the `notBefore..notAfter` window.
    OutsideValidityPeriod {
        /// Start of the window, Unix epoch milliseconds.
        not_before_ms: i64,
        /// End of the window, Unix epoch milliseconds.
        not_after_ms: i64,
        /// Time of the check, Unix epoch milliseconds.
        now_ms: i64,
    },
    /// Public key algorithm not supported.
    UnsupportedKeyAlgorithm {
        /// Algorithm OID.
        oid: String,
    },
    /// Key too weak.
    WeakKey {
        /// Algorithm name.
        algorithm: &'static str,
        /// Detected key size in bits.
        bits: usize,
    },
    /// The certificate lacks the EKU required for this side of the TLS session.
    MissingRequiredEku {
        /// Expected EKU OID.
        expected: String,
    },
    /// The device was revoked in the trust store.
    DeviceRevoked {
        /// Peer fingerprint.
        fingerprint: String,
    },
    /// The device is not paired and no provisional pairing confirmed it.
    DeviceNotPaired {
        /// Peer fingerprint.
        fingerprint: String,
    },
}

impl std::fmt::Display for CertificateValidation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MalformedCertificate => f.write_str("malformed X.509 certificate"),
            Self::OutsideValidityPeriod { now_ms, .. } => {
                write!(f, "certificate outside its validity period at {now_ms} ms")
            }
            Self::UnsupportedKeyAlgorithm { oid } => {
                write!(f, "unsupported public key algorithm: {oid}")
            }
            Self::WeakKey { algorithm, bits } => {
                write!(f, "weak {algorithm} key: {bits} bits")
            }
            Self::MissingRequiredEku { expected } => {
                write!(f, "certificate lacks the required EKU ({expected})")
            }
            Self::DeviceRevoked { fingerprint } => {
                write!(f, "device revoked ({fingerprint})")
            }
            Self::DeviceNotPaired { fingerprint } => {
                write!(f, "device not paired or revoked ({fingerprint})")
            }
        }
    }
}

impl std::error::Error for CertificateValidation {}

/// Canonical `SHA256:<UPPERCASE HEX>` fingerprint of the DER certificate,
/// identical to the .NET `X509Certificate2` hash format.
#[must_use]
pub fn compute_fingerprint(certificate_der: &[u8]) -> String {
    let hash = Sha256::digest(certificate_der);
    format!(
        "SHA256:{}",
        shared_kernel::hex::encode_lower(&hash).to_uppercase()
    )
}

/// Validates a peer certificate with the ADR-001 rules:
///
/// 1. validity period,
/// 2. key algorithm and strength (RSA >= 2048, ECDSA >= 256),
/// 3. required EKU,
/// 4. device authorization through [`PeerTrustPolicy`].
///
/// # Errors
///
/// Returns the first [`CertificateValidation`] rule that fails.
pub fn validate_peer_certificate(
    certificate_der: &[u8],
    expected_eku_oid: &str,
    policy: &dyn PeerTrustPolicy,
    now_ms: i64,
) -> Result<PeerCertificate, CertificateValidation> {
    let fingerprint = compute_fingerprint(certificate_der);
    let (_, certificate) = X509Certificate::from_der(certificate_der)
        .map_err(|_| CertificateValidation::MalformedCertificate)?;

    validate_period(&certificate, now_ms)?;
    validate_key_strength(&certificate)?;
    if !has_required_eku(&certificate, expected_eku_oid) {
        return Err(CertificateValidation::MissingRequiredEku {
            expected: expected_eku_oid.to_owned(),
        });
    }

    if policy.is_device_revoked(&fingerprint) {
        return Err(CertificateValidation::DeviceRevoked { fingerprint });
    }
    if policy.is_device_paired(&fingerprint)
        || policy.confirm_provisional_pairing(&fingerprint, certificate_der)
    {
        return Ok(PeerCertificate {
            fingerprint,
            subject: certificate.subject().to_string(),
        });
    }

    Err(CertificateValidation::DeviceNotPaired { fingerprint })
}

fn validate_period(
    certificate: &X509Certificate<'_>,
    now_ms: i64,
) -> Result<(), CertificateValidation> {
    let validity = certificate.validity();
    let not_before_ms = validity.not_before.timestamp().saturating_mul(1_000);
    let not_after_ms = validity.not_after.timestamp().saturating_mul(1_000);
    if now_ms < not_before_ms || now_ms > not_after_ms {
        return Err(CertificateValidation::OutsideValidityPeriod {
            not_before_ms,
            not_after_ms,
            now_ms,
        });
    }
    Ok(())
}

fn validate_key_strength(certificate: &X509Certificate<'_>) -> Result<(), CertificateValidation> {
    let spki = certificate.public_key();
    let oid = spki.algorithm.oid().to_string();
    let key_bytes: &[u8] = spki.subject_public_key.data.as_ref();

    match oid.as_str() {
        RSA_OID => {
            let bits = rsa_modulus_bits(key_bytes).unwrap_or(0);
            if bits < MIN_RSA_BITS {
                return Err(CertificateValidation::WeakKey {
                    algorithm: "RSA",
                    bits,
                });
            }
        }
        EC_OID => {
            let bits = ec_key_bits(key_bytes);
            if bits < MIN_EC_BITS {
                return Err(CertificateValidation::WeakKey {
                    algorithm: "ECDSA",
                    bits,
                });
            }
        }
        _ => return Err(CertificateValidation::UnsupportedKeyAlgorithm { oid }),
    }

    Ok(())
}

fn has_required_eku(certificate: &X509Certificate<'_>, expected_oid: &str) -> bool {
    let Ok(Some(eku)) = certificate.extended_key_usage() else {
        return false;
    };
    match expected_oid {
        SERVER_AUTH_OID => eku.value.server_auth,
        CLIENT_AUTH_OID => eku.value.client_auth,
        other => eku.value.other.iter().any(|oid| oid.to_string() == other),
    }
}

/// Bit length of the RSA modulus from a PKCS#1 `RSAPublicKey` DER blob.
fn rsa_modulus_bits(der: &[u8]) -> Option<usize> {
    // SEQUENCE { INTEGER modulus, INTEGER exponent }
    let mut index = 0;
    if *der.first()? != 0x30 {
        return None;
    }
    index += 1;
    let (_, sequence_length_bytes) = der_length(&der[index..])?;
    index += sequence_length_bytes;
    if *der.get(index)? != 0x02 {
        return None;
    }
    index += 1;
    let (modulus_length, length_bytes) = der_length(&der[index..])?;
    index += length_bytes;
    let modulus = der.get(index..index.checked_add(modulus_length)?)?;

    let first_significant = modulus.iter().position(|byte| *byte != 0)?;
    let significant = &modulus[first_significant..];
    let leading_bits = 8 - usize::try_from(significant[0].leading_zeros()).ok()?;
    Some((significant.len() - 1) * 8 + leading_bits)
}

/// Bit length of an EC public key point.
fn ec_key_bits(point: &[u8]) -> usize {
    match point.first() {
        // Uncompressed: 0x04 || X || Y.
        Some(0x04) => (point.len().saturating_sub(1) / 2) * 8,
        // Compressed: 0x02/0x03 || X.
        Some(0x02 | 0x03) => point.len().saturating_sub(1) * 8,
        _ => 0,
    }
}

/// Reads a DER length. Returns `(length, bytes used)`.
fn der_length(bytes: &[u8]) -> Option<(usize, usize)> {
    let first = *bytes.first()?;
    if first < 0x80 {
        return Some((usize::from(first), 1));
    }
    let count = usize::from(first & 0x7F);
    let mut length = 0_usize;
    for byte in bytes.get(1..=count)? {
        length = (length << 8) | usize::from(*byte);
    }
    Some((length, 1 + count))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::collections::HashSet;

    use super::*;

    // Generated with OpenSSL (see docs in the test names). Valid for 100 years.
    const VALID_RSA: &[u8] = include_bytes!("../tests/fixtures/client_valid_rsa2048.der");
    const WEAK_RSA: &[u8] = include_bytes!("../tests/fixtures/client_weak_rsa1024.der");
    const ECDSA_P256: &[u8] = include_bytes!("../tests/fixtures/client_ecdsa_p256.der");
    const WRONG_EKU: &[u8] = include_bytes!("../tests/fixtures/server_wrong_eku.der");

    /// Around 2027, inside the fixtures' validity window.
    const NOW: i64 = 1_800_000_000_000;

    #[derive(Default)]
    struct FakePolicy {
        paired: HashSet<String>,
        revoked: HashSet<String>,
        provisional_ok: bool,
    }

    impl FakePolicy {
        fn paired_for(certificate_der: &[u8]) -> Self {
            Self {
                paired: HashSet::from([compute_fingerprint(certificate_der)]),
                ..Self::default()
            }
        }
    }

    impl PeerTrustPolicy for FakePolicy {
        fn is_device_revoked(&self, fingerprint: &str) -> bool {
            self.revoked.contains(fingerprint)
        }

        fn is_device_paired(&self, fingerprint: &str) -> bool {
            self.paired.contains(fingerprint)
        }

        fn confirm_provisional_pairing(&self, _fingerprint: &str, _certificate_der: &[u8]) -> bool {
            self.provisional_ok
        }
    }

    #[test]
    fn fingerprint_matches_dotnet_format() {
        let fingerprint = compute_fingerprint(VALID_RSA);
        assert!(fingerprint.starts_with("SHA256:"));
        assert_eq!(fingerprint.len(), "SHA256:".len() + 64);
        assert!(
            fingerprint["SHA256:".len()..]
                .chars()
                .all(|character| character.is_ascii_hexdigit() && !character.is_ascii_lowercase())
        );
        assert_eq!(fingerprint, compute_fingerprint(VALID_RSA));
    }

    #[test]
    fn paired_rsa_certificate_is_accepted() {
        let policy = FakePolicy::paired_for(VALID_RSA);
        let peer = validate_peer_certificate(VALID_RSA, CLIENT_AUTH_OID, &policy, NOW).unwrap();
        assert!(peer.subject.contains("test-client-valid"));
    }

    #[test]
    fn provisional_pairing_can_authorize() {
        let policy = FakePolicy {
            provisional_ok: true,
            ..FakePolicy::default()
        };
        assert!(validate_peer_certificate(VALID_RSA, CLIENT_AUTH_OID, &policy, NOW).is_ok());
    }

    #[test]
    fn unpaired_certificate_is_rejected() {
        let policy = FakePolicy::default();
        let error =
            validate_peer_certificate(VALID_RSA, CLIENT_AUTH_OID, &policy, NOW).unwrap_err();
        assert!(matches!(
            error,
            CertificateValidation::DeviceNotPaired { .. }
        ));
    }

    #[test]
    fn revoked_certificate_is_rejected() {
        let fingerprint = compute_fingerprint(VALID_RSA);
        let policy = FakePolicy {
            revoked: HashSet::from([fingerprint.clone()]),
            ..FakePolicy::default()
        };
        assert_eq!(
            validate_peer_certificate(VALID_RSA, CLIENT_AUTH_OID, &policy, NOW).unwrap_err(),
            CertificateValidation::DeviceRevoked { fingerprint }
        );
    }

    #[test]
    fn weak_rsa_key_is_rejected() {
        let policy = FakePolicy::paired_for(WEAK_RSA);
        assert_eq!(
            validate_peer_certificate(WEAK_RSA, CLIENT_AUTH_OID, &policy, NOW).unwrap_err(),
            CertificateValidation::WeakKey {
                algorithm: "RSA",
                bits: 1024
            }
        );
    }

    #[test]
    fn ecdsa_p256_is_accepted() {
        let policy = FakePolicy::paired_for(ECDSA_P256);
        assert!(validate_peer_certificate(ECDSA_P256, CLIENT_AUTH_OID, &policy, NOW).is_ok());
    }

    #[test]
    fn wrong_eku_is_rejected() {
        let policy = FakePolicy::paired_for(WRONG_EKU);
        assert_eq!(
            validate_peer_certificate(WRONG_EKU, CLIENT_AUTH_OID, &policy, NOW).unwrap_err(),
            CertificateValidation::MissingRequiredEku {
                expected: CLIENT_AUTH_OID.to_owned()
            }
        );
        // The same certificate is valid when server auth is expected.
        assert!(validate_peer_certificate(WRONG_EKU, SERVER_AUTH_OID, &policy, NOW).is_ok());
    }

    #[test]
    fn expired_and_not_yet_valid_certificates_are_rejected() {
        let policy = FakePolicy::paired_for(VALID_RSA);
        let far_future = 20_000_000_000_000;
        assert!(matches!(
            validate_peer_certificate(VALID_RSA, CLIENT_AUTH_OID, &policy, far_future).unwrap_err(),
            CertificateValidation::OutsideValidityPeriod { .. }
        ));
        assert!(matches!(
            validate_peer_certificate(VALID_RSA, CLIENT_AUTH_OID, &policy, 0).unwrap_err(),
            CertificateValidation::OutsideValidityPeriod { .. }
        ));
    }

    #[test]
    fn malformed_der_is_rejected() {
        let policy = FakePolicy::default();
        assert_eq!(
            validate_peer_certificate(&[0x30, 0x00], CLIENT_AUTH_OID, &policy, NOW).unwrap_err(),
            CertificateValidation::MalformedCertificate
        );
    }

    #[test]
    fn der_length_parsing() {
        assert_eq!(der_length(&[0x05]), Some((5, 1)));
        assert_eq!(der_length(&[0x81, 0x80]), Some((128, 2)));
        assert_eq!(der_length(&[0x82, 0x01, 0x00]), Some((256, 3)));
        assert_eq!(der_length(&[]), None);
    }
}
