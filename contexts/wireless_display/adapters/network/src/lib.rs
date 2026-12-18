//! Network adapter for wireless display signaling.
//!
//! JSON message exchange on port 5005: 4-byte big-endian length prefix plus
//! UTF-8 JSON, capped at 16 KiB, as specified by
//! `LanScreenShare.Network.Security.DisplaySignalingServer/Client`.

pub mod signaling_channel;
