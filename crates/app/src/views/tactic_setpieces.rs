//! Tactic › Set Pieces: takers, captains, corner routines (attack/defend diagrams),
//! one-click TI tips and FM Bridge "apply in FM" (explicit click, off-thread).

use crate::state::{BackendBridgeTransport, NavSection, TacticTab, ToastAction, ToastKind};
use crate::views::fm_bridge_ui::{bridge_ready, fm_button, spawn_refresh_bridge_status};
use crate::views::team::sync_animated_pitch;
use crate::widgets::common::{
    badge_pill, empty_state_card, head_font, page_title, panel_title, with_alpha, BadgeTone, RADIUS,
};
use crate::widgets::setpieces_diagram::{setpiece_half_pitch, SetPieceDiagramKind};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use ta_core::data::{
    attr_name, known_ti, l, pt_terms, set_ti, t_name, ti_by_key, ti_name, ti_opt_name,
};
use ta_core::data::setpiece_routines::{SET_PIECES_OVERVIEW_EN, SET_PIECES_OVERVIEW_PT, SET_PIECE_CATEGORIES};
use ta_core::engine::{fm27_set_piece_notes, set_piece_plan};
use ta_core::engine::{rank_routines_in, routine_pool, RoutineEval};
use ta_core::types::{Attr, Lang, Player, SetPiecePlan, SetPieceRole, SetPieceTaker};

/// "Apply in FM" popup: live prompts from the bridge while it waits for the user's clicks in FM,
/// then the result and what is still left to do by hand.
pub struct SpApplyState {
    /// Plan the job was started with (the hand-off list is built from it).
    pub plan: SetPiecePlan,
    /// Messages from the bridge, oldest first; the last one is what the user acts on.
    pub log: Vec<String>,
    pub running: bool,
    /// Popup visible. Closing it while the job runs only hides it.
    pub open: bool,
    pub result: Option<Result<Vec<String>, String>>,
}

/// View-local state of Tactic › Set Pieces.
#[derive(Default)]
pub struct SetPiecesViewState {
    /// Open step of the "set it up in FM27" popup; `None` = closed.
    pub guide_step: Option<usize>,
    /// Apply-in-FM popup/job; `None` = nothing running and nothing to show.
    pub apply: Option<SpApplyState>,
}

