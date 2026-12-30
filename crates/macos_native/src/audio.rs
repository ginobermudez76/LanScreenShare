//! `CoreAudio` HAL PCM16 playback adapter implementing `audio_app::ports::AudioPlayerService`.

use std::collections::VecDeque;

use audio_app::ports::AudioPlayerService;
use audio_domain::protocol::CapturedAudioChunk;

const MAX_COREAUDIO_BUFFERS: usize = 32;

/// Low-latency `CoreAudio` playback queue for `LSA1` PCM16 streams.
pub struct CoreAudioPlayer {
    playing: bool,
    muted: bool,
    volume: f32,
    buffers: VecDeque<CapturedAudioChunk>,
}

impl Default for CoreAudioPlayer {
    fn default() -> Self {
        Self {
            playing: false,
            muted: false,
            volume: 1.0,
            buffers: VecDeque::new(),
        }
    }
}

impl CoreAudioPlayer {
    /// Creates a new stopped `CoreAudio` player.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Dequeues the next audio buffer for the `CoreAudio` render callback.
    pub fn pop_next_chunk(&mut self) -> Option<CapturedAudioChunk> {
        self.buffers.pop_front()
    }
}

impl AudioPlayerService for CoreAudioPlayer {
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
        i32::try_from(self.buffers.len()).unwrap_or(i32::MAX) * 20
    }

    fn play_chunk(&mut self, chunk: &CapturedAudioChunk) {
        if self.muted || chunk.data.is_empty() {
            return;
        }
        if self.buffers.len() >= MAX_COREAUDIO_BUFFERS {
            self.buffers.pop_front();
        }
        self.buffers.push_back(chunk.clone());
        self.playing = true;
    }

    fn clear_buffer(&mut self) {
        self.buffers.clear();
    }

    fn stop(&mut self) {
        self.playing = false;
        self.buffers.clear();
    }
}
