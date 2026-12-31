use super::*;
use std::collections::HashMap;
    

    #[test]
    fn training_week_match_needs_name_when_uids_collide() {
        let sched = |uid, name: &str, custom| BridgeFmSchedule {
            uid,
            name: name.into(),
            category: String::new(),
            is_custom: custom,
            builtin_cat_id: 0,
            match_variant: 0,
            sub_variant: 0,
            description: None,
        };
        let week = BridgeTrainingWeek {
            schedule_id: Some(50),
            schedule_name: "Pre-Season - Early".into(),
            ..Default::default()
        };
        assert!(!week.has_schedule(&sched(50, "Consolidation 1 - Build-Up - No Match", true)));
        assert!(week.has_schedule(&sched(50, "Pre-Season - Early (No matches)", false)));
        assert!(!week.has_schedule(&sched(50, "Pre-Season - Early Plus", false)));
    }

    #[test]
    fn attr_roundtrip_all_47() {
        assert_eq!(Attr::ALL.len(), 47);
        for (i, &a) in Attr::ALL.iter().enumerate() {
            assert_eq!(a.index(), i);
            assert_eq!(Attr::from_index(i), Some(a));
            assert_eq!(Attr::from_code(a.code()), Some(a));
        }
    }

    #[test]
    fn legacy_fm27tb_backup_deserializes() {
        let json = r#"{
            "kind": "fm27tb-tactic",
            "v": 1,
            "tactic": {
                "name": "4-3-3 Posse",
                "ment": "Positive",
                "ipForm": "4-3-3 DM Wide",
                "oopForm": "4-1-4-1 DM Wide",
                "slots": [{
                    "ipCode": "ST",
                    "oopCode": "ST",
                    "ip": "f9",
                    "oop": "tcf",
                    "pid": "u12345",
                    "pis": ["Move into channels"]
                }],
                "ti": { "passing": 1, "loe": 2 },
                "ois": 3,
                "source": "manual"
            }
        }"#;
        let parsed: AppBackup = serde_json::from_str(json).expect("legacy backup should parse");
        match parsed {
            AppBackup::Tactic { v, tactic } => {
                assert_eq!(v, 1);
                assert_eq!(tactic.ment, Mentality::Positive);
                assert_eq!(tactic.slots.len(), 1);
                assert_eq!(tactic.slots[0].ip_code, "ST");
                assert_eq!(tactic.ti.get("passing"), Some(&1));
            }
            _ => panic!("expected Tactic backup"),
        }
    }

    #[test]
    fn scout_player_attr_lookup_and_conversion() {
        let mut attrs = [0u8; Attr::COUNT];
        attrs[Attr::Fin.index()] = 16;
        attrs[Attr::Pac.index()] = 15;
        let sp = ScoutPlayer {
            id: "db1".into(),
            uid: Some("1".into()),
            uniq: Some("999".into()),
            name: "Test Striker".into(),
            name_lower: "test striker".into(),
            age: Some(21),
            nat: Some(1),
            height: Some(184),
            ca: Some(140),
            pa: Some(165),
            pa_range: None,
            rep: Some(6000),
            wrep: Some(5000),
            club: "Club A".into(),
            club_lower: "club a".into(),
            club_uid: "10".into(),
            club_nat: Some(1),
            club_rep: Some(6500),
            loan: false,
            loan_from: String::new(),
            value: Some(2_500_000),
            wage: Some(15_000),
            release: None,
            end: "2028-06-30".into(),
            status: "First Team".into(),
            foot: Some(Foot::R),
            lf: Some(10),
            rf: Some(20),
            attrs,
            pos_r: [0; ScoutPosKey::COUNT],
            pos_mask: PosGroup::St.bit() | PosGroup::AmLr.bit() | PosGroup::AmLr.side_bit(Side::L),
            nat_pos_mask: PosGroup::St.bit() as u16,
            pos_raw: "STC, AML".into(),
            pers: [0; ScoutPers::COUNT],
            hid: [0; ScoutHid::COUNT],
        };
        assert_eq!(sp.attr(Attr::Fin), Some(16.0));
        assert_eq!(sp.attr(Attr::Cor), None);
        assert!(sp.has_pos_group(PosGroup::St));
        assert!(sp.has_pos_side(PosGroup::AmLr, Side::L));
        assert!(!sp.has_pos_side(PosGroup::AmLr, Side::R));
        let p = sp.to_player();
        assert_eq!(p.attr(Attr::Fin), Some(16.0));
        assert!(p.has_pos_side(PosGroup::AmLr, Side::L));
        assert!(!p.has_pos_side(PosGroup::AmLr, Side::R));
    }

    #[test]
    fn scout_db_postcard_roundtrip_and_bridge_types() {
        let mut attrs = [0u8; Attr::COUNT];
        attrs[0] = 18;
        attrs[Attr::COUNT - 1] = 12;
        let sp = ScoutPlayer {
            id: "1".into(),
            uid: Some("1".into()),
            uniq: Some("42".into()),
            name: "Player One".into(),
            name_lower: "player one".into(),
            age: Some(20),
            nat: Some(10),
            height: Some(180),
            ca: Some(130),
            pa: Some(160),
            pa_range: Some([150, 170]),
            rep: Some(5000),
            wrep: Some(4000),
            club: "Club".into(),
            club_lower: "club".into(),
            club_uid: "2".into(),
            club_nat: Some(10),
            club_rep: Some(5500),
            loan: false,
            loan_from: String::new(),
            value: Some(1_000_000),
            wage: Some(10_000),
            release: None,
            end: "2029-06-30".into(),
            status: "Important Player".into(),
            foot: Some(Foot::B),
            lf: Some(20),
            rf: Some(18),
            attrs,
            pos_r: [15; ScoutPosKey::COUNT],
            pos_mask: PosGroup::Mc.bit(),
            nat_pos_mask: PosGroup::Mc.bit() as u16,
            pos_raw: "MC".into(),
            pers: [14; ScoutPers::COUNT],
            hid: [13; ScoutHid::COUNT],
        };
        let db = ScoutDb {
            players: vec![sp.clone()],
            offers: Vec::new(),
            league: Some(SaveLeague {
                competition_id: Some(11),
                name: "Liga Portugal".into(),
                source: LeagueSource::SaveTable,
                objective: Some("challenge_for_league_title".into()),
                clubs: vec![SaveLeagueClub {
                    club_uid: "2".into(),
                    club_name: "Club".into(),
                    position: Some(1),
                    played: 10,
                    points: 27,
                    goals_for: 22,
                    goals_against: 5,
                }],
            }),
            club_budget: Some(ClubBudget {
                club_uid: Some(7),
                month: "2027-01-01".into(),
                transfer_remaining: Some(5),
                wage_budget: None,
                wage_payroll: Some(3),
            }),
            nations: HashMap::from([(10, "England".into())]),
            date: Some("2026-08-01".into()),
            date_guess: false,
            save: "save.csv".into(),
            cached: true,
            parse_ms: 12,
            columns: 80,
            attr_cols: 47,
        };

        assert_eq!(SCOUT_DB_CACHE_MAGIC, *b"TASD");

        let bytes = postcard::to_stdvec(&db).expect("postcard serialize ScoutDb");
        let decoded: ScoutDb = postcard::from_bytes(&bytes).expect("postcard deserialize ScoutDb");
        assert_eq!(decoded.players, db.players);
        assert_eq!(decoded.nations, db.nations);
        assert_eq!(decoded.club_budget, db.club_budget);
        assert_eq!(decoded.league, db.league);
        assert_eq!(decoded.save, db.save);

        let json = serde_json::to_string(&sp).expect("json serialize ScoutPlayer");
        let sp_json: ScoutPlayer = serde_json::from_str(&json).expect("json deserialize ScoutPlayer");
        assert_eq!(sp_json, sp);

        let probe = BridgeSearchProbe {
            refs_raw: "refs".into(),
            tap_raw: "tap".into(),
            candidate_person_ids: vec![1, 2],
        };
        let refresh = BridgeScoutRefreshResult {
            refreshed: vec![BridgeLivePerson {
                person_id: 1,
                player: sp.to_player(),
            }],
            missing: vec!["99".into()],
            person_ids: HashMap::from([("1".into(), 1)]),
            search_lookups: 1,
        };
        let screen = BridgeSearchScreenResult {
            players: refresh.refreshed.clone(),
            person_ids: refresh.person_ids.clone(),
            raw_source: "search".into(),
        };
        assert_eq!(probe.candidate_person_ids, vec![1, 2]);
        assert_eq!(refresh.search_lookups, 1);
        assert_eq!(screen.players.len(), 1);
    }

    #[test]
    fn player_has_pos_group_accepts_sided_tokens_without_group_token() {
        use crate::engine::scoring::pos_factor;
        let p = Player {
            id: "dl".into(),
            pos: vec!["D_LR:L".into()],
            ..Default::default()
        };
        assert!(p.has_pos_group(PosGroup::DLr));
        assert!(p.has_pos_side(PosGroup::DLr, Side::L));
        assert!(!p.has_pos_side(PosGroup::DLr, Side::R));
        assert_eq!(pos_factor(&p, PosGroup::DLr, Side::L), 1.0);
        assert_eq!(pos_factor(&p, PosGroup::DLr, Side::R), 0.9);
    }
