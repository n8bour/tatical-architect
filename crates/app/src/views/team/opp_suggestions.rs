//! Opponent › suggested FM27 Tactical Tweaks and tailored Tactic Versions matched to the
//! opponent's weaknesses, all directly applicable to FM via the Next match / All matches toggle.

use super::match_plan::{apply_locally, note, spawn_apply_fm, ti_label};
use super::{apply_tactic_to_app, sync_animated_pitch};
use crate::state::{NavSection, TacticTab, ToastKind};
use crate::views::fm_bridge_ui::fm_button;
use crate::widgets::common::{badge_pill, BadgeTone, RADIUS};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ta_core::data::{l, mentality_name};
use ta_core::planning::{
    opponent_formations, opponent_tweaks, opponent_variants, OpponentFormation, OpponentTweak,
    OpponentVariant,
};
use ta_core::types::{Lang, OpponentReport};

/// Opponent-targeted FM27 Tactical Tweaks card body: each non-clashing tweak tailored to this
/// opponent's weaknesses with 1-click Apply in FM (honouring the Next match / All matches toggle).
pub fn tweaks_panel(app: &ArchitectApp, rep: &OpponentReport, cx: &mut Context<ArchitectApp>) -> Div {
    let lang = app.state.lang;
    let next_match = !app.team_ui.opp_all_matches;
    let tweaks = opponent_tweaks(&app.state.tactic, rep, lang);
    if tweaks.is_empty() {
        return div().v_flex().child(note(
            l(
                lang,
                "A tua tática base já cobre os ajustes táticos relevantes para este adversário.",
                "Your base tactic already covers the relevant tactical tweaks for this opponent.",
            ),
            cx,
        ));
    }
    let mut col = div().v_flex().gap_2().child(note(
        if next_match {
            l(
                lang,
                "Ajustes do FM27 alinhados às fragilidades deles. «Aplicar no FM» usa o seletor «Próximo jogo» (temporário).",
                "FM27 tweaks matched to their weaknesses. \"Apply in FM\" uses the \"Next match\" toggle (temporary).",
            )
        } else {
            l(
                lang,
                "Ajustes do FM27 alinhados às fragilidades deles. «Aplicar no FM» usa o seletor «Todos os jogos» (permanente).",
                "FM27 tweaks matched to their weaknesses. \"Apply in FM\" uses the \"All matches\" toggle (permanent).",
            )
        },
        cx,
    ));
    for (idx, tw) in tweaks.into_iter().enumerate() {
        col = col.child(tweak_row(app, idx, tw, next_match, cx));
    }
    col
}

fn tweak_row(
    app: &ArchitectApp,
    idx: usize,
    tw: OpponentTweak,
    next_match: bool,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let lang = app.state.lang;
    let (border, bg, fg, mfg) = {
        let theme = cx.theme();
        (theme.border, theme.background, theme.foreground, theme.muted_foreground)
    };
    let has_tis = !tw.ti_changes.is_empty();
    let fm_tis = tw.ti_changes.clone();
    let local_tis = tw.ti_changes;
    let apply_fm = fm_button(
        app,
        ("opp-tw-fm", idx),
        if next_match {
            l(lang, "Aplicar no FM (próximo jogo)", "Apply in FM (next match)")
        } else {
            l(lang, "Aplicar no FM (todos os jogos)", "Apply in FM (all matches)")
        },
        l(
            lang,
            "Envia as instruções deste ajuste diretamente para o FM.",
            "Sends this tweak's team instructions directly to FM.",
        ),
        app.analyse_ui.bridge_running || !has_tis,
        move |this, cx| spawn_apply_fm(this, fm_tis.clone(), next_match, cx),
        cx,
    )
    .xsmall();
    let apply_app = Button::new(("opp-tw-app", idx))
        .ghost()
        .xsmall()
        .disabled(!has_tis)
        .label(l(lang, "Aplicar na app", "Apply in app"))
        .on_click(cx.listener(move |this, _, _, cx| {
            apply_locally(this, &local_tis, next_match, cx);
        }));

    let mut effects = div().h_flex().flex_wrap().gap_1();
    for line in &tw.effect {
        effects = effects.child(badge_pill(line.clone(), BadgeTone::Info, cx));
    }

    div()
        .v_flex()
        .gap_1()
        .p_2()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(border)
        .bg(bg)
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
                        .child(tw.name),
                )
                .child(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .gap_1()
                        .child(apply_fm)
                        .child(apply_app),
                ),
        )
        .child(note(&tw.why, cx))
        .when(!tw.effect.is_empty(), |d| d.child(effects))
        .child(
            div()
                .text_xs()
                .text_color(mfg)
                .child(format!("{} {}", l(lang, "Risco:", "Risk:"), tw.when)),
        )
}

