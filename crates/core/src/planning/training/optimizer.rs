use super::*;
use crate::data::{attr_name, default_role, group_of, l, role_by_id, slot_info, ti_val};
use crate::engine::scoring::{best_roles_for_player, slot_score, training_plan, FitMode};
use crate::engine::season_points::position_rating;
use crate::types::{
    AdditionalFocusSpec, Attr, AttrLookup, AuditReport, BridgeCalendarDay, CalendarSlotEdit, IndividualTrainingRec, Lang,
    LiveTacticalEffectiveness, MentoringGroupRec, MentoringMember, OptimizedTrainingPlan, Player,
    Phase, PosGroup, RestConditionRule, Role, ScheduleMode, Side, SlotAssignment, Tactic, TrainingAreaPriority, TrainingIntensity, WeeklyDayPlan,
};
use std::collections::{BTreeSet, HashMap, HashSet};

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

pub(super) fn top_tactical_session(areas: &[TrainingAreaPriority], idx: usize) -> i32 {
    const FALLBACK: [i32; 6] = [3, 7, 0, 1, 2, 5];
    if areas.is_empty() {
        FALLBACK[idx % FALLBACK.len()]
    } else {
        area_key_to_session_id(areas[idx % areas.len()].key)
    }
}

pub(super) fn build_week_grid(
    areas: &[TrainingAreaPriority],
    cohesion_needed: bool,
    mode: ScheduleMode,
) -> [[i32; 3]; 7] {
    let top = |i: usize| top_tactical_session(areas, i);
    let bond = if cohesion_needed { 400 } else { 300 };

    match mode {
        // Pre-Season: two Conditioning sessions (303) and no Heavy Conditioning. In Troodon's youth
        // study (FM-Arena) physical growth levelled off around two a week. The rest is Tactical
        // Shape, Ball Work, Team Bonding, Recovery and Rest.
        ScheduleMode::PreSeason => [
            [303, top(0), 301],
            [top(1), 203, 300],
            [top(2), 200, 300],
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

pub(super) fn build_week_plan(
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
/// Keeps the +3 / +1 weighting delta and flags `< 41%` areas (FM-Arena cliff).
pub(super) fn weight_by_live_understanding(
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
        let why = if pct < 41 {
            match lang {
                Lang::Pt => format!("FM: compreendida a {pct}% (<41% quebra crítica no motor)."),
                Lang::En => format!("FM: {pct}% understood (<41% match-engine cliff)."),
            }
        } else {
            match lang {
                Lang::Pt => format!("FM: compreendida a {pct}%."),
                Lang::En => format!("FM: {pct}% understood."),
            }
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

pub(super) fn rest_intensity_label(intensity_id: i32) -> &'static str {
    match intensity_id {
        0 => "No pitch or gym work",
        1 => "Half Intensity",
        2 => "Normal Intensity",
        3 => "Double Intensity",
        _ => "Normal Intensity",
    }
}

pub(super) fn squad_avg_hid(players: &[Player], key: &str, default: f32) -> f32 {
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
pub(super) fn build_rest_rules(tactic: &Tactic, players: &[Player], lang: Lang) -> Vec<RestConditionRule> {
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

/// Lowest position ratings (1-20) at which a player trains a slot of the tactic. In the XI: "Accomplished"
/// with the ball, as he defends there anyway. A backup: "Natural" with the ball and "Accomplished" without
/// it. Otherwise he trains his own best position, whatever the tactic asks.
const TRAINED_XI_MIN: f32 = 15.0;
const TRAINED_BACKUP_MIN: f32 = 18.0;

/// `position_rating`, except that without 1-20 ratings a listed position only counts as natural when
/// FM says so.
fn trained_rating(p: &Player, group: PosGroup, side: Side) -> f32 {
    let rating = position_rating(p, group, side);
    let not_natural = p.pos_r.is_empty()
        && !p.nat_pos.is_empty()
        && !p.nat_pos.iter().any(|n| n == group.code());
    if not_natural { rating.min(TRAINED_XI_MIN) } else { rating }
}

/// Slot code and roles a player trains.
struct TrainedRole {
    slot_code: String,
    ip_role: &'static str,
    oop_role: &'static str,
}

/// The tactic's slot for this player: his own in the XI, else the best one he can play.
fn tactic_role(
    player: &Player,
    tactic: &Tactic,
    own_slot: Option<&SlotAssignment>,
    fit_mode: FitMode,
) -> Option<TrainedRole> {
    let rating = |form: &str, code: &str| {
        slot_info(form, code).map_or(0.0, |m| trained_rating(player, m.group, m.side))
    };
    let plays_ip = |s: &&SlotAssignment, min| rating(&tactic.ip_form, &s.ip_code) >= min;
    let backs_up = |s: &&SlotAssignment| {
        plays_ip(s, TRAINED_BACKUP_MIN) && rating(&tactic.oop_form, &s.oop_code) >= TRAINED_XI_MIN
    };
    let slot = match own_slot {
        Some(slot) => Some(slot).filter(|s| plays_ip(s, TRAINED_XI_MIN)),
        None => tactic
            .slots
            .iter()
            .filter(backs_up)
            .max_by_key(|s| slot_score(player, tactic, s, fit_mode)),
    }?;
    Some(TrainedRole {
        slot_code: slot.ip_code.clone(),
        ip_role: role_by_id(&slot.ip)?.id,
        oop_role: role_by_id(&slot.oop)?.id,
    })
}

/// The player's best-rated position with the roles that suit him most there.
fn natural_role(player: &Player, fit_mode: FitMode) -> TrainedRole {
    let rating = |code: &str| {
        let group = group_of(code);
        let side = if code.ends_with('L') {
            Side::L
        } else if code.ends_with('R') {
            Side::R
        } else {
            Side::C
        };
        trained_rating(player, group, side)
    };
    let best_role = |code: &str, phase| {
        let group = group_of(code);
        best_roles_for_player(player, group, phase, Some(code), false, 1, fit_mode)
            .first()
            .map(|r| (r.score, r.role_id))
            .unwrap_or((0, default_role(group, phase)))
    };
    let code = TRAINED_POSITIONS
        .into_iter()
        .max_by(|a, b| {
            let by_role = || best_role(a, Phase::Ip).0.cmp(&best_role(b, Phase::Ip).0);
            rating(a).total_cmp(&rating(b)).then_with(by_role)
        })
        .expect("the list is not empty");
    TrainedRole {
        slot_code: code.to_string(),
        ip_role: best_role(code, Phase::Ip).1,
        oop_role: best_role(code, Phase::Oop).1,
    }
}

const TRAINED_POSITIONS: [&str; 14] = [
    "GK", "DL", "DC", "DR", "WBL", "WBR", "DM", "ML", "MC", "MR", "AML", "AMC", "AMR", "ST",
];

/// Last age at which outfield players still train physical attributes first. FM27 players report
/// that physicals barely grow from about 25, while technical and mental attributes still do.
const PHYSICAL_GROWTH_MAX_AGE: f32 = 24.0;

/// Attribute level a role-gap focus aims for.
const ROLE_ATTR_TARGET: u8 = 15;

/// One development step: keep `focus_id` until every goal is reached, then move to the next step.
struct FocusStage {
    focus_id: i32,
    goals: &'static [(Attr, u8)],
}

// Goals follow Troodon's FM27 youth study (FM-Arena, FMPortugal). The study gives no end goal for
// Resistance, Chance Conversion or the keepers' Agility and Balance: 15 there is an app choice.
const SHOT_STOPPING: FocusStage = FocusStage { focus_id: 29, goals: &[(Attr::Ref, 15), (Attr::Pos, 15)] };
const AGILITY_BALANCE: FocusStage = FocusStage { focus_id: 10, goals: &[(Attr::Agi, 15), (Attr::Bal, 15)] };
const ENDURANCE: FocusStage = FocusStage { focus_id: 12, goals: &[(Attr::Sta, 13), (Attr::Wor, 9)] };
const RESISTANCE: FocusStage = FocusStage { focus_id: 11, goals: &[(Attr::Str, 15), (Attr::Jum, 15)] };
const QUICKNESS: FocusStage = FocusStage { focus_id: 9, goals: &[(Attr::Pac, 15), (Attr::Acc, 15)] };
const CHANCE_CONVERSION: FocusStage = FocusStage { focus_id: 13, goals: &[(Attr::Fin, 15), (Attr::Cmp, 15)] };

/// Additional Focus picked for one player.
pub(super) struct FocusPick {
    pub spec: &'static AdditionalFocusSpec,
    /// Attributes to watch, with current values.
    pub attrs: Vec<(Attr, u8)>,
    pub reason: String,
}

/// Attribute as FM shows it (whole 1-20 value); unknown attributes count as an average 10.
fn shown_attr(player: &Player, attr: Attr) -> u8 {
    player.attr(attr).unwrap_or(10.0).round().clamp(0.0, 20.0) as u8
}

fn focus_spec(id: i32) -> &'static AdditionalFocusSpec {
    additional_focus(id).expect("focus id exists in ADDITIONAL_FOCUSES")
}

/// The first development step whose goals the player has not reached yet and that he accepts.
fn current_stage(
    player: &Player,
    ip_role: &Role,
    is_gk: bool,
    rejected: &BTreeSet<i32>,
) -> Option<&'static FocusStage> {
    let in_group = |g: PosGroup| ip_role.groups.contains(&g);
    let is_key = |a: Attr| ip_role.key.contains(&a);
    let growing = !is_gk && player.age.unwrap_or(PHYSICAL_GROWTH_MAX_AGE) <= PHYSICAL_GROWTH_MAX_AGE;
    let runs_a_lot = [PosGroup::DLr, PosGroup::WbLr, PosGroup::Dm].into_iter().any(in_group);
    let aerial = in_group(PosGroup::Dc) || (in_group(PosGroup::St) && is_key(Attr::Jum));

    let ladder: [(bool, &'static FocusStage); 6] = [
        (is_gk, &SHOT_STOPPING),
        (is_gk, &AGILITY_BALANCE),
        (growing && runs_a_lot, &ENDURANCE),
        (growing && aerial, &RESISTANCE),
        (growing, &QUICKNESS),
        (growing && is_key(Attr::Fin), &CHANCE_CONVERSION),
    ];
    ladder
        .into_iter()
        .filter(|&(applies, stage)| applies && !rejected.contains(&stage.focus_id))
        .map(|(_, stage)| stage)
        .find(|stage| stage.goals.iter().any(|&(a, goal)| shown_attr(player, a) < goal))
}

fn stage_pick(player: &Player, stage: &FocusStage, lang: Lang) -> FocusPick {
    let goals = stage
        .goals
        .iter()
        .map(|&(a, goal)| format!("{} {goal}", attr_name(a, lang)))
        .collect::<Vec<_>>()
        .join(", ");
    FocusPick {
        spec: focus_spec(stage.focus_id),
        attrs: stage.goals.iter().map(|&(a, _)| (a, shown_attr(player, a))).collect(),
        reason: format!("{} {goals}", l(lang, "Muda ao chegar a:", "Changes at:")),
    }
}

/// How much the role needs `attr`: 2 for key attributes, 1 for preferred ones, else 0.
fn role_need(attr: Attr, ip_role: &Role) -> u8 {
    if ip_role.key.contains(&attr) {
        2
    } else {
        u8::from(ip_role.pref.contains(&attr))
    }
}

/// The technical or mental focus with the largest average gap on the attributes the role needs.
/// Averaging over all its attributes penalizes focuses that also train what the role ignores.
/// Only the in-possession role counts: the out-of-possession one matters far less in FM27 and
/// would send strikers to defensive focuses. Aerial (28) is left out: it only trains Heading and
/// Bravery.
fn role_gap_pick(
    player: &Player,
    ip_role: &Role,
    rejected: &BTreeSet<i32>,
    lang: Lang,
) -> Option<FocusPick> {
    let gap = |spec: &AdditionalFocusSpec| {
        let total: u32 = spec
            .attrs
            .iter()
            .map(|&a| {
                let missing = ROLE_ATTR_TARGET.saturating_sub(shown_attr(player, a));
                u32::from(missing) * u32::from(role_need(a, ip_role))
            })
            .sum();
        total as f32 / spec.attrs.len() as f32
    };
    let (spec, _) = ADDITIONAL_FOCUSES
        .iter()
        .filter(|f| (13..=27).contains(&f.id) && !rejected.contains(&f.id))
        .map(|f| (f, gap(f)))
        .filter(|&(_, g)| g > 0.0)
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    Some(FocusPick {
        spec,
        attrs: spec
            .attrs
            .iter()
            .filter(|&&a| role_need(a, ip_role) > 0)
            .map(|&a| (a, shown_attr(player, a)))
            .collect(),
        reason: l(
            lang,
            "Maior lacuna para o papel; muda quando outra for maior.",
            "Largest gap for the role; changes when another gap is larger.",
        )
        .to_string(),
    })
}

/// The accepted focus in `ids` whose attributes are lowest on average.
fn weakest_pick(
    player: &Player,
    ids: &[i32],
    rejected: &BTreeSet<i32>,
    reason: &str,
) -> Option<FocusPick> {
    let mean = |spec: &AdditionalFocusSpec| {
        let total: u32 = spec.attrs.iter().map(|&a| u32::from(shown_attr(player, a))).sum();
        total as f32 / spec.attrs.len() as f32
    };
    let spec = ids
        .iter()
        .filter(|id| !rejected.contains(id))
        .map(|&id| focus_spec(id))
        .min_by(|a, b| mean(a).total_cmp(&mean(b)))?;
    Some(FocusPick {
        spec,
        attrs: spec.attrs.iter().map(|&a| (a, shown_attr(player, a))).collect(),
        reason: reason.to_string(),
    })
}

/// Picks the focus for the player's current development stage, so the advice moves on as
/// attributes and age change. `None` only when the player rejected every fitting focus: in the
/// FM27 tests, players without a focus lost Jumping Reach and Work Rate.
pub(super) fn pick_additional_focus(
    player: &Player,
    ip_role: &Role,
    rejected: &BTreeSet<i32>,
    lang: Lang,
) -> Option<FocusPick> {
    let is_gk = ip_role.groups.contains(&PosGroup::Gk) || player.is_only_gk();
    if let Some(stage) = current_stage(player, ip_role, is_gk, rejected) {
        return Some(stage_pick(player, stage, lang));
    }
    if is_gk {
        let why = l(lang, "Área de guarda-redes mais fraca agora.", "Weakest goalkeeping area now.");
        return weakest_pick(player, &[30, 31, 32], rejected, why);
    }
    role_gap_pick(player, ip_role, rejected, lang).or_else(|| {
        let why = l(
            lang,
            "Sem lacunas no papel: mantém os atributos físicos.",
            "No role gaps: keeps physical attributes up.",
        );
        weakest_pick(player, &[11, 12], rejected, why)
    })
}

/// `Automatic` lets the rest rules decide (double when fit, nothing when tired). Only players at
/// high injury risk get a fixed lighter load.
pub(super) fn pick_intensity(player: &Player) -> TrainingIntensity {
    let age = player.age.unwrap_or(24.0);
    let inj = player.hid.get("inj").copied().unwrap_or(10.0);
    if inj >= 15.0 || age >= 32.0 {
        TrainingIntensity::Half
    } else {
        TrainingIntensity::Automatic
    }
}

/// Age-gated youth development guidance (EBFM / Cleon):
/// - Ages 15–17: full training weeks beat short senior sub cameos.
/// - Ages 18–21: regular 90-min competitive starts unlock PA.
/// - Ages 22–23 with headroom >= 10: final physical growth window before 24.
pub(super) fn youth_dev_advice(player: &Player, is_starter: bool, lang: Lang) -> Option<String> {
    let age = player.age?;
    let headroom = match (player.pa, player.ca) {
        (Some(pa), Some(ca)) => pa - ca,
        _ => 12.0,
    };
    if age < 18.0 {
        Some(
            l(
                lang,
                "15–17: Semanas completas de treino evoluem mais que 15 min a sair do banco (EBFM/Cleon).",
                "15–17: Full training weeks develop faster than short sub cameos (EBFM/Cleon).",
            )
            .to_string(),
        )
    } else if age <= 21.0 {
        if is_starter {
            Some(
                l(
                    lang,
                    "18–21: Jogos de 90 min como titular desbloqueiam o PA — vigie fadiga com condição baixa.",
                    "18–21: Regular 90-min starts unlock PA — watch fatigue at low condition.",
                )
                .to_string(),
            )
        } else {
            Some(
                l(
                    lang,
                    "18–21: Precisa de jogos regulares de 90 min (Sub-21/B ou empréstimo com boas infraestruturas) para atingir o PA.",
                    "18–21: Needs regular 90-min starts (U21/B team or loan with good facilities) to reach PA.",
                )
                .to_string(),
            )
        }
    } else if age <= 23.0 && headroom >= 10.0 {
        Some(
            l(
                lang,
                "22–23: Última janela forte de evolução física antes dos 24 — priorize minutos competitivos.",
                "22–23: Final physical growth window before 24 — prioritize competitive 90-min matches.",
            )
            .to_string(),
        )
    } else {
        None
    }
}

fn build_individual_rec(
    player: &Player,
    is_starter: bool,
    role: TrainedRole,
    lang: Lang,
) -> IndividualTrainingRec {
    let ip_role = role_by_id(role.ip_role)
        .or_else(|| role_by_id(if player.is_only_gk() { "gk_ip" } else { "cm_ip" }))
        .expect("fallback IP role exists");
    let oop_role = role_by_id(role.oop_role)
        .or_else(|| role_by_id(if player.is_only_gk() { "gk_oop" } else { "cm_oop" }))
        .expect("fallback OOP role exists");

    let (oop_training_id, oop_training_label) = oop_role_to_training_id(oop_role.id);
    let focus = pick_additional_focus(player, ip_role, &BTreeSet::new(), lang)
        .expect("a player who rejected nothing always gets a focus");
    let dev_advice = youth_dev_advice(player, is_starter, lang);

    IndividualTrainingRec {
        player_id: player.id.clone(),
        player_name: player.name.clone(),
        is_starter,
        slot_code: role.slot_code,
        ip_role_id: ip_role.id,
        oop_role_id: oop_role.id,
        oop_training_id,
        oop_training_label,
        focus_id: focus.spec.id,
        focus_en: focus.spec.en,
        focus_pt: focus.spec.pt,
        focus_attrs: focus.attrs,
        intensity: pick_intensity(player),
        reason: focus.reason,
        dev_advice,
        feedback_note: None,
    }
}

pub(super) fn build_individual_recs(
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
        let role = tactic_role(player, tactic, Some(slot), fit_mode)
            .unwrap_or_else(|| natural_role(player, fit_mode));
        recs.push(build_individual_rec(player, true, role, lang));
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
        let role = tactic_role(player, tactic, None, fit_mode)
            .unwrap_or_else(|| natural_role(player, fit_mode));
        recs.push(build_individual_rec(player, false, role, lang));
    }

    recs
}

pub(super) fn pers_val(p: &Player, long_key: &str, short_key: &str) -> Option<f32> {
    p.pers
        .get(long_key)
        .or_else(|| p.pers.get(short_key))
        .copied()
}

pub(super) fn player_unit(p: &Player, slot_by_pid: &HashMap<&str, &str>) -> &'static str {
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

pub(super) fn to_opt_u8(v: Option<f32>) -> Option<u8> {
    v.map(|x| x.round().clamp(0.0, 20.0) as u8)
}

/// Most groups the app suggests at once (app choice, not an FM27 limit).
pub(super) const MAX_MENTORING_GROUPS: usize = 6;

pub(super) fn mentoring_member(p: &Player, is_mentor: bool) -> MentoringMember {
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

pub fn build_mentoring(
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
            // EBFM: Professionalism drives development ~2x Determination; squad hierarchy boosts influence.
            let is_senior_leader = p.attr(Attr::Ldr).unwrap_or(0.0) >= 15.0
                || p.status.as_deref().is_some_and(|st| {
                    let s = st.to_lowercase();
                    s.contains("star") || s.contains("important") || s.contains("key")
                        || s.contains("estrela") || s.contains("importante")
                });
            let hierarchy_bonus = if is_senior_leader { 0.5 } else { 0.0 };
            let quality = prof.unwrap_or(11.0) * 0.52
                + amb.unwrap_or(10.0) * 0.16
                + det.unwrap_or(11.0) * 0.14
                + pre.unwrap_or(10.0) * 0.10
                + tem.unwrap_or(10.0) * 0.04
                + loy.unwrap_or(10.0) * 0.04
                + hierarchy_bonus;
            let det_ok = if prof.is_some_and(|v| v >= 16.0) {
                det.is_none_or(|v| v >= 10.0)
            } else {
                det.is_none_or(|v| v >= 11.0)
            };
            if quality >= 12.0 && prof.is_none_or(|v| v >= 11.0) && det_ok {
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

pub(super) fn push_day_slot_edits(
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

