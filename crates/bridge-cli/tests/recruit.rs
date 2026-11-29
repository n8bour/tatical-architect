mod common;
use common::FakePlugin;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use ta_core::live::FmbIds;
use ta_core::types::BridgeContext;

const MANAGER: i64 = 17_439_426;
const TEAM: i64 = 402_653_436;
const CTX: BridgeContext = BridgeContext { manager: MANAGER, team: TEAM };
const ITEM: &str = "FM.UI.RecruitmentFocusItemReference";

fn num_entry(key: i64, v: i64) -> Value {
    json!([key, "SI.Core.DynamicNumber", v.to_string()])
}

fn level_record(level: i64) -> Value {
    json!({"type": "SI.Bindable.DynamicReference", "entries": [num_entry(FmbIds::FOCUS_LEVEL, level)]})
}

fn age_record(age: i64) -> Value {
    json!({"type": "SI.Bindable.DynamicReference", "entries": [
        num_entry(FmbIds::KEY_NUMBER, age), [FmbIds::KEY_PAYLOAD, "System.String", age.to_string()]]})
}

fn person_ref(id: i64) -> Value {
    json!(["FM.UI.PersonReference", {"type": "FM.UI.PersonReference", "pairs": [[FmbIds::KEY_PERSON_ID, id]]}])
}

fn focus_ref(id: i64) -> Value {
    json!([ITEM, {"type": ITEM, "pairs": [[FmbIds::FOCUS_ID, id]]}])
}

/// Prop id = last `|` segment of one `FM.UI.X|pairs|prop` request.
fn prop_of(req: &str) -> i64 {
    req.rsplit('|').next().and_then(|p| p.parse().ok()).unwrap_or(0)
}

/// Runs `one` for each `;;`-separated request of a READ/READAT line and joins the replies like the plugin does.
fn read_reply(cmd: &str, one: impl Fn(&str) -> String) -> String {
    let body = cmd.split_once("FM.UI.").map(|(_, b)| format!("FM.UI.{b}")).unwrap_or_default();
    let recs: Vec<String> = body.split(";;").map(|r| one(r.trim())).collect();
    format!("OK {}", recs.join("\u{1e}"))
}

// ---------------------------------------------------------------------------------------------
// search

fn search_fake(people: &'static [(i64, &'static str)]) -> impl Fn(&str) -> String + Send + Sync + 'static {
    move |cmd| {
        if cmd.starts_with("WRITE ") {
            "OK".into()
        } else if cmd.starts_with("READ ") {
            read_reply(cmd, |req| {
                if req.starts_with("FM.UI.SearchReference") {
                    Value::Array(people.iter().map(|p| person_ref(p.0)).collect()).to_string()
                } else {
                    let id: i64 = req.split("1685218662=").nth(1).and_then(|r| r.split('|').next()).and_then(|i| i.parse().ok()).unwrap_or(0);
                    let uid = people.iter().find(|p| p.0 == id).map_or("?", |p| p.1);
                    format!("\"{uid}\"")
                }
            })
        } else {
            "ERR unexpected".into()
        }
    }
}

#[test]
fn search_refuses_without_yes_and_sends_nothing() {
    let p = FakePlugin::start(search_fake(&[(201, "111")]));
    let r = p.fmb(&["search", "Someone", "111"]);
    assert!(!r.ok);
    assert!(r.stderr.contains("--yes"), "{}", r.stderr);
    assert!(p.received().is_empty(), "{:?}", p.received());
}

#[test]
fn search_writes_the_text_and_marks_the_unique_id_match() {
    let p = FakePlugin::start(search_fake(&[(201, "111"), (202, "222")]));
    let r = p.fmb(&["--yes", "search", "Some Name", "222"]);
    assert!(r.ok, "{r:?}");
    let writes = p.received_verb("WRITE");
    let expected = format!("WRITE FM.UI.SearchReference|{}|{} [\"System.String\",\"Some Name\"]", FmbIds::search_pairs(), FmbIds::SEARCH_TEXT);
    assert_eq!(writes, [expected]);
    assert!(
        r.stdout.contains("results: 201 (unique_id 111)\n         202 (unique_id 222)  <== match"),
        "{}",
        r.stdout
    );
    assert!(!r.stdout.contains("201 (unique_id 111)  <=="), "{}", r.stdout);
}

