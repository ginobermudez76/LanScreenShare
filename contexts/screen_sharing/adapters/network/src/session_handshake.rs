//! Session handshake on the primary channel (5001).
//!
//! Port of the handshake exchange embedded in the .NET `TcpStreamServer` and
//! `TcpStreamClient` (`SessionHandshakeMessage` written through the
//! length-prefixed JSON framing of ADR-001 section 11).
//!
//! Sequence:
//! - viewer → host (optional): `PROJECTION_CLAIM` with an invitation token;
//! - host → viewer: `SESSION_OK` with session id, channel tokens, host
//!   fingerprint and effective permissions, or `ERROR` with a message.
//!
//! An unpaired viewer gets `PROVISIONAL_PAIRING` first (see [`crate::pairing`]).

use device_trust_domain::handshake::{
    MAX_SIGNALING_PAYLOAD_BYTES, SessionHandshakeMessage, message_type,
};
use network_transport::async_json_frame::{AsyncFrameError, read_json_frame, write_json_frame};
use tokio::io::{AsyncRead, AsyncWrite};

/// Why the session handshake failed.
#[derive(Debug)]
pub enum HandshakeError {
    /// The frame could not be read or written.
    Frame(AsyncFrameError),
    /// The JSON payload is not a handshake message.
    Json(serde_json::Error),
    /// The host answered with `ERROR` (message included).
    Rejected(String),
    /// The host answered with an unexpected message type.
    UnexpectedMessageType(String),
    /// The peer broke the pairing exchange.
    InvalidPairing(&'static str),
    /// The user on the other end rejected the code.
    PairingAborted,
}

impl std::fmt::Display for HandshakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Frame(error) => write!(f, "handshake frame error: {error}"),
            Self::Json(error) => write!(f, "invalid handshake JSON: {error}"),
            Self::Rejected(reason) => write!(f, "session rejected by the host: {reason}"),
            Self::UnexpectedMessageType(message_type) => {
                write!(f, "unexpected handshake message type: {message_type}")
            }
            Self::InvalidPairing(reason) => write!(f, "invalid pairing exchange: {reason}"),
            Self::PairingAborted => f.write_str("pairing aborted by the viewer"),
        }
    }
}

impl std::error::Error for HandshakeError {}

impl From<AsyncFrameError> for HandshakeError {
    fn from(error: AsyncFrameError) -> Self {
        Self::Frame(error)
    }
}

impl From<serde_json::Error> for HandshakeError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// Writes one handshake message.
///
/// # Errors
///
/// Returns [`HandshakeError`] when the message exceeds 16 KiB or the stream
/// fails.
pub async fn write_message<W>(
    writer: &mut W,
    message: &SessionHandshakeMessage,
) -> Result<(), HandshakeError>
where
    W: AsyncWrite + Unpin,
{
    let json = serde_json::to_vec(message)?;
    write_json_frame(writer, &json, MAX_SIGNALING_PAYLOAD_BYTES).await?;
    Ok(())
}

/// Reads one handshake message.
///
/// # Errors
///
/// Returns [`HandshakeError`] on I/O failure or malformed JSON.
pub async fn read_message<R>(reader: &mut R) -> Result<SessionHandshakeMessage, HandshakeError>
where
    R: AsyncRead + Unpin,
{
    let payload = read_json_frame(reader, MAX_SIGNALING_PAYLOAD_BYTES).await?;
    serde_json::from_slice(&payload).map_err(HandshakeError::Json)
}

/// Viewer side: optionally claims a projection invitation, then waits for
/// `SESSION_OK`.
///
/// # Errors
///
/// Returns [`HandshakeError::Rejected`] when the host answers with `ERROR`,
/// or the frame/JSON errors.
pub async fn client_handshake<RW>(
    stream: &mut RW,
    projection_invitation_token: Option<&str>,
) -> Result<SessionHandshakeMessage, HandshakeError>
where
    RW: AsyncRead + AsyncWrite + Unpin,
{
    if let Some(token) = projection_invitation_token.filter(|token| !token.trim().is_empty()) {
        let claim = SessionHandshakeMessage {
            message_type: message_type::PROJECTION_CLAIM.to_owned(),
            projection_invitation_token: token.to_owned(),
            ..SessionHandshakeMessage::default()
        };
        write_message(stream, &claim).await?;
    }

    let handshake = read_message(stream).await?;
    match handshake.message_type.as_str() {
        message_type::SESSION_OK => Ok(handshake),
        message_type::ERROR => Err(HandshakeError::Rejected(handshake.error_message)),
        other => Err(HandshakeError::UnexpectedMessageType(other.to_owned())),
    }
}

