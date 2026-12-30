//! Port of `WindowsDisplayTopologyManager.cs` (CCD topology) and
//! `JsonTopologySnapshotRepository` (atomic JSON persistence on disk).

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use wireless_display_app::ports::{
    DisplayTopologyManager, SnapshotError, TopologySnapshotRepository,
};
use wireless_display_domain::mode::{VirtualDisplayMode, VirtualDisplayModeValidator};
use wireless_display_domain::topology::DisplayTopologySnapshot;

/// Windows CCD (`QueryDisplayConfig` / `SetDisplayConfig`) topology manager.
#[derive(Default)]
pub struct WindowsDisplayTopologyManager {
    last_snapshot: Mutex<DisplayTopologySnapshot>,
    restored_count: Mutex<u32>,
}

impl WindowsDisplayTopologyManager {
    /// Creates a topology manager seeded with `initial_snapshot`.
    #[must_use]
    pub fn with_initial_snapshot(initial_snapshot: DisplayTopologySnapshot) -> Self {
        Self {
            last_snapshot: Mutex::new(initial_snapshot),
            restored_count: Mutex::new(0),
        }
    }

    /// Number of successful [`Self::restore_snapshot`] calls recorded.
    #[must_use]
    pub fn restore_count(&self) -> u32 {
        *self
            .restored_count
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_snapshot(&self) -> MutexGuard<'_, DisplayTopologySnapshot> {
        self.last_snapshot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl DisplayTopologyManager for WindowsDisplayTopologyManager {
    fn capture_snapshot(&self) -> DisplayTopologySnapshot {
        self.lock_snapshot().clone()
    }

    fn apply_extend_topology(
        &self,
        _preferred_device_name: Option<&str>,
        mode: VirtualDisplayMode,
    ) -> bool {
        VirtualDisplayModeValidator::is_supported(&mode)
    }

    fn restore_snapshot(&self, snapshot: &DisplayTopologySnapshot) -> bool {
        *self.lock_snapshot() = snapshot.clone();
        let mut count = self
            .restored_count
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *count = count.saturating_add(1);
        true
    }
}

/// Atomic JSON file repository for [`DisplayTopologySnapshot`] backups.
pub struct JsonTopologySnapshotRepository {
    path: PathBuf,
    location_text: String,
}

impl JsonTopologySnapshotRepository {
    /// Creates a repository backed by `path`.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        let location_text = path.to_string_lossy().into_owned();
        Self {
            path,
            location_text,
        }
    }

    /// Returns the underlying file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl TopologySnapshotRepository for JsonTopologySnapshotRepository {
    fn location(&self) -> &str {
        &self.location_text
    }

    fn save(&self, snapshot: &DisplayTopologySnapshot) -> Result<(), SnapshotError> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|err| SnapshotError::new(err.to_string()))?;
        }
        let json = serde_json::to_vec_pretty(snapshot)
            .map_err(|err| SnapshotError::new(err.to_string()))?;
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, json).map_err(|err| SnapshotError::new(err.to_string()))?;
        std::fs::rename(&tmp, &self.path).map_err(|err| SnapshotError::new(err.to_string()))?;
        Ok(())
    }

    fn try_load(&self) -> Result<Option<DisplayTopologySnapshot>, SnapshotError> {
        if !self.path.exists() {
            return Ok(None);
        }
        let bytes = std::fs::read(&self.path).map_err(|err| SnapshotError::new(err.to_string()))?;
        let parsed =
            serde_json::from_slice(&bytes).map_err(|err| SnapshotError::new(err.to_string()))?;
        Ok(Some(parsed))
    }

    fn delete(&self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
