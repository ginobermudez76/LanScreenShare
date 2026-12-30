//! Port of `ParsecVddBackend.cs`, `VirtualDriversVddBackend.cs`, and
//! `VirtualDisplayDriverInstallerService.cs`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use wireless_display_app::ports::{BackendError, VirtualDisplayBackend};
use wireless_display_domain::backend::{VirtualDisplayBackendCapabilities, VirtualDisplayInstance};
use wireless_display_domain::mode::{VirtualDisplayMode, VirtualDisplayModeValidator};

/// Stable backend identifier for `Virtual-Display-Driver` (`MttVDD`).
pub const VIRTUAL_DRIVERS_BACKEND_ID: &str = "virtual-drivers-vdd";
/// Stable backend identifier for `ParsecVDD`.
pub const PARSEC_VDD_BACKEND_ID: &str = "parsec-vdd";

struct VddBackendCore {
    backend_id: &'static str,
    driver_installed: bool,
    monitors: Mutex<HashMap<String, VirtualDisplayInstance>>,
    next_id: AtomicU64,
}

impl VddBackendCore {
    fn new(backend_id: &'static str, driver_installed: bool) -> Self {
        Self {
            backend_id,
            driver_installed,
            monitors: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
        }
    }

    fn capabilities(&self) -> VirtualDisplayBackendCapabilities {
        VirtualDisplayBackendCapabilities {
            backend_id: self.backend_id.to_owned(),
            has_native_kernel_watchdog: self.backend_id == PARSEC_VDD_BACKEND_ID,
            native_watchdog_timeout_ms: if self.backend_id == PARSEC_VDD_BACKEND_ID {
                3_000
            } else {
                0
            },
            requires_admin_for_hotplug: false,
            supports_dynamic_mode_change: true,
        }
    }

    fn create_monitor(
        &self,
        mode: VirtualDisplayMode,
    ) -> Result<VirtualDisplayInstance, BackendError> {
        if !self.driver_installed {
            return Err(BackendError::new(format!(
                "driver '{}' is not installed",
                self.backend_id
            )));
        }
        if !VirtualDisplayModeValidator::is_supported(&mode) {
            return Err(BackendError::new(
                "requested virtual display mode is unsupported",
            ));
        }
        let id = format!(
            "{}-mon-{}",
            self.backend_id,
            self.next_id.fetch_add(1, Ordering::SeqCst)
        );
        let instance = VirtualDisplayInstance {
            backend_id: self.backend_id.to_owned(),
            monitor_id: id.clone(),
            device_name: Some(format!(r"\\.\DISPLAY_{}", id.to_uppercase())),
            mode,
            ..VirtualDisplayInstance::default()
        };
        self.lock().insert(id, instance.clone());
        Ok(instance)
    }

    fn update_mode(&self, monitor_id: &str, mode: VirtualDisplayMode) -> bool {
        if !VirtualDisplayModeValidator::is_supported(&mode) {
            return false;
        }
        let mut guard = self.lock();
        let Some(instance) = guard.get_mut(monitor_id) else {
            return false;
        };
        instance.mode = mode;
        true
    }

    fn destroy_monitor(&self, monitor_id: &str) -> bool {
        self.lock().remove(monitor_id).is_some()
    }

    fn send_heartbeat(&self, monitor_id: &str) -> bool {
        self.lock().contains_key(monitor_id)
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, VirtualDisplayInstance>> {
        self.monitors.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Adapter for `Virtual-Display-Driver` (`IddSampleDriver` / `MttVDD`).
pub struct VirtualDriversVddBackend {
    core: VddBackendCore,
}

impl VirtualDriversVddBackend {
    /// Creates a backend with explicit driver installation state.
    #[must_use]
    pub fn new(driver_installed: bool) -> Self {
        Self {
            core: VddBackendCore::new(VIRTUAL_DRIVERS_BACKEND_ID, driver_installed),
        }
    }
}

impl VirtualDisplayBackend for VirtualDriversVddBackend {
    fn backend_id(&self) -> &str {
        self.core.backend_id
    }

    fn capabilities(&self) -> VirtualDisplayBackendCapabilities {
        self.core.capabilities()
    }

    fn is_driver_installed(&self) -> bool {
        self.core.driver_installed
    }

    fn create_virtual_monitor(
        &self,
        mode: VirtualDisplayMode,
    ) -> Result<VirtualDisplayInstance, BackendError> {
        self.core.create_monitor(mode)
    }

    fn update_mode(&self, monitor_id: &str, mode: VirtualDisplayMode) -> bool {
        self.core.update_mode(monitor_id, mode)
    }

    fn destroy_virtual_monitor(&self, monitor_id: &str) -> bool {
        self.core.destroy_monitor(monitor_id)
    }

    fn send_heartbeat(&self, monitor_id: &str) -> bool {
        self.core.send_heartbeat(monitor_id)
    }
}

/// Adapter for `ParsecVDD`.
pub struct ParsecVddBackend {
    core: VddBackendCore,
}

impl ParsecVddBackend {
    /// Creates a `ParsecVDD` backend with explicit driver installation state.
    #[must_use]
    pub fn new(driver_installed: bool) -> Self {
        Self {
            core: VddBackendCore::new(PARSEC_VDD_BACKEND_ID, driver_installed),
        }
    }
}

impl VirtualDisplayBackend for ParsecVddBackend {
    fn backend_id(&self) -> &str {
        self.core.backend_id
    }

    fn capabilities(&self) -> VirtualDisplayBackendCapabilities {
        self.core.capabilities()
    }

    fn is_driver_installed(&self) -> bool {
        self.core.driver_installed
    }

    fn create_virtual_monitor(
        &self,
        mode: VirtualDisplayMode,
    ) -> Result<VirtualDisplayInstance, BackendError> {
        self.core.create_monitor(mode)
    }

    fn update_mode(&self, monitor_id: &str, mode: VirtualDisplayMode) -> bool {
        self.core.update_mode(monitor_id, mode)
    }

    fn destroy_virtual_monitor(&self, monitor_id: &str) -> bool {
        self.core.destroy_monitor(monitor_id)
    }

    fn send_heartbeat(&self, monitor_id: &str) -> bool {
        self.core.send_heartbeat(monitor_id)
    }
}

/// Installation plan produced by `VirtualDisplayDriverInstallerService`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriverInstallPlan {
    /// Target backend identifier.
    pub backend_id: String,
    /// Path to the `.inf` driver descriptor.
    pub inf_path: String,
    /// Whether UAC elevation is required to run `pnputil`.
    pub requires_elevation: bool,
}

/// Builds a deterministic driver installation plan for a virtual display backend.
#[must_use]
pub fn plan_driver_install(backend_id: &str, inf_path: &str) -> DriverInstallPlan {
    DriverInstallPlan {
        backend_id: backend_id.to_owned(),
        inf_path: inf_path.to_owned(),
        requires_elevation: true,
    }
}
