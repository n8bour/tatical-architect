//! Set-piece routine recommendations: ranks the curated routine catalogue
//! (`data::setpiece_routines`) against a pool of players.
//!
//! The web build only ships the routines as a prose guide, so the ranking is ours:
//!
//! * Each [`KeyRole`] is filled greedily, in catalogue order (the first role is the routine's
//!   key one). A role takes the not-yet-used pool players with the highest mean of its
//!   `target_attrs`, one per slot; a player is never used twice within one routine. Ties go to
//!   the lowest pool index. Keeper roles draw from goalkeepers, outfield roles from the rest.
//! * Every [`Threshold`] is checked on the players assigned to its role. An unfilled slot fails
//!   every threshold of its role. Missing attributes count as 0.
//! * `score` (0–100) = 50 % assigned-player fit (mean target attribute out of 20) +
//!   50 % threshold credit (each check scores `min(value / min, 1)`).
//!
//! Pure and deterministic: no I/O, no RNG, stable sort.

use crate::data::setpiece_routines::{
    KeyRole, RolePool, SetPieceCategory, SetPieceRoutine, Threshold, SET_PIECE_ROUTINES,
};
use crate::engine::scoring::avg_attr;
use crate::types::{AttrLookup, PosGroup, Player, Tactic};

/// Players chosen for one key role (indices into the evaluated pool).
#[derive(Debug, Clone, PartialEq)]
pub struct RoleAssignment {
    /// Index into the routine's `roles`.
    pub role: usize,
    /// Pool indices, best first; shorter than the role's `slots` when the pool runs out.
    pub players: Vec<usize>,
    /// Mean target attribute (1–20) over the role's slots; empty slots count as 0.
    pub fit: f32,
}

/// A threshold that the assigned players do not satisfy.
#[derive(Debug, Clone, PartialEq)]
pub struct UnmetThreshold {
    pub threshold: Threshold,
    /// Weakest assigned player on the attribute; `None` when a slot of the role is unfilled.
    pub player: Option<usize>,
    /// That player's value (0 when `player` is `None`).
    pub value: f32,
}

/// One routine evaluated against a pool.
#[derive(Debug, Clone)]
pub struct RoutineEval {
    pub routine: &'static SetPieceRoutine,
    /// 0–100, higher is a better fit for the pool.
    pub score: f32,
    /// One entry per key role, in the routine's role order.
    pub assignments: Vec<RoleAssignment>,
    pub unmet: Vec<UnmetThreshold>,
}

fn eligible(p: &Player, pool: RolePool) -> bool {
    match pool {
        RolePool::Keeper => p.has_pos_group(PosGroup::Gk),
        RolePool::Outfield => !p.is_only_gk(),
    }
}

fn role_fit(p: &Player, role: &KeyRole) -> f32 {
    avg_attr(&[p], role.target_attrs).unwrap_or(0.0)
}

fn attr_value(p: &Player, th: &Threshold) -> f32 {
    p.attr(th.attr).unwrap_or(0.0)
}

