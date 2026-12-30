//! Opponent › tactical adjustments: toggle FM's Set For scope (Next Match = temporary vs
//! All Matches = permanent), pick which recommended team instructions to include (all non-base
//! items checked by default), and apply them directly to FM in one click. Also shows the
//! opposition-instruction checklist for dangerous players and the Analyse notice banner.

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
use ta_core::data::{known_ti, l, pt_terms, set_ti, ti_by_key, ti_name, ti_opt_name};
use ta_core::planning::TiSection;
use ta_core::types::{Lang, MatchPlan, OpponentDanger, OpponentPlanItem, OpponentReport, Tactic};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ItemState {
    /// Selected to apply (default for non-base recommendations).
    Selected,
    /// Unchecked by the user.
    Unchecked,
    /// Already active in the temporary next-match plan (and different from base).
    Planned,
    /// Already matched by the base tactic (and not overridden to something else by the plan).
    InBase,
}

fn item_state(app: &ArchitectApp, item: &OpponentPlanItem) -> ItemState {
    let in_base = known_ti(&app.state.tactic, item.ti) == Some(item.value);
    let plan_v = app.state.active_plan().and_then(|p| p.ti.get(item.ti).copied());
    if plan_v == Some(item.value) && !in_base {
        return ItemState::Planned;
    }
    if in_base && plan_v.is_none() {
        return ItemState::InBase;
    }
    if app.team_ui.opp_excluded_ti.contains(item.ti) {
        ItemState::Unchecked
    } else {
        ItemState::Selected
    }
}

/// Checked items ready to apply (`key -> target option`), excluding items already identical in base.
fn checked_items(app: &ArchitectApp, rep: &OpponentReport) -> BTreeMap<String, usize> {
    rep.plan
        .iter()
        .filter(|item| {
            matches!(
                item_state(app, item),
                ItemState::Selected | ItemState::Planned
            )
        })
        .map(|item| (item.ti.to_string(), item.value))
        .collect()
}

/// Active `match_plan.ti` overrides that differ from the base tactic and are no longer in `rep.plan`.
fn extra_overrides(app: &ArchitectApp, rep: &OpponentReport) -> Vec<(String, usize)> {
    let Some(plan) = app.state.active_plan() else {
        return Vec::new();
    };
    plan.ti
        .iter()
        .filter(|(k, &v)| {
            known_ti(&app.state.tactic, k) != Some(v) && !rep.plan.iter().any(|i| i.ti == k.as_str())
        })
        .map(|(k, &v)| (k.clone(), v))
        .collect()
}

