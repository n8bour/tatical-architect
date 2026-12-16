//! FM27 Training Optimizer: verified FM27 session/focus/OOP role constants and
//! pure-Rust planners for weekly schedules, rest/intensity rules, individual training,
//! mentoring groups, live calendar edits, and coaching assignments.

use crate::data::{attr_name, l, role_by_id, ti_val};
use crate::engine::scoring::{slot_score, training_plan};
use crate::types::{
    AdditionalFocusSpec, Attr, AttrLookup, AuditReport, BridgeCalendarDay, BridgeCoachAssignments,
    BridgeCoachEntry, CalendarSlotEdit, CoachAssignmentPlan, CoachCategoryChange,
    IndividualTrainingRec, Lang, MentoringGroupRec, MentoringMember, OptimizedTrainingPlan,
    Player, PosGroup, RestConditionRule, Role, ScheduleMode, SlotAssignment, Tactic,
    TrainingAreaPriority, TrainingIntensity, TrainingSessionSpec, WeeklyDayPlan,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// All 25 FM27 Additional Focus training options (`-1` None, `5..=8` set pieces, `9..=28` outfield/GK).
pub const ADDITIONAL_FOCUSES: &[AdditionalFocusSpec] = &[
    AdditionalFocusSpec {
        id: -1,
        en: "None",
        pt: "Nenhum",
        attrs: &[],
    },
    AdditionalFocusSpec {
        id: 9,
        en: "Quickness",
        pt: "Rapidez",
        attrs: &[Attr::Pac, Attr::Acc],
    },
    AdditionalFocusSpec {
        id: 10,
        en: "Agility and Balance",
        pt: "Agilidade e Equilíbrio",
        attrs: &[Attr::Agi, Attr::Bal],
    },
    AdditionalFocusSpec {
        id: 11,
        en: "Resistance",
        pt: "Resistência Física",
        attrs: &[Attr::Str, Attr::Jum],
    },
    AdditionalFocusSpec {
        id: 12,
        en: "Endurance",
        pt: "Resistência",
        attrs: &[Attr::Sta, Attr::Wor],
    },
    AdditionalFocusSpec {
        id: 13,
        en: "Chance Conversion",
        pt: "Finalização de Oportunidades",
        attrs: &[
            Attr::Fin,
            Attr::Hea,
            Attr::Lon,
            Attr::Tec,
            Attr::Ant,
            Attr::Cmp,
            Attr::Otb,
        ],
    },
    AdditionalFocusSpec {
        id: 14,
        en: "Chance Creation",
        pt: "Criação de Oportunidades",
        attrs: &[Attr::Cro, Attr::Pas, Attr::Tec, Attr::Dec, Attr::Fla, Attr::Vis],
    },
    AdditionalFocusSpec {
        id: 15,
        en: "Ball Retention",
        pt: "Conservação de Bola",
        attrs: &[Attr::Fir, Attr::Cnt, Attr::Cmp, Attr::Dec, Attr::Tea],
    },
    AdditionalFocusSpec {
        id: 16,
        en: "Ball Progression",
        pt: "Progressão com Bola",
        attrs: &[Attr::Dri, Attr::Pas, Attr::Ant, Attr::Dec, Attr::Tea, Attr::Vis],
    },
    AdditionalFocusSpec {
        id: 17,
        en: "Pressing",
        pt: "Pressão",
        attrs: &[Attr::Tck, Attr::Agg, Attr::Ant, Attr::Dec, Attr::Wor],
    },
    AdditionalFocusSpec {
        id: 18,
        en: "Containment",
        pt: "Contenção",
        attrs: &[Attr::Mar, Attr::Ant, Attr::Cnt, Attr::Pos, Attr::Tea],
    },
    AdditionalFocusSpec {
        id: 19,
        en: "Defensive Positioning",
        pt: "Posicionamento Defensivo",
        attrs: &[Attr::Cnt, Attr::Pos, Attr::Dec],
    },
    AdditionalFocusSpec {
        id: 20,
        en: "Attacking Movement",
        pt: "Movimento Ofensivo",
        attrs: &[Attr::Otb, Attr::Ant, Attr::Dec],
    },
    AdditionalFocusSpec {
        id: 21,
        en: "Final Third",
        pt: "Último Terço",
        attrs: &[Attr::Cmp, Attr::Dec, Attr::Vis],
    },
    AdditionalFocusSpec {
        id: 22,
        en: "Shooting",
        pt: "Remate",
        attrs: &[Attr::Fin, Attr::Lon, Attr::Tec],
    },
    AdditionalFocusSpec {
        id: 23,
        en: "Passing",
        pt: "Passe",
        attrs: &[Attr::Pas, Attr::Tec],
    },
    AdditionalFocusSpec {
        id: 24,
        en: "Crossing",
        pt: "Cruzamento",
        attrs: &[Attr::Cro, Attr::Tec],
    },
    AdditionalFocusSpec {
        id: 25,
        en: "Ball Control",
        pt: "Controlo de Bola",
        attrs: &[Attr::Fir, Attr::Dri, Attr::Tec],
    },
    AdditionalFocusSpec {
        id: 26,
        en: "Tackling",
        pt: "Desarme",
        attrs: &[Attr::Tck, Attr::Agg],
    },
    AdditionalFocusSpec {
        id: 27,
        en: "Marking",
        pt: "Marcação",
        attrs: &[Attr::Mar, Attr::Cnt],
    },
    AdditionalFocusSpec {
        id: 28,
        en: "Aerial",
        pt: "Jogo Aéreo",
        attrs: &[Attr::Hea, Attr::Bra],
    },
    AdditionalFocusSpec {
        id: 5,
        en: "Free Kick Taking",
        pt: "Livres",
        attrs: &[Attr::Fre, Attr::Tec],
    },
    AdditionalFocusSpec {
        id: 6,
        en: "Corner Taking",
        pt: "Cantos",
        attrs: &[Attr::Cor, Attr::Tec],
    },
    AdditionalFocusSpec {
        id: 7,
        en: "Penalty Taking",
        pt: "Penáltis",
        attrs: &[Attr::Pen, Attr::Tec],
    },
    AdditionalFocusSpec {
        id: 8,
        en: "Long Throws",
        pt: "Lançamentos Longos",
        attrs: &[Attr::Lth],
    },
];

/// Look up an FM27 Additional Focus specification by ID.
pub fn additional_focus(id: i32) -> Option<&'static AdditionalFocusSpec> {
    ADDITIONAL_FOCUSES.iter().find(|f| f.id == id)
}

