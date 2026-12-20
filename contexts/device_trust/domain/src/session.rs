//! Live session entity and its states.

use std::collections::BTreeSet;

use shared_kernel::channel::ChannelType;
use shared_kernel::ids::{DeviceFingerprint, DeviceName, SessionId};

use crate::permissions::{DevicePermissions, EffectiveSessionPermissions};

/// Lifecycle of a session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SessionState {
    /// Pairing handshake in progress.
    #[default]
    ProvisionalPairing,
    /// Peer authenticated, session not yet activated.
    Authenticated,
    /// Session usable by the application.
    Active,
    /// Session revoked, kept for reporting until terminated.
    Revoked,
    /// Session finished.
    Terminated,
}

/// State of the remote-control lease.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RemoteControlState {
    /// Not requested.
    #[default]
    Disabled,
    /// Waiting for the user's approval.
    PendingApproval,
    /// Granted to this session.
    Granted,
    /// Denied because another session holds control.
    DeniedConflict,
    /// Revoked by the host or by a permission change.
    Revoked,
}

/// Creation and expiration timestamps of a session (Unix epoch ms).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionLifetime {
    /// Creation time in Unix epoch milliseconds.
    pub created_at_ms: i64,
    /// Expiration time in Unix epoch milliseconds.
    pub expires_at_ms: i64,
}

impl SessionLifetime {
    /// Builds a lifetime window `[created_at_ms, expires_at_ms]`.
    #[must_use]
    pub const fn new(created_at_ms: i64, expires_at_ms: i64) -> Self {
        Self {
            created_at_ms,
            expires_at_ms,
        }
    }
}

/// A session between the local host and one remote peer.
///
/// Mutations are explicit methods so invariants (a revoked control lease,
/// attached channels) stay in one place instead of being scattered across
/// setters.
#[allow(clippy::struct_excessive_bools)] // per-channel authorization flags are the model
#[derive(Clone, Debug)]
pub struct ActiveSession {
    session_id: SessionId,
    peer_fingerprint: DeviceFingerprint,
    peer_name: DeviceName,
    created_at_ms: i64,
    expires_at_ms: i64,
    state: SessionState,
    video_authorized: bool,
    audio_authorized: bool,
    control_permission_allowed: bool,
    source_switch_authorized: bool,
    clipboard_authorized: bool,
    file_transfer_authorized: bool,
    control_state: RemoteControlState,
    attached_channels: BTreeSet<ChannelType>,
}

impl ActiveSession {
    /// Creates an authenticated session that is not active yet.
    #[must_use]
    pub fn new(
        session_id: SessionId,
        peer_fingerprint: DeviceFingerprint,
        peer_name: DeviceName,
        lifetime: SessionLifetime,
    ) -> Self {
        Self {
            session_id,
            peer_fingerprint,
            peer_name,
            created_at_ms: lifetime.created_at_ms,
            expires_at_ms: lifetime.expires_at_ms,
            state: SessionState::Authenticated,
            video_authorized: false,
            audio_authorized: false,
            control_permission_allowed: true,
            source_switch_authorized: true,
            clipboard_authorized: true,
            file_transfer_authorized: true,
            control_state: RemoteControlState::Disabled,
            attached_channels: BTreeSet::new(),
        }
    }

    /// Marks the session active and enables the base media channels.
    pub fn activate(&mut self) {
        self.state = SessionState::Active;
        self.video_authorized = true;
        self.audio_authorized = true;
    }

    /// Applies persisted device permissions to the session.
    pub fn apply_permissions(&mut self, permissions: DevicePermissions) {
        self.control_permission_allowed = permissions.allow_remote_control;
        self.source_switch_authorized = permissions.allow_source_switch;
        self.clipboard_authorized = permissions.allow_clipboard_sync;
        self.file_transfer_authorized = permissions.allow_file_transfer;
    }

