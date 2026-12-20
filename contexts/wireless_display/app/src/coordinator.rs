//! Virtual display coordinator.
//!
//! Port of `LanScreenShare.Core.Display.VirtualDisplayCoordinator`: the
//! lifecycle state machine that creates the virtual monitor, applies the
//! extended topology, keeps a heartbeat, survives network drops and system
//! suspend, and restores everything on stop or failure.
//!
//! Adaptation notes:
//! - Methods are synchronous and take `&mut self`; the reference serializes
//!   with a semaphore, Rust callers wrap the coordinator in a mutex if shared.
//! - Background loops (heartbeat, reconnect timeout) are returned as
//!   [`CoordinatorEvent`] values; the runtime adapter executes them and calls
//!   [`VirtualDisplayCoordinator::heartbeat`] and
//!   [`VirtualDisplayCoordinator::handle_reconnect_timeout`].
//! - Exceptions from platform code become typed results.

use shared_kernel::clock::{Clock, SystemClock};
use wireless_display_domain::backend::VirtualDisplayInstance;
use wireless_display_domain::mode::{VirtualDisplayMode, VirtualDisplayModeValidator};
use wireless_display_domain::models::{
    VirtualDisplayErrorCode, VirtualDisplayOperationResult, VirtualDisplaySessionInfo,
    VirtualDisplayState,
};
use wireless_display_domain::topology::DisplayTopologySnapshot;

use crate::ports::{
    DisplayTopologyManager, TopologySnapshotRepository, VirtualDisplayBackend,
    VirtualDisplayWatchdogLaunchOptions, WatchdogLauncher,
};

/// Coordinator configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VirtualDisplayCoordinatorOptions {
    /// Time to wait for the receiver before destroying the monitor.
    pub reconnect_timeout_ms: i64,
    /// Heartbeat period.
    pub heartbeat_interval_ms: i64,
    /// Whether to enter the streaming state as soon as the display exists.
    pub auto_enter_streaming_state: bool,
}

impl Default for VirtualDisplayCoordinatorOptions {
    fn default() -> Self {
        Self {
            reconnect_timeout_ms: 15_000,
            heartbeat_interval_ms: 200,
            auto_enter_streaming_state: true,
        }
    }
}

/// Platform adapters injected into [`VirtualDisplayCoordinator`].
pub struct VirtualDisplayCoordinatorAdapters {
    /// Candidate virtual-display driver backends in priority order.
    pub backends: Vec<Box<dyn VirtualDisplayBackend>>,
    /// Display topology snapshot and extend-mode manager.
    pub topology_manager: Box<dyn DisplayTopologyManager>,
    /// Out-of-process crash-recovery watchdog launcher, if available.
    pub watchdog_launcher: Option<Box<dyn WatchdogLauncher>>,
    /// Persistent snapshot store for orphan recovery.
    pub snapshot_repository: Box<dyn TopologySnapshotRepository>,
}

/// Side effects the runtime must execute after a coordinator operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CoordinatorEvent {
    /// The lifecycle state changed.
    StateChanged {
        /// Previous state.
        previous: VirtualDisplayState,
        /// New state.
        current: VirtualDisplayState,
        /// Why.
        reason: Option<String>,
    },
    /// Start calling [`VirtualDisplayCoordinator::heartbeat`] every interval.
    HeartbeatStarted {
        /// Monitor to keep alive.
        monitor_id: String,
        /// Period in milliseconds.
        interval_ms: i64,
    },
    /// Stop the heartbeat loop.
    HeartbeatStopped,
    /// Start the reconnect countdown; call
    /// [`VirtualDisplayCoordinator::handle_reconnect_timeout`] when it fires.
    ReconnectTimerStarted {
        /// Countdown in milliseconds.
        timeout_ms: i64,
    },
    /// Stop the reconnect countdown.
    ReconnectTimerCancelled,
}

/// Result of an operation plus the side effects it produced.
#[derive(Debug)]
pub struct CoordinatorOutcome {
    /// Operation result.
    pub result: VirtualDisplayOperationResult,
    /// Effects for the runtime.
    pub events: Vec<CoordinatorEvent>,
}

impl CoordinatorOutcome {
    fn new(result: VirtualDisplayOperationResult, events: Vec<CoordinatorEvent>) -> Self {
        Self { result, events }
    }
}

