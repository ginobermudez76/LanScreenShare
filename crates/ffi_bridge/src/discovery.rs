//! Live LAN discovery (UDP 5000) behind the Flutter device list.
//!
//! [`DiscoveryService`] owns the Tokio runtime that listens for announcements
//! and [`DeviceDirectory`] keeps the peers heard recently. Listening is
//! passive: this module never announces the local device.

use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use device_discovery_domain::device_info::DeviceInfo;
use device_discovery_network::udp::{DiscoveryListener, DiscoverySocket};
use shared_kernel::clock::{Clock, SystemClock};
use tokio::runtime::{Builder, Runtime};
use tokio::task::JoinHandle;

use crate::dto::DiscoveredDeviceDto;

/// Peers announce every 3 s, so three missed announcements drop them.
const PEER_TTL_MS: i64 = 10_000;
/// Upper bound on remembered peers, since announcements are unauthenticated.
const MAX_PEERS: usize = 64;
/// Longest peer name shown in the UI, in characters.
const MAX_NAME_CHARS: usize = 64;
/// Video port of announced hosts; the announcement does not carry it.
const DEFAULT_STREAM_PORT: u16 = 5001;
/// Pause before listening again after the socket fails (e.g. network change).
const RETRY_DELAY: Duration = Duration::from_secs(2);

struct Peer {
    name: String,
    ip: IpAddr,
    hosting_seen_ms: Option<i64>,
    display_seen_ms: Option<i64>,
}

impl Peer {
    fn new(ip: IpAddr) -> Self {
        Self {
            name: String::new(),
            ip,
            hosting_seen_ms: None,
            display_seen_ms: None,
        }
    }

    fn is_alive(&self, now_ms: i64) -> bool {
        is_recent(self.hosting_seen_ms, now_ms) || is_recent(self.display_seen_ms, now_ms)
    }

    fn to_dto(&self, now_ms: i64) -> DiscoveredDeviceDto {
        DiscoveredDeviceDto {
            name: self.name.clone(),
            ip_address: self.ip.to_string(),
            stream_port: DEFAULT_STREAM_PORT,
            is_hosting: is_recent(self.hosting_seen_ms, now_ms),
            is_wireless_display_receiver: is_recent(self.display_seen_ms, now_ms),
        }
    }
}

/// Peers heard on the LAN plus the endpoints the user typed in.
#[derive(Default)]
pub struct DeviceDirectory {
    peers: Vec<Peer>,
    manual: Vec<DiscoveredDeviceDto>,
}

impl DeviceDirectory {
    /// Adds or replaces an endpoint entered by the user. It never expires.
    pub fn add_manual(&mut self, device: DiscoveredDeviceDto) {
        self.manual
            .retain(|existing| existing.ip_address != device.ip_address);
        self.manual.push(device);
    }

    /// Records one announcement, ignoring unusable addresses.
    pub fn record(&mut self, device: &DeviceInfo) {
        let Some(ip) = parse_peer_ip(&device.ip_address) else {
            return;
        };
        let now_ms = device.last_seen_ms;
        self.peers.retain(|peer| peer.is_alive(now_ms));
        let Some(peer) = self.peer_entry(ip) else {
            return;
        };
        peer.name = display_name(&device.name);
        if device.supports_screen_host() {
            peer.hosting_seen_ms = Some(now_ms);
        }
        if device.is_wireless_display() {
            peer.display_seen_ms = Some(now_ms);
        }
    }

    /// Lists live peers first, then manual endpoints that are not announced.
    #[must_use]
    pub fn snapshot(&self, now_ms: i64) -> Vec<DiscoveredDeviceDto> {
        let mut devices: Vec<DiscoveredDeviceDto> = self
            .peers
            .iter()
            .filter(|peer| peer.is_alive(now_ms))
            .map(|peer| peer.to_dto(now_ms))
            .collect();
        for manual in &self.manual {
            if !devices.iter().any(|d| d.ip_address == manual.ip_address) {
                devices.push(manual.clone());
            }
        }
        devices
    }

