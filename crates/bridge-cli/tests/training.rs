//! `fmb training …` integration tests against a fake TCP plugin (`FakePlugin`).

mod common;
use common::{base_reply, run_fmb, FakePlugin, Output};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use ta_core::live::fmbridge::{dyn_bool, dyn_entry, dyn_num, dyn_ref, dyn_str};
use ta_core::live::FmbIds;
use ta_core::types::BridgeContext;

const MANAGER: i64 = 17_439_426;
const TEAM: i64 = 402_653_436;
const CTX: BridgeContext = BridgeContext {
    manager: MANAGER,
    team: TEAM,
};

fn assert_refused(r: &Output, p: &FakePlugin, label: &str) {
    assert!(!r.ok, "{label}: expected refusal, got {r:?}");
    assert!(r.stderr.contains("--yes"), "{label}: {}", r.stderr);
    assert!(
        p.received().is_empty(),
        "{label}: nothing may be sent without --yes: {:?}",
        p.received()
    );
}

fn person_ref(id: i64) -> Value {
    json!({
        "type": FmbIds::REF_PERSON,
        "pairs": [
            [FmbIds::PAIR_TYPE_KEY, FmbIds::PAIR_TYPE_PERSON_OR_TEAM],
            [FmbIds::PAIR_SESSION_KEY, FmbIds::PAIR_SESSION_DEFAULT],
            [FmbIds::KEY_PERSON_ID, id],
        ]
    })
}

fn team_ref(id: i64) -> Value {
    json!({
        "type": FmbIds::REF_TEAM,
        "pairs": [
            [FmbIds::PAIR_TYPE_KEY, FmbIds::PAIR_TYPE_PERSON_OR_TEAM],
            [FmbIds::PAIR_SESSION_KEY, FmbIds::PAIR_SESSION_DEFAULT],
            [FmbIds::KEY_PERSON_ID, id],
        ]
    })
}

fn prop_of(req: &str) -> i64 {
    req.rsplit('|')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

fn read_reply(cmd: &str, one: impl Fn(&str) -> String) -> String {
    let body = cmd
        .split_once("FM.UI.")
        .map(|(_, rest)| format!("FM.UI.{rest}"))
        .unwrap_or_default();
    let parts: Vec<String> = body.split(";;").map(|r| one(r.trim())).collect();
    format!("OK {}", parts.join("\x1e"))
}

fn coach_cat_entry(
    can: bool,
    assigned: bool,
    internal_id: i64,
    cat_id: i32,
    stars: i32,
) -> Value {
    dyn_ref(vec![
        dyn_bool(FmbIds::TR_KEY_COACH_CAN, can),
        dyn_bool(FmbIds::TR_KEY_COACH_ASSIGNED, assigned),
        dyn_entry(
            FmbIds::TR_KEY_COACH_TARGET,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![
                dyn_num(FmbIds::TR_KEY_COACH_INTERNAL_ID, internal_id),
                dyn_num(FmbIds::TR_KEY_COACH_CAT_ID, cat_id),
            ]),
        ),
        dyn_entry(
            FmbIds::TR_KEY_COACH_RATING,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![dyn_num(FmbIds::TR_KEY_COACH_RATING_CUR, stars)]),
        ),
    ])
}

/// `TREE` week reads: every week editable, showing the schedule last applied to it (uid 0 = none).
fn tree_weeks_reply(cmd: &str, applied: &Mutex<HashMap<String, i64>>) -> String {
    let spec: Value = serde_json::from_str(&cmd["TREE ".len()..]).unwrap();
    let applied = applied.lock().unwrap();
    let nodes: Vec<String> = spec["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| {
            let monday = node["set"][2][1][1].as_str().unwrap();
            let uid = applied.get(monday).copied().unwrap_or(0);
            json!([
                dyn_ref(vec![]),
                monday,
                "True",
                uid.to_string(),
                "",
                null,
                null
            ])
            .to_string()
        })
        .collect();
    format!("OK {}", nodes.join("\u{1e}"))
}

fn te_report() -> Value {
    let pct = |p: i64| json!([FmbIds::TE_KEY_VALUE, "R", {"entries": [[FmbIds::TE_KEY_PCT, "N", p.to_string()]]}]);
    let node = |k: i64, entries: Vec<Value>| json!([k, "R", {"entries": entries}]);
    let text = |s: &str| json!([FmbIds::TE_KEY_FEEDBACK, "R", {"entries": [[FmbIds::TE_KEY_TEXT, "S", s]]}]);
    json!({"entries": [
        pct(53),
        node(FmbIds::TE_KEY_NEXT_MATCH, vec![pct(65), text("We know \u{1}AwAA\u{2}St. Gallen\u{1}'s players.")]),
        node(FmbIds::TE_KEY_ABILITY, vec![pct(55), text("\u{1}AwAA\u{1}")]),
        node(FmbIds::TE_KEY_BUY_IN, vec![pct(45)]),
        node(FmbIds::TE_KEY_TU, vec![pct(54), node(FmbIds::TE_KEY_COMPLEXITY, vec![pct(24)])]),
    ]})
}

