//! Projection invitations: short-lived, single-use tokens that authorise a
//! receiver to claim a projection.
//!
//! Port of `ProjectionInvitationToken` and `ProjectionInvitationStore` from
//! `LanScreenShare.Core.Display.VirtualDisplayNetworkModels`. The reference
//! returns a result record with Spanish UI strings; this port returns typed
//! errors and leaves the text to the presentation layer.
//!
//! Security notes preserved from the reference:
//! - tokens are 256-bit random ids;
//! - a token is consumed by the first claim attempt, even if the attempt then
//!   fails on expiry or fingerprint mismatch (no retry oracle);
//! - the receiver fingerprint must match the invitation target.

use std::collections::HashMap;
use std::time::Duration;

use shared_kernel::clock::{Clock, SystemClock};

use crate::mode::{VirtualDisplayMode, VirtualDisplayModeValidator};

/// Token id length in bytes (256 bits).
pub const TOKEN_BYTE_LENGTH: usize = 32;
/// Default invitation lifetime.
pub const DEFAULT_TTL_MS: i64 = 15_000;

/// Source of unpredictable invitation identifiers.
pub trait InvitationIdSource: Send + Sync {
    /// New 32-byte token id in lowercase hex.
    fn next_token_id(&self) -> String;
    /// New session id in GUID `D` form.
    fn next_session_id(&self) -> String;
}

/// An issued projection invitation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectionInvitationToken {
    /// Token identifier (hex).
    pub token_id: String,
    /// Session created for the projection.
    pub session_id: String,
    /// Fingerprint of the intended receiver.
    pub target_fingerprint: String,
    /// Mode negotiated for the projection.
    pub negotiated_mode: VirtualDisplayMode,
    /// Host video port.
    pub host_stream_port: i32,
    /// Host control port.
    pub host_control_port: i32,
    /// Expiry, Unix epoch milliseconds.
    pub expires_at_ms: i64,
}

impl ProjectionInvitationToken {
    /// Whether the invitation expired at `now_ms`.
    #[must_use]
    pub fn is_expired(&self, now_ms: i64) -> bool {
        now_ms > self.expires_at_ms
    }
}

/// Request to issue an invitation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectionInvitationRequest {
    /// Fingerprint of the intended receiver.
    pub target_fingerprint: String,
    /// Mode negotiated for the projection.
    pub negotiated_mode: VirtualDisplayMode,
    /// Host video port.
    pub host_stream_port: i32,
    /// Host control port.
    pub host_control_port: i32,
    /// Optional lifetime override.
    pub ttl: Option<Duration>,
}

/// Why an invitation could not be issued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvitationIssueError {
    /// The target fingerprint is empty.
    EmptyTargetFingerprint,
    /// The negotiated mode is outside the supported limits.
    UnsupportedMode,
    /// The TTL is not positive.
    NonPositiveTtl,
}

/// Why a claim was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvitationConsumeError {
    /// Token id or presenter fingerprint missing.
    MissingInput,
    /// Unknown or already consumed token.
    UnknownOrConsumed,
    /// The invitation expired.
    Expired,
    /// The presenter certificate does not match the invitation.
    FingerprintMismatch,
}

/// In-memory invitation store.
pub struct ProjectionInvitationStore<I: InvitationIdSource, C: Clock = SystemClock> {
    invitations: HashMap<String, ProjectionInvitationToken>,
    ids: I,
    clock: C,
}

impl<I: InvitationIdSource> ProjectionInvitationStore<I, SystemClock> {
    /// Creates a store with the system clock.
    pub fn new(ids: I) -> Self {
        Self::with_clock(ids, SystemClock)
    }
}

impl<I: InvitationIdSource, C: Clock> ProjectionInvitationStore<I, C> {
    /// Creates a store with an injected clock.
    pub fn with_clock(ids: I, clock: C) -> Self {
        Self {
            invitations: HashMap::new(),
            ids,
            clock,
        }
    }

