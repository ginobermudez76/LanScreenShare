//! Shared in-memory test doubles and harness for `VirtualDisplayCoordinator`.

#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use shared_kernel::clock::Clock;
use wireless_display_app::coordinator::{
    CoordinatorEvent, VirtualDisplayCoordinator, VirtualDisplayCoordinatorAdapters,
    VirtualDisplayCoordinatorOptions,
};
use wireless_display_app::ports::{
    BackendError, DisplayTopologyManager, SnapshotError, TopologySnapshotRepository,
    VirtualDisplayBackend, VirtualDisplayWatchdogLaunchOptions, WatchdogHandle, WatchdogLauncher,
};
use wireless_display_domain::backend::{VirtualDisplayBackendCapabilities, VirtualDisplayInstance};
use wireless_display_domain::mode::VirtualDisplayMode;
use wireless_display_domain::models::VirtualDisplayState;
use wireless_display_domain::topology::DisplayTopologySnapshot;

#[derive(Clone)]
pub struct FakeClock(Arc<AtomicI64>);

impl FakeClock {
    pub fn fixed_thousand() -> Self {
        Self(Arc::new(AtomicI64::new(1_000)))
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Clone)]
pub struct FakeBackend {
    backend_id: &'static str,
    pub installed: Arc<AtomicBool>,
    pub create_ok: Arc<AtomicBool>,
    pub update_ok: Arc<AtomicBool>,
    pub supports_dynamic: Arc<AtomicBool>,
    pub destroyed: Arc<Mutex<Vec<String>>>,
    pub updates: Arc<Mutex<Vec<(String, VirtualDisplayMode)>>>,
    pub heartbeats: Arc<AtomicUsize>,
}

impl FakeBackend {
    pub fn new() -> Self {
        Self {
            backend_id: "fake",
            installed: Arc::new(AtomicBool::new(true)),
            create_ok: Arc::new(AtomicBool::new(true)),
            update_ok: Arc::new(AtomicBool::new(true)),
            supports_dynamic: Arc::new(AtomicBool::new(true)),
            destroyed: Arc::default(),
            updates: Arc::default(),
            heartbeats: Arc::default(),
        }
    }
}

fn test_instance() -> VirtualDisplayInstance {
    VirtualDisplayInstance {
        backend_id: "fake".to_owned(),
        monitor_id: "mon-1".to_owned(),
        device_name: Some(r"\\.\DISPLAYV1".to_owned()),
        mode: VirtualDisplayMode::default(),
        ..VirtualDisplayInstance::default()
    }
}

impl VirtualDisplayBackend for FakeBackend {
    fn backend_id(&self) -> &str {
        self.backend_id
    }

    fn capabilities(&self) -> VirtualDisplayBackendCapabilities {
        VirtualDisplayBackendCapabilities {
            backend_id: "fake".to_owned(),
            supports_dynamic_mode_change: self.supports_dynamic.load(Ordering::SeqCst),
            ..VirtualDisplayBackendCapabilities::default()
        }
    }

    fn is_driver_installed(&self) -> bool {
        self.installed.load(Ordering::SeqCst)
    }

    fn create_virtual_monitor(
        &self,
        _mode: VirtualDisplayMode,
    ) -> Result<VirtualDisplayInstance, BackendError> {
        if self.create_ok.load(Ordering::SeqCst) {
            Ok(test_instance())
        } else {
            Err(BackendError::new("create failed"))
        }
    }

    fn update_mode(&self, monitor_id: &str, mode: VirtualDisplayMode) -> bool {
        self.updates
            .lock()
            .unwrap()
            .push((monitor_id.to_owned(), mode));
        self.update_ok.load(Ordering::SeqCst)
    }

    fn destroy_virtual_monitor(&self, monitor_id: &str) -> bool {
        self.destroyed.lock().unwrap().push(monitor_id.to_owned());
        true
    }

    fn send_heartbeat(&self, _monitor_id: &str) -> bool {
        self.heartbeats.fetch_add(1, Ordering::SeqCst);
        true
    }
}

pub type AppliedModes = Arc<Mutex<Vec<(Option<String>, VirtualDisplayMode)>>>;
pub type RestoredTopologies = Arc<Mutex<Vec<DisplayTopologySnapshot>>>;

#[derive(Clone)]
pub struct FakeTopology {
    pub apply_ok: Arc<AtomicBool>,
    pub applied: AppliedModes,
    pub restored: RestoredTopologies,
}

impl FakeTopology {
    pub fn new() -> Self {
        Self {
            apply_ok: Arc::new(AtomicBool::new(true)),
            applied: Arc::default(),
            restored: Arc::default(),
        }
    }
}

impl DisplayTopologyManager for FakeTopology {
    fn capture_snapshot(&self) -> DisplayTopologySnapshot {
        DisplayTopologySnapshot {
            captured_at_ms: 5,
            ..DisplayTopologySnapshot::default()
        }
    }

