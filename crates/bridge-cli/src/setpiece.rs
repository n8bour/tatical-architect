//! `fmb setpiece …`: inspect and drive FM's Tactics › Set Pieces screen (corner routines, tabs, slot moves).
//!
//! Screen-scoped properties are read with `READAT auto` (the screen has to be open in FM). Everything that
//! changes the game (`slot`, `move`, `tab`, `tabs`, `view 2`, `routine`) needs `--yes`.

use crate::ctx::{Ctx, Fmb};
use crate::error::{CliError, Result};
use crate::proto::{self, core_record, dyn_entry, dyn_num, dyn_ref, dyn_str};
use clap::{Args, Subcommand};
use serde_json::Value;
use std::collections::HashMap;
use ta_core::live::FmbIds;
use ta_core::types::{
    BridgeContext, BridgeRoutine, BridgeRoutineOption, BridgeRoutineSlot, CornerTaker, Player,
    PlayerMeta, SetPiecePlan, SetPieceRole,
};

/// Reference type of every set-piece read/event (`FM.UI.SetPieceReference`).
const REF: &str = "SetPieceReference";
/// Data index that selects the Set Pieces view FM's engine context shows: `1` attacking, `2` defending
/// (`SETDATA 7600:4 ["SI.Core.DynamicNumber","<view>"]`). `FmbIds` has no data indexes.
const SP_VIEW_DATA: &str = "7600:4";
/// Third flag of the slot-move event (`SP_TODO_SLOT_MOVE`), `0` in every captured event; its meaning is unknown.
/// `FmbIds` lacks it (it only knows the first two flags, `TACTIC_MOVE_IP` / `TACTIC_MOVE_SLOT`).
const SP_MOVE_FLAG_EXTRA: i64 = 877_999_731;
/// Settle time after a routine event before the read-back.
const SETTLE_MS: u64 = 800;
/// Settle time after switching the engine view.
const VIEW_SETTLE_MS: u64 = 300;
/// Settle time between the tab switches of `tabs`.
const TAB_SETTLE_MS: u64 = 1_500;
/// The tab switches `tabs` walks through: (tab number, label).
const TABS: [(i32, &str); 3] = [(1, "Shooting Range"), (2, "Attacking Third"), (0, "Corners")];
/// Role keys the `routine` test plan hands to FM's attacking-corner slots, in slot order.
const ATT_KEYS: [&str; 9] = ["far", "near", "centre", "spot", "edge", "short", "back0", "back1", "back2"];
/// Role keys the `routine` test plan hands to FM's defending-corner slots, in slot order.
const DEF_KEYS: [&str; 8] = ["zn", "zc", "zf", "m0", "m1", "de", "o0", "o1"];
/// First fake unique id of the `routine` test plan (`FAKE_UID_BASE + slot index`).
const FAKE_UID_BASE: usize = 900_000;
const NOT_OPEN: &str = "Set Pieces screen not open in FM (open Tactics › Set Pieces › Corners)";

/// Set Pieces screen tools.
#[derive(Debug, Subcommand)]
pub enum SetPieceCmd {
    /// Print the routine of the open Set Pieces screen: kind, side, groups and each slot's name=option(id)
    Show {
        /// Also list the options of the first slot of every group
        #[arg(long)]
        options: bool,
    },
    /// One-line state: routine kind/side, the open tab and the screen flag
    State,
    /// Switch the Set Pieces tab (WRITEUI), e.g. `tab 1 "Shooting Range"`
    Tab {
        /// Tab number (0 = Corners, 1 = Shooting Range, 2 = Attacking Third)
        number: i32,
        /// Tab label FM shows
        label: String,
    },
    /// Walk the tabs Shooting Range, Attacking Third, Corners, printing the state after each
    Tabs,
    /// Set one routine slot's instruction (SENDJ) and print the read-back of every slot
    Slot {
        /// Group number of the slot (see `show`)
        group: i32,
        /// Slot number inside the group
        slot: i32,
        /// Option id to select (see `show --options`)
        option: i32,
        /// Option label FM shows
        label: String,
        /// Routine kind: 5 attacking corner, 0 defending corner
        #[arg(long, default_value_t = FmbIds::SP_KIND_ATT_CORNER)]
        kind: i32,
    },
    /// Move a slot to another group or slot (SENDJ) and print the read-back of every group
    Move {
        /// Group number of the slot to move
        src_group: i32,
        /// Slot number of the slot to move
        src_slot: i32,
        /// Where to move it
        #[command(subcommand)]
        to: MoveTarget,
    },
    /// Print the routine of view 1 (attacking, read only) or 2 (defending; switches the engine view and restores it)
    View {
        /// 1 = attacking, 2 = defending
        #[arg(value_parser = ["1", "2"])]
        view: String,
        /// Also list the options of the first slot of every group
        #[arg(long)]
        options: bool,
    },
    /// End-to-end corner routine test: apply a fake plan to the open screen, read it back, restore the original
    Routine(RoutineArgs),
}

