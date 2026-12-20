//! Trusted device administration.
//!
//! Port of `LanScreenShare.Core.Security.TrustedDeviceManager`. The pure view
//! assembly (short fingerprint, status resolution, ordering) is separated
//! from the command orchestration so the UI layer renders data instead of
//! re-implementing rules.
//!
//! Deviation: the reference builds Spanish UI labels inside the manager
//! (`"● Conectado ahora"`, `"Bloqueado / Revocado"`). Those strings belong to
//! the Flutter presentation layer; this port returns structured status.

use device_trust_domain::paired_device::PairedDevice;
use device_trust_domain::permissions::DevicePermissions;
use device_trust_domain::session::ActiveSession;
use shared_kernel::ids::{DeviceFingerprint, SessionId};

use crate::ports::{
    InjectedInputReleaser, NoopInputReleaser, PairedDeviceStore, SessionControl, StoreError,
};

/// Administrative status of a paired device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustedDeviceStatus {
    /// Paired and allowed, not connected.
    Authorized,
    /// Has an active session.
    Connected,
    /// Revoked by the user.
    Revoked,
}

/// One entry of the trusted device list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedDeviceViewItem {
    /// Paired device.
    pub device: PairedDevice,
    /// Abbreviated fingerprint for display.
    pub short_fingerprint: String,
    /// Administrative status.
    pub status: TrustedDeviceStatus,
    /// Session currently connected, if any.
    pub active_session_id: Option<SessionId>,
    /// Whether the connected session holds the remote-control lease.
    pub is_active_controller: bool,
}

/// Abbreviates a certificate fingerprint as `XXXXXXXX…XXXXXXXX`.
///
/// Mirrors the reference: blank input yields `"Desconocida"`, bodies of 16
/// characters or fewer are returned unchanged (with their original prefix),
/// and the `SHA256:` prefix is stripped before measuring when present.
#[must_use]
pub fn format_short_fingerprint(fingerprint: &str) -> String {
    const SHA_PREFIX: &str = "SHA256:";

    if fingerprint.trim().is_empty() {
        return "Desconocida".to_owned();
    }

    let body = if fingerprint
        .get(..SHA_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(SHA_PREFIX))
    {
        &fingerprint[SHA_PREFIX.len()..]
    } else {
        fingerprint
    };

    let chars: Vec<char> = body.chars().collect();
    if chars.len() <= 16 {
        return fingerprint.to_owned();
    }

    let head: String = chars[..8].iter().collect();
    let tail: String = chars[chars.len() - 8..].iter().collect();
    format!("{head}…{tail}")
}

/// Status of a device given its paired state and optional active session.
#[must_use]
pub fn resolve_status(
    device: &PairedDevice,
    active_session: Option<&ActiveSession>,
) -> TrustedDeviceStatus {
    if device.is_revoked {
        return TrustedDeviceStatus::Revoked;
    }
    if active_session.is_some() {
        TrustedDeviceStatus::Connected
    } else {
        TrustedDeviceStatus::Authorized
    }
}

/// Builds the sorted trusted device list.
///
/// Ordering mirrors the reference: connected first, then non-revoked, then
/// most recently seen.
#[must_use]
pub fn build_view_items(
    devices: &[PairedDevice],
    active_sessions: &[ActiveSession],
    active_controller_session_id: Option<&SessionId>,
) -> Vec<TrustedDeviceViewItem> {
    let mut session_by_fingerprint: Vec<(&str, &ActiveSession)> = Vec::new();
    for session in active_sessions {
        let key = session.peer_fingerprint().as_str();
        if !session_by_fingerprint
            .iter()
            .any(|(existing, _)| existing.eq_ignore_ascii_case(key))
        {
            session_by_fingerprint.push((key, session));
        }
    }

    let mut items: Vec<TrustedDeviceViewItem> = devices
        .iter()
        .map(|device| {
            let active_session = session_by_fingerprint
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(device.public_key_fingerprint.as_str()))
                .map(|(_, session)| *session);
            let status = resolve_status(device, active_session);
            let is_active_controller = active_session.is_some_and(|session| {
                active_controller_session_id
                    .is_some_and(|controller| controller == session.session_id())
            });
            TrustedDeviceViewItem {
                device: device.clone(),
                short_fingerprint: format_short_fingerprint(device.public_key_fingerprint.as_str()),
                status,
                active_session_id: active_session.map(|session| session.session_id().clone()),
                is_active_controller,
            }
        })
        .collect();

    items.sort_by(|left, right| {
        let key = |item: &TrustedDeviceViewItem| {
            (
                item.status != TrustedDeviceStatus::Connected,
                item.status == TrustedDeviceStatus::Revoked,
                std::cmp::Reverse(item.device.last_seen_at_ms),
            )
        };
        key(left).cmp(&key(right))
    });
    items
}

/// Orchestrates trusted device administration commands.
pub struct TrustedDeviceManager<S, A, R = NoopInputReleaser> {
    device_store: S,
    session_authority: A,
    input_releaser: R,
}

