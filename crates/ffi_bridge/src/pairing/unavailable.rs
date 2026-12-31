//! Placeholder for the platforms whose identity store is not wired yet.

use std::path::Path;

use super::{PairingFailure, PairingTarget};
use crate::dto::{DevicePermissionsDto, PairingStepDto, TrustedDeviceDto};

/// Reports that pairing is unavailable on this platform.
#[derive(Debug)]
pub struct PairingService;

#[allow(clippy::unused_self, clippy::missing_errors_doc)]
impl PairingService {
    /// Mirrors the desktop constructor.
    #[must_use]
    pub fn new(_known_hosts_path: &Path) -> Self {
        Self
    }

    /// Always fails with [`PairingFailure::Unavailable`].
    pub fn begin(&self, _target: &PairingTarget<'_>) -> Result<PairingStepDto, PairingFailure> {
        Err(PairingFailure::Unavailable)
    }

    /// Always fails with [`PairingFailure::Unavailable`].
    pub fn confirm(&self) -> Result<TrustedDeviceDto, PairingFailure> {
        Err(PairingFailure::Unavailable)
    }

    /// There is never a pairing to cancel.
    pub fn cancel(&self) {}

    /// There are no known hosts.
    #[must_use]
    pub fn known_hosts(&self) -> Vec<TrustedDeviceDto> {
        Vec::new()
    }

    /// There are no known hosts to update.
    pub fn update_permissions(
        &self,
        _fingerprint: &str,
        _permissions: DevicePermissionsDto,
    ) -> Result<(), PairingFailure> {
        Ok(())
    }

    /// There are no known hosts to revoke.
    pub fn revoke(&self, _fingerprint: &str) -> Result<(), PairingFailure> {
        Ok(())
    }
}