/// Result of saving the topology backup, launching the watchdog and applying
/// the extended layout.
enum ConfigureOutcome {
    /// Display configured.
    Configured,
    /// The topology backup could not be saved.
    SnapshotSaveFailed,
    /// The extended topology was rejected.
    TopologyFailed,
}

/// Lifecycle coordinator of the extended virtual display.
pub struct VirtualDisplayCoordinator {
    backends: Vec<Box<dyn VirtualDisplayBackend>>,
    topology_manager: Box<dyn DisplayTopologyManager>,
    watchdog_launcher: Option<Box<dyn WatchdogLauncher>>,
    snapshot_repository: Box<dyn TopologySnapshotRepository>,
    options: VirtualDisplayCoordinatorOptions,
    clock: Box<dyn Clock>,

    state: VirtualDisplayState,
    current_session: Option<VirtualDisplaySessionInfo>,
    active_backend_index: Option<usize>,
    active_instance: Option<VirtualDisplayInstance>,
    saved_snapshot: Option<DisplayTopologySnapshot>,
    watchdog_handle: Option<Box<dyn crate::ports::WatchdogHandle>>,
    heartbeat_active: bool,
    reconnect_timer_active: bool,
}

#[derive(Clone, Copy)]
struct DisplayConfigRequest<'a> {
    instance: &'a VirtualDisplayInstance,
    backend_id: &'a str,
    base_snapshot: &'a DisplayTopologySnapshot,
}

impl VirtualDisplayCoordinator {
    /// Creates the coordinator with its platform adapters.
    #[must_use]
    pub fn new(
        adapters: VirtualDisplayCoordinatorAdapters,
        options: VirtualDisplayCoordinatorOptions,
        clock: Box<dyn Clock>,
    ) -> Self {
        Self {
            backends: adapters.backends,
            topology_manager: adapters.topology_manager,
            watchdog_launcher: adapters.watchdog_launcher,
            snapshot_repository: adapters.snapshot_repository,
            options,
            clock,
            state: VirtualDisplayState::Inactive,
            current_session: None,
            active_backend_index: None,
            active_instance: None,
            saved_snapshot: None,
            watchdog_handle: None,
            heartbeat_active: false,
            reconnect_timer_active: false,
        }
    }

    /// Creates a coordinator with the system clock.
    #[must_use]
    pub fn with_system_clock(
        adapters: VirtualDisplayCoordinatorAdapters,
        options: VirtualDisplayCoordinatorOptions,
    ) -> Self {
        Self::new(adapters, options, Box::new(SystemClock))
    }

    /// Current lifecycle state.
    #[must_use]
    pub fn state(&self) -> VirtualDisplayState {
        self.state
    }

    /// Info of the active session, if any.
    #[must_use]
    pub fn current_session(&self) -> Option<&VirtualDisplaySessionInfo> {
        self.current_session.as_ref()
    }

    /// Sends one heartbeat for the active monitor.
    #[must_use]
    pub fn heartbeat(&self) -> bool {
        match (self.active_backend_index, &self.active_instance) {
            (Some(index), Some(instance)) => {
                self.backends[index].send_heartbeat(&instance.monitor_id)
            }
            _ => false,
        }
    }

    /// Starts the extended display.
    pub fn start_extended_display(
        &mut self,
        requested_mode: VirtualDisplayMode,
    ) -> CoordinatorOutcome {
        if !VirtualDisplayModeValidator::is_supported(&requested_mode) {
            return CoordinatorOutcome::new(
                VirtualDisplayOperationResult::fail(
                    VirtualDisplayErrorCode::InvalidMode,
                    "Modo de pantalla fuera de los límites permitidos.",
                ),
                Vec::new(),
            );
        }

        if self.is_session_active() {
            return CoordinatorOutcome::new(
                VirtualDisplayOperationResult::fail(
                    VirtualDisplayErrorCode::DisplayBusy,
                    "Ya existe un monitor virtual extendido activo.",
                ),
                Vec::new(),
            );
        }

        self.start_extended_display_core(requested_mode)
    }

    fn is_session_active(&self) -> bool {
        self.state != VirtualDisplayState::Inactive && self.state != VirtualDisplayState::Error
    }

