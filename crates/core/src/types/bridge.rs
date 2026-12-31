use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use thiserror::Error;

// ============================================================================
// FM27 Bridge Protocol Types (Decoupled from TCP via `BridgeTransport`)
// ============================================================================

#[derive(Debug, Error)]
pub enum BridgeError {
    #[error("transport error: {0}")]
    Transport(String),
    #[error("bridge rejected command: {0}")]
    Protocol(String),
    #[error("invalid response: {0}")]
    Parse(String),
    #[error("{0}")]
    State(String),
}

/// Abstract line-protocol transport to `TacticalBibleBridge` (`127.0.0.1:27029`).
/// Implemented by `ta-backend`'s TCP client in production and by mock transports in unit tests.
pub trait BridgeTransport {
    fn call(&mut self, cmd: &str, timeout_ms: u64) -> Result<String, BridgeError>;

    fn sleep_ms(&self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BridgeStatus {
    pub ok: bool,
    pub ready: bool,
    pub version: String,
    pub fm: String,
    pub err: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeContext {
    pub manager: i64,
    pub team: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSlot {
    pub index: i32,
    pub pos: String,
    pub person: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BridgeTacticState {
    pub name: String,
    pub slots: Vec<BridgeSlot>,
    pub sel_index: HashMap<i64, i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTacticSlotInfo {
    pub slot: i32,
    pub ip: u64,
    pub oop: u64,
    pub ip_role: Option<u64>,
    pub oop_role: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRoutineOption {
    pub id: i32,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRoutineSlot {
    pub group: i32,
    pub slot: i32,
    pub name: String,
    pub person: i64,
    pub option: i32,
    pub label: String,
    pub options: Vec<BridgeRoutineOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRoutine {
    pub kind: i32,
    pub side: i32,
    pub slots: Vec<BridgeRoutineSlot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BridgeXiResult {
    pub placed: usize,
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeSquadResult {
    pub team: i64,
    pub club: String,
    pub players: Vec<Player>,
    /// True when `TEAM_PLAYERS` was intersected with `PROP_TRAINING_PLAYERS` (excluding loaned-out players).
    pub training_filtered: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BridgeLivePerson {
    pub person_id: i64,
    pub player: Player,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BridgeScoutRefreshResult {
    pub refreshed: Vec<BridgeLivePerson>,
    pub missing: Vec<String>,
    pub person_ids: HashMap<String, i64>,
    pub search_lookups: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeSearchProbe {
    pub refs_raw: String,
    pub tap_raw: String,
    pub candidate_person_ids: Vec<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BridgeSearchScreenResult {
    pub players: Vec<BridgeLivePerson>,
    pub person_ids: HashMap<String, i64>,
    pub raw_source: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeNextOpponent {
    pub team: i64,
    pub name: String,
    pub uniqs: Vec<String>,
    /// Raw FM `FixtureReference` pairs string, distinguishing rematches against the same club.
    pub fixture_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BridgeShortlistResult {
    pub added: Vec<String>,
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFocusItem {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFocusArea {
    pub id: i64,
    pub label: String,
}

/// One position ticked on FM's Recruitment Focus pitch (event `879773492`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BridgeFocusPosition {
    /// FM position bits (`FmbIds::POS_BITS`, e.g. 16 = DC).
    pub bits: u64,
    /// In possession (true) or out of possession (false).
    pub in_possession: bool,
    /// Pitch slot index FM expects with the toggle.
    pub slot: i32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BridgeFocusRequest {
    pub name: String,
    pub age_min: u16,
    pub age_max: u16,
    pub ca_stars: f32,
    pub pa_stars: f32,
    /// Continents, regions and nations (full FM area ids, e.g. `FmbIds::focus_nation`).
    pub areas: Vec<BridgeFocusArea>,
    /// FM's "Any position" (`1366773845`); `positions` are ignored when true.
    pub any_position: bool,
    pub positions: Vec<BridgeFocusPosition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BridgeRecording {
    pub on: bool,
    pub out: String,
}

/// Per-category assignment capability and star rating for one live FM27 coach.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeCoachCategory {
    pub cat_id: i32,
    pub can_assign: bool,
    pub is_assigned: bool,
    pub stars: i32,
}

/// One coach entry read from FM27's live Coaching Assignments screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeCoachEntry {
    pub person_id: i64,
    pub internal_id: i64,
    pub name: String,
    pub categories: Vec<BridgeCoachCategory>,
}

/// Which of the manager's club teams a training-calendar read or apply targets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrainingTeam {
    #[default]
    First,
    /// The club's youth team (`Club.YouthTeam`, e.g. U19s). Its training is usually delegated to
    /// youth staff; FM still applies a schedule sent for such a week and keeps the staff in charge.
    Youth,
}

/// FM27 Tactical Effectiveness for the active tactic (0–100 per value; `None` = not in the report), read live from the
/// Tactical Effectiveness report (`FmbClient::read_tactical_effectiveness`).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct LiveTacticalEffectiveness {
    pub overall: u8,
    pub tactical_understanding: u8,
    pub player_ability: Option<u8>,
    pub player_buy_in: Option<u8>,
    pub next_match_info: Option<u8>,
    /// Tactical Complexity (lower = simpler to learn).
    pub complexity: Option<u8>,
    /// Tactical Understanding areas by training-area key (`TRAINING_AREAS`); areas missing from
    /// the report are omitted.
    pub tu_areas: Vec<(&'static str, u8)>,
    /// Staff feedback lines shown on the report.
    pub feedback: Vec<String>,
}

/// Live FM27 coach assignments snapshot across coaching categories.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct BridgeCoachAssignments {
    pub coaches: Vec<BridgeCoachEntry>,
    pub workloads: Vec<(i32, i32)>,
    pub best_stars: Vec<(i32, i32)>,
}

/// Single coach-to-category assignment toggle emitted by `optimize_coach_assignments`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoachCategoryChange {
    pub coach_internal_id: i64,
    pub coach_name: String,
    pub cat_id: i32,
    pub assign: bool,
}

/// Optimized coaching assignment plan and minimal diff against live assignments.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CoachAssignmentPlan {
    pub changes: Vec<CoachCategoryChange>,
    pub covered_categories: usize,
    pub total_categories: usize,
    pub notes: Vec<String>,
}

/// One live FM27 training calendar slot (Morning, Afternoon, or Extra).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeCalendarSlot {
    pub slot_idx: i32,
    pub can_edit: bool,
    pub session_id: i32,
    pub session_name: String,
    pub category_id: i32,
}

/// One live FM27 training calendar day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeCalendarDay {
    pub date: String,
    pub day_name: String,
    pub is_match_day: bool,
    pub slots: Vec<BridgeCalendarSlot>,
}

/// Single calendar slot replacement emitted by `build_calendar_week_edits`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarSlotEdit {
    pub date: String,
    pub slot_idx: i32,
    pub current_session_id: i32,
    pub new_session_id: i32,
}

/// A training complaint FM shows under a player's Happiness.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TrainingComplaint {
    /// The individual training is "not beneficial" or "not going to produce any more results".
    Focus,
    /// The same, for the out-of-possession role.
    OopRole,
    /// Too much extra (individual) training.
    ExtraLoad,
    /// Too much fitness training in the team schedule.
    FitnessLoad,
}

impl TrainingComplaint {
    /// Recognises FM's English texts (verified on 27.2.1). Past complaints ("Had felt…") and other
    /// languages give `None`.
    pub fn from_fm_text(text: &str) -> Option<Self> {
        const TEXTS: [(&str, TrainingComplaint); 4] = [
            ("Feels the individual Out of Possession training", TrainingComplaint::OopRole),
            ("Feels the individual training", TrainingComplaint::Focus),
            ("Unhappy with the high amount of extra training", TrainingComplaint::ExtraLoad),
            ("Unhappy with the high volume of fitness training", TrainingComplaint::FitnessLoad),
        ];
        TEXTS
            .into_iter()
            .find(|(start, _)| text.starts_with(start))
            .map(|(_, complaint)| complaint)
    }
}

/// One player's individual training as FM holds it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LivePlayerTraining {
    /// Additional Focus id (`-1` = None).
    pub focus_id: i32,
    /// Out-of-possession role training id (`50` = None).
    pub oop_id: Option<i32>,
    /// `None` when FM did not return the player's training happiness.
    pub complaints: Option<BTreeSet<TrainingComplaint>>,
}

/// The squad's individual training as FM holds it now, by player id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveTraining {
    /// Start of the current game week, in days (`ymd_to_days`); `None` when FM did not return it.
    pub day: Option<i64>,
    pub players: HashMap<String, LivePlayerTraining>,
}

/// Summary of applying one training section through the FM27 bridge.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct BridgeTrainingApplySummary {
    pub section: String,
    pub applied: usize,
    pub skipped: usize,
    pub failed: usize,
    pub notes: Vec<String>,
}

/// Live FM27 training schedule preset (built-in or custom) exposed by the bridge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeFmSchedule {
    pub uid: i64,
    pub name: String,
    pub category: String,
    pub is_custom: bool,
    pub builtin_cat_id: i64,
    pub match_variant: i64,
    pub sub_variant: i64,
    #[serde(default)]
    pub description: Option<String>,
}

/// Single fixture read from the live FM27 season schedule/calendar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeSeasonFixture {
    pub date: String,
    pub comp_id: i64,
    pub comp_name: String,
    pub is_friendly: bool,
    pub home_team_id: i64,
    pub away_team_id: i64,
}

/// Live FM27 season scan snapshot with current date, months, and discovered fixtures.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BridgeSeasonScan {
    pub current_date: String,
    pub season_months: Vec<String>,
    pub fixtures: Vec<BridgeSeasonFixture>,
    pub is_complete: bool,
}

/// Origin of a `TrainingScheduleTemplate`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScheduleTemplateSource {
    FmCustom,
    FmBuiltin,
    AppPreset,
    ImportedJson,
}

/// Weekly training schedule template (FM native schedule, app meta preset, or imported JSON).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingScheduleTemplate {
    pub id: String,
    pub name: String,
    pub category: String,
    pub source: ScheduleTemplateSource,
    #[serde(default)]
    pub fm_schedule: Option<BridgeFmSchedule>,
    #[serde(default)]
    pub grid: Option<[[i32; 3]; 7]>,
    #[serde(default)]
    pub recommended_mode: Option<ScheduleMode>,
}

/// Mapping from weekly fixture density mode to chosen schedule template ID, plus optional
/// per-week overrides keyed by Monday `"YYYY-MM-DD"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeasonScheduleRules {
    pub pre_season: String,
    pub no_match: String,
    pub one_match: String,
    pub two_matches: String,
    #[serde(default)]
    pub week_overrides: BTreeMap<String, String>,
    /// Pick each week's schedule from Freedom78's 44-schedule season blueprint when those schedules
    /// are loaded in FM; the per-mode rules above cover weeks the blueprint has no schedule for.
    pub freedom78_blueprint: bool,
}

impl Default for SeasonScheduleRules {
    fn default() -> Self {
        Self {
            pre_season: "preset:meta_preseason".to_string(),
            no_match: "preset:meta_nomatch".to_string(),
            one_match: "preset:meta_1match".to_string(),
            two_matches: "preset:meta_2matches".to_string(),
            week_overrides: BTreeMap::new(),
            freedom78_blueprint: true,
        }
    }
}

impl SeasonScheduleRules {
    /// Return the configured schedule template ID for the given `ScheduleMode`.
    pub fn get(&self, mode: ScheduleMode) -> &str {
        match mode {
            ScheduleMode::PreSeason => &self.pre_season,
            ScheduleMode::NoMatch => &self.no_match,
            ScheduleMode::OneMatch => &self.one_match,
            ScheduleMode::TwoMatches => &self.two_matches,
        }
    }

