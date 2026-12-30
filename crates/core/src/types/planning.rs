use super::*;
use crate::planning::{Growth, ScoutBaseline};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

// ============================================================================
// Planning: Tactic Generator, Game States, Scouting DB
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Expectation {
    Title,
    Top,
    #[default]
    Mid,
    Low,
}

impl Expectation {
    pub const ALL: [Expectation; 4] = [Self::Title, Self::Top, Self::Mid, Self::Low];

    pub const fn mentality(self) -> Mentality {
        match self {
            Self::Title | Self::Top => Mentality::Positive,
            Self::Mid => Mentality::Balanced,
            Self::Low => Mentality::Cautious,
        }
    }

    pub const fn press_bias(self) -> f32 {
        match self {
            Self::Title => 1.0,
            Self::Top => 0.5,
            Self::Mid => 0.0,
            Self::Low => -1.0,
        }
    }

    pub const fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Title, Lang::Pt) => "Candidato ao título",
            (Self::Title, Lang::En) => "Title contender",
            (Self::Top, Lang::Pt) => "Lugares de cima",
            (Self::Top, Lang::En) => "Top half / Europe",
            (Self::Mid, Lang::Pt) => "Meio da tabela",
            (Self::Mid, Lang::En) => "Mid-table",
            (Self::Low, Lang::Pt) => "Fuga à descida",
            (Self::Low, Lang::En) => "Relegation battle",
        }
    }
}

/// Out-of-possession game plan the generator builds around. `Auto` lets the squad decide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlanStyle {
    #[default]
    Auto,
    /// Camping / high block: high line, high press, counter-press; pins the opponent back.
    HighBlock,
    /// Hold the line / shifting block: higher line, deeper compact block, regroup.
    ShiftingBlock,
    /// Maddux (@GRMFM) cautious possession: Cautious mentality, shorter passing, high press + Trap Inside + Stop Crosses, specialized OOP DM.
    ControlledPossession,
}

impl PlanStyle {
    pub const ALL: [PlanStyle; 4] = [
        Self::Auto,
        Self::HighBlock,
        Self::ShiftingBlock,
        Self::ControlledPossession,
    ];

    /// Out-of-possession shapes allowed for this plan (`None` = any).
    pub const fn oop_shapes(self) -> Option<&'static [&'static str]> {
        match self {
            Self::Auto => None,
            Self::HighBlock => Some(&["4-2-3-1 Wide", "4-2-3-1 DM Wide", "4-2-4 DM Wide"]),
            Self::ShiftingBlock => Some(&["4-4-2", "4-4-2 DM Wide", "4-1-4-1 DM Wide", "5-4-1"]),
            Self::ControlledPossession => {
                Some(&["4-3-3 DM Wide", "4-1-4-1 DM Wide", "4-2-3-1 DM Wide"])
            }
        }
    }

    pub const fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Auto, Lang::Pt) => "Automático",
            (Self::Auto, Lang::En) => "Automatic",
            (Self::HighBlock, Lang::Pt) => "Bloco alto (acampar)",
            (Self::HighBlock, Lang::En) => "High block (camping)",
            (Self::ShiftingBlock, Lang::Pt) => "Segurar a linha (bloco compacto)",
            (Self::ShiftingBlock, Lang::En) => "Hold the line (shifting block)",
            (Self::ControlledPossession, Lang::Pt) => "Posse controlada (Cautious)",
            (Self::ControlledPossession, Lang::En) => "Controlled possession (Cautious)",
        }
    }
}

/// How `role_score` rates a player for a role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FitMode {
    /// Plain weighted attribute average (key x2, preferred x1).
    #[default]
    Pure,
    /// Pure average plus the FM27 match-engine bonus (Pace/Acceleration etc. weigh more).
    Me,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeagueSource {
    /// Live domestic league table extracted from `fmsave.Save.league_tables()`.
    SaveTable,
    /// Pre-season domestic club list extracted from `fmsave.Save.fixtures()`.
    SaveFixtures,
    /// Estimated same-nation tier peer band computed from `club_reputation` and top-12 CA.
    #[default]
    PeerBand,
}