/// Tailored versions of the user's current tactic built around this opponent's weaknesses and
/// strength gap, with direct TI apply in FM (Next Match / All Matches), pitch preview, and save.
pub fn variants_panel(
    app: &ArchitectApp,
    rep: &OpponentReport,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let lang = app.state.lang;
    let next_match = !app.team_ui.opp_all_matches;
    let variants = opponent_variants(
        &app.state.tactic,
        &app.state.squad,
        &app.state.opponent,
        rep,
        app.state.fit_mode,
        lang,
    );
    if variants.is_empty() {
        return div().v_flex().child(note(
            l(
                lang,
                "A tua tática atual já está bem ajustada a este adversário.",
                "Your current tactic is already well suited to this opponent.",
            ),
            cx,
        ));
    }
    let mut row = div().h_flex().flex_wrap().items_stretch().gap_3();
    for (idx, v) in variants.into_iter().enumerate() {
        row = row.child(variant_card(app, idx, v, next_match, cx));
    }
    div()
        .v_flex()
        .gap_2()
        .child(note(
            if next_match {
                l(
                    lang,
                    "Versões da tua tática base adaptadas às fragilidades deles. «Aplicar TIs no FM» envia só as instruções de equipa para o próximo jogo (sem perder familiaridade).",
                    "Versions of your base tactic adapted to their weaknesses. \"Apply TIs in FM\" writes only the team instructions for the next match (zero familiarity loss).",
                )
            } else {
                l(
                    lang,
                    "Versões da tua tática base adaptadas às fragilidades deles. «Aplicar TIs no FM» aplica as instruções permanentemente («Todos os jogos»).",
                    "Versions of your base tactic adapted to their weaknesses. \"Apply TIs in FM\" writes the instructions permanently (\"All matches\").",
                )
            },
            cx,
        ))
        .child(row)
}

