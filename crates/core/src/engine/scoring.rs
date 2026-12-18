//! Player suitability scoring, tactic complexity, template suggestions, and training plans.

use crate::data::me_weights::me_weights_for;
use crate::data::roles::{role_by_id, roles_for};
use crate::data::tactics_data::{
    slot_info, style_profile, ti_val, TEAM_INSTRUCTIONS, TEMPLATES,
};
use crate::engine::audit::audit_tactic;
use crate::engine::hungarian::{auto_pick_xi, tactic_from_template};
use crate::types::{
    Attr, AttrLookup, AuditCat, AuditReport, ComplexityReport, Lang, Phase, Player, PosGroup,
    Role, RoleCandidate, RoleFit, RoleTag, Severity, Side, SlotAssignment, SlotMeta, Tactic,
    TacticSuggestion, TacticSuggestionSlot, TrainingAreaPriority, TrainingIndiv, TrainingPlan,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU8, Ordering};

/// How `role_score` rates a player for a role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FitMode {
    /// Plain weighted attribute average (key x2, preferred x1).
    #[default]
    Pure,
    /// Pure average plus the FM27 match-engine bonus (Pace/Acceleration etc. weigh more).
    Me,
}

static FIT_MODE: AtomicU8 = AtomicU8::new(0);

/// Sets the process-wide mode used by `role_score` (called by the app on load and on settings change).
pub fn set_fit_mode(mode: FitMode) {
    FIT_MODE.store(mode as u8, Ordering::Relaxed);
}

/// Current process-wide mode used by `role_score`.
pub fn fit_mode() -> FitMode {
    match FIT_MODE.load(Ordering::Relaxed) {
        1 => FitMode::Me,
        _ => FitMode::Pure,
    }
}

/// Weighted role suitability score (0..=100) and attribute coverage (0.0..=1.0), honouring the global
/// [`fit_mode`]. Key attributes carry weight 2; preferred attributes carry weight 1. `group` is the
/// position group the role is played from; it selects the match-engine weights.
pub fn role_score(p: &impl AttrLookup, role: &Role, group: PosGroup) -> Option<RoleFit> {
    role_score_with(p, role, group, fit_mode())
}

/// FM27 match-engine bonus in score points (web `scoreRoleFit`): a weighted average of the match-engine
/// attributes (ME weight x role relevance 1.35 key / 1.1 preferred / 0.75 other), mapped from
/// `[12 - 8, 12 + 8]` to `[-12, +12]`. Missing attributes are skipped; 0 when none are known.
fn me_bonus(p: &impl AttrLookup, role: &Role, group: PosGroup) -> f32 {
    let mut num = 0.0_f32;
    let mut den = 0.0_f32;
    for spec in me_weights_for(group) {
        let Some(v) = p.attr(spec.attr) else { continue };
        let relevance = if role.key.contains(&spec.attr) {
            1.35
        } else if role.pref.contains(&spec.attr) {
            1.1
        } else {
            0.75
        };
        let w = spec.weight * relevance;
        num += spec.curve.apply(v.clamp(1.0, 20.0)) * w;
        den += w;
    }
    if den == 0.0 {
        return 0.0;
    }
    ((num / den - 12.0) / 8.0) * 12.0
}

