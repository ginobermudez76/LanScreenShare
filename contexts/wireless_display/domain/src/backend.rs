//! Virtual display backend models.
//!
//! Port of the backend-facing parts of
//! `LanScreenShare.Core.Display.VirtualDisplayModels`. The driver itself is a
//! platform adapter; these are the values it exchanges with the coordinator.

use crate::mode::VirtualDisplayMode;

/// Capabilities reported by a virtual display backend.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VirtualDisplayBackendCapabilities {
    /// Stable backend identifier.
    pub backend_id: String,
    /// Whether the driver has a native kernel watchdog.
    pub has_native_kernel_watchdog: bool,
    /// Native watchdog timeout in milliseconds (`0` = none).
    pub native_watchdog_timeout_ms: i64,
    /// Whether hotplug requires administrator rights.
    pub requires_admin_for_hotplug: bool,
    /// Whether the mode can change without recreating the monitor.
    pub supports_dynamic_mode_change: bool,
}

/// A live virtual monitor created by a backend.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VirtualDisplayInstance {
    /// Backend that owns it.
    pub backend_id: String,
    /// Monitor identifier.
    pub monitor_id: String,
    /// Device name reported by the OS.
    pub device_name: Option<String>,
    /// Current mode.
    pub mode: VirtualDisplayMode,
    /// Monitor index.
    pub monitor_index: i32,
    /// Adapter LUID, low part.
    pub adapter_luid_low: u32,
    /// Adapter LUID, high part.
    pub adapter_luid_high: i32,
}
