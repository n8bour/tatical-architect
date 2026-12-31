use super::*;
use crate::state::{non_empty, BackendBridgeTransport, ToastKind};
use crate::views::fm_bridge_ui::spawn_refresh_bridge_status;
use crate::ArchitectApp;

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::Duration;
use ta_backend::os::{pick_open_file, pick_save_file};
use ta_core::data::l;
use ta_core::engine::audit::audit_tactic;
use ta_core::planning::training::{
    export_schedule_templates_json, heed_feedback, parse_schedule_templates_json,
};
use ta_core::live::fmbridge::{player_person_id, FmbClient};
use ta_core::planning::{
    build_calendar_week_edits, build_mentoring, optimize_coach_assignments, optimize_training,
};
use ta_core::types::{
    BridgeContext, BridgeError,
    BridgeTrainingApplySummary, IndividualTrainingRec, Lang, LiveTraining, OptimizedTrainingPlan, Player,
    RestConditionRule, SeasonWeekPlan, TrainingScheduleTemplate,
};


pub(super) fn spawn_training_job<T, F, D>(
    app: &mut ArchitectApp,
    busy_pt: &'static str,
    busy_en: &'static str,
    job: F,
    on_done: D,
    cx: &mut Context<ArchitectApp>,
) where
    T: Send + 'static,
    F: FnOnce(Lang) -> Result<T, BridgeError> + Send + 'static,
    D: FnOnce(&mut ArchitectApp, T, &mut Context<ArchitectApp>) + 'static,
{
    if app.training_ui.bridge_running || app.state.training_season_busy {
        return;
    }
    let lang = app.state.lang;
    app.training_ui.bridge_running = true;
    app.state.set_busy(l(lang, busy_pt, busy_en), None);
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move { job(lang) })
            .await;
        let _ = this.update(cx, |this, cx| {
            this.training_ui.bridge_running = false;
            this.state.clear_busy();
            match res {
                Ok(val) => on_done(this, val, cx),
                Err(err) => this.state.set_toast(err.to_string(), ToastKind::Error),
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}

pub(super) fn finish_apply_summary(
    app: &mut ArchitectApp,
    summary: BridgeTrainingApplySummary,
    lang: Lang,
) {
    let kind = if summary.failed > 0 && summary.applied == 0 {
        ToastKind::Error
    } else if summary.failed > 0 || (summary.applied == 0 && summary.skipped > 0) {
        ToastKind::Warn
    } else {
        ToastKind::Success
    };
    let mut msg = format!(
        "{}: {} {}, {} {}, {} {}",
        summary.section,
        summary.applied,
        l(lang, "aplicadas", "applied"),
        summary.skipped,
        l(lang, "ignoradas", "skipped"),
        summary.failed,
        l(lang, "falhadas", "failed"),
    );
    if summary.applied == 0 && summary.skipped > 0 {
        if let Some(note) = summary.notes.first() {
            msg.push_str(&format!(" — {note}"));
        }
    }
    app.training_ui.last_result = Some(summary);
    app.state.set_toast(msg, kind);
}

/// Applies `recs` and returns what FM held just before and after. Complaints FM shows before the
/// change belong to the old training, so both reads must reach `take_live_training` in order.
fn apply_individual<T: ta_core::types::BridgeTransport>(
    client: &mut FmbClient<T>,
    recs: &[IndividualTrainingRec],
    squad: &[Player],
    lang: Lang,
) -> Result<(BridgeTrainingApplySummary, Vec<LiveTraining>), BridgeError> {
    let before = client.read_player_training(squad)?;
    let mut summary = client.apply_individual_training(recs, squad, |_| {})?;
    let after = read_back_focuses(client, squad, &mut summary, lang);
    Ok((summary, std::iter::once(before).chain(after).collect()))
}

/// Re-reads individual training after an apply. A failed read is reported in `summary`.
fn read_back_focuses<T: ta_core::types::BridgeTransport>(
    client: &mut FmbClient<T>,
    squad: &[Player],
    summary: &mut BridgeTrainingApplySummary,
    lang: Lang,
) -> Option<LiveTraining> {
    match client.read_player_training(squad) {
        Ok(live) => Some(live),
        Err(err) => {
            summary.failed += 1;
            summary.notes.push(format!(
                "{}: {err}",
                l(lang, "Focos não confirmados no FM", "Focuses not confirmed in FM")
            ));
            None
        }
    }
}

pub(super) fn merge_summary(
    total: &mut BridgeTrainingApplySummary,
    label: &str,
    res: Result<BridgeTrainingApplySummary, BridgeError>,
    lang: Lang,
) {
    match res {
        Ok(s) => {
            total.applied += s.applied;
            total.skipped += s.skipped;
            total.failed += s.failed;
            total.notes.push(format!(
                "{label}: {} {}, {} {}",
                s.applied,
                l(lang, "aplic.", "applied"),
                s.skipped,
                l(lang, "ignor.", "skipped")
            ));
        }
        Err(err) => {
            total.failed += 1;
            total.notes.push(format!("{label}: {err}"));
        }
    }
}





pub(super) fn spawn_scan_season_schedules(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    if app.training_ui.bridge_running || app.state.training_season_busy {
        return;
    }
    let lang = app.state.lang;
    app.training_ui.bridge_running = true;
    app.state.training_season_busy = true;
    app.state.set_busy(
        l(
            lang,
            "A ler horários e jogos da época no FM27…",
            "Scanning FM27 schedules and season fixtures…",
        ),
        None,
    );
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move {
                let mut client = BackendBridgeTransport::client(lang);
                let c = client.context()?;
                let schedules = client.read_fm_schedules(c)?;
                let scan = client.read_season_fixtures(c)?;
                Ok::<_, BridgeError>((schedules, scan))
            })
            .await;

        let _ = this.update(cx, |this, cx| {
            this.training_ui.bridge_running = false;
            this.state.training_season_busy = false;
            this.state.clear_busy();
            let lang = this.state.lang;
            match res {
                Ok((schedules, scan)) => {
                    let custom_cnt = schedules.iter().filter(|s| s.is_custom).count();
                    let builtin_cnt = schedules.len().saturating_sub(custom_cnt);
                    let fix_cnt = scan.fixtures.len();
                    let is_complete = scan.is_complete;
                    let mut status = match lang {
                        Lang::Pt => format!(
                            "Carregados {custom_cnt} personalizados + {builtin_cnt} predefinidos do FM · {fix_cnt} jogos da época"
                        ),
                        Lang::En => format!(
                            "Loaded {custom_cnt} custom + {builtin_cnt} built-in FM schedules · {fix_cnt} season fixtures"
                        ),
                    };
                    if !is_complete {
                        status.push_str(l(
                            lang,
                            " · Abra Calendário/Jogos no FM27 uma vez e volte a analisar para a época completa",
                            " · Open Schedule/Fixtures in FM27 once and rescan for full season",
                        ));
                    }
                    this.state.training_fm_schedules = schedules;
                    promote_default_rules_to_fm_schedules(
                        &mut this.state.season_schedule_rules,
                        &this.state.training_fm_schedules,
                    );
                    this.state.persist();
                    this.training_ui.season_status_is_err = false;
                    this.state.training_season_scan = Some(scan);
                    this.state.training_season_status = Some(status.clone());
                    this.state.set_toast(
                        status,
                        if is_complete {
                            ToastKind::Success
                        } else {
                            ToastKind::Info
                        },
                    );
                }
                Err(err) => {
                    let msg = err.to_string();
                    this.training_ui.season_status_is_err = true;
                    this.state.training_season_status = Some(msg.clone());
                    this.state.set_toast(msg, ToastKind::Error);
                }
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}

use crate::views::bridge_runner::DoneGuard;

pub(super) fn spawn_apply_season_schedules(
    app: &mut ArchitectApp,
    season_plan: Vec<SeasonWeekPlan>,
    templates: Vec<TrainingScheduleTemplate>,
    cx: &mut Context<ArchitectApp>,
) {
    if app.training_ui.bridge_running
        || app.state.training_season_busy
        || season_plan.is_empty()
    {
        return;
    }
    let lang = app.state.lang;
    let team = app.training_ui.season_team;
    let total_weeks = season_plan.len().max(1);
    app.training_ui.bridge_running = true;
    app.state.training_season_busy = true;
    app.state.set_busy(
        l(
            lang,
            "A aplicar horários da época no FM27…",
            "Applying season schedules in FM27…",
        ),
        Some(0.05),
    );
    app.state.training_season_status = Some(
        l(
            lang,
            "A aplicar horários semana a semana no FM27…",
            "Applying season schedules week by week in FM27…",
        )
        .to_string(),
    );
    cx.notify();

    cx.spawn(async move |this, cx| {
        let progress: Arc<Mutex<Option<(String, usize)>>> = Arc::new(Mutex::new(None));
        let done = Arc::new(AtomicBool::new(false));
        let job = cx.background_executor().spawn({
            let (progress, done) = (progress.clone(), done.clone());
            async move {
                let _done = DoneGuard(done);
                let mut client = BackendBridgeTransport::client(lang);
                let mut step_idx = 0usize;
                client.apply_season_schedules(team, &season_plan, &templates, |msg| {
                    step_idx += 1;
                    if let Ok(mut guard) = progress.lock() {
                        *guard = Some((msg.to_string(), step_idx));
                    }
                })
            }
        });

        while !done.load(Ordering::Acquire) {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let snap = progress.lock().ok().and_then(|g| g.clone());
            if let Some((msg, step_idx)) = snap {
                let pct = (step_idx as f32 / total_weeks as f32).clamp(0.05, 0.98);
                let _ = this.update(cx, |this, cx| {
                    if this.state.training_season_status.as_deref() != Some(msg.as_str()) {
                        this.state.training_season_status = Some(msg.clone());
                        this.state.set_busy(msg, Some(pct));
                        cx.notify();
                    }
                });
            }
        }

        let res = job.await;
        let _ = this.update(cx, |this, cx| {
            this.training_ui.bridge_running = false;
            this.state.training_season_busy = false;
            this.state.clear_busy();
            let lang = this.state.lang;
            match res {
                Ok(summary) => {
                    let err_cnt = summary.errors.len();
                    let status = match lang {
                        Lang::Pt => format!(
                            "Época aplicada: {} semanas confirmadas · {} já certas · {} bloqueadas · {} ignoradas · {} erros",
                            summary.weeks_applied,
                            summary.weeks_unchanged,
                            summary.weeks_locked,
                            summary.weeks_skipped,
                            err_cnt
                        ),
                        Lang::En => format!(
                            "Season apply complete: {} weeks verified · {} already set · {} locked · {} skipped · {} errors",
                            summary.weeks_applied,
                            summary.weeks_unchanged,
                            summary.weeks_locked,
                            summary.weeks_skipped,
                            err_cnt
                        ),
                    };
                    let mut notes = vec![match lang {
                        Lang::Pt => format!(
                            "{} semanas planeadas · {} edições de sessão aplicadas",
                            summary.weeks_planned, summary.slot_edits_applied
                        ),
                        Lang::En => format!(
                            "{} weeks planned · {} slot edits applied",
                            summary.weeks_planned, summary.slot_edits_applied
                        ),
                    }];
                    notes.extend(summary.errors.iter().take(3).cloned());

                    let banner = BridgeTrainingApplySummary {
                        section: l(
                            lang,
                            "Planeamento da Época",
                            "Season Schedule Planner",
                        )
                        .to_string(),
                        applied: summary.weeks_applied,
                        skipped: summary.weeks_skipped,
                        failed: err_cnt,
                        notes,
                    };
                    let kind = if err_cnt > 0 && summary.weeks_applied == 0 {
                        ToastKind::Error
                    } else if err_cnt > 0 {
                        ToastKind::Warn
                    } else {
                        ToastKind::Success
                    };
                    this.training_ui.season_status_is_err = err_cnt > 0;
                    this.training_ui.last_result = Some(banner);
                    this.state.training_season_status = Some(status.clone());
                    this.state.set_toast(status, kind);
                }
                Err(err) => {
                    let msg = err.to_string();
                    this.training_ui.season_status_is_err = true;
                    this.state.training_season_status = Some(msg.clone());
                    this.state.set_toast(msg, ToastKind::Error);
                }
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}



pub(super) fn spawn_apply_single_season_week(
    app: &mut ArchitectApp,
    week: SeasonWeekPlan,
    templates: Vec<TrainingScheduleTemplate>,
    cx: &mut Context<ArchitectApp>,
) {
    if app.training_ui.bridge_running || app.state.training_season_busy {
        return;
    }
    let lang = app.state.lang;
    let team = app.training_ui.season_team;
    let week_start = week.week_start.clone();
    let template_name = week.template_name.clone();
    app.training_ui.bridge_running = true;
    app.state.training_season_busy = true;
    app.state.set_busy(
        match lang {
            Lang::Pt => format!("A aplicar {template_name} na semana {week_start}…"),
            Lang::En => format!("Applying {template_name} to week {week_start}…"),
        },
        Some(0.25),
    );
    app.state.training_season_status = Some(match lang {
        Lang::Pt => format!("A aplicar {template_name} na semana {week_start} no FM27…"),
        Lang::En => format!("Applying {template_name} to week {week_start} in FM27…"),
    });
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move {
                let mut client = BackendBridgeTransport::client(lang);
                client.apply_season_schedules(team, &[week], &templates, |_| {})
            })
            .await;

        let _ = this.update(cx, |this, cx| {
            this.training_ui.bridge_running = false;
            this.state.training_season_busy = false;
            this.state.clear_busy();
            let lang = this.state.lang;
            match res {
                Ok(summary) => {
                    let (status, kind) = if summary.weeks_applied > 0 {
                        let msg = match lang {
                            Lang::Pt => {
                                format!("Aplicado {template_name} na semana {week_start}")
                            }
                            Lang::En => {
                                format!("Applied {template_name} to week {week_start}")
                            }
                        };
                        let kind = if summary.errors.is_empty() {
                            ToastKind::Success
                        } else {
                            ToastKind::Warn
                        };
                        (msg, kind)
                    } else if !summary.errors.is_empty() {
                        (summary.errors[0].clone(), ToastKind::Error)
                    } else if summary.weeks_unchanged > 0 {
                        let msg = match lang {
                            Lang::Pt => format!("A semana {week_start} já tem {template_name}"),
                            Lang::En => format!("Week {week_start} already runs {template_name}"),
                        };
                        (msg, ToastKind::Info)
                    } else if summary.weeks_locked > 0 {
                        let msg = match lang {
                            Lang::Pt => format!(
                                "A semana {week_start} está bloqueada no FM27 (semana passada ou de descanso)"
                            ),
                            Lang::En => format!(
                                "Week {week_start} is locked in FM27 (past or rest week)"
                            ),
                        };
                        (msg, ToastKind::Warn)
                    } else if summary.weeks_skipped > 0 {
                        let msg = match lang {
                            Lang::Pt => format!(
                                "Semana {week_start} ignorada (fora das semanas que o FM27 deixa planear; horários em grelha só chegam às 2 semanas visíveis — escolha um horário FM)"
                            ),
                            Lang::En => format!(
                                "Week {week_start} skipped (outside the weeks FM27 lets you plan; grid schedules only reach the 2 visible weeks — pick an FM schedule)"
                            ),
                        };
                        (msg, ToastKind::Warn)
                    } else {
                        let msg = match lang {
                            Lang::Pt => {
                                format!("Sem alterações aplicadas na semana {week_start}")
                            }
                            Lang::En => {
                                format!("No changes applied for week {week_start}")
                            }
                        };
                        (msg, ToastKind::Info)
                    };
                    this.state.training_season_status = Some(status.clone());
                    this.state.set_toast(status, kind);
                }
                Err(err) => {
                    let msg = err.to_string();
                    this.state.training_season_status = Some(msg.clone());
                    this.state.set_toast(msg, ToastKind::Error);
                }
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}


pub(super) fn spawn_batch_import_fmf_schedules(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    if app.training_ui.bridge_running || app.state.training_season_busy {
        return;
    }
    let lang = app.state.lang;
    let custom_save_dir = non_empty(&app.state.custom_save_dir).map(str::to_string);
    app.training_ui.bridge_running = true;
    app.training_ui.season_status_is_err = false;
    app.state.training_season_busy = true;
    app.state.set_busy(
        l(
            lang,
            "A importar horários .fmf para o FM27…",
            "Importing .fmf schedules into FM27…",
        ),
        Some(0.05),
    );
    app.state.training_season_status = Some(
        l(
            lang,
            "A procurar ficheiros .fmf na pasta schedules/ ou no diálogo de carga do FM27…",
            "Scanning .fmf files from FM27's schedules/ folder or Load dialog…",
        )
        .to_string(),
    );
    cx.notify();

    cx.spawn(async move |this, cx| {
        let progress: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let done = Arc::new(AtomicBool::new(false));
        let job = cx.background_executor().spawn({
            let (progress, done) = (progress.clone(), done.clone());
            async move {
                let _done = DoneGuard(done);
                let disk_files = ta_backend::os::fm_schedules_dir_with(custom_save_dir.as_deref())
                    .and_then(|dir| ta_backend::os::list_fmf_schedule_files(&dir).ok())
                    .unwrap_or_default();
                let mut client = BackendBridgeTransport::client(lang);
                let summary =
                    client.batch_import_fmf_schedules_with_fallback(&disk_files, None, |msg| {
                        if let Ok(mut guard) = progress.lock() {
                            *guard = Some(msg.to_string());
                        }
                    })?;
                let (schedules, scan) = match client.context() {
                    Ok(c) => (
                        client.read_fm_schedules(c).ok(),
                        client.read_season_fixtures(c).ok(),
                    ),
                    Err(_) => (None, None),
                };
                Ok::<_, BridgeError>((summary, schedules, scan))
            }
        });

        while !done.load(Ordering::Acquire) {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let snap = progress.lock().ok().and_then(|g| g.clone());
            if let Some(msg) = snap {
                let pct = parse_progress_fraction(&msg);
                let _ = this.update(cx, |this, cx| {
                    if this.state.training_season_status.as_deref() != Some(msg.as_str()) {
                        this.state.training_season_status = Some(msg.clone());
                        this.state.set_busy(msg, Some(pct));
                        cx.notify();
                    }
                });
            }
        }

        let res = job.await;
        let _ = this.update(cx, |this, cx| {
            this.training_ui.bridge_running = false;
            this.state.training_season_busy = false;
            this.state.clear_busy();
            let lang = this.state.lang;
            match res {
                Ok((summary, schedules, scan)) => {
                    if let Some(scheds) = schedules {
                        this.state.training_fm_schedules = scheds;
                        promote_default_rules_to_fm_schedules(
                            &mut this.state.season_schedule_rules,
                            &this.state.training_fm_schedules,
                        );
                        this.state.persist();
                    }
                    if let Some(s) = scan {
                        if this.state.training_season_scan.is_none() || s.is_complete {
                            this.state.training_season_scan = Some(s);
                        }
                    }
                    let status = match lang {
                        Lang::Pt => format!(
                            "Importação .fmf: {} importados · {} já carregados · {} erros (de {} ficheiros)",
                            summary.imported,
                            summary.skipped_existing,
                            summary.failed,
                            summary.found_files
                        ),
                        Lang::En => format!(
                            ".fmf import: {} imported · {} already loaded · {} errors (from {} files)",
                            summary.imported,
                            summary.skipped_existing,
                            summary.failed,
                            summary.found_files
                        ),
                    };
                    let mut notes = Vec::new();
                    if !summary.imported_names.is_empty() {
                        const SHOWN: usize = 5;
                        let mut preview: Vec<String> =
                            summary.imported_names.iter().take(SHOWN).cloned().collect();
                        if summary.imported_names.len() > SHOWN {
                            preview.push(format!("(+{})", summary.imported_names.len() - SHOWN));
                        }
                        notes.push(format!(
                            "{}: {}",
                            l(lang, "Importados", "Imported"),
                            preview.join(", ")
                        ));
                    }
                    notes.extend(summary.errors.iter().take(3).cloned());

                    let banner = BridgeTrainingApplySummary {
                        section: l(lang, "Importação .fmf", ".fmf Schedule Import").to_string(),
                        applied: summary.imported,
                        skipped: summary.skipped_existing,
                        failed: summary.failed,
                        notes,
                    };
                    let kind = if summary.failed > 0 && summary.imported == 0 {
                        ToastKind::Error
                    } else if summary.failed > 0 {
                        ToastKind::Warn
                    } else {
                        ToastKind::Success
                    };
                    this.training_ui.season_status_is_err = summary.failed > 0 && summary.imported == 0;
                    this.training_ui.last_result = Some(banner);
                    this.state.training_season_status = Some(status.clone());
                    this.state.set_toast(status, kind);
                }
                Err(err) => {
                    let msg = err.to_string();
                    this.training_ui.season_status_is_err = true;
                    this.state.training_season_status = Some(msg.clone());
                    this.state.set_toast(msg, ToastKind::Error);
                }
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}

pub(super) fn import_schedules_from_json(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    let Some(path) = pick_open_file(
        l(
            lang,
            "Importar horários de treino (JSON)",
            "Import training schedules (JSON)",
        ),
        &[("JSON Schedules", &["json"])],
    ) else {
        return;
    };

    match std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|text| parse_schedule_templates_json(&text))
    {
        Ok(parsed) => {
            let count = app.state.merge_imported_schedules(parsed);
            app.state.persist();
            let total = app.state.imported_schedules.len();
            let msg = match lang {
                Lang::Pt => format!(
                    "Importados {count} horários JSON ({total} na biblioteca)."
                ),
                Lang::En => format!(
                    "Imported {count} JSON schedules ({total} in library)."
                ),
            };
            app.state.training_season_status = Some(msg.clone());
            app.state.set_toast(msg, ToastKind::Success);
        }
        Err(err) => {
            let msg = format!(
                "{}: {err}",
                l(lang, "Erro ao importar JSON", "Failed to import JSON")
            );
            app.state.training_season_status = Some(msg.clone());
            app.state.set_toast(msg, ToastKind::Error);
        }
    }
    cx.notify();
}

pub(super) fn export_schedules_to_json(
    app: &mut ArchitectApp,
    plan: &OptimizedTrainingPlan,
    cx: &mut Context<ArchitectApp>,
) {
    let lang = app.state.lang;
    let templates = app.state.combined_schedule_templates(plan);
    let json = match export_schedule_templates_json(&templates) {
        Ok(j) => j,
        Err(err) => {
            app.state.set_toast(err, ToastKind::Error);
            cx.notify();
            return;
        }
    };
    let Some(path) = pick_save_file(
        l(
            lang,
            "Exportar horários de treino (JSON)",
            "Export training schedules (JSON)",
        ),
        "training-schedules.json",
        &[("JSON", &["json"])],
    ) else {
        return;
    };
    match std::fs::write(&path, json) {
        Ok(()) => {
            let msg = format!(
                "{}: {}",
                l(lang, "Horários exportados", "Schedules exported"),
                path.display()
            );
            app.state.training_season_status = Some(msg.clone());
            app.state.set_toast(msg, ToastKind::Success);
        }
        Err(err) => {
            let msg = format!(
                "{}: {err}",
                l(lang, "Erro ao exportar JSON", "Failed to export JSON")
            );
            app.state.training_season_status = Some(msg.clone());
            app.state.set_toast(msg, ToastKind::Error);
        }
    }
    cx.notify();
}


pub(super) fn spawn_apply_all(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    if app.training_ui.bridge_running || app.state.training_season_busy {
        return;
    }
    let tactic = app.state.tactic.clone();
    let squad = app.state.squad.clone();
    let mode = app.training_ui.mode;
    let fit_mode = app.state.fit_mode;
    let live_te = app.training_ui.live_te_for(&tactic).cloned();
    let feedback = app.state.training_feedback.clone();
    let lang = app.state.lang;
    app.training_ui.bridge_running = true;
    app.state.set_busy(
        l(
            lang,
            "1/5 · A aplicar regras de descanso no FM…",
            "1/5 · Applying rest rules in FM…",
        ),
        Some(0.1),
    );
    cx.notify();

    cx.spawn(async move |this, cx| {
        let progress: Arc<Mutex<Option<(String, f32)>>> = Arc::new(Mutex::new(None));
        let done = Arc::new(AtomicBool::new(false));
        let job = cx.background_executor().spawn({
            let (progress, done) = (progress.clone(), done.clone());
            async move {
                let _done = DoneGuard(done);
                let set_step = |pt: &str, en: &str, pct: f32| {
                    if let Ok(mut g) = progress.lock() {
                        *g = Some((l(lang, pt, en).to_string(), pct));
                    }
                };
                let audit = audit_tactic(&tactic, &squad, fit_mode, lang);
                let mut plan = optimize_training(&tactic, &squad, &audit, mode, fit_mode, live_te.as_ref(), lang);
                heed_feedback(&mut plan.individual, &squad, &feedback, lang);
                let mut client = BackendBridgeTransport::client(lang);
                let c = client.context()?;
                let mut live_reads = Vec::new();

                let mut total = BridgeTrainingApplySummary {
                    section: l(lang, "Aplicar Tudo (Treino)", "Apply All (Training)").to_string(),
                    ..Default::default()
                };

                set_step(
                    "1/5 · A aplicar regras de descanso no FM…",
                    "1/5 · Applying rest rules in FM…",
                    0.15,
                );
                let rest_res = client.apply_rest_intensity(&plan.rest_rules);
                merge_summary(
                    &mut total,
                    l(lang, "Descanso", "Rest"),
                    rest_res,
                    lang,
                );

                set_step(
                    "2/5 · A aplicar treino individual no FM…",
                    "2/5 · Applying individual training in FM…",
                    0.35,
                );
                if !plan.individual.is_empty() {
                    let ind_res = apply_individual(&mut client, &plan.individual, &squad, lang)
                        .map(|(summary, reads)| {
                            live_reads = reads;
                            summary
                        });
                    merge_summary(
                        &mut total,
                        l(lang, "Individual", "Individual"),
                        ind_res,
                        lang,
                    );
                } else {
                    total.notes.push(format!(
                        "{}: {}",
                        l(lang, "Individual", "Individual"),
                        l(lang, "sem jogadores carregados", "no squad loaded")
                    ));
                }

                set_step(
                    "3/5 · A aplicar grupos de mentoria no FM…",
                    "3/5 · Applying mentoring groups in FM…",
                    0.55,
                );
                let men_res = apply_live_mentoring(&mut client, c, &plan, &squad, lang);
                merge_summary(
                    &mut total,
                    l(lang, "Mentoria", "Mentoring"),
                    men_res,
                    lang,
                );

                set_step(
                    "4/5 · A otimizar treinadores no FM…",
                    "4/5 · Optimizing coaches in FM…",
                    0.72,
                );
                let mut coach_out = None;
                match client.read_coach_assignments(c) {
                    Ok(live) => {
                        let cplan = optimize_coach_assignments(&live, lang);
                        if !cplan.changes.is_empty() {
                            let c_res = client.apply_coach_assignments(&cplan);
                            merge_summary(
                                &mut total,
                                l(lang, "Treinadores", "Coaches"),
                                c_res,
                                lang,
                            );
                            if let Ok(refreshed) = client.read_coach_assignments(c) {
                                let replan = optimize_coach_assignments(&refreshed, lang);
                                coach_out = Some((refreshed, replan));
                            } else {
                                coach_out = Some((live, cplan));
                            }
                        } else {
                            total.notes.push(format!(
                                "{}: {} ({}/{})",
                                l(lang, "Treinadores", "Coaches"),
                                l(lang, "já otimizado", "already optimal"),
                                cplan.covered_categories,
                                cplan.total_categories
                            ));
                            coach_out = Some((live, cplan));
                        }
                    }
                    Err(err) => {
                        total.failed += 1;
                        total.notes.push(format!(
                            "{}: {err}",
                            l(lang, "Treinadores", "Coaches")
                        ));
                    }
                }

                set_step(
                    "5/5 · A aplicar calendário semanal no FM…",
                    "5/5 · Applying weekly calendar in FM…",
                    0.88,
                );
                match client.read_training_calendar(c) {
                    Ok(days) => {
                        let slice = next_editable_week(&days);
                        let edits = build_calendar_week_edits(slice, &plan);
                        if edits.is_empty() {
                            total.notes.push(format!(
                                "{}: {}",
                                l(lang, "Calendário", "Calendar"),
                                l(lang, "sem alterações editáveis", "no editable changes needed")
                            ));
                        } else {
                            let cal_res = client.apply_calendar_edits(&edits, |_| {});
                            merge_summary(
                                &mut total,
                                l(lang, "Calendário", "Calendar"),
                                cal_res,
                                lang,
                            );
                        }
                    }
                    Err(BridgeError::State(_)) => {
                        total.notes.push(
                            l(
                                lang,
                                "Calendário: calendário semanal indisponível no FM27 (abra Treino › Calendário uma vez se necessário).",
                                "Calendar: weekly calendar unavailable in FM27 (open Training › Calendar once if needed).",
                            )
                            .to_string(),
                        );
                    }
                    Err(err) => {
                        total.failed += 1;
                        total.notes.push(format!(
                            "{}: {err}",
                            l(lang, "Calendário", "Calendar")
                        ));
                    }
                }

                Ok::<_, BridgeError>((total, coach_out, live_reads))
            }
        });

        while !done.load(Ordering::Acquire) {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            if let Some((msg, pct)) = progress.lock().ok().and_then(|g| g.clone()) {
                let _ = this.update(cx, |this, cx| {
                    this.state.set_busy(msg, Some(pct));
                    cx.notify();
                });
            }
        }

        let res = job.await;
        let _ = this.update(cx, |this, cx| {
            this.training_ui.bridge_running = false;
            this.state.clear_busy();
            match res {
                Ok((summary, coach_out, live_reads)) => {
                    for live in live_reads {
                        take_live_training(this, live);
                    }
                    if let Some((live, cplan)) = coach_out {
                        this.training_ui.live_coaches = Some(live);
                        this.training_ui.coach_plan = Some(cplan);
                    }
                    let lang = this.state.lang;
                    finish_apply_summary(this, summary, lang);
                }
                Err(err) => this.state.set_toast(err.to_string(), ToastKind::Error),
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}

pub(super) fn spawn_apply_week(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let tactic = app.state.tactic.clone();
    let squad = app.state.squad.clone();
    let mode = app.training_ui.mode;
    let fit_mode = app.state.fit_mode;
    let live_te = app.training_ui.live_te_for(&tactic).cloned();
    spawn_training_job(
        app,
        "A aplicar semana de treino no FM…",
        "Applying weekly schedule in FM…",
        move |lang| {
            let audit = audit_tactic(&tactic, &squad, fit_mode, lang);
            let plan = optimize_training(&tactic, &squad, &audit, mode, fit_mode, live_te.as_ref(), lang);
            let mut client = BackendBridgeTransport::client(lang);
            let c = client.context()?;
            let days = client.read_training_calendar(c)?;
            let slice = next_editable_week(&days);
            let edits = build_calendar_week_edits(slice, &plan);
            if edits.is_empty() {
                return Ok(BridgeTrainingApplySummary {
                    section: l(lang, "Calendário Semanal", "Weekly Calendar").to_string(),
                    applied: 0,
                    skipped: slice.len(),
                    failed: 0,
                    notes: vec![l(
                        lang,
                        "A próxima semana editável já corresponde ao plano.",
                        "The next editable week already matches the plan.",
                    )
                    .to_string()],
                });
            }
            let mut summary = client.apply_calendar_edits(&edits, |_| {})?;
            summary.section = l(lang, "Calendário Semanal", "Weekly Calendar").to_string();
            Ok(summary)
        },
        |this, summary, _| {
            let lang = this.state.lang;
            finish_apply_summary(this, summary, lang);
        },
        cx,
    );
}

pub(super) fn spawn_apply_rest(app: &mut ArchitectApp, rules: Vec<RestConditionRule>, cx: &mut Context<ArchitectApp>) {
    spawn_training_job(
        app,
        "A aplicar regras de descanso no FM…",
        "Applying rest intensity rules in FM…",
        move |lang| {
            let mut client = BackendBridgeTransport::client(lang);
            let mut summary = client.apply_rest_intensity(&rules)?;
            summary.section = l(lang, "Descanso e Intensidade", "Rest & Intensity").to_string();
            Ok(summary)
        },
        |this, summary, _| {
            let lang = this.state.lang;
            finish_apply_summary(this, summary, lang);
        },
        cx,
    );
}

pub(super) fn spawn_read_effectiveness(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    if app.training_ui.bridge_running || app.state.training_season_busy {
        return;
    }
    // A failed read must not leave the previous report driving the plan.
    app.training_ui.live_te = None;
    let key = TacticKey::of(&app.state.tactic);
    spawn_training_job(
        app,
        "A ler a Eficácia Tática do FM27…",
        "Reading FM27's Tactical Effectiveness…",
        move |lang| {
            let mut client = BackendBridgeTransport::client(lang);
            let c = client.context()?;
            client.read_tactical_effectiveness(c)
        },
        |this, te, _| {
            let lang = this.state.lang;
            let msg = format!(
                "{}: {}%",
                l(lang, "Eficácia Tática", "Tactical Effectiveness"),
                te.overall
            );
            this.training_ui.live_te = Some((key, te));
            this.state.set_toast(msg, ToastKind::Success);
        },
        cx,
    );
}

pub(super) fn spawn_scan_coaches(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    spawn_training_job(
        app,
        "A ler treinadores do FM27…",
        "Scanning FM27 coaching staff…",
        move |lang| {
            let mut client = BackendBridgeTransport::client(lang);
            let c = client.context()?;
            let live = client.read_coach_assignments(c)?;
            let plan = optimize_coach_assignments(&live, lang);
            Ok((live, plan))
        },
        |this, (live, plan), _| {
            let lang = this.state.lang;
            let msg = format!(
                "{}: {} {} · {}/{} · {} {}",
                l(lang, "Treinadores", "Coaches"),
                live.coaches.len(),
                l(lang, "lidos", "scanned"),
                plan.covered_categories,
                plan.total_categories,
                plan.changes.len(),
                l(lang, "alterações", "changes"),
            );
            this.training_ui.live_coaches = Some(live);
            this.training_ui.coach_plan = Some(plan);
            this.state.set_toast(msg, ToastKind::Success);
        },
        cx,
    );
}

pub(super) fn spawn_apply_coaches(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let Some(plan) = app.training_ui.coach_plan.clone() else {
        let lang = app.state.lang;
        app.state.set_toast(
            l(
                lang,
                "Analise os treinadores primeiro.",
                "Scan coaches first.",
            ),
            ToastKind::Warn,
        );
        cx.notify();
        return;
    };
    spawn_training_job(
        app,
        "A aplicar distribuição de treinadores no FM…",
        "Applying coach assignments in FM…",
        move |lang| {
            let mut client = BackendBridgeTransport::client(lang);
            let mut summary = client.apply_coach_assignments(&plan)?;
            summary.section = l(lang, "Treinadores", "Coaches").to_string();
            let refreshed = client
                .context()
                .and_then(|c| client.read_coach_assignments(c))
                .ok()
                .map(|live| {
                    let next_plan = optimize_coach_assignments(&live, lang);
                    (live, next_plan)
                });
            Ok((summary, refreshed))
        },
        |this, (summary, refreshed), _| {
            if let Some((live, next_plan)) = refreshed {
                this.training_ui.live_coaches = Some(live);
                this.training_ui.coach_plan = Some(next_plan);
            }
            let lang = this.state.lang;
            finish_apply_summary(this, summary, lang);
        },
        cx,
    );
}

pub(super) fn spawn_apply_individual(
    app: &mut ArchitectApp,
    recs: Vec<IndividualTrainingRec>,
    squad: Vec<Player>,
    cx: &mut Context<ArchitectApp>,
) {
    if recs.is_empty() {
        let lang = app.state.lang;
        app.state.set_toast(
            l(
                lang,
                "Sem recomendações individuais visíveis para aplicar.",
                "No visible individual recommendations to apply.",
            ),
            ToastKind::Warn,
        );
        cx.notify();
        return;
    }
    spawn_training_job(
        app,
        "A aplicar treino individual no FM…",
        "Applying individual training in FM…",
        move |lang| {
            let mut client = BackendBridgeTransport::client(lang);
            let (mut summary, live_reads) = apply_individual(&mut client, &recs, &squad, lang)?;
            summary.section = l(lang, "Treino Individual", "Individual Training").to_string();
            Ok((summary, live_reads))
        },
        |this, (summary, live_reads), _| {
            for live in live_reads {
                take_live_training(this, live);
            }
            let lang = this.state.lang;
            finish_apply_summary(this, summary, lang);
        },
        cx,
    );
}

fn apply_live_mentoring<T: ta_core::types::BridgeTransport>(
    client: &mut FmbClient<T>,
    c: BridgeContext,
    plan: &OptimizedTrainingPlan,
    squad: &[Player],
    lang: Lang,
) -> Result<BridgeTrainingApplySummary, BridgeError> {
    let eligible_map = client.mentoring_persons_of(c)?;
    let eligible_squad: Vec<Player> = squad
        .iter()
        .filter(|p| player_person_id(p, &eligible_map).is_some())
        .cloned()
        .collect();
    let (live_groups, _) = build_mentoring(&eligible_squad, &plan.individual, lang);
    if live_groups.is_empty() {
        let note = match lang {
            Lang::Pt => format!(
                "{}/{} jogadores elegíveis no FM27: nenhum setor tem 1 mentor + 2 jovens.",
                eligible_squad.len(),
                squad.len()
            ),
            Lang::En => format!(
                "{}/{} players eligible in FM27: no unit has 1 mentor + 2 mentees.",
                eligible_squad.len(),
                squad.len()
            ),
        };
        return Ok(BridgeTrainingApplySummary {
            section: l(lang, "Grupos de Mentoria", "Mentoring Groups").to_string(),
            applied: 0,
            skipped: 1,
            failed: 0,
            notes: vec![note],
        });
    }
    let mut summary =
        client.apply_mentoring_groups_with_map(c, &live_groups, &eligible_squad, &eligible_map)?;
    summary.section = l(lang, "Grupos de Mentoria", "Mentoring Groups").to_string();
    if eligible_squad.len() < squad.len() {
        summary.notes.push(match lang {
            Lang::Pt => format!(
                "Planeado com {}/{} jogadores elegíveis no FM27.",
                eligible_squad.len(),
                squad.len()
            ),
            Lang::En => format!(
                "Built from {}/{} players eligible in FM27.",
                eligible_squad.len(),
                squad.len()
            ),
        });
    }
    Ok(summary)
}

pub(super) fn spawn_delete_mentoring(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    spawn_training_job(
        app,
        "A apagar grupos de mentoria no FM…",
        "Deleting mentoring groups in FM…",
        move |lang| {
            let mut client = BackendBridgeTransport::client(lang);
            let c = client.context()?;
            let mut summary = client.delete_all_mentoring_groups(c)?;
            summary.section = l(lang, "Grupos de Mentoria", "Mentoring Groups").to_string();
            Ok(summary)
        },
        |this, summary, _| {
            let lang = this.state.lang;
            finish_apply_summary(this, summary, lang);
        },
        cx,
    );
}

pub(super) fn spawn_apply_mentoring(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let tactic = app.state.tactic.clone();
    let squad = app.state.squad.clone();
    let mode = app.training_ui.mode;
    let fit_mode = app.state.fit_mode;
    let live_te = app.training_ui.live_te_for(&tactic).cloned();
    spawn_training_job(
        app,
        "A aplicar grupos de mentoria no FM…",
        "Applying mentoring groups in FM…",
        move |lang| {
            let audit = audit_tactic(&tactic, &squad, fit_mode, lang);
            let plan = optimize_training(&tactic, &squad, &audit, mode, fit_mode, live_te.as_ref(), lang);
            let mut client = BackendBridgeTransport::client(lang);
            let c = client.context()?;
            apply_live_mentoring(&mut client, c, &plan, &squad, lang)
        },
        |this, summary, _| {
            let lang = this.state.lang;
            finish_apply_summary(this, summary, lang);
        },
        cx,
    );
}

