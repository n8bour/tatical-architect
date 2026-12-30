//! Tactic generator: evaluates all valid IP×OOP formation pairs, runs 2-pass
//! coordinate descent alternating Hungarian XI assignment with greedy per-slot
//! IP role search (cohesion-first 36% fit / 34% synergy / 30% audit balance),
//! defends with each position's plain role, favours tested roles and shapes (`data::tested`),
//! and adds instructions (`instructions`), depth chart and weak-spot report.

mod pool;
mod scorer;
mod style;

#[cfg(test)]
mod tests;

pub use pool::{filter_generator_pool, filter_generator_squad, FilteredSquad};
pub(super) use scorer::{oop_role, oop_role_for_style};
pub(super) use style::build_plan_summary;

use crate::data::tested::{is_tested_shape, TESTED_SHAPES};
use crate::data::{l, role_by_id, slot_info, ti_val, valid_role, FORMATIONS, TRAINING_AREAS};
use crate::engine::audit::{audit_tactic_with_league, shape_gap};
use crate::engine::hungarian::{hungarian, match_formations, new_tactic};
use crate::engine::scoring::{slot_score, FitMode};
use crate::engine::synergy::synergy_report;
use crate::planning::instructions::{assign_pis, generate_tis_with_league};
use crate::planning::tested_xi::rank_with_tested;
use crate::types::{
    Attr, AttrLookup, BenchCandidate, DepthSlot, GenProgress, GeneratedCandidate, GeneratorConfig,
    GeneratorResult, Lang, Phase, PlanStyle, Player, PosGroup, SlotMeta, Tactic, WeakSpot,
};
use scorer::{ip_candidates, role_bonus, shape_bonus, team_penalty, xi_cb_pace, Eval, Scorer};
use std::collections::{BTreeMap, HashMap, HashSet};
use style::apply_style;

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
        .map(|&(ip, oop)| FormationPair {
            ip,
            oop,
            cost: pair_cost(ip, oop),
        })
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

/// Maximum fit drop allowed when `improve()` swaps a bench player into a starting slot.
const BENCH_SWAP_MAX_FIT_DROP: f64 = 3.5;
/// Maximum combined fit drop allowed when `improve()` swaps two starters between slots.
const PAIR_SWAP_MAX_FIT_DROP: f64 = 4.0;
/// Maximum positional-factor drop allowed by `improve()` swaps (prevents forcing out-of-position picks).
const SWAP_MAX_PF_DROP: f64 = 0.05;

