//! Training screen: Tactical Understanding priorities, weekly schedule optimizer,
//! rest/condition intensity rules, live coach optimization, full-squad individual
//! development, and mentoring groups with off-thread "Apply in FM" actions.

use crate::state::{non_empty, BackendBridgeTransport, NavSection, TeamTab, ToastKind};
use crate::views::fm_bridge_ui::{bridge_off_reason, bridge_ready, fm_button, spawn_refresh_bridge_status};
use crate::views::team::sync_animated_pitch;
use crate::widgets::common::{
    attr_chip, badge_pill, collapsible_card, page_title, truncate_graphemes, with_alpha,
    BadgeTone, ToggleStyle, RADIUS,
};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::Disableable;
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::Duration;
use ta_backend::os::{pick_open_file, pick_save_file};
use ta_core::data::{attr_name, l, pt_terms, role_by_id, role_name, t_name, training_area};
use ta_core::engine::audit::audit_tactic;
use ta_core::engine::hungarian::auto_pick_xi;
use ta_core::planning::training::{
    export_schedule_templates_json, parse_schedule_templates_json, plan_season_schedules,
};
use ta_core::planning::{
    build_calendar_week_edits, optimize_coach_assignments, optimize_training,
    suggest_friendly_days, training_session,
};
use ta_core::types::{
    BridgeCalendarDay, BridgeCoachAssignments, BridgeError, BridgeSeasonScan,
    BridgeTrainingApplySummary, CoachAssignmentPlan, IndividualTrainingRec, Lang,
    LiveTacticalEffectiveness, Mentality, OptimizedTrainingPlan, Player, RestConditionRule,
    ScheduleMode, ScheduleTemplateSource, SeasonScheduleRules, SeasonWeekPlan, Tactic,
    TrainingIntensity, TrainingScheduleTemplate, TrainingTeam,
};

/// Persistent UI state for the Training screen.
#[derive(Default)]
pub struct TrainingViewState {
    pub mode: ScheduleMode,
    pub full_squad: bool, // false = XI only, true = Full squad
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

/// First-team friendly days to book by hand in FM, with steppers for how many and how far apart.
fn render_friendly_days(
    app: &ArchitectApp,
    scan: &BridgeSeasonScan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let muted_fg = cx.theme().muted_foreground;
    let FriendlySettings { count, gap } = app.training_ui.friendlies;
    let (days, missing) = suggest_friendly_days(scan, count, gap);
    let stepper = |id: &'static str, minus: bool, step: fn(&mut FriendlySettings, i64)| {
        Button::new(id)
            .ghost()
            .xsmall()
            .label(if minus { "−" } else { "+" })
            .on_click(cx.listener(move |this, _, _, cx| {
                step(&mut this.training_ui.friendlies, if minus { -1 } else { 1 });
                cx.notify();
            }))
    };
    fn step_count(s: &mut FriendlySettings, d: i64) {
        s.count = (s.count as i64 + d).clamp(1, 8) as usize;
    }
    fn step_gap(s: &mut FriendlySettings, d: i64) {
        s.gap = (s.gap + d).clamp(2, 10);
    }
    let list = if days.is_empty() {
        l(lang, "nenhum dia livre", "no free day").to_string()
    } else {
        days.join(" · ")
    };
    let note = match (lang, missing) {
        (_, 0) => String::new(),
        (Lang::Pt, n) => format!(" ({n} não cabem)"),
        (Lang::En, n) => format!(" ({n} don't fit)"),
    };
    let partial_note = (!scan.is_complete).then(|| {
        l(
            lang,
            "Época só parcialmente analisada: as sugestões podem ignorar jogos por analisar.",
            "Season only partly scanned: suggestions may miss unscanned matches.",
        )
    });
    div()
        .h_flex()
        .flex_wrap()
        .items_center()
        .gap_1()
        .text_xs()
        .text_color(muted_fg)
        .child(l(
            lang,
            "Particulares a marcar no FM (equipa principal):",
            "Friendlies to book in FM (first team):",
        ))
        .child(stepper("training-friendly-less", true, step_count))
        .child(format!("{count}"))
        .child(stepper("training-friendly-more", false, step_count))
        .child(l(lang, "· intervalo", "· gap"))
        .child(stepper("training-friendly-gap-less", true, step_gap))
        .child(format!("{gap}d"))
        .child(stepper("training-friendly-gap-more", false, step_gap))
        .child(format!("→ {list}{note}"))
        .children(partial_note)
}

fn area_display(key: &str, lang: Lang) -> String {
    let raw = training_area(key).map(|a| a.name).unwrap_or(key);
    match lang {
        Lang::Pt => pt_terms(raw),
        Lang::En => raw.to_string(),
    }
}

fn mode_label(mode: ScheduleMode, lang: Lang) -> &'static str {
    match mode {
        ScheduleMode::PreSeason => l(lang, "Pré-Época", "Pre-Season"),
        ScheduleMode::OneMatch => l(lang, "1 Jogo", "1 Match"),
        ScheduleMode::TwoMatches => l(lang, "2 Jogos", "2 Matches"),
        ScheduleMode::NoMatch => l(lang, "Sem Jogo", "No Match"),
    }
}

fn week_type_label(mode: ScheduleMode, lang: Lang) -> &'static str {
    match mode {
        ScheduleMode::PreSeason => l(lang, "Pré-Época", "Pre-Season"),
        ScheduleMode::NoMatch => l(lang, "Sem Jogo", "No Match"),
        ScheduleMode::OneMatch => l(lang, "1 Jogo", "1 Match"),
        ScheduleMode::TwoMatches => l(lang, "2+ Jogos", "2+ Matches"),
    }
}

fn week_mode_short_badge(mode: ScheduleMode, lang: Lang) -> (&'static str, BadgeTone) {
    match mode {
        ScheduleMode::PreSeason => (l(lang, "Pré-É", "Pre-S"), BadgeTone::Info),
        ScheduleMode::NoMatch => (l(lang, "0J", "0M"), BadgeTone::Muted),
        ScheduleMode::OneMatch => (l(lang, "1J", "1M"), BadgeTone::Good),
        ScheduleMode::TwoMatches => (l(lang, "2J+", "2M+"), BadgeTone::Warn),
    }
}

fn truncate_label(s: &str, max_graphemes: usize) -> String {
    let cut = truncate_graphemes(s, max_graphemes);
    if cut.len() < s.len() {
        format!("{cut}…")
    } else {
        cut
    }
}

fn source_badge(source: ScheduleTemplateSource, lang: Lang) -> (&'static str, BadgeTone) {
    match source {
        ScheduleTemplateSource::FmCustom => (l(lang, "FM Pers.", "FM Custom"), BadgeTone::Good),
        ScheduleTemplateSource::FmBuiltin => (l(lang, "FM Pred.", "FM Built-in"), BadgeTone::Info),
        ScheduleTemplateSource::ImportedJson => ("JSON", BadgeTone::Warn),
        ScheduleTemplateSource::AppPreset => ("App Meta", BadgeTone::Muted),
    }
}

fn scope_badge(tpl: &TrainingScheduleTemplate, lang: Lang) -> (&'static str, BadgeTone) {
    if tpl.fm_schedule.is_some() {
        (l(lang, "Época Completa", "Full Season"), BadgeTone::Good)
    } else {
        (
            l(lang, "Janela Calendário", "Calendar Window"),
            BadgeTone::Muted,
        )
    }
}

fn parse_season_month_end_ymd(label: &str) -> Option<String> {
    let parts: Vec<&str> = label.split_whitespace().collect();
    if parts.len() < 2 {
        return None;
    }
    let year: i32 = parts.last()?.parse().ok()?;
    if !(1900..=2200).contains(&year) {
        return None;
    }
    let mon_tok = parts[..parts.len() - 1].join(" ").to_lowercase();
    let month: u32 = match mon_tok.as_str() {
        "jan" | "january" | "janeiro" => 1,
        "feb" | "fev" | "february" | "fevereiro" => 2,
        "mar" | "march" | "março" | "marco" => 3,
        "apr" | "abr" | "april" | "abril" => 4,
        "may" | "mai" | "maio" => 5,
        "jun" | "june" | "junho" => 6,
        "jul" | "july" | "julho" => 7,
        "aug" | "ago" | "august" | "agosto" => 8,
        "sep" | "set" | "sept" | "september" | "setembro" => 9,
        "oct" | "out" | "october" | "outubro" => 10,
        "nov" | "november" | "novembro" => 11,
        "dec" | "dez" | "december" | "dezembro" => 12,
        _ => return None,
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if leap { 29 } else { 28 },
        _ => 30,
    };
    Some(format!("{year:04}-{month:02}-{last_day:02}"))
}

fn derive_season_end_date(scan: &BridgeSeasonScan) -> String {
    let from_months = scan
        .season_months
        .last()
        .and_then(|m| parse_season_month_end_ymd(m));
    let from_fixtures = scan
        .fixtures
        .iter()
        .map(|f| f.date.as_str())
        .filter(|d| d.len() == 10)
        .max()
        .map(str::to_string);
    match (from_months, from_fixtures) {
        (Some(m), Some(f)) => m.max(f),
        (Some(m), None) => m,
        (None, Some(f)) => f,
        (None, None) => String::new(),
    }
}

fn resolve_template_for_mode<'a>(
    templates: &'a [TrainingScheduleTemplate],
    rules: &SeasonScheduleRules,
    mode: ScheduleMode,
) -> Option<&'a TrainingScheduleTemplate> {
    let target_id = rules.get(mode);
    templates
        .iter()
        .find(|t| t.id == target_id)
        .or_else(|| templates.iter().find(|t| t.recommended_mode == Some(mode)))
        .or_else(|| templates.first())
}

fn cycle_ordered_templates(
    templates: &[TrainingScheduleTemplate],
    mode: ScheduleMode,
) -> Vec<&TrainingScheduleTemplate> {
    let mut ordered = Vec::with_capacity(templates.len());
    let is_user_source = |s: ScheduleTemplateSource| {
        matches!(
            s,
            ScheduleTemplateSource::FmCustom | ScheduleTemplateSource::ImportedJson
        )
    };
    for t in templates {
        if is_user_source(t.source)
            && (t.recommended_mode == Some(mode) || t.recommended_mode.is_none())
        {
            ordered.push(t);
        }
    }
    for t in templates {
        if !is_user_source(t.source) && t.recommended_mode == Some(mode) {
            ordered.push(t);
        }
    }
    for t in templates {
        if is_user_source(t.source)
            && !(t.recommended_mode == Some(mode) || t.recommended_mode.is_none())
        {
            ordered.push(t);
        }
    }
    for t in templates {
        if !is_user_source(t.source) && t.recommended_mode != Some(mode) {
            ordered.push(t);
        }
    }
    ordered
}

fn step_template_for_mode(
    templates: &[TrainingScheduleTemplate],
    current_id: &str,
    mode: ScheduleMode,
    forward: bool,
) -> Option<String> {
    let ordered = cycle_ordered_templates(templates, mode);
    if ordered.is_empty() {
        return None;
    }
    let idx = ordered
        .iter()
        .position(|t| t.id == current_id)
        .unwrap_or(0);
    let len = ordered.len();
    let next_idx = if forward {
        (idx + 1) % len
    } else {
        (idx + len - 1) % len
    };
    Some(ordered[next_idx].id.clone())
}

fn day_short_label(day_idx: usize, lang: Lang) -> &'static str {
    match day_idx {
        0 => l(lang, "Seg", "Mon"),
        1 => l(lang, "Ter", "Tue"),
        2 => l(lang, "Qua", "Wed"),
        3 => l(lang, "Qui", "Thu"),
        4 => l(lang, "Sex", "Fri"),
        5 => l(lang, "Sáb", "Sat"),
        _ => l(lang, "Dom", "Sun"),
    }
}

fn rest_tier_label(tier: i32, lang: Lang) -> &'static str {
    match tier {
        0 => l(lang, "Muito Baixa", "Very Low"),
        1 => l(lang, "Baixa", "Low"),
        2 => l(lang, "Média", "Moderate"),
        3 => l(lang, "Boa", "Good"),
        _ => l(lang, "Máxima", "Peak"),
    }
}

fn rest_intensity_badge(intensity_id: i32, lang: Lang) -> (&'static str, BadgeTone) {
    match intensity_id {
        0 => (l(lang, "Sem campo/ginásio", "No pitch/gym"), BadgeTone::Crit),
        1 => (l(lang, "Meia", "Half"), BadgeTone::Warn),
        2 => (l(lang, "Normal", "Normal"), BadgeTone::Info),
        3 => (l(lang, "Dupla", "Double"), BadgeTone::Good),
        _ => (l(lang, "Normal", "Normal"), BadgeTone::Info),
    }
}

fn individual_intensity_badge(intensity: TrainingIntensity, lang: Lang) -> (&'static str, BadgeTone) {
    match intensity {
        TrainingIntensity::Double => (l(lang, "Dupla", "Double"), BadgeTone::Good),
        TrainingIntensity::Half => (l(lang, "Meia", "Half"), BadgeTone::Warn),
        TrainingIntensity::Automatic => (l(lang, "Automática", "Automatic"), BadgeTone::Muted),
        TrainingIntensity::Normal => (l(lang, "Normal", "Normal"), BadgeTone::Muted),
        TrainingIntensity::NoPitchOrGym => (l(lang, "Sem campo", "No pitch"), BadgeTone::Muted),
    }
}

fn next_editable_week(days: &[BridgeCalendarDay]) -> &[BridgeCalendarDay] {
    let start = days
        .iter()
        .position(|d| d.slots.iter().any(|s| s.can_edit))
        .unwrap_or(0);
    let end = (start + 7).min(days.len());
    &days[start..end]
}

fn visible_individual_recs(
    plan: &OptimizedTrainingPlan,
    full_squad: bool,
) -> Vec<&IndividualTrainingRec> {
    plan.individual
        .iter()
        .filter(|r| full_squad || r.is_starter)
        .collect()
}

