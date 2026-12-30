//! End-to-end mTLS loopback integration test for `AudioChannelServer` & `TcpAudioClient`.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Duration;

use audio_domain::protocol::CapturedAudioChunk;
use audio_network::client::{AudioClientConnectionOptions, TcpAudioClient};
use audio_network::server::{AudioChannelEvent, AudioChannelServer};
use device_trust_domain::token::{AttachmentStatus, ChannelAttachmentRequest};
use device_trust_network::attachment::ChannelAttachmentAuthority;
use network_transport::connection::{ChannelConnectionOptions, ReconnectPolicy};
use network_transport::mtls::{TlsIdentity, client_config, server_config};
use network_transport::tls::{PeerTrustPolicy, compute_fingerprint};
use rcgen::{CertificateParams, ExtendedKeyUsagePurpose, KeyPair};
use shared_kernel::ids::{AttachmentTokenId, SessionId};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};

struct StaticTrustPolicy {
    trusted_fingerprint: String,
}

impl StaticTrustPolicy {
    fn trusting(cert_der: &[u8]) -> Arc<dyn PeerTrustPolicy> {
        Arc::new(Self {
            trusted_fingerprint: compute_fingerprint(cert_der),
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

struct AllowAudio;

impl ChannelAttachmentAuthority for AllowAudio {
    fn try_attach_channel(&self, _request: &ChannelAttachmentRequest) -> AttachmentStatus {
        AttachmentStatus::Success
    }
}

fn generate_identity(eku: ExtendedKeyUsagePurpose, name: &str) -> (Vec<u8>, Vec<u8>) {
    let key_pair = KeyPair::generate().unwrap();
    let mut params = CertificateParams::new(vec![name.to_owned()]).unwrap();
    params.extended_key_usages = vec![eku];
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, name);
    let cert = params.self_signed(&key_pair).unwrap();
    (cert.der().to_vec(), key_pair.serialize_der())
}

#[tokio::test]
async fn mtls_audio_client_and_server_exchange_chunks() {
    let (host_cert, host_key) = generate_identity(ExtendedKeyUsagePurpose::ServerAuth, "host");
    let (viewer_cert, viewer_key) =
        generate_identity(ExtendedKeyUsagePurpose::ClientAuth, "viewer");

    let srv_cfg = Arc::new(
        server_config(
            TlsIdentity::from_der(host_cert.clone(), host_key),
            StaticTrustPolicy::trusting(&viewer_cert),
        )
        .unwrap(),
    );
    let cli_cfg = Arc::new(
        client_config(
            TlsIdentity::from_der(viewer_cert, viewer_key),
            StaticTrustPolicy::trusting(&host_cert),
        )
        .unwrap(),
    );

    let (tx, mut rx) = mpsc::channel(16);
    let server = Arc::new(AudioChannelServer::new(Arc::new(AllowAudio), tx));

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let server_task = {
        let server = Arc::clone(&server);
        tokio::spawn(async move {
            server
                .run_mtls_listener(listener, srv_cfg, shutdown_rx)
                .await;
        })
    };

    let options = AudioClientConnectionOptions {
        connection: ChannelConnectionOptions::new(addr, cli_cfg)
            .with_attachment(
                SessionId::new("12345678-90ab-cdef-1234-567890abcdef"),
                AttachmentTokenId::new("0123456789abcdef0123456789abcdef"),
            )
            .with_reconnect(ReconnectPolicy::no_retry()),
    };
    let mut client = TcpAudioClient::connect_mtls(&options).await.unwrap();
    assert!(matches!(
        rx.recv().await.unwrap(),
        AudioChannelEvent::ClientConnected { .. }
    ));

    let outbound = CapturedAudioChunk {
        data: vec![10, 20, 30, 40],
        ..CapturedAudioChunk::default()
    };
    client.write_chunk(&outbound).await.unwrap();
    assert!(matches!(
        rx.recv().await.unwrap(),
        AudioChannelEvent::AudioReceived(c) if c.data == vec![10, 20, 30, 40]
    ));

    let broadcast = CapturedAudioChunk {
        data: vec![99, 88, 77],
        ..CapturedAudioChunk::default()
    };
    assert_eq!(server.broadcast(&broadcast), 1);
    let received = tokio::time::timeout(Duration::from_secs(3), client.read_chunk())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(received.data, vec![99, 88, 77]);

    drop(client);
    let _ = shutdown_tx.send(true);
    let _ = server_task.await;
}
