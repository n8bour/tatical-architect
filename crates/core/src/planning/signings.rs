//! Signings package: within a transfer budget (and an optional weekly wage budget) the set of
//! signings that raises the user's XI the most for the current tactic.
//!
//! Each signing fills a different XI slot and a player is signed at most once. A player's gain in
//! a slot is his `slot_score` there less the current holder's (positive only), the same figure the
//! Scouting Gain column shows. The solution is exact over the candidate set:
//!
//! 1. Per slot, only entries dominated (no more gain, no less cost, no less wage) by fewer than
//!    `max` others of that slot are kept. A dominated entry in a solution can always be swapped
//!    for one of those `max` dominators that the other picks do not use, so this drops nothing.
//! 2. A slot keeps at most [`SLOT_CAP`] entries, the least dominated first; `capped` reports when
//!    that cut anything, which is the only way the result can fall short of the optimum.
//! 3. Branch and bound over the slots with a multiple-choice-knapsack LP bound finds the best
//!    total gain, then the lowest total cost.

use super::release_clause::{applicable_clause, my_club_nation};
use super::scouting::split_csv_line;
use crate::data::slot_info;
use crate::engine::scoring::{pos_factor, slot_score};
use crate::types::{ClubBudget, PosGroup, ScoutContext, ScoutDb, ScoutPlayer, Side, Tactic};
use rayon::prelude::*;
use std::cmp::Reverse;

/// Entries kept per slot after the dominance cut.
pub const SLOT_CAP: usize = 64;
/// Positional familiarity below which a player is not considered for a slot (as `best_gain`).
const MIN_POS_FACTOR: f32 = 0.85;

/// What the user is willing to spend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SigningsRequest {
    pub budget: i64,
    /// Weekly wage room for all signings together; `None` for no limit.
    pub wage_budget: Option<i64>,
    /// How many signings at most.
    pub max: usize,
}

/// One signing of the package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signing {
    /// Index into `ScoutDb::players`.
    pub index: usize,
    /// Tactic slot (`ip_code`) he fills.
    pub slot: String,
    pub gain: i16,
    pub cost: i64,
    /// `cost` is the release clause rather than his value.
    pub clause: bool,
    pub wage: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SigningsPackage {
    /// Best gain first.
    pub signings: Vec<Signing>,
    /// Candidates left out because their price (or, with a wage budget, wage) is unknown.
    pub skipped: usize,
    /// A slot had more than [`SLOT_CAP`] non-redundant candidates; the rest were not searched.
    pub capped: bool,
}

impl SigningsPackage {
    pub fn total_gain(&self) -> i32 {
        self.signings.iter().map(|s| i32::from(s.gain)).sum()
    }

    pub fn total_cost(&self) -> i64 {
        self.signings.iter().map(|s| s.cost).sum()
    }

    pub fn total_wage(&self) -> i64 {
        self.signings.iter().filter_map(|s| s.wage).sum()
    }
}

/// A candidate for one slot. `wage` counts against the wage budget, so it is 0 without one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    player: usize,
    gain: i16,
    cost: i64,
    wage: i64,
}

/// Fee to sign `p` for the user's club and whether that fee is his release clause: free agents
/// cost nothing, otherwise the cheaper of his value and the clause that applies. `None` when
/// neither is known.
fn price(p: &ScoutPlayer, my_nat: Option<i32>, my_rep: Option<i32>) -> Option<(i64, bool)> {
    if p.club.is_empty() {
        return Some((0, false));
    }
    match (p.value, applicable_clause(p, my_nat, my_rep)) {
        (Some(v), Some(c)) if c < v => Some((c, true)),
        (Some(v), _) => Some((v, false)),
        (None, Some(c)) => Some((c, true)),
        (None, None) => None,
    }
}

/// One slot of the tactic with the score of its current holder.
struct SlotPlan {
    index: usize,
    group: PosGroup,
    side: Side,
    current: u8,
}