/// Destination of `move`.
#[derive(Debug, Subcommand)]
pub enum MoveTarget {
    /// Move the slot into another group
    Group {
        /// Destination group number
        dst_group: i32,
    },
    /// Move the slot onto a slot of a group
    Slot {
        /// Destination group number
        dst_group: i32,
        /// Destination slot number
        dst_slot: i32,
    },
}

/// Options of `routine`.
#[derive(Debug, Args)]
pub struct RoutineArgs {
    /// Leave the applied plan in FM instead of restoring every slot's original instruction
    #[arg(long)]
    keep: bool,
}

pub fn run(ctx: &mut Ctx, cmd: SetPieceCmd) -> Result<()> {
    match cmd {
        SetPieceCmd::Show { options } => show(ctx, options),
        SetPieceCmd::State => {
            println!("{}", state(ctx)?);
            Ok(())
        }
        SetPieceCmd::Tab { number, label } => {
            ctx.require_yes("switch the Set Pieces tab")?;
            println!("{}", tab(ctx, number, &label)?);
            Ok(())
        }
        SetPieceCmd::Tabs => tabs(ctx),
        SetPieceCmd::Slot { group, slot, option, label, kind } => {
            ctx.require_yes("set a set-piece routine slot's instruction")?;
            slot_cmd(ctx, kind, group, slot, option, &label)
        }
        SetPieceCmd::Move { src_group, src_slot, to } => {
            ctx.require_yes("move a set-piece routine slot")?;
            move_cmd(ctx, src_group, src_slot, &to)
        }
        SetPieceCmd::View { view, options } => {
            if view != "1" {
                ctx.require_yes("switch FM's Set Pieces view to defending (and back)")?;
            }
            print_show(&read_view(ctx, &view)?, options);
            Ok(())
        }
        SetPieceCmd::Routine(RoutineArgs { keep }) => {
            ctx.require_yes("apply a test corner plan to the Set Pieces screen (and restore it)")?;
            routine(ctx, keep)
        }
    }
}

// ---- decoding of the raw `SetPieceReference` routine record ----

/// Display text of an optional JSON value (strings unquoted, missing = `?`).
fn plain(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(other) => other.to_string(),
        None => "?".into(),
    }
}

/// Every group of the routine: the in-box groups, then the out-box groups.
fn groups(r: &Value) -> Vec<&Value> {
    let mut g = Fmb::items(Fmb::field(Some(r), FmbIds::SP_ROUTINE_IN_BOX));
    g.extend(Fmb::items(Fmb::field(Some(r), FmbIds::SP_ROUTINE_OUT_BOX)));
    g
}

fn slots_of(group: &Value) -> Vec<&Value> {
    Fmb::items(Fmb::field(Some(group), FmbIds::SP_ROUTINE_SLOTS))
}

/// Label FM shows for an option record (`{payload: label, number: {option: id}}`).
fn option_label(rec: Option<&Value>) -> String {
    plain(Fmb::field(rec, FmbIds::KEY_PAYLOAD))
}

fn option_id(rec: Option<&Value>) -> String {
    plain(Fmb::field(Fmb::field(rec, FmbIds::KEY_NUMBER), FmbIds::SP_ROUTINE_OPTION))
}

