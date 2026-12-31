//! Desktop implementation: mTLS connection, code exchange and known hosts.

use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use device_trust_app::ports::{IdentityMaterial, PairedDeviceStore, StoreError};
use device_trust_domain::paired_device::PairedDevice;
use device_trust_domain::pairing::PairingCertificates;
use device_trust_json_store::JsonPairedDeviceStore;
use network_transport::connection::{ClientTlsStream, server_name_for_addr};
use network_transport::mtls::{TlsIdentity, client_config, connect_tls, secure_random_bytes};
use network_transport::tls::{PeerTrustPolicy, compute_fingerprint};
use screen_sharing_network::pairing::{
    HostGreeting, viewer_abort, viewer_confirm, viewer_exchange, viewer_read_greeting,
};
use screen_sharing_network::session_handshake::HandshakeError;
use shared_kernel::clock::{Clock, SystemClock};
use shared_kernel::ids::{DeviceFingerprint, DeviceName};
use tokio::runtime::Runtime;

use super::{PairingFailure, PairingTarget};
use crate::dto::{DevicePermissionsDto, PairingStepDto, SasChallengeDto, TrustedDeviceDto};

/// How long the host may take to answer each automatic step.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the user of the host may take to approve; the host gives up first.
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(45);
/// How long to insist on telling the host that the user cancelled.
const ABORT_TIMEOUT: Duration = Duration::from_secs(2);

/// Accepts any well-formed host that is not revoked: who it is gets settled by
/// the code, before anything else travels over the connection.
struct ProvisionalPolicy {
    known_hosts: Arc<JsonPairedDeviceStore>,
    refused_revoked: AtomicBool,
}

impl PeerTrustPolicy for ProvisionalPolicy {
    fn is_device_revoked(&self, fingerprint: &str) -> bool {
        // An unreadable store must not let a revoked host in.
        let revoked = self
            .known_hosts
            .is_device_revoked(&DeviceFingerprint::new(fingerprint))
            .unwrap_or(true);
        self.refused_revoked.store(revoked, Ordering::SeqCst);
        revoked
    }

    fn is_device_paired(&self, _fingerprint: &str) -> bool {
        false
    }

    fn confirm_provisional_pairing(&self, _fingerprint: &str, _certificate_der: &[u8]) -> bool {
        true
    }
}

/// Connection waiting for the user to compare the code.
struct PendingPairing {
    // Declared before the runtime that drives it, so that it is dropped first.
    stream: ClientTlsStream,
    host: PairedDevice,
    runtime: Runtime,
}

/// Pairs this device, as a viewer, with one host at a time.
pub struct PairingService {
    known_hosts: Arc<JsonPairedDeviceStore>,
    pending: Mutex<Option<PendingPairing>>,
}

impl PairingService {
    /// Creates the service over the file that remembers verified hosts.
    ///
    /// It is separate from the list of devices allowed to connect to this one:
    /// verifying a host must not let it view or control this device.
    #[must_use]
    pub fn new(known_hosts_path: &Path) -> Self {
        Self {
            known_hosts: Arc::new(JsonPairedDeviceStore::new(known_hosts_path)),
            pending: Mutex::new(None),
        }
    }

    /// Connects to a host and gets the code to compare, if it is not trusted yet.
    ///
    /// Blocks on the network; call it off the UI thread.
    ///
    /// # Errors
    ///
    /// Returns [`PairingFailure`] when the host cannot be reached or verified.
    pub fn begin(&self, target: &PairingTarget<'_>) -> Result<PairingStepDto, PairingFailure> {
        self.begin_with_identity(target, crate::identity::load_material()?)
    }