    /// Update the configured schedule template ID for the given `ScheduleMode`.
    pub fn set(&mut self, mode: ScheduleMode, id: String) {
        match mode {
            ScheduleMode::PreSeason => self.pre_season = id,
            ScheduleMode::NoMatch => self.no_match = id,
            ScheduleMode::OneMatch => self.one_match = id,
            ScheduleMode::TwoMatches => self.two_matches = id,
        }
    }

    /// Return the per-week override template ID for `week_start` (`"YYYY-MM-DD"`), if set.
    pub fn override_for_week(&self, week_start: &str) -> Option<&str> {
        self.week_overrides.get(week_start).map(String::as_str)
    }

    /// Set a per-week template ID override for `week_start` (`"YYYY-MM-DD"`).
    pub fn set_week_override(&mut self, week_start: String, template_id: String) {
        self.week_overrides.insert(week_start, template_id);
    }

    /// Clear any per-week template ID override for `week_start`.
    pub fn clear_week_override(&mut self, week_start: &str) {
        self.week_overrides.remove(week_start);
    }

    /// Clear all per-week template ID overrides.
    pub fn clear_all_week_overrides(&mut self) {
        self.week_overrides.clear();
    }
}

/// Planned schedule assignment for a single Monday-to-Sunday week of the season.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeasonWeekPlan {
    pub week_start: String,
    pub week_end: String,
    pub mode: ScheduleMode,
    pub match_dates: Vec<String>,
    pub match_labels: Vec<String>,
    pub template_id: String,
    pub template_name: String,
    pub uses_native_fm_schedule: bool,
    #[serde(default)]
    pub is_overridden: bool,
}

