//! Adaptive bitrate controller (ABR).
//!
//! Port of `LanScreenShare.Core.Services.AdaptiveBitrateController`. It
//! monitors RTT, latency spikes, dropped frames (host and viewer) and FPS to
//! scale the H.264 encoder bitrate and refresh rate in real time.
//!
//! The reference implementation exposes .NET events. This port returns
//! [`AbrEvent`] values instead, so the domain stays free of callbacks,
//! locks and UI dependencies; the adapter layer decides how to dispatch them.

use shared_kernel::clock::{Clock, SystemClock};

use crate::telemetry::StreamTelemetry;

/// Coarse network state as seen by the ABR.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AbrNetworkState {
    /// RTT is low and no drops were reported.
    #[default]
    Optimal,
    /// Slightly degraded, kept for parity with the reference enum.
    Moderate,
    /// Congestion detected, decrease applied.
    Congested,
    /// Severe congestion, aggressive decrease applied.
    SevereCongestion,
}

/// Bitrate operating range in Mbps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BitrateLimits {
    /// Minimum bitrate.
    pub min_mbps: i32,
    /// Maximum bitrate.
    pub max_mbps: i32,
}

impl Default for BitrateLimits {
    fn default() -> Self {
        Self {
            min_mbps: 2,
            max_mbps: 25,
        }
    }
}

/// FPS operating range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FpsLimits {
    /// Minimum FPS.
    pub min_fps: i32,
    /// FPS requested by the user.
    pub base_fps: i32,
}

impl Default for FpsLimits {
    fn default() -> Self {
        Self {
            min_fps: 30,
            base_fps: 60,
        }
    }
}

/// RTT thresholds in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbrThresholds {
    /// Below this RTT the network counts as optimal.
    pub optimal_ms: i32,
    /// Above this RTT the network counts as congested.
    pub congestion_ms: i32,
    /// Above this RTT congestion is severe.
    pub severe_ms: i32,
}

impl Default for AbrThresholds {
    fn default() -> Self {
        Self {
            optimal_ms: 25,
            congestion_ms: 50,
            severe_ms: 90,
        }
    }
}

/// Cooldowns between adjustments in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbrCooldowns {
    /// Minimum time between bitrate increases.
    pub increase_ms: i64,
    /// Minimum time between bitrate decreases.
    pub decrease_ms: i64,
}

impl Default for AbrCooldowns {
    fn default() -> Self {
        Self {
            increase_ms: 2_000,
            decrease_ms: 700,
        }
    }
}

/// Something the ABR decided and the adapter should apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AbrEvent {
    /// New bitrate, with the reason.
    BitrateChanged {
        /// New bitrate in Mbps.
        mbps: i32,
        /// Why it changed.
        reason: String,
    },
    /// New target FPS, with the reason.
    FpsChanged {
        /// New target FPS.
        fps: i32,
        /// Why it changed.
        reason: String,
    },
    /// The encoder should emit an IDR frame to clean decoder artifacts.
    KeyframeRequested,
    /// The network state classification changed.
    StateChanged {
        /// New state.
        state: AbrNetworkState,
        /// Reason at the moment of the change.
        reason: String,
    },
}

/// Adaptive bitrate controller.
///
/// Generic over [`Clock`] so tests can drive time deterministically. All
/// mutating operations return the events they produced.
pub struct AdaptiveBitrateController<C: Clock = SystemClock> {
    clock: C,
    current_bitrate_mbps: i32,
    limits: BitrateLimits,
    target_fps: i32,
    fps_limits: FpsLimits,
    current_state: AbrNetworkState,
    last_adjustment_time_ms: i64,
    last_drop_time_ms: i64,
    last_observed_dropped_frames: i64,
    baseline_rtt_ms: i32,
    last_adjustment_reason: String,
    thresholds: AbrThresholds,
    cooldowns: AbrCooldowns,
    is_enabled: bool,
}

impl AdaptiveBitrateController<SystemClock> {
    /// Creates a controller using the system clock.
    #[must_use]
    pub fn new(initial_bitrate_mbps: i32, base_fps: i32) -> Self {
        Self::with_clock(initial_bitrate_mbps, base_fps, SystemClock)
    }
}