    fn start_extended_display_core(
        &mut self,
        requested_mode: VirtualDisplayMode,
    ) -> CoordinatorOutcome {
        let mut events = Vec::new();
        self.transition(
            VirtualDisplayState::DriverCheck,
            Some("Verificando controlador virtual IDDCx"),
            &mut events,
        );

        let Some(backend_index) = self.find_installed_backend_index() else {
            return self.driver_not_installed_outcome(&mut events);
        };
        self.active_backend_index = Some(backend_index);

        let base_snapshot = self.topology_manager.capture_snapshot();
        let backend_id = self.backends[backend_index].backend_id().to_owned();

        self.transition(
            VirtualDisplayState::CreatingDisplay,
            Some(&format!("Creando monitor virtual con {backend_id}")),
            &mut events,
        );

        let Ok(instance) = self.backends[backend_index].create_virtual_monitor(requested_mode)
        else {
            return self.abort_start(
                VirtualDisplayOperationResult::fail(
                    VirtualDisplayErrorCode::CreateFailed,
                    "No se pudo inicializar el monitor virtual.",
                ),
                &base_snapshot,
                &mut events,
            );
        };

        self.active_instance = Some(instance.clone());

        let configure = self.persist_and_configure_display(
            DisplayConfigRequest {
                instance: &instance,
                backend_id: &backend_id,
                base_snapshot: &base_snapshot,
            },
            &mut events,
        );
        if let Some(failure) =
            self.configure_failure_outcome(&configure, &base_snapshot, &mut events)
        {
            return failure;
        }

        self.finalize_started_session(backend_id, &instance, events)
    }

    fn find_installed_backend_index(&self) -> Option<usize> {
        self.backends
            .iter()
            .position(|backend| backend.is_driver_installed())
    }

    fn driver_not_installed_outcome(
        &mut self,
        events: &mut Vec<CoordinatorEvent>,
    ) -> CoordinatorOutcome {
        self.transition(
            VirtualDisplayState::Error,
            Some("No se encontró ningún controlador IDDCx instalado"),
            events,
        );
        CoordinatorOutcome::new(
            VirtualDisplayOperationResult::fail(
                VirtualDisplayErrorCode::DriverNotInstalled,
                "No se encontró un controlador de pantalla virtual instalado.",
            ),
            std::mem::take(events),
        )
    }

    fn finalize_started_session(
        &mut self,
        backend_id: String,
        instance: &VirtualDisplayInstance,
        mut events: Vec<CoordinatorEvent>,
    ) -> CoordinatorOutcome {
        let session = VirtualDisplaySessionInfo {
            backend_id,
            monitor_id: instance.monitor_id.clone(),
            device_name: instance.device_name.clone(),
            active_mode: instance.mode,
            snapshot_path: self.snapshot_repository.location().to_owned(),
            started_at_ms: self.clock.now_ms(),
        };
        self.current_session = Some(session.clone());

        self.start_heartbeat(&instance.monitor_id, &mut events);
        self.transition(
            VirtualDisplayState::ConnectingStream,
            Some("Esperando conexión del receptor"),
            &mut events,
        );
        if self.options.auto_enter_streaming_state {
            self.transition(
                VirtualDisplayState::Streaming,
                Some("Pantalla extendida transmitiendo"),
                &mut events,
            );
        }

        CoordinatorOutcome::new(
            VirtualDisplayOperationResult::ok(Some(session), None),
            events,
        )
    }

    fn abort_start(
        &mut self,
        failure: VirtualDisplayOperationResult,
        rollback_snapshot: &DisplayTopologySnapshot,
        events: &mut Vec<CoordinatorEvent>,
    ) -> CoordinatorOutcome {
        self.teardown_active_resources(Some(rollback_snapshot), events);
        self.transition(
            VirtualDisplayState::Inactive,
            failure.message.as_deref(),
            events,
        );
        CoordinatorOutcome::new(failure, std::mem::take(events))
    }

