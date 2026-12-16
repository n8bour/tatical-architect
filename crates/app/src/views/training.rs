//! Training screen: Tactical Understanding priorities, weekly schedule optimizer,
//! rest/condition intensity rules, live coach optimization, full-squad individual
//! development, and mentoring groups with off-thread "Apply in FM" actions.

use crate::state::{BackendBridgeTransport, NavSection, TeamTab, ToastKind};
use crate::views::fm_bridge_ui::{fm_button, spawn_refresh_bridge_status};
use crate::views::team::sync_animated_pitch;
use crate::widgets::common::{
    attr_chip, badge_pill, collapsible_card, page_title, with_alpha, BadgeTone, ToggleStyle,
    RADIUS,
};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::HashSet;
use ta_core::data::{attr_name, l, pt_terms, role_by_id, role_name, t_name, training_area};
use ta_core::engine::audit::audit_tactic;
use ta_core::engine::hungarian::auto_pick_xi;
use ta_core::live::FmbClient;
use ta_core::planning::{
    build_calendar_week_edits, optimize_coach_assignments, optimize_training, training_session,
};
use ta_core::types::{
    BridgeCalendarDay, BridgeCoachAssignments, BridgeError, BridgeTrainingApplySummary,
    CoachAssignmentPlan, IndividualTrainingRec, Lang, OptimizedTrainingPlan, Player,
    RestConditionRule, ScheduleMode, TrainingIntensity,
};

/// Persistent UI state for the Training screen.
#[derive(Default)]
pub struct TrainingViewState {
    pub mode: ScheduleMode,
    pub full_squad: bool, // false = XI only, true = Full squad
    pub bridge_running: bool,
    pub last_result: Option<BridgeTrainingApplySummary>,
    pub live_coaches: Option<BridgeCoachAssignments>,
    pub coach_plan: Option<CoachAssignmentPlan>,
}

fn area_display(key: &str, lang: Lang) -> String {
    let raw = training_area(key).map(|a| a.name).unwrap_or(key);
    match lang {
        Lang::Pt => pt_terms(raw),
        Lang::En => raw.to_string(),
    }
}

fn mode_label(mode: ScheduleMode, lang: Lang) -> &'static str {
    match mode {
        ScheduleMode::PreSeason => l(lang, "Pré-Época", "Pre-Season"),
        ScheduleMode::OneMatch => l(lang, "1 Jogo", "1 Match"),
        ScheduleMode::TwoMatches => l(lang, "2 Jogos", "2 Matches"),
        ScheduleMode::NoMatch => l(lang, "Sem Jogo", "No Match"),
    }
}

fn day_short_label(day_idx: usize, lang: Lang) -> &'static str {
    match day_idx {
        0 => l(lang, "Seg", "Mon"),
        1 => l(lang, "Ter", "Tue"),
        2 => l(lang, "Qua", "Wed"),
        3 => l(lang, "Qui", "Thu"),
        4 => l(lang, "Sex", "Fri"),
        5 => l(lang, "Sáb", "Sat"),
        _ => l(lang, "Dom", "Sun"),
    }
}

fn rest_tier_label(tier: i32, lang: Lang) -> &'static str {
    match tier {
        0 => l(lang, "Muito Baixa", "Very Low"),
        1 => l(lang, "Baixa", "Low"),
        2 => l(lang, "Média", "Moderate"),
        3 => l(lang, "Boa", "Good"),
        _ => l(lang, "Máxima", "Peak"),
    }
}

fn rest_intensity_badge(intensity_id: i32, lang: Lang) -> (&'static str, BadgeTone) {
    match intensity_id {
        0 => (l(lang, "Sem campo/ginásio", "No pitch/gym"), BadgeTone::Crit),
        1 => (l(lang, "Meia", "Half"), BadgeTone::Warn),
        2 => (l(lang, "Normal", "Normal"), BadgeTone::Info),
        3 => (l(lang, "Dupla", "Double"), BadgeTone::Good),
        _ => (l(lang, "Normal", "Normal"), BadgeTone::Info),
    }
}

fn individual_intensity_badge(intensity: TrainingIntensity, lang: Lang) -> (&'static str, BadgeTone) {
    match intensity {
        TrainingIntensity::Double => (l(lang, "Dupla", "Double"), BadgeTone::Good),
        TrainingIntensity::Half => (l(lang, "Meia", "Half"), BadgeTone::Warn),
        TrainingIntensity::Automatic => (l(lang, "Automática", "Automatic"), BadgeTone::Muted),
        TrainingIntensity::Normal => (l(lang, "Normal", "Normal"), BadgeTone::Muted),
        TrainingIntensity::NoPitchOrGym => (l(lang, "Sem campo", "No pitch"), BadgeTone::Muted),
    }
}

fn next_editable_week(days: &[BridgeCalendarDay]) -> &[BridgeCalendarDay] {
    let start = days
        .iter()
        .position(|d| d.slots.iter().any(|s| s.can_edit))
        .unwrap_or(0);
    let end = (start + 7).min(days.len());
    &days[start..end]
}

