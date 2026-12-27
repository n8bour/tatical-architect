use super::*;
use crate::types::{
    BridgeFmSchedule, BridgeSeasonFixture, OptimizedTrainingPlan, ScheduleMode, ScheduleTemplateSource, SeasonScheduleRules,
    SeasonWeekPlan,
    TrainingScheduleTemplate,
};
use std::collections::HashSet;


/// One week of Freedom78's season blueprint (FMPortugal, 44 `.fmf` schedules).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freedom78Week {
    /// `Preseason W3` or `Preseason W4`.
    Preseason(u8),
    /// `<phase> <theme 1..4> - <theme name> - <variant>`.
    Cycle {
        phase: &'static str,
        theme: u8,
        variant: &'static str,
    },
}

/// Pick the Freedom78 schedule for a week.
/// - Preseason: W3 with two or more friendlies, W4 otherwise. W1 and W2 are never picked. W2 is 16
///   conditioning and 5 recovery sessions (read live on 27.2.1); W1 is physical work only per its
///   author's guide (FM Scout). FM27's session impact bars show conditioning lowering happiness and
///   condition and raising injury risk (FMPortugal pre-season guide, 26 Dec 2026).
/// - Season phase:
///   - European-calendar leagues (opener in Jun–Oct, or unknown): Development (Jun–Nov),
///     Consolidation (Dec–Feb), Season Run-In (Mar–May).
///   - Calendar-year / Southern-Hemisphere leagues (opener in Jan–May or Nov–Dec, e.g. Brazil,
///     MLS, Scandinavia, J-League): Development (weeks 0–15), Consolidation (weeks 16–26),
///     Season Run-In (week 27+).
/// - Theme cycles 1→4 from the first competitive week, so rescans keep the same theme per week.
/// - Variant from the week's fixtures: none → No Match, one → Sat Match, two or more → Wed Sat Matches.
pub fn freedom78_week(
    week_days: i64,
    preseason: bool,
    first_comp_monday: Option<i64>,
    fixture_count: usize,
) -> Freedom78Week {
    if preseason {
        return Freedom78Week::Preseason(if fixture_count >= 2 { 3 } else { 4 });
    }
    let phase = match first_comp_monday.map(|d| days_to_ymd(d).1) {
        Some(m @ (1..=5 | 11..=12)) => {
            let _ = m;
            let weeks_in = (week_days - first_comp_monday.unwrap()).max(0) / 7;
            match weeks_in {
                0..16 => "Development",
                16..27 => "Consolidation",
                _ => "Season Run-In",
            }
        }
        _ => {
            let (_, month, _) = days_to_ymd(week_days);
            match month {
                12 | 1 | 2 => "Consolidation",
                3..=5 => "Season Run-In",
                _ => "Development",
            }
        }
    };
    let anchor = first_comp_monday.unwrap_or(week_days);
    let theme = ((week_days - anchor) / 7).rem_euclid(4) as u8 + 1;
    let variant = match fixture_count {
        0 => "No Match",
        1 => "Sat Match",
        _ => "Wed Sat Matches",
    };
    Freedom78Week::Cycle {
        phase,
        theme,
        variant,
    }
}

