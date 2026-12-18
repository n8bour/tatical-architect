//! FM27 Training Optimizer: verified FM27 session/focus/OOP role constants and
//! pure-Rust planners for weekly schedules, rest/intensity rules, individual training,
//! mentoring groups, live calendar edits, and coaching assignments.

use crate::data::{attr_name, l, role_by_id, ti_val};
use crate::engine::scoring::{slot_score, training_plan, FitMode};
use crate::types::{
    AdditionalFocusSpec, Attr, AttrLookup, AuditReport, BridgeCalendarDay, BridgeCoachAssignments,
    BridgeCoachEntry, BridgeFmSchedule, BridgeSeasonFixture, BridgeSeasonScan, CalendarSlotEdit,
    CoachAssignmentPlan, CoachCategoryChange, IndividualTrainingRec, Lang,
    LiveTacticalEffectiveness, MentoringGroupRec, MentoringMember, OptimizedTrainingPlan, Player,
    PosGroup, RestConditionRule, Role, ScheduleMode, ScheduleTemplateSource, SeasonScheduleRules,
    SeasonWeekPlan, SlotAssignment, Tactic, TrainingAreaPriority, TrainingIntensity,
    TrainingScheduleTemplate, TrainingSessionSpec,
    WeeklyDayPlan,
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
    fit_mode: FitMode,
    live_te: Option<&LiveTacticalEffectiveness>,
    lang: Lang,
) -> OptimizedTrainingPlan {
    let base = training_plan(tactic, players, audit, lang);
    let mut areas = base.areas;
    if let Some(te) = live_te {
        weight_by_live_understanding(&mut areas, te, lang);
    }
    let cohesion_needed = base.cohesion;

    let week = build_week_plan(&areas, cohesion_needed, mode);
    let rest_rules = build_rest_rules(tactic, players, lang);
    let individual = build_individual_recs(tactic, players, fit_mode, lang);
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

fn build_week_grid(
    areas: &[TrainingAreaPriority],
    cohesion_needed: bool,
    mode: ScheduleMode,
) -> [[i32; 3]; 7] {
    let top = |i: usize| top_tactical_session(areas, i);
    let bond = if cohesion_needed { 400 } else { 300 };

    match mode {
        // Pre-Season: high physical foundation (304/303) paired with Recovery (301),
        // Tactical Shape (top(0..3)), Ball Work (200..203), Team Bonding (400), and Rest (300).
        ScheduleMode::PreSeason => [
            [304, top(0), 301],
            [top(1), 203, 300],
            [303, top(2), 200],
            [top(3), 201, 301],
            [303, 202, bond],
            [top(0), 101, 300],
            [301, 400, 300],
        ],
        // No Match: maximum growth week — Morning Tactical (top(0..4)), Afternoon Development,
        // Evening Rest / Team Bonding / Light Conditioning, plus Sunday full Rest.
        ScheduleMode::NoMatch => [
            [top(0), 200, 302],
            [top(1), 203, 300],
            [top(2), 201, 400],
            [top(3), 202, 302],
            [top(4), 200, 300],
            [top(0), 203, bond],
            [300, 300, 300],
        ],
        // One Match (Sat/Sun rhythm): Mon-Thu tactical + development, Fri Match Prep (Ball Progression) + Corners,
        // Sat Match Day (skipped on live match days), Sun Recovery.
        ScheduleMode::OneMatch => [
            [top(0), 200, bond],
            [top(1), 203, 300],
            [top(2), 201, 302],
            [top(3), 202, 300],
            [101, 106, 300],
            [102, 300, 300],
            [301, 300, 300],
        ],
        // Two Matches (Wed + Sat/Sun rhythm): Recovery after matches, Match Prep + set pieces before matches.
        ScheduleMode::TwoMatches => [
            [301, 300, 300],
            [101, 106, 300],
            [102, 300, 300],
            [301, 300, 300],
            [101, 107, 300],
            [102, 300, 300],
            [301, 300, 300],
        ],
    }
}

fn build_week_plan(
    areas: &[TrainingAreaPriority],
    cohesion_needed: bool,
    mode: ScheduleMode,
) -> Vec<WeeklyDayPlan> {
    build_week_grid(areas, cohesion_needed, mode)
        .into_iter()
        .enumerate()
        .map(|(day_idx, sessions)| WeeklyDayPlan { day_idx, sessions })
        .collect()
}

/// Raise the areas FM's own Tactical Effectiveness report shows as least understood: since
/// 27.2.0 delegated training also prioritises the weakest areas (FMPortugal patch notes).
fn weight_by_live_understanding(
    areas: &mut Vec<TrainingAreaPriority>,
    te: &LiveTacticalEffectiveness,
    lang: Lang,
) {
    for &(key, pct) in &te.tu_areas {
        let extra = match pct {
            0..50 => 3,
            50..60 => 1,
            _ => continue,
        };
        let why = match lang {
            Lang::Pt => format!("FM: compreendida a {pct}%."),
            Lang::En => format!("FM: {pct}% understood."),
        };
        match areas.iter_mut().find(|a| a.key == key) {
            Some(a) => {
                a.weight += extra;
                a.why.push(why);
            }
            None => areas.push(TrainingAreaPriority {
                key,
                weight: extra,
                why: vec![why],
            }),
        }
    }
    areas.sort_by_key(|a| std::cmp::Reverse(a.weight));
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

/// FM27 rest rule (ZaZ's schedules, FMPortugal training guide): Double Intensity for players in
/// good or excellent condition, no pitch or gym work below that. Training injuries are only rolled
/// on training days, and FM27's training load is low enough to train hard at good condition.
/// The one exception: an extreme pressing/tempo tactic with an injury-prone squad caps at Normal.
fn build_rest_rules(tactic: &Tactic, players: &[Player], lang: Lang) -> Vec<RestConditionRule> {
    let trigger = ti_val(tactic, "trigger") as i32;
    let tempo = ti_val(tactic, "tempo") as i32;
    let def_trans = ti_val(tactic, "def_trans");
    let demand_score = (trigger - 2) + (tempo - 2) + i32::from(def_trans == 2);
    let fragile = demand_score >= 3 && squad_avg_hid(players, "inj", 10.0) >= 12.5;

    let rest = l(
        lang,
        "Abaixo de boa condição: sem treino de campo nem ginásio (as lesões de treino só se sorteiam em dias de treino).",
        "Below good condition: no pitch or gym work (training injuries are only rolled on training days).",
    );
    let (fit_id, fit_reason) = if fragile {
        (
            2,
            l(
                lang,
                "Boa condição, mas pressão extrema e plantel propenso a lesões: manter normal.",
                "Good condition, but extreme pressing with an injury-prone squad: cap at normal.",
            ),
        )
    } else {
        (
            3,
            l(
                lang,
                "Boa ou excelente condição: dupla intensidade, como nos planos de ZaZ para o FM27.",
                "Good or excellent condition: double intensity, as in ZaZ's FM27 schedules.",
            ),
        )
    };
    let spec = [
        (0, 0, rest),
        (1, 0, rest),
        (2, 0, rest),
        (3, fit_id, fit_reason),
        (4, fit_id, fit_reason),
    ];

    spec.into_iter()
        .map(|(tier, intensity_id, reason)| RestConditionRule {
            tier,
            intensity_id,
            intensity_label: rest_intensity_label(intensity_id),
            reason: reason.to_string(),
        })
        .collect()
}

fn best_slot_for_non_starter<'a>(
    player: &Player,
    tactic: &'a Tactic,
    fit_mode: FitMode,
) -> Option<&'a SlotAssignment> {
    if tactic.slots.is_empty() {
        return None;
    }
    let is_gk = player.is_only_gk();
    tactic
        .slots
        .iter()
        .filter(|s| !is_gk || s.ip_code == "GK")
        .max_by_key(|s| slot_score(player, tactic, s, fit_mode))
        .or_else(|| tactic.slots.iter().max_by_key(|s| slot_score(player, tactic, s, fit_mode)))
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
    fit_mode: FitMode,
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
        let (slot_code, ip_id, oop_id) = match best_slot_for_non_starter(player, tactic, fit_mode) {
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

/// Most groups the app suggests at once (app choice, not an FM27 limit).
const MAX_MENTORING_GROUPS: usize = 6;

fn mentoring_member(p: &Player, is_mentor: bool) -> MentoringMember {
    let default_age = if is_mentor { 25.0 } else { 18.0 };
    MentoringMember {
        player_id: p.id.clone(),
        player_name: p.name.clone(),
        is_mentor,
        age: p.age.unwrap_or(default_age).round().clamp(15.0, 50.0) as u8,
        prof: to_opt_u8(pers_val(p, "professionalism", "pro")),
        det: to_opt_u8(p.attr(Attr::Det)),
    }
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
        // App choice: a high-Controversy senior is not trusted as a mentor.
        let high_con = pers_val(p, "controversy", "con").is_some_and(|v| v >= 15.0);
        let unit = player_unit(p, &slot_by_pid);

        if age >= 25.0 {
            if low_prof || low_det || high_con {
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

        let group_name = match unit {
            "GK" => l(lang, "Guarda-redes", "Goalkeepers"),
            "DEF" => l(lang, "Defesas", "Defenders"),
            "MID" => l(lang, "Médios", "Midfielders"),
            _ => l(lang, "Avançados", "Attackers"),
        };
        // FM27 requires groups of exactly three; the app builds them as one mentor + two mentees.
        for (n, (&(mentor, quality), pair)) in
            mentors.iter().zip(mentees.as_chunks::<2>().0).enumerate()
        {
            let members = vec![
                mentoring_member(mentor, true),
                mentoring_member(pair[0].0, false),
                mentoring_member(pair[1].0, false),
            ];
            let score = quality * 2.0 + (pair[0].1 + pair[1].1) / 2.0;
            let reason = format!(
                "{group_name} · 1 {} + 2 {}",
                l(lang, "mentor", "mentor"),
                l(lang, "jovens", "mentees")
            );
            candidates.push((
                score,
                MentoringGroupRec {
                    name: format!("{group_name} {}", n + 1),
                    unit,
                    members,
                    reason,
                },
            ));
        }
    }

    candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
    candidates.truncate(MAX_MENTORING_GROUPS);
    let groups = candidates.into_iter().map(|(_, g)| g).collect();

    (groups, unsafe_mentors)
}

fn push_day_slot_edits(
    day: &BridgeCalendarDay,
    target: [i32; 3],
    edits: &mut Vec<CalendarSlotEdit>,
) {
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
fn spread_friendlies(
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
    // Earliest-first packing is optimal for "do `remaining` more days fit around `taken`?".
    let fits = |taken: &[i64], remaining: usize| {
        let mut taken = taken.to_vec();
        (0..remaining).all(|_| match (start..end).find(|&d| free(d, &taken)) {
            Some(d) => {
                taken.push(d);
                true
            }
            None => false,
        })
    };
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

fn is_leap_year(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn days_in_month(y: i32, m: u32) -> u32 {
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

fn weekday_mon0_from_days(days: i64) -> usize {
    // 1970-01-01 was a Thursday (index 3 in Mon=0..Sun=6).
    (days + 3).rem_euclid(7) as usize
}

/// Return weekday index (`Mon = 0 .. Sun = 6`) for a Gregorian `(year, month, day)`.
pub fn weekday_mon0(y: i32, m: u32, d: u32) -> usize {
    weekday_mon0_from_days(ymd_to_days(y, m, d))
}

fn format_ymd(y: i32, m: u32, d: u32) -> String {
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

/// One week of Freedom78's season blueprint (FMPortugal, 44 `.fmf` schedules).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freedom78Week {
    /// `Preseason W1..W4`.
    Preseason(u8),
    /// `<phase> <theme 1..4> - <theme name> - <variant>`.
    Cycle {
        phase: &'static str,
        theme: u8,
        variant: &'static str,
    },
}

/// Pick the Freedom78 schedule for a week.
/// - Preseason weeks run W1→W4 in order; a preseason longer than 4 weeks stays on W4.
/// - Season phase from the week's month: Development (Jun–Nov), Consolidation (Dec–Feb),
///   Season Run-In (Mar–May).
/// - Theme cycles 1→4 from the first competitive week, so rescans keep the same theme per week.
/// - Variant from the week's fixtures: none → No Match, one → Sat Match, two or more → Wed Sat Matches.
pub fn freedom78_week(
    week_days: i64,
    preseason: bool,
    preseason_idx: usize,
    first_comp_monday: Option<i64>,
    fixture_count: usize,
) -> Freedom78Week {
    if preseason {
        return Freedom78Week::Preseason(preseason_idx.min(3) as u8 + 1);
    }
    let (_, month, _) = days_to_ymd(week_days);
    let phase = match month {
        12 | 1 | 2 => "Consolidation",
        3..=5 => "Season Run-In",
        _ => "Development",
    };
    let anchor = first_comp_monday.unwrap_or(week_days);
    let theme = ((week_days - anchor) / 7).rem_euclid(4) as u8 + 1;
    let variant = match fixture_count {
        0 => "No Match",
        1 => "Sat Match",
        _ => "Wed Sat Matches",
    };
    Freedom78Week::Cycle {
        phase,
        theme,
        variant,
    }
}

/// Lowercase, en/em dashes as `-`, single spaces: `.fmf` titles mix dash styles.
fn normalize_schedule_name(name: &str) -> String {
    name.replace(['–', '—'], "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The loaded native FM template matching a Freedom78 week, by name.
pub fn find_freedom78_template(
    templates: &[TrainingScheduleTemplate],
    week: Freedom78Week,
) -> Option<&TrainingScheduleTemplate> {
    let matches = |name: &str| {
        let n = normalize_schedule_name(name);
        match week {
            Freedom78Week::Preseason(w) => n.starts_with(&format!("preseason w{w} ")),
            Freedom78Week::Cycle {
                phase,
                theme,
                variant,
            } => {
                n.starts_with(&format!("{} {theme} - ", phase.to_lowercase()))
                    && n.ends_with(&format!("- {}", variant.to_lowercase()))
            }
        }
    };
    templates
        .iter()
        .find(|t| t.fm_schedule.is_some() && matches(&t.name))
}

/// Return the 4 built-in App Meta weekly schedule templates derived from `plan`.
pub fn builtin_app_schedule_templates(plan: &OptimizedTrainingPlan) -> Vec<TrainingScheduleTemplate> {
    const SPECS: [(&str, &str, ScheduleMode); 4] = [
        ("preset:meta_preseason", "Meta Pre-Season", ScheduleMode::PreSeason),
        ("preset:meta_nomatch", "Meta No Match (Max Growth)", ScheduleMode::NoMatch),
        ("preset:meta_1match", "Meta 1 Match", ScheduleMode::OneMatch),
        ("preset:meta_2matches", "Meta 2 Matches", ScheduleMode::TwoMatches),
    ];

    SPECS
        .into_iter()
        .map(|(id, name, mode)| TrainingScheduleTemplate {
            id: id.to_string(),
            name: name.to_string(),
            category: "App Meta".to_string(),
            source: ScheduleTemplateSource::AppPreset,
            fm_schedule: None,
            grid: Some(build_week_grid(&plan.areas, plan.cohesion_needed, mode)),
            recommended_mode: Some(mode),
        })
        .collect()
}

/// Convert a live FM27 `BridgeFmSchedule` into a `TrainingScheduleTemplate` with inferred mode.
pub fn fm_schedule_to_template(s: &BridgeFmSchedule) -> TrainingScheduleTemplate {
    let id = if s.is_custom {
        format!("fm:custom:{}", s.uid)
    } else {
        format!("fm:builtin:{}", s.uid)
    };
    let source = if s.is_custom {
        ScheduleTemplateSource::FmCustom
    } else {
        ScheduleTemplateSource::FmBuiltin
    };

    let cat_low = s.category.to_lowercase();
    let name_low = s.name.to_lowercase();
    let desc_low = s.description.as_deref().unwrap_or("").to_lowercase();
    let has_any = |needles: &[&str]| {
        needles
            .iter()
            .any(|n| cat_low.contains(n) || name_low.contains(n) || desc_low.contains(n))
    };

    let recommended_mode = if has_any(&[
        "pre-season",
        "preseason",
        "pre season",
        "pré-época",
        "pre-epoca",
        "pre epoca",
    ]) {
        Some(ScheduleMode::PreSeason)
    } else if has_any(&["no match", "0 match", "sem jogo", "free week"]) {
        Some(ScheduleMode::NoMatch)
    } else if has_any(&[
        "2 match",
        "two match",
        "2 jogos",
        "wed sat",
        "wed & sat",
        "wed/sat",
        "midweek",
    ]) {
        Some(ScheduleMode::TwoMatches)
    } else if has_any(&["1 match", "one match", "1 jogo", "sat match", "sun match"]) {
        Some(ScheduleMode::OneMatch)
    } else {
        match s.match_variant {
            0 => Some(ScheduleMode::NoMatch),
            1 => Some(ScheduleMode::OneMatch),
            v if v >= 2 => Some(ScheduleMode::TwoMatches),
            _ => None,
        }
    };

    TrainingScheduleTemplate {
        id,
        name: s.name.clone(),
        category: s.category.clone(),
        source,
        fm_schedule: Some(s.clone()),
        grid: None,
        recommended_mode,
    }
}

fn normalize_session_token(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.trim().chars() {
        let mapped = match ch {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            c if c.is_ascii_alphanumeric() => c.to_ascii_lowercase(),
            _ => ' ',
        };
        if mapped == ' ' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(mapped);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Resolve a JSON integer ID or English/Portuguese session name (with aliases) to an FM27 session ID.
pub fn resolve_session_id_by_name_or_id(v: &serde_json::Value) -> Result<i32, String> {
    if let Some(n) = v.as_i64() {
        let id = i32::try_from(n).map_err(|_| format!("training session id out of range: {n}"))?;
        // Legacy alias: FM27 rejects session id 109 on live calendars; map to 101 (Ball Progression).
        let id = if id == 109 { 101 } else { id };
        return training_session(id)
            .map(|s| s.id)
            .ok_or_else(|| format!("unknown training session id: {id}"));
    }
    let raw = v.as_str().ok_or_else(|| {
        format!("expected training session integer ID or string name, found {v}")
    })?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty training session name".to_string());
    }
    if let Ok(id) = trimmed.parse::<i32>() {
        let id = if id == 109 { 101 } else { id };
        return training_session(id)
            .map(|s| s.id)
            .ok_or_else(|| format!("unknown training session id: {id}"));
    }

    let norm = normalize_session_token(trimmed);
    for spec in TRAINING_SESSIONS {
        if normalize_session_token(spec.en) == norm || normalize_session_token(spec.pt) == norm {
            return Ok(spec.id);
        }
    }

    const ALIASES: &[(&str, i32)] = &[
        ("passing", 0),
        ("buildup", 1),
        ("chances", 2),
        ("ip shape", 3),
        ("in possession", 3),
        ("loe", 4),
        ("pressing", 5),
        ("trap", 6),
        ("oop shape", 7),
        ("out of possession", 7),
        ("match prep", 101),
        ("match preparation", 101),
        ("preparacao de jogo", 101),
        ("matchday", 101),
        ("match day", 101),
        ("individual", 200),
        ("individual dev", 200),
        ("attacking ball", 201),
        ("defensive ball", 202),
        ("possession ball", 203),
        ("off", 300),
        ("day off", 300),
        ("rest", 300),
        ("recover", 301),
        ("recovery", 301),
        ("light fitness", 302),
        ("fitness", 303),
        ("physical", 303),
        ("bonding", 400),
        ("coesao", 400),
        ("community", 401),
    ];

    for &(alias, id) in ALIASES {
        if norm == alias {
            return Ok(id);
        }
    }

    Err(format!("unknown training session: '{trimmed}'"))
}

fn parse_recommended_mode_json(v: Option<&serde_json::Value>) -> Result<Option<ScheduleMode>, String> {
    let Some(val) = v else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    if let Ok(mode) = serde_json::from_value::<ScheduleMode>(val.clone()) {
        return Ok(Some(mode));
    }
    let s = val
        .as_str()
        .ok_or_else(|| format!("recommended_mode must be a string, found {val}"))?;
    match normalize_session_token(s).as_str() {
        "preseason" | "pre season" => Ok(Some(ScheduleMode::PreSeason)),
        "nomatch" | "no match" | "0 match" | "0 matches" => Ok(Some(ScheduleMode::NoMatch)),
        "onematch" | "one match" | "1 match" => Ok(Some(ScheduleMode::OneMatch)),
        "twomatches" | "two matches" | "2 matches" | "2 match" => Ok(Some(ScheduleMode::TwoMatches)),
        _ => Err(format!("unknown recommended_mode: '{s}'")),
    }
}

fn slugify_template_name(name: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = true;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
    }
    if slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "schedule".to_string()
    } else {
        slug
    }
}

fn parse_single_schedule_object(
    obj: &serde_json::Map<String, serde_json::Value>,
    used_ids: &mut HashSet<String>,
) -> Result<TrainingScheduleTemplate, String> {
    let name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "schedule object is missing a non-empty 'name' string".to_string())?
        .to_string();

    let category = obj
        .get("category")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Imported")
        .to_string();

    let recommended_mode = parse_recommended_mode_json(
        obj.get("recommended_mode")
            .or_else(|| obj.get("recommendedMode"))
            .or_else(|| obj.get("mode")),
    )?;

    let grid_val = obj
        .get("grid")
        .or_else(|| obj.get("days"))
        .or_else(|| obj.get("sessions"))
        .ok_or_else(|| format!("schedule '{name}' is missing 'grid' (or 'days'/'sessions')"))?;

    let day_arr = grid_val
        .as_array()
        .ok_or_else(|| format!("schedule '{name}': grid must be a 7-element array"))?;
    if day_arr.len() != 7 {
        return Err(format!(
            "schedule '{name}': expected 7 days in grid, found {}",
            day_arr.len()
        ));
    }

    let mut grid = [[300_i32; 3]; 7];
    for (d_idx, day_val) in day_arr.iter().enumerate() {
        let slots = if let Some(arr) = day_val.as_array() {
            arr
        } else if let Some(arr) = day_val.get("sessions").and_then(|v| v.as_array()) {
            arr
        } else {
            return Err(format!(
                "schedule '{name}' day {}: expected a 3-slot array",
                d_idx + 1
            ));
        };
        if slots.len() != 3 {
            return Err(format!(
                "schedule '{name}' day {}: expected 3 slots, found {}",
                d_idx + 1,
                slots.len()
            ));
        }
        for (s_idx, slot_val) in slots.iter().enumerate() {
            grid[d_idx][s_idx] = resolve_session_id_by_name_or_id(slot_val).map_err(|e| {
                format!("schedule '{name}' day {} slot {}: {e}", d_idx + 1, s_idx + 1)
            })?;
        }
    }

    let base_id = format!("json:{}", slugify_template_name(&name));
    let mut id = base_id.clone();
    let mut suffix = 2_usize;
    while !used_ids.insert(id.clone()) {
        id = format!("{base_id}-{suffix}");
        suffix += 1;
    }

    Ok(TrainingScheduleTemplate {
        id,
        name,
        category,
        source: ScheduleTemplateSource::ImportedJson,
        fm_schedule: None,
        grid: Some(grid),
        recommended_mode,
    })
}

/// Parse one or more weekly schedule templates from a JSON string (single object, array, or `{ "schedules": [...] }`).
pub fn parse_schedule_templates_json(json_str: &str) -> Result<Vec<TrainingScheduleTemplate>, String> {
    let root: serde_json::Value =
        serde_json::from_str(json_str).map_err(|e| format!("invalid JSON: {e}"))?;

    let items: Vec<&serde_json::Value> = match &root {
        serde_json::Value::Array(arr) => arr.iter().collect(),
        serde_json::Value::Object(map) => {
            let has_grid_key = map.contains_key("grid")
                || map.contains_key("days")
                || map.contains_key("sessions");
            if let Some(scheds) = map.get("schedules").filter(|_| !has_grid_key) {
                scheds
                    .as_array()
                    .ok_or_else(|| "'schedules' field must be a JSON array".to_string())?
                    .iter()
                    .collect()
            } else {
                vec![&root]
            }
        }
        _ => {
            return Err(
                "expected a schedule JSON object, array, or { \"schedules\": [...] } wrapper"
                    .to_string(),
            );
        }
    };

    if items.is_empty() {
        return Err("JSON contains no schedule templates".to_string());
    }

    let mut used_ids = HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("schedule entry #{}: expected a JSON object", idx + 1))?;
        out.push(parse_single_schedule_object(obj, &mut used_ids)?);
    }
    Ok(out)
}

/// Export templates that have a 7×3 weekly grid as pretty JSON `{ "schedules": [...] }`.
pub fn export_schedule_templates_json(
    templates: &[TrainingScheduleTemplate],
) -> Result<String, String> {
    let schedules: Vec<serde_json::Value> = templates
        .iter()
        .filter_map(|tpl| {
            let grid = tpl.grid?;
            Some(serde_json::json!({
                "name": tpl.name,
                "category": tpl.category,
                "recommended_mode": tpl.recommended_mode,
                "grid": grid,
            }))
        })
        .collect();

    if schedules.is_empty() {
        return Err("no templates with a weekly grid to export".to_string());
    }

    serde_json::to_string_pretty(&serde_json::json!({ "schedules": schedules }))
        .map_err(|e| format!("failed to serialize schedule JSON: {e}"))
}

fn format_fixture_label(date: &str, f: &BridgeSeasonFixture) -> String {
    const WD: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const MON: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let comp = if f.comp_name.trim().is_empty() {
        if f.is_friendly {
            "Friendly"
        } else {
            "Match"
        }
    } else {
        f.comp_name.trim()
    };
    if let Some((y, m, d)) = parse_ymd(date) {
        let wd = WD[weekday_mon0(y, m, d)];
        let mon = MON[(m as usize).saturating_sub(1).min(11)];
        format!("{wd} {d} {mon} · {comp}")
    } else {
        format!("{date} · {comp}")
    }
}

/// Plan weekly training templates across a season (`start_date..=end_date`, capped at 52 weeks)
/// from live fixtures and user `SeasonScheduleRules`.
pub fn plan_season_schedules(
    start_date: &str,
    end_date: &str,
    fixtures: &[BridgeSeasonFixture],
    rules: &SeasonScheduleRules,
    templates: &[TrainingScheduleTemplate],
) -> Vec<SeasonWeekPlan> {
    let parsed_fixtures: Vec<(i64, &BridgeSeasonFixture)> = fixtures
        .iter()
        .filter_map(|f| parse_ymd(&f.date).map(|(y, m, d)| (ymd_to_days(y, m, d), f)))
        .collect();

    let start_days = parse_ymd(start_date)
        .map(|(y, m, d)| ymd_to_days(y, m, d))
        .or_else(|| parsed_fixtures.iter().map(|&(d, _)| d).min());
    let Some(start_days) = start_days else {
        return Vec::new();
    };
    let start_mon_days = start_days - weekday_mon0_from_days(start_days) as i64;

    let latest_fix_days = parsed_fixtures.iter().map(|&(d, _)| d).max();
    let end_opt = parse_ymd(end_date).map(|(y, m, d)| ymd_to_days(y, m, d));
    let raw_end_days = match (end_opt, latest_fix_days) {
        (Some(e), Some(f)) => e.max(f),
        (Some(e), None) => e,
        (None, Some(f)) => f,
        (None, None) => return Vec::new(),
    };
    let end_mon_days = raw_end_days - weekday_mon0_from_days(raw_end_days) as i64;
    if end_mon_days < start_mon_days {
        return Vec::new();
    }

    let first_comp_days = parsed_fixtures
        .iter()
        .filter(|&&(_, f)| !f.is_friendly)
        .map(|&(d, _)| d)
        .min();
    let first_comp_monday = first_comp_days.map(|d| d - weekday_mon0_from_days(d) as i64);
    let mut preseason_idx = 0_usize;

    let mut weeks = Vec::new();
    let mut w_days = start_mon_days;
    while w_days <= end_mon_days && weeks.len() < 52 {
        let w_end_days = w_days + 6;
        let (sy, sm, sd) = days_to_ymd(w_days);
        let (ey, em, ed) = days_to_ymd(w_end_days);
        let week_start = format_ymd(sy, sm, sd);
        let week_end = format_ymd(ey, em, ed);

        let mut week_fixtures: Vec<(i64, &BridgeSeasonFixture)> = parsed_fixtures
            .iter()
            .copied()
            .filter(|&(d, _)| d >= w_days && d <= w_end_days)
            .collect();
        week_fixtures.sort_by_key(|&(d, _)| d);

        let all_friendly = !week_fixtures.is_empty() && week_fixtures.iter().all(|(_, f)| f.is_friendly);
        let is_preseason = match first_comp_days {
            Some(first_comp) => {
                w_end_days < first_comp || (all_friendly && w_days < first_comp)
            }
            None => all_friendly,
        };

        let mode = if is_preseason {
            ScheduleMode::PreSeason
        } else {
            match week_fixtures.len() {
                0 => ScheduleMode::NoMatch,
                1 => ScheduleMode::OneMatch,
                _ => ScheduleMode::TwoMatches,
            }
        };

        let override_tpl = rules
            .override_for_week(&week_start)
            .and_then(|oid| templates.iter().find(|t| t.id == oid));
        let blueprint_tpl = rules
            .freedom78_blueprint
            .then(|| {
                let week = freedom78_week(
                    w_days,
                    is_preseason,
                    preseason_idx,
                    first_comp_monday,
                    week_fixtures.len(),
                );
                find_freedom78_template(templates, week)
            })
            .flatten();
        if is_preseason {
            preseason_idx += 1;
        }
        let (chosen, is_overridden) = match override_tpl.or(blueprint_tpl) {
            Some(tpl) => (Some(tpl), override_tpl.is_some()),
            None => {
                let target_id = rules.get(mode);
                let found = templates
                    .iter()
                    .find(|t| t.id == target_id)
                    .or_else(|| templates.iter().find(|t| t.recommended_mode == Some(mode)))
                    .or_else(|| templates.first());
                (found, false)
            }
        };

        let (template_id, template_name, uses_native_fm_schedule) = match chosen {
            Some(tpl) => (
                tpl.id.clone(),
                tpl.name.clone(),
                tpl.fm_schedule.is_some(),
            ),
            None => {
                let target_id = rules.get(mode);
                (target_id.to_string(), target_id.to_string(), false)
            }
        };

        let match_dates = week_fixtures
            .iter()
            .map(|(_, f)| f.date.clone())
            .collect();
        let match_labels = week_fixtures
            .iter()
            .map(|(_, f)| format_fixture_label(&f.date, f))
            .collect();

        weeks.push(SeasonWeekPlan {
            week_start,
            week_end,
            mode,
            match_dates,
            match_labels,
            template_id,
            template_name,
            uses_native_fm_schedule,
            is_overridden,
        });

        w_days += 7;
    }

    weeks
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
        auto_pick_xi(&mut tactic, &squad, FitMode::Pure);
        (tactic, squad)
    }

    #[test]
    fn rest_rules_cap_good_condition_at_normal_for_pressing_with_injury_prone_squad() {
        let (mut tactic, mut squad) = test_squad_and_tactic();
        let inj = ScoutHid::KEYS[ScoutHid::Inj as usize];
        for p in &mut squad {
            p.hid.insert(inj.into(), 16.0);
        }
        let tiers = |t: &Tactic, s: &[Player]| -> Vec<i32> {
            build_rest_rules(t, s, Lang::En)
                .iter()
                .map(|r| r.intensity_id)
                .collect()
        };

        tactic.ti.insert("trigger".into(), 4);
        tactic.ti.insert("tempo".into(), 4);
        assert_eq!(tiers(&tactic, &squad), [0, 0, 0, 2, 2]);

        // Same squad, no pressing demand: back to the ZaZ rule.
        tactic.ti.insert("trigger".into(), 2);
        tactic.ti.insert("tempo".into(), 2);
        tactic.ti.insert("def_trans".into(), 1);
        assert_eq!(tiers(&tactic, &squad), [0, 0, 0, 3, 3]);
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

        assert_eq!(TRAINING_SESSIONS.len(), 28);
        let sess_ids: HashSet<i32> = TRAINING_SESSIONS.iter().map(|s| s.id).collect();
        assert_eq!(sess_ids.len(), 28);
        for id in (0..=7)
            .chain(100..=108)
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
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);

        for mode in [
            ScheduleMode::PreSeason,
            ScheduleMode::OneMatch,
            ScheduleMode::TwoMatches,
            ScheduleMode::NoMatch,
        ] {
            let plan = optimize_training(&tactic, &squad, &audit, mode, FitMode::Pure, None, Lang::En);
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
                let expected = if idx < 3 { 0 } else { 3 };
                assert_eq!(rr.intensity_id, expected, "tier {idx}");
            }
        }

        let plan = optimize_training(
            &tactic,
            &squad,
            &audit,
            ScheduleMode::OneMatch,
            FitMode::Pure,
            None,
            Lang::En,
        );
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
            assert_eq!(g.members.len(), 3, "FM27 groups hold exactly three players");
            assert_eq!(g.members.iter().filter(|m| m.is_mentor).count(), 1);
            assert!(g
                .members
                .iter()
                .all(|m| m.player_name != "Veteran Bad Mentor"));
        }
        assert!(!plan.mentoring_groups.is_empty());
        assert!(plan.mentoring_groups.len() <= MAX_MENTORING_GROUPS);
    }

    #[test]
    fn high_controversy_veteran_is_kept_out_of_mentoring() {
        let (tactic, mut squad) = test_squad_and_tactic();
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);
        let mentor = optimize_training(
            &tactic,
            &squad,
            &audit,
            ScheduleMode::OneMatch,
            FitMode::Pure,
            None,
            Lang::En,
        )
            .mentoring_groups
            .iter()
            .flat_map(|g| &g.members)
            .find(|m| m.is_mentor)
            .map(|m| m.player_id.clone())
            .expect("fixture squad yields a mentor");
        let p = squad.iter_mut().find(|p| p.id == mentor).unwrap();
        p.pers.insert("controversy".into(), 17.0);
        let name = p.name.clone();

        let plan = optimize_training(
            &tactic,
            &squad,
            &audit,
            ScheduleMode::OneMatch,
            FitMode::Pure,
            None,
            Lang::En,
        );
        assert!(plan.unsafe_mentors.contains(&name));
        assert!(plan
            .mentoring_groups
            .iter()
            .flat_map(|g| &g.members)
            .all(|m| m.player_id != mentor));
    }

    #[test]
    fn mentors_limit_groups_and_each_player_joins_one() {
        let strong = |id: &str, name: &str| {
            let mut p = make_player(id, name, &["DC"], 30.0, 130.0, 130.0);
            p.pers.insert("professionalism".into(), 16.0);
            p.a.insert(Attr::Det, 16.0);
            p
        };
        // Mentee priority = headroom + youth bonus; headroom 10..=50 ranks m1 lowest.
        let mentee = |i: u32| {
            let ca = 100.0;
            make_player(
                &format!("m{i}"),
                &format!("Mentee {i}"),
                &["DC"],
                19.0,
                ca,
                ca + 10.0 * i as f32,
            )
        };
        let mut players = vec![strong("v1", "Vet One"), strong("v2", "Vet Two")];
        players.extend((1..=5).map(mentee));

        let (groups, unsafe_mentors) = build_mentoring(&players, &[], Lang::En);

        assert!(unsafe_mentors.is_empty());
        assert_eq!(groups.len(), 2);
        let mut ids: Vec<&str> = groups
            .iter()
            .flat_map(|g| g.members.iter().map(|m| m.player_id.as_str()))
            .collect();
        assert_eq!(ids.len(), 6);
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 6, "a player appears in two groups");
        assert!(!ids.contains(&"m1"), "lowest-priority mentee is left out");
    }

    #[test]
    fn build_calendar_week_edits_respects_match_days_and_non_editable_slots() {
        let (tactic, squad) = test_squad_and_tactic();
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);
        let plan = optimize_training(
            &tactic,
            &squad,
            &audit,
            ScheduleMode::OneMatch,
            FitMode::Pure,
            None,
            Lang::En,
        );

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

        // Day before match: slot 0 -> 101 (Ball Progression), slot 1 already 106 (skipped), slot 2 already 300 (skipped)
        assert!(edits.iter().any(|e| e.date == "2026-09-08" && e.slot_idx == 0 && e.new_session_id == 101));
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

    #[test]
    fn civil_date_helpers_handle_leap_years_weekdays_and_mondays() {
        assert_eq!(parse_ymd("2026-07-13"), Some((2026, 7, 13)));
        assert_eq!(parse_ymd("2024-02-29"), Some((2024, 2, 29)));
        assert_eq!(parse_ymd("2025-02-29"), None);
        assert_eq!(parse_ymd("2026-13-01"), None);

        assert_eq!(ymd_to_days(1970, 1, 1), 0);
        assert_eq!(days_to_ymd(0), (1970, 1, 1));
        assert_eq!(weekday_mon0(1970, 1, 1), 3); // Thursday
        assert_eq!(weekday_mon0(2026, 7, 13), 0); // Monday
        assert_eq!(weekday_mon0(2026, 8, 16), 6); // Sunday
        assert_eq!(monday_of_week("2026-08-16").as_deref(), Some("2026-08-10"));
        assert_eq!(monday_of_week("2026-07-13").as_deref(), Some("2026-07-13"));
    }

    #[test]
    fn build_calendar_grid_edits_aligns_weekdays_skips_matches_and_keeps_recovery() {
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

        let grid: [[i32; 3]; 7] = [
            [0, 200, 300],   // Mon
            [1, 203, 300],   // Tue
            [2, 201, 302],   // Wed
            [3, 202, 300],   // Thu
            [109, 106, 300], // Fri
            [109, 300, 300], // Sat
            [301, 300, 300], // Sun
        ];

        // Start on Wednesday 2026-09-09 (match day), Thursday 2026-09-10 (post-match recovery),
        // Friday 2026-09-11 (grid[4] = [109, 106, 300] with slot 0 locked).
        let days = vec![
            mk_day("2026-09-09", true, [(0, false, 999), (1, false, 999), (2, true, 300)]),
            mk_day("2026-09-10", false, [(0, true, 3), (1, true, 202), (2, true, 302)]),
            mk_day("2026-09-11", false, [(0, false, 300), (1, true, 300), (2, true, 300)]),
        ];

        let edits = build_calendar_grid_edits(&days, &grid);
        assert!(edits.iter().all(|e| e.date != "2026-09-09"));
        // Post-match day overrides Thursday grid with [301, 300, 300]
        assert!(edits.iter().any(|e| e.date == "2026-09-10" && e.slot_idx == 0 && e.new_session_id == 301));
        assert!(edits.iter().any(|e| e.date == "2026-09-10" && e.slot_idx == 1 && e.new_session_id == 300));
        assert!(edits.iter().any(|e| e.date == "2026-09-10" && e.slot_idx == 2 && e.new_session_id == 300));
        // Friday uses grid[4], skips locked slot 0, changes slot 1 to 106, skips slot 2 already 300
        assert!(!edits.iter().any(|e| e.date == "2026-09-11" && e.slot_idx == 0));
        assert!(edits.iter().any(|e| e.date == "2026-09-11" && e.slot_idx == 1 && e.new_session_id == 106));
        assert!(!edits.iter().any(|e| e.date == "2026-09-11" && e.slot_idx == 2));
    }

    #[test]
    fn fm_schedule_to_template_infers_modes_for_custom_and_builtin() {
        let mk = |uid: i64, name: &str, category: &str, is_custom: bool, match_variant: i64| BridgeFmSchedule {
            uid,
            name: name.into(),
            category: category.into(),
            is_custom,
            builtin_cat_id: 1,
            match_variant,
            sub_variant: 0,
            description: None,
        };

        let pre = fm_schedule_to_template(&mk(10, "Preseason Fitness", "Pre-Season", false, 0));
        assert_eq!(pre.id, "fm:builtin:10");
        assert_eq!(pre.source, ScheduleTemplateSource::FmBuiltin);
        assert_eq!(pre.recommended_mode, Some(ScheduleMode::PreSeason));

        let no_m = fm_schedule_to_template(&mk(11, "Gegenpress", "Tactical", false, 0));
        assert_eq!(no_m.recommended_mode, Some(ScheduleMode::NoMatch));

        let one_m = fm_schedule_to_template(&mk(12, "Sat Match Balanced", "General", true, 1));
        assert_eq!(one_m.id, "fm:custom:12");
        assert_eq!(one_m.source, ScheduleTemplateSource::FmCustom);
        assert_eq!(one_m.recommended_mode, Some(ScheduleMode::OneMatch));

        let two_m = fm_schedule_to_template(&mk(13, "Congested Wed Sat", "Custom", true, 0));
        assert_eq!(two_m.recommended_mode, Some(ScheduleMode::TwoMatches));

        let two_v = fm_schedule_to_template(&mk(14, "Balanced", "General", false, 2));
        assert_eq!(two_v.recommended_mode, Some(ScheduleMode::TwoMatches));
    }

    #[test]
    fn json_schedule_import_export_supports_all_shapes_and_roundtrips() {
        // Single object with mixed IDs and EN/PT names/aliases
        let single = r#"{
            "name": "Meta Attacking",
            "category": "Custom",
            "recommended_mode": "OneMatch",
            "days": [
                ["Passing Style", 200, "Team Bonding"],
                ["Build Up", "Possession Ball Work", "Rest"],
                ["Chance Creation", 201, "Light Conditioning"],
                ["In Possession Shape", 202, 300],
                ["Match Prep", "Corners", "Descanso"],
                [109, "Rest", "Rest"],
                ["Recovery", 300, 300]
            ]
        }"#;
        let parsed_single = parse_schedule_templates_json(single).unwrap();
        assert_eq!(parsed_single.len(), 1);
        assert_eq!(parsed_single[0].id, "json:meta-attacking");
        assert_eq!(parsed_single[0].source, ScheduleTemplateSource::ImportedJson);
        assert_eq!(parsed_single[0].recommended_mode, Some(ScheduleMode::OneMatch));
        let g = parsed_single[0].grid.unwrap();
        assert_eq!(g[0], [0, 200, 400]);
        assert_eq!(g[4], [101, 106, 300]);
        assert_eq!(g[5], [101, 300, 300]);
        assert_eq!(g[6], [301, 300, 300]);

        // Array with duplicate names -> deduplicated IDs
        let arr = r#"[
            {
                "name": "Weekend Prep",
                "grid": [[0,200,300],[1,201,300],[2,202,300],[3,203,300],[109,106,300],[109,300,300],[301,300,300]]
            },
            {
                "name": "Weekend Prep",
                "recommended_mode": "NoMatch",
                "grid": [[0,200,302],[1,203,300],[2,201,400],[3,202,302],[4,200,300],[0,203,300],[300,300,300]]
            }
        ]"#;
        let parsed_arr = parse_schedule_templates_json(arr).unwrap();
        assert_eq!(parsed_arr.len(), 2);
        assert_eq!(parsed_arr[0].id, "json:weekend-prep");
        assert_eq!(parsed_arr[1].id, "json:weekend-prep-2");
        assert_eq!(parsed_arr[1].recommended_mode, Some(ScheduleMode::NoMatch));

        // Round-trip export of built-in templates -> wrapper { "schedules": [...] }
        let (tactic, squad) = test_squad_and_tactic();
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);
        let plan = optimize_training(
            &tactic,
            &squad,
            &audit,
            ScheduleMode::OneMatch,
            FitMode::Pure,
            None,
            Lang::En,
        );
        let builtins = builtin_app_schedule_templates(&plan);
        assert_eq!(builtins.len(), 4);

        let exported = export_schedule_templates_json(&builtins).unwrap();
        let reimported = parse_schedule_templates_json(&exported).unwrap();
        assert_eq!(reimported.len(), 4);
        for (orig, imp) in builtins.iter().zip(reimported.iter()) {
            assert_eq!(orig.name, imp.name);
            assert_eq!(orig.category, imp.category);
            assert_eq!(orig.recommended_mode, imp.recommended_mode);
            assert_eq!(orig.grid, imp.grid);
        }

        // Error cases: invalid session name, invalid session ID, wrong day count
        assert!(parse_schedule_templates_json(
            r#"{"name":"Bad","grid":[["NoSuchSession",300,300],[300,300,300],[300,300,300],[300,300,300],[300,300,300],[300,300,300],[300,300,300]]}"#
        ).is_err());
        assert!(parse_schedule_templates_json(
            r#"{"name":"BadId","grid":[[999,300,300],[300,300,300],[300,300,300],[300,300,300],[300,300,300],[300,300,300],[300,300,300]]}"#
        ).is_err());
        assert!(parse_schedule_templates_json(
            r#"{"name":"Short","grid":[[300,300,300]]}"#
        ).is_err());
    }

    #[test]
    fn plan_season_schedules_classifies_weeks_formats_labels_and_caps_at_52() {
        let (tactic, squad) = test_squad_and_tactic();
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);
        let plan = optimize_training(
            &tactic,
            &squad,
            &audit,
            ScheduleMode::OneMatch,
            FitMode::Pure,
            None,
            Lang::En,
        );
        let mut templates = builtin_app_schedule_templates(&plan);
        templates.push(fm_schedule_to_template(&BridgeFmSchedule {
            uid: 777,
            name: "Custom Double Week".into(),
            category: "Custom".into(),
            is_custom: true,
            builtin_cat_id: 0,
            match_variant: 2,
            sub_variant: 0,
            description: None,
        }));

        let mut rules = SeasonScheduleRules::default();
        rules.set(ScheduleMode::TwoMatches, "fm:custom:777".into());

        let fix = |date: &str, comp_name: &str, is_friendly: bool| BridgeSeasonFixture {
            date: date.into(),
            comp_id: if is_friendly { 0 } else { 10 },
            comp_name: comp_name.into(),
            is_friendly,
            home_team_id: 1,
            away_team_id: 2,
        };

        let fixtures = vec![
            fix("2026-07-13", "Friendly", true),               // Week 1 (Mon Jul 13): PreSeason
            fix("2026-07-25", "Friendly", true),               // Week 2 (Mon Jul 20): PreSeason
            // Week 3 (Mon Jul 27): no matches, still before first competitive match -> PreSeason
            fix("2026-08-16", "Liga Portugal Betclic", false), // Week 5 (Mon Aug 10): OneMatch
            // Week 6 (Mon Aug 17): 0 matches -> NoMatch
            fix("2026-08-26", "Champions League", false),      // Week 7 (Mon Aug 24): TwoMatches
            fix("2026-08-30", "Liga Portugal Betclic", false),
        ];

        // end_date earlier than last fixture -> derives end from 2026-08-30
        let weeks = plan_season_schedules("2026-07-15", "2026-08-01", &fixtures, &rules, &templates);
        assert_eq!(weeks.len(), 7);

        assert_eq!(weeks[0].week_start, "2026-07-13");
        assert_eq!(weeks[0].week_end, "2026-07-19");
        assert_eq!(weeks[0].mode, ScheduleMode::PreSeason);
        assert_eq!(weeks[0].match_labels, vec!["Mon 13 Jul · Friendly"]);
        assert_eq!(weeks[0].template_id, "preset:meta_preseason");
        assert!(!weeks[0].uses_native_fm_schedule);

        assert_eq!(weeks[2].mode, ScheduleMode::PreSeason);
        assert!(weeks[2].match_dates.is_empty());

        // Week starting 2026-08-10 has first competitive match on Sun 16 Aug -> OneMatch
        assert_eq!(weeks[4].week_start, "2026-08-10");
        assert_eq!(weeks[4].mode, ScheduleMode::OneMatch);
        assert_eq!(weeks[4].match_labels, vec!["Sun 16 Aug · Liga Portugal Betclic"]);
        assert_eq!(weeks[4].template_id, "preset:meta_1match");

        // Week starting 2026-08-17 -> NoMatch
        assert_eq!(weeks[5].mode, ScheduleMode::NoMatch);
        assert_eq!(weeks[5].template_id, "preset:meta_nomatch");

        // Week starting 2026-08-24 -> TwoMatches using native FM schedule
        assert_eq!(weeks[6].mode, ScheduleMode::TwoMatches);
        assert_eq!(weeks[6].match_dates.len(), 2);
        assert_eq!(weeks[6].template_id, "fm:custom:777");
        assert!(weeks[6].uses_native_fm_schedule);

        // Empty fixtures -> all NoMatch
        let empty_weeks = plan_season_schedules("2026-08-10", "2026-08-30", &[], &rules, &templates);
        assert_eq!(empty_weeks.len(), 3);
        assert!(empty_weeks.iter().all(|w| w.mode == ScheduleMode::NoMatch));

        // 52-week cap
        let capped = plan_season_schedules("2026-07-06", "2028-07-06", &[], &rules, &templates);
        assert_eq!(capped.len(), 52);
    }

    #[test]
    fn plan_season_schedules_applies_week_overrides_and_falls_back_when_missing() {
        let (tactic, squad) = test_squad_and_tactic();
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);
        let plan = optimize_training(
            &tactic,
            &squad,
            &audit,
            ScheduleMode::OneMatch,
            FitMode::Pure,
            None,
            Lang::En,
        );
        let mut templates = builtin_app_schedule_templates(&plan);
        templates.push(fm_schedule_to_template(&BridgeFmSchedule {
            uid: 888,
            name: "Recovery Week Override".into(),
            category: "Custom".into(),
            is_custom: true,
            builtin_cat_id: 0,
            match_variant: 0,
            sub_variant: 0,
            description: None,
        }));

        let mut rules = SeasonScheduleRules::default();
        rules.set_week_override("2026-08-10".into(), "fm:custom:888".into());
        rules.set_week_override("2026-08-17".into(), "fm:custom:999999".into());
        assert_eq!(rules.override_for_week("2026-08-10"), Some("fm:custom:888"));
        assert_eq!(rules.override_for_week("2026-08-24"), None);

        let fixtures = vec![BridgeSeasonFixture {
            date: "2026-08-15".into(),
            comp_id: 10,
            comp_name: "Liga".into(),
            is_friendly: false,
            home_team_id: 1,
            away_team_id: 2,
        }];

        let weeks = plan_season_schedules("2026-08-10", "2026-08-30", &fixtures, &rules, &templates);
        assert_eq!(weeks.len(), 3);

        // Week 1 (2026-08-10) has valid override -> takes precedence over OneMatch rule
        assert_eq!(weeks[0].week_start, "2026-08-10");
        assert_eq!(weeks[0].mode, ScheduleMode::OneMatch);
        assert_eq!(weeks[0].template_id, "fm:custom:888");
        assert_eq!(weeks[0].template_name, "Recovery Week Override");
        assert!(weeks[0].uses_native_fm_schedule);
        assert!(weeks[0].is_overridden);

        // Week 2 (2026-08-17) has missing override ID -> falls back cleanly to NoMatch rule
        assert_eq!(weeks[1].week_start, "2026-08-17");
        assert_eq!(weeks[1].mode, ScheduleMode::NoMatch);
        assert_eq!(weeks[1].template_id, "preset:meta_nomatch");
        assert!(!weeks[1].is_overridden);

        // Week 3 (2026-08-24) has no override -> uses NoMatch rule
        assert_eq!(weeks[2].week_start, "2026-08-24");
        assert_eq!(weeks[2].template_id, "preset:meta_nomatch");
        assert!(!weeks[2].is_overridden);

        // Clear single and clear all
        rules.clear_week_override("2026-08-10");
        assert_eq!(rules.override_for_week("2026-08-10"), None);
        assert_eq!(rules.override_for_week("2026-08-17"), Some("fm:custom:999999"));
        rules.clear_all_week_overrides();
        assert!(rules.week_overrides.is_empty());
    }

    #[test]
    fn friendly_days_avoid_match_neighbours_keep_the_gap_and_prefer_saturdays() {
        let fixture = |date: &str, is_friendly| BridgeSeasonFixture {
            date: date.into(),
            comp_id: 0,
            comp_name: String::new(),
            is_friendly,
            home_team_id: 0,
            away_team_id: 0,
        };
        let scan = BridgeSeasonScan {
            current_date: "2026-07-08".into(),
            fixtures: vec![
                fixture("2026-07-11", true),
                fixture("2026-08-08", false),
                fixture("2026-08-15", false),
            ],
            ..Default::default()
        };
        let (days, missing) = suggest_friendly_days(&scan, 3, 5);
        assert_eq!(missing, 0);
        let as_days: Vec<i64> = days
            .iter()
            .map(|s| {
                let (y, m, d) = parse_ymd(s).unwrap();
                ymd_to_days(y, m, d)
            })
            .collect();
        let league = ymd_to_days(2026, 8, 8);
        let existing = ymd_to_days(2026, 7, 11);
        assert!(as_days.iter().all(|&d| d < league - 1), "{days:?}");
        assert!(
            as_days.iter().all(|&d| (d - existing).abs() >= 5),
            "{days:?}"
        );
        assert!(as_days.windows(2).all(|w| w[1] - w[0] >= 5), "{days:?}");
        assert!(days.iter().any(|s| {
            let (y, m, d) = parse_ymd(s).unwrap();
            weekday_mon0(y, m, d) == 5
        }));

        let (_, missing) = suggest_friendly_days(&scan, 8, 10);
        assert!(
            missing > 0,
            "eight friendlies 10 days apart cannot fit before the league"
        );

        // An imminent competitive match (within LEAD_DAYS) means the season has started: do not
        // skip past it and suggest friendlies between later fixtures.
        let in_season = BridgeSeasonScan {
            current_date: "2026-08-06".into(),
            fixtures: vec![fixture("2026-08-08", false), fixture("2026-08-22", false)],
            ..Default::default()
        };
        assert_eq!(suggest_friendly_days(&in_season, 3, 4), (Vec::new(), 3));

        // Blocking the middle equal-width bucket with an existing friendly must still fit all
        // requested friendlies when other days in the window remain free.
        let blocked_middle = BridgeSeasonScan {
            current_date: "2026-07-08".into(),
            fixtures: vec![fixture("2026-07-21", true), fixture("2026-08-01", false)],
            ..Default::default()
        };
        let (days, missing) = suggest_friendly_days(&blocked_middle, 3, 4);
        assert_eq!(missing, 0, "expected 3 days to fit, got {days:?}");
        assert_eq!(days.len(), 3);

        // An opener inside the lead window blocks every suggestion: never skip past it to a gap
        // between later fixtures.
        let opener_in_lead = BridgeSeasonScan {
            current_date: "2026-07-01".into(),
            fixtures: vec![
                fixture("2026-07-04", false),
                fixture("2026-07-11", false),
                fixture("2026-07-18", false),
            ],
            ..Default::default()
        };
        assert_eq!(suggest_friendly_days(&opener_in_lead, 3, 4), (Vec::new(), 3));

        // A Saturday pick in the first slice must not starve the second: 07-11 would leave no
        // day 7 days later before the 07-18 match, so the picker takes Wednesdays instead.
        let needs_lookahead = BridgeSeasonScan {
            current_date: "2026-07-03".into(),
            fixtures: vec![fixture("2026-07-18", false)],
            ..Default::default()
        };
        assert_eq!(
            suggest_friendly_days(&needs_lookahead, 2, 7),
            (vec!["2026-07-08".to_string(), "2026-07-15".to_string()], 0)
        );
    }

    #[test]
    fn plan_season_schedules_follows_freedom78_blueprint() {
        const THEMES: [&str; 4] = [
            "Build-Up and Possession",
            "Pressing and Defensive Cohesion",
            "Chance Creation and Attack",
            "Balance and Set Pieces",
        ];
        let mut names = vec![
            "Preseason W1 – Physical Foundation".to_string(),
            "Preseason W2 – Fitness Development".to_string(),
            "Preseason W3 – Fitness & Ball Work – Two Friendlies".to_string(),
            "Preseason W4 – Fitness & Tactical Integration – Wednesday Friendly".to_string(),
        ];
        for phase in ["Development", "Consolidation", "Season Run-In"] {
            for (i, theme) in THEMES.iter().enumerate() {
                for variant in ["No Match", "Sat Match", "Wed Sat Matches"] {
                    names.push(format!("{phase} {} - {theme} - {variant}", i + 1));
                }
            }
        }
        let templates: Vec<TrainingScheduleTemplate> = names
            .iter()
            .enumerate()
            .map(|(uid, name)| {
                fm_schedule_to_template(&BridgeFmSchedule {
                    uid: uid as i64 + 1,
                    name: name.clone(),
                    category: "Custom".into(),
                    is_custom: true,
                    builtin_cat_id: 0,
                    match_variant: 0,
                    sub_variant: 0,
                    description: None,
                })
            })
            .collect();
        let fix = |date: &str, is_friendly: bool| BridgeSeasonFixture {
            date: date.into(),
            comp_id: if is_friendly { 0 } else { 10 },
            comp_name: "Liga".into(),
            is_friendly,
            home_team_id: 1,
            away_team_id: 2,
        };
        let fixtures = vec![
            fix("2026-07-11", true),
            fix("2026-07-18", true),
            fix("2026-08-08", false), // first competitive match: week of 2026-08-03
            fix("2026-08-12", false),
            fix("2026-08-15", false),
            fix("2026-08-29", false),
        ];

        let rules = SeasonScheduleRules::default();
        let weeks =
            plan_season_schedules("2026-06-29", "2027-03-07", &fixtures, &rules, &templates);
        let name_of = |monday: &str| {
            weeks
                .iter()
                .find(|w| w.week_start == monday)
                .map(|w| w.template_name.as_str())
                .unwrap()
        };

        // Five preseason weeks: W1→W4 in order, then W4 again.
        assert!(name_of("2026-06-29").starts_with("Preseason W1"));
        assert!(name_of("2026-07-06").starts_with("Preseason W2"));
        assert!(name_of("2026-07-13").starts_with("Preseason W3"));
        assert!(name_of("2026-07-20").starts_with("Preseason W4"));
        assert!(name_of("2026-07-27").starts_with("Preseason W4"));
        // Theme cycles from the first competitive week; variant follows the week's fixtures.
        assert_eq!(
            name_of("2026-08-03"),
            "Development 1 - Build-Up and Possession - Sat Match"
        );
        assert_eq!(
            name_of("2026-08-10"),
            "Development 2 - Pressing and Defensive Cohesion - Wed Sat Matches"
        );
        assert_eq!(
            name_of("2026-08-17"),
            "Development 3 - Chance Creation and Attack - No Match"
        );
        assert_eq!(
            name_of("2026-08-24"),
            "Development 4 - Balance and Set Pieces - Sat Match"
        );
        assert_eq!(
            name_of("2026-08-31"),
            "Development 1 - Build-Up and Possession - No Match"
        );
        // Phase from the month; the theme keeps counting across phases.
        assert_eq!(
            name_of("2026-12-07"),
            "Consolidation 3 - Chance Creation and Attack - No Match"
        );
        assert_eq!(
            name_of("2027-03-01"),
            "Season Run-In 3 - Chance Creation and Attack - No Match"
        );
        assert!(weeks
            .iter()
            .all(|w| w.uses_native_fm_schedule && !w.is_overridden));

        let off = SeasonScheduleRules {
            one_match: "fm:custom:1".into(),
            freedom78_blueprint: false,
            ..SeasonScheduleRules::default()
        };
        let weeks_off =
            plan_season_schedules("2026-08-03", "2026-08-09", &fixtures, &off, &templates);
        assert_eq!(weeks_off[0].template_id, "fm:custom:1");
    }

    #[test]
    fn live_effectiveness_lifts_least_understood_areas() {
        let (tactic, squad) = test_squad_and_tactic();
        let audit = audit_tactic(&tactic, &squad, FitMode::Pure, Lang::En);
        let te = LiveTacticalEffectiveness {
            tu_areas: vec![("buildup", 39), ("chance", 70)],
            ..Default::default()
        };
        let plan = |te| {
            optimize_training(
                &tactic,
                &squad,
                &audit,
                ScheduleMode::OneMatch,
                FitMode::Pure,
                te,
                Lang::En,
            )
        };
        let weight = |p: &OptimizedTrainingPlan, k| {
            p.areas.iter().find(|a| a.key == k).map_or(0, |a| a.weight)
        };
        let (before, after) = (plan(None), plan(Some(&te)));
        assert_eq!(weight(&after, "buildup"), weight(&before, "buildup") + 3);
        assert_eq!(weight(&after, "chance"), weight(&before, "chance"));
        assert!(after.areas.windows(2).all(|w| w[0].weight >= w[1].weight));
    }
}