fn plan_slots(tactic: &Tactic, ctx: &ScoutContext<'_>) -> Vec<SlotPlan> {
    tactic
        .slots
        .iter()
        .enumerate()
        .filter_map(|(index, s)| {
            let a = slot_info(&tactic.ip_form, &s.ip_code)?;
            let holder = s
                .pid
                .as_deref()
                .and_then(|id| ctx.squad.iter().find(|p| p.id == id));
            Some(SlotPlan {
                index,
                group: a.group,
                side: a.side,
                current: holder.map_or(0, |h| slot_score(h, tactic, s, ctx.fit_mode)),
            })
        })
        .collect()
}

/// Builds the best package from the candidates `matches` (indices into `db.players`), skipping
/// the user's own players. Empty without a tactic or a squad.
pub fn build_signings(
    db: &ScoutDb,
    matches: &[usize],
    ctx: &ScoutContext<'_>,
    req: SigningsRequest,
) -> SigningsPackage {
    let (Some(tactic), false) = (ctx.tactic, ctx.squad.is_empty()) else {
        return SigningsPackage::default();
    };
    let my_nat = ctx.my_club.and_then(|c| my_club_nation(db, c));
    let (priced, skipped) = affordable(db, matches, ctx, req, my_nat);
    let plans = plan_slots(tactic, ctx);
    let by_slot = gains_by_slot(db, &priced, tactic, &plans, ctx);
    let (picks, capped) = best_package(by_slot, req);
    let mut signings: Vec<Signing> = picks
        .into_iter()
        .map(|(k, e)| {
            let p = &db.players[e.player];
            Signing {
                index: e.player,
                slot: tactic.slots[plans[k].index].ip_code.clone(),
                gain: e.gain,
                cost: e.cost,
                clause: price(p, my_nat, ctx.my_rep).is_some_and(|(_, clause)| clause),
                wage: p.wage,
            }
        })
        .collect();
    signings.sort_by_key(|s| Reverse(s.gain));
    SigningsPackage {
        signings,
        skipped,
        capped,
    }
}

/// Candidates that are not the user's own and fit the budgets on their own, as
/// `(player, cost, wage)`, plus how many were skipped for an unknown price or wage.
fn affordable(
    db: &ScoutDb,
    matches: &[usize],
    ctx: &ScoutContext<'_>,
    req: SigningsRequest,
    my_nat: Option<i32>,
) -> (Vec<(usize, i64, i64)>, usize) {
    let mine = ctx.my_club.map(|c| c.trim().to_lowercase());
    let mut skipped = 0;
    let mut priced = Vec::new();
    for &i in matches {
        let p = &db.players[i];
        if mine.as_deref() == Some(p.club_lower.as_str()) {
            continue;
        }
        let wage = match (req.wage_budget, p.wage) {
            (None, _) => 0,
            (Some(_), Some(w)) => w,
            (Some(_), None) => {
                skipped += 1;
                continue;
            }
        };
        match price(p, my_nat, ctx.my_rep) {
            None => skipped += 1,
            Some((cost, _)) if cost <= req.budget && req.wage_budget.is_none_or(|b| wage <= b) => {
                priced.push((i, cost, wage));
            }
            Some(_) => {}
        }
    }
    (priced, skipped)
}

/// Each slot's candidates with a positive gain over its current holder.
fn gains_by_slot(
    db: &ScoutDb,
    priced: &[(usize, i64, i64)],
    tactic: &Tactic,
    plans: &[SlotPlan],
    ctx: &ScoutContext<'_>,
) -> Vec<Vec<Entry>> {
    let scored: Vec<(usize, Entry)> = priced
        .par_iter()
        .flat_map_iter(|&(player, cost, wage)| {
            let p = &db.players[player];
            plans.iter().enumerate().filter_map(move |(k, plan)| {
                if pos_factor(p, plan.group, plan.side) < MIN_POS_FACTOR {
                    return None;
                }
                let slot = &tactic.slots[plan.index];
                let gain =
                    i16::from(slot_score(p, tactic, slot, ctx.fit_mode)) - i16::from(plan.current);
                let entry = Entry {
                    player,
                    gain,
                    cost,
                    wage,
                };
                (gain > 0).then_some((k, entry))
            })
        })
        .collect();
    let mut by_slot = vec![Vec::new(); plans.len()];
    for (k, e) in scored {
        by_slot[k].push(e);
    }
    by_slot
}

