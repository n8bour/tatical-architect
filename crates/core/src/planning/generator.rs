//! Tactic generator: evaluates all valid IP×OOP formation pairs, runs 2-pass
//! coordinate descent alternating Hungarian XI assignment with greedy per-slot
//! IP role search (cohesion-first 36% fit / 34% synergy / 30% audit balance, or estimated season
//! points in match-engine mode, see `engine::season_points`),
//! defends with each position's plain role, favours tested roles and shapes (`data::tested`),
//! and adds instructions (`instructions`), depth chart and weak-spot report.

use super::instructions::{assign_pis, avg_of_player, generate_tis_with_league, GeneratedTis};
use crate::data::roles::{role_index, ROLES};
use crate::data::tested::{is_tested_shape, leading_ip_roles, tested_ip_roles, TESTED_SHAPES};
use crate::data::{
    default_role, formation_slots, l, role_by_id, roles_for, slot_info, ti_val, valid_role,
    FORMATIONS, TRAINING_AREAS,
};
use crate::engine::audit::{
    audit_tactic_with_league, shape_gap, slow_cb_threshold, SHAPE_GAP_COUNTER_PRESS_MAX,
};
use crate::engine::hungarian::{hungarian, match_formations, new_tactic};
use crate::engine::season_points::{
    attribute_points, combined_loss, position_loss, role_fit_points, typical_points,
};
use crate::engine::scoring::{foot_factor, role_score, slot_pos_factor, slot_score, FitMode};
use crate::engine::synergy::synergy_report;
use crate::types::{
    Attr, AttrLookup, AuditCat, AuditReport, BenchCandidate, DepthSlot, Expectation, GenProgress,
    GeneratedCandidate, GeneratorConfig, GeneratorResult, Lang, LeagueContext, Mentality, Phase,
    PlanStyle, Player, PosGroup, RelativeStrength, Role, RoleTag, Severity, Side, SlotMeta,
    SynergyLink, SynergyLinkType, SynergyReport, Tactic, WeakSpot,
};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone)]
pub struct FormationPair {
    pub ip: &'static str,
    pub oop: &'static str,
    pub cost: f64,
}

/// Sum of Euclidean IP→OOP transition distances across all 11 matched slots.
pub fn pair_cost(ip: &str, oop: &str) -> f64 {
    match_formations(ip, oop)
        .into_iter()
        .map(|(ip_code, oop_code)| {
            let a = slot_info(ip, &ip_code);
            let b = slot_info(oop, &oop_code);
            match (a, b) {
                (Some(a), Some(b)) => ((a.x - b.x) as f64).hypot((a.y - b.y) as f64),
                _ => 0.0,
            }
        })
        .sum()
}

/// Average outfield y-coordinate of a formation (IP shape must not sit deeper than OOP shape).
pub fn form_depth(form: &str) -> f64 {
    let Some(slots) = crate::data::formation_slots(form) else {
        return 0.0;
    };
    let (mut sum, mut cnt) = (0.0f64, 0usize);
    for s in slots {
        if s.code != "GK" {
            sum += s.y as f64;
            cnt += 1;
        }
    }
    if cnt == 0 {
        0.0
    } else {
        sum / cnt as f64
    }
}

/// All valid `(ip, oop)` formation pairs: the tested pairs, and for each other IP formation the
/// `per_ip` closest OOP formations with `form_depth(ip) >= form_depth(oop) - 0.5`.
pub fn formation_pairs(per_ip: usize) -> Vec<FormationPair> {
    let attacks_only = |name: &str| TESTED_SHAPES.iter().any(|&(ip, _)| ip == name);
    let defends_only = |name: &str| TESTED_SHAPES.iter().any(|&(_, oop)| oop == name);
    let mut out: Vec<FormationPair> = TESTED_SHAPES
        .iter()
        .map(|&(ip, oop)| FormationPair { ip, oop, cost: pair_cost(ip, oop) })
        .collect();
    for ip_f in FORMATIONS
        .iter()
        .filter(|f| !attacks_only(f.name) && !defends_only(f.name))
    {
        let ip_d = form_depth(ip_f.name);
        let mut cands: Vec<FormationPair> = FORMATIONS
            .iter()
            .filter(|oop_f| !attacks_only(oop_f.name))
            .filter(|oop_f| ip_d >= form_depth(oop_f.name) - 0.5)
            .map(|oop_f| FormationPair {
                ip: ip_f.name,
                oop: oop_f.name,
                cost: pair_cost(ip_f.name, oop_f.name),
            })
            .collect();
        cands.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        cands.truncate(per_ip);
        out.extend(cands);
    }
    out
}

/// In-possession roles the generator may give a slot. No-Nonsense roles are left out: the best
/// tested FM27 tactics (metaFM, 27.2.1) avoid them.
fn ip_candidates(slot: &SlotMeta) -> Vec<&'static Role> {
    let mut roles = roles_for(slot.group, Phase::Ip, Some(&slot.code), slot.wide_cb);
    roles.retain(|r| !matches!(r.id, "nncb" | "nngk"));
    roles
}

/// Out-of-possession role for a position. Default/HighBlock/ShiftingBlock defend with Sweeper
/// Keeper and each outfield position's plain role. `ControlledPossession` specializes DM(s) to
/// `sdm` (solo anchor) or `pdm` (double pivot) so they stay at the edge of the box instead of
/// dropping inside it (Maddux @GRMFM).
pub(super) const fn oop_role(group: PosGroup) -> &'static str {
    match group {
        PosGroup::Gk => "swk",
        _ => default_role(group, Phase::Oop),
    }
}

pub(super) const fn oop_role_for_style(
    group: PosGroup,
    style: PlanStyle,
    oop_dm_count: usize,
) -> &'static str {
    if matches!(style, PlanStyle::ControlledPossession) && matches!(group, PosGroup::Dm) {
        if oop_dm_count <= 1 {
            "sdm"
        } else {
            "pdm"
        }
    } else {
        oop_role(group)
    }
}

/// Soft fit-point nudge for a proven in-possession role: breaks ties without overriding a better
/// player fit.
const TESTED_ROLE_BONUS: f64 = 2.0;
/// Final-score tie-breaker for a tested pair of shapes: small enough that squad fit stays first.
const TESTED_SHAPE_BONUS: f64 = 1.5;

/// Match-engine mode counts in league points a season. App estimates, as the tests give no value
/// for a role or a shape on its own: a role of the leading tactics is worth one point, and a tested
/// shape three, about a sixth of the gap between tested and conventional shapes on metaFM, whose
/// tactics differ in more than their shape.
const LEADING_ROLE_POINTS: f64 = 1.0;
const TESTED_SHAPE_POINTS: f64 = 3.0;
/// Same discount on the gap between one striker (1.92 points a game) and three (2.18).
const LONE_STRIKER_POINTS: f64 = -1.5;
/// Points a prioritised young player may cost the XI.
const YOUTH_POINTS: f64 = 3.0;
/// Season points per point of synergy, balance and team penalty. These are this app's own rules,
/// not test results, so they can move a tactic by a few points at most.
const TEAM_RULES_POINTS: f64 = 0.15;
/// Keeps the player the tactic is built around in the XI, below average or not.
const STAR_POINTS: f64 = 15.0;

fn role_bonus(role: &Role, slot: &SlotMeta, mode: FitMode) -> f64 {
    let (roles, bonus) = match mode {
        FitMode::Pure => (tested_ip_roles(slot.group), TESTED_ROLE_BONUS),
        FitMode::Me => (leading_ip_roles(slot.group, slot.wide_cb), LEADING_ROLE_POINTS),
    };
    if roles.contains(&role.id) {
        bonus
    } else {
        0.0
    }
}

fn shape_bonus(ip_form: &str, oop_form: &str, mode: FitMode) -> f64 {
    let strikers = || {
        let slots = formation_slots(ip_form).into_iter().flatten();
        slots
            .filter_map(|s| slot_info(ip_form, s.code))
            .filter(|m| m.group == PosGroup::St)
            .count()
    };
    match mode {
        FitMode::Pure if is_tested_shape(ip_form, oop_form) => TESTED_SHAPE_BONUS,
        FitMode::Me if is_tested_shape(ip_form, oop_form) => TESTED_SHAPE_POINTS,
        FitMode::Me if strikers() < 2 => LONE_STRIKER_POINTS,
        _ => 0.0,
    }
}

/// One evaluation of a candidate tactic by the generator objective.
struct Eval {
    /// Optimised value: weighted fit (+ soft role nudge), synergy and balance, minus `pen`.
    v: f64,
    fit_avg: f64,
    bal: f64,
    syn: f64,
    pen: f64,
    /// Match-engine mode only.
    points: Option<PointsEval>,
}

/// A candidate in season points, without the user's youth and star preferences.
#[derive(Clone, Copy)]
struct PointsEval {
    /// The XI over an average one.
    xi: f64,
    /// `xi` with the role bonuses and the app's team rules.
    tactic: f64,
}

