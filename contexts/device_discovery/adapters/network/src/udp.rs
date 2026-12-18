//! UDP discovery transport (port 5000).
//!
//! Port of the socket layer of `LanScreenShare.Network.DiscoveryService`:
//! broadcast announcements and the listening loop. Interface enumeration
//! (which addresses to broadcast to) stays with the composition root, which
//! provides [`BroadcastTarget`]s.

use std::net::{IpAddr, SocketAddr};

use device_discovery_domain::device_info::DeviceInfo;
use device_discovery_domain::discovery::{
    LocalIdentity, build_host_broadcast_payload, build_wireless_display_payload,
    process_incoming_datagram,
};
use tokio::net::UdpSocket;

/// Buffer size for discovery datagrams.
pub const MAX_DATAGRAM_BYTES: usize = 2048;

/// One interface to broadcast on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BroadcastTarget {
    /// Address of the local interface.
    pub local_ip: IpAddr,
    /// Directed broadcast address of its subnet.
    pub broadcast_ip: IpAddr,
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

    /// Announces this host on every target, best effort like the reference.
    ///
    /// # Errors
    ///
    /// Returns the last send error, if any target failed.
    pub async fn send_host_announcement(
        &self,
        targets: &[BroadcastTarget],
        pc_name: &str,
        remote_control_allowed: bool,
        port: u16,
    ) -> std::io::Result<()> {
        let messages = targets.iter().map(|target| {
            (
                build_host_broadcast_payload(
                    &target.local_ip.to_string(),
                    pc_name,
                    remote_control_allowed,
                ),
                SocketAddr::new(target.broadcast_ip, port),
            )
        });
        self.send_announcements(messages).await
    }

    /// Announces the wireless display endpoint on every target.
    ///
    /// # Errors
    ///
    /// Returns the last send error, if any target failed.
    pub async fn send_wireless_display_announcement(
        &self,
        targets: &[BroadcastTarget],
        pc_name: &str,
        signaling_port: i32,
        is_busy: bool,
        port: u16,
    ) -> std::io::Result<()> {
        let messages = targets.iter().map(|target| {
            (
                build_wireless_display_payload(
                    &target.local_ip.to_string(),
                    pc_name,
                    signaling_port,
                    is_busy,
                ),
                SocketAddr::new(target.broadcast_ip, port),
            )
        });
        self.send_announcements(messages).await
    }

    async fn send_announcements(
        &self,
        messages: impl Iterator<Item = (String, SocketAddr)>,
    ) -> std::io::Result<()> {
        let mut last_error = None;
        for (message, target) in messages {
            if let Err(error) = self.send_datagram(&message, target).await {
                last_error = Some(error);
            }
        }
        last_error.map_or(Ok(()), Err)
    }
}

/// Listening loop that turns datagrams into discovered devices.
pub struct DiscoveryListener {
    socket: DiscoverySocket,
    machine_name: String,
    local_ips: Vec<String>,
}

impl DiscoveryListener {
    /// Creates the listener over an already bound socket.
    pub fn new(
        socket: DiscoverySocket,
        machine_name: impl Into<String>,
        local_ips: Vec<String>,
    ) -> Self {
        Self {
            socket,
            machine_name: machine_name.into(),
            local_ips,
        }
    }

    /// Waits for the next valid device announcement.
    ///
    /// Invalid, foreign or self datagrams are skipped, like the reference.
    ///
    /// # Errors
    ///
    /// Returns an I/O error when the socket fails.
    pub async fn next_device(&self, now_ms: i64) -> std::io::Result<Option<DeviceInfo>> {
        let mut buffer = [0_u8; MAX_DATAGRAM_BYTES];
        loop {
            let (message, remote_ip) = self.socket.recv_datagram(&mut buffer).await?;
            let identity = LocalIdentity {
                machine_name: &self.machine_name,
                local_ips: &self.local_ips,
            };
            if let Some(device) =
                process_incoming_datagram(&message, &remote_ip.to_string(), &identity, now_ms)
            {
                return Ok(Some(device));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::net::Ipv4Addr;

    use device_discovery_domain::discovery::BROADCAST_MESSAGE_PREFIX;
    use tokio::time::{Duration, timeout};

    use super::*;

    async fn socket_pair() -> (DiscoverySocket, DiscoverySocket) {
        let sender = DiscoverySocket::bind_ephemeral().await.unwrap();
        let receiver = DiscoverySocket::bind_ephemeral().await.unwrap();
        (sender, receiver)
    }

    #[tokio::test]
    async fn datagrams_round_trip_on_loopback() {
        let (sender, receiver) = socket_pair().await;
        sender
            .send_datagram("hello", receiver.local_addr().unwrap())
            .await
            .unwrap();

        let mut buffer = [0_u8; MAX_DATAGRAM_BYTES];
        let (message, remote_ip) = receiver.recv_datagram(&mut buffer).await.unwrap();
        assert_eq!(message, "hello");
        assert_eq!(remote_ip, IpAddr::V4(Ipv4Addr::LOCALHOST));
    }

    #[tokio::test]
    async fn listener_skips_garbage_and_discovers_hosts() {
        let (sender, receiver) = socket_pair().await;
        let listener = DiscoveryListener::new(receiver, "TEST-HOST", Vec::new());

        sender
            .send_datagram(
                "LAN_SCREEN_SHARE_HOST|PC-REMOTA|10.0.0.50|1",
                listener.socket.local_addr().unwrap(),
            )
            .await
            .unwrap();
        sender
            .send_datagram("garbage", listener.socket.local_addr().unwrap())
            .await
            .unwrap();
        sender
            .send_datagram(
                "LAN_SCREEN_SHARE_HOST|PC-REMOTA|10.0.0.50|1",
                listener.socket.local_addr().unwrap(),
            )
            .await
            .unwrap();

        let device = timeout(Duration::from_secs(2), listener.next_device(1_000))
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(device.name, "PC-REMOTA");
        assert_eq!(device.ip_address, "10.0.0.50");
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
            .send_host_announcement(&[target], "HOST-PC", false, port)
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
        let address = listener.socket.local_addr().unwrap();

        sender
            .send_datagram("LAN_SCREEN_SHARE_HOST|TEST-HOST|127.0.0.1|1", address)
            .await
            .unwrap();
        sender
            .send_datagram("LAN_SCREEN_SHARE_HOST|OTHER-PC|10.1.1.1|1", address)
            .await
            .unwrap();

        let device = timeout(Duration::from_secs(2), listener.next_device(1_000))
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(device.name, "OTHER-PC");
    }
}
