use super::*;
use crate::data::l;
use crate::types::{
    BridgeCalendarDay, BridgeCoachAssignments, BridgeSeasonScan, CalendarSlotEdit,
    CoachAssignmentPlan, CoachCategoryChange, Lang, OptimizedTrainingPlan, ScheduleMode,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Adapt an `OptimizedTrainingPlan` to a live 7-day FM27 calendar slice, emitting edits
/// only for editable slots whose current session differs from the recommended session.
pub fn build_calendar_week_edits(
    days: &[BridgeCalendarDay],
    plan: &OptimizedTrainingPlan,
) -> Vec<CalendarSlotEdit> {
    let mut edits = Vec::new();
    let bond = if plan.cohesion_needed { 400 } else { 300 };
    let mut normal_day_idx = 0_usize;

    for (i, day) in days.iter().enumerate() {
        if day.is_match_day {
            continue;
        }
        let prev_is_match = i > 0 && days[i - 1].is_match_day;
        let next_is_match = i + 1 < days.len() && days[i + 1].is_match_day;

        let target: [i32; 3] = if prev_is_match {
            [301, 300, 300]
        } else if next_is_match {
            [101, 106, 300]
        } else {
            let t0 = top_tactical_session(&plan.areas, normal_day_idx);
            let dev = match normal_day_idx % 4 {
                0 => 200,
                1 => 203,
                2 => 201,
                _ => 202,
            };
            let extra = match (plan.mode, normal_day_idx) {
                // Two Conditioning sessions a week, as in `build_week_grid`.
                (ScheduleMode::PreSeason, 0 | 2) => 303,
                (ScheduleMode::PreSeason, 1 | 3) => bond,
                (ScheduleMode::PreSeason, _) => 300,
                (ScheduleMode::NoMatch, i) if i % 2 == 0 => 302,
                (_, i) if i % 2 == 0 => bond,
                _ => 300,
            };
            normal_day_idx += 1;
            [t0, dev, extra]
        };

        push_day_slot_edits(day, target, &mut edits);
    }

    edits
}

/// Map a 7-day (Mon..Sun) schedule template grid onto live `BridgeCalendarDay`s by weekday,
/// skipping match days and non-editable slots while preserving post-match Recovery `[301, 300, 300]`.
pub fn build_calendar_grid_edits(
    days: &[BridgeCalendarDay],
    grid: &[[i32; 3]; 7],
) -> Vec<CalendarSlotEdit> {
    let mut edits = Vec::new();
    for (i, day) in days.iter().enumerate() {
        if day.is_match_day {
            continue;
        }
        let prev_is_match = i > 0 && days[i - 1].is_match_day;
        let target = if prev_is_match {
            [301, 300, 300]
        } else {
            let wd = parse_ymd(&day.date)
                .map(|(y, m, d)| weekday_mon0(y, m, d))
                .unwrap_or(i % 7);
            grid[wd]
        };
        push_day_slot_edits(day, target, &mut edits);
    }
    edits
}

/// Optimize FM27 coaching assignments to cover all available categories while balancing
/// coach workloads (specialists locked to their 1-2 assignable categories, generalists
/// spread evenly across open categories) and returning a minimal toggle diff.
pub fn optimize_coach_assignments(
    live: &BridgeCoachAssignments,
    lang: Lang,
) -> CoachAssignmentPlan {
    let mut all_cats = BTreeSet::new();
    for coach in &live.coaches {
        for cat in &coach.categories {
            all_cats.insert(cat.cat_id);
        }
    }
    for &(cat_id, _) in live.best_stars.iter().chain(live.workloads.iter()) {
        all_cats.insert(cat_id);
    }

    let total_categories = all_cats.len();
    if live.coaches.is_empty() || total_categories == 0 {
        return CoachAssignmentPlan {
            changes: Vec::new(),
            covered_categories: 0,
            total_categories,
            notes: vec![l(
                lang,
                "Sem treinadores ou categorias disponíveis para optimizar.",
                "No coaches or categories available to optimize.",
            )
            .to_string()],
        };
    }

    // Desired assignment state: (coach_idx, cat_id) -> bool.
    let mut desired: HashMap<(usize, i32), bool> = HashMap::new();
    let mut load: Vec<usize> = vec![0; live.coaches.len()];
    let mut cat_coverage: BTreeMap<i32, usize> = all_cats.iter().map(|&c| (c, 0)).collect();
    let mut assignable_coaches: BTreeMap<i32, Vec<(usize, i32)>> = BTreeMap::new();
    let mut is_specialist: Vec<bool> = vec![false; live.coaches.len()];
    let mut specialist_count = 0_usize;

    for (ci, coach) in live.coaches.iter().enumerate() {
        let assignable: Vec<&crate::types::BridgeCoachCategory> =
            coach.categories.iter().filter(|c| c.can_assign).collect();
        for &cat in &assignable {
            assignable_coaches
                .entry(cat.cat_id)
                .or_default()
                .push((ci, cat.stars));
        }
        if (1..=2).contains(&assignable.len()) {
            is_specialist[ci] = true;
            specialist_count += 1;
            for &cat in &assignable {
                if desired.insert((ci, cat.cat_id), true).is_none() {
                    load[ci] += 1;
                    *cat_coverage.entry(cat.cat_id).or_insert(0) += 1;
                }
            }
        }
    }

    // Cover every remaining open category with the least-loaded, highest-rated eligible coach.
    let mut open_cats: Vec<i32> = cat_coverage
        .iter()
        .filter_map(|(&cat_id, &cnt)| {
            (cnt == 0 && assignable_coaches.contains_key(&cat_id)).then_some(cat_id)
        })
        .collect();
    open_cats.sort_by_key(|cat_id| {
        (
            assignable_coaches
                .get(cat_id)
                .map(|v| v.len())
                .unwrap_or(usize::MAX),
            *cat_id,
        )
    });

    for cat_id in open_cats {
        let Some(candidates) = assignable_coaches.get(&cat_id) else {
            continue;
        };
        let best_ci = candidates
            .iter()
            .filter(|&&(ci, _)| !desired.get(&(ci, cat_id)).copied().unwrap_or(false))
            .min_by_key(|&&(ci, stars)| (load[ci], std::cmp::Reverse(stars), ci))
            .map(|&(ci, _)| ci);

        if let Some(ci) = best_ci {
            desired.insert((ci, cat_id), true);
            load[ci] += 1;
            *cat_coverage.entry(cat_id).or_insert(0) += 1;
        }
    }

    // Any remaining idle general coach (load == 0) gets 1 high-star category with lowest coverage.
    for (ci, coach) in live.coaches.iter().enumerate() {
        if is_specialist[ci] || load[ci] > 0 {
            continue;
        }
        let best_cat = coach
            .categories
            .iter()
            .filter(|c| c.can_assign && !desired.get(&(ci, c.cat_id)).copied().unwrap_or(false))
            .min_by_key(|c| {
                (
                    cat_coverage.get(&c.cat_id).copied().unwrap_or(0),
                    std::cmp::Reverse(c.stars),
                    c.cat_id,
                )
            })
            .map(|c| c.cat_id);
        if let Some(cat_id) = best_cat {
            desired.insert((ci, cat_id), true);
            load[ci] += 1;
            *cat_coverage.entry(cat_id).or_insert(0) += 1;
        }
    }

    let mut changes = Vec::new();
    for (ci, coach) in live.coaches.iter().enumerate() {
        let mut cats: Vec<&crate::types::BridgeCoachCategory> = coach.categories.iter().collect();
        cats.sort_by_key(|c| c.cat_id);
        for cat in cats {
            let want = desired.get(&(ci, cat.cat_id)).copied().unwrap_or(false);
            if !cat.can_assign {
                continue;
            }
            if cat.is_assigned != want {
                changes.push(CoachCategoryChange {
                    coach_internal_id: coach.internal_id,
                    coach_name: coach.name.clone(),
                    cat_id: cat.cat_id,
                    assign: want,
                });
            }
        }
    }

    let covered_categories = cat_coverage.values().filter(|&&n| n > 0).count();
    let max_load = load.iter().copied().max().unwrap_or(0);
    let notes = vec![
        format!(
            "{}: {covered_categories}/{total_categories}",
            l(lang, "Categorias cobertas", "Covered categories")
        ),
        format!(
            "{}: {specialist_count} · {}: {max_load}",
            l(lang, "Especialistas fixos", "Locked specialists"),
            l(lang, "Carga máxima por treinador", "Max categories per coach")
        ),
        format!(
            "{}: {}",
            l(lang, "Alterações propostas", "Proposed changes"),
            changes.len()
        ),
    ];

    CoachAssignmentPlan {
        changes,
        covered_categories,
        total_categories,
        notes,
    }
}

/// Friendly days to arrange by hand in FM, after FMGHub Friendly Planner's rules (FMPortugal):
/// spread `count` friendlies (1–8) from a few training days after `today` up to the first
/// competitive match (or six weeks), at least `min_gap` days (2–10) apart and from existing
/// friendlies, never on or next to a competitive match day, preferring Saturday, then Sunday and
/// Wednesday. Returns the chosen days and how many did not fit.
pub fn suggest_friendly_days(
    scan: &BridgeSeasonScan,
    count: usize,
    min_gap: i64,
) -> (Vec<String>, usize) {
    const LEAD_DAYS: i64 = 3;
    const WINDOW_DAYS: i64 = 42;
    let (count, min_gap) = (count.clamp(1, 8), min_gap.clamp(2, 10));
    let day_of = |s: &str| parse_ymd(s).map(|(y, m, d)| ymd_to_days(y, m, d));
    let Some(today) = day_of(&scan.current_date) else {
        return (Vec::new(), count);
    };
    let days = |friendly: bool| -> Vec<i64> {
        scan.fixtures
            .iter()
            .filter(|f| f.is_friendly == friendly)
            .filter_map(|f| day_of(&f.date))
            .collect()
    };
    let (competitive, taken) = (days(false), days(true));
    let start = today + LEAD_DAYS;
    let end = competitive
        .iter()
        .copied()
        .filter(|&d| d >= today)
        .min()
        .unwrap_or(today + WINDOW_DAYS)
        .min(today + WINDOW_DAYS);
    if end <= start + 1 {
        return (Vec::new(), count);
    }
    let mut chosen = spread_friendlies(start, end, count, min_gap, &competitive, taken);
    chosen.sort_unstable();
    let missing = count - chosen.len();
    let dates = chosen
        .into_iter()
        .map(|d| {
            let (y, m, dd) = days_to_ymd(d);
            format_ymd(y, m, dd)
        })
        .collect();
    (dates, missing)
}

/// Pick up to `count` days in `start..end`, at least `min_gap` from each other and from `taken`,
/// one per equal-width bucket (Saturday first), then any free day left in the window. A day is
/// only accepted if the friendlies still to place can fit after it.
pub(super) fn spread_friendlies(
    start: i64,
    end: i64,
    count: usize,
    min_gap: i64,
    competitive: &[i64],
    mut taken: Vec<i64>,
) -> Vec<i64> {
    let free = |d: i64, taken: &[i64]| {
        competitive.iter().all(|&c| (d - c).abs() > 1)
            && taken.iter().all(|&t| (d - t).abs() >= min_gap)
    };
    let preference = |d: i64| match weekday_mon0_from_days(d) {
        5 => 0,
        6 => 1,
        2 => 2,
        _ => 3,
    };
    // Earliest-first packing is optimal: how many more days (up to `limit`) fit around `taken`.
    let pack = |taken: &[i64], limit: usize| {
        let mut taken = taken.to_vec();
        let mut n = 0;
        while n < limit {
            let Some(d) = (start..end).find(|&d| free(d, &taken)) else {
                break;
            };
            taken.push(d);
            n += 1;
        }
        n
    };
    let fits = |taken: &[i64], remaining: usize| pack(taken, remaining) == remaining;
    // Requesting more than the window holds places as many as fit instead of none.
    let count = count.min(pack(&taken, count));
    let best = |lo: i64, hi: i64, taken: &[i64], remaining: usize| {
        (lo..hi)
            .filter(|&d| free(d, taken))
            .filter(|&d| fits(&[taken, &[d]].concat(), remaining))
            .min_by_key(|&d| (preference(d), d))
    };
    let (span, n) = (end - start, count as i64);
    let mut chosen = Vec::new();
    for i in 0..n {
        let (lo, hi) = (start + span * i / n, start + span * (i + 1) / n);
        let remaining = count - chosen.len() - 1;
        if let Some(d) = best(lo, hi.max(lo + 1), &taken, remaining) {
            taken.push(d);
            chosen.push(d);
        }
    }
    while chosen.len() < count {
        let Some(d) = best(start, end, &taken, count - chosen.len() - 1) else {
            break;
        };
        taken.push(d);
        chosen.push(d);
    }
    chosen
}

/// Convert a Gregorian date `(year, month, day)` to days since `1970-01-01`.
pub fn ymd_to_days(y: i32, m: u32, d: u32) -> i64 {
    let y = y as i64 - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = m as i64;
    let d = d as i64;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Convert days since `1970-01-01` back to Gregorian `(year, month, day)`.
pub fn days_to_ymd(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    (y as i32, m as u32, d as u32)
}

pub(super) fn is_leap_year(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

pub(super) fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(y) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Parse an ISO `"YYYY-MM-DD"` date string into `(year, month, day)`.
pub fn parse_ymd(s: &str) -> Option<(i32, u32, u32)> {
    let mut parts = s.trim().split('-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) {
        return None;
    }
    let dim = days_in_month(y, m);
    if d == 0 || d > dim {
        return None;
    }
    Some((y, m, d))
}

pub(super) fn weekday_mon0_from_days(days: i64) -> usize {
    // 1970-01-01 was a Thursday (index 3 in Mon=0..Sun=6).
    (days + 3).rem_euclid(7) as usize
}

/// Return weekday index (`Mon = 0 .. Sun = 6`) for a Gregorian `(year, month, day)`.
pub fn weekday_mon0(y: i32, m: u32, d: u32) -> usize {
    weekday_mon0_from_days(ymd_to_days(y, m, d))
}

pub(super) fn format_ymd(y: i32, m: u32, d: u32) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}

/// Return the Monday (`"YYYY-MM-DD"`) of the week containing `date`.
pub fn monday_of_week(date: &str) -> Option<String> {
    let (y, m, d) = parse_ymd(date)?;
    let days = ymd_to_days(y, m, d);
    let mon_days = days - weekday_mon0_from_days(days) as i64;
    let (my, mm, md) = days_to_ymd(mon_days);
    Some(format_ymd(my, mm, md))
}

/// `count` consecutive Mondays starting at `monday` (`"YYYY-MM-DD"`); empty if `monday` is invalid.
pub fn following_mondays(monday: &str, count: usize) -> Vec<String> {
    let Some((y, m, d)) = parse_ymd(monday) else {
        return Vec::new();
    };
    let start = ymd_to_days(y, m, d);
    (0..count as i64)
        .map(|i| {
            let (wy, wm, wd) = days_to_ymd(start + 7 * i);
            format_ymd(wy, wm, wd)
        })
        .collect()
}
