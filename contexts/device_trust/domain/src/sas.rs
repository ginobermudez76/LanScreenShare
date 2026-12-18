//! Canonical SAS (Short Authentication String) computation for pairing.
//!
//! The transcript layout is frozen by ADR-001. Both the host and the viewer
//! must derive the same six-digit code from the two certificate fingerprints
//! and the two nonces; the user compares the code out of band.
//!
//! Layout, all integers big-endian:
//!
//! ```text
//! "LanScreenShare-Pairing-v1"      domain tag
//! u32                              protocol version
//! 0x01 u32 len host_cert_der       host certificate
//! 0x02 u32 len viewer_cert_der     viewer certificate
//! host_nonce   (16 bytes)
//! viewer_nonce (16 bytes)
//! ```
//!
//! The SAS code is the first 31 bits of `SHA-256(transcript)`, modulo `1_000_000`,
//! displayed as `XXX-XXX`.

use sha2::{Digest, Sha256};

/// Domain separation tag for the pairing transcript.
pub const DOMAIN_TAG: &[u8] = b"LanScreenShare-Pairing-v1";
/// Current pairing protocol version.
pub const CURRENT_PROTOCOL_VERSION: u32 = 1;
/// Role byte identifying the host in the transcript.
pub const HOST_ROLE_BYTE: u8 = 0x01;
/// Role byte identifying the viewer in the transcript.
pub const VIEWER_ROLE_BYTE: u8 = 0x02;
/// Required nonce length in bytes.
pub const NONCE_LENGTH: usize = 16;

/// Inputs of the pairing transcript.
#[derive(Clone, Copy, Debug)]
pub struct PairingCredentials<'a> {
    /// DER-encoded host certificate.
    pub host_cert_der: &'a [u8],
    /// DER-encoded viewer certificate.
    pub viewer_cert_der: &'a [u8],
    /// Host nonce, exactly [`NONCE_LENGTH`] bytes.
    pub host_nonce: &'a [u8],
    /// Viewer nonce, exactly [`NONCE_LENGTH`] bytes.
    pub viewer_nonce: &'a [u8],
}

/// Reasons a SAS cannot be computed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SasError {
    /// The host nonce has the wrong length.
    HostNonceLength {
        /// Required length.
        expected: usize,
        /// Length provided.
        actual: usize,
    },
    /// The viewer nonce has the wrong length.
    ViewerNonceLength {
        /// Required length.
        expected: usize,
        /// Length provided.
        actual: usize,
    },
    /// The host certificate is empty.
    EmptyHostCertificate,
    /// The viewer certificate is empty.
    EmptyViewerCertificate,
}

impl std::fmt::Display for SasError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HostNonceLength { expected, actual } => {
                write!(
                    f,
                    "host nonce must be exactly {expected} bytes, got {actual}"
                )
            }
            Self::ViewerNonceLength { expected, actual } => {
                write!(
                    f,
                    "viewer nonce must be exactly {expected} bytes, got {actual}"
                )
            }
            Self::EmptyHostCertificate => f.write_str("host DER certificate cannot be empty"),
            Self::EmptyViewerCertificate => f.write_str("viewer DER certificate cannot be empty"),
        }
    }
}

impl std::error::Error for SasError {}

/// Six-digit SAS code plus its display form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sas {
    /// Numeric code, always below `1_000_000`.
    pub code: u32,
    /// Display form, `XXX-XXX`.
    pub formatted: String,
}

impl std::fmt::Display for Sas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.formatted)
    }
}

/// Builds the canonical, length-delimited pairing transcript.
///
/// # Errors
///
/// Returns [`SasError`] when a nonce has the wrong length or a certificate is
/// empty.
pub fn build_canonical_transcript(
    protocol_version: u32,
    credentials: &PairingCredentials<'_>,
) -> Result<Vec<u8>, SasError> {
    validate_credentials(credentials)?;

    let capacity = DOMAIN_TAG.len()
        + 4
        + 1
        + 4
        + credentials.host_cert_der.len()
        + 1
        + 4
        + credentials.viewer_cert_der.len()
        + NONCE_LENGTH * 2;
    let mut transcript = Vec::with_capacity(capacity);

    transcript.extend_from_slice(DOMAIN_TAG);
    transcript.extend_from_slice(&protocol_version.to_be_bytes());
    append_role_and_cert(&mut transcript, HOST_ROLE_BYTE, credentials.host_cert_der);
    append_role_and_cert(
        &mut transcript,
        VIEWER_ROLE_BYTE,
        credentials.viewer_cert_der,
    );
    transcript.extend_from_slice(credentials.host_nonce);
    transcript.extend_from_slice(credentials.viewer_nonce);

    Ok(transcript)
}

/// Computes the SAS code from the credentials.
///
/// # Errors
///
/// Returns [`SasError`] under the same conditions as
/// [`build_canonical_transcript`].
pub fn compute_sas(
    protocol_version: u32,
    credentials: &PairingCredentials<'_>,
) -> Result<Sas, SasError> {
    let transcript = build_canonical_transcript(protocol_version, credentials)?;
    let hash = Sha256::digest(&transcript);

    let first_word = u32::from_be_bytes([hash[0], hash[1], hash[2], hash[3]]);
    let code = (first_word & 0x7FFF_FFFF) % 1_000_000;

    Ok(Sas {
        code,
        formatted: format!("{:03}-{:03}", code / 1000, code % 1000),
    })
}

