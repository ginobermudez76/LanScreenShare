//! SAS pairing exchange on the primary channel (ADR-001 section 5.1).
//!
//! ```text
//! host   -> viewer  COMMIT   commitment to the host nonce
//! viewer -> host    NONCE    viewer nonce
//! host   -> viewer  REVEAL   host nonce
//!                   both users compare the six digits
//! viewer -> host    CONFIRM  (or ABORT)
//! host   -> viewer  SESSION_OK once its own user approves (or ERROR)
//! ```
//!
//! The code itself never travels: each end derives it from the certificates of
//! the TLS session and both nonces. Deadlines are up to the caller.

use device_trust_domain::handshake::{SessionHandshakeMessage, message_type, pairing_stage};
use device_trust_domain::pairing::{PairingCertificates, PairingNonce, compute_commitment};
use device_trust_domain::sas::{CURRENT_PROTOCOL_VERSION, PairingCredentials, Sas, compute_sas};
use shared_kernel::hex;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::session_handshake::{HandshakeError, client_handshake, read_message, write_message};

/// First answer of a host to a viewer.
#[derive(Debug)]
pub enum HostGreeting {
    /// The host already trusts this viewer.
    Session(Box<SessionHandshakeMessage>),
    /// The host wants to pair: go on with [`viewer_exchange`].
    Pairing(HostCommitment),
}

/// Commitment received from the host, kept until it reveals its nonce.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostCommitment(String);

/// Viewer side: reads whether the host opens a session or asks to pair.
///
/// # Errors
///
/// Returns [`HandshakeError`] when the host rejects the viewer or fails.
pub async fn viewer_read_greeting<R>(reader: &mut R) -> Result<HostGreeting, HandshakeError>
where
    R: AsyncRead + Unpin,
{
    let message = read_message(reader).await?;
    match message.message_type.as_str() {
        message_type::SESSION_OK => Ok(HostGreeting::Session(Box::new(message))),
        message_type::ERROR => Err(HandshakeError::Rejected(message.error_message)),
        message_type::PROVISIONAL_PAIRING if message.pairing_stage == pairing_stage::COMMIT => Ok(
            HostGreeting::Pairing(HostCommitment(message.pairing_commitment)),
        ),
        _ => Err(HandshakeError::UnexpectedMessageType(message.message_type)),
    }
}

/// Viewer side: swaps nonces and returns the code to show to the user.
///
/// # Errors
///
/// Returns [`HandshakeError::InvalidPairing`] when the revealed nonce does not
/// match the commitment, or the frame/JSON errors.
pub async fn viewer_exchange<RW>(
    stream: &mut RW,
    commitment: &HostCommitment,
    certificates: &PairingCertificates<'_>,
    viewer_nonce: &PairingNonce,
) -> Result<Sas, HandshakeError>
where
    RW: AsyncRead + AsyncWrite + Unpin,
{
    write_message(stream, &nonce_message(pairing_stage::NONCE, viewer_nonce)).await?;
    let host_nonce = read_nonce(stream, pairing_stage::REVEAL).await?;
    let expected = compute_commitment(certificates, &host_nonce);
    if hex::decode(&commitment.0).as_deref() != Some(expected.as_slice()) {
        return Err(HandshakeError::InvalidPairing(
            "the host nonce does not match its commitment",
        ));
    }
    derive_code(certificates, &host_nonce, viewer_nonce)
}

/// Viewer side: tells the host that the codes match and waits for its user.
///
/// # Errors
///
/// Returns [`HandshakeError::Rejected`] when the host declines.
pub async fn viewer_confirm<RW>(stream: &mut RW) -> Result<SessionHandshakeMessage, HandshakeError>
where
    RW: AsyncRead + AsyncWrite + Unpin,
{
    write_message(stream, &stage_message(pairing_stage::CONFIRM)).await?;
    client_handshake(stream, None).await
}

/// Viewer side: tells the host that the user rejected the code.
///
/// # Errors
///
/// Returns [`HandshakeError`] when the stream fails.
pub async fn viewer_abort<W>(writer: &mut W) -> Result<(), HandshakeError>
where
    W: AsyncWrite + Unpin,
{
    write_message(writer, &stage_message(pairing_stage::ABORT)).await
}