    fn begin_with_identity(
        &self,
        target: &PairingTarget<'_>,
        identity: IdentityMaterial,
    ) -> Result<PairingStepDto, PairingFailure> {
        self.cancel();
        let ip: IpAddr = target
            .ip
            .trim()
            .parse()
            .map_err(|_| PairingFailure::InvalidAddress)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(local_error)?;
        let viewer_der = identity.certificate_der.clone();
        let mut stream =
            runtime.block_on(self.connect(SocketAddr::new(ip, target.port), identity))?;
        let host_der = peer_certificate(&stream)?;
        let host = PairedDevice::new(
            compute_fingerprint(&host_der),
            DeviceName::new(target.name),
            DeviceFingerprint::new(compute_fingerprint(&host_der)),
            SystemClock.now_ms(),
        );

        let certificates = PairingCertificates {
            host_der: &host_der,
            viewer_der: &viewer_der,
        };
        let code = runtime.block_on(with_deadline(
            EXCHANGE_TIMEOUT,
            exchange_codes(&mut stream, &certificates),
        ))?;
        let Some(sas_code) = code else {
            return self.accept_known_host(&host);
        };

        let challenge = SasChallengeDto {
            peer_name: host.device_name.to_string(),
            peer_fingerprint: host.public_key_fingerprint.to_string(),
            sas_code,
        };
        *self.lock() = Some(PendingPairing {
            stream,
            host,
            runtime,
        });
        Ok(PairingStepDto {
            challenge: Some(challenge),
        })
    }

    /// Tells the host that the codes match, waits for its user and remembers it.
    ///
    /// Blocks on a person; call it off the UI thread.
    ///
    /// # Errors
    ///
    /// Returns [`PairingFailure`] when the host declines or goes away.
    pub fn confirm(&self) -> Result<TrustedDeviceDto, PairingFailure> {
        let mut pending = self.lock().take().ok_or(PairingFailure::NotStarted)?;
        pending.runtime.block_on(with_deadline(
            APPROVAL_TIMEOUT,
            viewer_confirm(&mut pending.stream),
        ))?;

        let permissions = DevicePermissionsDto {
            allow_remote_control: false,
            allow_source_switch: false,
            allow_file_transfer: false,
            allow_clipboard_sync: false,
        };
        let host = PairedDevice {
            permissions: Some(permissions.into()),
            ..pending.host
        };
        self.known_hosts
            .add_paired_device(&host)
            .map_err(local_error)?;
        Ok(describe(&host))
    }

    /// Drops the pairing in progress, telling the host when possible.
    pub fn cancel(&self) {
        let Some(mut pending) = self.lock().take() else {
            return;
        };
        let _ = pending.runtime.block_on(with_deadline(
            ABORT_TIMEOUT,
            viewer_abort(&mut pending.stream),
        ));
    }

    /// Hosts verified on this device, revoked ones included.
    #[must_use]
    pub fn known_hosts(&self) -> Vec<TrustedDeviceDto> {
        self.known_hosts
            .get_all_paired_devices()
            .unwrap_or_default()
            .iter()
            .map(describe)
            .collect()
    }

    /// Persists the permissions of a known host; unknown ones are ignored.
    ///
    /// # Errors
    ///
    /// Returns [`PairingFailure::Local`] when the file cannot be written.
    pub fn update_permissions(
        &self,
        fingerprint: &str,
        permissions: DevicePermissionsDto,
    ) -> Result<(), PairingFailure> {
        self.known_hosts
            .update_device_settings(
                &DeviceFingerprint::new(fingerprint),
                None,
                &permissions.into(),
            )
            .map_err(local_error)
    }

    /// Persists that a known host is revoked; unknown ones are ignored.
    ///
    /// # Errors
    ///
    /// Returns [`PairingFailure::Local`] when the file cannot be written.
    pub fn revoke(&self, fingerprint: &str) -> Result<(), PairingFailure> {
        self.known_hosts
            .revoke_device(&DeviceFingerprint::new(fingerprint))
            .map_err(local_error)
    }

