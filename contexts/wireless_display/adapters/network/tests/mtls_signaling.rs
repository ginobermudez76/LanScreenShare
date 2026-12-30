//! End-to-end mTLS loopback integration tests for wireless display signaling
//! and projection host/receiver coordinators.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use network_transport::connection::{ChannelConnectionOptions, ReconnectPolicy};
use network_transport::mtls::{TlsIdentity, client_config, server_config};
use network_transport::tls::{PeerTrustPolicy, compute_fingerprint};
use rcgen::{CertificateParams, ExtendedKeyUsagePurpose, KeyPair};
use tokio::net::TcpListener;
use tokio::sync::watch;
use wireless_display_domain::invitation::{InvitationIdSource, ProjectionInvitationStore};
use wireless_display_domain::mode::VirtualDisplayMode;
use wireless_display_domain::models::{
    DisplayCapabilitiesDto, DisplayControlMessageKind, DisplaySessionControlMessage,
};
use wireless_display_domain::signaling::error_code;
use wireless_display_network::client::{DisplayNegotiationRequest, DisplaySignalingClient};
use wireless_display_network::projection::{
    AutoApproveInvitations, VirtualDisplayProjectionHost, VirtualDisplayProjectionReceiver,
};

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

#[derive(Default)]
struct SeqIds(AtomicU64);

impl InvitationIdSource for SeqIds {
    fn next_token_id(&self) -> String {
        format!("{:064x}", self.0.fetch_add(1, Ordering::SeqCst))
    }

    fn next_session_id(&self) -> String {
        format!(
            "00000000-0000-4000-8000-{:012x}",
            self.0.fetch_add(1, Ordering::SeqCst)
        )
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
    let (rx_cert, rx_key) = generate_identity(ExtendedKeyUsagePurpose::ServerAuth, "receiver");
    let (tx_cert, tx_key) = generate_identity(ExtendedKeyUsagePurpose::ClientAuth, "host");
    let srv_cfg = Arc::new(
        server_config(
            TlsIdentity::from_der(rx_cert.clone(), rx_key),
            StaticTrustPolicy::trusting(&tx_cert),
        )
        .unwrap(),
    );
    let cli_cfg = Arc::new(
        client_config(
            TlsIdentity::from_der(tx_cert, tx_key),
            StaticTrustPolicy::trusting(&rx_cert),
        )
        .unwrap(),
    );
    (srv_cfg, cli_cfg)
}

#[tokio::test]
async fn mtls_signaling_negotiates_projection_and_enforces_one_to_one_busy_lock() {
    let (srv_cfg, cli_cfg) = build_mtls_pair();

    let full_hd = VirtualDisplayMode {
        width: 1920,
        height: 1080,
        refresh_rate_hz: 60,
    };
    let quad_hd = VirtualDisplayMode {
        width: 2560,
        height: 1440,
        refresh_rate_hz: 120,
    };
    let receiver = VirtualDisplayProjectionReceiver::new(
        DisplayCapabilitiesDto {
            supported_modes: vec![full_hd, quad_hd],
            device_name: "Tablet-B".to_owned(),
            ..DisplayCapabilitiesDto::default()
        },
        Arc::new(AutoApproveInvitations),
    );
    let signaling_server = receiver.signaling_server();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let server_task = {
        let srv = Arc::clone(&signaling_server);
        tokio::spawn(async move {
            srv.run_mtls_listener(listener, srv_cfg, shutdown_rx).await;
        })
    };

    let conn =
        ChannelConnectionOptions::new(addr, cli_cfg).with_reconnect(ReconnectPolicy::no_retry());
    let req = DisplayNegotiationRequest {
        preferred_mode: Some(quad_hd),
        host_stream_port: 5001,
        host_control_port: 5003,
    };
    let mut store = ProjectionInvitationStore::new(SeqIds::default());

    // First negotiation succeeds and marks receiver busy.
    let first = DisplaySignalingClient::negotiate_mtls(&conn, &req, &mut store)
        .await
        .unwrap();
    assert!(first.accepted);
    assert!(receiver.is_session_busy());
    assert_eq!(
        receiver.last_accepted_invitation().unwrap().selected_mode,
        quad_hd
    );

    let host = VirtualDisplayProjectionHost::new();
    assert!(host.activate_from_negotiation(first).success);
    assert_host_mode_change(&host, quad_hd, full_hd);

    let second = DisplaySignalingClient::negotiate_mtls(&conn, &req, &mut store)
        .await
        .unwrap();
    assert!(!second.accepted);
    assert_eq!(second.error_code, error_code::DISPLAY_BUSY);

    receiver.disconnect_session();
    host.stop_projection();
    assert!(!receiver.is_session_busy());
    assert!(!host.is_projecting());

    let _ = shutdown_tx.send(true);
    let _ = server_task.await;
}

fn assert_host_mode_change(
    host: &VirtualDisplayProjectionHost,
    initial: VirtualDisplayMode,
    target: VirtualDisplayMode,
) {
    assert_eq!(host.active_mode(), Some(initial));
    let replies =
        host.handle_display_control(&DisplaySessionControlMessage::mode_change_request(target));
    assert_eq!(replies.len(), 2);
    assert_eq!(
        replies[0].kind,
        DisplayControlMessageKind::MODE_CHANGE_ACCEPTED
    );
    assert_eq!(replies[1].kind, DisplayControlMessageKind::MODE_CHANGED);
    assert_eq!(host.active_mode(), Some(target));
}