impl PointsEval {
    /// 0-100 score: 50 is an average XI in a sound tactic. Flattens out instead of hitting the ends.
    fn total(self, shape: f64) -> f64 {
        const SPREAD: f64 = 60.0;
        50.0 + 50.0 * ((self.tactic + shape) / SPREAD).tanh()
    }
}

/// Every player's season points by position group, and what each position costs him.
struct PointTable {
    attributes: Vec<[f32; PosGroup::COUNT]>,
    losses: Vec<[[f32; 3]; PosGroup::COUNT]>,
    /// An average league starter by position group.
    starter: [f32; PosGroup::COUNT],
}

impl PointTable {
    fn new(players: &[Player], league: Option<&LeagueContext>) -> Self {
        let sides = [Side::L, Side::C, Side::R];
        Self {
            attributes: players
                .iter()
                .map(|p| PosGroup::ALL.map(|g| attribute_points(p, g)))
                .collect(),
            losses: players
                .iter()
                .map(|p| PosGroup::ALL.map(|g| sides.map(|s| position_loss(p, g, s))))
                .collect(),
            starter: league
                .and_then(|l| l.starter_points)
                .unwrap_or_else(|| PosGroup::ALL.map(typical_points)),
        }
    }

    /// Season points of a player in a slot, over an average league starter there.
    fn over_average(&self, pi: usize, a: &SlotMeta, b: &SlotMeta) -> f64 {
        let lost = |s: &SlotMeta| self.losses[pi][s.group as usize][s.side as usize];
        let g = a.group as usize;
        (self.attributes[pi][g] - combined_loss(lost(a), lost(b)) - self.starter[g]) as f64
    }
}

/// Memoized player × role scorer for fast inner-loop coordinate descent.
struct Scorer<'a> {
    players: &'a [Player],
    fit_mode: FitMode,
    foot: bool,
    cache: Vec<f64>,
    /// Match-engine mode picks by season points.
    points: Option<PointTable>,
}

impl<'a> Scorer<'a> {
    fn new(
        players: &'a [Player],
        fit_mode: FitMode,
        foot: bool,
        league: Option<&LeagueContext>,
    ) -> Self {
        Self {
            players,
            fit_mode,
            foot,
            cache: vec![f64::NAN; players.len() * ROLES.len() * PosGroup::COUNT],
            points: (fit_mode == FitMode::Me).then(|| PointTable::new(players, league)),
        }
    }

    /// Preferred-foot multiplier, or 1.0 when the foot check is switched off.
    fn ff(&self, pi: usize, a: &SlotMeta, ri: &Role) -> f64 {
        if self.foot {
            foot_factor(&self.players[pi], a, ri) as f64
        } else {
            1.0
        }
    }

    fn rs(&mut self, pi: usize, role: &'static Role, group: PosGroup) -> f64 {
        let Some(ri) = role_index(role) else {
            return role_score(&self.players[pi], role, group, self.fit_mode)
                .map(|rf| rf.score as f64)
                .unwrap_or(0.0);
        };
        let idx = (pi * ROLES.len() + ri) * PosGroup::COUNT + group as usize;
        let cached = self.cache[idx];
        if !cached.is_nan() {
            return cached;
        }
        let v = role_score(&self.players[pi], role, group, self.fit_mode)
            .map(|rf| rf.score as f64)
            .unwrap_or(0.0);
        self.cache[idx] = v;
        v
    }

    fn fit(
        &mut self,
        pi: usize,
        a: &SlotMeta,
        b: &SlotMeta,
        ri: &'static Role,
        ro: &'static Role,
    ) -> f64 {
        let p = &self.players[pi];
        let base = self.rs(pi, ri, a.group) * 0.55 + self.rs(pi, ro, b.group) * 0.45;
        let pf = slot_pos_factor(p, (a.group, a.side), (b.group, b.side)) as f64;
        base * pf * self.ff(pi, a, ri)
    }

    /// What the generator maximises for a player in a slot: role fit, or season points in
    /// match-engine mode.
    fn value(
        &mut self,
        pi: usize,
        a: &SlotMeta,
        b: &SlotMeta,
        ri: &'static Role,
        ro: &'static Role,
    ) -> f64 {
        if self.points.is_none() {
            return self.fit(pi, a, b, ri, ro);
        }
        self.best_value(pi, a, b, &[ri], Some(ro))
    }

    /// Estimate of `value` in the player's best role for the slot.
    fn best_value(
        &mut self,
        pi: usize,
        a: &SlotMeta,
        b: &SlotMeta,
        ip_roles: &[&'static Role],
        ro: Option<&'static Role>,
    ) -> f64 {
        let ip = ip_roles
            .iter()
            .map(|r| self.rs(pi, r, a.group) * self.ff(pi, a, r))
            .fold(0.0f64, f64::max);
        let oop = ro.map_or(0.0, |r| self.rs(pi, r, b.group));
        let role_fit = ip * 0.55 + oop * 0.45;
        match &self.points {
            Some(t) => t.over_average(pi, a, b) + role_fit_points(role_fit as f32) as f64,
            None => {
                let p = &self.players[pi];
                role_fit * slot_pos_factor(p, (a.group, a.side), (b.group, b.side)) as f64
            }
        }
    }
}

/// Whether a player belongs to a different club (loaned out from `my_club`, or owned/playing
/// elsewhere when `my_club` is known and differs from `p.club`).
fn is_not_at_club(p: &Player, my_club: Option<&str>) -> bool {
    let Some(mine) = my_club.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let same = |other: &str| other.trim().eq_ignore_ascii_case(mine);
    if let Some(club) = p.club.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if !same(club) {
            return true;
        }
    }
    false
}

/// Filter `players` for the tactic generator, keeping only players currently at the club:
/// - **keeps** club-owned players and players **loaned in** to the club,
/// - **excludes** players currently at another club (including players **loaned out**).
///
/// Matches `my_club` when it agrees with at least half of the squad's club names, otherwise falls
/// back to the squad's majority club (when >= 50%) so short-name mismatches (e.g. `"Vit. Guimarães"`
/// vs `"Vitória Sport Club"`) still exclude loaned-out players without wiping the squad.
///
/// Returns `(eligible_players, excluded_count)`.
pub fn filter_generator_squad(players: &[Player], my_club: Option<&str>) -> (Vec<Player>, usize) {
    let mut with_club = 0usize;
    let mut counts: HashMap<String, (String, usize)> = HashMap::new();
    for p in players {
        if let Some(c) = p.club.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            with_club += 1;
            let entry = counts
                .entry(c.to_ascii_lowercase())
                .or_insert_with(|| (c.to_string(), 0));
            entry.1 += 1;
        }
    }
    let club_filter: Option<String> = my_club
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter(|mine| {
            let n = counts
                .get(&mine.to_ascii_lowercase())
                .map(|(_, c)| *c)
                .unwrap_or(0);
            with_club > 0 && n * 2 >= with_club
        })
        .map(str::to_string)
        .or_else(|| {
            counts
                .into_values()
                .max_by_key(|(_, c)| *c)
                .filter(|(_, c)| with_club > 0 && *c * 2 >= with_club)
                .map(|(name, _)| name)
        });

    let mut kept = Vec::with_capacity(players.len());
    let mut excluded = 0usize;
    for p in players {
        if is_not_at_club(p, club_filter.as_deref()) {
            excluded += 1;
        } else {
            kept.push(p.clone());
        }
    }
    (kept, excluded)
}

