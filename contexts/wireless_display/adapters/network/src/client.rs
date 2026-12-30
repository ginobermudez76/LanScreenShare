//! Client-side wireless display signaling (port 5005).
//!
//! Port of `LanScreenShare.Network.Security.DisplaySignalingClient`.

use network_transport::connection::{
    ChannelConnectionOptions, connect_tls_with_reconnect, peer_fingerprint_from_client_stream,
};
use shared_kernel::clock::Clock;
use tokio::io::{AsyncRead, AsyncWrite};
use wireless_display_domain::invitation::{
    InvitationIdSource, ProjectionInvitationRequest, ProjectionInvitationStore,
    ProjectionInvitationToken,
};
use wireless_display_domain::mode::{VirtualDisplayMode, VirtualDisplayModeValidator};
use wireless_display_domain::models::DisplayCapabilitiesDto;
use wireless_display_domain::signaling::{DisplaySignalingMessage, error_code, message_type};

use crate::signaling_channel::{ChannelError, DisplaySignalingChannel};

/// Parameters for negotiating a wireless display projection with a receiver.
#[derive(Clone, Debug)]
pub struct DisplayNegotiationRequest {
    /// Optional preferred mode requested by the host.
    pub preferred_mode: Option<VirtualDisplayMode>,
    /// Host video stream port (default 5001).
    pub host_stream_port: i32,
    /// Host control port (default 5003).
    pub host_control_port: i32,
}

impl Default for DisplayNegotiationRequest {
    fn default() -> Self {
        Self {
            preferred_mode: None,
            host_stream_port: 5001,
            host_control_port: 5003,
        }
    }
}

/// Outcome of a wireless display signaling negotiation.
#[derive(Clone, Debug, PartialEq)]
pub struct DisplayNegotiationResult {
    /// Whether the receiver accepted the invitation.
    pub accepted: bool,
    /// Capabilities advertised by the receiver.
    pub capabilities: Option<DisplayCapabilitiesDto>,
    /// Issued single-use invitation token when accepted.
    pub invitation_token: Option<ProjectionInvitationToken>,
    /// Authenticated receiver certificate fingerprint.
    pub peer_fingerprint: Option<String>,
    /// Machine-readable error code when rejected.
    pub error_code: String,
    /// Human-readable error message when rejected.
    pub error_message: String,
}

impl DisplayNegotiationResult {
    /// Builds a failed negotiation result.
    #[must_use]
    pub fn fail(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            accepted: false,
            capabilities: None,
            invitation_token: None,
            peer_fingerprint: None,
            error_code: code.into(),
            error_message: message.into(),
        }
    }
}

/// Why signaling transport failed before receiving a protocol response.
#[derive(Debug)]
pub enum SignalingClientError {
    /// TCP or mTLS connection failed.
    Io(std::io::Error),
    /// Frame or JSON error.
    Channel(ChannelError),
}