fn apply_ti_to_base(tactic: &mut Tactic, ti: &BTreeMap<String, usize>) {
    for (key, &value) in ti {
        set_ti(tactic, key, value);
    }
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

pub(super) fn ti_label(key: &str, value: usize, lang: Lang) -> String {
    ti_by_key(key)
        .map(|def| {
            let opt = def.opts.get(value).copied().unwrap_or("");
            format!("{} → {}", ti_name(def, lang), ti_opt_name(opt, lang))
        })
        .unwrap_or_else(|| key.to_string())
}

/// Plan card body: scope toggle + direct Apply in FM toolbar, grouped TI checkboxes, any extra
/// active overrides, and the opposition-instruction checklist.
pub fn plan_panel(app: &ArchitectApp, rep: &OpponentReport, cx: &mut Context<ArchitectApp>) -> Div {
    let lang = app.state.lang;
    let extra = extra_overrides(app, rep);
    let has_active_plan = app
        .state
        .active_plan()
        .is_some_and(|p| p.diff_count(&app.state.tactic) > 0);
    let has_sent = !app.team_ui.opp_sent_keys.is_empty();

    let mut body = div().v_flex().gap_3();
    if rep.plan.is_empty() && !has_active_plan && !has_sent {
        body = body.child(note(
            l(
                lang,
                "Sem diferenças marcadas entre as equipas: mantenha o seu plano.",
                "No major gaps between the two squads: stick to your base plan.",
            ),
            cx,
        ));
    } else {
        body = body.child(toolbar(app, rep, cx)).child(scope_note(app, cx));
        if rep.plan.is_empty() {
            body = body.child(note(
                l(
                    lang,
                    "Sem novas recomendações para a tática atual.",
                    "No new recommendations for your current tactic.",
                ),
                cx,
            ));
        } else {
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
        if !extra.is_empty() {
            body = body.child(extra_overrides_block(&extra, lang, cx));
        }
    }
    if !rep.dangers.is_empty() || !rep.oi_notes.is_empty() {
        body = body.child(oi_checklist(app, &rep.dangers, &rep.oi_notes, cx));
    }
    body
}

pub(super) fn note(text: &str, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text.to_string())
}

fn scope_note(app: &ArchitectApp, cx: &App) -> Div {
    let lang = app.state.lang;
    let next_match = !app.team_ui.opp_all_matches;
    note(
        if next_match {
            l(
                lang,
                "Próximo jogo (temporário): ativa «Definir para › Próximo jogo» no FM (disponível no dia do jogo) e aplica as instruções marcadas sem alterar a tua tática base.",
                "Next match (temporary): toggles FM's \"Set For › Next Match\" (available on match day) and writes the checked instructions without changing your base tactic.",
            )
        } else {
            l(
                lang,
                "Todos os jogos (permanente): ativa «Definir para › Todos os jogos» no FM e aplica as instruções marcadas permanentemente na tua tática base.",
                "All matches (permanent): toggles FM's \"Set For › All Matches\" and applies the checked instructions permanently to your base tactic.",
            )
        },
        cx,
    )
}

fn toolbar(app: &ArchitectApp, rep: &OpponentReport, cx: &mut Context<ArchitectApp>) -> Div {
    let lang = app.state.lang;
    let next_match = !app.team_ui.opp_all_matches;
    let selected = checked_items(app, rep);
    let has_selected = !selected.is_empty();
    let has_active = app
        .state
        .active_plan()
        .is_some_and(|p| p.diff_count(&app.state.tactic) > 0);
    let has_resettable = has_active || !app.team_ui.opp_sent_keys.is_empty();

    let scope_toggle = div()
        .h_flex()
        .items_center()
        .gap_1()
        .child(
            if next_match {
                Button::new("mp-scope-next").primary()
            } else {
                Button::new("mp-scope-next").outline()
            }
            .xsmall()
            .label(l(lang, "Próximo jogo", "Next match"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.team_ui.opp_all_matches = false;
                cx.notify();
            })),
        )
        .child(
            if !next_match {
                Button::new("mp-scope-all").primary()
            } else {
                Button::new("mp-scope-all").outline()
            }
            .xsmall()
            .label(l(lang, "Todos os jogos", "All matches"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.team_ui.opp_all_matches = true;
                cx.notify();
            })),
        );

    let fm_selected = selected.clone();
    let apply_fm_btn = {
        let btn_lbl = if next_match {
            l(lang, "Aplicar no FM (próximo jogo)", "Apply in FM (next match)")
        } else {
            l(lang, "Aplicar no FM (todos os jogos)", "Apply in FM (all matches)")
        };
        let tip = if next_match {
            l(
                lang,
                "Liga «Definir para › Próximo jogo» no FM e escreve as instruções marcadas (temporário; só no dia do jogo).",
                "Switches FM to \"Set For › Next Match\" and writes the checked instructions (temporary; match day only).",
            )
        } else {
            l(
                lang,
                "Liga «Definir para › Todos os jogos» no FM e escreve as instruções marcadas permanentemente na tática.",
                "Switches FM to \"Set For › All Matches\" and writes the checked instructions permanently to the tactic.",
            )
        };
        let mut b = fm_button(
            app,
            "mp-apply-fm",
            btn_lbl,
            tip,
            app.analyse_ui.bridge_running || !has_selected,
            move |this, cx| spawn_apply_fm(this, fm_selected.clone(), next_match, cx),
            cx,
        );
        if app.state.bridge_status.ready && has_selected && !app.analyse_ui.bridge_running {
            b = b.primary();
        }
        b
    };

    let reset_keys = collect_reset_keys(app, rep);
    let reset_fm_btn = has_resettable.then(|| {
        fm_button(
            app,
            "mp-reset-fm",
            l(lang, "Repor no FM", "Reset in FM"),
            l(
                lang,
                "Escreve os valores da tua tática base de volta no FM e limpa o plano temporário.",
                "Writes your base tactic values back to FM and clears the temporary plan.",
            ),
            app.analyse_ui.bridge_running || reset_keys.is_empty(),
            move |this, cx| spawn_reset_fm(this, reset_keys.clone(), next_match, cx),
            cx,
        )
    });

    let local_selected = selected;
    let apply_local_btn = Button::new("mp-apply-local")
        .outline()
        .small()
        .disabled(!has_selected)
        .label(l(lang, "Aplicar na app", "Apply in app"))
        .on_click(cx.listener(move |this, _, _, cx| {
            apply_locally(this, &local_selected, next_match, cx);
        }));

    div()
        .v_flex()
        .gap_2()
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
                        .text_color(cx.theme().muted_foreground)
                        .child(l(lang, "Aplicar para:", "Set for:")),
                )
                .child(scope_toggle),
        )
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(apply_fm_btn)
                .child(apply_local_btn)
                .children(reset_fm_btn)
                .when(has_active, |d| {
                    d.child(
                        Button::new("mp-clear-local")
                            .ghost()
                            .small()
                            .label(l(lang, "Limpar plano", "Clear plan"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.state.plan_mut().ti.clear();
                                plan_changed(this, cx);
                            })),
                    )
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
                ),
        )
}

