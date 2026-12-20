//! Frame pacing, acquisition status and host FPS bookkeeping.
//!
//! Ports the timing policy embedded in `DxgiScreenCaptureService`
//! (`ShouldEncodeFrame`, `ApplyFramePacing`, `HostFpsTracker`).

/// Minimum frame interval, matching the reference `Math.Max(5, ...)`.
pub const MIN_FRAME_INTERVAL_MS: u64 = 5;

/// Keep-alive interval for H.264, matching the reference 200 ms.
pub const H264_KEEP_ALIVE_MS: u64 = 200;

/// Result of one `AcquireNextFrame` attempt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrameAcquireStatus {
    /// No new frame arrived before the timeout.
    #[default]
    NoFrame,
    /// A frame was acquired and copied into the staging texture.
    NewFrame,
    /// The desktop changed or access was lost; the session must restart.
    AccessLost,
}

/// Millisecond budget for one capture iteration.
///
/// The reference clamps FPS to `1..=120`, divides 1000 by it and never goes
/// below 5 ms.
#[must_use]
pub fn frame_interval_ms(target_fps: i32) -> u64 {
    let fps = u32::try_from(target_fps.clamp(1, 120)).unwrap_or(1);
    u64::from(1000 / fps).max(MIN_FRAME_INTERVAL_MS)
}

/// Timeout passed to `AcquireNextFrame`, between 5 and 10 ms.
#[must_use]
pub fn acquire_timeout_ms(frame_interval_ms: u64) -> u32 {
    let half = frame_interval_ms / 2;
    u32::try_from(half.clamp(5, 10)).unwrap_or(10)
}

/// Signals that decide whether an acquired frame is dispatched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // four independent signals of the reference helper
pub struct FrameSignals {
    /// Whether the session already copied at least one frame.
    pub has_captured_at_least_one_frame: bool,
    /// Whether the cursor moved or changed shape.
    pub cursor_moved: bool,
    /// Whether a keyframe was requested.
    pub force_keyframe: bool,
    /// Whether the profile codec is H.264.
    pub codec_is_h264: bool,
    /// Milliseconds since the last dispatched frame.
    pub keep_alive_elapsed_ms: u64,
}

/// Whether a captured frame should be processed and dispatched.
///
/// Port of `ShouldEncodeFrame`: a new frame always dispatches; otherwise the
/// adapter keeps the stream alive on cursor movement, an explicit keyframe
/// request, or the H.264 keep-alive interval.
#[must_use]
pub fn should_dispatch_frame(status: FrameAcquireStatus, signals: &FrameSignals) -> bool {
    if status == FrameAcquireStatus::NewFrame {
        return true;
    }
    if !signals.has_captured_at_least_one_frame {
        return false;
    }
    if signals.cursor_moved || signals.force_keyframe {
        return true;
    }
    signals.codec_is_h264 && signals.keep_alive_elapsed_ms >= H264_KEEP_ALIVE_MS
}

/// Rolling FPS counter matching `HostFpsTracker`.
#[derive(Clone, Copy, Debug, Default)]
pub struct HostFpsTracker {
    started_ms: u64,
    frame_count: u32,
    current_fps: i32,
}

impl HostFpsTracker {
    /// Starts counting at `now_ms`.
    #[must_use]
    pub const fn new(now_ms: u64) -> Self {
        Self {
            started_ms: now_ms,
            frame_count: 0,
            current_fps: 0,
        }
    }

    /// Records one frame and returns the FPS the reference would report.
    pub fn record_frame(&mut self, now_ms: u64) -> i32 {
        self.frame_count = self.frame_count.saturating_add(1);
        let elapsed = now_ms.saturating_sub(self.started_ms);
        if elapsed >= 1000 {
            let frames = f64::from(self.frame_count);
            let elapsed_f = u32::try_from(elapsed).map_or(f64::from(u32::MAX), f64::from);
            self.current_fps = f64_to_i32((frames * 1000.0 / elapsed_f).round_ties_even());
            self.frame_count = 0;
            self.started_ms = now_ms;
        }
        if self.current_fps > 0 {
            self.current_fps
        } else {
            i32::try_from(self.frame_count).unwrap_or(i32::MAX)
        }
    }
}