fn spawn_training_job<T, F, D>(
    app: &mut ArchitectApp,
    busy_pt: &'static str,
    busy_en: &'static str,
    job: F,
    on_done: D,
    cx: &mut Context<ArchitectApp>,
) where
    T: Send + 'static,
    F: FnOnce(Lang) -> Result<T, BridgeError> + Send + 'static,
    D: FnOnce(&mut ArchitectApp, T, &mut Context<ArchitectApp>) + 'static,
{
    if app.training_ui.bridge_running || app.state.training_season_busy {
        return;
    }
    let lang = app.state.lang;
    app.training_ui.bridge_running = true;
    app.state.set_busy(l(lang, busy_pt, busy_en), None);
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move { job(lang) })
            .await;
        let _ = this.update(cx, |this, cx| {
            this.training_ui.bridge_running = false;
            this.state.clear_busy();
            match res {
                Ok(val) => on_done(this, val, cx),
                Err(err) => this.state.set_toast(err.to_string(), ToastKind::Error),
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}

fn finish_apply_summary(
    app: &mut ArchitectApp,
    summary: BridgeTrainingApplySummary,
    lang: Lang,
) {
    let kind = if summary.failed > 0 && summary.applied == 0 {
        ToastKind::Error
    } else if summary.failed > 0 {
        ToastKind::Warn
    } else {
        ToastKind::Success
    };
    let msg = format!(
        "{}: {} {}, {} {}, {} {}",
        summary.section,
        summary.applied,
        l(lang, "aplicadas", "applied"),
        summary.skipped,
        l(lang, "ignoradas", "skipped"),
        summary.failed,
        l(lang, "falhadas", "failed"),
    );
    app.training_ui.last_result = Some(summary);
    app.state.set_toast(msg, kind);
}

fn merge_summary(
    total: &mut BridgeTrainingApplySummary,
    label: &str,
    res: Result<BridgeTrainingApplySummary, BridgeError>,
    lang: Lang,
) {
    match res {
        Ok(s) => {
            total.applied += s.applied;
            total.skipped += s.skipped;
            total.failed += s.failed;
            total.notes.push(format!(
                "{label}: {} {}, {} {}",
                s.applied,
                l(lang, "aplic.", "applied"),
                s.skipped,
                l(lang, "ignor.", "skipped")
            ));
        }
        Err(err) => {
            total.failed += 1;
            total.notes.push(format!("{label}: {err}"));
        }
    }
}

/// When a rule is still on its untouched default App Meta preset, promote it to the best matching
/// native FM27 schedule (custom schedule matching the mode first, then preferred built-in UID, then
/// any native FM schedule matching the mode) so one-click "Apply All Season in FM" covers the full season.
fn promote_default_rules_to_fm_schedules(
    rules: &mut SeasonScheduleRules,
    fm_schedules: &[ta_core::types::BridgeFmSchedule],
) {
    if fm_schedules.is_empty() {
        return;
    }
    let defaults = SeasonScheduleRules::default();
    let templates: Vec<TrainingScheduleTemplate> = fm_schedules
        .iter()
        .map(ta_core::planning::training::fm_schedule_to_template)
        .collect();

    let preferred_builtins: [(ScheduleMode, &[i64]); 4] = [
        (ScheduleMode::PreSeason, &[100_050, 100_051, 50]),
        (ScheduleMode::NoMatch, &[4, 0, 5]),
        (ScheduleMode::OneMatch, &[100_004, 100_007, 100_000]),
        (ScheduleMode::TwoMatches, &[200_007, 200_004, 200_003, 200_000]),
    ];

    for (mode, pref_uids) in preferred_builtins {
        if rules.get(mode) != defaults.get(mode) {
            continue;
        }
        let chosen = templates
            .iter()
            .find(|t| {
                t.source == ScheduleTemplateSource::FmCustom
                    && t.recommended_mode == Some(mode)
            })
            .or_else(|| {
                pref_uids.iter().find_map(|&uid| {
                    templates.iter().find(|t| {
                        t.fm_schedule
                            .as_ref()
                            .is_some_and(|s| !s.is_custom && s.uid == uid)
                    })
                })
            })
            .or_else(|| {
                templates
                    .iter()
                    .find(|t| t.recommended_mode == Some(mode))
            });
        if let Some(tpl) = chosen {
            rules.set(mode, tpl.id.clone());
        }
    }
}

fn spawn_scan_season_schedules(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    if app.training_ui.bridge_running || app.state.training_season_busy {
        return;
    }
    let lang = app.state.lang;
    app.training_ui.bridge_running = true;
    app.state.training_season_busy = true;
    app.state.set_busy(
        l(
            lang,
            "A ler horários e jogos da época no FM27…",
            "Scanning FM27 schedules and season fixtures…",
        ),
        None,
    );
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move {
                let mut client = BackendBridgeTransport::client(lang);
                let c = client.context()?;
                let schedules = client.read_fm_schedules(c)?;
                let scan = client.read_season_fixtures(c)?;
                Ok::<_, BridgeError>((schedules, scan))
            })
            .await;

        let _ = this.update(cx, |this, cx| {
            this.training_ui.bridge_running = false;
            this.state.training_season_busy = false;
            this.state.clear_busy();
            let lang = this.state.lang;
            match res {
                Ok((schedules, scan)) => {
                    let custom_cnt = schedules.iter().filter(|s| s.is_custom).count();
                    let builtin_cnt = schedules.len().saturating_sub(custom_cnt);
                    let fix_cnt = scan.fixtures.len();
                    let is_complete = scan.is_complete;
                    let mut status = match lang {
                        Lang::Pt => format!(
                            "Carregados {custom_cnt} personalizados + {builtin_cnt} predefinidos do FM · {fix_cnt} jogos da época"
                        ),
                        Lang::En => format!(
                            "Loaded {custom_cnt} custom + {builtin_cnt} built-in FM schedules · {fix_cnt} season fixtures"
                        ),
                    };
                    if !is_complete {
                        status.push_str(l(
                            lang,
                            " · Abra Calendário/Jogos no FM27 uma vez e volte a analisar para a época completa",
                            " · Open Schedule/Fixtures in FM27 once and rescan for full season",
                        ));
                    }
                    this.state.training_fm_schedules = schedules;
                    promote_default_rules_to_fm_schedules(
                        &mut this.state.season_schedule_rules,
                        &this.state.training_fm_schedules,
                    );
                    this.state.persist();
                    this.training_ui.season_status_is_err = false;
                    this.state.training_season_scan = Some(scan);
                    this.state.training_season_status = Some(status.clone());
                    this.state.set_toast(
                        status,
                        if is_complete {
                            ToastKind::Success
                        } else {
                            ToastKind::Info
                        },
                    );
                }
                Err(err) => {
                    let msg = err.to_string();
                    this.training_ui.season_status_is_err = true;
                    this.state.training_season_status = Some(msg.clone());
                    this.state.set_toast(msg, ToastKind::Error);
                }
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}

/// Marks an async background bridge job finished even on early `?` returns or panics.
struct DoneGuard(Arc<AtomicBool>);

impl Drop for DoneGuard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

fn spawn_apply_season_schedules(
    app: &mut ArchitectApp,
    season_plan: Vec<SeasonWeekPlan>,
    templates: Vec<TrainingScheduleTemplate>,
    cx: &mut Context<ArchitectApp>,
) {
    if app.training_ui.bridge_running
        || app.state.training_season_busy
        || season_plan.is_empty()
    {
        return;
    }
    let lang = app.state.lang;
    let team = app.training_ui.season_team;
    let total_weeks = season_plan.len().max(1);
    app.training_ui.bridge_running = true;
    app.state.training_season_busy = true;
    app.state.set_busy(
        l(
            lang,
            "A aplicar horários da época no FM27…",
            "Applying season schedules in FM27…",
        ),
        Some(0.05),
    );
    app.state.training_season_status = Some(
        l(
            lang,
            "A aplicar horários semana a semana no FM27…",
            "Applying season schedules week by week in FM27…",
        )
        .to_string(),
    );
    cx.notify();

    cx.spawn(async move |this, cx| {
        let progress: Arc<Mutex<Option<(String, usize)>>> = Arc::new(Mutex::new(None));
        let done = Arc::new(AtomicBool::new(false));
        let job = cx.background_executor().spawn({
            let (progress, done) = (progress.clone(), done.clone());
            async move {
                let _done = DoneGuard(done);
                let mut client = BackendBridgeTransport::client(lang);
                let mut step_idx = 0usize;
                client.apply_season_schedules(team, &season_plan, &templates, |msg| {
                    step_idx += 1;
                    if let Ok(mut guard) = progress.lock() {
                        *guard = Some((msg.to_string(), step_idx));
                    }
                })
            }
        });

        while !done.load(Ordering::Acquire) {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let snap = progress.lock().ok().and_then(|g| g.clone());
            if let Some((msg, step_idx)) = snap {
                let pct = (step_idx as f32 / total_weeks as f32).clamp(0.05, 0.98);
                let _ = this.update(cx, |this, cx| {
                    if this.state.training_season_status.as_deref() != Some(msg.as_str()) {
                        this.state.training_season_status = Some(msg.clone());
                        this.state.set_busy(msg, Some(pct));
                        cx.notify();
                    }
                });
            }
        }

        let res = job.await;
        let _ = this.update(cx, |this, cx| {
            this.training_ui.bridge_running = false;
            this.state.training_season_busy = false;
            this.state.clear_busy();
            let lang = this.state.lang;
            match res {
                Ok(summary) => {
                    let err_cnt = summary.errors.len();
                    let status = match lang {
                        Lang::Pt => format!(
                            "Época aplicada: {} semanas confirmadas · {} já certas · {} bloqueadas · {} ignoradas · {} erros",
                            summary.weeks_applied,
                            summary.weeks_unchanged,
                            summary.weeks_locked,
                            summary.weeks_skipped,
                            err_cnt
                        ),
                        Lang::En => format!(
                            "Season apply complete: {} weeks verified · {} already set · {} locked · {} skipped · {} errors",
                            summary.weeks_applied,
                            summary.weeks_unchanged,
                            summary.weeks_locked,
                            summary.weeks_skipped,
                            err_cnt
                        ),
                    };
                    let mut notes = vec![match lang {
                        Lang::Pt => format!(
                            "{} semanas planeadas · {} edições de sessão aplicadas",
                            summary.weeks_planned, summary.slot_edits_applied
                        ),
                        Lang::En => format!(
                            "{} weeks planned · {} slot edits applied",
                            summary.weeks_planned, summary.slot_edits_applied
                        ),
                    }];
                    notes.extend(summary.errors.iter().take(3).cloned());

                    let banner = BridgeTrainingApplySummary {
                        section: l(
                            lang,
                            "Planeamento da Época",
                            "Season Schedule Planner",
                        )
                        .to_string(),
                        applied: summary.weeks_applied,
                        skipped: summary.weeks_skipped,
                        failed: err_cnt,
                        notes,
                    };
                    let kind = if err_cnt > 0 && summary.weeks_applied == 0 {
                        ToastKind::Error
                    } else if err_cnt > 0 {
                        ToastKind::Warn
                    } else {
                        ToastKind::Success
                    };
                    this.training_ui.season_status_is_err = err_cnt > 0;
                    this.training_ui.last_result = Some(banner);
                    this.state.training_season_status = Some(status.clone());
                    this.state.set_toast(status, kind);
                }
                Err(err) => {
                    let msg = err.to_string();
                    this.training_ui.season_status_is_err = true;
                    this.state.training_season_status = Some(msg.clone());
                    this.state.set_toast(msg, ToastKind::Error);
                }
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}

/// First team / youth team switch for the Season Schedule Planner's apply buttons.
fn season_team_pills(app: &ArchitectApp, lang: Lang, cx: &mut Context<ArchitectApp>) -> Div {
    let mut row = div().h_flex().items_center().gap_1();
    for (idx, (team, label)) in [
        (
            TrainingTeam::First,
            l(lang, "Equipa principal", "First team"),
        ),
        (TrainingTeam::Youth, l(lang, "Juniores", "Youth team")),
    ]
    .into_iter()
    .enumerate()
    {
        let mut button = Button::new(("training-season-team", idx))
            .xsmall()
            .toggle_style(app.training_ui.season_team == team)
            .label(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.training_ui.season_team = team;
                cx.notify();
            }));
        if team == TrainingTeam::Youth {
            button = button.tooltip(l(
                lang,
                "Juniores: aplica horários nativos do FM à equipa de juniores do clube, mesmo com o treino delegado na equipa técnica de formação (que continua responsável).",
                "Youth team: applies native FM schedules to the club's youth team, even when its training is delegated to the youth staff (who stay in charge).",
            ));
        }
        row = row.child(button);
    }
    row
}

fn spawn_apply_single_season_week(
    app: &mut ArchitectApp,
    week: SeasonWeekPlan,
    templates: Vec<TrainingScheduleTemplate>,
    cx: &mut Context<ArchitectApp>,
) {
    if app.training_ui.bridge_running || app.state.training_season_busy {
        return;
    }
    let lang = app.state.lang;
    let team = app.training_ui.season_team;
    let week_start = week.week_start.clone();
    let template_name = week.template_name.clone();
    app.training_ui.bridge_running = true;
    app.state.training_season_busy = true;
    app.state.set_busy(
        match lang {
            Lang::Pt => format!("A aplicar {template_name} na semana {week_start}…"),
            Lang::En => format!("Applying {template_name} to week {week_start}…"),
        },
        Some(0.25),
    );
    app.state.training_season_status = Some(match lang {
        Lang::Pt => format!("A aplicar {template_name} na semana {week_start} no FM27…"),
        Lang::En => format!("Applying {template_name} to week {week_start} in FM27…"),
    });
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move {
                let mut client = BackendBridgeTransport::client(lang);
                client.apply_season_schedules(team, &[week], &templates, |_| {})
            })
            .await;

        let _ = this.update(cx, |this, cx| {
            this.training_ui.bridge_running = false;
            this.state.training_season_busy = false;
            this.state.clear_busy();
            let lang = this.state.lang;
            match res {
                Ok(summary) => {
                    let (status, kind) = if summary.weeks_applied > 0 {
                        let msg = match lang {
                            Lang::Pt => {
                                format!("Aplicado {template_name} na semana {week_start}")
                            }
                            Lang::En => {
                                format!("Applied {template_name} to week {week_start}")
                            }
                        };
                        let kind = if summary.errors.is_empty() {
                            ToastKind::Success
                        } else {
                            ToastKind::Warn
                        };
                        (msg, kind)
                    } else if !summary.errors.is_empty() {
                        (summary.errors[0].clone(), ToastKind::Error)
                    } else if summary.weeks_unchanged > 0 {
                        let msg = match lang {
                            Lang::Pt => format!("A semana {week_start} já tem {template_name}"),
                            Lang::En => format!("Week {week_start} already runs {template_name}"),
                        };
                        (msg, ToastKind::Info)
                    } else if summary.weeks_locked > 0 {
                        let msg = match lang {
                            Lang::Pt => format!(
                                "A semana {week_start} está bloqueada no FM27 (semana passada ou de descanso)"
                            ),
                            Lang::En => format!(
                                "Week {week_start} is locked in FM27 (past or rest week)"
                            ),
                        };
                        (msg, ToastKind::Warn)
                    } else if summary.weeks_skipped > 0 {
                        let msg = match lang {
                            Lang::Pt => format!(
                                "Semana {week_start} ignorada (fora das semanas que o FM27 deixa planear; horários em grelha só chegam às 2 semanas visíveis — escolha um horário FM)"
                            ),
                            Lang::En => format!(
                                "Week {week_start} skipped (outside the weeks FM27 lets you plan; grid schedules only reach the 2 visible weeks — pick an FM schedule)"
                            ),
                        };
                        (msg, ToastKind::Warn)
                    } else {
                        let msg = match lang {
                            Lang::Pt => {
                                format!("Sem alterações aplicadas na semana {week_start}")
                            }
                            Lang::En => {
                                format!("No changes applied for week {week_start}")
                            }
                        };
                        (msg, ToastKind::Info)
                    };
                    this.state.training_season_status = Some(status.clone());
                    this.state.set_toast(status, kind);
                }
                Err(err) => {
                    let msg = err.to_string();
                    this.state.training_season_status = Some(msg.clone());
                    this.state.set_toast(msg, ToastKind::Error);
                }
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}

fn parse_progress_fraction(msg: &str) -> f32 {
    if let Some((head, _)) = msg.split_once('·') {
        if let Some((cur, tot)) = head.trim().split_once('/') {
            if let (Ok(c), Ok(t)) = (cur.trim().parse::<usize>(), tot.trim().parse::<usize>()) {
                if t > 0 {
                    return (c as f32 / t as f32).clamp(0.05, 0.95);
                }
            }
        }
    }
    0.5
}

fn spawn_batch_import_fmf_schedules(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    if app.training_ui.bridge_running || app.state.training_season_busy {
        return;
    }
    let lang = app.state.lang;
    let custom_save_dir = non_empty(&app.state.custom_save_dir).map(str::to_string);
    app.training_ui.bridge_running = true;
    app.training_ui.season_status_is_err = false;
    app.state.training_season_busy = true;
    app.state.set_busy(
        l(
            lang,
            "A importar horários .fmf para o FM27…",
            "Importing .fmf schedules into FM27…",
        ),
        Some(0.05),
    );
    app.state.training_season_status = Some(
        l(
            lang,
            "A procurar ficheiros .fmf na pasta schedules/ ou no diálogo de carga do FM27…",
            "Scanning .fmf files from FM27's schedules/ folder or Load dialog…",
        )
        .to_string(),
    );
    cx.notify();

    cx.spawn(async move |this, cx| {
        let progress: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let done = Arc::new(AtomicBool::new(false));
        let job = cx.background_executor().spawn({
            let (progress, done) = (progress.clone(), done.clone());
            async move {
                let _done = DoneGuard(done);
                let disk_files = ta_backend::os::fm_schedules_dir_with(custom_save_dir.as_deref())
                    .and_then(|dir| ta_backend::os::list_fmf_schedule_files(&dir).ok())
                    .unwrap_or_default();
                let mut client = BackendBridgeTransport::client(lang);
                let summary =
                    client.batch_import_fmf_schedules_with_fallback(&disk_files, None, |msg| {
                        if let Ok(mut guard) = progress.lock() {
                            *guard = Some(msg.to_string());
                        }
                    })?;
                let (schedules, scan) = match client.context() {
                    Ok(c) => (
                        client.read_fm_schedules(c).ok(),
                        client.read_season_fixtures(c).ok(),
                    ),
                    Err(_) => (None, None),
                };
                Ok::<_, BridgeError>((summary, schedules, scan))
            }
        });

        while !done.load(Ordering::Acquire) {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let snap = progress.lock().ok().and_then(|g| g.clone());
            if let Some(msg) = snap {
                let pct = parse_progress_fraction(&msg);
                let _ = this.update(cx, |this, cx| {
                    if this.state.training_season_status.as_deref() != Some(msg.as_str()) {
                        this.state.training_season_status = Some(msg.clone());
                        this.state.set_busy(msg, Some(pct));
                        cx.notify();
                    }
                });
            }
        }

        let res = job.await;
        let _ = this.update(cx, |this, cx| {
            this.training_ui.bridge_running = false;
            this.state.training_season_busy = false;
            this.state.clear_busy();
            let lang = this.state.lang;
            match res {
                Ok((summary, schedules, scan)) => {
                    if let Some(scheds) = schedules {
                        this.state.training_fm_schedules = scheds;
                        promote_default_rules_to_fm_schedules(
                            &mut this.state.season_schedule_rules,
                            &this.state.training_fm_schedules,
                        );
                        this.state.persist();
                    }
                    if let Some(s) = scan {
                        if this.state.training_season_scan.is_none() || s.is_complete {
                            this.state.training_season_scan = Some(s);
                        }
                    }
                    let status = match lang {
                        Lang::Pt => format!(
                            "Importação .fmf: {} importados · {} já carregados · {} erros (de {} ficheiros)",
                            summary.imported,
                            summary.skipped_existing,
                            summary.failed,
                            summary.found_files
                        ),
                        Lang::En => format!(
                            ".fmf import: {} imported · {} already loaded · {} errors (from {} files)",
                            summary.imported,
                            summary.skipped_existing,
                            summary.failed,
                            summary.found_files
                        ),
                    };
                    let mut notes = Vec::new();
                    if !summary.imported_names.is_empty() {
                        const SHOWN: usize = 5;
                        let mut preview: Vec<String> =
                            summary.imported_names.iter().take(SHOWN).cloned().collect();
                        if summary.imported_names.len() > SHOWN {
                            preview.push(format!("(+{})", summary.imported_names.len() - SHOWN));
                        }
                        notes.push(format!(
                            "{}: {}",
                            l(lang, "Importados", "Imported"),
                            preview.join(", ")
                        ));
                    }
                    notes.extend(summary.errors.iter().take(3).cloned());

                    let banner = BridgeTrainingApplySummary {
                        section: l(lang, "Importação .fmf", ".fmf Schedule Import").to_string(),
                        applied: summary.imported,
                        skipped: summary.skipped_existing,
                        failed: summary.failed,
                        notes,
                    };
                    let kind = if summary.failed > 0 && summary.imported == 0 {
                        ToastKind::Error
                    } else if summary.failed > 0 {
                        ToastKind::Warn
                    } else {
                        ToastKind::Success
                    };
                    this.training_ui.season_status_is_err = summary.failed > 0 && summary.imported == 0;
                    this.training_ui.last_result = Some(banner);
                    this.state.training_season_status = Some(status.clone());
                    this.state.set_toast(status, kind);
                }
                Err(err) => {
                    let msg = err.to_string();
                    this.training_ui.season_status_is_err = true;
                    this.state.training_season_status = Some(msg.clone());
                    this.state.set_toast(msg, ToastKind::Error);
                }
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}

fn import_schedules_from_json(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    let Some(path) = pick_open_file(
        l(
            lang,
            "Importar horários de treino (JSON)",
            "Import training schedules (JSON)",
        ),
        &[("JSON Schedules", &["json"])],
    ) else {
        return;
    };

    match std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|text| parse_schedule_templates_json(&text))
    {
        Ok(parsed) => {
            let count = app.state.merge_imported_schedules(parsed);
            app.state.persist();
            let total = app.state.imported_schedules.len();
            let msg = match lang {
                Lang::Pt => format!(
                    "Importados {count} horários JSON ({total} na biblioteca)."
                ),
                Lang::En => format!(
                    "Imported {count} JSON schedules ({total} in library)."
                ),
            };
            app.state.training_season_status = Some(msg.clone());
            app.state.set_toast(msg, ToastKind::Success);
        }
        Err(err) => {
            let msg = format!(
                "{}: {err}",
                l(lang, "Erro ao importar JSON", "Failed to import JSON")
            );
            app.state.training_season_status = Some(msg.clone());
            app.state.set_toast(msg, ToastKind::Error);
        }
    }
    cx.notify();
}

fn export_schedules_to_json(
    app: &mut ArchitectApp,
    plan: &OptimizedTrainingPlan,
    cx: &mut Context<ArchitectApp>,
) {
    let lang = app.state.lang;
    let templates = app.state.combined_schedule_templates(plan);
    let json = match export_schedule_templates_json(&templates) {
        Ok(j) => j,
        Err(err) => {
            app.state.set_toast(err, ToastKind::Error);
            cx.notify();
            return;
        }
    };
    let Some(path) = pick_save_file(
        l(
            lang,
            "Exportar horários de treino (JSON)",
            "Export training schedules (JSON)",
        ),
        "training-schedules.json",
        &[("JSON", &["json"])],
    ) else {
        return;
    };
    match std::fs::write(&path, json) {
        Ok(()) => {
            let msg = format!(
                "{}: {}",
                l(lang, "Horários exportados", "Schedules exported"),
                path.display()
            );
            app.state.training_season_status = Some(msg.clone());
            app.state.set_toast(msg, ToastKind::Success);
        }
        Err(err) => {
            let msg = format!(
                "{}: {err}",
                l(lang, "Erro ao exportar JSON", "Failed to export JSON")
            );
            app.state.training_season_status = Some(msg.clone());
            app.state.set_toast(msg, ToastKind::Error);
        }
    }
    cx.notify();
}

fn render_week_type_selector(
    app: &ArchitectApp,
    templates: &[TrainingScheduleTemplate],
    mode: ScheduleMode,
    cell_idx: usize,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;
    let muted_bg = cx.theme().muted;

    let resolved = resolve_template_for_mode(templates, &app.state.season_schedule_rules, mode);
    let current_id = resolved
        .map(|t| t.id.clone())
        .unwrap_or_else(|| app.state.season_schedule_rules.get(mode).to_string());
    let full_name = resolved
        .map(|t| t.name.clone())
        .unwrap_or_else(|| current_id.clone());
    let current_name = truncate_label(&full_name, 28);

    let (src_lbl, src_tone) = resolved
        .map(|t| source_badge(t.source, lang))
        .unwrap_or((l(lang, "Predef.", "Preset"), BadgeTone::Muted));
    let (scp_lbl, scp_tone) = resolved
        .map(|t| scope_badge(t, lang))
        .unwrap_or((l(lang, "Janela Calendário", "Calendar Window"), BadgeTone::Muted));

    let tpls_prev = templates.to_vec();
    let cur_prev = current_id.clone();
    let prev_btn = Button::new(("season-rule-prev", cell_idx))
        .outline()
        .xsmall()
        .label("‹")
        .tooltip(l(lang, "Horário anterior", "Previous schedule"))
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(next_id) = step_template_for_mode(&tpls_prev, &cur_prev, mode, false) {
                this.state.season_schedule_rules.set(mode, next_id);
                this.state.persist();
                cx.notify();
            }
        }));

    let tpls_next = templates.to_vec();
    let cur_next = current_id.clone();
    let next_btn = Button::new(("season-rule-next", cell_idx))
        .outline()
        .xsmall()
        .label("›")
        .tooltip(l(lang, "Horário seguinte", "Next schedule"))
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(next_id) = step_template_for_mode(&tpls_next, &cur_next, mode, true) {
                this.state.season_schedule_rules.set(mode, next_id);
                this.state.persist();
                cx.notify();
            }
        }));

    let menu_items: Vec<(String, String, bool)> = templates
        .iter()
        .map(|tpl| {
            let (s_lbl, _) = source_badge(tpl.source, lang);
            let label = format!("[{s_lbl}] {}", tpl.name);
            (tpl.id.clone(), label, tpl.id == current_id)
        })
        .collect();
    let menu_items_rc = Rc::new(menu_items);
    let entity = cx.entity();

    let picker_btn = Button::new(("season-rule-pick", cell_idx))
        .outline()
        .xsmall()
        .w_full()
        .min_w_0()
        .justify_between()
        .dropdown_caret(true)
        .label(current_name)
        .tooltip(full_name)
        .dropdown_menu(move |mut menu, _, _| {
            menu = menu.scrollable(true).max_h(px(360.0)).min_w(px(260.0));
            for (tpl_id, label, checked) in menu_items_rc.iter() {
                let entity = entity.clone();
                let id_owned = tpl_id.clone();
                menu = menu.item(
                    PopupMenuItem::new(label.clone())
                        .checked(*checked)
                        .on_click(move |_, _, cx| {
                            let id_val = id_owned.clone();
                            entity.update(cx, |this, cx| {
                                this.state.season_schedule_rules.set(mode, id_val);
                                this.state.persist();
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        });

    div()
        .v_flex()
        .flex_1()
        .min_w(px(280.0))
        .gap(px(6.0))
        .p_2()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(border)
        .bg(with_alpha(muted_bg, 0.55))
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
                        .text_color(fg)
                        .child(week_type_label(mode, lang)),
                )
                .child(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .child(badge_pill(src_lbl, src_tone, cx))
                        .child(badge_pill(scp_lbl, scp_tone, cx)),
                ),
        )
        .child(
            div()
                .h_flex()
                .items_center()
                .gap_1()
                .w_full()
                .min_w_0()
                .child(prev_btn)
                .child(div().flex_1().min_w_0().child(picker_btn))
                .child(next_btn),
        )
        .when(resolved.is_none(), |d| {
            d.child(
                div()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(l(lang, "Sem modelos disponíveis", "No templates available")),
            )
        })
        .into_any_element()
}

fn render_season_planner_card(
    app: &ArchitectApp,
    plan: &OptimizedTrainingPlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let any_busy = app.training_ui.bridge_running || app.state.training_season_busy;
    let templates = app.state.combined_schedule_templates(plan);

    let season_plan: Vec<SeasonWeekPlan> = app
        .state
        .training_season_scan
        .as_ref()
        .map(|scan| {
            let end_date = derive_season_end_date(scan);
            plan_season_schedules(
                &scan.current_date,
                &end_date,
                &scan.fixtures,
                &app.state.season_schedule_rules,
                &templates,
            )
        })
        .unwrap_or_default();

    let scan_btn = fm_button(
        app,
        "training-scan-season",
        l(
            lang,
            "Analisar Horários e Jogos FM",
            "Scan FM Schedules & Fixtures",
        ),
        l(
            lang,
            "Lê os horários do FM27 (personalizados e predefinidos) e os jogos da época.",
            "Reads FM27's custom & built-in training schedules and season fixtures.",
        ),
        any_busy,
        spawn_scan_season_schedules,
        cx,
    );

    let import_fmf_btn = fm_button(
        app,
        "training-import-fmf",
        l(lang, "Importar .fmf para o FM", "Import All .fmf to FM"),
        l(
            lang,
            "Procura automaticamente ficheiros .fmf na pasta schedules/ do FM27 e importa em lote todos os horários ainda não carregados (se o carregador do FM27 ainda não estiver ativo, usa a janela aberta Treino › Horários › Personalizado › Carregar; plugin 0.4.3+).",
            "Automatically scans FM27's schedules/ folder and batch-imports all .fmf schedules not yet loaded (falls back to the open Training › Schedules › Custom › Load popup if FM27's loader isn't active yet; plugin 0.4.3+).",
        ),
        any_busy,
        spawn_batch_import_fmf_schedules,
        cx,
    );

    let import_btn = Button::new("training-import-json")
        .outline()
        .small()
        .label(l(lang, "Importar JSON", "Import JSON"))
        .tooltip(l(
            lang,
            "Importa modelos de horários semanais (7×3) de um ficheiro JSON.",
            "Import weekly training schedule templates (7×3 grid) from a JSON file.",
        ))
        .on_click(cx.listener(|this, _, _, cx| import_schedules_from_json(this, cx)));

    let plan_for_export = plan.clone();
    let export_btn = Button::new("training-export-json")
        .outline()
        .small()
        .label(l(lang, "Exportar JSON", "Export JSON"))
        .tooltip(l(
            lang,
            "Exporta horários em grelha (importados e predefinições App Meta) para JSON.",
            "Export grid-backed schedules (imported and App Meta presets) to JSON.",
        ))
        .on_click(cx.listener(move |this, _, _, cx| {
            export_schedules_to_json(this, &plan_for_export, cx);
        }));

    let blueprint_on = app.state.season_schedule_rules.freedom78_blueprint;
    let blueprint_btn = Button::new("training-freedom78-blueprint")
        .outline()
        .small()
        .label(match (lang, blueprint_on) {
            (Lang::Pt, true) => "Plano Freedom78: ligado",
            (Lang::Pt, false) => "Plano Freedom78: desligado",
            (Lang::En, true) => "Freedom78 plan: on",
            (Lang::En, false) => "Freedom78 plan: off",
        })
        .toggle_style(blueprint_on)
        .tooltip(l(
            lang,
            "Escolhe o horário de cada semana dos 44 horários Freedom78 (FMPortugal): pré-época W1–W4, fase pela data (Desenvolvimento, Consolidação, Reta Final), tema 1→4 em ciclo e variante pelos jogos da semana. Precisa dos .fmf importados no FM; as regras abaixo cobrem as semanas sem horário Freedom78.",
            "Picks each week from Freedom78's 44 schedules (FMPortugal): preseason W1–W4, phase from the date (Development, Consolidation, Run-In), theme cycling 1→4, and variant from the week's fixtures. Needs the .fmf files imported in FM; the rules below cover weeks with no Freedom78 schedule.",
        ))
        .on_click(cx.listener(|this, _, _, cx| {
            let rules = &mut this.state.season_schedule_rules;
            rules.freedom78_blueprint = !rules.freedom78_blueprint;
            this.state.persist();
            cx.notify();
        }));

    let ready = bridge_ready(&app.state.bridge_status);
    let can_apply_season = ready && !season_plan.is_empty();
    let season_plan_for_btn = season_plan.clone();
    let templates_for_btn = templates.clone();
    let apply_season_tip = if !ready {
        bridge_off_reason(&app.state.bridge_status, lang).to_string()
    } else if season_plan.is_empty() {
        l(
            lang,
            "Analise primeiro os horários e jogos do FM27 para gerar as semanas da época.",
            "Scan FM27 schedules and fixtures first to generate the season weeks.",
        )
        .to_string()
    } else {
        l(
            lang,
            "Aplica o horário escolhido a cada semana da época no FM27.",
            "Applies the chosen schedule to each planned week of the season in FM27.",
        )
        .to_string()
    };

    let apply_season_btn = Button::new("training-apply-season")
        .small()
        .label(format!(
            "● {}",
            l(lang, "Aplicar Época no FM", "Apply All Season in FM")
        ))
        .toggle_style(can_apply_season)
        .loading(app.state.training_season_busy)
        .disabled(any_busy || (ready && season_plan.is_empty()))
        .tooltip(apply_season_tip)
        .on_click(cx.listener(move |this, _, _, cx| {
            if !bridge_ready(&this.state.bridge_status) {
                this.section = NavSection::Settings;
                cx.notify();
                return;
            }
            spawn_apply_season_schedules(
                this,
                season_plan_for_btn.clone(),
                templates_for_btn.clone(),
                cx,
            );
        }));

    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;
    let muted_bg = cx.theme().muted;
    let warning = cx.theme().warning;

    let actions_row = div()
        .h_flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .w_full()
        .min_w_0()
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(scan_btn)
                .child(import_fmf_btn)
                .child(blueprint_btn)
                .child(import_btn)
                .child(export_btn),
        )
        .child(
            div()
                .h_flex()
                .items_center()
                .gap_1()
                .child(season_team_pills(app, lang, cx))
                .child(apply_season_btn),
        );

    let rules_grid = div()
        .v_flex()
        .w_full()
        .min_w_0()
        .gap_2()
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_stretch()
                .gap_2()
                .child(render_week_type_selector(
                    app,
                    &templates,
                    ScheduleMode::PreSeason,
                    0,
                    lang,
                    cx,
                ))
                .child(render_week_type_selector(
                    app,
                    &templates,
                    ScheduleMode::NoMatch,
                    1,
                    lang,
                    cx,
                )),
        )
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_stretch()
                .gap_2()
                .child(render_week_type_selector(
                    app,
                    &templates,
                    ScheduleMode::OneMatch,
                    2,
                    lang,
                    cx,
                ))
                .child(render_week_type_selector(
                    app,
                    &templates,
                    ScheduleMode::TwoMatches,
                    3,
                    lang,
                    cx,
                )),
        );

    let mut body = div()
        .v_flex()
        .w_full()
        .min_w_0()
        .gap_3()
        .child(actions_row)
        .when_some(app.state.training_season_status.as_ref(), |d, status| {
            let is_err = app.training_ui.season_status_is_err;
            d.child(
                div()
                    .w_full()
                    .min_w_0()
                    .px_2()
                    .py_1()
                    .rounded(px(RADIUS))
                    .border_1()
                    .border_color(if is_err { warning } else { border })
                    .bg(if is_err { with_alpha(warning, 0.14) } else { muted_bg })
                    .text_xs()
                    .text_color(fg)
                    .child(status.clone()),
            )
        })
        .child(rules_grid);

    if let Some(scan) = app.state.training_season_scan.as_ref() {
        let mut pre_cnt = 0usize;
        let mut no_cnt = 0usize;
        let mut one_cnt = 0usize;
        let mut two_cnt = 0usize;
        for wk in &season_plan {
            match wk.mode {
                ScheduleMode::PreSeason => pre_cnt += 1,
                ScheduleMode::NoMatch => no_cnt += 1,
                ScheduleMode::OneMatch => one_cnt += 1,
                ScheduleMode::TwoMatches => two_cnt += 1,
            }
        }

        let summary_text = match lang {
            Lang::Pt => format!(
                "{} semanas: {} Pré-Época · {} Sem Jogo · {} 1 Jogo · {} 2+ Jogos",
                season_plan.len(),
                pre_cnt,
                no_cnt,
                one_cnt,
                two_cnt
            ),
            Lang::En => format!(
                "{} weeks: {} Pre-Season · {} No Match · {} 1-Match · {} 2-Match",
                season_plan.len(),
                pre_cnt,
                no_cnt,
                one_cnt,
                two_cnt
            ),
        };

        let override_count = app.state.season_schedule_rules.week_overrides.len();

        let mut table_box = div()
            .v_flex()
            .w_full()
            .min_w_0()
            .rounded(px(RADIUS))
            .border_1()
            .border_color(border);

        if season_plan.is_empty() {
            table_box = table_box.child(
                div()
                    .p_2()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(l(
                        lang,
                        "Nenhuma semana planeada: abra Calendário/Jogos no FM27 e volte a analisar.",
                        "No weeks planned yet: open Schedule/Fixtures in FM27 and rescan.",
                    )),
            );
        } else {
            table_box = table_box.child(
                div()
                    .h_flex()
                    .w_full()
                    .min_w_0()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .pl_2()
                    .pr(px(14.0))
                    .py(px(5.0))
                    .bg(with_alpha(muted_bg, 0.7))
                    .border_b_1()
                    .border_color(border)
                    .text_xs()
                    .font_semibold()
                    .text_color(muted_fg)
                    .child(div().w(px(82.0)).flex_shrink_0().child(l(lang, "Semana", "Week")))
                    .child(div().w(px(64.0)).flex_shrink_0().child(l(lang, "Tipo", "Type")))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(l(lang, "Jogos", "Fixtures")),
                    )
                    .child(
                        div()
                            .w(px(210.0))
                            .flex_shrink_0()
                            .child(l(lang, "Horário da Semana", "Week Schedule")),
                    )
                    .child(div().w(px(62.0)).flex_shrink_0().child("")),
            );

            let mut rows = div().v_flex().w_full().min_w_0();
            let row_menu_items: Rc<Vec<(String, String)>> = Rc::new(
                templates
                    .iter()
                    .map(|tpl| {
                        let (s_lbl, _) = source_badge(tpl.source, lang);
                        (tpl.id.clone(), format!("[{s_lbl}] {}", tpl.name))
                    })
                    .collect(),
            );
            let entity = cx.entity();
            let reset_lbl: SharedString = l(
                lang,
                "Repor regra predefinida",
                "Reset to default rule",
            )
            .into();

            for (idx, wk) in season_plan.iter().enumerate() {
                let (m_lbl, m_tone) = week_mode_short_badge(wk.mode, lang);
                let match_summary = if wk.match_labels.is_empty() {
                    "—".to_string()
                } else {
                    wk.match_labels.join(" · ")
                };

                let is_overridden = wk.is_overridden;
                let active_tpl_id = wk.template_id.clone();
                let raw_btn_lbl = if is_overridden {
                    format!("★ {}", wk.template_name)
                } else {
                    wk.template_name.clone()
                };
                let btn_lbl = truncate_label(&raw_btn_lbl, 22);
                let picker_tip = if is_overridden {
                    match lang {
                        Lang::Pt => {
                            format!("{} (exceção semanal — clique para alterar ou repor)", wk.template_name)
                        }
                        Lang::En => {
                            format!("{} (week override — click to change or reset)", wk.template_name)
                        }
                    }
                } else {
                    wk.template_name.clone()
                };

                let menu_items_rc = row_menu_items.clone();
                let entity_for_row = entity.clone();
                let week_start_for_menu = wk.week_start.clone();
                let reset_lbl_row = reset_lbl.clone();

                let week_picker_btn = Button::new(("season-week-pick", idx))
                    .outline()
                    .xsmall()
                    .w_full()
                    .min_w_0()
                    .justify_between()
                    .dropdown_caret(true)
                    .label(btn_lbl)
                    .when(is_overridden, |b| {
                        b.border_color(warning).bg(with_alpha(warning, 0.12))
                    })
                    .tooltip(picker_tip)
                    .dropdown_menu(move |mut menu, _, _| {
                        menu = menu.scrollable(true).max_h(px(360.0)).min_w(px(260.0));
                        if is_overridden {
                            let entity_reset = entity_for_row.clone();
                            let ws_reset = week_start_for_menu.clone();
                            menu = menu
                                .item(PopupMenuItem::new(reset_lbl_row.clone()).on_click(
                                    move |_, _, cx| {
                                        let ws = ws_reset.clone();
                                        entity_reset.update(cx, |this, cx| {
                                            this.state
                                                .season_schedule_rules
                                                .clear_week_override(&ws);
                                            this.state.persist();
                                            cx.notify();
                                        });
                                    },
                                ))
                                .separator();
                        }
                        for (tpl_id, label) in menu_items_rc.iter() {
                            let entity_pick = entity_for_row.clone();
                            let ws_pick = week_start_for_menu.clone();
                            let id_owned = tpl_id.clone();
                            let checked = *tpl_id == active_tpl_id;
                            menu = menu.item(
                                PopupMenuItem::new(label.clone())
                                    .checked(checked)
                                    .on_click(move |_, _, cx| {
                                        let ws = ws_pick.clone();
                                        let id_val = id_owned.clone();
                                        entity_pick.update(cx, |this, cx| {
                                            this.state
                                                .season_schedule_rules
                                                .set_week_override(ws, id_val);
                                            this.state.persist();
                                            cx.notify();
                                        });
                                    }),
                            );
                        }
                        menu
                    });

                let apply_week_tip = if !ready {
                    bridge_off_reason(&app.state.bridge_status, lang).to_string()
                } else {
                    match lang {
                        Lang::Pt => format!(
                            "Aplicar {} apenas na semana {} no FM27.",
                            wk.template_name, wk.week_start
                        ),
                        Lang::En => format!(
                            "Apply {} to week {} only in FM27.",
                            wk.template_name, wk.week_start
                        ),
                    }
                };
                let wk_for_apply = wk.clone();
                let templates_for_apply = templates.clone();
                let apply_week_btn = Button::new(("season-week-apply", idx))
                    .xsmall()
                    .w_full()
                    .label(l(lang, "Aplicar", "Apply"))
                    .toggle_style(ready)
                    .disabled(any_busy)
                    .tooltip(apply_week_tip)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !bridge_ready(&this.state.bridge_status) {
                            this.section = NavSection::Settings;
                            cx.notify();
                            return;
                        }
                        spawn_apply_single_season_week(
                            this,
                            wk_for_apply.clone(),
                            templates_for_apply.clone(),
                            cx,
                        );
                    }));

                rows = rows.child(
                    div()
                        .h_flex()
                        .w_full()
                        .min_w_0()
                        .h(px(32.0))
                        .flex_shrink_0()
                        .items_center()
                        .gap_2()
                        .pl_2()
                        .pr(px(14.0))
                        .when(idx > 0, |d| d.border_t_1().border_color(border))
                        .when(is_overridden, |d| d.bg(with_alpha(warning, 0.06)))
                        .child(
                            div()
                                .w(px(82.0))
                                .flex_shrink_0()
                                .text_xs()
                                .font_semibold()
                                .text_color(fg)
                                .child(wk.week_start.clone()),
                        )
                        .child(
                            div()
                                .w(px(64.0))
                                .flex_shrink_0()
                                .h_flex()
                                .child(badge_pill(m_lbl, m_tone, cx)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(muted_fg)
                                .truncate()
                                .child(match_summary),
                        )
                        .child(
                            div()
                                .w(px(210.0))
                                .flex_shrink_0()
                                .child(week_picker_btn),
                        )
                        .child(
                            div()
                                .w(px(62.0))
                                .flex_shrink_0()
                                .child(apply_week_btn),
                        ),
                );
            }

            let list_h = ((season_plan.len() as f32) * 32.0 + 4.0).clamp(44.0, 288.0);
            table_box = table_box.child(
                rows.h(px(list_h))
                    .overflow_y_scrollbar()
                    .id("training-season-weeks-list"),
            );
        }

        let apply_all_weeks_plan = season_plan.clone();
        let apply_all_weeks_tpls = templates.clone();
        let apply_all_weeks_btn = Button::new("training-apply-all-weeks-table")
            .xsmall()
            .label(match lang {
                Lang::Pt => format!("Aplicar Todas ({})", season_plan.len()),
                Lang::En => format!("Apply All ({})", season_plan.len()),
            })
            .toggle_style(can_apply_season)
            .loading(app.state.training_season_busy)
            .disabled(any_busy || (ready && season_plan.is_empty()))
            .tooltip(l(
                lang,
                "Aplica os horários planeados (incluindo exceções semanais) a todas as semanas listadas no FM27.",
                "Applies all listed weekly schedules (including per-week overrides) to FM27.",
            ))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !bridge_ready(&this.state.bridge_status) {
                    this.section = NavSection::Settings;
                    cx.notify();
                    return;
                }
                spawn_apply_season_schedules(
                    this,
                    apply_all_weeks_plan.clone(),
                    apply_all_weeks_tpls.clone(),
                    cx,
                );
            }));

        body = body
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
                            .child(summary_text),
                    )
                    .child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .when(override_count > 0, |d| {
                                d.child(
                                    Button::new("training-clear-week-overrides")
                                        .ghost()
                                        .xsmall()
                                        .label(match lang {
                                            Lang::Pt => {
                                                format!("Limpar exceções ({override_count})")
                                            }
                                            Lang::En => {
                                                format!("Clear overrides ({override_count})")
                                            }
                                        })
                                        .tooltip(l(
                                            lang,
                                            "Remove todas as exceções semanais e repõe as regras por tipo de semana.",
                                            "Clears all per-week overrides and reverts every week to its default week-type rule.",
                                        ))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.state
                                                .season_schedule_rules
                                                .clear_all_week_overrides();
                                            this.state.persist();
                                            cx.notify();
                                        })),
                                )
                            })
                            .when(!season_plan.is_empty(), |d| d.child(apply_all_weeks_btn))
                            .when(!scan.is_complete, |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(muted_fg)
                                        .child(l(
                                            lang,
                                            "Dica: abra Calendário / Jogos no FM27 uma vez e volte a analisar para a época completa.",
                                            "Tip: open Schedule/Fixtures in FM27 once and rescan for full season.",
                                        )),
                                )
                            }),
                    ),
            )
            .child(render_friendly_days(app, scan, lang, cx))
            .child(table_box);
    } else {
        body = body.child(
            div()
                .p_2()
                .rounded(px(RADIUS))
                .border_1()
                .border_color(border)
                .bg(with_alpha(muted_bg, 0.4))
                .text_xs()
                .text_color(muted_fg)
                .child(l(
                    lang,
                    "Clique em \"Analisar Horários e Jogos FM\" (com Calendário / Jogos aberto no FM27 para ler toda a época), \"Importar .fmf para o FM\" (procura automaticamente na pasta schedules/ do FM27 ou no diálogo Treino › Horários › Personalizado › Carregar aberto) ou em \"Importar JSON\" para adicionar horários personalizados.",
                    "Click \"Scan FM Schedules & Fixtures\" (with Schedule / Fixtures open in FM27 to scan the whole season), \"Import All .fmf to FM\" (automatically scans FM27's schedules/ folder or the open Training › Schedules › Custom › Load popup) or \"Import JSON\" to add custom schedules.",
                )),
        );
    }

    collapsible_card(
        "training-card-season",
        l(
            lang,
            "Planeamento da Época e Biblioteca de Horários",
            "Season Schedule Planner & Library",
        ),
        None,
        app.state.is_panel_collapsed("training-season"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("training-season");
            cx.notify();
        }),
        body,
        cx,
    )
    .into_any_element()
}