fn variant_card(
    app: &ArchitectApp,
    idx: usize,
    v: OpponentVariant,
    next_match: bool,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let lang = app.state.lang;
    let (border, bg, fg) = {
        let theme = cx.theme();
        (theme.border, theme.background, theme.foreground)
    };
    let tag = if v.ti_only {
        badge_pill(
            l(lang, "Só TIs · próximo jogo", "TIs only · next-match safe"),
            BadgeTone::Good,
            cx,
        )
    } else {
        badge_pill(
            match (lang, v.familiarity_areas) {
                (Lang::Pt, 1) => "Versão completa · 1 área".to_string(),
                (Lang::Pt, n) => format!("Versão completa · {n} áreas"),
                (Lang::En, 1) => "Full version · 1 area".to_string(),
                (Lang::En, n) => format!("Full version · {n} areas"),
            },
            BadgeTone::Info,
            cx,
        )
    };

    let mut chips = div().h_flex().flex_wrap().gap_1();
    if let Some((from, to)) = v.ment_change {
        chips = chips.child(badge_pill(
            format!(
                "{}: {} → {}",
                l(lang, "Mentalidade", "Mentality"),
                mentality_name(from, lang),
                mentality_name(to, lang)
            ),
            BadgeTone::Warn,
            cx,
        ));
    }
    for (k, &val) in v.ti_diff.iter().take(4) {
        chips = chips.child(badge_pill(ti_label(k, val, lang), BadgeTone::Muted, cx));
    }
    if v.ti_diff.len() > 4 {
        chips = chips.child(badge_pill(
            format!("+{} TIs", v.ti_diff.len() - 4),
            BadgeTone::Muted,
            cx,
        ));
    }
    for rc in v.role_changes.iter().take(2) {
        chips = chips.child(badge_pill(rc.clone(), BadgeTone::Info, cx));
    }
    if v.role_changes.len() > 2 {
        chips = chips.child(badge_pill(
            format!(
                "+{} {}",
                v.role_changes.len() - 2,
                l(lang, "papéis", "roles")
            ),
            BadgeTone::Info,
            cx,
        ));
    }

    let has_tis = !v.ti_diff.is_empty();
    let fm_tis = v.ti_diff.clone();
    let preview_tis = v.ti_diff.clone();
    let save_tactic = v.tactic.clone();
    let use_tactic = v.tactic;

    let mut apply_fm = fm_button(
        app,
        ("opp-var-fm", idx),
        if next_match {
            l(lang, "Aplicar TIs no FM (próximo jogo)", "Apply TIs in FM (next match)")
        } else {
            l(lang, "Aplicar TIs no FM (todos os jogos)", "Apply TIs in FM (all matches)")
        },
        l(
            lang,
            "Envia as instruções de equipa desta versão diretamente para o FM.",
            "Sends this version's team instructions directly to FM.",
        ),
        app.analyse_ui.bridge_running || !has_tis,
        move |this, cx| spawn_apply_fm(this, fm_tis.clone(), next_match, cx),
        cx,
    )
    .xsmall();
    if idx == 0 && app.state.bridge_status.ready && has_tis && !app.analyse_ui.bridge_running {
        apply_fm = apply_fm.primary();
    }

    let preview_btn = Button::new(("opp-var-preview", idx))
        .outline()
        .xsmall()
        .disabled(!has_tis)
        .label(l(lang, "▶ Pré-ver", "▶ Preview"))
        .on_click(cx.listener(move |this, _, _, cx| {
            let plan = this.state.plan_mut();
            plan.ti = preview_tis.clone();
            sync_animated_pitch(this, cx);
            this.state.persist();
            this.section = NavSection::Tactic;
            this.tactic_tab = TacticTab::AnimatedPitch;
            cx.notify();
        }));

    let save_btn = Button::new(("opp-var-save", idx))
        .ghost()
        .xsmall()
        .label(l(lang, "Guardar cópia", "Save copy"))
        .on_click(cx.listener(move |this, _, _, cx| {
            let mut copy = save_tactic.clone();
            copy.saved_at = Some(this.state.opponent_source.clone());
            this.state.saved_tactics.push(copy.clone());
            this.state.persist();
            this.state.set_toast(
                format!(
                    "{}: {}",
                    this.state.lang.pick("Versão guardada", "Saved version"),
                    copy.name
                ),
                ToastKind::Success,
            );
            cx.notify();
        }));

    let use_btn = (!v.ti_only).then(|| {
        Button::new(("opp-var-use", idx))
            .outline()
            .xsmall()
            .label(l(lang, "Usar tática", "Use tactic"))
            .on_click(cx.listener(move |this, _, _, cx| {
                apply_tactic_to_app(this, use_tactic.clone(), true, cx);
                this.state.set_toast(
                    this.state.lang.pick(
                        "Versão da tática carregada em Tática › Analisar.",
                        "Tactic version loaded in Tactic › Analyse.",
                    ),
                    ToastKind::Success,
                );
            }))
    });

    div()
        .v_flex()
        .flex_1()
        .min_w(px(260.0))
        .justify_between()
        .gap_2()
        .p_3()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(border)
        .bg(bg)
        .child(
            div()
                .v_flex()
                .gap_2()
                .child(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(fg)
                                .child(v.name),
                        )
                        .child(tag),
                )
                .child(note(&v.summary, cx))
                .child(chips),
        )
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_1()
                .pt_1()
                .child(apply_fm)
                .child(preview_btn)
                .children(use_btn)
                .child(save_btn),
        )
}