/// `show`/`view` rendering of the routine record, one entry per output line.
fn show_lines(r: &Value, options: bool) -> Vec<String> {
    let mut out = vec![format!(
        "kind {} att/def {}",
        plain(Fmb::field(Some(r), FmbIds::SP_ROUTINE_KIND)),
        plain(Fmb::field(Some(r), FmbIds::SP_ROUTINE_SIDE))
    )];
    for g in groups(r) {
        let slots = slots_of(g);
        let described: Vec<String> = slots
            .iter()
            .map(|s| {
                let cur = Fmb::field(Some(s), FmbIds::SP_ROUTINE_CURRENT);
                format!(
                    "{}={}({})",
                    plain(Fmb::field(Some(s), FmbIds::SP_ROUTINE_NAME)),
                    option_label(cur),
                    option_id(cur)
                )
            })
            .collect();
        let body = if described.is_empty() { "(empty)".to_string() } else { described.join(" | ") };
        out.push(format!(" group {} {body}", plain(Fmb::field(Some(g), FmbIds::SP_ROUTINE_GROUP))));
        if let (true, Some(first)) = (options, slots.first()) {
            let opts: Vec<String> = Fmb::items(Fmb::field(Some(first), FmbIds::SP_ROUTINE_OPTIONS))
                .into_iter()
                .map(|o| {
                    let item = Fmb::field(Some(o), FmbIds::SP_ROUTINE_OPT_ITEM);
                    format!("{}={}", option_label(item), option_id(item))
                })
                .collect();
            out.push(format!("   options: {}", opts.join(" ; ")));
        }
    }
    out
}

/// `slot` read-back: one `group G slot S name | label` line per slot.
fn slot_lines(r: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for g in groups(r) {
        for s in slots_of(g) {
            out.push(format!(
                "group {} slot {} {} | {}",
                plain(Fmb::field(Some(g), FmbIds::SP_ROUTINE_GROUP)),
                plain(Fmb::field(Some(s), FmbIds::SP_ROUTINE_SLOT)),
                plain(Fmb::field(Some(s), FmbIds::SP_ROUTINE_NAME)),
                option_label(Fmb::field(Some(s), FmbIds::SP_ROUTINE_CURRENT)),
            ));
        }
    }
    out
}

/// `move` read-back: one `group G name=label | …` line per group.
fn group_lines(r: &Value) -> Vec<String> {
    groups(r)
        .into_iter()
        .map(|g| {
            let slots: Vec<String> = slots_of(g)
                .iter()
                .map(|s| {
                    format!(
                        "{}={}",
                        plain(Fmb::field(Some(s), FmbIds::SP_ROUTINE_NAME)),
                        option_label(Fmb::field(Some(s), FmbIds::SP_ROUTINE_CURRENT))
                    )
                })
                .collect();
            let body = if slots.is_empty() { "(empty)".to_string() } else { slots.join(" | ") };
            format!("group {} {body}", plain(Fmb::field(Some(g), FmbIds::SP_ROUTINE_GROUP)))
        })
        .collect()
}

// ---- reads ----

/// The raw routine record of the open Set Pieces screen (`READAT auto`).
fn read_routine_value(ctx: &mut Ctx) -> Result<Value> {
    let c = ctx.context()?;
    let pairs = FmbIds::sp_pairs(c);
    let res = ctx.fmb.read_at(&[(REF, &pairs, FmbIds::SP_ROUTINE_PROP)], Some("auto"))?;
    res.into_iter()
        .next()
        .flatten()
        .ok_or_else(|| CliError(format!("no routine data: {NOT_OPEN}")))
}

/// `READAT auto` of the routine for view `"1"` (attacking) or `"2"` (defending, via `SETDATA 7600:4`).
/// The engine view is always switched back to 1, even when the read fails.
fn read_view(ctx: &mut Ctx, view: &str) -> Result<Value> {
    if view == "1" {
        return read_routine_value(ctx);
    }
    let read = set_view(ctx, view).and_then(|()| {
        ctx.sleep_ms(VIEW_SETTLE_MS);
        read_routine_value(ctx)
    });
    let restored = set_view(ctx, "1");
    let value = read?;
    restored?;
    Ok(value)
}

fn set_view(ctx: &mut Ctx, view: &str) -> Result<()> {
    let reply = ctx.call(&format!("SETDATA {SP_VIEW_DATA} [\"SI.Core.DynamicNumber\",\"{view}\"]"), proto::DEFAULT_TIMEOUT_MS)?;
    proto::expect_ok(&reply)?;
    Ok(())
}

/// Routine read as a typed value; the screen must be open.
fn read_open(ctx: &mut Ctx, c: BridgeContext) -> Result<BridgeRoutine> {
    ctx.fmb.read_routine(c)?.ok_or_else(|| CliError(NOT_OPEN.into()))
}

// ---- subcommands ----

