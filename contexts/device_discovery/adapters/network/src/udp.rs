//! UDP discovery transport (port 5000).
//!
//! Port of the socket layer of `LanScreenShare.Network.DiscoveryService`:
//! broadcast announcements and the listening loop. Interface enumeration
//! (which addresses to broadcast to) stays with the composition root, which
//! provides [`BroadcastTarget`]s.

use std::net::{IpAddr, SocketAddr};

use device_discovery_domain::device_info::DeviceInfo;
use device_discovery_domain::discovery::{
    HostBroadcast, IncomingDatagram, LocalIdentity, WirelessDisplayBroadcast,
    build_host_broadcast_payload, build_wireless_display_payload, process_incoming_datagram,
};
use shared_kernel::clock::{Clock, SystemClock};
use tokio::net::UdpSocket;

/// Maximum accepted discovery datagram size in bytes.
pub const MAX_DATAGRAM_BYTES: usize = 2048;

/// Windows `WinSock` error code `WSAEMSGSIZE` (datagram exceeded receive buffer).
const WSAEMSGSIZE: i32 = 10040;

/// One interface to broadcast on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BroadcastTarget {
    /// Address of the local interface.
    pub local_ip: IpAddr,
    /// Directed broadcast address of its subnet.
    pub broadcast_ip: IpAddr,
}

/// Announcement payload variant to broadcast across interfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiscoveryAnnouncement<'a> {
    /// Screen-sharing host broadcast.
    Host {
        /// Machine display name.
        pc_name: &'a str,
        /// Whether remote input control is currently allowed.
        remote_control_allowed: bool,
    },
    /// Wireless-display receiver broadcast.
    WirelessDisplay {
        /// Machine display name.
        pc_name: &'a str,
        /// Signaling TCP port.
        signaling_port: i32,
        /// Whether the receiver is currently busy projecting.
        is_busy: bool,
    },
}

impl DiscoveryAnnouncement<'_> {
    #[must_use]
    fn encode_for_interface(self, local_ip: IpAddr) -> String {
        match self {
            Self::Host {
                pc_name,
                remote_control_allowed,
            } => build_host_broadcast_payload(&HostBroadcast {
                local_ip,
                pc_name,
                remote_control_allowed,
            }),
            Self::WirelessDisplay {
                pc_name,
                signaling_port,
                is_busy,
            } => build_wireless_display_payload(&WirelessDisplayBroadcast {
                local_ip,
                pc_name,
                signaling_port,
                is_busy,
            }),
        }
    }
}

/// UDP socket used for discovery.
#[derive(Debug)]
pub struct DiscoverySocket {
    socket: UdpSocket,
}

impl DiscoverySocket {
    /// Binds the discovery port on every interface.
    ///
    /// # Errors
    ///
    /// Returns an I/O error when the port cannot be bound.
    pub async fn bind(port: u16) -> std::io::Result<Self> {
        Ok(Self {
            socket: UdpSocket::bind(("0.0.0.0", port)).await?,
        })
    }

    /// Binds an ephemeral port (senders and tests).
    ///
    /// # Errors
    ///
    /// Returns an I/O error when the socket cannot be bound.
    pub async fn bind_ephemeral() -> std::io::Result<Self> {
        Self::bind(0).await
    }

    /// Local address of the socket.
    ///
    /// # Errors
    ///
    /// Returns an I/O error when the address cannot be read.
    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    /// Enables or disables `SO_BROADCAST`.
    ///
    /// # Errors
    ///
    /// Returns an I/O error when the option cannot be set.
    pub fn set_broadcast(&self, enabled: bool) -> std::io::Result<()> {
        self.socket.set_broadcast(enabled)
    }

    /// Sends one UTF-8 datagram.
    ///
    /// # Errors
    ///
    /// Returns an I/O error when the datagram cannot be sent.
    pub async fn send_datagram(&self, message: &str, target: SocketAddr) -> std::io::Result<()> {
        self.socket.send_to(message.as_bytes(), target).await?;
        Ok(())
    }

