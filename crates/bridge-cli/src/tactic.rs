//! `fmb tactic`: dump FM's active tactic, snapshot/diff its props, apply an app template, move formation
//! slots, set one role, set team instructions (ports of `bridge/dev/_tactic`, `_tsnap`, `_applytactic`,
//! `_applypi`, `_formation`, `_role`, `_tiset`).

use crate::ctx::{Ctx, Fmb};
use crate::error::{CliError, Result};
use crate::proto;
use clap::Subcommand;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use ta_core::data::{template_by_id, ti_by_key, ti_label, TEMPLATES};
use ta_core::engine::tactic_from_template;
use ta_core::live::{ApplyTacticOptions, FmbIds};
use ta_core::types::Tactic;

/// Template `apply` uses when none is given.
const DEFAULT_TEMPLATE: &str = "possession433";
/// Props per `READ`/`READAT` request of `snap save` (the plugin answers one record per request).
const SNAP_CHUNK: usize = 50;
/// Timeout of the big prop reads (`dump`, `snap save`).
const DUMP_TIMEOUT_MS: u64 = 30_000;
/// Pause after the formation/role events before the read-back, so FM has applied them.
const SETTLE_MS: u64 = 800;
/// Pause between the `‹`/`›` presses of a team instruction.
const TI_PRESS_MS: u64 = 150;
/// Display width of the team-instruction name column.
const TI_NAME_WIDTH: usize = 28;

/// Every `TeamTacticReference` prop the tactics screen was seen reading (`_tactic.mjs`'s list).
/// Only the ids `FmbIds` already knows are named; the rest are undecoded and dumped for reverse engineering.
const DEFAULT_PROPS: &[i64] = &[
    1_095_125_069, 1_097_426_231, 1_097_749_329, 1_098_280_556, 1_110_595_950, 1_129_071_713, 1_160_995_657,
    FmbIds::TACTIC_MENTALITY, 1_179_414_636, 1_195_459_408, 1_199_073_889, 1_212_891_977, 1_214_609_511,
    1_214_728_517, 1_246_709_368, 1_248_492_082, 1_262_963_577, 1_278_563_688, 1_280_014_444, 1_296_779_630,
    1_330_669_177, 1_330_991_441, FmbIds::TACTIC_WIZARD_STYLE, 1_399_928_950, 1_414_744_954,
    FmbIds::REF_CALENDAR_TEAM, 1_415_996_979, 1_430_794_831, 1_430_931_572, 1_433_300_810, 1_449_407_801,
    1_465_214_799, 1_466_005_108, 1_466_062_198, 1_499_751_012, 1_517_180_214, 1_632_065_378, 1_649_238_859,
    1_683_240_272, 1_697_728_600, 1_697_796_919, FmbIds::TACTIC_IP_ROLE, 1_701_668_427, 1_731_802_697,
    1_734_566_517, 1_734_700_644, 1_749_303_654, 1_766_798_663, 1_784_173_157, 1_784_755_796, 1_785_558_633,
    FmbIds::TACTIC_OOP_ROLES, 1_799_907_150, 1_816_883_790, 1_834_234_195, 1_835_095_914,
    FmbIds::TACTIC_IP_POS, 1_836_210_208, 1_836_216_183, 1_847_619_193, FmbIds::TACTIC_NAME, 1_869_440_115,
    FmbIds::TACTIC_SLOTS, 1_936_811_628, FmbIds::TACTIC_MENU, 1_950_576_760, 1_969_309_250, 2_001_486_437,
    2_004_168_824, 2_016_882_795, 2_036_814_659, 543_971_393, 812_598_361, 845_630_020, 846_550_353,
    860_382_775, 896_229_995, 896_350_516, 896_823_922, 909_197_925, 910_975_609, 927_548_213,
    FmbIds::TACTIC_IP_ROLES, 930_311_012,
];

/// Player instructions `apply --pi` sets, keyed by the slot's in-possession code (`_applypi.mjs`'s table).
/// Slots of the template without an entry get none. FM has no equivalent of "Hold position": `apply`
/// reports it as unmapped.
const PI_SET: &[(&str, &[&str])] = &[
    ("AML", &["Dribble more", "Stay wider", "Cross from byline", "Shoot more"]),
    ("AMR", &["Roam from position", "Cross from deep", "Dribble less"]),
    ("ST", &["Take more risks", "Shoot less", "Get further forward"]),
    ("DM", &["Tackle harder", "Press more", "Mark tighter"]),
    ("DCL", &["Take fewer risks", "Hold position"]),
    ("MCL", &["Press less", "Ease off tackles"]),
];

