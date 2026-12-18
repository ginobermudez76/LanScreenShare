//! LSS video frame I/O on the primary channel.
//!
//! Port of the receive loop of `TcpStreamClient` and the send side of
//! `TcpStreamServer`:
//!
//! - `LSS1`/`LSS2` frames: 32-byte header + payload;
//! - `LSSP` permission update: bitmask in the `width` field, no payload;
//! - `LSS0` end of stream.
//!
//! Deviation (documented): the reference logs an invalid magic and keeps
//! reading without consuming the declared payload, which desynchronizes the
//! stream. This port returns [`ChannelError::InvalidFrame`] so the caller can
//! close the connection instead.

use device_trust_domain::permissions::EffectiveSessionPermissions;
use screen_sharing_domain::protocol::{
    HEADER_SIZE, MAGIC_END, MAGIC_H264, MAGIC_JPEG, MAGIC_PERMISSIONS, MAX_PAYLOAD_SIZE,
    VideoHeader,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Decoded video-channel traffic.
#[derive(Clone, Debug, PartialEq)]
pub enum VideoChannelEvent {
    /// A media frame.
    Frame {
        /// Header as sent by the host.
        header: VideoHeader,
        /// Frame payload (JPEG or H.264).
        data: Vec<u8>,
    },
    /// Updated effective permissions.
    Permissions(EffectiveSessionPermissions),
    /// The host ended the transmission.
    EndOfStream,
}

/// Why a frame could not be read.
#[derive(Debug)]
pub enum ChannelError {
    /// The stream failed or closed.
    Io(std::io::Error),
    /// The header announced an unsupported magic or an invalid payload.
    InvalidFrame {
        /// Magic found.
        magic: u32,
        /// Declared payload length.
        data_length: i32,
    },
}

impl std::fmt::Display for ChannelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "video channel I/O error: {error}"),
            Self::InvalidFrame { magic, data_length } => {
                write!(
                    f,
                    "invalid video frame (magic 0x{magic:08X}, length {data_length})"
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

/// Why a frame could not be written.
#[derive(Debug)]
pub enum WriteError {
    /// The stream failed.
    Io(std::io::Error),
    /// `header.data_length` does not match the payload length.
    LengthMismatch {
        /// Declared length.
        header: i32,
        /// Actual payload length.
        data: usize,
    },
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "video channel I/O error: {error}"),
            Self::LengthMismatch { header, data } => {
                write!(
                    f,
                    "header length {header} does not match payload length {data}"
                )
            }
        }
    }
}

impl std::error::Error for WriteError {}

impl From<std::io::Error> for WriteError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Video channel over any async stream (after TLS + session handshake).
pub struct VideoChannel<S> {
    stream: S,
}

impl<S> VideoChannel<S> {
    /// Wraps an established stream.
    pub fn new(stream: S) -> Self {
        Self { stream }
    }

    /// Returns the underlying stream.
    pub fn into_inner(self) -> S {
        self.stream
    }
}

impl<S> VideoChannel<S>
where
    S: AsyncRead + Unpin,
{
    /// Reads the next meaningful event.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError`] on I/O failure or invalid frames.
    pub async fn next_event(&mut self) -> Result<VideoChannelEvent, ChannelError> {
        let mut header_bytes = [0_u8; HEADER_SIZE];
        self.stream.read_exact(&mut header_bytes).await?;
        let header = VideoHeader::parse(&header_bytes).ok_or(ChannelError::InvalidFrame {
            magic: 0,
            data_length: 0,
        })?;

        match header.magic {
            MAGIC_END => {
                if header.data_length != 0 {
                    return Err(ChannelError::InvalidFrame {
                        magic: header.magic,
                        data_length: header.data_length,
                    });
                }
                Ok(VideoChannelEvent::EndOfStream)
            }
            MAGIC_PERMISSIONS => {
                if header.data_length != 0 {
                    return Err(ChannelError::InvalidFrame {
                        magic: header.magic,
                        data_length: header.data_length,
                    });
                }
                // The bitmask travels in the width field.
                let Ok(bitmask) = u8::try_from(header.width & 0xFF) else {
                    return Err(ChannelError::InvalidFrame {
                        magic: header.magic,
                        data_length: header.data_length,
                    });
                };
                Ok(VideoChannelEvent::Permissions(
                    EffectiveSessionPermissions::from_bitmask(bitmask),
                ))
            }
            MAGIC_JPEG | MAGIC_H264 => {
                let Ok(length) = usize::try_from(header.data_length) else {
                    return Err(ChannelError::InvalidFrame {
                        magic: header.magic,
                        data_length: header.data_length,
                    });
                };
                if length == 0 || length > MAX_PAYLOAD_SIZE {
                    return Err(ChannelError::InvalidFrame {
                        magic: header.magic,
                        data_length: header.data_length,
                    });
                }
                let mut data = vec![0_u8; length];
                self.stream.read_exact(&mut data).await?;
                Ok(VideoChannelEvent::Frame { header, data })
            }
            _ => Err(ChannelError::InvalidFrame {
                magic: header.magic,
                data_length: header.data_length,
            }),
        }
    }
}

