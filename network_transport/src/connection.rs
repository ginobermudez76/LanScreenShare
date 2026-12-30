//! Shared mTLS connection options, reconnection backoff and peer identity helpers.
//!
//! Port of the common connection/backoff plumbing shared across the .NET
//! `*ClientConnectionOptions` and `StreamConnectionHelper` types.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::ServerName;
use shared_kernel::ids::{AttachmentTokenId, DeviceFingerprint, SessionId};
use tokio::net::TcpStream;

use crate::mtls::{HANDSHAKE_TIMEOUT, connect_tls_with_timeout};
use crate::tls::compute_fingerprint;

/// Client-side mTLS stream over TCP.
pub type ClientTlsStream = tokio_rustls::client::TlsStream<TcpStream>;
/// Server-side mTLS stream over TCP.
pub type ServerTlsStream = tokio_rustls::server::TlsStream<TcpStream>;

/// Exponential backoff policy for reconnecting channel clients.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReconnectPolicy {
    /// Maximum connection attempts (`>= 1`).
    pub max_attempts: u32,
    /// Delay before the first retry.
    pub initial_delay: Duration,
    /// Upper bound on the delay between retries.
    pub max_delay: Duration,
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            initial_delay: Duration::from_millis(100),
            max_delay: Duration::from_secs(2),
        }
    }
}

impl ReconnectPolicy {
    /// Policy that performs a single attempt with no retries.
    #[must_use]
    pub const fn no_retry() -> Self {
        Self {
            max_attempts: 1,
            initial_delay: Duration::ZERO,
            max_delay: Duration::ZERO,
        }
    }

    /// Computes the backoff delay after failed attempt `attempt` (0-indexed).
    #[must_use]
    pub fn delay_for_attempt(&self, attempt: u32) -> Duration {
        let shift = attempt.min(16);
        let factor = 1_u32.checked_shl(shift).unwrap_or(u32::MAX);
        self.initial_delay
            .saturating_mul(factor)
            .min(self.max_delay)
    }
}

/// Common mTLS and attachment options for channel clients.
#[derive(Clone)]
pub struct ChannelConnectionOptions {
    /// Remote host address (`ip:port`).
    pub address: SocketAddr,
    /// TLS server name used during the handshake.
    pub server_name: ServerName<'static>,
    /// Pinned mTLS client configuration.
    pub tls_config: Arc<rustls::ClientConfig>,
    /// Session identifier issued on channel 5001 (for secondary channels).
    pub session_id: Option<SessionId>,
    /// Single-use LSAT attachment token (for secondary channels).
    pub attachment_token: Option<AttachmentTokenId>,
    /// Per-attempt TCP + TLS handshake deadline.
    pub handshake_timeout: Duration,
    /// Retry/backoff policy when connecting.
    pub reconnect: ReconnectPolicy,
}

impl ChannelConnectionOptions {
    /// Builds connection options for `address` with default timeout and retry policy.
    #[must_use]
    pub fn new(address: SocketAddr, tls_config: Arc<rustls::ClientConfig>) -> Self {
        Self {
            address,
            server_name: server_name_for_addr(address),
            tls_config,
            session_id: None,
            attachment_token: None,
            handshake_timeout: HANDSHAKE_TIMEOUT,
            reconnect: ReconnectPolicy::default(),
        }
    }

    /// Attaches session and LSAT token credentials for secondary channels.
    #[must_use]
    pub fn with_attachment(
        mut self,
        session_id: SessionId,
        attachment_token: AttachmentTokenId,
    ) -> Self {
        self.session_id = Some(session_id);
        self.attachment_token = Some(attachment_token);
        self
    }

    /// Overrides the reconnect policy.
    #[must_use]
    pub const fn with_reconnect(mut self, reconnect: ReconnectPolicy) -> Self {
        self.reconnect = reconnect;
        self
    }
}

/// Builds a `ServerName` matching the IP address of `address`.
#[must_use]
pub fn server_name_for_addr(address: SocketAddr) -> ServerName<'static> {
    ServerName::IpAddress(address.ip().into())
}

/// Connects an mTLS client stream honoring `options.reconnect` and `options.handshake_timeout`.
///
/// # Errors
///
/// Returns the last I/O error if all configured attempts fail.
pub async fn connect_tls_with_reconnect(
    options: &ChannelConnectionOptions,
) -> std::io::Result<tokio_rustls::client::TlsStream<TcpStream>> {
    let attempts = options.reconnect.max_attempts.max(1);
    let mut last_error = None;

    for attempt in 0..attempts {
        match connect_tls_with_timeout(
            options.address,
            options.server_name.clone(),
            Arc::clone(&options.tls_config),
            options.handshake_timeout,
        )
        .await
        {
            Ok(stream) => return Ok(stream),
            Err(error) => {
                last_error = Some(error);
                sleep_before_retry(options, attempt, attempts).await;
            }
        }
    }

    Err(last_error.unwrap_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotConnected,
            "mTLS connection attempts exhausted",
        )
    }))
}

async fn sleep_before_retry(options: &ChannelConnectionOptions, attempt: u32, total_attempts: u32) {
    if attempt + 1 >= total_attempts {
        return;
    }
    let delay = options.reconnect.delay_for_attempt(attempt);
    if !delay.is_zero() {
        tokio::time::sleep(delay).await;
    }
}

/// Extracts the SHA-256 fingerprint of the authenticated client certificate on a server TLS stream.
#[must_use]
pub fn peer_fingerprint_from_server_stream(
    stream: &tokio_rustls::server::TlsStream<TcpStream>,
) -> Option<DeviceFingerprint> {
    let (_, server_conn) = stream.get_ref();
    let leaf = server_conn.peer_certificates()?.first()?;
    Some(DeviceFingerprint::new(compute_fingerprint(leaf.as_ref())))
}

/// Extracts the SHA-256 fingerprint of the authenticated server certificate on a client TLS stream.
#[must_use]
pub fn peer_fingerprint_from_client_stream(
    stream: &tokio_rustls::client::TlsStream<TcpStream>,
) -> Option<DeviceFingerprint> {
    let (_, client_conn) = stream.get_ref();
    let leaf = client_conn.peer_certificates()?.first()?;
    Some(DeviceFingerprint::new(compute_fingerprint(leaf.as_ref())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_exponentially_and_caps_at_max() {
        let policy = ReconnectPolicy {
            max_attempts: 5,
            initial_delay: Duration::from_millis(100),
            max_delay: Duration::from_millis(350),
        };
        assert_eq!(policy.delay_for_attempt(0), Duration::from_millis(100));
        assert_eq!(policy.delay_for_attempt(1), Duration::from_millis(200));
        assert_eq!(policy.delay_for_attempt(2), Duration::from_millis(350));
        assert_eq!(policy.delay_for_attempt(10), Duration::from_millis(350));
    }

    #[test]
    fn no_retry_policy_has_single_attempt_and_zero_delay() {
        let policy = ReconnectPolicy::no_retry();
        assert_eq!(policy.max_attempts, 1);
        assert_eq!(policy.delay_for_attempt(0), Duration::ZERO);
    }
}