impl<S, A> TrustedDeviceManager<S, A, NoopInputReleaser> {
    /// Creates a manager without an input adapter.
    pub fn new(device_store: S, session_authority: A) -> Self {
        Self {
            device_store,
            session_authority,
            input_releaser: NoopInputReleaser,
        }
    }
}

impl<S, A, R> TrustedDeviceManager<S, A, R>
where
    S: PairedDeviceStore,
    A: SessionControl,
    R: InjectedInputReleaser,
{
    /// Creates a manager with an input releaser.
    pub fn with_input_releaser(device_store: S, session_authority: A, input_releaser: R) -> Self {
        Self {
            device_store,
            session_authority,
            input_releaser,
        }
    }

    /// Number of paired devices.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the store cannot be read.
    pub fn trusted_device_count(&self) -> Result<usize, StoreError> {
        Ok(self.device_store.get_all_paired_devices()?.len())
    }

    /// Sorted view of every paired device.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the store cannot be read.
    pub fn trusted_devices(&self) -> Result<Vec<TrustedDeviceViewItem>, StoreError> {
        let devices = self.device_store.get_all_paired_devices()?;
        let active_sessions = self.session_authority.active_sessions();
        let controller = self.session_authority.active_controller_session_id();
        Ok(build_view_items(
            &devices,
            &active_sessions,
            controller.as_ref(),
        ))
    }

    /// Revokes a device and terminates its sessions, releasing injected inputs.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the store cannot be written.
    pub fn revoke_device(&self, fingerprint: &DeviceFingerprint) -> Result<(), StoreError> {
        self.device_store.revoke_device(fingerprint)?;
        self.terminate_sessions_and_release_inputs(fingerprint);
        Ok(())
    }

    /// Clears the revoked flag of a device.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the store cannot be written.
    pub fn unrevoke_device(&self, fingerprint: &DeviceFingerprint) -> Result<(), StoreError> {
        self.device_store.unrevoke_device(fingerprint)
    }

    /// Removes a device and terminates its sessions, releasing injected inputs.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the store cannot be written.
    pub fn remove_device(&self, fingerprint: &DeviceFingerprint) -> Result<(), StoreError> {
        self.device_store.remove_device(fingerprint)?;
        self.terminate_sessions_and_release_inputs(fingerprint);
        Ok(())
    }

    /// Updates alias and permissions, applying them to live sessions.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the store cannot be written.
    pub fn update_device_settings(
        &self,
        fingerprint: &DeviceFingerprint,
        alias: Option<&str>,
        permissions: DevicePermissions,
    ) -> Result<(), StoreError> {
        self.device_store
            .update_device_settings(fingerprint, alias, &permissions)?;
        self.session_authority
            .update_device_permissions(fingerprint, permissions);
        if !permissions.allow_remote_control {
            self.input_releaser.release_injected_inputs();
        }
        Ok(())
    }

    /// Revokes remote control for every session of a device.
    pub fn revoke_remote_control_for_device(&self, fingerprint: &DeviceFingerprint) {
        if fingerprint.is_empty() {
            return;
        }
        for session in self.session_authority.active_sessions() {
            if session
                .peer_fingerprint()
                .as_str()
                .eq_ignore_ascii_case(fingerprint.as_str())
            {
                self.session_authority.revoke_control(session.session_id());
            }
        }
        self.input_releaser.release_injected_inputs();
    }

    /// Terminates everything and clears the store.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the store cannot be written.
    pub fn revoke_all_devices(&self) -> Result<(), StoreError> {
        self.session_authority.terminate_all_sessions();
        self.input_releaser.release_injected_inputs();
        self.device_store.clear_all_devices()
    }

    fn terminate_sessions_and_release_inputs(&self, fingerprint: &DeviceFingerprint) {
        self.session_authority
            .terminate_sessions_for_device(fingerprint);
        self.input_releaser.release_injected_inputs();
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use device_trust_domain::session::RemoteControlState;
    use shared_kernel::ids::DeviceName;

    use super::*;
    use crate::memory_store::MemoryPairedDeviceStore;

    fn device(fingerprint: &str, revoked: bool, last_seen_at_ms: i64) -> PairedDevice {
        let mut device = PairedDevice::new(
            format!("dev-{fingerprint}"),
            DeviceName::new("Laptop"),
            DeviceFingerprint::new(fingerprint),
            last_seen_at_ms,
        );
        device.is_revoked = revoked;
        device.last_seen_at_ms = last_seen_at_ms;
        device
    }

    #[test]
    fn short_fingerprint_matches_reference_rules() {
        assert_eq!(format_short_fingerprint(""), "Desconocida");
        assert_eq!(format_short_fingerprint("   "), "Desconocida");
        assert_eq!(format_short_fingerprint("SHA256:1234"), "SHA256:1234");
        assert_eq!(
            format_short_fingerprint("SHA256:112233445566778899AABBCCDDEEFF00"),
            "11223344…DDEEFF00"
        );
        assert_eq!(
            format_short_fingerprint("sha256:112233445566778899"),
            "11223344…66778899"
        );
    }

    #[test]
    fn status_resolution() {
        let authorized = device("SHA256:AA", false, 1);
        assert_eq!(
            resolve_status(&authorized, None),
            TrustedDeviceStatus::Authorized
        );
        let revoked = device("SHA256:AA", true, 1);
        assert_eq!(resolve_status(&revoked, None), TrustedDeviceStatus::Revoked);
    }

    #[test]
    fn view_items_are_sorted_connected_then_non_revoked_then_recent() {
        let devices = vec![
            device("SHA256:01", false, 10),
            device("SHA256:02", true, 99),
            device("SHA256:03", false, 50),
        ];
        let items = build_view_items(&devices, &[], None);
        let order: Vec<&str> = items
            .iter()
            .map(|item| item.device.public_key_fingerprint.as_str())
            .collect();
        assert_eq!(order, ["SHA256:03", "SHA256:01", "SHA256:02"]);
    }

    #[test]
    fn connected_device_comes_first() {
        let devices = vec![
            device("SHA256:01", false, 10),
            device("SHA256:02", false, 20),
        ];
        let session = ActiveSession::new(
            SessionId::new("s-1"),
            DeviceFingerprint::new("SHA256:02"),
            DeviceName::new("Laptop"),
            device_trust_domain::session::SessionLifetime::new(1, 999_999),
        );
        let items = build_view_items(&devices, &[session], None);
        assert_eq!(items[0].device.public_key_fingerprint.as_str(), "SHA256:02");
        assert_eq!(items[0].status, TrustedDeviceStatus::Connected);
    }

    #[test]
    fn active_controller_is_flagged() {
        let devices = vec![device("SHA256:01", false, 10)];
        let mut session = ActiveSession::new(
            SessionId::new("s-1"),
            DeviceFingerprint::new("SHA256:01"),
            DeviceName::new("Laptop"),
            device_trust_domain::session::SessionLifetime::new(1, 999_999),
        );
        session.grant_control();
        assert_eq!(session.control_state(), RemoteControlState::Granted);
        let items = build_view_items(&devices, &[session], Some(&SessionId::new("s-1")));
        assert!(items[0].is_active_controller);
    }

    struct FakeSessionControl {
        terminated: Mutex<Vec<DeviceFingerprint>>,
        revoked: Mutex<Vec<SessionId>>,
        permissions_updates: AtomicUsize,
    }

    impl FakeSessionControl {
        fn new() -> Self {
            Self {
                terminated: Mutex::new(Vec::new()),
                revoked: Mutex::new(Vec::new()),
                permissions_updates: AtomicUsize::new(0),
            }
        }
    }

    impl SessionControl for FakeSessionControl {
        fn active_sessions(&self) -> Vec<ActiveSession> {
            Vec::new()
        }

        fn active_controller_session_id(&self) -> Option<SessionId> {
            None
        }

        fn update_device_permissions(
            &self,
            _fingerprint: &DeviceFingerprint,
            _permissions: DevicePermissions,
        ) {
            self.permissions_updates.fetch_add(1, Ordering::SeqCst);
        }

        fn revoke_control(&self, session_id: &SessionId) {
            self.revoked.lock().unwrap().push(session_id.clone());
        }

        fn terminate_sessions_for_device(&self, fingerprint: &DeviceFingerprint) {
            self.terminated.lock().unwrap().push(fingerprint.clone());
        }

        fn terminate_all_sessions(&self) {}
    }

    #[test]
    fn revoking_a_device_terminates_its_sessions() {
        let store = MemoryPairedDeviceStore::new();
        store.insert(device("SHA256:01", false, 10));
        let control = FakeSessionControl::new();

        let manager = TrustedDeviceManager::new(store, control);
        manager
            .revoke_device(&DeviceFingerprint::new("SHA256:01"))
            .unwrap();

        assert_eq!(
            manager
                .session_authority
                .terminated
                .lock()
                .unwrap()
                .as_slice(),
            &[DeviceFingerprint::new("SHA256:01")]
        );
    }

    #[test]
    fn updating_permissions_applies_them_to_sessions() {
        let store = MemoryPairedDeviceStore::new();
        store.insert(device("SHA256:01", false, 10));
        let control = FakeSessionControl::new();
        let manager = TrustedDeviceManager::new(store, control);

        manager
            .update_device_settings(
                &DeviceFingerprint::new("SHA256:01"),
                Some("Studio"),
                DevicePermissions::default(),
            )
            .unwrap();

        assert_eq!(
            manager
                .session_authority
                .permissions_updates
                .load(Ordering::SeqCst),
            1
        );
        let devices = manager.device_store.get_all_paired_devices().unwrap();
        assert_eq!(devices[0].alias.as_deref(), Some("Studio"));
    }

    #[test]
    fn revoke_all_clears_the_store() {
        let store = MemoryPairedDeviceStore::new();
        store.insert(device("SHA256:01", false, 10));
        let manager = TrustedDeviceManager::new(store, FakeSessionControl::new());
        manager.revoke_all_devices().unwrap();
        assert_eq!(manager.trusted_device_count().unwrap(), 0);
    }
}
