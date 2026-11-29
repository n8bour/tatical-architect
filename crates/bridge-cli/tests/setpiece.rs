mod common;
use common::FakePlugin;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use ta_core::live::FmbIds;
use ta_core::types::BridgeContext;

const NUM: &str = "SI.Core.DynamicNumber";
const STR: &str = "System.String";
const DYN: &str = "SI.Bindable.DynamicReference";
/// Options every fake slot offers: (id, label).
const OPTIONS: [(i32, &str); 6] = [
    (2, "Stay Back"),
    (4, "Attack Penalty Spot"),
    (5, "Attack Near Post"),
    (6, "Attack Far Post"),
    (9, "Attack Far Post Late"),
    (12, "Short Corner"),
];

fn pairs() -> String {
    FmbIds::sp_pairs(BridgeContext { manager: 17_439_426, team: 402_653_436 })
}

fn label_of(id: i32) -> &'static str {
    OPTIONS.iter().find(|o| o.0 == id).map(|o| o.1).unwrap_or("?")
}

struct Slot {
    group: i32,
    slot: i32,
    name: &'static str,
    person: i64,
    option: i32,
}

struct Screen {
    /// `false`: FM shows another screen (`kind` -1).
    open: bool,
    /// Engine view set by `SETDATA 7600:4` (1 attacking, 2 defending).
    view: i32,
    tab: (String, String),
    slots: Vec<Slot>,
}

/// Option record the screen shows for the current option or inside the options list.
fn option_rec(id: i32) -> Value {
    json!({"type": DYN, "entries": [
        [FmbIds::KEY_PAYLOAD, STR, label_of(id)],
        [FmbIds::KEY_NUMBER, DYN, {"type": DYN, "entries": [[FmbIds::SP_ROUTINE_OPTION, NUM, id.to_string()]]}],
    ]})
}

fn slot_rec(s: &Slot) -> Value {
    let options: Vec<Value> = OPTIONS
        .iter()
        .map(|o| json!(["Item", {"type": DYN, "entries": [[FmbIds::SP_ROUTINE_OPT_ITEM, DYN, option_rec(o.0)]]}]))
        .collect();
    json!({"type": DYN, "entries": [
        [FmbIds::SP_ROUTINE_SLOT, NUM, s.slot.to_string()],
        [FmbIds::SP_ROUTINE_NAME, STR, s.name],
        [FmbIds::SP_ROUTINE_PERSON, "Ref", {"type": FmbIds::REF_PERSON, "pairs": [
            [FmbIds::PAIR_TYPE_KEY, FmbIds::PAIR_TYPE_PERSON_OR_TEAM],
            [FmbIds::PAIR_SESSION_KEY, FmbIds::PAIR_SESSION_DEFAULT],
            [FmbIds::KEY_PERSON_ID, s.person],
        ]}],
        [FmbIds::SP_ROUTINE_CURRENT, DYN, option_rec(s.option)],
        [FmbIds::SP_ROUTINE_OPTIONS, "List", options],
    ]})
}

fn group_rec(group: i32, slots: &[Slot]) -> Value {
    let list: Vec<Value> = slots.iter().filter(|s| s.group == group).map(|s| json!(["Slot", slot_rec(s)])).collect();
    json!(["Group", {"type": DYN, "entries": [
        [FmbIds::SP_ROUTINE_GROUP, NUM, group.to_string()],
        [FmbIds::SP_ROUTINE_SLOTS, "List", list],
    ]}])
}

impl Screen {
    /// Attacking corner: group 1 in the box (far/near/centre), group 2 out of the box (short), all on "Stay Back".
    fn attacking() -> Self {
        let slot = |group, slot, name, person| Slot { group, slot, name, person, option: 2 };
        Self {
            open: true,
            view: 1,
            tab: ("0".into(), "Corners".into()),
            slots: vec![slot(1, 0, "far", 111), slot(1, 1, "near", 222), slot(1, 2, "centre", 333), slot(2, 0, "short", 444)],
        }
    }

