//! End-to-end mTLS loopback integration tests for file transfer orchestration.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use device_trust_app::memory_store::MemoryPairedDeviceStore;
use device_trust_app::ports::{NoopObserver, TokenSource};
use device_trust_app::session_authority::SessionAuthority;
use device_trust_domain::channel_attachment::ChannelAttachmentPayload;
use device_trust_domain::token::{AttachmentStatus, ChannelAttachmentRequest};
use device_trust_network::attachment::ChannelAttachmentAuthority;
use file_transfer_network::client::{
    ClientError, FileTransferClientConnectionOptions, TcpFileTransferClient,
};
use file_transfer_network::server::{FileTransferServerEvent, TcpFileTransferServer};
use file_transfer_network::session::{FileTransferAuthorizer, FileTransferSessionEvent};
use network_transport::connection::{ChannelConnectionOptions, ReconnectPolicy};
use network_transport::mtls::{TlsIdentity, client_config, server_config};
use network_transport::tls::{PeerTrustPolicy, compute_fingerprint};
use rcgen::{CertificateParams, ExtendedKeyUsagePurpose, KeyPair};
use shared_kernel::channel::ChannelType;
use shared_kernel::clock::SystemClock;
use shared_kernel::ids::{AttachmentTokenId, DeviceFingerprint, DeviceName, SessionId};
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

struct DenyAllTransfers;

impl FileTransferAuthorizer for DenyAllTransfers {
    fn can_transfer_files(&self) -> bool {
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

fn temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("lss_mtls_ft_{label}_{nanos}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn wait_for_completed_download(
    srv_rx: &mut mpsc::Receiver<FileTransferServerEvent>,
) -> std::path::PathBuf {
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(event) = srv_rx.recv().await {
            if let FileTransferServerEvent::Transfer {
                event: FileTransferSessionEvent::Completed(done),
                ..
            } = event
            {
                return done.file_path;
            }
        }
        panic!("server never emitted Completed");
    })
    .await
    .unwrap()
}

fn assert_upload_completed(cli_rx: &mut mpsc::Receiver<FileTransferSessionEvent>) {
    let mut saw_complete = false;
    while let Ok(event) = cli_rx.try_recv() {
        if matches!(event, FileTransferSessionEvent::Completed(c) if c.is_upload) {
            saw_complete = true;
        }
    }
    assert!(saw_complete);
}

#[tokio::test]
async fn mtls_loopback_transfers_real_multi_chunk_file_to_disk() {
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
    let token = authority
        .issue_channel_token(session.session_id(), ChannelType::FileTransfer, None)
        .unwrap();

    let src_dir = temp_dir("src");
    let dst_dir = temp_dir("dst");
    let src_file = src_dir.join("payload.bin");
    let expected_bytes: Vec<u8> = (0..160_000_usize)
        .map(|i| u8::try_from(i % 251).unwrap())
        .collect();
    std::fs::write(&src_file, &expected_bytes).unwrap();

    let (srv_tx, mut srv_rx) = mpsc::channel(64);
    let server = Arc::new(TcpFileTransferServer::new(
        Arc::new(AuthorityAdapter(authority)),
        dst_dir.clone(),
        srv_tx,
    ));

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let server_task = tokio::spawn(async move {
        server
            .run_mtls_listener(listener, srv_cfg, shutdown_rx)
            .await;
    });

    let (cli_tx, mut cli_rx) = mpsc::channel(64);
    let options = FileTransferClientConnectionOptions {
        connection: ChannelConnectionOptions::new(addr, cli_cfg)
            .with_attachment(session.session_id().clone(), token.token_id)
            .with_reconnect(ReconnectPolicy::no_retry()),
        download_dir: temp_dir("cli_dl"),
    };
    let client = TcpFileTransferClient::connect_mtls(&options, cli_tx)
        .await
        .unwrap();

    assert!(
        client
            .send_file("12345678-90ab-cdef-1234-567890abcdef", &src_file)
            .await
            .unwrap()
    );
    let received_path = wait_for_completed_download(&mut srv_rx).await;
    assert_eq!(std::fs::read(&received_path).unwrap(), expected_bytes);
    assert_upload_completed(&mut cli_rx);

    client.disconnect();
    let _ = shutdown_tx.send(true);
    let _ = server_task.await;
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&dst_dir);
}