/// Tactic commands: read ones need no flag, the ones that change FM's tactic need `--yes`.
#[derive(Debug, Subcommand)]
pub enum TacticCmd {
    /// Dump TeamTacticReference props as FM holds them (default: the list the tactics screen reads).
    Dump {
        /// Prop ids to dump in full (up to 4000 chars each); none: the default list, 200 chars each.
        #[arg(value_name = "PROP")]
        props: Vec<i64>,
    },
    /// Snapshot every prop the tactics screen reads (from the `SEQ 1` log), or diff two snapshots.
    #[command(subcommand)]
    Snap(SnapCmd),
    /// Apply an app template to FM's active tactic (WRITES; `--new` creates a tactic first).
    Apply {
        /// Template id (`possession433`, `balanced4231`, ...).
        #[arg(value_name = "TEMPLATE_ID", default_value = DEFAULT_TEMPLATE)]
        template: String,
        /// Create a new tactic in FM first (it refuses when FM already has three).
        #[arg(long)]
        new: bool,
        /// Also set a fixed player-instruction table on some slots (keyed by in-possession code).
        #[arg(long)]
        pi: bool,
    },
    /// Show the active tactic's formation, or move a slot / change the mentality.
    #[command(subcommand)]
    Formation(FormationCmd),
    /// Set one slot's role (WRITES), then read both role lists back.
    Role {
        /// FM slot number (as `formation show` lists it).
        #[arg(value_name = "SLOT")]
        slot: i32,
        /// App role id (`bpgk`, `cb_ip`, ...) or numeric FM role bits (then `--name` is required).
        #[arg(value_name = "ROLE")]
        role: String,
        /// Set the out-of-possession role (default: in possession).
        #[arg(long)]
        oop: bool,
        /// Role name FM shows; defaults to the app role's English name.
        #[arg(long, value_name = "NAME")]
        name: Option<String>,
    },
    /// Set team instructions by app key = app option index, e.g. `ti dline=4 press_trap=0` (WRITES).
    Ti {
        /// One or more `KEY=VAL` (app team-instruction key, app option index).
        #[arg(required = true, value_name = "KEY=VAL")]
        settings: Vec<String>,
    },
}

/// `fmb tactic snap`.
#[derive(Debug, Subcommand)]
pub enum SnapCmd {
    /// Read every `TeamTacticReference` prop found in the plugin's seq log (needs `SEQ 1`) into a JSON file.
    Save {
        /// Snapshot file to write.
        #[arg(value_name = "FILE")]
        file: PathBuf,
        /// Read through the screen context (`READAT auto`) instead of plain `READ`.
        #[arg(long)]
        at: bool,
    },
    /// Print the props whose raw value differs between two snapshots.
    Diff {
        /// Earlier snapshot.
        #[arg(value_name = "A")]
        before: PathBuf,
        /// Later snapshot.
        #[arg(value_name = "B")]
        after: PathBuf,
    },
}

/// `fmb tactic formation`.
#[derive(Debug, Subcommand)]
pub enum FormationCmd {
    /// Show the tactic name, mentality and each slot's positions and player.
    Show,
    /// Move a slot to another position (WRITES), then show the result.
    Move {
        /// FM slot number.
        #[arg(value_name = "SLOT")]
        slot: i32,
        /// Target position: FM position bits (e.g. `4096`) or an app position code (`DCL`, `AML`, `ST`, ...).
        #[arg(value_name = "TO", value_parser = parse_position)]
        to: u64,
        /// Move the out-of-possession position (default: in possession).
        #[arg(long)]
        oop: bool,
    },
    /// Set the mentality (WRITES), then show the result.
    Mentality {
        /// Mentality number, 1 (Very Defensive) to 7 (Very Attacking).
        #[arg(value_name = "N", value_parser = clap::value_parser!(u32).range(1..=7))]
        number: u32,
        /// Mentality label FM shows (`Positive`, `Very Attacking`, ...).
        #[arg(value_name = "LABEL")]
        label: String,
    },
}

pub fn run(ctx: &mut Ctx, cmd: TacticCmd) -> Result<()> {
    match cmd {
        TacticCmd::Dump { props } => dump(ctx, props),
        TacticCmd::Snap(SnapCmd::Save { file, at }) => snap_save(ctx, &file, at),
        TacticCmd::Snap(SnapCmd::Diff { before, after }) => snap_diff(&before, &after),
        TacticCmd::Apply { template, new, pi } => apply(ctx, &template, new, pi),
        TacticCmd::Formation(f) => formation(ctx, f),
        TacticCmd::Role { slot, role, oop, name } => set_role(ctx, slot, &role, oop, name.as_deref()),
        TacticCmd::Ti { settings } => set_ti(ctx, &settings),
    }
}

// ---------------------------------------------------------------------------------------------
// shared helpers
// ---------------------------------------------------------------------------------------------

/// Reference type as `READ`/`SENDJ` spell it (`TeamTacticReference`, without the `FM.UI.` prefix).
fn ref_ty() -> &'static str {
    FmbIds::REF_TACTIC.strip_prefix("FM.UI.").unwrap_or(FmbIds::REF_TACTIC)
}

/// Pair string addressing the active tactic of the managed team.
fn tactic_pairs(ctx: &mut Ctx) -> Result<String> {
    Ok(FmbIds::tactic_pairs(ctx.context()?))
}

/// Raw records of `props`, in chunks of `SNAP_CHUNK`; a missing reply is an empty string.
fn read_props(ctx: &mut Ctx, pairs: &str, props: &[i64], at: Option<&str>) -> Result<Vec<String>> {
    let mut out = Vec::with_capacity(props.len());
    for chunk in props.chunks(SNAP_CHUNK) {
        let reqs: Vec<(&str, &str, i64)> = chunk.iter().map(|&p| (ref_ty(), pairs, p)).collect();
        let mut recs = proto::read_raw(ctx, &reqs, at, DUMP_TIMEOUT_MS)?;
        recs.resize(chunk.len(), String::new());
        out.extend(recs);
    }
    Ok(out)
}

