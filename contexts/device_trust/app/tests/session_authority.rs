//! Behavioral spec for the session authority port, mirroring
//! `LanScreenShare.Tests/SessionAuthorityTests.cs`.

#![allow(clippy::unwrap_used)] // asserts are clearer with unwrap in tests

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use device_trust_app::ports::{
    NoopObserver, PairedDeviceStore, SessionObserver, SessionPermissionsChanged, StoreError,
    TokenSource,
};
use device_trust_app::session_authority::{SessionAuthority, SessionCreateError};
use device_trust_domain::paired_device::PairedDevice;
use device_trust_domain::session::RemoteControlState;
use device_trust_domain::token::{
    AttachmentStatus, ChannelAttachmentRequest, ChannelAttachmentToken,
};
use shared_kernel::channel::ChannelType;
use shared_kernel::clock::Clock;
use shared_kernel::ids::{
    AttachmentTokenId, ClientIpAddress, DeviceFingerprint, DeviceName, SessionId,
};

const TRUSTED: &str = "SHA256:112233445566778899AABBCCDDEEFF00112233445566778899AABBCCDDEEFF00";
const UNTRUSTED: &str = "SHA256:9999999999999999999999999999999999999999999999999999999999999999";
const SECOND_PEER: &str = "SHA256:2222222222222222222222222222222222222222222222222222222222222222";

#[derive(Default)]
struct InMemoryPairedDeviceStore {
    devices: Mutex<HashMap<DeviceFingerprint, PairedDevice>>,
}

impl InMemoryPairedDeviceStore {
    fn add(&self, device: PairedDevice) {
        self.devices
            .lock()
            .unwrap()
            .insert(device.public_key_fingerprint.clone(), device);
    }
}

impl PairedDeviceStore for InMemoryPairedDeviceStore {
    fn get_paired_device(
        &self,
        fingerprint: &DeviceFingerprint,
    ) -> Result<Option<PairedDevice>, StoreError> {
        Ok(self.devices.lock().unwrap().get(fingerprint).cloned())
    }
}

#[derive(Clone, Default)]
struct FakeClock(std::sync::Arc<AtomicI64>);

impl FakeClock {
    fn starting_at(ms: i64) -> Self {
        Self(std::sync::Arc::new(AtomicI64::new(ms)))
    }

    fn advance(&self, ms: i64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Default)]
struct FakeTokenSource {
    counter: AtomicU64,
}

impl TokenSource for FakeTokenSource {
    fn next_session_id(&self) -> SessionId {
        let value = self.counter.fetch_add(1, Ordering::SeqCst);
        SessionId::new(format!("session-{value:08x}"))
    }

    fn next_token_id(&self) -> AttachmentTokenId {
        let value = self.counter.fetch_add(1, Ordering::SeqCst);
        AttachmentTokenId::new(format!("token-{value:016x}"))
    }
}

#[derive(Clone, Default)]
struct RecordingObserver {
    terminated: Arc<Mutex<Vec<SessionId>>>,
    permissions_changed: Arc<Mutex<Vec<SessionPermissionsChanged>>>,
}

impl SessionObserver for RecordingObserver {
    fn session_terminated(&self, session_id: &SessionId) {
        self.terminated.lock().unwrap().push(session_id.clone());
    }

    fn permissions_changed(&self, event: &SessionPermissionsChanged) {
        self.permissions_changed.lock().unwrap().push(event.clone());
    }
}

struct Fixture {
    authority:
        SessionAuthority<InMemoryPairedDeviceStore, FakeClock, FakeTokenSource, RecordingObserver>,
    clock: FakeClock,
    observer: RecordingObserver,
}

fn fixture() -> Fixture {
    let store = InMemoryPairedDeviceStore::default();
    store.add(PairedDevice::new(
        "dev-1",
        DeviceName::new("Laptop-Trusted"),
        DeviceFingerprint::new(TRUSTED),
        1_000,
    ));
    let clock = FakeClock::starting_at(1_000_000);
    let observer = RecordingObserver::default();
    let authority = SessionAuthority::new(
        store,
        clock.clone(),
        FakeTokenSource::default(),
        observer.clone(),
    );
    Fixture {
        authority,
        clock,
        observer,
    }
}

