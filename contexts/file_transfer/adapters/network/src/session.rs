//! Disk-backed peer session for LSFT file transfers.
//!
//! Port of `LanScreenShare.Network.Streaming.FileTransferPeerSession`. Files
//! are streamed directly from/to disk in [`DEFAULT_CHUNK_SIZE`] (64 KiB) chunks
//! without ever loading full files into RAM.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use file_transfer_domain::packet::{
    DEFAULT_CHUNK_SIZE, FileTransferCancelDto, FileTransferCompleteDto, FileTransferOfferDto,
};
use tokio::fs::File;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, SeekFrom};
use tokio::sync::{Mutex as AsyncMutex, mpsc, oneshot};

use crate::channel::{ChannelError, FileTransferChannel, FileTransferEvent, OwnedChunkPayload};
use crate::path_safety::resolve_unique_destination_path;

/// Minimum interval between intermediate progress notifications.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(200);
/// Default time to wait for the peer to accept an outbound offer.
pub const DEFAULT_OFFER_TIMEOUT: Duration = Duration::from_secs(20);

/// Progress snapshot for an active upload or download.
#[derive(Clone, Debug, PartialEq)]
pub struct FileTransferProgress {
    /// Transfer identifier (GUID).
    pub transfer_id: String,
    /// Original file name.
    pub file_name: String,
    /// Bytes transferred so far.
    pub bytes_transferred: u64,
    /// Total file size in bytes.
    pub total_bytes: u64,
    /// Estimated transfer throughput in bytes/second.
    pub speed_bytes_per_sec: f64,
    /// `true` for uploads, `false` for downloads.
    pub is_upload: bool,
}

/// Notification that a transfer finished successfully.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileTransferCompleted {
    /// Transfer identifier (GUID).
    pub transfer_id: String,
    /// Original file name.
    pub file_name: String,
    /// Local path (source for uploads, destination for downloads).
    pub file_path: PathBuf,
    /// File size in bytes.
    pub file_size: u64,
    /// `true` for uploads, `false` for downloads.
    pub is_upload: bool,
}

/// Notification that a transfer failed, was rejected, or was cancelled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileTransferError {
    /// Transfer identifier (GUID).
    pub transfer_id: String,
    /// Original file name.
    pub file_name: String,
    /// Human-readable error or rejection reason.
    pub message: String,
    /// `true` for uploads, `false` for downloads.
    pub is_upload: bool,
}

/// Lifecycle events emitted by [`FileTransferPeerSession`].
#[derive(Clone, Debug, PartialEq)]
pub enum FileTransferSessionEvent {
    /// Periodic progress update.
    Progress(FileTransferProgress),
    /// Transfer completed successfully.
    Completed(FileTransferCompleted),
    /// Transfer failed, was rejected, or was cancelled.
    Error(FileTransferError),
}

/// Authorization hook checked before accepting inbound file offers.
pub trait FileTransferAuthorizer: Send + Sync {
    /// Returns `true` when inbound file transfers are currently allowed.
    fn can_transfer_files(&self) -> bool;
}

/// Authorizer that permits all transfers.
#[derive(Clone, Copy, Debug, Default)]
pub struct AllowAllTransfers;

impl FileTransferAuthorizer for AllowAllTransfers {
    fn can_transfer_files(&self) -> bool {
        true
    }
}

/// Error returned when sending a file fails before or during transfer.
#[derive(Debug)]
pub enum SessionError {
    /// Local file or stream I/O error.
    Io(std::io::Error),
    /// LSFT framing or codec error.
    Channel(ChannelError),
    /// The file path has no valid file name.
    InvalidFileName,
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "file transfer I/O error: {error}"),
            Self::Channel(error) => write!(f, "{error}"),
            Self::InvalidFileName => f.write_str("file path has no valid file name"),
        }
    }
}

impl std::error::Error for SessionError {}

impl From<std::io::Error> for SessionError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ChannelError> for SessionError {
    fn from(error: ChannelError) -> Self {
        Self::Channel(error)
    }
}

struct ProgressTracker {
    started_at: Instant,
    last_report_at: Instant,
    last_report_bytes: u64,
}

