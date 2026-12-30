//! End-to-end mTLS loopback integration tests for `TcpStreamServer` & `TcpStreamClient`.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Duration;

use device_trust_domain::handshake::{SessionHandshakeMessage, message_type};
use device_trust_domain::permissions::EffectiveSessionPermissions;
use network_transport::connection::{ChannelConnectionOptions, ReconnectPolicy};
use network_transport::mtls::{TlsIdentity, client_config, server_config};
use network_transport::tls::{PeerTrustPolicy, compute_fingerprint};
use rcgen::{CertificateParams, ExtendedKeyUsagePurpose, KeyPair};
use screen_sharing_domain::protocol::{MAGIC_H264, VideoHeader};
use screen_sharing_domain::telemetry_packet::StreamTelemetryPacket;
use screen_sharing_network::client::{StreamClientConnectionOptions, TcpStreamClient};
use screen_sharing_network::server::{
    StreamServerEvent, StreamSessionAuthenticator, TcpStreamServer,
};
use screen_sharing_network::video_channel::VideoChannelEvent;
use shared_kernel::ids::DeviceFingerprint;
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

struct StaticAuthenticator;

impl StreamSessionAuthenticator for StaticAuthenticator {
    fn authenticate(
        &self,
        _peer_fingerprint: &DeviceFingerprint,
        _projection_invitation_token: Option<&str>,
    ) -> Result<SessionHandshakeMessage, String> {
        Ok(SessionHandshakeMessage {
            message_type: message_type::SESSION_OK.to_owned(),
            session_id: "12345678-90ab-cdef-1234-567890abcdef".to_owned(),
            host_fingerprint: "SHA256:HOST".to_owned(),
            ..SessionHandshakeMessage::default()
        })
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

fn build_mtls_pair() -> (Arc<rustls::ServerConfig>, Arc<rustls::ClientConfig>) {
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
    (srv_cfg, cli_cfg)
}

async fn wait_for_connected_viewers(rx: &mut mpsc::Receiver<StreamServerEvent>, count: usize) {
    let mut connected = 0;
    while connected < count {
        if matches!(
            rx.recv().await,
            Some(StreamServerEvent::ClientConnected { .. })
        ) {
            connected += 1;
        }
    }
}

async fn wait_for_telemetry(rx: &mut mpsc::Receiver<StreamServerEvent>) -> StreamTelemetryPacket {
    tokio::time::timeout(Duration::from_secs(3), async {
        while let Some(ev) = rx.recv().await {
            if let StreamServerEvent::TelemetryReceived { packet, .. } = ev {
                return packet;
            }
        }
        panic!("telemetry never received");
    })
    .await
    .unwrap()
}

async fn assert_broadcast_received(
    server: &TcpStreamServer,
    viewers: &mut [&mut TcpStreamClient<network_transport::connection::ClientTlsStream>],
) {
    let header = VideoHeader {
        magic: MAGIC_H264,
        data_length: 4,
        width: 1920,
        height: 1080,
        timestamp: 77,
        host_fps: 60,
        host_frame_time_ms: 16,
    };
    let perms = EffectiveSessionPermissions {
        allow_remote_control: true,
        allow_source_switch: true,
        allow_file_transfer: false,
        allow_clipboard_sync: true,
    };
    assert_eq!(
        server.broadcast_frame(&header, &[1, 2, 3, 4]),
        viewers.len()
    );
    assert_eq!(server.broadcast_permissions(perms), viewers.len());

    for viewer in viewers.iter_mut() {
        assert_eq!(
            viewer.next_event().await.unwrap(),
            VideoChannelEvent::Frame {
                header,
                data: vec![1, 2, 3, 4],
            }
        );
        assert_eq!(
            viewer.next_event().await.unwrap(),
            VideoChannelEvent::Permissions(perms)
        );
    }
}

#[tokio::test]
async fn mtls_multi_viewer_broadcast_permissions_and_telemetry() {
    let (srv_cfg, cli_cfg) = build_mtls_pair();
    let (tx, mut rx) = mpsc::channel(32);
    let server = Arc::new(TcpStreamServer::new(Arc::new(StaticAuthenticator), tx));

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

    let options = StreamClientConnectionOptions {
        connection: ChannelConnectionOptions::new(addr, cli_cfg)
            .with_reconnect(ReconnectPolicy::no_retry()),
        projection_invitation_token: None,
    };
    let mut viewer_a = TcpStreamClient::connect_mtls(&options).await.unwrap();
    let mut viewer_b = TcpStreamClient::connect_mtls(&options).await.unwrap();
    assert_eq!(
        viewer_a.handshake().session_id,
        "12345678-90ab-cdef-1234-567890abcdef"
    );

    wait_for_connected_viewers(&mut rx, 2).await;
    assert_eq!(server.connected_clients(), 2);
    assert_broadcast_received(&server, &mut [&mut viewer_a, &mut viewer_b]).await;

    let telemetry = StreamTelemetryPacket {
        echo_timestamp: 1000,
        client_timestamp: 1012,
        viewer_fps: 60,
        viewer_dropped_frames: 1,
        av_drift_ms: -4,
    };
    viewer_a.send_telemetry(&telemetry).await.unwrap();
    assert_eq!(wait_for_telemetry(&mut rx).await, telemetry);

    drop(viewer_a);
    drop(viewer_b);
    let _ = shutdown_tx.send(true);
    let _ = server_task.await;
}
