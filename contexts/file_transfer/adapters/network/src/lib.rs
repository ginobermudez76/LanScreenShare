//! Network adapter for the file transfer context.
//!
//! Covers LSFT packet framing, strict path-traversal sanitization, disk-backed
//! [`session::FileTransferPeerSession`], and TCP/mTLS server/client orchestration.

pub mod channel;
pub mod client;
pub mod path_safety;
pub mod server;
pub mod session;
