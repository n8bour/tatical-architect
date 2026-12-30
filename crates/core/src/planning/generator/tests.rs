use super::*;
use crate::data::pi_rules::pi_violations;
use crate::data::ti_val;
use crate::types::{AuditCat, Expectation, Foot, RoleTag, Severity};

fn mk_player(id: &str, name: &str, pos: &[&str], overrides: &[(Attr, f32)], base: f32) -> Player {
    let mut a = BTreeMap::new();
    for &attr in &Attr::ALL {
        a.insert(attr, base);
    }
    for &(k, v) in overrides {
        a.insert(k, v);
    }
    Player {
        id: id.to_string(),
        name: name.to_string(),
        pos: pos.iter().map(|s| s.to_string()).collect(),
        pos_raw: pos.join(","),
        age: Some(25.0),
        a,
        foot: Some(Foot::R),
        ..Default::default()
    }
}

#[test]
fn cohesion_first_handles_slow_cbs_target_runner_pair_and_ball_playing_dm() {
    // Synthetic 14-player squad:
    // - Weak GK/CB passing & slow CBs (Pac/Acc = 9)
    // - Strong aerial target ST (Jum/Str/Hea = 17, Pac/Acc = 10) + fast runner ST (Pac/Acc = 16, Jum/Str/Hea = 8)
    // - Ball-playing DM (Pas/Vis/Dec/Fir/Tec = 16) + destroyer DM (Tck/Pos/Ant/Cnt = 15)
    let squad = vec![
        mk_player(
            "gk1",
            "Keeper One",
            &["GK"],
            &[
                (Attr::Ref, 14.0),
                (Attr::Han, 14.0),
                (Attr::Ovo, 13.0),
                (Attr::Pas, 6.0),
                (Attr::Fir, 6.0),
                (Attr::Cmp, 7.0),
                (Attr::Kic, 7.0),
            ],
            11.0,
        ),
        mk_player(
            "dl1",
            "Left Back",
            &["D_LR:L"],
            &[
                (Attr::Tck, 13.0),
                (Attr::Mar, 13.0),
                (Attr::Cro, 15.0),
                (Attr::Pac, 13.0),
                (Attr::Acc, 13.0),
            ],
            12.0,
        ),
        mk_player(
            "dc1",
            "Slow CB 1",
            &["DC"],
            &[
                (Attr::Tck, 14.0),
                (Attr::Mar, 14.0),
                (Attr::Hea, 15.0),
                (Attr::Jum, 15.0),
                (Attr::Str, 15.0),
                (Attr::Pac, 9.0),
                (Attr::Acc, 9.0),
                (Attr::Pas, 7.0),
                (Attr::Fir, 7.0),
                (Attr::Cmp, 8.0),
            ],
            11.0,
        ),
        mk_player(
            "dc2",
            "Slow CB 2",
            &["DC"],
            &[
                (Attr::Tck, 14.0),
                (Attr::Mar, 14.0),
                (Attr::Hea, 14.0),
                (Attr::Jum, 15.0),
                (Attr::Str, 14.0),
                (Attr::Pac, 9.0),
                (Attr::Acc, 9.0),
                (Attr::Pas, 7.0),
                (Attr::Fir, 7.0),
                (Attr::Cmp, 8.0),
            ],
            11.0,
        ),
        mk_player(
            "dr1",
            "Right Back",
            &["D_LR:R"],
            &[
                (Attr::Tck, 13.0),
                (Attr::Mar, 13.0),
                (Attr::Cro, 15.0),
                (Attr::Pac, 13.0),
                (Attr::Acc, 13.0),
            ],
            12.0,
        ),
        mk_player(
            "dm1",
            "Destroyer DM",
            &["DM", "MC"],
            &[
                (Attr::Tck, 15.0),
                (Attr::Pos, 15.0),
                (Attr::Ant, 15.0),
                (Attr::Cnt, 15.0),
                (Attr::Tea, 14.0),
                (Attr::Pas, 10.0),
                (Attr::Vis, 9.0),
            ],
            12.0,
        ),
        mk_player(
            "dm2",
            "Playmaker DM",
            &["DM", "MC"],
            &[
                (Attr::Pas, 16.0),
                (Attr::Vis, 16.0),
                (Attr::Dec, 15.0),
                (Attr::Fir, 15.0),
                (Attr::Tec, 15.0),
                (Attr::Cmp, 15.0),
                (Attr::Tea, 14.0),
            ],
            12.0,
        ),
        mk_player(
            "ml1",
            "Left Wing",
            &["M_LR:L", "AM_LR:L"],
            &[
                (Attr::Cro, 15.0),
                (Attr::Dri, 14.0),
                (Attr::Pac, 14.0),
                (Attr::Acc, 14.0),
                (Attr::Vis, 14.0),
                (Attr::Pas, 13.0),
            ],
            12.0,
        ),
        mk_player(
            "mr1",
            "Right Wing",
            &["M_LR:R", "AM_LR:R"],
            &[
                (Attr::Cro, 15.0),
                (Attr::Dri, 14.0),
                (Attr::Pac, 14.0),
                (Attr::Acc, 14.0),
                (Attr::Vis, 14.0),
                (Attr::Pas, 13.0),
            ],
            12.0,
        ),
        mk_player(
            "st_air",
            "Target Man",
            &["ST"],
            &[
                (Attr::Jum, 17.0),
                (Attr::Str, 17.0),
                (Attr::Hea, 17.0),
                (Attr::Fin, 14.0),
                (Attr::Bra, 15.0),
                (Attr::Agg, 14.0),
                (Attr::Bal, 15.0),
                (Attr::Pac, 10.0),
                (Attr::Acc, 10.0),
                (Attr::Otb, 12.0),
            ],
            11.0,
        ),
        mk_player(
            "st_run",
            "Pace Runner",
            &["ST"],
            &[
                (Attr::Pac, 16.0),
                (Attr::Acc, 16.0),
                (Attr::Otb, 15.0),
                (Attr::Fin, 14.0),
                (Attr::Dri, 14.0),
                (Attr::Ant, 14.0),
                (Attr::Jum, 8.0),
                (Attr::Str, 8.0),
                (Attr::Hea, 8.0),
            ],
            11.0,
        ),
        mk_player("sub1", "Bench CB", &["DC"], &[(Attr::Pac, 9.0), (Attr::Acc, 9.0)], 9.0),
        mk_player("sub2", "Bench CM", &["MC"], &[], 9.0),
        mk_player("sub3", "Bench ST", &["ST"], &[], 9.0),
    ];

    let cfg = GeneratorConfig {
        expect: Expectation::Mid,
        ..GeneratorConfig::default()
    };
    let res = generate_tactic(&squad, &cfg, Lang::En, |_| {}).expect("generated tactic");
    let main = &res.main;
    let t = &main.tactic;

    // 1. 0 Crit audit findings & 0 Coherence audit warnings
    let crits: Vec<_> = main
        .audit
        .findings
        .iter()
        .filter(|f| f.sev == Severity::Crit)
        .collect();
    assert!(crits.is_empty(), "unexpected Crit findings: {crits:?}");

    let coh_warns: Vec<_> = main
        .audit
        .findings
        .iter()
        .filter(|f| f.cat == AuditCat::Coherence && f.sev <= Severity::Warn)
        .collect();
    assert!(coh_warns.is_empty(), "unexpected Coherence warnings: {coh_warns:?}");

    // 2. 0 pi_violations and PI caps respected
    assert!(pi_violations(t).is_empty(), "PI violations: {:?}", pi_violations(t));
    let total_pis: usize = t.slots.iter().map(|s| s.pis.len()).sum();
    assert!(total_pis <= 6, "too many PIs: {total_pis}");
    assert!(t.slots.iter().all(|s| s.pis.len() <= 2));

    // 3. dline <= 2 (respects slow CBs)
    let dline = ti_val(t, "dline");
    assert!(dline <= 2, "expected dline <= 2 for slow CBs, got {dline}");

    // 4. Non-inverted target-man vs runner assignment (when two STs are used)
    let st_assigned: Vec<_> = t
        .slots
        .iter()
        .filter_map(|s| {
            let a = slot_info(&t.ip_form, &s.ip_code)?;
            (a.group == PosGroup::St).then_some((s.pid.as_deref()?, role_by_id(&s.ip)?))
        })
        .collect();
    if st_assigned.len() >= 2 {
        for (pid, r) in &st_assigned {
            if *pid == "st_run" {
                assert!(
                    !r.has_tag(RoleTag::Air),
                    "pace runner should not get Air role: {}",
                    r.id
                );
            }
            if *pid == "st_air" && st_assigned.iter().any(|(_, rr)| rr.has_tag(RoleTag::Run)) {
                assert!(
                    !r.has_tag(RoleTag::Run) || r.has_tag(RoleTag::Air) || r.has_tag(RoleTag::Drop),
                    "target man got pure runner role {} while paired with pace runner",
                    r.id
                );
            }
        }
    }

    // 5. Non-redundant central midfield roles
    let dms: Vec<_> = t
        .slots
        .iter()
        .filter_map(|s| {
            let a = slot_info(&t.ip_form, &s.ip_code)?;
            (a.group == PosGroup::Dm).then_some(role_by_id(&s.ip)?)
        })
        .collect();
    let mcs: Vec<_> = t
        .slots
        .iter()
        .filter_map(|s| {
            let a = slot_info(&t.ip_form, &s.ip_code)?;
            (a.group == PosGroup::Mc).then_some(role_by_id(&s.ip)?)
        })
        .collect();
    if dms.len() >= 2 {
        assert!(
            dms.iter()
                .any(|r| r.has_tag(RoleTag::Cr) || r.has_tag(RoleTag::Link) || r.has_tag(RoleTag::Adv)),
            "redundant DM pair without progression: {:?}",
            dms.iter().map(|r| r.id).collect::<Vec<_>>()
        );
    } else if dms.is_empty() && mcs.len() >= 2 {
        assert!(
            mcs.iter()
                .any(|r| r.has_tag(RoleTag::Cr) || r.has_tag(RoleTag::Link) || r.has_tag(RoleTag::Adv)),
            "redundant MC pair without progression: {:?}",
            mcs.iter().map(|r| r.id).collect::<Vec<_>>()
        );
    }
}