#[allow(clippy::cast_possible_truncation)] // bounded by pixel-rate values
fn f64_to_i32(value: f64) -> i32 {
    value.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn frame_interval_matches_integer_division_with_a_five_ms_floor() {
        assert_eq!(frame_interval_ms(60), 16);
        assert_eq!(frame_interval_ms(30), 33);
        assert_eq!(frame_interval_ms(120), 8);
        assert_eq!(frame_interval_ms(1), 1000);
        assert_eq!(frame_interval_ms(0), 1000);
        assert_eq!(frame_interval_ms(-5), 1000);
        assert_eq!(frame_interval_ms(5000), 8);
    }

    #[test]
    fn acquire_timeout_is_half_the_interval_clamped_to_five_through_ten() {
        assert_eq!(acquire_timeout_ms(16), 8);
        assert_eq!(acquire_timeout_ms(5), 5);
        assert_eq!(acquire_timeout_ms(100), 10);
        assert_eq!(acquire_timeout_ms(1000), 10);
    }

    #[test]
    fn dispatch_policy_matches_the_reference() {
        use FrameAcquireStatus::{AccessLost, NewFrame, NoFrame};

        let signals =
            |has_captured, cursor_moved, force_keyframe, codec_is_h264, keep_alive| FrameSignals {
                has_captured_at_least_one_frame: has_captured,
                cursor_moved,
                force_keyframe,
                codec_is_h264,
                keep_alive_elapsed_ms: keep_alive,
            };

        assert!(should_dispatch_frame(
            NewFrame,
            &signals(false, false, false, false, 0)
        ));
        assert!(!should_dispatch_frame(
            NoFrame,
            &signals(false, true, true, true, 500)
        ));
        assert!(should_dispatch_frame(
            NoFrame,
            &signals(true, true, false, false, 0)
        ));
        assert!(should_dispatch_frame(
            NoFrame,
            &signals(true, false, true, false, 0)
        ));
        assert!(should_dispatch_frame(
            NoFrame,
            &signals(true, false, false, true, 200)
        ));
        assert!(!should_dispatch_frame(
            NoFrame,
            &signals(true, false, false, true, 199)
        ));
        assert!(!should_dispatch_frame(
            NoFrame,
            &signals(true, false, false, false, 1000)
        ));
        // `ShouldEncodeFrame` treats every non-new status alike; the capture
        // loop breaks on access loss before consulting it.
        assert!(should_dispatch_frame(
            AccessLost,
            &signals(true, true, true, true, 1000)
        ));
    }

    #[test]
    fn fps_tracker_reports_counts_before_the_first_window_and_rounded_fps_after() {
        let mut tracker = HostFpsTracker::new(0);

        assert_eq!(tracker.record_frame(0), 1);
        assert_eq!(tracker.record_frame(500), 2);
        assert_eq!(tracker.record_frame(1000), 3);

        assert_eq!(tracker.record_frame(1100), 3);
        assert_eq!(tracker.record_frame(2000), 2);
    }

    #[test]
    fn fps_tracker_uses_bankers_rounding_like_dotnet() {
        // 5 frames in 2000 ms is 2.5 FPS and rounds to 2 (even).
        let mut two_and_a_half = HostFpsTracker::new(0);
        for now in [0, 100, 200, 300] {
            let _ = two_and_a_half.record_frame(now);
        }
        assert_eq!(two_and_a_half.record_frame(2000), 2);

        // 7 frames in 2000 ms is 3.5 FPS and rounds to 4 (even).
        let mut three_and_a_half = HostFpsTracker::new(0);
        for now in [0, 100, 200, 300, 400, 500] {
            let _ = three_and_a_half.record_frame(now);
        }
        assert_eq!(three_and_a_half.record_frame(2000), 4);
    }
}
