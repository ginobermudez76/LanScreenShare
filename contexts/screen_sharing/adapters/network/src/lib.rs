//! Network adapter for the primary video/session channel (port 5001).
//!
//! - [`session_handshake`]: JSON handshake exchange (tokens, permissions).
//! - [`video_channel`]: `LSS1`/`LSS2` frame I/O, permission updates and
//!   end-of-stream signalling.

pub mod session_handshake;
pub mod video_channel;