impl LeagueSource {
    pub const fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::SaveTable, Lang::Pt) => "Tabela do save",
            (Self::SaveTable, Lang::En) => "Save table",
            (Self::SaveFixtures, Lang::Pt) => "Calendário (pré-época)",
            (Self::SaveFixtures, Lang::En) => "Pre-season fixtures",
            (Self::PeerBand, Lang::Pt) => "Escalão estimado",
            (Self::PeerBand, Lang::En) => "Tier estimate",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveLeagueClub {
    pub club_uid: String,
    pub club_name: String,
    pub position: Option<u16>,
    pub played: u16,
    pub points: i16,
    pub goals_for: u16,
    pub goals_against: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveLeague {
    pub competition_id: Option<i64>,
    pub name: String,
    pub source: LeagueSource,
    pub objective: Option<String>,
    pub clubs: Vec<SaveLeagueClub>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RelativeStrength {
    Dominant,
    Strong,
    #[default]
    Mid,
    Underdog,
}

impl RelativeStrength {
    pub const fn suggested_expectation(self) -> Expectation {
        match self {
            Self::Dominant => Expectation::Title,
            Self::Strong => Expectation::Top,
            Self::Mid => Expectation::Mid,
            Self::Underdog => Expectation::Low,
        }
    }

    pub const fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Dominant, Lang::Pt) => "Dominante",
            (Self::Dominant, Lang::En) => "Dominant",
            (Self::Strong, Lang::Pt) => "Forte",
            (Self::Strong, Lang::En) => "Strong",
            (Self::Mid, Lang::Pt) => "Equilibrado",
            (Self::Mid, Lang::En) => "Mid-table",
            (Self::Underdog, Lang::Pt) => "Outsider",
            (Self::Underdog, Lang::En) => "Underdog",
        }
    }
}

/// League-level attribute benchmarks and relative squad strength derived from the save DB.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeagueContext {
    pub name: String,
    pub source: LeagueSource,
    pub club_count: usize,
    pub strength_rank: usize,
    pub table_position: Option<u16>,
    pub table_played: u16,
    pub our_ca: f32,
    pub league_avg_ca: f32,
    pub strength_pct: u8,
    pub strength: RelativeStrength,
    pub board_expect: Option<Expectation>,
    pub league_pace: f32,
    pub league_fw_pace: f32,
    pub league_cb_pace: f32,
    pub league_cb_air: f32,
    pub league_st_air: f32,
    pub league_tech: f32,
    pub league_energy: f32,
    pub league_dri: f32,
    pub league_iq: f32,
    pub league_stamina: f32,
    pub league_gk_shot: f32,
    pub league_def: f32,
    /// `engine::season_points::attribute_points` of an average league starter, by `PosGroup` index.
    #[serde(default)]
    pub starter_points: Option<[f32; PosGroup::COUNT]>,
}

impl LeagueContext {
    pub fn ca_delta(&self) -> f32 {
        self.our_ca - self.league_avg_ca
    }