fn attach_request(
    token: &ChannelAttachmentToken,
    fingerprint: &str,
    channel: ChannelType,
) -> ChannelAttachmentRequest {
    ChannelAttachmentRequest {
        token_id: token.token_id.clone(),
        session_id: token.session_id.clone(),
        peer_fingerprint: DeviceFingerprint::new(fingerprint),
        channel,
    }
}

#[test]
fn untrusted_peer_is_rejected() {
    let fixture = fixture();
    let error = fixture
        .authority
        .try_create_session(
            DeviceFingerprint::new(UNTRUSTED),
            DeviceName::default(),
            None,
        )
        .unwrap_err();
    assert_eq!(error, SessionCreateError::DeviceNotPaired);
}

#[test]
fn empty_fingerprint_is_rejected() {
    let fixture = fixture();
    let error = fixture
        .authority
        .try_create_session(DeviceFingerprint::default(), DeviceName::default(), None)
        .unwrap_err();
    assert_eq!(error, SessionCreateError::EmptyPeerFingerprint);
}

#[test]
fn revoked_peer_is_rejected() {
    let store = InMemoryPairedDeviceStore::default();
    let mut device = PairedDevice::new(
        "dev-revoked",
        DeviceName::new("Old-Laptop"),
        DeviceFingerprint::new(TRUSTED),
        1_000,
    );
    device.is_revoked = true;
    store.add(device);
    let authority = SessionAuthority::new(
        store,
        FakeClock::starting_at(0),
        FakeTokenSource::default(),
        NoopObserver,
    );
    let error = authority
        .try_create_session(DeviceFingerprint::new(TRUSTED), DeviceName::default(), None)
        .unwrap_err();
    assert_eq!(error, SessionCreateError::DeviceRevoked);
}

#[test]
fn trusted_peer_gets_an_active_session() {
    let fixture = fixture();
    let session = fixture
        .authority
        .try_create_session(DeviceFingerprint::new(TRUSTED), DeviceName::default(), None)
        .unwrap();
    assert_eq!(
        session.state(),
        device_trust_domain::session::SessionState::Active
    );
    assert_eq!(session.peer_fingerprint().as_str(), TRUSTED);
    assert!(session.video_authorized());
    assert!(session.audio_authorized());
    assert_eq!(
        session.peer_name().as_str(),
        "Laptop-Trusted",
        "falls back to the paired device display name"
    );
}

#[test]
fn channel_token_attachment_is_atomic_and_single_use() {
    let fixture = fixture();
    let session = fixture
        .authority
        .try_create_session(DeviceFingerprint::new(TRUSTED), DeviceName::default(), None)
        .unwrap();
    let token = fixture
        .authority
        .issue_channel_token(session.session_id(), ChannelType::Audio, None)
        .unwrap();
    assert_eq!(token.allowed_channel, ChannelType::Audio);

    let request = attach_request(&token, TRUSTED, ChannelType::Audio);
    assert_eq!(
        fixture.authority.try_attach_channel(&request),
        AttachmentStatus::Success
    );
    assert_eq!(
        fixture.authority.try_attach_channel(&request),
        AttachmentStatus::TokenNotFound,
        "replayed token cannot attach twice"
    );
}

#[test]
fn channel_mismatch_does_not_consume_token() {
    let fixture = fixture();
    let session = fixture
        .authority
        .try_create_session(DeviceFingerprint::new(TRUSTED), DeviceName::default(), None)
        .unwrap();
    let token = fixture
        .authority
        .issue_channel_token(session.session_id(), ChannelType::Audio, None)
        .unwrap();

    assert_eq!(
        fixture.authority.try_attach_channel(&attach_request(
            &token,
            TRUSTED,
            ChannelType::RemoteControl
        )),
        AttachmentStatus::ChannelMismatch
    );
    assert_eq!(
        fixture
            .authority
            .try_attach_channel(&attach_request(&token, TRUSTED, ChannelType::Audio)),
        AttachmentStatus::Success
    );
}

