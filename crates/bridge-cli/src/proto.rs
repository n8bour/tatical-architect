//! Raw protocol helpers for what `FmbClient` does not expose: reply decoding, the `bridge_seq.txt` log,
//! compact value printing. FM ids always come from `FmbIds`; record builders come from
//! `ta_core::live::fmbridge` (`dyn_num`, `dyn_ref`, `core_record`, ...).

use crate::ctx::Ctx;
use crate::error::{CliError, Result};
use serde_json::Value;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub use ta_core::live::fmbridge::{
    core_record, dyn_bool, dyn_entry, dyn_num, dyn_ref, dyn_str, move_record, person_ref,
    pi_press_record, pi_revert_record, set_role_record,
};

/// Default timeout of one protocol call (same as `FmbClient::DEFAULT_TIMEOUT_MS`).
pub const DEFAULT_TIMEOUT_MS: u64 = 15_000;
/// Timeout of big batched reads (`FmbClient::READ_TIMEOUT_MS`).
pub const READ_TIMEOUT_MS: u64 = 20_000;

/// Strips the `OK ` prefix of a reply (`"OK x"` -> `"x"`, `"OK"` -> `""`); other replies are returned unchanged.
pub fn payload(reply: &str) -> &str {
    match reply.strip_prefix("OK") {
        Some(rest) => rest.strip_prefix(' ').unwrap_or(rest),
        None => reply,
    }
}

/// Errors when the reply is not `OK…` (e.g. `ERR …`), otherwise returns the payload.
pub fn expect_ok(reply: &str) -> Result<&str> {
    if reply.starts_with("OK") {
        Ok(payload(reply))
    } else if reply.is_empty() {
        Err(CliError("bridge sent no reply".into()))
    } else {
        Err(CliError(format!("bridge rejected command: {reply}")))
    }
}

/// Control characters (FM text carries `\u0001`/`\u0002` markers) -> spaces, so the text is valid JSON.
pub fn clean(s: &str) -> String {
    s.chars().map(|c| if (c as u32) <= 0x1f { ' ' } else { c }).collect()
}

/// Parses one reply record as JSON after `clean`.
pub fn parse_json(s: &str) -> Option<Value> {
    serde_json::from_str(&clean(s)).ok()
}

/// Splits a multi-value payload on the record separator `\u001e`.
pub fn records(payload: &str) -> Vec<&str> {
    payload.split('\x1e').collect()
}

/// Raw (un-parsed) batched `READ`/`READAT` of `(ref type, pairs, prop)` tuples: one payload record per request.
/// `at`: `Some("auto")` for screen-scoped properties. Not chunked: keep batches <= 60.
pub fn read_raw(
    ctx: &mut Ctx,
    reqs: &[(&str, &str, i64)],
    at: Option<&str>,
    timeout_ms: u64,
) -> Result<Vec<String>> {
    let verb = match at {
        Some(a) => format!("READAT {a} "),
        None => "READ ".to_string(),
    };
    let body = reqs
        .iter()
        .map(|(ty, pairs, prop)| format!("FM.UI.{ty}|{pairs}|{prop}"))
        .collect::<Vec<_>>()
        .join(";;");
    let reply = ctx.call(&format!("{verb}{body}"), timeout_ms)?;
    Ok(records(expect_ok(&reply)?).into_iter().map(String::from).collect())
}

/// Compact one-line rendering of an FM value (lists, `entries` records, `pairs` references) for dumps.
/// `list_limit`: `Some(n)` prints `[len: a, b, c, …]` (first n items), `None` prints every item.
pub fn short(v: &Value, list_limit: Option<usize>) -> String {
    match v {
        Value::Array(items) => {
            // `[type, payload]` items carry the value in slot 1
            let inner = |x: &Value| short(x.get(1).unwrap_or(x), list_limit);
            match list_limit {
                Some(n) => {
                    let head: Vec<String> = items.iter().take(n).map(inner).collect();
                    let more = if items.len() > n { ", …" } else { "" };
                    format!("[{}: {}{more}]", items.len(), head.join(", "))
                }
                None => format!("[{}]", items.iter().map(inner).collect::<Vec<_>>().join(", ")),
            }
        }
        Value::Object(o) => {
            if let Some(entries) = o.get("entries").and_then(Value::as_array) {
                let parts: Vec<String> = entries
                    .iter()
                    .map(|e| {
                        let key = e.get(0).map(plain).unwrap_or_default();
                        format!("{key}:{}", short(e.get(2).unwrap_or(&Value::Null), list_limit))
                    })
                    .collect();
                format!("{{{}}}", parts.join(", "))
            } else if let Some(pairs) = o.get("pairs").and_then(Value::as_array) {
                let last = pairs.last().and_then(|p| p.get(1)).map(plain).unwrap_or_default();
                format!("ref{last}")
            } else {
                v.to_string()
            }
        }
        Value::String(s) => format!("{:?}", text(s)),
        other => other.to_string(),
    }
}

fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Display text of an FM string: the part after the last `\u0002`, `\u0001` markers removed.
pub fn text(s: &str) -> String {
    s.rsplit('\u{2}').next().unwrap_or(s).replace('\u{1}', "")
}

/// `%APPDATA%\FM27TacticalBible` (the plugin's data folder).
pub fn plugin_data_dir() -> Result<PathBuf> {
    let appdata = std::env::var_os("APPDATA")
        .ok_or_else(|| CliError("APPDATA is not set: cannot locate the plugin's FM27TacticalBible folder".into()))?;
    Ok(PathBuf::from(appdata).join("FM27TacticalBible"))
}

/// The plugin's channel log (`SEQ 1`), `bridge_seq.txt`; `FMB_SEQ_LOG` overrides the path.
pub fn seq_log_path() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("FMB_SEQ_LOG") {
        return Ok(PathBuf::from(p));
    }
    Ok(plugin_data_dir()?.join("bridge_seq.txt"))
}

/// Current size of the log file (position to read new lines from later).
pub fn file_size(path: &Path) -> Result<u64> {
    fs::metadata(path)
        .map(|m| m.len())
        .map_err(|e| CliError(format!("{}: {e} (is `SEQ 1` on?)", path.display())))
}

/// Everything appended to the file after byte `pos` (lossy UTF-8).
pub fn read_from(path: &Path, pos: u64) -> Result<String> {
    let mut f = fs::File::open(path).map_err(|e| CliError(format!("{}: {e}", path.display())))?;
    f.seek(SeekFrom::Start(pos))?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Verbs of the line protocol that change the running game; they need `--yes` (see `Ctx::require_yes`).
pub const WRITE_VERBS: &[&str] = &["SENDJ", "WRITE", "WRITEUI", "SETDATA"];

/// `true` when the protocol line starts with a game-writing verb (case-insensitive).
pub fn is_write_cmd(line: &str) -> bool {
    let verb = line.split_whitespace().next().unwrap_or("");
    WRITE_VERBS.iter().any(|w| verb.eq_ignore_ascii_case(w))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn payload_strips_ok() {
        assert_eq!(payload("OK abc"), "abc");
        assert_eq!(payload("OK"), "");
        assert_eq!(payload("PONG ready"), "PONG ready");
        assert!(expect_ok("ERR nope").is_err());
        assert_eq!(expect_ok("OK 1").unwrap(), "1");
    }

    #[test]
    fn parse_json_tolerates_control_chars() {
        let v = parse_json("\"\u{2}abc\u{1}\"").unwrap();
        assert_eq!(v, json!(" abc "));
        assert_eq!(text("\u{1}x\u{2}\u{1}name\u{1}"), "name");
    }

    #[test]
    fn write_verbs_detected() {
        assert!(is_write_cmd("SENDJ 1 FM.UI.X - null"));
        assert!(is_write_cmd("write FM.UI.X|a|1 1"));
        assert!(is_write_cmd("WRITEUI a"));
        assert!(is_write_cmd("SETDATA 1:2 []"));
        assert!(!is_write_cmd("READ FM.UI.X|a|1"));
        assert!(!is_write_cmd("PING"));
        assert!(!is_write_cmd(""));
    }

    #[test]
    fn short_renders_entries_and_refs() {
        let v = json!({"type":"T","entries":[[7,"SI.Core.DynamicNumber","3"],[8,"X",{"type":"R","pairs":[[1,2],[3,99]]}]]});
        assert_eq!(short(&v, None), "{7:\"3\", 8:ref99}");
        let l = json!([["T", 1], ["T", 2], ["T", 3], ["T", 4]]);
        assert_eq!(short(&l, Some(2)), "[4: 1, 2, …]");
        assert_eq!(short(&l, None), "[1, 2, 3, 4]");
    }
}
