//! Windows WASAPI microphone capture (`eCapture` default endpoint).
//!
//! Port of `LanScreenShare.Media.WasapiMicrophoneCaptureService`:
//! selects the default `eCapture` endpoint (`eMultimedia` -> `eCommunications`),
//! captures shared-mode audio into [`audio_domain::protocol::CapturedAudioChunk`]
//! tagged with [`AudioSourceType::MICROPHONE`] or [`AudioSourceType::VIEWER_MICROPHONE`].

use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;

use audio_app::ports::{AudioCaptureService, AudioObserver, AudioServiceError};
use audio_domain::protocol::AudioSourceType;
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, IAudioCaptureClient, IAudioClient,
    IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eCommunications, eMultimedia,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};

use super::{AudioEvent, ComApartment, MixFormat, copy_buffer, now_millis, read_mix_format};
use crate::convert::{AudioFormatSpec, CapturedChunkMeta, captured_chunk};
use crate::microphone::{MicrophoneCaptureConfig, MicrophoneRolePreference};

const MIC_BUFFER_DURATION_HNS: i64 = 1_000_000;
const CAPTURE_WAIT_TIMEOUT_MS: u32 = 20;
const SILENT_FLAG: u32 = 2;

/// Native Windows WASAPI microphone capture service.
pub struct WasapiMicrophoneCapture {
    config: MicrophoneCaptureConfig,
    session: Option<MicSession>,
    running: Arc<AtomicBool>,
}

impl Default for WasapiMicrophoneCapture {
    fn default() -> Self {
        Self::new(MicrophoneCaptureConfig::host_microphone())
    }
}

impl WasapiMicrophoneCapture {
    /// Creates a stopped WASAPI microphone capture service with `config`.
    #[must_use]
    pub fn new(config: MicrophoneCaptureConfig) -> Self {
        Self {
            config,
            session: None,
            running: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Creates a service configured for [`AudioSourceType::MICROPHONE`].
    #[must_use]
    pub fn host() -> Self {
        Self::new(MicrophoneCaptureConfig::host_microphone())
    }

    /// Creates a service configured for [`AudioSourceType::VIEWER_MICROPHONE`].
    #[must_use]
    pub fn viewer() -> Self {
        Self::new(MicrophoneCaptureConfig::viewer_microphone())
    }

    /// Returns the configured [`AudioSourceType`].
    #[must_use]
    pub const fn source_type(&self) -> AudioSourceType {
        self.config.source_type
    }
}

impl AudioCaptureService for WasapiMicrophoneCapture {
    fn is_capturing(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    fn start_capture(&mut self, observer: Arc<dyn AudioObserver>) -> Result<(), AudioServiceError> {
        self.stop_capture();

        let stop = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let args = MicWorkerArgs {
            config: self.config,
            stop: Arc::clone(&stop),
            running: Arc::clone(&self.running),
            observer,
            ready: ready_tx,
        };
        let thread = std::thread::Builder::new()
            .name("wasapi-mic-capture".to_owned())
            .spawn(move || run_mic_worker(&args))
            .map_err(|error| {
                AudioServiceError::new(format!("cannot spawn microphone capture thread: {error}"))
            })?;

        wait_for_worker_ready(&ready_rx, stop, thread).map(|session| {
            self.session = Some(session);
        })
    }

    fn start_capture_process(
        &mut self,
        _process_id: u32,
        observer: Arc<dyn AudioObserver>,
    ) -> Result<(), AudioServiceError> {
        self.start_capture(observer)
    }

    fn stop_capture(&mut self) {
        if let Some(session) = self.session.take() {
            session.stop.store(true, Ordering::SeqCst);
            let _ = session.thread.join();
        }
        self.running.store(false, Ordering::SeqCst);
    }
}

impl Drop for WasapiMicrophoneCapture {
    fn drop(&mut self) {
        self.stop_capture();
    }
}

struct MicSession {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

struct MicWorkerArgs {
    config: MicrophoneCaptureConfig,
    stop: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    observer: Arc<dyn AudioObserver>,
    ready: mpsc::SyncSender<Result<(), String>>,
}

fn wait_for_worker_ready(
    ready_rx: &mpsc::Receiver<Result<(), String>>,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
) -> Result<MicSession, AudioServiceError> {
    match ready_rx.recv() {
        Ok(Ok(())) => Ok(MicSession { stop, thread }),
        Ok(Err(message)) => {
            stop.store(true, Ordering::SeqCst);
            let _ = thread.join();
            Err(AudioServiceError::new(message))
        }
        Err(_) => {
            stop.store(true, Ordering::SeqCst);
            let _ = thread.join();
            Err(AudioServiceError::new(
                "microphone capture thread exited during startup",
            ))
        }
    }
}

fn run_mic_worker(args: &MicWorkerArgs) {
    let _com = match ComApartment::initialize_mta() {
        Ok(com) => com,
        Err(message) => {
            let _ = args.ready.send(Err(message));
            return;
        }
    };

    let stream = match open_microphone_stream(args.config.role_preference) {
        Ok(stream) => stream,
        Err(message) => {
            let _ = args.ready.send(Err(message));
            return;
        }
    };

    args.running.store(true, Ordering::SeqCst);
    let _ = args.ready.send(Ok(()));

    drain_loop(&stream, &args.stop, args.config.source_type, &args.observer);

    #[allow(unsafe_code)] // Win32 COM FFI
    unsafe {
        let _ = stream.client.Stop();
    }
    args.running.store(false, Ordering::SeqCst);
}

struct MicStream {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    event: AudioEvent,
    format: AudioFormatSpec,
}

#[allow(unsafe_code)] // Win32 COM/WASAPI FFI
fn open_microphone_stream(preference: MicrophoneRolePreference) -> Result<MicStream, String> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|error| format!("MMDeviceEnumerator creation failed: {error}"))?;

    let device = select_capture_endpoint(&enumerator, preference)?;
    let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
        .map_err(|error| format!("IAudioClient activation failed: {error}"))?;

    let raw_format = unsafe { client.GetMixFormat() }
        .map_err(|error| format!("GetMixFormat failed: {error}"))?;
    let mix_guard = MixFormat(raw_format);
    let format = unsafe { read_mix_format(mix_guard.0) }?;

    unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            MIC_BUFFER_DURATION_HNS,
            0,
            mix_guard.0,
            None,
        )
    }
    .map_err(|error| format!("IAudioClient::Initialize failed: {error}"))?;

