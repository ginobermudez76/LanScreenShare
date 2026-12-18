//! Network adapter for the file transfer context.
//!
//! LSFT packet I/O over any async stream, typically the TLS stream of port
//! 5004 after the device-trust attachment handshake. The codec lives in
//! `file_transfer_domain::packet`.

pub mod channel;
