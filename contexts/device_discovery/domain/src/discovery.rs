//! UDP discovery datagram rules.
//!
//! Port of the pure logic of `LanScreenShare.Network.DiscoveryService`
//! (port 5000). Sockets, broadcast loops and interface enumeration are
//! transport adapters; this module owns the payload formats, the self-message
//! filter and the subnet math.
//!
//! Payloads are pipe-separated UTF-8:
//!
//! - host: `LAN_SCREEN_SHARE_HOST|<name>|<ip>|<remote-control 0|1>`
//!   (the fourth field is optional; legacy senders omit it)
//! - wireless display: `LAN_SCREEN_SHARE_DISPLAY_V1|<name>|<ip>|<signaling port>|<busy 0|1>`

use std::net::{IpAddr, Ipv4Addr};

use crate::device_info::{DeviceCapabilities, DeviceInfo};

/// UDP discovery port.
pub const DEFAULT_DISCOVERY_PORT: u16 = 5000;
/// Default wireless display signaling port.
pub const DEFAULT_DISPLAY_SIGNALING_PORT: i32 = 5005;
/// Prefix of host announcements.
pub const BROADCAST_MESSAGE_PREFIX: &str = "LAN_SCREEN_SHARE_HOST";
/// Prefix of wireless display announcements.
pub const WIRELESS_DISPLAY_PREFIX: &str = "LAN_SCREEN_SHARE_DISPLAY_V1";
/// Fallback subnet mask when the interface reports none.
pub const DEFAULT_SUBNET_MASK: Ipv4Addr = Ipv4Addr::new(255, 255, 255, 0);

/// Identity of the local machine, used to ignore our own broadcasts.
#[derive(Clone, Copy, Debug)]
pub struct LocalIdentity<'a> {
    /// Local machine name.
    pub machine_name: &'a str,
    /// Local interface addresses.
    pub local_ips: &'a [String],
}

/// Parameters of a host discovery broadcast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostBroadcast<'a> {
    /// Address of the local interface sending the datagram.
    pub local_ip: IpAddr,
    /// Machine display name.
    pub pc_name: &'a str,
    /// Whether remote input control is currently allowed.
    pub remote_control_allowed: bool,
}

/// Parameters of a wireless-display discovery broadcast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WirelessDisplayBroadcast<'a> {
    /// Address of the local interface sending the datagram.
    pub local_ip: IpAddr,
    /// Machine display name.
    pub pc_name: &'a str,
    /// Signaling TCP port.
    pub signaling_port: i32,
    /// Whether the receiver is currently busy projecting.
    pub is_busy: bool,
}

/// Received UDP discovery datagram with its transport metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IncomingDatagram<'a> {
    /// Raw UTF-8 datagram body.
    pub message: &'a str,
    /// Source IP reported by the UDP socket.
    pub remote_ip: IpAddr,
    /// Reception timestamp in Unix epoch milliseconds.
    pub received_at_ms: i64,
}

/// Sender identity extracted from a discovery datagram.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SenderAddress<'a> {
    /// Machine name declared inside the payload.
    pub sender_name: &'a str,
    /// IP address declared inside the payload.
    pub reported_ip: &'a str,
    /// Source IP reported by the UDP socket.
    pub remote_ip: IpAddr,
}

/// Builds the host announcement payload.
#[must_use]
pub fn build_host_broadcast_payload(announcement: &HostBroadcast<'_>) -> String {
    format!(
        "{BROADCAST_MESSAGE_PREFIX}|{}|{}|{}",
        announcement.pc_name,
        announcement.local_ip,
        u8::from(announcement.remote_control_allowed)
    )
}

/// Builds the wireless display announcement payload.
#[must_use]
pub fn build_wireless_display_payload(announcement: &WirelessDisplayBroadcast<'_>) -> String {
    format!(
        "{WIRELESS_DISPLAY_PREFIX}|{}|{}|{}|{}",
        announcement.pc_name,
        announcement.local_ip,
        announcement.signaling_port,
        u8::from(announcement.is_busy)
    )
}