#[test]
fn search_without_results_prints_no_results() {
    let p = FakePlugin::start(search_fake(&[]));
    let r = p.fmb(&["--yes", "search", "Nobody"]);
    assert!(r.ok, "{r:?}");
    assert!(r.stdout.contains("no results"), "{}", r.stdout);
    assert_eq!(p.received_verb("READ").len(), 8, "polls 8 times");
}

// ---------------------------------------------------------------------------------------------
// focus read-only commands

fn focus_read_fake() -> impl Fn(&str) -> String + Send + Sync + 'static {
    |cmd| {
        if !(cmd.starts_with("READ ") || cmd.starts_with("READAT ")) {
            return "ERR unexpected".into();
        }
        read_reply(cmd, |req| {
            let prop = prop_of(req);
            if req.starts_with("FM.UI.ScoutingInfoReference") {
                match prop {
                    FmbIds::FOCUS_LIST => Value::Array(vec![focus_ref(3), focus_ref(9)]).to_string(),
                    _ => "[]".into(),
                }
            } else {
                match prop {
                    FmbIds::FOCUS_NAME if req.contains("1919314276=3") => "\"\u{1}x\u{2}\u{1}Old\u{1}\"".into(),
                    FmbIds::FOCUS_NAME => "\"New\"".into(),
                    FmbIds::FOCUS_AGE_MIN => age_record(16).to_string(),
                    FmbIds::FOCUS_AGE_MAX => age_record(19).to_string(),
                    FmbIds::FOCUS_CA => level_record(13).to_string(),
                    _ => "ERR no such prop".into(),
                }
            }
        })
    }
}

#[test]
fn focus_list_prints_both_lists() {
    let p = FakePlugin::start(focus_read_fake());
    let r = p.fmb(&["focus", "list"]);
    assert!(r.ok, "{r:?}");
    assert!(r.stdout.contains("1145779256 []\n"), "{}", r.stdout);
    assert!(r.stdout.contains("1953983593 3=Old | 9=New\n"), "{}", r.stdout);
    assert!(p.received_verb("WRITE").is_empty() && p.received_verb("SENDJ").is_empty());
}

#[test]
fn focus_read_dumps_the_known_props_and_supports_at() {
    let p = FakePlugin::start(focus_read_fake());
    let r = p.fmb(&["focus", "read", "--id", "-1", "--at", "auto"]);
    assert!(r.ok, "{r:?}");
    assert!(r.stdout.contains("  minAge  {1886680684:\"16\", 1903577654:\"16\"}\n"), "{}", r.stdout);
    assert!(r.stdout.contains("  ca      {1298233430:\"13\"}\n"), "{}", r.stdout);
    assert!(r.stdout.contains("  name    ERR no such prop\n") || r.stdout.contains("  name    \"New\"\n"), "{}", r.stdout);
    assert!(r.stdout.contains("  region  ERR no such prop\n"), "{}", r.stdout);
    let reads = p.received_verb("READAT");
    assert_eq!(reads.len(), 1, "{:?}", p.received());
    assert!(reads[0].starts_with("READAT auto FM.UI.RecruitmentFocusItemReference|"), "{}", reads[0]);
    assert!(reads[0].contains(&format!("{}=-1|", FmbIds::FOCUS_ID)), "{}", reads[0]);
    assert_eq!(reads[0].matches(";;").count(), 9, "10 props in one request");
}

// ---------------------------------------------------------------------------------------------
// focus write commands

#[test]
fn focus_write_refuses_without_yes() {
    let p = FakePlugin::start(|_| "OK".into());
    for args in [
        &["focus", "write"][..],
        &["focus", "create"],
        &["focus", "create", "--position", "DC", "--position", "ML:oop"],
        &["focus", "create", "--any-position"],
        &["focus", "diff", "1", "1"],
        &["focus", "delete", "7"],
    ] {
        let r = p.fmb(args);
        assert!(!r.ok, "{args:?}");
        assert!(r.stderr.contains("--yes"), "{args:?}: {}", r.stderr);
    }
    assert!(p.received().is_empty(), "{:?}", p.received());
}

