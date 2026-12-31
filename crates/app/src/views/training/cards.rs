use super::*;
use crate::state::{NavSection, TeamTab, ToastKind};
use crate::views::fm_bridge_ui::{bridge_off_reason, bridge_ready, fm_button};
use crate::views::team::{spawn_refresh_squad_from_fm, sync_animated_pitch};
use crate::widgets::common::{
    attr_chip, badge_pill, collapsible_card, with_alpha,
    BadgeTone, ToggleStyle, RADIUS,
};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use std::collections::HashSet;
use ta_core::data::{attr_name, l, role_by_id, role_name};
use ta_core::engine::hungarian::auto_pick_xi;
use ta_core::planning::training_session;
use ta_core::types::{
    BridgeTrainingApplySummary, IndividualTrainingRec, Lang, LivePlayerTraining,
    OptimizedTrainingPlan, ScheduleMode,
};


pub(super) fn render_result_banner(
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

pub(super) fn render_prio_card(
    app: &ArchitectApp,
    plan: &OptimizedTrainingPlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;
    let warning = cx.theme().warning;
    let mut prio_body = div()
        .v_flex()
        .gap_2()
        .min_w_0()
        .child(render_live_te(app, lang, cx));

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

/// A report percentage, or an en dash when FM left it out.
pub(super) fn pct_or_dash(pct: Option<u8>) -> String {
    pct.map_or_else(|| "–".into(), |p| format!("{p}%"))
}

/// FM's Tactical Effectiveness summary plus the button that reads it.
pub(super) fn render_live_te(app: &ArchitectApp, lang: Lang, cx: &mut Context<ArchitectApp>) -> AnyElement {
    let muted_fg = cx.theme().muted_foreground;
    let busy = app.training_ui.bridge_running || app.state.training_season_busy;
    let btn = fm_button(
        app,
        "training-read-te",
        l(
            lang,
            "Ler Eficácia Tática do FM",
            "Read Tactical Effectiveness from FM",
        ),
        l(
            lang,
            "Só leitura. As áreas abaixo de 60% sobem nas prioridades.",
            "Read-only. Areas below 60% move up the priorities.",
        ),
        busy,
        spawn_read_effectiveness,
        cx,
    );
    let mut col = div().v_flex().w_full().min_w_0().gap_1().child(btn);
    if let Some(te) = app.training_ui.live_te_for(&app.state.tactic) {
        let summary = format!(
            "{} {}% · {} {}% · {} {} · {} {} · {} {} · {} {}",
            l(lang, "Global", "Overall"),
            te.overall,
            l(lang, "Compreensão Tática", "Tactical Understanding"),
            te.tactical_understanding,
            l(lang, "Capacidade", "Player Ability"),
            pct_or_dash(te.player_ability),
            l(lang, "Adesão", "Player Buy-In"),
            pct_or_dash(te.player_buy_in),
            l(lang, "Próximo Jogo", "Next Match Info"),
            pct_or_dash(te.next_match_info),
            l(lang, "Complexidade", "Complexity"),
            pct_or_dash(te.complexity),
        );
        col = col.child(div().text_xs().text_color(muted_fg).child(summary));
        let cliff_areas: Vec<String> = te
            .tu_areas
            .iter()
            .filter(|&&(_, pct)| pct < 41)
            .map(|&(k, pct)| format!("{} ({pct}%)", area_display(k, lang)))
            .collect();
        if !cliff_areas.is_empty() {
            col = col.child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(badge_pill(
                        l(lang, "<41% crítico (motor)", "<41% engine cliff"),
                        BadgeTone::Crit,
                        cx,
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(cliff_areas.join(", ")),
                    ),
            );
        }
        for line in &te.feedback {
            col = col.child(
                div()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(format!("· {line}")),
            );
        }
    }
    col.into_any_element()
}

pub(super) fn render_week_card(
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

    let any_busy = app.training_ui.bridge_running || app.state.training_season_busy;
    let apply_week_btn = fm_button(
        app,
        "training-apply-week",
        l(lang, "Aplicar Semana no FM", "Apply Week in FM"),
        l(
            lang,
            "Lê o calendário do FM27 (com alternativa da vista geral de 2 semanas) e aplica a próxima semana editável com confirmação.",
            "Reads FM27's live calendar (with 2-week overview fallback) and applies the next editable week with read-back confirmation.",
        ),
        any_busy,
        spawn_apply_week,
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

pub(super) fn render_rest_card(
    app: &ArchitectApp,
    plan: &OptimizedTrainingPlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let rules_for_btn = plan.rest_rules.clone();
    let any_busy = app.training_ui.bridge_running || app.state.training_season_busy;
    let apply_rest_btn = fm_button(
        app,
        "training-apply-rest",
        l(lang, "Aplicar Descanso no FM", "Apply Rest in FM"),
        l(
            lang,
            "Define os 5 escalões de intensidade de descanso no FM27.",
            "Applies all 5 rest/condition intensity tiers in FM27.",
        ),
        any_busy,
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
                        "Regra de ZaZ: dupla intensidade com boa ou excelente condição, descanso abaixo disso (a app limita a normal com pressão extrema e plantel propenso a lesões).",
                        "ZaZ's rule: Double Intensity at good or excellent condition, rest below it (the app caps at Normal for extreme pressing with an injury-prone squad).",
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

pub(super) fn render_coaches_card(
    app: &ArchitectApp,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let any_busy = app.training_ui.bridge_running || app.state.training_season_busy;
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
        any_busy,
        spawn_scan_coaches,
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
            any_busy,
            spawn_apply_coaches,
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

/// The recommended focus against FM's current one, the attributes to watch, and why.
fn render_focus_cell(
    rec: &IndividualTrainingRec,
    live_training: &HashMap<String, LivePlayerTraining>,
    lang: Lang,
    cx: &App,
) -> impl IntoElement {
    let mut chips = div().h_flex().flex_wrap().gap_1();
    for &(attr, val) in &rec.focus_attrs {
        chips = chips.child(attr_chip(attr_name(attr, lang), val as f32, cx));
    }
    div()
        .v_flex()
        .flex_1()
        .min_w(px(160.0))
        .gap(px(3.0))
        .child(
            div()
                .text_xs()
                .font_semibold()
                .text_color(cx.theme().foreground)
                .truncate()
                .child(focus_label(rec, live_training, lang)),
        )
        .child(chips)
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(rec.reason.clone()),
        )
        .when_some(rec.feedback_note.as_ref(), |d, note| {
            d.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().warning)
                    .child(note.clone()),
            )
        })
        .when_some(rec.dev_advice.as_ref(), |d, adv| {
            d.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().primary)
                    .child(adv.clone()),
            )
        })
}

pub(super) fn render_indiv_card(
    app: &ArchitectApp,
    plan: &OptimizedTrainingPlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let squad = &app.state.squad;
    let full_squad = app.training_ui.full_squad;
    let live_training = &app.training_ui.live_training;
    let has_live = !live_training.is_empty();
    let changes_only = has_live && app.training_ui.focus_changes_only;
    let IndividualScope { visible, to_change, unread, is_empty } =
        individual_scope(plan, full_squad, changes_only, live_training);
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
    let changes_btn = has_live.then(|| {
        Button::new("training-focus-changes")
            .xsmall()
            .toggle_style(changes_only)
            .label(format!("{} ({to_change})", l(lang, "Treino a mudar", "Training changes")))
            .on_click(cx.listener(|this, _, _, cx| {
                this.training_ui.focus_changes_only = !this.training_ui.focus_changes_only;
                cx.notify();
            }))
    });
    let any_busy = app.training_ui.bridge_running || app.state.training_season_busy;
    let refresh_btn = fm_button(
        app,
        "training-refresh-focus",
        l(lang, "Atualizar do FM", "Refresh from FM"),
        l(
            lang,
            "Lê os atributos, o treino atual e as queixas de cada jogador no FM27 e recalcula o treino. Repete quando um jogador se queixar do treino; as queixas só são lidas com o FM em inglês.",
            "Reads each player's attributes, current training and complaints from FM27 and recalculates the training. Repeat it when a player complains about training; complaints are only read with FM in English.",
        ),
        any_busy,
        spawn_refresh_squad_from_fm,
        cx,
    );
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
            any_busy,
            move |this, cx| {
                spawn_apply_individual(this, visible_owned.clone(), squad_owned.clone(), cx);
            },
            cx,
        )
    });

    let empty_cta_btn = if is_empty {
        if squad.len() >= 11 {
            Some(
                Button::new("training-auto-xi")
                    .primary()
                    .small()
                    .label(l(lang, "Escolher XI automaticamente", "Auto-pick XI"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        auto_pick_xi(&mut this.state.tactic, &this.state.squad, this.state.fit_mode);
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
                .child(scope_all_btn)
                .when_some(changes_btn, |d, btn| d.child(btn)),
        )
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(refresh_btn)
                .when_some(apply_indiv_btn, |d, btn| d.child(btn)),
        );

    indiv_body = indiv_body.child(controls);

    if visible.is_empty() && !is_empty {
        indiv_body = indiv_body.child(
            div()
                .text_xs()
                .text_color(muted_fg)
                .child(no_changes_text(unread, lang)),
        );
    } else if is_empty {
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
            let (int_lbl, int_tone) = individual_intensity_badge(rec.intensity, lang);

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
                    .child(render_focus_cell(rec, live_training, lang, cx))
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

pub(super) fn render_mentoring_card(
    app: &ArchitectApp,
    plan: &OptimizedTrainingPlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let any_busy = app.training_ui.bridge_running || app.state.training_season_busy;
    let apply_mentoring_btn = fm_button(
        app,
        "training-apply-mentoring",
        l(lang, "Aplicar Mentoria no FM", "Apply Mentoring in FM"),
        l(
            lang,
            "Cria ou atualiza os grupos de mentoria ativos no FM27 (e apaga os extras).",
            "Creates or updates active mentoring groups in FM27 (and deletes extras).",
        ),
        any_busy,
        spawn_apply_mentoring,
        cx,
    );
    let ready = bridge_ready(&app.state.bridge_status);
    let delete_tip = if ready {
        l(
            lang,
            "Apaga os grupos de mentoria ativos no FM27 (abra Treino › Mentoria uma vez se o FM27 ocultar a lista).",
            "Deletes active mentoring groups in FM27 (open Training › Mentoring once if FM27 hides the list).",
        )
        .to_string()
    } else {
        bridge_off_reason(&app.state.bridge_status, lang).to_string()
    };
    let delete_mentoring_btn = Button::new("training-delete-mentoring")
        .small()
        .outline()
        .label(l(lang, "Apagar no FM", "Delete in FM"))
        .loading(any_busy)
        .tooltip(delete_tip)
        .on_click(cx.listener(|this, _, _, cx| {
            if bridge_ready(&this.state.bridge_status) {
                spawn_delete_mentoring(this, cx);
            } else {
                this.section = NavSection::Settings;
                cx.notify();
            }
        }));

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
                        "Grupos de 3 por setor (o FM27 exige exatamente 3; a app usa 1 mentor + 2 jovens), por Profissionalismo e Determinação; Controvérsia alta fica de fora.",
                        "Unit-based groups of 3 (FM27 requires exactly 3; the app uses 1 mentor + 2 mentees), scored by Professionalism and Determination; high Controversy is kept out.",
                    )),
            )
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(delete_mentoring_btn)
                    .child(apply_mentoring_btn),
            ),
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
                        "Veteranos excluídos por baixa Determinação, Profissionalismo ou Controvérsia alta",
                        "Veterans excluded for low Determination, low Professionalism or high Controversy",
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


