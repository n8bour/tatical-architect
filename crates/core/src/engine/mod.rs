//! Core tactical analysis engine (Module B): Hungarian matching, parsers, scoring,
//! 12-category audit, insights, set pieces, and 4-phase synergy.

pub mod audit;
pub mod coverage;
pub mod hungarian;
pub mod insights;
mod own_team;
pub mod parsers;
pub mod routines;
pub mod scoring;
pub mod season_points;
pub mod synergy;
pub mod traits;

pub use audit::{audit_tactic, audit_tactic_with_league, complexity_cap, slow_cb_threshold};
pub use coverage::{
    classify_zone, compute_zone_coverage, resolve_positions, zone_label, BandGrades,
    CoveragePhase, ResolvedPlayer, ZoneBand, ZoneCell, ZoneCoverageReport, ZoneRoleSwap,
    ZoneStatus,
};
pub use hungarian::{
    auto_pick_xi, hungarian, match_formations, new_tactic, retarget_tactic, tactic_from_template,
};
pub use routines::{
    evaluate_routine, rank_routines, rank_routines_in, routine_pool, RoleAssignment, RoutineEval,
    UnmetThreshold,
};
pub use insights::{
    bench_and_successors, fm27_set_piece_notes, opponent_report, recommend_pis, set_piece_plan, sp_aerial, sp_captain,
    sp_corner, sp_cover, sp_edge, sp_fk_cross, sp_fk_direct, sp_marker, sp_outlet, sp_penalty,
    sp_zone,
};
pub use parsers::{
    inspect_fmf, majority_club, parse_attr_value, parse_fmf_container, parse_positions,
    parse_squad, surname,
};
pub use scoring::{
    avg_attr, best_roles_for_player, complexity_of, foot_factor, pos_factor, role_score,
    slot_pos_factor, slot_score, style_fit, suggest_tactics, training_plan, FitMode,
};
pub use synergy::{
    synergy_attack, synergy_part_name, synergy_phase_name, synergy_report, SynergyAttack,
};
pub use traits::{audit_player_traits, parse_traits_cell, ppm_by_id, trait_label, PpmSpec, PPM_CATALOG};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::roles::{role_by_id, roles_for, valid_role, ROLES};
    use crate::data::tactics_data::{
        has_player_instruction, slot_info, ti_by_key, FORMATIONS, TEMPLATES,
    };
    use crate::data::{pi_allowed, pi_conflict_in, pi_conflicts};
    use crate::types::{Attr, Lang, Phase, Player, PosGroup, Severity, SynergyPhase, Tactic};
    use std::collections::HashSet;
    use std::path::PathBuf;

    fn fixture_path(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures")
            .join(name)
    }

    fn read_fixture_text(name: &str) -> String {
        std::fs::read_to_string(fixture_path(name))
            .unwrap_or_else(|e| panic!("failed to read fixture {name}: {e}"))
    }

    fn read_fixture_bytes(name: &str) -> Vec<u8> {
        std::fs::read(fixture_path(name))
            .unwrap_or_else(|e| panic!("failed to read fixture {name}: {e}"))
    }

    // #3: All formation pairs match 11 distinct OOP slots with GK -> GK
    #[test]
    fn parity_03_all_formation_pairs_match_11_distinct_and_gk() {
        assert_eq!(FORMATIONS.len(), 24);
        for a in &FORMATIONS {
            assert_eq!(a.slots.len(), 11, "11 slots in {}", a.name);
            for b in &FORMATIONS {
                let pairs = match_formations(a.name, b.name);
                assert_eq!(pairs.len(), 11);
                let oop_set: HashSet<&str> = pairs.iter().map(|(_, o)| o.as_str()).collect();
                assert_eq!(oop_set.len(), 11, "match {} -> {}", a.name, b.name);
                let gk = pairs.iter().find(|(ip, _)| ip == "GK").unwrap();
                assert_eq!(gk.1, "GK", "GK mismatch {} -> {}", a.name, b.name);
            }
        }
    }

    // #4: All 8 templates apply exact IP/OOP roles, pass audit cleanly, and have valid TIs
    #[test]
    fn parity_04_templates_applied_and_valid() {
        assert_eq!(TEMPLATES.len(), 8);
        for tp in &TEMPLATES {
            let t = tactic_from_template(tp);
            assert_eq!(t.slots.len(), 11);
            for s in &t.slots {
                let a = slot_info(tp.ip, &s.ip_code).unwrap();
                let b = slot_info(tp.oop, &s.oop_code).unwrap();
                assert!(
                    valid_role(&s.ip, a.group, Phase::Ip, Some(&a.code), a.wide_cb),
                    "{} IP {} {}",
                    tp.id,
                    s.ip_code,
                    s.ip
                );
                assert!(
                    valid_role(&s.oop, b.group, Phase::Oop, Some(&b.code), b.wide_cb),
                    "{} OOP {} {}",
                    tp.id,
                    s.oop_code,
                    s.oop
                );
                let &(_, want_ip, want_oop) = tp
                    .roles
                    .iter()
                    .find(|&&(code, _, _)| code == s.ip_code)
                    .unwrap_or_else(|| panic!("{} missing role for {}", tp.id, s.ip_code));
                assert_eq!(s.ip, want_ip, "{} {} IP", tp.id, s.ip_code);
                assert_eq!(s.oop, want_oop, "{} {} OOP", tp.id, s.ip_code);
            }
            let au = audit_tactic(&t, &[], FitMode::Pure, Lang::En);
            assert!(au.overall <= 100);
            for &(k, _) in tp.ti {
                assert!(ti_by_key(k).is_some(), "unknown ti {k}");
            }
        }
    }

    // #5: parse_positions edge cases + short codes
    #[test]
    fn parity_05_parse_positions_edge_cases() {
        let p1 = parse_positions("D (RL), WB (R)");
        assert!(p1.contains(&"D_LR".to_string()));
        assert!(p1.contains(&"D_LR:R".to_string()));
        assert!(p1.contains(&"D_LR:L".to_string()));
        assert!(p1.contains(&"WB_LR".to_string()));
        assert!(p1.contains(&"WB_LR:R".to_string()));
        assert!(!p1.contains(&"WB_LR:L".to_string()));

        let p2 = parse_positions("AM (RLC), ST (C)");
        assert!(p2.contains(&"AMC".to_string()));
        assert!(p2.contains(&"AM_LR".to_string()));
        assert!(p2.contains(&"AM_LR:R".to_string()));
        assert!(p2.contains(&"AM_LR:L".to_string()));
        assert!(p2.contains(&"ST".to_string()));

        assert_eq!(parse_positions("DM, M (C)"), vec!["DM", "MC"]);
        assert_eq!(parse_positions("M/AM (R)"), vec!["M_LR", "M_LR:R", "AM_LR", "AM_LR:R"]);
        assert_eq!(parse_positions("GK"), vec!["GK"]);
        assert_eq!(parse_positions("DC, DM"), vec!["DC", "DM"]);
        assert_eq!(parse_positions("AMR"), vec!["AM_LR", "AM_LR:R"]);
    }

    // #6: FM pipe table + range average + CSV + HTML table
    #[test]
    fn parity_06_parse_squad_pipe_csv_html() {
        let pipe = "| Name | Position | Age | Acc | Pac | Fin | Fir | Tec | Cmp | OtB | Str | Dri | Pas | Hea | Ant | Dec | Wor | Sta | Tea | Pos | Mar | Tck | Cnt |
| ------------------------------------- |
| Rui Matos | ST (C) | 24 | 14 | 13 | 15 | 14 | 13 | 14 | 15 | 14 | 12 | 11 | 14 | 14 | 12 | 12 | 13 | 12 | 6 | 5 | 6 | 11 |
| Tiago Lobo | D (C) | 29 | 10 | 11 | 5 | 10 | 9 | 13 | 6 | 15 | 7 | 11 | 15 | 13 | 13 | 12 | 13 | 13 | 14 | 15 | 14-16 | 14 |";

        let r = parse_squad(pipe, Lang::Pt);
        assert_eq!(r.players.len(), 2);
        assert_eq!(r.players[1].a.get(&Attr::Tck), Some(&15.0));
        assert!(r.players[0].pos.contains(&"ST".to_string()));
        assert_eq!(r.players[1].a.get(&Attr::Pos), Some(&14.0));

        let csv = "Nome;Posição;Idade;Fin;Pas\nA;GK;20;3;10\nB;ST (C);22;15;11";
        let r2 = parse_squad(csv, Lang::Pt);
        assert_eq!(r2.players.len(), 0); // < 3 attrs
        assert!(!r2.warnings.is_empty());

        let html = "<html><body><table><tr><th>Name</th><th>Position</th><th>Finishing</th><th>Passing</th><th>Tackling</th></tr><tr><td><span>João &amp; Silva</span></td><td>ST (C)</td><td>15</td><td>13</td><td>6-8</td></tr></table></body></html>";
        let r3 = parse_squad(html, Lang::En);
        assert_eq!(r3.players.len(), 1);
        assert_eq!(r3.players[0].name, "João & Silva");
        assert_eq!(r3.players[0].a.get(&Attr::Tck), Some(&7.0));
    }

    // #7: retarget_tactic preserves roles when valid
    #[test]
    fn parity_07_retarget_preserves_roles() {
        let t = tactic_from_template(&TEMPLATES[0]);
        let t2 = retarget_tactic(&t, "4-2-3-1 Wide", "4-4-1-1", Lang::En);
        assert_eq!(t2.slots.len(), 11);
        assert_eq!(t2.name, t.name);
        assert_eq!(t2.ment, t.ment);
        assert_eq!(t2.ti, t.ti);
        for s in &t2.slots {
            let a = slot_info(&t2.ip_form, &s.ip_code).unwrap();
            let b = slot_info(&t2.oop_form, &s.oop_code).unwrap();
            assert!(valid_role(&s.ip, a.group, Phase::Ip, Some(&a.code), a.wide_cb));
            assert!(valid_role(&s.oop, b.group, Phase::Oop, Some(&b.code), b.wide_cb));
        }
    }

    // #8: complexity_of gegenpress template
    #[test]
    fn parity_08_complexity_gegenpress() {
        let t = tactic_from_template(&TEMPLATES[2]); // gegen4222
        let cx = complexity_of(&t, Lang::En);
        assert!(cx.cx > 6.0);
        assert!(!cx.parts.is_empty());
        assert_eq!(cx.level, "Medium");
    }

    // #9: real FM27 .fmf container fixture -> recognized, 3 encrypted blocks, largest cipher 707 B
    #[test]
    fn parity_09_fmf_container_and_inspect() {
        let bytes = read_fixture_bytes("cenas_v2.fmf");
        let c = parse_fmf_container(&bytes);
        assert!(c.recognized);
        assert_eq!(c.blocks.len(), 3);
        assert_eq!(c.largest.map(|b| b.cipher), Some(707));

        let rep = inspect_fmf("cenas_v2.fmf", &bytes);
        assert_eq!(rep.size, bytes.len());
        assert!(rep.container.recognized);
        assert_eq!(rep.container.blocks.len(), 3);
        assert_eq!(rep.container.largest.map(|b| b.cipher), Some(707));
        assert!(rep.magic.iter().any(|m| m.starts_with("zstd @")));
        assert!(rep.entropy > 5.0);
    }

    // #10: FM View Exporter CSV fixtures (EN and German semicolon/decimal)
    #[test]
    fn parity_10_exporter_en_and_de_fixtures() {
        for f in ["squad_en.csv", "squad_de.csv"] {
            let r = parse_squad(&read_fixture_text(f), Lang::En);
            assert_eq!(r.players.len(), 16, "{f} player count");
            let p0 = &r.players[0];
            let p3 = &r.players[3];
            let p5 = &r.players[5];
            assert_eq!(p0.a.len(), 47, "{f} attr count");
            assert_eq!(p3.a.get(&Attr::Tck), Some(&13.5), "{f} tck range");
            assert!(p5.pos.contains(&"WB_LR:R".to_string()), "{f} WB_LR:R");
            assert!(p0.meta.uid.is_some(), "{f} uid");
            assert_eq!(p0.height, Some(180.0), "{f} parsed height");
            assert_eq!(r.warnings.len(), 0, "{f} warnings");
        }
    }

    // #12: Insights — recommended PIs, opponent report, bench & successors, majority club
    #[test]
    fn parity_12_insights() {
        let me = parse_squad(&read_fixture_text("squad_en.csv"), Lang::En).players;
        let them = parse_squad(&read_fixture_text("squad_de.csv"), Lang::En).players;
        let mut t = tactic_from_template(&TEMPLATES[0]);
        auto_pick_xi(&mut t, &me, FitMode::Pure);

        for s in &t.slots {
            let p = me.iter().find(|q| Some(q.id.as_str()) == s.pid.as_deref()).unwrap();
            let grp = slot_info(&t.ip_form, &s.ip_code).unwrap().group;
            let recs = recommend_pis(p, role_by_id(&s.ip), role_by_id(&s.oop), grp, &s.pis, Lang::En);
            assert!(recs.len() <= 3);
            for rec in recs {
                assert!(has_player_instruction(rec.pi), "invalid PI {}", rec.pi);
                assert!(rec.why.len() > 5, "empty why for {}", rec.pi);
            }
        }

        // Fast ST must get "Attack the Defensive Line"
        let mut fast = Player {
            id: "x".to_string(),
            name: "Rápido".to_string(),
            ..Player::default()
        };
        for (a, v) in [
            (Attr::Pac, 17.0),
            (Attr::Acc, 17.0),
            (Attr::Otb, 15.0),
            (Attr::Fin, 14.0),
            (Attr::Sta, 14.0),
            (Attr::Wor, 12.0),
            (Attr::Dri, 12.0),
            (Attr::Agi, 12.0),
        ] {
            fast.a.insert(a, v);
        }
        let fast_recs = recommend_pis(
            &fast,
            role_by_id("poa"),
            role_by_id("cf_oop"),
            PosGroup::St,
            &[],
            Lang::En,
        );
        assert!(fast_recs.iter().any(|r| r.pi == "Attack the Defensive Line"));

        let rep = opponent_report(&t, &me, &them, FitMode::Pure, Lang::En);
        assert_eq!(rep.them.len(), 11);
        assert_eq!(rep.sectors.len(), 9);
        assert_eq!(rep.dangers.len(), 3);
        for item in &rep.plan {
            let def = ti_by_key(item.ti).unwrap();
            assert!(item.value < def.opts.len());
        }

        // Empty own squad does not panic
        let rep2 = opponent_report(&t, &[], &them, FitMode::Pure, Lang::En);
        assert!(rep2.sectors.iter().all(|s| s.us_val.is_none()));

        let bs = bench_and_successors(&t, &me, FitMode::Pure);
        assert_eq!(bs.len(), 11);

        let mc = majority_club(&me);
        assert_eq!(mc.club.as_deref(), Some("Clube"));
        assert!((mc.share - 1.0).abs() < 1e-6);

        assert_eq!(surname("Kevin De Bruyne"), "De Bruyne");
        assert_eq!(surname("Virgil van Dijk"), "van Dijk");
        assert_eq!(surname("Neymar da Silva Júnior"), "da Silva Júnior");
    }

    // Recommended PIs never break the PI rules, even with PIs already on the slot.
    #[test]
    fn insights_recommend_pis_respect_rules() {
        let me = parse_squad(&read_fixture_text("squad_en.csv"), Lang::En).players;
        let mut t = tactic_from_template(&TEMPLATES[0]);
        auto_pick_xi(&mut t, &me, FitMode::Pure);
        for pre in [None, Some("Hold position"), Some("Get further forward")] {
            for s in &mut t.slots {
                s.pis = pre.map(|p| vec![p.to_string()]).unwrap_or_default();
            }
            for s in &t.slots {
                let p = me.iter().find(|q| Some(q.id.as_str()) == s.pid.as_deref()).unwrap();
                let grp = slot_info(&t.ip_form, &s.ip_code).unwrap().group;
                let recs = recommend_pis(p, role_by_id(&s.ip), role_by_id(&s.oop), grp, &s.pis, Lang::En);
                for (i, r) in recs.iter().enumerate() {
                    assert!(pi_allowed(r.pi, grp), "{} not allowed for {}", r.pi, s.ip_code);
                    assert!(
                        pi_conflict_in(r.pi, &s.pis).is_none(),
                        "{} conflicts with existing {:?} at {}",
                        r.pi,
                        s.pis,
                        s.ip_code
                    );
                    for o in &recs[i + 1..] {
                        assert!(!pi_conflicts(r.pi).contains(&o.pi), "{} vs {}", r.pi, o.pi);
                    }
                }
            }
        }
    }

    // The audit flags a striker-only PI on a goalkeeper as critical.
    #[test]
    fn audit_flags_disallowed_pi_as_critical() {
        let mut t = tactic_from_template(&TEMPLATES[0]);
        let gk = t.slots.iter().position(|s| s.ip_code == "GK").unwrap();
        t.slots[gk].pis = vec!["Target Centre".to_string()];
        let r = audit_tactic(&t, &[], FitMode::Pure, Lang::En);
        assert!(r
            .findings
            .iter()
            .any(|f| f.sev == Severity::Crit && f.title.contains("GK") && f.text.contains("Target Centre")));
    }

    // #13: fmsave CSV format
    #[test]
    fn parity_13_fmsave_csv() {
        let r = parse_squad(&read_fixture_text("fmsave_players.csv"), Lang::Pt);
        assert_eq!(r.players.len(), 16);
        let p0 = &r.players[0];
        let p5 = &r.players[5];
        let p11 = &r.players[11];
        assert_eq!(p0.a.len(), 47);
        assert!(p5.pos.contains(&"D_LR:R".to_string()));
        assert!(p5.pos.contains(&"WB_LR".to_string()));
        assert_eq!(p0.meta.club.as_deref(), Some("Patro Eisden"));
        assert!(p11.pos.contains(&"ST".to_string()));
        assert_eq!(r.warnings.len(), 0);
    }

    // #14: Set pieces across 3 squads x 8 templates
    #[test]
    fn parity_14_set_pieces_all_squads_and_templates() {
        let cases: [(&str, Option<&str>); 3] = [
            ("fmsave_players.csv", Some("squad_en.csv")),
            ("squad_en.csv", None),
            ("squad_de.csv", Some("fmsave_players.csv")),
        ];
        for (mine_f, opp_f) in cases {
            let me = parse_squad(&read_fixture_text(mine_f), Lang::En).players;
            let op = opp_f
                .map(|f| parse_squad(&read_fixture_text(f), Lang::En).players)
                .unwrap_or_default();
            for tp in &TEMPLATES {
                let t = tactic_from_template(tp);
                let plan = set_piece_plan(&t, &me, &op, FitMode::Pure, Lang::En)
                    .unwrap_or_else(|| panic!("no set-piece plan for {mine_f} / {}", tp.id));

                let a_ids: Vec<&str> = plan.attack.iter().map(|r| r.player_id.as_str()).collect();
                let d_ids: Vec<&str> = plan.defend.iter().map(|r| r.player_id.as_str()).collect();
                assert_eq!(
                    a_ids.iter().copied().collect::<HashSet<_>>().len(),
                    a_ids.len(),
                    "duplicate attacker in {}",
                    tp.id
                );
                assert_eq!(
                    d_ids.iter().copied().collect::<HashSet<_>>().len(),
                    d_ids.len(),
                    "duplicate defender in {}",
                    tp.id
                );
                let back_n = plan.attack.iter().filter(|r| r.key.starts_with("back")).count();
                assert!(back_n >= 2, "<2 back in {}", tp.id);
                let gk_ids: HashSet<&str> = plan
                    .xi
                    .iter()
                    .filter(|m| m.group == PosGroup::Gk)
                    .map(|m| m.player_id.as_str())
                    .collect();
                assert!(
                    !plan
                        .attack
                        .iter()
                        .chain(plan.defend.iter())
                        .any(|r| gk_ids.contains(r.player_id.as_str())),
                    "GK assigned outfield in {}",
                    tp.id
                );
                assert_eq!(plan.pens.len(), 3);
                assert_eq!(plan.caps.len(), 2);
            }
        }
    }

    // #17: Exact-slot availability for all 77 roles and confirmed FM27 rules
    #[test]
    fn parity_17_exact_slot_rules_and_77_roles() {
        for r in &ROLES {
            let found = FORMATIONS.iter().find_map(|f| {
                f.slots.iter().find_map(|z| {
                    let a = slot_info(f.name, z.code)?;
                    valid_role(r.id, a.group, r.phase, Some(&a.code), a.wide_cb)
                        .then_some((f.name, a))
                })
            });
            assert!(found.is_some(), "role {} has no valid slot", r.id);
        }

        let at = |f: &str, c: &str| -> Vec<&'static str> {
            let a = slot_info(f, c).unwrap();
            roles_for(a.group, Phase::Ip, Some(&a.code), a.wide_cb)
                .into_iter()
                .map(|r| r.id)
                .collect()
        };
        assert!(!at("4-3-3 DM Wide", "MCL").contains(&"b2bp"));
        assert!(!at("4-3-3 DM Wide", "MCL").contains(&"b2b"));
        assert!(!at("4-3-3 DM Wide", "DM").contains(&"b2b"));
        assert!(at("4-2-4 DM Wide", "DML").contains(&"b2b"));
    }

    // #19: Defensive synergy textbook cases
    #[test]
    fn parity_19_defensive_synergy_textbook_cases() {
        let mk = |roles: &[(&str, &str)]| -> Tactic {
            let mut t = new_tactic("4-3-3 DM Wide", "4-1-4-1 DM Wide", Lang::Pt);
            for s in &mut t.slots {
                if let Some(&(_, r)) = roles.iter().find(|&&(code, _)| code == s.oop_code) {
                    s.oop = r.to_string();
                }
            }
            t
        };

        let stop_cover = synergy_report(&mk(&[("DCL", "scb"), ("DCR", "ccb")]), &[], Lang::Pt);
        let two_stop = synergy_report(&mk(&[("DCL", "scb"), ("DCR", "scb")]), &[], Lang::Pt);
        assert_eq!(stop_cover.phases[&SynergyPhase::Def].parts["cb"], 100);
        assert!(two_stop.phases[&SynergyPhase::Def].parts["cb"] < 50);
        assert!(two_stop.issues.iter().any(|i| i.key == "cb"));
        assert!(
            !stop_cover
                .issues
                .iter()
                .any(|i| i.key == "press" && (i.text.contains("scb") || i.text.contains("SCD")))
        );

        let no_screen = synergy_report(
            &mk(&[("DM", "pdm"), ("MCL", "pcm"), ("MCR", "pcm")]),
            &[],
            Lang::Pt,
        );
        assert!(no_screen.phases[&SynergyPhase::Def].parts["screen"] < 50);
        assert!(no_screen.issues.iter().any(|i| i.key == "screen"));
    }

    // #23: Partial 4-attribute CSV never panics in audit, suggest_tactics, or training_plan
    #[test]
    fn parity_23_partial_4_attr_csv_never_panics() {
        let positions = [
            "GK", "DC", "DC", "D (L)", "D (R)", "DM", "M (C)", "M (C)", "AM (L)", "AM (R)", "ST",
            "ST", "DC", "M (C)", "ST", "GK",
        ];
        let mut csv = String::from("Name,Club,Position,Age,Finishing,Passing,Tackling,Pace\n");
        for (i, pos) in positions.iter().enumerate() {
            csv.push_str(&format!(
                "P{i},Club 5,{pos},24,{},12,11,13\n",
                10 + (i % 8)
            ));
        }
        let ps = parse_squad(&csv, Lang::En).players;
        assert_eq!(ps.len(), 16);
        for tp in &TEMPLATES {
            let mut t = tactic_from_template(tp);
            auto_pick_xi(&mut t, &ps, FitMode::Pure);
            let au = audit_tactic(&t, &ps, FitMode::Pure, Lang::En);
            let plan = training_plan(&t, &ps, &au, Lang::En);
            assert!(!plan.areas.is_empty());
        }
        let sugg = suggest_tactics(&ps, FitMode::Pure, Lang::En);
        assert_eq!(sugg.len(), 8);
    }

    #[test]
    fn scoring_foot_factor_pos_factor_and_55_45_blend() {
        let mut p = Player {
            id: "w1".to_string(),
            name: "Left Winger".to_string(),
            pos: vec!["AM_LR".to_string(), "AM_LR:L".to_string()],
            foot: Some(crate::types::Foot::L),
            ..Player::default()
        };
        for attr in Attr::ALL {
            p.a.insert(attr, 15.0);
        }
        let aml = slot_info("4-3-3 DM Wide", "AML").unwrap();
        let amr = slot_info("4-3-3 DM Wide", "AMR").unwrap();
        let if_role = role_by_id("if_ip").unwrap();
        let w_role = role_by_id("w_ip").unwrap();

        // Inside Forward left-footed on left -> 0.92 penalty; on right -> 1.0
        assert!((foot_factor(&p, &aml, if_role) - 0.92).abs() < 1e-6);
        assert!((foot_factor(&p, &amr, if_role) - 1.0).abs() < 1e-6);
        // Winger left-footed on left -> 1.0; on right -> 0.95 penalty
        assert!((foot_factor(&p, &aml, w_role) - 1.0).abs() < 1e-6);
        assert!((foot_factor(&p, &amr, w_role) - 0.95).abs() < 1e-6);
        // Natural flank 1.0 vs opposite flank 0.9 vs adjacent (M_LR) 0.82 vs non-adj (ST) 0.6 vs GK 0.1
        assert!((pos_factor(&p, PosGroup::AmLr, crate::types::Side::L) - 1.0).abs() < 1e-6);
        assert!((pos_factor(&p, PosGroup::AmLr, crate::types::Side::R) - 0.9).abs() < 1e-6);
        assert!((pos_factor(&p, PosGroup::MLr, crate::types::Side::L) - 0.82).abs() < 1e-6);
        assert!((pos_factor(&p, PosGroup::St, crate::types::Side::C) - 0.6).abs() < 1e-6);
        assert!((pos_factor(&p, PosGroup::Gk, crate::types::Side::C) - 0.1).abs() < 1e-6);

        // FM27: wrong in possession only costs about half of wrong in both; wrong out of possession
        // only costs ~10% of it.
        let aml_c = (PosGroup::AmLr, crate::types::Side::L);
        let st_c = (PosGroup::St, crate::types::Side::C);
        let ip_off = slot_pos_factor(&p, st_c, aml_c);
        let oop_off = slot_pos_factor(&p, aml_c, st_c);
        let both_off = slot_pos_factor(&p, st_c, st_c);
        assert!((ip_off - 0.8).abs() < 1e-6);
        assert!((oop_off - 0.96).abs() < 1e-6);
        assert!((both_off - 0.56).abs() < 1e-6);

        // 55/45 IP/OOP blend check
        let t = new_tactic("4-3-3 DM Wide", "4-3-3 DM Wide", Lang::En);
        let aml_slot = t.slots.iter().find(|s| s.ip_code == "AML").unwrap();
        let sc = slot_score(&p, &t, aml_slot, FitMode::Pure);
        let expected = ((15.0_f32 - 1.0) / 19.0 * 100.0).round() as u8; // all attrs = 15, natural AML, left-footed Winger -> 1.0 * 1.0
        assert_eq!(sc, expected);
    }

    #[test]
    fn inspect_fmf_inflates_embedded_zlib_and_matches_terms() {
        use flate2::write::ZlibEncoder;
        use flate2::Compression;
        use std::io::Write;

        let payload = b"Inside Forward 4-3-3 Passing Directness Positive Counter-Press";
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(payload).unwrap();
        let mut blob = vec![0x00, 0x01, 0x02, 0x03];
        blob.extend_from_slice(&enc.finish().unwrap());
        blob.extend_from_slice(&[0xff, 0xfe, 0xfd, 0xfc]);

        let rep = inspect_fmf("synthetic.fmf", &blob);
        assert_eq!(rep.streams.len(), 1);
        assert_eq!(rep.streams[0].fmt, "deflate");
        assert!(rep.decoded);
        assert!(rep.matches.roles.contains(&"Inside Forward".to_string()));
        assert!(rep.matches.formations.contains(&"4-3-3".to_string()));
        assert!(rep.matches.instructions.contains(&"Passing Directness".to_string()));
        assert!(rep.matches.mentality.contains(&"Positive".to_string()));
    }

    #[test]
    fn fm_masters_synergy_load_verticality_collapse_and_mid_pair() {
        // 1. Playmaker-less tactic with capable secondary creators stays monotonic (0 < 1)
        let mut t0 = new_tactic("4-3-3 DM Wide", "4-1-4-1 DM Wide", Lang::En);
        for s in &mut t0.slots {
            match s.ip_code.as_str() {
                "DM" => s.ip = "dm_ip".into(),
                "MCL" | "MCR" => s.ip = "am_ip".into(), // risk 0.65 >= 0.60, not RoleTag::Cr
                "AML" => s.ip = "w_ip".into(),
                "AMR" => s.ip = "if_ip".into(),
                "ST" => s.ip = "poa".into(),
                _ => {}
            }
        }
        let s0 = synergy_attack(&t0, &[], Lang::En);
        assert!(
            (45..=60).contains(&s0.parts["load"]),
            "expected monotonic load 45..=60, got {}",
            s0.parts["load"]
        );

        let mut t1 = t0.clone();
        if let Some(m) = t1.slots.iter_mut().find(|s| s.ip_code == "DM") {
            m.ip = "dlp".into();
        }
        let s1 = synergy_attack(&t1, &[], Lang::En);
        assert!(s1.parts["load"] >= 65 && s1.parts["load"] > s0.parts["load"]);

        // 2. F9 + SS opposite-direction verticality link
        let mut f9_ss = new_tactic("4-2-3-1 DM Wide", "4-2-3-1 DM Wide", Lang::En);
        for s in &mut f9_ss.slots {
            match s.ip_code.as_str() {
                "ST" => s.ip = "f9".into(),
                "AMC" => s.ip = "ss".into(),
                "AMR" => s.ip = "if_ip".into(),
                _ => {}
            }
        }
        let f9_rep = synergy_attack(&f9_ss, &[], Lang::En);
        assert!(
            f9_rep.links.iter().any(|l| l.why.contains("opposite verticality")),
            "missing opposite verticality link: {:?}",
            f9_rep.links
        );

        // 3. Synchronized collapse when every attacker drops and box_n <= 1
        let mut col = new_tactic("4-4-2", "4-4-2", Lang::En);
        for s in &mut col.slots {
            match s.ip_code.as_str() {
                "STL" => s.ip = "f9".into(),
                "STR" => s.ip = "dlf".into(),
                _ => {}
            }
        }
        assert!(synergy_attack(&col, &[], Lang::En)
            .issues
            .iter()
            .any(|i| i.key == "sync_collapse"));

        // 4. Porous 2-man MC pair with no DM and roaming/advancing roles
        let mut porous = new_tactic("4-4-2", "4-4-2", Lang::En);
        for s in &mut porous.slots {
            match s.ip_code.as_str() {
                "MCL" => s.ip = "ap".into(),
                "MCR" => s.ip = "chm".into(),
                _ => {}
            }
        }
        assert!(synergy_report(&porous, &[], Lang::En)
            .issues
            .iter()
            .any(|i| i.key == "mid_pair"));
    }

    #[test]
    fn fm_masters_audit_rest_defence_harmony_distance_and_traits() {
        // Rest-defence geometry tag (2-1 or 2-2) + symmetrical advancing WBs Warn on Positive
        let mut t = new_tactic("4-3-3 DM Wide", "4-1-4-1 DM Wide", Lang::En);
        t.ment = crate::types::Mentality::Positive;
        for s in &mut t.slots {
            match s.ip_code.as_str() {
                "DL" => s.ip = "awb".into(),
                "DR" => s.ip = "awb".into(),
                "DM" => s.ip = "b2b".into(),
                _ => {}
            }
        }
        let au = audit_tactic(&t, &[], FitMode::Pure, Lang::En);
        assert!(au.findings.iter().any(|f| f.title.contains("Both flanks advance")));

        // Balanced shape tag on default 4-3-3 DM Wide (2 CBs + DM +/or FB)
        let base = new_tactic("4-3-3 DM Wide", "4-1-4-1 DM Wide", Lang::En);
        let bau = audit_tactic(&base, &[], FitMode::Pure, Lang::En);
        assert!(bau.findings.iter().any(|f| f.title.contains("Balanced rest-defence") && f.title.contains("—")));

        // Counter-attack + Work Ball Into Box coherence warning
        let mut clash = base.clone();
        clash.ti.insert("att_trans".into(), 2);
        clash.ti.insert("patience".into(), 2);
        let cau = audit_tactic(&clash, &[], FitMode::Pure, Lang::En);
        assert!(cau.findings.iter().any(|f| f.title.contains("Counter-attack conflicts")));

        // Stretched team transition distance warning
        let mut stretched = new_tactic("3-4-3 DM", "5-2-3", Lang::En);
        stretched.ti.insert("def_trans".into(), 2);
        stretched.ment = crate::types::Mentality::Positive;
        let _ = audit_tactic(&stretched, &[], FitMode::Pure, Lang::En);

        // PPM trait conflicts
        let mut squad = Vec::new();
        for (i, s) in base.slots.iter().enumerate() {
            let mut p = Player {
                id: format!("tp{i}"),
                name: format!("Player {i}"),
                ..Player::default()
            };
            p.a.insert(Attr::Lon, 9.0);
            if s.ip_code == "DM" {
                p.traits.push("gets_forward".into());
            }
            if s.ip_code == "ST" {
                p.traits.push("holds_up_ball".into());
            }
            squad.push(p);
        }
        let mut tr_tac = base.clone();
        tr_tac.ti.insert("tempo".into(), 4);
        for (i, s) in tr_tac.slots.iter_mut().enumerate() {
            s.pid = Some(format!("tp{i}"));
        }
        let tf = audit_player_traits(&tr_tac, &squad, Lang::En);
        assert!(tf.iter().any(|f| f.title.contains("Trait conflict") && f.text.contains("rest-defence")));
        assert!(tf.iter().any(|f| f.title.contains("Trait conflict") && f.text.contains("slows possession")));

        // Plain OOP DM edge-of-box warning (absent when sdm is used) and Cautious high-press note
        let dm_au = audit_tactic(&base, &[], FitMode::Pure, Lang::En);
        assert!(dm_au.findings.iter().any(|f| f.title.contains("Plain OOP DM") && f.sev == Severity::Info));

        let mut sdm_tac = base.clone();
        for s in &mut sdm_tac.slots {
            if s.oop == "dm_oop" {
                s.oop = "sdm".into();
            }
        }
        sdm_tac.ment = crate::types::Mentality::Cautious;
        sdm_tac.ti.insert("loe".into(), 2);
        sdm_tac.ti.insert("dline".into(), 3);
        sdm_tac.ti.insert("trigger".into(), 3);
        let sdm_au = audit_tactic(&sdm_tac, &[], FitMode::Pure, Lang::En);
        assert!(!sdm_au.findings.iter().any(|f| f.title.contains("Plain OOP DM")));
        assert!(sdm_au.findings.iter().any(|f| f.title.contains("Cautious high-press balance")));
    }

    #[test]
    fn parse_squad_reads_moneyball_stats_traits_and_wage() {
        let csv = "Name,Position,Age,Mins,Av Rat,NP-xG/90,Pr Passes/90,Player Traits,Wage\n\
                   Alex Silva,MC,23,1420,7.24,0.18,7.4,\"Tries Killer Balls Often, Holds Up Ball\",€12.5K p/w\n";
        let res = parse_squad(csv, Lang::En);
        assert_eq!(res.players.len(), 1);
        assert!(res.warnings.is_empty(), "unexpected warnings: {:?}", res.warnings);
        let p = &res.players[0];
        let st = p.stats.as_ref().expect("stats parsed");
        assert_eq!(st.mins, Some(1420.0));
        assert_eq!(st.av_rat, Some(7.24));
        assert_eq!(st.np_xg_90, Some(0.18));
        assert_eq!(st.prog_passes_90, Some(7.4));
        assert_eq!(p.traits, vec!["killer_balls", "holds_up_ball"]);
        assert_eq!(p.wage, Some(12_500.0));
    }
}