    /// Receives one datagram, returning its text and source address.
    ///
    /// Invalid UTF-8 is replaced (the reference decodes with the replacement
    /// fallback too).
    ///
    /// # Errors
    ///
    /// Returns an I/O error when the socket fails.
    pub async fn recv_datagram(&self, buffer: &mut [u8]) -> std::io::Result<(String, IpAddr)> {
        let (read, remote) = self.socket.recv_from(buffer).await?;
        let message = String::from_utf8_lossy(&buffer[..read]).into_owned();
        Ok((message, remote.ip()))
    }

    /// Announces a host or wireless-display endpoint on every target, best
    /// effort like the reference.
    ///
    /// # Errors
    ///
    /// Returns the last send error, if any target failed.
    pub async fn send_announcement(
        &self,
        targets: &[BroadcastTarget],
        port: u16,
        announcement: DiscoveryAnnouncement<'_>,
    ) -> std::io::Result<()> {
        let mut last_error = None;
        for target in targets {
            let payload = announcement.encode_for_interface(target.local_ip);
            let destination = SocketAddr::new(target.broadcast_ip, port);
            if let Err(error) = self.send_datagram(&payload, destination).await {
                last_error = Some(error);
            }
        }
        last_error.map_or(Ok(()), Err)
    }
}

/// Listening loop that turns datagrams into discovered devices.
pub struct DiscoveryListener<C = SystemClock> {
    socket: DiscoverySocket,
    machine_name: String,
    local_ips: Vec<String>,
    clock: C,
}

impl DiscoveryListener<SystemClock> {
    /// Creates the listener over an already bound socket using [`SystemClock`].
    pub fn new(
        socket: DiscoverySocket,
        machine_name: impl Into<String>,
        local_ips: Vec<String>,
    ) -> Self {
        Self::with_clock(socket, machine_name, local_ips, SystemClock)
    }
}

impl<C: Clock> DiscoveryListener<C> {
    /// Creates the listener with an injected clock (deterministic tests).
    pub fn with_clock(
        socket: DiscoverySocket,
        machine_name: impl Into<String>,
        local_ips: Vec<String>,
        clock: C,
    ) -> Self {
        Self {
            socket,
            machine_name: machine_name.into(),
            local_ips,
            clock,
        }
    }

    /// Waits for the next valid device announcement, sampling the reception
    /// timestamp when each datagram arrives.
    ///
    /// Invalid, oversized, foreign or self datagrams are skipped, like the
    /// reference.
    ///
    /// # Errors
    ///
    /// Returns an I/O error when the socket fails for a non-truncation reason.
    pub async fn next_device(&self) -> std::io::Result<Option<DeviceInfo>> {
        // One extra byte lets Unix detect datagrams larger than MAX_DATAGRAM_BYTES;
        // on Windows, oversized UDP datagrams yield WSAEMSGSIZE (10040).
        let mut buffer = [0_u8; MAX_DATAGRAM_BYTES + 1];
        loop {
            let (read, remote) = match self.socket.socket.recv_from(&mut buffer).await {
                Ok(outcome) => outcome,
                Err(error) if is_oversized_datagram_error(&error) => continue,
                Err(error) => return Err(error),
            };
            if read > MAX_DATAGRAM_BYTES {
                continue;
            }
            let received_at_ms = self.clock.now_ms();
            let message = String::from_utf8_lossy(&buffer[..read]);
            let identity = LocalIdentity {
                machine_name: &self.machine_name,
                local_ips: &self.local_ips,
            };
            let incoming = IncomingDatagram {
                message: &message,
                remote_ip: remote.ip(),
                received_at_ms,
            };
            if let Some(device) = process_incoming_datagram(&incoming, &identity) {
                return Ok(Some(device));
            }
        }
    }
}

