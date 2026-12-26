//! `fmb tactic …` end-to-end against a fake plugin that answers READs with FM-shaped records.

mod common;
use common::{FakePlugin, Output};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use ta_core::data::template_by_id;
use ta_core::engine::tactic_from_template;
use ta_core::live::fmbridge::{dyn_num, dyn_ref, dyn_str, move_record, set_role_record};
use ta_core::live::FmbIds;
use ta_core::types::BridgeContext;

const NUM: &str = "SI.Core.DynamicNumber";
const REC: &str = "SI.Core.Record";

/// What the fake plugin reports for one FM tactic slot.
#[derive(Clone)]
struct FakeSlot {
    slot: i32,
    ip: u64,
    oop: u64,
    person: i64,
    ip_role: u64,
    oop_role_raw: u64,
}

fn pairs() -> String {
    FmbIds::tactic_pairs(BridgeContext { manager: 17_439_426, team: 402_653_436 })
}

fn record(entries: Vec<Value>) -> Value {
    json!({ "type": REC, "entries": entries })
}

fn list(records: Vec<Value>) -> Value {
    Value::Array(records.into_iter().map(|r| json!([REC, r])).collect())
}

fn slot_record(s: &FakeSlot) -> Value {
    record(vec![
        json!([FmbIds::TACTIC_SLOT_IDX, NUM, s.slot.to_string()]),
        json!([FmbIds::TACTIC_IP_POS, NUM, s.ip.to_string()]),
        json!([FmbIds::TACTIC_OOP_POS, NUM, s.oop.to_string()]),
        json!([FmbIds::KEY_PERSON, FmbIds::REF_PERSON, {
            "type": FmbIds::REF_PERSON,
            "pairs": [
                [FmbIds::PAIR_TYPE_KEY, FmbIds::PAIR_TYPE_PERSON_OR_TEAM],
                [FmbIds::PAIR_SESSION_KEY, 1],
                [FmbIds::KEY_PERSON_ID, s.person],
            ],
        }]),
    ])
}

fn mentality_record() -> Value {
    json!({
        "type": "SI.Bindable.DynamicReference",
        "entries": [
            [FmbIds::KEY_NUMBER, NUM, "5"],
            [FmbIds::KEY_PAYLOAD, "System.String", "Positive"],
        ],
    })
}

/// The reply record (JSON text) of one `FM.UI.TeamTacticReference|<pairs>|<prop>` read request.
fn read_prop(slots: &[FakeSlot], request: &str) -> String {
    let prop: i64 = request.rsplit('|').next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let value = match prop {
        FmbIds::TACTIC_SLOTS => list(slots.iter().map(slot_record).collect()),
        FmbIds::TACTIC_IP_ROLES => list(
            slots
                .iter()
                .map(|s| {
                    record(vec![
                        json!([FmbIds::TACTIC_SLOT_IDX, NUM, s.slot.to_string()]),
                        json!([FmbIds::TACTIC_IP_ROLE, NUM, s.ip_role.to_string()]),
                    ])
                })
                .collect(),
        ),
        FmbIds::TACTIC_OOP_ROLES => record(vec![json!([
            FmbIds::TACTIC_OOP_ROLE_LIST,
            "System.Collections.Generic.List`1",
            list(
                slots
                    .iter()
                    .map(|s| {
                        record(vec![
                            json!([FmbIds::TACTIC_SLOT_IDX, NUM, s.slot.to_string()]),
                            json!([FmbIds::TACTIC_OOP_ROLE, NUM, s.oop_role_raw.to_string()]),
                        ])
                    })
                    .collect(),
            ),
        ])]),
        FmbIds::TACTIC_MENTALITY => mentality_record(),
        FmbIds::TACTIC_NAME => json!("Test tactic"),
        FmbIds::PROP_SELECTION | FmbIds::PROP_TRAINING_PLAYERS => json!([]),
        _ => Value::Null,
    };
    value.to_string()
}