fn print_show(r: &Value, options: bool) {
    for line in show_lines(r, options) {
        println!("{line}");
    }
}

fn show(ctx: &mut Ctx, options: bool) -> Result<()> {
    print_show(&read_routine_value(ctx)?, options);
    Ok(())
}

/// `routine kind … att/def … | tab … | <flag id>=…` from one batched `READAT auto`.
fn state(ctx: &mut Ctx) -> Result<String> {
    let c = ctx.context()?;
    let pairs = FmbIds::sp_pairs(c);
    let res = ctx.fmb.read_at(
        &[
            (REF, &pairs, FmbIds::SP_ROUTINE_PROP),
            (REF, &pairs, FmbIds::SP_PROP_TYPE),
            (REF, &pairs, FmbIds::SP_ROUTINE_FLAG),
        ],
        Some("auto"),
    )?;
    let routine = res.first().and_then(Option::as_ref).ok_or_else(|| CliError(format!("no routine data: {NOT_OPEN}")))?;
    let tab: Vec<String> = res
        .get(1)
        .and_then(Option::as_ref)
        .and_then(|t| t.get("entries"))
        .and_then(Value::as_array)
        .map(|e| e.iter().map(|x| plain(x.get(2))).collect())
        .unwrap_or_default();
    Ok(format!(
        "routine kind {} att/def {} | tab {} | {}={}",
        plain(Fmb::field(Some(routine), FmbIds::SP_ROUTINE_KIND)),
        plain(Fmb::field(Some(routine), FmbIds::SP_ROUTINE_SIDE)),
        tab.join(" "),
        FmbIds::SP_ROUTINE_FLAG,
        plain(res.get(2).and_then(Option::as_ref)),
    ))
}

/// `WRITEUI` of the tab property; returns FM's reply.
fn tab(ctx: &mut Ctx, number: i32, label: &str) -> Result<String> {
    let rec = dyn_ref(vec![dyn_num(FmbIds::KEY_NUMBER, number), dyn_str(FmbIds::KEY_PAYLOAD, label)]);
    let cmd = format!("WRITEUI FM.UI.{REF}|-|{} {}", FmbIds::SP_PROP_TYPE, serde_json::to_string(&rec)?);
    let reply = ctx.call(&cmd, proto::DEFAULT_TIMEOUT_MS)?;
    proto::expect_ok(&reply)?;
    Ok(reply)
}

fn tabs(ctx: &mut Ctx) -> Result<()> {
    ctx.require_yes("switch the Set Pieces tab (Shooting Range, Attacking Third, Corners)")?;
    println!("{}", state(ctx)?);
    for (number, label) in TABS {
        println!("{}", tab(ctx, number, label)?);
        ctx.sleep_ms(TAB_SETTLE_MS);
        println!("{}", state(ctx)?);
    }
    Ok(())
}

/// Prints an `OK` reply as the plugin sent it (`FmbClient::send` strips the `OK ` prefix).
fn print_ok(payload: &str) {
    if payload.is_empty() {
        println!("OK");
    } else {
        println!("OK {payload}");
    }
}

fn slot_cmd(ctx: &mut Ctx, kind: i32, group: i32, slot: i32, option: i32, label: &str) -> Result<()> {
    let c = ctx.context()?;
    let target = BridgeRoutineSlot {
        group,
        slot,
        name: String::new(),
        person: 0,
        option,
        label: label.into(),
        options: Vec::new(),
    };
    let opt = BridgeRoutineOption { id: option, label: label.into() };
    print_ok(&ctx.fmb.set_instruction(c, kind, &target, &opt)?);
    ctx.sleep_ms(SETTLE_MS);
    for line in slot_lines(&read_routine_value(ctx)?) {
        println!("{line}");
    }
    Ok(())
}

/// `SI.Core.DynamicNumber` entry list of a group/slot reference. Slot first: FM sends it in that order.
fn slot_ref(group: i32, slot: Option<i32>) -> Value {
    let mut entries = Vec::new();
    if let Some(slot) = slot {
        entries.push(dyn_num(FmbIds::SP_ROUTINE_SLOT, slot));
    }
    entries.push(dyn_num(FmbIds::SP_ROUTINE_GROUP, group));
    dyn_ref(entries)
}

