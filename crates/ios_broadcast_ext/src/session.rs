//! Lightweight session state machine for `RPBroadcastSampleHandler`.

use audio_domain::protocol::AudioSourceType;

use crate::config::{
    IOS_EXTENSION_MEMORY_LIMIT_MIB, IosBroadcastConfig, TARGET_SUSTAINED_MEMORY_MIB,
};
use crate::encoder::{
    AudioSampleMeta, EncodedVideoFrameMeta, PacketizeError, packetize_audio_samples,
    packetize_h264_frame,
};

/// Memory footprint snapshot reported by the iOS Broadcast Extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryBudgetStatus {
    /// Current resident memory in MiB.
    pub resident_mib: u32,
    /// Whether memory is within the sustained target (`< 35 MiB`).
    pub within_target: bool,
    /// Whether memory is approaching the 50 MiB OS termination limit (`>= 45 MiB`).
    pub near_os_limit: bool,
}

/// Lightweight broadcast session driven by Swift's `RPBroadcastSampleHandler`.
pub struct IosBroadcastSession {
    config: IosBroadcastConfig,
    active: bool,
    video_frames_sent: u64,
    audio_chunks_sent: u64,
}

impl IosBroadcastSession {
    /// Creates a new stopped broadcast session with `config`.
    #[must_use]
    pub const fn new(config: IosBroadcastConfig) -> Self {
        Self {
            config,
            active: false,
            video_frames_sent: 0,
            audio_chunks_sent: 0,
        }
    }

    /// Starts the broadcast session.
    pub fn start(&mut self) {
        self.active = true;
    }

    /// Stops the broadcast session.
    pub fn stop(&mut self) {
        self.active = false;
    }

    /// Whether the broadcast session is currently active.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// Always returns `false` on iOS per platform policy (ADR-007).
    #[must_use]
    pub const fn is_remote_control_allowed(&self) -> bool {
        self.config.is_remote_control_allowed()
    }

    /// Total `LSS2` video frames packetized in this session.
    #[must_use]
    pub const fn video_frames_sent(&self) -> u64 {
        self.video_frames_sent
    }

    /// Total `LSA1` audio chunks packetized in this session.
    #[must_use]
    pub const fn audio_chunks_sent(&self) -> u64 {
        self.audio_chunks_sent
    }

    /// Evaluates the extension's resident memory against the 35 MiB target and 50 MiB OS limit.
    #[must_use]
    pub const fn check_memory_budget(resident_mib: u32) -> MemoryBudgetStatus {
        MemoryBudgetStatus {
            resident_mib,
            within_target: resident_mib < TARGET_SUSTAINED_MEMORY_MIB,
            near_os_limit: resident_mib >= IOS_EXTENSION_MEMORY_LIMIT_MIB.saturating_sub(5),
        }
    }

    /// Packetizes one H.264 Annex-B video frame into `LSS2` wire bytes.
    ///
    /// # Errors
    ///
    /// Returns [`PacketizeError`] if the frame is invalid.
    pub fn submit_video_frame(
        &mut self,
        meta: EncodedVideoFrameMeta,
        annex_b_payload: &[u8],
    ) -> Result<Vec<u8>, PacketizeError> {
        let packet = packetize_h264_frame(meta, annex_b_payload)?;
        self.video_frames_sent = self.video_frames_sent.saturating_add(1);
        Ok(packet)
    }

    /// Packetizes one `ReplayKit` audio buffer into `LSA1` wire bytes if enabled
    /// in configuration; returns `Ok(None)` when that audio source is muted.
    ///
    /// # Errors
    ///
    /// Returns [`PacketizeError`] if `pcm_bytes` is empty.
    pub fn submit_audio_sample(
        &mut self,
        meta: AudioSampleMeta,
        pcm_bytes: &[u8],
    ) -> Result<Option<Vec<u8>>, PacketizeError> {
        let enabled = match meta.source {
            AudioSourceType::DESKTOP => self.config.capture_app_audio,
            AudioSourceType::MICROPHONE => self.config.capture_microphone,
            _ => false,
        };
        if !enabled {
            return Ok(None);
        }
        let packet = packetize_audio_samples(meta, pcm_bytes)?;
        self.audio_chunks_sent = self.audio_chunks_sent.saturating_add(1);
        Ok(Some(packet))
    }
}
