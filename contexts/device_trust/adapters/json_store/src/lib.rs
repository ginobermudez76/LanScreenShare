//! JSON file adapter for the paired device store.
//!
//! Reads and writes the same `trusted_devices.json` file as the .NET
//! implementation (`LanScreenShare.Core.Security.JsonPairedDeviceStore`), so
//! existing pairings survive the migration:
//!
//! - property names are `PascalCase` (`DeviceId`, `PublicKeyFingerprint`, ...);
//! - `DateTime` values are System.Text.Json ISO-8601 strings;
//! - permissions are embedded objects with a numeric `AccessMode`;
//! - writes are atomic (temp file + rename);
//! - a corrupt file is backed up as `<name>.corrupt.<yyyyMMddHHmmss>` and
//!   treated as empty instead of being silently overwritten.

mod dotnet_timestamp;
mod dto;
mod store;

pub use dotnet_timestamp::DotNetTimestamp;
pub use dto::{DevicePermissionsDto, PairedDeviceDto};
pub use store::{JsonPairedDeviceStore, default_file_path};
