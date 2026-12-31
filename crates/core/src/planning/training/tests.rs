use super::*;
use crate::engine::scoring::FitMode;
use crate::types::*;
use std::collections::{BTreeMap, HashMap, HashSet};
    
    use crate::data::{role_by_id, ROLES, TEMPLATES};
    use crate::engine::audit::audit_tactic;
    use crate::engine::hungarian::{auto_pick_xi, tactic_from_template};
    use crate::types::{BridgeCalendarSlot, BridgeCoachCategory, Phase, ScoutHid, ScoutPers};

    fn make_player(id: &str, name: &str, pos: &[&str], age: f32, ca: f32, pa: f32) -> Player {
        let mut a = BTreeMap::new();
        for attr in Attr::ALL {
            a.insert(attr, 12.0);
        }
        Player {
            id: id.into(),
            name: name.into(),
            pos: pos.iter().map(|s| (*s).to_string()).collect(),
            pos_raw: pos.join(", "),
            age: Some(age),
            a,
            ca: Some(ca),
            pa: Some(pa),
            ..Player::default()
        }
    }

    pub(super) fn test_squad_and_tactic() -> (Tactic, Vec<Player>) {
        let mut squad = vec![
            make_player("gk1", "Keeper One", &["GK"], 28.0, 140.0, 142.0),
            make_player("dl1", "Left Back", &["D_LR", "D_LR:L"], 26.0, 138.0, 140.0),
            make_player("dc1", "Center Back A", &["DC"], 29.0, 144.0, 145.0),
            make_player("dc2", "Center Back B", &["DC"], 22.0, 132.0, 160.0),
            make_player("dr1", "Right Back", &["D_LR", "D_LR:R"], 25.0, 137.0, 140.0),
            make_player("dm1", "Anchor Six", &["DM"], 27.0, 142.0, 144.0),
            make_player("mc1", "Box Mid A", &["MC"], 24.0, 139.0, 145.0),
            make_player("mc2", "Playmaker B", &["MC"], 21.0, 130.0, 165.0),
            make_player("aml1", "Left Winger", &["AM_LR", "AM_LR:L"], 23.0, 136.0, 152.0),
            make_player("amr1", "Right Winger", &["AM_LR", "AM_LR:R"], 26.0, 141.0, 143.0),
            make_player("st1", "Main Striker", &["ST"], 27.0, 145.0, 146.0),
            // Bench / rotation players
            make_player("gk2", "Young Keeper", &["GK"], 19.0, 110.0, 155.0),
            make_player("dc3", "Veteran Bad Mentor", &["DC"], 33.0, 130.0, 130.0),
            make_player("mc3", "Wonderkid Mid", &["MC"], 18.0, 118.0, 175.0),
            make_player("st2", "Fragile Vet Striker", &["ST"], 30.0, 135.0, 135.0),
            make_player("st3", "Young Striker", &["ST"], 19.0, 115.0, 160.0),
        ];

        // Configure mentoring & intensity edge cases
        squad[0]
            .pers
            .insert(ScoutPers::NAMES[ScoutPers::Professionalism as usize].into(), 17.0);
        squad[0].a.insert(Attr::Det, 16.0);

        squad[2]
            .pers
            .insert(ScoutPers::NAMES[ScoutPers::Professionalism as usize].into(), 18.0);
        squad[2].a.insert(Attr::Det, 17.0);

        squad[5]
            .pers
            .insert(ScoutPers::NAMES[ScoutPers::Professionalism as usize].into(), 17.0);
        squad[5].a.insert(Attr::Det, 16.0);

        squad[10]
            .pers
            .insert(ScoutPers::NAMES[ScoutPers::Professionalism as usize].into(), 16.0);
        squad[10].a.insert(Attr::Det, 16.0);

        // Low professionalism veteran -> must appear in unsafe_mentors and be excluded
        squad[12]
            .pers
            .insert(ScoutPers::NAMES[ScoutPers::Professionalism as usize].into(), 7.0);
        squad[12].a.insert(Attr::Det, 14.0);

        // Fragile veteran -> Half intensity
        squad[14]
            .hid
            .insert(ScoutHid::KEYS[ScoutHid::Inj as usize].into(), 16.0);

        // Young high-PA players -> Double intensity
        squad[13]
            .hid
            .insert(ScoutHid::KEYS[ScoutHid::Inj as usize].into(), 8.0);

        // Add one more young defender so DEF mentoring has 1 mentor + 2 mentees
        let mut dc_kid = make_player("dc4", "Young Defender", &["DC"], 18.0, 110.0, 158.0);
        dc_kid
            .pers
            .insert(ScoutPers::NAMES[ScoutPers::Professionalism as usize].into(), 12.0);
        squad.push(dc_kid);

        // Add one more young mid so MID mentoring has 1 mentor + 2 mentees
        let mc_kid = make_player("mc4", "Academy Mid", &["MC"], 19.0, 112.0, 156.0);
        squad.push(mc_kid);

        // Add one more young attacker so ATT mentoring has 1 mentor + 2 mentees
        let att_kid = make_player("amr2", "Young Winger", &["AM_LR", "AM_LR:R"], 19.0, 114.0, 158.0);
        squad.push(att_kid);

        let mut tactic = tactic_from_template(&TEMPLATES[0]);
        auto_pick_xi(&mut tactic, &squad, FitMode::Pure);
        (tactic, squad)
    }

    /// Focus id for a player of `age` whose listed attributes override an all-`base` profile.
    fn focus_for(pos: &str, role: &str, age: f32, base: f32, attrs: &[(Attr, f32)]) -> i32 {
        let mut p = make_player("p", "P", &[pos], age, 120.0, 150.0);
        for v in p.a.values_mut() {
            *v = base;
        }
        p.a.extend(attrs.iter().copied());
        let ip = crate::data::role_by_id(role).unwrap();
        pick_additional_focus(&p, ip, &Default::default(), Lang::En).unwrap().spec.id
    }

    #[test]
    fn focus_moves_to_the_next_stage_as_attributes_and_age_change() {
        use Attr::*;
        let quick = [(Pac, 15.0), (Acc, 15.0)];

        // Keeper: Shot Stopping -> Agility and Balance -> weakest goalkeeping area.
        let stops = [(Ref, 15.0), (Pos, 15.0)];
        assert_eq!(focus_for("GK", "gk_ip", 30.0, 12.0, &[]), 29);
        assert_eq!(focus_for("GK", "gk_ip", 30.0, 12.0, &stops), 10);
        assert_eq!(focus_for("GK", "gk_ip", 30.0, 16.0, &[(Kic, 8.0), (Thr, 8.0)]), 32);

        // Young striker: Quickness -> Chance Conversion.
        assert_eq!(focus_for("ST", "cf_ip", 19.0, 12.0, &[]), 9);
        assert_eq!(focus_for("ST", "cf_ip", 19.0, 12.0, &quick), 13);
        // One attribute short still counts as unfinished.
        assert_eq!(focus_for("ST", "cf_ip", 19.0, 12.0, &[(Pac, 15.0), (Acc, 14.0)]), 9);

        // Young centre-back and target forward: Resistance first, then Quickness.
        let strong = [(Str, 15.0), (Jum, 15.0)];
        assert_eq!(focus_for("DC", "cb_ip", 20.0, 12.0, &[]), 11);
        assert_eq!(focus_for("DC", "cb_ip", 20.0, 12.0, &strong), 9);
        assert_eq!(focus_for("ST", "tf", 20.0, 12.0, &[]), 11);

        // Young full-back: Endurance only until Stamina 13 and Work Rate 9.
        assert_eq!(focus_for("D_LR", "fb_ip", 20.0, 12.0, &[]), 12);
        assert_eq!(focus_for("D_LR", "fb_ip", 20.0, 12.0, &[(Sta, 13.0)]), 9);

        // The same striker leaves the physical stages after 24.
        assert_eq!(focus_for("ST", "cf_ip", 24.0, 12.0, &[]), 9);
        assert!((13..=27).contains(&focus_for("ST", "cf_ip", 25.0, 12.0, &[])));
    }

    #[test]
    fn senior_focus_follows_role_gaps_and_never_aerial_or_none() {
        use Attr::*;
        // Heading and Bravery are a centre-back's worst attributes, yet Aerial is never advised.
        assert_ne!(focus_for("DC", "cb_ip", 28.0, 14.0, &[(Hea, 6.0), (Bra, 6.0)]), 28);
        assert_eq!(focus_for("DC", "cb_ip", 28.0, 15.0, &[(Mar, 8.0)]), 27);
        // A senior striker's poor defending never outranks his in-possession role.
        let poor_defending = [(Pos, 5.0), (Mar, 5.0), (Tck, 5.0), (Wor, 7.0), (Fin, 11.0)];
        assert_eq!(focus_for("ST", "cf_ip", 29.0, 14.0, &poor_defending), 22);
        // No gaps left: keep the weaker physical pair up instead of "None".
        assert_eq!(focus_for("MC", "cm_ip", 28.0, 16.0, &[(Sta, 12.0)]), 12);
    }

    #[test]
    fn rest_rules_cap_good_condition_at_normal_for_pressing_with_injury_prone_squad() {
        let (mut tactic, mut squad) = test_squad_and_tactic();
        let inj = ScoutHid::KEYS[ScoutHid::Inj as usize];
        for p in &mut squad {
            p.hid.insert(inj.into(), 16.0);
        }
        let tiers = |t: &Tactic, s: &[Player]| -> Vec<i32> {
            build_rest_rules(t, s, Lang::En)
                .iter()
                .map(|r| r.intensity_id)
                .collect()
        };

        tactic.ti.insert("trigger".into(), 4);
        tactic.ti.insert("tempo".into(), 4);
        assert_eq!(tiers(&tactic, &squad), [0, 0, 0, 2, 2]);

        // Same squad, no pressing demand: back to the ZaZ rule.
        tactic.ti.insert("trigger".into(), 2);
        tactic.ti.insert("tempo".into(), 2);
        tactic.ti.insert("def_trans".into(), 1);
        assert_eq!(tiers(&tactic, &squad), [0, 0, 0, 3, 3]);
    }

    #[test]
    fn additional_focuses_29_and_calendar_sessions_valid() {
        assert_eq!(ADDITIONAL_FOCUSES.len(), 29);
        let focus_ids: HashSet<i32> = ADDITIONAL_FOCUSES.iter().map(|f| f.id).collect();
        assert_eq!(focus_ids.len(), 29);
        assert!(focus_ids.contains(&-1));
        for id in 5..=32 {
            assert!(focus_ids.contains(&id), "missing focus id {id}");
            let f = additional_focus(id).unwrap();
            assert!(!f.en.is_empty() && !f.pt.is_empty() && !f.attrs.is_empty());
        }

        assert_eq!(TRAINING_SESSIONS.len(), 28);
        let sess_ids: HashSet<i32> = TRAINING_SESSIONS.iter().map(|s| s.id).collect();
        assert_eq!(sess_ids.len(), 28);
        for id in (0..=7)
            .chain(100..=108)
            .chain(200..=203)
            .chain(300..=304)
            .chain(400..=401)
        {
            let s = training_session(id).unwrap_or_else(|| panic!("missing session {id}"));
            assert!(!s.en.is_empty() && !s.pt.is_empty());
        }
    }

    #[test]
    fn oop_role_mapping_covers_every_oop_role_in_roles() {
        let mut count = 0usize;
        for r in ROLES.iter().filter(|r| r.phase == Phase::Oop) {
            count += 1;
            let (id, label) = oop_role_to_training_id(r.id);
            if r.groups.contains(&PosGroup::Gk) {
                assert_eq!(id, 50, "GK OOP role {} should map to 50", r.id);
                assert_eq!(label, "None");
            } else {
                assert!(
                    (-28..=7).contains(&id),
                    "outfield OOP role {} mapped out of range: {id}",
                    r.id
                );
                assert_ne!(label, "None", "outfield OOP role {} has None label", r.id);
            }
        }
        assert_eq!(count, 38);
    }

    #[test]
    fn optimize_training_covers_squad_intensities_mentoring_and_schedules() {
        let (tactic, squad) = test_squad_and_tactic();
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);

        for mode in [
            ScheduleMode::PreSeason,
            ScheduleMode::OneMatch,
            ScheduleMode::TwoMatches,
            ScheduleMode::NoMatch,
        ] {
            let plan = optimize_training(&tactic, &squad, &audit, mode, FitMode::Pure, None, Lang::En);
            assert_eq!(plan.mode, mode);
            assert_eq!(plan.week.len(), 7);
            for (i, d) in plan.week.iter().enumerate() {
                assert_eq!(d.day_idx, i);
                for &sid in &d.sessions {
                    assert!(
                        training_session(sid).is_some(),
                        "invalid session {sid} in {mode:?} day {i}"
                    );
                }
            }
            assert_eq!(plan.rest_rules.len(), 5);
            for (idx, rr) in plan.rest_rules.iter().enumerate() {
                assert_eq!(rr.tier, idx as i32);
                let expected = if idx < 3 { 0 } else { 3 };
                assert_eq!(rr.intensity_id, expected, "tier {idx}");
            }
        }

        let plan = optimize_training(
            &tactic,
            &squad,
            &audit,
            ScheduleMode::OneMatch,
            FitMode::Pure,
            None,
            Lang::En,
        );
        assert_eq!(plan.individual.len(), squad.len());
        let first_non_starter = plan.individual.iter().position(|r| !r.is_starter).unwrap();
        assert_eq!(first_non_starter, 11);
        assert!(plan.individual[..11].iter().all(|r| r.is_starter));
        assert!(plan.individual[11..].iter().all(|r| !r.is_starter));

        // Fit youngster -> Automatic, so the rest rules set the load
        let wonderkid = plan
            .individual
            .iter()
            .find(|r| r.player_id == "mc3")
            .unwrap();
        assert_eq!(wonderkid.intensity, TrainingIntensity::Automatic);

        // Injury-prone or age >= 32 veteran -> Half intensity
        let fragile = plan
            .individual
            .iter()
            .find(|r| r.player_id == "st2")
            .unwrap();
        assert_eq!(fragile.intensity, TrainingIntensity::Half);
        assert_eq!(fragile.intensity.fm_id(), 0);

        let old_vet = plan
            .individual
            .iter()
            .find(|r| r.player_id == "dc3")
            .unwrap();
        assert_eq!(old_vet.intensity, TrainingIntensity::Half);

        // Unsafe mentor flagged and excluded from mentoring groups
        assert!(plan
            .unsafe_mentors
            .contains(&"Veteran Bad Mentor".to_string()));
        for g in &plan.mentoring_groups {
            assert_eq!(g.members.len(), 3, "FM27 groups hold exactly three players");
            assert_eq!(g.members.iter().filter(|m| m.is_mentor).count(), 1);
            assert!(g
                .members
                .iter()
                .all(|m| m.player_name != "Veteran Bad Mentor"));
        }
        assert!(!plan.mentoring_groups.is_empty());
        assert!(plan.mentoring_groups.len() <= MAX_MENTORING_GROUPS);
    }

    #[test]
    fn players_train_only_positions_they_play() {
        let (mut tactic, mut squad) = test_squad_and_tactic();
        let winger = |id: &str| {
            let mut p = make_player(id, id, &["AM_LR:R"], 22.0, 120.0, 140.0);
            let ratings = [("amr", 20.0), ("dm", 3.0), ("stc", 16.0)];
            p.pos_r = ratings.map(|(k, v)| (k.to_string(), v)).into();
            p
        };
        squad.extend([winger("misplaced"), winger("spare")]);
        // A shape without wingers, and one of them picked as a defensive midfielder.
        tactic = crate::engine::retarget_tactic(&tactic, "3-5-2", "5-3-2 WB", Lang::En);
        let dm = tactic.slots.iter_mut().find(|s| s.ip_code == "DM").unwrap();
        dm.pid = Some("misplaced".into());
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);
        let mode = ScheduleMode::OneMatch;
        let plan = optimize_training(&tactic, &squad, &audit, mode, FitMode::Pure, None, Lang::En);
        for id in ["misplaced", "spare"] {
            let rec = plan.individual.iter().find(|r| r.player_id == id).unwrap();
            assert_eq!(rec.slot_code, "AMR", "{id}");
        }
    }

    #[test]
    fn backups_train_neither_a_strange_defending_role_nor_a_second_position() {
        let (tactic, mut squad) = test_squad_and_tactic();
        // The wide midfielders of this shape defend as wing-backs.
        let tactic = crate::engine::retarget_tactic(&tactic, "3-4-3 DM", "5-2-3 WB", Lang::En);
        let mut wide = make_player("wide", "wide", &["M_LR:R"], 22.0, 120.0, 140.0);
        wide.pos_r = BTreeMap::from([("mr".to_string(), 20.0), ("wbr".to_string(), 1.0)]);
        // As read live from FM: positions without ratings, and which of them are natural.
        let mut live = make_player("live", "live", &["D_LR:R", "MC"], 22.0, 120.0, 140.0);
        live.nat_pos = vec!["MC".into()];
        squad.extend([wide, live]);
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);
        let mode = ScheduleMode::OneMatch;
        let plan = optimize_training(&tactic, &squad, &audit, mode, FitMode::Pure, None, Lang::En);
        let rec = |id: &str| plan.individual.iter().find(|r| r.player_id == id).unwrap();
        assert_eq!(rec("wide").slot_code, "MR");
        assert!(role_by_id(rec("wide").oop_role_id).unwrap().groups.contains(&PosGroup::MLr));
        assert_eq!(rec("live").slot_code, "MC");
    }

    #[test]
    fn high_controversy_veteran_is_kept_out_of_mentoring() {
        let (tactic, mut squad) = test_squad_and_tactic();
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);
        let mentor = optimize_training(
            &tactic,
            &squad,
            &audit,
            ScheduleMode::OneMatch,
            FitMode::Pure,
            None,
            Lang::En,
        )
            .mentoring_groups
            .iter()
            .flat_map(|g| &g.members)
            .find(|m| m.is_mentor)
            .map(|m| m.player_id.clone())
            .expect("fixture squad yields a mentor");
        let p = squad.iter_mut().find(|p| p.id == mentor).unwrap();
        p.pers.insert("controversy".into(), 17.0);
        let name = p.name.clone();

        let plan = optimize_training(
            &tactic,
            &squad,
            &audit,
            ScheduleMode::OneMatch,
            FitMode::Pure,
            None,
            Lang::En,
        );
        assert!(plan.unsafe_mentors.contains(&name));
        assert!(plan
            .mentoring_groups
            .iter()
            .flat_map(|g| &g.members)
            .all(|m| m.player_id != mentor));
    }

    #[test]
    fn mentors_limit_groups_and_each_player_joins_one() {
        let strong = |id: &str, name: &str| {
            let mut p = make_player(id, name, &["DC"], 30.0, 130.0, 130.0);
            p.pers.insert("professionalism".into(), 16.0);
            p.a.insert(Attr::Det, 16.0);
            p
        };
        // Mentee priority = headroom + youth bonus; headroom 10..=50 ranks m1 lowest.
        let mentee = |i: u32| {
            let ca = 100.0;
            make_player(
                &format!("m{i}"),
                &format!("Mentee {i}"),
                &["DC"],
                19.0,
                ca,
                ca + 10.0 * i as f32,
            )
        };
        let mut players = vec![strong("v1", "Vet One"), strong("v2", "Vet Two")];
        players.extend((1..=5).map(mentee));

        let (groups, unsafe_mentors) = build_mentoring(&players, &[], Lang::En);

        assert!(unsafe_mentors.is_empty());
        assert_eq!(groups.len(), 2);
        let mut ids: Vec<&str> = groups
            .iter()
            .flat_map(|g| g.members.iter().map(|m| m.player_id.as_str()))
            .collect();
        assert_eq!(ids.len(), 6);
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 6, "a player appears in two groups");
        assert!(!ids.contains(&"m1"), "lowest-priority mentee is left out");
    }

    #[test]
    fn preseason_weeks_hold_two_conditioning_sessions_and_no_heavy_one() {
        let (tactic, squad) = test_squad_and_tactic();
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);
        let mode = ScheduleMode::PreSeason;
        let plan = optimize_training(&tactic, &squad, &audit, mode, FitMode::Pure, None, Lang::En);
        let free_week: Vec<BridgeCalendarDay> = (9..=15)
            .map(|d| BridgeCalendarDay {
                date: format!("2029-07-{d:02}"),
                day_name: String::new(),
                is_match_day: false,
                slots: (0..3)
                    .map(|slot_idx| BridgeCalendarSlot {
                        slot_idx,
                        can_edit: true,
                        session_id: -5,
                        session_name: String::new(),
                        category_id: 0,
                    })
                    .collect(),
            })
            .collect();
        let planned: Vec<i32> = plan.week.iter().flat_map(|d| d.sessions).collect();
        let applied: Vec<i32> = build_calendar_week_edits(&free_week, &plan)
            .iter()
            .map(|e| e.new_session_id)
            .collect();
        for sessions in [planned, applied] {
            assert_eq!(sessions.len(), 21);
            assert_eq!(sessions.iter().filter(|&&s| s == 303).count(), 2);
            assert!(!sessions.contains(&304));
        }
    }

    #[test]
    fn build_calendar_week_edits_respects_match_days_and_non_editable_slots() {
        let (tactic, squad) = test_squad_and_tactic();
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);
        let plan = optimize_training(
            &tactic,
            &squad,
            &audit,
            ScheduleMode::OneMatch,
            FitMode::Pure,
            None,
            Lang::En,
        );

        let mk_day = |date: &str, is_match_day: bool, slots: [(i32, bool, i32); 3]| BridgeCalendarDay {
            date: date.into(),
            day_name: date.into(),
            is_match_day,
            slots: slots
                .into_iter()
                .map(|(slot_idx, can_edit, session_id)| BridgeCalendarSlot {
                    slot_idx,
                    can_edit,
                    session_id,
                    session_name: String::new(),
                    category_id: 0,
                })
                .collect(),
        };

        // Match on day 2 (2026-09-09) -> day 1 gets Match Prep [109, 106, 300], day 3 gets Recovery [301, 300, 300]
        let days = vec![
            mk_day("2026-09-07", false, [(0, true, 300), (1, true, 300), (2, false, 300)]),
            mk_day("2026-09-08", false, [(0, true, 0), (1, true, 106), (2, true, 300)]),
            mk_day("2026-09-09", true, [(0, false, 999), (1, false, 999), (2, true, 300)]),
            mk_day("2026-09-10", false, [(0, true, 200), (1, true, 300), (2, true, 302)]),
            mk_day("2026-09-11", false, [(0, false, 300), (1, true, 300), (2, true, 300)]),
        ];

        let edits = build_calendar_week_edits(&days, &plan);
        // No match day edits
        assert!(edits.iter().all(|e| e.date != "2026-09-09"));
        // Non-editable slots skipped
        assert!(!edits.iter().any(|e| e.date == "2026-09-07" && e.slot_idx == 2));
        assert!(!edits.iter().any(|e| e.date == "2026-09-11" && e.slot_idx == 0));

        // Day before match: slot 0 -> 101 (Ball Progression), slot 1 already 106 (skipped), slot 2 already 300 (skipped)
        assert!(edits.iter().any(|e| e.date == "2026-09-08" && e.slot_idx == 0 && e.new_session_id == 101));
        assert!(!edits.iter().any(|e| e.date == "2026-09-08" && e.slot_idx == 1));

        // Day after match: slot 0 -> 301, slot 1 already 300 (skipped), slot 2 -> 300
        assert!(edits.iter().any(|e| e.date == "2026-09-10" && e.slot_idx == 0 && e.new_session_id == 301));
        assert!(edits.iter().any(|e| e.date == "2026-09-10" && e.slot_idx == 2 && e.new_session_id == 300));
    }

    #[test]
    fn optimize_coach_assignments_covers_all_balances_load_and_minimizes_diff() {
        let cat = |cat_id: i32, can_assign: bool, is_assigned: bool, stars: i32| BridgeCoachCategory {
            cat_id,
            can_assign,
            is_assigned,
            stars,
        };

        let live = BridgeCoachAssignments {
            coaches: vec![
                // GK specialist (2 assignable categories: 0, 1)
                BridgeCoachEntry {
                    person_id: 1,
                    internal_id: 101,
                    name: "GK Coach".into(),
                    categories: (0..=8)
                        .map(|id| cat(id, id <= 1, id == 0, if id <= 1 { 18 } else { 0 }))
                        .collect(),
                },
                // Fitness specialist (2 assignable categories: 2, 3)
                BridgeCoachEntry {
                    person_id: 2,
                    internal_id: 102,
                    name: "Fitness Coach".into(),
                    categories: (0..=8)
                        .map(|id| cat(id, id == 2 || id == 3, false, if id == 2 || id == 3 { 16 } else { 0 }))
                        .collect(),
                },
                // General coaches able to cover 4..=8 (and already over-assigned to 4..=8)
                BridgeCoachEntry {
                    person_id: 3,
                    internal_id: 103,
                    name: "Coach A".into(),
                    categories: (0..=8)
                        .map(|id| cat(id, id >= 4, id >= 4, if id >= 4 { 15 } else { 0 }))
                        .collect(),
                },
                BridgeCoachEntry {
                    person_id: 4,
                    internal_id: 104,
                    name: "Coach B".into(),
                    categories: (0..=8)
                        .map(|id| cat(id, id >= 4, false, if id >= 4 { 14 } else { 0 }))
                        .collect(),
                },
                BridgeCoachEntry {
                    person_id: 5,
                    internal_id: 105,
                    name: "Coach C".into(),
                    categories: (0..=8)
                        .map(|id| cat(id, id >= 4, false, if id >= 4 { 13 } else { 0 }))
                        .collect(),
                },
            ],
            workloads: Vec::new(),
            best_stars: Vec::new(),
        };

        let plan = optimize_coach_assignments(&live, Lang::En);
        assert_eq!(plan.total_categories, 9);
        assert_eq!(plan.covered_categories, 9);

        // Apply diff onto live state and verify invariants
        let mut assigned: HashMap<(i64, i32), bool> = HashMap::new();
        for c in &live.coaches {
            for k in &c.categories {
                assigned.insert((c.internal_id, k.cat_id), k.is_assigned);
            }
        }
        for ch in &plan.changes {
            let coach = live
                .coaches
                .iter()
                .find(|c| c.internal_id == ch.coach_internal_id)
                .unwrap();
            let cat_entry = coach.categories.iter().find(|k| k.cat_id == ch.cat_id).unwrap();
            assert!(cat_entry.can_assign, "attempted change on non-assignable category");
            assert_ne!(cat_entry.is_assigned, ch.assign, "redundant change emitted");
            assigned.insert((ch.coach_internal_id, ch.cat_id), ch.assign);
        }

        // Every category 0..=8 covered, max load per coach <= 2
        for cat_id in 0..=8 {
            assert!(
                live.coaches
                    .iter()
                    .any(|c| assigned[&(c.internal_id, cat_id)]),
                "category {cat_id} uncovered"
            );
        }
        for c in &live.coaches {
            let load = (0..=8).filter(|&id| assigned[&(c.internal_id, id)]).count();
            assert!((1..=2).contains(&load), "coach {} unbalanced load {load}", c.name);
        }
        // Specialists assigned to both their categories
        assert!(assigned[&(101, 0)] && assigned[&(101, 1)]);
        assert!(assigned[&(102, 2)] && assigned[&(102, 3)]);

        // Re-running on the resulting state produces 0 changes (minimal diff)
        let mut updated = live;
        for c in &mut updated.coaches {
            for k in &mut c.categories {
                k.is_assigned = assigned[&(c.internal_id, k.cat_id)];
            }
        }
        let rerun = optimize_coach_assignments(&updated, Lang::En);
        assert!(rerun.changes.is_empty());
    }

    #[test]
    fn civil_date_helpers_handle_leap_years_weekdays_and_mondays() {
        assert_eq!(parse_ymd("2026-07-13"), Some((2026, 7, 13)));
        assert_eq!(parse_ymd("2024-02-29"), Some((2024, 2, 29)));
        assert_eq!(parse_ymd("2025-02-29"), None);
        assert_eq!(parse_ymd("2026-13-01"), None);

        assert_eq!(ymd_to_days(1970, 1, 1), 0);
        assert_eq!(days_to_ymd(0), (1970, 1, 1));
        assert_eq!(weekday_mon0(1970, 1, 1), 3); // Thursday
        assert_eq!(weekday_mon0(2026, 7, 13), 0); // Monday
        assert_eq!(weekday_mon0(2026, 8, 16), 6); // Sunday
        assert_eq!(monday_of_week("2026-08-16").as_deref(), Some("2026-08-10"));
        assert_eq!(monday_of_week("2026-07-13").as_deref(), Some("2026-07-13"));
    }

    #[test]
    fn build_calendar_grid_edits_aligns_weekdays_skips_matches_and_keeps_recovery() {
        let mk_day = |date: &str, is_match_day: bool, slots: [(i32, bool, i32); 3]| BridgeCalendarDay {
            date: date.into(),
            day_name: date.into(),
            is_match_day,
            slots: slots
                .into_iter()
                .map(|(slot_idx, can_edit, session_id)| BridgeCalendarSlot {
                    slot_idx,
                    can_edit,
                    session_id,
                    session_name: String::new(),
                    category_id: 0,
                })
                .collect(),
        };

        let grid: [[i32; 3]; 7] = [
            [0, 200, 300],   // Mon
            [1, 203, 300],   // Tue
            [2, 201, 302],   // Wed
            [3, 202, 300],   // Thu
            [109, 106, 300], // Fri
            [109, 300, 300], // Sat
            [301, 300, 300], // Sun
        ];

        // Start on Wednesday 2026-09-09 (match day), Thursday 2026-09-10 (post-match recovery),
        // Friday 2026-09-11 (grid[4] = [109, 106, 300] with slot 0 locked).
        let days = vec![
            mk_day("2026-09-09", true, [(0, false, 999), (1, false, 999), (2, true, 300)]),
            mk_day("2026-09-10", false, [(0, true, 3), (1, true, 202), (2, true, 302)]),
            mk_day("2026-09-11", false, [(0, false, 300), (1, true, 300), (2, true, 300)]),
        ];

        let edits = build_calendar_grid_edits(&days, &grid);
        assert!(edits.iter().all(|e| e.date != "2026-09-09"));
        // Post-match day overrides Thursday grid with [301, 300, 300]
        assert!(edits.iter().any(|e| e.date == "2026-09-10" && e.slot_idx == 0 && e.new_session_id == 301));
        assert!(edits.iter().any(|e| e.date == "2026-09-10" && e.slot_idx == 1 && e.new_session_id == 300));
        assert!(edits.iter().any(|e| e.date == "2026-09-10" && e.slot_idx == 2 && e.new_session_id == 300));
        // Friday uses grid[4], skips locked slot 0, changes slot 1 to 106, skips slot 2 already 300
        assert!(!edits.iter().any(|e| e.date == "2026-09-11" && e.slot_idx == 0));
        assert!(edits.iter().any(|e| e.date == "2026-09-11" && e.slot_idx == 1 && e.new_session_id == 106));
        assert!(!edits.iter().any(|e| e.date == "2026-09-11" && e.slot_idx == 2));
    }

    #[test]
    fn fm_schedule_to_template_infers_modes_for_custom_and_builtin() {
        let mk = |uid: i64, name: &str, category: &str, is_custom: bool, match_variant: i64| BridgeFmSchedule {
            uid,
            name: name.into(),
            category: category.into(),
            is_custom,
            builtin_cat_id: 1,
            match_variant,
            sub_variant: 0,
            description: None,
        };

        let pre = fm_schedule_to_template(&mk(10, "Preseason Fitness", "Pre-Season", false, 0));
        assert_eq!(pre.id, "fm:builtin:10");
        assert_eq!(pre.source, ScheduleTemplateSource::FmBuiltin);
        assert_eq!(pre.recommended_mode, Some(ScheduleMode::PreSeason));

        let no_m = fm_schedule_to_template(&mk(11, "Gegenpress", "Tactical", false, 0));
        assert_eq!(no_m.recommended_mode, Some(ScheduleMode::NoMatch));

        let one_m = fm_schedule_to_template(&mk(12, "Sat Match Balanced", "General", true, 1));
        assert_eq!(one_m.id, "fm:custom:12");
        assert_eq!(one_m.source, ScheduleTemplateSource::FmCustom);
        assert_eq!(one_m.recommended_mode, Some(ScheduleMode::OneMatch));

        let two_m = fm_schedule_to_template(&mk(13, "Congested Wed Sat", "Custom", true, 0));
        assert_eq!(two_m.recommended_mode, Some(ScheduleMode::TwoMatches));

        let two_v = fm_schedule_to_template(&mk(14, "Balanced", "General", false, 2));
        assert_eq!(two_v.recommended_mode, Some(ScheduleMode::TwoMatches));
    }

    #[test]
    fn json_schedule_import_export_supports_all_shapes_and_roundtrips() {
        // Single object with mixed IDs and EN/PT names/aliases
        let single = r#"{
            "name": "Meta Attacking",
            "category": "Custom",
            "recommended_mode": "OneMatch",
            "days": [
                ["Passing Style", 200, "Team Bonding"],
                ["Build Up", "Possession Ball Work", "Rest"],
                ["Chance Creation", 201, "Light Conditioning"],
                ["In Possession Shape", 202, 300],
                ["Match Prep", "Corners", "Descanso"],
                [109, "Rest", "Rest"],
                ["Recovery", 300, 300]
            ]
        }"#;
        let parsed_single = parse_schedule_templates_json(single).unwrap();
        assert_eq!(parsed_single.len(), 1);
        assert_eq!(parsed_single[0].id, "json:meta-attacking");
        assert_eq!(parsed_single[0].source, ScheduleTemplateSource::ImportedJson);
        assert_eq!(parsed_single[0].recommended_mode, Some(ScheduleMode::OneMatch));
        let g = parsed_single[0].grid.unwrap();
        assert_eq!(g[0], [0, 200, 400]);
        assert_eq!(g[4], [101, 106, 300]);
        assert_eq!(g[5], [101, 300, 300]);
        assert_eq!(g[6], [301, 300, 300]);

        // Array with duplicate names -> deduplicated IDs
        let arr = r#"[
            {
                "name": "Weekend Prep",
                "grid": [[0,200,300],[1,201,300],[2,202,300],[3,203,300],[109,106,300],[109,300,300],[301,300,300]]
            },
            {
                "name": "Weekend Prep",
                "recommended_mode": "NoMatch",
                "grid": [[0,200,302],[1,203,300],[2,201,400],[3,202,302],[4,200,300],[0,203,300],[300,300,300]]
            }
        ]"#;
        let parsed_arr = parse_schedule_templates_json(arr).unwrap();
        assert_eq!(parsed_arr.len(), 2);
        assert_eq!(parsed_arr[0].id, "json:weekend-prep");
        assert_eq!(parsed_arr[1].id, "json:weekend-prep-2");
        assert_eq!(parsed_arr[1].recommended_mode, Some(ScheduleMode::NoMatch));

        // Round-trip export of built-in templates -> wrapper { "schedules": [...] }
        let (tactic, squad) = test_squad_and_tactic();
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);
        let plan = optimize_training(
            &tactic,
            &squad,
            &audit,
            ScheduleMode::OneMatch,
            FitMode::Pure,
            None,
            Lang::En,
        );
        let builtins = builtin_app_schedule_templates(&plan);
        assert_eq!(builtins.len(), 4);

        let exported = export_schedule_templates_json(&builtins).unwrap();
        let reimported = parse_schedule_templates_json(&exported).unwrap();
        assert_eq!(reimported.len(), 4);
        for (orig, imp) in builtins.iter().zip(reimported.iter()) {
            assert_eq!(orig.name, imp.name);
            assert_eq!(orig.category, imp.category);
            assert_eq!(orig.recommended_mode, imp.recommended_mode);
            assert_eq!(orig.grid, imp.grid);
        }

        // Error cases: invalid session name, invalid session ID, wrong day count
        assert!(parse_schedule_templates_json(
            r#"{"name":"Bad","grid":[["NoSuchSession",300,300],[300,300,300],[300,300,300],[300,300,300],[300,300,300],[300,300,300],[300,300,300]]}"#
        ).is_err());
        assert!(parse_schedule_templates_json(
            r#"{"name":"BadId","grid":[[999,300,300],[300,300,300],[300,300,300],[300,300,300],[300,300,300],[300,300,300],[300,300,300]]}"#
        ).is_err());
        assert!(parse_schedule_templates_json(
            r#"{"name":"Short","grid":[[300,300,300]]}"#
        ).is_err());
    }

    #[test]
    fn plan_season_schedules_classifies_weeks_formats_labels_and_caps_at_52() {
        let (tactic, squad) = test_squad_and_tactic();
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);
        let plan = optimize_training(
            &tactic,
            &squad,
            &audit,
            ScheduleMode::OneMatch,
            FitMode::Pure,
            None,
            Lang::En,
        );
        let mut templates = builtin_app_schedule_templates(&plan);
        templates.push(fm_schedule_to_template(&BridgeFmSchedule {
            uid: 777,
            name: "Custom Double Week".into(),
            category: "Custom".into(),
            is_custom: true,
            builtin_cat_id: 0,
            match_variant: 2,
            sub_variant: 0,
            description: None,
        }));

        let mut rules = SeasonScheduleRules::default();
        rules.set(ScheduleMode::TwoMatches, "fm:custom:777".into());

        let fix = |date: &str, comp_name: &str, is_friendly: bool| BridgeSeasonFixture {
            date: date.into(),
            comp_id: if is_friendly { 0 } else { 10 },
            comp_name: comp_name.into(),
            is_friendly,
            home_team_id: 1,
            away_team_id: 2,
        };

        let fixtures = vec![
            fix("2026-07-13", "Friendly", true),               // Week 1 (Mon Jul 13): PreSeason
            fix("2026-07-25", "Friendly", true),               // Week 2 (Mon Jul 20): PreSeason
            // Week 3 (Mon Jul 27): no matches, still before first competitive match -> PreSeason
            fix("2026-08-16", "Liga Portugal Betclic", false), // Week 5 (Mon Aug 10): OneMatch
            // Week 6 (Mon Aug 17): 0 matches -> NoMatch
            fix("2026-08-26", "Champions League", false),      // Week 7 (Mon Aug 24): TwoMatches
            fix("2026-08-30", "Liga Portugal Betclic", false),
        ];

        // end_date earlier than last fixture -> derives end from 2026-08-30
        let weeks = plan_season_schedules("2026-07-15", "2026-08-01", &fixtures, &rules, &templates);
        assert_eq!(weeks.len(), 7);

        assert_eq!(weeks[0].week_start, "2026-07-13");
        assert_eq!(weeks[0].week_end, "2026-07-19");
        assert_eq!(weeks[0].mode, ScheduleMode::PreSeason);
        assert_eq!(weeks[0].match_labels, vec!["Mon 13 Jul · Friendly"]);
        assert_eq!(weeks[0].template_id, "preset:meta_preseason");
        assert!(!weeks[0].uses_native_fm_schedule);

        assert_eq!(weeks[2].mode, ScheduleMode::PreSeason);
        assert!(weeks[2].match_dates.is_empty());

        // Week starting 2026-08-10 has first competitive match on Sun 16 Aug -> OneMatch
        assert_eq!(weeks[4].week_start, "2026-08-10");
        assert_eq!(weeks[4].mode, ScheduleMode::OneMatch);
        assert_eq!(weeks[4].match_labels, vec!["Sun 16 Aug · Liga Portugal Betclic"]);
        assert_eq!(weeks[4].template_id, "preset:meta_1match");

        // Week starting 2026-08-17 -> NoMatch
        assert_eq!(weeks[5].mode, ScheduleMode::NoMatch);
        assert_eq!(weeks[5].template_id, "preset:meta_nomatch");

        // Week starting 2026-08-24 -> TwoMatches using native FM schedule
        assert_eq!(weeks[6].mode, ScheduleMode::TwoMatches);
        assert_eq!(weeks[6].match_dates.len(), 2);
        assert_eq!(weeks[6].template_id, "fm:custom:777");
        assert!(weeks[6].uses_native_fm_schedule);

        // Empty fixtures -> all NoMatch
        let empty_weeks = plan_season_schedules("2026-08-10", "2026-08-30", &[], &rules, &templates);
        assert_eq!(empty_weeks.len(), 3);
        assert!(empty_weeks.iter().all(|w| w.mode == ScheduleMode::NoMatch));

        // 52-week cap
        let capped = plan_season_schedules("2026-07-06", "2028-07-06", &[], &rules, &templates);
        assert_eq!(capped.len(), 52);
    }

    #[test]
    fn plan_season_schedules_applies_week_overrides_and_falls_back_when_missing() {
        let (tactic, squad) = test_squad_and_tactic();
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);
        let plan = optimize_training(
            &tactic,
            &squad,
            &audit,
            ScheduleMode::OneMatch,
            FitMode::Pure,
            None,
            Lang::En,
        );
        let mut templates = builtin_app_schedule_templates(&plan);
        templates.push(fm_schedule_to_template(&BridgeFmSchedule {
            uid: 888,
            name: "Recovery Week Override".into(),
            category: "Custom".into(),
            is_custom: true,
            builtin_cat_id: 0,
            match_variant: 0,
            sub_variant: 0,
            description: None,
        }));

        let mut rules = SeasonScheduleRules::default();
        rules.set_week_override("2026-08-10".into(), "fm:custom:888".into());
        rules.set_week_override("2026-08-17".into(), "fm:custom:999999".into());
        assert_eq!(rules.override_for_week("2026-08-10"), Some("fm:custom:888"));
        assert_eq!(rules.override_for_week("2026-08-24"), None);

        let fixtures = vec![BridgeSeasonFixture {
            date: "2026-08-15".into(),
            comp_id: 10,
            comp_name: "Liga".into(),
            is_friendly: false,
            home_team_id: 1,
            away_team_id: 2,
        }];

        let weeks = plan_season_schedules("2026-08-10", "2026-08-30", &fixtures, &rules, &templates);
        assert_eq!(weeks.len(), 3);

        // Week 1 (2026-08-10) has valid override -> takes precedence over OneMatch rule
        assert_eq!(weeks[0].week_start, "2026-08-10");
        assert_eq!(weeks[0].mode, ScheduleMode::OneMatch);
        assert_eq!(weeks[0].template_id, "fm:custom:888");
        assert_eq!(weeks[0].template_name, "Recovery Week Override");
        assert!(weeks[0].uses_native_fm_schedule);
        assert!(weeks[0].is_overridden);

        // Week 2 (2026-08-17) has missing override ID -> falls back cleanly to NoMatch rule
        assert_eq!(weeks[1].week_start, "2026-08-17");
        assert_eq!(weeks[1].mode, ScheduleMode::NoMatch);
        assert_eq!(weeks[1].template_id, "preset:meta_nomatch");
        assert!(!weeks[1].is_overridden);

        // Week 3 (2026-08-24) has no override -> uses NoMatch rule
        assert_eq!(weeks[2].week_start, "2026-08-24");
        assert_eq!(weeks[2].template_id, "preset:meta_nomatch");
        assert!(!weeks[2].is_overridden);

        // Clear single and clear all
        rules.clear_week_override("2026-08-10");
        assert_eq!(rules.override_for_week("2026-08-10"), None);
        assert_eq!(rules.override_for_week("2026-08-17"), Some("fm:custom:999999"));
        rules.clear_all_week_overrides();
        assert!(rules.week_overrides.is_empty());
    }

    #[test]
    fn friendly_days_avoid_match_neighbours_keep_the_gap_and_prefer_saturdays() {
        let fixture = |date: &str, is_friendly| BridgeSeasonFixture {
            date: date.into(),
            comp_id: 0,
            comp_name: String::new(),
            is_friendly,
            home_team_id: 0,
            away_team_id: 0,
        };
        let scan = BridgeSeasonScan {
            current_date: "2026-07-08".into(),
            fixtures: vec![
                fixture("2026-07-11", true),
                fixture("2026-08-08", false),
                fixture("2026-08-15", false),
            ],
            ..Default::default()
        };
        let (days, missing) = suggest_friendly_days(&scan, 3, 5);
        assert_eq!(missing, 0);
        let as_days: Vec<i64> = days
            .iter()
            .map(|s| {
                let (y, m, d) = parse_ymd(s).unwrap();
                ymd_to_days(y, m, d)
            })
            .collect();
        let league = ymd_to_days(2026, 8, 8);
        let existing = ymd_to_days(2026, 7, 11);
        assert!(as_days.iter().all(|&d| d < league - 1), "{days:?}");
        assert!(
            as_days.iter().all(|&d| (d - existing).abs() >= 5),
            "{days:?}"
        );
        assert!(as_days.windows(2).all(|w| w[1] - w[0] >= 5), "{days:?}");
        assert!(days.iter().any(|s| {
            let (y, m, d) = parse_ymd(s).unwrap();
            weekday_mon0(y, m, d) == 5
        }));

        // Eight friendlies 10 days apart cannot fit before the league: place the two that do.
        let (days, missing) = suggest_friendly_days(&scan, 8, 10);
        assert_eq!((days.len(), missing), (2, 6), "{days:?}");

        // An imminent competitive match (within LEAD_DAYS) means the season has started: do not
        // skip past it and suggest friendlies between later fixtures.
        let in_season = BridgeSeasonScan {
            current_date: "2026-08-06".into(),
            fixtures: vec![fixture("2026-08-08", false), fixture("2026-08-22", false)],
            ..Default::default()
        };
        assert_eq!(suggest_friendly_days(&in_season, 3, 4), (Vec::new(), 3));

        // Blocking the middle equal-width bucket with an existing friendly must still fit all
        // requested friendlies when other days in the window remain free.
        let blocked_middle = BridgeSeasonScan {
            current_date: "2026-07-08".into(),
            fixtures: vec![fixture("2026-07-21", true), fixture("2026-08-01", false)],
            ..Default::default()
        };
        let (days, missing) = suggest_friendly_days(&blocked_middle, 3, 4);
        assert_eq!(missing, 0, "expected 3 days to fit, got {days:?}");
        assert_eq!(days.len(), 3);

        // An opener inside the lead window blocks every suggestion: never skip past it to a gap
        // between later fixtures.
        let opener_in_lead = BridgeSeasonScan {
            current_date: "2026-07-01".into(),
            fixtures: vec![
                fixture("2026-07-04", false),
                fixture("2026-07-11", false),
                fixture("2026-07-18", false),
            ],
            ..Default::default()
        };
        assert_eq!(suggest_friendly_days(&opener_in_lead, 3, 4), (Vec::new(), 3));

        // A Saturday pick in the first slice must not starve the second: 07-11 would leave no
        // day 7 days later before the 07-18 match, so the picker takes Wednesdays instead.
        let needs_lookahead = BridgeSeasonScan {
            current_date: "2026-07-03".into(),
            fixtures: vec![fixture("2026-07-18", false)],
            ..Default::default()
        };
        assert_eq!(
            suggest_friendly_days(&needs_lookahead, 2, 7),
            (vec!["2026-07-08".to_string(), "2026-07-15".to_string()], 0)
        );
    }

    #[test]
    fn plan_season_schedules_follows_freedom78_blueprint() {
        const THEMES: [&str; 4] = [
            "Build-Up and Possession",
            "Pressing and Defensive Cohesion",
            "Chance Creation and Attack",
            "Balance and Set Pieces",
        ];
        let mut names = vec![
            "Preseason W1 – Physical Foundation".to_string(),
            "Preseason W2 – Fitness Development".to_string(),
            "Preseason W3 – Fitness & Ball Work – Two Friendlies".to_string(),
            "Preseason W4 – Fitness & Tactical Integration – Wednesday Friendly".to_string(),
        ];
        for phase in ["Development", "Consolidation", "Season Run-In"] {
            for (i, theme) in THEMES.iter().enumerate() {
                for variant in ["No Match", "Sat Match", "Wed Sat Matches"] {
                    names.push(format!("{phase} {} - {theme} - {variant}", i + 1));
                }
            }
        }
        let templates: Vec<TrainingScheduleTemplate> = names
            .iter()
            .enumerate()
            .map(|(uid, name)| {
                fm_schedule_to_template(&BridgeFmSchedule {
                    uid: uid as i64 + 1,
                    name: name.clone(),
                    category: "Custom".into(),
                    is_custom: true,
                    builtin_cat_id: 0,
                    match_variant: 0,
                    sub_variant: 0,
                    description: None,
                })
            })
            .collect();
        let fix = |date: &str, is_friendly: bool| BridgeSeasonFixture {
            date: date.into(),
            comp_id: if is_friendly { 0 } else { 10 },
            comp_name: "Liga".into(),
            is_friendly,
            home_team_id: 1,
            away_team_id: 2,
        };
        let fixtures = vec![
            fix("2026-07-11", true),
            fix("2026-07-15", true),
            fix("2026-07-18", true),
            fix("2026-08-08", false), // first competitive match: week of 2026-08-03
            fix("2026-08-12", false),
            fix("2026-08-15", false),
            fix("2026-08-29", false),
        ];

        let rules = SeasonScheduleRules::default();
        let weeks =
            plan_season_schedules("2026-06-29", "2027-03-07", &fixtures, &rules, &templates);
        let name_of = |monday: &str| {
            weeks
                .iter()
                .find(|w| w.week_start == monday)
                .map(|w| w.template_name.as_str())
                .unwrap()
        };

        // Preseason: W3 with two friendlies, W4 otherwise, never the fitness-only W1 and W2.
        assert!(name_of("2026-06-29").starts_with("Preseason W4"));
        assert!(name_of("2026-07-06").starts_with("Preseason W4"));
        assert!(name_of("2026-07-13").starts_with("Preseason W3"));
        assert!(name_of("2026-07-20").starts_with("Preseason W4"));
        assert!(name_of("2026-07-27").starts_with("Preseason W4"));
        // Theme cycles from the first competitive week; variant follows the week's fixtures.
        assert_eq!(
            name_of("2026-08-03"),
            "Development 1 - Build-Up and Possession - Sat Match"
        );
        assert_eq!(
            name_of("2026-08-10"),
            "Development 2 - Pressing and Defensive Cohesion - Wed Sat Matches"
        );
        assert_eq!(
            name_of("2026-08-17"),
            "Development 3 - Chance Creation and Attack - No Match"
        );
        assert_eq!(
            name_of("2026-08-24"),
            "Development 4 - Balance and Set Pieces - Sat Match"
        );
        assert_eq!(
            name_of("2026-08-31"),
            "Development 1 - Build-Up and Possession - No Match"
        );
        // Phase from the month; the theme keeps counting across phases.
        assert_eq!(
            name_of("2026-12-07"),
            "Consolidation 3 - Chance Creation and Attack - No Match"
        );
        assert_eq!(
            name_of("2027-03-01"),
            "Season Run-In 3 - Chance Creation and Attack - No Match"
        );
        assert!(weeks
            .iter()
            .all(|w| w.uses_native_fm_schedule && !w.is_overridden));

        let off = SeasonScheduleRules {
            one_match: "fm:custom:1".into(),
            freedom78_blueprint: false,
            ..SeasonScheduleRules::default()
        };
        let weeks_off =
            plan_season_schedules("2026-08-03", "2026-08-09", &fixtures, &off, &templates);
        assert_eq!(weeks_off[0].template_id, "fm:custom:1");
    }

    #[test]
    fn live_effectiveness_lifts_least_understood_areas() {
        let (tactic, squad) = test_squad_and_tactic();
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);
        let te = LiveTacticalEffectiveness {
            tu_areas: vec![("buildup", 39), ("chance", 70)],
            ..Default::default()
        };
        let plan = |te| {
            optimize_training(
                &tactic,
                &squad,
                &audit,
                ScheduleMode::OneMatch,
                FitMode::Pure,
                te,
                Lang::En,
            )
        };
        let weight = |p: &OptimizedTrainingPlan, k| {
            p.areas.iter().find(|a| a.key == k).map_or(0, |a| a.weight)
        };
        let (before, after) = (plan(None), plan(Some(&te)));
        assert_eq!(weight(&after, "buildup"), weight(&before, "buildup") + 3);
        assert_eq!(weight(&after, "chance"), weight(&before, "chance"));
        assert!(after.areas.windows(2).all(|w| w[0].weight >= w[1].weight));
    }

    #[test]
    fn calendar_year_freedom78_youth_templates_mentoring_and_dev_advice() {
        // Calendar-year league (e.g. Brazil/MLS): opener 2026-02-02
        let opener = ymd_to_days(2026, 2, 2);
        let phase_of = |w_off: i64| match freedom78_week(opener + w_off * 7, false, Some(opener), 1) {
            Freedom78Week::Cycle { phase, .. } => phase,
            _ => panic!("expected cycle week"),
        };
        assert_eq!(phase_of(0), "Development");
        assert_eq!(phase_of(18), "Consolidation");
        assert_eq!(phase_of(30), "Season Run-In");

        // Youth templates have valid session IDs
        let youth_tpls = builtin_youth_schedule_templates();
        assert_eq!(youth_tpls.len(), 2);
        for tpl in &youth_tpls {
            for day in tpl.grid.unwrap() {
                for sid in day {
                    assert!(training_session(sid).is_some(), "invalid youth session {sid}");
                }
            }
        }

        // High-Prof (18) + Det (10) mentor is accepted and outranks Prof (12) + Det (18)
        let mut high_prof = make_player("hp", "High Prof", &["DC"], 30.0, 130.0, 130.0);
        high_prof.pers.insert("professionalism".into(), 18.0);
        high_prof.a.insert(Attr::Det, 10.0);

        let mut high_det = make_player("hd", "High Det", &["DC"], 30.0, 130.0, 130.0);
        high_det.pers.insert("professionalism".into(), 12.0);
        high_det.a.insert(Attr::Det, 18.0);

        let m1 = make_player("m1", "Kid 1", &["DC"], 18.0, 105.0, 160.0);
        let m2 = make_player("m2", "Kid 2", &["DC"], 19.0, 108.0, 158.0);
        let (groups, unsafe_m) = build_mentoring(&[high_prof, high_det, m1, m2], &[], Lang::En);
        assert!(unsafe_m.is_empty());
        assert_eq!(groups.len(), 1);
        let picked_mentor = groups[0].members.iter().find(|m| m.is_mentor).unwrap();
        assert_eq!(picked_mentor.player_id, "hp");

        // Age-gated youth development advice (16 vs 19 vs 28)
        let p16 = make_player("y16", "Teen", &["MC"], 16.0, 100.0, 155.0);
        let p19 = make_player("y19", "Prospect", &["MC"], 19.0, 115.0, 160.0);
        let p28 = make_player("s28", "Prime", &["MC"], 28.0, 145.0, 145.0);
        let a16 = youth_dev_advice(&p16, false, Lang::En).unwrap();
        let a19 = youth_dev_advice(&p19, false, Lang::En).unwrap();
        assert!(a16.contains("15–17"));
        assert!(a19.contains("18–21"));
        assert!(youth_dev_advice(&p28, true, Lang::En).is_none());
    }
