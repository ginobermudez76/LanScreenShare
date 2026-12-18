//! Async length-prefixed JSON frames over `AsyncRead`/`AsyncWrite`.
//!
//! Port of the async framing used by the .NET channels
//! (`StreamConnectionHelper.WriteJsonFrameAsync` / `ReadJsonFrameAsync`).
//! Works with any async stream (tokio TCP, TLS, in-memory duplex) so the
//! socket and TLS adapters stay outside the domain.

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::json_frame::{FrameError, LENGTH_PREFIX_SIZE};

/// Error of an async frame operation.
#[derive(Debug)]
pub enum AsyncFrameError {
    /// Frame-level validation failed.
    Frame(FrameError),
    /// The underlying stream failed.
    Io(std::io::Error),
}

impl From<FrameError> for AsyncFrameError {
    fn from(error: FrameError) -> Self {
        Self::Frame(error)
    }
}

impl From<std::io::Error> for AsyncFrameError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl std::fmt::Display for AsyncFrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Frame(error) => write!(f, "{error}"),
            Self::Io(error) => write!(f, "stream error: {error}"),
        }
    }
}

impl std::error::Error for AsyncFrameError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Frame(error) => Some(error),
            Self::Io(error) => Some(error),
        }
    }
}

/// Writes one length-prefixed frame and flushes the writer.
///
/// # Errors
///
/// Returns [`AsyncFrameError::Frame`] when the payload exceeds `max_bytes`
/// and [`AsyncFrameError::Io`] when the stream fails.
pub async fn write_json_frame<W>(
    writer: &mut W,
    payload: &[u8],
    max_bytes: usize,
) -> Result<(), AsyncFrameError>
where
    W: AsyncWrite + Unpin,
{
    let frame = crate::json_frame::encode(payload, max_bytes)?;
    writer.write_all(&frame).await?;
    writer.flush().await?;
    Ok(())
}

/// Reads one length-prefixed frame.
///
/// # Errors
///
/// Returns [`AsyncFrameError::Frame`] for empty or oversized declared
/// lengths and [`AsyncFrameError::Io`] when the stream fails or ends before
/// the payload is complete.
pub async fn read_json_frame<R>(
    reader: &mut R,
    max_bytes: usize,
) -> Result<Vec<u8>, AsyncFrameError>
where
    R: AsyncRead + Unpin,
{
    let mut prefix = [0_u8; LENGTH_PREFIX_SIZE];
    reader.read_exact(&mut prefix).await?;

    let length = u32::from_be_bytes(prefix);
    if length == 0 {
        return Err(FrameError::EmptyPayload.into());
    }
    let Ok(length) = usize::try_from(length) else {
        return Err(FrameError::LengthExceedsLimit {
            length,
            max: max_bytes,
        }
        .into());
    };
    if length > max_bytes {
        return Err(FrameError::LengthExceedsLimit {
            length: u32::try_from(length).unwrap_or(u32::MAX),
            max: max_bytes,
        }
        .into());
    }

    let mut payload = vec![0_u8; length];
    reader.read_exact(&mut payload).await?;
    Ok(payload)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use tokio::io::{AsyncWriteExt, duplex};

    use super::*;

    const MAX: usize = 16 * 1024;

    #[tokio::test]
    async fn round_trip_over_a_duplex_stream() {
        let (mut client, mut server) = duplex(1024);
        let payload = br#"{"Type":"SESSION_OK"}"#;

        let write = tokio::spawn(async move {
            write_json_frame(&mut client, payload, MAX).await.unwrap();
        });
        let received = read_json_frame(&mut server, MAX).await.unwrap();
        write.await.unwrap();

        assert_eq!(received, payload);
    }

    #[tokio::test]
    async fn oversized_payload_is_rejected_on_write() {
        let (mut client, _server) = duplex(1024);
        let payload = vec![0_u8; MAX + 1];
        let error = write_json_frame(&mut client, &payload, MAX)
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            AsyncFrameError::Frame(FrameError::PayloadTooLarge { .. })
        ));
    }

    #[tokio::test]
    async fn zero_length_is_rejected_on_read() {
        let (mut client, mut server) = duplex(16);
        client.write_all(&[0, 0, 0, 0]).await.unwrap();
        let error = read_json_frame(&mut server, MAX).await.unwrap_err();
        assert!(matches!(
            error,
            AsyncFrameError::Frame(FrameError::EmptyPayload)
        ));
    }

    #[tokio::test]
    async fn oversized_declared_length_is_rejected() {
        let (mut client, mut server) = duplex(16);
        let declared = u32::try_from(MAX).unwrap() + 1;
        client.write_all(&declared.to_be_bytes()).await.unwrap();
        let error = read_json_frame(&mut server, MAX).await.unwrap_err();
        assert!(matches!(
            error,
            AsyncFrameError::Frame(FrameError::LengthExceedsLimit { .. })
        ));
    }

    #[tokio::test]
    async fn truncated_payload_reports_io_error() {
        let (mut client, mut server) = duplex(16);
        client.write_all(&[0, 0, 0, 10, 1, 2]).await.unwrap();
        client.shutdown().await.unwrap();
        let error = read_json_frame(&mut server, MAX).await.unwrap_err();
        assert!(matches!(error, AsyncFrameError::Io(_)));
    }
}