/// Lowercase, en/em dashes as `-`, single spaces: `.fmf` titles mix dash styles.
pub(super) fn normalize_schedule_name(name: &str) -> String {
    name.replace(['–', '—'], "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The loaded native FM template matching a Freedom78 week, by name.
pub fn find_freedom78_template(
    templates: &[TrainingScheduleTemplate],
    week: Freedom78Week,
) -> Option<&TrainingScheduleTemplate> {
    let matches = |name: &str| {
        let n = normalize_schedule_name(name);
        match week {
            Freedom78Week::Preseason(w) => n.starts_with(&format!("preseason w{w} ")),
            Freedom78Week::Cycle {
                phase,
                theme,
                variant,
            } => {
                n.starts_with(&format!("{} {theme} - ", phase.to_lowercase()))
                    && n.ends_with(&format!("- {}", variant.to_lowercase()))
            }
        }
    };
    templates
        .iter()
        .find(|t| t.fm_schedule.is_some() && matches(&t.name))
}

/// Return the 4 built-in App Meta weekly schedule templates derived from `plan`.
pub fn builtin_app_schedule_templates(plan: &OptimizedTrainingPlan) -> Vec<TrainingScheduleTemplate> {
    const SPECS: [(&str, &str, ScheduleMode); 4] = [
        ("preset:meta_preseason", "Meta Pre-Season", ScheduleMode::PreSeason),
        ("preset:meta_nomatch", "Meta No Match (Max Growth)", ScheduleMode::NoMatch),
        ("preset:meta_1match", "Meta 1 Match", ScheduleMode::OneMatch),
        ("preset:meta_2matches", "Meta 2 Matches", ScheduleMode::TwoMatches),
    ];

    SPECS
        .into_iter()
        .map(|(id, name, mode)| TrainingScheduleTemplate {
            id: id.to_string(),
            name: name.to_string(),
            category: "App Meta".to_string(),
            source: ScheduleTemplateSource::AppPreset,
            fm_schedule: None,
            grid: Some(build_week_grid(&plan.areas, plan.cohesion_needed, mode)),
            recommended_mode: Some(mode),
        })
        .collect()
}

/// Dedicated Youth Development weekly presets (EBFM / Cleon): attribute- and physical-growth heavy
/// with minimal tactical-familiarity overhead so youth squads prioritize Quickness/Ball Work.
pub fn builtin_youth_schedule_templates() -> Vec<TrainingScheduleTemplate> {
    let one_match: [[i32; 3]; 7] = [
        [303, 200, 300],
        [304, 203, 300],
        [201, 202, 300],
        [303, 200, 300],
        [203, 106, 300],
        [101, 300, 300],
        [301, 300, 300],
    ];
    let no_match: [[i32; 3]; 7] = [
        [304, 200, 302],
        [303, 203, 300],
        [201, 202, 302],
        [304, 200, 300],
        [303, 203, 300],
        [201, 202, 300],
        [300, 300, 300],
    ];
    vec![
        TrainingScheduleTemplate {
            id: "preset:youth_1match".to_string(),
            name: "Youth Dev 1 Match (Physical/Ball Work)".to_string(),
            category: "Youth Dev".to_string(),
            source: ScheduleTemplateSource::AppPreset,
            fm_schedule: None,
            grid: Some(one_match),
            recommended_mode: Some(ScheduleMode::OneMatch),
        },
        TrainingScheduleTemplate {
            id: "preset:youth_nomatch".to_string(),
            name: "Youth Dev No Match (Max Growth)".to_string(),
            category: "Youth Dev".to_string(),
            source: ScheduleTemplateSource::AppPreset,
            fm_schedule: None,
            grid: Some(no_match),
            recommended_mode: Some(ScheduleMode::NoMatch),
        },
    ]
}

/// Convert a live FM27 `BridgeFmSchedule` into a `TrainingScheduleTemplate` with inferred mode.
pub fn fm_schedule_to_template(s: &BridgeFmSchedule) -> TrainingScheduleTemplate {
    let id = if s.is_custom {
        format!("fm:custom:{}", s.uid)
    } else {
        format!("fm:builtin:{}", s.uid)
    };
    let source = if s.is_custom {
        ScheduleTemplateSource::FmCustom
    } else {
        ScheduleTemplateSource::FmBuiltin
    };

    let cat_low = s.category.to_lowercase();
    let name_low = s.name.to_lowercase();
    let desc_low = s.description.as_deref().unwrap_or("").to_lowercase();
    let has_any = |needles: &[&str]| {
        needles
            .iter()
            .any(|n| cat_low.contains(n) || name_low.contains(n) || desc_low.contains(n))
    };

    let recommended_mode = if has_any(&[
        "pre-season",
        "preseason",
        "pre season",
        "pré-época",
        "pre-epoca",
        "pre epoca",
    ]) {
        Some(ScheduleMode::PreSeason)
    } else if has_any(&["no match", "0 match", "sem jogo", "free week"]) {
        Some(ScheduleMode::NoMatch)
    } else if has_any(&[
        "2 match",
        "two match",
        "2 jogos",
        "wed sat",
        "wed & sat",
        "wed/sat",
        "midweek",
    ]) {
        Some(ScheduleMode::TwoMatches)
    } else if has_any(&["1 match", "one match", "1 jogo", "sat match", "sun match"]) {
        Some(ScheduleMode::OneMatch)
    } else {
        match s.match_variant {
            0 => Some(ScheduleMode::NoMatch),
            1 => Some(ScheduleMode::OneMatch),
            v if v >= 2 => Some(ScheduleMode::TwoMatches),
            _ => None,
        }
    };

    TrainingScheduleTemplate {
        id,
        name: s.name.clone(),
        category: s.category.clone(),
        source,
        fm_schedule: Some(s.clone()),
        grid: None,
        recommended_mode,
    }
}

pub(super) fn normalize_session_token(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.trim().chars() {
        let mapped = match ch {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            c if c.is_ascii_alphanumeric() => c.to_ascii_lowercase(),
            _ => ' ',
        };
        if mapped == ' ' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(mapped);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Resolve a JSON integer ID or English/Portuguese session name (with aliases) to an FM27 session ID.
pub fn resolve_session_id_by_name_or_id(v: &serde_json::Value) -> Result<i32, String> {
    if let Some(n) = v.as_i64() {
        let id = i32::try_from(n).map_err(|_| format!("training session id out of range: {n}"))?;
        // Legacy alias: FM27 rejects session id 109 on live calendars; map to 101 (Ball Progression).
        let id = if id == 109 { 101 } else { id };
        return training_session(id)
            .map(|s| s.id)
            .ok_or_else(|| format!("unknown training session id: {id}"));
    }
    let raw = v.as_str().ok_or_else(|| {
        format!("expected training session integer ID or string name, found {v}")
    })?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty training session name".to_string());
    }
    if let Ok(id) = trimmed.parse::<i32>() {
        let id = if id == 109 { 101 } else { id };
        return training_session(id)
            .map(|s| s.id)
            .ok_or_else(|| format!("unknown training session id: {id}"));
    }

    let norm = normalize_session_token(trimmed);
    for spec in TRAINING_SESSIONS {
        if normalize_session_token(spec.en) == norm || normalize_session_token(spec.pt) == norm {
            return Ok(spec.id);
        }
    }

    const ALIASES: &[(&str, i32)] = &[
        ("passing", 0),
        ("buildup", 1),
        ("chances", 2),
        ("ip shape", 3),
        ("in possession", 3),
        ("loe", 4),
        ("pressing", 5),
        ("trap", 6),
        ("oop shape", 7),
        ("out of possession", 7),
        ("match prep", 101),
        ("match preparation", 101),
        ("preparacao de jogo", 101),
        ("matchday", 101),
        ("match day", 101),
        ("individual", 200),
        ("individual dev", 200),
        ("attacking ball", 201),
        ("defensive ball", 202),
        ("possession ball", 203),
        ("off", 300),
        ("day off", 300),
        ("rest", 300),
        ("recover", 301),
        ("recovery", 301),
        ("light fitness", 302),
        ("fitness", 303),
        ("physical", 303),
        ("bonding", 400),
        ("coesao", 400),
        ("community", 401),
    ];

    for &(alias, id) in ALIASES {
        if norm == alias {
            return Ok(id);
        }
    }

    Err(format!("unknown training session: '{trimmed}'"))
}

pub(super) fn parse_recommended_mode_json(v: Option<&serde_json::Value>) -> Result<Option<ScheduleMode>, String> {
    let Some(val) = v else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    if let Ok(mode) = serde_json::from_value::<ScheduleMode>(val.clone()) {
        return Ok(Some(mode));
    }
    let s = val
        .as_str()
        .ok_or_else(|| format!("recommended_mode must be a string, found {val}"))?;
    match normalize_session_token(s).as_str() {
        "preseason" | "pre season" => Ok(Some(ScheduleMode::PreSeason)),
        "nomatch" | "no match" | "0 match" | "0 matches" => Ok(Some(ScheduleMode::NoMatch)),
        "onematch" | "one match" | "1 match" => Ok(Some(ScheduleMode::OneMatch)),
        "twomatches" | "two matches" | "2 matches" | "2 match" => Ok(Some(ScheduleMode::TwoMatches)),
        _ => Err(format!("unknown recommended_mode: '{s}'")),
    }
}

pub(super) fn slugify_template_name(name: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = true;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
    }
    if slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "schedule".to_string()
    } else {
        slug
    }
}

pub(super) fn parse_single_schedule_object(
    obj: &serde_json::Map<String, serde_json::Value>,
    used_ids: &mut HashSet<String>,
) -> Result<TrainingScheduleTemplate, String> {
    let name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "schedule object is missing a non-empty 'name' string".to_string())?
        .to_string();

    let category = obj
        .get("category")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Imported")
        .to_string();

    let recommended_mode = parse_recommended_mode_json(
        obj.get("recommended_mode")
            .or_else(|| obj.get("recommendedMode"))
            .or_else(|| obj.get("mode")),
    )?;

    let grid_val = obj
        .get("grid")
        .or_else(|| obj.get("days"))
        .or_else(|| obj.get("sessions"))
        .ok_or_else(|| format!("schedule '{name}' is missing 'grid' (or 'days'/'sessions')"))?;

    let day_arr = grid_val
        .as_array()
        .ok_or_else(|| format!("schedule '{name}': grid must be a 7-element array"))?;
    if day_arr.len() != 7 {
        return Err(format!(
            "schedule '{name}': expected 7 days in grid, found {}",
            day_arr.len()
        ));
    }

    let mut grid = [[300_i32; 3]; 7];
    for (d_idx, day_val) in day_arr.iter().enumerate() {
        let slots = if let Some(arr) = day_val.as_array() {
            arr
        } else if let Some(arr) = day_val.get("sessions").and_then(|v| v.as_array()) {
            arr
        } else {
            return Err(format!(
                "schedule '{name}' day {}: expected a 3-slot array",
                d_idx + 1
            ));
        };
        if slots.len() != 3 {
            return Err(format!(
                "schedule '{name}' day {}: expected 3 slots, found {}",
                d_idx + 1,
                slots.len()
            ));
        }
        for (s_idx, slot_val) in slots.iter().enumerate() {
            grid[d_idx][s_idx] = resolve_session_id_by_name_or_id(slot_val).map_err(|e| {
                format!("schedule '{name}' day {} slot {}: {e}", d_idx + 1, s_idx + 1)
            })?;
        }
    }

    let base_id = format!("json:{}", slugify_template_name(&name));
    let mut id = base_id.clone();
    let mut suffix = 2_usize;
    while !used_ids.insert(id.clone()) {
        id = format!("{base_id}-{suffix}");
        suffix += 1;
    }

    Ok(TrainingScheduleTemplate {
        id,
        name,
        category,
        source: ScheduleTemplateSource::ImportedJson,
        fm_schedule: None,
        grid: Some(grid),
        recommended_mode,
    })
}