#[test]
fn token_binding_mismatch_is_rejected() {
    let fixture = fixture();
    let session = fixture
        .authority
        .try_create_session(DeviceFingerprint::new(TRUSTED), DeviceName::default(), None)
        .unwrap();
    let token = fixture
        .authority
        .issue_channel_token(session.session_id(), ChannelType::Video, None)
        .unwrap();

    assert_eq!(
        fixture.authority.try_attach_channel(&attach_request(
            &token,
            UNTRUSTED,
            ChannelType::Video
        )),
        AttachmentStatus::TokenBindingMismatch
    );
}

#[test]
fn expired_token_is_removed_after_first_attempt() {
    let fixture = fixture();
    let session = fixture
        .authority
        .try_create_session(DeviceFingerprint::new(TRUSTED), DeviceName::default(), None)
        .unwrap();
    let token = fixture
        .authority
        .issue_channel_token(
            session.session_id(),
            ChannelType::Video,
            Some(Duration::from_millis(10)),
        )
        .unwrap();

    fixture.clock.advance(11);
    let request = attach_request(&token, TRUSTED, ChannelType::Video);
    assert_eq!(
        fixture.authority.try_attach_channel(&request),
        AttachmentStatus::TokenExpired
    );
    assert_eq!(
        fixture.authority.try_attach_channel(&request),
        AttachmentStatus::TokenNotFound
    );
}

#[test]
fn single_active_controller_is_enforced_with_two_devices() {
    let store = InMemoryPairedDeviceStore::default();
    store.add(PairedDevice::new(
        "dev-1",
        DeviceName::new("Laptop"),
        DeviceFingerprint::new(TRUSTED),
        1_000,
    ));
    store.add(PairedDevice::new(
        "dev-2",
        DeviceName::new("Tablet"),
        DeviceFingerprint::new(SECOND_PEER),
        1_000,
    ));
    let clock = FakeClock::starting_at(1_000_000);
    let authority = SessionAuthority::new(store, clock, FakeTokenSource::default(), NoopObserver);

    let session1 = authority
        .try_create_session(DeviceFingerprint::new(TRUSTED), DeviceName::default(), None)
        .unwrap();
    let session2 = authority
        .try_create_session(
            DeviceFingerprint::new(SECOND_PEER),
            DeviceName::default(),
            None,
        )
        .unwrap();

    assert_eq!(
        authority.request_remote_control(session1.session_id()),
        RemoteControlState::Granted
    );
    assert_eq!(
        authority.active_controller_session_id().as_ref(),
        Some(session1.session_id())
    );

    assert_eq!(
        authority.request_remote_control(session2.session_id()),
        RemoteControlState::DeniedConflict
    );
    assert_eq!(
        authority.active_controller_session_id().as_ref(),
        Some(session1.session_id())
    );

    assert_eq!(
        authority.request_remote_control(session1.session_id()),
        RemoteControlState::Granted
    );

    authority.release_remote_control(session1.session_id());
    assert!(authority.active_controller_session_id().is_none());

    assert_eq!(
        authority.request_remote_control(session2.session_id()),
        RemoteControlState::Granted
    );
    assert_eq!(
        authority.active_controller_session_id().as_ref(),
        Some(session2.session_id())
    );
}

#[test]
fn cascade_termination_purges_tokens_and_revokes_control() {
    let fixture = fixture();
    let session = fixture
        .authority
        .try_create_session(DeviceFingerprint::new(TRUSTED), DeviceName::default(), None)
        .unwrap();
    fixture
        .authority
        .request_remote_control(session.session_id());
    let token = fixture
        .authority
        .issue_channel_token(session.session_id(), ChannelType::RemoteControl, None)
        .unwrap();

    fixture.authority.close_session(session.session_id());

    assert!(
        fixture
            .authority
            .get_session(session.session_id())
            .is_none()
    );
    assert!(fixture.authority.active_controller_session_id().is_none());
    assert_eq!(
        fixture.authority.try_attach_channel(&attach_request(
            &token,
            TRUSTED,
            ChannelType::RemoteControl
        )),
        AttachmentStatus::SessionNotFound
    );
    assert_eq!(
        fixture.observer.terminated.lock().unwrap().as_slice(),
        &[session.session_id().clone()]
    );
}