impl<C: Clock> AdaptiveBitrateController<C> {
    /// Creates a controller with an injected clock.
    #[must_use]
    pub fn with_clock(initial_bitrate_mbps: i32, base_fps: i32, clock: C) -> Self {
        let now = clock.now_ms();
        Self {
            clock,
            current_bitrate_mbps: initial_bitrate_mbps,
            limits: BitrateLimits::default(),
            target_fps: base_fps,
            fps_limits: FpsLimits {
                min_fps: FpsLimits::default().min_fps,
                base_fps,
            },
            current_state: AbrNetworkState::Optimal,
            last_adjustment_time_ms: now,
            last_drop_time_ms: 0,
            last_observed_dropped_frames: 0,
            baseline_rtt_ms: 15,
            last_adjustment_reason: "Inicial".to_owned(),
            thresholds: AbrThresholds::default(),
            cooldowns: AbrCooldowns::default(),
            is_enabled: true,
        }
    }

    /// Current bitrate in Mbps.
    #[must_use]
    pub fn current_bitrate_mbps(&self) -> i32 {
        self.current_bitrate_mbps
    }

    /// Current target FPS.
    #[must_use]
    pub fn target_fps(&self) -> i32 {
        self.target_fps
    }

    /// User-requested FPS.
    #[must_use]
    pub fn base_fps(&self) -> i32 {
        self.fps_limits.base_fps
    }

    /// Minimum FPS.
    #[must_use]
    pub fn min_fps(&self) -> i32 {
        self.fps_limits.min_fps
    }

    /// Minimum bitrate in Mbps.
    #[must_use]
    pub fn min_bitrate_mbps(&self) -> i32 {
        self.limits.min_mbps
    }

    /// Maximum bitrate in Mbps.
    #[must_use]
    pub fn max_bitrate_mbps(&self) -> i32 {
        self.limits.max_mbps
    }

    /// Current network state.
    #[must_use]
    pub fn current_state(&self) -> AbrNetworkState {
        self.current_state
    }

    /// Reason for the last adjustment.
    #[must_use]
    pub fn last_adjustment_reason(&self) -> &str {
        &self.last_adjustment_reason
    }