    /// Issues and stores an invitation.
    ///
    /// # Errors
    ///
    /// Returns [`InvitationIssueError`] for an empty target, an unsupported
    /// mode or a non-positive TTL.
    pub fn issue(
        &mut self,
        request: &ProjectionInvitationRequest,
    ) -> Result<ProjectionInvitationToken, InvitationIssueError> {
        if request.target_fingerprint.trim().is_empty() {
            return Err(InvitationIssueError::EmptyTargetFingerprint);
        }
        if !VirtualDisplayModeValidator::is_supported(&request.negotiated_mode) {
            return Err(InvitationIssueError::UnsupportedMode);
        }

        let ttl_ms = request.ttl.map_or(DEFAULT_TTL_MS, |ttl| {
            i64::try_from(ttl.as_millis()).unwrap_or(i64::MAX)
        });
        if ttl_ms <= 0 {
            return Err(InvitationIssueError::NonPositiveTtl);
        }

        let token_id = self.ids.next_token_id();
        let invitation = ProjectionInvitationToken {
            token_id: token_id.clone(),
            session_id: self.ids.next_session_id(),
            target_fingerprint: request.target_fingerprint.trim().to_owned(),
            negotiated_mode: request.negotiated_mode,
            host_stream_port: request.host_stream_port,
            host_control_port: request.host_control_port,
            expires_at_ms: self.clock.now_ms().saturating_add(ttl_ms),
        };

        self.invitations.insert(token_id, invitation.clone());
        Ok(invitation)
    }

    /// Consumes an invitation. The token is removed even when the claim is
    /// refused afterwards (expired or wrong fingerprint), like the reference.
    ///
    /// # Errors
    ///
    /// Returns [`InvitationConsumeError`] for missing inputs, unknown or
    /// consumed tokens, expiry or fingerprint mismatch.
    pub fn consume(
        &mut self,
        token_id: &str,
        presenter_fingerprint: &str,
    ) -> Result<ProjectionInvitationToken, InvitationConsumeError> {
        if token_id.trim().is_empty() || presenter_fingerprint.trim().is_empty() {
            return Err(InvitationConsumeError::MissingInput);
        }

        let normalized = token_id.trim().to_lowercase();
        let Some(invitation) = self.invitations.remove(&normalized) else {
            return Err(InvitationConsumeError::UnknownOrConsumed);
        };

        if invitation.is_expired(self.clock.now_ms()) {
            return Err(InvitationConsumeError::Expired);
        }
        if !invitation
            .target_fingerprint
            .eq_ignore_ascii_case(presenter_fingerprint.trim())
        {
            return Err(InvitationConsumeError::FingerprintMismatch);
        }

        Ok(invitation)
    }

    /// Drops expired invitations.
    pub fn prune_expired(&mut self) {
        let now = self.clock.now_ms();
        self.invitations
            .retain(|_, invitation| !invitation.is_expired(now));
    }

    /// Number of pending invitations.
    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.invitations.len()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

    use super::*;

    #[derive(Clone, Default)]
    struct FakeClock(Arc<AtomicI64>);

