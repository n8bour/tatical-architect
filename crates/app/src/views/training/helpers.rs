
use crate::widgets::common::{
    truncate_graphemes,
    BadgeTone,
};

use std::collections::HashMap;
use ta_core::data::{l, pt_terms, training_area};
use ta_core::planning::training::additional_focus;
use ta_core::types::{
    BridgeCalendarDay, BridgeSeasonScan, IndividualTrainingRec, Lang, LivePlayerTraining,
    OptimizedTrainingPlan,
    ScheduleMode, ScheduleTemplateSource, SeasonScheduleRules,
    TrainingIntensity, TrainingScheduleTemplate,
};


pub(super) fn area_display(key: &str, lang: Lang) -> String {
    let raw = training_area(key).map(|a| a.name).unwrap_or(key);
    match lang {
        Lang::Pt => pt_terms(raw),
        Lang::En => raw.to_string(),
    }
}

pub(super) fn mode_label(mode: ScheduleMode, lang: Lang) -> &'static str {
    match mode {
        ScheduleMode::PreSeason => l(lang, "Pré-Época", "Pre-Season"),
        ScheduleMode::OneMatch => l(lang, "1 Jogo", "1 Match"),
        ScheduleMode::TwoMatches => l(lang, "2 Jogos", "2 Matches"),
        ScheduleMode::NoMatch => l(lang, "Sem Jogo", "No Match"),
    }
}

pub(super) fn week_type_label(mode: ScheduleMode, lang: Lang) -> &'static str {
    match mode {
        ScheduleMode::PreSeason => l(lang, "Pré-Época", "Pre-Season"),
        ScheduleMode::NoMatch => l(lang, "Sem Jogo", "No Match"),
        ScheduleMode::OneMatch => l(lang, "1 Jogo", "1 Match"),
        ScheduleMode::TwoMatches => l(lang, "2+ Jogos", "2+ Matches"),
    }
}

pub(super) fn week_mode_short_badge(mode: ScheduleMode, lang: Lang) -> (&'static str, BadgeTone) {
    match mode {
        ScheduleMode::PreSeason => (l(lang, "Pré-É", "Pre-S"), BadgeTone::Info),
        ScheduleMode::NoMatch => (l(lang, "0J", "0M"), BadgeTone::Muted),
        ScheduleMode::OneMatch => (l(lang, "1J", "1M"), BadgeTone::Good),
        ScheduleMode::TwoMatches => (l(lang, "2J+", "2M+"), BadgeTone::Warn),
    }
}

pub(super) fn truncate_label(s: &str, max_graphemes: usize) -> String {
    let cut = truncate_graphemes(s, max_graphemes);
    if cut.len() < s.len() {
        format!("{cut}…")
    } else {
        cut
    }
}

pub(super) fn source_badge(source: ScheduleTemplateSource, lang: Lang) -> (&'static str, BadgeTone) {
    match source {
        ScheduleTemplateSource::FmCustom => (l(lang, "FM Pers.", "FM Custom"), BadgeTone::Good),
        ScheduleTemplateSource::FmBuiltin => (l(lang, "FM Pred.", "FM Built-in"), BadgeTone::Info),
        ScheduleTemplateSource::ImportedJson => ("JSON", BadgeTone::Warn),
        ScheduleTemplateSource::AppPreset => ("App Meta", BadgeTone::Muted),
    }
}

pub(super) fn scope_badge(tpl: &TrainingScheduleTemplate, lang: Lang) -> (&'static str, BadgeTone) {
    if tpl.fm_schedule.is_some() {
        (l(lang, "Época Completa", "Full Season"), BadgeTone::Good)
    } else {
        (
            l(lang, "Janela Calendário", "Calendar Window"),
            BadgeTone::Muted,
        )
    }
}