fn visible_individual_recs<'a>(
    plan: &'a OptimizedTrainingPlan,
    full_squad: bool,
) -> Vec<&'a IndividualTrainingRec> {
    plan.individual
        .iter()
        .filter(|r| full_squad || r.is_starter)
        .collect()
}

fn spawn_training_job<T, F, D>(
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
    if app.training_ui.bridge_running {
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

fn finish_apply_summary(
    app: &mut ArchitectApp,
    summary: BridgeTrainingApplySummary,
    lang: Lang,
) {
    let kind = if summary.failed > 0 && summary.applied == 0 {
        ToastKind::Error
    } else if summary.failed > 0 {
        ToastKind::Warn
    } else {
        ToastKind::Success
    };
    let msg = format!(
        "{}: {} {}, {} {}, {} {}",
        summary.section,
        summary.applied,
        l(lang, "aplicadas", "applied"),
        summary.skipped,
        l(lang, "ignoradas", "skipped"),
        summary.failed,
        l(lang, "falhadas", "failed"),
    );
    app.training_ui.last_result = Some(summary);
    app.state.set_toast(msg, kind);
}

fn merge_summary(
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

fn spawn_apply_all(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let tactic = app.state.tactic.clone();
    let squad = app.state.squad.clone();
    let mode = app.training_ui.mode;
    spawn_training_job(
        app,
        "A aplicar plano de treino completo no FM…",
        "Applying full training plan in FM…",
        move |lang| {
            let audit = audit_tactic(&tactic, &squad, lang);
            let plan = optimize_training(&tactic, &squad, &audit, mode, lang);
            let mut client = FmbClient::new(BackendBridgeTransport, lang);
            let c = client.context()?;

            let mut total = BridgeTrainingApplySummary {
                section: l(lang, "Aplicar Tudo (Treino)", "Apply All (Training)").to_string(),
                ..Default::default()
            };

            let rest_res = client.apply_rest_intensity(&plan.rest_rules);
            merge_summary(
                &mut total,
                l(lang, "Descanso", "Rest"),
                rest_res,
                lang,
            );

            if !plan.individual.is_empty() {
                let ind_res = client.apply_individual_training(&plan.individual, &squad, |_| {});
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

            if !plan.mentoring_groups.is_empty() {
                let men_res = client.apply_mentoring_groups(&plan.mentoring_groups, &squad);
                merge_summary(
                    &mut total,
                    l(lang, "Mentoria", "Mentoring"),
                    men_res,
                    lang,
                );
            } else {
                total.notes.push(format!(
                    "{}: {}",
                    l(lang, "Mentoria", "Mentoring"),
                    l(lang, "sem grupos elegíveis", "no eligible groups")
                ));
            }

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
                            "Calendário: abra Treino › Calendário no FM27 para aplicar a semana.",
                            "Calendar: open Training › Calendar in FM27 to apply the weekly schedule.",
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

            Ok((total, coach_out))
        },
        |this, (summary, coach_out), _| {
            if let Some((live, cplan)) = coach_out {
                this.training_ui.live_coaches = Some(live);
                this.training_ui.coach_plan = Some(cplan);
            }
            let lang = this.state.lang;
            finish_apply_summary(this, summary, lang);
        },
        cx,
    );
}

fn spawn_apply_week(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let tactic = app.state.tactic.clone();
    let squad = app.state.squad.clone();
    let mode = app.training_ui.mode;
    spawn_training_job(
        app,
        "A aplicar semana de treino no FM…",
        "Applying weekly schedule in FM…",
        move |lang| {
            let audit = audit_tactic(&tactic, &squad, lang);
            let plan = optimize_training(&tactic, &squad, &audit, mode, lang);
            let mut client = FmbClient::new(BackendBridgeTransport, lang);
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

fn spawn_apply_rest(app: &mut ArchitectApp, rules: Vec<RestConditionRule>, cx: &mut Context<ArchitectApp>) {
    spawn_training_job(
        app,
        "A aplicar regras de descanso no FM…",
        "Applying rest intensity rules in FM…",
        move |lang| {
            let mut client = FmbClient::new(BackendBridgeTransport, lang);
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

fn spawn_scan_coaches(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    spawn_training_job(
        app,
        "A ler treinadores do FM27…",
        "Scanning FM27 coaching staff…",
        move |lang| {
            let mut client = FmbClient::new(BackendBridgeTransport, lang);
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

fn spawn_apply_coaches(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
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
            let mut client = FmbClient::new(BackendBridgeTransport, lang);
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

fn spawn_apply_individual(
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
            let mut client = FmbClient::new(BackendBridgeTransport, lang);
            let mut summary = client.apply_individual_training(&recs, &squad, |_| {})?;
            summary.section = l(lang, "Treino Individual", "Individual Training").to_string();
            Ok(summary)
        },
        |this, summary, _| {
            let lang = this.state.lang;
            finish_apply_summary(this, summary, lang);
        },
        cx,
    );
}

fn spawn_apply_mentoring(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let tactic = app.state.tactic.clone();
    let squad = app.state.squad.clone();
    let mode = app.training_ui.mode;
    let lang = app.state.lang;
    let audit = audit_tactic(&tactic, &squad, lang);
    let plan = optimize_training(&tactic, &squad, &audit, mode, lang);
    if plan.mentoring_groups.is_empty() {
        app.state.set_toast(
            l(
                lang,
                "Sem grupos de mentoria recomendados para este plantel.",
                "No mentoring groups recommended for this squad.",
            ),
            ToastKind::Warn,
        );
        cx.notify();
        return;
    }
    let groups = plan.mentoring_groups;
    spawn_training_job(
        app,
        "A aplicar grupos de mentoria no FM…",
        "Applying mentoring groups in FM…",
        move |lang| {
            let mut client = FmbClient::new(BackendBridgeTransport, lang);
            let mut summary = client.apply_mentoring_groups(&groups, &squad)?;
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

fn render_result_banner(
    res: &BridgeTrainingApplySummary,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let dismiss_btn = Button::new("training-dismiss-result")
        .ghost()
        .xsmall()
        .label("×")
        .tooltip(l(lang, "Fechar resumo", "Dismiss summary"))
        .on_click(cx.listener(|this, _, _, cx| {
            this.training_ui.last_result = None;
            cx.notify();
        }));

    let accent = {
        let theme = cx.theme();
        if res.failed > 0 && res.applied == 0 {
            theme.danger
        } else if res.failed > 0 {
            theme.warning
        } else {
            theme.info
        }
    };
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;

    let mut banner = div()
        .v_flex()
        .w_full()
        .min_w_0()
        .gap_1()
        .p_3()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(accent)
        .bg(with_alpha(accent, 0.12))
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(fg)
                                .child(res.section.clone()),
                        )
                        .child(badge_pill(
                            format!("{} {}", res.applied, l(lang, "aplicadas", "applied")),
                            BadgeTone::Good,
                            cx,
                        ))
                        .child(badge_pill(
                            format!("{} {}", res.skipped, l(lang, "ignoradas", "skipped")),
                            BadgeTone::Muted,
                            cx,
                        ))
                        .when(res.failed > 0, |d| {
                            d.child(badge_pill(
                                format!("{} {}", res.failed, l(lang, "falhadas", "failed")),
                                BadgeTone::Crit,
                                cx,
                            ))
                        }),
                )
                .child(dismiss_btn),
        );

    for note in res.notes.iter().take(4) {
        banner = banner.child(
            div()
                .w_full()
                .min_w_0()
                .truncate()
                .text_xs()
                .text_color(muted_fg)
                .child(note.clone()),
        );
    }
    banner.into_any_element()
}

fn render_prio_card(
    app: &ArchitectApp,
    plan: &OptimizedTrainingPlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;
    let warning = cx.theme().warning;
    let mut prio_body = div().v_flex().gap_2().min_w_0();

    for (idx, area) in plan.areas.iter().enumerate() {
        let mut seen = HashSet::new();
        let reasons: Vec<&str> = area
            .why
            .iter()
            .filter(|w| seen.insert(w.as_str()))
            .map(String::as_str)
            .collect();
        let tone = if idx < 2 {
            BadgeTone::Warn
        } else {
            BadgeTone::Info
        };
        prio_body = prio_body.child(
            div()
                .h_flex()
                .items_start()
                .gap_2()
                .py_2()
                .when(idx > 0, |d| d.border_t_1().border_color(border))
                .child(badge_pill(format!("{}", idx + 1), tone, cx))
                .child(
                    div()
                        .v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(fg)
                                .truncate()
                                .child(area_display(area.key, lang)),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(reasons.join(" · ")),
                        ),
                ),
        );
    }

    if plan.cohesion_needed {
        prio_body = prio_body.child(
            div()
                .p_2()
                .rounded(px(RADIUS))
                .border_1()
                .border_color(warning)
                .bg(with_alpha(warning, 0.14))
                .text_xs()
                .text_color(fg)
                .child(l(
                    lang,
                    "Complexidade acima do que o XI absorve: inclua Coesão da Equipa e reduza instruções.",
                    "Complexity exceeds what the XI can absorb: include Team Cohesion and reduce instructions.",
                )),
        );
    }

    collapsible_card(
        "training-card-prio",
        l(
            lang,
            "Prioridades de Compreensão Tática",
            "Tactical Understanding priorities",
        ),
        None,
        app.state.is_panel_collapsed("training-prio"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("training-prio");
            cx.notify();
        }),
        prio_body,
        cx,
    )
    .into_any_element()
}

fn render_week_card(
    app: &ArchitectApp,
    plan: &OptimizedTrainingPlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let mode = app.training_ui.mode;

    let mut mode_pills = div().h_flex().flex_wrap().items_center().gap_1();
    for (idx, m) in [
        ScheduleMode::PreSeason,
        ScheduleMode::OneMatch,
        ScheduleMode::TwoMatches,
        ScheduleMode::NoMatch,
    ]
    .into_iter()
    .enumerate()
    {
        mode_pills = mode_pills.child(
            Button::new(("training-mode", idx))
                .xsmall()
                .toggle_style(mode == m)
                .label(mode_label(m, lang))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.training_ui.mode = m;
                    cx.notify();
                })),
        );
    }

    let apply_week_btn = fm_button(
        app,
        "training-apply-week",
        l(lang, "Aplicar Semana no FM", "Apply Week in FM"),
        l(
            lang,
            "Lê o calendário do FM27 (Treino › Calendário) e aplica a próxima semana editável.",
            "Reads FM27's calendar (Training › Calendar) and applies the next editable week.",
        ),
        app.training_ui.bridge_running,
        |this, cx| spawn_apply_week(this, cx),
        cx,
    );

    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;

    let toolbar = div()
        .h_flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .pb_2()
        .child(mode_pills)
        .child(apply_week_btn);

    let mut week_table = div().v_flex().w_full().min_w_0().child(
        div()
            .h_flex()
            .items_center()
            .gap_1()
            .px_1()
            .py_1()
            .border_b_1()
            .border_color(border)
            .text_xs()
            .font_semibold()
            .text_color(muted_fg)
            .child(div().w(px(36.0)).flex_shrink_0().child(l(lang, "Dia", "Day")))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(l(lang, "Manhã", "Morning")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(l(lang, "Tarde", "Afternoon")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(l(lang, "Extra", "Extra")),
            ),
    );

    for day in &plan.week {
        let mut row = div()
            .h_flex()
            .items_center()
            .gap_1()
            .px_1()
            .py(px(5.0))
            .border_b_1()
            .border_color(border)
            .child(
                div()
                    .w(px(36.0))
                    .flex_shrink_0()
                    .text_xs()
                    .font_semibold()
                    .text_color(fg)
                    .child(day_short_label(day.day_idx, lang)),
            );

        for sid in day.sessions {
            let label = training_session(sid)
                .map(|s| lang.pick(s.pt, s.en).to_string())
                .unwrap_or_else(|| sid.to_string());
            let muted = sid == 300;
            row = row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(if muted { muted_fg } else { fg })
                    .truncate()
                    .child(label),
            );
        }
        week_table = week_table.child(row);
    }

    let week_body = div()
        .v_flex()
        .w_full()
        .min_w_0()
        .gap_1()
        .child(toolbar)
        .child(week_table);

    collapsible_card(
        "training-card-week",
        l(lang, "Otimizador de Semana", "Weekly Schedule Optimizer"),
        None,
        app.state.is_panel_collapsed("training-week"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("training-week");
            cx.notify();
        }),
        week_body,
        cx,
    )
    .into_any_element()
}

fn render_rest_card(
    app: &ArchitectApp,
    plan: &OptimizedTrainingPlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let rules_for_btn = plan.rest_rules.clone();
    let apply_rest_btn = fm_button(
        app,
        "training-apply-rest",
        l(lang, "Aplicar Descanso no FM", "Apply Rest in FM"),
        l(
            lang,
            "Define os 5 escalões de intensidade de descanso no FM27.",
            "Applies all 5 rest/condition intensity tiers in FM27.",
        ),
        app.training_ui.bridge_running,
        move |this, cx| spawn_apply_rest(this, rules_for_btn.clone(), cx),
        cx,
    );

    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;

    let mut body = div().v_flex().w_full().min_w_0().gap_2().child(
        div()
            .h_flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(l(
                        lang,
                        "Regras por condição física ajustadas à exigência tática e fadiga.",
                        "Condition-tier rules tuned to tactical demand and squad fatigue.",
                    )),
            )
            .child(apply_rest_btn),
    );

    for (idx, rule) in plan.rest_rules.iter().enumerate() {
        let (lbl, tone) = rest_intensity_badge(rule.intensity_id, lang);
        body = body.child(
            div()
                .h_flex()
                .items_start()
                .gap_2()
                .py(px(6.0))
                .when(idx > 0, |d| d.border_t_1().border_color(border))
                .child(
                    div()
                        .w(px(78.0))
                        .flex_shrink_0()
                        .text_xs()
                        .font_semibold()
                        .text_color(fg)
                        .child(rest_tier_label(rule.tier, lang)),
                )
                .child(div().flex_shrink_0().child(badge_pill(lbl, tone, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(rule.reason.clone()),
                ),
        );
    }

    collapsible_card(
        "training-card-rest",
        l(lang, "Descanso e Condição Física", "Rest & Condition Intensity"),
        None,
        app.state.is_panel_collapsed("training-rest"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("training-rest");
            cx.notify();
        }),
        body,
        cx,
    )
    .into_any_element()
}

fn render_coaches_card(
    app: &ArchitectApp,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let scan_btn = fm_button(
        app,
        "training-scan-coaches",
        l(
            lang,
            "Analisar e Otimizar Treinadores",
            "Scan & Optimize Coaches",
        ),
        l(
            lang,
            "Lê a equipa técnica no FM27 e calcula a distribuição ideal pelas 9 categorias.",
            "Reads your live coaching staff from FM27 and optimizes all 9 categories.",
        ),
        app.training_ui.bridge_running,
        |this, cx| spawn_scan_coaches(this, cx),
        cx,
    );

    let has_coaches = app.training_ui.live_coaches.is_some() && app.training_ui.coach_plan.is_some();
    let apply_btn = has_coaches.then(|| {
        fm_button(
            app,
            "training-apply-coaches",
            l(lang, "Aplicar Treinadores no FM", "Apply Coaches in FM"),
            l(
                lang,
                "Aplica no FM27 apenas as alterações propostas para equilibrar as categorias.",
                "Applies the proposed coach assignment diff in FM27.",
            ),
            app.training_ui.bridge_running,
            |this, cx| spawn_apply_coaches(this, cx),
            cx,
        )
    });

    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;
    let mut body = div().v_flex().w_full().min_w_0().gap_2();

    if let (Some(live), Some(cplan), Some(apply_btn)) = (
        app.training_ui.live_coaches.as_ref(),
        app.training_ui.coach_plan.as_ref(),
        apply_btn,
    ) {
        body = body
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(scan_btn)
                    .child(apply_btn),
            )
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(badge_pill(
                        format!(
                            "{} {}",
                            live.coaches.len(),
                            l(lang, "treinadores", "coaches")
                        ),
                        BadgeTone::Info,
                        cx,
                    ))
                    .child(badge_pill(
                        format!(
                            "{}/{} {}",
                            cplan.covered_categories,
                            cplan.total_categories,
                            l(lang, "categorias", "categories")
                        ),
                        if cplan.covered_categories == cplan.total_categories
                            && cplan.total_categories > 0
                        {
                            BadgeTone::Good
                        } else {
                            BadgeTone::Warn
                        },
                        cx,
                    ))
                    .child(badge_pill(
                        format!(
                            "{} {}",
                            cplan.changes.len(),
                            l(lang, "alterações", "changes")
                        ),
                        if cplan.changes.is_empty() {
                            BadgeTone::Muted
                        } else {
                            BadgeTone::Warn
                        },
                        cx,
                    )),
            );

        for note in &cplan.notes {
            body = body.child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(note.clone()),
            );
        }

        if !cplan.changes.is_empty() {
            let mut changes_list = div()
                .v_flex()
                .w_full()
                .min_w_0()
                .gap(px(3.0))
                .pt_2()
                .border_t_1()
                .border_color(border);
            for ch in cplan.changes.iter().take(6) {
                let sign = if ch.assign { "+" } else { "−" };
                let tone = if ch.assign {
                    BadgeTone::Good
                } else {
                    BadgeTone::Muted
                };
                changes_list = changes_list.child(
                    div()
                        .h_flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(badge_pill(format!("{sign} Cat #{}", ch.cat_id), tone, cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(fg)
                                .truncate()
                                .child(ch.coach_name.clone()),
                        ),
                );
            }
            if cplan.changes.len() > 6 {
                changes_list = changes_list.child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(format!(
                            "+{} {}",
                            cplan.changes.len() - 6,
                            l(lang, "mais alterações", "more changes")
                        )),
                );
            }
            body = body.child(changes_list);
        }
    } else {
        body = body
            .child(div().h_flex().items_center().gap_2().child(scan_btn))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(l(
                        lang,
                        "Lê a equipa técnica atual do seu clube no FM27, fixa especialistas e distribui treinadores gerais pelas 9 categorias para reduzir a carga de trabalho.",
                        "Reads your club's live coaching staff from FM27, locks specialists, and balances general coaches across all 9 categories to lower workload.",
                    )),
            );
    }

    collapsible_card(
        "training-card-coaches",
        l(lang, "Distribuição de Treinadores", "Coach Assignments"),
        None,
        app.state.is_panel_collapsed("training-coaches"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("training-coaches");
            cx.notify();
        }),
        body,
        cx,
    )
    .into_any_element()
}

fn render_indiv_card(
    app: &ArchitectApp,
    plan: &OptimizedTrainingPlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let squad = &app.state.squad;
    let full_squad = app.training_ui.full_squad;
    let visible = visible_individual_recs(plan, full_squad);
    let visible_owned: Vec<IndividualTrainingRec> = visible.iter().map(|&r| r.clone()).collect();
    let squad_owned = squad.clone();

    let scope_xi_btn = Button::new("training-scope-xi")
        .xsmall()
        .toggle_style(!full_squad)
        .label("XI")
        .on_click(cx.listener(|this, _, _, cx| {
            this.training_ui.full_squad = false;
            cx.notify();
        }));
    let scope_all_btn = Button::new("training-scope-all")
        .xsmall()
        .toggle_style(full_squad)
        .label(l(lang, "Plantel completo", "Full squad"))
        .on_click(cx.listener(|this, _, _, cx| {
            this.training_ui.full_squad = true;
            cx.notify();
        }));
    let apply_indiv_btn = (!visible_owned.is_empty()).then(|| {
        fm_button(
            app,
            "training-apply-indiv",
            l(lang, "Aplicar Individual no FM", "Apply Individual in FM"),
            l(
                lang,
                "Aplica papel, foco adicional e intensidade nos jogadores visíveis no FM27.",
                "Applies role training, additional focus, and intensity for the visible players in FM27.",
            ),
            app.training_ui.bridge_running,
            move |this, cx| {
                spawn_apply_individual(this, visible_owned.clone(), squad_owned.clone(), cx);
            },
            cx,
        )
    });

    let empty_cta_btn = if visible.is_empty() {
        if squad.len() >= 11 {
            Some(
                Button::new("training-auto-xi")
                    .primary()
                    .small()
                    .label(l(lang, "Escolher XI automaticamente", "Auto-pick XI"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        auto_pick_xi(&mut this.state.tactic, &this.state.squad);
                        sync_animated_pitch(this, cx);
                        this.state.persist();
                        this.state.set_toast(
                            this.state.lang.pick(
                                "XI escolhido pela melhor adequação.",
                                "XI picked by best suitability.",
                            ),
                            ToastKind::Success,
                        );
                        cx.notify();
                    })),
            )
        } else {
            Some(
                Button::new("training-go-squad")
                    .outline()
                    .small()
                    .label(l(lang, "Ir para Plantel", "Go to Squad"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.section = NavSection::Team;
                        this.team_tab = TeamTab::Squad;
                        cx.notify();
                    })),
            )
        }
    } else {
        None
    };

    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;

    let mut indiv_body = div().v_flex().w_full().min_w_0().gap_2();

    let controls = div()
        .h_flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .pb_1()
        .child(
            div()
                .h_flex()
                .items_center()
                .gap_1()
                .child(scope_xi_btn)
                .child(scope_all_btn),
        )
        .when_some(apply_indiv_btn, |d, btn| d.child(btn));

    indiv_body = indiv_body.child(controls);

    if visible.is_empty() {
        indiv_body = indiv_body
            .child(
                div()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(l(
                        lang,
                        "Atribua jogadores ao XI (Plantel → Analisador → Auto XI) para recomendações individuais.",
                        "Assign players to the XI (Squad → Analyser → Auto XI) for individual recommendations.",
                    )),
            )
            .when_some(empty_cta_btn, |d, btn| {
                d.child(div().h_flex().gap_2().pt_1().child(btn))
            });
    } else {
        indiv_body = indiv_body.child(
            div()
                .h_flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .border_b_1()
                .border_color(border)
                .text_xs()
                .font_semibold()
                .text_color(muted_fg)
                .child(div().w(px(150.0)).flex_shrink_0().child(l(lang, "Jogador", "Player")))
                .child(div().w(px(44.0)).flex_shrink_0().child(l(lang, "Pos", "Pos")))
                .child(
                    div()
                        .w(px(180.0))
                        .flex_shrink_0()
                        .truncate()
                        .child(l(lang, "Papel IP / OOP", "IP / OOP Role")),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(160.0))
                        .truncate()
                        .child(l(lang, "Foco Adicional", "Additional Focus")),
                )
                .child(
                    div()
                        .w(px(90.0))
                        .flex_shrink_0()
                        .child(l(lang, "Intensidade", "Intensity")),
                ),
        );

        for rec in visible {
            let ip_lbl = role_by_id(rec.ip_role_id)
                .map(|r| role_name(r, lang))
                .unwrap_or_else(|| rec.ip_role_id.to_string());
            let oop_lbl = role_by_id(rec.oop_role_id)
                .map(|r| role_name(r, lang))
                .unwrap_or_else(|| rec.oop_role_id.to_string());

            let focus_lbl = lang.pick(rec.focus_pt, rec.focus_en);
            let (int_lbl, int_tone) = individual_intensity_badge(rec.intensity, lang);

            let mut focus_cell = div()
                .v_flex()
                .flex_1()
                .min_w(px(160.0))
                .gap(px(3.0))
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(fg)
                        .truncate()
                        .child(focus_lbl),
                );
            if !rec.weak_attrs.is_empty() {
                let mut chips = div().h_flex().flex_wrap().gap_1();
                for &(attr, val) in &rec.weak_attrs {
                    chips = chips.child(attr_chip(attr_name(attr, lang), val as f32, cx));
                }
                focus_cell = focus_cell.child(chips);
            }

            indiv_body = indiv_body.child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_2()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        div()
                            .v_flex()
                            .w(px(150.0))
                            .flex_shrink_0()
                            .min_w_0()
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(fg)
                                    .truncate()
                                    .child(rec.player_name.clone()),
                            )
                            .when(full_squad, |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(muted_fg)
                                        .child(if rec.is_starter {
                                            l(lang, "Titular", "Starter")
                                        } else {
                                            l(lang, "Suplente", "Rotation")
                                        }),
                                )
                            }),
                    )
                    .child(
                        div()
                            .w(px(44.0))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(muted_fg)
                            .truncate()
                            .child(rec.slot_code.clone()),
                    )
                    .child(
                        div()
                            .v_flex()
                            .w(px(180.0))
                            .flex_shrink_0()
                            .min_w_0()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(fg)
                                    .truncate()
                                    .child(format!("IP: {ip_lbl}")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .truncate()
                                    .child(format!("OOP: {oop_lbl}")),
                            ),
                    )
                    .child(focus_cell)
                    .child(
                        div()
                            .w(px(90.0))
                            .flex_shrink_0()
                            .h_flex()
                            .child(badge_pill(int_lbl, int_tone, cx)),
                    ),
            );
        }
    }

    collapsible_card(
        "training-card-indiv",
        l(
            lang,
            "Desenvolvimento individual do plantel",
            "Individual squad development",
        ),
        None,
        app.state.is_panel_collapsed("training-indiv"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("training-indiv");
            cx.notify();
        }),
        indiv_body,
        cx,
    )
    .into_any_element()
}