/// Verified FM27 calendar training sessions across all 5 categories (`0..=4`).
pub const TRAINING_SESSIONS: &[TrainingSessionSpec] = &[
    // Category 0: Tactical Understanding
    TrainingSessionSpec {
        id: 0,
        category: 0,
        en: "Passing Style",
        pt: "Estilo de Passe",
    },
    TrainingSessionSpec {
        id: 1,
        category: 0,
        en: "Build Up",
        pt: "Construção",
    },
    TrainingSessionSpec {
        id: 2,
        category: 0,
        en: "Chance Creation",
        pt: "Criação de Oportunidades",
    },
    TrainingSessionSpec {
        id: 3,
        category: 0,
        en: "In Possession Shape",
        pt: "Organização com Bola",
    },
    TrainingSessionSpec {
        id: 4,
        category: 0,
        en: "Line of Engagement",
        pt: "Linha de Pressão",
    },
    TrainingSessionSpec {
        id: 5,
        category: 0,
        en: "Pressing Intensity",
        pt: "Intensidade de Pressão",
    },
    TrainingSessionSpec {
        id: 6,
        category: 0,
        en: "Pressing Trap",
        pt: "Armadilha de Pressão",
    },
    TrainingSessionSpec {
        id: 7,
        category: 0,
        en: "Out Of Possession Shape",
        pt: "Organização sem Bola",
    },
    // Category 1: Match Preparation
    TrainingSessionSpec {
        id: 100,
        category: 1,
        en: "Press Avoidance",
        pt: "Saída sob Pressão",
    },
    TrainingSessionSpec {
        id: 101,
        category: 1,
        en: "Ball Progression",
        pt: "Progressão com Bola",
    },
    TrainingSessionSpec {
        id: 102,
        category: 1,
        en: "Final Third",
        pt: "Último Terço",
    },
    TrainingSessionSpec {
        id: 103,
        category: 1,
        en: "Defensive Block",
        pt: "Bloco Defensivo",
    },
    TrainingSessionSpec {
        id: 104,
        category: 1,
        en: "Defensive Positioning",
        pt: "Posicionamento Defensivo",
    },
    TrainingSessionSpec {
        id: 105,
        category: 1,
        en: "Defensive Engagement",
        pt: "Abordagem Defensiva",
    },
    TrainingSessionSpec {
        id: 106,
        category: 1,
        en: "Corners",
        pt: "Cantos",
    },
    TrainingSessionSpec {
        id: 107,
        category: 1,
        en: "Free Kicks",
        pt: "Livres",
    },
    TrainingSessionSpec {
        id: 108,
        category: 1,
        en: "Penalties",
        pt: "Penáltis",
    },
    TrainingSessionSpec {
        id: 109,
        category: 1,
        en: "Match Preparation",
        pt: "Preparação de Jogo",
    },
    // Category 2: Footballing Development
    TrainingSessionSpec {
        id: 200,
        category: 2,
        en: "Individual Development",
        pt: "Desenvolvimento Individual",
    },
    TrainingSessionSpec {
        id: 201,
        category: 2,
        en: "Attacking Ball Work",
        pt: "Trabalho Ofensivo com Bola",
    },
    TrainingSessionSpec {
        id: 202,
        category: 2,
        en: "Defensive Ball Work",
        pt: "Trabalho Defensivo com Bola",
    },
    TrainingSessionSpec {
        id: 203,
        category: 2,
        en: "Possession Ball Work",
        pt: "Trabalho de Posse com Bola",
    },
    // Category 3: Physical & Recovery
    TrainingSessionSpec {
        id: 300,
        category: 3,
        en: "Rest",
        pt: "Descanso",
    },
    TrainingSessionSpec {
        id: 301,
        category: 3,
        en: "Recovery",
        pt: "Recuperação",
    },
    TrainingSessionSpec {
        id: 302,
        category: 3,
        en: "Light Conditioning",
        pt: "Condicionamento Ligeiro",
    },
    TrainingSessionSpec {
        id: 303,
        category: 3,
        en: "Conditioning",
        pt: "Condicionamento",
    },
    TrainingSessionSpec {
        id: 304,
        category: 3,
        en: "Heavy Conditioning",
        pt: "Condicionamento Pesado",
    },
    // Category 4: Extra-Curricular
    TrainingSessionSpec {
        id: 400,
        category: 4,
        en: "Team Bonding",
        pt: "Coesão de Equipa",
    },
    TrainingSessionSpec {
        id: 401,
        category: 4,
        en: "Community Outreach",
        pt: "Ação Comunitária",
    },
];

/// Look up an FM27 calendar training session by ID.
pub fn training_session(id: i32) -> Option<&'static TrainingSessionSpec> {
    TRAINING_SESSIONS.iter().find(|s| s.id == id)
}

/// Map a Tactical Understanding training area key to its FM27 calendar session ID (`0..=7`).
pub fn area_key_to_session_id(key: &str) -> i32 {
    match key {
        "passing" => 0,
        "buildup" => 1,
        "chance" => 2,
        "ip_shape" => 3,
        "loe" => 4,
        "trigger" => 5,
        "trap" => 6,
        "oop_shape" => 7,
        _ => 3,
    }
}

/// Map an internal OOP role ID (from `crates/core/src/data/roles.rs`) to FM27's OOP
/// individual training ID (`-28..=7`, or `50` for GK / None) and canonical label.
pub fn oop_role_to_training_id(role_id: &str) -> (i32, &'static str) {
    match role_id {
        "cb_oop" => (-28, "Centre-Back"),
        "scb" => (-27, "Stopping Centre-Back"),
        "ccb" => (-26, "Covering Centre-Back"),
        "wcb_oop" => (-25, "Wide Centre-Back"),
        "swcb" => (-24, "Stopping Wide Centre-Back"),
        "cwcb" => (-23, "Covering Wide Centre-Back"),
        "fb_oop" => (-22, "Full-Back"),
        "pfb" => (-21, "Pressing Full-Back"),
        "hfb" => (-20, "Holding Full-Back"),
        "wb_oop" => (-19, "Wing-Back"),
        "prwb" | "pwb" => (-18, "Pressing Wing-Back"),
        "hwb" => (-17, "Holding Wing-Back"),
        "dm_oop" => (-16, "Defensive Midfielder"),
        "ddm" => (-15, "Dropping Defensive Midfielder"),
        "pdm" => (-14, "Pressing Defensive Midfielder"),
        "sdm" => (-13, "Screening Defensive Midfielder"),
        "wcdm" => (-12, "Wide Covering Defensive Midfielder"),
        "cm_oop" => (-11, "Central Midfielder"),
        "pcm" => (-10, "Pressing Central Midfielder"),
        "scm" => (-9, "Screening Central Midfielder"),
        "wccm" => (-8, "Wide Covering Central Midfielder"),
        "am_oop" => (-7, "Attacking Midfielder"),
        "tam" => (-6, "Tracking Attacking Midfielder"),
        "coam" => (-5, "Central Outlet Attacking Midfielder"),
        "soam" => (-4, "Splitting Outlet Attacking Midfielder"),
        "wm_oop" => (-3, "Wide Midfielder"),
        "twm" => (-2, "Tracking Wide Midfielder"),
        "wowm" => (-1, "Wide Outlet Wide Midfielder"),
        "w_oop" => (0, "Winger"),
        "tw" => (1, "Tracking Winger"),
        "iow" => (2, "Inside Outlet Winger"),
        "wow" => (3, "Wide Outlet Winger"),
        "cf_oop" => (4, "Centre Forward"),
        "tcf" => (5, "Tracking Centre Forward"),
        "cocf" => (6, "Central Outlet Centre Forward"),
        "socf" => (7, "Splitting Outlet Centre Forward"),
        _ => (50, "None"),
    }
}