fn spawn_apply_all(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    if app.training_ui.bridge_running || app.state.training_season_busy {
        return;
    }
    let tactic = app.state.tactic.clone();
    let squad = app.state.squad.clone();
    let mode = app.training_ui.mode;
    let fit_mode = app.state.fit_mode;
    let live_te = app.training_ui.live_te_for(&tactic).cloned();
    let lang = app.state.lang;
    app.training_ui.bridge_running = true;
    app.state.set_busy(
        l(
            lang,
            "1/5 · A aplicar regras de descanso no FM…",
            "1/5 · Applying rest rules in FM…",
        ),
        Some(0.1),
    );
    cx.notify();

    cx.spawn(async move |this, cx| {
        let progress: Arc<Mutex<Option<(String, f32)>>> = Arc::new(Mutex::new(None));
        let done = Arc::new(AtomicBool::new(false));
        let job = cx.background_executor().spawn({
            let (progress, done) = (progress.clone(), done.clone());
            async move {
                let _done = DoneGuard(done);
                let set_step = |pt: &str, en: &str, pct: f32| {
                    if let Ok(mut g) = progress.lock() {
                        *g = Some((l(lang, pt, en).to_string(), pct));
                    }
                };
                let audit = audit_tactic(&tactic, &squad, fit_mode, lang);
                let plan = optimize_training(&tactic, &squad, &audit, mode, fit_mode, live_te.as_ref(), lang);
                let mut client = BackendBridgeTransport::client(lang);
                let c = client.context()?;

                let mut total = BridgeTrainingApplySummary {
                    section: l(lang, "Aplicar Tudo (Treino)", "Apply All (Training)").to_string(),
                    ..Default::default()
                };

                set_step(
                    "1/5 · A aplicar regras de descanso no FM…",
                    "1/5 · Applying rest rules in FM…",
                    0.15,
                );
                let rest_res = client.apply_rest_intensity(&plan.rest_rules);
                merge_summary(
                    &mut total,
                    l(lang, "Descanso", "Rest"),
                    rest_res,
                    lang,
                );

                set_step(
                    "2/5 · A aplicar treino individual no FM…",
                    "2/5 · Applying individual training in FM…",
                    0.35,
                );
                if !plan.individual.is_empty() {
                    let ind_res = client.apply_individual_training(&plan.individual, &squad, |_| {});
                    merge_summary(
                        &mut total,
                        l(lang, "Individual", "Individual"),
                        ind_res,
                        lang,
                    );
                } else {
                    total.notes.push(format!(
                        "{}: {}",
                        l(lang, "Individual", "Individual"),
                        l(lang, "sem jogadores carregados", "no squad loaded")
                    ));
                }

                set_step(
                    "3/5 · A aplicar grupos de mentoria no FM…",
                    "3/5 · Applying mentoring groups in FM…",
                    0.55,
                );
                if !plan.mentoring_groups.is_empty() {
                    let men_res = client.apply_mentoring_groups(&plan.mentoring_groups, &squad);
                    merge_summary(
                        &mut total,
                        l(lang, "Mentoria", "Mentoring"),
                        men_res,
                        lang,
                    );
                } else {
                    total.notes.push(format!(
                        "{}: {}",
                        l(lang, "Mentoria", "Mentoring"),
                        l(lang, "sem grupos elegíveis", "no eligible groups")
                    ));
                }

                set_step(
                    "4/5 · A otimizar treinadores no FM…",
                    "4/5 · Optimizing coaches in FM…",
                    0.72,
                );
                let mut coach_out = None;
                match client.read_coach_assignments(c) {
                    Ok(live) => {
                        let cplan = optimize_coach_assignments(&live, lang);
                        if !cplan.changes.is_empty() {
                            let c_res = client.apply_coach_assignments(&cplan);
                            merge_summary(
                                &mut total,
                                l(lang, "Treinadores", "Coaches"),
                                c_res,
                                lang,
                            );
                            if let Ok(refreshed) = client.read_coach_assignments(c) {
                                let replan = optimize_coach_assignments(&refreshed, lang);
                                coach_out = Some((refreshed, replan));
                            } else {
                                coach_out = Some((live, cplan));
                            }
                        } else {
                            total.notes.push(format!(
                                "{}: {} ({}/{})",
                                l(lang, "Treinadores", "Coaches"),
                                l(lang, "já otimizado", "already optimal"),
                                cplan.covered_categories,
                                cplan.total_categories
                            ));
                            coach_out = Some((live, cplan));
                        }
                    }
                    Err(err) => {
                        total.failed += 1;
                        total.notes.push(format!(
                            "{}: {err}",
                            l(lang, "Treinadores", "Coaches")
                        ));
                    }
                }

                set_step(
                    "5/5 · A aplicar calendário semanal no FM…",
                    "5/5 · Applying weekly calendar in FM…",
                    0.88,
                );
                match client.read_training_calendar(c) {
                    Ok(days) => {
                        let slice = next_editable_week(&days);
                        let edits = build_calendar_week_edits(slice, &plan);
                        if edits.is_empty() {
                            total.notes.push(format!(
                                "{}: {}",
                                l(lang, "Calendário", "Calendar"),
                                l(lang, "sem alterações editáveis", "no editable changes needed")
                            ));
                        } else {
                            let cal_res = client.apply_calendar_edits(&edits, |_| {});
                            merge_summary(
                                &mut total,
                                l(lang, "Calendário", "Calendar"),
                                cal_res,
                                lang,
                            );
                        }
                    }
                    Err(BridgeError::State(_)) => {
                        total.notes.push(
                            l(
                                lang,
                                "Calendário: calendário semanal indisponível no FM27 (abra Treino › Calendário uma vez se necessário).",
                                "Calendar: weekly calendar unavailable in FM27 (open Training › Calendar once if needed).",
                            )
                            .to_string(),
                        );
                    }
                    Err(err) => {
                        total.failed += 1;
                        total.notes.push(format!(
                            "{}: {err}",
                            l(lang, "Calendário", "Calendar")
                        ));
                    }
                }

                Ok::<_, BridgeError>((total, coach_out))
            }
        });

        while !done.load(Ordering::Acquire) {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            if let Some((msg, pct)) = progress.lock().ok().and_then(|g| g.clone()) {
                let _ = this.update(cx, |this, cx| {
                    this.state.set_busy(msg, Some(pct));
                    cx.notify();
                });
            }
        }

        let res = job.await;
        let _ = this.update(cx, |this, cx| {
            this.training_ui.bridge_running = false;
            this.state.clear_busy();
            match res {
                Ok((summary, coach_out)) => {
                    if let Some((live, cplan)) = coach_out {
                        this.training_ui.live_coaches = Some(live);
                        this.training_ui.coach_plan = Some(cplan);
                    }
                    let lang = this.state.lang;
                    finish_apply_summary(this, summary, lang);
                }
                Err(err) => this.state.set_toast(err.to_string(), ToastKind::Error),
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}

fn spawn_apply_week(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let tactic = app.state.tactic.clone();
    let squad = app.state.squad.clone();
    let mode = app.training_ui.mode;
    let fit_mode = app.state.fit_mode;
    let live_te = app.training_ui.live_te_for(&tactic).cloned();
    spawn_training_job(
        app,
        "A aplicar semana de treino no FM…",
        "Applying weekly schedule in FM…",
        move |lang| {
            let audit = audit_tactic(&tactic, &squad, fit_mode, lang);
            let plan = optimize_training(&tactic, &squad, &audit, mode, fit_mode, live_te.as_ref(), lang);
            let mut client = BackendBridgeTransport::client(lang);
            let c = client.context()?;
            let days = client.read_training_calendar(c)?;
            let slice = next_editable_week(&days);
            let edits = build_calendar_week_edits(slice, &plan);
            if edits.is_empty() {
                return Ok(BridgeTrainingApplySummary {
                    section: l(lang, "Calendário Semanal", "Weekly Calendar").to_string(),
                    applied: 0,
                    skipped: slice.len(),
                    failed: 0,
                    notes: vec![l(
                        lang,
                        "A próxima semana editável já corresponde ao plano.",
                        "The next editable week already matches the plan.",
                    )
                    .to_string()],
                });
            }
            let mut summary = client.apply_calendar_edits(&edits, |_| {})?;
            summary.section = l(lang, "Calendário Semanal", "Weekly Calendar").to_string();
            Ok(summary)
        },
        |this, summary, _| {
            let lang = this.state.lang;
            finish_apply_summary(this, summary, lang);
        },
        cx,
    );
}

fn spawn_apply_rest(app: &mut ArchitectApp, rules: Vec<RestConditionRule>, cx: &mut Context<ArchitectApp>) {
    spawn_training_job(
        app,
        "A aplicar regras de descanso no FM…",
        "Applying rest intensity rules in FM…",
        move |lang| {
            let mut client = BackendBridgeTransport::client(lang);
            let mut summary = client.apply_rest_intensity(&rules)?;
            summary.section = l(lang, "Descanso e Intensidade", "Rest & Intensity").to_string();
            Ok(summary)
        },
        |this, summary, _| {
            let lang = this.state.lang;
            finish_apply_summary(this, summary, lang);
        },
        cx,
    );
}

fn spawn_read_effectiveness(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    if app.training_ui.bridge_running || app.state.training_season_busy {
        return;
    }
    // A failed read must not leave the previous report driving the plan.
    app.training_ui.live_te = None;
    let key = TacticKey::of(&app.state.tactic);
    spawn_training_job(
        app,
        "A ler a Eficácia Tática do FM27…",
        "Reading FM27's Tactical Effectiveness…",
        move |lang| {
            let mut client = BackendBridgeTransport::client(lang);
            let c = client.context()?;
            client.read_tactical_effectiveness(c)
        },
        |this, te, _| {
            let lang = this.state.lang;
            let msg = format!(
                "{}: {}%",
                l(lang, "Eficácia Tática", "Tactical Effectiveness"),
                te.overall
            );
            this.training_ui.live_te = Some((key, te));
            this.state.set_toast(msg, ToastKind::Success);
        },
        cx,
    );
}

fn spawn_scan_coaches(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    spawn_training_job(
        app,
        "A ler treinadores do FM27…",
        "Scanning FM27 coaching staff…",
        move |lang| {
            let mut client = BackendBridgeTransport::client(lang);
            let c = client.context()?;
            let live = client.read_coach_assignments(c)?;
            let plan = optimize_coach_assignments(&live, lang);
            Ok((live, plan))
        },
        |this, (live, plan), _| {
            let lang = this.state.lang;
            let msg = format!(
                "{}: {} {} · {}/{} · {} {}",
                l(lang, "Treinadores", "Coaches"),
                live.coaches.len(),
                l(lang, "lidos", "scanned"),
                plan.covered_categories,
                plan.total_categories,
                plan.changes.len(),
                l(lang, "alterações", "changes"),
            );
            this.training_ui.live_coaches = Some(live);
            this.training_ui.coach_plan = Some(plan);
            this.state.set_toast(msg, ToastKind::Success);
        },
        cx,
    );
}

fn spawn_apply_coaches(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let Some(plan) = app.training_ui.coach_plan.clone() else {
        let lang = app.state.lang;
        app.state.set_toast(
            l(
                lang,
                "Analise os treinadores primeiro.",
                "Scan coaches first.",
            ),
            ToastKind::Warn,
        );
        cx.notify();
        return;
    };
    spawn_training_job(
        app,
        "A aplicar distribuição de treinadores no FM…",
        "Applying coach assignments in FM…",
        move |lang| {
            let mut client = BackendBridgeTransport::client(lang);
            let mut summary = client.apply_coach_assignments(&plan)?;
            summary.section = l(lang, "Treinadores", "Coaches").to_string();
            let refreshed = client
                .context()
                .and_then(|c| client.read_coach_assignments(c))
                .ok()
                .map(|live| {
                    let next_plan = optimize_coach_assignments(&live, lang);
                    (live, next_plan)
                });
            Ok((summary, refreshed))
        },
        |this, (summary, refreshed), _| {
            if let Some((live, next_plan)) = refreshed {
                this.training_ui.live_coaches = Some(live);
                this.training_ui.coach_plan = Some(next_plan);
            }
            let lang = this.state.lang;
            finish_apply_summary(this, summary, lang);
        },
        cx,
    );
}

fn spawn_apply_individual(
    app: &mut ArchitectApp,
    recs: Vec<IndividualTrainingRec>,
    squad: Vec<Player>,
    cx: &mut Context<ArchitectApp>,
) {
    if recs.is_empty() {
        let lang = app.state.lang;
        app.state.set_toast(
            l(
                lang,
                "Sem recomendações individuais visíveis para aplicar.",
                "No visible individual recommendations to apply.",
            ),
            ToastKind::Warn,
        );
        cx.notify();
        return;
    }
    spawn_training_job(
        app,
        "A aplicar treino individual no FM…",
        "Applying individual training in FM…",
        move |lang| {
            let mut client = BackendBridgeTransport::client(lang);
            let mut summary = client.apply_individual_training(&recs, &squad, |_| {})?;
            summary.section = l(lang, "Treino Individual", "Individual Training").to_string();
            Ok(summary)
        },
        |this, summary, _| {
            let lang = this.state.lang;
            finish_apply_summary(this, summary, lang);
        },
        cx,
    );
}

fn spawn_apply_mentoring(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let tactic = app.state.tactic.clone();
    let squad = app.state.squad.clone();
    let mode = app.training_ui.mode;
    let fit_mode = app.state.fit_mode;
    let lang = app.state.lang;
    let audit = audit_tactic(&tactic, &squad, fit_mode, lang);
    let plan = optimize_training(&tactic, &squad, &audit, mode, fit_mode, None, lang);
    if plan.mentoring_groups.is_empty() {
        app.state.set_toast(
            l(
                lang,
                "Sem grupos de mentoria recomendados para este plantel.",
                "No mentoring groups recommended for this squad.",
            ),
            ToastKind::Warn,
        );
        cx.notify();
        return;
    }
    let groups = plan.mentoring_groups;
    spawn_training_job(
        app,
        "A aplicar grupos de mentoria no FM…",
        "Applying mentoring groups in FM…",
        move |lang| {
            let mut client = BackendBridgeTransport::client(lang);
            let mut summary = client.apply_mentoring_groups(&groups, &squad)?;
            summary.section = l(lang, "Grupos de Mentoria", "Mentoring Groups").to_string();
            Ok(summary)
        },
        |this, summary, _| {
            let lang = this.state.lang;
            finish_apply_summary(this, summary, lang);
        },
        cx,
    );
}

fn render_result_banner(
    res: &BridgeTrainingApplySummary,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let dismiss_btn = Button::new("training-dismiss-result")
        .ghost()
        .xsmall()
        .label("×")
        .tooltip(l(lang, "Fechar resumo", "Dismiss summary"))
        .on_click(cx.listener(|this, _, _, cx| {
            this.training_ui.last_result = None;
            cx.notify();
        }));

    let accent = {
        let theme = cx.theme();
        if res.failed > 0 && res.applied == 0 {
            theme.danger
        } else if res.failed > 0 {
            theme.warning
        } else {
            theme.info
        }
    };
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;

    let mut banner = div()
        .v_flex()
        .w_full()
        .min_w_0()
        .gap_1()
        .p_3()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(accent)
        .bg(with_alpha(accent, 0.12))
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(fg)
                                .child(res.section.clone()),
                        )
                        .child(badge_pill(
                            format!("{} {}", res.applied, l(lang, "aplicadas", "applied")),
                            BadgeTone::Good,
                            cx,
                        ))
                        .child(badge_pill(
                            format!("{} {}", res.skipped, l(lang, "ignoradas", "skipped")),
                            BadgeTone::Muted,
                            cx,
                        ))
                        .when(res.failed > 0, |d| {
                            d.child(badge_pill(
                                format!("{} {}", res.failed, l(lang, "falhadas", "failed")),
                                BadgeTone::Crit,
                                cx,
                            ))
                        }),
                )
                .child(dismiss_btn),
        );

    for note in res.notes.iter().take(4) {
        banner = banner.child(
            div()
                .w_full()
                .min_w_0()
                .truncate()
                .text_xs()
                .text_color(muted_fg)
                .child(note.clone()),
        );
    }
    banner.into_any_element()
}

fn render_prio_card(
    app: &ArchitectApp,
    plan: &OptimizedTrainingPlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;
    let warning = cx.theme().warning;
    let mut prio_body = div()
        .v_flex()
        .gap_2()
        .min_w_0()
        .child(render_live_te(app, lang, cx));

    for (idx, area) in plan.areas.iter().enumerate() {
        let mut seen = HashSet::new();
        let reasons: Vec<&str> = area
            .why
            .iter()
            .filter(|w| seen.insert(w.as_str()))
            .map(String::as_str)
            .collect();
        let tone = if idx < 2 {
            BadgeTone::Warn
        } else {
            BadgeTone::Info
        };
        prio_body = prio_body.child(
            div()
                .h_flex()
                .items_start()
                .gap_2()
                .py_2()
                .when(idx > 0, |d| d.border_t_1().border_color(border))
                .child(badge_pill(format!("{}", idx + 1), tone, cx))
                .child(
                    div()
                        .v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(fg)
                                .truncate()
                                .child(area_display(area.key, lang)),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(reasons.join(" · ")),
                        ),
                ),
        );
    }

    if plan.cohesion_needed {
        prio_body = prio_body.child(
            div()
                .p_2()
                .rounded(px(RADIUS))
                .border_1()
                .border_color(warning)
                .bg(with_alpha(warning, 0.14))
                .text_xs()
                .text_color(fg)
                .child(l(
                    lang,
                    "Complexidade acima do que o XI absorve: inclua Coesão da Equipa e reduza instruções.",
                    "Complexity exceeds what the XI can absorb: include Team Cohesion and reduce instructions.",
                )),
        );
    }

    collapsible_card(
        "training-card-prio",
        l(
            lang,
            "Prioridades de Compreensão Tática",
            "Tactical Understanding priorities",
        ),
        None,
        app.state.is_panel_collapsed("training-prio"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("training-prio");
            cx.notify();
        }),
        prio_body,
        cx,
    )
    .into_any_element()
}

