use super::*;
use crate::state::{NavSection, TacticTab, ToastKind};
use crate::widgets::common::{
    badge_pill, collapsible_card, page_title,
    pal, panel, panel_title,
    BadgeTone, RADIUS,
};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use ta_core::data::{
    l, pt_terms, t, ti_by_key, ti_name, ti_opt_name, ti_val,
};
use ta_core::engine::insights::opponent_report;
use ta_core::types::Lang;


pub fn render_team_opponent(app: &ArchitectApp, cx: &mut Context<ArchitectApp>) -> impl IntoElement {
    let lang = app.state.lang;
    let theme = cx.theme();
    let opp = &app.state.opponent;
    let squad = &app.state.squad;
    let tactic = &app.state.tactic;

    if opp.is_empty() {
        let left_card = panel(cx)
            .flex_1()
            .min_w(px(300.0))
            .gap_3()
            .child(page_title(l(lang, "Relatório do adversário", "Opponent report"), cx))
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(l(
                        lang,
                        "Carregue o plantel do próximo adversário para comparar 9 setores com o seu XI, identificar os 3 mais perigosos e aplicar ajustes com 1 clique.",
                        "Load your next opponent's squad to compare 9 units against your XI, highlight their 3 biggest threats, and apply tactical adjustments in 1 click.",
                    )),
            )
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("opp-empty-fm")
                            .primary()
                            .small()
                            .label(l(lang, "Próximo adversário do FM", "Next opponent from FM"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                spawn_next_opponent_from_fm(this, cx);
                            })),
                    )
                    .child(
                        Button::new("opp-empty-file")
                            .outline()
                            .small()
                            .label(l(
                                lang,
                                "Escolher ficheiro do adversário (CSV/HTML)",
                                "Import opponent file (CSV/HTML)",
                            ))
                            .on_click(cx.listener(|this, _, _, cx| {
                                import_squad_from_picker(this, true, cx);
                            })),
                    ),
            );

        let bullets = [
            l(
                lang,
                "• Velocidade e jogo aéreo dos centrais deles contra os seus avançados.",
                "• Their centre-backs' pace and aerial strength vs your forwards.",
            ),
            l(
                lang,
                "• Laterais, criação no meio-campo, pressão, extremos, finalização e ataque aéreo.",
                "• Full-backs, midfield creativity, pressing, wingers, finishing, and aerial attack.",
            ),
            l(
                lang,
                "• Os 3 jogadores mais perigosos e as instruções de adversário recomendadas.",
                "• Their 3 most dangerous players with recommended opposition instructions.",
            ),
            l(
                lang,
                "• Plano de ajustes aplicável à tática com um clique e visível no campo animado.",
                "• One-click tactical adjustment plan ready to preview on the animated pitch.",
            ),
        ];

        let mut right_card = panel(cx)
            .flex_1()
            .min_w(px(300.0))
            .child(panel_title(l(lang, "O que vai ver", "What you'll see"), cx));
        for b in bullets {
            right_card = right_card.child(
                div()
                    .text_xs()
                    .text_color(theme.foreground)
                    .child(b),
            );
        }

        return div()
            .h_flex()
            .flex_wrap()
            .items_stretch()
            .w_full()
            .gap_4()
            .child(left_card)
            .child(right_card);
    }

    let rep = opponent_report(tactic, squad, opp, app.state.fit_mode, lang);
    let club_label = rep
        .club
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| app.state.opponent_source.clone());

    let header = div()
        .h_flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .v_flex()
                .min_w_0()
                .gap(px(2.0))
                .child(page_title(
                    format!("{}: {}", l(lang, "Relatório", "Report"), club_label),
                    cx,
                ))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(match lang {
                            Lang::Pt => format!(
                                "{} jogadores · onze provável (4-2-3-1). {}",
                                opp.len(),
                                if squad.is_empty() {
                                    "Carregue o seu plantel para comparar."
                                } else {
                                    "Comparado com o seu XI."
                                }
                            ),
                            Lang::En => format!(
                                "{} players · probable XI (4-2-3-1). {}",
                                opp.len(),
                                if squad.is_empty() {
                                    "Load your squad to compare."
                                } else {
                                    "Compared against your XI."
                                }
                            ),
                        }),
                ),
        )
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("opp-refresh-fm")
                        .outline()
                        .small()
                        .label(l(lang, "Atualizar do FM", "Update from FM"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            spawn_next_opponent_from_fm(this, cx);
                        })),
                )
                .child(
                    Button::new("opp-import-other")
                        .outline()
                        .small()
                        .label(l(lang, "Importar outro", "Import another"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            import_squad_from_picker(this, true, cx);
                        })),
                )
                .child(
                    Button::new("opp-clear")
                        .ghost()
                        .small()
                        .label(l(lang, "Limpar adversário", "Clear opponent"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.state.opponent.clear();
                            this.state.opponent_source.clear();
                            this.state.persist();
                            cx.notify();
                        })),
                ),
        );

    // ------------------------------------------------------------------------
    // Left column: 9-unit sector comparison
    // ------------------------------------------------------------------------
    let mut sectors_body = div().v_flex().gap_2();
    for s in &rep.sectors {
        let tv = s.them_val.unwrap_or(0.0);
        let pct = ((tv - 1.0) / 19.0).clamp(0.0, 1.0);
        let bar_col: Hsla = if tv >= 14.0 {
            rgb(pal::CRIT).into()
        } else if tv <= 10.5 {
            rgb(pal::GOOD).into()
        } else {
            rgb(pal::WARN).into()
        };
        let us_marker = s.us_val.map(|uv| ((uv - 1.0) / 19.0).clamp(0.0, 1.0));
        let cmp_txt = match (s.them_val, s.us_val) {
            (Some(t_v), Some(u_v)) => {
                let d = t_v - u_v;
                format!("{:.1} ({:+.1})", t_v, d)
            }
            (Some(t_v), None) => format!("{:.1}", t_v),
            _ => "—".to_string(),
        };

        sectors_body = sectors_body.child(
            div()
                .h_flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .w(px(150.0))
                        .flex_shrink_0()
                        .text_xs()
                        .text_color(theme.foreground)
                        .truncate()
                        .child(t(lang, s.name_pt)),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .h(px(9.0))
                        .rounded_full()
                        .bg(theme.background)
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(relative(pct))
                                .rounded_full()
                                .bg(bar_col),
                        )
                        .when_some(us_marker, |d, u_pct| {
                            d.child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .left(relative(u_pct))
                                    .w(px(3.0))
                                    .bg(theme.foreground),
                            )
                        }),
                )
                .child(
                    div()
                        .w(px(74.0))
                        .flex_shrink_0()
                        .text_xs()
                        .font_semibold()
                        .text_right()
                        .text_color(theme.foreground)
                        .child(cmp_txt),
                ),
        );
    }
    sectors_body = sectors_body.child(
        div()
            .pt_2()
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(l(
                lang,
                "Vermelho = ponto forte deles · verde = ponto fraco · traço vertical = o seu XI.",
                "Red = their strength · green = their weakness · vertical marker = your XI.",
            )),
    );

    let sectors_card = collapsible_card(
        "opp-card-sectors",
        l(lang, "Setor a setor (9 unidades)", "Sector by sector (9 units)"),
        None,
        app.state.is_panel_collapsed("opp-sectors"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("opp-sectors");
            cx.notify();
        }),
        sectors_body,
        cx,
    );

    // ------------------------------------------------------------------------
    // Right column: Adjustment Plan + Top 3 Dangers
    // ------------------------------------------------------------------------
    let plan_items = rep.plan.clone();
    let mut plan_body = div().v_flex().gap_2();
    if !plan_items.is_empty() {
        let all_plan = plan_items.clone();
        plan_body = plan_body.child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_2()
                .pb_1()
                .child(
                    Button::new("opp-apply-all")
                        .primary()
                        .small()
                        .label(l(lang, "Aplicar plano completo", "Apply full plan"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            for item in &all_plan {
                                if let Some(def) = ti_by_key(item.ti) {
                                    if item.value == def.def {
                                        this.state.tactic.ti.remove(item.ti);
                                    } else {
                                        this.state.tactic.ti.insert(item.ti.to_string(), item.value);
                                    }
                                }
                            }
                            sync_animated_pitch(this, cx);
                            this.state.persist();
                            this.state.set_toast(
                                this.state.lang.pick(
                                    "Plano de jogo aplicado à tática.",
                                    "Adjustment plan applied to tactic.",
                                ),
                                ToastKind::Success,
                            );
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("opp-open-sim")
                        .outline()
                        .small()
                        .label(l(lang, "▶ Ver em campo", "▶ View on pitch"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.section = NavSection::Tactic;
                            this.tactic_tab = TacticTab::AnimatedPitch;
                            cx.notify();
                        })),
                ),
        );

        for (pi, item) in plan_items.iter().enumerate() {
            let applied = ti_val(tactic, item.ti) == item.value;
            let ti_title = ti_by_key(item.ti)
                .map(|def| {
                    let opt = def.opts.get(item.value).copied().unwrap_or("");
                    format!("{} → {}", ti_name(def, lang), ti_opt_name(opt, lang))
                })
                .unwrap_or_else(|| item.ti.to_string());
            let ti_key = item.ti;
            let ti_val_target = item.value;
            let toast_title = ti_title.clone();

            plan_body = plan_body.child(
                div()
                    .h_flex()
                    .items_start()
                    .gap_2()
                    .p_2()
                    .rounded(px(RADIUS))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .child(badge_pill(
                        if applied {
                            "✓".to_string()
                        } else {
                            format!("{}", pi + 1)
                        },
                        if applied {
                            BadgeTone::Good
                        } else {
                            BadgeTone::Info
                        },
                        cx,
                    ))
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child(ti_title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(item.why.clone()),
                            ),
                    )
                    .when(!applied, |d| {
                        d.child(
                            Button::new(("opp-apply-one", pi))
                                .outline()
                                .xsmall()
                                .label(l(lang, "Aplicar", "Apply"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(def) = ti_by_key(ti_key) {
                                        if ti_val_target == def.def {
                                            this.state.tactic.ti.remove(ti_key);
                                        } else {
                                            this.state
                                                .tactic
                                                .ti
                                                .insert(ti_key.to_string(), ti_val_target);
                                        }
                                    }
                                    sync_animated_pitch(this, cx);
                                    this.state.persist();
                                    this.state.set_toast(toast_title.clone(), ToastKind::Success);
                                    cx.notify();
                                })),
                        )
                    }),
            );
        }
    } else {
        plan_body = plan_body.child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(l(
                    lang,
                    "Sem diferenças marcadas entre as equipas: mantenha o seu plano.",
                    "No major gaps between the two squads: stick to your base plan.",
                )),
        );
    }

    // Top 3 Dangerous Players + OIs
    let mut dangers_body = div().v_flex().gap_2();
    for d in &rep.dangers {
        let mut oi_row = div().h_flex().flex_wrap().gap_1();
        for oi in &d.ois {
            let lbl = match lang {
                Lang::Pt => pt_terms(oi),
                Lang::En => (*oi).to_string(),
            };
            oi_row = oi_row.child(badge_pill(lbl, BadgeTone::Warn, cx));
        }
        dangers_body = dangers_body.child(
            div()
                .h_flex()
                .items_start()
                .gap_2()
                .p_2()
                .rounded(px(RADIUS))
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .child(badge_pill("!", BadgeTone::Crit, cx))
                .child(
                    div()
                        .v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(theme.foreground)
                                        .child(d.player_name.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(d.code.clone()),
                                ),
                        )
                        .child(oi_row),
                ),
        );
    }

    let plan_card = collapsible_card(
        "opp-card-plan",
        l(lang, "Plano de jogo & ameaças", "Game plan & top threats"),
        None,
        app.state.is_panel_collapsed("opp-plan"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("opp-plan");
            cx.notify();
        }),
        div()
            .v_flex()
            .gap_3()
            .child(plan_body)
            .child(
                div()
                    .v_flex()
                    .gap_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child(l(
                                lang,
                                "Jogadores mais perigosos (OIs)",
                                "Most dangerous players (OIs)",
                            )),
                    )
                    .child(dangers_body),
            ),
        cx,
    );

    // Probable XI strip
    let mut xi_chips = div().h_flex().flex_wrap().gap_2();
    for m in &rep.them {
        xi_chips = xi_chips.child(
            div()
                .h_flex()
                .items_center()
                .gap_1()
                .px_2()
                .py(px(3.0))
                .rounded(px(RADIUS))
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .child(
                    div()
                        .text_xs()
                        .font_bold()
                        .text_color(theme.primary)
                        .child(m.code.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.foreground)
                        .child(m.player_name.clone()),
                ),
        );
    }
    let xi_card = collapsible_card(
        "opp-card-xi",
        l(lang, "Onze provável do adversário", "Opponent probable XI"),
        None,
        app.state.is_panel_collapsed("opp-xi"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("opp-xi");
            cx.notify();
        }),
        xi_chips,
        cx,
    );

    div()
        .v_flex()
        .w_full()
        .gap_4()
        .child(header)
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_start()
                .gap_4()
                .child(div().flex_1().min_w(px(320.0)).child(sectors_card))
                .child(div().flex_1().min_w(px(320.0)).child(plan_card)),
        )
        .child(xi_card)
}



