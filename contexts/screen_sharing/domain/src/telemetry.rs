//! Stream telemetry reported by the viewer.

/// Coarse network quality bucket.
///
/// The reference UI maps this enum to text and colors; presentation stays in
/// the Flutter layer, the domain only classifies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NetworkQuality {
    /// No telemetry received yet.
    #[default]
    Unknown,
    /// RTT below 25 ms with no dropped frames.
    Excellent,
    /// RTT below 50 ms with fewer than 5 dropped frames.
    Good,
    /// RTT below 90 ms with fewer than 20 dropped frames.
    Fair,
    /// Anything worse.
    Poor,
}

/// One telemetry sample sent from the viewer to the host.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StreamTelemetry {
    /// Round-trip time in milliseconds.
    pub rtt_ms: i32,
    /// Encoder FPS measured on the host.
    pub host_fps: i32,
    /// Presentation FPS measured on the viewer.
    pub viewer_fps: i32,
    /// Average frame time measured on the host.
    pub host_frame_time_ms: i32,
    /// Current stream bitrate.
    pub bitrate_mbps: f64,
    /// Frames dropped on the viewer since the stream started.
    pub dropped_frames: i64,
    /// Audio/video drift in milliseconds.
    pub av_drift_ms: i32,
    /// Audio buffered on the viewer in milliseconds.
    pub audio_buffered_ms: i32,
}

impl StreamTelemetry {
    /// Classifies the sample, mirroring the reference implementation.
    #[must_use]
    pub fn quality(&self) -> NetworkQuality {
        if !self.is_active() {
            return NetworkQuality::Unknown;
        }
        self.categorize()
    }

    fn is_active(&self) -> bool {
        self.rtt_ms > 0 || self.viewer_fps > 0 || self.host_fps > 0
    }

    fn categorize(&self) -> NetworkQuality {
        if self.rtt_ms < 25 && self.dropped_frames == 0 {
            NetworkQuality::Excellent
        } else if self.rtt_ms < 50 && self.dropped_frames < 5 {
            NetworkQuality::Good
        } else if self.rtt_ms < 90 && self.dropped_frames < 20 {
            NetworkQuality::Fair
        } else {
            NetworkQuality::Poor
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_telemetry_is_unknown() {
        assert_eq!(
            StreamTelemetry::default().quality(),
            NetworkQuality::Unknown
        );
    }

    #[test]
    fn quality_buckets_match_reference_thresholds() {
        let excellent = StreamTelemetry {
            rtt_ms: 20,
            host_fps: 60,
            viewer_fps: 60,
            ..StreamTelemetry::default()
        };
        assert_eq!(excellent.quality(), NetworkQuality::Excellent);

        let good = StreamTelemetry {
            rtt_ms: 40,
            dropped_frames: 2,
            ..excellent
        };
        assert_eq!(good.quality(), NetworkQuality::Good);

        let fair = StreamTelemetry {
            rtt_ms: 70,
            dropped_frames: 10,
            ..excellent
        };
        assert_eq!(fair.quality(), NetworkQuality::Fair);

        let poor = StreamTelemetry {
            rtt_ms: 120,
            ..excellent
        };
        assert_eq!(poor.quality(), NetworkQuality::Poor);
    }
}
