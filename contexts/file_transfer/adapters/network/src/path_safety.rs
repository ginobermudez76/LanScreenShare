//! Strict path-traversal sanitization and unique destination resolution for
//! incoming file transfers.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum length allowed for a sanitized file name.
const MAX_FILE_NAME_LEN: usize = 200;

/// Sanitizes an untrusted remote file name so it can never escape the target
/// download directory on Windows, Linux, or macOS.
#[must_use]
pub fn sanitize_file_name(raw_name: &str) -> String {
    let basename = raw_name.rsplit(['/', '\\']).next().unwrap_or("").trim();

    let cleaned: String = basename
        .chars()
        .filter(|ch| !is_forbidden_filename_char(*ch))
        .take(MAX_FILE_NAME_LEN)
        .collect();

    let trimmed = cleaned.trim_matches([' ', '.']);
    if trimmed.is_empty() || is_windows_reserved_name(trimmed) {
        return fallback_file_name();
    }

    trimmed.to_owned()
}

/// Resolves a unique file path strictly inside `download_dir` for `raw_name`.
///
/// Creates `download_dir` if it does not exist yet and appends ` (1)`, ` (2)`,
/// ... when a file with the same name already exists.
///
/// # Errors
///
/// Returns an I/O error if `download_dir` cannot be created or if no unique
/// path can be chosen within a safe bound.
pub fn resolve_unique_destination_path(
    download_dir: &Path,
    raw_name: &str,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(download_dir)?;
    let safe_name = sanitize_file_name(raw_name);
    let candidate = download_dir.join(&safe_name);
    if !candidate.exists() {
        return Ok(candidate);
    }

    let (stem, extension) = split_stem_and_extension(&safe_name);
    for counter in 1_u32..=10_000 {
        let numbered = if extension.is_empty() {
            format!("{stem} ({counter})")
        } else {
            format!("{stem} ({counter}).{extension}")
        };
        let next_path = download_dir.join(numbered);
        if !next_path.exists() {
            return Ok(next_path);
        }
    }

    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not allocate a unique destination file name",
    ))
}

fn is_forbidden_filename_char(ch: char) -> bool {
    ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
}

fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn split_stem_and_extension(file_name: &str) -> (&str, &str) {
    match file_name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => (stem, ext),
        _ => (file_name, ""),
    }
}

fn fallback_file_name() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    format!("archivo_{secs}.bin")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn strips_unix_and_windows_path_traversal() {
        assert_eq!(sanitize_file_name("../../etc/passwd"), "passwd");
        assert_eq!(
            sanitize_file_name(r"..\..\Windows\System32\cmd.exe"),
            "cmd.exe"
        );
        assert_eq!(sanitize_file_name("C:\\secret\\report.pdf"), "report.pdf");
    }

    #[test]
    fn replaces_dot_only_and_reserved_names_with_fallback() {
        assert!(sanitize_file_name("..").starts_with("archivo_"));
        assert!(sanitize_file_name("   ").starts_with("archivo_"));
        assert!(sanitize_file_name("CON.txt").starts_with("archivo_"));
        assert!(sanitize_file_name("nul").starts_with("archivo_"));
    }

    #[test]
    fn resolves_unique_destination_inside_download_dir() {
        let base = std::env::temp_dir().join(format!(
            "lss_ft_path_test_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let first = resolve_unique_destination_path(&base, "../notes.txt").unwrap();
        assert_eq!(first.parent().unwrap(), base.as_path());
        assert_eq!(first.file_name().unwrap(), "notes.txt");
        std::fs::write(&first, b"a").unwrap();

        let second = resolve_unique_destination_path(&base, "notes.txt").unwrap();
        assert_eq!(second.file_name().unwrap(), "notes (1).txt");

        let _ = std::fs::remove_dir_all(&base);
    }
}