/// Team-plan penalty in fit points (0 = no issue), judged on the XI as a unit rather than slot by slot:
/// box presence, creation, audit findings, redundant central-midfield roles, inverted front pairs,
/// and poor-fit slots (hard floor below 50, gentle ramp below 55).
fn team_penalty(
    t: &Tactic,
    players: &[Player],
    sr: &SynergyReport,
    au: &AuditReport,
    slot_fits: &[f64],
    league: Option<&LeagueContext>,
) -> f64 {
    let mut pen = 2usize.saturating_sub(sr.box_n) as f64 * 15.0;
    pen += sr.creators.saturating_sub(3) as f64 * 5.0;
    let chains: Vec<&SynergyLink> = sr
        .links
        .iter()
        .filter(|l| l.link_type == SynergyLinkType::Chain)
        .collect();
    // Penalise extreme single-target dependence only when 3+ supply chains all funnel into one
    // receiver; two creators feeding a lone striker is normal football in 4-2-3-1 / 4-3-3.
    if chains.len() >= 3 {
        let mut per_receiver: HashMap<&str, usize> = HashMap::new();
        for l in &chains {
            *per_receiver.entry(l.to_code.as_str()).or_insert(0) += 1;
        }
        let top = per_receiver.values().copied().max().unwrap_or(0);
        let share = top as f64 / chains.len() as f64;
        pen += ((share - 0.65).max(0.0) * 24.0).min(8.0);
    }
    pen += slot_fits
        .iter()
        .map(|f| (50.0 - f).max(0.0) * 2.0 + (55.0 - f).max(0.0) * 0.5)
        .sum::<f64>();

    // Audit findings penalty
    for f in &au.findings {
        match f.sev {
            Severity::Crit => pen += 18.0,
            Severity::Warn => match f.cat {
                AuditCat::Coherence | AuditCat::Squad | AuditCat::Complexity => pen += 3.5,
                AuditCat::Ip | AuditCat::Oop => pen += 2.2,
            },
            Severity::Info | Severity::Good => {}
        }
    }

    // Synergy issues penalty (e.g. duplicate striker profiles, unsupported counter-attack)
    pen += sr.issues.len() as f64 * 3.0;

    // Redundant central-midfield pair penalty (all pure holding/destroyer roles with zero progression)
    let mut dm_slots = Vec::new();
    let mut mc_slots = Vec::new();
    for s in &t.slots {
        if let Some(a) = slot_info(&t.ip_form, &s.ip_code) {
            match a.group {
                PosGroup::Dm => dm_slots.push(s),
                PosGroup::Mc => mc_slots.push(s),
                _ => {}
            }
        }
    }
    let mid_pair = if dm_slots.len() >= 2 {
        Some(dm_slots.as_slice())
    } else if dm_slots.is_empty() && mc_slots.len() >= 2 {
        Some(mc_slots.as_slice())
    } else {
        None
    };
    if let Some(mids) = mid_pair {
        let has_prog = mids.iter().any(|s| {
            role_by_id(&s.ip).is_some_and(|r| {
                r.has_tag(RoleTag::Cr) || r.has_tag(RoleTag::Link) || r.has_tag(RoleTag::Adv)
            })
        });
        if !has_prog {
            pen += 6.0;
            if mids.iter().all(|s| s.ip == mids[0].ip) {
                pen += 3.0;
            }
        }
    }

    // Front-pair profile inversion penalty: target/dropping role given to weaker aerial & quicker striker
    let st_slots: Vec<(&Player, &'static Role)> = t
        .slots
        .iter()
        .filter_map(|s| {
            let a = slot_info(&t.ip_form, &s.ip_code)?;
            if a.group != PosGroup::St {
                return None;
            }
            let pid = s.pid.as_deref()?;
            let p = players.iter().find(|p| p.id == pid)?;
            let r = role_by_id(&s.ip)?;
            Some((p, r))
        })
        .collect();
    if st_slots.len() >= 2 {
        let mut inverted = false;
        for &(tp, tr) in &st_slots {
            if !(tr.has_tag(RoleTag::Air) || tr.has_tag(RoleTag::Drop)) {
                continue;
            }
            for &(rp, rr) in &st_slots {
                if std::ptr::eq(tp, rp) {
                    continue;
                }
                if !(rr.has_tag(RoleTag::Run)
                    && !rr.has_tag(RoleTag::Air)
                    && !rr.has_tag(RoleTag::Drop))
                {
                    continue;
                }
                if let (Some(air_t), Some(air_r), Some(mob_t), Some(mob_r)) = (
                    avg_of_player(tp, &[Attr::Jum, Attr::Str, Attr::Hea]),
                    avg_of_player(rp, &[Attr::Jum, Attr::Str, Attr::Hea]),
                    avg_of_player(tp, &[Attr::Pac, Attr::Acc, Attr::Otb]),
                    avg_of_player(rp, &[Attr::Pac, Attr::Acc, Attr::Otb]),
                ) {
                    if air_t + 1.0 < air_r && mob_t > mob_r + 0.5 {
                        inverted = true;
                        break;
                    }
                }
            }
            if inverted {
                break;
            }
        }
        if inverted {
            pen += 8.0;
        }
    }

    // Relative league-strength tactical posture bias
    if let Some(lg) = league {
        match lg.strength {
            RelativeStrength::Underdog => {
                if sr.rd_n < 4 {
                    pen += 3.0;
                }
                if shape_gap(t) > 12.0 {
                    pen += 2.0;
                }
                let oop_dm_or_3cb = t.slots.iter().any(|s| {
                    slot_info(&t.oop_form, &s.oop_code).is_some_and(|m| m.group == PosGroup::Dm)
                }) || t
                    .slots
                    .iter()
                    .filter(|s| {
                        slot_info(&t.oop_form, &s.oop_code)
                            .is_some_and(|m| m.group == PosGroup::Dc)
                    })
                    .count()
                    >= 3;
                if oop_dm_or_3cb {
                    pen = (pen - 1.5).max(0.0);
                }
            }
            RelativeStrength::Dominant => {
                if sr.box_n >= 3 && sr.creators >= 2 {
                    pen = (pen - 1.5).max(0.0);
                }
            }
            RelativeStrength::Strong | RelativeStrength::Mid => {}
        }
    }

    pen
}

/// Average Pace/Acceleration of the XI's centre-backs (`PosGroup::Dc`).
fn xi_cb_pace(t: &Tactic, players: &[Player]) -> Option<f32> {
    let mut sum = 0.0_f32;
    let mut n = 0_usize;
    for s in &t.slots {
        let Some(a) = slot_info(&t.ip_form, &s.ip_code) else {
            continue;
        };
        if a.group != PosGroup::Dc {
            continue;
        }
        let Some(pid) = s.pid.as_deref() else {
            continue;
        };
        let Some(p) = players.iter().find(|p| p.id == pid) else {
            continue;
        };
        if let (Some(pac), Some(acc)) = (p.attr(Attr::Pac), p.attr(Attr::Acc)) {
            sum += (pac + acc) / 2.0;
            n += 1;
        }
    }
    (n > 0).then(|| sum / n as f32)
}

/// Apply the chosen out-of-possession plan on top of the squad-driven instructions.
/// Line and trigger press move in opposite directions; counter-press only when shapes stay close.
/// Never pushes the line higher than Standard when centre-backs sit below the league-calibrated pace floor.
fn apply_style(
    g: &mut GeneratedTis,
    style: PlanStyle,
    exp: Expectation,
    gap: f64,
    cb_pace: Option<f32>,
    league: Option<&LeagueContext>,
    lang: Lang,
) {
    let trigger = g.ti.get("trigger").copied().unwrap_or(2);
    let cb_lim = slow_cb_threshold(league);
    let slow_cbs = cb_pace.filter(|&sp| sp < cb_lim);
    let slow_cb_why = |sp: f32| match (lang, league) {
        (Lang::Pt, Some(lg)) => format!(
            "Centrais ({sp:.1}) abaixo do ritmo dos avançados da liga ({:.1}): linha mantida em Normal para proteger as costas.",
            lg.league_fw_pace
        ),
        (Lang::En, Some(lg)) => format!(
            "Centre-backs ({sp:.1}) below league forwards' pace ({:.1}): defensive line held at Standard to protect space in behind.",
            lg.league_fw_pace
        ),
        (Lang::Pt, None) => format!("Centrais lentos ({sp:.1}): linha mantida em Normal para proteger as costas."),
        (Lang::En, None) => format!("Slow centre-backs ({sp:.1}): defensive line held at Standard to protect space in behind."),
    };
    let mut set = |k: &str, v: usize, why: &str| {
        g.ti.insert(k.to_string(), v);
        g.reasons.insert(k.to_string(), why.to_string());
    };
    match style {
        PlanStyle::Auto => {}
        PlanStyle::HighBlock => {
            set("loe", 2, l(lang, "Plano bloco alto: pressão alta para prender o adversário.", "High block plan: a high press pins the opponent back."));
            if let Some(sp) = slow_cbs {
                set("dline", 2, &slow_cb_why(sp));
            } else {
                set("dline", 3, l(lang, "Plano bloco alto: linha subida comprime o espaço.", "High block plan: a higher line compresses the space."));
            }
            if trigger > 2 {
                set("trigger", 2, l(lang, "Linha subida: pressão por gatilho equilibrada para não abrir as costas.", "Higher line: balanced trigger press so the space in behind stays shut."));
            }
            if gap <= SHAPE_GAP_COUNTER_PRESS_MAX {
                set("def_trans", 2, l(lang, "Plano bloco alto com formas próximas: counter-press.", "High block plan with close shapes: counter-press."));
            } else {
                set("def_trans", 1, l(lang, "Formas com e sem bola muito diferentes: counter-press chegaria tarde.", "In- and out-of-possession shapes differ a lot: a counter-press would arrive late."));
            }
        }
        PlanStyle::ShiftingBlock => {
            if let Some(sp) = slow_cbs {
                set("dline", 2, &slow_cb_why(sp));
            } else {
                set("dline", 3, l(lang, "Plano segurar a linha: linha subida mantém o bloco compacto.", "Hold-the-line plan: a higher line keeps the block compact."));
            }
            let (v, why) = if exp == Expectation::Low {
                (0, l(lang, "Plano segurar a linha: bloco baixo.", "Hold-the-line plan: low block."))
            } else {
                (1, l(lang, "Plano segurar a linha: bloco médio.", "Hold-the-line plan: mid block."))
            };
            set("loe", v, why);
            if trigger > 2 {
                set("trigger", 2, l(lang, "Plano segurar a linha: não sai do bloco para pressionar.", "Hold-the-line plan: the block does not break to press."));
            }
            set("def_trans", 0, l(lang, "Plano segurar a linha: reagrupa primeiro.", "Hold-the-line plan: regroup first."));
        }
        PlanStyle::ControlledPossession => {
            g.ment = Mentality::Cautious;
            g.ment_why = l(
                lang,
                "Posse controlada (Maddux): Cautious reduz risco com bola e estreita conexões, permitindo subir a linha e a pressão sem descompactar o bloco.",
                "Controlled possession (Maddux): Cautious cuts on-ball risk and tightens connections while letting you push lines and press higher in shape.",
            )
            .to_string();
            set("passing", 1, l(lang, "Posse controlada: passe curto entre apoios próximos.", "Controlled possession: shorter passing between close links."));
            set("tempo", 2, l(lang, "Posse controlada: ritmo equilibrado evita perdas desnecessárias.", "Controlled possession: balanced tempo avoids careless turnovers."));
            set("width", 2, l(lang, "Cautious já estreita o bloco: largura normal mantém linhas de passe limpas.", "Cautious already narrows the shape: standard width keeps passing lanes open."));
            set("att_trans", 0, l(lang, "Ao recuperar, reorganiza a posse com calma.", "After recovery, hold shape and secure possession."));
            set("buildup", 0, l(lang, "Sair a jogar pela pressão com apoios curtos.", "Play through the press with close build-up links."));
            set("goal_kicks", 0, l(lang, "Pontapés de baliza curtos para manter a bola.", "Short goal kicks to retain possession."));
            set("gk_speed", 0, l(lang, "Reposicionar a equipa com calma.", "Slow keeper pace to let the team set up."));
            set("long_shots", 0, l(lang, "Evita remates de longe de baixo valor.", "Discourage low-value long shots."));
            set("loe", 2, l(lang, "Cautious baixa a linha base: pressão alta para recuperar em bloco.", "Cautious drops the baseline: high press to win the ball back upfield."));
            if let Some(sp) = slow_cbs {
                set("dline", 2, &slow_cb_why(sp));
            } else {
                set("dline", 3, l(lang, "Linha subida compensa o Cautious e comprime o meio-campo.", "Higher line offsets Cautious and compresses midfield."));
            }
            set("trigger", 3, l(lang, "Em Cautious, Pressionar Mais equivale a pressão neutra e disciplinada.", "Under Cautious, More Often nets out to a disciplined, shape-holding press."));
            set("press_trap", 0, l(lang, "Canaliza o adversário para dentro onde os DMs recuperam.", "Trap opponents inside toward the DM recovery zone."));
            set("cross_eng", 2, l(lang, "Impede cruzamentos nas alas.", "Stop crosses out wide."));
            if gap <= SHAPE_GAP_COUNTER_PRESS_MAX {
                set("def_trans", 2, l(lang, "Formas próximas: counter-press imediato após a perda.", "Close shapes: counter-press straight after losing the ball."));
            } else {
                set("def_trans", 1, l(lang, "Formas IP/OOP distantes: transição equilibrada evita contra-pressão fora de forma.", "Wide IP/OOP shape gap: balanced transition avoids out-of-shape counter-pressing."));
            }
        }
    }
}

fn build_plan_summary(
    ip_form: &str,
    oop_form: &str,
    t: &Tactic,
    sr: &SynergyReport,
    style: PlanStyle,
    league: Option<&LeagueContext>,
    lang: Lang,
) -> String {
    let loe = t.ti.get("loe").copied().unwrap_or(1);
    let dline = t.ti.get("dline").copied().unwrap_or(2);
    let def_trans = t.ti.get("def_trans").copied().unwrap_or(1);
    let press_txt = match loe {
        2 => l(lang, "pressão alta", "high press"),
        1 => l(lang, "bloco médio", "mid block"),
        _ => l(lang, "bloco baixo", "low block"),
    };
    let line_txt = match dline {
        3 | 4 => l(lang, "linha subida", "higher line"),
        2 => l(lang, "linha normal", "standard line"),
        _ => l(lang, "linha baixa", "lower line"),
    };
    let trans_txt = match def_trans {
        2 => l(lang, "contra-pressão", "counter-press"),
        0 => l(lang, "reagrupamento", "regroup"),
        _ => l(lang, "transição equilibrada", "balanced transition"),
    };
    let plan_lbl = style.label(lang);
    let prefix = league
        .map(|lg| {
            format!(
                "[{} · #{}/{} {}, {:+.1} CA] ",
                lg.name,
                lg.strength_rank,
                lg.club_count,
                lg.strength.label(lang),
                lg.ca_delta()
            )
        })
        .unwrap_or_default();
    match lang {
        Lang::Pt => format!(
            "{prefix}{ip_form} → {oop_form} ({plan_lbl}): {} na área, {} criativo(s), {} na rest-defence; {press_txt}, {line_txt}, {trans_txt}.",
            sr.box_n, sr.creators, sr.rd_n
        ),
        Lang::En => format!(
            "{prefix}{ip_form} → {oop_form} ({plan_lbl}): {} box attacker(s), {} creator(s), {} in rest-defence; {press_txt}, {line_txt}, {trans_txt}.",
            sr.box_n, sr.creators, sr.rd_n
        ),
    }
}

/// Generate an optimal tactic + up to 3 distinct-formation alternatives for `players`.
pub fn generate_tactic(
    players: &[Player],
    cfg: &GeneratorConfig,
    lang: Lang,
    mut on_progress: impl FnMut(GenProgress),
) -> Option<GeneratorResult> {
    if players.len() < 11 {
        return None;
    }
    let exp = cfg.expect;
    let league = cfg.league.as_ref();
    let (w_syn, w_fit, w_bal) = if cfg.use_synergy {
        (0.34f64, 0.36f64, 0.30f64)
    } else {
        (0.0f64, 0.60f64, 0.40f64)
    };
    // Final ranking: 34% fit / 36% synergy / 30% balance; without synergy, the objective's 60/0/40.
    let (rank_fit, rank_syn) = if cfg.use_synergy {
        (0.34, 0.36)
    } else {
        (w_fit, 0.0)
    };
    let must: HashSet<&str> = cfg.must.iter().map(String::as_str).collect();
    let youth: HashSet<&str> = cfg.youth.iter().map(String::as_str).collect();
    let star = cfg.star.as_deref().filter(|s| !s.is_empty());
    let depth = if cfg.depth == 0 { 16 } else { cfg.depth };

    on_progress(GenProgress {
        done: 0,
        total: 1,
        label: l(
            lang,
            "A avaliar todos os pares de formações",
            "Evaluating every pair of formations",
        )
        .to_string(),
    });

    let mut scorer = Scorer::new(players, cfg.fit_mode, cfg.weak_foot_flanks, league);
    let bonus = |p: &Player| -> f64 {
        let young = youth.contains(p.id.as_str());
        let is_star = star == Some(p.id.as_str());
        match cfg.fit_mode {
            FitMode::Pure if young => 6.0,
            FitMode::Pure => 0.0,
            FitMode::Me => {
                f64::from(young) * YOUTH_POINTS + f64::from(is_star) * STAR_POINTS
            }
        }
    };
    let weight = |p: &Player| -> f64 {
        if star == Some(p.id.as_str()) {
            1.6
        } else {
            1.0
        }
    };
    let id_to_idx: HashMap<&str, usize> = players
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.as_str(), i))
        .collect();

    // ---------- 1. Fast pre-selection across all formation pairs
    let pairs_all: Vec<FormationPair> = match cfg.style.oop_shapes() {
        None => formation_pairs(4),
        Some(shapes) => formation_pairs(usize::MAX)
            .into_iter()
            .filter(|p| shapes.contains(&p.oop))
            .collect(),
    };
    let considered = pairs_all.len();
    let mut quick: Vec<(FormationPair, f64)> = Vec::with_capacity(considered);
    for pr in pairs_all {
        let matched = match_formations(pr.ip, pr.oop);
        let metas: Vec<(SlotMeta, SlotMeta)> = matched
            .iter()
            .filter_map(|(ic, oc)| Some((slot_info(pr.ip, ic)?, slot_info(pr.oop, oc)?)))
            .collect();
        let n = metas.len();
        let m = players.len().max(n);
        let mut cost = vec![vec![1000.0f64; m]; n];
        let mut best_table = vec![vec![0.0f64; players.len()]; n];
        let oop_dm_count = metas
            .iter()
            .filter(|(_, b)| b.group == PosGroup::Dm)
            .count();
        for (si, (a, b)) in metas.iter().enumerate() {
            let ip_roles = ip_candidates(a);
            let op_role = role_by_id(oop_role_for_style(b.group, cfg.style, oop_dm_count));
            for (pi, p) in players.iter().enumerate() {
                let bp = scorer.best_value(pi, a, b, &ip_roles, op_role);
                best_table[si][pi] = bp;
                let must_pen = if must.contains(p.id.as_str()) {
                    1000.0
                } else {
                    0.0
                };
                cost[si][pi] = -(bp + bonus(p)) * weight(p) - must_pen;
            }
        }
        let asg = hungarian(&cost);
        let mut sum = 0.0f64;
        let mut wsum = 0.0f64;
        for (si, &pi) in asg.iter().enumerate() {
            if let Some(p) = players.get(pi) {
                let w = weight(p);
                sum += best_table[si][pi] * w;
                wsum += w;
            }
        }
        let shape = match cfg.fit_mode {
            FitMode::Pure => 0.0,
            FitMode::Me => shape_bonus(pr.ip, pr.oop, cfg.fit_mode) / n as f64,
        };
        let qscore = if wsum > 0.0 { sum / wsum } else { 0.0 };
        quick.push((pr, qscore + shape));
    }
    quick.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut shortlist: Vec<FormationPair> = Vec::new();
    let mut per_ip_count: HashMap<&'static str, usize> = HashMap::new();
    for (pr, _) in quick {
        let c = per_ip_count.entry(pr.ip).or_insert(0);
        if *c >= 2 {
            continue;
        }
        *c += 1;
        shortlist.push(pr);
        if shortlist.len() >= depth {
            break;
        }
    }

    // ---------- 2. Joint optimization: roles × XI
    let assign = |t: &mut Tactic, scorer: &mut Scorer<'_>| {
        let n = t.slots.len();
        let m = players.len().max(n);
        let mut cost = vec![vec![1000.0f64; m]; n];
        for (si, s) in t.slots.iter().enumerate() {
            let (Some(a), Some(b), Some(ri), Some(ro)) = (
                slot_info(&t.ip_form, &s.ip_code),
                slot_info(&t.oop_form, &s.oop_code),
                role_by_id(&s.ip),
                role_by_id(&s.oop),
            ) else {
                continue;
            };
            for (pi, p) in players.iter().enumerate() {
                let must_pen = if must.contains(p.id.as_str()) {
                    1000.0
                } else {
                    0.0
                };
                let value = scorer.value(pi, &a, &b, ri, ro);
                cost[si][pi] = -(value + bonus(p)) * weight(p) - must_pen;
            }
        }
        let asg = hungarian(&cost);
        for (si, s) in t.slots.iter_mut().enumerate() {
            s.pid = asg
                .get(si)
                .and_then(|&pi| players.get(pi))
                .map(|p| p.id.clone());
        }
    };

    let objective = |t: &Tactic, scorer: &mut Scorer<'_>| -> Eval {
        let mut sum = 0.0f64;
        let mut role_sum = 0.0f64;
        let mut wsum = 0.0f64;
        let mut value_sum = 0.0f64;
        let mut xi_points = 0.0f64;
        let mut slot_fits: Vec<f64> = Vec::with_capacity(t.slots.len());
        for s in &t.slots {
            let Some(pid) = s.pid.as_deref() else {
                continue;
            };
            let Some(&pi) = id_to_idx.get(pid) else {
                continue;
            };
            let (Some(a), Some(b), Some(ri), Some(ro)) = (
                slot_info(&t.ip_form, &s.ip_code),
                slot_info(&t.oop_form, &s.oop_code),
                role_by_id(&s.ip),
                role_by_id(&s.oop),
            ) else {
                continue;
            };
            let p = &players[pi];
            let w = weight(p);
            let fit = scorer.fit(pi, &a, &b, ri, ro);
            slot_fits.push(fit);
            sum += (fit + bonus(p)) * w;
            role_sum += role_bonus(ri, &a, cfg.fit_mode) * w;
            wsum += w;
            if let Some(table) = &scorer.points {
                xi_points += table.over_average(pi, &a, &b);
                value_sum += (scorer.value(pi, &a, &b, ri, ro) + bonus(p)) * w;
            }
        }
        let fit_avg = if wsum > 0.0 { sum / wsum } else { 0.0 };
        let au = audit_tactic_with_league(t, players, cfg.fit_mode, league, lang);
        let bal = au.overall as f64;
        let sr = synergy_report(t, players, lang);
        // Season points already judge every slot.
        let in_points = scorer.points.is_some();
        let judged_fits: &[f64] = if in_points { &[] } else { &slot_fits };
        let pen = team_penalty(t, players, &sr, &au, judged_fits, league);
        let syn = if w_syn > 0.0 { sr.score as f64 } else { 0.0 };
        let role_avg = if wsum > 0.0 { role_sum / wsum } else { 0.0 };
        let points = in_points.then(|| {
            let short_of_perfect = (100.0 - syn) * w_syn + (100.0 - bal) * w_bal + pen;
            PointsEval {
                xi: xi_points,
                tactic: xi_points + role_sum - short_of_perfect * TEAM_RULES_POINTS,
            }
        });
        let v = match points {
            Some(p) => value_sum + p.tactic - p.xi,
            None => (fit_avg + role_avg) * w_fit + syn * w_syn + bal * w_bal - pen,
        };
        Eval {
            v,
            fit_avg,
            bal,
            syn,
            pen,
            points,
        }
    };

    // Team-level local search: try the best bench candidates in each non-must slot (ranked by
    // best fit across the candidate IP roles, optimizing the IP role), then swap XI pairs
    // (including role swaps for matching IP position groups). Accepts only strict gains.
    let improve = |t: &mut Tactic, scorer: &mut Scorer<'_>| {
        let mut best = objective(&*t, &mut *scorer).v;
        for si in 0..t.slots.len() {
            let Some(cur) = t.slots[si].pid.clone() else {
                continue;
            };
            if must.contains(cur.as_str()) || star == Some(cur.as_str()) {
                continue;
            }
            let (Some(a), Some(b)) = (
                slot_info(&t.ip_form, &t.slots[si].ip_code),
                slot_info(&t.oop_form, &t.slots[si].oop_code),
            ) else {
                continue;
            };
            let oop_dm_count = t
                .slots
                .iter()
                .filter(|s| {
                    slot_info(&t.oop_form, &s.oop_code).is_some_and(|m| m.group == PosGroup::Dm)
                })
                .count();
            let ip_roles = ip_candidates(&a);
            let op_role = role_by_id(oop_role_for_style(b.group, cfg.style, oop_dm_count));
            let cands: Vec<usize> = {
                let in_xi: HashSet<&str> = t.slots.iter().filter_map(|s| s.pid.as_deref()).collect();
                let mut c: Vec<(f64, usize)> = (0..players.len())
                    .filter(|&pi| !in_xi.contains(players[pi].id.as_str()))
                    .map(|pi| (scorer.best_value(pi, &a, &b, &ip_roles, op_role), pi))
                    .collect();
                c.sort_by(|x, y| y.0.total_cmp(&x.0));
                c.into_iter().take(6).map(|(_, pi)| pi).collect()
            };
            for pi in cands {
                let prev_pid = t.slots[si].pid.clone();
                let prev_ip = t.slots[si].ip.clone();
                t.slots[si].pid = Some(players[pi].id.clone());

                let mut best_ip = prev_ip.clone();
                let mut best_ip_v = f64::NEG_INFINITY;
                for r in &ip_roles {
                    t.slots[si].ip = r.id.to_string();
                    let v = objective(&*t, &mut *scorer).v;
                    if v > best_ip_v + 1e-9 {
                        best_ip_v = v;
                        best_ip = r.id.to_string();
                    }
                }
                t.slots[si].ip = best_ip;

                if best_ip_v > best + 1e-9 {
                    best = best_ip_v;
                } else {
                    t.slots[si].pid = prev_pid;
                    t.slots[si].ip = prev_ip;
                }
            }
        }
        for si in 0..t.slots.len() {
            for sj in si + 1..t.slots.len() {
                let (lo, hi) = t.slots.split_at_mut(sj);
                std::mem::swap(&mut lo[si].pid, &mut hi[0].pid);
                let v_pid = objective(&*t, &mut *scorer).v;

                let can_swap_roles = match (
                    slot_info(&t.ip_form, &t.slots[si].ip_code),
                    slot_info(&t.ip_form, &t.slots[sj].ip_code),
                ) {
                    (Some(ai), Some(aj)) if ai.group == aj.group => {
                        valid_role(&t.slots[sj].ip, ai.group, Phase::Ip, Some(&ai.code), ai.wide_cb)
                            && valid_role(
                                &t.slots[si].ip,
                                aj.group,
                                Phase::Ip,
                                Some(&aj.code),
                                aj.wide_cb,
                            )
                    }
                    _ => false,
                };

                if can_swap_roles {
                    let (lo, hi) = t.slots.split_at_mut(sj);
                    std::mem::swap(&mut lo[si].ip, &mut hi[0].ip);
                    let v_both = objective(&*t, &mut *scorer).v;
                    if v_both > v_pid && v_both > best + 1e-9 {
                        best = v_both;
                    } else if v_pid > best + 1e-9 {
                        let (lo, hi) = t.slots.split_at_mut(sj);
                        std::mem::swap(&mut lo[si].ip, &mut hi[0].ip);
                        best = v_pid;
                    } else {
                        let (lo, hi) = t.slots.split_at_mut(sj);
                        std::mem::swap(&mut lo[si].ip, &mut hi[0].ip);
                        std::mem::swap(&mut lo[si].pid, &mut hi[0].pid);
                    }
                } else if v_pid > best + 1e-9 {
                    best = v_pid;
                } else {
                    let (lo, hi) = t.slots.split_at_mut(sj);
                    std::mem::swap(&mut lo[si].pid, &mut hi[0].pid);
                }
            }
        }
        // Single-slot IP role neighborhood polish inside improve (TODO.md #3)
        for si in 0..t.slots.len() {
            if t.slots[si].pid.is_none() {
                continue;
            }
            let Some(a) = slot_info(&t.ip_form, &t.slots[si].ip_code) else {
                continue;
            };
            if a.group == PosGroup::Gk {
                continue;
            }
            let orig_ip = t.slots[si].ip.clone();
            let mut best_ip = orig_ip.clone();
            for role in ip_candidates(&a) {
                if role.id == orig_ip {
                    continue;
                }
                t.slots[si].ip = role.id.to_string();
                let v = objective(&*t, &mut *scorer).v;
                if v > best + 1e-6 {
                    best = v;
                    best_ip = role.id.to_string();
                }
            }
            t.slots[si].ip = best_ip;
        }
    };

    let optimised = shortlist.len();
    let mut results: Vec<GeneratedCandidate> = Vec::with_capacity(optimised);
    for (k, pr) in shortlist.iter().enumerate() {
        on_progress(GenProgress {
            done: k,
            total: optimised,
            label: format!(
                "{} {} → {}",
                l(lang, "A optimizar", "Optimising"),
                pr.ip,
                pr.oop
            ),
        });
        let mut t = new_tactic(pr.ip, pr.oop, lang);
        let oop_dm_count = t
            .slots
            .iter()
            .filter(|s| slot_info(pr.oop, &s.oop_code).is_some_and(|m| m.group == PosGroup::Dm))
            .count();
        for s in &mut t.slots {
            if let Some(b) = slot_info(pr.oop, &s.oop_code) {
                s.oop = oop_role_for_style(b.group, cfg.style, oop_dm_count).to_string();
            }
        }
        t.ment = exp.mentality();
        t.name = format!("{} ({})", pr.ip, l(lang, "gerada", "generated"));
        assign(&mut t, &mut scorer);
        let mut prov = generate_tis_with_league(&t, players, exp, league, lang);
        apply_style(&mut prov, cfg.style, exp, shape_gap(&t), xi_cb_pace(&t, players), league, lang);
        t.ti = prov.ti;
        t.ment = prov.ment;
        for pass in 0..2 {
            for si in 0..t.slots.len() {
                if t.slots[si].pid.is_none() {
                    continue;
                }
                let Some(a) = slot_info(&t.ip_form, &t.slots[si].ip_code) else {
                    continue;
                };
                let mut best_ip = t.slots[si].ip.clone();
                let mut best_v = f64::NEG_INFINITY;
                for r in ip_candidates(&a) {
                    t.slots[si].ip = r.id.to_string();
                    let v = objective(&t, &mut scorer).v;
                    if v > best_v + 1e-9 {
                        best_v = v;
                        best_ip = r.id.to_string();
                    }
                }
                t.slots[si].ip = best_ip;
            }
            assign(&mut t, &mut scorer);
            if pass == 0 {
                let mut prov = generate_tis_with_league(&t, players, exp, league, lang);
                apply_style(&mut prov, cfg.style, exp, shape_gap(&t), xi_cb_pace(&t, players), league, lang);
                t.ti = prov.ti;
                t.ment = prov.ment;
            }
        }
        improve(&mut t, &mut scorer);
        let e = objective(&t, &mut scorer);
        results.push(GeneratedCandidate {
            ip_form: pr.ip.to_string(),
            oop_form: pr.oop.to_string(),
            tactic: t,
            fit_avg: e.fit_avg.round() as u8,
            balance: e.bal.round() as u8,
            syn: e.syn.round() as u8,
            total: 0,
            score_v: e.v,
            xi_points: None,
            reasons: BTreeMap::new(),
            pi_reasons: BTreeMap::new(),
            ment_why: String::new(),
            plan_summary: String::new(),
            audit: audit_tactic_with_league(&new_tactic(pr.ip, pr.oop, lang), &[], cfg.fit_mode, league, lang),
            synergy: synergy_report(&new_tactic(pr.ip, pr.oop, lang), &[], lang),
        });
    }
    results.sort_by(|a, b| b.score_v.total_cmp(&a.score_v));

    on_progress(GenProgress {
        done: optimised,
        total: optimised,
        label: l(
            lang,
            "A gerar instruções, bolas paradas e alternativas",
            "Building instructions, set pieces and alternatives",
        )
        .to_string(),
    });

    // ---------- 3. Reasoned Team Instructions + TI-aware role polish + PIs + final scoring
    for r in &mut results {
        let mut g = generate_tis_with_league(&r.tactic, players, exp, league, lang);
        apply_style(&mut g, cfg.style, exp, shape_gap(&r.tactic), xi_cb_pace(&r.tactic, players), league, lang);
        r.tactic.ti = g.ti;
        r.tactic.ment = g.ment;
        r.ment_why = g.ment_why;

        // One final TI-aware role polish pass against final TIs and mentality
        for si in 0..r.tactic.slots.len() {
            if r.tactic.slots[si].pid.is_none() {
                continue;
            }
            let Some(a) = slot_info(&r.tactic.ip_form, &r.tactic.slots[si].ip_code) else {
                continue;
            };
            let orig_ip = r.tactic.slots[si].ip.clone();
            let mut best_ip = orig_ip.clone();
            let mut best_v = objective(&r.tactic, &mut scorer).v;
            for role in ip_candidates(&a) {
                if role.id == orig_ip {
                    continue;
                }
                r.tactic.slots[si].ip = role.id.to_string();
                let v = objective(&r.tactic, &mut scorer).v;
                if v > best_v + 1e-9 {
                    best_v = v;
                    best_ip = role.id.to_string();
                }
            }
            r.tactic.slots[si].ip = best_ip;
        }

        // Player instructions first: they count towards the complexity the team ones must fit in.
        r.pi_reasons = assign_pis(&mut r.tactic, players, league, lang);
        let mut g = generate_tis_with_league(&r.tactic, players, exp, league, lang);
        apply_style(&mut g, cfg.style, exp, shape_gap(&r.tactic), xi_cb_pace(&r.tactic, players), league, lang);
        r.tactic.ti = g.ti;
        r.tactic.ment = g.ment;
        r.ment_why = g.ment_why;
        r.reasons = g.reasons;

        let e = objective(&r.tactic, &mut scorer);
        // Compute displayed XI fit without the artificial youth-priority bonus.
        let real_fit_avg = {
            let (mut s, mut w) = (0.0f64, 0.0f64);
            for slot in &r.tactic.slots {
                if let (Some(pid), Some(a), Some(b), Some(ri), Some(ro)) = (
                    slot.pid.as_deref(),
                    slot_info(&r.tactic.ip_form, &slot.ip_code),
                    slot_info(&r.tactic.oop_form, &slot.oop_code),
                    role_by_id(&slot.ip),
                    role_by_id(&slot.oop),
                ) {
                    if let Some(&pi) = id_to_idx.get(pid) {
                        let pw = weight(&players[pi]);
                        s += scorer.fit(pi, &a, &b, ri, ro) * pw;
                        w += pw;
                    }
                }
            }
            if w > 0.0 { s / w } else { 0.0 }
        };
        // Without league data the average is a made-up player, so the number would mean little.
        r.xi_points = e
            .points
            .filter(|_| league.is_some_and(|l| l.starter_points.is_some()))
            .map(|p| p.xi);
        r.fit_avg = real_fit_avg.round() as u8;
        r.balance = e.bal.round() as u8;
        r.audit = audit_tactic_with_league(&r.tactic, players, cfg.fit_mode, league, lang);
        r.synergy = synergy_report(&r.tactic, players, lang);
        r.syn = r.synergy.score;
        r.plan_summary = build_plan_summary(&r.ip_form, &r.oop_form, &r.tactic, &r.synergy, cfg.style, league, lang);
        let shape = shape_bonus(&r.tactic.ip_form, &r.tactic.oop_form, cfg.fit_mode);
        let total = match e.points {
            Some(p) => p.total(shape),
            None => e.fit_avg * rank_fit + e.syn * rank_syn + e.bal * w_bal - e.pen + shape,
        };
        r.total = total.round().clamp(0.0, 100.0) as u8;
        r.score_v = e.v + if e.points.is_some() { shape } else { 0.0 };
    }
    results.sort_by(|a, b| {
        let by_value = b.score_v.total_cmp(&a.score_v);
        match cfg.fit_mode {
            FitMode::Pure => b.total.cmp(&a.total).then(by_value),
            FitMode::Me => by_value,
        }
    });

    let mut iter = results.into_iter();
    let main = iter.next()?;
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(main.tactic.ip_form.clone());
    let mut alts: Vec<GeneratedCandidate> = Vec::new();
    let tested = |c: &GeneratedCandidate| is_tested_shape(&c.tactic.ip_form, &c.tactic.oop_form);
    for r in iter {
        if seen.contains(&r.tactic.ip_form) {
            continue;
        }
        // Keep variety in the last alternative: if everything above is conventional, prefer a
        // tested shape; if everything above is tested, prefer a conventional shape.
        if alts.len() == 2 {
            let all_tested = tested(&main) && alts.iter().all(tested);
            let none_tested = !tested(&main) && alts.iter().all(|a| !tested(a));
            if (all_tested && tested(&r)) || (none_tested && !tested(&r)) {
                continue;
            }
        }
        seen.insert(r.tactic.ip_form.clone());
        alts.push(r);
        if alts.len() == 3 {
            break;
        }
    }

    Some(GeneratorResult {
        main,
        alts,
        considered,
        optimised,
        expect: exp,
        league: cfg.league.clone(),
    })
}