    pub fn suggested_expectation(&self) -> Expectation {
        self.strength.suggested_expectation()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GeneratorConfig {
    pub expect: Expectation,
    pub must: Vec<String>,
    pub youth: Vec<String>,
    pub star: Option<String>,
    pub depth: usize,
    pub use_synergy: bool,
    pub style: PlanStyle,
    pub fit_mode: FitMode,
    /// Penalise wide players whose preferred foot doesn't suit the role's side (see `foot_factor`).
    pub weak_foot_flanks: bool,
    /// Optional league benchmark & relative squad strength from the `.fm` save.
    #[serde(default)]
    pub league: Option<LeagueContext>,
    /// The tactic in use, to count what a switch makes the squad relearn.
    #[serde(default)]
    pub current: Option<Tactic>,
    /// Player IDs temporarily unavailable (e.g., long-term injuries or suspensions).
    #[serde(default)]
    pub exclude: Vec<String>,
    /// Whether B / Reserve / Youth players (`team_slot > 0`) are eligible for generation.
    #[serde(default)]
    pub include_reserves: bool,
}

impl Default for GeneratorConfig {
    fn default() -> Self {
        Self {
            expect: Expectation::Mid,
            must: Vec::new(),
            youth: Vec::new(),
            star: None,
            depth: 16,
            use_synergy: true,
            style: PlanStyle::Auto,
            fit_mode: FitMode::Pure,
            weak_foot_flanks: true,
            league: None,
            current: None,
            exclude: Vec::new(),
            include_reserves: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenProgress {
    pub done: usize,
    pub total: usize,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedCandidate {
    pub tactic: Tactic,
    pub ip_form: String,
    pub oop_form: String,
    pub fit_avg: u8,
    pub balance: u8,
    pub syn: u8,
    pub total: u8,
    pub score_v: f64,
    /// Estimated league points a season this XI is worth over an average league XI in the same
    /// shape. Only in the match-engine role fit.
    #[serde(default)]
    pub xi_points: Option<f64>,
    pub reasons: BTreeMap<String, String>,
    /// Localised reasons for each applied player instruction, keyed by `slot.ip_code`.
    #[serde(default)]
    pub pi_reasons: BTreeMap<String, Vec<(String, String)>>,
    pub ment_why: String,
    #[serde(default)]
    pub plan_summary: String,
    pub audit: AuditReport,
    pub synergy: SynergyReport,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratorResult {
    pub main: GeneratedCandidate,
    pub alts: Vec<GeneratedCandidate>,
    pub considered: usize,
    pub optimised: usize,
    pub expect: Expectation,
    #[serde(default)]
    pub league: Option<LeagueContext>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DepthSlot {
    pub code: String,
    pub list: Vec<BenchCandidate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeakSpot {
    pub code: String,
    pub role_id: &'static str,
    pub player_id: Option<String>,
    pub player_name: Option<String>,
    pub score: u8,
    pub alt: u8,
    pub lack: Vec<Attr>,
    pub urgent: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameStateKind {
    #[default]
    Chase,
    Protect,
    AwayStrong,
    AwayEqual,
    HomeWeak,
}

impl GameStateKind {
    pub const ALL: [GameStateKind; 5] = [
        Self::Chase,
        Self::Protect,
        Self::AwayStrong,
        Self::AwayEqual,
        Self::HomeWeak,
    ];

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Chase => "⚡",
            Self::Protect => "🛡",
            Self::AwayStrong => "⛰",
            Self::AwayEqual => "⚖",
            Self::HomeWeak => "🏟",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameIntent {
    pub att: u8,
    pub sec: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GamePlanChangeKind {
    Ment,
    Ti,
    Role,
    Pi,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GamePlanChange {
    pub kind: GamePlanChangeKind,
    pub key: Option<String>,
    pub phase: Option<Phase>,
    pub code: Option<String>,
    pub player: Option<String>,
    pub label: String,
    pub from: String,
    pub to: String,
    pub removed: bool,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GamePlanSub {
    pub out_name: String,
    pub in_name: String,
    pub code: String,
    pub role: String,
    pub why: String,
    pub gain: f32,
}

/// A Tactical Tweak suggested by a game plan, with what it would change on the plan's tactic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GamePlanTweak {
    pub name: String,
    pub why: String,
    /// Localised advice from engine tests.
    pub when: String,
    /// `"Instruction: from → to"` lines; empty when the card lists nothing the app models.
    pub effect: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GamePlanOi {
    pub player: String,
    pub code: String,
    pub ois: Vec<String>,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GamePlan {
    pub kind: GameStateKind,
    pub title: String,
    pub desc: String,
    pub tactic: Tactic,
    pub changes: Vec<GamePlanChange>,
    pub tweaks: Vec<GamePlanTweak>,
    pub subs: Vec<GamePlanSub>,
    pub ois: Vec<GamePlanOi>,
    pub notes: Vec<String>,
    pub before: SynergyReport,
    pub after: SynergyReport,
    pub intent_before: GameIntent,
    pub intent_after: GameIntent,
    pub audit_before: AuditReport,
    pub audit_after: AuditReport,
}

// ---------------- Scouting (100k+ players compact representation) ----------------

/// 8 personality columns in fmsave exports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScoutPers {
    Ambition = 0,
    Professionalism = 1,
    Pressure = 2,
    Loyalty = 3,
    Temperament = 4,
    Adaptability = 5,
    Sportsmanship = 6,
    Controversy = 7,
}

impl ScoutPers {
    pub const COUNT: usize = 8;
    pub const NAMES: [&'static str; Self::COUNT] = [
        "ambition",
        "professionalism",
        "pressure",
        "loyalty",
        "temperament",
        "adaptability",
        "sportsmanship",
        "controversy",
    ];
}

/// 5 hidden attributes in fmsave exports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScoutHid {
    Cons = 0,
    Imp = 1,
    Inj = 2,
    Vers = 3,
    Dirt = 4,
}

impl ScoutHid {
    pub const COUNT: usize = 5;
    pub const KEYS: [&'static str; Self::COUNT] = ["cons", "imp", "inj", "vers", "dirt"];
}

/// 14 FM position proficiency columns in fmsave exports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScoutPosKey {
    Gk = 0,
    Dl = 1,
    Dc = 2,
    Dr = 3,
    Dm = 4,
    Ml = 5,
    Mc = 6,
    Mr = 7,
    Aml = 8,
    Amc = 9,
    Amr = 10,
    Stc = 11,
    Wbl = 12,
    Wbr = 13,
}

impl ScoutPosKey {
    pub const COUNT: usize = 14;
    pub const NAMES: [&'static str; Self::COUNT] = [
        "gk", "dl", "dc", "dr", "dm", "ml", "mc", "mr", "aml", "amc", "amr", "stc", "wbl", "wbr",
    ];
    /// Every key in index order (matches `NAMES` and `ScoutPlayer::pos_r`).
    pub const ALL: [Self; Self::COUNT] = [
        Self::Gk,
        Self::Dl,
        Self::Dc,
        Self::Dr,
        Self::Dm,
        Self::Ml,
        Self::Mc,
        Self::Mr,
        Self::Aml,
        Self::Amc,
        Self::Amr,
        Self::Stc,
        Self::Wbl,
        Self::Wbr,
    ];

    pub const fn group_and_side(self) -> (PosGroup, Option<Side>) {
        match self {
            Self::Gk => (PosGroup::Gk, None),
            Self::Dl => (PosGroup::DLr, Some(Side::L)),
            Self::Dc => (PosGroup::Dc, None),
            Self::Dr => (PosGroup::DLr, Some(Side::R)),
            Self::Dm => (PosGroup::Dm, None),
            Self::Ml => (PosGroup::MLr, Some(Side::L)),
            Self::Mc => (PosGroup::Mc, None),
            Self::Mr => (PosGroup::MLr, Some(Side::R)),
            Self::Aml => (PosGroup::AmLr, Some(Side::L)),
            Self::Amc => (PosGroup::Amc, None),
            Self::Amr => (PosGroup::AmLr, Some(Side::R)),
            Self::Stc => (PosGroup::St, None),
            Self::Wbl => (PosGroup::WbLr, Some(Side::L)),
            Self::Wbr => (PosGroup::WbLr, Some(Side::R)),
        }
    }
}

mod serde_attr_array {
    use super::Attr;
    use serde::de::{SeqAccess, Visitor};
    use serde::ser::SerializeTuple;
    use serde::{Deserializer, Serializer};
    use std::fmt;

    pub fn serialize<S>(arr: &[u8; Attr::COUNT], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut tup = serializer.serialize_tuple(Attr::COUNT)?;
        for &b in arr.iter() {
            tup.serialize_element(&b)?;
        }
        tup.end()
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<[u8; Attr::COUNT], D::Error>
    where
        D: Deserializer<'de>,
    {
        struct AttrArrayVisitor;

        impl<'de> Visitor<'de> for AttrArrayVisitor {
            type Value = [u8; Attr::COUNT];

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "an array of {} bytes", Attr::COUNT)
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut arr = [0u8; Attr::COUNT];
                for (idx, slot) in arr.iter_mut().enumerate() {
                    *slot = seq
                        .next_element()?
                        .ok_or_else(|| serde::de::Error::invalid_length(idx, &self))?;
                }
                Ok(arr)
            }
        }

        deserializer.deserialize_tuple(Attr::COUNT, AttrArrayVisitor)
    }
}

/// Minimum-fee release clauses of a player's contract, by who may trigger them.
/// Relegation / non-promotion releases are conditional and not stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseClauses {
    pub general: Option<i64>,
    pub domestic: Option<i64>,
    pub domestic_higher: Option<i64>,
    pub foreign: Option<i64>,
}

/// Compact player record for full-save scouting databases (100k+ rows).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoutPlayer {
    pub id: String,
    pub uid: Option<String>,
    pub uniq: Option<String>,
    pub name: String,
    pub name_lower: String,
    pub age: Option<u16>,
    pub nat: Option<i32>,
    pub height: Option<u16>,
    pub ca: Option<u16>,
    pub pa: Option<u16>,
    pub pa_range: Option<[u16; 2]>,
    pub rep: Option<i32>,
    pub wrep: Option<i32>,
    pub club: String,
    pub club_lower: String,
    pub club_uid: String,
    pub club_nat: Option<i32>,
    pub club_rep: Option<i32>,
    pub loan: bool,
    pub loan_from: String,
    pub value: Option<i64>,
    pub wage: Option<i64>,
    /// Boxed: most players carry no release clause, so `None` stays one pointer wide.
    pub release: Option<Box<ReleaseClauses>>,
    pub end: String,
    pub status: String,
    pub foot: Option<Foot>,
    pub lf: Option<u8>,
    pub rf: Option<u8>,
    /// 0 means absent; 1..=20 is the FM attribute value.
    #[serde(with = "serde_attr_array")]
    pub attrs: [u8; Attr::COUNT],
    /// 0 means absent; 1..=20 is the FM position proficiency.
    pub pos_r: [u8; ScoutPosKey::COUNT],
    /// Bitmask of accomplished/natural (`>= 15`) `PosGroup::bit()` and `PosGroup::side_bit()`.
    pub pos_mask: u32,
    /// Bitmask of natural (`>= 18`) `PosGroup::bit()`.
    pub nat_pos_mask: u16,
    pub pos_raw: String,
    /// 0 means absent; 1..=20 for the 8 personality dimensions.
    pub pers: [u8; ScoutPers::COUNT],
    /// 0 means absent; 1..=20 for the 5 hidden attributes.
    pub hid: [u8; ScoutHid::COUNT],
}

impl ScoutPlayer {
    #[inline]
    pub fn pers_val(&self, p: ScoutPers) -> Option<u8> {
        let v = self.pers[p as usize];
        (v > 0).then_some(v)
    }

    #[inline]
    pub fn hid_val(&self, h: ScoutHid) -> Option<u8> {
        let v = self.hid[h as usize];
        (v > 0).then_some(v)
    }

    #[inline]
    pub fn has_nat_group(&self, group: PosGroup) -> bool {
        (self.nat_pos_mask & (group.bit() as u16)) != 0
    }

    /// Convert into a full `Player` (e.g. for player card modal or opponent squad injection).
    pub fn to_player(&self) -> Player {
        let mut a = BTreeMap::new();
        for attr in Attr::ALL {
            let v = self.attrs[attr.index()];
            if v > 0 {
                a.insert(attr, v as f32);
            }
        }
        let mut pos_r = BTreeMap::new();
        for (i, &name) in ScoutPosKey::NAMES.iter().enumerate() {
            if self.pos_r[i] > 0 {
                pos_r.insert(name.to_string(), self.pos_r[i] as f32);
            }
        }
        let mut pos = Vec::new();
        let mut nat_pos = Vec::new();
        for g in PosGroup::ALL {
            if self.has_pos_group(g) {
                pos.push(g.code().to_string());
                if g.is_wide_group() {
                    if self.has_pos_side(g, Side::L) {
                        pos.push(format!("{}:L", g.code()));
                    }
                    if self.has_pos_side(g, Side::R) {
                        pos.push(format!("{}:R", g.code()));
                    }
                }
            }
            if self.has_nat_group(g) {
                nat_pos.push(g.code().to_string());
            }
        }
        let mut pers = BTreeMap::new();
        for (i, &name) in ScoutPers::NAMES.iter().enumerate() {
            if self.pers[i] > 0 {
                pers.insert(name.to_string(), self.pers[i] as f32);
            }
        }
        let mut hid = BTreeMap::new();
        for (i, &key) in ScoutHid::KEYS.iter().enumerate() {
            if self.hid[i] > 0 {
                hid.insert(key.to_string(), self.hid[i] as f32);
            }
        }
        Player {
            id: self.id.clone(),
            name: self.name.clone(),
            pos,
            pos_raw: self.pos_raw.clone(),
            age: self.age.map(|v| v as f32),
            a,
            meta: PlayerMeta {
                uid: self.uniq.clone().or_else(|| self.uid.clone()),
                club: (!self.club.is_empty()).then(|| self.club.clone()),
                foot: self.foot.map(|f| f.en_label().to_string()),
                height: self.height.map(|h| h.to_string()),
                ca: self.ca.map(|v| v.to_string()),
                pa: self.pa.map(|v| v.to_string()),
                ..PlayerMeta::default()
            },
            pos_r,
            ca: self.ca.map(|v| v as f32),
            pa: self.pa.map(|v| v as f32),
            pa_range: self.pa_range,
            pers,
            hid,
            value: self.value.map(|v| v as f64),
            wage: self.wage.map(|v| v as f64),
            end: (!self.end.is_empty()).then(|| self.end.clone()),
            status: (!self.status.is_empty()).then(|| self.status.clone()),
            rep: self.rep.map(|v| v as f32),
            wrep: self.wrep.map(|v| v as f32),
            club_rep: self.club_rep.map(|v| v as f32),
            club_nat: self.club_nat,
            height: self.height.map(|v| v as f32),
            lf: self.lf.map(|v| v as f32),
            rf: self.rf.map(|v| v as f32),
            foot: self.foot,
            loan: Some(self.loan),
            loan_from: (!self.loan_from.is_empty()).then(|| self.loan_from.clone()),
            nat: self.nat,
            uid: self.uid.clone(),
            uniq: self.uniq.clone(),
            club: (!self.club.is_empty()).then(|| self.club.clone()),
            nat_pos,
            stats: None,
            traits: Vec::new(),
            sharpness: None,
            team_slot: None,
        }
    }
}

impl AttrLookup for ScoutPlayer {
    #[inline]
    fn attr(&self, attr: Attr) -> Option<f32> {
        let v = self.attrs[attr.index()];
        (v > 0).then_some(v as f32)
    }

    #[inline]
    fn has_pos_group(&self, group: PosGroup) -> bool {
        (self.pos_mask & group.bit()) != 0
    }

    #[inline]
    fn has_pos_side(&self, group: PosGroup, side: Side) -> bool {
        match side {
            Side::C => self.has_pos_group(group),
            Side::L | Side::R => (self.pos_mask & group.side_bit(side)) != 0,
        }
    }

    #[inline]
    fn has_any_pos(&self) -> bool {
        self.pos_mask != 0
    }

    #[inline]
    fn is_only_gk(&self) -> bool {
        self.pos_mask == PosGroup::Gk.bit()
    }

    #[inline]
    fn foot_side(&self) -> Option<Foot> {
        self.foot
    }

    #[inline]
    fn height_cm(&self) -> Option<f32> {
        self.height.map(|v| v as f32)
    }

    #[inline]
    fn age_years(&self) -> Option<f32> {
        self.age.map(|v| v as f32)
    }

    #[inline]
    fn pos_rating(&self, group: PosGroup, side: Side) -> Option<f32> {
        ScoutPosKey::ALL.into_iter().find_map(|key| {
            let (g, s) = key.group_and_side();
            let same = g == group && s.is_none_or(|s| s == side);
            same.then(|| {
                let v = self.pos_r[key as usize];
                (v > 0).then_some(v as f32)
            })
            .flatten()
        })
    }
}

pub const SCOUT_DB_CACHE_MAGIC: [u8; 4] = *b"TASD";
pub const SCOUT_DB_CACHE_VERSION: u32 = 7;

/// The user's club's budgets in the latest month the save keeps for it, as stored (the game can
/// display them in another currency). Weekly amounts are per week.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClubBudget {
    /// Save `club_uid` of the managed club that owns this budget row.
    #[serde(default)]
    pub club_uid: Option<i64>,
    /// First day of the month the figures belong to (`YYYY-MM-DD`).
    pub month: String,
    /// What is left of the transfer budget; an overspent budget reads as 0.
    pub transfer_remaining: Option<i64>,
    /// The wage budget per week; `None` when the save holds no positive one.
    pub wage_budget: Option<i64>,
    /// The wages being paid per week.
    pub wage_payroll: Option<i64>,
}

impl ClubBudget {
    /// Weekly wage room left: the budget less the payroll (never negative).
    pub fn wage_headroom(&self) -> Option<i64> {
        Some(self.wage_budget?.saturating_sub(self.wage_payroll?).max(0))
    }
}

/// An open bid for one of the user's players, in the save's currency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaleOffer {
    /// `ScoutPlayer::uid`.
    pub player_uid: String,
    pub buyer_uid: String,
    pub buyer: String,
    pub fee: i64,
    /// Total of every instalment.
    pub instalments: i64,
    /// Payments that depend on appearances.
    pub conditional: i64,
    /// Sell-on clause in percent; 0 when there is none.
    pub sell_on: u8,
    /// The fee is agreed and he is discussing his contract.
    pub agreed: bool,
}

/// A sell-on clause of a player sold (or about to be) by the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SellOnWatch {
    /// FM unique id of the player, else his save id.
    pub player: String,
    pub name: String,
    pub seller_uid: String,
    pub buyer_uid: String,
    pub buyer: String,
    pub percent: u8,
    /// Game date he was first seen at the buyer; `None` until then.
    pub joined: Option<String>,
    /// Game date of the newest save that updated this clause.
    pub seen: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScoutDb {
    pub players: Vec<ScoutPlayer>,
    /// `None` when the save export has no budget for the user's club.
    pub club_budget: Option<ClubBudget>,
    /// Open bids for the user's players.
    pub offers: Vec<SaleOffer>,
    /// Managed club's domestic league membership & standings from the save, if resolved.
    #[serde(default)]
    pub league: Option<SaveLeague>,
    pub nations: HashMap<i32, String>,
    pub date: Option<String>,
    pub date_guess: bool,
    pub save: String,
    pub cached: bool,
    pub parse_ms: u64,
    pub columns: usize,
    pub attr_cols: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PosLevel {
    #[default]
    Acc,
    Nat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoanFilter {
    #[default]
    Any,
    Exclude,
    Only,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScoutSort {
    #[default]
    Ca,
    Pa,
    Age,
    Value,
    Wage,
    Likely,
    Role,
    Gain,
    Join,
    Name,
    End,
    /// ΔCA (ties ΔPA) against the baseline reading in `ScoutContext::baseline`.
    Growth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortDir {
    Asc,
    #[default]
    Desc,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ScoutAttrFilter {
    pub k: Option<Attr>,
    pub min: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScoutFilter {
    pub q: String,
    pub age_min: Option<u16>,
    pub age_max: Option<u16>,
    pub ca_min: Option<u16>,
    pub ca_max: Option<u16>,
    pub pa_min: Option<u16>,
    pub pa_max: Option<u16>,
    pub pos: Option<PosGroup>,
    pub pos_level: PosLevel,
    pub foot: Option<Foot>,
    pub nation: Option<i32>,
    pub club: String,
    pub league: Option<i32>,
    pub value_max: Option<i64>,
    pub wage_max: Option<i64>,
    pub end_months: Option<u16>,
    /// Only players whose release clause for my club is at most their value.
    pub clause_within_value: bool,
    pub free: bool,
    pub exclude_mine: bool,
    pub loan: LoanFilter,
    pub prof_min: Option<u8>,
    pub amb_min: Option<u8>,
    pub det_min: Option<u8>,
    pub cons_min: Option<u8>,
    pub imp_min: Option<u8>,
    pub inj_max: Option<u8>,
    pub height_min: Option<u16>,
    pub attrs: Vec<ScoutAttrFilter>,
    pub role: Option<String>,
    pub role_min: Option<u8>,
    pub likely_min: Option<u8>,
    pub club_rep_max: Option<i32>,
    pub join_min: Option<u8>,
    pub sort: ScoutSort,
    pub dir: SortDir,
}

impl Default for ScoutFilter {
    fn default() -> Self {
        Self {
            q: String::new(),
            age_min: None,
            age_max: None,
            ca_min: None,
            ca_max: None,
            pa_min: None,
            pa_max: None,
            pos: None,
            pos_level: PosLevel::Acc,
            foot: None,
            nation: None,
            club: String::new(),
            league: None,
            value_max: None,
            wage_max: None,
            end_months: None,
            clause_within_value: false,
            free: false,
            exclude_mine: true,
            loan: LoanFilter::Any,
            prof_min: None,
            amb_min: None,
            det_min: None,
            cons_min: None,
            imp_min: None,
            inj_max: None,
            height_min: None,
            attrs: Vec::new(),
            role: None,
            role_min: None,
            likely_min: None,
            club_rep_max: None,
            join_min: None,
            sort: ScoutSort::Ca,
            dir: SortDir::Desc,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScoutContext<'a> {
    pub date: Option<&'a str>,
    pub my_club: Option<&'a str>,
    pub tactic: Option<&'a Tactic>,
    pub squad: &'a [Player],
    pub xi_ca: u16,
    pub cheap_value: Option<i64>,
    pub bargain_value: Option<i64>,
    pub my_rep: Option<i32>,
    pub fit_mode: FitMode,
    /// Older reading of the same save to compare against ("Changes since").
    pub baseline: Option<&'a ScoutBaseline>,
}

impl Default for ScoutContext<'_> {
    fn default() -> Self {
        Self {
            date: None,
            my_club: None,
            tactic: None,
            squad: &[],
            xi_ca: 120,
            cheap_value: None,
            bargain_value: None,
            my_rep: None,
            fit_mode: FitMode::Pure,
            baseline: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinLikelihood {
    pub score: u8,
    pub why: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BestGain {
    pub code: String,
    pub gain: i16,
    pub his: u8,
    pub cur: u8,
    pub starter: String,
}

/// Filtered scouting match pointing into `ScoutDb::players[index]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoutMatch {
    pub index: usize,
    pub likely: Option<u8>,
    pub join: Option<u8>,
    pub role_score: Option<u8>,
    pub gain: Option<i16>,
    pub gain_slot: Option<String>,
    /// Change since `ScoutContext::baseline`; `None` without a baseline or for new players.
    pub growth: Option<Growth>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoutPreset {
    pub key: &'static str,
    pub icon: &'static str,
    pub name: String,
    pub desc: String,
    pub filter: ScoutFilter,
    pub need_squad: bool,
    pub need_my_club: bool,
    pub weak_spot: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShortlistEntry {
    pub id: String,
    pub uniq: Option<String>,
    pub nat: Option<i32>,
    pub name: String,
    pub age: Option<u16>,
    pub club: String,
    pub pos_raw: String,
    pub ca: Option<u16>,
    pub pa: Option<u16>,
    pub value: Option<i64>,
    pub wage: Option<i64>,
    pub end: String,
    pub pos: Vec<String>,
    pub nat_pos: Vec<String>,
}

impl ShortlistEntry {
    /// FM unique id for the shortlist set: a non-blank `uniq`, else a numeric `id`.
    pub fn fm_uid(&self) -> Option<i64> {
        let uniq = self.uniq.as_deref().map(str::trim).filter(|s| !s.is_empty());
        uniq.unwrap_or(&self.id).parse().ok()
    }
}

