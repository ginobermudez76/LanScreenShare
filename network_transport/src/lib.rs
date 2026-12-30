//! Generic network transport mechanisms.
//!
//! Framing and byte-level helpers shared by every channel. No permissions,
//! no session rules, no business models: those live in their bounded context.

pub mod async_json_frame;
pub mod connection;
pub mod json_frame;
pub mod mtls;
pub mod tls;
