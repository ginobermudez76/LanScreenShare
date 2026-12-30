//! Screen sharing domain.
//!
//! Pure rules for video streaming: telemetry interpretation and adaptive
//! bitrate control. Capture, encoding and transport are adapters.

pub mod abr;
pub mod capture;
pub mod protocol;
pub mod telemetry;
pub mod telemetry_packet;
