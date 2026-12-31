//! `fmb training`: inspect and apply FM27 training settings (coaches, rest rules, mentoring,
//! individual training, and weekly calendar) through `FmbClient`.

use crate::ctx::Ctx;
use crate::error::{CliError, Result};
use clap::Subcommand;
use ta_core::planning::training::{
    additional_focus, fm_schedule_to_template, following_mondays, monday_of_week, plan_season_schedules,
};
use ta_core::planning::{optimize_coach_assignments, suggest_friendly_days};
use ta_core::types::{
    BridgeSeasonApplySummary, CalendarSlotEdit, CoachAssignmentPlan, CoachCategoryChange, Lang,
    RestConditionRule, ScheduleMode, ScheduleTemplateSource, SeasonScheduleRules,
    LivePlayerTraining, TrainingIntensity, TrainingScheduleTemplate, TrainingTeam,
};

/// Training commands: read ones need no flag; write commands require `--yes`.
#[derive(Debug, Subcommand)]
pub enum TrainingCmd {
    /// Print live coaches, internal IDs, assigned categories, and star ratings.
    Coaches,
    /// Print FM27's Tactical Effectiveness report for the active tactic (read-only).
    Effectiveness,
    /// Print current rest / condition intensity rules.
    Rest,
    /// Print each squad player's current Additional Focus.
    Focuses,
    /// Print active mentoring group IDs.
    Mentoring,
    /// Print live calendar days and 3 slots per day (`READAT auto` with overview fallback).
    Calendar,
    /// Print FM27 training weeks from the week of `DATE` through the bindings tree (plugin 0.4.4+):
    /// editable/locked, current schedule, and training control.
    Weeks {
        #[arg(value_name = "DATE")]
        date: String,
        #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(u16).range(1..=60))]
        count: u16,
        /// Read the club's youth team (`Club.YouthTeam`) instead of the first team.
        #[arg(long)]
        youth: bool,
    },
    /// Print FM27 training schedule library (custom and built-in schedules).
    Schedules,
    /// Scan FM27 season months and fixtures and summarize week modes.
    SeasonScan,
    /// Suggest friendly days to book by hand (read-only): 1-8 friendlies, 2-10 days apart.
    Friendlies {
        #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u8).range(1..=8))]
        count: u8,
        #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(u8).range(2..=10))]
        gap: u8,
    },

