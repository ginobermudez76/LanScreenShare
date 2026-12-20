//! Network adapter for device discovery.
//!
//! UDP sockets (port 5000) for the rules in `device_discovery_domain`:
//! broadcast announcements and a listener that filters datagrams into
//! discovered devices.

pub mod udp;
