//! WASAPI render-side playback with buffering, volume and mute.
//!
//! Port of `WasapiAudioPlayerService`: the first chunk lazily opens a
//! shared-mode render client, chunks are queued in a managed buffer that is
//! dropped when it grows past 80 ms, and volume/mute are applied to the
//! samples before they are queued. The reference hands the chunk format to
//! `WasapiOut`; this port initializes the render client with the device mix
//! format and converts every chunk to it (sample type, channels, rate), so
//! playback also works when the sender and the output device disagree.
//!
//! The worker thread owns every COM interface; the public service only shares
//! a mutex-protected queue and flags.

use std::collections::VecDeque;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use audio_app::ports::AudioPlayerService;
use audio_domain::protocol::CapturedAudioChunk;
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, IAudioClient, IAudioRenderClient,
    IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};

use super::{AudioEvent, ComApartment, MixFormat, read_mix_format};
use crate::convert::{self, AudioFormatSpec, BufferDurationMs, SampleEncoding, VolumeLevel};

/// 50 ms render buffer (the reference asks `WasapiOut` for 25 ms).
const PLAYBACK_BUFFER_DURATION_HNS: i64 = 500_000;
/// Wait for buffer space between queue checks.
const RENDER_WAIT_TIMEOUT_MS: u32 = 5;
/// Idle poll while there is nothing to play.
const IDLE_POLL_MS: u64 = 5;

/// WASAPI shared-mode renderer with a managed queue.
pub struct WasapiAudioPlayer {
    state: Arc<Mutex<PlaybackState>>,
    worker: Option<PlaybackWorker>,
}

impl WasapiAudioPlayer {
    /// Creates a player without opening the audio device (it opens lazily on
    /// the first chunk, like the reference).
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(PlaybackState::default())),
            worker: None,
        }
    }

    fn lock(&self) -> MutexGuard<'_, PlaybackState> {
        lock_poisoned(&self.state)
    }

    /// Starts the playback worker on first use.
    fn ensure_worker(&mut self) {
        if self.worker.is_some() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let state = Arc::clone(&self.state);
        if let Ok(thread) = std::thread::Builder::new()
            .name("wasapi-playback".to_owned())
            .spawn(move || playback_worker(&thread_stop, &state))
        {
            self.worker = Some(PlaybackWorker { stop, thread });
        }
        // Without a worker chunks stay queued and are dropped by the
        // overflow policy; there is no port method to report this.
    }
}

impl Default for WasapiAudioPlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioPlayerService for WasapiAudioPlayer {
    fn is_playing(&self) -> bool {
        self.lock().playing
    }

    fn is_muted(&self) -> bool {
        self.lock().muted
    }

    fn set_muted(&mut self, muted: bool) {
        self.lock().muted = muted;
    }

    fn volume(&self) -> f32 {
        self.lock().volume.raw()
    }

    fn set_volume(&mut self, volume: f32) {
        self.lock().volume = VolumeLevel::clamped(volume);
    }

    fn current_buffered_duration_ms(&self) -> i32 {
        self.lock().buffered.truncated_i32()
    }

    fn play_chunk(&mut self, chunk: &CapturedAudioChunk) {
        if chunk.data.is_empty() {
            return;
        }
        self.ensure_worker();

        let mut state = self.lock();
        let volume = if state.muted {
            VolumeLevel::MUTED
        } else {
            state.volume
        };
        let mut data = chunk.data.clone();
        convert::apply_volume(&mut data, SampleEncoding::from_chunk(chunk), volume);

        // The reference drops everything buffered once it is over 80 ms.
        if state.buffered.should_clear_buffer() {
            state.queue.clear();
            state.buffered = BufferDurationMs::default();
        }

        let format = convert::spec_from_chunk(chunk);
        state.buffered = state
            .buffered
            .plus(BufferDurationMs::from_chunk_bytes(&data, format));
        state.queue.push_back(QueuedChunk { data, format });
    }