/// Parse one or more weekly schedule templates from a JSON string (single object, array, or `{ "schedules": [...] }`).
pub fn parse_schedule_templates_json(json_str: &str) -> Result<Vec<TrainingScheduleTemplate>, String> {
    let root: serde_json::Value =
        serde_json::from_str(json_str).map_err(|e| format!("invalid JSON: {e}"))?;

    let items: Vec<&serde_json::Value> = match &root {
        serde_json::Value::Array(arr) => arr.iter().collect(),
        serde_json::Value::Object(map) => {
            let has_grid_key = map.contains_key("grid")
                || map.contains_key("days")
                || map.contains_key("sessions");
            if let Some(scheds) = map.get("schedules").filter(|_| !has_grid_key) {
                scheds
                    .as_array()
                    .ok_or_else(|| "'schedules' field must be a JSON array".to_string())?
                    .iter()
                    .collect()
            } else {
                vec![&root]
            }
        }
        _ => {
            return Err(
                "expected a schedule JSON object, array, or { \"schedules\": [...] } wrapper"
                    .to_string(),
            );
        }
    };

    if items.is_empty() {
        return Err("JSON contains no schedule templates".to_string());
    }

    let mut used_ids = HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("schedule entry #{}: expected a JSON object", idx + 1))?;
        out.push(parse_single_schedule_object(obj, &mut used_ids)?);
    }
    Ok(out)
}

