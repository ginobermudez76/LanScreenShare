//! WASAPI loopback capture of the system mix or of one process tree.
//!
//! Port of `WasapiAudioCaptureService` + `ProcessLoopbackAudioCapture`:
//!
//! 1. try process loopback (`VAD\Process_Loopback`): include the requested
//!    process tree, or exclude our own process for whole-desktop capture;
//! 2. for whole-desktop capture, fall back to the classic default-render
//!    loopback when process loopback is unavailable;
//! 3. for an explicit PID, do not fall back (the reference refuses to mix the
//!    rest of the desktop into an isolated capture).
//!
//! The worker thread owns every COM interface and publishes only a stop flag
//! and a running flag.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use audio_app::ports::{AudioCaptureService, AudioObserver, AudioServiceError};
use audio_domain::protocol::AudioSourceType;
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS,
    AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
    AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, ActivateAudioInterfaceAsync,
    IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
    IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
    IMMDeviceEnumerator, MMDeviceEnumerator, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
    eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CoCreateInstance, StructuredStorage::InitPropVariantFromBuffer,
};
use windows::core::{HRESULT, IUnknown, Interface, implement};

use super::{
    AudioEvent, ComApartment, MixFormat, copy_buffer, format_ptr, now_millis, read_mix_format,
    wave_format_extensible,
};
use crate::convert::{self, AudioFormatSpec, CapturedChunkMeta, PROCESS_SAMPLE_RATES};

/// One-second buffer requested from process loopback, like the reference.
const PROCESS_BUFFER_DURATION_HNS: i64 = 10_000_000;
/// 100 ms buffer for the classic loopback stream.
const LOOPBACK_BUFFER_DURATION_HNS: i64 = 1_000_000;
/// Poll interval while waiting for the audio event (reference: `WaitAny` 20 ms).
const CAPTURE_WAIT_TIMEOUT_MS: u32 = 20;
/// How long the reference waits for `ActivateAudioInterfaceAsync`.
const ACTIVATION_TIMEOUT_MS: u64 = 2_500;
/// `AUDCLNT_BUFFERFLAGS_SILENT`.
const SILENT_FLAG: u32 = 2;

/// WASAPI loopback capture of the system mix or of one process tree.
#[derive(Default)]
pub struct WasapiAudioCapture {
    session: Option<CaptureSession>,
    running: Arc<AtomicBool>,
}

impl WasapiAudioCapture {
    /// Creates a stopped capture service.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn start(
        &mut self,
        process_id: u32,
        explicit_process: bool,
        observer: Arc<dyn AudioObserver>,
    ) -> Result<(), AudioServiceError> {
        self.stop_capture();

        let stop = Arc::new(AtomicBool::new(false));
        let running = Arc::clone(&self.running);
        let thread_stop = Arc::clone(&stop);
        let (ready_sender, ready_receiver) = mpsc::sync_channel(1);

        let args = CaptureWorkerArgs {
            stop: thread_stop,
            running,
            process_id,
            explicit_process,
            observer,
            ready: ready_sender,
        };
        let thread = std::thread::Builder::new()
            .name("wasapi-capture".to_owned())
            .spawn(move || run_capture(args))
            .map_err(|error| {
                AudioServiceError::new(format!("cannot spawn capture thread: {error}"))
            })?;

        match ready_receiver.recv() {
            Ok(Ok(())) => {
                self.session = Some(CaptureSession { stop, thread });
                Ok(())
            }
            Ok(Err(message)) => {
                stop.store(true, Ordering::SeqCst);
                let _ = thread.join();
                Err(AudioServiceError::new(message))
            }
            Err(_) => {
                stop.store(true, Ordering::SeqCst);
                let _ = thread.join();
                Err(AudioServiceError::new(
                    "capture thread exited during startup",
                ))
            }
        }
    }
}