fn training_fake() -> impl Fn(&str) -> String + Send + Sync + 'static {
    let slot0_sid = Arc::new(AtomicI32::new(300));
    let applied_weeks: Arc<Mutex<HashMap<String, i64>>> = Arc::default();
    move |cmd| {
        if cmd.starts_with("TREE ") {
            return tree_weeks_reply(cmd, &applied_weeks);
        }
        let confirm_week = format!(
            "SENDJ {} FM.UI.CalendarReference ",
            FmbIds::CAL_EV_CONFIRM_SCHEDULE
        );
        if cmd.starts_with(&confirm_week) {
            let payload: Value = serde_json::from_str(&cmd[cmd.find('{').unwrap()..]).unwrap();
            let field = |rec: &Value, key: i64| -> Value {
                rec["entries"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|e| e[0].as_i64() == Some(key))
                    .map(|e| e[2].clone())
                    .unwrap()
            };
            let monday = field(&payload, FmbIds::CAL_KEY_DATE);
            let desc = field(&payload, FmbIds::CAL_SCHED_KEY_DESCRIPTOR);
            let uid = field(&desc, FmbIds::SCHED_KEY_UID);
            applied_weeks.lock().unwrap().insert(
                monday.as_str().unwrap().to_string(),
                uid.as_str().unwrap().parse().unwrap(),
            );
            return "OK".into();
        }
        if cmd.starts_with(&format!("SENDJ {} ", FmbIds::CAL_EV_CONFIRM_SESSION)) {
            if let Some(idx) = cmd.find('{') {
                if let Ok(v) = serde_json::from_str::<Value>(&cmd[idx..]) {
                    if let Some(sid) = v
                        .get("entries")
                        .and_then(Value::as_array)
                        .and_then(|arr| arr.first())
                        .and_then(Value::as_array)
                        .and_then(|a| a.get(2))
                        .and_then(Value::as_str)
                        .and_then(|s| s.parse::<i32>().ok())
                    {
                        slot0_sid.store(sid, Ordering::SeqCst);
                    }
                }
            }
            return "OK".into();
        }
        if cmd.starts_with("SENDJ ") || cmd.starts_with("WRITE ") {
            return "OK".into();
        }
        if cmd.starts_with("READ ") || cmd.starts_with("READAT ") {
            return read_reply(cmd, |req| {
                let prop = prop_of(req);
                if req.starts_with(FmbIds::REF_TACTIC) && prop == FmbIds::TE_PROP_REPORT {
                    te_report().to_string()
                } else if req.starts_with(FmbIds::REF_TEAM_TRAINING) {
                    match prop {
                        FmbIds::TR_PROP_COACH_ASSIGNMENTS => {
                            let mut c1_entries = vec![dyn_entry(
                                FmbIds::TR_KEY_COACH_PERSON,
                                FmbIds::REF_PERSON,
                                person_ref(701),
                            )];
                            let mut c2_entries = vec![dyn_entry(
                                FmbIds::TR_KEY_COACH_PERSON,
                                FmbIds::REF_PERSON,
                                person_ref(702),
                            )];
                            for &(cat_id, cat_key) in &FmbIds::TR_COACH_CAT_KEYS {
                                // Coach 1: specialist on 0..=1, already assigned only on 0.
                                c1_entries.push(dyn_entry(
                                    cat_key,
                                    "SI.Bindable.DynamicReference",
                                    coach_cat_entry(cat_id <= 1, cat_id == 0, 8801, cat_id, 18),
                                ));
                                // Coach 2: general coach 2..=8, unassigned.
                                c2_entries.push(dyn_entry(
                                    cat_key,
                                    "SI.Bindable.DynamicReference",
                                    coach_cat_entry(cat_id >= 2, false, 8802, cat_id, 15),
                                ));
                            }
                            let workloads: Vec<Value> = FmbIds::TR_COACH_CAT_KEYS
                                .iter()
                                .map(|&(cat_id, cat_key)| dyn_num(cat_key, cat_id + 1))
                                .collect();
                            let best: Vec<Value> = FmbIds::TR_COACH_CAT_KEYS
                                .iter()
                                .map(|&(_cat_id, cat_key)| dyn_num(cat_key, 9))
                                .collect();
                            dyn_ref(vec![
                                dyn_entry(
                                    FmbIds::TR_KEY_COACH_LIST,
                                    "System.Collections.Generic.List`1",
                                    json!([
                                        ["SI.Bindable.DynamicReference", dyn_ref(c1_entries)],
                                        ["SI.Bindable.DynamicReference", dyn_ref(c2_entries)],
                                    ]),
                                ),
                                dyn_entry(
                                    FmbIds::TR_KEY_COACH_WORKLOADS,
                                    "SI.Bindable.DynamicReference",
                                    dyn_ref(workloads),
                                ),
                                dyn_entry(
                                    FmbIds::TR_KEY_COACH_BEST_STARS,
                                    "SI.Bindable.DynamicReference",
                                    dyn_ref(best),
                                ),
                            ])
                            .to_string()
                        }
                        FmbIds::TR_PROP_REST_CONDITIONS => json!([
                            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                dyn_num(FmbIds::TR_KEY_REST_TIER, 0),
                                dyn_entry(FmbIds::TR_KEY_REST_VAL, "SI.Bindable.DynamicReference", dyn_ref(vec![
                                    dyn_num(FmbIds::KEY_NUMBER, 0),
                                    dyn_str(FmbIds::KEY_PAYLOAD, "No pitch or gym work"),
                                ])),
                            ])],
                            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                dyn_num(FmbIds::TR_KEY_REST_TIER, 4),
                                dyn_entry(FmbIds::TR_KEY_REST_VAL, "SI.Bindable.DynamicReference", dyn_ref(vec![
                                    dyn_num(FmbIds::KEY_NUMBER, 3),
                                    dyn_str(FmbIds::KEY_PAYLOAD, "Double Intensity"),
                                ])),
                            ])],
                        ])
                        .to_string(),
                        FmbIds::TR_PROP_MENTORING_GROUPS => dyn_ref(vec![dyn_entry(
                            FmbIds::TR_KEY_MG_LIST,
                            "System.Collections.Generic.List`1",
                            json!([
                                [FmbIds::REF_MENTORING_GROUP, {
                                    "type": FmbIds::REF_MENTORING_GROUP,
                                    "pairs": [[FmbIds::PAIR_MG_GROUP_KEY, 1]]
                                }],
                                [FmbIds::REF_MENTORING_GROUP, {
                                    "type": FmbIds::REF_MENTORING_GROUP,
                                    "pairs": [[FmbIds::PAIR_MG_GROUP_KEY, 2]]
                                }],
                            ]),
                        )])
                        .to_string(),
                        _ => "null".into(),
                    }
                } else if req.starts_with(FmbIds::REF_PERSON) {
                    if req.contains("=701|") {
                        "\"\\u0001x\\u0002Coach One\\u0001\"".into()
                    } else {
                        "\"Coach Two\"".into()
                    }
                } else if req.starts_with(FmbIds::REF_CALENDAR) && prop == FmbIds::CAL_PROP_DAYS {
                    let s0 = slot0_sid.load(Ordering::SeqCst);
                    json!([
                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_str(FmbIds::CAL_KEY_DATE, "2026-09-07"),
                            dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Monday"),
                            dyn_entry(FmbIds::CAL_KEY_SLOTS, "System.Collections.Generic.List`1", json!([
                                ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                    dyn_num(FmbIds::CAL_KEY_SLOT_IDX, 0),
                                    dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, true),
                                    dyn_num(FmbIds::CAL_KEY_SESSION_ID, s0),
                                    dyn_str(FmbIds::CAL_KEY_SESSION_NAME, if s0 == 300 { "Rest" } else { "Passing" }),
                                    dyn_num(FmbIds::CAL_KEY_CAT_ID, 3),
                                ])],
                                ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                    dyn_num(FmbIds::CAL_KEY_SLOT_IDX, 1),
                                    dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, true),
                                    dyn_num(FmbIds::CAL_KEY_SESSION_ID, 200),
                                    dyn_str(FmbIds::CAL_KEY_SESSION_NAME, "Individual Development"),
                                    dyn_num(FmbIds::CAL_KEY_CAT_ID, 2),
                                ])],
                                ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                    dyn_num(FmbIds::CAL_KEY_SLOT_IDX, 2),
                                    dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, false),
                                    dyn_num(FmbIds::CAL_KEY_SESSION_ID, 300),
                                    dyn_str(FmbIds::CAL_KEY_SESSION_NAME, "Rest"),
                                    dyn_num(FmbIds::CAL_KEY_CAT_ID, 3),
                                ])],
                            ])),
                        ])],
                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_str(FmbIds::CAL_KEY_DATE, "2026-09-08"),
                            dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Tuesday"),
                            dyn_entry(FmbIds::CAL_KEY_SLOTS, "System.Collections.Generic.List`1", json!([
                                ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                    dyn_num(FmbIds::CAL_KEY_SLOT_IDX, 0),
                                    dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, false),
                                    dyn_str(FmbIds::CAL_KEY_SESSION_NAME, "Match vs Benfica"),
                                    dyn_entry(FmbIds::CAL_KEY_MATCH_TEAM, FmbIds::REF_TEAM, team_ref(99)),
                                ])],
                            ])),
                        ])],
                    ])
                    .to_string()
                } else if req.starts_with(FmbIds::REF_CALENDAR) && prop == FmbIds::CAL_PROP_MONTHS {
                    json!([
                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_str(FmbIds::KEY_PAYLOAD, "July 2026"),
                            dyn_num(FmbIds::KEY_NUMBER, 0),
                        ])],
                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_str(FmbIds::KEY_PAYLOAD, "August 2026"),
                            dyn_num(FmbIds::KEY_NUMBER, 1),
                        ])],
                    ])
                    .to_string()
                } else if req.starts_with(FmbIds::REF_CALENDAR) && prop == FmbIds::CAL_PROP_WEEKS_OVERVIEW {
                    json!([
                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_str(FmbIds::CAL_WEEK_KEY_START_DATE, "2026-07-13"),
                            dyn_entry(FmbIds::CAL_WEEK_DAY_KEYS[0], "SI.Bindable.DynamicReference", dyn_ref(vec![
                                dyn_str(FmbIds::CAL_KEY_DATE, "2026-07-13"),
                                dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Monday"),
                                dyn_entry(FmbIds::CAL_KEY_SLOTS, "System.Collections.Generic.List`1", json!([
                                    ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                        dyn_num(FmbIds::CAL_KEY_SLOT_IDX, 0),
                                        dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, true),
                                        dyn_num(FmbIds::CAL_KEY_SESSION_ID, 300),
                                        dyn_str(FmbIds::CAL_KEY_SESSION_NAME, "Rest"),
                                    ])],
                                ])),
                            ])),
                        ])]
                    ])
                    .to_string()
                } else if req.starts_with(FmbIds::REF_CUSTOM_SCHEDULE) && prop == FmbIds::SCHED_PROP_ALL_LIST {
                    let desc = |is_custom: bool, cat: i64, mv: i64, uid: i64, name: &str| {
                        dyn_ref(vec![
                            dyn_num(FmbIds::SCHED_KEY_TYPE, 0),
                            dyn_bool(FmbIds::SCHED_KEY_IS_CUSTOM, is_custom),
                            dyn_num(FmbIds::SCHED_KEY_BUILTIN_CAT, cat),
                            dyn_num(FmbIds::SCHED_KEY_MATCH_COUNT, mv),
                            dyn_num(FmbIds::SCHED_KEY_SUB_VARIANT, 0),
                            dyn_num(FmbIds::SCHED_KEY_UID, uid),
                            dyn_entry(FmbIds::SCHED_KEY_DESC, "null", Value::Null),
                            dyn_str(FmbIds::SCHED_KEY_NAME, name),
                        ])
                    };
                    json!([
                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                                dyn_str(FmbIds::KEY_PAYLOAD, "Custom Schedules"),
                                dyn_num(FmbIds::KEY_NUMBER, 7),
                            ])),
                            dyn_entry(FmbIds::SCHED_KEY_CHILDREN, "System.Collections.Generic.List`1", json!([
                                ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                    dyn_str(FmbIds::KEY_PAYLOAD, "Meta Custom"),
                                    dyn_entry(FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", desc(true, 0, 1, 9001, "Meta Custom")),
                                ])],
                            ])),
                        ])],
                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                                dyn_str(FmbIds::KEY_PAYLOAD, "Pre-Season"),
                                dyn_num(FmbIds::KEY_NUMBER, 0),
                            ])),
                            dyn_entry(FmbIds::SCHED_KEY_CHILDREN, "System.Collections.Generic.List`1", json!([
                                ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                    dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                                        dyn_str(FmbIds::KEY_PAYLOAD, "Early Pre-Season"),
                                        dyn_num(FmbIds::KEY_NUMBER, 1),
                                    ])),
                                    dyn_entry(FmbIds::SCHED_KEY_CHILDREN, "System.Collections.Generic.List`1", json!([
                                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                            dyn_str(FmbIds::KEY_PAYLOAD, "No matches"),
                                            dyn_entry(FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", desc(false, 0, 0, 1000, "No matches")),
                                        ])],
                                    ])),
                                ])],
                            ])),
                        ])],
                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                                dyn_str(FmbIds::KEY_PAYLOAD, "General"),
                                dyn_num(FmbIds::KEY_NUMBER, 1),
                            ])),
                            dyn_entry(FmbIds::SCHED_KEY_CHILDREN, "System.Collections.Generic.List`1", json!([
                                ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                    dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                                        dyn_str(FmbIds::KEY_PAYLOAD, "Balanced"),
                                        dyn_num(FmbIds::KEY_NUMBER, 2),
                                    ])),
                                    dyn_entry(FmbIds::SCHED_KEY_CHILDREN, "System.Collections.Generic.List`1", json!([
                                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                            dyn_str(FmbIds::KEY_PAYLOAD, "No matches"),
                                            dyn_entry(FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", desc(false, 1, 0, 1001, "No matches")),
                                        ])],
                                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                            dyn_str(FmbIds::KEY_PAYLOAD, "1 match"),
                                            dyn_entry(FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", desc(false, 1, 1, 1002, "1 match")),
                                        ])],
                                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                            dyn_str(FmbIds::KEY_PAYLOAD, "2 matches"),
                                            dyn_entry(FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", desc(false, 1, 2, 1003, "2 matches")),
                                        ])],
                                    ])),
                                ])],
                            ])),
                        ])],
                    ])
                    .to_string()
                } else if req.starts_with(FmbIds::REF_TEAM) && prop == FmbIds::TEAM_FIXTURE_LIST {
                    let fx_ref = |fid: i64, home: i64, away: i64| {
                        json!([
                            FmbIds::REF_FIXTURE,
                            {
                                "type": FmbIds::REF_FIXTURE,
                                "pairs": [
                                    [FmbIds::PAIR_TYPE_KEY, 35],
                                    [FmbIds::PAIR_SESSION_KEY, 1],
                                    [FmbIds::KEY_PERSON_ID, fid],
                                    [FmbIds::FIXTURE_US, home],
                                    [FmbIds::FIXTURE_OPP, away],
                                ]
                            }
                        ])
                    };
                    json!([fx_ref(1, TEAM, 99), fx_ref(2, TEAM, 100)]).to_string()
                } else if req.starts_with(FmbIds::REF_FIXTURE) {
                    let is_first = req.contains(&format!("{}={}", FmbIds::KEY_PERSON_ID, 1));
                    match prop {
                        FmbIds::FIXTURE_PROP_DATE => {
                            if is_first { "\"2026-07-18\"".into() } else { "\"2026-08-08\"".into() }
                        }
                        FmbIds::FIXTURE_PROP_COMP => json!({
                            "type": FmbIds::REF_COMP,
                            "pairs": [
                                [FmbIds::PAIR_TYPE_KEY, FmbIds::PAIR_TYPE_PERSON_OR_TEAM],
                                [FmbIds::PAIR_SESSION_KEY, FmbIds::PAIR_SESSION_DEFAULT],
                                [FmbIds::KEY_PERSON_ID, if is_first { 51 } else { 50 }],
                            ]
                        })
                        .to_string(),
                        _ => "null".into(),
                    }
                } else if req.starts_with(FmbIds::REF_COMP) && prop == FmbIds::PROP_NAME {
                    if req.contains("=51|") {
                        "\"Club Friendly\"".into()
                    } else {
                        "\"Premier League\"".into()
                    }
                } else if req.starts_with(FmbIds::REF_PLAYER_TRAINING) {
                    match prop {
                        FmbIds::PT_PROP_FOCUS => dyn_ref(vec![
                            dyn_entry(
                                FmbIds::PT_KEY_FOCUS_CUR,
                                "SI.Bindable.DynamicReference",
                                dyn_ref(vec![
                                    dyn_num(FmbIds::KEY_NUMBER, 9),
                                    dyn_str(FmbIds::KEY_PAYLOAD, "Quickness"),
                                ]),
                            ),
                            dyn_entry(
                                FmbIds::PT_KEY_CTX,
                                "SI.Bindable.DynamicReference",
                                dyn_ref(vec![
                                    dyn_entry(FmbIds::CAL_KEY_MATCH_TEAM, FmbIds::REF_TEAM, team_ref(TEAM)),
                                    dyn_entry(FmbIds::PT_KEY_STAFF, FmbIds::REF_PERSON, person_ref(MANAGER)),
                                ]),
                            ),
                        ])
                        .to_string(),
                        FmbIds::PT_PROP_OOP => dyn_ref(vec![dyn_entry(
                            FmbIds::PT_KEY_OOP_CUR,
                            "SI.Bindable.DynamicReference",
                            dyn_ref(vec![
                                dyn_num(FmbIds::KEY_NUMBER, 50),
                                dyn_str(FmbIds::KEY_PAYLOAD, "None"),
                            ]),
                        )])
                        .to_string(),
                        _ => "null".into(),
                    }
                } else if req.starts_with(FmbIds::REF_APP) && prop == FmbIds::APP_PROP_FILE_LIST {
                    json!([
                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, true),
                            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "Archive"),
                        ])],
                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
                            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "Meta Custom"),
                        ])],
                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
                            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "Gegenpress 4231"),
                        ])],
                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
                            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "Low Block 541"),
                        ])],
                    ])
                    .to_string()
                } else {
                    "null".into()
                }
            });
        }
        "ERR unknown command".into()
    }
}

