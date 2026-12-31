use super::*;
use crate::state::NavSection;
use crate::views::fm_bridge_ui::{bridge_off_reason, bridge_ready, fm_button};
use crate::widgets::common::{
    badge_pill, collapsible_card, with_alpha,
    BadgeTone, ToggleStyle, RADIUS,
};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::Disableable;
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use std::rc::Rc;
use ta_core::data::l;
use ta_core::planning::training::plan_season_schedules;
use ta_core::planning::suggest_friendly_days;
use ta_core::types::{
    BridgeSeasonScan, Lang, OptimizedTrainingPlan,
    ScheduleMode, SeasonWeekPlan, TrainingScheduleTemplate, TrainingTeam,
};


pub(super) fn render_friendly_days(
    app: &ArchitectApp,
    scan: &BridgeSeasonScan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let muted_fg = cx.theme().muted_foreground;
    let FriendlySettings { count, gap } = app.training_ui.friendlies;
    let (days, missing) = suggest_friendly_days(scan, count, gap);
    let stepper = |id: &'static str, minus: bool, step: fn(&mut FriendlySettings, i64)| {
        Button::new(id)
            .ghost()
            .xsmall()
            .label(if minus { "−" } else { "+" })
            .on_click(cx.listener(move |this, _, _, cx| {
                step(&mut this.training_ui.friendlies, if minus { -1 } else { 1 });
                cx.notify();
            }))
    };
    fn step_count(s: &mut FriendlySettings, d: i64) {
        s.count = (s.count as i64 + d).clamp(1, 8) as usize;
    }
    fn step_gap(s: &mut FriendlySettings, d: i64) {
        s.gap = (s.gap + d).clamp(2, 10);
    }
    let list = if days.is_empty() {
        l(lang, "nenhum dia livre", "no free day").to_string()
    } else {
        days.join(" · ")
    };
    let note = match (lang, missing) {
        (_, 0) => String::new(),
        (Lang::Pt, n) => format!(" ({n} não cabem)"),
        (Lang::En, n) => format!(" ({n} don't fit)"),
    };
    let partial_note = (!scan.is_complete).then(|| {
        l(
            lang,
            "Época só parcialmente analisada: as sugestões podem ignorar jogos por analisar.",
            "Season only partly scanned: suggestions may miss unscanned matches.",
        )
    });
    div()
        .h_flex()
        .flex_wrap()
        .items_center()
        .gap_1()
        .text_xs()
        .text_color(muted_fg)
        .child(l(
            lang,
            "Particulares a marcar no FM (equipa principal):",
            "Friendlies to book in FM (first team):",
        ))
        .child(stepper("training-friendly-less", true, step_count))
        .child(format!("{count}"))
        .child(stepper("training-friendly-more", false, step_count))
        .child(l(lang, "· intervalo", "· gap"))
        .child(stepper("training-friendly-gap-less", true, step_gap))
        .child(format!("{gap}d"))
        .child(stepper("training-friendly-gap-more", false, step_gap))
        .child(format!("→ {list}{note}"))
        .children(partial_note)
}


pub(super) fn season_team_pills(app: &ArchitectApp, lang: Lang, cx: &mut Context<ArchitectApp>) -> Div {
    let mut row = div().h_flex().items_center().gap_1();
    for (idx, (team, label)) in [
        (
            TrainingTeam::First,
            l(lang, "Equipa principal", "First team"),
        ),
        (TrainingTeam::Youth, l(lang, "Juniores", "Youth team")),
    ]
    .into_iter()
    .enumerate()
    {
        let mut button = Button::new(("training-season-team", idx))
            .xsmall()
            .toggle_style(app.training_ui.season_team == team)
            .label(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.training_ui.season_team = team;
                cx.notify();
            }));
        if team == TrainingTeam::Youth {
            button = button.tooltip(l(
                lang,
                "Juniores: aplica horários nativos do FM à equipa de juniores do clube, mesmo com o treino delegado na equipa técnica de formação (que continua responsável).",
                "Youth team: applies native FM schedules to the club's youth team, even when its training is delegated to the youth staff (who stay in charge).",
            ));
        }
        row = row.child(button);
    }
    row
}


