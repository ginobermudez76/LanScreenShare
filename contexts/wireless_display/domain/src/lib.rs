//! Wireless display domain.
//!
//! Pure models and protocol contracts for projecting the screen onto a
//! virtual extended monitor: display modes, projection invitations, the
//! signaling JSON message and the binary/JSON display control channel.
//! VDD/CCD drivers and topology changes are platform adapters.

pub mod backend;
pub mod control_packet;
pub mod invitation;
pub mod mode;
pub mod models;
pub mod signaling;
pub mod topology;