    /// Whether the controller reacts to inputs.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.is_enabled
    }

    /// Enables or disables the controller.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.is_enabled = enabled;
    }

    /// RTT thresholds.
    #[must_use]
    pub fn thresholds(&self) -> AbrThresholds {
        self.thresholds
    }

    /// Replaces the RTT thresholds.
    pub fn set_thresholds(&mut self, thresholds: AbrThresholds) {
        self.thresholds = thresholds;
    }

    /// Adjustment cooldowns.
    #[must_use]
    pub fn cooldowns(&self) -> AbrCooldowns {
        self.cooldowns
    }

    /// Replaces the cooldowns.
    pub fn set_cooldowns(&mut self, cooldowns: AbrCooldowns) {
        self.cooldowns = cooldowns;
    }

    /// Manual bitrate override, clamped to the operating range.
    pub fn set_current_bitrate_mbps(&mut self, mbps: i32) -> Vec<AbrEvent> {
        let clamped = mbps.clamp(self.limits.min_mbps, self.limits.max_mbps);
        if self.current_bitrate_mbps == clamped {
            return Vec::new();
        }
        self.current_bitrate_mbps = clamped;
        vec![AbrEvent::BitrateChanged {
            mbps: clamped,
            reason: "Manual".to_owned(),
        }]
    }

    /// Sets the lower bitrate bound, raising the upper bound if needed.
    pub fn set_min_bitrate_mbps(&mut self, mbps: i32) -> Vec<AbrEvent> {
        self.limits.min_mbps = mbps.max(1);
        if self.limits.max_mbps < self.limits.min_mbps {
            self.limits.max_mbps = self.limits.min_mbps;
        }
        if self.current_bitrate_mbps < self.limits.min_mbps {
            let floor = self.limits.min_mbps;
            return self.apply_bitrate(BitrateUpdate {
                target_mbps: floor,
                reason: "Ajuste de límite inferior",
            });
        }
        Vec::new()
    }

    /// Sets the upper bitrate bound, never below the lower bound.
    pub fn set_max_bitrate_mbps(&mut self, mbps: i32) -> Vec<AbrEvent> {
        self.limits.max_mbps = mbps.max(self.limits.min_mbps);
        if self.current_bitrate_mbps > self.limits.max_mbps {
            let ceiling = self.limits.max_mbps;
            return self.apply_bitrate(BitrateUpdate {
                target_mbps: ceiling,
                reason: "Ajuste de límite superior",
            });
        }
        Vec::new()
    }

    /// Sets the user-requested FPS.
    pub fn set_base_fps(&mut self, fps: i32) -> Vec<AbrEvent> {
        self.fps_limits.base_fps = fps.max(self.fps_limits.min_fps);
        if self.target_fps > self.fps_limits.base_fps {
            let base = self.fps_limits.base_fps;
            return self.set_target_fps(TargetFps(base));
        }
        Vec::new()
    }

    /// Sets the minimum FPS, clamped to `15..=base_fps`.
    pub fn set_min_fps(&mut self, fps: i32) {
        self.fps_limits.min_fps = fps.clamp(15, self.fps_limits.base_fps);
    }

    /// Resets the controller to its initial state without emitting events.
    pub fn reset(&mut self, initial_bitrate_mbps: i32, base_fps: i32) {
        self.fps_limits.base_fps = base_fps.max(15);
        self.target_fps = self.fps_limits.base_fps;
        self.current_bitrate_mbps =
            initial_bitrate_mbps.clamp(self.limits.min_mbps, self.limits.max_mbps);
        self.current_state = AbrNetworkState::Optimal;
        self.last_adjustment_time_ms = self.clock.now_ms();
        self.last_drop_time_ms = 0;
        self.last_observed_dropped_frames = 0;
        self.baseline_rtt_ms = 15;
        self.last_adjustment_reason = String::from("Reinicio");
    }

    /// Registers an immediate drop in the host's outgoing queue.
    pub fn register_host_drop(&mut self) -> Vec<AbrEvent> {
        if !self.is_enabled {
            return Vec::new();
        }
        let now = TimestampMs(self.clock.now_ms());
        self.last_drop_time_ms = now.0;
        self.handle_severe_congestion(AdjustmentNotice {
            reason: "Descarte inmediato en cola del emisor",
            at: now,
        })
    }

    /// Analyzes one telemetry sample from the viewer.
    pub fn register_telemetry(&mut self, telemetry: &StreamTelemetry) -> Vec<AbrEvent> {
        if !self.is_enabled {
            return Vec::new();
        }

        let now = TimestampMs(self.clock.now_ms());
        let drops_delta = (telemetry.dropped_frames - self.last_observed_dropped_frames).max(0);
        self.last_observed_dropped_frames = telemetry.dropped_frames;

        if drops_delta > 0 {
            self.last_drop_time_ms = now.0;
            let reason = format!("Receptor reportó {drops_delta} fotograma(s) descartado(s)");
            return self.handle_severe_congestion(AdjustmentNotice {
                reason: &reason,
                at: now,
            });
        }

        if now.0 - self.last_drop_time_ms < self.cooldowns.decrease_ms {
            return Vec::new();
        }

        if telemetry.rtt_ms > 0 && telemetry.rtt_ms < self.baseline_rtt_ms {
            self.baseline_rtt_ms = telemetry.rtt_ms;
        }

        let sample = RttSample {
            rtt_ms: telemetry.rtt_ms,
            at: now,
        };
        if let Some(events) = self.check_and_handle_rtt_congestion(sample) {
            return events;
        }

        self.check_and_handle_optimal_network(sample)
    }

    fn check_and_handle_rtt_congestion(&mut self, sample: RttSample) -> Option<Vec<AbrEvent>> {
        if sample.rtt_ms >= self.thresholds.severe_ms {
            let reason = format!(
                "RTT crítico ({} ms >= {} ms)",
                sample.rtt_ms, self.thresholds.severe_ms
            );
            return Some(self.handle_severe_congestion(AdjustmentNotice {
                reason: &reason,
                at: sample.at,
            }));
        }
        if self.is_moderate_congestion(sample) {
            let reason = format!("RTT elevado ({} ms)", sample.rtt_ms);
            return Some(self.handle_moderate_congestion(AdjustmentNotice {
                reason: &reason,
                at: sample.at,
            }));
        }
        None
    }

    fn is_moderate_congestion(&self, sample: RttSample) -> bool {
        if sample.rtt_ms >= self.thresholds.congestion_ms {
            return true;
        }
        sample.rtt_ms > 30 && sample.rtt_ms > self.baseline_rtt_ms + 20
    }

    fn check_and_handle_optimal_network(&mut self, sample: RttSample) -> Vec<AbrEvent> {
        if sample.rtt_ms < self.thresholds.optimal_ms
            && sample.at.0 - self.last_adjustment_time_ms >= self.cooldowns.increase_ms
        {
            return self.handle_optimal_network(sample);
        }
        Vec::new()
    }

    fn handle_severe_congestion(&mut self, notice: AdjustmentNotice<'_>) -> Vec<AbrEvent> {
        let mut events = Vec::new();
        if notice.at.0 - self.last_adjustment_time_ms < self.cooldowns.decrease_ms
            && self.current_state == AbrNetworkState::SevereCongestion
        {
            return events;
        }

        self.set_state(AbrNetworkState::SevereCongestion, &mut events);
        notice.reason.clone_into(&mut self.last_adjustment_reason);
        self.last_adjustment_time_ms = notice.at.0;

        // Aggressive multiplicative decrease (65% of the current bitrate).
        let scaled = ScaledBitrate(f64::from(self.current_bitrate_mbps) * 0.65);
        let mut new_bitrate = i32::max(self.limits.min_mbps, scaled.round_ties_even());
        if new_bitrate == self.current_bitrate_mbps
            && self.current_bitrate_mbps > self.limits.min_mbps
        {
            new_bitrate = self.current_bitrate_mbps - 1;
        }
        events.extend(self.apply_bitrate(BitrateUpdate {
            target_mbps: new_bitrate,
            reason: notice.reason,
        }));

        // If the bitrate is already at the floor, lower FPS defensively.
        if self.current_bitrate_mbps <= self.limits.min_mbps
            && self.target_fps > self.fps_limits.min_fps
        {
            let new_fps = i32::max(self.fps_limits.min_fps, self.target_fps - 15);
            events.extend(self.set_target_fps(TargetFps(new_fps)));
        }

        // Ask for an IDR frame to clean up decoder artifacts.
        events.push(AbrEvent::KeyframeRequested);
        events
    }

    fn handle_moderate_congestion(&mut self, notice: AdjustmentNotice<'_>) -> Vec<AbrEvent> {
        let mut events = Vec::new();
        if notice.at.0 - self.last_adjustment_time_ms < self.cooldowns.decrease_ms {
            return events;
        }

        self.set_state(AbrNetworkState::Congested, &mut events);
        notice.reason.clone_into(&mut self.last_adjustment_reason);
        self.last_adjustment_time_ms = notice.at.0;

        // Smooth preventive decrease (85% or at least 1 Mbps).
        let scaled = ScaledBitrate(f64::from(self.current_bitrate_mbps) * 0.85);
        let mut new_bitrate = i32::max(self.limits.min_mbps, scaled.round_ties_even());
        if new_bitrate == self.current_bitrate_mbps
            && self.current_bitrate_mbps > self.limits.min_mbps
        {
            new_bitrate = self.current_bitrate_mbps - 1;
        }
        events.extend(self.apply_bitrate(BitrateUpdate {
            target_mbps: new_bitrate,
            reason: notice.reason,
        }));
        events
    }

    fn handle_optimal_network(&mut self, sample: RttSample) -> Vec<AbrEvent> {
        let mut events = Vec::new();
        self.set_state(AbrNetworkState::Optimal, &mut events);

        // 1. Restore base FPS first if it was lowered.
        if self.target_fps < self.fps_limits.base_fps {
            let restored = i32::min(self.fps_limits.base_fps, self.target_fps + 15);
            events.extend(self.set_target_fps(TargetFps(restored)));
            self.last_adjustment_reason = String::from("Restaurando FPS en red óptima");
            self.last_adjustment_time_ms = sample.at.0;
            return events;
        }

        // 2. With full FPS, increase the bitrate additively.
        if self.current_bitrate_mbps < self.limits.max_mbps {
            let step = if self.current_bitrate_mbps < 8 { 2 } else { 1 };
            let new_bitrate = i32::min(self.limits.max_mbps, self.current_bitrate_mbps + step);
            let reason = format!(
                "Incremento aditivo (RTT {} ms < {} ms)",
                sample.rtt_ms, self.thresholds.optimal_ms
            );
            self.last_adjustment_reason.clone_from(&reason);
            self.last_adjustment_time_ms = sample.at.0;
            events.extend(self.apply_bitrate(BitrateUpdate {
                target_mbps: new_bitrate,
                reason: &reason,
            }));
        }
        events
    }

    fn set_target_fps(&mut self, target: TargetFps) -> Vec<AbrEvent> {
        let clamped = target
            .0
            .clamp(self.fps_limits.min_fps, self.fps_limits.base_fps);
        if self.target_fps == clamped {
            return Vec::new();
        }
        self.target_fps = clamped;
        vec![AbrEvent::FpsChanged {
            fps: clamped,
            reason: self.last_adjustment_reason.clone(),
        }]
    }

    fn set_state(&mut self, state: AbrNetworkState, events: &mut Vec<AbrEvent>) {
        if self.current_state != state {
            self.current_state = state;
            events.push(AbrEvent::StateChanged {
                state,
                reason: self.last_adjustment_reason.clone(),
            });
        }
    }

    fn apply_bitrate(&mut self, update: BitrateUpdate<'_>) -> Vec<AbrEvent> {
        let clamped = update
            .target_mbps
            .clamp(self.limits.min_mbps, self.limits.max_mbps);
        if self.current_bitrate_mbps == clamped {
            return Vec::new();
        }
        self.current_bitrate_mbps = clamped;
        update.reason.clone_into(&mut self.last_adjustment_reason);
        vec![AbrEvent::BitrateChanged {
            mbps: clamped,
            reason: update.reason.to_owned(),
        }]
    }
}

