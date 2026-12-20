//! Linux X11 screen capture adapter.
//!
//! Implements [`ScreenCaptureService`] on top of `x11rb` (pure Rust X11
//! protocol, no system C libraries). Source enumeration uses `RandR` monitors
//! and frame capture uses `GetImage` on the root window, returning BGRA.
//!
//! The adapter connects to an explicit display (`None` uses `$DISPLAY`), so
//! tests can point it to a disposable Xvfb server instead of the real desktop.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use screen_sharing_app::ports::{CaptureObserver, MediaServiceError, ScreenCaptureService};
use screen_sharing_domain::capture::{
    CaptureProfile, CaptureSource, CaptureSourceType, CapturedFrame,
};
use shared_kernel::clock::{Clock, SystemClock};
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat};
use x11rb::rust_connection::RustConnection;

/// Captures the X11 root window.
pub struct X11ScreenCapture {
    connection: Mutex<RustConnection>,
    screen_num: usize,
    display: Option<String>,
    running: Arc<AtomicBool>,
    profile: Arc<Mutex<CaptureProfile>>,
    capture_thread: Option<JoinHandle<()>>,
}

impl X11ScreenCapture {
    /// Connects to `display` (`None` = `$DISPLAY`).
    ///
    /// # Errors
    ///
    /// Returns [`MediaServiceError`] when the display cannot be reached.
    pub fn connect(display: Option<&str>) -> Result<Self, MediaServiceError> {
        let (connection, screen_num) = x11rb::connect(display)
            .map_err(|error| MediaServiceError::new(format!("cannot connect to X11: {error}")))?;
        Ok(Self {
            connection: Mutex::new(connection),
            screen_num,
            display: display.map(str::to_owned),
            running: Arc::new(AtomicBool::new(false)),
            profile: Arc::new(Mutex::new(CaptureProfile::default())),
            capture_thread: None,
        })
    }

    /// Enumerates the `RandR` monitors as capture sources.
    ///
    /// # Errors
    ///
    /// Returns [`MediaServiceError`] when the X server rejects the query.
    pub fn enumerate_sources(&self) -> Result<Vec<CaptureSource>, MediaServiceError> {
        let connection = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let root = connection.setup().roots[self.screen_num].root;

        let monitors = connection
            .randr_get_monitors(root, true)
            .map_err(|error| MediaServiceError::new(format!("RandR query failed: {error}")))?
            .reply()
            .map_err(|error| MediaServiceError::new(format!("RandR query failed: {error}")))?
            .monitors;

        let mut sources = Vec::with_capacity(monitors.len());
        for (index, monitor) in monitors.iter().enumerate() {
            let name = connection
                .get_atom_name(monitor.name)
                .ok()
                .and_then(|cookie| cookie.reply().ok())
                .map_or_else(
                    || format!("Monitor {index}"),
                    |reply| String::from_utf8_lossy(&reply.name).into_owned(),
                );
            sources.push(CaptureSource {
                source_type: CaptureSourceType::Screen,
                id: format!("screen:{index}"),
                name,
                monitor_index: i32::try_from(index).unwrap_or(0),
                x: i32::from(monitor.x),
                y: i32::from(monitor.y),
                width: i32::from(monitor.width),
                height: i32::from(monitor.height),
                is_primary: monitor.primary,
                ..CaptureSource::default()
            });
        }
        Ok(sources)
    }

    /// Captures one frame of the whole root window as BGRA.
    ///
    /// # Errors
    ///
    /// Returns [`MediaServiceError`] when the X server rejects the request.
    pub fn capture_once(&self) -> Result<CapturedFrame, MediaServiceError> {
        let connection = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let screen = &connection.setup().roots[self.screen_num];
        let (width, height) = (screen.width_in_pixels, screen.height_in_pixels);

        let reply = connection
            .get_image(ImageFormat::Z_PIXMAP, screen.root, 0, 0, width, height, !0)
            .map_err(|error| MediaServiceError::new(format!("GetImage failed: {error}")))?
            .reply()
            .map_err(|error| MediaServiceError::new(format!("GetImage failed: {error}")))?;

        Ok(CapturedFrame {
            data: bgrx_to_bgra(&reply.data),
            width: i32::from(width),
            height: i32::from(height),
            timestamp: SystemClock.now_ms(),
            format: "bgra".to_owned(),
            host_fps: 0,
            host_frame_time_ms: 0,
        })
    }
}

/// Converts 32-bit BGRX pixels (X11 depth 24) to BGRA with opaque alpha.
fn bgrx_to_bgra(data: &[u8]) -> Vec<u8> {
    let mut converted = data.to_vec();
    for pixel in converted.chunks_exact_mut(4) {
        pixel[3] = 0xFF;
    }
    converted
}

impl ScreenCaptureService for X11ScreenCapture {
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

        let running = self.running.clone();
        let profile = self.profile.clone();
        // Reuse the same display as the adapter: never fall back to $DISPLAY
        // in the background thread (it could be the user's real desktop).
        let display = self.display.clone();

        let handle = std::thread::Builder::new()
            .name("x11-capture".to_owned())
            .spawn(move || {
                let Ok((connection, screen_num)) = x11rb::connect(display.as_deref()) else {
                    running.store(false, Ordering::SeqCst);
                    return;
                };
                let screen = &connection.setup().roots[screen_num];
                let (width, height) = (screen.width_in_pixels, screen.height_in_pixels);

                while running.load(Ordering::SeqCst) {
                    let frame = match connection
                        .get_image(ImageFormat::Z_PIXMAP, screen.root, 0, 0, width, height, !0)
                        .ok()
                        .and_then(|cookie| cookie.reply().ok())
                    {
                        Some(reply) => CapturedFrame {
                            data: bgrx_to_bgra(&reply.data),
                            width: i32::from(width),
                            height: i32::from(height),
                            timestamp: SystemClock.now_ms(),
                            format: "bgra".to_owned(),
                            host_fps: 0,
                            host_frame_time_ms: 0,
                        },
                        None => break,
                    };
                    observer.on_frame_captured(frame);

                    let fps = profile
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .target_fps
                        .max(1);
                    std::thread::sleep(Duration::from_millis(
                        u64::try_from(1_000 / fps).unwrap_or(33),
                    ));
                }
            })
            .map_err(|error| {
                MediaServiceError::new(format!("cannot spawn capture thread: {error}"))
            })?;

        self.capture_thread = Some(handle);
        Ok(())
    }

    fn update_settings(&mut self, profile: &CaptureProfile) {
        *self.profile.lock().unwrap_or_else(PoisonError::into_inner) = profile.clone();
    }

    fn stop_capture(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if let Some(handle) = self.capture_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for X11ScreenCapture {
    fn drop(&mut self) {
        self.stop_capture();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgrx_is_converted_to_opaque_bgra() {
        let converted = bgrx_to_bgra(&[1, 2, 3, 0, 4, 5, 6, 7]);
        assert_eq!(converted, [1, 2, 3, 0xFF, 4, 5, 6, 0xFF]);
    }
}
