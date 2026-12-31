//! Left-column configuration panel for the Tactic Generator with contextual `?` help tips.

use super::spawn_generate_tactic;
use crate::state::ToastKind;
use crate::widgets::common::{badge_pill, help_tip, panel, panel_title, BadgeTone, ToggleStyle};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::HashSet;
use ta_core::planning::FilteredSquad;
use ta_core::types::{
    Attr, AttrLookup, Expectation, FitMode, Lang, PlanStyle, Player, RelativeStrength,
};

/// Estimated overall player rating used to order chip selectors when `ca` is missing (e.g. live bridge / CSV).
fn player_chip_rating(p: &Player) -> f32 {
    if let Some(ca) = p.ca {
        return ca;
    }
    let attrs: &[Attr] = if p.is_only_gk() {
        &[Attr::Ref, Attr::Han, Attr::Ovo, Attr::Aer, Attr::Agi, Attr::Pos, Attr::Cnt]
    } else {
        &[
            Attr::Pac, Attr::Acc, Attr::Sta, Attr::Wor, Attr::Ant, Attr::Dec, Attr::Cmp,
            Attr::Pas, Attr::Tck, Attr::Fin, Attr::Dri, Attr::Jum,
        ]
    };
    let (mut sum, mut n) = (0.0_f32, 0usize);
    for &a in attrs {
        if let Some(v) = p.attr(a) {
            sum += v;
            n += 1;
        }
    }
    if n > 0 {
        (sum / n as f32) * 10.0
    } else {
        0.0
    }
}

pub(super) fn sort_players_for_chips(pool: &[Player]) -> Vec<&Player> {
    let mut list: Vec<&Player> = pool.iter().collect();
    list.sort_by(|a, b| {
        player_chip_rating(b)
            .total_cmp(&player_chip_rating(a))
            .then_with(|| a.name.cmp(&b.name))
    });
    list
}

fn section_label(
    id: &'static str,
    label: impl Into<SharedString>,
    tip: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    div()
        .h_flex()
        .items_center()
        .gap_1()
        .child(
            div()
                .text_xs()
                .font_semibold()
                .text_color(theme.muted_foreground)
                .child(label.into()),
        )
        .child(help_tip(id, tip, cx))
}

