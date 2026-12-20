//! Audio/video synchronization.
//!
//! Port of `LanScreenShare.Core.Services.AudioVideoSyncController`. It aligns
//! audio timestamps against the latest video timestamp (compensating for
//! static-screen periods where no frames are produced), drops stale audio to
//! avoid cumulative delay, and exposes a smoothed drift for telemetry.
//!
//! The reference implementation is lock-free and callable from several
//! threads. This port keeps the same algorithm but takes `&mut self`: the
//! pipeline wraps it in a mutex when it must be shared.

use shared_kernel::clock::{Clock, SystemClock};

/// What to do with an audio chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AvSyncAction {
    /// Play the chunk now.
    PlayImmediately,
    /// Drop the chunk: it is too far behind the video.
    DropStaleAudio,
    /// Play the chunk after a micro-delay.
    DelayAudio,
}

/// Decision for one audio chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioSyncDecision {
    /// Action to apply.
    pub action: AvSyncAction,
    /// Delay in milliseconds, only meaningful for [`AvSyncAction::DelayAudio`].
    pub delay_ms: i32,
}

/// Aligns audio chunks with the video timeline.
#[derive(Debug)]
pub struct AudioVideoSyncController<C: Clock = SystemClock> {
    clock: C,
    max_lag_threshold_ms: i32,
    max_lead_threshold_ms: i32,
    latest_video_timestamp: i64,
    latest_video_receive_time: i64,
    latest_audio_timestamp: i64,
    smoothed_drift_ms: i32,
}

impl AudioVideoSyncController<SystemClock> {
    /// Creates a controller using the system clock.
    #[must_use]
    pub fn new() -> Self {
        Self::with_clock(SystemClock)
    }
}

impl Default for AudioVideoSyncController<SystemClock> {
    fn default() -> Self {
        Self::new()
    }
}

impl<C: Clock> AudioVideoSyncController<C> {
    /// Creates a controller with an injected clock.
    #[must_use]
    pub fn with_clock(clock: C) -> Self {
        Self {
            clock,
            max_lag_threshold_ms: 400,
            max_lead_threshold_ms: 250,
            latest_video_timestamp: 0,
            latest_video_receive_time: 0,
            latest_audio_timestamp: 0,
            smoothed_drift_ms: 0,
        }
    }

    /// Maximum lag in ms before audio is considered stale.
    #[must_use]
    pub fn max_lag_threshold_ms(&self) -> i32 {
        self.max_lag_threshold_ms
    }

    /// Sets the stale-audio threshold.
    pub fn set_max_lag_threshold_ms(&mut self, value: i32) {
        self.max_lag_threshold_ms = value;
    }

    /// Maximum lead in ms before audio is delayed.
    #[must_use]
    pub fn max_lead_threshold_ms(&self) -> i32 {
        self.max_lead_threshold_ms
    }

    /// Sets the leading-audio threshold.
    pub fn set_max_lead_threshold_ms(&mut self, value: i32) {
        self.max_lead_threshold_ms = value;
    }

    /// Smoothed audio/video drift: positive means audio leads the video.
    #[must_use]
    pub fn current_drift_ms(&self) -> i32 {
        self.smoothed_drift_ms
    }

    /// Latest video timestamp seen.
    #[must_use]
    pub fn latest_video_timestamp(&self) -> i64 {
        self.latest_video_timestamp
    }

    /// Latest audio timestamp seen.
    #[must_use]
    pub fn latest_audio_timestamp(&self) -> i64 {
        self.latest_audio_timestamp
    }

    /// Feeds a video frame timestamp.
    pub fn on_video_frame_received(&mut self, video_timestamp: i64) {
        if video_timestamp <= 0 {
            return;
        }

        self.latest_video_timestamp = video_timestamp;
        self.latest_video_receive_time = self.clock.now_ms();

        if self.latest_audio_timestamp > 0 {
            #[allow(clippy::cast_possible_truncation)] // timestamps are epoch ms, difference fits
            let sample_drift = (self.latest_audio_timestamp - video_timestamp) as i32;
            self.update_smoothed_drift(sample_drift);
        }
    }

    /// Decides what to do with an audio chunk.
    pub fn process_audio_chunk(&mut self, audio_timestamp: i64) -> AudioSyncDecision {
        if audio_timestamp <= 0 {
            return AudioSyncDecision {
                action: AvSyncAction::PlayImmediately,
                delay_ms: 0,
            };
        }

        self.latest_audio_timestamp = audio_timestamp;

        let video_timestamp = self.latest_video_timestamp;
        if video_timestamp <= 0 {
            // No video frame yet: play normally.
            return AudioSyncDecision {
                action: AvSyncAction::PlayImmediately,
                delay_ms: 0,
            };
        }

        // Compensate for static-screen periods where DXGI emits no new
        // frames: extrapolate the video timestamp with the elapsed time.
        let now = self.clock.now_ms();
        let elapsed_since_video = if self.latest_video_receive_time > 0 {
            i64::max(0, now - self.latest_video_receive_time)
        } else {
            0
        };
        let effective_video_timestamp = video_timestamp + elapsed_since_video;

        #[allow(clippy::cast_possible_truncation)] // differences are far below i32 range
        let drift = (audio_timestamp - effective_video_timestamp) as i32;
        self.update_smoothed_drift(drift);

        if drift < -self.max_lag_threshold_ms {
            self.smoothed_drift_ms = 0;
            return AudioSyncDecision {
                action: AvSyncAction::DropStaleAudio,
                delay_ms: 0,
            };
        }

        if drift > self.max_lead_threshold_ms {
            return AudioSyncDecision {
                action: AvSyncAction::DelayAudio,
                delay_ms: i32::min(drift, 100),
            };
        }

        AudioSyncDecision {
            action: AvSyncAction::PlayImmediately,
            delay_ms: 0,
        }
    }

