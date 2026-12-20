//! Windows DXGI Desktop Duplication backend.
//!
//! Every Win32/DXGI call is wrapped in a small helper; `unsafe` is allowed per
//! function with the FFI justification, mirroring the Win32 input adapter.

mod cursor;
mod desktop;
mod runtime;
mod session;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use screen_sharing_app::ports::{CaptureObserver, MediaServiceError, ScreenCaptureService};
use screen_sharing_domain::capture::{
    CaptureProfile, CaptureSource, CaptureSourceType, CapturedFrame,
};
use shared_kernel::clock::{Clock, SystemClock};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};

use self::cursor::{CursorSpriteCache, sample_cursor};
use self::desktop::{attach_to_input_desktop, is_active_desktop_secure};
use self::runtime::{ComGuard, MmcssGuard, sleep_interruptible};
use self::session::DxgiSession;
use crate::cursor::{
    CursorRenderTarget, CursorSample, CursorTrackingState, blit_cursor, cursor_destination,
    should_redraw_cursor,
};
use crate::desktop::{DxgiDesktopDisposition, resolve_dxgi_disposition};
use crate::frame::{
    FrameAcquireStatus, FrameSignals, HostFpsTracker, acquire_timeout_ms, frame_interval_ms,
    should_dispatch_frame,
};
use crate::geometry::{normalize_resolution_scale, scale_dimensions};
use crate::output::{DxgiOutputDescriptor, DxgiOutputRect, output_device_name};
use crate::scaling::scale_bgra_bilinear;

/// Delay before retrying after a failed session.
const SESSION_RETRY_DELAY: Duration = Duration::from_millis(500);

/// Poll interval while a secure desktop is active.
const SECURE_DESKTOP_POLL: Duration = Duration::from_millis(350);

/// Chooses which DXGI output (monitor) the capture session duplicates.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DxgiTarget {
    /// Zero-based monitor index used when device name and bounds do not match.
    pub monitor_index: i32,
    /// Device name like `\\.\DISPLAY1`, matched case-insensitively.
    pub device_name: Option<String>,
    /// Desktop bounds matched exactly when no device name matches.
    pub bounds: DxgiOutputRect,
}

impl DxgiTarget {
    /// Builds a target from a capture source.
    #[must_use]
    pub fn from_capture_source(source: &CaptureSource) -> Self {
        Self {
            monitor_index: source.monitor_index,
            device_name: source.device_name.clone(),
            bounds: DxgiOutputRect::new(source.x, source.y, source.width, source.height),
        }
    }
}

/// DXGI Desktop Duplication capture service.
pub struct DxgiScreenCapture {
    target: Arc<Mutex<DxgiTarget>>,
    profile: Arc<Mutex<CaptureProfile>>,
    include_cursor: Arc<AtomicBool>,
    force_keyframe: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    capture_thread: Option<JoinHandle<()>>,
    last_error: Arc<Mutex<Option<String>>>,
}

impl DxgiScreenCapture {
    /// Creates the adapter with the first output and cursor drawing enabled.
    #[must_use]
    pub fn new() -> Self {
        Self {
            target: Arc::new(Mutex::new(DxgiTarget::default())),
            profile: Arc::new(Mutex::new(CaptureProfile::default())),
            include_cursor: Arc::new(AtomicBool::new(true)),
            force_keyframe: Arc::new(AtomicBool::new(true)),
            running: Arc::new(AtomicBool::new(false)),
            capture_thread: None,
            last_error: Arc::new(Mutex::new(None)),
        }
    }

    /// Creates the adapter with an explicit output target.
    #[must_use]
    pub fn with_target(target: DxgiTarget) -> Self {
        let adapter = Self::new();
        *adapter
            .target
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = target;
        adapter
    }

    /// Replaces the output target for the next session.
    pub fn set_target(&mut self, target: DxgiTarget) {
        *self.target.lock().unwrap_or_else(PoisonError::into_inner) = target;
    }

