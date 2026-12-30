//! `xdg-desktop-portal` `ScreenCast` + `RemoteDesktop` session state machine.

use serde::{Deserialize, Serialize};

/// Portal D-Bus interfaces used on Wayland desktops.
pub const SCREENCAST_INTERFACE: &str = "org.freedesktop.portal.ScreenCast";
/// Portal D-Bus interface for Wayland input injection (`libei` / `RemoteDesktop`).
pub const REMOTE_DESKTOP_INTERFACE: &str = "org.freedesktop.portal.RemoteDesktop";

/// Type of capture source negotiated through `xdg-desktop-portal`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PortalSourceType {
    /// Full monitor output (`bitmask = 1`).
    Monitor,
    /// Single application window (`bitmask = 2`).
    Window,
    /// Virtual `PipeWire` output (`bitmask = 4`).
    Virtual,
}

impl PortalSourceType {
    /// Returns the `xdg-desktop-portal` `types` bitmask value.
    #[must_use]
    pub const fn to_portal_bitmask(self) -> u32 {
        match self {
            Self::Monitor => 1,
            Self::Window => 2,
            Self::Virtual => 4,
        }
    }
}

/// `PipeWire` stream descriptor returned after `ScreenCast.Start`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PipeWireStreamInfo {
    /// `PipeWire` node id.
    pub node_id: u32,
    /// Stream width in pixels.
    pub width: u32,
    /// Stream height in pixels.
    pub height: u32,
    /// Optional restore token to skip repeated user prompts across sessions.
    pub restore_token: Option<String>,
}

/// Why a Wayland portal session transition failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortalError {
    /// The session handle is empty or invalid.
    InvalidSessionHandle,
    /// User cancelled the portal chooser dialog.
    UserCancelled,
    /// The `PipeWire` node id was zero.
    InvalidPipeWireNode,
}

impl std::fmt::Display for PortalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSessionHandle => f.write_str("portal session handle cannot be empty"),
            Self::UserCancelled => f.write_str("user cancelled the xdg-desktop-portal dialog"),
            Self::InvalidPipeWireNode => f.write_str("PipeWire node_id must be non-zero"),
        }
    }
}

impl std::error::Error for PortalError {}

/// Lifecycle state of an `xdg-desktop-portal` `ScreenCast` + `RemoteDesktop` session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaylandPortalSession {
    session_handle: String,
    source_type: PortalSourceType,
    restore_token: Option<String>,
    active_stream: Option<PipeWireStreamInfo>,
    remote_desktop_granted: bool,
}

impl WaylandPortalSession {
    /// Creates a new portal session after `CreateSession` returns `session_handle`.
    ///
    /// # Errors
    ///
    /// Returns [`PortalError::InvalidSessionHandle`] if `session_handle` is blank.
    pub fn open(
        session_handle: impl Into<String>,
        source_type: PortalSourceType,
        restore_token: Option<String>,
    ) -> Result<Self, PortalError> {
        let handle = session_handle.into();
        if handle.trim().is_empty() {
            return Err(PortalError::InvalidSessionHandle);
        }
        Ok(Self {
            session_handle: handle,
            source_type,
            restore_token,
            active_stream: None,
            remote_desktop_granted: false,
        })
    }

    /// Completes `Start` with the granted `PipeWire` stream and remote desktop flag.
    ///
    /// # Errors
    ///
    /// Returns [`PortalError::InvalidPipeWireNode`] if `stream.node_id == 0`.
    pub fn activate(
        &mut self,
        stream: PipeWireStreamInfo,
        remote_desktop_granted: bool,
    ) -> Result<(), PortalError> {
        if stream.node_id == 0 {
            return Err(PortalError::InvalidPipeWireNode);
        }
        if let Some(token) = &stream.restore_token {
            self.restore_token = Some(token.clone());
        }
        self.active_stream = Some(stream);
        self.remote_desktop_granted = remote_desktop_granted;
        Ok(())
    }

    /// Closes the portal session and drops the active `PipeWire` stream.
    pub fn close(&mut self) {
        self.active_stream = None;
        self.remote_desktop_granted = false;
    }

    /// Portal D-Bus object path handle.
    #[must_use]
    pub fn session_handle(&self) -> &str {
        &self.session_handle
    }

    /// Selected portal source type.
    #[must_use]
    pub const fn source_type(&self) -> PortalSourceType {
        self.source_type
    }

    /// Latest restore token persisted for future sessions.
    #[must_use]
    pub fn restore_token(&self) -> Option<&str> {
        self.restore_token.as_deref()
    }

    /// Active `PipeWire` stream descriptor, if started.
    #[must_use]
    pub const fn active_stream(&self) -> Option<&PipeWireStreamInfo> {
        self.active_stream.as_ref()
    }

    /// Whether `RemoteDesktop` input injection was granted by the compositor.
    #[must_use]
    pub const fn remote_desktop_granted(&self) -> bool {
        self.remote_desktop_granted
    }
}