fn is_oversized_datagram_error(error: &std::io::Error) -> bool {
    error.raw_os_error() == Some(WSAEMSGSIZE)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::net::Ipv4Addr;

    use device_discovery_domain::discovery::BROADCAST_MESSAGE_PREFIX;
    use tokio::time::{Duration, timeout};

    use super::*;

    struct FixedClock(i64);

    impl Clock for FixedClock {
        fn now_ms(&self) -> i64 {
            self.0
        }
    }

    async fn socket_pair() -> (DiscoverySocket, DiscoverySocket) {
        let sender = DiscoverySocket::bind_ephemeral().await.unwrap();
        let receiver = DiscoverySocket::bind_ephemeral().await.unwrap();
        (sender, receiver)
    }

    fn loopback_addr(socket: &DiscoverySocket) -> SocketAddr {
        SocketAddr::new(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            socket.local_addr().unwrap().port(),
        )
    }

    #[tokio::test]
    async fn datagrams_round_trip_on_loopback() {
        let (sender, receiver) = socket_pair().await;
        sender
            .send_datagram("hello", loopback_addr(&receiver))
            .await
            .unwrap();

        let mut buffer = [0_u8; MAX_DATAGRAM_BYTES];
        let (message, remote_ip) = receiver.recv_datagram(&mut buffer).await.unwrap();
        assert_eq!(message, "hello");
        assert_eq!(remote_ip, IpAddr::V4(Ipv4Addr::LOCALHOST));
    }

    #[tokio::test]
    async fn listener_skips_garbage_and_oversized_datagrams_and_discovers_hosts() {
        let (sender, receiver) = socket_pair().await;
        let listener =
            DiscoveryListener::with_clock(receiver, "TEST-HOST", Vec::new(), FixedClock(4_200));
        let target = loopback_addr(&listener.socket);

        let oversized = "X".repeat(MAX_DATAGRAM_BYTES + 64);
        sender.send_datagram(&oversized, target).await.unwrap();
        sender.send_datagram("garbage", target).await.unwrap();
        sender
            .send_datagram("LAN_SCREEN_SHARE_HOST|PC-REMOTA|10.0.0.50|1", target)
            .await
            .unwrap();

        let device = timeout(Duration::from_secs(2), listener.next_device())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(device.name, "PC-REMOTA");
        assert_eq!(device.ip_address, "10.0.0.50");
        assert_eq!(device.last_seen_ms, 4_200);
        assert!(device.is_remote_control_allowed);
        assert!(device.supports_screen_host());
    }

    #[tokio::test]
    async fn broadcast_announcement_uses_the_domain_format() {
        let sender = DiscoverySocket::bind_ephemeral().await.unwrap();
        let receiver = DiscoverySocket::bind_ephemeral().await.unwrap();
        let port = receiver.local_addr().unwrap().port();
        let target = BroadcastTarget {
            local_ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
            broadcast_ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
        };

        sender
            .send_announcement(
                &[target],
                port,
                DiscoveryAnnouncement::Host {
                    pc_name: "HOST-PC",
                    remote_control_allowed: false,
                },
            )
            .await
            .unwrap();

        let mut buffer = [0_u8; MAX_DATAGRAM_BYTES];
        let (message, _) = receiver.recv_datagram(&mut buffer).await.unwrap();
        assert_eq!(
            message,
            format!("{BROADCAST_MESSAGE_PREFIX}|HOST-PC|127.0.0.1|0")
        );
    }

    #[tokio::test]
    async fn self_announcements_are_ignored() {
        let (sender, receiver) = socket_pair().await;
        let listener = DiscoveryListener::new(receiver, "TEST-HOST", Vec::new());
        let address = loopback_addr(&listener.socket);

        sender
            .send_datagram("LAN_SCREEN_SHARE_HOST|TEST-HOST|127.0.0.1|1", address)
            .await
            .unwrap();
        sender
            .send_datagram("LAN_SCREEN_SHARE_HOST|OTHER-PC|10.1.1.1|1", address)
            .await
            .unwrap();

        let device = timeout(Duration::from_secs(2), listener.next_device())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(device.name, "OTHER-PC");
    }
}
