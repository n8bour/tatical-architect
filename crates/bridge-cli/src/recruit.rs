//! Recruitment: FM's person search, recruitment focuses (scout assignments), the shortlist/focus
//! end-to-end run and the next-fixture property probe.

use crate::ctx::{Ctx, Fmb};
use crate::error::{CliError, Result};
use crate::proto::{
    dyn_bool, dyn_num, dyn_ref, dyn_str, parse_json, read_raw, short, text, DEFAULT_TIMEOUT_MS, READ_TIMEOUT_MS,
};
use clap::{Args, Subcommand};
use serde_json::{json, Value};
use std::collections::HashSet;
use ta_core::live::FmbIds;
use ta_core::types::{BridgeFocusArea, BridgeFocusPosition, BridgeFocusRequest, BridgeLivePerson, ShortlistEntry};

/// Reference type of one recruitment focus item (`-1` = the focus being created).
const FOCUS_ITEM: &str = "RecruitmentFocusItemReference";
/// Reference type holding the list of existing focuses and the remove event.
const SCOUTING: &str = "ScoutingInfoReference";
/// Payload type of a plain number event argument.
const DYN_NUMBER: &str = "SI.Core.DynamicNumber";

/// `ScoutingInfoReference` list that precedes `FmbIds::FOCUS_LIST` in the probe (not named in `FmbIds`; empty on the verified build).
const FOCUS_LIST_ALT: i64 = 1_145_779_256;
/// Item property: scouts assigned to the focus.
const FOCUS_SCOUTS: i64 = 1_785_818_164;
/// Item properties of unknown meaning that `focus read` dumps next to the known ones.
const FOCUS_UNKNOWN_A: i64 = 1_449_617_238;
const FOCUS_UNKNOWN_C: i64 = 1_682_798_689;
/// The CA/PA range records are the same `DynamicReference` shape as a tactic role rating: current/min level,
/// max level and a boolean flag.
const FOCUS_LEVEL_MAX: i64 = FmbIds::TACTIC_ROLE_RATING_MAX;
const FOCUS_LEVEL_FLAG: i64 = FmbIds::TACTIC_ROLE_RATING_FLAG;

/// `focus read` properties (name, prop id), in the order the old `_focus.mjs` printed them.
const FOCUS_READ_PROPS: [(&str, i64); 10] = [
    ("minAge", FmbIds::FOCUS_AGE_MIN),
    ("maxAge", FmbIds::FOCUS_AGE_MAX),
    ("ca", FmbIds::FOCUS_CA),
    ("pa", FmbIds::FOCUS_PA),
    ("region", FmbIds::FOCUS_AREA),
    ("scouts", FOCUS_SCOUTS),
    ("a", FOCUS_UNKNOWN_A),
    ("anyPos", FmbIds::FOCUS_ANY_POSITION),
    ("c", FOCUS_UNKNOWN_C),
    ("name", FmbIds::FOCUS_NAME),
];

/// Every `RecruitmentFocusItemReference` property seen while mapping the screen (`focus diff` snapshots all of them).
const FOCUS_PROBE_PROPS: [i64; 44] = [
    1113732427, 1164531812, 1182102576, 1229407795, 1231700801, 1245930093, 1298483809, 1333342809, 1345542742,
    1346584898, 1347436866, 1366773845, 1394625906, 1397965364, 1430999649, 1432896057, 1447777393, 1449617238,
    1500468303, 1633973107, 1682798689, 1750627946, 1751477554, 1765357145, 1768829306, 1785744201, 1785818164,
    1785869637, 1802126202, 1817143629, 1850636904, 1851878757, 1865630771, 1902275159, 1934782831, 1934840397,
    1952526706, 1984185648, 1986161206, 2021281094, 540310070, 860242543, 913788738, 929909872,
];

/// `TeamReference` properties that might hold the next fixture; `FmbIds::TEAM_NEXT_FIXTURE` is the verified one.
const FIXTURE_CANDIDATES: [i64; 5] = [1_148_676_708, 1_413_904_460, 1_668_247_142, FmbIds::TEAM_NEXT_FIXTURE, 1_935_767_927];

/// `search`: FM's own person search (writes into FM's search box).
#[derive(Debug, Args)]
pub struct SearchArgs {
    /// Name to type into FM's search box.
    pub name: String,
    /// `unique_id` (fmsave) of the wanted person: the matching result is marked.
    pub unique_id: Option<String>,
}

/// `refresh-players`: refresh live player data by FM `person_id` and/or `unique_id`.
#[derive(Debug, Args)]
pub struct RefreshPlayersArgs {
    /// FM `person_id` to read directly (read-only; repeatable).
    #[arg(long = "person-id", value_name = "ID")]
    pub person_id: Vec<i64>,
    /// Player spec `"Name|unique_id"` or `"unique_id"` (repeatable).
    #[arg(long = "player", value_name = "SPEC")]
    pub player: Vec<String>,
    /// Allow `find_person` search-box writes for uncached `--player` targets (requires `--yes`).
    #[arg(long)]
    pub lookup: bool,
}