/// A report percentage, or an en dash when FM left it out.
fn pct_or_dash(pct: Option<u8>) -> String {
    pct.map_or_else(|| "–".into(), |p| format!("{p}%"))
}

/// FM's Tactical Effectiveness summary plus the button that reads it.
fn render_live_te(app: &ArchitectApp, lang: Lang, cx: &mut Context<ArchitectApp>) -> AnyElement {
    let muted_fg = cx.theme().muted_foreground;
    let busy = app.training_ui.bridge_running || app.state.training_season_busy;
    let btn = fm_button(
        app,
        "training-read-te",
        l(
            lang,
            "Ler Eficácia Tática do FM",
            "Read Tactical Effectiveness from FM",
        ),
        l(
            lang,
            "Só leitura. As áreas abaixo de 60% sobem nas prioridades.",
            "Read-only. Areas below 60% move up the priorities.",
        ),
        busy,
        spawn_read_effectiveness,
        cx,
    );
    let mut col = div().v_flex().w_full().min_w_0().gap_1().child(btn);
    if let Some(te) = app.training_ui.live_te_for(&app.state.tactic) {
        let summary = format!(
            "{} {}% · {} {}% · {} {} · {} {} · {} {} · {} {}",
            l(lang, "Global", "Overall"),
            te.overall,
            l(lang, "Compreensão Tática", "Tactical Understanding"),
            te.tactical_understanding,
            l(lang, "Capacidade", "Player Ability"),
            pct_or_dash(te.player_ability),
            l(lang, "Adesão", "Player Buy-In"),
            pct_or_dash(te.player_buy_in),
            l(lang, "Próximo Jogo", "Next Match Info"),
            pct_or_dash(te.next_match_info),
            l(lang, "Complexidade", "Complexity"),
            pct_or_dash(te.complexity),
        );
        col = col.child(div().text_xs().text_color(muted_fg).child(summary));
        for line in &te.feedback {
            col = col.child(
                div()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(format!("· {line}")),
            );
        }
    }
    col.into_any_element()
}