impl std::fmt::Display for SignalingClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "signaling client I/O error: {error}"),
            Self::Channel(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for SignalingClientError {}

impl From<std::io::Error> for SignalingClientError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ChannelError> for SignalingClientError {
    fn from(error: ChannelError) -> Self {
        Self::Channel(error)
    }
}

/// Stateless client for executing `CAPABILITIES_QUERY` + `PROJECTION_INVITE`.
pub struct DisplaySignalingClient;

impl DisplaySignalingClient {
    /// Connects over mTLS to the receiver's port 5005 and runs the full
    /// capabilities + invitation handshake.
    ///
    /// # Errors
    ///
    /// Returns [`SignalingClientError`] on network or framing failures.
    pub async fn negotiate_mtls<I, C>(
        connection: &ChannelConnectionOptions,
        request: &DisplayNegotiationRequest,
        invitation_store: &mut ProjectionInvitationStore<I, C>,
    ) -> Result<DisplayNegotiationResult, SignalingClientError>
    where
        I: InvitationIdSource,
        C: Clock,
    {
        let stream = connect_tls_with_reconnect(connection).await?;
        let Some(fingerprint) = peer_fingerprint_from_client_stream(&stream) else {
            return Ok(DisplayNegotiationResult::fail(
                error_code::UNAUTHORIZED,
                "El receptor de pantalla inalámbrica no presentó certificado TLS.",
            ));
        };
        Self::negotiate_on_stream(stream, fingerprint.as_str(), request, invitation_store).await
    }

    /// Runs the signaling exchange on an already-established stream.
    ///
    /// # Errors
    ///
    /// Returns [`SignalingClientError`] on framing or JSON failures.
    pub async fn negotiate_on_stream<S, I, C>(
        stream: S,
        peer_fingerprint: &str,
        request: &DisplayNegotiationRequest,
        invitation_store: &mut ProjectionInvitationStore<I, C>,
    ) -> Result<DisplayNegotiationResult, SignalingClientError>
    where
        S: AsyncRead + AsyncWrite + Unpin,
        I: InvitationIdSource,
        C: Clock,
    {
        let mut channel = DisplaySignalingChannel::new(stream);
        channel
            .send(&DisplaySignalingMessage {
                message_type: message_type::CAPABILITIES_QUERY.to_owned(),
                ..DisplaySignalingMessage::default()
            })
            .await?;

        let caps_reply = channel.next_message().await?;
        let (capabilities, selected_mode) = match evaluate_capabilities(&caps_reply, request) {
            Ok(pair) => pair,
            Err(failure) => return Ok(*failure),
        };

        if peer_fingerprint.trim().is_empty() {
            return Ok(DisplayNegotiationResult::fail(
                error_code::UNAUTHORIZED,
                "No se pudo verificar la identidad del receptor.",
            ));
        }

        let Ok(invitation) = invitation_store.issue(&ProjectionInvitationRequest {
            target_fingerprint: peer_fingerprint.to_owned(),
            negotiated_mode: selected_mode,
            host_stream_port: request.host_stream_port,
            host_control_port: request.host_control_port,
            ttl: None,
        }) else {
            return Ok(DisplayNegotiationResult::fail(
                error_code::INVALID_MODE,
                "No se pudo emitir el token de invitación para el modo negociado.",
            ));
        };

        send_projection_invite(&mut channel, capabilities, invitation, peer_fingerprint).await
    }
}

async fn send_projection_invite<S>(
    channel: &mut DisplaySignalingChannel<S>,
    capabilities: DisplayCapabilitiesDto,
    invitation: ProjectionInvitationToken,
    peer_fingerprint: &str,
) -> Result<DisplayNegotiationResult, SignalingClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    channel
        .send(&DisplaySignalingMessage {
            message_type: message_type::PROJECTION_INVITE.to_owned(),
            session_id: invitation.session_id.clone(),
            invitation_token: invitation.token_id.clone(),
            selected_mode: Some(invitation.negotiated_mode),
            host_stream_port: invitation.host_stream_port,
            host_control_port: invitation.host_control_port,
            ..DisplaySignalingMessage::default()
        })
        .await?;

    let invite_reply = channel.next_message().await?;
    if invite_reply.message_type == message_type::INVITE_ACCEPTED {
        return Ok(DisplayNegotiationResult {
            accepted: true,
            capabilities: Some(capabilities),
            invitation_token: Some(invitation),
            peer_fingerprint: Some(peer_fingerprint.to_owned()),
            error_code: String::new(),
            error_message: String::new(),
        });
    }

    let code = if invite_reply.error_code.is_empty() {
        error_code::REJECTED.to_owned()
    } else {
        invite_reply.error_code
    };
    let msg = if invite_reply.error_message.is_empty() {
        "El receptor rechazó la invitación.".to_owned()
    } else {
        invite_reply.error_message
    };
    Ok(DisplayNegotiationResult::fail(code, msg))
}

fn evaluate_capabilities(
    reply: &DisplaySignalingMessage,
    request: &DisplayNegotiationRequest,
) -> Result<(DisplayCapabilitiesDto, VirtualDisplayMode), Box<DisplayNegotiationResult>> {
    if reply.message_type != message_type::CAPABILITIES {
        let code = if reply.error_code.is_empty() {
            error_code::REJECTED
        } else {
            &reply.error_code
        };
        let msg = if reply.error_message.is_empty() {
            "Respuesta de capacidades inválida."
        } else {
            &reply.error_message
        };
        return Err(Box::new(DisplayNegotiationResult::fail(code, msg)));
    }

    let Some(caps) = reply.capabilities.clone() else {
        return Err(Box::new(DisplayNegotiationResult::fail(
            error_code::REJECTED,
            "Respuesta de capacidades vacía.",
        )));
    };
    if caps.is_busy {
        return Err(Box::new(DisplayNegotiationResult::fail(
            error_code::DISPLAY_BUSY,
            "El receptor ya está ocupado en otra sesión.",
        )));
    }

    let selected = VirtualDisplayModeValidator::select_best_supported_mode(
        &caps.supported_modes,
        request.preferred_mode,
    );

    match selected {
        Some(mode) => Ok((caps, mode)),
        None => Err(Box::new(DisplayNegotiationResult::fail(
            error_code::INVALID_MODE,
            "Ningún modo anunciado por el receptor es compatible.",
        ))),
    }
}
