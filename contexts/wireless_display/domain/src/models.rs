//! Virtual display models shared by the wireless display protocols.
//!
//! Port of the pure parts of `LanScreenShare.Core.Display.VirtualDisplayModels`
//! and `VirtualDisplayNetworkModels`. The topology snapshot file I/O and the
//! VDD/CCD backend interfaces stay in platform adapters.

use serde::{Deserialize, Serialize};

use crate::mode::VirtualDisplayMode;

/// Lifecycle state of a virtual display session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VirtualDisplayState {
    /// No session.
    #[default]
    Inactive,
    /// Checking the driver.
    DriverCheck,
    /// Negotiating mode with the peer.
    Negotiating,
    /// Creating the virtual monitor.
    CreatingDisplay,
    /// Applying the extended topology.
    ConfiguringTopology,
    /// Establishing the stream connection.
    ConnectingStream,
    /// Streaming.
    Streaming,
    /// Reconnecting after a network drop.
    Reconnecting,
    /// Suspended by the system.
    Suspended,
    /// Recovering from suspension.
    SuspendRecovery,
    /// Destroying the display.
    Destroying,
    /// Failed state.
    Error,
}

/// Capabilities advertised by the receiver.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct DisplayCapabilitiesDto {
    /// Modes the receiver can display.
    pub supported_modes: Vec<VirtualDisplayMode>,
    /// DPI scale factor.
    pub dpi_scale_factor: f64,
    /// Orientation in degrees.
    pub orientation_degrees: i32,
    /// Name of the receiving device.
    pub device_name: String,
    /// Whether auxiliary input is supported.
    pub supports_auxiliary_input: bool,
    /// Whether the receiver is already projecting something.
    pub is_busy: bool,
}

impl Default for DisplayCapabilitiesDto {
    fn default() -> Self {
        Self {
            supported_modes: vec![VirtualDisplayMode::default()],
            dpi_scale_factor: 1.0,
            orientation_degrees: 0,
            device_name: String::new(),
            supports_auxiliary_input: true,
            is_busy: false,
        }
    }
}

/// Kind of display control message, mirroring the `uint` enum of the
/// reference. Unknown values are preserved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DisplayControlMessageKind(u32);

impl DisplayControlMessageKind {
    /// Request a mode change.
    pub const MODE_CHANGE_REQUEST: Self = Self(1);
    /// Mode change accepted.
    pub const MODE_CHANGE_ACCEPTED: Self = Self(2);
    /// Mode change rejected.
    pub const MODE_CHANGE_REJECTED: Self = Self(3);
    /// Mode effectively changed.
    pub const MODE_CHANGED: Self = Self(4);

    /// Wraps a raw wire value.
    #[must_use]
    pub fn from_wire(value: u32) -> Self {
        Self(value)
    }

    /// Raw wire value.
    #[must_use]
    pub fn to_wire(self) -> u32 {
        self.0
    }

    /// Whether the value matches one of the defined kinds.
    #[must_use]
    pub fn is_defined(self) -> bool {
        matches!(self.0, 1..=4)
    }
}

/// Control message exchanged over the display control channel.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct DisplaySessionControlMessage {
    /// Message kind.
    pub kind: DisplayControlMessageKind,
    /// Width in pixels.
    pub width: i32,
    /// Height in pixels.
    pub height: i32,
    /// Refresh rate in Hz.
    pub refresh_rate_hz: i32,
    /// Human-readable reason for rejections.
    pub reason: Option<String>,
}

impl DisplaySessionControlMessage {
    /// Mode carried by the message.
    #[must_use]
    pub fn to_display_mode(&self) -> VirtualDisplayMode {
        VirtualDisplayMode {
            width: self.width,
            height: self.height,
            refresh_rate_hz: self.refresh_rate_hz,
        }
    }

    /// Builds a mode change request.
    #[must_use]
    pub fn mode_change_request(mode: VirtualDisplayMode) -> Self {
        Self {
            kind: DisplayControlMessageKind::MODE_CHANGE_REQUEST,
            width: mode.width,
            height: mode.height,
            refresh_rate_hz: mode.refresh_rate_hz,
            reason: None,
        }
    }

    /// Builds a mode change acceptance.
    #[must_use]
    pub fn mode_change_accepted(mode: VirtualDisplayMode) -> Self {
        Self {
            kind: DisplayControlMessageKind::MODE_CHANGE_ACCEPTED,
            width: mode.width,
            height: mode.height,
            refresh_rate_hz: mode.refresh_rate_hz,
            reason: None,
        }
    }

    /// Builds a mode change rejection.
    #[must_use]
    pub fn mode_change_rejected(reason: impl Into<String>) -> Self {
        Self {
            kind: DisplayControlMessageKind::MODE_CHANGE_REJECTED,
            reason: Some(reason.into()),
            ..Self::default()
        }
    }