fn render_mentoring_card(
    app: &ArchitectApp,
    plan: &OptimizedTrainingPlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let apply_mentoring_btn = fm_button(
        app,
        "training-apply-mentoring",
        l(lang, "Aplicar Mentoria no FM", "Apply Mentoring in FM"),
        l(
            lang,
            "Substitui os grupos de mentoria ativos no FM27 pelos grupos recomendados.",
            "Replaces active mentoring groups in FM27 with the recommended groups.",
        ),
        app.training_ui.bridge_running,
        |this, cx| spawn_apply_mentoring(this, cx),
        cx,
    );

    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;
    let muted_bg = cx.theme().muted;
    let warning = cx.theme().warning;

    let mut body = div().v_flex().w_full().min_w_0().gap_2().child(
        div()
            .h_flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(l(
                        lang,
                        "Grupos de 3–5 jogadores por setor baseados em Profissionalismo e Determinação.",
                        "Unit-based 3–5 player groups scored by Professionalism and Determination.",
                    )),
            )
            .child(apply_mentoring_btn),
    );

    if plan.mentoring_groups.is_empty() {
        body = body.child(
            div()
                .text_xs()
                .text_color(muted_fg)
                .child(l(
                    lang,
                    "Sem grupos recomendados: precisa de pelo menos 1 mentor (≥ 25 anos, boa personalidade) e 2 jovens (≤ 22) no mesmo setor.",
                    "No groups recommended: requires at least 1 mentor (aged 25+, strong personality) and 2 youngsters (≤ 22) in the same unit.",
                )),
        );
    } else {
        for (idx, group) in plan.mentoring_groups.iter().enumerate() {
            let mut mentors_row = div().h_flex().flex_wrap().items_center().gap_1();
            let mut mentees_row = div().h_flex().flex_wrap().items_center().gap_1();
            for m in &group.members {
                if m.is_mentor {
                    let mut chip = div()
                        .h_flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py(px(2.0))
                        .rounded(px(RADIUS))
                        .border_1()
                        .border_color(border)
                        .bg(muted_bg)
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(fg)
                                .child(format!("{} ({})", m.player_name, m.age)),
                        );
                    if let Some(pro) = m.prof {
                        chip = chip.child(attr_chip(
                            l(lang, "PRO", "PRO"),
                            pro as f32,
                            cx,
                        ));
                    }
                    if let Some(det) = m.det {
                        chip = chip.child(attr_chip(
                            l(lang, "DET", "DET"),
                            det as f32,
                            cx,
                        ));
                    }
                    mentors_row = mentors_row.child(chip);
                } else {
                    mentees_row = mentees_row.child(badge_pill(
                        format!("{} ({})", m.player_name, m.age),
                        BadgeTone::Muted,
                        cx,
                    ));
                }
            }

            body = body.child(
                div()
                    .v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_1()
                    .py_2()
                    .when(idx > 0, |d| d.border_t_1().border_color(border))
                    .child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(fg)
                                    .child(group.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child(group.reason.clone()),
                            ),
                    )
                    .child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(muted_fg)
                                    .child(l(lang, "Mentores:", "Mentors:")),
                            )
                            .child(mentors_row),
                    )
                    .child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(muted_fg)
                                    .child(l(lang, "Jovens:", "Mentees:")),
                            )
                            .child(mentees_row),
                    ),
            );
        }
    }

    if !plan.unsafe_mentors.is_empty() {
        body = body.child(
            div()
                .p_2()
                .rounded(px(RADIUS))
                .border_1()
                .border_color(warning)
                .bg(with_alpha(warning, 0.14))
                .text_xs()
                .text_color(fg)
                .child(format!(
                    "{}: {}",
                    l(
                        lang,
                        "Veteranos excluídos por baixa Determinação ou Profissionalismo",
                        "Veterans excluded for low Determination or Professionalism",
                    ),
                    plan.unsafe_mentors.join(", ")
                )),
        );
    }

    collapsible_card(
        "training-card-mentoring",
        l(lang, "Grupos de mentoria", "Mentoring groups"),
        None,
        app.state.is_panel_collapsed("training-mentoring"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("training-mentoring");
            cx.notify();
        }),
        body,
        cx,
    )
    .into_any_element()
}