impl ProgressTracker {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            started_at: now,
            last_report_at: now,
            last_report_bytes: 0,
        }
    }

    fn maybe_report(&mut self, current_bytes: u64, total_bytes: u64) -> Option<f64> {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_report_at);
        if elapsed < PROGRESS_INTERVAL && current_bytes < total_bytes {
            return None;
        }
        let secs = elapsed.as_secs_f64().max(0.001);
        let delta = current_bytes.saturating_sub(self.last_report_bytes);
        let _ = self.started_at;
        self.last_report_at = now;
        self.last_report_bytes = current_bytes;
        #[allow(clippy::cast_precision_loss)]
        Some((delta as f64) / secs)
    }
}

struct OutboundFileSpec<'a> {
    transfer_id: &'a str,
    file_path: &'a Path,
    file_name: &'a str,
    file_size: u64,
}

struct InboundTransfer {
    transfer_id: String,
    original_file_name: String,
    destination_path: PathBuf,
    file_size: u64,
    received_bytes: u64,
    current_offset: u64,
    file: File,
    progress: ProgressTracker,
}

/// Configuration for [`FileTransferPeerSession`].
pub struct SessionConfig {
    /// Directory where incoming files are written.
    pub download_dir: PathBuf,
    /// Authorization check for incoming offers.
    pub authorizer: Arc<dyn FileTransferAuthorizer>,
    /// Timeout when waiting for a remote peer to accept an offer.
    pub offer_timeout: Duration,
}

impl SessionConfig {
    /// Creates a config allowing all transfers into `download_dir`.
    #[must_use]
    pub fn new(download_dir: PathBuf) -> Self {
        Self {
            download_dir,
            authorizer: Arc::new(AllowAllTransfers),
            offer_timeout: DEFAULT_OFFER_TIMEOUT,
        }
    }
}

/// Bidirectional file transfer session over an established stream.
pub struct FileTransferPeerSession<W> {
    writer: AsyncMutex<FileTransferChannel<W>>,
    config: SessionConfig,
    events: mpsc::Sender<FileTransferSessionEvent>,
    inbound: AsyncMutex<HashMap<String, InboundTransfer>>,
    outbound_signals: Mutex<HashMap<String, oneshot::Sender<bool>>>,
}

