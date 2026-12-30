//! Port of `WindowCaptureService` (HWND) and `WindowsScreenCaptureService` (GDI fallback).
//!
//! Both services implement [`ScreenCaptureService`] and connect directly to any
//! [`VideoEncoderService`] (`MediaFoundationH264Encoder` or `JpegVideoEncoder`)
//! and [`CaptureObserver`].

use std::sync::Arc;

use screen_sharing_app::ports::{
    CaptureObserver, EncodeFrameRequest, MediaServiceError, ScreenCaptureService,
    VideoEncoderService,
};
use screen_sharing_domain::capture::{
    CaptureProfile, CaptureSource, CaptureSourceType, CapturedFrame,
};
use shared_kernel::clock::{Clock, SystemClock};

/// Raw BGRA pixel buffer returned by a platform grabber (`PrintWindow` / GDI `BitBlt`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawBgraFrame {
    /// Tightly packed BGRA pixels (`width * height * 4` bytes).
    pub bgra: Vec<u8>,
    /// Frame width in pixels.
    pub width: i32,
    /// Frame height in pixels.
    pub height: i32,
}

/// Platform frame acquisition strategy for HWND or GDI screen capture.
pub trait FrameGrabber: Send + Sync {
    /// Grabs one BGRA frame for `source`.
    ///
    /// # Errors
    ///
    /// Returns [`MediaServiceError`] when the target window or DC is unavailable.
    fn grab_bgra(&mut self, source: &CaptureSource) -> Result<RawBgraFrame, MediaServiceError>;
}

/// Captures a single Windows `HWND` window (port of `WindowCaptureService.cs`).
pub struct WindowCaptureService<G: FrameGrabber, E: VideoEncoderService, C: Clock = SystemClock> {
    inner: WindowsCapturePipeline<G, E, C>,
}

impl<G: FrameGrabber, E: VideoEncoderService> WindowCaptureService<G, E, SystemClock> {
    /// Creates a window capture service bound to a [`CaptureSourceType::Window`] source.
    ///
    /// # Errors
    ///
    /// Returns [`MediaServiceError`] when `source` is not a valid window handle.
    pub fn new(source: CaptureSource, grabber: G, encoder: E) -> Result<Self, MediaServiceError> {
        Self::with_clock(source, grabber, encoder, SystemClock)
    }
}

impl<G: FrameGrabber, E: VideoEncoderService, C: Clock> WindowCaptureService<G, E, C> {
    /// Creates a window capture service with an explicit [`Clock`].
    ///
    /// # Errors
    ///
    /// Returns [`MediaServiceError`] when `source` is not a valid window handle.
    pub fn with_clock(
        source: CaptureSource,
        grabber: G,
        encoder: E,
        clock: C,
    ) -> Result<Self, MediaServiceError> {
        if source.source_type != CaptureSourceType::Window || source.handle == 0 {
            return Err(MediaServiceError::new(
                "WindowCaptureService requires a Window source with a non-zero HWND",
            ));
        }
        Ok(Self {
            inner: WindowsCapturePipeline::new(source, grabber, encoder, clock),
        })
    }

    /// Captures, encodes, and dispatches one frame to the active observer.
    ///
    /// # Errors
    ///
    /// Returns [`MediaServiceError`] if capture is not started or grabbing/encoding fails.
    pub fn capture_single_frame(&mut self) -> Result<CapturedFrame, MediaServiceError> {
        self.inner.capture_single_frame()
    }

    /// Returns the target `HWND`.
    #[must_use]
    pub fn target_hwnd(&self) -> usize {
        self.inner.source.handle
    }
}

impl<G: FrameGrabber, E: VideoEncoderService, C: Clock> ScreenCaptureService
    for WindowCaptureService<G, E, C>
{
    fn is_capturing(&self) -> bool {
        self.inner.is_capturing()
    }

    fn start_capture(
        &mut self,
        profile: &CaptureProfile,
        observer: Arc<dyn CaptureObserver>,
    ) -> Result<(), MediaServiceError> {
        self.inner.start_capture(profile, observer)
    }

    fn update_settings(&mut self, profile: &CaptureProfile) {
        self.inner.update_settings(profile);
    }

    fn stop_capture(&mut self) {
        self.inner.stop_capture();
    }

    fn request_keyframe(&mut self) {
        self.inner.request_keyframe();
    }

    fn active_encoder_description(&self) -> Option<String> {
        Some(self.inner.active_encoder_description())
    }

    fn is_hardware_accelerated(&self) -> bool {
        self.inner.is_hardware_accelerated()
    }
}

/// GDI screen capture fallback when DXGI Desktop Duplication is unavailable
/// (port of `WindowsScreenCaptureService.cs`).
pub struct WindowsGdiScreenCaptureService<
    G: FrameGrabber,
    E: VideoEncoderService,
    C: Clock = SystemClock,
> {
    inner: WindowsCapturePipeline<G, E, C>,
}

impl<G: FrameGrabber, E: VideoEncoderService> WindowsGdiScreenCaptureService<G, E, SystemClock> {
    /// Creates a GDI screen capture service for a monitor or virtual desktop source.
    ///
    /// # Errors
    ///
    /// Returns [`MediaServiceError`] if `source` is a [`CaptureSourceType::Window`].
    pub fn new(source: CaptureSource, grabber: G, encoder: E) -> Result<Self, MediaServiceError> {
        Self::with_clock(source, grabber, encoder, SystemClock)
    }
}