#[test]
fn tactic_change_note_scales_with_changed_familiarity_areas() {
    let current = new_tactic("4-3-3 DM Wide", "4-1-4-1 DM Wide", Lang::En);
    assert_eq!(tactic_change_note(&current, &current, Lang::En), None);

    let flipped_trap = (ti_val(&current, "press_trap") + 1) % 2;
    let warns = |new: &Tactic| {
        tactic_change_note(&current, new, Lang::En)
            .unwrap()
            .contains("~10")
    };

    let mut close = current.clone();
    close.ti.insert("press_trap".into(), flipped_trap);
    assert_eq!(changed_familiarity_areas(&current, &close), 1);
    assert!(!warns(&close));

    let mut deeper_line = current.clone();
    deeper_line
        .ti
        .insert("dline".into(), (ti_val(&current, "dline") + 1) % 5);
    assert_eq!(
        changed_familiarity_areas(&current, &deeper_line),
        0,
        "the defensive line is not part of Line of Engagement training"
    );

    let mut new_shapes = new_tactic("4-2-3-1 DM Wide", "4-4-2", Lang::En);
    new_shapes.ti = current.ti.clone();
    assert_eq!(changed_familiarity_areas(&current, &new_shapes), 2);
    assert!(
        warns(&new_shapes),
        "shapes are the slowest areas to relearn"
    );
}