impl<W> FileTransferPeerSession<W>
where
    W: AsyncWrite + Unpin + Send + 'static,
{
    /// Splits `stream` and returns the session handle plus the read half to
    /// pass to [`Self::run_incoming_loop`].
    pub fn new(
        writer: W,
        config: SessionConfig,
        events: mpsc::Sender<FileTransferSessionEvent>,
    ) -> Self {
        Self {
            writer: AsyncMutex::new(FileTransferChannel::new(writer)),
            config,
            events,
            inbound: AsyncMutex::new(HashMap::new()),
            outbound_signals: Mutex::new(HashMap::new()),
        }
    }

    /// Reads LSFT packets from `reader` until EOF or error, updating disk
    /// transfers and resolving outbound offer signals.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelError`] when the stream closes or a malformed packet
    /// arrives.
    pub async fn run_incoming_loop<R>(&self, reader: R) -> Result<(), ChannelError>
    where
        R: AsyncRead + Unpin,
    {
        let mut channel = FileTransferChannel::new(reader);
        loop {
            let event = channel.next_event().await?;
            self.handle_incoming_event(event).await?;
        }
    }

    async fn handle_incoming_event(&self, event: FileTransferEvent) -> Result<(), ChannelError> {
        match event {
            FileTransferEvent::Offer(offer) => self.handle_offer(offer).await,
            FileTransferEvent::Accept(accept) => {
                self.resolve_outbound_signal(&accept.transfer_id, true);
                Ok(())
            }
            FileTransferEvent::Reject(reject) => {
                self.resolve_outbound_signal(&reject.transfer_id, false);
                Ok(())
            }
            FileTransferEvent::Chunk(chunk) => self.handle_chunk(chunk).await,
            FileTransferEvent::Complete(complete) => {
                self.handle_complete(complete).await;
                Ok(())
            }
            FileTransferEvent::Cancel(cancel) => {
                self.handle_cancel(cancel).await;
                Ok(())
            }
            FileTransferEvent::Unknown { .. } => Ok(()),
        }
    }

    async fn handle_offer(&self, offer: FileTransferOfferDto) -> Result<(), ChannelError> {
        if offer.transfer_id.trim().is_empty() {
            return Ok(());
        }
        if !self.config.authorizer.can_transfer_files() {
            self.writer
                .lock()
                .await
                .send_reject(
                    &offer.transfer_id,
                    "Transferencia de archivos deshabilitada para este dispositivo.",
                )
                .await?;
            return Ok(());
        }

        let destination =
            resolve_unique_destination_path(&self.config.download_dir, &offer.file_name)?;
        let file = File::create(&destination).await?;
        let file_size = u64::try_from(offer.file_size).unwrap_or(0);

        let transfer = InboundTransfer {
            transfer_id: offer.transfer_id.clone(),
            original_file_name: offer.file_name.clone(),
            destination_path: destination,
            file_size,
            received_bytes: 0,
            current_offset: 0,
            file,
            progress: ProgressTracker::new(),
        };

        self.inbound
            .lock()
            .await
            .insert(offer.transfer_id.clone(), transfer);
        self.writer
            .lock()
            .await
            .send_accept(&offer.transfer_id)
            .await?;

        self.emit(FileTransferSessionEvent::Progress(FileTransferProgress {
            transfer_id: offer.transfer_id,
            file_name: offer.file_name,
            bytes_transferred: 0,
            total_bytes: file_size,
            speed_bytes_per_sec: 0.0,
            is_upload: false,
        }))
        .await;
        Ok(())
    }

    async fn handle_chunk(&self, chunk: OwnedChunkPayload) -> Result<(), ChannelError> {
        let Ok(offset) = u64::try_from(chunk.offset) else {
            return Ok(());
        };
        let progress_event = {
            let mut inbound_map = self.inbound.lock().await;
            let Some(transfer) = inbound_map.get_mut(&chunk.transfer_id) else {
                return Ok(());
            };
            write_chunk_to_file(transfer, offset, &chunk.data).await?
        };
        if let Some(event) = progress_event {
            self.emit(FileTransferSessionEvent::Progress(event)).await;
        }
        Ok(())
    }

    async fn handle_complete(&self, complete: FileTransferCompleteDto) {
        let removed = self.inbound.lock().await.remove(&complete.transfer_id);
        let Some(transfer) = removed else {
            return;
        };
        let _ = transfer.file.sync_all().await;
        drop(transfer.file);

        self.emit(FileTransferSessionEvent::Completed(FileTransferCompleted {
            transfer_id: transfer.transfer_id,
            file_name: transfer.original_file_name,
            file_path: transfer.destination_path,
            file_size: transfer.file_size,
            is_upload: false,
        }))
        .await;
    }

    async fn handle_cancel(&self, cancel: FileTransferCancelDto) {
        let removed = self.inbound.lock().await.remove(&cancel.transfer_id);
        let Some(transfer) = removed else {
            return;
        };
        drop(transfer.file);
        let _ = tokio::fs::remove_file(&transfer.destination_path).await;

        let message = if cancel.reason.trim().is_empty() {
            "Transferencia cancelada por el remitente.".to_owned()
        } else {
            cancel.reason
        };
        self.emit(FileTransferSessionEvent::Error(FileTransferError {
            transfer_id: transfer.transfer_id,
            file_name: transfer.original_file_name,
            message,
            is_upload: false,
        }))
        .await;
    }

    /// Streams a local file to the remote peer in 64 KiB chunks.
    ///
    /// Returns `Ok(true)` if the peer accepted and received the full file, or
    /// `Ok(false)` if the peer rejected or timed out the offer.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] on local file I/O or channel write failures.
    pub async fn send_file(
        &self,
        transfer_id: &str,
        file_path: &Path,
    ) -> Result<bool, SessionError> {
        let file_name = file_path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .ok_or(SessionError::InvalidFileName)?
            .to_owned();
        let metadata = tokio::fs::metadata(file_path).await?;
        let file_size = metadata.len();

        let accepted = self
            .offer_and_wait_acceptance(transfer_id, &file_name, file_size)
            .await?;
        if !accepted {
            self.emit(FileTransferSessionEvent::Error(FileTransferError {
                transfer_id: transfer_id.to_owned(),
                file_name,
                message: "El receptor rechazó la transferencia.".to_owned(),
                is_upload: true,
            }))
            .await;
            return Ok(false);
        }

        let spec = OutboundFileSpec {
            transfer_id,
            file_path,
            file_name: &file_name,
            file_size,
        };
        if let Err(error) = self.stream_file_chunks(&spec).await {
            let _ = self
                .writer
                .lock()
                .await
                .send_cancel(transfer_id, &error.to_string())
                .await;
            self.emit(FileTransferSessionEvent::Error(FileTransferError {
                transfer_id: transfer_id.to_owned(),
                file_name,
                message: error.to_string(),
                is_upload: true,
            }))
            .await;
            return Err(error);
        }

        Ok(true)
    }

    async fn offer_and_wait_acceptance(
        &self,
        transfer_id: &str,
        file_name: &str,
        file_size: u64,
    ) -> Result<bool, SessionError> {
        let (tx, rx) = oneshot::channel();
        self.lock_signals().insert(transfer_id.to_owned(), tx);

        let offer = FileTransferOfferDto {
            transfer_id: transfer_id.to_owned(),
            file_name: file_name.to_owned(),
            file_size: i64::try_from(file_size).unwrap_or(i64::MAX),
        };
        let send_result = self.writer.lock().await.send_offer(&offer).await;
        if let Err(error) = send_result {
            self.lock_signals().remove(transfer_id);
            return Err(SessionError::Channel(error));
        }

        let decision = tokio::time::timeout(self.config.offer_timeout, rx)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(false);
        self.lock_signals().remove(transfer_id);
        Ok(decision)
    }

    async fn stream_file_chunks(&self, spec: &OutboundFileSpec<'_>) -> Result<(), SessionError> {
        let mut file = File::open(spec.file_path).await?;
        let mut buffer = vec![0_u8; DEFAULT_CHUNK_SIZE];
        let mut offset: u64 = 0;
        let mut progress = ProgressTracker::new();

        loop {
            let read = file.read(&mut buffer).await?;
            if read == 0 {
                break;
            }
            let wire_offset = i64::try_from(offset).unwrap_or(i64::MAX);
            self.writer
                .lock()
                .await
                .send_chunk(spec.transfer_id, wire_offset, &buffer[..read])
                .await?;
            offset = offset.saturating_add(read as u64);

            if let Some(speed) = progress.maybe_report(offset, spec.file_size) {
                self.emit(FileTransferSessionEvent::Progress(FileTransferProgress {
                    transfer_id: spec.transfer_id.to_owned(),
                    file_name: spec.file_name.to_owned(),
                    bytes_transferred: offset,
                    total_bytes: spec.file_size,
                    speed_bytes_per_sec: speed,
                    is_upload: true,
                }))
                .await;
            }
        }

        self.writer
            .lock()
            .await
            .send_complete(spec.transfer_id)
            .await?;
        self.emit(FileTransferSessionEvent::Completed(FileTransferCompleted {
            transfer_id: spec.transfer_id.to_owned(),
            file_name: spec.file_name.to_owned(),
            file_path: spec.file_path.to_path_buf(),
            file_size: spec.file_size,
            is_upload: true,
        }))
        .await;
        Ok(())
    }

    fn resolve_outbound_signal(&self, transfer_id: &str, accepted: bool) {
        if let Some(tx) = self.lock_signals().remove(transfer_id) {
            let _ = tx.send(accepted);
        }
    }

    fn lock_signals(&self) -> MutexGuard<'_, HashMap<String, oneshot::Sender<bool>>> {
        self.outbound_signals
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    async fn emit(&self, event: FileTransferSessionEvent) {
        let _ = self.events.send(event).await;
    }
}

async fn write_chunk_to_file(
    transfer: &mut InboundTransfer,
    offset: u64,
    data: &[u8],
) -> std::io::Result<Option<FileTransferProgress>> {
    use tokio::io::AsyncWriteExt;

    if transfer.current_offset != offset {
        transfer.file.seek(SeekFrom::Start(offset)).await?;
        transfer.current_offset = offset;
    }
    transfer.file.write_all(data).await?;
    transfer.current_offset = transfer.current_offset.saturating_add(data.len() as u64);
    transfer.received_bytes = transfer.received_bytes.saturating_add(data.len() as u64);

    let progress = transfer
        .progress
        .maybe_report(transfer.received_bytes, transfer.file_size)
        .map(|speed| FileTransferProgress {
            transfer_id: transfer.transfer_id.clone(),
            file_name: transfer.original_file_name.clone(),
            bytes_transferred: transfer.received_bytes,
            total_bytes: transfer.file_size,
            speed_bytes_per_sec: speed,
            is_upload: false,
        });
    Ok(progress)
}
