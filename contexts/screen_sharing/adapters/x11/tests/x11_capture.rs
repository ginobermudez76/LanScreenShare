//! Integration tests against a disposable X server.
//!
//! They only run when `LSS_X11_TEST_DISPLAY` is set (e.g. an Xvfb container),
//! so they never touch the developer's real desktop:
//!
//! ```text
//! LSS_X11_TEST_DISPLAY=127.0.0.1:99 cargo test -p screen_sharing_x11
//! ```

#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use screen_sharing_app::ports::{CaptureObserver, ScreenCaptureService};
use screen_sharing_domain::capture::{CaptureProfile, CapturedFrame};
use screen_sharing_x11::X11ScreenCapture;

struct RecordingObserver {
    frames: Mutex<Vec<CapturedFrame>>,
}

impl CaptureObserver for RecordingObserver {
    fn on_frame_captured(&self, frame: CapturedFrame) {
        self.frames.lock().unwrap().push(frame);
    }

    fn on_secure_desktop_changed(&self, _active: bool) {}
}

fn test_display() -> Option<String> {
    std::env::var("LSS_X11_TEST_DISPLAY").ok()
}

#[test]
fn enumerates_monitors_and_captures_the_root_window() {
    let Some(display) = test_display() else {
        return;
    };
    let capture = X11ScreenCapture::connect(Some(&display)).unwrap();

    let sources = capture.enumerate_sources().unwrap();
    assert!(!sources.is_empty(), "Xvfb exposes at least one monitor");
    assert!(sources[0].width > 0 && sources[0].height > 0);

    let frame = capture.capture_once().unwrap();
    assert_eq!(frame.format, "bgra");
    assert!(frame.width > 0 && frame.height > 0);
    assert_eq!(
        frame.data.len(),
        usize::try_from(frame.width * frame.height * 4).unwrap()
    );
    assert!(
        frame.data.chunks_exact(4).all(|pixel| pixel[3] == 0xFF),
        "alpha is forced opaque"
    );
}

#[test]
fn capture_loop_delivers_frames_until_stopped() {
    let Some(display) = test_display() else {
        return;
    };
    let mut capture = X11ScreenCapture::connect(Some(&display)).unwrap();
    let observer = Arc::new(RecordingObserver {
        frames: Mutex::new(Vec::new()),
    });

    capture
        .start_capture(&CaptureProfile::default(), observer.clone())
        .unwrap();
    assert!(capture.is_capturing());
    std::thread::sleep(Duration::from_millis(300));
    capture.stop_capture();
    assert!(!capture.is_capturing());

    let frames = observer.frames.lock().unwrap();
    assert!(!frames.is_empty(), "the capture loop produced frames");
    assert!(frames.iter().all(|frame| frame.format == "bgra"));
}
