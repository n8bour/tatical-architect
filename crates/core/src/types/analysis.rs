use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ============================================================================
// Engine: Scoring, Audit, Suggestions, Training, Insights, Synergy, FMF
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoleFit {
    pub score: u8,
    pub coverage: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoleCandidate {
    pub role_id: &'static str,
    pub score: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Crit,
    Warn,
    Info,
    Good,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AuditCat {
    #[serde(rename = "IP")]
    Ip,
    #[serde(rename = "OOP")]
    Oop,
    #[serde(rename = "Coerência")]
    Coherence,
    #[serde(rename = "Complexidade")]
    Complexity,
    #[serde(rename = "Plantel")]
    Squad,
}

impl AuditCat {
    pub const fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Ip, _) => "IP",
            (Self::Oop, _) => "OOP",
            (Self::Coherence, Lang::Pt) => "Coerência",
            (Self::Coherence, Lang::En) => "Coherence",
            (Self::Complexity, Lang::Pt) => "Complexidade",
            (Self::Complexity, Lang::En) => "Complexity",
            (Self::Squad, Lang::Pt) => "Plantel",
            (Self::Squad, Lang::En) => "Squad",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditFinding {
    pub cat: AuditCat,
    pub sev: Severity,
    pub title: String,
    pub text: String,
    pub fix: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComplexityReport {
    pub cx: f32,
    pub level: String,
    pub parts: Vec<(String, f32)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditReport {
    pub findings: Vec<AuditFinding>,
    pub scores: BTreeMap<AuditCat, u8>,
    pub overall: u8,
    pub complexity: ComplexityReport,
    pub cap: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TacticSuggestionSlot {
    pub ip_code: String,
    pub ip_role: String,
    pub player_id: Option<String>,
    pub player_name: Option<String>,
    pub score: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TacticSuggestion {
    pub template_id: &'static str,
    pub tactic: Tactic,
    pub xi_avg: u8,
    pub depth: u8,
    pub fit: u8,
    pub audit: AuditReport,
    pub total: u8,
    pub weakest: Vec<TacticSuggestionSlot>,
    pub strongest: Vec<TacticSuggestionSlot>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrainingAreaPriority {
    pub key: &'static str,
    pub weight: usize,
    pub why: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrainingIndiv {
    pub player_id: String,
    pub player_name: String,
    pub slot: String,
    pub role_id: &'static str,
    pub si: u8,
    pub so: u8,
    pub weak: Vec<(Attr, u8)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrainingPlan {
    pub areas: Vec<TrainingAreaPriority>,
    pub indiv: Vec<TrainingIndiv>,
    pub mentors: Vec<String>,
    pub youth: Vec<String>,
    pub cohesion: bool,
}

/// Weekly fixture density / season phase used by the training optimizer.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ScheduleMode {
    PreSeason,
    #[default]
    OneMatch,
    TwoMatches,
    NoMatch,
}

/// FM27 individual training intensity setting.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrainingIntensity {
    Automatic,
    Half,
    Normal,
    Double,
    NoPitchOrGym,
}

impl TrainingIntensity {
    pub const fn fm_id(self) -> i32 {
        match self {
            Self::Automatic => -1,
            Self::Half => 0,
            Self::Normal => 1,
            Self::Double => 2,
            Self::NoPitchOrGym => 9,
        }
    }

    pub const fn fm_label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Half => "Half Intensity",
            Self::Normal => "Normal Intensity",
            Self::Double => "Double Intensity",
            Self::NoPitchOrGym => "No pitch or gym work",
        }
    }
}

/// Static specification of an FM27 Additional Focus training pack.
#[derive(Copy, Clone, Debug)]
pub struct AdditionalFocusSpec {
    pub id: i32,
    pub en: &'static str,
    pub pt: &'static str,
    pub attrs: &'static [Attr],
}

/// Static specification of an FM27 calendar training session.
#[derive(Copy, Clone, Debug)]
pub struct TrainingSessionSpec {
    pub id: i32,
    pub category: i32,
    pub en: &'static str,
    pub pt: &'static str,
}

/// Individual training recommendation for one squad player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndividualTrainingRec {
    pub player_id: String,
    pub player_name: String,
    pub is_starter: bool,
    pub slot_code: String,
    pub ip_role_id: &'static str,
    pub oop_role_id: &'static str,
    pub oop_training_id: i32,
    pub oop_training_label: &'static str,
    pub focus_id: i32,
    pub focus_en: &'static str,
    pub focus_pt: &'static str,
    /// Attributes to watch while this focus is set, with the player's current values.
    pub focus_attrs: Vec<(Attr, u8)>,
    pub intensity: TrainingIntensity,
    /// Why this focus now, and what makes it change.
    pub reason: String,
    /// Age-gated youth development guidance (EBFM / Cleon: 15–17 training vs 18+ 90-min starts).
    pub dev_advice: Option<String>,
    /// What the player complained about in FM and what changed because of it.
    pub feedback_note: Option<String>,
}

impl IndividualTrainingRec {
    pub fn set_focus(
        &mut self,
        spec: &'static AdditionalFocusSpec,
        attrs: Vec<(Attr, u8)>,
        reason: String,
    ) {
        self.focus_id = spec.id;
        self.focus_en = spec.en;
        self.focus_pt = spec.pt;
        self.focus_attrs = attrs;
        self.reason = reason;
    }
}

/// FM27 Rest/Condition intensity tier rule (`tier` 0..=4 from Very Low to Peak).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestConditionRule {
    pub tier: i32,
    pub intensity_id: i32,
    pub intensity_label: &'static str,
    pub reason: String,
}

/// One player assigned to a recommended mentoring group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentoringMember {
    pub player_id: String,
    pub player_name: String,
    pub is_mentor: bool,
    pub age: u8,
    pub prof: Option<u8>,
    pub det: Option<u8>,
}

/// Recommended mentoring group of 3-5 players by tactical unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentoringGroupRec {
    pub name: String,
    pub unit: &'static str,
    pub members: Vec<MentoringMember>,
    pub reason: String,
}

/// One day (`0..7`, Mon..Sun) in the optimized weekly training schedule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeeklyDayPlan {
    pub day_idx: usize,
    pub sessions: [i32; 3],
}