    fn apply_extend_topology(
        &self,
        preferred_device_name: Option<&str>,
        mode: VirtualDisplayMode,
    ) -> bool {
        self.applied
            .lock()
            .unwrap()
            .push((preferred_device_name.map(str::to_owned), mode));
        self.apply_ok.load(Ordering::SeqCst)
    }

    fn restore_snapshot(&self, snapshot: &DisplayTopologySnapshot) -> bool {
        self.restored.lock().unwrap().push(snapshot.clone());
        true
    }
}

struct FakeWatchdogHandle {
    stopped: Arc<AtomicUsize>,
}

impl WatchdogHandle for FakeWatchdogHandle {
    fn stop(&mut self) {
        self.stopped.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Clone, Default)]
pub struct FakeWatchdog {
    pub started: Arc<AtomicUsize>,
    pub stopped: Arc<AtomicUsize>,
}

impl WatchdogLauncher for FakeWatchdog {
    fn start_watchdog(
        &self,
        options: &VirtualDisplayWatchdogLaunchOptions,
    ) -> Option<Box<dyn WatchdogHandle>> {
        assert_eq!(
            (options.parent_pid, options.monitor_id.as_str()),
            (std::process::id(), "mon-1")
        );
        self.started.fetch_add(1, Ordering::SeqCst);
        Some(Box::new(FakeWatchdogHandle {
            stopped: self.stopped.clone(),
        }))
    }
}

#[derive(Clone, Default)]
pub struct FakeSnapshotRepository {
    pub snapshot: Arc<Mutex<Option<DisplayTopologySnapshot>>>,
    pub saves: Arc<AtomicUsize>,
    pub deletes: Arc<AtomicUsize>,
    pub fail_save: Arc<AtomicBool>,
    snapshot_path: String,
}

impl TopologySnapshotRepository for FakeSnapshotRepository {
    fn location(&self) -> &str {
        self.snapshot_path.as_str()
    }

    fn save(&self, snapshot: &DisplayTopologySnapshot) -> Result<(), SnapshotError> {
        if self.fail_save.load(Ordering::SeqCst) {
            return Err(SnapshotError::new("disk full"));
        }
        self.saves.fetch_add(1, Ordering::SeqCst);
        *self.snapshot.lock().unwrap() = Some(snapshot.clone());
        Ok(())
    }

    fn try_load(&self) -> Result<Option<DisplayTopologySnapshot>, SnapshotError> {
        Ok(self.snapshot.lock().unwrap().clone())
    }

    fn delete(&self) {
        self.deletes.fetch_add(1, Ordering::SeqCst);
        *self.snapshot.lock().unwrap() = None;
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct TeardownEffects {
    pub state: VirtualDisplayState,
    pub has_session: bool,
    pub destroyed: Vec<String>,
    pub restored_count: usize,
    pub deletes: usize,
    pub watchdog_stopped: usize,
}

pub struct Harness {
    pub coordinator: VirtualDisplayCoordinator,
    pub backend: FakeBackend,
    pub topology: FakeTopology,
    pub watchdog: FakeWatchdog,
    pub repository: FakeSnapshotRepository,
}

impl Harness {
    pub fn teardown_effects(&self) -> TeardownEffects {
        TeardownEffects {
            state: self.coordinator.state(),
            has_session: self.coordinator.current_session().is_some(),
            destroyed: self.backend.destroyed.lock().unwrap().clone(),
            restored_count: self.topology.restored.lock().unwrap().len(),
            deletes: self.repository.deletes.load(Ordering::SeqCst),
            watchdog_stopped: self.watchdog.stopped.load(Ordering::SeqCst),
        }
    }
}

pub fn harness() -> Harness {
    harness_with_options(VirtualDisplayCoordinatorOptions::default())
}

pub fn harness_with_options(options: VirtualDisplayCoordinatorOptions) -> Harness {
    let backend = FakeBackend::new();
    let topology = FakeTopology::new();
    let watchdog = FakeWatchdog::default();
    let repository = FakeSnapshotRepository::default();
    let coordinator = VirtualDisplayCoordinator::new(
        VirtualDisplayCoordinatorAdapters {
            backends: vec![Box::new(backend.clone())],
            topology_manager: Box::new(topology.clone()),
            watchdog_launcher: Some(Box::new(watchdog.clone())),
            snapshot_repository: Box::new(repository.clone()),
        },
        options,
        Box::new(FakeClock::fixed_thousand()),
    );
    Harness {
        coordinator,
        backend,
        topology,
        watchdog,
        repository,
    }
}

pub fn has_transition(
    events: &[CoordinatorEvent],
    from: VirtualDisplayState,
    to: VirtualDisplayState,
) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            CoordinatorEvent::StateChanged { previous, current, .. }
                if *previous == from && *current == to
        )
    })
}

pub fn has_event(
    events: &[CoordinatorEvent],
    predicate: impl Fn(&CoordinatorEvent) -> bool,
) -> bool {
    events.iter().any(predicate)
}