impl AudioCaptureService for WasapiAudioCapture {
    fn is_capturing(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    fn start_capture(&mut self, observer: Arc<dyn AudioObserver>) -> Result<(), AudioServiceError> {
        self.start(0, false, observer)
    }

    fn start_capture_process(
        &mut self,
        process_id: u32,
        observer: Arc<dyn AudioObserver>,
    ) -> Result<(), AudioServiceError> {
        self.start(process_id, true, observer)
    }

    fn stop_capture(&mut self) {
        if let Some(session) = self.session.take() {
            session.stop.store(true, Ordering::SeqCst);
            let _ = session.thread.join();
        }
        self.running.store(false, Ordering::SeqCst);
    }
}

impl Drop for WasapiAudioCapture {
    fn drop(&mut self) {
        self.stop_capture();
    }
}

struct CaptureSession {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

struct CaptureWorkerArgs {
    stop: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    process_id: u32,
    explicit_process: bool,
    observer: Arc<dyn AudioObserver>,
    ready: mpsc::SyncSender<Result<(), String>>,
}

/// Resolves the capture mode and runs it until `stop` is set.
fn run_capture(args: CaptureWorkerArgs) {
    let apartment = match ComApartment::initialize_mta() {
        Ok(apartment) => apartment,
        Err(error) => {
            let _ = args.ready.send(Err(error));
            return;
        }
    };

    let started = match start_process_capture(args.process_id, Arc::clone(&args.observer)) {
        Ok(engine) => Ok(engine),
        Err(process_error) if args.explicit_process => Err(process_error),
        Err(process_error) => start_global_capture(args.observer).map_err(|global_error| {
            format!(
                "process loopback failed ({process_error}); system loopback failed \
                 ({global_error})"
            )
        }),
    };

    match started {
        Ok(engine) => {
            args.running.store(true, Ordering::SeqCst);
            // Clears the flag even if an observer panics on this thread.
            let _running_guard = RunningGuard(&args.running);
            let _ = args.ready.send(Ok(()));
            engine.run(&args.stop);
        }
        Err(error) => {
            let _ = args.ready.send(Err(error));
        }
    }

    drop(apartment);
}

/// Clears the running flag when the capture thread ends, including unwinds.
struct RunningGuard<'a>(&'a AtomicBool);

impl Drop for RunningGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Opens the process-loopback client and initializes the capture pipeline.
fn start_process_capture(
    process_id: u32,
    observer: Arc<dyn AudioObserver>,
) -> Result<CaptureEngine, String> {
    let client = activate_process_audio_client(process_id)?;
    let format = initialize_process_client(&client)?;
    CaptureEngine::start(client, format, AudioSourceType::DESKTOP, observer)
}

/// Opens the classic loopback client on the default render endpoint.
#[allow(unsafe_code)] // Win32 COM/audio FFI
fn start_global_capture(observer: Arc<dyn AudioObserver>) -> Result<CaptureEngine, String> {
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
    let format = unsafe { read_mix_format(mix.0) }?;

    unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            LOOPBACK_BUFFER_DURATION_HNS,
            0,
            mix.0,
            None,
        )
    }
    .map_err(|error| format!("IAudioClient::Initialize(loopback) failed: {error}"))?;

    CaptureEngine::start(client, format, AudioSourceType::DESKTOP, observer)
}

