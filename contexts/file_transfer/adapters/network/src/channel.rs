//! LSFT packet I/O over an async stream.
//!
//! Ports the read/write halves of the .NET `TcpFileTransferServer` /
//! `TcpFileTransferClient`: a 9-byte header followed by JSON (control) or
//! structured binary (chunk) payloads.

use file_transfer_domain::packet::{
    FileTransferAcceptDto, FileTransferCancelDto, FileTransferCompleteDto, FileTransferOfferDto,
    FileTransferPacketType, FileTransferRejectDto, HEADER_SIZE, MAX_CONTROL_PAYLOAD_SIZE,
    MAX_PAYLOAD_SIZE, PacketError, encode_chunk_packet, encode_json_packet, parse_chunk_payload,
    parse_header, parse_json_payload,
};
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// A chunk with owned data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedChunkPayload {
    /// Transfer GUID in canonical text form.
    pub transfer_id: String,
    /// Byte offset in the file.
    pub offset: i64,
    /// Chunk data.
    pub data: Vec<u8>,
}

/// Decoded LSFT traffic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileTransferEvent {
    /// The sender proposes a file.
    Offer(FileTransferOfferDto),
    /// The receiver accepts.
    Accept(FileTransferAcceptDto),
    /// The receiver rejects.
    Reject(FileTransferRejectDto),
    /// A file chunk.
    Chunk(OwnedChunkPayload),
    /// Transfer finished.
    Complete(FileTransferCompleteDto),
    /// Transfer cancelled.
    Cancel(FileTransferCancelDto),
    /// Unknown packet type, kept for forward compatibility.
    Unknown {
        /// Wire type byte.
        packet_type: u8,
        /// Raw payload.
        payload: Vec<u8>,
    },
}

/// Why a packet could not be read or written.
#[derive(Debug)]
pub enum ChannelError {
    /// The stream failed or closed.
    Io(std::io::Error),
    /// The packet was invalid.
    Packet(PacketError),
    /// The declared payload length does not fit in memory.
    InvalidPayloadLength(u32),
}