/// A plugin that answers `READ` from `slots` and accepts every `SENDJ`/`WRITE`.
fn fake(slots: Vec<FakeSlot>) -> impl Fn(&str) -> String + Send + Sync + 'static {
    move |cmd| {
        let (verb, rest) = cmd.split_once(' ').unwrap_or((cmd, ""));
        match verb {
            "READ" | "READAT" => {
                let body = rest.strip_prefix("auto ").unwrap_or(rest);
                let records: Vec<String> = body.split(";;").map(|r| read_prop(&slots, r.trim())).collect();
                format!("OK {}", records.join("\u{1e}"))
            }
            "SENDJ" | "WRITE" => "OK".to_string(),
            _ => "ERR unknown command".to_string(),
        }
    }
}

fn three_slots() -> Vec<FakeSlot> {
    let dcl = ip_bits("DCL");
    vec![
        FakeSlot { slot: 0, ip: 1, oop: 1, person: 100, ip_role: 4096, oop_role_raw: 1 },
        FakeSlot {
            slot: 1,
            ip: dcl,
            oop: dcl,
            person: 101,
            ip_role: 32,
            oop_role_raw: 1_048_576 | FmbIds::TACTIC_OOP_ROLE_SIDE_MASK,
        },
        FakeSlot { slot: 2, ip: ip_bits("ST"), oop: ip_bits("ST"), person: 102, ip_role: 2048, oop_role_raw: 2048 },
    ]
}

fn ip_bits(code: &str) -> u64 {
    FmbIds::ip_bits(code).unwrap_or_else(|| panic!("no bits for {code}"))
}

fn json_of(v: &Value) -> String {
    serde_json::to_string(v).unwrap()
}

fn assert_refused(r: &Output, p: &FakePlugin) {
    assert!(!r.ok, "{r:?}");
    assert!(r.stderr.contains("--yes"), "{}", r.stderr);
    assert!(p.received().is_empty(), "nothing may be sent without --yes: {:?}", p.received());
}