/// Nested record of the slot-move event: `{from: {from: src, flags…}, to: {to: dst, flags…}}`.
fn move_slot_record(src_group: i32, src_slot: i32, to: &MoveTarget) -> Value {
    let src = slot_ref(src_group, Some(src_slot));
    let dst = match *to {
        MoveTarget::Group { dst_group } => slot_ref(dst_group, None),
        MoveTarget::Slot { dst_group, dst_slot } => slot_ref(dst_group, Some(dst_slot)),
    };
    let flags = || {
        vec![
            dyn_num(FmbIds::TACTIC_MOVE_IP, 0),
            dyn_num(FmbIds::TACTIC_MOVE_SLOT, 1),
            dyn_num(SP_MOVE_FLAG_EXTRA, 0),
        ]
    };
    let side = |key: i64, target: Value| {
        let mut entries = vec![dyn_entry(key, "SI.Bindable.DynamicReference", target)];
        entries.extend(flags());
        dyn_entry(key, "SI.Core.Record", core_record(entries))
    };
    core_record(vec![side(FmbIds::TACTIC_MOVE_FROM, src), side(FmbIds::TACTIC_MOVE_TO, dst)])
}

fn move_cmd(ctx: &mut Ctx, src_group: i32, src_slot: i32, to: &MoveTarget) -> Result<()> {
    let c = ctx.context()?;
    let pairs = FmbIds::sp_pairs(c);
    let rec = move_slot_record(src_group, src_slot, to);
    print_ok(&ctx.fmb.send(FmbIds::SP_TODO_SLOT_MOVE, REF, &pairs, &rec)?);
    ctx.sleep_ms(SETTLE_MS);
    for line in group_lines(&read_routine_value(ctx)?) {
        println!("{line}");
    }
    Ok(())
}

// ---- routine: end-to-end apply + restore ----

fn slot_line(s: &BridgeRoutineSlot) -> String {
    format!("  g{} {} person {}: {} ({})", s.group, s.name, s.person, s.label, s.option)
}

fn print_slots(r: &BridgeRoutine) {
    for s in &r.slots {
        println!("{}", slot_line(s));
    }
}

/// Test plan for the players FM has in the routine's slots: slot `i` gets role key `i` (attacking or defending
/// list, depending on the routine kind), played by a fake player with unique id `FAKE_UID_BASE + i`.
/// Returns the plan, the fake squad and the unique id -> FM person map `apply_routine` needs.
fn fake_plan(before: &BridgeRoutine) -> (SetPiecePlan, Vec<Player>, HashMap<String, i64>) {
    let att = before.kind == FmbIds::SP_KIND_ATT_CORNER;
    let keys: &[&str] = if att { &ATT_KEYS } else { &DEF_KEYS };
    let mut rows = Vec::new();
    let mut squad = Vec::new();
    let mut person_of = HashMap::new();
    for (i, (s, key)) in before.slots.iter().zip(keys).enumerate() {
        let uid = (FAKE_UID_BASE + i).to_string();
        let name = format!("P{}/{key}", s.person);
        let id = format!("fake{uid}");
        person_of.insert(uid.clone(), s.person);
        rows.push(SetPieceRole {
            key: (*key).into(),
            label: (*key).into(),
            player_id: id.clone(),
            player_name: name.clone(),
            code: String::new(),
            why: String::new(),
        });
        squad.push(Player {
            id,
            name,
            meta: PlayerMeta { uid: Some(uid), ..PlayerMeta::default() },
            ..Player::default()
        });
    }
    let no_taker = || CornerTaker { player_id: String::new(), player_name: String::new(), code: String::new(), swing: None };
    let (attack, defend) = if att { (rows, Vec::new()) } else { (Vec::new(), rows) };
    let plan = SetPiecePlan {
        xi: Vec::new(),
        corner_right: no_taker(),
        corner_left: no_taker(),
        fk_direct: None,
        fk_cross: None,
        pens: Vec::new(),
        long_throw: None,
        caps: Vec::new(),
        attack,
        defend,
        system: String::new(),
        their_air: Vec::new(),
        tips: Vec::new(),
        air_top: 0.0,
    };
    (plan, squad, person_of)
}

/// Slots of `before` whose option differs in `after`.
fn changed_slots<'a>(before: &'a BridgeRoutine, after: &BridgeRoutine) -> Vec<&'a BridgeRoutineSlot> {
    before
        .slots
        .iter()
        .filter(|s| after.slots.iter().find(|x| x.group == s.group && x.slot == s.slot).is_some_and(|now| now.option != s.option))
        .collect()
}