pub(super) fn render_week_type_selector(
    app: &ArchitectApp,
    templates: &[TrainingScheduleTemplate],
    mode: ScheduleMode,
    cell_idx: usize,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;
    let muted_bg = cx.theme().muted;

    let resolved = resolve_template_for_mode(templates, &app.state.season_schedule_rules, mode);
    let current_id = resolved
        .map(|t| t.id.clone())
        .unwrap_or_else(|| app.state.season_schedule_rules.get(mode).to_string());
    let full_name = resolved
        .map(|t| t.name.clone())
        .unwrap_or_else(|| current_id.clone());
    let current_name = truncate_label(&full_name, 28);

    let (src_lbl, src_tone) = resolved
        .map(|t| source_badge(t.source, lang))
        .unwrap_or((l(lang, "Predef.", "Preset"), BadgeTone::Muted));
    let (scp_lbl, scp_tone) = resolved
        .map(|t| scope_badge(t, lang))
        .unwrap_or((l(lang, "Janela Calendário", "Calendar Window"), BadgeTone::Muted));

    let tpls_prev = templates.to_vec();
    let cur_prev = current_id.clone();
    let prev_btn = Button::new(("season-rule-prev", cell_idx))
        .outline()
        .xsmall()
        .label("‹")
        .tooltip(l(lang, "Horário anterior", "Previous schedule"))
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(next_id) = step_template_for_mode(&tpls_prev, &cur_prev, mode, false) {
                this.state.season_schedule_rules.set(mode, next_id);
                this.state.persist();
                cx.notify();
            }
        }));

    let tpls_next = templates.to_vec();
    let cur_next = current_id.clone();
    let next_btn = Button::new(("season-rule-next", cell_idx))
        .outline()
        .xsmall()
        .label("›")
        .tooltip(l(lang, "Horário seguinte", "Next schedule"))
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(next_id) = step_template_for_mode(&tpls_next, &cur_next, mode, true) {
                this.state.season_schedule_rules.set(mode, next_id);
                this.state.persist();
                cx.notify();
            }
        }));

    let menu_items: Vec<(String, String, bool)> = templates
        .iter()
        .map(|tpl| {
            let (s_lbl, _) = source_badge(tpl.source, lang);
            let label = format!("[{s_lbl}] {}", tpl.name);
            (tpl.id.clone(), label, tpl.id == current_id)
        })
        .collect();
    let menu_items_rc = Rc::new(menu_items);
    let entity = cx.entity();

    let picker_btn = Button::new(("season-rule-pick", cell_idx))
        .outline()
        .xsmall()
        .w_full()
        .min_w_0()
        .justify_between()
        .dropdown_caret(true)
        .label(current_name)
        .tooltip(full_name)
        .dropdown_menu(move |mut menu, _, _| {
            menu = menu.scrollable(true).max_h(px(360.0)).min_w(px(260.0));
            for (tpl_id, label, checked) in menu_items_rc.iter() {
                let entity = entity.clone();
                let id_owned = tpl_id.clone();
                menu = menu.item(
                    PopupMenuItem::new(label.clone())
                        .checked(*checked)
                        .on_click(move |_, _, cx| {
                            let id_val = id_owned.clone();
                            entity.update(cx, |this, cx| {
                                this.state.season_schedule_rules.set(mode, id_val);
                                this.state.persist();
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        });

    div()
        .v_flex()
        .flex_1()
        .min_w(px(280.0))
        .gap(px(6.0))
        .p_2()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(border)
        .bg(with_alpha(muted_bg, 0.55))
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(fg)
                        .child(week_type_label(mode, lang)),
                )
                .child(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .child(badge_pill(src_lbl, src_tone, cx))
                        .child(badge_pill(scp_lbl, scp_tone, cx)),
                ),
        )
        .child(
            div()
                .h_flex()
                .items_center()
                .gap_1()
                .w_full()
                .min_w_0()
                .child(prev_btn)
                .child(div().flex_1().min_w_0().child(picker_btn))
                .child(next_btn),
        )
        .when(resolved.is_none(), |d| {
            d.child(
                div()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(l(lang, "Sem modelos disponíveis", "No templates available")),
            )
        })
        .into_any_element()
}

pub(super) fn render_season_planner_card(
    app: &ArchitectApp,
    plan: &OptimizedTrainingPlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let any_busy = app.training_ui.bridge_running || app.state.training_season_busy;
    let templates = app.state.combined_schedule_templates(plan);

    let season_plan: Vec<SeasonWeekPlan> = app
        .state
        .training_season_scan
        .as_ref()
        .map(|scan| {
            let end_date = derive_season_end_date(scan);
            plan_season_schedules(
                &scan.current_date,
                &end_date,
                &scan.fixtures,
                &app.state.season_schedule_rules,
                &templates,
            )
        })
        .unwrap_or_default();

    let scan_btn = fm_button(
        app,
        "training-scan-season",
        l(
            lang,
            "Analisar Horários e Jogos FM",
            "Scan FM Schedules & Fixtures",
        ),
        l(
            lang,
            "Lê os horários do FM27 (personalizados e predefinidos) e os jogos da época.",
            "Reads FM27's custom & built-in training schedules and season fixtures.",
        ),
        any_busy,
        spawn_scan_season_schedules,
        cx,
    );

    let import_fmf_btn = fm_button(
        app,
        "training-import-fmf",
        l(lang, "Importar .fmf para o FM", "Import All .fmf to FM"),
        l(
            lang,
            "Procura automaticamente ficheiros .fmf na pasta schedules/ do FM27 e importa em lote todos os horários ainda não carregados (se o carregador do FM27 ainda não estiver ativo, usa a janela aberta Treino › Horários › Personalizado › Carregar; plugin 0.4.3+).",
            "Automatically scans FM27's schedules/ folder and batch-imports all .fmf schedules not yet loaded (falls back to the open Training › Schedules › Custom › Load popup if FM27's loader isn't active yet; plugin 0.4.3+).",
        ),
        any_busy,
        spawn_batch_import_fmf_schedules,
        cx,
    );

    let import_btn = Button::new("training-import-json")
        .outline()
        .small()
        .label(l(lang, "Importar JSON", "Import JSON"))
        .tooltip(l(
            lang,
            "Importa modelos de horários semanais (7×3) de um ficheiro JSON.",
            "Import weekly training schedule templates (7×3 grid) from a JSON file.",
        ))
        .on_click(cx.listener(|this, _, _, cx| import_schedules_from_json(this, cx)));

    let plan_for_export = plan.clone();
    let export_btn = Button::new("training-export-json")
        .outline()
        .small()
        .label(l(lang, "Exportar JSON", "Export JSON"))
        .tooltip(l(
            lang,
            "Exporta horários em grelha (importados e predefinições App Meta) para JSON.",
            "Export grid-backed schedules (imported and App Meta presets) to JSON.",
        ))
        .on_click(cx.listener(move |this, _, _, cx| {
            export_schedules_to_json(this, &plan_for_export, cx);
        }));

    let blueprint_on = app.state.season_schedule_rules.freedom78_blueprint;
    let blueprint_btn = Button::new("training-freedom78-blueprint")
        .outline()
        .small()
        .label(match (lang, blueprint_on) {
            (Lang::Pt, true) => "Plano Freedom78: ligado",
            (Lang::Pt, false) => "Plano Freedom78: desligado",
            (Lang::En, true) => "Freedom78 plan: on",
            (Lang::En, false) => "Freedom78 plan: off",
        })
        .toggle_style(blueprint_on)
        .tooltip(l(
            lang,
            "Escolhe o horário de cada semana dos 44 horários Freedom78 (FMPortugal): pré-época W3 ou W4 (W1 e W2 são só treino físico e recuperação), fase pela data (Desenvolvimento, Consolidação, Reta Final), tema 1→4 em ciclo e variante pelos jogos da semana. Precisa dos .fmf importados no FM; as regras abaixo cobrem as semanas sem horário Freedom78.",
            "Picks each week from Freedom78's 44 schedules (FMPortugal): preseason W3 or W4 (W1 and W2 are only fitness and recovery work), phase from the date (Development, Consolidation, Run-In), theme cycling 1→4, and variant from the week's fixtures. Needs the .fmf files imported in FM; the rules below cover weeks with no Freedom78 schedule.",
        ))
        .on_click(cx.listener(|this, _, _, cx| {
            let rules = &mut this.state.season_schedule_rules;
            rules.freedom78_blueprint = !rules.freedom78_blueprint;
            this.state.persist();
            cx.notify();
        }));

    let ready = bridge_ready(&app.state.bridge_status);
    let can_apply_season = ready && !season_plan.is_empty();
    let season_plan_for_btn = season_plan.clone();
    let templates_for_btn = templates.clone();
    let apply_season_tip = if !ready {
        bridge_off_reason(&app.state.bridge_status, lang).to_string()
    } else if season_plan.is_empty() {
        l(
            lang,
            "Analise primeiro os horários e jogos do FM27 para gerar as semanas da época.",
            "Scan FM27 schedules and fixtures first to generate the season weeks.",
        )
        .to_string()
    } else {
        l(
            lang,
            "Aplica o horário escolhido a cada semana da época no FM27.",
            "Applies the chosen schedule to each planned week of the season in FM27.",
        )
        .to_string()
    };

    let apply_season_btn = Button::new("training-apply-season")
        .small()
        .label(format!(
            "● {}",
            l(lang, "Aplicar Época no FM", "Apply All Season in FM")
        ))
        .toggle_style(can_apply_season)
        .loading(app.state.training_season_busy)
        .disabled(any_busy || (ready && season_plan.is_empty()))
        .tooltip(apply_season_tip)
        .on_click(cx.listener(move |this, _, _, cx| {
            if !bridge_ready(&this.state.bridge_status) {
                this.section = NavSection::Settings;
                cx.notify();
                return;
            }
            spawn_apply_season_schedules(
                this,
                season_plan_for_btn.clone(),
                templates_for_btn.clone(),
                cx,
            );
        }));

    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;
    let muted_bg = cx.theme().muted;
    let warning = cx.theme().warning;

    let actions_row = div()
        .h_flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .w_full()
        .min_w_0()
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(scan_btn)
                .child(import_fmf_btn)
                .child(blueprint_btn)
                .child(import_btn)
                .child(export_btn),
        )
        .child(
            div()
                .h_flex()
                .items_center()
                .gap_1()
                .child(season_team_pills(app, lang, cx))
                .child(apply_season_btn),
        );

    let rules_grid = div()
        .v_flex()
        .w_full()
        .min_w_0()
        .gap_2()
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_stretch()
                .gap_2()
                .child(render_week_type_selector(
                    app,
                    &templates,
                    ScheduleMode::PreSeason,
                    0,
                    lang,
                    cx,
                ))
                .child(render_week_type_selector(
                    app,
                    &templates,
                    ScheduleMode::NoMatch,
                    1,
                    lang,
                    cx,
                )),
        )
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_stretch()
                .gap_2()
                .child(render_week_type_selector(
                    app,
                    &templates,
                    ScheduleMode::OneMatch,
                    2,
                    lang,
                    cx,
                ))
                .child(render_week_type_selector(
                    app,
                    &templates,
                    ScheduleMode::TwoMatches,
                    3,
                    lang,
                    cx,
                )),
        );

    let mut body = div()
        .v_flex()
        .w_full()
        .min_w_0()
        .gap_3()
        .child(actions_row)
        .when(app.training_ui.season_team == TrainingTeam::Youth, |d| {
            d.child(
                div()
                    .w_full()
                    .min_w_0()
                    .px_2()
                    .py_1()
                    .rounded(px(RADIUS))
                    .border_1()
                    .border_color(border)
                    .bg(with_alpha(muted_bg, 0.7))
                    .text_xs()
                    .text_color(muted_fg)
                    .child(l(
                        lang,
                        "Formação (EBFM/Cleon): replique a forma da equipa principal para familiaridade, mas priorize horários físicos/bola em vez de preparação tática.",
                        "Youth pipeline (EBFM/Cleon): mirror the first-team shape for familiarity, but prioritize physical/ball-work schedules over tactical prep.",
                    )),
            )
        })
        .when_some(app.state.training_season_status.as_ref(), |d, status| {
            let is_err = app.training_ui.season_status_is_err;
            d.child(
                div()
                    .w_full()
                    .min_w_0()
                    .px_2()
                    .py_1()
                    .rounded(px(RADIUS))
                    .border_1()
                    .border_color(if is_err { warning } else { border })
                    .bg(if is_err { with_alpha(warning, 0.14) } else { muted_bg })
                    .text_xs()
                    .text_color(fg)
                    .child(status.clone()),
            )
        })
        .child(rules_grid);

    if let Some(scan) = app.state.training_season_scan.as_ref() {
        let mut pre_cnt = 0usize;
        let mut no_cnt = 0usize;
        let mut one_cnt = 0usize;
        let mut two_cnt = 0usize;
        for wk in &season_plan {
            match wk.mode {
                ScheduleMode::PreSeason => pre_cnt += 1,
                ScheduleMode::NoMatch => no_cnt += 1,
                ScheduleMode::OneMatch => one_cnt += 1,
                ScheduleMode::TwoMatches => two_cnt += 1,
            }
        }

        let summary_text = match lang {
            Lang::Pt => format!(
                "{} semanas: {} Pré-Época · {} Sem Jogo · {} 1 Jogo · {} 2+ Jogos",
                season_plan.len(),
                pre_cnt,
                no_cnt,
                one_cnt,
                two_cnt
            ),
            Lang::En => format!(
                "{} weeks: {} Pre-Season · {} No Match · {} 1-Match · {} 2-Match",
                season_plan.len(),
                pre_cnt,
                no_cnt,
                one_cnt,
                two_cnt
            ),
        };

        let override_count = app.state.season_schedule_rules.week_overrides.len();

        let mut table_box = div()
            .v_flex()
            .w_full()
            .min_w_0()
            .rounded(px(RADIUS))
            .border_1()
            .border_color(border);

        if season_plan.is_empty() {
            table_box = table_box.child(
                div()
                    .p_2()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(l(
                        lang,
                        "Nenhuma semana planeada: abra Calendário/Jogos no FM27 e volte a analisar.",
                        "No weeks planned yet: open Schedule/Fixtures in FM27 and rescan.",
                    )),
            );
        } else {
            table_box = table_box.child(
                div()
                    .h_flex()
                    .w_full()
                    .min_w_0()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .pl_2()
                    .pr(px(14.0))
                    .py(px(5.0))
                    .bg(with_alpha(muted_bg, 0.7))
                    .border_b_1()
                    .border_color(border)
                    .text_xs()
                    .font_semibold()
                    .text_color(muted_fg)
                    .child(div().w(px(82.0)).flex_shrink_0().child(l(lang, "Semana", "Week")))
                    .child(div().w(px(64.0)).flex_shrink_0().child(l(lang, "Tipo", "Type")))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(l(lang, "Jogos", "Fixtures")),
                    )
                    .child(
                        div()
                            .w(px(210.0))
                            .flex_shrink_0()
                            .child(l(lang, "Horário da Semana", "Week Schedule")),
                    )
                    .child(div().w(px(62.0)).flex_shrink_0().child("")),
            );

            let mut rows = div().v_flex().w_full().min_w_0();
            let row_menu_items: Rc<Vec<(String, String)>> = Rc::new(
                templates
                    .iter()
                    .map(|tpl| {
                        let (s_lbl, _) = source_badge(tpl.source, lang);
                        (tpl.id.clone(), format!("[{s_lbl}] {}", tpl.name))
                    })
                    .collect(),
            );
            let entity = cx.entity();
            let reset_lbl: SharedString = l(
                lang,
                "Repor regra predefinida",
                "Reset to default rule",
            )
            .into();

            for (idx, wk) in season_plan.iter().enumerate() {
                let (m_lbl, m_tone) = week_mode_short_badge(wk.mode, lang);
                let match_summary = if wk.match_labels.is_empty() {
                    "—".to_string()
                } else {
                    wk.match_labels.join(" · ")
                };

                let is_overridden = wk.is_overridden;
                let active_tpl_id = wk.template_id.clone();
                let raw_btn_lbl = if is_overridden {
                    format!("★ {}", wk.template_name)
                } else {
                    wk.template_name.clone()
                };
                let btn_lbl = truncate_label(&raw_btn_lbl, 22);
                let picker_tip = if is_overridden {
                    match lang {
                        Lang::Pt => {
                            format!("{} (exceção semanal — clique para alterar ou repor)", wk.template_name)
                        }
                        Lang::En => {
                            format!("{} (week override — click to change or reset)", wk.template_name)
                        }
                    }
                } else {
                    wk.template_name.clone()
                };

                let menu_items_rc = row_menu_items.clone();
                let entity_for_row = entity.clone();
                let week_start_for_menu = wk.week_start.clone();
                let reset_lbl_row = reset_lbl.clone();

                let week_picker_btn = Button::new(("season-week-pick", idx))
                    .outline()
                    .xsmall()
                    .w_full()
                    .min_w_0()
                    .justify_between()
                    .dropdown_caret(true)
                    .label(btn_lbl)
                    .when(is_overridden, |b| {
                        b.border_color(warning).bg(with_alpha(warning, 0.12))
                    })
                    .tooltip(picker_tip)
                    .dropdown_menu(move |mut menu, _, _| {
                        menu = menu.scrollable(true).max_h(px(360.0)).min_w(px(260.0));
                        if is_overridden {
                            let entity_reset = entity_for_row.clone();
                            let ws_reset = week_start_for_menu.clone();
                            menu = menu
                                .item(PopupMenuItem::new(reset_lbl_row.clone()).on_click(
                                    move |_, _, cx| {
                                        let ws = ws_reset.clone();
                                        entity_reset.update(cx, |this, cx| {
                                            this.state
                                                .season_schedule_rules
                                                .clear_week_override(&ws);
                                            this.state.persist();
                                            cx.notify();
                                        });
                                    },
                                ))
                                .separator();
                        }
                        for (tpl_id, label) in menu_items_rc.iter() {
                            let entity_pick = entity_for_row.clone();
                            let ws_pick = week_start_for_menu.clone();
                            let id_owned = tpl_id.clone();
                            let checked = *tpl_id == active_tpl_id;
                            menu = menu.item(
                                PopupMenuItem::new(label.clone())
                                    .checked(checked)
                                    .on_click(move |_, _, cx| {
                                        let ws = ws_pick.clone();
                                        let id_val = id_owned.clone();
                                        entity_pick.update(cx, |this, cx| {
                                            this.state
                                                .season_schedule_rules
                                                .set_week_override(ws, id_val);
                                            this.state.persist();
                                            cx.notify();
                                        });
                                    }),
                            );
                        }
                        menu
                    });

                let apply_week_tip = if !ready {
                    bridge_off_reason(&app.state.bridge_status, lang).to_string()
                } else {
                    match lang {
                        Lang::Pt => format!(
                            "Aplicar {} apenas na semana {} no FM27.",
                            wk.template_name, wk.week_start
                        ),
                        Lang::En => format!(
                            "Apply {} to week {} only in FM27.",
                            wk.template_name, wk.week_start
                        ),
                    }
                };
                let wk_for_apply = wk.clone();
                let templates_for_apply = templates.clone();
                let apply_week_btn = Button::new(("season-week-apply", idx))
                    .xsmall()
                    .w_full()
                    .label(l(lang, "Aplicar", "Apply"))
                    .toggle_style(ready)
                    .disabled(any_busy)
                    .tooltip(apply_week_tip)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !bridge_ready(&this.state.bridge_status) {
                            this.section = NavSection::Settings;
                            cx.notify();
                            return;
                        }
                        spawn_apply_single_season_week(
                            this,
                            wk_for_apply.clone(),
                            templates_for_apply.clone(),
                            cx,
                        );
                    }));

                rows = rows.child(
                    div()
                        .h_flex()
                        .w_full()
                        .min_w_0()
                        .h(px(32.0))
                        .flex_shrink_0()
                        .items_center()
                        .gap_2()
                        .pl_2()
                        .pr(px(14.0))
                        .when(idx > 0, |d| d.border_t_1().border_color(border))
                        .when(is_overridden, |d| d.bg(with_alpha(warning, 0.06)))
                        .child(
                            div()
                                .w(px(82.0))
                                .flex_shrink_0()
                                .text_xs()
                                .font_semibold()
                                .text_color(fg)
                                .child(wk.week_start.clone()),
                        )
                        .child(
                            div()
                                .w(px(64.0))
                                .flex_shrink_0()
                                .h_flex()
                                .child(badge_pill(m_lbl, m_tone, cx)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(muted_fg)
                                .truncate()
                                .child(match_summary),
                        )
                        .child(
                            div()
                                .w(px(210.0))
                                .flex_shrink_0()
                                .child(week_picker_btn),
                        )
                        .child(
                            div()
                                .w(px(62.0))
                                .flex_shrink_0()
                                .child(apply_week_btn),
                        ),
                );
            }

            let list_h = ((season_plan.len() as f32) * 32.0 + 4.0).clamp(44.0, 288.0);
            table_box = table_box.child(
                rows.h(px(list_h))
                    .overflow_y_scrollbar()
                    .id("training-season-weeks-list"),
            );
        }

        let apply_all_weeks_plan = season_plan.clone();
        let apply_all_weeks_tpls = templates.clone();
        let apply_all_weeks_btn = Button::new("training-apply-all-weeks-table")
            .xsmall()
            .label(match lang {
                Lang::Pt => format!("Aplicar Todas ({})", season_plan.len()),
                Lang::En => format!("Apply All ({})", season_plan.len()),
            })
            .toggle_style(can_apply_season)
            .loading(app.state.training_season_busy)
            .disabled(any_busy || (ready && season_plan.is_empty()))
            .tooltip(l(
                lang,
                "Aplica os horários planeados (incluindo exceções semanais) a todas as semanas listadas no FM27.",
                "Applies all listed weekly schedules (including per-week overrides) to FM27.",
            ))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !bridge_ready(&this.state.bridge_status) {
                    this.section = NavSection::Settings;
                    cx.notify();
                    return;
                }
                spawn_apply_season_schedules(
                    this,
                    apply_all_weeks_plan.clone(),
                    apply_all_weeks_tpls.clone(),
                    cx,
                );
            }));

        body = body
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(fg)
                            .child(summary_text),
                    )
                    .child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .when(override_count > 0, |d| {
                                d.child(
                                    Button::new("training-clear-week-overrides")
                                        .ghost()
                                        .xsmall()
                                        .label(match lang {
                                            Lang::Pt => {
                                                format!("Limpar exceções ({override_count})")
                                            }
                                            Lang::En => {
                                                format!("Clear overrides ({override_count})")
                                            }
                                        })
                                        .tooltip(l(
                                            lang,
                                            "Remove todas as exceções semanais e repõe as regras por tipo de semana.",
                                            "Clears all per-week overrides and reverts every week to its default week-type rule.",
                                        ))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.state
                                                .season_schedule_rules
                                                .clear_all_week_overrides();
                                            this.state.persist();
                                            cx.notify();
                                        })),
                                )
                            })
                            .when(!season_plan.is_empty(), |d| d.child(apply_all_weeks_btn))
                            .when(!scan.is_complete, |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(muted_fg)
                                        .child(l(
                                            lang,
                                            "Dica: abra Calendário / Jogos no FM27 uma vez e volte a analisar para a época completa.",
                                            "Tip: open Schedule/Fixtures in FM27 once and rescan for full season.",
                                        )),
                                )
                            }),
                    ),
            )
            .child(render_friendly_days(app, scan, lang, cx))
            .child(table_box);
    } else {
        body = body.child(
            div()
                .p_2()
                .rounded(px(RADIUS))
                .border_1()
                .border_color(border)
                .bg(with_alpha(muted_bg, 0.4))
                .text_xs()
                .text_color(muted_fg)
                .child(l(
                    lang,
                    "Clique em \"Analisar Horários e Jogos FM\" (com Calendário / Jogos aberto no FM27 para ler toda a época), \"Importar .fmf para o FM\" (procura automaticamente na pasta schedules/ do FM27 ou no diálogo Treino › Horários › Personalizado › Carregar aberto) ou em \"Importar JSON\" para adicionar horários personalizados.",
                    "Click \"Scan FM Schedules & Fixtures\" (with Schedule / Fixtures open in FM27 to scan the whole season), \"Import All .fmf to FM\" (automatically scans FM27's schedules/ folder or the open Training › Schedules › Custom › Load popup) or \"Import JSON\" to add custom schedules.",
                )),
        );
    }

    collapsible_card(
        "training-card-season",
        l(
            lang,
            "Planeamento da Época e Biblioteca de Horários",
            "Season Schedule Planner & Library",
        ),
        None,
        app.state.is_panel_collapsed("training-season"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("training-season");
            cx.notify();
        }),
        body,
        cx,
    )
    .into_any_element()
}

