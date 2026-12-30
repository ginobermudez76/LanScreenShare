//! Cross-language wire interoperability verification (`.NET <-> Rust`) and
//! lightweight latency/throughput benchmark helpers (Issue #59, Fase 7).

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Summary produced by the E2E loopback benchmark runner.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct InteropBenchmarkSummary {
    /// Total frames or packets transferred.
    pub total_frames: u64,
    /// Total payload bytes transferred.
    pub total_bytes: u64,
    /// Total elapsed wall-clock time in milliseconds.
    pub elapsed_ms: f64,
    /// Average frame latency in milliseconds.
    pub avg_latency_ms: f64,
    /// Achieved frames per second.
    pub effective_fps: f64,
}

impl InteropBenchmarkSummary {
    /// Computes summary metrics from elapsed time and transferred counters.
    #[must_use]
    pub fn compute(total_frames: u64, total_bytes: u64, elapsed: Duration) -> Self {
        let elapsed_ms = elapsed.as_secs_f64() * 1_000.0;
        #[allow(clippy::cast_precision_loss)]
        let frames_f64 = total_frames.max(1) as f64;
        let secs = elapsed.as_secs_f64().max(0.000_001);
        Self {
            total_frames,
            total_bytes,
            elapsed_ms,
            avg_latency_ms: elapsed_ms / frames_f64,
            effective_fps: frames_f64 / secs,
        }
    }
}

/// Helper timer for measuring loopback channel round-trips.
pub struct LoopbackTimer {
    started_at: Instant,
}

impl Default for LoopbackTimer {
    fn default() -> Self {
        Self::start()
    }
}

impl LoopbackTimer {
    /// Starts a high-resolution timer.
    #[must_use]
    pub fn start() -> Self {
        Self {
            started_at: Instant::now(),
        }
    }

    /// Returns elapsed duration since [`Self::start`].
    #[must_use]
    pub fn elapsed(&self) -> Duration {
        self.started_at.elapsed()
    }
}