// ============================================================================
// Depth Chart & Weak Spots
// ============================================================================

/// Top `n` candidates in the squad for each tactical slot.
pub fn depth_chart(t: &Tactic, players: &[Player], n: usize, mode: FitMode) -> Vec<DepthSlot> {
    t.slots
        .iter()
        .map(|s| {
            let mut list: Vec<BenchCandidate> = players
                .iter()
                .map(|p| BenchCandidate {
                    player_id: p.id.clone(),
                    player_name: p.name.clone(),
                    age: p.age,
                    score: slot_score(p, t, s, mode),
                })
                .collect();
            list.sort_by_key(|a| std::cmp::Reverse(a.score));
            list.truncate(n);
            DepthSlot {
                code: s.ip_code.clone(),
                list,
            }
        })
        .collect()
}

/// Urgent recruitment/training spots where starter `< 55` or best alternative `< 45`.
pub fn weak_spots(t: &Tactic, players: &[Player], mode: FitMode) -> Vec<WeakSpot> {
    let pm: HashMap<&str, &Player> = players.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut out: Vec<WeakSpot> = t
        .slots
        .iter()
        .filter_map(|s| {
            let ri = role_by_id(&s.ip)?;
            let p = s.pid.as_deref().and_then(|id| pm.get(id).copied());
            let sc = p.map(|x| slot_score(x, t, s, mode)).unwrap_or(0);
            let alt = players
                .iter()
                .filter(|q| s.pid.as_deref() != Some(q.id.as_str()))
                .map(|q| slot_score(q, t, s, mode))
                .max()
                .unwrap_or(0);
            let mut lack: Vec<(Attr, f32)> = p
                .map(|x| {
                    ri.key
                        .iter()
                        .filter_map(|&k| Some((k, x.attr(k)?)))
                        .collect()
                })
                .unwrap_or_default();
            lack.sort_by(|a, b| a.1.total_cmp(&b.1));
            let lack_attrs: Vec<Attr> = lack.into_iter().take(3).map(|(k, _)| k).collect();
            let urgent = sc < 55 || alt < 45;
            urgent.then(|| WeakSpot {
                code: s.ip_code.clone(),
                role_id: ri.id,
                player_id: p.map(|x| x.id.clone()),
                player_name: p.map(|x| x.name.clone()),
                score: sc,
                alt,
                lack: lack_attrs,
                urgent,
            })
        })
        .collect();
    out.sort_by_key(|x| x.score);
    out
}

