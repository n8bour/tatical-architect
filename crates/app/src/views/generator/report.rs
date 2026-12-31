//! Candidate selector list and 9-section report column for the Tactic Generator.

use crate::state::{NavSection, TacticTab, ToastKind};
use crate::views::tactic_sheet::sheet_text;
use crate::widgets::common::{
    badge_pill, help_tip, panel, panel_title, score_color, score_ring, suitability_bar, BadgeTone,
};
use crate::widgets::synergy_map::dual_synergy_maps;
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use ta_core::data::{
    attr_name, mentality_name, pi_name, role_by_id, role_name, slot_info, ti_by_key, ti_name,
    ti_opt_name, ti_val, training_area, FM_SECTIONS,
};
use ta_core::engine::{recommend_pis, set_piece_plan, slot_score, training_plan};
use ta_core::planning::{depth_chart, short_of_sharpness, tactic_change_note, weak_spots};
use ta_core::types::{
    AttrLookup, FitMode, GeneratedCandidate, GeneratorResult, Lang, Player, SynergyPhase,
};

pub(super) fn render_candidate_list(
    all_candidates: &[&GeneratedCandidate],
    picked_idx: usize,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> impl IntoElement {
    let theme = cx.theme();
    let mut cand_list = panel(cx).child(
        div()
            .h_flex()
            .items_center()
            .gap_1()
            .child(div().flex_1().min_w_0().child(panel_title(lang.pick("Opções geradas", "Generated options"), cx)))
            .child(help_tip(
                "gen-tip-cands",
                lang.pick(
                    "adeq. = adequação média do XI à posição e papel · sin. = sinergia entre papéis · diag. = nota do diagnóstico. No modo Motor FM27 mostra pontos estimados por época face à média da liga.",
                    "fit = average XI fit to position & role · syn = role synergy · diag = audit score. In FM27 Match Engine mode shows estimated season points vs league average.",
                ),
                cx,
            )),
    );

    for (i, c) in all_candidates.iter().enumerate() {
        let active = i == picked_idx;
        let heading = if i == 0 {
            lang.pick("Recomendada", "Recommended").to_string()
        } else {
            format!("{} {}", lang.pick("Alternativa", "Alternative"), i)
        };
        cand_list = cand_list.child(
            div()
                .id(("gen-pick", i))
                .h_flex()
                .items_center()
                .justify_between()
                .gap_2()
                .p_2()
                .rounded(px(3.0))
                .cursor_pointer()
                .border_1()
                .border_color(if active { theme.primary } else { theme.border })
                .bg(if active { theme.muted } else { theme.background })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.gen_ui.pick = i;
                    cx.notify();
                }))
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
                                .child(heading),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(format!("{} → {}", c.ip_form, c.oop_form)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!(
                                    "{} {} · {} {} · {} {}",
                                    lang.pick("adeq.", "fit"),
                                    c.fit_avg,
                                    lang.pick("sin.", "syn"),
                                    c.syn,
                                    lang.pick("diag.", "diag"),
                                    c.audit.overall
                                )),
                        )
                        .when_some(c.xi_points, |d, pts| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(match lang {
                                        Lang::Pt => format!("XI: {pts:+.0} pts/época vs. média da liga (estimativa)"),
                                        Lang::En => format!("XI: {pts:+.0} pts/season vs league average (estimate)"),
                                    }),
                            )
                        }),
                )
                .child(score_ring(c.total, 44.0, cx)),
        );
    }
    cand_list
}