/// Deterministic role fit for an explicit [`FitMode`]. `Pure` is the plain weighted average; `Me` adds the
/// FM27 match-engine bonus before rounding. The score is clamped to 0..=100.
pub fn role_score_with(
    p: &impl AttrLookup,
    role: &Role,
    group: PosGroup,
    mode: FitMode,
) -> Option<RoleFit> {
    let mut sum = 0.0_f32;
    let mut weight = 0.0_f32;
    let mut have = 0_usize;
    let mut tot = 0_usize;

    for &k in role.key {
        tot += 1;
        if let Some(v) = p.attr(k) {
            sum += v * 2.0;
            weight += 2.0;
            have += 1;
        }
    }
    for &k in role.pref {
        tot += 1;
        if let Some(v) = p.attr(k) {
            sum += v;
            weight += 1.0;
            have += 1;
        }
    }
    if weight == 0.0 {
        return None;
    }
    let avg = sum / weight;
    let mut raw = ((avg - 1.0) / 19.0) * 100.0;
    if mode == FitMode::Me {
        raw += me_bonus(p, role, group);
    }
    let score = raw.clamp(0.0, 100.0).round() as u8;
    let coverage = if tot > 0 {
        have as f32 / tot as f32
    } else {
        0.0
    };
    Some(RoleFit { score, coverage })
}

fn adjacent_groups(group: PosGroup) -> &'static [PosGroup] {
    match group {
        PosGroup::Dm => &[PosGroup::Mc, PosGroup::Dc],
        PosGroup::Mc => &[PosGroup::Dm, PosGroup::Amc],
        PosGroup::Amc => &[PosGroup::Mc, PosGroup::St],
        PosGroup::St => &[PosGroup::Amc],
        PosGroup::MLr => &[PosGroup::AmLr, PosGroup::WbLr],
        PosGroup::AmLr => &[PosGroup::MLr, PosGroup::St],
        PosGroup::DLr => &[PosGroup::WbLr, PosGroup::Dc],
        PosGroup::WbLr => &[PosGroup::DLr, PosGroup::MLr],
        PosGroup::Dc => &[PosGroup::Dm, PosGroup::DLr],
        PosGroup::Gk => &[],
    }
}

/// Positional familiarity multiplier (1.0 natural, 0.9 wrong flank, 0.82 adjacent, 0.6 out of position, 0.1 GK mismatch).
pub fn pos_factor(p: &impl AttrLookup, group: PosGroup, side: Side) -> f32 {
    if !p.has_any_pos() {
        return 1.0;
    }
    let is_gk = p.has_pos_group(PosGroup::Gk);
    if group == PosGroup::Gk {
        return if is_gk { 1.0 } else { 0.1 };
    }
    if p.is_only_gk() {
        return 0.1;
    }
    if p.has_pos_group(group) {
        if matches!(side, Side::L | Side::R) && group.is_wide_group() {
            return if p.has_pos_side(group, side) {
                1.0
            } else {
                0.9
            };
        }
        return 1.0;
    }
    if adjacent_groups(group)
        .iter()
        .any(|&g| p.has_pos_group(g))
    {
        return 0.82;
    }
    0.6
}

/// FM27 tests of a position rating of 1 (DeliciousFM: league points per season; harvestgreen22:
/// win-rate points; Dec 2026): wrong out of possession only costs 0.3–0.6, wrong in possession only
/// 2–3, wrong in both 5–6. As shares of the both-wrong loss that is ~10% and ~45%.
///
/// Share of the both-wrong loss paid when only the in-possession position is wrong; a natural
/// out-of-possession position softens the loss, a wrong one brings it to the full loss.
const IP_ONLY_SHARE: f32 = 0.5;
/// Share of the both-wrong loss paid when only the out-of-possession position is wrong.
const OOP_ONLY_SHARE: f32 = 0.1;
/// Familiarity loss of a plainly wrong position (`pos_factor` 0.6): the "wrong" reference.
const WRONG_LOSS: f32 = 0.4;

/// Positional familiarity for a slot that plays `ip` in possession and `oop` out of possession.
pub fn slot_pos_factor(p: &impl AttrLookup, ip: (PosGroup, Side), oop: (PosGroup, Side)) -> f32 {
    let ip_loss = 1.0 - pos_factor(p, ip.0, ip.1);
    let oop_loss = 1.0 - pos_factor(p, oop.0, oop.1);
    let oop_wrong = (oop_loss / WRONG_LOSS).min(1.0);
    1.0 - ip_loss * (IP_ONLY_SHARE + (1.0 - IP_ONLY_SHARE) * oop_wrong) - OOP_ONLY_SHARE * oop_loss
}