    /// Clears all state.
    pub fn reset(&mut self) {
        self.latest_video_timestamp = 0;
        self.latest_video_receive_time = 0;
        self.latest_audio_timestamp = 0;
        self.smoothed_drift_ms = 0;
    }

    fn update_smoothed_drift(&mut self, sample_drift: i32) {
        // Exponential moving average with 80/20 weight, like the reference.
        #[allow(clippy::cast_possible_truncation)]
        {
            self.smoothed_drift_ms = if self.smoothed_drift_ms == 0 {
                sample_drift
            } else {
                (f64::from(self.smoothed_drift_ms) * 0.8 + f64::from(sample_drift) * 0.2) as i32
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};

    use super::*;

    #[derive(Clone)]
    struct FakeClock(Arc<AtomicI64>);

    impl FakeClock {
        fn starting_at(ms: i64) -> Self {
            Self(Arc::new(AtomicI64::new(ms)))
        }

        fn advance(&self, ms: i64) {
            self.0.fetch_add(ms, Ordering::SeqCst);
        }
    }

    impl Clock for FakeClock {
        fn now_ms(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
    }

    fn controller() -> (FakeClock, AudioVideoSyncController<FakeClock>) {
        let clock = FakeClock::starting_at(1_000_000);
        let controller = AudioVideoSyncController::with_clock(clock.clone());
        (clock, controller)
    }

    #[test]
    fn initial_state_has_zero_drift_and_timestamps() {
        let (_clock, controller) = controller();
        assert_eq!(controller.current_drift_ms(), 0);
        assert_eq!(controller.latest_video_timestamp(), 0);
        assert_eq!(controller.latest_audio_timestamp(), 0);
    }

    #[test]
    fn audio_before_any_video_plays_immediately() {
        let (_clock, mut controller) = controller();
        let decision = controller.process_audio_chunk(1000);
        assert_eq!(decision.action, AvSyncAction::PlayImmediately);
        assert_eq!(decision.delay_ms, 0);
        assert_eq!(controller.latest_audio_timestamp(), 1000);
    }

    #[test]
    fn non_positive_timestamps_are_ignored() {
        let (_clock, mut controller) = controller();
        let decision = controller.process_audio_chunk(0);
        assert_eq!(decision.action, AvSyncAction::PlayImmediately);
        assert_eq!(controller.latest_audio_timestamp(), 0);
        controller.on_video_frame_received(-5);
        assert_eq!(controller.latest_video_timestamp(), 0);
    }

    #[test]
    fn when_in_sync_plays_immediately() {
        let (_clock, mut controller) = controller();
        controller.on_video_frame_received(2000);
        let decision = controller.process_audio_chunk(2015);
        assert_eq!(decision.action, AvSyncAction::PlayImmediately);
        assert_eq!(decision.delay_ms, 0);
        assert!((10..=20).contains(&controller.current_drift_ms()));
    }

    #[test]
    fn when_audio_lags_behind_video_drops_stale_audio() {
        let (_clock, mut controller) = controller();
        controller.set_max_lag_threshold_ms(80);
        controller.on_video_frame_received(5000);
        let decision = controller.process_audio_chunk(4900);
        assert_eq!(decision.action, AvSyncAction::DropStaleAudio);
        assert_eq!(decision.delay_ms, 0);
        assert_eq!(controller.current_drift_ms(), 0);
    }

    #[test]
    fn when_audio_leads_video_requests_micro_delay() {
        let (_clock, mut controller) = controller();
        controller.set_max_lead_threshold_ms(60);
        controller.on_video_frame_received(1000);
        let decision = controller.process_audio_chunk(1090);
        assert_eq!(decision.action, AvSyncAction::DelayAudio);
        assert!(decision.delay_ms > 0 && decision.delay_ms <= 100);
    }

    #[test]
    fn elapsed_since_video_frame_compensates_static_screen() {
        let (clock, mut controller) = controller();
        controller.on_video_frame_received(2000);
        clock.advance(100);
        // Audio is 50 ms behind the extrapolated video timestamp (2100).
        let decision = controller.process_audio_chunk(2050);
        assert_eq!(decision.action, AvSyncAction::PlayImmediately);
        assert_eq!(controller.current_drift_ms(), -50);
    }

    #[test]
    fn reset_clears_all_state() {
        let (_clock, mut controller) = controller();
        controller.on_video_frame_received(3000);
        controller.process_audio_chunk(3020);
        assert!(controller.latest_video_timestamp() > 0);
        assert!(controller.latest_audio_timestamp() > 0);

        controller.reset();

        assert_eq!(controller.latest_video_timestamp(), 0);
        assert_eq!(controller.latest_audio_timestamp(), 0);
        assert_eq!(controller.current_drift_ms(), 0);
    }
}
