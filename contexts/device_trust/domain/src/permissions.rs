//! Device permission model.
//!
//! Two layers exist in the reference implementation:
//!
//! - [`DevicePermissions`]: what a paired device is allowed to do, persisted
//!   per device and editable by the user.
//! - [`EffectiveSessionPermissions`]: what a live session may actually do
//!   right now, after intersecting device permissions with the host's global
//!   switches and the remote-control state.

/// How a paired device is admitted on reconnect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceAccessMode {
    /// Admit automatically.
    #[default]
    Auto,
    /// Ask the user on every connection.
    AskEveryTime,
}

/// Persistent permissions granted to a paired device.
#[allow(clippy::struct_excessive_bools)] // mirrors the wire permission flags
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DevicePermissions {
    /// Reconnect policy.
    pub access_mode: DeviceAccessMode,
    /// Allow injecting keyboard and mouse input.
    pub allow_remote_control: bool,
    /// Allow switching the shared capture source.
    pub allow_source_switch: bool,
    /// Allow syncing the clipboard.
    pub allow_clipboard_sync: bool,
    /// Allow sending and receiving files.
    pub allow_file_transfer: bool,
}

impl Default for DevicePermissions {
    fn default() -> Self {
        Self {
            access_mode: DeviceAccessMode::Auto,
            allow_remote_control: true,
            allow_source_switch: true,
            allow_clipboard_sync: true,
            allow_file_transfer: true,
        }
    }
}

/// Permissions a live session actually holds.
#[allow(clippy::struct_excessive_bools)] // mirrors the wire permission flags
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectiveSessionPermissions {
    /// Whether remote control may be granted.
    pub allow_remote_control: bool,
    /// Whether the capture source may be switched.
    pub allow_source_switch: bool,
    /// Whether files may be transferred.
    pub allow_file_transfer: bool,
    /// Whether the clipboard may be synchronized.
    pub allow_clipboard_sync: bool,
}

impl Default for EffectiveSessionPermissions {
    fn default() -> Self {
        Self::all_allowed()
    }
}

impl EffectiveSessionPermissions {
    /// Everything allowed.
    #[must_use]
    pub const fn all_allowed() -> Self {
        Self {
            allow_remote_control: true,
            allow_source_switch: true,
            allow_file_transfer: true,
            allow_clipboard_sync: true,
        }
    }

    /// Combines session permissions with the host's global switches.
    #[must_use]
    pub fn intersect_with(self, host_globals: Self) -> Self {
        Self {
            allow_remote_control: self.allow_remote_control && host_globals.allow_remote_control,
            allow_source_switch: self.allow_source_switch && host_globals.allow_source_switch,
            allow_file_transfer: self.allow_file_transfer && host_globals.allow_file_transfer,
            allow_clipboard_sync: self.allow_clipboard_sync && host_globals.allow_clipboard_sync,
        }
    }

    /// Packs the permissions into the wire bitmask.
    ///
    /// Bit 0: remote control, bit 1: source switch, bit 2: file transfer,
    /// bit 3: clipboard sync.
    #[must_use]
    pub fn to_bitmask(self) -> u8 {
        u8::from(self.allow_remote_control)
            | (u8::from(self.allow_source_switch) << 1)
            | (u8::from(self.allow_file_transfer) << 2)
            | (u8::from(self.allow_clipboard_sync) << 3)
    }

    /// Unpacks the wire bitmask.
    #[must_use]
    pub fn from_bitmask(bitmask: u8) -> Self {
        Self {
            allow_remote_control: bitmask & 1 != 0,
            allow_source_switch: bitmask & 2 != 0,
            allow_file_transfer: bitmask & 4 != 0,
            allow_clipboard_sync: bitmask & 8 != 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_permissions_default_to_everything_allowed() {
        let permissions = DevicePermissions::default();
        assert_eq!(permissions.access_mode, DeviceAccessMode::Auto);
        assert!(permissions.allow_remote_control);
        assert!(permissions.allow_source_switch);
        assert!(permissions.allow_clipboard_sync);
        assert!(permissions.allow_file_transfer);
    }

    #[test]
    fn bitmask_round_trips() {
        let permissions = EffectiveSessionPermissions {
            allow_remote_control: true,
            allow_source_switch: false,
            allow_file_transfer: true,
            allow_clipboard_sync: false,
        };
        assert_eq!(permissions.to_bitmask(), 0b0101);
        assert_eq!(
            EffectiveSessionPermissions::from_bitmask(0b0101),
            permissions
        );
        assert_eq!(
            EffectiveSessionPermissions::all_allowed().to_bitmask(),
            0b1111
        );
        assert_eq!(
            EffectiveSessionPermissions::from_bitmask(0),
            EffectiveSessionPermissions {
                allow_remote_control: false,
                allow_source_switch: false,
                allow_file_transfer: false,
                allow_clipboard_sync: false,
            }
        );
    }

    #[test]
    fn intersection_keeps_only_permissions_allowed_by_both() {
        let session = EffectiveSessionPermissions {
            allow_remote_control: true,
            allow_source_switch: true,
            allow_file_transfer: false,
            allow_clipboard_sync: true,
        };
        let host_globals = EffectiveSessionPermissions {
            allow_remote_control: true,
            allow_source_switch: false,
            allow_file_transfer: true,
            allow_clipboard_sync: false,
        };
        let effective = session.intersect_with(host_globals);
        assert!(effective.allow_remote_control);
        assert!(!effective.allow_source_switch);
        assert!(!effective.allow_file_transfer);
        assert!(!effective.allow_clipboard_sync);
    }
}