/// Preferred-foot multiplier for wide slots (inverted roles prefer opposite foot, wide roles prefer same foot).
pub fn foot_factor(p: &impl AttrLookup, slot: &SlotMeta, role: &Role) -> f32 {
    if !slot.group.is_wide_group() || !matches!(slot.side, Side::L | Side::R) {
        return 1.0;
    }
    let Some(foot) = p.foot_side() else {
        return 1.0;
    };
    let Some(foot_side) = foot.as_side() else {
        return 1.0;
    };
    let inside = role.has_tag(RoleTag::In);
    let wide = role.has_tag(RoleTag::W);
    if inside && foot_side == slot.side {
        return 0.92;
    }
    if wide && !inside && foot_side != slot.side {
        return 0.95;
    }
    1.0
}

/// Combined IP (55%) + OOP (45%) suitability score for a player in a specific tactical slot (0..=100).
pub fn slot_score(p: &impl AttrLookup, t: &Tactic, slot: &SlotAssignment) -> u8 {
    let (Some(a), Some(b)) = (
        slot_info(&t.ip_form, &slot.ip_code),
        slot_info(&t.oop_form, &slot.oop_code),
    ) else {
        return 0;
    };
    let ip_role = role_by_id(&slot.ip);
    let oop_role = role_by_id(&slot.oop);
    let ri = ip_role.and_then(|r| role_score(p, r, a.group));
    let ro = oop_role.and_then(|r| role_score(p, r, b.group));
    let base = match (ri, ro) {
        (Some(i), Some(o)) => i.score as f32 * 0.55 + o.score as f32 * 0.45,
        (Some(i), None) => i.score as f32,
        (None, Some(o)) => o.score as f32,
        (None, None) => return 0,
    };
    let pf = slot_pos_factor(p, (a.group, a.side), (b.group, b.side));
    let ff = ip_role.map(|r| foot_factor(p, &a, r)).unwrap_or(1.0);
    (base * pf * ff).round().clamp(0.0, 100.0) as u8
}

/// Rank the top `n` roles in `group`/`phase` for a player.
pub fn best_roles_for_player(
    p: &impl AttrLookup,
    group: PosGroup,
    phase: Phase,
    code: Option<&str>,
    wide_cb: bool,
    n: usize,
) -> Vec<RoleCandidate> {
    let mut ranked: Vec<RoleCandidate> = roles_for(group, phase, code, wide_cb)
        .into_iter()
        .map(|r| RoleCandidate {
            role_id: r.id,
            score: role_score(p, r, group).map(|rf| rf.score).unwrap_or(0),
        })
        .collect();
    ranked.sort_by_key(|a| std::cmp::Reverse(a.score));
    ranked.truncate(n);
    ranked
}

/// Mean value of `keys` across all provided players (ignoring missing attributes).
pub fn avg_attr(players: &[&Player], keys: &[Attr]) -> Option<f32> {
    let mut sum = 0.0_f32;
    let mut count = 0_usize;
    for p in players {
        for &k in keys {
            if let Some(v) = p.attr(k) {
                sum += v;
                count += 1;
            }
        }
    }
    (count > 0).then(|| sum / count as f32)
}

