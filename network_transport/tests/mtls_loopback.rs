//! Loopback mTLS handshake over the real rustls stack.
//!
//! Certificates are generated at runtime with `rcgen` (ECDSA P-256, which the
//! validation core accepts) and exchanged over a real TCP socket.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use network_transport::async_json_frame::{read_json_frame, write_json_frame};
use network_transport::mtls::{TlsIdentity, accept_tls, client_config, connect_tls, server_config};
use network_transport::tls::{PeerTrustPolicy, compute_fingerprint};
use rcgen::{CertificateParams, ExtendedKeyUsagePurpose, KeyPair};
use rustls::pki_types::ServerName;

const MAX: usize = 16 * 1024;

struct StaticTrustPolicy {
    trusted_fingerprint: String,
}

impl StaticTrustPolicy {
    fn trusting(certificate_der: &[u8]) -> Arc<dyn PeerTrustPolicy> {
        Arc::new(Self {
            trusted_fingerprint: compute_fingerprint(certificate_der),
        })
    }
}

impl PeerTrustPolicy for StaticTrustPolicy {
    fn is_device_revoked(&self, _fingerprint: &str) -> bool {
        false
    }

    fn is_device_paired(&self, fingerprint: &str) -> bool {
        fingerprint == self.trusted_fingerprint
    }

    fn confirm_provisional_pairing(&self, _fingerprint: &str, _certificate_der: &[u8]) -> bool {
        false
    }
}

fn generate_identity(eku: ExtendedKeyUsagePurpose, name: &str) -> (Vec<u8>, Vec<u8>) {
    let key_pair = KeyPair::generate().unwrap();
    let mut params = CertificateParams::new(vec![name.to_owned()]).unwrap();
    params.extended_key_usages = vec![eku];
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, name);
    let certificate = params.self_signed(&key_pair).unwrap();
    (certificate.der().to_vec(), key_pair.serialize_der())
}

fn server_name(address: std::net::SocketAddr) -> ServerName<'static> {
    ServerName::IpAddress(address.ip().into())
}

#[tokio::test]
async fn mtls_loopback_exchanges_frames() {
    let (host_cert, host_key) = generate_identity(ExtendedKeyUsagePurpose::ServerAuth, "host");
    let (viewer_cert, viewer_key) =
        generate_identity(ExtendedKeyUsagePurpose::ClientAuth, "viewer");

    let server_config = Arc::new(
        server_config(
            TlsIdentity::from_der(host_cert.clone(), host_key),
            StaticTrustPolicy::trusting(&viewer_cert),
        )
        .unwrap(),
    );
    let client_config = Arc::new(
        client_config(
            TlsIdentity::from_der(viewer_cert, viewer_key),
            StaticTrustPolicy::trusting(&host_cert),
        )
        .unwrap(),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (mut stream, _) = accept_tls(&listener, server_config).await.unwrap();
        let payload = read_json_frame(&mut stream, MAX).await.unwrap();
        write_json_frame(&mut stream, &payload, MAX).await.unwrap();
    });

    let mut stream = connect_tls(address, server_name(address), client_config)
        .await
        .unwrap();
    write_json_frame(&mut stream, b"hello over mtls", MAX)
        .await
        .unwrap();
    assert_eq!(
        read_json_frame(&mut stream, MAX).await.unwrap(),
        b"hello over mtls"
    );
    server.await.unwrap();
}

#[tokio::test]
async fn untrusted_server_certificate_is_rejected_by_the_client() {
    let (host_cert, host_key) = generate_identity(ExtendedKeyUsagePurpose::ServerAuth, "host");
    let (viewer_cert, viewer_key) =
        generate_identity(ExtendedKeyUsagePurpose::ClientAuth, "viewer");
    let (other_cert, _other_key) = generate_identity(ExtendedKeyUsagePurpose::ServerAuth, "other");

    let server_config = Arc::new(
        server_config(
            TlsIdentity::from_der(host_cert, host_key),
            StaticTrustPolicy::trusting(&viewer_cert),
        )
        .unwrap(),
    );
    let client_config = Arc::new(
        client_config(
            TlsIdentity::from_der(viewer_cert, viewer_key),
            // The client trusts a certificate the server does not present.
            StaticTrustPolicy::trusting(&other_cert),
        )
        .unwrap(),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server =
        tokio::spawn(async move { accept_tls(&listener, server_config).await.map(|_| ()) });

    let client_result = connect_tls(address, server_name(address), client_config).await;
    assert!(
        client_result.is_err(),
        "client must reject an unpinned server"
    );
    // The server sees the aborted handshake too.
    assert!(server.await.unwrap().is_err());
}

#[tokio::test]
async fn untrusted_client_certificate_is_rejected_by_the_server() {
    let (host_cert, host_key) = generate_identity(ExtendedKeyUsagePurpose::ServerAuth, "host");
    let (viewer_cert, viewer_key) =
        generate_identity(ExtendedKeyUsagePurpose::ClientAuth, "viewer");
    let (other_cert, _other_key) = generate_identity(ExtendedKeyUsagePurpose::ClientAuth, "other");

    let server_config = Arc::new(
        server_config(
            TlsIdentity::from_der(host_cert.clone(), host_key),
            // The server trusts a different client certificate.
            StaticTrustPolicy::trusting(&other_cert),
        )
        .unwrap(),
    );
    let client_config = Arc::new(
        client_config(
            TlsIdentity::from_der(viewer_cert, viewer_key),
            StaticTrustPolicy::trusting(&host_cert),
        )
        .unwrap(),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server =
        tokio::spawn(async move { accept_tls(&listener, server_config).await.map(|_| ()) });

    if let Ok(mut stream) = connect_tls(address, server_name(address), client_config).await {
        // TLS 1.3 may let the client finish before the server rejects it.
        let _ = write_json_frame(&mut stream, b"probe", MAX).await;
        assert!(read_json_frame(&mut stream, MAX).await.is_err());
    }
    assert!(
        server.await.unwrap().is_err(),
        "server must reject the client"
    );
}
