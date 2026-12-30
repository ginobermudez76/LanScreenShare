//! Server-side wireless display signaling endpoint (port 5005).
//!
//! Port of `LanScreenShare.Network.Security.DisplaySignalingServer`.

use std::sync::Arc;

use network_transport::connection::peer_fingerprint_from_server_stream;
use network_transport::mtls::accept_tls;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::sync::watch;
use wireless_display_domain::mode::{VirtualDisplayMode, VirtualDisplayModeValidator};
use wireless_display_domain::models::DisplayCapabilitiesDto;
use wireless_display_domain::signaling::{DisplaySignalingMessage, error_code, message_type};

use crate::signaling_channel::{ChannelError, DisplaySignalingChannel};

/// Default TCP port for wireless display signaling.
pub const DEFAULT_DISPLAY_SIGNALING_PORT: u16 = 5005;

/// Context passed to the receiver's approval handler when an invite arrives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayInvitationAcceptanceContext {
    /// Authenticated sender certificate SHA-256 fingerprint.
    pub peer_fingerprint: String,
    /// Human-readable sender name.
    pub peer_device_name: String,
    /// Proposed session identifier.
    pub session_id: String,
    /// Single-use projection invitation token.
    pub invitation_token: String,
    /// Negotiated virtual display mode.
    pub selected_mode: VirtualDisplayMode,
    /// Host video stream port (default 5001).
    pub host_stream_port: i32,
    /// Host control port (default 5003).
    pub host_control_port: i32,
    /// Remote sender IP address.
    pub sender_ip_address: String,
}

/// Callbacks provided by the wireless display receiver application.
pub trait DisplaySignalingHandler: Send + Sync {
    /// Returns the receiver's current display capabilities.
    fn capabilities(&self) -> DisplayCapabilitiesDto;
    /// Returns `true` when the receiver is already busy in a 1:1 session.
    fn is_busy(&self) -> bool;
    /// Approves or rejects an incoming projection invitation.
    fn accept_invitation(&self, context: DisplayInvitationAcceptanceContext) -> bool;
}

/// Authenticated peer metadata extracted from TLS/TCP.
#[derive(Clone, Debug)]
pub struct SignalingPeer {
    /// SHA-256 certificate fingerprint.
    pub fingerprint: String,
    /// Peer display name.
    pub device_name: String,
    /// Normalized peer IP address.
    pub ip_address: String,
}

/// Wireless display signaling server (port 5005).
pub struct DisplaySignalingServer {
    handler: Arc<dyn DisplaySignalingHandler>,
}

impl DisplaySignalingServer {
    /// Creates a new signaling server backed by `handler`.
    pub fn new(handler: Arc<dyn DisplaySignalingHandler>) -> Self {
        Self { handler }
    }

    /// Accepts mTLS signaling connections on `listener` until `shutdown` signals `true`.
    pub async fn run_mtls_listener(
        self: &Arc<Self>,
        listener: TcpListener,
        tls_config: Arc<rustls::ServerConfig>,
        mut shutdown: watch::Receiver<bool>,
    ) {
        loop {
            let accept_result = tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        break;
                    }
                    continue;
                }
                result = accept_tls(&listener, Arc::clone(&tls_config)) => result,
            };

            let Ok((stream, addr)) = accept_result else {
                continue;
            };
            let Some(fingerprint) = peer_fingerprint_from_server_stream(&stream) else {
                continue;
            };
            let peer = SignalingPeer {
                fingerprint: fingerprint.as_str().to_owned(),
                device_name: "RemoteSender".to_owned(),
                ip_address: addr.ip().to_string(),
            };
            let server = Arc::clone(self);
            tokio::spawn(async move {
                let _ = server.serve_connection(stream, peer).await;
            });
        }
    }

    /// Processes signaling messages on `stream` until the peer closes it.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError`] on I/O or JSON framing errors.
    pub async fn serve_connection<S>(
        &self,
        stream: S,
        peer: SignalingPeer,
    ) -> Result<(), ChannelError>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let mut channel = DisplaySignalingChannel::new(stream);
        loop {
            let message = match channel.next_message().await {
                Ok(msg) => msg,
                Err(ChannelError::Frame(
                    network_transport::async_json_frame::AsyncFrameError::Io(err),
                )) if err.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(()),
                Err(err) => return Err(err),
            };

            let reply = self.handle_message(&message, &peer);
            channel.send(&reply).await?;
        }
    }

    fn handle_message(
        &self,
        message: &DisplaySignalingMessage,
        peer: &SignalingPeer,
    ) -> DisplaySignalingMessage {
        match message.message_type.as_str() {
            message_type::CAPABILITIES_QUERY => {
                let mut caps = self.handler.capabilities();
                caps.is_busy = self.handler.is_busy();
                DisplaySignalingMessage {
                    message_type: message_type::CAPABILITIES.to_owned(),
                    capabilities: Some(caps),
                    ..DisplaySignalingMessage::default()
                }
            }
            message_type::PROJECTION_INVITE => self.handle_invite(message, peer),
            _ => error_reply(
                error_code::REJECTED,
                "Tipo de mensaje de señalización no soportado.",
            ),
        }
    }

    fn handle_invite(
        &self,
        message: &DisplaySignalingMessage,
        peer: &SignalingPeer,
    ) -> DisplaySignalingMessage {
        if self.handler.is_busy() {
            return error_reply(
                error_code::DISPLAY_BUSY,
                "El receptor ya está ocupado en otra sesión.",
            );
        }

        let Some(mode) = message.selected_mode else {
            return error_reply(
                error_code::INVALID_MODE,
                "No se especificó modo de pantalla.",
            );
        };
        if !VirtualDisplayModeValidator::is_supported(&mode) {
            return error_reply(
                error_code::INVALID_MODE,
                "Modo de pantalla fuera de límites.",
            );
        }
        if message.invitation_token.trim().is_empty() || message.session_id.trim().is_empty() {
            return error_reply(error_code::UNAUTHORIZED, "Token de invitación inválido.");
        }

        let context = DisplayInvitationAcceptanceContext {
            peer_fingerprint: peer.fingerprint.clone(),
            peer_device_name: peer.device_name.clone(),
            session_id: message.session_id.clone(),
            invitation_token: message.invitation_token.clone(),
            selected_mode: mode,
            host_stream_port: message.host_stream_port,
            host_control_port: message.host_control_port,
            sender_ip_address: peer.ip_address.clone(),
        };

        if self.handler.accept_invitation(context) {
            DisplaySignalingMessage {
                message_type: message_type::INVITE_ACCEPTED.to_owned(),
                session_id: message.session_id.clone(),
                selected_mode: Some(mode),
                ..DisplaySignalingMessage::default()
            }
        } else {
            DisplaySignalingMessage {
                message_type: message_type::INVITE_REJECTED.to_owned(),
                session_id: message.session_id.clone(),
                error_code: error_code::REJECTED.to_owned(),
                error_message: "El receptor rechazó la invitación de proyección.".to_owned(),
                ..DisplaySignalingMessage::default()
            }
        }
    }
}

fn error_reply(code: &str, message: &str) -> DisplaySignalingMessage {
    DisplaySignalingMessage {
        message_type: message_type::ERROR.to_owned(),
        error_code: code.to_owned(),
        error_message: message.to_owned(),
        ..DisplaySignalingMessage::default()
    }
}