    /// The routine record `READAT auto … SP_ROUTINE_PROP` returns.
    fn routine(&self) -> Value {
        if !self.open {
            return json!({"type": DYN, "entries": [[FmbIds::SP_ROUTINE_KIND, NUM, "-1"]]});
        }
        if self.view == 2 {
            let defending = vec![
                Slot { group: 1, slot: 0, name: "zn", person: 555, option: 2 },
                Slot { group: 1, slot: 1, name: "zc", person: 666, option: 2 },
            ];
            return json!({"type": DYN, "entries": [
                [FmbIds::SP_ROUTINE_KIND, NUM, "0"],
                [FmbIds::SP_ROUTINE_SIDE, NUM, "1"],
                [FmbIds::SP_ROUTINE_IN_BOX, "List", [group_rec(1, &defending)]],
                [FmbIds::SP_ROUTINE_OUT_BOX, "List", []],
            ]});
        }
        json!({"type": DYN, "entries": [
            [FmbIds::SP_ROUTINE_KIND, NUM, "5"],
            [FmbIds::SP_ROUTINE_SIDE, NUM, "0"],
            [FmbIds::SP_ROUTINE_IN_BOX, "List", [group_rec(1, &self.slots)]],
            [FmbIds::SP_ROUTINE_OUT_BOX, "List", [group_rec(2, &self.slots)]],
        ]})
    }

    fn prop(&self, prop: i64) -> String {
        if prop == FmbIds::SP_ROUTINE_PROP {
            self.routine().to_string()
        } else if prop == FmbIds::SP_PROP_TYPE {
            // FM text carries control characters: the client has to clean them
            json!({"type": DYN, "entries": [
                [FmbIds::KEY_NUMBER, NUM, self.tab.0],
                [FmbIds::KEY_PAYLOAD, STR, format!("\u{1}\u{2}{}", self.tab.1)],
            ]})
            .to_string()
            .replace("\\u0001", "\u{1}")
            .replace("\\u0002", "\u{2}")
        } else {
            "0".into()
        }
    }

    /// Applies a `SP_ROUTINE_EV` event (`{label, number: {group, slot, option, kind, flag}}`).
    fn set_instruction(&mut self, rec: &Value) {
        let num = |entries: &Value, key: i64| -> i32 {
            entries
                .as_array()
                .and_then(|e| e.iter().find(|x| x[0] == json!(key)))
                .and_then(|x| x[2].as_str())
                .and_then(|s| s.parse().ok())
                .unwrap_or(-1)
        };
        let inner = &rec["entries"][1][2]["entries"];
        let (group, slot, option) = (num(inner, FmbIds::SP_ROUTINE_GROUP), num(inner, FmbIds::SP_ROUTINE_SLOT), num(inner, FmbIds::SP_ROUTINE_OPTION));
        if let Some(s) = self.slots.iter_mut().find(|s| s.group == group && s.slot == slot) {
            s.option = option;
        }
    }
}

struct Fake {
    plugin: FakePlugin,
    screen: Arc<Mutex<Screen>>,
    fail_read: Arc<AtomicBool>,
}

fn fake(screen: Screen) -> Fake {
    let screen = Arc::new(Mutex::new(screen));
    let fail_read = Arc::new(AtomicBool::new(false));
    let (st, fail) = (screen.clone(), fail_read.clone());
    let plugin = FakePlugin::start(move |cmd| {
        let mut st = st.lock().unwrap();
        let mut parts = cmd.splitn(2, ' ');
        match parts.next().unwrap_or("") {
            "READAT" => {
                if fail.load(Ordering::SeqCst) {
                    return "ERR screen gone".into();
                }
                let body = parts.next().unwrap_or("").strip_prefix("auto ").unwrap_or("");
                let replies: Vec<String> = body
                    .split(";;")
                    .map(|req| {
                        let prop: i64 = req.trim().rsplit('|').next().and_then(|p| p.parse().ok()).unwrap_or(0);
                        st.prop(prop)
                    })
                    .collect();
                format!("OK {}", replies.join("\u{1e}"))
            }
            "SENDJ" => {
                let mut f = cmd.splitn(5, ' ');
                let ev: i64 = f.nth(1).and_then(|e| e.parse().ok()).unwrap_or(0);
                if ev == FmbIds::SP_ROUTINE_EV {
                    let rec: Value = serde_json::from_str(f.nth(2).unwrap_or("null")).unwrap_or(Value::Null);
                    st.set_instruction(&rec);
                }
                "OK".into()
            }
            "WRITEUI" => {
                let json = cmd.splitn(3, ' ').nth(2).unwrap_or("null");
                let rec: Value = serde_json::from_str(json).unwrap_or(Value::Null);
                st.tab = (
                    rec["entries"][0][2].as_str().unwrap_or("").to_string(),
                    rec["entries"][1][2].as_str().unwrap_or("").to_string(),
                );
                "OK".into()
            }
            "SETDATA" => {
                st.view = if cmd.contains("\"2\"") { 2 } else { 1 };
                "OK".into()
            }
            _ => "ERR unknown command".into(),
        }
    });
    Fake { plugin, screen, fail_read }
}

