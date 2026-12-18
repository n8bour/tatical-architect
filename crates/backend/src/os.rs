//! Operating system integration: validated `https://` URL launcher and native file/folder dialogs.

use std::path::{Path, PathBuf};
use std::process::Command;
use thiserror::Error;

/// Typed errors returned by OS launcher helpers.
#[derive(Debug, Error)]
pub enum OsError {
    #[error("Invalid URL (only clean https:// links are allowed)")]
    InvalidUrl,
    #[error("{0}: not a file")]
    NotAFile(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

/// Validates that `url` is a safe `https://` link without whitespace, quotes, or control chars.
pub fn validate_https_url(url: &str) -> Result<(), OsError> {
    if !url.starts_with("https://")
        || url.len() <= "https://".len()
        || url.contains('"')
        || url.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(OsError::InvalidUrl);
    }
    Ok(())
}

/// Opens a validated `https://` URL in the default system browser.
pub fn open_url(url: &str) -> Result<(), OsError> {
    validate_https_url(url)?;
    #[cfg(windows)]
    let r = Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn();
    #[cfg(target_os = "macos")]
    let r = Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = Command::new("xdg-open").arg(url).spawn();
    r.map(|_| ()).map_err(OsError::Io)
}

/// Opens a local file with the system's default application (e.g. an `.html` in the browser).
pub fn open_path(path: &std::path::Path) -> Result<(), OsError> {
    if !path.is_file() {
        return Err(OsError::NotAFile(path.display().to_string()));
    }
    #[cfg(windows)]
    let r = Command::new("explorer").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let r = Command::new("open").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = Command::new("xdg-open").arg(path).spawn();
    r.map(|_| ()).map_err(OsError::Io)
}

/// Opens a native OS file picker dialog and returns the selected file path, if any.
pub fn pick_open_file(title: &str, filters: &[(&str, &[&str])]) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new().set_title(title);
    for (name, exts) in filters {
        dialog = dialog.add_filter(*name, exts);
    }
    dialog.pick_file()
}

/// Opens a native OS save-file dialog and returns the chosen path, if any.
pub fn pick_save_file(
    title: &str,
    default_name: &str,
    filters: &[(&str, &[&str])],
) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new()
        .set_title(title)
        .set_file_name(default_name);
    for (name, exts) in filters {
        dialog = dialog.add_filter(*name, exts);
    }
    dialog.save_file()
}

/// Opens a native OS folder picker dialog and returns the chosen directory path, if any.
pub fn pick_folder(title: &str) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).pick_folder()
}

/// Returns the first existing FM27 `schedules` directory (`.../Sports Interactive/Football Manager 27/schedules`),
/// checking `custom_save_dir` (and its parent) first when provided.
pub fn fm_schedules_dir_with(custom_save_dir: Option<&str>) -> Option<PathBuf> {
    crate::save::save_dirs(custom_save_dir)
        .into_iter()
        .filter_map(|games_dir| games_dir.parent().map(|fm| fm.join("schedules")))
        .find(|p| p.is_dir())
}

/// Returns the first existing FM27 `schedules` directory (`.../Sports Interactive/Football Manager 27/schedules`).
pub fn fm_schedules_dir() -> Option<PathBuf> {
    fm_schedules_dir_with(None)
}

/// Lists all `.fmf` schedule files in `dir` as `(stem_name, folder_with_slash, data1_ms)`,
/// sorted alphabetically (case-insensitive) by `stem_name`.
pub fn list_fmf_schedule_files(dir: &Path) -> Result<Vec<(String, String, i64)>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let canon = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let mut folder_with_slash = canon.to_string_lossy().replace('\\', "/");
    if let Some(stripped) = folder_with_slash.strip_prefix("//?/") {
        folder_with_slash = stripped.to_string();
    }
    if !folder_with_slash.ends_with('/') {
        folder_with_slash.push('/');
    }

    let mut files = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_fmf = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("fmf"));
        if !is_fmf {
            continue;
        }
        let stem_name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if stem_name.is_empty() {
            continue;
        }
        let modified = path
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or_else(|_| std::time::SystemTime::now());
        let unix_millis = modified
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let data1_ms = 62_135_596_800_000_i64 + unix_millis;
        files.push((stem_name, folder_with_slash.clone(), data1_ms));
    }
    files.sort_by(|a, b| {
        a.0.to_lowercase()
            .cmp(&b.0.to_lowercase())
            .then_with(|| a.0.cmp(&b.0))
    });
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_validation_allows_clean_https_and_rejects_unsafe() {
        assert!(validate_https_url("https://github.com/rhiever/fmsave").is_ok());
        assert!(validate_https_url("http://example.com").is_err());
        assert!(validate_https_url("file:///etc/passwd").is_err());
        assert!(validate_https_url("https://").is_err());
        assert!(validate_https_url("https://example.com/a b").is_err());
        assert!(validate_https_url("https://example.com/\"bad").is_err());
        assert!(validate_https_url("https://example.com/\nfoo").is_err());
    }

    #[test]
    fn list_fmf_schedule_files_filters_sorts_and_normalizes_paths() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("ta_fmf_scan_test_{}_{unique}", std::process::id()));
        let sub = root.join("nested.fmf");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(root.join("zeta.FMF"), b"z").unwrap();
        std::fs::write(root.join("Alpha Press.fmf"), b"a").unwrap();
        std::fs::write(root.join("notes.txt"), b"n").unwrap();

        let files = list_fmf_schedule_files(&root).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].0, "Alpha Press");
        assert_eq!(files[1].0, "zeta");
        for (_, folder, data1_ms) in &files {
            assert!(!folder.contains('\\'), "unexpected backslash: {folder}");
            assert!(!folder.starts_with("//?/"), "unexpected UNC prefix: {folder}");
            assert!(folder.ends_with('/'), "missing trailing slash: {folder}");
            // 2020-01-01 in .NET ms is ~63_713_433_600_000
            assert!(*data1_ms > 63_000_000_000_000, "unexpected data1_ms: {data1_ms}");
        }

        let _ = std::fs::remove_dir_all(&root);
    }
}