/// Summary of applying planned season schedules through the FM27 bridge.
/// `weeks_applied` counts only weeks whose read-back confirmed the change.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BridgeSeasonApplySummary {
    pub weeks_planned: usize,
    pub weeks_applied: usize,
    /// Weeks that already had the planned schedule (nothing sent).
    pub weeks_unchanged: usize,
    /// Weeks FM does not let the manager edit (past weeks, locked rest weeks).
    pub weeks_locked: usize,
    pub weeks_skipped: usize,
    pub slot_edits_applied: usize,
    pub errors: Vec<String>,
}

/// One live FM27 training week, read through the bindings tree for any date (plugin >= 0.4.4).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BridgeTrainingWeek {
    /// Monday `"YYYY-MM-DD"`.
    pub monday: String,
    /// False past FM's plannable horizon.
    pub in_horizon: bool,
    pub editable: bool,
    pub schedule_id: Option<i64>,
    pub schedule_name: String,
    /// `Some(false)` when training is delegated to staff; `None` when FM did not expose the control record.
    pub human_controlled: Option<bool>,
}

impl BridgeTrainingWeek {
    /// Whether the week already runs `sched`. Custom and built-in schedules can share a UID,
    /// so a readable week name must agree; built-in list names carry a " (N matches)" suffix
    /// the week name lacks.
    pub fn has_schedule(&self, sched: &BridgeFmSchedule) -> bool {
        let week = self.schedule_name.trim().to_lowercase();
        if week.is_empty() {
            return self.schedule_id == Some(sched.uid);
        }
        let name = sched.name.trim().to_lowercase();
        let same_name = name == week
            || name
                .strip_prefix(&week)
                .is_some_and(|rest| rest.starts_with(" ("));
        same_name && self.schedule_id.is_none_or(|id| id == sched.uid)
    }
}

/// Summary of batch-importing `.fmf` custom training schedules via FM27's Load dialog.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeFmfImportSummary {
    pub found_files: usize,
    pub imported: usize,
    pub skipped_existing: usize,
    pub failed: usize,
    pub imported_names: Vec<String>,
    pub errors: Vec<String>,
}

