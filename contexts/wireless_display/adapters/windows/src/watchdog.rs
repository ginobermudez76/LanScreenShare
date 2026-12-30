//! Port of `VirtualDisplayWatchdogRunner.cs` and `ProcessWatchdogLauncher.cs`.

use std::path::PathBuf;
use std::process::{Child, Command};

use wireless_display_app::ports::{
    DisplayTopologyManager, TopologySnapshotRepository, VirtualDisplayBackend,
    VirtualDisplayWatchdogLaunchOptions, WatchdogHandle, WatchdogLauncher,
};

use crate::topology::JsonTopologySnapshotRepository;

/// Parsed CLI options for `windows-display-watchdog`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchdogCommandOptions {
    /// Host process ID to monitor.
    pub parent_pid: u32,
    /// Path to the JSON topology backup file.
    pub snapshot_path: PathBuf,
    /// Orphan virtual monitor ID to destroy.
    pub monitor_id: String,
    /// Owning VDD backend ID.
    pub backend_id: String,
}

impl WatchdogCommandOptions {
    /// Parses `--parent-pid`, `--snapshot`, `--monitor-id`, and `--backend`.
    #[must_use]
    pub fn try_parse_args<S: AsRef<str>>(args: &[S]) -> Option<Self> {
        let mut parent_pid: u32 = 0;
        let mut snapshot = String::new();
        let mut monitor_id = String::new();
        let mut backend_id = String::new();

        for pair in args.windows(2) {
            let key = pair[0].as_ref();
            let val = pair[1].as_ref();
            if key.eq_ignore_ascii_case("--parent-pid") {
                parent_pid = val.parse::<u32>().unwrap_or(0);
            } else if key.eq_ignore_ascii_case("--snapshot") {
                val.clone_into(&mut snapshot);
            } else if key.eq_ignore_ascii_case("--monitor-id") {
                val.clone_into(&mut monitor_id);
            } else if key.eq_ignore_ascii_case("--backend") {
                val.clone_into(&mut backend_id);
            }
        }

        if parent_pid == 0 || snapshot.trim().is_empty() {
            return None;
        }
        Some(Self {
            parent_pid,
            snapshot_path: PathBuf::from(snapshot),
            monitor_id,
            backend_id,
        })
    }
}

/// Restores topology and destroys any orphan virtual monitor if a backup
/// snapshot still exists on disk when the host exits unexpectedly.
pub fn execute_recovery_if_orphaned(
    options: &WatchdogCommandOptions,
    backends: &[&dyn VirtualDisplayBackend],
    topology_manager: &dyn DisplayTopologyManager,
) -> bool {
    let repo = JsonTopologySnapshotRepository::new(options.snapshot_path.clone());
    let Ok(Some(snapshot)) = repo.try_load() else {
        return false;
    };

    let backend_id = if options.backend_id.trim().is_empty() {
        snapshot.backend_id.as_deref().unwrap_or("")
    } else {
        options.backend_id.as_str()
    };
    let monitor_id = if options.monitor_id.trim().is_empty() {
        snapshot.virtual_monitor_id.as_deref().unwrap_or("")
    } else {
        options.monitor_id.as_str()
    };

    if !monitor_id.trim().is_empty()
        && let Some(backend) = backends
            .iter()
            .find(|b| b.backend_id().eq_ignore_ascii_case(backend_id))
    {
        let _ = backend.destroy_virtual_monitor(monitor_id);
    }

    let restored = topology_manager.restore_snapshot(&snapshot);
    repo.delete();
    restored
}

struct ChildWatchdogHandle {
    child: Option<Child>,
}

impl WatchdogHandle for ChildWatchdogHandle {
    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ChildWatchdogHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Spawns the `windows-display-watchdog` executable as a child process.
pub struct ProcessWatchdogLauncher {
    executable_path: PathBuf,
}

impl ProcessWatchdogLauncher {
    /// Creates a launcher pointing at `executable_path`.
    #[must_use]
    pub fn new(executable_path: PathBuf) -> Self {
        Self { executable_path }
    }
}

impl WatchdogLauncher for ProcessWatchdogLauncher {
    fn start_watchdog(
        &self,
        options: &VirtualDisplayWatchdogLaunchOptions,
    ) -> Option<Box<dyn WatchdogHandle>> {
        if !self.executable_path.exists() {
            return None;
        }
        let child = Command::new(&self.executable_path)
            .args([
                "--parent-pid",
                &options.parent_pid.to_string(),
                "--snapshot",
                &options.snapshot_path,
                "--monitor-id",
                &options.monitor_id,
                "--backend",
                &options.backend_id,
            ])
            .spawn()
            .ok()?;
        Some(Box::new(ChildWatchdogHandle { child: Some(child) }))
    }
}