/// Best picks (slot position, entry) over the per-slot candidates, and whether [`SLOT_CAP`] cut any.
fn best_package(by_slot: Vec<Vec<Entry>>, req: SigningsRequest) -> (Vec<(usize, Entry)>, bool) {
    let k = req.max.max(1);
    let mut capped = false;
    let mut slots: Vec<Cands> = by_slot
        .into_par_iter()
        .enumerate()
        .map(|(slot, es)| (slot, skyband(es, k)))
        .collect::<Vec<_>>()
        .into_iter()
        .filter(|(_, kept)| !kept.is_empty())
        .map(|(slot, mut kept)| {
            if kept.len() > SLOT_CAP {
                capped = true;
                kept.sort_by_key(|&(dominators, e)| (dominators, Reverse(e.gain), e.cost));
                kept.truncate(SLOT_CAP);
            }
            let mut entries: Vec<Entry> = kept.into_iter().map(|(_, e)| e).collect();
            entries.sort_by_key(|e| (Reverse(e.gain), e.cost, e.wage, e.player));
            Cands::new(slot, entries)
        })
        .collect();
    slots.sort_by_key(|s| Reverse(s.max_gain));
    let mut search = Search::new(&slots, req);
    search.run(k);
    (search.best.picks, capped)
}

/// The entries dominated by fewer than `k` others, each with how many dominate it.
/// Sorted by gain (best first), then cost, so every dominator precedes what it dominates.
fn skyband(mut es: Vec<Entry>, k: usize) -> Vec<(usize, Entry)> {
    es.sort_unstable_by_key(|e| (Reverse(e.gain), e.cost, e.wage, e.player));
    let mut kept: Vec<(usize, Entry)> = Vec::new();
    for e in es {
        let dominators = kept
            .iter()
            .filter(|(_, d)| d.cost <= e.cost && d.wage <= e.wage)
            .take(k)
            .count();
        if dominators < k {
            kept.push((dominators, e));
        }
    }
    kept
}

/// A slot's candidates, best gain first, with the upper hull of (cost, gain) for the LP bound.
struct Cands {
    slot: usize,
    entries: Vec<Entry>,
    max_gain: i32,
    hull: Vec<(f64, f64)>,
}

impl Cands {
    fn new(slot: usize, entries: Vec<Entry>) -> Self {
        let max_gain = entries.iter().map(|e| i32::from(e.gain)).max().unwrap_or(0);
        let hull = upper_hull(&entries);
        Self {
            slot,
            entries,
            max_gain,
            hull,
        }
    }
}

/// Upper convex hull of (cost, gain) over the entries and the empty pick (0, 0).
fn upper_hull(entries: &[Entry]) -> Vec<(f64, f64)> {
    let mut pts: Vec<(i64, i16)> = entries.iter().map(|e| (e.cost, e.gain)).collect();
    pts.sort_unstable_by_key(|&(c, g)| (c, Reverse(g)));
    let mut hull: Vec<(f64, f64)> = vec![(0.0, 0.0)];
    let mut best = 0;
    for (c, g) in pts {
        if g <= best {
            continue;
        }
        best = g;
        let p = (c as f64, f64::from(g));
        while hull.len() >= 2 {
            let (a, b) = (hull[hull.len() - 2], hull[hull.len() - 1]);
            if (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0) >= 0.0 {
                hull.pop();
            } else {
                break;
            }
        }
        hull.push(p);
    }
    hull
}

/// A hull segment of one slot (by position in the searched slot list).
struct Segment {
    slot: usize,
    dcost: f64,
    dgain: f64,
}

#[derive(Default)]
struct Best {
    gain: i32,
    cost: i64,
    picks: Vec<(usize, Entry)>,
}

struct Search<'a> {
    slots: &'a [Cands],
    /// Hull segments of every slot, steepest gain per cost first.
    segments: Vec<Segment>,
    wage_budget: i64,
    budget: i64,
    stack: Vec<(usize, Entry)>,
    best: Best,
}

