use super::*;
use crate::types::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
    
    use crate::types::{
        CornerTaker, Mentality, SetPieceRole, XiMember,
    };
    use std::collections::VecDeque;

    type MockHandler = Box<dyn FnMut(&str, u64) -> Result<String, BridgeError>>;

    struct MockTransport {
        handler: MockHandler,
        sent: Vec<String>,
    }

    impl MockTransport {
        fn new<F>(f: F) -> Self
        where
            F: FnMut(&str, u64) -> Result<String, BridgeError> + 'static,
        {
            Self {
                handler: Box::new(f),
                sent: Vec::new(),
            }
        }

        fn from_replies(replies: Vec<&str>) -> Self {
            let mut q: VecDeque<String> = replies.into_iter().map(String::from).collect();
            Self::new(move |cmd, _| {
                q.pop_front()
                    .ok_or_else(|| BridgeError::Transport(format!("unexpected cmd: {cmd}")))
            })
        }
    }

    impl BridgeTransport for MockTransport {
        fn call(&mut self, cmd: &str, timeout_ms: u64) -> Result<String, BridgeError> {
            self.sent.push(cmd.to_string());
            (self.handler)(cmd, timeout_ms)
        }

        fn sleep_ms(&self, _ms: u64) {}
    }

    fn make_player(id: &str, uid: &str, name: &str, foot: Foot, attrs: &[(Attr, f32)]) -> Player {
        let mut a = BTreeMap::new();
        for &(k, v) in attrs {
            a.insert(k, v);
        }
        Player {
            id: id.to_string(),
            name: name.to_string(),
            foot: Some(foot),
            a,
            meta: PlayerMeta {
                uid: Some(uid.to_string()),
                foot: Some(foot.en_label().to_string()),
                ..PlayerMeta::default()
            },
            ..Player::default()
        }
    }

    fn slot_rec(slot: i32, ip_pos: u64, oop_pos: u64, person: i64) -> Value {
        json!([
            "SI.Bindable.DynamicReference",
            {
                "type": "SI.Bindable.DynamicReference",
                "entries": [
                    [FmbIds::KEY_SLOT, "SI.Core.DynamicNumber", slot.to_string()],
                    [FmbIds::TACTIC_IP_POS, "SI.Core.DynamicNumber", ip_pos.to_string()],
                    [FmbIds::TACTIC_OOP_POS, "SI.Core.DynamicNumber", oop_pos.to_string()],
                    [FmbIds::KEY_PERSON, "FM.UI.PersonReference", person_ref(person)],
                ]
            }
        ])
    }

    fn role_rec(slot: i32, key: i64, bits: u64) -> Value {
        json!([
            "SI.Bindable.DynamicReference",
            {
                "type": "SI.Bindable.DynamicReference",
                "entries": [
                    [FmbIds::TACTIC_SLOT_IDX, "SI.Core.DynamicNumber", slot.to_string()],
                    [key, "SI.Core.DynamicNumber", bits.to_string()],
                ]
            }
        ])
    }

    fn sample_tactic_slots(ip_codes: &[&str], oop_codes: &[&str]) -> Vec<SlotAssignment> {
        ip_codes
            .iter()
            .zip(oop_codes.iter())
            .enumerate()
            .map(|(i, (&ip_c, &oop_c))| SlotAssignment {
                ip_code: ip_c.to_string(),
                oop_code: oop_c.to_string(),
                ip: if ip_c == "GK" {
                    "bpgk"
                } else if ip_c == "MC" || ip_c == "MCL" || ip_c == "MCR" {
                    "mp"
                } else if ip_c == "ST" {
                    "f9"
                } else {
                    "cb_ip"
                }
                .to_string(),
                oop: if oop_c == "GK" {
                    "swk"
                } else if oop_c == "MC" || oop_c == "MCL" || oop_c == "MCR" {
                    "cm_oop"
                } else if oop_c == "ST" {
                    "cf_oop"
                } else {
                    "cb_oop"
                }
                .to_string(),
                pid: Some(format!("p{i}")),
                pis: if i == 1 {
                    vec!["Stay wider".to_string(), "Press more".to_string(), "Hold position".to_string()]
                } else {
                    vec![]
                },
            })
            .collect()
    }

    #[test]
    fn ids_tables_are_complete_and_unique() {
        assert_eq!(FmbIds::TACTIC_ROLES.len(), 69);
        assert_eq!(FmbIds::TACTIC_TIS.len(), 27);
        assert_eq!(FmbIds::TACTIC_PIS.len(), 18);
        assert_eq!(FmbIds::PERSON_ATTR_KEYS.len(), 47);

        let role_ids: HashSet<&str> = FmbIds::TACTIC_ROLES.iter().map(|r| r.id).collect();
        assert_eq!(role_ids.len(), FmbIds::TACTIC_ROLES.len());

        let ti_keys: HashSet<&str> = FmbIds::TACTIC_TIS.iter().map(|t| t.key).collect();
        assert_eq!(ti_keys.len(), 27);

        let pi_names: HashSet<&str> = FmbIds::TACTIC_PIS.iter().map(|p| p.name).collect();
        assert_eq!(pi_names.len(), 18);

        let attrs: HashSet<Attr> = FmbIds::PERSON_ATTR_KEYS.iter().copied().collect();
        assert_eq!(attrs.len(), 47);

        // Verify 64-bit role masks exceeding 2^53 (JS Number.MAX_SAFE_INTEGER) remain exact.
        assert_eq!(FmbIds::role_bits("mp"), Some(144_115_188_075_855_872));
        assert_eq!(FmbIds::role_bits("chm"), Some(72_057_594_037_927_936));
        assert_eq!(FmbIds::role_bits("pwb"), Some(36_028_797_018_963_968));
        assert_eq!(FmbIds::role_bits("nngk"), Some(9_007_199_254_740_992));

        // Verify ip_bits left/right central flags.
        assert_eq!(FmbIds::ip_bits("DCL"), Some(16 + FmbIds::TACTIC_LEFT));
        assert_eq!(FmbIds::ip_bits("DCR"), Some(16 + FmbIds::TACTIC_RIGHT));
        assert_eq!(FmbIds::ip_bits("ST"), Some(16_384));
        assert_eq!(FmbIds::ip_bits("INVALID"), None);
        assert_eq!(FmbIds::position(16 + FmbIds::TACTIC_LEFT), "DC");
        assert_eq!(FmbIds::focus_nation(42), 167_772_202);
    }

    #[test]
    fn status_and_recorder_helpers() {
        let mock = MockTransport::from_replies(vec![
            "PONG ready",
            "OK 0.4.2 27.1.0",
            "OK",
            "OK",
            "OK {\"ev\":21}\x1e{\"ev\":1467503190}",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let st = client.status(true);
        assert!(st.ok && st.ready);
        assert_eq!(st.version, "0.4.2");
        assert_eq!(st.fm, "27.1.0");
        assert!(client.can_routines());

        // Throttled second call shouldn't hit transport.
        let st2 = client.status(false);
        assert_eq!(st2, st);
        assert_eq!(client.transport().sent.len(), 2);

        client.rec_start().unwrap();
        assert!(client.recording().on);
        let count = client.rec_stop().unwrap();
        assert_eq!(count, 2);
        assert!(!client.recording().on);
        assert!(client.recording().out.contains("\"0.4.2\""));
        assert!(client.recording().out.contains("1467503190"));
    }

    #[test]
    fn context_parses_training_and_calendar_refs() {
        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=9001;1416914273=5002 | FM.UI.CalendarReference=1214805357=111;1415930221=222",
            "OK session=1 FM.UI.CalendarReference=1214805357=777;1415930221=888",
            "OK session=1 FM.UI.TeamTacticReference=1685218662=999",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        assert_eq!(
            client.context().unwrap(),
            BridgeContext {
                manager: 9001,
                team: 5002
            }
        );
        assert_eq!(
            client.context().unwrap(),
            BridgeContext {
                manager: 777,
                team: 888
            }
        );
        let err = client.context().unwrap_err();
        assert!(err.to_string().contains("Training screen"));
    }

    #[test]
    fn context_ignores_stale_session_refs_from_previous_save() {
        let mock = MockTransport::from_replies(vec![
            // Training ref is stale from a previous save (session 9021463); Calendar is live (4533282).
            "OK session=4533282 FM.UI.TeamTrainingReference=825307168=128;1198877028=9021463;1348620377=17439426;1416914273=402653436 | FM.UI.CalendarReference=825307168=9;1198877028=4533282;1214805357=16992065;1415930221=402674483",
            // Main menu (session=1) with only stale cached refs -> rejected cleanly.
            "OK session=1 FM.UI.TeamTrainingReference=825307168=128;1198877028=9021463;1348620377=17439426;1416914273=402653436 | FM.UI.CalendarReference=825307168=9;1198877028=9021463;1214805357=17439426;1415930221=402653436",
            // ScoutingInfoReference fallback when both Training and Calendar are stale.
            "OK session=4533282 FM.UI.TeamTrainingReference=1198877028=9021463;1348620377=1;1416914273=2 | FM.UI.ScoutingInfoReference=825307168=97;1198877028=4533282;1348620377=16992065;1769566810=402674483",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        assert_eq!(
            client.context().unwrap(),
            BridgeContext {
                manager: 16_992_065,
                team: 402_674_483,
            }
        );
        assert!(client.context().is_err());
        assert_eq!(
            client.context().unwrap(),
            BridgeContext {
                manager: 16_992_065,
                team: 402_674_483,
            }
        );
    }

    #[test]
    fn apply_tactic_marks_rejected_oop_slot_stuck_instead_of_looping() {
        use std::cell::RefCell;
        use std::rc::Rc;

        let move_sends = Rc::new(RefCell::new(0usize));
        let move_sends_h = move_sends.clone();
        let mock = MockTransport::new(move |cmd, _| {
            if cmd == "PING" {
                return Ok("PONG ready".into());
            }
            if cmd == "VERSION" {
                return Ok("OK 0.4.2 27.2.1".into());
            }
            if cmd == "REFS" {
                return Ok("OK session=4533282 FM.UI.CalendarReference=1198877028=4533282;1214805357=10;1415930221=20".into());
            }
            if cmd.contains(&FmbIds::PROP_TRAINING_PLAYERS.to_string()) {
                return Ok("OK []".into());
            }
            if cmd.contains(&FmbIds::TACTIC_IP_ROLES.to_string()) {
                let slots_j = json!([
                    slot_rec(0, 1, 1, 100),
                    slot_rec(1, 2048, 256, 101), // AMR in IP, MR in OOP (we'll request AMR in OOP and reject moves)
                ]);
                let ip_j = json!([
                    role_rec(0, FmbIds::TACTIC_IP_ROLE, 0),
                    role_rec(1, FmbIds::TACTIC_IP_ROLE, 0),
                ]);
                let oop_j = json!({
                    "type": "SI.Bindable.DynamicReference",
                    "entries": [[
                        FmbIds::TACTIC_OOP_ROLE_LIST,
                        "System.Collections.Generic.List`1",
                        [
                            role_rec(0, FmbIds::TACTIC_OOP_ROLE, 0),
                            role_rec(1, FmbIds::TACTIC_OOP_ROLE, 0),
                        ],
                    ]],
                });
                return Ok(format!("OK {slots_j}\x1e{ip_j}\x1e{oop_j}"));
            }
            if cmd.contains(&FmbIds::PROP_SELECTION.to_string()) {
                let slots_j = json!([slot_rec(0, 1, 1, 100), slot_rec(1, 2048, 256, 101)]);
                return Ok(format!("OK \"Tac\"\x1e{slots_j}\x1e[]"));
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_MOVE)) {
                *move_sends_h.borrow_mut() += 1;
                return Ok("OK".into()); // FM ignores the move
            }
            if cmd.starts_with("SENDJ ") || cmd.starts_with("WRITE ") {
                return Ok("OK".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let tactic = Tactic {
            name: "Stuck Test".into(),
            ment: Mentality::Balanced,
            ip_form: "Custom".into(),
            oop_form: "Custom".into(),
            slots: vec![
                SlotAssignment {
                    ip_code: "GK".into(),
                    oop_code: "GK".into(),
                    ip: String::new(),
                    oop: String::new(),
                    pis: Vec::new(),
                    pid: None,
                },
                SlotAssignment {
                    ip_code: "AMR".into(),
                    oop_code: "AMR".into(), // differs from current OOP=MR (256)
                    ip: String::new(),
                    oop: String::new(),
                    pis: Vec::new(),
                    pid: None,
                },
            ],
            ti: BTreeMap::new(),
            ois: 0,
            saved_at: None,
            source: String::new(),
        };

        let mut client = FmbClient::new(mock, Lang::En);
        let done = client
            .apply_tactic(&tactic, &[], ApplyTacticOptions::default(), |_| {})
            .unwrap();
        assert!(done.iter().any(|l| l.contains("Out-of-possession formation")));
        // Only MOVE_ATTEMPTS sends for the one rejected slot (previously looped 40 * MOVE_ATTEMPTS = 120).
        assert_eq!(*move_sends.borrow(), FmbClient::<MockTransport>::MOVE_ATTEMPTS);
    }

    #[test]
    fn read_tactic_and_apply_xi_matches_and_swaps() {
        let mut slot_persons: HashMap<i32, i64> = HashMap::from([
            (0, 100), // GK already correct
            (1, 999), // DCL wrong -> needs swap to 201
            (2, 998), // DCR wrong -> needs swap to 202
        ]);
        let mock = MockTransport::new(move |cmd, _| {
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            if cmd.starts_with("READ ") && cmd.contains(&FmbIds::PROP_TRAINING_PLAYERS.to_string()) {
                let list = json!([
                    ["FM.UI.PersonReference", person_ref(100)],
                    ["FM.UI.PersonReference", person_ref(201)],
                    ["FM.UI.PersonReference", person_ref(202)],
                ]);
                return Ok(format!("OK {list}"));
            }
            if cmd.starts_with("READ ") && cmd.contains(&FmbIds::PERSON_UNIQUE_ID.to_string()) {
                return Ok("OK 1000\x1e2001\x1e2002".into());
            }
            if cmd.starts_with("READ ") && cmd.contains(&FmbIds::PROP_SELECTION.to_string()) {
                let slots = json!([
                    slot_rec(0, 1, 1, slot_persons[&0]),
                    slot_rec(1, 16 + FmbIds::TACTIC_LEFT, 16 + FmbIds::TACTIC_LEFT, slot_persons[&1]),
                    slot_rec(2, 16 + FmbIds::TACTIC_RIGHT, 16 + FmbIds::TACTIC_RIGHT, slot_persons[&2]),
                ]);
                let sel = json!([
                    ["SI.Bindable.DynamicReference", {
                        "type": "SI.Bindable.DynamicReference",
                        "entries": [
                            [FmbIds::KEY_PERSON, "FM.UI.PersonReference", person_ref(201)],
                            [FmbIds::KEY_SEL, "SI.Core.DynamicNumber", "12"]
                        ]
                    }],
                    ["SI.Bindable.DynamicReference", {
                        "type": "SI.Bindable.DynamicReference",
                        "entries": [
                            [FmbIds::KEY_PERSON, "FM.UI.PersonReference", person_ref(202)],
                            [FmbIds::KEY_SEL, "SI.Core.DynamicNumber", "13"]
                        ]
                    }],
                ]);
                return Ok(format!("OK \"My 4-3-3\"\x1e{slots}\x1e{sel}"));
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::EV_PLACE)) {
                let json_str = cmd.splitn(5, ' ').nth(4).unwrap();
                let v: Value = serde_json::from_str(json_str).unwrap();
                let payload = FmbClient::<MockTransport>::field(Some(&v), FmbIds::KEY_PAYLOAD);
                let idx = FmbClient::<MockTransport>::num_i32(
                    FmbClient::<MockTransport>::field(payload, FmbIds::KEY_SLOT),
                    -1,
                );
                let person = FmbClient::<MockTransport>::pair(
                    FmbClient::<MockTransport>::field(payload, FmbIds::KEY_PERSON),
                    FmbIds::KEY_PERSON_ID,
                );
                slot_persons.insert(idx, person);
                return Ok("OK".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let mut client = FmbClient::new(mock, Lang::En);
        let c = client.context().unwrap();
        let st = client.read_tactic(c).unwrap();
        assert_eq!(st.name, "My 4-3-3");
        assert_eq!(st.slots.len(), 3);
        assert_eq!(st.sel_index.get(&201), Some(&12));

        let tactic = Tactic {
            name: "Test".into(),
            ment: Mentality::Positive,
            ip_form: "4-3-3 DM Wide".into(),
            oop_form: "4-3-3 DM Wide".into(),
            slots: vec![
                SlotAssignment { ip_code: "GK".into(), pid: Some("p0".into()), ..Default::default() },
                SlotAssignment { ip_code: "DCR".into(), pid: Some("p2".into()), ..Default::default() },
                SlotAssignment { ip_code: "DCL".into(), pid: Some("p1".into()), ..Default::default() },
                SlotAssignment { ip_code: "ST".into(), pid: Some("p3".into()), ..Default::default() },
            ],
            ..Default::default()
        };
        let squad = vec![
            make_player("p0", "1000", "Keeper", Foot::R, &[]),
            make_player("p1", "2001", "Left CB", Foot::L, &[]),
            make_player("p2", "2002", "Right CB", Foot::R, &[]),
            make_player("p3", "9999", "Missing ST", Foot::R, &[]),
        ];

        let reads_before = client
            .transport()
            .sent
            .iter()
            .filter(|c| c.contains(&FmbIds::PROP_SELECTION.to_string()))
            .count();
        let res = client.apply_xi(&tactic, &squad).unwrap();
        assert_eq!(res.placed, 2);
        assert_eq!(res.skipped.len(), 1);
        assert!(res.skipped[0].contains("no ST slot"));
        let reads_after = client
            .transport()
            .sent
            .iter()
            .filter(|c| c.contains(&FmbIds::PROP_SELECTION.to_string()))
            .count();
        // 1 initial read_tactic + 1 polled read_after_place per placement (reused for the next slot).
        assert_eq!(
            reads_after - reads_before,
            3,
            "apply_xi must reuse polled tactic state across placements without double-reading"
        );
    }

    #[test]
    fn create_tactic_refuses_at_three_and_succeeds_at_two() {
        let mut tactics = vec!["T1".to_string(), "T2".to_string(), "T3".to_string()];
        let mock = MockTransport::new(move |cmd, _| {
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            if cmd.contains(&FmbIds::TACTIC_MENU.to_string()) {
                let sub: Vec<Value> = tactics
                    .iter()
                    .map(|nm| {
                        json!([
                            "SI.Bindable.DynamicReference",
                            {
                                "type": "SI.Bindable.DynamicReference",
                                "entries": [[FmbIds::KEY_PAYLOAD, "System.String", nm]]
                            }
                        ])
                    })
                    .collect();
                let menu = json!([[
                    "SI.Bindable.DynamicReference",
                    {
                        "type": "SI.Bindable.DynamicReference",
                        "entries": [
                            [FmbIds::TACTIC_MENU_ITEM, "SI.Bindable.DynamicReference", {
                                "type": "SI.Bindable.DynamicReference",
                                "entries": [[FmbIds::KEY_NUMBER, "SI.Core.DynamicNumber", "0"]]
                            }],
                            [FmbIds::TACTIC_MENU_SUB, "System.Collections.Generic.List`1", sub],
                        ]
                    }
                ]]);
                return Ok(format!("OK {menu}"));
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_WIZARD_FINISH)) {
                tactics.push("Clean Slate".into());
                return Ok("OK".into());
            }
            if cmd.starts_with("SENDJ ") || cmd.starts_with("WRITE ") {
                return Ok("OK".into());
            }
            if cmd.contains(&FmbIds::TACTIC_NAME.to_string()) {
                return Ok("OK \"Clean Slate\"".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let mut client = FmbClient::new(mock, Lang::En);
        let err = client.create_tactic(|_| {}).unwrap_err();
        assert!(err.to_string().contains("3 tactics"));

        // Now test with 2 tactics -> creates 3rd via Clean Slate wizard (and never sends event 90!).
        let mut tactics2 = vec!["T1".to_string(), "T2".to_string()];
        let mock2 = MockTransport::new(move |cmd, _| {
            assert!(!cmd.starts_with("SENDJ 90 "), "must never replay event 90");
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            if cmd.contains(&FmbIds::TACTIC_MENU.to_string()) {
                let sub: Vec<Value> = tactics2
                    .iter()
                    .map(|nm| {
                        json!([
                            "SI.Bindable.DynamicReference",
                            {
                                "type": "SI.Bindable.DynamicReference",
                                "entries": [[FmbIds::KEY_PAYLOAD, "System.String", nm]]
                            }
                        ])
                    })
                    .collect();
                let menu = json!([[
                    "SI.Bindable.DynamicReference",
                    {
                        "type": "SI.Bindable.DynamicReference",
                        "entries": [
                            [FmbIds::TACTIC_MENU_ITEM, "SI.Bindable.DynamicReference", {
                                "type": "SI.Bindable.DynamicReference",
                                "entries": [[FmbIds::KEY_NUMBER, "SI.Core.DynamicNumber", "0"]]
                            }],
                            [FmbIds::TACTIC_MENU_SUB, "System.Collections.Generic.List`1", sub],
                        ]
                    }
                ]]);
                return Ok(format!("OK {menu}"));
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_WIZARD_FINISH)) {
                tactics2.push("Clean Slate".into());
                return Ok("OK".into());
            }
            if cmd.starts_with("SENDJ ") || cmd.starts_with("WRITE ") {
                return Ok("OK".into());
            }
            if cmd.contains(&FmbIds::TACTIC_NAME.to_string()) {
                return Ok("OK \"Clean Slate\"".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let mut client2 = FmbClient::new(mock2, Lang::En);
        let nm = client2.create_tactic(|_| {}).unwrap();
        assert_eq!(nm, "Clean Slate");
    }

    #[test]
    fn apply_tactic_handles_oop_cycles_64bit_roles_pis_and_tis() {
        // 3 slots with a 2-slot OOP swap cycle (slot 1 and slot 2 swap OOP positions DM <-> MC!)
        // and a 64-bit IP role (mp = 144115188075855872) + OOP role with side flags (cm_oop | side).
        #[derive(Clone)]
        struct FmSlotState {
            slot: i32,
            ip: u64,
            oop: u64,
            ip_role: u64,
            oop_role_raw: u64,
            person: i64,
        }
        let initial_state = vec![
            FmSlotState { slot: 0, ip: 1, oop: 1, ip_role: 1, oop_role_raw: 1, person: 100 },
            FmSlotState { slot: 1, ip: 1024, oop: 128, ip_role: 32, oop_role_raw: 32_768, person: 101 },
            FmSlotState { slot: 2, ip: 16_384, oop: 1024, ip_role: 2_048, oop_role_raw: 1_048_576, person: 102 },
        ];

        let state_ref = std::rc::Rc::new(std::cell::RefCell::new((
            initial_state,
            Vec::<(i32, u64, u64)>::new(),
            Vec::<(i32, i64, bool)>::new(),
            HashMap::<i64, usize>::new(),
            HashMap::<i64, usize>::new(),
        )));
        let st_handle = state_ref.clone();

        let mock = MockTransport::new(move |cmd, _| {
            if cmd == "PING" {
                return Ok("PONG ready".into());
            }
            if cmd == "VERSION" {
                return Ok("OK 0.4.2 27.1.0".into());
            }
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            if cmd.contains(&FmbIds::PROP_TRAINING_PLAYERS.to_string()) {
                return Ok(format!(
                    "OK {}",
                    json!([
                        ["FM.UI.PersonReference", person_ref(100)],
                        ["FM.UI.PersonReference", person_ref(101)],
                        ["FM.UI.PersonReference", person_ref(102)],
                    ])
                ));
            }
            if cmd.contains(&FmbIds::PERSON_UNIQUE_ID.to_string()) {
                return Ok("OK 1000\x1e1001\x1e1002".into());
            }
            if cmd.contains(&FmbIds::TACTIC_IP_ROLES.to_string()) {
                let borrow = st_handle.borrow();
                let slots_j: Value = Value::Array(
                    borrow.0.iter().map(|s| slot_rec(s.slot, s.ip, s.oop, s.person)).collect(),
                );
                let ip_j: Value = Value::Array(
                    borrow.0.iter().map(|s| role_rec(s.slot, FmbIds::TACTIC_IP_ROLE, s.ip_role)).collect(),
                );
                let oop_j = json!({
                    "type": "SI.Bindable.DynamicReference",
                    "entries": [[
                        FmbIds::TACTIC_OOP_ROLE_LIST,
                        "System.Collections.Generic.List`1",
                        borrow.0.iter().map(|s| role_rec(s.slot, FmbIds::TACTIC_OOP_ROLE, s.oop_role_raw)).collect::<Vec<_>>(),
                    ]],
                });
                return Ok(format!("OK {slots_j}\x1e{ip_j}\x1e{oop_j}"));
            }
            if cmd.contains(&FmbIds::PROP_SELECTION.to_string()) {
                let borrow = st_handle.borrow();
                let slots_j: Value = Value::Array(
                    borrow.0.iter().map(|s| slot_rec(s.slot, s.ip, s.oop, s.person)).collect(),
                );
                return Ok(format!("OK \"Tac\"\x1e{slots_j}\x1e[]"));
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_MOVE)) {
                let json_str = cmd.splitn(5, ' ').nth(4).unwrap();
                let v: Value = serde_json::from_str(json_str).unwrap();
                let from_r = FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_MOVE_FROM);
                let to_r = FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_MOVE_TO);
                let slot = FmbClient::<MockTransport>::num_i32(
                    FmbClient::<MockTransport>::field(from_r, FmbIds::TACTIC_MOVE_SLOT),
                    -1,
                );
                let from_b = FmbClient::<MockTransport>::num_u64(
                    FmbClient::<MockTransport>::field(from_r, FmbIds::TACTIC_MOVE_FROM),
                )
                .unwrap();
                let to_b = FmbClient::<MockTransport>::num_u64(
                    FmbClient::<MockTransport>::field(to_r, FmbIds::TACTIC_MOVE_TO),
                )
                .unwrap();
                let is_ip = FmbClient::<MockTransport>::field(from_r, FmbIds::TACTIC_MOVE_IP)
                    .and_then(Value::as_str)
                    == Some("True");
                let mut borrow = st_handle.borrow_mut();
                if let Some(fs) = borrow.0.iter_mut().find(|s| s.slot == slot) {
                    if is_ip {
                        fs.ip = to_b;
                    } else {
                        fs.oop = to_b;
                    }
                }
                if !is_ip {
                    borrow.1.push((slot, from_b, to_b));
                }
                return Ok("OK".into());
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_SET_ROLE)) {
                let json_str = cmd.splitn(5, ' ').nth(4).unwrap();
                let v: Value = serde_json::from_str(json_str).unwrap();
                let slot = FmbClient::<MockTransport>::num_i32(
                    FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_SLOT_IDX),
                    -1,
                );
                let is_ip = FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_ROLE_IP)
                    .and_then(Value::as_str)
                    == Some("True");
                let r1 = FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_ROLE_REC);
                let r2 = FmbClient::<MockTransport>::field(r1, FmbIds::KEY_PAYLOAD);
                let bits = FmbClient::<MockTransport>::num_u64(
                    FmbClient::<MockTransport>::field(r2, FmbIds::TACTIC_ROLE_REC),
                )
                .unwrap();
                let mut borrow = st_handle.borrow_mut();
                if let Some(fs) = borrow.0.iter_mut().find(|s| s.slot == slot) {
                    if is_ip {
                        fs.ip_role = bits;
                    } else {
                        // Simulate FM adding side flag bit 2^22 on OOP role readback!
                        fs.oop_role_raw = bits | 4_194_304;
                    }
                }
                return Ok("OK".into());
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_PI_PREV)) {
                let json_str = cmd.splitn(5, ' ').nth(4).unwrap();
                let v: Value = serde_json::from_str(json_str).unwrap();
                let slot = FmbClient::<MockTransport>::num_i32(
                    FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_SLOT_IDX),
                    -1,
                );
                let cat = FmbClient::<MockTransport>::num_i64(
                    FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_PI_CAT),
                )
                .unwrap();
                let is_ip = FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_ROLE_IP)
                    .and_then(Value::as_str)
                    == Some("True");
                st_handle.borrow_mut().2.push((slot, cat, is_ip));
                return Ok("OK".into());
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_TI_PREV)) {
                let json_str = cmd.splitn(5, ' ').nth(4).unwrap();
                let v: Value = serde_json::from_str(json_str).unwrap();
                let id: i64 = v[1].as_str().unwrap().parse().unwrap();
                *st_handle.borrow_mut().4.entry(id).or_insert(0) += 1;
                return Ok("OK".into());
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_TI_NEXT)) {
                let json_str = cmd.splitn(5, ' ').nth(4).unwrap();
                let v: Value = serde_json::from_str(json_str).unwrap();
                let id: i64 = v[1].as_str().unwrap().parse().unwrap();
                *st_handle.borrow_mut().3.entry(id).or_insert(0) += 1;
                return Ok("OK".into());
            }
            if cmd.starts_with("SENDJ ") || cmd.starts_with("WRITE ") {
                return Ok("OK".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let mut ti = BTreeMap::new();
        ti.insert("passing".to_string(), 4); // FM id 1, count 5, target 4
        ti.insert("reception".to_string(), 0); // FM id 20, count 3, map [2,1,0] -> target 2
        ti.insert("set_pieces".to_string(), 1); // FM id 6, map [Some(0), None, Some(1)] -> skipped!

        let tactic = Tactic {
            name: "Cycle Test".into(),
            ment: Mentality::Attacking,
            ip_form: "Custom".into(),
            oop_form: "Custom".into(),
            // Slot 1 (IP=MC) wants OOP=MC (currently held by slot 2!)
            // Slot 2 (IP=ST) wants OOP=DM (currently held by slot 1!) -> 2-cycle!
            slots: sample_tactic_slots(&["GK", "MC", "ST"], &["GK", "MC", "DM"]),
            ti,
            ..Default::default()
        };
        let squad = vec![
            make_player("p0", "1000", "GK", Foot::R, &[]),
            make_player("p1", "1001", "Mid", Foot::R, &[]),
            make_player("p2", "1002", "Fwd", Foot::L, &[]),
        ];

        let mut client = FmbClient::new(mock, Lang::En);
        let lines = client
            .apply_tactic(&tactic, &squad, ApplyTacticOptions::default(), |_| {})
            .unwrap();

        let borrow = state_ref.borrow();
        let state = &borrow.0;
        let oop_moves = &borrow.1;
        let pi_presses = &borrow.2;
        let ti_next_counts = &borrow.3;
        let ti_prev_counts = &borrow.4;

        // Cycle was broken via a spare slot (3 total OOP moves: 1->spare, 2->128, 1->1024).
        assert_eq!(oop_moves.len(), 3);
        assert_eq!(state[1].oop, 1024);
        assert_eq!(state[2].oop, 128);

        // 64-bit role masks applied & verified (including stripping OOP side flag 2^22).
        assert_eq!(state[1].ip_role, 144_115_188_075_855_872); // mp
        assert_eq!(state[2].ip_role, 1_099_511_627_776); // f9
        assert!(lines.iter().any(|l| l.contains("Roles: 3/3 in possession and 3/3 out of possession")));

        // Player instructions on slot 1: Stay wider (2x cat 0 IP) + Press more (2x cat 11 OOP); Hold position reported missing.
        assert_eq!(
            *pi_presses,
            vec![(1, 0, true), (1, 0, true), (1, 11, false), (1, 11, false)]
        );
        assert!(lines.iter().any(|l| l.contains("2 applied") && l.contains("Hold position")));

        // Team instructions: passing (id 1) -> 5 prev, 4 next; reception (id 20) -> 3 prev, 2 next; set_pieces (id 6) -> skipped.
        assert_eq!(ti_prev_counts.get(&1), Some(&5));
        assert_eq!(ti_next_counts.get(&1), Some(&4));
        assert_eq!(ti_prev_counts.get(&20), Some(&3));
        assert_eq!(ti_next_counts.get(&20), Some(&2));
        assert_eq!(ti_prev_counts.get(&6), None);
        assert!(lines.iter().any(|l| l.contains("26 applied") && l.contains("Play for Set Pieces")));
    }

    // FM drops formation moves it receives while still busy (seen with its Tactics screen closed):
    // a dropped move must be re-sent until FM reports it, and a slot that never moves is reported.
    #[test]
    fn move_confirmed_resends_dropped_moves_and_reports_stuck_slots() {
        type Shared = (Vec<(i32, u64)>, HashMap<i32, usize>);
        let state: std::rc::Rc<std::cell::RefCell<Shared>> = std::rc::Rc::new(std::cell::RefCell::new((
            vec![(1, 256), (9, 2_113_536)],
            HashMap::new(),
        )));
        let st = state.clone();
        let mock = MockTransport::new(move |cmd, _| {
            if cmd.contains(&FmbIds::TACTIC_IP_ROLES.to_string()) {
                let slots: Value = Value::Array(
                    st.borrow().0.iter().map(|&(s, ip)| slot_rec(s, ip, ip, 0)).collect(),
                );
                return Ok(format!("OK {slots}\x1e[]\x1e[]"));
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_MOVE)) {
                let v: Value = serde_json::from_str(cmd.splitn(5, ' ').nth(4).unwrap()).unwrap();
                let from_r = FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_MOVE_FROM);
                let to_r = FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_MOVE_TO);
                let slot = FmbClient::<MockTransport>::num_i32(
                    FmbClient::<MockTransport>::field(from_r, FmbIds::TACTIC_MOVE_SLOT),
                    -1,
                );
                let to = FmbClient::<MockTransport>::num_u64(
                    FmbClient::<MockTransport>::field(to_r, FmbIds::TACTIC_MOVE_TO),
                )
                .unwrap();
                let mut s = st.borrow_mut();
                let n = s.1.entry(slot).or_insert(0);
                *n += 1;
                // Slot 1: the first move is dropped, the second lands. Slot 9: never lands.
                if *n >= 2 && slot == 1 {
                    if let Some(x) = s.0.iter_mut().find(|x| x.0 == slot) {
                        x.1 = to;
                    }
                }
                return Ok("OK".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });
        let mut client = FmbClient::new(mock, Lang::En);
        let c = BridgeContext { manager: 10, team: 20 };
        let p = FmbIds::tactic_pairs(c);
        assert!(client.move_confirmed(c, &p, 1, 256, 32, true).unwrap());
        assert!(!client.move_confirmed(c, &p, 9, 2_113_536, 16_384, true).unwrap());
        let sends = &state.borrow().1;
        assert_eq!(sends.get(&1), Some(&2), "dropped move re-sent once");
        assert_eq!(
            sends.get(&9),
            Some(&FmbClient::<MockTransport>::MOVE_ATTEMPTS),
            "stuck slot gives up after MOVE_ATTEMPTS"
        );
        assert_eq!(state.borrow().0[0].1, 32);
    }

    #[test]
    fn poll_until_stops_at_first_value() {
        let mut client = FmbClient::new(MockTransport::from_replies(vec![]), Lang::En);
        let mut calls = 0;
        let got = client
            .poll_until(&[10, 20, 30, 40], |_| {
                calls += 1;
                Ok((calls == 2).then_some(calls))
            })
            .unwrap();
        assert_eq!(got, Some(2));
        assert_eq!(calls, 2);
    }

    #[test]
    fn poll_until_returns_none_when_schedule_runs_out() {
        let mut client = FmbClient::new(MockTransport::from_replies(vec![]), Lang::En);
        let mut calls = 0;
        let got: Option<()> = client
            .poll_until(&[10, 20, 30], |_| {
                calls += 1;
                Ok(None)
            })
            .unwrap();
        assert_eq!(got, None);
        assert_eq!(calls, 3);
    }

    #[test]
    fn poll_until_propagates_transport_immediately_and_retries_protocol_hiccups() {
        let mut client = FmbClient::new(MockTransport::from_replies(vec![]), Lang::En);
        let mut transport_calls = 0;
        let err = client
            .poll_until(&[10, 20, 30], |_| -> Result<Option<()>, BridgeError> {
                transport_calls += 1;
                Err(BridgeError::Transport("socket closed".into()))
            })
            .unwrap_err();
        assert!(matches!(err, BridgeError::Transport(_)));
        assert_eq!(transport_calls, 1, "transport errors must not retry");

        let mut hiccup_calls = 0;
        let recovered = client
            .poll_until(&[10, 20, 30], |_| {
                hiccup_calls += 1;
                if hiccup_calls == 1 {
                    Err(BridgeError::Protocol("ERR busy".into()))
                } else {
                    Ok(Some(42))
                }
            })
            .unwrap();
        assert_eq!(recovered, Some(42));
        assert_eq!(hiccup_calls, 2, "transient protocol hiccup should retry");

        let mut fail_calls = 0;
        let final_err = client
            .poll_until(&[10, 20], |_| -> Result<Option<()>, BridgeError> {
                fail_calls += 1;
                Err(BridgeError::Protocol("ERR permanent".into()))
            })
            .unwrap_err();
        assert!(matches!(final_err, BridgeError::Protocol(_)));
        assert_eq!(fail_calls, 2);
    }

    #[test]
    fn find_person_stops_polling_on_first_non_empty_result() {
        let hit = json!([["FM.UI.SearchResultReference", person_ref(777)]]);
        let mut reads = 0usize;
        let mock = MockTransport::new(move |cmd, _| {
            if cmd.starts_with("WRITE FM.UI.SearchReference") {
                return Ok("OK".into());
            }
            if cmd.starts_with("READ FM.UI.SearchReference") {
                reads += 1;
                return if reads < 2 {
                    Ok("OK []".into())
                } else {
                    Ok(format!("OK {hit}"))
                };
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });
        let mut client = FmbClient::new(mock, Lang::En);
        let pid = client.find_person("Wonderkid", None).unwrap();
        assert_eq!(pid, Some(777));
        let search_reads = client
            .transport()
            .sent
            .iter()
            .filter(|c| c.starts_with("READ FM.UI.SearchReference"))
            .count();
        assert_eq!(
            search_reads, 2,
            "find_person should stop as soon as FM returns non-empty hits"
        );
    }

    #[test]
    fn apply_tactic_rejects_old_plugin_version() {
        let mock = MockTransport::from_replies(vec!["PONG ready", "OK 0.4.1 27.1.0"]);
        let mut client = FmbClient::new(mock, Lang::En);
        let err = client
            .apply_tactic(&Tactic::default(), &[], ApplyTacticOptions::default(), |_| {})
            .unwrap_err();
        assert!(err.to_string().contains("0.4.2"));
    }

    #[test]
    fn apply_set_pieces_sets_takers_delivery_and_both_routines() {
        let mut routine_poll = 0usize;
        let routine_json = |kind: i32, side: i32, person: i64, cur_opt: i32, opts: &[(i32, &str)]| {
            let opt_arr: Vec<Value> = opts
                .iter()
                .map(|&(id, lbl)| {
                    json!([
                        "SI.Bindable.DynamicReference",
                        {
                            "type": "SI.Bindable.DynamicReference",
                            "entries": [[
                                FmbIds::SP_ROUTINE_OPT_ITEM,
                                "SI.Bindable.DynamicReference",
                                {
                                    "type": "SI.Bindable.DynamicReference",
                                    "entries": [
                                        [FmbIds::KEY_PAYLOAD, "System.String", lbl],
                                        [FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", {
                                            "type": "SI.Bindable.DynamicReference",
                                            "entries": [[FmbIds::SP_ROUTINE_OPTION, "SI.Core.DynamicNumber", id.to_string()]]
                                        }]
                                    ]
                                }
                            ]]
                        }
                    ])
                })
                .collect();
            json!({
                "type": "SI.Bindable.DynamicReference",
                "entries": [
                    [FmbIds::SP_ROUTINE_KIND, "SI.Core.DynamicNumber", kind.to_string()],
                    [FmbIds::SP_ROUTINE_SIDE, "SI.Core.DynamicNumber", side.to_string()],
                    [FmbIds::SP_ROUTINE_IN_BOX, "System.Collections.Generic.List`1", [[
                        "SI.Bindable.DynamicReference",
                        {
                            "type": "SI.Bindable.DynamicReference",
                            "entries": [
                                [FmbIds::SP_ROUTINE_GROUP, "SI.Core.DynamicNumber", "1"],
                                [FmbIds::SP_ROUTINE_SLOTS, "System.Collections.Generic.List`1", [[
                                    "SI.Bindable.DynamicReference",
                                    {
                                        "type": "SI.Bindable.DynamicReference",
                                        "entries": [
                                            [FmbIds::SP_ROUTINE_SLOT, "SI.Core.DynamicNumber", "0"],
                                            [FmbIds::SP_ROUTINE_NAME, "System.String", "a1"],
                                            [FmbIds::SP_ROUTINE_PERSON, "FM.UI.PersonReference", person_ref(person)],
                                            [FmbIds::SP_ROUTINE_CURRENT, "SI.Bindable.DynamicReference", {
                                                "type": "SI.Bindable.DynamicReference",
                                                "entries": [
                                                    [FmbIds::KEY_PAYLOAD, "System.String", "Go Forward"],
                                                    [FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", {
                                                        "type": "SI.Bindable.DynamicReference",
                                                        "entries": [[FmbIds::SP_ROUTINE_OPTION, "SI.Core.DynamicNumber", cur_opt.to_string()]]
                                                    }]
                                                ]
                                            }],
                                            [FmbIds::SP_ROUTINE_OPTIONS, "System.Collections.Generic.List`1", opt_arr],
                                        ]
                                    }
                                ]]]
                            ]
                        }
                    ]]],
                    [FmbIds::SP_ROUTINE_OUT_BOX, "System.Collections.Generic.List`1", []],
                ]
            })
        };

        let mock = MockTransport::new(move |cmd, _| {
            if cmd == "PING" {
                return Ok("PONG ready".into());
            }
            if cmd == "VERSION" {
                return Ok("OK 0.4.2 27.1.0".into());
            }
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            if cmd.contains(&FmbIds::PROP_TRAINING_PLAYERS.to_string()) {
                return Ok(format!(
                    "OK {}",
                    json!([
                        ["FM.UI.PersonReference", person_ref(501)],
                        ["FM.UI.PersonReference", person_ref(502)],
                    ])
                ));
            }
            if cmd.contains(&FmbIds::PERSON_UNIQUE_ID.to_string()) {
                return Ok("OK 3001\x1e3002".into());
            }
            if cmd.starts_with("READAT auto ") {
                routine_poll += 1;
                return match routine_poll {
                    1 => Ok(format!(
                        "OK {}",
                        routine_json(
                            FmbIds::SP_KIND_ATT_CORNER,
                            1,
                            501,
                            4,
                            &[(4, "Go Forward"), (6, "Attack Far Post")],
                        )
                    )),
                    _ => Ok(format!(
                        "OK {}",
                        routine_json(
                            FmbIds::SP_KIND_DEF_CORNER,
                            2,
                            502,
                            1,
                            &[(1, "Go Back"), (7, "Zonally Mark Near Post")],
                        )
                    )),
                };
            }
            if cmd.starts_with("SENDJ ") || cmd.starts_with("WRITE ") {
                return Ok("OK".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let squad = vec![
            make_player(
                "p1",
                "3001",
                "Diogo Costa Silva",
                Foot::L,
                &[(Attr::Cor, 16.0), (Attr::Cro, 15.0), (Attr::Fre, 15.0)],
            ),
            make_player(
                "p2",
                "3002",
                "Virgil van Dijk",
                Foot::R,
                &[(Attr::Cor, 12.0), (Attr::Hea, 18.0), (Attr::Fre, 11.0)],
            ),
        ];
        let plan = SetPiecePlan {
            xi: vec![
                XiMember { player_id: "p1".into(), player_name: "Diogo Costa Silva".into(), code: "DL".into(), group: PosGroup::DLr, side: crate::types::Side::L },
                XiMember { player_id: "p2".into(), player_name: "Virgil van Dijk".into(), code: "DC".into(), group: PosGroup::Dc, side: crate::types::Side::C },
            ],
            corner_right: CornerTaker { player_id: "p1".into(), player_name: "Diogo Costa Silva".into(), code: "DL".into(), swing: None },
            corner_left: CornerTaker { player_id: "p2".into(), player_name: "Virgil van Dijk".into(), code: "DC".into(), swing: None },
            fk_direct: None,
            fk_cross: None,
            pens: vec![],
            long_throw: None,
            caps: vec![],
            attack: vec![SetPieceRole { key: "far".into(), label: "Far post".into(), player_id: "p1".into(), player_name: "Diogo Costa Silva".into(), code: "DL".into(), why: String::new() }],
            defend: vec![SetPieceRole { key: "zn".into(), label: "Zone near".into(), player_id: "p2".into(), player_name: "Virgil van Dijk".into(), code: "DC".into(), why: String::new() }],
            system: "Zonal".into(),
            their_air: vec![],
            tips: vec![],
            air_top: 15.5,
        };

        let mut client = FmbClient::new(mock, Lang::En);
        let lines = client.apply_set_pieces(&plan, &squad, |_| {}).unwrap();
        assert!(lines.iter().any(|l| l.contains("Corners: inswinging")));
        assert!(lines.iter().any(|l| l.contains("aim for the far post")));
        assert!(lines.iter().any(|l| l.contains("Attacking corner: Silva: Attack Far Post")));
        assert!(lines.iter().any(|l| l.contains("Defending corner: van Dijk: Zonally Mark Near Post")));
        assert!(
            client
                .transport()
                .sent
                .iter()
                .any(|c| c.starts_with(&format!("SENDJ {} ", FmbIds::SP_ROUTINE_EV)))
        );
    }

    #[test]
    fn apply_routine_skips_write_when_slot_already_on_desired_option() {
        let slot = |current: i32| crate::types::BridgeRoutine {
            kind: FmbIds::SP_KIND_ATT_CORNER,
            side: 1,
            slots: vec![crate::types::BridgeRoutineSlot {
                group: 1,
                slot: 0,
                name: "a1".into(),
                person: 501,
                option: current,
                label: "Go Forward".into(),
                options: vec![
                    crate::types::BridgeRoutineOption {
                        id: 4,
                        label: "Go Forward".into(),
                    },
                    crate::types::BridgeRoutineOption {
                        id: 6,
                        label: "Attack Far Post".into(),
                    },
                ],
            }],
        };
        let squad = vec![make_player(
            "p1",
            "3001",
            "Diogo Costa Silva",
            Foot::L,
            &[(Attr::Cor, 16.0)],
        )];
        let person_of = HashMap::from([("3001".to_string(), 501i64)]);
        let plan = SetPiecePlan {
            xi: vec![],
            corner_right: CornerTaker {
                player_id: "p1".into(),
                player_name: "Diogo Costa Silva".into(),
                code: "DL".into(),
                swing: None,
            },
            corner_left: CornerTaker {
                player_id: "p1".into(),
                player_name: "Diogo Costa Silva".into(),
                code: "DL".into(),
                swing: None,
            },
            fk_direct: None,
            fk_cross: None,
            pens: vec![],
            long_throw: None,
            caps: vec![],
            attack: vec![SetPieceRole {
                key: "far".into(),
                label: "Far post".into(),
                player_id: "p1".into(),
                player_name: "Diogo Costa Silva".into(),
                code: "DL".into(),
                why: String::new(),
            }],
            defend: vec![],
            system: "Zonal".into(),
            their_air: vec![],
            tips: vec![],
            air_top: 15.5,
        };
        let c = BridgeContext {
            manager: 9001,
            team: 5002,
        };
        let mut client = FmbClient::new(MockTransport::new(|_, _| Ok("OK".into())), Lang::En);
        let routine_writes = |client: &FmbClient<MockTransport>| {
            client
                .transport()
                .sent
                .iter()
                .filter(|s| s.starts_with(&format!("SENDJ {} ", FmbIds::SP_ROUTINE_EV)))
                .count()
        };

        client
            .apply_routine(c, &plan, &slot(6), &squad, &person_of)
            .unwrap();
        assert_eq!(
            routine_writes(&client),
            0,
            "slot already on desired option must not be rewritten"
        );

        client
            .apply_routine(c, &plan, &slot(4), &squad, &person_of)
            .unwrap();
        assert_eq!(
            routine_writes(&client),
            1,
            "slot on a different option must be rewritten once"
        );
    }

    #[test]
    fn read_squad_parses_live_players_attributes_foot_and_positions() {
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

        let foot_rec = json!({
            "type": "SI.Bindable.DynamicReference",
            "entries": [
                [FmbIds::PERSON_FOOT_LEFT, "SI.Core.DynamicNumber", "18"],
                [FmbIds::PERSON_FOOT_RIGHT, "SI.Core.DynamicNumber", "16"],
            ]
        });
        let positions = json!([pos_item(16_384, 20), pos_item(4_096, 16)]);
        let phys = json!([attr_item(42, 17), attr_item(39, 16)]); // pac=17, acc=16
        let tech = json!([attr_item(13, 18), attr_item(18, 15)]); // fin=18, pas=15

        let mock = MockTransport::from_replies(vec![
            "PONG ready",
            "OK 0.4.2 27.1.0",
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &format!(
                "OK \"\\u0001fmt\\u0002Sporting CP\\u0001\"\x1e{}\x1e{}",
                json!([
                    ["FM.UI.PersonReference", person_ref(700)],
                    ["FM.UI.PersonReference", person_ref(701)],
                ]),
                // 701 is loaned out (present in TEAM_PLAYERS, absent from PROP_TRAINING_PLAYERS).
                json!([["FM.UI.PersonReference", person_ref(700)]])
            ),
            &format!(
                "OK \"\\u0001c\\u0002Viktor Gyokeres\\u0001\"\x1e987654\x1e26\x1e187\x1e{foot_rec}\x1e{positions}\x1e{phys}\x1e{tech}\x1e[]\x1e[]\x1e[]"
            ),
        ]);

        let mut client = FmbClient::new(mock, Lang::En);
        let res = client.read_squad(|_| {}).unwrap();
        assert_eq!(res.team, 20);
        assert_eq!(res.club, "Sporting CP");
        assert_eq!(res.players.len(), 1);
        let p = &res.players[0];
        assert_eq!(p.id, "u987654");
        assert_eq!(p.name, "Viktor Gyokeres");
        assert_eq!(p.age, Some(26.0));
        assert_eq!(p.height, Some(187.0));
        assert_eq!(p.foot, Some(Foot::B));
        assert_eq!(p.attr(Attr::Fin), Some(18.0));
        assert_eq!(p.attr(Attr::Pac), Some(17.0));
        assert!(p.pos.contains(&"ST".to_string()));
        assert!(p.pos.contains(&"AM_LR:L".to_string()));
        assert_eq!(p.nat_pos, vec!["ST".to_string()]);
    }

    #[test]
    fn next_opponent_and_push_shortlist_work() {
        let fixture = json!({
            "type": "FM.UI.FixtureReference",
            "pairs": [
                [FmbIds::FIXTURE_US, 20],
                [FmbIds::FIXTURE_OPP, 99],
            ]
        });
        let opp_players = json!([
            ["FM.UI.PersonReference", person_ref(801)],
            ["FM.UI.PersonReference", person_ref(802)],
        ]);

        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.CalendarReference=1214805357=10;1415930221=20",
            &format!("OK {fixture}"),
            &format!("OK \"\\u0001x\\u0002RB Salzburg\\u0001\"\x1e{opp_players}"),
            "OK 55501\x1e55502",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let opp = client.next_opponent().unwrap().unwrap();
        assert_eq!(opp.team, 99);
        assert_eq!(opp.name, "RB Salzburg");
        assert_eq!(opp.uniqs, vec!["55501", "55502"]);

        // Push shortlist: one found by unique_id, one missing.
        let search_hits = json!([
            ["FM.UI.SearchResultReference", person_ref(910)],
            ["FM.UI.SearchResultReference", person_ref(911)],
        ]);
        let mut search_calls = 0usize;
        let mock_sl = MockTransport::new(move |cmd, _| {
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            if cmd.starts_with("WRITE FM.UI.SearchReference") {
                search_calls += 1;
                return Ok("OK".into());
            }
            if cmd.starts_with("READ FM.UI.SearchReference") {
                if search_calls == 1 {
                    return Ok(format!("OK {search_hits}"));
                }
                return Ok("OK []".into());
            }
            if cmd.contains(&FmbIds::SEARCH_UNIQUE_ID.to_string()) {
                return Ok("OK 1111\x1e2222".into());
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::ACTION_EV)) {
                return Ok("OK".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let mut client_sl = FmbClient::new(mock_sl, Lang::En);
        let list = vec![
            ShortlistEntry { name: "Wonderkid".into(), uniq: Some("2222".into()), ..Default::default() },
            ShortlistEntry { name: "Ghost".into(), uniq: Some("9999".into()), ..Default::default() },
        ];
        let res = client_sl.push_shortlist(&list, |_, _| {}).unwrap();
        assert_eq!(res.added, vec!["Wonderkid"]);
        assert_eq!(res.missing, vec!["Ghost"]);
    }

    #[test]
    fn nation_names_reads_nation_references_and_skips_unknown() {
        let mock = MockTransport::new(|cmd, _| {
            assert!(cmd.starts_with("READ "), "nation lookup must be read-only: {cmd}");
            assert!(cmd.contains(&format!("NationReference|{}|", FmbIds::nation_pairs(170))));
            Ok("OK \"\\u0001AwAA\\u0002Spain\\u0001\"\x1enull".into())
        });
        let mut client = FmbClient::new(mock, Lang::En);
        let names = client.nation_names(&[170, 999_999]).unwrap();
        assert_eq!(names, HashMap::from([(170, "Spain".to_string())]));
    }

    #[test]
    fn focus_position_maps_app_codes_to_pitch_cells() {
        let codes = ["GK", "DL", "DC", "DR", "WBL", "WBR", "DM", "ML", "MC", "MR", "AML", "AMC", "AMR", "ST"];
        let mut slots = HashSet::new();
        for code in codes {
            let p = FmbIds::focus_position(code, true).unwrap_or_else(|| panic!("{code}"));
            assert!(p.in_possession);
            assert!(slots.insert(p.slot), "slot of {code} is unique");
            assert!(
                FmbIds::POS_BITS.contains(&(p.bits, code)),
                "{code} uses the FM bits the app already decodes"
            );
        }
        let dc = FmbIds::focus_position("dc", false).unwrap();
        assert_eq!((dc.bits, dc.slot, dc.in_possession), (16, -11, false));
        let st = FmbIds::focus_position("ST", true).unwrap();
        assert_eq!((st.bits, st.slot), (16_384, 9));
        assert_eq!(FmbIds::focus_position("SW", true), None);
        assert_eq!(FmbIds::focus_position("", true), None);
    }

    /// Game that already holds one focus; confirming adds a second. CA/PA already sit at 1.0 stars (level 12).
    fn focus_creation_mock() -> MockTransport {
        let mut confirmed = false;
        MockTransport::new(move |cmd, _| {
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            if cmd.contains(&FmbIds::FOCUS_AREAS.to_string()) {
                return Ok("OK []".into());
            }
            if cmd.contains(&FmbIds::FOCUS_LIST.to_string()) {
                let ids: &[i64] = if confirmed { &[1, 2] } else { &[1] };
                let list: Vec<Value> = ids
                    .iter()
                    .map(|id| json!(["FM.UI.RecruitmentFocusItemReference", { "pairs": [[FmbIds::FOCUS_ID, id]] }]))
                    .collect();
                return Ok(format!("OK {}", Value::Array(list)));
            }
            if cmd.starts_with("READ ") && cmd.contains(&format!("|{}", FmbIds::FOCUS_NAME)) {
                return Ok(if confirmed { "OK \"Old\"\x1e\"New\"".into() } else { "OK \"Old\"".into() });
            }
            if cmd.contains(&format!("|{}", FmbIds::FOCUS_CA)) || cmd.contains(&format!("|{}", FmbIds::FOCUS_PA)) {
                let rec = json!({ "entries": [[FmbIds::FOCUS_LEVEL, "SI.Core.DynamicNumber", "12"]] });
                return Ok(format!("OK {rec}"));
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::FOCUS_CONFIRM)) {
                confirmed = true;
            }
            if cmd.starts_with("WRITE ") || cmd.starts_with("SENDJ ") {
                return Ok("OK".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        })
    }

    fn focus_request(any_position: bool, positions: Vec<BridgeFocusPosition>) -> BridgeFocusRequest {
        BridgeFocusRequest {
            name: "Wonderkids".into(),
            age_min: 16,
            age_max: 21,
            ca_stars: 1.0,
            pa_stars: 1.0,
            areas: vec![BridgeFocusArea { id: FmbIds::FOCUS_CONTINENT_BASE + 2, label: "Europe".into() }],
            any_position,
            positions,
        }
    }

    fn toggle_line(pairs: &str, pos: BridgeFocusPosition) -> String {
        let rec = dyn_ref(vec![
            dyn_bool(FmbIds::FOCUS_POS_IN_POSSESSION, pos.in_possession),
            dyn_num(FmbIds::FOCUS_POS_BITS, pos.bits),
            dyn_num(FmbIds::FOCUS_POS_SLOT, pos.slot),
        ]);
        format!(
            "SENDJ {} FM.UI.RecruitmentFocusItemReference {pairs} {rec}",
            FmbIds::FOCUS_POSITION_TOGGLE
        )
    }

    #[test]
    fn create_focus_unticks_any_position_and_toggles_each_pitch_cell_once() {
        let mut client = FmbClient::new(focus_creation_mock(), Lang::En);
        let dc = FmbIds::focus_position("DC", true).unwrap();
        let ml_oop = FmbIds::focus_position("ML", false).unwrap();
        let mut steps = Vec::new();
        let req = focus_request(false, vec![dc, ml_oop, dc]);
        let made = client.create_focus(&req, |s| steps.push(s.to_string())).unwrap();
        assert_eq!(made.id, 2);
        assert_eq!(steps, ["Age and ability", "Areas", "Positions", "Confirming"]);

        let pairs = FmbIds::focus_pairs(BridgeContext { manager: 10, team: 20 }, -1);
        let sent = &client.transport().sent;
        let at = |needle: &str| sent.iter().position(|c| c == needle).unwrap_or_else(|| panic!("missing {needle}: {sent:?}"));
        let any_off = at(&format!(
            "WRITE FM.UI.RecruitmentFocusItemReference|{pairs}|{} [\"System.Boolean\",\"False\"]",
            FmbIds::FOCUS_ANY_POSITION
        ));
        let first = at(&toggle_line(&pairs, dc));
        let second = at(&toggle_line(&pairs, ml_oop));
        let area = at(&format!("SENDJ {} FM.UI.RecruitmentFocusItemReference {pairs} null", FmbIds::FOCUS_ADD_AREA));
        let name = sent
            .iter()
            .position(|c| c.starts_with("WRITE ") && c.contains(&format!("|{} ", FmbIds::FOCUS_NAME)))
            .unwrap();
        assert!(area < any_off && any_off < first && first < second && second < name, "{sent:?}");
        let toggles = sent
            .iter()
            .filter(|c| c.starts_with(&format!("SENDJ {} ", FmbIds::FOCUS_POSITION_TOGGLE)))
            .count();
        assert_eq!(toggles, 2, "the duplicate DC cell is toggled once: {sent:?}");
    }

    #[test]
    fn create_focus_any_position_writes_the_flag_and_sends_no_toggle() {
        for (any, positions) in [
            (true, vec![FmbIds::focus_position("DC", true).unwrap()]),
            (false, vec![]),
        ] {
            let mut client = FmbClient::new(focus_creation_mock(), Lang::En);
            client.create_focus(&focus_request(any, positions), |_| {}).unwrap();
            let pairs = FmbIds::focus_pairs(BridgeContext { manager: 10, team: 20 }, -1);
            let sent = &client.transport().sent;
            assert!(
                sent.contains(&format!(
                    "WRITE FM.UI.RecruitmentFocusItemReference|{pairs}|{} [\"System.Boolean\",\"True\"]",
                    FmbIds::FOCUS_ANY_POSITION
                )),
                "{sent:?}"
            );
            assert!(
                sent.iter().all(|c| !c.starts_with(&format!("SENDJ {} ", FmbIds::FOCUS_POSITION_TOGGLE))),
                "{sent:?}"
            );
        }
    }

    #[test]
    fn area_catalog_lists_named_continents_then_regions_and_skips_unknown_ids() {
        let known = |id: i64| match id {
            83_886_080 => Some("\\u0001AgAA\\u0002Africa\\u0001"),
            83_886_082 => Some("\\u0001AgAA\\u0002Europe\\u0001"),
            318_767_104 => Some("Africa"),
            318_767_110 => Some("Middle East"),
            _ => None,
        };
        let reads = std::rc::Rc::new(std::cell::Cell::new(0));
        let counter = reads.clone();
        let mock = MockTransport::new(move |cmd, _| {
            assert!(cmd.starts_with("READ "), "area names are read-only: {cmd}");
            counter.set(counter.get() + 1);
            let replies: Vec<String> = cmd["READ ".len()..]
                .split(";;")
                .map(|req| {
                    assert!(req.contains(&format!("|{}", FmbIds::PROP_NAME)), "{req}");
                    let id: i64 = req
                        .split("1685218662=")
                        .nth(1)
                        .and_then(|r| r.split('|').next())
                        .and_then(|i| i.parse().ok())
                        .unwrap();
                    known(id).map_or("null".to_string(), |n| format!("\"{n}\""))
                })
                .collect();
            Ok(format!("OK {}", replies.join("\x1e")))
        });
        let mut client = FmbClient::new(mock, Lang::En);
        let areas = client.area_catalog().unwrap();
        let got: Vec<(i64, &str)> = areas.iter().map(|a| (a.id, a.label.as_str())).collect();
        assert_eq!(
            got,
            [
                (83_886_080, "Africa"),
                (83_886_082, "Europe"),
                (318_767_104, "Africa"),
                (318_767_110, "Middle East"),
            ]
        );
        assert_eq!(reads.get(), 2, "64 ids are read in two chunks of at most 60");
    }

    #[test]
    fn delete_focus_sends_the_remove_event_with_the_focus_id() {
        let mock = MockTransport::new(|cmd, _| {
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            Ok("OK".into())
        });
        let mut client = FmbClient::new(mock, Lang::En);
        client.delete_focus(7).unwrap();
        let info = FmbIds::focus_info_pairs(BridgeContext { manager: 10, team: 20 });
        assert_eq!(
            client.transport().sent.last().unwrap(),
            &format!("SENDJ 53 FM.UI.ScoutingInfoReference {info} [\"SI.Core.DynamicNumber\",\"7\"]")
        );
    }

    #[test]
    fn create_focus_steps_stars_adds_areas_and_confirms() {
        let mut ca_level = 14i64; // starts at 2.0 stars -> target 3.0 stars = 16 (2 up steps)
        let mut pa_level = 18i64; // starts at 4.0 stars -> target 3.5 stars = 17 (1 down step)
        let mut confirmed = false;

        let mock = MockTransport::new(move |cmd, _| {
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            if cmd.contains(&FmbIds::FOCUS_AREAS.to_string()) {
                return Ok("OK []".into());
            }
            if cmd.contains(&FmbIds::FOCUS_LIST.to_string()) {
                let list = if confirmed {
                    json!([
                        ["FM.UI.RecruitmentFocusItemReference", { "pairs": [[FmbIds::FOCUS_ID, 1]] }],
                        ["FM.UI.RecruitmentFocusItemReference", { "pairs": [[FmbIds::FOCUS_ID, 2]] }],
                    ])
                } else {
                    json!([
                        ["FM.UI.RecruitmentFocusItemReference", { "pairs": [[FmbIds::FOCUS_ID, 1]] }],
                    ])
                };
                return Ok(format!("OK {list}"));
            }
            if cmd.contains(&format!("|{}", FmbIds::FOCUS_NAME)) && cmd.starts_with("READ ") {
                return Ok(if confirmed {
                    "OK \"Existing\"\x1e\"U21 South America\"".into()
                } else {
                    "OK \"Existing\"".into()
                });
            }
            if cmd.contains(&format!("|{}", FmbIds::FOCUS_CA)) {
                let rec = json!({ "entries": [[FmbIds::FOCUS_LEVEL, "SI.Core.DynamicNumber", ca_level.to_string()]] });
                return Ok(format!("OK {rec}"));
            }
            if cmd.contains(&format!("|{}", FmbIds::FOCUS_PA)) {
                let rec = json!({ "entries": [[FmbIds::FOCUS_LEVEL, "SI.Core.DynamicNumber", pa_level.to_string()]] });
                return Ok(format!("OK {rec}"));
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::FOCUS_CA_STEP)) {
                if cmd.ends_with("\"1\"]") { ca_level += 1; } else { ca_level -= 1; }
                return Ok("OK".into());
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::FOCUS_PA_STEP)) {
                if cmd.ends_with("\"1\"]") { pa_level += 1; } else { pa_level -= 1; }
                return Ok("OK".into());
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::FOCUS_CONFIRM)) {
                confirmed = true;
                return Ok("OK".into());
            }
            if cmd.starts_with("WRITE ") || cmd.starts_with("SENDJ ") {
                return Ok("OK".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let mut client = FmbClient::new(mock, Lang::En);
        let req = BridgeFocusRequest {
            name: "U21 South America Wonderkids Extra Long Title".into(),
            age_min: 16,
            age_max: 21,
            ca_stars: 3.0,
            pa_stars: 3.5,
            areas: vec![BridgeFocusArea {
                id: FmbIds::focus_nation(1651),
                label: "Brazil".into(),
            }],
            any_position: true,
            ..Default::default()
        };
        let made = client.create_focus(&req, |_| {}).unwrap();
        assert_eq!(made.id, 2);
        assert_eq!(made.name, "U21 South America");
        // Verify name was truncated to 25 chars when written.
        assert!(client
            .transport()
            .sent
            .iter()
            .any(|c| c.contains("\"U21 South America Wonderk\"")));
    }

    #[test]
    fn create_focus_refuses_when_half_created_areas_exist() {
        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            "OK [[\"SI.Bindable.DynamicReference\",{}]]",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let req = BridgeFocusRequest {
            name: "Test".into(),
            age_min: 18,
            age_max: 23,
            ca_stars: 2.5,
            pa_stars: 4.0,
            areas: vec![],
            ..Default::default()
        };
        let err = client.create_focus(&req, |_| {}).unwrap_err();
        assert!(err.to_string().contains("half-created"));
    }

    #[test]
    fn read_chunks_over_60_and_handles_err_entries() {
        let mut chunk_sizes = Vec::new();
        let sizes_ref = std::rc::Rc::new(std::cell::RefCell::new(Vec::<usize>::new()));
        let sizes_handle = sizes_ref.clone();
        let mock = MockTransport::new(move |cmd, _| {
            assert!(cmd.starts_with("READ "));
            let count = cmd["READ ".len()..].split(";;").count();
            sizes_handle.borrow_mut().push(count);
            let reply = (0..count)
                .map(|i| if i == 1 { "ERR missing".to_string() } else { format!("{i}") })
                .collect::<Vec<_>>()
                .join("\x1e");
            Ok(format!("OK {reply}"))
        });
        let mut client = FmbClient::new(mock, Lang::En);
        let pairs = FmbIds::person_pairs(1);
        let reqs: Vec<(&str, &str, i64)> = (0..65)
            .map(|_| ("PersonReference", pairs.as_str(), FmbIds::PERSON_UNIQUE_ID))
            .collect();
        let vals = client.read(&reqs).unwrap();
        chunk_sizes.extend(sizes_ref.borrow().iter().copied());
        assert_eq!(chunk_sizes, vec![60, 5]);
        assert_eq!(vals.len(), 65);
        assert_eq!(vals[0], Some(json!(0)));
        assert_eq!(vals[1], None);
        assert_eq!(vals[60], Some(json!(0)));
    }

    fn mock_person_reply(name: &str, uniq: i64, age: i64, height: i64) -> String {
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
        let foot_rec = json!({
            "type": "SI.Bindable.DynamicReference",
            "entries": [
                [FmbIds::PERSON_FOOT_LEFT, "SI.Core.DynamicNumber", "12"],
                [FmbIds::PERSON_FOOT_RIGHT, "SI.Core.DynamicNumber", "18"],
            ]
        });
        let positions = json!([pos_item(1_024, 20)]);
        let phys = json!([attr_item(42, 15), attr_item(39, 14)]);
        let tech = json!([attr_item(18, 17), attr_item(23, 16)]);
        format!(
            "\"\\u0001c\\u0002{name}\\u0001\"\x1e{uniq}\x1e{age}\x1e{height}\x1e{foot_rec}\x1e{positions}\x1e{phys}\x1e{tech}\x1e[]\x1e[]\x1e[]"
        )
    }

    #[test]
    fn read_persons_dedups_parses_and_seeds_cache() {
        let reply = format!(
            "OK {}\x1e{}",
            mock_person_reply("Rodrigo Mora", 77001, 18, 168),
            mock_person_reply("Geovany Quenda", 77002, 18, 172),
        );
        let mock = MockTransport::from_replies(vec![&reply]);
        let mut client = FmbClient::new(mock, Lang::En);

        let live = client
            .read_persons(&[101, 101, 0, 102], Some("FC Porto"))
            .unwrap();
        assert_eq!(live.len(), 2);
        assert_eq!(live[0].person_id, 101);
        assert_eq!(live[0].player.name, "Rodrigo Mora");
        assert_eq!(live[0].player.club.as_deref(), Some("FC Porto"));
        assert_eq!(live[0].player.attr(Attr::Pas), Some(17.0));
        assert_eq!(live[1].person_id, 102);
        assert_eq!(live[1].player.uniq.as_deref(), Some("77002"));

        assert_eq!(client.person_id_cache().get("77001"), Some(&101));
        assert_eq!(client.person_id_cache().get("77002"), Some(&102));

        // Only one batched READ for 2 deduplicated players (22 properties).
        assert_eq!(client.transport().sent.len(), 1);
        assert_eq!(
            client.transport().sent[0]["READ ".len()..]
                .split(";;")
                .count(),
            22
        );
        assert!(client.read_persons(&[], None).unwrap().is_empty());
    }

    #[test]
    fn refresh_players_by_uniq_warm_cache_issues_zero_writes() {
        let reply = format!(
            "OK {}\x1e{}",
            mock_person_reply("Player One", 1001, 21, 180),
            mock_person_reply("Player Two", 1002, 22, 182),
        );
        let mock = MockTransport::new(move |cmd, _| {
            assert!(
                !cmd.starts_with("WRITE ") && !cmd.starts_with("SENDJ "),
                "warm cache refresh must not issue WRITE/SENDJ: {cmd}"
            );
            if cmd.starts_with("READ ") {
                return Ok(reply.clone());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });
        let mut client = FmbClient::new(mock, Lang::En);
        client.seed_person_ids(&HashMap::from([
            ("1001".to_string(), 501),
            ("1002".to_string(), 502),
        ]));

        let targets = vec![
            ShortlistEntry { name: "Player One".into(), uniq: Some("1001".into()), ..Default::default() },
            ShortlistEntry { name: "Player Two".into(), uniq: Some("1002".into()), ..Default::default() },
        ];
        let res = client.refresh_players_by_uniq(&targets, true, |_| {}).unwrap();
        assert_eq!(res.refreshed.len(), 2);
        assert!(res.missing.is_empty());
        assert_eq!(res.search_lookups, 0);
        assert_eq!(res.person_ids.get("1001"), Some(&501));
        assert_eq!(res.person_ids.get("1002"), Some(&502));
        assert_eq!(client.transport().sent.len(), 1);
        assert!(client.transport().sent[0].starts_with("READ "));
    }

    #[test]
    fn refresh_players_by_uniq_without_lookup_never_writes() {
        let reply = format!("OK {}", mock_person_reply("Cached Star", 1001, 20, 179));
        let mock = MockTransport::new(move |cmd, _| {
            assert!(
                !cmd.starts_with("WRITE ") && !cmd.starts_with("SENDJ "),
                "refresh without search lookup must not write: {cmd}"
            );
            if cmd.starts_with("READ ") {
                return Ok(reply.clone());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });
        let mut client = FmbClient::new(mock, Lang::En);
        client.seed_person_ids(&HashMap::from([("1001".to_string(), 501)]));

        let targets = vec![
            ShortlistEntry { name: "Cached Star".into(), uniq: Some("1001".into()), ..Default::default() },
            ShortlistEntry { name: "Uncached Prospect".into(), uniq: Some("2002".into()), ..Default::default() },
            ShortlistEntry { name: "No Uniq".into(), uniq: Some("   ".into()), ..Default::default() },
        ];
        let res = client.refresh_players_by_uniq(&targets, false, |_| {}).unwrap();
        assert_eq!(res.refreshed.len(), 1);
        assert_eq!(res.refreshed[0].person_id, 501);
        assert_eq!(res.missing, vec!["Uncached Prospect", "No Uniq"]);
        assert_eq!(res.search_lookups, 0);
        assert!(client
            .transport()
            .sent
            .iter()
            .all(|c| !c.starts_with("WRITE ")));
    }

    #[test]
    fn refresh_players_by_uniq_falls_back_to_find_person_and_batches_read() {
        let search_hits = json!([
            ["FM.UI.SearchResultReference", person_ref(610)],
            ["FM.UI.SearchResultReference", person_ref(611)],
        ]);
        let mut lookup_idx = 0usize;
        let read_reply = format!(
            "OK {}\x1e{}",
            mock_person_reply("Cached Hero", 1001, 23, 183),
            mock_person_reply("Found Gem", 2002, 19, 177),
        );
        let mock = MockTransport::new(move |cmd, _| {
            if cmd.starts_with("WRITE FM.UI.SearchReference") {
                lookup_idx += 1;
                return Ok("OK".into());
            }
            if cmd.starts_with("READ FM.UI.SearchReference") {
                if lookup_idx == 1 {
                    return Ok(format!("OK {search_hits}"));
                }
                return Ok("OK []".into());
            }
            if cmd.contains(&FmbIds::SEARCH_UNIQUE_ID.to_string()) && cmd.contains("PersonReference|") && !cmd.contains(&FmbIds::PERSON_NAME.to_string()) {
                return Ok("OK 9999\x1e2002".into());
            }
            if cmd.starts_with("READ FM.UI.PersonReference|")
                && cmd.contains(&FmbIds::PERSON_NAME.to_string())
            {
                return Ok(read_reply.clone());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let mut client = FmbClient::new(mock, Lang::En);
        client.seed_person_ids(&HashMap::from([("1001".to_string(), 501)]));

        let targets = vec![
            ShortlistEntry { name: "Cached Hero".into(), uniq: Some("1001".into()), ..Default::default() },
            ShortlistEntry { name: "Found Gem".into(), uniq: Some("2002".into()), ..Default::default() },
            ShortlistEntry { name: "Ghost Player".into(), uniq: Some("3003".into()), ..Default::default() },
            ShortlistEntry { name: "No Uniq".into(), uniq: None, ..Default::default() },
        ];
        let res = client.refresh_players_by_uniq(&targets, true, |_| {}).unwrap();
        assert_eq!(res.refreshed.len(), 2);
        assert_eq!(res.refreshed[0].person_id, 501);
        assert_eq!(res.refreshed[1].person_id, 611);
        assert_eq!(res.missing, vec!["Ghost Player", "No Uniq"]);
        assert_eq!(res.search_lookups, 2);
        // Both search result candidates (9999 -> 610 and 2002 -> 611) were cached!
        assert_eq!(res.person_ids.get("9999"), Some(&610));
        assert_eq!(res.person_ids.get("2002"), Some(&611));
        assert_eq!(
            client
                .transport()
                .sent
                .iter()
                .filter(|c| c.starts_with("READ FM.UI.PersonReference|")
                    && c.contains(&FmbIds::PERSON_NAME.to_string()))
                .count(),
            1
        );
    }

    #[test]
    fn next_opponent_seeds_person_id_cache() {
        let fixture = json!({
            "type": "FM.UI.FixtureReference",
            "pairs": [
                [FmbIds::FIXTURE_US, 20],
                [FmbIds::FIXTURE_OPP, 99],
            ]
        });
        let opp_players = json!([
            ["FM.UI.PersonReference", person_ref(801)],
            ["FM.UI.PersonReference", person_ref(802)],
        ]);
        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.CalendarReference=1214805357=10;1415930221=20",
            &format!("OK {fixture}"),
            &format!("OK \"\\u0001x\\u0002Opponent FC\\u0001\"\x1e{opp_players}"),
            "OK 55501\x1e55502",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let opp = client.next_opponent().unwrap().unwrap();
        assert_eq!(opp.uniqs, vec!["55501", "55502"]);
        assert_eq!(client.person_id_cache().get("55501"), Some(&801));
        assert_eq!(client.person_id_cache().get("55502"), Some(&802));
    }

    #[test]
    fn probe_and_read_player_search_screen_are_read_only() {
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
        let tap_reply = format!(
            "OK FM.UI.SearchReference|p|1\t12:00:00\t{tap_payload_1}\x1eFM.UI.PlayerSearchReference|p|2\t12:00:01\t{tap_payload_2}"
        );
        let read_reply = format!(
            "OK {}\x1e{}",
            mock_person_reply("Search Star A", 8801, 20, 181),
            mock_person_reply("Search Star B", 8802, 21, 184),
        );

        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.SearchReference=825307168=98",
            &tap_reply,
            "OK session=1 FM.UI.SearchReference=825307168=98",
            &tap_reply,
            &read_reply,
        ]);
        let mut client = FmbClient::new(mock, Lang::En);

        let probe = client.probe_player_search_screen().unwrap();
        assert_eq!(probe.candidate_person_ids, vec![901, 902]);
        assert!(probe.refs_raw.contains("SearchReference"));

        let screen = client.read_player_search_screen().unwrap();
        assert_eq!(screen.players.len(), 2);
        assert_eq!(screen.players[0].person_id, 901);
        assert_eq!(screen.players[0].player.name, "Search Star A");
        assert_eq!(screen.players[1].person_id, 902);
        assert_eq!(screen.person_ids.get("8801"), Some(&901));
        assert_eq!(screen.person_ids.get("8802"), Some(&902));
        assert!(!screen.raw_source.is_empty());

        for cmd in &client.transport().sent {
            assert!(
                !cmd.starts_with("WRITE") && !cmd.starts_with("SENDJ"),
                "search screen probe/read must be read-only, saw: {cmd}"
            );
        }

        // Empty TAP -> clear localized BridgeError::State (EN + PT).
        let mock_en = MockTransport::from_replies(vec!["OK session=1", "OK "]);
        let mut client_en = FmbClient::new(mock_en, Lang::En);
        let err_en = client_en.read_player_search_screen().unwrap_err();
        assert!(matches!(err_en, BridgeError::State(_)));
        assert!(err_en.to_string().contains("Player Search"));
        assert!(err_en.to_string().contains("fmb probe-search"));

        let mock_pt = MockTransport::from_replies(vec!["OK session=1", "OK "]);
        let mut client_pt = FmbClient::new(mock_pt, Lang::Pt);
        let err_pt = client_pt.read_player_search_screen().unwrap_err();
        assert!(matches!(err_pt, BridgeError::State(_)));
        assert!(err_pt.to_string().contains("Pesquisa"));
        assert!(err_pt.to_string().contains("fmb probe-search"));
    }

    #[test]
    fn training_pair_builders_match_verified_formats() {
        let c = BridgeContext {
            manager: 100,
            team: 200,
        };
        assert_eq!(
            FmbIds::player_training_pairs(c, 555),
            "825307168=77;1198877028=1;1348620377=100;1348825715=555;1416196963=1"
        );
        assert_eq!(
            FmbIds::mentoring_group_pairs(c, 2),
            "825307168=65;1198877028=1;1769566810=200;1835493732=2"
        );
        assert_eq!(
            FmbIds::calendar_training_pairs(c),
            "825241632=1;825307168=9;1198877028=1;1214805357=100;1415930221=200"
        );
    }

    #[test]
    fn training_guards_refuse_invalid_ids_without_sending() {
        let valid_ctx = BridgeContext {
            manager: 10,
            team: 20,
        };
        let zero_team = BridgeContext {
            manager: 10,
            team: 0,
        };
        let zero_mgr = BridgeContext {
            manager: 0,
            team: 20,
        };

        let mut client = FmbClient::new(MockTransport::from_replies(vec![]), Lang::En);

        // person_id <= 0 MUST refuse before sending any PlayerTrainingReference command.
        for bad_pid in [0, -1, -99] {
            assert!(matches!(
                client.set_player_focus(valid_ctx, bad_pid, 13, "Chance Conversion"),
                Err(BridgeError::State(_))
            ));
            assert!(matches!(
                client.set_player_oop_training(valid_ctx, bad_pid, -11, "Central Midfielder"),
                Err(BridgeError::State(_))
            ));
            assert!(matches!(
                client.set_player_intensity(valid_ctx, bad_pid, TrainingIntensity::Double, 10),
                Err(BridgeError::State(_))
            ));
            assert!(matches!(
                client.set_player_position_role(valid_ctx, bad_pid, 1024, 32, "Central Midfielder"),
                Err(BridgeError::State(_))
            ));
        }

        // team <= 0 or manager <= 0 on PlayerTrainingReference must also refuse.
        assert!(matches!(
            client.set_player_focus(zero_team, 501, 13, "Chance Conversion"),
            Err(BridgeError::State(_))
        ));
        assert!(matches!(
            client.set_player_intensity(zero_mgr, 501, TrainingIntensity::Normal, 10),
            Err(BridgeError::State(_))
        ));
        assert!(matches!(
            client.create_mentoring_group(zero_team, 1, "Unit", &[501, 502, 503]),
            Err(BridgeError::State(_))
        ));
        assert!(matches!(
            client.delete_mentoring_group(zero_team, 1),
            Err(BridgeError::State(_))
        ));
        assert!(
            client.transport().sent.is_empty(),
            "zero commands may be sent when guard fails: {:?}",
            client.transport().sent
        );
    }

    #[test]
    fn rest_intensity_read_fallback_and_apply() {
        let rest_list = json!([
            ["SI.Bindable.DynamicReference", {
                "type": "SI.Bindable.DynamicReference",
                "entries": [
                    [FmbIds::TR_KEY_REST_TIER, "SI.Core.DynamicNumber", "0"],
                    [FmbIds::TR_KEY_REST_VAL, "SI.Bindable.DynamicReference", {
                        "type": "SI.Bindable.DynamicReference",
                        "entries": [
                            [FmbIds::KEY_NUMBER, "SI.Core.DynamicNumber", "0"],
                            [FmbIds::KEY_PAYLOAD, "System.String", "No pitch or gym work"]
                        ]
                    }]
                ]
            }],
            ["SI.Bindable.DynamicReference", {
                "type": "SI.Bindable.DynamicReference",
                "entries": [
                    [FmbIds::TR_KEY_REST_TIER, "SI.Core.DynamicNumber", "4"],
                    [FmbIds::TR_KEY_REST_VAL, "SI.Bindable.DynamicReference", {
                        "type": "SI.Bindable.DynamicReference",
                        "entries": [
                            [FmbIds::KEY_NUMBER, "SI.Core.DynamicNumber", "3"],
                            [FmbIds::KEY_PAYLOAD, "System.String", "Double Intensity"]
                        ]
                    }]
                ]
            }]
        ]);

        // READAT auto returns ERR -> falls back to plain READ.
        let mock_read = MockTransport::from_replies(vec![
            "ERR unsupported",
            &format!("OK {rest_list}"),
        ]);
        let mut client = FmbClient::new(mock_read, Lang::En);
        let c = BridgeContext {
            manager: 10,
            team: 20,
        };
        let rows = client.read_rest_conditions(c).unwrap();
        assert_eq!(
            rows,
            vec![
                (0, 0, "No pitch or gym work".to_string()),
                (4, 3, "Double Intensity".to_string()),
            ]
        );
        assert!(client.transport().sent[0].starts_with("READAT auto "));
        assert!(client.transport().sent[1].starts_with("READ "));

        // Apply rest intensity rules.
        // Live read fails (READAT and READ both ERR), so every rule is written.
        let mock_write = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            "ERR unsupported",
            "ERR unsupported",
            "OK",
            "OK",
        ]);
        let mut client_w = FmbClient::new(mock_write, Lang::En);
        let rules = vec![
            RestConditionRule {
                tier: 0,
                intensity_id: 0,
                intensity_label: "No pitch or gym work",
                reason: String::new(),
            },
            RestConditionRule {
                tier: 4,
                intensity_id: 3,
                intensity_label: "Double Intensity",
                reason: String::new(),
            },
        ];
        let summary = client_w.apply_rest_intensity(&rules).unwrap();
        assert_eq!(summary.applied, 2);
        assert_eq!(summary.skipped, 0);
        let sent = &client_w.transport().sent;
        assert!(sent[3].starts_with(&format!(
            "SENDJ {} FM.UI.TeamTrainingReference ",
            FmbIds::TR_EV_SET_REST_INTENSITY
        )));
        assert!(sent[4].contains("\"Double Intensity\""));

        // Tiers already set in FM are not rewritten: only the changed tier-4 rule is sent.
        let mock_skip = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &format!("OK {rest_list}"),
            "OK",
        ]);
        let mut client_s = FmbClient::new(mock_skip, Lang::En);
        let skip_rules = vec![
            RestConditionRule {
                tier: 0,
                intensity_id: 0,
                intensity_label: "No pitch or gym work",
                reason: String::new(),
            },
            RestConditionRule {
                tier: 4,
                intensity_id: 2,
                intensity_label: "Single Intensity",
                reason: String::new(),
            },
        ];
        let summary = client_s.apply_rest_intensity(&skip_rules).unwrap();
        assert_eq!(summary.applied, 2);
        let sends: Vec<&String> = client_s
            .transport()
            .sent
            .iter()
            .filter(|c| c.starts_with("SENDJ "))
            .collect();
        assert_eq!(sends.len(), 1);
        assert!(sends[0].contains("\"Single Intensity\""));
    }

    #[test]
    fn coach_assignments_read_and_apply() {
        let cat_entry = |can: bool, assigned: bool, internal_id: i64, cat_id: i32, stars: i32| {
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
        };

        let mut coach_entries = vec![dyn_entry(
            FmbIds::TR_KEY_COACH_PERSON,
            FmbIds::REF_PERSON,
            person_ref(701),
        )];
        for &(cat_id, cat_key) in &FmbIds::TR_COACH_CAT_KEYS {
            coach_entries.push(dyn_entry(
                cat_key,
                "SI.Bindable.DynamicReference",
                cat_entry(cat_id >= 4, cat_id == 4, 8801, cat_id, 8 + cat_id),
            ));
        }

        let workload_entries: Vec<Value> = FmbIds::TR_COACH_CAT_KEYS
            .iter()
            .map(|&(cat_id, cat_key)| dyn_num(cat_key, cat_id + 1))
            .collect();
        let best_entries: Vec<Value> = FmbIds::TR_COACH_CAT_KEYS
            .iter()
            .map(|&(_cat_id, cat_key)| dyn_num(cat_key, 9))
            .collect();

        let coach_prop = dyn_ref(vec![
            dyn_entry(
                FmbIds::TR_KEY_COACH_LIST,
                "System.Collections.Generic.List`1",
                json!([["SI.Bindable.DynamicReference", dyn_ref(coach_entries)]]),
            ),
            dyn_entry(
                FmbIds::TR_KEY_COACH_WORKLOADS,
                "SI.Bindable.DynamicReference",
                dyn_ref(workload_entries),
            ),
            dyn_entry(
                FmbIds::TR_KEY_COACH_BEST_STARS,
                "SI.Bindable.DynamicReference",
                dyn_ref(best_entries),
            ),
        ]);

        let mock = MockTransport::from_replies(vec![
            &format!("OK {coach_prop}"),
            "OK \"\\u0001x\\u0002Carlos Queiroz\\u0001\"",
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            "OK",
            "OK",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let c = BridgeContext {
            manager: 10,
            team: 20,
        };
        let live = client.read_coach_assignments(c).unwrap();
        assert_eq!(live.coaches.len(), 1);
        assert_eq!(live.coaches[0].person_id, 701);
        assert_eq!(live.coaches[0].internal_id, 8801);
        assert_eq!(live.coaches[0].name, "Carlos Queiroz");
        assert_eq!(live.coaches[0].categories.len(), 9);
        assert!(live.coaches[0].categories[4].is_assigned);
        assert_eq!(live.workloads.len(), 9);
        assert_eq!(live.best_stars.len(), 9);

        let plan = CoachAssignmentPlan {
            changes: vec![
                crate::types::CoachCategoryChange {
                    coach_internal_id: 8801,
                    coach_name: "Carlos Queiroz".into(),
                    cat_id: 4,
                    assign: false,
                },
                crate::types::CoachCategoryChange {
                    coach_internal_id: 8801,
                    coach_name: "Carlos Queiroz".into(),
                    cat_id: 5,
                    assign: true,
                },
            ],
            ..Default::default()
        };
        let summary = client.apply_coach_assignments(&plan).unwrap();
        assert_eq!(summary.applied, 2);
        let sent = &client.transport().sent;
        assert!(sent[3].starts_with(&format!("SENDJ {} FM.UI.TeamTrainingReference ", FmbIds::TR_EV_UNASSIGN_COACH)));
        assert!(sent[4].starts_with(&format!("SENDJ {} FM.UI.TeamTrainingReference ", FmbIds::TR_EV_ASSIGN_COACH)));
    }

    #[test]
    fn mentoring_groups_delete_descending_and_create() {
        let mg_list = dyn_ref(vec![dyn_entry(
            FmbIds::TR_KEY_MG_LIST,
            "System.Collections.Generic.List`1",
            json!([
                [FmbIds::REF_MENTORING_GROUP, {
                    "type": FmbIds::REF_MENTORING_GROUP,
                    "pairs": [[FmbIds::PAIR_MG_GROUP_KEY, 1]]
                }],
                [FmbIds::REF_MENTORING_GROUP, {
                    "type": FmbIds::REF_MENTORING_GROUP,
                    "pairs": [[FmbIds::PAIR_MG_GROUP_KEY, 3]]
                }],
            ]),
        )]);
        let players_list = json!([
            ["FM.UI.PersonReference", person_ref(501)],
            ["FM.UI.PersonReference", person_ref(502)],
            ["FM.UI.PersonReference", person_ref(503)],
        ]);
        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &format!("OK {players_list}"),
            "OK 1001\x1e1002\x1e1003",
            &format!("OK {mg_list}"),
            "OK ERR\x1eERR\x1eERR\x1eERR", // read_mentoring_groups fallback
            "OK", // delete extra group 3 first
            "OK", // write members on group 1
            "OK", // edit group 1
            "OK", // rename group 1
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let groups = vec![
            MentoringGroupRec {
                name: "Defenders".into(),
                unit: "DEF",
                members: vec![
                    crate::types::MentoringMember {
                        player_id: "u1001".into(),
                        player_name: "M".into(),
                        is_mentor: true,
                        age: 29,
                        prof: Some(18),
                        det: Some(16),
                    },
                    crate::types::MentoringMember {
                        player_id: "u1002".into(),
                        player_name: "Y1".into(),
                        is_mentor: false,
                        age: 18,
                        prof: None,
                        det: None,
                    },
                    crate::types::MentoringMember {
                        player_id: "u1003".into(),
                        player_name: "Y2".into(),
                        is_mentor: false,
                        age: 19,
                        prof: None,
                        det: None,
                    },
                ],
                reason: String::new(),
            },
            MentoringGroupRec {
                name: "TooSmall".into(),
                unit: "MID",
                members: vec![crate::types::MentoringMember {
                    player_id: "u1001".into(),
                    player_name: "M".into(),
                    is_mentor: true,
                    age: 29,
                    prof: None,
                    det: None,
                }],
                reason: String::new(),
            },
        ];

        let summary = client.apply_mentoring_groups(&groups, &[]).unwrap();
        assert_eq!(summary.applied, 1);
        assert_eq!(summary.skipped, 1);
        let sent = &client.transport().sent;
        // Deletes extra group 3 first (freeing its players), then updates existing group 1 in place.
        let mg1 = FmbIds::mentoring_group_pairs(BridgeContext { manager: 10, team: 20 }, 1);
        assert_eq!(
            sent[5],
            format!(
                "SENDJ {} FM.UI.TeamTrainingReference {} [\"SI.Core.DynamicNumber\",\"3\"]",
                FmbIds::TR_EV_MENTORING_DELETE,
                FmbIds::training_pairs(BridgeContext { manager: 10, team: 20 })
            )
        );
        assert!(sent[6].starts_with(&format!(
            "WRITE FM.UI.MentoringGroupReference|{mg1}|{} ",
            FmbIds::MG_PROP_MEMBERS
        )));
        assert!(sent[7].starts_with(&format!(
            "SENDJ {} FM.UI.MentoringGroupReference {mg1} ",
            FmbIds::MG_EV_EDIT
        )));
        assert!(sent[8].starts_with(&format!("SENDJ {} FM.UI.MentoringGroupReference ", FmbIds::MG_EV_RENAME)));
    }

    #[test]
    fn mentoring_groups_skip_replace_when_live_groups_match() {
        let refs = |ids: &[i64]| {
            Value::Array(
                ids.iter()
                    .map(|&id| json!(["FM.UI.PersonReference", person_ref(id)]))
                    .collect(),
            )
        };
        let run = |live_reply: String| {
            let mg_list = dyn_ref(vec![dyn_entry(
                FmbIds::TR_KEY_MG_LIST,
                "System.Collections.Generic.List`1",
                json!([[FmbIds::REF_MENTORING_GROUP, {
                    "type": FmbIds::REF_MENTORING_GROUP,
                    "pairs": [[FmbIds::PAIR_MG_GROUP_KEY, 1]]
                }]]),
            )]);
            let mock = MockTransport::from_replies(vec![
                "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
                &format!("OK {}", refs(&[501, 502, 503, 504])),
                "OK 1001\x1e1002\x1e1003\x1e1004",
                &format!("OK {mg_list}"),
                &live_reply,
                "OK", // write members
                "OK", // edit
                "OK", // rename
            ]);
            let mut client = FmbClient::new(mock, Lang::En);
            let members = ["u1001", "u1002", "u1003"]
                .map(|id| crate::types::MentoringMember {
                    player_id: id.into(),
                    player_name: "P".into(),
                    is_mentor: false,
                    age: 20,
                    prof: None,
                    det: None,
                })
                .to_vec();
            let groups = vec![MentoringGroupRec {
                name: "Defenders".into(),
                unit: "DEF",
                members,
                reason: String::new(),
            }];
            let summary = client.apply_mentoring_groups(&groups, &[]).unwrap();
            let writes = client
                .transport()
                .sent
                .iter()
                .filter(|s| s.starts_with("SENDJ ") || s.starts_with("WRITE "))
                .count();
            (summary.applied, writes)
        };

        assert_eq!(
            run(format!("OK {}\x1e{}", json!("Defenders"), refs(&[503, 501, 502]))),
            (1, 0),
            "matching live name and member set (in any order) must not be replaced"
        );
        assert_eq!(
            run(format!("OK {}\x1e{}", json!("Midfielders"), refs(&[503, 501, 502]))),
            (1, 3),
            "renamed live group must be updated in place (WRITE + EDIT + RENAME)"
        );
        assert_eq!(
            run(format!("OK {}\x1e{}", json!("Defenders"), refs(&[501, 502, 504]))),
            (1, 3),
            "changed live member set must be updated in place (WRITE + EDIT + RENAME)"
        );
        assert_eq!(
            run("OK ERR\x1eERR".into()),
            (1, 3),
            "unreadable live group must fall back to updating in place"
        );
    }

    #[test]
    fn read_mentoring_group_ids_falls_back_to_uikeys_for_team() {
        let c = BridgeContext {
            manager: 10,
            team: 20,
        };
        let empty_list = dyn_ref(vec![dyn_entry(
            FmbIds::TR_KEY_MG_LIST,
            "System.Collections.Generic.List`1",
            json!([]),
        )]);
        let uikeys = [
            "AAA BBB FM.UI.MentoringGroupReference|825307168=65;1198877028=99;1769566810=20;1835493732=3|1851878757",
            "CCC DDD FM.UI.MentoringGroupReference|825307168=65;1198877028=99;1769566810=20;1835493732=1|1851878757",
            "EEE FFF FM.UI.MentoringGroupReference|825307168=65;1198877028=99;1769566810=20;1835493732=1|1298233430",
            "GGG HHH FM.UI.MentoringGroupReference|825307168=65;1198877028=99;1769566810=777;1835493732=9|1851878757",
        ]
        .join("\x1e");
        let err_probe = format!("OK {}", vec!["ERR"; 60].join("\x1e"));
        let mock = MockTransport::from_replies(vec![
            &format!("OK {empty_list}"),
            &format!("OK {uikeys}"),
            &err_probe,
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        assert_eq!(client.read_mentoring_group_ids(c).unwrap(), vec![1, 3]);
    }

    #[test]
    fn read_mentoring_group_ids_probes_live_groups_when_uikeys_empty_and_drops_null() {
        let c = BridgeContext {
            manager: 10,
            team: 20,
        };
        let empty_list = dyn_ref(vec![dyn_entry(
            FmbIds::TR_KEY_MG_LIST,
            "System.Collections.Generic.List`1",
            json!([]),
        )]);
        // UIKEYS contains a stale deleted ID (2) and misses live groups 14 and 15.
        let stale_uikeys =
            "AAA BBB FM.UI.MentoringGroupReference|825307168=65;1198877028=99;1769566810=20;1835493732=2|1851878757";
        let mut probe_slots = vec!["null".to_string(); 60];
        probe_slots[0] = "\"Defenders 1\"".into();
        probe_slots[13] = "\"Attackers 1\"".into();
        probe_slots[14] = "\"Midfielders 1\"".into();
        let probe_reply = format!("OK {}", probe_slots.join("\x1e"));
        let mock = MockTransport::from_replies(vec![
            &format!("OK {empty_list}"),
            &format!("OK {stale_uikeys}"),
            &probe_reply,
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        assert_eq!(client.read_mentoring_group_ids(c).unwrap(), vec![1, 14, 15]);
    }

    #[test]
    fn delete_all_mentoring_groups_deletes_descending() {
        let c = BridgeContext {
            manager: 10,
            team: 20,
        };
        let empty_list = dyn_ref(vec![dyn_entry(
            FmbIds::TR_KEY_MG_LIST,
            "System.Collections.Generic.List`1",
            json!([]),
        )]);
        let uikeys = [
            "AAA BBB FM.UI.MentoringGroupReference|825307168=65;1198877028=99;1769566810=20;1835493732=2|1851878757",
            "CCC DDD FM.UI.MentoringGroupReference|825307168=65;1198877028=99;1769566810=20;1835493732=5|1851878757",
        ]
        .join("\x1e");
        let err_probe = format!("OK {}", vec!["ERR"; 60].join("\x1e"));
        let mock = MockTransport::from_replies(vec![
            &format!("OK {empty_list}"),
            &format!("OK {uikeys}"),
            &err_probe,
            "OK",
            "OK",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let summary = client.delete_all_mentoring_groups(c).unwrap();
        assert_eq!(summary.applied, 2);
        let sends: Vec<&str> = client
            .transport()
            .sent
            .iter()
            .filter(|s| s.starts_with("SENDJ "))
            .map(String::as_str)
            .collect();
        let tp = FmbIds::training_pairs(c);
        assert_eq!(
            sends,
            vec![
                format!("SENDJ {} FM.UI.TeamTrainingReference {tp} [\"SI.Core.DynamicNumber\",\"5\"]", FmbIds::TR_EV_MENTORING_DELETE),
                format!("SENDJ {} FM.UI.TeamTrainingReference {tp} [\"SI.Core.DynamicNumber\",\"2\"]", FmbIds::TR_EV_MENTORING_DELETE),
            ]
        );
    }

    #[test]
    fn mentoring_groups_all_skipped_returns_without_writing() {
        let refs = json!([
            ["FM.UI.PersonReference", person_ref(501)],
            ["FM.UI.PersonReference", person_ref(502)],
        ]);
        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &format!("OK {refs}"),
            "OK 1001\x1e1002",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let groups = vec![MentoringGroupRec {
            name: "Unresolved".into(),
            unit: "DEF",
            members: ["u9001", "u9002", "u9003"]
                .map(|id| crate::types::MentoringMember {
                    player_id: id.into(),
                    player_name: "P".into(),
                    is_mentor: false,
                    age: 20,
                    prof: None,
                    det: None,
                })
                .to_vec(),
            reason: String::new(),
        }];
        let summary = client.apply_mentoring_groups(&groups, &[]).unwrap();
        assert_eq!(summary.applied, 0);
        assert_eq!(summary.skipped, 1);
        assert!(summary.notes[0].contains("< 3 resolved players"));
        assert!(
            client
                .transport()
                .sent
                .iter()
                .all(|s| !s.starts_with("SENDJ ")),
            "must not delete existing groups when every target is skipped"
        );
    }

    #[test]
    fn mentoring_persons_of_uses_eligible_prop_and_falls_back() {
        let c = BridgeContext {
            manager: 10,
            team: 20,
        };
        let eligible_reply = dyn_ref(vec![dyn_entry(
            FmbIds::TR_KEY_MG_ELIGIBLE,
            "System.Collections.Generic.List`1",
            json!([
                [FmbIds::REF_PERSON, person_ref(701)],
                [FmbIds::REF_PERSON, person_ref(702)],
            ]),
        )]);
        let mg_list = dyn_ref(vec![dyn_entry(
            FmbIds::TR_KEY_MG_LIST,
            "System.Collections.Generic.List`1",
            json!([[FmbIds::REF_MENTORING_GROUP, {
                "type": FmbIds::REF_MENTORING_GROUP,
                "pairs": [[FmbIds::PAIR_MG_GROUP_KEY, 1]]
            }]]),
        )]);
        let active_members = json!([
            [FmbIds::REF_PERSON, person_ref(703)],
            [FmbIds::REF_PERSON, person_ref(704)],
            [FmbIds::REF_PERSON, person_ref(705)],
        ]);
        let mock = MockTransport::from_replies(vec![
            &format!("OK {eligible_reply}"),
            &format!("OK {mg_list}"),
            &format!("OK \"Defenders 1\"\x1e{active_members}"),
            "OK 2001\x1e2002\x1e2003\x1e2004\x1e2005",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let map = client.mentoring_persons_of(c).unwrap();
        assert_eq!(map.get("2001"), Some(&701));
        assert_eq!(map.get("2002"), Some(&702));
        // Players already assigned to an active mentoring group are unioned back in.
        assert_eq!(map.get("2003"), Some(&703));
        assert_eq!(map.get("2004"), Some(&704));
        assert_eq!(map.get("2005"), Some(&705));
        assert!(
            client.transport().sent[0].contains(&FmbIds::TR_PROP_MENTORING_PLAYERS.to_string()),
            "should query TR_PROP_MENTORING_PLAYERS first"
        );

        let empty_eligible = dyn_ref(vec![dyn_entry(
            FmbIds::TR_KEY_MG_ELIGIBLE,
            "System.Collections.Generic.List`1",
            json!([]),
        )]);
        let empty_mg_list = dyn_ref(vec![dyn_entry(
            FmbIds::TR_KEY_MG_LIST,
            "System.Collections.Generic.List`1",
            json!([]),
        )]);
        let null_probe = format!("OK {}", vec!["null"; 60].join("\x1e"));
        let fallback_players = json!([[FmbIds::REF_PERSON, person_ref(801)]]);
        let fallback_mock = MockTransport::from_replies(vec![
            &format!("OK {empty_eligible}"),
            &format!("OK {empty_mg_list}"),
            "OK ",
            &null_probe,
            &format!("OK {fallback_players}"),
            "OK 3001",
        ]);
        let mut fallback_client = FmbClient::new(fallback_mock, Lang::En);
        let fallback_map = fallback_client.mentoring_persons_of(c).unwrap();
        assert_eq!(fallback_map.get("3001"), Some(&801));
        assert!(
            fallback_client
                .transport()
                .sent
                .iter()
                .any(|s| s.contains(&FmbIds::PROP_TRAINING_PLAYERS.to_string())),
            "should fall back to PROP_TRAINING_PLAYERS when eligible list and active groups are empty"
        );
    }

    #[test]
    fn apply_mentoring_groups_discovers_non_sequential_monotonic_ids() {
        let c = BridgeContext {
            manager: 10,
            team: 20,
        };
        let empty_list = dyn_ref(vec![dyn_entry(
            FmbIds::TR_KEY_MG_LIST,
            "System.Collections.Generic.List`1",
            json!([]),
        )]);
        let probe_with = |live: &[(usize, &str)]| {
            let mut slots = vec!["null".to_string(); 60];
            for &(id, name) in live {
                slots[id - 1] = format!("\"{name}\"");
            }
            format!("OK {}", slots.join("\x1e"))
        };
        let g1_members = json!([
            [FmbIds::REF_PERSON, person_ref(501)],
            [FmbIds::REF_PERSON, person_ref(502)],
            [FmbIds::REF_PERSON, person_ref(503)],
        ]);
        let mock = MockTransport::from_replies(vec![
            // Initial read_mentoring_group_ids -> [1]
            &format!("OK {empty_list}"),
            "OK ",
            &probe_with(&[(1, "Defenders 1")]),
            // read_mentoring_groups([1]) -> exact match for Defenders 1
            &format!("OK \"Defenders 1\"\x1e{g1_members}"),
            // Create Midfielders 1: TR_EV_MENTORING_ADD -> FM allocates monotonic ID 14 (not 2!)
            "OK",
            &format!("OK {empty_list}"),
            "OK ",
            &probe_with(&[(1, "Defenders 1"), (14, "Group 2")]),
            "OK", // WRITE members on 14
            "OK", // SENDJ 64 on 14
            "OK", // SENDJ 74 on 14
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let mk_group = |name: &str, uids: [&str; 3]| MentoringGroupRec {
            name: name.into(),
            unit: "DEF",
            members: uids
                .map(|id| crate::types::MentoringMember {
                    player_id: id.into(),
                    player_name: "P".into(),
                    is_mentor: false,
                    age: 20,
                    prof: None,
                    det: None,
                })
                .to_vec(),
            reason: String::new(),
        };
        let uid_map: HashMap<String, i64> = [
            ("1001", 501),
            ("1002", 502),
            ("1003", 503),
            ("1004", 504),
            ("1005", 505),
            ("1006", 506),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        let groups = vec![
            mk_group("Defenders 1", ["u1001", "u1002", "u1003"]),
            mk_group("Midfielders 1", ["u1004", "u1005", "u1006"]),
        ];

        let summary = client
            .apply_mentoring_groups_with_map(c, &groups, &[], &uid_map)
            .unwrap();
        assert_eq!(summary.applied, 2);
        let mg14 = FmbIds::mentoring_group_pairs(c, 14);
        let writes: Vec<&str> = client
            .transport()
            .sent
            .iter()
            .filter(|s| s.starts_with("WRITE ") || s.starts_with("SENDJ "))
            .map(String::as_str)
            .collect();
        // Group 1 was kept untouched; new group wrote directly to discovered ID 14 (never ID 2).
        assert_eq!(writes.len(), 4, "{writes:?}");
        assert!(writes[1].contains(&mg14), "WRITE must target ID 14: {}", writes[1]);
        assert!(writes[2].contains(&mg14), "EDIT must target ID 14: {}", writes[2]);
        assert!(writes[3].contains(&mg14), "RENAME must target ID 14: {}", writes[3]);
    }

    #[test]
    fn player_person_id_resolves_meta_and_prefixed_ids() {
        let map = HashMap::from([("12345".to_string(), 900_i64)]);
        let mut p = Player {
            id: "u12345".into(),
            ..Default::default()
        };
        assert_eq!(player_person_id(&p, &map), Some(900));

        p.id = "other".into();
        p.meta.uid = Some(" 12345 ".into());
        assert_eq!(player_person_id(&p, &map), Some(900));

        p.meta.uid = None;
        p.id = "99999".into();
        assert_eq!(player_person_id(&p, &map), None);
    }

    #[test]
    fn calendar_read_and_apply_handles_u32_high_event_ids_and_match_days() {
        let slot = |idx: i32, can_edit: bool, sess: Option<i32>, name: &str, has_match_team: bool| {
            let mut entries = vec![
                dyn_num(FmbIds::CAL_KEY_SLOT_IDX, idx),
                dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, can_edit),
                dyn_str(FmbIds::CAL_KEY_SESSION_NAME, name),
                dyn_num(FmbIds::CAL_KEY_CAT_ID, 0),
            ];
            if let Some(sid) = sess {
                entries.push(dyn_num(FmbIds::CAL_KEY_SESSION_ID, sid));
            }
            if has_match_team {
                entries.push(dyn_entry(
                    FmbIds::CAL_KEY_MATCH_TEAM,
                    FmbIds::REF_TEAM,
                    team_ref(99),
                ));
            }
            json!(["SI.Bindable.DynamicReference", dyn_ref(entries)])
        };
        let cal_days = json!([
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_str(FmbIds::CAL_KEY_DATE, "2026-09-07"),
                dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Monday"),
                dyn_entry(FmbIds::CAL_KEY_SLOTS, "System.Collections.Generic.List`1", json!([
                    slot(0, true, Some(300), "Rest", false),
                    slot(1, true, Some(200), "Individual Development", false),
                    slot(2, false, Some(300), "Rest", false),
                ])),
            ])],
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_str(FmbIds::CAL_KEY_DATE, "2026-09-08"),
                dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Tuesday"),
                dyn_entry(FmbIds::CAL_KEY_SLOTS, "System.Collections.Generic.List`1", json!([
                    slot(0, false, None, "Match vs Porto", true),
                    slot(1, false, Some(300), "Rest", false),
                    slot(2, false, Some(300), "Rest", false),
                ])),
            ])],
        ]);

        let mock = MockTransport::from_replies(vec![
            &format!("OK {cal_days}"),
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            "OK", // begin
            "OK", // select
            "OK", // confirm (3824478846 > i32::MAX)
            "OK", // commit (4108082463 > i32::MAX)
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let c = BridgeContext {
            manager: 10,
            team: 20,
        };
        let days = client.read_training_calendar(c).unwrap();
        assert_eq!(days.len(), 2);
        assert!(!days[0].is_match_day);
        assert!(days[1].is_match_day);

        let summary = client
            .apply_calendar_edits(
                &[CalendarSlotEdit {
                    date: "2026-09-07".into(),
                    slot_idx: 0,
                    current_session_id: 300,
                    new_session_id: 1,
                }],
                |_| {},
            )
            .unwrap();
        assert_eq!(summary.applied, 1);
        let sent = &client.transport().sent;
        assert!(sent[2].starts_with(&format!("SENDJ {} ", FmbIds::CAL_EV_BEGIN_WEEK_EDIT)));
        assert!(sent[3].starts_with(&format!("SENDJ {} ", FmbIds::CAL_EV_SELECT_SESSION)));
        assert!(sent[4].starts_with("SENDJ 3824478846 "));
        assert!(sent[5].starts_with("SENDJ 4108082463 "));

        // Empty calendar (both READAT auto and fallback READ) -> bilingual BridgeError::State.
        let mock_empty = MockTransport::from_replies(vec!["OK []", "OK []"]);
        let mut client_empty = FmbClient::new(mock_empty, Lang::Pt);
        let err = client_empty.read_training_calendar(c).unwrap_err();
        assert!(matches!(err, BridgeError::State(_)));
        assert!(err.to_string().contains("Calendário"));
    }

    #[test]
    fn individual_training_mutates_in_place_and_skips_unchanged_or_missing() {
        let focus_rec = dyn_ref(vec![
            dyn_entry(
                FmbIds::PT_KEY_FOCUS_CUR,
                "SI.Bindable.DynamicReference",
                dyn_ref(vec![
                    dyn_num(FmbIds::KEY_NUMBER, -1),
                    dyn_str(FmbIds::KEY_PAYLOAD, "None"),
                ]),
            ),
            dyn_entry(
                FmbIds::PT_KEY_CTX,
                "SI.Bindable.DynamicReference",
                dyn_ref(vec![
                    dyn_entry(
                        FmbIds::REF_TEAM_TRAINING_TEAM,
                        "SI.Bindable.DynamicReference",
                        dyn_ref(vec![dyn_num(FmbIds::KEY_PERSON_ID, 20)]),
                    ),
                    dyn_entry(
                        FmbIds::PT_KEY_STAFF,
                        "SI.Bindable.DynamicReference",
                        dyn_ref(vec![dyn_num(FmbIds::KEY_PERSON_ID, 777)]),
                    ),
                ]),
            ),
        ]);
        let oop_rec = dyn_ref(vec![dyn_entry(
            FmbIds::PT_KEY_OOP_CUR,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![
                dyn_num(FmbIds::KEY_NUMBER, -11),
                dyn_str(FmbIds::KEY_PAYLOAD, "Central Midfielder"),
            ]),
        )]);
        let pos_rec = dyn_ref(vec![dyn_entry(
            FmbIds::PT_KEY_POS_CUR,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![
                dyn_str(FmbIds::KEY_PAYLOAD, "Playing Position"),
                dyn_entry(
                    FmbIds::KEY_NUMBER,
                    "SI.Bindable.DynamicReference",
                    dyn_ref(vec![
                        dyn_num(FmbIds::PT_KEY_POS_BIT, 1024),
                        dyn_str(FmbIds::KEY_PAYLOAD, "Central Midfielder"),
                        dyn_num(FmbIds::KEY_NUMBER, 1_048_576),
                    ]),
                ),
            ]),
        )]);

        let players_list = json!([["FM.UI.PersonReference", person_ref(501)]]);
        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &format!("OK {players_list}"),
            "OK 1001",
            // One batched READ: focus, OOP, position in that order.
            &format!("OK {focus_rec}\x1e{oop_rec}\x1e{pos_rec}"),
            "OK", // focus changed (-1 -> 13)
            // oop already -11 -> no SENDJ!
            "OK", // pos/role changed (b2b)
            "OK", // intensity sent with extracted staff_id 777
        ]);

        let mut client = FmbClient::new(mock, Lang::En);
        let squad = vec![
            make_player("p1", "1001", "Mid Star", Foot::R, &[]),
            make_player("p2", "9999", "Missing Player", Foot::R, &[]),
        ];
        let recs = vec![
            IndividualTrainingRec {
                player_id: "p1".into(),
                player_name: "Mid Star".into(),
                is_starter: true,
                slot_code: "MCL".into(),
                ip_role_id: "b2b",
                oop_role_id: "cm_oop",
                oop_training_id: -11,
                oop_training_label: "Central Midfielder",
                focus_id: 13,
                focus_en: "Chance Conversion",
                focus_pt: "Finalização de Oportunidades",
                focus_attrs: vec![],
                intensity: TrainingIntensity::Double,
                reason: String::new(),
                dev_advice: None,
                feedback_note: None,
            },
            IndividualTrainingRec {
                player_id: "p2".into(),
                player_name: "Missing Player".into(),
                is_starter: false,
                slot_code: "GK".into(),
                ip_role_id: "gk_ip",
                oop_role_id: "gk_oop",
                oop_training_id: 50,
                oop_training_label: "None",
                focus_id: -1,
                focus_en: "None",
                focus_pt: "Nenhum",
                focus_attrs: vec![],
                intensity: TrainingIntensity::Automatic,
                reason: String::new(),
                dev_advice: None,
                feedback_note: None,
            },
        ];

        let summary = client.apply_individual_training(&recs, &squad, |_| {}).unwrap();
        assert_eq!(summary.applied, 1);
        assert_eq!(summary.skipped, 1);
        let sent = &client.transport().sent;
        // OOP was already -11 -> not sent.
        assert!(sent.iter().all(|c| !c.starts_with(&format!("SENDJ {} ", FmbIds::TR_EV_PLAYER_OOP))));
        // Focus preserves PT_KEY_CTX in-place.
        let focus_send = sent
            .iter()
            .find(|c| c.starts_with(&format!("SENDJ {} ", FmbIds::TR_EV_PLAYER_FOCUS)))
            .unwrap();
        assert!(focus_send.contains("1702257780") && focus_send.contains("\"Chance Conversion\""));
        // Pos uses base MC (1024, not MCL) + b2b bits (65536).
        let pos_send = sent
            .iter()
            .find(|c| c.starts_with(&format!("SENDJ {} ", FmbIds::TR_EV_PLAYER_POS)))
            .unwrap();
        assert!(pos_send.contains("\"1024\"") && pos_send.contains("\"65536\""));
        // Intensity uses extracted staff_id 777 and 5-entry DynamicReference.
        let int_send = sent
            .iter()
            .find(|c| c.starts_with(&format!("SENDJ {} ", FmbIds::TR_EV_PLAYER_INTENSITY)))
            .unwrap();
        assert!(int_send.contains("777") && int_send.contains("\"Double Intensity\""));
    }

    #[test]
    fn read_player_training_returns_complaints_and_leaves_out_untrainable_players() {
        let current = |key: i64, id: i32| {
            dyn_ref(vec![dyn_entry(
                key,
                "SI.Bindable.DynamicReference",
                dyn_ref(vec![dyn_num(FmbIds::KEY_NUMBER, id)]),
            )])
        };
        let happiness = |texts: &[&str]| {
            let list: Vec<Value> = texts.iter().map(|t| json!(["System.String", t])).collect();
            json!({"type": "SI.Bindable.DynamicReference",
                   "entries": [[FmbIds::KEY_HAPPINESS_NEGATIVES, "List", list]]})
        };
        let reply = |focus: i32, oop: i32, happy: String| {
            let (focus, oop) = (
                current(FmbIds::PT_KEY_FOCUS_CUR, focus),
                current(FmbIds::PT_KEY_OOP_CUR, oop),
            );
            format!("{focus}\x1e{oop}\x1e{happy}")
        };
        let week = json!({"type": "SI.Bindable.DynamicReference",
            "entries": [[FmbIds::CAL_WEEK_KEY_START_DATE, "FM.GamePlugin.GameDate", "2029-04-30"]]});
        let weeks = json!([["SI.Bindable.DynamicReference", week]]);
        // Texts as FM27 27.2.1 returns them.
        let unhappy = happiness(&[
            "Unhappy with training overall",
            "Feels the individual Out of Possession training he has been assigned to work on is not going to produce any more results",
            "Had felt the individual training he had been assigned was not going to produce any more results",
        ])
        .to_string();
        let persons = json!([
            ["FM.UI.PersonReference", person_ref(501)],
            ["FM.UI.PersonReference", person_ref(502)],
            ["FM.UI.PersonReference", person_ref(503)]
        ]);
        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &format!("OK {persons}"),
            "OK 1001\x1e1002\x1e1003",
            // 1002 has no focus set and no readable happiness; 1003 is out on loan (FM reports -2).
            &format!(
                "OK {}\x1e{}\x1e{}",
                reply(9, 4, unhappy),
                reply(-1, 50, "null".into()),
                reply(-2, 50, "null".into())
            ),
            &format!("OK {weeks}"),
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let player = |id: &str, uid: &str| Player {
            id: id.into(),
            uniq: Some(uid.into()),
            ..Player::default()
        };
        let squad = [
            player("p1", "1001"),
            player("p2", "1002"),
            player("p3", "1003"),
            player("p4", "9999"),
        ];

        let live = client.read_player_training(&squad).unwrap();
        assert_eq!(live.day, Some(crate::planning::training::ymd_to_days(2029, 4, 30)));
        let training = |focus_id, oop_id, complaints| LivePlayerTraining {
            focus_id,
            oop_id: Some(oop_id),
            complaints,
        };
        let oop_only = Some([TrainingComplaint::OopRole].into());
        assert_eq!(
            live.players,
            HashMap::from([
                ("p1".to_string(), training(9, 4, oop_only)),
                ("p2".to_string(), training(-1, 50, None)),
            ])
        );
    }

    #[test]
    fn individual_training_skips_writes_when_all_props_match() {
        let focus_rec = dyn_ref(vec![dyn_entry(
            FmbIds::PT_KEY_FOCUS_CUR,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![dyn_num(FmbIds::KEY_NUMBER, 13)]),
        )]);
        let oop_rec = dyn_ref(vec![dyn_entry(
            FmbIds::PT_KEY_OOP_CUR,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![dyn_num(FmbIds::KEY_NUMBER, -11)]),
        )]);
        let pos_rec = dyn_ref(vec![dyn_entry(
            FmbIds::PT_KEY_POS_CUR,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![
                dyn_str(FmbIds::KEY_PAYLOAD, "Playing Position"),
                dyn_entry(
                    FmbIds::KEY_NUMBER,
                    "SI.Bindable.DynamicReference",
                    dyn_ref(vec![
                        dyn_num(FmbIds::PT_KEY_POS_BIT, 1024),
                        dyn_str(FmbIds::KEY_PAYLOAD, "Central Midfielder"),
                        dyn_num(FmbIds::KEY_NUMBER, 65536),
                    ]),
                ),
            ]),
        )]);
        let players_list = json!([["FM.UI.PersonReference", person_ref(501)]]);
        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &format!("OK {players_list}"),
            "OK 1001",
            &format!("OK {focus_rec}\x1e{oop_rec}\x1e{pos_rec}"),
            "OK", // only intensity is written
        ]);

        let mut client = FmbClient::new(mock, Lang::En);
        let squad = vec![make_player("p1", "1001", "Mid Star", Foot::R, &[])];
        let recs = vec![IndividualTrainingRec {
            player_id: "p1".into(),
            player_name: "Mid Star".into(),
            is_starter: true,
            slot_code: "MCL".into(),
            ip_role_id: "b2b",
            oop_role_id: "cm_oop",
            oop_training_id: -11,
            oop_training_label: "Central Midfielder",
            focus_id: 13,
            focus_en: "Chance Conversion",
            focus_pt: "Finalização de Oportunidades",
            focus_attrs: vec![],
            intensity: TrainingIntensity::Double,
            reason: String::new(),
            dev_advice: None,
            feedback_note: None,
        }];

        let summary = client
            .apply_individual_training(&recs, &squad, |_| {})
            .unwrap();
        assert_eq!(summary.applied, 1);
        let sent = &client.transport().sent;
        let training_reads = sent
            .iter()
            .filter(|c| c.starts_with("READ ") && c.contains("PlayerTrainingReference|"))
            .count();
        assert_eq!(training_reads, 1);
        let writes: Vec<&String> = sent.iter().filter(|c| c.starts_with("SENDJ ")).collect();
        assert_eq!(writes.len(), 1);
        assert!(writes[0].starts_with(&format!("SENDJ {} ", FmbIds::TR_EV_PLAYER_INTENSITY)));
    }

    #[test]
    fn calendar_fallback_reads_overview_and_ignores_match_prep_and_review_names() {
        let slot = |idx: i32, can_edit: bool, sid: i32, name: &str| {
            json!(["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_num(FmbIds::CAL_KEY_SLOT_IDX, idx),
                dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, can_edit),
                dyn_num(FmbIds::CAL_KEY_SESSION_ID, sid),
                dyn_str(FmbIds::CAL_KEY_SESSION_NAME, name),
                dyn_num(FmbIds::CAL_KEY_CAT_ID, 1),
            ])])
        };
        let mon = dyn_ref(vec![
            dyn_str(FmbIds::CAL_KEY_DATE, "2026-09-14"),
            dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Monday"),
            dyn_entry(FmbIds::CAL_KEY_SLOTS, "System.Collections.Generic.List`1", json!([
                slot(0, true, 109, "Match Preparation"),
                slot(1, true, 106, "Match Review"),
                slot(2, false, 300, "Rest"),
            ])),
        ]);
        let tue = dyn_ref(vec![
            dyn_str(FmbIds::CAL_KEY_DATE, "2026-09-15"),
            dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Tuesday"),
            dyn_entry(FmbIds::CAL_KEY_SLOTS, "System.Collections.Generic.List`1", json!([
                json!(["SI.Bindable.DynamicReference", dyn_ref(vec![
                    dyn_num(FmbIds::CAL_KEY_SLOT_IDX, 0),
                    dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, false),
                    dyn_num(FmbIds::CAL_KEY_SLOT_KIND, FmbIds::CAL_SLOT_KIND_MATCH),
                    dyn_str(FmbIds::CAL_KEY_SESSION_NAME, "Premier League"),
                ])]),
            ])),
        ]);
        let weeks_overview = json!([
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_str(FmbIds::CAL_WEEK_KEY_START_DATE, "2026-09-14"),
                dyn_entry(FmbIds::CAL_WEEK_DAY_KEYS[0], "SI.Bindable.DynamicReference", mon),
                dyn_entry(FmbIds::CAL_WEEK_DAY_KEYS[1], "SI.Bindable.DynamicReference", tue),
            ])]
        ]);

        let mock = MockTransport::from_replies(vec![
            "OK []",
            &format!("OK {weeks_overview}"),
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let c = BridgeContext { manager: 10, team: 20 };
        let days = client.read_training_calendar(c).unwrap();
        assert_eq!(days.len(), 2);
        assert_eq!(days[0].date, "2026-09-14");
        assert!(!days[0].is_match_day, "Match Preparation/Review must NOT mark day as match day");
        assert!(days[1].is_match_day, "CAL_SLOT_KIND_MATCH (1001) must mark day as match day");
        assert!(client.transport().sent[0].starts_with("READAT auto "));
        assert!(client.transport().sent[1].contains(&FmbIds::CAL_PROP_WEEKS_OVERVIEW.to_string()));
    }

    #[test]
    fn apply_calendar_edits_retries_unconfirmed_slot_once() {
        let day_with_slot0 = |sid: i32| {
            json!([
                ["SI.Bindable.DynamicReference", dyn_ref(vec![
                    dyn_str(FmbIds::CAL_KEY_DATE, "2026-09-07"),
                    dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Monday"),
                    dyn_entry(FmbIds::CAL_KEY_SLOTS, "System.Collections.Generic.List`1", json!([
                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_num(FmbIds::CAL_KEY_SLOT_IDX, 0),
                            dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, true),
                            dyn_num(FmbIds::CAL_KEY_SESSION_ID, sid),
                            dyn_str(FmbIds::CAL_KEY_SESSION_NAME, "Sess"),
                            dyn_num(FmbIds::CAL_KEY_CAT_ID, 0),
                        ])],
                    ])),
                ])]
            ])
        };

        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            "OK", // initial begin
            "OK", // initial select
            "OK", // initial confirm
            "OK", // initial commit
            &format!("OK {}", day_with_slot0(300)), // poll 1 still shows 300!
            &format!("OK {}", day_with_slot0(300)), // poll 2 still shows 300!
            &format!("OK {}", day_with_slot0(300)), // poll 3 still shows 300!
            "OK", // retry begin
            "OK", // retry select
            "OK", // retry confirm
            "OK", // retry commit
            &format!("OK {}", day_with_slot0(1)), // recheck shows 1!
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let summary = client
            .apply_calendar_edits(
                &[CalendarSlotEdit {
                    date: "2026-09-07".into(),
                    slot_idx: 0,
                    current_session_id: 300,
                    new_session_id: 1,
                }],
                |_| {},
            )
            .unwrap();
        assert_eq!(summary.applied, 1);
        assert_eq!(summary.failed, 0);
        let sends: Vec<&String> = client
            .transport()
            .sent
            .iter()
            .filter(|s| s.starts_with("SENDJ "))
            .collect();
        assert_eq!(sends.len(), 8, "expected initial 4 + retry 4 SENDJs: {sends:?}");
    }

    #[test]
    fn apply_calendar_edits_stops_polling_once_slot_confirmed() {
        let day_with_slot0 = |sid: i32| {
            json!([[
                "SI.Bindable.DynamicReference",
                dyn_ref(vec![
                    dyn_str(FmbIds::CAL_KEY_DATE, "2026-09-07"),
                    dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Monday"),
                    dyn_entry(
                        FmbIds::CAL_KEY_SLOTS,
                        "System.Collections.Generic.List`1",
                        json!([[
                            "SI.Bindable.DynamicReference",
                            dyn_ref(vec![
                                dyn_num(FmbIds::CAL_KEY_SLOT_IDX, 0),
                                dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, true),
                                dyn_num(FmbIds::CAL_KEY_SESSION_ID, sid),
                                dyn_str(FmbIds::CAL_KEY_SESSION_NAME, "Sess"),
                                dyn_num(FmbIds::CAL_KEY_CAT_ID, 0),
                            ])
                        ],])
                    ),
                ])
            ]])
        };

        // Poll 1 still shows 300, poll 2 shows 1: no retry, so exactly 4 SENDJs.
        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            "OK",
            "OK",
            "OK",
            "OK",
            &format!("OK {}", day_with_slot0(300)),
            &format!("OK {}", day_with_slot0(1)),
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let summary = client
            .apply_calendar_edits(
                &[CalendarSlotEdit {
                    date: "2026-09-07".into(),
                    slot_idx: 0,
                    current_session_id: 300,
                    new_session_id: 1,
                }],
                |_| {},
            )
            .unwrap();
        assert_eq!(summary.applied, 1);
        assert_eq!(summary.failed, 0);
        let sends = client
            .transport()
            .sent
            .iter()
            .filter(|s| s.starts_with("SENDJ "))
            .count();
        assert_eq!(sends, 4);
    }

    #[test]
    fn read_fm_schedules_parses_custom_first_then_builtin_and_skips_actions() {
        let sched_desc = |is_custom: bool, cat_id: i64, match_var: i64, sub_var: i64, uid: i64, name: &str| {
            dyn_ref(vec![
                dyn_num(FmbIds::SCHED_KEY_TYPE, 0),
                dyn_bool(FmbIds::SCHED_KEY_IS_CUSTOM, is_custom),
                dyn_num(FmbIds::SCHED_KEY_BUILTIN_CAT, cat_id),
                dyn_num(FmbIds::SCHED_KEY_MATCH_COUNT, match_var),
                dyn_num(FmbIds::SCHED_KEY_SUB_VARIANT, sub_var),
                dyn_num(FmbIds::SCHED_KEY_UID, uid),
                dyn_entry(FmbIds::SCHED_KEY_DESC, "null", Value::Null),
                dyn_str(FmbIds::SCHED_KEY_NAME, name),
            ])
        };

        let raw_list = json!([
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                    dyn_str(FmbIds::KEY_PAYLOAD, "Attacking"),
                    dyn_num(FmbIds::KEY_NUMBER, 1),
                ])),
                dyn_entry(FmbIds::SCHED_KEY_CHILDREN, "System.Collections.Generic.List`1", json!([
                    ["SI.Bindable.DynamicReference", dyn_ref(vec![
                        dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_str(FmbIds::KEY_PAYLOAD, "Direct Counter-Attack"),
                            dyn_num(FmbIds::KEY_NUMBER, 10),
                        ])),
                        dyn_entry(FmbIds::SCHED_KEY_CHILDREN, "System.Collections.Generic.List`1", json!([
                            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                dyn_str(FmbIds::KEY_PAYLOAD, "1 match"),
                                dyn_entry(FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", sched_desc(false, 1, 1, 0, 1001, "1 match")),
                            ])],
                        ])),
                    ])],
                ])),
            ])],
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                    dyn_str(FmbIds::KEY_PAYLOAD, "Custom Schedules"),
                    dyn_num(FmbIds::KEY_NUMBER, 7),
                ])),
                dyn_entry(FmbIds::SCHED_KEY_CHILDREN, "System.Collections.Generic.List`1", json!([
                    ["SI.Bindable.DynamicReference", dyn_ref(vec![
                        dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_str(FmbIds::KEY_PAYLOAD, "Load"),
                        ])),
                    ])],
                    ["SI.Bindable.DynamicReference", dyn_ref(vec![
                        dyn_str(FmbIds::KEY_PAYLOAD, "My Meta Schedule"),
                        dyn_entry(FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", sched_desc(true, 0, 1, 0, 9001, "My Meta Schedule")),
                    ])],
                ])),
            ])],
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                    dyn_str(FmbIds::KEY_PAYLOAD, "Delete Schedule"),
                    dyn_num(FmbIds::KEY_NUMBER, -1),
                ])),
            ])],
        ]);

        let mock = MockTransport::from_replies(vec![&format!("OK {raw_list}")]);
        let mut client = FmbClient::new(mock, Lang::En);
        let c = BridgeContext { manager: 10, team: 20 };
        assert_eq!(
            FmbIds::custom_schedule_pairs(c),
            "825307168=26;1198877028=1;1214805357=10;1415930221=20"
        );
        assert_eq!(
            FmbIds::calendar_general_pairs(c),
            "825241632=0;825307168=9;1198877028=1;1214805357=10;1415930221=20"
        );

        let schedules = client.read_fm_schedules(c).unwrap();
        assert_eq!(schedules.len(), 2);
        // Custom comes first even though it appeared after built-in in the raw list.
        assert!(schedules[0].is_custom);
        assert_eq!(schedules[0].uid, 9001);
        assert_eq!(schedules[0].name, "My Meta Schedule");
        assert!(!schedules[1].is_custom);
        assert_eq!(schedules[1].uid, 1001);
        assert_eq!(schedules[1].name, "Direct Counter-Attack (1 match)");
    }

    #[test]
    fn calendar_week_schedule_record_matches_verified_shape() {
        let sched = BridgeFmSchedule {
            uid: 9001,
            name: "My Meta Schedule".into(),
            category: "Custom Schedules".into(),
            is_custom: true,
            builtin_cat_id: 0,
            match_variant: 1,
            sub_variant: 2,
            description: Some("Ignored in payload".into()),
        };
        let rec = calendar_week_schedule_record("2026-08-10", &sched, None);
        assert_eq!(
            FmbIds::CAL_KEY_DATE,
            1_131_498_817
        );
        let entries = rec.get("entries").unwrap().as_array().unwrap();
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0], json!([1131498817, "FM.GamePlugin.GameDate", "2026-08-10"]));
        assert_eq!(entries[2], json!([1698255955, "null", null]));
        let desc = FmbClient::<MockTransport>::field(Some(&rec), FmbIds::CAL_SCHED_KEY_DESCRIPTOR);
        assert_eq!(
            FmbClient::<MockTransport>::bool_val(FmbClient::<MockTransport>::field(desc, FmbIds::SCHED_KEY_IS_CUSTOM)),
            Some(true)
        );
        assert_eq!(
            FmbClient::<MockTransport>::num_i64(FmbClient::<MockTransport>::field(desc, FmbIds::SCHED_KEY_UID)),
            Some(9001)
        );
        assert_eq!(
            FmbClient::<MockTransport>::field(desc, FmbIds::SCHED_KEY_DESC),
            Some(&Value::Null)
        );
    }

    #[test]
    fn read_season_fixtures_parses_months_fixtures_comps_and_dedups() {
        let months = json!([
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_str(FmbIds::KEY_PAYLOAD, "July 2026"),
                dyn_num(FmbIds::KEY_NUMBER, 0),
            ])],
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_str(FmbIds::KEY_PAYLOAD, "August 2026"),
                dyn_num(FmbIds::KEY_NUMBER, 1),
            ])],
        ]);
        let overview = json!([
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_str(FmbIds::CAL_WEEK_KEY_START_DATE, "2026-07-06"),
                dyn_entry(FmbIds::CAL_WEEK_DAY_KEYS[0], "SI.Bindable.DynamicReference", dyn_ref(vec![
                    dyn_str(FmbIds::CAL_KEY_DATE, "2026-07-08"),
                    dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Wednesday"),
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
        ]);
        let fx_ref = |fid: i64, home: i64, away: i64| {
            json!([
                "FM.UI.FixtureReference",
                {
                    "type": "FM.UI.FixtureReference",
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
        let comp_ref = |cid: i64| {
            json!({
                "type": FmbIds::REF_COMP,
                "pairs": [
                    [FmbIds::PAIR_TYPE_KEY, FmbIds::PAIR_TYPE_PERSON_OR_TEAM],
                    [FmbIds::PAIR_SESSION_KEY, FmbIds::PAIR_SESSION_DEFAULT],
                    [FmbIds::KEY_PERSON_ID, cid],
                ]
            })
        };
        let fx_list = json!([
            fx_ref(1, 20, 99),
            fx_ref(2, 20, 100),
            fx_ref(3, 20, 99), // duplicate (same date + teams as #1)
        ]);

        let mock = MockTransport::from_replies(vec![
            &format!("OK {months}\x1e{overview}"),
            &format!("OK {fx_list}"),
            &format!(
                "OK \"2026-11-21\"\x1e{}\x1e\"2026-07-18\"\x1e{}\x1e\"2026-11-21\"\x1e{}",
                comp_ref(50),
                comp_ref(51),
                comp_ref(50),
            ),
            "OK \"\\u0001x\\u0002Premier League\\u0001\"\x1e\"Club Friendly\"",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let c = BridgeContext { manager: 10, team: 20 };
        let scan = client.read_season_fixtures(c).unwrap();
        assert_eq!(scan.current_date, "2026-07-08");
        assert_eq!(scan.season_months, vec!["July 2026", "August 2026"]);
        assert_eq!(scan.fixtures.len(), 2);
        // Sorted chronologically: 2026-07-18 friendly before 2026-11-21 league.
        assert_eq!(scan.fixtures[0].date, "2026-07-18");
        assert!(scan.fixtures[0].is_friendly);
        assert_eq!(scan.fixtures[0].comp_name, "Club Friendly");
        assert_eq!(scan.fixtures[1].date, "2026-11-21");
        assert!(!scan.fixtures[1].is_friendly);
        assert_eq!(scan.fixtures[1].comp_name, "Premier League");
        // Span >= 90 days (126 days) -> is_complete = true even with 2 fixtures.
        assert!(scan.is_complete);
    }

    /// Fake FM for whole-week schedule applies: answers `TREE` week reads from `weeks`
    /// (`monday -> (in_horizon, editable, schedule uid)`, training under manager control when
    /// `manager_ctrl`) and applies `CAL_EV_CONFIRM_SCHEDULE` unless the week is in `ignored`.
    fn fake_fm_weeks(
        weeks: HashMap<&'static str, (bool, bool, i64)>,
        ignored: &'static [&'static str],
        manager_ctrl: bool,
    ) -> MockTransport {
        let state = std::rc::Rc::new(std::cell::RefCell::new(weeks));
        MockTransport::new(move |cmd, _| {
            if cmd == "REFS" {
                return Ok(
                    "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into(),
                );
            }
            if let Some(spec) = cmd.strip_prefix("TREE ") {
                let spec: Value = serde_json::from_str(spec).unwrap();
                let nodes: Vec<String> = spec["nodes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|node| {
                        let monday = node["set"][2][1][1].as_str().unwrap();
                        let Some(&(in_horizon, editable, uid)) = state.borrow().get(monday) else {
                            return "[null,null,null,null,null,null,null]".to_string();
                        };
                        if !in_horizon {
                            return "[null,null,null,null,null,null,null]".to_string();
                        }
                        json!([
                            dyn_ref(vec![]),
                            monday,
                            if editable { "True" } else { "False" },
                            uid.to_string(),
                            if uid == 0 { String::new() } else { format!("Schedule {uid}") },
                            dyn_ref(vec![dyn_bool(FmbIds::CAL_SCHED_KEY_MANAGER_CTRL, manager_ctrl)]),
                            { "type": "FM.UI.CalendarReference", "pairs": [[825241632, 1], [825307168, 9]] },
                        ])
                        .to_string()
                    })
                    .collect();
                return Ok(format!("OK {}", nodes.join("\u{1e}")));
            }
            if let Some(rest) =
                cmd.strip_prefix(&format!("SENDJ {} ", FmbIds::CAL_EV_CONFIRM_SCHEDULE))
            {
                let payload: Value =
                    serde_json::from_str(rest.splitn(3, ' ').nth(2).unwrap()).unwrap();
                let monday = FmbClient::<MockTransport>::text(FmbClient::<MockTransport>::field(
                    Some(&payload),
                    FmbIds::CAL_KEY_DATE,
                ));
                let desc = FmbClient::<MockTransport>::field(
                    Some(&payload),
                    FmbIds::CAL_SCHED_KEY_DESCRIPTOR,
                );
                let uid = FmbClient::<MockTransport>::num_i64(FmbClient::<MockTransport>::field(
                    desc,
                    FmbIds::SCHED_KEY_UID,
                ))
                .unwrap();
                if !ignored.contains(&monday.as_str()) {
                    if let Some(week) = state.borrow_mut().get_mut(monday.as_str()) {
                        week.2 = uid;
                    }
                }
                return Ok("OK".into());
            }
            Err(BridgeError::Transport(format!("unexpected cmd: {cmd}")))
        })
    }

    #[test]
    fn youth_weeks_delegated_to_staff_are_applied_only_for_the_youth_team() {
        let sched = BridgeFmSchedule {
            uid: 7,
            name: "Schedule 7".into(),
            category: "Custom".into(),
            is_custom: true,
            builtin_cat_id: 0,
            match_variant: 0,
            sub_variant: 0,
            description: None,
        };
        let items = vec![("2026-09-07".to_string(), sched)];
        let c = BridgeContext {
            manager: 10,
            team: 20,
        };
        for (team, applied) in [(TrainingTeam::First, 0), (TrainingTeam::Youth, 1)] {
            let weeks = HashMap::from([("2026-09-07", (true, true, 0))]);
            let mut client = FmbClient::new(fake_fm_weeks(weeks, &[], false), Lang::En);
            let mut summary = BridgeSeasonApplySummary::default();
            client
                .apply_native_weeks(c, team, &items, &mut summary, &mut |_| {})
                .unwrap();
            assert_eq!(summary.weeks_applied, applied, "{team:?}");
            let tree_paths_youth = client
                .transport()
                .sent
                .iter()
                .any(|s| s.starts_with("TREE ") && s.contains(FmbIds::TREE_YOUTH_TEAM));
            assert_eq!(tree_paths_youth, team == TrainingTeam::Youth);
        }
    }

    #[test]
    fn youth_week_without_calendar_pairs_is_refused_not_sent_to_the_first_team() {
        let sched = BridgeFmSchedule {
            uid: 7,
            name: "Schedule 7".into(),
            category: "Custom".into(),
            is_custom: true,
            builtin_cat_id: 0,
            match_variant: 0,
            sub_variant: 0,
            description: None,
        };
        let state = LiveTrainingWeek {
            week: BridgeTrainingWeek {
                monday: "2026-09-07".into(),
                in_horizon: true,
                editable: true,
                ..Default::default()
            },
            control: None,
            calendar_pairs: None,
        };
        let c = BridgeContext {
            manager: 10,
            team: 20,
        };
        let weeks = HashMap::new();
        let mut client = FmbClient::new(fake_fm_weeks(weeks, &[], false), Lang::En);
        let err = client
            .send_week_schedule(c, TrainingTeam::Youth, "2026-09-07", &sched, &state)
            .unwrap_err();
        assert!(matches!(err, BridgeError::State(_)), "{err:?}");
        assert!(client.transport().sent.is_empty());
        client
            .send_week_schedule(c, TrainingTeam::First, "2026-09-07", &sched, &state)
            .unwrap();
        assert_eq!(client.transport().sent.len(), 1);
    }

    #[test]
    fn apply_native_weeks_skips_locked_and_set_weeks_and_verifies_each_week() {
        let sched = BridgeFmSchedule {
            uid: 7,
            name: "Schedule 7".into(),
            category: "Custom".into(),
            is_custom: true,
            builtin_cat_id: 0,
            match_variant: 0,
            sub_variant: 0,
            description: None,
        };
        let weeks = HashMap::from([
            ("2026-09-07", (true, true, 0)),   // free: applied
            ("2026-09-14", (true, false, 0)),  // locked
            ("2026-09-21", (true, true, 7)),   // already on the schedule
            ("2026-09-28", (true, true, 3)),   // FM ignores the apply
            ("2026-10-05", (false, false, 0)), // past the horizon
        ]);
        let mut client = FmbClient::new(fake_fm_weeks(weeks, &["2026-09-28"], true), Lang::En);
        let items: Vec<(String, BridgeFmSchedule)> = [
            "2026-09-07",
            "2026-09-14",
            "2026-09-21",
            "2026-09-28",
            "2026-10-05",
        ]
        .iter()
        .map(|m| (m.to_string(), sched.clone()))
        .collect();
        let mut summary = BridgeSeasonApplySummary::default();
        client
            .apply_native_weeks(
                BridgeContext {
                    manager: 10,
                    team: 20,
                },
                TrainingTeam::First,
                &items,
                &mut summary,
                &mut |_| {},
            )
            .unwrap();

        assert_eq!(summary.weeks_applied, 1);
        assert_eq!(summary.weeks_locked, 1);
        assert_eq!(summary.weeks_unchanged, 1);
        assert_eq!(summary.weeks_skipped, 1);
        assert_eq!(
            summary.errors,
            vec!["2026-09-28: expected \"Schedule 7\", found \"Schedule 3\"".to_string()]
        );
        let sends: Vec<&String> = client
            .transport()
            .sent
            .iter()
            .filter(|s| s.starts_with("SENDJ "))
            .collect();
        // One send for the free week, two (first pass + retry) for the ignored one; none for the rest.
        assert_eq!(sends.len(), 3);
        // Sent to the calendar the tree resolved, with FM's own training-control record.
        let control = dyn_ref(vec![dyn_bool(FmbIds::CAL_SCHED_KEY_MANAGER_CTRL, true)]);
        assert!(sends
            .iter()
            .all(|s| s.contains(" FM.UI.CalendarReference 825241632=1;825307168=9 ")));
        assert!(sends.iter().all(|s| s.contains(&control.to_string())));
    }

    #[test]
    fn apply_season_schedules_applies_grid_weeks_inside_the_calendar_window_only() {
        let grid_tpl = TrainingScheduleTemplate {
            id: "preset:meta_nomatch".into(),
            name: "Meta No Match".into(),
            category: "App Meta".into(),
            source: crate::types::ScheduleTemplateSource::AppPreset,
            fm_schedule: None,
            grid: Some([[1, 200, 300]; 7]),
            recommended_mode: Some(crate::types::ScheduleMode::NoMatch),
        };
        let templates = vec![grid_tpl.clone()];
        let weeks = vec![
            SeasonWeekPlan {
                week_start: "2026-09-14".into(),
                week_end: "2026-09-20".into(),
                mode: crate::types::ScheduleMode::NoMatch,
                match_dates: vec![],
                match_labels: vec![],
                template_id: grid_tpl.id.clone(),
                template_name: grid_tpl.name.clone(),
                uses_native_fm_schedule: false,
                is_overridden: false,
            },
            SeasonWeekPlan {
                week_start: "2026-10-05".into(),
                week_end: "2026-10-11".into(),
                mode: crate::types::ScheduleMode::NoMatch,
                match_dates: vec![],
                match_labels: vec![],
                template_id: grid_tpl.id.clone(),
                template_name: grid_tpl.name.clone(),
                uses_native_fm_schedule: false,
                is_overridden: false,
            },
        ];

        let live_days = json!([
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_str(FmbIds::CAL_KEY_DATE, "2026-09-14"),
                dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Monday"),
                dyn_entry(FmbIds::CAL_KEY_SLOTS, "System.Collections.Generic.List`1", json!([
                    ["SI.Bindable.DynamicReference", dyn_ref(vec![
                        dyn_num(FmbIds::CAL_KEY_SLOT_IDX, 0),
                        dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, true),
                        dyn_num(FmbIds::CAL_KEY_SESSION_ID, 300),
                        dyn_str(FmbIds::CAL_KEY_SESSION_NAME, "Rest"),
                        dyn_num(FmbIds::CAL_KEY_CAT_ID, 3),
                    ])],
                ])),
            ])],
        ]);

        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &format!("OK {live_days}"), // pre-read calendar
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20", // apply_calendar_edits ctx
            "OK", // begin
            "OK", // select
            "OK", // confirm
            "OK", // commit
            "OK []", // readback attempt 1
            "OK []", // readback fallback
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let summary = client
            .apply_season_schedules(TrainingTeam::First, &weeks, &templates, |_| {})
            .unwrap();
        assert_eq!(summary.weeks_planned, 2);
        assert_eq!(summary.weeks_applied, 1);
        assert_eq!(summary.weeks_skipped, 1); // 2026-10-05 outside live window
        assert_eq!(summary.slot_edits_applied, 1);
        assert!(summary.errors.is_empty());
    }

    #[test]
    fn load_addon_schedule_record_matches_verified_shape() {
        let entry = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "Gegenpress"),
            dyn_str(FmbIds::FILE_ENTRY_KEY_FOLDER, "C:\\FM27\\schedules"),
        ]);
        let rec = load_addon_schedule_record(402_653_436, &entry);
        let entries = rec.get("entries").unwrap().as_array().unwrap();
        assert_eq!(entries.len(), 9);
        assert_eq!(
            entries[0],
            json!([825_241_632, "SI.Core.DynamicNumber", "0"])
        );
        assert_eq!(
            entries[1],
            json!([
                1_415_930_221,
                "FM.UI.TeamReference",
                {
                    "type": "FM.UI.TeamReference",
                    "pairs": [
                        [825_307_168, 28],
                        [1_198_877_028, 1],
                        [1_685_218_662, 402_653_436]
                    ]
                }
            ])
        );
        assert_eq!(entries[2], json!([809_794_151, "System.String", ""]));
        assert_eq!(
            entries[3],
            json!([1_883_858_041, "SI.Core.DynamicNumber", "0"])
        );
        assert_eq!(
            entries[4],
            json!([1_835_095_914, "SI.Core.DynamicNumber", "0"])
        );
        assert_eq!(
            entries[5],
            json!([1_517_171_530, "SI.Core.DynamicNumber", "-1"])
        );
        assert_eq!(
            entries[6],
            json!([1_634_560_109, "SI.Core.DynamicNumber", "-1"])
        );
        assert_eq!(entries[7], json!([1_886_157_170, "null", null]));
        assert_eq!(
            entries[8],
            json!([1_936_487_524, "SI.Bindable.DynamicReference", entry])
        );
    }

    #[test]
    fn read_fmf_schedule_files_skips_directories_and_uses_fallbacks() {
        let dir_entry = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, true),
            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "Subfolder"),
        ]);
        let file_a = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "Meta Custom"),
            dyn_str(FmbIds::FILE_ENTRY_KEY_FOLDER, "C:\\FM27\\schedules"),
        ]);
        let file_b = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, ""),
            dyn_str(FmbIds::FILE_ENTRY_KEY_DESC, "Fallback Stem"),
        ]);
        let file_c = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
            dyn_str(FmbIds::FILE_ENTRY_KEY_LONG_NAME, "Long Name Fallback"),
        ]);

        let raw_list = json!([
            ["SI.Bindable.DynamicReference", dir_entry],
            ["SI.Bindable.DynamicReference", file_a],
            ["SI.Bindable.DynamicReference", file_b],
            ["SI.Bindable.DynamicReference", file_c],
        ]);
        let mock = MockTransport::from_replies(vec![&format!("OK {raw_list}")]);
        let mut client = FmbClient::new(mock, Lang::En);
        let files = client.read_fmf_schedule_files().unwrap();
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, vec!["Meta Custom", "Fallback Stem", "Long Name Fallback"]);
        assert_eq!(
            client.transport().sent[0],
            "READAT auto FM.UI.ApplicationReference|825307168=5|1383756653"
        );

        let only_dirs = json!([["SI.Bindable.DynamicReference", dir_entry]]);
        let empty_mock = MockTransport::from_replies(vec![&format!("OK {only_dirs}")]);
        let mut empty_client = FmbClient::new(empty_mock, Lang::En);
        let err = empty_client.read_fmf_schedule_files().unwrap_err();
        assert!(err.to_string().contains("Load"));
    }

    #[test]
    fn batch_import_fmf_schedules_rejects_old_plugin_version() {
        let mock = MockTransport::from_replies(vec!["PONG ready", "OK 0.4.2 27.2.1"]);
        let mut client = FmbClient::new(mock, Lang::En);
        let err = client.batch_import_fmf_schedules(None, |_| {}).unwrap_err();
        assert!(err.to_string().contains("0.4.3"), "{err}");
        assert_eq!(client.transport().sent.len(), 2);
    }

    #[test]
    fn batch_import_fmf_schedules_skips_existing_and_imports_remaining() {
        let sched_desc = |is_custom: bool, uid: i64, name: &str| {
            dyn_ref(vec![
                dyn_num(FmbIds::SCHED_KEY_TYPE, 0),
                dyn_bool(FmbIds::SCHED_KEY_IS_CUSTOM, is_custom),
                dyn_num(FmbIds::SCHED_KEY_BUILTIN_CAT, 0),
                dyn_num(FmbIds::SCHED_KEY_MATCH_COUNT, 1),
                dyn_num(FmbIds::SCHED_KEY_SUB_VARIANT, 0),
                dyn_num(FmbIds::SCHED_KEY_UID, uid),
                dyn_entry(FmbIds::SCHED_KEY_DESC, "null", Value::Null),
                dyn_str(FmbIds::SCHED_KEY_NAME, name),
            ])
        };
        let existing_list = json!([
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                    dyn_str(FmbIds::KEY_PAYLOAD, "Custom Schedules"),
                    dyn_num(FmbIds::KEY_NUMBER, 7),
                ])),
                dyn_entry(FmbIds::SCHED_KEY_CHILDREN, "System.Collections.Generic.List`1", json!([
                    ["SI.Bindable.DynamicReference", dyn_ref(vec![
                        dyn_str(FmbIds::KEY_PAYLOAD, "Meta Custom"),
                        dyn_entry(FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", sched_desc(true, 9001, "Meta Custom")),
                    ])],
                ])),
            ])],
        ]);
        let dir_entry = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, true),
            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "Archive"),
        ]);
        let fmf_existing = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "meta custom"),
        ]);
        let fmf_new_1 = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "Gegenpress 4231"),
        ]);
        let fmf_new_2 = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "Low Block 541"),
        ]);
        let file_list = json!([
            ["SI.Bindable.DynamicReference", dir_entry],
            ["SI.Bindable.DynamicReference", fmf_existing],
            ["SI.Bindable.DynamicReference", fmf_new_1],
            ["SI.Bindable.DynamicReference", fmf_new_2],
        ]);

        let mock = MockTransport::from_replies(vec![
            "PONG ready",
            "OK 0.4.3 27.2.1",
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &format!("OK {existing_list}"),
            &format!("OK {file_list}"),
            "OK",
            "OK",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let mut progress = Vec::new();
        let summary = client
            .batch_import_fmf_schedules(None, |msg| progress.push(msg.to_string()))
            .unwrap();
        assert_eq!(summary.found_files, 3);
        assert_eq!(summary.imported, 2);
        assert_eq!(summary.skipped_existing, 1);
        assert_eq!(summary.failed, 0);
        assert_eq!(
            summary.imported_names,
            vec!["Gegenpress 4231".to_string(), "Low Block 541".to_string()]
        );
        assert!(summary.errors.is_empty());
        assert_eq!(progress.len(), 3);

        let sends: Vec<&str> = client
            .transport()
            .sent
            .iter()
            .map(String::as_str)
            .filter(|s| s.starts_with("SENDJ "))
            .collect();
        assert_eq!(sends.len(), 2);
        assert!(sends[0].starts_with("SENDJ 1330932841 FM.UI.ApplicationReference 825307168=5 "));
        assert!(sends[0].contains("Gegenpress 4231"));
        assert!(sends[1].starts_with("SENDJ 1330932841 FM.UI.ApplicationReference 825307168=5 "));
        assert!(sends[1].contains("Low Block 541"));
    }

    #[test]
    fn synthesize_fmf_file_entry_matches_verified_schema() {
        let entry = synthesize_fmf_file_entry("C:/Users/Test/schedules/", "Meta 4231", 63_912_100_000_000);
        assert_eq!(entry.get("type").and_then(Value::as_str), Some("SI.Bindable.DynamicReference"));
        let entries = entry.get("entries").unwrap().as_array().unwrap();
        assert_eq!(entries.len(), 10);
        assert_eq!(entries[0], json!([542_196_834, "System.Boolean", "False"]));
        assert_eq!(entries[1], json!([1_131_498_817, "SI.Core.DateTime", "63912100000000"]));
        assert_eq!(entries[2], json!([1_684_370_275, "System.String", "Meta 4231"]));
        assert_eq!(entries[3], json!([840_966_176, "SI.Core.SmallMessage", "b64:"]));
        assert_eq!(entries[4], json!([1_818_715_758, "System.String", "Meta 4231"]));
        assert_eq!(entries[5], json!([1_129_214_285, "System.String", ""]));
        assert_eq!(entries[6], json!([1_718_052_462, "System.String", "C:/Users/Test/schedules/"]));
        assert_eq!(entries[7], json!([1_094_201_376, "SI.Core.DynamicNumber", "0"]));
        assert_eq!(entries[8], json!([2_037_395_809, "SI.Core.DynamicNumber", "0"]));
        assert_eq!(entries[9], json!([1_851_878_758, "System.String", "Meta 4231"]));
    }

    fn custom_schedules_reply(custom_items: &[(&str, i64)]) -> String {
        let children: Vec<Value> = custom_items
            .iter()
            .map(|(name, uid)| {
                let desc = dyn_ref(vec![
                    dyn_num(FmbIds::SCHED_KEY_TYPE, 0),
                    dyn_bool(FmbIds::SCHED_KEY_IS_CUSTOM, true),
                    dyn_num(FmbIds::SCHED_KEY_BUILTIN_CAT, 0),
                    dyn_num(FmbIds::SCHED_KEY_MATCH_COUNT, 1),
                    dyn_num(FmbIds::SCHED_KEY_SUB_VARIANT, 0),
                    dyn_num(FmbIds::SCHED_KEY_UID, *uid),
                    dyn_entry(FmbIds::SCHED_KEY_DESC, "null", Value::Null),
                    dyn_str(FmbIds::SCHED_KEY_NAME, name),
                ]);
                json!([
                    "SI.Bindable.DynamicReference",
                    dyn_ref(vec![
                        dyn_str(FmbIds::KEY_PAYLOAD, name),
                        dyn_entry(FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", desc),
                    ])
                ])
            })
            .collect();
        let list = json!([[
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![
                dyn_entry(
                    FmbIds::SCHED_KEY_HEADER,
                    "SI.Bindable.DynamicReference",
                    dyn_ref(vec![
                        dyn_str(FmbIds::KEY_PAYLOAD, "Custom Schedules"),
                        dyn_num(FmbIds::KEY_NUMBER, 7),
                    ]),
                ),
                dyn_entry(
                    FmbIds::SCHED_KEY_CHILDREN,
                    "System.Collections.Generic.List`1",
                    Value::Array(children),
                ),
            ])
        ]]);
        format!("OK {list}")
    }

    #[test]
    fn batch_import_fmf_schedules_with_fallback_succeeds_when_readback_increases() {
        let before_list = custom_schedules_reply(&[("Meta Custom", 9001)]);
        let after_list = custom_schedules_reply(&[("Meta Custom", 9001), ("Gegenpress 4231", 9002)]);
        let disk_files = vec![
            ("Meta Custom".into(), "C:/FM27/schedules/".into(), 63_912_100_000_000),
            ("Gegenpress 4231".into(), "C:/FM27/schedules/".into(), 63_912_100_001_000),
            ("Low Block 541".into(), "C:/FM27/schedules/".into(), 63_912_100_002_000),
        ];

        let mock = MockTransport::from_replies(vec![
            "PONG ready",
            "OK 0.4.3 27.2.1",
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &before_list,
            "OK null", // Load dialog closed -> read_fmf_schedule_files returns State error
            "OK",      // SCHED_EV_BEGIN_CUSTOM
            "OK",      // CAL_EV_CONFIRM_SCHEDULE (open Load menu action 10)
            "OK",      // EventLoadAddOn for Gegenpress 4231
            &after_list, // read-back confirms custom count increased (1 -> 2)
            "OK",      // EventLoadAddOn for Low Block 541
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let summary = client
            .batch_import_fmf_schedules_with_fallback(&disk_files, None, |_| {})
            .unwrap();
        assert_eq!(summary.found_files, 3);
        assert_eq!(summary.imported, 2);
        assert_eq!(summary.skipped_existing, 1);
        assert_eq!(summary.failed, 0);
        assert_eq!(summary.imported_names, vec!["Gegenpress 4231", "Low Block 541"]);

        let sends: Vec<&str> = client
            .transport()
            .sent
            .iter()
            .map(String::as_str)
            .filter(|s| s.starts_with("SENDJ "))
            .collect();
        assert_eq!(sends.len(), 4);
        assert!(sends[0].starts_with(&format!(
            "SENDJ {} FM.UI.CustomTrainingScheduleReference ",
            FmbIds::SCHED_EV_BEGIN_CUSTOM
        )));
        assert!(sends[0].contains("NullReference"));
        assert!(sends[1].starts_with(&format!(
            "SENDJ {} FM.UI.CustomTrainingScheduleReference ",
            FmbIds::CAL_EV_CONFIRM_SCHEDULE
        )));
        assert!(sends[1].contains("\"1954115685\"") || sends[1].contains("1954115685"));
        assert!(sends[2].starts_with(&format!(
            "SENDJ {} FM.UI.ApplicationReference {} ",
            FmbIds::APP_EV_LOAD_ADDON,
            FmbIds::APP_PAIRS
        )));
        assert!(sends[2].contains("Gegenpress 4231"));
        assert!(sends[3].contains("Low Block 541"));
    }

    #[test]
    fn batch_import_fmf_schedules_with_fallback_aborts_if_readback_does_not_increase() {
        let before_list = custom_schedules_reply(&[("Meta Custom", 9001)]);
        let disk_files = vec![
            ("Gegenpress 4231".into(), "C:/FM27/schedules/".into(), 63_912_100_001_000),
            ("Low Block 541".into(), "C:/FM27/schedules/".into(), 63_912_100_002_000),
        ];

        for (lang, expected_fragment) in [
            (Lang::En, "Training › Schedules › Custom › Load"),
            (Lang::Pt, "Treino › Horários › Personalizado › Carregar"),
        ] {
            let mock = MockTransport::from_replies(vec![
                "PONG ready",
                "OK 0.4.3 27.2.1",
                "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
                &before_list,
                "OK null",
                "OK",
                "OK",
                "OK",
                &before_list, // read-back count stayed at 1 -> FM27 ignored fallback
            ]);
            let mut client = FmbClient::new(mock, lang);
            let err = client
                .batch_import_fmf_schedules_with_fallback(&disk_files, None, |_| {})
                .unwrap_err();
            assert!(err.to_string().contains(expected_fragment), "{err}");
            // Must stop after the first file and NOT send the second EventLoadAddOn.
            let addon_sends = client
                .transport()
                .sent
                .iter()
                .filter(|s| s.starts_with(&format!("SENDJ {} ", FmbIds::APP_EV_LOAD_ADDON)))
                .count();
            assert_eq!(addon_sends, 1);
        }
    }

    #[test]
    fn tactical_effectiveness_report_parses_areas_and_strips_links() {
        let pct = |p: i64| json!([FmbIds::TE_KEY_VALUE, "R", {"entries": [[FmbIds::TE_KEY_PCT, "N", p.to_string()]]}]);
        let text = |s: &str| json!([FmbIds::TE_KEY_FEEDBACK, "R", {"entries": [[FmbIds::TE_KEY_TEXT, "S", s]]}]);
        let node = |k: i64, entries: Vec<Value>| json!([k, "R", {"entries": entries}]);
        let mut tu = vec![pct(54), node(FmbIds::TE_KEY_COMPLEXITY, vec![pct(24)])];
        tu.extend(
            FmbIds::TE_TU_AREAS
                .iter()
                .map(|&(id, key)| node(id, vec![pct(if key == "buildup" { 39 } else { 60 })])),
        );
        let root = json!({"entries": [
            pct(53),
            node(FmbIds::TE_KEY_NEXT_MATCH, vec![pct(65), text("We know \u{1}AwAA\u{2}St. Gallen\u{1}'s players.")]),
            node(FmbIds::TE_KEY_ABILITY, vec![pct(55), text("\u{1}AwAA\u{1}")]),
            node(FmbIds::TE_KEY_BUY_IN, vec![pct(45)]),
            node(FmbIds::TE_KEY_TU, tu),
        ]});

        let te = FmbClient::<MockTransport>::parse_tactical_effectiveness(&root).unwrap();
        assert_eq!(
            (
                te.overall,
                te.tactical_understanding,
                te.player_ability,
                te.player_buy_in
            ),
            (53, 54, Some(55), Some(45))
        );
        assert_eq!(
            (te.next_match_info, te.complexity),
            (Some(65), Some(24))
        );
        assert!(te.tu_areas.contains(&("buildup", 39)));
        assert_eq!(
            te.feedback,
            vec!["We know St. Gallen's players.".to_string()]
        );
    }

    #[test]
    fn tactical_effectiveness_skips_missing_areas_and_requires_tu() {
        let pct = |p: i64| json!([FmbIds::TE_KEY_VALUE, "R", {"entries": [[FmbIds::TE_KEY_PCT, "N", p.to_string()]]}]);
        let node = |k: i64, entries: Vec<Value>| json!([k, "R", {"entries": entries}]);
        let parse = |entries: Vec<Value>| {
            FmbClient::<MockTransport>::parse_tactical_effectiveness(&json!({ "entries": entries }))
        };
        let (id, key) = FmbIds::TE_TU_AREAS[0];
        let (other_id, _) = FmbIds::TE_TU_AREAS[1];

        let te = parse(vec![
            pct(53),
            node(FmbIds::TE_KEY_TU, vec![pct(54), node(id, vec![pct(39)]), node(other_id, vec![])]),
        ])
        .unwrap();
        assert_eq!(te.tu_areas, vec![(key, 39)]);
        assert_eq!((te.player_ability, te.complexity), (None, None));

        assert!(parse(vec![pct(53)]).is_none());
        assert!(parse(vec![node(FmbIds::TE_KEY_TU, vec![pct(54)])]).is_none());
        assert!(parse(vec![pct(53), node(FmbIds::TE_KEY_TU, vec![])]).is_none());
    }

#[test]
fn a_tactic_from_the_save_sends_only_the_instructions_the_user_set() {
    let mut t = Tactic { ti: BTreeMap::from([("tempo".to_string(), 4)]), ..Default::default() };
    assert_eq!(tactic::tis_to_send(&t).count(), FmbIds::TACTIC_TIS.len());
    t.source = Tactic::SAVE_SOURCE.into();
    let sent: Vec<_> = tactic::tis_to_send(&t).map(|(spec, v)| (spec.key, v)).collect();
    assert_eq!(sent, [("tempo", 4)]);
}

#[test]
fn next_match_tis_switch_set_for_first_and_write_only_the_plan() {
    let mock = MockTransport::new(|cmd, _| match cmd {
        "PING" => Ok("PONG ready".into()),
        "VERSION" => Ok("OK 0.4.5 27.2.1".into()),
        "REFS" => Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into()),
        _ if cmd.starts_with("SENDJ ") => Ok("OK".into()),
        _ => Err(BridgeError::Protocol(format!("unhandled: {cmd}"))),
    });
    let mut client = FmbClient::new(mock, Lang::En);
    // tempo: FM id 21, 5 options, target 1; set_pieces option 1 has no FM equivalent.
    let ti = BTreeMap::from([("tempo".to_string(), 1), ("set_pieces".to_string(), 1)]);
    let lines = client.apply_next_match_tis(&ti).unwrap();
    assert!(lines[1].contains("1 applied") && lines[1].contains("Play for Set Pieces"));

    let sends: Vec<&String> = client
        .transport()
        .sent
        .iter()
        .filter(|c| c.starts_with("SENDJ "))
        .collect();
    assert!(
        sends[0].starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_SET_FOR_NEXT_MATCH))
            && sends[0].ends_with(r#"["System.Boolean","True"]"#),
        "Set For › Next Match goes first: {}",
        sends[0]
    );
    let presses = |ev: i64| {
        sends
            .iter()
            .filter(|c| c.starts_with(&format!("SENDJ {ev} ")))
            .count()
    };
    assert_eq!(presses(FmbIds::TACTIC_TI_PREV), 5, "only Tempo is rewound");
    assert_eq!(presses(FmbIds::TACTIC_TI_NEXT), 1);
    assert!(sends[1..]
        .iter()
        .all(|c| c.ends_with(r#"["SI.Core.DynamicNumber","21"]"#)));

    // Permanent (All Matches) scope sends False first.
    let mock_all = MockTransport::new(|cmd, _| match cmd {
        "PING" => Ok("PONG ready".into()),
        "VERSION" => Ok("OK 0.4.5 27.2.1".into()),
        "REFS" => Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into()),
        _ if cmd.starts_with("SENDJ ") => Ok("OK".into()),
        _ => Err(BridgeError::Protocol(format!("unhandled: {cmd}"))),
    });
    let mut client_all = FmbClient::new(mock_all, Lang::En);
    let ti_all = BTreeMap::from([("tempo".to_string(), 3)]);
    let lines_all = client_all.apply_team_instructions(&ti_all, false).unwrap();
    assert!(lines_all[0].contains("All Matches"));
    let first_send = client_all
        .transport()
        .sent
        .iter()
        .find(|c| c.starts_with("SENDJ "))
        .unwrap();
    assert!(
        first_send.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_SET_FOR_NEXT_MATCH))
            && first_send.ends_with(r#"["System.Boolean","False"]"#),
        "Set For › All Matches goes first: {first_send}"
    );
}

#[test]
fn find_person_translates_missing_search_reference_ctor_to_actionable_state_error() {
    for (lang, needle) in [
        (Lang::En, "0.4.6"),
        (Lang::Pt, "barra de pesquisa do FM27"),
    ] {
        let mock = MockTransport::new(|cmd, _| {
            if cmd.starts_with("WRITE FM.UI.SearchReference") {
                return Ok(
                    "ERR System.MissingMethodException: Default constructor not found for type FM.UI.SearchReference"
                        .into(),
                );
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });
        let mut client = FmbClient::new(mock, lang);
        let err = client.find_person("Kylian Mbappé", Some("123")).unwrap_err();
        match err {
            BridgeError::State(msg) => assert!(msg.contains(needle), "got: {msg}"),
            other => panic!("expected BridgeError::State, got {other:?}"),
        }
    }
}

#[test]
fn every_team_instruction_can_be_read_into_its_app_options() {
    let read: Vec<&str> = FmbIds::TACTIC_TI_READS.iter().map(|r| r.key).collect();
    let sent: Vec<&str> = FmbIds::TACTIC_TIS.iter().map(|t| t.key).collect();
    assert_eq!(read, sent);
    for r in FmbIds::TACTIC_TI_READS {
        let def = crate::data::ti_by_key(r.key).unwrap();
        let options: std::collections::BTreeSet<usize> =
            r.options.iter().map(|&(_, option)| option).collect();
        assert_eq!(options.len(), r.options.len(), "{}", r.key);
        assert!(options.contains(&def.def) && options.iter().all(|&o| o < def.opts.len()), "{}", r.key);
    }
}

/// Answers every player-instruction node with `reply(slot, category)`.
fn player_instruction_client(
    reply: impl Fn(&str, &str) -> Value + 'static,
) -> FmbClient<MockTransport> {
    let mock = MockTransport::new(move |cmd, _| {
        let spec: Value = serde_json::from_str(cmd.strip_prefix("TREE ").unwrap()).unwrap();
        let nodes = spec["nodes"].as_array().unwrap();
        assert!(nodes.len() <= FmbIds::TREE_NODES_PER_CALL);
        let number = |node: &Value, i: usize| node["set"][i][1][1].as_str().unwrap().to_string();
        let replies: Vec<String> =
            nodes.iter().map(|n| reply(&number(n, 1), &number(n, 2)).to_string()).collect();
        Ok(format!("OK {}", replies.join("\u{1e}")))
    });
    FmbClient::new(mock, Lang::En)
}

#[test]
fn only_the_player_instructions_the_user_set_are_read() {
    let c = BridgeContext { manager: 10, team: 20 };
    let mut client = player_instruction_client(|slot, category| match (slot, category) {
        ("5", "2") => json!(["13", "True"]),
        ("5", "9") => json!(["9", "True"]),
        ("5", "3") => json!(["23", "False"]),
        _ => json!(["0", "False"]),
    });
    let set = client.read_player_instructions(c, &[4, 5]).unwrap();
    assert_eq!(set.len(), 1);
    assert_eq!(set[&5], ["Dribble more", "Cross to near post"]);

    let same = |wanted: &[&str]| {
        let wanted: Vec<String> = wanted.iter().map(|w| w.to_string()).collect();
        live_tactic::same_instructions(set.get(&5), &wanted)
    };
    // The app has no "Cross to near post": it must not trigger a rewrite that would lose it.
    assert!(same(&["Dribble more"]));
    assert!(!same(&[]) && !same(&["Dribble more", "Shoot less"]));

    let mut unresolved = player_instruction_client(|_, _| json!([null, null]));
    assert!(unresolved.read_player_instructions(c, &[4]).is_err());
}