fn render_week_card(
    app: &ArchitectApp,
    plan: &OptimizedTrainingPlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let mode = app.training_ui.mode;

    let mut mode_pills = div().h_flex().flex_wrap().items_center().gap_1();
    for (idx, m) in [
        ScheduleMode::PreSeason,
        ScheduleMode::OneMatch,
        ScheduleMode::TwoMatches,
        ScheduleMode::NoMatch,
    ]
    .into_iter()
    .enumerate()
    {
        mode_pills = mode_pills.child(
            Button::new(("training-mode", idx))
                .xsmall()
                .toggle_style(mode == m)
                .label(mode_label(m, lang))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.training_ui.mode = m;
                    cx.notify();
                })),
        );
    }

    let any_busy = app.training_ui.bridge_running || app.state.training_season_busy;
    let apply_week_btn = fm_button(
        app,
        "training-apply-week",
        l(lang, "Aplicar Semana no FM", "Apply Week in FM"),
        l(
            lang,
            "Lê o calendário do FM27 (com alternativa da vista geral de 2 semanas) e aplica a próxima semana editável com confirmação.",
            "Reads FM27's live calendar (with 2-week overview fallback) and applies the next editable week with read-back confirmation.",
        ),
        any_busy,
        spawn_apply_week,
        cx,
    );

    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;

    let toolbar = div()
        .h_flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .pb_2()
        .child(mode_pills)
        .child(apply_week_btn);

    let mut week_table = div().v_flex().w_full().min_w_0().child(
        div()
            .h_flex()
            .items_center()
            .gap_1()
            .px_1()
            .py_1()
            .border_b_1()
            .border_color(border)
            .text_xs()
            .font_semibold()
            .text_color(muted_fg)
            .child(div().w(px(36.0)).flex_shrink_0().child(l(lang, "Dia", "Day")))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(l(lang, "Manhã", "Morning")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(l(lang, "Tarde", "Afternoon")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(l(lang, "Extra", "Extra")),
            ),
    );

    for day in &plan.week {
        let mut row = div()
            .h_flex()
            .items_center()
            .gap_1()
            .px_1()
            .py(px(5.0))
            .border_b_1()
            .border_color(border)
            .child(
                div()
                    .w(px(36.0))
                    .flex_shrink_0()
                    .text_xs()
                    .font_semibold()
                    .text_color(fg)
                    .child(day_short_label(day.day_idx, lang)),
            );

        for sid in day.sessions {
            let label = training_session(sid)
                .map(|s| lang.pick(s.pt, s.en).to_string())
                .unwrap_or_else(|| sid.to_string());
            let muted = sid == 300;
            row = row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(if muted { muted_fg } else { fg })
                    .truncate()
                    .child(label),
            );
        }
        week_table = week_table.child(row);
    }

    let week_body = div()
        .v_flex()
        .w_full()
        .min_w_0()
        .gap_1()
        .child(toolbar)
        .child(week_table);

    collapsible_card(
        "training-card-week",
        l(lang, "Otimizador de Semana", "Weekly Schedule Optimizer"),
        None,
        app.state.is_panel_collapsed("training-week"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("training-week");
            cx.notify();
        }),
        week_body,
        cx,
    )
    .into_any_element()
}

