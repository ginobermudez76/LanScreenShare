//! Viewer-side rustls mTLS client configuration.

use std::sync::Arc;

use rustls::client::Resumption;

use crate::mtls::{PinningServerCertVerifier, TlsConfigError, TlsIdentity, new_verifier_common};
use crate::tls::PeerTrustPolicy;

/// Builds a client (viewer) TLS configuration presenting our certificate and
/// pinning the server one, with session resumption disabled.
///
/// # Errors
///
/// Returns [`TlsConfigError`] when rustls rejects the identity or
/// configuration.
pub fn client_config(
    identity: TlsIdentity,
    policy: Arc<dyn PeerTrustPolicy>,
) -> Result<rustls::ClientConfig, TlsConfigError> {
    let (provider, common) = new_verifier_common(policy);
    let mut config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinningServerCertVerifier { common }))
        .with_client_auth_cert(identity.certificate_chain, identity.private_key)?;
    config.resumption = Resumption::disabled();
    Ok(config)
}
