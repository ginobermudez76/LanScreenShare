//! rustls mTLS configuration and tokio TCP helpers.
//!
//! Wraps the ADR-001 validation core ([`crate::tls`]) in rustls verifiers that
//! pin peers by certificate fingerprint. Trust decisions still come from a
//! [`PeerTrustPolicy`]; this module only wires them into the TLS handshake.
//!
//! Notes:
//! - Both TLS 1.2 and 1.3 are supported, like the .NET `SslStream` settings.
//! - Peers are identified by their certificate fingerprint, not by a PKI
//!   chain, so the verifiers do not use root stores.
//! - The `ring` crypto provider is used explicitly; it builds on every target
//!   without external toolchains.

use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{DigitallySignedStruct, DistinguishedName, SignatureScheme};

use crate::tls::{self, CLIENT_AUTH_OID, PeerTrustPolicy, SERVER_AUTH_OID};

/// Certificate chain and private key of this machine (DER).
pub struct TlsIdentity {
    /// Leaf certificate first, then any intermediates.
    pub certificate_chain: Vec<CertificateDer<'static>>,
    /// PKCS#8 private key.
    pub private_key: PrivateKeyDer<'static>,
}

impl TlsIdentity {
    /// Builds an identity from one DER certificate and a PKCS#8 DER key.
    #[must_use]
    pub fn from_der(certificate_der: Vec<u8>, private_key_der: Vec<u8>) -> Self {
        Self {
            certificate_chain: vec![CertificateDer::from(certificate_der)],
            private_key: PrivateKeyDer::Pkcs8(private_key_der.into()),
        }
    }
}

/// Why a TLS configuration could not be built.
#[derive(Debug)]
pub enum TlsConfigError {
    /// rustls rejected the configuration.
    Rustls(rustls::Error),
}

impl From<rustls::Error> for TlsConfigError {
    fn from(error: rustls::Error) -> Self {
        Self::Rustls(error)
    }
}

impl std::fmt::Display for TlsConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rustls(error) => write!(f, "TLS configuration error: {error}"),
        }
    }
}

impl std::error::Error for TlsConfigError {}

#[allow(deprecated)] // ring is kept for simple cross-platform builds and .NET interop;
// post-quantum algorithms are not required for pinned LAN mTLS.
fn crypto_provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// State shared by both verifiers.
#[derive(Clone)]
struct VerifierCommon {
    policy: Arc<dyn PeerTrustPolicy>,
    provider: Arc<CryptoProvider>,
}

impl VerifierCommon {
    fn new(policy: Arc<dyn PeerTrustPolicy>) -> Self {
        Self {
            policy,
            provider: crypto_provider(),
        }
    }

    fn validate(
        &self,
        certificate: &CertificateDer<'_>,
        expected_eku_oid: &str,
        now: UnixTime,
    ) -> Result<(), rustls::Error> {
        let now_ms = i64::try_from(now.as_secs())
            .unwrap_or(i64::MAX)
            .saturating_mul(1_000);
        tls::validate_peer_certificate(
            certificate.as_ref(),
            expected_eku_oid,
            self.policy.as_ref(),
            now_ms,
        )
        .map(|_| ())
        .map_err(|rejection| {
            rustls::Error::InvalidCertificate(rustls::CertificateError::Other(rustls::OtherError(
                Arc::new(rejection),
            )))
        })
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            certificate,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            certificate,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Verifies the client certificate against the trust policy, pinning by
/// fingerprint and requiring the client-auth EKU.
struct PinningClientCertVerifier {
    common: VerifierCommon,
}

impl std::fmt::Debug for PinningClientCertVerifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PinningClientCertVerifier")
            .finish_non_exhaustive()
    }
}

impl ClientCertVerifier for PinningClientCertVerifier {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        // No PKI roots: trust is by pinned fingerprint.
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        self.common.validate(end_entity, CLIENT_AUTH_OID, now)?;
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.common
            .verify_tls12_signature(message, certificate, signature)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.common
            .verify_tls13_signature(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.common.supported_schemes()
    }
}

/// Verifies the server certificate against the trust policy.
struct PinningServerCertVerifier {
    common: VerifierCommon,
}

impl std::fmt::Debug for PinningServerCertVerifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PinningServerCertVerifier")
            .finish_non_exhaustive()
    }
}

impl ServerCertVerifier for PinningServerCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.common.validate(end_entity, SERVER_AUTH_OID, now)?;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.common
            .verify_tls12_signature(message, certificate, signature)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.common
            .verify_tls13_signature(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.common.supported_schemes()
    }
}

/// Builds a server (host) TLS configuration requiring a pinned client
/// certificate.
///
/// # Errors
///
/// Returns [`TlsConfigError`] when rustls rejects the identity or
/// configuration.
pub fn server_config(
    identity: TlsIdentity,
    policy: Arc<dyn PeerTrustPolicy>,
) -> Result<rustls::ServerConfig, TlsConfigError> {
    let verifier = Arc::new(PinningClientCertVerifier {
        common: VerifierCommon::new(policy),
    });
    let config = rustls::ServerConfig::builder_with_provider(crypto_provider())
        .with_safe_default_protocol_versions()?
        .with_client_cert_verifier(verifier)
        .with_single_cert(identity.certificate_chain, identity.private_key)?;
    Ok(config)
}

/// Builds a client (viewer) TLS configuration presenting our certificate and
/// pinning the server one.
///
/// # Errors
///
/// Returns [`TlsConfigError`] when rustls rejects the identity or
/// configuration.
pub fn client_config(
    identity: TlsIdentity,
    policy: Arc<dyn PeerTrustPolicy>,
) -> Result<rustls::ClientConfig, TlsConfigError> {
    let verifier = Arc::new(PinningServerCertVerifier {
        common: VerifierCommon::new(policy),
    });
    let config = rustls::ClientConfig::builder_with_provider(crypto_provider())
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_auth_cert(identity.certificate_chain, identity.private_key)?;
    Ok(config)
}

/// Accepts one TLS connection on the listener, returning the stream and the
/// peer address.
///
/// # Errors
///
/// Returns an I/O error when the TCP or TLS handshake fails.
pub async fn accept_tls(
    listener: &tokio::net::TcpListener,
    config: Arc<rustls::ServerConfig>,
) -> std::io::Result<(
    tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
    std::net::SocketAddr,
)> {
    let (stream, address) = listener.accept().await?;
    let acceptor = tokio_rustls::TlsAcceptor::from(config);
    Ok((acceptor.accept(stream).await?, address))
}

/// Connects to `address` and performs the TLS handshake.
///
/// # Errors
///
/// Returns an I/O error when the TCP connection or TLS handshake fails.
pub async fn connect_tls(
    address: std::net::SocketAddr,
    server_name: ServerName<'static>,
    config: Arc<rustls::ClientConfig>,
) -> std::io::Result<tokio_rustls::client::TlsStream<tokio::net::TcpStream>> {
    let stream = tokio::net::TcpStream::connect(address).await?;
    let connector = tokio_rustls::TlsConnector::from(config);
    connector.connect(server_name, stream).await
}
