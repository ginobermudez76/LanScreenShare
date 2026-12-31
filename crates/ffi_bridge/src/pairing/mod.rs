//! Viewer-side SAS pairing driven from Flutter (ADR-001 section 5.1).

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod service;
#[cfg(any(target_os = "android", target_os = "ios"))]
#[path = "unavailable.rs"]
mod service;

pub use service::PairingService;

/// Host the user asked to connect to.
#[derive(Clone, Copy, Debug)]
pub struct PairingTarget<'a> {
    /// IPv4/IPv6 address.
    pub ip: &'a str,
    /// Primary channel port.
    pub port: u16,
    /// Name shown in the device list.
    pub name: &'a str,
}

/// Why a host could not be paired. Displayed as a stable code that Flutter
/// translates, except for [`PairingFailure::Rejected`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairingFailure {
    /// This platform has no secure identity to pair with yet.
    Unavailable,
    /// The target address is not an IP literal.
    InvalidAddress,
    /// No TLS session could be opened with the host.
    HostUnreachable,
    /// The user revoked this host.
    HostRevoked,
    /// The host opened a session without proving its identity with a code.
    UnverifiedHost,
    /// The host answered something this version does not understand.
    IncompatibleHost,
    /// The host broke its commitment: someone may be intercepting the connection.
    Tampered,
    /// The host closed the connection.
    Interrupted,
    /// Nobody answered in time.
    TimedOut,
    /// There is no pairing waiting for confirmation.
    NotStarted,
    /// The host declined, with its own explanation.
    Rejected(String),
    /// The local identity or the known hosts could not be used.
    Local(String),
}

impl std::fmt::Display for PairingFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unavailable => "pairing_unavailable",
            Self::InvalidAddress => "pairing_invalid_address",
            Self::HostUnreachable => "pairing_host_unreachable",
            Self::HostRevoked => "pairing_host_revoked",
            Self::UnverifiedHost => "pairing_unverified_host",
            Self::IncompatibleHost => "pairing_incompatible_host",
            Self::Tampered => "pairing_tampered",
            Self::Interrupted => "pairing_interrupted",
            Self::TimedOut => "pairing_timed_out",
            Self::NotStarted => "pairing_not_started",
            Self::Rejected(message) | Self::Local(message) => message,
        })
    }
}

impl std::error::Error for PairingFailure {}