/// Parses one received datagram into a device, filtering self messages.
#[must_use]
pub fn process_incoming_datagram(
    datagram: &IncomingDatagram<'_>,
    identity: &LocalIdentity<'_>,
) -> Option<DeviceInfo> {
    let parts: Vec<&str> = datagram.message.split('|').collect();
    if parts.len() < 3 {
        return None;
    }

    match parts[0] {
        BROADCAST_MESSAGE_PREFIX => {
            let mut device = base_discovered_device(
                &parts,
                datagram,
                identity,
                DeviceCapabilities::SCREEN_HOST,
            )?;
            device.is_remote_control_allowed = parts.len() < 4 || parts[3] == "1";
            Some(device)
        }
        WIRELESS_DISPLAY_PREFIX => {
            let signaling_port = try_parse_valid_signaling_port(parts.get(3)?)?;
            let mut device = base_discovered_device(
                &parts,
                datagram,
                identity,
                DeviceCapabilities::WIRELESS_DISPLAY,
            )?;
            device.is_remote_control_allowed = false;
            device.display_signaling_port = signaling_port;
            device.is_wireless_display_busy = parts.get(4).is_some_and(|flag| *flag == "1");
            Some(device)
        }
        _ => None,
    }
}

fn base_discovered_device(
    parts: &[&str],
    datagram: &IncomingDatagram<'_>,
    identity: &LocalIdentity<'_>,
    capabilities: DeviceCapabilities,
) -> Option<DeviceInfo> {
    let sender = SenderAddress {
        sender_name: parts[1],
        reported_ip: parts[2],
        remote_ip: datagram.remote_ip,
    };
    if sender.sender_name.trim().is_empty() || is_self_message(&sender, identity) {
        return None;
    }
    Some(DeviceInfo {
        name: sender.sender_name.to_owned(),
        ip_address: resolve_final_ip(sender.reported_ip, sender.remote_ip),
        last_seen_ms: datagram.received_at_ms,
        capabilities,
        ..DeviceInfo::default()
    })
}

fn try_parse_valid_signaling_port(raw_port: &str) -> Option<i32> {
    // int.TryParse accepts surrounding whitespace and a sign.
    let port: i32 = raw_port.trim().parse().ok()?;
    if !(1024..=65535).contains(&port) {
        return None;
    }
    Some(port)
}

/// Chooses the reported IP when usable, else the datagram source address.
#[must_use]
pub fn resolve_final_ip(reported_ip: &str, remote_ip: IpAddr) -> String {
    let is_reported_valid = !reported_ip.trim().is_empty()
        && reported_ip != "127.0.0.1"
        && !reported_ip.starts_with("169.254");

    if is_reported_valid {
        reported_ip.to_owned()
    } else {
        remote_ip.to_string()
    }
}

/// Whether the datagram was sent by this machine.
#[must_use]
pub fn is_self_message(sender: &SenderAddress<'_>, identity: &LocalIdentity<'_>) -> bool {
    if !sender
        .sender_name
        .eq_ignore_ascii_case(identity.machine_name)
    {
        return false;
    }

    let remote_text = sender.remote_ip.to_string();
    if sender.reported_ip == "127.0.0.1" || remote_text == "127.0.0.1" {
        return true;
    }

    identity
        .local_ips
        .iter()
        .any(|ip| ip == sender.reported_ip || *ip == remote_text)
}

/// Whether an address can be used as a broadcast source (IPv4, not loopback,
/// not link-local).
#[must_use]
pub fn is_eligible_ipv4(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(address) => !address.is_loopback() && !address.is_link_local(),
        IpAddr::V6(_) => false,
    }
}

/// Whether a mask is usable (present and neither `0.0.0.0` nor `255.255.255.255`).
#[must_use]
pub fn is_valid_subnet_mask(mask: Option<Ipv4Addr>) -> bool {
    mask.is_some_and(|mask| mask != Ipv4Addr::UNSPECIFIED && mask != Ipv4Addr::BROADCAST)
}

/// Returns the mask if valid, else [`DEFAULT_SUBNET_MASK`].
#[must_use]
pub fn normalize_mask(mask: Option<Ipv4Addr>) -> Ipv4Addr {
    if is_valid_subnet_mask(mask) {
        mask.unwrap_or(DEFAULT_SUBNET_MASK)
    } else {
        DEFAULT_SUBNET_MASK
    }
}