impl std::fmt::Display for ChannelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "file transfer channel I/O error: {error}"),
            Self::Packet(error) => write!(f, "LSFT packet error: {error}"),
            Self::InvalidPayloadLength(length) => {
                write!(f, "invalid LSFT payload length: {length}")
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

impl From<PacketError> for ChannelError {
    fn from(error: PacketError) -> Self {
        Self::Packet(error)
    }
}

/// File transfer channel over any async stream.
pub struct FileTransferChannel<S> {
    stream: S,
}

impl<S> FileTransferChannel<S> {
    /// Wraps an established stream.
    pub fn new(stream: S) -> Self {
        Self { stream }
    }

    /// Returns the underlying stream.
    pub fn into_inner(self) -> S {
        self.stream
    }
}

impl<S> FileTransferChannel<S>
where
    S: AsyncRead + Unpin,
{
    /// Reads and decodes the next packet.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError`] on I/O failure or malformed packets.
    pub async fn next_event(&mut self) -> Result<FileTransferEvent, ChannelError> {
        let mut header_bytes = [0_u8; HEADER_SIZE];
        self.stream.read_exact(&mut header_bytes).await?;
        let header = parse_header(&header_bytes)?;

        let Ok(length) = usize::try_from(header.payload_length) else {
            return Err(ChannelError::InvalidPayloadLength(header.payload_length));
        };
        let max_allowed = match header.packet_type {
            FileTransferPacketType::Chunk => MAX_PAYLOAD_SIZE,
            _ => MAX_CONTROL_PAYLOAD_SIZE,
        };
        if length > max_allowed {
            return Err(ChannelError::InvalidPayloadLength(header.payload_length));
        }
        let mut payload = vec![0_u8; length];
        self.stream.read_exact(&mut payload).await?;

        let event = match header.packet_type {
            FileTransferPacketType::Offer => {
                FileTransferEvent::Offer(parse_json_payload(&payload)?)
            }
            FileTransferPacketType::Accept => {
                FileTransferEvent::Accept(parse_json_payload(&payload)?)
            }
            FileTransferPacketType::Reject => {
                FileTransferEvent::Reject(parse_json_payload(&payload)?)
            }
            FileTransferPacketType::Chunk => {
                let chunk = parse_chunk_payload(&payload)?;
                FileTransferEvent::Chunk(OwnedChunkPayload {
                    transfer_id: chunk.transfer_id,
                    offset: chunk.offset,
                    data: chunk.data.to_vec(),
                })
            }
            FileTransferPacketType::Complete => {
                FileTransferEvent::Complete(parse_json_payload(&payload)?)
            }
            FileTransferPacketType::Cancel => {
                FileTransferEvent::Cancel(parse_json_payload(&payload)?)
            }
            other @ FileTransferPacketType::Other(_) => FileTransferEvent::Unknown {
                packet_type: other.to_wire(),
                payload,
            },
        };
        Ok(event)
    }
}

impl<S> FileTransferChannel<S>
where
    S: AsyncWrite + Unpin,
{
    /// Sends an offer.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError`] on I/O failure.
    pub async fn send_offer(&mut self, offer: &FileTransferOfferDto) -> Result<(), ChannelError> {
        self.send_json(FileTransferPacketType::Offer, offer).await
    }

    /// Sends an acceptance.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError`] on I/O failure.
    pub async fn send_accept(&mut self, transfer_id: &str) -> Result<(), ChannelError> {
        self.send_json(
            FileTransferPacketType::Accept,
            &FileTransferAcceptDto {
                transfer_id: transfer_id.to_owned(),
            },
        )
        .await
    }

    /// Sends a rejection.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError`] on I/O failure.
    pub async fn send_reject(
        &mut self,
        transfer_id: &str,
        reason: &str,
    ) -> Result<(), ChannelError> {
        self.send_termination(FileTransferPacketType::Reject, transfer_id, reason)
            .await
    }

    /// Sends a completion notice.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError`] on I/O failure.
    pub async fn send_complete(&mut self, transfer_id: &str) -> Result<(), ChannelError> {
        self.send_json(
            FileTransferPacketType::Complete,
            &FileTransferCompleteDto {
                transfer_id: transfer_id.to_owned(),
            },
        )
        .await
    }

    /// Sends a cancellation.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError`] on I/O failure.
    pub async fn send_cancel(
        &mut self,
        transfer_id: &str,
        reason: &str,
    ) -> Result<(), ChannelError> {
        self.send_termination(FileTransferPacketType::Cancel, transfer_id, reason)
            .await
    }

    async fn send_termination(
        &mut self,
        packet_type: FileTransferPacketType,
        transfer_id: &str,
        reason: &str,
    ) -> Result<(), ChannelError> {
        #[derive(Serialize)]
        #[serde(rename_all = "PascalCase")]
        struct ReasonPayload<'a> {
            transfer_id: &'a str,
            reason: &'a str,
        }

        self.send_json(
            packet_type,
            &ReasonPayload {
                transfer_id,
                reason,
            },
        )
        .await
    }

    /// Sends one file chunk.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError`] on I/O failure or an invalid transfer id.
    pub async fn send_chunk(
        &mut self,
        transfer_id: &str,
        offset: i64,
        data: &[u8],
    ) -> Result<(), ChannelError> {
        let packet = encode_chunk_packet(transfer_id, offset, data)?;
        self.stream.write_all(&packet).await?;
        self.stream.flush().await?;
        Ok(())
    }

    async fn send_json<T: Serialize + Sync>(
        &mut self,
        packet_type: FileTransferPacketType,
        dto: &T,
    ) -> Result<(), ChannelError> {
        let packet = encode_json_packet(packet_type, dto)?;
        self.stream.write_all(&packet).await?;
        self.stream.flush().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use tokio::io::duplex;

    use super::*;

    const TRANSFER: &str = "12345678-90ab-cdef-1234-567890abcdef";

    #[tokio::test]
    async fn control_packets_round_trip() {
        let (stream_a, stream_b) = duplex(64 * 1024);
        let mut sender = FileTransferChannel::new(stream_a);
        let mut receiver = FileTransferChannel::new(stream_b);

        sender
            .send_offer(&FileTransferOfferDto {
                transfer_id: TRANSFER.to_owned(),
                file_name: "a.bin".to_owned(),
                file_size: 10,
            })
            .await
            .unwrap();
        sender.send_accept(TRANSFER).await.unwrap();
        sender.send_reject(TRANSFER, "Denied").await.unwrap();
        sender.send_complete(TRANSFER).await.unwrap();
        sender.send_cancel(TRANSFER, "Aborted").await.unwrap();

        assert!(matches!(
            receiver.next_event().await.unwrap(),
            FileTransferEvent::Offer(offer) if offer.file_name == "a.bin" && offer.file_size == 10
        ));
        assert!(matches!(
            receiver.next_event().await.unwrap(),
            FileTransferEvent::Accept(accept) if accept.transfer_id == TRANSFER
        ));
        assert!(matches!(
            receiver.next_event().await.unwrap(),
            FileTransferEvent::Reject(reject) if reject.reason == "Denied"
        ));
        assert!(matches!(
            receiver.next_event().await.unwrap(),
            FileTransferEvent::Complete(_)
        ));
        assert!(matches!(
            receiver.next_event().await.unwrap(),
            FileTransferEvent::Cancel(cancel) if cancel.reason == "Aborted"
        ));
    }

    #[tokio::test]
    async fn chunks_round_trip_with_offsets_and_empty_data() {
        let (stream_a, stream_b) = duplex(64 * 1024);
        let mut sender = FileTransferChannel::new(stream_a);
        let mut receiver = FileTransferChannel::new(stream_b);

        sender.send_chunk(TRANSFER, 0, &[1, 2, 3]).await.unwrap();
        sender.send_chunk(TRANSFER, 3, &[]).await.unwrap();

        assert_eq!(
            receiver.next_event().await.unwrap(),
            FileTransferEvent::Chunk(OwnedChunkPayload {
                transfer_id: TRANSFER.to_owned(),
                offset: 0,
                data: vec![1, 2, 3],
            })
        );
        assert_eq!(
            receiver.next_event().await.unwrap(),
            FileTransferEvent::Chunk(OwnedChunkPayload {
                transfer_id: TRANSFER.to_owned(),
                offset: 3,
                data: Vec::new(),
            })
        );
    }

    #[tokio::test]
    async fn unknown_packet_types_are_preserved() {
        let (stream_a, stream_b) = duplex(1024);
        let mut sender = FileTransferChannel::new(stream_a);
        let mut receiver = FileTransferChannel::new(stream_b);

        let header =
            file_transfer_domain::packet::encode_header(FileTransferPacketType::Other(99), 3);
        tokio::io::AsyncWriteExt::write_all(&mut sender.stream, &header)
            .await
            .unwrap();
        tokio::io::AsyncWriteExt::write_all(&mut sender.stream, &[7, 8, 9])
            .await
            .unwrap();

        assert_eq!(
            receiver.next_event().await.unwrap(),
            FileTransferEvent::Unknown {
                packet_type: 99,
                payload: vec![7, 8, 9],
            }
        );
    }

    #[tokio::test]
    async fn truncated_payload_reports_io_error() {
        let (stream_a, stream_b) = duplex(1024);
        let mut sender = FileTransferChannel::new(stream_a);
        let mut receiver = FileTransferChannel::new(stream_b);

        let header =
            file_transfer_domain::packet::encode_header(FileTransferPacketType::Accept, 10);
        tokio::io::AsyncWriteExt::write_all(&mut sender.stream, &header)
            .await
            .unwrap();
        drop(sender);

        assert!(matches!(
            receiver.next_event().await,
            Err(ChannelError::Io(_))
        ));
    }
}