    /// Set the 5 rest / condition intensity tiers (`0..=3` for tiers `0..=4`) (WRITES).
    RestSet {
        #[arg(value_name = "T0", value_parser = clap::value_parser!(i32).range(0..=3))]
        t0: i32,
        #[arg(value_name = "T1", value_parser = clap::value_parser!(i32).range(0..=3))]
        t1: i32,
        #[arg(value_name = "T2", value_parser = clap::value_parser!(i32).range(0..=3))]
        t2: i32,
        #[arg(value_name = "T3", value_parser = clap::value_parser!(i32).range(0..=3))]
        t3: i32,
        #[arg(value_name = "T4", value_parser = clap::value_parser!(i32).range(0..=3))]
        t4: i32,
    },
    /// Assign one coach (by internal ID) to a coaching category `0..=8` (WRITES).
    CoachAssign {
        #[arg(value_name = "INTERNAL_ID")]
        internal_id: i64,
        #[arg(value_name = "CAT_ID")]
        cat_id: i32,
    },
    /// Unassign one coach (by internal ID) from a coaching category `0..=8` (WRITES).
    CoachUnassign {
        #[arg(value_name = "INTERNAL_ID")]
        internal_id: i64,
        #[arg(value_name = "CAT_ID")]
        cat_id: i32,
    },
    /// Read live coaches, run `optimize_coach_assignments`, and apply the diff (WRITES).
    CoachesOptimize,
    /// Set a player's individual Additional Focus (WRITES).
    Focus {
        #[arg(value_name = "PERSON_ID")]
        person_id: i64,
        #[arg(value_name = "FOCUS_ID", allow_hyphen_values = true)]
        focus_id: i32,
        #[arg(value_name = "LABEL")]
        label: String,
    },
    /// Set a player's individual Out-of-Possession role training (WRITES).
    Oop {
        #[arg(value_name = "PERSON_ID")]
        person_id: i64,
        #[arg(value_name = "OOP_ID", allow_hyphen_values = true)]
        oop_id: i32,
        #[arg(value_name = "LABEL")]
        label: String,
    },
    /// Set a player's individual training intensity (`-1` Auto, `0` Half, `1` Normal, `2` Double, `9` No pitch/gym) (WRITES).
    Intensity {
        #[arg(value_name = "PERSON_ID")]
        person_id: i64,
        #[arg(value_name = "INTENSITY_ID", allow_hyphen_values = true)]
        intensity_id: i32,
        #[arg(value_name = "LABEL")]
        label: String,
        /// Optional staff person_id for the training context (defaults to manager ID).
        #[arg(long, value_name = "N")]
        staff_id: Option<i64>,
    },
    /// Create a mentoring group with name and 3+ FM `person_id`s (WRITES).
    MentoringCreate {
        #[arg(value_name = "NAME")]
        name: String,
        #[arg(required = true, value_name = "PERSON_IDS")]
        person_ids: Vec<i64>,
    },
    /// Delete an existing mentoring group by group ID (WRITES).
    MentoringDelete {
        #[arg(value_name = "GROUP_ID")]
        group_id: i64,
    },
    /// Set one calendar slot session for `YYYY-MM-DD` (WRITES).
    CalendarSet {
        #[arg(value_name = "DATE")]
        date: String,
        #[arg(value_name = "SLOT")]
        slot: i32,
        #[arg(value_name = "CUR_SESSION_ID", allow_hyphen_values = true)]
        cur_session_id: i32,
        #[arg(value_name = "NEW_SESSION_ID", allow_hyphen_values = true)]
        new_session_id: i32,
    },
    /// Apply a built-in or custom FM27 schedule (by UID) to the week starting `YYYY-MM-DD` (WRITES).
    WeekSchedule {
        #[arg(value_name = "MONDAY")]
        monday: String,
        #[arg(value_name = "UID", allow_hyphen_values = true)]
        uid: i64,
        /// Apply to the club's youth team, even when its training is delegated to youth staff.
        #[arg(long)]
        youth: bool,
    },
    /// Plan and apply FM27 weekly schedules across the scanned season (WRITES).
    SeasonApply {
        #[arg(long, value_name = "UID", allow_hyphen_values = true)]
        preseason: Option<i64>,
        #[arg(long, value_name = "UID", allow_hyphen_values = true)]
        no_match: Option<i64>,
        #[arg(long, value_name = "UID", allow_hyphen_values = true)]
        one_match: Option<i64>,
        #[arg(long, value_name = "UID", allow_hyphen_values = true)]
        two_matches: Option<i64>,
        /// Apply to the club's youth team, even when its training is delegated to youth staff.
        #[arg(long)]
        youth: bool,
    },
    /// Batch-import `.fmf` custom training schedules from FM27's open Load dialog or disk folder (WRITES).
    ImportFmf {
        /// Optional folder containing `.fmf` files (defaults to FM27's `Documents/.../schedules` when available).
        #[arg(long, value_name = "DIR")]
        dir: Option<std::path::PathBuf>,
        #[arg(value_name = "NAME")]
        names: Vec<String>,
    },
}

