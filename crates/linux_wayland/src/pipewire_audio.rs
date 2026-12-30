//! `PipeWire` / `PulseAudio` audio capture & playback adapter implementing
//! `audio_app::ports::{AudioCaptureService, AudioPlayerService}`.

use std::collections::VecDeque;
use std::sync::Arc;

use audio_app::ports::{AudioCaptureService, AudioObserver, AudioPlayerService, AudioServiceError};
use audio_domain::protocol::CapturedAudioChunk;

/// Maximum buffered playback chunks before dropping stale audio.
const MAX_BUFFERED_CHUNKS: usize = 32;

/// `PipeWire` / `PulseAudio` system & per-process audio capture adapter.
#[derive(Default)]
pub struct PipeWireAudioCapture {
    capturing: bool,
    target_pid: Option<u32>,
    observer: Option<Arc<dyn AudioObserver>>,
}

impl PipeWireAudioCapture {
    /// Creates an idle `PipeWire` capture adapter.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Currently targeted process ID for per-app `PipeWire` node routing, if any.
    #[must_use]
    pub const fn target_process_id(&self) -> Option<u32> {
        self.target_pid
    }

    /// Delivers a PCM chunk captured from the `PipeWire` graph to the observer.
    pub fn push_captured_chunk(&self, chunk: CapturedAudioChunk) {
        if self.capturing
            && let Some(observer) = &self.observer
        {
            observer.on_audio_captured(chunk);
        }
    }
}

impl AudioCaptureService for PipeWireAudioCapture {
    fn is_capturing(&self) -> bool {
        self.capturing
    }

    fn start_capture(&mut self, observer: Arc<dyn AudioObserver>) -> Result<(), AudioServiceError> {
        self.target_pid = None;
        self.observer = Some(observer);
        self.capturing = true;
        Ok(())
    }

    fn start_capture_process(
        &mut self,
        process_id: u32,
        observer: Arc<dyn AudioObserver>,
    ) -> Result<(), AudioServiceError> {
        if process_id == 0 {
            return Err(AudioServiceError::new("process_id must be non-zero"));
        }
        self.target_pid = Some(process_id);
        self.observer = Some(observer);
        self.capturing = true;
        Ok(())
    }

    fn stop_capture(&mut self) {
        self.capturing = false;
        self.observer = None;
        self.target_pid = None;
    }
}

/// `PipeWire` / `PulseAudio` low-latency PCM16 playback adapter.
pub struct PipeWireAudioPlayer {
    playing: bool,
    muted: bool,
    volume: f32,
    queue: VecDeque<CapturedAudioChunk>,
}

impl Default for PipeWireAudioPlayer {
    fn default() -> Self {
        Self {
            playing: false,
            muted: false,
            volume: 1.0,
            queue: VecDeque::new(),
        }
    }
}

impl PipeWireAudioPlayer {
    /// Creates an idle `PipeWire` playback adapter.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Pops the next queued chunk for the `PipeWire` audio callback.
    pub fn pop_next_chunk(&mut self) -> Option<CapturedAudioChunk> {
        self.queue.pop_front()
    }
}

impl AudioPlayerService for PipeWireAudioPlayer {
    fn is_playing(&self) -> bool {
        self.playing
    }

    fn is_muted(&self) -> bool {
        self.muted
    }

    fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
    }

    fn volume(&self) -> f32 {
        self.volume
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
    }

    fn current_buffered_duration_ms(&self) -> i32 {
        i32::try_from(self.queue.len()).unwrap_or(i32::MAX) * 20
    }

    fn play_chunk(&mut self, chunk: &CapturedAudioChunk) {
        if self.muted || chunk.data.is_empty() {
            return;
        }
        if self.queue.len() >= MAX_BUFFERED_CHUNKS {
            self.queue.pop_front();
        }
        self.queue.push_back(chunk.clone());
        self.playing = true;
    }

    fn clear_buffer(&mut self) {
        self.queue.clear();
    }

    fn stop(&mut self) {
        self.playing = false;
        self.queue.clear();
    }
}