fn collect_reset_keys(app: &ArchitectApp, rep: &OpponentReport) -> Vec<String> {
    let mut keys: BTreeSet<String> = app.team_ui.opp_sent_keys.clone();
    if let Some(p) = app.state.active_plan() {
        keys.extend(p.ti.keys().cloned());
    }
    for item in &rep.plan {
        if app.team_ui.opp_sent_keys.contains(item.ti) {
            keys.insert(item.ti.to_string());
        }
    }
    keys.into_iter().collect()
}

pub(super) fn apply_locally(
    this: &mut ArchitectApp,
    ti: &BTreeMap<String, usize>,
    next_match: bool,
    cx: &mut Context<ArchitectApp>,
) {
    if next_match {
        let plan = this.state.plan_mut();
        for (k, &v) in ti {
            plan.ti.insert(k.clone(), v);
        }
        this.state.set_toast(
            this.state.lang.pick(
                "Plano do próximo jogo guardado na app (tática base inalterada).",
                "Next-match plan saved in the app (base tactic untouched).",
            ),
            ToastKind::Success,
        );
    } else {
        apply_ti_to_base(&mut this.state.tactic, ti);
        for k in ti.keys() {
            this.state.match_plan.ti.remove(k);
        }
        this.state.set_toast(
            this.state.lang.pick(
                "Instruções aplicadas permanentemente à tática base.",
                "Instructions applied permanently to your base tactic.",
            ),
            ToastKind::Success,
        );
    }
    plan_changed(this, cx);
}

