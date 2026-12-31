#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::mpsc;
use std::thread::JoinHandle;

use device_trust_domain::handshake::SessionHandshakeMessage;
use network_transport::mtls::{accept_tls, server_config};
use rcgen::{CertificateParams, ExtendedKeyUsagePurpose, KeyPair};
use screen_sharing_network::pairing::{host_await_confirmation, host_exchange};
use screen_sharing_network::session_handshake::{server_send_error, server_send_ok};
use tokio::net::TcpListener;

use super::*;

/// What the simulated user of the host does.
#[derive(Clone, Copy)]
enum HostUser {
    Approves,
    Rejects,
    AlreadyTrustsUs,
}

struct TrustEveryone;

impl PeerTrustPolicy for TrustEveryone {
    fn is_device_revoked(&self, _fingerprint: &str) -> bool {
        false
    }

    fn is_device_paired(&self, _fingerprint: &str) -> bool {
        true
    }

    fn confirm_provisional_pairing(&self, _fingerprint: &str, _certificate_der: &[u8]) -> bool {
        false
    }
}

struct FakeHost {
    port: u16,
    code: mpsc::Receiver<String>,
    thread: JoinHandle<Result<(), HandshakeError>>,
}

impl FakeHost {
    fn target(&self) -> PairingTarget<'static> {
        PairingTarget {
            ip: "127.0.0.1",
            port: self.port,
            name: "PC-SALA",
        }
    }
}

fn identity(name: &str) -> IdentityMaterial {
    let key = KeyPair::generate().unwrap();
    let mut params = CertificateParams::new(vec![name.to_owned()]).unwrap();
    params.extended_key_usages = vec![
        ExtendedKeyUsagePurpose::ServerAuth,
        ExtendedKeyUsagePurpose::ClientAuth,
    ];
    IdentityMaterial {
        certificate_der: params.self_signed(&key).unwrap().der().to_vec(),
        private_key_pkcs8_der: key.serialize_der(),
    }
}

/// Serves one viewer with the same steps as the real host.
fn start_host(identity: IdentityMaterial, user: HostUser) -> FakeHost {
    let (port_sender, port) = mpsc::channel();
    let (code_sender, code) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let host_der = identity.certificate_der.clone();
            let config = server_config(
                TlsIdentity::from_der(identity.certificate_der, identity.private_key_pkcs8_der),
                Arc::new(TrustEveryone),
            )
            .unwrap();
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            port_sender
                .send(listener.local_addr().unwrap().port())
                .unwrap();
            let (mut stream, _) = accept_tls(&listener, Arc::new(config)).await.unwrap();
            let viewer_der = stream.get_ref().1.peer_certificates().unwrap()[0].to_vec();
            if !matches!(user, HostUser::AlreadyTrustsUs) {
                let certificates = PairingCertificates {
                    host_der: &host_der,
                    viewer_der: &viewer_der,
                };
                let sas = host_exchange(&mut stream, &certificates, &[7; 16]).await?;
                code_sender.send(sas.formatted).unwrap();
                host_await_confirmation(&mut stream).await?;
            }
            if matches!(user, HostUser::Rejects) {
                return server_send_error(&mut stream, "Emparejamiento rechazado").await;
            }
            server_send_ok(&mut stream, &SessionHandshakeMessage::default()).await
        })
    });
    FakeHost {
        port: port.recv().unwrap(),
        code,
        thread,
    }
}

struct TempHosts(PathBuf);

impl TempHosts {
    fn new(label: &str) -> Self {
        let suffix = secure_random_bytes::<8>().unwrap();
        Self(std::env::temp_dir().join(format!(
            "lss_pairing_{label}_{}",
            shared_kernel::hex::encode_lower(&suffix)
        )))
    }

    fn service(&self) -> PairingService {
        PairingService::new(&self.0.join("known_hosts.json"))
    }
}