#[test]
fn focus_write_sets_ages_and_ranges() {
    let p = FakePlugin::start(focus_read_fake_writes());
    let r = p.fmb(&["--yes", "focus", "write", "--age-min", "17"]);
    assert!(r.ok, "{r:?}");
    let pairs = FmbIds::focus_pairs(CTX, -1);
    let writes = p.received_verb("WRITE");
    assert_eq!(writes.len(), 4, "{writes:?}");
    let prefix = format!("WRITE {ITEM}|{pairs}|{} ", FmbIds::FOCUS_AGE_MIN);
    let body = writes[0].strip_prefix(&prefix).unwrap_or_else(|| panic!("unexpected write: {}", writes[0]));
    assert_eq!(serde_json::from_str::<Value>(body).unwrap(), age_record(17));
    assert!(writes[2].contains(&format!("|{} ", FmbIds::FOCUS_CA)) && writes[2].contains("\"40\"") && writes[2].contains("\"200\""), "{}", writes[2]);
    assert!(writes[3].contains(&format!("|{} ", FmbIds::FOCUS_PA)) && writes[3].contains("\"140\""), "{}", writes[3]);
    assert!(r.stdout.contains("OK OK OK OK\nread (root):\n"), "{}", r.stdout);
}

fn focus_read_fake_writes() -> impl Fn(&str) -> String + Send + Sync + 'static {
    let reads = focus_read_fake();
    move |cmd| if cmd.starts_with("WRITE ") { "OK".into() } else { reads(cmd) }
}

/// Fake game for `focus create`: CA/PA levels start at 10 and follow the step events.
fn create_fake() -> impl Fn(&str) -> String + Send + Sync + 'static {
    let ca = Arc::new(AtomicI64::new(10));
    let pa = Arc::new(AtomicI64::new(10));
    move |cmd| {
        if cmd.starts_with("WRITE ") {
            return "OK".into();
        }
        if cmd.starts_with("SENDJ ") {
            let ev: i64 = cmd.split(' ').nth(1).and_then(|e| e.parse().ok()).unwrap_or(-1);
            let delta = if cmd.ends_with("\"1\"]") { 1 } else { -1 };
            match ev {
                FmbIds::FOCUS_CA_STEP => ca.fetch_add(delta, Ordering::SeqCst),
                FmbIds::FOCUS_PA_STEP => pa.fetch_add(delta, Ordering::SeqCst),
                _ => 0,
            };
            return "OK".into();
        }
        read_reply(cmd, |req| match prop_of(req) {
            FmbIds::FOCUS_CA => level_record(ca.load(Ordering::SeqCst)).to_string(),
            FmbIds::FOCUS_PA => level_record(pa.load(Ordering::SeqCst)).to_string(),
            FmbIds::FOCUS_NAME => "\"TB Wonderkids\"".into(),
            _ => "[]".into(),
        })
    }
}

#[test]
fn focus_create_steps_levels_adds_area_and_names() {
    let p = FakePlugin::start(create_fake());
    let r = p.fmb(&["--yes", "focus", "create"]);
    assert!(r.ok, "{r:?}");
    let pairs = FmbIds::focus_pairs(CTX, -1);
    let sendj = p.received_verb("SENDJ");
    let step = |ev: i64, dir: &str| format!("SENDJ {ev} {ITEM} {pairs} [\"SI.Core.DynamicNumber\",\"{dir}\"]");
    assert_eq!(sendj.iter().filter(|l| **l == step(FmbIds::FOCUS_CA_STEP, "1")).count(), 2, "10 -> 12: {sendj:?}");
    assert_eq!(sendj.iter().filter(|l| **l == step(FmbIds::FOCUS_PA_STEP, "1")).count(), 8, "10 -> 18: {sendj:?}");
    assert!(sendj.contains(&format!("SENDJ {} {ITEM} {pairs} null", FmbIds::FOCUS_ADD_AREA)), "{sendj:?}");
    assert!(sendj.iter().all(|l| !l.starts_with(&format!("SENDJ {} ", FmbIds::FOCUS_CONFIRM))), "no confirm without --confirm");
    let writes = p.received_verb("WRITE");
    assert!(writes.contains(&format!("WRITE {ITEM}|{pairs}|{} [\"System.String\",\"TB Wonderkids\"]", FmbIds::FOCUS_NAME)), "{writes:?}");
    assert!(writes.iter().any(|w| w.contains("318767126") && w.contains("South America (North)")), "{writes:?}");
    assert!(r.stdout.contains("CA -> 12  PA -> 18"), "{}", r.stdout);
    assert!(r.stdout.contains("  name \"TB Wonderkids\""), "{}", r.stdout);

    let r = p.fmb(&["--yes", "focus", "create", "--confirm", "--name", "Other"]);
    assert!(r.ok, "{r:?}");
    assert!(r.stdout.contains("confirm OK"), "{}", r.stdout);
    let confirm = format!("SENDJ {} {ITEM} {pairs} null", FmbIds::FOCUS_CONFIRM);
    assert_eq!(p.received_verb("SENDJ").iter().filter(|l| **l == confirm).count(), 1);
}

