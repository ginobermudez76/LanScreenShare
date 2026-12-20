//! Channel attachment handshake (ADR-001 section 8).
//!
//! Port of the attachment exchange embedded in the .NET `Tcp*Server` /
//! `Tcp*Client` classes:
//!
//! 1. The client sends the 37-byte LSAT frame (`session id`, `token id`,
//!    `channel`).
//! 2. The server binds it to the peer certificate fingerprint, asks the
//!    session authority to attach the channel and replies with one status
//!    byte.
//! 3. Only `Success` keeps the connection open.
//!
//! Timeouts (10 s in the reference) are the caller's responsibility: wrap the
//! handshake future in `tokio::time::timeout`.

use device_trust_domain::channel_attachment::{self, ChannelAttachmentPayload};
use device_trust_domain::token::{AttachmentStatus, ChannelAttachmentRequest};
use shared_kernel::channel::ChannelType;
use shared_kernel::ids::{DeviceFingerprint, SessionId};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Server-side validation of an attachment request.
pub trait ChannelAttachmentAuthority: Send + Sync {
    /// Attempts to attach the channel and reports the outcome.
    fn try_attach_channel(&self, request: &ChannelAttachmentRequest) -> AttachmentStatus;
}

/// Why the attachment handshake failed.
#[derive(Debug)]
pub enum HandshakeError {
    /// The stream failed or closed.
    Io(std::io::Error),
    /// The LSAT frame was malformed.
    InvalidFrame(channel_attachment::AttachmentMessageError),
    /// The authority rejected the attachment with this status.
    Rejected(AttachmentStatus),
    /// The peer answered with a status byte this version does not know.
    UnknownStatus(u8),
}

impl std::fmt::Display for HandshakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "attachment handshake I/O error: {error}"),
            Self::InvalidFrame(error) => write!(f, "invalid attachment frame: {error}"),
            Self::Rejected(status) => write!(f, "attachment rejected: {status:?}"),
            Self::UnknownStatus(status) => {
                write!(f, "unknown attachment status byte: {status}")
            }
        }
    }
}

impl std::error::Error for HandshakeError {}

impl From<std::io::Error> for HandshakeError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<channel_attachment::AttachmentMessageError> for HandshakeError {
    fn from(error: channel_attachment::AttachmentMessageError) -> Self {
        Self::InvalidFrame(error)
    }
}

/// Client side: sends the attachment request and reads the server status.
///
/// # Errors
///
/// Returns [`HandshakeError`] on I/O failure, malformed local data or an
/// unknown status byte. A rejection is returned as `Ok(status)` (the caller
/// decides whether to close), mirroring the one-byte protocol.
pub async fn client_handshake<RW>(
    stream: &mut RW,
    payload: &ChannelAttachmentPayload,
) -> Result<AttachmentStatus, HandshakeError>
where
    RW: AsyncRead + AsyncWrite + Unpin,
{
    let frame = channel_attachment::serialize(payload)?;
    stream.write_all(&frame).await?;
    stream.flush().await?;

    let mut status = [0_u8; 1];
    stream.read_exact(&mut status).await?;
    AttachmentStatus::from_wire(status[0]).ok_or(HandshakeError::UnknownStatus(status[0]))
}

