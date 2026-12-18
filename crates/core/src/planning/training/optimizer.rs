use super::*;
use crate::data::{attr_name, l, role_by_id, ti_val};
use crate::engine::scoring::{slot_score, training_plan, FitMode};
use crate::types::{
    AdditionalFocusSpec, Attr, AttrLookup, AuditReport, BridgeCalendarDay, CalendarSlotEdit, IndividualTrainingRec, Lang,
    LiveTacticalEffectiveness, MentoringGroupRec, MentoringMember, OptimizedTrainingPlan, Player,
    PosGroup, RestConditionRule, Role, ScheduleMode, SlotAssignment, Tactic, TrainingAreaPriority, TrainingIntensity, WeeklyDayPlan,
};
use std::collections::{HashMap, HashSet};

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

pub(super) fn best_slot_for_non_starter<'a>(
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

pub(super) fn fallback_slot_for_player(player: &Player) -> (String, &'static str, &'static str) {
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

pub(super) fn weak_role_attrs(player: &Player, ip_role: &Role, oop_role: &Role) -> Vec<(Attr, u8)> {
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

pub(super) fn pick_additional_focus(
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

pub(super) fn pick_intensity(player: &Player) -> TrainingIntensity {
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

pub(super) fn build_individual_rec(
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

pub(super) fn build_mentoring(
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