    /// Saves the topology backup, launches the watchdog and applies the
    /// extended layout.
    fn persist_and_configure_display(
        &mut self,
        request: DisplayConfigRequest<'_>,
        events: &mut Vec<CoordinatorEvent>,
    ) -> ConfigureOutcome {
        let mut enriched_snapshot = request.base_snapshot.clone();
        enriched_snapshot.backend_id = Some(request.backend_id.to_owned());
        enriched_snapshot.virtual_monitor_id = Some(request.instance.monitor_id.clone());
        enriched_snapshot
            .virtual_device_name
            .clone_from(&request.instance.device_name);
        self.saved_snapshot = Some(enriched_snapshot.clone());

        if self.snapshot_repository.save(&enriched_snapshot).is_err() {
            return ConfigureOutcome::SnapshotSaveFailed;
        }

        if let Some(launcher) = &self.watchdog_launcher {
            self.watchdog_handle = launcher.start_watchdog(&VirtualDisplayWatchdogLaunchOptions {
                parent_pid: std::process::id(),
                snapshot_path: self.snapshot_repository.location().to_owned(),
                monitor_id: request.instance.monitor_id.clone(),
                backend_id: request.backend_id.to_owned(),
            });
        }

        self.transition(
            VirtualDisplayState::ConfiguringTopology,
            Some("Aplicando topología Extendida (CCD)"),
            events,
        );
        if self.topology_manager.apply_extend_topology(
            request.instance.device_name.as_deref(),
            request.instance.mode,
        ) {
            ConfigureOutcome::Configured
        } else {
            ConfigureOutcome::TopologyFailed
        }
    }

    /// Turns a failed configuration into the operation outcome, rolling back
    /// the display when needed.
    fn configure_failure_outcome(
        &mut self,
        configure: &ConfigureOutcome,
        base_snapshot: &DisplayTopologySnapshot,
        events: &mut Vec<CoordinatorEvent>,
    ) -> Option<CoordinatorOutcome> {
        match configure {
            ConfigureOutcome::Configured => None,
            ConfigureOutcome::SnapshotSaveFailed => Some(self.abort_start(
                VirtualDisplayOperationResult::fail(
                    VirtualDisplayErrorCode::TopologyFailed,
                    "No se pudo guardar el respaldo de la topología.",
                ),
                base_snapshot,
                events,
            )),
            ConfigureOutcome::TopologyFailed => {
                let snapshot = self.saved_snapshot.clone();
                Some(self.abort_start(
                    VirtualDisplayOperationResult::fail(
                        VirtualDisplayErrorCode::TopologyFailed,
                        "No se pudo aplicar la topología extendida en Windows.",
                    ),
                    snapshot.as_ref().unwrap_or(base_snapshot),
                    events,
                ))
            }
        }
    }

    /// Notifies that the receiver connected.
    pub fn notify_stream_connected(&mut self) -> CoordinatorOutcome {
        let Some(session) = self.current_session.clone() else {
            return CoordinatorOutcome::new(
                VirtualDisplayOperationResult::fail(
                    VirtualDisplayErrorCode::NoSession,
                    "No existe una sesión de pantalla extendida.",
                ),
                Vec::new(),
            );
        };

        let mut events = self.cancel_reconnect_timer();
        self.transition(
            VirtualDisplayState::Streaming,
            Some("Receptor conectado al monitor virtual"),
            &mut events,
        );
        CoordinatorOutcome::new(
            VirtualDisplayOperationResult::ok(Some(session), None),
            events,
        )
    }

    /// Changes the mode of the active virtual monitor.
    pub fn change_display_mode(&mut self, new_mode: VirtualDisplayMode) -> CoordinatorOutcome {
        if !VirtualDisplayModeValidator::is_supported(&new_mode) {
            return CoordinatorOutcome::new(
                VirtualDisplayOperationResult::fail(
                    VirtualDisplayErrorCode::InvalidMode,
                    "Modo solicitado fuera de rango.",
                ),
                Vec::new(),
            );
        }

        if !self.has_active_session_context() {
            return CoordinatorOutcome::new(
                VirtualDisplayOperationResult::fail(
                    VirtualDisplayErrorCode::NoSession,
                    "No hay monitor virtual activo.",
                ),
                Vec::new(),
            );
        }

        let (Some(backend_index), Some(instance)) =
            (self.active_backend_index, self.active_instance.clone())
        else {
            return CoordinatorOutcome::new(
                VirtualDisplayOperationResult::fail(
                    VirtualDisplayErrorCode::NoSession,
                    "No hay monitor virtual activo.",
                ),
                Vec::new(),
            );
        };

        if self.backends[backend_index]
            .capabilities()
            .supports_dynamic_mode_change
            && !self.backends[backend_index].update_mode(&instance.monitor_id, new_mode)
        {
            return CoordinatorOutcome::new(
                VirtualDisplayOperationResult::fail(
                    VirtualDisplayErrorCode::ModeUpdateFailed,
                    "El controlador rechazó el cambio de modo.",
                ),
                Vec::new(),
            );
        }

        if !self
            .topology_manager
            .apply_extend_topology(instance.device_name.as_deref(), new_mode)
        {
            return CoordinatorOutcome::new(
                VirtualDisplayOperationResult::fail(
                    VirtualDisplayErrorCode::TopologyFailed,
                    "No se pudo aplicar el nuevo modo en CCD.",
                ),
                Vec::new(),
            );
        }

        self.active_instance = Some(VirtualDisplayInstance {
            mode: new_mode,
            ..instance
        });
        if let Some(session) = &mut self.current_session {
            session.active_mode = new_mode;
        }
        CoordinatorOutcome::new(
            VirtualDisplayOperationResult::ok(self.current_session.clone(), None),
            Vec::new(),
        )
    }