fn render_rest_card(
    app: &ArchitectApp,
    plan: &OptimizedTrainingPlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let rules_for_btn = plan.rest_rules.clone();
    let any_busy = app.training_ui.bridge_running || app.state.training_season_busy;
    let apply_rest_btn = fm_button(
        app,
        "training-apply-rest",
        l(lang, "Aplicar Descanso no FM", "Apply Rest in FM"),
        l(
            lang,
            "Define os 5 escalões de intensidade de descanso no FM27.",
            "Applies all 5 rest/condition intensity tiers in FM27.",
        ),
        any_busy,
        move |this, cx| spawn_apply_rest(this, rules_for_btn.clone(), cx),
        cx,
    );

    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;

    let mut body = div().v_flex().w_full().min_w_0().gap_2().child(
        div()
            .h_flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(l(
                        lang,
                        "Regra de ZaZ: dupla intensidade com boa ou excelente condição, descanso abaixo disso (a app limita a normal com pressão extrema e plantel propenso a lesões).",
                        "ZaZ's rule: Double Intensity at good or excellent condition, rest below it (the app caps at Normal for extreme pressing with an injury-prone squad).",
                    )),
            )
            .child(apply_rest_btn),
    );

    for (idx, rule) in plan.rest_rules.iter().enumerate() {
        let (lbl, tone) = rest_intensity_badge(rule.intensity_id, lang);
        body = body.child(
            div()
                .h_flex()
                .items_start()
                .gap_2()
                .py(px(6.0))
                .when(idx > 0, |d| d.border_t_1().border_color(border))
                .child(
                    div()
                        .w(px(78.0))
                        .flex_shrink_0()
                        .text_xs()
                        .font_semibold()
                        .text_color(fg)
                        .child(rest_tier_label(rule.tier, lang)),
                )
                .child(div().flex_shrink_0().child(badge_pill(lbl, tone, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(rule.reason.clone()),
                ),
        );
    }

    collapsible_card(
        "training-card-rest",
        l(lang, "Descanso e Condição Física", "Rest & Condition Intensity"),
        None,
        app.state.is_panel_collapsed("training-rest"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("training-rest");
            cx.notify();
        }),
        body,
        cx,
    )
    .into_any_element()
}