/// Build the complete FM27 training optimization plan for a tactic, squad, and audit report.
pub fn optimize_training(
    tactic: &Tactic,
    players: &[Player],
    audit: &AuditReport,
    mode: ScheduleMode,
    lang: Lang,
) -> OptimizedTrainingPlan {
    let base = training_plan(tactic, players, audit, lang);
    let areas = base.areas;
    let cohesion_needed = base.cohesion;

    let week = build_week_plan(&areas, cohesion_needed, mode);
    let rest_rules = build_rest_rules(tactic, players, lang);
    let individual = build_individual_recs(tactic, players, lang);
    let (mentoring_groups, unsafe_mentors) = build_mentoring(players, &individual, lang);

    OptimizedTrainingPlan {
        mode,
        areas,
        week,
        rest_rules,
        individual,
        mentoring_groups,
        unsafe_mentors,
        cohesion_needed,
    }
}

fn top_tactical_session(areas: &[TrainingAreaPriority], idx: usize) -> i32 {
    const FALLBACK: [i32; 6] = [3, 7, 0, 1, 2, 5];
    if areas.is_empty() {
        FALLBACK[idx % FALLBACK.len()]
    } else {
        area_key_to_session_id(areas[idx % areas.len()].key)
    }
}

fn build_week_plan(
    areas: &[TrainingAreaPriority],
    cohesion_needed: bool,
    mode: ScheduleMode,
) -> Vec<WeeklyDayPlan> {
    let top = |i: usize| top_tactical_session(areas, i);
    let bond = if cohesion_needed { 400 } else { 300 };

    let days: [[i32; 3]; 7] = match mode {
        ScheduleMode::PreSeason => [
            [303, top(0), 200],
            [top(1), 203, 302],
            [303, top(2), if cohesion_needed { 400 } else { 201 }],
            [top(3), 202, 301],
            [top(0), 109, 106],
            [top(1), 200, 301],
            [bond, 300, 300],
        ],
        ScheduleMode::OneMatch => [
            [top(0), 200, bond],
            [top(1), 203, 302],
            [top(2), 201, 300],
            [top(3), 202, 300],
            [109, 106, 300],
            [109, 300, 300],
            [301, 300, 300],
        ],
        ScheduleMode::TwoMatches => [
            [top(0), 200, bond],
            [109, 106, 300],
            [109, 300, 300],
            [301, 300, 300],
            [109, top(1), 300],
            [109, 300, 300],
            [301, 300, 300],
        ],
        ScheduleMode::NoMatch => [
            [top(0), 200, 302],
            [top(1), 203, 200],
            [top(2), 201, bond],
            [top(3), 202, 302],
            [top(4), 106, 200],
            [303, 107, 301],
            [300, 300, 300],
        ],
    };

    days.into_iter()
        .enumerate()
        .map(|(day_idx, sessions)| WeeklyDayPlan { day_idx, sessions })
        .collect()
}

fn rest_intensity_label(intensity_id: i32) -> &'static str {
    match intensity_id {
        0 => "No pitch or gym work",
        1 => "Half Intensity",
        2 => "Normal Intensity",
        3 => "Double Intensity",
        _ => "Normal Intensity",
    }
}

fn squad_avg_attr(players: &[Player], attr: Attr, default: f32) -> f32 {
    let mut sum = 0.0_f32;
    let mut n = 0_usize;
    for p in players {
        if let Some(v) = p.attr(attr) {
            sum += v;
            n += 1;
        }
    }
    if n > 0 {
        sum / n as f32
    } else {
        default
    }
}

fn squad_avg_hid(players: &[Player], key: &str, default: f32) -> f32 {
    let mut sum = 0.0_f32;
    let mut n = 0_usize;
    for p in players {
        if let Some(&v) = p.hid.get(key) {
            sum += v;
            n += 1;
        }
    }
    if n > 0 {
        sum / n as f32
    } else {
        default
    }
}

fn build_rest_rules(tactic: &Tactic, players: &[Player], lang: Lang) -> Vec<RestConditionRule> {
    let trigger = ti_val(tactic, "trigger") as i32;
    let tempo = ti_val(tactic, "tempo") as i32;
    let def_trans = ti_val(tactic, "def_trans");
    let demand_score = (trigger - 2) + (tempo - 2) + if def_trans == 2 { 1 } else { 0 };

    let avg_sta = squad_avg_attr(players, Attr::Sta, 12.0);
    let avg_inj = squad_avg_hid(players, "inj", 10.0);
    let demanding = demand_score >= 2 || avg_sta < 11.5 || avg_inj >= 12.0;

    let tier1_id = if demand_score >= 1 || avg_inj >= 11.5 || avg_sta < 12.0 {
        0
    } else {
        1
    };
    let tier2_id = if demanding { 1 } else { 2 };
    let tier4_id = if demand_score >= 3 && avg_inj >= 12.5 {
        2
    } else {
        3
    };

    let spec = [
        (
            0,
            0,
            l(
                lang,
                "Condição muito baixa: proteção total contra lesões e fadiga.",
                "Very low condition: full protection against fatigue and muscle injuries.",
            )
            .to_string(),
        ),
        (
            1,
            tier1_id,
            if tier1_id == 0 {
                l(
                    lang,
                    "Condição baixa com exigência física/pressing alta: descanso completo.",
                    "Low condition under high pressing/tempo or fragile squad: no pitch or gym work.",
                )
            } else {
                l(
                    lang,
                    "Condição baixa com exigência moderada: meia intensidade para recuperar ritmo.",
                    "Low condition under moderate tactical load: half intensity to restore sharpness.",
                )
            }
            .to_string(),
        ),
        (
            2,
            tier2_id,
            if tier2_id == 1 {
                l(
                    lang,
                    "Condição média com tática exigente ou resistência reduzida: meia intensidade.",
                    "Moderate condition with demanding pressing/tempo or lower stamina: half intensity.",
                )
            } else {
                l(
                    lang,
                    "Condição média com carga tática controlada: intensidade normal.",
                    "Moderate condition with controlled tactical demand: normal intensity.",
                )
            }
            .to_string(),
        ),
        (
            3,
            2,
            l(
                lang,
                "Boa condição física: trabalho normal sem desgaste excessivo.",
                "Good condition: normal training intensity without excessive fatigue.",
            )
            .to_string(),
        ),
        (
            4,
            tier4_id,
            if tier4_id == 3 {
                l(
                    lang,
                    "Condição máxima: dupla intensidade para maximizar a evolução.",
                    "Peak condition: double intensity to maximize attribute development.",
                )
            } else {
                l(
                    lang,
                    "Condição máxima mas pressão extrema e plantel frágil: manter normal.",
                    "Peak condition but extreme pressing with injury-prone squad: cap at normal.",
                )
            }
            .to_string(),
        ),
    ];

    spec.into_iter()
        .map(|(tier, intensity_id, reason)| RestConditionRule {
            tier,
            intensity_id,
            intensity_label: rest_intensity_label(intensity_id),
            reason,
        })
        .collect()
}

