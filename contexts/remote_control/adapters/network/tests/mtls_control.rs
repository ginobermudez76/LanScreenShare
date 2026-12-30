//! End-to-end mTLS loopback integration tests for `TcpControlServer` & `TcpControlClient`.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use device_trust_app::memory_store::MemoryPairedDeviceStore;
use device_trust_app::ports::{NoopObserver, TokenSource};
use device_trust_app::session_authority::SessionAuthority;
use device_trust_domain::token::{AttachmentStatus, ChannelAttachmentRequest};
use device_trust_network::attachment::ChannelAttachmentAuthority;
use network_transport::connection::{ChannelConnectionOptions, ReconnectPolicy};
use network_transport::mtls::{TlsIdentity, client_config, server_config};
use network_transport::tls::{PeerTrustPolicy, compute_fingerprint};
use rcgen::{CertificateParams, ExtendedKeyUsagePurpose, KeyPair};
use remote_control_domain::input::{InputEventType, RemoteInputMessage};
use remote_control_network::client::{
    ControlClientConnectionOptions, ControlClientError, TcpControlClient,
};
use remote_control_network::control_channel::ControlEvent;
use remote_control_network::server::{ControlServerEvent, TcpControlServer};
use shared_kernel::channel::ChannelType;
use shared_kernel::clock::SystemClock;
use shared_kernel::ids::{AttachmentTokenId, DeviceFingerprint, DeviceName, SessionId};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};
use wireless_display_domain::mode::VirtualDisplayMode;
use wireless_display_domain::models::DisplaySessionControlMessage;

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
struct SeqTokens(AtomicU64);

impl TokenSource for SeqTokens {
    fn next_session_id(&self) -> SessionId {
        let id = self.0.fetch_add(1, Ordering::SeqCst);
        SessionId::new(format!("12345678-90ab-cdef-1234-{id:012x}"))
    }

    fn next_token_id(&self) -> AttachmentTokenId {
        let id = self.0.fetch_add(1, Ordering::SeqCst);
        AttachmentTokenId::new(format!("{id:032x}"))
    }
}

type TestAuthority =
    SessionAuthority<MemoryPairedDeviceStore, SystemClock, SeqTokens, NoopObserver>;

struct AuthorityAdapter(Arc<TestAuthority>);

