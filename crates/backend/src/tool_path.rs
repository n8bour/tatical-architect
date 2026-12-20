//! `PATH` for spawned helper tools (`fmsave`, `py`, `uvx`).
//!
//! A GUI app inherits its launcher's environment, which can be stale or minimal: PowerToys Run
//! restarted by an updater passes only the machine `PATH`, and macOS Finder/Dock passes
//! `/usr/bin:/bin:/usr/sbin:/sbin`. The user's configured `PATH` (Windows registry, or the
//! login shell elsewhere) is appended to the inherited one.

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

/// Inherited `PATH` plus any entries of the user's configured `PATH` it is missing.
pub(crate) fn tool_path() -> OsString {
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    merge_paths(&inherited, &configured_path())
}

fn merge_paths(inherited: &OsStr, extra: &[OsString]) -> OsString {
    let mut dirs: Vec<PathBuf> = std::env::split_paths(inherited).collect();
    for dir in extra.iter().flat_map(std::env::split_paths) {
        if !dir.as_os_str().is_empty() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    std::env::join_paths(dirs).unwrap_or_else(|_| inherited.to_os_string())
}

/// Machine then user `Path` from the registry, read fresh on every call (microseconds), so a
/// tool installed while the app runs is found without a restart.
#[cfg(windows)]
fn configured_path() -> Vec<OsString> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    [
        (
            HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        ),
        (HKEY_CURRENT_USER, "Environment"),
    ]
    .into_iter()
    .filter_map(|(root, key)| registry_path(root, key))
    .collect()
}

#[cfg(windows)]
fn registry_path(root: windows_sys::Win32::System::Registry::HKEY, key: &str) -> Option<OsString> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_SZ};

    let wide = |s: &str| -> Vec<u16> { OsStr::new(s).encode_wide().chain([0]).collect() };
    let (key, value) = (wide(key), wide("Path"));
    let mut buf: Vec<u16> = vec![0; 4096];
    // ERROR_MORE_DATA can repeat if the value grows between calls; give up after a few tries.
    for _ in 0..4 {
        let mut bytes = u32::try_from(buf.len() * 2).ok()?;
        // RRF_RT_REG_SZ also accepts REG_EXPAND_SZ and expands it (`%USERPROFILE%\...`).
        let rc = unsafe {
            RegGetValueW(
                root,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        match rc {
            ERROR_SUCCESS => {
                // After expansion the reported size can exceed the string; stop at its NUL.
                let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                return Some(OsString::from_wide(&buf[..len]));
            }
            ERROR_MORE_DATA => buf.resize((bytes as usize).div_ceil(2), 0),
            _ => return None,
        }
    }
    None
}

/// `PATH` as the user's interactive login shell sets it, resolved once per process
/// (starting a shell costs up to a few hundred ms).
#[cfg(unix)]
fn configured_path() -> Vec<OsString> {
    static PATH: std::sync::LazyLock<Option<OsString>> = std::sync::LazyLock::new(login_shell_path);
    PATH.iter().cloned().collect()
}

#[cfg(unix)]
fn login_shell_path() -> Option<OsString> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    const MARKER: &str = "__TA_PATH__=";
    const TIMEOUT: Duration = Duration::from_secs(5);

    let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());
    // `-i` too: zsh and bash read `.zshrc` / `.bashrc` (where installers add PATH) only when interactive.
    // Delegate printing to `/bin/sh` so fish exports colon-separated `PATH` instead of a space-joined list.
    let mut child = Command::new(shell)
        .args([
            "-l",
            "-i",
            "-c",
            &format!("/bin/sh -c 'printf \"\\n{MARKER}%s\\n\" \"$PATH\"'"),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    // Drain stdout concurrently so verbose login profiles cannot deadlock on the OS pipe buffer.
    let reader = std::thread::spawn(move || {
        let mut out = String::new();
        let _ = stdout.read_to_string(&mut out);
        out
    });
    let deadline = Instant::now() + TIMEOUT;
    while child.try_wait().ok()?.is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = reader.join().ok()?;
    out.lines()
        .find_map(|l| l.strip_prefix(MARKER))
        .map(OsString::from)
}

#[cfg(test)]
mod tests {
    use super::merge_paths;
    use std::ffi::OsString;
    use std::path::PathBuf;

    fn joined(dirs: &[&str]) -> OsString {
        std::env::join_paths(dirs).unwrap()
    }

    /// Expanded `REG_EXPAND_SZ` values report a size past their NUL; a NUL in `PATH` makes every spawn fail.
    #[cfg(windows)]
    #[test]
    fn machine_registry_path_is_read_without_nul() {
        let path = super::configured_path()
            .into_iter()
            .next()
            .expect("machine Path");
        let lossy = path.to_string_lossy();
        assert!(!path.is_empty());
        assert!(!lossy.contains('\0'));
        assert!(
            !lossy.to_ascii_lowercase().contains("%systemroot%"),
            "unexpanded %SystemRoot%: {path:?}"
        );
    }

    #[test]
    fn merge_keeps_inherited_order_and_appends_only_missing_dirs() {
        let merged = merge_paths(&joined(&["/a", "/b"]), &[joined(&["/b", "", "/c"])]);
        let dirs: Vec<PathBuf> = std::env::split_paths(&merged).collect();
        assert_eq!(dirs, ["/a", "/b", "/c"].map(PathBuf::from));
    }
}
