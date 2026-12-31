//! Device trust domain.
//!
//! Pure rules for pairing, device permissions and session establishment.
//! Nothing here touches the operating system, the network or the UI; those
//! live in adapters and application services.

pub mod channel_attachment;
pub mod handshake;
pub mod paired_device;
pub mod pairing;
pub mod permissions;
pub mod sas;
pub mod secure_desktop_policy;
pub mod session;
pub mod token;