impl<'a> Search<'a> {
    fn new(slots: &'a [Cands], req: SigningsRequest) -> Self {
        let mut segments: Vec<Segment> = Vec::new();
        for (i, s) in slots.iter().enumerate() {
            for w in s.hull.windows(2) {
                segments.push(Segment {
                    slot: i,
                    dcost: w[1].0 - w[0].0,
                    dgain: w[1].1 - w[0].1,
                });
            }
        }
        let slope = |s: &Segment| {
            if s.dcost > 0.0 {
                s.dgain / s.dcost
            } else {
                f64::INFINITY
            }
        };
        segments.sort_by(|a, b| slope(b).total_cmp(&slope(a)));
        Self {
            slots,
            segments,
            wage_budget: req.wage_budget.unwrap_or(i64::MAX),
            budget: req.budget,
            stack: Vec::new(),
            best: Best::default(),
        }
    }

    fn run(&mut self, max: usize) {
        self.dfs(0, max, self.budget, self.wage_budget, 0, 0);
    }

    /// Upper bound on the extra gain from slots `from..` with `left` picks and `budget`: the
    /// smaller of the LP relaxation of the knapsack and the best `left` per-slot gains.
    fn bound(&self, from: usize, budget: i64, left: usize) -> i32 {
        let mut room = budget as f64;
        let mut lp = 0.0;
        for s in self.segments.iter().filter(|s| s.slot >= from) {
            if s.dcost <= room {
                lp += s.dgain;
                room -= s.dcost;
            } else {
                lp += s.dgain * room / s.dcost;
                break;
            }
        }
        let count: i32 = self.slots[from..]
            .iter()
            .take(left)
            .map(|s| s.max_gain)
            .sum();
        count.min((lp + 1e-6) as i32)
    }

    fn improves(&self, gain: i32, cost: i64) -> bool {
        gain > self.best.gain || (gain == self.best.gain && cost < self.best.cost)
    }

    fn dfs(&mut self, i: usize, left: usize, budget: i64, wage: i64, gain: i32, cost: i64) {
        if self.improves(gain, cost) {
            self.best = Best {
                gain,
                cost,
                picks: self.stack.clone(),
            };
        }
        if left == 0 || i == self.slots.len() {
            return;
        }
        let ceiling = gain + self.bound(i, budget, left);
        if ceiling < self.best.gain || (ceiling == self.best.gain && cost >= self.best.cost) {
            return;
        }
        let slots = self.slots;
        for &e in &slots[i].entries {
            if e.cost > budget
                || e.wage > wage
                || self.stack.iter().any(|(_, x)| x.player == e.player)
            {
                continue;
            }
            self.stack.push((slots[i].slot, e));
            self.dfs(
                i + 1,
                left - 1,
                budget - e.cost,
                wage - e.wage,
                gain + i32::from(e.gain),
                cost + e.cost,
            );
            self.stack.pop();
        }
        self.dfs(i + 1, left, budget, wage, gain, cost);
    }
}