/// First `n` characters of `s`.
fn truncate(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// `OK` or `OK <payload>`: how a write's reply is shown.
fn ok_text(payload: &str) -> String {
    if payload.is_empty() {
        "OK".to_string()
    } else {
        format!("OK {payload}")
    }
}

/// App position code (`DCL`, `AML`, ...) of FM position bits (side flags included), if there is one.
fn position_code(bits: u64) -> Option<String> {
    FmbIds::POS_BITS.iter().find_map(|&(_, base)| {
        [base.to_string(), format!("{base}L"), format!("{base}R")]
            .into_iter()
            .find(|code| FmbIds::ip_bits(code) == Some(bits))
    })
}

/// `TO` argument: FM position bits (decimal or `0x` hex) or an app position code (case-insensitive).
fn parse_position(s: &str) -> std::result::Result<u64, String> {
    let s = s.trim();
    let numeric = match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => s.parse::<u64>().ok(),
    };
    if let Some(bits) = numeric {
        return if bits == 0 { Err("position bits must not be 0".into()) } else { Ok(bits) };
    }
    FmbIds::ip_bits(&s.to_ascii_uppercase()).ok_or_else(|| {
        format!("`{s}` is neither FM position bits nor an app position code (GK, DR, DL, DCL, DCR, DM, MCL, MCR, ML, MR, AML, AMR, AMC, ST, ...)")
    })
}

// ---------------------------------------------------------------------------------------------
// dump
// ---------------------------------------------------------------------------------------------

/// `fmb tactic dump [PROP…]` (read-only).
fn dump(ctx: &mut Ctx, props: Vec<i64>) -> Result<()> {
    let custom = !props.is_empty();
    let props = if custom { props } else { DEFAULT_PROPS.to_vec() };
    let limit = if custom { 4000 } else { 200 };
    let pairs = tactic_pairs(ctx)?;
    let raws = read_props(ctx, &pairs, &props, None)?;
    for (prop, raw) in props.iter().zip(&raws) {
        println!("{}", dump_line(*prop, raw, limit));
    }
    Ok(())
}

/// `prop  <compact value>` (the raw text when it is not JSON), cut to `limit` characters.
fn dump_line(prop: i64, raw: &str, limit: usize) -> String {
    let shown = match proto::parse_json(raw) {
        Some(v) => proto::short(&v, Some(3)),
        None => proto::clean(raw),
    };
    format!("{prop:<11} {}", truncate(&shown, limit))
}

// ---------------------------------------------------------------------------------------------
// snap
// ---------------------------------------------------------------------------------------------

/// Distinct prop ids of every `TeamTacticReference|<pairs>|<prop>` in the seq log, in first-seen order.
fn seq_props(log: &str) -> Vec<String> {
    const NEEDLE: &str = "TeamTacticReference|";
    let mut props: Vec<String> = Vec::new();
    let mut pos = 0;
    while let Some(found) = log[pos..].find(NEEDLE) {
        let start = pos + found;
        let after = start + NEEDLE.len();
        // the pairs part: everything up to the next `|`
        let Some(bar) = log[after..].find('|') else { break };
        let digits_at = after + bar + 1;
        let digits = log[digits_at..].bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            pos = start + 1;
            continue;
        }
        let prop = &log[digits_at..digits_at + digits];
        if !props.iter().any(|p| p == prop) {
            props.push(prop.to_string());
        }
        pos = digits_at + digits;
    }
    props
}

/// `fmb tactic snap save FILE [--at]`: reads the game, writes only the local file.
fn snap_save(ctx: &mut Ctx, file: &Path, at: bool) -> Result<()> {
    let log_path = proto::seq_log_path()?;
    let log = proto::read_from(&log_path, 0)
        .map_err(|e| CliError(format!("{e} (the seq log needs `SEQ 1` while you browse the tactics screen)")))?;
    let ids: Vec<i64> = seq_props(&log).iter().filter_map(|p| p.parse().ok()).collect();
    if ids.is_empty() {
        return Err(CliError(format!(
            "no TeamTacticReference props in {}: switch `SEQ 1` on and open the tactics screen first",
            log_path.display()
        )));
    }
    let pairs = tactic_pairs(ctx)?;
    let raws = read_props(ctx, &pairs, &ids, at.then_some("auto"))?;
    let snapshot: Map<String, Value> =
        ids.iter().zip(raws).map(|(id, raw)| (id.to_string(), Value::String(raw))).collect();
    fs::write(file, serde_json::to_string(&snapshot)?)
        .map_err(|e| CliError(format!("{}: {e}", file.display())))?;
    println!("saved {} props", snapshot.len());
    Ok(())
}

fn load_snapshot(path: &Path) -> Result<Map<String, Value>> {
    let text = fs::read_to_string(path).map_err(|e| CliError(format!("{}: {e}", path.display())))?;
    serde_json::from_str(&text).map_err(|e| CliError(format!("{}: not a snapshot ({e})", path.display())))
}

/// How a snapshot value is shown: cleaned of control characters and cut to 400 characters.
fn snap_text(v: Option<&Value>) -> String {
    match v {
        None => "(missing)".to_string(),
        Some(Value::String(s)) => truncate(&proto::clean(s), 400),
        Some(other) => truncate(&other.to_string(), 400),
    }
}