    fn peer_entry(&mut self, ip: IpAddr) -> Option<&mut Peer> {
        if let Some(index) = self.peers.iter().position(|peer| peer.ip == ip) {
            return self.peers.get_mut(index);
        }
        if self.peers.len() >= MAX_PEERS {
            return None;
        }
        self.peers.push(Peer::new(ip));
        self.peers.last_mut()
    }
}

struct ActiveListener {
    runtime: Runtime,
    task: JoinHandle<()>,
}

/// Starts and stops the UDP listener and exposes the devices it finds.
#[derive(Default)]
pub struct DiscoveryService {
    directory: Arc<Mutex<DeviceDirectory>>,
    listener: Mutex<Option<ActiveListener>>,
}

impl DiscoveryService {
    /// Starts listening on UDP `port`. Does nothing when already listening.
    ///
    /// # Errors
    ///
    /// Returns an I/O error when the runtime or the socket cannot be created.
    pub fn start(&self, port: u16) -> std::io::Result<()> {
        let mut active = lock(&self.listener);
        if active.is_some() {
            return Ok(());
        }
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("lss-discovery")
            .enable_io()
            .enable_time()
            .build()?;
        let socket = runtime.block_on(DiscoverySocket::bind(port))?;
        let task = runtime.spawn(listen(socket, port, Arc::clone(&self.directory)));
        *active = Some(ActiveListener { runtime, task });
        Ok(())
    }

    /// Stops listening and releases the UDP port before returning.
    pub fn stop(&self) {
        if let Some(ActiveListener { runtime, task }) = lock(&self.listener).take() {
            task.abort();
            let _ = runtime.block_on(task);
        }
    }

    /// Adds an endpoint entered by the user.
    pub fn add_manual(&self, device: DiscoveredDeviceDto) {
        lock(&self.directory).add_manual(device);
    }

    /// Lists the devices known right now.
    #[must_use]
    pub fn devices(&self) -> Vec<DiscoveredDeviceDto> {
        lock(&self.directory).snapshot(SystemClock.now_ms())
    }
}

async fn listen(socket: DiscoverySocket, port: u16, directory: Arc<Mutex<DeviceDirectory>>) {
    let mut current = Some(socket);
    loop {
        if let Some(socket) = current.take() {
            record_until_failure(socket, &directory).await;
        }
        tokio::time::sleep(RETRY_DELAY).await;
        current = DiscoverySocket::bind(port).await.ok();
    }
}

async fn record_until_failure(socket: DiscoverySocket, directory: &Mutex<DeviceDirectory>) {
    // The self-message filter needs no identity because nothing is announced here.
    let listener = DiscoveryListener::new(socket, "", Vec::new());
    while let Ok(received) = listener.next_device().await {
        if let Some(device) = received {
            lock(directory).record(&device);
        }
    }
}

fn is_recent(seen_ms: Option<i64>, now_ms: i64) -> bool {
    seen_ms.is_some_and(|seen| now_ms.saturating_sub(seen) <= PEER_TTL_MS)
}

fn parse_peer_ip(text: &str) -> Option<IpAddr> {
    let ip: IpAddr = text.trim().parse().ok()?;
    let is_broadcast = matches!(ip, IpAddr::V4(v4) if v4.is_broadcast());
    (!ip.is_unspecified() && !ip.is_multicast() && !is_broadcast).then_some(ip)
}

