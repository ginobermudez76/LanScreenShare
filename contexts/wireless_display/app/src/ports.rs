//! Ports implemented by platform adapters for the wireless display.

use wireless_display_domain::backend::{VirtualDisplayBackendCapabilities, VirtualDisplayInstance};
use wireless_display_domain::mode::VirtualDisplayMode;
use wireless_display_domain::topology::DisplayTopologySnapshot;

/// Error returned by a backend adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendError {
    message: String,
}

impl BackendError {
    /// Wraps an adapter-specific message.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for BackendError {}

/// Error returned by a snapshot repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotError {
    message: String,
}

impl SnapshotError {
    /// Wraps an adapter-specific message.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SnapshotError {}

/// A virtual display driver backend (`VDD`, `ParsecVDD`, `IDDCx`, ...).
pub trait VirtualDisplayBackend: Send + Sync {
    /// Stable backend identifier.
    fn backend_id(&self) -> &str;
    /// Capabilities of this backend.
    fn capabilities(&self) -> VirtualDisplayBackendCapabilities;
    /// Whether the driver is installed.
    fn is_driver_installed(&self) -> bool;
    /// Creates a virtual monitor with the requested mode.
    ///
    /// # Errors
    ///
    /// Returns [`BackendError`] when the driver fails to create it.
    fn create_virtual_monitor(
        &self,
        mode: VirtualDisplayMode,
    ) -> Result<VirtualDisplayInstance, BackendError>;
    /// Changes the mode of an existing monitor.
    fn update_mode(&self, monitor_id: &str, mode: VirtualDisplayMode) -> bool;
    /// Destroys the monitor. Best effort.
    fn destroy_virtual_monitor(&self, monitor_id: &str) -> bool;
    /// Sends a keep-alive for the monitor.
    fn send_heartbeat(&self, monitor_id: &str) -> bool;
}

/// Applies and restores the extended display topology (CCD on Windows).
pub trait DisplayTopologyManager: Send + Sync {
    /// Captures the current topology.
    fn capture_snapshot(&self) -> DisplayTopologySnapshot;
    /// Applies the extended layout, putting the virtual monitor next to the
    /// preferred device when given.
    fn apply_extend_topology(
        &self,
        preferred_device_name: Option<&str>,
        mode: VirtualDisplayMode,
    ) -> bool;
    /// Restores a previously captured topology.
    fn restore_snapshot(&self, snapshot: &DisplayTopologySnapshot) -> bool;
}

/// Handle to a running watchdog process.
///
/// Dropping the handle must also stop the watchdog; `stop` is idempotent.
pub trait WatchdogHandle: Send {
    /// Stops the watchdog process.
    fn stop(&mut self);
}

/// Launches the topology-restore watchdog.
pub trait WatchdogLauncher: Send + Sync {
    /// Starts the watchdog, returning a handle when it was launched.
    fn start_watchdog(
        &self,
        options: &VirtualDisplayWatchdogLaunchOptions,
    ) -> Option<Box<dyn WatchdogHandle>>;
}

/// Options passed to the watchdog process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VirtualDisplayWatchdogLaunchOptions {
    /// Parent process id; the watchdog restores the topology when it dies.
    pub parent_pid: u32,
    /// Where the topology backup lives.
    pub snapshot_path: String,
    /// Monitor to destroy on recovery.
    pub monitor_id: String,
    /// Backend that owns the monitor.
    pub backend_id: String,
}

/// Persists the topology backup.
pub trait TopologySnapshotRepository: Send + Sync {
    /// Location of the backup (shown to the user and passed to the watchdog).
    fn location(&self) -> &str;
    /// Saves the snapshot.
    ///
    /// # Errors
    ///
    /// Returns [`SnapshotError`] when the file cannot be written.
    fn save(&self, snapshot: &DisplayTopologySnapshot) -> Result<(), SnapshotError>;
    /// Loads the snapshot if it exists.
    ///
    /// # Errors
    ///
    /// Returns [`SnapshotError`] when the file exists but cannot be read.
    fn try_load(&self) -> Result<Option<DisplayTopologySnapshot>, SnapshotError>;
    /// Deletes the snapshot, best effort.
    fn delete(&self);
}
