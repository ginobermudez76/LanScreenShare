//! A device seen on the LAN.
//!
//! Port of `LanScreenShare.Core.Models.DeviceInfo`. The reference implements
//! `INotifyPropertyChanged` for Avalonia binding and exposes Spanish UI
//! labels; this port keeps only the data and derived booleans. Labels belong
//! to the Flutter layer.

/// Capabilities advertised by a discovered device (bit flags).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeviceCapabilities(u32);

impl DeviceCapabilities {
    /// No capability.
    pub const NONE: Self = Self(0);
    /// Can host a screen share.
    pub const SCREEN_HOST: Self = Self(1 << 0);
    /// Can receive a wireless display projection.
    pub const WIRELESS_DISPLAY: Self = Self(1 << 1);

    /// Wraps raw bits.
    #[must_use]
    pub fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    /// Raw bits.
    #[must_use]
    pub fn bits(self) -> u32 {
        self.0
    }

    /// Whether every flag of `other` is present.
    #[must_use]
    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Union of two flag sets.
    #[must_use]
    pub fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// A peer discovered through the UDP broadcast protocol.
#[allow(clippy::struct_excessive_bools)] // mirrors the reference device flags
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    /// Display name announced by the peer.
    pub name: String,
    /// Reachable IPv4 address.
    pub ip_address: String,
    /// Last announcement, Unix epoch milliseconds.
    pub last_seen_ms: i64,
    /// Whether the peer accepts remote control.
    pub is_remote_control_allowed: bool,
    /// Whether the local app is viewing this peer (UI state).
    pub is_viewing: bool,
    /// Whether the local app is extending to this peer (UI state).
    pub is_extending: bool,
    /// Advertised capabilities.
    pub capabilities: DeviceCapabilities,
    /// Signaling port for wireless display.
    pub display_signaling_port: i32,
    /// Whether the peer is already projecting something.
    pub is_wireless_display_busy: bool,
}

impl Default for DeviceInfo {
    fn default() -> Self {
        // Mirrors the C# property initializer.
        Self {
            name: String::new(),
            ip_address: String::new(),
            last_seen_ms: 0,
            is_remote_control_allowed: true,
            is_viewing: false,
            is_extending: false,
            capabilities: DeviceCapabilities::NONE,
            display_signaling_port: 0,
            is_wireless_display_busy: false,
        }
    }
}

impl DeviceInfo {
    /// Whether the peer can host a screen share.
    #[must_use]
    pub fn supports_screen_host(&self) -> bool {
        self.capabilities.contains(DeviceCapabilities::SCREEN_HOST)
    }

    /// Whether the peer can receive a wireless display projection.
    #[must_use]
    pub fn is_wireless_display(&self) -> bool {
        self.capabilities
            .contains(DeviceCapabilities::WIRELESS_DISPLAY)
    }

    /// Whether the "extend display" action is available.
    #[must_use]
    pub fn can_extend_to_device(&self) -> bool {
        cfg!(windows)
            && self.is_wireless_display()
            && (!self.is_wireless_display_busy || self.is_extending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_flags() {
        let caps = DeviceCapabilities::SCREEN_HOST.union(DeviceCapabilities::WIRELESS_DISPLAY);
        assert!(caps.contains(DeviceCapabilities::SCREEN_HOST));
        assert!(caps.contains(DeviceCapabilities::WIRELESS_DISPLAY));
        assert!(!DeviceCapabilities::NONE.contains(DeviceCapabilities::SCREEN_HOST));
        assert_eq!(caps.bits(), 0b11);
        assert_eq!(
            DeviceCapabilities::from_bits(0b01),
            DeviceCapabilities::SCREEN_HOST
        );
    }

    #[test]
    fn defaults_allow_remote_control() {
        assert!(DeviceInfo::default().is_remote_control_allowed);
    }
}
