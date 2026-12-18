//! Wireless display application layer.
//!
//! The coordinator is a synchronous state machine: platform effects
//! (heartbeat loops, reconnect timers) are returned as
//! [`CoordinatorEvent`](coordinator::CoordinatorEvent) values and executed by
//! the runtime adapter. This keeps the lifecycle rules testable without an
//! async runtime, which the migration has not chosen yet.

pub mod coordinator;
pub mod ports;
