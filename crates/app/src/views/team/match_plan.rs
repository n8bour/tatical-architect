//! Opponent › next-match plan: the recommended team instructions applied to the next match only
//! (all, per section or one by one) and undone the same way, opposition instructions ticked once
//! set by hand in FM, and "Send to FM" through Team Instructions › Set For › Next Match.

use super::sync_animated_pitch;
use crate::state::{BackendBridgeTransport, NavSection, TacticTab, TeamTab, ToastKind};
use crate::views::fm_bridge_ui::{fm_button, spawn_refresh_bridge_status};
use crate::widgets::common::{badge_pill, BadgeTone, RADIUS};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::{BTreeMap, BTreeSet};
use ta_core::data::{l, pt_terms, ti_by_key, ti_name, ti_opt_name, ti_val};
use ta_core::planning::TiSection;
use ta_core::types::{Lang, MatchPlan, OpponentDanger, OpponentPlanItem, OpponentReport};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ItemState {
    Pending,
    /// In the next-match plan.
    Planned,
    /// The base tactic already has it.
    InBase,
}

fn item_state(app: &ArchitectApp, item: &OpponentPlanItem) -> ItemState {
    let planned = app
        .state
        .active_plan()
        .is_some_and(|p| p.ti.get(item.ti) == Some(&item.value));
    if planned {
        ItemState::Planned
    } else if ti_val(&app.state.tactic, item.ti) == item.value {
        ItemState::InBase
    } else {
        ItemState::Pending
    }
}

/// Instructions (`ti` key, value) of `items` in `state`.
fn in_state(
    app: &ArchitectApp,
    items: &[&OpponentPlanItem],
    state: ItemState,
) -> Vec<(&'static str, usize)> {
    items
        .iter()
        .filter(|i| item_state(app, i) == state)
        .map(|i| (i.ti, i.value))
        .collect()
}

/// Adds (`on`) or removes instructions from the next-match plan.
fn set_planned(
    this: &mut ArchitectApp,
    items: &[(&'static str, usize)],
    on: bool,
    cx: &mut Context<ArchitectApp>,
) {
    let plan = this.state.plan_mut();
    for &(key, value) in items {
        if on {
            plan.ti.insert(key.to_string(), value);
        } else {
            plan.ti.remove(key);
        }
    }
    plan_changed(this, cx);
}

fn plan_changed(this: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    sync_animated_pitch(this, cx);
    this.state.persist();
    cx.notify();
}

fn section_name(s: TiSection, lang: Lang) -> &'static str {
    match s {
        TiSection::InPossession => l(lang, "Em posse", "In possession"),
        TiSection::Transition => l(lang, "Transição", "Transition"),
        TiSection::OutOfPossession => l(lang, "Sem posse", "Out of possession"),
    }
}

fn item_title(item: &OpponentPlanItem, lang: Lang) -> String {
    ti_by_key(item.ti)
        .map(|def| {
            let opt = def.opts.get(item.value).copied().unwrap_or("");
            format!("{} → {}", ti_name(def, lang), ti_opt_name(opt, lang))
        })
        .unwrap_or_else(|| item.ti.to_string())
}

/// Plan card body: toolbar, one block per section, and the opposition-instruction checklist.
pub fn plan_panel(app: &ArchitectApp, rep: &OpponentReport, cx: &mut Context<ArchitectApp>) -> Div {
    let lang = app.state.lang;
    let mut body = div().v_flex().gap_3();
    if rep.plan.is_empty() {
        body = body.child(note(
            l(
                lang,
                "Sem diferenças marcadas entre as equipas: mantenha o seu plano.",
                "No major gaps between the two squads: stick to your base plan.",
            ),
            cx,
        ));
    } else {
        body = body.child(toolbar(app, rep, cx)).child(note(
            l(
                lang,
                "Só para o próximo jogo: a tua tática base fica igual. «Enviar ao FM» escolhe Instruções de equipa › Definir para › Próximo jogo (só no dia do jogo) e escreve-as; depois do jogo o FM repõe as anteriores.",
                "Next match only: your base tactic stays as it is. \"Send to FM\" picks Team Instructions › Set For › Next Match (match day only) and writes them; after the match FM puts the previous ones back.",
            ),
            cx,
        ));
        for sec in TiSection::ALL {
            let items: Vec<(usize, &OpponentPlanItem)> = rep
                .plan
                .iter()
                .enumerate()
                .filter(|(_, i)| TiSection::of_key(i.ti) == Some(sec))
                .collect();
            if !items.is_empty() {
                body = body.child(section_block(app, sec, &items, cx));
            }
        }
    }
    body.child(oi_checklist(app, &rep.dangers, cx))
}

fn note(text: &str, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text.to_string())
}

