//! Shown on screens that need a tactic while none is loaded: the ways to get one.

use crate::state::{blank_tactic, NavSection, TacticTab, TeamTab};
use crate::views::fm_bridge_ui::refresh_tactic_button;
use crate::views::team::apply_tactic_to_app;
use crate::widgets::common::{empty_state_card, select_menu_on};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ta_core::data::{l, t as tr, t_name, TEMPLATES};
use ta_core::engine::{auto_pick_xi, tactic_from_template};
use ta_core::types::{Lang, Tactic};

/// Loads a tactic and, when it has no players yet, picks the XI if the squad allows it.
pub(crate) fn start_tactic(
    app: &mut ArchitectApp,
    mut tactic: Tactic,
    cx: &mut Context<ArchitectApp>,
) {
    if tactic.slots.iter().all(|s| s.pid.is_none()) && app.state.squad.len() >= 11 {
        auto_pick_xi(&mut tactic, &app.state.squad, app.state.fit_mode);
    }
    apply_tactic_to_app(app, tactic, false, cx);
    app.selected_slot = None;
}

/// Menu labels for `TEMPLATES`, in order.
pub(crate) fn template_items(lang: Lang) -> Vec<(SharedString, bool)> {
    TEMPLATES
        .iter()
        .map(|tp| {
            (
                format!("{} · {}", tr(lang, tp.name_pt), tp.ip).into(),
                false,
            )
        })
        .collect()
}

/// Starts from `TEMPLATES[ix]`.
pub(crate) fn start_from_template(
    app: &mut ArchitectApp,
    ix: usize,
    cx: &mut Context<ArchitectApp>,
) {
    let tp = &TEMPLATES[ix];
    let mut tactic = tactic_from_template(tp);
    tactic.name = tr(app.state.lang, tp.name_pt);
    start_tactic(app, tactic, cx);
}

pub fn render_no_tactic(app: &ArchitectApp, cx: &mut Context<ArchitectApp>) -> AnyElement {
    let lang = app.state.lang;
    let actions = start_actions(app, lang, cx).into_any_element();
    empty_state_card(
        l(lang, "Ainda não há tática", "No tactic yet"),
        l(
            lang,
            "Gera uma para o teu plantel, começa de um modelo ou abre uma que já tenhas.",
            "Generate one for your squad, start from a template, or open one you already have.",
        ),
        Some(actions),
        cx,
    )
    .into_any_element()
}

fn start_actions(app: &ArchitectApp, lang: Lang, cx: &mut Context<ArchitectApp>) -> Div {
    let entity = cx.entity();
    let names = |tactics: &[Tactic]| -> Vec<(SharedString, bool)> {
        tactics.iter().map(|t| (t_name(t, lang).into(), false)).collect()
    };
    let saved = names(&app.state.saved_tactics);
    let from_save = names(&app.state.save_tactics);
    let button =
        |id: &'static str, label: &'static str| Button::new(id).outline().small().label(label);

    div()
        .h_flex()
        .flex_wrap()
        .justify_center()
        .gap_2()
        .child(
            Button::new("start-generate")
                .primary()
                .small()
                .label(l(lang, "Gerar tática", "Generate tactic"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.section = NavSection::Team;
                    this.team_tab = TeamTab::Generator;
                    cx.notify();
                })),
        )
        .child(select_menu_on(
            button(
                "start-template",
                l(lang, "Escolher modelo…", "Choose template…"),
            ),
            template_items(lang),
            &entity,
            |ix, this, cx| start_from_template(this, ix, cx),
        ))
        .child(refresh_tactic_button(app, "start-from-fm", cx))
        .when(!from_save.is_empty(), |d| {
            d.child(select_menu_on(
                button("start-from-save", l(lang, "Táticas do save", "Tactics in your save")),
                from_save,
                &entity,
                |ix, this, cx| {
                    if let Some(tactic) = this.state.save_tactics.get(ix).cloned() {
                        start_tactic(this, tactic, cx);
                    }
                },
            ))
        })
        .when(!saved.is_empty(), |d| {
            d.child(select_menu_on(
                button("start-saved", l(lang, "Táticas guardadas", "Saved tactics")),
                saved,
                &entity,
                |ix, this, cx| {
                    if let Some(tactic) = this.state.saved_tactics.get(ix).cloned() {
                        apply_tactic_to_app(this, tactic, false, cx);
                    }
                },
            ))
        })
        .child(
            button("start-blank", l(lang, "Quadro em branco", "Blank board")).on_click(
                cx.listener(|this, _, _, cx| start_tactic(this, blank_tactic(this.state.lang), cx)),
            ),
        )
        .child(
            button("start-import", l(lang, "Importar .fmf", "Import .fmf")).on_click(cx.listener(
                |this, _, _, cx| {
                    this.section = NavSection::Tactic;
                    this.tactic_tab = TacticTab::Import;
                    cx.notify();
                },
            )),
        )
}