fn best_slot_for_non_starter<'a>(player: &Player, tactic: &'a Tactic) -> Option<&'a SlotAssignment> {
    if tactic.slots.is_empty() {
        return None;
    }
    let is_gk = player.is_only_gk();
    tactic
        .slots
        .iter()
        .filter(|s| !is_gk || s.ip_code == "GK")
        .max_by_key(|s| slot_score(player, tactic, s))
        .or_else(|| tactic.slots.iter().max_by_key(|s| slot_score(player, tactic, s)))
}

fn fallback_slot_for_player(player: &Player) -> (String, &'static str, &'static str) {
    if player.is_only_gk() || player.has_pos_group(PosGroup::Gk) {
        ("GK".into(), "gk_ip", "gk_oop")
    } else if player.has_pos_group(PosGroup::Dc) {
        ("DC".into(), "cb_ip", "cb_oop")
    } else if player.has_pos_group(PosGroup::DLr) {
        ("DL".into(), "fb_ip", "fb_oop")
    } else if player.has_pos_group(PosGroup::WbLr) {
        ("WBL".into(), "wb_ip", "wb_oop")
    } else if player.has_pos_group(PosGroup::Dm) {
        ("DM".into(), "dm_ip", "dm_oop")
    } else if player.has_pos_group(PosGroup::St) {
        ("ST".into(), "cf_ip", "cf_oop")
    } else if player.has_pos_group(PosGroup::AmLr) {
        ("AML".into(), "w_ip", "w_oop")
    } else if player.has_pos_group(PosGroup::Amc) {
        ("AMC".into(), "am_ip", "am_oop")
    } else {
        ("MC".into(), "cm_ip", "cm_oop")
    }
}

fn weak_role_attrs(player: &Player, ip_role: &Role, oop_role: &Role) -> Vec<(Attr, u8)> {
    let mut seen = HashSet::new();
    let mut list: Vec<(Attr, f32)> = ip_role
        .key
        .iter()
        .chain(oop_role.key.iter())
        .copied()
        .filter(|a| seen.insert(*a))
        .filter_map(|a| player.attr(a).map(|v| (a, v)))
        .collect();
    list.sort_by(|a, b| a.1.total_cmp(&b.1));
    list.truncate(2);
    list.into_iter()
        .map(|(a, v)| (a, v.round().clamp(0.0, 20.0) as u8))
        .collect()
}

fn pick_additional_focus(
    player: &Player,
    ip_role: &Role,
    oop_role: &Role,
) -> &'static AdditionalFocusSpec {
    let none_focus = additional_focus(-1).expect("None focus (-1) exists");
    let is_gk = ip_role.groups.contains(&PosGroup::Gk) || player.is_only_gk();
    if is_gk {
        let agi_bal = (player.attr(Attr::Agi).unwrap_or(10.0)
            + player.attr(Attr::Bal).unwrap_or(10.0))
            / 2.0;
        let str_jum = (player.attr(Attr::Str).unwrap_or(10.0)
            + player.attr(Attr::Jum).unwrap_or(10.0))
            / 2.0;
        if agi_bal >= 15.0 && str_jum >= 15.0 {
            return none_focus;
        }
        return if agi_bal <= str_jum {
            additional_focus(10).expect("Agility & Balance focus (10) exists")
        } else {
            additional_focus(11).expect("Resistance focus (11) exists")
        };
    }

    let mut best: Option<(&'static AdditionalFocusSpec, f32)> = None;
    for focus in ADDITIONAL_FOCUSES {
        if !(9..=28).contains(&focus.id) || focus.attrs.is_empty() {
            continue;
        }
        let mut raw = 0.0_f32;
        for &attr in focus.attrs {
            let role_weight = if ip_role.key.contains(&attr) || oop_role.key.contains(&attr) {
                2.0
            } else if ip_role.pref.contains(&attr) || oop_role.pref.contains(&attr) {
                1.2
            } else {
                0.25
            };
            let val = player.attr(attr).unwrap_or(10.0);
            let deficit = (14.5 - val).clamp(0.0, 8.0);
            let meta_bonus = if matches!(attr, Attr::Pac | Attr::Acc | Attr::Sta) && val < 16.0 {
                0.75
            } else {
                0.0
            };
            raw += deficit * role_weight + meta_bonus * role_weight.min(1.2);
        }
        let score = raw / (focus.attrs.len() as f32).sqrt();
        if best.is_none_or(|(_, b_score)| score > b_score) {
            best = Some((focus, score));
        }
    }

    match best {
        Some((focus, score)) if score > 0.1 => focus,
        _ => none_focus,
    }
}

fn pick_intensity(player: &Player) -> TrainingIntensity {
    let age = player.age.unwrap_or(24.0);
    let inj = player.hid.get("inj").copied().unwrap_or(10.0);
    let headroom = match (player.pa, player.ca) {
        (Some(pa), Some(ca)) => pa - ca,
        _ => 0.0,
    };

    if inj >= 15.0 || age >= 32.0 {
        TrainingIntensity::Half
    } else if age <= 23.0 && headroom >= 10.0 && inj <= 11.0 {
        TrainingIntensity::Double
    } else {
        TrainingIntensity::Automatic
    }
}

fn build_individual_rec(
    player: &Player,
    is_starter: bool,
    slot_code: String,
    ip_role_id: &'static str,
    oop_role_id: &'static str,
    lang: Lang,
) -> IndividualTrainingRec {
    let ip_role = role_by_id(ip_role_id)
        .or_else(|| role_by_id(if player.is_only_gk() { "gk_ip" } else { "cm_ip" }))
        .expect("fallback IP role exists");
    let oop_role = role_by_id(oop_role_id)
        .or_else(|| role_by_id(if player.is_only_gk() { "gk_oop" } else { "cm_oop" }))
        .expect("fallback OOP role exists");

    let (oop_training_id, oop_training_label) = oop_role_to_training_id(oop_role.id);
    let focus = pick_additional_focus(player, ip_role, oop_role);
    let weak_attrs = weak_role_attrs(player, ip_role, oop_role);
    let intensity = pick_intensity(player);

    let weak_txt = if weak_attrs.is_empty() {
        l(lang, "equilibrado", "balanced").to_string()
    } else {
        weak_attrs
            .iter()
            .map(|&(a, v)| format!("{} {v}", attr_name(a, lang)))
            .collect::<Vec<_>>()
            .join(", ")
    };

    let focus_label = lang.pick(focus.pt, focus.en);
    let starter_tag = if is_starter {
        l(lang, "Titular", "Starter")
    } else {
        l(lang, "Suplente", "Rotation")
    };
    let intensity_note = match intensity {
        TrainingIntensity::Double => l(lang, "Dupla (jovem c/ margem PA)", "Double (high PA headroom)"),
        TrainingIntensity::Half => l(lang, "Meia (idade/propensão lesões)", "Half (age/injury risk)"),
        _ => l(lang, "Automática", "Automatic"),
    };
    let reason = format!(
        "{starter_tag} {slot_code} · {}: {focus_label} ({weak_txt}) · {intensity_note}",
        l(lang, "Foco", "Focus")
    );

    IndividualTrainingRec {
        player_id: player.id.clone(),
        player_name: player.name.clone(),
        is_starter,
        slot_code,
        ip_role_id: ip_role.id,
        oop_role_id: oop_role.id,
        oop_training_id,
        oop_training_label,
        focus_id: focus.id,
        focus_en: focus.en,
        focus_pt: focus.pt,
        weak_attrs,
        intensity,
        reason,
    }
}

