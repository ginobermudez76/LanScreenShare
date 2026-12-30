//! Port of `LanScreenShare.Media.CaptureSourceDiscoveryService`.
//!
//! Unified enumeration and filtering of physical monitors, virtual desktop
//! ("Todas las pantallas"), and capturable application windows (`HWND`).

use screen_sharing_domain::capture::{
    CaptureSource, CaptureSourceType, RemoteMonitorCatalogDto, RemoteSourceItemDto, source_category,
};

const EXCLUDED_PROCESS_NAMES: &[&str] = &[
    "SearchHost",
    "StartMenuExperienceHost",
    "TextInputHost",
    "ShellExperienceHost",
    "ApplicationFrameHost",
];

const DEFAULT_PROCESS_DISPLAY_NAME: &str = "Aplicación";

/// Bounding rectangle in virtual desktop coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RectBounds {
    /// Left coordinate.
    pub x: i32,
    /// Top coordinate.
    pub y: i32,
    /// Width in pixels.
    pub width: i32,
    /// Height in pixels.
    pub height: i32,
}

/// Raw physical monitor metadata collected from Win32 `EnumDisplayMonitors`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorDescriptor {
    /// Native `HMONITOR` handle.
    pub handle: usize,
    /// Win32 device name (e.g. `\\.\DISPLAY1`).
    pub device_name: String,
    /// Monitor bounds in virtual desktop coordinates.
    pub bounds: RectBounds,
    /// Whether this monitor is primary (`MONITORINFOF_PRIMARY`).
    pub is_primary: bool,
}

/// Raw top-level window metadata collected from Win32 `EnumWindows`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowDescriptor {
    /// Native `HWND` handle.
    pub hwnd: usize,
    /// Window title text.
    pub title: String,
    /// Win32 window class name.
    pub class_name: String,
    /// Owning process name (without `.exe`).
    pub process_name: Option<String>,
    /// Owning process id.
    pub process_id: i32,
    /// Window bounds in virtual desktop coordinates.
    pub bounds: RectBounds,
    /// Whether `DWMWA_CLOAKED` is non-zero or the window is minimized/hidden.
    pub is_cloaked_or_hidden: bool,
}

/// Returns whether a process name belongs to Windows shell chrome excluded from capture.
#[must_use]
pub fn is_excluded_process(process_name: &str) -> bool {
    EXCLUDED_PROCESS_NAMES
        .iter()
        .any(|excluded| excluded.eq_ignore_ascii_case(process_name))
}

/// Returns whether a window class/title pair represents a Windows shell surface.
#[must_use]
pub fn is_system_window_class(class_name: &str, title: &str) -> bool {
    if matches!(
        class_name,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "EdgeUiInputTopWndClass"
    ) {
        return true;
    }
    class_name == "Windows.UI.Core.CoreWindow" && title == "Inicio"
}

/// Builds the ordered list of screen [`CaptureSource`] entries.
///
/// Mirrors `CaptureSourceDiscoveryService.GetScreenSources`:
/// - Inserts `"screen:all"` (`Todas las pantallas`) first when >1 monitor exists;
/// - Falls back to `"screen:0"` (`Pantalla principal`) when no physical monitor is returned.
#[must_use]
pub fn build_screen_sources(
    monitors: &[MonitorDescriptor],
    virtual_bounds: RectBounds,
) -> Vec<CaptureSource> {
    if monitors.is_empty() {
        return vec![create_fallback_screen_source(virtual_bounds)];
    }

    let mut sources = Vec::with_capacity(monitors.len() + 1);
    if monitors.len() > 1 {
        sources.push(build_all_screens_source(virtual_bounds));
    }

    for (index, monitor) in monitors.iter().enumerate() {
        sources.push(build_single_monitor_source(index, monitor));
    }
    sources
}

/// Filters and converts raw Win32 windows into capturable [`CaptureSource`] items.
#[must_use]
pub fn build_window_sources(windows: &[WindowDescriptor]) -> Vec<CaptureSource> {
    windows
        .iter()
        .filter(|window| is_capturable_window(window))
        .map(to_window_source)
        .collect()
}

/// Builds a [`RemoteMonitorCatalogDto`] combining screen and window sources.
#[must_use]
pub fn build_remote_catalog(
    active_source_id: &str,
    screens: &[CaptureSource],
    windows: &[CaptureSource],
) -> RemoteMonitorCatalogDto {
    let mut items = Vec::with_capacity(screens.len() + windows.len());
    let mut active_name = String::new();

    for source in screens.iter().chain(windows.iter()) {
        if source.id == active_source_id {
            active_name.clone_from(&source.name);
        }
        items.push(to_remote_item(source));
    }

    RemoteMonitorCatalogDto {
        active_source_id: active_source_id.to_owned(),
        active_source_name: active_name,
        sources: items,
    }
}