    impl FakeClock {
        fn starting_at(ms: i64) -> Self {
            Self(Arc::new(AtomicI64::new(ms)))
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
    struct FakeIds {
        counter: AtomicU64,
    }

    impl InvitationIdSource for FakeIds {
        fn next_token_id(&self) -> String {
            format!("{:064x}", self.counter.fetch_add(1, Ordering::SeqCst))
        }

        fn next_session_id(&self) -> String {
            format!(
                "00000000-0000-4000-8000-{:012x}",
                self.counter.fetch_add(1, Ordering::SeqCst)
            )
        }
    }

    const TARGET: &str = "SHA256:112233445566778899AABBCCDDEEFF00112233445566778899AABBCCDDEEFF00";

    fn request() -> ProjectionInvitationRequest {
        ProjectionInvitationRequest {
            target_fingerprint: TARGET.to_owned(),
            negotiated_mode: VirtualDisplayMode::default(),
            host_stream_port: 5001,
            host_control_port: 5003,
            ttl: None,
        }
    }

    fn store() -> (FakeClock, ProjectionInvitationStore<FakeIds, FakeClock>) {
        let clock = FakeClock::starting_at(1_000);
        let store = ProjectionInvitationStore::with_clock(FakeIds::default(), clock.clone());
        (clock, store)
    }

    #[test]
    fn issues_token_bound_to_target_and_mode() {
        let (_clock, mut store) = store();
        let invitation = store.issue(&request()).unwrap();
        assert_eq!(invitation.target_fingerprint, TARGET);
        assert_eq!(invitation.negotiated_mode, VirtualDisplayMode::default());
        assert_eq!(invitation.expires_at_ms, 1_000 + DEFAULT_TTL_MS);
        assert_eq!(store.pending_count(), 1);
    }

    #[test]
    fn rejects_invalid_requests() {
        let (_clock, mut store) = store();

        let mut empty_target = request();
        empty_target.target_fingerprint = "   ".to_owned();
        assert_eq!(
            store.issue(&empty_target),
            Err(InvitationIssueError::EmptyTargetFingerprint)
        );

        let mut bad_mode = request();
        bad_mode.negotiated_mode = VirtualDisplayMode {
            width: 10,
            height: 10,
            refresh_rate_hz: 10,
        };
        assert_eq!(
            store.issue(&bad_mode),
            Err(InvitationIssueError::UnsupportedMode)
        );

        let mut zero_ttl = request();
        zero_ttl.ttl = Some(Duration::ZERO);
        assert_eq!(
            store.issue(&zero_ttl),
            Err(InvitationIssueError::NonPositiveTtl)
        );
    }

    #[test]
    fn consumes_once_for_the_right_fingerprint() {
        let (_clock, mut store) = store();
        let invitation = store.issue(&request()).unwrap();

        let consumed = store
            .consume(invitation.token_id.as_str(), &TARGET.to_lowercase())
            .unwrap();
        assert_eq!(consumed, invitation);
        assert_eq!(
            store.consume(invitation.token_id.as_str(), TARGET),
            Err(InvitationConsumeError::UnknownOrConsumed)
        );
    }

    #[test]
    fn wrong_fingerprint_still_consumes_the_token() {
        let (_clock, mut store) = store();
        let invitation = store.issue(&request()).unwrap();
        assert_eq!(
            store.consume(invitation.token_id.as_str(), "SHA256:OTHER"),
            Err(InvitationConsumeError::FingerprintMismatch)
        );
        assert_eq!(
            store.consume(invitation.token_id.as_str(), TARGET),
            Err(InvitationConsumeError::UnknownOrConsumed)
        );
    }

    #[test]
    fn expired_token_is_rejected_and_pruned() {
        let (clock, mut store) = store();
        let invitation = store.issue(&request()).unwrap();
        clock.advance(DEFAULT_TTL_MS + 1);

        assert_eq!(
            store.consume(invitation.token_id.as_str(), TARGET),
            Err(InvitationConsumeError::Expired)
        );

        let invitation = store.issue(&request()).unwrap();
        clock.advance(DEFAULT_TTL_MS + 1);
        store.prune_expired();
        assert_eq!(store.pending_count(), 0);
        assert_eq!(
            store.consume(invitation.token_id.as_str(), TARGET),
            Err(InvitationConsumeError::UnknownOrConsumed)
        );
    }

    #[test]
    fn missing_inputs_are_rejected_without_consuming() {
        let (_clock, mut store) = store();
        let invitation = store.issue(&request()).unwrap();
        assert_eq!(
            store.consume("  ", TARGET),
            Err(InvitationConsumeError::MissingInput)
        );
        assert_eq!(store.pending_count(), 1);
        assert!(store.consume(invitation.token_id.as_str(), TARGET).is_ok());
    }
}
