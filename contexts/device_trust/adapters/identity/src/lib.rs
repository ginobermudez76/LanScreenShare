//! File-based mTLS identity storage.
//!
//! Port of `LanScreenShare.Core.Security.CrossPlatformIdentityKeyStorage`
//! and `IdentityCertificateFactory` for the cross-platform path:
//!
//! - generates an ECDSA P-256 self-signed identity certificate with both
//!   server and client auth EKUs;
//! - persists certificate and key as DER files with `0600` permissions
//!   (`0700` directory) on Unix;
//! - caches the loaded identity.
//!
//! Documented deviations:
//! - the reference wraps a PKCS#12 blob in AES-256-GCM with a master key kept
//!   next to it; this port stores the DER key directly, protected by the file
//!   permissions (the wrap adds no real secrecy when the key sits in the same
//!   directory). Importing legacy `.pfx.aes` files is pending;
//! - on Windows the DPAPI adapter is the secure option; this file adapter
//!   relies on NTFS ACLs of the user profile.
//! - subject key identifier extension is not emitted yet.

pub mod file_storage;

pub use file_storage::FileIdentityKeyStorage;
