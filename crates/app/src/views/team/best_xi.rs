use super::*;
use crate::state::ToastKind;
use crate::widgets::common::{
    badge_pill, collapsible_card, empty_state_card, head_font, help_tip, page_title,
    pal, panel, panel_title, score_pill, score_ring, suitability_bar,
    BadgeTone, RADIUS,
};
use crate::widgets::pitch_interactive::{interactive_pitch, PitchPhaseMode};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use crate::widgets::common::ToggleStyle;
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use std::collections::HashMap;
use ta_core::data::{
    l, mentality_name, pi_name, role_by_id, role_name,
    slot_info, t, t_name, template_by_id, TEMPLATES,
};
use ta_core::engine::hungarian::{auto_pick_xi, tactic_from_template};
use ta_core::engine::insights::{bench_and_successors, recommend_pis};
use ta_core::engine::scoring::{best_roles_for_player, role_score, slot_score, suggest_tactics};
use ta_core::types::{
    Lang, Phase, Player,
};


pub fn render_team_best_xi(app: &ArchitectApp, cx: &mut Context<ArchitectApp>) -> impl IntoElement {
    let lang = app.state.lang;
    let theme = cx.theme();
    let squad = &app.state.squad;
    let tactic = &app.state.tactic;

    if squad.len() < 11 {
        let mut tpl_grid = div().h_flex().flex_wrap().gap_3();
        for (ti, tp) in TEMPLATES.iter().enumerate() {
            let tpl_id = tp.id;
            tpl_grid = tpl_grid.child(
                panel(cx)
                    .flex_1()
                    .min_w(px(260.0))
                    .p_3()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child(t(lang, tp.name_pt)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!(
                                "{} → {} · {}",
                                tp.ip,
                                tp.oop,
                                mentality_name(tp.ment, lang)
                            )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(t(lang, tp.desc_pt)),
                    )
                    .child(
                        Button::new(("xi-tpl", ti))
                            .outline()
                            .small()
                            .label(l(lang, "Abrir no analisador", "Open in analyser"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(tp) = template_by_id(tpl_id) {
                                    let mut tac = tactic_from_template(tp);
                                    if this.state.squad.len() >= 11 {
                                        auto_pick_xi(&mut tac, &this.state.squad, this.state.fit_mode);
                                    }
                                    apply_tactic_to_app(this, tac, true, cx);
                                }
                            })),
                    ),
            );
        }

        return div()
            .v_flex()
            .w_full()
            .gap_4()
            .child(empty_state_card(
                l(lang, "Carregue o plantel primeiro", "Load your squad first"),
                l(
                    lang,
                    "Com pelo menos 11 jogadores, a app escolhe o melhor XI, recomenda instruções individuais pelos atributos, mostra suplentes/sucessores e ordena os sistemas.",
                    "With at least 11 players, the app picks the best XI, recommends player instructions from attributes, shows backups/successors, and ranks tactical systems.",
                ),
                Some(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Button::new("xi-empty-save")
                                .primary()
                                .small()
                                .label(l(lang, "Ler save agora", "Read save now"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.spawn_read_save_now(cx);
                                })),
                        )
                        .child(
                            Button::new("xi-empty-sample")
                                .outline()
                                .small()
                                .label(l(lang, "Usar exemplo", "Use sample"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    load_sample_squad(this, cx);
                                })),
                        )
                        .into_any_element(),
                ),
                cx,
            ))
            .child(
                div()
                    .v_flex()
                    .gap_2()
                    .child(panel_title(l(lang, "Modelos disponíveis", "Available templates"), cx))
                    .child(tpl_grid),
            );
    }

    let pmap: HashMap<&str, &Player> = squad.iter().map(|p| (p.id.as_str(), p)).collect();
    let fit_mode = app.state.fit_mode;
    let benches = bench_and_successors(tactic, squad, fit_mode);
    let slot_scores: Vec<u8> = tactic
        .slots
        .iter()
        .map(|s| {
            s.pid
                .as_deref()
                .and_then(|pid| pmap.get(pid).copied())
                .map_or(0, |p| slot_score(p, tactic, s, fit_mode))
        })
        .collect();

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
                    format!(
                        "{} — {}",
                        l(lang, "Melhor XI", "Best XI"),
                        t_name(tactic, lang)
                    ),
                    cx,
                ))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(l(
                            lang,
                            "Clique numa instrução recomendada para a aplicar ou remover na tática e na Ficha FM27.",
                            "Click any recommended instruction to toggle it in your tactic and FM27 Sheet.",
                        )),
                ),
        )
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_2()
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new("xi-auto-pick")
                                .outline()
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
                        .child(help_tip(
                            "xi-auto-pick-tip",
                            match app.state.fit_mode {
                                ta_core::types::FitMode::Me => l(
                                    lang,
                                    "Modo Motor FM27: escolhe o XI por pontos estimados por época usando pesos testados do motor (Ritmo/Aceleração/Impulsão/Resistência) e classificações reais de posição.",
                                    "FM27 Match Engine mode: picks the XI by estimated points per season using tested engine weights (Pace/Acc/Jumping/Stamina) and real position ratings.",
                                ),
                                ta_core::types::FitMode::Pure => l(
                                    lang,
                                    "Modo Puro: escolhe o XI pela média ponderada dos atributos-chave e preferidos de cada papel (pode mudar em Definições ou no Gerador).",
                                    "Pure mode: picks the XI by weighted average of each role's key and preferred attributes (switchable in Settings or Generator).",
                                ),
                            },
                            cx,
                        )),
                )
                .child(
                    Button::new("xi-apply-all-pis")
                        .primary()
                        .small()
                        .label(l(
                            lang,
                            "Aplicar a principal PI de cada jogador",
                            "Apply top PI per player",
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let lang = this.state.lang;
                            let pm: HashMap<String, Player> = this
                                .state
                                .squad
                                .iter()
                                .map(|p| (p.id.clone(), p.clone()))
                                .collect();
                            let ip_form = this.state.tactic.ip_form.clone();
                            let mut added = 0usize;
                            for s in &mut this.state.tactic.slots {
                                let Some(pid) = &s.pid else { continue };
                                let Some(p) = pm.get(pid) else { continue };
                                let Some(a) = slot_info(&ip_form, &s.ip_code) else { continue };
                                let recs = recommend_pis(
                                    p,
                                    role_by_id(&s.ip),
                                    role_by_id(&s.oop),
                                    a.group,
                                    &s.pis,
                                    lang,
                                );
                                if let Some(first) = recs.first() {
                                    if !s.pis.iter().any(|x| x == first.pi) {
                                        s.pis.push(first.pi.to_string());
                                        added += 1;
                                    }
                                }
                            }
                            this.state.persist();
                            this.state.set_toast(
                                match lang {
                                    Lang::Pt => format!("{} instruções individuais aplicadas.", added),
                                    Lang::En => format!("{} player instructions applied.", added),
                                },
                                ToastKind::Success,
                            );
                            cx.notify();
                        })),
                ),
        );

    let pitch = interactive_pitch(
        tactic,
        squad,
        Some(&slot_scores),
        app.pitch_mode,
        app.selected_slot,
        lang,
        cx.listener(|this, mode: &PitchPhaseMode, _, cx| {
            this.pitch_mode = *mode;
            cx.notify();
        }),
        cx.listener(|this, idx: &usize, _, cx| {
            this.selected_slot = Some(*idx);
            cx.notify();
        }),
        cx,
    );

    let mut xi_table = div()
        .v_flex()
        .flex_1()
        .min_w(px(480.0))
        .rounded(px(RADIUS))
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .shadow_md()
        .overflow_hidden()
        .child(
            div()
                .h_flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.background)
                .text_xs()
                .font_family(head_font())
                .font_semibold()
                .text_color(theme.muted_foreground)
                .child(div().w(px(40.0)).flex_shrink_0().child(l(lang, "POS", "POS")))
                .child(
                    div()
                        .w(px(170.0))
                        .flex_shrink_0()
                        .child(l(lang, "JOGADOR E PAPÉIS", "PLAYER AND ROLES")),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(100.0))
                        .child(l(lang, "INSTRUÇÕES RECOMENDADAS", "RECOMMENDED INSTRUCTIONS")),
                )
                .child(div().w(px(96.0)).flex_shrink_0().child(l(lang, "SUPLENTE", "BACK-UP")))
                .child(
                    div()
                        .w(px(96.0))
                        .flex_shrink_0()
                        .child(l(lang, "SUCESSOR (≤ 21)", "SUCCESSOR (≤ 21)")),
                ),
        );

    for (i, s) in tactic.slots.iter().enumerate() {
        let p = s.pid.as_deref().and_then(|pid| pmap.get(pid).copied());
        let ri = role_by_id(&s.ip);
        let ro = role_by_id(&s.oop);
        let a = slot_info(&tactic.ip_form, &s.ip_code);
        let sc = slot_scores.get(i).copied().unwrap_or(0);
        let alt = match (p, &a) {
            (Some(pl), Some(meta)) => {
                best_roles_for_player(
                    pl,
                    meta.group,
                    Phase::Ip,
                    Some(&meta.code),
                    meta.wide_cb,
                    1,
                    fit_mode,
                )
                    .into_iter()
                    .next()
            }
            _ => None,
        };
        let cur_ip_sc = match (p, ri, &a) {
            (Some(pl), Some(r), Some(meta)) => {
                role_score(pl, r, meta.group, fit_mode).map_or(0, |rf| rf.score)
            }
            _ => 0,
        };
        let recs = match (p, &a) {
            (Some(pl), Some(meta)) => recommend_pis(pl, ri, ro, meta.group, &s.pis, lang),
            _ => Vec::new(),
        };
        let bench_info = benches.get(i);

        let ip_label = ri
            .map(|r| role_name(r, lang))
            .unwrap_or_else(|| s.ip.clone());
        let oop_label = ro
            .map(|r| role_name(r, lang))
            .unwrap_or_else(|| s.oop.clone());

        let alt_hint = alt.and_then(|cand| {
            if cand.role_id != s.ip && cand.score >= cur_ip_sc.saturating_add(5) {
                let alt_name = role_by_id(cand.role_id)
                    .map(|r| role_name(r, lang))
                    .unwrap_or_else(|| cand.role_id.to_string());
                Some(format!(
                    "{} {} ({})",
                    l(lang, "melhor como", "better as"),
                    alt_name,
                    cand.score
                ))
            } else {
                None
            }
        });

        let mut pi_col = div().h_flex().flex_wrap().flex_1().min_w(px(100.0)).gap_1();
        if recs.is_empty() {
            pi_col = pi_col.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("—"),
            );
        } else {
            for (rj, rec) in recs.iter().enumerate() {
                let applied = s.pis.iter().any(|x| x == rec.pi);
                let pi_key = rec.pi.to_string();
                let label = format!(
                    "{} {}",
                    if applied { "✓" } else { "+" },
                    pi_name(rec.pi, lang)
                );
                pi_col = pi_col.child(
                    Button::new(("xi-pi", i * 16 + rj))
                        .xsmall()
                        .toggle_style(applied)
                        .label(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(slot) = this.state.tactic.slots.get_mut(i) {
                                if let Some(pos) = slot.pis.iter().position(|x| x == &pi_key) {
                                    slot.pis.remove(pos);
                                } else {
                                    slot.pis.push(pi_key.clone());
                                }
                                this.state.persist();
                                cx.notify();
                            }
                        })),
                );
            }
        }

        let bench_cell = match bench_info.and_then(|b| b.bench.as_ref()) {
            Some(c) => div()
                .v_flex()
                .items_start()
                .gap(px(2.0))
                .w(px(96.0))
                .flex_shrink_0()
                .child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(theme.foreground)
                        .truncate()
                        .child(c.player_name.clone()),
                )
                .child(score_pill(c.score)),
            None => div()
                .w(px(96.0))
                .flex_shrink_0()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("—"),
        };

        let succ_cell = match bench_info.and_then(|b| b.succ.as_ref()) {
            Some(c) => div()
                .v_flex()
                .items_start()
                .gap(px(2.0))
                .w(px(96.0))
                .flex_shrink_0()
                .child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(theme.foreground)
                        .truncate()
                        .child(format!(
                            "{}{}",
                            c.player_name,
                            c.age
                                .map(|ag| format!(" ({})", ag.round() as i32))
                                .unwrap_or_default()
                        )),
                )
                .child(score_pill(c.score)),
            None => div()
                .w(px(96.0))
                .flex_shrink_0()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("—"),
        };

        let player_cell = div()
            .v_flex()
            .w(px(170.0))
            .flex_shrink_0()
            .gap(px(2.0))
            .child(match p {
                Some(pl) => div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .child(score_pill(sc))
                    .child(
                        div()
                            .min_w_0()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .truncate()
                            .child(pl.name.clone()),
                    )
                    .when_some(pl.age, |d, ag| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!("{}a", ag.round() as i32)),
                        )
                    }),
                None => div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(l(lang, "vazio", "empty")),
            })
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .truncate()
                    .child(format!("{} / {}", ip_label, oop_label)),
            )
            .when_some(alt_hint, |d, hint| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(rgb(pal::WARN))
                        .truncate()
                        .child(hint),
                )
            });

        xi_table = xi_table.child(
            div()
                .h_flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(theme.border)
                .child(
                    div()
                        .w(px(40.0))
                        .flex_shrink_0()
                        .text_xs()
                        .font_bold()
                        .text_color(theme.foreground)
                        .child(s.ip_code.clone()),
                )
                .child(player_cell)
                .child(pi_col)
                .child(bench_cell)
                .child(succ_cell),
        );
    }

    // ------------------------------------------------------------------------
    // Systems Ranked for Your Squad (`suggest_tactics`)
    // ------------------------------------------------------------------------
    let suggestions = suggest_tactics(squad, fit_mode, lang);
    let mut sugg_list = div().v_flex().gap_3();
    for (idx, s) in suggestions.into_iter().enumerate() {
        let tp = template_by_id(s.template_id);
        let name = tp
            .map(|x| t(lang, x.name_pt))
            .unwrap_or_else(|| s.tactic.name.clone());
        let desc = tp.map(|x| t(lang, x.desc_pt)).unwrap_or_default();
        let meta_line = format!(
            "{} → {} · {}",
            s.tactic.ip_form,
            s.tactic.oop_form,
            mentality_name(s.tactic.ment, lang)
        );
        let strong_str: Vec<String> = s
            .strongest
            .iter()
            .map(|sl| {
                let rn = role_by_id(&sl.ip_role)
                    .map(|r| role_name(r, lang))
                    .unwrap_or_else(|| sl.ip_role.clone());
                format!(
                    "{} {} {} ({})",
                    sl.player_name.as_deref().unwrap_or("?"),
                    l(lang, "como", "as"),
                    rn,
                    sl.score
                )
            })
            .collect();
        let weak_str: Vec<String> = s
            .weakest
            .iter()
            .map(|sl| {
                format!(
                    "{} {} {} ({})",
                    sl.player_name.as_deref().unwrap_or("?"),
                    l(lang, "em", "at"),
                    sl.ip_code,
                    sl.score
                )
            })
            .collect();

        let tactic_clone = s.tactic.clone();
        sugg_list = sugg_list.child(
            panel(cx)
                .gap_3()
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .h_flex()
                                        .items_center()
                                        .gap_2()
                                        .child(badge_pill(
                                            format!("#{}", idx + 1),
                                            if idx == 0 {
                                                BadgeTone::Good
                                            } else {
                                                BadgeTone::Muted
                                            },
                                            cx,
                                        ))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_bold()
                                                .text_color(theme.foreground)
                                                .child(name),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(meta_line),
                                )
                                .when(!desc.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(desc),
                                    )
                                }),
                        )
                        .child(score_ring(s.total, 62.0, cx)),
                )
                .child(
                    div()
                        .v_flex()
                        .max_w(px(460.0))
                        .gap_1()
                        .child(suitability_bar("XI", s.xi_avg, 100, cx))
                        .child(suitability_bar(
                            l(lang, "Estilo", "Style"),
                            s.fit,
                            100,
                            cx,
                        ))
                        .child(suitability_bar(
                            l(lang, "Profundidade", "Depth"),
                            s.depth,
                            100,
                            cx,
                        ))
                        .child(suitability_bar(
                            l(lang, "Coerência", "Coherence"),
                            s.audit.overall,
                            100,
                            cx,
                        )),
                )
                .child(
                    div()
                        .v_flex()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(format!(
                                    "{}: {}",
                                    l(lang, "Pontos fortes", "Strongest"),
                                    strong_str.join(" · ")
                                )),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!(
                                    "{}: {} {}",
                                    l(lang, "Pontos fracos", "Weakest"),
                                    weak_str.join(" · "),
                                    l(
                                        lang,
                                        "— alvo de recrutamento/treino.",
                                        "— recruitment/training target."
                                    )
                                )),
                        ),
                )
                .child(
                    div().h_flex().gap_2().child(
                        Button::new(("xi-use-sugg", idx))
                            .primary()
                            .small()
                            .label(l(lang, "Abrir no analisador", "Open in analyser"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                apply_tactic_to_app(this, tactic_clone.clone(), true, cx);
                            })),
                    ),
                ),
        );
    }

    let systems_section = collapsible_card(
        "xi-card-systems",
        l(
            lang,
            "Sistemas ordenados para o seu plantel",
            "Systems ranked for your squad",
        ),
        Some(
            l(
                lang,
                "Pontuação = adequação do XI (55%) + estilo (20%) + profundidade (15%) + coerência (10%)",
                "Score = XI suitability (55%) + style fit (20%) + depth (15%) + coherence (10%)",
            )
            .into(),
        ),
        app.state.is_panel_collapsed("xi-systems"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("xi-systems");
            cx.notify();
        }),
        sugg_list,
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
                .child(pitch)
                .child(xi_table),
        )
        .child(systems_section)
}

// ============================================================================
// 3. My Team › Opponent (`render_team_opponent`)
// ============================================================================

