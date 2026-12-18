//! Session authority.
//!
//! Port of `LanScreenShare.Core.Security.SessionAuthority`. It owns the live
//! sessions, the single-use channel attachment tokens, the remote-control
//! lease and the pairing rate limiter.
//!
//! Differences from the reference implementation, all intentional:
//!
//! - .NET events become the [`SessionObserver`] port, invoked after the
//!   internal lock is released so observers can never deadlock the authority.
//! - `GetSession` returns a snapshot instead of the mutable live object; the
//!   authority's internal state is the single source of truth.
//! - Exceptions for expected outcomes become typed `Result`s.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use device_trust_domain::permissions::DevicePermissions;
use device_trust_domain::session::{ActiveSession, RemoteControlState, SessionState};
use device_trust_domain::token::{
    AttachmentStatus, ChannelAttachmentRequest, ChannelAttachmentToken,
};
use shared_kernel::channel::ChannelType;
use shared_kernel::clock::Clock;
use shared_kernel::ids::{
    AttachmentTokenId, ClientIpAddress, DeviceFingerprint, DeviceName, SessionId,
};

use crate::ports::{
    PairedDeviceStore, SessionObserver, SessionPermissionsChanged, StoreError, TokenSource,
};

/// Default session lifetime: 12 hours.
const DEFAULT_SESSION_TTL_MS: i64 = 12 * 60 * 60 * 1_000;
/// Default channel token lifetime: 24 hours.
const DEFAULT_TOKEN_TTL_MS: i64 = 24 * 60 * 60 * 1_000;
/// Pairing failure window.
const PAIRING_WINDOW_MS: i64 = 10 * 60 * 1_000;
/// Failures allowed per window before an address is blocked.
const PAIRING_MAX_FAILURES: u32 = 3;

/// Why a session could not be created.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionCreateError {
    /// The peer fingerprint was empty.
    EmptyPeerFingerprint,
    /// The peer is not paired.
    DeviceNotPaired,
    /// The peer was revoked.
    DeviceRevoked,
    /// The trust store failed.
    Store(StoreError),
}

impl std::fmt::Display for SessionCreateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyPeerFingerprint => f.write_str("peer fingerprint cannot be empty"),
            Self::DeviceNotPaired => f.write_str("el dispositivo no está emparejado"),
            Self::DeviceRevoked => f.write_str("el dispositivo ha sido revocado"),
            Self::Store(error) => write!(f, "trust store error: {error}"),
        }
    }
}

impl std::error::Error for SessionCreateError {}

/// Why a channel token could not be issued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueTokenError {
    /// No session with that id.
    SessionNotFound,
    /// The session exists but is not active.
    SessionInactive,
}

impl std::fmt::Display for IssueTokenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SessionNotFound => f.write_str("session not found"),
            Self::SessionInactive => f.write_str("session is not active"),
        }
    }
}

impl std::error::Error for IssueTokenError {}

#[derive(Clone, Debug)]
struct PairingRateLimit {
    failures: u32,
    window_start_ms: i64,
}

/// Everything guarded by the authority's lock.
#[derive(Default)]
struct Inner {
    sessions: HashMap<SessionId, ActiveSession>,
    attachment_tokens: HashMap<AttachmentTokenId, ChannelAttachmentToken>,
    pairing_rate_limits: HashMap<ClientIpAddress, PairingRateLimit>,
    active_controller_session_id: Option<SessionId>,
}

/// Events produced while holding the lock and dispatched after releasing it.
enum AuthorityEvent {
    SessionTerminated(SessionId),
    PermissionsChanged(SessionPermissionsChanged),
}

/// Central authority for session and channel-token lifecycle.
pub struct SessionAuthority<S, C, T, O = crate::ports::NoopObserver> {
    inner: Mutex<Inner>,
    device_store: S,
    clock: C,
    token_source: T,
    observer: O,
}