#[test]
fn provisional_pairing_rate_limiting_blocks_after_three_failures() {
    let fixture = fixture();
    let peer = ClientIpAddress::new("192.168.1.50");
    assert!(!fixture.authority.is_pairing_blocked(&peer));

    fixture.authority.record_pairing_attempt(&peer, false);
    fixture.authority.record_pairing_attempt(&peer, false);
    assert!(!fixture.authority.is_pairing_blocked(&peer));

    fixture.authority.record_pairing_attempt(&peer, false);
    assert!(fixture.authority.is_pairing_blocked(&peer));

    fixture.authority.record_pairing_attempt(&peer, true);
    assert!(!fixture.authority.is_pairing_blocked(&peer));
}

#[test]
fn pairing_rate_limit_window_expires() {
    let fixture = fixture();
    let peer = ClientIpAddress::new("192.168.1.50");
    for _ in 0..3 {
        fixture.authority.record_pairing_attempt(&peer, false);
    }
    assert!(fixture.authority.is_pairing_blocked(&peer));

    fixture.clock.advance(10 * 60 * 1_000 + 1);
    assert!(!fixture.authority.is_pairing_blocked(&peer));
}

#[test]
fn expired_session_is_terminated_on_lookup() {
    let fixture = fixture();
    let session = fixture
        .authority
        .try_create_session(
            DeviceFingerprint::new(TRUSTED),
            DeviceName::default(),
            Some(Duration::from_millis(50)),
        )
        .unwrap();

    fixture.clock.advance(51);
    assert!(
        fixture
            .authority
            .get_session(session.session_id())
            .is_none()
    );
    assert_eq!(
        fixture.observer.terminated.lock().unwrap().as_slice(),
        &[session.session_id().clone()]
    );
}

#[test]
fn updating_device_permissions_revokes_control_and_notifies() {
    let fixture = fixture();
    let session = fixture
        .authority
        .try_create_session(DeviceFingerprint::new(TRUSTED), DeviceName::default(), None)
        .unwrap();
    fixture
        .authority
        .request_remote_control(session.session_id());

    let permissions = device_trust_domain::permissions::DevicePermissions {
        allow_remote_control: false,
        ..device_trust_domain::permissions::DevicePermissions::default()
    };
    fixture
        .authority
        .update_device_permissions(&DeviceFingerprint::new(TRUSTED), permissions);

    let updated = fixture.authority.get_session(session.session_id()).unwrap();
    assert!(!updated.effective_permissions().allow_remote_control);
    assert!(fixture.authority.active_controller_session_id().is_none());
    assert_eq!(
        fixture.observer.permissions_changed.lock().unwrap().len(),
        1
    );
}

#[test]
fn terminating_sessions_for_device_only_affects_that_device() {
    let store = InMemoryPairedDeviceStore::default();
    store.add(PairedDevice::new(
        "dev-1",
        DeviceName::new("Laptop"),
        DeviceFingerprint::new(TRUSTED),
        1_000,
    ));
    store.add(PairedDevice::new(
        "dev-2",
        DeviceName::new("Tablet"),
        DeviceFingerprint::new(SECOND_PEER),
        1_000,
    ));
    let authority = SessionAuthority::new(
        store,
        FakeClock::starting_at(0),
        FakeTokenSource::default(),
        NoopObserver,
    );
    let session1 = authority
        .try_create_session(DeviceFingerprint::new(TRUSTED), DeviceName::default(), None)
        .unwrap();
    let session2 = authority
        .try_create_session(
            DeviceFingerprint::new(SECOND_PEER),
            DeviceName::default(),
            None,
        )
        .unwrap();

    authority.terminate_sessions_for_device(&DeviceFingerprint::new(TRUSTED));

    assert!(authority.get_session(session1.session_id()).is_none());
    assert!(authority.get_session(session2.session_id()).is_some());
}
