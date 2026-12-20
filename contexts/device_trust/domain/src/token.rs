//! Channel attachment tokens.
//!
//! A token is issued for one session, one peer and one channel. It is
//! single-use: the first successful attachment consumes it, and a mismatched
//! channel must not consume it (otherwise a malicious peer could invalidate
//! tokens by sending wrong requests).

use shared_kernel::channel::ChannelType;
use shared_kernel::ids::{AttachmentTokenId, DeviceFingerprint, SessionId};

/// A single-use token authorizing one channel attachment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelAttachmentToken {
    /// Unique token id.
    pub token_id: AttachmentTokenId,
    /// Session the token belongs to.
    pub session_id: SessionId,
    /// Fingerprint of the peer the token was issued to.
    pub peer_fingerprint: DeviceFingerprint,
    /// Channel the token may attach.
    pub allowed_channel: ChannelType,
    /// Expiry, Unix epoch milliseconds.
    pub expires_at_ms: i64,
}

/// A peer's request to attach a channel with a token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelAttachmentRequest {
    /// Token presented by the peer.
    pub token_id: AttachmentTokenId,
    /// Session the peer claims.
    pub session_id: SessionId,
    /// Peer certificate fingerprint.
    pub peer_fingerprint: DeviceFingerprint,
    /// Channel the peer wants to attach.
    pub channel: ChannelType,
}

/// Outcome of a channel attachment attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentStatus {
    /// Channel attached and token consumed.
    Success,
    /// The session does not exist or is not active.
    SessionNotFound,
    /// The token does not exist (unknown, consumed or purged).
    TokenNotFound,
    /// The token was issued for another session or peer.
    TokenBindingMismatch,
    /// The token was issued for another channel; the token is preserved.
    ChannelMismatch,
    /// The token expired; it is removed.
    TokenExpired,
    /// Another attachment consumed the token first.
    TokenAlreadyConsumed,
}

impl AttachmentStatus {
    /// Wire byte of the attachment handshake, matching the .NET enum order.
    #[must_use]
    pub fn to_wire(self) -> u8 {
        match self {
            Self::Success => 0,
            Self::SessionNotFound => 1,
            Self::TokenNotFound => 2,
            Self::TokenBindingMismatch => 3,
            Self::ChannelMismatch => 4,
            Self::TokenExpired => 5,
            Self::TokenAlreadyConsumed => 6,
        }
    }

    /// Decodes the wire byte; unknown values return `None`.
    #[must_use]
    pub fn from_wire(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Success),
            1 => Some(Self::SessionNotFound),
            2 => Some(Self::TokenNotFound),
            3 => Some(Self::TokenBindingMismatch),
            4 => Some(Self::ChannelMismatch),
            5 => Some(Self::TokenExpired),
            6 => Some(Self::TokenAlreadyConsumed),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_wire_values_round_trip() {
        for status in [
            AttachmentStatus::Success,
            AttachmentStatus::SessionNotFound,
            AttachmentStatus::TokenNotFound,
            AttachmentStatus::TokenBindingMismatch,
            AttachmentStatus::ChannelMismatch,
            AttachmentStatus::TokenExpired,
            AttachmentStatus::TokenAlreadyConsumed,
        ] {
            assert_eq!(AttachmentStatus::from_wire(status.to_wire()), Some(status));
        }
        assert_eq!(AttachmentStatus::from_wire(7), None);
    }
}