/// `focus <sub>`: recruitment focuses (scout assignments).
#[derive(Debug, Subcommand)]
pub enum FocusCmd {
    /// List the existing focuses (id=name) from both known `ScoutingInfoReference` lists.
    List,
    /// List the continents and regions FM offers as focus areas (id=name), named by the running game.
    Areas,
    /// Dump the properties of a focus item (default: the one being created).
    Read {
        /// Focus item id; -1 is the focus being created.
        #[arg(long, default_value_t = -1, allow_negative_numbers = true)]
        id: i64,
        /// Read through `READAT <HEX|auto>` (screen-scoped read) instead of `READ`.
        #[arg(long)]
        at: Option<String>,
    },
    /// WRITES: set age and CA/PA ranges on the focus being created, then dump it.
    Write {
        /// Minimum age.
        #[arg(long, default_value_t = 16)]
        age_min: i64,
        /// Maximum age.
        #[arg(long, default_value_t = 19)]
        age_max: i64,
        /// CA range, low end (raw level).
        #[arg(long, default_value_t = 40)]
        ca_min: i64,
        /// CA range, high end (raw level).
        #[arg(long, default_value_t = 200)]
        ca_max: i64,
        /// PA range, low end (raw level).
        #[arg(long, default_value_t = 140)]
        pa_min: i64,
        /// PA range, high end (raw level).
        #[arg(long, default_value_t = 200)]
        pa_max: i64,
    },
    /// WRITES: create a focus step by step through the screen's own events (low-level variant of `recruit`).
    Create {
        /// Also press Confirm, which actually creates the focus in FM.
        #[arg(long)]
        confirm: bool,
        /// Name of the focus.
        #[arg(long, default_value = "TB Wonderkids")]
        name: String,
        /// Minimum age.
        #[arg(long, default_value_t = 15)]
        age_min: i64,
        /// Maximum age.
        #[arg(long, default_value_t = 19)]
        age_max: i64,
        /// Target CA level (10 + 2 x stars).
        #[arg(long, default_value_t = 12)]
        ca_level: i64,
        /// Target PA level (10 + 2 x stars).
        #[arg(long, default_value_t = 18)]
        pa_level: i64,
        /// FM id of the area to add.
        #[arg(long, default_value_t = 318_767_126)]
        area_id: i64,
        /// Label of the area to add.
        #[arg(long, default_value = "South America (North)")]
        area_label: String,
        /// Pitch position to tick, `CODE` (in possession) or `CODE:oop` (out of possession); repeatable.
        /// Codes: GK DL DC DR WBL WBR DM ML MC MR AML AMC AMR ST.
        #[arg(long = "position", value_name = "CODE[:oop]", conflicts_with = "any_position")]
        position: Vec<String>,
        /// Leave FM's "Any position" on (clears any ticked position).
        #[arg(long)]
        any_position: bool,
    },
    /// WRITES: send one number event to a focus item and show which properties changed.
    Diff {
        /// Event id to send (e.g. the CA step event).
        event: i64,
        /// Number payload of the event.
        #[arg(allow_hyphen_values = true)]
        value: String,
        /// Focus item id; -1 is the focus being created.
        #[arg(long, default_value_t = -1, allow_negative_numbers = true)]
        id: i64,
    },
    /// WRITES: delete an existing focus.
    Delete {
        /// Focus id (see `focus list`).
        #[arg(allow_negative_numbers = true)]
        id: i64,
    },
}

/// `recruit`: find people, push a shortlist and create + read back + delete a focus.
#[derive(Debug, Args)]
pub struct RecruitArgs {
    /// Name of the person to look up and shortlist.
    #[arg(long, default_value = "Yilver Riascos")]
    pub name: String,
    /// `unique_id` (fmsave) of that person.
    #[arg(long, default_value = "2000095557")]
    pub unique_id: String,
    /// Keep the created focus instead of deleting it.
    #[arg(long)]
    pub keep: bool,
}

// ---------------------------------------------------------------------------------------------
// helpers

/// `OK` / `OK <payload>` as the bridge printed it (`FmbClient::write/send` return the payload only).
fn reply_line(payload: &str) -> String {
    if payload.is_empty() {
        "OK".to_string()
    } else {
        format!("OK {payload}")
    }
}

/// First `n` characters.
fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Last `n` characters.
fn tail(s: &str, n: usize) -> String {
    let len = s.chars().count();
    s.chars().skip(len.saturating_sub(n)).collect()
}

/// Display text of a plain JSON scalar (strings without quotes).
fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// `{ number, string }` record of the age filters.
fn age_record(n: i64) -> Value {
    dyn_ref(vec![dyn_num(FmbIds::KEY_NUMBER, n), dyn_str(FmbIds::KEY_PAYLOAD, &n.to_string())])
}

/// `{ min, max, flag false }` record of the CA/PA range filters.
fn range_record(min: i64, max: i64) -> Value {
    dyn_ref(vec![
        dyn_num(FmbIds::FOCUS_LEVEL, min),
        dyn_num(FOCUS_LEVEL_MAX, max),
        dyn_bool(FOCUS_LEVEL_FLAG, false),
    ])
}