    /// Builds an effective-mode notification.
    #[must_use]
    pub fn mode_changed(effective_mode: VirtualDisplayMode) -> Self {
        Self {
            kind: DisplayControlMessageKind::MODE_CHANGED,
            width: effective_mode.width,
            height: effective_mode.height,
            refresh_rate_hz: effective_mode.refresh_rate_hz,
            reason: None,
        }
    }
}

/// Error codes of a virtual display operation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VirtualDisplayErrorCode {
    /// No error.
    #[default]
    None,
    /// Requested mode outside the supported limits.
    InvalidMode,
    /// Another projection is active.
    DisplayBusy,
    /// The virtual display driver is not installed.
    DriverNotInstalled,
    /// Creating the monitor failed.
    CreateFailed,
    /// Applying the topology failed.
    TopologyFailed,
    /// No active session.
    NoSession,
    /// Updating the mode failed.
    ModeUpdateFailed,
}

/// Result of a virtual display operation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VirtualDisplayOperationResult {
    /// Whether it succeeded.
    pub success: bool,
    /// Failure code when it did not.
    pub error_code: VirtualDisplayErrorCode,
    /// Detail for the UI.
    pub message: Option<String>,
    /// Session info when relevant.
    pub session: Option<VirtualDisplaySessionInfo>,
}

impl VirtualDisplayOperationResult {
    /// Successful result.
    #[must_use]
    pub fn ok(session: Option<VirtualDisplaySessionInfo>, message: Option<String>) -> Self {
        Self {
            success: true,
            error_code: VirtualDisplayErrorCode::None,
            message,
            session,
        }
    }

    /// Failed result.
    #[must_use]
    pub fn fail(error_code: VirtualDisplayErrorCode, message: impl Into<String>) -> Self {
        Self {
            success: false,
            error_code,
            message: Some(message.into()),
            session: None,
        }
    }
}

/// Info of a running virtual display session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VirtualDisplaySessionInfo {
    /// Backend that owns the monitor.
    pub backend_id: String,
    /// Monitor identifier.
    pub monitor_id: String,
    /// Device name reported by the system.
    pub device_name: Option<String>,
    /// Active mode.
    pub active_mode: VirtualDisplayMode,
    /// Where the topology backup was saved.
    pub snapshot_path: String,
    /// Session start, Unix epoch milliseconds.
    pub started_at_ms: i64,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn control_kind_values_match_reference_enum() {
        assert_eq!(DisplayControlMessageKind::MODE_CHANGE_REQUEST.to_wire(), 1);
        assert_eq!(DisplayControlMessageKind::MODE_CHANGED.to_wire(), 4);
        assert!(DisplayControlMessageKind::from_wire(2).is_defined());
        assert!(!DisplayControlMessageKind::from_wire(99).is_defined());
    }

    #[test]
    fn control_messages_round_trip_through_json() {
        let mode = VirtualDisplayMode {
            width: 2560,
            height: 1440,
            refresh_rate_hz: 120,
        };
        for message in [
            DisplaySessionControlMessage::mode_change_request(mode),
            DisplaySessionControlMessage::mode_change_accepted(mode),
            DisplaySessionControlMessage::mode_changed(mode),
            DisplaySessionControlMessage::mode_change_rejected("fuera de límites"),
        ] {
            let json = serde_json::to_string(&message).unwrap();
            let parsed: DisplaySessionControlMessage = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed, message);
            assert_eq!(parsed.to_display_mode(), mode_or_zeros(&message));
        }
    }

    fn mode_or_zeros(message: &DisplaySessionControlMessage) -> VirtualDisplayMode {
        if message.kind == DisplayControlMessageKind::MODE_CHANGE_REJECTED {
            VirtualDisplayMode::default()
        } else {
            message.to_display_mode()
        }
    }

    #[test]
    fn capabilities_default_to_full_hd_and_not_busy() {
        let capabilities = DisplayCapabilitiesDto::default();
        assert_eq!(
            capabilities.supported_modes,
            vec![VirtualDisplayMode::default()]
        );
        assert!((capabilities.dpi_scale_factor - 1.0).abs() < f64::EPSILON);
        assert!(capabilities.supports_auxiliary_input);
        assert!(!capabilities.is_busy);
    }

    #[test]
    fn operation_result_constructors() {
        let ok = VirtualDisplayOperationResult::ok(None, Some("listo".to_owned()));
        assert!(ok.success);
        assert_eq!(ok.error_code, VirtualDisplayErrorCode::None);

        let fail =
            VirtualDisplayOperationResult::fail(VirtualDisplayErrorCode::DisplayBusy, "ocupado");
        assert!(!fail.success);
        assert_eq!(fail.error_code, VirtualDisplayErrorCode::DisplayBusy);
    }
}
