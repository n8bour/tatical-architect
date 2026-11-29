//! `fmb enumerate …`: discover instruction options through FM's own screen.
//!
//! The commands press the "previous"/"next" arrows of an instruction tile (SENDJ events) and read the label FM
//! shows afterwards from the plugin's channel log `bridge_seq.txt` (lines `SetData <id> "<text>"`). They
//! therefore need the plugin's `SEQ 1` + `DATAHOOK 1` switched on and the relevant FM panel open
//! (Team Instructions / the selected player's instructions).

use crate::ctx::Ctx;
use crate::error::{CliError, Result};
use crate::proto::{self, pi_press_record};
use clap::{Args, Subcommand};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use ta_core::live::FmbIds;

/// `NEXT` arrow of a player-instruction tile (its `PREV` twin is `FmbIds::TACTIC_PI_PREV` = this id + 1;
/// `FmbIds` only carries the previous arrow, the next arrow is only needed by these enumerations).
const PI_NEXT: i64 = 1_668_445_233;
/// Screen-scoped property (`READAT auto`) of `TeamTacticReference` that holds the player selected in FM's
/// instructions panel: a record with the slot (`FmbIds::KEY_SLOT`), `FmbIds::TACTIC_IP_ROLE` and
/// `FmbIds::PERSON_POS_BIT`. (`FmbIds::PROP_SELECTION` is a different property.)
const PROP_PI_SELECTION: i64 = 2_001_486_437;

/// Pause after the burst of "previous" presses that rewinds a tile to its first option.
const REWIND_SETTLE_MS: u64 = 450;
/// Pause after one team-instruction press before reading the screen.
const TI_PRESS_SETTLE_MS: u64 = 700;
/// Pause after one player-instruction press before reading the screen.
const PI_PRESS_SETTLE_MS: u64 = 450;
/// Pause after one `pi-raw` press.
const RAW_PRESS_SETTLE_MS: u64 = 700;
/// Presses that always suffice to reach either end of a tile.
const PRESSES_TO_END: usize = 7;
/// Number of presses `pi-raw` makes when not told otherwise.
const DEFAULT_RAW_PRESSES: usize = 6;
/// `pi-raw` output is cut to this many characters per press.
const RAW_LINE_MAX: usize = 300;

#[derive(Debug, Subcommand)]
pub enum EnumCmd {
    /// Team-instruction options: per instruction id rewind the tile, then step through it reading FM's label.
    ///
    /// WRITES to the game (presses the tile arrows; needs --yes). Needs the plugin's `SEQ 1` + `DATAHOOK 1`
    /// and FM's Team Instructions panel open (ids not on the visible tab print "(not on the visible tab)").
    /// Results are merged into `<temp dir>/ti_options.json` (or --out).
    Ti(TiArgs),
    /// Player-instruction categories of the player selected in FM, with the options of each category.
    ///
    /// WRITES to the game (presses the tile arrows; needs --yes). Needs the plugin's `SEQ 1` + `DATAHOOK 1`
    /// and the selected player's instructions panel open. Results are merged into `<temp dir>/pi_cats.json`
    /// (or --out) under the key "<position>:<ipRole>".
    Pi(PiArgs),
    /// Raw labels FM's screen sets after each press of one player-instruction category (debugging aid).
    ///
    /// WRITES to the game (presses the NEXT arrow; needs --yes). Needs the plugin's `SEQ 1` + `DATAHOOK 1`
    /// and the player's instructions panel open.
    PiRaw(PiRawArgs),
}

