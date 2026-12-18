//! Device discovery domain.
//!
//! Pure parsing and addressing rules for the UDP discovery protocol on port
//! 5000. Sockets and broadcast loops are transport adapters.

pub mod device_info;
pub mod discovery;
