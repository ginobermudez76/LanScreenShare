//! Ports implemented by audio adapters.
//!
//! Mirrors `LanScreenShare.Core.Interfaces` (`IAudioCaptureService`,
//! `IAudioPlayerService`). The .NET events become an observer port.

use std::sync::Arc;

use audio_domain::protocol::CapturedAudioChunk;

/// Receives captured audio.
pub trait AudioObserver: Send + Sync {
    /// A chunk was captured.
    fn on_audio_captured(&self, chunk: CapturedAudioChunk);
}

/// Error returned by an audio adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioServiceError {
    message: String,
}

impl AudioServiceError {
    /// Wraps an adapter-specific message.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// Human-readable detail.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl std::fmt::Display for AudioServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AudioServiceError {}

/// Audio capture backend (`WASAPI` on Windows, `PipeWire` on Linux,
/// `CoreAudio` on macOS).
pub trait AudioCaptureService: Send + Sync {
    /// Whether capture is running.
    fn is_capturing(&self) -> bool;
    /// Starts capturing the system mix.
    ///
    /// # Errors
    ///
    /// Returns [`AudioServiceError`] when the backend cannot start.
    fn start_capture(&mut self, observer: Arc<dyn AudioObserver>) -> Result<(), AudioServiceError>;
    /// Starts capturing one process, when the platform supports it.
    ///
    /// # Errors
    ///
    /// Returns [`AudioServiceError`] when the backend cannot start.
    fn start_capture_process(
        &mut self,
        process_id: u32,
        observer: Arc<dyn AudioObserver>,
    ) -> Result<(), AudioServiceError>;
    /// Stops capture.
    fn stop_capture(&mut self);
}

/// Audio playback backend.
pub trait AudioPlayerService: Send + Sync {
    /// Whether audio is playing.
    fn is_playing(&self) -> bool;
    /// Whether output is muted.
    fn is_muted(&self) -> bool;
    /// Mutes or unmutes.
    fn set_muted(&mut self, muted: bool);
    /// Volume in `0.0..=1.0`.
    fn volume(&self) -> f32;
    /// Sets the volume.
    fn set_volume(&mut self, volume: f32);
    /// Buffered audio in milliseconds.
    fn current_buffered_duration_ms(&self) -> i32;
    /// Queues one chunk for playback.
    fn play_chunk(&mut self, chunk: &CapturedAudioChunk);
    /// Drops buffered audio.
    fn clear_buffer(&mut self);
    /// Stops playback.
    fn stop(&mut self);
}
