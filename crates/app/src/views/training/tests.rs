    use super::{
        derive_season_end_date, next_editable_week, parse_season_month_end_ymd,
        step_template_for_mode, individual_scope, TacticKey, TrainingViewState,
    };
    use crate::state::{blank_tactic, AppState, NavSection};
    use crate::ArchitectApp;
    use gpui_kit::{AppContext, TestAppContext, WindowBounds, WindowOptions};
    use ta_backend::StateStore;
    use ta_core::data::TEMPLATES;
    use ta_core::engine::audit::audit_tactic;
    use ta_core::engine::hungarian::{auto_pick_xi, tactic_from_template};
    use ta_core::engine::parsers::parse_squad;
    use ta_core::planning::optimize_training;
    use ta_core::types::{
        BridgeCalendarDay, BridgeCalendarSlot, BridgeCoachAssignments, BridgeCoachCategory,
        BridgeCoachEntry, BridgeFmSchedule, BridgeSeasonFixture, BridgeSeasonScan,
        BridgeTrainingApplySummary, CoachAssignmentPlan, CoachCategoryChange, Lang, ScheduleMode,
        ScheduleTemplateSource, TrainingScheduleTemplate,
    };

    #[test]
    fn next_editable_week_skips_locked_prefix_and_caps_at_seven_days() {
        let mk_day = |date: &str, can_edit: bool| BridgeCalendarDay {
            date: date.into(),
            day_name: date.into(),
            is_match_day: false,
            slots: vec![BridgeCalendarSlot {
                slot_idx: 0,
                can_edit,
                session_id: 300,
                session_name: "Rest".into(),
                category_id: 3,
            }],
        };

        let days: Vec<BridgeCalendarDay> = (0..10)
            .map(|i| mk_day(&format!("2027-01-{:02}", i + 1), i >= 2))
            .collect();
        let slice = next_editable_week(&days);
        assert_eq!(slice.len(), 7);
        assert_eq!(slice[0].date, "2027-01-03");
        assert_eq!(slice[6].date, "2027-01-09");
        assert!(next_editable_week(&[]).is_empty());
    }

    #[test]
    fn live_te_only_drives_the_tactic_it_was_read_for() {
        let mut tactic = ta_core::types::Tactic::default();
        let ui = TrainingViewState {
            live_te: Some((TacticKey::of(&tactic), Default::default())),
            ..Default::default()
        };
        assert!(ui.live_te_for(&tactic).is_some());
        tactic.ti.insert("tempo".into(), 3);
        assert!(ui.live_te_for(&tactic).is_none());
    }

    #[test]
    fn individual_scope_filters_xi_full_squad_and_focus_changes() {
        let csv = include_str!("../../../../../tests/fixtures/fmsave_players.csv");
        let squad = parse_squad(csv, Lang::En).players;
        let mut tactic = tactic_from_template(&TEMPLATES[0]);
        auto_pick_xi(&mut tactic, &squad, ta_core::types::FitMode::Pure);
        let audit = audit_tactic(&tactic, &squad, ta_core::types::FitMode::Pure, Lang::En);
        let plan = optimize_training(
            &tactic,
            &squad,
            &audit,
            ScheduleMode::OneMatch,
            ta_core::types::FitMode::Pure,
            None,
            Lang::En,
        );

        let unread = std::collections::HashMap::new();
        let xi = individual_scope(&plan, false, false, &unread).visible;
        let all = individual_scope(&plan, true, false, &unread).visible;

        // Changes only: followed training and an unread player drop out, an outdated role stays.
        let live = |focus_id, oop_id| ta_core::types::LivePlayerTraining {
            focus_id,
            oop_id: Some(oop_id),
            complaints: None,
        };
        let live = std::collections::HashMap::from([
            (xi[0].player_id.clone(), live(xi[0].focus_id, xi[0].oop_training_id)),
            (xi[1].player_id.clone(), live(xi[1].focus_id, 50)),
        ]);
        let changed = individual_scope(&plan, true, true, &live);
        assert_eq!(changed.to_change, 1);
        assert_eq!(changed.visible.len(), 1);
        assert_eq!(changed.visible[0].player_id, xi[1].player_id);
        // Unread players are never reported as following the plan.
        assert_eq!(changed.unread, all.len() - 2);
        assert_eq!(xi.len(), 11);
        assert!(xi.iter().all(|r| r.is_starter));
        assert_eq!(all.len(), squad.len());
    }

    #[test]
    fn season_month_end_and_cycle_helpers_behave_cleanly() {
        assert_eq!(
            parse_season_month_end_ymd("May 2027").as_deref(),
            Some("2027-05-31")
        );
        assert_eq!(
            parse_season_month_end_ymd("Fevereiro 2028").as_deref(),
            Some("2028-02-29")
        );
        assert_eq!(
            parse_season_month_end_ymd("Fevereiro 2027").as_deref(),
            Some("2027-02-28")
        );

        let scan = BridgeSeasonScan {
            current_date: "2026-07-10".into(),
            season_months: vec!["July 2026".into(), "May 2027".into()],
            fixtures: vec![BridgeSeasonFixture {
                date: "2027-06-05".into(),
                comp_id: 1,
                comp_name: "Cup Final".into(),
                is_friendly: false,
                home_team_id: 10,
                away_team_id: 20,
            }],
            is_complete: true,
        };
        assert_eq!(derive_season_end_date(&scan), "2027-06-05");

        let tpls = vec![
            TrainingScheduleTemplate {
                id: "fm:builtin:1".into(),
                name: "Builtin 1M".into(),
                category: "General".into(),
                source: ScheduleTemplateSource::FmBuiltin,
                fm_schedule: None,
                grid: None,
                recommended_mode: Some(ScheduleMode::OneMatch),
            },
            TrainingScheduleTemplate {
                id: "fm:custom:2".into(),
                name: "Custom 1M".into(),
                category: "Custom".into(),
                source: ScheduleTemplateSource::FmCustom,
                fm_schedule: None,
                grid: None,
                recommended_mode: Some(ScheduleMode::OneMatch),
            },
            TrainingScheduleTemplate {
                id: "preset:meta_1match".into(),
                name: "Meta 1 Match".into(),
                category: "App Meta".into(),
                source: ScheduleTemplateSource::AppPreset,
                fm_schedule: None,
                grid: Some([[300; 3]; 7]),
                recommended_mode: Some(ScheduleMode::OneMatch),
            },
        ];
        // Custom matching mode comes first in cycle order; stepping forward & back wraps cleanly.
        assert_eq!(
            step_template_for_mode(&tpls, "fm:custom:2", ScheduleMode::OneMatch, true).as_deref(),
            Some("fm:builtin:1")
        );
        assert_eq!(
            step_template_for_mode(&tpls, "fm:custom:2", ScheduleMode::OneMatch, false).as_deref(),
            Some("preset:meta_1match")
        );
    }

    #[gpui_kit::test]
    fn training_screen_renders_at_1000x680_all_modes_and_states(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let dir = std::env::temp_dir().join(format!("ta-app-training-{}", std::process::id()));
        let csv = include_str!("../../../../../tests/fixtures/fmsave_players.csv");
        let squad = parse_squad(csv, Lang::En).players;

        for lang in [Lang::En, Lang::Pt] {
            let mut state = AppState::load_from(StateStore::new(dir.join("state.json")));
            state.lang = lang;
            state.squad = squad.clone();
            state.tactic = blank_tactic(lang);
            auto_pick_xi(&mut state.tactic, &state.squad, ta_core::types::FitMode::Pure);

            let (handle, app) = cx.update(|cx| {
                gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(gpui_kit::Bounds::centered(
                            None,
                            gpui_kit::size(gpui_kit::px(1000.0), gpui_kit::px(680.0)),
                            cx,
                        ))),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| cx.new(|cx| ArchitectApp::with_state(state, window, cx)),
                )
                .expect("open 1000x680 training window")
            });

            for (idx, mode) in [
                ScheduleMode::PreSeason,
                ScheduleMode::OneMatch,
                ScheduleMode::TwoMatches,
                ScheduleMode::NoMatch,
            ]
            .into_iter()
            .enumerate()
            {
                cx.update_window(handle, |_, window, cx| {
                    app.update(cx, |app, _| {
                        app.section = NavSection::Training;
                        app.training_ui.mode = mode;
                        app.training_ui.full_squad = idx % 2 == 1;
                        app.state.training_fm_schedules = vec![
                            BridgeFmSchedule {
                                uid: 901,
                                name: "Custom Gegenpress".into(),
                                category: "Custom".into(),
                                is_custom: true,
                                builtin_cat_id: 7,
                                match_variant: 1,
                                sub_variant: 0,
                                description: None,
                            },
                            BridgeFmSchedule {
                                uid: 101,
                                name: "Attacking (1 Match)".into(),
                                category: "Attacking".into(),
                                is_custom: false,
                                builtin_cat_id: 1,
                                match_variant: 1,
                                sub_variant: 0,
                                description: None,
                            },
                        ];
                        app.state.imported_schedules = vec![TrainingScheduleTemplate {
                            id: "json:imported-wk".into(),
                            name: "Imported JSON Week".into(),
                            category: "Imported".into(),
                            source: ScheduleTemplateSource::ImportedJson,
                            fm_schedule: None,
                            grid: Some([[300; 3]; 7]),
                            recommended_mode: Some(ScheduleMode::NoMatch),
                        }];
                        app.state.season_schedule_rules.clear_all_week_overrides();
                        if idx % 2 == 0 {
                            app.state
                                .season_schedule_rules
                                .set_week_override("2026-07-13".into(), "json:imported-wk".into());
                        }
                        app.state.training_season_scan = if idx % 2 == 0 {
                            Some(BridgeSeasonScan {
                                current_date: "2026-07-13".into(),
                                season_months: vec!["July 2026".into(), "August 2026".into()],
                                fixtures: vec![
                                    BridgeSeasonFixture {
                                        date: "2026-07-18".into(),
                                        comp_id: 1,
                                        comp_name: "Friendly".into(),
                                        is_friendly: true,
                                        home_team_id: 10,
                                        away_team_id: 20,
                                    },
                                    BridgeSeasonFixture {
                                        date: "2026-08-08".into(),
                                        comp_id: 2,
                                        comp_name: "Premier League".into(),
                                        is_friendly: false,
                                        home_team_id: 10,
                                        away_team_id: 30,
                                    },
                                ],
                                is_complete: idx == 0,
                            })
                        } else {
                            None
                        };
                        app.state.training_season_status = Some(
                            "Loaded 1 custom + 1 built-in FM schedules · 2 season fixtures".into(),
                        );
                        app.training_ui.last_result = Some(BridgeTrainingApplySummary {
                            section: "Training".into(),
                            applied: 5,
                            skipped: 1,
                            failed: if idx == 2 { 1 } else { 0 },
                            notes: vec![
                                "Rest: 5 applied".into(),
                                "Calendar: open Training › Calendar in FM27".into(),
                            ],
                        });
                        app.training_ui.live_coaches = Some(BridgeCoachAssignments {
                            coaches: vec![BridgeCoachEntry {
                                person_id: 1,
                                internal_id: 10,
                                name: "Coach Test".into(),
                                categories: vec![BridgeCoachCategory {
                                    cat_id: 0,
                                    can_assign: true,
                                    is_assigned: true,
                                    stars: 16,
                                }],
                            }],
                            workloads: vec![(0, 2)],
                            best_stars: vec![(0, 16)],
                        });
                        app.training_ui.coach_plan = Some(CoachAssignmentPlan {
                            changes: vec![CoachCategoryChange {
                                coach_internal_id: 10,
                                coach_name: "Coach Test".into(),
                                cat_id: 1,
                                assign: true,
                            }],
                            covered_categories: 9,
                            total_categories: 9,
                            notes: vec!["Covered categories: 9/9".into()],
                        });
                    });
                    window.draw(cx).clear(cx);
                })
                .unwrap_or_else(|e| panic!("{lang:?} {mode:?}: {e}"));
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn done_guard_sets_flag_on_early_error_and_panic() {
        use crate::views::bridge_runner::DoneGuard;
        use std::sync::{atomic::{AtomicBool, Ordering}, Arc};
        let done_err = Arc::new(AtomicBool::new(false));
        let res: Result<(), &str> = (|| {
            let _guard = DoneGuard(done_err.clone());
            Err("loader not active")?;
            Ok(())
        })();
        assert!(res.is_err());
        assert!(
            done_err.load(Ordering::Acquire),
            "DoneGuard must flag completion even when `?` returns Err early"
        );

        let done_panic = Arc::new(AtomicBool::new(false));
        let flag = done_panic.clone();
        let caught = std::panic::catch_unwind(move || {
            let _guard = DoneGuard(flag);
            panic!("simulated bridge panic");
        });
        assert!(caught.is_err());
        assert!(
            done_panic.load(Ordering::Acquire),
            "DoneGuard must flag completion even on unwind"
        );
    }