/// Like `FakePlugin::fmb`, with `FMB_SEQ_LOG` pointing at `seq_log`.
fn fmb_with_seq_log(p: &FakePlugin, args: &[&str], seq_log: &Path) -> Output {
    let out = Command::new(env!("CARGO_BIN_EXE_fmb"))
        .arg("--port")
        .arg(p.port.to_string())
        .args(["--timeout-ms", "5000"])
        .args(args)
        .env_remove("FMB_PORT")
        .env("FMB_NO_SETTLE", "1")
        .env("FMB_SEQ_LOG", seq_log)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Output {
        ok: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

/// A fresh scratch directory for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fmb-tactic-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

// ---- read-only commands ----

#[test]
fn dump_prints_compact_values_of_the_requested_props() {
    let p = FakePlugin::start(fake(three_slots()));
    let r = p.fmb(&["tactic", "dump", &FmbIds::TACTIC_NAME.to_string(), &FmbIds::TACTIC_SLOTS.to_string()]);
    assert!(r.ok, "{r:?}");
    assert!(r.stdout.contains("1851878757  \"Test tactic\""), "{}", r.stdout);
    let slots_line = r.stdout.lines().find(|l| l.starts_with("1919628150")).expect("slots line");
    assert!(slots_line.contains("[3: {1414752632:\"0\", 1835167823:\"1\""), "{slots_line}");
    let reads = p.received_verb("READ");
    let ty = "FM.UI.TeamTacticReference";
    assert_eq!(
        reads,
        [format!("READ {ty}|{0}|{1};;{ty}|{0}|{2}", pairs(), FmbIds::TACTIC_NAME, FmbIds::TACTIC_SLOTS)]
    );
    assert!(p.received_verb("SENDJ").is_empty() && p.received_verb("WRITE").is_empty());
}

#[test]
fn dump_without_props_reads_the_default_list_in_chunks() {
    let p = FakePlugin::start(fake(three_slots()));
    let r = p.fmb(&["tactic", "dump"]);
    assert!(r.ok, "{r:?}");
    assert_eq!(r.stdout.lines().count(), 84, "{}", r.stdout);
    assert!(r.stdout.lines().next().unwrap().starts_with("1095125069 "), "{}", r.stdout);
    assert!(r.stdout.contains(&format!("{}  \"Test tactic\"", FmbIds::TACTIC_NAME)), "{}", r.stdout);
    assert_eq!(p.received_verb("READ").len(), 2, "84 props are read in chunks of 50");
}

#[test]
fn formation_show_lists_name_mentality_and_slots() {
    let p = FakePlugin::start(fake(three_slots()));
    let r = p.fmb(&["tactic", "formation", "show"]);
    assert!(r.ok, "{r:?}");
    let dcl = ip_bits("DCL");
    let expected = format!(
        "Test tactic | mentality [\"5\",\"Positive\"]\n  slot 0  IP 1 (GK)  OOP 1 (GK)  person 100\n  slot 1  IP {dcl} (DCL)  OOP {dcl} (DCL)  person 101\n  slot 2  IP {st} (ST)  OOP {st} (ST)  person 102\n",
        st = ip_bits("ST")
    );
    assert_eq!(r.stdout, expected);
    assert!(p.received_verb("SENDJ").is_empty() && p.received_verb("WRITE").is_empty());
}

#[test]
fn snap_save_reads_every_prop_of_the_seq_log_and_diff_reports_changes() {
    let dir = scratch("snap");
    let log = dir.join("bridge_seq.txt");
    let ty = "FM.UI.TeamTacticReference";
    std::fs::write(
        &log,
        format!(
            "READ {ty}|{pairs}|{slots} ok\nREAD {ty}|{pairs}|{name} {ty}|{pairs}|{slots}\nREAD FM.UI.TeamTrainingReference|a=1|5\n",
            pairs = pairs(),
            slots = FmbIds::TACTIC_SLOTS,
            name = FmbIds::TACTIC_NAME
        ),
    )
    .unwrap();
    let file = dir.join("a.json");
    let p = FakePlugin::start(fake(three_slots()));
    let r = fmb_with_seq_log(&p, &["tactic", "snap", "save", file.to_str().unwrap()], &log);
    assert!(r.ok, "{r:?}");
    assert_eq!(r.stdout.trim(), "saved 2 props");
    assert_eq!(
        p.received_verb("READ"),
        [format!("READ {ty}|{0}|{1};;{ty}|{0}|{2}", pairs(), FmbIds::TACTIC_SLOTS, FmbIds::TACTIC_NAME)]
    );
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved[FmbIds::TACTIC_NAME.to_string()], "\"Test tactic\"");
    assert!(saved[FmbIds::TACTIC_SLOTS.to_string()].as_str().unwrap().starts_with("[[\"SI.Core.Record\""));

    // `--at` reads through the screen context
    let at_file = dir.join("at.json");
    let r = fmb_with_seq_log(&p, &["tactic", "snap", "save", at_file.to_str().unwrap(), "--at"], &log);
    assert!(r.ok, "{r:?}");
    assert_eq!(p.received_verb("READAT").len(), 1);

    // diff: only the changed prop is reported
    let mut changed = saved.clone();
    changed[FmbIds::TACTIC_NAME.to_string()] = json!("\"Renamed\"");
    let b = dir.join("b.json");
    std::fs::write(&b, changed.to_string()).unwrap();
    let r = p.fmb(&["tactic", "snap", "diff", file.to_str().unwrap(), b.to_str().unwrap()]);
    assert!(r.ok, "{r:?}");
    assert_eq!(
        r.stdout,
        format!("{}\n  before \"Test tactic\"\n  after  \"Renamed\"\n", FmbIds::TACTIC_NAME)
    );
    assert!(p.received_verb("SENDJ").is_empty() && p.received_verb("WRITE").is_empty(), "snapshots never write to the game");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn snap_save_without_seq_log_fails_before_reading_the_game() {
    let dir = scratch("nolog");
    let p = FakePlugin::start(fake(three_slots()));
    let r = fmb_with_seq_log(&p, &["tactic", "snap", "save", dir.join("x.json").to_str().unwrap()], &dir.join("missing.txt"));
    assert!(!r.ok);
    assert!(r.stderr.contains("SEQ 1"), "{}", r.stderr);
    assert!(p.received().is_empty(), "{:?}", p.received());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- writing commands ----

#[test]
fn formation_move_refuses_without_yes_and_sends_the_move_with_it() {
    let p = FakePlugin::start(fake(three_slots()));
    let r = p.fmb(&["tactic", "formation", "move", "1", "AML"]);
    assert_refused(&r, &p);

    let r = p.fmb(&["--yes", "tactic", "formation", "move", "1", "AML"]);
    assert!(r.ok, "{r:?}");
    let expected = format!(
        "SENDJ {} FM.UI.TeamTacticReference {} {}",
        FmbIds::TACTIC_MOVE,
        pairs(),
        json_of(&move_record(1, ip_bits("DCL"), ip_bits("AML"), true))
    );
    assert_eq!(p.received_verb("SENDJ"), [expected]);
    assert!(r.stdout.contains(&format!("move 1 {} -> {} OK", ip_bits("DCL"), ip_bits("AML"))), "{}", r.stdout);
    assert!(r.stdout.contains("\nafter:\n"), "{}", r.stdout);
}

#[test]
fn formation_move_oop_uses_the_oop_position_and_flag() {
    let p = FakePlugin::start(fake(three_slots()));
    let r = p.fmb(&["--yes", "tactic", "formation", "move", "2", "DM", "--oop"]);
    assert!(r.ok, "{r:?}");
    let expected = format!(
        "SENDJ {} FM.UI.TeamTacticReference {} {}",
        FmbIds::TACTIC_MOVE,
        pairs(),
        json_of(&move_record(2, ip_bits("ST"), ip_bits("DM"), false))
    );
    assert_eq!(p.received_verb("SENDJ"), [expected]);
}

#[test]
fn formation_move_unknown_slot_sends_nothing() {
    let p = FakePlugin::start(fake(three_slots()));
    let r = p.fmb(&["--yes", "tactic", "formation", "move", "9", "AML"]);
    assert!(!r.ok);
    assert!(r.stderr.contains("no slot 9"), "{}", r.stderr);
    assert!(p.received_verb("SENDJ").is_empty());
}

#[test]
fn formation_mentality_writes_the_dynamic_reference() {
    let p = FakePlugin::start(fake(three_slots()));
    let r = p.fmb(&["tactic", "formation", "mentality", "6", "Attacking"]);
    assert_refused(&r, &p);

    let r = p.fmb(&["--yes", "tactic", "formation", "mentality", "6", "Attacking"]);
    assert!(r.ok, "{r:?}");
    let value = dyn_ref(vec![dyn_num(FmbIds::KEY_NUMBER, 6), dyn_str(FmbIds::KEY_PAYLOAD, "Attacking")]);
    let expected = format!(
        "WRITE FM.UI.TeamTacticReference|{}|{} {}",
        pairs(),
        FmbIds::TACTIC_MENTALITY,
        json_of(&value)
    );
    assert_eq!(p.received_verb("WRITE"), [expected]);
    assert!(r.stdout.contains("mentality OK"), "{}", r.stdout);
}

#[test]
fn role_refuses_without_yes_and_sets_then_reads_back_both_lists() {
    let p = FakePlugin::start(fake(three_slots()));
    let r = p.fmb(&["tactic", "role", "1", "bpgk"]);
    assert_refused(&r, &p);

    let r = p.fmb(&["--yes", "tactic", "role", "1", "bpgk"]);
    assert!(r.ok, "{r:?}");
    let bits = FmbIds::role_bits("bpgk").unwrap();
    let rec = set_role_record(1, bits, "Ball-Playing Goalkeeper", true);
    assert_eq!(
        p.received_verb("SENDJ"),
        [format!("SENDJ {} FM.UI.TeamTacticReference {} {}", FmbIds::TACTIC_SET_ROLE, pairs(), json_of(&rec))]
    );
    let raw = 1_048_576 | FmbIds::TACTIC_OOP_ROLE_SIDE_MASK;
    assert!(r.stdout.contains("send OK\n"), "{}", r.stdout);
    assert!(
        r.stdout.contains(&format!("slot 1: IP role 32 | OOP role 1048576 (raw {raw})")),
        "{}",
        r.stdout
    );
    assert_eq!(p.received_verb("READ").len(), 1);
}

#[test]
fn role_oop_with_numeric_bits_needs_a_name() {
    let p = FakePlugin::start(fake(three_slots()));
    let r = p.fmb(&["--yes", "tactic", "role", "1", "1048576", "--oop"]);
    assert!(!r.ok);
    assert!(r.stderr.contains("--name"), "{}", r.stderr);
    assert!(p.received_verb("SENDJ").is_empty());

    let r = p.fmb(&["--yes", "tactic", "role", "1", "1048576", "--oop", "--name", "Central Midfielder"]);
    assert!(r.ok, "{r:?}");
    let rec = set_role_record(1, 1_048_576, "Central Midfielder", false);
    assert_eq!(
        p.received_verb("SENDJ"),
        [format!("SENDJ {} FM.UI.TeamTacticReference {} {}", FmbIds::TACTIC_SET_ROLE, pairs(), json_of(&rec))]
    );
}

#[test]
fn ti_refuses_without_yes_and_presses_prev_then_next() {
    let p = FakePlugin::start(fake(three_slots()));
    let r = p.fmb(&["tactic", "ti", "dline=4"]);
    assert_refused(&r, &p);

    let r = p.fmb(&["--yes", "tactic", "ti", "dline=4", "reception=0"]);
    assert!(r.ok, "{r:?}");
    let press = |ev: i64, fm_id: i64| {
        format!("SENDJ {ev} FM.UI.TeamTacticReference {} [\"SI.Core.DynamicNumber\",\"{fm_id}\"]", pairs())
    };
    let dline = FmbIds::ti_spec("dline").unwrap();
    let reception = FmbIds::ti_spec("reception").unwrap();
    let mut expected = Vec::new();
    expected.extend((0..dline.fm_count).map(|_| press(FmbIds::TACTIC_TI_PREV, dline.fm_id)));
    expected.extend((0..4).map(|_| press(FmbIds::TACTIC_TI_NEXT, dline.fm_id)));
    expected.extend((0..reception.fm_count).map(|_| press(FmbIds::TACTIC_TI_PREV, reception.fm_id)));
    // app option 0 of `reception` is FM option 2
    expected.extend((0..2).map(|_| press(FmbIds::TACTIC_TI_NEXT, reception.fm_id)));
    assert_eq!(p.received_verb("SENDJ"), expected);
    let lines: Vec<&str> = r.stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{}", r.stdout);
    assert!(lines[0].starts_with("Defensive Line") && lines[0].contains(" → "), "{}", lines[0]);
    assert!(lines[1].starts_with("Pass Reception"), "{}", lines[1]);
}

#[test]
fn ti_validates_every_setting_before_sending() {
    let p = FakePlugin::start(fake(three_slots()));
    for (arg, needle) in [
        ("nope=1", "unknown team instruction"),
        ("dline", "KEY=VAL"),
        ("dline=9", "out of range"),
        ("set_pieces=1", "no equivalent"),
    ] {
        let r = p.fmb(&["--yes", "tactic", "ti", "dline=4", arg]);
        assert!(!r.ok, "{arg}: {r:?}");
        assert!(r.stderr.contains(needle), "{arg}: {}", r.stderr);
    }
    assert!(p.received().is_empty(), "invalid settings must not send anything: {:?}", p.received());
}

/// The fake plugin for `apply`: the slots of `template`, already in the template's formation and roles
/// (the fake never changes, so the client's read-back confirms each move and role on the first send).
fn template_slots(id: &str) -> Vec<FakeSlot> {
    let t = tactic_from_template(template_by_id(id).unwrap());
    t.slots
        .iter()
        .enumerate()
        .map(|(i, s)| FakeSlot {
            slot: i as i32,
            ip: ip_bits(&s.ip_code),
            oop: ip_bits(&s.oop_code),
            person: 200 + i as i64,
            ip_role: FmbIds::role_bits(&s.ip).unwrap_or(0),
            oop_role_raw: FmbIds::role_bits(&s.oop).unwrap_or(0),
        })
        .collect()
}

#[test]
fn apply_refuses_without_yes_and_rejects_unknown_templates() {
    let p = FakePlugin::start(fake(template_slots("possession433")));
    let r = p.fmb(&["tactic", "apply"]);
    assert_refused(&r, &p);
    let r = p.fmb(&["tactic", "apply", "--new", "wb3421"]);
    assert_refused(&r, &p);

    let r = p.fmb(&["--yes", "tactic", "apply", "no-such-template"]);
    assert!(!r.ok);
    assert!(r.stderr.contains("unknown template") && r.stderr.contains("possession433"), "{}", r.stderr);
    assert!(p.received().is_empty(), "{:?}", p.received());
}

#[test]
fn apply_sends_roles_mentality_and_team_instructions() {
    let id = "possession433";
    let template = template_by_id(id).unwrap();
    let t = tactic_from_template(template);
    let slots = template_slots(id);
    let p = FakePlugin::start(fake(slots.clone()));
    let r = p.fmb(&["--yes", "tactic", "apply"]);
    assert!(r.ok, "{r:?}");

    // header, progress lines, summary lines, read-back
    assert!(
        r.stdout.starts_with("template possession433 4-3-3 DM Wide / 4-1-4-1 DM Wide Positive | slots "),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("  .. Formation\n") && r.stdout.contains("  .. Team instructions\n"), "{}", r.stdout);
    assert!(r.stdout.contains("In-possession formation: 4-3-3 DM Wide (0 positions moved, 0 confirmed)"), "{}", r.stdout);
    assert!(r.stdout.contains("Mentality: Positive"), "{}", r.stdout);
    let now = r.stdout.lines().find(|l| l.starts_with("FM now: ")).expect("FM now line");
    for s in &slots {
        assert!(now.contains(&format!("{}:{} ", s.slot, s.ip)), "{now}");
    }
    assert_eq!(now.matches(" | ").count(), slots.len() - 1, "{now}");

    // the mentality write is exactly the dynamic reference the core builds
    let value = dyn_ref(vec![dyn_num(FmbIds::KEY_NUMBER, t.ment.index() + 1), dyn_str(FmbIds::KEY_PAYLOAD, t.ment.as_str())]);
    assert_eq!(
        p.received_verb("WRITE"),
        [format!("WRITE FM.UI.TeamTacticReference|{}|{} {}", pairs(), FmbIds::TACTIC_MENTALITY, json_of(&value))]
    );

    // one role event per slot role the app knows in FM; one ‹/› press series per mapped team instruction
    let sendj = p.received_verb("SENDJ");
    let with_event = |ev: i64| sendj.iter().filter(|l| l.starts_with(&format!("SENDJ {ev} "))).count();
    let known_roles = t
        .slots
        .iter()
        .flat_map(|s| [&s.ip, &s.oop])
        .filter(|r| FmbIds::role_spec(r).is_some())
        .count();
    assert_eq!(with_event(FmbIds::TACTIC_SET_ROLE), known_roles);
    let (mut prev, mut next) = (0, 0);
    for spec in FmbIds::TACTIC_TIS {
        let v = t.ti.get(spec.key).copied().unwrap_or(spec.default_opt);
        if let Some(Some(target)) = spec.map.get(v) {
            prev += spec.fm_count;
            next += target;
        }
    }
    assert_eq!(with_event(FmbIds::TACTIC_TI_PREV), prev);
    assert_eq!(with_event(FmbIds::TACTIC_TI_NEXT), next);
    assert_eq!(with_event(FmbIds::TACTIC_PI_REVERT), 0, "no player instructions without --pi");
    assert_eq!(with_event(FmbIds::TACTIC_MOVE), 0, "the fake already has the template's formation");
}

#[test]
fn apply_pi_sets_player_instructions_and_reports_unmapped_ones() {
    let p = FakePlugin::start(fake(template_slots("possession433")));
    let r = p.fmb(&["--yes", "tactic", "apply", "possession433", "--pi"]);
    assert!(r.ok, "{r:?}");
    let sendj = p.received_verb("SENDJ");
    let with_event = |ev: i64| sendj.iter().filter(|l| l.starts_with(&format!("SENDJ {ev} "))).count();
    // six slots get instructions: each is reverted for IP and OOP first
    assert_eq!(with_event(FmbIds::TACTIC_PI_REVERT), 12);
    assert!(with_event(FmbIds::TACTIC_PI_PREV) > 0);
    assert!(r.stdout.contains("not sent, set by hand if FM offers them: Hold position"), "{}", r.stdout);
}
