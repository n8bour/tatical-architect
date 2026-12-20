//! Scouting snapshots ("Changes since"): one slim reading per game date, kept per save in the
//! cache dir as `snapshots/<save hash>/<YYYY-MM-DD>.bin`. The payload is opaque here; `ta-core`
//! encodes and decodes it. The series is keyed by save path, so re-saving the file extends it.

use crate::save::{atomic_write, cache_temp_dir};
use std::fs;
use std::path::{Path, PathBuf};

/// Readings kept per save; the oldest dates are deleted first.
pub const SNAPSHOTS_KEPT: usize = 12;

fn normalized_save_key(save_path: &str) -> String {
    #[cfg(windows)]
    {
        save_path.trim().replace('\\', "/").to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        save_path.trim().to_string()
    }
}

fn series_dir(root: &Path, save_path: &str) -> PathBuf {
    let key = normalized_save_key(save_path);
    // FNV-1a: stable across runs and toolchains, unlike `DefaultHasher`.
    let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    root.join("snapshots").join(format!("{hash:016x}"))
}

/// `YYYY-MM-DD`: sorts chronologically and cannot escape the series dir.
fn is_date(s: &str) -> bool {
    s.len() == 10
        && s.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
}

fn file_for(dir: &Path, date: &str) -> PathBuf {
    dir.join(format!("{date}.bin"))
}

/// Dates with a stored, non-empty reading, newest first. Other files in the dir are ignored.
pub(crate) fn list_in(root: &Path, save_path: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir(series_dir(root, save_path)) else {
        return Vec::new();
    };
    let mut dates: Vec<String> = entries
        .flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.is_file() && m.len() > 0))
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let date = name.strip_suffix(".bin")?;
            is_date(date).then(|| date.to_string())
        })
        .collect();
    dates.sort_unstable_by(|a, b| b.cmp(a));
    dates
}

pub(crate) fn read_in(root: &Path, save_path: &str, date: &str) -> Option<Vec<u8>> {
    if !is_date(date) {
        return None;
    }
    fs::read(file_for(&series_dir(root, save_path), date)).ok()
}

/// Stores (or replaces) the reading of `date`, then drops all but the newest `SNAPSHOTS_KEPT`.
pub(crate) fn write_in(
    root: &Path,
    save_path: &str,
    date: &str,
    bytes: &[u8],
) -> Result<(), String> {
    if !is_date(date) {
        return Err(format!("invalid snapshot date: {date}"));
    }
    if bytes.is_empty() {
        return Err("empty snapshot payload".into());
    }
    let dir = series_dir(root, save_path);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    atomic_write(&file_for(&dir, date), "tmp", bytes)?;
    for old in list_in(root, save_path).iter().skip(SNAPSHOTS_KEPT) {
        let _ = fs::remove_file(file_for(&dir, old));
    }
    Ok(())
}

/// Stored reading dates of the save at `save_path`, newest first.
pub fn list_scout_snapshots(save_path: &str) -> Vec<String> {
    list_in(&cache_temp_dir(), save_path)
}

/// Raw payload of the reading of `date`, if stored.
pub fn read_scout_snapshot(save_path: &str, date: &str) -> Option<Vec<u8>> {
    read_in(&cache_temp_dir(), save_path, date)
}

/// Atomically stores the reading of `date` for the save at `save_path` (see `SNAPSHOTS_KEPT`).
pub fn write_scout_snapshot(save_path: &str, date: &str, bytes: &[u8]) -> Result<(), String> {
    write_in(&cache_temp_dir(), save_path, date, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "fm27_backend_snap_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn snapshots_roundtrip_replace_and_series_per_save() {
        let root = temp_root("roundtrip");
        assert!(list_in(&root, "a.fm").is_empty());

        write_in(&root, "a.fm", "2027-08-01", b"one").unwrap();
        write_in(&root, "a.fm", "2027-09-01", b"two").unwrap();
        write_in(&root, "a.fm", "2027-08-01", b"one-again").unwrap();
        write_in(&root, "b.fm", "2030-01-01", b"other save").unwrap();

        assert_eq!(list_in(&root, "a.fm"), ["2027-09-01", "2027-08-01"]);
        assert_eq!(read_in(&root, "a.fm", "2027-08-01").unwrap(), b"one-again");
        assert_eq!(read_in(&root, "a.fm", "2027-10-01"), None);
        assert_eq!(list_in(&root, "b.fm"), ["2030-01-01"]);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn snapshots_keep_only_the_newest_twelve() {
        let root = temp_root("retention");
        for month in 1..=12 {
            write_in(&root, "a.fm", &format!("2027-{month:02}-01"), b"x").unwrap();
        }
        write_in(&root, "a.fm", "2028-01-01", b"x").unwrap();
        write_in(&root, "a.fm", "2026-01-01", b"too old").unwrap();

        let dates = list_in(&root, "a.fm");
        assert_eq!(dates.len(), SNAPSHOTS_KEPT);
        assert_eq!(dates.first().unwrap(), "2028-01-01");
        assert_eq!(dates.last().unwrap(), "2027-02-01");
        assert_eq!(read_in(&root, "a.fm", "2026-01-01"), None);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn snapshots_ignore_junk_files_and_bad_dates() {
        let root = temp_root("junk");
        write_in(&root, "a.fm", "2027-08-01", b"ok").unwrap();
        let dir = series_dir(&root, "a.fm");
        fs::write(file_for(&dir, "2027-09-01"), b"").unwrap();
        fs::write(dir.join("notes.txt"), b"x").unwrap();
        fs::write(dir.join("2027-10-01.tmp"), b"x").unwrap();
        fs::create_dir(dir.join("2027-11-01.bin")).unwrap();

        assert_eq!(list_in(&root, "a.fm"), ["2027-08-01"]);
        assert!(write_in(&root, "a.fm", "../../escape", b"x").is_err());
        assert!(write_in(&root, "a.fm", "2027-8-1", b"x").is_err());
        assert!(write_in(&root, "a.fm", "2027-12-01", b"").is_err());
        assert_eq!(read_in(&root, "a.fm", "../../escape"), None);

        let _ = fs::remove_dir_all(&root);
    }
}