/// `true` when every slot of `back` has the option it had in `before`.
fn same_options(before: &BridgeRoutine, back: &BridgeRoutine) -> bool {
    back.slots
        .iter()
        .all(|s| before.slots.iter().find(|x| x.group == s.group && x.slot == s.slot).is_some_and(|x| x.option == s.option))
}

/// Applies the fake plan, prints what was applied and the screen afterwards.
fn apply_and_read(ctx: &mut Ctx, c: BridgeContext, before: &BridgeRoutine) -> Result<BridgeRoutine> {
    let (plan, squad, person_of) = fake_plan(before);
    let lines = ctx.fmb.apply_routine(c, &plan, before, &squad, &person_of)?;
    println!("\napply:\n{}", lines.join("\n"));
    ctx.sleep_ms(SETTLE_MS);
    let after = read_open(ctx, c)?;
    println!("\nafter:");
    print_slots(&after);
    Ok(after)
}

/// Puts back the original option+label of every slot that differs from `before`, then verifies.
fn restore(ctx: &mut Ctx, c: BridgeContext, before: &BridgeRoutine, now: &BridgeRoutine) -> Result<()> {
    for s in changed_slots(before, now) {
        let original = BridgeRoutineOption { id: s.option, label: s.label.clone() };
        ctx.fmb.set_instruction(c, before.kind, s, &original)?;
    }
    ctx.sleep_ms(SETTLE_MS);
    let back = read_open(ctx, c)?;
    if same_options(before, &back) {
        println!("\nrestored: yes, identical to before");
        Ok(())
    } else {
        println!("\nrestored: NO");
        print_slots(&back);
        Err(CliError("the original routine could not be restored: put the instructions back by hand in FM".into()))
    }
}