impl<S, C, T, O> SessionAuthority<S, C, T, O>
where
    S: PairedDeviceStore,
    C: Clock,
    T: TokenSource,
    O: SessionObserver,
{
    /// Creates an authority with its adapters.
    pub fn new(device_store: S, clock: C, token_source: T, observer: O) -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            device_store,
            clock,
            token_source,
            observer,
        }
    }

    /// Creates a session without checking the trust store.
    ///
    /// # Errors
    ///
    /// Returns [`SessionCreateError::EmptyPeerFingerprint`] for an empty
    /// fingerprint.
    pub fn create_session(
        &self,
        peer_fingerprint: DeviceFingerprint,
        peer_name: DeviceName,
        ttl: Option<Duration>,
    ) -> Result<ActiveSession, SessionCreateError> {
        if peer_fingerprint.is_empty() {
            return Err(SessionCreateError::EmptyPeerFingerprint);
        }

        let now = self.clock.now_ms();
        let session_id = self.token_source.next_session_id();
        let mut session = ActiveSession::new(
            session_id.clone(),
            peer_fingerprint,
            peer_name,
            now.saturating_add(ttl_ms(ttl, DEFAULT_SESSION_TTL_MS)),
            now,
        );
        session.activate();

        self.lock().sessions.insert(session_id, session.clone());
        Ok(session)
    }

    /// Creates a session only if the peer is paired and not revoked, and
    /// applies its persisted permissions.
    ///
    /// # Errors
    ///
    /// Returns the matching [`SessionCreateError`] when the peer is unknown,
    /// revoked, empty, or the store fails.
    pub fn try_create_session(
        &self,
        peer_fingerprint: DeviceFingerprint,
        peer_name: DeviceName,
        ttl: Option<Duration>,
    ) -> Result<ActiveSession, SessionCreateError> {
        if peer_fingerprint.is_empty() {
            return Err(SessionCreateError::EmptyPeerFingerprint);
        }

        let paired_device = self
            .device_store
            .get_paired_device(&peer_fingerprint)
            .map_err(SessionCreateError::Store)?;
        let Some(paired_device) = paired_device else {
            return Err(SessionCreateError::DeviceNotPaired);
        };
        if paired_device.is_revoked {
            return Err(SessionCreateError::DeviceRevoked);
        }

        let effective_name = if peer_name.is_empty() {
            DeviceName::new(paired_device.display_name())
        } else {
            peer_name
        };

        let mut session = self.create_session(peer_fingerprint, effective_name, ttl)?;
        session.apply_permissions(paired_device.effective_permissions());

        self.lock()
            .sessions
            .insert(session.session_id().clone(), session.clone());
        Ok(session)
    }

    /// Looks a session up, terminating it first if it expired.
    #[must_use]
    pub fn get_session(&self, session_id: &SessionId) -> Option<ActiveSession> {
        if session_id.is_empty() {
            return None;
        }

        let (result, events) = {
            let mut inner = self.lock();
            let now = self.clock.now_ms();
            if inner
                .sessions
                .get(session_id)
                .is_some_and(|session| session.is_expired(now))
            {
                let events = Self::terminate_locked(&mut inner, session_id);
                (None, events)
            } else {
                (inner.sessions.get(session_id).cloned(), Vec::new())
            }
        };
        self.dispatch(events);
        result
    }

    /// Active, non-expired sessions.
    #[must_use]
    pub fn active_sessions(&self) -> Vec<ActiveSession> {
        self.prune_expired();

        let inner = self.lock();
        let mut sessions: Vec<ActiveSession> = inner
            .sessions
            .values()
            .filter(|session| session.state() == SessionState::Active)
            .cloned()
            .collect();
        sessions.sort_by(|left, right| {
            left.created_at_ms()
                .cmp(&right.created_at_ms())
                .then_with(|| left.session_id().as_str().cmp(right.session_id().as_str()))
        });
        sessions
    }

    /// Issues a single-use token for one channel of an active session.
    ///
    /// # Errors
    ///
    /// Returns [`IssueTokenError`] when the session does not exist or is not
    /// active.
    pub fn issue_channel_token(
        &self,
        session_id: &SessionId,
        channel: ChannelType,
        valid_for: Option<Duration>,
    ) -> Result<ChannelAttachmentToken, IssueTokenError> {
        let (result, events) = {
            let mut inner = self.lock();
            let now = self.clock.now_ms();

            let mut events = Vec::new();
            if inner
                .sessions
                .get(session_id)
                .is_some_and(|session| session.is_expired(now))
            {
                events = Self::terminate_locked(&mut inner, session_id);
            }

            let session_info = inner
                .sessions
                .get(session_id)
                .map(|session| (session.state(), session.peer_fingerprint().clone()));

            let result = match session_info {
                Some((SessionState::Active, peer_fingerprint)) => {
                    let token_id = self.token_source.next_token_id();
                    let token = ChannelAttachmentToken {
                        token_id: token_id.clone(),
                        session_id: session_id.clone(),
                        peer_fingerprint,
                        allowed_channel: channel,
                        expires_at_ms: now.saturating_add(ttl_ms(valid_for, DEFAULT_TOKEN_TTL_MS)),
                    };
                    inner.attachment_tokens.insert(token_id, token.clone());
                    Ok(token)
                }
                Some(_) => Err(IssueTokenError::SessionInactive),
                None => Err(IssueTokenError::SessionNotFound),
            };
            (result, events)
        };
        self.dispatch(events);
        result
    }

    /// Tries to attach a channel using a single-use token.
    pub fn try_attach_channel(&self, request: &ChannelAttachmentRequest) -> AttachmentStatus {
        let (status, events) = {
            let mut inner = self.lock();
            let now = self.clock.now_ms();

            if inner
                .sessions
                .get(&request.session_id)
                .is_some_and(|session| session.is_expired(now))
            {
                let events = Self::terminate_locked(&mut inner, &request.session_id);
                (AttachmentStatus::SessionNotFound, events)
            } else {
                let session_is_active = inner
                    .sessions
                    .get(&request.session_id)
                    .is_some_and(|session| session.state() == SessionState::Active);

                if session_is_active {
                    let token = inner.attachment_tokens.get(&request.token_id).cloned();
                    match token {
                        None => (AttachmentStatus::TokenNotFound, Vec::new()),
                        Some(token)
                            if token.session_id != request.session_id
                                || token.peer_fingerprint != request.peer_fingerprint =>
                        {
                            (AttachmentStatus::TokenBindingMismatch, Vec::new())
                        }
                        Some(token) if token.allowed_channel != request.channel => {
                            // Preserve the token: a mismatched channel must not
                            // let a peer invalidate it.
                            (AttachmentStatus::ChannelMismatch, Vec::new())
                        }
                        Some(token) if now > token.expires_at_ms => {
                            inner.attachment_tokens.remove(&request.token_id);
                            (AttachmentStatus::TokenExpired, Vec::new())
                        }
                        Some(_) => {
                            // Atomic consumption: only the first success wins.
                            if inner.attachment_tokens.remove(&request.token_id).is_none() {
                                (AttachmentStatus::TokenAlreadyConsumed, Vec::new())
                            } else {
                                if let Some(session) = inner.sessions.get_mut(&request.session_id) {
                                    session.attach_channel(request.channel);
                                }
                                (AttachmentStatus::Success, Vec::new())
                            }
                        }
                    }
                } else {
                    (AttachmentStatus::SessionNotFound, Vec::new())
                }
            }
        };
        self.dispatch(events);
        status
    }

    /// Requests the remote-control lease for a session.
    pub fn request_remote_control(&self, session_id: &SessionId) -> RemoteControlState {
        let (state, events) = {
            let mut inner = self.lock();
            let now = self.clock.now_ms();
            let mut events = Vec::new();

            // 1. Conflict check: another session may hold the lease.
            let existing = inner
                .active_controller_session_id
                .clone()
                .filter(|id| id != session_id);
            if let Some(existing_id) = existing {
                if inner
                    .sessions
                    .get(&existing_id)
                    .is_some_and(|session| session.is_expired(now))
                {
                    events.extend(Self::terminate_locked(&mut inner, &existing_id));
                }
                let still_granted = inner.sessions.get(&existing_id).is_some_and(|session| {
                    session.state() == SessionState::Active
                        && session.control_state() == RemoteControlState::Granted
                });
                if still_granted {
                    (RemoteControlState::DeniedConflict, events)
                } else {
                    inner.active_controller_session_id = None;
                    (
                        Self::request_control_locked(&mut inner, session_id, now),
                        events,
                    )
                }
            } else {
                (
                    Self::request_control_locked(&mut inner, session_id, now),
                    events,
                )
            }
        };
        self.dispatch(events);
        state
    }

    fn request_control_locked(
        inner: &mut Inner,
        session_id: &SessionId,
        now: i64,
    ) -> RemoteControlState {
        if inner
            .sessions
            .get(session_id)
            .is_some_and(|session| session.is_expired(now))
        {
            // Mirror GetSession: an expired session is invisible.
            return RemoteControlState::Disabled;
        }

        let Some(session) = inner.sessions.get_mut(session_id) else {
            return RemoteControlState::Disabled;
        };
        if session.state() != SessionState::Active {
            return RemoteControlState::Disabled;
        }
        if !session.effective_permissions().allow_remote_control {
            return RemoteControlState::Revoked;
        }

        session.grant_control();
        inner.active_controller_session_id = Some(session_id.clone());
        RemoteControlState::Granted
    }

    /// Releases the remote-control lease.
    pub fn release_remote_control(&self, session_id: &SessionId) {
        Self::set_control_state_locked(&mut self.lock(), session_id, RemoteControlState::Disabled);
    }

    /// Revokes the remote-control lease and notifies observers.
    pub fn revoke_control(&self, session_id: &SessionId) {
        let event = {
            let mut inner = self.lock();
            let session =
                Self::set_control_state_locked(&mut inner, session_id, RemoteControlState::Revoked);
            session.map(|session| SessionPermissionsChanged {
                session_id: session.session_id().clone(),
                peer_fingerprint: session.peer_fingerprint().clone(),
                permissions: session.effective_permissions(),
            })
        };
        if let Some(event) = event {
            self.observer.permissions_changed(&event);
        }
    }

    /// Session currently holding the remote-control lease.
    #[must_use]
    pub fn active_controller_session_id(&self) -> Option<SessionId> {
        self.lock().active_controller_session_id.clone()
    }

    /// Closes a session (same as [`Self::terminate_session`]).
    pub fn close_session(&self, session_id: &SessionId) {
        self.terminate_session(session_id);
    }

    /// Terminates a session, purges its tokens and revokes its control.
    pub fn terminate_session(&self, session_id: &SessionId) {
        let events = {
            let mut inner = self.lock();
            Self::terminate_locked(&mut inner, session_id)
        };
        self.dispatch(events);
    }

    /// Terminates every session of a device (fingerprint compared
    /// case-insensitively, like the reference).
    pub fn terminate_sessions_for_device(&self, fingerprint: &DeviceFingerprint) {
        if fingerprint.is_empty() {
            return;
        }
        let ids: Vec<SessionId> = {
            let inner = self.lock();
            inner
                .sessions
                .values()
                .filter(|session| {
                    session
                        .peer_fingerprint()
                        .as_str()
                        .eq_ignore_ascii_case(fingerprint.as_str())
                })
                .map(|session| session.session_id().clone())
                .collect()
        };
        for id in ids {
            self.terminate_session(&id);
        }
    }

    /// Terminates every session.
    pub fn terminate_all_sessions(&self) {
        let ids: Vec<SessionId> = {
            let inner = self.lock();
            inner.sessions.keys().cloned().collect()
        };
        for id in ids {
            self.terminate_session(&id);
        }
    }

    /// Applies new permissions to every session of a device.
    pub fn update_device_permissions(
        &self,
        fingerprint: &DeviceFingerprint,
        permissions: DevicePermissions,
    ) {
        if fingerprint.is_empty() {
            return;
        }

        let events = {
            let mut inner = self.lock();
            let ids: Vec<SessionId> = inner
                .sessions
                .values()
                .filter(|session| {
                    session
                        .peer_fingerprint()
                        .as_str()
                        .eq_ignore_ascii_case(fingerprint.as_str())
                })
                .map(|session| session.session_id().clone())
                .collect();

            let mut events = Vec::new();
            for id in ids {
                let Some(session) = inner.sessions.get_mut(&id) else {
                    continue;
                };
                session.apply_permissions(permissions);
                let target = if !permissions.allow_remote_control {
                    Some(RemoteControlState::Revoked)
                } else if session.control_state() == RemoteControlState::Revoked {
                    Some(RemoteControlState::Disabled)
                } else {
                    None
                };
                if let Some(target) = target {
                    Self::set_control_state_locked(&mut inner, &id, target);
                }
                if let Some(session) = inner.sessions.get(&id) {
                    events.push(AuthorityEvent::PermissionsChanged(
                        SessionPermissionsChanged {
                            session_id: session.session_id().clone(),
                            peer_fingerprint: session.peer_fingerprint().clone(),
                            permissions: session.effective_permissions(),
                        },
                    ));
                }
            }
            events
        };
        self.dispatch(events);
    }

    /// Removes expired tokens and terminates expired sessions.
    pub fn prune_expired(&self) {
        let events = {
            let mut inner = self.lock();
            let now = self.clock.now_ms();

            inner
                .attachment_tokens
                .retain(|_, token| now <= token.expires_at_ms);

            let expired: Vec<SessionId> = inner
                .sessions
                .values()
                .filter(|session| session.is_expired(now))
                .map(|session| session.session_id().clone())
                .collect();

            let mut events = Vec::new();
            for id in expired {
                events.extend(Self::terminate_locked(&mut inner, &id));
            }
            events
        };
        self.dispatch(events);
    }

    /// Whether pairing attempts from an address are blocked.
    #[must_use]
    pub fn is_pairing_blocked(&self, ip_address: &ClientIpAddress) -> bool {
        if ip_address.is_empty() {
            return false;
        }
        let mut inner = self.lock();
        let now = self.clock.now_ms();
        if let Some(record) = inner.pairing_rate_limits.get(ip_address) {
            if now - record.window_start_ms > PAIRING_WINDOW_MS {
                inner.pairing_rate_limits.remove(ip_address);
                return false;
            }
            return record.failures >= PAIRING_MAX_FAILURES;
        }
        false
    }

    /// Records the outcome of a pairing attempt.
    pub fn record_pairing_attempt(&self, ip_address: &ClientIpAddress, success: bool) {
        if ip_address.is_empty() {
            return;
        }
        let mut inner = self.lock();
        if success {
            inner.pairing_rate_limits.remove(ip_address);
            return;
        }
        let now = self.clock.now_ms();
        let record = inner
            .pairing_rate_limits
            .entry(ip_address.clone())
            .or_insert(PairingRateLimit {
                failures: 0,
                window_start_ms: now,
            });
        if now - record.window_start_ms > PAIRING_WINDOW_MS {
            *record = PairingRateLimit {
                failures: 1,
                window_start_ms: now,
            };
        } else {
            record.failures += 1;
        }
    }

    fn set_control_state_locked(
        inner: &mut Inner,
        session_id: &SessionId,
        target_state: RemoteControlState,
    ) -> Option<ActiveSession> {
        if inner.active_controller_session_id.as_ref() == Some(session_id) {
            inner.active_controller_session_id = None;
        }
        let session = inner.sessions.get_mut(session_id)?;
        match target_state {
            RemoteControlState::Disabled => session.disable_control(),
            RemoteControlState::Revoked => session.revoke_control(),
            RemoteControlState::Granted => session.grant_control(),
            RemoteControlState::PendingApproval | RemoteControlState::DeniedConflict => {}
        }
        Some(session.clone())
    }

    /// Removes a session, purges its tokens and returns the termination event.
    fn terminate_locked(inner: &mut Inner, session_id: &SessionId) -> Vec<AuthorityEvent> {
        if inner.active_controller_session_id.as_ref() == Some(session_id) {
            inner.active_controller_session_id = None;
        }
        if let Some(mut session) = inner.sessions.remove(session_id) {
            session.terminate();
        }
        inner
            .attachment_tokens
            .retain(|_, token| token.session_id.as_str() != session_id.as_str());

        // The reference always raises the event, even for unknown ids.
        vec![AuthorityEvent::SessionTerminated(session_id.clone())]
    }

    fn dispatch(&self, events: Vec<AuthorityEvent>) {
        for event in events {
            match event {
                AuthorityEvent::SessionTerminated(session_id) => {
                    self.observer.session_terminated(&session_id);
                }
                AuthorityEvent::PermissionsChanged(changed) => {
                    self.observer.permissions_changed(&changed);
                }
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<S, C, T, O> std::fmt::Debug for SessionAuthority<S, C, T, O> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionAuthority").finish_non_exhaustive()
    }
}

fn ttl_ms(ttl: Option<Duration>, default_ms: i64) -> i64 {
    ttl.map_or(default_ms, |duration| {
        i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
    })
}

impl<S, C, T, O> crate::ports::SessionControl for SessionAuthority<S, C, T, O>
where
    S: PairedDeviceStore,
    C: Clock,
    T: TokenSource,
    O: SessionObserver,
{
    fn active_sessions(&self) -> Vec<ActiveSession> {
        Self::active_sessions(self)
    }

    fn active_controller_session_id(&self) -> Option<SessionId> {
        Self::active_controller_session_id(self)
    }

    fn update_device_permissions(
        &self,
        fingerprint: &DeviceFingerprint,
        permissions: DevicePermissions,
    ) {
        Self::update_device_permissions(self, fingerprint, permissions);
    }

    fn revoke_control(&self, session_id: &SessionId) {
        Self::revoke_control(self, session_id);
    }

    fn terminate_sessions_for_device(&self, fingerprint: &DeviceFingerprint) {
        Self::terminate_sessions_for_device(self, fingerprint);
    }

    fn terminate_all_sessions(&self) {
        Self::terminate_all_sessions(self);
    }
}