pub fn run(ctx: &mut Ctx, cmd: TrainingCmd) -> Result<()> {
    match cmd {
        TrainingCmd::Coaches => coaches(ctx),
        TrainingCmd::Effectiveness => effectiveness(ctx),
        TrainingCmd::Rest => rest(ctx),
        TrainingCmd::Mentoring => mentoring(ctx),
        TrainingCmd::Calendar => calendar(ctx),
        TrainingCmd::Weeks { date, count, youth } => weeks(ctx, &date, count, team_of(youth)),
        TrainingCmd::Schedules => schedules(ctx),
        TrainingCmd::Focuses => focuses(ctx),
        TrainingCmd::SeasonScan => season_scan(ctx),
        TrainingCmd::Friendlies { count, gap } => friendlies(ctx, count, gap),
        TrainingCmd::RestSet { t0, t1, t2, t3, t4 } => rest_set(ctx, [t0, t1, t2, t3, t4]),
        TrainingCmd::CoachAssign { internal_id, cat_id } => {
            coach_toggle(ctx, internal_id, cat_id, true)
        }
        TrainingCmd::CoachUnassign { internal_id, cat_id } => {
            coach_toggle(ctx, internal_id, cat_id, false)
        }
        TrainingCmd::CoachesOptimize => coaches_optimize(ctx),
        TrainingCmd::Focus {
            person_id,
            focus_id,
            label,
        } => focus(ctx, person_id, focus_id, &label),
        TrainingCmd::Oop {
            person_id,
            oop_id,
            label,
        } => oop(ctx, person_id, oop_id, &label),
        TrainingCmd::Intensity {
            person_id,
            intensity_id,
            label,
            staff_id,
        } => intensity(ctx, person_id, intensity_id, &label, staff_id),
        TrainingCmd::MentoringCreate { name, person_ids } => {
            mentoring_create(ctx, &name, &person_ids)
        }
        TrainingCmd::MentoringDelete { group_id } => mentoring_delete(ctx, group_id),
        TrainingCmd::CalendarSet {
            date,
            slot,
            cur_session_id,
            new_session_id,
        } => calendar_set(ctx, &date, slot, cur_session_id, new_session_id),
        TrainingCmd::WeekSchedule { monday, uid, youth } => {
            week_schedule(ctx, &monday, uid, team_of(youth))
        }
        TrainingCmd::SeasonApply {
            preseason,
            no_match,
            one_match,
            two_matches,
            youth,
        } => season_apply(
            ctx,
            preseason,
            no_match,
            one_match,
            two_matches,
            team_of(youth),
        ),
        TrainingCmd::ImportFmf { dir, names } => import_fmf(ctx, dir.as_deref(), &names),
    }
}

fn rest_label(intensity_id: i32) -> &'static str {
    match intensity_id {
        0 => "No pitch or gym work",
        1 => "Half Intensity",
        2 => "Normal Intensity",
        3 => "Double Intensity",
        _ => "Normal Intensity",
    }
}

fn parse_intensity_id(intensity_id: i32) -> Result<TrainingIntensity> {
    match intensity_id {
        -1 => Ok(TrainingIntensity::Automatic),
        0 => Ok(TrainingIntensity::Half),
        1 => Ok(TrainingIntensity::Normal),
        2 => Ok(TrainingIntensity::Double),
        9 => Ok(TrainingIntensity::NoPitchOrGym),
        other => Err(CliError(format!(
            "invalid intensity_id {other} (expected -1=Automatic, 0=Half, 1=Normal, 2=Double, 9=No pitch/gym)"
        ))),
    }
}

// ---------------------------------------------------------------------------------------------
// read-only commands
// ---------------------------------------------------------------------------------------------

fn effectiveness(ctx: &mut Ctx) -> Result<()> {
    let c = ctx.context()?;
    let te = ctx.fmb.read_tactical_effectiveness(c)?;
    println!(
        "overall={} tactical_understanding={} player_ability={} player_buy_in={} next_match_info={} complexity={}",
        te.overall,
        te.tactical_understanding,
        pct_or_dash(te.player_ability),
        pct_or_dash(te.player_buy_in),
        pct_or_dash(te.next_match_info),
        pct_or_dash(te.complexity)
    );
    for (key, pct) in &te.tu_areas {
        println!("  {key:<10} {pct}");
    }
    for line in &te.feedback {
        println!("  · {line}");
    }
    Ok(())
}

fn pct_or_dash(pct: Option<u8>) -> String {
    pct.map_or_else(|| "-".into(), |p| p.to_string())
}

fn coaches(ctx: &mut Ctx) -> Result<()> {
    let c = ctx.context()?;
    let live = ctx.fmb.read_coach_assignments(c)?;
    if live.coaches.is_empty() {
        println!("(no coaches reported)");
        return Ok(());
    }
    for coach in &live.coaches {
        let assigned: Vec<String> = coach
            .categories
            .iter()
            .filter(|cat| cat.is_assigned)
            .map(|cat| format!("c{}({}*)", cat.cat_id, cat.stars))
            .collect();
        let assignable: Vec<String> = coach
            .categories
            .iter()
            .filter(|cat| cat.can_assign)
            .map(|cat| format!("c{}:{}*", cat.cat_id, cat.stars))
            .collect();
        println!(
            "{:<24} person={} internal={} assigned=[{}] assignable=[{}]",
            coach.name,
            coach.person_id,
            coach.internal_id,
            assigned.join(", "),
            assignable.join(", ")
        );
    }
    if !live.workloads.is_empty() {
        let wl: Vec<String> = live
            .workloads
            .iter()
            .map(|(cat, w)| format!("c{cat}={w}"))
            .collect();
        println!("workloads:  {}", wl.join(" "));
    }
    if !live.best_stars.is_empty() {
        let bs: Vec<String> = live
            .best_stars
            .iter()
            .map(|(cat, s)| format!("c{cat}={s}"))
            .collect();
        println!("best_stars: {}", bs.join(" "));
    }
    Ok(())
}