/// The `SENDJ` line `fmb` has to send for one slot instruction.
fn slot_event(group: i32, slot: i32, option: i32, label: &str, kind: i32) -> String {
    let rec = json!({"type": DYN, "entries": [
        [FmbIds::KEY_PAYLOAD, STR, label],
        [FmbIds::KEY_NUMBER, DYN, {"type": DYN, "entries": [
            [FmbIds::SP_ROUTINE_GROUP, NUM, group.to_string()],
            [FmbIds::SP_ROUTINE_SLOT, NUM, slot.to_string()],
            [FmbIds::SP_ROUTINE_OPTION, NUM, option.to_string()],
            [FmbIds::SP_ROUTINE_KIND, NUM, kind.to_string()],
            [FmbIds::SP_ROUTINE_FLAG, NUM, "0"],
        ]}],
    ]});
    format!("SENDJ {} FM.UI.SetPieceReference {} {rec}", FmbIds::SP_ROUTINE_EV, pairs())
}

fn lines(out: &str) -> Vec<&str> {
    out.lines().collect()
}

#[test]
fn show_prints_kind_groups_and_options() {
    let f = fake(Screen::attacking());
    let r = f.plugin.fmb(&["setpiece", "show", "--options"]);
    assert!(r.ok, "{r:?}");
    let out = lines(&r.stdout);
    assert_eq!(out[0], "kind 5 att/def 0");
    assert_eq!(out[1], " group 1 far=Stay Back(2) | near=Stay Back(2) | centre=Stay Back(2)");
    assert!(out[2].starts_with("   options: Stay Back=2 ; Attack Penalty Spot=4 ; Attack Near Post=5 ; Attack Far Post=6"), "{}", out[2]);
    assert_eq!(out[3], " group 2 short=Stay Back(2)");
    assert_eq!(out[4], "   options: Stay Back=2 ; Attack Penalty Spot=4 ; Attack Near Post=5 ; Attack Far Post=6 ; Attack Far Post Late=9 ; Short Corner=12");
    let sent = f.plugin.received();
    assert_eq!(sent.len(), 2, "REFS (context) and one READAT: {sent:?}");
    assert_eq!(sent[1], format!("READAT auto FM.UI.SetPieceReference|{}|{}", pairs(), FmbIds::SP_ROUTINE_PROP));
    assert!(f.plugin.received_verb("SENDJ").is_empty());
    // without the flag no options line
    let r = f.plugin.fmb(&["setpiece", "show"]);
    assert!(r.ok && !r.stdout.contains("options:"), "{r:?}");
}

#[test]
fn show_fails_when_the_read_is_rejected() {
    let f = fake(Screen::attacking());
    f.fail_read.store(true, Ordering::SeqCst);
    let r = f.plugin.fmb(&["setpiece", "show"]);
    assert!(!r.ok);
    assert!(r.stderr.contains("error:"), "{}", r.stderr);
}

#[test]
fn state_summarises_routine_tab_and_flag() {
    let f = fake(Screen::attacking());
    let r = f.plugin.fmb(&["setpiece", "state"]);
    assert!(r.ok, "{r:?}");
    assert_eq!(r.stdout.trim_end(), format!("routine kind 5 att/def 0 | tab 0 Corners | {}=0", FmbIds::SP_ROUTINE_FLAG));
    let readat = f.plugin.received().into_iter().find(|l| l.starts_with("READAT")).unwrap();
    let want: Vec<String> = [FmbIds::SP_ROUTINE_PROP, FmbIds::SP_PROP_TYPE, FmbIds::SP_ROUTINE_FLAG]
        .iter()
        .map(|p| format!("FM.UI.SetPieceReference|{}|{p}", pairs()))
        .collect();
    assert_eq!(readat, format!("READAT auto {}", want.join(";;")));
}