/// Complete FM27 training optimization plan for squad, schedule, rest, and mentoring.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptimizedTrainingPlan {
    pub mode: ScheduleMode,
    pub areas: Vec<TrainingAreaPriority>,
    pub week: Vec<WeeklyDayPlan>,
    pub rest_rules: Vec<RestConditionRule>,
    pub individual: Vec<IndividualTrainingRec>,
    pub mentoring_groups: Vec<MentoringGroupRec>,
    pub unsafe_mentors: Vec<String>,
    pub cohesion_needed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PiRecommendation {
    pub pi: &'static str,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BenchCandidate {
    pub player_id: String,
    pub player_name: String,
    pub age: Option<f32>,
    pub score: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SlotBench {
    pub bench: Option<BenchCandidate>,
    pub succ: Option<BenchCandidate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XiMember {
    pub player_id: String,
    pub player_name: String,
    pub code: String,
    pub group: PosGroup,
    pub side: Side,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpponentSector {
    pub key: &'static str,
    pub name_pt: &'static str,
    pub dir: &'static str,
    pub them_val: Option<f32>,
    pub us_val: Option<f32>,
    pub diff: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpponentPlanItem {
    pub ti: &'static str,
    pub value: usize,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpponentDanger {
    pub player_id: String,
    pub player_name: String,
    pub code: String,
    pub threat: f32,
    pub ois: Vec<&'static str>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpponentReport {
    pub them: Vec<XiMember>,
    pub us: Vec<XiMember>,
    pub sectors: Vec<OpponentSector>,
    pub plan: Vec<OpponentPlanItem>,
    pub strengths: Vec<OpponentSector>,
    pub weaknesses: Vec<OpponentSector>,
    pub dangers: Vec<OpponentDanger>,
    pub oi_notes: Vec<String>,
    pub club: Option<String>,
    pub own: OwnTeam,
}

/// The user's side of the match-up: averages of the XI and how the formation covers the flanks.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnTeam {
    pub back_passing: Option<f32>,
    pub long_shots: Option<f32>,
    pub energy: Option<f32>,
    pub cb_pace: Option<f32>,
    /// The attackers match their centre-backs for pace or in the air.
    pub beats_cbs: Option<bool>,
    /// The wide attackers match their full-backs.
    pub beats_fbs: Option<bool>,
    pub left: OwnFlank,
    pub right: OwnFlank,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OwnFlank {
    /// Wide players the in-possession formation puts on this side.
    pub players: usize,
    pub attack: Option<f32>,
    /// Name of the best attacker on this side.
    pub best: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CornerTaker {
    pub player_id: String,
    pub player_name: String,
    pub code: String,
    pub swing: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetPieceTaker {
    pub player_id: String,
    pub player_name: String,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetPieceRole {
    pub key: String,
    pub label: String,
    pub player_id: String,
    pub player_name: String,
    pub code: String,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetPieceTip {
    pub ti: Option<&'static str>,
    pub value: Option<usize>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SetPiecePlan {
    pub xi: Vec<XiMember>,
    pub corner_right: CornerTaker,
    pub corner_left: CornerTaker,
    pub fk_direct: Option<SetPieceTaker>,
    pub fk_cross: Option<SetPieceTaker>,
    pub pens: Vec<SetPieceTaker>,
    pub long_throw: Option<SetPieceTaker>,
    pub caps: Vec<SetPieceTaker>,
    pub attack: Vec<SetPieceRole>,
    pub defend: Vec<SetPieceRole>,
    pub system: String,
    pub their_air: Vec<(String, f32)>,
    pub tips: Vec<SetPieceTip>,
    pub air_top: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SynergyPhase {
    Build,
    Att,
    Def,
    Trans,
}

impl SynergyPhase {
    pub const ALL: [SynergyPhase; 4] = [Self::Build, Self::Att, Self::Def, Self::Trans];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SynergyLinkType {
    Build,
    Chain,
    Cross,
    Front,
    Flank,
    Press,
    FlankDef,
    Counter,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SynergyLink {
    pub link_type: SynergyLinkType,
    pub phase: SynergyPhase,
    pub from_code: String,
    pub to_code: String,
    pub from_label: String,
    pub to_label: String,
    pub value: f32,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SynergyIssue {
    pub key: String,
    pub phase: SynergyPhase,
    pub text: String,
    pub fix: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SynergyPhaseScore {
    pub score: u8,
    pub parts: BTreeMap<String, u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SynergyReport {
    pub score: u8,
    pub phases: BTreeMap<SynergyPhase, SynergyPhaseScore>,
    pub parts: BTreeMap<String, u8>,
    pub att_score: u8,
    pub links: Vec<SynergyLink>,
    pub issues: Vec<SynergyIssue>,
    pub creators: usize,
    pub box_n: usize,
    pub out_n: usize,
    pub rd_n: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FmfSection {
    pub tag: String,
    pub name: String,
    pub off: usize,
    pub start: usize,
    pub len: usize,
    pub kind: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FmfBlock {
    pub off: usize,
    pub size: usize,
    pub cipher: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FmfContainer {
    pub recognized: bool,
    pub sections: Vec<FmfSection>,
    pub blocks: Vec<FmfBlock>,
    pub largest: Option<FmfBlock>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FmfStream {
    pub off: usize,
    pub fmt: &'static str,
    pub len: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FmfMatches {
    pub roles: Vec<String>,
    pub formations: Vec<String>,
    pub instructions: Vec<String>,
    pub mentality: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FmfInspectReport {
    pub name: String,
    pub size: usize,
    pub head: String,
    pub head_ascii: String,
    pub entropy: f32,
    pub streams: Vec<FmfStream>,
    pub magic: Vec<String>,
    pub strings: Vec<String>,
    pub matches: FmfMatches,
    pub decoded: bool,
    pub container: FmfContainer,
}