/// Familiarity areas of `current` that switching to `new` would change (0..=8): both shapes, then
/// the team-instruction keys each Tactical Understanding area trains.
pub fn changed_familiarity_areas(current: &Tactic, new: &Tactic) -> usize {
    let shapes =
        usize::from(current.ip_form != new.ip_form) + usize::from(current.oop_form != new.oop_form);
    let tis = TRAINING_AREAS
        .iter()
        .filter(|a| a.ti_keys.iter().any(|k| ti_val(current, k) != ti_val(new, k)))
        .count();
    shapes + tis
}

/// Cost of switching from `current` to `new`, from Right Mate's FM27 study (parts 4–6, FMPortugal):
/// day one of a new tactic won ~10 fewer matches per 100; one match a week takes ~12 weeks to
/// relearn, and the two shapes are the slowest areas. `None` when the new tactic keeps every
/// familiarity area.
pub fn tactic_change_note(current: &Tactic, new: &Tactic, lang: Lang) -> Option<String> {
    let changed = changed_familiarity_areas(current, new);
    if changed == 0 {
        return None;
    }
    let new_shape = current.ip_form != new.ip_form || current.oop_form != new.oop_form;
    Some(if changed <= 2 && !new_shape {
        match lang {
            Lang::Pt => format!("Muda {changed} de 8 áreas de familiaridade face à tática ativa e mantém as formações: uma tática próxima partilha o treino com a atual (Right Mate, FM27)."),
            Lang::En => format!("Changes {changed} of 8 familiarity areas from your active tactic and keeps both shapes: a close tactic shares training with the current one (Right Mate, FM27)."),
        }
    } else {
        match lang {
            Lang::Pt => format!("Muda {changed} de 8 áreas de familiaridade face à tática ativa. Nos testes FM27, uma tática nova perde ~10 vitórias em 100 no primeiro dia e leva ~12 semanas a recuperar com um jogo por semana. Mude cedo (pré-época), faça dela a tática principal e treine-a."),
            Lang::En => format!("Changes {changed} of 8 familiarity areas from your active tactic. In FM27 tests a brand-new tactic won ~10 fewer matches per 100 on day one and took ~12 weeks to relearn at one match a week. Switch early (pre-season), make it your main tactic and train it."),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::pi_rules::pi_violations;
    use crate::data::ti_val;
    use crate::types::Foot;

    fn mk_player(id: &str, name: &str, pos: &[&str], overrides: &[(Attr, f32)], base: f32) -> Player {
        let mut a = BTreeMap::new();
        for &attr in &Attr::ALL {
            a.insert(attr, base);
        }
        for &(k, v) in overrides {
            a.insert(k, v);
        }
        Player {
            id: id.to_string(),
            name: name.to_string(),
            pos: pos.iter().map(|s| s.to_string()).collect(),
            pos_raw: pos.join(","),
            age: Some(25.0),
            a,
            foot: Some(Foot::R),
            ..Default::default()
        }
    }

    #[test]
    fn cohesion_first_handles_slow_cbs_target_runner_pair_and_ball_playing_dm() {
        // Synthetic 14-player squad:
        // - Weak GK/CB passing & slow CBs (Pac/Acc = 9)
        // - Strong aerial target ST (Jum/Str/Hea = 17, Pac/Acc = 10) + fast runner ST (Pac/Acc = 16, Jum/Str/Hea = 8)
        // - Ball-playing DM (Pas/Vis/Dec/Fir/Tec = 16) + destroyer DM (Tck/Pos/Ant/Cnt = 15)
        let squad = vec![
            mk_player(
                "gk1",
                "Keeper One",
                &["GK"],
                &[
                    (Attr::Ref, 14.0),
                    (Attr::Han, 14.0),
                    (Attr::Ovo, 13.0),
                    (Attr::Pas, 6.0),
                    (Attr::Fir, 6.0),
                    (Attr::Cmp, 7.0),
                    (Attr::Kic, 7.0),
                ],
                11.0,
            ),
            mk_player(
                "dl1",
                "Left Back",
                &["D_LR:L"],
                &[(Attr::Tck, 13.0), (Attr::Mar, 13.0), (Attr::Cro, 15.0), (Attr::Pac, 13.0), (Attr::Acc, 13.0)],
                12.0,
            ),
            mk_player(
                "dc1",
                "Slow CB 1",
                &["DC"],
                &[
                    (Attr::Tck, 14.0),
                    (Attr::Mar, 14.0),
                    (Attr::Hea, 15.0),
                    (Attr::Jum, 15.0),
                    (Attr::Str, 15.0),
                    (Attr::Pac, 9.0),
                    (Attr::Acc, 9.0),
                    (Attr::Pas, 7.0),
                    (Attr::Fir, 7.0),
                    (Attr::Cmp, 8.0),
                ],
                11.0,
            ),
            mk_player(
                "dc2",
                "Slow CB 2",
                &["DC"],
                &[
                    (Attr::Tck, 14.0),
                    (Attr::Mar, 14.0),
                    (Attr::Hea, 14.0),
                    (Attr::Jum, 15.0),
                    (Attr::Str, 14.0),
                    (Attr::Pac, 9.0),
                    (Attr::Acc, 9.0),
                    (Attr::Pas, 7.0),
                    (Attr::Fir, 7.0),
                    (Attr::Cmp, 8.0),
                ],
                11.0,
            ),
            mk_player(
                "dr1",
                "Right Back",
                &["D_LR:R"],
                &[(Attr::Tck, 13.0), (Attr::Mar, 13.0), (Attr::Cro, 15.0), (Attr::Pac, 13.0), (Attr::Acc, 13.0)],
                12.0,
            ),
            mk_player(
                "dm1",
                "Destroyer DM",
                &["DM", "MC"],
                &[
                    (Attr::Tck, 15.0),
                    (Attr::Pos, 15.0),
                    (Attr::Ant, 15.0),
                    (Attr::Cnt, 15.0),
                    (Attr::Tea, 14.0),
                    (Attr::Pas, 10.0),
                    (Attr::Vis, 9.0),
                ],
                12.0,
            ),
            mk_player(
                "dm2",
                "Playmaker DM",
                &["DM", "MC"],
                &[
                    (Attr::Pas, 16.0),
                    (Attr::Vis, 16.0),
                    (Attr::Dec, 15.0),
                    (Attr::Fir, 15.0),
                    (Attr::Tec, 15.0),
                    (Attr::Cmp, 15.0),
                    (Attr::Tea, 14.0),
                ],
                12.0,
            ),
            mk_player(
                "ml1",
                "Left Wing",
                &["M_LR:L", "AM_LR:L"],
                &[(Attr::Cro, 15.0), (Attr::Dri, 14.0), (Attr::Pac, 14.0), (Attr::Acc, 14.0), (Attr::Vis, 14.0), (Attr::Pas, 13.0)],
                12.0,
            ),
            mk_player(
                "mr1",
                "Right Wing",
                &["M_LR:R", "AM_LR:R"],
                &[(Attr::Cro, 15.0), (Attr::Dri, 14.0), (Attr::Pac, 14.0), (Attr::Acc, 14.0), (Attr::Vis, 14.0), (Attr::Pas, 13.0)],
                12.0,
            ),
            mk_player(
                "st_air",
                "Target Man",
                &["ST"],
                &[
                    (Attr::Jum, 17.0),
                    (Attr::Str, 17.0),
                    (Attr::Hea, 17.0),
                    (Attr::Fin, 14.0),
                    (Attr::Bra, 15.0),
                    (Attr::Agg, 14.0),
                    (Attr::Bal, 15.0),
                    (Attr::Pac, 10.0),
                    (Attr::Acc, 10.0),
                    (Attr::Otb, 12.0),
                ],
                11.0,
            ),
            mk_player(
                "st_run",
                "Pace Runner",
                &["ST"],
                &[
                    (Attr::Pac, 16.0),
                    (Attr::Acc, 16.0),
                    (Attr::Otb, 15.0),
                    (Attr::Fin, 14.0),
                    (Attr::Dri, 14.0),
                    (Attr::Ant, 14.0),
                    (Attr::Jum, 8.0),
                    (Attr::Str, 8.0),
                    (Attr::Hea, 8.0),
                ],
                11.0,
            ),
            mk_player("sub1", "Bench CB", &["DC"], &[(Attr::Pac, 9.0), (Attr::Acc, 9.0)], 9.0),
            mk_player("sub2", "Bench CM", &["MC"], &[], 9.0),
            mk_player("sub3", "Bench ST", &["ST"], &[], 9.0),
        ];

        let cfg = GeneratorConfig {
            expect: Expectation::Mid,
            ..GeneratorConfig::default()
        };
        let res = generate_tactic(&squad, &cfg, Lang::En, |_| {}).expect("generated tactic");
        let main = &res.main;
        let t = &main.tactic;

        // 1. 0 Crit audit findings & 0 Coherence audit warnings
        let crits: Vec<_> = main
            .audit
            .findings
            .iter()
            .filter(|f| f.sev == Severity::Crit)
            .collect();
        assert!(crits.is_empty(), "unexpected Crit findings: {crits:?}");

        let coh_warns: Vec<_> = main
            .audit
            .findings
            .iter()
            .filter(|f| f.cat == AuditCat::Coherence && f.sev <= Severity::Warn)
            .collect();
        assert!(coh_warns.is_empty(), "unexpected Coherence warnings: {coh_warns:?}");

        // 2. 0 pi_violations and PI caps respected
        assert!(pi_violations(t).is_empty(), "PI violations: {:?}", pi_violations(t));
        let total_pis: usize = t.slots.iter().map(|s| s.pis.len()).sum();
        assert!(total_pis <= 6, "too many PIs: {total_pis}");
        assert!(t.slots.iter().all(|s| s.pis.len() <= 2));

        // 3. dline <= 2 (respects slow CBs)
        let dline = ti_val(t, "dline");
        assert!(dline <= 2, "expected dline <= 2 for slow CBs, got {dline}");

        // 4. Non-inverted target-man vs runner assignment (when two STs are used)
        let st_assigned: Vec<_> = t
            .slots
            .iter()
            .filter_map(|s| {
                let a = slot_info(&t.ip_form, &s.ip_code)?;
                (a.group == PosGroup::St).then_some((s.pid.as_deref()?, role_by_id(&s.ip)?))
            })
            .collect();
        if st_assigned.len() >= 2 {
            for (pid, r) in &st_assigned {
                if *pid == "st_run" {
                    assert!(
                        !r.has_tag(RoleTag::Air),
                        "pace runner should not get Air role: {}",
                        r.id
                    );
                }
                if *pid == "st_air" && st_assigned.iter().any(|(_, rr)| rr.has_tag(RoleTag::Run)) {
                    assert!(
                        !r.has_tag(RoleTag::Run) || r.has_tag(RoleTag::Air) || r.has_tag(RoleTag::Drop),
                        "target man got pure runner role {} while paired with pace runner",
                        r.id
                    );
                }
            }
        }

        // 5. Non-redundant central midfield roles
        let dms: Vec<_> = t
            .slots
            .iter()
            .filter_map(|s| {
                let a = slot_info(&t.ip_form, &s.ip_code)?;
                (a.group == PosGroup::Dm).then_some(role_by_id(&s.ip)?)
            })
            .collect();
        let mcs: Vec<_> = t
            .slots
            .iter()
            .filter_map(|s| {
                let a = slot_info(&t.ip_form, &s.ip_code)?;
                (a.group == PosGroup::Mc).then_some(role_by_id(&s.ip)?)
            })
            .collect();
        if dms.len() >= 2 {
            assert!(
                dms.iter().any(|r| r.has_tag(RoleTag::Cr) || r.has_tag(RoleTag::Link) || r.has_tag(RoleTag::Adv)),
                "redundant DM pair without progression: {:?}",
                dms.iter().map(|r| r.id).collect::<Vec<_>>()
            );
        } else if dms.is_empty() && mcs.len() >= 2 {
            assert!(
                mcs.iter().any(|r| r.has_tag(RoleTag::Cr) || r.has_tag(RoleTag::Link) || r.has_tag(RoleTag::Adv)),
                "redundant MC pair without progression: {:?}",
                mcs.iter().map(|r| r.id).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn tactic_change_note_scales_with_changed_familiarity_areas() {
        let current = new_tactic("4-3-3 DM Wide", "4-1-4-1 DM Wide", Lang::En);
        assert_eq!(tactic_change_note(&current, &current, Lang::En), None);

        let flipped_trap = (ti_val(&current, "press_trap") + 1) % 2;
        let warns = |new: &Tactic| {
            tactic_change_note(&current, new, Lang::En)
                .unwrap()
                .contains("~10")
        };

        let mut close = current.clone();
        close.ti.insert("press_trap".into(), flipped_trap);
        assert_eq!(changed_familiarity_areas(&current, &close), 1);
        assert!(!warns(&close));

        let mut deeper_line = current.clone();
        deeper_line
            .ti
            .insert("dline".into(), (ti_val(&current, "dline") + 1) % 5);
        assert_eq!(
            changed_familiarity_areas(&current, &deeper_line),
            0,
            "the defensive line is not part of Line of Engagement training"
        );

        let mut new_shapes = new_tactic("4-2-3-1 DM Wide", "4-4-2", Lang::En);
        new_shapes.ti = current.ti.clone();
        assert_eq!(changed_familiarity_areas(&current, &new_shapes), 2);
        assert!(
            warns(&new_shapes),
            "shapes are the slowest areas to relearn"
        );
    }

    #[test]
    fn filter_generator_squad_excludes_only_players_away_from_club() {
        let mk = |id: &str, club: &str, loan: bool, from: Option<&str>| {
            let mut p = mk_player(id, id, &["MC"], &[], 12.0);
            p.club = Some(club.into());
            p.loan = Some(loan);
            p.loan_from = from.map(str::to_string);
            p
        };
        let squad = vec![
            mk("own1", "My FC", false, None),
            mk("own2", "My FC", false, None),
            mk("own3", "My FC", false, None),
            mk("loan_in", "My FC", true, Some("Parent FC")),
            mk("loan_out", "Other FC", true, Some("My FC")),
            mk("stray", "Third FC", false, None),
        ];

        // Keeps own players AND players loaned IN; excludes loaned-out & foreign-club rows.
        let (kept, excluded) = filter_generator_squad(&squad, Some("My FC"));
        let ids: Vec<&str> = kept.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["own1", "own2", "own3", "loan_in"]);
        assert_eq!(excluded, 2);

        // Short-name mismatch (e.g. FM bridge vs full save name) falls back to majority club:
        // still keeps loaned-in and excludes loaned-out / foreign rows without wiping the squad.
        let (kept, excluded) = filter_generator_squad(&squad, Some("My Short Name"));
        let ids: Vec<&str> = kept.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["own1", "own2", "own3", "loan_in"]);
        assert_eq!(excluded, 2);
    }
}
