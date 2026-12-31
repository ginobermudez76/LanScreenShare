//! rustls mTLS configuration and tokio TCP helpers.
//!
//! Wraps the ADR-001 validation core ([`crate::tls`]) in rustls verifiers that
//! pin peers by certificate fingerprint. Trust decisions still come from a
//! [`PeerTrustPolicy`]; this module only wires them into the TLS handshake.
//!
//! Notes:
//! - Both TLS 1.2 and 1.3 are supported, like the .NET `SslStream` settings.
//! - TLS session resumption is disabled on both ends so every reconnection
//!   re-runs [`PeerTrustPolicy`] and enforces device revocation immediately.
//! - Both TLS handshakes enforce the 10-second deadline required by ADR-001.
//! - The `ring` crypto provider is used explicitly; it builds on every target
//!   without external toolchains.

mod client;

use std::sync::Arc;
use std::time::Duration;

pub use client::client_config;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::server::NoServerSessionStorage;
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{DigitallySignedStruct, DistinguishedName, SignatureScheme};

use crate::tls::{self, CLIENT_AUTH_OID, PeerTrustPolicy, SERVER_AUTH_OID};

/// Mandatory mTLS handshake deadline (ADR-001).
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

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

/// Fills an array from the operating system's secure random generator.
///
/// # Errors
///
/// Returns [`TlsConfigError`] when the generator is unavailable.
pub fn secure_random_bytes<const N: usize>() -> Result<[u8; N], TlsConfigError> {
    let mut bytes = [0; N];
    crypto_provider()
        .secure_random
        .fill(&mut bytes)
        .map_err(rustls::Error::from)?;
    Ok(bytes)
}

#[derive(Clone, Copy)]
enum SignatureProtocol {
    Tls12,
    Tls13,
}

/// State shared by both verifiers.
#[derive(Clone)]
pub(super) struct VerifierCommon {
    policy: Arc<dyn PeerTrustPolicy>,
    provider: Arc<CryptoProvider>,
}

