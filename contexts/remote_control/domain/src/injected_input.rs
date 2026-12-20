//! Tracks the keys and mouse buttons actually injected by the app.
//!
//! Port of `LanScreenShare.Core.Security.InjectedInputTracker` (ADR-001
//! section 9). Only injected inputs are recorded, so a disconnect or revoke
//! can release exactly those and never touch the host's physical keyboard.
//!
//! The reference is thread-safe via an internal lock; this port keeps an
//! internal mutex for the same reason (input thread and cleanup path share
//! it), so every method takes `&self`.

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::input::RemoteMouseButton;

#[derive(Debug, Default)]
struct InjectedState {
    pressed_keys: HashSet<i32>,
    pressed_mouse_buttons: HashSet<RemoteMouseButton>,
}

/// Records injected key and button state for idempotent release.
#[derive(Debug, Default)]
pub struct InjectedInputTracker {
    state: Mutex<InjectedState>,
}

impl InjectedInputTracker {
    /// Creates an empty tracker.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a key state. Only virtual key codes in `1..=0xFF` are tracked,
    /// like the reference.
    pub fn record_key(&self, key_code: i32, is_down: bool) {
        if !(1..=0xFF).contains(&key_code) {
            return;
        }
        let mut state = self.lock();
        if is_down {
            state.pressed_keys.insert(key_code);
        } else {
            state.pressed_keys.remove(&key_code);
        }
    }

    /// Records a mouse button state. `None` is ignored.
    pub fn record_mouse_button(&self, button: RemoteMouseButton, is_down: bool) {
        if button == RemoteMouseButton::NONE {
            return;
        }
        let mut state = self.lock();
        if is_down {
            state.pressed_mouse_buttons.insert(button);
        } else {
            state.pressed_mouse_buttons.remove(&button);
        }
    }

    /// Whether a key is currently recorded as pressed.
    #[must_use]
    pub fn is_key_pressed(&self, key_code: i32) -> bool {
        self.lock().pressed_keys.contains(&key_code)
    }

    /// Whether a mouse button is currently recorded as pressed.
    #[must_use]
    pub fn is_mouse_button_pressed(&self, button: RemoteMouseButton) -> bool {
        self.lock().pressed_mouse_buttons.contains(&button)
    }

    /// Sorted snapshot of the keys pending release.
    #[must_use]
    pub fn pressed_keys_snapshot(&self) -> Vec<i32> {
        let mut keys: Vec<i32> = self.lock().pressed_keys.iter().copied().collect();
        keys.sort_unstable();
        keys
    }

    /// Snapshot of the mouse buttons pending release, ordered by wire value.
    #[must_use]
    pub fn pressed_mouse_buttons_snapshot(&self) -> Vec<RemoteMouseButton> {
        let mut buttons: Vec<RemoteMouseButton> =
            self.lock().pressed_mouse_buttons.iter().copied().collect();
        buttons.sort_by_key(|button| button.to_wire());
        buttons
    }

    /// Clears every recorded input.
    pub fn reset(&self) {
        let mut state = self.lock();
        state.pressed_keys.clear();
        state.pressed_mouse_buttons.clear();
    }

    fn lock(&self) -> MutexGuard<'_, InjectedState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_key_down_and_up() {
        let tracker = InjectedInputTracker::new();
        tracker.record_key(0x41, true);
        assert!(tracker.is_key_pressed(0x41));
        tracker.record_key(0x41, false);
        assert!(!tracker.is_key_pressed(0x41));
    }

    #[test]
    fn ignores_out_of_range_keys() {
        let tracker = InjectedInputTracker::new();
        tracker.record_key(0, true);
        tracker.record_key(0x100, true);
        tracker.record_key(-1, true);
        assert_eq!(tracker.pressed_keys_snapshot(), Vec::<i32>::new());
    }

    #[test]
    fn tracks_mouse_buttons_but_not_none() {
        let tracker = InjectedInputTracker::new();
        tracker.record_mouse_button(RemoteMouseButton::LEFT, true);
        tracker.record_mouse_button(RemoteMouseButton::NONE, true);
        assert_eq!(
            tracker.pressed_mouse_buttons_snapshot(),
            vec![RemoteMouseButton::LEFT]
        );
        tracker.record_mouse_button(RemoteMouseButton::LEFT, false);
        assert_eq!(tracker.pressed_mouse_buttons_snapshot(), Vec::new());
    }

    #[test]
    fn snapshots_are_sorted_and_idempotent() {
        let tracker = InjectedInputTracker::new();
        for key in [9, 3, 7] {
            tracker.record_key(key, true);
        }
        tracker.record_key(7, true);
        assert_eq!(tracker.pressed_keys_snapshot(), vec![3, 7, 9]);
    }

    #[test]
    fn reset_clears_everything() {
        let tracker = InjectedInputTracker::new();
        tracker.record_key(0x41, true);
        tracker.record_mouse_button(RemoteMouseButton::RIGHT, true);
        tracker.reset();
        assert_eq!(tracker.pressed_keys_snapshot(), Vec::<i32>::new());
        assert_eq!(tracker.pressed_mouse_buttons_snapshot(), Vec::new());
    }
}