fn pitch_toggle(pairs: &str, in_possession: bool, bits: u64, slot: i32) -> String {
    let rec = json!({"type": "SI.Bindable.DynamicReference", "entries": [
        [FmbIds::FOCUS_POS_IN_POSSESSION, "System.Boolean", if in_possession { "True" } else { "False" }],
        num_entry(FmbIds::FOCUS_POS_BITS, bits as i64),
        num_entry(FmbIds::FOCUS_POS_SLOT, slot as i64)]});
    format!("SENDJ {} {ITEM} {pairs} {rec}", FmbIds::FOCUS_POSITION_TOGGLE)
}

#[test]
fn focus_create_unticks_any_position_and_toggles_the_pitch_cells() {
    let p = FakePlugin::start(create_fake());
    let r = p.fmb(&["--yes", "focus", "create", "--position", "DC", "--position", "ML:oop"]);
    assert!(r.ok, "{r:?}");
    let pairs = FmbIds::focus_pairs(CTX, -1);
    let any = |v: &str| format!("WRITE {ITEM}|{pairs}|{} [\"System.Boolean\",\"{v}\"]", FmbIds::FOCUS_ANY_POSITION);
    assert!(p.received_verb("WRITE").contains(&any("False")));
    let sendj = p.received_verb("SENDJ");
    assert!(sendj.contains(&pitch_toggle(&pairs, true, 16, -11)), "{sendj:?}");
    assert!(sendj.contains(&pitch_toggle(&pairs, false, 512, 1)), "{sendj:?}");
    assert!(r.stdout.contains("positions DC ML:oop"), "{}", r.stdout);

    let p = FakePlugin::start(create_fake());
    let r = p.fmb(&["--yes", "focus", "create", "--any-position"]);
    assert!(r.ok, "{r:?}");
    assert!(p.received_verb("WRITE").contains(&any("True")));
    let toggles = format!("SENDJ {} ", FmbIds::FOCUS_POSITION_TOGGLE);
    assert!(p.received_verb("SENDJ").iter().all(|l| !l.starts_with(&toggles)));
}

#[test]
fn focus_create_rejects_unknown_positions_before_writing_anything() {
    let p = FakePlugin::start(create_fake());
    let r = p.fmb(&["--yes", "focus", "create", "--position", "SW"]);
    assert!(!r.ok);
    assert!(r.stderr.contains("unknown --position `SW`"), "{}", r.stderr);
    assert!(p.received_verb("WRITE").is_empty() && p.received_verb("SENDJ").is_empty());
}

#[test]
fn focus_areas_prints_the_named_continents_and_regions_read_only() {
    let p = FakePlugin::start(|cmd| {
        assert!(cmd.starts_with("READ "), "{cmd}");
        read_reply(cmd, |req| {
            let id: i64 = req.split("1685218662=").nth(1).and_then(|r| r.split('|').next()).and_then(|i| i.parse().ok()).unwrap_or(0);
            match id {
                83_886_082 => "\"\\u0001AgAA\\u0002Europe\\u0001\"".into(),
                318_767_108 => "\"Central Europe\"".into(),
                _ => "null".into(),
            }
        })
    });
    let r = p.fmb(&["focus", "areas"]);
    assert!(r.ok, "{r:?}");
    assert_eq!(r.stdout, "83886082=Europe\n318767108=Central Europe\n");
}

#[test]
fn focus_diff_sends_the_event_and_prints_changed_props() {
    let sent = Arc::new(AtomicBool::new(false));
    let flag = sent.clone();
    let p = FakePlugin::start(move |cmd| {
        if cmd.starts_with("SENDJ ") {
            flag.store(true, Ordering::SeqCst);
            return "OK".into();
        }
        read_reply(cmd, |req| match prop_of(req) {
            FmbIds::FOCUS_CA if flag.load(Ordering::SeqCst) => level_record(12).to_string(),
            FmbIds::FOCUS_CA => level_record(10).to_string(),
            _ => "\"same\"".into(),
        })
    });
    let r = p.fmb(&["--yes", "focus", "diff", &FmbIds::FOCUS_CA_STEP.to_string(), "1"]);
    assert!(r.ok, "{r:?}");
    let pairs = FmbIds::focus_pairs(CTX, -1);
    assert_eq!(
        p.received_verb("SENDJ"),
        [format!("SENDJ {} {ITEM} {pairs} [\"SI.Core.DynamicNumber\",\"1\"]", FmbIds::FOCUS_CA_STEP)]
    );
    assert_eq!(p.received_verb("READ").iter().filter(|l| l.matches(";;").count() == 43).count(), 2, "two 44-prop snapshots");
    let expected = format!(
        "{}\n   before {}\n   after  {}\n",
        FmbIds::FOCUS_CA,
        level_record(10),
        level_record(12)
    );
    assert!(r.stdout.contains(&expected), "{}", r.stdout);
    assert_eq!(r.stdout.matches("before").count(), 1, "only the changed prop is printed: {}", r.stdout);
}