    fn has_active_session_context(&self) -> bool {
        self.active_backend_index.is_some()
            && self.active_instance.is_some()
            && self.current_session.is_some()
    }

    /// Handles a temporary network loss while streaming.
    pub fn handle_network_disconnected(&mut self) -> Vec<CoordinatorEvent> {
        let mut events = Vec::new();
        if self.state == VirtualDisplayState::Streaming {
            self.transition(
                VirtualDisplayState::Reconnecting,
                Some("Pérdida temporal de red; conservando monitor virtual"),
                &mut events,
            );
            self.start_reconnect_timer(&mut events);
        }
        events
    }

    /// Handles connectivity recovery.
    pub fn handle_network_reconnected(&mut self) -> Vec<CoordinatorEvent> {
        if self.state != VirtualDisplayState::Reconnecting {
            return Vec::new();
        }
        self.cancel_reconnect_and_transition(
            VirtualDisplayState::Streaming,
            "Conectividad recuperada",
        )
    }

    /// Handles system suspend.
    pub fn handle_system_suspend(&mut self) -> Vec<CoordinatorEvent> {
        if !matches!(
            self.state,
            VirtualDisplayState::Streaming | VirtualDisplayState::Reconnecting
        ) {
            return Vec::new();
        }
        self.cancel_reconnect_and_transition(
            VirtualDisplayState::Suspended,
            "Sistema en suspensión",
        )
    }

    fn cancel_reconnect_and_transition(
        &mut self,
        next_state: VirtualDisplayState,
        reason: &str,
    ) -> Vec<CoordinatorEvent> {
        let mut events = self.cancel_reconnect_timer();
        self.transition(next_state, Some(reason), &mut events);
        events
    }

    /// Handles system resume.
    pub fn handle_system_resume(&mut self) -> Vec<CoordinatorEvent> {
        let mut events = Vec::new();
        if self.state != VirtualDisplayState::Suspended || self.active_instance.is_none() {
            return events;
        }

        self.transition(
            VirtualDisplayState::SuspendRecovery,
            Some("Reanudando pantalla virtual tras suspensión"),
            &mut events,
        );
        let Some(instance) = self.active_instance.clone() else {
            return events;
        };
        if self
            .topology_manager
            .apply_extend_topology(instance.device_name.as_deref(), instance.mode)
        {
            self.transition(
                VirtualDisplayState::Streaming,
                Some("Monitor virtual reanudado"),
                &mut events,
            );
            return events;
        }

        let snapshot = self.saved_snapshot.clone();
        self.teardown_active_resources(snapshot.as_ref(), &mut events);
        self.transition(
            VirtualDisplayState::Inactive,
            Some("Fallo irrecuperable tras suspensión"),
            &mut events,
        );
        events
    }

    /// Stops the extended display and restores the topology.
    pub fn stop_extended_display(&mut self) -> Vec<CoordinatorEvent> {
        if self.state == VirtualDisplayState::Inactive && self.active_instance.is_none() {
            return Vec::new();
        }
        self.teardown_to_inactive(
            "Desmontando monitor virtual y restaurando topología",
            "Pantalla extendida finalizada",
        )
    }

    /// Called by the runtime when the reconnect countdown fires.
    pub fn handle_reconnect_timeout(&mut self) -> Vec<CoordinatorEvent> {
        if self.state != VirtualDisplayState::Reconnecting {
            return Vec::new();
        }
        self.teardown_to_inactive(
            "Timeout de reconexión agotado",
            "Monitor virtual destruido por timeout",
        )
    }

