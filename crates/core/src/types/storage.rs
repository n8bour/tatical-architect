use super::*;
use serde::{Deserialize, Serialize};

// ============================================================================
// Persistence & Legacy Backup Compatibility (`fm27tb.v1` / `.fm27tb.json`)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutoSavePrefs {
    pub save: bool,
    pub save_dir: String,
    pub save_mtime: u64,
    pub save_err: String,
    pub save_last: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PersistedState {
    pub tactic: Tactic,
    pub squad: SquadPack,
    pub opp: SquadPack,
    pub my_club: Option<String>,
    pub saved: Vec<Tactic>,
    pub theme: String,
    pub auto: AutoSavePrefs,
    pub lang: Lang,
    pub sheet_names: Option<String>,
    pub fm_dir: Option<String>,
    pub plan_k: Option<GameStateKind>,
    pub shortlist: Vec<ShortlistEntry>,
    pub sq_mode: Option<String>,
    pub match_plan: MatchPlan,
    pub sell_ons: Vec<SellOnWatch>,
}

/// Legacy `.fm27tb.json` import/export envelope.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum AppBackup {
    #[serde(rename = "fm27tb-tactic")]
    Tactic {
        #[serde(default = "default_v1")]
        v: u32,
        tactic: Tactic,
    },
    #[serde(rename = "fm27tb-all")]
    All {
        #[serde(default = "default_v1")]
        v: u32,
        tactic: Option<Tactic>,
        squad: Option<SquadPack>,
        opp: Option<SquadPack>,
        saved: Option<Vec<Tactic>>,
        #[serde(rename = "myClub")]
        my_club: Option<String>,
        #[serde(rename = "matchPlan", default, skip_serializing_if = "Option::is_none")]
        match_plan: Option<MatchPlan>,
    },
}

const fn default_v1() -> u32 {
    1
}

