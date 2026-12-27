    use super::*;
    use crate::data::{slot_info, valid_role, TEAM_INSTRUCTIONS, TEMPLATES};
    use crate::engine::hungarian::{auto_pick_xi, tactic_from_template};
    use crate::engine::scoring::FitMode;
    use crate::engine::parsers::parse_squad;
    use crate::engine::synergy::synergy_report;
    use crate::types::{
        Attr, AttrLookup, Expectation, GameStateKind, GeneratorConfig, Lang, Mentality, Phase,
        PosGroup, PosLevel, ScoutAttrFilter, ScoutContext, ScoutFilter, ScoutHid, ScoutMatch,
        ScoutPers, ScoutPlayer, ScoutPosKey, ScoutSort, Severity, SynergyPhase,
    };
    use std::collections::{HashMap, HashSet};
    use std::path::PathBuf;
    use std::time::Instant;

    fn fixture(name: &str) -> String {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures")
            .join(name);
        std::fs::read_to_string(&p)
            .unwrap_or_else(|e| panic!("missing fixture {}: {e}", p.display()))
    }

    /// Deterministic LCG CSV generator matching `tests/gen_scout_db.cjs` (same seed & formulas).
    fn gen_scout_db_csv(n: usize, seed: u64) -> String {
        const ATTR_NAMES: [&str; 52] = [
            "crossing",
            "dribbling",
            "finishing",
            "heading",
            "long_shots",
            "marking",
            "off_the_ball",
            "passing",
            "penalty_taking",
            "tackling",
            "vision",
            "handling",
            "aerial_reach",
            "command_of_area",
            "communication",
            "kicking",
            "throwing",
            "anticipation",
            "decisions",
            "one_on_ones",
            "positioning",
            "reflexes",
            "first_touch",
            "technique",
            "flair",
            "corners",
            "teamwork",
            "work_rate",
            "long_throws",
            "eccentricity",
            "rushing_out",
            "punching",
            "acceleration",
            "free_kick_taking",
            "strength",
            "stamina",
            "pace",
            "jumping_reach",
            "leadership",
            "dirtiness",
            "balance",
            "bravery",
            "consistency",
            "aggression",
            "agility",
            "important_matches",
            "injury_proneness",
            "versatility",
            "natural_fitness",
            "determination",
            "composure",
            "concentration",
        ];
        struct Rng(u64);
        impl Rng {
            fn next_r(&mut self) -> f64 {
                self.0 = (self.0.wrapping_mul(1_103_515_245).wrapping_add(12_345)) % 2_147_483_648;
                self.0 as f64 / 2_147_483_648.0
            }
            fn ri(&mut self, a: i64, b: i64) -> i64 {
                a + (self.next_r() * ((b - a + 1) as f64)).floor() as i64
            }
        }
        let mut rng = Rng(seed);

        struct Club {
            uid: i64,
            name: String,
            nat: i64,
            rep: i64,
        }
        let clubs: Vec<Club> = (0..400)
            .map(|i| Club {
                uid: 1000 + i,
                name: format!("Club {}{}", i, if i % 7 == 0 { " \"B\"" } else { "" }),
                nat: 1 + (i % 20),
                rep: rng.ri(500, 9500),
            })
            .collect();

        let mut header: Vec<String> = vec![
            "uid",
            "unique_id",
            "name",
            "age",
            "nation_id",
            "height_cm",
            "ability_current",
            "ability_potential",
            "ability_potential_range_code",
            "reputation_current",
            "reputation_world",
            "club_uid",
            "club_name",
            "club_nation_id",
            "club_reputation",
            "on_loan",
            "loan_parent_club_name",
            "transfer_value",
            "contract_wage",
            "contract_end",
            "contract_squad_status",
            "left_foot",
            "right_foot",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        for p in ScoutPosKey::NAMES {
            header.push(format!("positions_{p}"));
        }
        for p in ScoutPers::NAMES {
            header.push(format!("personality_{p}"));
        }
        for a in ATTR_NAMES {
            header.push(format!("attributes_{a}"));
        }
        header.push("transfer_value_state".into());
        header.push("transfer_value_state_code".into());

        let mut out = String::with_capacity(n * 280 + 2048);
        out.push_str(&header.join(","));

        let csv_esc = |s: &str| -> String {
            if s.contains('"') || s.contains(',') {
                format!("\"{}\"", s.replace('"', "\"\""))
            } else {
                s.to_string()
            }
        };

        for i in 0..n {
            out.push('\n');
            let age = rng.ri(15, 38);
            let ca = ((60.0 + rng.next_r() * 110.0 - if age < 19 { 40.0 } else { 0.0 }).round()
                as i64)
                .clamp(30, 195);
            let pa = (ca + if age < 21 { rng.ri(0, 70) } else { rng.ri(0, 10) }).min(200);
            let free = rng.next_r() < 0.04;
            let c = if free {
                None
            } else {
                Some(&clubs[rng.ri(0, (clubs.len() - 1) as i64) as usize])
            };
            let main_pos = rng.ri(0, (ScoutPosKey::COUNT - 1) as i64) as usize;
            let lvl = ((ca as f64 / 10.0).round() as i64).clamp(1, 20);
            let mut atts = [0i64; 52];
            for slot in &mut atts {
                *slot = (lvl + rng.ri(-5, 5)).clamp(1, 20);
            }
            let mut posv = [0i64; ScoutPosKey::COUNT];
            for (j, slot) in posv.iter_mut().enumerate() {
                *slot = if j == main_pos {
                    20
                } else if rng.next_r() < 0.15 {
                    rng.ri(10, 18)
                } else {
                    rng.ri(1, 6)
                };
            }
            let end_y = 2027 + rng.ri(0, 4);
            let lf = rng.ri(3, 20);
            let rf = rng.ri(3, 20);
            let height = rng.ri(165, 198);
            let rep_cur = rng.ri(100, 9000);
            let rep_w = rng.ri(100, 9000);
            let on_loan = if rng.next_r() < 0.05 { "True" } else { "False" };
            let val = if free {
                String::new()
            } else {
                let mult = rng.ri(30, 120) * if age < 22 { 2 } else { 1 };
                (ca * ca * mult).to_string()
            };
            let wage = if free {
                String::new()
            } else {
                rng.ri(500, 150_000).to_string()
            };
            let end_s = if free {
                String::new()
            } else {
                format!("{end_y}-06-30")
            };

            use std::fmt::Write;
            let _ = write!(
                out,
                "{},{},Player {},{},{},{},{},{},,{},{},{},{},{},{},{},,{},{},{},Rotation,{},{}",
                100_000 + i,
                200_000 + i,
                i,
                age,
                1 + (i % 30),
                height,
                ca,
                pa,
                rep_cur,
                rep_w,
                c.map(|x| x.uid.to_string()).unwrap_or_default(),
                c.map(|x| csv_esc(&x.name)).unwrap_or_default(),
                c.map(|x| x.nat.to_string()).unwrap_or_default(),
                c.map(|x| x.rep.to_string()).unwrap_or_default(),
                on_loan,
                val,
                wage,
                end_s,
                lf,
                rf,
            );
            for v in posv {
                let _ = write!(out, ",{v}");
            }
            for _ in 0..ScoutPers::COUNT {
                let _ = write!(out, ",{}", rng.ri(1, 20));
            }
            for v in atts {
                let _ = write!(out, ",{v}");
            }
            out.push_str(",ok,0");
        }
        out
    }

    // Parity #15: generator produces valid, coherent tactics with reasons across 3 squads × 3 expectations
    #[test]
    fn parity_15_generator_3_squads_3_expectations() {
        for f in ["fmsave_players.csv", "squad_en.csv", "squad_de.csv"] {
            let ps = parse_squad(&fixture(f), Lang::Pt).players;
            let must = vec![ps[3].id.clone()];
            let star = ps[14].id.clone();
            for exp in [Expectation::Title, Expectation::Mid, Expectation::Low] {
                let cfg = GeneratorConfig {
                    expect: exp,
                    must: must.clone(),
                    star: Some(star.clone()),
                    ..GeneratorConfig::default()
                };
                let r = generate_tactic(&ps, &cfg, Lang::Pt, |_| {}).expect("generator result");
                for x in std::iter::once(&r.main).chain(r.alts.iter()) {
                    let t = &x.tactic;
                    let pids: HashSet<&str> =
                        t.slots.iter().filter_map(|s| s.pid.as_deref()).collect();
                    assert_eq!(pids.len(), 11, "11 distinct XI in {f}");
                    for s in &t.slots {
                        let a = slot_info(&t.ip_form, &s.ip_code).unwrap();
                        let b = slot_info(&t.oop_form, &s.oop_code).unwrap();
                        assert!(valid_role(
                            &s.ip,
                            a.group,
                            Phase::Ip,
                            Some(&a.code),
                            a.wide_cb
                        ));
                        assert!(valid_role(
                            &s.oop,
                            b.group,
                            Phase::Oop,
                            Some(&b.code),
                            b.wide_cb
                        ));
                    }
                    let crits: Vec<_> = x
                        .audit
                        .findings
                        .iter()
                        .filter(|q| q.sev == Severity::Crit)
                        .collect();
                    assert!(crits.is_empty(), "crit finding in {f} {exp:?}: {crits:?}");
                    assert!(form_depth(&t.ip_form) >= form_depth(&t.oop_form) - 0.5);
                    assert!(x.reasons.len() >= TEAM_INSTRUCTIONS.len() - 2);
                }
                assert!(r
                    .main
                    .tactic
                    .slots
                    .iter()
                    .any(|s| s.pid.as_deref() == Some(must[0].as_str())));
                assert!(r
                    .main
                    .tactic
                    .slots
                    .iter()
                    .any(|s| s.pid.as_deref() == Some(star.as_str())));
                assert!(r.alts.len() >= 2);
                if exp == Expectation::Low {
                    assert_eq!(r.main.tactic.ment, Mentality::Cautious);
                }
            }
        }
    }

    // Parity #18: generator with synergy beats without synergy without sacrificing defence or fit
    #[test]
    fn parity_18_generator_synergy_improvement() {
        for f in ["fmsave_players.csv", "squad_en.csv", "squad_de.csv"] {
            let ps = parse_squad(&fixture(f), Lang::Pt).players;
            for exp in [Expectation::Title, Expectation::Low] {
                let a = generate_tactic(
                    &ps,
                    &GeneratorConfig {
                        expect: exp,
                        use_synergy: false,
                        ..GeneratorConfig::default()
                    },
                    Lang::Pt,
                    |_| {},
                )
                .unwrap()
                .main;
                let b = generate_tactic(
                    &ps,
                    &GeneratorConfig {
                        expect: exp,
                        use_synergy: true,
                        ..GeneratorConfig::default()
                    },
                    Lang::Pt,
                    |_| {},
                )
                .unwrap()
                .main;
                let sa = synergy_report(&a.tactic, &ps, Lang::Pt);
                let sb = synergy_report(&b.tactic, &ps, Lang::Pt);
                assert!(
                    sb.score >= sa.score,
                    "synergy regressed {f} {exp:?}: {} -> {}",
                    sa.score,
                    sb.score
                );
                let da = sa.phases[&SynergyPhase::Def].score as i16;
                let db = sb.phases[&SynergyPhase::Def].score as i16;
                assert!(db >= da - 4, "defence dropped >4 {f} {exp:?}: {da} -> {db}");
                assert!(
                    b.fit_avg as i16 >= a.fit_avg as i16 - 3,
                    "fit dropped >3 {f} {exp:?}"
                );
                assert!(sb.box_n >= 3, "box_n >= 3 in {f} {exp:?}, got {}", sb.box_n);
                assert!(sb.creators <= 3, "creators in {f} {exp:?}: {}", sb.creators);
            }
        }
    }

    #[test]
    fn match_engine_mode_keeps_a_weak_star_in_the_xi() {
        let mut ps = parse_squad(&fixture("squad_en.csv"), Lang::En).players;
        let star = ps.iter_mut().rfind(|p| !p.is_only_gk()).unwrap();
        star.a.values_mut().for_each(|v| *v = (*v - 3.0).max(1.0));
        let star = star.id.clone();
        let cfg = GeneratorConfig {
            fit_mode: FitMode::Me,
            star: Some(star.clone()),
            ..GeneratorConfig::default()
        };
        let t = generate_tactic(&ps, &cfg, Lang::En, |_| {}).unwrap().main.tactic;
        assert!(t.slots.iter().any(|s| s.pid.as_ref() == Some(&star)));
    }

    #[test]
    fn match_engine_mode_fields_close_to_the_best_xi_for_its_shape() {
        use crate::engine::season_points::slot_points;

        for f in ["squad_en.csv", "squad_de.csv"] {
            let ps = parse_squad(&fixture(f), Lang::En).players;
            let cfg = GeneratorConfig { fit_mode: FitMode::Me, ..GeneratorConfig::default() };
            let mut t = generate_tactic(&ps, &cfg, Lang::En, |_| {}).unwrap().main.tactic;
            let points = |t: &crate::types::Tactic| -> f32 {
                let slot = |form: &str, code: &str| crate::data::slot_info(form, code).unwrap();
                t.slots
                    .iter()
                    .map(|s| {
                        let p = ps.iter().find(|p| Some(&p.id) == s.pid.as_ref()).unwrap();
                        slot_points(p, &slot(&t.ip_form, &s.ip_code), &slot(&t.oop_form, &s.oop_code))
                    })
                    .sum()
            };
            let generated = points(&t);
            crate::engine::auto_pick_xi(&mut t, &ps, FitMode::Me);
            let auto = points(&t);
            assert!((generated - auto).abs() < 3.0, "{f}: generated {generated}, Auto XI {auto}");
        }
    }

    // Team judgement: with no striker in the squad the generator must still field box attackers,
    // not a tactic that only looks good slot by slot.
    #[test]
    fn generator_no_striker_squad_keeps_box_presence() {
        let all = parse_squad(&fixture("fmsave_players.csv"), Lang::Pt).players;
        let n = all.len();
        let ps: Vec<_> = all
            .into_iter()
            .filter(|p| !p.pos.iter().any(|s| s.contains("ST")))
            .collect();
        assert!(!ps.is_empty() && ps.len() < n, "striker filter removed nothing");
        for exp in [Expectation::Title, Expectation::Low] {
            let cfg = GeneratorConfig {
                expect: exp,
                ..GeneratorConfig::default()
            };
            let r = generate_tactic(&ps, &cfg, Lang::Pt, |_| {}).unwrap().main;
            let sr = synergy_report(&r.tactic, &ps, Lang::Pt);
            assert!(sr.box_n >= 2, "box_n >= 2 without strikers {exp:?}, got {}", sr.box_n);
        }
    }

    // Plan styles: the chosen OOP plan constrains the shape and the line/press/transition instructions,
    // and the generator never recommends counter-press when the IP and OOP shapes are far apart.
    #[test]
    fn generator_plan_style_shapes_and_instructions() {
        use crate::engine::audit::{shape_gap, SHAPE_GAP_COUNTER_PRESS_MAX};
        use crate::types::PlanStyle;
        let ps = parse_squad(&fixture("fmsave_players.csv"), Lang::En).players;
        for style in PlanStyle::ALL {
            let cfg = GeneratorConfig {
                expect: Expectation::Title,
                style,
                ..GeneratorConfig::default()
            };
            let r = generate_tactic(&ps, &cfg, Lang::En, |_| {}).unwrap();
            for c in std::iter::once(&r.main).chain(&r.alts) {
                let t = &c.tactic;
                if let Some(shapes) = style.oop_shapes() {
                    assert!(shapes.contains(&t.oop_form.as_str()), "{style:?} OOP {}", t.oop_form);
                    assert_eq!(t.ti.get("dline"), Some(&3), "{style:?} line");
                }
                if t.ti.get("def_trans") == Some(&2) {
                    assert!(
                        shape_gap(t) <= SHAPE_GAP_COUNTER_PRESS_MAX,
                        "{style:?} counter-press with shape gap {:.1}",
                        shape_gap(t)
                    );
                }
            }
            match style {
                PlanStyle::HighBlock => assert_eq!(r.main.tactic.ti.get("loe"), Some(&2)),
                PlanStyle::ShiftingBlock => {
                    assert_eq!(r.main.tactic.ti.get("def_trans"), Some(&0));
                    assert!(r.main.tactic.ti.get("loe").is_some_and(|&v| v <= 1));
                }
                PlanStyle::ControlledPossession => {
                    assert_eq!(r.main.tactic.ment, Mentality::Cautious);
                    assert_eq!(r.main.tactic.ti.get("loe"), Some(&2));
                    assert_eq!(r.main.tactic.ti.get("trigger"), Some(&3));
                    assert_eq!(r.main.tactic.ti.get("press_trap"), Some(&0));
                    assert_eq!(r.main.tactic.ti.get("cross_eng"), Some(&2));
                }
                PlanStyle::Auto => {}
            }
        }
    }

    // A squad only leaves the tested settings where its players cannot carry them.
    #[test]
    fn instructions_leave_the_tested_core_only_for_squad_weaknesses() {
        use crate::data::{tested::TESTED_TIS, ti_by_key, ti_val};
        let mut ps = parse_squad(&fixture("fmsave_players.csv"), Lang::En).players;
        for p in &mut ps {
            for &attr in &Attr::ALL {
                p.a.insert(attr, 12.5);
            }
        }
        let mut t = generate_tactic(&ps, &GeneratorConfig::default(), Lang::En, |_| {})
            .unwrap()
            .main
            .tactic;
        t.ti = generate_tis(&t, &ps, Expectation::Low, Lang::En).ti;
        for x in &TESTED_TIS {
            assert_eq!(ti_val(&t, x.key), x.opt, "even squad keeps {}", x.key);
        }

        for p in &mut ps {
            for attr in [Attr::Wor, Attr::Sta, Attr::Acc, Attr::Agg, Attr::Pac] {
                p.a.insert(attr, 9.0);
            }
            for attr in [Attr::Pas, Attr::Cmp, Attr::Fir, Attr::Hea, Attr::Jum, Attr::Str] {
                p.a.insert(attr, 9.0);
            }
        }
        t.ti = generate_tis(&t, &ps, Expectation::Low, Lang::En).ti;
        for key in ["buildup", "goal_kicks", "gk_target", "reception", "cross_eng"] {
            assert_eq!(ti_val(&t, key), ti_by_key(key).unwrap().def, "weak squad drops {key}");
        }
        assert_eq!(ti_val(&t, "trigger"), 1);
        assert_eq!(ti_val(&t, "loe"), 1);
        assert_eq!(ti_val(&t, "dline"), 0);
        assert_eq!(ti_val(&t, "passing"), 3);
    }

    // Parity #20: game plans across 3 squads × 5 scenarios
    #[test]
    fn parity_20_gameplans_3_squads_5_scenarios() {
        let opp = parse_squad(&fixture("squad_de.csv"), Lang::Pt).players;
        for f in ["fmsave_players.csv", "squad_en.csv", "squad_de.csv"] {
            let ps = parse_squad(&fixture(f), Lang::Pt).players;
            let base = generate_tactic(&ps, &GeneratorConfig::default(), Lang::Pt, |_| {})
                .unwrap()
                .main
                .tactic;
            for sc in GameStateKind::ALL {
                let r = game_plan(&base, &ps, sc, &opp, FitMode::Pure, Lang::Pt);
                for x in &r.tactic.slots {
                    let a = slot_info(&r.tactic.ip_form, &x.ip_code).unwrap();
                    let b = slot_info(&r.tactic.oop_form, &x.oop_code).unwrap();
                    assert!(valid_role(
                        &x.ip,
                        a.group,
                        Phase::Ip,
                        Some(&a.code),
                        a.wide_cb
                    ));
                    assert!(valid_role(
                        &x.oop,
                        b.group,
                        Phase::Oop,
                        Some(&b.code),
                        b.wide_cb
                    ));
                    assert!(x.pis.len() <= 3);
                }
                let bad = crate::data::pi_violations(&r.tactic);
                assert!(bad.is_empty(), "PI rule violations in {f} {sc:?}: {bad:?}");
                let in_xi: HashSet<&str> = r
                    .tactic
                    .slots
                    .iter()
                    .filter_map(|s| s.pid.as_deref())
                    .collect();
                let mut seen_subs = HashSet::new();
                for sub in &r.subs {
                    let p = ps
                        .iter()
                        .find(|q| q.name == sub.in_name)
                        .expect("sub exists");
                    assert!(!in_xi.contains(p.id.as_str()), "sub must come from bench");
                    assert!(seen_subs.insert(sub.in_name.as_str()), "duplicate sub");
                }
                if matches!(sc, GameStateKind::Chase | GameStateKind::HomeWeak) {
                    assert!(
                        r.intent_after.att > r.intent_before.att,
                        "att must rise for {f} {sc:?}"
                    );
                    assert!(
                        r.after.phases[&SynergyPhase::Att].score
                            >= r.before.phases[&SynergyPhase::Att].score
                    );
                }
                if matches!(sc, GameStateKind::Protect | GameStateKind::AwayStrong) {
                    assert!(
                        r.intent_after.sec > r.intent_before.sec,
                        "sec must rise for {f} {sc:?}"
                    );
                    assert!(r.intent_after.att <= r.intent_before.att);
                    assert!(
                        r.after.phases[&SynergyPhase::Def].score as i16
                            >= r.before.phases[&SynergyPhase::Def].score as i16 - 2
                    );
                }
                if sc == GameStateKind::AwayStrong {
                    assert_eq!(r.ois.len(), 3);
                }
            }
        }
    }

    // Parity #21 & #24: scouting 5k + 100k benchmark, presets, combined filters, unknown value exclusion
    #[test]
    fn parity_21_and_24_scouting_presets_and_100k_perf() {
        assert_eq!(SCOUT_COLUMNS.len(), 97);
        let csv5k = gen_scout_db_csv(5_000, 42);
        let mut db = parse_scout_db(&csv5k, Lang::En, |_, _| {}).unwrap();
        assert_eq!(db.players.len(), 5_000);
        assert!(db.attr_cols >= 45);
        let p0 = &db.players[0];
        assert!(p0.ca.unwrap_or(0) > 0 && p0.pa.unwrap_or(0) >= p0.ca.unwrap_or(0));
        assert!(p0.pers_val(ScoutPers::Professionalism).unwrap_or(0) > 0);
        assert!(p0.hid_val(ScoutHid::Inj).unwrap_or(0) > 0);
        assert!(db.players.iter().any(|x| x.has_pos_group(PosGroup::St)));
        assert!(db.players.iter().any(|x| x.club.contains("\"B\"")));

        let date = infer_game_date(&db.players).expect("date inferred");
        assert_eq!(date.len(), 10);

        let squad = parse_squad(&fixture("fmsave_players.csv"), Lang::En).players;
        let mut t = tactic_from_template(&TEMPLATES[0]);
        auto_pick_xi(&mut t, &squad, FitMode::Pure);
        let ctx = ScoutContext {
            date: Some(&date),
            my_club: None,
            tactic: Some(&t),
            squad: &squad,
            xi_ca: 120,
            cheap_value: None,
            bargain_value: None,
            my_rep: None,
            fit_mode: FitMode::Pure,
            baseline: None,
        };
        for pr in scout_presets(&ctx, Lang::En) {
            let res = scout_filter(&db, &pr.filter, &ctx, Lang::En);
            match pr.key {
                "cheap_wonder" => {
                    assert!(!res.is_empty());
                    assert!(res.iter().all(|m| {
                        let x = &db.players[m.index];
                        x.age.unwrap() <= 19
                            && x.pa.unwrap() >= 150
                            && x.value.is_none_or(|v| v <= pr.filter.value_max.unwrap())
                    }));
                }
                "reach" => {
                    assert!(res
                        .iter()
                        .all(|m| m.likely.unwrap_or(0) >= 70
                            && db.players[m.index].age.unwrap() <= 20))
                }
                "expiring" => {
                    assert!(!res.is_empty());
                    assert!(res
                        .iter()
                        .all(|m| months_until(&db.players[m.index].end, &date)
                            .is_some_and(|v| v <= 6)));
                }
                "free" => {
                    assert!(!res.is_empty());
                    assert!(res.iter().all(|m| db.players[m.index].club.is_empty()));
                }
                "upgrade" => {
                    assert!(!res.is_empty());
                    assert!(res[0].gain >= res[res.len() - 1].gain);
                }
                "hidden" => assert!(res
                    .iter()
                    .all(|m| db.players[m.index].club_rep.is_none_or(|r| r <= 4000))),
                _ => {}
            }
        }

        // Combined filters
        let f_comb = ScoutFilter {
            pos: Some(PosGroup::Dc),
            pos_level: PosLevel::Nat,
            attrs: vec![
                ScoutAttrFilter {
                    k: Some(Attr::Hea),
                    min: Some(12),
                },
                ScoutAttrFilter {
                    k: Some(Attr::Pac),
                    min: Some(12),
                },
            ],
            height_min: Some(185),
            sort: ScoutSort::Ca,
            ..ScoutFilter::default()
        };
        let r2 = scout_filter(&db, &f_comb, &ctx, Lang::En);
        assert!(r2.iter().all(|m| {
            let x = &db.players[m.index];
            x.has_nat_group(PosGroup::Dc)
                && x.attrs[Attr::Hea.index()] >= 12
                && x.attrs[Attr::Pac.index()] >= 12
                && x.height.unwrap_or(0) >= 185
        }));

        let star_p = db.players.iter().find(|x| x.ca.unwrap_or(0) > 150).unwrap();
        assert!(best_gain(star_p, &t, &squad, FitMode::Pure).is_some());

        // Parity #24: unknown value stars excluded from bargain/cheap_wonder/hidden (free agents still pass)
        let mut star_ids = HashSet::new();
        for p in db.players.iter_mut().take(60) {
            p.value = None;
            p.ca = Some(185);
            p.pa = Some(195);
            p.age = Some(22);
            p.club_rep = Some(9500);
            if p.club.is_empty() {
                p.club = "Big Club".into();
                p.club_lower = "big club".into();
            }
            star_ids.insert(p.id.clone());
        }
        let ctx24 = ScoutContext {
            date: Some("2027-01-15"),
            my_rep: Some(6000),
            xi_ca: 120,
            ..ScoutContext::default()
        };
        for k in ["bargain", "cheap_wonder", "hidden"] {
            let pr = scout_presets(&ctx24, Lang::En)
                .into_iter()
                .find(|p| p.key == k)
                .unwrap();
            let res = scout_filter(&db, &pr.filter, &ctx24, Lang::En);
            assert!(res
                .iter()
                .all(|m| !star_ids.contains(&db.players[m.index].id)));
            assert!(res.iter().all(|m| {
                let p = &db.players[m.index];
                p.club.is_empty() || p.value.is_some_and(|v| v <= pr.filter.value_max.unwrap())
            }));
        }

        // 100k-player benchmark (fast even in unoptimized debug builds!)
        let big = gen_scout_db_csv(100_000, 42);
        let t0 = Instant::now();
        let db_big = parse_scout_db(&big, Lang::En, |_, _| {}).unwrap();
        let parse_ms = t0.elapsed().as_millis();
        let t1 = Instant::now();
        let _filtered = scout_filter(
            &db_big,
            &ScoutFilter {
                age_max: Some(21),
                pa_min: Some(150),
                ..ScoutFilter::default()
            },
            &ctx,
            Lang::En,
        );
        let filter_ms = t1.elapsed().as_millis();
        assert_eq!(db_big.players.len(), 100_000);
        assert!(parse_ms < 10_000, "100k parse took {parse_ms} ms");
        assert!(filter_ms < 500, "100k filter took {filter_ms} ms");
    }

    // Parity #22: join likelihood monotonicity & "interested" preset
    #[test]
    fn parity_22_join_likelihood() {
        let csv3k = gen_scout_db_csv(3_000, 42);
        let db = parse_scout_db(&csv3k, Lang::En, |_, _| {}).unwrap();
        let base = ScoutPlayer {
            club: "Other".into(),
            club_lower: "other".into(),
            club_rep: Some(5000),
            rep: Some(4000),
            end: "2027-06-30".into(),
            status: "Rotation".into(),
            pers: {
                let mut arr = [0u8; ScoutPers::COUNT];
                arr[ScoutPers::Ambition as usize] = 12;
                arr[ScoutPers::Loyalty as usize] = 10;
                arr
            },
            ..db.players[0].clone()
        };
        let mk_ctx = |my_rep: Option<i32>| ScoutContext {
            date: Some("2027-01-15"),
            my_rep,
            ..ScoutContext::default()
        };
        assert!(join_likelihood(&base, &mk_ctx(None), Lang::En).is_none());
        assert!(
            join_likelihood(&base, &mk_ctx(Some(8000)), Lang::En)
                .unwrap()
                .score
                > join_likelihood(&base, &mk_ctx(Some(3000)), Lang::En)
                    .unwrap()
                    .score
        );
        let mut free_p = base.clone();
        free_p.club.clear();
        free_p.club_rep = None;
        assert!(
            join_likelihood(&free_p, &mk_ctx(Some(4000)), Lang::En)
                .unwrap()
                .score
                > join_likelihood(&base, &mk_ctx(Some(4000)), Lang::En)
                    .unwrap()
                    .score
        );
        let mut high_rep = base.clone();
        high_rep.rep = Some(9000);
        assert!(
            join_likelihood(&high_rep, &mk_ctx(Some(5000)), Lang::En)
                .unwrap()
                .score
                < join_likelihood(&base, &mk_ctx(Some(5000)), Lang::En)
                    .unwrap()
                    .score
        );
        let mut loyal = base.clone();
        loyal.pers[ScoutPers::Loyalty as usize] = 19;
        let mut disloyal = base.clone();
        disloyal.pers[ScoutPers::Loyalty as usize] = 5;
        assert!(
            join_likelihood(&loyal, &mk_ctx(Some(5000)), Lang::En)
                .unwrap()
                .score
                < join_likelihood(&disloyal, &mk_ctx(Some(5000)), Lang::En)
                    .unwrap()
                    .score
        );

        let c = ScoutContext {
            date: Some("2027-01-15"),
            my_rep: Some(6000),
            xi_ca: 110,
            ..ScoutContext::default()
        };
        let pr = scout_presets(&c, Lang::En)
            .into_iter()
            .find(|p| p.key == "interested")
            .unwrap();
        let res = scout_filter(&db, &pr.filter, &c, Lang::En);
        assert!(!res.is_empty());
        assert!(res.iter().all(|m| m.join.unwrap_or(0) >= 70));
        assert!(res.windows(2).all(|w| w[0].join >= w[1].join));

        // Neutral free agent within club rep meets JOIN_INTERESTED; snake_case fmsave fringe
        // statuses (`fringe_player`, `squad_player`, `impact_sub`) boost score.
        let mut neutral_free = base.clone();
        neutral_free.club.clear();
        neutral_free.club_rep = None;
        neutral_free.end.clear();
        neutral_free.status.clear();
        neutral_free.pers[ScoutPers::Ambition as usize] = 10;
        neutral_free.pers[ScoutPers::Loyalty as usize] = 10;
        assert!(
            join_likelihood(&neutral_free, &mk_ctx(Some(6000)), Lang::En)
                .unwrap()
                .score
                >= JOIN_INTERESTED
        );
        let mut reg = base.clone();
        reg.status = "regular_starter".into();
        let mut fringe = base.clone();
        fringe.status = "fringe_player".into();
        assert!(
            join_likelihood(&fringe, &mk_ctx(Some(6000)), Lang::En)
                .unwrap()
                .score
                > join_likelihood(&reg, &mk_ctx(Some(6000)), Lang::En)
                    .unwrap()
                    .score
        );
    }

    // Scouting › Nationality / Club country pickers: each filters its own id, and the chip
    // count (`id_counts`) equals the number of results the pick returns.
    #[test]
    fn nation_and_club_country_filters_match_their_counts() {
        let mut db = parse_scout_db(&gen_scout_db_csv(300, 7), Lang::En, |_, _| {}).unwrap();
        for (i, p) in db.players.iter_mut().enumerate() {
            p.nat = Some(i as i32 % 3 + 1);
            p.club_nat = Some(i as i32 % 5 + 10);
        }
        let ctx = ScoutContext::default();
        type Key = fn(&ScoutPlayer) -> Option<i32>;
        let nat: Key = |p| p.nat;
        let club_nat: Key = |p| p.club_nat;
        let cases = [
            (ScoutFilter { nation: Some(2), ..ScoutFilter::default() }, nat, 2),
            (ScoutFilter { league: Some(12), ..ScoutFilter::default() }, club_nat, 12),
        ];
        for (f, key, id) in cases {
            let res = scout_filter(&db, &f, &ctx, Lang::En);
            assert!(res.iter().all(|m| key(&db.players[m.index]) == Some(id)));
            let counts = id_counts(db.players.iter().filter_map(key));
            assert_eq!(counts.iter().find(|c| c.0 == id).map(|c| c.1), Some(res.len()));
        }
    }

    // "Changes since": growth is matched by stable id (not row order or `id`), players missing
    // from the baseline have none, and the Growth sort orders by ΔCA then ΔPA.
    #[test]
    fn growth_matches_by_stable_id_and_sorts_by_delta() {
        let db = parse_scout_db(&gen_scout_db_csv(60, 5), Lang::En, |_, _| {}).unwrap();
        let ids: HashSet<&str> = db.players.iter().map(stable_id).collect();
        assert_eq!(ids.len(), db.players.len());

        let mut old = db.clone();
        old.date = Some("2027-01-15".into());
        old.players.truncate(45);
        for (i, p) in old.players.iter_mut().enumerate() {
            p.id = format!("renumbered{i}");
            p.ca = p.ca.map(|c| c.saturating_sub((i % 7) as u16));
            p.pa = p.pa.map(|c| c.saturating_sub((i % 3) as u16));
        }
        old.players.reverse();
        let base = ScoutBaseline::new(ScoutSnapshot::from_db(&old).unwrap());
        assert_eq!(base.date, "2027-01-15");

        let before: HashMap<&str, &ScoutPlayer> =
            old.players.iter().map(|p| (stable_id(p), p)).collect();
        for p in &db.players {
            let g = growth(p, &base);
            match before.get(stable_id(p)) {
                Some(o) => {
                    let g = g.expect("in baseline");
                    assert_eq!(g.ca, Some(i32::from(p.ca.unwrap()) - i32::from(o.ca.unwrap())));
                    assert_eq!(g.pa, Some(i32::from(p.pa.unwrap()) - i32::from(o.pa.unwrap())));
                }
                None => assert!(g.is_none()),
            }
        }

        let ctx = ScoutContext { baseline: Some(&base), ..ScoutContext::default() };
        let f = ScoutFilter { sort: ScoutSort::Growth, ..ScoutFilter::default() };
        let res = scout_filter(&db, &f, &ctx, Lang::En);
        assert_eq!(res.len(), db.players.len());
        let key = |m: &ScoutMatch| m.growth.map(|g| (g.ca.unwrap(), g.pa.unwrap()));
        let known = res.iter().take_while(|m| m.growth.is_some()).count();
        assert_eq!(known, 45);
        assert!(res[known..].iter().all(|m| m.growth.is_none()));
        assert!(res[..known].windows(2).all(|w| key(&w[0]) >= key(&w[1])));
        assert!(res[..known].iter().any(|m| key(m).unwrap().0 > 0));

        let none = scout_filter(&db, &f, &ScoutContext::default(), Lang::En);
        assert!(none.iter().all(|m| m.growth.is_none()));
    }

    // Snapshot payloads round-trip; foreign, truncated, and other-version bytes are rejected.
    #[test]
    fn snapshot_bytes_roundtrip_and_rejection() {
        let mut db = parse_scout_db(&gen_scout_db_csv(10, 3), Lang::En, |_, _| {}).unwrap();
        assert!(ScoutSnapshot::from_db(&db).is_none(), "no game date, no snapshot");
        db.date = Some("2027-08-01".into());
        let snap = ScoutSnapshot::from_db(&db).unwrap();
        let bytes = snap.to_bytes().unwrap();
        assert_eq!(ScoutSnapshot::from_bytes(&bytes).unwrap(), snap);
        assert!(ScoutSnapshot::from_bytes(&bytes[..bytes.len() - 3]).is_err());
        assert!(ScoutSnapshot::from_bytes(&bytes[..5]).is_err());
        let mut bad = bytes.clone();
        bad[0] ^= 0xff;
        assert!(ScoutSnapshot::from_bytes(&bad).is_err());
        let mut newer = bytes;
        newer[4] = newer[4].wrapping_add(1);
        assert!(ScoutSnapshot::from_bytes(&newer).is_err());
    }

    // Parity #25: enrich_from_scout enriches fmsave squads and leaves F9 CSVs untouched
    #[test]
    fn parity_25_enrich_from_scout() {
        let csv = gen_scout_db_csv(25, 11);
        let mut ps = parse_squad(&csv, Lang::En).players;
        let n = enrich_from_scout(&mut ps, &csv);
        assert_eq!(n, 25);
        assert!(ps
            .iter()
            .all(|p| p.ca.unwrap_or(0.0) > 0.0 && p.pa.unwrap_or(0.0) >= p.ca.unwrap_or(0.0)));
        assert!(ps.iter().all(|p| p.pers.len() == 8 && p.hid.len() == 5));
        assert!(ps.iter().any(|p| p.has_pos_group(PosGroup::St)));

        let f9 = "Name,Position,Age,Finishing,Passing,Tackling\nA,ST,22,14,10,8\nB,DC,25,8,11,15";
        let mut f9_ps = parse_squad(f9, Lang::En).players;
        assert_eq!(enrich_from_scout(&mut f9_ps, f9), 0);
    }

    #[test]
    fn parse_scout_db_parallel_vs_sequential_parity() {
        // 1) With uid + quoted CSV fields + blank lines + >= 1024 rows (exercises parallel path).
        let base_csv = gen_scout_db_csv(1_600, 77);
        let mut lines: Vec<String> = base_csv.lines().map(str::to_string).collect();
        // Inject blank lines and an unnamed row (col 2 `name` is empty).
        lines.insert(10, String::new());
        lines.insert(500, "999,999, ,25,130".into()); // missing name -> skipped
        lines.insert(1000, String::new());
        let full_csv = lines.join("\n");

        let mut progress_steps = Vec::new();
        let par_db = parse_scout_db(&full_csv, Lang::En, |pct, count| {
            progress_steps.push((pct, count));
        })
        .unwrap();
        assert_eq!(par_db.players.len(), 1_600);
        assert!(progress_steps.last().is_some_and(|&(p, c)| (p - 1.0).abs() < 1e-6 && c == 1_600));

        // Parse the same rows in < 1024-row slices (sequential path) and compare every player.
        let header = &lines[0];
        let body = &lines[1..];
        let mut seq_players = Vec::new();
        for chunk in body.chunks(600) {
            let mut slice_csv = String::from(header);
            for row in chunk {
                slice_csv.push('\n');
                slice_csv.push_str(row);
            }
            let sub = parse_scout_db(&slice_csv, Lang::En, |_, _| {}).unwrap();
            seq_players.extend(sub.players);
        }
        assert_eq!(par_db.players, seq_players);

        // 2) Without `uid` column: verify deterministic "db{idx}" fallback IDs, quoted commas,
        // float/sci/negative/whitespace numeric parsing across >= 1024 rows + blank lines.
        let hdr = "name,age,ability_current,ability_potential_range_code,club_name,transfer_value,attributes_finishing,positions_stc,left_foot,right_foot";
        let mut no_uid_rows = Vec::with_capacity(1_400);
        for i in 0..1_350usize {
            if i == 5 || i == 700 {
                no_uid_rows.push(String::new());
                no_uid_rows.push(" , 20, 100, , \"Empty, Name\", 0, 10, 15, 10, 15".to_string());
            }
            let club = if i % 3 == 0 {
                format!("\"Real \"\"Club\"\", {i}\"")
            } else {
                format!("Club {i}")
            };
            let fin = if i % 5 == 0 {
                " 14.6 "
            } else if i % 5 == 1 {
                "1.5e1"
            } else if i % 5 == 2 {
                "-3"
            } else if i % 5 == 3 {
                "300"
            } else {
                "17"
            };
            let val = if i % 2 == 0 { "1250000" } else { "-500.4" };
            no_uid_rows.push(format!(
                "\"Player, {i}\",21,135,-85,{club},{val},{fin},19,12,18"
            ));
        }
        let mut no_uid_csv = String::from(hdr);
        for r in &no_uid_rows {
            no_uid_csv.push('\n');
            no_uid_csv.push_str(r);
        }

        let par_no_uid = parse_scout_db(&no_uid_csv, Lang::En, |_, _| {}).unwrap();
        assert_eq!(par_no_uid.players.len(), 1_350);

        let mut seq_no_uid = Vec::new();
        for chunk in no_uid_rows.chunks(500) {
            let mut slice_csv = String::from(hdr);
            for r in chunk {
                slice_csv.push('\n');
                slice_csv.push_str(r);
            }
            let sub = parse_scout_db(&slice_csv, Lang::En, |_, _| {}).unwrap();
            seq_no_uid.extend(sub.players);
        }
        for (idx, p) in seq_no_uid.iter_mut().enumerate() {
            p.id = format!("db{idx}");
        }
        assert_eq!(par_no_uid.players, seq_no_uid);
        assert_eq!(par_no_uid.players[0].id, "db0");
        assert_eq!(par_no_uid.players[0].attrs[Attr::Fin.index()], 15); // 14.6 rounded
        assert_eq!(par_no_uid.players[1].attrs[Attr::Fin.index()], 15); // 1.5e1
        assert_eq!(par_no_uid.players[2].attrs[Attr::Fin.index()], 0); // -3 clamped to 0
        assert_eq!(par_no_uid.players[3].attrs[Attr::Fin.index()], 255); // 300 clamped to 255
        assert_eq!(par_no_uid.players[1].value, Some(-500));
        assert_eq!(par_no_uid.players[0].club, "Real \"Club\", 0");
    }

    #[test]
    fn scout_db_cache_roundtrip_and_rejection() {
        use crate::types::{ScoutDb, SCOUT_DB_CACHE_MAGIC, SCOUT_DB_CACHE_VERSION};
        use std::collections::HashMap;

        let csv = gen_scout_db_csv(32, 99);
        let mut db = parse_scout_db(&csv, Lang::En, |_, _| {}).unwrap();
        db.nations = HashMap::from([(1, "Portugal".into()), (2, "England".into())]);
        db.date = Some("2027-02-01".into());
        db.date_guess = true;
        db.save = "my_save.fm".into();
        db.cached = false;

        let bytes = db.to_cache_bytes().expect("serialize cache bytes");
        assert_eq!(&bytes[..4], &SCOUT_DB_CACHE_MAGIC);
        assert_eq!(
            u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            SCOUT_DB_CACHE_VERSION
        );

        let decoded = ScoutDb::from_cache_bytes(&bytes).expect("deserialize cache bytes");
        assert!(decoded.cached);
        assert_eq!(decoded.players, db.players);
        assert_eq!(decoded.nations, db.nations);
        assert_eq!(decoded.date, db.date);
        assert_eq!(decoded.date_guess, db.date_guess);
        assert_eq!(decoded.save, db.save);
        assert_eq!(decoded.parse_ms, db.parse_ms);
        assert_eq!(decoded.columns, db.columns);
        assert_eq!(decoded.attr_cols, db.attr_cols);

        // Truncated header rejection
        assert!(ScoutDb::from_cache_bytes(&bytes[..7]).is_err());

        // Bad magic rejection
        let mut bad_magic = bytes.clone();
        bad_magic[0] = b'X';
        assert!(ScoutDb::from_cache_bytes(&bad_magic).is_err());

        // Bad version rejection
        let mut bad_ver = bytes.clone();
        bad_ver[4..8].copy_from_slice(&(SCOUT_DB_CACHE_VERSION + 1).to_le_bytes());
        assert!(ScoutDb::from_cache_bytes(&bad_ver).is_err());
    }

    #[test]
    fn merge_live_players_preserves_fmsave_fields() {
        use crate::types::{Foot, Player, PlayerMeta};
        use std::collections::BTreeMap;

        let csv = gen_scout_db_csv(4, 123);
        let mut db = parse_scout_db(&csv, Lang::En, |_, _| {}).unwrap();

        // Configure deterministic fmsave-only fields on player 0 (matched via uniq)
        // and player 1 (uniq = None, matched via uid -> live meta.uid).
        db.players[0].uniq = Some("900001".into());
        db.players[0].uid = Some("10".into());
        db.players[0].ca = Some(148);
        db.players[0].pa = Some(176);
        db.players[0].pa_range = Some([160, 190]);
        db.players[0].pers = [15; ScoutPers::COUNT];
        db.players[0].hid = [12; ScoutHid::COUNT];
        db.players[0].value = Some(42_000_000);
        db.players[0].wage = Some(120_000);
        db.players[0].end = "2030-06-30".into();
        db.players[0].status = "Star Player".into();
        db.players[0].rep = Some(7500);
        db.players[0].wrep = Some(6800);
        db.players[0].club = "Old Club".into();
        db.players[0].club_lower = "old club".into();
        db.players[0].club_uid = "555".into();
        db.players[0].club_nat = Some(38);
        db.players[0].club_rep = Some(8200);
        db.players[0].loan = true;
        db.players[0].loan_from = "Parent FC".into();
        db.players[0].nat = Some(38);

        db.players[1].uniq = None;
        db.players[1].uid = Some("888002".into());
        db.players[1].ca = Some(132);
        db.players[1].pa = Some(155);
        db.players[1].club = "Kept Club".into();
        db.players[1].club_lower = "kept club".into();

        let p2_before = db.players[2].clone();

        let mut live0_attrs = BTreeMap::new();
        live0_attrs.insert(Attr::Fin, 19.0);
        live0_attrs.insert(Attr::Pac, 18.0);
        let mut live0_pos_r = BTreeMap::new();
        live0_pos_r.insert("stc".into(), 20.0);
        live0_pos_r.insert("aml".into(), 16.0);

        let live0 = Player {
            id: "u900001".into(),
            name: "Updated Star".into(),
            age: Some(23.0),
            height: Some(184.0),
            lf: Some(17.0),
            rf: Some(16.0),
            foot: Some(Foot::B),
            a: live0_attrs,
            pos_r: live0_pos_r,
            uniq: Some("900001".into()),
            club: Some("New Live FC".into()),
            ..Player::default()
        };

        // Matches db.players[1] via meta.uid, with empty club (must preserve existing club).
        let mut live1_attrs = BTreeMap::new();
        live1_attrs.insert(Attr::Tck, 17.0);
        let live1 = Player {
            id: "u888002".into(),
            name: "Midfielder Live".into(),
            age: Some(25.0),
            pos: vec!["MC".into(), "M_LR".into(), "M_LR:R".into()],
            nat_pos: vec!["MC".into()],
            a: live1_attrs,
            meta: PlayerMeta {
                uid: Some("888002".into()),
                ..PlayerMeta::default()
            },
            club: Some(String::new()),
            ..Player::default()
        };

        // Unmatched player should be ignored cleanly.
        let live_unmatched = Player {
            name: "Ghost".into(),
            uniq: Some("99999999".into()),
            ..Player::default()
        };

        let merged = merge_live_players_into_scout_db(&mut db, &[live0, live1, live_unmatched]);
        assert_eq!(merged, 2);

        let sp0 = &db.players[0];
        // Live visible fields updated
        assert_eq!(sp0.name, "Updated Star");
        assert_eq!(sp0.name_lower, "updated star");
        assert_eq!(sp0.age, Some(23));
        assert_eq!(sp0.height, Some(184));
        assert_eq!(sp0.lf, Some(17));
        assert_eq!(sp0.rf, Some(16));
        assert_eq!(sp0.foot, Some(Foot::B));
        assert_eq!(sp0.attrs[Attr::Fin.index()], 19);
        assert_eq!(sp0.attrs[Attr::Pac.index()], 18);
        assert_eq!(sp0.pos_r[ScoutPosKey::Stc as usize], 20);
        assert_eq!(sp0.pos_r[ScoutPosKey::Aml as usize], 16);
        assert!(sp0.has_pos_group(PosGroup::St));
        assert!(sp0.has_pos_group(PosGroup::AmLr));
        assert!(sp0.has_nat_group(PosGroup::St));
        assert!(!sp0.has_nat_group(PosGroup::AmLr));
        assert_eq!(sp0.pos_raw, "STC, AML");
        assert_eq!(sp0.club, "New Live FC");
        assert_eq!(sp0.club_lower, "new live fc");

        // fmsave-only fields strictly preserved
        assert_eq!(sp0.ca, Some(148));
        assert_eq!(sp0.pa, Some(176));
        assert_eq!(sp0.pa_range, Some([160, 190]));
        assert_eq!(sp0.pers, [15; ScoutPers::COUNT]);
        assert_eq!(sp0.hid, [12; ScoutHid::COUNT]);
        assert_eq!(sp0.value, Some(42_000_000));
        assert_eq!(sp0.wage, Some(120_000));
        assert_eq!(sp0.end, "2030-06-30");
        assert_eq!(sp0.status, "Star Player");
        assert_eq!(sp0.rep, Some(7500));
        assert_eq!(sp0.wrep, Some(6800));
        assert_eq!(sp0.club_uid, "555");
        assert_eq!(sp0.club_nat, Some(38));
        assert_eq!(sp0.club_rep, Some(8200));
        assert!(sp0.loan);
        assert_eq!(sp0.loan_from, "Parent FC");
        assert_eq!(sp0.nat, Some(38));

        let sp1 = &db.players[1];
        assert_eq!(sp1.name, "Midfielder Live");
        assert_eq!(sp1.age, Some(25));
        assert_eq!(sp1.attrs[Attr::Tck.index()], 17);
        assert!(sp1.has_pos_group(PosGroup::Mc));
        assert!(sp1.has_pos_group(PosGroup::MLr));
        assert!(sp1.has_nat_group(PosGroup::Mc));
        assert_eq!(sp1.club, "Kept Club");
        assert_eq!(sp1.club_lower, "kept club");
        assert_eq!(sp1.ca, Some(132));
        assert_eq!(sp1.pa, Some(155));

        assert_eq!(db.players[2], p2_before);
    }

    fn similar_db(specs: &[(PosGroup, u8, Option<i64>)]) -> crate::types::ScoutDb {
        let mut db = parse_scout_db(&gen_scout_db_csv(1, 7), Lang::En, |_, _| {}).unwrap();
        let tpl = db.players[0].clone();
        db.players = specs
            .iter()
            .enumerate()
            .map(|(i, &(group, level, value))| ScoutPlayer {
                id: format!("p{i}"),
                attrs: [level; Attr::COUNT],
                pos_mask: group.bit(),
                nat_pos_mask: group.bit() as u16,
                value,
                ..tpl.clone()
            })
            .collect();
        db
    }

    #[test]
    fn similar_players_ranks_identical_first_and_flags_cheaper() {
        let db = similar_db(&[
            (PosGroup::St, 12, Some(5_000_000)),
            (PosGroup::St, 8, Some(1_000_000)),
            (PosGroup::St, 12, Some(9_000_000)),
            (PosGroup::St, 11, Some(2_000_000)),
            (PosGroup::St, 11, None),
        ]);
        let sim = similar_players(&db, 0, 3);
        let order: Vec<usize> = sim.iter().map(|s| s.index).collect();
        assert_eq!(order, [2, 3, 4]);
        assert_eq!(sim[0].score, 100);
        assert!(sim[0].score > sim[1].score && sim[1].score >= sim[2].score);
        assert_eq!(
            sim.iter().map(|s| s.cheaper).collect::<Vec<_>>(),
            [false, true, false]
        );
    }

    #[test]
    fn similar_players_respects_position_groups_and_skips_self() {
        let db = similar_db(&[
            (PosGroup::Gk, 10, None),
            (PosGroup::St, 10, None),
            (PosGroup::Gk, 6, None),
        ]);
        let sim = similar_players(&db, 0, 10);
        assert_eq!(sim.iter().map(|s| s.index).collect::<Vec<_>>(), [2]);
        assert!(similar_players(&db, 1, 10).is_empty());
        assert!(similar_players(&db, 0, 0).is_empty());
        assert!(similar_players(&db, 99, 5).is_empty());
    }

    #[test]
    fn similar_players_skips_candidates_with_unknown_attributes() {
        let mut db = similar_db(&[
            (PosGroup::Mc, 10, None),
            (PosGroup::Mc, 10, None),
            (PosGroup::Mc, 10, None),
        ]);
        db.players[1].attrs = [0; Attr::COUNT];
        let sim = similar_players(&db, 0, 5);
        assert_eq!(sim.iter().map(|s| s.index).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn expiring_preset_keeps_season_end_contracts_and_veterans() {
        // (contract end, age, expected with the game on 2027-12-26)
        let cases = [
            ("2027-12-31", 25, true),
            ("2028-06-30", 25, true), // 187 days away
            ("2028-06-30", 35, true),
            ("2028-07-31", 25, false),
            ("2027-11-20", 25, false), // expired over a month ago
            ("", 25, false),
        ];
        let mut db = parse_scout_db(&gen_scout_db_csv(cases.len(), 42), Lang::En, |_, _| {}).unwrap();
        for (p, (end, age, _)) in db.players.iter_mut().zip(cases) {
            p.end = end.into();
            p.age = Some(age);
            p.ca = Some(150);
        }
        let ctx = ScoutContext {
            date: Some("2027-12-26"),
            xi_ca: 120,
            ..ScoutContext::default()
        };
        let preset = scout_presets(&ctx, Lang::En)
            .into_iter()
            .find(|p| p.key == "expiring")
            .unwrap();
        let found: HashSet<usize> = scout_filter(&db, &preset.filter, &ctx, Lang::En)
            .iter()
            .map(|m| m.index)
            .collect();
        for (i, (end, age, expected)) in cases.into_iter().enumerate() {
            assert_eq!(found.contains(&i), expected, "end {end:?}, age {age}");
        }
    }

    #[test]
    fn similar_players_100k_is_fast() {
        let db = parse_scout_db(&gen_scout_db_csv(100_000, 42), Lang::En, |_, _| {}).unwrap();
        let t = Instant::now();
        let sim = similar_players(&db, 1234, 5);
        let ms = t.elapsed().as_millis();
        assert_eq!(sim.len(), 5);
        assert!(sim.windows(2).all(|w| w[0].score >= w[1].score));
        assert!(ms < 1_000, "100k similar_players took {ms} ms");
    }

    #[test]
    fn generator_high_block_caps_dline_for_slow_cbs_and_builds_plan_summary() {
        use crate::types::PlanStyle;
        let mut ps = parse_squad(&fixture("fmsave_players.csv"), Lang::En).players;
        for p in &mut ps {
            if p.has_pos_group(PosGroup::Dc) {
                p.a.insert(Attr::Pac, 9.0);
                p.a.insert(Attr::Acc, 9.0);
            }
        }
        let cfg = GeneratorConfig {
            expect: Expectation::Title,
            style: PlanStyle::HighBlock,
            ..GeneratorConfig::default()
        };
        let en = generate_tactic(&ps, &cfg, Lang::En, |_| {}).unwrap();
        assert_eq!(en.main.tactic.ti.get("dline"), Some(&2));
        assert!(!en.main.plan_summary.is_empty());
        assert!(en.main.plan_summary.contains("standard line"));

        let pt = generate_tactic(&ps, &cfg, Lang::Pt, |_| {}).unwrap();
        assert!(!pt.main.plan_summary.is_empty());
        assert!(pt.main.plan_summary.contains("linha normal"));
    }

    #[test]
    fn generator_handles_finisher_creator_and_dm_screen_squads() {
        let base = parse_squad(&fixture("fmsave_players.csv"), Lang::En).players;

        // Finisher-heavy squad
        let mut finishers = base.clone();
        for p in &mut finishers {
            if p.has_pos_group(PosGroup::St) || p.has_pos_group(PosGroup::AmLr) {
                p.a.insert(Attr::Fin, 18.0);
                p.a.insert(Attr::Otb, 17.0);
                p.a.insert(Attr::Pas, 9.0);
                p.a.insert(Attr::Vis, 9.0);
            }
        }
        let rf = generate_tactic(&finishers, &GeneratorConfig::default(), Lang::En, |_| {}).unwrap();
        assert!(rf.main.synergy.box_n >= 2);

        // Creator-heavy squad must stay capped at <= 3 playmakers
        let mut creators = base.clone();
        for p in &mut creators {
            if p.has_pos_group(PosGroup::Mc) || p.has_pos_group(PosGroup::Amc) || p.has_pos_group(PosGroup::Dm) {
                p.a.insert(Attr::Vis, 18.0);
                p.a.insert(Attr::Pas, 18.0);
                p.a.insert(Attr::Tec, 17.0);
            }
        }
        let rc = generate_tactic(&creators, &GeneratorConfig::default(), Lang::En, |_| {}).unwrap();
        assert!(rc.main.synergy.creators <= 3);

        // DM-screen squad keeps solid rest-defence
        let mut screens = base;
        for p in &mut screens {
            if p.has_pos_group(PosGroup::Dm) || p.has_pos_group(PosGroup::Dc) {
                p.a.insert(Attr::Pos, 17.0);
                p.a.insert(Attr::Tck, 17.0);
                p.a.insert(Attr::Cnt, 16.0);
            }
        }
        let rd = generate_tactic(&screens, &GeneratorConfig::default(), Lang::En, |_| {}).unwrap();
        assert!(rd.main.synergy.rd_n >= 3);
    }

    #[test]
    fn gameplans_respect_shape_gap_tested_patience_and_smart_ois() {
        use crate::engine::new_tactic;
        use crate::types::Player;
        let ps = parse_squad(&fixture("squad_en.csv"), Lang::En).players;
        let opp = parse_squad(&fixture("squad_de.csv"), Lang::En).players;

        // Wide IP/OOP gap tactic: Chase and HomeWeak must NOT set def_trans = 2
        let mut wide = new_tactic("2-3-2-3 DM", "5-2-3", Lang::En);
        crate::engine::hungarian::auto_pick_xi(&mut wide, &ps, FitMode::Pure);
        assert!(crate::engine::audit::shape_gap(&wide) > crate::engine::audit::SHAPE_GAP_COUNTER_PRESS_MAX);

        let chase = game_plan(&wide, &ps, GameStateKind::Chase, &opp, FitMode::Pure, Lang::En);
        assert_ne!(chase.tactic.ti.get("def_trans"), Some(&2));
        assert_eq!(chase.ois.len(), 3);

        let hw_me = game_plan(&wide, &ps, GameStateKind::HomeWeak, &opp, FitMode::Me, Lang::En);
        assert_ne!(hw_me.tactic.ti.get("def_trans"), Some(&2));
        assert_ne!(hw_me.tactic.ti.get("patience"), Some(&2));

        let protect = game_plan(&wide, &ps, GameStateKind::Protect, &opp, FitMode::Pure, Lang::En);
        assert_ne!(protect.tactic.ti.get("patience"), Some(&2));
        assert_eq!(protect.ois.len(), 3);

        let eq = game_plan(&wide, &ps, GameStateKind::AwayEqual, &opp, FitMode::Pure, Lang::En);
        assert_eq!(eq.ois.len(), 3);

        // Attribute-driven OI rules: never tackle elite Dri/Agi hard; press low Cmp
        let mut wizard = Player { id: "w".into(), name: "Wizard".into(), ..Player::default() };
        wizard.a.insert(Attr::Dri, 17.0);
        wizard.a.insert(Attr::Agi, 17.0);
        wizard.a.insert(Attr::Cmp, 17.0);
        let (w_ois, _) = crate::engine::insights::recommend_ois_for_danger(&wizard, PosGroup::AmLr, 0, Lang::En);
        assert!(!w_ois.contains(&"Tackle harder"));
        assert!(!w_ois.contains(&"Close down more"));

        let mut shaky = Player { id: "s".into(), name: "Shaky".into(), ..Player::default() };
        shaky.a.insert(Attr::Cmp, 9.0);
        shaky.a.insert(Attr::Bra, 10.0);
        let (s_ois, _) = crate::engine::insights::recommend_ois_for_danger(&shaky, PosGroup::Mc, 0, Lang::En);
        assert!(s_ois.contains(&"Close down more"));
        assert!(s_ois.contains(&"Tackle harder"));
    }

    #[test]
    fn sell_peak_durability_and_syc_scouting_presets() {
        use crate::planning::sell_peak::{sell_signal, SellReason};
        use crate::types::Player;
        let mut durable = Player {
            pos: vec!["MC".into()],
            age: Some(29.0),
            ca: Some(150.0),
            pa: Some(152.0),
            end: Some("2029-06-30".into()),
            ..Player::default()
        };
        durable.a.insert(Attr::Nat, 18.0);
        durable.pers.insert("professionalism".into(), 17.0);
        let sig = sell_signal(&durable, Some("2026-07-01"), None).unwrap();
        assert!(sig.reasons.iter().any(|r| matches!(r, SellReason::Durability { shift: 1, .. })));
        assert_eq!(sig.level, crate::planning::SellLevel::Watch); // peak shifted 29 -> 30

        let mut fragile = durable.clone();
        fragile.a.insert(Attr::Nat, 7.0);
        fragile.age = Some(28.0);
        let fsig = sell_signal(&fragile, Some("2026-07-01"), None).unwrap();
        assert!(fsig.reasons.iter().any(|r| matches!(r, SellReason::Durability { shift: -1, .. })));
        assert_eq!(fsig.level, crate::planning::SellLevel::SellNow); // peak shifted 29 -> 28

        let low_ctx = ScoutContext { xi_ca: 90, ..ScoutContext::default() };
        let presets = scout_presets(&low_ctx, Lang::En);
        assert!(presets.iter().any(|p| p.key == "syc_expiring_fit"));
        assert!(presets.iter().any(|p| p.key == "syc_zero_cost_youth"));
        let phys = presets.iter().find(|p| p.key == "engine_physical").unwrap();
        assert_eq!(phys.filter.attrs[0].min, Some(11));
    }

    #[test]
    fn generator_controlled_possession_sets_cautious_traps_and_specialized_oop_dm() {
        use crate::types::PlanStyle;
        let ps = parse_squad(&fixture("fmsave_players.csv"), Lang::En).players;
        let cfg = GeneratorConfig {
            expect: Expectation::Title,
            style: PlanStyle::ControlledPossession,
            ..GeneratorConfig::default()
        };
        let res = generate_tactic(&ps, &cfg, Lang::En, |_| {}).unwrap();
        let t = &res.main.tactic;
        assert_eq!(t.ment, Mentality::Cautious);
        assert_eq!(t.ti.get("passing"), Some(&1));
        assert_eq!(t.ti.get("loe"), Some(&2));
        assert_eq!(t.ti.get("trigger"), Some(&3));
        assert_eq!(t.ti.get("press_trap"), Some(&0));
        assert_eq!(t.ti.get("cross_eng"), Some(&2));
        assert_eq!(t.ti.get("att_trans"), Some(&0));
        assert_eq!(t.ti.get("dline"), Some(&3));
        let dms: Vec<&str> = t
            .slots
            .iter()
            .filter(|s| slot_info(&t.oop_form, &s.oop_code).is_some_and(|m| m.group == PosGroup::Dm))
            .map(|s| s.oop.as_str())
            .collect();
        assert!(!dms.is_empty());
        assert!(dms.iter().all(|r| matches!(*r, "sdm" | "pdm")), "got {dms:?}");

        // Slow CBs still cap dline at Standard (2)
        let mut slow = ps;
        for p in &mut slow {
            if p.has_pos_group(PosGroup::Dc) {
                p.a.insert(Attr::Pac, 9.0);
                p.a.insert(Attr::Acc, 9.0);
            }
        }
        let sres = generate_tactic(&slow, &cfg, Lang::En, |_| {}).unwrap();
        assert_eq!(sres.main.tactic.ti.get("dline"), Some(&2));
    }

    #[test]
    fn physical_freak_striker_oi_and_opponent_oi_notes() {
        use crate::types::Player;
        let mut freak = Player { id: "h".into(), name: "Freak".into(), ..Player::default() };
        freak.a.insert(Attr::Pac, 17.0);
        freak.a.insert(Attr::Acc, 16.0);
        freak.a.insert(Attr::Str, 16.0);
        freak.a.insert(Attr::Dri, 14.0);
        let (ois, why) = crate::engine::insights::recommend_ois_for_danger(&freak, PosGroup::St, 0, Lang::En);
        assert!(!ois.contains(&"Tight marking"));
        assert!(!ois.contains(&"Tackle harder"));
        assert!(ois.contains(&"Show onto weaker foot"));
        assert!(ois.contains(&"Ease off tackles"));
        assert!(why.contains("fast, powerful striker"));

        let me = parse_squad(&fixture("squad_en.csv"), Lang::En).players;
        let mut opp = parse_squad(&fixture("squad_de.csv"), Lang::En).players;
        for p in &mut opp {
            p.a.insert(Attr::Pac, 15.0);
            p.a.insert(Attr::Acc, 15.0);
        }
        let mut t = crate::engine::new_tactic("4-3-3 DM Wide", "4-1-4-1 DM Wide", Lang::En);
        t.ti.insert("loe".into(), 2);
        t.ti.insert("press_trap".into(), 0);
        crate::engine::hungarian::auto_pick_xi(&mut t, &me, FitMode::Pure);
        let rep = crate::engine::insights::opponent_report(&t, &me, &opp, FitMode::Pure, Lang::En);
        assert!(rep.oi_notes.iter().any(|n| n.contains("Build-up OI trap")));
        assert!(rep.oi_notes.iter().any(|n| n.contains("Back-2 transition risk")));
    }

    #[test]
    fn generator_adapts_complexity_tis_and_pis_to_league_and_strength() {
        use crate::data::ti_val;
        use crate::engine::audit::complexity_cap;
        use crate::types::{LeagueContext, LeagueSource, RelativeStrength};

        let lower_dom = LeagueContext {
            name: "Liga 3".into(),
            source: LeagueSource::SaveTable,
            club_count: 16,
            strength_rank: 1,
            table_position: Some(1),
            table_played: 10,
            our_ca: 100.0,
            league_avg_ca: 85.0,
            strength_pct: 100,
            strength: RelativeStrength::Dominant,
            board_expect: Some(Expectation::Title),
            league_pace: 10.0,
            league_fw_pace: 10.2,
            league_cb_pace: 9.8,
            league_cb_air: 10.5,
            league_st_air: 10.5,
            league_tech: 9.5,
            league_energy: 10.0,
            league_dri: 9.8,
            league_iq: 9.2,
            league_stamina: 10.0,
            league_gk_shot: 10.0,
            league_def: 9.8,
            starter_points: None,
        };
        let top_und = LeagueContext {
            name: "Premier League".into(),
            source: LeagueSource::SaveTable,
            club_count: 20,
            strength_rank: 19,
            table_position: Some(18),
            table_played: 10,
            our_ca: 138.0,
            league_avg_ca: 152.0,
            strength_pct: 5,
            strength: RelativeStrength::Underdog,
            board_expect: Some(Expectation::Low),
            league_pace: 14.0,
            league_fw_pace: 14.5,
            league_cb_pace: 13.8,
            league_cb_air: 14.2,
            league_st_air: 14.2,
            league_tech: 14.0,
            league_energy: 14.2,
            league_dri: 14.0,
            league_iq: 13.8,
            league_stamina: 14.0,
            league_gk_shot: 14.0,
            league_def: 13.8,
            starter_points: None,
        };
        let top_dom = LeagueContext {
            name: "Premier League".into(),
            source: LeagueSource::SaveTable,
            club_count: 20,
            strength_rank: 1,
            table_position: Some(1),
            table_played: 10,
            our_ca: 168.0,
            league_avg_ca: 152.0,
            strength_pct: 100,
            strength: RelativeStrength::Dominant,
            board_expect: Some(Expectation::Title),
            ..top_und.clone()
        };

        // 4-quadrant complexity cap scaling
        assert!(complexity_cap(Some(11.5), Some(&lower_dom)) <= 10.0);
        assert!(complexity_cap(Some(11.5), Some(&top_und)) < complexity_cap(Some(11.5), Some(&lower_dom)));
        assert!(complexity_cap(Some(15.0), Some(&top_dom)) >= 15.0);
        let lower_und = LeagueContext {
            strength_rank: 15,
            our_ca: 76.0,
            strength_pct: 7,
            strength: RelativeStrength::Underdog,
            ..lower_dom.clone()
        };
        assert!(complexity_cap(Some(9.5), Some(&lower_und)) <= 6.0);

        // Same ~11.5-level squad tested in Lower-League Dominant vs Top-Flight Underdog
        let mut squad = parse_squad(&fixture("fmsave_players.csv"), Lang::En).players;
        for p in &mut squad {
            for &attr in &Attr::ALL {
                p.a.insert(attr, 11.5);
            }
            if p.has_pos_group(PosGroup::St) || p.has_pos_group(PosGroup::AmLr) {
                p.a.insert(Attr::Pac, 12.5);
                p.a.insert(Attr::Acc, 12.5);
                p.a.insert(Attr::Otb, 12.0);
            }
            if p.has_pos_group(PosGroup::Dc) {
                p.a.insert(Attr::Pac, 11.5);
                p.a.insert(Attr::Acc, 11.5);
                p.a.insert(Attr::Pas, 11.0);
                p.a.insert(Attr::Cmp, 11.0);
            }
        }

        let dom_res = generate_tactic(
            &squad,
            &GeneratorConfig {
                expect: Expectation::Mid,
                league: Some(lower_dom.clone()),
                ..GeneratorConfig::default()
            },
            Lang::En,
            |_| {},
        )
        .expect("lower dominant");
        assert_eq!(dom_res.main.tactic.ment, Mentality::Positive);
        assert!(
            dom_res.main.audit.complexity.cx <= dom_res.main.audit.cap,
            "lower-league dominant tactic must stay within complexity cap ({} <= {})",
            dom_res.main.audit.complexity.cx,
            dom_res.main.audit.cap
        );
        assert_eq!(ti_val(&dom_res.main.tactic, "trigger"), 4, "press more with energy edge");
        assert!(dom_res.main.audit.findings.iter().all(|f| f.sev != Severity::Crit));
        assert!(crate::data::pi_rules::pi_violations(&dom_res.main.tactic).is_empty());
        assert!(dom_res.main.plan_summary.contains("Liga 3"));
        assert!(!dom_res.main.pi_reasons.is_empty());

        // High-tier dominant squad (high complexity cap) retains Pass into Space (reception = 0).
        let mut elite_squad = squad.clone();
        for p in &mut elite_squad {
            for &attr in &Attr::ALL {
                p.a.insert(attr, 15.5);
            }
        }
        let elite_dom = generate_tactic(
            &elite_squad,
            &GeneratorConfig {
                expect: Expectation::Title,
                league: Some(top_dom),
                ..GeneratorConfig::default()
            },
            Lang::En,
            |_| {},
        )
        .expect("top dominant");
        assert!(elite_dom.main.audit.cap >= 15.0);
        assert_eq!(ti_val(&elite_dom.main.tactic, "reception"), 0, "pass into space when pace beats league CBs and cap allows");
        assert!(elite_dom.main.audit.findings.iter().all(|f| f.sev != Severity::Crit));

        let und_res = generate_tactic(
            &squad,
            &GeneratorConfig {
                expect: Expectation::Low,
                league: Some(top_und.clone()),
                ..GeneratorConfig::default()
            },
            Lang::En,
            |_| {},
        )
        .expect("top underdog");
        // Tested on 27.2.1 as favourite and as underdog: the attacking core does not change.
        for t in [&dom_res.main.tactic, &elite_dom.main.tactic, &und_res.main.tactic] {
            for (key, opt) in [("passing", 3), ("tempo", 4), ("width", 0), ("att_trans", 0), ("def_trans", 0)] {
                assert_eq!(ti_val(t, key), opt, "{key} with {} {}", t.ip_form, t.oop_form);
            }
        }
        assert!(ti_val(&und_res.main.tactic, "dline") <= 1, "lower line vs fast top-flight forwards");
        assert!(ti_val(&und_res.main.tactic, "trigger") <= 2, "restrained trigger press as underdog");
        assert!(und_res.main.audit.findings.iter().all(|f| f.sev != Severity::Crit));
        assert!(crate::data::pi_rules::pi_violations(&und_res.main.tactic).is_empty());
        assert!(und_res.main.plan_summary.contains("Premier League"));
        let all_pis: Vec<&str> = und_res
            .main
            .tactic
            .slots
            .iter()
            .flat_map(|s| s.pis.iter().map(String::as_str))
            .collect();
        assert!(
            all_pis.contains(&"Take fewer risks") || all_pis.contains(&"Hold position"),
            "expected protective PIs for underdog, got {all_pis:?}"
        );
    }
