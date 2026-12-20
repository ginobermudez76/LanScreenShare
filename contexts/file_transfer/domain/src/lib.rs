//! File transfer domain.
//!
//! Packet framing (`LSSF`), chunk payloads and the control DTOs exchanged
//! over the file-transfer channel. Filesystem access is an adapter concern.

pub mod packet;