/// Renders the Training view wired directly to `audit_tactic` & `optimize_training`.
pub fn render_training(app: &ArchitectApp, cx: &mut Context<ArchitectApp>) -> impl IntoElement {
    let lang = app.state.lang;
    let tactic = &app.state.tactic;
    let squad = &app.state.squad;

    let audit = audit_tactic(tactic, squad, lang);
    let plan = optimize_training(tactic, squad, &audit, app.training_ui.mode, lang);

    let apply_all_btn = fm_button(
        app,
        "training-apply-all",
        l(lang, "Aplicar Tudo no FM", "Apply All in FM"),
        l(
            lang,
            "Aplica descanso, treino individual, mentoria, treinadores e calendário semanal (se aberto) no FM27.",
            "Applies rest rules, individual training, mentoring, live coach optimization, and weekly calendar (if open) in FM27.",
        ),
        app.training_ui.bridge_running,
        |this, cx| spawn_apply_all(this, cx),
        cx,
    );
    let muted_fg = cx.theme().muted_foreground;

    let header = div()
        .h_flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_3()
        .w_full()
        .min_w_0()
        .child(
            div()
                .v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(page_title(
                    format!(
                        "{} “{}”",
                        l(lang, "Plano de treino para", "Training plan for"),
                        t_name(tactic, lang)
                    ),
                    cx,
                ))
                .child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(l(
                            lang,
                            "Compreensão Tática, semana de treino, descanso, treinadores, desenvolvimento individual e mentoria ligados ao FM27.",
                            "Tactical Understanding, weekly schedule, rest rules, coaches, individual development, and mentoring wired to FM27.",
                        )),
                ),
        )
        .child(apply_all_btn);

    let row1 = div()
        .h_flex()
        .flex_wrap()
        .items_start()
        .gap_4()
        .child(div().flex_1().min_w(px(300.0)).child(render_prio_card(app, &plan, lang, cx)))
        .child(div().flex_1().min_w(px(300.0)).child(render_week_card(app, &plan, lang, cx)));

    let row2 = div()
        .h_flex()
        .flex_wrap()
        .items_start()
        .gap_4()
        .child(div().flex_1().min_w(px(300.0)).child(render_rest_card(app, &plan, lang, cx)))
        .child(div().flex_1().min_w(px(300.0)).child(render_coaches_card(app, lang, cx)));

    div()
        .v_flex()
        .w_full()
        .min_w_0()
        .gap_4()
        .child(header)
        .when_some(app.training_ui.last_result.as_ref(), |d, res| {
            d.child(render_result_banner(res, lang, cx))
        })
        .child(row1)
        .child(row2)
        .child(render_indiv_card(app, &plan, lang, cx))
        .child(render_mentoring_card(app, &plan, lang, cx))
}