#[derive(Clone, Copy)]
struct TimestampMs(i64);

#[derive(Clone, Copy)]
struct RttSample {
    rtt_ms: i32,
    at: TimestampMs,
}

#[derive(Clone, Copy)]
struct AdjustmentNotice<'a> {
    reason: &'a str,
    at: TimestampMs,
}

#[derive(Clone, Copy)]
struct BitrateUpdate<'a> {
    target_mbps: i32,
    reason: &'a str,
}

#[derive(Clone, Copy)]
struct TargetFps(i32);

#[derive(Clone, Copy)]
struct ScaledBitrate(f64);

impl ScaledBitrate {
    /// `Math.Round` in .NET rounds half to even; mirror it for parity.
    fn round_ties_even(self) -> i32 {
        // Values here are small and positive, so the cast is exact after rounding.
        #[allow(clippy::cast_possible_truncation)]
        {
            self.0.round_ties_even() as i32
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

    fn setup() -> (FakeClock, AdaptiveBitrateController<FakeClock>) {
        let clock = FakeClock::starting_at(1_000_000);
        let controller = AdaptiveBitrateController::with_clock(15, 60, clock.clone());
        (clock, controller)
    }

    fn telemetry(rtt_ms: i32, dropped_frames: i64) -> StreamTelemetry {
        StreamTelemetry {
            rtt_ms,
            dropped_frames,
            host_fps: 60,
            viewer_fps: 60,
            ..StreamTelemetry::default()
        }
    }

    fn bitrate_event(events: &[AbrEvent]) -> Option<i32> {
        events.iter().find_map(|event| match event {
            AbrEvent::BitrateChanged { mbps, .. } => Some(*mbps),
            _ => None,
        })
    }

    fn has_keyframe(events: &[AbrEvent]) -> bool {
        events
            .iter()
            .any(|event| matches!(event, AbrEvent::KeyframeRequested))
    }

    #[test]
    fn initial_state_values_are_within_bounds() {
        let (_clock, controller) = setup();
        assert_eq!(controller.current_bitrate_mbps(), 15);
        assert_eq!(controller.target_fps(), 60);
        assert_eq!(controller.base_fps(), 60);
        assert_eq!(controller.current_state(), AbrNetworkState::Optimal);
        assert!(controller.is_enabled());
    }

    #[test]
    fn additive_increase_when_network_is_optimal() {
        let (clock, mut controller) = setup();
        controller.set_min_bitrate_mbps(2);
        controller.set_max_bitrate_mbps(20);
        controller.set_cooldowns(AbrCooldowns {
            increase_ms: 1_500,
            decrease_ms: 700,
        });
        controller.set_current_bitrate_mbps(10);

        clock.advance(500);
        controller.register_telemetry(&telemetry(15, 0));
        assert_eq!(controller.current_bitrate_mbps(), 10);

        clock.advance(1_600);
        let events = controller.register_telemetry(&telemetry(15, 0));
        assert_eq!(controller.current_bitrate_mbps(), 11);
        assert_eq!(bitrate_event(&events), Some(11));

        clock.advance(1_600);
        controller.register_telemetry(&telemetry(15, 0));
        assert_eq!(controller.current_bitrate_mbps(), 12);
    }

    #[test]
    fn additive_increase_clamps_to_max_bitrate() {
        let (clock, mut controller) = setup();
        controller.set_max_bitrate_mbps(20);
        controller.set_cooldowns(AbrCooldowns {
            increase_ms: 1_000,
            decrease_ms: 700,
        });
        controller.set_current_bitrate_mbps(19);
        controller.set_min_bitrate_mbps(2);

        clock.advance(1_200);
        controller.register_telemetry(&telemetry(12, 0));
        assert_eq!(controller.current_bitrate_mbps(), 20);

        clock.advance(1_200);
        controller.register_telemetry(&telemetry(12, 0));
        assert_eq!(controller.current_bitrate_mbps(), 20);
    }

    #[test]
    fn register_host_drop_triggers_decrease_and_keyframe() {
        let (_clock, mut controller) = setup();
        controller.set_current_bitrate_mbps(20);

        let events = controller.register_host_drop();

        assert!(has_keyframe(&events));
        assert_eq!(
            controller.current_state(),
            AbrNetworkState::SevereCongestion
        );
        // 20 * 0.65 = 13 Mbps
        assert_eq!(controller.current_bitrate_mbps(), 13);
        assert_eq!(bitrate_event(&events), Some(13));
    }

    #[test]
    fn receiver_drops_in_telemetry_trigger_immediate_backoff() {
        let (clock, mut controller) = setup();
        controller.set_min_bitrate_mbps(3);
        controller.set_current_bitrate_mbps(16);

        controller.register_telemetry(&telemetry(20, 0));
        assert_eq!(controller.current_bitrate_mbps(), 16);

        clock.advance(200);
        let events = controller.register_telemetry(&telemetry(20, 2));

        assert!(has_keyframe(&events));
        assert!(controller.current_bitrate_mbps() < 16);
        assert_eq!(
            controller.current_state(),
            AbrNetworkState::SevereCongestion
        );
    }

    #[test]
    fn high_rtt_triggers_moderate_congestion_step_down() {
        let (clock, mut controller) = setup();
        controller.set_current_bitrate_mbps(16);
        controller.set_cooldowns(AbrCooldowns {
            increase_ms: 2_000,
            decrease_ms: 500,
        });

        clock.advance(600);
        controller.register_telemetry(&telemetry(60, 0));

        assert_eq!(controller.current_state(), AbrNetworkState::Congested);
        // 16 * 0.85 = 13.6 -> 14 Mbps
        assert_eq!(controller.current_bitrate_mbps(), 14);
    }

    #[test]
    fn severe_rtt_drops_aggressively() {
        let (clock, mut controller) = setup();
        controller.set_current_bitrate_mbps(20);

        clock.advance(800);
        let mut sample = telemetry(120, 0);
        sample.viewer_fps = 45;
        controller.register_telemetry(&sample);

        assert_eq!(
            controller.current_state(),
            AbrNetworkState::SevereCongestion
        );
        // 20 * 0.65 = 13 Mbps
        assert_eq!(controller.current_bitrate_mbps(), 13);
    }

    #[test]
    fn defensive_fps_downgrade_when_bitrate_is_at_floor_and_congestion_continues() {
        let (clock, mut controller) = setup();
        controller.set_min_bitrate_mbps(2);
        controller.set_max_bitrate_mbps(20);
        controller.set_min_fps(30);
        controller.set_cooldowns(AbrCooldowns {
            increase_ms: 2_000,
            decrease_ms: 300,
        });
        controller.set_current_bitrate_mbps(2);

        assert_eq!(controller.current_bitrate_mbps(), 2);
        assert_eq!(controller.target_fps(), 60);

        clock.advance(400);
        controller.register_host_drop();
        assert_eq!(controller.current_bitrate_mbps(), 2, "bitrate floor");
        assert_eq!(controller.target_fps(), 45);

        clock.advance(400);
        controller.register_host_drop();
        assert_eq!(controller.target_fps(), 30);

        clock.advance(400);
        controller.register_host_drop();
        assert_eq!(controller.target_fps(), 30, "fps floor");
    }

    #[test]
    fn recovery_restores_fps_first_then_ramps_bitrate() {
        let (clock, mut controller) = setup();
        controller.set_max_bitrate_mbps(15);
        controller.set_min_fps(30);
        controller.set_cooldowns(AbrCooldowns {
            increase_ms: 1_000,
            decrease_ms: 700,
        });
        controller.set_current_bitrate_mbps(2);

        controller.register_host_drop();
        clock.advance(800);
        controller.register_host_drop();
        assert_eq!(controller.target_fps(), 30);

        clock.advance(1_500);
        controller.register_telemetry(&telemetry(10, 0));
        assert_eq!(controller.target_fps(), 45);
        assert_eq!(controller.current_bitrate_mbps(), 2);

        clock.advance(1_500);
        controller.register_telemetry(&telemetry(10, 0));
        assert_eq!(controller.target_fps(), 60);
        assert_eq!(controller.current_bitrate_mbps(), 2);

        clock.advance(1_500);
        controller.register_telemetry(&telemetry(10, 0));
        assert_eq!(controller.current_bitrate_mbps(), 4);
    }

    #[test]
    fn disabled_controller_does_not_change_bitrate() {
        let (_clock, mut controller) = setup();
        controller.set_enabled(false);

        controller.register_host_drop();
        assert_eq!(controller.current_bitrate_mbps(), 15);

        controller.register_telemetry(&telemetry(150, 5));
        assert_eq!(controller.current_bitrate_mbps(), 15);
    }

    #[test]
    fn reset_clears_state_and_restores_defaults() {
        let (_clock, mut controller) = setup();
        controller.set_current_bitrate_mbps(20);
        controller.register_host_drop();
        assert_eq!(
            controller.current_state(),
            AbrNetworkState::SevereCongestion
        );

        controller.reset(12, 60);

        assert_eq!(controller.current_state(), AbrNetworkState::Optimal);
        assert_eq!(controller.current_bitrate_mbps(), 12);
        assert_eq!(controller.target_fps(), 60);
    }

    #[test]
    fn property_bounds_and_thresholds_clamp_and_notify() {
        let (_clock, mut controller) = setup();

        let events = controller.set_current_bitrate_mbps(99);
        assert_eq!(controller.current_bitrate_mbps(), 25);
        assert_eq!(bitrate_event(&events), Some(25));

        controller.set_min_bitrate_mbps(30);
        assert_eq!(controller.min_bitrate_mbps(), 30);
        assert_eq!(controller.max_bitrate_mbps(), 30);
        assert_eq!(controller.current_bitrate_mbps(), 30);

        controller.set_max_bitrate_mbps(10);
        assert_eq!(controller.max_bitrate_mbps(), 30);

        controller.set_min_bitrate_mbps(5);
        controller.set_max_bitrate_mbps(12);
        assert_eq!(controller.min_bitrate_mbps(), 5);
        assert_eq!(controller.max_bitrate_mbps(), 12);
        assert_eq!(controller.current_bitrate_mbps(), 12);

        controller.set_min_fps(5);
        controller.set_base_fps(45);
        controller.set_base_fps(20);
        assert_eq!(controller.min_fps(), 15);
        assert_eq!(controller.base_fps(), 20);
        assert_eq!(controller.target_fps(), 20);
    }

    #[test]
    fn relative_rtt_spike_triggers_moderate_congestion() {
        let (clock, mut controller) = setup();
        controller.set_current_bitrate_mbps(20);
        controller.set_thresholds(AbrThresholds {
            optimal_ms: 25,
            congestion_ms: 80,
            severe_ms: 120,
        });
        controller.set_cooldowns(AbrCooldowns {
            increase_ms: 2_000,
            decrease_ms: 500,
        });

        clock.advance(600);
        controller.register_telemetry(&telemetry(8, 0));

        clock.advance(600);
        controller.register_telemetry(&telemetry(35, 0));

        assert_eq!(controller.current_state(), AbrNetworkState::Congested);
        assert_eq!(controller.current_bitrate_mbps(), 17);
        assert!(controller.last_adjustment_reason().contains("RTT elevado"));
    }
}