#[test]
fn tab_refuses_without_yes_and_writes_ui_with_it() {
    let f = fake(Screen::attacking());
    let r = f.plugin.fmb(&["setpiece", "tab", "1", "Shooting Range"]);
    assert!(!r.ok);
    assert!(r.stderr.contains("--yes"), "{}", r.stderr);
    assert!(f.plugin.received().is_empty(), "{:?}", f.plugin.received());

    let r = f.plugin.fmb(&["--yes", "setpiece", "tab", "1", "Shooting Range"]);
    assert!(r.ok, "{r:?}");
    assert_eq!(r.stdout.trim_end(), "OK");
    let rec = json!({"type": DYN, "entries": [
        [FmbIds::KEY_NUMBER, NUM, "1"],
        [FmbIds::KEY_PAYLOAD, STR, "Shooting Range"],
    ]});
    assert_eq!(f.plugin.received_verb("WRITEUI"), [format!("WRITEUI FM.UI.SetPieceReference|-|{} {rec}", FmbIds::SP_PROP_TYPE)]);
}

#[test]
fn tabs_walks_the_three_tabs_and_prints_state_each_time() {
    let f = fake(Screen::attacking());
    assert!(!f.plugin.fmb(&["setpiece", "tabs"]).ok);
    assert!(f.plugin.received().is_empty());

    let r = f.plugin.fmb(&["--yes", "setpiece", "tabs"]);
    assert!(r.ok, "{r:?}");
    let writes = f.plugin.received_verb("WRITEUI");
    assert_eq!(writes.len(), 3);
    for (w, (n, label)) in writes.iter().zip([(1, "Shooting Range"), (2, "Attacking Third"), (0, "Corners")]) {
        assert!(w.contains(&format!("\"{label}\"")) && w.contains(&format!("\"{n}\"")), "{w}");
    }
    assert_eq!(r.stdout.matches("routine kind 5").count(), 4, "state before and after each tab: {}", r.stdout);
    assert!(r.stdout.contains("| tab 2 Attacking Third |"), "{}", r.stdout);
    assert!(r.stdout.trim_end().ends_with(&format!("tab 0 Corners | {}=0", FmbIds::SP_ROUTINE_FLAG)), "{}", r.stdout);
    assert_eq!(f.screen.lock().unwrap().tab.1, "Corners");
}

#[test]
fn slot_refuses_without_yes_and_sets_the_instruction_with_it() {
    let f = fake(Screen::attacking());
    let r = f.plugin.fmb(&["setpiece", "slot", "1", "0", "6", "Attack Far Post"]);
    assert!(!r.ok);
    assert!(r.stderr.contains("--yes"), "{}", r.stderr);
    assert!(f.plugin.received().is_empty());

    let r = f.plugin.fmb(&["--yes", "setpiece", "slot", "1", "0", "6", "Attack Far Post"]);
    assert!(r.ok, "{r:?}");
    assert_eq!(f.plugin.received_verb("SENDJ"), [slot_event(1, 0, 6, "Attack Far Post", 5)]);
    assert_eq!(
        lines(&r.stdout),
        [
            "OK",
            "group 1 slot 0 far | Attack Far Post",
            "group 1 slot 1 near | Stay Back",
            "group 1 slot 2 centre | Stay Back",
            "group 2 slot 0 short | Stay Back",
        ]
    );
}

#[test]
fn slot_kind_flag_reaches_the_event() {
    let f = fake(Screen::attacking());
    let r = f.plugin.fmb(&["--yes", "setpiece", "slot", "--kind", "0", "2", "1", "9", "Zonal"]);
    assert!(r.ok, "{r:?}");
    assert_eq!(f.plugin.received_verb("SENDJ"), [slot_event(2, 1, 9, "Zonal", 0)]);
}

