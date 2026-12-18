//! Tactical Bible Bridge — FM27 live bridge protocol client (`127.0.0.1:27029`).
//!
//! Faithful 1:1 Rust port of `src/ui/fmbridge.js`.
//! ALL FM27-specific numeric IDs live in [`FmbIds`] below: after an FM27 patch
//! this is the only block to re-check. Capture new IDs with the plugin's
//! `EVENTS` / `RECORD` commands (do the action by hand in FM, then read what FM sent).

use crate::types::{
    Attr, AttrLookup, BridgeCalendarDay, BridgeCalendarSlot, BridgeCoachAssignments,
    BridgeCoachCategory, BridgeCoachEntry, BridgeContext, BridgeError, BridgeFmSchedule,
    BridgeFocusArea, BridgeFocusItem, BridgeFocusPosition, BridgeFocusRequest,
    BridgeFmfImportSummary, BridgeLivePerson, LiveTacticalEffectiveness, TrainingTeam,
    BridgeNextOpponent, BridgeRecording, BridgeRoutine, BridgeRoutineOption, BridgeRoutineSlot,
    BridgeScoutRefreshResult, BridgeSearchProbe, BridgeSearchScreenResult, BridgeSeasonApplySummary,
    BridgeSeasonFixture, BridgeSeasonScan, BridgeShortlistResult, BridgeSlot, BridgeSquadResult,
    BridgeStatus, BridgeTacticSlotInfo, BridgeTacticState, BridgeTrainingApplySummary,
    BridgeTrainingWeek, BridgeTransport, BridgeXiResult, CalendarSlotEdit, CoachAssignmentPlan,
    Foot, IndividualTrainingRec, Lang, MentoringGroupRec, Player, PlayerMeta, PosGroup,
    RestConditionRule, SeasonWeekPlan, SetPiecePlan, ShortlistEntry, SlotAssignment, Tactic,
    TrainingIntensity, TrainingScheduleTemplate,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

// ============================================================================
// FM27 ID Specifications (ZERO FM IDs hardcoded outside `FmbIds`)
// ============================================================================

/// Mapping of an app role ID to its 64-bit FM27 role bitmask and English name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TacticRoleSpec {
    pub id: &'static str,
    pub bits: u64,
    pub en_name: &'static str,
}

/// Mapping of an app team-instruction key to its FM27 instruction ID, option count,
/// app-index -> FM-index translation table, app default index, and display name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TacticTiSpec {
    pub key: &'static str,
    pub name: &'static str,
    pub fm_id: i64,
    pub fm_count: usize,
    pub default_opt: usize,
    pub map: &'static [Option<usize>],
}

/// Mapping of an app player-instruction name to FM27 `(in_possession, category_id, prev_presses)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TacticPiSpec {
    pub name: &'static str,
    pub in_possession: bool,
    pub category: i64,
    pub prev_presses: usize,
}

/// Centralized FM27 bridge protocol IDs (`FMB_IDS`).
///
/// First verified against FM27 27.1.0.2505117 with Tactical Bible Bridge 0.4.2; the training
/// week reads and whole-week apply were verified live on FM27 27.2.1 with plugin 0.4.4.
pub struct FmbIds;

impl FmbIds {
    pub const DEFAULT_HOST: &'static str = "127.0.0.1";
    pub const DEFAULT_PORT: u16 = 27029;

    // ---- Common reference pair keys & type tags ----
    pub const PAIR_TYPE_KEY: i64 = 825_307_168;
    pub const PAIR_SESSION_KEY: i64 = 1_198_877_028;
    pub const PAIR_SESSION_DEFAULT: i64 = 1;
    pub const PAIR_TACTIC_FLAG_KEY: i64 = 1_651_271_022;
    pub const PAIR_TACTIC_FLAG_VAL: i64 = 1;
    pub const PAIR_ACTION_KEY: i64 = 1_633_904_996;
    pub const PAIR_FOCUS_TEAM_KEY: i64 = 1_769_566_810;
    pub const PAIR_SEARCH_FLAG1_KEY: i64 = 1_719_300_978;
    pub const PAIR_SEARCH_FLAG1_VAL: i64 = 1;
    pub const PAIR_SEARCH_FLAG2_KEY: i64 = 1_954_115_685;
    pub const PAIR_SEARCH_FLAG2_VAL: i64 = 0;

    pub const PAIR_TYPE_ACTION: i64 = 1;
    pub const PAIR_TYPE_APP: i64 = 5;
    pub const PAIR_TYPE_PERSON_OR_TEAM: i64 = 28;
    pub const PAIR_TYPE_FOCUS: i64 = 85;
    pub const PAIR_TYPE_SET_PIECE: i64 = 93;
    pub const PAIR_TYPE_SCOUTING_INFO: i64 = 97;
    pub const PAIR_TYPE_SEARCH: i64 = 98;
    pub const PAIR_TYPE_TACTIC: i64 = 126;
    pub const PAIR_TYPE_TRAINING: i64 = 128;
    pub const PAIR_TYPE_PLAYER_TRAINING: i64 = 77;
    pub const PAIR_TYPE_MENTORING_GROUP: i64 = 65;
    pub const PAIR_TYPE_CALENDAR: i64 = 9;
    pub const PAIR_TYPE_CUSTOM_SCHEDULE: i64 = 26;
    pub const PAIR_PT_PLAYER_KEY: i64 = 1_348_825_715;
    pub const PAIR_PT_FLAG_KEY: i64 = 1_416_196_963;
    pub const PAIR_PT_FLAG_VAL: i64 = 1;
    pub const PAIR_MG_GROUP_KEY: i64 = 1_835_493_732;
    pub const PAIR_CAL_MODE_KEY: i64 = 825_241_632;
    pub const PAIR_CAL_MODE_GENERAL: i64 = 0;
    pub const PAIR_CAL_MODE_TRAINING: i64 = 1;

    // ---- Top-level properties & events ----
    pub const PROP_NAME: i64 = 1_851_878_757;
    pub const PROP_SLOTS: i64 = 1_919_628_150;
    pub const PROP_SELECTION: i64 = 1_098_208_873;
    pub const PROP_TRAINING_PLAYERS: i64 = 1_432_578_628;

    pub const EV_PLACE: i64 = 826_434_931;

    // ---- Common record keys ----
    pub const KEY_SLOT: i64 = 1_414_752_632;
    pub const KEY_POS: i64 = 1_835_167_823;
    pub const KEY_PERSON: i64 = 1_886_157_170;
    pub const KEY_SEL: i64 = 1_883_858_041;
    pub const KEY_PERSON_ID: i64 = 1_685_218_662;
    pub const KEY_NUMBER: i64 = 1_886_680_684;
    pub const KEY_PAYLOAD: i64 = 1_903_577_654;
    pub const KEY_SEL_IDX: i64 = 1_635_149_634;

    // ---- Reference types & context keys ----
    pub const REF_TEAM_TRAINING: &'static str = "FM.UI.TeamTrainingReference";
    pub const REF_APP: &'static str = "FM.UI.ApplicationReference";
    pub const REF_PLAYER_TRAINING: &'static str = "FM.UI.PlayerTrainingReference";
    pub const REF_MENTORING_GROUP: &'static str = "FM.UI.MentoringGroupReference";
    pub const REF_TACTIC: &'static str = "FM.UI.TeamTacticReference";
    pub const REF_CALENDAR: &'static str = "FM.UI.CalendarReference";
    pub const REF_CUSTOM_SCHEDULE: &'static str = "FM.UI.CustomTrainingScheduleReference";
    pub const REF_PERSON: &'static str = "FM.UI.PersonReference";
    pub const REF_TEAM: &'static str = "FM.UI.TeamReference";
    pub const REF_COMP: &'static str = "FM.UI.CompReference";
    pub const REF_FIXTURE: &'static str = "FM.UI.FixtureReference";
    pub const REF_SCOUTING_INFO: &'static str = "FM.UI.ScoutingInfoReference";

    pub const REF_TEAM_TRAINING_MANAGER: i64 = 1_348_620_377;
    pub const REF_TEAM_TRAINING_TEAM: i64 = 1_416_914_273;
    pub const REF_CALENDAR_MANAGER: i64 = 1_214_805_357;
    pub const REF_CALENDAR_TEAM: i64 = 1_415_930_221;

    // ---- Set pieces ----
    pub const SP_EV_REMOVE: i64 = 910_380_099;
    pub const SP_EV_ADD_LEFT: i64 = 1_213_227_378;
    pub const SP_EV_ADD_RIGHT: i64 = 1_416_066_355;
    pub const SP_EV_TECHNIQUE: i64 = 927_877_996;
    pub const SP_EV_TARGET: i64 = 1_249_537_108;

    pub const SP_PROP_TYPE: i64 = 1_668_375_608;
    pub const SP_KEY_KIND: i64 = 1_398_883_404;
    pub const SP_KEY_LIST: i64 = 961_376_122;

    pub const SP_KIND_CORNER: i32 = 5;
    pub const SP_KIND_FREE_KICK: i32 = 6;
    pub const SP_KIND_ATT_CORNER: i32 = 5;
    pub const SP_KIND_DEF_CORNER: i32 = 0;
    pub const SP_KIND_ATT_FK: i32 = 6;
    pub const SP_KIND_DEF_FK: i32 = 1;
    pub const SP_KIND_THROW_IN: i32 = 9;

    pub const SP_TECH_INSWING: i32 = 0;
    pub const SP_TECH_OUTSWING: i32 = 1;

    pub const SP_TARGET_MIXED: i32 = 0;
    pub const SP_TARGET_SHORT: i32 = 1;
    pub const SP_TARGET_NEAR_POST: i32 = 2;
    pub const SP_TARGET_FAR_POST: i32 = 3;
    pub const SP_TARGET_EDGE: i32 = 4;
    pub const SP_TARGET_CENTRE: i32 = 5;

    pub const SP_TARGET_LABELS: [&'static str; 6] = [
        "Mixed",
        "Short",
        "Near Post",
        "Far Post",
        "Edge of Area",
        "Centre",
    ];

    pub const SP_ROUTINE_PROP: i64 = 1_867_869_768;
    pub const SP_ROUTINE_KIND: i64 = 1_398_883_404;
    pub const SP_ROUTINE_SIDE: i64 = 1_919_054_668;
    pub const SP_ROUTINE_IN_BOX: i64 = 1_750_096_198;
    pub const SP_ROUTINE_OUT_BOX: i64 = 945_304_884;
    pub const SP_ROUTINE_GROUP: i64 = 1_114_920_816;
    pub const SP_ROUTINE_SLOTS: i64 = 1_752_528_242;
    pub const SP_ROUTINE_SLOT: i64 = 1_883_858_041;
    pub const SP_ROUTINE_NAME: i64 = 1_851_878_757;
    pub const SP_ROUTINE_PERSON: i64 = 1_886_157_170;
    pub const SP_ROUTINE_CURRENT: i64 = 1_750_627_616;
    pub const SP_ROUTINE_OPTIONS: i64 = 1_833_723_970;
    pub const SP_ROUTINE_OPT_ITEM: i64 = 1_383_036_740;
    pub const SP_ROUTINE_OPTION: i64 = 1_750_627_616;
    pub const SP_ROUTINE_EV: i64 = 1_633_039_705;
    pub const SP_ROUTINE_FLAG: i64 = 1_279_880_290;

    /// App attacking-corner plan role -> preferred FM option IDs.
    pub const SP_ATT_ROLES: &'static [(&'static str, &'static [i32])] = &[
        ("far", &[6, 9, 4]),
        ("near", &[5, 8, 4]),
        ("centre", &[4]),
        ("spot", &[4, 11]),
        ("edge", &[7, 10]),
        ("short", &[12]),
        ("back", &[2, 3]),
    ];

    /// App defending-corner plan role -> preferred FM option IDs.
    pub const SP_DEF_ROLES: &'static [(&'static str, &'static [i32])] = &[
        ("zn", &[7, 3]),
        ("zc", &[9, 8, 10]),
        ("zf", &[11, 4]),
        ("m", &[6]),
        ("de", &[12]),
        ("o0", &[2, 13, 14]),
        ("o1", &[14, 13, 2]),
    ];

    /// Decoded set-piece events not yet wired in the app.
    pub const SP_TODO_PENALTY_MOVE: i64 = 1_649_488_964;
    pub const SP_TODO_LIST_MOVE: i64 = 1_144_009_829;
    pub const SP_TODO_SLOT_MOVE: i64 = 1_449_477_207;

    // ---- Tactic ----
    pub const TACTIC_SLOTS: i64 = 1_919_628_150;
    pub const TACTIC_SLOT_IDX: i64 = 1_414_752_632;
    pub const TACTIC_IP_POS: i64 = 1_835_167_823;
    pub const TACTIC_OOP_POS: i64 = 927_294_289;
    pub const TACTIC_IP_ROLES: i64 = 930_166_885;
    pub const TACTIC_IP_ROLE: i64 = 1_698_852_728;
    /// OOP roles: since FM27 27.2.0 a record whose `TACTIC_OOP_ROLE_LIST` entry holds the per-slot list.
    pub const TACTIC_OOP_ROLES: i64 = 1_798_391_651;
    pub const TACTIC_OOP_ROLE_LIST: i64 = 1_417_167_458;
    pub const TACTIC_OOP_ROLE: i64 = 1_349_481_322;
    /// OOP role field carries side flags in bits 21..=23 (bit 20 is Central Midfielder).
    pub const TACTIC_OOP_ROLE_SIDE_MASK: u64 = 2_097_152 | 4_194_304 | 8_388_608;

    pub const TACTIC_MOVE: i64 = 21;
    pub const TACTIC_MOVE_FROM: i64 = 929_121_399;
    pub const TACTIC_MOVE_TO: i64 = 944_851_554;
    pub const TACTIC_MOVE_IP: i64 = 1_769_491_558;
    pub const TACTIC_MOVE_SLOT: i64 = 857_762_170;

    pub const TACTIC_SET_ROLE: i64 = 1_467_503_190;
    pub const TACTIC_ROLE_REC: i64 = 1_349_481_322;
    pub const TACTIC_ROLE_NAME: i64 = 909_713_440;
    pub const TACTIC_ROLE_IP: i64 = 1_265_792_339;
    pub const TACTIC_ROLE_RATING_REC: i64 = 1_464_367_445;
    pub const TACTIC_ROLE_RATING_CUR: i64 = 1_298_233_430;
    pub const TACTIC_ROLE_RATING_MAX: i64 = 1_298_755_158;
    pub const TACTIC_ROLE_RATING_FLAG: i64 = 1_397_715_049;
    pub const TACTIC_ROLE_LOCK_FLAG: i64 = 1_936_487_524;

    pub const TACTIC_MENTALITY: i64 = 1_162_170_689;
    pub const TACTIC_MENU: i64 = 1_949_648_203;
    pub const TACTIC_MENU_ITEM: i64 = 1_383_036_740;
    pub const TACTIC_MENU_COPY: i32 = 0;
    pub const TACTIC_MENU_SUB: i64 = 876_950_356;
    pub const TACTIC_MAX_TACTICS: usize = 3;

    pub const TACTIC_WIZARD_OPEN: i64 = 1_412_787_285;
    pub const TACTIC_WIZARD_NEXT: i64 = 1_515_149_153;
    pub const TACTIC_WIZARD_FINISH: i64 = 879_515_246;
    pub const TACTIC_WIZARD_STYLE: i64 = 1_381_059_181;
    pub const TACTIC_WIZARD_STYLE_BASE: i64 = 10; // Clean Slate
    pub const TACTIC_NAME: i64 = 1_851_878_757;

    pub const TACTIC_PI_ENABLED: bool = true;
    pub const TACTIC_PI_PREV: i64 = 1_668_445_234;
    pub const TACTIC_PI_CAT: i64 = 1_449_616_730;
    pub const TACTIC_PI_REVERT: i64 = 1_984_657_952;
    pub const TACTIC_PI_REVERT_REC: i64 = 1_936_487_524;

    pub const TACTIC_TI_PREV: i64 = 1_249_276_755;
    pub const TACTIC_TI_NEXT: i64 = 862_931_569;

    /// Left/right flags added to central positions (`DCL = DC + TACTIC_LEFT`).
    pub const TACTIC_LEFT: u64 = 1_048_576;
    pub const TACTIC_RIGHT: u64 = 2_097_152;

    /// Spare position bits used to break OOP move cycles.
    pub const TACTIC_OOP_SPARE_POSITIONS: [u64; 10] = [
        256, 512, 32, 64, 2048, 4096, 8192, 16384, 1024, 128,
    ];

    /// All 20 mapped FM27 player instructions (`‹` presses from Standard after Revert).
    pub const TACTIC_PIS: &'static [TacticPiSpec] = &[
        TacticPiSpec { name: "Sit narrower", in_possession: true, category: 0, prev_presses: 1 },
        TacticPiSpec { name: "Stay wider", in_possession: true, category: 0, prev_presses: 2 },
        TacticPiSpec { name: "Dribble less", in_possession: true, category: 2, prev_presses: 1 },
        TacticPiSpec { name: "Dribble more", in_possession: true, category: 2, prev_presses: 2 },
        TacticPiSpec { name: "Get further forward", in_possession: true, category: 3, prev_presses: 1 },
        TacticPiSpec { name: "Roam from position", in_possession: true, category: 4, prev_presses: 1 },
        TacticPiSpec { name: "Shoot less", in_possession: true, category: 6, prev_presses: 1 },
        TacticPiSpec { name: "Shoot more", in_possession: true, category: 6, prev_presses: 2 },
        TacticPiSpec { name: "Take fewer risks", in_possession: true, category: 8, prev_presses: 1 },
        TacticPiSpec { name: "Take more risks", in_possession: true, category: 8, prev_presses: 2 },
        TacticPiSpec { name: "Target Near Post", in_possession: true, category: 9, prev_presses: 2 },
        TacticPiSpec { name: "Target Centre", in_possession: true, category: 9, prev_presses: 3 },
        TacticPiSpec { name: "Target Far Post", in_possession: true, category: 9, prev_presses: 4 },
        TacticPiSpec { name: "Cross from byline", in_possession: true, category: 10, prev_presses: 1 },
        TacticPiSpec { name: "Cross from deep", in_possession: true, category: 10, prev_presses: 2 },
        TacticPiSpec { name: "Press less", in_possession: false, category: 11, prev_presses: 1 },
        TacticPiSpec { name: "Press more", in_possession: false, category: 11, prev_presses: 2 },
        TacticPiSpec { name: "Mark tighter", in_possession: false, category: 12, prev_presses: 1 },
        TacticPiSpec { name: "Ease off tackles", in_possession: false, category: 13, prev_presses: 1 },
        TacticPiSpec { name: "Tackle harder", in_possession: false, category: 13, prev_presses: 2 },
    ];

    /// All 69 verified FM27 64-bit role bitmasks (exact copy of `FMB_IDS.tactic.roles`).
    pub const TACTIC_ROLES: &'static [TacticRoleSpec] = &[
        TacticRoleSpec { id: "acb", bits: 16_384, en_name: "Advanced Centre-Back" },
        TacticRoleSpec { id: "am_ip", bits: 512, en_name: "Attacking Midfielder" },
        TacticRoleSpec { id: "am_oop", bits: 1_073_741_824, en_name: "Attacking Midfielder" },
        TacticRoleSpec { id: "ap", bits: 131_072, en_name: "Advanced Playmaker" },
        TacticRoleSpec { id: "awb", bits: 274_877_906_944, en_name: "Advanced Wing-Back" },
        TacticRoleSpec { id: "b2b", bits: 65_536, en_name: "Box-To-Box Midfielder" },
        TacticRoleSpec { id: "b2bp", bits: 70_368_744_177_664, en_name: "Box-To-Box Playmaker" },
        TacticRoleSpec { id: "bpcb", bits: 16_777_216, en_name: "Ball-Playing Centre-Back" },
        TacticRoleSpec { id: "bpgk", bits: 4_096, en_name: "Ball-Playing Goalkeeper" },
        TacticRoleSpec { id: "cb_ip", bits: 2, en_name: "Centre-Back" },
        TacticRoleSpec { id: "cb_oop", bits: 8, en_name: "Centre-Back" },
        TacticRoleSpec { id: "ccb", bits: 32, en_name: "Covering Centre-Back" },
        TacticRoleSpec { id: "cf_ip", bits: 2_048, en_name: "Centre Forward" },
        TacticRoleSpec { id: "cf_oop", bits: 4_398_046_511_104, en_name: "Centre Forward" },
        TacticRoleSpec { id: "chf", bits: 2_147_483_648, en_name: "Channel Forward" },
        TacticRoleSpec { id: "chm", bits: 72_057_594_037_927_936, en_name: "Channel Midfielder" },
        TacticRoleSpec { id: "cm_ip", bits: 32, en_name: "Central Midfielder" },
        TacticRoleSpec { id: "cm_oop", bits: 1_048_576, en_name: "Central Midfielder" },
        TacticRoleSpec { id: "coam", bits: 4_294_967_296, en_name: "Central Outlet Attacking Midfielder" },
        TacticRoleSpec { id: "cocf", bits: 17_592_186_044_416, en_name: "Central Outlet Centre Forward" },
        TacticRoleSpec { id: "ddm", bits: 65_536, en_name: "Dropping Defensive Midfielder" },
        TacticRoleSpec { id: "dlf", bits: 1_024, en_name: "Deep-Lying Forward" },
        TacticRoleSpec { id: "dlp", bits: 32_768, en_name: "Deep-Lying Playmaker" },
        TacticRoleSpec { id: "dm_ip", bits: 16, en_name: "Defensive Midfielder" },
        TacticRoleSpec { id: "dm_oop", bits: 32_768, en_name: "Defensive Midfielder" },
        TacticRoleSpec { id: "f9", bits: 1_099_511_627_776, en_name: "False Nine" },
        TacticRoleSpec { id: "fb_ip", bits: 4, en_name: "Full-Back" },
        TacticRoleSpec { id: "fb_oop", bits: 512, en_name: "Full-Back" },
        TacticRoleSpec { id: "gk_ip", bits: 1, en_name: "Goalkeeper" },
        TacticRoleSpec { id: "gk_oop", bits: 1, en_name: "Goalkeeper" },
        TacticRoleSpec { id: "hb", bits: 34_359_738_368, en_name: "Half Back" },
        TacticRoleSpec { id: "hfb", bits: 2_048, en_name: "Holding Full-Back" },
        TacticRoleSpec { id: "if_ip", bits: 134_217_728, en_name: "Inside Forward" },
        TacticRoleSpec { id: "ifb", bits: 4_503_599_627_370_496, en_name: "Inside Full-Back" },
        TacticRoleSpec { id: "iow", bits: 1_099_511_627_776, en_name: "Inside Outlet Winger" },
        TacticRoleSpec { id: "iw_ip", bits: 562_949_953_421_312, en_name: "Inside Winger" },
        TacticRoleSpec { id: "iwb", bits: 17_592_186_044_416, en_name: "Inside Wing-Back" },
        TacticRoleSpec { id: "lhk", bits: 4, en_name: "Line-Holding Keeper" },
        TacticRoleSpec { id: "mp", bits: 144_115_188_075_855_872, en_name: "Midfield Playmaker" },
        TacticRoleSpec { id: "nncb", bits: 536_870_912, en_name: "No-Nonsense Centre-Back" },
        TacticRoleSpec { id: "nngk", bits: 9_007_199_254_740_992, en_name: "No-Nonsense Goalkeeper" },
        TacticRoleSpec { id: "pcm", bits: 134_217_728, en_name: "Pressing Central Midfielder" },
        TacticRoleSpec { id: "pdm", bits: 131_072, en_name: "Pressing Defensive Midfielder" },
        TacticRoleSpec { id: "pfb", bits: 1_024, en_name: "Pressing Full-Back" },
        TacticRoleSpec { id: "poa", bits: 524_288, en_name: "Poacher" },
        TacticRoleSpec { id: "pw", bits: 8_796_093_022_208, en_name: "Playmaking Winger" },
        TacticRoleSpec { id: "pwb", bits: 36_028_797_018_963_968, en_name: "Playmaking Wing-Back" },
        TacticRoleSpec { id: "scb", bits: 16, en_name: "Stopping Centre-Back" },
        TacticRoleSpec { id: "scm", bits: 268_435_456, en_name: "Screening Central Midfielder" },
        TacticRoleSpec { id: "sdm", bits: 262_144, en_name: "Screening Defensive Midfielder" },
        TacticRoleSpec { id: "socf", bits: 35_184_372_088_832, en_name: "Splitting Outlet Centre Forward" },
        TacticRoleSpec { id: "swk", bits: 2, en_name: "Sweeper Keeper" },
        TacticRoleSpec { id: "tam", bits: 2_147_483_648, en_name: "Tracking Attacking Midfielder" },
        TacticRoleSpec { id: "tcf", bits: 8_796_093_022_208, en_name: "Tracking Centre Forward" },
        TacticRoleSpec { id: "tf", bits: 262_144, en_name: "Target Forward" },
        TacticRoleSpec { id: "tw", bits: 549_755_813_888, en_name: "Tracking Winger" },
        TacticRoleSpec { id: "twm", bits: 68_719_476_736, en_name: "Tracking Wide Midfielder" },
        TacticRoleSpec { id: "w_ip", bits: 128, en_name: "Winger" },
        TacticRoleSpec { id: "w_oop", bits: 274_877_906_944, en_name: "Winger" },
        TacticRoleSpec { id: "wb_ip", bits: 8, en_name: "Wing-Back" },
        TacticRoleSpec { id: "wb_oop", bits: 8, en_name: "Wing-Back" },
        TacticRoleSpec { id: "wccm", bits: 536_870_912, en_name: "Wide Covering Central Midfielder" },
        TacticRoleSpec { id: "wcdm", bits: 524_288, en_name: "Wide Covering Defensive Midfielder" },
        TacticRoleSpec { id: "wcm", bits: 281_474_976_710_656, en_name: "Wide Central Midfielder" },
        TacticRoleSpec { id: "wf_ip", bits: 35_184_372_088_832, en_name: "Wide Forward" },
        TacticRoleSpec { id: "wm_ip", bits: 64, en_name: "Wide Midfielder" },
        TacticRoleSpec { id: "wm_oop", bits: 34_359_738_368, en_name: "Wide Midfielder" },
        TacticRoleSpec { id: "wow", bits: 2_199_023_255_552, en_name: "Wide Outlet Winger" },
        TacticRoleSpec { id: "wowm", bits: 137_438_953_472, en_name: "Wide Outlet Wide Midfielder" },
    ];

    /// All 27 FM27 team instruction mappings (order matches `FMB_IDS.tactic.ti`).
    pub const TACTIC_TIS: &'static [TacticTiSpec] = &[
        TacticTiSpec { key: "passing", name: "Passing Directness", fm_id: 1, fm_count: 5, default_opt: 2, map: &[Some(0), Some(1), Some(2), Some(3), Some(4)] },
        TacticTiSpec { key: "tempo", name: "Tempo", fm_id: 21, fm_count: 5, default_opt: 2, map: &[Some(0), Some(1), Some(2), Some(3), Some(4)] },
        TacticTiSpec { key: "width", name: "Attacking Width", fm_id: 4, fm_count: 5, default_opt: 2, map: &[Some(0), Some(1), Some(2), Some(3), Some(4)] },
        TacticTiSpec { key: "creative", name: "Creative Freedom", fm_id: 5, fm_count: 3, default_opt: 1, map: &[Some(0), Some(1), Some(2)] },
        TacticTiSpec { key: "att_trans", name: "Attacking Transition", fm_id: 3, fm_count: 3, default_opt: 1, map: &[Some(0), Some(1), Some(2)] },
        TacticTiSpec { key: "set_pieces", name: "Play for Set Pieces", fm_id: 6, fm_count: 2, default_opt: 1, map: &[Some(0), None, Some(1)] },
        TacticTiSpec { key: "timewaste", name: "Time Wasting", fm_id: 7, fm_count: 3, default_opt: 1, map: &[Some(0), Some(1), Some(2)] },
        TacticTiSpec { key: "reception", name: "Pass Reception", fm_id: 20, fm_count: 3, default_opt: 1, map: &[Some(2), Some(1), Some(0)] },
        TacticTiSpec { key: "buildup", name: "Build-up Strategy", fm_id: 24, fm_count: 3, default_opt: 1, map: &[Some(0), Some(1), Some(2)] },
        TacticTiSpec { key: "goal_kicks", name: "Goal Kicks", fm_id: 29, fm_count: 3, default_opt: 1, map: &[Some(0), Some(1), Some(2)] },
        TacticTiSpec { key: "gk_speed", name: "GK Distribution Speed", fm_id: 17, fm_count: 3, default_opt: 1, map: &[Some(0), Some(1), Some(2)] },
        TacticTiSpec { key: "gk_target", name: "GK Distribution", fm_id: 16, fm_count: 7, default_opt: 2, map: &[Some(1), Some(2), Some(0), Some(3), Some(5)] },
        TacticTiSpec { key: "support_runs", name: "Supporting Runs", fm_id: 28, fm_count: 4, default_opt: 1, map: &[None, Some(0), Some(3)] },
        TacticTiSpec { key: "dribbling", name: "Dribbling", fm_id: 19, fm_count: 3, default_opt: 1, map: &[Some(0), Some(1), Some(2)] },
        TacticTiSpec { key: "progress", name: "Progress Through", fm_id: 30, fm_count: 5, default_opt: 1, map: &[Some(2), Some(0), Some(1), Some(3)] },
        TacticTiSpec { key: "patience", name: "Final Third Patience", fm_id: 18, fm_count: 3, default_opt: 1, map: &[Some(0), Some(1), Some(2)] },
        TacticTiSpec { key: "long_shots", name: "Shots from Distance", fm_id: 27, fm_count: 3, default_opt: 1, map: &[Some(0), Some(1), Some(2)] },
        TacticTiSpec { key: "crossing", name: "Crossing Style", fm_id: 26, fm_count: 4, default_opt: 1, map: &[Some(3), Some(0), Some(2), Some(1)] },
        TacticTiSpec { key: "loe", name: "Line of Engagement", fm_id: 8, fm_count: 3, default_opt: 1, map: &[Some(0), Some(1), Some(2)] },
        TacticTiSpec { key: "dline", name: "Defensive Line", fm_id: 9, fm_count: 5, default_opt: 2, map: &[Some(0), Some(1), Some(2), Some(3), Some(4)] },
        TacticTiSpec { key: "trigger", name: "Trigger Press", fm_id: 10, fm_count: 5, default_opt: 2, map: &[Some(0), Some(1), Some(2), Some(3), Some(4)] },
        TacticTiSpec { key: "def_trans", name: "Defensive Transition", fm_id: 11, fm_count: 3, default_opt: 1, map: &[Some(0), Some(1), Some(2)] },
        TacticTiSpec { key: "tackling", name: "Tackling", fm_id: 12, fm_count: 3, default_opt: 1, map: &[Some(0), Some(1), Some(2)] },
        TacticTiSpec { key: "press_trap", name: "Pressing Trap", fm_id: 25, fm_count: 3, default_opt: 1, map: &[Some(0), Some(1), Some(2)] },
        TacticTiSpec { key: "cross_eng", name: "Cross Engagement", fm_id: 22, fm_count: 3, default_opt: 1, map: &[Some(2), Some(1), Some(0)] },
        TacticTiSpec { key: "short_gk", name: "Short Goalkeeper Distribution", fm_id: 23, fm_count: 2, default_opt: 0, map: &[Some(0), Some(1)] },
        TacticTiSpec { key: "dl_behaviour", name: "Defensive Line Behaviour", fm_id: 15, fm_count: 3, default_opt: 1, map: &[Some(2), Some(1), Some(0)] },
    ];

    // ---- Team & Fixture ----
    pub const TEAM_NEXT_FIXTURE: i64 = 1_852_130_921;
    pub const TEAM_FIXTURE_LIST: i64 = 1_413_904_460;
    pub const TEAM_PLAYERS: i64 = 926_359_584;
    pub const TEAM_NAME: i64 = 1_851_878_757;

    pub const FIXTURE_OPP: i64 = 1_717_663_572;
    pub const FIXTURE_US: i64 = 1_718_119_764;
    pub const FIXTURE_DATE: i64 = 1_717_859_429;
    pub const FIXTURE_PROP_DATE: i64 = 1_717_859_429;
    pub const FIXTURE_PROP_COMP: i64 = 1_668_246_896;

    // ---- Person / Live Squad ----
    pub const PERSON_NAME: i64 = 1_851_878_757;
    pub const PERSON_UNIQUE_ID: i64 = 1_970_170_212;
    pub const PERSON_AGE: i64 = 825_565_216;
    pub const PERSON_HEIGHT: i64 = 825_761_824;
    pub const PERSON_FOOT: i64 = 1_244_885_353;
    pub const PERSON_FOOT_LEFT: i64 = 842_276_896;
    pub const PERSON_FOOT_RIGHT: i64 = 842_211_360;
    pub const PERSON_POSITIONS: i64 = 1_785_291_618;
    pub const PERSON_POS_BIT: i64 = 1_349_481_321;

    pub const PERSON_ATTR_LISTS: [i64; 5] = [
        1_095_920_457, // physical
        1_198_541_656, // technical
        1_667_594_052, // set pieces
        2_018_531_687, // mental
        1_515_086_679, // goalkeeping
    ];
    pub const PERSON_ATTR_VAL_BOX: i64 = 1_112_556_614;
    pub const PERSON_ATTR_VAL: i64 = 829_967_672;
    pub const PERSON_ATTR_INFO_BOX: i64 = 1_095_398_731;
    pub const PERSON_ATTR_ID: i64 = 1_768_169_504;

    /// All 47 language-independent FM27 attribute IDs (0..=46).
    pub const PERSON_ATTR_KEYS: [Attr; Attr::COUNT] = [
        Attr::Aer, // 0
        Attr::Cmd, // 1
        Attr::Com, // 2
        Attr::Ecc, // 3
        Attr::Han, // 4
        Attr::Kic, // 5
        Attr::Ref, // 6
        Attr::Tro, // 7
        Attr::Pun, // 8
        Attr::Thr, // 9
        Attr::Ovo, // 10
        Attr::Cro, // 11
        Attr::Dri, // 12
        Attr::Fin, // 13
        Attr::Hea, // 14
        Attr::Lon, // 15
        Attr::Lth, // 16
        Attr::Mar, // 17
        Attr::Pas, // 18
        Attr::Pen, // 19
        Attr::Fre, // 20
        Attr::Tck, // 21
        Attr::Tec, // 22
        Attr::Fir, // 23
        Attr::Cor, // 24
        Attr::Agg, // 25
        Attr::Ant, // 26
        Attr::Bra, // 27
        Attr::Vis, // 28
        Attr::Dec, // 29
        Attr::Det, // 30
        Attr::Fla, // 31
        Attr::Ldr, // 32
        Attr::Otb, // 33
        Attr::Pos, // 34
        Attr::Tea, // 35
        Attr::Wor, // 36
        Attr::Cmp, // 37
        Attr::Cnt, // 38
        Attr::Acc, // 39
        Attr::Agi, // 40
        Attr::Bal, // 41
        Attr::Pac, // 42
        Attr::Sta, // 43
        Attr::Str, // 44
        Attr::Jum, // 45
        Attr::Nat, // 46
    ];

    /// FM27 person position bits -> app `pos_r` key + expanded `pos` tags.
    pub const PERSON_POS_KEYS: &'static [(u64, &'static str, &'static [&'static str])] = &[
        (1, "gk", &["GK"]),
        (4, "dr", &["D_LR", "D_LR:R"]),
        (8, "dl", &["D_LR", "D_LR:L"]),
        (16, "dc", &["DC"]),
        (32, "wbr", &["WB_LR", "WB_LR:R"]),
        (64, "wbl", &["WB_LR", "WB_LR:L"]),
        (128, "dm", &["DM"]),
        (256, "mr", &["M_LR", "M_LR:R"]),
        (512, "ml", &["M_LR", "M_LR:L"]),
        (1_024, "mc", &["MC"]),
        (2_048, "amr", &["AM_LR", "AM_LR:R"]),
        (4_096, "aml", &["AM_LR", "AM_LR:L"]),
        (8_192, "amc", &["AMC"]),
        (16_384, "stc", &["ST"]),
    ];

    // ---- Recruitment: search, shortlist action, recruitment focus ----
    pub const SEARCH_SCREEN_TAP_FILTER: &'static str = "Search";
    pub const SEARCH_TEXT: i64 = 1_851_878_757;
    pub const SEARCH_PEOPLE: i64 = 1_886_547_059;
    pub const SEARCH_UNIQUE_ID: i64 = 1_970_170_212;

    pub const ACTION_EV: i64 = 44;
    pub const ACTION_SHORTLIST_ADD: i64 = 1_097_488_485;
    pub const ACTION_SHORTLIST_REMOVE: i64 = 1_500_280_650;
    pub const ACTION_KEY_FLAG1: i64 = 1_853_189_474;
    pub const ACTION_KEY_STR_LIST: i64 = 2_004_054_900;
    pub const ACTION_KEY_MANAGER: i64 = 1_214_805_357;
    pub const ACTION_KEY_PERSON_LIST: i64 = 1_685_218_636;
    pub const ACTION_KEY_EMPTY_STR: i64 = 1_936_223_853;
    pub const ACTION_KEY_ZERO1: i64 = 1_954_115_685;
    pub const ACTION_KEY_ZERO2: i64 = 1_818_719_336;

    pub const FOCUS_NAME: i64 = 1_851_878_757;
    pub const FOCUS_AGE_MIN: i64 = 1_394_625_906;
    pub const FOCUS_AGE_MAX: i64 = 929_909_872;
    pub const FOCUS_CA: i64 = 1_346_584_898;
    pub const FOCUS_PA: i64 = 1_347_436_866;
    pub const FOCUS_LEVEL: i64 = 1_298_233_430;
    pub const FOCUS_CA_STEP: i64 = 1_517_250_124;
    pub const FOCUS_PA_STEP: i64 = 1_431_517_038;
    pub const FOCUS_AREA: i64 = 1_817_143_629;
    pub const FOCUS_ADD_AREA: i64 = 0;
    pub const FOCUS_AREAS: i64 = 1_986_161_206;
    pub const FOCUS_CONFIRM: i64 = 55;
    pub const FOCUS_LIST: i64 = 1_953_983_593;
    pub const FOCUS_REMOVE: i64 = 53;
    pub const FOCUS_ID: i64 = 1_919_314_276;
    /// FM NationReference id = fmsave `nation_id + 0x0A00_0000`.
    pub const FOCUS_NATION_BASE: i64 = 167_772_160;
    /// "Any position" flag of the focus. FM keeps the ticked pitch positions only while it is `False`: writing it
    /// resets the pitch (clears every tick, in and out of possession); a toggle does not change it. A focus
    /// confirmed with it `True` ignores positions (verified live FM27 27.1.1, plugin 0.4.2).
    pub const FOCUS_ANY_POSITION: i64 = 1_366_773_845;
    /// Pitch position toggle event on the focus item (tick / untick one pitch cell).
    pub const FOCUS_POSITION_TOGGLE: i64 = 879_773_492;
    /// Toggle payload: `True` = in possession, `False` = out of possession.
    pub const FOCUS_POS_IN_POSSESSION: i64 = 1_265_792_339;
    /// Toggle payload: FM position bits of the cell (`POS_BITS`).
    pub const FOCUS_POS_BITS: i64 = 1_349_481_321;
    /// Toggle payload: pitch cell index (FM identifies the cell by this value alone).
    pub const FOCUS_POS_SLOT: i64 = 1_330_991_441;
    /// First FM continent area id (`+0..`: Africa, Asia, Europe, ...).
    pub const FOCUS_CONTINENT_BASE: i64 = 83_886_080;
    /// How many continent ids `area_catalog` probes (FM27 27.1.1 has 7).
    pub const FOCUS_CONTINENT_SCAN: i64 = 16;
    /// First FM region area id (Africa, Asia, Caribbean, ...).
    pub const FOCUS_REGION_BASE: i64 = 318_767_104;
    /// How many region ids `area_catalog` probes (FM27 27.1.1 has 28).
    pub const FOCUS_REGION_SCAN: i64 = 48;

    /// Pitch cell of every position FM's Recruitment Focus pitch offers in its centre variant:
    /// `(app position code, FM position bits, pitch slot)`. The slot is the cell's index in the pitch list
    /// `1934782831` (row by row from the goalkeeper; verified live FM27 27.1.1, plugin 0.4.2).
    pub const FOCUS_PITCH: &'static [(&'static str, u64, i32)] = &[
        ("GK", 1, -15),
        ("DR", 4, -13),
        ("DC", 16, -11),
        ("DL", 8, -9),
        ("WBR", 32, -8),
        ("DM", 128, -6),
        ("WBL", 64, -4),
        ("MR", 256, -3),
        ("MC", 1_024, -1),
        ("ML", 512, 1),
        ("AMR", 2_048, 2),
        ("AMC", 8_192, 4),
        ("AML", 4_096, 6),
        ("ST", 16_384, 9),
    ];

    /// FM position bits (low 20 bits) -> app slot base.
    pub const POS_BITS: &'static [(u64, &'static str)] = &[
        (1, "GK"),
        (2, "SW"),
        (4, "DR"),
        (8, "DL"),
        (16, "DC"),
        (32, "WBR"),
        (64, "WBL"),
        (128, "DM"),
        (256, "MR"),
        (512, "ML"),
        (1_024, "MC"),
        (2_048, "AMR"),
        (4_096, "AML"),
        (8_192, "AMC"),
        (16_384, "ST"),
    ];

    // ---- Training: Individual (`FM.UI.PlayerTrainingReference`) ----
    pub const PT_PROP_FOCUS: i64 = 1_347_709_286;
    pub const PT_PROP_POS: i64 = 1_347_707_238;
    pub const PT_PROP_OOP: i64 = 1_180_201_071;
    pub const PT_PROP_INTENSITY: i64 = 1_347_709_266;
    pub const PT_PROP_POS_OPTIONS: i64 = 1_783_903_061;
    pub const PT_PROP_FOCUS_OPTIONS: i64 = 1_517_642_830;
    pub const PT_PROP_INTENSITY_OPTIONS: i64 = 1_751_213_675;
    pub const PT_PROP_WORKLOAD: i64 = 1_413_966_689;
    pub const PT_PROP_RATING: i64 = 1_920_103_540;

    pub const PT_KEY_FOCUS_CUR: i64 = 1_916_366_157;
    pub const PT_KEY_POS_CUR: i64 = 1_484_020_313;
    pub const PT_KEY_POS_PLAYING: i64 = 1_869_506_638;
    pub const PT_KEY_OOP_CUR: i64 = 1_177_831_020;
    pub const PT_KEY_INT_CUR: i64 = 1_648_910_647;
    pub const PT_KEY_CTX: i64 = 1_702_257_780;
    pub const PT_KEY_STAFF: i64 = 1_313_885_274;
    pub const PT_KEY_INT_FLAG1: i64 = 1_215_644_527;
    pub const PT_KEY_INT_FLAG2: i64 = 840_966_176;
    pub const PT_KEY_POS_BIT: i64 = 1_349_481_321;

    pub const TR_EV_PLAYER_POS: i64 = 2_052_018_511;
    pub const TR_EV_PLAYER_FOCUS: i64 = 1_280_659_764;
    pub const TR_EV_PLAYER_INTENSITY: i64 = 1_735_948_081;
    pub const TR_EV_PLAYER_OOP: i64 = 1_176_516_205;

    // ---- Training: Rest / Condition Intensity (`FM.UI.TeamTrainingReference`) ----
    pub const TR_PROP_REST_CONDITIONS: i64 = 1_164_198_760;
    pub const TR_PROP_REST_OPTIONS: i64 = 1_901_017_206;

    pub const TR_KEY_REST_TIER: i64 = 1_668_179_054;
    pub const TR_KEY_REST_VAL: i64 = 1_936_545_090;
    pub const TR_KEY_REST_REC: i64 = 1_247_966_831;

    pub const TR_EV_SET_REST_INTENSITY: i64 = 1_681_470_056;

    // ---- Tactical Effectiveness report (`TeamTacticReference`, read-only) ----
    // Verified live on FM27 27.2.1 (plugin 0.4.4, 18 Dec 2026) against the Tactical Effectiveness
    // screen: area names from each area's feedback text and factor count, TU areas from their
    // 13..=20 codes in FM's session order and the screen's colours.
    pub const TE_PROP_REPORT: i64 = 1_311_855_725;
    pub const TE_KEY_VALUE: i64 = 1_769_485_108;
    pub const TE_KEY_PCT: i64 = 1_298_233_430;
    pub const TE_KEY_NEXT_MATCH: i64 = 1_365_450_872;
    pub const TE_KEY_ABILITY: i64 = 1_865_496_643;
    pub const TE_KEY_BUY_IN: i64 = 1_949_593_395;
    pub const TE_KEY_TU: i64 = 1_467_490_370;
    pub const TE_KEY_COMPLEXITY: i64 = 829_771_887;
    pub const TE_KEY_FEEDBACK: i64 = 540_165_714;
    pub const TE_KEY_TEXT: i64 = 1_952_807_028;
    /// Tactical Understanding feedback lines (weakest area, complexity).
    pub const TE_TU_FEEDBACK: [i64; 2] = [1_835_545_161, 1_953_919_297];
    /// Tactical Understanding areas → `TRAINING_AREAS` keys.
    pub const TE_TU_AREAS: [(i64, &'static str); 8] = [
        (1_682_337_336, "passing"),
        (1_346_983_500, "buildup"),
        (1_851_221_328, "chance"),
        (1_766_019_907, "ip_shape"),
        (1_465_214_799, "loe"),
        (893_544_560, "trigger"),
        (1_482_045_284, "trap"),
        (1_127_771_733, "oop_shape"),
    ];

    // ---- Training: Coach Assignments (`FM.UI.TeamTrainingReference`) ----
    pub const TR_PROP_COACH_ASSIGNMENTS: i64 = 1_700_935_276;

    pub const TR_KEY_COACH_LIST: i64 = 1_383_421_003;
    pub const TR_KEY_COACH_WORKLOADS: i64 = 1_718_444_630;
    pub const TR_KEY_COACH_BEST_STARS: i64 = 1_264_022_354;
    pub const TR_KEY_COACH_PERSON: i64 = 1_348_548_403;
    pub const TR_KEY_COACH_CAN: i64 = 1_299_866_233;
    pub const TR_KEY_COACH_ASSIGNED: i64 = 2_004_116_555;
    pub const TR_KEY_COACH_TARGET: i64 = 1_702_257_780;
    pub const TR_KEY_COACH_INTERNAL_ID: i64 = 1_768_842_360;
    pub const TR_KEY_COACH_CAT_ID: i64 = 1_667_331_175;
    pub const TR_KEY_COACH_RATING: i64 = 1_464_367_445;
    pub const TR_KEY_COACH_RATING_CUR: i64 = 1_298_233_430;

    pub const TR_COACH_CAT_KEYS: [(i32, i64); 9] = [
        (0, 1_635_406_945),
        (1, 1_986_414_667),
        (2, 1_735_347_302),
        (3, 1_634_359_617),
        (4, 1_499_550_774),
        (5, 1_431_654_497),
        (6, 2_001_225_337),
        (7, 1_363_685_972),
        (8, 1_903_259_225),
    ];

    pub const TR_EV_ASSIGN_COACH: i64 = 1_131_895_105;
    pub const TR_EV_UNASSIGN_COACH: i64 = 1_817_538_425;
    pub const TR_EV_CLEAR_COACHES: i64 = 1_885_876_307;

    // ---- Training: Mentoring Groups (`TeamTrainingReference` + `MentoringGroupReference`) ----
    pub const TR_PROP_MENTORING_GROUPS: i64 = 2_035_896_393;
    pub const TR_KEY_MG_LIST: i64 = 1_178_874_724;
    pub const TR_PROP_MENTORING_PLAYERS: i64 = 1_734_763_623;
    pub const TR_KEY_MG_ELIGIBLE: i64 = 1_800_099_193;
    pub const MG_PROP_NAME: i64 = 1_851_878_757;
    pub const MG_PROP_MEMBERS: i64 = 1_919_492_167;
    pub const MG_PROP_COUNT: i64 = 1_668_771_444;

    pub const TR_EV_MENTORING_ADD: i64 = 63;
    pub const TR_EV_MENTORING_DELETE: i64 = 62;
    pub const MG_EV_EDIT: i64 = 64;
    pub const MG_EV_RENAME: i64 = 74;
    pub const MG_EV_CLEAR_CACHE: i64 = 1_886_810_230;

    // ---- Training: Weekly Calendar & Schedule Library (`CalendarReference` + `CustomTrainingScheduleReference`) ----
    pub const CAL_PROP_DAYS: i64 = 1_129_607_749;
    pub const CAL_PROP_MONTHS: i64 = 1_769_027_937;
    pub const CAL_PROP_WEEKS_OVERVIEW: i64 = 1_769_563_753;
    pub const CAL_PROP_MONTH_WEEKS: i64 = 1_665_751_128;
    pub const CAL_WEEK_DAY_KEYS: [i64; 7] = [
        1_634_156_874,
        1_647_863_621,
        1_145_392_971,
        894_134_647,
        896_222_262,
        1_467_305_014,
        927_363_683,
    ];
    pub const CAL_WEEK_KEY_START_DATE: i64 = 1_415_080_048;
    pub const CAL_WEEK_KEY_SCHED_NAME: i64 = 1_265_135_697;
    pub const CAL_GENERAL_KIND_FIRST_TEAM_MATCH: i32 = 0;

    pub const TR_PROP_CURRENT_WEEK_STRINGS: i64 = 1_715_882_822;
    pub const TR_PROP_PHASE: i64 = 911_159_367;
    pub const TR_PROP_RATING: i64 = 863_266_631;

    pub const CAL_KEY_DATE: i64 = 1_131_498_817;
    pub const CAL_KEY_DAY_NAME: i64 = 2_019_977_333;
    pub const CAL_KEY_SLOTS: i64 = 1_764_833_643;
    pub const CAL_KEY_IS_MATCH: i64 = 1_232_295_529;

    pub const CAL_KEY_SLOT_CAN_EDIT: i64 = 1_299_866_233;
    pub const CAL_KEY_SLOT_IDX: i64 = 1_382_758_229;
    pub const CAL_KEY_SESSION_ID: i64 = 1_330_735_726;
    pub const CAL_KEY_SESSION_NAME: i64 = 1_781_943_364;
    pub const CAL_KEY_CAT_ID: i64 = 1_111_705_668;
    pub const CAL_KEY_MATCH_TEAM: i64 = 1_415_930_221;
    pub const CAL_KEY_SLOT_KIND: i64 = 1_332_900_694;
    pub const CAL_SLOT_KIND_MATCH: i32 = 1001;
    pub const CAL_KEY_SLOT_OPPONENT: i64 = 1_668_566_864;

    pub const CAL_EV_BEGIN_WEEK_EDIT: i64 = 1_222_759_635;
    pub const CAL_EV_SELECT_SESSION: i64 = 1_483_633_258;
    pub const CAL_EV_CONFIRM_SESSION: i64 = 3_824_478_846;
    pub const CAL_EV_COMMIT_WEEK: i64 = 4_108_082_463;
    pub const CAL_EV_CANCEL_WEEK: i64 = 4_108_082_471;
    pub const CAL_EV_CONFIRM_SCHEDULE: i64 = 1_632_595_570;

    pub const CAL_SCHED_KEY_CONTROL: i64 = 1_832_409_396;
    pub const CAL_SCHED_KEY_MANAGER_CTRL: i64 = 1_986_096_245;
    pub const CAL_SCHED_KEY_STAFF_REF: i64 = 1_313_885_274;
    pub const CAL_SCHED_KEY_NULL_SLOT: i64 = 1_698_255_955;
    pub const CAL_SCHED_KEY_DESCRIPTOR: i64 = 1_702_257_780;
    pub const CAL_SCHED_NO_STAFF_ID: i64 = -8_388_609;

    // ---- Training: bindings tree (`TREE`, plugin >= 0.4.4) ----
    // Paths from FM27AutoTraining's source (kase93, MIT); verified live on FM27 27.2.1 with plugin 0.4.4.
    pub const TREE_MANAGER: &'static str = "@game.GameCurrentManager";
    pub const TREE_MAIN_TEAM: &'static str = "@game.GameCurrentManagerClubTeam.Club.MainTeam";
    /// Youth team (verified live on FM27 27.2.1: resolves to the club's U19s, whose calendar
    /// reference carries that team and whose control record names the youth coach).
    pub const TREE_YOUTH_TEAM: &'static str = "@game.GameCurrentManagerClubTeam.Club.YouthTeam";
    pub const TREE_CALENDAR: &'static str = "~Human.TrainingCalendar";
    /// Week reads; the first one is null past the plannable horizon.
    pub const TREE_WEEK_READS: [&'static str; 7] = [
        "calendar.TrainingScheduleWeek",
        "calendar.TrainingScheduleWeek.WeekStartDate",
        "calendar.TrainingScheduleWeek.CanEditTrainingSchedule",
        "calendar.TrainingScheduleWeek.TrainingScheduleID",
        "calendar.TrainingScheduleWeek.TrainingScheduleName",
        "Human.TrainingCalendar.GeneralTrainingHumanControlled",
        "calendar",
    ];
    /// FM only materialises the training-control record once this whole model context is bound.
    pub const TREE_WEEK_BINDS: [&'static str; 8] = [
        "Human.UniqueId",
        "team.UniqueId",
        "Human.CustomTrainingSchedule",
        "Human.TrainingCalendar.IsTrainingCalendar",
        "Human.TrainingCalendar.TrainingScheduleWeek",
        "Human.CustomTrainingSchedule.TrainingScheduleDropdownName",
        "Human.CustomTrainingSchedule.CanSave",
        "Human.CustomTrainingSchedule.TrainingScheduleDropdown",
    ];
    pub const TREE_WEEKS_PER_CALL: usize = 8;
    pub const TREE_WAIT_MS: u64 = 4_000;

    pub const SCHED_PROP_ALL_LIST: i64 = 2_004_448_103;
    pub const SCHED_KEY_HEADER: i64 = 1_383_036_740;
    pub const SCHED_KEY_CHILDREN: i64 = 876_950_356;
    pub const SCHED_KEY_TYPE: i64 = 1_954_115_685;
    pub const SCHED_KEY_IS_CUSTOM: i64 = 1_886_745_411;
    pub const SCHED_KEY_BUILTIN_CAT: i64 = 1_953_723_504;
    pub const SCHED_KEY_MATCH_COUNT: i64 = 1_953_713_495;
    pub const SCHED_KEY_SUB_VARIANT: i64 = 1_953_715_785;
    pub const SCHED_KEY_UID: i64 = 1_970_170_212;
    pub const SCHED_KEY_DESC: i64 = 1_953_719_397;
    pub const SCHED_KEY_NAME: i64 = 1_851_878_757;
    pub const SCHED_EV_BEGIN_CUSTOM: i64 = 1_132_029_239;
    pub const SCHED_LOAD_MENU_TYPE: i64 = 1;
    pub const SCHED_LOAD_MENU_ACTION: i64 = 10;

    // ---- Training: Batch `.fmf` Schedule Import (`FM.UI.ApplicationReference`, plugin >= 0.4.3) ----
    pub const APP_PAIRS: &'static str = "825307168=5";
    pub const APP_PROP_FILE_LIST: i64 = 1_383_756_653;
    pub const APP_EV_LOAD_ADDON: i64 = 1_330_932_841;
    pub const ADDON_TYPE_TRAINING_SCHEDULE: i64 = 0;
    pub const ADDON_KEY_TYPE: i64 = 825_241_632;
    pub const ADDON_KEY_TEAM: i64 = 1_415_930_221;
    pub const ADDON_KEY_FILTER: i64 = 809_794_151;
    pub const ADDON_KEY_FLAG0: i64 = 1_835_095_914;
    pub const ADDON_KEY_NEG1_A: i64 = 1_517_171_530;
    pub const ADDON_KEY_NEG1_B: i64 = 1_634_560_109;
    pub const ADDON_KEY_SELECTED: i64 = 1_936_487_524;

    pub const FILE_ENTRY_KEY_IS_DIR: i64 = 542_196_834;
    pub const FILE_ENTRY_KEY_DATE: i64 = 1_131_498_817;
    pub const FILE_ENTRY_KEY_NAME: i64 = 1_851_878_758;
    pub const FILE_ENTRY_KEY_DESC: i64 = 1_684_370_275;
    pub const FILE_ENTRY_KEY_SMALL_MSG: i64 = 840_966_176;
    pub const FILE_ENTRY_KEY_LONG_NAME: i64 = 1_818_715_758;
    pub const FILE_ENTRY_KEY_EXT: i64 = 1_129_214_285;
    pub const FILE_ENTRY_KEY_FOLDER: i64 = 1_718_052_462;
    pub const FILE_ENTRY_KEY_EXTRA1: i64 = 1_094_201_376;
    pub const FILE_ENTRY_KEY_EXTRA2: i64 = 2_037_395_809;

    // ---- Pair-string builders (no raw IDs outside `FmbIds`) ----

    pub fn tactic_pairs(c: BridgeContext) -> String {
        format!(
            "{}={};{}={};{}={};{}={}",
            Self::PAIR_TYPE_KEY,
            Self::PAIR_TYPE_TACTIC,
            Self::PAIR_SESSION_KEY,
            Self::PAIR_SESSION_DEFAULT,
            Self::PAIR_TACTIC_FLAG_KEY,
            Self::PAIR_TACTIC_FLAG_VAL,
            Self::KEY_PERSON_ID,
            c.team
        )
    }

    pub fn training_pairs(c: BridgeContext) -> String {
        format!(
            "{}={};{}={};{}={};{}={}",
            Self::PAIR_TYPE_KEY,
            Self::PAIR_TYPE_TRAINING,
            Self::PAIR_SESSION_KEY,
            Self::PAIR_SESSION_DEFAULT,
            Self::REF_TEAM_TRAINING_MANAGER,
            c.manager,
            Self::REF_TEAM_TRAINING_TEAM,
            c.team
        )
    }

    pub fn player_training_pairs(c: BridgeContext, person_id: i64) -> String {
        format!(
            "{}={};{}={};{}={};{}={};{}={}",
            Self::PAIR_TYPE_KEY,
            Self::PAIR_TYPE_PLAYER_TRAINING,
            Self::PAIR_SESSION_KEY,
            Self::PAIR_SESSION_DEFAULT,
            Self::REF_TEAM_TRAINING_MANAGER,
            c.manager,
            Self::PAIR_PT_PLAYER_KEY,
            person_id,
            Self::PAIR_PT_FLAG_KEY,
            Self::PAIR_PT_FLAG_VAL
        )
    }

    pub fn mentoring_group_pairs(c: BridgeContext, group_id: i64) -> String {
        format!(
            "{}={};{}={};{}={};{}={}",
            Self::PAIR_TYPE_KEY,
            Self::PAIR_TYPE_MENTORING_GROUP,
            Self::PAIR_SESSION_KEY,
            Self::PAIR_SESSION_DEFAULT,
            Self::PAIR_FOCUS_TEAM_KEY,
            c.team,
            Self::PAIR_MG_GROUP_KEY,
            group_id
        )
    }

    pub fn calendar_training_pairs(c: BridgeContext) -> String {
        format!(
            "{}={};{}={};{}={};{}={};{}={}",
            Self::PAIR_CAL_MODE_KEY,
            Self::PAIR_CAL_MODE_TRAINING,
            Self::PAIR_TYPE_KEY,
            Self::PAIR_TYPE_CALENDAR,
            Self::PAIR_SESSION_KEY,
            Self::PAIR_SESSION_DEFAULT,
            Self::REF_CALENDAR_MANAGER,
            c.manager,
            Self::REF_CALENDAR_TEAM,
            c.team
        )
    }

    pub fn calendar_general_pairs(c: BridgeContext) -> String {
        format!(
            "{}={};{}={};{}={};{}={};{}={}",
            Self::PAIR_CAL_MODE_KEY,
            Self::PAIR_CAL_MODE_GENERAL,
            Self::PAIR_TYPE_KEY,
            Self::PAIR_TYPE_CALENDAR,
            Self::PAIR_SESSION_KEY,
            Self::PAIR_SESSION_DEFAULT,
            Self::REF_CALENDAR_MANAGER,
            c.manager,
            Self::REF_CALENDAR_TEAM,
            c.team
        )
    }

    pub fn custom_schedule_pairs(c: BridgeContext) -> String {
        format!(
            "{}={};{}={};{}={};{}={}",
            Self::PAIR_TYPE_KEY,
            Self::PAIR_TYPE_CUSTOM_SCHEDULE,
            Self::PAIR_SESSION_KEY,
            Self::PAIR_SESSION_DEFAULT,
            Self::REF_CALENDAR_MANAGER,
            c.manager,
            Self::REF_CALENDAR_TEAM,
            c.team
        )
    }

    pub fn comp_pairs(comp_id: i64) -> String {
        Self::team_pairs(comp_id)
    }

    pub fn sp_pairs(c: BridgeContext) -> String {
        format!(
            "{}={};{}={};{}={};{}={}",
            Self::PAIR_TYPE_KEY,
            Self::PAIR_TYPE_SET_PIECE,
            Self::PAIR_SESSION_KEY,
            Self::PAIR_SESSION_DEFAULT,
            Self::REF_TEAM_TRAINING_MANAGER,
            c.manager,
            Self::KEY_PERSON_ID,
            c.team
        )
    }

    pub fn team_pairs(id: i64) -> String {
        format!(
            "{}={};{}={};{}={}",
            Self::PAIR_TYPE_KEY,
            Self::PAIR_TYPE_PERSON_OR_TEAM,
            Self::PAIR_SESSION_KEY,
            Self::PAIR_SESSION_DEFAULT,
            Self::KEY_PERSON_ID,
            id
        )
    }

    pub fn person_pairs(id: i64) -> String {
        Self::team_pairs(id)
    }

    /// `NationReference` pairs for fmsave `nation_id` (same pair layout as teams/people).
    pub fn nation_pairs(nat_id: i64) -> String {
        Self::team_pairs(Self::focus_nation(nat_id))
    }

    /// `NationReference` pairs for any FM area id (continent, region or nation): the reference type is not
    /// checked by the game, only the id decides which area is read.
    pub fn area_pairs(area_id: i64) -> String {
        Self::team_pairs(area_id)
    }

    /// Pitch position (bits + slot) for an app position code (`GK`, `DL`, `DC`, `DR`, `WBL`, `WBR`, `DM`,
    /// `ML`, `MC`, `MR`, `AML`, `AMC`, `AMR`, `ST`); `None` for codes the focus pitch doesn't have.
    pub fn focus_position(code: &str, in_possession: bool) -> Option<BridgeFocusPosition> {
        Self::FOCUS_PITCH
            .iter()
            .find(|(c, _, _)| c.eq_ignore_ascii_case(code.trim()))
            .map(|&(_, bits, slot)| BridgeFocusPosition { bits, in_possession, slot })
    }

    pub fn search_pairs() -> String {
        format!(
            "{}={};{}={};{}={};{}={}",
            Self::PAIR_TYPE_KEY,
            Self::PAIR_TYPE_SEARCH,
            Self::PAIR_SESSION_KEY,
            Self::PAIR_SESSION_DEFAULT,
            Self::PAIR_SEARCH_FLAG1_KEY,
            Self::PAIR_SEARCH_FLAG1_VAL,
            Self::PAIR_SEARCH_FLAG2_KEY,
            Self::PAIR_SEARCH_FLAG2_VAL
        )
    }

    pub fn action_pairs(action_id: i64) -> String {
        format!(
            "{}={};{}={};{}={}",
            Self::PAIR_TYPE_KEY,
            Self::PAIR_TYPE_ACTION,
            Self::PAIR_SESSION_KEY,
            Self::PAIR_SESSION_DEFAULT,
            Self::PAIR_ACTION_KEY,
            action_id
        )
    }

    pub fn focus_pairs(c: BridgeContext, focus_id: i64) -> String {
        format!(
            "{}={};{}={};{}={};{}={};{}={}",
            Self::PAIR_TYPE_KEY,
            Self::PAIR_TYPE_FOCUS,
            Self::PAIR_SESSION_KEY,
            Self::PAIR_SESSION_DEFAULT,
            Self::REF_TEAM_TRAINING_MANAGER,
            c.manager,
            Self::PAIR_FOCUS_TEAM_KEY,
            c.team,
            Self::FOCUS_ID,
            focus_id
        )
    }

    pub fn focus_info_pairs(c: BridgeContext) -> String {
        format!(
            "{}={};{}={};{}={};{}={}",
            Self::PAIR_TYPE_KEY,
            Self::PAIR_TYPE_SCOUTING_INFO,
            Self::PAIR_SESSION_KEY,
            Self::PAIR_SESSION_DEFAULT,
            Self::REF_TEAM_TRAINING_MANAGER,
            c.manager,
            Self::PAIR_FOCUS_TEAM_KEY,
            c.team
        )
    }

    pub const fn focus_nation(nat_id: i64) -> i64 {
        Self::FOCUS_NATION_BASE + nat_id
    }

    // ---- Table lookups ----

    pub fn role_spec(role_id: &str) -> Option<&'static TacticRoleSpec> {
        Self::TACTIC_ROLES.iter().find(|r| r.id == role_id)
    }

    pub fn tactic_role(role_id: &str) -> Option<&'static TacticRoleSpec> {
        Self::role_spec(role_id)
    }

    pub fn role_bits(role_id: &str) -> Option<u64> {
        Self::role_spec(role_id).map(|r| r.bits)
    }

    pub fn ti_spec(key: &str) -> Option<&'static TacticTiSpec> {
        Self::TACTIC_TIS.iter().find(|t| t.key == key)
    }

    pub fn pi_spec(name: &str) -> Option<&'static TacticPiSpec> {
        Self::TACTIC_PIS.iter().find(|p| p.name == name)
    }

    pub const fn attr_by_fm_id(id: i64) -> Option<Attr> {
        if id >= 0 && (id as usize) < Attr::COUNT {
            Some(Self::PERSON_ATTR_KEYS[id as usize])
        } else {
            None
        }
    }

    pub fn person_pos_by_bit(bit: u64) -> Option<(&'static str, &'static [&'static str])> {
        Self::PERSON_POS_KEYS
            .iter()
            .find(|(b, _, _)| *b == bit)
            .map(|&(_, k, tags)| (k, tags))
    }

    pub fn sp_role_prefs(attacking: bool, role_key: &str) -> Option<&'static [i32]> {
        let table = if attacking {
            Self::SP_ATT_ROLES
        } else {
            Self::SP_DEF_ROLES
        };
        table.iter().find(|(k, _)| *k == role_key).map(|&(_, ids)| ids)
    }

    pub fn sp_target_label(target: i32) -> &'static str {
        Self::SP_TARGET_LABELS
            .get(usize::try_from(target).unwrap_or(0))
            .copied()
            .unwrap_or("Mixed")
    }

    /// FM in-possession / out-of-possession position bits for an app slot code
    /// (`DCL = DC + TACTIC_LEFT`, `DCR = DC + TACTIC_RIGHT`, etc.).
    pub fn ip_bits(code: &str) -> Option<u64> {
        let (base, side_flag) = split_central_side(code);
        let base_bit = match base {
            "GK" => 1,
            "DR" => 4,
            "DL" => 8,
            "DC" => 16,
            "WBR" => 32,
            "WBL" => 64,
            "DM" => 128,
            "MR" => 256,
            "ML" => 512,
            "MC" => 1_024,
            "AMR" => 2_048,
            "AML" => 4_096,
            "AMC" => 8_192,
            "ST" => 16_384,
            _ => return None,
        };
        Some(base_bit + side_flag)
    }

    /// Map low 20 FM position bits to an app slot base code.
    pub fn position(bits: u64) -> &'static str {
        let low = bits & 0xF_FFFF;
        Self::POS_BITS
            .iter()
            .find(|(bit, _)| (low & bit) != 0)
            .map(|&(_, code)| code)
            .unwrap_or("MC")
    }
}

/// Options for [`FmbClient::apply_tactic`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ApplyTacticOptions {
    /// When `true`, creates a new tactic slot in FM27 first (refusing at 3 tactics).
    pub create: bool,
}

// ============================================================================
// Bridge Protocol Client
// ============================================================================

/// High-level client for `TacticalBibleBridge` (`127.0.0.1:27029` line protocol).
pub struct FmbClient<T: BridgeTransport> {
    transport: T,
    lang: Lang,
    state: Option<BridgeStatus>,
    checked_at: Option<Instant>,
    status_throttle: Duration,
    routine_timeout: Duration,
    routine_max_polls: Option<usize>,
    recording: BridgeRecording,
    person_ids: HashMap<String, i64>,
}

impl<T: BridgeTransport> FmbClient<T> {
    pub const STATUS_THROTTLE_MS: u64 = 15_000;
    pub const ROUTINE_TIMEOUT_MS: u64 = 120_000;
    pub const DEFAULT_TIMEOUT_MS: u64 = 15_000;
    pub const PING_TIMEOUT_MS: u64 = 2_500;
    pub const READ_TIMEOUT_MS: u64 = 20_000;
    pub const READ_CHUNK_SIZE: usize = 60;
    /// Sends per formation move or role change before giving up; FM drops events it gets while still busy.
    pub const MOVE_ATTEMPTS: usize = 3;
    /// Read-back delays after each move or role send before re-sending it (900 ms in total, as six 150 ms polls were).
    pub const MOVE_POLL_MS: [u64; 6] = [35, 65, 110, 150, 240, 300];

    pub fn new(transport: T, lang: Lang) -> Self {
        Self {
            transport,
            lang,
            state: None,
            checked_at: None,
            status_throttle: Duration::from_millis(Self::STATUS_THROTTLE_MS),
            routine_timeout: Duration::from_millis(Self::ROUTINE_TIMEOUT_MS),
            routine_max_polls: None,
            recording: BridgeRecording::default(),
            person_ids: HashMap::new(),
        }
    }

    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    pub fn into_transport(self) -> T {
        self.transport
    }

    pub fn state(&self) -> Option<&BridgeStatus> {
        self.state.as_ref()
    }

    pub fn recording(&self) -> &BridgeRecording {
        &self.recording
    }

    /// Session cache mapping `fmsave` `unique_id` -> FM runtime `person_id`.
    pub fn person_id_cache(&self) -> &HashMap<String, i64> {
        &self.person_ids
    }

    /// Seed the session `unique_id -> person_id` cache.
    pub fn seed_person_ids(&mut self, map: &HashMap<String, i64>) {
        for (uniq, &pid) in map {
            let u = uniq.trim();
            if !u.is_empty() && pid != 0 {
                self.person_ids.insert(u.to_string(), pid);
            }
        }
    }

    pub fn with_routine_timeout_ms(mut self, ms: u64) -> Self {
        self.routine_timeout = Duration::from_millis(ms);
        self
    }

    pub fn with_routine_max_polls(mut self, max_polls: usize) -> Self {
        self.routine_max_polls = Some(max_polls);
        self
    }

    pub fn with_status_throttle_ms(mut self, ms: u64) -> Self {
        self.status_throttle = Duration::from_millis(ms);
        self
    }

    #[inline]
    fn l<'a>(&self, pt: &'a str, en: &'a str) -> &'a str {
        self.lang.pick(pt, en)
    }

    // ---- Low-level line protocol ----

    pub fn call(&mut self, cmd: &str, timeout_ms: u64) -> Result<String, BridgeError> {
        self.transport.call(cmd, timeout_ms)
    }

    /// Runs `check` after each delay in `delays_ms` until it yields `Some`, so a read-back returns as soon
    /// as FM catches up instead of after a fixed worst-case sleep. Returns `None` when the schedule runs out.
    /// `BridgeError::Transport` stops polling immediately; transient non-transport read hiccups retry across
    /// the remaining delays and only fail if the final poll also errors.
    fn poll_until<R>(
        &mut self,
        delays_ms: &[u64],
        mut check: impl FnMut(&mut Self) -> Result<Option<R>, BridgeError>,
    ) -> Result<Option<R>, BridgeError> {
        let mut last_err: Option<BridgeError> = None;
        for &ms in delays_ms {
            self.transport.sleep_ms(ms);
            match check(self) {
                Ok(Some(r)) => return Ok(Some(r)),
                Ok(None) => last_err = None,
                Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
                Err(e) => last_err = Some(e),
            }
        }
        match last_err {
            Some(e) => Err(e),
            None => Ok(None),
        }
    }

    pub fn ok(&mut self, cmd: &str, timeout_ms: u64) -> Result<String, BridgeError> {
        let r = self.call(cmd, timeout_ms)?;
        if !r.starts_with("OK") {
            return Err(BridgeError::Protocol(if r.is_empty() {
                "no reply".to_string()
            } else {
                r
            }));
        }
        Ok(if r.len() > 3 {
            r[3..].to_string()
        } else {
            String::new()
        })
    }

    /// Check bridge status (`PING` + `VERSION`), throttled to 15s unless `force` is true.
    pub fn status(&mut self, force: bool) -> BridgeStatus {
        if !force {
            if let (Some(ts), Some(st)) = (self.checked_at, self.state.as_ref()) {
                if ts.elapsed() < self.status_throttle {
                    return st.clone();
                }
            }
        }
        let st = self.fetch_status();
        self.state = Some(st.clone());
        self.checked_at = Some(Instant::now());
        st
    }

    fn fetch_status(&mut self) -> BridgeStatus {
        match self.call("PING", Self::PING_TIMEOUT_MS) {
            Ok(p) if p.starts_with("PONG") => {
                let mut version = String::new();
                let mut fm = String::new();
                if let Ok(v) = self.ok("VERSION", Self::PING_TIMEOUT_MS) {
                    let mut parts = v.split(' ');
                    if let Some(a) = parts.next() {
                        version = a.to_string();
                    }
                    if let Some(b) = parts.next() {
                        fm = b.to_string();
                    }
                }
                BridgeStatus {
                    ok: true,
                    ready: p.contains("ready"),
                    version,
                    fm,
                    err: None,
                }
            }
            Ok(other) => BridgeStatus {
                ok: false,
                ready: false,
                version: String::new(),
                fm: String::new(),
                err: Some(if other.is_empty() {
                    "no reply".to_string()
                } else {
                    other
                }),
            },
            Err(e) => BridgeStatus {
                ok: false,
                ready: false,
                version: String::new(),
                fm: String::new(),
                err: Some(e.to_string()),
            },
        }
    }

    /// Batched `READ` of `(ref_type_short, pairs, prop_id)` tuples (chunks of 60).
    pub fn read(&mut self, reqs: &[(&str, &str, i64)]) -> Result<Vec<Option<Value>>, BridgeError> {
        self.read_at(reqs, None)
    }

    /// Batched `READ` or `READAT <at>` (use `Some("auto")` for screen-scoped properties
    /// such as FM27 set-piece routines on plugin >= 0.3).
    pub fn read_at(
        &mut self,
        reqs: &[(&str, &str, i64)],
        at: Option<&str>,
    ) -> Result<Vec<Option<Value>>, BridgeError> {
        let mut out = Vec::with_capacity(reqs.len());
        for chunk in reqs.chunks(Self::READ_CHUNK_SIZE) {
            let prefix = match at {
                Some(a) => format!("READAT {a} "),
                None => "READ ".to_string(),
            };
            let body = chunk
                .iter()
                .map(|(ty, pairs, prop)| format!("FM.UI.{ty}|{pairs}|{prop}"))
                .collect::<Vec<_>>()
                .join(";;");
            let r = self.ok(&format!("{prefix}{body}"), Self::READ_TIMEOUT_MS)?;
            let parts: Vec<&str> = r.split('\x1e').collect();
            for j in 0..chunk.len() {
                let p = parts.get(j).copied().unwrap_or("ERR");
                if p.starts_with("ERR") {
                    out.push(None);
                    continue;
                }
                let cleaned: String = p
                    .chars()
                    .map(|ch| if (ch as u32) <= 0x1F { ' ' } else { ch })
                    .collect();
                match serde_json::from_str::<Value>(&cleaned) {
                    Ok(v) => out.push(Some(v)),
                    Err(_) => out.push(None),
                }
            }
        }
        Ok(out)
    }

    /// `WRITE FM.UI.<ref_type>|<pairs>|<prop> <json>`.
    pub fn write(
        &mut self,
        ref_type: &str,
        pairs: &str,
        prop: i64,
        val: &Value,
    ) -> Result<String, BridgeError> {
        let encoded =
            serde_json::to_string(val).map_err(|e| BridgeError::Parse(e.to_string()))?;
        self.ok(
            &format!("WRITE FM.UI.{ref_type}|{pairs}|{prop} {encoded}"),
            Self::DEFAULT_TIMEOUT_MS,
        )
    }

    /// `SENDJ <ev> FM.UI.<ref_type> <pairs> <json>`.
    pub fn send(
        &mut self,
        ev: i64,
        ref_type: &str,
        pairs: &str,
        rec: &Value,
    ) -> Result<String, BridgeError> {
        let encoded =
            serde_json::to_string(rec).map_err(|e| BridgeError::Parse(e.to_string()))?;
        self.ok(
            &format!("SENDJ {ev} FM.UI.{ref_type} {pairs} {encoded}"),
            Self::DEFAULT_TIMEOUT_MS,
        )
    }

    // ---- Live event recorder ----

    /// Start recording FM27 UI events (`RECORD 1` + flush `EVENTS`).
    pub fn rec_start(&mut self) -> Result<(), BridgeError> {
        self.ok("RECORD 1", Self::DEFAULT_TIMEOUT_MS)?;
        self.ok("EVENTS", Self::DEFAULT_TIMEOUT_MS)?;
        self.recording = BridgeRecording {
            on: true,
            out: String::new(),
        };
        Ok(())
    }

    /// Collect recorded events via `EVENTS`, store formatted JSON in `self.recording`,
    /// and return the captured event count.
    pub fn rec_stop(&mut self) -> Result<usize, BridgeError> {
        let r = self.ok("EVENTS", Self::DEFAULT_TIMEOUT_MS)?;
        let evs: Vec<Value> = if r.is_empty() {
            Vec::new()
        } else {
            r.split('\x1e')
                .filter(|s| !s.is_empty())
                .map(|x| serde_json::from_str(x).unwrap_or_else(|_| Value::String(x.to_string())))
                .collect()
        };
        let count = evs.len();
        let payload = json!({
            "fm": self.state.as_ref().map(|s| s.fm.as_str()),
            "plugin": self.state.as_ref().map(|s| s.version.as_str()),
            "events": evs,
        });
        let out = serde_json::to_string_pretty(&payload)
            .map_err(|e| BridgeError::Parse(e.to_string()))?;
        self.recording = BridgeRecording { on: false, out };
        Ok(count)
    }

    // ---- JSON helpers over plugin format ----

    pub fn field(rec: Option<&Value>, key: i64) -> Option<&Value> {
        let entries = rec?.get("entries")?.as_array()?;
        entries
            .iter()
            .find(|x| x.as_array().and_then(|a| a.first()).and_then(Value::as_i64) == Some(key))
            .and_then(|x| x.as_array())
            .and_then(|a| a.get(2))
    }

    pub fn num_i64(val: Option<&Value>) -> Option<i64> {
        let v = val?;
        if let Some(i) = v.as_i64() {
            return Some(i);
        }
        if let Some(u) = v.as_u64() {
            return i64::try_from(u).ok();
        }
        if let Some(f) = v.as_f64() {
            return f.is_finite().then_some(f.round() as i64);
        }
        if let Some(s) = v.as_str() {
            let t = s.trim();
            if let Ok(i) = t.parse::<i64>() {
                return Some(i);
            }
            if let Ok(f) = t.parse::<f64>() {
                if f.is_finite() {
                    return Some(f.round() as i64);
                }
            }
        }
        None
    }

    pub fn num_i32(val: Option<&Value>, default: i32) -> i32 {
        Self::num_i64(val)
            .and_then(|n| i32::try_from(n).ok())
            .unwrap_or(default)
    }

    pub fn num_u64(val: Option<&Value>) -> Option<u64> {
        let v = val?;
        if let Some(u) = v.as_u64() {
            return Some(u);
        }
        if let Some(i) = v.as_i64() {
            return u64::try_from(i).ok();
        }
        if let Some(s) = v.as_str() {
            let t = s.trim();
            if let Ok(u) = t.parse::<u64>() {
                return Some(u);
            }
            if let Ok(f) = t.parse::<f64>() {
                if f.is_finite() && f >= 0.0 {
                    return Some(f.round() as u64);
                }
            }
        }
        if let Some(f) = v.as_f64() {
            if f.is_finite() && f >= 0.0 {
                return Some(f.round() as u64);
            }
        }
        None
    }

    pub fn pair_opt(ref_val: Option<&Value>, key: i64) -> Option<i64> {
        let pairs = ref_val?.get("pairs")?.as_array()?;
        pairs
            .iter()
            .find(|p| p.as_array().and_then(|a| a.first()).and_then(Value::as_i64) == Some(key))
            .and_then(|p| p.as_array())
            .and_then(|a| a.get(1))
            .and_then(|v| Self::num_i64(Some(v)))
    }

    pub fn pair(ref_val: Option<&Value>, key: i64) -> i64 {
        Self::pair_opt(ref_val, key).unwrap_or(0)
    }

    pub fn items(list: Option<&Value>) -> Vec<&Value> {
        list.and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| {
                        let pair = x.as_array()?;
                        (pair.len() == 2).then_some(&pair[1])
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// FM display strings come as `"\u{0001}<formatting>\u{0002}<text>\u{0001}"`: keep the text.
    pub fn text(val: Option<&Value>) -> String {
        val.and_then(Value::as_str)
            .map(|s| {
                s.rsplit('\x02')
                    .next()
                    .unwrap_or("")
                    .replace('\x01', "")
                    .trim()
                    .to_string()
            })
            .unwrap_or_default()
    }

    pub fn bool_val(val: Option<&Value>) -> Option<bool> {
        let v = val?;
        if let Some(b) = v.as_bool() {
            return Some(b);
        }
        if let Some(s) = v.as_str() {
            let t = s.trim();
            if t.eq_ignore_ascii_case("true") || t == "1" {
                return Some(true);
            }
            if t.eq_ignore_ascii_case("false") || t == "0" {
                return Some(false);
            }
        }
        if let Some(n) = v.as_i64() {
            return Some(n != 0);
        }
        None
    }

    // ---- Context & Active Tactic ----

    /// Discover `(manager, team)` IDs from `REFS` (`TeamTrainingReference`, `CalendarReference`,
    /// or `ScoutingInfoReference`), ignoring cached references from earlier FM sessions.
    pub fn context(&mut self) -> Result<BridgeContext, BridgeError> {
        let refs = self.ok("REFS", Self::DEFAULT_TIMEOUT_MS)?;
        let mut live_session: Option<i64> = None;
        let mut map: HashMap<String, HashMap<i64, i64>> = HashMap::new();
        for raw_part in refs.split(" | ") {
            let mut part = raw_part.trim();
            if let Some(rest) = part.strip_prefix("session=") {
                let (tok, tail) = match rest.find(' ') {
                    Some(sp) => (&rest[..sp], rest[sp + 1..].trim()),
                    None => (rest, ""),
                };
                if let Ok(s) = tok.trim().parse::<i64>() {
                    if s > 0 {
                        live_session = Some(s);
                    }
                }
                part = tail;
            }
            let Some(eq) = part.find('=') else {
                continue;
            };
            let ty = part[..eq].trim();
            let mut kv_map = HashMap::new();
            for kv in part[eq + 1..].split(';') {
                if let Some((k, v)) = kv.split_once('=') {
                    if let (Ok(ki), Ok(vi)) = (k.trim().parse::<i64>(), v.trim().parse::<i64>()) {
                        kv_map.insert(ki, vi);
                    }
                }
            }
            map.insert(ty.to_string(), kv_map);
        }
        let session_matches = |kv: &HashMap<i64, i64>| -> bool {
            match (live_session, kv.get(&FmbIds::PAIR_SESSION_KEY).copied()) {
                (Some(live), Some(ref_sess)) if ref_sess != 0 => ref_sess == live,
                _ => true,
            }
        };
        let candidates = [
            (
                FmbIds::REF_TEAM_TRAINING,
                FmbIds::REF_TEAM_TRAINING_MANAGER,
                FmbIds::REF_TEAM_TRAINING_TEAM,
            ),
            (
                FmbIds::REF_CALENDAR,
                FmbIds::REF_CALENDAR_MANAGER,
                FmbIds::REF_CALENDAR_TEAM,
            ),
            (
                FmbIds::REF_SCOUTING_INFO,
                FmbIds::REF_TEAM_TRAINING_MANAGER,
                FmbIds::PAIR_FOCUS_TEAM_KEY,
            ),
        ];
        for (ty, mgr_key, team_key) in candidates {
            if let Some(kv) = map.get(ty) {
                if !session_matches(kv) {
                    continue;
                }
                if let Some(&team) = kv.get(&team_key) {
                    if team != 0 {
                        let manager = kv.get(&mgr_key).copied().unwrap_or(0);
                        return Ok(BridgeContext { manager, team });
                    }
                }
            }
        }
        Err(BridgeError::State(
            self.l(
                "Jogo ainda não reconhecido: abra uma vez o ecrã Treino no FM.",
                "Game not recognised yet: open the Training screen in FM once.",
            )
            .to_string(),
        ))
    }

    /// Read active tactic in FM27 (name, 11 slots + persons, selection order index).
    pub fn read_tactic(&mut self, c: BridgeContext) -> Result<BridgeTacticState, BridgeError> {
        let pairs = FmbIds::tactic_pairs(c);
        let res = self.read(&[
            ("TeamTacticReference", &pairs, FmbIds::PROP_NAME),
            ("TeamTacticReference", &pairs, FmbIds::PROP_SLOTS),
            ("TeamTacticReference", &pairs, FmbIds::PROP_SELECTION),
        ])?;
        let name = res
            .first()
            .and_then(|v| v.as_ref())
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let mut slots = Vec::new();
        for r in Self::items(res.get(1).and_then(|v| v.as_ref())) {
            let index = Self::num_i32(Self::field(Some(r), FmbIds::KEY_SLOT), -1);
            if index < 0 {
                continue;
            }
            let pos_bits = Self::num_u64(Self::field(Some(r), FmbIds::KEY_POS)).unwrap_or(0);
            let person = Self::pair(Self::field(Some(r), FmbIds::KEY_PERSON), FmbIds::KEY_PERSON_ID);
            slots.push(BridgeSlot {
                index,
                pos: FmbIds::position(pos_bits).to_string(),
                person,
            });
        }
        let mut sel_index = HashMap::new();
        for r in Self::items(res.get(2).and_then(|v| v.as_ref())) {
            let person = Self::pair(Self::field(Some(r), FmbIds::KEY_PERSON), FmbIds::KEY_PERSON_ID);
            let s = Self::num_i32(Self::field(Some(r), FmbIds::KEY_SEL), -1);
            if person != 0 && s >= 0 {
                sel_index.insert(person, s);
            }
        }
        Ok(BridgeTacticState {
            name,
            slots,
            sel_index,
        })
    }

    /// Map `fmsave unique_id (string)` -> FM runtime `person_id`.
    pub fn persons_of(&mut self, c: BridgeContext) -> Result<HashMap<String, i64>, BridgeError> {
        let tp = FmbIds::training_pairs(c);
        let list = self.read(&[(
            "TeamTrainingReference",
            &tp,
            FmbIds::PROP_TRAINING_PLAYERS,
        )])?;
        let mut seen = HashSet::new();
        let mut persons = Vec::new();
        for x in Self::items(list.first().and_then(|v| v.as_ref())) {
            let pid = Self::pair(Some(x), FmbIds::KEY_PERSON_ID);
            if pid != 0 && seen.insert(pid) {
                persons.push(pid);
            }
        }
        if persons.is_empty() {
            return Ok(HashMap::new());
        }
        let pair_strs: Vec<String> = persons.iter().map(|&p| FmbIds::person_pairs(p)).collect();
        let reqs: Vec<(&str, &str, i64)> = pair_strs
            .iter()
            .map(|ps| ("PersonReference", ps.as_str(), FmbIds::PERSON_UNIQUE_ID))
            .collect();
        let vals = self.read(&reqs)?;
        let mut map = HashMap::new();
        for (&p, val) in persons.iter().zip(vals.iter()) {
            let uid = Self::num_i64(val.as_ref()).unwrap_or(0);
            if uid > 0 {
                let u = uid.to_string();
                self.person_ids.insert(u.clone(), p);
                map.insert(u, p);
            }
        }
        Ok(map)
    }

    // ---- Place XI ----

    /// Read-back delays after placing one XI player (250 ms in total, the old fixed wait).
    const XI_POLL_MS: [u64; 3] = [40, 80, 130];
    /// Read-back delays for the new tactic after the wizard's last step.
    const CREATE_TACTIC_POLL_MS: [u64; 5] = [150, 250, 350, 400, 400];

    /// Place the app's XI into FM's active tactic, matching by position.
    pub fn apply_xi(
        &mut self,
        tactic: &Tactic,
        squad: &[Player],
    ) -> Result<BridgeXiResult, BridgeError> {
        let c = self.context()?;
        let pairs = FmbIds::tactic_pairs(c);
        let person_of = self.persons_of(c)?;
        let st = self.read_tactic(c)?;

        let mut by_base: BTreeMap<String, Vec<&SlotAssignment>> = BTreeMap::new();
        for s in &tactic.slots {
            if s.pid.is_none() {
                continue;
            }
            by_base
                .entry(slot_base_code(&s.ip_code).to_string())
                .or_default()
                .push(s);
        }
        let mut fm_by_base: BTreeMap<String, Vec<&BridgeSlot>> = BTreeMap::new();
        for s in &st.slots {
            fm_by_base.entry(s.pos.clone()).or_default().push(s);
        }

        let mut wanted: BTreeMap<i32, i64> = BTreeMap::new();
        let mut skipped: Vec<String> = Vec::new();
        for (b, mut mine) in by_base {
            mine.sort_by_key(|s| slot_lateral_order(&s.ip_code));
            let mut theirs = fm_by_base.remove(&b).unwrap_or_default();
            theirs.sort_by_key(|s| s.index);
            for (i, s) in mine.into_iter().enumerate() {
                let pid = s.pid.as_deref().unwrap_or("");
                let player = squad.iter().find(|x| x.id == pid);
                let label = player.map(|p| p.name.as_str()).unwrap_or(pid);
                let Some(fm_slot) = theirs.get(i) else {
                    skipped.push(format!(
                        "{label}: {}",
                        self.lang.pick(
                            &format!("sem casa {b} na tática do FM"),
                            &format!("no {b} slot in the FM tactic"),
                        )
                    ));
                    continue;
                };
                let person = player
                    .and_then(|p| p.meta.uid.as_deref())
                    .and_then(|uid| person_of.get(uid).copied());
                let Some(person) = person else {
                    skipped.push(format!(
                        "{label}: {}",
                        self.l("não encontrado no FM (uid)", "not found in FM (uid)")
                    ));
                    continue;
                };
                wanted.insert(fm_slot.index, person);
            }
        }

        let mut placed = 0usize;
        let mut now = st;
        for (idx, person) in wanted {
            let Some(slot) = now.slots.iter().find(|x| x.index == idx) else {
                continue;
            };
            if slot.person == person {
                continue;
            }
            let sel = now.sel_index.get(&person).copied().unwrap_or(-1);
            let rec = dyn_ref(vec![
                dyn_num(FmbIds::KEY_NUMBER, 2),
                dyn_entry(
                    FmbIds::KEY_PAYLOAD,
                    "SI.Bindable.DynamicReference",
                    dyn_ref(vec![
                        dyn_entry(FmbIds::KEY_PERSON, FmbIds::REF_PERSON, person_ref(person)),
                        dyn_num(FmbIds::KEY_SEL_IDX, sel),
                        dyn_num(FmbIds::KEY_SEL, person & 0xFF_FFFF),
                        dyn_num(FmbIds::KEY_SLOT, idx),
                    ]),
                ),
            ]);
            match self.send(FmbIds::EV_PLACE, "TeamTacticReference", &pairs, &rec) {
                Ok(_) => {
                    placed += 1;
                    now = self.read_after_place(c, idx, person)?;
                }
                Err(e) => skipped.push(format!("#{idx}: {e}")),
            }
        }
        Ok(BridgeXiResult { placed, skipped })
    }

    /// Polls until slot `idx` holds `person` (or the schedule runs out). Returns the last state read,
    /// which the next placement reuses instead of reading the tactic again.
    fn read_after_place(
        &mut self,
        c: BridgeContext,
        idx: i32,
        person: i64,
    ) -> Result<BridgeTacticState, BridgeError> {
        let mut last = None;
        self.poll_until(&Self::XI_POLL_MS, |me| {
            let s = me.read_tactic(c)?;
            let landed = s.slots.iter().any(|x| x.index == idx && x.person == person);
            last = Some(s);
            Ok(landed.then_some(()))
        })?;
        last.ok_or_else(|| {
            BridgeError::State(
                self.l(
                    "Não foi possível ler a tática após colocar o jogador.",
                    "Could not read tactic after placing player.",
                )
                .to_string(),
            )
        })
    }

    // ---- Tactic slots, tactic list, create tactic, apply full tactic ----

    /// Read IP/OOP positions and 64-bit IP/OOP role masks for all 11 FM slots.
    pub fn read_tactic_slots(
        &mut self,
        c: BridgeContext,
    ) -> Result<Vec<BridgeTacticSlotInfo>, BridgeError> {
        let p = FmbIds::tactic_pairs(c);
        let res = self.read(&[
            ("TeamTacticReference", &p, FmbIds::TACTIC_SLOTS),
            ("TeamTacticReference", &p, FmbIds::TACTIC_IP_ROLES),
            ("TeamTacticReference", &p, FmbIds::TACTIC_OOP_ROLES),
        ])?;
        let mut ip_r: HashMap<i32, u64> = HashMap::new();
        let mut oop_r: HashMap<i32, u64> = HashMap::new();
        for r in Self::items(res.get(1).and_then(|v| v.as_ref())) {
            let slot = Self::num_i32(Self::field(Some(r), FmbIds::TACTIC_SLOT_IDX), -1);
            if let Some(bits) = Self::num_u64(Self::field(Some(r), FmbIds::TACTIC_IP_ROLE)) {
                ip_r.insert(slot, bits);
            }
        }
        let oop_list = Self::field(res.get(2).and_then(|v| v.as_ref()), FmbIds::TACTIC_OOP_ROLE_LIST);
        for r in Self::items(oop_list) {
            let slot = Self::num_i32(Self::field(Some(r), FmbIds::TACTIC_SLOT_IDX), -1);
            if let Some(raw) = Self::num_u64(Self::field(Some(r), FmbIds::TACTIC_OOP_ROLE)) {
                oop_r.insert(slot, raw & !FmbIds::TACTIC_OOP_ROLE_SIDE_MASK);
            }
        }
        let mut out = Vec::new();
        for r in Self::items(res.first().and_then(|v| v.as_ref())) {
            let slot = Self::num_i32(Self::field(Some(r), FmbIds::TACTIC_SLOT_IDX), -1);
            let ip = Self::num_u64(Self::field(Some(r), FmbIds::TACTIC_IP_POS)).unwrap_or(0);
            let oop = Self::num_u64(Self::field(Some(r), FmbIds::TACTIC_OOP_POS)).unwrap_or(0);
            out.push(BridgeTacticSlotInfo {
                slot,
                ip,
                oop,
                ip_role: ip_r.get(&slot).copied(),
                oop_role: oop_r.get(&slot).copied(),
            });
        }
        Ok(out)
    }

    /// Send one formation move and wait until FM reports it. FM drops moves that arrive while it is
    /// still busy with the previous one (most of them when its Tactics screen is closed), so each move
    /// is read back and re-sent while the slot still sits at `from`. Returns whether it landed.
    fn move_confirmed(
        &mut self,
        c: BridgeContext,
        p: &str,
        slot: i32,
        from: u64,
        to: u64,
        in_possession: bool,
    ) -> Result<bool, BridgeError> {
        for _attempt in 0..Self::MOVE_ATTEMPTS {
            let rec = move_record(slot, from, to, in_possession);
            self.send(FmbIds::TACTIC_MOVE, "TeamTacticReference", p, &rec)?;
            let outcome = self.poll_until(&Self::MOVE_POLL_MS, |me| {
                let now = me.read_tactic_slots(c)?;
                let Some(s) = now.iter().find(|s| s.slot == slot) else {
                    return Ok(Some(false));
                };
                let at = if in_possession { s.ip } else { s.oop };
                if at == to {
                    return Ok(Some(true));
                }
                Ok((at != from).then_some(false))
            })?;
            if let Some(landed) = outcome {
                return Ok(landed);
            }
        }
        Ok(false)
    }

    /// Set one slot's role and wait until FM reports it, re-sending while the role read back has not
    /// changed (see `move_confirmed`). Returns whether FM now holds `bits`.
    fn role_confirmed(
        &mut self,
        c: BridgeContext,
        p: &str,
        slot: i32,
        bits: u64,
        name: &str,
        in_possession: bool,
    ) -> Result<bool, BridgeError> {
        let role_at = |now: &[BridgeTacticSlotInfo]| {
            now.iter()
                .find(|s| s.slot == slot)
                .and_then(|s| if in_possession { s.ip_role } else { s.oop_role })
        };
        let before = role_at(&self.read_tactic_slots(c)?);
        for _attempt in 0..Self::MOVE_ATTEMPTS {
            let rec = set_role_record(slot, bits, name, in_possession);
            self.send(FmbIds::TACTIC_SET_ROLE, "TeamTacticReference", p, &rec)?;
            let outcome = self.poll_until(&Self::MOVE_POLL_MS, |me| {
                let at = role_at(&me.read_tactic_slots(c)?);
                if at == Some(bits) {
                    return Ok(Some(true));
                }
                Ok((at != before).then_some(false))
            })?;
            if let Some(landed) = outcome {
                return Ok(landed);
            }
        }
        Ok(false)
    }

    /// Read FM's live tactic names from the tactic menu's "Copy Tactic" submenu.
    pub fn tactic_list(&mut self, c: BridgeContext) -> Result<Vec<String>, BridgeError> {
        let p = FmbIds::tactic_pairs(c);
        let res = self.read(&[("TeamTacticReference", &p, FmbIds::TACTIC_MENU)])?;
        let menu = res.first().and_then(|v| v.as_ref());
        let copy = Self::items(menu).into_iter().find(|m| {
            let inner = Self::field(Some(m), FmbIds::TACTIC_MENU_ITEM);
            Self::num_i32(Self::field(inner, FmbIds::KEY_NUMBER), -1) == FmbIds::TACTIC_MENU_COPY
        });
        let sub = Self::field(copy, FmbIds::TACTIC_MENU_SUB);
        Ok(Self::items(sub)
            .into_iter()
            .map(|x| {
                Self::field(Some(x), FmbIds::KEY_PAYLOAD)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            })
            .collect())
    }

    /// Create a NEW tactic in FM27 by replaying the Clean Slate wizard (no event 90!).
    /// Refuses when FM already has 3 tactics (`FmbIds::TACTIC_MAX_TACTICS`).
    pub fn create_tactic(&mut self, mut say: impl FnMut(&str)) -> Result<String, BridgeError> {
        let c = self.context()?;
        let p = FmbIds::tactic_pairs(c);
        let have = self.tactic_list(c)?;
        if have.len() >= FmbIds::TACTIC_MAX_TACTICS {
            return Err(BridgeError::State(
                self.lang
                    .pick(
                        &format!(
                            "O FM já tem {} táticas (o máximo): apague uma no FM primeiro, ou use “Aplicar no FM”, que escreve na tática activa.",
                            have.len()
                        ),
                        &format!(
                            "FM already has {} tactics (the maximum): delete one in FM first, or use “Apply in FM”, which writes into the active tactic.",
                            have.len()
                        ),
                    )
                    .to_string(),
            ));
        }
        say(self.l("A criar uma tática nova", "Creating a new tactic"));
        self.send(FmbIds::TACTIC_WIZARD_OPEN, "TeamTacticReference", &p, &Value::Null)?;
        self.transport.sleep_ms(600);
        let style_val = json!(["SI.Core.DynamicNumber", FmbIds::TACTIC_WIZARD_STYLE_BASE.to_string()]);
        self.write("TeamTacticReference", &p, FmbIds::TACTIC_WIZARD_STYLE, &style_val)?;
        self.transport.sleep_ms(3_500);
        self.send(FmbIds::TACTIC_WIZARD_NEXT, "TeamTacticReference", &p, &Value::Null)?;
        self.transport.sleep_ms(400);
        self.send(FmbIds::TACTIC_WIZARD_NEXT, "TeamTacticReference", &p, &Value::Null)?;
        self.transport.sleep_ms(400);
        self.send(FmbIds::TACTIC_WIZARD_FINISH, "TeamTacticReference", &p, &Value::Null)?;
        let mut now = Vec::new();
        self.poll_until(&Self::CREATE_TACTIC_POLL_MS, |me| {
            now = me.tactic_list(c)?;
            Ok((now.len() == have.len() + 1).then_some(()))
        })?;
        if now.len() != have.len() + 1 {
            return Err(BridgeError::State(
                self.l(
                    "O FM não criou a tática nova.",
                    "FM did not create the new tactic.",
                )
                .to_string(),
            ));
        }
        let nm = self.read(&[("TeamTacticReference", &p, FmbIds::TACTIC_NAME)])?;
        Ok(nm
            .first()
            .and_then(|v| v.as_ref())
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string())
    }

    /// Apply a full tactic to FM27's active tactic (or a newly created one if `opts.create`):
    /// IP formation, OOP formation (with cycle breaking), XI, 64-bit IP/OOP roles,
    /// player instructions, mentality, and 27 team instructions.
    pub fn apply_tactic(
        &mut self,
        t: &Tactic,
        squad: &[Player],
        opts: ApplyTacticOptions,
        mut say: impl FnMut(&str),
    ) -> Result<Vec<String>, BridgeError> {
        let st = self.status(true);
        if !version_at_least(&st.version, 0, 4, 2) {
            return Err(BridgeError::State(
                self.l(
                    "Aplicar a tática precisa do Tactical Bible Bridge 0.4.2 ou mais recente (Definições › Integrações).",
                    "Applying the tactic needs Tactical Bible Bridge 0.4.2 or newer (Settings › Integrations).",
                )
                .to_string(),
            ));
        }
        let c = self.context()?;
        let p = FmbIds::tactic_pairs(c);
        let mut done: Vec<String> = Vec::new();
        if opts.create {
            let nm = self.create_tactic(&mut say)?;
            done.push(
                self.lang
                    .pick(
                        &format!("Tática nova no FM: {nm}"),
                        &format!("New tactic in FM: {nm}"),
                    )
                    .to_string(),
            );
        }

        // 1. In-possession formation
        say(self.l("Formação", "Formation"));
        let mut want: Vec<u64> = Vec::with_capacity(t.slots.len());
        for s in &t.slots {
            match FmbIds::ip_bits(&s.ip_code) {
                Some(b) => want.push(b),
                None => {
                    return Err(BridgeError::State(
                        self.l(
                            "Posição da formação sem equivalente no FM.",
                            "Formation position with no FM equivalent.",
                        )
                        .to_string(),
                    ));
                }
            }
        }
        let cur = self.read_tactic_slots(c)?;
        let mut free = want;
        let mut movers: Vec<BridgeTacticSlotInfo> = Vec::new();
        for s in cur {
            if let Some(pos_idx) = free.iter().position(|&b| b == s.ip) {
                free.remove(pos_idx);
            } else {
                movers.push(s);
            }
        }
        let mut ip_ok = 0usize;
        for (i, s) in movers.iter().enumerate() {
            let Some(&to) = free.get(i) else {
                break;
            };
            if self.move_confirmed(c, &p, s.slot, s.ip, to, true)? {
                ip_ok += 1;
            }
        }
        done.push(
            self.lang
                .pick(
                    &format!(
                        "Formação com bola: {} ({} posições mudadas, {ip_ok} confirmadas)",
                        t.ip_form,
                        movers.len()
                    ),
                    &format!(
                        "In-possession formation: {} ({} positions moved, {ip_ok} confirmed)",
                        t.ip_form,
                        movers.len()
                    ),
                )
                .to_string(),
        );

        // 1b. Out-of-possession formation (with cycle-breaking through spare slots)
        let cur = self.read_tactic_slots(c)?;
        let mut want_oop: BTreeMap<i32, u64> = BTreeMap::new();
        let mut used_s: HashSet<i32> = HashSet::new();
        for s in &t.slots {
            let Some(ip_b) = FmbIds::ip_bits(&s.ip_code) else {
                continue;
            };
            if let Some(fm) = cur.iter().find(|x| x.ip == ip_b && !used_s.contains(&x.slot)) {
                used_s.insert(fm.slot);
                let Some(oop_b) = FmbIds::ip_bits(&s.oop_code) else {
                    return Err(BridgeError::State(
                        self.l(
                            "Posição sem bola sem equivalente no FM.",
                            "Out-of-possession position with no FM equivalent.",
                        )
                        .to_string(),
                    ));
                };
                want_oop.insert(fm.slot, oop_b);
            }
        }
        let mut pos: BTreeMap<i32, u64> = cur.iter().map(|x| (x.slot, x.oop)).collect();
        let spare: Vec<u64> = FmbIds::TACTIC_OOP_SPARE_POSITIONS
            .iter()
            .copied()
            .filter(|b| !want_oop.values().any(|&w| w == *b))
            .collect();
        let mut moved_oop = 0usize;
        let mut stuck_oop: HashSet<i32> = HashSet::new();
        for _guard in 0..40 {
            let todo: Vec<i32> = want_oop
                .iter()
                .filter_map(|(&slot, &target)| {
                    (!stuck_oop.contains(&slot) && pos.get(&slot).copied() != Some(target))
                        .then_some(slot)
                })
                .collect();
            if todo.is_empty() {
                break;
            }
            if let Some(&s) = todo.iter().find(|&&slot| {
                let target = want_oop[&slot];
                !pos.values().any(|&cur_p| cur_p == target)
            }) {
                let from = pos[&s];
                let to = want_oop[&s];
                if self.move_confirmed(c, &p, s, from, to, false)? {
                    pos.insert(s, to);
                    moved_oop += 1;
                } else {
                    stuck_oop.insert(s);
                    pos = self.read_tactic_slots(c)?.iter().map(|x| (x.slot, x.oop)).collect();
                }
            } else {
                let x = todo[0];
                let Some(&tmp) = spare
                    .iter()
                    .find(|&&b| !pos.values().any(|&cur_p| cur_p == b))
                else {
                    break;
                };
                let from = pos[&x];
                if self.move_confirmed(c, &p, x, from, tmp, false)? {
                    pos.insert(x, tmp);
                } else {
                    stuck_oop.insert(x);
                    pos = self.read_tactic_slots(c)?.iter().map(|x| (x.slot, x.oop)).collect();
                }
            }
        }
        let after_oop = self.read_tactic_slots(c)?;
        let ok_oop_pos = after_oop
            .iter()
            .filter(|x| want_oop.get(&x.slot).copied() == Some(x.oop))
            .count();
        done.push(
            self.lang
                .pick(
                    &format!(
                        "Formação sem bola: {} ({moved_oop} mudadas, {ok_oop_pos}/11 confirmadas)",
                        t.oop_form
                    ),
                    &format!(
                        "Out-of-possession formation: {} ({moved_oop} moved, {ok_oop_pos}/11 confirmed)",
                        t.oop_form
                    ),
                )
                .to_string(),
        );

        // 2. XI
        say("XI");
        let xi = self.apply_xi(t, squad)?;
        let mut xi_line = self
            .lang
            .pick(
                &format!("XI: {} trocas", xi.placed),
                &format!("XI: {} swaps", xi.placed),
            )
            .to_string();
        if !xi.skipped.is_empty() {
            let preview: Vec<&str> = xi.skipped.iter().take(3).map(String::as_str).collect();
            xi_line.push_str(" — ");
            xi_line.push_str(&preview.join("; "));
        }
        done.push(xi_line);

        // 3. Roles (64-bit IP & OOP bitmasks)
        say(self.l("Papéis", "Roles"));
        let cur = self.read_tactic_slots(c)?;
        let mut used: HashSet<i32> = HashSet::new();
        let mut missing: Vec<String> = Vec::new();
        let mut fm_slot_of: Vec<(&SlotAssignment, i32)> = Vec::new();
        for s in &t.slots {
            let Some(bits) = FmbIds::ip_bits(&s.ip_code) else {
                continue;
            };
            let Some(fm) = cur.iter().find(|x| x.ip == bits && !used.contains(&x.slot)) else {
                continue;
            };
            used.insert(fm.slot);
            fm_slot_of.push((s, fm.slot));
            for (rid, ip) in [(&s.ip, true), (&s.oop, false)] {
                if rid.is_empty() {
                    continue;
                }
                let Some(spec) = FmbIds::role_spec(rid) else {
                    if !missing.iter().any(|m| m == rid) {
                        missing.push(rid.clone());
                    }
                    continue;
                };
                self.role_confirmed(c, &p, fm.slot, spec.bits, spec.en_name, ip)?;
            }
        }
        let after = self.read_tactic_slots(c)?;
        let mut ok_ip = 0usize;
        let mut ok_oop = 0usize;
        let mut n_slots = 0usize;
        for s in &t.slots {
            let Some(bits) = FmbIds::ip_bits(&s.ip_code) else {
                continue;
            };
            let Some(fm) = after.iter().find(|x| x.ip == bits) else {
                continue;
            };
            n_slots += 1;
            if fm.ip_role.is_some() && fm.ip_role == FmbIds::role_bits(&s.ip) {
                ok_ip += 1;
            }
            if fm.oop_role.is_some() && fm.oop_role == FmbIds::role_bits(&s.oop) {
                ok_oop += 1;
            }
        }
        let mut role_line = self
            .lang
            .pick(
                &format!("Papéis: {ok_ip}/{n_slots} com bola e {ok_oop}/{n_slots} sem bola confirmados no FM"),
                &format!("Roles: {ok_ip}/{n_slots} in possession and {ok_oop}/{n_slots} out of possession confirmed in FM"),
            )
            .to_string();
        if !missing.is_empty() {
            role_line.push_str(self.l(" · sem equivalente: ", " · no FM equivalent: "));
            role_line.push_str(&missing.join(", "));
        }
        done.push(role_line);

        // 3b. Player instructions (revert to role defaults, then ‹ presses from Standard)
        say(self.l("Instruções individuais", "Player instructions"));
        let mut n_pi = 0usize;
        let mut no_pi: BTreeSet<String> = BTreeSet::new();
        if FmbIds::TACTIC_PI_ENABLED {
            for &(s, slot) in &fm_slot_of {
                if s.pis.is_empty() {
                    continue;
                }
                let rev_ip = pi_revert_record(slot, true);
                self.send(FmbIds::TACTIC_PI_REVERT, "TeamTacticReference", &p, &rev_ip)?;
                self.transport.sleep_ms(150);
                let rev_oop = pi_revert_record(slot, false);
                self.send(FmbIds::TACTIC_PI_REVERT, "TeamTacticReference", &p, &rev_oop)?;
                self.transport.sleep_ms(250);
                for pi_name in &s.pis {
                    let Some(spec) = FmbIds::pi_spec(pi_name) else {
                        no_pi.insert(pi_name.clone());
                        continue;
                    };
                    let press_rec = pi_press_record(slot, spec.category, spec.in_possession);
                    for _ in 0..spec.prev_presses {
                        self.send(FmbIds::TACTIC_PI_PREV, "TeamTacticReference", &p, &press_rec)?;
                        self.transport.sleep_ms(150);
                    }
                    n_pi += 1;
                }
            }
            let mut pi_line = self
                .lang
                .pick(
                    &format!("Instruções individuais: {n_pi} aplicadas (o FM ignora as que o papel bloqueia)"),
                    &format!("Player instructions: {n_pi} applied (FM ignores the ones a role locks)"),
                )
                .to_string();
            if !no_pi.is_empty() {
                pi_line.push_str(self.l(" · sem equivalente no FM: ", " · no FM equivalent: "));
                let list: Vec<&str> = no_pi.iter().map(String::as_str).collect();
                pi_line.push_str(&list.join(", "));
            }
            done.push(pi_line);
        }

        // 4. Mentality
        let mi = t.ment.index();
        let ment_val = dyn_ref(vec![
            dyn_num(FmbIds::KEY_NUMBER, mi + 1),
            dyn_str(FmbIds::KEY_PAYLOAD, t.ment.as_str()),
        ]);
        self.write("TeamTacticReference", &p, FmbIds::TACTIC_MENTALITY, &ment_val)?;
        done.push(format!(
            "{}{}",
            self.l("Mentalidade: ", "Mentality: "),
            t.ment.as_str()
        ));

        // 5. Team instructions (‹ to first option, then › to target option, 150ms spacing)
        say(self.l("Instruções de equipa", "Team instructions"));
        let mut n_ti = 0usize;
        let mut no_ti: Vec<&'static str> = Vec::new();
        for spec in FmbIds::TACTIC_TIS {
            let v = t.ti.get(spec.key).copied().unwrap_or(spec.default_opt);
            let target = spec.map.get(v).copied().flatten();
            let Some(target_idx) = target else {
                no_ti.push(spec.name);
                continue;
            };
            let id_val = json!(["SI.Core.DynamicNumber", spec.fm_id.to_string()]);
            for _ in 0..spec.fm_count {
                self.send(FmbIds::TACTIC_TI_PREV, "TeamTacticReference", &p, &id_val)?;
                self.transport.sleep_ms(150);
            }
            for _ in 0..target_idx {
                self.send(FmbIds::TACTIC_TI_NEXT, "TeamTacticReference", &p, &id_val)?;
                self.transport.sleep_ms(150);
            }
            n_ti += 1;
        }
        let mut ti_line = self
            .lang
            .pick(
                &format!("Instruções de equipa: {n_ti} aplicadas"),
                &format!("Team instructions: {n_ti} applied"),
            )
            .to_string();
        if !no_ti.is_empty() {
            ti_line.push_str(self.l(" · sem opção igual no FM: ", " · no matching FM option: "));
            ti_line.push_str(&no_ti.join(", "));
        }
        done.push(ti_line);

        Ok(done)
    }

    // ---- Set Pieces ----

    /// Replace FM's left-foot and right-foot taker lists for one set-piece kind.
    pub fn set_takers(
        &mut self,
        c: BridgeContext,
        kind: i32,
        left: &[i64],
        right: &[i64],
    ) -> Result<(), BridgeError> {
        let pairs = FmbIds::sp_pairs(c);
        let any = left.first().or_else(|| right.first()).copied().unwrap_or(0);
        let entry = |list: i32, index: i64, person: i64| {
            dyn_ref(vec![
                dyn_num(FmbIds::SP_KEY_KIND, kind),
                dyn_num(FmbIds::SP_KEY_LIST, list),
                dyn_num(FmbIds::KEY_SEL, index),
                dyn_entry(FmbIds::KEY_PERSON, FmbIds::REF_PERSON, person_ref(person)),
            ])
        };
        for list in 0..2 {
            for _ in 0..8 {
                self.send(
                    FmbIds::SP_EV_REMOVE,
                    "SetPieceReference",
                    &pairs,
                    &entry(list, 0, any),
                )?;
            }
        }
        let as_list = |ps: &[i64]| -> Value {
            Value::Array(
                ps.iter()
                    .map(|&x| json!(["SI.Bindable.DynamicReference", entry(2, x & 0xFF_FFFF, x)]))
                    .collect(),
            )
        };
        if !left.is_empty() {
            self.send(FmbIds::SP_EV_ADD_LEFT, "SetPieceReference", &pairs, &as_list(left))?;
        }
        if !right.is_empty() {
            self.send(FmbIds::SP_EV_ADD_RIGHT, "SetPieceReference", &pairs, &as_list(right))?;
        }
        Ok(())
    }

    /// Apply corner & direct free-kick takers per foot, corner technique (inswing/outswing),
    /// and corner aim target (far post / short).
    pub fn apply_takers(
        &mut self,
        c: BridgeContext,
        plan: &SetPiecePlan,
        squad: &[Player],
        person_of: &HashMap<String, i64>,
    ) -> Result<Vec<String>, BridgeError> {
        let mut field: Vec<(&Player, i64)> = Vec::new();
        for x in &plan.xi {
            if x.group == PosGroup::Gk {
                continue;
            }
            let Some(p) = squad.iter().find(|p| p.id == x.player_id) else {
                continue;
            };
            let Some(uid) = p.meta.uid.as_deref() else {
                continue;
            };
            let Some(&person) = person_of.get(uid) else {
                continue;
            };
            field.push((p, person));
        }
        if field.is_empty() {
            return Err(BridgeError::State(
                self.l(
                    "Nenhum jogador do XI encontrado no FM: o plantel tem de vir do save do clube que treina.",
                    "No XI player found in FM: the squad must come from the save of the club you manage.",
                )
                .to_string(),
            ));
        }

        let pick = |score: fn(&Player) -> f32, foot: Foot| -> Vec<(&Player, i64)> {
            let mut sorted = field.clone();
            sorted.sort_by(|a, b| {
                score(b.0)
                    .partial_cmp(&score(a.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            let with_foot: Vec<(&Player, i64)> = sorted
                .iter()
                .copied()
                .filter(|(p, _)| matches!(p.foot_side(), Some(f) if f == foot || f == Foot::B))
                .collect();
            let chosen = if with_foot.is_empty() {
                sorted
            } else {
                with_foot
            };
            chosen.into_iter().take(2).collect()
        };

        type TakerScoreFn = fn(&Player) -> f32;
        let mut done = Vec::new();
        let kinds: [(i32, TakerScoreFn, &str); 2] = [
            (
                FmbIds::SP_KIND_CORNER,
                sp_corner_score,
                self.l("Cantos", "Corners"),
            ),
            (
                FmbIds::SP_KIND_FREE_KICK,
                sp_fk_direct_score,
                self.l("Livres directos", "Direct free kicks"),
            ),
        ];
        for (kind, score, label) in kinds {
            let l = pick(score, Foot::L);
            let r = pick(score, Foot::R);
            let l_ids: Vec<i64> = l.iter().map(|&(_, id)| id).collect();
            let r_ids: Vec<i64> = r.iter().map(|&(_, id)| id).collect();
            self.set_takers(c, kind, &l_ids, &r_ids)?;
            let l_names = l
                .iter()
                .map(|(p, _)| short_name(&p.name))
                .collect::<Vec<_>>()
                .join(", ");
            let r_names = r
                .iter()
                .map(|(p, _)| short_name(&p.name))
                .collect::<Vec<_>>()
                .join(", ");
            done.push(format!(
                "{label}: {l_names} ({}) · {r_names} ({})",
                self.l("pé esquerdo", "left foot"),
                self.l("pé direito", "right foot"),
            ));
        }

        let pairs = FmbIds::sp_pairs(c);
        let air = plan.air_top >= 14.0;
        let tab_rec = dyn_ref(vec![
            dyn_num(FmbIds::KEY_NUMBER, 0),
            dyn_str(FmbIds::KEY_PAYLOAD, "Corners"),
        ]);
        self.write("SetPieceReference", &pairs, FmbIds::SP_PROP_TYPE, &tab_rec)?;
        self.transport.sleep_ms(500);
        let tech = if air {
            FmbIds::SP_TECH_INSWING
        } else {
            FmbIds::SP_TECH_OUTSWING
        };
        self.send(
            FmbIds::SP_EV_TECHNIQUE,
            "SetPieceReference",
            &pairs,
            &json!(["SI.Core.DynamicNumber", tech.to_string()]),
        )?;
        done.push(
            if air {
                self.l("Cantos: em curva para dentro", "Corners: inswinging")
            } else {
                self.l("Cantos: em curva para fora", "Corners: outswinging")
            }
            .to_string(),
        );

        let tz = if air {
            FmbIds::SP_TARGET_FAR_POST
        } else {
            FmbIds::SP_TARGET_SHORT
        };
        let target_rec = dyn_ref(vec![
            dyn_str(FmbIds::KEY_PAYLOAD, FmbIds::sp_target_label(tz)),
            dyn_num(FmbIds::KEY_NUMBER, tz),
        ]);
        self.send(FmbIds::SP_EV_TARGET, "SetPieceReference", &pairs, &target_rec)?;
        done.push(
            if air {
                self.l("Cantos: procurar o 2.º poste", "Corners: aim for the far post")
            } else {
                self.l("Cantos: curtos", "Corners: short")
            }
            .to_string(),
        );
        Ok(done)
    }

    /// Routines need `READAT` (plugin >= 0.3).
    pub fn can_routines(&self) -> bool {
        self.state
            .as_ref()
            .map(|st| version_at_least(&st.version, 0, 3, 0))
            .unwrap_or(false)
    }

    /// Read the set-piece routine currently shown on FM's Set Pieces screen (`READAT auto`).
    /// Returns `Ok(None)` when the screen is not open (`kind < 0`).
    pub fn read_routine(&mut self, c: BridgeContext) -> Result<Option<BridgeRoutine>, BridgeError> {
        let pairs = FmbIds::sp_pairs(c);
        let res = self.read_at(
            &[("SetPieceReference", &pairs, FmbIds::SP_ROUTINE_PROP)],
            Some("auto"),
        )?;
        let Some(r) = res.first().and_then(|v| v.as_ref()) else {
            return Ok(None);
        };
        let kind = Self::num_i32(Self::field(Some(r), FmbIds::SP_ROUTINE_KIND), -1);
        if kind < 0 {
            return Ok(None);
        }
        let opt_of = |rec: Option<&Value>| -> BridgeRoutineOption {
            let inner = Self::field(rec, FmbIds::KEY_NUMBER);
            BridgeRoutineOption {
                id: Self::num_i32(Self::field(inner, FmbIds::SP_ROUTINE_OPTION), -1),
                label: Self::field(rec, FmbIds::KEY_PAYLOAD)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            }
        };
        let mut slots = Vec::new();
        for box_key in [FmbIds::SP_ROUTINE_IN_BOX, FmbIds::SP_ROUTINE_OUT_BOX] {
            for g in Self::items(Self::field(Some(r), box_key)) {
                let group = Self::num_i32(Self::field(Some(g), FmbIds::SP_ROUTINE_GROUP), -1);
                for s in Self::items(Self::field(Some(g), FmbIds::SP_ROUTINE_SLOTS)) {
                    let cur = opt_of(Self::field(Some(s), FmbIds::SP_ROUTINE_CURRENT));
                    let options = Self::items(Self::field(Some(s), FmbIds::SP_ROUTINE_OPTIONS))
                        .into_iter()
                        .map(|o| opt_of(Self::field(Some(o), FmbIds::SP_ROUTINE_OPT_ITEM)))
                        .filter(|o| o.id >= 0)
                        .collect();
                    slots.push(BridgeRoutineSlot {
                        group,
                        slot: Self::num_i32(Self::field(Some(s), FmbIds::SP_ROUTINE_SLOT), -1),
                        name: Self::field(Some(s), FmbIds::SP_ROUTINE_NAME)
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        person: Self::pair(
                            Self::field(Some(s), FmbIds::SP_ROUTINE_PERSON),
                            FmbIds::KEY_PERSON_ID,
                        ),
                        option: cur.id,
                        label: cur.label,
                        options,
                    });
                }
            }
        }
        let side = Self::num_i32(Self::field(Some(r), FmbIds::SP_ROUTINE_SIDE), 0);
        Ok(Some(BridgeRoutine { kind, side, slots }))
    }

    /// Set a single set-piece routine slot's instruction.
    pub fn set_instruction(
        &mut self,
        c: BridgeContext,
        kind: i32,
        slot: &BridgeRoutineSlot,
        opt: &BridgeRoutineOption,
    ) -> Result<String, BridgeError> {
        let pairs = FmbIds::sp_pairs(c);
        let rec = dyn_ref(vec![
            dyn_str(FmbIds::KEY_PAYLOAD, &opt.label),
            dyn_entry(
                FmbIds::KEY_NUMBER,
                "SI.Bindable.DynamicReference",
                dyn_ref(vec![
                    dyn_num(FmbIds::SP_ROUTINE_GROUP, slot.group),
                    dyn_num(FmbIds::SP_ROUTINE_SLOT, slot.slot),
                    dyn_num(FmbIds::SP_ROUTINE_OPTION, opt.id),
                    dyn_num(FmbIds::SP_ROUTINE_KIND, kind),
                    dyn_num(FmbIds::SP_ROUTINE_FLAG, 0),
                ]),
            ),
        ]);
        self.send(FmbIds::SP_ROUTINE_EV, "SetPieceReference", &pairs, &rec)
    }

    /// Apply the app's corner plan to one FM routine (attacking or defending), slot by slot.
    pub fn apply_routine(
        &mut self,
        c: BridgeContext,
        plan: &SetPiecePlan,
        routine: &BridgeRoutine,
        squad: &[Player],
        person_of: &HashMap<String, i64>,
    ) -> Result<Vec<String>, BridgeError> {
        let att = routine.kind == FmbIds::SP_KIND_ATT_CORNER;
        let rows = if att { &plan.attack } else { &plan.defend };
        // Preserve insertion order for missing-player reporting.
        let mut role_of: HashMap<i64, (&[i32], &str, &str)> = HashMap::new();
        let mut role_order: Vec<i64> = Vec::new();
        for r in rows {
            if r.key == "taker" {
                continue;
            }
            let Some(p) = squad.iter().find(|p| p.id == r.player_id) else {
                continue;
            };
            let Some(uid) = p.meta.uid.as_deref() else {
                continue;
            };
            let Some(&person) = person_of.get(uid) else {
                continue;
            };
            let norm_key = normalize_sp_role_key(&r.key);
            if let Some(prefs) = FmbIds::sp_role_prefs(att, norm_key) {
                if !role_of.contains_key(&person) {
                    role_order.push(person);
                }
                role_of.insert(person, (prefs, p.name.as_str(), r.label.as_str()));
            }
        }

        let mut done: Vec<String> = Vec::new();
        let mut kept: Vec<String> = Vec::new();
        for s in &routine.slots {
            let Some((prefs, player_name, role_label)) = role_of.remove(&s.person) else {
                continue;
            };
            let opt = prefs
                .iter()
                .find_map(|&id| s.options.iter().find(|o| o.id == id));
            let who = short_name(player_name);
            let Some(opt) = opt else {
                kept.push(format!("{who} ({role_label})"));
                continue;
            };
            if opt.id != s.option {
                self.set_instruction(c, routine.kind, s, opt)?;
            }
            done.push(format!("{who}: {}", opt.label));
        }

        let title = if att {
            self.l("Canto ofensivo", "Attacking corner")
        } else {
            self.l("Canto defensivo", "Defending corner")
        };
        let summary = if done.is_empty() {
            self.l("nada a mudar", "nothing to change").to_string()
        } else {
            done.join(" · ")
        };
        let mut out = vec![format!("{title}: {summary}")];
        if !kept.is_empty() {
            out.push(format!(
                "{}{}",
                self.lang.pick(
                    &format!("{title}: sem instrução compatível na categoria do FM para "),
                    &format!("{title}: no matching instruction in FM's category for "),
                ),
                kept.join(", ")
            ));
        }
        let missing: Vec<String> = role_order
            .into_iter()
            .filter_map(|pid| role_of.get(&pid).map(|&(_, name, _)| short_name(name)))
            .collect();
        if !missing.is_empty() {
            out.push(format!(
                "{}{}{}",
                self.lang.pick(
                    &format!("{title}: o FM não escalou "),
                    &format!("{title}: FM didn't put "),
                ),
                missing.join(", "),
                self.l(
                    " nesta rotina (escolhe pelos seus rankings)",
                    " in this routine (it picks from its own rankings)",
                )
            ));
        }
        Ok(out)
    }

    /// Apply full set-piece plan: takers + technique + aim, then poll FM's Set Pieces screen
    /// for both attacking and defending corner routines.
    pub fn apply_set_pieces(
        &mut self,
        plan: &SetPiecePlan,
        squad: &[Player],
        mut say: impl FnMut(&str),
    ) -> Result<Vec<String>, BridgeError> {
        self.status(true);
        let c = self.context()?;
        let person_of = self.persons_of(c)?;
        say(self.l("A aplicar os marcadores", "Applying the takers"));
        let mut done = self.apply_takers(c, plan, squad, &person_of)?;
        if !self.can_routines() {
            done.push(
                self.l(
                    "Rotinas dos cantos: precisam do Tactical Bible Bridge 0.3 ou mais recente.",
                    "Corner routines: need Tactical Bible Bridge 0.3 or newer.",
                )
                .to_string(),
            );
            return Ok(done);
        }
        let mut need: BTreeSet<i32> = [FmbIds::SP_KIND_ATT_CORNER, FmbIds::SP_KIND_DEF_CORNER]
            .into_iter()
            .collect();
        let t0 = Instant::now();
        let mut polls = 0usize;
        while !need.is_empty() && t0.elapsed() < self.routine_timeout {
            if let Some(max_p) = self.routine_max_polls {
                if polls >= max_p {
                    break;
                }
            }
            polls += 1;
            let r = self.read_routine(c)?;
            if let Some(routine) = r.as_ref() {
                if need.contains(&routine.kind) {
                    say(if routine.kind == FmbIds::SP_KIND_ATT_CORNER {
                        self.l("A aplicar o canto ofensivo", "Applying the attacking corner")
                    } else {
                        self.l("A aplicar o canto defensivo", "Applying the defending corner")
                    });
                    let lines = self.apply_routine(c, plan, routine, squad, &person_of)?;
                    done.extend(lines);
                    need.remove(&routine.kind);
                    continue;
                }
            }
            let prompt = match r {
                None => self.l(
                    "No FM, abra Táticas › Bolas paradas › Cantos",
                    "In FM, open Tactics › Set Pieces › Corners",
                ),
                Some(ref rt)
                    if need.contains(&FmbIds::SP_KIND_DEF_CORNER)
                        && rt.kind == FmbIds::SP_KIND_ATT_CORNER =>
                {
                    self.l(
                        "No FM, carregue em Defender (cantos)",
                        "In FM, click Defending (corners)",
                    )
                }
                Some(ref rt)
                    if need.contains(&FmbIds::SP_KIND_ATT_CORNER)
                        && rt.kind == FmbIds::SP_KIND_DEF_CORNER =>
                {
                    self.l(
                        "No FM, carregue em Atacar (cantos)",
                        "In FM, click Attacking (corners)",
                    )
                }
                Some(_) => self.l(
                    "No FM, abra o separador Cantos",
                    "In FM, open the Corners tab",
                ),
            };
            say(prompt);
            self.transport.sleep_ms(1_200);
        }
        if !need.is_empty() {
            let missing_names: Vec<&str> = need
                .iter()
                .map(|&k| {
                    if k == FmbIds::SP_KIND_ATT_CORNER {
                        self.l("o canto ofensivo", "the attacking corner")
                    } else {
                        self.l("o canto defensivo", "the defending corner")
                    }
                })
                .collect();
            done.push(format!(
                "{}{}{}",
                self.l(
                    "Rotinas: o tempo acabou antes de abrir ",
                    "Routines: timed out before opening ",
                ),
                missing_names.join(self.l(" e ", " and ")),
                self.l(" no FM.", " in FM."),
            ));
        }
        Ok(done)
    }

    // ---- Live Squad & Next Opponent ----

    /// Batch-read the 11 core `PersonReference` properties for a list of FM `person_id`s
    /// (deduplicating IDs while preserving order) and seed the session `person_ids` cache.
    pub fn read_persons(
        &mut self,
        person_ids: &[i64],
        default_club: Option<&str>,
    ) -> Result<Vec<BridgeLivePerson>, BridgeError> {
        let mut seen = HashSet::new();
        let mut persons = Vec::new();
        for &pid in person_ids {
            if pid != 0 && seen.insert(pid) {
                persons.push(pid);
            }
        }
        if persons.is_empty() {
            return Ok(Vec::new());
        }
        let props: [i64; 11] = [
            FmbIds::PERSON_NAME,
            FmbIds::PERSON_UNIQUE_ID,
            FmbIds::PERSON_AGE,
            FmbIds::PERSON_HEIGHT,
            FmbIds::PERSON_FOOT,
            FmbIds::PERSON_POSITIONS,
            FmbIds::PERSON_ATTR_LISTS[0],
            FmbIds::PERSON_ATTR_LISTS[1],
            FmbIds::PERSON_ATTR_LISTS[2],
            FmbIds::PERSON_ATTR_LISTS[3],
            FmbIds::PERSON_ATTR_LISTS[4],
        ];
        let pair_strs: Vec<String> = persons.iter().map(|&id| FmbIds::person_pairs(id)).collect();
        let mut reqs: Vec<(&str, &str, i64)> = Vec::with_capacity(persons.len() * props.len());
        for ps in &pair_strs {
            for &pr in &props {
                reqs.push(("PersonReference", ps.as_str(), pr));
            }
        }
        let vals = self.read(&reqs)?;
        let club_opt = default_club.filter(|c| !c.is_empty()).map(str::to_string);

        let mut live_players = Vec::new();
        for (pi, &person_id) in persons.iter().enumerate() {
            let b = pi * props.len();
            let name = Self::text(vals.get(b).and_then(|v| v.as_ref()));
            if name.is_empty() {
                continue;
            }
            let uid_num = Self::num_i64(vals.get(b + 1).and_then(|v| v.as_ref())).unwrap_or(0);
            let uid = (uid_num > 0).then(|| uid_num.to_string());
            let age = Self::num_i64(vals.get(b + 2).and_then(|v| v.as_ref())).map(|n| n as f32);
            let height = Self::num_i64(vals.get(b + 3).and_then(|v| v.as_ref())).map(|n| n as f32);

            let foot_rec = vals.get(b + 4).and_then(|v| v.as_ref());
            let lf = Self::num_i64(Self::field(foot_rec, FmbIds::PERSON_FOOT_LEFT)).map(|n| n as f32);
            let rf =
                Self::num_i64(Self::field(foot_rec, FmbIds::PERSON_FOOT_RIGHT)).map(|n| n as f32);
            let foot = match (lf, rf) {
                (Some(l), Some(r)) => Some(if l >= 15.0 && r >= 15.0 {
                    Foot::B
                } else if l > r {
                    Foot::L
                } else {
                    Foot::R
                }),
                _ => None,
            };

            let mut pos_r: BTreeMap<String, f32> = BTreeMap::new();
            let mut nat_set: Vec<String> = Vec::new();
            let mut pos_entries: Vec<(&'static str, i64, &'static [&'static str])> = Vec::new();
            for item in Self::items(vals.get(b + 5).and_then(|v| v.as_ref())) {
                let bit = Self::num_u64(Self::field(Some(item), FmbIds::PERSON_POS_BIT)).unwrap_or(0);
                let Some((k, tags)) = FmbIds::person_pos_by_bit(bit) else {
                    continue;
                };
                let r = Self::num_i64(Self::field(Some(item), FmbIds::KEY_NUMBER)).unwrap_or(0);
                if r > 0 {
                    pos_r.insert(k.to_string(), r as f32);
                    pos_entries.push((k, r, tags));
                    if r >= 18 {
                        if let Some(&primary) = tags.first() {
                            if !nat_set.iter().any(|x| x == primary) {
                                nat_set.push(primary.to_string());
                            }
                        }
                    }
                }
            }
            let top = pos_entries.iter().map(|&(_, r, _)| r).max().unwrap_or(0);
            let good: Vec<(&'static str, &'static [&'static str])> = pos_entries
                .iter()
                .filter(|&&(_, r, _)| r >= 15 || (top < 15 && r == top))
                .map(|&(k, _, tags)| (k, tags))
                .collect();
            let mut pos: Vec<String> = Vec::new();
            for &(_, tags) in &good {
                for &tag in tags {
                    if !pos.iter().any(|x| x == tag) {
                        pos.push(tag.to_string());
                    }
                }
            }
            let pos_raw = good
                .iter()
                .map(|&(k, _)| k.to_uppercase())
                .collect::<Vec<_>>()
                .join(", ");

            let mut a: BTreeMap<Attr, f32> = BTreeMap::new();
            for li in 0..FmbIds::PERSON_ATTR_LISTS.len() {
                for item in Self::items(vals.get(b + 6 + li).and_then(|v| v.as_ref())) {
                    let info = Self::field(Some(item), FmbIds::PERSON_ATTR_INFO_BOX);
                    let val_box = Self::field(Some(item), FmbIds::PERSON_ATTR_VAL_BOX);
                    let aid = Self::num_i64(Self::field(info, FmbIds::PERSON_ATTR_ID)).unwrap_or(-1);
                    let v = Self::num_i64(Self::field(val_box, FmbIds::PERSON_ATTR_VAL));
                    if let (Some(attr), Some(val)) = (FmbIds::attr_by_fm_id(aid), v) {
                        a.insert(attr, val as f32);
                    }
                }
            }
            if a.len() < 3 {
                continue;
            }

            if let Some(u) = uid.as_deref() {
                self.person_ids.insert(u.to_string(), person_id);
            }

            let id = match uid.as_deref() {
                Some(u) => format!("u{u}"),
                None => format!("fm{person_id}"),
            };
            let foot_label = foot.map(|f| f.en_label().to_string());
            let player = Player {
                id,
                name,
                pos,
                pos_raw,
                age,
                a,
                meta: PlayerMeta {
                    uid: uid.clone(),
                    club: club_opt.clone(),
                    foot: foot_label,
                    height: height.map(|h| (h.round() as i64).to_string()),
                    ..PlayerMeta::default()
                },
                pos_r,
                height,
                lf,
                rf,
                foot,
                uniq: uid,
                club: club_opt.clone(),
                nat_pos: nat_set,
                ..Player::default()
            };
            live_players.push(BridgeLivePerson { person_id, player });
        }

        Ok(live_players)
    }

    /// Read the managed team's live squad from the running FM27 instance
    /// (visible attributes, positions, age, preferred foot, height).
    pub fn read_squad(
        &mut self,
        mut say: impl FnMut(&str),
    ) -> Result<BridgeSquadResult, BridgeError> {
        self.status(true);
        let c = self.context()?;
        let team_pairs = FmbIds::team_pairs(c.team);
        say(self.l("A ler a lista de jogadores", "Reading squad list"));
        let res = self.read(&[
            ("TeamReference", &team_pairs, FmbIds::TEAM_NAME),
            ("TeamReference", &team_pairs, FmbIds::TEAM_PLAYERS),
        ])?;
        let club = Self::text(res.first().and_then(|v| v.as_ref()));
        let mut seen = HashSet::new();
        let mut persons = Vec::new();
        for x in Self::items(res.get(1).and_then(|v| v.as_ref())) {
            let pid = Self::pair(Some(x), FmbIds::KEY_PERSON_ID);
            if pid != 0 && seen.insert(pid) {
                persons.push(pid);
            }
        }
        if persons.is_empty() {
            return Err(BridgeError::State(
                self.l(
                    "Não encontrei jogadores na equipa do FM.",
                    "No players found in the FM team.",
                )
                .to_string(),
            ));
        }
        say(self.lang.pick(
            &format!("A ler {} jogadores do FM", persons.len()),
            &format!("Reading {} players from FM", persons.len()),
        ));
        let club_opt = (!club.is_empty()).then_some(club.as_str());
        let players = self
            .read_persons(&persons, club_opt)?
            .into_iter()
            .map(|lp| lp.player)
            .collect();

        Ok(BridgeSquadResult {
            team: c.team,
            club,
            players,
        })
    }

    /// Read the managed team's next scheduled opponent (`team_id`, `name`, `unique_id` list).
    pub fn next_opponent(&mut self) -> Result<Option<BridgeNextOpponent>, BridgeError> {
        let c = self.context()?;
        let my_pairs = FmbIds::team_pairs(c.team);
        let fx_res = self.read(&[("TeamReference", &my_pairs, FmbIds::TEAM_NEXT_FIXTURE)])?;
        let fx = fx_res.first().and_then(|v| v.as_ref());
        let p = Self::pair(fx, FmbIds::FIXTURE_OPP);
        let q = Self::pair(fx, FmbIds::FIXTURE_US);
        let opp = if p != 0 && p != c.team {
            p
        } else if q != 0 && q != c.team {
            q
        } else {
            0
        };
        if opp == 0 {
            return Ok(None);
        }
        let opp_pairs = FmbIds::team_pairs(opp);
        let res = self.read(&[
            ("TeamReference", &opp_pairs, FmbIds::TEAM_NAME),
            ("TeamReference", &opp_pairs, FmbIds::TEAM_PLAYERS),
        ])?;
        let name = Self::text(res.first().and_then(|v| v.as_ref()));
        let persons: Vec<i64> = Self::items(res.get(1).and_then(|v| v.as_ref()))
            .into_iter()
            .map(|x| Self::pair(Some(x), FmbIds::KEY_PERSON_ID))
            .filter(|&id| id != 0)
            .collect();
        let pair_strs: Vec<String> = persons.iter().map(|&id| FmbIds::person_pairs(id)).collect();
        let reqs: Vec<(&str, &str, i64)> = pair_strs
            .iter()
            .map(|ps| ("PersonReference", ps.as_str(), FmbIds::SEARCH_UNIQUE_ID))
            .collect();
        let uq = self.read(&reqs)?;
        let mut uniqs = Vec::new();
        for (&person_id, v) in persons.iter().zip(uq.into_iter()) {
            if let Some(u) = value_to_id_string(v.as_ref()).filter(|s| !s.is_empty()) {
                self.person_ids.insert(u.clone(), person_id);
                uniqs.push(u);
            }
        }
        Ok(Some(BridgeNextOpponent {
            team: opp,
            name,
            uniqs,
        }))
    }

    // ---- Recruitment: Search, Shortlist, Recruitment Focus ----

    /// Look up an FM runtime `person_id` by name using FM's own search, optionally confirming
    /// against `fmsave`'s `unique_id`.
    pub fn find_person(
        &mut self,
        name: &str,
        uniq: Option<&str>,
    ) -> Result<Option<i64>, BridgeError> {
        const FIND_PERSON_POLL_MS: [u64; 10] = [50, 100, 150, 200, 300, 400, 500, 600, 700, 800];
        let sp = FmbIds::search_pairs();
        self.write(
            "SearchReference",
            &sp,
            FmbIds::SEARCH_TEXT,
            &json!(["System.String", name]),
        )?;
        let found = self.poll_until(&FIND_PERSON_POLL_MS, |s| {
            let res = s.read(&[("SearchReference", &sp, FmbIds::SEARCH_PEOPLE)])?;
            let ids: Vec<i64> = Self::items(res.first().and_then(|v| v.as_ref()))
                .into_iter()
                .map(|x| Self::pair(Some(x), FmbIds::KEY_PERSON_ID))
                .filter(|&id| id != 0)
                .collect();
            Ok((!ids.is_empty()).then_some(ids))
        })?;
        let Some(ids) = found else {
            return Ok(None);
        };
        let Some(want_uniq) = uniq.filter(|s| !s.is_empty()) else {
            return Ok(if ids.len() == 1 { Some(ids[0]) } else { None });
        };
        let pair_strs: Vec<String> = ids.iter().map(|&id| FmbIds::person_pairs(id)).collect();
        let reqs: Vec<(&str, &str, i64)> = pair_strs
            .iter()
            .map(|ps| ("PersonReference", ps.as_str(), FmbIds::SEARCH_UNIQUE_ID))
            .collect();
        let uq = self.read(&reqs)?;
        let mut matched = None;
        for (&pid, v) in ids.iter().zip(uq.iter()) {
            if let Some(u) = value_to_id_string(v.as_ref()).filter(|s| !s.is_empty()) {
                self.person_ids.insert(u.clone(), pid);
                if u == want_uniq && matched.is_none() {
                    matched = Some(pid);
                }
            }
        }
        Ok(matched)
    }

    /// Refresh a list of shortlist / scouting targets by `unique_id`, checking the session
    /// `person_ids` cache first (0 `WRITE`s), optionally falling back to `find_person`
    /// when `allow_search_lookup` is `true`, and batch-reading all resolved players in one
    /// `read_persons` call.
    pub fn refresh_players_by_uniq(
        &mut self,
        targets: &[ShortlistEntry],
        allow_search_lookup: bool,
        mut say: impl FnMut(&str),
    ) -> Result<BridgeScoutRefreshResult, BridgeError> {
        let mut resolved: Vec<(String, i64)> = Vec::new();
        let mut missing: Vec<String> = Vec::new();
        let mut search_lookups = 0usize;
        let total = targets.len();

        for (idx, target) in targets.iter().enumerate() {
            let label = if !target.name.trim().is_empty() {
                target.name.clone()
            } else {
                target.uniq.clone().unwrap_or_default()
            };
            let Some(uniq) = target
                .uniq
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                missing.push(label);
                continue;
            };

            if let Some(&pid) = self.person_ids.get(uniq).filter(|&&pid| pid != 0) {
                resolved.push((label, pid));
                continue;
            }

            if !allow_search_lookup {
                missing.push(label);
                continue;
            }

            say(self.lang.pick(
                &format!("A procurar {}/{} · {}", idx + 1, total, label),
                &format!("Looking up {}/{} · {}", idx + 1, total, label),
            ));
            search_lookups += 1;
            match self.find_person(&target.name, Some(uniq))? {
                Some(pid) if pid != 0 => {
                    self.person_ids.insert(uniq.to_string(), pid);
                    resolved.push((label, pid));
                }
                _ => missing.push(label),
            }
        }

        let ids: Vec<i64> = resolved.iter().map(|&(_, pid)| pid).collect();
        let refreshed = if ids.is_empty() {
            Vec::new()
        } else {
            say(self.lang.pick(
                &format!("A atualizar {} jogadores do FM", ids.len()),
                &format!("Refreshing {} players from FM", ids.len()),
            ));
            self.read_persons(&ids, None)?
        };

        let returned_pids: HashSet<i64> = refreshed.iter().map(|p| p.person_id).collect();
        for (label, pid) in resolved {
            if !returned_pids.contains(&pid) {
                missing.push(label);
            }
        }

        Ok(BridgeScoutRefreshResult {
            refreshed,
            missing,
            person_ids: self.person_ids.clone(),
            search_lookups,
        })
    }

    /// Read-only probe of FM's Player Search screen via `REFS` + `TAP Search`, extracting
    /// any candidate `KEY_PERSON_ID` values from tapped `PersonReference` JSON payloads.
    pub fn probe_player_search_screen(&mut self) -> Result<BridgeSearchProbe, BridgeError> {
        let refs_raw = self.ok("REFS", Self::DEFAULT_TIMEOUT_MS)?;
        let tap_cmd = format!("TAP {}", FmbIds::SEARCH_SCREEN_TAP_FILTER);
        let tap_raw = self.ok(&tap_cmd, Self::DEFAULT_TIMEOUT_MS)?;

        let mut candidate_person_ids = Vec::new();
        let mut seen = HashSet::new();
        for record in tap_raw.split('\x1e') {
            let record = record.trim();
            if record.is_empty() {
                continue;
            }
            let json_str = record.rsplit('\t').next().unwrap_or(record).trim();
            if let Ok(val) = serde_json::from_str::<Value>(json_str) {
                Self::collect_person_ids_from_value(&val, &mut candidate_person_ids, &mut seen);
            }
        }

        Ok(BridgeSearchProbe {
            refs_raw,
            tap_raw,
            candidate_person_ids,
        })
    }

    /// Read-only capture of players currently exposed on FM's Player Search screen via
    /// `probe_player_search_screen()` + batched `read_persons()`.
    pub fn read_player_search_screen(&mut self) -> Result<BridgeSearchScreenResult, BridgeError> {
        let probe = self.probe_player_search_screen()?;
        if probe.candidate_person_ids.is_empty() {
            return Err(BridgeError::State(
                self.l(
                    "Não encontrei jogadores visíveis no ecrã de Pesquisa do FM. Abre Pesquisa de Jogadores no FM27 (ou usa `fmb probe-search` para inspecionar os dados capturados) e tenta novamente.",
                    "No visible players found on FM's Player Search screen. Open Player Search in FM27 (or run `fmb probe-search` to inspect captured screen data) and try again.",
                )
                .to_string(),
            ));
        }
        let players = self.read_persons(&probe.candidate_person_ids, None)?;
        Ok(BridgeSearchScreenResult {
            players,
            person_ids: self.person_ids.clone(),
            raw_source: probe.tap_raw,
        })
    }

    fn collect_person_ids_from_value(
        val: &Value,
        out: &mut Vec<i64>,
        seen: &mut HashSet<i64>,
    ) {
        match val {
            Value::Array(arr) => {
                for item in arr {
                    Self::collect_person_ids_from_value(item, out, seen);
                }
            }
            Value::Object(obj) => {
                let ty = obj.get("type").and_then(Value::as_str);
                let is_person_ref = ty
                    .map(|t| {
                        t == FmbIds::REF_PERSON
                            || t.ends_with("PersonReference")
                            || t.ends_with("SearchResultReference")
                    })
                    .unwrap_or(true);

                if is_person_ref {
                    if let Some(pid) = Self::pair_opt(Some(val), FmbIds::KEY_PERSON_ID) {
                        if pid > 0 && seen.insert(pid) {
                            out.push(pid);
                        }
                    }
                    if let Some(pid) =
                        Self::num_i64(obj.get(&FmbIds::KEY_PERSON_ID.to_string()))
                    {
                        if pid > 0 && seen.insert(pid) {
                            out.push(pid);
                        }
                    }
                }

                if let Some(entries) = obj.get("entries").and_then(Value::as_array) {
                    for entry in entries {
                        if let Some(arr) = entry.as_array() {
                            if let (Some(k), Some(v)) =
                                (arr.first().and_then(Value::as_i64), arr.get(2))
                            {
                                if k == FmbIds::KEY_PERSON_ID {
                                    if let Some(pid) = Self::num_i64(Some(v)) {
                                        if pid > 0 && seen.insert(pid) {
                                            out.push(pid);
                                        }
                                    }
                                }
                                Self::collect_person_ids_from_value(v, out, seen);
                                continue;
                            }
                        }
                        Self::collect_person_ids_from_value(entry, out, seen);
                    }
                }

                for (k, v) in obj {
                    if k != "pairs" && k != "entries" {
                        Self::collect_person_ids_from_value(v, out, seen);
                    }
                }
            }
            _ => {}
        }
    }

    /// Add one FM `person_id` to FM's shortlist.
    pub fn shortlist_add(
        &mut self,
        c: BridgeContext,
        person: i64,
    ) -> Result<String, BridgeError> {
        let p_rec = |id: i64| dyn_ref(vec![dyn_num(FmbIds::KEY_PERSON_ID, id)]);
        let pairs = FmbIds::action_pairs(FmbIds::ACTION_SHORTLIST_ADD);
        let payload = dyn_ref(vec![
            dyn_num(FmbIds::ACTION_KEY_FLAG1, 1),
            dyn_entry(
                FmbIds::ACTION_KEY_STR_LIST,
                "System.Collections.Generic.List`1",
                json!([["System.String", ""]]),
            ),
            dyn_entry(
                FmbIds::ACTION_KEY_MANAGER,
                "SI.Bindable.DynamicReference",
                p_rec(c.manager),
            ),
            dyn_entry(
                FmbIds::KEY_PERSON_ID,
                "SI.Bindable.DynamicReference",
                p_rec(person),
            ),
            dyn_entry(
                FmbIds::ACTION_KEY_PERSON_LIST,
                "System.Collections.Generic.List`1",
                json!([["SI.Bindable.DynamicReference", p_rec(person)]]),
            ),
            dyn_str(FmbIds::ACTION_KEY_EMPTY_STR, ""),
            dyn_num(FmbIds::ACTION_KEY_ZERO1, 0),
            dyn_num(FmbIds::ACTION_KEY_ZERO2, 0),
        ]);
        self.send(FmbIds::ACTION_EV, "ActionReference", &pairs, &payload)
    }

    /// Push the app's shortlist to FM27's shortlist.
    pub fn push_shortlist(
        &mut self,
        list: &[ShortlistEntry],
        mut say: impl FnMut(&str, f32),
    ) -> Result<BridgeShortlistResult, BridgeError> {
        let c = self.context()?;
        let mut out = BridgeShortlistResult::default();
        let total = list.len();
        for (i, p) in list.iter().enumerate() {
            let frac = if total == 0 {
                0.0
            } else {
                i as f32 / total as f32
            };
            say(&format!("{}/{} · {}", i + 1, total, p.name), frac);
            let person = self.find_person(&p.name, p.uniq.as_deref())?;
            match person {
                Some(pid) => {
                    self.shortlist_add(c, pid)?;
                    out.added.push(p.name.clone());
                }
                None => out.missing.push(p.name.clone()),
            }
        }
        Ok(out)
    }

    /// Nation names for fmsave `nation_id`s, read from the running game (the save stores none).
    /// Read-only; ids FM doesn't know are left out.
    pub fn nation_names(&mut self, ids: &[i32]) -> Result<HashMap<i32, String>, BridgeError> {
        let pairs: Vec<String> = ids.iter().map(|&id| FmbIds::nation_pairs(id as i64)).collect();
        let reqs: Vec<(&str, &str, i64)> = pairs
            .iter()
            .map(|p| ("NationReference", p.as_str(), FmbIds::PROP_NAME))
            .collect();
        let res = self.read(&reqs)?;
        Ok(ids
            .iter()
            .zip(res.iter())
            .filter_map(|(&id, v)| {
                let name = Self::text(v.as_ref());
                (!name.is_empty()).then_some((id, name))
            })
            .collect())
    }

    /// Continents and regions FM offers for a recruitment focus, named by the running game (read-only).
    /// Continents first, then regions, each in FM (id) order; ids FM returns nothing for are skipped.
    /// Ids are the full area ids `create_focus` expects in `BridgeFocusArea::id`.
    pub fn area_catalog(&mut self) -> Result<Vec<BridgeFocusArea>, BridgeError> {
        let ids: Vec<i64> = (0..FmbIds::FOCUS_CONTINENT_SCAN)
            .map(|n| FmbIds::FOCUS_CONTINENT_BASE + n)
            .chain((0..FmbIds::FOCUS_REGION_SCAN).map(|n| FmbIds::FOCUS_REGION_BASE + n))
            .collect();
        let pairs: Vec<String> = ids.iter().map(|&id| FmbIds::area_pairs(id)).collect();
        let reqs: Vec<(&str, &str, i64)> = pairs
            .iter()
            .map(|p| ("NationReference", p.as_str(), FmbIds::PROP_NAME))
            .collect();
        let res = self.read(&reqs)?;
        Ok(ids
            .into_iter()
            .zip(res)
            .filter_map(|(id, v)| {
                let label = Self::text(v.as_ref());
                (!label.is_empty()).then_some(BridgeFocusArea { id, label })
            })
            .collect())
    }

    /// Delete recruitment focus `id` (event `53` on the scouting info reference).
    pub fn delete_focus(&mut self, id: i64) -> Result<(), BridgeError> {
        let c = self.context()?;
        let info_pairs = FmbIds::focus_info_pairs(c);
        self.send(
            FmbIds::FOCUS_REMOVE,
            "ScoutingInfoReference",
            &info_pairs,
            &json!(["SI.Core.DynamicNumber", id.to_string()]),
        )?;
        Ok(())
    }

    /// Read all existing recruitment focuses in FM27.
    pub fn focus_list(&mut self, c: BridgeContext) -> Result<Vec<BridgeFocusItem>, BridgeError> {
        let info_pairs = FmbIds::focus_info_pairs(c);
        let res = self.read(&[("ScoutingInfoReference", &info_pairs, FmbIds::FOCUS_LIST)])?;
        let ids: Vec<i64> = Self::items(res.first().and_then(|v| v.as_ref()))
            .into_iter()
            .filter_map(|x| Self::pair_opt(Some(x), FmbIds::FOCUS_ID))
            .collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let pair_strs: Vec<String> = ids.iter().map(|&id| FmbIds::focus_pairs(c, id)).collect();
        let reqs: Vec<(&str, &str, i64)> = pair_strs
            .iter()
            .map(|ps| ("RecruitmentFocusItemReference", ps.as_str(), FmbIds::FOCUS_NAME))
            .collect();
        let names = self.read(&reqs)?;
        Ok(ids
            .into_iter()
            .zip(names)
            .map(|(id, nm)| BridgeFocusItem {
                id,
                name: nm
                    .as_ref()
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            })
            .collect())
    }

    /// Create a recruitment focus (scout assignment) in FM27 and return the created item.
    pub fn create_focus(
        &mut self,
        req: &BridgeFocusRequest,
        mut say: impl FnMut(&str),
    ) -> Result<BridgeFocusItem, BridgeError> {
        let c = self.context()?;
        let p = FmbIds::focus_pairs(c, -1);
        let areas_res = self.read(&[("RecruitmentFocusItemReference", &p, FmbIds::FOCUS_AREAS)])?;
        if !Self::items(areas_res.first().and_then(|v| v.as_ref())).is_empty() {
            return Err(BridgeError::State(
                self.l(
                    "Há um Recruitment Focus a meio no FM (com áreas escolhidas): termine-o ou cancele-o primeiro.",
                    "There is a Recruitment Focus half-created in FM (with areas chosen): finish or cancel it first.",
                )
                .to_string(),
            ));
        }
        let before: HashSet<i64> = self.focus_list(c)?.into_iter().map(|f| f.id).collect();
        say(self.l("Idade e capacidade", "Age and ability"));
        let num_rec = |n: u16| {
            dyn_ref(vec![
                dyn_num(FmbIds::KEY_NUMBER, n),
                dyn_str(FmbIds::KEY_PAYLOAD, &n.to_string()),
            ])
        };
        self.write(
            "RecruitmentFocusItemReference",
            &p,
            FmbIds::FOCUS_AGE_MIN,
            &num_rec(req.age_min),
        )?;
        self.write(
            "RecruitmentFocusItemReference",
            &p,
            FmbIds::FOCUS_AGE_MAX,
            &num_rec(req.age_max),
        )?;

        self.step_focus_stars(&p, FmbIds::FOCUS_CA, FmbIds::FOCUS_CA_STEP, req.ca_stars)?;
        self.step_focus_stars(&p, FmbIds::FOCUS_PA, FmbIds::FOCUS_PA_STEP, req.pa_stars)?;

        say(self.l("Áreas", "Areas"));
        for a in &req.areas {
            let area_rec = dyn_ref(vec![
                dyn_str(FmbIds::KEY_PAYLOAD, &a.label),
                dyn_entry(
                    FmbIds::KEY_NUMBER,
                    "SI.Bindable.DynamicReference",
                    dyn_ref(vec![dyn_num(FmbIds::KEY_PERSON_ID, a.id)]),
                ),
            ]);
            self.write("RecruitmentFocusItemReference", &p, FmbIds::FOCUS_AREA, &area_rec)?;
            self.send(
                FmbIds::FOCUS_ADD_AREA,
                "RecruitmentFocusItemReference",
                &p,
                &Value::Null,
            )?;
            self.transport.sleep_ms(250);
        }

        say(self.l("Posições", "Positions"));
        self.set_focus_positions(&p, req.any_position, &req.positions)?;

        let short_focus_name: String = req.name.chars().take(25).collect();
        self.write(
            "RecruitmentFocusItemReference",
            &p,
            FmbIds::FOCUS_NAME,
            &json!(["System.String", short_focus_name]),
        )?;
        self.transport.sleep_ms(300);

        say(self.l("A confirmar", "Confirming"));
        self.send(
            FmbIds::FOCUS_CONFIRM,
            "RecruitmentFocusItemReference",
            &p,
            &Value::Null,
        )?;
        const FOCUS_CREATE_POLL_MS: [u64; 4] = [150, 200, 250, 300];
        let created = self.poll_until(&FOCUS_CREATE_POLL_MS, |s| {
            let after = s.focus_list(c)?;
            Ok(after.into_iter().find(|f| !before.contains(&f.id)))
        })?;
        created.ok_or_else(|| {
            BridgeError::State(
                self.l(
                    "O FM não criou o Recruitment Focus.",
                    "FM did not create the Recruitment Focus.",
                )
                .to_string(),
            )
        })
    }

    /// Resets the focus item `pairs` (the write clears stale ticks): "Any position" when `any_position` or no
    /// position is given, otherwise "Any position" off and one pitch toggle per distinct cell.
    /// A duplicate cell is sent once: a second toggle would untick the first.
    pub fn set_focus_positions(
        &mut self,
        pairs: &str,
        any_position: bool,
        positions: &[BridgeFocusPosition],
    ) -> Result<(), BridgeError> {
        let any = any_position || positions.is_empty();
        self.write(
            "RecruitmentFocusItemReference",
            pairs,
            FmbIds::FOCUS_ANY_POSITION,
            &json!(["System.Boolean", if any { "True" } else { "False" }]),
        )?;
        self.transport.sleep_ms(250);
        if any {
            return Ok(());
        }
        let mut seen = HashSet::new();
        for pos in positions.iter().filter(|p| seen.insert((p.slot, p.in_possession))) {
            let rec = dyn_ref(vec![
                dyn_bool(FmbIds::FOCUS_POS_IN_POSSESSION, pos.in_possession),
                dyn_num(FmbIds::FOCUS_POS_BITS, pos.bits),
                dyn_num(FmbIds::FOCUS_POS_SLOT, pos.slot),
            ]);
            self.send(
                FmbIds::FOCUS_POSITION_TOGGLE,
                "RecruitmentFocusItemReference",
                pairs,
                &rec,
            )?;
            self.transport.sleep_ms(150);
        }
        Ok(())
    }

    fn step_focus_stars(
        &mut self,
        pairs: &str,
        prop: i64,
        step_ev: i64,
        stars: f32,
    ) -> Result<(), BridgeError> {
        let target = (10.0 + 2.0 * stars).round() as i64;
        for _ in 0..14 {
            let res = self.read(&[("RecruitmentFocusItemReference", pairs, prop)])?;
            let r = res.first().and_then(|v| v.as_ref());
            let v = Self::num_i64(Self::field(r, FmbIds::FOCUS_LEVEL)).unwrap_or(target);
            if v == target {
                return Ok(());
            }
            let dir = if v < target { "1" } else { "0" };
            self.send(
                step_ev,
                "RecruitmentFocusItemReference",
                pairs,
                &json!(["SI.Core.DynamicNumber", dir]),
            )?;
            self.transport.sleep_ms(200);
        }
        Ok(())
    }

    // ---- Training ----

    fn validate_team_ctx(&self, c: BridgeContext) -> Result<(), BridgeError> {
        if c.team <= 0 {
            return Err(BridgeError::State(
                self.l(
                    "Contexto FM inválido: team_id tem de ser > 0.",
                    "Invalid FM context: team_id must be > 0.",
                )
                .to_string(),
            ));
        }
        Ok(())
    }

    fn validate_player_training_ctx(
        &self,
        c: BridgeContext,
        person_id: i64,
    ) -> Result<(), BridgeError> {
        if person_id <= 0 || c.team <= 0 || c.manager <= 0 {
            return Err(BridgeError::State(
                self.l(
                    "Contexto de treino individual inválido: person_id, team e manager têm de ser > 0.",
                    "Invalid player training context: person_id, team, and manager must all be > 0.",
                )
                .to_string(),
            ));
        }
        Ok(())
    }

    /// Read FM27's Tactical Effectiveness report for the active tactic (read-only).
    pub fn read_tactical_effectiveness(
        &mut self,
        c: BridgeContext,
    ) -> Result<LiveTacticalEffectiveness, BridgeError> {
        let pairs = FmbIds::tactic_pairs(c);
        let res = self.read(&[("TeamTacticReference", &pairs, FmbIds::TE_PROP_REPORT)])?;
        res.first()
            .and_then(|v| v.as_ref())
            .filter(|v| !v.is_null())
            .and_then(Self::parse_tactical_effectiveness)
            .ok_or_else(|| {
                BridgeError::State(
                    self.l(
                        "O FM não devolveu a Eficácia Tática: abra uma vez o ecrã Táticas.",
                        "FM returned no Tactical Effectiveness: open the Tactics screen once.",
                    )
                    .to_string(),
                )
            })
    }

    /// `None` when the overall value or the Tactical Understanding node is missing, so an unreadable
    /// report is never presented as 0%.
    fn parse_tactical_effectiveness(root: &Value) -> Option<LiveTacticalEffectiveness> {
        let tu = Self::field(Some(root), FmbIds::TE_KEY_TU)?;
        let (overall, tactical_understanding) =
            (Self::te_pct(Some(root))?, Self::te_pct(Some(tu))?);
        let tu = Some(tu);
        let area = |k| Self::field(Some(root), k);
        let feedback = [
            FmbIds::TE_KEY_NEXT_MATCH,
            FmbIds::TE_KEY_ABILITY,
            FmbIds::TE_KEY_BUY_IN,
            FmbIds::TE_KEY_TU,
        ]
        .iter()
        .map(|&k| Self::field(area(k), FmbIds::TE_KEY_FEEDBACK))
        .chain(FmbIds::TE_TU_FEEDBACK.iter().map(|&k| Self::field(tu, k)))
        .filter_map(Self::te_text)
        .collect();
        Some(LiveTacticalEffectiveness {
            overall,
            tactical_understanding,
            player_ability: Self::te_pct(area(FmbIds::TE_KEY_ABILITY)),
            player_buy_in: Self::te_pct(area(FmbIds::TE_KEY_BUY_IN)),
            next_match_info: Self::te_pct(area(FmbIds::TE_KEY_NEXT_MATCH)),
            complexity: Self::te_pct(Self::field(tu, FmbIds::TE_KEY_COMPLEXITY)),
            tu_areas: FmbIds::TE_TU_AREAS
                .iter()
                .filter_map(|&(id, key)| Some((key, Self::te_pct(Self::field(tu, id))?)))
                .collect(),
            feedback,
        })
    }

    /// Percentage (0–100) stored under a report node's value record; `None` when absent.
    fn te_pct(node: Option<&Value>) -> Option<u8> {
        let value = Self::field(node, FmbIds::TE_KEY_VALUE);
        Self::num_i64(Self::field(value, FmbIds::TE_KEY_PCT)).map(|p| p.clamp(0, 100) as u8)
    }

    /// Staff text without FM's link markup: `\u{1}payload\u{2}Name\u{1}` becomes `Name`.
    fn te_text(rec: Option<&Value>) -> Option<String> {
        let raw = Self::field(rec, FmbIds::TE_KEY_TEXT)?.as_str()?;
        let (mut out, mut in_payload, mut in_name) = (String::new(), false, false);
        for ch in raw.chars() {
            match ch {
                '\u{1}' if in_name => in_name = false,
                '\u{1}' => in_payload = true,
                '\u{2}' => (in_payload, in_name) = (false, true),
                _ if !in_payload => out.push(ch),
                _ => {}
            }
        }
        let out = out.trim();
        (!out.is_empty()).then(|| out.to_string())
    }

    /// Read FM27's live Coaching Assignments screen (`TeamTrainingReference|1700935276`),
    /// batch-reading coach names via `PersonReference|1851878757`.
    pub fn read_coach_assignments(
        &mut self,
        c: BridgeContext,
    ) -> Result<BridgeCoachAssignments, BridgeError> {
        let tp = FmbIds::training_pairs(c);
        let res = self.read(&[(
            "TeamTrainingReference",
            &tp,
            FmbIds::TR_PROP_COACH_ASSIGNMENTS,
        )])?;
        let Some(root) = res.first().and_then(|v| v.as_ref()) else {
            return Ok(BridgeCoachAssignments::default());
        };
        if root.is_null() {
            return Ok(BridgeCoachAssignments::default());
        }

        let workloads = Self::parse_coach_cat_metrics(Self::field(
            Some(root),
            FmbIds::TR_KEY_COACH_WORKLOADS,
        ));
        let best_stars = Self::parse_coach_cat_metrics(Self::field(
            Some(root),
            FmbIds::TR_KEY_COACH_BEST_STARS,
        ));

        let mut coaches = Vec::new();
        for item in Self::items(Self::field(Some(root), FmbIds::TR_KEY_COACH_LIST)) {
            let person_field = Self::field(Some(item), FmbIds::TR_KEY_COACH_PERSON);
            let person_id = Self::pair_opt(person_field, FmbIds::KEY_PERSON_ID)
                .or_else(|| Self::num_i64(person_field))
                .unwrap_or(0);

            let mut internal_id = Self::num_i64(Self::field(
                Some(item),
                FmbIds::TR_KEY_COACH_INTERNAL_ID,
            ))
            .unwrap_or(0);

            let mut categories = Vec::with_capacity(FmbIds::TR_COACH_CAT_KEYS.len());
            for &(cat_id, cat_key) in &FmbIds::TR_COACH_CAT_KEYS {
                let cat_rec = Self::field(Some(item), cat_key);
                let can_assign = Self::bool_val(Self::field(cat_rec, FmbIds::TR_KEY_COACH_CAN))
                    .unwrap_or(false);
                let is_assigned =
                    Self::bool_val(Self::field(cat_rec, FmbIds::TR_KEY_COACH_ASSIGNED))
                        .unwrap_or(false);
                let target_rec = Self::field(cat_rec, FmbIds::TR_KEY_COACH_TARGET);
                let target_internal = Self::num_i64(Self::field(
                    target_rec,
                    FmbIds::TR_KEY_COACH_INTERNAL_ID,
                ))
                .or_else(|| Self::num_i64(Self::field(cat_rec, FmbIds::TR_KEY_COACH_INTERNAL_ID)))
                .unwrap_or(0);
                if internal_id == 0 && target_internal != 0 {
                    internal_id = target_internal;
                }
                let rating_box = Self::field(cat_rec, FmbIds::TR_KEY_COACH_RATING);
                let stars = Self::num_i32(
                    Self::field(rating_box, FmbIds::TR_KEY_COACH_RATING_CUR)
                        .or_else(|| Self::field(cat_rec, FmbIds::TR_KEY_COACH_RATING_CUR)),
                    0,
                );
                let resolved_cat_id = Self::num_i32(
                    Self::field(target_rec, FmbIds::TR_KEY_COACH_CAT_ID),
                    cat_id,
                );
                categories.push(BridgeCoachCategory {
                    cat_id: resolved_cat_id,
                    can_assign,
                    is_assigned,
                    stars,
                });
            }

            if internal_id == 0 {
                internal_id = person_id;
            }
            coaches.push(BridgeCoachEntry {
                person_id,
                internal_id,
                name: String::new(),
                categories,
            });
        }

        let mut seen = HashSet::new();
        let unique_pids: Vec<i64> = coaches
            .iter()
            .map(|x| x.person_id)
            .filter(|&pid| pid > 0 && seen.insert(pid))
            .collect();
        if !unique_pids.is_empty() {
            let pair_strs: Vec<String> = unique_pids
                .iter()
                .map(|&pid| FmbIds::person_pairs(pid))
                .collect();
            let reqs: Vec<(&str, &str, i64)> = pair_strs
                .iter()
                .map(|ps| ("PersonReference", ps.as_str(), FmbIds::PROP_NAME))
                .collect();
            let names = self.read(&reqs)?;
            let name_map: HashMap<i64, String> = unique_pids
                .into_iter()
                .zip(names)
                .filter_map(|(pid, val)| {
                    let nm = Self::text(val.as_ref());
                    (!nm.is_empty()).then_some((pid, nm))
                })
                .collect();
            for coach in &mut coaches {
                if let Some(nm) = name_map.get(&coach.person_id) {
                    coach.name = nm.clone();
                }
            }
        }
        for coach in &mut coaches {
            if coach.name.is_empty() {
                coach.name = format!("Coach #{}", coach.person_id);
            }
        }

        Ok(BridgeCoachAssignments {
            coaches,
            workloads,
            best_stars,
        })
    }

    fn parse_coach_cat_metrics(val: Option<&Value>) -> Vec<(i32, i32)> {
        let Some(v) = val else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if v.get("entries").is_some() {
            for &(cat_id, cat_key) in &FmbIds::TR_COACH_CAT_KEYS {
                if let Some(entry_val) = Self::field(Some(v), cat_key) {
                    let metric = Self::num_i64(Some(entry_val))
                        .or_else(|| {
                            Self::num_i64(Self::field(
                                Some(entry_val),
                                FmbIds::TR_KEY_COACH_RATING_CUR,
                            ))
                        })
                        .or_else(|| Self::num_i64(Self::field(Some(entry_val), FmbIds::KEY_NUMBER)))
                        .or_else(|| {
                            let r = Self::field(Some(entry_val), FmbIds::TR_KEY_COACH_RATING);
                            Self::num_i64(Self::field(r, FmbIds::TR_KEY_COACH_RATING_CUR))
                        });
                    if let Some(m) = metric.and_then(|n| i32::try_from(n).ok()) {
                        out.push((cat_id, m));
                    }
                }
            }
            return out;
        }

        for (idx, item) in Self::items(Some(v)).into_iter().enumerate() {
            let cat_id = Self::num_i32(
                Self::field(Some(item), FmbIds::TR_KEY_COACH_CAT_ID),
                idx as i32,
            );
            let metric = Self::num_i64(Some(item))
                .or_else(|| {
                    Self::num_i64(Self::field(Some(item), FmbIds::TR_KEY_COACH_RATING_CUR))
                })
                .or_else(|| Self::num_i64(Self::field(Some(item), FmbIds::KEY_NUMBER)))
                .or_else(|| {
                    let r = Self::field(Some(item), FmbIds::TR_KEY_COACH_RATING);
                    Self::num_i64(Self::field(r, FmbIds::TR_KEY_COACH_RATING_CUR))
                });
            if let Some(m) = metric.and_then(|n| i32::try_from(n).ok()) {
                out.push((cat_id, m));
            }
        }
        out
    }

    fn parse_calendar_day(d: &Value) -> Option<BridgeCalendarDay> {
        if d.is_null() {
            return None;
        }
        let date = Self::text(Self::field(Some(d), FmbIds::CAL_KEY_DATE));
        let day_name = Self::text(Self::field(Some(d), FmbIds::CAL_KEY_DAY_NAME));
        let flag_match =
            Self::bool_val(Self::field(Some(d), FmbIds::CAL_KEY_IS_MATCH)).unwrap_or(false);

        let mut any_match_slot = false;
        let mut slots = Vec::new();
        for (idx, s) in Self::items(Self::field(Some(d), FmbIds::CAL_KEY_SLOTS))
            .into_iter()
            .enumerate()
        {
            let slot_idx = Self::num_i32(
                Self::field(Some(s), FmbIds::CAL_KEY_SLOT_IDX),
                idx as i32,
            );
            let can_edit = Self::bool_val(Self::field(Some(s), FmbIds::CAL_KEY_SLOT_CAN_EDIT))
                .unwrap_or(false);
            let session_id_opt = Self::num_i64(Self::field(Some(s), FmbIds::CAL_KEY_SESSION_ID))
                .and_then(|n| i32::try_from(n).ok());
            let session_name = Self::text(Self::field(Some(s), FmbIds::CAL_KEY_SESSION_NAME));
            let category_id = Self::num_i32(Self::field(Some(s), FmbIds::CAL_KEY_CAT_ID), -1);

            let match_team = Self::field(Some(s), FmbIds::CAL_KEY_MATCH_TEAM);
            let has_match_team = match match_team {
                Some(v) if !v.is_null() => {
                    if v.get("pairs").is_some() {
                        Self::pair_opt(Some(v), FmbIds::KEY_PERSON_ID).unwrap_or(1) != 0
                    } else {
                        true
                    }
                }
                _ => false,
            };
            let slot_kind = Self::num_i32(Self::field(Some(s), FmbIds::CAL_KEY_SLOT_KIND), 0);
            let has_opponent = Self::field(Some(s), FmbIds::CAL_KEY_SLOT_OPPONENT)
                .is_some_and(|v| !v.is_null());
            let locked_match = !can_edit && session_id_opt.is_none() && !session_name.is_empty();
            if has_match_team
                || slot_kind == FmbIds::CAL_SLOT_KIND_MATCH
                || has_opponent
                || locked_match
            {
                any_match_slot = true;
            }

            slots.push(BridgeCalendarSlot {
                slot_idx,
                can_edit,
                session_id: session_id_opt.unwrap_or(-1),
                session_name,
                category_id,
            });
        }

        if date.is_empty() && slots.is_empty() {
            return None;
        }

        Some(BridgeCalendarDay {
            date,
            day_name,
            is_match_day: flag_match || any_match_slot,
            slots,
        })
    }

    /// Read FM27's live weekly training calendar (`READAT auto CalendarReference|1129607749`,
    /// falling back to plain `READ CalendarReference|1769563753` when Training › Calendar is closed).
    pub fn read_training_calendar(
        &mut self,
        c: BridgeContext,
    ) -> Result<Vec<BridgeCalendarDay>, BridgeError> {
        let pairs = FmbIds::calendar_training_pairs(c);
        let calendar_err_msg = self
            .l(
                "Calendário de treino vazio ou indisponível: abra Treino › Calendário no FM27 uma vez e tente novamente.",
                "Training calendar is empty or unavailable: open Training › Calendar in FM27 once and try again.",
            )
            .to_string();
        let calendar_err = || BridgeError::State(calendar_err_msg.clone());

        let mut days = Vec::new();
        match self.read_at(
            &[("CalendarReference", &pairs, FmbIds::CAL_PROP_DAYS)],
            Some("auto"),
        ) {
            Ok(res) => {
                if let Some(raw_days) = res.first().and_then(|v| v.as_ref()) {
                    for d in Self::items(Some(raw_days)) {
                        if let Some(day) = Self::parse_calendar_day(d) {
                            days.push(day);
                        }
                    }
                }
            }
            Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
            Err(_) => {}
        }

        if days.is_empty() || days.iter().all(|d| d.slots.is_empty()) {
            days.clear();
            let res = match self.read(&[(
                "CalendarReference",
                &pairs,
                FmbIds::CAL_PROP_WEEKS_OVERVIEW,
            )]) {
                Ok(v) => v,
                Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
                Err(_) => return Err(calendar_err()),
            };
            if let Some(raw_weeks) = res.first().and_then(|v| v.as_ref()) {
                for w in Self::items(Some(raw_weeks)) {
                    for &day_key in &FmbIds::CAL_WEEK_DAY_KEYS {
                        if let Some(day_val) = Self::field(Some(w), day_key) {
                            if let Some(day) = Self::parse_calendar_day(day_val) {
                                days.push(day);
                            }
                        }
                    }
                }
            }
        }

        if days.is_empty() || days.iter().all(|d| d.slots.is_empty()) {
            return Err(calendar_err());
        }
        Ok(days)
    }

    /// Read active mentoring group IDs from `TeamTrainingReference|2035896393`.
    pub fn read_mentoring_group_ids(&mut self, c: BridgeContext) -> Result<Vec<i64>, BridgeError> {
        let tp = FmbIds::training_pairs(c);
        let res = self.read(&[(
            "TeamTrainingReference",
            &tp,
            FmbIds::TR_PROP_MENTORING_GROUPS,
        )])?;
        let root = res.first().and_then(|v| v.as_ref());
        let list_val = Self::field(root, FmbIds::TR_KEY_MG_LIST).or(root);
        let mut ids = Vec::new();
        for item in Self::items(list_val) {
            if let Some(gid) = Self::pair_opt(Some(item), FmbIds::PAIR_MG_GROUP_KEY)
                .or_else(|| Self::num_i64(Some(item)))
            {
                if gid > 0 {
                    ids.push(gid);
                }
            }
        }
        Ok(ids)
    }

    /// Read `(name, sorted member person_ids)` of each mentoring group in `ids` in one `READ`
    /// using live-verified `MG_PROP_NAME` (`1851878757`) and `MG_PROP_MEMBERS` (`1919492167`).
    /// Returns `None` if any group read failed.
    fn read_mentoring_groups(
        &mut self,
        c: BridgeContext,
        ids: &[i64],
    ) -> Result<Option<Vec<(String, Vec<i64>)>>, BridgeError> {
        let pairs: Vec<String> = ids
            .iter()
            .map(|&gid| FmbIds::mentoring_group_pairs(c, gid))
            .collect();
        let reqs: Vec<(&str, &str, i64)> = pairs
            .iter()
            .flat_map(|p| {
                [FmbIds::MG_PROP_NAME, FmbIds::MG_PROP_MEMBERS]
                    .map(|prop| ("MentoringGroupReference", p.as_str(), prop))
            })
            .collect();
        let res = self.read(&reqs)?;
        if res.len() != ids.len() * 2 || res.iter().any(Option::is_none) {
            return Ok(None);
        }
        Ok(Some(
            res.chunks(2)
                .map(|r| {
                    let mut members: Vec<i64> = Self::items(r[1].as_ref())
                        .into_iter()
                        .map(|x| Self::pair(Some(x), FmbIds::KEY_PERSON_ID))
                        .filter(|&pid| pid > 0)
                        .collect();
                    members.sort_unstable();
                    (Self::text(r[0].as_ref()), members)
                })
                .collect(),
        ))
    }

    /// Whether live groups `ids` already hold exactly `targets` (same names and members, any order).
    fn mentoring_groups_live(
        &mut self,
        c: BridgeContext,
        ids: &[i64],
        targets: &[(&str, Vec<i64>)],
    ) -> bool {
        if ids.len() != targets.len() {
            return false;
        }
        if ids.is_empty() {
            return true;
        }
        // Best effort: a failed or unreadable response falls back to recreate, as before.
        let Ok(Some(mut live)) = self.read_mentoring_groups(c, ids) else {
            return false;
        };
        let mut want: Vec<(String, Vec<i64>)> = targets
            .iter()
            .map(|(name, pids)| {
                let mut pids = pids.clone();
                pids.sort_unstable();
                (name.to_string(), pids)
            })
            .collect();
        live.sort_unstable();
        want.sort_unstable();
        live == want
    }

    /// Read live condition intensity rules (`(tier, intensity_id, label)`), trying `READAT auto`
    /// first and falling back to plain `READ`.
    pub fn read_rest_conditions(
        &mut self,
        c: BridgeContext,
    ) -> Result<Vec<(i32, i32, String)>, BridgeError> {
        let tp = FmbIds::training_pairs(c);
        let parse_row = |item: &Value| -> Option<(i32, i32, String)> {
            let tier = Self::num_i32(Self::field(Some(item), FmbIds::TR_KEY_REST_TIER), -1);
            let rec_field = Self::field(Some(item), FmbIds::TR_KEY_REST_REC);
            let val_field = Self::field(Some(item), FmbIds::TR_KEY_REST_VAL);
            let intensity_id = Self::num_i32(
                Self::field(rec_field, FmbIds::KEY_NUMBER)
                    .or_else(|| Self::field(val_field, FmbIds::KEY_NUMBER))
                    .or(val_field),
                -1,
            );
            let label = Self::text(
                Self::field(rec_field, FmbIds::KEY_PAYLOAD)
                    .or_else(|| Self::field(val_field, FmbIds::KEY_PAYLOAD)),
            );
            if tier >= 0 && intensity_id >= 0 {
                Some((tier, intensity_id, label))
            } else {
                None
            }
        };
        let parse_rows = |val: Option<&Value>| -> Vec<(i32, i32, String)> {
            let mut out = Vec::new();
            let list = Self::items(val);
            if !list.is_empty() {
                for item in list {
                    if let Some(row) = parse_row(item) {
                        out.push(row);
                    }
                }
            } else if let Some(single) = val.filter(|v| v.is_object()) {
                if let Some(row) = parse_row(single) {
                    out.push(row);
                }
            }
            out
        };

        if let Ok(at_res) = self.read_at(
            &[(
                "TeamTrainingReference",
                &tp,
                FmbIds::TR_PROP_REST_CONDITIONS,
            )],
            Some("auto"),
        ) {
            let rows = parse_rows(at_res.first().and_then(|v| v.as_ref()));
            if !rows.is_empty() {
                return Ok(rows);
            }
        }

        let res = self.read(&[(
            "TeamTrainingReference",
            &tp,
            FmbIds::TR_PROP_REST_CONDITIONS,
        )])?;
        Ok(parse_rows(res.first().and_then(|v| v.as_ref())))
    }

    fn set_player_focus_inner(
        &mut self,
        c: BridgeContext,
        person_id: i64,
        focus_id: i32,
        focus_label: &str,
    ) -> Result<(bool, Option<i64>), BridgeError> {
        self.validate_player_training_ctx(c, person_id)?;
        let pairs = FmbIds::player_training_pairs(c, person_id);
        let res = self.read(&[("PlayerTrainingReference", &pairs, FmbIds::PT_PROP_FOCUS)])?;
        let rec = self.player_rec(res.into_iter().next().flatten(), Self::FOCUS_UNAVAILABLE)?;
        self.write_focus(&pairs, rec, focus_id, focus_label)
    }

    const FOCUS_UNAVAILABLE: (&'static str, &'static str) = (
        "Dados de foco individual indisponíveis para o jogador.",
        "Individual focus data unavailable for player.",
    );
    const OOP_UNAVAILABLE: (&'static str, &'static str) = (
        "Dados de treino sem bola indisponíveis para o jogador.",
        "Out-of-possession training data unavailable for player.",
    );
    const POS_UNAVAILABLE: (&'static str, &'static str) = (
        "Dados de posição/papel individual indisponíveis para o jogador.",
        "Individual position/role data unavailable for player.",
    );

    /// The player's training record, or the `unavailable` error when FM returned nothing usable.
    fn player_rec(
        &self,
        value: Option<Value>,
        unavailable: (&str, &str),
    ) -> Result<Value, BridgeError> {
        value
            .filter(|v| !v.is_null())
            .ok_or_else(|| BridgeError::State(self.l(unavailable.0, unavailable.1).to_string()))
    }

    /// Current id under `key` (`PT_KEY_FOCUS_CUR` or `PT_KEY_OOP_CUR`) of a focus or OOP record.
    fn cur_id_of(rec: &Value, key: i64) -> Option<i32> {
        let cur = Self::field(Some(rec), key);
        Self::num_i64(Self::field(cur, FmbIds::KEY_NUMBER)).and_then(|n| i32::try_from(n).ok())
    }

    /// Staff id FM reports on a focus record, if positive.
    fn staff_of(rec: &Value) -> Option<i64> {
        let ctx = Self::field(Some(rec), FmbIds::PT_KEY_CTX);
        let staff_ref = Self::field(ctx, FmbIds::PT_KEY_STAFF);
        Self::num_i64(Self::field(staff_ref, FmbIds::KEY_PERSON_ID))
            .or_else(|| Self::pair_opt(staff_ref, FmbIds::KEY_PERSON_ID))
            .filter(|&id| id > 0)
    }

    /// Current (position bits, role bits) of a position record; handles both record shapes.
    fn pos_role_of(rec: &Value) -> (Option<u64>, Option<u64>) {
        let cur_entry = Self::field(Some(rec), FmbIds::PT_KEY_POS_CUR);
        let cur_inner = Self::field(cur_entry, FmbIds::KEY_NUMBER);
        if cur_inner.is_some_and(|v| v.is_object()) {
            (
                Self::num_u64(Self::field(cur_inner, FmbIds::PT_KEY_POS_BIT)),
                Self::num_u64(Self::field(cur_inner, FmbIds::KEY_NUMBER)),
            )
        } else {
            (
                Self::num_u64(Self::field(cur_entry, FmbIds::PT_KEY_POS_BIT)),
                Self::num_u64(cur_inner),
            )
        }
    }

    /// Focus or OOP record with `key` (`PT_KEY_FOCUS_CUR` or `PT_KEY_OOP_CUR`) set to `id`.
    fn cur_write(mut rec: Value, key: i64, id: i32, label: &str) -> Value {
        let new_val = dyn_ref(vec![
            dyn_num(FmbIds::KEY_NUMBER, id),
            dyn_str(FmbIds::KEY_PAYLOAD, label),
        ]);
        set_record_entry(&mut rec, key, "SI.Bindable.DynamicReference", new_val);
        rec
    }

    /// Position record with the new position/role set in place.
    fn pos_write(mut rec: Value, pos_bits: u64, role_bits: u64, label: &str) -> Value {
        let new_val = dyn_ref(vec![
            dyn_str(FmbIds::KEY_PAYLOAD, label),
            dyn_entry(
                FmbIds::KEY_NUMBER,
                "SI.Bindable.DynamicReference",
                dyn_ref(vec![
                    dyn_num(FmbIds::PT_KEY_POS_BIT, pos_bits),
                    dyn_str(FmbIds::KEY_PAYLOAD, label),
                    dyn_num(FmbIds::KEY_NUMBER, role_bits),
                ]),
            ),
        ]);
        set_record_entry(
            &mut rec,
            FmbIds::PT_KEY_POS_CUR,
            "SI.Bindable.DynamicReference",
            new_val,
        );
        rec
    }

    /// Set a player's Additional Focus (`1347709286` -> mutate `1916366157` -> `SENDJ 1280659764`).
    pub fn set_player_focus(
        &mut self,
        c: BridgeContext,
        person_id: i64,
        focus_id: i32,
        focus_label: &str,
    ) -> Result<bool, BridgeError> {
        Ok(self
            .set_player_focus_inner(c, person_id, focus_id, focus_label)?
            .0)
    }

    /// Set a player's Out-of-Possession role training (`1180201071` -> mutate `1177831020` -> `SENDJ 1176516205`).
    pub fn set_player_oop_training(
        &mut self,
        c: BridgeContext,
        person_id: i64,
        oop_id: i32,
        oop_label: &str,
    ) -> Result<bool, BridgeError> {
        self.validate_player_training_ctx(c, person_id)?;
        let pairs = FmbIds::player_training_pairs(c, person_id);
        let res = self.read(&[("PlayerTrainingReference", &pairs, FmbIds::PT_PROP_OOP)])?;
        let rec = self.player_rec(res.into_iter().next().flatten(), Self::OOP_UNAVAILABLE)?;
        self.write_oop(&pairs, rec, oop_id, oop_label)
    }

    /// Set a player's individual training intensity (`SENDJ 1735948081`).
    pub fn set_player_intensity(
        &mut self,
        c: BridgeContext,
        person_id: i64,
        intensity: TrainingIntensity,
        staff_id: i64,
    ) -> Result<(), BridgeError> {
        self.validate_player_training_ctx(c, person_id)?;
        let pairs = FmbIds::player_training_pairs(c, person_id);
        let resolved_staff = if staff_id > 0 { staff_id } else { c.manager };
        let rec = dyn_ref(vec![
            dyn_str(FmbIds::KEY_PAYLOAD, intensity.fm_label()),
            dyn_entry(
                FmbIds::PT_KEY_CTX,
                "SI.Bindable.DynamicReference",
                dyn_ref(vec![
                    dyn_entry(
                        FmbIds::REF_TEAM_TRAINING_TEAM,
                        "SI.Bindable.DynamicReference",
                        dyn_ref(vec![dyn_num(FmbIds::KEY_PERSON_ID, c.team)]),
                    ),
                    dyn_entry(
                        FmbIds::PT_KEY_STAFF,
                        "SI.Bindable.DynamicReference",
                        dyn_ref(vec![dyn_num(FmbIds::KEY_PERSON_ID, resolved_staff)]),
                    ),
                ]),
            ),
            dyn_bool(FmbIds::PT_KEY_INT_FLAG1, true),
            dyn_bool(FmbIds::PT_KEY_INT_FLAG2, false),
            dyn_num(FmbIds::KEY_NUMBER, intensity.fm_id()),
        ]);
        self.send(
            FmbIds::TR_EV_PLAYER_INTENSITY,
            "PlayerTrainingReference",
            &pairs,
            &rec,
        )?;
        Ok(())
    }

    /// Set a player's In-Possession position/role training (`1347707238` -> mutate `1484020313` -> `SENDJ 2052018511`).
    pub fn set_player_position_role(
        &mut self,
        c: BridgeContext,
        person_id: i64,
        pos_bits: u64,
        role_bits: u64,
        role_label: &str,
    ) -> Result<bool, BridgeError> {
        self.validate_player_training_ctx(c, person_id)?;
        let pairs = FmbIds::player_training_pairs(c, person_id);
        let res = self.read(&[("PlayerTrainingReference", &pairs, FmbIds::PT_PROP_POS)])?;
        let rec = self.player_rec(res.into_iter().next().flatten(), Self::POS_UNAVAILABLE)?;
        self.write_position(&pairs, rec, pos_bits, role_bits, role_label)
    }

    /// Writes only the focus, OOP and position/role props that differ from FM's current values.
    /// Returns the staff id FM reports on the focus record, if any.
    fn apply_player_props(
        &mut self,
        pairs: &str,
        rec: &IndividualTrainingRec,
        [focus, oop, pos]: [Option<Value>; 3],
    ) -> Result<Option<i64>, BridgeError> {
        let focus = self.player_rec(focus, Self::FOCUS_UNAVAILABLE)?;
        let (_, staff_id) = self.write_focus(pairs, focus, rec.focus_id, rec.focus_en)?;
        if rec.oop_training_id != 50 {
            let oop = self.player_rec(oop, Self::OOP_UNAVAILABLE)?;
            self.write_oop(pairs, oop, rec.oop_training_id, rec.oop_training_label)?;
        }
        let base_code = slot_base_code(&rec.slot_code);
        let Some((pos_bits, role_spec)) =
            FmbIds::ip_bits(base_code).zip(FmbIds::tactic_role(rec.ip_role_id))
        else {
            return Ok(staff_id);
        };
        if pos_bits != 1 && !base_code.eq_ignore_ascii_case("GK") {
            let pos = self.player_rec(pos, Self::POS_UNAVAILABLE)?;
            self.write_position(pairs, pos, pos_bits, role_spec.bits, role_spec.en_name)?;
        }
        Ok(staff_id)
    }

    /// Sends the focus record unless FM already holds `focus_id`. Returns whether it was sent and the staff id.
    fn write_focus(
        &mut self,
        pairs: &str,
        rec: Value,
        focus_id: i32,
        label: &str,
    ) -> Result<(bool, Option<i64>), BridgeError> {
        let staff_id = Self::staff_of(&rec);
        if Self::cur_id_of(&rec, FmbIds::PT_KEY_FOCUS_CUR) == Some(focus_id) {
            return Ok((false, staff_id));
        }
        let rec = Self::cur_write(rec, FmbIds::PT_KEY_FOCUS_CUR, focus_id, label);
        self.send(
            FmbIds::TR_EV_PLAYER_FOCUS,
            "PlayerTrainingReference",
            pairs,
            &rec,
        )?;
        Ok((true, staff_id))
    }

    /// Sends the OOP record unless FM already holds `oop_id`. Returns whether it was sent.
    fn write_oop(
        &mut self,
        pairs: &str,
        rec: Value,
        oop_id: i32,
        label: &str,
    ) -> Result<bool, BridgeError> {
        if Self::cur_id_of(&rec, FmbIds::PT_KEY_OOP_CUR) == Some(oop_id) {
            return Ok(false);
        }
        let rec = Self::cur_write(rec, FmbIds::PT_KEY_OOP_CUR, oop_id, label);
        self.send(
            FmbIds::TR_EV_PLAYER_OOP,
            "PlayerTrainingReference",
            pairs,
            &rec,
        )?;
        Ok(true)
    }

    /// Sends the position/role record unless FM already holds both values. Returns whether it was sent.
    fn write_position(
        &mut self,
        pairs: &str,
        rec: Value,
        pos_bits: u64,
        role_bits: u64,
        label: &str,
    ) -> Result<bool, BridgeError> {
        if Self::pos_role_of(&rec) == (Some(pos_bits), Some(role_bits)) {
            return Ok(false);
        }
        let rec = Self::pos_write(rec, pos_bits, role_bits, label);
        self.send(
            FmbIds::TR_EV_PLAYER_POS,
            "PlayerTrainingReference",
            pairs,
            &rec,
        )?;
        Ok(true)
    }

    /// Matches each rec to a FM person by uid. Unmatched recs are counted as skipped with a note.
    fn resolve_training_targets(
        &self,
        recs: &[IndividualTrainingRec],
        squad: &[Player],
        uid_map: &HashMap<String, i64>,
        summary: &mut BridgeTrainingApplySummary,
    ) -> Vec<(usize, i64)> {
        let mut resolved = Vec::with_capacity(recs.len());
        for (idx, rec) in recs.iter().enumerate() {
            let player = squad.iter().find(|p| p.id == rec.player_id);
            let person_id = player
                .and_then(|p| {
                    p.meta
                        .uid
                        .as_deref()
                        .or(p.uniq.as_deref())
                        .or(p.uid.as_deref())
                })
                .and_then(|u| uid_map.get(u.trim()).copied())
                .filter(|&pid| pid > 0);
            let Some(person_id) = person_id else {
                summary.skipped += 1;
                summary.notes.push(format!(
                    "{}: {}",
                    rec.player_name,
                    self.l("não encontrado no FM (uid)", "not found in FM (uid)")
                ));
                continue;
            };
            resolved.push((idx, person_id));
        }
        resolved
    }

    /// Reads focus, OOP and position props for each player in one batched READ.
    fn read_training_rows(
        &mut self,
        pairs: &[String],
    ) -> Result<Vec<[Option<Value>; 3]>, BridgeError> {
        let reqs: Vec<(&str, &str, i64)> = pairs
            .iter()
            .flat_map(|pair| {
                [
                    FmbIds::PT_PROP_FOCUS,
                    FmbIds::PT_PROP_OOP,
                    FmbIds::PT_PROP_POS,
                ]
                .map(|prop| ("PlayerTrainingReference", pair.as_str(), prop))
            })
            .collect();
        let mut props = self.read(&reqs)?.into_iter();
        Ok(pairs
            .iter()
            .map(|_| std::array::from_fn(|_| props.next().flatten()))
            .collect())
    }

    /// Apply individual training recommendations (focus, OOP role, IP position/role, intensity)
    /// for all matched players in `squad`.
    pub fn apply_individual_training(
        &mut self,
        recs: &[IndividualTrainingRec],
        squad: &[Player],
        mut say: impl FnMut(&str),
    ) -> Result<BridgeTrainingApplySummary, BridgeError> {
        let c = self.context()?;
        self.validate_team_ctx(c)?;
        if c.manager <= 0 {
            return Err(BridgeError::State(
                self.l(
                    "Contexto FM inválido: manager_id tem de ser > 0.",
                    "Invalid FM context: manager_id must be > 0.",
                )
                .to_string(),
            ));
        }
        let uid_map = self.persons_of(c)?;
        let mut summary = BridgeTrainingApplySummary {
            section: "individual".to_string(),
            ..Default::default()
        };
        let total = recs.len();

        let resolved = self.resolve_training_targets(recs, squad, &uid_map, &mut summary);
        for &(_, pid) in &resolved {
            self.validate_player_training_ctx(c, pid)?;
        }
        let pairs: Vec<String> = resolved
            .iter()
            .map(|&(_, pid)| FmbIds::player_training_pairs(c, pid))
            .collect();
        let rows = self.read_training_rows(&pairs)?;
        for (n, (&(idx, person_id), row)) in resolved.iter().zip(rows).enumerate() {
            let rec = &recs[idx];
            say(&format!("{}/{} · {}", idx + 1, total, rec.player_name));
            let staff = self.apply_player_props(&pairs[n], rec, row)?;
            self.set_player_intensity(c, person_id, rec.intensity, staff.unwrap_or(c.manager))?;
            summary.applied += 1;
            self.transport.sleep_ms(50);
        }

        Ok(summary)
    }

    /// Apply rest/condition intensity rules (`tier 0..=4`, `intensity 0..=3`).
    pub fn apply_rest_intensity(
        &mut self,
        rules: &[RestConditionRule],
    ) -> Result<BridgeTrainingApplySummary, BridgeError> {
        let c = self.context()?;
        self.validate_team_ctx(c)?;
        let tp = FmbIds::training_pairs(c);
        let mut summary = BridgeTrainingApplySummary {
            section: "rest".to_string(),
            ..Default::default()
        };
        // Best effort: if the live read fails, every rule is written, as before.
        let live = self.read_rest_conditions(c).unwrap_or_default();

        for rule in rules {
            if !(0..=4).contains(&rule.tier) || !(0..=3).contains(&rule.intensity_id) {
                summary.skipped += 1;
                summary.notes.push(format!(
                    "tier {} / intensity {} out of range",
                    rule.tier, rule.intensity_id
                ));
                continue;
            }
            if live
                .iter()
                .any(|&(tier, id, _)| tier == rule.tier && id == rule.intensity_id)
            {
                summary.applied += 1;
                continue;
            }
            let payload = dyn_ref(vec![
                dyn_num(FmbIds::KEY_NUMBER, rule.intensity_id),
                dyn_str(FmbIds::KEY_PAYLOAD, rule.intensity_label),
                dyn_num(FmbIds::TR_KEY_REST_TIER, rule.tier),
            ]);
            self.send(
                FmbIds::TR_EV_SET_REST_INTENSITY,
                "TeamTrainingReference",
                &tp,
                &payload,
            )?;
            summary.applied += 1;
            self.transport.sleep_ms(100);
        }

        Ok(summary)
    }

    /// Apply coach-to-category assignment changes (`TR_EV_ASSIGN_COACH` / `TR_EV_UNASSIGN_COACH`).
    pub fn apply_coach_assignments(
        &mut self,
        plan: &CoachAssignmentPlan,
    ) -> Result<BridgeTrainingApplySummary, BridgeError> {
        let c = self.context()?;
        self.validate_team_ctx(c)?;
        let tp = FmbIds::training_pairs(c);
        let mut summary = BridgeTrainingApplySummary {
            section: "coaches".to_string(),
            ..Default::default()
        };

        for ch in &plan.changes {
            let ev = if ch.assign {
                FmbIds::TR_EV_ASSIGN_COACH
            } else {
                FmbIds::TR_EV_UNASSIGN_COACH
            };
            let payload = dyn_ref(vec![
                dyn_num(FmbIds::TR_KEY_COACH_INTERNAL_ID, ch.coach_internal_id),
                dyn_num(FmbIds::TR_KEY_COACH_CAT_ID, ch.cat_id),
            ]);
            self.send(ev, "TeamTrainingReference", &tp, &payload)?;
            summary.applied += 1;
            self.transport.sleep_ms(100);
        }

        Ok(summary)
    }

    /// Create a single mentoring group by explicit FM `person_id`s (`>= 3`, all `> 0`).
    pub fn create_mentoring_group(
        &mut self,
        c: BridgeContext,
        group_id: i64,
        name: &str,
        person_ids: &[i64],
    ) -> Result<(), BridgeError> {
        self.validate_team_ctx(c)?;
        if group_id <= 0 {
            return Err(BridgeError::State(
                self.l(
                    "ID de grupo de mentoria inválido (tem de ser > 0).",
                    "Invalid mentoring group ID (must be > 0).",
                )
                .to_string(),
            ));
        }
        let valid_pids: Vec<i64> = person_ids.iter().copied().filter(|&pid| pid > 0).collect();
        if valid_pids.len() < 3 || valid_pids.len() != person_ids.len() {
            return Err(BridgeError::State(
                self.l(
                    "Um grupo de mentoria precisa de pelo menos 3 jogadores válidos (person_id > 0).",
                    "A mentoring group requires at least 3 valid players (person_id > 0).",
                )
                .to_string(),
            ));
        }

        let tp = FmbIds::training_pairs(c);
        let null_ref = json!(["SI.Bindable.NullReference", "SI.Bindable.NullReference"]);
        self.send(
            FmbIds::TR_EV_MENTORING_ADD,
            "TeamTrainingReference",
            &tp,
            &null_ref,
        )?;
        self.transport.sleep_ms(150);

        let mg_pairs = FmbIds::mentoring_group_pairs(c, group_id);
        let members_payload = Value::Array(
            valid_pids
                .iter()
                .map(|&pid| json!([FmbIds::REF_PERSON, person_ref(pid)]))
                .collect(),
        );
        self.send(
            FmbIds::MG_EV_EDIT,
            "MentoringGroupReference",
            &mg_pairs,
            &members_payload,
        )?;
        self.transport.sleep_ms(150);

        self.send(
            FmbIds::MG_EV_RENAME,
            "MentoringGroupReference",
            &mg_pairs,
            &json!(["System.String", name]),
        )?;
        self.transport.sleep_ms(150);
        Ok(())
    }

    /// Delete one mentoring group by FM group ID (`TR_EV_MENTORING_DELETE`).
    pub fn delete_mentoring_group(
        &mut self,
        c: BridgeContext,
        group_id: i64,
    ) -> Result<(), BridgeError> {
        self.validate_team_ctx(c)?;
        if group_id <= 0 {
            return Err(BridgeError::State(
                self.l(
                    "ID de grupo de mentoria inválido (tem de ser > 0).",
                    "Invalid mentoring group ID (must be > 0).",
                )
                .to_string(),
            ));
        }
        let tp = FmbIds::training_pairs(c);
        self.send(
            FmbIds::TR_EV_MENTORING_DELETE,
            "TeamTrainingReference",
            &tp,
            &json!(["SI.Core.DynamicNumber", group_id.to_string()]),
        )?;
        Ok(())
    }

    /// Replace all live FM27 mentoring groups with `groups` (deleting existing ones in descending order).
    /// Skips the replace when the live groups already match by name and members.
    pub fn apply_mentoring_groups(
        &mut self,
        groups: &[MentoringGroupRec],
        squad: &[Player],
    ) -> Result<BridgeTrainingApplySummary, BridgeError> {
        let c = self.context()?;
        self.validate_team_ctx(c)?;
        let uid_map = self.persons_of(c)?;
        let mut summary = BridgeTrainingApplySummary {
            section: "mentoring".to_string(),
            ..Default::default()
        };

        let mut targets = Vec::new();
        for group in groups {
            let pids = mentoring_group_pids(group, squad, &uid_map);
            if pids.len() < 3 {
                summary.skipped += 1;
                summary.notes.push(format!(
                    "{}: < 3 resolved players ({})",
                    group.name,
                    pids.len()
                ));
                continue;
            }
            targets.push((group.name.as_str(), pids));
        }

        let mut existing = self.read_mentoring_group_ids(c)?;
        if self.mentoring_groups_live(c, &existing, &targets) {
            summary.applied = targets.len();
            return Ok(summary);
        }
        existing.sort_unstable_by(|a, b| b.cmp(a));
        for gid in existing {
            self.delete_mentoring_group(c, gid)?;
            self.transport.sleep_ms(150);
        }

        for (group_idx, (name, pids)) in (1_i64..).zip(&targets) {
            self.create_mentoring_group(c, group_idx, name, pids)?;
            summary.applied += 1;
        }

        Ok(summary)
    }

    fn send_single_slot_edit(
        &mut self,
        cal_pairs: &str,
        null_ref: &Value,
        date: &str,
        slot_idx: i32,
        current_session_id: i32,
        new_session_id: i32,
    ) -> Result<(), BridgeError> {
        let sel_rec = calendar_slot_record(date, slot_idx, current_session_id);
        if let Err(e) = self.send(
            FmbIds::CAL_EV_SELECT_SESSION,
            "CalendarReference",
            cal_pairs,
            &sel_rec,
        ) {
            let _ = self.send(
                FmbIds::CAL_EV_CANCEL_WEEK,
                "CalendarReference",
                cal_pairs,
                null_ref,
            );
            return Err(e);
        }
        self.transport.sleep_ms(25);

        let confirm_rec = dyn_ref(vec![dyn_num(FmbIds::CAL_KEY_SESSION_ID, new_session_id)]);
        if let Err(e) = self.send(
            FmbIds::CAL_EV_CONFIRM_SESSION,
            "CalendarReference",
            cal_pairs,
            &confirm_rec,
        ) {
            let _ = self.send(
                FmbIds::CAL_EV_CANCEL_WEEK,
                "CalendarReference",
                cal_pairs,
                null_ref,
            );
            return Err(e);
        }
        self.transport.sleep_ms(25);
        Ok(())
    }

    fn find_calendar_slot<'a>(
        days: &'a [BridgeCalendarDay],
        date: &str,
        slot_idx: i32,
    ) -> Option<&'a BridgeCalendarSlot> {
        days.iter()
            .find(|d| d.date == date)
            .and_then(|d| d.slots.iter().find(|s| s.slot_idx == slot_idx))
    }

    const CALENDAR_POLL_MS: [u64; 3] = [60, 100, 150];

    fn is_unconfirmed(readback: &[BridgeCalendarDay], edit: &CalendarSlotEdit) -> bool {
        Self::find_calendar_slot(readback, &edit.date, edit.slot_idx)
            .is_some_and(|slot| slot.session_id != edit.new_session_id)
    }

    /// Poll the calendar after a commit until no edited slot in `batch` still shows its old session.
    /// Returns the readback that settled the batch. Returns `None` when a read fails: polling stops
    /// there (no retry) and the caller treats the batch as applied.
    fn poll_calendar_readback(
        &mut self,
        c: BridgeContext,
        batch: &[&CalendarSlotEdit],
    ) -> Result<Option<Vec<BridgeCalendarDay>>, BridgeError> {
        let mut last = None;
        self.poll_until(&Self::CALENDAR_POLL_MS, |s| {
            let readback = match s.read_training_calendar(c) {
                Ok(readback) => readback,
                Err(_) => {
                    last = None;
                    return Ok(Some(()));
                }
            };
            let settled = !batch.iter().any(|e| Self::is_unconfirmed(&readback, e));
            last = Some(readback);
            Ok(settled.then_some(()))
        })?;
        Ok(last)
    }

    /// Apply weekly calendar slot edits, grouped by calendar week (`Begin` -> `Select` + `Confirm` -> `Commit`),
    /// with best-effort read-back verification and one single-slot retry per unconfirmed slot.
    pub fn apply_calendar_edits(
        &mut self,
        edits: &[CalendarSlotEdit],
        mut say: impl FnMut(&str),
    ) -> Result<BridgeTrainingApplySummary, BridgeError> {
        let c = self.context()?;
        self.validate_team_ctx(c)?;
        let mut summary = BridgeTrainingApplySummary {
            section: "calendar".to_string(),
            ..Default::default()
        };
        if edits.is_empty() {
            return Ok(summary);
        }

        let cal_pairs = FmbIds::calendar_training_pairs(c);
        let null_ref = json!(["SI.Bindable.NullReference", "SI.Bindable.NullReference"]);

        let mut week_batches: Vec<(Option<i64>, Vec<&CalendarSlotEdit>)> = Vec::new();
        for edit in edits {
            let wk = week_key_from_date(&edit.date);
            if let Some((_, batch)) = week_batches.iter_mut().find(|(k, _)| *k == wk) {
                batch.push(edit);
            } else {
                week_batches.push((wk, vec![edit]));
            }
        }

        let total = edits.len();
        let mut done = 0usize;
        for (_, batch) in week_batches {
            let Some(first) = batch.first() else {
                continue;
            };
            let begin_rec =
                calendar_slot_record(&first.date, first.slot_idx, first.current_session_id);
            self.send(
                FmbIds::CAL_EV_BEGIN_WEEK_EDIT,
                "CalendarReference",
                &cal_pairs,
                &begin_rec,
            )?;
            self.transport.sleep_ms(50);

            for edit in &batch {
                done += 1;
                say(&format!(
                    "{}/{} · {} #{}",
                    done, total, edit.date, edit.slot_idx
                ));
                self.send_single_slot_edit(
                    &cal_pairs,
                    &null_ref,
                    &edit.date,
                    edit.slot_idx,
                    edit.current_session_id,
                    edit.new_session_id,
                )?;
            }

            self.send(
                FmbIds::CAL_EV_COMMIT_WEEK,
                "CalendarReference",
                &cal_pairs,
                &null_ref,
            )?;
            let Some(readback) = self.poll_calendar_readback(c, &batch)? else {
                summary.applied += batch.len();
                continue;
            };

            let mut unconfirmed: Vec<(&CalendarSlotEdit, i32)> = Vec::new();
            for edit in &batch {
                match Self::find_calendar_slot(&readback, &edit.date, edit.slot_idx) {
                    Some(slot) if slot.session_id != edit.new_session_id => {
                        unconfirmed.push((edit, slot.session_id));
                    }
                    _ => summary.applied += 1,
                }
            }

            if !unconfirmed.is_empty() {
                let (first_retry, first_obs) = unconfirmed[0];
                let retry_begin =
                    calendar_slot_record(&first_retry.date, first_retry.slot_idx, first_obs);
                self.send(
                    FmbIds::CAL_EV_BEGIN_WEEK_EDIT,
                    "CalendarReference",
                    &cal_pairs,
                    &retry_begin,
                )?;
                self.transport.sleep_ms(50);
                for &(edit, observed) in &unconfirmed {
                    self.send_single_slot_edit(
                        &cal_pairs,
                        &null_ref,
                        &edit.date,
                        edit.slot_idx,
                        observed,
                        edit.new_session_id,
                    )?;
                }
                self.send(
                    FmbIds::CAL_EV_COMMIT_WEEK,
                    "CalendarReference",
                    &cal_pairs,
                    &null_ref,
                )?;
                self.transport.sleep_ms(120);

                if let Ok(recheck) = self.read_training_calendar(c) {
                    for (edit, _) in unconfirmed {
                        match Self::find_calendar_slot(&recheck, &edit.date, edit.slot_idx) {
                            Some(slot) if slot.session_id != edit.new_session_id => {
                                summary.failed += 1;
                                summary.notes.push(format!(
                                    "{} #{}: expected {}, observed {}",
                                    edit.date, edit.slot_idx, edit.new_session_id, slot.session_id
                                ));
                            }
                            _ => summary.applied += 1,
                        }
                    }
                } else {
                    summary.applied += unconfirmed.len();
                }
            }
        }

        Ok(summary)
    }

    fn parse_fm_schedule_descriptor(
        desc: Option<&Value>,
        name: String,
        category: String,
        require_is_custom_flag: bool,
    ) -> Option<BridgeFmSchedule> {
        let uid = Self::num_i64(Self::field(desc, FmbIds::SCHED_KEY_UID))?;
        let is_custom_opt = Self::bool_val(Self::field(desc, FmbIds::SCHED_KEY_IS_CUSTOM));
        if require_is_custom_flag && is_custom_opt.is_none() {
            return None;
        }
        let is_custom = is_custom_opt.unwrap_or(false);
        let builtin_cat_id =
            Self::num_i64(Self::field(desc, FmbIds::SCHED_KEY_BUILTIN_CAT)).unwrap_or(0);
        let match_variant =
            Self::num_i64(Self::field(desc, FmbIds::SCHED_KEY_MATCH_COUNT)).unwrap_or(0);
        let sub_variant =
            Self::num_i64(Self::field(desc, FmbIds::SCHED_KEY_SUB_VARIANT)).unwrap_or(0);
        let description = Self::field(desc, FmbIds::SCHED_KEY_DESC)
            .filter(|v| !v.is_null())
            .map(|v| Self::text(Some(v)))
            .filter(|s| !s.is_empty());
        let resolved_name = if name.is_empty() {
            Self::text(Self::field(desc, FmbIds::SCHED_KEY_NAME))
        } else {
            name
        };

        Some(BridgeFmSchedule {
            uid,
            name: resolved_name,
            category,
            is_custom,
            builtin_cat_id,
            match_variant,
            sub_variant,
            description,
        })
    }

    /// Read all FM27 training schedules (Custom schedules first, then Built-in schedules)
    /// from `CustomTrainingScheduleReference|2004448103`.
    pub fn read_fm_schedules(
        &mut self,
        c: BridgeContext,
    ) -> Result<Vec<BridgeFmSchedule>, BridgeError> {
        let pairs = FmbIds::custom_schedule_pairs(c);
        let res = self.read(&[(
            "CustomTrainingScheduleReference",
            &pairs,
            FmbIds::SCHED_PROP_ALL_LIST,
        )])?;
        let raw = res.first().and_then(|v| v.as_ref());

        let mut custom = Vec::new();
        let mut builtin = Vec::new();

        for cat in Self::items(raw) {
            let header = Self::field(Some(cat), FmbIds::SCHED_KEY_HEADER);
            let category_name = Self::text(Self::field(header, FmbIds::KEY_PAYLOAD));
            if category_name == "Delete Schedule" || category_name == "New Schedule" {
                continue;
            }
            let Some(cat_num) = Self::num_i64(Self::field(header, FmbIds::KEY_NUMBER)) else {
                continue;
            };
            let Some(children) = Self::field(Some(cat), FmbIds::SCHED_KEY_CHILDREN) else {
                continue;
            };

            if cat_num == 7 {
                for leaf in Self::items(Some(children)) {
                    if Self::field(Some(leaf), FmbIds::SCHED_KEY_HEADER).is_some() {
                        continue;
                    }
                    let name = Self::text(Self::field(Some(leaf), FmbIds::KEY_PAYLOAD));
                    let desc = Self::field(Some(leaf), FmbIds::KEY_NUMBER);
                    if let Some(sched) = Self::parse_fm_schedule_descriptor(
                        desc,
                        name,
                        category_name.clone(),
                        true,
                    ) {
                        custom.push(sched);
                    }
                }
            } else {
                for group in Self::items(Some(children)) {
                    let grp_header = Self::field(Some(group), FmbIds::SCHED_KEY_HEADER);
                    let group_name = Self::text(Self::field(grp_header, FmbIds::KEY_PAYLOAD));
                    let variants = Self::field(Some(group), FmbIds::SCHED_KEY_CHILDREN);
                    for leaf in Self::items(variants) {
                        let variant_label =
                            Self::text(Self::field(Some(leaf), FmbIds::KEY_PAYLOAD));
                        let desc = Self::field(Some(leaf), FmbIds::KEY_NUMBER);
                        let name = match (group_name.is_empty(), variant_label.is_empty()) {
                            (false, false) => format!("{group_name} ({variant_label})"),
                            (false, true) => group_name.clone(),
                            (true, false) => variant_label,
                            (true, true) => String::new(),
                        };
                        if let Some(sched) = Self::parse_fm_schedule_descriptor(
                            desc,
                            name,
                            category_name.clone(),
                            false,
                        ) {
                            builtin.push(sched);
                        }
                    }
                }
            }
        }

        custom.extend(builtin);
        Ok(custom)
    }

    fn ref_pairs_string(val: &Value) -> Option<String> {
        let pairs = val.get("pairs")?.as_array()?;
        let parts: Vec<String> = pairs
            .iter()
            .filter_map(|p| {
                let arr = p.as_array()?;
                if arr.len() < 2 {
                    return None;
                }
                let k = Self::num_i64(arr.first())?;
                let v = Self::num_i64(arr.get(1))?;
                Some(format!("{k}={v}"))
            })
            .collect();
        (!parts.is_empty()).then(|| parts.join(";"))
    }

    fn is_friendly_comp_name(name: &str) -> bool {
        let lower = name.to_lowercase();
        lower.contains("friendly") || lower.contains("amig") || lower.contains("amistoso")
    }

    /// Scan FM27 season months, current calendar date, and upcoming/season fixtures.
    pub fn read_season_fixtures(
        &mut self,
        c: BridgeContext,
    ) -> Result<BridgeSeasonScan, BridgeError> {
        self.validate_team_ctx(c)?;
        let gen_pairs = FmbIds::calendar_general_pairs(c);
        let train_pairs = FmbIds::calendar_training_pairs(c);

        let mut season_months = Vec::new();
        let mut first_editable_date: Option<String> = None;
        let mut first_week_start: Option<String> = None;
        let mut first_any_date: Option<String> = None;

        match self.read(&[
            ("CalendarReference", &gen_pairs, FmbIds::CAL_PROP_MONTHS),
            (
                "CalendarReference",
                &train_pairs,
                FmbIds::CAL_PROP_WEEKS_OVERVIEW,
            ),
        ]) {
            Ok(cal_res) => {
                if let Some(months_val) = cal_res.first().and_then(|v| v.as_ref()) {
                    for m in Self::items(Some(months_val)) {
                        let label = Self::text(Self::field(Some(m), FmbIds::KEY_PAYLOAD));
                        if !label.is_empty() {
                            season_months.push(label);
                        }
                    }
                }
                if let Some(weeks_val) = cal_res.get(1).and_then(|v| v.as_ref()) {
                    for w in Self::items(Some(weeks_val)) {
                        if first_week_start.is_none() {
                            let ws =
                                Self::text(Self::field(Some(w), FmbIds::CAL_WEEK_KEY_START_DATE));
                            if !ws.is_empty() {
                                first_week_start = Some(ws);
                            }
                        }
                        for &day_key in &FmbIds::CAL_WEEK_DAY_KEYS {
                            let Some(day_val) = Self::field(Some(w), day_key) else {
                                continue;
                            };
                            let Some(day) = Self::parse_calendar_day(day_val) else {
                                continue;
                            };
                            if !day.date.is_empty() {
                                if first_any_date.is_none() {
                                    first_any_date = Some(day.date.clone());
                                }
                                if first_editable_date.is_none()
                                    && day.slots.iter().any(|s| s.can_edit)
                                {
                                    first_editable_date = Some(day.date);
                                }
                            }
                        }
                    }
                }
            }
            Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
            Err(_) => {}
        }

        let current_date = first_editable_date
            .or(first_week_start)
            .or(first_any_date)
            .unwrap_or_default();

        let team_pairs = FmbIds::team_pairs(c.team);
        let mut raw_fixtures = Vec::new();
        match self.read_at(
            &[("TeamReference", &team_pairs, FmbIds::TEAM_FIXTURE_LIST)],
            Some("auto"),
        ) {
            Ok(res) => {
                if let Some(fx_list) = res.first().and_then(|v| v.as_ref()) {
                    for fx in Self::items(Some(fx_list)) {
                        let Some(pairs) = Self::ref_pairs_string(fx) else {
                            continue;
                        };
                        let home_team_id = Self::pair(Some(fx), FmbIds::FIXTURE_US);
                        let away_team_id = Self::pair(Some(fx), FmbIds::FIXTURE_OPP);
                        raw_fixtures.push((pairs, home_team_id, away_team_id));
                    }
                }
            }
            Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
            Err(_) => {}
        }

        let mut fixtures = Vec::new();
        if !raw_fixtures.is_empty() {
            let mut parsed_meta: Vec<(String, i64, i64, i64)> = Vec::new();
            let mut comp_ids: BTreeSet<i64> = BTreeSet::new();
            for chunk in raw_fixtures.chunks(40) {
                let mut reqs: Vec<(&str, &str, i64)> = Vec::with_capacity(chunk.len() * 2);
                for (pairs, _, _) in chunk {
                    reqs.push(("FixtureReference", pairs.as_str(), FmbIds::FIXTURE_PROP_DATE));
                    reqs.push(("FixtureReference", pairs.as_str(), FmbIds::FIXTURE_PROP_COMP));
                }
                let vals = self.read(&reqs)?;
                for (idx, &(_, home_team_id, away_team_id)) in chunk.iter().enumerate() {
                    let date_val = vals.get(idx * 2).and_then(|v| v.as_ref());
                    let comp_val = vals.get(idx * 2 + 1).and_then(|v| v.as_ref());
                    let date = Self::text(date_val);
                    if date.is_empty() {
                        continue;
                    }
                    let comp_id = Self::pair_opt(comp_val, FmbIds::KEY_PERSON_ID)
                        .or_else(|| Self::num_i64(comp_val))
                        .unwrap_or(0);
                    if comp_id > 0 {
                        comp_ids.insert(comp_id);
                    }
                    parsed_meta.push((date, comp_id, home_team_id, away_team_id));
                }
            }

            let mut comp_names: HashMap<i64, String> = HashMap::new();
            if !comp_ids.is_empty() {
                let unique_comps: Vec<i64> = comp_ids.into_iter().collect();
                let comp_pair_strs: Vec<String> =
                    unique_comps.iter().map(|&id| FmbIds::comp_pairs(id)).collect();
                let comp_reqs: Vec<(&str, &str, i64)> = comp_pair_strs
                    .iter()
                    .map(|ps| ("CompReference", ps.as_str(), FmbIds::PROP_NAME))
                    .collect();
                let comp_vals = self.read(&comp_reqs)?;
                for (&comp_id, val) in unique_comps.iter().zip(comp_vals.iter()) {
                    let name = Self::text(val.as_ref());
                    if !name.is_empty() {
                        comp_names.insert(comp_id, name);
                    }
                }
            }

            for (date, comp_id, home_team_id, away_team_id) in parsed_meta {
                let comp_name = comp_names.get(&comp_id).cloned().unwrap_or_default();
                let is_friendly = Self::is_friendly_comp_name(&comp_name);
                fixtures.push(BridgeSeasonFixture {
                    date,
                    comp_id,
                    comp_name,
                    is_friendly,
                    home_team_id,
                    away_team_id,
                });
            }
        } else {
            match self.read(&[("CalendarReference", &gen_pairs, FmbIds::CAL_PROP_DAYS)]) {
                Ok(res) => {
                    if let Some(raw_days) = res.first().and_then(|v| v.as_ref()) {
                        for d in Self::items(Some(raw_days)) {
                            let date = Self::text(Self::field(Some(d), FmbIds::CAL_KEY_DATE));
                            if date.is_empty() {
                                continue;
                            }
                            for s in Self::items(Self::field(Some(d), FmbIds::CAL_KEY_SLOTS)) {
                                let slot_kind = Self::num_i32(
                                    Self::field(Some(s), FmbIds::CAL_KEY_SLOT_KIND),
                                    -1,
                                );
                                let Some(opp_val) = Self::field(Some(s), FmbIds::CAL_KEY_SLOT_OPPONENT)
                                    .filter(|v| !v.is_null())
                                else {
                                    continue;
                                };
                                if slot_kind != FmbIds::CAL_GENERAL_KIND_FIRST_TEAM_MATCH {
                                    continue;
                                }
                                let away_team_id = Self::pair_opt(Some(opp_val), FmbIds::KEY_PERSON_ID)
                                    .or_else(|| Self::num_i64(Some(opp_val)))
                                    .unwrap_or(0);
                                let comp_name =
                                    Self::text(Self::field(Some(s), FmbIds::CAL_KEY_SESSION_NAME));
                                let is_friendly = Self::is_friendly_comp_name(&comp_name);
                                fixtures.push(BridgeSeasonFixture {
                                    date: date.clone(),
                                    comp_id: 0,
                                    comp_name,
                                    is_friendly,
                                    home_team_id: c.team,
                                    away_team_id,
                                });
                            }
                        }
                    }
                }
                Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
                Err(_) => {}
            }
        }

        let mut seen_fixtures: HashSet<(String, i64, i64)> = HashSet::new();
        fixtures.retain(|f| seen_fixtures.insert((f.date.clone(), f.home_team_id, f.away_team_id)));
        fixtures.sort_by(|a, b| {
            a.date
                .cmp(&b.date)
                .then(a.home_team_id.cmp(&b.home_team_id))
                .then(a.away_team_id.cmp(&b.away_team_id))
        });

        let span_days = match (
            fixtures
                .first()
                .and_then(|f| crate::planning::training::parse_ymd(&f.date)),
            fixtures
                .last()
                .and_then(|f| crate::planning::training::parse_ymd(&f.date)),
        ) {
            (Some((y1, m1, d1)), Some((y2, m2, d2))) => {
                crate::planning::training::ymd_to_days(y2, m2, d2)
                    - crate::planning::training::ymd_to_days(y1, m1, d1)
            }
            _ => 0,
        };
        let is_complete = fixtures.len() > 10 || span_days >= 90;

        Ok(BridgeSeasonScan {
            current_date,
            season_months,
            fixtures,
            is_complete,
        })
    }

    /// Read FM27 training weeks for any Mondays (`YYYY-MM-DD`) through the bindings tree (`TREE`,
    /// plugin >= 0.4.4), with no FM screen open. `None` marks a week FM did not resolve.
    pub fn read_training_weeks(
        &mut self,
        mondays: &[String],
        team: TrainingTeam,
    ) -> Result<Vec<Option<LiveTrainingWeek>>, BridgeError> {
        let team_path = match team {
            TrainingTeam::First => FmbIds::TREE_MAIN_TEAM,
            TrainingTeam::Youth => FmbIds::TREE_YOUTH_TEAM,
        };
        let mut out = Vec::with_capacity(mondays.len());
        for chunk in mondays.chunks(FmbIds::TREE_WEEKS_PER_CALL) {
            let nodes: Vec<Value> = chunk
                .iter()
                .map(|monday| {
                    json!({
                        "set": [
                            ["Human", FmbIds::TREE_MANAGER],
                            ["team", team_path],
                            ["Date", ["FM.GamePlugin.GameDate", monday]],
                            ["calendar", FmbIds::TREE_CALENDAR],
                        ],
                        "bind": FmbIds::TREE_WEEK_BINDS,
                        "read": FmbIds::TREE_WEEK_READS,
                    })
                })
                .collect();
            let spec = json!({ "wait": FmbIds::TREE_WAIT_MS, "nodes": nodes });
            let reply = match self.ok(&format!("TREE {spec}"), Self::READ_TIMEOUT_MS) {
                Err(BridgeError::Protocol(msg)) if msg.contains("unknown command") => {
                    return Err(BridgeError::State(
                        self.l(
                            "Este passo precisa do plugin 0.4.4+: reinstale o plugin em Definições › Integrações e reinicie o FM27.",
                            "This step needs plugin 0.4.4+: reinstall the plugin from Settings › Integrations and restart FM27.",
                        )
                        .to_string(),
                    ));
                }
                other => other?,
            };
            let parts: Vec<&str> = reply.split('\x1e').collect();
            for (i, monday) in chunk.iter().enumerate() {
                let node = parts
                    .get(i)
                    .and_then(|p| serde_json::from_str::<Value>(p).ok());
                out.push(node.and_then(|v| Self::parse_tree_week(monday, &v)));
            }
        }
        Ok(out)
    }

    /// Parse one `TREE` node reply (values in `FmbIds::TREE_WEEK_READS` order) for `monday`.
    /// A null week accessor means past the plannable horizon; `None` when FM resolved another week.
    fn parse_tree_week(monday: &str, node: &Value) -> Option<LiveTrainingWeek> {
        let v = |i: usize| node.get(i).filter(|x| !x.is_null());
        let mut week = BridgeTrainingWeek {
            monday: monday.to_string(),
            ..Default::default()
        };
        if v(0).is_none() {
            return Some(LiveTrainingWeek {
                week,
                control: None,
                calendar_pairs: None,
            });
        }
        if Self::text(v(1)) != monday {
            return None;
        }
        let control = v(5).filter(|c| c.get("entries").is_some()).cloned();
        week.in_horizon = true;
        week.editable = Self::bool_val(v(2)) == Some(true);
        week.schedule_id = Self::num_i64(v(3)).filter(|&id| id != 0);
        week.schedule_name = Self::text(v(4));
        week.human_controlled = control
            .as_ref()
            .and_then(|c| Self::bool_val(Self::field(Some(c), FmbIds::CAL_SCHED_KEY_MANAGER_CTRL)));
        let calendar_pairs = v(6)
            .and_then(|cal| cal.get("pairs"))
            .and_then(Value::as_array)
            .map(|pairs| {
                pairs
                    .iter()
                    .filter_map(|p| Some(format!("{}={}", p.get(0)?, p.get(1)?)))
                    .collect::<Vec<_>>()
                    .join(";")
            })
            .filter(|s| !s.is_empty());
        Some(LiveTrainingWeek {
            week,
            control,
            calendar_pairs,
        })
    }

    /// Apply native FM27 schedules to whole weeks, the way FM27AutoTraining does: skip weeks past the
    /// horizon, locked weeks and weeks already on the schedule, send with FM's live training-control record,
    /// read every week back, and resend the unconfirmed ones once.
    pub fn apply_native_weeks(
        &mut self,
        c: BridgeContext,
        team: TrainingTeam,
        items: &[(String, BridgeFmSchedule)],
        summary: &mut BridgeSeasonApplySummary,
        say: &mut impl FnMut(&str),
    ) -> Result<(), BridgeError> {
        self.validate_team_ctx(c)?;
        say(self.l("A ler semanas no FM27…", "Reading FM27 weeks…"));
        let mondays: Vec<String> = items.iter().map(|(m, _)| m.clone()).collect();
        let live = self.read_training_weeks(&mondays, team)?;
        let mut pending = self.weeks_to_apply(items, live, team, summary);
        for last_pass in [false, true] {
            if pending.is_empty() {
                break;
            }
            pending = self.send_and_verify(c, team, pending, last_pass, summary, say)?;
        }
        Ok(())
    }

    /// Count the weeks that need nothing (past the horizon, locked, already set, delegated) and
    /// return the rest with their live state. Youth weeks delegated to staff are still sent, with
    /// the manager-control record (FM applies the schedule and keeps the staff in charge).
    fn weeks_to_apply<'a>(
        &self,
        items: &'a [(String, BridgeFmSchedule)],
        live: Vec<Option<LiveTrainingWeek>>,
        team: TrainingTeam,
        summary: &mut BridgeSeasonApplySummary,
    ) -> Vec<PendingWeek<'a>> {
        let mut pending = Vec::new();
        for ((monday, sched), state) in items.iter().zip(live) {
            match state {
                None => {
                    summary.weeks_skipped += 1;
                    summary.errors.push(format!(
                        "{monday}: {}",
                        self.l("semana não lida no FM27", "FM27 did not resolve this week")
                    ));
                }
                Some(s) if !s.week.in_horizon => summary.weeks_skipped += 1,
                Some(s) if !s.week.editable => summary.weeks_locked += 1,
                Some(s) if s.week.has_schedule(sched) => summary.weeks_unchanged += 1,
                Some(mut s)
                    if team == TrainingTeam::Youth && s.week.human_controlled == Some(false) =>
                {
                    s.control = None;
                    pending.push((monday.as_str(), sched, s));
                }
                Some(s) if s.week.human_controlled == Some(false) => {
                    summary.weeks_skipped += 1;
                    summary.errors.push(format!(
                        "{monday}: {}",
                        self.l(
                            "treino delegado na equipa técnica",
                            "training is delegated to staff"
                        )
                    ));
                }
                Some(s) => pending.push((monday.as_str(), sched, s)),
            }
        }
        pending
    }

    /// Send every pending week, read them all back, and return the ones FM did not confirm
    /// (on the last pass those are reported as `expected "X", found "Y"` instead).
    fn send_and_verify<'a>(
        &mut self,
        c: BridgeContext,
        team: TrainingTeam,
        pending: Vec<PendingWeek<'a>>,
        last_pass: bool,
        summary: &mut BridgeSeasonApplySummary,
        say: &mut impl FnMut(&str),
    ) -> Result<Vec<PendingWeek<'a>>, BridgeError> {
        let total = pending.len();
        let mut sent = Vec::with_capacity(total);
        for (i, (monday, sched, state)) in pending.into_iter().enumerate() {
            say(&format!("{}/{total} · {monday} -> {}", i + 1, sched.name));
            match self.send_week_schedule(c, team, monday, sched, &state) {
                Ok(()) => sent.push((monday, sched, state)),
                Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
                Err(e) => summary.errors.push(format!("{monday}: {e}")),
            }
        }

        say(self.l("A verificar semanas…", "Verifying weeks…"));
        self.transport.sleep_ms(250);
        let sent_mondays: Vec<String> = sent.iter().map(|(m, _, _)| m.to_string()).collect();
        let recheck = self.read_training_weeks(&sent_mondays, team)?;
        let mut unconfirmed = Vec::new();
        for ((monday, sched, state), after) in sent.into_iter().zip(recheck) {
            match after {
                Some(a) if a.week.has_schedule(sched) => summary.weeks_applied += 1,
                after if last_pass => {
                    let found = after.map(|a| a.week.schedule_name).unwrap_or_default();
                    summary
                        .errors
                        .push(self.unconfirmed_week_error(monday, sched, &found));
                }
                after => {
                    let mut retry = after
                        .filter(|a| a.calendar_pairs.is_some())
                        .unwrap_or(state);
                    if team == TrainingTeam::Youth {
                        retry.control = None;
                    }
                    unconfirmed.push((monday, sched, retry));
                }
            }
        }
        Ok(unconfirmed)
    }

    fn unconfirmed_week_error(
        &self,
        monday: &str,
        sched: &BridgeFmSchedule,
        found: &str,
    ) -> String {
        let found = if found.is_empty() { "-" } else { found };
        format!(
            "{monday}: {} \"{}\", {} \"{found}\"",
            self.l("esperado", "expected"),
            sched.name,
            self.l("encontrado", "found"),
        )
    }

    /// Send `CAL_EV_CONFIRM_SCHEDULE` for one week to the calendar the tree resolved, with FM's own
    /// training-control record; if the plugin cannot rebuild that record, resend with the recorded default.
    fn send_week_schedule(
        &mut self,
        c: BridgeContext,
        team: TrainingTeam,
        monday: &str,
        sched: &BridgeFmSchedule,
        state: &LiveTrainingWeek,
    ) -> Result<(), BridgeError> {
        // The context calendar is the first team's: never a fallback for another team.
        let pairs = match (&state.calendar_pairs, team) {
            (Some(pairs), _) => pairs.clone(),
            (None, TrainingTeam::First) => FmbIds::calendar_training_pairs(c),
            (None, TrainingTeam::Youth) => {
                return Err(BridgeError::State(
                    self.l(
                        "calendário da equipa de juniores não resolvido no FM27",
                        "FM27 did not resolve the youth team calendar",
                    )
                    .to_string(),
                ));
            }
        };
        let rec = calendar_week_schedule_record(monday, sched, state.control.as_ref());
        match self.send(
            FmbIds::CAL_EV_CONFIRM_SCHEDULE,
            "CalendarReference",
            &pairs,
            &rec,
        ) {
            Err(BridgeError::Protocol(_)) if state.control.is_some() => {
                let rec = calendar_week_schedule_record(monday, sched, None);
                self.send(
                    FmbIds::CAL_EV_CONFIRM_SCHEDULE,
                    "CalendarReference",
                    &pairs,
                    &rec,
                )?;
            }
            res => {
                res?;
            }
        }
        self.transport.sleep_ms(40);
        Ok(())
    }

    /// Apply a season-long weekly schedule plan: native FM schedules go week by week through
    /// `apply_native_weeks` (any week FM can plan), grid templates through per-slot edits on the
    /// readable FM calendar window only.
    pub fn apply_season_schedules(
        &mut self,
        team: TrainingTeam,
        weeks: &[SeasonWeekPlan],
        templates: &[TrainingScheduleTemplate],
        mut say: impl FnMut(&str),
    ) -> Result<BridgeSeasonApplySummary, BridgeError> {
        let c = self.context()?;
        self.validate_team_ctx(c)?;
        let mut summary = BridgeSeasonApplySummary {
            weeks_planned: weeks.len(),
            ..Default::default()
        };

        let mut native: Vec<(String, BridgeFmSchedule)> = Vec::new();
        let mut grids: Vec<(&SeasonWeekPlan, [[i32; 3]; 7])> = Vec::new();
        for wk in weeks {
            match templates.iter().find(|t| t.id == wk.template_id) {
                None => {
                    summary.weeks_skipped += 1;
                    summary.errors.push(format!(
                        "{}: template '{}' not found",
                        wk.week_start, wk.template_id
                    ));
                }
                Some(tpl) => match (&tpl.fm_schedule, tpl.grid) {
                    (Some(sched), _) => native.push((wk.week_start.clone(), sched.clone())),
                    (None, Some(grid)) => grids.push((wk, grid)),
                    (None, None) => summary.weeks_skipped += 1,
                },
            }
        }

        if !native.is_empty() {
            self.apply_native_weeks(c, team, &native, &mut summary, &mut say)?;
        }
        if team == TrainingTeam::Youth {
            summary.weeks_skipped += grids.len();
            summary.errors.extend(grids.iter().map(|(wk, _)| {
                format!(
                    "{}: {}",
                    wk.week_start,
                    self.l(
                        "grelhas 7×3 só se aplicam à equipa principal",
                        "7×3 grids only apply to the first team"
                    )
                )
            }));
        } else if !grids.is_empty() {
            self.apply_grid_weeks(c, &grids, &mut summary, &mut say)?;
        }
        Ok(summary)
    }

    /// Per-slot grid edits for weeks inside the calendar window FM currently exposes; weeks outside it
    /// are skipped. Each dropped edit is reported as `date #slot: expected X, observed Y`.
    fn apply_grid_weeks(
        &mut self,
        c: BridgeContext,
        grids: &[(&SeasonWeekPlan, [[i32; 3]; 7])],
        summary: &mut BridgeSeasonApplySummary,
        say: &mut impl FnMut(&str),
    ) -> Result<(), BridgeError> {
        let live_calendar = self.read_training_calendar(c).ok();
        let total = grids.len();
        for (idx, (wk, grid)) in grids.iter().enumerate() {
            say(&format!(
                "{}/{total} · {} -> {}",
                idx + 1,
                wk.week_start,
                wk.template_name
            ));
            let week_days: Vec<BridgeCalendarDay> = live_calendar
                .iter()
                .flatten()
                .filter(|d| {
                    d.date.as_str() >= wk.week_start.as_str()
                        && d.date.as_str() <= wk.week_end.as_str()
                })
                .cloned()
                .collect();
            let has_editable = week_days
                .iter()
                .any(|d| !d.is_match_day && d.slots.iter().any(|s| s.can_edit));
            if !has_editable {
                summary.weeks_skipped += 1;
                continue;
            }
            let edits = crate::planning::training::build_calendar_grid_edits(&week_days, grid);
            if edits.is_empty() {
                summary.weeks_unchanged += 1;
                continue;
            }
            match self.apply_calendar_edits(&edits, |_| {}) {
                Ok(res) => {
                    summary.slot_edits_applied += res.applied;
                    if res.failed == 0 {
                        summary.weeks_applied += 1;
                    } else {
                        summary.errors.push(format!(
                            "{}: {} slot edit(s) failed ({})",
                            wk.week_start,
                            res.failed,
                            res.notes.join("; ")
                        ));
                    }
                }
                Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
                Err(e) => summary.errors.push(format!("{}: {e}", wk.week_start)),
            }
        }
        Ok(())
    }

    /// Read visible `.fmf` training schedule entries from FM27's open Load dialog (`READAT auto`).
    ///
    /// Skips directory entries (`542196834 = True`) and entries without a usable name.
    /// Returns `BridgeError::State` when no `.fmf` files are visible (e.g. Load popup is closed).
    pub fn read_fmf_schedule_files(&mut self) -> Result<Vec<(String, Value)>, BridgeError> {
        let res = self.read_at(
            &[(
                "ApplicationReference",
                FmbIds::APP_PAIRS,
                FmbIds::APP_PROP_FILE_LIST,
            )],
            Some("auto"),
        )?;
        let raw = res.first().and_then(|v| v.as_ref());

        let mut files = Vec::new();
        for entry in Self::items(raw) {
            if Self::bool_val(Self::field(Some(entry), FmbIds::FILE_ENTRY_KEY_IS_DIR))
                == Some(true)
            {
                continue;
            }
            let name = [
                FmbIds::FILE_ENTRY_KEY_NAME,
                FmbIds::FILE_ENTRY_KEY_DESC,
                FmbIds::FILE_ENTRY_KEY_LONG_NAME,
            ]
            .into_iter()
            .map(|key| Self::text(Self::field(Some(entry), key)))
            .find(|s| !s.is_empty())
            .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            files.push((name, entry.clone()));
        }

        if files.is_empty() {
            return Err(BridgeError::State(
                self.l(
                    "Nenhum ficheiro .fmf visível no diálogo de carga do FM27. Abra Treino › Horários › Personalizado › Carregar no FM27 e deixe a janela aberta.",
                    "No .fmf files visible in FM27's Load dialog. Open Training › Schedules › Custom › Load in FM27 and leave the popup open.",
                )
                .to_string(),
            ));
        }

        Ok(files)
    }

    /// Batch-import `.fmf` custom training schedules from FM27's open Load dialog, or fall back to
    /// synthesizing entries from `disk_files` (`(stem_name, folder_with_slash, data1_ms)`) when the
    /// Load dialog isn't open.
    ///
    /// Requires plugin `0.4.3+`, reads existing custom schedules first to skip duplicates
    /// case-insensitively, and optionally filters by case-insensitive substring (`filter_names`).
    /// When `disk_files` fallback is used, primes FM27's custom schedule loader and verifies on
    /// read-back after the first import that FM27's custom schedule count actually increased.
    pub fn batch_import_fmf_schedules_with_fallback(
        &mut self,
        disk_files: &[(String, String, i64)],
        filter_names: Option<&[String]>,
        mut say: impl FnMut(&str),
    ) -> Result<BridgeFmfImportSummary, BridgeError> {
        let st = self.status(true);
        if !st.ok {
            return Err(BridgeError::Transport(st.err.unwrap_or_else(|| {
                self.l(
                    "Não foi possível ligar ao Tactical Bible Bridge.",
                    "Could not connect to Tactical Bible Bridge.",
                )
                .to_string()
            })));
        }
        if !version_at_least(&st.version, 0, 4, 3) {
            return Err(BridgeError::State(
                self.l(
                    "Importar horários .fmf precisa do Tactical Bible Bridge 0.4.3 ou mais recente (atualize em Definições › Integrações e reinicie o FM27).",
                    "Importing .fmf schedules needs Tactical Bible Bridge 0.4.3 or newer (update via Settings › Integrations and restart FM27).",
                )
                .to_string(),
            ));
        }

        let c = self.context()?;
        self.validate_team_ctx(c)?;
        let existing_schedules = self.read_fm_schedules(c)?;
        let before_custom_count = existing_schedules.iter().filter(|s| s.is_custom).count();
        let existing_custom: HashSet<String> = existing_schedules
            .iter()
            .filter(|s| s.is_custom)
            .map(|s| s.name.trim().to_lowercase())
            .collect();

        let (files, used_disk_fallback) = match self.read_fmf_schedule_files() {
            Ok(live_entries) => (live_entries, false),
            Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
            Err(live_err) => {
                if !disk_files.is_empty() {
                    let entries = disk_files
                        .iter()
                        .map(|(name, folder, data1_ms)| {
                            (name.clone(), synthesize_fmf_file_entry(folder, name, *data1_ms))
                        })
                        .collect();
                    (entries, true)
                } else {
                    return Err(live_err);
                }
            }
        };

        let needles: Vec<String> = filter_names
            .unwrap_or(&[])
            .iter()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        let matched: Vec<(String, Value)> = if needles.is_empty() {
            files
        } else {
            files
                .into_iter()
                .filter(|(name, _)| {
                    let lower = name.to_lowercase();
                    needles.iter().any(|n| lower.contains(n))
                })
                .collect()
        };

        let mut summary = BridgeFmfImportSummary {
            found_files: matched.len(),
            ..Default::default()
        };
        let total = matched.len();
        let mut disk_verified = false;
        let custom_pairs = FmbIds::custom_schedule_pairs(c);
        let null_ref = json!(["SI.Bindable.NullReference", "SI.Bindable.NullReference"]);
        let open_load_rec = dyn_ref(vec![
            dyn_num(FmbIds::SCHED_KEY_TYPE, FmbIds::SCHED_LOAD_MENU_TYPE),
            dyn_num(FmbIds::KEY_NUMBER, FmbIds::SCHED_LOAD_MENU_ACTION),
        ]);

        for (idx, (name, entry)) in matched.into_iter().enumerate() {
            if existing_custom.contains(&name.trim().to_lowercase()) {
                summary.skipped_existing += 1;
                say(&format!(
                    "{}/{} · {} ({})",
                    idx + 1,
                    total,
                    name,
                    self.l("já existe", "already loaded")
                ));
                continue;
            }

            if used_disk_fallback && !disk_verified {
                self.send(
                    FmbIds::SCHED_EV_BEGIN_CUSTOM,
                    "CustomTrainingScheduleReference",
                    &custom_pairs,
                    &null_ref,
                )?;
                self.transport.sleep_ms(120);
                self.send(
                    FmbIds::CAL_EV_CONFIRM_SCHEDULE,
                    "CustomTrainingScheduleReference",
                    &custom_pairs,
                    &open_load_rec,
                )?;
                self.transport.sleep_ms(120);
            }

            say(&format!("{}/{} · {}", idx + 1, total, name));
            let payload = load_addon_schedule_record(c.team, &entry);
            match self.send(
                FmbIds::APP_EV_LOAD_ADDON,
                "ApplicationReference",
                FmbIds::APP_PAIRS,
                &payload,
            ) {
                Ok(_) => {
                    if used_disk_fallback && !disk_verified {
                        self.transport.sleep_ms(300);
                        let after_first = self
                            .read_fm_schedules(c)?
                            .iter()
                            .filter(|s| s.is_custom)
                            .count();
                        if after_first <= before_custom_count {
                            return Err(BridgeError::State(
                                match self.lang {
                                    Lang::Pt => format!(
                                        "Encontrados {total} ficheiros .fmf em schedules/, mas o carregador do FM27 não está ativo. Abra Treino › Horários › Personalizado › Carregar no FM27, deixe a janela aberta e volte a clicar em Importar .fmf."
                                    ),
                                    Lang::En => format!(
                                        "Found {total} .fmf file(s) in schedules/, but FM27's add-on loader isn't active yet. Open Training › Schedules › Custom › Load in FM27, leave the popup open, and click Import All .fmf again."
                                    ),
                                },
                            ));
                        }
                        disk_verified = true;
                    }
                    summary.imported += 1;
                    summary.imported_names.push(name);
                }
                Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
                Err(e) => {
                    summary.failed += 1;
                    summary.errors.push(format!("{name}: {e}"));
                }
            }
            self.transport.sleep_ms(150);
        }

        if summary.imported > 0 {
            self.transport.sleep_ms(350);
        }

        Ok(summary)
    }

    /// Batch-import visible `.fmf` custom training schedules from FM27's open Load dialog.
    ///
    /// Requires plugin `0.4.3+`, reads existing custom schedules first to skip duplicates
    /// case-insensitively, optionally filters by case-insensitive substring (`filter_names`),
    /// and dispatches `EventLoadAddOn` (`1330932841`) with `150 ms` spacing between imports.
    pub fn batch_import_fmf_schedules(
        &mut self,
        filter_names: Option<&[String]>,
        say: impl FnMut(&str),
    ) -> Result<BridgeFmfImportSummary, BridgeError> {
        self.batch_import_fmf_schedules_with_fallback(&[], filter_names, say)
    }
}

// ============================================================================
// Pure Protocol & Helper Functions (record builders are `pub`: shared with the `fmb` CLI)
// ============================================================================

pub fn dyn_entry(key: i64, ty: &str, val: Value) -> Value {
    json!([key, ty, val])
}

pub fn dyn_num(key: i64, val: impl ToString) -> Value {
    json!([key, "SI.Core.DynamicNumber", val.to_string()])
}

pub fn dyn_bool(key: i64, val: bool) -> Value {
    json!([key, "System.Boolean", if val { "True" } else { "False" }])
}

pub fn dyn_str(key: i64, val: &str) -> Value {
    json!([key, "System.String", val])
}

pub fn dyn_ref(entries: Vec<Value>) -> Value {
    json!({
        "type": "SI.Bindable.DynamicReference",
        "entries": entries,
    })
}

pub fn core_record(entries: Vec<Value>) -> Value {
    json!({
        "type": "SI.Core.Record",
        "entries": entries,
    })
}

/// FM `person_id`s of a mentoring group's members, deduplicated in member order.
fn mentoring_group_pids(
    group: &MentoringGroupRec,
    squad: &[Player],
    uid_map: &HashMap<String, i64>,
) -> Vec<i64> {
    let mut seen = HashSet::new();
    let mut pids = Vec::new();
    for m in &group.members {
        let raw = m.player_id.trim();
        let from_squad = squad
            .iter()
            .find(|p| p.id == raw)
            .and_then(|p| {
                p.meta
                    .uid
                    .as_deref()
                    .or(p.uniq.as_deref())
                    .or(p.uid.as_deref())
            })
            .and_then(|u| uid_map.get(u.trim()).copied());
        let pid = from_squad
            .or_else(|| uid_map.get(raw).copied())
            .or_else(|| raw.strip_prefix('u').and_then(|u| uid_map.get(u).copied()))
            .or_else(|| raw.strip_prefix("fm").and_then(|s| s.parse::<i64>().ok()))
            .filter(|&id| id > 0);
        if let Some(id) = pid {
            if seen.insert(id) {
                pids.push(id);
            }
        }
    }
    pids
}

fn person_ref(person_id: i64) -> Value {
    json!({
        "type": FmbIds::REF_PERSON,
        "pairs": [
            [FmbIds::PAIR_TYPE_KEY, FmbIds::PAIR_TYPE_PERSON_OR_TEAM],
            [FmbIds::PAIR_SESSION_KEY, FmbIds::PAIR_SESSION_DEFAULT],
            [FmbIds::KEY_PERSON_ID, person_id],
        ]
    })
}

fn team_ref(team_id: i64) -> Value {
    json!({
        "type": FmbIds::REF_TEAM,
        "pairs": [
            [FmbIds::PAIR_TYPE_KEY, FmbIds::PAIR_TYPE_PERSON_OR_TEAM],
            [FmbIds::PAIR_SESSION_KEY, FmbIds::PAIR_SESSION_DEFAULT],
            [FmbIds::KEY_PERSON_ID, team_id],
        ]
    })
}

/// Synthesize a `1936487524` `SI.Bindable.DynamicReference` `.fmf` file entry matching FM27's
/// Load dialog schema for disk-scan fallback imports.
pub fn synthesize_fmf_file_entry(folder_with_slash: &str, name: &str, data1_ms: i64) -> Value {
    dyn_ref(vec![
        dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
        dyn_entry(
            FmbIds::FILE_ENTRY_KEY_DATE,
            "SI.Core.DateTime",
            Value::String(data1_ms.to_string()),
        ),
        dyn_str(FmbIds::FILE_ENTRY_KEY_DESC, name),
        dyn_entry(
            FmbIds::FILE_ENTRY_KEY_SMALL_MSG,
            "SI.Core.SmallMessage",
            Value::String("b64:".to_string()),
        ),
        dyn_str(FmbIds::FILE_ENTRY_KEY_LONG_NAME, name),
        dyn_str(FmbIds::FILE_ENTRY_KEY_EXT, ""),
        dyn_str(FmbIds::FILE_ENTRY_KEY_FOLDER, folder_with_slash),
        dyn_num(FmbIds::FILE_ENTRY_KEY_EXTRA1, 0),
        dyn_num(FmbIds::FILE_ENTRY_KEY_EXTRA2, 0),
        dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, name),
    ])
}

/// Build the `EventLoadAddOn` (`1330932841`) payload for importing one `.fmf` file entry
/// into FM27's Custom Training Schedules.
pub fn load_addon_schedule_record(team_id: i64, file_entry: &Value) -> Value {
    dyn_ref(vec![
        dyn_num(FmbIds::ADDON_KEY_TYPE, FmbIds::ADDON_TYPE_TRAINING_SCHEDULE),
        dyn_entry(FmbIds::ADDON_KEY_TEAM, FmbIds::REF_TEAM, team_ref(team_id)),
        dyn_str(FmbIds::ADDON_KEY_FILTER, ""),
        dyn_num(FmbIds::KEY_SEL, 0),
        dyn_num(FmbIds::ADDON_KEY_FLAG0, 0),
        dyn_num(FmbIds::ADDON_KEY_NEG1_A, -1),
        dyn_num(FmbIds::ADDON_KEY_NEG1_B, -1),
        dyn_entry(FmbIds::KEY_PERSON, "null", Value::Null),
        dyn_entry(
            FmbIds::ADDON_KEY_SELECTED,
            "SI.Bindable.DynamicReference",
            file_entry.clone(),
        ),
    ])
}

fn set_record_entry(rec: &mut Value, key: i64, ty: &str, val: Value) {
    if let Some(entries) = rec.get_mut("entries").and_then(Value::as_array_mut) {
        for item in entries.iter_mut() {
            if let Some(arr) = item.as_array_mut() {
                if arr.first().and_then(Value::as_i64) == Some(key) && arr.len() >= 3 {
                    arr[1] = Value::String(ty.to_string());
                    arr[2] = val;
                    return;
                }
            }
        }
        entries.push(dyn_entry(key, ty, val));
    }
}

/// A week still to apply: Monday, schedule, and the week's last live state.
type PendingWeek<'a> = (&'a str, &'a BridgeFmSchedule, LiveTrainingWeek);

/// A training week read through the bindings tree, with what applying a schedule to it needs.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveTrainingWeek {
    pub week: BridgeTrainingWeek,
    /// FM's `GeneralTrainingHumanControlled` record, sent back as the apply payload's control.
    pub control: Option<Value>,
    /// Pairs of the `CalendarReference` the week belongs to.
    pub calendar_pairs: Option<String>,
}

fn calendar_slot_record(date: &str, slot_idx: i32, session_id: i32) -> Value {
    dyn_ref(vec![
        dyn_entry(
            FmbIds::CAL_KEY_DATE,
            "FM.GamePlugin.GameDate",
            Value::String(date.to_string()),
        ),
        dyn_num(FmbIds::CAL_KEY_SLOT_IDX, slot_idx),
        dyn_num(FmbIds::CAL_KEY_SESSION_ID, session_id),
    ])
}

/// Build the `CAL_EV_CONFIRM_SCHEDULE` payload for applying a built-in or custom FM27 schedule
/// to the week starting on `week_monday` (`YYYY-MM-DD`). `control` is FM's live
/// `GeneralTrainingHumanControlled` record; `None` sends the recorded manager-controlled default.
pub fn calendar_week_schedule_record(
    week_monday: &str,
    sched: &BridgeFmSchedule,
    control: Option<&Value>,
) -> Value {
    let control = control.cloned().unwrap_or_else(|| {
        dyn_ref(vec![
            dyn_bool(FmbIds::CAL_SCHED_KEY_MANAGER_CTRL, true),
            dyn_entry(
                FmbIds::CAL_SCHED_KEY_STAFF_REF,
                "SI.Bindable.DynamicReference",
                dyn_ref(vec![dyn_num(
                    FmbIds::KEY_PERSON_ID,
                    FmbIds::CAL_SCHED_NO_STAFF_ID,
                )]),
            ),
        ])
    });
    let control_type = control
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("SI.Bindable.DynamicReference")
        .to_string();
    dyn_ref(vec![
        dyn_entry(
            FmbIds::CAL_KEY_DATE,
            "FM.GamePlugin.GameDate",
            Value::String(week_monday.to_string()),
        ),
        dyn_entry(FmbIds::CAL_SCHED_KEY_CONTROL, &control_type, control),
        dyn_entry(FmbIds::CAL_SCHED_KEY_NULL_SLOT, "null", Value::Null),
        dyn_entry(
            FmbIds::CAL_SCHED_KEY_DESCRIPTOR,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![
                dyn_num(FmbIds::SCHED_KEY_TYPE, 0),
                dyn_bool(FmbIds::SCHED_KEY_IS_CUSTOM, sched.is_custom),
                dyn_num(FmbIds::SCHED_KEY_BUILTIN_CAT, sched.builtin_cat_id),
                dyn_num(FmbIds::SCHED_KEY_MATCH_COUNT, sched.match_variant),
                dyn_num(FmbIds::SCHED_KEY_SUB_VARIANT, sched.sub_variant),
                dyn_num(FmbIds::SCHED_KEY_UID, sched.uid),
                dyn_entry(FmbIds::SCHED_KEY_DESC, "null", Value::Null),
            ]),
        ),
    ])
}

/// Group `YYYY-MM-DD` dates by their ISO Monday epoch day so multi-week edits commit cleanly per week.
fn week_key_from_date(date: &str) -> Option<i64> {
    let mut parts = date.trim().split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || parts.next().is_some() {
        return None;
    }
    let y_adj = y - if m <= 2 { 1 } else { 0 };
    let era = y_adj.div_euclid(400);
    let yoe = y_adj.rem_euclid(400);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    // 1970-01-01 (days == 0) was Thursday (Monday-offset = 3).
    let monday_offset = (days + 3).rem_euclid(7);
    Some(days - monday_offset)
}

pub fn move_record(slot: i32, from: u64, to: u64, in_possession: bool) -> Value {
    core_record(vec![
        dyn_entry(
            FmbIds::TACTIC_MOVE_FROM,
            "SI.Core.Record",
            core_record(vec![
                dyn_num(FmbIds::TACTIC_MOVE_FROM, from),
                dyn_bool(FmbIds::TACTIC_MOVE_IP, in_possession),
                dyn_num(FmbIds::TACTIC_MOVE_SLOT, slot),
            ]),
        ),
        dyn_entry(
            FmbIds::TACTIC_MOVE_TO,
            "SI.Core.Record",
            core_record(vec![
                dyn_num(FmbIds::TACTIC_MOVE_TO, to),
                dyn_bool(FmbIds::TACTIC_MOVE_IP, in_possession),
            ]),
        ),
    ])
}

pub fn set_role_record(slot: i32, bits: u64, name: &str, in_possession: bool) -> Value {
    core_record(vec![
        dyn_num(FmbIds::TACTIC_SLOT_IDX, slot),
        dyn_entry(
            FmbIds::TACTIC_ROLE_REC,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![
                dyn_num(FmbIds::KEY_NUMBER, 1),
                dyn_entry(
                    FmbIds::KEY_PAYLOAD,
                    "SI.Bindable.DynamicReference",
                    dyn_ref(vec![
                        dyn_num(FmbIds::TACTIC_ROLE_REC, bits),
                        dyn_entry(
                            FmbIds::TACTIC_ROLE_RATING_REC,
                            "SI.Bindable.DynamicReference",
                            dyn_ref(vec![
                                dyn_num(FmbIds::TACTIC_ROLE_RATING_CUR, 14),
                                dyn_num(FmbIds::TACTIC_ROLE_RATING_MAX, 14),
                                dyn_bool(FmbIds::TACTIC_ROLE_RATING_FLAG, false),
                            ]),
                        ),
                        dyn_bool(FmbIds::TACTIC_ROLE_LOCK_FLAG, false),
                        dyn_str(FmbIds::TACTIC_ROLE_NAME, name),
                    ]),
                ),
            ]),
        ),
        dyn_bool(FmbIds::TACTIC_ROLE_IP, in_possession),
    ])
}

fn pi_revert_record(slot: i32, in_possession: bool) -> Value {
    core_record(vec![
        dyn_num(FmbIds::TACTIC_SLOT_IDX, slot),
        dyn_bool(FmbIds::TACTIC_ROLE_IP, in_possession),
        dyn_entry(
            FmbIds::TACTIC_PI_REVERT_REC,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![
                dyn_num(FmbIds::KEY_NUMBER, 0),
                dyn_str(FmbIds::KEY_PAYLOAD, "Revert to Role"),
            ]),
        ),
    ])
}

pub fn pi_press_record(slot: i32, cat: i64, in_possession: bool) -> Value {
    dyn_ref(vec![
        dyn_num(FmbIds::TACTIC_SLOT_IDX, slot),
        dyn_num(FmbIds::TACTIC_PI_CAT, cat),
        dyn_bool(FmbIds::TACTIC_ROLE_IP, in_possession),
    ])
}

fn split_central_side(code: &str) -> (&str, u64) {
    for prefix in ["DC", "DM", "MC", "AMC", "ST"] {
        if let Some(rest) = code.strip_prefix(prefix) {
            if rest == "L" {
                return (prefix, FmbIds::TACTIC_LEFT);
            }
            if rest == "R" {
                return (prefix, FmbIds::TACTIC_RIGHT);
            }
        }
    }
    (code, 0)
}

fn slot_base_code(code: &str) -> &str {
    split_central_side(code).0
}

fn slot_lateral_order(code: &str) -> u8 {
    match split_central_side(code).1 {
        FmbIds::TACTIC_LEFT => 0,
        0 => 1,
        _ => 2,
    }
}

fn normalize_sp_role_key(key: &str) -> &str {
    if let Some(rest) = key.strip_prefix("back") {
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit() {
            return "back";
        }
    }
    if let Some(rest) = key.strip_prefix('m') {
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit() {
            return "m";
        }
    }
    key
}

fn version_at_least(version: &str, min_major: u32, min_minor: u32, min_patch: u32) -> bool {
    let mut parts = version.trim().split('.').map(|s| s.parse::<u32>().unwrap_or(0));
    let maj = parts.next().unwrap_or(0);
    let min = parts.next().unwrap_or(0);
    let pat = parts.next().unwrap_or(0);
    (maj, min, pat) >= (min_major, min_minor, min_patch)
}

fn value_to_id_string(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        other => Some(other.to_string()),
    }
}

fn sp_corner_score(p: &Player) -> f32 {
    let a = |attr: Attr| p.attr(attr).unwrap_or(8.0);
    (a(Attr::Cor) * 1.6 + a(Attr::Cro) + a(Attr::Tec) * 0.5) / 3.1
}

fn sp_fk_direct_score(p: &Player) -> f32 {
    let a = |attr: Attr| p.attr(attr).unwrap_or(8.0);
    (a(Attr::Fre) * 1.7 + a(Attr::Tec) + a(Attr::Lon) * 0.6 + a(Attr::Cmp) * 0.3) / 3.6
}

const NAME_PARTICLES: &[&str] = &[
    "de", "da", "das", "do", "dos", "di", "del", "della", "van", "von", "der", "den", "ten", "ter",
    "le", "la", "du", "mac", "al", "el", "bin", "st.",
];

fn is_name_suffix(word: &str) -> bool {
    matches!(
        word.to_lowercase().as_str(),
        "junior" | "júnior" | "jr" | "jr." | "filho" | "neto" | "sobrinho" | "ii" | "iii"
    )
}

fn short_name(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    if words.is_empty() {
        return "—".to_string();
    }
    if words.len() == 1 {
        return words[0].to_string();
    }
    let mut i = words.len() - 1;
    if i > 1 && is_name_suffix(words[i]) {
        i -= 1;
    }
    while i > 0 && NAME_PARTICLES.contains(&words[i - 1].to_lowercase().as_str()) {
        i -= 1;
    }
    words[i..].join(" ")
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{
        CornerTaker, Mentality, SetPieceRole, XiMember,
    };
    use std::collections::VecDeque;

    type MockHandler = Box<dyn FnMut(&str, u64) -> Result<String, BridgeError>>;

    struct MockTransport {
        handler: MockHandler,
        sent: Vec<String>,
    }

    impl MockTransport {
        fn new<F>(f: F) -> Self
        where
            F: FnMut(&str, u64) -> Result<String, BridgeError> + 'static,
        {
            Self {
                handler: Box::new(f),
                sent: Vec::new(),
            }
        }

        fn from_replies(replies: Vec<&str>) -> Self {
            let mut q: VecDeque<String> = replies.into_iter().map(String::from).collect();
            Self::new(move |cmd, _| {
                q.pop_front()
                    .ok_or_else(|| BridgeError::Transport(format!("unexpected cmd: {cmd}")))
            })
        }
    }

    impl BridgeTransport for MockTransport {
        fn call(&mut self, cmd: &str, timeout_ms: u64) -> Result<String, BridgeError> {
            self.sent.push(cmd.to_string());
            (self.handler)(cmd, timeout_ms)
        }

        fn sleep_ms(&self, _ms: u64) {}
    }

    fn make_player(id: &str, uid: &str, name: &str, foot: Foot, attrs: &[(Attr, f32)]) -> Player {
        let mut a = BTreeMap::new();
        for &(k, v) in attrs {
            a.insert(k, v);
        }
        Player {
            id: id.to_string(),
            name: name.to_string(),
            foot: Some(foot),
            a,
            meta: PlayerMeta {
                uid: Some(uid.to_string()),
                foot: Some(foot.en_label().to_string()),
                ..PlayerMeta::default()
            },
            ..Player::default()
        }
    }

    fn slot_rec(slot: i32, ip_pos: u64, oop_pos: u64, person: i64) -> Value {
        json!([
            "SI.Bindable.DynamicReference",
            {
                "type": "SI.Bindable.DynamicReference",
                "entries": [
                    [FmbIds::KEY_SLOT, "SI.Core.DynamicNumber", slot.to_string()],
                    [FmbIds::TACTIC_IP_POS, "SI.Core.DynamicNumber", ip_pos.to_string()],
                    [FmbIds::TACTIC_OOP_POS, "SI.Core.DynamicNumber", oop_pos.to_string()],
                    [FmbIds::KEY_PERSON, "FM.UI.PersonReference", person_ref(person)],
                ]
            }
        ])
    }

    fn role_rec(slot: i32, key: i64, bits: u64) -> Value {
        json!([
            "SI.Bindable.DynamicReference",
            {
                "type": "SI.Bindable.DynamicReference",
                "entries": [
                    [FmbIds::TACTIC_SLOT_IDX, "SI.Core.DynamicNumber", slot.to_string()],
                    [key, "SI.Core.DynamicNumber", bits.to_string()],
                ]
            }
        ])
    }

    fn sample_tactic_slots(ip_codes: &[&str], oop_codes: &[&str]) -> Vec<SlotAssignment> {
        ip_codes
            .iter()
            .zip(oop_codes.iter())
            .enumerate()
            .map(|(i, (&ip_c, &oop_c))| SlotAssignment {
                ip_code: ip_c.to_string(),
                oop_code: oop_c.to_string(),
                ip: if ip_c == "GK" {
                    "bpgk"
                } else if ip_c == "MC" || ip_c == "MCL" || ip_c == "MCR" {
                    "mp"
                } else if ip_c == "ST" {
                    "f9"
                } else {
                    "cb_ip"
                }
                .to_string(),
                oop: if oop_c == "GK" {
                    "swk"
                } else if oop_c == "MC" || oop_c == "MCL" || oop_c == "MCR" {
                    "cm_oop"
                } else if oop_c == "ST" {
                    "cf_oop"
                } else {
                    "cb_oop"
                }
                .to_string(),
                pid: Some(format!("p{i}")),
                pis: if i == 1 {
                    vec!["Stay wider".to_string(), "Press more".to_string(), "Hold position".to_string()]
                } else {
                    vec![]
                },
            })
            .collect()
    }

    #[test]
    fn ids_tables_are_complete_and_unique() {
        assert_eq!(FmbIds::TACTIC_ROLES.len(), 69);
        assert_eq!(FmbIds::TACTIC_TIS.len(), 27);
        assert_eq!(FmbIds::TACTIC_PIS.len(), 20);
        assert_eq!(FmbIds::PERSON_ATTR_KEYS.len(), 47);

        let role_ids: HashSet<&str> = FmbIds::TACTIC_ROLES.iter().map(|r| r.id).collect();
        assert_eq!(role_ids.len(), FmbIds::TACTIC_ROLES.len());

        let ti_keys: HashSet<&str> = FmbIds::TACTIC_TIS.iter().map(|t| t.key).collect();
        assert_eq!(ti_keys.len(), 27);

        let pi_names: HashSet<&str> = FmbIds::TACTIC_PIS.iter().map(|p| p.name).collect();
        assert_eq!(pi_names.len(), 20);

        let attrs: HashSet<Attr> = FmbIds::PERSON_ATTR_KEYS.iter().copied().collect();
        assert_eq!(attrs.len(), 47);

        // Verify 64-bit role masks exceeding 2^53 (JS Number.MAX_SAFE_INTEGER) remain exact.
        assert_eq!(FmbIds::role_bits("mp"), Some(144_115_188_075_855_872));
        assert_eq!(FmbIds::role_bits("chm"), Some(72_057_594_037_927_936));
        assert_eq!(FmbIds::role_bits("pwb"), Some(36_028_797_018_963_968));
        assert_eq!(FmbIds::role_bits("nngk"), Some(9_007_199_254_740_992));

        // Verify ip_bits left/right central flags.
        assert_eq!(FmbIds::ip_bits("DCL"), Some(16 + FmbIds::TACTIC_LEFT));
        assert_eq!(FmbIds::ip_bits("DCR"), Some(16 + FmbIds::TACTIC_RIGHT));
        assert_eq!(FmbIds::ip_bits("ST"), Some(16_384));
        assert_eq!(FmbIds::ip_bits("INVALID"), None);
        assert_eq!(FmbIds::position(16 + FmbIds::TACTIC_LEFT), "DC");
        assert_eq!(FmbIds::focus_nation(42), 167_772_202);
    }

    #[test]
    fn status_and_recorder_helpers() {
        let mock = MockTransport::from_replies(vec![
            "PONG ready",
            "OK 0.4.2 27.1.0",
            "OK",
            "OK",
            "OK {\"ev\":21}\x1e{\"ev\":1467503190}",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let st = client.status(true);
        assert!(st.ok && st.ready);
        assert_eq!(st.version, "0.4.2");
        assert_eq!(st.fm, "27.1.0");
        assert!(client.can_routines());

        // Throttled second call shouldn't hit transport.
        let st2 = client.status(false);
        assert_eq!(st2, st);
        assert_eq!(client.transport().sent.len(), 2);

        client.rec_start().unwrap();
        assert!(client.recording().on);
        let count = client.rec_stop().unwrap();
        assert_eq!(count, 2);
        assert!(!client.recording().on);
        assert!(client.recording().out.contains("\"0.4.2\""));
        assert!(client.recording().out.contains("1467503190"));
    }

    #[test]
    fn context_parses_training_and_calendar_refs() {
        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=9001;1416914273=5002 | FM.UI.CalendarReference=1214805357=111;1415930221=222",
            "OK session=1 FM.UI.CalendarReference=1214805357=777;1415930221=888",
            "OK session=1 FM.UI.TeamTacticReference=1685218662=999",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        assert_eq!(
            client.context().unwrap(),
            BridgeContext {
                manager: 9001,
                team: 5002
            }
        );
        assert_eq!(
            client.context().unwrap(),
            BridgeContext {
                manager: 777,
                team: 888
            }
        );
        let err = client.context().unwrap_err();
        assert!(err.to_string().contains("Training screen"));
    }

    #[test]
    fn context_ignores_stale_session_refs_from_previous_save() {
        let mock = MockTransport::from_replies(vec![
            // Training ref is stale from a previous save (session 9021463); Calendar is live (4533282).
            "OK session=4533282 FM.UI.TeamTrainingReference=825307168=128;1198877028=9021463;1348620377=17439426;1416914273=402653436 | FM.UI.CalendarReference=825307168=9;1198877028=4533282;1214805357=16992065;1415930221=402674483",
            // Main menu (session=1) with only stale cached refs -> rejected cleanly.
            "OK session=1 FM.UI.TeamTrainingReference=825307168=128;1198877028=9021463;1348620377=17439426;1416914273=402653436 | FM.UI.CalendarReference=825307168=9;1198877028=9021463;1214805357=17439426;1415930221=402653436",
            // ScoutingInfoReference fallback when both Training and Calendar are stale.
            "OK session=4533282 FM.UI.TeamTrainingReference=1198877028=9021463;1348620377=1;1416914273=2 | FM.UI.ScoutingInfoReference=825307168=97;1198877028=4533282;1348620377=16992065;1769566810=402674483",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        assert_eq!(
            client.context().unwrap(),
            BridgeContext {
                manager: 16_992_065,
                team: 402_674_483,
            }
        );
        assert!(client.context().is_err());
        assert_eq!(
            client.context().unwrap(),
            BridgeContext {
                manager: 16_992_065,
                team: 402_674_483,
            }
        );
    }

    #[test]
    fn apply_tactic_marks_rejected_oop_slot_stuck_instead_of_looping() {
        use std::cell::RefCell;
        use std::rc::Rc;

        let move_sends = Rc::new(RefCell::new(0usize));
        let move_sends_h = move_sends.clone();
        let mock = MockTransport::new(move |cmd, _| {
            if cmd == "PING" {
                return Ok("PONG ready".into());
            }
            if cmd == "VERSION" {
                return Ok("OK 0.4.2 27.2.1".into());
            }
            if cmd == "REFS" {
                return Ok("OK session=4533282 FM.UI.CalendarReference=1198877028=4533282;1214805357=10;1415930221=20".into());
            }
            if cmd.contains(&FmbIds::PROP_TRAINING_PLAYERS.to_string()) {
                return Ok("OK []".into());
            }
            if cmd.contains(&FmbIds::TACTIC_IP_ROLES.to_string()) {
                let slots_j = json!([
                    slot_rec(0, 1, 1, 100),
                    slot_rec(1, 2048, 256, 101), // AMR in IP, MR in OOP (we'll request AMR in OOP and reject moves)
                ]);
                let ip_j = json!([
                    role_rec(0, FmbIds::TACTIC_IP_ROLE, 0),
                    role_rec(1, FmbIds::TACTIC_IP_ROLE, 0),
                ]);
                let oop_j = json!({
                    "type": "SI.Bindable.DynamicReference",
                    "entries": [[
                        FmbIds::TACTIC_OOP_ROLE_LIST,
                        "System.Collections.Generic.List`1",
                        [
                            role_rec(0, FmbIds::TACTIC_OOP_ROLE, 0),
                            role_rec(1, FmbIds::TACTIC_OOP_ROLE, 0),
                        ],
                    ]],
                });
                return Ok(format!("OK {slots_j}\x1e{ip_j}\x1e{oop_j}"));
            }
            if cmd.contains(&FmbIds::PROP_SELECTION.to_string()) {
                let slots_j = json!([slot_rec(0, 1, 1, 100), slot_rec(1, 2048, 256, 101)]);
                return Ok(format!("OK \"Tac\"\x1e{slots_j}\x1e[]"));
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_MOVE)) {
                *move_sends_h.borrow_mut() += 1;
                return Ok("OK".into()); // FM ignores the move
            }
            if cmd.starts_with("SENDJ ") || cmd.starts_with("WRITE ") {
                return Ok("OK".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let tactic = Tactic {
            name: "Stuck Test".into(),
            ment: Mentality::Balanced,
            ip_form: "Custom".into(),
            oop_form: "Custom".into(),
            slots: vec![
                SlotAssignment {
                    ip_code: "GK".into(),
                    oop_code: "GK".into(),
                    ip: String::new(),
                    oop: String::new(),
                    pis: Vec::new(),
                    pid: None,
                },
                SlotAssignment {
                    ip_code: "AMR".into(),
                    oop_code: "AMR".into(), // differs from current OOP=MR (256)
                    ip: String::new(),
                    oop: String::new(),
                    pis: Vec::new(),
                    pid: None,
                },
            ],
            ti: BTreeMap::new(),
            ois: 0,
            saved_at: None,
            source: String::new(),
        };

        let mut client = FmbClient::new(mock, Lang::En);
        let done = client
            .apply_tactic(&tactic, &[], ApplyTacticOptions::default(), |_| {})
            .unwrap();
        assert!(done.iter().any(|l| l.contains("Out-of-possession formation")));
        // Only MOVE_ATTEMPTS sends for the one rejected slot (previously looped 40 * MOVE_ATTEMPTS = 120).
        assert_eq!(*move_sends.borrow(), FmbClient::<MockTransport>::MOVE_ATTEMPTS);
    }

    #[test]
    fn read_tactic_and_apply_xi_matches_and_swaps() {
        let mut slot_persons: HashMap<i32, i64> = HashMap::from([
            (0, 100), // GK already correct
            (1, 999), // DCL wrong -> needs swap to 201
            (2, 998), // DCR wrong -> needs swap to 202
        ]);
        let mock = MockTransport::new(move |cmd, _| {
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            if cmd.starts_with("READ ") && cmd.contains(&FmbIds::PROP_TRAINING_PLAYERS.to_string()) {
                let list = json!([
                    ["FM.UI.PersonReference", person_ref(100)],
                    ["FM.UI.PersonReference", person_ref(201)],
                    ["FM.UI.PersonReference", person_ref(202)],
                ]);
                return Ok(format!("OK {list}"));
            }
            if cmd.starts_with("READ ") && cmd.contains(&FmbIds::PERSON_UNIQUE_ID.to_string()) {
                return Ok("OK 1000\x1e2001\x1e2002".into());
            }
            if cmd.starts_with("READ ") && cmd.contains(&FmbIds::PROP_SELECTION.to_string()) {
                let slots = json!([
                    slot_rec(0, 1, 1, slot_persons[&0]),
                    slot_rec(1, 16 + FmbIds::TACTIC_LEFT, 16 + FmbIds::TACTIC_LEFT, slot_persons[&1]),
                    slot_rec(2, 16 + FmbIds::TACTIC_RIGHT, 16 + FmbIds::TACTIC_RIGHT, slot_persons[&2]),
                ]);
                let sel = json!([
                    ["SI.Bindable.DynamicReference", {
                        "type": "SI.Bindable.DynamicReference",
                        "entries": [
                            [FmbIds::KEY_PERSON, "FM.UI.PersonReference", person_ref(201)],
                            [FmbIds::KEY_SEL, "SI.Core.DynamicNumber", "12"]
                        ]
                    }],
                    ["SI.Bindable.DynamicReference", {
                        "type": "SI.Bindable.DynamicReference",
                        "entries": [
                            [FmbIds::KEY_PERSON, "FM.UI.PersonReference", person_ref(202)],
                            [FmbIds::KEY_SEL, "SI.Core.DynamicNumber", "13"]
                        ]
                    }],
                ]);
                return Ok(format!("OK \"My 4-3-3\"\x1e{slots}\x1e{sel}"));
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::EV_PLACE)) {
                let json_str = cmd.splitn(5, ' ').nth(4).unwrap();
                let v: Value = serde_json::from_str(json_str).unwrap();
                let payload = FmbClient::<MockTransport>::field(Some(&v), FmbIds::KEY_PAYLOAD);
                let idx = FmbClient::<MockTransport>::num_i32(
                    FmbClient::<MockTransport>::field(payload, FmbIds::KEY_SLOT),
                    -1,
                );
                let person = FmbClient::<MockTransport>::pair(
                    FmbClient::<MockTransport>::field(payload, FmbIds::KEY_PERSON),
                    FmbIds::KEY_PERSON_ID,
                );
                slot_persons.insert(idx, person);
                return Ok("OK".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let mut client = FmbClient::new(mock, Lang::En);
        let c = client.context().unwrap();
        let st = client.read_tactic(c).unwrap();
        assert_eq!(st.name, "My 4-3-3");
        assert_eq!(st.slots.len(), 3);
        assert_eq!(st.sel_index.get(&201), Some(&12));

        let tactic = Tactic {
            name: "Test".into(),
            ment: Mentality::Positive,
            ip_form: "4-3-3 DM Wide".into(),
            oop_form: "4-3-3 DM Wide".into(),
            slots: vec![
                SlotAssignment { ip_code: "GK".into(), pid: Some("p0".into()), ..Default::default() },
                SlotAssignment { ip_code: "DCR".into(), pid: Some("p2".into()), ..Default::default() },
                SlotAssignment { ip_code: "DCL".into(), pid: Some("p1".into()), ..Default::default() },
                SlotAssignment { ip_code: "ST".into(), pid: Some("p3".into()), ..Default::default() },
            ],
            ..Default::default()
        };
        let squad = vec![
            make_player("p0", "1000", "Keeper", Foot::R, &[]),
            make_player("p1", "2001", "Left CB", Foot::L, &[]),
            make_player("p2", "2002", "Right CB", Foot::R, &[]),
            make_player("p3", "9999", "Missing ST", Foot::R, &[]),
        ];

        let reads_before = client
            .transport()
            .sent
            .iter()
            .filter(|c| c.contains(&FmbIds::PROP_SELECTION.to_string()))
            .count();
        let res = client.apply_xi(&tactic, &squad).unwrap();
        assert_eq!(res.placed, 2);
        assert_eq!(res.skipped.len(), 1);
        assert!(res.skipped[0].contains("no ST slot"));
        let reads_after = client
            .transport()
            .sent
            .iter()
            .filter(|c| c.contains(&FmbIds::PROP_SELECTION.to_string()))
            .count();
        // 1 initial read_tactic + 1 polled read_after_place per placement (reused for the next slot).
        assert_eq!(
            reads_after - reads_before,
            3,
            "apply_xi must reuse polled tactic state across placements without double-reading"
        );
    }

    #[test]
    fn create_tactic_refuses_at_three_and_succeeds_at_two() {
        let mut tactics = vec!["T1".to_string(), "T2".to_string(), "T3".to_string()];
        let mock = MockTransport::new(move |cmd, _| {
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            if cmd.contains(&FmbIds::TACTIC_MENU.to_string()) {
                let sub: Vec<Value> = tactics
                    .iter()
                    .map(|nm| {
                        json!([
                            "SI.Bindable.DynamicReference",
                            {
                                "type": "SI.Bindable.DynamicReference",
                                "entries": [[FmbIds::KEY_PAYLOAD, "System.String", nm]]
                            }
                        ])
                    })
                    .collect();
                let menu = json!([[
                    "SI.Bindable.DynamicReference",
                    {
                        "type": "SI.Bindable.DynamicReference",
                        "entries": [
                            [FmbIds::TACTIC_MENU_ITEM, "SI.Bindable.DynamicReference", {
                                "type": "SI.Bindable.DynamicReference",
                                "entries": [[FmbIds::KEY_NUMBER, "SI.Core.DynamicNumber", "0"]]
                            }],
                            [FmbIds::TACTIC_MENU_SUB, "System.Collections.Generic.List`1", sub],
                        ]
                    }
                ]]);
                return Ok(format!("OK {menu}"));
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_WIZARD_FINISH)) {
                tactics.push("Clean Slate".into());
                return Ok("OK".into());
            }
            if cmd.starts_with("SENDJ ") || cmd.starts_with("WRITE ") {
                return Ok("OK".into());
            }
            if cmd.contains(&FmbIds::TACTIC_NAME.to_string()) {
                return Ok("OK \"Clean Slate\"".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let mut client = FmbClient::new(mock, Lang::En);
        let err = client.create_tactic(|_| {}).unwrap_err();
        assert!(err.to_string().contains("3 tactics"));

        // Now test with 2 tactics -> creates 3rd via Clean Slate wizard (and never sends event 90!).
        let mut tactics2 = vec!["T1".to_string(), "T2".to_string()];
        let mock2 = MockTransport::new(move |cmd, _| {
            assert!(!cmd.starts_with("SENDJ 90 "), "must never replay event 90");
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            if cmd.contains(&FmbIds::TACTIC_MENU.to_string()) {
                let sub: Vec<Value> = tactics2
                    .iter()
                    .map(|nm| {
                        json!([
                            "SI.Bindable.DynamicReference",
                            {
                                "type": "SI.Bindable.DynamicReference",
                                "entries": [[FmbIds::KEY_PAYLOAD, "System.String", nm]]
                            }
                        ])
                    })
                    .collect();
                let menu = json!([[
                    "SI.Bindable.DynamicReference",
                    {
                        "type": "SI.Bindable.DynamicReference",
                        "entries": [
                            [FmbIds::TACTIC_MENU_ITEM, "SI.Bindable.DynamicReference", {
                                "type": "SI.Bindable.DynamicReference",
                                "entries": [[FmbIds::KEY_NUMBER, "SI.Core.DynamicNumber", "0"]]
                            }],
                            [FmbIds::TACTIC_MENU_SUB, "System.Collections.Generic.List`1", sub],
                        ]
                    }
                ]]);
                return Ok(format!("OK {menu}"));
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_WIZARD_FINISH)) {
                tactics2.push("Clean Slate".into());
                return Ok("OK".into());
            }
            if cmd.starts_with("SENDJ ") || cmd.starts_with("WRITE ") {
                return Ok("OK".into());
            }
            if cmd.contains(&FmbIds::TACTIC_NAME.to_string()) {
                return Ok("OK \"Clean Slate\"".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let mut client2 = FmbClient::new(mock2, Lang::En);
        let nm = client2.create_tactic(|_| {}).unwrap();
        assert_eq!(nm, "Clean Slate");
    }

    #[test]
    fn apply_tactic_handles_oop_cycles_64bit_roles_pis_and_tis() {
        // 3 slots with a 2-slot OOP swap cycle (slot 1 and slot 2 swap OOP positions DM <-> MC!)
        // and a 64-bit IP role (mp = 144115188075855872) + OOP role with side flags (cm_oop | side).
        #[derive(Clone)]
        struct FmSlotState {
            slot: i32,
            ip: u64,
            oop: u64,
            ip_role: u64,
            oop_role_raw: u64,
            person: i64,
        }
        let initial_state = vec![
            FmSlotState { slot: 0, ip: 1, oop: 1, ip_role: 1, oop_role_raw: 1, person: 100 },
            FmSlotState { slot: 1, ip: 1024, oop: 128, ip_role: 32, oop_role_raw: 32_768, person: 101 },
            FmSlotState { slot: 2, ip: 16_384, oop: 1024, ip_role: 2_048, oop_role_raw: 1_048_576, person: 102 },
        ];

        let state_ref = std::rc::Rc::new(std::cell::RefCell::new((
            initial_state,
            Vec::<(i32, u64, u64)>::new(),
            Vec::<(i32, i64, bool)>::new(),
            HashMap::<i64, usize>::new(),
            HashMap::<i64, usize>::new(),
        )));
        let st_handle = state_ref.clone();

        let mock = MockTransport::new(move |cmd, _| {
            if cmd == "PING" {
                return Ok("PONG ready".into());
            }
            if cmd == "VERSION" {
                return Ok("OK 0.4.2 27.1.0".into());
            }
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            if cmd.contains(&FmbIds::PROP_TRAINING_PLAYERS.to_string()) {
                return Ok(format!(
                    "OK {}",
                    json!([
                        ["FM.UI.PersonReference", person_ref(100)],
                        ["FM.UI.PersonReference", person_ref(101)],
                        ["FM.UI.PersonReference", person_ref(102)],
                    ])
                ));
            }
            if cmd.contains(&FmbIds::PERSON_UNIQUE_ID.to_string()) {
                return Ok("OK 1000\x1e1001\x1e1002".into());
            }
            if cmd.contains(&FmbIds::TACTIC_IP_ROLES.to_string()) {
                let borrow = st_handle.borrow();
                let slots_j: Value = Value::Array(
                    borrow.0.iter().map(|s| slot_rec(s.slot, s.ip, s.oop, s.person)).collect(),
                );
                let ip_j: Value = Value::Array(
                    borrow.0.iter().map(|s| role_rec(s.slot, FmbIds::TACTIC_IP_ROLE, s.ip_role)).collect(),
                );
                let oop_j = json!({
                    "type": "SI.Bindable.DynamicReference",
                    "entries": [[
                        FmbIds::TACTIC_OOP_ROLE_LIST,
                        "System.Collections.Generic.List`1",
                        borrow.0.iter().map(|s| role_rec(s.slot, FmbIds::TACTIC_OOP_ROLE, s.oop_role_raw)).collect::<Vec<_>>(),
                    ]],
                });
                return Ok(format!("OK {slots_j}\x1e{ip_j}\x1e{oop_j}"));
            }
            if cmd.contains(&FmbIds::PROP_SELECTION.to_string()) {
                let borrow = st_handle.borrow();
                let slots_j: Value = Value::Array(
                    borrow.0.iter().map(|s| slot_rec(s.slot, s.ip, s.oop, s.person)).collect(),
                );
                return Ok(format!("OK \"Tac\"\x1e{slots_j}\x1e[]"));
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_MOVE)) {
                let json_str = cmd.splitn(5, ' ').nth(4).unwrap();
                let v: Value = serde_json::from_str(json_str).unwrap();
                let from_r = FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_MOVE_FROM);
                let to_r = FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_MOVE_TO);
                let slot = FmbClient::<MockTransport>::num_i32(
                    FmbClient::<MockTransport>::field(from_r, FmbIds::TACTIC_MOVE_SLOT),
                    -1,
                );
                let from_b = FmbClient::<MockTransport>::num_u64(
                    FmbClient::<MockTransport>::field(from_r, FmbIds::TACTIC_MOVE_FROM),
                )
                .unwrap();
                let to_b = FmbClient::<MockTransport>::num_u64(
                    FmbClient::<MockTransport>::field(to_r, FmbIds::TACTIC_MOVE_TO),
                )
                .unwrap();
                let is_ip = FmbClient::<MockTransport>::field(from_r, FmbIds::TACTIC_MOVE_IP)
                    .and_then(Value::as_str)
                    == Some("True");
                let mut borrow = st_handle.borrow_mut();
                if let Some(fs) = borrow.0.iter_mut().find(|s| s.slot == slot) {
                    if is_ip {
                        fs.ip = to_b;
                    } else {
                        fs.oop = to_b;
                    }
                }
                if !is_ip {
                    borrow.1.push((slot, from_b, to_b));
                }
                return Ok("OK".into());
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_SET_ROLE)) {
                let json_str = cmd.splitn(5, ' ').nth(4).unwrap();
                let v: Value = serde_json::from_str(json_str).unwrap();
                let slot = FmbClient::<MockTransport>::num_i32(
                    FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_SLOT_IDX),
                    -1,
                );
                let is_ip = FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_ROLE_IP)
                    .and_then(Value::as_str)
                    == Some("True");
                let r1 = FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_ROLE_REC);
                let r2 = FmbClient::<MockTransport>::field(r1, FmbIds::KEY_PAYLOAD);
                let bits = FmbClient::<MockTransport>::num_u64(
                    FmbClient::<MockTransport>::field(r2, FmbIds::TACTIC_ROLE_REC),
                )
                .unwrap();
                let mut borrow = st_handle.borrow_mut();
                if let Some(fs) = borrow.0.iter_mut().find(|s| s.slot == slot) {
                    if is_ip {
                        fs.ip_role = bits;
                    } else {
                        // Simulate FM adding side flag bit 2^22 on OOP role readback!
                        fs.oop_role_raw = bits | 4_194_304;
                    }
                }
                return Ok("OK".into());
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_PI_PREV)) {
                let json_str = cmd.splitn(5, ' ').nth(4).unwrap();
                let v: Value = serde_json::from_str(json_str).unwrap();
                let slot = FmbClient::<MockTransport>::num_i32(
                    FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_SLOT_IDX),
                    -1,
                );
                let cat = FmbClient::<MockTransport>::num_i64(
                    FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_PI_CAT),
                )
                .unwrap();
                let is_ip = FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_ROLE_IP)
                    .and_then(Value::as_str)
                    == Some("True");
                st_handle.borrow_mut().2.push((slot, cat, is_ip));
                return Ok("OK".into());
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_TI_PREV)) {
                let json_str = cmd.splitn(5, ' ').nth(4).unwrap();
                let v: Value = serde_json::from_str(json_str).unwrap();
                let id: i64 = v[1].as_str().unwrap().parse().unwrap();
                *st_handle.borrow_mut().4.entry(id).or_insert(0) += 1;
                return Ok("OK".into());
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_TI_NEXT)) {
                let json_str = cmd.splitn(5, ' ').nth(4).unwrap();
                let v: Value = serde_json::from_str(json_str).unwrap();
                let id: i64 = v[1].as_str().unwrap().parse().unwrap();
                *st_handle.borrow_mut().3.entry(id).or_insert(0) += 1;
                return Ok("OK".into());
            }
            if cmd.starts_with("SENDJ ") || cmd.starts_with("WRITE ") {
                return Ok("OK".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let mut ti = BTreeMap::new();
        ti.insert("passing".to_string(), 4); // FM id 1, count 5, target 4
        ti.insert("reception".to_string(), 0); // FM id 20, count 3, map [2,1,0] -> target 2
        ti.insert("set_pieces".to_string(), 1); // FM id 6, map [Some(0), None, Some(1)] -> skipped!

        let tactic = Tactic {
            name: "Cycle Test".into(),
            ment: Mentality::Attacking,
            ip_form: "Custom".into(),
            oop_form: "Custom".into(),
            // Slot 1 (IP=MC) wants OOP=MC (currently held by slot 2!)
            // Slot 2 (IP=ST) wants OOP=DM (currently held by slot 1!) -> 2-cycle!
            slots: sample_tactic_slots(&["GK", "MC", "ST"], &["GK", "MC", "DM"]),
            ti,
            ..Default::default()
        };
        let squad = vec![
            make_player("p0", "1000", "GK", Foot::R, &[]),
            make_player("p1", "1001", "Mid", Foot::R, &[]),
            make_player("p2", "1002", "Fwd", Foot::L, &[]),
        ];

        let mut client = FmbClient::new(mock, Lang::En);
        let lines = client
            .apply_tactic(&tactic, &squad, ApplyTacticOptions::default(), |_| {})
            .unwrap();

        let borrow = state_ref.borrow();
        let state = &borrow.0;
        let oop_moves = &borrow.1;
        let pi_presses = &borrow.2;
        let ti_next_counts = &borrow.3;
        let ti_prev_counts = &borrow.4;

        // Cycle was broken via a spare slot (3 total OOP moves: 1->spare, 2->128, 1->1024).
        assert_eq!(oop_moves.len(), 3);
        assert_eq!(state[1].oop, 1024);
        assert_eq!(state[2].oop, 128);

        // 64-bit role masks applied & verified (including stripping OOP side flag 2^22).
        assert_eq!(state[1].ip_role, 144_115_188_075_855_872); // mp
        assert_eq!(state[2].ip_role, 1_099_511_627_776); // f9
        assert!(lines.iter().any(|l| l.contains("Roles: 3/3 in possession and 3/3 out of possession")));

        // Player instructions on slot 1: Stay wider (2x cat 0 IP) + Press more (2x cat 11 OOP); Hold position reported missing.
        assert_eq!(
            *pi_presses,
            vec![(1, 0, true), (1, 0, true), (1, 11, false), (1, 11, false)]
        );
        assert!(lines.iter().any(|l| l.contains("2 applied") && l.contains("Hold position")));

        // Team instructions: passing (id 1) -> 5 prev, 4 next; reception (id 20) -> 3 prev, 2 next; set_pieces (id 6) -> skipped.
        assert_eq!(ti_prev_counts.get(&1), Some(&5));
        assert_eq!(ti_next_counts.get(&1), Some(&4));
        assert_eq!(ti_prev_counts.get(&20), Some(&3));
        assert_eq!(ti_next_counts.get(&20), Some(&2));
        assert_eq!(ti_prev_counts.get(&6), None);
        assert!(lines.iter().any(|l| l.contains("26 applied") && l.contains("Play for Set Pieces")));
    }

    // FM drops formation moves it receives while still busy (seen with its Tactics screen closed):
    // a dropped move must be re-sent until FM reports it, and a slot that never moves is reported.
    #[test]
    fn move_confirmed_resends_dropped_moves_and_reports_stuck_slots() {
        type Shared = (Vec<(i32, u64)>, HashMap<i32, usize>);
        let state: std::rc::Rc<std::cell::RefCell<Shared>> = std::rc::Rc::new(std::cell::RefCell::new((
            vec![(1, 256), (9, 2_113_536)],
            HashMap::new(),
        )));
        let st = state.clone();
        let mock = MockTransport::new(move |cmd, _| {
            if cmd.contains(&FmbIds::TACTIC_IP_ROLES.to_string()) {
                let slots: Value = Value::Array(
                    st.borrow().0.iter().map(|&(s, ip)| slot_rec(s, ip, ip, 0)).collect(),
                );
                return Ok(format!("OK {slots}\x1e[]\x1e[]"));
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::TACTIC_MOVE)) {
                let v: Value = serde_json::from_str(cmd.splitn(5, ' ').nth(4).unwrap()).unwrap();
                let from_r = FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_MOVE_FROM);
                let to_r = FmbClient::<MockTransport>::field(Some(&v), FmbIds::TACTIC_MOVE_TO);
                let slot = FmbClient::<MockTransport>::num_i32(
                    FmbClient::<MockTransport>::field(from_r, FmbIds::TACTIC_MOVE_SLOT),
                    -1,
                );
                let to = FmbClient::<MockTransport>::num_u64(
                    FmbClient::<MockTransport>::field(to_r, FmbIds::TACTIC_MOVE_TO),
                )
                .unwrap();
                let mut s = st.borrow_mut();
                let n = s.1.entry(slot).or_insert(0);
                *n += 1;
                // Slot 1: the first move is dropped, the second lands. Slot 9: never lands.
                if *n >= 2 && slot == 1 {
                    if let Some(x) = s.0.iter_mut().find(|x| x.0 == slot) {
                        x.1 = to;
                    }
                }
                return Ok("OK".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });
        let mut client = FmbClient::new(mock, Lang::En);
        let c = BridgeContext { manager: 10, team: 20 };
        let p = FmbIds::tactic_pairs(c);
        assert!(client.move_confirmed(c, &p, 1, 256, 32, true).unwrap());
        assert!(!client.move_confirmed(c, &p, 9, 2_113_536, 16_384, true).unwrap());
        let sends = &state.borrow().1;
        assert_eq!(sends.get(&1), Some(&2), "dropped move re-sent once");
        assert_eq!(
            sends.get(&9),
            Some(&FmbClient::<MockTransport>::MOVE_ATTEMPTS),
            "stuck slot gives up after MOVE_ATTEMPTS"
        );
        assert_eq!(state.borrow().0[0].1, 32);
    }

    #[test]
    fn poll_until_stops_at_first_value() {
        let mut client = FmbClient::new(MockTransport::from_replies(vec![]), Lang::En);
        let mut calls = 0;
        let got = client
            .poll_until(&[10, 20, 30, 40], |_| {
                calls += 1;
                Ok((calls == 2).then_some(calls))
            })
            .unwrap();
        assert_eq!(got, Some(2));
        assert_eq!(calls, 2);
    }

    #[test]
    fn poll_until_returns_none_when_schedule_runs_out() {
        let mut client = FmbClient::new(MockTransport::from_replies(vec![]), Lang::En);
        let mut calls = 0;
        let got: Option<()> = client
            .poll_until(&[10, 20, 30], |_| {
                calls += 1;
                Ok(None)
            })
            .unwrap();
        assert_eq!(got, None);
        assert_eq!(calls, 3);
    }

    #[test]
    fn poll_until_propagates_transport_immediately_and_retries_protocol_hiccups() {
        let mut client = FmbClient::new(MockTransport::from_replies(vec![]), Lang::En);
        let mut transport_calls = 0;
        let err = client
            .poll_until(&[10, 20, 30], |_| -> Result<Option<()>, BridgeError> {
                transport_calls += 1;
                Err(BridgeError::Transport("socket closed".into()))
            })
            .unwrap_err();
        assert!(matches!(err, BridgeError::Transport(_)));
        assert_eq!(transport_calls, 1, "transport errors must not retry");

        let mut hiccup_calls = 0;
        let recovered = client
            .poll_until(&[10, 20, 30], |_| {
                hiccup_calls += 1;
                if hiccup_calls == 1 {
                    Err(BridgeError::Protocol("ERR busy".into()))
                } else {
                    Ok(Some(42))
                }
            })
            .unwrap();
        assert_eq!(recovered, Some(42));
        assert_eq!(hiccup_calls, 2, "transient protocol hiccup should retry");

        let mut fail_calls = 0;
        let final_err = client
            .poll_until(&[10, 20], |_| -> Result<Option<()>, BridgeError> {
                fail_calls += 1;
                Err(BridgeError::Protocol("ERR permanent".into()))
            })
            .unwrap_err();
        assert!(matches!(final_err, BridgeError::Protocol(_)));
        assert_eq!(fail_calls, 2);
    }

    #[test]
    fn find_person_stops_polling_on_first_non_empty_result() {
        let hit = json!([["FM.UI.SearchResultReference", person_ref(777)]]);
        let mut reads = 0usize;
        let mock = MockTransport::new(move |cmd, _| {
            if cmd.starts_with("WRITE FM.UI.SearchReference") {
                return Ok("OK".into());
            }
            if cmd.starts_with("READ FM.UI.SearchReference") {
                reads += 1;
                return if reads < 2 {
                    Ok("OK []".into())
                } else {
                    Ok(format!("OK {hit}"))
                };
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });
        let mut client = FmbClient::new(mock, Lang::En);
        let pid = client.find_person("Wonderkid", None).unwrap();
        assert_eq!(pid, Some(777));
        let search_reads = client
            .transport()
            .sent
            .iter()
            .filter(|c| c.starts_with("READ FM.UI.SearchReference"))
            .count();
        assert_eq!(
            search_reads, 2,
            "find_person should stop as soon as FM returns non-empty hits"
        );
    }

    #[test]
    fn apply_tactic_rejects_old_plugin_version() {
        let mock = MockTransport::from_replies(vec!["PONG ready", "OK 0.4.1 27.1.0"]);
        let mut client = FmbClient::new(mock, Lang::En);
        let err = client
            .apply_tactic(&Tactic::default(), &[], ApplyTacticOptions::default(), |_| {})
            .unwrap_err();
        assert!(err.to_string().contains("0.4.2"));
    }

    #[test]
    fn apply_set_pieces_sets_takers_delivery_and_both_routines() {
        let mut routine_poll = 0usize;
        let routine_json = |kind: i32, side: i32, person: i64, cur_opt: i32, opts: &[(i32, &str)]| {
            let opt_arr: Vec<Value> = opts
                .iter()
                .map(|&(id, lbl)| {
                    json!([
                        "SI.Bindable.DynamicReference",
                        {
                            "type": "SI.Bindable.DynamicReference",
                            "entries": [[
                                FmbIds::SP_ROUTINE_OPT_ITEM,
                                "SI.Bindable.DynamicReference",
                                {
                                    "type": "SI.Bindable.DynamicReference",
                                    "entries": [
                                        [FmbIds::KEY_PAYLOAD, "System.String", lbl],
                                        [FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", {
                                            "type": "SI.Bindable.DynamicReference",
                                            "entries": [[FmbIds::SP_ROUTINE_OPTION, "SI.Core.DynamicNumber", id.to_string()]]
                                        }]
                                    ]
                                }
                            ]]
                        }
                    ])
                })
                .collect();
            json!({
                "type": "SI.Bindable.DynamicReference",
                "entries": [
                    [FmbIds::SP_ROUTINE_KIND, "SI.Core.DynamicNumber", kind.to_string()],
                    [FmbIds::SP_ROUTINE_SIDE, "SI.Core.DynamicNumber", side.to_string()],
                    [FmbIds::SP_ROUTINE_IN_BOX, "System.Collections.Generic.List`1", [[
                        "SI.Bindable.DynamicReference",
                        {
                            "type": "SI.Bindable.DynamicReference",
                            "entries": [
                                [FmbIds::SP_ROUTINE_GROUP, "SI.Core.DynamicNumber", "1"],
                                [FmbIds::SP_ROUTINE_SLOTS, "System.Collections.Generic.List`1", [[
                                    "SI.Bindable.DynamicReference",
                                    {
                                        "type": "SI.Bindable.DynamicReference",
                                        "entries": [
                                            [FmbIds::SP_ROUTINE_SLOT, "SI.Core.DynamicNumber", "0"],
                                            [FmbIds::SP_ROUTINE_NAME, "System.String", "a1"],
                                            [FmbIds::SP_ROUTINE_PERSON, "FM.UI.PersonReference", person_ref(person)],
                                            [FmbIds::SP_ROUTINE_CURRENT, "SI.Bindable.DynamicReference", {
                                                "type": "SI.Bindable.DynamicReference",
                                                "entries": [
                                                    [FmbIds::KEY_PAYLOAD, "System.String", "Go Forward"],
                                                    [FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", {
                                                        "type": "SI.Bindable.DynamicReference",
                                                        "entries": [[FmbIds::SP_ROUTINE_OPTION, "SI.Core.DynamicNumber", cur_opt.to_string()]]
                                                    }]
                                                ]
                                            }],
                                            [FmbIds::SP_ROUTINE_OPTIONS, "System.Collections.Generic.List`1", opt_arr],
                                        ]
                                    }
                                ]]]
                            ]
                        }
                    ]]],
                    [FmbIds::SP_ROUTINE_OUT_BOX, "System.Collections.Generic.List`1", []],
                ]
            })
        };

        let mock = MockTransport::new(move |cmd, _| {
            if cmd == "PING" {
                return Ok("PONG ready".into());
            }
            if cmd == "VERSION" {
                return Ok("OK 0.4.2 27.1.0".into());
            }
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            if cmd.contains(&FmbIds::PROP_TRAINING_PLAYERS.to_string()) {
                return Ok(format!(
                    "OK {}",
                    json!([
                        ["FM.UI.PersonReference", person_ref(501)],
                        ["FM.UI.PersonReference", person_ref(502)],
                    ])
                ));
            }
            if cmd.contains(&FmbIds::PERSON_UNIQUE_ID.to_string()) {
                return Ok("OK 3001\x1e3002".into());
            }
            if cmd.starts_with("READAT auto ") {
                routine_poll += 1;
                return match routine_poll {
                    1 => Ok(format!(
                        "OK {}",
                        routine_json(
                            FmbIds::SP_KIND_ATT_CORNER,
                            1,
                            501,
                            4,
                            &[(4, "Go Forward"), (6, "Attack Far Post")],
                        )
                    )),
                    _ => Ok(format!(
                        "OK {}",
                        routine_json(
                            FmbIds::SP_KIND_DEF_CORNER,
                            2,
                            502,
                            1,
                            &[(1, "Go Back"), (7, "Zonally Mark Near Post")],
                        )
                    )),
                };
            }
            if cmd.starts_with("SENDJ ") || cmd.starts_with("WRITE ") {
                return Ok("OK".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let squad = vec![
            make_player(
                "p1",
                "3001",
                "Diogo Costa Silva",
                Foot::L,
                &[(Attr::Cor, 16.0), (Attr::Cro, 15.0), (Attr::Fre, 15.0)],
            ),
            make_player(
                "p2",
                "3002",
                "Virgil van Dijk",
                Foot::R,
                &[(Attr::Cor, 12.0), (Attr::Hea, 18.0), (Attr::Fre, 11.0)],
            ),
        ];
        let plan = SetPiecePlan {
            xi: vec![
                XiMember { player_id: "p1".into(), player_name: "Diogo Costa Silva".into(), code: "DL".into(), group: PosGroup::DLr, side: crate::types::Side::L },
                XiMember { player_id: "p2".into(), player_name: "Virgil van Dijk".into(), code: "DC".into(), group: PosGroup::Dc, side: crate::types::Side::C },
            ],
            corner_right: CornerTaker { player_id: "p1".into(), player_name: "Diogo Costa Silva".into(), code: "DL".into(), swing: None },
            corner_left: CornerTaker { player_id: "p2".into(), player_name: "Virgil van Dijk".into(), code: "DC".into(), swing: None },
            fk_direct: None,
            fk_cross: None,
            pens: vec![],
            long_throw: None,
            caps: vec![],
            attack: vec![SetPieceRole { key: "far".into(), label: "Far post".into(), player_id: "p1".into(), player_name: "Diogo Costa Silva".into(), code: "DL".into(), why: String::new() }],
            defend: vec![SetPieceRole { key: "zn".into(), label: "Zone near".into(), player_id: "p2".into(), player_name: "Virgil van Dijk".into(), code: "DC".into(), why: String::new() }],
            system: "Zonal".into(),
            their_air: vec![],
            tips: vec![],
            air_top: 15.5,
        };

        let mut client = FmbClient::new(mock, Lang::En);
        let lines = client.apply_set_pieces(&plan, &squad, |_| {}).unwrap();
        assert!(lines.iter().any(|l| l.contains("Corners: inswinging")));
        assert!(lines.iter().any(|l| l.contains("aim for the far post")));
        assert!(lines.iter().any(|l| l.contains("Attacking corner: Silva: Attack Far Post")));
        assert!(lines.iter().any(|l| l.contains("Defending corner: van Dijk: Zonally Mark Near Post")));
        assert!(
            client
                .transport()
                .sent
                .iter()
                .any(|c| c.starts_with(&format!("SENDJ {} ", FmbIds::SP_ROUTINE_EV)))
        );
    }

    #[test]
    fn apply_routine_skips_write_when_slot_already_on_desired_option() {
        let slot = |current: i32| crate::types::BridgeRoutine {
            kind: FmbIds::SP_KIND_ATT_CORNER,
            side: 1,
            slots: vec![crate::types::BridgeRoutineSlot {
                group: 1,
                slot: 0,
                name: "a1".into(),
                person: 501,
                option: current,
                label: "Go Forward".into(),
                options: vec![
                    crate::types::BridgeRoutineOption {
                        id: 4,
                        label: "Go Forward".into(),
                    },
                    crate::types::BridgeRoutineOption {
                        id: 6,
                        label: "Attack Far Post".into(),
                    },
                ],
            }],
        };
        let squad = vec![make_player(
            "p1",
            "3001",
            "Diogo Costa Silva",
            Foot::L,
            &[(Attr::Cor, 16.0)],
        )];
        let person_of = HashMap::from([("3001".to_string(), 501i64)]);
        let plan = SetPiecePlan {
            xi: vec![],
            corner_right: CornerTaker {
                player_id: "p1".into(),
                player_name: "Diogo Costa Silva".into(),
                code: "DL".into(),
                swing: None,
            },
            corner_left: CornerTaker {
                player_id: "p1".into(),
                player_name: "Diogo Costa Silva".into(),
                code: "DL".into(),
                swing: None,
            },
            fk_direct: None,
            fk_cross: None,
            pens: vec![],
            long_throw: None,
            caps: vec![],
            attack: vec![SetPieceRole {
                key: "far".into(),
                label: "Far post".into(),
                player_id: "p1".into(),
                player_name: "Diogo Costa Silva".into(),
                code: "DL".into(),
                why: String::new(),
            }],
            defend: vec![],
            system: "Zonal".into(),
            their_air: vec![],
            tips: vec![],
            air_top: 15.5,
        };
        let c = BridgeContext {
            manager: 9001,
            team: 5002,
        };
        let mut client = FmbClient::new(MockTransport::new(|_, _| Ok("OK".into())), Lang::En);
        let routine_writes = |client: &FmbClient<MockTransport>| {
            client
                .transport()
                .sent
                .iter()
                .filter(|s| s.starts_with(&format!("SENDJ {} ", FmbIds::SP_ROUTINE_EV)))
                .count()
        };

        client
            .apply_routine(c, &plan, &slot(6), &squad, &person_of)
            .unwrap();
        assert_eq!(
            routine_writes(&client),
            0,
            "slot already on desired option must not be rewritten"
        );

        client
            .apply_routine(c, &plan, &slot(4), &squad, &person_of)
            .unwrap();
        assert_eq!(
            routine_writes(&client),
            1,
            "slot on a different option must be rewritten once"
        );
    }

    #[test]
    fn read_squad_parses_live_players_attributes_foot_and_positions() {
        let attr_item = |fm_id: i64, val: i64| {
            json!([
                "SI.Bindable.DynamicReference",
                {
                    "type": "SI.Bindable.DynamicReference",
                    "entries": [
                        [FmbIds::PERSON_ATTR_INFO_BOX, "SI.Bindable.DynamicReference", {
                            "type": "SI.Bindable.DynamicReference",
                            "entries": [[FmbIds::PERSON_ATTR_ID, "SI.Core.DynamicNumber", fm_id.to_string()]]
                        }],
                        [FmbIds::PERSON_ATTR_VAL_BOX, "SI.Bindable.DynamicReference", {
                            "type": "SI.Bindable.DynamicReference",
                            "entries": [[FmbIds::PERSON_ATTR_VAL, "SI.Core.DynamicNumber", val.to_string()]]
                        }],
                    ]
                }
            ])
        };
        let pos_item = |bit: u64, rating: i64| {
            json!([
                "SI.Bindable.DynamicReference",
                {
                    "type": "SI.Bindable.DynamicReference",
                    "entries": [
                        [FmbIds::PERSON_POS_BIT, "SI.Core.DynamicNumber", bit.to_string()],
                        [FmbIds::KEY_NUMBER, "SI.Core.DynamicNumber", rating.to_string()],
                    ]
                }
            ])
        };

        let foot_rec = json!({
            "type": "SI.Bindable.DynamicReference",
            "entries": [
                [FmbIds::PERSON_FOOT_LEFT, "SI.Core.DynamicNumber", "18"],
                [FmbIds::PERSON_FOOT_RIGHT, "SI.Core.DynamicNumber", "16"],
            ]
        });
        let positions = json!([pos_item(16_384, 20), pos_item(4_096, 16)]);
        let phys = json!([attr_item(42, 17), attr_item(39, 16)]); // pac=17, acc=16
        let tech = json!([attr_item(13, 18), attr_item(18, 15)]); // fin=18, pas=15

        let mock = MockTransport::from_replies(vec![
            "PONG ready",
            "OK 0.4.2 27.1.0",
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &format!(
                "OK \"\\u0001fmt\\u0002Sporting CP\\u0001\"\x1e{}",
                json!([["FM.UI.PersonReference", person_ref(700)]])
            ),
            &format!(
                "OK \"\\u0001c\\u0002Viktor Gyokeres\\u0001\"\x1e987654\x1e26\x1e187\x1e{foot_rec}\x1e{positions}\x1e{phys}\x1e{tech}\x1e[]\x1e[]\x1e[]"
            ),
        ]);

        let mut client = FmbClient::new(mock, Lang::En);
        let res = client.read_squad(|_| {}).unwrap();
        assert_eq!(res.team, 20);
        assert_eq!(res.club, "Sporting CP");
        assert_eq!(res.players.len(), 1);
        let p = &res.players[0];
        assert_eq!(p.id, "u987654");
        assert_eq!(p.name, "Viktor Gyokeres");
        assert_eq!(p.age, Some(26.0));
        assert_eq!(p.height, Some(187.0));
        assert_eq!(p.foot, Some(Foot::B));
        assert_eq!(p.attr(Attr::Fin), Some(18.0));
        assert_eq!(p.attr(Attr::Pac), Some(17.0));
        assert!(p.pos.contains(&"ST".to_string()));
        assert!(p.pos.contains(&"AM_LR:L".to_string()));
        assert_eq!(p.nat_pos, vec!["ST".to_string()]);
    }

    #[test]
    fn next_opponent_and_push_shortlist_work() {
        let fixture = json!({
            "type": "FM.UI.FixtureReference",
            "pairs": [
                [FmbIds::FIXTURE_US, 20],
                [FmbIds::FIXTURE_OPP, 99],
            ]
        });
        let opp_players = json!([
            ["FM.UI.PersonReference", person_ref(801)],
            ["FM.UI.PersonReference", person_ref(802)],
        ]);

        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.CalendarReference=1214805357=10;1415930221=20",
            &format!("OK {fixture}"),
            &format!("OK \"\\u0001x\\u0002RB Salzburg\\u0001\"\x1e{opp_players}"),
            "OK 55501\x1e55502",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let opp = client.next_opponent().unwrap().unwrap();
        assert_eq!(opp.team, 99);
        assert_eq!(opp.name, "RB Salzburg");
        assert_eq!(opp.uniqs, vec!["55501", "55502"]);

        // Push shortlist: one found by unique_id, one missing.
        let search_hits = json!([
            ["FM.UI.SearchResultReference", person_ref(910)],
            ["FM.UI.SearchResultReference", person_ref(911)],
        ]);
        let mut search_calls = 0usize;
        let mock_sl = MockTransport::new(move |cmd, _| {
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            if cmd.starts_with("WRITE FM.UI.SearchReference") {
                search_calls += 1;
                return Ok("OK".into());
            }
            if cmd.starts_with("READ FM.UI.SearchReference") {
                if search_calls == 1 {
                    return Ok(format!("OK {search_hits}"));
                }
                return Ok("OK []".into());
            }
            if cmd.contains(&FmbIds::SEARCH_UNIQUE_ID.to_string()) {
                return Ok("OK 1111\x1e2222".into());
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::ACTION_EV)) {
                return Ok("OK".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let mut client_sl = FmbClient::new(mock_sl, Lang::En);
        let list = vec![
            ShortlistEntry { name: "Wonderkid".into(), uniq: Some("2222".into()), ..Default::default() },
            ShortlistEntry { name: "Ghost".into(), uniq: Some("9999".into()), ..Default::default() },
        ];
        let res = client_sl.push_shortlist(&list, |_, _| {}).unwrap();
        assert_eq!(res.added, vec!["Wonderkid"]);
        assert_eq!(res.missing, vec!["Ghost"]);
    }

    #[test]
    fn nation_names_reads_nation_references_and_skips_unknown() {
        let mock = MockTransport::new(|cmd, _| {
            assert!(cmd.starts_with("READ "), "nation lookup must be read-only: {cmd}");
            assert!(cmd.contains(&format!("NationReference|{}|", FmbIds::nation_pairs(170))));
            Ok("OK \"\\u0001AwAA\\u0002Spain\\u0001\"\x1enull".into())
        });
        let mut client = FmbClient::new(mock, Lang::En);
        let names = client.nation_names(&[170, 999_999]).unwrap();
        assert_eq!(names, HashMap::from([(170, "Spain".to_string())]));
    }

    #[test]
    fn focus_position_maps_app_codes_to_pitch_cells() {
        let codes = ["GK", "DL", "DC", "DR", "WBL", "WBR", "DM", "ML", "MC", "MR", "AML", "AMC", "AMR", "ST"];
        let mut slots = HashSet::new();
        for code in codes {
            let p = FmbIds::focus_position(code, true).unwrap_or_else(|| panic!("{code}"));
            assert!(p.in_possession);
            assert!(slots.insert(p.slot), "slot of {code} is unique");
            assert!(
                FmbIds::POS_BITS.contains(&(p.bits, code)),
                "{code} uses the FM bits the app already decodes"
            );
        }
        let dc = FmbIds::focus_position("dc", false).unwrap();
        assert_eq!((dc.bits, dc.slot, dc.in_possession), (16, -11, false));
        let st = FmbIds::focus_position("ST", true).unwrap();
        assert_eq!((st.bits, st.slot), (16_384, 9));
        assert_eq!(FmbIds::focus_position("SW", true), None);
        assert_eq!(FmbIds::focus_position("", true), None);
    }

    /// Game that already holds one focus; confirming adds a second. CA/PA already sit at 1.0 stars (level 12).
    fn focus_creation_mock() -> MockTransport {
        let mut confirmed = false;
        MockTransport::new(move |cmd, _| {
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            if cmd.contains(&FmbIds::FOCUS_AREAS.to_string()) {
                return Ok("OK []".into());
            }
            if cmd.contains(&FmbIds::FOCUS_LIST.to_string()) {
                let ids: &[i64] = if confirmed { &[1, 2] } else { &[1] };
                let list: Vec<Value> = ids
                    .iter()
                    .map(|id| json!(["FM.UI.RecruitmentFocusItemReference", { "pairs": [[FmbIds::FOCUS_ID, id]] }]))
                    .collect();
                return Ok(format!("OK {}", Value::Array(list)));
            }
            if cmd.starts_with("READ ") && cmd.contains(&format!("|{}", FmbIds::FOCUS_NAME)) {
                return Ok(if confirmed { "OK \"Old\"\x1e\"New\"".into() } else { "OK \"Old\"".into() });
            }
            if cmd.contains(&format!("|{}", FmbIds::FOCUS_CA)) || cmd.contains(&format!("|{}", FmbIds::FOCUS_PA)) {
                let rec = json!({ "entries": [[FmbIds::FOCUS_LEVEL, "SI.Core.DynamicNumber", "12"]] });
                return Ok(format!("OK {rec}"));
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::FOCUS_CONFIRM)) {
                confirmed = true;
            }
            if cmd.starts_with("WRITE ") || cmd.starts_with("SENDJ ") {
                return Ok("OK".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        })
    }

    fn focus_request(any_position: bool, positions: Vec<BridgeFocusPosition>) -> BridgeFocusRequest {
        BridgeFocusRequest {
            name: "Wonderkids".into(),
            age_min: 16,
            age_max: 21,
            ca_stars: 1.0,
            pa_stars: 1.0,
            areas: vec![BridgeFocusArea { id: FmbIds::FOCUS_CONTINENT_BASE + 2, label: "Europe".into() }],
            any_position,
            positions,
        }
    }

    fn toggle_line(pairs: &str, pos: BridgeFocusPosition) -> String {
        let rec = dyn_ref(vec![
            dyn_bool(FmbIds::FOCUS_POS_IN_POSSESSION, pos.in_possession),
            dyn_num(FmbIds::FOCUS_POS_BITS, pos.bits),
            dyn_num(FmbIds::FOCUS_POS_SLOT, pos.slot),
        ]);
        format!(
            "SENDJ {} FM.UI.RecruitmentFocusItemReference {pairs} {rec}",
            FmbIds::FOCUS_POSITION_TOGGLE
        )
    }

    #[test]
    fn create_focus_unticks_any_position_and_toggles_each_pitch_cell_once() {
        let mut client = FmbClient::new(focus_creation_mock(), Lang::En);
        let dc = FmbIds::focus_position("DC", true).unwrap();
        let ml_oop = FmbIds::focus_position("ML", false).unwrap();
        let mut steps = Vec::new();
        let req = focus_request(false, vec![dc, ml_oop, dc]);
        let made = client.create_focus(&req, |s| steps.push(s.to_string())).unwrap();
        assert_eq!(made.id, 2);
        assert_eq!(steps, ["Age and ability", "Areas", "Positions", "Confirming"]);

        let pairs = FmbIds::focus_pairs(BridgeContext { manager: 10, team: 20 }, -1);
        let sent = &client.transport().sent;
        let at = |needle: &str| sent.iter().position(|c| c == needle).unwrap_or_else(|| panic!("missing {needle}: {sent:?}"));
        let any_off = at(&format!(
            "WRITE FM.UI.RecruitmentFocusItemReference|{pairs}|{} [\"System.Boolean\",\"False\"]",
            FmbIds::FOCUS_ANY_POSITION
        ));
        let first = at(&toggle_line(&pairs, dc));
        let second = at(&toggle_line(&pairs, ml_oop));
        let area = at(&format!("SENDJ {} FM.UI.RecruitmentFocusItemReference {pairs} null", FmbIds::FOCUS_ADD_AREA));
        let name = sent
            .iter()
            .position(|c| c.starts_with("WRITE ") && c.contains(&format!("|{} ", FmbIds::FOCUS_NAME)))
            .unwrap();
        assert!(area < any_off && any_off < first && first < second && second < name, "{sent:?}");
        let toggles = sent
            .iter()
            .filter(|c| c.starts_with(&format!("SENDJ {} ", FmbIds::FOCUS_POSITION_TOGGLE)))
            .count();
        assert_eq!(toggles, 2, "the duplicate DC cell is toggled once: {sent:?}");
    }

    #[test]
    fn create_focus_any_position_writes_the_flag_and_sends_no_toggle() {
        for (any, positions) in [
            (true, vec![FmbIds::focus_position("DC", true).unwrap()]),
            (false, vec![]),
        ] {
            let mut client = FmbClient::new(focus_creation_mock(), Lang::En);
            client.create_focus(&focus_request(any, positions), |_| {}).unwrap();
            let pairs = FmbIds::focus_pairs(BridgeContext { manager: 10, team: 20 }, -1);
            let sent = &client.transport().sent;
            assert!(
                sent.contains(&format!(
                    "WRITE FM.UI.RecruitmentFocusItemReference|{pairs}|{} [\"System.Boolean\",\"True\"]",
                    FmbIds::FOCUS_ANY_POSITION
                )),
                "{sent:?}"
            );
            assert!(
                sent.iter().all(|c| !c.starts_with(&format!("SENDJ {} ", FmbIds::FOCUS_POSITION_TOGGLE))),
                "{sent:?}"
            );
        }
    }

    #[test]
    fn area_catalog_lists_named_continents_then_regions_and_skips_unknown_ids() {
        let known = |id: i64| match id {
            83_886_080 => Some("\\u0001AgAA\\u0002Africa\\u0001"),
            83_886_082 => Some("\\u0001AgAA\\u0002Europe\\u0001"),
            318_767_104 => Some("Africa"),
            318_767_110 => Some("Middle East"),
            _ => None,
        };
        let reads = std::rc::Rc::new(std::cell::Cell::new(0));
        let counter = reads.clone();
        let mock = MockTransport::new(move |cmd, _| {
            assert!(cmd.starts_with("READ "), "area names are read-only: {cmd}");
            counter.set(counter.get() + 1);
            let replies: Vec<String> = cmd["READ ".len()..]
                .split(";;")
                .map(|req| {
                    assert!(req.contains(&format!("|{}", FmbIds::PROP_NAME)), "{req}");
                    let id: i64 = req
                        .split("1685218662=")
                        .nth(1)
                        .and_then(|r| r.split('|').next())
                        .and_then(|i| i.parse().ok())
                        .unwrap();
                    known(id).map_or("null".to_string(), |n| format!("\"{n}\""))
                })
                .collect();
            Ok(format!("OK {}", replies.join("\x1e")))
        });
        let mut client = FmbClient::new(mock, Lang::En);
        let areas = client.area_catalog().unwrap();
        let got: Vec<(i64, &str)> = areas.iter().map(|a| (a.id, a.label.as_str())).collect();
        assert_eq!(
            got,
            [
                (83_886_080, "Africa"),
                (83_886_082, "Europe"),
                (318_767_104, "Africa"),
                (318_767_110, "Middle East"),
            ]
        );
        assert_eq!(reads.get(), 2, "64 ids are read in two chunks of at most 60");
    }

    #[test]
    fn delete_focus_sends_the_remove_event_with_the_focus_id() {
        let mock = MockTransport::new(|cmd, _| {
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            Ok("OK".into())
        });
        let mut client = FmbClient::new(mock, Lang::En);
        client.delete_focus(7).unwrap();
        let info = FmbIds::focus_info_pairs(BridgeContext { manager: 10, team: 20 });
        assert_eq!(
            client.transport().sent.last().unwrap(),
            &format!("SENDJ 53 FM.UI.ScoutingInfoReference {info} [\"SI.Core.DynamicNumber\",\"7\"]")
        );
    }

    #[test]
    fn create_focus_steps_stars_adds_areas_and_confirms() {
        let mut ca_level = 14i64; // starts at 2.0 stars -> target 3.0 stars = 16 (2 up steps)
        let mut pa_level = 18i64; // starts at 4.0 stars -> target 3.5 stars = 17 (1 down step)
        let mut confirmed = false;

        let mock = MockTransport::new(move |cmd, _| {
            if cmd == "REFS" {
                return Ok("OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into());
            }
            if cmd.contains(&FmbIds::FOCUS_AREAS.to_string()) {
                return Ok("OK []".into());
            }
            if cmd.contains(&FmbIds::FOCUS_LIST.to_string()) {
                let list = if confirmed {
                    json!([
                        ["FM.UI.RecruitmentFocusItemReference", { "pairs": [[FmbIds::FOCUS_ID, 1]] }],
                        ["FM.UI.RecruitmentFocusItemReference", { "pairs": [[FmbIds::FOCUS_ID, 2]] }],
                    ])
                } else {
                    json!([
                        ["FM.UI.RecruitmentFocusItemReference", { "pairs": [[FmbIds::FOCUS_ID, 1]] }],
                    ])
                };
                return Ok(format!("OK {list}"));
            }
            if cmd.contains(&format!("|{}", FmbIds::FOCUS_NAME)) && cmd.starts_with("READ ") {
                return Ok(if confirmed {
                    "OK \"Existing\"\x1e\"U21 South America\"".into()
                } else {
                    "OK \"Existing\"".into()
                });
            }
            if cmd.contains(&format!("|{}", FmbIds::FOCUS_CA)) {
                let rec = json!({ "entries": [[FmbIds::FOCUS_LEVEL, "SI.Core.DynamicNumber", ca_level.to_string()]] });
                return Ok(format!("OK {rec}"));
            }
            if cmd.contains(&format!("|{}", FmbIds::FOCUS_PA)) {
                let rec = json!({ "entries": [[FmbIds::FOCUS_LEVEL, "SI.Core.DynamicNumber", pa_level.to_string()]] });
                return Ok(format!("OK {rec}"));
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::FOCUS_CA_STEP)) {
                if cmd.ends_with("\"1\"]") { ca_level += 1; } else { ca_level -= 1; }
                return Ok("OK".into());
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::FOCUS_PA_STEP)) {
                if cmd.ends_with("\"1\"]") { pa_level += 1; } else { pa_level -= 1; }
                return Ok("OK".into());
            }
            if cmd.starts_with(&format!("SENDJ {} ", FmbIds::FOCUS_CONFIRM)) {
                confirmed = true;
                return Ok("OK".into());
            }
            if cmd.starts_with("WRITE ") || cmd.starts_with("SENDJ ") {
                return Ok("OK".into());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let mut client = FmbClient::new(mock, Lang::En);
        let req = BridgeFocusRequest {
            name: "U21 South America Wonderkids Extra Long Title".into(),
            age_min: 16,
            age_max: 21,
            ca_stars: 3.0,
            pa_stars: 3.5,
            areas: vec![BridgeFocusArea {
                id: FmbIds::focus_nation(1651),
                label: "Brazil".into(),
            }],
            any_position: true,
            ..Default::default()
        };
        let made = client.create_focus(&req, |_| {}).unwrap();
        assert_eq!(made.id, 2);
        assert_eq!(made.name, "U21 South America");
        // Verify name was truncated to 25 chars when written.
        assert!(client
            .transport()
            .sent
            .iter()
            .any(|c| c.contains("\"U21 South America Wonderk\"")));
    }

    #[test]
    fn create_focus_refuses_when_half_created_areas_exist() {
        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            "OK [[\"SI.Bindable.DynamicReference\",{}]]",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let req = BridgeFocusRequest {
            name: "Test".into(),
            age_min: 18,
            age_max: 23,
            ca_stars: 2.5,
            pa_stars: 4.0,
            areas: vec![],
            ..Default::default()
        };
        let err = client.create_focus(&req, |_| {}).unwrap_err();
        assert!(err.to_string().contains("half-created"));
    }

    #[test]
    fn read_chunks_over_60_and_handles_err_entries() {
        let mut chunk_sizes = Vec::new();
        let sizes_ref = std::rc::Rc::new(std::cell::RefCell::new(Vec::<usize>::new()));
        let sizes_handle = sizes_ref.clone();
        let mock = MockTransport::new(move |cmd, _| {
            assert!(cmd.starts_with("READ "));
            let count = cmd["READ ".len()..].split(";;").count();
            sizes_handle.borrow_mut().push(count);
            let reply = (0..count)
                .map(|i| if i == 1 { "ERR missing".to_string() } else { format!("{i}") })
                .collect::<Vec<_>>()
                .join("\x1e");
            Ok(format!("OK {reply}"))
        });
        let mut client = FmbClient::new(mock, Lang::En);
        let pairs = FmbIds::person_pairs(1);
        let reqs: Vec<(&str, &str, i64)> = (0..65)
            .map(|_| ("PersonReference", pairs.as_str(), FmbIds::PERSON_UNIQUE_ID))
            .collect();
        let vals = client.read(&reqs).unwrap();
        chunk_sizes.extend(sizes_ref.borrow().iter().copied());
        assert_eq!(chunk_sizes, vec![60, 5]);
        assert_eq!(vals.len(), 65);
        assert_eq!(vals[0], Some(json!(0)));
        assert_eq!(vals[1], None);
        assert_eq!(vals[60], Some(json!(0)));
    }

    fn mock_person_reply(name: &str, uniq: i64, age: i64, height: i64) -> String {
        let attr_item = |fm_id: i64, val: i64| {
            json!([
                "SI.Bindable.DynamicReference",
                {
                    "type": "SI.Bindable.DynamicReference",
                    "entries": [
                        [FmbIds::PERSON_ATTR_INFO_BOX, "SI.Bindable.DynamicReference", {
                            "type": "SI.Bindable.DynamicReference",
                            "entries": [[FmbIds::PERSON_ATTR_ID, "SI.Core.DynamicNumber", fm_id.to_string()]]
                        }],
                        [FmbIds::PERSON_ATTR_VAL_BOX, "SI.Bindable.DynamicReference", {
                            "type": "SI.Bindable.DynamicReference",
                            "entries": [[FmbIds::PERSON_ATTR_VAL, "SI.Core.DynamicNumber", val.to_string()]]
                        }],
                    ]
                }
            ])
        };
        let pos_item = |bit: u64, rating: i64| {
            json!([
                "SI.Bindable.DynamicReference",
                {
                    "type": "SI.Bindable.DynamicReference",
                    "entries": [
                        [FmbIds::PERSON_POS_BIT, "SI.Core.DynamicNumber", bit.to_string()],
                        [FmbIds::KEY_NUMBER, "SI.Core.DynamicNumber", rating.to_string()],
                    ]
                }
            ])
        };
        let foot_rec = json!({
            "type": "SI.Bindable.DynamicReference",
            "entries": [
                [FmbIds::PERSON_FOOT_LEFT, "SI.Core.DynamicNumber", "12"],
                [FmbIds::PERSON_FOOT_RIGHT, "SI.Core.DynamicNumber", "18"],
            ]
        });
        let positions = json!([pos_item(1_024, 20)]);
        let phys = json!([attr_item(42, 15), attr_item(39, 14)]);
        let tech = json!([attr_item(18, 17), attr_item(23, 16)]);
        format!(
            "\"\\u0001c\\u0002{name}\\u0001\"\x1e{uniq}\x1e{age}\x1e{height}\x1e{foot_rec}\x1e{positions}\x1e{phys}\x1e{tech}\x1e[]\x1e[]\x1e[]"
        )
    }

    #[test]
    fn read_persons_dedups_parses_and_seeds_cache() {
        let reply = format!(
            "OK {}\x1e{}",
            mock_person_reply("Rodrigo Mora", 77001, 18, 168),
            mock_person_reply("Geovany Quenda", 77002, 18, 172),
        );
        let mock = MockTransport::from_replies(vec![&reply]);
        let mut client = FmbClient::new(mock, Lang::En);

        let live = client
            .read_persons(&[101, 101, 0, 102], Some("FC Porto"))
            .unwrap();
        assert_eq!(live.len(), 2);
        assert_eq!(live[0].person_id, 101);
        assert_eq!(live[0].player.name, "Rodrigo Mora");
        assert_eq!(live[0].player.club.as_deref(), Some("FC Porto"));
        assert_eq!(live[0].player.attr(Attr::Pas), Some(17.0));
        assert_eq!(live[1].person_id, 102);
        assert_eq!(live[1].player.uniq.as_deref(), Some("77002"));

        assert_eq!(client.person_id_cache().get("77001"), Some(&101));
        assert_eq!(client.person_id_cache().get("77002"), Some(&102));

        // Only one batched READ for 2 deduplicated players (22 properties).
        assert_eq!(client.transport().sent.len(), 1);
        assert_eq!(
            client.transport().sent[0]["READ ".len()..]
                .split(";;")
                .count(),
            22
        );
        assert!(client.read_persons(&[], None).unwrap().is_empty());
    }

    #[test]
    fn refresh_players_by_uniq_warm_cache_issues_zero_writes() {
        let reply = format!(
            "OK {}\x1e{}",
            mock_person_reply("Player One", 1001, 21, 180),
            mock_person_reply("Player Two", 1002, 22, 182),
        );
        let mock = MockTransport::new(move |cmd, _| {
            assert!(
                !cmd.starts_with("WRITE ") && !cmd.starts_with("SENDJ "),
                "warm cache refresh must not issue WRITE/SENDJ: {cmd}"
            );
            if cmd.starts_with("READ ") {
                return Ok(reply.clone());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });
        let mut client = FmbClient::new(mock, Lang::En);
        client.seed_person_ids(&HashMap::from([
            ("1001".to_string(), 501),
            ("1002".to_string(), 502),
        ]));

        let targets = vec![
            ShortlistEntry { name: "Player One".into(), uniq: Some("1001".into()), ..Default::default() },
            ShortlistEntry { name: "Player Two".into(), uniq: Some("1002".into()), ..Default::default() },
        ];
        let res = client.refresh_players_by_uniq(&targets, true, |_| {}).unwrap();
        assert_eq!(res.refreshed.len(), 2);
        assert!(res.missing.is_empty());
        assert_eq!(res.search_lookups, 0);
        assert_eq!(res.person_ids.get("1001"), Some(&501));
        assert_eq!(res.person_ids.get("1002"), Some(&502));
        assert_eq!(client.transport().sent.len(), 1);
        assert!(client.transport().sent[0].starts_with("READ "));
    }

    #[test]
    fn refresh_players_by_uniq_without_lookup_never_writes() {
        let reply = format!("OK {}", mock_person_reply("Cached Star", 1001, 20, 179));
        let mock = MockTransport::new(move |cmd, _| {
            assert!(
                !cmd.starts_with("WRITE ") && !cmd.starts_with("SENDJ "),
                "refresh without search lookup must not write: {cmd}"
            );
            if cmd.starts_with("READ ") {
                return Ok(reply.clone());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });
        let mut client = FmbClient::new(mock, Lang::En);
        client.seed_person_ids(&HashMap::from([("1001".to_string(), 501)]));

        let targets = vec![
            ShortlistEntry { name: "Cached Star".into(), uniq: Some("1001".into()), ..Default::default() },
            ShortlistEntry { name: "Uncached Prospect".into(), uniq: Some("2002".into()), ..Default::default() },
            ShortlistEntry { name: "No Uniq".into(), uniq: Some("   ".into()), ..Default::default() },
        ];
        let res = client.refresh_players_by_uniq(&targets, false, |_| {}).unwrap();
        assert_eq!(res.refreshed.len(), 1);
        assert_eq!(res.refreshed[0].person_id, 501);
        assert_eq!(res.missing, vec!["Uncached Prospect", "No Uniq"]);
        assert_eq!(res.search_lookups, 0);
        assert!(client
            .transport()
            .sent
            .iter()
            .all(|c| !c.starts_with("WRITE ")));
    }

    #[test]
    fn refresh_players_by_uniq_falls_back_to_find_person_and_batches_read() {
        let search_hits = json!([
            ["FM.UI.SearchResultReference", person_ref(610)],
            ["FM.UI.SearchResultReference", person_ref(611)],
        ]);
        let mut lookup_idx = 0usize;
        let read_reply = format!(
            "OK {}\x1e{}",
            mock_person_reply("Cached Hero", 1001, 23, 183),
            mock_person_reply("Found Gem", 2002, 19, 177),
        );
        let mock = MockTransport::new(move |cmd, _| {
            if cmd.starts_with("WRITE FM.UI.SearchReference") {
                lookup_idx += 1;
                return Ok("OK".into());
            }
            if cmd.starts_with("READ FM.UI.SearchReference") {
                if lookup_idx == 1 {
                    return Ok(format!("OK {search_hits}"));
                }
                return Ok("OK []".into());
            }
            if cmd.contains(&FmbIds::SEARCH_UNIQUE_ID.to_string()) && cmd.contains("PersonReference|") && !cmd.contains(&FmbIds::PERSON_NAME.to_string()) {
                return Ok("OK 9999\x1e2002".into());
            }
            if cmd.starts_with("READ FM.UI.PersonReference|")
                && cmd.contains(&FmbIds::PERSON_NAME.to_string())
            {
                return Ok(read_reply.clone());
            }
            Err(BridgeError::Protocol(format!("unhandled: {cmd}")))
        });

        let mut client = FmbClient::new(mock, Lang::En);
        client.seed_person_ids(&HashMap::from([("1001".to_string(), 501)]));

        let targets = vec![
            ShortlistEntry { name: "Cached Hero".into(), uniq: Some("1001".into()), ..Default::default() },
            ShortlistEntry { name: "Found Gem".into(), uniq: Some("2002".into()), ..Default::default() },
            ShortlistEntry { name: "Ghost Player".into(), uniq: Some("3003".into()), ..Default::default() },
            ShortlistEntry { name: "No Uniq".into(), uniq: None, ..Default::default() },
        ];
        let res = client.refresh_players_by_uniq(&targets, true, |_| {}).unwrap();
        assert_eq!(res.refreshed.len(), 2);
        assert_eq!(res.refreshed[0].person_id, 501);
        assert_eq!(res.refreshed[1].person_id, 611);
        assert_eq!(res.missing, vec!["Ghost Player", "No Uniq"]);
        assert_eq!(res.search_lookups, 2);
        // Both search result candidates (9999 -> 610 and 2002 -> 611) were cached!
        assert_eq!(res.person_ids.get("9999"), Some(&610));
        assert_eq!(res.person_ids.get("2002"), Some(&611));
        assert_eq!(
            client
                .transport()
                .sent
                .iter()
                .filter(|c| c.starts_with("READ FM.UI.PersonReference|")
                    && c.contains(&FmbIds::PERSON_NAME.to_string()))
                .count(),
            1
        );
    }

    #[test]
    fn next_opponent_seeds_person_id_cache() {
        let fixture = json!({
            "type": "FM.UI.FixtureReference",
            "pairs": [
                [FmbIds::FIXTURE_US, 20],
                [FmbIds::FIXTURE_OPP, 99],
            ]
        });
        let opp_players = json!([
            ["FM.UI.PersonReference", person_ref(801)],
            ["FM.UI.PersonReference", person_ref(802)],
        ]);
        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.CalendarReference=1214805357=10;1415930221=20",
            &format!("OK {fixture}"),
            &format!("OK \"\\u0001x\\u0002Opponent FC\\u0001\"\x1e{opp_players}"),
            "OK 55501\x1e55502",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let opp = client.next_opponent().unwrap().unwrap();
        assert_eq!(opp.uniqs, vec!["55501", "55502"]);
        assert_eq!(client.person_id_cache().get("55501"), Some(&801));
        assert_eq!(client.person_id_cache().get("55502"), Some(&802));
    }

    #[test]
    fn probe_and_read_player_search_screen_are_read_only() {
        let tap_payload_1 = json!([
            ["FM.UI.SearchResultReference", person_ref(901)],
            ["FM.UI.TeamReference", { "type": "FM.UI.TeamReference", "pairs": [[FmbIds::KEY_PERSON_ID, 20]] }],
        ]);
        let tap_payload_2 = json!({
            "type": "SI.Bindable.DynamicReference",
            "entries": [
                [FmbIds::KEY_PERSON, "FM.UI.PersonReference", person_ref(902)],
                [FmbIds::KEY_PERSON_ID, "SI.Core.DynamicNumber", "901"],
            ]
        });
        let tap_reply = format!(
            "OK FM.UI.SearchReference|p|1\t12:00:00\t{tap_payload_1}\x1eFM.UI.PlayerSearchReference|p|2\t12:00:01\t{tap_payload_2}"
        );
        let read_reply = format!(
            "OK {}\x1e{}",
            mock_person_reply("Search Star A", 8801, 20, 181),
            mock_person_reply("Search Star B", 8802, 21, 184),
        );

        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.SearchReference=825307168=98",
            &tap_reply,
            "OK session=1 FM.UI.SearchReference=825307168=98",
            &tap_reply,
            &read_reply,
        ]);
        let mut client = FmbClient::new(mock, Lang::En);

        let probe = client.probe_player_search_screen().unwrap();
        assert_eq!(probe.candidate_person_ids, vec![901, 902]);
        assert!(probe.refs_raw.contains("SearchReference"));

        let screen = client.read_player_search_screen().unwrap();
        assert_eq!(screen.players.len(), 2);
        assert_eq!(screen.players[0].person_id, 901);
        assert_eq!(screen.players[0].player.name, "Search Star A");
        assert_eq!(screen.players[1].person_id, 902);
        assert_eq!(screen.person_ids.get("8801"), Some(&901));
        assert_eq!(screen.person_ids.get("8802"), Some(&902));
        assert!(!screen.raw_source.is_empty());

        for cmd in &client.transport().sent {
            assert!(
                !cmd.starts_with("WRITE") && !cmd.starts_with("SENDJ"),
                "search screen probe/read must be read-only, saw: {cmd}"
            );
        }

        // Empty TAP -> clear localized BridgeError::State (EN + PT).
        let mock_en = MockTransport::from_replies(vec!["OK session=1", "OK "]);
        let mut client_en = FmbClient::new(mock_en, Lang::En);
        let err_en = client_en.read_player_search_screen().unwrap_err();
        assert!(matches!(err_en, BridgeError::State(_)));
        assert!(err_en.to_string().contains("Player Search"));
        assert!(err_en.to_string().contains("fmb probe-search"));

        let mock_pt = MockTransport::from_replies(vec!["OK session=1", "OK "]);
        let mut client_pt = FmbClient::new(mock_pt, Lang::Pt);
        let err_pt = client_pt.read_player_search_screen().unwrap_err();
        assert!(matches!(err_pt, BridgeError::State(_)));
        assert!(err_pt.to_string().contains("Pesquisa"));
        assert!(err_pt.to_string().contains("fmb probe-search"));
    }

    #[test]
    fn training_pair_builders_match_verified_formats() {
        let c = BridgeContext {
            manager: 100,
            team: 200,
        };
        assert_eq!(
            FmbIds::player_training_pairs(c, 555),
            "825307168=77;1198877028=1;1348620377=100;1348825715=555;1416196963=1"
        );
        assert_eq!(
            FmbIds::mentoring_group_pairs(c, 2),
            "825307168=65;1198877028=1;1769566810=200;1835493732=2"
        );
        assert_eq!(
            FmbIds::calendar_training_pairs(c),
            "825241632=1;825307168=9;1198877028=1;1214805357=100;1415930221=200"
        );
    }

    #[test]
    fn training_guards_refuse_invalid_ids_without_sending() {
        let valid_ctx = BridgeContext {
            manager: 10,
            team: 20,
        };
        let zero_team = BridgeContext {
            manager: 10,
            team: 0,
        };
        let zero_mgr = BridgeContext {
            manager: 0,
            team: 20,
        };

        let mut client = FmbClient::new(MockTransport::from_replies(vec![]), Lang::En);

        // person_id <= 0 MUST refuse before sending any PlayerTrainingReference command.
        for bad_pid in [0, -1, -99] {
            assert!(matches!(
                client.set_player_focus(valid_ctx, bad_pid, 13, "Chance Conversion"),
                Err(BridgeError::State(_))
            ));
            assert!(matches!(
                client.set_player_oop_training(valid_ctx, bad_pid, -11, "Central Midfielder"),
                Err(BridgeError::State(_))
            ));
            assert!(matches!(
                client.set_player_intensity(valid_ctx, bad_pid, TrainingIntensity::Double, 10),
                Err(BridgeError::State(_))
            ));
            assert!(matches!(
                client.set_player_position_role(valid_ctx, bad_pid, 1024, 32, "Central Midfielder"),
                Err(BridgeError::State(_))
            ));
        }

        // team <= 0 or manager <= 0 on PlayerTrainingReference must also refuse.
        assert!(matches!(
            client.set_player_focus(zero_team, 501, 13, "Chance Conversion"),
            Err(BridgeError::State(_))
        ));
        assert!(matches!(
            client.set_player_intensity(zero_mgr, 501, TrainingIntensity::Normal, 10),
            Err(BridgeError::State(_))
        ));
        assert!(matches!(
            client.create_mentoring_group(zero_team, 1, "Unit", &[501, 502, 503]),
            Err(BridgeError::State(_))
        ));
        assert!(matches!(
            client.delete_mentoring_group(zero_team, 1),
            Err(BridgeError::State(_))
        ));
        assert!(
            client.transport().sent.is_empty(),
            "zero commands may be sent when guard fails: {:?}",
            client.transport().sent
        );
    }

    #[test]
    fn rest_intensity_read_fallback_and_apply() {
        let rest_list = json!([
            ["SI.Bindable.DynamicReference", {
                "type": "SI.Bindable.DynamicReference",
                "entries": [
                    [FmbIds::TR_KEY_REST_TIER, "SI.Core.DynamicNumber", "0"],
                    [FmbIds::TR_KEY_REST_VAL, "SI.Bindable.DynamicReference", {
                        "type": "SI.Bindable.DynamicReference",
                        "entries": [
                            [FmbIds::KEY_NUMBER, "SI.Core.DynamicNumber", "0"],
                            [FmbIds::KEY_PAYLOAD, "System.String", "No pitch or gym work"]
                        ]
                    }]
                ]
            }],
            ["SI.Bindable.DynamicReference", {
                "type": "SI.Bindable.DynamicReference",
                "entries": [
                    [FmbIds::TR_KEY_REST_TIER, "SI.Core.DynamicNumber", "4"],
                    [FmbIds::TR_KEY_REST_VAL, "SI.Bindable.DynamicReference", {
                        "type": "SI.Bindable.DynamicReference",
                        "entries": [
                            [FmbIds::KEY_NUMBER, "SI.Core.DynamicNumber", "3"],
                            [FmbIds::KEY_PAYLOAD, "System.String", "Double Intensity"]
                        ]
                    }]
                ]
            }]
        ]);

        // READAT auto returns ERR -> falls back to plain READ.
        let mock_read = MockTransport::from_replies(vec![
            "ERR unsupported",
            &format!("OK {rest_list}"),
        ]);
        let mut client = FmbClient::new(mock_read, Lang::En);
        let c = BridgeContext {
            manager: 10,
            team: 20,
        };
        let rows = client.read_rest_conditions(c).unwrap();
        assert_eq!(
            rows,
            vec![
                (0, 0, "No pitch or gym work".to_string()),
                (4, 3, "Double Intensity".to_string()),
            ]
        );
        assert!(client.transport().sent[0].starts_with("READAT auto "));
        assert!(client.transport().sent[1].starts_with("READ "));

        // Apply rest intensity rules.
        // Live read fails (READAT and READ both ERR), so every rule is written.
        let mock_write = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            "ERR unsupported",
            "ERR unsupported",
            "OK",
            "OK",
        ]);
        let mut client_w = FmbClient::new(mock_write, Lang::En);
        let rules = vec![
            RestConditionRule {
                tier: 0,
                intensity_id: 0,
                intensity_label: "No pitch or gym work",
                reason: String::new(),
            },
            RestConditionRule {
                tier: 4,
                intensity_id: 3,
                intensity_label: "Double Intensity",
                reason: String::new(),
            },
        ];
        let summary = client_w.apply_rest_intensity(&rules).unwrap();
        assert_eq!(summary.applied, 2);
        assert_eq!(summary.skipped, 0);
        let sent = &client_w.transport().sent;
        assert!(sent[3].starts_with(&format!(
            "SENDJ {} FM.UI.TeamTrainingReference ",
            FmbIds::TR_EV_SET_REST_INTENSITY
        )));
        assert!(sent[4].contains("\"Double Intensity\""));

        // Tiers already set in FM are not rewritten: only the changed tier-4 rule is sent.
        let mock_skip = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &format!("OK {rest_list}"),
            "OK",
        ]);
        let mut client_s = FmbClient::new(mock_skip, Lang::En);
        let skip_rules = vec![
            RestConditionRule {
                tier: 0,
                intensity_id: 0,
                intensity_label: "No pitch or gym work",
                reason: String::new(),
            },
            RestConditionRule {
                tier: 4,
                intensity_id: 2,
                intensity_label: "Single Intensity",
                reason: String::new(),
            },
        ];
        let summary = client_s.apply_rest_intensity(&skip_rules).unwrap();
        assert_eq!(summary.applied, 2);
        let sends: Vec<&String> = client_s
            .transport()
            .sent
            .iter()
            .filter(|c| c.starts_with("SENDJ "))
            .collect();
        assert_eq!(sends.len(), 1);
        assert!(sends[0].contains("\"Single Intensity\""));
    }

    #[test]
    fn coach_assignments_read_and_apply() {
        let cat_entry = |can: bool, assigned: bool, internal_id: i64, cat_id: i32, stars: i32| {
            dyn_ref(vec![
                dyn_bool(FmbIds::TR_KEY_COACH_CAN, can),
                dyn_bool(FmbIds::TR_KEY_COACH_ASSIGNED, assigned),
                dyn_entry(
                    FmbIds::TR_KEY_COACH_TARGET,
                    "SI.Bindable.DynamicReference",
                    dyn_ref(vec![
                        dyn_num(FmbIds::TR_KEY_COACH_INTERNAL_ID, internal_id),
                        dyn_num(FmbIds::TR_KEY_COACH_CAT_ID, cat_id),
                    ]),
                ),
                dyn_entry(
                    FmbIds::TR_KEY_COACH_RATING,
                    "SI.Bindable.DynamicReference",
                    dyn_ref(vec![dyn_num(FmbIds::TR_KEY_COACH_RATING_CUR, stars)]),
                ),
            ])
        };

        let mut coach_entries = vec![dyn_entry(
            FmbIds::TR_KEY_COACH_PERSON,
            FmbIds::REF_PERSON,
            person_ref(701),
        )];
        for &(cat_id, cat_key) in &FmbIds::TR_COACH_CAT_KEYS {
            coach_entries.push(dyn_entry(
                cat_key,
                "SI.Bindable.DynamicReference",
                cat_entry(cat_id >= 4, cat_id == 4, 8801, cat_id, 8 + cat_id),
            ));
        }

        let workload_entries: Vec<Value> = FmbIds::TR_COACH_CAT_KEYS
            .iter()
            .map(|&(cat_id, cat_key)| dyn_num(cat_key, cat_id + 1))
            .collect();
        let best_entries: Vec<Value> = FmbIds::TR_COACH_CAT_KEYS
            .iter()
            .map(|&(_cat_id, cat_key)| dyn_num(cat_key, 9))
            .collect();

        let coach_prop = dyn_ref(vec![
            dyn_entry(
                FmbIds::TR_KEY_COACH_LIST,
                "System.Collections.Generic.List`1",
                json!([["SI.Bindable.DynamicReference", dyn_ref(coach_entries)]]),
            ),
            dyn_entry(
                FmbIds::TR_KEY_COACH_WORKLOADS,
                "SI.Bindable.DynamicReference",
                dyn_ref(workload_entries),
            ),
            dyn_entry(
                FmbIds::TR_KEY_COACH_BEST_STARS,
                "SI.Bindable.DynamicReference",
                dyn_ref(best_entries),
            ),
        ]);

        let mock = MockTransport::from_replies(vec![
            &format!("OK {coach_prop}"),
            "OK \"\\u0001x\\u0002Carlos Queiroz\\u0001\"",
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            "OK",
            "OK",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let c = BridgeContext {
            manager: 10,
            team: 20,
        };
        let live = client.read_coach_assignments(c).unwrap();
        assert_eq!(live.coaches.len(), 1);
        assert_eq!(live.coaches[0].person_id, 701);
        assert_eq!(live.coaches[0].internal_id, 8801);
        assert_eq!(live.coaches[0].name, "Carlos Queiroz");
        assert_eq!(live.coaches[0].categories.len(), 9);
        assert!(live.coaches[0].categories[4].is_assigned);
        assert_eq!(live.workloads.len(), 9);
        assert_eq!(live.best_stars.len(), 9);

        let plan = CoachAssignmentPlan {
            changes: vec![
                crate::types::CoachCategoryChange {
                    coach_internal_id: 8801,
                    coach_name: "Carlos Queiroz".into(),
                    cat_id: 4,
                    assign: false,
                },
                crate::types::CoachCategoryChange {
                    coach_internal_id: 8801,
                    coach_name: "Carlos Queiroz".into(),
                    cat_id: 5,
                    assign: true,
                },
            ],
            ..Default::default()
        };
        let summary = client.apply_coach_assignments(&plan).unwrap();
        assert_eq!(summary.applied, 2);
        let sent = &client.transport().sent;
        assert!(sent[3].starts_with(&format!("SENDJ {} FM.UI.TeamTrainingReference ", FmbIds::TR_EV_UNASSIGN_COACH)));
        assert!(sent[4].starts_with(&format!("SENDJ {} FM.UI.TeamTrainingReference ", FmbIds::TR_EV_ASSIGN_COACH)));
    }

    #[test]
    fn mentoring_groups_delete_descending_and_create() {
        let mg_list = dyn_ref(vec![dyn_entry(
            FmbIds::TR_KEY_MG_LIST,
            "System.Collections.Generic.List`1",
            json!([
                [FmbIds::REF_MENTORING_GROUP, {
                    "type": FmbIds::REF_MENTORING_GROUP,
                    "pairs": [[FmbIds::PAIR_MG_GROUP_KEY, 1]]
                }],
                [FmbIds::REF_MENTORING_GROUP, {
                    "type": FmbIds::REF_MENTORING_GROUP,
                    "pairs": [[FmbIds::PAIR_MG_GROUP_KEY, 3]]
                }],
            ]),
        )]);
        let players_list = json!([
            ["FM.UI.PersonReference", person_ref(501)],
            ["FM.UI.PersonReference", person_ref(502)],
            ["FM.UI.PersonReference", person_ref(503)],
        ]);
        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &format!("OK {players_list}"),
            "OK 1001\x1e1002\x1e1003",
            &format!("OK {mg_list}"),
            "OK", // delete 3
            "OK", // delete 1
            "OK", // add
            "OK", // edit
            "OK", // rename
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let groups = vec![
            MentoringGroupRec {
                name: "Defenders".into(),
                unit: "DEF",
                members: vec![
                    crate::types::MentoringMember {
                        player_id: "u1001".into(),
                        player_name: "M".into(),
                        is_mentor: true,
                        age: 29,
                        prof: Some(18),
                        det: Some(16),
                    },
                    crate::types::MentoringMember {
                        player_id: "u1002".into(),
                        player_name: "Y1".into(),
                        is_mentor: false,
                        age: 18,
                        prof: None,
                        det: None,
                    },
                    crate::types::MentoringMember {
                        player_id: "u1003".into(),
                        player_name: "Y2".into(),
                        is_mentor: false,
                        age: 19,
                        prof: None,
                        det: None,
                    },
                ],
                reason: String::new(),
            },
            MentoringGroupRec {
                name: "TooSmall".into(),
                unit: "MID",
                members: vec![crate::types::MentoringMember {
                    player_id: "u1001".into(),
                    player_name: "M".into(),
                    is_mentor: true,
                    age: 29,
                    prof: None,
                    det: None,
                }],
                reason: String::new(),
            },
        ];

        let summary = client.apply_mentoring_groups(&groups, &[]).unwrap();
        assert_eq!(summary.applied, 1);
        assert_eq!(summary.skipped, 1);
        let sent = &client.transport().sent;
        // Deletes 3 before 1 (descending order).
        assert_eq!(
            sent[4],
            format!(
                "SENDJ {} FM.UI.TeamTrainingReference {} [\"SI.Core.DynamicNumber\",\"3\"]",
                FmbIds::TR_EV_MENTORING_DELETE,
                FmbIds::training_pairs(BridgeContext { manager: 10, team: 20 })
            )
        );
        assert_eq!(
            sent[5],
            format!(
                "SENDJ {} FM.UI.TeamTrainingReference {} [\"SI.Core.DynamicNumber\",\"1\"]",
                FmbIds::TR_EV_MENTORING_DELETE,
                FmbIds::training_pairs(BridgeContext { manager: 10, team: 20 })
            )
        );
        assert!(sent[6].starts_with(&format!("SENDJ {} FM.UI.TeamTrainingReference ", FmbIds::TR_EV_MENTORING_ADD)));
        assert!(sent[7].starts_with(&format!(
            "SENDJ {} FM.UI.MentoringGroupReference {}",
            FmbIds::MG_EV_EDIT,
            FmbIds::mentoring_group_pairs(BridgeContext { manager: 10, team: 20 }, 1)
        )));
        assert!(sent[8].starts_with(&format!("SENDJ {} FM.UI.MentoringGroupReference ", FmbIds::MG_EV_RENAME)));
    }

    #[test]
    fn mentoring_groups_skip_replace_when_live_groups_match() {
        let refs = |ids: &[i64]| {
            Value::Array(
                ids.iter()
                    .map(|&id| json!(["FM.UI.PersonReference", person_ref(id)]))
                    .collect(),
            )
        };
        let run = |live_reply: String| {
            let mg_list = dyn_ref(vec![dyn_entry(
                FmbIds::TR_KEY_MG_LIST,
                "System.Collections.Generic.List`1",
                json!([[FmbIds::REF_MENTORING_GROUP, {
                    "type": FmbIds::REF_MENTORING_GROUP,
                    "pairs": [[FmbIds::PAIR_MG_GROUP_KEY, 1]]
                }]]),
            )]);
            let mock = MockTransport::from_replies(vec![
                "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
                &format!("OK {}", refs(&[501, 502, 503, 504])),
                "OK 1001\x1e1002\x1e1003\x1e1004",
                &format!("OK {mg_list}"),
                &live_reply,
                "OK", // delete 1
                "OK", // add
                "OK", // edit
                "OK", // rename
            ]);
            let mut client = FmbClient::new(mock, Lang::En);
            let members = ["u1001", "u1002", "u1003"]
                .map(|id| crate::types::MentoringMember {
                    player_id: id.into(),
                    player_name: "P".into(),
                    is_mentor: false,
                    age: 20,
                    prof: None,
                    det: None,
                })
                .to_vec();
            let groups = vec![MentoringGroupRec {
                name: "Defenders".into(),
                unit: "DEF",
                members,
                reason: String::new(),
            }];
            let summary = client.apply_mentoring_groups(&groups, &[]).unwrap();
            let writes = client
                .transport()
                .sent
                .iter()
                .filter(|s| s.starts_with("SENDJ "))
                .count();
            (summary.applied, writes)
        };

        assert_eq!(
            run(format!("OK {}\x1e{}", json!("Defenders"), refs(&[503, 501, 502]))),
            (1, 0),
            "matching live name and member set (in any order) must not be replaced"
        );
        assert_eq!(
            run(format!("OK {}\x1e{}", json!("Midfielders"), refs(&[503, 501, 502]))),
            (1, 4),
            "renamed live group must be recreated"
        );
        assert_eq!(
            run(format!("OK {}\x1e{}", json!("Defenders"), refs(&[501, 502, 504]))),
            (1, 4),
            "changed live member set must be recreated"
        );
        assert_eq!(
            run("OK ERR\x1eERR".into()),
            (1, 4),
            "unreadable live group must fall back to delete + recreate"
        );
    }

    #[test]
    fn calendar_read_and_apply_handles_u32_high_event_ids_and_match_days() {
        let slot = |idx: i32, can_edit: bool, sess: Option<i32>, name: &str, has_match_team: bool| {
            let mut entries = vec![
                dyn_num(FmbIds::CAL_KEY_SLOT_IDX, idx),
                dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, can_edit),
                dyn_str(FmbIds::CAL_KEY_SESSION_NAME, name),
                dyn_num(FmbIds::CAL_KEY_CAT_ID, 0),
            ];
            if let Some(sid) = sess {
                entries.push(dyn_num(FmbIds::CAL_KEY_SESSION_ID, sid));
            }
            if has_match_team {
                entries.push(dyn_entry(
                    FmbIds::CAL_KEY_MATCH_TEAM,
                    FmbIds::REF_TEAM,
                    team_ref(99),
                ));
            }
            json!(["SI.Bindable.DynamicReference", dyn_ref(entries)])
        };
        let cal_days = json!([
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_str(FmbIds::CAL_KEY_DATE, "2026-09-07"),
                dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Monday"),
                dyn_entry(FmbIds::CAL_KEY_SLOTS, "System.Collections.Generic.List`1", json!([
                    slot(0, true, Some(300), "Rest", false),
                    slot(1, true, Some(200), "Individual Development", false),
                    slot(2, false, Some(300), "Rest", false),
                ])),
            ])],
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_str(FmbIds::CAL_KEY_DATE, "2026-09-08"),
                dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Tuesday"),
                dyn_entry(FmbIds::CAL_KEY_SLOTS, "System.Collections.Generic.List`1", json!([
                    slot(0, false, None, "Match vs Porto", true),
                    slot(1, false, Some(300), "Rest", false),
                    slot(2, false, Some(300), "Rest", false),
                ])),
            ])],
        ]);

        let mock = MockTransport::from_replies(vec![
            &format!("OK {cal_days}"),
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            "OK", // begin
            "OK", // select
            "OK", // confirm (3824478846 > i32::MAX)
            "OK", // commit (4108082463 > i32::MAX)
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let c = BridgeContext {
            manager: 10,
            team: 20,
        };
        let days = client.read_training_calendar(c).unwrap();
        assert_eq!(days.len(), 2);
        assert!(!days[0].is_match_day);
        assert!(days[1].is_match_day);

        let summary = client
            .apply_calendar_edits(
                &[CalendarSlotEdit {
                    date: "2026-09-07".into(),
                    slot_idx: 0,
                    current_session_id: 300,
                    new_session_id: 1,
                }],
                |_| {},
            )
            .unwrap();
        assert_eq!(summary.applied, 1);
        let sent = &client.transport().sent;
        assert!(sent[2].starts_with(&format!("SENDJ {} ", FmbIds::CAL_EV_BEGIN_WEEK_EDIT)));
        assert!(sent[3].starts_with(&format!("SENDJ {} ", FmbIds::CAL_EV_SELECT_SESSION)));
        assert!(sent[4].starts_with("SENDJ 3824478846 "));
        assert!(sent[5].starts_with("SENDJ 4108082463 "));

        // Empty calendar (both READAT auto and fallback READ) -> bilingual BridgeError::State.
        let mock_empty = MockTransport::from_replies(vec!["OK []", "OK []"]);
        let mut client_empty = FmbClient::new(mock_empty, Lang::Pt);
        let err = client_empty.read_training_calendar(c).unwrap_err();
        assert!(matches!(err, BridgeError::State(_)));
        assert!(err.to_string().contains("Calendário"));
    }

    #[test]
    fn individual_training_mutates_in_place_and_skips_unchanged_or_missing() {
        let focus_rec = dyn_ref(vec![
            dyn_entry(
                FmbIds::PT_KEY_FOCUS_CUR,
                "SI.Bindable.DynamicReference",
                dyn_ref(vec![
                    dyn_num(FmbIds::KEY_NUMBER, -1),
                    dyn_str(FmbIds::KEY_PAYLOAD, "None"),
                ]),
            ),
            dyn_entry(
                FmbIds::PT_KEY_CTX,
                "SI.Bindable.DynamicReference",
                dyn_ref(vec![
                    dyn_entry(
                        FmbIds::REF_TEAM_TRAINING_TEAM,
                        "SI.Bindable.DynamicReference",
                        dyn_ref(vec![dyn_num(FmbIds::KEY_PERSON_ID, 20)]),
                    ),
                    dyn_entry(
                        FmbIds::PT_KEY_STAFF,
                        "SI.Bindable.DynamicReference",
                        dyn_ref(vec![dyn_num(FmbIds::KEY_PERSON_ID, 777)]),
                    ),
                ]),
            ),
        ]);
        let oop_rec = dyn_ref(vec![dyn_entry(
            FmbIds::PT_KEY_OOP_CUR,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![
                dyn_num(FmbIds::KEY_NUMBER, -11),
                dyn_str(FmbIds::KEY_PAYLOAD, "Central Midfielder"),
            ]),
        )]);
        let pos_rec = dyn_ref(vec![dyn_entry(
            FmbIds::PT_KEY_POS_CUR,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![
                dyn_str(FmbIds::KEY_PAYLOAD, "Playing Position"),
                dyn_entry(
                    FmbIds::KEY_NUMBER,
                    "SI.Bindable.DynamicReference",
                    dyn_ref(vec![
                        dyn_num(FmbIds::PT_KEY_POS_BIT, 1024),
                        dyn_str(FmbIds::KEY_PAYLOAD, "Central Midfielder"),
                        dyn_num(FmbIds::KEY_NUMBER, 1_048_576),
                    ]),
                ),
            ]),
        )]);

        let players_list = json!([["FM.UI.PersonReference", person_ref(501)]]);
        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &format!("OK {players_list}"),
            "OK 1001",
            // One batched READ: focus, OOP, position in that order.
            &format!("OK {focus_rec}\x1e{oop_rec}\x1e{pos_rec}"),
            "OK", // focus changed (-1 -> 13)
            // oop already -11 -> no SENDJ!
            "OK", // pos/role changed (b2b)
            "OK", // intensity sent with extracted staff_id 777
        ]);

        let mut client = FmbClient::new(mock, Lang::En);
        let squad = vec![
            make_player("p1", "1001", "Mid Star", Foot::R, &[]),
            make_player("p2", "9999", "Missing Player", Foot::R, &[]),
        ];
        let recs = vec![
            IndividualTrainingRec {
                player_id: "p1".into(),
                player_name: "Mid Star".into(),
                is_starter: true,
                slot_code: "MCL".into(),
                ip_role_id: "b2b",
                oop_role_id: "cm_oop",
                oop_training_id: -11,
                oop_training_label: "Central Midfielder",
                focus_id: 13,
                focus_en: "Chance Conversion",
                focus_pt: "Finalização de Oportunidades",
                weak_attrs: vec![],
                intensity: TrainingIntensity::Double,
                reason: String::new(),
            },
            IndividualTrainingRec {
                player_id: "p2".into(),
                player_name: "Missing Player".into(),
                is_starter: false,
                slot_code: "GK".into(),
                ip_role_id: "gk_ip",
                oop_role_id: "gk_oop",
                oop_training_id: 50,
                oop_training_label: "None",
                focus_id: -1,
                focus_en: "None",
                focus_pt: "Nenhum",
                weak_attrs: vec![],
                intensity: TrainingIntensity::Automatic,
                reason: String::new(),
            },
        ];

        let summary = client.apply_individual_training(&recs, &squad, |_| {}).unwrap();
        assert_eq!(summary.applied, 1);
        assert_eq!(summary.skipped, 1);
        let sent = &client.transport().sent;
        // OOP was already -11 -> not sent.
        assert!(sent.iter().all(|c| !c.starts_with(&format!("SENDJ {} ", FmbIds::TR_EV_PLAYER_OOP))));
        // Focus preserves PT_KEY_CTX in-place.
        let focus_send = sent
            .iter()
            .find(|c| c.starts_with(&format!("SENDJ {} ", FmbIds::TR_EV_PLAYER_FOCUS)))
            .unwrap();
        assert!(focus_send.contains("1702257780") && focus_send.contains("\"Chance Conversion\""));
        // Pos uses base MC (1024, not MCL) + b2b bits (65536).
        let pos_send = sent
            .iter()
            .find(|c| c.starts_with(&format!("SENDJ {} ", FmbIds::TR_EV_PLAYER_POS)))
            .unwrap();
        assert!(pos_send.contains("\"1024\"") && pos_send.contains("\"65536\""));
        // Intensity uses extracted staff_id 777 and 5-entry DynamicReference.
        let int_send = sent
            .iter()
            .find(|c| c.starts_with(&format!("SENDJ {} ", FmbIds::TR_EV_PLAYER_INTENSITY)))
            .unwrap();
        assert!(int_send.contains("777") && int_send.contains("\"Double Intensity\""));
    }

    #[test]
    fn individual_training_skips_writes_when_all_props_match() {
        let focus_rec = dyn_ref(vec![dyn_entry(
            FmbIds::PT_KEY_FOCUS_CUR,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![dyn_num(FmbIds::KEY_NUMBER, 13)]),
        )]);
        let oop_rec = dyn_ref(vec![dyn_entry(
            FmbIds::PT_KEY_OOP_CUR,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![dyn_num(FmbIds::KEY_NUMBER, -11)]),
        )]);
        let pos_rec = dyn_ref(vec![dyn_entry(
            FmbIds::PT_KEY_POS_CUR,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![
                dyn_str(FmbIds::KEY_PAYLOAD, "Playing Position"),
                dyn_entry(
                    FmbIds::KEY_NUMBER,
                    "SI.Bindable.DynamicReference",
                    dyn_ref(vec![
                        dyn_num(FmbIds::PT_KEY_POS_BIT, 1024),
                        dyn_str(FmbIds::KEY_PAYLOAD, "Central Midfielder"),
                        dyn_num(FmbIds::KEY_NUMBER, 65536),
                    ]),
                ),
            ]),
        )]);
        let players_list = json!([["FM.UI.PersonReference", person_ref(501)]]);
        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &format!("OK {players_list}"),
            "OK 1001",
            &format!("OK {focus_rec}\x1e{oop_rec}\x1e{pos_rec}"),
            "OK", // only intensity is written
        ]);

        let mut client = FmbClient::new(mock, Lang::En);
        let squad = vec![make_player("p1", "1001", "Mid Star", Foot::R, &[])];
        let recs = vec![IndividualTrainingRec {
            player_id: "p1".into(),
            player_name: "Mid Star".into(),
            is_starter: true,
            slot_code: "MCL".into(),
            ip_role_id: "b2b",
            oop_role_id: "cm_oop",
            oop_training_id: -11,
            oop_training_label: "Central Midfielder",
            focus_id: 13,
            focus_en: "Chance Conversion",
            focus_pt: "Finalização de Oportunidades",
            weak_attrs: vec![],
            intensity: TrainingIntensity::Double,
            reason: String::new(),
        }];

        let summary = client
            .apply_individual_training(&recs, &squad, |_| {})
            .unwrap();
        assert_eq!(summary.applied, 1);
        let sent = &client.transport().sent;
        let training_reads = sent
            .iter()
            .filter(|c| c.starts_with("READ ") && c.contains("PlayerTrainingReference|"))
            .count();
        assert_eq!(training_reads, 1);
        let writes: Vec<&String> = sent.iter().filter(|c| c.starts_with("SENDJ ")).collect();
        assert_eq!(writes.len(), 1);
        assert!(writes[0].starts_with(&format!("SENDJ {} ", FmbIds::TR_EV_PLAYER_INTENSITY)));
    }

    #[test]
    fn calendar_fallback_reads_overview_and_ignores_match_prep_and_review_names() {
        let slot = |idx: i32, can_edit: bool, sid: i32, name: &str| {
            json!(["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_num(FmbIds::CAL_KEY_SLOT_IDX, idx),
                dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, can_edit),
                dyn_num(FmbIds::CAL_KEY_SESSION_ID, sid),
                dyn_str(FmbIds::CAL_KEY_SESSION_NAME, name),
                dyn_num(FmbIds::CAL_KEY_CAT_ID, 1),
            ])])
        };
        let mon = dyn_ref(vec![
            dyn_str(FmbIds::CAL_KEY_DATE, "2026-09-14"),
            dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Monday"),
            dyn_entry(FmbIds::CAL_KEY_SLOTS, "System.Collections.Generic.List`1", json!([
                slot(0, true, 109, "Match Preparation"),
                slot(1, true, 106, "Match Review"),
                slot(2, false, 300, "Rest"),
            ])),
        ]);
        let tue = dyn_ref(vec![
            dyn_str(FmbIds::CAL_KEY_DATE, "2026-09-15"),
            dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Tuesday"),
            dyn_entry(FmbIds::CAL_KEY_SLOTS, "System.Collections.Generic.List`1", json!([
                json!(["SI.Bindable.DynamicReference", dyn_ref(vec![
                    dyn_num(FmbIds::CAL_KEY_SLOT_IDX, 0),
                    dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, false),
                    dyn_num(FmbIds::CAL_KEY_SLOT_KIND, FmbIds::CAL_SLOT_KIND_MATCH),
                    dyn_str(FmbIds::CAL_KEY_SESSION_NAME, "Premier League"),
                ])]),
            ])),
        ]);
        let weeks_overview = json!([
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_str(FmbIds::CAL_WEEK_KEY_START_DATE, "2026-09-14"),
                dyn_entry(FmbIds::CAL_WEEK_DAY_KEYS[0], "SI.Bindable.DynamicReference", mon),
                dyn_entry(FmbIds::CAL_WEEK_DAY_KEYS[1], "SI.Bindable.DynamicReference", tue),
            ])]
        ]);

        let mock = MockTransport::from_replies(vec![
            "OK []",
            &format!("OK {weeks_overview}"),
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let c = BridgeContext { manager: 10, team: 20 };
        let days = client.read_training_calendar(c).unwrap();
        assert_eq!(days.len(), 2);
        assert_eq!(days[0].date, "2026-09-14");
        assert!(!days[0].is_match_day, "Match Preparation/Review must NOT mark day as match day");
        assert!(days[1].is_match_day, "CAL_SLOT_KIND_MATCH (1001) must mark day as match day");
        assert!(client.transport().sent[0].starts_with("READAT auto "));
        assert!(client.transport().sent[1].contains(&FmbIds::CAL_PROP_WEEKS_OVERVIEW.to_string()));
    }

    #[test]
    fn apply_calendar_edits_retries_unconfirmed_slot_once() {
        let day_with_slot0 = |sid: i32| {
            json!([
                ["SI.Bindable.DynamicReference", dyn_ref(vec![
                    dyn_str(FmbIds::CAL_KEY_DATE, "2026-09-07"),
                    dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Monday"),
                    dyn_entry(FmbIds::CAL_KEY_SLOTS, "System.Collections.Generic.List`1", json!([
                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_num(FmbIds::CAL_KEY_SLOT_IDX, 0),
                            dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, true),
                            dyn_num(FmbIds::CAL_KEY_SESSION_ID, sid),
                            dyn_str(FmbIds::CAL_KEY_SESSION_NAME, "Sess"),
                            dyn_num(FmbIds::CAL_KEY_CAT_ID, 0),
                        ])],
                    ])),
                ])]
            ])
        };

        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            "OK", // initial begin
            "OK", // initial select
            "OK", // initial confirm
            "OK", // initial commit
            &format!("OK {}", day_with_slot0(300)), // poll 1 still shows 300!
            &format!("OK {}", day_with_slot0(300)), // poll 2 still shows 300!
            &format!("OK {}", day_with_slot0(300)), // poll 3 still shows 300!
            "OK", // retry begin
            "OK", // retry select
            "OK", // retry confirm
            "OK", // retry commit
            &format!("OK {}", day_with_slot0(1)), // recheck shows 1!
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let summary = client
            .apply_calendar_edits(
                &[CalendarSlotEdit {
                    date: "2026-09-07".into(),
                    slot_idx: 0,
                    current_session_id: 300,
                    new_session_id: 1,
                }],
                |_| {},
            )
            .unwrap();
        assert_eq!(summary.applied, 1);
        assert_eq!(summary.failed, 0);
        let sends: Vec<&String> = client
            .transport()
            .sent
            .iter()
            .filter(|s| s.starts_with("SENDJ "))
            .collect();
        assert_eq!(sends.len(), 8, "expected initial 4 + retry 4 SENDJs: {sends:?}");
    }

    #[test]
    fn apply_calendar_edits_stops_polling_once_slot_confirmed() {
        let day_with_slot0 = |sid: i32| {
            json!([[
                "SI.Bindable.DynamicReference",
                dyn_ref(vec![
                    dyn_str(FmbIds::CAL_KEY_DATE, "2026-09-07"),
                    dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Monday"),
                    dyn_entry(
                        FmbIds::CAL_KEY_SLOTS,
                        "System.Collections.Generic.List`1",
                        json!([[
                            "SI.Bindable.DynamicReference",
                            dyn_ref(vec![
                                dyn_num(FmbIds::CAL_KEY_SLOT_IDX, 0),
                                dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, true),
                                dyn_num(FmbIds::CAL_KEY_SESSION_ID, sid),
                                dyn_str(FmbIds::CAL_KEY_SESSION_NAME, "Sess"),
                                dyn_num(FmbIds::CAL_KEY_CAT_ID, 0),
                            ])
                        ],])
                    ),
                ])
            ]])
        };

        // Poll 1 still shows 300, poll 2 shows 1: no retry, so exactly 4 SENDJs.
        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            "OK",
            "OK",
            "OK",
            "OK",
            &format!("OK {}", day_with_slot0(300)),
            &format!("OK {}", day_with_slot0(1)),
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let summary = client
            .apply_calendar_edits(
                &[CalendarSlotEdit {
                    date: "2026-09-07".into(),
                    slot_idx: 0,
                    current_session_id: 300,
                    new_session_id: 1,
                }],
                |_| {},
            )
            .unwrap();
        assert_eq!(summary.applied, 1);
        assert_eq!(summary.failed, 0);
        let sends = client
            .transport()
            .sent
            .iter()
            .filter(|s| s.starts_with("SENDJ "))
            .count();
        assert_eq!(sends, 4);
    }

    #[test]
    fn read_fm_schedules_parses_custom_first_then_builtin_and_skips_actions() {
        let sched_desc = |is_custom: bool, cat_id: i64, match_var: i64, sub_var: i64, uid: i64, name: &str| {
            dyn_ref(vec![
                dyn_num(FmbIds::SCHED_KEY_TYPE, 0),
                dyn_bool(FmbIds::SCHED_KEY_IS_CUSTOM, is_custom),
                dyn_num(FmbIds::SCHED_KEY_BUILTIN_CAT, cat_id),
                dyn_num(FmbIds::SCHED_KEY_MATCH_COUNT, match_var),
                dyn_num(FmbIds::SCHED_KEY_SUB_VARIANT, sub_var),
                dyn_num(FmbIds::SCHED_KEY_UID, uid),
                dyn_entry(FmbIds::SCHED_KEY_DESC, "null", Value::Null),
                dyn_str(FmbIds::SCHED_KEY_NAME, name),
            ])
        };

        let raw_list = json!([
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                    dyn_str(FmbIds::KEY_PAYLOAD, "Attacking"),
                    dyn_num(FmbIds::KEY_NUMBER, 1),
                ])),
                dyn_entry(FmbIds::SCHED_KEY_CHILDREN, "System.Collections.Generic.List`1", json!([
                    ["SI.Bindable.DynamicReference", dyn_ref(vec![
                        dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_str(FmbIds::KEY_PAYLOAD, "Direct Counter-Attack"),
                            dyn_num(FmbIds::KEY_NUMBER, 10),
                        ])),
                        dyn_entry(FmbIds::SCHED_KEY_CHILDREN, "System.Collections.Generic.List`1", json!([
                            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                                dyn_str(FmbIds::KEY_PAYLOAD, "1 match"),
                                dyn_entry(FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", sched_desc(false, 1, 1, 0, 1001, "1 match")),
                            ])],
                        ])),
                    ])],
                ])),
            ])],
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                    dyn_str(FmbIds::KEY_PAYLOAD, "Custom Schedules"),
                    dyn_num(FmbIds::KEY_NUMBER, 7),
                ])),
                dyn_entry(FmbIds::SCHED_KEY_CHILDREN, "System.Collections.Generic.List`1", json!([
                    ["SI.Bindable.DynamicReference", dyn_ref(vec![
                        dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_str(FmbIds::KEY_PAYLOAD, "Load"),
                        ])),
                    ])],
                    ["SI.Bindable.DynamicReference", dyn_ref(vec![
                        dyn_str(FmbIds::KEY_PAYLOAD, "My Meta Schedule"),
                        dyn_entry(FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", sched_desc(true, 0, 1, 0, 9001, "My Meta Schedule")),
                    ])],
                ])),
            ])],
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                    dyn_str(FmbIds::KEY_PAYLOAD, "Delete Schedule"),
                    dyn_num(FmbIds::KEY_NUMBER, -1),
                ])),
            ])],
        ]);

        let mock = MockTransport::from_replies(vec![&format!("OK {raw_list}")]);
        let mut client = FmbClient::new(mock, Lang::En);
        let c = BridgeContext { manager: 10, team: 20 };
        assert_eq!(
            FmbIds::custom_schedule_pairs(c),
            "825307168=26;1198877028=1;1214805357=10;1415930221=20"
        );
        assert_eq!(
            FmbIds::calendar_general_pairs(c),
            "825241632=0;825307168=9;1198877028=1;1214805357=10;1415930221=20"
        );

        let schedules = client.read_fm_schedules(c).unwrap();
        assert_eq!(schedules.len(), 2);
        // Custom comes first even though it appeared after built-in in the raw list.
        assert!(schedules[0].is_custom);
        assert_eq!(schedules[0].uid, 9001);
        assert_eq!(schedules[0].name, "My Meta Schedule");
        assert!(!schedules[1].is_custom);
        assert_eq!(schedules[1].uid, 1001);
        assert_eq!(schedules[1].name, "Direct Counter-Attack (1 match)");
    }

    #[test]
    fn calendar_week_schedule_record_matches_verified_shape() {
        let sched = BridgeFmSchedule {
            uid: 9001,
            name: "My Meta Schedule".into(),
            category: "Custom Schedules".into(),
            is_custom: true,
            builtin_cat_id: 0,
            match_variant: 1,
            sub_variant: 2,
            description: Some("Ignored in payload".into()),
        };
        let rec = calendar_week_schedule_record("2026-08-10", &sched, None);
        assert_eq!(
            FmbIds::CAL_KEY_DATE,
            1_131_498_817
        );
        let entries = rec.get("entries").unwrap().as_array().unwrap();
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0], json!([1131498817, "FM.GamePlugin.GameDate", "2026-08-10"]));
        assert_eq!(entries[2], json!([1698255955, "null", null]));
        let desc = FmbClient::<MockTransport>::field(Some(&rec), FmbIds::CAL_SCHED_KEY_DESCRIPTOR);
        assert_eq!(
            FmbClient::<MockTransport>::bool_val(FmbClient::<MockTransport>::field(desc, FmbIds::SCHED_KEY_IS_CUSTOM)),
            Some(true)
        );
        assert_eq!(
            FmbClient::<MockTransport>::num_i64(FmbClient::<MockTransport>::field(desc, FmbIds::SCHED_KEY_UID)),
            Some(9001)
        );
        assert_eq!(
            FmbClient::<MockTransport>::field(desc, FmbIds::SCHED_KEY_DESC),
            Some(&Value::Null)
        );
    }

    #[test]
    fn read_season_fixtures_parses_months_fixtures_comps_and_dedups() {
        let months = json!([
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_str(FmbIds::KEY_PAYLOAD, "July 2026"),
                dyn_num(FmbIds::KEY_NUMBER, 0),
            ])],
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_str(FmbIds::KEY_PAYLOAD, "August 2026"),
                dyn_num(FmbIds::KEY_NUMBER, 1),
            ])],
        ]);
        let overview = json!([
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_str(FmbIds::CAL_WEEK_KEY_START_DATE, "2026-07-06"),
                dyn_entry(FmbIds::CAL_WEEK_DAY_KEYS[0], "SI.Bindable.DynamicReference", dyn_ref(vec![
                    dyn_str(FmbIds::CAL_KEY_DATE, "2026-07-08"),
                    dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Wednesday"),
                    dyn_entry(FmbIds::CAL_KEY_SLOTS, "System.Collections.Generic.List`1", json!([
                        ["SI.Bindable.DynamicReference", dyn_ref(vec![
                            dyn_num(FmbIds::CAL_KEY_SLOT_IDX, 0),
                            dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, true),
                            dyn_num(FmbIds::CAL_KEY_SESSION_ID, 300),
                            dyn_str(FmbIds::CAL_KEY_SESSION_NAME, "Rest"),
                        ])],
                    ])),
                ])),
            ])]
        ]);
        let fx_ref = |fid: i64, home: i64, away: i64| {
            json!([
                "FM.UI.FixtureReference",
                {
                    "type": "FM.UI.FixtureReference",
                    "pairs": [
                        [FmbIds::PAIR_TYPE_KEY, 35],
                        [FmbIds::PAIR_SESSION_KEY, 1],
                        [FmbIds::KEY_PERSON_ID, fid],
                        [FmbIds::FIXTURE_US, home],
                        [FmbIds::FIXTURE_OPP, away],
                    ]
                }
            ])
        };
        let comp_ref = |cid: i64| {
            json!({
                "type": FmbIds::REF_COMP,
                "pairs": [
                    [FmbIds::PAIR_TYPE_KEY, FmbIds::PAIR_TYPE_PERSON_OR_TEAM],
                    [FmbIds::PAIR_SESSION_KEY, FmbIds::PAIR_SESSION_DEFAULT],
                    [FmbIds::KEY_PERSON_ID, cid],
                ]
            })
        };
        let fx_list = json!([
            fx_ref(1, 20, 99),
            fx_ref(2, 20, 100),
            fx_ref(3, 20, 99), // duplicate (same date + teams as #1)
        ]);

        let mock = MockTransport::from_replies(vec![
            &format!("OK {months}\x1e{overview}"),
            &format!("OK {fx_list}"),
            &format!(
                "OK \"2026-11-21\"\x1e{}\x1e\"2026-07-18\"\x1e{}\x1e\"2026-11-21\"\x1e{}",
                comp_ref(50),
                comp_ref(51),
                comp_ref(50),
            ),
            "OK \"\\u0001x\\u0002Premier League\\u0001\"\x1e\"Club Friendly\"",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let c = BridgeContext { manager: 10, team: 20 };
        let scan = client.read_season_fixtures(c).unwrap();
        assert_eq!(scan.current_date, "2026-07-08");
        assert_eq!(scan.season_months, vec!["July 2026", "August 2026"]);
        assert_eq!(scan.fixtures.len(), 2);
        // Sorted chronologically: 2026-07-18 friendly before 2026-11-21 league.
        assert_eq!(scan.fixtures[0].date, "2026-07-18");
        assert!(scan.fixtures[0].is_friendly);
        assert_eq!(scan.fixtures[0].comp_name, "Club Friendly");
        assert_eq!(scan.fixtures[1].date, "2026-11-21");
        assert!(!scan.fixtures[1].is_friendly);
        assert_eq!(scan.fixtures[1].comp_name, "Premier League");
        // Span >= 90 days (126 days) -> is_complete = true even with 2 fixtures.
        assert!(scan.is_complete);
    }

    /// Fake FM for whole-week schedule applies: answers `TREE` week reads from `weeks`
    /// (`monday -> (in_horizon, editable, schedule uid)`, training under manager control when
    /// `manager_ctrl`) and applies `CAL_EV_CONFIRM_SCHEDULE` unless the week is in `ignored`.
    fn fake_fm_weeks(
        weeks: HashMap<&'static str, (bool, bool, i64)>,
        ignored: &'static [&'static str],
        manager_ctrl: bool,
    ) -> MockTransport {
        let state = std::rc::Rc::new(std::cell::RefCell::new(weeks));
        MockTransport::new(move |cmd, _| {
            if cmd == "REFS" {
                return Ok(
                    "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20".into(),
                );
            }
            if let Some(spec) = cmd.strip_prefix("TREE ") {
                let spec: Value = serde_json::from_str(spec).unwrap();
                let nodes: Vec<String> = spec["nodes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|node| {
                        let monday = node["set"][2][1][1].as_str().unwrap();
                        let Some(&(in_horizon, editable, uid)) = state.borrow().get(monday) else {
                            return "[null,null,null,null,null,null,null]".to_string();
                        };
                        if !in_horizon {
                            return "[null,null,null,null,null,null,null]".to_string();
                        }
                        json!([
                            dyn_ref(vec![]),
                            monday,
                            if editable { "True" } else { "False" },
                            uid.to_string(),
                            if uid == 0 { String::new() } else { format!("Schedule {uid}") },
                            dyn_ref(vec![dyn_bool(FmbIds::CAL_SCHED_KEY_MANAGER_CTRL, manager_ctrl)]),
                            { "type": "FM.UI.CalendarReference", "pairs": [[825241632, 1], [825307168, 9]] },
                        ])
                        .to_string()
                    })
                    .collect();
                return Ok(format!("OK {}", nodes.join("\u{1e}")));
            }
            if let Some(rest) =
                cmd.strip_prefix(&format!("SENDJ {} ", FmbIds::CAL_EV_CONFIRM_SCHEDULE))
            {
                let payload: Value =
                    serde_json::from_str(rest.splitn(3, ' ').nth(2).unwrap()).unwrap();
                let monday = FmbClient::<MockTransport>::text(FmbClient::<MockTransport>::field(
                    Some(&payload),
                    FmbIds::CAL_KEY_DATE,
                ));
                let desc = FmbClient::<MockTransport>::field(
                    Some(&payload),
                    FmbIds::CAL_SCHED_KEY_DESCRIPTOR,
                );
                let uid = FmbClient::<MockTransport>::num_i64(FmbClient::<MockTransport>::field(
                    desc,
                    FmbIds::SCHED_KEY_UID,
                ))
                .unwrap();
                if !ignored.contains(&monday.as_str()) {
                    if let Some(week) = state.borrow_mut().get_mut(monday.as_str()) {
                        week.2 = uid;
                    }
                }
                return Ok("OK".into());
            }
            Err(BridgeError::Transport(format!("unexpected cmd: {cmd}")))
        })
    }

    #[test]
    fn youth_weeks_delegated_to_staff_are_applied_only_for_the_youth_team() {
        let sched = BridgeFmSchedule {
            uid: 7,
            name: "Schedule 7".into(),
            category: "Custom".into(),
            is_custom: true,
            builtin_cat_id: 0,
            match_variant: 0,
            sub_variant: 0,
            description: None,
        };
        let items = vec![("2026-09-07".to_string(), sched)];
        let c = BridgeContext {
            manager: 10,
            team: 20,
        };
        for (team, applied) in [(TrainingTeam::First, 0), (TrainingTeam::Youth, 1)] {
            let weeks = HashMap::from([("2026-09-07", (true, true, 0))]);
            let mut client = FmbClient::new(fake_fm_weeks(weeks, &[], false), Lang::En);
            let mut summary = BridgeSeasonApplySummary::default();
            client
                .apply_native_weeks(c, team, &items, &mut summary, &mut |_| {})
                .unwrap();
            assert_eq!(summary.weeks_applied, applied, "{team:?}");
            let tree_paths_youth = client
                .transport()
                .sent
                .iter()
                .any(|s| s.starts_with("TREE ") && s.contains(FmbIds::TREE_YOUTH_TEAM));
            assert_eq!(tree_paths_youth, team == TrainingTeam::Youth);
        }
    }

    #[test]
    fn youth_week_without_calendar_pairs_is_refused_not_sent_to_the_first_team() {
        let sched = BridgeFmSchedule {
            uid: 7,
            name: "Schedule 7".into(),
            category: "Custom".into(),
            is_custom: true,
            builtin_cat_id: 0,
            match_variant: 0,
            sub_variant: 0,
            description: None,
        };
        let state = LiveTrainingWeek {
            week: BridgeTrainingWeek {
                monday: "2026-09-07".into(),
                in_horizon: true,
                editable: true,
                ..Default::default()
            },
            control: None,
            calendar_pairs: None,
        };
        let c = BridgeContext {
            manager: 10,
            team: 20,
        };
        let weeks = HashMap::new();
        let mut client = FmbClient::new(fake_fm_weeks(weeks, &[], false), Lang::En);
        let err = client
            .send_week_schedule(c, TrainingTeam::Youth, "2026-09-07", &sched, &state)
            .unwrap_err();
        assert!(matches!(err, BridgeError::State(_)), "{err:?}");
        assert!(client.transport().sent.is_empty());
        client
            .send_week_schedule(c, TrainingTeam::First, "2026-09-07", &sched, &state)
            .unwrap();
        assert_eq!(client.transport().sent.len(), 1);
    }

    #[test]
    fn apply_native_weeks_skips_locked_and_set_weeks_and_verifies_each_week() {
        let sched = BridgeFmSchedule {
            uid: 7,
            name: "Schedule 7".into(),
            category: "Custom".into(),
            is_custom: true,
            builtin_cat_id: 0,
            match_variant: 0,
            sub_variant: 0,
            description: None,
        };
        let weeks = HashMap::from([
            ("2026-09-07", (true, true, 0)),   // free: applied
            ("2026-09-14", (true, false, 0)),  // locked
            ("2026-09-21", (true, true, 7)),   // already on the schedule
            ("2026-09-28", (true, true, 3)),   // FM ignores the apply
            ("2026-10-05", (false, false, 0)), // past the horizon
        ]);
        let mut client = FmbClient::new(fake_fm_weeks(weeks, &["2026-09-28"], true), Lang::En);
        let items: Vec<(String, BridgeFmSchedule)> = [
            "2026-09-07",
            "2026-09-14",
            "2026-09-21",
            "2026-09-28",
            "2026-10-05",
        ]
        .iter()
        .map(|m| (m.to_string(), sched.clone()))
        .collect();
        let mut summary = BridgeSeasonApplySummary::default();
        client
            .apply_native_weeks(
                BridgeContext {
                    manager: 10,
                    team: 20,
                },
                TrainingTeam::First,
                &items,
                &mut summary,
                &mut |_| {},
            )
            .unwrap();

        assert_eq!(summary.weeks_applied, 1);
        assert_eq!(summary.weeks_locked, 1);
        assert_eq!(summary.weeks_unchanged, 1);
        assert_eq!(summary.weeks_skipped, 1);
        assert_eq!(
            summary.errors,
            vec!["2026-09-28: expected \"Schedule 7\", found \"Schedule 3\"".to_string()]
        );
        let sends: Vec<&String> = client
            .transport()
            .sent
            .iter()
            .filter(|s| s.starts_with("SENDJ "))
            .collect();
        // One send for the free week, two (first pass + retry) for the ignored one; none for the rest.
        assert_eq!(sends.len(), 3);
        // Sent to the calendar the tree resolved, with FM's own training-control record.
        let control = dyn_ref(vec![dyn_bool(FmbIds::CAL_SCHED_KEY_MANAGER_CTRL, true)]);
        assert!(sends
            .iter()
            .all(|s| s.contains(" FM.UI.CalendarReference 825241632=1;825307168=9 ")));
        assert!(sends.iter().all(|s| s.contains(&control.to_string())));
    }

    #[test]
    fn apply_season_schedules_applies_grid_weeks_inside_the_calendar_window_only() {
        let grid_tpl = TrainingScheduleTemplate {
            id: "preset:meta_nomatch".into(),
            name: "Meta No Match".into(),
            category: "App Meta".into(),
            source: crate::types::ScheduleTemplateSource::AppPreset,
            fm_schedule: None,
            grid: Some([[1, 200, 300]; 7]),
            recommended_mode: Some(crate::types::ScheduleMode::NoMatch),
        };
        let templates = vec![grid_tpl.clone()];
        let weeks = vec![
            SeasonWeekPlan {
                week_start: "2026-09-14".into(),
                week_end: "2026-09-20".into(),
                mode: crate::types::ScheduleMode::NoMatch,
                match_dates: vec![],
                match_labels: vec![],
                template_id: grid_tpl.id.clone(),
                template_name: grid_tpl.name.clone(),
                uses_native_fm_schedule: false,
                is_overridden: false,
            },
            SeasonWeekPlan {
                week_start: "2026-10-05".into(),
                week_end: "2026-10-11".into(),
                mode: crate::types::ScheduleMode::NoMatch,
                match_dates: vec![],
                match_labels: vec![],
                template_id: grid_tpl.id.clone(),
                template_name: grid_tpl.name.clone(),
                uses_native_fm_schedule: false,
                is_overridden: false,
            },
        ];

        let live_days = json!([
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_str(FmbIds::CAL_KEY_DATE, "2026-09-14"),
                dyn_str(FmbIds::CAL_KEY_DAY_NAME, "Monday"),
                dyn_entry(FmbIds::CAL_KEY_SLOTS, "System.Collections.Generic.List`1", json!([
                    ["SI.Bindable.DynamicReference", dyn_ref(vec![
                        dyn_num(FmbIds::CAL_KEY_SLOT_IDX, 0),
                        dyn_bool(FmbIds::CAL_KEY_SLOT_CAN_EDIT, true),
                        dyn_num(FmbIds::CAL_KEY_SESSION_ID, 300),
                        dyn_str(FmbIds::CAL_KEY_SESSION_NAME, "Rest"),
                        dyn_num(FmbIds::CAL_KEY_CAT_ID, 3),
                    ])],
                ])),
            ])],
        ]);

        let mock = MockTransport::from_replies(vec![
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &format!("OK {live_days}"), // pre-read calendar
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20", // apply_calendar_edits ctx
            "OK", // begin
            "OK", // select
            "OK", // confirm
            "OK", // commit
            "OK []", // readback attempt 1
            "OK []", // readback fallback
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let summary = client
            .apply_season_schedules(TrainingTeam::First, &weeks, &templates, |_| {})
            .unwrap();
        assert_eq!(summary.weeks_planned, 2);
        assert_eq!(summary.weeks_applied, 1);
        assert_eq!(summary.weeks_skipped, 1); // 2026-10-05 outside live window
        assert_eq!(summary.slot_edits_applied, 1);
        assert!(summary.errors.is_empty());
    }

    #[test]
    fn load_addon_schedule_record_matches_verified_shape() {
        let entry = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "Gegenpress"),
            dyn_str(FmbIds::FILE_ENTRY_KEY_FOLDER, "C:\\FM27\\schedules"),
        ]);
        let rec = load_addon_schedule_record(402_653_436, &entry);
        let entries = rec.get("entries").unwrap().as_array().unwrap();
        assert_eq!(entries.len(), 9);
        assert_eq!(
            entries[0],
            json!([825_241_632, "SI.Core.DynamicNumber", "0"])
        );
        assert_eq!(
            entries[1],
            json!([
                1_415_930_221,
                "FM.UI.TeamReference",
                {
                    "type": "FM.UI.TeamReference",
                    "pairs": [
                        [825_307_168, 28],
                        [1_198_877_028, 1],
                        [1_685_218_662, 402_653_436]
                    ]
                }
            ])
        );
        assert_eq!(entries[2], json!([809_794_151, "System.String", ""]));
        assert_eq!(
            entries[3],
            json!([1_883_858_041, "SI.Core.DynamicNumber", "0"])
        );
        assert_eq!(
            entries[4],
            json!([1_835_095_914, "SI.Core.DynamicNumber", "0"])
        );
        assert_eq!(
            entries[5],
            json!([1_517_171_530, "SI.Core.DynamicNumber", "-1"])
        );
        assert_eq!(
            entries[6],
            json!([1_634_560_109, "SI.Core.DynamicNumber", "-1"])
        );
        assert_eq!(entries[7], json!([1_886_157_170, "null", null]));
        assert_eq!(
            entries[8],
            json!([1_936_487_524, "SI.Bindable.DynamicReference", entry])
        );
    }

    #[test]
    fn read_fmf_schedule_files_skips_directories_and_uses_fallbacks() {
        let dir_entry = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, true),
            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "Subfolder"),
        ]);
        let file_a = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "Meta Custom"),
            dyn_str(FmbIds::FILE_ENTRY_KEY_FOLDER, "C:\\FM27\\schedules"),
        ]);
        let file_b = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, ""),
            dyn_str(FmbIds::FILE_ENTRY_KEY_DESC, "Fallback Stem"),
        ]);
        let file_c = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
            dyn_str(FmbIds::FILE_ENTRY_KEY_LONG_NAME, "Long Name Fallback"),
        ]);

        let raw_list = json!([
            ["SI.Bindable.DynamicReference", dir_entry],
            ["SI.Bindable.DynamicReference", file_a],
            ["SI.Bindable.DynamicReference", file_b],
            ["SI.Bindable.DynamicReference", file_c],
        ]);
        let mock = MockTransport::from_replies(vec![&format!("OK {raw_list}")]);
        let mut client = FmbClient::new(mock, Lang::En);
        let files = client.read_fmf_schedule_files().unwrap();
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, vec!["Meta Custom", "Fallback Stem", "Long Name Fallback"]);
        assert_eq!(
            client.transport().sent[0],
            "READAT auto FM.UI.ApplicationReference|825307168=5|1383756653"
        );

        let only_dirs = json!([["SI.Bindable.DynamicReference", dir_entry]]);
        let empty_mock = MockTransport::from_replies(vec![&format!("OK {only_dirs}")]);
        let mut empty_client = FmbClient::new(empty_mock, Lang::En);
        let err = empty_client.read_fmf_schedule_files().unwrap_err();
        assert!(err.to_string().contains("Load"));
    }

    #[test]
    fn batch_import_fmf_schedules_rejects_old_plugin_version() {
        let mock = MockTransport::from_replies(vec!["PONG ready", "OK 0.4.2 27.2.1"]);
        let mut client = FmbClient::new(mock, Lang::En);
        let err = client.batch_import_fmf_schedules(None, |_| {}).unwrap_err();
        assert!(err.to_string().contains("0.4.3"), "{err}");
        assert_eq!(client.transport().sent.len(), 2);
    }

    #[test]
    fn batch_import_fmf_schedules_skips_existing_and_imports_remaining() {
        let sched_desc = |is_custom: bool, uid: i64, name: &str| {
            dyn_ref(vec![
                dyn_num(FmbIds::SCHED_KEY_TYPE, 0),
                dyn_bool(FmbIds::SCHED_KEY_IS_CUSTOM, is_custom),
                dyn_num(FmbIds::SCHED_KEY_BUILTIN_CAT, 0),
                dyn_num(FmbIds::SCHED_KEY_MATCH_COUNT, 1),
                dyn_num(FmbIds::SCHED_KEY_SUB_VARIANT, 0),
                dyn_num(FmbIds::SCHED_KEY_UID, uid),
                dyn_entry(FmbIds::SCHED_KEY_DESC, "null", Value::Null),
                dyn_str(FmbIds::SCHED_KEY_NAME, name),
            ])
        };
        let existing_list = json!([
            ["SI.Bindable.DynamicReference", dyn_ref(vec![
                dyn_entry(FmbIds::SCHED_KEY_HEADER, "SI.Bindable.DynamicReference", dyn_ref(vec![
                    dyn_str(FmbIds::KEY_PAYLOAD, "Custom Schedules"),
                    dyn_num(FmbIds::KEY_NUMBER, 7),
                ])),
                dyn_entry(FmbIds::SCHED_KEY_CHILDREN, "System.Collections.Generic.List`1", json!([
                    ["SI.Bindable.DynamicReference", dyn_ref(vec![
                        dyn_str(FmbIds::KEY_PAYLOAD, "Meta Custom"),
                        dyn_entry(FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", sched_desc(true, 9001, "Meta Custom")),
                    ])],
                ])),
            ])],
        ]);
        let dir_entry = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, true),
            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "Archive"),
        ]);
        let fmf_existing = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "meta custom"),
        ]);
        let fmf_new_1 = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "Gegenpress 4231"),
        ]);
        let fmf_new_2 = dyn_ref(vec![
            dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
            dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, "Low Block 541"),
        ]);
        let file_list = json!([
            ["SI.Bindable.DynamicReference", dir_entry],
            ["SI.Bindable.DynamicReference", fmf_existing],
            ["SI.Bindable.DynamicReference", fmf_new_1],
            ["SI.Bindable.DynamicReference", fmf_new_2],
        ]);

        let mock = MockTransport::from_replies(vec![
            "PONG ready",
            "OK 0.4.3 27.2.1",
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &format!("OK {existing_list}"),
            &format!("OK {file_list}"),
            "OK",
            "OK",
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let mut progress = Vec::new();
        let summary = client
            .batch_import_fmf_schedules(None, |msg| progress.push(msg.to_string()))
            .unwrap();
        assert_eq!(summary.found_files, 3);
        assert_eq!(summary.imported, 2);
        assert_eq!(summary.skipped_existing, 1);
        assert_eq!(summary.failed, 0);
        assert_eq!(
            summary.imported_names,
            vec!["Gegenpress 4231".to_string(), "Low Block 541".to_string()]
        );
        assert!(summary.errors.is_empty());
        assert_eq!(progress.len(), 3);

        let sends: Vec<&str> = client
            .transport()
            .sent
            .iter()
            .map(String::as_str)
            .filter(|s| s.starts_with("SENDJ "))
            .collect();
        assert_eq!(sends.len(), 2);
        assert!(sends[0].starts_with("SENDJ 1330932841 FM.UI.ApplicationReference 825307168=5 "));
        assert!(sends[0].contains("Gegenpress 4231"));
        assert!(sends[1].starts_with("SENDJ 1330932841 FM.UI.ApplicationReference 825307168=5 "));
        assert!(sends[1].contains("Low Block 541"));
    }

    #[test]
    fn synthesize_fmf_file_entry_matches_verified_schema() {
        let entry = synthesize_fmf_file_entry("C:/Users/Test/schedules/", "Meta 4231", 63_912_100_000_000);
        assert_eq!(entry.get("type").and_then(Value::as_str), Some("SI.Bindable.DynamicReference"));
        let entries = entry.get("entries").unwrap().as_array().unwrap();
        assert_eq!(entries.len(), 10);
        assert_eq!(entries[0], json!([542_196_834, "System.Boolean", "False"]));
        assert_eq!(entries[1], json!([1_131_498_817, "SI.Core.DateTime", "63912100000000"]));
        assert_eq!(entries[2], json!([1_684_370_275, "System.String", "Meta 4231"]));
        assert_eq!(entries[3], json!([840_966_176, "SI.Core.SmallMessage", "b64:"]));
        assert_eq!(entries[4], json!([1_818_715_758, "System.String", "Meta 4231"]));
        assert_eq!(entries[5], json!([1_129_214_285, "System.String", ""]));
        assert_eq!(entries[6], json!([1_718_052_462, "System.String", "C:/Users/Test/schedules/"]));
        assert_eq!(entries[7], json!([1_094_201_376, "SI.Core.DynamicNumber", "0"]));
        assert_eq!(entries[8], json!([2_037_395_809, "SI.Core.DynamicNumber", "0"]));
        assert_eq!(entries[9], json!([1_851_878_758, "System.String", "Meta 4231"]));
    }

    fn custom_schedules_reply(custom_items: &[(&str, i64)]) -> String {
        let children: Vec<Value> = custom_items
            .iter()
            .map(|(name, uid)| {
                let desc = dyn_ref(vec![
                    dyn_num(FmbIds::SCHED_KEY_TYPE, 0),
                    dyn_bool(FmbIds::SCHED_KEY_IS_CUSTOM, true),
                    dyn_num(FmbIds::SCHED_KEY_BUILTIN_CAT, 0),
                    dyn_num(FmbIds::SCHED_KEY_MATCH_COUNT, 1),
                    dyn_num(FmbIds::SCHED_KEY_SUB_VARIANT, 0),
                    dyn_num(FmbIds::SCHED_KEY_UID, *uid),
                    dyn_entry(FmbIds::SCHED_KEY_DESC, "null", Value::Null),
                    dyn_str(FmbIds::SCHED_KEY_NAME, name),
                ]);
                json!([
                    "SI.Bindable.DynamicReference",
                    dyn_ref(vec![
                        dyn_str(FmbIds::KEY_PAYLOAD, name),
                        dyn_entry(FmbIds::KEY_NUMBER, "SI.Bindable.DynamicReference", desc),
                    ])
                ])
            })
            .collect();
        let list = json!([[
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![
                dyn_entry(
                    FmbIds::SCHED_KEY_HEADER,
                    "SI.Bindable.DynamicReference",
                    dyn_ref(vec![
                        dyn_str(FmbIds::KEY_PAYLOAD, "Custom Schedules"),
                        dyn_num(FmbIds::KEY_NUMBER, 7),
                    ]),
                ),
                dyn_entry(
                    FmbIds::SCHED_KEY_CHILDREN,
                    "System.Collections.Generic.List`1",
                    Value::Array(children),
                ),
            ])
        ]]);
        format!("OK {list}")
    }

    #[test]
    fn batch_import_fmf_schedules_with_fallback_succeeds_when_readback_increases() {
        let before_list = custom_schedules_reply(&[("Meta Custom", 9001)]);
        let after_list = custom_schedules_reply(&[("Meta Custom", 9001), ("Gegenpress 4231", 9002)]);
        let disk_files = vec![
            ("Meta Custom".into(), "C:/FM27/schedules/".into(), 63_912_100_000_000),
            ("Gegenpress 4231".into(), "C:/FM27/schedules/".into(), 63_912_100_001_000),
            ("Low Block 541".into(), "C:/FM27/schedules/".into(), 63_912_100_002_000),
        ];

        let mock = MockTransport::from_replies(vec![
            "PONG ready",
            "OK 0.4.3 27.2.1",
            "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
            &before_list,
            "OK null", // Load dialog closed -> read_fmf_schedule_files returns State error
            "OK",      // SCHED_EV_BEGIN_CUSTOM
            "OK",      // CAL_EV_CONFIRM_SCHEDULE (open Load menu action 10)
            "OK",      // EventLoadAddOn for Gegenpress 4231
            &after_list, // read-back confirms custom count increased (1 -> 2)
            "OK",      // EventLoadAddOn for Low Block 541
        ]);
        let mut client = FmbClient::new(mock, Lang::En);
        let summary = client
            .batch_import_fmf_schedules_with_fallback(&disk_files, None, |_| {})
            .unwrap();
        assert_eq!(summary.found_files, 3);
        assert_eq!(summary.imported, 2);
        assert_eq!(summary.skipped_existing, 1);
        assert_eq!(summary.failed, 0);
        assert_eq!(summary.imported_names, vec!["Gegenpress 4231", "Low Block 541"]);

        let sends: Vec<&str> = client
            .transport()
            .sent
            .iter()
            .map(String::as_str)
            .filter(|s| s.starts_with("SENDJ "))
            .collect();
        assert_eq!(sends.len(), 4);
        assert!(sends[0].starts_with(&format!(
            "SENDJ {} FM.UI.CustomTrainingScheduleReference ",
            FmbIds::SCHED_EV_BEGIN_CUSTOM
        )));
        assert!(sends[0].contains("NullReference"));
        assert!(sends[1].starts_with(&format!(
            "SENDJ {} FM.UI.CustomTrainingScheduleReference ",
            FmbIds::CAL_EV_CONFIRM_SCHEDULE
        )));
        assert!(sends[1].contains("\"1954115685\"") || sends[1].contains("1954115685"));
        assert!(sends[2].starts_with(&format!(
            "SENDJ {} FM.UI.ApplicationReference {} ",
            FmbIds::APP_EV_LOAD_ADDON,
            FmbIds::APP_PAIRS
        )));
        assert!(sends[2].contains("Gegenpress 4231"));
        assert!(sends[3].contains("Low Block 541"));
    }

    #[test]
    fn batch_import_fmf_schedules_with_fallback_aborts_if_readback_does_not_increase() {
        let before_list = custom_schedules_reply(&[("Meta Custom", 9001)]);
        let disk_files = vec![
            ("Gegenpress 4231".into(), "C:/FM27/schedules/".into(), 63_912_100_001_000),
            ("Low Block 541".into(), "C:/FM27/schedules/".into(), 63_912_100_002_000),
        ];

        for (lang, expected_fragment) in [
            (Lang::En, "Training › Schedules › Custom › Load"),
            (Lang::Pt, "Treino › Horários › Personalizado › Carregar"),
        ] {
            let mock = MockTransport::from_replies(vec![
                "PONG ready",
                "OK 0.4.3 27.2.1",
                "OK session=1 FM.UI.TeamTrainingReference=1348620377=10;1416914273=20",
                &before_list,
                "OK null",
                "OK",
                "OK",
                "OK",
                &before_list, // read-back count stayed at 1 -> FM27 ignored fallback
            ]);
            let mut client = FmbClient::new(mock, lang);
            let err = client
                .batch_import_fmf_schedules_with_fallback(&disk_files, None, |_| {})
                .unwrap_err();
            assert!(err.to_string().contains(expected_fragment), "{err}");
            // Must stop after the first file and NOT send the second EventLoadAddOn.
            let addon_sends = client
                .transport()
                .sent
                .iter()
                .filter(|s| s.starts_with(&format!("SENDJ {} ", FmbIds::APP_EV_LOAD_ADDON)))
                .count();
            assert_eq!(addon_sends, 1);
        }
    }

    #[test]
    fn tactical_effectiveness_report_parses_areas_and_strips_links() {
        let pct = |p: i64| json!([FmbIds::TE_KEY_VALUE, "R", {"entries": [[FmbIds::TE_KEY_PCT, "N", p.to_string()]]}]);
        let text = |s: &str| json!([FmbIds::TE_KEY_FEEDBACK, "R", {"entries": [[FmbIds::TE_KEY_TEXT, "S", s]]}]);
        let node = |k: i64, entries: Vec<Value>| json!([k, "R", {"entries": entries}]);
        let mut tu = vec![pct(54), node(FmbIds::TE_KEY_COMPLEXITY, vec![pct(24)])];
        tu.extend(
            FmbIds::TE_TU_AREAS
                .iter()
                .map(|&(id, key)| node(id, vec![pct(if key == "buildup" { 39 } else { 60 })])),
        );
        let root = json!({"entries": [
            pct(53),
            node(FmbIds::TE_KEY_NEXT_MATCH, vec![pct(65), text("We know \u{1}AwAA\u{2}St. Gallen\u{1}'s players.")]),
            node(FmbIds::TE_KEY_ABILITY, vec![pct(55), text("\u{1}AwAA\u{1}")]),
            node(FmbIds::TE_KEY_BUY_IN, vec![pct(45)]),
            node(FmbIds::TE_KEY_TU, tu),
        ]});

        let te = FmbClient::<MockTransport>::parse_tactical_effectiveness(&root).unwrap();
        assert_eq!(
            (
                te.overall,
                te.tactical_understanding,
                te.player_ability,
                te.player_buy_in
            ),
            (53, 54, Some(55), Some(45))
        );
        assert_eq!(
            (te.next_match_info, te.complexity),
            (Some(65), Some(24))
        );
        assert!(te.tu_areas.contains(&("buildup", 39)));
        assert_eq!(
            te.feedback,
            vec!["We know St. Gallen's players.".to_string()]
        );
    }

    #[test]
    fn tactical_effectiveness_skips_missing_areas_and_requires_tu() {
        let pct = |p: i64| json!([FmbIds::TE_KEY_VALUE, "R", {"entries": [[FmbIds::TE_KEY_PCT, "N", p.to_string()]]}]);
        let node = |k: i64, entries: Vec<Value>| json!([k, "R", {"entries": entries}]);
        let parse = |entries: Vec<Value>| {
            FmbClient::<MockTransport>::parse_tactical_effectiveness(&json!({ "entries": entries }))
        };
        let (id, key) = FmbIds::TE_TU_AREAS[0];
        let (other_id, _) = FmbIds::TE_TU_AREAS[1];

        let te = parse(vec![
            pct(53),
            node(FmbIds::TE_KEY_TU, vec![pct(54), node(id, vec![pct(39)]), node(other_id, vec![])]),
        ])
        .unwrap();
        assert_eq!(te.tu_areas, vec![(key, 39)]);
        assert_eq!((te.player_ability, te.complexity), (None, None));

        assert!(parse(vec![pct(53)]).is_none());
        assert!(parse(vec![node(FmbIds::TE_KEY_TU, vec![pct(54)])]).is_none());
        assert!(parse(vec![pct(53), node(FmbIds::TE_KEY_TU, vec![])]).is_none());
    }
}