fn render_coaches_card(
    app: &ArchitectApp,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let any_busy = app.training_ui.bridge_running || app.state.training_season_busy;
    let scan_btn = fm_button(
        app,
        "training-scan-coaches",
        l(
            lang,
            "Analisar e Otimizar Treinadores",
            "Scan & Optimize Coaches",
        ),
        l(
            lang,
            "Lê a equipa técnica no FM27 e calcula a distribuição ideal pelas 9 categorias.",
            "Reads your live coaching staff from FM27 and optimizes all 9 categories.",
        ),
        any_busy,
        spawn_scan_coaches,
        cx,
    );

    let has_coaches = app.training_ui.live_coaches.is_some() && app.training_ui.coach_plan.is_some();
    let apply_btn = has_coaches.then(|| {
        fm_button(
            app,
            "training-apply-coaches",
            l(lang, "Aplicar Treinadores no FM", "Apply Coaches in FM"),
            l(
                lang,
                "Aplica no FM27 apenas as alterações propostas para equilibrar as categorias.",
                "Applies the proposed coach assignment diff in FM27.",
            ),
            any_busy,
            spawn_apply_coaches,
            cx,
        )
    });

    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;
    let mut body = div().v_flex().w_full().min_w_0().gap_2();

    if let (Some(live), Some(cplan), Some(apply_btn)) = (
        app.training_ui.live_coaches.as_ref(),
        app.training_ui.coach_plan.as_ref(),
        apply_btn,
    ) {
        body = body
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(scan_btn)
                    .child(apply_btn),
            )
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(badge_pill(
                        format!(
                            "{} {}",
                            live.coaches.len(),
                            l(lang, "treinadores", "coaches")
                        ),
                        BadgeTone::Info,
                        cx,
                    ))
                    .child(badge_pill(
                        format!(
                            "{}/{} {}",
                            cplan.covered_categories,
                            cplan.total_categories,
                            l(lang, "categorias", "categories")
                        ),
                        if cplan.covered_categories == cplan.total_categories
                            && cplan.total_categories > 0
                        {
                            BadgeTone::Good
                        } else {
                            BadgeTone::Warn
                        },
                        cx,
                    ))
                    .child(badge_pill(
                        format!(
                            "{} {}",
                            cplan.changes.len(),
                            l(lang, "alterações", "changes")
                        ),
                        if cplan.changes.is_empty() {
                            BadgeTone::Muted
                        } else {
                            BadgeTone::Warn
                        },
                        cx,
                    )),
            );

        for note in &cplan.notes {
            body = body.child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(note.clone()),
            );
        }

        if !cplan.changes.is_empty() {
            let mut changes_list = div()
                .v_flex()
                .w_full()
                .min_w_0()
                .gap(px(3.0))
                .pt_2()
                .border_t_1()
                .border_color(border);
            for ch in cplan.changes.iter().take(6) {
                let sign = if ch.assign { "+" } else { "−" };
                let tone = if ch.assign {
                    BadgeTone::Good
                } else {
                    BadgeTone::Muted
                };
                changes_list = changes_list.child(
                    div()
                        .h_flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(badge_pill(format!("{sign} Cat #{}", ch.cat_id), tone, cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(fg)
                                .truncate()
                                .child(ch.coach_name.clone()),
                        ),
                );
            }
            if cplan.changes.len() > 6 {
                changes_list = changes_list.child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(format!(
                            "+{} {}",
                            cplan.changes.len() - 6,
                            l(lang, "mais alterações", "more changes")
                        )),
                );
            }
            body = body.child(changes_list);
        }
    } else {
        body = body
            .child(div().h_flex().items_center().gap_2().child(scan_btn))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(l(
                        lang,
                        "Lê a equipa técnica atual do seu clube no FM27, fixa especialistas e distribui treinadores gerais pelas 9 categorias para reduzir a carga de trabalho.",
                        "Reads your club's live coaching staff from FM27, locks specialists, and balances general coaches across all 9 categories to lower workload.",
                    )),
            );
    }

    collapsible_card(
        "training-card-coaches",
        l(lang, "Distribuição de Treinadores", "Coach Assignments"),
        None,
        app.state.is_panel_collapsed("training-coaches"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("training-coaches");
            cx.notify();
        }),
        body,
        cx,
    )
    .into_any_element()
}

fn render_indiv_card(
    app: &ArchitectApp,
    plan: &OptimizedTrainingPlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let squad = &app.state.squad;
    let full_squad = app.training_ui.full_squad;
    let visible = visible_individual_recs(plan, full_squad);
    let visible_owned: Vec<IndividualTrainingRec> = visible.iter().map(|&r| r.clone()).collect();
    let squad_owned = squad.clone();

    let scope_xi_btn = Button::new("training-scope-xi")
        .xsmall()
        .toggle_style(!full_squad)
        .label("XI")
        .on_click(cx.listener(|this, _, _, cx| {
            this.training_ui.full_squad = false;
            cx.notify();
        }));
    let scope_all_btn = Button::new("training-scope-all")
        .xsmall()
        .toggle_style(full_squad)
        .label(l(lang, "Plantel completo", "Full squad"))
        .on_click(cx.listener(|this, _, _, cx| {
            this.training_ui.full_squad = true;
            cx.notify();
        }));
    let any_busy = app.training_ui.bridge_running || app.state.training_season_busy;
    let apply_indiv_btn = (!visible_owned.is_empty()).then(|| {
        fm_button(
            app,
            "training-apply-indiv",
            l(lang, "Aplicar Individual no FM", "Apply Individual in FM"),
            l(
                lang,
                "Aplica papel, foco adicional e intensidade nos jogadores visíveis no FM27.",
                "Applies role training, additional focus, and intensity for the visible players in FM27.",
            ),
            any_busy,
            move |this, cx| {
                spawn_apply_individual(this, visible_owned.clone(), squad_owned.clone(), cx);
            },
            cx,
        )
    });

    let empty_cta_btn = if visible.is_empty() {
        if squad.len() >= 11 {
            Some(
                Button::new("training-auto-xi")
                    .primary()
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
        } else {
            Some(
                Button::new("training-go-squad")
                    .outline()
                    .small()
                    .label(l(lang, "Ir para Plantel", "Go to Squad"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.section = NavSection::Team;
                        this.team_tab = TeamTab::Squad;
                        cx.notify();
                    })),
            )
        }
    } else {
        None
    };

    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;

    let mut indiv_body = div().v_flex().w_full().min_w_0().gap_2();

    let controls = div()
        .h_flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .pb_1()
        .child(
            div()
                .h_flex()
                .items_center()
                .gap_1()
                .child(scope_xi_btn)
                .child(scope_all_btn),
        )
        .when_some(apply_indiv_btn, |d, btn| d.child(btn));

    indiv_body = indiv_body.child(controls);

    if visible.is_empty() {
        indiv_body = indiv_body
            .child(
                div()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(l(
                        lang,
                        "Atribua jogadores ao XI (Plantel → Analisador → Auto XI) para recomendações individuais.",
                        "Assign players to the XI (Squad → Analyser → Auto XI) for individual recommendations.",
                    )),
            )
            .when_some(empty_cta_btn, |d, btn| {
                d.child(div().h_flex().gap_2().pt_1().child(btn))
            });
    } else {
        indiv_body = indiv_body.child(
            div()
                .h_flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .border_b_1()
                .border_color(border)
                .text_xs()
                .font_semibold()
                .text_color(muted_fg)
                .child(div().w(px(150.0)).flex_shrink_0().child(l(lang, "Jogador", "Player")))
                .child(div().w(px(44.0)).flex_shrink_0().child(l(lang, "Pos", "Pos")))
                .child(
                    div()
                        .w(px(180.0))
                        .flex_shrink_0()
                        .truncate()
                        .child(l(lang, "Papel IP / OOP", "IP / OOP Role")),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(160.0))
                        .truncate()
                        .child(l(lang, "Foco Adicional", "Additional Focus")),
                )
                .child(
                    div()
                        .w(px(90.0))
                        .flex_shrink_0()
                        .child(l(lang, "Intensidade", "Intensity")),
                ),
        );

        for rec in visible {
            let ip_lbl = role_by_id(rec.ip_role_id)
                .map(|r| role_name(r, lang))
                .unwrap_or_else(|| rec.ip_role_id.to_string());
            let oop_lbl = role_by_id(rec.oop_role_id)
                .map(|r| role_name(r, lang))
                .unwrap_or_else(|| rec.oop_role_id.to_string());

            let focus_lbl = lang.pick(rec.focus_pt, rec.focus_en);
            let (int_lbl, int_tone) = individual_intensity_badge(rec.intensity, lang);

            let mut focus_cell = div()
                .v_flex()
                .flex_1()
                .min_w(px(160.0))
                .gap(px(3.0))
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(fg)
                        .truncate()
                        .child(focus_lbl),
                );
            if !rec.weak_attrs.is_empty() {
                let mut chips = div().h_flex().flex_wrap().gap_1();
                for &(attr, val) in &rec.weak_attrs {
                    chips = chips.child(attr_chip(attr_name(attr, lang), val as f32, cx));
                }
                focus_cell = focus_cell.child(chips);
            }

            indiv_body = indiv_body.child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_2()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        div()
                            .v_flex()
                            .w(px(150.0))
                            .flex_shrink_0()
                            .min_w_0()
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(fg)
                                    .truncate()
                                    .child(rec.player_name.clone()),
                            )
                            .when(full_squad, |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(muted_fg)
                                        .child(if rec.is_starter {
                                            l(lang, "Titular", "Starter")
                                        } else {
                                            l(lang, "Suplente", "Rotation")
                                        }),
                                )
                            }),
                    )
                    .child(
                        div()
                            .w(px(44.0))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(muted_fg)
                            .truncate()
                            .child(rec.slot_code.clone()),
                    )
                    .child(
                        div()
                            .v_flex()
                            .w(px(180.0))
                            .flex_shrink_0()
                            .min_w_0()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(fg)
                                    .truncate()
                                    .child(format!("IP: {ip_lbl}")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .truncate()
                                    .child(format!("OOP: {oop_lbl}")),
                            ),
                    )
                    .child(focus_cell)
                    .child(
                        div()
                            .w(px(90.0))
                            .flex_shrink_0()
                            .h_flex()
                            .child(badge_pill(int_lbl, int_tone, cx)),
                    ),
            );
        }
    }

    collapsible_card(
        "training-card-indiv",
        l(
            lang,
            "Desenvolvimento individual do plantel",
            "Individual squad development",
        ),
        None,
        app.state.is_panel_collapsed("training-indiv"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("training-indiv");
            cx.notify();
        }),
        indiv_body,
        cx,
    )
    .into_any_element()
}

