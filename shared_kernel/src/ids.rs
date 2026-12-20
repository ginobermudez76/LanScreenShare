//! Strongly typed identifiers exchanged between contexts.
//!
//! These are newtypes over `String` so that a session id, a device
//! fingerprint or a peer name cannot be mixed up at compile time. They carry
//! no validation beyond emptiness checks; parsing and canonicalization belong
//! to the context that owns the format.

macro_rules! string_newtype {
    ($(#[$meta:meta])* $name:ident) => {
        string_newtype!(@define $(#[$meta])* $name, |value: &str| value.is_empty());
    };
    ($(#[$meta:meta])* $name:ident, blank) => {
        string_newtype!(@define $(#[$meta])* $name, |value: &str| value.trim().is_empty());
    };
    (@define $(#[$meta:meta])* $name:ident, $is_empty:expr) => {
        $(#[$meta])*
        #[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);

        impl $name {
            /// Creates the identifier from anything string-like.
            #[must_use]
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            /// Borrows the underlying string.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// Whether the identifier is considered empty.
            #[must_use]
            pub fn is_empty(&self) -> bool {
                let check: fn(&str) -> bool = $is_empty;
                check(&self.0)
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self::new(value)
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value)
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

string_newtype! {
    /// Identifier of an active session (GUID v4 in the reference implementation).
    SessionId
}

string_newtype! {
    /// SHA-256 fingerprint of a peer's X.509 certificate.
    DeviceFingerprint
}

string_newtype! {
    /// Friendly name of a device or peer on the LAN.
    DeviceName,
    blank
}

string_newtype! {
    /// Remote client address or endpoint.
    ClientIpAddress,
    blank
}

string_newtype! {
    /// Identifier of a channel attachment token.
    AttachmentTokenId,
    blank
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_id_is_empty_only_for_empty_strings() {
        assert!(SessionId::default().is_empty());
        assert!(!SessionId::new("abc").is_empty());
        // Mirrors string.IsNullOrEmpty in the reference implementation.
        assert!(!SessionId::new("   ").is_empty());
    }

    #[test]
    fn device_name_treats_whitespace_as_empty() {
        assert!(DeviceName::new("   ").is_empty());
        assert!(!DeviceName::new("Laptop").is_empty());
    }

    #[test]
    fn identifiers_round_trip_as_strings() {
        let id = DeviceFingerprint::new("SHA256:ABCD");
        assert_eq!(id.as_str(), "SHA256:ABCD");
        assert_eq!(id.to_string(), "SHA256:ABCD");
        assert_eq!(DeviceFingerprint::from("SHA256:ABCD"), id);
    }
}
