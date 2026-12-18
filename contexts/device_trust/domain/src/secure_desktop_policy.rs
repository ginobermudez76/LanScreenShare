//! Secure desktop policy decision.
//!
//! Port of `LanScreenShare.Core.Security.SecureDesktopPolicySanitizer`.
//! Previous versions could disable `PromptOnSecureDesktop`; this module
//! decides whether the value must be restored to `1`.
//!
//! The Windows registry access is an adapter: the reference creates it
//! inline, while this port receives a [`PromptOnSecureDesktopStore`]. The
//! [`SecureDesktopPolicyCheckResult::NotApplicablePlatform`] value is kept so
//! the adapter can report it.

/// Registry path of the policy.
pub const POLICY_SUBKEY_PATH: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";
/// Name of the policy value.
pub const POLICY_VALUE_NAME: &str = "PromptOnSecureDesktop";

/// A registry value as read by the platform adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryValue {
    /// `REG_DWORD`.
    Int(i32),
    /// A 64-bit integer.
    Long(i64),
    /// An unsigned 32-bit integer.
    UInt(u32),
    /// A string (including `REG_SZ` numbers).
    Str(String),
    /// Any other registry type.
    Other,
}

/// Outcome of a restore attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecureDesktopPolicyCheckResult {
    /// The policy does not exist on this platform.
    NotApplicablePlatform,
    /// The value is already secure or absent.
    AlreadySecureOrDefault,
    /// The value was restored to `1`.
    RestoredToDefault,
    /// The registry could not be read or written.
    InsufficientPermissionsOrError,
}

/// Access to the policy value.
pub trait PromptOnSecureDesktopStore: Send + Sync {
    /// Reads the current value.
    ///
    /// # Errors
    ///
    /// Returns an I/O error when the registry cannot be read.
    fn read_value(&self) -> std::io::Result<Option<RegistryValue>>;

    /// Writes `PromptOnSecureDesktop = 1`.
    ///
    /// # Errors
    ///
    /// Returns an I/O error when the registry cannot be written.
    fn write_enabled(&self) -> std::io::Result<()>;
}

/// Whether the raw registry value means the secure desktop was disabled.
#[must_use]
pub fn should_restore_prompt_on_secure_desktop(raw_value: Option<&RegistryValue>) -> bool {
    match raw_value {
        Some(RegistryValue::Int(value)) => *value == 0,
        Some(RegistryValue::Long(value)) => *value == 0,
        Some(RegistryValue::UInt(value)) => *value == 0,
        Some(RegistryValue::Str(value)) => {
            value.trim().parse::<i32>().is_ok_and(|parsed| parsed == 0)
        }
        Some(RegistryValue::Other) | None => false,
    }
}

/// Restores the policy to `1` when it was disabled.
///
/// Without a store and outside Windows the result is
/// [`SecureDesktopPolicyCheckResult::NotApplicablePlatform`], like the
/// reference. On Windows the composition root must supply the registry
/// adapter; without it the result is
/// [`SecureDesktopPolicyCheckResult::InsufficientPermissionsOrError`].
#[must_use]
pub fn restore_if_disabled(
    store: Option<&dyn PromptOnSecureDesktopStore>,
) -> SecureDesktopPolicyCheckResult {
    if store.is_none() && !cfg!(windows) {
        return SecureDesktopPolicyCheckResult::NotApplicablePlatform;
    }
    let Some(store) = store else {
        return SecureDesktopPolicyCheckResult::InsufficientPermissionsOrError;
    };

    let Ok(current_value) = store.read_value() else {
        return SecureDesktopPolicyCheckResult::InsufficientPermissionsOrError;
    };
    if !should_restore_prompt_on_secure_desktop(current_value.as_ref()) {
        return SecureDesktopPolicyCheckResult::AlreadySecureOrDefault;
    }

    match store.write_enabled() {
        Ok(()) => SecureDesktopPolicyCheckResult::RestoredToDefault,
        Err(_) => SecureDesktopPolicyCheckResult::InsufficientPermissionsOrError,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct FakeStore {
        value: Option<RegistryValue>,
        write_fails: bool,
        writes: AtomicUsize,
    }

    impl FakeStore {
        fn with_value(value: Option<RegistryValue>) -> Self {
            Self {
                value,
                write_fails: false,
                writes: AtomicUsize::new(0),
            }
        }
    }

    impl PromptOnSecureDesktopStore for FakeStore {
        fn read_value(&self) -> std::io::Result<Option<RegistryValue>> {
            Ok(self.value.clone())
        }

        fn write_enabled(&self) -> std::io::Result<()> {
            self.writes.fetch_add(1, Ordering::SeqCst);
            if self.write_fails {
                return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
            }
            Ok(())
        }
    }

    #[test]
    fn restore_decision_matches_reference_cases() {
        assert!(should_restore_prompt_on_secure_desktop(Some(
            &RegistryValue::Int(0)
        )));
        assert!(!should_restore_prompt_on_secure_desktop(Some(
            &RegistryValue::Int(1)
        )));
        assert!(should_restore_prompt_on_secure_desktop(Some(
            &RegistryValue::Long(0)
        )));
        assert!(should_restore_prompt_on_secure_desktop(Some(
            &RegistryValue::UInt(0)
        )));
        assert!(should_restore_prompt_on_secure_desktop(Some(
            &RegistryValue::Str(" 0 ".to_owned())
        )));
        assert!(!should_restore_prompt_on_secure_desktop(Some(
            &RegistryValue::Str("1".to_owned())
        )));
        assert!(!should_restore_prompt_on_secure_desktop(Some(
            &RegistryValue::Str("abc".to_owned())
        )));
        assert!(!should_restore_prompt_on_secure_desktop(Some(
            &RegistryValue::Other
        )));
        assert!(!should_restore_prompt_on_secure_desktop(None));
    }

    #[test]
    fn disabled_policy_is_restored() {
        let store = FakeStore::with_value(Some(RegistryValue::Int(0)));
        assert_eq!(
            restore_if_disabled(Some(&store)),
            SecureDesktopPolicyCheckResult::RestoredToDefault
        );
        assert_eq!(store.writes.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn secure_policy_is_left_alone() {
        let store = FakeStore::with_value(Some(RegistryValue::Int(1)));
        assert_eq!(
            restore_if_disabled(Some(&store)),
            SecureDesktopPolicyCheckResult::AlreadySecureOrDefault
        );
        assert_eq!(store.writes.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn write_failure_is_reported() {
        let mut store = FakeStore::with_value(Some(RegistryValue::Int(0)));
        store.write_fails = true;
        assert_eq!(
            restore_if_disabled(Some(&store)),
            SecureDesktopPolicyCheckResult::InsufficientPermissionsOrError
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn without_store_outside_windows_is_not_applicable() {
        assert_eq!(
            restore_if_disabled(None),
            SecureDesktopPolicyCheckResult::NotApplicablePlatform
        );
    }
}
