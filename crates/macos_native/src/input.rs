//! `CGEvent` input injection adapter implementing `remote_control_app::ports::InputSimulatorService`.

use std::collections::HashSet;

use remote_control_app::ports::InputSimulatorService;
use remote_control_domain::input::{InputEventType, RemoteInputMessage};
use screen_sharing_domain::capture::CaptureSource;

use crate::permissions::MacOsPrivacyPermissions;

/// Dispatched macOS `CGEvent` descriptor.
#[derive(Clone, Debug, PartialEq)]
pub struct DispatchedCgEvent {
    /// Event kind.
    pub event_type: InputEventType,
    /// Global macOS Quartz display X coordinate.
    pub display_x: f64,
    /// Global macOS Quartz display Y coordinate.
    pub display_y: f64,
    /// Key code (for keyboard events).
    pub key_code: i32,
}

/// `CGEvent` simulator enforcing macOS Accessibility permission checks.
pub struct CgEventInputInjector {
    permissions: MacOsPrivacyPermissions,
    origin_x: f64,
    origin_y: f64,
    width: f64,
    height: f64,
    held_keys: HashSet<i32>,
    events: Vec<DispatchedCgEvent>,
}

impl CgEventInputInjector {
    /// Creates a new `CGEvent` injector with the current TCC permissions snapshot.
    #[must_use]
    pub fn new(permissions: MacOsPrivacyPermissions) -> Self {
        Self {
            permissions,
            origin_x: 0.0,
            origin_y: 0.0,
            width: 1920.0,
            height: 1080.0,
            held_keys: HashSet::new(),
            events: Vec::new(),
        }
    }

    /// Updates the TCC permissions snapshot.
    pub fn set_permissions(&mut self, permissions: MacOsPrivacyPermissions) {
        self.permissions = permissions;
    }

    /// Returns recorded `CGEvent` descriptors.
    #[must_use]
    pub fn dispatched_events(&self) -> &[DispatchedCgEvent] {
        &self.events
    }
}

impl InputSimulatorService for CgEventInputInjector {
    fn simulate_input(&mut self, input: &RemoteInputMessage) {
        if !self.permissions.can_inject_input() {
            return;
        }
        let x = self.origin_x + f64::from(input.normalized_x.clamp(0.0, 1.0)) * self.width;
        let y = self.origin_y + f64::from(input.normalized_y.clamp(0.0, 1.0)) * self.height;
        match input.event_type {
            InputEventType::KeyDown => {
                self.held_keys.insert(input.key_code);
            }
            InputEventType::KeyUp => {
                self.held_keys.remove(&input.key_code);
            }
            _ => {}
        }
        self.events.push(DispatchedCgEvent {
            event_type: input.event_type,
            display_x: x,
            display_y: y,
            key_code: input.key_code,
        });
    }

    fn set_target_source(&mut self, source: &CaptureSource) {
        self.origin_x = f64::from(source.x);
        self.origin_y = f64::from(source.y);
        self.width = f64::from(source.width.max(1));
        self.height = f64::from(source.height.max(1));
    }

    fn release_injected_inputs(&mut self) {
        let keys: Vec<i32> = self.held_keys.drain().collect();
        for key_code in keys {
            self.events.push(DispatchedCgEvent {
                event_type: InputEventType::KeyUp,
                display_x: self.origin_x,
                display_y: self.origin_y,
                key_code,
            });
        }
    }
}