/// Server side: reads the attachment request, validates it and answers.
///
/// # Errors
///
/// Returns [`HandshakeError`] on I/O failure, a malformed frame, or a
/// rejection by the authority (the status byte is still sent first).
pub async fn server_handshake<RW, A>(
    stream: &mut RW,
    expected_channel: ChannelType,
    peer_fingerprint: &DeviceFingerprint,
    authority: &A,
) -> Result<SessionId, HandshakeError>
where
    RW: AsyncRead + AsyncWrite + Unpin,
    A: ChannelAttachmentAuthority + ?Sized,
{
    let mut frame = [0_u8; channel_attachment::MESSAGE_SIZE];
    stream.read_exact(&mut frame).await?;
    let payload = channel_attachment::try_deserialize(&frame)?;

    let status = if payload.channel == expected_channel {
        authority.try_attach_channel(&ChannelAttachmentRequest {
            token_id: payload.token_id.clone(),
            session_id: payload.session_id.clone(),
            peer_fingerprint: peer_fingerprint.clone(),
            channel: payload.channel,
        })
    } else {
        AttachmentStatus::ChannelMismatch
    };

    stream.write_all(&[status.to_wire()]).await?;
    stream.flush().await?;

    if status != AttachmentStatus::Success {
        return Err(HandshakeError::Rejected(status));
    }
    Ok(payload.session_id)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use device_trust_domain::channel_attachment::ChannelAttachmentPayload;
    use shared_kernel::channel::ChannelType;
    use shared_kernel::ids::AttachmentTokenId;
    use tokio::io::duplex;

    use super::*;

    struct FakeAuthority {
        status: AttachmentStatus,
    }

    impl ChannelAttachmentAuthority for FakeAuthority {
        fn try_attach_channel(&self, request: &ChannelAttachmentRequest) -> AttachmentStatus {
            assert_eq!(request.channel, ChannelType::Audio);
            assert_eq!(request.peer_fingerprint.as_str(), PEER);
            self.status
        }
    }

    const PEER: &str = "SHA256:AA";
    const SESSION: &str = "12345678-90ab-cdef-1234-567890abcdef";

    fn payload() -> ChannelAttachmentPayload {
        ChannelAttachmentPayload {
            session_id: SessionId::new(SESSION),
            token_id: AttachmentTokenId::new("0123456789abcdef0123456789abcdef"),
            channel: ChannelType::Audio,
        }
    }

    #[tokio::test]
    async fn successful_handshake_returns_the_session_id() {
        let (mut client_stream, mut server_stream) = duplex(256);
        let authority = FakeAuthority {
            status: AttachmentStatus::Success,
        };

        let server = tokio::spawn(async move {
            server_handshake(
                &mut server_stream,
                ChannelType::Audio,
                &DeviceFingerprint::new(PEER),
                &authority,
            )
            .await
        });

        let status = client_handshake(&mut client_stream, &payload())
            .await
            .unwrap();
        assert_eq!(status, AttachmentStatus::Success);
        assert_eq!(server.await.unwrap().unwrap(), SessionId::new(SESSION));
    }

    #[tokio::test]
    async fn rejection_is_reported_to_both_sides() {
        let (mut client_stream, mut server_stream) = duplex(256);
        let authority = FakeAuthority {
            status: AttachmentStatus::TokenExpired,
        };

        let server = tokio::spawn(async move {
            server_handshake(
                &mut server_stream,
                ChannelType::Audio,
                &DeviceFingerprint::new(PEER),
                &authority,
            )
            .await
        });

        let status = client_handshake(&mut client_stream, &payload())
            .await
            .unwrap();
        assert_eq!(status, AttachmentStatus::TokenExpired);
        assert!(matches!(
            server.await.unwrap(),
            Err(HandshakeError::Rejected(AttachmentStatus::TokenExpired))
        ));
    }

    #[tokio::test]
    async fn malformed_frame_is_rejected() {
        let (mut client_stream, mut server_stream) = duplex(256);
        let authority = FakeAuthority {
            status: AttachmentStatus::Success,
        };

        let server = tokio::spawn(async move {
            server_handshake(
                &mut server_stream,
                ChannelType::Audio,
                &DeviceFingerprint::new(PEER),
                &authority,
            )
            .await
        });

        tokio::io::AsyncWriteExt::write_all(
            &mut client_stream,
            &[0xFF_u8; channel_attachment::MESSAGE_SIZE],
        )
        .await
        .unwrap();

        assert!(matches!(
            server.await.unwrap(),
            Err(HandshakeError::InvalidFrame(_))
        ));
    }

    #[tokio::test]
    async fn mismatched_endpoint_channel_is_rejected_without_calling_authority() {
        struct UncalledAuthority;

        impl ChannelAttachmentAuthority for UncalledAuthority {
            fn try_attach_channel(&self, _request: &ChannelAttachmentRequest) -> AttachmentStatus {
                panic!("authority must not be called when endpoint channel mismatches");
            }
        }

        let (mut client_stream, mut server_stream) = duplex(256);
        let server = tokio::spawn(async move {
            server_handshake(
                &mut server_stream,
                ChannelType::Video,
                &DeviceFingerprint::new(PEER),
                &UncalledAuthority,
            )
            .await
        });

        let status = client_handshake(&mut client_stream, &payload())
            .await
            .unwrap();
        assert_eq!(status, AttachmentStatus::ChannelMismatch);
        assert!(matches!(
            server.await.unwrap(),
            Err(HandshakeError::Rejected(AttachmentStatus::ChannelMismatch))
        ));
    }
}
