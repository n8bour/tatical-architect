mod common;
use common::FakePlugin;
use serde_json::{json, Value};
use ta_core::live::FmbIds;

fn person_ref(id: i64) -> Value {
    json!([
        "FM.UI.PersonReference",
        { "type": "FM.UI.PersonReference", "pairs": [[FmbIds::KEY_PERSON_ID, id]] }
    ])
}

fn prop_of(req: &str) -> i64 {
    req.rsplit('|').next().and_then(|p| p.parse().ok()).unwrap_or(0)
}

fn person_id_of(req: &str) -> i64 {
    req.split(&format!("{}=", FmbIds::KEY_PERSON_ID))
        .nth(1)
        .and_then(|s| s.split('|').next())
        .and_then(|i| i.parse().ok())
        .unwrap_or(0)
}

fn read_reply(cmd: &str, one: impl Fn(&str) -> String) -> String {
    let body = cmd
        .split_once("FM.UI.")
        .map(|(_, b)| format!("FM.UI.{b}"))
        .unwrap_or_default();
    let recs: Vec<String> = body.split(";;").map(|r| one(r.trim())).collect();
    format!("OK {}", recs.join("\u{1e}"))
}

fn mock_person_prop(name: &str, uniq: i64, age: i64, height: i64, prop: i64) -> String {
    let attr_item = |fm_id: i64, val: i64| {
        json!([
            "SI.Bindable.DynamicReference",
            {
                "type": "SI.Bindable.DynamicReference",
                "entries": [
                    [FmbIds::PERSON_ATTR_INFO_BOX, "SI.Bindable.DynamicReference", {
                        "type": "SI.Bindable.DynamicReference",
                        "entries": [[FmbIds::PERSON_ATTR_ID, "SI.Core.DynamicNumber", fm_id.to_string()]]
                    }],
                    [FmbIds::PERSON_ATTR_VAL_BOX, "SI.Bindable.DynamicReference", {
                        "type": "SI.Bindable.DynamicReference",
                        "entries": [[FmbIds::PERSON_ATTR_VAL, "SI.Core.DynamicNumber", val.to_string()]]
                    }],
                ]
            }
        ])
    };
    let pos_item = |bit: u64, rating: i64| {
        json!([
            "SI.Bindable.DynamicReference",
            {
                "type": "SI.Bindable.DynamicReference",
                "entries": [
                    [FmbIds::PERSON_POS_BIT, "SI.Core.DynamicNumber", bit.to_string()],
                    [FmbIds::KEY_NUMBER, "SI.Core.DynamicNumber", rating.to_string()],
                ]
            }
        ])
    };

    if prop == FmbIds::PERSON_NAME {
        format!("\"\\u0001c\\u0002{name}\\u0001\"")
    } else if prop == FmbIds::PERSON_UNIQUE_ID || prop == FmbIds::SEARCH_UNIQUE_ID {
        uniq.to_string()
    } else if prop == FmbIds::PERSON_AGE {
        age.to_string()
    } else if prop == FmbIds::PERSON_HEIGHT {
        height.to_string()
    } else if prop == FmbIds::PERSON_FOOT {
        json!({
            "type": "SI.Bindable.DynamicReference",
            "entries": [
                [FmbIds::PERSON_FOOT_LEFT, "SI.Core.DynamicNumber", "12"],
                [FmbIds::PERSON_FOOT_RIGHT, "SI.Core.DynamicNumber", "18"],
            ]
        })
        .to_string()
    } else if prop == FmbIds::PERSON_POSITIONS {
        json!([pos_item(1_024, 20)]).to_string()
    } else if prop == FmbIds::PERSON_ATTR_LISTS[0] {
        json!([attr_item(42, 15), attr_item(39, 14)]).to_string()
    } else if prop == FmbIds::PERSON_ATTR_LISTS[1] {
        json!([attr_item(18, 17), attr_item(23, 16)]).to_string()
    } else if FmbIds::PERSON_ATTR_LISTS[2..].contains(&prop) {
        "[]".to_string()
    } else {
        "null".to_string()
    }
}

fn players_fake(
    roster: &'static [(i64, &'static str, i64, i64, i64)],
) -> impl Fn(&str) -> String + Send + Sync + 'static {
    move |cmd| {
        if cmd.starts_with("WRITE ") {
            return "OK".into();
        }
        if cmd.starts_with("READ ") {
            return read_reply(cmd, |req| {
                if req.starts_with("FM.UI.SearchReference") {
                    Value::Array(roster.iter().map(|p| person_ref(p.0)).collect()).to_string()
                } else {
                    let pid = person_id_of(req);
                    let prop = prop_of(req);
                    if let Some(&(_, name, uniq, age, height)) =
                        roster.iter().find(|p| p.0 == pid)
                    {
                        mock_person_prop(name, uniq, age, height, prop)
                    } else {
                        "\"\"".into()
                    }
                }
            });
        }
        "ERR unexpected".into()
    }
}

