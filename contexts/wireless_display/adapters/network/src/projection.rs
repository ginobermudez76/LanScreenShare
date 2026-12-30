//! High-level wireless display projection host and receiver coordinators.
//!
//! Port of `VirtualDisplayProjectionHost.cs` and `VirtualDisplayProjectionReceiver.cs`:
//! - [`VirtualDisplayProjectionHost`]: tracks active projection state, negotiates
//!   capabilities/invitations via [`DisplaySignalingClient`], and validates
//!   `ModeChangeRequest` control messages into `ModeChangeAccepted`/`Rejected`.
//! - [`VirtualDisplayProjectionReceiver`]: enforces the 1:1 busy lock
//!   (`ERROR_DISPLAY_BUSY`), wraps [`DisplaySignalingServer`] approval flow, and
//!   tracks the last accepted [`DisplayInvitationAcceptanceContext`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use wireless_display_domain::invitation::ProjectionInvitationToken;
use wireless_display_domain::mode::{VirtualDisplayMode, VirtualDisplayModeValidator};
use wireless_display_domain::models::{
    DisplayCapabilitiesDto, DisplayControlMessageKind, DisplaySessionControlMessage,
};
use wireless_display_domain::signaling::error_code;

use crate::client::DisplayNegotiationResult;
use crate::server::{
    DisplayInvitationAcceptanceContext, DisplaySignalingHandler, DisplaySignalingServer,
};

/// Result of starting a projection on [`VirtualDisplayProjectionHost`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectionStartResult {
    /// Whether projection started successfully.
    pub success: bool,
    /// Negotiated invitation token when started.
    pub invitation_token: Option<ProjectionInvitationToken>,
    /// Active virtual display mode when started.
    pub active_mode: Option<VirtualDisplayMode>,
    /// Machine-readable error code on failure.
    pub error_code: String,
    /// Human-readable error message on failure.
    pub error_message: String,
}

impl ProjectionStartResult {
    /// Builds a failed projection start result.
    #[must_use]
    pub fn fail(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            success: false,
            invitation_token: None,
            active_mode: None,
            error_code: code.into(),
            error_message: message.into(),
        }
    }
}

/// Host-side coordinator for an active wireless display projection.
#[derive(Default)]
pub struct VirtualDisplayProjectionHost {
    state: Mutex<HostProjectionState>,
}

#[derive(Default)]
struct HostProjectionState {
    is_projecting: bool,
    active_mode: Option<VirtualDisplayMode>,
    active_invitation: Option<ProjectionInvitationToken>,
}

impl VirtualDisplayProjectionHost {
    /// Creates an idle projection host.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a projection is currently active.
    #[must_use]
    pub fn is_projecting(&self) -> bool {
        self.lock().is_projecting
    }

    /// Currently active virtual display mode, if projecting.
    #[must_use]
    pub fn active_mode(&self) -> Option<VirtualDisplayMode> {
        self.lock().active_mode
    }

    /// Activates projection from a completed [`DisplayNegotiationResult`].
    pub fn activate_from_negotiation(
        &self,
        negotiation: DisplayNegotiationResult,
    ) -> ProjectionStartResult {
        let mut state = self.lock();
        if state.is_projecting {
            return ProjectionStartResult::fail(
                error_code::DISPLAY_BUSY,
                "Ya existe una proyección de pantalla inalámbrica activa.",
            );
        }
        if !negotiation.accepted {
            return ProjectionStartResult::fail(negotiation.error_code, negotiation.error_message);
        }
        let Some(invitation) = negotiation.invitation_token else {
            return ProjectionStartResult::fail(
                error_code::REJECTED,
                "La negociación no devolvió token de invitación.",
            );
        };

        let mode = invitation.negotiated_mode;
        state.is_projecting = true;
        state.active_mode = Some(mode);
        state.active_invitation = Some(invitation.clone());

        ProjectionStartResult {
            success: true,
            invitation_token: Some(invitation),
            active_mode: Some(mode),
            error_code: String::new(),
            error_message: String::new(),
        }
    }