impl Drop for TempHosts {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pair(service: &PairingService, host: &IdentityMaterial, viewer: &IdentityMaterial) {
    let fake = start_host(host.clone(), HostUser::Approves);
    service
        .begin_with_identity(&fake.target(), viewer.clone())
        .unwrap();
    service.confirm().unwrap();
    fake.thread.join().unwrap().unwrap();
}

#[test]
fn both_ends_show_the_same_code_and_the_host_is_remembered() {
    let temp = TempHosts::new("ok");
    let service = temp.service();
    let host = start_host(identity("host"), HostUser::Approves);

    let step = service
        .begin_with_identity(&host.target(), identity("viewer"))
        .unwrap();
    let challenge = step.challenge.unwrap();
    assert_eq!(challenge.sas_code, host.code.recv().unwrap());
    assert_eq!(challenge.peer_name, "PC-SALA");
    assert_eq!(service.known_hosts().len(), 0);

    let trusted = service.confirm().unwrap();
    host.thread.join().unwrap().unwrap();
    assert_eq!(trusted.fingerprint, challenge.peer_fingerprint);
    assert!(!trusted.permissions.allow_remote_control);
    // A new instance reads it back from disk.
    assert_eq!(temp.service().known_hosts(), vec![trusted]);
}

#[test]
fn a_host_that_declines_is_not_remembered() {
    let temp = TempHosts::new("declined");
    let service = temp.service();
    let host = start_host(identity("host"), HostUser::Rejects);

    service
        .begin_with_identity(&host.target(), identity("viewer"))
        .unwrap();
    assert_eq!(
        service.confirm(),
        Err(PairingFailure::Rejected(
            "Emparejamiento rechazado".to_owned()
        ))
    );
    assert_eq!(service.known_hosts().len(), 0);
    assert_eq!(service.confirm(), Err(PairingFailure::NotStarted));
}

#[test]
fn cancelling_tells_the_host() {
    let temp = TempHosts::new("cancelled");
    let service = temp.service();
    let host = start_host(identity("host"), HostUser::Approves);

    service
        .begin_with_identity(&host.target(), identity("viewer"))
        .unwrap();
    service.cancel();

    assert!(matches!(
        host.thread.join().unwrap(),
        Err(HandshakeError::PairingAborted)
    ));
    assert_eq!(service.known_hosts().len(), 0);
}

#[test]
fn a_session_is_only_accepted_from_a_verified_host() {
    let temp = TempHosts::new("session");
    let service = temp.service();
    let (host, viewer) = (identity("host"), identity("viewer"));

    let stranger = start_host(host.clone(), HostUser::AlreadyTrustsUs);
    assert_eq!(
        service.begin_with_identity(&stranger.target(), viewer.clone()),
        Err(PairingFailure::UnverifiedHost)
    );

    pair(&service, &host, &viewer);
    let known = start_host(host, HostUser::AlreadyTrustsUs);
    let step = service
        .begin_with_identity(&known.target(), viewer)
        .unwrap();
    assert!(step.challenge.is_none());
}

#[test]
fn a_revoked_host_is_refused() {
    let temp = TempHosts::new("revoked");
    let service = temp.service();
    let (host, viewer) = (identity("host"), identity("viewer"));
    pair(&service, &host, &viewer);
    let fingerprint = service.known_hosts()[0].fingerprint.clone();
    service.revoke(&fingerprint).unwrap();

    let revoked = start_host(host, HostUser::AlreadyTrustsUs);
    assert_eq!(
        service.begin_with_identity(&revoked.target(), viewer),
        Err(PairingFailure::HostRevoked)
    );
}

#[test]
fn unusable_targets_are_reported() {
    let temp = TempHosts::new("targets");
    let service = temp.service();
    let closed_port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let begin = |ip, port| {
        let target = PairingTarget {
            ip,
            port,
            name: "PC",
        };
        service.begin_with_identity(&target, identity("viewer"))
    };

    assert_eq!(
        begin("no-es-una-ip", 5001),
        Err(PairingFailure::InvalidAddress)
    );
    assert_eq!(
        begin("127.0.0.1", closed_port),
        Err(PairingFailure::HostUnreachable)
    );
}

/// Starts a pairing with the .NET host and prints the code for it to compare.
fn begin_with_dotnet_host(
    service: &PairingService,
    viewer: &IdentityMaterial,
) -> Option<SasChallengeDto> {
    let port = std::env::var("LSS_INTEROP_HOST_PORT").unwrap();
    let target = PairingTarget {
        ip: "127.0.0.1",
        port: port.parse().unwrap(),
        name: "PC-DOTNET",
    };
    let step = service
        .begin_with_identity(&target, viewer.clone())
        .unwrap();
    if let Some(challenge) = &step.challenge {
        println!("viewer-code={}", challenge.sas_code);
    }
    step.challenge
}

/// Viewer half of `DotNetRustPairingInteropTests`, whose host approves the
/// first and third codes and rejects the second one.
#[test]
#[ignore = "needs the .NET host started by DotNetRustPairingInteropTests"]
fn pairs_with_the_dotnet_host() {
    let temp = TempHosts::new("dotnet");
    let service = temp.service();
    let viewer = identity("rust-viewer");

    begin_with_dotnet_host(&service, &viewer).unwrap();
    service.cancel();

    begin_with_dotnet_host(&service, &viewer).unwrap();
    // The host may close the connection before its explanation can be read.
    assert!(matches!(
        service.confirm(),
        Err(PairingFailure::Rejected(_) | PairingFailure::Interrupted)
    ));
    assert_eq!(service.known_hosts().len(), 0);

    begin_with_dotnet_host(&service, &viewer).unwrap();
    let trusted = service.confirm().unwrap();
    assert_eq!(service.known_hosts(), vec![trusted]);

    // Both ends know each other now, so there is no code to compare.
    assert!(begin_with_dotnet_host(&service, &viewer).is_none());
}
