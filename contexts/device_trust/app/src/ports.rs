//! Ports implemented by adapters.
//!
//! The application layer only depends on these traits; each platform
//! provides its own implementations (DPAPI on Windows, Keychain on macOS,
//! keyring on Linux, in-memory or JSON files for tests and tooling).

use device_trust_domain::paired_device::PairedDevice;
use device_trust_domain::permissions::{DevicePermissions, EffectiveSessionPermissions};
use device_trust_domain::session::ActiveSession;
use shared_kernel::ids::{AttachmentTokenId, DeviceFingerprint, SessionId};

/// Storage of paired devices.
///
/// Mirrors `IPairedDeviceStore` from the reference implementation.
pub trait PairedDeviceStore: Send + Sync {
    /// Whether the device is known.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the backing store cannot be read.
    fn is_device_paired(&self, fingerprint: &DeviceFingerprint) -> Result<bool, StoreError>;

    /// Whether the device is known and revoked.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the backing store cannot be read.
    fn is_device_revoked(&self, fingerprint: &DeviceFingerprint) -> Result<bool, StoreError>;

    /// Looks a device up by its certificate fingerprint.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the backing store cannot be read.
    fn get_paired_device(
        &self,
        fingerprint: &DeviceFingerprint,
    ) -> Result<Option<PairedDevice>, StoreError>;

    /// Every paired device.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the backing store cannot be read.
    fn get_all_paired_devices(&self) -> Result<Vec<PairedDevice>, StoreError>;

    /// Inserts or replaces a device.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the backing store cannot be written.
    fn add_paired_device(&self, device: &PairedDevice) -> Result<(), StoreError>;

    /// Marks a device revoked.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the backing store cannot be written.
    fn revoke_device(&self, fingerprint: &DeviceFingerprint) -> Result<(), StoreError>;

    /// Clears the revoked flag of a device.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the backing store cannot be written.
    fn unrevoke_device(&self, fingerprint: &DeviceFingerprint) -> Result<(), StoreError>;

    /// Updates the last-seen timestamp (defaults to "now" at the adapter).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the backing store cannot be written.
    fn update_last_seen(
        &self,
        fingerprint: &DeviceFingerprint,
        seen_at_ms: Option<i64>,
    ) -> Result<(), StoreError>;

    /// Updates alias and permissions of a device.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the backing store cannot be written.
    fn update_device_settings(
        &self,
        fingerprint: &DeviceFingerprint,
        alias: Option<&str>,
        permissions: &DevicePermissions,
    ) -> Result<(), StoreError>;

    /// Removes a device.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the backing store cannot be written.
    fn remove_device(&self, fingerprint: &DeviceFingerprint) -> Result<(), StoreError>;

    /// Removes every paired device.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the backing store cannot be written.
    fn clear_all_devices(&self) -> Result<(), StoreError>;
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

/// Session operations needed by the device administration layer.
///
/// Implemented for [`crate::session_authority::SessionAuthority`]; tests can
/// use a lightweight fake.
pub trait SessionControl: Send + Sync {
    /// Active, non-expired sessions.
    fn active_sessions(&self) -> Vec<ActiveSession>;
    /// Session currently holding the remote-control lease.
    fn active_controller_session_id(&self) -> Option<SessionId>;
    /// Applies permissions to every session of a device.
    fn update_device_permissions(
        &self,
        fingerprint: &DeviceFingerprint,
        permissions: DevicePermissions,
    );
    /// Revokes the control lease of one session.
    fn revoke_control(&self, session_id: &SessionId);
    /// Terminates every session of a device.
    fn terminate_sessions_for_device(&self, fingerprint: &DeviceFingerprint);
    /// Terminates every session.
    fn terminate_all_sessions(&self);
}

/// Releases the inputs injected by the remote-control adapter.
pub trait InjectedInputReleaser: Send + Sync {
    /// Idempotently releases every injected key and mouse button.
    fn release_injected_inputs(&self);
}

/// Releaser used when no input adapter is wired.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopInputReleaser;

impl InjectedInputReleaser for NoopInputReleaser {
    fn release_injected_inputs(&self) {}
}

/// Identity material used for mTLS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityMaterial {
    /// DER-encoded leaf certificate.
    pub certificate_der: Vec<u8>,
    /// PKCS#8 DER private key.
    pub private_key_pkcs8_der: Vec<u8>,
}

/// Storage of the local mTLS identity.
///
/// Adapters: file-based on every platform, DPAPI on Windows, Keychain on
/// macOS, keyring on Linux.
pub trait IdentityKeyStorage: Send + Sync {
    /// Loads the identity, generating and persisting it on first use.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the identity cannot be read, created or
    /// written.
    fn get_or_create_identity(&self) -> Result<IdentityMaterial, StoreError>;

    /// Deletes the stored identity; the next call regenerates it.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the files cannot be removed.
    fn reset_identity(&self) -> Result<(), StoreError>;
}