/// Host side: reads a projection claim and requires it to be one.
///
/// # Errors
///
/// Returns [`HandshakeError::UnexpectedMessageType`] for any other message.
pub async fn server_read_projection_claim<R>(
    reader: &mut R,
) -> Result<SessionHandshakeMessage, HandshakeError>
where
    R: AsyncRead + Unpin,
{
    let claim = read_message(reader).await?;
    if claim.message_type != message_type::PROJECTION_CLAIM {
        return Err(HandshakeError::UnexpectedMessageType(claim.message_type));
    }
    Ok(claim)
}

/// Host side: sends a `SESSION_OK` handshake.
///
/// # Errors
///
/// Returns [`HandshakeError`] when the message exceeds 16 KiB or the stream
/// fails.
pub async fn server_send_ok<W>(
    writer: &mut W,
    handshake: &SessionHandshakeMessage,
) -> Result<(), HandshakeError>
where
    W: AsyncWrite + Unpin,
{
    debug_assert_eq!(handshake.message_type, message_type::SESSION_OK);
    write_message(writer, handshake).await
}

/// Host side: sends an `ERROR` handshake (best effort, like the reference).
///
/// # Errors
///
/// Returns [`HandshakeError`] when the stream fails.
pub async fn server_send_error<W>(writer: &mut W, error_message: &str) -> Result<(), HandshakeError>
where
    W: AsyncWrite + Unpin,
{
    let message = SessionHandshakeMessage {
        message_type: message_type::ERROR.to_owned(),
        error_message: error_message.to_owned(),
        ..SessionHandshakeMessage::default()
    };
    write_message(writer, &message).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use device_trust_domain::permissions::EffectiveSessionPermissions;
    use tokio::io::duplex;

    use super::*;

    fn session_ok() -> SessionHandshakeMessage {
        let mut message = SessionHandshakeMessage {
            message_type: message_type::SESSION_OK.to_owned(),
            session_id: "12345678-90ab-cdef-1234-567890abcdef".to_owned(),
            audio_token: "audio-token".to_owned(),
            control_token: "control-token".to_owned(),
            file_transfer_token: "file-token".to_owned(),
            host_fingerprint: "SHA256:AA".to_owned(),
            ..SessionHandshakeMessage::default()
        };
        message.apply_effective_permissions(EffectiveSessionPermissions {
            allow_remote_control: true,
            allow_source_switch: false,
            allow_file_transfer: true,
            allow_clipboard_sync: false,
        });
        message
    }

    #[tokio::test]
    async fn client_receives_session_ok() {
        let (client_stream, mut server_stream) = duplex(64 * 1024);
        let mut client_stream = client_stream;
        let expected = session_ok();

        let server = {
            let expected = expected.clone();
            tokio::spawn(async move { server_send_ok(&mut server_stream, &expected).await })
        };

        let handshake = client_handshake(&mut client_stream, None).await.unwrap();
        assert_eq!(handshake, expected);
        assert!(!handshake.effective_permissions().allow_source_switch);
        server.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn client_sends_projection_claim_first() {
        let (client_stream, mut server_stream) = duplex(64 * 1024);
        let mut client_stream = client_stream;

        let server = tokio::spawn(async move {
            let claim = server_read_projection_claim(&mut server_stream)
                .await
                .unwrap();
            assert_eq!(claim.projection_invitation_token, "invite-token");
            server_send_ok(&mut server_stream, &session_ok()).await
        });

        let handshake = client_handshake(&mut client_stream, Some("invite-token"))
            .await
            .unwrap();
        assert_eq!(handshake.message_type, message_type::SESSION_OK);
        server.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn error_handshake_is_rejected() {
        let (client_stream, mut server_stream) = duplex(64 * 1024);
        let mut client_stream = client_stream;

        let server = tokio::spawn(async move {
            server_send_error(&mut server_stream, "El dispositivo no está emparejado.").await
        });

        let error = client_handshake(&mut client_stream, None)
            .await
            .unwrap_err();
        assert!(matches!(error, HandshakeError::Rejected(reason) if reason.contains("emparejado")));
        server.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn unexpected_message_type_is_rejected() {
        let (client_stream, mut server_stream) = duplex(64 * 1024);
        let mut client_stream = client_stream;

        let server = tokio::spawn(async move {
            let message = SessionHandshakeMessage {
                message_type: message_type::PROVISIONAL_PAIRING.to_owned(),
                ..SessionHandshakeMessage::default()
            };
            write_message(&mut server_stream, &message).await
        });

        let error = client_handshake(&mut client_stream, None)
            .await
            .unwrap_err();
        assert!(matches!(error, HandshakeError::UnexpectedMessageType(_)));
        server.await.unwrap().unwrap();
    }
}