#[test]
fn every_write_subcommand_refuses_without_yes_and_sends_zero_lines() {
    let p = FakePlugin::start(training_fake());
    let cases: &[(&str, &[&str])] = &[
        ("rest-set", &["training", "rest-set", "0", "1", "1", "2", "3"]),
        ("coach-assign", &["training", "coach-assign", "8801", "1"]),
        ("coach-unassign", &["training", "coach-unassign", "8801", "0"]),
        ("coaches-optimize", &["training", "coaches-optimize"]),
        ("focus", &["training", "focus", "501", "13", "Chance Conversion"]),
        ("oop", &["training", "oop", "501", "-11", "Central Midfielder"]),
        ("intensity", &["training", "intensity", "501", "2", "Double Intensity"]),
        ("mentoring-create", &["training", "mentoring-create", "Defenders", "501", "502", "503"]),
        ("mentoring-delete", &["training", "mentoring-delete", "1"]),
        ("calendar-set", &["training", "calendar-set", "2026-09-07", "0", "300", "1"]),
        ("week-schedule", &["training", "week-schedule", "2026-09-07", "9001"]),
        ("week-schedule-youth", &["training", "week-schedule", "2026-09-07", "9001", "--youth"]),
        ("season-apply", &["training", "season-apply", "--preseason", "1000", "--one-match", "1002"]),
        ("season-apply-youth", &["training", "season-apply", "--preseason", "1000", "--youth"]),
        ("import-fmf", &["training", "import-fmf"]),
        ("import-fmf-dir", &["training", "import-fmf", "--dir", "."]),
    ];

    for (name, args) in cases {
        let r = p.fmb(args);
        assert_refused(&r, &p, name);
    }
}

