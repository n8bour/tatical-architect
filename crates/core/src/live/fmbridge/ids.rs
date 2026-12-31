use super::*;
use crate::types::{
    Attr, BridgeContext, BridgeFocusPosition,
};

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

/// How to read a team instruction: FM's property and its option codes with the app's option index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TacticTiRead {
    pub key: &'static str,
    pub prop: &'static str,
    pub options: &'static [(i64, usize)],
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
    /// Team Instructions › Set For: `True` = Next Match, `False` = All Matches (recorded from
    /// FM's own clicks and sent by the bridge on FM 27.2.1). Only offered on match day; FM itself
    /// puts next-match changes back after the match.
    pub const TACTIC_SET_FOR_NEXT_MATCH: i64 = 1_933_068_080;

    /// Left/right flags added to central positions (`DCL = DC + TACTIC_LEFT`).
    pub const TACTIC_LEFT: u64 = 1_048_576;
    pub const TACTIC_RIGHT: u64 = 2_097_152;

    /// Spare position bits used to break OOP move cycles.
    pub const TACTIC_OOP_SPARE_POSITIONS: [u64; 10] = [
        256, 512, 32, 64, 2048, 4096, 8192, 16384, 1024, 128,
    ];

    /// All 18 mapped FM27 player instructions (`‹` presses from Standard after Revert). Category 9 is
    /// Crossing Strategy: where the player crosses to. The Target Near Post/Centre/Far Post ones are
    /// Attack Box Side in FM (category 15), whose presses are not verified, so they are left for the user to set.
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
        TacticPiSpec { name: "Cross to far post", in_possession: true, category: 9, prev_presses: 4 },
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

    /// Property names and option codes from FM's own enums (`FM.UI.TacticTeamInstructionOptions`), read
    /// live on FM27 27.2.1. Options of FM that the app does not have (one-sided supporting runs,
    /// distribution to the playmaker, both flanks) are not listed.
    pub const TACTIC_TI_READS: &'static [TacticTiRead] = &[
        TacticTiRead { key: "passing", prop: "PassingDirectness", options: &[(1_985_571_685, 0), (1_146_434_657, 1), (1_483_944_022, 2), (2_019_653_698, 3), (1_867_543_624, 4)] },
        TacticTiRead { key: "tempo", prop: "Tempo", options: &[(1_498_756_423, 0), (1_311_996_258, 1), (1_496_610_426, 2), (1_345_339_954, 3), (543_778_113, 4)] },
        TacticTiRead { key: "width", prop: "TacticWidth", options: &[(1_716_541_542, 0), (1_111_652_208, 1), (1_951_095_402, 2), (1_244_744_824, 3), (1_347_573_861, 4)] },
        TacticTiRead { key: "creative", prop: "CreativeFreedom", options: &[(1_752_052_821, 0), (1_934_574_368, 1), (1_297_429_358, 2)] },
        TacticTiRead { key: "att_trans", prop: "AttackingTransition", options: &[(1_450_726_497, 0), (846_284_410, 1), (1_734_436_950, 2)] },
        // FM only has "off" and "Play for Set Pieces".
        TacticTiRead { key: "set_pieces", prop: "StoppageStrategy", options: &[(1_869_829_494, 1), (896_626_297, 2)] },
        TacticTiRead { key: "timewaste", prop: "TimeWasting", options: &[(1_315_850_041, 0), (1_329_030_726, 1), (1_733_973_351, 2)] },
        TacticTiRead { key: "reception", prop: "PassReception", options: &[(1_987_666_283, 0), (1_196_126_273, 1), (1_817_268_034, 2)] },
        TacticTiRead { key: "buildup", prop: "BuildUpStrategy", options: &[(1_365_857_100, 0), (1_732_331_848, 1), (1_702_379_875, 2)] },
        TacticTiRead { key: "goal_kicks", prop: "GoalKicks", options: &[(1_730_167_140, 0), (1_248_478_788, 1), (1_749_839_698, 2)] },
        TacticTiRead { key: "gk_speed", prop: "GoalkeeperDistributionSpeed", options: &[(1_936_095_309, 0), (842_232_368, 1), (1_380_137_303, 2)] },
        TacticTiRead { key: "gk_target", prop: "GoalkeeperDistributionTarget", options: &[(1_097_811_032, 0), (1_732_531_317, 1), (1_398_290_509, 2), (2_001_361_485, 3), (1_362_654_530, 4)] },
        TacticTiRead { key: "support_runs", prop: "SupportingRunsCombined", options: &[(1_985_170_545, 0), (1_951_347_788, 1), (1_447_706_983, 2)] },
        TacticTiRead { key: "dribbling", prop: "Dribbling", options: &[(946_684_999, 0), (1_480_870_768, 1), (1_313_559_094, 2)] },
        TacticTiRead { key: "progress", prop: "ProgressThrough", options: &[(2_001_548_153, 0), (1_800_754_547, 1), (1_465_200_750, 2), (1_299_723_626, 3)] },
        TacticTiRead { key: "patience", prop: "Patience", options: &[(844_190_326, 0), (1_364_668_513, 1), (1_196_903_216, 2)] },
        TacticTiRead { key: "long_shots", prop: "ShotsFromDistance", options: &[(2_021_157_752, 0), (1_951_290_700, 1), (1_799_907_952, 2)] },
        TacticTiRead { key: "crossing", prop: "CrossingStyle", options: &[(542_589_235, 0), (1_817_334_343, 1), (1_850_439_286, 2), (1_649_964_405, 3)] },
        TacticTiRead { key: "loe", prop: "LineOfEngagement", options: &[(927_550_517, 0), (1_196_979_288, 1), (2_033_537_859, 2)] },
        TacticTiRead { key: "dline", prop: "DefensiveLine", options: &[(2_003_456_321, 0), (807_423_041, 1), (894_978_671, 2), (1_329_018_200, 3), (1_735_747_406, 4)] },
        TacticTiRead { key: "trigger", prop: "PressingTrigger", options: &[(1_500_664_391, 0), (1_985_168_495, 1), (1_313_689_463, 2), (2_000_905_329, 3), (1_450_268_022, 4)] },
        TacticTiRead { key: "def_trans", prop: "DefensiveTransition", options: &[(2_001_753_209, 0), (1_396_068_403, 1), (928_473_934, 2)] },
        TacticTiRead { key: "tackling", prop: "Tackling", options: &[(896_480_825, 0), (1_297_249_398, 1), (1_498_428_227, 2)] },
        TacticTiRead { key: "press_trap", prop: "PressingTrap", options: &[(1_870_092_139, 0), (844_782_149, 1), (1_381_658_469, 2)] },
        TacticTiRead { key: "cross_eng", prop: "CrossEngagement", options: &[(1_280_010_857, 0), (1_097_682_775, 1), (1_684_615_797, 2)] },
        TacticTiRead { key: "short_gk", prop: "PreventGKShort", options: &[(1_667_524_405, 0), (1_748_587_383, 1)] },
        TacticTiRead { key: "dl_behaviour", prop: "DefensiveLineBehaviour", options: &[(1_466_132_292, 0), (1_397_124_971, 1), (825_575_765, 2)] },
    ];

    /// Player-instruction categories of a slot (`FM.UI.PlayerInstructionGrouping`).
    pub const TACTIC_PI_CATEGORIES: i64 = 17;
    pub const TACTIC_PI_OOP_CATEGORIES: std::ops::RangeInclusive<i64> = 11..=14;
    /// `FM.UI.PlayerInstruction` by id, under the app's name when it has the instruction.
    pub const TACTIC_PI_NAMES: [&'static str; 43] = [
        "No instruction (role default removed)",
        "Pass it shorter",
        "Pass more direct",
        "Take more risks",
        "Take fewer risks",
        "Cross more often",
        "Cross less often",
        "Cross from deep",
        "Cross from byline",
        "Cross to near post",
        "Cross to far post",
        "Cross to centre",
        "Cross to target forward",
        "Dribble more",
        "Dribble less",
        "Run wide with ball",
        "Cut inside with ball",
        "Hold up ball",
        "Shoot more",
        "Shoot less",
        "Be more expressive",
        "Be more disciplined",
        "Get further forward",
        "Hold position",
        "Roam from position",
        "Stay wider",
        "Sit narrower",
        "Move into channels",
        "Swap position",
        "Press more",
        "Press less",
        "Tackle harder",
        "Ease off tackles",
        "Mark tighter",
        "Mark specific player",
        "Mark specific position",
        "Target Centre",
        "Attack left side of the box",
        "Attack right side of the box",
        "Target Near Post",
        "Target Far Post",
        "Attack the Defensive Line",
        "Arrive Late",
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

    /// Training happiness on `PersonReference`, with FM's reasons as text in the game's language.
    pub const PROP_TRAINING_HAPPINESS: i64 = 1_680_959_284;
    pub const KEY_HAPPINESS_NEGATIVES: i64 = 911_109_461;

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

    /// The plugin takes 1 to 16 nodes per `TREE` command.
    pub const TREE_NODES_PER_CALL: usize = 16;
    pub const TREE_WAIT_MS: u64 = 4_000;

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