fn rest(ctx: &mut Ctx) -> Result<()> {
    let c = ctx.context()?;
    let rules = ctx.fmb.read_rest_conditions(c)?;
    if rules.is_empty() {
        println!("(no rest rules reported)");
        return Ok(());
    }
    for (tier, id, label) in rules {
        println!("tier {tier}: intensity={id} ({label})");
    }
    Ok(())
}

fn mentoring(ctx: &mut Ctx) -> Result<()> {
    let c = ctx.context()?;
    let ids = ctx.fmb.read_mentoring_group_ids(c)?;
    if ids.is_empty() {
        println!("(no active mentoring groups)");
    } else {
        let joined: Vec<String> = ids.iter().map(i64::to_string).collect();
        println!("mentoring groups: {}", joined.join(" "));
    }
    Ok(())
}

fn calendar(ctx: &mut Ctx) -> Result<()> {
    let c = ctx.context()?;
    let days = ctx.fmb.read_training_calendar(c)?;
    for day in days {
        let tag = if day.is_match_day { " [MATCH]" } else { "" };
        println!("{} ({}){tag}", day.date, day.day_name);
        for slot in day.slots {
            let edit = if slot.can_edit { "edit" } else { "lock" };
            println!(
                "  #{} [{}] id={} cat={} {}",
                slot.slot_idx, edit, slot.session_id, slot.category_id, slot.session_name
            );
        }
    }
    Ok(())
}

fn weeks(ctx: &mut Ctx, date: &str, count: u16, team: TrainingTeam) -> Result<()> {
    let first = monday_of_week(date)
        .ok_or_else(|| CliError(format!("invalid date {date} (expected YYYY-MM-DD)")))?;
    let mondays = following_mondays(&first, usize::from(count));
    let live = ctx.fmb.read_training_weeks(&mondays, team)?;
    for (monday, week) in mondays.iter().zip(live) {
        let Some(w) = week.map(|w| w.week) else {
            println!("{monday}  (not resolved)");
            continue;
        };
        if !w.in_horizon {
            println!("{monday}  (past the plannable horizon)");
            continue;
        }
        let state = if w.editable { "edit" } else { "lock" };
        let control = match w.human_controlled {
            Some(true) => "manager",
            Some(false) => "staff",
            None => "?",
        };
        let id = w.schedule_id.map_or("-".to_string(), |id| id.to_string());
        println!(
            "{monday}  [{state}] control={control} id={id} {}",
            w.schedule_name
        );
    }
    Ok(())
}

fn friendlies(ctx: &mut Ctx, count: u8, gap: u8) -> Result<()> {
    let c = ctx.context()?;
    let scan = ctx.fmb.read_season_fixtures(c)?;
    let (days, missing) = suggest_friendly_days(&scan, count.into(), gap.into());
    for day in &days {
        println!("{day}");
    }
    if missing > 0 {
        println!("({missing} did not fit)");
    }
    Ok(())
}

fn print_season_summary(label: &str, s: &BridgeSeasonApplySummary) {
    println!(
        "{label}: planned={} applied={} unchanged={} locked={} skipped={} slot_edits={} errors={}",
        s.weeks_planned,
        s.weeks_applied,
        s.weeks_unchanged,
        s.weeks_locked,
        s.weeks_skipped,
        s.slot_edits_applied,
        s.errors.len()
    );
    for err in &s.errors {
        println!("  error: {err}");
    }
}

fn mode_label(mode: ScheduleMode) -> &'static str {
    match mode {
        ScheduleMode::PreSeason => "preseason",
        ScheduleMode::NoMatch => "no-match",
        ScheduleMode::OneMatch => "1-match",
        ScheduleMode::TwoMatches => "2-matches",
    }
}

fn schedules(ctx: &mut Ctx) -> Result<()> {
    let c = ctx.context()?;
    let list = ctx.fmb.read_fm_schedules(c)?;
    if list.is_empty() {
        println!("(no FM training schedules reported)");
        return Ok(());
    }
    for s in &list {
        let kind = if s.is_custom { "custom" } else { "builtin" };
        println!("uid={:<10} [{kind}] {:<24} {}", s.uid, s.category, s.name);
    }
    Ok(())
}

