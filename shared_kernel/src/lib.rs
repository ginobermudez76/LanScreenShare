//! Shared kernel: the small set of types that every bounded context agrees on.
//!
//! Keep this crate tiny. Only types that are genuinely common to several
//! contexts belong here; anything owned by one context lives in that context.

pub mod channel;
pub mod clock;
pub mod dotnet_guid;
pub mod hex;
pub mod ids;
pub mod platform;
pub mod settings;