fn build_individual_recs(
    tactic: &Tactic,
    players: &[Player],
    lang: Lang,
) -> Vec<IndividualTrainingRec> {
    let pmap: HashMap<&str, &Player> = players.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut starter_ids = HashSet::new();
    let mut recs = Vec::with_capacity(players.len());

    // XI starters in tactical slot order.
    for slot in &tactic.slots {
        let Some(pid) = slot.pid.as_deref() else {
            continue;
        };
        let Some(&player) = pmap.get(pid) else {
            continue;
        };
        if !starter_ids.insert(player.id.as_str()) {
            continue;
        }
        let ip_id = role_by_id(&slot.ip)
            .map(|r| r.id)
            .unwrap_or(if player.is_only_gk() { "gk_ip" } else { "cm_ip" });
        let oop_id = role_by_id(&slot.oop)
            .map(|r| r.id)
            .unwrap_or(if player.is_only_gk() { "gk_oop" } else { "cm_oop" });
        recs.push(build_individual_rec(
            player,
            true,
            slot.ip_code.clone(),
            ip_id,
            oop_id,
            lang,
        ));
    }

    // Remaining squad sorted by PA headroom descending, then CA descending, then name.
    let mut bench: Vec<&Player> = players
        .iter()
        .filter(|p| !starter_ids.contains(p.id.as_str()))
        .collect();
    bench.sort_by(|a, b| {
        let ha = match (a.pa, a.ca) {
            (Some(pa), Some(ca)) => pa - ca,
            _ => 0.0,
        };
        let hb = match (b.pa, b.ca) {
            (Some(pa), Some(ca)) => pa - ca,
            _ => 0.0,
        };
        hb.total_cmp(&ha)
            .then_with(|| b.ca.unwrap_or(0.0).total_cmp(&a.ca.unwrap_or(0.0)))
            .then_with(|| a.name.cmp(&b.name))
    });

    for player in bench {
        let (slot_code, ip_id, oop_id) = match best_slot_for_non_starter(player, tactic) {
            Some(slot) => {
                let ip_id = role_by_id(&slot.ip)
                    .map(|r| r.id)
                    .unwrap_or(if player.is_only_gk() { "gk_ip" } else { "cm_ip" });
                let oop_id = role_by_id(&slot.oop)
                    .map(|r| r.id)
                    .unwrap_or(if player.is_only_gk() { "gk_oop" } else { "cm_oop" });
                (slot.ip_code.clone(), ip_id, oop_id)
            }
            None => fallback_slot_for_player(player),
        };
        recs.push(build_individual_rec(
            player, false, slot_code, ip_id, oop_id, lang,
        ));
    }

    recs
}

fn pers_val(p: &Player, long_key: &str, short_key: &str) -> Option<f32> {
    p.pers
        .get(long_key)
        .or_else(|| p.pers.get(short_key))
        .copied()
}

fn player_unit(p: &Player, slot_by_pid: &HashMap<&str, &str>) -> &'static str {
    if let Some(&code) = slot_by_pid.get(p.id.as_str()) {
        return match code {
            "GK" => "GK",
            "DC" | "DCL" | "DCR" | "DL" | "DR" | "WBL" | "WBR" => "DEF",
            "DM" | "DML" | "DMR" | "MC" | "MCL" | "MCR" | "ML" | "MR" | "AMC" | "AMCL"
            | "AMCR" => "MID",
            _ => "ATT",
        };
    }
    if p.is_only_gk() || p.has_pos_group(PosGroup::Gk) {
        "GK"
    } else if p.has_pos_group(PosGroup::St) || p.has_pos_group(PosGroup::AmLr) {
        "ATT"
    } else if p.has_pos_group(PosGroup::Dc)
        || p.has_pos_group(PosGroup::DLr)
        || p.has_pos_group(PosGroup::WbLr)
    {
        "DEF"
    } else {
        "MID"
    }
}

fn to_opt_u8(v: Option<f32>) -> Option<u8> {
    v.map(|x| x.round().clamp(0.0, 20.0) as u8)
}