#[test]
fn read_commands_work_without_yes_and_emit_no_writes() {
    let p = FakePlugin::start(training_fake());

    let r_coaches = p.fmb(&["training", "coaches"]);
    assert!(r_coaches.ok, "{r_coaches:?}");
    assert!(r_coaches.stdout.contains("Coach One"), "{}", r_coaches.stdout);
    assert!(r_coaches.stdout.contains("internal=8801"), "{}", r_coaches.stdout);
    assert!(r_coaches.stdout.contains("workloads:"), "{}", r_coaches.stdout);
    assert!(r_coaches.stdout.contains("best_stars:"), "{}", r_coaches.stdout);

    let r_rest = p.fmb(&["training", "rest"]);
    assert!(r_rest.ok, "{r_rest:?}");
    assert!(r_rest.stdout.contains("tier 0: intensity=0 (No pitch or gym work)"), "{}", r_rest.stdout);
    assert!(r_rest.stdout.contains("tier 4: intensity=3 (Double Intensity)"), "{}", r_rest.stdout);

    let r_mentoring = p.fmb(&["training", "mentoring"]);
    assert!(r_mentoring.ok, "{r_mentoring:?}");
    assert!(r_mentoring.stdout.contains("mentoring groups: 1 2"), "{}", r_mentoring.stdout);

    let r_cal = p.fmb(&["training", "calendar"]);
    assert!(r_cal.ok, "{r_cal:?}");
    assert!(r_cal.stdout.contains("2026-09-07 (Monday)"), "{}", r_cal.stdout);
    assert!(r_cal.stdout.contains("2026-09-08 (Tuesday) [MATCH]"), "{}", r_cal.stdout);

    let r_sched = p.fmb(&["training", "schedules"]);
    assert!(r_sched.ok, "{r_sched:?}");
    assert!(r_sched.stdout.contains("uid=9001") && r_sched.stdout.contains("[custom]") && r_sched.stdout.contains("Meta Custom"), "{}", r_sched.stdout);
    assert!(r_sched.stdout.contains("uid=1002") && r_sched.stdout.contains("[builtin]") && r_sched.stdout.contains("Balanced (1 match)"), "{}", r_sched.stdout);

    let r_scan = p.fmb(&["training", "season-scan"]);
    assert!(r_scan.ok, "{r_scan:?}");
    assert!(r_scan.stdout.contains("July 2026, August 2026"), "{}", r_scan.stdout);
    assert!(r_scan.stdout.contains("fixtures: 2 [partial]"), "{}", r_scan.stdout);
    assert!(r_scan.stdout.contains("[preseason]") && r_scan.stdout.contains("[1-match]"), "{}", r_scan.stdout);

    let r_weeks = p.fmb(&["training", "weeks", "2026-09-09", "--count", "2"]);
    assert!(r_weeks.ok, "{r_weeks:?}");
    assert!(
        r_weeks.stdout.contains("2026-09-07  [edit] control=? id=-"),
        "{}",
        r_weeks.stdout
    );
    assert!(
        r_weeks.stdout.contains("2026-09-14  [edit]"),
        "{}",
        r_weeks.stdout
    );

    let r_friendlies = p.fmb(&["training", "friendlies", "--count", "2", "--gap", "4"]);
    assert!(r_friendlies.ok, "{r_friendlies:?}");
    assert!(
        r_friendlies
            .stdout
            .lines()
            .filter(|l| l.starts_with("2026-"))
            .count()
            == 2,
        "{}",
        r_friendlies.stdout
    );

    let r_te = p.fmb(&["training", "effectiveness"]);
    assert!(r_te.ok, "{r_te:?}");
    assert!(
        r_te.stdout.contains("overall=53") && r_te.stdout.contains("complexity=24"),
        "{}",
        r_te.stdout
    );
    assert!(
        r_te.stdout.contains("· We know St. Gallen's players."),
        "{}",
        r_te.stdout
    );
    assert_eq!(r_te.stdout.matches('·').count(), 1, "{}", r_te.stdout);

    assert!(p.received_verb("SENDJ").is_empty(), "{:?}", p.received());
    assert!(p.received_verb("WRITE").is_empty(), "{:?}", p.received());
}

