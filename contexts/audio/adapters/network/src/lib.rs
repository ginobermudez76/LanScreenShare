//! Network adapter for the audio context.
//!
//! Packet I/O for the audio channel (port 5002) over any async stream,
//! typically the TLS stream after the device-trust attachment handshake.
//! The LSA1 codec itself lives in `audio_domain::protocol`.

pub mod channel;
pub mod server;
