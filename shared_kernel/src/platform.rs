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
        resolve_xdg_data_directory(std::env::var_os("XDG_DATA_HOME"), std::env::var_os("HOME"))
    }
}

#[cfg(any(test, not(any(target_os = "windows", target_os = "macos"))))]
fn resolve_xdg_data_directory(
    xdg_data_home: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    xdg_data_home
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            home.filter(|value| !value.is_empty())
                .map(|home_dir| PathBuf::from(home_dir).join(".local").join("share"))
        })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;

    #[test]
    fn returns_a_plausible_directory() {
        // In CI HOME (or XDG_DATA_HOME) is set, so this is meaningful.
        if let Some(directory) = data_directory() {
            assert!(directory.is_absolute());
        }
    }

    #[test]
    fn xdg_resolution_ignores_empty_or_relative_overrides() {
        #[cfg(windows)]
        let (valid_xdg, valid_home) = (r"C:\xdg\data", r"C:\Users\alice");
        #[cfg(not(windows))]
        let (valid_xdg, valid_home) = ("/tmp/xdg-data", "/home/alice");

        let expected_fallback = PathBuf::from(valid_home).join(".local").join("share");
        assert_eq!(
            resolve_xdg_data_directory(Some(OsString::from("")), Some(OsString::from(valid_home))),
            Some(expected_fallback.clone())
        );
        assert_eq!(
            resolve_xdg_data_directory(
                Some(OsString::from("relative/data")),
                Some(OsString::from(valid_home))
            ),
            Some(expected_fallback)
        );
        assert_eq!(
            resolve_xdg_data_directory(
                Some(OsString::from(valid_xdg)),
                Some(OsString::from(valid_home))
            ),
            Some(PathBuf::from(valid_xdg))
        );
    }
}