/// Reads the exporter's `club_uid,month,transfer_budget_remaining,wage_budget_weekly,
/// wage_payroll_weekly` CSV (one row: the user's club in its latest month). `None` when the
/// export has no row, e.g. the club cannot be identified or the save keeps no finances for it.
pub fn parse_club_budget(text: &str) -> Option<ClubBudget> {
    let mut lines = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .lines()
        .filter(|l| !l.trim().is_empty());
    let head = split_csv_line(lines.next()?.trim_end_matches('\r'), ',');
    let row = split_csv_line(lines.next()?.trim_end_matches('\r'), ',');
    let cell = |name: &str| {
        let i = head.iter().position(|h| h.trim() == name)?;
        row.get(i).map(|s| s.trim())
    };
    let money = |name: &str| cell(name)?.parse::<i64>().ok();
    Some(ClubBudget {
        month: cell("month")?.to_string(),
        transfer_remaining: money("transfer_budget_remaining").map(|v| v.max(0)),
        wage_budget: money("wage_budget_weekly").filter(|&v| v > 0),
        wage_payroll: money("wage_payroll_weekly"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::TEMPLATES;
    use crate::engine::hungarian::{auto_pick_xi, tactic_from_template};
    use crate::engine::parsers::parse_squad;
    use crate::engine::scoring::FitMode;
    use crate::planning::parse_scout_db;
    use crate::types::{Attr, Lang, Player, ReleaseClauses};
    use std::time::Instant;

    const MINI: &str = "uid,name,ability_current,club_name,club_nation_id,club_reputation,transfer_value,contract_wage\n1,Base,100,Rival FC,2,5000,1000000,1000\n";

    fn base_player() -> ScoutPlayer {
        parse_scout_db(MINI, Lang::En, |_, _| {})
            .unwrap()
            .players
            .remove(0)
    }

    /// A free agent, or one at "Rival FC", defending at `level` (all attributes).
    fn defender(id: usize, level: u8, value: Option<i64>, free: bool) -> ScoutPlayer {
        let mut p = base_player();
        p.id = format!("p{id}");
        p.uid = Some(id.to_string());
        p.attrs = [level; Attr::COUNT];
        p.pos_mask = PosGroup::Dc.bit();
        p.value = value;
        p.wage = Some(1_000);
        if free {
            p.club.clear();
            p.club_lower.clear();
        }
        p
    }

    fn setup() -> (Tactic, Vec<Player>) {
        let squad = parse_squad(
            &std::fs::read_to_string(
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../tests/fixtures/fmsave_players.csv"),
            )
            .unwrap(),
            Lang::En,
        )
        .players;
        let mut t = tactic_from_template(&TEMPLATES[0]);
        auto_pick_xi(&mut t, &squad, FitMode::Pure);
        (t, squad)
    }

    fn run(players: Vec<ScoutPlayer>, req: SigningsRequest) -> SigningsPackage {
        let (t, squad) = setup();
        let db = ScoutDb {
            players,
            ..ScoutDb::default()
        };
        let all: Vec<usize> = (0..db.players.len()).collect();
        let ctx = ScoutContext {
            tactic: Some(&t),
            squad: &squad,
            ..ScoutContext::default()
        };
        build_signings(&db, &all, &ctx, req)
    }

    fn req(budget: i64, max: usize) -> SigningsRequest {
        SigningsRequest {
            budget,
            wage_budget: None,
            max,
        }
    }

    #[test]
    fn one_star_cannot_fill_two_centre_back_slots() {
        let pkg = run(
            vec![
                defender(1, 20, None, true),
                defender(2, 19, None, true),
                defender(3, 18, None, true),
            ],
            req(0, 5),
        );
        let slots: Vec<&str> = pkg.signings.iter().map(|s| s.slot.as_str()).collect();
        let mut players: Vec<usize> = pkg.signings.iter().map(|s| s.index).collect();
        players.sort_unstable();
        players.dedup();
        assert_eq!(players.len(), pkg.signings.len(), "a player is signed once");
        assert!(
            slots.contains(&"DCL") && slots.contains(&"DCR"),
            "{slots:?}"
        );
        assert!(pkg.signings.iter().all(|s| s.cost == 0 && s.gain > 0));
    }

    #[test]
    fn budget_wage_and_count_are_respected() {
        let paid = |id, level| defender(id, level, Some(5_000_000), false);
        let players = vec![paid(1, 20), paid(2, 20), paid(3, 20)];
        assert!(run(players.clone(), req(4_999_999, 3)).signings.is_empty());
        assert_eq!(run(players.clone(), req(10_000_000, 3)).signings.len(), 2);
        assert_eq!(run(players.clone(), req(15_000_000, 1)).signings.len(), 1);
        let wages = SigningsRequest {
            wage_budget: Some(1_500),
            ..req(15_000_000, 3)
        };
        let pkg = run(players, wages);
        assert_eq!(pkg.signings.len(), 1);
        assert!(pkg.total_wage() <= 1_500);
    }

    #[test]
    fn unknown_prices_are_skipped_and_counted() {
        let pkg = run(
            vec![
                defender(1, 20, None, false),
                defender(2, 20, Some(1), false),
            ],
            req(10, 3),
        );
        assert_eq!(pkg.skipped, 1);
        assert_eq!(pkg.signings.len(), 1);
    }

    #[test]
    fn own_players_are_never_signed() {
        let mut mine = defender(1, 20, Some(1), false);
        mine.club_lower = "my fc".into();
        let (t, squad) = setup();
        let db = ScoutDb {
            players: vec![mine],
            ..ScoutDb::default()
        };
        let ctx = ScoutContext {
            tactic: Some(&t),
            squad: &squad,
            my_club: Some("My FC"),
            ..ScoutContext::default()
        };
        assert!(build_signings(&db, &[0], &ctx, req(100, 3))
            .signings
            .is_empty());
    }

    #[test]
    fn price_is_free_clause_or_value() {
        let (nat, rep) = (Some(2), Some(9000));
        let mut p = defender(1, 10, Some(10_000_000), false);
        p.club_nat = Some(2);
        assert_eq!(price(&p, nat, rep), Some((10_000_000, false)));
        p.release = Some(Box::new(ReleaseClauses {
            general: Some(7_000_000),
            ..ReleaseClauses::default()
        }));
        assert_eq!(price(&p, nat, rep), Some((7_000_000, true)));
        p.release = Some(Box::new(ReleaseClauses {
            general: Some(12_000_000),
            ..ReleaseClauses::default()
        }));
        assert_eq!(price(&p, nat, rep), Some((10_000_000, false)));
        p.value = None;
        assert_eq!(price(&p, nat, rep), Some((12_000_000, true)));
        p.release = None;
        assert_eq!(price(&p, nat, rep), None);
        p.club.clear();
        assert_eq!(price(&p, nat, rep), Some((0, false)));
    }

    fn entry(player: usize, gain: i16, cost: i64) -> Entry {
        Entry {
            player,
            gain,
            cost,
            wage: 0,
        }
    }

    fn pack(by_slot: Vec<Vec<Entry>>, budget: i64, max: usize) -> (i32, i64) {
        let r = SigningsRequest {
            budget,
            wage_budget: None,
            max,
        };
        let (picks, _) = best_package(by_slot, r);
        (
            picks.iter().map(|(_, e)| i32::from(e.gain)).sum(),
            picks.iter().map(|(_, e)| e.cost).sum(),
        )
    }

    #[test]
    fn beats_the_greedy_pick() {
        // The single best gain (10 for 10) leaves nothing for the two 6-gain bargains (12 for 10).
        let slots = vec![
            vec![entry(1, 10, 10)],
            vec![entry(2, 6, 5)],
            vec![entry(3, 6, 5)],
        ];
        assert_eq!(pack(slots, 10, 3), (12, 10));
    }

    #[test]
    fn a_shared_player_is_used_once() {
        let slots = vec![
            vec![entry(1, 10, 1), entry(2, 7, 1)],
            vec![entry(1, 9, 1), entry(3, 2, 1)],
        ];
        // p1 in both slots would score 19; signed once, the best is p2 in A and p1 in B.
        assert_eq!(pack(slots, 10, 2), (16, 2));
    }

    #[test]
    fn matches_brute_force_on_random_instances() {
        let mut seed = 12345u64;
        let mut next = |n: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for _ in 0..300 {
            let slots: Vec<Vec<Entry>> = (0..4)
                .map(|_| {
                    (0..6)
                        .map(|_| entry(next(8) as usize, 1 + next(9) as i16, next(12) as i64))
                        .collect()
                })
                .collect();
            let slots: Vec<Vec<Entry>> = slots
                .into_iter()
                .map(|mut es| {
                    es.sort_by_key(|e| e.player);
                    es.dedup_by_key(|e| e.player);
                    es
                })
                .collect();
            let (budget, max) = (next(30) as i64, 1 + next(3) as usize);
            assert_eq!(
                pack(slots.clone(), budget, max),
                brute(&slots, budget, max),
                "{slots:?} {budget} {max}"
            );
        }
    }

    /// Best (gain, then lowest cost) by trying every choice of entry or nothing per slot.
    fn brute(slots: &[Vec<Entry>], budget: i64, max: usize) -> (i32, i64) {
        fn go(slots: &[Vec<Entry>], used: &mut Vec<usize>, budget: i64, left: usize) -> (i32, i64) {
            let Some((first, rest)) = slots.split_first() else {
                return (0, 0);
            };
            let mut best = go(rest, used, budget, left);
            if left > 0 {
                for e in first {
                    if e.cost > budget || used.contains(&e.player) {
                        continue;
                    }
                    used.push(e.player);
                    let (g, c) = go(rest, used, budget - e.cost, left - 1);
                    used.pop();
                    let cand = (g + i32::from(e.gain), c + e.cost);
                    if cand.0 > best.0 || (cand.0 == best.0 && cand.1 < best.1) {
                        best = cand;
                    }
                }
            }
            best
        }
        go(slots, &mut Vec::new(), budget, max)
    }

    #[test]
    fn a_hundred_thousand_candidates_take_a_fraction_of_a_second() {
        let groups = [
            PosGroup::Dc,
            PosGroup::Mc,
            PosGroup::St,
            PosGroup::Gk,
            PosGroup::DLr,
            PosGroup::AmLr,
            PosGroup::Dm,
        ];
        let mut seed = 7u64;
        let mut next = |n: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let base = base_player();
        let players: Vec<ScoutPlayer> = (0..100_000)
            .map(|i| {
                let mut p = base.clone();
                p.attrs = [(6 + next(15)) as u8; Attr::COUNT];
                p.pos_mask = groups[next(groups.len() as u64) as usize].bit();
                p.value = Some(next(40) as i64 * 1_000_000);
                p.wage = Some(next(200) as i64 * 1_000);
                p.id = i.to_string();
                p
            })
            .collect();
        let (t, squad) = setup();
        let db = ScoutDb {
            players,
            ..ScoutDb::default()
        };
        let all: Vec<usize> = (0..db.players.len()).collect();
        let ctx = ScoutContext {
            tactic: Some(&t),
            squad: &squad,
            ..ScoutContext::default()
        };
        for (budget, wage_budget) in [
            (60_000_000, Some(300_000)),
            (1_000_000_000, None),
            (8_000_000, Some(40_000)),
        ] {
            let t0 = Instant::now();
            let pkg = build_signings(
                &db,
                &all,
                &ctx,
                SigningsRequest {
                    budget,
                    wage_budget,
                    max: 5,
                },
            );
            let ms = t0.elapsed().as_millis();
            assert!(!pkg.signings.is_empty());
            assert!(
                pkg.total_cost() <= budget && wage_budget.is_none_or(|w| pkg.total_wage() <= w)
            );
            // Guards against a search blowup, not micro-timing: CI's shared runner with
            // unoptimised deps took 390 ms while the rest of the suite ran (under 200 ms locally).
            assert!(ms < 1_000, "100k signings package took {ms} ms");
        }
    }

    #[test]
    fn club_budget_reads_the_latest_month_row() {
        let csv = "club_uid,month,transfer_budget_remaining,wage_budget_weekly,wage_payroll_weekly\n7,2027-01-01,12500000,400000,350000\n";
        let b = parse_club_budget(csv).unwrap();
        assert_eq!(b.month, "2027-01-01");
        assert_eq!(b.transfer_remaining, Some(12_500_000));
        assert_eq!(b.wage_headroom(), Some(50_000));
        let overspent = "club_uid,month,transfer_budget_remaining,wage_budget_weekly,wage_payroll_weekly\n7,2027-01-01,-300,0,100\n";
        let b = parse_club_budget(overspent).unwrap();
        assert_eq!(
            (b.transfer_remaining, b.wage_budget, b.wage_headroom()),
            (Some(0), None, None)
        );
        assert!(parse_club_budget(
            "club_uid,month,transfer_budget_remaining,wage_budget_weekly,wage_payroll_weekly\n"
        )
        .is_none());
        assert!(parse_club_budget("").is_none());
    }
}
