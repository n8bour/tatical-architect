//! Memoized player × role scorer, role candidates, bonuses, and team-plan penalties.

use crate::data::roles::{role_index, ROLES};
use crate::data::tested::{is_tested_shape, tested_ip_roles};
use crate::data::{default_role, role_by_id, roles_for, slot_info};
use crate::engine::audit::shape_gap;
use crate::engine::scoring::{foot_factor, role_score, slot_pos_factor, FitMode};
use crate::planning::instructions::avg_of_player;
use crate::planning::tested_xi::PointTable;
use crate::types::{
    Attr, AttrLookup, AuditCat, AuditReport, LeagueContext, Phase, PlanStyle, Player, PosGroup,
    RelativeStrength, Role, RoleTag, Severity, SlotMeta, SynergyLink, SynergyLinkType,
    SynergyReport, Tactic,
};
use std::collections::HashMap;

/// In-possession roles the generator may give a slot. No-Nonsense roles are left out: the best
/// tested FM27 tactics (metaFM, 27.2.1) avoid them.
pub(super) fn ip_candidates(slot: &SlotMeta) -> Vec<&'static Role> {
    let mut roles = roles_for(slot.group, Phase::Ip, Some(&slot.code), slot.wide_cb);
    roles.retain(|r| !matches!(r.id, "nncb" | "nngk"));
    roles
}

/// Out-of-possession role for a position. Default/HighBlock/ShiftingBlock defend with Sweeper
/// Keeper and each outfield position's plain role. `ControlledPossession` specializes DM(s) to
/// `sdm` (solo anchor) or `pdm` (double pivot) so they stay at the edge of the box instead of
/// dropping inside it (Maddux @GRMFM).
pub(in crate::planning) const fn oop_role(group: PosGroup) -> &'static str {
    match group {
        PosGroup::Gk => "swk",
        _ => default_role(group, Phase::Oop),
    }
}

pub(in crate::planning) const fn oop_role_for_style(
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

pub(super) fn role_bonus(role: &Role, group: PosGroup) -> f64 {
    if tested_ip_roles(group).contains(&role.id) {
        TESTED_ROLE_BONUS
    } else {
        0.0
    }
}

pub(super) fn shape_bonus(ip_form: &str, oop_form: &str) -> f64 {
    if is_tested_shape(ip_form, oop_form) {
        TESTED_SHAPE_BONUS
    } else {
        0.0
    }
}

/// One evaluation of a candidate tactic by the generator objective.
pub(super) struct Eval {
    /// Optimised value: weighted fit (+ soft role nudge), synergy and balance, minus `pen`.
    pub(super) v: f64,
    pub(super) fit_avg: f64,
    pub(super) bal: f64,
    pub(super) syn: f64,
    pub(super) pen: f64,
}

/// Memoized player × role scorer for fast inner-loop coordinate descent.
pub(super) struct Scorer<'a> {
    players: &'a [Player],
    fit_mode: FitMode,
    foot: bool,
    cache: Vec<f64>,
    /// Match-engine mode judges positions by the player's real ratings.
    pub(super) points: Option<PointTable>,
}

impl<'a> Scorer<'a> {
    pub(super) fn new(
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

    /// Familiarity multiplier for a slot. With real ratings, a season point lost takes 10%.
    pub(super) fn position_factor(&self, pi: usize, a: &SlotMeta, b: &SlotMeta) -> f64 {
        match &self.points {
            Some(t) => (1.0 - t.loss(pi, a, b) as f64 * 0.1).max(0.1),
            None => {
                let sides = ((a.group, a.side), (b.group, b.side));
                slot_pos_factor(&self.players[pi], sides.0, sides.1) as f64
            }
        }
    }

    /// Preferred-foot multiplier, or 1.0 when the foot check is switched off.
    pub(super) fn ff(&self, pi: usize, a: &SlotMeta, ri: &Role) -> f64 {
        if self.foot {
            foot_factor(&self.players[pi], a, ri) as f64
        } else {
            1.0
        }
    }

    pub(super) fn rs(&mut self, pi: usize, role: &'static Role, group: PosGroup) -> f64 {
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

    pub(super) fn fit(
        &mut self,
        pi: usize,
        a: &SlotMeta,
        b: &SlotMeta,
        ri: &'static Role,
        ro: &'static Role,
    ) -> f64 {
        let base = self.rs(pi, ri, a.group) * 0.55 + self.rs(pi, ro, b.group) * 0.45;
        base * self.position_factor(pi, a, b) * self.ff(pi, a, ri)
    }
}

/// Team-plan penalty in fit points (0 = no issue), judged on the XI as a unit rather than slot by slot:
/// box presence, creation, audit findings, redundant central-midfield roles, inverted front pairs,
/// and poor-fit slots (hard floor below 50, gentle ramp below 55).
pub(super) fn team_penalty(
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
pub(super) fn xi_cb_pace(t: &Tactic, players: &[Player]) -> Option<f32> {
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
