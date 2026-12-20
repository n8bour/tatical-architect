use super::match_plan::plan_panel;
use super::opp_suggestions::{formations_panel, tweaks_panel, variants_panel};
use super::*;
use crate::widgets::common::{collapsible_card, page_title, pal, panel, panel_title, RADIUS};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use ta_core::data::{l, t};
use ta_core::engine::insights::opponent_report;
use ta_core::types::Lang;


pub fn render_team_opponent(app: &ArchitectApp, cx: &mut Context<ArchitectApp>) -> impl IntoElement {
    let lang = app.state.lang;
    let theme = cx.theme().clone();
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
                            if this.state.set_opponent(Vec::new(), String::new()) {
                                sync_animated_pitch(this, cx);
                            }
                            this.team_ui.clear_opponent_ui();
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
    let plan_body = plan_panel(app, &rep, cx);
    let plan_card = collapsible_card(
        "opp-card-plan",
        l(lang, "Plano do próximo jogo", "Next-match plan"),
        None,
        app.state.is_panel_collapsed("opp-plan"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("opp-plan");
            cx.notify();
        }),
        plan_body,
        cx,
    );

    let tweaks_card = collapsible_card(
        "opp-card-tweaks",
        l(lang, "Ajustes táticos sugeridos", "Suggested tactical tweaks"),
        None,
        app.state.is_panel_collapsed("opp-tweaks"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("opp-tweaks");
            cx.notify();
        }),
        tweaks_panel(app, &rep, cx),
        cx,
    );

    let formations_card = collapsible_card(
        "opp-card-formations",
        l(
            lang,
            "Formações recomendadas para este adversário",
            "Recommended formations for this opponent",
        ),
        None,
        app.state.is_panel_collapsed("opp-formations"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("opp-formations");
            cx.notify();
        }),
        formations_panel(app, &rep, cx),
        cx,
    );

    let variants_card = collapsible_card(
        "opp-card-variants",
        l(
            lang,
            "Versões da tática para este adversário",
            "Tactic versions for this opponent",
        ),
        None,
        app.state.is_panel_collapsed("opp-variants"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("opp-variants");
            cx.notify();
        }),
        variants_panel(app, &rep, cx),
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
                .child(
                    div()
                        .v_flex()
                        .flex_1()
                        .min_w(px(320.0))
                        .gap_4()
                        .child(sectors_card)
                        .child(tweaks_card),
                )
                .child(div().flex_1().min_w(px(320.0)).child(plan_card)),
        )
        .child(formations_card)
        .child(variants_card)
        .child(xi_card)
}