fn render_mentoring_card(
    app: &ArchitectApp,
    plan: &OptimizedTrainingPlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let any_busy = app.training_ui.bridge_running || app.state.training_season_busy;
    let apply_mentoring_btn = fm_button(
        app,
        "training-apply-mentoring",
        l(lang, "Aplicar Mentoria no FM", "Apply Mentoring in FM"),
        l(
            lang,
            "Substitui os grupos de mentoria ativos no FM27 pelos grupos recomendados.",
            "Replaces active mentoring groups in FM27 with the recommended groups.",
        ),
        any_busy,
        spawn_apply_mentoring,
        cx,
    );

    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;
    let muted_bg = cx.theme().muted;
    let warning = cx.theme().warning;

    let mut body = div().v_flex().w_full().min_w_0().gap_2().child(
        div()
            .h_flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(l(
                        lang,
                        "Grupos de 3 por setor (o FM27 exige exatamente 3; a app usa 1 mentor + 2 jovens), por Profissionalismo e Determinação; Controvérsia alta fica de fora.",
                        "Unit-based groups of 3 (FM27 requires exactly 3; the app uses 1 mentor + 2 mentees), scored by Professionalism and Determination; high Controversy is kept out.",
                    )),
            )
            .child(apply_mentoring_btn),
    );

    if plan.mentoring_groups.is_empty() {
        body = body.child(
            div()
                .text_xs()
                .text_color(muted_fg)
                .child(l(
                    lang,
                    "Sem grupos recomendados: precisa de pelo menos 1 mentor (≥ 25 anos, boa personalidade) e 2 jovens (≤ 22) no mesmo setor.",
                    "No groups recommended: requires at least 1 mentor (aged 25+, strong personality) and 2 youngsters (≤ 22) in the same unit.",
                )),
        );
    } else {
        for (idx, group) in plan.mentoring_groups.iter().enumerate() {
            let mut mentors_row = div().h_flex().flex_wrap().items_center().gap_1();
            let mut mentees_row = div().h_flex().flex_wrap().items_center().gap_1();
            for m in &group.members {
                if m.is_mentor {
                    let mut chip = div()
                        .h_flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py(px(2.0))
                        .rounded(px(RADIUS))
                        .border_1()
                        .border_color(border)
                        .bg(muted_bg)
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(fg)
                                .child(format!("{} ({})", m.player_name, m.age)),
                        );
                    if let Some(pro) = m.prof {
                        chip = chip.child(attr_chip(
                            l(lang, "PRO", "PRO"),
                            pro as f32,
                            cx,
                        ));
                    }
                    if let Some(det) = m.det {
                        chip = chip.child(attr_chip(
                            l(lang, "DET", "DET"),
                            det as f32,
                            cx,
                        ));
                    }
                    mentors_row = mentors_row.child(chip);
                } else {
                    mentees_row = mentees_row.child(badge_pill(
                        format!("{} ({})", m.player_name, m.age),
                        BadgeTone::Muted,
                        cx,
                    ));
                }
            }

            body = body.child(
                div()
                    .v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_1()
                    .py_2()
                    .when(idx > 0, |d| d.border_t_1().border_color(border))
                    .child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(fg)
                                    .child(group.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child(group.reason.clone()),
                            ),
                    )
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
                                    .text_color(muted_fg)
                                    .child(l(lang, "Mentores:", "Mentors:")),
                            )
                            .child(mentors_row),
                    )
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
                                    .text_color(muted_fg)
                                    .child(l(lang, "Jovens:", "Mentees:")),
                            )
                            .child(mentees_row),
                    ),
            );
        }
    }

    if !plan.unsafe_mentors.is_empty() {
        body = body.child(
            div()
                .p_2()
                .rounded(px(RADIUS))
                .border_1()
                .border_color(warning)
                .bg(with_alpha(warning, 0.14))
                .text_xs()
                .text_color(fg)
                .child(format!(
                    "{}: {}",
                    l(
                        lang,
                        "Veteranos excluídos por baixa Determinação, Profissionalismo ou Controvérsia alta",
                        "Veterans excluded for low Determination, low Professionalism or high Controversy",
                    ),
                    plan.unsafe_mentors.join(", ")
                )),
        );
    }

    collapsible_card(
        "training-card-mentoring",
        l(lang, "Grupos de mentoria", "Mentoring groups"),
        None,
        app.state.is_panel_collapsed("training-mentoring"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("training-mentoring");
            cx.notify();
        }),
        body,
        cx,
    )
    .into_any_element()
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
    let audit = audit_tactic(tactic, squad, fit_mode, lang);
    let plan = optimize_training(
        tactic,
        squad,
        &audit,
        app.training_ui.mode,
        fit_mode,
        app.training_ui.live_te_for(tactic),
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
mod tests {
    use super::{
        derive_season_end_date, next_editable_week, parse_season_month_end_ymd,
        step_template_for_mode, visible_individual_recs, TacticKey, TrainingViewState,
    };
    use crate::state::{AppState, NavSection};
    use crate::ArchitectApp;
    use gpui_kit::{AppContext, TestAppContext, WindowBounds, WindowOptions};
    use ta_backend::StateStore;
    use ta_core::data::TEMPLATES;
    use ta_core::engine::audit::audit_tactic;
    use ta_core::engine::hungarian::{auto_pick_xi, tactic_from_template};
    use ta_core::engine::parsers::parse_squad;
    use ta_core::planning::optimize_training;
    use ta_core::types::{
        BridgeCalendarDay, BridgeCalendarSlot, BridgeCoachAssignments, BridgeCoachCategory,
        BridgeCoachEntry, BridgeFmSchedule, BridgeSeasonFixture, BridgeSeasonScan,
        BridgeTrainingApplySummary, CoachAssignmentPlan, CoachCategoryChange, Lang, ScheduleMode,
        ScheduleTemplateSource, TrainingScheduleTemplate,
    };

    #[test]
    fn next_editable_week_skips_locked_prefix_and_caps_at_seven_days() {
        let mk_day = |date: &str, can_edit: bool| BridgeCalendarDay {
            date: date.into(),
            day_name: date.into(),
            is_match_day: false,
            slots: vec![BridgeCalendarSlot {
                slot_idx: 0,
                can_edit,
                session_id: 300,
                session_name: "Rest".into(),
                category_id: 3,
            }],
        };

        let days: Vec<BridgeCalendarDay> = (0..10)
            .map(|i| mk_day(&format!("2027-01-{:02}", i + 1), i >= 2))
            .collect();
        let slice = next_editable_week(&days);
        assert_eq!(slice.len(), 7);
        assert_eq!(slice[0].date, "2027-01-03");
        assert_eq!(slice[6].date, "2027-01-09");
        assert!(next_editable_week(&[]).is_empty());
    }

    #[test]
    fn live_te_only_drives_the_tactic_it_was_read_for() {
        let mut tactic = ta_core::types::Tactic::default();
        let ui = TrainingViewState {
            live_te: Some((TacticKey::of(&tactic), Default::default())),
            ..Default::default()
        };
        assert!(ui.live_te_for(&tactic).is_some());
        tactic.ti.insert("tempo".into(), 3);
        assert!(ui.live_te_for(&tactic).is_none());
    }

    #[test]
    fn visible_individual_recs_respects_xi_vs_full_squad_toggle() {
        let csv = include_str!("../../../../tests/fixtures/fmsave_players.csv");
        let squad = parse_squad(csv, Lang::En).players;
        let mut tactic = tactic_from_template(&TEMPLATES[0]);
        auto_pick_xi(&mut tactic, &squad, ta_core::types::FitMode::Pure);
        let audit = audit_tactic(&tactic, &squad, ta_core::types::FitMode::Pure, Lang::En);
        let plan = optimize_training(
            &tactic,
            &squad,
            &audit,
            ScheduleMode::OneMatch,
            ta_core::types::FitMode::Pure,
            None,
            Lang::En,
        );

        let xi = visible_individual_recs(&plan, false);
        let all = visible_individual_recs(&plan, true);
        assert_eq!(xi.len(), 11);
        assert!(xi.iter().all(|r| r.is_starter));
        assert_eq!(all.len(), squad.len());
    }

    #[test]
    fn season_month_end_and_cycle_helpers_behave_cleanly() {
        assert_eq!(
            parse_season_month_end_ymd("May 2027").as_deref(),
            Some("2027-05-31")
        );
        assert_eq!(
            parse_season_month_end_ymd("Fevereiro 2028").as_deref(),
            Some("2028-02-29")
        );
        assert_eq!(
            parse_season_month_end_ymd("Fevereiro 2027").as_deref(),
            Some("2027-02-28")
        );

        let scan = BridgeSeasonScan {
            current_date: "2026-07-10".into(),
            season_months: vec!["July 2026".into(), "May 2027".into()],
            fixtures: vec![BridgeSeasonFixture {
                date: "2027-06-05".into(),
                comp_id: 1,
                comp_name: "Cup Final".into(),
                is_friendly: false,
                home_team_id: 10,
                away_team_id: 20,
            }],
            is_complete: true,
        };
        assert_eq!(derive_season_end_date(&scan), "2027-06-05");

        let tpls = vec![
            TrainingScheduleTemplate {
                id: "fm:builtin:1".into(),
                name: "Builtin 1M".into(),
                category: "General".into(),
                source: ScheduleTemplateSource::FmBuiltin,
                fm_schedule: None,
                grid: None,
                recommended_mode: Some(ScheduleMode::OneMatch),
            },
            TrainingScheduleTemplate {
                id: "fm:custom:2".into(),
                name: "Custom 1M".into(),
                category: "Custom".into(),
                source: ScheduleTemplateSource::FmCustom,
                fm_schedule: None,
                grid: None,
                recommended_mode: Some(ScheduleMode::OneMatch),
            },
            TrainingScheduleTemplate {
                id: "preset:meta_1match".into(),
                name: "Meta 1 Match".into(),
                category: "App Meta".into(),
                source: ScheduleTemplateSource::AppPreset,
                fm_schedule: None,
                grid: Some([[300; 3]; 7]),
                recommended_mode: Some(ScheduleMode::OneMatch),
            },
        ];
        // Custom matching mode comes first in cycle order; stepping forward & back wraps cleanly.
        assert_eq!(
            step_template_for_mode(&tpls, "fm:custom:2", ScheduleMode::OneMatch, true).as_deref(),
            Some("fm:builtin:1")
        );
        assert_eq!(
            step_template_for_mode(&tpls, "fm:custom:2", ScheduleMode::OneMatch, false).as_deref(),
            Some("preset:meta_1match")
        );
    }

    #[gpui_kit::test]
    fn training_screen_renders_at_1000x680_all_modes_and_states(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let dir = std::env::temp_dir().join(format!("ta-app-training-{}", std::process::id()));
        let csv = include_str!("../../../../tests/fixtures/fmsave_players.csv");
        let squad = parse_squad(csv, Lang::En).players;

        for lang in [Lang::En, Lang::Pt] {
            let mut state = AppState::load_from(StateStore::new(dir.join("state.json")));
            state.lang = lang;
            state.squad = squad.clone();
            auto_pick_xi(&mut state.tactic, &state.squad, ta_core::types::FitMode::Pure);

            let (handle, app) = cx.update(|cx| {
                gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(gpui_kit::Bounds::centered(
                            None,
                            gpui_kit::size(gpui_kit::px(1000.0), gpui_kit::px(680.0)),
                            cx,
                        ))),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| cx.new(|cx| ArchitectApp::with_state(state, window, cx)),
                )
                .expect("open 1000x680 training window")
            });

            for (idx, mode) in [
                ScheduleMode::PreSeason,
                ScheduleMode::OneMatch,
                ScheduleMode::TwoMatches,
                ScheduleMode::NoMatch,
            ]
            .into_iter()
            .enumerate()
            {
                cx.update_window(handle, |_, window, cx| {
                    app.update(cx, |app, _| {
                        app.section = NavSection::Training;
                        app.training_ui.mode = mode;
                        app.training_ui.full_squad = idx % 2 == 1;
                        app.state.training_fm_schedules = vec![
                            BridgeFmSchedule {
                                uid: 901,
                                name: "Custom Gegenpress".into(),
                                category: "Custom".into(),
                                is_custom: true,
                                builtin_cat_id: 7,
                                match_variant: 1,
                                sub_variant: 0,
                                description: None,
                            },
                            BridgeFmSchedule {
                                uid: 101,
                                name: "Attacking (1 Match)".into(),
                                category: "Attacking".into(),
                                is_custom: false,
                                builtin_cat_id: 1,
                                match_variant: 1,
                                sub_variant: 0,
                                description: None,
                            },
                        ];
                        app.state.imported_schedules = vec![TrainingScheduleTemplate {
                            id: "json:imported-wk".into(),
                            name: "Imported JSON Week".into(),
                            category: "Imported".into(),
                            source: ScheduleTemplateSource::ImportedJson,
                            fm_schedule: None,
                            grid: Some([[300; 3]; 7]),
                            recommended_mode: Some(ScheduleMode::NoMatch),
                        }];
                        app.state.season_schedule_rules.clear_all_week_overrides();
                        if idx % 2 == 0 {
                            app.state
                                .season_schedule_rules
                                .set_week_override("2026-07-13".into(), "json:imported-wk".into());
                        }
                        app.state.training_season_scan = if idx % 2 == 0 {
                            Some(BridgeSeasonScan {
                                current_date: "2026-07-13".into(),
                                season_months: vec!["July 2026".into(), "August 2026".into()],
                                fixtures: vec![
                                    BridgeSeasonFixture {
                                        date: "2026-07-18".into(),
                                        comp_id: 1,
                                        comp_name: "Friendly".into(),
                                        is_friendly: true,
                                        home_team_id: 10,
                                        away_team_id: 20,
                                    },
                                    BridgeSeasonFixture {
                                        date: "2026-08-08".into(),
                                        comp_id: 2,
                                        comp_name: "Premier League".into(),
                                        is_friendly: false,
                                        home_team_id: 10,
                                        away_team_id: 30,
                                    },
                                ],
                                is_complete: idx == 0,
                            })
                        } else {
                            None
                        };
                        app.state.training_season_status = Some(
                            "Loaded 1 custom + 1 built-in FM schedules · 2 season fixtures".into(),
                        );
                        app.training_ui.last_result = Some(BridgeTrainingApplySummary {
                            section: "Training".into(),
                            applied: 5,
                            skipped: 1,
                            failed: if idx == 2 { 1 } else { 0 },
                            notes: vec![
                                "Rest: 5 applied".into(),
                                "Calendar: open Training › Calendar in FM27".into(),
                            ],
                        });
                        app.training_ui.live_coaches = Some(BridgeCoachAssignments {
                            coaches: vec![BridgeCoachEntry {
                                person_id: 1,
                                internal_id: 10,
                                name: "Coach Test".into(),
                                categories: vec![BridgeCoachCategory {
                                    cat_id: 0,
                                    can_assign: true,
                                    is_assigned: true,
                                    stars: 16,
                                }],
                            }],
                            workloads: vec![(0, 2)],
                            best_stars: vec![(0, 16)],
                        });
                        app.training_ui.coach_plan = Some(CoachAssignmentPlan {
                            changes: vec![CoachCategoryChange {
                                coach_internal_id: 10,
                                coach_name: "Coach Test".into(),
                                cat_id: 1,
                                assign: true,
                            }],
                            covered_categories: 9,
                            total_categories: 9,
                            notes: vec!["Covered categories: 9/9".into()],
                        });
                    });
                    window.draw(cx).clear(cx);
                })
                .unwrap_or_else(|e| panic!("{lang:?} {mode:?}: {e}"));
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn done_guard_sets_flag_on_early_error_and_panic() {
        use super::{Arc, AtomicBool, DoneGuard, Ordering};
        let done_err = Arc::new(AtomicBool::new(false));
        let res: Result<(), &str> = (|| {
            let _guard = DoneGuard(done_err.clone());
            Err("loader not active")?;
            Ok(())
        })();
        assert!(res.is_err());
        assert!(
            done_err.load(Ordering::Acquire),
            "DoneGuard must flag completion even when `?` returns Err early"
        );

        let done_panic = Arc::new(AtomicBool::new(false));
        let flag = done_panic.clone();
        let caught = std::panic::catch_unwind(move || {
            let _guard = DoneGuard(flag);
            panic!("simulated bridge panic");
        });
        assert!(caught.is_err());
        assert!(
            done_panic.load(Ordering::Acquire),
            "DoneGuard must flag completion even on unwind"
        );
    }
}