fn season_scan(ctx: &mut Ctx) -> Result<()> {
    let c = ctx.context()?;
    let scan = ctx.fmb.read_season_fixtures(c)?;
    let months = if scan.season_months.is_empty() {
        "(none)".to_string()
    } else {
        scan.season_months.join(", ")
    };
    let status = if scan.is_complete { "complete" } else { "partial" };
    println!(
        "current_date: {}",
        if scan.current_date.is_empty() {
            "(unknown)"
        } else {
            &scan.current_date
        }
    );
    println!("season_months ({}): {months}", scan.season_months.len());
    println!("fixtures: {} [{status}]", scan.fixtures.len());
    for fx in &scan.fixtures {
        let kind = if fx.is_friendly { "friendly" } else { "comp" };
        println!(
            "  {} [{kind}] {} (comp_id={} home={} away={})",
            fx.date, fx.comp_name, fx.comp_id, fx.home_team_id, fx.away_team_id
        );
    }
    let weeks = plan_season_schedules(
        &scan.current_date,
        "",
        &scan.fixtures,
        &SeasonScheduleRules::default(),
        &[],
    );
    if !weeks.is_empty() {
        println!("weeks ({}):", weeks.len());
        for wk in &weeks {
            let matches = if wk.match_labels.is_empty() {
                "no matches".to_string()
            } else {
                wk.match_labels.join(" | ")
            };
            println!(
                "  {}..={} [{}] ({matches})",
                wk.week_start,
                wk.week_end,
                mode_label(wk.mode)
            );
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// write commands (`ctx.require_yes(...)` MUST be called first)
// ---------------------------------------------------------------------------------------------

fn rest_set(ctx: &mut Ctx, tiers: [i32; 5]) -> Result<()> {
    ctx.require_yes("set rest/condition intensity rules")?;
    let rules: Vec<RestConditionRule> = tiers
        .into_iter()
        .enumerate()
        .map(|(tier, intensity_id)| RestConditionRule {
            tier: tier as i32,
            intensity_id,
            intensity_label: rest_label(intensity_id),
            reason: String::new(),
        })
        .collect();
    let summary = ctx.fmb.apply_rest_intensity(&rules)?;
    println!("rest-set: applied {} rules", summary.applied);
    Ok(())
}

fn coach_toggle(ctx: &mut Ctx, internal_id: i64, cat_id: i32, assign: bool) -> Result<()> {
    let verb = if assign { "assign" } else { "unassign" };
    ctx.require_yes(&format!("{verb} coach {internal_id} on category {cat_id}"))?;
    let plan = CoachAssignmentPlan {
        changes: vec![CoachCategoryChange {
            coach_internal_id: internal_id,
            coach_name: String::new(),
            cat_id,
            assign,
        }],
        ..Default::default()
    };
    let summary = ctx.fmb.apply_coach_assignments(&plan)?;
    println!(
        "coach-{verb}: applied {} change (internal={internal_id}, cat={cat_id})",
        summary.applied
    );
    Ok(())
}

fn coaches_optimize(ctx: &mut Ctx) -> Result<()> {
    ctx.require_yes("optimize and apply live coach assignments")?;
    let c = ctx.context()?;
    let live = ctx.fmb.read_coach_assignments(c)?;
    let plan = optimize_coach_assignments(&live, Lang::En);
    for note in &plan.notes {
        println!("{note}");
    }
    if plan.changes.is_empty() {
        println!("coaches-optimize: already optimal (0 changes)");
        return Ok(());
    }
    let summary = ctx.fmb.apply_coach_assignments(&plan)?;
    println!(
        "coaches-optimize: applied {} changes ({}/{} categories covered)",
        summary.applied, plan.covered_categories, plan.total_categories
    );
    Ok(())
}

fn complaints_text(training: &LivePlayerTraining) -> String {
    match &training.complaints {
        Some(c) if c.is_empty() => String::new(),
        Some(c) => format!("· complains about {c:?}"),
        None => "· happiness unavailable".to_string(),
    }
}

fn focuses(ctx: &mut Ctx) -> Result<()> {
    let squad = ctx.fmb.read_squad(|_| {})?;
    let live = ctx.fmb.read_player_training(&squad.players)?;
    for p in &squad.players {
        let current = match live.players.get(&p.id) {
            Some(t) => {
                let focus = additional_focus(t.focus_id).map_or("?", |f| f.en);
                format!("{} {focus} {}", t.focus_id, complaints_text(t))
            }
            None => "unavailable".to_string(),
        };
        println!("  {:<28} age {:<3} {current}", p.name, p.age.unwrap_or(0.0));
    }
    Ok(())
}

fn focus(ctx: &mut Ctx, person_id: i64, focus_id: i32, label: &str) -> Result<()> {
    ctx.require_yes(&format!(
        "set individual additional focus for person {person_id} to {focus_id} ({label})"
    ))?;
    let c = ctx.context()?;
    let changed = ctx.fmb.set_player_focus(c, person_id, focus_id, label)?;
    println!(
        "focus: person={person_id} focus={focus_id} ({label}) {}",
        if changed { "updated" } else { "unchanged" }
    );
    Ok(())
}

fn oop(ctx: &mut Ctx, person_id: i64, oop_id: i32, label: &str) -> Result<()> {
    ctx.require_yes(&format!(
        "set individual OOP training for person {person_id} to {oop_id} ({label})"
    ))?;
    let c = ctx.context()?;
    let changed = ctx
        .fmb
        .set_player_oop_training(c, person_id, oop_id, label)?;
    println!(
        "oop: person={person_id} oop={oop_id} ({label}) {}",
        if changed { "updated" } else { "unchanged" }
    );
    Ok(())
}

fn intensity(
    ctx: &mut Ctx,
    person_id: i64,
    intensity_id: i32,
    label: &str,
    staff_id: Option<i64>,
) -> Result<()> {
    ctx.require_yes(&format!(
        "set individual training intensity for person {person_id} to {intensity_id} ({label})"
    ))?;
    let parsed = parse_intensity_id(intensity_id)?;
    let c = ctx.context()?;
    let sid = staff_id.unwrap_or(c.manager);
    ctx.fmb.set_player_intensity(c, person_id, parsed, sid)?;
    println!(
        "intensity: person={person_id} intensity={} ({}) staff={sid}",
        parsed.fm_id(),
        parsed.fm_label()
    );
    Ok(())
}

fn mentoring_create(ctx: &mut Ctx, name: &str, person_ids: &[i64]) -> Result<()> {
    ctx.require_yes(&format!("create mentoring group '{name}'"))?;
    let c = ctx.context()?;
    let mut known: std::collections::HashSet<i64> =
        ctx.fmb.read_mentoring_group_ids(c)?.into_iter().collect();
    let created_id = ctx
        .fmb
        .create_mentoring_group_auto(c, &mut known, name, person_ids)?;
    println!(
        "mentoring-create: group={created_id} name={name:?} members={}",
        person_ids.len()
    );
    Ok(())
}

fn mentoring_delete(ctx: &mut Ctx, group_id: i64) -> Result<()> {
    ctx.require_yes(&format!("delete mentoring group {group_id}"))?;
    let c = ctx.context()?;
    ctx.fmb.delete_mentoring_group(c, group_id)?;
    println!("mentoring-delete: deleted group {group_id}");
    Ok(())
}

fn calendar_set(
    ctx: &mut Ctx,
    date: &str,
    slot: i32,
    cur_session_id: i32,
    new_session_id: i32,
) -> Result<()> {
    ctx.require_yes(&format!(
        "set calendar slot {date} #{slot} ({cur_session_id} -> {new_session_id})"
    ))?;
    let edit = CalendarSlotEdit {
        date: date.to_string(),
        slot_idx: slot,
        current_session_id: cur_session_id,
        new_session_id,
    };
    let summary = ctx.fmb.apply_calendar_edits(&[edit], |_| {})?;
    println!(
        "calendar-set: applied {} edit ({date} #{slot}: {cur_session_id} -> {new_session_id})",
        summary.applied
    );
    Ok(())
}

fn team_of(youth: bool) -> TrainingTeam {
    if youth {
        TrainingTeam::Youth
    } else {
        TrainingTeam::First
    }
}

fn week_schedule(ctx: &mut Ctx, monday: &str, uid: i64, team: TrainingTeam) -> Result<()> {
    ctx.require_yes(&format!(
        "apply FM training schedule {uid} to {team:?} team week {monday}"
    ))?;
    let c = ctx.context()?;
    let schedules = ctx.fmb.read_fm_schedules(c)?;
    let sched = schedules
        .into_iter()
        .find(|s| s.uid == uid)
        .ok_or_else(|| {
            CliError(format!(
                "unknown FM training schedule uid {uid} (run `fmb training schedules` first)"
            ))
        })?;
    let mut summary = BridgeSeasonApplySummary {
        weeks_planned: 1,
        ..Default::default()
    };
    ctx.fmb.apply_native_weeks(
        c,
        team,
        &[(monday.to_string(), sched)],
        &mut summary,
        &mut |msg: &str| println!("  {msg}"),
    )?;
    print_season_summary("week-schedule", &summary);
    Ok(())
}

fn pick_rule_template_id(
    templates: &[TrainingScheduleTemplate],
    mode: ScheduleMode,
    explicit_uid: Option<i64>,
) -> Result<String> {
    if let Some(uid) = explicit_uid {
        let tpl = templates
            .iter()
            .find(|t| t.fm_schedule.as_ref().is_some_and(|s| s.uid == uid))
            .ok_or_else(|| {
                CliError(format!(
                    "unknown FM training schedule uid {uid} for mode {}",
                    mode_label(mode)
                ))
            })?;
        return Ok(tpl.id.clone());
    }

    let chosen = templates
        .iter()
        .find(|t| {
            t.source == ScheduleTemplateSource::FmBuiltin && t.recommended_mode == Some(mode)
        })
        .or_else(|| templates.iter().find(|t| t.recommended_mode == Some(mode)))
        .or_else(|| {
            templates
                .iter()
                .find(|t| t.source == ScheduleTemplateSource::FmBuiltin)
        })
        .or_else(|| templates.first())
        .ok_or_else(|| CliError("no FM training schedules available".to_string()))?;

    Ok(chosen.id.clone())
}

fn season_apply(
    ctx: &mut Ctx,
    preseason: Option<i64>,
    no_match: Option<i64>,
    one_match: Option<i64>,
    two_matches: Option<i64>,
    team: TrainingTeam,
) -> Result<()> {
    ctx.require_yes("plan and apply FM training schedules across the season")?;
    let c = ctx.context()?;
    let fm_schedules = ctx.fmb.read_fm_schedules(c)?;
    let scan = ctx.fmb.read_season_fixtures(c)?;
    let templates: Vec<TrainingScheduleTemplate> =
        fm_schedules.iter().map(fm_schedule_to_template).collect();

    let mut rules = SeasonScheduleRules::default();
    for (mode, uid) in [
        (ScheduleMode::PreSeason, preseason),
        (ScheduleMode::NoMatch, no_match),
        (ScheduleMode::OneMatch, one_match),
        (ScheduleMode::TwoMatches, two_matches),
    ] {
        rules.set(mode, pick_rule_template_id(&templates, mode, uid)?);
    }

    let weeks = plan_season_schedules(&scan.current_date, "", &scan.fixtures, &rules, &templates);
    if weeks.is_empty() {
        println!("season-apply: no weeks to plan");
        return Ok(());
    }
    let summary = ctx
        .fmb
        .apply_season_schedules(team, &weeks, &templates, |msg| println!("  {msg}"))?;
    print_season_summary("season-apply", &summary);
    Ok(())
}

fn import_fmf(ctx: &mut Ctx, dir: Option<&std::path::Path>, names: &[String]) -> Result<()> {
    ctx.require_yes("batch-import .fmf custom training schedules into FM27")?;
    let disk_files = match dir {
        Some(d) => ta_backend::os::list_fmf_schedule_files(d).map_err(CliError)?,
        None => ta_backend::os::fm_schedules_dir()
            .and_then(|d| ta_backend::os::list_fmf_schedule_files(&d).ok())
            .unwrap_or_default(),
    };
    let filter = (!names.is_empty()).then_some(names);
    let summary = ctx.fmb.batch_import_fmf_schedules_with_fallback(
        &disk_files,
        filter,
        |msg| eprintln!("  {msg}"),
    )?;
    println!(
        "import-fmf: found={} imported={} skipped_existing={} failed={}",
        summary.found_files, summary.imported, summary.skipped_existing, summary.failed
    );
    for name in &summary.imported_names {
        println!("  imported: {name}");
    }
    for err in &summary.errors {
        println!("  error: {err}");
    }
    Ok(())
}