#[cfg(test)]
mod tests {
    use super::{next_editable_week, visible_individual_recs};
    use crate::state::{AppState, NavSection};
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
        BridgeCoachEntry, BridgeTrainingApplySummary, CoachAssignmentPlan, CoachCategoryChange,
        Lang, ScheduleMode,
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
    fn visible_individual_recs_respects_xi_vs_full_squad_toggle() {
        let csv = include_str!("../../../../tests/fixtures/fmsave_players.csv");
        let squad = parse_squad(csv, Lang::En).players;
        let mut tactic = tactic_from_template(&TEMPLATES[0]);
        auto_pick_xi(&mut tactic, &squad);
        let audit = audit_tactic(&tactic, &squad, Lang::En);
        let plan = optimize_training(&tactic, &squad, &audit, ScheduleMode::OneMatch, Lang::En);

        let xi = visible_individual_recs(&plan, false);
        let all = visible_individual_recs(&plan, true);
        assert_eq!(xi.len(), 11);
        assert!(xi.iter().all(|r| r.is_starter));
        assert_eq!(all.len(), squad.len());
    }

    #[gpui_kit::test]
    fn training_screen_renders_at_1000x680_all_modes_and_states(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let dir = std::env::temp_dir().join(format!("ta-app-training-{}", std::process::id()));
        let csv = include_str!("../../../../tests/fixtures/fmsave_players.csv");
        let squad = parse_squad(csv, Lang::En).players;

        for lang in [Lang::En, Lang::Pt] {
            let mut state = AppState::load_from(StateStore::new(dir.join("state.json")));
            state.lang = lang;
            state.squad = squad.clone();
            auto_pick_xi(&mut state.tactic, &state.squad);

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
                cx.update_window(handle.into(), |_, window, cx| {
                    app.update(cx, |app, _| {
                        app.section = NavSection::Training;
                        app.training_ui.mode = mode;
                        app.training_ui.full_squad = idx % 2 == 1;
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
}