/// Export templates that have a 7×3 weekly grid as pretty JSON `{ "schedules": [...] }`.
pub fn export_schedule_templates_json(
    templates: &[TrainingScheduleTemplate],
) -> Result<String, String> {
    let schedules: Vec<serde_json::Value> = templates
        .iter()
        .filter_map(|tpl| {
            let grid = tpl.grid?;
            Some(serde_json::json!({
                "name": tpl.name,
                "category": tpl.category,
                "recommended_mode": tpl.recommended_mode,
                "grid": grid,
            }))
        })
        .collect();

    if schedules.is_empty() {
        return Err("no templates with a weekly grid to export".to_string());
    }

    serde_json::to_string_pretty(&serde_json::json!({ "schedules": schedules }))
        .map_err(|e| format!("failed to serialize schedule JSON: {e}"))
}

pub(super) fn format_fixture_label(date: &str, f: &BridgeSeasonFixture) -> String {
    const WD: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const MON: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let comp = if f.comp_name.trim().is_empty() {
        if f.is_friendly {
            "Friendly"
        } else {
            "Match"
        }
    } else {
        f.comp_name.trim()
    };
    if let Some((y, m, d)) = parse_ymd(date) {
        let wd = WD[weekday_mon0(y, m, d)];
        let mon = MON[(m as usize).saturating_sub(1).min(11)];
        format!("{wd} {d} {mon} · {comp}")
    } else {
        format!("{date} · {comp}")
    }
}