    async fn connect(
        &self,
        address: SocketAddr,
        identity: IdentityMaterial,
    ) -> Result<ClientTlsStream, PairingFailure> {
        let policy = Arc::new(ProvisionalPolicy {
            known_hosts: Arc::clone(&self.known_hosts),
            refused_revoked: AtomicBool::new(false),
        });
        let config = client_config(
            TlsIdentity::from_der(identity.certificate_der, identity.private_key_pkcs8_der),
            Arc::clone(&policy) as Arc<dyn PeerTrustPolicy>,
        )
        .map_err(local_error)?;
        connect_tls(address, server_name_for_addr(address), Arc::new(config))
            .await
            .map_err(|_| {
                if policy.refused_revoked.load(Ordering::SeqCst) {
                    PairingFailure::HostRevoked
                } else {
                    PairingFailure::HostUnreachable
                }
            })
    }

    /// The host already trusts this viewer; the opposite must be true as well.
    fn accept_known_host(&self, host: &PairedDevice) -> Result<PairingStepDto, PairingFailure> {
        let fingerprint = &host.public_key_fingerprint;
        if !self
            .known_hosts
            .is_device_paired(fingerprint)
            .map_err(local_error)?
        {
            return Err(PairingFailure::UnverifiedHost);
        }
        self.known_hosts
            .update_last_seen(fingerprint, None)
            .map_err(local_error)?;
        Ok(PairingStepDto { challenge: None })
    }

    fn lock(&self) -> MutexGuard<'_, Option<PendingPairing>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Returns the code to compare, or `None` when the host opened a session.
async fn exchange_codes(
    stream: &mut ClientTlsStream,
    certificates: &PairingCertificates<'_>,
) -> Result<Option<String>, HandshakeError> {
    let HostGreeting::Pairing(commitment) = viewer_read_greeting(stream).await? else {
        return Ok(None);
    };
    let nonce = secure_random_bytes()
        .map_err(|_| HandshakeError::InvalidPairing("no secure random generator"))?;
    let sas = viewer_exchange(stream, &commitment, certificates, &nonce).await?;
    Ok(Some(sas.formatted))
}

fn peer_certificate(stream: &ClientTlsStream) -> Result<Vec<u8>, PairingFailure> {
    let (_, connection) = stream.get_ref();
    connection
        .peer_certificates()
        .and_then(|chain| chain.first())
        .map(|leaf| leaf.as_ref().to_vec())
        .ok_or(PairingFailure::IncompatibleHost)
}

async fn with_deadline<T>(
    deadline: Duration,
    step: impl Future<Output = Result<T, HandshakeError>>,
) -> Result<T, PairingFailure> {
    tokio::time::timeout(deadline, step)
        .await
        .map_err(|_| PairingFailure::TimedOut)?
        .map_err(PairingFailure::from)
}

impl From<HandshakeError> for PairingFailure {
    fn from(error: HandshakeError) -> Self {
        match error {
            HandshakeError::Rejected(message) => Self::Rejected(message),
            HandshakeError::Frame(_) => Self::Interrupted,
            HandshakeError::InvalidPairing(_) => Self::Tampered,
            HandshakeError::Json(_)
            | HandshakeError::UnexpectedMessageType(_)
            | HandshakeError::PairingAborted => Self::IncompatibleHost,
        }
    }
}

impl From<StoreError> for PairingFailure {
    fn from(error: StoreError) -> Self {
        local_error(error)
    }
}

#[allow(clippy::needless_pass_by_value)] // used as a `map_err` adapter
fn local_error(error: impl std::fmt::Display) -> PairingFailure {
    PairingFailure::Local(error.to_string())
}

fn describe(device: &PairedDevice) -> TrustedDeviceDto {
    TrustedDeviceDto {
        fingerprint: device.public_key_fingerprint.to_string(),
        name: device.display_name().to_owned(),
        is_revoked: device.is_revoked,
        permissions: device.effective_permissions().into(),
    }
}

#[cfg(test)]
mod tests;