fn build_mentoring(
    players: &[Player],
    individual: &[IndividualTrainingRec],
    lang: Lang,
) -> (Vec<MentoringGroupRec>, Vec<String>) {
    let slot_by_pid: HashMap<&str, &str> = individual
        .iter()
        .map(|r| (r.player_id.as_str(), r.slot_code.as_str()))
        .collect();

    let mut unsafe_mentors = Vec::new();
    let mut unit_mentors: HashMap<&'static str, Vec<(&Player, f32)>> = HashMap::new();
    let mut unit_mentees: HashMap<&'static str, Vec<(&Player, f32)>> = HashMap::new();

    for p in players {
        let age = p.age.unwrap_or(0.0);
        let prof = pers_val(p, "professionalism", "pro");
        let amb = pers_val(p, "ambition", "amb");
        let pre = pers_val(p, "pressure", "pre");
        let loy = pers_val(p, "loyalty", "loy");
        let tem = pers_val(p, "temperament", "tem");
        let det = p.attr(Attr::Det);

        let low_prof = prof.is_some_and(|v| v < 10.0);
        let low_det = det.is_some_and(|v| v < 10.0);
        let unit = player_unit(p, &slot_by_pid);

        if age >= 25.0 {
            if low_prof || low_det {
                unsafe_mentors.push(p.name.clone());
                continue;
            }
            let quality = prof.unwrap_or(11.0) * 0.40
                + det.unwrap_or(11.0) * 0.25
                + amb.unwrap_or(10.0) * 0.15
                + pre.unwrap_or(10.0) * 0.10
                + tem.unwrap_or(10.0) * 0.05
                + loy.unwrap_or(10.0) * 0.05;
            if quality >= 12.0 && prof.is_none_or(|v| v >= 11.0) && det.is_none_or(|v| v >= 11.0) {
                unit_mentors.entry(unit).or_default().push((p, quality));
            }
            continue;
        }

        let headroom = match (p.pa, p.ca) {
            (Some(pa), Some(ca)) => pa - ca,
            _ => 0.0,
        };
        if (age > 0.0 && age <= 22.0) || headroom >= 12.0 {
            let priority = headroom + (24.0 - age.clamp(15.0, 24.0));
            unit_mentees.entry(unit).or_default().push((p, priority));
        }
    }

    let mut candidates: Vec<(f32, MentoringGroupRec)> = Vec::new();
    for unit in ["DEF", "MID", "ATT", "GK"] {
        let Some(mentors) = unit_mentors.get_mut(unit) else {
            continue;
        };
        let Some(mentees) = unit_mentees.get_mut(unit) else {
            continue;
        };
        if mentors.is_empty() || mentees.len() < 2 {
            continue;
        }
        mentors.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.name.cmp(&b.0.name)));
        mentees.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.name.cmp(&b.0.name)));

        let chosen_mentors = mentors.iter().take(if mentees.len() >= 4 && mentors.len() >= 2 { 2 } else { 1 });
        let mentor_count = chosen_mentors.clone().count();
        let max_mentees = (5 - mentor_count).min(mentees.len());

        let mut members = Vec::new();
        for &(m, _) in chosen_mentors {
            members.push(MentoringMember {
                player_id: m.id.clone(),
                player_name: m.name.clone(),
                is_mentor: true,
                age: m.age.unwrap_or(25.0).round().clamp(15.0, 50.0) as u8,
                prof: to_opt_u8(pers_val(m, "professionalism", "pro")),
                det: to_opt_u8(m.attr(Attr::Det)),
            });
        }
        for &(y, _) in mentees.iter().take(max_mentees) {
            members.push(MentoringMember {
                player_id: y.id.clone(),
                player_name: y.name.clone(),
                is_mentor: false,
                age: y.age.unwrap_or(18.0).round().clamp(15.0, 50.0) as u8,
                prof: to_opt_u8(pers_val(y, "professionalism", "pro")),
                det: to_opt_u8(y.attr(Attr::Det)),
            });
        }

        if members.len() >= 3 {
            let group_name = match unit {
                "GK" => l(lang, "Guarda-redes", "Goalkeepers"),
                "DEF" => l(lang, "Defesas", "Defenders"),
                "MID" => l(lang, "Médios", "Midfielders"),
                _ => l(lang, "Avançados", "Attackers"),
            }
            .to_string();
            let top_q = mentors[0].1;
            let avg_mentee_prio =
                mentees.iter().take(max_mentees).map(|x| x.1).sum::<f32>() / max_mentees as f32;
            let score = top_q * 2.0 + avg_mentee_prio;
            let reason = format!(
                "{} · {} {} + {} {}",
                group_name,
                mentor_count,
                l(lang, "mentor(es)", "mentor(s)"),
                max_mentees,
                l(lang, "jovens", "mentees")
            );
            candidates.push((
                score,
                MentoringGroupRec {
                    name: group_name,
                    unit,
                    members,
                    reason,
                },
            ));
        }
    }

    candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
    candidates.truncate(3);
    let groups = candidates.into_iter().map(|(_, g)| g).collect();

    (groups, unsafe_mentors)
}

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
            [109, 106, 300]
        } else {
            let t0 = top_tactical_session(&plan.areas, normal_day_idx);
            let dev = match normal_day_idx % 4 {
                0 => 200,
                1 => 203,
                2 => 201,
                _ => 202,
            };
            let extra = match (plan.mode, normal_day_idx % 2) {
                (ScheduleMode::PreSeason, 0) => 303,
                (ScheduleMode::PreSeason, _) => bond,
                (ScheduleMode::NoMatch, 0) => 302,
                (_, 0) => bond,
                _ => 300,
            };
            normal_day_idx += 1;
            [t0, dev, extra]
        };

        for slot in &day.slots {
            if !slot.can_edit {
                continue;
            }
            let Ok(idx) = usize::try_from(slot.slot_idx) else {
                continue;
            };
            let Some(&new_session_id) = target.get(idx) else {
                continue;
            };
            if slot.session_id != new_session_id {
                edits.push(CalendarSlotEdit {
                    date: day.date.clone(),
                    slot_idx: slot.slot_idx,
                    current_session_id: slot.session_id,
                    new_session_id,
                });
            }
        }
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