/// Compute tactical complexity score, level label, and contributing parts.
pub fn complexity_of(t: &Tactic, lang: Lang) -> ComplexityReport {
    let mut cx = 0.0_f32;
    let mut parts: Vec<(String, f32)> = Vec::new();

    for d in &TEAM_INSTRUCTIONS {
        let v = ti_val(t, d.key);
        if v != d.def {
            let steps = v.abs_diff(d.def) as f32;
            let c = steps * d.cx;
            cx += c;
            let opt = d.opts.get(v).copied().unwrap_or("");
            parts.push((format!("{}: {opt}", d.name), c));
        }
    }

    for s in &t.slots {
        if let Some(r) = role_by_id(&s.ip) {
            if matches!(r.id, "fr" | "ocb" | "acb" | "f9") {
                cx += 1.0;
                parts.push((
                    format!("{}{}", lang.pick("Papel exigente: ", "Demanding role: "), r.name),
                    1.0,
                ));
            }
        }
        if !s.pis.is_empty() {
            let c = s.pis.len() as f32 * 0.5;
            cx += c;
            let label = match lang {
                Lang::Pt => format!("{} instrução(ões) individuais ({})", s.pis.len(), s.ip_code),
                Lang::En => format!("{} player instruction(s) ({})", s.pis.len(), s.ip_code),
            };
            parts.push((label, c));
        }
    }

    if t.ois > 0 {
        let c = t.ois as f32 * 0.5;
        cx += c;
        let label = match lang {
            Lang::Pt => format!("{} instruções de adversário", t.ois),
            Lang::En => format!("{} opposition instructions", t.ois),
        };
        parts.push((label, c));
    }

    let level = if cx <= 6.0 {
        lang.pick("Baixa", "Low")
    } else if cx <= 12.0 {
        lang.pick("Média", "Medium")
    } else {
        lang.pick("Alta", "High")
    }
    .to_string();

    ComplexityReport {
        cx: (cx * 10.0).round() / 10.0,
        level,
        parts,
    }
}

/// Evaluate how well the squad's top 16 players match a named style profile (0..=100).
pub fn style_fit(players: &[Player], style_id: &str) -> u8 {
    let Some(profile) = style_profile(style_id) else {
        return 50;
    };
    let mut ranked: Vec<&Player> = players.iter().collect();
    ranked.sort_by(|a, b| {
        let va = avg_attr(&[*a], &Attr::ALL).unwrap_or(0.0);
        let vb = avg_attr(&[*b], &Attr::ALL).unwrap_or(0.0);
        vb.total_cmp(&va)
    });
    ranked.truncate(16);
    match avg_attr(&ranked, profile.attrs) {
        Some(v) => (((v - 1.0) / 19.0) * 100.0).clamp(0.0, 100.0).round() as u8,
        None => 50,
    }
}

/// Rank all 8 built-in templates for a given squad (`>= 11` players).
pub fn suggest_tactics(players: &[Player], lang: Lang) -> Vec<TacticSuggestion> {
    if players.len() < 11 {
        return Vec::new();
    }
    let pmap: HashMap<&str, &Player> = players.iter().map(|p| (p.id.as_str(), p)).collect();

    let mut out: Vec<TacticSuggestion> = TEMPLATES
        .iter()
        .map(|tp| {
            let mut t = tactic_from_template(tp);
            auto_pick_xi(&mut t, players);

            let xi: Vec<TacticSuggestionSlot> = t
                .slots
                .iter()
                .map(|s| {
                    let p = s.pid.as_deref().and_then(|id| pmap.get(id).copied());
                    let sc = p.map(|pl| slot_score(pl, &t, s)).unwrap_or(0);
                    TacticSuggestionSlot {
                        ip_code: s.ip_code.clone(),
                        ip_role: s.ip.clone(),
                        player_id: p.map(|pl| pl.id.clone()),
                        player_name: p.map(|pl| pl.name.clone()),
                        score: sc,
                    }
                })
                .collect();

            let xi_avg = if xi.is_empty() {
                0
            } else {
                (xi.iter().map(|x| x.score as f32).sum::<f32>() / xi.len() as f32).round() as u8
            };

            let used: HashSet<&str> = t.slots.iter().filter_map(|s| s.pid.as_deref()).collect();
            let bench: Vec<&Player> = players
                .iter()
                .filter(|p| !used.contains(p.id.as_str()))
                .collect();
            let depth = if t.slots.is_empty() {
                0
            } else {
                let sum: f32 = t
                    .slots
                    .iter()
                    .map(|s| {
                        bench
                            .iter()
                            .map(|p| slot_score(*p, &t, s))
                            .max()
                            .unwrap_or(0) as f32
                    })
                    .sum();
                (sum / t.slots.len() as f32).round() as u8
            };

            let fit = style_fit(players, tp.style);
            let audit = audit_tactic(&t, players, lang);
            let total = (xi_avg as f32 * 0.55
                + fit as f32 * 0.20
                + depth as f32 * 0.15
                + audit.overall as f32 * 0.10)
                .round()
                .clamp(0.0, 100.0) as u8;

            let mut weakest = xi.clone();
            weakest.sort_by_key(|x| x.score);
            weakest.truncate(2);

            let mut strongest = xi;
            strongest.sort_by_key(|a| std::cmp::Reverse(a.score));
            strongest.truncate(3);

            TacticSuggestion {
                template_id: tp.id,
                tactic: t,
                xi_avg,
                depth,
                fit,
                audit,
                total,
                weakest,
                strongest,
            }
        })
        .collect();

    out.sort_by_key(|a| std::cmp::Reverse(a.total));
    out
}

