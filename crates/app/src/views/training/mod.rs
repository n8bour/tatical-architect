//! Training screen: Tactical Understanding priorities, weekly schedule optimizer,
//! rest/condition intensity rules, live coach optimization, full-squad individual
//! development, and mentoring groups with off-thread "Apply in FM" actions.

use crate::views::fm_bridge_ui::{bridge_ready, fm_button};
use crate::widgets::common::page_title;
use crate::ArchitectApp;
use gpui_kit::component::{ActiveTheme, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::{BTreeMap, HashMap};
use ta_core::data::{l, t_name};
use ta_core::types::{
    BridgeCoachAssignments,
    BridgeTrainingApplySummary, CoachAssignmentPlan,
    LivePlayerTraining, LiveTacticalEffectiveness, LiveTraining, Mentality,
    ScheduleMode, Tactic, TrainingTeam,
};


mod bridge;
mod cards;
mod helpers;
mod season;

use bridge::*;
use cards::*;
use helpers::*;
use season::*;

/// Persistent UI state for the Training screen.
#[derive(Default)]
pub struct TrainingViewState {
    pub mode: ScheduleMode,
    pub full_squad: bool, // false = XI only, true = Full squad
    /// Show (and apply) only players whose training in FM differs from the recommended one.
    pub focus_changes_only: bool,
    /// Individual training FM holds per player id, read with the squad. Empty until then.
    pub live_training: HashMap<String, LivePlayerTraining>,
    pub bridge_running: bool,
    pub season_auto_scanned: bool,
    pub season_status_is_err: bool,
    pub last_result: Option<BridgeTrainingApplySummary>,
    pub live_coaches: Option<BridgeCoachAssignments>,
    pub coach_plan: Option<CoachAssignmentPlan>,
    pub friendlies: FriendlySettings,
    /// Team the Season Schedule Planner applies to.
    pub season_team: TrainingTeam,
    /// FM's Tactical Effectiveness report, read on demand, with the tactic it was read for.
    pub live_te: Option<(TacticKey, LiveTacticalEffectiveness)>,
}

/// What FM's Tactical Effectiveness depends on in the app's tactic: formations and instructions.
#[derive(Clone, PartialEq, Eq)]
pub struct TacticKey {
    ip_form: String,
    oop_form: String,
    ment: Mentality,
    ti: BTreeMap<String, usize>,
}

impl TacticKey {
    fn of(tactic: &Tactic) -> Self {
        Self {
            ip_form: tactic.ip_form.clone(),
            oop_form: tactic.oop_form.clone(),
            ment: tactic.ment,
            ti: tactic.ti.clone(),
        }
    }
}

impl TrainingViewState {
    /// The live report, only while the tactic it was read for is still the active one.
    pub fn live_te_for(&self, tactic: &Tactic) -> Option<&LiveTacticalEffectiveness> {
        self.live_te
            .as_ref()
            .filter(|(key, _)| *key == TacticKey::of(tactic))
            .map(|(_, te)| te)
    }
}

/// Friendly-day suggestion settings: how many friendlies and the minimum days between them.
pub struct FriendlySettings {
    pub count: usize,
    pub gap: i64,
}

impl Default for FriendlySettings {
    fn default() -> Self {
        Self { count: 3, gap: 4 }
    }
}



/// Shows a fresh FM read and learns from the complaints in it.
pub(crate) fn take_live_training(app: &mut ArchitectApp, live: LiveTraining) {
    app.state.training_feedback.learn(&app.state.squad, &live);
    app.state.persist();
    app.training_ui.live_training = live.players;
}

/// Renders the Training view wired directly to `audit_tactic` & `optimize_training`.
pub fn render_training(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) -> impl IntoElement {
    if !app.training_ui.season_auto_scanned
        && !app.training_ui.bridge_running
        && !app.state.training_season_busy
        && app.state.training_season_scan.is_none()
        && bridge_ready(&app.state.bridge_status)
    {
        app.training_ui.season_auto_scanned = true;
        spawn_scan_season_schedules(app, cx);
    }

    let lang = app.state.lang;
    let tactic = &app.state.tactic;
    let squad = &app.state.squad;

    let fit_mode = app.state.fit_mode;
    let (_audit, plan) = app.cache.training(
        tactic,
        squad,
        app.training_ui.mode,
        fit_mode,
        app.state.league_ctx.as_ref(),
        app.training_ui.live_te_for(tactic),
        &app.state.training_feedback,
        lang,
    );

    let any_busy = app.training_ui.bridge_running || app.state.training_season_busy;
    let apply_all_btn = fm_button(
        app,
        "training-apply-all",
        l(lang, "Aplicar Tudo no FM", "Apply All in FM"),
        l(
            lang,
            "Aplica descanso, treino individual, mentoria, treinadores e calendário semanal (se disponível) no FM27.",
            "Applies rest rules, individual training, mentoring, live coach optimization, and weekly calendar (if available) in FM27.",
        ),
        any_busy,
        spawn_apply_all,
        cx,
    );
    let muted_fg = cx.theme().muted_foreground;

    let header = div()
        .h_flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_3()
        .w_full()
        .min_w_0()
        .child(
            div()
                .v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(page_title(
                    format!(
                        "{} “{}”",
                        l(lang, "Plano de treino para", "Training plan for"),
                        t_name(tactic, lang)
                    ),
                    cx,
                ))
                .child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(l(
                            lang,
                            "Compreensão Tática, semana de treino, descanso, treinadores, desenvolvimento individual e mentoria ligados ao FM27.",
                            "Tactical Understanding, weekly schedule, rest rules, coaches, individual development, and mentoring wired to FM27.",
                        )),
                ),
        )
        .child(apply_all_btn);

    let row1 = div()
        .h_flex()
        .flex_wrap()
        .items_start()
        .gap_4()
        .child(div().flex_1().min_w(px(300.0)).child(render_prio_card(app, &plan, lang, cx)))
        .child(div().flex_1().min_w(px(300.0)).child(render_week_card(app, &plan, lang, cx)));

    let row2 = div()
        .h_flex()
        .flex_wrap()
        .items_start()
        .gap_4()
        .child(div().flex_1().min_w(px(300.0)).child(render_rest_card(app, &plan, lang, cx)))
        .child(div().flex_1().min_w(px(300.0)).child(render_coaches_card(app, lang, cx)));

    div()
        .v_flex()
        .w_full()
        .min_w_0()
        .gap_4()
        .child(header)
        .when_some(app.training_ui.last_result.as_ref(), |d, res| {
            d.child(render_result_banner(res, lang, cx))
        })
        .child(render_season_planner_card(app, &plan, lang, cx))
        .child(row1)
        .child(row2)
        .child(render_indiv_card(app, &plan, lang, cx))
        .child(render_mentoring_card(app, &plan, lang, cx))
}


#[cfg(test)]
mod tests;