/// Activates `VAD\Process_Loopback` and waits for the async activation.
#[allow(unsafe_code)] // Win32 COM/audio FFI
fn activate_process_audio_client(process_id: u32) -> Result<IAudioClient, String> {
    let include_process = process_id > 0;
    let target_process_id = if include_process {
        process_id
    } else {
        std::process::id()
    };
    let mode = if include_process {
        PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE
    } else {
        PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE
    };

    let params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: target_process_id,
                ProcessLoopbackMode: mode,
            },
        },
    };

    let (sender, receiver) = mpsc::channel();
    let handler: IActivateAudioInterfaceCompletionHandler = ActivationHandler {
        result: Mutex::new(Some(sender)),
    }
    .into();

    let params_size = u32::try_from(size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>()).unwrap_or(0);
    let activation_params =
        unsafe { InitPropVariantFromBuffer((&raw const params).cast::<c_void>(), params_size) }
            .map_err(|error| format!("InitPropVariantFromBuffer failed: {error}"))?;

    let operation = unsafe {
        ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&raw const activation_params),
            &handler,
        )
    }
    .map_err(|error| format!("ActivateAudioInterfaceAsync failed: {error}"))?;

    let outcome = receiver.recv_timeout(Duration::from_millis(ACTIVATION_TIMEOUT_MS));

    // Keep the activation params, handler and operation alive until the
    // callback completed, like the reference's finally block.
    drop(operation);
    drop(activation_params);
    drop(handler);

    match outcome {
        Ok(Ok(raw)) => {
            let interface = unsafe { IUnknown::from_raw(raw as *mut c_void) };
            interface
                .cast::<IAudioClient>()
                .map_err(|error| format!("activated interface is not IAudioClient: {error}"))
        }
        Ok(Err(error)) => Err(error),
        Err(error) => Err(format!("timed out waiting for audio activation: {error}")),
    }
}

/// COM completion handler that forwards the activated interface pointer.
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct ActivationHandler {
    result: Mutex<Option<mpsc::Sender<Result<usize, String>>>>,
}

impl IActivateAudioInterfaceCompletionHandler_Impl for ActivationHandler_Impl {
    fn ActivateCompleted(
        &self,
        activate_operation: Option<&IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let handler = windows::core::IUnknownImpl::get_impl(self);
        let outcome = read_activation_result(activate_operation);
        if let Some(sender) = handler
            .result
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            let _ = sender.send(outcome);
        }
        Ok(())
    }
}

/// Extracts the activated interface pointer from the completion operation.
#[allow(unsafe_code)] // Win32 COM FFI
fn read_activation_result(
    operation: Option<&IActivateAudioInterfaceAsyncOperation>,
) -> Result<usize, String> {
    let operation =
        operation.ok_or_else(|| "activation completed without an operation".to_owned())?;
    let mut activate_result = HRESULT(0);
    let mut interface: Option<IUnknown> = None;
    unsafe { operation.GetActivateResult(&raw mut activate_result, &raw mut interface) }
        .map_err(|error| format!("GetActivateResult failed: {error}"))?;
    if activate_result.is_err() {
        return Err(format!(
            "audio interface activation failed with HRESULT 0x{:08X}",
            activate_result.0
        ));
    }
    let interface = interface.ok_or_else(|| "activation returned no interface".to_owned())?;
    // Transfer ownership of the reference as a plain integer so the
    // interface (not Send) never crosses threads inside a COM wrapper.
    Ok(interface.into_raw() as usize)
}

/// Negotiates the process-loopback format: 48 kHz first, then 44.1 kHz.
fn initialize_process_client(client: &IAudioClient) -> Result<AudioFormatSpec, String> {
    let mut last_error = String::new();
    for sample_rate in PROCESS_SAMPLE_RATES {
        match try_initialize_at_rate(client, sample_rate) {
            Ok(()) => return Ok(AudioFormatSpec::ieee_float(sample_rate, 2, 32)),
            Err(error) => {
                last_error =
                    format!("IAudioClient::Initialize at {sample_rate} Hz failed: {error}");
            }
        }
    }
    Err(last_error)
}

/// Initializes one sample rate, retrying without the automatic converters.
#[allow(unsafe_code)] // Win32 audio FFI
fn try_initialize_at_rate(client: &IAudioClient, sample_rate: u32) -> windows::core::Result<()> {
    let format = wave_format_extensible(AudioFormatSpec::ieee_float(sample_rate, 2, 32));
    let format_ptr = format_ptr(&format);
    let base_flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
    let flags =
        base_flags | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;

    unsafe {
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags,
                PROCESS_BUFFER_DURATION_HNS,
                0,
                format_ptr,
                None,
            )
            .or_else(|_| {
                client.Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    base_flags,
                    PROCESS_BUFFER_DURATION_HNS,
                    0,
                    format_ptr,
                    None,
                )
            })
    }
}

