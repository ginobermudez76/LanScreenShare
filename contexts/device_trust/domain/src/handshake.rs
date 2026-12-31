//! Session handshake signaling message (primary channel 5001).
//!
//! Port of `LanScreenShare.Network.Security.SessionHandshakeMessage`
//! (ADR-001 sections 4 and 11). The JSON payload travels inside a
//! length-prefixed frame (see `network_transport::json_frame`) capped at
//! 16 KiB.

use serde::{Deserialize, Serialize};

use crate::permissions::EffectiveSessionPermissions;

/// Maximum signaling payload size.
pub const MAX_SIGNALING_PAYLOAD_BYTES: usize = 16 * 1024;

/// Known `Type` values.
pub mod message_type {
    /// Session established, tokens included.
    pub const SESSION_OK: &str = "SESSION_OK";
    /// Pairing handshake in progress.
    pub const PROVISIONAL_PAIRING: &str = "PROVISIONAL_PAIRING";
    /// Wireless display projection claim.
    pub const PROJECTION_CLAIM: &str = "PROJECTION_CLAIM";
    /// Something failed, see `ErrorMessage`.
    pub const ERROR: &str = "ERROR";
}

/// Known `PairingStage` values of a `PROVISIONAL_PAIRING` message, in order.
pub mod pairing_stage {
    /// Host to viewer: commitment to the host nonce.
    pub const COMMIT: &str = "COMMIT";
    /// Viewer to host: viewer nonce.
    pub const NONCE: &str = "NONCE";
    /// Host to viewer: host nonce, checked against the commitment.
    pub const REVEAL: &str = "REVEAL";
    /// Viewer to host: its user confirmed that the codes match.
    pub const CONFIRM: &str = "CONFIRM";
    /// Viewer to host: its user rejected the code.
    pub const ABORT: &str = "ABORT";
}

/// Handshake message exchanged over the video/session channel.
#[allow(clippy::struct_excessive_bools)] // mirrors the wire permission flags
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SessionHandshakeMessage {
    /// Message kind, one of [`message_type`].
    #[serde(rename = "Type")]
    pub message_type: String,
    /// Session identifier.
    pub session_id: String,
    /// Token for the audio channel.
    pub audio_token: String,
    /// Token for the control channel.
    pub control_token: String,
    /// Token for the file transfer channel.
    pub file_transfer_token: String,
    /// Token for the wireless display projection.
    pub projection_invitation_token: String,
    /// Certificate fingerprint of the host.
    pub host_fingerprint: String,
    /// Human-readable error when `Type == "ERROR"`.
    pub error_message: String,
    /// Whether remote control is allowed.
    pub allow_remote_control: bool,
    /// Whether switching the capture source is allowed.
    pub allow_source_switch: bool,
    /// Whether file transfer is allowed.
    pub allow_file_transfer: bool,
    /// Whether clipboard sync is allowed.
    pub allow_clipboard_sync: bool,
    /// Step of the pairing exchange, one of [`pairing_stage`].
    pub pairing_stage: String,
    /// Hexadecimal commitment to the host nonce (`COMMIT`).
    pub pairing_commitment: String,
    /// Hexadecimal nonce (`NONCE` and `REVEAL`).
    pub pairing_nonce: String,
}

impl Default for SessionHandshakeMessage {
    fn default() -> Self {
        // Mirrors the C# property initializers.
        Self {
            message_type: message_type::SESSION_OK.to_owned(),
            session_id: String::new(),
            audio_token: String::new(),
            control_token: String::new(),
            file_transfer_token: String::new(),
            projection_invitation_token: String::new(),
            host_fingerprint: String::new(),
            error_message: String::new(),
            allow_remote_control: true,
            allow_source_switch: true,
            allow_file_transfer: true,
            allow_clipboard_sync: true,
            pairing_stage: String::new(),
            pairing_commitment: String::new(),
            pairing_nonce: String::new(),
        }
    }
}

impl SessionHandshakeMessage {
    /// Effective permissions carried by the message.
    #[must_use]
    pub fn effective_permissions(&self) -> EffectiveSessionPermissions {
        EffectiveSessionPermissions {
            allow_remote_control: self.allow_remote_control,
            allow_source_switch: self.allow_source_switch,
            allow_file_transfer: self.allow_file_transfer,
            allow_clipboard_sync: self.allow_clipboard_sync,
        }
    }

    /// Overwrites the permission flags.
    pub fn apply_effective_permissions(&mut self, permissions: EffectiveSessionPermissions) {
        self.allow_remote_control = permissions.allow_remote_control;
        self.allow_source_switch = permissions.allow_source_switch;
        self.allow_file_transfer = permissions.allow_file_transfer;
        self.allow_clipboard_sync = permissions.allow_clipboard_sync;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn json_layout_matches_system_text_json_defaults() {
        let message = SessionHandshakeMessage::default();
        let json = serde_json::to_string(&message).unwrap();
        assert_eq!(
            json,
            concat!(
                r#"{"Type":"SESSION_OK","SessionId":"","AudioToken":"","ControlToken":"","#,
                r#""FileTransferToken":"","ProjectionInvitationToken":"","HostFingerprint":"","#,
                r#""ErrorMessage":"","AllowRemoteControl":true,"AllowSourceSwitch":true,"#,
                r#""AllowFileTransfer":true,"AllowClipboardSync":true,"#,
                r#""PairingStage":"","PairingCommitment":"","PairingNonce":""}"#
            )
        );
        assert_eq!(
            serde_json::from_str::<SessionHandshakeMessage>(&json).unwrap(),
            message
        );
    }

    #[test]
    fn missing_properties_fall_back_to_defaults() {
        let parsed: SessionHandshakeMessage = serde_json::from_str(r#"{"Type":"ERROR"}"#).unwrap();
        assert_eq!(parsed.message_type, message_type::ERROR);
        assert!(parsed.allow_remote_control);
        assert_eq!(parsed.error_message, "");
    }

    #[test]
    fn permissions_round_trip() {
        let mut message = SessionHandshakeMessage::default();
        let permissions = EffectiveSessionPermissions {
            allow_remote_control: false,
            allow_source_switch: true,
            allow_file_transfer: false,
            allow_clipboard_sync: true,
        };
        message.apply_effective_permissions(permissions);
        assert_eq!(message.effective_permissions(), permissions);
    }
}