fn toolbar(app: &ArchitectApp, rep: &OpponentReport, cx: &mut Context<ArchitectApp>) -> Div {
    let lang = app.state.lang;
    let all: Vec<&OpponentPlanItem> = rep.plan.iter().collect();
    let pending = in_state(app, &all, ItemState::Pending);
    let planned = app.state.active_plan().is_some_and(|p| !p.ti.is_empty());
    div()
        .h_flex()
        .flex_wrap()
        .gap_2()
        .child(
            Button::new("mp-apply-all")
                .primary()
                .small()
                .disabled(pending.is_empty())
                .label(l(
                    lang,
                    "Aplicar tudo ao próximo jogo",
                    "Apply all to next match",
                ))
                .on_click(cx.listener(move |this, _, _, cx| set_planned(this, &pending, true, cx))),
        )
        .when(planned, |d| {
            d.child(
                Button::new("mp-undo-all")
                    .ghost()
                    .small()
                    .label(l(lang, "Desfazer tudo", "Undo all"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.state.plan_mut().ti.clear();
                        plan_changed(this, cx);
                    })),
            )
            .child(send_button(app, send_keys(app, rep), cx))
        })
        .child(
            Button::new("mp-open-sim")
                .outline()
                .small()
                .label(l(lang, "▶ Ver em campo", "▶ View on pitch"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.section = NavSection::Tactic;
                    this.tactic_tab = TacticTab::AnimatedPitch;
                    cx.notify();
                })),
        )
}

/// Instructions "Send to FM" writes: every recommendation (an undone one goes back to the base
/// value) and everything in the plan.
fn send_keys(app: &ArchitectApp, rep: &OpponentReport) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = rep.plan.iter().map(|i| i.ti).collect();
    if let Some(p) = app.state.active_plan() {
        keys.extend(p.ti.keys().filter_map(|k| ti_by_key(k).map(|d| d.key)));
    }
    keys.sort_unstable();
    keys.dedup();
    keys
}

fn send_button(
    app: &ArchitectApp,
    keys: Vec<&'static str>,
    cx: &mut Context<ArchitectApp>,
) -> Button {
    let lang = app.state.lang;
    fm_button(
        app,
        "mp-send-fm",
        l(lang, "Enviar ao FM (próximo jogo)", "Send to FM (next match)"),
        l(
            lang,
            "No dia do jogo, com Instruções de equipa abertas no FM: escolhe «Próximo jogo» e escreve estas instruções (e repõe as que desfizeste).",
            "On match day, with FM's Team Instructions open: picks \"Next Match\" and writes these instructions (and resets the ones you undid).",
        ),
        app.analyse_ui.bridge_running,
        move |this, cx| spawn_send_plan(this, &keys, cx),
        cx,
    )
}