pub(super) fn render_controls(
    app: &ArchitectApp,
    by_name: &[&Player],
    filtered: &FilteredSquad,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let lang = app.state.lang;
    let theme = cx.theme();
    let cfg = &app.gen_ui.config;
    let fit_mode = app.state.fit_mode;
    let must_set: HashSet<&str> = cfg.must.iter().map(String::as_str).collect();
    let youth_set: HashSet<&str> = cfg.youth.iter().map(String::as_str).collect();
    let exclude_set: HashSet<&str> = cfg.exclude.iter().map(String::as_str).collect();
    let has_reserves = app
        .state
        .squad
        .iter()
        .any(|p| p.team_slot.is_some_and(|s| s > 0));
    let young: Vec<&Player> = by_name
        .iter()
        .copied()
        .filter(|p| p.age.is_some_and(|a| a <= 21.0))
        .collect();

    // 1. Scoring mode switcher (`Pure` vs `FM27 Match Engine`)
    let mode_row = div()
        .v_flex()
        .gap_1()
        .child(section_label(
            "gen-tip-mode",
            lang.pick("Modo de avaliação", "Scoring mode"),
            lang.pick(
                "Motor FM27 (recomendado para resultados no jogo): usa os pesos reais testados do motor FM27 (Velocidade, Aceleração, Impulsão e Resistência pesam mais), classificações reais de posição e inclui táticas testadas completas medidas em pontos por época. Puro: usa apenas a média ponderada dos atributos-chave e preferidos de cada papel.",
                "FM27 Match Engine (recommended for in-game results): uses real tested FM27 engine weights (Pace, Acceleration, Jumping and Stamina weigh more), real position ratings, and includes complete tested tactics ranked by estimated season points. Pure: scores roles strictly by FM's key and preferred attributes.",
            ),
            cx,
        ))
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_1()
                .child(
                    Button::new("gen-fit-me")
                        .xsmall()
                        .label(lang.pick("Motor FM27 (recomendado)", "FM27 Match Engine (rec.)"))
                        .toggle_style(fit_mode == FitMode::Me)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.state.set_fit_mode(FitMode::Me);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("gen-fit-pure")
                        .xsmall()
                        .label(lang.pick("Puro (atributos)", "Pure (attributes)"))
                        .toggle_style(fit_mode == FitMode::Pure)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.state.set_fit_mode(FitMode::Pure);
                            cx.notify();
                        })),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(match fit_mode {
                    FitMode::Me => lang.pick(
                        "Focado em ganhar jogos no motor FM27 e inclui táticas testadas.",
                        "Tuned for winning FM27 matches and includes tested tactics.",
                    ),
                    FitMode::Pure => lang.pick(
                        "Focado no encaixe clássico dos atributos de cada papel.",
                        "Focused on classic per-role attribute fit.",
                    ),
                }),
        );

    // 2. League objective
    let mut expect_row = div().h_flex().flex_wrap().gap_1();
    for exp in Expectation::ALL {
        let active = cfg.expect == exp;
        expect_row = expect_row.child(
            Button::new(("gen-exp", exp as usize))
                .xsmall()
                .label(exp.label(lang))
                .toggle_style(active)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.gen_ui.config.expect = exp;
                    this.gen_ui.expect_manual = true;
                    cx.notify();
                })),
        );
    }

    // 3. Out-of-possession plan
    let mut style_row = div().h_flex().flex_wrap().gap_1();
    for style in PlanStyle::ALL {
        let active = cfg.style == style;
        let tip = match style {
            PlanStyle::Auto => lang.pick(
                "O gerador escolhe a estrutura OOP que melhor encaixa no plantel.",
                "The generator picks whichever OOP shape best fits your squad.",
            ),
            PlanStyle::HighBlock => lang.pick(
                "4-2-3-1 / 4-2-4 sem bola: pressão alta, linha subida (limitada se CBs lentos) e contra-pressão quando as formas ficam próximas.",
                "4-2-3-1 / 4-2-4 OOP: high press, higher line (capped for slow CBs), and counter-press when shapes stay close.",
            ),
            PlanStyle::ShiftingBlock => lang.pick(
                "4-4-2 / 4-1-4-1 / 5-4-1 sem bola: bloco compacto, linha subida (limitada se CBs lentos) e reagrupamento.",
                "4-4-2 / 4-1-4-1 / 5-4-1 OOP: compact block, higher line (capped for slow CBs), and regroup.",
            ),
            PlanStyle::ControlledPossession => lang.pick(
                "Posse controlada (Maddux @GRMFM): Cautious, passe curto, largura normal, pressão alta + Trap Inside + Stop Crosses e DM especializado sem bola (sdm/pdm).",
                "Controlled possession (Maddux @GRMFM): Cautious mentality, shorter passing, standard width, high press + Trap Inside + Stop Crosses, and specialized OOP DM (sdm/pdm).",
            ),
        };
        style_row = style_row.child(
            Button::new(("gen-style", style as usize))
                .xsmall()
                .label(style.label(lang))
                .tooltip(tip)
                .toggle_style(active)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.gen_ui.config.style = style;
                    cx.notify();
                })),
        );
    }

    // 4. Unavailable / injured exclusions
    let mut exclude_chips = div().h_flex().flex_wrap().gap_1();
    if !cfg.exclude.is_empty() {
        exclude_chips = exclude_chips.child(
            Button::new("gen-excl-clear")
                .xsmall()
                .outline()
                .label(lang.pick("Limpar", "Clear"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.gen_ui.config.exclude.clear();
                    cx.notify();
                })),
        );
    }
    for (i, p) in by_name.iter().take(28).enumerate() {
        let pid = p.id.clone();
        let excluded = exclude_set.contains(p.id.as_str());
        exclude_chips = exclude_chips.child(
            Button::new(("gen-excl", i))
                .xsmall()
                .label(p.name.clone())
                .toggle_style(excluded)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(pos) = this.gen_ui.config.exclude.iter().position(|x| x == &pid) {
                        this.gen_ui.config.exclude.remove(pos);
                    } else {
                        this.gen_ui.config.exclude.push(pid.clone());
                        this.gen_ui.config.must.retain(|x| x != &pid);
                        this.gen_ui.config.youth.retain(|x| x != &pid);
                        if this.gen_ui.config.star.as_deref() == Some(pid.as_str()) {
                            this.gen_ui.config.star = None;
                        }
                    }
                    cx.notify();
                })),
        );
    }

    // 5. Star player, Mandatory starters, Youngsters (hide manually excluded players)
    let avail: Vec<&Player> = by_name
        .iter()
        .copied()
        .filter(|p| !exclude_set.contains(p.id.as_str()))
        .collect();

    let mut star_chips = div().h_flex().flex_wrap().gap_1().child(
        Button::new("gen-star-none")
            .xsmall()
            .label(lang.pick("Nenhum", "None"))
            .toggle_style(cfg.star.is_none())
            .on_click(cx.listener(|this, _, _, cx| {
                this.gen_ui.config.star = None;
                cx.notify();
            })),
    );
    for (i, p) in avail.iter().take(28).enumerate() {
        let pid = p.id.clone();
        let active = cfg.star.as_deref() == Some(p.id.as_str());
        star_chips = star_chips.child(
            Button::new(("gen-star", i))
                .xsmall()
                .label(p.name.clone())
                .toggle_style(active)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.gen_ui.config.star =
                        if this.gen_ui.config.star.as_deref() == Some(pid.as_str()) {
                            None
                        } else {
                            Some(pid.clone())
                        };
                    cx.notify();
                })),
        );
    }

    let mut must_chips = div().h_flex().flex_wrap().gap_1();
    for (i, p) in avail.iter().take(28).enumerate() {
        let pid = p.id.clone();
        let active = must_set.contains(p.id.as_str());
        must_chips = must_chips.child(
            Button::new(("gen-must", i))
                .xsmall()
                .label(p.name.clone())
                .toggle_style(active)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(pos) = this.gen_ui.config.must.iter().position(|x| x == &pid) {
                        this.gen_ui.config.must.remove(pos);
                    } else if this.gen_ui.config.must.len() < 11 {
                        this.gen_ui.config.must.push(pid.clone());
                    }
                    cx.notify();
                })),
        );
    }

    let young_avail: Vec<&Player> = young
        .into_iter()
        .filter(|p| !exclude_set.contains(p.id.as_str()))
        .collect();
    let mut youth_chips = div().h_flex().flex_wrap().gap_1();
    for (i, p) in young_avail.iter().take(18).enumerate() {
        let pid = p.id.clone();
        let active = youth_set.contains(p.id.as_str());
        let lbl = format!("{} ({})", p.name, p.age.unwrap_or(18.0).round() as i32);
        youth_chips = youth_chips.child(
            Button::new(("gen-youth", i))
                .xsmall()
                .label(lbl)
                .toggle_style(active)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(pos) = this.gen_ui.config.youth.iter().position(|x| x == &pid) {
                        this.gen_ui.config.youth.remove(pos);
                    } else if this.gen_ui.config.youth.len() < 3 {
                        this.gen_ui.config.youth.push(pid.clone());
                    } else {
                        this.state.set_toast(
                            this.state.lang.pick(
                                "Máximo de 3 jovens prioritários.",
                                "Maximum of 3 priority youngsters.",
                            ),
                            ToastKind::Info,
                        );
                    }
                    cx.notify();
                })),
        );
    }

    // 6. League card
    let league_card = match &app.state.league_ctx {
        Some(lg) => {
            let suggested = lg.suggested_expectation();
            let tone = match lg.strength {
                RelativeStrength::Dominant => BadgeTone::Good,
                RelativeStrength::Strong | RelativeStrength::Mid => BadgeTone::Info,
                RelativeStrength::Underdog => BadgeTone::Warn,
            };
            let table_line = (lg.table_played > 0)
                .then_some(lg.table_position)
                .flatten()
                .map(|pos| match lang {
                    Lang::Pt => format!(" · Tabela: {pos}º ({} J)", lg.table_played),
                    Lang::En => format!(" · Table: {pos} ({} P)", lg.table_played),
                })
                .unwrap_or_default();
            div()
                .v_flex()
                .gap_1()
                .p_2()
                .rounded(px(3.0))
                .border_1()
                .border_color(theme.border)
                .bg(theme.muted)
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
                                .text_color(theme.foreground)
                                .child(lg.name.clone()),
                        )
                        .child(badge_pill(lg.source.label(lang), tone, cx)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.foreground)
                        .child(format!(
                            "#{}/{} · {} · CA {:.0} vs {:.0} ({:+.1}){table_line}",
                            lg.strength_rank,
                            lg.club_count,
                            lg.strength.label(lang),
                            lg.our_ca,
                            lg.league_avg_ca,
                            lg.ca_delta()
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!(
                            "{} {:.1} · {} {:.1} · {} {:.1} · IQ {:.1}",
                            lang.pick("Rit", "Pac"),
                            lg.league_pace,
                            lang.pick("Téc", "Tec"),
                            lg.league_tech,
                            lang.pick("Tra/Res", "Wor/Sta"),
                            lg.league_energy,
                            lg.league_iq
                        )),
                )
                .when(cfg.expect != suggested, |d| {
                    d.child(
                        Button::new("gen-match-league-exp")
                            .xsmall()
                            .outline()
                            .label(match lang {
                                Lang::Pt => {
                                    format!("Usar objetivo detetado ({})", suggested.label(lang))
                                }
                                Lang::En => {
                                    format!("Match detected objective ({})", suggested.label(lang))
                                }
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.gen_ui.config.expect = suggested;
                                this.gen_ui.expect_manual = false;
                                cx.notify();
                            })),
                    )
                })
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .child(
                            Switch::new("gen-use-league")
                                .checked(app.gen_ui.use_league_context)
                                .label(lang.pick(
                                    "Adaptar à liga e força da equipa",
                                    "Adapt to league & team strength",
                                ))
                                .on_change(cx.listener(|this, v: &bool, _, cx| {
                                    this.gen_ui.use_league_context = *v;
                                    cx.notify();
                                })),
                        )
                        .child(help_tip(
                            "gen-tip-league",
                            lang.pick(
                                "Calibra a linha defensiva, pressão e complexidade à velocidade e qualidade média da tua liga real.",
                                "Calibrates defensive line, pressing, and complexity to your real league's average pace and quality.",
                            ),
                            cx,
                        )),
                )
                .into_any_element()
        }
        None => div()
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(lang.pick(
                "Ler um save .fm calibra complexidade, instruções e PIs à tua liga real.",
                "Reading a .fm save calibrates complexity, instructions and PIs to your exact league.",
            ))
            .into_any_element(),
    };

    // 7. Exclusion summary line
    let mut excl_parts = Vec::new();
    if filtered.excluded_away > 0 {
        excl_parts.push(match lang {
            Lang::Pt => format!("{} emprestados/fora", filtered.excluded_away),
            Lang::En => format!("{} away/loaned out", filtered.excluded_away),
        });
    }
    if filtered.excluded_reserves > 0 {
        excl_parts.push(match lang {
            Lang::Pt => format!("{} B/formação", filtered.excluded_reserves),
            Lang::En => format!("{} B/youth", filtered.excluded_reserves),
        });
    }
    if filtered.excluded_manual > 0 {
        excl_parts.push(match lang {
            Lang::Pt => format!("{} indisponíveis", filtered.excluded_manual),
            Lang::En => format!("{} unavailable", filtered.excluded_manual),
        });
    }
    let excl_summary = (!excl_parts.is_empty()).then(|| match lang {
        Lang::Pt => format!(
            "Pool: {} jogadores ({} excluídos).",
            filtered.eligible.len(),
            excl_parts.join(", ")
        ),
        Lang::En => format!(
            "Pool: {} eligible ({} excluded).",
            filtered.eligible.len(),
            excl_parts.join(", ")
        ),
    });

    div()
        .v_flex()
        .w(px(340.0))
        .flex_shrink_0()
        .gap_3()
        .child(
            panel(cx)
                .gap_3()
                .child(panel_title(lang.pick("O teu contexto", "Your context"), cx))
                .child(mode_row)
                .child(league_card)
                .child(
                    div()
                        .v_flex()
                        .gap_1()
                        .child(section_label(
                            "gen-tip-expect",
                            lang.pick("Objetivo na liga", "League objective"),
                            lang.pick(
                                "Define a mentalidade base e o nível de risco (Título = mais ofensivo, Manutenção = mais cauteloso).",
                                "Sets the baseline mentality and risk level (Title = more attacking, Survival = more cautious).",
                            ),
                            cx,
                        ))
                        .child(expect_row),
                )
                .when(has_reserves, |d| {
                    d.child(
                        div()
                            .h_flex()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .child(
                                Switch::new("gen-include-reserves")
                                    .checked(cfg.include_reserves)
                                    .label(lang.pick(
                                        "Incluir equipas B / formação",
                                        "Include B / Youth squads",
                                    ))
                                    .on_change(cx.listener(|this, v: &bool, _, cx| {
                                        this.gen_ui.config.include_reserves = *v;
                                        cx.notify();
                                    })),
                            )
                            .child(help_tip(
                                "gen-tip-reserves",
                                lang.pick(
                                    "Por defeito só entra a equipa principal (team_slot = 0) para que jogadores da B/Sub-19 não ocupem o melhor XI.",
                                    "By default only the first team (team_slot = 0) is used so B/U19 players don't crowd the best XI.",
                                ),
                                cx,
                            )),
                    )
                })
                .child(
                    div()
                        .v_flex()
                        .gap_1()
                        .child(section_label(
                            "gen-tip-exclude",
                            format!(
                                "{} ({})",
                                lang.pick("Indisponíveis / lesionados", "Unavailable / injured"),
                                cfg.exclude.len()
                            ),
                            lang.pick(
                                "Marque jogadores com lesão longa ou castigo para gerar uma tática alternativa sem eles.",
                                "Select players with long-term injuries or bans to generate an alternative tactic without them.",
                            ),
                            cx,
                        ))
                        .child(exclude_chips),
                )
                .child(
                    div()
                        .v_flex()
                        .gap_1()
                        .child(section_label(
                            "gen-tip-star",
                            lang.pick(
                                "Jogador-estrela (constrói à volta dele)",
                                "Star player (build around him)",
                            ),
                            lang.pick(
                                "Dá peso extra (1,6×) à adequação deste jogador ao escolher formações e papéis.",
                                "Weights this player's fit higher (1.6×) when selecting formations and roles.",
                            ),
                            cx,
                        ))
                        .child(star_chips),
                )
                .child(
                    div()
                        .v_flex()
                        .gap_1()
                        .child(section_label(
                            "gen-tip-must",
                            format!(
                                "{} ({})",
                                lang.pick("Titulares obrigatórios", "Mandatory starters"),
                                cfg.must.len()
                            ),
                            lang.pick(
                                "Garante que os jogadores selecionados começam no XI titular em todas as opções.",
                                "Forces selected players into the starting XI across all generated options.",
                            ),
                            cx,
                        ))
                        .child(must_chips),
                )
                .when(!young_avail.is_empty(), |d| {
                    d.child(
                        div()
                            .v_flex()
                            .gap_1()
                            .child(section_label(
                                "gen-tip-youth",
                                format!(
                                    "{} ({}/3)",
                                    lang.pick("Jovens a desenvolver (≤ 21)", "Youngsters to develop (≤ 21)"),
                                    cfg.youth.len()
                                ),
                                lang.pick(
                                    "Dá bónus suave de escolha (até 3 jogadores) para dar minutos a jovens com potencial.",
                                    "Gives a soft selection boost (up to 3 players) to integrate high-potential youngsters.",
                                ),
                                cx,
                            ))
                            .child(youth_chips),
                    )
                })
                .child(
                    div()
                        .v_flex()
                        .gap_1()
                        .child(section_label(
                            "gen-tip-style",
                            lang.pick("Plano sem bola", "Out-of-possession plan"),
                            lang.pick(
                                "Automático deixa o gerador escolher (e inclui táticas testadas no modo Motor FM27). Os outros planos fixam a estrutura defensiva.",
                                "Automatic lets the generator choose (and includes tested tactics in FM27 Match Engine mode). Other plans lock the defensive block style.",
                            ),
                            cx,
                        ))
                        .child(style_row),
                )
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .child(
                            Switch::new("gen-use-synergy")
                                .checked(cfg.use_synergy)
                                .label(lang.pick(
                                    "Otimizar sinergia entre papéis",
                                    "Optimize role synergy",
                                ))
                                .on_change(cx.listener(|this, v: &bool, _, cx| {
                                    this.gen_ui.config.use_synergy = *v;
                                    cx.notify();
                                })),
                        )
                        .child(help_tip(
                            "gen-tip-synergy",
                            lang.pick(
                                "Equilibra adequação individual (36%), sinergia entre papéis (34%) e diagnóstico (30%). Desligado prioriza mais a adequação individual (60%).",
                                "Balances individual fit (36%), role synergy (34%), and audit balance (30%). Off prioritizes individual fit higher (60%).",
                            ),
                            cx,
                        )),
                )
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .child(
                            Switch::new("gen-weak-foot")
                                .checked(app.gen_ui.config.weak_foot_flanks)
                                .label(lang.pick(
                                    "Considerar pé contrário nos flancos",
                                    "Consider inverted foot on flanks",
                                ))
                                .on_change(cx.listener(|this, v: &bool, _, cx| {
                                    this.gen_ui.config.weak_foot_flanks = *v;
                                    cx.notify();
                                })),
                        )
                        .child(help_tip(
                            "gen-tip-foot",
                            lang.pick(
                                "Penaliza extremos interiores com o mesmo pé do corredor e extremos abertos com pé contrário.",
                                "Penalizes inside roles on the same foot as the flank and hugging wingers on the opposite foot.",
                            ),
                            cx,
                        )),
                )
                .when_some(excl_summary, |d, line| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(line),
                    )
                })
                .child(
                    Button::new("gen-run")
                        .primary()
                        .w_full()
                        .label(if app.gen_ui.result.is_some() {
                            lang.pick("Gerar de novo", "Generate again")
                        } else {
                            lang.pick("Gerar tática", "Generate tactic")
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            spawn_generate_tactic(this, cx);
                        })),
                ),
        )
}