impl<G: FrameGrabber, E: VideoEncoderService, C: Clock> WindowsGdiScreenCaptureService<G, E, C> {
    /// Creates a GDI screen capture service with an explicit [`Clock`].
    ///
    /// # Errors
    ///
    /// Returns [`MediaServiceError`] if `source` is a [`CaptureSourceType::Window`].
    pub fn with_clock(
        source: CaptureSource,
        grabber: G,
        encoder: E,
        clock: C,
    ) -> Result<Self, MediaServiceError> {
        if source.source_type == CaptureSourceType::Window {
            return Err(MediaServiceError::new(
                "WindowsGdiScreenCaptureService requires a Screen or AllScreens source",
            ));
        }
        Ok(Self {
            inner: WindowsCapturePipeline::new(source, grabber, encoder, clock),
        })
    }

    /// Captures, encodes, and dispatches one desktop frame via GDI fallback.
    ///
    /// # Errors
    ///
    /// Returns [`MediaServiceError`] if capture is not started or grabbing/encoding fails.
    pub fn capture_single_frame(&mut self) -> Result<CapturedFrame, MediaServiceError> {
        self.inner.capture_single_frame()
    }
}

impl<G: FrameGrabber, E: VideoEncoderService, C: Clock> ScreenCaptureService
    for WindowsGdiScreenCaptureService<G, E, C>
{
    fn is_capturing(&self) -> bool {
        self.inner.is_capturing()
    }

    fn start_capture(
        &mut self,
        profile: &CaptureProfile,
        observer: Arc<dyn CaptureObserver>,
    ) -> Result<(), MediaServiceError> {
        self.inner.start_capture(profile, observer)
    }

    fn update_settings(&mut self, profile: &CaptureProfile) {
        self.inner.update_settings(profile);
    }

    fn stop_capture(&mut self) {
        self.inner.stop_capture();
    }

    fn request_keyframe(&mut self) {
        self.inner.request_keyframe();
    }

    fn active_encoder_description(&self) -> Option<String> {
        Some(self.inner.active_encoder_description())
    }

    fn is_hardware_accelerated(&self) -> bool {
        self.inner.is_hardware_accelerated()
    }
}

struct WindowsCapturePipeline<G: FrameGrabber, E: VideoEncoderService, C: Clock> {
    source: CaptureSource,
    grabber: G,
    encoder: E,
    clock: C,
    profile: CaptureProfile,
    observer: Option<Arc<dyn CaptureObserver>>,
    capturing: bool,
    force_keyframe_next: bool,
}

impl<G: FrameGrabber, E: VideoEncoderService, C: Clock> WindowsCapturePipeline<G, E, C> {
    fn new(source: CaptureSource, grabber: G, encoder: E, clock: C) -> Self {
        Self {
            source,
            grabber,
            encoder,
            clock,
            profile: CaptureProfile::default(),
            observer: None,
            capturing: false,
            force_keyframe_next: true,
        }
    }

    fn is_capturing(&self) -> bool {
        self.capturing
    }

    fn start_capture(
        &mut self,
        profile: &CaptureProfile,
        observer: Arc<dyn CaptureObserver>,
    ) -> Result<(), MediaServiceError> {
        if profile.target_fps <= 0 {
            return Err(MediaServiceError::new("target_fps must be positive"));
        }
        self.profile = profile.clone();
        self.observer = Some(observer);
        self.capturing = true;
        self.force_keyframe_next = true;
        Ok(())
    }

    fn update_settings(&mut self, profile: &CaptureProfile) {
        self.profile = profile.clone();
    }

    fn stop_capture(&mut self) {
        self.capturing = false;
        self.observer = None;
    }

    fn request_keyframe(&mut self) {
        self.force_keyframe_next = true;
    }

    fn active_encoder_description(&self) -> String {
        self.encoder.encoder_description()
    }

    fn is_hardware_accelerated(&self) -> bool {
        self.encoder.is_hardware_accelerated()
    }

    fn capture_single_frame(&mut self) -> Result<CapturedFrame, MediaServiceError> {
        if !self.capturing {
            return Err(MediaServiceError::new("capture service is not running"));
        }
        let started_ms = self.clock.now_ms();
        let raw = self.grabber.grab_bgra(&self.source)?;
        let encoded = self.encoder.encode_frame(EncodeFrameRequest {
            bgra_data: &raw.bgra,
            width: raw.width,
            height: raw.height,
            force_keyframe: self.force_keyframe_next,
        })?;
        self.force_keyframe_next = false;

        let finished_ms = self.clock.now_ms();
        let frame_time = i32::try_from((finished_ms - started_ms).max(0)).unwrap_or(i32::MAX);
        let frame = CapturedFrame {
            data: encoded,
            width: raw.width,
            height: raw.height,
            timestamp: finished_ms,
            format: self.encoder.codec_name().to_owned(),
            host_fps: self.profile.target_fps,
            host_frame_time_ms: frame_time,
        };
        if let Some(observer) = &self.observer {
            observer.on_frame_captured(frame.clone());
        }
        Ok(frame)
    }
}
