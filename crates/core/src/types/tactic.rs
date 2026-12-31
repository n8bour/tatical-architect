use super::*;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};

// ============================================================================
// Tactic, Player, and Squad Types (Serde-compatible with `fm27tb.v1`)
// ============================================================================

/// Flexible deserializer accepting either JSON string or number as `Option<String>`.
fn de_opt_string_or_num<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let val: Option<serde_json::Value> = Option::deserialize(deserializer)?;
    Ok(match val {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(s)) => {
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        }
        Some(serde_json::Value::Number(n)) => Some(n.to_string()),
        Some(serde_json::Value::Bool(b)) => Some(b.to_string()),
        Some(other) => Some(other.to_string()),
    })
}

/// Flexible deserializer accepting JSON number or numeric string as `Option<f32>`.
fn de_opt_f32_or_str<'de, D>(deserializer: D) -> Result<Option<f32>, D::Error>
where
    D: Deserializer<'de>,
{
    let val: Option<serde_json::Value> = Option::deserialize(deserializer)?;
    Ok(match val {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::Number(n)) => n.as_f64().map(|v| v as f32),
        Some(serde_json::Value::String(s)) => s.trim().replace(',', ".").parse::<f32>().ok(),
        _ => None,
    })
}

/// Flexible deserializer accepting JSON number or numeric string as `Option<f64>`.
fn de_opt_f64_or_str<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: Deserializer<'de>,
{
    let val: Option<serde_json::Value> = Option::deserialize(deserializer)?;
    Ok(match val {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::Number(n)) => n.as_f64(),
        Some(serde_json::Value::String(s)) => s.trim().replace(',', ".").parse::<f64>().ok(),
        _ => None,
    })
}

/// One of the 11 tactical slots linking an IP position+role, OOP position+role, player, and PIs.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SlotAssignment {
    pub ip_code: String,
    pub oop_code: String,
    pub ip: String,
    pub oop: String,
    pub pid: Option<String>,
    pub pis: Vec<String>,
}

/// Complete tactic definition (compatible with JS `ST.tactic` and `.fm27tb.json`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tactic {
    pub name: String,
    pub ment: Mentality,
    pub ip_form: String,
    pub oop_form: String,
    pub slots: Vec<SlotAssignment>,
    pub ti: BTreeMap<String, usize>,
    pub ois: usize,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_at: Option<String>,
}

impl Tactic {
    /// `source` of a tactic read from the save, whose instructions in FM are not known.
    pub const SAVE_SOURCE: &'static str = "save";

    /// `source` of a tactic read from the running game, with its instructions.
    pub const LIVE_SOURCE: &'static str = "fm";

    pub fn is_from_save(&self) -> bool {
        self.source == Self::SAVE_SOURCE
    }

    pub fn is_live(&self) -> bool {
        self.source == Self::LIVE_SOURCE
    }

    /// Whether an unset team instruction means "not known" instead of "on default".
    pub fn is_from_game(&self) -> bool {
        self.is_from_save() || self.is_live()
    }
}

/// Changes to the base tactic for the next match only, made on the Opponent screen. FM's
/// Team Instructions › Set For › Next Match puts the previous instructions back after the match;
/// the app drops the plan when the opponent changes.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MatchPlan {
    /// `opponent_source` the plan was made against.
    pub opponent: String,
    /// Team-instruction overrides: app key → option index.
    pub ti: BTreeMap<String, usize>,
    /// Opposition instructions ticked as set by hand in FM (`MatchPlan::oi_key`).
    pub ois_done: BTreeSet<String>,
}

/// Extra metadata columns imported from FM View Exporter / fmsave.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlayerMeta {
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub best_pos: Option<String>,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub best_role: Option<String>,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub ability: Option<String>,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub potential: Option<String>,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub ca: Option<String>,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub pa: Option<String>,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub uid: Option<String>,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub personality: Option<String>,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub club: Option<String>,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub foot: Option<String>,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub height: Option<String>,
}

/// Per-90 and match-performance statistics imported from an FM custom view (Mustermann / FM Stag Moneyball).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlayerMatchStats {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mins: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apps: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub av_rat: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goals_90: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub np_xg_90: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xa_90: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_passes_90: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prog_passes_90: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pass_pct: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dribbles_90: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tackles_90: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interceptions_90: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hdr_pct: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers_90: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearances_90: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poss_won_90: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poss_lost_90: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressures_90: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crosses_90: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_pct: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xgp_90: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conceded_90: Option<f32>,
}

impl PlayerMatchStats {
    pub fn has_any(&self) -> bool {
        self.mins.is_some()
            || self.apps.is_some()
            || self.av_rat.is_some()
            || self.goals_90.is_some()
            || self.np_xg_90.is_some()
            || self.xa_90.is_some()
            || self.key_passes_90.is_some()
            || self.prog_passes_90.is_some()
            || self.pass_pct.is_some()
            || self.dribbles_90.is_some()
            || self.tackles_90.is_some()
            || self.interceptions_90.is_some()
            || self.hdr_pct.is_some()
            || self.headers_90.is_some()
            || self.clearances_90.is_some()
            || self.poss_won_90.is_some()
            || self.poss_lost_90.is_some()
            || self.pressures_90.is_some()
            || self.crosses_90.is_some()
            || self.save_pct.is_some()
            || self.xgp_90.is_some()
            || self.conceded_90.is_some()
    }
}

