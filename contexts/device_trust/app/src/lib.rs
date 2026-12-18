//! Device trust application layer.
//!
//! Orchestrates pairing and session lifecycles on top of the domain rules.
//! Adapters (DPAPI, Keychain, keyring, network, UI) implement the ports
//! declared in [`ports`].

pub mod memory_store;
pub mod ports;
pub mod session_authority;
pub mod trusted_device;