    /// Permissions the session currently holds.
    #[must_use]
    pub fn effective_permissions(&self) -> EffectiveSessionPermissions {
        EffectiveSessionPermissions {
            allow_remote_control: self.control_permission_allowed
                && self.control_state != RemoteControlState::Revoked,
            allow_source_switch: self.source_switch_authorized,
            allow_file_transfer: self.file_transfer_authorized,
            allow_clipboard_sync: self.clipboard_authorized,
        }
    }

    /// Records that a channel was attached.
    pub fn attach_channel(&mut self, channel: ChannelType) {
        self.attached_channels.insert(channel);
    }

    /// Session id.
    #[must_use]
    pub fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    /// Peer certificate fingerprint.
    #[must_use]
    pub fn peer_fingerprint(&self) -> &DeviceFingerprint {
        &self.peer_fingerprint
    }

    /// Peer display name.
    #[must_use]
    pub fn peer_name(&self) -> &DeviceName {
        &self.peer_name
    }

    /// Creation time, Unix epoch milliseconds.
    #[must_use]
    pub fn created_at_ms(&self) -> i64 {
        self.created_at_ms
    }

    /// Expiry time, Unix epoch milliseconds.
    #[must_use]
    pub fn expires_at_ms(&self) -> i64 {
        self.expires_at_ms
    }

    /// Lifecycle state.
    #[must_use]
    pub fn state(&self) -> SessionState {
        self.state
    }

    /// Whether screen video is authorized.
    #[must_use]
    pub fn video_authorized(&self) -> bool {
        self.video_authorized
    }

    /// Whether audio is authorized.
    #[must_use]
    pub fn audio_authorized(&self) -> bool {
        self.audio_authorized
    }

    /// Remote-control lease state.
    #[must_use]
    pub fn control_state(&self) -> RemoteControlState {
        self.control_state
    }

    /// Channels attached so far.
    #[must_use]
    pub fn attached_channels(&self) -> &BTreeSet<ChannelType> {
        &self.attached_channels
    }

    /// Whether the session expired at `now_ms`.
    #[must_use]
    pub fn is_expired(&self, now_ms: i64) -> bool {
        now_ms > self.expires_at_ms
    }

    /// Marks the session terminated and revokes control.
    pub fn terminate(&mut self) {
        self.state = SessionState::Terminated;
        self.control_state = RemoteControlState::Revoked;
    }

    /// Grants the remote-control lease.
    pub fn grant_control(&mut self) {
        self.control_state = RemoteControlState::Granted;
    }

    /// Releases the remote-control lease.
    pub fn disable_control(&mut self) {
        self.control_state = RemoteControlState::Disabled;
    }

    /// Revokes the remote-control lease.
    pub fn revoke_control(&mut self) {
        self.control_state = RemoteControlState::Revoked;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> ActiveSession {
        ActiveSession::new(
            SessionId::new("s-1"),
            DeviceFingerprint::new("SHA256:AA"),
            DeviceName::new("Laptop"),
            SessionLifetime::new(1_000, 2_000),
        )
    }

    #[test]
    fn new_session_is_authenticated_and_not_expired_before_ttl() {
        let session = session();
        assert_eq!(session.state(), SessionState::Authenticated);
        assert_eq!(session.control_state(), RemoteControlState::Disabled);
        assert!(!session.is_expired(1_500));
        assert!(session.is_expired(2_001));
    }

    #[test]
    fn activation_enables_video_and_audio() {
        let mut session = session();
        session.activate();
        assert_eq!(session.state(), SessionState::Active);
        assert!(session.video_authorized());
        assert!(session.audio_authorized());
    }

    #[test]
    fn revoked_control_removes_remote_control_permission() {
        let mut session = session();
        assert!(session.effective_permissions().allow_remote_control);
        session.revoke_control();
        assert!(!session.effective_permissions().allow_remote_control);
    }

    #[test]
    fn attached_channels_are_unique() {
        let mut session = session();
        session.attach_channel(ChannelType::Audio);
        session.attach_channel(ChannelType::Audio);
        session.attach_channel(ChannelType::Video);
        assert_eq!(session.attached_channels().len(), 2);
    }
}