#[test]
fn focus_delete_sends_the_remove_event() {
    let p = FakePlugin::start(|_| "OK".into());
    let r = p.fmb(&["--yes", "focus", "delete", "7"]);
    assert!(r.ok, "{r:?}");
    assert_eq!(
        p.received_verb("SENDJ"),
        [format!(
            "SENDJ 53 FM.UI.ScoutingInfoReference {} [\"SI.Core.DynamicNumber\",\"7\"]",
            FmbIds::focus_info_pairs(CTX)
        )]
    );
    assert_eq!(FmbIds::FOCUS_REMOVE, 53);
}

// ---------------------------------------------------------------------------------------------
// recruit

#[derive(Default)]
struct Game {
    created: bool,
    removed: bool,
}

fn recruit_fake() -> impl Fn(&str) -> String + Send + Sync + 'static {
    let game = Arc::new(Mutex::new(Game::default()));
    move |cmd| {
        let mut g = game.lock().unwrap();
        if cmd.starts_with("WRITE ") {
            return "OK".into();
        }
        if cmd.starts_with("SENDJ ") {
            match cmd.split(' ').nth(1) {
                Some("55") => g.created = true,
                Some("53") => g.removed = true,
                _ => {}
            }
            return "OK".into();
        }
        let (created, removed) = (g.created, g.removed);
        read_reply(cmd, |req| {
            let prop = prop_of(req);
            if req.starts_with("FM.UI.SearchReference") {
                Value::Array(vec![person_ref(201)]).to_string()
            } else if req.starts_with("FM.UI.PersonReference") {
                "\"2000095557\"".into()
            } else if req.starts_with("FM.UI.ScoutingInfoReference") {
                let mut items = vec![focus_ref(3)];
                if created && !removed {
                    items.push(focus_ref(9));
                }
                Value::Array(items).to_string()
            } else {
                match prop {
                    FmbIds::FOCUS_AREAS => Value::Array(if created { vec![focus_ref(1), focus_ref(2)] } else { vec![] }).to_string(),
                    FmbIds::FOCUS_NAME if req.contains("1919314276=9") => "\"TB e2e\"".into(),
                    FmbIds::FOCUS_NAME => "\"Old\"".into(),
                    FmbIds::FOCUS_AGE_MIN => age_record(16).to_string(),
                    FmbIds::FOCUS_AGE_MAX => age_record(20).to_string(),
                    FmbIds::FOCUS_CA => level_record(13).to_string(),
                    FmbIds::FOCUS_PA => level_record(18).to_string(),
                    _ => "null".into(),
                }
            }
        })
    }
}

#[test]
fn recruit_refuses_without_yes_and_sends_nothing() {
    let p = FakePlugin::start(recruit_fake());
    let r = p.fmb(&["recruit"]);
    assert!(!r.ok);
    assert!(r.stderr.contains("--yes"), "{}", r.stderr);
    assert!(p.received().is_empty(), "{:?}", p.received());
}