pub(super) fn render_report_column(
    app: &ArchitectApp,
    res: &GeneratorResult,
    cand: &GeneratedCandidate,
    report_squad: &[Player],
    youth_set: &HashSet<&str>,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let lang = app.state.lang;
    let theme = cx.theme();
    let cfg = &app.gen_ui.config;
    let tac = &cand.tactic;
    let pm: HashMap<&str, &Player> = report_squad.iter().map(|p| (p.id.as_str(), p)).collect();
    let fit_mode = app.state.fit_mode;
    let sp = set_piece_plan(tac, report_squad, &app.state.opponent, fit_mode, lang);
    let tp = training_plan(tac, report_squad, &cand.audit, lang);
    let dc = depth_chart(tac, report_squad, 3, fit_mode);
    let weak = weak_spots(tac, report_squad, fit_mode);

    let tac_for_use = tac.clone();
    let tac_for_pitch = tac.clone();
    let sheet_txt = sheet_text(tac, lang);

    let header = panel(cx)
        .h_flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .child(
            div()
                .v_flex()
                .min_w_0()
                .gap(px(2.0))
                .child(
                    div()
                        .text_base()
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(format!("{} → {}", tac.ip_form, tac.oop_form)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!(
                            "{} {} · {} {}",
                            res.considered,
                            lang.pick("pares avaliados", "pairs evaluated"),
                            res.optimised,
                            lang.pick("otimizados a fundo", "deeply optimized")
                        )),
                ),
        )
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("gen-use")
                        .primary()
                        .small()
                        .label(lang.pick("Usar esta tática", "Use this tactic"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.apply_active_tactic(tac_for_use.clone(), cx);
                            this.section = NavSection::Tactic;
                            this.tactic_tab = TacticTab::Analyse;
                            this.state.set_toast(
                                this.state
                                    .lang
                                    .pick("Tática gerada aplicada.", "Generated tactic applied."),
                                ToastKind::Success,
                            );
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("gen-view-pitch")
                        .outline()
                        .small()
                        .label(lang.pick("▶ Ver em campo", "▶ View on pitch"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.apply_active_tactic(tac_for_pitch.clone(), cx);
                            this.section = NavSection::Tactic;
                            this.tactic_tab = TacticTab::AnimatedPitch;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("gen-copy-text")
                        .outline()
                        .small()
                        .label(lang.pick("Copiar como texto", "Copy as text"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(sheet_txt.clone()));
                            this.state.set_toast(
                                this.state.lang.pick(
                                    "Tática copiada para a área de transferência.",
                                    "Tactic copied to clipboard.",
                                ),
                                ToastKind::Success,
                            );
                            cx.notify();
                        })),
                ),
        );

    let change_note = app
        .gen_ui
        .baseline
        .as_ref()
        .and_then(|base| tactic_change_note(base, tac, lang));
    let unfit: Vec<String> = short_of_sharpness(tac, report_squad)
        .into_iter()
        .map(|(name, pct)| format!("{name} {pct}%"))
        .collect();
    let sharpness_note = (!unfit.is_empty()).then(|| {
        let label = lang.pick(
            "Com pouco ritmo de jogo na última leitura do save:",
            "Short of match sharpness when the save was last read:",
        );
        format!("{label} {}.", unfit.join(", "))
    });
    let header = header.when_some(sharpness_note, |h, note| {
        h.child(
            div()
                .w_full()
                .text_xs()
                .text_color(theme.warning)
                .child(note),
        )
    });
    let header = header.when_some(change_note, |h, note| {
        h.child(
            div()
                .w_full()
                .text_xs()
                .text_color(theme.warning)
                .child(note),
        )
    });

    // Section 1: Mentality & Complexity
    let cx_val = cand.audit.complexity.cx;
    let cx_cap = cand.audit.cap;
    let cx_tone = if cx_val <= cx_cap {
        BadgeTone::Good
    } else {
        BadgeTone::Warn
    };
    let sec1 = panel(cx)
        .gap_1()
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(panel_title(
                    format!(
                        "1. {} — {}",
                        lang.pick("Estilo e mentalidade", "Style & mentality"),
                        mentality_name(tac.ment, lang)
                    ),
                    cx,
                ))
                .child(badge_pill(
                    match lang {
                        Lang::Pt => format!("Complexidade {cx_val:.1} / {cx_cap:.1}"),
                        Lang::En => format!("Complexity {cx_val:.1} / {cx_cap:.1}"),
                    },
                    cx_tone,
                    cx,
                )),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(cand.ment_why.clone()),
        )
        .when(!cand.plan_summary.is_empty(), |d| {
            d.child(
                div()
                    .mt_1()
                    .px_2()
                    .py_1()
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.muted)
                    .text_xs()
                    .text_color(theme.foreground)
                    .child(cand.plan_summary.clone()),
            )
        });

    // Section 2: XI Table (with hover tooltip explaining position familiarity & scoring mode)
    let mode_lbl = match fit_mode {
        FitMode::Me => lang.pick("Motor FM27", "FM27 Match Engine"),
        FitMode::Pure => lang.pick("Puro", "Pure"),
    };
    let mut xi_rows = div().v_flex().gap_1();
    for (idx, s) in tac.slots.iter().enumerate() {
        let player = s.pid.as_deref().and_then(|id| pm.get(id)).copied();
        let sc = player.map(|p| slot_score(p, tac, s, fit_mode));
        let ip_r = role_by_id(&s.ip)
            .map(|r| role_name(r, lang))
            .unwrap_or_else(|| s.ip.clone());
        let oop_r = role_by_id(&s.oop)
            .map(|r| role_name(r, lang))
            .unwrap_or_else(|| s.oop.clone());
        let pos_lbl = if s.ip_code == s.oop_code {
            s.ip_code.clone()
        } else {
            format!("{} → {}", s.ip_code, s.oop_code)
        };
        let is_star = player.is_some_and(|p| cfg.star.as_deref() == Some(p.id.as_str()));
        let is_youth = player.is_some_and(|p| youth_set.contains(p.id.as_str()));
        let score_tip: Option<SharedString> = player.map(|p| {
            let ip_rating = slot_info(&tac.ip_form, &s.ip_code)
                .and_then(|m| p.pos_rating(m.group, m.side))
                .map(|r| format!("{}/20", r.round() as i32));
            let oop_rating = slot_info(&tac.oop_form, &s.oop_code)
                .and_then(|m| p.pos_rating(m.group, m.side))
                .map(|r| format!("{}/20", r.round() as i32));
            let pos_detail = match (ip_rating, oop_rating) {
                (Some(ip), Some(oop)) => format!("IP {ip} · OOP {oop}"),
                (Some(ip), None) => format!("IP {ip}"),
                _ if !p.pos_raw.is_empty() => p.pos_raw.clone(),
                _ => "—".to_string(),
            };
            format!(
                "{}: {mode_lbl} · {}: {pos_detail}",
                lang.pick("Modo", "Mode"),
                lang.pick("Posições", "Positions")
            )
            .into()
        });

        xi_rows = xi_rows.child(
            div()
                .h_flex()
                .items_center()
                .gap_2()
                .py_1()
                .border_b_1()
                .border_color(theme.border)
                .child(
                    div()
                        .w(px(80.0))
                        .flex_shrink_0()
                        .text_xs()
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(pos_lbl),
                )
                .child(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .w(px(160.0))
                        .flex_shrink_0()
                        .text_xs()
                        .text_color(theme.foreground)
                        .child(player.map(|p| p.name.clone()).unwrap_or_else(|| "—".into()))
                        .when(is_star, |d| {
                            d.child(badge_pill(lang.pick("estrela", "star"), BadgeTone::Info, cx))
                        })
                        .when(is_youth, |d| {
                            d.child(badge_pill(lang.pick("jovem", "youth"), BadgeTone::Good, cx))
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("IP: {} · OOP: {}", ip_r, oop_r)),
                )
                .when_some(sc, |d, val| {
                    let cell = div()
                        .id(("gen-xi-sc", idx))
                        .w(px(34.0))
                        .text_xs()
                        .font_bold()
                        .text_right()
                        .text_color(score_color(val))
                        .child(val.to_string());
                    let cell = if let Some(tip) = score_tip {
                        cell.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    } else {
                        cell
                    };
                    d.child(cell)
                }),
        );
    }

    let sec2 = panel(cx)
        .child(
            div()
                .h_flex()
                .items_center()
                .gap_1()
                .child(div().flex_1().min_w_0().child(panel_title(
                    format!("2. {}", lang.pick("Formas e XI titular", "Formations & Starting XI")),
                    cx,
                )))
                .child(help_tip(
                    "gen-tip-xi",
                    lang.pick(
                        "Passe o rato sobre a pontuação de cada jogador para ver a familiaridade real de posição e o modo de avaliação usado.",
                        "Hover any player's score to see their actual position familiarity and the scoring mode used.",
                    ),
                    cx,
                )),
        )
        .child(xi_rows);

    // Section 3: Synergy (with dual canvas maps)
    let mut phase_bars = div().h_flex().flex_wrap().gap_3();
    for ph in SynergyPhase::ALL {
        let lbl = match ph {
            SynergyPhase::Build => lang.pick("Construção", "Build-up"),
            SynergyPhase::Att => lang.pick("Ataque", "Attack"),
            SynergyPhase::Def => lang.pick("Defesa", "Defense"),
            SynergyPhase::Trans => lang.pick("Transição", "Transition"),
        };
        let sc = cand
            .synergy
            .phases
            .get(&ph)
            .map(|p| p.score)
            .unwrap_or(0);
        phase_bars = phase_bars.child(
            div()
                .flex_1()
                .min_w(px(240.0))
                .child(suitability_bar(lbl, sc, 100, cx)),
        );
    }
    let sec3 = panel(cx)
        .gap_3()
        .child(
            div()
                .h_flex()
                .items_start()
                .gap_3()
                .child(div().flex_1().min_w_0().child(panel_title(
                    format!(
                        "3. {}",
                        lang.pick("Sinergia entre papéis", "Role synergy across phases")
                    ),
                    cx,
                )))
                .child(score_ring(cand.synergy.score, 46.0, cx)),
        )
        .child(phase_bars)
        .child(dual_synergy_maps(tac, &cand.synergy, lang, cx));

    // Section 4: Team Instructions with reasons
    let mut ti_body = div().v_flex().gap_2();
    for fm_sec in &FM_SECTIONS {
        ti_body = ti_body.child(
            div()
                .text_xs()
                .font_semibold()
                .pt_1()
                .text_color(theme.foreground)
                .child(fm_sec.title),
        );
        for &k in fm_sec.keys {
            if let Some(d) = ti_by_key(k) {
                let v = ti_val(tac, k);
                let changed = v != d.def;
                let why = cand.reasons.get(k).cloned().unwrap_or_default();
                ti_body = ti_body.child(
                    div()
                        .h_flex()
                        .items_start()
                        .gap_2()
                        .text_xs()
                        .child(
                            div()
                                .w(px(150.0))
                                .flex_shrink_0()
                                .text_color(if changed {
                                    theme.foreground
                                } else {
                                    theme.muted_foreground
                                })
                                .child(ti_name(d, lang)),
                        )
                        .child(
                            div()
                                .w(px(120.0))
                                .flex_shrink_0()
                                .font_semibold()
                                .text_color(if changed {
                                    theme.primary
                                } else {
                                    theme.muted_foreground
                                })
                                .child(ti_opt_name(d.opts.get(v).copied().unwrap_or(""), lang)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_color(theme.muted_foreground)
                                .child(why),
                        ),
                );
            }
        }
    }
    let sec4 = panel(cx)
        .child(panel_title(
            format!("4. {}", lang.pick("Instruções de equipa (27)", "Team instructions (27)")),
            cx,
        ))
        .child(ti_body);

    // Section 5: Individual Instructions
    let mut applied_list = div().v_flex().gap_1();
    let mut applied_count = 0usize;
    let mut opt_list = div().v_flex().gap_1();
    let mut opt_count = 0usize;
    for s in &tac.slots {
        if let (Some(p), Some(meta)) = (
            s.pid.as_deref().and_then(|id| pm.get(id)).copied(),
            slot_info(&tac.ip_form, &s.ip_code),
        ) {
            if !s.pis.is_empty() {
                let reasons = cand.pi_reasons.get(&s.ip_code);
                for pi_key in &s.pis {
                    applied_count += 1;
                    let why = reasons
                        .and_then(|rs| rs.iter().find(|(k, _)| k == pi_key).map(|(_, w)| w.clone()))
                        .unwrap_or_default();
                    applied_list = applied_list.child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .child(
                                div()
                                    .w(px(150.0))
                                    .flex_shrink_0()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child(format!("{} {}", s.ip_code, p.name)),
                            )
                            .child(badge_pill(
                                lang.pick("Aplicada", "Applied"),
                                BadgeTone::Good,
                                cx,
                            ))
                            .child(
                                div()
                                    .w(px(145.0))
                                    .flex_shrink_0()
                                    .text_color(theme.primary)
                                    .child(pi_name(pi_key, lang)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(theme.muted_foreground)
                                    .child(why),
                            ),
                    );
                }
            }
            let recs = recommend_pis(
                p,
                role_by_id(&s.ip),
                role_by_id(&s.oop),
                meta.group,
                &s.pis,
                lang,
            );
            if !recs.is_empty() {
                opt_count += 1;
                let pills: String = recs
                    .iter()
                    .take(2)
                    .map(|r| pi_name(r.pi, lang))
                    .collect::<Vec<_>>()
                    .join(" · ");
                opt_list = opt_list.child(
                    div()
                        .h_flex()
                        .gap_2()
                        .text_xs()
                        .child(
                            div()
                                .w(px(150.0))
                                .flex_shrink_0()
                                .font_semibold()
                                .text_color(theme.foreground)
                                .child(format!("{} {}", s.ip_code, p.name)),
                        )
                        .child(
                            div()
                                .w(px(170.0))
                                .flex_shrink_0()
                                .text_color(theme.muted_foreground)
                                .child(pills),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_color(theme.muted_foreground)
                                .child(recs[0].why.clone()),
                        ),
                );
            }
        }
    }
    let sec5 = panel(cx)
        .gap_2()
        .child(panel_title(
            format!("5. {}", lang.pick("Instruções individuais", "Player instructions")),
            cx,
        ))
        .when(applied_count > 0, |d| d.child(applied_list))
        .when(opt_count > 0, |d| {
            d.child(
                div()
                    .v_flex()
                    .gap_1()
                    .when(applied_count > 0, |x| {
                        x.pt_1().border_t_1().border_color(theme.border)
                    })
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.muted_foreground)
                            .child(lang.pick("Sugestões opcionais", "Optional extras")),
                    )
                    .child(opt_list),
            )
        })
        .when(applied_count == 0 && opt_count == 0, |d| {
            d.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(lang.pick(
                        "Nenhum atributo exige instruções individuais extra.",
                        "No attributes require extra individual instructions.",
                    )),
            )
        });

    // Section 6: Set Pieces & Captains
    let tac_for_sp = tac.clone();
    let sec6 = sp.map(|plan| {
        let cap1 = plan.caps.first().map(|c| c.player_name.as_str()).unwrap_or("—");
        let cap2 = plan.caps.get(1).map(|c| c.player_name.as_str()).unwrap_or("—");
        let pens = plan
            .pens
            .iter()
            .map(|p| p.player_name.as_str())
            .collect::<Vec<_>>()
            .join(" → ");
        panel(cx)
            .child(
                div()
                    .h_flex()
                    .items_start()
                    .gap_3()
                    .child(div().flex_1().min_w_0().child(panel_title(
                        format!("6. {}", lang.pick("Bolas paradas e capitães", "Set pieces & captains")),
                        cx,
                    )))
                    .child(
                        Button::new("gen-open-sp")
                            .outline()
                            .xsmall()
                            .label(lang.pick("Ver diagramas", "View diagrams"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.apply_active_tactic(tac_for_sp.clone(), cx);
                                this.section = NavSection::Tactic;
                                this.tactic_tab = TacticTab::SetPieces;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.foreground)
                    .child(format!(
                        "{}: {} / {} · {}: {} / {}",
                        lang.pick("Capitães", "Captains"),
                        cap1,
                        cap2,
                        lang.pick("Cantos (dir./esq.)", "Corners (R/L)"),
                        plan.corner_right.player_name,
                        plan.corner_left.player_name
                    )),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("{}: {}", lang.pick("Penáltis", "Penalties"), pens)),
            )
    });

    // Section 7: Depth chart
    let mut depth_grid = div().h_flex().flex_wrap().gap_3();
    for slot in &dc {
        let mut col = div()
            .v_flex()
            .w(px(170.0))
            .p_2()
            .rounded(px(3.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .gap(px(2.0))
            .child(
                div()
                    .text_xs()
                    .font_semibold()
                    .text_color(theme.foreground)
                    .child(slot.code.clone()),
            );
        for (i, c) in slot.list.iter().enumerate() {
            col = col.child(
                div()
                    .h_flex()
                    .justify_between()
                    .text_xs()
                    .gap_1()
                    .child(
                        div()
                            .min_w_0()
                            .text_color(theme.muted_foreground)
                            .truncate()
                            .child(format!("{}. {}", i + 1, c.player_name)),
                    )
                    .child(
                        div()
                            .font_semibold()
                            .text_color(score_color(c.score))
                            .child(c.score.to_string()),
                    ),
            );
        }
        depth_grid = depth_grid.child(col);
    }
    let sec7 = panel(cx)
        .child(panel_title(
            format!("7. {}", lang.pick("Profundidade por posição", "Depth chart")),
            cx,
        ))
        .child(depth_grid);

    // Section 8: Weak spots
    let mut weak_list = div().v_flex().gap_1();
    for w in &weak {
        let rname = role_by_id(w.role_id)
            .map(|r| role_name(r, lang))
            .unwrap_or_else(|| w.role_id.to_string());
        let lack = w
            .lack
            .iter()
            .map(|&a| attr_name(a, lang))
            .collect::<Vec<_>>()
            .join(", ");
        weak_list = weak_list.child(
            div()
                .h_flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .text_xs()
                .child(badge_pill(
                    w.code.clone(),
                    if w.urgent { BadgeTone::Crit } else { BadgeTone::Warn },
                    cx,
                ))
                .child(
                    div()
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(rname),
                )
                .child(
                    div()
                        .text_color(theme.muted_foreground)
                        .child(format!(
                            "{} {} · {} {}",
                            lang.pick("titular", "starter"),
                            w.score,
                            lang.pick("alt.", "backup"),
                            w.alt
                        )),
                )
                .when(!lack.is_empty(), |d| {
                    d.child(
                        div()
                            .flex_1()
                            .text_color(theme.muted_foreground)
                            .child(format!("{}: {}", lang.pick("procurar", "look for"), lack)),
                    )
                }),
        );
    }
    let sec8 = panel(cx)
        .child(panel_title(
            format!("8. {}", lang.pick("Onde reforçar", "Weak spots to reinforce")),
            cx,
        ))
        .child(if weak.is_empty() {
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(lang.pick(
                    "Todas as posições têm titular ≥ 55 e alternativa ≥ 45.",
                    "Every slot has starter ≥ 55 and backup ≥ 45.",
                ))
                .into_any_element()
        } else {
            weak_list.into_any_element()
        });

    // Section 9: Training priorities
    let tac_for_train = tac.clone();
    let mut train_list = div().v_flex().gap_1();
    for area in tp.areas.iter().take(4) {
        let aname = training_area(area.key)
            .map(|a| a.name)
            .unwrap_or(area.key);
        let why = area.why.first().cloned().unwrap_or_default();
        train_list = train_list.child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!("• {} — {}", aname, why)),
        );
    }
    let sec9 = panel(cx)
        .child(
            div()
                .h_flex()
                .items_start()
                .gap_3()
                .child(div().flex_1().min_w_0().child(panel_title(
                    format!("9. {}", lang.pick("Prioridades de treino", "Training priorities")),
                    cx,
                )))
                .child(
                    Button::new("gen-open-train")
                        .outline()
                        .xsmall()
                        .label(lang.pick("Plano completo", "Full training plan"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.apply_active_tactic(tac_for_train.clone(), cx);
                            this.section = NavSection::Training;
                            cx.notify();
                        })),
                ),
        )
        .child(train_list);

    div()
        .v_flex()
        .flex_1()
        .min_w_0()
        .gap_3()
        .child(header)
        .child(sec1)
        .child(sec2)
        .child(sec3)
        .child(sec4)
        .child(sec5)
        .when_some(sec6, |d, s| d.child(s))
        .child(sec7)
        .child(sec8)
        .child(sec9)
}