fn section_block(
    app: &ArchitectApp,
    sec: TiSection,
    items: &[(usize, &OpponentPlanItem)],
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let lang = app.state.lang;
    let selectable: Vec<&'static str> = items
        .iter()
        .filter(|(_, i)| item_state(app, i) != ItemState::InBase)
        .map(|(_, i)| i.ti)
        .collect();
    let all_checked = !selectable.is_empty()
        && selectable
            .iter()
            .all(|k| !app.team_ui.opp_excluded_ti.contains(*k));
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
        .when(!selectable.is_empty(), |d| {
            let keys = selectable.clone();
            d.child(
                Button::new(("mp-sec-toggle", id))
                    .ghost()
                    .xsmall()
                    .label(if all_checked {
                        l(lang, "Desmarcar secção", "Uncheck section")
                    } else {
                        l(lang, "Marcar secção", "Check section")
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        for &k in &keys {
                            if all_checked {
                                this.team_ui.opp_excluded_ti.insert(k.to_string());
                            } else {
                                this.team_ui.opp_excluded_ti.remove(k);
                            }
                        }
                        cx.notify();
                    })),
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
        ItemState::Selected => (format!("{}", idx + 1), BadgeTone::Info),
        ItemState::Unchecked => (format!("{}", idx + 1), BadgeTone::Muted),
    };
    let checked = matches!(state, ItemState::Selected | ItemState::Planned);
    let key = item.ti;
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
        .when(state != ItemState::InBase, |d| {
            d.child(
                Checkbox::new(("mp-ti-chk", idx))
                    .checked(checked)
                    .on_click(cx.listener(move |this, _: &bool, _, cx| {
                        if checked {
                            this.team_ui.opp_excluded_ti.insert(key.to_string());
                            if this.state.match_plan.ti.remove(key).is_some() {
                                plan_changed(this, cx);
                                return;
                            }
                        } else {
                            this.team_ui.opp_excluded_ti.remove(key);
                        }
                        cx.notify();
                    })),
            )
        })
        .child(badge_pill(badge, tone, cx))
        .child(item_text(item, state, lang, cx))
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
                .child(ti_label(item.ti, item.value, lang)),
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
        .when(state == ItemState::Planned, |d| {
            d.child(note(
                l(
                    lang,
                    "Ativo no plano do próximo jogo.",
                    "Active in your next-match plan.",
                ),
                cx,
            ))
        })
}

fn extra_overrides_block(
    extra: &[(String, usize)],
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let mut col = div()
        .v_flex()
        .gap_1()
        .pt_2()
        .border_t_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .text_xs()
                .font_semibold()
                .text_color(cx.theme().foreground)
                .child(l(
                    lang,
                    "Outros ajustes ativos neste plano",
                    "Other active overrides in this plan",
                )),
        );
    for (idx, (k, v)) in extra.iter().enumerate() {
        let key = k.clone();
        col = col.child(
            div()
                .h_flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(ti_label(k, *v, lang)),
                )
                .child(
                    Button::new(("mp-extra-rm", idx))
                        .ghost()
                        .xsmall()
                        .label(l(lang, "Remover", "Remove"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.state.match_plan.ti.remove(&key);
                            plan_changed(this, cx);
                        })),
                ),
        );
    }
    col
}

/// The dangerous players' opposition instructions, ticked once set by hand in FM.
fn oi_checklist(
    app: &ArchitectApp,
    dangers: &[OpponentDanger],
    oi_notes: &[String],
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let lang = app.state.lang;
    let done = app.state.active_plan().map(|p| &p.ois_done);
    let mut col = oi_header(lang, cx);
    for text in oi_notes {
        col = col.child(
            div()
                .px_2()
                .py(px(4.0))
                .rounded(px(RADIUS))
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().muted)
                .text_xs()
                .text_color(cx.theme().foreground)
                .child(text.clone()),
        );
    }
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
                .child(l(
                    lang,
                    "Instruções de adversário (no FM, à mão)",
                    "Opposition instructions (by hand in FM)",
                )),
        )
        .child(note(
            l(
                lang,
                "A ponte ainda não escreve instruções de adversário: define-as no FM › Instruções de Adversário e marca-as aqui. As marcas acabam com este adversário.",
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

/// Tactic › Analyse notice while a temporary next-match plan overrides ≥1 base team instruction.
pub fn plan_banner(app: &ArchitectApp, cx: &mut Context<ArchitectApp>) -> Option<Div> {
    let plan = app.state.active_plan()?;
    let diffs = plan.diff_count(&app.state.tactic);
    if diffs == 0 {
        return None;
    }
    let lang = app.state.lang;
    let theme = cx.theme();
    let opp_name = if app.state.opponent_source.trim().is_empty() {
        l(lang, "o adversário", "your opponent")
    } else {
        app.state.opponent_source.as_str()
    };
    let text = match (lang, diffs) {
        (Lang::Pt, 1) => format!(
            "Plano do próximo jogo contra {opp_name}: 1 instrução de equipa diferente. Este ecrã mostra a tua tática base."
        ),
        (Lang::Pt, n) => format!(
            "Plano do próximo jogo contra {opp_name}: {n} instruções de equipa diferentes. Este ecrã mostra a tua tática base."
        ),
        (Lang::En, 1) => format!(
            "Next-match plan vs {opp_name}: 1 team instruction differs. This screen shows your base tactic."
        ),
        (Lang::En, n) => format!(
            "Next-match plan vs {opp_name}: {n} team instructions differ. This screen shows your base tactic."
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
                        this.state.match_plan.ti.clear();
                        plan_changed(this, cx);
                    })),
            ),
    )
}