impl VerifierCommon {
    fn new(policy: Arc<dyn PeerTrustPolicy>, provider: Arc<CryptoProvider>) -> Self {
        Self { policy, provider }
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

    fn verify_signature(
        &self,
        protocol: SignatureProtocol,
        certificate: &CertificateDer<'_>,
        (message, signature): (&[u8], &DigitallySignedStruct),
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algorithms = &self.provider.signature_verification_algorithms;
        match protocol {
            SignatureProtocol::Tls12 => {
                rustls::crypto::verify_tls12_signature(message, certificate, signature, algorithms)
            }
            SignatureProtocol::Tls13 => {
                rustls::crypto::verify_tls13_signature(message, certificate, signature, algorithms)
            }
        }
    }

    fn supported_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

macro_rules! impl_verifier_common {
    ($vis:vis $name:ident) => {
        $vis struct $name {
            pub(super) common: VerifierCommon,
        }

        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }
    };
}

macro_rules! delegate_signature_methods {
    () => {
        fn verify_tls12_signature(
            &self,
            message: &[u8],
            certificate: &CertificateDer<'_>,
            signature: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            self.common.verify_signature(
                SignatureProtocol::Tls12,
                certificate,
                (message, signature),
            )
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            certificate: &CertificateDer<'_>,
            signature: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            self.common.verify_signature(
                SignatureProtocol::Tls13,
                certificate,
                (message, signature),
            )
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.common.supported_schemes()
        }
    };
}

macro_rules! impl_rustls_pinning_verifiers {
    () => {
        impl_verifier_common!(PinningClientCertVerifier);
        impl_verifier_common!(pub(super) PinningServerCertVerifier);

        impl ClientCertVerifier for PinningClientCertVerifier {
            fn root_hint_subjects(&self) -> &[DistinguishedName] {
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

            delegate_signature_methods!();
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

            delegate_signature_methods!();
        }
    };
}

impl_rustls_pinning_verifiers!();

pub(super) fn new_verifier_common(
    policy: Arc<dyn PeerTrustPolicy>,
) -> (Arc<CryptoProvider>, VerifierCommon) {
    let provider = crypto_provider();
    let common = VerifierCommon::new(policy, Arc::clone(&provider));
    (provider, common)
}

/// Builds a server (host) TLS configuration requiring a pinned client
/// certificate, with session resumption disabled.
///
/// # Errors
///
/// Returns [`TlsConfigError`] when rustls rejects the identity or
/// configuration.
pub fn server_config(
    identity: TlsIdentity,
    policy: Arc<dyn PeerTrustPolicy>,
) -> Result<rustls::ServerConfig, TlsConfigError> {
    let (provider, common) = new_verifier_common(policy);
    let mut config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_client_cert_verifier(Arc::new(PinningClientCertVerifier { common }))
        .with_single_cert(identity.certificate_chain, identity.private_key)?;
    config.session_storage = Arc::new(NoServerSessionStorage {});
    config.send_tls13_tickets = 0;
    Ok(config)
}

/// Accepts one TLS connection on the listener within [`HANDSHAKE_TIMEOUT`],
/// returning the stream and the peer address.
///
/// The timeout starts after `listener.accept()` yields a TCP connection so
/// an idle listener does not time out while waiting for peers.
///
/// # Errors
///
/// Returns an I/O error when the TCP accept, TLS handshake or deadline fails.
pub async fn accept_tls(
    listener: &tokio::net::TcpListener,
    config: Arc<rustls::ServerConfig>,
) -> std::io::Result<(
    tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
    std::net::SocketAddr,
)> {
    accept_tls_with_timeout(listener, config, HANDSHAKE_TIMEOUT).await
}

/// Accepts one TLS connection with a custom post-accept TLS handshake timeout.
///
/// # Errors
///
/// Returns an I/O error (`ErrorKind::TimedOut` on deadline expiry) when the
/// TCP accept or TLS handshake fails.
pub async fn accept_tls_with_timeout(
    listener: &tokio::net::TcpListener,
    config: Arc<rustls::ServerConfig>,
    handshake_timeout: Duration,
) -> std::io::Result<(
    tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
    std::net::SocketAddr,
)> {
    let (stream, address) = listener.accept().await?;
    let acceptor = tokio_rustls::TlsAcceptor::from(config);
    let tls_stream = run_with_deadline(handshake_timeout, acceptor.accept(stream)).await?;
    Ok((tls_stream, address))
}

/// Connects to `address` and performs the TLS handshake within
/// [`HANDSHAKE_TIMEOUT`].
///
/// # Errors
///
/// Returns an I/O error when the TCP connection, TLS handshake or deadline
/// fails.
pub async fn connect_tls(
    address: std::net::SocketAddr,
    server_name: ServerName<'static>,
    config: Arc<rustls::ClientConfig>,
) -> std::io::Result<tokio_rustls::client::TlsStream<tokio::net::TcpStream>> {
    connect_tls_with_timeout(address, server_name, config, HANDSHAKE_TIMEOUT).await
}

/// Connects to `address` and performs the TLS handshake within `deadline`.
///
/// # Errors
///
/// Returns an I/O error (`ErrorKind::TimedOut` on deadline expiry) when the
/// TCP connection or TLS handshake fails.
pub async fn connect_tls_with_timeout(
    address: std::net::SocketAddr,
    server_name: ServerName<'static>,
    config: Arc<rustls::ClientConfig>,
    deadline: Duration,
) -> std::io::Result<tokio_rustls::client::TlsStream<tokio::net::TcpStream>> {
    run_with_deadline(deadline, async move {
        let stream = tokio::net::TcpStream::connect(address).await?;
        let connector = tokio_rustls::TlsConnector::from(config);
        connector.connect(server_name, stream).await
    })
    .await
}

async fn run_with_deadline<T, F>(deadline: Duration, future: F) -> std::io::Result<T>
where
    F: std::future::Future<Output = std::io::Result<T>>,
{
    tokio::time::timeout(deadline, future).await.map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::TimedOut, "mTLS handshake timed out")
    })?
}
