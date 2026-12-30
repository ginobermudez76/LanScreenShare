//! Display topology snapshots.
//!
//! Port of `DisplayPathSnapshot` and `DisplayTopologySnapshot` from
//! `LanScreenShare.Core.Display.VirtualDisplayModels`. File persistence moves
//! to a repository adapter; this module is pure data.

use serde::{Deserialize, Serialize};

/// One display path as reported by the OS.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct DisplayPathSnapshot {
    /// Adapter LUID, low part.
    pub adapter_luid_low: u32,
    /// Adapter LUID, high part.
    pub adapter_luid_high: i32,
    /// Source id.
    pub source_id: u32,
    /// Target id.
    pub target_id: u32,
    /// X position.
    pub position_x: i32,
    /// Y position.
    pub position_y: i32,
    /// Width in pixels.
    pub width: i32,
    /// Height in pixels.
    pub height: i32,
    /// Refresh rate numerator.
    pub refresh_rate_numerator: u32,
    /// Refresh rate denominator.
    pub refresh_rate_denominator: u32,
    /// Rotation.
    pub rotation: i32,
    /// Scaling.
    pub scaling: i32,
    /// Pixel format.
    pub pixel_format: i32,
    /// Device name.
    pub device_name: String,
}

/// Backup of the display topology taken before creating the virtual monitor.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct DisplayTopologySnapshot {
    /// Capture time, Unix epoch milliseconds.
    pub captured_at_ms: i64,
    /// Backend that created the virtual monitor.
    pub backend_id: Option<String>,
    /// Virtual monitor id.
    pub virtual_monitor_id: Option<String>,
    /// Virtual monitor device name.
    pub virtual_device_name: Option<String>,
    /// Paths present at capture time.
    pub paths: Vec<DisplayPathSnapshot>,
}