fn attrs_line(p: Option<&Player>, ks: &[Attr], lang: Lang) -> String {
    let Some(p) = p else { return String::new() };
    ks.iter()
        .map(|k| {
            format!(
                "{} {}",
                attr_name(*k, lang),
                p.a.get(k).copied().unwrap_or(0.0).round() as i32
            )
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn taker_row(
    label: String,
    who: Option<(&str, &str)>,
    extra: String,
    theme: &gpui_kit::component::theme::Theme,
) -> Div {
    div()
        .h_flex()
        .items_start()
        .gap_3()
        .py_1()
        .border_b_1()
        .border_color(theme.border)
        .text_xs()
        .child(div().w(px(130.0)).flex_shrink_0().text_color(theme.foreground).child(label))
        .child(
            div().w(px(120.0)).flex_shrink_0().v_flex().children(match who {
                Some((name, code)) => vec![
                    div().font_semibold().text_color(theme.foreground).child(name.to_string()),
                    div().text_color(theme.muted_foreground).child(code.to_string()),
                ],
                None => vec![div().text_color(theme.muted_foreground).child("—")],
            }),
        )
        .child(div().flex_1().min_w_0().text_color(theme.muted_foreground).child(extra))
}

fn routine_table(rows: &[SetPieceRole], theme: &gpui_kit::component::theme::Theme) -> Div {
    div().v_flex().children(rows.iter().map(|r| {
        div()
            .h_flex()
            .items_start()
            .gap_3()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .text_xs()
            .child(div().w(px(120.0)).flex_shrink_0().text_color(theme.foreground).child(r.label.clone()))
            .child(
                div()
                    .w(px(110.0))
                    .flex_shrink_0()
                    .font_semibold()
                    .text_color(theme.foreground)
                    .child(r.player_name.clone()),
            )
            .child(div().flex_1().min_w_0().text_color(theme.muted_foreground).child(r.why.clone()))
    }))
}

/// Shared `common::panel` sized for this screen's two-up layout, with a ruled title.
fn panel(title: impl Into<SharedString>, cx: &App) -> Div {
    crate::widgets::common::panel(cx)
        .flex_1()
        .min_w(px(380.0))
        .child(panel_title(title, cx).mb_0())
}

/// Routines shown per category in the recommendations panel.
const ROUTINES_PER_CATEGORY: usize = 2;

fn score_tone(score: f32) -> BadgeTone {
    if score >= 70.0 {
        BadgeTone::Good
    } else if score >= 45.0 {
        BadgeTone::Warn
    } else {
        BadgeTone::Crit
    }
}

/// One ranked routine: name + score, assigned players per key role, unmet thresholds.
fn routine_card(
    e: &RoutineEval,
    pool: &[&Player],
    lang: Lang,
    theme: &gpui_kit::component::theme::Theme,
    cx: &App,
) -> Div {
    let r = e.routine;
    let name_of = |i: usize| pool[i].name.clone();
    let mut card = div()
        .v_flex()
        .gap_1()
        .py_2()
        .border_b_1()
        .border_color(theme.border)
        .text_xs()
        .child(
            div()
                .h_flex()
                .items_start()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(l(lang, r.name_pt, r.name_en)),
                )
                .child(badge_pill(format!("{:.0}", e.score), score_tone(e.score), cx)),
        );
    for a in &e.assignments {
        let role = &r.roles[a.role];
        let who = if a.players.is_empty() {
            "—".to_string()
        } else {
            a.players.iter().map(|&i| name_of(i)).collect::<Vec<_>>().join(", ")
        };
        card = card.child(
            div()
                .h_flex()
                .items_start()
                .gap_2()
                .child(
                    div()
                        .w(px(140.0))
                        .flex_shrink_0()
                        .text_color(theme.muted_foreground)
                        .child(l(lang, role.assignment_pt, role.assignment_en)),
                )
                .child(div().flex_1().min_w_0().text_color(theme.foreground).child(who)),
        );
    }
    if e.unmet.is_empty() {
        card = card.child(div().text_color(theme.muted_foreground).child(l(
            lang,
            "Cumpre todos os requisitos.",
            "Meets every requirement.",
        )));
    } else {
        card = card.child(div().h_flex().flex_wrap().gap_1().children(e.unmet.iter().map(|u| {
            let attr = attr_name(u.threshold.attr, lang);
            let text = match u.player {
                Some(i) => format!("{attr} {} < {} · {}", u.value.round() as i32, u.threshold.min, name_of(i)),
                None => format!("{attr} ≥ {} · {}", u.threshold.min, l(lang, "sem jogador", "no player")),
            };
            badge_pill(text, BadgeTone::Warn, cx)
        })));
    }
    card
}

/// Routine recommendations grouped by category, ranked on the XI.
fn routines_panel(
    pool: &[&Player],
    lang: Lang,
    theme: &gpui_kit::component::theme::Theme,
    cx: &App,
) -> Div {
    let mut cats = div().h_flex().flex_wrap().items_start().gap_4();
    for info in SET_PIECE_CATEGORIES.iter() {
        let mut col = div()
            .v_flex()
            .flex_1()
            .min_w(px(320.0))
            .child(
                div()
                    .pb_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .font_semibold()
                    .text_sm()
                    .text_color(theme.foreground)
                    .child(l(lang, info.title_pt, info.title_en)),
            )
            .child(
                div()
                    .pt_1()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(l(lang, info.summary_pt, info.summary_en)),
            );
        for e in rank_routines_in(info.category, pool).iter().take(ROUTINES_PER_CATEGORY) {
            col = col.child(routine_card(e, pool, lang, theme, cx));
        }
        cats = cats.child(col);
    }
    div().h_flex().items_start().child(
        panel(l(lang, "Rotinas recomendadas", "Recommended routines"), cx)
            .child(div().text_xs().text_color(theme.muted_foreground).child(l(
                lang,
                SET_PIECES_OVERVIEW_PT,
                SET_PIECES_OVERVIEW_EN,
            )))
            .child(cats),
    )
}

/// Takes the messages the job thread queued since the last call.
fn drain_feed(feed: &Mutex<Vec<String>>) -> Vec<String> {
    feed.lock().map(|mut f| std::mem::take(&mut *f)).unwrap_or_default()
}

/// Adds the bridge's live messages to the popup log; the busy bar shows the latest one too, so the
/// instruction stays visible while the popup is hidden.
fn push_apply_messages(app: &mut ArchitectApp, msgs: Vec<String>) {
    let Some(last) = msgs.last().cloned() else { return };
    if let Some(a) = app.setpiece_ui.apply.as_mut() {
        a.log.extend(msgs);
    }
    if let Some(b) = app.state.busy.as_mut() {
        b.label = last;
    }
}

/// Applies the set-piece plan in FM27 via the bridge. The bridge call runs on a background thread and
/// queues every `say(..)` prompt into a shared list; a foreground loop drains it every 250 ms into the
/// popup until the job ends.
fn spawn_apply_set_pieces(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    if let Some(a) = app.setpiece_ui.apply.as_mut() {
        // One job at a time; clicking again just brings the popup back.
        a.open = true;
        cx.notify();
        return;
    }
    let squad = app.state.squad.clone();
    let Some(plan) = set_piece_plan(&app.state.tactic, &squad, &app.state.opponent, app.state.fit_mode, lang) else {
        app.state.set_toast_action(
            l(lang, "Escolha o XI primeiro (Tática › Analisar).", "Pick the XI first (Tactic › Analyse)."),
            ToastKind::Warn,
            ToastAction::navigate(
                l(lang, "Abrir Analisar", "Open Analyse"),
                NavSection::Tactic,
                None,
                Some(TacticTab::Analyse),
            ),
        );
        cx.notify();
        return;
    };
    close_guide(app);
    app.setpiece_ui.apply = Some(SpApplyState {
        plan: plan.clone(),
        log: Vec::new(),
        running: true,
        open: true,
        result: None,
    });
    app.state.set_busy(
        l(
            lang,
            "A aplicar as bolas paradas no FM — no FM, abra Táticas › Bolas paradas",
            "Applying set pieces in FM — in FM, open Tactics › Set Pieces",
        ),
        None,
    );
    cx.notify();
    cx.spawn(async move |this, cx| {
        let feed: Arc<Mutex<Vec<String>>> = Arc::default();
        let finished = Arc::new(AtomicBool::new(false));
        let job = cx.background_executor().spawn({
            let feed = feed.clone();
            let finished = finished.clone();
            async move {
                /// Flags the end of the job even if the bridge call panics.
                struct Finished(Arc<AtomicBool>);
                impl Drop for Finished {
                    fn drop(&mut self) {
                        self.0.store(true, Ordering::Release);
                    }
                }
                let _finished = Finished(finished);
                let mut client = BackendBridgeTransport::client(lang);
                // The bridge repeats the same prompt every poll; queue it once until it changes.
                let mut last = String::new();
                client.apply_set_pieces(&plan, &squad, |m| {
                    if m != last {
                        last = m.to_string();
                        if let Ok(mut f) = feed.lock() {
                            f.push(last.clone());
                        }
                    }
                })
            }
        });
        while !finished.load(Ordering::Acquire) {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let msgs = drain_feed(&feed);
            if msgs.is_empty() {
                continue;
            }
            let alive = this.update(cx, |this, cx| {
                push_apply_messages(this, msgs);
                cx.notify();
            });
            if alive.is_err() {
                return;
            }
        }
        let res = job.await.map_err(|e| e.to_string());
        let tail = drain_feed(&feed);
        let _ = this.update(cx, |this, cx| {
            push_apply_messages(this, tail);
            this.state.clear_busy();
            let lang = this.state.lang;
            let on_screen = this.section == NavSection::Tactic && this.tactic_tab == TacticTab::SetPieces;
            match this.setpiece_ui.apply.as_mut() {
                // Popup in front of the user: it shows the outcome itself, no toast.
                Some(a) if a.open && on_screen => {
                    a.running = false;
                    a.result = Some(res);
                }
                // Hidden (or on another screen): report it as a toast and drop the job.
                _ => {
                    this.setpiece_ui.apply = None;
                    match res {
                        Ok(done) => {
                            let mut msg = l(lang, "Bolas paradas aplicadas no FM", "Set pieces applied in FM").to_string();
                            if !done.is_empty() {
                                msg.push_str(": ");
                                msg.push_str(&done.join(" · "));
                            }
                            msg.push_str(l(
                                lang,
                                ". Penáltis, lançamentos longos e capitães: siga a ficha.",
                                ". Penalties, long throws and captains: follow the sheet.",
                            ));
                            this.state.set_toast_action(
                                msg,
                                ToastKind::Success,
                                ToastAction::navigate(
                                    l(lang, "Abrir Bolas Paradas", "Open Set Pieces"),
                                    NavSection::Tactic,
                                    None,
                                    Some(TacticTab::SetPieces),
                                ),
                            );
                        }
                        Err(e) => this.state.set_toast(e, ToastKind::Error),
                    }
                }
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}

/// Renders Tactic › Set Pieces.
pub fn render_setpieces(app: &ArchitectApp, cx: &mut Context<ArchitectApp>) -> impl IntoElement {
    let lang = app.state.lang;
    let theme = cx.theme().clone();
    let ps = &app.state.squad;

    if ps.len() < 11 {
        let go = Button::new("sp-go-squad")
            .primary()
            .small()
            .label(l(lang, "Ir para o plantel", "Go to squad"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.section = NavSection::Team;
                cx.notify();
            }))
            .into_any_element();
        return div()
            .child(empty_state_card(
                l(lang, "Carregue o plantel primeiro", "Load your squad first"),
                l(
                    lang,
                    "As bolas paradas são escolhidas a partir dos atributos dos jogadores do teu XI.",
                    "Set-piece takers are picked from the attributes of the players in your XI.",
                ),
                Some(go),
                cx,
            ))
            .into_any_element();
    }

    let Some(r) = set_piece_plan(&app.state.tactic, ps, &app.state.opponent, app.state.fit_mode, lang) else {
        return div()
            .child(empty_state_card(
                l(lang, "Não consegui montar o XI", "Couldn't build the XI"),
                l(
                    lang,
                    "Atribua jogadores às posições em Tática › Analisar.",
                    "Assign players to the slots in Tactic › Analyse.",
                ),
                None,
                cx,
            ))
            .into_any_element();
    };

    let pm: HashMap<&str, &Player> = ps.iter().map(|p| (p.id.as_str(), p)).collect();
    let pl = |id: &str| pm.get(id).copied();
    let has_opp = !app.state.opponent.is_empty();

    // Header
    let header = div()
        .h_flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .v_flex()
                .flex_1()
                .min_w(px(240.0))
                .gap(px(2.0))
                .child(page_title(l(lang, "Bolas paradas & capitães", "Set pieces & captains"), cx))
                .child(div().text_xs().text_color(theme.muted_foreground).child(format!(
                    "{} “{}”. {}",
                    l(lang, "Escolhidos entre o XI de", "Picked from the XI of"),
                    t_name(&app.state.tactic, lang),
                    if has_opp {
                        l(
                            lang,
                            "Marcações individuais contra os mais fortes no ar do adversário carregado.",
                            "Man-marking against the loaded opponent's strongest players in the air.",
                        )
                    } else {
                        l(
                            lang,
                            "Carregue o adversário para marcações individuais nominais.",
                            "Load the opponent for named man-marking assignments.",
                        )
                    }
                ))),
        )
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("sp-guide")
                        .primary()
                        .small()
                        .label(l(lang, "Passo a passo no FM27", "Step by step in FM27"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.setpiece_ui.guide_step = Some(0);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("sp-to-sheet")
                        .outline()
                        .small()
                        .label(l(lang, "Ver na Ficha para o FM27", "View in the FM27 sheet"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.tactic_tab = TacticTab::Fm27Sheet;
                            cx.notify();
                        })),
                )
                .child(fm_button(
                    app,
                    "sp-bridge",
                    l(lang, "Aplicar no FM", "Apply in FM"),
                    l(
                        lang,
                        "Aplica os marcadores e as rotinas de bolas paradas no FM. No FM, abra Táticas › Bolas paradas.",
                        "Applies the takers and set-piece routines in FM. In FM, open Tactics › Set Pieces.",
                    ),
                    app.setpiece_ui.apply.as_ref().is_some_and(|a| a.running),
                    spawn_apply_set_pieces,
                    cx,
                ))
                .when(app.setpiece_ui.apply.as_ref().is_some_and(|a| a.running && !a.open), |d| {
                    d.child(
                        Button::new("sp-apply-progress")
                            .outline()
                            .small()
                            .label(l(lang, "Ver o que fazer no FM", "Show what to do in FM"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(a) = this.setpiece_ui.apply.as_mut() {
                                    a.open = true;
                                }
                                cx.notify();
                            })),
                    )
                }),
        );

    // Takers table
    let curve = l(lang, "curva ", "swing ");
    let corner_extra = |c: &ta_core::types::CornerTaker| match &c.swing {
        Some(s) => format!("{curve}{s}"),
        None => attrs_line(pl(&c.player_id), &[Attr::Cor, Attr::Cro], lang),
    };
    let mut takers = panel(l(lang, "Marcadores", "Takers"), cx)
        .child(taker_row(
            l(lang, "Cantos do lado direito", "Corners (right side)").into(),
            Some((&r.corner_right.player_name, &r.corner_right.code)),
            corner_extra(&r.corner_right),
            &theme,
        ))
        .child(taker_row(
            l(lang, "Cantos do lado esquerdo", "Corners (left side)").into(),
            Some((&r.corner_left.player_name, &r.corner_left.code)),
            corner_extra(&r.corner_left),
            &theme,
        ))
        .child(taker_row(
            l(lang, "Livres directos", "Direct free kicks").into(),
            r.fk_direct.as_ref().map(|x| (x.player_name.as_str(), x.code.as_str())),
            match &r.fk_direct {
                Some(x) => attrs_line(pl(&x.player_id), &[Attr::Fre, Attr::Tec, Attr::Lon], lang),
                None => l(lang, "ninguém com Livres ≥ 14 — cruzar", "nobody with Free Kicks ≥ 14 — cross it").into(),
            },
            &theme,
        ))
        .child(taker_row(
            l(lang, "Livres para cruzar", "Crossed free kicks").into(),
            r.fk_cross.as_ref().map(|x| (x.player_name.as_str(), x.code.as_str())),
            r.fk_cross
                .as_ref()
                .map(|x| attrs_line(pl(&x.player_id), &[Attr::Fre, Attr::Cro], lang))
                .unwrap_or_default(),
            &theme,
        ));
    for (i, x) in r.pens.iter().enumerate() {
        takers = takers.child(taker_row(
            format!("{} — {}", l(lang, "Penáltis", "Penalties"), match lang {
                Lang::Pt => format!("{}.º", i + 1),
                _ => format!("#{}", i + 1),
            }),
            Some((&x.player_name, &x.code)),
            attrs_line(pl(&x.player_id), &[Attr::Pen, Attr::Cmp], lang),
            &theme,
        ));
    }
    takers = takers
        .child(taker_row(
            l(lang, "Lançamentos longos", "Long throws").into(),
            r.long_throw.as_ref().map(|x| (x.player_name.as_str(), x.code.as_str())),
            match &r.long_throw {
                Some(x) => attrs_line(pl(&x.player_id), &[Attr::Lth], lang),
                None => l(lang, "ninguém com Lançamentos Longos ≥ 14", "nobody with Long Throws ≥ 14").into(),
            },
            &theme,
        ))
        .child(taker_row(
            l(lang, "Capitão", "Captain").into(),
            r.caps.first().map(|x| (x.player_name.as_str(), x.code.as_str())),
            r.caps
                .first()
                .map(|x| attrs_line(pl(&x.player_id), &[Attr::Ldr, Attr::Det], lang))
                .unwrap_or_default(),
            &theme,
        ))
        .child(taker_row(
            l(lang, "Vice-capitão", "Vice-captain").into(),
            r.caps.get(1).map(|x| (x.player_name.as_str(), x.code.as_str())),
            r.caps
                .get(1)
                .map(|x| attrs_line(pl(&x.player_id), &[Attr::Ldr, Attr::Det], lang))
                .unwrap_or_default(),
            &theme,
        ))
        .child(div().text_xs().text_color(theme.muted_foreground).child(l(
            lang,
            "Sem dados do pé preferido o efeito do canto não é indicado. O plantel lido do save (fmsave) tem o pé.",
            "Without preferred-foot data the corner swing isn't shown. The squad read from the save (fmsave) has it.",
        )));

    // Tips
    let mut tips = panel(l(lang, "Ideias para os cantos e livres", "Ideas for corners and free kicks"), cx);
    if r.tips.is_empty() {
        tips = tips.child(div().text_xs().text_color(theme.muted_foreground).child(l(
            lang,
            "Nada a destacar.",
            "Nothing to highlight.",
        )));
    }
    for (i, tp) in r.tips.iter().enumerate() {
        let def = tp.ti.and_then(ti_by_key);
        let on = match (def, tp.value) {
            (Some(d), Some(v)) => known_ti(&app.state.tactic, d.key) == Some(v),
            _ => false,
        };
        let mut body = div()
            .v_flex()
            .flex_1()
            .gap_1()
            .min_w_0()
            .child(div().text_xs().text_color(theme.foreground).child(tp.text.clone()));
        if let (Some(d), Some(v), false) = (def, tp.value, on) {
            let key = d.key;
            let label = format!(
                "{} → {}",
                ti_name(d, lang),
                ti_opt_name(d.opts.get(v).copied().unwrap_or(""), lang)
            );
            body = body.child(
                div().child(
                    Button::new(("sp-tip", i))
                        .outline()
                        .xsmall()
                        .label(label.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            set_ti(&mut this.state.tactic, key, v);
                            sync_animated_pitch(this, cx);
                            this.state.persist();
                            this.state.set_toast(label.clone(), ToastKind::Success);
                            cx.notify();
                        })),
                ),
            );
        }
        tips = tips.child(
            div()
                .h_flex()
                .items_start()
                .gap_2()
                .py_1()
                .child(badge_pill(
                    if on { "✓".to_string() } else { (i + 1).to_string() },
                    if on { BadgeTone::Good } else { BadgeTone::Info },
                    cx,
                ))
                .child(body),
        );
    }

    // Fixed FM27 notes (squad-independent), apart from the tips above so "Nothing to highlight" can show.
    let notes = panel(l(lang, "Notas FM27", "FM27 notes"), cx).children(
        fm27_set_piece_notes(lang)
            .map(|n| div().py_1().text_xs().text_color(theme.foreground).child(n)),
    );

    // Routines
    let attack = panel(l(lang, "Canto ofensivo", "Attacking corner"), cx)
        .child(setpiece_half_pitch(
            &r.attack,
            SetPieceDiagramKind::Attack,
            l(
                lang,
                "Canto do lado esquerdo; do outro lado é o espelho.",
                "Corner from the left; the other side is the mirror image.",
            ),
            false,
            cx,
        ))
        .child(routine_table(&r.attack, &theme));
    let defend = panel(
        format!("{} — {}", l(lang, "Canto defensivo", "Defending corner"), r.system),
        cx,
    )
    .child(setpiece_half_pitch(
        &r.defend,
        SetPieceDiagramKind::Defend,
        l(
            lang,
            "Posições sem bola no canto contra.",
            "Off-ball positions when defending a corner.",
        ),
        true,
        cx,
    ))
    .child(routine_table(&r.defend, &theme));

    div()
        .v_flex()
        .gap_4()
        .child(header)
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_start()
                .gap_4()
                .child(takers)
                .child(tips)
                .child(notes),
        )
        .child(div().h_flex().flex_wrap().items_start().gap_4().child(attack).child(defend))
        .child(routines_panel(&routine_pool(&app.state.tactic, ps), lang, &theme, cx))
        .into_any_element()
}