    fn clear_buffer(&mut self) {
        let mut state = self.lock();
        state.queue.clear();
        state.buffered = BufferDurationMs::default();
    }

    fn stop(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.stop.store(true, Ordering::SeqCst);
            let _ = worker.thread.join();
        }
        let mut state = self.lock();
        state.queue.clear();
        state.buffered = BufferDurationMs::default();
        state.format = None;
        state.playing = false;
    }
}

impl Drop for WasapiAudioPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

struct PlaybackWorker {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

struct QueuedChunk {
    data: Vec<u8>,
    format: AudioFormatSpec,
}

struct PlaybackState {
    queue: VecDeque<QueuedChunk>,
    buffered: BufferDurationMs,
    format: Option<AudioFormatSpec>,
    playing: bool,
    volume: VolumeLevel,
    muted: bool,
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self {
            queue: VecDeque::new(),
            buffered: BufferDurationMs::default(),
            format: None,
            playing: false,
            volume: VolumeLevel::UNITY,
            muted: false,
        }
    }
}

fn lock_poisoned(state: &Mutex<PlaybackState>) -> MutexGuard<'_, PlaybackState> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Owns the render client for its whole life on one thread.
fn playback_worker(stop: &AtomicBool, state: &Arc<Mutex<PlaybackState>>) {
    let Ok(apartment) = ComApartment::initialize_mta() else {
        return;
    };

    let mut renderer: Option<Renderer> = None;
    while !stop.load(Ordering::SeqCst) {
        if renderer.is_none() {
            let has_work = lock_poisoned(state).queue.front().is_some();
            if !has_work {
                std::thread::sleep(Duration::from_millis(IDLE_POLL_MS));
                continue;
            }
            if let Ok(started) = Renderer::start(Arc::clone(state)) {
                renderer = Some(started);
            } else {
                // The device refused the stream: drop the audio, like the
                // reference when `WasapiOut.Init` throws.
                let mut state = lock_poisoned(state);
                state.queue.clear();
                state.buffered = BufferDurationMs::default();
                drop(state);
                std::thread::sleep(Duration::from_millis(IDLE_POLL_MS));
            }
        }

        if let Some(current) = renderer.as_mut() {
            current.fill();
            let _ = current.event.wait(RENDER_WAIT_TIMEOUT_MS);
        }
    }

    if let Some(mut current) = renderer.take() {
        current.shutdown();
    }
    let mut state = lock_poisoned(state);
    state.queue.clear();
    state.buffered = BufferDurationMs::default();
    state.format = None;
    state.playing = false;
    drop(state);
    drop(apartment);
}

/// One initialized render stream.
struct Renderer {
    client: IAudioClient,
    render: IAudioRenderClient,
    event: AudioEvent,
    spec: AudioFormatSpec,
    buffer_frames: u32,
    pending: Vec<u8>,
    pending_offset: usize,
    state: Arc<Mutex<PlaybackState>>,
}

