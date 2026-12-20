//! Loopback mTLS handshake over the real rustls stack.
//!
//! Certificates are generated at runtime with `rcgen` (ECDSA P-256, which the
//! validation core accepts) and exchanged over a real TCP socket.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use network_transport::async_json_frame::{read_json_frame, write_json_frame};
use network_transport::mtls::{
    TlsIdentity, accept_tls, accept_tls_with_timeout, client_config, connect_tls,
    connect_tls_with_timeout, server_config,
};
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

struct RevocableTrustPolicy {
    trusted_fingerprint: String,
    revoked: Arc<std::sync::atomic::AtomicBool>,
}

impl PeerTrustPolicy for RevocableTrustPolicy {
    fn is_device_revoked(&self, fingerprint: &str) -> bool {
        fingerprint == self.trusted_fingerprint
            && self.revoked.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn is_device_paired(&self, fingerprint: &str) -> bool {
        fingerprint == self.trusted_fingerprint
    }

    fn confirm_provisional_pairing(&self, _fingerprint: &str, _certificate_der: &[u8]) -> bool {
        false
    }
}

#[tokio::test]
async fn revoked_peer_cannot_reconnect_via_session_resumption() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let (host_cert, host_key) = generate_identity(ExtendedKeyUsagePurpose::ServerAuth, "host");
    let (viewer_cert, viewer_key) =
        generate_identity(ExtendedKeyUsagePurpose::ClientAuth, "viewer");

    let revoked = Arc::new(AtomicBool::new(false));
    let server_policy: Arc<dyn PeerTrustPolicy> = Arc::new(RevocableTrustPolicy {
        trusted_fingerprint: compute_fingerprint(&viewer_cert),
        revoked: Arc::clone(&revoked),
    });

    let server_cfg = Arc::new(
        server_config(
            TlsIdentity::from_der(host_cert.clone(), host_key),
            server_policy,
        )
        .unwrap(),
    );
    let client_cfg = Arc::new(
        client_config(
            TlsIdentity::from_der(viewer_cert, viewer_key),
            StaticTrustPolicy::trusting(&host_cert),
        )
        .unwrap(),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();

    // First connection succeeds.
    let cfg_clone = Arc::clone(&server_cfg);
    let first_server = tokio::spawn(async move {
        let (mut stream, _) = accept_tls(&listener, cfg_clone).await.unwrap();
        let frame = read_json_frame(&mut stream, MAX).await.unwrap();
        write_json_frame(&mut stream, &frame, MAX).await.unwrap();
        listener
    });

    let mut first_client = connect_tls(address, server_name(address), Arc::clone(&client_cfg))
        .await
        .unwrap();
    write_json_frame(&mut first_client, b"ok", MAX)
        .await
        .unwrap();
    assert_eq!(
        read_json_frame(&mut first_client, MAX).await.unwrap(),
        b"ok"
    );
    drop(first_client);
    let listener = first_server.await.unwrap();

    // Revoke the viewer and attempt a second connection reusing the same ClientConfig/ServerConfig.
    revoked.store(true, Ordering::SeqCst);
    let second_server =
        tokio::spawn(async move { accept_tls(&listener, server_cfg).await.map(|_| ()) });

    if let Ok(mut second_client) = connect_tls(address, server_name(address), client_cfg).await {
        let _ = write_json_frame(&mut second_client, b"probe", MAX).await;
        assert!(read_json_frame(&mut second_client, MAX).await.is_err());
    }
    assert!(
        second_server.await.unwrap().is_err(),
        "revoked client must not bypass verification via TLS session resumption"
    );
}

#[tokio::test]
async fn stalled_tls_handshakes_time_out() {
    use std::time::Duration;

    let (host_cert, host_key) = generate_identity(ExtendedKeyUsagePurpose::ServerAuth, "host");
    let (viewer_cert, viewer_key) =
        generate_identity(ExtendedKeyUsagePurpose::ClientAuth, "viewer");

    let server_cfg = Arc::new(
        server_config(
            TlsIdentity::from_der(host_cert.clone(), host_key),
            StaticTrustPolicy::trusting(&viewer_cert),
        )
        .unwrap(),
    );
    let client_cfg = Arc::new(
        client_config(
            TlsIdentity::from_der(viewer_cert, viewer_key),
            StaticTrustPolicy::trusting(&host_cert),
        )
        .unwrap(),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();

    // Peer opens raw TCP and never sends ClientHello.
    let _stalled_peer = tokio::net::TcpStream::connect(address).await.unwrap();
    let accept_err = accept_tls_with_timeout(&listener, server_cfg, Duration::from_millis(50))
        .await
        .unwrap_err();
    assert_eq!(accept_err.kind(), std::io::ErrorKind::TimedOut);

    // Server accepts raw TCP and never sends ServerHello.
    let silent_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let silent_addr = silent_listener.local_addr().unwrap();
    let _hold_socket = tokio::spawn(async move {
        let (_socket, _) = silent_listener.accept().await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
    });
    let connect_err = connect_tls_with_timeout(
        silent_addr,
        server_name(silent_addr),
        client_cfg,
        Duration::from_millis(50),
    )
    .await
    .unwrap_err();
    assert_eq!(connect_err.kind(), std::io::ErrorKind::TimedOut);
}