fn section_block(
    app: &ArchitectApp,
    sec: TiSection,
    items: &[(usize, &OpponentPlanItem)],
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let lang = app.state.lang;
    let refs: Vec<&OpponentPlanItem> = items.iter().map(|(_, i)| *i).collect();
    let pending = in_state(app, &refs, ItemState::Pending);
    let planned = in_state(app, &refs, ItemState::Planned);
    let id = sec as usize;
    let header = div()
        .h_flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_1()
                .text_xs()
                .font_semibold()
                .text_color(cx.theme().foreground)
                .child(format!("{} ({})", section_name(sec, lang), items.len())),
        )
        .when(!pending.is_empty(), |d| {
            d.child(
                Button::new(("mp-sec-apply", id))
                    .outline()
                    .xsmall()
                    .label(l(lang, "Aplicar secção", "Apply section"))
                    .on_click(
                        cx.listener(move |this, _, _, cx| set_planned(this, &pending, true, cx)),
                    ),
            )
        })
        .when(!planned.is_empty(), |d| {
            d.child(
                Button::new(("mp-sec-undo", id))
                    .ghost()
                    .xsmall()
                    .label(l(lang, "Desfazer secção", "Undo section"))
                    .on_click(
                        cx.listener(move |this, _, _, cx| set_planned(this, &planned, false, cx)),
                    ),
            )
        });
    let mut col = div().v_flex().gap_2().child(header);
    for &(idx, item) in items {
        col = col.child(item_row(app, idx, item, cx));
    }
    col
}

fn item_row(
    app: &ArchitectApp,
    idx: usize,
    item: &OpponentPlanItem,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let lang = app.state.lang;
    let state = item_state(app, item);
    let (badge, tone) = match state {
        ItemState::Planned => ("✓".to_string(), BadgeTone::Good),
        ItemState::InBase => ("=".to_string(), BadgeTone::Muted),
        ItemState::Pending => (format!("{}", idx + 1), BadgeTone::Info),
    };
    let text = item_text(item, state, lang, cx);
    let action = item_action(state, idx, item, lang, cx);
    let theme = cx.theme();
    div()
        .h_flex()
        .items_start()
        .gap_2()
        .p_2()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .child(badge_pill(badge, tone, cx))
        .child(text)
        .children(action)
}

fn item_text(item: &OpponentPlanItem, state: ItemState, lang: Lang, cx: &App) -> Div {
    let theme = cx.theme();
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
                .child(item_title(item, lang)),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(item.why.clone()),
        )
        .when(state == ItemState::InBase, |d| {
            d.child(note(
                l(
                    lang,
                    "Já está na tua tática base.",
                    "Already in your base tactic.",
                ),
                cx,
            ))
        })
}

/// Apply (pending) or Undo (planned); nothing when the base tactic already has it.
fn item_action(
    state: ItemState,
    idx: usize,
    item: &OpponentPlanItem,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> Option<Button> {
    let one = [(item.ti, item.value)];
    match state {
        ItemState::Pending => Some(
            Button::new(("mp-apply", idx))
                .outline()
                .xsmall()
                .label(l(lang, "Aplicar", "Apply"))
                .on_click(cx.listener(move |this, _, _, cx| set_planned(this, &one, true, cx))),
        ),
        ItemState::Planned => Some(
            Button::new(("mp-undo", idx))
                .ghost()
                .xsmall()
                .label(l(lang, "Desfazer", "Undo"))
                .on_click(cx.listener(move |this, _, _, cx| set_planned(this, &one, false, cx))),
        ),
        ItemState::InBase => None,
    }
}

/// The dangerous players' opposition instructions, ticked once set by hand in FM.
fn oi_checklist(
    app: &ArchitectApp,
    dangers: &[OpponentDanger],
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let lang = app.state.lang;
    let done = app.state.active_plan().map(|p| &p.ois_done);
    let mut col = oi_header(lang, cx);
    let mut n = 0usize;
    for d in dangers {
        col = col.child(danger_row(d, done, n, lang, cx));
        n += d.ois.len();
    }
    col
}

fn oi_header(lang: Lang, cx: &App) -> Div {
    div()
        .v_flex()
        .gap_2()
        .pt_2()
        .border_t_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .text_xs()
                .font_semibold()
                .text_color(cx.theme().foreground)
                .child(l(lang, "Instruções de oposição (no FM, à mão)", "Opposition instructions (by hand in FM)")),
        )
        .child(note(
            l(
                lang,
                "A ponte ainda não escreve instruções de oposição: define-as no FM › Instruções de Oposição e marca-as aqui. As marcas acabam com este adversário.",
                "The bridge can't write opposition instructions yet: set them in FM › Opposition Instructions and tick them here. The ticks end with this opponent.",
            ),
            cx,
        ))
}