#[test]
fn filter_generator_squad_excludes_only_players_away_from_club() {
    let mk = |id: &str, club: &str, loan: bool, from: Option<&str>| {
        let mut p = mk_player(id, id, &["MC"], &[], 12.0);
        p.club = Some(club.into());
        p.loan = Some(loan);
        p.loan_from = from.map(str::to_string);
        p
    };
    let squad = vec![
        mk("own1", "My FC", false, None),
        mk("own2", "My FC", false, None),
        mk("own3", "My FC", false, None),
        mk("loan_in", "My FC", true, Some("Parent FC")),
        mk("loan_out", "Other FC", true, Some("My FC")),
        mk("stray", "Third FC", false, None),
    ];

    // Keeps own players AND players loaned IN; excludes loaned-out & foreign-club rows.
    let (kept, excluded) = filter_generator_squad(&squad, Some("My FC"));
    let ids: Vec<&str> = kept.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["own1", "own2", "own3", "loan_in"]);
    assert_eq!(excluded, 2);

    // Short-name mismatch (e.g. FM bridge vs full save name) falls back to majority club:
    // still keeps loaned-in and excludes loaned-out / foreign rows without wiping the squad.
    let (kept, excluded) = filter_generator_squad(&squad, Some("My Short Name"));
    let ids: Vec<&str> = kept.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["own1", "own2", "own3", "loan_in"]);
    assert_eq!(excluded, 2);
}

#[test]
fn filter_generator_pool_respects_reserves_and_excluded_injuries() {
    let mk = |id: &str, slot: Option<u8>| {
        let mut p = mk_player(id, id, &["MC"], &[], 12.0);
        p.club = Some("My FC".into());
        p.team_slot = slot;
        p
    };
    let mut squad: Vec<Player> = (0..12).map(|i| mk(&format!("ft{i}"), Some(0))).collect();
    squad.push(mk("b1", Some(1)));
    squad.push(mk("u19", Some(2)));
    let mut loaned = mk("loan_out", Some(0));
    loaned.club = Some("Other FC".into());
    squad.push(loaned);

    let cfg = GeneratorConfig {
        exclude: vec!["ft0".into()],
        include_reserves: false,
        ..GeneratorConfig::default()
    };
    let filtered = filter_generator_pool(&squad, Some("My FC"), &cfg);
    assert_eq!(filtered.excluded_away, 1);
    assert_eq!(filtered.excluded_manual, 1);
    assert_eq!(filtered.excluded_reserves, 2);
    assert_eq!(filtered.eligible.len(), 11);
    assert!(filtered.eligible.iter().all(|p| p.team_slot == Some(0) && p.id != "ft0"));

    // Including reserves keeps b1 and u19 eligible.
    let cfg_res = GeneratorConfig {
        exclude: vec!["ft0".into()],
        include_reserves: true,
        ..GeneratorConfig::default()
    };
    let filtered_res = filter_generator_pool(&squad, Some("My FC"), &cfg_res);
    assert_eq!(filtered_res.excluded_reserves, 0);
    assert_eq!(filtered_res.eligible.len(), 13);

    // If excluding players drops the first team below 11, reserves fill in automatically.
    let cfg_short = GeneratorConfig {
        exclude: vec!["ft0".into(), "ft1".into()],
        include_reserves: false,
        ..GeneratorConfig::default()
    };
    let filtered_short = filter_generator_pool(&squad, Some("My FC"), &cfg_short);
    assert_eq!(filtered_short.excluded_reserves, 0);
    assert_eq!(filtered_short.eligible.len(), 12);
}