#[test]
fn recruit_runs_end_to_end_and_deletes_the_focus() {
    let p = FakePlugin::start(recruit_fake());
    let r = p.fmb(&["--yes", "recruit"]);
    assert!(r.ok, "{r:?}");
    let out = &r.stdout;
    assert!(out.contains("findPerson Yilver Riascos: 201\n"), "{out}");
    assert!(out.contains("findPerson wrong unique_id: none\n"), "{out}");
    assert!(out.contains("pushShortlist: {\"added\":[\"Yilver Riascos\"],\"missing\":[\"Nobody Atall\"]}\n"), "{out}");
    assert!(out.contains("created: {\"id\":9,\"name\":\"TB e2e\"}\n"), "{out}");
    assert!(out.contains("read back: age 16 - 20 · CA 13 · PA 18 · areas 2\n"), "{out}");
    assert!(out.contains("after delete: Old\n"), "{out}");

    let sendj = p.received_verb("SENDJ");
    let remove = format!("SENDJ 53 FM.UI.ScoutingInfoReference {} [\"SI.Core.DynamicNumber\",\"9\"]", FmbIds::focus_info_pairs(CTX));
    assert_eq!(sendj.iter().filter(|l| **l == remove).count(), 1, "{sendj:?}");
    assert_eq!(sendj.iter().filter(|l| l.starts_with(&format!("SENDJ {} FM.UI.ActionReference", FmbIds::ACTION_EV))).count(), 1, "one shortlist add");
    let writes = p.received_verb("WRITE");
    assert!(writes.iter().any(|w| w.contains(&FmbIds::focus_nation(191).to_string()) && w.contains("Colombia")), "{writes:?}");
    assert!(writes.iter().any(|w| w.contains(&FmbIds::focus_nation(170).to_string()) && w.contains("Spain")), "{writes:?}");
}

#[test]
fn recruit_keep_does_not_delete() {
    let p = FakePlugin::start(recruit_fake());
    let r = p.fmb(&["--yes", "recruit", "--keep"]);
    assert!(r.ok, "{r:?}");
    assert!(r.stdout.contains("kept focus 9"), "{}", r.stdout);
    assert!(p.received_verb("SENDJ").iter().all(|l| !l.starts_with("SENDJ 53 ")), "{:?}", p.received_verb("SENDJ"));
    assert!(!r.stdout.contains("after delete"), "{}", r.stdout);
}

// ---------------------------------------------------------------------------------------------
// fixture

#[test]
fn fixture_prints_each_candidate_prop_and_the_first_fixtures() {
    let fixture = |opp: i64, date: i64| {
        json!(["FM.UI.FixtureReference", {"type": "FM.UI.FixtureReference", "pairs": [
            [FmbIds::FIXTURE_US, TEAM], [FmbIds::FIXTURE_OPP, opp], [FmbIds::FIXTURE_DATE, date]]}])
    };
    let list = Value::Array(vec![fixture(20, 5), fixture(21, 6), fixture(22, 7), fixture(23, 8)]);
    let p = FakePlugin::start(move |cmd| {
        if !cmd.starts_with("READ ") {
            return "ERR unexpected".into();
        }
        read_reply(cmd, |req| {
            let team_of = |r: &str| r.split("1685218662=").nth(1).and_then(|s| s.split('|').next()).and_then(|i| i.parse::<i64>().ok());
            match (prop_of(req), team_of(req)) {
                (FmbIds::TEAM_NAME, Some(TEAM)) => "\"\u{1}c\u{2}\u{1}Home FC\u{1}\"".into(),
                (FmbIds::TEAM_NAME, Some(20)) => "\"\u{1}c\u{2}\u{1}Opp Town\u{1}\"".into(),
                (FmbIds::TEAM_NAME, _) => "\"Other\"".into(),
                (FmbIds::TEAM_NEXT_FIXTURE, _) => list.to_string(),
                (1_148_676_708, _) => "null".into(),
                (1_668_247_142, _) => "[]".into(),
                _ => "ERR nope".into(),
            }
        })
    });
    let r = p.fmb(&["fixture"]);
    assert!(r.ok, "{r:?}");
    let out = &r.stdout;
    assert!(out.contains("1148676708 one\n   null\n"), "{out}");
    assert!(out.contains("1413904460 ERR nope\n"), "{out}");
    assert!(out.contains("1668247142 list(0)\n"), "{out}");
    let head = format!("{} list(4)\n", FmbIds::TEAM_NEXT_FIXTURE);
    assert!(out.contains(&head), "{out}");
    let first = format!(
        "   [Home FC vs Opp Town] {}={TEAM};{}=20;{}=5\n",
        FmbIds::FIXTURE_US,
        FmbIds::FIXTURE_OPP,
        FmbIds::FIXTURE_DATE
    );
    assert!(out.contains(&first), "{out}");
    assert!(out.contains("[Home FC vs Other]"), "{out}");
    assert_eq!(out.matches("vs").count(), 3, "only the first 3 fixtures: {out}");
    let first_read = &p.received_verb("READ")[0];
    assert_eq!(first_read.matches(";;").count(), 4, "five candidate props in one READ");
    assert!(first_read.contains(&format!("1685218662={TEAM}")), "{first_read}");
    assert!(p.received_verb("WRITE").is_empty() && p.received_verb("SENDJ").is_empty());
}