const GUIDE_STEPS: usize = 4;

fn close_guide(app: &mut ArchitectApp) {
    app.setpiece_ui.guide_step = None;
    if !app.state.setpiece_guide_seen {
        app.state.setpiece_guide_seen = true;
        app.state.persist();
    }
}

/// Closes the apply popup: while the job runs it only hides it, otherwise the state is dropped.
fn close_apply(app: &mut ArchitectApp) {
    match app.setpiece_ui.apply.as_mut() {
        Some(a) if a.running => a.open = false,
        _ => app.setpiece_ui.apply = None,
    }
}

/// One "job → player" line of the guide; `fm` is the matching in-game option, when known.
fn guide_row(job: String, who: String, code: String, fm: Option<String>, theme: &gpui_kit::component::theme::Theme) -> Div {
    div()
        .h_flex()
        .items_start()
        .gap_3()
        .py_1()
        .border_b_1()
        .border_color(theme.border)
        .text_xs()
        .child(div().w(px(170.0)).flex_shrink_0().text_color(theme.foreground).child(job))
        .child(
            div()
                .w(px(170.0))
                .flex_shrink_0()
                .h_flex()
                .gap_2()
                .child(div().font_semibold().text_color(theme.foreground).child(who))
                .child(div().text_color(theme.muted_foreground).child(code)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(theme.primary)
                .children(fm.map(|f| format!("→ “{f}”"))),
        )
}

fn guide_text(s: String, theme: &gpui_kit::component::theme::Theme) -> Div {
    div().text_sm().text_color(theme.foreground).child(s)
}

fn guide_note(s: String, theme: &gpui_kit::component::theme::Theme) -> Div {
    div().text_xs().text_color(theme.muted_foreground).child(s)
}

fn guide_body(
    step: usize,
    r: &SetPiecePlan,
    lang: Lang,
    term: &dyn Fn(&str) -> String,
    theme: &gpui_kit::component::theme::Theme,
) -> Div {
    let body = div().v_flex().gap_2();
    let who = |x: Option<(&str, &str)>| match x {
        Some((n, c)) => (n.to_string(), c.to_string()),
        None => ("—".to_string(), String::new()),
    };
    match step {
        0 => body
            .child(guide_text(
                match lang {
                    Lang::Pt => format!("No FM27, abra {} › {}.", term("Tactics"), term("Set Pieces")),
                    Lang::En => format!("In FM27, open {} › {}.", term("Tactics"), term("Set Pieces")),
                },
                theme,
            ))
            .child(guide_text(
                l(
                    lang,
                    "Deixe esta janela ao lado do FM e siga os passos: primeiro os marcadores, depois o canto ofensivo e por fim o canto defensivo.",
                    "Keep this window next to FM and follow the steps: takers first, then the attacking corner, then the defending corner.",
                )
                .to_string(),
                theme,
            ))
            .child(guide_note(
                l(
                    lang,
                    "Com o plugin ligado, «Aplicar no FM» faz os marcadores de cantos e livres directos, a marcação do canto e as duas rotinas de cantos por si (com este ecrã aberto no FM). Penáltis, lançamentos longos e capitães continuam a ser feitos à mão.",
                    "With the plugin connected, “Apply in FM” sets the corner and direct free-kick takers, the corner delivery and both corner routines for you (with this screen open in FM). Penalties, long throws and captains are still set by hand.",
                )
                .to_string(),
                theme,
            )),
        1 => {
            let mut b = body.child(guide_text(
                l(lang, "Escolha estes jogadores em cada lista:", "Pick these players in each list:").to_string(),
                theme,
            ));
            let mut rows: Vec<(String, (String, String))> = vec![
                (
                    l(lang, "Cantos do lado direito", "Corners (right side)").to_string(),
                    who(Some((&r.corner_right.player_name, &r.corner_right.code))),
                ),
                (
                    l(lang, "Cantos do lado esquerdo", "Corners (left side)").to_string(),
                    who(Some((&r.corner_left.player_name, &r.corner_left.code))),
                ),
                (
                    l(lang, "Livres directos", "Direct free kicks").to_string(),
                    who(r.fk_direct.as_ref().map(|x| (x.player_name.as_str(), x.code.as_str()))),
                ),
                (
                    l(lang, "Livres para cruzar", "Crossed free kicks").to_string(),
                    who(r.fk_cross.as_ref().map(|x| (x.player_name.as_str(), x.code.as_str()))),
                ),
            ];
            for (i, x) in r.pens.iter().enumerate() {
                rows.push((
                    format!("{} {}", l(lang, "Penáltis —", "Penalties —"), i + 1),
                    who(Some((&x.player_name, &x.code))),
                ));
            }
            rows.push((
                l(lang, "Lançamentos longos", "Long throws").to_string(),
                who(r.long_throw.as_ref().map(|x| (x.player_name.as_str(), x.code.as_str()))),
            ));
            rows.push((
                l(lang, "Capitão", "Captain").to_string(),
                who(r.caps.first().map(|x| (x.player_name.as_str(), x.code.as_str()))),
            ));
            rows.push((
                l(lang, "Vice-capitão", "Vice-captain").to_string(),
                who(r.caps.get(1).map(|x| (x.player_name.as_str(), x.code.as_str()))),
            ));
            for (job, (n, c)) in rows {
                b = b.child(guide_row(job, n, c, None, theme));
            }
            b.child(guide_note(
                l(
                    lang,
                    "Penáltis: ponha-os nesta ordem, o 1 bate primeiro.",
                    "Penalties: put them in this order, number 1 takes the first one.",
                )
                .to_string(),
                theme,
            ))
        }
        2 | 3 => {
            let attack = step == 2;
            let (tab, rows) = if attack { ("Attacking", &r.attack) } else { ("Defending", &r.defend) };
            let mut b = body.child(guide_text(
                match lang {
                    Lang::Pt => format!(
                        "{}Abra o separador {} e escolha {}. Dê a cada jogador a sua tarefa:",
                        if attack { "" } else { "Ainda em cantos: " },
                        term("Corners"),
                        term(tab)
                    ),
                    Lang::En => format!(
                        "{}Open the {} tab and pick {}. Give each player his job:",
                        if attack { "" } else { "Still on corners: " },
                        term("Corners"),
                        term(tab)
                    ),
                },
                theme,
            ));
            if !attack {
                b = b.child(guide_note(format!("{} {}", l(lang, "Sistema de marcação:", "Marking system:"), r.system), theme));
            }
            for x in rows {
                // Only the options the bridge and the FM27 recordings agree on are named.
                let fm = match (attack, x.key.as_str()) {
                    (true, "far") => Some(term("Attack Far Post")),
                    (true, "near") => Some(term("Attack Near Post")),
                    (true, k) if k.starts_with("back") => Some(term("Stay Back")),
                    _ => None,
                };
                b = b.child(guide_row(x.label.clone(), x.player_name.clone(), x.code.clone(), fm, theme));
            }
            b.child(guide_note(
                l(
                    lang,
                    "O diagrama no ecrã Bolas paradas mostra onde fica cada um.",
                    "The diagram on the Set Pieces screen shows where each one stands.",
                )
                .to_string(),
                theme,
            ))
        }
        _ => body,
    }
}

/// Step-by-step popup for setting the plan up in FM27's Set Pieces screen. Opens by itself the first
/// time the screen has a plan, and from the header button afterwards.
pub fn render_setpiece_guide(app: &ArchitectApp, cx: &mut Context<ArchitectApp>) -> Option<AnyElement> {
    if let Some(popup) = render_apply_popup(app, cx) {
        return Some(popup);
    }
    let step = app
        .setpiece_ui
        .guide_step
        .or((!app.state.setpiece_guide_seen).then_some(0))?
        .min(GUIDE_STEPS - 1);
    if app.state.squad.len() < 11 {
        return None;
    }
    let lang = app.state.lang;
    let r = set_piece_plan(&app.state.tactic, &app.state.squad, &app.state.opponent, app.state.fit_mode, lang)?;
    let theme = cx.theme().clone();
    let pt_names = lang == Lang::Pt && app.state.sheet_names_pt;
    let term = move |s: &str| if pt_names { pt_terms(s) } else { s.to_string() };

    let titles = [
        l(lang, "Abrir Bolas paradas", "Open Set Pieces"),
        l(lang, "Marcadores e capitães", "Takers & captains"),
        l(lang, "Canto ofensivo", "Attacking corner"),
        l(lang, "Canto defensivo", "Defending corner"),
    ];
    let mut steps = div().h_flex().flex_wrap().gap_1();
    for (i, t) in titles.iter().enumerate() {
        steps = steps.child(
            Button::new(("sp-guide-step", i))
                .xsmall()
                .label(format!("{}. {}", i + 1, t))
                .when(i == step, |b| b.primary())
                .when(i != step, |b| b.outline())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.setpiece_ui.guide_step = Some(i);
                    cx.notify();
                })),
        );
    }

    let last = step + 1 == GUIDE_STEPS;
    let footer = div()
        .h_flex()
        .justify_between()
        .items_center()
        .gap_2()
        .child(guide_note(
            match lang {
                Lang::Pt => format!("Passo {} de {GUIDE_STEPS}", step + 1),
                Lang::En => format!("Step {} of {GUIDE_STEPS}", step + 1),
            },
            &theme,
        ))
        .child(
            div()
                .h_flex()
                .gap_2()
                .when(step > 0, |d| {
                    d.child(
                        Button::new("sp-guide-back")
                            .outline()
                            .small()
                            .label(l(lang, "Anterior", "Back"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.setpiece_ui.guide_step = Some(step - 1);
                                cx.notify();
                            })),
                    )
                })
                .child(
                    Button::new("sp-guide-next")
                        .primary()
                        .small()
                        .label(if last { l(lang, "Concluído", "Done") } else { l(lang, "Seguinte", "Next") })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if last {
                                close_guide(this);
                            } else {
                                this.setpiece_ui.guide_step = Some(step + 1);
                            }
                            cx.notify();
                        })),
                ),
        );

    let card = div()
        .v_flex()
        .w(px(660.0))
        .max_h(px(560.0))
        .gap_3()
        .p_5()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(theme.primary)
        .bg(theme.secondary)
        .shadow_lg()
        .child(
            div()
                .h_flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .font_family(head_font())
                        .text_size(px(18.0))
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(l(lang, "Configurar as bolas paradas no FM27", "Set up the set pieces in FM27")),
                )
                .child(
                    Button::new("sp-guide-close")
                        .ghost()
                        .xsmall()
                        .label("✕")
                        .on_click(cx.listener(|this, _, _, cx| {
                            close_guide(this);
                            cx.notify();
                        })),
                ),
        )
        .child(steps)
        .child(
            div()
                .id("sp-guide-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .v_flex()
                .gap_3()
                .child(guide_body(step, &r, lang, &term, &theme))
                .when(step == 0 && bridge_ready(&app.state.bridge_status), |d| {
                    d.child(
                        div().h_flex().child(
                            Button::new("sp-guide-apply")
                                .primary()
                                .small()
                                .label(format!("● {}", l(lang, "Aplicar no FM", "Apply in FM")))
                                .on_click(cx.listener(|this, _, _, cx| spawn_apply_set_pieces(this, cx))),
                        ),
                    )
                }),
        )
        .child(footer);

    Some(overlay(
        card,
        &theme,
        cx.listener(|this, _, _, cx| {
            close_guide(this);
            cx.notify();
        }),
    ))
}