/// Recommended `(IP → OOP)` formation pairs matched to the opponent's 9 sectors and your squad's
/// XI suitability, with honest familiarity guidance and one-click load or save.
pub fn formations_panel(
    app: &ArchitectApp,
    rep: &OpponentReport,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let lang = app.state.lang;
    let forms = opponent_formations(
        &app.state.tactic,
        &app.state.squad,
        rep,
        app.state.fit_mode,
        lang,
    );
    if forms.is_empty() {
        return div().v_flex().child(note(
            l(
                lang,
                "Sem recomendações de formação para este adversário.",
                "No formation recommendations for this opponent.",
            ),
            cx,
        ));
    }
    let mut row = div().h_flex().flex_wrap().items_stretch().gap_3();
    for (idx, f) in forms.into_iter().enumerate() {
        row = row.child(formation_card(idx, f, lang, cx));
    }
    div()
        .v_flex()
        .gap_2()
        .child(note(
            l(
                lang,
                "Formações (com bola → sem bola) classificadas pelas fragilidades do adversário e pela adequação do teu plantel. Mudar a forma para 1 jogo reduz familiaridade — guarda como alternativa ou usa apenas TIs no plano acima.",
                "Formations (in possession → out of possession) ranked by opponent weaknesses and your squad's fit. Switching shape for 1 match costs familiarity — save as an alternative or apply TIs only in the plan above.",
            ),
            cx,
        ))
        .child(row)
}

fn formation_card(
    idx: usize,
    f: OpponentFormation,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let (border, bg, fg, mfg) = {
        let theme = cx.theme();
        (theme.border, theme.background, theme.foreground, theme.muted_foreground)
    };
    let shape_title = if f.ip_form == f.oop_form {
        f.ip_form.to_string()
    } else {
        format!("{} → {}", f.ip_form, f.oop_form)
    };
    let mut badges = div().h_flex().flex_wrap().gap_1().child(badge_pill(
        format!("#{} · {}%", idx + 1, f.score),
        if idx == 0 {
            BadgeTone::Good
        } else {
            BadgeTone::Info
        },
        cx,
    ));
    if f.same_as_base {
        badges = badges.child(badge_pill(
            l(lang, "Forma atual", "Current shape"),
            BadgeTone::Good,
            cx,
        ));
    }
    if let Some(sf) = f.squad_fit {
        badges = badges.child(badge_pill(
            format!("{} {sf}%", l(lang, "XI", "XI fit")),
            BadgeTone::Muted,
            cx,
        ));
    }

    let mut reasons = div().v_flex().gap(px(2.0));
    for r in &f.reasons {
        reasons = reasons.child(
            div()
                .text_xs()
                .text_color(fg)
                .child(format!("• {r}")),
        );
    }

    let use_tac = f.tactic.clone();
    let save_tac = f.tactic;
    let use_btn = (!f.same_as_base).then(|| {
        Button::new(("opp-form-use", idx))
            .outline()
            .xsmall()
            .label(l(lang, "Usar formação", "Use formation"))
            .on_click(cx.listener(move |this, _, _, cx| {
                apply_tactic_to_app(this, use_tac.clone(), true, cx);
                this.state.set_toast(
                    this.state.lang.pick(
                        "Formação recomendada carregada em Tática › Analisar.",
                        "Recommended formation loaded in Tactic › Analyse.",
                    ),
                    ToastKind::Success,
                );
            }))
    });
    let save_btn = Button::new(("opp-form-save", idx))
        .ghost()
        .xsmall()
        .label(l(lang, "Guardar cópia", "Save copy"))
        .on_click(cx.listener(move |this, _, _, cx| {
            let mut copy = save_tac.clone();
            copy.saved_at = Some(this.state.opponent_source.clone());
            this.state.saved_tactics.push(copy.clone());
            this.state.persist();
            this.state.set_toast(
                format!(
                    "{}: {}",
                    this.state.lang.pick("Formação guardada", "Saved formation"),
                    copy.name
                ),
                ToastKind::Success,
            );
            cx.notify();
        }));

    div()
        .v_flex()
        .flex_1()
        .min_w(px(260.0))
        .justify_between()
        .gap_2()
        .p_3()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(border)
        .bg(bg)
        .child(
            div()
                .v_flex()
                .gap_2()
                .child(
                    div()
                        .v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(fg)
                                .child(shape_title),
                        )
                        .child(badges),
                )
                .child(reasons)
                .child(div().text_xs().text_color(mfg).child(f.familiarity_note)),
        )
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_1()
                .pt_1()
                .children(use_btn)
                .child(save_btn),
        )
}