/// One dangerous player with a checkbox per opposition instruction; `first_id` numbers them.
fn danger_row(
    d: &OpponentDanger,
    done: Option<&BTreeSet<String>>,
    first_id: usize,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let mut row = div().h_flex().flex_wrap().items_center().gap_2().child(
        div()
            .text_xs()
            .font_semibold()
            .text_color(cx.theme().foreground)
            .child(format!("{} · {}", d.player_name, d.code)),
    );
    for (i, &oi) in d.ois.iter().enumerate() {
        let key = MatchPlan::oi_key(&d.player_id, oi);
        let label = match lang {
            Lang::Pt => pt_terms(oi),
            Lang::En => oi.to_string(),
        };
        row = row.child(
            Checkbox::new(("mp-oi", first_id + i))
                .checked(done.is_some_and(|s| s.contains(&key)))
                .label(label)
                .on_click(cx.listener(move |this, _: &bool, _, cx| toggle_oi(this, &key, cx))),
        );
    }
    row
}

fn toggle_oi(this: &mut ArchitectApp, key: &str, cx: &mut Context<ArchitectApp>) {
    let set = &mut this.state.plan_mut().ois_done;
    if !set.remove(key) {
        set.insert(key.to_string());
    }
    this.state.persist();
    cx.notify();
}

/// Tactic › Analyse notice while a next-match plan is active: Analyse edits the base tactic, so
/// the plan's instructions are not shown there.
pub fn plan_banner(app: &ArchitectApp, cx: &mut Context<ArchitectApp>) -> Option<Div> {
    let plan = app.state.active_plan()?;
    let lang = app.state.lang;
    let theme = cx.theme();
    let text = match lang {
        Lang::Pt => format!(
            "Plano do próximo jogo contra {}: {} instruções de equipa diferentes. Este ecrã mostra a tua tática base.",
            app.state.opponent_source,
            plan.ti.len()
        ),
        Lang::En => format!(
            "Next-match plan vs {}: {} team instructions differ. This screen shows your base tactic.",
            app.state.opponent_source,
            plan.ti.len()
        ),
    };
    Some(
        div()
            .h_flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .p_2()
            .rounded(px(RADIUS))
            .border_1()
            .border_color(theme.border)
            .bg(theme.muted)
            .child(badge_pill("⚑", BadgeTone::Warn, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(theme.foreground)
                    .child(text),
            )
            .child(
                Button::new("mp-banner-open")
                    .outline()
                    .xsmall()
                    .label(l(lang, "Abrir plano", "Open plan"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.section = NavSection::Team;
                        this.team_tab = TeamTab::Opponent;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("mp-banner-end")
                    .ghost()
                    .xsmall()
                    .label(l(lang, "Terminar plano", "End plan"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.state.match_plan = MatchPlan::default();
                        plan_changed(this, cx);
                    })),
            ),
    )
}

/// Writes the plan's instructions (and the base value of any undone recommendation in `keys`)
/// to FM for the next match only, off-thread.
fn spawn_send_plan(this: &mut ArchitectApp, keys: &[&'static str], cx: &mut Context<ArchitectApp>) {
    if this.analyse_ui.bridge_running {
        return;
    }
    let lang = this.state.lang;
    let ti: BTreeMap<String, usize> = {
        let t = this.state.match_tactic();
        keys.iter()
            .map(|k| (k.to_string(), ti_val(&t, k)))
            .collect()
    };
    this.analyse_ui.bridge_running = true;
    this.state.set_busy(
        l(
            lang,
            "A enviar o plano do próximo jogo…",
            "Sending the next-match plan…",
        ),
        None,
    );
    cx.notify();
    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move { BackendBridgeTransport::client(lang).apply_next_match_tis(&ti) })
            .await;
        let _ = this.update(cx, |this, cx| {
            this.analyse_ui.bridge_running = false;
            this.state.clear_busy();
            match res {
                Ok(lines) => this.state.set_toast(lines.join(" · "), ToastKind::Success),
                Err(err) => this.state.set_toast(err.to_string(), ToastKind::Error),
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}