/// An initialized capture stream; owns its COM interfaces on one thread.
struct CaptureEngine {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    event: AudioEvent,
    format: AudioFormatSpec,
    source: AudioSourceType,
    observer: Arc<dyn AudioObserver>,
}

impl CaptureEngine {
    /// Starts the stream and returns the engine that drives it.
    #[allow(unsafe_code)] // Win32 audio FFI
    fn start(
        client: IAudioClient,
        format: AudioFormatSpec,
        source: AudioSourceType,
        observer: Arc<dyn AudioObserver>,
    ) -> Result<Self, String> {
        let event = AudioEvent::create()?;
        unsafe { client.SetEventHandle(event.handle()) }
            .map_err(|error| format!("IAudioClient::SetEventHandle failed: {error}"))?;
        let capture = unsafe { client.GetService::<IAudioCaptureClient>() }
            .map_err(|error| format!("GetService(IAudioCaptureClient) failed: {error}"))?;
        unsafe { client.Start() }
            .map_err(|error| format!("IAudioClient::Start failed: {error}"))?;
        Ok(Self {
            client,
            capture,
            event,
            format,
            source,
            observer,
        })
    }

    /// Waits for audio until `stop` is set, then tears the stream down.
    fn run(mut self, stop: &AtomicBool) {
        while !stop.load(Ordering::SeqCst) {
            if self.event.wait(CAPTURE_WAIT_TIMEOUT_MS) {
                self.drain();
            }
        }
        self.shutdown();
    }

    #[allow(unsafe_code)] // Win32 audio FFI
    fn shutdown(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }

    /// Drains all packets currently queued in the capture buffer.
    fn drain(&mut self) {
        while self.has_queued_packet() {
            let Some(buffer) = self.read_next_packet() else {
                return;
            };
            if !buffer.is_empty() {
                let meta = CapturedChunkMeta {
                    format: self.format,
                    source: self.source,
                    timestamp: now_millis(),
                };
                self.observer
                    .on_audio_captured(convert::captured_chunk(buffer, meta));
            }
        }
    }

    #[allow(unsafe_code)] // Win32 audio FFI
    fn has_queued_packet(&self) -> bool {
        matches!(unsafe { self.capture.GetNextPacketSize() }, Ok(size) if size > 0)
    }

    #[allow(unsafe_code)] // Win32 audio FFI
    fn read_next_packet(&self) -> Option<Vec<u8>> {
        let mut data: *mut u8 = ptr::null_mut();
        let mut frames = 0_u32;
        let mut flags = 0_u32;
        unsafe {
            self.capture
                .GetBuffer(&raw mut data, &raw mut frames, &raw mut flags, None, None)
        }
        .ok()?;

        let buffer = copy_captured_bytes(
            RawCaptureBuffer {
                data,
                frames,
                flags,
            },
            self.format.frame_bytes(),
        );
        let _ = unsafe { self.capture.ReleaseBuffer(frames) };
        Some(buffer)
    }
}

#[derive(Clone, Copy)]
struct RawCaptureBuffer {
    data: *const u8,
    frames: u32,
    flags: u32,
}

fn copy_captured_bytes(raw: RawCaptureBuffer, frame_bytes: usize) -> Vec<u8> {
    let byte_count = usize::try_from(raw.frames).unwrap_or(0) * frame_bytes;
    if byte_count == 0 {
        return Vec::new();
    }

    let mut buffer = vec![0_u8; byte_count];
    let is_audible = raw.flags & SILENT_FLAG == 0;
    if is_audible && !raw.data.is_null() {
        #[allow(unsafe_code)] // Win32 audio buffer copy
        unsafe {
            copy_buffer(raw.data, buffer.as_mut_ptr(), byte_count);
        }
    }
    buffer
}