impl<S> VideoChannel<S>
where
    S: AsyncWrite + Unpin,
{
    /// Writes one media frame; `header.data_length` must equal `data.len()`.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError`] on I/O failure or a length mismatch.
    pub async fn write_frame(
        &mut self,
        header: &VideoHeader,
        data: &[u8],
    ) -> Result<(), WriteError> {
        let actual = i32::try_from(data.len()).unwrap_or(i32::MAX);
        if header.data_length != actual {
            return Err(WriteError::LengthMismatch {
                header: header.data_length,
                data: data.len(),
            });
        }
        self.stream.write_all(&header.serialize()).await?;
        self.stream.write_all(data).await?;
        self.stream.flush().await?;
        Ok(())
    }

    /// Writes a permission update packet.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError`] on I/O failure.
    pub async fn write_permissions(
        &mut self,
        permissions: EffectiveSessionPermissions,
    ) -> Result<(), WriteError> {
        let header = VideoHeader {
            magic: MAGIC_PERMISSIONS,
            data_length: 0,
            width: i32::from(permissions.to_bitmask()),
            ..VideoHeader::default()
        };
        self.stream.write_all(&header.serialize()).await?;
        self.stream.flush().await?;
        Ok(())
    }

    /// Writes the end-of-stream marker.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError`] on I/O failure.
    pub async fn write_end_of_stream(&mut self) -> Result<(), WriteError> {
        let header = VideoHeader {
            magic: MAGIC_END,
            ..VideoHeader::default()
        };
        self.stream.write_all(&header.serialize()).await?;
        self.stream.flush().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use screen_sharing_domain::protocol::{MAGIC_END, MAGIC_H264, MAGIC_PERMISSIONS};
    use tokio::io::duplex;

    use super::*;

    fn frame_header(data_length: i32) -> VideoHeader {
        VideoHeader {
            magic: MAGIC_H264,
            data_length,
            width: 1920,
            height: 1080,
            timestamp: 42,
            host_fps: 60,
            host_frame_time_ms: 16,
        }
    }

    #[tokio::test]
    async fn frames_round_trip() {
        let (stream_a, stream_b) = duplex(4096);
        let mut sender = VideoChannel::new(stream_a);
        let mut receiver = VideoChannel::new(stream_b);

        let header = frame_header(4);
        sender.write_frame(&header, &[9, 8, 7, 6]).await.unwrap();

        assert_eq!(
            receiver.next_event().await.unwrap(),
            VideoChannelEvent::Frame {
                header,
                data: vec![9, 8, 7, 6]
            }
        );
    }

    #[tokio::test]
    async fn permissions_and_end_of_stream_are_decoded() {
        let (stream_a, stream_b) = duplex(4096);
        let mut sender = VideoChannel::new(stream_a);
        let mut receiver = VideoChannel::new(stream_b);

        let permissions = EffectiveSessionPermissions {
            allow_remote_control: true,
            allow_source_switch: false,
            allow_file_transfer: true,
            allow_clipboard_sync: false,
        };
        sender.write_permissions(permissions).await.unwrap();
        sender.write_end_of_stream().await.unwrap();

        assert_eq!(
            receiver.next_event().await.unwrap(),
            VideoChannelEvent::Permissions(permissions)
        );
        assert_eq!(
            receiver.next_event().await.unwrap(),
            VideoChannelEvent::EndOfStream
        );
    }

    #[tokio::test]
    async fn invalid_magic_is_rejected() {
        let (stream_a, stream_b) = duplex(4096);
        let mut sender = VideoChannel::new(stream_a);
        let mut receiver = VideoChannel::new(stream_b);

        sender
            .stream
            .write_all(&[0xFF_u8; HEADER_SIZE])
            .await
            .unwrap();

        assert!(matches!(
            receiver.next_event().await,
            Err(ChannelError::InvalidFrame { .. })
        ));
    }

    #[tokio::test]
    async fn zero_length_frame_is_rejected() {
        let (stream_a, stream_b) = duplex(4096);
        let mut sender = VideoChannel::new(stream_a);
        let mut receiver = VideoChannel::new(stream_b);

        let header = frame_header(0);
        sender.stream.write_all(&header.serialize()).await.unwrap();

        assert!(matches!(
            receiver.next_event().await,
            Err(ChannelError::InvalidFrame { .. })
        ));
    }

    #[tokio::test]
    async fn permissions_packet_with_payload_is_rejected() {
        let (stream_a, stream_b) = duplex(4096);
        let mut sender = VideoChannel::new(stream_a);
        let mut receiver = VideoChannel::new(stream_b);

        let header = VideoHeader {
            magic: MAGIC_PERMISSIONS,
            data_length: 4,
            ..VideoHeader::default()
        };
        sender.stream.write_all(&header.serialize()).await.unwrap();

        assert!(matches!(
            receiver.next_event().await,
            Err(ChannelError::InvalidFrame { .. })
        ));
    }

    #[tokio::test]
    async fn end_of_stream_with_payload_is_rejected() {
        let (stream_a, stream_b) = duplex(4096);
        let mut sender = VideoChannel::new(stream_a);
        let mut receiver = VideoChannel::new(stream_b);

        let header = VideoHeader {
            magic: MAGIC_END,
            data_length: 1,
            ..VideoHeader::default()
        };
        sender.stream.write_all(&header.serialize()).await.unwrap();

        assert!(matches!(
            receiver.next_event().await,
            Err(ChannelError::InvalidFrame { .. })
        ));
    }

    #[tokio::test]
    async fn write_frame_validates_length() {
        let (stream_a, _stream_b) = duplex(64);
        let mut sender = VideoChannel::new(stream_a);
        let header = frame_header(4);
        assert!(matches!(
            sender.write_frame(&header, &[1, 2]).await,
            Err(WriteError::LengthMismatch { .. })
        ));
    }
}
