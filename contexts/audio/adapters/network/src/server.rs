//! Server-side orchestration of one audio channel.
//!
//! Port of the connection registry, lifecycle and broadcast logic of
//! `LanScreenShare.Network.Streaming.TcpAudioServer`, without the TCP/TLS
//! accept loop (the caller provides an already-authenticated stream):
//!
//! - each connection performs the LSAT attachment handshake;
//! - a per-client writer task owns the write half, fed by a bounded channel
//!   (the Rust equivalent of the reference's send semaphore with timeout);
//! - the read half feeds [`AudioChannelEvent`]s to the application;
//! - [`AudioChannelServer::broadcast`] fans a chunk out to every client and
//!   drops clients whose queue is full or broken;
//! - terminating a session disconnects its clients.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use audio_domain::protocol::{CapturedAudioChunk, serialize_packet};
use device_trust_network::attachment::{
    ChannelAttachmentAuthority, HandshakeError, server_handshake,
};
use shared_kernel::ids::{DeviceFingerprint, SessionId};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;

use crate::channel::AudioChannel;

/// Buffered packets allowed per client before it is considered saturated.
pub const CLIENT_SEND_BUFFER: usize = 64;

/// Something that happened on the audio channel.
#[derive(Clone, Debug, PartialEq)]
pub enum AudioChannelEvent {
    /// A client attached successfully.
    ClientConnected {
        /// Connection identifier.
        client_id: String,
        /// Session it attached to.
        session_id: SessionId,
    },
    /// A client disconnected or was disconnected.
    ClientDisconnected {
        /// Connection identifier.
        client_id: String,
    },
    /// A chunk arrived from a client (e.g. viewer microphone).
    AudioReceived(CapturedAudioChunk),
}

/// Why a connection could not be served.
#[derive(Debug)]
pub enum ServeError {
    /// The attachment handshake failed.
    Handshake(HandshakeError),
}