/// Plan weekly training templates across a season (`start_date..=end_date`, capped at 52 weeks)
/// from live fixtures and user `SeasonScheduleRules`.
pub fn plan_season_schedules(
    start_date: &str,
    end_date: &str,
    fixtures: &[BridgeSeasonFixture],
    rules: &SeasonScheduleRules,
    templates: &[TrainingScheduleTemplate],
) -> Vec<SeasonWeekPlan> {
    let parsed_fixtures: Vec<(i64, &BridgeSeasonFixture)> = fixtures
        .iter()
        .filter_map(|f| parse_ymd(&f.date).map(|(y, m, d)| (ymd_to_days(y, m, d), f)))
        .collect();

    let start_days = parse_ymd(start_date)
        .map(|(y, m, d)| ymd_to_days(y, m, d))
        .or_else(|| parsed_fixtures.iter().map(|&(d, _)| d).min());
    let Some(start_days) = start_days else {
        return Vec::new();
    };
    let start_mon_days = start_days - weekday_mon0_from_days(start_days) as i64;

    let latest_fix_days = parsed_fixtures.iter().map(|&(d, _)| d).max();
    let end_opt = parse_ymd(end_date).map(|(y, m, d)| ymd_to_days(y, m, d));
    let raw_end_days = match (end_opt, latest_fix_days) {
        (Some(e), Some(f)) => e.max(f),
        (Some(e), None) => e,
        (None, Some(f)) => f,
        (None, None) => return Vec::new(),
    };
    let end_mon_days = raw_end_days - weekday_mon0_from_days(raw_end_days) as i64;
    if end_mon_days < start_mon_days {
        return Vec::new();
    }

    let first_comp_days = parsed_fixtures
        .iter()
        .filter(|&&(_, f)| !f.is_friendly)
        .map(|&(d, _)| d)
        .min();
    let first_comp_monday = first_comp_days.map(|d| d - weekday_mon0_from_days(d) as i64);

    let mut weeks = Vec::new();
    let mut w_days = start_mon_days;
    while w_days <= end_mon_days && weeks.len() < 52 {
        let w_end_days = w_days + 6;
        let (sy, sm, sd) = days_to_ymd(w_days);
        let (ey, em, ed) = days_to_ymd(w_end_days);
        let week_start = format_ymd(sy, sm, sd);
        let week_end = format_ymd(ey, em, ed);

        let mut week_fixtures: Vec<(i64, &BridgeSeasonFixture)> = parsed_fixtures
            .iter()
            .copied()
            .filter(|&(d, _)| d >= w_days && d <= w_end_days)
            .collect();
        week_fixtures.sort_by_key(|&(d, _)| d);

        let all_friendly = !week_fixtures.is_empty() && week_fixtures.iter().all(|(_, f)| f.is_friendly);
        let is_preseason = match first_comp_days {
            Some(first_comp) => {
                w_end_days < first_comp || (all_friendly && w_days < first_comp)
            }
            None => all_friendly,
        };

        let mode = if is_preseason {
            ScheduleMode::PreSeason
        } else {
            match week_fixtures.len() {
                0 => ScheduleMode::NoMatch,
                1 => ScheduleMode::OneMatch,
                _ => ScheduleMode::TwoMatches,
            }
        };

        let override_tpl = rules
            .override_for_week(&week_start)
            .and_then(|oid| templates.iter().find(|t| t.id == oid));
        let blueprint_tpl = rules
            .freedom78_blueprint
            .then(|| {
                let week = freedom78_week(
                    w_days,
                    is_preseason,
                    first_comp_monday,
                    week_fixtures.len(),
                );
                find_freedom78_template(templates, week)
            })
            .flatten();
        let (chosen, is_overridden) = match override_tpl.or(blueprint_tpl) {
            Some(tpl) => (Some(tpl), override_tpl.is_some()),
            None => {
                let target_id = rules.get(mode);
                let found = templates
                    .iter()
                    .find(|t| t.id == target_id)
                    .or_else(|| templates.iter().find(|t| t.recommended_mode == Some(mode)))
                    .or_else(|| templates.first());
                (found, false)
            }
        };

        let (template_id, template_name, uses_native_fm_schedule) = match chosen {
            Some(tpl) => (
                tpl.id.clone(),
                tpl.name.clone(),
                tpl.fm_schedule.is_some(),
            ),
            None => {
                let target_id = rules.get(mode);
                (target_id.to_string(), target_id.to_string(), false)
            }
        };

        let match_dates = week_fixtures
            .iter()
            .map(|(_, f)| f.date.clone())
            .collect();
        let match_labels = week_fixtures
            .iter()
            .map(|(_, f)| format_fixture_label(&f.date, f))
            .collect();

        weeks.push(SeasonWeekPlan {
            week_start,
            week_end,
            mode,
            match_dates,
            match_labels,
            template_id,
            template_name,
            uses_native_fm_schedule,
            is_overridden,
        });

        w_days += 7;
    }

    weeks
}