/// Dimmed full-window backdrop with the card centred in it. Clicking outside runs `on_backdrop`.
fn overlay(
    card: Div,
    theme: &gpui_kit::component::theme::Theme,
    on_backdrop: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id("sp-guide-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .bg(with_alpha(theme.background, 0.75))
        .flex()
        .items_center()
        .justify_center()
        .on_click(on_backdrop)
        .child(
            card.id("sp-guide-card")
                .on_click(|_, _, cx| cx.stop_propagation()),
        )
        .into_any_element()
}

fn section_title(s: &str, theme: &gpui_kit::component::theme::Theme) -> Div {
    div().pt_1().text_sm().font_semibold().text_color(theme.foreground).child(s.to_string())
}

/// What the bridge does not set: penalties, long throws, crossed free kicks and the captains.
fn by_hand_rows(plan: &SetPiecePlan, lang: Lang, theme: &gpui_kit::component::theme::Theme) -> Div {
    let who = |x: Option<&SetPieceTaker>| match x {
        Some(x) => (x.player_name.clone(), x.code.clone()),
        None => ("—".to_string(), String::new()),
    };
    let mut rows: Vec<(String, (String, String))> = Vec::new();
    for (i, x) in plan.pens.iter().enumerate() {
        rows.push((format!("{} {}", l(lang, "Penáltis —", "Penalties —"), i + 1), who(Some(x))));
    }
    rows.push((l(lang, "Lançamentos longos", "Long throws").to_string(), who(plan.long_throw.as_ref())));
    rows.push((l(lang, "Livres para cruzar", "Crossed free kicks").to_string(), who(plan.fk_cross.as_ref())));
    rows.push((l(lang, "Capitão", "Captain").to_string(), who(plan.caps.first())));
    rows.push((l(lang, "Vice-capitão", "Vice-captain").to_string(), who(plan.caps.get(1))));
    let mut b = div().v_flex().gap_1();
    for (job, (n, c)) in rows {
        b = b.child(guide_row(job, n, c, None, theme));
    }
    b.child(guide_note(
        l(
            lang,
            "Penáltis: ponha-os nesta ordem, o 1 bate primeiro. O plugin não define estes no FM.",
            "Penalties: put them in this order, number 1 takes the first one. The plugin doesn't set these in FM.",
        )
        .to_string(),
        theme,
    ))
}

/// "Apply in FM" popup: live instruction while the job runs, then result + what is left by hand.
fn render_apply_popup(app: &ArchitectApp, cx: &mut Context<ArchitectApp>) -> Option<AnyElement> {
    let a = app.setpiece_ui.apply.as_ref().filter(|a| a.open)?;
    let lang = app.state.lang;
    let theme = cx.theme().clone();

    let body = if a.running {
        let now = a
            .log
            .last()
            .cloned()
            .unwrap_or_else(|| l(lang, "A ligar ao FM…", "Connecting to FM…").to_string());
        let mut b = div().v_flex().gap_3().child(
            div()
                .v_flex()
                .gap_1()
                .p_4()
                .rounded(px(RADIUS))
                .border_2()
                .border_color(theme.primary)
                .bg(with_alpha(theme.primary, 0.12))
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(theme.primary)
                        .child(l(lang, "Agora:", "Now:")),
                )
                .child(
                    div()
                        .font_family(head_font())
                        .text_size(px(20.0))
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(now),
                ),
        );
        let earlier = a.log.len().saturating_sub(1);
        if earlier > 0 {
            let mut list = div().v_flex().gap_1();
            for m in &a.log[..earlier] {
                list = list.child(
                    div().h_flex().gap_2().text_xs().text_color(theme.muted_foreground)
                        .child(div().text_color(theme.primary).child("✓"))
                        .child(div().flex_1().min_w_0().child(m.clone())),
                );
            }
            b = b.child(list);
        }
        b.child(guide_note(
            l(
                lang,
                "Mantenha Táticas › Bolas paradas › Cantos aberto no FM; carregue em Atacar / Defender quando for pedido. A app continua sozinha (até 2 minutos).",
                "Keep Tactics › Set Pieces › Corners open in FM; click Attacking / Defending when asked. The app continues by itself (up to 2 minutes).",
            )
            .to_string(),
            &theme,
        ))
    } else {
        let mut done = div().v_flex().gap_1();
        match a.result.as_ref() {
            Some(Ok(lines)) if !lines.is_empty() => {
                for x in lines {
                    done = done.child(
                        div().h_flex().gap_2().text_xs().text_color(theme.foreground)
                            .child(div().text_color(theme.primary).child("✓"))
                            .child(div().flex_1().min_w_0().child(x.clone())),
                    );
                }
            }
            Some(Err(e)) => {
                done = done.child(div().text_sm().text_color(theme.danger).child(e.clone()));
            }
            _ => {
                done = done.child(guide_note("—".to_string(), &theme));
            }
        }
        div()
            .v_flex()
            .gap_3()
            .child(section_title(l(lang, "Feito pela app", "Done by the app"), &theme))
            .child(done)
            .child(section_title(l(lang, "Ainda à mão no FM", "Still by hand in FM"), &theme))
            .child(by_hand_rows(&a.plan, lang, &theme))
    };

    let failed = matches!(a.result, Some(Err(_)));
    let footer = div()
        .h_flex()
        .justify_between()
        .items_center()
        .gap_2()
        .child(guide_note(
            if a.running {
                l(
                    lang,
                    "Pode ocultar esta janela: a app continua e avisa no fim.",
                    "You can hide this window: the app keeps going and tells you when it ends.",
                )
            } else {
                ""
            }
            .to_string(),
            &theme,
        ))
        .child(
            div()
                .h_flex()
                .gap_2()
                .when(failed, |d| {
                    d.child(
                        Button::new("sp-apply-manual")
                            .outline()
                            .small()
                            .label(l(lang, "Passo a passo", "Step by step"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.setpiece_ui.apply = None;
                                this.setpiece_ui.guide_step = Some(0);
                                cx.notify();
                            })),
                    )
                })
                .child(
                    Button::new("sp-apply-close")
                        .primary()
                        .small()
                        .label(if a.running { l(lang, "Ocultar", "Hide") } else { l(lang, "Fechar", "Close") })
                        .on_click(cx.listener(|this, _, _, cx| {
                            close_apply(this);
                            cx.notify();
                        })),
                ),
        );

    let card = div()
        .v_flex()
        .w(px(660.0))
        .max_h(px(560.0))
        .gap_3()
        .p_5()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(theme.primary)
        .bg(theme.secondary)
        .shadow_lg()
        .child(
            div()
                .h_flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .font_family(head_font())
                        .text_size(px(18.0))
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(l(lang, "Aplicar as bolas paradas no FM", "Applying the set pieces in FM")),
                )
                .child(
                    Button::new("sp-apply-x")
                        .ghost()
                        .xsmall()
                        .label("✕")
                        .on_click(cx.listener(|this, _, _, cx| {
                            close_apply(this);
                            cx.notify();
                        })),
                ),
        )
        .child(div().id("sp-apply-body").flex_1().min_h_0().overflow_y_scroll().child(body))
        .child(footer);
    Some(overlay(
        card,
        &theme,
        cx.listener(|this, _, _, cx| {
            close_apply(this);
            cx.notify();
        }),
    ))
}