/// `{ label, area reference }` record of the area filter.
fn area_record(id: i64, label: &str) -> Value {
    dyn_ref(vec![
        dyn_str(FmbIds::KEY_PAYLOAD, label),
        json!([FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", dyn_ref(vec![dyn_num(FmbIds::KEY_PERSON_ID, id)])]),
    ])
}

/// Event payload of the CA/PA step buttons: `1` raises the level, `0` lowers it.
fn step_payload(current: i64, target: i64) -> Value {
    json!([DYN_NUMBER, if current < target { "1" } else { "0" }])
}

fn write_item(ctx: &mut Ctx, pairs: &str, prop: i64, val: &Value) -> Result<String> {
    Ok(reply_line(&ctx.fmb.write(FOCUS_ITEM, pairs, prop, val)?))
}

fn send_item(ctx: &mut Ctx, ev: i64, pairs: &str, rec: &Value) -> Result<String> {
    Ok(reply_line(&ctx.fmb.send(ev, FOCUS_ITEM, pairs, rec)?))
}

/// One parsed property of a focus item (`None` when the read failed).
fn read_item_prop(ctx: &mut Ctx, pairs: &str, prop: i64) -> Result<Option<Value>> {
    Ok(ctx.fmb.read(&[(FOCUS_ITEM, pairs, prop)])?.into_iter().next().flatten())
}

/// Presses the CA/PA step button until the level reaches `target` (at most 12 presses); `None` when it never did.
fn step_to(ctx: &mut Ctx, pairs: &str, prop: i64, ev: i64, target: i64) -> Result<Option<i64>> {
    for _ in 0..12 {
        let rec = read_item_prop(ctx, pairs, prop)?;
        let level = Fmb::num_i64(Fmb::field(rec.as_ref(), FmbIds::FOCUS_LEVEL))
            .ok_or_else(|| CliError(format!("cannot read the level of focus property {prop}")))?;
        if level == target {
            return Ok(Some(level));
        }
        send_item(ctx, ev, pairs, &step_payload(level, target))?;
        ctx.sleep_ms(250);
    }
    Ok(None)
}

fn level_text(v: Option<i64>) -> String {
    v.map_or_else(|| "(not reached)".to_string(), |n| n.to_string())
}

/// Prints the 10 known properties of a focus item.
fn dump_focus(ctx: &mut Ctx, pairs: &str, at: Option<&str>) -> Result<()> {
    let reqs: Vec<(&str, &str, i64)> = FOCUS_READ_PROPS.iter().map(|&(_, p)| (FOCUS_ITEM, pairs, p)).collect();
    let raw = read_raw(ctx, &reqs, at, READ_TIMEOUT_MS)?;
    for (i, (name, _)) in FOCUS_READ_PROPS.iter().enumerate() {
        let r = raw.get(i).map(String::as_str).unwrap_or("");
        let v = parse_json(r).map_or_else(|| cut(r, 80), |v| short(&v, None));
        println!("  {name:<7} {}", cut(&v, 160));
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// search

/// Person ids of the `SEARCH_PEOPLE` list.
fn search_person_ids(list: Option<&Value>) -> Vec<i64> {
    Fmb::items(list).into_iter().filter_map(|x| Fmb::pair_opt(Some(x), FmbIds::KEY_PERSON_ID)).collect()
}

/// `results: id (unique_id uid)` lines, the entry whose unique id is `want` marked.
fn format_results(ids: &[i64], uids: &[String], want: Option<&str>) -> String {
    let lines: Vec<String> = ids
        .iter()
        .enumerate()
        .map(|(k, id)| {
            let uid = uids.get(k).map_or("?".to_string(), |u| u.replace('"', ""));
            let hit = want.is_some_and(|w| !w.is_empty() && w == uid);
            format!("{id} (unique_id {uid}){}", if hit { "  <== match" } else { "" })
        })
        .collect();
    format!("results: {}", lines.join("\n         "))
}

pub fn search(ctx: &mut Ctx, a: SearchArgs) -> Result<()> {
    ctx.require_yes("type into FM's search box")?;
    let sp = FmbIds::search_pairs();
    let reply = ctx.fmb.write("SearchReference", &sp, FmbIds::SEARCH_TEXT, &json!(["System.String", a.name]))?;
    println!("write {}", reply_line(&reply));
    for _ in 0..8 {
        ctx.sleep_ms(500);
        let res = ctx.fmb.read(&[("SearchReference", &sp, FmbIds::SEARCH_PEOPLE)])?;
        let ids = search_person_ids(res.first().and_then(Option::as_ref));
        if ids.is_empty() {
            continue;
        }
        let pairs: Vec<String> = ids.iter().map(|&id| FmbIds::person_pairs(id)).collect();
        let reqs: Vec<(&str, &str, i64)> =
            pairs.iter().map(|p| ("PersonReference", p.as_str(), FmbIds::SEARCH_UNIQUE_ID)).collect();
        let uids = read_raw(ctx, &reqs, None, DEFAULT_TIMEOUT_MS)?;
        println!("{}", format_results(&ids, &uids, a.unique_id.as_deref()));
        return Ok(());
    }
    println!("no results");
    Ok(())
}

/// `probe-search`: read-only probe of FM's Player Search screen (`REFS` + `TAP Search`).
pub fn probe_search(ctx: &mut Ctx) -> Result<()> {
    let probe = ctx.fmb.probe_player_search_screen()?;
    println!("REFS: {}", probe.refs_raw);
    if probe.tap_raw.is_empty() {
        println!("TAP: (empty)");
    } else {
        println!("TAP:\n{}", probe.tap_raw.replace('\x1e', "\n"));
    }
    if probe.candidate_person_ids.is_empty() {
        println!("candidate_person_ids: (none)");
    } else {
        let ids: Vec<String> = probe.candidate_person_ids.iter().map(i64::to_string).collect();
        println!("candidate_person_ids ({}): {}", ids.len(), ids.join(", "));
    }
    Ok(())
}

/// Parse `"Name|unique_id"` or `"unique_id"` into a `ShortlistEntry`.
fn parse_player_spec(spec: &str) -> Result<ShortlistEntry> {
    let trimmed = spec.trim();
    if let Some((name_part, uniq_part)) = trimmed.rsplit_once('|') {
        let name = name_part.trim();
        let uniq = uniq_part.trim();
        if uniq.is_empty() {
            return Err(CliError(format!(
                "invalid --player spec `{spec}`: expected \"Name|unique_id\" or \"unique_id\""
            )));
        }
        Ok(ShortlistEntry {
            name: name.to_string(),
            uniq: Some(uniq.to_string()),
            ..Default::default()
        })
    } else {
        if trimmed.is_empty() {
            return Err(CliError("invalid --player spec: cannot be empty".into()));
        }
        Ok(ShortlistEntry {
            name: String::new(),
            uniq: Some(trimmed.to_string()),
            ..Default::default()
        })
    }
}

/// `refresh-players`: read players by `--person-id` and/or `--player` specs (`--lookup` requires `--yes`).
pub fn refresh_players(ctx: &mut Ctx, args: RefreshPlayersArgs) -> Result<()> {
    if args.lookup {
        ctx.require_yes("refresh-players --lookup")?;
    }
    if args.person_id.is_empty() && args.player.is_empty() {
        return Err(CliError(
            "pass at least one --person-id <ID> or --player <SPEC>".into(),
        ));
    }
    let entries: Vec<ShortlistEntry> = args
        .player
        .iter()
        .map(|s| parse_player_spec(s))
        .collect::<Result<Vec<_>>>()?;

    let mut refreshed: Vec<BridgeLivePerson> = Vec::new();
    let mut seen_pids: HashSet<i64> = HashSet::new();
    let mut missing: Vec<String> = Vec::new();

    if !args.person_id.is_empty() {
        for lp in ctx.fmb.read_persons(&args.person_id, None)? {
            if seen_pids.insert(lp.person_id) {
                refreshed.push(lp);
            }
        }
        for &pid in &args.person_id {
            if pid != 0 && !seen_pids.contains(&pid) {
                missing.push(format!("person_id:{pid}"));
            }
        }
    }

    let mut search_lookups = 0usize;
    if !entries.is_empty() {
        let res = ctx.fmb.refresh_players_by_uniq(&entries, args.lookup, |_| {})?;
        search_lookups = res.search_lookups;
        missing.extend(res.missing);
        for lp in res.refreshed {
            if seen_pids.insert(lp.person_id) {
                refreshed.push(lp);
            }
        }
    }

    println!("refreshed: {} players (search_lookups: {search_lookups})", refreshed.len());
    for lp in &refreshed {
        let p = &lp.player;
        let uniq = p.uniq.as_deref().or(p.meta.uid.as_deref()).unwrap_or("-");
        let age = p.age.map(|a| format!("{a:.0}")).unwrap_or_else(|| "-".into());
        let club = p.club.as_deref().filter(|c| !c.is_empty()).unwrap_or("-");
        let pos = if p.pos.is_empty() { "-".to_string() } else { p.pos.join("/") };
        println!(
            "  {} (person_id {}, unique_id {}, age {}, club {}, pos {}, attrs {})",
            p.name,
            lp.person_id,
            uniq,
            age,
            club,
            pos,
            p.a.len()
        );
    }
    if missing.is_empty() {
        println!("missing: (none)");
    } else {
        println!("missing ({}): {}", missing.len(), missing.join(", "));
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// focus

pub fn focus(ctx: &mut Ctx, c: FocusCmd) -> Result<()> {
    match c {
        FocusCmd::List => focus_list(ctx),
        FocusCmd::Areas => {
            for a in ctx.fmb.area_catalog()? {
                println!("{}={}", a.id, a.label);
            }
            Ok(())
        }
        FocusCmd::Read { id, at } => {
            let c = ctx.context()?;
            dump_focus(ctx, &FmbIds::focus_pairs(c, id), at.as_deref())
        }
        FocusCmd::Write { age_min, age_max, ca_min, ca_max, pa_min, pa_max } => {
            focus_write(ctx, [age_min, age_max, ca_min, ca_max, pa_min, pa_max])
        }
        FocusCmd::Create { confirm, name, age_min, age_max, ca_level, pa_level, area_id, area_label, position, any_position } => {
            focus_create(ctx, confirm, &name, (age_min, age_max), (ca_level, pa_level), (area_id, &area_label), (any_position, &position))
        }
        FocusCmd::Diff { event, value, id } => focus_diff(ctx, event, &value, id),
        FocusCmd::Delete { id } => {
            ctx.require_yes("delete a recruitment focus")?;
            ctx.fmb.delete_focus(id)?;
            println!("removed focus {id}");
            Ok(())
        }
    }
}

fn focus_list(ctx: &mut Ctx) -> Result<()> {
    let c = ctx.context()?;
    let info = FmbIds::focus_info_pairs(c);
    for prop in [FOCUS_LIST_ALT, FmbIds::FOCUS_LIST] {
        let raw = read_raw(ctx, &[(SCOUTING, &info, prop)], None, READ_TIMEOUT_MS)?.into_iter().next().unwrap_or_default();
        let list = parse_json(&raw);
        let ids: Vec<i64> =
            Fmb::items(list.as_ref()).into_iter().filter_map(|x| Fmb::pair_opt(Some(x), FmbIds::FOCUS_ID)).collect();
        if ids.is_empty() {
            let shown = list.map_or_else(|| raw.clone(), |v| v.to_string());
            println!("{prop} {}", cut(&shown, 150));
            continue;
        }
        let pairs: Vec<String> = ids.iter().map(|&id| FmbIds::focus_pairs(c, id)).collect();
        let reqs: Vec<(&str, &str, i64)> = pairs.iter().map(|p| (FOCUS_ITEM, p.as_str(), FmbIds::FOCUS_NAME)).collect();
        let names = read_raw(ctx, &reqs, None, READ_TIMEOUT_MS)?;
        let items: Vec<String> = ids
            .iter()
            .enumerate()
            .map(|(k, id)| {
                let name = names.get(k).map_or(String::new(), |n| text(n).replace('"', "").trim().to_string());
                format!("{id}={name}")
            })
            .collect();
        println!("{prop} {}", items.join(" | "));
    }
    Ok(())
}

fn focus_write(ctx: &mut Ctx, [age_min, age_max, ca_min, ca_max, pa_min, pa_max]: [i64; 6]) -> Result<()> {
    ctx.require_yes("write the age and ability filters of the recruitment focus being created")?;
    let c = ctx.context()?;
    let p = FmbIds::focus_pairs(c, -1);
    let replies = [
        write_item(ctx, &p, FmbIds::FOCUS_AGE_MIN, &age_record(age_min))?,
        write_item(ctx, &p, FmbIds::FOCUS_AGE_MAX, &age_record(age_max))?,
        write_item(ctx, &p, FmbIds::FOCUS_CA, &range_record(ca_min, ca_max))?,
        write_item(ctx, &p, FmbIds::FOCUS_PA, &range_record(pa_min, pa_max))?,
    ];
    println!("{}", replies.join(" "));
    ctx.sleep_ms(800);
    println!("read (root):");
    dump_focus(ctx, &p, None)
}

/// `CODE` / `CODE:oop` -> the pitch position FM expects (in possession unless `:oop`).
fn parse_position(spec: &str) -> Result<BridgeFocusPosition> {
    let (code, in_possession) = match spec.rsplit_once(':') {
        Some((code, tag)) if tag.eq_ignore_ascii_case("oop") => (code, false),
        _ => (spec, true),
    };
    FmbIds::focus_position(code, in_possession)
        .ok_or_else(|| CliError(format!("unknown --position `{spec}`: use GK DL DC DR WBL WBR DM ML MC MR AML AMC AMR ST, optionally `:oop`")))
}

fn focus_create(
    ctx: &mut Ctx,
    confirm: bool,
    name: &str,
    ages: (i64, i64),
    levels: (i64, i64),
    area: (i64, &str),
    positions: (bool, &[String]),
) -> Result<()> {
    ctx.require_yes("create a recruitment focus")?;
    let ticked = positions.1.iter().map(|s| parse_position(s)).collect::<Result<Vec<_>>>()?;
    let c = ctx.context()?;
    let p = FmbIds::focus_pairs(c, -1);
    let min = write_item(ctx, &p, FmbIds::FOCUS_AGE_MIN, &age_record(ages.0))?;
    let max = write_item(ctx, &p, FmbIds::FOCUS_AGE_MAX, &age_record(ages.1))?;
    println!("ages {min} {max}");
    let ca = step_to(ctx, &p, FmbIds::FOCUS_CA, FmbIds::FOCUS_CA_STEP, levels.0)?;
    let pa = step_to(ctx, &p, FmbIds::FOCUS_PA, FmbIds::FOCUS_PA_STEP, levels.1)?;
    println!("CA -> {}  PA -> {}", level_text(ca), level_text(pa));
    let set = write_item(ctx, &p, FmbIds::FOCUS_AREA, &area_record(area.0, area.1))?;
    let add = send_item(ctx, FmbIds::FOCUS_ADD_AREA, &p, &Value::Null)?;
    println!("area {set} {add}");
    ctx.sleep_ms(400);
    ctx.fmb.set_focus_positions(&p, positions.0, &ticked)?;
    println!("positions {}", if ticked.is_empty() { "any".to_string() } else { positions.1.join(" ") });
    ctx.sleep_ms(300);
    println!("name {}", write_item(ctx, &p, FmbIds::FOCUS_NAME, &json!(["System.String", name]))?);
    ctx.sleep_ms(400);
    for (label, prop) in [
        ("name", FmbIds::FOCUS_NAME),
        ("areas", FmbIds::FOCUS_AREAS),
        ("ca", FmbIds::FOCUS_CA),
        ("pa", FmbIds::FOCUS_PA),
        ("min", FmbIds::FOCUS_AGE_MIN),
        ("max", FmbIds::FOCUS_AGE_MAX),
    ] {
        let v = read_item_prop(ctx, &p, prop)?.map_or_else(|| "(unreadable)".to_string(), |v| v.to_string());
        println!("  {label} {}", cut(&v, 220));
    }
    if confirm {
        println!("confirm {}", send_item(ctx, FmbIds::FOCUS_CONFIRM, &p, &Value::Null)?);
    }
    Ok(())
}

/// `(prop, before, after)` of every probed property whose raw value changed.
fn changed_props<'a>(props: &[i64], before: &'a [String], after: &'a [String]) -> Vec<(i64, &'a str, &'a str)> {
    props
        .iter()
        .enumerate()
        .filter_map(|(i, &p)| {
            let a = before.get(i).map_or("", String::as_str);
            let b = after.get(i).map_or("", String::as_str);
            (a != b).then_some((p, a, b))
        })
        .collect()
}

fn focus_diff(ctx: &mut Ctx, event: i64, value: &str, id: i64) -> Result<()> {
    ctx.require_yes("send an event to a recruitment focus")?;
    let c = ctx.context()?;
    let p = FmbIds::focus_pairs(c, id);
    let snap = |ctx: &mut Ctx| {
        let reqs: Vec<(&str, &str, i64)> = FOCUS_PROBE_PROPS.iter().map(|&prop| (FOCUS_ITEM, p.as_str(), prop)).collect();
        read_raw(ctx, &reqs, None, 30_000)
    };
    let before = snap(ctx)?;
    println!("{}", send_item(ctx, event, &p, &json!([DYN_NUMBER, value]))?);
    ctx.sleep_ms(700);
    let after = snap(ctx)?;
    for (prop, a, b) in changed_props(&FOCUS_PROBE_PROPS, &before, &after) {
        println!("{prop}\n   before {}\n   after  {}", cut(a, 300), cut(b, 300));
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// recruit

/// Text of a record field (`?` when absent).
fn field_text(rec: Option<&Value>, key: i64) -> String {
    Fmb::field(rec, key).map_or_else(|| "?".to_string(), plain)
}

pub fn recruit(ctx: &mut Ctx, a: RecruitArgs) -> Result<()> {
    ctx.require_yes("add players to the shortlist and create a recruitment focus")?;
    let c = ctx.context()?;
    let found = ctx.fmb.find_person(&a.name, Some(&a.unique_id))?;
    println!("findPerson {}: {}", a.name, found.map_or("none".to_string(), |id| id.to_string()));
    let wrong = ctx.fmb.find_person(&a.name, Some("123"))?;
    println!("findPerson wrong unique_id: {}", wrong.map_or("none".to_string(), |id| id.to_string()));

    let list = [
        ShortlistEntry { name: a.name.clone(), uniq: Some(a.unique_id.clone()), ..Default::default() },
        ShortlistEntry { name: "Nobody Atall".into(), uniq: Some("1".into()), ..Default::default() },
    ];
    let res = ctx.fmb.push_shortlist(&list, |t, _| println!("   {t}"))?;
    println!("pushShortlist: {}", json!({ "added": res.added, "missing": res.missing }));

    let req = BridgeFocusRequest {
        name: "TB e2e".into(),
        age_min: 16,
        age_max: 20,
        ca_stars: 1.5,
        pa_stars: 4.0,
        areas: vec![
            BridgeFocusArea { id: FmbIds::focus_nation(191), label: "Colombia".into() },
            BridgeFocusArea { id: FmbIds::focus_nation(170), label: "Spain".into() },
        ],
        any_position: true,
        ..Default::default()
    };
    let made = ctx.fmb.create_focus(&req, |t| println!("   {t}"))?;
    println!("created: {}", json!({ "id": made.id, "name": made.name }));

    let p = FmbIds::focus_pairs(c, made.id);
    let r = ctx.fmb.read(&[
        (FOCUS_ITEM, &p, FmbIds::FOCUS_AGE_MIN),
        (FOCUS_ITEM, &p, FmbIds::FOCUS_AGE_MAX),
        (FOCUS_ITEM, &p, FmbIds::FOCUS_CA),
        (FOCUS_ITEM, &p, FmbIds::FOCUS_PA),
        (FOCUS_ITEM, &p, FmbIds::FOCUS_AREAS),
    ])?;
    let rec = |i: usize| r.get(i).and_then(Option::as_ref);
    println!(
        "read back: age {} - {} · CA {} · PA {} · areas {}",
        field_text(rec(0), FmbIds::KEY_NUMBER),
        field_text(rec(1), FmbIds::KEY_NUMBER),
        field_text(rec(2), FmbIds::FOCUS_LEVEL),
        field_text(rec(3), FmbIds::FOCUS_LEVEL),
        Fmb::items(rec(4)).len()
    );

    if a.keep {
        println!("kept focus {} (delete it with `fmb --yes focus delete {}`)", made.id, made.id);
        return Ok(());
    }
    ctx.fmb.delete_focus(made.id)?;
    ctx.sleep_ms(700);
    let names: Vec<String> = ctx.fmb.focus_list(c)?.into_iter().map(|f| f.name).collect();
    println!("after delete: {}", names.join(" | "));
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// fixture

/// Team name as the probe printed it: quotes and markers stripped, last 30 characters.
fn team_name(raw: &str) -> String {
    tail(text(raw).replace('"', "").trim(), 30)
}

fn team_name_of(ctx: &mut Ctx, id: Option<i64>) -> Result<String> {
    let Some(id) = id else { return Ok("?".to_string()) };
    let pairs = FmbIds::team_pairs(id);
    let raw = read_raw(ctx, &[("TeamReference", &pairs, FmbIds::TEAM_NAME)], None, DEFAULT_TIMEOUT_MS)?;
    Ok(team_name(raw.first().map_or("", String::as_str)))
}

/// `k=v;k=v` of a reference's pairs.
fn pairs_text(pairs: &[Value]) -> String {
    pairs
        .iter()
        .map(|q| q.as_array().map_or_else(String::new, |a| a.iter().map(plain).collect::<Vec<_>>().join("=")))
        .collect::<Vec<_>>()
        .join(";")
}

pub fn fixture(ctx: &mut Ctx) -> Result<()> {
    let team = FmbIds::team_pairs(ctx.context()?.team);
    let reqs: Vec<(&str, &str, i64)> = FIXTURE_CANDIDATES.iter().map(|&p| ("TeamReference", team.as_str(), p)).collect();
    let raw = read_raw(ctx, &reqs, None, READ_TIMEOUT_MS)?;
    for (i, prop) in FIXTURE_CANDIDATES.iter().enumerate() {
        let r = raw.get(i).map_or("", String::as_str);
        let Some(v) = parse_json(r) else {
            println!("{prop} {}", cut(r, 100));
            continue;
        };
        let refs: Vec<&Value> = match v.as_array() {
            Some(items) => items.iter().filter_map(|x| x.get(1)).collect(),
            None => vec![&v],
        };
        let mut out = Vec::new();
        for f in refs.into_iter().take(3) {
            let Some(pairs) = f.get("pairs").and_then(Value::as_array) else {
                out.push(cut(&f.to_string(), 60));
                continue;
            };
            let us = Fmb::pair_opt(Some(f), FmbIds::FIXTURE_US);
            let opp = Fmb::pair_opt(Some(f), FmbIds::FIXTURE_OPP);
            let (us, opp) = (team_name_of(ctx, us)?, team_name_of(ctx, opp)?);
            out.push(format!("[{us} vs {opp}] {}", pairs_text(pairs)));
        }
        let kind = v.as_array().map_or_else(|| "one".to_string(), |a| format!("list({})", a.len()));
        println!("{prop} {kind}\n   {}", out.join("\n   "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct W {
        #[command(subcommand)]
        c: FocusCmd,
    }

    #[derive(Parser)]
    struct S {
        #[command(flatten)]
        a: SearchArgs,
    }

    #[derive(Parser)]
    struct R {
        #[command(flatten)]
        a: RecruitArgs,
    }

    fn focus_cmd(args: &[&str]) -> FocusCmd {
        let mut full = vec!["w"];
        full.extend_from_slice(args);
        W::try_parse_from(full).unwrap().c
    }

    #[test]
    fn search_args() {
        let s = S::try_parse_from(["s", "Yilver Riascos", "2000095557"]).unwrap().a;
        assert_eq!((s.name.as_str(), s.unique_id.as_deref()), ("Yilver Riascos", Some("2000095557")));
        let s = S::try_parse_from(["s", "x"]).unwrap().a;
        assert_eq!(s.unique_id, None);
        assert!(S::try_parse_from(["s"]).is_err());
    }

    #[test]
    fn recruit_defaults_and_flags() {
        let r = R::try_parse_from(["r"]).unwrap().a;
        assert_eq!((r.name.as_str(), r.unique_id.as_str(), r.keep), ("Yilver Riascos", "2000095557", false));
        let r = R::try_parse_from(["r", "--name", "A B", "--unique-id", "9", "--keep"]).unwrap().a;
        assert_eq!((r.name.as_str(), r.unique_id.as_str(), r.keep), ("A B", "9", true));
    }

    #[test]
    fn focus_read_defaults_and_negative_id() {
        assert!(matches!(focus_cmd(&["read"]), FocusCmd::Read { id: -1, at: None }));
        match focus_cmd(&["read", "--id", "-1", "--at", "auto"]) {
            FocusCmd::Read { id, at } => assert_eq!((id, at.as_deref()), (-1, Some("auto"))),
            other => panic!("{other:?}"),
        }
        assert!(matches!(focus_cmd(&["read", "--id", "7"]), FocusCmd::Read { id: 7, .. }));
    }

    #[test]
    fn focus_write_defaults() {
        match focus_cmd(&["write"]) {
            FocusCmd::Write { age_min, age_max, ca_min, ca_max, pa_min, pa_max } => {
                assert_eq!([age_min, age_max, ca_min, ca_max, pa_min, pa_max], [16, 19, 40, 200, 140, 200]);
            }
            other => panic!("{other:?}"),
        }
        match focus_cmd(&["write", "--age-min", "17", "--pa-min", "100"]) {
            FocusCmd::Write { age_min, pa_min, .. } => assert_eq!((age_min, pa_min), (17, 100)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn focus_create_defaults_and_overrides() {
        match focus_cmd(&["create"]) {
            FocusCmd::Create { confirm, name, age_min, age_max, ca_level, pa_level, area_id, area_label, position, any_position } => {
                assert!(!confirm && position.is_empty() && !any_position);
                assert_eq!(name, "TB Wonderkids");
                assert_eq!((age_min, age_max, ca_level, pa_level), (15, 19, 12, 18));
                assert_eq!((area_id, area_label.as_str()), (318_767_126, "South America (North)"));
            }
            other => panic!("{other:?}"),
        }
        match focus_cmd(&["create", "--confirm", "--name", "X", "--area-id", "5", "--area-label", "Y"]) {
            FocusCmd::Create { confirm, name, area_id, area_label, .. } => {
                assert!(confirm);
                assert_eq!((name.as_str(), area_id, area_label.as_str()), ("X", 5, "Y"));
            }
            other => panic!("{other:?}"),
        }
        match focus_cmd(&["create", "--position", "DC", "--position", "mc:oop"]) {
            FocusCmd::Create { position, any_position, .. } => {
                assert_eq!((position, any_position), (vec!["DC".to_string(), "mc:oop".to_string()], false));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(focus_cmd(&["create", "--any-position"]), FocusCmd::Create { any_position: true, .. }));
        assert!(W::try_parse_from(["w", "create", "--any-position", "--position", "DC"]).is_err());
    }

    #[test]
    fn position_specs_map_to_pitch_cells() {
        let dc = parse_position("DC").unwrap();
        assert_eq!((dc.bits, dc.slot, dc.in_possession), (16, -11, true));
        let mc = parse_position("mc:OOP").unwrap();
        assert_eq!((mc.bits, mc.slot, mc.in_possession), (1_024, -1, false));
        assert!(parse_position("SW").is_err());
        assert!(parse_position("DC:x").is_err());
    }

    #[test]
    fn focus_diff_and_delete_args() {
        match focus_cmd(&["diff", "1517250124", "-1"]) {
            FocusCmd::Diff { event, value, id } => assert_eq!((event, value.as_str(), id), (1_517_250_124, "-1", -1)),
            other => panic!("{other:?}"),
        }
        assert!(matches!(focus_cmd(&["delete", "42"]), FocusCmd::Delete { id: 42 }));
        assert!(W::try_parse_from(["w", "diff", "1"]).is_err());
        assert!(W::try_parse_from(["w", "delete"]).is_err());
    }

    #[test]
    fn results_mark_the_matching_unique_id() {
        let uids = ["\"111\"".to_string(), "\"222\"".to_string()];
        let out = format_results(&[10, 20], &uids, Some("222"));
        assert_eq!(out, "results: 10 (unique_id 111)\n         20 (unique_id 222)  <== match");
        assert!(!format_results(&[10], &uids, None).contains("match"));
        assert!(format_results(&[10, 20, 30], &uids, Some("")).contains("30 (unique_id ?)"));
    }

    #[test]
    fn step_direction_and_probe_list() {
        assert_eq!(step_payload(10, 12), json!([DYN_NUMBER, "1"]));
        assert_eq!(step_payload(14, 12), json!([DYN_NUMBER, "0"]));
        let mut sorted = FOCUS_PROBE_PROPS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 44);
    }

    #[test]
    fn records_match_the_script_shapes() {
        assert_eq!(
            age_record(16),
            json!({"type":"SI.Bindable.DynamicReference","entries":[[1886680684_i64,"SI.Core.DynamicNumber","16"],[1903577654_i64,"System.String","16"]]})
        );
        assert_eq!(
            range_record(40, 200),
            json!({"type":"SI.Bindable.DynamicReference","entries":[[1298233430_i64,"SI.Core.DynamicNumber","40"],[1298755158_i64,"SI.Core.DynamicNumber","200"],[1397715049_i64,"System.Boolean","False"]]})
        );
        assert_eq!(
            area_record(318_767_126, "South America (North)"),
            json!({"type":"SI.Bindable.DynamicReference","entries":[
                [1903577654_i64,"System.String","South America (North)"],
                [1886680684_i64,"SI.Bindable.DynamicReference",{"type":"SI.Bindable.DynamicReference","entries":[[1685218662_i64,"SI.Core.DynamicNumber","318767126"]]}]]})
        );
    }

    #[test]
    fn changed_props_lists_only_differences() {
        let before = ["a".to_string(), "b".to_string()];
        let after = ["a".to_string(), "c".to_string()];
        assert_eq!(changed_props(&[1, 2], &before, &after), vec![(2, "b", "c")]);
    }

    #[test]
    fn team_names_are_cleaned_and_cut() {
        assert_eq!(team_name("\"\u{1}Some Club\u{2}\u{1}Real Madrid\u{1}\""), "Real Madrid");
        assert_eq!(team_name(&format!("\"{}\"", "x".repeat(40))), "x".repeat(30));
    }

    #[test]
    fn parse_player_spec_handles_name_and_bare_uniq() {
        let with_name = parse_player_spec("Rodrigo Mora|77001").unwrap();
        assert_eq!(with_name.name, "Rodrigo Mora");
        assert_eq!(with_name.uniq.as_deref(), Some("77001"));

        let bare = parse_player_spec(" 77002 ").unwrap();
        assert_eq!(bare.name, "");
        assert_eq!(bare.uniq.as_deref(), Some("77002"));

        assert!(parse_player_spec("Player|").is_err());
        assert!(parse_player_spec("   ").is_err());
    }
}