impl ChannelAttachmentAuthority for AuthorityAdapter {
    fn try_attach_channel(&self, request: &ChannelAttachmentRequest) -> AttachmentStatus {
        self.0.try_attach_channel(request)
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

fn build_mtls_pair() -> (
    Arc<rustls::ServerConfig>,
    Arc<rustls::ClientConfig>,
    DeviceFingerprint,
) {
    let (host_cert, host_key) = generate_identity(ExtendedKeyUsagePurpose::ServerAuth, "host");
    let (viewer_cert, viewer_key) =
        generate_identity(ExtendedKeyUsagePurpose::ClientAuth, "viewer");
    let viewer_fp = DeviceFingerprint::new(compute_fingerprint(&viewer_cert));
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
    (srv_cfg, cli_cfg, viewer_fp)
}

async fn start_control_server(
    srv_cfg: Arc<rustls::ServerConfig>,
    authority: Arc<TestAuthority>,
) -> (
    Arc<TcpControlServer>,
    mpsc::Receiver<ControlServerEvent>,
    std::net::SocketAddr,
    watch::Sender<bool>,
    tokio::task::JoinHandle<()>,
) {
    let (tx, rx) = mpsc::channel(32);
    let server = Arc::new(TcpControlServer::new(
        Arc::new(AuthorityAdapter(authority)),
        tx,
    ));
    server.set_allow_display_control(true);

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
    (server, rx, addr, shutdown_tx, server_task)
}

#[tokio::test]
async fn mtls_control_channel_mismatch_preserves_lsat_token() {
    let (srv_cfg, cli_cfg, viewer_fp) = build_mtls_pair();
    let authority = Arc::new(TestAuthority::new(
        MemoryPairedDeviceStore::default(),
        SystemClock,
        SeqTokens::default(),
        NoopObserver,
    ));
    let session = authority
        .create_session(viewer_fp.clone(), DeviceName::new("viewer"), None)
        .unwrap();
    let audio_token = authority
        .issue_channel_token(session.session_id(), ChannelType::Audio, None)
        .unwrap();

    let (_server, _rx, addr, shutdown_tx, server_task) =
        start_control_server(srv_cfg, Arc::clone(&authority)).await;

    let bad_opts = ControlClientConnectionOptions {
        connection: ChannelConnectionOptions::new(addr, cli_cfg)
            .with_attachment(session.session_id().clone(), audio_token.token_id.clone())
            .with_reconnect(ReconnectPolicy::no_retry()),
    };
    let Err(bad_err) = TcpControlClient::connect_mtls(&bad_opts).await else {
        panic!("audio token must be rejected on control channel");
    };
    assert!(matches!(
        bad_err,
        ControlClientError::Rejected(AttachmentStatus::ChannelMismatch)
    ));
    assert_eq!(
        authority.try_attach_channel(&ChannelAttachmentRequest {
            token_id: audio_token.token_id,
            session_id: session.session_id().clone(),
            peer_fingerprint: viewer_fp,
            channel: ChannelType::Audio,
        }),
        AttachmentStatus::Success
    );

    let _ = shutdown_tx.send(true);
    let _ = server_task.await;
}

async fn assert_lsi2_and_lsdc_round_trip(
    server: &TcpControlServer,
    rx: &mut mpsc::Receiver<ControlServerEvent>,
    client: &mut TcpControlClient<network_transport::connection::ClientTlsStream>,
) {
    let key = RemoteInputMessage {
        event_type: InputEventType::KeyDown,
        key_code: 0x41,
        ..RemoteInputMessage::new(InputEventType::KeyDown)
    };
    let mode_req = DisplaySessionControlMessage::mode_change_request(VirtualDisplayMode {
        width: 2560,
        height: 1440,
        refresh_rate_hz: 120,
    });
    client.send_input(1, 100, &key).await.unwrap();
    client
        .send_text_payload((2, 101), InputEventType::ClipboardText, "hola")
        .await
        .unwrap();
    client
        .send_display_control(3, 102, &mode_req)
        .await
        .unwrap();

    assert!(matches!(
        rx.recv().await.unwrap(),
        ControlServerEvent::Input { input, .. } if input.key_code == 0x41
    ));
    assert!(matches!(
        rx.recv().await.unwrap(),
        ControlServerEvent::ClipboardText { text, .. } if text == "hola"
    ));
    assert!(matches!(
        rx.recv().await.unwrap(),
        ControlServerEvent::DisplayControl { message, .. } if message == mode_req
    ));

    let accepted = DisplaySessionControlMessage::mode_change_accepted(VirtualDisplayMode {
        width: 2560,
        height: 1440,
        refresh_rate_hz: 120,
    });
    assert_eq!(
        server.broadcast_display_control(4, 103, &accepted).unwrap(),
        1
    );
    let reply = tokio::time::timeout(Duration::from_secs(3), client.next_event())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reply, ControlEvent::DisplayControl(accepted));
}

#[tokio::test]
async fn mtls_control_dispatches_lsi2_and_lsdc() {
    let (srv_cfg, cli_cfg, viewer_fp) = build_mtls_pair();
    let authority = Arc::new(TestAuthority::new(
        MemoryPairedDeviceStore::default(),
        SystemClock,
        SeqTokens::default(),
        NoopObserver,
    ));
    let session = authority
        .create_session(viewer_fp, DeviceName::new("viewer"), None)
        .unwrap();
    let control_token = authority
        .issue_channel_token(session.session_id(), ChannelType::RemoteControl, None)
        .unwrap();

    let (server, mut rx, addr, shutdown_tx, server_task) =
        start_control_server(srv_cfg, authority).await;

    let good_opts = ControlClientConnectionOptions {
        connection: ChannelConnectionOptions::new(addr, cli_cfg)
            .with_attachment(session.session_id().clone(), control_token.token_id)
            .with_reconnect(ReconnectPolicy::no_retry()),
    };
    let mut client = TcpControlClient::connect_mtls(&good_opts).await.unwrap();
    assert!(matches!(
        rx.recv().await.unwrap(),
        ControlServerEvent::ClientConnected { .. }
    ));

    assert_lsi2_and_lsdc_round_trip(&server, &mut rx, &mut client).await;

    drop(client);
    let _ = shutdown_tx.send(true);
    let _ = server_task.await;
}