#[test]
fn write_commands_with_yes_send_expected_protocol_lines() {
    let tp = FmbIds::training_pairs(CTX);
    let cal_pairs = FmbIds::calendar_training_pairs(CTX);

    // 1. rest-set
    {
        let p = FakePlugin::start(training_fake());
        let r = p.fmb(&["--yes", "training", "rest-set", "0", "0", "1", "2", "3"]);
        assert!(r.ok, "{r:?}");
        let sends = p.received_verb("SENDJ");
        // The fake already holds tier 0 / intensity 0 and tier 4 / intensity 3, so only tiers 1-3 are written.
        assert_eq!(sends.len(), 3, "{sends:?}");
        assert!(sends[0].starts_with(&format!(
            "SENDJ {} FM.UI.TeamTrainingReference {tp} ",
            FmbIds::TR_EV_SET_REST_INTENSITY
        )));
        assert!(sends[0].contains(&format!(
            "[{},\"SI.Core.DynamicNumber\",\"1\"]",
            FmbIds::TR_KEY_REST_TIER
        )));
        assert!(sends[2].contains(&format!(
            "[{},\"SI.Core.DynamicNumber\",\"3\"]",
            FmbIds::TR_KEY_REST_TIER
        )));
        assert!(sends.iter().all(|s| !s.contains("\"Double Intensity\"")));
    }

    // 2. coach-assign & coach-unassign
    {
        let p = FakePlugin::start(training_fake());
        let r1 = p.fmb(&["--yes", "training", "coach-assign", "8801", "1"]);
        assert!(r1.ok, "{r1:?}");
        let r2 = p.fmb(&["--yes", "training", "coach-unassign", "8801", "0"]);
        assert!(r2.ok, "{r2:?}");
        let sends = p.received_verb("SENDJ");
        assert_eq!(sends.len(), 2, "{sends:?}");
        assert!(sends[0].starts_with(&format!("SENDJ {} FM.UI.TeamTrainingReference {tp} ", FmbIds::TR_EV_ASSIGN_COACH)));
        assert!(sends[0].contains("\"8801\"") && sends[0].contains("\"1\""));
        assert!(sends[1].starts_with(&format!("SENDJ {} FM.UI.TeamTrainingReference {tp} ", FmbIds::TR_EV_UNASSIGN_COACH)));
        assert!(sends[1].contains("\"8801\"") && sends[1].contains("\"0\""));
    }

    // 3. coaches-optimize
    {
        let p = FakePlugin::start(training_fake());
        let r = p.fmb(&["--yes", "training", "coaches-optimize"]);
        assert!(r.ok, "{r:?}");
        let sends = p.received_verb("SENDJ");
        // Specialist Coach 1 gets cat 1; Generalist Coach 2 gets cats 2..=8 (7 categories) -> 8 total assigns.
        assert_eq!(sends.len(), 8, "{sends:?}");
        assert!(sends.iter().all(|s| s.starts_with(&format!("SENDJ {} ", FmbIds::TR_EV_ASSIGN_COACH))));
    }

    // 4. focus, oop, intensity (with negative IDs -1 and -11!)
    {
        let p = FakePlugin::start(training_fake());
        let pt_pairs = FmbIds::player_training_pairs(CTX, 501);
        let r_focus = p.fmb(&["--yes", "training", "focus", "501", "-1", "None"]);
        assert!(r_focus.ok, "{r_focus:?}");
        let r_oop = p.fmb(&["--yes", "training", "oop", "501", "-11", "Central Midfielder"]);
        assert!(r_oop.ok, "{r_oop:?}");
        let r_int = p.fmb(&[
            "--yes",
            "training",
            "intensity",
            "501",
            "-1",
            "Automatic",
            "--staff-id",
            "999",
        ]);
        assert!(r_int.ok, "{r_int:?}");

        let sends = p.received_verb("SENDJ");
        assert_eq!(sends.len(), 3, "{sends:?}");
        assert!(sends[0].starts_with(&format!("SENDJ {} FM.UI.PlayerTrainingReference {pt_pairs} ", FmbIds::TR_EV_PLAYER_FOCUS)));
        assert!(sends[0].contains("\"-1\"") && sends[0].contains("\"None\""));
        assert!(sends[1].starts_with(&format!("SENDJ {} FM.UI.PlayerTrainingReference {pt_pairs} ", FmbIds::TR_EV_PLAYER_OOP)));
        assert!(sends[1].contains("\"-11\"") && sends[1].contains("\"Central Midfielder\""));
        assert!(sends[2].starts_with(&format!("SENDJ {} FM.UI.PlayerTrainingReference {pt_pairs} ", FmbIds::TR_EV_PLAYER_INTENSITY)));
        assert!(sends[2].contains("999") && sends[2].contains("\"Automatic\""));
    }

    // 5. mentoring-create & mentoring-delete
    {
        let p = FakePlugin::start(training_fake());
        let r_create = p.fmb(&["--yes", "training", "mentoring-create", "Midfielders", "501", "502", "503"]);
        assert!(r_create.ok, "{r_create:?}");
        let r_del = p.fmb(&["--yes", "training", "mentoring-delete", "2"]);
        assert!(r_del.ok, "{r_del:?}");

        let sends = p.received_verb("SENDJ");
        assert_eq!(sends.len(), 4, "{sends:?}");
        assert_eq!(
            sends[0],
            format!("SENDJ {} FM.UI.TeamTrainingReference {tp} [\"SI.Bindable.NullReference\",\"SI.Bindable.NullReference\"]", FmbIds::TR_EV_MENTORING_ADD)
        );
        // Existing groups were [1, 2], so new group is 3.
        let mg3 = FmbIds::mentoring_group_pairs(CTX, 3);
        let writes = p.received_verb("WRITE");
        assert_eq!(writes.len(), 1, "{writes:?}");
        assert!(writes[0].starts_with(&format!(
            "WRITE FM.UI.MentoringGroupReference|{mg3}|{} ",
            FmbIds::MG_PROP_MEMBERS
        )));
        assert!(writes[0].contains("501") && writes[0].contains("502") && writes[0].contains("503"));
        assert!(sends[1].starts_with(&format!("SENDJ {} FM.UI.MentoringGroupReference {mg3} ", FmbIds::MG_EV_EDIT)));
        assert!(sends[1].contains("501") && sends[1].contains("502") && sends[1].contains("503"));
        assert_eq!(
            sends[2],
            format!("SENDJ {} FM.UI.MentoringGroupReference {mg3} [\"System.String\",\"Midfielders\"]", FmbIds::MG_EV_RENAME)
        );
        assert_eq!(
            sends[3],
            format!("SENDJ {} FM.UI.TeamTrainingReference {tp} [\"SI.Core.DynamicNumber\",\"2\"]", FmbIds::TR_EV_MENTORING_DELETE)
        );
    }

    // 6. calendar-set
    {
        let p = FakePlugin::start(training_fake());
        let r = p.fmb(&["--yes", "training", "calendar-set", "2026-09-07", "0", "300", "1"]);
        assert!(r.ok, "{r:?}");
        let sends = p.received_verb("SENDJ");
        assert_eq!(sends.len(), 4, "{sends:?}");
        assert!(sends[0].starts_with(&format!("SENDJ {} FM.UI.CalendarReference {cal_pairs} ", FmbIds::CAL_EV_BEGIN_WEEK_EDIT)));
        assert!(sends[1].starts_with(&format!("SENDJ {} FM.UI.CalendarReference {cal_pairs} ", FmbIds::CAL_EV_SELECT_SESSION)));
        assert!(sends[2].starts_with(&format!("SENDJ {} FM.UI.CalendarReference {cal_pairs} ", FmbIds::CAL_EV_CONFIRM_SESSION)));
        assert!(sends[2].contains("\"1\""));
        assert_eq!(
            sends[3],
            format!("SENDJ {} FM.UI.CalendarReference {cal_pairs} [\"SI.Bindable.NullReference\",\"SI.Bindable.NullReference\"]", FmbIds::CAL_EV_COMMIT_WEEK)
        );
    }

    // 7. person_id=0 guard via CLI refuses without sending any PlayerTrainingReference command.
    {
        let p = FakePlugin::start(training_fake());
        let r = p.fmb(&["--yes", "training", "focus", "0", "13", "Chance Conversion"]);
        assert!(!r.ok, "{r:?}");
        assert!(p.received_verb("READ").is_empty() && p.received_verb("SENDJ").is_empty());
    }

    // 8. week-schedule
    {
        let p = FakePlugin::start(training_fake());
        let r = p.fmb(&["--yes", "training", "week-schedule", "2026-09-07", "9001"]);
        assert!(r.ok, "{r:?}");
        assert!(r.stdout.contains("Meta Custom"), "{}", r.stdout);
        let sends = p.received_verb("SENDJ");
        assert_eq!(sends.len(), 1, "{sends:?}");
        assert!(sends[0].starts_with(&format!("SENDJ {} FM.UI.CalendarReference {cal_pairs} ", FmbIds::CAL_EV_CONFIRM_SCHEDULE)));
        assert!(sends[0].contains("2026-09-07") && sends[0].contains("\"9001\""));
    }

    // 9. season-apply (defaulting unspecified modes to matching built-in FM schedules)
    {
        let p = FakePlugin::start(training_fake());
        let r = p.fmb(&["--yes", "training", "season-apply", "--preseason", "1000"]);
        assert!(r.ok, "{r:?}");
        assert!(
            r.stdout
                .contains("planned=4 applied=4 unchanged=0 locked=0 skipped=0"),
            "{}",
            r.stdout
        );
        let sends = p.received_verb("SENDJ");
        assert_eq!(sends.len(), 4, "{sends:?}");
        assert!(sends.iter().all(|s| s.starts_with(&format!("SENDJ {} FM.UI.CalendarReference {cal_pairs} ", FmbIds::CAL_EV_CONFIRM_SCHEDULE))));
        // Weeks 1..=3 before 2026-08-08 Premier League are preseason (uid=1000), week 4 (2026-08-03..09) has 1 match (uid=1002).
        assert!(sends[0].contains("2026-07-13") && sends[0].contains("\"1000\""));
        assert!(sends[3].contains("2026-08-03") && sends[3].contains("\"1002\""));
    }
}

