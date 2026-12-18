//! Capture and stream models.
//!
//! Port of `CapturedFrame`, `DecodedVideoFrame`, `CaptureSource`,
//! `RemoteSourceItemDto`, `RemoteMonitorCatalogDto` and `CaptureProfile` from
//! `LanScreenShare.Core.Models`. These are platform-neutral: native capture
//! backends (`DXGI`, `PipeWire`, `ScreenCaptureKit`) fill them in adapters.

/// What a capture source represents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptureSourceType {
    /// One monitor.
    #[default]
    Screen,
    /// The whole virtual desktop.
    AllScreens,
    /// One window or application.
    Window,
}

/// A capturable source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureSource {
    /// Kind of source.
    pub source_type: CaptureSourceType,
    /// Stable identifier, e.g. `screen:0` or `vdd:<monitor-id>`.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Secondary line for the UI.
    pub subtitle: Option<String>,
    /// Native handle (`0` when not applicable).
    pub handle: usize,
    /// Monitor index.
    pub monitor_index: i32,
    /// Device name reported by the OS.
    pub device_name: Option<String>,
    /// Owning process name for window sources.
    pub process_name: Option<String>,
    /// Owning process id for window sources.
    pub process_id: i32,
    /// X position in the virtual desktop.
    pub x: i32,
    /// Y position in the virtual desktop.
    pub y: i32,
    /// Width in pixels.
    pub width: i32,
    /// Height in pixels.
    pub height: i32,
    /// Whether this is the primary monitor.
    pub is_primary: bool,
}

impl Default for CaptureSource {
    fn default() -> Self {
        Self {
            source_type: CaptureSourceType::Screen,
            id: "screen:0".to_owned(),
            name: "Pantalla 1".to_owned(),
            subtitle: None,
            handle: 0,
            monitor_index: 0,
            device_name: None,
            process_name: None,
            process_id: 0,
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            is_primary: false,
        }
    }
}

impl CaptureSource {
    /// Whether it captures the whole virtual desktop.
    #[must_use]
    pub fn is_all_screens(&self) -> bool {
        self.source_type == CaptureSourceType::AllScreens
    }

    /// Whether it captures exactly one monitor.
    #[must_use]
    pub fn is_single_screen(&self) -> bool {
        self.source_type == CaptureSourceType::Screen
    }
}

/// Category names of [`RemoteSourceItemDto`].
pub mod source_category {
    /// A single monitor.
    pub const SCREEN: &str = "screen";
    /// The whole desktop.
    pub const ALL: &str = "all";
    /// A window.
    pub const WINDOW: &str = "window";
}

/// One source in the catalog sent to the viewer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteSourceItemDto {
    /// Source identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Secondary line.
    pub subtitle: Option<String>,
    /// One of [`source_category`].
    pub category: String,
}

/// Catalog of sources the viewer can pick.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteMonitorCatalogDto {
    /// Currently shared source id.
    pub active_source_id: String,
    /// Currently shared source name.
    pub active_source_name: String,
    /// Available sources.
    pub sources: Vec<RemoteSourceItemDto>,
}

/// One captured frame, encoded or raw depending on the stage.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapturedFrame {
    /// Frame bytes.
    pub data: Vec<u8>,
    /// Width in pixels.
    pub width: i32,
    /// Height in pixels.
    pub height: i32,
    /// Capture timestamp.
    pub timestamp: i64,
    /// Payload format, `jpeg` by default.
    pub format: String,
    /// Encoder FPS at capture time.
    pub host_fps: i32,
    /// Frame time in milliseconds.
    pub host_frame_time_ms: i32,
}

impl CapturedFrame {
    /// Creates an empty frame with the reference defaults.
    #[must_use]
    pub fn new() -> Self {
        Self {
            format: "jpeg".to_owned(),
            ..Self::default()
        }
    }
}

/// Decoded video frame ready for presentation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DecodedVideoFrame {
    /// Raw pixels.
    pub pixels: Vec<u8>,
    /// Width in pixels.
    pub width: i32,
    /// Height in pixels.
    pub height: i32,
}

/// Encoder/capture settings requested by the user.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptureProfile {
    /// Target FPS.
    pub target_fps: i32,
    /// JPEG/encoder quality.
    pub quality: i32,
    /// Resolution scale.
    pub resolution_scale: f64,
    /// Codec name, `jpeg` by default.
    pub codec: String,
    /// Forced width (`0` = native).
    pub target_width: i32,
    /// Forced height (`0` = native).
    pub target_height: i32,
    /// Target bitrate in Mbps.
    pub bitrate_mbps: i32,
}

impl Default for CaptureProfile {
    fn default() -> Self {
        Self {
            target_fps: 30,
            quality: 70,
            resolution_scale: 1.0,
            codec: "jpeg".to_owned(),
            target_width: 0,
            target_height: 0,
            bitrate_mbps: 8,
        }
    }
}

impl CaptureProfile {
    /// Target FPS (alias kept from the reference).
    #[must_use]
    pub fn fps(&self) -> i32 {
        self.target_fps
    }

    /// Resolution scale (alias kept from the reference).
    #[must_use]
    pub fn scale(&self) -> f64 {
        self.resolution_scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_reference() {
        let source = CaptureSource::default();
        assert_eq!(source.source_type, CaptureSourceType::Screen);
        assert_eq!(source.id, "screen:0");
        assert_eq!(source.name, "Pantalla 1");
        assert!(source.is_single_screen());
        assert!(!source.is_all_screens());

        let profile = CaptureProfile::default();
        assert_eq!((profile.fps(), profile.quality), (30, 70));
        assert!((profile.scale() - 1.0).abs() < f64::EPSILON);
        assert_eq!(profile.codec, "jpeg");
        assert_eq!(profile.bitrate_mbps, 8);

        assert_eq!(CapturedFrame::new().format, "jpeg");
    }
}