/// Computes the directed broadcast address of an interface.
///
/// Returns the global broadcast `255.255.255.255` for IPv6 addresses, like the
/// reference does for mismatched address families.
#[must_use]
pub fn calculate_broadcast_address(address: IpAddr, mask: Ipv4Addr) -> Ipv4Addr {
    match address {
        IpAddr::V4(ip) => {
            let ip = ip.octets();
            let mask = mask.octets();
            Ipv4Addr::new(
                ip[0] | (mask[0] ^ 255),
                ip[1] | (mask[1] ^ 255),
                ip[2] | (mask[2] ^ 255),
                ip[3] | (mask[3] ^ 255),
            )
        }
        IpAddr::V6(_) => Ipv4Addr::BROADCAST,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn identity<'a>(machine: &'a str, ips: &'a [String]) -> LocalIdentity<'a> {
        LocalIdentity {
            machine_name: machine,
            local_ips: ips,
        }
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn datagram<'a>(message: &'a str, remote: &str, received_at_ms: i64) -> IncomingDatagram<'a> {
        IncomingDatagram {
            message,
            remote_ip: ip(remote),
            received_at_ms,
        }
    }

    #[test]
    fn payloads_match_reference_format() {
        assert_eq!(
            build_host_broadcast_payload(&HostBroadcast {
                local_ip: ip("192.168.1.10"),
                pc_name: "PC-A",
                remote_control_allowed: true,
            }),
            "LAN_SCREEN_SHARE_HOST|PC-A|192.168.1.10|1"
        );
        assert_eq!(
            build_host_broadcast_payload(&HostBroadcast {
                local_ip: ip("192.168.1.10"),
                pc_name: "PC-A",
                remote_control_allowed: false,
            }),
            "LAN_SCREEN_SHARE_HOST|PC-A|192.168.1.10|0"
        );
        assert_eq!(
            build_wireless_display_payload(&WirelessDisplayBroadcast {
                local_ip: ip("10.0.0.5"),
                pc_name: "PC-B",
                signaling_port: 5005,
                is_busy: true,
            }),
            "LAN_SCREEN_SHARE_DISPLAY_V1|PC-B|10.0.0.5|5005|1"
        );
    }

    #[test]
    fn valid_host_formats_are_discovered() {
        let empty: [String; 0] = [];
        let id = identity("TEST-HOST", &empty);
        let cases = [
            (
                "LAN_SCREEN_SHARE_HOST|PC-REMOTA|192.168.1.50|1",
                ("PC-REMOTA", "192.168.1.50", true),
            ),
            (
                "LAN_SCREEN_SHARE_HOST|PC-VIEW-ONLY|10.0.0.25|0",
                ("PC-VIEW-ONLY", "10.0.0.25", false),
            ),
            (
                "LAN_SCREEN_SHARE_HOST|PC-LEGACY|10.0.0.30",
                ("PC-LEGACY", "10.0.0.30", true),
            ),
        ];
        for (payload, (name, addr, remote_control)) in cases {
            let device =
                process_incoming_datagram(&datagram(payload, "192.168.1.55", 1_000), &id).unwrap();
            assert_eq!(
                (
                    device.name.as_str(),
                    device.ip_address.as_str(),
                    device.is_remote_control_allowed
                ),
                (name, addr, remote_control)
            );
        }
    }

    #[test]
    fn wireless_display_datagrams_are_discovered() {
        let empty: [String; 0] = [];
        let id = identity("TEST-HOST", &empty);
        let device = process_incoming_datagram(
            &datagram(
                "LAN_SCREEN_SHARE_DISPLAY_V1|PC-B|10.0.0.40|5005|1",
                "10.0.0.41",
                1_000,
            ),
            &id,
        )
        .unwrap();
        assert!(device.is_wireless_display());
        assert_eq!(device.display_signaling_port, 5005);
        assert!(device.is_wireless_display_busy);
        assert!(!device.is_remote_control_allowed);

        // Invalid signaling ports are ignored.
        for bad_port in ["1023", "65536", "abc"] {
            let payload = format!("LAN_SCREEN_SHARE_DISPLAY_V1|PC-B|10.0.0.40|{bad_port}|0");
            assert!(
                process_incoming_datagram(&datagram(&payload, "10.0.0.41", 1_000), &id).is_none()
            );
        }
    }

    #[test]
    fn invalid_payloads_are_ignored() {
        let empty: [String; 0] = [];
        let id = identity("TEST-HOST", &empty);
        for payload in [
            "WRONG_PREFIX|PC|10.0.0.5|1",
            "LAN_SCREEN_SHARE_HOST|ONLY_TWO",
            "LAN_SCREEN_SHARE_DISPLAY_V1|PC|10.0.0.5",
            "LAN_SCREEN_SHARE_HOST||10.0.0.5|1",
            "",
        ] {
            assert!(
                process_incoming_datagram(&datagram(payload, "192.168.1.55", 1_000), &id).is_none()
            );
        }
    }

    #[test]
    fn self_loopback_message_is_ignored() {
        let empty: [String; 0] = [];
        let id = identity("TEST-HOST", &empty);
        let payload = "LAN_SCREEN_SHARE_HOST|TEST-HOST|127.0.0.1|1";
        assert!(process_incoming_datagram(&datagram(payload, "127.0.0.1", 1_000), &id).is_none());
    }

    #[test]
    fn resolve_final_ip_selects_valid_or_fallback() {
        let cases = [
            ("127.0.0.1", "192.168.1.99", "192.168.1.99"),
            ("169.254.12.34", "192.168.1.99", "192.168.1.99"),
            ("   ", "192.168.1.99", "192.168.1.99"),
            ("10.0.5.20", "192.168.1.99", "10.0.5.20"),
        ];
        for (reported, remote, expected) in cases {
            assert_eq!(resolve_final_ip(reported, ip(remote)), expected);
        }
    }

    #[test]
    fn is_self_message_distinguishes_local_and_remote_hosts() {
        let local_ips = ["10.0.0.2".to_owned()];
        let id = identity("TEST-HOST", &local_ips);

        let sender = |sender_name, reported_ip, remote| SenderAddress {
            sender_name,
            reported_ip,
            remote_ip: ip(remote),
        };

        assert!(!is_self_message(
            &sender("OTHER-HOST-XYZ", "127.0.0.1", "127.0.0.1"),
            &id
        ));
        assert!(is_self_message(
            &sender("TEST-HOST", "127.0.0.1", "10.0.0.2"),
            &id
        ));
        assert!(is_self_message(
            &sender("TEST-HOST", "10.0.0.2", "127.0.0.1"),
            &id
        ));
        assert!(!is_self_message(
            &sender("TEST-HOST", "198.51.100.250", "198.51.100.251"),
            &id
        ));
        assert!(is_self_message(
            &sender("test-host", "10.0.0.2", "198.51.100.251"),
            &id
        ));
    }

    #[test]
    fn is_eligible_ipv4_filters_loopback_apipa_and_ipv6() {
        let cases = [
            ("::1", false),
            ("127.0.0.1", false),
            ("169.254.1.10", false),
            ("192.168.10.5", true),
        ];
        for (text, expected) in cases {
            assert_eq!(is_eligible_ipv4(text.parse().unwrap()), expected);
        }
    }

    #[test]
    fn subnet_mask_helpers_normalize_and_calculate_broadcast() {
        assert!(!is_valid_subnet_mask(None));
        assert_eq!(
            normalize_mask(Some(Ipv4Addr::UNSPECIFIED)),
            Ipv4Addr::new(255, 255, 255, 0)
        );
        assert_eq!(
            calculate_broadcast_address(
                IpAddr::V4(Ipv4Addr::new(192, 168, 50, 42)),
                Ipv4Addr::new(255, 255, 255, 0)
            ),
            Ipv4Addr::new(192, 168, 50, 255)
        );
    }

    #[test]
    fn broadcast_of_mismatched_families_is_global() {
        assert!(!is_valid_subnet_mask(Some(Ipv4Addr::BROADCAST)));
        assert!(is_valid_subnet_mask(Some(Ipv4Addr::new(255, 255, 0, 0))));
        assert_eq!(
            calculate_broadcast_address(
                IpAddr::V6(std::net::Ipv6Addr::UNSPECIFIED),
                Ipv4Addr::new(255, 255, 255, 0)
            ),
            Ipv4Addr::BROADCAST
        );
    }
}