    let event = AudioEvent::create()?;
    unsafe { client.SetEventHandle(event.handle()) }
        .map_err(|error| format!("SetEventHandle failed: {error}"))?;
    let capture: IAudioCaptureClient = unsafe { client.GetService() }
        .map_err(|error| format!("GetService(IAudioCaptureClient) failed: {error}"))?;
    unsafe { client.Start() }.map_err(|error| format!("IAudioClient::Start failed: {error}"))?;

    Ok(MicStream {
        client,
        capture,
        event,
        format,
    })
}

#[allow(unsafe_code)] // Win32 COM/WASAPI FFI
fn select_capture_endpoint(
    enumerator: &IMMDeviceEnumerator,
    preference: MicrophoneRolePreference,
) -> Result<IMMDevice, String> {
    let roles = match preference {
        MicrophoneRolePreference::MultimediaThenCommunications => [eMultimedia, eCommunications],
        MicrophoneRolePreference::CommunicationsThenMultimedia => [eCommunications, eMultimedia],
    };

    let mut last_error = String::from("no capture endpoint available");
    for role in roles {
        match unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, role) } {
            Ok(device) => return Ok(device),
            Err(error) => last_error = format!("GetDefaultAudioEndpoint failed: {error}"),
        }
    }
    Err(last_error)
}

fn drain_loop(
    stream: &MicStream,
    stop: &AtomicBool,
    source: AudioSourceType,
    observer: &Arc<dyn AudioObserver>,
) {
    while !stop.load(Ordering::SeqCst) {
        let _ = stream.event.wait(CAPTURE_WAIT_TIMEOUT_MS);
        if stop.load(Ordering::SeqCst) {
            break;
        }
        drain_available_packets(stream, source, observer);
    }
}

#[allow(unsafe_code)] // Win32 COM/WASAPI FFI
fn drain_available_packets(
    stream: &MicStream,
    source: AudioSourceType,
    observer: &Arc<dyn AudioObserver>,
) {
    let frame_bytes = stream.format.frame_bytes().max(1);
    loop {
        let Ok(packet_frames) = (unsafe { stream.capture.GetNextPacketSize() }) else {
            break;
        };
        if packet_frames == 0 {
            break;
        }
        let mut data_ptr = ptr::null_mut();
        let mut frames = 0_u32;
        let mut flags = 0_u32;
        if unsafe {
            stream.capture.GetBuffer(
                &raw mut data_ptr,
                &raw mut frames,
                &raw mut flags,
                None,
                None,
            )
        }
        .is_err()
        {
            break;
        }

        let byte_len = (frames as usize).saturating_mul(frame_bytes);
        let payload = read_packet_bytes(data_ptr, byte_len, flags);
        let _ = unsafe { stream.capture.ReleaseBuffer(frames) };

        if !payload.is_empty() {
            let meta = CapturedChunkMeta {
                format: stream.format,
                source,
                timestamp: now_millis(),
            };
            observer.on_audio_captured(captured_chunk(payload, meta));
        }
    }
}

#[allow(unsafe_code)] // Win32 audio buffer copy
fn read_packet_bytes(data_ptr: *mut u8, byte_len: usize, flags: u32) -> Vec<u8> {
    if byte_len == 0 {
        return Vec::new();
    }
    let mut payload = vec![0_u8; byte_len];
    if (flags & SILENT_FLAG) == 0 && !data_ptr.is_null() {
        unsafe { copy_buffer(data_ptr, payload.as_mut_ptr(), byte_len) };
    }
    payload
}