/// Generate an optimal tactic + up to 3 distinct-formation alternatives for `players`.
pub fn generate_tactic(
    raw_players: &[Player],
    cfg: &GeneratorConfig,
    lang: Lang,
    mut on_progress: impl FnMut(GenProgress),
) -> Option<GeneratorResult> {
    let excluded_set: HashSet<&str> = cfg.exclude.iter().map(String::as_str).collect();
    let owned_players: Vec<Player>;
    let players: &[Player] = if excluded_set.is_empty() {
        raw_players
    } else {
        owned_players = raw_players
            .iter()
            .filter(|p| !excluded_set.contains(p.id.as_str()))
            .cloned()
            .collect();
        &owned_players
    };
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
    // Match-engine mode offers the tested shapes only as the complete tactics they were tested in.
    let whole_tested = cfg.fit_mode == FitMode::Me && cfg.style == PlanStyle::Auto;
    let bonus = |p: &Player| -> f64 {
        if youth.contains(p.id.as_str()) {
            6.0
        } else {
            0.0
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
        None => formation_pairs(4)
            .into_iter()
            .filter(|p| !(whole_tested && is_tested_shape(p.ip, p.oop)))
            .collect(),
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
                let bi = ip_roles
                    .iter()
                    .map(|r| scorer.rs(pi, r, a.group) * scorer.ff(pi, a, r))
                    .fold(0.0f64, f64::max);
                let bo = op_role.map_or(0.0, |r| scorer.rs(pi, r, b.group));
                let pf = scorer.position_factor(pi, a, b);
                let bp = (bi * 0.55 + bo * 0.45) * pf;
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
        let qscore = if wsum > 0.0 { sum / wsum } else { 0.0 };
        quick.push((pr, qscore));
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
                cost[si][pi] = -(scorer.fit(pi, &a, &b, ri, ro) + bonus(p)) * weight(p) - must_pen;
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
            role_sum += role_bonus(ri, a.group) * w;
            wsum += w;
        }
        let fit_avg = if wsum > 0.0 { sum / wsum } else { 0.0 };
        let au = audit_tactic_with_league(t, players, cfg.fit_mode, league, lang);
        let bal = au.overall as f64;
        let sr = synergy_report(t, players, lang);
        let pen = team_penalty(t, players, &sr, &au, &slot_fits, league);
        let syn = if w_syn > 0.0 { sr.score as f64 } else { 0.0 };
        let role_avg = if wsum > 0.0 { role_sum / wsum } else { 0.0 };
        let v = (fit_avg + role_avg) * w_fit + syn * w_syn + bal * w_bal - pen;
        Eval {
            v,
            fit_avg,
            bal,
            syn,
            pen,
        }
    };

    // Team-level local search: try the best bench candidates in each non-must slot (ranked by
    // best fit across the candidate IP roles, optimizing the IP role), then swap XI pairs
    // (including role swaps for matching IP position groups). Fit guards prevent benching a
    // clearly stronger starter or forcing out-of-position picks just to game synergy.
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
            let cur_pi = id_to_idx.get(cur.as_str()).copied();
            let cur_ri = role_by_id(&t.slots[si].ip);
            let cur_ro = role_by_id(&t.slots[si].oop);
            let (cur_fit, cur_pf) = match (cur_pi, cur_ri, cur_ro) {
                (Some(cpi), Some(cri), Some(cro)) => (
                    scorer.fit(cpi, &a, &b, cri, cro),
                    scorer.position_factor(cpi, &a, &b),
                ),
                _ => (0.0, 0.0),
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
                    .map(|pi| {
                        let bi = ip_roles
                            .iter()
                            .map(|r| scorer.rs(pi, r, a.group) * scorer.ff(pi, &a, r))
                            .fold(0.0f64, f64::max);
                        let bo = op_role.map_or(0.0, |r| scorer.rs(pi, r, b.group));
                        let pf = scorer.position_factor(pi, &a, &b);
                        ((bi * 0.55 + bo * 0.45) * pf, pi)
                    })
                    .collect();
                c.sort_by(|x, y| y.0.total_cmp(&x.0));
                c.into_iter().take(6).map(|(_, pi)| pi).collect()
            };
            for pi in cands {
                let cand_pf = scorer.position_factor(pi, &a, &b);
                let prev_pid = t.slots[si].pid.clone();
                let prev_ip = t.slots[si].ip.clone();
                t.slots[si].pid = Some(players[pi].id.clone());

                let mut best_ip = prev_ip.clone();
                let mut best_ip_v = f64::NEG_INFINITY;
                for r in &ip_roles {
                    if let Some(ro) = cur_ro {
                        let cand_fit = scorer.fit(pi, &a, &b, r, ro);
                        if cand_fit + BENCH_SWAP_MAX_FIT_DROP < cur_fit {
                            continue;
                        }
                        if cand_fit <= cur_fit + 1e-9 && cand_pf + SWAP_MAX_PF_DROP < cur_pf {
                            continue;
                        }
                    } else if cand_pf + SWAP_MAX_PF_DROP < cur_pf {
                        continue;
                    }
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
                let (Some(ai), Some(bi), Some(aj), Some(bj)) = (
                    slot_info(&t.ip_form, &t.slots[si].ip_code),
                    slot_info(&t.oop_form, &t.slots[si].oop_code),
                    slot_info(&t.ip_form, &t.slots[sj].ip_code),
                    slot_info(&t.oop_form, &t.slots[sj].oop_code),
                ) else {
                    continue;
                };
                // Never swap a goalkeeper slot with an outfield slot.
                if (ai.group == PosGroup::Gk) != (aj.group == PosGroup::Gk) {
                    continue;
                }
                let (Some(pid_i), Some(pid_j)) =
                    (t.slots[si].pid.as_deref(), t.slots[sj].pid.as_deref())
                else {
                    continue;
                };
                let (Some(&pi), Some(&pj)) = (id_to_idx.get(pid_i), id_to_idx.get(pid_j)) else {
                    continue;
                };
                let (Some(ri), Some(roi), Some(rj), Some(roj)) = (
                    role_by_id(&t.slots[si].ip),
                    role_by_id(&t.slots[si].oop),
                    role_by_id(&t.slots[sj].ip),
                    role_by_id(&t.slots[sj].oop),
                ) else {
                    continue;
                };

                let cur_pfi = scorer.position_factor(pi, &ai, &bi);
                let cur_pfj = scorer.position_factor(pj, &aj, &bj);
                let new_pfi = scorer.position_factor(pj, &ai, &bi);
                let new_pfj = scorer.position_factor(pi, &aj, &bj);
                let cur_pair_fit =
                    scorer.fit(pi, &ai, &bi, ri, roi) + scorer.fit(pj, &aj, &bj, rj, roj);
                let pf_ok = |pair_fit: f64| {
                    pair_fit > cur_pair_fit + 1e-9
                        || (new_pfi + SWAP_MAX_PF_DROP >= cur_pfi
                            && new_pfj + SWAP_MAX_PF_DROP >= cur_pfj)
                };

                let new_pair_fit_pid =
                    scorer.fit(pj, &ai, &bi, ri, roi) + scorer.fit(pi, &aj, &bj, rj, roj);
                let pid_swap_ok =
                    new_pair_fit_pid + PAIR_SWAP_MAX_FIT_DROP >= cur_pair_fit && pf_ok(new_pair_fit_pid);

                let can_swap_roles = ai.group == aj.group
                    && valid_role(&t.slots[sj].ip, ai.group, Phase::Ip, Some(&ai.code), ai.wide_cb)
                    && valid_role(&t.slots[si].ip, aj.group, Phase::Ip, Some(&aj.code), aj.wide_cb);
                let new_pair_fit_both = if can_swap_roles {
                    scorer.fit(pj, &ai, &bi, rj, roi) + scorer.fit(pi, &aj, &bj, ri, roj)
                } else {
                    f64::NEG_INFINITY
                };
                let both_swap_ok = can_swap_roles
                    && new_pair_fit_both + PAIR_SWAP_MAX_FIT_DROP >= cur_pair_fit
                    && pf_ok(new_pair_fit_both);

                if !pid_swap_ok && !both_swap_ok {
                    continue;
                }

                let (lo, hi) = t.slots.split_at_mut(sj);
                std::mem::swap(&mut lo[si].pid, &mut hi[0].pid);
                let v_pid = if pid_swap_ok {
                    objective(&*t, &mut *scorer).v
                } else {
                    f64::NEG_INFINITY
                };

                if both_swap_ok {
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
        apply_style(
            &mut prov,
            cfg.style,
            exp,
            shape_gap(&t),
            xi_cb_pace(&t, players),
            league,
            lang,
        );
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
                apply_style(
                    &mut prov,
                    cfg.style,
                    exp,
                    shape_gap(&t),
                    xi_cb_pace(&t, players),
                    league,
                    lang,
                );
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
            audit: audit_tactic_with_league(
                &new_tactic(pr.ip, pr.oop, lang),
                &[],
                cfg.fit_mode,
                league,
                lang,
            ),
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
        apply_style(
            &mut g,
            cfg.style,
            exp,
            shape_gap(&r.tactic),
            xi_cb_pace(&r.tactic, players),
            league,
            lang,
        );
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
        apply_style(
            &mut g,
            cfg.style,
            exp,
            shape_gap(&r.tactic),
            xi_cb_pace(&r.tactic, players),
            league,
            lang,
        );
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
            if w > 0.0 {
                s / w
            } else {
                0.0
            }
        };
        r.score_v = e.v;
        r.fit_avg = real_fit_avg.round() as u8;
        r.balance = e.bal.round() as u8;
        r.audit = audit_tactic_with_league(&r.tactic, players, cfg.fit_mode, league, lang);
        r.synergy = synergy_report(&r.tactic, players, lang);
        r.syn = r.synergy.score;
        r.plan_summary = build_plan_summary(
            &r.ip_form,
            &r.oop_form,
            &r.tactic,
            &r.synergy,
            cfg.style,
            league,
            lang,
        );
        let shape = shape_bonus(&r.tactic.ip_form, &r.tactic.oop_form);
        r.total = (e.fit_avg * rank_fit + e.syn * rank_syn + e.bal * w_bal - e.pen + shape)
            .round()
            .clamp(0.0, 100.0) as u8;
    }
    results.sort_by(|a, b| {
        b.total
            .cmp(&a.total)
            .then_with(|| b.score_v.total_cmp(&a.score_v))
    });

    if let Some(table) = scorer.points.as_ref().filter(|_| whole_tested) {
        results = rank_with_tested(results, table, players, cfg, lang);
    }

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