pub(super) fn parse_season_month_end_ymd(label: &str) -> Option<String> {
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

pub(super) fn derive_season_end_date(scan: &BridgeSeasonScan) -> String {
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

pub(super) fn resolve_template_for_mode<'a>(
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

pub(super) fn cycle_ordered_templates(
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

pub(super) fn step_template_for_mode(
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

pub(super) fn day_short_label(day_idx: usize, lang: Lang) -> &'static str {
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

pub(super) fn rest_tier_label(tier: i32, lang: Lang) -> &'static str {
    match tier {
        0 => l(lang, "Muito Baixa", "Very Low"),
        1 => l(lang, "Baixa", "Low"),
        2 => l(lang, "Média", "Moderate"),
        3 => l(lang, "Boa", "Good"),
        _ => l(lang, "Máxima", "Peak"),
    }
}

pub(super) fn rest_intensity_badge(intensity_id: i32, lang: Lang) -> (&'static str, BadgeTone) {
    match intensity_id {
        0 => (l(lang, "Sem campo/ginásio", "No pitch/gym"), BadgeTone::Crit),
        1 => (l(lang, "Meia", "Half"), BadgeTone::Warn),
        2 => (l(lang, "Normal", "Normal"), BadgeTone::Info),
        3 => (l(lang, "Dupla", "Double"), BadgeTone::Good),
        _ => (l(lang, "Normal", "Normal"), BadgeTone::Info),
    }
}

pub(super) fn individual_intensity_badge(intensity: TrainingIntensity, lang: Lang) -> (&'static str, BadgeTone) {
    match intensity {
        TrainingIntensity::Double => (l(lang, "Dupla", "Double"), BadgeTone::Good),
        TrainingIntensity::Half => (l(lang, "Meia", "Half"), BadgeTone::Warn),
        TrainingIntensity::Automatic => (l(lang, "Automática", "Automatic"), BadgeTone::Muted),
        TrainingIntensity::Normal => (l(lang, "Normal", "Normal"), BadgeTone::Muted),
        TrainingIntensity::NoPitchOrGym => (l(lang, "Sem campo", "No pitch"), BadgeTone::Muted),
    }
}

pub(super) fn next_editable_week(days: &[BridgeCalendarDay]) -> &[BridgeCalendarDay] {
    let start = days
        .iter()
        .position(|d| d.slots.iter().any(|s| s.can_edit))
        .unwrap_or(0);
    let end = (start + 7).min(days.len());
    &days[start..end]
}

/// Whether FM holds another focus or out-of-possession role than the recommended one.
fn is_outdated(rec: &IndividualTrainingRec, live: &LivePlayerTraining) -> bool {
    // Goalkeepers' out-of-possession roles are never written.
    let oop_differs = rec.slot_code != "GK" && live.oop_id.is_some_and(|id| id != rec.oop_training_id);
    live.focus_id != rec.focus_id || oop_differs
}

/// The recommendations the individual card shows and applies.
pub(super) struct IndividualScope<'a> {
    pub visible: Vec<&'a IndividualTrainingRec>,
    /// Players in scope whose training in FM is outdated.
    pub to_change: usize,
    /// Players in scope whose training in FM is unknown.
    pub unread: usize,
    /// No recommendation in scope at all, before the changes filter.
    pub is_empty: bool,
}

/// XI or full squad, optionally only the players whose training in FM is outdated.
pub(super) fn individual_scope<'a>(
    plan: &'a OptimizedTrainingPlan,
    full_squad: bool,
    changes_only: bool,
    live_training: &HashMap<String, LivePlayerTraining>,
) -> IndividualScope<'a> {
    let mut visible: Vec<_> = plan
        .individual
        .iter()
        .filter(|r| full_squad || r.is_starter)
        .collect();
    let is_empty = visible.is_empty();
    let unread = visible
        .iter()
        .filter(|r| !live_training.contains_key(&r.player_id))
        .count();
    let outdated = |r: &&IndividualTrainingRec| {
        live_training.get(&r.player_id).is_some_and(|live| is_outdated(r, live))
    };
    let to_change = visible.iter().filter(|r| outdated(r)).count();
    if changes_only {
        visible.retain(outdated);
    }
    IndividualScope { visible, to_change, unread, is_empty }
}

/// Message shown when the changes filter leaves no player.
pub(super) fn no_changes_text(unread: usize, lang: Lang) -> String {
    match (unread, lang) {
        (0, Lang::Pt) => "O treino de todos no FM já segue a recomendação.".into(),
        (0, Lang::En) => "Everyone's training in FM already follows the recommendation.".into(),
        (n, Lang::Pt) => format!("Sem mudanças nos jogadores lidos; {n} por ler no FM."),
        (n, Lang::En) => format!("No changes among the players read; {n} not read from FM."),
    }
}

/// `current → recommended` when outdated, `✓` when followed, the plain name when unknown.
pub(super) fn focus_label(
    rec: &IndividualTrainingRec,
    live_training: &HashMap<String, LivePlayerTraining>,
    lang: Lang,
) -> String {
    let name = lang.pick(rec.focus_pt, rec.focus_en);
    match live_training.get(&rec.player_id).map(|live| live.focus_id) {
        None => name.to_string(),
        Some(current) if current == rec.focus_id => format!("✓ {name}"),
        Some(current) => {
            let current = additional_focus(current).map_or("?", |f| lang.pick(f.pt, f.en));
            format!("{current} → {name}")
        }
    }
}


/// When a rule is still on its untouched default App Meta preset, promote it to the best matching
/// native FM27 schedule (custom schedule matching the mode first, then preferred built-in UID, then
/// any native FM schedule matching the mode) so one-click "Apply All Season in FM" covers the full season.
pub(super) fn promote_default_rules_to_fm_schedules(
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


pub(super) fn parse_progress_fraction(msg: &str) -> f32 {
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