fn create_fallback_screen_source(bounds: RectBounds) -> CaptureSource {
    let width = if bounds.width > 0 { bounds.width } else { 1920 };
    let height = if bounds.height > 0 {
        bounds.height
    } else {
        1080
    };
    CaptureSource {
        source_type: CaptureSourceType::Screen,
        id: "screen:0".to_owned(),
        name: "Pantalla principal".to_owned(),
        subtitle: Some(format!("{width} × {height} · DISPLAY1")),
        handle: 0,
        monitor_index: 0,
        device_name: Some(r"\\.\DISPLAY1".to_owned()),
        process_name: None,
        process_id: 0,
        x: 0,
        y: 0,
        width,
        height,
        is_primary: true,
    }
}

fn build_all_screens_source(bounds: RectBounds) -> CaptureSource {
    CaptureSource {
        source_type: CaptureSourceType::AllScreens,
        id: "screen:all".to_owned(),
        name: "Todas las pantallas".to_owned(),
        subtitle: Some(format!(
            "{} × {} · Escritorio completo",
            bounds.width, bounds.height
        )),
        handle: 0,
        monitor_index: -1,
        device_name: Some("VirtualDesktop".to_owned()),
        process_name: None,
        process_id: 0,
        x: bounds.x,
        y: bounds.y,
        width: bounds.width,
        height: bounds.height,
        is_primary: false,
    }
}

fn build_single_monitor_source(index: usize, monitor: &MonitorDescriptor) -> CaptureSource {
    let monitor_index = i32::try_from(index).unwrap_or(0);
    let clean_device = monitor.device_name.replace(r"\\.\", "");
    let clean_device = clean_device.trim();
    CaptureSource {
        source_type: CaptureSourceType::Screen,
        id: format!("screen:{monitor_index}"),
        name: format!("Pantalla {}", monitor_index + 1),
        subtitle: Some(format!(
            "{} × {} · {clean_device}",
            monitor.bounds.width, monitor.bounds.height
        )),
        handle: monitor.handle,
        monitor_index,
        device_name: Some(monitor.device_name.clone()),
        process_name: None,
        process_id: 0,
        x: monitor.bounds.x,
        y: monitor.bounds.y,
        width: monitor.bounds.width,
        height: monitor.bounds.height,
        is_primary: monitor.is_primary,
    }
}

fn is_capturable_window(window: &WindowDescriptor) -> bool {
    has_valid_window_geometry(window) && is_allowed_user_window(window)
}

fn has_valid_window_geometry(window: &WindowDescriptor) -> bool {
    if window.hwnd == 0 || window.is_cloaked_or_hidden {
        return false;
    }
    window.bounds.width > 0 && window.bounds.height > 0
}

fn is_allowed_user_window(window: &WindowDescriptor) -> bool {
    if window.title.trim().is_empty() {
        return false;
    }
    if is_system_window_class(&window.class_name, &window.title) {
        return false;
    }
    !window
        .process_name
        .as_deref()
        .is_some_and(is_excluded_process)
}

fn to_window_source(window: &WindowDescriptor) -> CaptureSource {
    let app_name = window
        .process_name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(DEFAULT_PROCESS_DISPLAY_NAME);
    CaptureSource {
        source_type: CaptureSourceType::Window,
        id: format!("window:{}", window.hwnd),
        name: window.title.clone(),
        subtitle: Some(format!(
            "{app_name} · {} × {}",
            window.bounds.width, window.bounds.height
        )),
        handle: window.hwnd,
        monitor_index: -1,
        device_name: None,
        process_name: window.process_name.clone(),
        process_id: window.process_id,
        x: window.bounds.x,
        y: window.bounds.y,
        width: window.bounds.width,
        height: window.bounds.height,
        is_primary: false,
    }
}

fn to_remote_item(source: &CaptureSource) -> RemoteSourceItemDto {
    let category = match source.source_type {
        CaptureSourceType::Screen => source_category::SCREEN,
        CaptureSourceType::AllScreens => source_category::ALL,
        CaptureSourceType::Window => source_category::WINDOW,
    };
    RemoteSourceItemDto {
        id: source.id.clone(),
        name: source.name.clone(),
        subtitle: source.subtitle.clone(),
        category: category.to_owned(),
    }
}
