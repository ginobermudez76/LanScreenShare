//! Display signaling JSON message.
//!
//! Port of `LanScreenShare.Network.Security.DisplaySignalingMessage`. The
//! payload travels inside a length-prefixed JSON frame (see
//! `network_transport::json_frame`) capped at [`MAX_PAYLOAD_BYTES`].

use serde::{Deserialize, Serialize};

use crate::mode::VirtualDisplayMode;
use crate::models::DisplayCapabilitiesDto;

/// Maximum signaling payload size.
pub const MAX_PAYLOAD_BYTES: usize = 16 * 1024;

/// Known `Type` values.
pub mod message_type {
    /// Ask the host for its capabilities.
    pub const CAPABILITIES_QUERY: &str = "CAPABILITIES_QUERY";
    /// Host capabilities.
    pub const CAPABILITIES: &str = "CAPABILITIES";
    /// Invite a receiver to project.
    pub const PROJECTION_INVITE: &str = "PROJECTION_INVITE";
    /// Receiver accepted the invite.
    pub const INVITE_ACCEPTED: &str = "INVITE_ACCEPTED";
    /// Receiver rejected the invite.
    pub const INVITE_REJECTED: &str = "INVITE_REJECTED";
    /// Something failed, see `ErrorCode`/`ErrorMessage`.
    pub const ERROR: &str = "ERROR";
}

/// Known `ErrorCode` values.
pub mod error_code {
    /// The receiver is already projecting.
    pub const DISPLAY_BUSY: &str = "ERROR_DISPLAY_BUSY";
    /// The receiver is not authorized.
    pub const UNAUTHORIZED: &str = "ERROR_UNAUTHORIZED";
    /// The requested mode is invalid.
    pub const INVALID_MODE: &str = "ERROR_INVALID_MODE";
    /// The user rejected the projection.
    pub const REJECTED: &str = "ERROR_REJECTED";
}

/// Signaling message exchanged during a wireless display projection.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct DisplaySignalingMessage {
    /// Message kind, one of [`message_type`].
    #[serde(rename = "Type")]
    pub message_type: String,
    /// Session identifier.
    pub session_id: String,
    /// Projection invitation token, when claiming.
    pub invitation_token: String,
    /// Mode chosen by the receiver.
    pub selected_mode: Option<VirtualDisplayMode>,
    /// Receiver capabilities.
    pub capabilities: Option<DisplayCapabilitiesDto>,
    /// Host video port.
    pub host_stream_port: i32,
    /// Host control port.
    pub host_control_port: i32,
    /// Machine-readable error, one of [`error_code`].
    pub error_code: String,
    /// Human-readable error.
    pub error_message: String,
}

impl Default for DisplaySignalingMessage {
    fn default() -> Self {
        // Mirrors the C# property initializers.
        Self {
            message_type: message_type::CAPABILITIES_QUERY.to_owned(),
            session_id: String::new(),
            invitation_token: String::new(),
            selected_mode: None,
            capabilities: None,
            host_stream_port: 5001,
            host_control_port: 5003,
            error_code: String::new(),
            error_message: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn json_layout_matches_system_text_json_defaults() {
        let message = DisplaySignalingMessage::default();
        let json = serde_json::to_string(&message).unwrap();
        assert_eq!(
            json,
            concat!(
                r#"{"Type":"CAPABILITIES_QUERY","SessionId":"","InvitationToken":"","#,
                r#""SelectedMode":null,"Capabilities":null,"HostStreamPort":5001,"#,
                r#""HostControlPort":5003,"ErrorCode":"","ErrorMessage":""}"#
            )
        );
    }

    #[test]
    fn round_trips_capabilities_and_mode() {
        let message = DisplaySignalingMessage {
            message_type: message_type::CAPABILITIES.to_owned(),
            session_id: "s-1".to_owned(),
            selected_mode: Some(VirtualDisplayMode {
                width: 2560,
                height: 1440,
                refresh_rate_hz: 120,
            }),
            capabilities: Some(DisplayCapabilitiesDto {
                device_name: "Tablet".to_owned(),
                is_busy: true,
                ..DisplayCapabilitiesDto::default()
            }),
            ..DisplaySignalingMessage::default()
        };
        let json = serde_json::to_string(&message).unwrap();
        let parsed: DisplaySignalingMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, message);
    }

    #[test]
    fn missing_properties_fall_back_to_defaults() {
        let parsed: DisplaySignalingMessage = serde_json::from_str(r#"{"Type":"ERROR"}"#).unwrap();
        assert_eq!(parsed.message_type, message_type::ERROR);
        assert_eq!(parsed.host_stream_port, 5001);
        assert_eq!(parsed.host_control_port, 5003);
    }
}
