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

/// Builds the host announcement payload.
#[must_use]
pub fn build_host_broadcast_payload(
    local_ip: &str,
    pc_name: &str,
    remote_control_allowed: bool,
) -> String {
    format!(
        "{BROADCAST_MESSAGE_PREFIX}|{pc_name}|{local_ip}|{}",
        u8::from(remote_control_allowed)
    )
}

/// Builds the wireless display announcement payload.
#[must_use]
pub fn build_wireless_display_payload(
    local_ip: &str,
    pc_name: &str,
    signaling_port: i32,
    is_busy: bool,
) -> String {
    format!(
        "{WIRELESS_DISPLAY_PREFIX}|{pc_name}|{local_ip}|{signaling_port}|{}",
        u8::from(is_busy)
    )
}

/// Parses one received datagram into a device, filtering self messages.
#[must_use]
pub fn process_incoming_datagram(
    message: &str,
    remote_ip: &str,
    identity: &LocalIdentity<'_>,
    now_ms: i64,
) -> Option<DeviceInfo> {
    let parts: Vec<&str> = message.split('|').collect();
    if parts.len() < 3 {
        return None;
    }

    match parts[0] {
        BROADCAST_MESSAGE_PREFIX => parse_host_device(&parts, remote_ip, identity, now_ms),
        WIRELESS_DISPLAY_PREFIX => {
            parse_wireless_display_device(&parts, remote_ip, identity, now_ms)
        }
        _ => None,
    }
}

fn parse_host_device(
    parts: &[&str],
    remote_ip: &str,
    identity: &LocalIdentity<'_>,
    now_ms: i64,
) -> Option<DeviceInfo> {
    let sender_name = parts[1];
    let reported_ip = parts[2];
    if sender_name.trim().is_empty()
        || is_self_message(sender_name, reported_ip, remote_ip, identity)
    {
        return None;
    }

    let is_remote_control_allowed = parts.len() < 4 || parts[3] == "1";
    Some(DeviceInfo {
        name: sender_name.to_owned(),
        ip_address: resolve_final_ip(reported_ip, remote_ip),
        last_seen_ms: now_ms,
        is_remote_control_allowed,
        capabilities: DeviceCapabilities::SCREEN_HOST,
        ..DeviceInfo::default()
    })
}

fn parse_wireless_display_device(
    parts: &[&str],
    remote_ip: &str,
    identity: &LocalIdentity<'_>,
    now_ms: i64,
) -> Option<DeviceInfo> {
    if parts.len() < 4 {
        return None;
    }

    let sender_name = parts[1];
    let reported_ip = parts[2];
    if sender_name.trim().is_empty()
        || is_self_message(sender_name, reported_ip, remote_ip, identity)
    {
        return None;
    }

    let signaling_port = try_parse_valid_signaling_port(parts[3])?;
    let is_busy = parts.len() >= 5 && parts[4] == "1";

    Some(DeviceInfo {
        name: sender_name.to_owned(),
        ip_address: resolve_final_ip(reported_ip, remote_ip),
        last_seen_ms: now_ms,
        is_remote_control_allowed: false,
        capabilities: DeviceCapabilities::WIRELESS_DISPLAY,
        display_signaling_port: signaling_port,
        is_wireless_display_busy: is_busy,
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
pub fn resolve_final_ip(reported_ip: &str, remote_ip: &str) -> String {
    let is_reported_valid = !reported_ip.trim().is_empty()
        && reported_ip != "127.0.0.1"
        && !reported_ip.starts_with("169.254");

    if is_reported_valid {
        reported_ip.to_owned()
    } else {
        remote_ip.to_owned()
    }
}

/// Whether the datagram was sent by this machine.
#[must_use]
pub fn is_self_message(
    sender_name: &str,
    reported_ip: &str,
    remote_ip: &str,
    identity: &LocalIdentity<'_>,
) -> bool {
    if !sender_name.eq_ignore_ascii_case(identity.machine_name) {
        return false;
    }

    if reported_ip == "127.0.0.1" || remote_ip == "127.0.0.1" {
        return true;
    }

    identity
        .local_ips
        .iter()
        .any(|ip| ip == reported_ip || ip == remote_ip)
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

    #[test]
    fn payloads_match_reference_format() {
        assert_eq!(
            build_host_broadcast_payload("192.168.1.10", "PC-A", true),
            "LAN_SCREEN_SHARE_HOST|PC-A|192.168.1.10|1"
        );
        assert_eq!(
            build_host_broadcast_payload("192.168.1.10", "PC-A", false),
            "LAN_SCREEN_SHARE_HOST|PC-A|192.168.1.10|0"
        );
        assert_eq!(
            build_wireless_display_payload("10.0.0.5", "PC-B", 5005, true),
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
        for (payload, (name, ip, remote_control)) in cases {
            let device = process_incoming_datagram(payload, "192.168.1.55", &id, 1_000).unwrap();
            assert_eq!(
                (
                    device.name.as_str(),
                    device.ip_address.as_str(),
                    device.is_remote_control_allowed
                ),
                (name, ip, remote_control)
            );
        }
    }

    #[test]
    fn wireless_display_datagrams_are_discovered() {
        let empty: [String; 0] = [];
        let id = identity("TEST-HOST", &empty);
        let device = process_incoming_datagram(
            "LAN_SCREEN_SHARE_DISPLAY_V1|PC-B|10.0.0.40|5005|1",
            "10.0.0.41",
            &id,
            1_000,
        )
        .unwrap();
        assert!(device.is_wireless_display());
        assert_eq!(device.display_signaling_port, 5005);
        assert!(device.is_wireless_display_busy);
        assert!(!device.is_remote_control_allowed);

        // Invalid signaling ports are ignored.
        for bad_port in ["1023", "65536", "abc"] {
            let payload = format!("LAN_SCREEN_SHARE_DISPLAY_V1|PC-B|10.0.0.40|{bad_port}|0");
            assert!(process_incoming_datagram(&payload, "10.0.0.41", &id, 1_000).is_none());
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
            assert!(process_incoming_datagram(payload, "192.168.1.55", &id, 1_000).is_none());
        }
    }

    #[test]
    fn self_loopback_message_is_ignored() {
        let empty: [String; 0] = [];
        let id = identity("TEST-HOST", &empty);
        let payload = "LAN_SCREEN_SHARE_HOST|TEST-HOST|127.0.0.1|1";
        assert!(process_incoming_datagram(payload, "127.0.0.1", &id, 1_000).is_none());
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
            assert_eq!(resolve_final_ip(reported, remote), expected);
        }
    }

    #[test]
    fn is_self_message_distinguishes_local_and_remote_hosts() {
        let local_ips = ["10.0.0.2".to_owned()];
        let id = identity("TEST-HOST", &local_ips);

        assert!(!is_self_message(
            "OTHER-HOST-XYZ",
            "127.0.0.1",
            "127.0.0.1",
            &id
        ));
        assert!(is_self_message("TEST-HOST", "127.0.0.1", "10.0.0.2", &id));
        assert!(is_self_message("TEST-HOST", "10.0.0.2", "127.0.0.1", &id));
        assert!(!is_self_message(
            "TEST-HOST",
            "198.51.100.250",
            "198.51.100.251",
            &id
        ));
        assert!(is_self_message(
            "test-host",
            "10.0.0.2",
            "198.51.100.251",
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
