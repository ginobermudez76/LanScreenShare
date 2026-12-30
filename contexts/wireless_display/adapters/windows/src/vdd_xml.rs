//! Port of `LanScreenShare.Media.Display.VddSettingsXmlHelper`.
//!
//! Reads and updates `vdd_settings.xml` monitor count and supported resolution
//! entries, and formats named-pipe commands for `Virtual-Display-Driver`.

use std::fmt::Write;
use wireless_display_domain::mode::{VirtualDisplayMode, VirtualDisplayModeValidator};

/// Command wire constant instructing Virtual-Display-Driver to reload.
pub const RELOAD_DRIVER_COMMAND: &str = "RELOAD_DRIVER";

/// Kind of control command sent to Virtual-Display-Driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VddCommandKind {
    /// Adjust virtual monitor count (`SETDISPLAYCOUNT <n>`).
    SetDisplayCount,
    /// Reload driver configuration (`RELOAD_DRIVER`).
    ReloadDriver,
}

/// Command request formatted for the Virtual-Display-Driver control pipe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VddCommandRequest {
    /// Command kind.
    pub kind: VddCommandKind,
    /// Target monitor count (used for [`VddCommandKind::SetDisplayCount`]).
    pub count: i32,
}

impl VddCommandRequest {
    /// Formats the command in exact `.NET` wire syntax.
    #[must_use]
    pub fn format_wire_command(self) -> String {
        match self.kind {
            VddCommandKind::ReloadDriver => RELOAD_DRIVER_COMMAND.to_owned(),
            VddCommandKind::SetDisplayCount => build_set_display_count_command(self.count),
        }
    }
}

/// Formats `SETDISPLAYCOUNT <n>`, clamping negative values to `0`.
#[must_use]
pub fn build_set_display_count_command(count: i32) -> String {
    format!("SETDISPLAYCOUNT {}", count.max(0))
}

/// Reads `<monitors><count>N</count></monitors>` from `vdd_settings.xml`.
#[must_use]
pub fn read_monitor_count(xml_content: &str) -> i32 {
    let Some(monitors_block) = extract_tag_inner(xml_content, "monitors") else {
        return 0;
    };
    let Some(count_text) = extract_tag_inner(monitors_block, "count") else {
        return 0;
    };
    count_text.trim().parse::<i32>().unwrap_or(0).max(0)
}

/// Updates monitor count and ensures `mode` exists in `<resolutions>` of `vdd_settings.xml`.
#[must_use]
pub fn update_monitor_count_and_mode(
    existing_xml: Option<&str>,
    monitor_count: i32,
    mode: VirtualDisplayMode,
) -> String {
    let safe_count = monitor_count.max(0);
    let mut modes = existing_xml.map(parse_resolutions).unwrap_or_default();
    if VirtualDisplayModeValidator::is_supported(&mode) && !modes.contains(&mode) {
        modes.push(mode);
    }

    let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<vdd_settings>\n");
    let _ = writeln!(
        out,
        "  <monitors>\n    <count>{safe_count}</count>\n  </monitors>"
    );
    out.push_str("  <resolutions>\n");
    for entry in modes {
        let _ = writeln!(
            out,
            "    <resolution>\n      <width>{}</width>\n      <height>{}</height>\n      <refresh_rate>{}</refresh_rate>\n    </resolution>",
            entry.width, entry.height, entry.refresh_rate_hz
        );
    }
    out.push_str("  </resolutions>\n</vdd_settings>\n");
    out
}

fn parse_resolutions(xml: &str) -> Vec<VirtualDisplayMode> {
    let Some(block) = extract_tag_inner(xml, "resolutions") else {
        return Vec::new();
    };
    let mut result = Vec::new();
    let mut rest = block;
    while let Some(start) = rest.find("<resolution>") {
        let after_start = &rest[start + "<resolution>".len()..];
        let Some(end) = after_start.find("</resolution>") else {
            break;
        };
        if let Some(mode) = parse_single_resolution(&after_start[..end]) {
            result.push(mode);
        }
        rest = &after_start[end + "</resolution>".len()..];
    }
    result
}

fn parse_single_resolution(fragment: &str) -> Option<VirtualDisplayMode> {
    let width = extract_tag_inner(fragment, "width")?
        .trim()
        .parse::<i32>()
        .ok()?;
    let height = extract_tag_inner(fragment, "height")?
        .trim()
        .parse::<i32>()
        .ok()?;
    let refresh_rate_hz = extract_tag_inner(fragment, "refresh_rate")?
        .trim()
        .parse::<i32>()
        .ok()?;
    Some(VirtualDisplayMode {
        width,
        height,
        refresh_rate_hz,
    })
}

fn extract_tag_inner<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(&xml[start..end])
}
