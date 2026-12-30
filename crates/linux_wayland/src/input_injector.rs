//! Wayland input injection adapter (`libei` / `RemoteDesktop` portal / `XTest` fallback)
//! implementing `remote_control_app::ports::InputSimulatorService`.

use std::collections::HashSet;

use remote_control_app::ports::InputSimulatorService;
use remote_control_domain::input::{InputEventType, RemoteInputMessage, RemoteMouseButton};
use screen_sharing_domain::capture::CaptureSource;

/// Selected Linux input injection transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinuxInputBackend {
    /// Emulated Input (`libei`) via `org.freedesktop.portal.RemoteDesktop`.
    LibEiPortal,
    /// Legacy X11 `XTest` fallback when running under Xorg/`XWayland`.
    XTestFallback,
}

/// Translated Wayland/`XTest` input action ready for backend dispatch.
#[derive(Clone, Debug, PartialEq)]
pub struct DispatchedLinuxInput {
    /// Backend selected for delivery.
    pub backend: LinuxInputBackend,
    /// Event kind.
    pub event_type: InputEventType,
    /// Absolute X coordinate inside the target stream.
    pub pixel_x: f64,
    /// Absolute Y coordinate inside the target stream.
    pub pixel_y: f64,
    /// Virtual key code (for keyboard events).
    pub key_code: i32,
}

/// Wayland input simulator tracking pressed keys/buttons for safe release on disconnect.
pub struct WaylandInputInjector {
    backend: LinuxInputBackend,
    target_width: f64,
    target_height: f64,
    pressed_keys: HashSet<i32>,
    pressed_buttons: HashSet<RemoteMouseButton>,
    dispatched: Vec<DispatchedLinuxInput>,
}

impl WaylandInputInjector {
    /// Creates an injector targeting `backend`.
    #[must_use]
    pub fn new(backend: LinuxInputBackend) -> Self {
        Self {
            backend,
            target_width: 1920.0,
            target_height: 1080.0,
            pressed_keys: HashSet::new(),
            pressed_buttons: HashSet::new(),
            dispatched: Vec::new(),
        }
    }

    /// Returns all dispatched actions recorded so far.
    #[must_use]
    pub fn dispatched_events(&self) -> &[DispatchedLinuxInput] {
        &self.dispatched
    }

    /// Number of currently held keys and mouse buttons.
    #[must_use]
    pub fn active_hold_count(&self) -> usize {
        self.pressed_keys.len() + self.pressed_buttons.len()
    }
}

impl InputSimulatorService for WaylandInputInjector {
    fn simulate_input(&mut self, input: &RemoteInputMessage) {
        let clamped_x = f64::from(input.normalized_x.clamp(0.0, 1.0));
        let clamped_y = f64::from(input.normalized_y.clamp(0.0, 1.0));
        match input.event_type {
            InputEventType::KeyDown => {
                self.pressed_keys.insert(input.key_code);
            }
            InputEventType::KeyUp => {
                self.pressed_keys.remove(&input.key_code);
            }
            InputEventType::MouseDown => {
                self.pressed_buttons.insert(input.button);
            }
            InputEventType::MouseUp => {
                self.pressed_buttons.remove(&input.button);
            }
            _ => {}
        }

        self.dispatched.push(DispatchedLinuxInput {
            backend: self.backend,
            event_type: input.event_type,
            pixel_x: clamped_x * self.target_width,
            pixel_y: clamped_y * self.target_height,
            key_code: input.key_code,
        });
    }

    fn set_target_source(&mut self, source: &CaptureSource) {
        self.target_width = f64::from(source.width.max(1));
        self.target_height = f64::from(source.height.max(1));
    }

    fn release_injected_inputs(&mut self) {
        let keys: Vec<i32> = self.pressed_keys.drain().collect();
        for key_code in keys {
            self.dispatched.push(DispatchedLinuxInput {
                backend: self.backend,
                event_type: InputEventType::KeyUp,
                pixel_x: 0.0,
                pixel_y: 0.0,
                key_code,
            });
        }
        let buttons: Vec<RemoteMouseButton> = self.pressed_buttons.drain().collect();
        for _ in buttons {
            self.dispatched.push(DispatchedLinuxInput {
                backend: self.backend,
                event_type: InputEventType::MouseUp,
                pixel_x: 0.0,
                pixel_y: 0.0,
                key_code: 0,
            });
        }
    }
}
