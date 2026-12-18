//! Network adapter for the control channel.
//!
//! The control port (5003) multiplexes two protocols over the same 28-byte
//! header: `LSI2` remote input and `LSDC` wireless display control. This
//! crate ports the dispatch loop of the .NET `TcpControlServer`/
//! `TcpControlClient` without the connection registry.

pub mod control_channel;