/// Build a training priority plan (team tactical understanding areas, individual focuses, mentoring, cohesion).
pub fn training_plan(
    t: &Tactic,
    players: &[Player],
    audit: &AuditReport,
    lang: Lang,
) -> TrainingPlan {
    let mut areas: Vec<TrainingAreaPriority> = Vec::new();
    let mut push = |key: &'static str, why: String, weight: usize| {
        if let Some(existing) = areas.iter_mut().find(|a| a.key == key) {
            existing.weight += weight;
            existing.why.push(why);
        } else {
            areas.push(TrainingAreaPriority {
                key,
                weight,
                why: vec![why],
            });
        }
    };

    // Base value per area from Fm-Match-Lab studies 24–25 (FMPortugal, Zergos v5): letting In
    // Possession Shape or Pressing Trap drop costs ~3 points a season each, Line of Engagement ~2
    // (nothing above 85%), the other five at most ~1. Both strengthen Anticipation.
    push(
        "ip_shape",
        lang.pick(
            "Vale ~3 pontos por época nos testes FM27: a área mais valiosa, com a Armadilha de Pressão.",
            "Worth ~3 points a season in FM27 tests: the most valuable area, with Pressing Trap.",
        )
        .to_string(),
        3,
    );
    push(
        "trap",
        lang.pick(
            "Vale ~3 pontos por época nos testes FM27 (Fm-Match-Lab): a área mais valiosa, com a Organização com Bola.",
            "Worth ~3 points a season in FM27 tests (Fm-Match-Lab): the most valuable area, with In Possession Shape.",
        )
        .to_string(),
        3,
    );
    push(
        "loe",
        lang.pick(
            "Vale ~2 pontos por época nos testes FM27; acima de 85% não acrescenta nada.",
            "Worth ~2 points a season in FM27 tests; nothing gained above 85%.",
        )
        .to_string(),
        2,
    );
    push(
        "oop_shape",
        lang.pick(
            "Base de qualquer tática (formação OOP); vale até ~1 ponto por época nos testes FM27.",
            "The base of any tactic (out-of-possession shape); worth up to ~1 point a season in FM27 tests.",
        )
        .to_string(),
        1,
    );

    let v = |k: &str| ti_val(t, k);
    let d = |k: &str| {
        crate::data::tactics_data::ti_by_key(k)
            .map(|x| x.def)
            .unwrap_or(0)
    };

    if v("passing") != d("passing") || v("reception") != d("reception") || v("tempo") != d("tempo")
    {
        push(
            "passing",
            lang.pick(
                "Estilo de passe fora do default.",
                "Passing style set away from the default.",
            )
            .to_string(),
            2,
        );
    }
    if v("buildup") != d("buildup")
        || v("goal_kicks") != d("goal_kicks")
        || v("gk_target") != d("gk_target")
    {
        push(
            "buildup",
            lang.pick(
                "Instruções de construção definidas.",
                "Build-up instructions set.",
            )
            .to_string(),
            2,
        );
    }
    if v("patience") != d("patience")
        || v("crossing") != d("crossing")
        || v("long_shots") != d("long_shots")
        || v("dribbling") != d("dribbling")
    {
        push(
            "chance",
            lang.pick(
                "Instruções de último terço definidas.",
                "Final-third instructions set.",
            )
            .to_string(),
            2,
        );
    }
    if v("trigger") != d("trigger") {
        push(
            "trigger",
            lang.pick(
                "Trigger Press fora do default.",
                "Trigger Press set away from the default.",
            )
            .to_string(),
            2 + v("trigger").abs_diff(d("trigger")),
        );
    }
    if v("press_trap") != d("press_trap") {
        push(
            "trap",
            lang.pick("Pressing Trap definida.", "Pressing Trap set.")
                .to_string(),
            2,
        );
    }
    if v("loe") != d("loe") {
        push(
            "loe",
            lang.pick(
                "Line of Engagement fora do default.",
                "Line of Engagement set away from the default.",
            )
            .to_string(),
            1 + v("loe").abs_diff(d("loe")),
        );
    }

    for f in audit
        .findings
        .iter()
        .filter(|f| matches!(f.sev, Severity::Crit | Severity::Warn))
    {
        let msg = format!(
            "{}{}",
            lang.pick("Problema detectado: ", "Problem found: "),
            f.title
        );
        if f.cat == AuditCat::Oop {
            push("oop_shape", msg, 1);
        } else if f.cat == AuditCat::Ip {
            push("ip_shape", msg, 1);
        }
    }

    areas.sort_by_key(|a| std::cmp::Reverse(a.weight));

    let pmap: HashMap<&str, &Player> = players.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut indiv = Vec::new();
    for s in &t.slots {
        let Some(p) = s.pid.as_deref().and_then(|id| pmap.get(id).copied()) else {
            continue;
        };
        let (Some(ri), Some(ro)) = (role_by_id(&s.ip), role_by_id(&s.oop)) else {
            continue;
        };
        let (Some(ia), Some(oa)) = (
            slot_info(&t.ip_form, &s.ip_code),
            slot_info(&t.oop_form, &s.oop_code),
        ) else {
            continue;
        };
        let si = role_score(p, ri, ia.group).map(|rf| rf.score).unwrap_or(0);
        let so = role_score(p, ro, oa.group).map(|rf| rf.score).unwrap_or(0);
        let focus_role = if si <= so { ri } else { ro };

        let mut seen_attr = HashSet::new();
        let mut keys: Vec<(Attr, f32)> = ri
            .key
            .iter()
            .chain(ro.key.iter())
            .copied()
            .filter(|k| seen_attr.insert(*k))
            .filter_map(|k| p.attr(k).map(|val| (k, val)))
            .collect();
        keys.sort_by(|a, b| a.1.total_cmp(&b.1));
        keys.truncate(2);
        let weak = keys
            .into_iter()
            .map(|(k, val)| (k, val.round().clamp(0.0, 20.0) as u8))
            .collect();

        indiv.push(TrainingIndiv {
            player_id: p.id.clone(),
            player_name: p.name.clone(),
            slot: s.ip_code.clone(),
            role_id: focus_role.id,
            si,
            so,
            weak,
        });
    }

    let mentors: Vec<String> = players
        .iter()
        .filter(|p| p.attr(Attr::Det).unwrap_or(0.0) >= 15.0 && p.age.unwrap_or(0.0) >= 26.0)
        .map(|p| p.name.clone())
        .collect();

    let youth: Vec<String> = players
        .iter()
        .filter(|p| p.age.is_some_and(|age| age <= 21.0))
        .map(|p| p.name.clone())
        .collect();

    let cap = if audit.cap > 0.0 { audit.cap } else { 12.0 };
    let cohesion = audit.complexity.cx > cap;

    TrainingPlan {
        areas,
        indiv,
        mentors,
        youth,
        cohesion,
    }
}