fn validate_credentials(credentials: &PairingCredentials<'_>) -> Result<(), SasError> {
    if credentials.host_nonce.len() != NONCE_LENGTH {
        return Err(SasError::HostNonceLength {
            expected: NONCE_LENGTH,
            actual: credentials.host_nonce.len(),
        });
    }
    if credentials.viewer_nonce.len() != NONCE_LENGTH {
        return Err(SasError::ViewerNonceLength {
            expected: NONCE_LENGTH,
            actual: credentials.viewer_nonce.len(),
        });
    }
    if credentials.host_cert_der.is_empty() {
        return Err(SasError::EmptyHostCertificate);
    }
    if credentials.viewer_cert_der.is_empty() {
        return Err(SasError::EmptyViewerCertificate);
    }
    Ok(())
}

fn append_role_and_cert(buffer: &mut Vec<u8>, role_byte: u8, cert_der: &[u8]) {
    buffer.push(role_byte);
    let length = u32::try_from(cert_der.len()).expect("certificate length fits in u32");
    buffer.extend_from_slice(&length.to_be_bytes());
    buffer.extend_from_slice(cert_der);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const HOST_CERT: &[u8] = &[0x30, 0x82, 0x01, 0x0A, 0x01, 0x02, 0x03, 0x04];
    const VIEWER_CERT: &[u8] = &[0x30, 0x82, 0x01, 0x14, 0x05, 0x06, 0x07, 0x08];

    fn credentials<'a>(host_nonce: &'a [u8], viewer_nonce: &'a [u8]) -> PairingCredentials<'a> {
        PairingCredentials {
            host_cert_der: HOST_CERT,
            viewer_cert_der: VIEWER_CERT,
            host_nonce,
            viewer_nonce,
        }
    }

    #[test]
    fn golden_vector_transcript_and_sas() {
        // Cross-checked against an independent Python implementation
        // (hashlib + struct). This vector is the interoperability contract.
        let host_nonce: Vec<u8> = (0..16).collect();
        let viewer_nonce: Vec<u8> = (16..32).collect();
        let creds = credentials(&host_nonce, &viewer_nonce);

        let transcript = build_canonical_transcript(CURRENT_PROTOCOL_VERSION, &creds).unwrap();
        assert_eq!(
            transcript,
            hex(
                "4c616e53637265656e53686172652d50616972696e672d7631000000010100000008\
                 3082010a0102030402000000083082011405060708\
                 000102030405060708090a0b0c0d0e0f\
                 101112131415161718191a1b1c1d1e1f"
            )
        );

        let sas = compute_sas(CURRENT_PROTOCOL_VERSION, &creds).unwrap();
        assert_eq!(sas.code, 920_726);
        assert_eq!(sas.formatted, "920-726");
    }

    #[test]
    fn sas_is_deterministic() {
        let host_nonce = [7_u8; NONCE_LENGTH];
        let viewer_nonce = [9_u8; NONCE_LENGTH];
        let first = compute_sas(
            CURRENT_PROTOCOL_VERSION,
            &credentials(&host_nonce, &viewer_nonce),
        )
        .unwrap();
        let second = compute_sas(
            CURRENT_PROTOCOL_VERSION,
            &credentials(&host_nonce, &viewer_nonce),
        )
        .unwrap();
        assert_eq!(first, second);
        assert!(first.code < 1_000_000);
        assert_eq!(first.formatted.len(), 7);
        assert_eq!(first.formatted.as_bytes()[3], b'-');
    }

    #[test]
    fn different_nonces_produce_different_codes() {
        let host_nonce = [1_u8; NONCE_LENGTH];
        let viewer_nonce = [2_u8; NONCE_LENGTH];
        let mut modified = viewer_nonce;
        modified[0] ^= 0xFF;

        let first = compute_sas(
            CURRENT_PROTOCOL_VERSION,
            &credentials(&host_nonce, &viewer_nonce),
        )
        .unwrap();
        let second = compute_sas(
            CURRENT_PROTOCOL_VERSION,
            &credentials(&host_nonce, &modified),
        )
        .unwrap();
        assert_ne!(first.code, second.code);
    }

    #[test]
    fn different_certificates_produce_different_codes() {
        let host_nonce = [3_u8; NONCE_LENGTH];
        let viewer_nonce = [4_u8; NONCE_LENGTH];
        let base = credentials(&host_nonce, &viewer_nonce);
        let mut modified_host_cert = HOST_CERT.to_vec();
        modified_host_cert[0] = 0x31;
        let modified = PairingCredentials {
            host_cert_der: &modified_host_cert,
            ..base
        };

        let first = compute_sas(CURRENT_PROTOCOL_VERSION, &base).unwrap();
        let second = compute_sas(CURRENT_PROTOCOL_VERSION, &modified).unwrap();
        assert_ne!(first.code, second.code);
    }

    #[test]
    fn invalid_host_nonce_length_is_rejected() {
        let short = [0_u8; 15];
        let viewer_nonce = [0_u8; NONCE_LENGTH];
        let error = compute_sas(
            CURRENT_PROTOCOL_VERSION,
            &credentials(&short, &viewer_nonce),
        )
        .unwrap_err();
        assert_eq!(
            error,
            SasError::HostNonceLength {
                expected: NONCE_LENGTH,
                actual: 15
            }
        );
    }

    #[test]
    fn empty_certificate_is_rejected() {
        let host_nonce = [0_u8; NONCE_LENGTH];
        let viewer_nonce = [0_u8; NONCE_LENGTH];
        let creds = PairingCredentials {
            host_cert_der: &[],
            ..credentials(&host_nonce, &viewer_nonce)
        };
        assert_eq!(
            compute_sas(CURRENT_PROTOCOL_VERSION, &creds).unwrap_err(),
            SasError::EmptyHostCertificate
        );
    }

    fn hex(value: &str) -> Vec<u8> {
        let cleaned: String = value.chars().filter(|c| !c.is_whitespace()).collect();
        (0..cleaned.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&cleaned[index..index + 2], 16).unwrap())
            .collect()
    }
}