/// Host side: commits, swaps nonces and returns the code to show to the user.
///
/// # Errors
///
/// Returns [`HandshakeError`] when the viewer breaks the exchange or leaves.
pub async fn host_exchange<RW>(
    stream: &mut RW,
    certificates: &PairingCertificates<'_>,
    host_nonce: &PairingNonce,
) -> Result<Sas, HandshakeError>
where
    RW: AsyncRead + AsyncWrite + Unpin,
{
    let commit = SessionHandshakeMessage {
        pairing_commitment: hex::encode_lower(&compute_commitment(certificates, host_nonce)),
        ..stage_message(pairing_stage::COMMIT)
    };
    write_message(stream, &commit).await?;
    let viewer_nonce = read_nonce(stream, pairing_stage::NONCE).await?;
    write_message(stream, &nonce_message(pairing_stage::REVEAL, host_nonce)).await?;
    derive_code(certificates, host_nonce, &viewer_nonce)
}

/// Host side: waits until the viewer's user confirms the code.
///
/// The host must not trust the viewer before this returns and its own user
/// approves.
///
/// # Errors
///
/// Returns [`HandshakeError::PairingAborted`] when the viewer rejects the code.
pub async fn host_await_confirmation<R>(reader: &mut R) -> Result<(), HandshakeError>
where
    R: AsyncRead + Unpin,
{
    let message = read_pairing_message(reader).await?;
    match message.pairing_stage.as_str() {
        pairing_stage::CONFIRM => Ok(()),
        pairing_stage::ABORT => Err(HandshakeError::PairingAborted),
        _ => Err(HandshakeError::InvalidPairing("unexpected pairing stage")),
    }
}

fn stage_message(stage: &str) -> SessionHandshakeMessage {
    SessionHandshakeMessage {
        message_type: message_type::PROVISIONAL_PAIRING.to_owned(),
        pairing_stage: stage.to_owned(),
        ..SessionHandshakeMessage::default()
    }
}

fn nonce_message(stage: &str, nonce: &PairingNonce) -> SessionHandshakeMessage {
    SessionHandshakeMessage {
        pairing_nonce: hex::encode_lower(nonce),
        ..stage_message(stage)
    }
}

async fn read_pairing_message<R>(reader: &mut R) -> Result<SessionHandshakeMessage, HandshakeError>
where
    R: AsyncRead + Unpin,
{
    let message = read_message(reader).await?;
    match message.message_type.as_str() {
        message_type::PROVISIONAL_PAIRING => Ok(message),
        message_type::ERROR => Err(HandshakeError::Rejected(message.error_message)),
        _ => Err(HandshakeError::UnexpectedMessageType(message.message_type)),
    }
}

async fn read_nonce<R>(reader: &mut R, stage: &str) -> Result<PairingNonce, HandshakeError>
where
    R: AsyncRead + Unpin,
{
    let message = read_pairing_message(reader).await?;
    if message.pairing_stage != stage {
        return Err(HandshakeError::InvalidPairing("unexpected pairing stage"));
    }
    hex::decode(&message.pairing_nonce)
        .and_then(|bytes| PairingNonce::try_from(bytes).ok())
        .ok_or(HandshakeError::InvalidPairing("malformed nonce"))
}