fn move_event(src_group: i32, src_slot: i32, dst: Value) -> String {
    let n = |k: i64, v: i32| json!([k, NUM, v.to_string()]);
    let flags = || vec![n(FmbIds::TACTIC_MOVE_IP, 0), n(FmbIds::TACTIC_MOVE_SLOT, 1), json!([877_999_731_i64, NUM, "0"])];
    let mut from = vec![json!([FmbIds::TACTIC_MOVE_FROM, DYN, {"type": DYN, "entries": [
        n(FmbIds::SP_ROUTINE_SLOT, src_slot), n(FmbIds::SP_ROUTINE_GROUP, src_group)]}])];
    from.extend(flags());
    let mut to = vec![json!([FmbIds::TACTIC_MOVE_TO, DYN, dst])];
    to.extend(flags());
    let rec = json!({"type": "SI.Core.Record", "entries": [
        [FmbIds::TACTIC_MOVE_FROM, "SI.Core.Record", {"type": "SI.Core.Record", "entries": from}],
        [FmbIds::TACTIC_MOVE_TO, "SI.Core.Record", {"type": "SI.Core.Record", "entries": to}],
    ]});
    format!("SENDJ {} FM.UI.SetPieceReference {} {rec}", FmbIds::SP_TODO_SLOT_MOVE, pairs())
}

#[test]
fn move_refuses_without_yes_and_sends_group_and_slot_moves_with_it() {
    let f = fake(Screen::attacking());
    let r = f.plugin.fmb(&["setpiece", "move", "1", "0", "group", "2"]);
    assert!(!r.ok);
    assert!(r.stderr.contains("--yes"), "{}", r.stderr);
    assert!(f.plugin.received().is_empty());

    let r = f.plugin.fmb(&["--yes", "setpiece", "move", "1", "0", "group", "2"]);
    assert!(r.ok, "{r:?}");
    let to_group = json!({"type": DYN, "entries": [[FmbIds::SP_ROUTINE_GROUP, NUM, "2"]]});
    assert_eq!(f.plugin.received_verb("SENDJ"), [move_event(1, 0, to_group)]);
    assert_eq!(
        lines(&r.stdout),
        ["OK", "group 1 far=Stay Back | near=Stay Back | centre=Stay Back", "group 2 short=Stay Back"]
    );

    let r = f.plugin.fmb(&["--yes", "setpiece", "move", "1", "2", "slot", "2", "3"]);
    assert!(r.ok, "{r:?}");
    let to_slot = json!({"type": DYN, "entries": [[FmbIds::SP_ROUTINE_SLOT, NUM, "3"], [FmbIds::SP_ROUTINE_GROUP, NUM, "2"]]});
    assert_eq!(f.plugin.received_verb("SENDJ")[1], move_event(1, 2, to_slot));
}

#[test]
fn view_1_is_read_only() {
    let f = fake(Screen::attacking());
    let r = f.plugin.fmb(&["setpiece", "view", "1"]);
    assert!(r.ok, "{r:?}");
    assert_eq!(r.stdout.lines().next(), Some("kind 5 att/def 0"));
    assert!(f.plugin.received_verb("SETDATA").is_empty());
}

#[test]
fn view_2_refuses_without_yes_then_switches_and_restores_view_1() {
    let f = fake(Screen::attacking());
    let r = f.plugin.fmb(&["setpiece", "view", "2"]);
    assert!(!r.ok);
    assert!(r.stderr.contains("--yes"), "{}", r.stderr);
    assert!(f.plugin.received().is_empty());

    let r = f.plugin.fmb(&["--yes", "setpiece", "view", "2"]);
    assert!(r.ok, "{r:?}");
    assert_eq!(
        f.plugin.received_verb("SETDATA"),
        ["SETDATA 7600:4 [\"SI.Core.DynamicNumber\",\"2\"]", "SETDATA 7600:4 [\"SI.Core.DynamicNumber\",\"1\"]"]
    );
    let order: Vec<String> = f
        .plugin
        .received()
        .into_iter()
        .filter(|l| l.starts_with("SETDATA") || l.starts_with("READAT"))
        .map(|l| l.split_whitespace().next().unwrap().to_string())
        .collect();
    assert_eq!(order, ["SETDATA", "READAT", "SETDATA"], "read happens while the defending view is active");
    assert_eq!(lines(&r.stdout), ["kind 0 att/def 1", " group 1 zn=Stay Back(2) | zc=Stay Back(2)"]);
    assert_eq!(f.screen.lock().unwrap().view, 1);
}

