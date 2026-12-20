//! Windows input simulator adapter.
//!
//! Implements the [`InputSimulatorService`](remote_control_app::ports::InputSimulatorService)
//! port with `SendInput` on Windows. The coordinate and flag mapping is
//! platform-independent so it runs in the Linux CI too; the Win32 calls are
//! only compiled on Windows.
//!
//! Difference from the reference: `WindowsInputSimulatorService` serializes
//! input through a worker thread and queue. This port takes `&mut self`, so
//! the caller wraps it in a mutex when it must be shared; no queue is needed.

pub mod coordinates;

pub use remote_control_app::ports::InputSimulatorService;

#[cfg(windows)]
mod simulator;

#[cfg(windows)]
pub use simulator::Win32InputSimulator;