fn routine(ctx: &mut Ctx, keep: bool) -> Result<()> {
    let c = ctx.context()?;
    let st = ctx.fmb.status(true);
    println!("plugin {} routines supported: {}", st.version, ctx.fmb.can_routines());
    let before = read_open(ctx, c)?;
    println!("kind {} side {}", before.kind, before.side);
    print_slots(&before);
    let outcome = apply_and_read(ctx, c, &before);
    if keep {
        return outcome.map(|_| ());
    }
    match outcome {
        Ok(after) => restore(ctx, c, &before, &after),
        Err(e) => {
            // some slots may already have changed: put back what we can, then report the original failure
            if let Ok(now) = read_open(ctx, c) {
                if let Err(re) = restore(ctx, c, &before, &now) {
                    eprintln!("restore failed: {re}");
                }
            }
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use serde_json::json;

    #[derive(Parser)]
    struct W {
        #[command(subcommand)]
        c: SetPieceCmd,
    }

    fn parse(args: &[&str]) -> std::result::Result<SetPieceCmd, clap::Error> {
        let mut v = vec!["w"];
        v.extend_from_slice(args);
        W::try_parse_from(v).map(|w| w.c)
    }

    #[test]
    fn show_and_view_arguments() {
        assert!(matches!(parse(&["show"]).unwrap(), SetPieceCmd::Show { options: false }));
        assert!(matches!(parse(&["show", "--options"]).unwrap(), SetPieceCmd::Show { options: true }));
        assert!(matches!(parse(&["state"]).unwrap(), SetPieceCmd::State));
        match parse(&["view", "2", "--options"]).unwrap() {
            SetPieceCmd::View { view, options } => assert_eq!((view.as_str(), options), ("2", true)),
            other => panic!("{other:?}"),
        }
        assert!(parse(&["view", "3"]).is_err());
        assert!(parse(&["view"]).is_err());
    }

    #[test]
    fn tab_and_slot_arguments() {
        match parse(&["tab", "1", "Shooting Range"]).unwrap() {
            SetPieceCmd::Tab { number, label } => assert_eq!((number, label.as_str()), (1, "Shooting Range")),
            other => panic!("{other:?}"),
        }
        assert!(matches!(parse(&["tabs"]).unwrap(), SetPieceCmd::Tabs));
        match parse(&["slot", "1", "2", "6", "Attack Far Post"]).unwrap() {
            SetPieceCmd::Slot { group, slot, option, label, kind } => {
                assert_eq!((group, slot, option, label.as_str(), kind), (1, 2, 6, "Attack Far Post", 5));
            }
            other => panic!("{other:?}"),
        }
        match parse(&["slot", "1", "2", "6", "x", "--kind", "0"]).unwrap() {
            SetPieceCmd::Slot { kind, .. } => assert_eq!(kind, 0),
            other => panic!("{other:?}"),
        }
        assert!(parse(&["slot", "1", "2", "6"]).is_err());
        assert!(parse(&["tab", "x", "y"]).is_err());
    }

    #[test]
    fn move_arguments() {
        match parse(&["move", "1", "0", "group", "2"]).unwrap() {
            SetPieceCmd::Move { src_group: 1, src_slot: 0, to: MoveTarget::Group { dst_group: 2 } } => {}
            other => panic!("{other:?}"),
        }
        match parse(&["move", "1", "0", "slot", "2", "3"]).unwrap() {
            SetPieceCmd::Move { to: MoveTarget::Slot { dst_group: 2, dst_slot: 3 }, .. } => {}
            other => panic!("{other:?}"),
        }
        assert!(parse(&["move", "1", "0"]).is_err());
        assert!(parse(&["move", "1", "0", "slot", "2"]).is_err());
    }

    #[test]
    fn routine_arguments() {
        assert!(matches!(parse(&["routine"]).unwrap(), SetPieceCmd::Routine(RoutineArgs { keep: false })));
        assert!(matches!(parse(&["routine", "--keep"]).unwrap(), SetPieceCmd::Routine(RoutineArgs { keep: true })));
    }

    fn opt_rec(id: i32, label: &str) -> Value {
        json!({"type":"R","entries":[
            [FmbIds::KEY_PAYLOAD, "System.String", label],
            [FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", {"type":"R","entries":[[FmbIds::SP_ROUTINE_OPTION, "SI.Core.DynamicNumber", id.to_string()]]}]
        ]})
    }

    fn sample() -> Value {
        let slot = |n: i32, name: &str, id: i32, label: &str| {
            json!({"type":"R","entries":[
                [FmbIds::SP_ROUTINE_SLOT, "SI.Core.DynamicNumber", n.to_string()],
                [FmbIds::SP_ROUTINE_NAME, "System.String", name],
                [FmbIds::SP_ROUTINE_CURRENT, "R", opt_rec(id, label)],
                [FmbIds::SP_ROUTINE_OPTIONS, "L", [["T", {"type":"R","entries":[[FmbIds::SP_ROUTINE_OPT_ITEM, "R", opt_rec(6, "Far")]]}],
                                                   ["T", {"type":"R","entries":[[FmbIds::SP_ROUTINE_OPT_ITEM, "R", opt_rec(4, "Spot")]]}]]]
            ]})
        };
        let group = |g: i32, slots: Vec<Value>| {
            let list: Vec<Value> = slots.into_iter().map(|s| json!(["T", s])).collect();
            json!({"type":"R","entries":[
                [FmbIds::SP_ROUTINE_GROUP, "SI.Core.DynamicNumber", g.to_string()],
                [FmbIds::SP_ROUTINE_SLOTS, "L", list]
            ]})
        };
        json!({"type":"R","entries":[
            [FmbIds::SP_ROUTINE_KIND, "SI.Core.DynamicNumber", "5"],
            [FmbIds::SP_ROUTINE_SIDE, "SI.Core.DynamicNumber", "1"],
            [FmbIds::SP_ROUTINE_IN_BOX, "L", [["T", group(1, vec![slot(0, "far", 6, "Far"), slot(1, "near", 4, "Spot")])]]],
            [FmbIds::SP_ROUTINE_OUT_BOX, "L", [["T", group(2, vec![])]]]
        ]})
    }

    #[test]
    fn show_renders_groups_and_options() {
        let lines = show_lines(&sample(), true);
        assert_eq!(
            lines,
            [
                "kind 5 att/def 1",
                " group 1 far=Far(6) | near=Spot(4)",
                "   options: Far=6 ; Spot=4",
                " group 2 (empty)",
            ]
        );
        assert_eq!(show_lines(&sample(), false).len(), 3);
    }

    #[test]
    fn readbacks_render() {
        assert_eq!(slot_lines(&sample()), ["group 1 slot 0 far | Far", "group 1 slot 1 near | Spot"]);
        assert_eq!(group_lines(&sample()), ["group 1 far=Far | near=Spot", "group 2 (empty)"]);
    }

    #[test]
    fn move_record_matches_the_captured_event() {
        let rec = move_slot_record(1, 2, &MoveTarget::Group { dst_group: 3 });
        let flags = vec![
            json!([FmbIds::TACTIC_MOVE_IP, "SI.Core.DynamicNumber", "0"]),
            json!([FmbIds::TACTIC_MOVE_SLOT, "SI.Core.DynamicNumber", "1"]),
            json!([SP_MOVE_FLAG_EXTRA, "SI.Core.DynamicNumber", "0"]),
        ];
        let from = rec["entries"][0][2]["entries"].as_array().unwrap().clone();
        assert_eq!(rec["entries"][0][0], json!(FmbIds::TACTIC_MOVE_FROM));
        assert_eq!(from[0][0], json!(FmbIds::TACTIC_MOVE_FROM));
        assert_eq!(from[0][2]["entries"], json!([
            [FmbIds::SP_ROUTINE_SLOT, "SI.Core.DynamicNumber", "2"],
            [FmbIds::SP_ROUTINE_GROUP, "SI.Core.DynamicNumber", "1"]
        ]));
        assert_eq!(from[1..].to_vec(), flags);
        let to = rec["entries"][1][2]["entries"].as_array().unwrap().clone();
        assert_eq!(rec["entries"][1][0], json!(FmbIds::TACTIC_MOVE_TO));
        assert_eq!(to[0][2]["entries"], json!([[FmbIds::SP_ROUTINE_GROUP, "SI.Core.DynamicNumber", "3"]]));
        assert_eq!(to[1..].to_vec(), flags);
        let slot_dst = move_slot_record(1, 2, &MoveTarget::Slot { dst_group: 3, dst_slot: 4 });
        assert_eq!(
            slot_dst["entries"][1][2]["entries"][0][2]["entries"],
            json!([
                [FmbIds::SP_ROUTINE_SLOT, "SI.Core.DynamicNumber", "4"],
                [FmbIds::SP_ROUTINE_GROUP, "SI.Core.DynamicNumber", "3"]
            ])
        );
    }

    fn routine_of(kind: i32, options: &[i32]) -> BridgeRoutine {
        BridgeRoutine {
            kind,
            side: 0,
            slots: options
                .iter()
                .enumerate()
                .map(|(i, &o)| BridgeRoutineSlot {
                    group: 1,
                    slot: i as i32,
                    name: format!("n{i}"),
                    person: 100 + i as i64,
                    option: o,
                    label: format!("L{o}"),
                    options: Vec::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn fake_plan_assigns_role_keys_by_slot_order() {
        let before = routine_of(FmbIds::SP_KIND_ATT_CORNER, &[2; 11]);
        let (plan, squad, person_of) = fake_plan(&before);
        let keys: Vec<&str> = plan.attack.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, ATT_KEYS, "only as many roles as keys; extra slots are ignored");
        assert!(plan.defend.is_empty());
        assert_eq!(squad.len(), 9);
        assert_eq!(squad[2].meta.uid.as_deref(), Some("900002"));
        assert_eq!(squad[2].name, "P102/centre");
        assert_eq!(person_of["900002"], 102);
        assert_eq!(plan.attack[2].player_id, squad[2].id);

        let def = routine_of(FmbIds::SP_KIND_DEF_CORNER, &[2; 3]);
        let (plan, _, _) = fake_plan(&def);
        assert!(plan.attack.is_empty());
        assert_eq!(plan.defend.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["zn", "zc", "zf"]);
    }

    #[test]
    fn change_detection() {
        let before = routine_of(5, &[2, 3, 4]);
        let after = routine_of(5, &[6, 3, 9]);
        let changed: Vec<i32> = changed_slots(&before, &after).iter().map(|s| s.slot).collect();
        assert_eq!(changed, [0, 2]);
        assert!(same_options(&before, &routine_of(5, &[2, 3, 4])));
        assert!(!same_options(&before, &after));
        // a slot FM dropped is not a change; one that appeared is not identical
        assert!(changed_slots(&before, &routine_of(5, &[2])).is_empty());
        assert!(!same_options(&routine_of(5, &[2]), &before));
    }

    #[test]
    fn plain_renders_values() {
        assert_eq!(plain(Some(&json!("a b"))), "a b");
        assert_eq!(plain(Some(&json!(3))), "3");
        assert_eq!(plain(None), "?");
    }
}