/// One block per prop of `after` whose value differs in `before`, numeric props ascending.
fn diff_snapshots(before: &Map<String, Value>, after: &Map<String, Value>) -> Vec<String> {
    let mut keys: Vec<&String> = after.keys().collect();
    keys.sort_by_cached_key(|k| (k.parse::<u64>().ok(), (*k).clone()));
    keys.into_iter()
        .filter(|k| before.get(*k) != after.get(*k))
        .map(|k| {
            format!(
                "{k}\n  before {}\n  after  {}",
                snap_text(before.get(k)),
                snap_text(after.get(k))
            )
        })
        .collect()
}

/// `fmb tactic snap diff A B` (offline).
fn snap_diff(before: &Path, after: &Path) -> Result<()> {
    let blocks = diff_snapshots(&load_snapshot(before)?, &load_snapshot(after)?);
    if blocks.is_empty() {
        println!("no differences");
    }
    for block in blocks {
        println!("{block}");
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// apply
// ---------------------------------------------------------------------------------------------

/// The app tactic of template `id`; with `pi`, every slot gets the `PI_SET` instructions of its code.
fn template_tactic(id: &str, pi: bool) -> Result<Tactic> {
    let Some(template) = template_by_id(id) else {
        let valid: Vec<&str> = TEMPLATES.iter().map(|t| t.id).collect();
        return Err(CliError(format!("unknown template `{id}` (valid: {})", valid.join(", "))));
    };
    let mut tactic = tactic_from_template(template);
    if pi {
        for slot in &mut tactic.slots {
            slot.pis = PI_SET
                .iter()
                .find(|(code, _)| *code == slot.ip_code)
                .map(|(_, names)| names.iter().map(|n| n.to_string()).collect())
                .unwrap_or_default();
        }
    }
    Ok(tactic)
}

/// `template <id> <ip form> / <oop form> <mentality> | slots <code>:<ip role>/<oop role> …`
fn template_header(id: &str, t: &Tactic) -> String {
    let slots: Vec<String> = t.slots.iter().map(|s| format!("{}:{}/{}", s.ip_code, s.ip, s.oop)).collect();
    format!(
        "template {id} {} / {} {} | slots {}",
        t.ip_form,
        t.oop_form,
        t.ment.as_str(),
        slots.join(" ")
    )
}

/// `FM now: <slot>:<ip bits> ip=<ip role> oop=<oop role> | …`
fn slots_line(slots: &[ta_core::types::BridgeTacticSlotInfo]) -> String {
    let role = |r: Option<u64>| r.map_or_else(|| "-".to_string(), |r| r.to_string());
    let parts: Vec<String> = slots
        .iter()
        .map(|s| format!("{}:{} ip={} oop={}", s.slot, s.ip, role(s.ip_role), role(s.oop_role)))
        .collect();
    format!("FM now: {}", parts.join(" | "))
}

/// `fmb tactic apply [TEMPLATE_ID] [--new] [--pi]` (WRITES).
fn apply(ctx: &mut Ctx, template: &str, new: bool, pi: bool) -> Result<()> {
    ctx.require_yes(if new {
        "create a new tactic in FM and apply a template to it"
    } else {
        "overwrite FM's active tactic with a template"
    })?;
    let tactic = template_tactic(template, pi)?;
    println!("{}", template_header(template, &tactic));
    let lines = ctx
        .fmb
        .apply_tactic(&tactic, &[], ApplyTacticOptions { create: new }, |step| println!("  .. {step}"))?;
    println!("{}", lines.join("\n"));
    let c = ctx.context()?;
    let after = ctx.fmb.read_tactic_slots(c)?;
    println!("{}", slots_line(&after));
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// formation
// ---------------------------------------------------------------------------------------------

/// One slot of FM's tactic as `formation show` reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SlotView {
    slot: i32,
    ip: Option<u64>,
    oop: Option<u64>,
    person: Option<i64>,
}

fn parse_slots(list: Option<&Value>) -> Vec<SlotView> {
    Fmb::items(list)
        .into_iter()
        .map(|r| SlotView {
            slot: Fmb::num_i32(Fmb::field(Some(r), FmbIds::TACTIC_SLOT_IDX), -1),
            ip: Fmb::num_u64(Fmb::field(Some(r), FmbIds::TACTIC_IP_POS)),
            oop: Fmb::num_u64(Fmb::field(Some(r), FmbIds::TACTIC_OOP_POS)),
            person: Fmb::pair_opt(Fmb::field(Some(r), FmbIds::KEY_PERSON), FmbIds::KEY_PERSON_ID),
        })
        .collect()
}

/// `  slot 3  IP 128 (DM)  OOP 128 (DM)  person 77`
fn slot_line(s: &SlotView) -> String {
    let pos = |p: Option<u64>| match p {
        Some(bits) => match position_code(bits) {
            Some(code) => format!("{bits} ({code})"),
            None => bits.to_string(),
        },
        None => "-".to_string(),
    };
    let person = s.person.map_or_else(|| "-".to_string(), |p| p.to_string());
    format!("  slot {}  IP {}  OOP {}  person {person}", s.slot, pos(s.ip), pos(s.oop))
}

/// `<name> | mentality <JSON array of the mentality record's values>`
fn name_line(name: Option<&Value>, mentality: Option<&Value>) -> String {
    let name = name.and_then(Value::as_str).map(proto::text).unwrap_or_else(|| "?".to_string());
    let values: Vec<&Value> = mentality
        .and_then(|m| m.get("entries"))
        .and_then(Value::as_array)
        .map(|entries| entries.iter().filter_map(|e| e.get(2)).collect())
        .unwrap_or_default();
    format!("{name} | mentality {}", serde_json::to_string(&values).unwrap_or_default())
}

/// Reads and prints the formation view; returns the slots.
fn show(ctx: &mut Ctx, pairs: &str) -> Result<Vec<SlotView>> {
    let ty = ref_ty();
    let res = ctx.fmb.read(&[
        (ty, pairs, FmbIds::TACTIC_SLOTS),
        (ty, pairs, FmbIds::TACTIC_MENTALITY),
        (ty, pairs, FmbIds::TACTIC_NAME),
    ])?;
    let get = |i: usize| res.get(i).and_then(Option::as_ref);
    println!("{}", name_line(get(2), get(1)));
    let slots = parse_slots(get(0));
    for s in &slots {
        println!("{}", slot_line(s));
    }
    Ok(slots)
}

/// Pause, then print the view again.
fn show_after(ctx: &mut Ctx, pairs: &str) -> Result<()> {
    ctx.sleep_ms(SETTLE_MS);
    println!("after:");
    show(ctx, pairs)?;
    Ok(())
}

/// Current position bits of `slot` (in possession or out of possession).
fn current_position(slots: &[SlotView], slot: i32, in_possession: bool) -> Result<u64> {
    let view = slots
        .iter()
        .find(|s| s.slot == slot)
        .ok_or_else(|| CliError(format!("FM's tactic has no slot {slot}")))?;
    let side = if in_possession { "in-possession" } else { "out-of-possession" };
    (if in_possession { view.ip } else { view.oop })
        .ok_or_else(|| CliError(format!("slot {slot} has no {side} position")))
}

fn formation(ctx: &mut Ctx, cmd: FormationCmd) -> Result<()> {
    match cmd {
        FormationCmd::Show => {
            let pairs = tactic_pairs(ctx)?;
            show(ctx, &pairs)?;
        }
        FormationCmd::Move { slot, to, oop } => {
            ctx.require_yes("move a slot of FM's active tactic")?;
            let pairs = tactic_pairs(ctx)?;
            let slots = show(ctx, &pairs)?;
            let from = current_position(&slots, slot, !oop)?;
            let rec = proto::move_record(slot, from, to, !oop);
            let reply = ctx.fmb.send(FmbIds::TACTIC_MOVE, ref_ty(), &pairs, &rec)?;
            println!("move {slot} {from} -> {to} {}", ok_text(&reply));
            show_after(ctx, &pairs)?;
        }
        FormationCmd::Mentality { number, label } => {
            ctx.require_yes("change the mentality of FM's active tactic")?;
            let pairs = tactic_pairs(ctx)?;
            show(ctx, &pairs)?;
            let value = proto::dyn_ref(vec![
                proto::dyn_num(FmbIds::KEY_NUMBER, number),
                proto::dyn_str(FmbIds::KEY_PAYLOAD, &label),
            ]);
            let reply = ctx.fmb.write(ref_ty(), &pairs, FmbIds::TACTIC_MENTALITY, &value)?;
            println!("mentality {}", ok_text(&reply));
            show_after(ctx, &pairs)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// role
// ---------------------------------------------------------------------------------------------

/// FM role bits and display name of `role`: an app role id (`FmbIds::role_spec`) or numeric bits plus `--name`.
fn resolve_role(role: &str, name: Option<&str>) -> Result<(u64, String)> {
    if let Ok(bits) = role.parse::<u64>() {
        let name = name.ok_or_else(|| CliError("a numeric role needs --name (the role name FM shows)".into()))?;
        return Ok((bits, name.to_string()));
    }
    let spec = FmbIds::role_spec(role).ok_or_else(|| {
        let ids: Vec<&str> = FmbIds::TACTIC_ROLES.iter().map(|r| r.id).collect();
        CliError(format!("unknown role `{role}` (app role ids: {}; or numeric FM role bits with --name)", ids.join(", ")))
    })?;
    Ok((spec.bits, name.unwrap_or(spec.en_name).to_string()))
}

/// `slot N: IP role <bits> | OOP role <bits without side flags> (raw <bits>)`
fn role_line(slot: i32, ip_role: Option<u64>, oop_raw: Option<u64>) -> String {
    let show = |v: Option<u64>| v.map_or_else(|| "?".to_string(), |v| v.to_string());
    let oop = show(oop_raw.map(|raw| raw & !FmbIds::TACTIC_OOP_ROLE_SIDE_MASK));
    format!("slot {slot}: IP role {} | OOP role {oop} (raw {})", show(ip_role), show(oop_raw))
}

/// Role bits of `slot` in one role list (`key` is the record's role key).
fn role_of(list: Option<&Value>, slot: i32, key: i64) -> Option<Option<u64>> {
    Fmb::items(list)
        .into_iter()
        .find(|r| Fmb::num_i32(Fmb::field(Some(r), FmbIds::TACTIC_SLOT_IDX), -1) == slot)
        .map(|r| Fmb::num_u64(Fmb::field(Some(r), key)))
}

/// `fmb tactic role SLOT ROLE [--oop] [--name NAME]` (WRITES).
fn set_role(ctx: &mut Ctx, slot: i32, role: &str, oop: bool, name: Option<&str>) -> Result<()> {
    ctx.require_yes("change a slot's role in FM's active tactic")?;
    if slot < 0 {
        return Err(CliError(format!("slot must not be negative (got {slot})")));
    }
    let (bits, name) = resolve_role(role, name)?;
    let pairs = tactic_pairs(ctx)?;
    let rec = proto::set_role_record(slot, bits, &name, !oop);
    let reply = ctx.fmb.send(FmbIds::TACTIC_SET_ROLE, ref_ty(), &pairs, &rec)?;
    println!("send {}", ok_text(&reply));
    ctx.sleep_ms(SETTLE_MS);
    let ty = ref_ty();
    let res = ctx.fmb.read(&[(ty, &pairs, FmbIds::TACTIC_IP_ROLES), (ty, &pairs, FmbIds::TACTIC_OOP_ROLES)])?;
    let get = |i: usize| res.get(i).and_then(Option::as_ref);
    let ip = role_of(get(0), slot, FmbIds::TACTIC_IP_ROLE);
    let oop_raw = role_of(Fmb::field(get(1), FmbIds::TACTIC_OOP_ROLE_LIST), slot, FmbIds::TACTIC_OOP_ROLE);
    if ip.is_none() && oop_raw.is_none() {
        return Err(CliError(format!("slot {slot} is in neither of FM's role lists")));
    }
    println!("{}", role_line(slot, ip.flatten(), oop_raw.flatten()));
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// ti
// ---------------------------------------------------------------------------------------------

/// One validated `KEY=VAL` team-instruction setting.
#[derive(Debug, PartialEq, Eq)]
struct TiSetting {
    /// FM instruction id.
    fm_id: i64,
    /// `‹` presses that bring FM's option back to the first one.
    fm_count: usize,
    /// `›` presses from the first option to the wanted one.
    target: usize,
    /// App instruction name.
    name: &'static str,
    /// App option label.
    label: &'static str,
}

/// Parses `KEY=VAL` (app key = app option index) against the app and FM tables.
fn parse_ti(arg: &str) -> Result<TiSetting> {
    let (key, val) = arg
        .split_once('=')
        .ok_or_else(|| CliError(format!("`{arg}`: expected KEY=VAL (app team-instruction key = app option index)")))?;
    let (key, val) = (key.trim(), val.trim());
    let (Some(spec), Some(def)) = (FmbIds::ti_spec(key), ti_by_key(key)) else {
        let keys: Vec<&str> = FmbIds::TACTIC_TIS.iter().map(|t| t.key).collect();
        return Err(CliError(format!("unknown team instruction `{key}` (valid: {})", keys.join(", "))));
    };
    let index: usize = val
        .parse()
        .map_err(|_| CliError(format!("`{arg}`: the value must be an option index (0..{})", def.opts.len() - 1)))?;
    let label = ti_label(key, index).ok_or_else(|| {
        let opts: Vec<String> = def.opts.iter().enumerate().map(|(i, o)| format!("{i}={o}")).collect();
        CliError(format!("`{arg}`: option {index} is out of range ({})", opts.join(", ")))
    })?;
    let target = spec.map.get(index).copied().flatten().ok_or_else(|| {
        CliError(format!("`{arg}`: FM has no equivalent of option {index} ({label}) for {}", def.name))
    })?;
    Ok(TiSetting { fm_id: spec.fm_id, fm_count: spec.fm_count, target, name: def.name, label })
}

/// `fmb tactic ti KEY=VAL…` (WRITES): `‹` to the first option, then `›` to the target, 150 ms apart.
fn set_ti(ctx: &mut Ctx, settings: &[String]) -> Result<()> {
    ctx.require_yes("change team instructions of FM's active tactic")?;
    let parsed = settings.iter().map(|s| parse_ti(s)).collect::<Result<Vec<_>>>()?;
    let pairs = tactic_pairs(ctx)?;
    for s in parsed {
        let id = json!(["SI.Core.DynamicNumber", s.fm_id.to_string()]);
        for _ in 0..s.fm_count {
            ctx.fmb.send(FmbIds::TACTIC_TI_PREV, ref_ty(), &pairs, &id)?;
            ctx.sleep_ms(TI_PRESS_MS);
        }
        for _ in 0..s.target {
            ctx.fmb.send(FmbIds::TACTIC_TI_NEXT, ref_ty(), &pairs, &id)?;
            ctx.sleep_ms(TI_PRESS_MS);
        }
        println!("{:<TI_NAME_WIDTH$} → {}", s.name, s.label);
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
        c: TacticCmd,
    }

    fn parse(args: &[&str]) -> std::result::Result<TacticCmd, clap::Error> {
        let mut v = vec!["w"];
        v.extend_from_slice(args);
        W::try_parse_from(v).map(|w| w.c)
    }

    #[test]
    fn parses_dump() {
        assert!(matches!(parse(&["dump"]).unwrap(), TacticCmd::Dump { props } if props.is_empty()));
        match parse(&["dump", "1919628150", "1851878757"]).unwrap() {
            TacticCmd::Dump { props } => assert_eq!(props, [1_919_628_150, 1_851_878_757]),
            other => panic!("{other:?}"),
        }
        assert!(parse(&["dump", "abc"]).is_err());
    }

    #[test]
    fn parses_snap() {
        match parse(&["snap", "save", "a.json", "--at"]).unwrap() {
            TacticCmd::Snap(SnapCmd::Save { file, at }) => assert_eq!((file, at), (PathBuf::from("a.json"), true)),
            other => panic!("{other:?}"),
        }
        match parse(&["snap", "diff", "a", "b"]).unwrap() {
            TacticCmd::Snap(SnapCmd::Diff { before, after }) => {
                assert_eq!((before, after), (PathBuf::from("a"), PathBuf::from("b")));
            }
            other => panic!("{other:?}"),
        }
        assert!(parse(&["snap", "diff", "a"]).is_err());
        assert!(parse(&["snap"]).is_err());
    }

    #[test]
    fn parses_apply() {
        match parse(&["apply"]).unwrap() {
            TacticCmd::Apply { template, new, pi } => assert_eq!((template.as_str(), new, pi), ("possession433", false, false)),
            other => panic!("{other:?}"),
        }
        match parse(&["apply", "wb3421", "--new", "--pi"]).unwrap() {
            TacticCmd::Apply { template, new, pi } => assert_eq!((template.as_str(), new, pi), ("wb3421", true, true)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parses_formation() {
        assert!(matches!(parse(&["formation", "show"]).unwrap(), TacticCmd::Formation(FormationCmd::Show)));
        match parse(&["formation", "move", "3", "DCL", "--oop"]).unwrap() {
            TacticCmd::Formation(FormationCmd::Move { slot, to, oop }) => {
                assert_eq!((slot, to, oop), (3, FmbIds::ip_bits("DCL").unwrap(), true));
            }
            other => panic!("{other:?}"),
        }
        match parse(&["formation", "move", "3", "4096"]).unwrap() {
            TacticCmd::Formation(FormationCmd::Move { to, oop, .. }) => assert_eq!((to, oop), (4096, false)),
            other => panic!("{other:?}"),
        }
        assert!(parse(&["formation", "move", "3", "nowhere"]).is_err());
        match parse(&["formation", "mentality", "5", "Positive"]).unwrap() {
            TacticCmd::Formation(FormationCmd::Mentality { number, label }) => assert_eq!((number, label.as_str()), (5, "Positive")),
            other => panic!("{other:?}"),
        }
        assert!(parse(&["formation", "mentality", "8", "x"]).is_err());
        assert!(parse(&["formation", "mentality", "0", "x"]).is_err());
    }

    #[test]
    fn parses_role_and_ti() {
        match parse(&["role", "4", "bpgk", "--oop", "--name", "Sweeper"]).unwrap() {
            TacticCmd::Role { slot, role, oop, name } => {
                assert_eq!((slot, role.as_str(), oop, name.as_deref()), (4, "bpgk", true, Some("Sweeper")));
            }
            other => panic!("{other:?}"),
        }
        assert!(parse(&["role", "4"]).is_err());
        match parse(&["ti", "dline=4", "press_trap=0"]).unwrap() {
            TacticCmd::Ti { settings } => assert_eq!(settings, ["dline=4", "press_trap=0"]),
            other => panic!("{other:?}"),
        }
        assert!(parse(&["ti"]).is_err());
        assert!(parse(&["frobnicate"]).is_err());
    }

    #[test]
    fn default_props_are_distinct() {
        let mut ids = DEFAULT_PROPS.to_vec();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!((n, ids.len()), (84, 84));
    }

    #[test]
    fn seq_props_scans_distinct_props_in_order() {
        let log = "12:00 READ FM.UI.TeamTacticReference|825307168=126;1198877028=1|1919628150 ok\n\
                   READ FM.UI.TeamTacticReference|825307168=126|1851878757 FM.UI.TeamTacticReference|x=1|1919628150\n\
                   FM.UI.TeamTrainingReference|a=1|777 FM.UI.TeamTacticReference|a=1|notdigits\n\
                   FM.UI.TeamTacticReference|b=2|42";
        assert_eq!(seq_props(log), ["1919628150", "1851878757", "42"]);
        assert!(seq_props("nothing here").is_empty());
        assert!(seq_props("TeamTacticReference|no closing bar").is_empty());
    }

    #[test]
    fn seq_props_pairs_may_span_lines_like_the_script_regex() {
        // `[^|]*` also matches newlines: a needle without its own prop digits reaches into the next `|`
        assert_eq!(seq_props("TeamTacticReference|a=1\nTeamTacticReference|b=2|55"), ["55"]);
        assert!(seq_props("TeamTacticReference|x|y|z|77").is_empty());
    }

    fn snap(pairs: &[(&str, &str)]) -> Map<String, Value> {
        pairs.iter().map(|(k, v)| (k.to_string(), Value::String(v.to_string()))).collect()
    }

    #[test]
    fn diff_lists_changed_and_new_props_numerically() {
        let a = snap(&[("10", "x"), ("9", "same"), ("2", "old")]);
        let b = snap(&[("10", "y"), ("9", "same"), ("2", "new"), ("5", "added")]);
        let d = diff_snapshots(&a, &b);
        assert_eq!(
            d,
            [
                "2\n  before old\n  after  new",
                "5\n  before (missing)\n  after  added",
                "10\n  before x\n  after  y",
            ]
        );
        assert!(diff_snapshots(&b, &b).is_empty());
        // props only in `before` are not reported (as the script)
        assert!(diff_snapshots(&b, &a).iter().all(|l| !l.starts_with("5\n")));
    }

    #[test]
    fn diff_cuts_values_at_400_chars_and_cleans_controls() {
        let long = "a".repeat(500);
        let d = diff_snapshots(&snap(&[("1", "x\u{1}y")]), &snap(&[("1", long.as_str())]));
        assert_eq!(d.len(), 1);
        assert!(d[0].contains("before x y"), "{}", d[0]);
        assert!(d[0].ends_with(&format!("after  {}", "a".repeat(400))));
    }

    #[test]
    fn position_parsing_and_naming() {
        assert_eq!(parse_position("4096"), Ok(4096));
        assert_eq!(parse_position("0x1000"), Ok(4096));
        assert_eq!(parse_position("dcl"), Ok(16 + FmbIds::TACTIC_LEFT));
        assert_eq!(parse_position("ST"), Ok(16_384));
        assert!(parse_position("0").is_err());
        assert!(parse_position("XX").is_err());
        assert_eq!(position_code(16 + FmbIds::TACTIC_RIGHT).as_deref(), Some("DCR"));
        assert_eq!(position_code(128).as_deref(), Some("DM"));
        assert_eq!(position_code(3), None);
    }

    #[test]
    fn dump_line_shortens_values() {
        let raw = r#"{"type":"T","entries":[[1,"x","5"]]}"#;
        assert_eq!(dump_line(1162170689, raw, 200), "1162170689  {1:\"5\"}");
        assert_eq!(dump_line(7, "not json", 200), "7           not json");
        assert_eq!(dump_line(7, "abcdef", 3), "7           abc");
        let list = r#"[["T",1],["T",2],["T",3],["T",4]]"#;
        assert_eq!(dump_line(1, list, 200), "1           [4: 1, 2, 3, …]");
    }

    #[test]
    fn template_tactics() {
        let t = template_tactic("possession433", false).unwrap();
        assert!(t.slots.iter().all(|s| s.pis.is_empty()));
        assert_eq!(t.slots.len(), 11);
        let header = template_header("possession433", &t);
        assert!(header.starts_with("template possession433 4-3-3 DM Wide / 4-1-4-1 DM Wide Positive | slots GK:"), "{header}");
        let t = template_tactic("possession433", true).unwrap();
        let st = t.slots.iter().find(|s| s.ip_code == "ST").unwrap();
        assert_eq!(st.pis, ["Take more risks", "Shoot less", "Get further forward"]);
        assert!(t.slots.iter().find(|s| s.ip_code == "GK").unwrap().pis.is_empty());
        let err = template_tactic("nope", false).unwrap_err().to_string();
        assert!(err.contains("unknown template `nope`") && err.contains("wb3421"), "{err}");
    }

    #[test]
    fn pi_table_names_are_known_except_hold_position() {
        let unknown: Vec<&str> = PI_SET
            .iter()
            .flat_map(|(_, names)| names.iter().copied())
            .filter(|n| FmbIds::pi_spec(n).is_none())
            .collect();
        assert_eq!(unknown, ["Hold position"]);
        // every code of the table is a slot of the default template
        let t = template_tactic(DEFAULT_TEMPLATE, false).unwrap();
        for (code, _) in PI_SET {
            assert!(t.slots.iter().any(|s| s.ip_code == *code), "{code}");
        }
    }

    #[test]
    fn role_resolution() {
        let (bits, name) = resolve_role("bpgk", None).unwrap();
        assert_eq!((bits, name.as_str()), (4096, "Ball-Playing Goalkeeper"));
        assert_eq!(resolve_role("bpgk", Some("Mine")).unwrap().1, "Mine");
        assert_eq!(resolve_role("32768", Some("X")).unwrap(), (32_768, "X".to_string()));
        assert!(resolve_role("32768", None).unwrap_err().to_string().contains("--name"));
        assert!(resolve_role("zzz", None).unwrap_err().to_string().contains("unknown role `zzz`"));
    }

    #[test]
    fn role_line_strips_oop_side_flags() {
        let raw = 1_048_576 | FmbIds::TACTIC_OOP_ROLE_SIDE_MASK;
        assert_eq!(
            role_line(3, Some(32), Some(raw)),
            format!("slot 3: IP role 32 | OOP role 1048576 (raw {raw})")
        );
        assert_eq!(role_line(3, None, None), "slot 3: IP role ? | OOP role ? (raw ?)");
    }

    #[test]
    fn ti_settings() {
        let s = parse_ti("dline=4").unwrap();
        let spec = FmbIds::ti_spec("dline").unwrap();
        assert_eq!((s.fm_id, s.fm_count, s.target), (spec.fm_id, spec.fm_count, 4));
        assert_eq!(s.name, "Defensive Line");
        // `reception` maps app index 0 to FM option 2
        assert_eq!(parse_ti("reception=0").unwrap().target, 2);
        let e = |a: &str| parse_ti(a).unwrap_err().to_string();
        assert!(e("dline").contains("KEY=VAL"));
        assert!(e("nope=1").contains("unknown team instruction `nope`"));
        assert!(e("dline=x").contains("option index"));
        assert!(e("dline=9").contains("out of range"));
        // `set_pieces` option 1 (Balanced) has no FM equivalent
        assert!(e("set_pieces=1").contains("no equivalent"));
    }
}