    fn teardown_to_inactive(
        &mut self,
        destroying_reason: &str,
        inactive_reason: &str,
    ) -> Vec<CoordinatorEvent> {
        let mut events = Vec::new();
        self.transition(
            VirtualDisplayState::Destroying,
            Some(destroying_reason),
            &mut events,
        );
        let snapshot = self.saved_snapshot.clone();
        self.teardown_active_resources(snapshot.as_ref(), &mut events);
        self.transition(
            VirtualDisplayState::Inactive,
            Some(inactive_reason),
            &mut events,
        );
        events
    }

    /// Recovers from a crash of a previous run: destroys the orphan monitor
    /// and restores the saved topology.
    pub fn recover_orphaned_session_on_startup(&mut self) -> Vec<CoordinatorEvent> {
        let Ok(Some(orphan)) = self.snapshot_repository.try_load() else {
            return Vec::new();
        };

        if let Some(monitor_id) = orphan
            .virtual_monitor_id
            .as_deref()
            .filter(|id| !id.trim().is_empty())
        {
            let orphan_backend_id = orphan.backend_id.as_deref().unwrap_or_default();
            if let Some(backend) = self
                .backends
                .iter()
                .find(|backend| backend.backend_id().eq_ignore_ascii_case(orphan_backend_id))
            {
                backend.destroy_virtual_monitor(monitor_id);
            }
        }

        self.topology_manager.restore_snapshot(&orphan);
        self.snapshot_repository.delete();
        Vec::new()
    }

    /// Releases everything (idempotent).
    pub fn dispose(&mut self) -> Vec<CoordinatorEvent> {
        self.stop_extended_display()
    }

    fn teardown_active_resources(
        &mut self,
        snapshot_to_restore: Option<&DisplayTopologySnapshot>,
        events: &mut Vec<CoordinatorEvent>,
    ) {
        events.extend(self.cancel_reconnect_timer());
        events.extend(self.cancel_heartbeat());

        if let (Some(index), Some(instance)) =
            (self.active_backend_index, self.active_instance.clone())
        {
            self.backends[index].destroy_virtual_monitor(&instance.monitor_id);
        }

        if let Some(snapshot) = snapshot_to_restore {
            self.topology_manager.restore_snapshot(snapshot);
        }

        self.snapshot_repository.delete();
        if let Some(mut handle) = self.watchdog_handle.take() {
            handle.stop();
        }
        self.active_backend_index = None;
        self.active_instance = None;
        self.saved_snapshot = None;
        self.current_session = None;
    }

    fn start_heartbeat(&mut self, monitor_id: &str, events: &mut Vec<CoordinatorEvent>) {
        let interval_ms = if self.options.heartbeat_interval_ms > 0 {
            self.options.heartbeat_interval_ms
        } else {
            200
        };
        events.extend(self.cancel_heartbeat());
        self.heartbeat_active = true;
        events.push(CoordinatorEvent::HeartbeatStarted {
            monitor_id: monitor_id.to_owned(),
            interval_ms,
        });
    }

    fn cancel_heartbeat(&mut self) -> Vec<CoordinatorEvent> {
        if !self.heartbeat_active {
            return Vec::new();
        }
        self.heartbeat_active = false;
        vec![CoordinatorEvent::HeartbeatStopped]
    }

    fn start_reconnect_timer(&mut self, events: &mut Vec<CoordinatorEvent>) {
        let timeout_ms = if self.options.reconnect_timeout_ms > 0 {
            self.options.reconnect_timeout_ms
        } else {
            15_000
        };
        events.extend(self.cancel_reconnect_timer());
        self.reconnect_timer_active = true;
        events.push(CoordinatorEvent::ReconnectTimerStarted { timeout_ms });
    }

    fn cancel_reconnect_timer(&mut self) -> Vec<CoordinatorEvent> {
        if !self.reconnect_timer_active {
            return Vec::new();
        }
        self.reconnect_timer_active = false;
        vec![CoordinatorEvent::ReconnectTimerCancelled]
    }

    fn transition(
        &mut self,
        next_state: VirtualDisplayState,
        reason: Option<&str>,
        events: &mut Vec<CoordinatorEvent>,
    ) {
        let previous = self.state;
        self.state = next_state;
        events.push(CoordinatorEvent::StateChanged {
            previous,
            current: next_state,
            reason: reason.map(str::to_owned),
        });
    }
}