/// Evaluate one routine against `pool`.
pub fn evaluate_routine(routine: &'static SetPieceRoutine, pool: &[&Player]) -> RoutineEval {
    let mut used = vec![false; pool.len()];
    let mut assignments = Vec::with_capacity(routine.roles.len());
    let mut fit_sum = 0.0_f32;
    let mut slot_total = 0.0_f32;

    for (ri, role) in routine.roles.iter().enumerate() {
        let slots = role.slots as usize;
        let mut players = Vec::with_capacity(slots);
        let mut role_sum = 0.0_f32;
        for _ in 0..slots {
            let mut best: Option<(usize, f32)> = None;
            for (i, p) in pool.iter().enumerate() {
                if used[i] || !eligible(p, role.pool) {
                    continue;
                }
                let f = role_fit(p, role);
                if best.is_none_or(|(_, bf)| f > bf) {
                    best = Some((i, f));
                }
            }
            let Some((i, f)) = best else { break };
            used[i] = true;
            players.push(i);
            role_sum += f.min(20.0);
        }
        fit_sum += role_sum;
        slot_total += slots as f32;
        assignments.push(RoleAssignment {
            role: ri,
            players,
            fit: if slots > 0 { role_sum / slots as f32 } else { 0.0 },
        });
    }

    let mut unmet = Vec::new();
    let mut credit_sum = 0.0_f32;
    for th in routine.thresholds {
        let (Some(role), Some(a)) = (routine.roles.get(th.role), assignments.get(th.role)) else {
            continue;
        };
        let slots = role.slots as f32;
        let min = f32::from(th.min).max(1.0);
        let mut credit = 0.0_f32;
        let mut worst: Option<(usize, f32)> = None;
        for &i in &a.players {
            let v = attr_value(pool[i], th);
            credit += (v / min).min(1.0);
            if worst.is_none_or(|(_, wv)| v < wv) {
                worst = Some((i, v));
            }
        }
        credit_sum += credit / slots;
        if a.players.len() < role.slots as usize {
            unmet.push(UnmetThreshold { threshold: *th, player: None, value: 0.0 });
        } else if let Some((i, v)) = worst.filter(|&(_, v)| v < f32::from(th.min)) {
            unmet.push(UnmetThreshold { threshold: *th, player: Some(i), value: v });
        }
    }

    let fit_part = if slot_total > 0.0 { fit_sum / slot_total / 20.0 } else { 0.0 };
    let thr_part = if routine.thresholds.is_empty() {
        1.0
    } else {
        credit_sum / routine.thresholds.len() as f32
    };

    RoutineEval {
        routine,
        score: 100.0 * (0.5 * fit_part + 0.5 * thr_part),
        assignments,
        unmet,
    }
}

/// Every routine evaluated and sorted best first (ties keep catalogue order).
pub fn rank_routines(pool: &[&Player]) -> Vec<RoutineEval> {
    let mut v: Vec<RoutineEval> =
        SET_PIECE_ROUTINES.iter().map(|r| evaluate_routine(r, pool)).collect();
    v.sort_by(|a, b| b.score.total_cmp(&a.score));
    v
}

/// [`rank_routines`] restricted to one category.
pub fn rank_routines_in(category: SetPieceCategory, pool: &[&Player]) -> Vec<RoutineEval> {
    let mut v: Vec<RoutineEval> = SET_PIECE_ROUTINES
        .iter()
        .filter(|r| r.category == category)
        .map(|r| evaluate_routine(r, pool))
        .collect();
    v.sort_by(|a, b| b.score.total_cmp(&a.score));
    v
}

