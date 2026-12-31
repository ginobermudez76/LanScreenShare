//! Hash commitment that protects the SAS exchange (ADR-001 section 5.1).
//!
//! The host commits to its nonce before seeing the viewer's one and reveals it
//! afterwards. Without the commitment, whoever speaks last could try nonces
//! until the six digits match on both ends of a man-in-the-middle attack.
//!
//! ```text
//! SHA-256( "LanScreenShare-Commit-v1" || u32 version
//!          || SHA-256(host_cert_der) || SHA-256(viewer_cert_der) || host_nonce )
//! ```

use sha2::{Digest, Sha256};

use crate::sas::{CURRENT_PROTOCOL_VERSION, NONCE_LENGTH};

/// Domain separation tag for the nonce commitment.
pub const COMMITMENT_TAG: &[u8] = b"LanScreenShare-Commit-v1";
/// Commitment length in bytes.
pub const COMMITMENT_LENGTH: usize = 32;

/// Random value contributed by each side to the SAS.
pub type PairingNonce = [u8; NONCE_LENGTH];
/// Digest binding the host to its nonce.
pub type PairingCommitment = [u8; COMMITMENT_LENGTH];

/// Certificates of both ends, as authenticated by the TLS session.
#[derive(Clone, Copy, Debug)]
pub struct PairingCertificates<'a> {
    /// DER-encoded host certificate.
    pub host_der: &'a [u8],
    /// DER-encoded viewer certificate.
    pub viewer_der: &'a [u8],
}

/// Computes the commitment to `host_nonce` for this pair of certificates.
#[must_use]
pub fn compute_commitment(
    certificates: &PairingCertificates<'_>,
    host_nonce: &PairingNonce,
) -> PairingCommitment {
    Sha256::new()
        .chain_update(COMMITMENT_TAG)
        .chain_update(CURRENT_PROTOCOL_VERSION.to_be_bytes())
        .chain_update(Sha256::digest(certificates.host_der))
        .chain_update(Sha256::digest(certificates.viewer_der))
        .chain_update(host_nonce)
        .finalize()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CERTIFICATES: PairingCertificates<'static> = PairingCertificates {
        host_der: b"host-cert-der",
        viewer_der: b"viewer-cert-der",
    };

    #[test]
    fn matches_the_vector_shared_with_dotnet() {
        let commitment = compute_commitment(&CERTIFICATES, &[0x11; NONCE_LENGTH]);
        assert_eq!(
            shared_kernel::hex::encode_lower(&commitment),
            "c01ac6ecc0150f99332db00437a26883bd30c78082df85871dafb25e8ae96a59"
        );
    }

    #[test]
    fn depends_on_the_nonce_and_on_each_certificate() {
        let nonce = [0x11; NONCE_LENGTH];
        let reference = compute_commitment(&CERTIFICATES, &nonce);
        let swapped = PairingCertificates {
            host_der: CERTIFICATES.viewer_der,
            viewer_der: CERTIFICATES.host_der,
        };

        assert_ne!(
            reference,
            compute_commitment(&CERTIFICATES, &[0x12; NONCE_LENGTH])
        );
        assert_ne!(reference, compute_commitment(&swapped, &nonce));
    }
}