/// Applies `ti` directly to FM after toggling Team Instructions › Set For (`next_match`),
/// off-thread, and updates local app state to match on success.
pub(super) fn spawn_apply_fm(
    this: &mut ArchitectApp,
    ti: BTreeMap<String, usize>,
    next_match: bool,
    cx: &mut Context<ArchitectApp>,
) {
    if this.analyse_ui.bridge_running || ti.is_empty() {
        return;
    }
    let lang = this.state.lang;
    let opp_key = this.state.opponent_key.clone();
    let payload = ti.clone();
    this.analyse_ui.bridge_running = true;
    this.state.set_busy(
        if next_match {
            l(
                lang,
                "A aplicar no FM (próximo jogo)…",
                "Applying in FM (next match)…",
            )
        } else {
            l(
                lang,
                "A aplicar no FM (todos os jogos)…",
                "Applying in FM (all matches)…",
            )
        },
        None,
    );
    cx.notify();
    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move {
                BackendBridgeTransport::client(lang).apply_team_instructions(&payload, next_match)
            })
            .await;
        let _ = this.update(cx, |this, cx| {
            this.analyse_ui.bridge_running = false;
            this.state.clear_busy();
            match res {
                Ok(lines) => {
                    if this.state.opponent_key == opp_key {
                        if next_match {
                            let plan = this.state.plan_mut();
                            for (k, &v) in &ti {
                                plan.ti.insert(k.clone(), v);
                                this.team_ui.opp_sent_keys.insert(k.clone());
                            }
                        } else {
                            apply_ti_to_base(&mut this.state.tactic, &ti);
                            for k in ti.keys() {
                                this.state.match_plan.ti.remove(k);
                                this.team_ui.opp_sent_keys.remove(k);
                            }
                        }
                        sync_animated_pitch(this, cx);
                        this.state.persist();
                    }
                    this.state.set_toast(lines.join(" · "), ToastKind::Success);
                }
                Err(err) => this.state.set_toast(err.to_string(), ToastKind::Error),
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}

/// Resets `keys` back to the base tactic's values in FM (using the chosen scope) and clears the
/// local temporary plan on success.
fn spawn_reset_fm(
    this: &mut ArchitectApp,
    keys: Vec<String>,
    next_match: bool,
    cx: &mut Context<ArchitectApp>,
) {
    if this.analyse_ui.bridge_running || keys.is_empty() {
        return;
    }
    let lang = this.state.lang;
    let opp_key = this.state.opponent_key.clone();
    let ti: BTreeMap<String, usize> = keys
        .iter()
        .filter_map(|k| Some((k.clone(), known_ti(&this.state.tactic, k)?)))
        .collect();
    if ti.len() < keys.len() {
        let warning = l(
            lang,
            "A tática veio do save e a app não sabe os valores base destas instruções. Repõe-nas no FM.",
            "This tactic came from the save and the app doesn't know the base values of these instructions. Reset them in FM.",
        );
        this.state.set_toast(warning, ToastKind::Warn);
        cx.notify();
        return;
    }
    this.analyse_ui.bridge_running = true;
    this.state.set_busy(
        l(
            lang,
            "A repor instruções base no FM…",
            "Resetting base instructions in FM…",
        ),
        None,
    );
    cx.notify();
    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move {
                BackendBridgeTransport::client(lang).apply_team_instructions(&ti, next_match)
            })
            .await;
        let _ = this.update(cx, |this, cx| {
            this.analyse_ui.bridge_running = false;
            this.state.clear_busy();
            match res {
                Ok(lines) => {
                    if this.state.opponent_key == opp_key {
                        this.state.match_plan.ti.clear();
                        this.team_ui.opp_sent_keys.clear();
                        sync_animated_pitch(this, cx);
                        this.state.persist();
                    }
                    this.state.set_toast(lines.join(" · "), ToastKind::Success);
                }
                Err(err) => this.state.set_toast(err.to_string(), ToastKind::Error),
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}
