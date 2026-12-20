//! LSA1 packet I/O over an async stream.
//!
//! Port of the packet loop of the .NET `TcpAudioServer` / `TcpAudioClient`:
//! read the 28-byte header, validate it, read exactly `data_length` payload
//! bytes, and the reverse for sending. Connection management, broadcast and
//! attachment stay in the composition layer.

use audio_domain::protocol::{
    AudioHeader, CapturedAudioChunk, HEADER_SIZE, MAX_AUDIO_PAYLOAD_SIZE, serialize_packet,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Why a packet could not be read or written.
#[derive(Debug)]
pub enum ChannelError {
    /// The stream failed or closed.
    Io(std::io::Error),
    /// The header was invalid (bad magic, impossible length).
    InvalidHeader,
    /// Outgoing audio payload length is outside `1..=MAX_AUDIO_PAYLOAD_SIZE`.
    InvalidPayloadLength(usize),
}

impl std::fmt::Display for ChannelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "audio channel I/O error: {error}"),
            Self::InvalidHeader => f.write_str("invalid LSA1 packet header"),
            Self::InvalidPayloadLength(len) => {
                write!(
                    f,
                    "audio payload length {len} is outside 1..={MAX_AUDIO_PAYLOAD_SIZE}"
                )
            }
        }
    }
}

impl std::error::Error for ChannelError {}

impl From<std::io::Error> for ChannelError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// A duplex audio channel over any async stream.
pub struct AudioChannel<S> {
    stream: S,
}

impl<S> AudioChannel<S> {
    /// Wraps an established stream (after TLS and attachment).
    pub fn new(stream: S) -> Self {
        Self { stream }
    }

    /// Returns the underlying stream (e.g. to close it or split it).
    pub fn into_inner(self) -> S {
        self.stream
    }
}

impl<S> AudioChannel<S>
where
    S: AsyncRead + Unpin,
{
    /// Reads one audio chunk.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError::Io`] when the stream fails or closes, and
    /// [`ChannelError::InvalidHeader`] when the peer sends a malformed
    /// header.
    pub async fn read_chunk(&mut self) -> Result<CapturedAudioChunk, ChannelError> {
        let mut header_bytes = [0_u8; HEADER_SIZE];
        self.stream.read_exact(&mut header_bytes).await?;
        let header = AudioHeader::parse(&header_bytes).ok_or(ChannelError::InvalidHeader)?;

        let length =
            usize::try_from(header.data_length).map_err(|_| ChannelError::InvalidHeader)?;
        let mut data = vec![0_u8; length];
        self.stream.read_exact(&mut data).await?;

        Ok(CapturedAudioChunk {
            data,
            sample_rate: header.sample_rate,
            channels: i32::from(header.channels),
            bits_per_sample: i32::from(header.bits_per_sample),
            audio_format: header.audio_format,
            source: header.source,
            timestamp: header.timestamp,
        })
    }
}

impl<S> AudioChannel<S>
where
    S: AsyncWrite + Unpin,
{
    /// Writes one audio chunk.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError::InvalidPayloadLength`] when `chunk.data` is
    /// empty or exceeds [`MAX_AUDIO_PAYLOAD_SIZE`], or [`ChannelError::Io`]
    /// when the stream fails.
    pub async fn write_chunk(&mut self, chunk: &CapturedAudioChunk) -> Result<(), ChannelError> {
        if chunk.data.is_empty() || chunk.data.len() > MAX_AUDIO_PAYLOAD_SIZE {
            return Err(ChannelError::InvalidPayloadLength(chunk.data.len()));
        }
        let packet = serialize_packet(chunk, None);
        self.stream.write_all(&packet).await?;
        self.stream.flush().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use audio_domain::protocol::AudioSourceType;
    use tokio::io::duplex;

    use super::*;

    fn chunk() -> CapturedAudioChunk {
        CapturedAudioChunk {
            data: vec![10, 20, 30, 40],
            sample_rate: 48_000,
            channels: 2,
            bits_per_sample: 32,
            audio_format: 3,
            source: AudioSourceType::MICROPHONE,
            timestamp: 999,
        }
    }

    #[tokio::test]
    async fn chunks_round_trip_in_both_directions() {
        let (stream_a, stream_b) = duplex(4096);
        let mut a = AudioChannel::new(stream_a);
        let mut b = AudioChannel::new(stream_b);

        let sender = tokio::spawn(async move {
            a.write_chunk(&chunk()).await.unwrap();
            let received = a.read_chunk().await.unwrap();
            assert_eq!(received.data, vec![1, 2]);
            a
        });

        assert_eq!(b.read_chunk().await.unwrap(), chunk());
        b.write_chunk(&CapturedAudioChunk {
            data: vec![1, 2],
            ..CapturedAudioChunk::default()
        })
        .await
        .unwrap();
        sender.await.unwrap();
    }

    #[tokio::test]
    async fn invalid_header_is_rejected() {
        let (stream_a, stream_b) = duplex(64);
        let mut a = AudioChannel::new(stream_a);
        let mut b = AudioChannel::new(stream_b);

        let writer = tokio::spawn(async move {
            tokio::io::AsyncWriteExt::write_all(&mut a.stream, &[0xFF_u8; HEADER_SIZE])
                .await
                .unwrap();
        });

        assert!(matches!(
            b.read_chunk().await,
            Err(ChannelError::InvalidHeader)
        ));
        writer.await.unwrap();
    }

    #[tokio::test]
    async fn closed_stream_reports_io_error() {
        let (stream_a, stream_b) = duplex(64);
        drop(stream_a);
        let mut b = AudioChannel::new(stream_b);
        assert!(matches!(b.read_chunk().await, Err(ChannelError::Io(_))));
    }
}