    /// Current output target.
    #[must_use]
    pub fn target(&self) -> DxgiTarget {
        self.target
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Enables or disables cursor compositing.
    pub fn set_include_cursor(&mut self, include: bool) {
        self.include_cursor.store(include, Ordering::SeqCst);
    }

    /// Whether cursor compositing is enabled.
    #[must_use]
    pub fn include_cursor(&self) -> bool {
        self.include_cursor.load(Ordering::SeqCst)
    }

    /// Last error reported by the capture thread, if any.
    #[must_use]
    pub fn last_error(&self) -> Option<String> {
        self.last_error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Default for DxgiScreenCapture {
    fn default() -> Self {
        Self::new()
    }
}

impl ScreenCaptureService for DxgiScreenCapture {
    fn is_capturing(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    fn start_capture(
        &mut self,
        profile: &CaptureProfile,
        observer: Arc<dyn CaptureObserver>,
    ) -> Result<(), MediaServiceError> {
        if self.is_capturing() {
            return Ok(());
        }
        *self.profile.lock().unwrap_or_else(PoisonError::into_inner) = profile.clone();
        self.running.store(true, Ordering::SeqCst);

        let running = Arc::clone(&self.running);
        let settings = Arc::clone(&self.profile);
        let target = Arc::clone(&self.target);
        let include_cursor = Arc::clone(&self.include_cursor);
        let force_keyframe = Arc::clone(&self.force_keyframe);
        let last_error = Arc::clone(&self.last_error);

        let spawned = std::thread::Builder::new()
            .name("dxgi-capture".to_owned())
            .spawn(move || {
                capture_main(
                    &running,
                    &settings,
                    &target,
                    &include_cursor,
                    &force_keyframe,
                    &last_error,
                    observer.as_ref(),
                );
            });

        match spawned {
            Ok(handle) => {
                self.capture_thread = Some(handle);
                Ok(())
            }
            Err(error) => {
                self.running.store(false, Ordering::SeqCst);
                Err(MediaServiceError::new(format!(
                    "cannot spawn DXGI capture thread: {error}"
                )))
            }
        }
    }

    fn update_settings(&mut self, profile: &CaptureProfile) {
        *self.profile.lock().unwrap_or_else(PoisonError::into_inner) = profile.clone();
    }

    fn stop_capture(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if let Some(handle) = self.capture_thread.take() {
            drop(handle.join());
        }
    }

    fn request_keyframe(&mut self) {
        self.force_keyframe.store(true, Ordering::SeqCst);
    }

    fn is_hardware_accelerated(&self) -> bool {
        true
    }
}

impl Drop for DxgiScreenCapture {
    fn drop(&mut self) {
        self.stop_capture();
    }
}

fn capture_main(
    running: &AtomicBool,
    profile: &Mutex<CaptureProfile>,
    target: &Mutex<DxgiTarget>,
    include_cursor: &AtomicBool,
    force_keyframe: &AtomicBool,
    last_error: &Mutex<Option<String>>,
    observer: &dyn CaptureObserver,
) {
    let _com = ComGuard::new();
    let _mmcss = MmcssGuard::new();
    let mut fps_tracker = HostFpsTracker::new(0);
    let fps_epoch = Instant::now();
    let mut secure_desktop_active = false;

    while running.load(Ordering::SeqCst) {
        let attachment = attach_to_input_desktop();
        let disposition = resolve_dxgi_disposition(attachment.is_secure, attachment.attached);
        if disposition == DxgiDesktopDisposition::PauseUnauthorizedSecureDesktop {
            if !secure_desktop_active {
                observer.on_secure_desktop_changed(true);
                secure_desktop_active = true;
            }
            wait_for_secure_desktop_exit(running);
            continue;
        }
        if secure_desktop_active {
            observer.on_secure_desktop_changed(false);
            secure_desktop_active = false;
        }

        let target_snapshot = target
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        match DxgiSession::create(&target_snapshot) {
            Ok(session) => {
                store_last_error(last_error, None);
                run_session(
                    &session,
                    running,
                    profile,
                    include_cursor,
                    force_keyframe,
                    observer,
                    &mut fps_tracker,
                    fps_epoch,
                );
            }
            Err(error) => {
                store_last_error(last_error, Some(error.message().to_owned()));
                sleep_interruptible(SESSION_RETRY_DELAY, running);
            }
        }
    }
}

fn wait_for_secure_desktop_exit(running: &AtomicBool) {
    while running.load(Ordering::SeqCst) && is_active_desktop_secure() {
        sleep_interruptible(SECURE_DESKTOP_POLL, running);
    }
}

#[allow(clippy::too_many_arguments)] // capture-loop state mirrors the reference
fn run_session(
    session: &DxgiSession,
    running: &AtomicBool,
    profile: &Mutex<CaptureProfile>,
    include_cursor: &AtomicBool,
    force_keyframe: &AtomicBool,
    observer: &dyn CaptureObserver,
    fps_tracker: &mut HostFpsTracker,
    fps_epoch: Instant,
) {
    let mut has_captured = false;
    let mut cursor_state = CursorTrackingState::initial();
    let mut keep_alive = Instant::now();
    let mut sprite_cache = CursorSpriteCache::new(64);
    let bounds = session.bounds();

    while running.load(Ordering::SeqCst) {
        let iteration = Instant::now();
        let settings = profile
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();

        let interval = frame_interval_ms(settings.target_fps);
        let timeout = acquire_timeout_ms(interval);

        let status = session.acquire_and_copy(timeout, &mut has_captured);
        if status == FrameAcquireStatus::AccessLost {
            break;
        }

        let cursor_sample = include_cursor.load(Ordering::SeqCst).then(sample_cursor);
        let cursor_moved = cursor_sample
            .as_ref()
            .is_some_and(|sample| should_redraw_cursor(sample, &bounds, &mut cursor_state));

        let force_keyframe_now = force_keyframe.load(Ordering::SeqCst);
        let keep_alive_ms = elapsed_ms(keep_alive);
        let codec_is_h264 = settings.codec.eq_ignore_ascii_case("h264");

        if should_dispatch_frame(
            status,
            &FrameSignals {
                has_captured_at_least_one_frame: has_captured,
                cursor_moved,
                force_keyframe: force_keyframe_now,
                codec_is_h264,
                keep_alive_elapsed_ms: keep_alive_ms,
            },
        ) {
            // The reference consumes the keyframe request when it processes
            // a frame, whether or not the encode succeeds.
            force_keyframe.store(false, Ordering::SeqCst);
            keep_alive = Instant::now();

            if let Some(mut frame) = process_frame(
                session,
                &settings,
                cursor_sample.as_ref(),
                &mut sprite_cache,
            ) {
                frame.host_frame_time_ms = i32::try_from(elapsed_ms(iteration)).unwrap_or(i32::MAX);
                frame.host_fps = fps_tracker.record_frame(elapsed_ms(fps_epoch));
                observer.on_frame_captured(frame);
            }
        }

        let elapsed = elapsed_ms(iteration);
        if elapsed < interval {
            sleep_interruptible(Duration::from_millis(interval - elapsed), running);
        }
    }
}

fn process_frame(
    session: &DxgiSession,
    profile: &CaptureProfile,
    cursor_sample: Option<&CursorSample>,
    sprite_cache: &mut CursorSpriteCache,
) -> Option<CapturedFrame> {
    let packed = session.read_staging_bgra()?;
    let bounds = session.bounds();
    let source_width = usize::try_from(bounds.width).ok()?;
    let source_height = usize::try_from(bounds.height).ok()?;

    let scale = normalize_resolution_scale(profile.resolution_scale);
    let (target_width, target_height) = scale_dimensions(
        bounds.width,
        bounds.height,
        scale,
        profile.target_width,
        profile.target_height,
    );

    let (mut data, final_width, final_height) =
        if target_width == bounds.width && target_height == bounds.height {
            (packed, bounds.width, bounds.height)
        } else {
            (
                scale_bgra_bilinear(
                    &packed,
                    (source_width, source_height),
                    (
                        usize::try_from(target_width).ok()?,
                        usize::try_from(target_height).ok()?,
                    ),
                ),
                target_width,
                target_height,
            )
        };

    if let Some(sample) = cursor_sample.filter(|sample| sample.is_visible) {
        if let Some(sprite) = sprite_cache.get(sample.handle) {
            let render_target = CursorRenderTarget {
                screen_left: bounds.left,
                screen_top: bounds.top,
                source_width: bounds.width,
                source_height: bounds.height,
                target_width: final_width,
                target_height: final_height,
            };
            if let Some(destination) = cursor_destination(sample, sprite, &render_target) {
                blit_cursor(
                    &mut data,
                    (
                        usize::try_from(final_width).ok()?,
                        usize::try_from(final_height).ok()?,
                    ),
                    sprite,
                    destination,
                );
            }
        }
    }

    Some(CapturedFrame {
        data,
        width: final_width,
        height: final_height,
        timestamp: SystemClock.now_ms(),
        format: "bgra".to_owned(),
        host_fps: 0,
        host_frame_time_ms: 0,
    })
}

/// Enumerates every DXGI adapter output as a descriptor.
///
/// # Errors
///
/// Returns [`MediaServiceError`] when the DXGI factory cannot be created.
pub fn dxgi_outputs() -> Result<Vec<DxgiOutputDescriptor>, MediaServiceError> {
    let _com = ComGuard::new();
    #[allow(unsafe_code)] // Win32 FFI
    let factory = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }
        .map_err(|error| MediaServiceError::new(format!("cannot create DXGI factory: {error}")))?;

    let mut descriptors = Vec::new();
    let mut adapter_index = 0_u32;
    loop {
        #[allow(unsafe_code)] // Win32 FFI
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(adapter_index) }) else {
            break;
        };
        let mut output_index = 0_u32;
        loop {
            #[allow(unsafe_code)] // Win32 FFI
            let Ok(output) = (unsafe { adapter.EnumOutputs(output_index) }) else {
                break;
            };
            #[allow(unsafe_code)] // Win32 FFI
            let Ok(description) = (unsafe { output.GetDesc() }) else {
                output_index += 1;
                continue;
            };
            let coordinates = description.DesktopCoordinates;
            descriptors.push(DxgiOutputDescriptor {
                adapter_index: i32::try_from(adapter_index).unwrap_or(i32::MAX),
                output_index: i32::try_from(output_index).unwrap_or(i32::MAX),
                device_name: output_device_name(&description.DeviceName),
                bounds: DxgiOutputRect::new(
                    coordinates.left,
                    coordinates.top,
                    coordinates.right - coordinates.left,
                    coordinates.bottom - coordinates.top,
                ),
            });
            output_index += 1;
        }
        adapter_index += 1;
    }
    Ok(descriptors)
}

/// Enumerates DXGI outputs as capture sources ready for the UI.
///
/// # Errors
///
/// Returns [`MediaServiceError`] when the DXGI factory cannot be created.
pub fn dxgi_sources() -> Result<Vec<CaptureSource>, MediaServiceError> {
    let outputs = dxgi_outputs()?;
    Ok(outputs
        .iter()
        .enumerate()
        .map(|(index, descriptor)| {
            let bounds = descriptor.bounds;
            let clean_name = descriptor
                .device_name
                .replace(r"\\.\", "")
                .trim()
                .to_owned();
            CaptureSource {
                source_type: CaptureSourceType::Screen,
                id: format!("screen:{index}"),
                name: format!("Pantalla {}", index + 1),
                subtitle: Some(format!(
                    "{} × {} · {clean_name}",
                    bounds.width, bounds.height
                )),
                handle: 0,
                monitor_index: i32::try_from(index).unwrap_or(i32::MAX),
                device_name: Some(descriptor.device_name.clone()),
                process_name: None,
                process_id: 0,
                x: bounds.left,
                y: bounds.top,
                width: bounds.width,
                height: bounds.height,
                is_primary: bounds.contains(0, 0),
            }
        })
        .collect())
}

fn store_last_error(shared: &Mutex<Option<String>>, value: Option<String>) {
    *shared.lock().unwrap_or_else(PoisonError::into_inner) = value;
}

fn elapsed_ms(instant: Instant) -> u64 {
    u64::try_from(instant.elapsed().as_millis()).unwrap_or(u64::MAX)
}