#[test]
fn probe_search_succeeds_without_yes_and_sends_refs_and_tap() {
    let tap_payload_1 = json!([
        ["FM.UI.SearchResultReference", person_ref(901)],
        ["FM.UI.TeamReference", { "type": "FM.UI.TeamReference", "pairs": [[FmbIds::KEY_PERSON_ID, 20]] }],
    ]);
    let tap_payload_2 = json!({
        "type": "SI.Bindable.DynamicReference",
        "entries": [
            [FmbIds::KEY_PERSON, "FM.UI.PersonReference", person_ref(902)],
            [FmbIds::KEY_PERSON_ID, "SI.Core.DynamicNumber", "901"],
        ]
    });
    let tap_cmd = format!("TAP {}", FmbIds::SEARCH_SCREEN_TAP_FILTER);
    let tap_reply = format!(
        "OK FM.UI.SearchReference|p|1\t12:00:00\t{tap_payload_1}\x1eFM.UI.PlayerSearchReference|p|2\t12:00:01\t{tap_payload_2}"
    );

    let p = FakePlugin::start(move |cmd| {
        if cmd == tap_cmd {
            tap_reply.clone()
        } else {
            "ERR unexpected".into()
        }
    });

    let r = p.fmb(&["probe-search"]);
    assert!(r.ok, "{r:?}");
    assert_eq!(
        p.received(),
        [
            "REFS".to_string(),
            format!("TAP {}", FmbIds::SEARCH_SCREEN_TAP_FILTER)
        ]
    );
    assert!(r.stdout.contains("REFS: session=1"), "{}", r.stdout);
    assert!(r.stdout.contains("TAP:\n"), "{}", r.stdout);
    assert!(
        r.stdout.contains("candidate_person_ids (2): 901, 902"),
        "{}",
        r.stdout
    );
}

#[test]
fn refresh_players_person_id_succeeds_without_yes_and_sends_only_read() {
    let p = FakePlugin::start(players_fake(&[
        (101, "Rodrigo Mora", 77001, 18, 168),
        (102, "Geovany Quenda", 77002, 18, 172),
    ]));

    let r = p.fmb(&["refresh-players", "--person-id", "101", "--person-id", "102"]);
    assert!(r.ok, "{r:?}");

    let received = p.received();
    assert_eq!(received.len(), 1, "{received:?}");
    assert!(received[0].starts_with("READ "), "{received:?}");
    assert!(p.received_verb("WRITE").is_empty());
    assert!(p.received_verb("SENDJ").is_empty());

    assert!(
        r.stdout.contains("refreshed: 2 players (search_lookups: 0)"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout
            .contains("Rodrigo Mora (person_id 101, unique_id 77001, age 18, club -, pos MC, attrs 4)"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout
            .contains("Geovany Quenda (person_id 102, unique_id 77002, age 18, club -, pos MC, attrs 4)"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("missing: (none)"), "{}", r.stdout);
}

#[test]
fn refresh_players_lookup_refuses_without_yes_and_sends_nothing() {
    let p = FakePlugin::start(players_fake(&[(301, "Player", 123, 20, 180)]));
    let r = p.fmb(&["refresh-players", "--player", "Player|123", "--lookup"]);
    assert!(!r.ok, "{r:?}");
    assert!(r.stderr.contains("--yes"), "{}", r.stderr);
    assert!(p.received().is_empty(), "{:?}", p.received());
}

#[test]
fn refresh_players_lookup_with_yes_succeeds() {
    let p = FakePlugin::start(players_fake(&[(301, "Player", 123, 20, 180)]));
    let r = p.fmb(&[
        "--yes",
        "refresh-players",
        "--player",
        "Player|123",
        "--lookup",
    ]);
    assert!(r.ok, "{r:?}");

    let writes = p.received_verb("WRITE");
    assert_eq!(writes.len(), 1, "{writes:?}");
    assert!(writes[0].contains("[\"System.String\",\"Player\"]"), "{writes:?}");

    assert!(
        r.stdout.contains("refreshed: 1 players (search_lookups: 1)"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout
            .contains("Player (person_id 301, unique_id 123, age 20, club -, pos MC, attrs 4)"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("missing: (none)"), "{}", r.stdout);
}

#[test]
fn refresh_players_without_lookup_warms_from_person_id_and_marks_uncached_missing() {
    let p = FakePlugin::start(players_fake(&[(101, "Rodrigo Mora", 77001, 18, 168)]));
    let r = p.fmb(&[
        "refresh-players",
        "--person-id",
        "101",
        "--player",
        "Rodrigo Mora|77001",
        "--player",
        "999999",
    ]);
    assert!(r.ok, "{r:?}");
    assert!(p.received_verb("WRITE").is_empty());
    assert!(p.received_verb("SENDJ").is_empty());
    assert!(
        r.stdout.contains("refreshed: 1 players (search_lookups: 0)"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("missing (1): 999999"), "{}", r.stdout);
}
