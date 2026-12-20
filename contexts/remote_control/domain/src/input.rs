//! Remote input events shared by the control channel codec and adapters.
//!
//! Port of `LanScreenShare.Core.Models.RemoteInputMessage`. The C# enums are
//! cast from raw bytes without validation, so unknown wire values are
//! preserved here instead of being rejected.

/// Kind of remote input event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputEventType {
    /// Absolute mouse move.
    MouseMove,
    /// Mouse button press.
    MouseDown,
    /// Mouse button release.
    MouseUp,
    /// Mouse wheel.
    MouseWheel,
    /// Key press.
    KeyDown,
    /// Key release.
    KeyUp,
    /// Relative mouse move.
    MouseMoveRelative,
    /// Clipboard text (payload carries the key code field).
    ClipboardText,
    /// Switch the shared monitor.
    SwitchMonitor,
    /// Monitor information.
    MonitorInfo,
    /// Select a capture source.
    SelectSource,
    /// Secure desktop state change.
    SecureDesktopState,
    /// A value not defined by the protocol; preserved for forward compatibility.
    Other(u8),
}

impl InputEventType {
    /// Decodes the wire byte.
    #[must_use]
    pub fn from_wire(value: u8) -> Self {
        match value {
            1 => Self::MouseMove,
            2 => Self::MouseDown,
            3 => Self::MouseUp,
            4 => Self::MouseWheel,
            5 => Self::KeyDown,
            6 => Self::KeyUp,
            7 => Self::MouseMoveRelative,
            8 => Self::ClipboardText,
            9 => Self::SwitchMonitor,
            10 => Self::MonitorInfo,
            11 => Self::SelectSource,
            12 => Self::SecureDesktopState,
            other => Self::Other(other),
        }
    }

    /// Encodes the wire byte.
    #[must_use]
    pub fn to_wire(self) -> u8 {
        match self {
            Self::MouseMove => 1,
            Self::MouseDown => 2,
            Self::MouseUp => 3,
            Self::MouseWheel => 4,
            Self::KeyDown => 5,
            Self::KeyUp => 6,
            Self::MouseMoveRelative => 7,
            Self::ClipboardText => 8,
            Self::SwitchMonitor => 9,
            Self::MonitorInfo => 10,
            Self::SelectSource => 11,
            Self::SecureDesktopState => 12,
            Self::Other(other) => other,
        }
    }

    /// Whether the payload is a key code instead of coordinates.
    #[must_use]
    pub fn is_key_or_command(self) -> bool {
        matches!(
            self,
            Self::KeyDown
                | Self::KeyUp
                | Self::ClipboardText
                | Self::SwitchMonitor
                | Self::MonitorInfo
                | Self::SelectSource
                | Self::SecureDesktopState
        )
    }
}

impl Default for InputEventType {
    fn default() -> Self {
        // Matches the C# default enum value 0, which is not a defined event.
        Self::Other(0)
    }
}

/// Mouse button carried by an input event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RemoteMouseButton(u8);

impl RemoteMouseButton {
    /// No button.
    pub const NONE: Self = Self(0);
    /// Left button.
    pub const LEFT: Self = Self(1);
    /// Right button.
    pub const RIGHT: Self = Self(2);
    /// Middle button.
    pub const MIDDLE: Self = Self(3);

    /// Wraps a raw wire value.
    #[must_use]
    pub fn from_wire(value: u8) -> Self {
        Self(value)
    }

    /// Raw wire value.
    #[must_use]
    pub fn to_wire(self) -> u8 {
        self.0
    }
}

/// One remote input message.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemoteInputMessage {
    /// Event kind.
    pub event_type: InputEventType,
    /// Normalized X: absolute `0..=1` for absolute events, a signed delta for
    /// relative moves, or `-1` for the "unavailable" sentinel.
    pub normalized_x: f32,
    /// Normalized Y, same conventions as X.
    pub normalized_y: f32,
    /// Mouse button.
    pub button: RemoteMouseButton,
    /// Wheel delta.
    pub wheel_delta: i16,
    /// Virtual key code for key/command events.
    pub key_code: i32,
    /// Clipboard text, when the transport carries it out of band.
    pub clipboard_text: Option<String>,
}

impl RemoteInputMessage {
    /// Creates a message with every optional field at its neutral value.
    #[must_use]
    pub fn new(event_type: InputEventType) -> Self {
        Self {
            event_type,
            ..Self::default()
        }
    }
}