#[test]
fn view_2_restores_view_1_even_when_the_read_fails() {
    let f = fake(Screen::attacking());
    f.fail_read.store(true, Ordering::SeqCst);
    let r = f.plugin.fmb(&["--yes", "setpiece", "view", "2"]);
    assert!(!r.ok);
    assert_eq!(
        f.plugin.received_verb("SETDATA"),
        ["SETDATA 7600:4 [\"SI.Core.DynamicNumber\",\"2\"]", "SETDATA 7600:4 [\"SI.Core.DynamicNumber\",\"1\"]"]
    );
    assert_eq!(f.screen.lock().unwrap().view, 1);
}

/// The four `SENDJ` lines of a full apply of the fake plan: far, near, centre and `short` (4th key = spot).
fn applied_events() -> Vec<String> {
    vec![
        slot_event(1, 0, 6, "Attack Far Post", 5),
        slot_event(1, 1, 5, "Attack Near Post", 5),
        slot_event(1, 2, 4, "Attack Penalty Spot", 5),
        slot_event(2, 0, 4, "Attack Penalty Spot", 5),
    ]
}

#[test]
fn routine_refuses_without_yes_before_any_io() {
    let f = fake(Screen::attacking());
    let r = f.plugin.fmb(&["setpiece", "routine"]);
    assert!(!r.ok);
    assert!(r.stderr.contains("--yes"), "{}", r.stderr);
    assert!(f.plugin.received().is_empty(), "{:?}", f.plugin.received());
}

#[test]
fn routine_applies_the_fake_plan_and_restores_every_slot() {
    let f = fake(Screen::attacking());
    let r = f.plugin.fmb(&["--yes", "setpiece", "routine"]);
    assert!(r.ok, "{r:?}");
    let out = &r.stdout;
    assert!(out.contains("plugin 0.4.2 routines supported: true"), "{out}");
    assert!(out.contains("kind 5 side 0\n  g1 far person 111: Stay Back (2)\n  g1 near person 222: Stay Back (2)"), "{out}");
    assert!(out.contains("\napply:\nAttacking corner: P111/far: Attack Far Post · P222/near: Attack Near Post · P333/centre: Attack Penalty Spot · P444/spot: Attack Penalty Spot\n"), "{out}");
    assert!(out.contains("\nafter:\n  g1 far person 111: Attack Far Post (6)\n  g1 near person 222: Attack Near Post (5)"), "{out}");
    assert!(out.trim_end().ends_with("\nrestored: yes, identical to before"), "{out}");

    let mut want = applied_events();
    want.extend([
        slot_event(1, 0, 2, "Stay Back", 5),
        slot_event(1, 1, 2, "Stay Back", 5),
        slot_event(1, 2, 2, "Stay Back", 5),
        slot_event(2, 0, 2, "Stay Back", 5),
    ]);
    assert_eq!(f.plugin.received_verb("SENDJ"), want);
    assert!(f.screen.lock().unwrap().slots.iter().all(|s| s.option == 2));
}

#[test]
fn routine_keep_leaves_the_applied_plan() {
    let f = fake(Screen::attacking());
    let r = f.plugin.fmb(&["--yes", "setpiece", "routine", "--keep"]);
    assert!(r.ok, "{r:?}");
    assert!(!r.stdout.contains("restored:"), "{}", r.stdout);
    assert_eq!(f.plugin.received_verb("SENDJ"), applied_events());
    let st = f.screen.lock().unwrap();
    assert_eq!(st.slots.iter().map(|s| s.option).collect::<Vec<_>>(), [6, 5, 4, 4]);
}

#[test]
fn routine_fails_when_the_set_pieces_screen_is_not_open() {
    let mut screen = Screen::attacking();
    screen.open = false;
    let f = fake(screen);
    let r = f.plugin.fmb(&["--yes", "setpiece", "routine"]);
    assert!(!r.ok);
    assert!(r.stderr.contains("Set Pieces screen not open in FM"), "{}", r.stderr);
    assert!(f.plugin.received_verb("SENDJ").is_empty());
}