/// The players the routines are evaluated on: the tactic's XI (slot order), or the whole
/// squad when fewer than 9 slots resolve to a squad player.
pub fn routine_pool<'a>(t: &Tactic, players: &'a [Player]) -> Vec<&'a Player> {
    let xi: Vec<&Player> = t
        .slots
        .iter()
        .filter_map(|s| {
            let id = s.pid.as_deref()?;
            players.iter().find(|p| p.id == id)
        })
        .collect();
    if xi.len() >= 9 {
        xi
    } else {
        players.iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::setpiece_routines::routine_by_id;
    use crate::types::Attr;

    fn player(id: usize, pos: &str, attrs: &[(Attr, f32)]) -> Player {
        Player {
            id: format!("p{id}"),
            name: format!("Player {id}"),
            pos: vec![pos.to_string()],
            a: attrs.iter().copied().collect(),
            ..Player::default()
        }
    }

    fn aerial_squad() -> Vec<Player> {
        let aerial = [(Attr::Jum, 18.0), (Attr::Hea, 18.0), (Attr::Bra, 17.0), (Attr::Ant, 15.0), (Attr::Str, 17.0)];
        let taker = [(Attr::Cor, 16.0), (Attr::Cro, 16.0), (Attr::Tec, 14.0), (Attr::Dec, 14.0)];
        let filler = [(Attr::Jum, 8.0), (Attr::Hea, 8.0), (Attr::Pas, 8.0), (Attr::Fir, 8.0)];
        let mut v = vec![player(0, "GK", &[(Attr::Aer, 14.0), (Attr::Han, 13.0), (Attr::Cmd, 14.0)])];
        v.extend((1..=3).map(|i| player(i, "DC", &aerial)));
        v.push(player(4, "MC", &taker));
        v.extend((5..=10).map(|i| player(i, "MC", &filler)));
        v
    }

    #[test]
    fn aerial_squad_prefers_aerial_corner_over_short() {
        let squad = aerial_squad();
        let pool: Vec<&Player> = squad.iter().collect();
        let near = evaluate_routine(routine_by_id("near-post-inswinger").unwrap(), &pool);
        let short = evaluate_routine(routine_by_id("short-corner-overload").unwrap(), &pool);
        assert!(near.score > short.score, "{} vs {}", near.score, short.score);

        let ranked = rank_routines_in(SetPieceCategory::AttackingCorners, &pool);
        assert_eq!(ranked[0].routine.id, "near-post-inswinger");
        assert_eq!(ranked.last().unwrap().routine.id, "short-corner-overload");
        // The aerial target is one of the aerial CBs, the taker is the corner specialist.
        assert!((1..=3).contains(&near.assignments[0].players[0]));
        assert_eq!(near.assignments[1].players, vec![4]);
    }

    #[test]
    fn no_player_is_used_twice_within_a_routine() {
        let squad = aerial_squad();
        let pool: Vec<&Player> = squad.iter().collect();
        for e in rank_routines(&pool) {
            let mut seen: Vec<usize> = e.assignments.iter().flat_map(|a| a.players.iter().copied()).collect();
            let n = seen.len();
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len(), n, "{} reuses a player", e.routine.id);
        }
        // A tiny pool runs dry instead of reusing players.
        let small: Vec<&Player> = squad.iter().skip(1).take(4).collect();
        let e = evaluate_routine(routine_by_id("hybrid-zonal-man").unwrap(), &small);
        let used: usize = e.assignments.iter().map(|a| a.players.len()).sum();
        assert_eq!(used, 4);
    }

    #[test]
    fn keeper_roles_draw_from_goalkeepers_only() {
        let squad = aerial_squad();
        let pool: Vec<&Player> = squad.iter().collect();
        let e = evaluate_routine(routine_by_id("counter-launch-two-outlets").unwrap(), &pool);
        assert_eq!(e.assignments[1].players, vec![0]);
        assert!(!e.assignments[0].players.contains(&0));
        let no_gk: Vec<&Player> = squad.iter().skip(1).collect();
        let e = evaluate_routine(routine_by_id("counter-launch-two-outlets").unwrap(), &no_gk);
        assert!(e.assignments[1].players.is_empty());
        assert!(e.unmet.iter().any(|u| u.threshold.role == 1 && u.player.is_none()));
    }

    #[test]
    fn unmet_thresholds_are_reported() {
        let weak = vec![
            player(1, "DC", &[(Attr::Jum, 10.0), (Attr::Hea, 14.0)]),
            player(2, "MC", &[(Attr::Cor, 9.0)]),
            player(3, "MC", &[(Attr::Pac, 9.0)]),
        ];
        let pool: Vec<&Player> = weak.iter().collect();
        let e = evaluate_routine(routine_by_id("near-post-inswinger").unwrap(), &pool);
        let jum = e.unmet.iter().find(|u| u.threshold.attr == Attr::Jum).expect("Jum 15 unmet");
        assert_eq!(jum.threshold.min, 15);
        assert_eq!(jum.player, Some(0));
        assert_eq!(jum.value, 10.0);
        assert!(e.unmet.iter().any(|u| u.threshold.attr == Attr::Cor));
        // Heading 14 >= 13 is satisfied.
        assert!(!e.unmet.iter().any(|u| u.threshold.attr == Attr::Hea));

        // A squad that satisfies everything reports nothing for that routine.
        let good = aerial_squad();
        let pool: Vec<&Player> = good.iter().collect();
        let e = evaluate_routine(routine_by_id("long-throw-box-overload").unwrap(), &pool);
        assert!(e.unmet.iter().any(|u| u.threshold.attr == Attr::Lth));
        assert!(e.score >= 0.0 && e.score <= 100.0);
    }

    #[test]
    fn ranking_is_deterministic_and_sorted() {
        let squad = aerial_squad();
        let pool: Vec<&Player> = squad.iter().collect();
        let a = rank_routines(&pool);
        let b = rank_routines(&pool);
        assert_eq!(a.len(), SET_PIECE_ROUTINES.len());
        assert!(a.windows(2).all(|w| w[0].score >= w[1].score));
        assert_eq!(
            a.iter().map(|e| e.routine.id).collect::<Vec<_>>(),
            b.iter().map(|e| e.routine.id).collect::<Vec<_>>()
        );
    }
}
