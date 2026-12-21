//! Tactic generator: evaluates all valid IP×OOP formation pairs, runs 2-pass
//! coordinate descent alternating Hungarian XI assignment with greedy per-slot
//! IP/OOP role search (cohesion-first 36% fit / 34% synergy / 30% audit balance),
//! generates reasoned Team Instructions, conservative limitation-aware PIs,
//! depth chart, and weak-spot report.

use crate::data::pi_rules::{pi_allowed, pi_conflicts};
use crate::data::roles::{role_index, ROLES};
use crate::data::{
    l, pair_synergy, role_by_id, roles_for, slot_info, ti_by_key, ti_val, valid_role, FORMATIONS,
    TRAINING_AREAS,
};
use crate::engine::audit::{audit_tactic, shape_gap, SHAPE_GAP_COUNTER_PRESS_MAX};
use crate::engine::hungarian::{hungarian, match_formations, new_tactic};
use crate::engine::insights::sp_aerial;
use crate::engine::scoring::{
    complexity_of, foot_factor, role_score, slot_pos_factor, slot_score, FitMode,
};
use crate::engine::synergy::synergy_report;
use crate::types::{
    Attr, AttrLookup, AuditCat, AuditReport, BenchCandidate, DepthSlot, Expectation, GenProgress,
    GeneratedCandidate, GeneratorConfig, GeneratorResult, Lang, Mentality, Phase, PlanStyle,
    Player, PosGroup, Role, RoleTag, Severity, Side, SlotMeta, SynergyLink, SynergyLinkType,
    SynergyReport, Tactic, WeakSpot,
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

/// All valid `(ip, oop)` formation pairs: for each IP formation, pick the `per_ip` closest
/// OOP formations with `form_depth(ip) >= form_depth(oop) - 0.5`.
pub fn formation_pairs(per_ip: usize) -> Vec<FormationPair> {
    let mut out = Vec::new();
    for ip_f in &FORMATIONS {
        let ip_d = form_depth(ip_f.name);
        let mut cands: Vec<FormationPair> = FORMATIONS
            .iter()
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

/// One evaluation of a candidate tactic by the generator objective.
struct Eval {
    /// Optimised value: weighted fit (+ pair synergy), synergy and balance, minus `pen`.
    v: f64,
    fit_avg: f64,
    bal: f64,
    syn: f64,
    pen: f64,
}

/// Memoized player × role scorer for fast inner-loop coordinate descent.
struct Scorer<'a> {
    players: &'a [Player],
    fit_mode: FitMode,
    foot: bool,
    cache: Vec<f64>,
}

impl<'a> Scorer<'a> {
    fn new(players: &'a [Player], fit_mode: FitMode, foot: bool) -> Self {
        Self {
            players,
            fit_mode,
            foot,
            cache: vec![f64::NAN; players.len() * ROLES.len() * PosGroup::COUNT],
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

/// Filter `players` for the tactic generator:
/// - always removes players whose current club differs from `my_club` (e.g. loaned-out players
///   or stray rows from another club when `my_club` is known),
/// - removes loaned-in players (`p.loan == Some(true)`) when `exclude_loans` is set.
///
/// Returns `(eligible_players, excluded_count)`.
pub fn filter_generator_squad(
    players: &[Player],
    my_club: Option<&str>,
    exclude_loans: bool,
) -> (Vec<Player>, usize) {
    let mut kept = Vec::with_capacity(players.len());
    let mut excluded = 0usize;
    // Only apply the club-mismatch check when `my_club` matches at least half the non-empty
    // club names, so short-name mismatches (e.g. "Vit. Guimarães" vs "Vitória Sport Club")
    // never accidentally wipe the entire squad.
    let club_filter = my_club
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter(|mine| {
            let mut with_club = 0usize;
            let mut matching = 0usize;
            for p in players {
                if let Some(c) = p.club.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    with_club += 1;
                    if c.eq_ignore_ascii_case(mine) {
                        matching += 1;
                    }
                }
            }
            with_club > 0 && matching * 2 >= with_club
        });
    for p in players {
        let foreign = is_not_at_club(p, club_filter);
        let loaned_out = club_filter.is_some_and(|mine| {
            p.loan == Some(true)
                && p.loan_from
                    .as_deref()
                    .map(str::trim)
                    .is_some_and(|from| !from.is_empty() && from.eq_ignore_ascii_case(mine))
                && p.club
                    .as_deref()
                    .map(str::trim)
                    .is_some_and(|c| !c.is_empty() && !c.eq_ignore_ascii_case(mine))
        });
        let loaned_in = exclude_loans && p.loan == Some(true);
        if foreign || loaned_out || loaned_in {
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
) -> f64 {
    let mut pen = 2usize.saturating_sub(sr.box_n) as f64 * 15.0;
    pen += match sr.creators {
        0 => 15.0,
        1 => 8.0,
        2..=3 => 0.0,
        c => (c - 3) as f64 * 5.0,
    };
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
                AuditCat::Ip | AuditCat::Oop => pen += 2.0,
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

    pen
}

/// Apply the chosen out-of-possession plan on top of the squad-driven instructions.
/// Line and trigger press move in opposite directions; counter-press only when shapes stay close.
fn apply_style(g: &mut GeneratedTis, style: PlanStyle, exp: Expectation, gap: f64, lang: Lang) {
    let trigger = g.ti.get("trigger").copied().unwrap_or(2);
    let mut set = |k: &str, v: usize, why: &str| {
        g.ti.insert(k.to_string(), v);
        g.reasons.insert(k.to_string(), why.to_string());
    };
    match style {
        PlanStyle::Auto => {}
        PlanStyle::HighBlock => {
            set("loe", 2, l(lang, "Plano bloco alto: pressão alta para prender o adversário.", "High block plan: a high press pins the opponent back."));
            set("dline", 3, l(lang, "Plano bloco alto: linha subida comprime o espaço.", "High block plan: a higher line compresses the space."));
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
            set("dline", 3, l(lang, "Plano segurar a linha: linha subida mantém o bloco compacto.", "Hold-the-line plan: a higher line keeps the block compact."));
            let (v, why) = if exp == Expectation::Low {
                (0, l(lang, "Plano segurar a linha: bloco baixo.", "Hold-the-line plan: low block."))
            } else {
                (1, l(lang, "Plano segurar a linha: bloco médio.", "Hold-the-line plan: mid block."))
            };
            set("loe", v, why);
            set("def_trans", 0, l(lang, "Plano segurar a linha: reagrupa primeiro.", "Hold-the-line plan: regroup first."));
        }
    }
}

/// Generate an optimal tactic + up to 3 distinct-formation alternatives for `players`.
pub fn generate_tactic(
    players: &[Player],
    cfg: &GeneratorConfig,
    lang: Lang,
    mut on_progress: impl FnMut(GenProgress),
) -> Option<GeneratorResult> {
    let owned: Vec<Player>;
    let players = if cfg.exclude_loans {
        owned = players
            .iter()
            .filter(|p| p.loan != Some(true))
            .cloned()
            .collect();
        owned.as_slice()
    } else {
        players
    };
    if players.len() < 11 {
        return None;
    }
    let exp = cfg.expect;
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

    let mut scorer = Scorer::new(players, cfg.fit_mode, cfg.weak_foot_flanks);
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
        for (si, (a, b)) in metas.iter().enumerate() {
            let ip_roles = roles_for(a.group, Phase::Ip, Some(&a.code), a.wide_cb);
            let op_roles = roles_for(b.group, Phase::Oop, Some(&b.code), b.wide_cb);
            for (pi, p) in players.iter().enumerate() {
                let bi = ip_roles
                    .iter()
                    .map(|r| scorer.rs(pi, r, a.group) * scorer.ff(pi, a, r))
                    .fold(0.0f64, f64::max);
                let bo = op_roles
                    .iter()
                    .map(|r| scorer.rs(pi, r, b.group))
                    .fold(0.0f64, f64::max);
                let pf = slot_pos_factor(p, (a.group, a.side), (b.group, b.side)) as f64;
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
        let mut pair_sum = 0.0f64;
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
            // Curated IP/OOP pair synergy, in fit points: breaks ties and near-ties between
            // role pairs without outweighing a clearly better player fit.
            pair_sum += pair_synergy(ri.id, ro.id).bonus as f64 * w;
            wsum += w;
        }
        let fit_avg = if wsum > 0.0 { sum / wsum } else { 0.0 };
        let au = audit_tactic(t, players, cfg.fit_mode, lang);
        let bal = au.overall as f64;
        let sr = synergy_report(t, players, lang);
        let pen = team_penalty(t, players, &sr, &au, &slot_fits);
        let syn = if w_syn > 0.0 { sr.score as f64 } else { 0.0 };
        let pair_avg = if wsum > 0.0 { pair_sum / wsum } else { 0.0 };
        let v = (fit_avg + pair_avg) * w_fit + syn * w_syn + bal * w_bal - pen;
        Eval {
            v,
            fit_avg,
            bal,
            syn,
            pen,
        }
    };

    // Team-level local search: try the best bench candidates in each non-must slot (ranked by
    // best fit across all valid IP/OOP roles, optimizing roles jointly), then swap XI pairs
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
            let ip_roles = roles_for(a.group, Phase::Ip, Some(&a.code), a.wide_cb);
            let oop_roles = roles_for(b.group, Phase::Oop, Some(&b.code), b.wide_cb);
            let cands: Vec<usize> = {
                let in_xi: HashSet<&str> = t.slots.iter().filter_map(|s| s.pid.as_deref()).collect();
                let mut c: Vec<(f64, usize)> = (0..players.len())
                    .filter(|&pi| !in_xi.contains(players[pi].id.as_str()))
                    .map(|pi| {
                        let p = &players[pi];
                        let bi = ip_roles
                            .iter()
                            .map(|r| scorer.rs(pi, r, a.group) * scorer.ff(pi, &a, r))
                            .fold(0.0f64, f64::max);
                        let bo = oop_roles
                            .iter()
                            .map(|r| scorer.rs(pi, r, b.group))
                            .fold(0.0f64, f64::max);
                        let pf = slot_pos_factor(p, (a.group, a.side), (b.group, b.side)) as f64;
                        ((bi * 0.55 + bo * 0.45) * pf, pi)
                    })
                    .collect();
                c.sort_by(|x, y| y.0.total_cmp(&x.0));
                c.into_iter().take(6).map(|(_, pi)| pi).collect()
            };
            for pi in cands {
                let prev_pid = t.slots[si].pid.clone();
                let prev_ip = t.slots[si].ip.clone();
                let prev_oop = t.slots[si].oop.clone();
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

                let mut best_oop = prev_oop.clone();
                let mut best_v = f64::NEG_INFINITY;
                for r in &oop_roles {
                    t.slots[si].oop = r.id.to_string();
                    let v = objective(&*t, &mut *scorer).v;
                    if v > best_v + 1e-9 {
                        best_v = v;
                        best_oop = r.id.to_string();
                    }
                }
                t.slots[si].oop = best_oop;

                if best_v > best + 1e-9 {
                    best = best_v;
                } else {
                    t.slots[si].pid = prev_pid;
                    t.slots[si].ip = prev_ip;
                    t.slots[si].oop = prev_oop;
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
                    slot_info(&t.oop_form, &t.slots[si].oop_code),
                    slot_info(&t.ip_form, &t.slots[sj].ip_code),
                    slot_info(&t.oop_form, &t.slots[sj].oop_code),
                ) {
                    (Some(ai), Some(bi), Some(aj), Some(bj)) if ai.group == aj.group => {
                        valid_role(&t.slots[sj].ip, ai.group, Phase::Ip, Some(&ai.code), ai.wide_cb)
                            && valid_role(
                                &t.slots[sj].oop,
                                bi.group,
                                Phase::Oop,
                                Some(&bi.code),
                                bi.wide_cb,
                            )
                            && valid_role(
                                &t.slots[si].ip,
                                aj.group,
                                Phase::Ip,
                                Some(&aj.code),
                                aj.wide_cb,
                            )
                            && valid_role(
                                &t.slots[si].oop,
                                bj.group,
                                Phase::Oop,
                                Some(&bj.code),
                                bj.wide_cb,
                            )
                    }
                    _ => false,
                };

                if can_swap_roles {
                    let (lo, hi) = t.slots.split_at_mut(sj);
                    std::mem::swap(&mut lo[si].ip, &mut hi[0].ip);
                    std::mem::swap(&mut lo[si].oop, &mut hi[0].oop);
                    let v_both = objective(&*t, &mut *scorer).v;
                    if v_both > v_pid && v_both > best + 1e-9 {
                        best = v_both;
                    } else if v_pid > best + 1e-9 {
                        let (lo, hi) = t.slots.split_at_mut(sj);
                        std::mem::swap(&mut lo[si].ip, &mut hi[0].ip);
                        std::mem::swap(&mut lo[si].oop, &mut hi[0].oop);
                        best = v_pid;
                    } else {
                        let (lo, hi) = t.slots.split_at_mut(sj);
                        std::mem::swap(&mut lo[si].ip, &mut hi[0].ip);
                        std::mem::swap(&mut lo[si].oop, &mut hi[0].oop);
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
        t.ment = exp.mentality();
        t.name = format!("{} ({})", pr.ip, l(lang, "gerada", "generated"));
        assign(&mut t, &mut scorer);
        let mut prov = generate_tis(&t, players, exp, lang);
        apply_style(&mut prov, cfg.style, exp, shape_gap(&t), lang);
        t.ti = prov.ti;
        t.ment = prov.ment;
        for pass in 0..2 {
            for si in 0..t.slots.len() {
                if t.slots[si].pid.is_none() {
                    continue;
                }
                let ip_code = t.slots[si].ip_code.clone();
                let oop_code = t.slots[si].oop_code.clone();
                let (Some(a), Some(b)) = (
                    slot_info(&t.ip_form, &ip_code),
                    slot_info(&t.oop_form, &oop_code),
                ) else {
                    continue;
                };
                // Optimize IP role
                let mut best_ip = t.slots[si].ip.clone();
                let mut best_v = f64::NEG_INFINITY;
                for r in roles_for(a.group, Phase::Ip, Some(&a.code), a.wide_cb) {
                    t.slots[si].ip = r.id.to_string();
                    let v = objective(&t, &mut scorer).v;
                    if v > best_v + 1e-9 {
                        best_v = v;
                        best_ip = r.id.to_string();
                    }
                }
                t.slots[si].ip = best_ip;

                // Optimize OOP role
                let mut best_oop = t.slots[si].oop.clone();
                let mut best_v = f64::NEG_INFINITY;
                for r in roles_for(b.group, Phase::Oop, Some(&b.code), b.wide_cb) {
                    t.slots[si].oop = r.id.to_string();
                    let v = objective(&t, &mut scorer).v;
                    if v > best_v + 1e-9 {
                        best_v = v;
                        best_oop = r.id.to_string();
                    }
                }
                t.slots[si].oop = best_oop;
            }
            assign(&mut t, &mut scorer);
            if pass == 0 {
                let mut prov = generate_tis(&t, players, exp, lang);
                apply_style(&mut prov, cfg.style, exp, shape_gap(&t), lang);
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
            reasons: BTreeMap::new(),
            ment_why: String::new(),
            audit: audit_tactic(&new_tactic(pr.ip, pr.oop, lang), &[], cfg.fit_mode, lang),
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
        let mut g = generate_tis(&r.tactic, players, exp, lang);
        apply_style(&mut g, cfg.style, exp, shape_gap(&r.tactic), lang);
        r.tactic.ti = g.ti;
        r.tactic.ment = g.ment;
        r.reasons = g.reasons;
        r.ment_why = g.ment_why;

        // One final TI-aware role polish pass against final TIs and mentality
        let mut role_changed = false;
        for si in 0..r.tactic.slots.len() {
            if r.tactic.slots[si].pid.is_none() {
                continue;
            }
            let ip_code = r.tactic.slots[si].ip_code.clone();
            let oop_code = r.tactic.slots[si].oop_code.clone();
            let (Some(a), Some(b)) = (
                slot_info(&r.tactic.ip_form, &ip_code),
                slot_info(&r.tactic.oop_form, &oop_code),
            ) else {
                continue;
            };
            let orig_ip = r.tactic.slots[si].ip.clone();
            let mut best_ip = orig_ip.clone();
            let mut best_v = objective(&r.tactic, &mut scorer).v;
            for role in roles_for(a.group, Phase::Ip, Some(&a.code), a.wide_cb) {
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
            if best_ip != orig_ip {
                role_changed = true;
            }
            r.tactic.slots[si].ip = best_ip;

            let orig_oop = r.tactic.slots[si].oop.clone();
            let mut best_oop = orig_oop.clone();
            let mut best_v = objective(&r.tactic, &mut scorer).v;
            for role in roles_for(b.group, Phase::Oop, Some(&b.code), b.wide_cb) {
                if role.id == orig_oop {
                    continue;
                }
                r.tactic.slots[si].oop = role.id.to_string();
                let v = objective(&r.tactic, &mut scorer).v;
                if v > best_v + 1e-9 {
                    best_v = v;
                    best_oop = role.id.to_string();
                }
            }
            if best_oop != orig_oop {
                role_changed = true;
            }
            r.tactic.slots[si].oop = best_oop;
        }

        if role_changed {
            let mut g2 = generate_tis(&r.tactic, players, exp, lang);
            apply_style(&mut g2, cfg.style, exp, shape_gap(&r.tactic), lang);
            r.tactic.ti = g2.ti;
            r.tactic.ment = g2.ment;
            r.reasons = g2.reasons;
            r.ment_why = g2.ment_why;
        }

        assign_limitation_pis(&mut r.tactic, players);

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
        r.score_v = e.v;
        r.fit_avg = real_fit_avg.round() as u8;
        r.balance = e.bal.round() as u8;
        r.audit = audit_tactic(&r.tactic, players, cfg.fit_mode, lang);
        r.synergy = synergy_report(&r.tactic, players, lang);
        r.syn = r.synergy.score;
        r.total = (e.fit_avg * rank_fit + e.syn * rank_syn + e.bal * w_bal - e.pen)
            .round()
            .clamp(0.0, 100.0) as u8;
    }
    results.sort_by(|a, b| {
        b.total
            .cmp(&a.total)
            .then_with(|| b.score_v.total_cmp(&a.score_v))
    });

    let mut iter = results.into_iter();
    let main = iter.next()?;
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(main.tactic.ip_form.clone());
    let mut alts = Vec::new();
    for r in iter {
        if seen.contains(&r.tactic.ip_form) {
            continue;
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
    })
}

// ============================================================================
// Reasoned Team Instructions (`generateTIs`)
// ============================================================================

pub struct GeneratedTis {
    pub ti: BTreeMap<String, usize>,
    pub reasons: BTreeMap<String, String>,
    pub ment: Mentality,
    pub ment_why: String,
}

fn avg_of_player(p: &Player, attrs: &[Attr]) -> Option<f64> {
    let (mut s, mut n) = (0.0f64, 0usize);
    for &k in attrs {
        if let Some(v) = p.attr(k) {
            s += v as f64;
            n += 1;
        }
    }
    (n > 0).then(|| s / n as f64)
}

fn avg_players(ps: &[&Player], attrs: &[Attr]) -> Option<f64> {
    let (mut s, mut n) = (0.0f64, 0usize);
    for p in ps {
        if let Some(v) = avg_of_player(p, attrs) {
            s += v;
            n += 1;
        }
    }
    (n > 0).then(|| s / n as f64)
}

fn f1(x: Option<f64>) -> String {
    x.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into())
}

fn top_outfield_players(players: &[Player]) -> Vec<&Player> {
    let mut top: Vec<&Player> = players.iter().collect();
    top.sort_by(|a, b| {
        let va = avg_of_player(a, &Attr::ALL).unwrap_or(0.0);
        let vb = avg_of_player(b, &Attr::ALL).unwrap_or(0.0);
        vb.total_cmp(&va)
    });
    top.truncate(18);
    top.into_iter().filter(|p| !p.is_only_gk()).collect()
}

fn squad_baseline(players: &[Player]) -> f64 {
    let top_outfield = top_outfield_players(players);
    avg_players(
        &top_outfield,
        &[
            Attr::Pas,
            Attr::Tec,
            Attr::Dec,
            Attr::Pac,
            Attr::Acc,
            Attr::Sta,
            Attr::Wor,
        ],
    )
    .unwrap_or(10.0)
}

pub fn generate_tis(t: &Tactic, players: &[Player], exp: Expectation, lang: Lang) -> GeneratedTis {
    let pm: HashMap<&str, &Player> = players.iter().map(|p| (p.id.as_str(), p)).collect();
    struct Xi<'a> {
        p: &'a Player,
        a: SlotMeta,
        ip: Option<&'static Role>,
    }
    let xi: Vec<Xi<'_>> = t
        .slots
        .iter()
        .filter_map(|s| {
            let p = s.pid.as_deref().and_then(|id| pm.get(id).copied())?;
            let a = slot_info(&t.ip_form, &s.ip_code)?;
            Some(Xi {
                p,
                a,
                ip: role_by_id(&s.ip),
            })
        })
        .collect();
    let grp = |gs: &[PosGroup]| -> Vec<&Player> {
        xi.iter()
            .filter(|x| gs.contains(&x.a.group))
            .map(|x| x.p)
            .collect()
    };

    let top_outfield = top_outfield_players(players);
    let sq = |ks: &[Attr]| avg_players(&top_outfield, ks).unwrap_or(10.0);
    let sq_base = squad_baseline(players);
    let has_air_st = xi
        .iter()
        .any(|x| x.a.group == PosGroup::St && x.ip.is_some_and(|r| r.has_tag(RoleTag::Air)));

    let ti = std::cell::RefCell::new(BTreeMap::new());
    let reasons = std::cell::RefCell::new(BTreeMap::new());
    let set = |k: &str, val: usize, why: String| {
        if let Some(d) = ti_by_key(k) {
            if val != d.def {
                ti.borrow_mut().insert(k.to_string(), val);
            } else {
                ti.borrow_mut().remove(k);
            }
        }
        reasons.borrow_mut().insert(k.to_string(), why);
    };
    let keep = |k: &str, why: String| {
        reasons.borrow_mut().insert(k.to_string(), why);
    };

    let out: Vec<&Player> = xi
        .iter()
        .filter(|x| x.a.group != PosGroup::Gk)
        .map(|x| x.p)
        .collect();
    let dc = grp(&[PosGroup::Dc]);
    let fb = grp(&[PosGroup::DLr, PosGroup::WbLr]);
    let mid = grp(&[PosGroup::Dm, PosGroup::Mc, PosGroup::Amc]);
    let wide = grp(&[PosGroup::MLr, PosGroup::AmLr]);
    let st = grp(&[PosGroup::St]);
    let att = grp(&[PosGroup::St, PosGroup::AmLr, PosGroup::Amc, PosGroup::MLr]);
    let gk = grp(&[PosGroup::Gk]);

    let dc_mid_fb: Vec<&Player> = dc
        .iter()
        .chain(mid.iter())
        .chain(fb.iter())
        .copied()
        .collect();
    let tech = avg_players(&dc_mid_fb, &[Attr::Pas, Attr::Tec, Attr::Fir, Attr::Cmp]);
    let phys = avg_players(&out, &[Attr::Pac, Attr::Acc, Attr::Str]);
    let press = avg_players(&out, &[Attr::Wor, Attr::Sta, Attr::Acc, Attr::Agg]);
    let sq_press = sq(&[Attr::Wor, Attr::Sta, Attr::Acc, Attr::Agg]);
    let att_pace = avg_players(&att, &[Attr::Pac, Attr::Acc]);
    let sq_pace = sq(&[Attr::Pac, Attr::Acc]);
    let cb_pace = avg_players(&dc, &[Attr::Pac, Attr::Acc]);
    let st_air = avg_players(&st, &[Attr::Hea, Attr::Jum, Attr::Str]);
    let cb_air = avg_players(&dc, &[Attr::Hea, Attr::Jum, Attr::Str]);
    let gk_dc: Vec<&Player> = gk.iter().chain(dc.iter()).copied().collect();
    let build_q = avg_players(&gk_dc, &[Attr::Pas, Attr::Cmp, Attr::Fir]);
    let flair = avg_players(&att, &[Attr::Fla, Attr::Dec, Attr::Vis]);
    let dri = avg_players(&att, &[Attr::Dri, Attr::Agi]);
    let lon = {
        let mut ls: Vec<f64> = out
            .iter()
            .map(|p| p.attr(Attr::Lon).unwrap_or(0.0) as f64)
            .collect();
        ls.sort_by(|a, b| b.total_cmp(a));
        ls.truncate(3);
        if ls.is_empty() {
            0.0
        } else {
            ls.iter().sum::<f64>() / ls.len() as f64
        }
    };
    let wide_fb: Vec<&Player> = wide.iter().chain(fb.iter()).copied().collect();
    let wide_q = avg_players(&wide_fb, &[Attr::Cro, Attr::Dri, Attr::Acc]);
    let centre_q = avg_players(&mid, &[Attr::Pas, Attr::Vis, Attr::Dec]);
    let dm = grp(&[PosGroup::Dm]);
    let def_grp: Vec<&Player> = dc
        .iter()
        .chain(fb.iter())
        .chain(dm.iter())
        .copied()
        .collect();
    let def_t = avg_players(&def_grp, &[Attr::Tck, Attr::Agg]);
    let inside = xi
        .iter()
        .filter(|x| {
            matches!(x.a.group, PosGroup::MLr | PosGroup::AmLr)
                && x.ip.is_some_and(|r| r.has_tag(crate::types::RoleTag::In))
        })
        .count();
    let wide_w = xi
        .iter()
        .filter(|x| {
            matches!(x.a.group, PosGroup::MLr | PosGroup::AmLr)
                && x.ip.is_some_and(|r| r.has_tag(crate::types::RoleTag::W))
        })
        .count();
    let side_q = |side: Side| -> Option<f64> {
        let ps: Vec<&Player> = xi
            .iter()
            .filter(|x| x.a.side == side && x.a.group != PosGroup::Gk && x.a.group != PosGroup::Dc)
            .map(|x| x.p)
            .collect();
        avg_players(
            &ps,
            &[Attr::Dri, Attr::Cro, Attr::Pas, Attr::Acc, Attr::Otb],
        )
    };

    // Mentality
    let ment = exp.mentality();
    let mut ment_why = match lang {
        Lang::Pt => format!(
            "{}: {} dá iniciativa sem expor a equipa.",
            exp.label(Lang::Pt),
            ment.as_str()
        ),
        Lang::En => format!(
            "{}: {} takes the initiative without exposing the team.",
            exp.label(Lang::En),
            ment.as_str()
        ),
    };
    if exp.press_bias() < 0.0 {
        ment_why.push_str(l(
            lang,
            " Contra equipas mais fortes, prudência primeiro.",
            " Against stronger sides, caution first.",
        ));
    }

    // ---- In Possession
    let has_short_pm = xi
        .iter()
        .any(|x| x.ip.is_some_and(|r| matches!(r.id, "dlp" | "mp" | "ap" | "fr" | "f9")));
    let phys_direct = match (tech, phys) {
        (Some(te), Some(ph)) => ph - te >= 1.2,
        _ => false,
    };
    let target_direct = has_air_st && build_q.is_some_and(|b| b <= 10.5) && !has_short_pm;
    match (tech, phys) {
        (Some(te), Some(ph)) if te - ph >= 1.0 => set(
            "passing",
            1,
            match lang {
                Lang::Pt => format!(
                    "Os teus defesas e médios são mais técnicos ({}) do que físicos ({}): passe curto.",
                    f1(tech),
                    f1(phys)
                ),
                Lang::En => format!(
                    "Your defenders and midfielders are more technical ({}) than physical ({}): short passing.",
                    f1(tech),
                    f1(phys)
                ),
            },
        ),
        _ if (phys_direct || target_direct) && st_air.is_some_and(|a| a >= 12.5) => {
            let why = if phys_direct {
                match lang {
                    Lang::Pt => format!(
                        "Equipa mais física ({}) do que técnica ({}) e avançados fortes no ar: jogo mais directo.",
                        f1(phys),
                        f1(tech)
                    ),
                    Lang::En => format!(
                        "A more physical ({}) than technical ({}) side with strikers strong in the air: play more directly.",
                        f1(phys),
                        f1(tech)
                    ),
                }
            } else {
                l(
                    lang,
                    "Avançado de referência aérea e saída curta limitada: passe mais directo.",
                    "Aerial target striker and limited short build-up: play more directly.",
                )
                .to_string()
            };
            set("passing", 3, why);
        }
        _ => keep(
            "passing",
            match lang {
                Lang::Pt => format!("Técnica ({}) e físico ({}) equilibrados.", f1(tech), f1(phys)),
                Lang::En => format!("Technique ({}) and physique ({}) are balanced.", f1(tech), f1(phys)),
            },
        ),
    }

    let mid_dec = avg_players(&mid, &[Attr::Dec, Attr::Tec]);
    if mid_dec.is_some_and(|v| v >= sq(&[Attr::Dec, Attr::Tec]) + 1.0) {
        set(
            "tempo",
            3,
            match lang {
                Lang::Pt => format!(
                    "O meio-campo decide e executa bem ({}): podes acelerar.",
                    f1(mid_dec)
                ),
                Lang::En => format!(
                    "Your midfield decides and executes well ({}): you can speed up.",
                    f1(mid_dec)
                ),
            },
        );
    } else if exp.press_bias() < 0.0 {
        set(
            "tempo",
            1,
            l(
                lang,
                "Como underdog, ritmo mais baixo controla o jogo e poupa energia.",
                "As the underdog, a lower tempo controls the game and saves energy.",
            )
            .to_string(),
        );
    } else {
        keep(
            "tempo",
            l(
                lang,
                "Ritmo normal para o nível do meio-campo.",
                "Normal tempo for your midfield’s level.",
            )
            .to_string(),
        );
    }

    match (wide_q, centre_q) {
        (Some(w), Some(c)) if w - c >= 1.2 => set(
            "width",
            3,
            match lang {
                Lang::Pt => format!(
                    "Corredores mais fortes ({}) do que o meio ({}): abre o jogo.",
                    f1(wide_q),
                    f1(centre_q)
                ),
                Lang::En => format!(
                    "Your flanks are stronger ({}) than the centre ({}): stretch the game.",
                    f1(wide_q),
                    f1(centre_q)
                ),
            },
        ),
        (Some(w), Some(c)) if c - w >= 1.2 => set(
            "width",
            1,
            match lang {
                Lang::Pt => format!(
                    "Meio-campo mais forte ({}) do que os corredores ({}): joga mais por dentro.",
                    f1(centre_q),
                    f1(wide_q)
                ),
                Lang::En => format!(
                    "Your midfield is stronger ({}) than the flanks ({}): play more through the middle.",
                    f1(centre_q),
                    f1(wide_q)
                ),
            },
        ),
        _ => keep(
            "width",
            l(
                lang,
                "Corredores e meio-campo ao mesmo nível.",
                "Flanks and midfield at the same level.",
            )
            .to_string(),
        ),
    }

    if flair.is_some_and(|v| v >= 14.0) {
        set(
            "creative",
            2,
            match lang {
                Lang::Pt => format!(
                    "Atacantes criativos (Talento/Decisões/Visão {}): mais liberdade.",
                    f1(flair)
                ),
                Lang::En => format!(
                    "Creative attackers (Flair/Decisions/Vision {}): more freedom.",
                    f1(flair)
                ),
            },
        );
    } else if flair.is_some_and(|v| v <= 10.5) {
        set(
            "creative",
            0,
            match lang {
                Lang::Pt => format!(
                    "Talento/Decisões baixos na frente ({}): mais disciplina.",
                    f1(flair)
                ),
                Lang::En => format!(
                    "Low Flair/Decisions up front ({}): more discipline.",
                    f1(flair)
                ),
            },
        );
    } else {
        keep(
            "creative",
            l(
                lang,
                "Criatividade média: equilíbrio.",
                "Average creativity: balance.",
            )
            .to_string(),
        );
    }

    if att_pace.is_some_and(|v| v >= 14.0f64.max(sq_pace + 1.0)) || exp.press_bias() < 0.0 {
        let why = if att_pace.is_some_and(|v| v >= 14.0) {
            match lang {
                Lang::Pt => format!(
                    "Atacantes rápidos ({}): ataca a desorganização adversária.",
                    f1(att_pace)
                ),
                Lang::En => format!(
                    "Quick attackers ({}): exploit the opponent’s disorganisation.",
                    f1(att_pace)
                ),
            }
        } else {
            l(
                lang,
                "Como underdog, o contra-ataque é a melhor arma.",
                "As the underdog, the counter-attack is your best weapon.",
            )
            .to_string()
        };
        set("att_trans", 2, why);
    } else if exp.press_bias() > 0.0 && tech.is_some_and(|v| v >= 13.0) {
        set(
            "att_trans",
            0,
            l(
                lang,
                "Favorito e técnico: depois de recuperar, assume a posse.",
                "Favourites and technical: after winning the ball, take control of possession.",
            )
            .to_string(),
        );
    } else {
        keep(
            "att_trans",
            l(lang, "Transição equilibrada.", "A balanced transition.").to_string(),
        );
    }

    if exp.press_bias() > 0.0 {
        set(
            "timewaste",
            0,
            l(
                lang,
                "Favorito: queres ritmo, não queimar tempo.",
                "Favourites: you want tempo, not to run down the clock.",
            )
            .to_string(),
        );
    } else {
        keep(
            "timewaste",
            l(
                lang,
                "Ajusta durante o jogo conforme o resultado.",
                "Adjust during the match depending on the score.",
            )
            .to_string(),
        );
    }

    let mut air_vals: Vec<f64> = out.iter().map(|p| sp_aerial(*p) as f64).collect();
    air_vals.sort_by(|a, b| b.total_cmp(a));
    air_vals.truncate(4);
    let air_top = if air_vals.is_empty() {
        0.0
    } else {
        air_vals.iter().sum::<f64>() / air_vals.len() as f64
    };
    if air_top >= 14.0 {
        set(
            "set_pieces",
            2,
            match lang {
                Lang::Pt => format!("Quatro jogadores fortes no ar (média {air_top:.1}): procura cantos e livres."),
                Lang::En => format!("Four players strong in the air (average {air_top:.1}): go for corners and free kicks."),
            },
        );
    } else if air_top <= 11.0 {
        set(
            "set_pieces",
            0,
            match lang {
                Lang::Pt => format!("Pouca presença aérea ({air_top:.1}): mantém a bola em jogo."),
                Lang::En => {
                    format!("Little aerial presence ({air_top:.1}): keep the ball in play.")
                }
            },
        );
    } else {
        keep(
            "set_pieces",
            l(lang, "Presença aérea média.", "Average aerial presence.").to_string(),
        );
    }

    let att_otb = avg_players(&att, &[Attr::Otb]);
    let att_tech = avg_players(&att, &[Attr::Fir, Attr::Tec]);
    if att_pace.is_some_and(|v| v >= 14.0) && att_otb.is_some_and(|v| v >= 12.5) {
        set(
            "reception",
            0,
            match lang {
                Lang::Pt => format!(
                    "Avançados rápidos e com bom movimento ({} / {}): passe para o espaço.",
                    f1(att_pace),
                    f1(att_otb)
                ),
                Lang::En => format!(
                    "Quick forwards with good movement ({} / {}): pass into space.",
                    f1(att_pace),
                    f1(att_otb)
                ),
            },
        );
    } else if att_tech.is_some_and(|v| v >= att_pace.unwrap_or(0.0) + 1.5) {
        set(
            "reception",
            2,
            l(
                lang,
                "Avançados mais técnicos do que rápidos: passe ao pé.",
                "Forwards more technical than quick: pass to feet.",
            )
            .to_string(),
        );
    } else {
        keep(
            "reception",
            l(
                lang,
                "Mistura de passe ao pé e para o espaço.",
                "A mix of passes to feet and into space.",
            )
            .to_string(),
        );
    }

    if build_q.is_some_and(|v| v >= 13.5) {
        set(
            "buildup",
            0,
            match lang {
                Lang::Pt => format!(
                    "GR e centrais bons com bola ({}): sai a jogar contra a pressão.",
                    f1(build_q)
                ),
                Lang::En => format!(
                    "Keeper and centre-backs good on the ball ({}): play through the press.",
                    f1(build_q)
                ),
            },
        );
    } else if build_q.is_some_and(|v| v <= 10.5) {
        set(
            "buildup",
            2,
            match lang {
                Lang::Pt => format!(
                    "GR e centrais fracos com bola ({}): salta a pressão.",
                    f1(build_q)
                ),
                Lang::En => format!(
                    "Keeper and centre-backs weak on the ball ({}): bypass the press.",
                    f1(build_q)
                ),
            },
        );
    } else {
        keep(
            "buildup",
            match lang {
                Lang::Pt => format!("Qualidade de construção média ({}).", f1(build_q)),
                Lang::En => format!("Average build-up quality ({}).", f1(build_q)),
            },
        );
    }

    if build_q.is_some_and(|v| v >= 13.5) {
        set(
            "goal_kicks",
            0,
            l(
                lang,
                "Construção curta a partir do GR.",
                "Short build-up from the keeper.",
            )
            .to_string(),
        );
    } else if build_q.is_some_and(|v| v <= 10.5) && st_air.is_some_and(|v| v >= 13.5) {
        set(
            "goal_kicks",
            2,
            match lang {
                Lang::Pt => format!(
                    "Pontapés longos para o teu avançado forte no ar ({}).",
                    f1(st_air)
                ),
                Lang::En => format!(
                    "Long kicks to your striker who is strong in the air ({}).",
                    f1(st_air)
                ),
            },
        );
    } else {
        keep(
            "goal_kicks",
            l(lang, "Mistura curto e longo.", "A mix of short and long.").to_string(),
        );
    }

    if ti.borrow().get("att_trans") == Some(&2) {
        set(
            "gk_speed",
            2,
            l(
                lang,
                "Contra-ataque: o GR repõe rápido.",
                "Counter-attack: the keeper distributes quickly.",
            )
            .to_string(),
        );
    } else {
        keep(
            "gk_speed",
            l(
                lang,
                "Ritmo normal de reposição.",
                "Normal distribution speed.",
            )
            .to_string(),
        );
    }

    let buildup_val = ti.borrow().get("buildup").copied();
    if buildup_val == Some(2) && st_air.is_some_and(|v| v >= 14.0) {
        set(
            "gk_target",
            4,
            l(
                lang,
                "Bola longa para a referência aérea.",
                "Long ball to the aerial target.",
            )
            .to_string(),
        );
    } else if buildup_val == Some(0)
        && avg_players(&fb, &[Attr::Pas, Attr::Fir]).is_some_and(|v| v >= 13.0)
    {
        set(
            "gk_target",
            1,
            l(
                lang,
                "Laterais bons com bola: começa por eles.",
                "Full-backs good on the ball: start through them.",
            )
            .to_string(),
        );
    } else {
        keep(
            "gk_target",
            l(lang, "Distribuição variada.", "Varied distribution.").to_string(),
        );
    }

    if inside >= 1 && wide_w == 0 {
        set(
            "support_runs",
            2,
            l(
                lang,
                "Os teus alas entram por dentro: os laterais sobrepõem por fora.",
                "Your wide players come inside: the full-backs overlap outside.",
            )
            .to_string(),
        );
    } else if wide_w >= 2 {
        set(
            "support_runs",
            0,
            l(
                lang,
                "Alas abertos: os laterais apoiam por dentro.",
                "Wide wingers: the full-backs support inside.",
            )
            .to_string(),
        );
    } else {
        keep(
            "support_runs",
            l(
                lang,
                "Apoios mistos conforme o flanco.",
                "Mixed support depending on the flank.",
            )
            .to_string(),
        );
    }

    if dri.is_some_and(|v| v >= 14.0) {
        set(
            "dribbling",
            2,
            match lang {
                Lang::Pt => format!("Atacantes com Drible/Agilidade altos ({}).", f1(dri)),
                Lang::En => format!("Attackers with high Dribbling/Agility ({}).", f1(dri)),
            },
        );
    } else if dri.is_some_and(|v| v <= 10.0) {
        set(
            "dribbling",
            0,
            match lang {
                Lang::Pt => format!("Drible fraco na frente ({}): solta a bola.", f1(dri)),
                Lang::En => format!(
                    "Weak dribbling up front ({}): release the ball early.",
                    f1(dri)
                ),
            },
        );
    } else {
        keep(
            "dribbling",
            l(lang, "Drible na média.", "Average dribbling.").to_string(),
        );
    }

    match (side_q(Side::L), side_q(Side::R)) {
        (Some(ql), Some(qr)) if (ql - qr).abs() >= 1.3 => {
            let left_stronger = ql > qr;
            set(
                "progress",
                if left_stronger { 0 } else { 3 },
                match lang {
                    Lang::Pt => format!(
                        "O teu flanco {} é mais forte ({:.1} vs {:.1}).",
                        if left_stronger { "esquerdo" } else { "direito" },
                        ql.max(qr),
                        ql.min(qr)
                    ),
                    Lang::En => format!(
                        "Your {} flank is stronger ({:.1} vs {:.1}).",
                        if left_stronger { "left" } else { "right" },
                        ql.max(qr),
                        ql.min(qr)
                    ),
                },
            );
        }
        _ => keep(
            "progress",
            l(lang, "Flancos equilibrados.", "Balanced flanks.").to_string(),
        ),
    }

    if exp.press_bias() > 0.0 && tech.is_some_and(|v| v >= 13.0) {
        set(
            "patience",
            2,
            l(
                lang,
                "Favorito e técnico: trabalha a bola até à área.",
                "Favourites and technical: work the ball into the box.",
            )
            .to_string(),
        );
    } else if exp.press_bias() < 0.0 {
        set(
            "patience",
            0,
            l(
                lang,
                "Como underdog, cruzar cedo antes da defesa adversária se organizar.",
                "As the underdog, hit early crosses before the opposition sets.",
            )
            .to_string(),
        );
    } else {
        keep(
            "patience",
            l(lang, "Paciência normal.", "Normal patience.").to_string(),
        );
    }

    if lon >= 14.5 {
        set(
            "long_shots",
            2,
            match lang {
                Lang::Pt => format!("Há quem remate bem de longe (top 3: {lon:.1})."),
                Lang::En => format!("You have good long-range shooters (top 3: {lon:.1})."),
            },
        );
    } else if lon <= 10.0 {
        set(
            "long_shots",
            0,
            match lang {
                Lang::Pt => format!("Remates de longe fracos ({lon:.1})."),
                Lang::En => format!("Weak long-range shooting ({lon:.1})."),
            },
        );
    } else {
        keep(
            "long_shots",
            l(
                lang,
                "Remates de longe na média.",
                "Average long-range shooting.",
            )
            .to_string(),
        );
    }

    let high_cross_by_air =
        st_air.is_some_and(|v| v >= 15.0 || (v >= 13.0 && v >= sq_base + 2.2));
    let high_cross_by_target = has_air_st
        && st_air.is_some_and(|v| v >= 12.5)
        && wide_q.is_some_and(|w| w >= sq_base + 0.5);
    if high_cross_by_air || high_cross_by_target {
        set(
            "crossing",
            3,
            match lang {
                Lang::Pt => format!(
                    "Avançados fortes no ar ({}): cruzamentos altos.",
                    f1(st_air)
                ),
                Lang::En => format!(
                    "Strikers strong in the air ({}): high crosses.",
                    f1(st_air)
                ),
            },
        );
    } else if st_air.is_some_and(|v| v <= 11.0)
        && att_pace.is_some_and(|v| v >= 13.0 || v >= sq_base + 1.5)
    {
        set(
            "crossing",
            0,
            l(
                lang,
                "Avançados baixos mas rápidos: cruzamentos rasteiros.",
                "Short but quick strikers: low crosses.",
            )
            .to_string(),
        );
    } else {
        keep(
            "crossing",
            l(lang, "Cruzamentos variados.", "Varied crosses.").to_string(),
        );
    }

    // ---- Out of Possession
    let press_rel = press.map(|v| v - sq_press).unwrap_or(0.0);
    if press.is_some_and(|v| v >= 13.5 || press_rel >= 1.0) && exp.press_bias() >= 0.0 {
        set(
            "loe",
            2,
            match lang {
                Lang::Pt => format!(
                    "Índice de Trabalho/Resistência/Aceleração do XI {}: aguenta pressão alta.",
                    f1(press)
                ),
                Lang::En => format!(
                    "The XI’s Work Rate/Stamina/Acceleration {}: it can sustain a high press.",
                    f1(press)
                ),
            },
        );
    } else if press.is_some_and(|v| v <= 10.5) || exp.press_bias() < 0.0 {
        let why = if press.is_some_and(|v| v <= 10.5) {
            match lang {
                Lang::Pt => format!("Pouca capacidade de pressão ({}): bloco baixo.", f1(press)),
                Lang::En => format!("Little pressing capacity ({}): low block.", f1(press)),
            }
        } else {
            l(
                lang,
                "Como underdog, bloco baixo e compacto.",
                "As the underdog, a low and compact block.",
            )
            .to_string()
        };
        set("loe", 0, why);
    } else {
        keep("loe", l(lang, "Bloco médio.", "Mid block.").to_string());
    }

    let loe_v = ti.borrow().get("loe").copied().unwrap_or(1);
    let cb_rel = cb_pace.map(|v| v - sq_pace).unwrap_or(0.0);
    if cb_pace.is_some_and(|v| v <= 10.5) {
        set(
            "dline",
            1,
            match lang {
                Lang::Pt => format!(
                    "Centrais lentos ({}): linha mais baixa para proteger as costas.",
                    f1(cb_pace)
                ),
                Lang::En => format!(
                    "Slow centre-backs ({}): a deeper line to protect the space in behind.",
                    f1(cb_pace)
                ),
            },
        );
    } else if cb_pace.is_some_and(|v| cb_rel <= -1.5 || v < 12.0) {
        let dl = if loe_v == 0 { 1 } else { 2 };
        set(
            "dline",
            dl,
            match lang {
                Lang::Pt => format!(
                    "Centrais menos rápidos do que o resto da equipa ({} vs {sq_pace:.1}): linha contida.",
                    f1(cb_pace)
                ),
                Lang::En => format!(
                    "Centre-backs slower than the rest of the team ({} vs {sq_pace:.1}): keep the line contained.",
                    f1(cb_pace)
                ),
            },
        );
    } else if cb_pace.is_some_and(|v| v >= 13.5) && loe_v == 2 {
        set(
            "dline",
            3,
            match lang {
                Lang::Pt => format!(
                    "Centrais rápidos ({}) e pressão alta: linha subida.",
                    f1(cb_pace)
                ),
                Lang::En => format!(
                    "Quick centre-backs ({}) and a high press: a high line.",
                    f1(cb_pace)
                ),
            },
        );
    } else {
        set(
            "dline",
            [1, 2, 3][loe_v.min(2)],
            l(
                lang,
                "Linha alinhada com a altura da pressão.",
                "The line matches the height of the press.",
            )
            .to_string(),
        );
    }

    if press.is_some_and(|v| v >= 14.0) {
        set(
            "trigger",
            3,
            match lang {
                Lang::Pt => format!("Muita energia no XI ({}).", f1(press)),
                Lang::En => format!("Plenty of energy in the XI ({}).", f1(press)),
            },
        );
    } else if press.is_some_and(|v| v <= 10.5) {
        set(
            "trigger",
            1,
            match lang {
                Lang::Pt => format!("Pouca energia ({}): pressiona menos.", f1(press)),
                Lang::En => format!("Little energy ({}): press less.", f1(press)),
            },
        );
    } else {
        keep(
            "trigger",
            l(lang, "Pressão normal.", "Normal pressing.").to_string(),
        );
    }

    let shapes_close = shape_gap(t) <= SHAPE_GAP_COUNTER_PRESS_MAX;
    if press.is_some_and(|v| v >= 13.0) && exp.press_bias() >= 0.0 && !shapes_close {
        set(
            "def_trans",
            1,
            l(
                lang,
                "Energia para pressionar, mas as formas com e sem bola ficam longe: counter-press chegaria tarde.",
                "Energy to press, but the in- and out-of-possession shapes are far apart: a counter-press would arrive late.",
            )
            .to_string(),
        );
    } else if press.is_some_and(|v| v >= 13.0) && exp.press_bias() >= 0.0 {
        set(
            "def_trans",
            2,
            l(
                lang,
                "Recupera a bola logo após a perda.",
                "Win the ball back straight after losing it.",
            )
            .to_string(),
        );
    } else if exp.press_bias() < 0.0 || press.is_some_and(|v| v <= 10.5) {
        set(
            "def_trans",
            0,
            l(
                lang,
                "Reagrupa primeiro: protege a organização.",
                "Regroup first: protect the shape.",
            )
            .to_string(),
        );
    } else {
        keep(
            "def_trans",
            l(
                lang,
                "Reacção equilibrada à perda.",
                "A balanced reaction to losing the ball.",
            )
            .to_string(),
        );
    }

    if def_t.is_some_and(|v| v >= 14.0) {
        set(
            "tackling",
            2,
            match lang {
                Lang::Pt => format!("Defesas fortes no desarme ({}).", f1(def_t)),
                Lang::En => format!("Defenders strong in the tackle ({}).", f1(def_t)),
            },
        );
    } else if def_t.is_some_and(|v| v <= 10.5) {
        set(
            "tackling",
            0,
            match lang {
                Lang::Pt => format!("Desarme fraco ({}): evita faltas.", f1(def_t)),
                Lang::En => format!("Weak tackling ({}): avoid fouls.", f1(def_t)),
            },
        );
    } else {
        keep(
            "tackling",
            l(lang, "Desarme normal.", "Normal tackling.").to_string(),
        );
    }

    let fb_agg = avg_players(&fb, &[Attr::Acc, Attr::Tck, Attr::Agg]);
    let dm_mc = grp(&[PosGroup::Dm, PosGroup::Mc]);
    let md_def = avg_players(&dm_mc, &[Attr::Tck, Attr::Pos, Attr::Ant]);
    match (fb_agg, md_def) {
        (Some(fa), Some(md)) if fa - md >= 1.0 => set(
            "press_trap",
            2,
            match lang {
                Lang::Pt => format!(
                    "Laterais agressivos ({}): força o jogo para fora.",
                    f1(fb_agg)
                ),
                Lang::En => format!("Aggressive full-backs ({}): force play wide.", f1(fb_agg)),
            },
        ),
        (Some(fa), Some(md)) if md - fa >= 1.0 => set(
            "press_trap",
            0,
            match lang {
                Lang::Pt => format!(
                    "Meio-campo forte a defender ({}): força o jogo para dentro.",
                    f1(md_def)
                ),
                Lang::En => format!(
                    "A midfield strong defensively ({}): force play inside.",
                    f1(md_def)
                ),
            },
        ),
        _ => keep(
            "press_trap",
            l(lang, "Sem armadilha específica.", "No specific trap.").to_string(),
        ),
    }

    if loe_v == 2 {
        set(
            "short_gk",
            1,
            l(
                lang,
                "Pressão alta: não deixes o GR adversário sair curto.",
                "High press: do not let the opposing keeper play short.",
            )
            .to_string(),
        );
    } else {
        keep(
            "short_gk",
            l(
                lang,
                "Deixa o adversário sair curto.",
                "Let the opponent play out short.",
            )
            .to_string(),
        );
    }

    keep(
        "dl_behaviour",
        l(
            lang,
            "Comportamento normal da linha.",
            "Normal line behaviour.",
        )
        .to_string(),
    );

    if cb_air.is_some_and(|v| v >= 14.0) {
        set(
            "cross_eng",
            0,
            match lang {
                Lang::Pt => format!(
                    "Centrais dominantes no ar ({}): deixa-os cruzar.",
                    f1(cb_air)
                ),
                Lang::En => format!(
                    "Centre-backs dominant in the air ({}): let them cross.",
                    f1(cb_air)
                ),
            },
        );
    } else if cb_air.is_some_and(|v| v <= 11.5) {
        set(
            "cross_eng",
            2,
            match lang {
                Lang::Pt => format!(
                    "Centrais fracos no ar ({}): impede os cruzamentos.",
                    f1(cb_air)
                ),
                Lang::En => format!(
                    "Centre-backs weak in the air ({}): stop the crosses.",
                    f1(cb_air)
                ),
            },
        );
    } else {
        keep(
            "cross_eng",
            l(
                lang,
                "Cruzamentos adversários sem tratamento especial.",
                "No special treatment for opposition crosses.",
            )
            .to_string(),
        );
    }

    // ---- Role-TI coherence reconciliation
    let ti_get = |k: &str| -> usize {
        ti.borrow()
            .get(k)
            .copied()
            .unwrap_or_else(|| ti_by_key(k).map(|d| d.def).unwrap_or(0))
    };
    let has_nn = xi
        .iter()
        .any(|x| x.ip.is_some_and(|r| matches!(r.id, "nngk" | "nncb")));
    if ti_get("buildup") == 0 && has_nn {
        set(
            "buildup",
            1,
            l(
                lang,
                "GR/central sem jogo curto: construção equilibrada em vez de forçar por trás.",
                "Keeper/centre-back avoids short play: balanced build-up instead of forcing from the back.",
            )
            .to_string(),
        );
    }
    let has_bp = xi
        .iter()
        .any(|x| x.ip.is_some_and(|r| matches!(r.id, "bpgk" | "dlp")));
    if ti_get("buildup") == 2 && has_bp && build_q.unwrap_or(0.0) >= 11.0 {
        set(
            "buildup",
            1,
            l(
                lang,
                "Construtores recuados (BPGK/DLP): construção equilibrada para não os saltar.",
                "Deep ball-players (BPGK/DLP): balanced build-up so they are not bypassed.",
            )
            .to_string(),
        );
    }
    let has_nngk = xi
        .iter()
        .any(|x| x.a.group == PosGroup::Gk && x.ip.is_some_and(|r| r.id == "nngk"));
    if ti_get("goal_kicks") == 0 && has_nngk {
        set(
            "goal_kicks",
            1,
            l(
                lang,
                "No-Nonsense GK na baliza: pontapés de baliza mistos em vez de curtos.",
                "No-Nonsense GK in goal: mixed goal kicks instead of short.",
            )
            .to_string(),
        );
    }
    if ti_get("def_trans") == 2 && ment <= Mentality::Cautious {
        let (v, why) = if exp.press_bias() < 0.0 {
            (
                0,
                l(
                    lang,
                    "Mentalidade cautelosa: reagrupar na perda em vez de counter-press.",
                    "Cautious mentality: regroup on turnover instead of counter-pressing.",
                ),
            )
        } else {
            (
                1,
                l(
                    lang,
                    "Mentalidade cautelosa: reacção equilibrada na perda em vez de counter-press.",
                    "Cautious mentality: balanced reaction on turnover instead of counter-pressing.",
                ),
            )
        };
        set("def_trans", v, why.to_string());
    }
    if ti_get("loe") == 2 && ti_get("dline") < 2 {
        if cb_pace.is_some_and(|v| v > 10.5) {
            set(
                "dline",
                2,
                l(
                    lang,
                    "Pressão alta exige linha padrão para evitar espaço excessivo entre sectores.",
                    "High press requires a standard line to avoid an excessive gap between units.",
                )
                .to_string(),
            );
        } else {
            set(
                "loe",
                1,
                l(
                    lang,
                    "Centrais lentos protegem a profundidade: bloco médio para manter as linhas juntas.",
                    "Slow centre-backs protect the depth: mid block to keep the lines compact.",
                )
                .to_string(),
            );
            if ti_get("short_gk") == 1 {
                set(
                    "short_gk",
                    0,
                    l(
                        lang,
                        "Bloco médio: deixa o adversário sair curto.",
                        "Mid block: let the opponent play out short.",
                    )
                    .to_string(),
                );
            }
        }
    }

    if ti_get("att_trans") == 2 && att_pace.unwrap_or(0.0) < 12.5 {
        set(
            "att_trans",
            1,
            l(
                lang,
                "Sem velocidade suficiente na frente para contra-atacar sempre: transição equilibrada.",
                "Not enough pace up front to always counter-attack: balanced transition.",
            )
            .to_string(),
        );
    }

    // Keep tactical complexity within the XI's tactical IQ cap (matching audit.rs)
    let xi_ps: Vec<&Player> = xi.iter().map(|x| x.p).collect();
    if xi_ps.len() >= 8 {
        let iq = avg_players(
            &xi_ps,
            &[
                Attr::Dec,
                Attr::Ant,
                Attr::Tea,
                Attr::Pos,
                Attr::Otb,
                Attr::Cnt,
            ],
        );
        let cap = match iq {
            Some(v) if v < 10.0 => 6.0_f32,
            Some(v) if v < 12.0 => 9.0_f32,
            Some(v) if v < 14.0 => 12.0_f32,
            Some(_) => 16.0_f32,
            None => 6.0_f32,
        };
        let mut probe = t.clone();
        probe.ment = ment;
        probe.ti = ti.borrow().clone();
        if complexity_of(&probe, lang).cx > cap {
            const TRIM_ORDER: &[&str] = &[
                "timewaste",
                "gk_speed",
                "gk_target",
                "set_pieces",
                "patience",
                "support_runs",
                "dribbling",
                "long_shots",
                "creative",
                "reception",
                "progress",
                "width",
                "cross_eng",
                "tempo",
                "goal_kicks",
                "tackling",
                "press_trap",
            ];
            for &k in TRIM_ORDER {
                if complexity_of(&probe, lang).cx <= cap {
                    break;
                }
                if probe.ti.remove(k).is_some() {
                    if let Some(d) = ti_by_key(k) {
                        set(
                            k,
                            d.def,
                            l(
                                lang,
                                "Mantida neutra para não ultrapassar a complexidade que este XI aguenta.",
                                "Kept neutral so tactical complexity stays within what this XI can handle.",
                            )
                            .to_string(),
                        );
                    }
                }
            }
        }
    }

    GeneratedTis {
        ti: ti.into_inner(),
        reasons: reasons.into_inner(),
        ment,
        ment_why,
    }
}

// ============================================================================
// Conservative Limitation- & Need-Aware Player Instructions
// ============================================================================

fn assign_limitation_pis(t: &mut Tactic, players: &[Player]) {
    for s in &mut t.slots {
        s.pis.clear();
    }
    let pm: HashMap<&str, &Player> = players.iter().map(|p| (p.id.as_str(), p)).collect();
    let sq_base = squad_baseline(players);
    let loe = ti_val(t, "loe");
    let trigger = ti_val(t, "trigger");

    struct SlotInfo<'a> {
        idx: usize,
        p: &'a Player,
        a: SlotMeta,
        ip: &'static Role,
        oop: &'static Role,
    }
    let infos: Vec<SlotInfo<'_>> = t
        .slots
        .iter()
        .enumerate()
        .filter_map(|(idx, s)| {
            let p = s.pid.as_deref().and_then(|id| pm.get(id).copied())?;
            let a = slot_info(&t.ip_form, &s.ip_code)?;
            let ip = role_by_id(&s.ip)?;
            let oop = role_by_id(&s.oop)?;
            Some(SlotInfo { idx, p, a, ip, oop })
        })
        .collect();

    let mut total_pis = 0usize;
    let try_add = |slots: &mut [crate::types::SlotAssignment],
                   idx: usize,
                   group: PosGroup,
                   pi: &str,
                   total: &mut usize|
     -> bool {
        if *total >= 6 || slots[idx].pis.len() >= 2 || !pi_allowed(pi, group) {
            return false;
        }
        let existing = &slots[idx].pis;
        if existing.iter().any(|e| e == pi) {
            return false;
        }
        let conflicts = pi_conflicts(pi);
        if existing.iter().any(|e| conflicts.contains(&e.as_str())) {
            return false;
        }
        slots[idx].pis.push(pi.to_string());
        *total += 1;
        true
    };

    // 1. "Hold position": rest-defence shortage (< 3 outfield Rd/ToCb) or slow Dm/DLr/WbLr
    let rd_count = infos
        .iter()
        .filter(|x| {
            x.a.group != PosGroup::Gk
                && (x.ip.has_tag(RoleTag::Rd) || x.ip.has_tag(RoleTag::ToCb))
        })
        .count();
    if rd_count < 3 {
        let holder = infos
            .iter()
            .filter(|x| {
                matches!(
                    x.a.group,
                    PosGroup::Dm | PosGroup::Mc | PosGroup::DLr | PosGroup::WbLr
                ) && !x.ip.has_tag(RoleTag::Adv)
                    && !x.ip.has_tag(RoleTag::Rd)
                    && !x.ip.has_tag(RoleTag::ToCb)
            })
            .min_by(|a, b| a.a.y.total_cmp(&b.a.y))
            .or_else(|| {
                infos
                    .iter()
                    .filter(|x| {
                        matches!(
                            x.a.group,
                            PosGroup::Dm | PosGroup::Mc | PosGroup::DLr | PosGroup::WbLr
                        ) && !x.ip.has_tag(RoleTag::Adv)
                    })
                    .min_by(|a, b| a.a.y.total_cmp(&b.a.y))
            });
        if let Some(h) = holder {
            try_add(&mut t.slots, h.idx, h.a.group, "Hold position", &mut total_pis);
        }
    }
    for x in &infos {
        if matches!(x.a.group, PosGroup::Dm | PosGroup::DLr | PosGroup::WbLr)
            && !x.ip.has_tag(RoleTag::Adv)
            && !x.ip.has_tag(RoleTag::Run)
        {
            if let (Some(pac), Some(acc)) = (x.p.attr(Attr::Pac), x.p.attr(Attr::Acc)) {
                if (pac + acc) as f64 <= 19.0 {
                    try_add(&mut t.slots, x.idx, x.a.group, "Hold position", &mut total_pis);
                }
            }
        }
    }

    // 2. "Stay wider": flank with 0 RoleTag::W IP roles
    let wide_side = |a: &SlotMeta| -> Side {
        if a.side != Side::C {
            a.side
        } else if a.x < 50.0 {
            Side::L
        } else {
            Side::R
        }
    };
    for side in [Side::L, Side::R] {
        let has_w = infos
            .iter()
            .any(|x| x.ip.has_tag(RoleTag::W) && wide_side(&x.a) == side);
        if !has_w {
            let cand = infos
                .iter()
                .filter(|x| {
                    x.a.side == side
                        && matches!(
                            x.a.group,
                            PosGroup::DLr | PosGroup::WbLr | PosGroup::MLr | PosGroup::AmLr
                        )
                })
                .max_by(|a, b| {
                    let a_non_in = !a.ip.has_tag(RoleTag::In);
                    let b_non_in = !b.ip.has_tag(RoleTag::In);
                    a_non_in
                        .cmp(&b_non_in)
                        .then_with(|| a.a.y.total_cmp(&b.a.y))
                });
            if let Some(c) = cand {
                try_add(&mut t.slots, c.idx, c.a.group, "Stay wider", &mut total_pis);
            }
        }
    }

    // 3. "Cross from byline" / "Cross from deep": aerial target ST + quality wide crosser
    let st_ps: Vec<&Player> = infos
        .iter()
        .filter(|x| x.a.group == PosGroup::St)
        .map(|x| x.p)
        .collect();
    let st_air = avg_players(&st_ps, &[Attr::Hea, Attr::Jum, Attr::Str]);
    let has_aerial_st = st_air.is_some_and(|v| v >= 12.5)
        || infos
            .iter()
            .any(|x| x.a.group == PosGroup::St && x.ip.has_tag(RoleTag::Air));
    if has_aerial_st {
        for x in &infos {
            if matches!(
                x.a.group,
                PosGroup::DLr | PosGroup::WbLr | PosGroup::MLr | PosGroup::AmLr
            ) {
                if let Some(cro) = x.p.attr(Attr::Cro) {
                    if (cro as f64) >= 12.0 && (cro as f64) >= sq_base + 1.5 {
                        let pace =
                            (x.p.attr(Attr::Pac).unwrap_or(0.0) + x.p.attr(Attr::Acc).unwrap_or(0.0))
                                as f64;
                        let pi = if pace >= 25.0 {
                            "Cross from byline"
                        } else {
                            "Cross from deep"
                        };
                        try_add(&mut t.slots, x.idx, x.a.group, pi, &mut total_pis);
                    }
                }
            }
        }
    }

    // 4. "Move into channels": target/drop ST paired with quicker non-target ST
    let has_target_st = infos.iter().any(|x| {
        x.a.group == PosGroup::St && (x.ip.has_tag(RoleTag::Air) || x.ip.has_tag(RoleTag::Drop))
    });
    if has_target_st {
        for x in &infos {
            if x.a.group == PosGroup::St
                && !x.ip.has_tag(RoleTag::Air)
                && !x.ip.has_tag(RoleTag::Drop)
            {
                let pace =
                    (x.p.attr(Attr::Pac).unwrap_or(0.0) + x.p.attr(Attr::Acc).unwrap_or(0.0)) as f64;
                if pace >= 23.0 {
                    try_add(
                        &mut t.slots,
                        x.idx,
                        x.a.group,
                        "Move into channels",
                        &mut total_pis,
                    );
                }
            }
        }
    }

    // 5. "Take fewer risks": deep/defensive non-creator starter weak in Passing & Composure
    for x in &infos {
        if matches!(
            x.a.group,
            PosGroup::Dc | PosGroup::Dm | PosGroup::DLr | PosGroup::WbLr
        ) && !x.ip.has_tag(RoleTag::Cr)
            && !x.ip.has_tag(RoleTag::Adv)
        {
            if let (Some(pas), Some(cmp)) = (x.p.attr(Attr::Pas), x.p.attr(Attr::Cmp)) {
                let pc = (pas as f64 + cmp as f64) / 2.0;
                if pc <= 9.0 && pc <= sq_base - 1.0 {
                    try_add(
                        &mut t.slots,
                        x.idx,
                        x.a.group,
                        "Take fewer risks",
                        &mut total_pis,
                    );
                }
            }
        }
    }

    // 6. "Press less": high/standard press + low-stamina non-GK/non-DC starter without Hp
    if loe >= 1 || trigger >= 2 {
        for x in &infos {
            if !matches!(x.a.group, PosGroup::Gk | PosGroup::Dc)
                && !x.oop.has_tag(RoleTag::Hp)
                && !x.ip.has_tag(RoleTag::Hp)
            {
                if let Some(sta) = x.p.attr(Attr::Sta) {
                    if (sta as f64) <= 8.5 && (sta as f64) <= sq_base - 1.5 {
                        try_add(&mut t.slots, x.idx, x.a.group, "Press less", &mut total_pis);
                    }
                }
            }
        }
    }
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
    fn filter_generator_squad_excludes_foreign_and_optional_loans() {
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

        // Keeping loaned-in players still excludes loaned-out & foreign-club rows.
        let (kept, excluded) = filter_generator_squad(&squad, Some("My FC"), false);
        let ids: Vec<&str> = kept.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["own1", "own2", "own3", "loan_in"]);
        assert_eq!(excluded, 2);

        // Excluding loans removes loaned-in players too.
        let (kept, excluded) = filter_generator_squad(&squad, Some("My FC"), true);
        let ids: Vec<&str> = kept.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["own1", "own2", "own3"]);
        assert_eq!(excluded, 3);

        // Short-name mismatch (e.g. FM bridge vs full save name) never wipes the squad.
        let (kept, excluded) = filter_generator_squad(&squad, Some("My Short Name"), false);
        assert_eq!(kept.len(), squad.len());
        assert_eq!(excluded, 0);
    }
}