fn start_fake_v043() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let received = Arc::new(Mutex::new(Vec::new()));
    let handler = Arc::new(training_fake());
    let log = received.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let (handler, log) = (handler.clone(), log.clone());
            thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 {
                    let cmd = line.trim_end_matches(['\r', '\n']).to_string();
                    log.lock().unwrap().push(cmd.clone());
                    let reply = if cmd.trim() == "VERSION" {
                        "OK 0.4.3 27.2.1".to_string()
                    } else {
                        base_reply(&cmd).unwrap_or_else(|| handler(&cmd))
                    };
                    if stream.write_all(format!("{reply}\n").as_bytes()).is_err() {
                        break;
                    }
                    line.clear();
                }
            });
        }
    });
    (port, received)
}

#[test]
fn import_fmf_requires_043_and_batch_imports_non_existing_files() {
    // Plugin 0.4.2 must refuse cleanly before sending any SENDJ.
    {
        let p = FakePlugin::start(training_fake());
        let r = p.fmb(&["--yes", "training", "import-fmf"]);
        assert!(!r.ok, "{r:?}");
        assert!(r.stderr.contains("0.4.3"), "{}", r.stderr);
        assert!(p.received_verb("SENDJ").is_empty(), "{:?}", p.received());
    }

    // Plugin 0.4.3 imports all non-existing .fmf files and skips directories + existing custom schedules.
    {
        let (port, log) = start_fake_v043();
        let r = run_fmb(port, &["--yes", "training", "import-fmf"], "");
        assert!(r.ok, "{r:?}");
        assert!(
            r.stdout.contains("import-fmf: found=3 imported=2 skipped_existing=1 failed=0"),
            "{}",
            r.stdout
        );
        assert!(r.stdout.contains("imported: Gegenpress 4231"), "{}", r.stdout);
        assert!(r.stdout.contains("imported: Low Block 541"), "{}", r.stdout);

        let sends: Vec<String> = log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.starts_with("SENDJ "))
            .cloned()
            .collect();
        assert_eq!(sends.len(), 2, "{sends:?}");
        assert!(sends.iter().all(|s| {
            s.starts_with(&format!(
                "SENDJ {} {} {} ",
                FmbIds::APP_EV_LOAD_ADDON,
                FmbIds::REF_APP,
                FmbIds::APP_PAIRS
            ))
        }));
        assert!(sends[0].contains("Gegenpress 4231"));
        assert!(sends[1].contains("Low Block 541"));
    }

    // Name filter imports only matching schedules.
    {
        let (port, log) = start_fake_v043();
        let r = run_fmb(port, &["--yes", "training", "import-fmf", "gegen"], "");
        assert!(r.ok, "{r:?}");
        assert!(
            r.stdout.contains("import-fmf: found=1 imported=1 skipped_existing=0 failed=0"),
            "{}",
            r.stdout
        );
        let sends: Vec<String> = log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.starts_with("SENDJ "))
            .cloned()
            .collect();
        assert_eq!(sends.len(), 1, "{sends:?}");
        assert!(sends[0].contains("Gegenpress 4231"));
    }
}