impl std::fmt::Display for ServeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Handshake(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ServeError {}

impl From<HandshakeError> for ServeError {
    fn from(error: HandshakeError) -> Self {
        Self::Handshake(error)
    }
}

struct ClientContext {
    session_id: SessionId,
    sender: mpsc::Sender<Vec<u8>>,
}

/// Registry, lifecycle and broadcast of audio-channel clients.
pub struct AudioChannelServer {
    authority: Arc<dyn ChannelAttachmentAuthority>,
    events: mpsc::Sender<AudioChannelEvent>,
    clients: Arc<Mutex<HashMap<String, ClientContext>>>,
    next_client_id: AtomicU64,
}

impl AudioChannelServer {
    /// Creates a server that reports events through `events`.
    pub fn new(
        authority: Arc<dyn ChannelAttachmentAuthority>,
        events: mpsc::Sender<AudioChannelEvent>,
    ) -> Self {
        Self {
            authority,
            events,
            clients: Arc::new(Mutex::new(HashMap::new())),
            next_client_id: AtomicU64::new(0),
        }
    }

    /// Number of attached clients.
    #[must_use]
    pub fn connected_clients(&self) -> usize {
        self.lock_clients().len()
    }

    /// Serves one authenticated stream: attachment handshake, writer task and
    /// read loop. Returns when the peer disconnects.
    ///
    /// # Errors
    ///
    /// Returns [`ServeError`] when the attachment handshake fails; the
    /// connection is then closed by the caller (drop of the stream).
    pub async fn serve_connection<S>(
        &self,
        stream: S,
        peer_fingerprint: DeviceFingerprint,
    ) -> Result<SessionId, ServeError>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let mut stream = stream;
        let session_id = server_handshake(
            &mut stream,
            shared_kernel::channel::ChannelType::Audio,
            &peer_fingerprint,
            self.authority.as_ref(),
        )
        .await?;

        let client_id = format!(
            "client-{}",
            self.next_client_id.fetch_add(1, Ordering::SeqCst)
        );

        let (reader, writer) = tokio::io::split(stream);
        let (sender, receiver) = mpsc::channel::<Vec<u8>>(CLIENT_SEND_BUFFER);

        self.lock_clients().insert(
            client_id.clone(),
            ClientContext {
                session_id: session_id.clone(),
                sender,
            },
        );
        let _ = self
            .events
            .send(AudioChannelEvent::ClientConnected {
                client_id: client_id.clone(),
                session_id: session_id.clone(),
            })
            .await;

        let writer_task = Self::spawn_writer_task(writer, receiver);
        self.pump_incoming_audio(reader).await;

        self.lock_clients().remove(&client_id);
        writer_task.abort();
        let _ = self
            .events
            .send(AudioChannelEvent::ClientDisconnected { client_id })
            .await;

        Ok(session_id)
    }

    fn spawn_writer_task<W>(
        mut writer: W,
        mut receiver: mpsc::Receiver<Vec<u8>>,
    ) -> tokio::task::JoinHandle<()>
    where
        W: AsyncWrite + Unpin + Send + 'static,
    {
        tokio::spawn(async move {
            while let Some(packet) = receiver.recv().await {
                if writer.write_all(&packet).await.is_err() {
                    break;
                }
                let _ = writer.flush().await;
            }
        })
    }

    async fn pump_incoming_audio<R>(&self, reader: R)
    where
        R: AsyncRead + Unpin + Send + 'static,
    {
        let mut channel = AudioChannel::new(reader);
        while let Ok(chunk) = channel.read_chunk().await {
            if self
                .events
                .send(AudioChannelEvent::AudioReceived(chunk))
                .await
                .is_err()
            {
                break;
            }
        }
    }

    /// Sends a chunk to every attached client, dropping the ones whose queue
    /// is full or closed. Returns how many clients remain deliverable.
    pub fn broadcast(&self, chunk: &CapturedAudioChunk) -> usize {
        if chunk.data.is_empty() {
            return self.connected_clients();
        }
        let packet = serialize_packet(chunk, None);
        let mut clients = self.lock_clients();
        clients.retain(|_, context| context.sender.try_send(packet.clone()).is_ok());
        clients.len()
    }

    /// Disconnects every client attached to `session_id`.
    pub fn terminate_session(&self, session_id: &SessionId) {
        self.lock_clients()
            .retain(|_, context| context.session_id != *session_id);
    }

    /// Accepts mTLS audio connections on `listener` until `shutdown` signals `true`.
    pub async fn run_mtls_listener(
        self: &Arc<Self>,
        listener: tokio::net::TcpListener,
        tls_config: Arc<rustls::ServerConfig>,
        mut shutdown: tokio::sync::watch::Receiver<bool>,
    ) {
        loop {
            let accept_result = tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        break;
                    }
                    continue;
                }
                result = network_transport::mtls::accept_tls(&listener, Arc::clone(&tls_config)) => result,
            };

            let Ok((stream, _addr)) = accept_result else {
                continue;
            };
            let Some(fingerprint) =
                network_transport::connection::peer_fingerprint_from_server_stream(&stream)
            else {
                continue;
            };
            let server = Arc::clone(self);
            tokio::spawn(async move {
                let _ = server.serve_connection(stream, fingerprint).await;
            });
        }
    }

    fn lock_clients(&self) -> MutexGuard<'_, HashMap<String, ClientContext>> {
        self.clients.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use device_trust_domain::channel_attachment::ChannelAttachmentPayload;
    use device_trust_domain::token::{AttachmentStatus, ChannelAttachmentRequest};
    use device_trust_network::attachment::client_handshake;
    use shared_kernel::channel::ChannelType;
    use shared_kernel::ids::AttachmentTokenId;
    use tokio::io::duplex;

    use super::*;

    const PEER: &str = "SHA256:AA";
    const SESSION: &str = "12345678-90ab-cdef-1234-567890abcdef";

    struct FakeAuthority {
        status: AttachmentStatus,
    }

    impl ChannelAttachmentAuthority for FakeAuthority {
        fn try_attach_channel(&self, _request: &ChannelAttachmentRequest) -> AttachmentStatus {
            self.status
        }
    }

    fn attachment_payload() -> ChannelAttachmentPayload {
        ChannelAttachmentPayload {
            session_id: SessionId::new(SESSION),
            token_id: AttachmentTokenId::new("0123456789abcdef0123456789abcdef"),
            channel: ChannelType::Audio,
        }
    }

    fn chunk(data: &[u8]) -> CapturedAudioChunk {
        CapturedAudioChunk {
            data: data.to_vec(),
            ..CapturedAudioChunk::default()
        }
    }

    fn server(
        status: AttachmentStatus,
    ) -> (Arc<AudioChannelServer>, mpsc::Receiver<AudioChannelEvent>) {
        let (events_tx, events_rx) = mpsc::channel(16);
        let server = Arc::new(AudioChannelServer::new(
            Arc::new(FakeAuthority { status }),
            events_tx,
        ));
        (server, events_rx)
    }

    #[tokio::test]
    async fn client_attaches_sends_audio_and_receives_broadcasts() {
        let (server, mut events) = server(AttachmentStatus::Success);
        let (server_stream, mut client_stream) = duplex(64 * 1024);

        let serving = {
            let server = server.clone();
            tokio::spawn(async move {
                server
                    .serve_connection(server_stream, DeviceFingerprint::new(PEER))
                    .await
            })
        };

        let status = client_handshake(&mut client_stream, &attachment_payload())
            .await
            .unwrap();
        assert_eq!(status, AttachmentStatus::Success);

        match events.recv().await.unwrap() {
            AudioChannelEvent::ClientConnected { session_id, .. } => {
                assert_eq!(session_id, SessionId::new(SESSION));
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // Client -> server audio.
        let mut client_channel = AudioChannel::new(&mut client_stream);
        client_channel
            .write_chunk(&chunk(&[1, 2, 3]))
            .await
            .unwrap();
        match events.recv().await.unwrap() {
            AudioChannelEvent::AudioReceived(received) => {
                assert_eq!(received.data, vec![1, 2, 3]);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // Server -> client broadcast (writer task needs a moment to flush).
        assert_eq!(server.connected_clients(), 1);
        assert_eq!(server.broadcast(&chunk(&[9, 8])), 1);
        let received = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            client_channel.read_chunk(),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(received.data, vec![9, 8]);

        drop(client_stream);
        serving.await.unwrap().unwrap();
        match events.recv().await.unwrap() {
            AudioChannelEvent::ClientDisconnected { .. } => {}
            other => panic!("unexpected event: {other:?}"),
        }
        assert_eq!(server.connected_clients(), 0);
    }

    #[tokio::test]
    async fn rejected_attachment_closes_the_connection() {
        let (server, _events) = server(AttachmentStatus::TokenExpired);
        let (server_stream, mut client_stream) = duplex(1024);

        let serving = {
            let server = server.clone();
            tokio::spawn(async move {
                server
                    .serve_connection(server_stream, DeviceFingerprint::new(PEER))
                    .await
            })
        };

        let status = client_handshake(&mut client_stream, &attachment_payload())
            .await
            .unwrap();
        assert_eq!(status, AttachmentStatus::TokenExpired);
        assert!(serving.await.unwrap().is_err());
        assert_eq!(server.connected_clients(), 0);
    }

    #[tokio::test]
    async fn terminating_a_session_disconnects_its_clients() {
        let (server, mut events) = server(AttachmentStatus::Success);
        let (server_stream, mut client_stream) = duplex(64 * 1024);

        let serving = {
            let server = server.clone();
            tokio::spawn(async move {
                server
                    .serve_connection(server_stream, DeviceFingerprint::new(PEER))
                    .await
            })
        };

        client_handshake(&mut client_stream, &attachment_payload())
            .await
            .unwrap();
        let _ = events.recv().await.unwrap();

        server.terminate_session(&SessionId::new(SESSION));
        assert_eq!(server.connected_clients(), 0);

        // The writer task ends and the client stream closes.
        drop(client_stream);
        serving.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn broadcast_ignores_empty_payloads() {
        let (server, _events) = server(AttachmentStatus::Success);
        assert_eq!(server.broadcast(&chunk(&[])), 0);
    }
}
