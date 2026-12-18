//! Platform data directories.

use std::path::PathBuf;

/// Base directory for application data, matching .NET's
/// `Environment.SpecialFolder.LocalApplicationData` per platform.
///
/// - Windows: `%LOCALAPPDATA%`
/// - macOS: `~/Library/Application Support`
/// - Linux/others: `$XDG_DATA_HOME` or `~/.local/share`
#[must_use]
pub fn data_directory() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
        })
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|home| PathBuf::from(home).join(".local").join("share"))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_a_plausible_directory() {
        // In CI HOME (or XDG_DATA_HOME) is set, so this is meaningful.
        if let Some(directory) = data_directory() {
            assert!(directory.is_absolute());
        }
    }
}