#[test]
fn import_fmf_disk_fallback_with_dir_primes_loader_and_verifies_readback() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("ta_cli_fmf_fallback_{}_{unique}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Meta Custom.fmf"), b"existing").unwrap();
    std::fs::write(dir.join("Gegenpress 4231.fmf"), b"gp").unwrap();
    std::fs::write(dir.join("Low Block 541.fmf"), b"lb").unwrap();
    std::fs::write(dir.join("notes.txt"), b"ignore").unwrap();

    let imported_count = Arc::new(AtomicI32::new(0));
    let count_ref = imported_count.clone();
    let base_handler = Arc::new(training_fake());

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let received = Arc::new(Mutex::new(Vec::new()));
    let log = received.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let (base, log, cnt) = (base_handler.clone(), log.clone(), count_ref.clone());
            thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 {
                    let cmd = line.trim_end_matches(['\r', '\n']).to_string();
                    log.lock().unwrap().push(cmd.clone());
                    let reply = if cmd.trim() == "VERSION" {
                        "OK 0.4.3 27.2.1".to_string()
                    } else if let Some(r) = base_reply(&cmd) {
                        r
                    } else if cmd.starts_with(&format!("SENDJ {} ", FmbIds::APP_EV_LOAD_ADDON)) {
                        cnt.fetch_add(1, Ordering::SeqCst);
                        "OK".to_string()
                    } else if (cmd.starts_with("READ ") || cmd.starts_with("READAT "))
                        && cmd.contains(&format!("|{}", FmbIds::APP_PROP_FILE_LIST))
                    {
                        // Simulate Load popup closed!
                        "OK null".to_string()
                    } else if (cmd.starts_with("READ ") || cmd.starts_with("READAT "))
                        && cmd.contains(&format!("|{}", FmbIds::SCHED_PROP_ALL_LIST))
                        && cnt.load(Ordering::SeqCst) > 0
                    {
                        let desc = |uid: i64, name: &str| {
                            dyn_ref(vec![
                                dyn_num(FmbIds::SCHED_KEY_TYPE, 0),
                                dyn_bool(FmbIds::SCHED_KEY_IS_CUSTOM, true),
                                dyn_num(FmbIds::SCHED_KEY_BUILTIN_CAT, 0),
                                dyn_num(FmbIds::SCHED_KEY_MATCH_COUNT, 1),
                                dyn_num(FmbIds::SCHED_KEY_SUB_VARIANT, 0),
                                dyn_num(FmbIds::SCHED_KEY_UID, uid),
                                dyn_entry(FmbIds::SCHED_KEY_DESC, "null", Value::Null),
                                dyn_str(FmbIds::SCHED_KEY_NAME, name),
                            ])
                        };
                        let list = json!([[
                            "SI.Bindable.DynamicReference",
                            dyn_ref(vec![
                                dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                                    dyn_str(FmbIds::KEY_PAYLOAD, "Custom Schedules"),
                                    dyn_num(FmbIds::KEY_NUMBER, 7),
                                ])),
                                dyn_entry(FmbIds::SCHED_KEY_CHILDREN, "System.Collections.Generic.List`1", json!([
                                    ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                        dyn_str(FmbIds::KEY_PAYLOAD, "Meta Custom"),
                                        dyn_entry(FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", desc(9001, "Meta Custom")),
                                    ])],
                                    ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                        dyn_str(FmbIds::KEY_PAYLOAD, "Gegenpress 4231"),
                                        dyn_entry(FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", desc(9002, "Gegenpress 4231")),
                                    ])],
                                ])),
                            ])
                        ]]);
                        format!("OK {list}")
                    } else {
                        base(&cmd)
                    };
                    if stream.write_all(format!("{reply}\n").as_bytes()).is_err() {
                        break;
                    }
                    line.clear();
                }
            });
        }
    });

    let dir_str = dir.to_string_lossy().into_owned();
    let r = run_fmb(port, &["--yes", "training", "import-fmf", "--dir", &dir_str], "");
    let _ = std::fs::remove_dir_all(&dir);

    assert!(r.ok, "{r:?}");
    assert!(
        r.stdout.contains("import-fmf: found=3 imported=2 skipped_existing=1 failed=0"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("imported: Gegenpress 4231"), "{}", r.stdout);
    assert!(r.stdout.contains("imported: Low Block 541"), "{}", r.stdout);

    let sends: Vec<String> = received
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.starts_with("SENDJ "))
        .cloned()
        .collect();
    assert_eq!(sends.len(), 4, "{sends:?}");
    assert!(sends[0].starts_with(&format!(
        "SENDJ {} FM.UI.CustomTrainingScheduleReference ",
        FmbIds::SCHED_EV_BEGIN_CUSTOM
    )));
    assert!(sends[1].starts_with(&format!(
        "SENDJ {} FM.UI.CustomTrainingScheduleReference ",
        FmbIds::CAL_EV_CONFIRM_SCHEDULE
    )));
    assert!(sends[2].starts_with(&format!(
        "SENDJ {} {} {} ",
        FmbIds::APP_EV_LOAD_ADDON,
        FmbIds::REF_APP,
        FmbIds::APP_PAIRS
    )));
    assert!(sends[2].contains("Gegenpress 4231"));
    assert!(sends[3].contains("Low Block 541"));
}