    /// Evaluates an incoming `LSDC` display control message and returns the
    /// response messages to broadcast back to the receiver.
    pub fn handle_display_control(
        &self,
        message: &DisplaySessionControlMessage,
    ) -> Vec<DisplaySessionControlMessage> {
        if message.kind != DisplayControlMessageKind::MODE_CHANGE_REQUEST {
            return Vec::new();
        }
        let mut state = self.lock();
        if !state.is_projecting {
            return Vec::new();
        }
        let requested = message.to_display_mode();
        if !VirtualDisplayModeValidator::is_supported(&requested) {
            return vec![DisplaySessionControlMessage::mode_change_rejected(
                "Modo solicitado fuera de los límites seguros.",
            )];
        }
        state.active_mode = Some(requested);
        vec![
            DisplaySessionControlMessage::mode_change_accepted(requested),
            DisplaySessionControlMessage::mode_changed(requested),
        ]
    }

    /// Stops the active projection and clears state.
    pub fn stop_projection(&self) {
        let mut state = self.lock();
        state.is_projecting = false;
        state.active_mode = None;
        state.active_invitation = None;
    }

    fn lock(&self) -> MutexGuard<'_, HostProjectionState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Approval policy invoked when a projection invitation arrives on the receiver.
pub trait InvitationApprovalPolicy: Send + Sync {
    /// Returns `true` to accept the invitation, `false` to reject.
    fn approve(&self, context: &DisplayInvitationAcceptanceContext) -> bool;
}

/// Policy that automatically approves all invitations.
#[derive(Clone, Copy, Debug, Default)]
pub struct AutoApproveInvitations;

impl InvitationApprovalPolicy for AutoApproveInvitations {
    fn approve(&self, _context: &DisplayInvitationAcceptanceContext) -> bool {
        true
    }
}

/// Receiver-side coordinator enforcing the 1:1 busy lock (`ERROR_DISPLAY_BUSY`).
pub struct VirtualDisplayProjectionReceiver {
    capabilities: DisplayCapabilitiesDto,
    approval: Arc<dyn InvitationApprovalPolicy>,
    is_busy: AtomicBool,
    last_accepted: Mutex<Option<DisplayInvitationAcceptanceContext>>,
}

impl VirtualDisplayProjectionReceiver {
    /// Creates a new receiver coordinator with the given capabilities and approval policy.
    #[must_use]
    pub fn new(
        capabilities: DisplayCapabilitiesDto,
        approval: Arc<dyn InvitationApprovalPolicy>,
    ) -> Arc<Self> {
        Arc::new(Self {
            capabilities,
            approval,
            is_busy: AtomicBool::new(false),
            last_accepted: Mutex::new(None),
        })
    }

    /// Builds a [`DisplaySignalingServer`] backed by this receiver.
    #[must_use]
    pub fn signaling_server(self: &Arc<Self>) -> Arc<DisplaySignalingServer> {
        Arc::new(DisplaySignalingServer::new(
            Arc::clone(self) as Arc<dyn DisplaySignalingHandler>
        ))
    }

    /// Whether the receiver is currently occupied in a 1:1 projection session.
    #[must_use]
    pub fn is_session_busy(&self) -> bool {
        self.is_busy.load(Ordering::SeqCst)
    }

    /// Returns the most recently accepted invitation context, if any.
    #[must_use]
    pub fn last_accepted_invitation(&self) -> Option<DisplayInvitationAcceptanceContext> {
        self.last_accepted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Releases the 1:1 busy lock when the projection session disconnects.
    pub fn disconnect_session(&self) {
        *self
            .last_accepted
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        self.is_busy.store(false, Ordering::SeqCst);
    }
}

impl DisplaySignalingHandler for VirtualDisplayProjectionReceiver {
    fn capabilities(&self) -> DisplayCapabilitiesDto {
        self.capabilities.clone()
    }

    fn is_busy(&self) -> bool {
        self.is_session_busy()
    }

    fn accept_invitation(&self, context: DisplayInvitationAcceptanceContext) -> bool {
        if self
            .is_busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return false;
        }
        if !self.approval.approve(&context) {
            self.is_busy.store(false, Ordering::SeqCst);
            return false;
        }
        *self
            .last_accepted
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(context);
        true
    }
}