fn derive_code(
    certificates: &PairingCertificates<'_>,
    host_nonce: &PairingNonce,
    viewer_nonce: &PairingNonce,
) -> Result<Sas, HandshakeError> {
    let credentials = PairingCredentials {
        host_cert_der: certificates.host_der,
        viewer_cert_der: certificates.viewer_der,
        host_nonce,
        viewer_nonce,
    };
    compute_sas(CURRENT_PROTOCOL_VERSION, &credentials)
        .map_err(|_| HandshakeError::InvalidPairing("missing certificate"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use tokio::io::{DuplexStream, duplex};

    use super::*;
    use crate::session_handshake::{server_send_error, server_send_ok};

    const HOST_NONCE: PairingNonce = [0x11; 16];
    const VIEWER_NONCE: PairingNonce = [0x22; 16];
    const CERTIFICATES: PairingCertificates<'static> = PairingCertificates {
        host_der: b"host-cert-der",
        viewer_der: b"viewer-cert-der",
    };

    async fn read_commitment(viewer: &mut DuplexStream) -> HostCommitment {
        match viewer_read_greeting(viewer).await.unwrap() {
            HostGreeting::Pairing(commitment) => commitment,
            HostGreeting::Session(_) => panic!("the host did not ask to pair"),
        }
    }

    /// Runs both ends up to the point where each user sees a code.
    async fn exchange(
        viewer_certificates: PairingCertificates<'static>,
    ) -> (
        DuplexStream,
        DuplexStream,
        Result<Sas, HandshakeError>,
        Result<Sas, HandshakeError>,
    ) {
        let (mut viewer, mut host) = duplex(64 * 1024);
        let (host_code, viewer_code) = tokio::join!(
            host_exchange(&mut host, &CERTIFICATES, &HOST_NONCE),
            async {
                let commitment = read_commitment(&mut viewer).await;
                viewer_exchange(
                    &mut viewer,
                    &commitment,
                    &viewer_certificates,
                    &VIEWER_NONCE,
                )
                .await
            }
        );
        (viewer, host, host_code, viewer_code)
    }

    #[tokio::test]
    async fn both_users_see_the_same_code_and_get_a_session() {
        let (mut viewer, mut host, host_code, viewer_code) = exchange(CERTIFICATES).await;
        assert_eq!(host_code.unwrap(), viewer_code.unwrap());

        let (session, confirmed) = tokio::join!(viewer_confirm(&mut viewer), async {
            host_await_confirmation(&mut host).await?;
            server_send_ok(&mut host, &SessionHandshakeMessage::default()).await
        });
        confirmed.unwrap();
        assert_eq!(session.unwrap().message_type, message_type::SESSION_OK);
    }

    #[tokio::test]
    async fn the_host_learns_that_the_viewer_rejected_the_code() {
        let (mut viewer, mut host, ..) = exchange(CERTIFICATES).await;
        viewer_abort(&mut viewer).await.unwrap();
        assert!(matches!(
            host_await_confirmation(&mut host).await,
            Err(HandshakeError::PairingAborted)
        ));
    }

    #[tokio::test]
    async fn the_viewer_learns_that_the_host_rejected_it() {
        let (mut viewer, mut host, ..) = exchange(CERTIFICATES).await;
        server_send_error(&mut host, "Emparejamiento rechazado")
            .await
            .unwrap();
        assert!(matches!(
            viewer_confirm(&mut viewer).await,
            Err(HandshakeError::Rejected(reason)) if reason == "Emparejamiento rechazado"
        ));
    }

    #[tokio::test]
    async fn a_commitment_made_for_other_certificates_is_refused() {
        let intercepted = PairingCertificates {
            host_der: b"attacker-cert-der",
            ..CERTIFICATES
        };
        let (.., viewer_code) = exchange(intercepted).await;
        assert!(matches!(
            viewer_code,
            Err(HandshakeError::InvalidPairing(_))
        ));
    }

    #[tokio::test]
    async fn a_host_that_changes_its_nonce_after_committing_is_refused() {
        let (mut viewer, mut host) = duplex(64 * 1024);
        let cheating_host = async {
            let commit = SessionHandshakeMessage {
                pairing_commitment: hex::encode_lower(&compute_commitment(
                    &CERTIFICATES,
                    &HOST_NONCE,
                )),
                ..stage_message(pairing_stage::COMMIT)
            };
            write_message(&mut host, &commit).await.unwrap();
            read_nonce(&mut host, pairing_stage::NONCE).await.unwrap();
            let other = nonce_message(pairing_stage::REVEAL, &[0x33; 16]);
            write_message(&mut host, &other).await.unwrap();
        };
        let ((), viewer_code) = tokio::join!(cheating_host, async {
            let commitment = read_commitment(&mut viewer).await;
            viewer_exchange(&mut viewer, &commitment, &CERTIFICATES, &VIEWER_NONCE).await
        });
        assert!(matches!(
            viewer_code,
            Err(HandshakeError::InvalidPairing(_))
        ));
    }

    #[tokio::test]
    async fn the_host_refuses_malformed_or_out_of_order_messages() {
        for message in [
            stage_message(pairing_stage::CONFIRM),
            SessionHandshakeMessage {
                pairing_nonce: "abcd".to_owned(),
                ..stage_message(pairing_stage::NONCE)
            },
            SessionHandshakeMessage::default(),
        ] {
            let (mut viewer, mut host) = duplex(64 * 1024);
            write_message(&mut viewer, &message).await.unwrap();
            assert!(
                host_exchange(&mut host, &CERTIFICATES, &HOST_NONCE)
                    .await
                    .is_err()
            );
        }
    }

    #[tokio::test]
    async fn an_already_trusted_viewer_gets_its_session() {
        let (mut viewer, mut host) = duplex(64 * 1024);
        server_send_ok(&mut host, &SessionHandshakeMessage::default())
            .await
            .unwrap();
        assert!(matches!(
            viewer_read_greeting(&mut viewer).await,
            Ok(HostGreeting::Session(_))
        ));
    }
}