#[tokio::test]
async fn channel_mismatch_does_not_consume_lsat_token() {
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
    let control_token = authority
        .issue_channel_token(session.session_id(), ChannelType::RemoteControl, None)
        .unwrap();

    let dst_dir = temp_dir("mismatch");
    let (srv_tx, _srv_rx) = mpsc::channel(16);
    let server = Arc::new(TcpFileTransferServer::new(
        Arc::new(AuthorityAdapter(Arc::clone(&authority))),
        dst_dir.clone(),
        srv_tx,
    ));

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

    // Present a RemoteControl token to the FileTransfer (5004) endpoint.
    let (cli_tx, _cli_rx) = mpsc::channel(16);
    let options = FileTransferClientConnectionOptions {
        connection: ChannelConnectionOptions::new(addr, cli_cfg)
            .with_attachment(session.session_id().clone(), control_token.token_id.clone())
            .with_reconnect(ReconnectPolicy::no_retry()),
        download_dir: dst_dir.clone(),
    };
    let Err(err) = TcpFileTransferClient::connect_mtls(&options, cli_tx).await else {
        panic!("mismatched token must be rejected");
    };
    assert!(matches!(
        err,
        ClientError::Rejected(AttachmentStatus::ChannelMismatch)
    ));

    // Token must STILL be valid for its intended RemoteControl channel.
    let status = authority.try_attach_channel(&ChannelAttachmentRequest {
        token_id: control_token.token_id,
        session_id: session.session_id().clone(),
        peer_fingerprint: viewer_fp,
        channel: ChannelType::RemoteControl,
    });
    assert_eq!(status, AttachmentStatus::Success);

    let _ = shutdown_tx.send(true);
    let _ = server_task.await;
    let _ = std::fs::remove_dir_all(&dst_dir);
}

#[tokio::test]
async fn unauthorized_transfer_is_rejected_without_writing_file() {
    let authority = Arc::new(TestAuthority::new(
        MemoryPairedDeviceStore::default(),
        SystemClock,
        SeqTokens::default(),
        NoopObserver,
    ));
    let fp = DeviceFingerprint::new("SHA256:AA");
    let session = authority
        .create_session(fp.clone(), DeviceName::new("viewer"), None)
        .unwrap();
    let token = authority
        .issue_channel_token(session.session_id(), ChannelType::FileTransfer, None)
        .unwrap();

    let src_dir = temp_dir("deny_src");
    let dst_dir = temp_dir("deny_dst");
    let src_file = src_dir.join("secret.txt");
    std::fs::write(&src_file, b"blocked").unwrap();

    let (srv_tx, _srv_rx) = mpsc::channel(16);
    let server = Arc::new(
        TcpFileTransferServer::new(
            Arc::new(AuthorityAdapter(Arc::clone(&authority))),
            dst_dir.clone(),
            srv_tx,
        )
        .with_authorizer(Arc::new(DenyAllTransfers)),
    );

    let (srv_stream, cli_stream) = tokio::io::duplex(64 * 1024);
    let srv_task = tokio::spawn(async move { server.serve_connection(srv_stream, fp).await });

    let (cli_tx, _cli_rx) = mpsc::channel(16);
    let payload = ChannelAttachmentPayload {
        session_id: session.session_id().clone(),
        token_id: token.token_id,
        channel: ChannelType::FileTransfer,
    };
    let client =
        TcpFileTransferClient::connect_stream(cli_stream, &payload, dst_dir.clone(), cli_tx)
            .await
            .unwrap();

    let accepted = client
        .send_file("12345678-90ab-cdef-1234-567890abcdef", &src_file)
        .await
        .unwrap();
    assert!(!accepted);
    assert!(std::fs::read_dir(&dst_dir).unwrap().next().is_none());

    client.disconnect();
    let _ = srv_task.await;
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&dst_dir);
}