#[test]
fn improve_does_not_bench_clearly_stronger_starter_for_synergy() {
    let squad = vec![
        mk_player("gk", "Keeper", &["GK"], &[(Attr::Ref, 15.0), (Attr::Han, 14.0), (Attr::Ovo, 14.0)], 12.0),
        mk_player("dl", "Left Back", &["D_LR", "D_LR:L"], &[(Attr::Cro, 16.0), (Attr::Tck, 14.0), (Attr::Pac, 14.0)], 13.0),
        mk_player("dc1", "CB 1", &["DC"], &[(Attr::Tck, 14.0), (Attr::Mar, 14.0), (Attr::Hea, 14.0), (Attr::Jum, 14.0)], 13.0),
        mk_player("dc2", "CB 2", &["DC"], &[(Attr::Tck, 14.0), (Attr::Mar, 14.0), (Attr::Hea, 14.0), (Attr::Jum, 14.0)], 13.0),
        mk_player("dr", "Right Back", &["D_LR", "D_LR:R"], &[(Attr::Cro, 16.0), (Attr::Tck, 14.0), (Attr::Pac, 14.0)], 13.0),
        mk_player("dm", "Anchor", &["DM", "MC"], &[(Attr::Tck, 14.0), (Attr::Pos, 14.0), (Attr::Pas, 14.0)], 13.0),
        mk_player("mc1", "Playmaker", &["MC", "DM"], &[(Attr::Pas, 16.0), (Attr::Vis, 16.0), (Attr::Tec, 15.0)], 13.0),
        mk_player("mc2", "Box to Box", &["MC"], &[(Attr::Sta, 15.0), (Attr::Wor, 15.0), (Attr::Pas, 14.0)], 13.0),
        mk_player("aml", "Left Wing", &["AM_LR", "AM_LR:L"], &[(Attr::Cro, 17.0), (Attr::Dri, 15.0), (Attr::Pac, 15.0)], 13.0),
        mk_player("amr", "Right Wing", &["AM_LR", "AM_LR:R"], &[(Attr::Cro, 17.0), (Attr::Dri, 15.0), (Attr::Pac, 15.0)], 13.0),
        mk_player(
            "st_star",
            "Star Striker",
            &["ST"],
            &[
                (Attr::Fin, 17.0),
                (Attr::Cmp, 17.0),
                (Attr::Otb, 17.0),
                (Attr::Ant, 17.0),
                (Attr::Dri, 16.0),
                (Attr::Fir, 16.0),
                (Attr::Tec, 16.0),
                (Attr::Pac, 16.0),
                (Attr::Acc, 16.0),
                (Attr::Hea, 10.0),
                (Attr::Jum, 10.0),
                (Attr::Str, 10.0),
            ],
            14.0,
        ),
        mk_player(
            "st_weak_air",
            "Weak Aerial Sub",
            &["ST"],
            &[
                (Attr::Hea, 19.0),
                (Attr::Jum, 19.0),
                (Attr::Str, 18.0),
                (Attr::Bra, 18.0),
                (Attr::Fin, 9.0),
                (Attr::Cmp, 8.0),
                (Attr::Otb, 9.0),
                (Attr::Fir, 8.0),
                (Attr::Tec, 8.0),
                (Attr::Pac, 9.0),
                (Attr::Acc, 9.0),
            ],
            8.0,
        ),
    ];

    let res = generate_tactic(
        &squad,
        &GeneratorConfig {
            expect: Expectation::Title,
            ..GeneratorConfig::default()
        },
        Lang::En,
        |_| {},
    )
    .expect("generated");
    let xi: Vec<&str> = res
        .main
        .tactic
        .slots
        .iter()
        .filter_map(|s| s.pid.as_deref())
        .collect();
    assert!(
        xi.contains(&"st_star"),
        "expected clearly stronger striker st_star in XI, got {xi:?}"
    );
}