#[derive(Debug, Args)]
pub struct TiArgs {
    /// Instruction ids to enumerate (default 1..=30).
    #[arg(value_name = "ID")]
    ids: Vec<i64>,
    /// Merge the results into this JSON file instead of `<temp dir>/ti_options.json`.
    #[arg(long, value_name = "FILE")]
    out: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct PiArgs {
    /// Highest category id to enumerate (categories 0..=MAX_CAT).
    #[arg(value_name = "MAX_CAT", default_value_t = 14)]
    max_cat: i64,
    /// Slot of the player to enumerate instead of the one FM has selected.
    #[arg(long, value_name = "N")]
    slot: Option<i32>,
    /// Merge the results into this JSON file instead of `<temp dir>/pi_cats.json`.
    #[arg(long, value_name = "FILE")]
    out: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct PiRawArgs {
    /// Slot of the player.
    #[arg(value_name = "SLOT")]
    slot: i32,
    /// Instruction category id.
    #[arg(value_name = "CAT")]
    cat: i64,
    /// How many times to press NEXT.
    #[arg(value_name = "PRESSES", default_value_t = DEFAULT_RAW_PRESSES)]
    presses: usize,
}

pub fn run(ctx: &mut Ctx, cmd: EnumCmd) -> Result<()> {
    match cmd {
        EnumCmd::Ti(a) => ti(ctx, a),
        EnumCmd::Pi(a) => pi(ctx, a),
        EnumCmd::PiRaw(a) => pi_raw(ctx, a),
    }
}

// ---- the channel log ----

/// The plugin's `bridge_seq.txt`.
struct SeqLog {
    path: PathBuf,
}

impl SeqLog {
    /// Locates the log and checks that it exists (`SEQ 1` creates it).
    fn open() -> Result<Self> {
        let path = proto::seq_log_path()?;
        proto::file_size(&path).map_err(|e| {
            CliError(format!(
                "{e}\nthe enumeration reads FM's screen labels from this log: it needs the plugin's `SEQ 1` and \
                 `DATAHOOK 1` switched on (and the instructions panel open in FM)"
            ))
        })?;
        Ok(Self { path })
    }

    fn size(&self) -> Result<u64> {
        proto::file_size(&self.path)
    }

    /// Everything logged after byte position `pos`.
    fn since(&self, pos: u64) -> Result<String> {
        proto::read_from(&self.path, pos)
    }
}

// ---- log parsing (pure) ----

/// Characters JavaScript's `.` does not match.
fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `SetData <id> "<text>"` starting exactly at `rest` -> `(id, text)`; `text` is 2..=`max` UTF-16 units of
/// non-line-terminator characters and the line (minus one optional trailing `\r`) ends with the closing quote.
fn set_data_here(rest: &str, max: usize) -> Option<(&str, &str)> {
    let after = rest.strip_prefix("SetData ")?;
    let id_len = after.find(char::is_whitespace)?;
    if id_len == 0 {
        return None;
    }
    let (id, tail) = after.split_at(id_len);
    let body = tail.strip_prefix(" \"")?;
    let body = body.strip_suffix('\r').unwrap_or(body);
    let text = body.strip_suffix('"')?;
    let units = text.encode_utf16().count();
    if !(2..=max).contains(&units) || text.chars().any(is_line_terminator) {
        return None;
    }
    Some((id, text))
}

/// The first `SetData <id> "<text>"` of one log line (anywhere in it) -> `(id, text)`.
fn set_data_line(line: &str, max: usize) -> Option<(&str, &str)> {
    line.match_indices("SetData ")
        .find_map(|(i, _)| set_data_here(&line[i..], max))
}

/// Like [`set_data_line`] but the line must be `<token> SetData <id> "<text>"` (the token is the log timestamp).
fn set_data_stamped_line(line: &str, max: usize) -> Option<(&str, &str)> {
    let token_len = line.find(char::is_whitespace)?;
    if token_len == 0 {
        return None;
    }
    set_data_here(line[token_len..].strip_prefix(' ')?, max)
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Texts of a team-instruction screen that are not option labels.
fn ti_noise(t: &str) -> bool {
    ["True", "False", "This Season", "FM.UI."].iter().any(|p| t.starts_with(p))
        || t == "Custom"
        || all_digits(t)
        || t.starts_with('\u{1}')
}

/// Short status texts / button hints / icon names of the player-instruction screen.
fn pi_noise(t: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "True", "False", "This Season", "FM.UI.", "SI.", "Dpad", "RightStick", "LeftStick", "Submit", "tactic_icons",
    ];
    const EXACT: &[&str] = &["Tactics", "Overview", "Lst", "Loa", "FtT", "Inj", "Wnt", "Req", "Lng", "Unr"];
    PREFIXES.iter().any(|p| t.starts_with(p)) || EXACT.contains(&t) || all_digits(t)
}

/// `true` when a `<id>=<text>` string has a noise value after ANY `=` (status texts, numbers).
fn raw_noise(pair: &str) -> bool {
    const PREFIXES: &[&str] = &["True", "False", "This Season", "FM.UI", "SI."];
    const EXACT: &[&str] = &["Lst", "Loa", "FtT", "Inj", "Wnt", "Req", "Lng", "Unr"];
    pair.match_indices('=').any(|(i, _)| {
        let rest = &pair[i + 1..];
        PREFIXES.iter().any(|p| rest.starts_with(p)) || all_digits(rest) || EXACT.contains(&rest)
    })
}

/// The label FM's team-instruction tile showed after the position the chunk starts at: the last short text
/// that is not noise.
fn ti_label(chunk: &str) -> Option<String> {
    chunk
        .split('\n')
        .filter_map(|l| set_data_line(l, 40))
        .map(|(_, t)| t)
        .rfind(|t| !ti_noise(t))
        .map(String::from)
}

/// Option labels (in log order) a player-instruction press produced.
fn pi_labels(chunk: &str) -> Vec<&str> {
    chunk
        .split('\n')
        .filter_map(|l| set_data_line(l, 50))
        .map(|(_, t)| t)
        .filter(|t| !pi_noise(t))
        .collect()
}

/// Last label of a player-instruction press.
fn pi_label(chunk: &str) -> Option<String> {
    pi_labels(chunk).pop().map(String::from)
}

/// `pi-raw` line: the distinct `<id>=<text>` strings of the chunk joined with ` | `, cut to [`RAW_LINE_MAX`] chars.
fn raw_summary(chunk: &str) -> String {
    let mut seen = HashSet::new();
    let pairs: Vec<String> = chunk
        .split('\n')
        .filter_map(|l| set_data_stamped_line(l, 60))
        .map(|(id, t)| format!("{id}={t}"))
        .filter(|p| !raw_noise(p))
        .filter(|p| seen.insert(p.clone()))
        .collect();
    pairs.join(" | ").chars().take(RAW_LINE_MAX).collect()
}

// ---- result files ----

/// Integer-like keys ascending first, then the rest alphabetically (JS object key order).
fn key_order(a: &str, b: &str) -> std::cmp::Ordering {
    match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(x), Ok(y)) => x.cmp(&y),
        (Ok(_), Err(_)) => std::cmp::Ordering::Less,
        (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
        (Err(_), Err(_)) => a.cmp(b),
    }
}

/// Pretty JSON with a one-space indent (what `JSON.stringify(v, null, 1)` produced).
fn pretty(v: &Value, depth: usize, out: &mut String) {
    let pad = |d: usize| " ".repeat(d);
    match v {
        Value::Array(items) if !items.is_empty() => {
            out.push_str("[\n");
            for (i, item) in items.iter().enumerate() {
                out.push_str(&pad(depth + 1));
                pretty(item, depth + 1, out);
                out.push_str(if i + 1 < items.len() { ",\n" } else { "\n" });
            }
            out.push_str(&pad(depth));
            out.push(']');
        }
        Value::Object(map) if !map.is_empty() => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_by(|a, b| key_order(a, b));
            out.push_str("{\n");
            for (i, k) in keys.iter().enumerate() {
                out.push_str(&pad(depth + 1));
                out.push_str(&Value::String((*k).clone()).to_string());
                out.push_str(": ");
                pretty(&map[*k], depth + 1, out);
                out.push_str(if i + 1 < keys.len() { ",\n" } else { "\n" });
            }
            out.push_str(&pad(depth));
            out.push('}');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// Loads the JSON object in `path` (`{}` when the file does not exist).
fn load_object(path: &Path) -> Result<Map<String, Value>> {
    if !path.exists() {
        return Ok(Map::new());
    }
    let text = fs::read_to_string(path)?;
    match serde_json::from_str::<Value>(&text)? {
        Value::Object(m) => Ok(m),
        _ => Err(CliError(format!("{}: not a JSON object, refusing to overwrite it", path.display()))),
    }
}

/// Writes `map` pretty-printed to `path`.
fn store_object(path: &Path, map: Map<String, Value>) -> Result<()> {
    let mut out = String::new();
    pretty(&Value::Object(map), 0, &mut out);
    fs::write(path, out)?;
    Ok(())
}

fn default_out(name: &str) -> PathBuf {
    std::env::temp_dir().join(name)
}

// ---- ti ----

fn press_ti(ctx: &mut Ctx, ev: i64, pairs: &str, id: i64) -> Result<()> {
    ctx.fmb
        .send(ev, "TeamTacticReference", pairs, &json!(["SI.Core.DynamicNumber", id.to_string()]))?;
    Ok(())
}

/// One team-instruction tile -> its options in screen order, `None` when the tile is not on the visible tab.
fn enumerate_ti(ctx: &mut Ctx, log: &SeqLog, pairs: &str, id: i64) -> Result<Option<Vec<String>>> {
    for _ in 0..PRESSES_TO_END {
        press_ti(ctx, FmbIds::TACTIC_TI_PREV, pairs, id)?;
    }
    ctx.sleep_ms(REWIND_SETTLE_MS);
    press_ti(ctx, FmbIds::TACTIC_TI_NEXT, pairs, id)?;
    ctx.sleep_ms(TI_PRESS_SETTLE_MS);
    let pos = log.size()?;
    press_ti(ctx, FmbIds::TACTIC_TI_PREV, pairs, id)?;
    ctx.sleep_ms(TI_PRESS_SETTLE_MS);
    let Some(first) = ti_label(&log.since(pos)?) else {
        return Ok(None);
    };
    let mut opts = vec![first];
    for _ in 0..PRESSES_TO_END {
        let pos = log.size()?;
        press_ti(ctx, FmbIds::TACTIC_TI_NEXT, pairs, id)?;
        ctx.sleep_ms(TI_PRESS_SETTLE_MS);
        match ti_label(&log.since(pos)?) {
            Some(l) if opts.last() != Some(&l) => opts.push(l),
            _ => break,
        }
    }
    Ok(Some(opts))
}

fn ti(ctx: &mut Ctx, args: TiArgs) -> Result<()> {
    ctx.require_yes("press team-instruction tiles to enumerate their options")?;
    let log = SeqLog::open()?;
    let c = ctx.context()?;
    let pairs = FmbIds::tactic_pairs(c);
    let ids = if args.ids.is_empty() { (1..=30).collect() } else { args.ids };
    let mut found = Map::new();
    for id in ids {
        match enumerate_ti(ctx, &log, &pairs, id)? {
            None => println!("{id:>2} (not on the visible tab)"),
            Some(opts) => {
                println!("{id:>2} {}", opts.join(" | "));
                found.insert(id.to_string(), json!(opts));
            }
        }
    }
    let file = args.out.unwrap_or_else(|| default_out("ti_options.json"));
    let mut all = load_object(&file)?;
    all.extend(found);
    store_object(&file, all)
}

// ---- pi ----

/// Value of the `[key, type, value]` entry `key` of an `entries` record, rendered as text.
fn entry_text(rec: &Value, key: i64) -> Option<String> {
    let entry = rec
        .get("entries")?
        .as_array()?
        .iter()
        .find(|e| e.get(0).and_then(Value::as_i64) == Some(key))?;
    match entry.get(2)? {
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

fn press_pi(ctx: &mut Ctx, ev: i64, pairs: &str, slot: i32, cat: i64) -> Result<()> {
    ctx.fmb
        .send(ev, "TeamTacticReference", pairs, &pi_press_record(slot, cat, true))?;
    Ok(())
}

/// Options of one player-instruction category (empty when it does not apply to the player).
fn enumerate_pi_cat(ctx: &mut Ctx, log: &SeqLog, pairs: &str, slot: i32, cat: i64) -> Result<Vec<String>> {
    let mut last = None;
    for _ in 0..PRESSES_TO_END {
        let p0 = log.size()?;
        press_pi(ctx, FmbIds::TACTIC_PI_PREV, pairs, slot, cat)?;
        ctx.sleep_ms(PI_PRESS_SETTLE_MS);
        if let Some(l) = pi_label(&log.since(p0)?) {
            last = Some(l);
        }
    }
    let mut seq: Vec<String> = last.into_iter().collect();
    for _ in 0..PRESSES_TO_END {
        let p0 = log.size()?;
        press_pi(ctx, PI_NEXT, pairs, slot, cat)?;
        ctx.sleep_ms(PI_PRESS_SETTLE_MS);
        if let Some(l) = pi_label(&log.since(p0)?) {
            if seq.last() != Some(&l) {
                seq.push(l);
            }
        }
    }
    Ok(seq)
}

fn pi(ctx: &mut Ctx, args: PiArgs) -> Result<()> {
    ctx.require_yes("press player-instruction tiles to enumerate their options")?;
    let log = SeqLog::open()?;
    let c = ctx.context()?;
    let pairs = FmbIds::tactic_pairs(c);
    let sel = ctx
        .fmb
        .read_at(&[("TeamTacticReference", &pairs, PROP_PI_SELECTION)], Some("auto"))?
        .into_iter()
        .next()
        .flatten()
        .ok_or("could not read the selected player (open a player's instructions panel in FM and select him)")?;
    let slot_text = match args.slot {
        Some(s) => s.to_string(),
        None => entry_text(&sel, FmbIds::KEY_SLOT)
            .ok_or("the selection has no slot: select a player in FM's instructions panel or pass --slot")?,
    };
    let slot: i32 = slot_text
        .parse()
        .map_err(|_| CliError(format!("slot {slot_text:?} is not a number")))?;
    let role = entry_text(&sel, FmbIds::TACTIC_IP_ROLE).unwrap_or_else(|| "undefined".into());
    let position = entry_text(&sel, FmbIds::PERSON_POS_BIT).unwrap_or_else(|| "undefined".into());
    println!("slot {slot} position {position} role {role}");
    let mut cats = Map::new();
    for cat in 0..=args.max_cat {
        let seq = enumerate_pi_cat(ctx, &log, &pairs, slot, cat)?;
        if seq.is_empty() {
            println!("{cat:>2} (not for this player)");
        } else {
            println!("{cat:>2} {}", seq.join(" | "));
            cats.insert(cat.to_string(), json!(seq));
        }
    }
    let file = args.out.unwrap_or_else(|| default_out("pi_cats.json"));
    let mut all = load_object(&file)?;
    all.insert(format!("{position}:{role}"), Value::Object(cats));
    store_object(&file, all)
}

// ---- pi-raw ----

fn pi_raw(ctx: &mut Ctx, args: PiRawArgs) -> Result<()> {
    ctx.require_yes("press a player-instruction tile and dump the raw screen texts")?;
    let log = SeqLog::open()?;
    let c = ctx.context()?;
    let pairs = FmbIds::tactic_pairs(c);
    for i in 1..=args.presses {
        let p0 = log.size()?;
        press_pi(ctx, PI_NEXT, &pairs, args.slot, args.cat)?;
        ctx.sleep_ms(RAW_PRESS_SETTLE_MS);
        println!("press {i}: {}", raw_summary(&log.since(p0)?));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Debug, Parser)]
    struct W {
        #[command(subcommand)]
        c: EnumCmd,
    }

    fn parse(args: &[&str]) -> EnumCmd {
        let mut v = vec!["w"];
        v.extend_from_slice(args);
        W::try_parse_from(v).unwrap().c
    }

    #[test]
    fn ti_args() {
        match parse(&["ti"]) {
            EnumCmd::Ti(a) => assert!(a.ids.is_empty() && a.out.is_none()),
            o => panic!("{o:?}"),
        }
        match parse(&["ti", "3", "12", "--out", "x.json"]) {
            EnumCmd::Ti(a) => {
                assert_eq!(a.ids, [3, 12]);
                assert_eq!(a.out, Some(PathBuf::from("x.json")));
            }
            o => panic!("{o:?}"),
        }
        assert!(W::try_parse_from(["w", "ti", "abc"]).is_err());
    }

    #[test]
    fn pi_args() {
        match parse(&["pi"]) {
            EnumCmd::Pi(a) => assert_eq!((a.max_cat, a.slot), (14, None)),
            o => panic!("{o:?}"),
        }
        match parse(&["pi", "5", "--slot", "9"]) {
            EnumCmd::Pi(a) => assert_eq!((a.max_cat, a.slot), (5, Some(9))),
            o => panic!("{o:?}"),
        }
        assert!(W::try_parse_from(["w", "pi", "--slot", "x"]).is_err());
    }

    #[test]
    fn pi_raw_args() {
        match parse(&["pi-raw", "3", "7"]) {
            EnumCmd::PiRaw(a) => assert_eq!((a.slot, a.cat, a.presses), (3, 7, 6)),
            o => panic!("{o:?}"),
        }
        match parse(&["pi-raw", "3", "7", "2"]) {
            EnumCmd::PiRaw(a) => assert_eq!(a.presses, 2),
            o => panic!("{o:?}"),
        }
        assert!(W::try_parse_from(["w", "pi-raw", "3"]).is_err());
    }

    #[test]
    fn set_data_line_matches_anywhere_and_respects_length() {
        assert_eq!(set_data_line("12:00 SetData 77 \"Low\"", 40), Some(("77", "Low")));
        assert_eq!(set_data_line("SetData 77 \"Low\"\r", 40), Some(("77", "Low")));
        assert_eq!(set_data_line("SetData 77 \"A\"", 40), None, "min length 2");
        assert_eq!(set_data_line("SetData 77 \"AB\"", 40), Some(("77", "AB")));
        let long = format!("SetData 1 \"{}\"", "x".repeat(41));
        assert_eq!(set_data_line(&long, 40), None);
        let ok = format!("SetData 1 \"{}\"", "x".repeat(40));
        assert!(set_data_line(&ok, 40).is_some());
        // not at line end / no quotes / no id
        assert_eq!(set_data_line("SetData 77 \"Low\" trailing", 40), None);
        assert_eq!(set_data_line("SetData 77 Low", 40), None);
        assert_eq!(set_data_line("SetData  \"Low\"", 40), None);
        // quotes inside the text are part of it
        assert_eq!(set_data_line("SetData 5 \"say \"hi\"\"", 40), Some(("5", "say \"hi\"")));
        // an earlier SetData word that does not parse does not hide a later one
        assert_eq!(set_data_line("SetData x SetData 9 \"Fast\"", 40), Some(("9", "Fast")));
    }

    #[test]
    fn stamped_line_needs_a_leading_token() {
        assert_eq!(set_data_stamped_line("12:00:01 SetData 77 \"Mark Tight\"", 60), Some(("77", "Mark Tight")));
        assert_eq!(set_data_stamped_line("SetData 77 \"Mark Tight\"", 60), None);
        assert_eq!(set_data_stamped_line(" 12:00 SetData 77 \"Mark Tight\"", 60), None);
        assert_eq!(set_data_stamped_line("a b SetData 77 \"Mark Tight\"", 60), None);
    }

    #[test]
    fn ti_label_takes_last_non_noise_text() {
        let chunk = "t SetData 1 \"Low\"\nt SetData 2 \"Standard\"\nt SetData 3 \"True\"\nt SetData 4 \"42\"\n";
        assert_eq!(ti_label(chunk).as_deref(), Some("Standard"));
        assert_eq!(ti_label("t SetData 3 \"True\"\nt SetData 4 \"Custom\"\n"), None);
        assert_eq!(ti_label(""), None);
    }

    #[test]
    fn ti_noise_filters() {
        for noise in ["True", "False", "This Season", "FM.UI.Thing", "Custom", "123", "\u{1}marker", "Truely"] {
            assert!(ti_noise(noise), "{noise}");
        }
        for ok in ["Customised", "Low", "Mixed", "1 2", "Very Narrow", "SI.Core"] {
            assert!(!ti_noise(ok), "{ok}");
        }
    }

    #[test]
    fn pi_noise_filters() {
        for noise in [
            "True", "False", "This Season", "FM.UI.X", "SI.Core", "12", "Dpad Left", "RightStick", "LeftStick", "Submit",
            "Tactics", "Overview", "Lst", "Loa", "FtT", "Inj", "Wnt", "Req", "Lng", "Unr", "tactic_icons_1",
        ] {
            assert!(pi_noise(noise), "{noise}");
        }
        for ok in ["Tactics Board", "Lstx", "Overviews", "Always", "Run Wide", "Custom"] {
            assert!(!pi_noise(ok), "{ok}");
        }
    }

    #[test]
    fn pi_labels_use_the_wider_limit() {
        let wide = "x".repeat(50);
        let chunk = format!("SetData 1 \"{wide}\"\nSetData 2 \"Overview\"\nSetData 3 \"Hold Position\"\n");
        assert_eq!(pi_labels(&chunk), [wide.as_str(), "Hold Position"]);
        assert_eq!(pi_label(&chunk).as_deref(), Some("Hold Position"));
        assert_eq!(pi_label("SetData 1 \"Lst\"\n"), None);
    }

    #[test]
    fn raw_noise_looks_after_every_equals() {
        for noise in ["5=True", "5=False", "5=This Season", "5=FM.UI.X", "5=SI.Core", "5=123", "5=Lst", "5=Unr", "a=b=7"] {
            assert!(raw_noise(noise), "{noise}");
        }
        for ok in ["5=Mark Tight", "5=Lstx", "5=12 days", "5=Overview"] {
            assert!(!raw_noise(ok), "{ok}");
        }
    }

    #[test]
    fn raw_summary_dedupes_filters_and_cuts() {
        let chunk = "t SetData 7 \"Hello\"\nt SetData 8 \"True\"\nt SetData 7 \"Hello\"\nt SetData 9 \"World\"\nSetData 3 \"Plain\"\n";
        assert_eq!(raw_summary(chunk), "7=Hello | 9=World");
        assert_eq!(raw_summary(""), "");
        let many: String = (0..100).map(|i| format!("t SetData {i}0 \"text{i}\"\n")).collect();
        assert_eq!(raw_summary(&many).chars().count(), RAW_LINE_MAX);
    }

    #[test]
    fn js_dot_excludes_line_terminators() {
        assert_eq!(set_data_line("SetData 1 \"a\u{2028}b\"", 40), None);
        assert_eq!(set_data_line("SetData 1 \"a\rb\"", 40), None);
        // 20 astral characters are 40 UTF-16 units
        let s = format!("SetData 1 \"{}\"", "\u{1F600}".repeat(20));
        assert!(set_data_line(&s, 40).is_some());
        let s = format!("SetData 1 \"{}\"", "\u{1F600}".repeat(21));
        assert!(set_data_line(&s, 40).is_none());
    }

    #[test]
    fn entry_text_reads_entries_records() {
        let rec = json!({"type":"t","entries":[[1,"SI.Core.DynamicNumber","5"],[2,"x",7]]});
        assert_eq!(entry_text(&rec, 1).as_deref(), Some("5"));
        assert_eq!(entry_text(&rec, 2).as_deref(), Some("7"));
        assert_eq!(entry_text(&rec, 3), None);
        assert_eq!(entry_text(&json!(null), 1), None);
    }

    #[test]
    fn pretty_matches_json_stringify_indent_one() {
        let v = json!({"10": ["a", "b"], "2": [], "x": {}, "9": {"k": ["v"]}});
        let mut out = String::new();
        pretty(&v, 0, &mut out);
        assert_eq!(
            out,
            "{\n \"2\": [],\n \"9\": {\n  \"k\": [\n   \"v\"\n  ]\n },\n \"10\": [\n  \"a\",\n  \"b\"\n ],\n \"x\": {}\n}"
        );
    }

    #[test]
    fn load_and_store_merge() {
        let dir = std::env::temp_dir().join(format!("fmb_enum_unit_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("m.json");
        let _ = fs::remove_file(&f);
        assert!(load_object(&f).unwrap().is_empty());
        let mut m = Map::new();
        m.insert("1".into(), json!(["a"]));
        store_object(&f, m).unwrap();
        let mut all = load_object(&f).unwrap();
        all.insert("2".into(), json!(["b"]));
        store_object(&f, all).unwrap();
        let back: Value = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(back, json!({"1": ["a"], "2": ["b"]}));
        fs::write(&f, "[1]").unwrap();
        assert!(load_object(&f).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