impl Renderer {
    /// Opens the default render endpoint with its mix format.
    #[allow(unsafe_code)] // Win32 COM/audio FFI
    fn start(state: Arc<Mutex<PlaybackState>>) -> Result<Self, String> {
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
                .map_err(|error| format!("CoCreateInstance(MMDeviceEnumerator) failed: {error}"))?;
        let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) }
            .map_err(|error| format!("GetDefaultAudioEndpoint(render) failed: {error}"))?;
        let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
            .map_err(|error| format!("IMMDevice::Activate(IAudioClient) failed: {error}"))?;
        let mix = unsafe { client.GetMixFormat() }
            .map_err(|error| format!("IAudioClient::GetMixFormat failed: {error}"))?;
        let mix = MixFormat(mix);
        let spec = unsafe { read_mix_format(mix.0) }?;

        let event = AudioEvent::create()?;
        unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                PLAYBACK_BUFFER_DURATION_HNS,
                0,
                mix.0,
                None,
            )
        }
        .map_err(|error| format!("IAudioClient::Initialize(render) failed: {error}"))?;
        drop(mix);

        unsafe { client.SetEventHandle(event.handle()) }
            .map_err(|error| format!("IAudioClient::SetEventHandle failed: {error}"))?;
        let render = unsafe { client.GetService::<IAudioRenderClient>() }
            .map_err(|error| format!("GetService(IAudioRenderClient) failed: {error}"))?;
        let buffer_frames = unsafe { client.GetBufferSize() }
            .map_err(|error| format!("IAudioClient::GetBufferSize failed: {error}"))?;
        unsafe { client.Start() }
            .map_err(|error| format!("IAudioClient::Start failed: {error}"))?;

        {
            let mut state = lock_poisoned(&state);
            state.format = Some(spec);
            state.playing = true;
        }

        Ok(Self {
            client,
            render,
            event,
            spec,
            buffer_frames,
            pending: Vec::new(),
            pending_offset: 0,
            state,
        })
    }

    /// Moves queued audio into the device buffer while it has room.
    #[allow(unsafe_code)] // Win32 audio FFI
    fn fill(&mut self) {
        loop {
            let Ok(padding) = (unsafe { self.client.GetCurrentPadding() }) else {
                return;
            };
            let available = self.buffer_frames.saturating_sub(padding);
            if available == 0 {
                return;
            }
            if self.pending_offset >= self.pending.len() && !self.load_next_chunk() {
                return;
            }

            let frame_bytes = self.spec.frame_bytes();
            if frame_bytes == 0 {
                self.clear_pending();
                return;
            }
            if self.write_pending_frames(available, frame_bytes).is_none() {
                return;
            }
        }
    }

    fn clear_pending(&mut self) {
        self.pending.clear();
        self.pending_offset = 0;
    }

    #[allow(unsafe_code)] // Win32 audio FFI
    fn write_pending_frames(&mut self, available: u32, frame_bytes: usize) -> Option<()> {
        let pending_frames = (self.pending.len() - self.pending_offset) / frame_bytes;
        if pending_frames == 0 {
            self.clear_pending();
            return Some(());
        }

        let frames = available.min(u32::try_from(pending_frames).unwrap_or(u32::MAX));
        let byte_count = usize::try_from(frames).unwrap_or(0) * frame_bytes;
        let start = self.pending_offset;
        let end = start + byte_count;

        let destination = unsafe { self.render.GetBuffer(frames) }.ok()?;
        if destination.is_null() {
            return None;
        }
        let source = self.pending[start..end].as_ptr();
        #[allow(unsafe_code)] // Win32 audio buffer copy
        unsafe {
            ptr::copy_nonoverlapping(source, destination, byte_count);
        }
        unsafe { self.render.ReleaseBuffer(frames, 0) }.ok()?;

        self.pending_offset = end;
        if self.pending_offset >= self.pending.len() {
            self.clear_pending();
        }
        Some(())
    }

    /// Pops and converts the next chunk, if any.
    fn load_next_chunk(&mut self) -> bool {
        loop {
            let chunk = {
                let mut state = lock_poisoned(&self.state);
                let Some(chunk) = state.queue.pop_front() else {
                    return false;
                };
                // The chunk leaves the managed buffer as soon as it is taken
                // for playback, like BufferedWaveProvider.
                state.buffered = state
                    .buffered
                    .saturating_sub(BufferDurationMs::from_chunk_bytes(
                        &chunk.data,
                        chunk.format,
                    ));
                chunk
            };

            if let Some(converted) =
                convert::convert_interleaved(&chunk.data, chunk.format, self.spec)
            {
                if !converted.is_empty() {
                    self.pending = converted;
                    self.pending_offset = 0;
                    return true;
                }
            }
        }
    }

    #[allow(unsafe_code)] // Win32 audio FFI
    fn shutdown(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}
