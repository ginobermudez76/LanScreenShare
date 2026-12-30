//! Configuration and OS invariants for the iOS `ReplayKit` Broadcast Upload Extension.

use serde::{Deserialize, Serialize};

/// Shared App Group identifier linking the main iOS app and Broadcast Extension.
pub const DEFAULT_APP_GROUP_ID: &str = "group.com.lanscreenshare";
/// Default TCP port for the primary mTLS video stream.
pub const DEFAULT_STREAM_PORT: u16 = 5001;
/// Default TCP port for the mTLS audio stream.
pub const DEFAULT_AUDIO_PORT: u16 = 5002;
/// Hard iOS `ReplayKit` memory limit (50 MiB).
pub const IOS_EXTENSION_MEMORY_LIMIT_MIB: u32 = 50;
/// Target sustained memory ceiling (ADR-007 / Issue #64: < 35 MiB).
pub const TARGET_SUSTAINED_MEMORY_MIB: u32 = 35;

/// Runtime configuration loaded from the shared iOS App Group container.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IosBroadcastConfig {
    /// Shared App Group identifier (`group.com.lanscreenshare`).
    pub app_group_id: String,
    /// Primary video stream port (5001).
    pub stream_port: u16,
    /// Audio stream port (5002).
    pub audio_port: u16,
    /// Target H.264 frames per second (Baseline profile, 0 B-frames).
    pub target_fps: u32,
    /// Target video bitrate in kbps.
    pub target_bitrate_kbps: u32,
    /// Whether app audio (`.audioApp`) is forwarded.
    pub capture_app_audio: bool,
    /// Whether microphone audio (`.audioMic`) is forwarded.
    pub capture_microphone: bool,
}

impl Default for IosBroadcastConfig {
    fn default() -> Self {
        Self {
            app_group_id: DEFAULT_APP_GROUP_ID.to_owned(),
            stream_port: DEFAULT_STREAM_PORT,
            audio_port: DEFAULT_AUDIO_PORT,
            target_fps: 60,
            target_bitrate_kbps: 8_000,
            capture_app_audio: true,
            capture_microphone: false,
        }
    }
}

impl IosBroadcastConfig {
    /// iOS forbids injecting touches or keystrokes outside the host app;
    /// an iOS sender MUST always advertise `IsRemoteControlAllowed = false` (ADR-007).
    #[must_use]
    pub const fn is_remote_control_allowed(&self) -> bool {
        false
    }
}