#[cfg(test)]
mod fit_mode_tests {
    use super::*;
    use crate::data::roles::ROLES;

    fn pace_role() -> &'static Role {
        ROLES
            .iter()
            .find(|r| !r.groups.contains(&PosGroup::Gk) && r.key.contains(&Attr::Pac))
            .expect("a pace-keyed outfield role exists")
    }

    fn player_with(role: &Role, base: f32, pace: f32) -> Player {
        let mut p = Player::default();
        for &k in role.key.iter().chain(role.pref) {
            p.a.insert(k, base);
        }
        p.a.insert(Attr::Pac, pace);
        p.a.insert(Attr::Acc, pace);
        p
    }

    #[test]
    fn role_score_pure_matches_legacy_formula() {
        let role = pace_role();
        let p = player_with(role, 13.0, 15.0);
        let (mut sum, mut w) = (0.0_f32, 0.0_f32);
        for &k in role.key {
            sum += p.a[&k] * 2.0;
            w += 2.0;
        }
        for &k in role.pref {
            sum += p.a[&k];
            w += 1.0;
        }
        let legacy = (((sum / w - 1.0) / 19.0) * 100.0).clamp(0.0, 100.0).round() as u8;
        assert_eq!(
            role_score_with(&p, role, role.groups[0], FitMode::Pure)
                .unwrap()
                .score,
            legacy
        );
    }

    #[test]
    fn role_score_me_rewards_pace_more_than_pure() {
        let role = pace_role();
        let fast = player_with(role, 12.0, 18.0);
        let slow = player_with(role, 12.0, 8.0);
        let gap = |m| {
            let f = role_score_with(&fast, role, role.groups[0], m)
                .unwrap()
                .score;
            let s = role_score_with(&slow, role, role.groups[0], m)
                .unwrap()
                .score;
            f as i32 - s as i32
        };
        assert!(gap(FitMode::Pure) > 0);
        assert!(gap(FitMode::Me) > gap(FitMode::Pure));
    }

    #[test]
    fn role_score_me_uses_the_group_the_role_is_played_from() {
        let chm = ROLES.iter().find(|r| r.id == "chm").unwrap();
        let mut p = Player::default();
        for spec in me_weights_for(PosGroup::Mc).chain(me_weights_for(PosGroup::Amc)) {
            p.a.insert(spec.attr, 1.0);
        }
        p.a.insert(Attr::Pac, 20.0);
        p.a.insert(Attr::Dri, 20.0);
        let amc = role_score_with(&p, chm, PosGroup::Amc, FitMode::Me)
            .unwrap()
            .score;
        let mc = role_score_with(&p, chm, PosGroup::Mc, FitMode::Me)
            .unwrap()
            .score;
        assert!(amc > mc, "amc {amc} mc {mc}");
    }

    #[test]
    fn role_score_me_stays_within_bounds() {
        for role in ROLES.iter() {
            for v in [1.0, 20.0] {
                let mut p = Player::default();
                for &k in role.key.iter().chain(role.pref) {
                    p.a.insert(k, v);
                }
                for a in [Attr::Pac, Attr::Acc, Attr::Sta, Attr::Jum, Attr::Str, Attr::Ant, Attr::Mar, Attr::Agi, Attr::Ref] {
                    p.a.insert(a, v);
                }
                let s = role_score_with(&p, role, role.groups[0], FitMode::Me)
                    .unwrap()
                    .score;
                assert!(s <= 100, "{} {}", role.id, s);
                assert_eq!(s == 100, v == 20.0, "{} {}", role.id, s);
            }
        }
    }
}
