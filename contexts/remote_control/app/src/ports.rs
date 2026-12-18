//! Ports implemented by input adapters.
//!
//! Mirrors `LanScreenShare.Core.Interfaces.IInputSimulatorService`.

use remote_control_domain::input::RemoteInputMessage;
use screen_sharing_domain::capture::CaptureSource;

/// Injects remote input into the local desktop.
pub trait InputSimulatorService: Send + Sync {
    /// Applies one remote input event.
    fn simulate_input(&mut self, input: &RemoteInputMessage);
    /// Sets the capture source that remote coordinates refer to.
    ///
    /// Takes the public capture model of the screen sharing context; the
    /// alternative would be duplicating its geometry here.
    fn set_target_source(&mut self, source: &CaptureSource);
    /// Idempotently releases every injected key and mouse button.
    fn release_injected_inputs(&mut self);
}