/// Squad / opponent player with full attributes, position proficiencies, and optional fmsave fields.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Player {
    pub id: String,
    pub name: String,
    /// Position tokens such as `"DC"`, `"D_LR"`, `"D_LR:L"`, `"ST"`.
    pub pos: Vec<String>,
    pub pos_raw: String,
    #[serde(default, deserialize_with = "de_opt_f32_or_str")]
    pub age: Option<f32>,
    pub a: BTreeMap<Attr, f32>,
    pub meta: PlayerMeta,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pos_r: BTreeMap<String, f32>,
    // Optional rich fields from fmsave / live bridge
    #[serde(default, deserialize_with = "de_opt_f32_or_str")]
    pub ca: Option<f32>,
    #[serde(default, deserialize_with = "de_opt_f32_or_str")]
    pub pa: Option<f32>,
    pub pa_range: Option<[u16; 2]>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pers: BTreeMap<String, f32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hid: BTreeMap<String, f32>,
    #[serde(default, deserialize_with = "de_opt_f64_or_str")]
    pub value: Option<f64>,
    #[serde(default, deserialize_with = "de_opt_f64_or_str")]
    pub wage: Option<f64>,
    pub end: Option<String>,
    pub status: Option<String>,
    #[serde(default, deserialize_with = "de_opt_f32_or_str")]
    pub rep: Option<f32>,
    #[serde(default, deserialize_with = "de_opt_f32_or_str")]
    pub wrep: Option<f32>,
    #[serde(default, deserialize_with = "de_opt_f32_or_str")]
    pub club_rep: Option<f32>,
    pub club_nat: Option<i32>,
    #[serde(default, deserialize_with = "de_opt_f32_or_str")]
    pub height: Option<f32>,
    #[serde(default, deserialize_with = "de_opt_f32_or_str")]
    pub lf: Option<f32>,
    #[serde(default, deserialize_with = "de_opt_f32_or_str")]
    pub rf: Option<f32>,
    pub foot: Option<Foot>,
    pub loan: Option<bool>,
    pub loan_from: Option<String>,
    pub nat: Option<i32>,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub uid: Option<String>,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub uniq: Option<String>,
    pub club: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nat_pos: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<PlayerMatchStats>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub traits: Vec<String>,
    /// Match sharpness in percent, as of the last save read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sharpness: Option<f32>,
    /// FM team slot within the club (`0` = first team, `> 0` = B/Reserves/Youth).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_slot: Option<u8>,
}

/// Shared read-only view over player attributes/positions/foot so scoring formulas work
/// identically on `Player` and compact `ScoutPlayer` with zero allocations.
pub trait AttrLookup {
    fn attr(&self, attr: Attr) -> Option<f32>;
    fn has_pos_group(&self, group: PosGroup) -> bool;
    fn has_pos_side(&self, group: PosGroup, side: Side) -> bool;
    fn has_any_pos(&self) -> bool;
    fn is_only_gk(&self) -> bool;
    fn foot_side(&self) -> Option<Foot>;
    fn height_cm(&self) -> Option<f32>;
    fn age_years(&self) -> Option<f32>;
    /// FM 1–20 positional proficiency rating if known.
    fn pos_rating(&self, _group: PosGroup, _side: Side) -> Option<f32> {
        None
    }
}

impl AttrLookup for Player {
    #[inline]
    fn attr(&self, attr: Attr) -> Option<f32> {
        self.a.get(&attr).copied()
    }

    #[inline]
    fn has_pos_group(&self, group: PosGroup) -> bool {
        let code = group.code();
        self.pos.iter().any(|p| {
            p.strip_prefix(code)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
        })
    }

    #[inline]
    fn has_pos_side(&self, group: PosGroup, side: Side) -> bool {
        match side {
            Side::C => self.has_pos_group(group),
            Side::L | Side::R => {
                let g = group.code();
                let s = side.code();
                self.pos.iter().any(|p| {
                    p.len() == g.len() + 2
                        && p.starts_with(g)
                        && p.as_bytes()[g.len()] == b':'
                        && &p[g.len() + 1..] == s
                })
            }
        }
    }

    #[inline]
    fn has_any_pos(&self) -> bool {
        !self.pos.is_empty()
    }

    #[inline]
    fn is_only_gk(&self) -> bool {
        self.pos.len() == 1 && self.pos[0] == "GK"
    }

    fn foot_side(&self) -> Option<Foot> {
        if let Some(f) = self.foot {
            return Some(f);
        }
        self.meta.foot.as_deref().and_then(Foot::parse_label)
    }

    fn height_cm(&self) -> Option<f32> {
        if self.height.is_some() {
            return self.height;
        }
        self.meta
            .height
            .as_deref()
            .and_then(|s| s.trim().replace(',', ".").parse::<f32>().ok())
    }

    #[inline]
    fn age_years(&self) -> Option<f32> {
        self.age
    }

    fn pos_rating(&self, group: PosGroup, side: Side) -> Option<f32> {
        let direct = ScoutPosKey::ALL.into_iter().find_map(|key| {
            let (g, s) = key.group_and_side();
            let same = g == group && s.is_none_or(|s| s == side);
            same.then(|| self.pos_r.get(ScoutPosKey::NAMES[key as usize]).copied())
                .flatten()
        });
        if direct.is_some() {
            return direct;
        }
        match group {
            PosGroup::St => self
                .pos_r
                .get("st")
                .or_else(|| self.pos_r.get("sc"))
                .copied(),
            PosGroup::Dm => self.pos_r.get("dmc").copied(),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MappedColumn {
    pub h: String,
    pub k: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SquadPack {
    pub players: Vec<Player>,
    pub source: String,
    pub warnings: Vec<String>,
    pub mapped: Vec<MappedColumn>,
    pub at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fm_team: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsedSquad {
    pub players: Vec<Player>,
    pub warnings: Vec<String>,
    pub mapped: Vec<MappedColumn>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MajorityClub {
    pub club: Option<String>,
    pub share: f32,
}