#[allow(dead_code)]
fn _unused_coach_entry_check(_: &BridgeCoachEntry) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{ROLES, TEMPLATES};
    use crate::engine::audit::audit_tactic;
    use crate::engine::hungarian::{auto_pick_xi, tactic_from_template};
    use crate::types::{BridgeCalendarSlot, BridgeCoachCategory, Phase, ScoutHid, ScoutPers};

    fn make_player(id: &str, name: &str, pos: &[&str], age: f32, ca: f32, pa: f32) -> Player {
        let mut a = BTreeMap::new();
        for attr in Attr::ALL {
            a.insert(attr, 12.0);
        }
        Player {
            id: id.into(),
            name: name.into(),
            pos: pos.iter().map(|s| (*s).to_string()).collect(),
            pos_raw: pos.join(", "),
            age: Some(age),
            a,
            ca: Some(ca),
            pa: Some(pa),
            ..Player::default()
        }
    }

    fn test_squad_and_tactic() -> (Tactic, Vec<Player>) {
        let mut squad = vec![
            make_player("gk1", "Keeper One", &["GK"], 28.0, 140.0, 142.0),
            make_player("dl1", "Left Back", &["D_LR", "D_LR:L"], 26.0, 138.0, 140.0),
            make_player("dc1", "Center Back A", &["DC"], 29.0, 144.0, 145.0),
            make_player("dc2", "Center Back B", &["DC"], 22.0, 132.0, 160.0),
            make_player("dr1", "Right Back", &["D_LR", "D_LR:R"], 25.0, 137.0, 140.0),
            make_player("dm1", "Anchor Six", &["DM"], 27.0, 142.0, 144.0),
            make_player("mc1", "Box Mid A", &["MC"], 24.0, 139.0, 145.0),
            make_player("mc2", "Playmaker B", &["MC"], 21.0, 130.0, 165.0),
            make_player("aml1", "Left Winger", &["AM_LR", "AM_LR:L"], 23.0, 136.0, 152.0),
            make_player("amr1", "Right Winger", &["AM_LR", "AM_LR:R"], 26.0, 141.0, 143.0),
            make_player("st1", "Main Striker", &["ST"], 27.0, 145.0, 146.0),
            // Bench / rotation players
            make_player("gk2", "Young Keeper", &["GK"], 19.0, 110.0, 155.0),
            make_player("dc3", "Veteran Bad Mentor", &["DC"], 33.0, 130.0, 130.0),
            make_player("mc3", "Wonderkid Mid", &["MC"], 18.0, 118.0, 175.0),
            make_player("st2", "Fragile Vet Striker", &["ST"], 30.0, 135.0, 135.0),
            make_player("st3", "Young Striker", &["ST"], 19.0, 115.0, 160.0),
        ];

        // Configure mentoring & intensity edge cases
        squad[0]
            .pers
            .insert(ScoutPers::NAMES[ScoutPers::Professionalism as usize].into(), 17.0);
        squad[0].a.insert(Attr::Det, 16.0);

        squad[2]
            .pers
            .insert(ScoutPers::NAMES[ScoutPers::Professionalism as usize].into(), 18.0);
        squad[2].a.insert(Attr::Det, 17.0);

        squad[5]
            .pers
            .insert(ScoutPers::NAMES[ScoutPers::Professionalism as usize].into(), 17.0);
        squad[5].a.insert(Attr::Det, 16.0);

        squad[10]
            .pers
            .insert(ScoutPers::NAMES[ScoutPers::Professionalism as usize].into(), 16.0);
        squad[10].a.insert(Attr::Det, 16.0);

        // Low professionalism veteran -> must appear in unsafe_mentors and be excluded
        squad[12]
            .pers
            .insert(ScoutPers::NAMES[ScoutPers::Professionalism as usize].into(), 7.0);
        squad[12].a.insert(Attr::Det, 14.0);

        // Fragile veteran -> Half intensity
        squad[14]
            .hid
            .insert(ScoutHid::KEYS[ScoutHid::Inj as usize].into(), 16.0);

        // Young high-PA players -> Double intensity
        squad[13]
            .hid
            .insert(ScoutHid::KEYS[ScoutHid::Inj as usize].into(), 8.0);

        // Add one more young defender so DEF mentoring has 1 mentor + 2 mentees
        let mut dc_kid = make_player("dc4", "Young Defender", &["DC"], 18.0, 110.0, 158.0);
        dc_kid
            .pers
            .insert(ScoutPers::NAMES[ScoutPers::Professionalism as usize].into(), 12.0);
        squad.push(dc_kid);

        // Add one more young mid so MID mentoring has 1 mentor + 2 mentees
        let mc_kid = make_player("mc4", "Academy Mid", &["MC"], 19.0, 112.0, 156.0);
        squad.push(mc_kid);

        // Add one more young attacker so ATT mentoring has 1 mentor + 2 mentees
        let att_kid = make_player("amr2", "Young Winger", &["AM_LR", "AM_LR:R"], 19.0, 114.0, 158.0);
        squad.push(att_kid);

        let mut tactic = tactic_from_template(&TEMPLATES[0]);
        auto_pick_xi(&mut tactic, &squad);
        (tactic, squad)
    }

    #[test]
    fn additional_focuses_25_and_calendar_sessions_valid() {
        assert_eq!(ADDITIONAL_FOCUSES.len(), 25);
        let focus_ids: HashSet<i32> = ADDITIONAL_FOCUSES.iter().map(|f| f.id).collect();
        assert_eq!(focus_ids.len(), 25);
        assert!(focus_ids.contains(&-1));
        for id in 5..=28 {
            assert!(focus_ids.contains(&id), "missing focus id {id}");
            let f = additional_focus(id).unwrap();
            assert!(!f.en.is_empty() && !f.pt.is_empty() && !f.attrs.is_empty());
        }

        assert_eq!(TRAINING_SESSIONS.len(), 29);
        let sess_ids: HashSet<i32> = TRAINING_SESSIONS.iter().map(|s| s.id).collect();
        assert_eq!(sess_ids.len(), 29);
        for id in (0..=7)
            .chain(100..=109)
            .chain(200..=203)
            .chain(300..=304)
            .chain(400..=401)
        {
            let s = training_session(id).unwrap_or_else(|| panic!("missing session {id}"));
            assert!(!s.en.is_empty() && !s.pt.is_empty());
        }
    }

    #[test]
    fn oop_role_mapping_covers_every_oop_role_in_roles() {
        let mut count = 0usize;
        for r in ROLES.iter().filter(|r| r.phase == Phase::Oop) {
            count += 1;
            let (id, label) = oop_role_to_training_id(r.id);
            if r.groups.contains(&PosGroup::Gk) {
                assert_eq!(id, 50, "GK OOP role {} should map to 50", r.id);
                assert_eq!(label, "None");
            } else {
                assert!(
                    (-28..=7).contains(&id),
                    "outfield OOP role {} mapped out of range: {id}",
                    r.id
                );
                assert_ne!(label, "None", "outfield OOP role {} has None label", r.id);
            }
        }
        assert_eq!(count, 38);
    }

    #[test]
    fn optimize_training_covers_squad_intensities_mentoring_and_schedules() {
        let (tactic, squad) = test_squad_and_tactic();
        let audit = audit_tactic(&tactic, &squad, Lang::En);

        for mode in [
            ScheduleMode::PreSeason,
            ScheduleMode::OneMatch,
            ScheduleMode::TwoMatches,
            ScheduleMode::NoMatch,
        ] {
            let plan = optimize_training(&tactic, &squad, &audit, mode, Lang::En);
            assert_eq!(plan.mode, mode);
            assert_eq!(plan.week.len(), 7);
            for (i, d) in plan.week.iter().enumerate() {
                assert_eq!(d.day_idx, i);
                for &sid in &d.sessions {
                    assert!(
                        training_session(sid).is_some(),
                        "invalid session {sid} in {mode:?} day {i}"
                    );
                }
            }
            assert_eq!(plan.rest_rules.len(), 5);
            for (idx, rr) in plan.rest_rules.iter().enumerate() {
                assert_eq!(rr.tier, idx as i32);
                assert!((0..=3).contains(&rr.intensity_id));
            }
        }

        let plan = optimize_training(&tactic, &squad, &audit, ScheduleMode::OneMatch, Lang::En);
        assert_eq!(plan.individual.len(), squad.len());
        let first_non_starter = plan.individual.iter().position(|r| !r.is_starter).unwrap();
        assert_eq!(first_non_starter, 11);
        assert!(plan.individual[..11].iter().all(|r| r.is_starter));
        assert!(plan.individual[11..].iter().all(|r| !r.is_starter));

        // Youth high-PA -> Double intensity
        let wonderkid = plan
            .individual
            .iter()
            .find(|r| r.player_id == "mc3")
            .unwrap();
        assert_eq!(wonderkid.intensity, TrainingIntensity::Double);
        assert_eq!(wonderkid.intensity.fm_id(), 2);

        // Injury-prone or age >= 32 veteran -> Half intensity
        let fragile = plan
            .individual
            .iter()
            .find(|r| r.player_id == "st2")
            .unwrap();
        assert_eq!(fragile.intensity, TrainingIntensity::Half);
        assert_eq!(fragile.intensity.fm_id(), 0);

        let old_vet = plan
            .individual
            .iter()
            .find(|r| r.player_id == "dc3")
            .unwrap();
        assert_eq!(old_vet.intensity, TrainingIntensity::Half);

        // Unsafe mentor flagged and excluded from mentoring groups
        assert!(plan
            .unsafe_mentors
            .contains(&"Veteran Bad Mentor".to_string()));
        for g in &plan.mentoring_groups {
            assert!((3..=5).contains(&g.members.len()));
            assert!(g.members.iter().any(|m| m.is_mentor));
            assert!(g.members.iter().filter(|m| !m.is_mentor).count() >= 2);
            assert!(g
                .members
                .iter()
                .all(|m| m.player_name != "Veteran Bad Mentor"));
        }
        assert!(!plan.mentoring_groups.is_empty());
        assert!(plan.mentoring_groups.len() <= 3);
    }

    #[test]
    fn build_calendar_week_edits_respects_match_days_and_non_editable_slots() {
        let (tactic, squad) = test_squad_and_tactic();
        let audit = audit_tactic(&tactic, &squad, Lang::En);
        let plan = optimize_training(&tactic, &squad, &audit, ScheduleMode::OneMatch, Lang::En);

        let mk_day = |date: &str, is_match_day: bool, slots: [(i32, bool, i32); 3]| BridgeCalendarDay {
            date: date.into(),
            day_name: date.into(),
            is_match_day,
            slots: slots
                .into_iter()
                .map(|(slot_idx, can_edit, session_id)| BridgeCalendarSlot {
                    slot_idx,
                    can_edit,
                    session_id,
                    session_name: String::new(),
                    category_id: 0,
                })
                .collect(),
        };

        // Match on day 2 (2026-09-09) -> day 1 gets Match Prep [109, 106, 300], day 3 gets Recovery [301, 300, 300]
        let days = vec![
            mk_day("2026-09-07", false, [(0, true, 300), (1, true, 300), (2, false, 300)]),
            mk_day("2026-09-08", false, [(0, true, 0), (1, true, 106), (2, true, 300)]),
            mk_day("2026-09-09", true, [(0, false, 999), (1, false, 999), (2, true, 300)]),
            mk_day("2026-09-10", false, [(0, true, 200), (1, true, 300), (2, true, 302)]),
            mk_day("2026-09-11", false, [(0, false, 300), (1, true, 300), (2, true, 300)]),
        ];

        let edits = build_calendar_week_edits(&days, &plan);
        // No match day edits
        assert!(edits.iter().all(|e| e.date != "2026-09-09"));
        // Non-editable slots skipped
        assert!(!edits.iter().any(|e| e.date == "2026-09-07" && e.slot_idx == 2));
        assert!(!edits.iter().any(|e| e.date == "2026-09-11" && e.slot_idx == 0));

        // Day before match: slot 0 -> 109, slot 1 already 106 (skipped), slot 2 already 300 (skipped)
        assert!(edits.iter().any(|e| e.date == "2026-09-08" && e.slot_idx == 0 && e.new_session_id == 109));
        assert!(!edits.iter().any(|e| e.date == "2026-09-08" && e.slot_idx == 1));

        // Day after match: slot 0 -> 301, slot 1 already 300 (skipped), slot 2 -> 300
        assert!(edits.iter().any(|e| e.date == "2026-09-10" && e.slot_idx == 0 && e.new_session_id == 301));
        assert!(edits.iter().any(|e| e.date == "2026-09-10" && e.slot_idx == 2 && e.new_session_id == 300));
    }

    #[test]
    fn optimize_coach_assignments_covers_all_balances_load_and_minimizes_diff() {
        let cat = |cat_id: i32, can_assign: bool, is_assigned: bool, stars: i32| BridgeCoachCategory {
            cat_id,
            can_assign,
            is_assigned,
            stars,
        };

        let live = BridgeCoachAssignments {
            coaches: vec![
                // GK specialist (2 assignable categories: 0, 1)
                BridgeCoachEntry {
                    person_id: 1,
                    internal_id: 101,
                    name: "GK Coach".into(),
                    categories: (0..=8)
                        .map(|id| cat(id, id <= 1, id == 0, if id <= 1 { 18 } else { 0 }))
                        .collect(),
                },
                // Fitness specialist (2 assignable categories: 2, 3)
                BridgeCoachEntry {
                    person_id: 2,
                    internal_id: 102,
                    name: "Fitness Coach".into(),
                    categories: (0..=8)
                        .map(|id| cat(id, id == 2 || id == 3, false, if id == 2 || id == 3 { 16 } else { 0 }))
                        .collect(),
                },
                // General coaches able to cover 4..=8 (and already over-assigned to 4..=8)
                BridgeCoachEntry {
                    person_id: 3,
                    internal_id: 103,
                    name: "Coach A".into(),
                    categories: (0..=8)
                        .map(|id| cat(id, id >= 4, id >= 4, if id >= 4 { 15 } else { 0 }))
                        .collect(),
                },
                BridgeCoachEntry {
                    person_id: 4,
                    internal_id: 104,
                    name: "Coach B".into(),
                    categories: (0..=8)
                        .map(|id| cat(id, id >= 4, false, if id >= 4 { 14 } else { 0 }))
                        .collect(),
                },
                BridgeCoachEntry {
                    person_id: 5,
                    internal_id: 105,
                    name: "Coach C".into(),
                    categories: (0..=8)
                        .map(|id| cat(id, id >= 4, false, if id >= 4 { 13 } else { 0 }))
                        .collect(),
                },
            ],
            workloads: Vec::new(),
            best_stars: Vec::new(),
        };

        let plan = optimize_coach_assignments(&live, Lang::En);
        assert_eq!(plan.total_categories, 9);
        assert_eq!(plan.covered_categories, 9);

        // Apply diff onto live state and verify invariants
        let mut assigned: HashMap<(i64, i32), bool> = HashMap::new();
        for c in &live.coaches {
            for k in &c.categories {
                assigned.insert((c.internal_id, k.cat_id), k.is_assigned);
            }
        }
        for ch in &plan.changes {
            let coach = live
                .coaches
                .iter()
                .find(|c| c.internal_id == ch.coach_internal_id)
                .unwrap();
            let cat_entry = coach.categories.iter().find(|k| k.cat_id == ch.cat_id).unwrap();
            assert!(cat_entry.can_assign, "attempted change on non-assignable category");
            assert_ne!(cat_entry.is_assigned, ch.assign, "redundant change emitted");
            assigned.insert((ch.coach_internal_id, ch.cat_id), ch.assign);
        }

        // Every category 0..=8 covered, max load per coach <= 2
        for cat_id in 0..=8 {
            assert!(
                live.coaches
                    .iter()
                    .any(|c| assigned[&(c.internal_id, cat_id)]),
                "category {cat_id} uncovered"
            );
        }
        for c in &live.coaches {
            let load = (0..=8).filter(|&id| assigned[&(c.internal_id, id)]).count();
            assert!((1..=2).contains(&load), "coach {} unbalanced load {load}", c.name);
        }
        // Specialists assigned to both their categories
        assert!(assigned[&(101, 0)] && assigned[&(101, 1)]);
        assert!(assigned[&(102, 2)] && assigned[&(102, 3)]);

        // Re-running on the resulting state produces 0 changes (minimal diff)
        let mut updated = live;
        for c in &mut updated.coaches {
            for k in &mut c.categories {
                k.is_assigned = assigned[&(c.internal_id, k.cat_id)];
            }
        }
        let rerun = optimize_coach_assignments(&updated, Lang::En);
        assert!(rerun.changes.is_empty());
    }
}
