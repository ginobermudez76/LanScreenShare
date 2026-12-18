//! Ports implemented by adapters.
//!
//! The application layer only depends on these traits; each platform
//! provides its own implementations (DPAPI on Windows, Keychain on macOS,
//! keyring on Linux, in-memory or JSON files for tests and tooling).

use device_trust_domain::paired_device::PairedDevice;
use device_trust_domain::permissions::EffectiveSessionPermissions;
use shared_kernel::ids::{AttachmentTokenId, DeviceFingerprint, SessionId};

/// Storage of paired devices.
pub trait PairedDeviceStore: Send + Sync {
    /// Looks a device up by its certificate fingerprint.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the backing store cannot be read.
    fn get_paired_device(
        &self,
        fingerprint: &DeviceFingerprint,
    ) -> Result<Option<PairedDevice>, StoreError>;
}

/// Error surfaced by a device store adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreError {
    message: String,
}

impl StoreError {
    /// Wraps an adapter-specific message.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// Human-readable detail.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for StoreError {}

/// Source of unpredictable identifiers.
///
/// Production implementations use the OS random generator; tests use a
/// deterministic counter.
pub trait TokenSource: Send + Sync {
    /// New session identifier.
    fn next_session_id(&self) -> SessionId;
    /// New channel token identifier.
    fn next_token_id(&self) -> AttachmentTokenId;
}

/// Permission snapshot attached to a change notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionPermissionsChanged {
    /// Session whose effective permissions changed.
    pub session_id: SessionId,
    /// Peer the session belongs to.
    pub peer_fingerprint: DeviceFingerprint,
    /// New effective permissions.
    pub permissions: EffectiveSessionPermissions,
}

/// Observer of session lifecycle events.
pub trait SessionObserver: Send + Sync {
    /// A session was terminated (explicitly or by expiration).
    fn session_terminated(&self, session_id: &SessionId);
    /// A session's effective permissions changed.
    fn permissions_changed(&self, event: &SessionPermissionsChanged);
}

/// Observer that ignores every event.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopObserver;

impl SessionObserver for NoopObserver {
    fn session_terminated(&self, _session_id: &SessionId) {}

    fn permissions_changed(&self, _event: &SessionPermissionsChanged) {}
}