fn display_name(announced: &str) -> String {
    announced
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME_CHARS)
        .collect()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::net::UdpSocket;
    use std::time::Instant;

    use device_discovery_domain::device_info::DeviceCapabilities;

    use super::*;

    fn announcement(ip: &str, capabilities: DeviceCapabilities, seen_ms: i64) -> DeviceInfo {
        DeviceInfo {
            name: "PC-SALA".to_owned(),
            ip_address: ip.to_owned(),
            last_seen_ms: seen_ms,
            capabilities,
            ..DeviceInfo::default()
        }
    }

    fn manual(ip: &str) -> DiscoveredDeviceDto {
        DiscoveredDeviceDto {
            name: format!("Manual ({ip})"),
            ip_address: ip.to_owned(),
            stream_port: DEFAULT_STREAM_PORT,
            is_hosting: true,
            is_wireless_display_receiver: false,
        }
    }

    fn free_udp_port() -> u16 {
        let probe = UdpSocket::bind("0.0.0.0:0").unwrap();
        probe.local_addr().unwrap().port()
    }

    #[test]
    fn merges_both_roles_of_a_peer_and_expires_them_separately() {
        let mut directory = DeviceDirectory::default();
        directory.record(&announcement(
            "10.0.0.5",
            DeviceCapabilities::SCREEN_HOST,
            0,
        ));
        directory.record(&announcement(
            "10.0.0.5",
            DeviceCapabilities::WIRELESS_DISPLAY,
            8_000,
        ));

        let both = directory.snapshot(9_000);
        assert_eq!(both.len(), 1);
        assert!(both[0].is_hosting && both[0].is_wireless_display_receiver);

        let display_only = directory.snapshot(PEER_TTL_MS + 1);
        assert!(!display_only[0].is_hosting && display_only[0].is_wireless_display_receiver);

        assert_eq!(directory.snapshot(8_001 + PEER_TTL_MS).len(), 0);
    }

    #[test]
    fn announced_peers_replace_manual_entries_while_alive() {
        let mut directory = DeviceDirectory::default();
        directory.add_manual(manual("10.0.0.5"));
        directory.record(&announcement(
            "10.0.0.5",
            DeviceCapabilities::SCREEN_HOST,
            0,
        ));

        assert_eq!(directory.snapshot(0)[0].name, "PC-SALA");
        let later = directory.snapshot(PEER_TTL_MS + 1);
        assert_eq!(later, vec![manual("10.0.0.5")]);
    }

    #[test]
    fn ignores_unusable_addresses_and_cleans_names() {
        let mut directory = DeviceDirectory::default();
        for ip in ["not-an-ip", "0.0.0.0", "224.0.0.1", "255.255.255.255"] {
            directory.record(&announcement(ip, DeviceCapabilities::SCREEN_HOST, 0));
        }
        assert_eq!(directory.snapshot(0).len(), 0);

        let mut noisy = announcement("10.0.0.9", DeviceCapabilities::SCREEN_HOST, 0);
        noisy.name = format!("PC\n{}", "x".repeat(200));
        directory.record(&noisy);
        let name = directory.snapshot(0)[0].name.clone();
        assert!(name.starts_with("PCx"));
        assert_eq!(name.chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn caps_remembered_peers_and_frees_room_when_they_expire() {
        let mut directory = DeviceDirectory::default();
        for host in 0..=MAX_PEERS {
            let ip = format!("10.0.1.{host}");
            directory.record(&announcement(&ip, DeviceCapabilities::SCREEN_HOST, 0));
        }
        assert_eq!(directory.snapshot(0).len(), MAX_PEERS);

        let later = PEER_TTL_MS + 1;
        directory.record(&announcement(
            "10.0.2.1",
            DeviceCapabilities::SCREEN_HOST,
            later,
        ));
        assert_eq!(directory.snapshot(later).len(), 1);
    }

    #[test]
    fn service_lists_hosts_announced_over_udp_and_releases_the_port() {
        let port = free_udp_port();
        let service = DiscoveryService::default();
        service.start(port).unwrap();
        service.start(port).unwrap();

        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while service.devices().is_empty() && Instant::now() < deadline {
            sender
                .send_to(
                    b"LAN_SCREEN_SHARE_HOST|PC-SALA|192.168.1.50|1",
                    ("127.0.0.1", port),
                )
                .unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        let devices = service.devices();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].name, "PC-SALA");
        assert_eq!(devices[0].ip_address, "192.168.1.50");

        service.stop();
        UdpSocket::bind(("0.0.0.0", port)).unwrap();
    }

    #[test]
    fn service_reports_a_busy_port_and_can_retry() {
        let busy = UdpSocket::bind("0.0.0.0:0").unwrap();
        let port = busy.local_addr().unwrap().port();
        let service = DiscoveryService::default();

        assert!(service.start(port).is_err());
        drop(busy);
        service.start(port).unwrap();
        service.stop();
    }
}
