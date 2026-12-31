//! Player Value Index (PVI) — wage-to-output efficiency audit inspired by FM Stag (`fmstag.com`).
//!
//! Compares each squad player's share of total team output against his share of the club's wage
//! bill, with a small age/leadership modifier. Uses imported per-90 match data (`mins` + `av_rat`)
//! when at least 5 squad players have it, and falls back to tactical role-fit + starter status
//! (`estimated = true`) otherwise. Thresholds follow FM Stag's traffic-light bands:
//! `< 0.90` Overpaid, `0.90..1.25` Fair, `1.25..1.85` Good, `>= 1.85` Elite.

use crate::engine::scoring::{best_roles_for_player, FitMode};
use crate::types::{Attr, AttrLookup, Lang, Phase, Player, PosGroup, Tactic};
use std::collections::{HashMap, HashSet};

/// Minimum number of paid squad players required to compute relative PVI shares.
const MIN_PAID_PLAYERS: usize = 5;
/// Minimum minutes played for a player's match stats to drive PVI instead of tactical-fit fallback.
const MIN_STATS_MINS: f32 = 180.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PviTier {
    Overpaid,
    Fair,
    Good,
    Elite,
}

impl PviTier {
    pub const fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Overpaid, Lang::Pt) => "Caro",
            (Self::Overpaid, Lang::En) => "Overpaid",
            (Self::Fair, Lang::Pt) => "Justo",
            (Self::Fair, Lang::En) => "Fair",
            (Self::Good, Lang::Pt) => "Bom valor",
            (Self::Good, Lang::En) => "Good value",
            (Self::Elite, Lang::Pt) => "Elite",
            (Self::Elite, Lang::En) => "Elite",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PviEntry {
    pub value: f32,
    pub tier: PviTier,
    pub wage_share_pct: f32,
    pub output_share_pct: f32,
    /// `true` when computed from tactical role-fit & starter status instead of imported match ratings/minutes.
    pub estimated: bool,
}

fn classify_tier(value: f32) -> PviTier {
    if value < 0.90 {
        PviTier::Overpaid
    } else if value < 1.25 {
        PviTier::Fair
    } else if value < 1.85 {
        PviTier::Good
    } else {
        PviTier::Elite
    }
}

fn best_ip_fit(p: &Player, mode: FitMode) -> f32 {
    let mut best = 0.0_f32;
    for g in PosGroup::ALL {
        if !p.has_pos_group(g) {
            continue;
        }
        for rc in best_roles_for_player(p, g, Phase::Ip, None, false, 1, mode) {
            best = best.max(rc.score as f32);
        }
    }
    if best > 0.0 {
        best
    } else {
        best_roles_for_player(p, PosGroup::Mc, Phase::Ip, None, false, 1, mode)
            .first()
            .map_or(50.0, |rc| rc.score as f32)
    }
}

fn age_leader_mod(p: &Player) -> f32 {
    let young = p.age.is_some_and(|a| a <= 22.0);
    let leader = p.attr(Attr::Ldr).is_some_and(|l| l >= 15.0);
    if young || leader { 1.05 } else { 1.0 }
}

/// Compute each paid squad player's Player Value Index keyed by `Player::id`.
pub fn squad_pvi(squad: &[Player], tactic: &Tactic, fit_mode: FitMode) -> HashMap<String, PviEntry> {
    let paid: Vec<&Player> = squad
        .iter()
        .filter(|p| p.wage.is_some_and(|w| w > 0.0))
        .collect();
    if paid.len() < MIN_PAID_PLAYERS {
        return HashMap::new();
    }

    let stats_ready: Vec<(&Player, f32, f32)> = paid
        .iter()
        .filter_map(|&p| {
            let st = p.stats.as_ref()?;
            let mins = st.mins?;
            let rat = st.av_rat?;
            (mins >= MIN_STATS_MINS && rat > 0.0).then_some((p, mins, rat))
        })
        .collect();
    let use_match_stats = stats_ready.len() >= MIN_PAID_PLAYERS;

    let mut raw_outputs: Vec<f32> = Vec::with_capacity(paid.len());
    if use_match_stats {
        let max_mins = stats_ready
            .iter()
            .map(|&(_, m, _)| m)
            .fold(90.0_f32, f32::max);
        let stat_by_id: HashMap<&str, (f32, f32)> = stats_ready
            .iter()
            .map(|&(p, m, r)| (p.id.as_str(), (m, r)))
            .collect();
        for &p in &paid {
            let out = if let Some(&(mins, rat)) = stat_by_id.get(p.id.as_str()) {
                let avail = (mins / max_mins).clamp(0.05, 1.0);
                let quality = ((rat - 6.50) / 0.70).clamp(0.15, 2.2);
                (0.45 * avail + 0.55 * quality) * age_leader_mod(p)
            } else {
                0.20 * age_leader_mod(p)
            };
            raw_outputs.push(out.max(0.05));
        }
    } else {
        let starters: HashSet<&str> = tactic
            .slots
            .iter()
            .filter_map(|s| s.pid.as_deref())
            .collect();
        let fits: Vec<f32> = paid.iter().map(|p| best_ip_fit(p, fit_mode)).collect();
        let mean_fit = (fits.iter().sum::<f32>() / fits.len() as f32).max(1.0);
        // Rank non-starters so top 7 bench options sit above reserves.
        let mut non_starter_fits: Vec<(usize, f32)> = paid
            .iter()
            .enumerate()
            .filter(|(_, p)| !starters.contains(p.id.as_str()))
            .map(|(i, _)| (i, fits[i]))
            .collect();
        non_starter_fits.sort_by(|a, b| b.1.total_cmp(&a.1));
        let top_bench: HashSet<usize> = non_starter_fits
            .into_iter()
            .take(7)
            .map(|(i, _)| i)
            .collect();

        for (i, &p) in paid.iter().enumerate() {
            let mult = if starters.contains(p.id.as_str()) {
                1.20
            } else if top_bench.contains(&i) {
                0.85
            } else {
                0.55
            };
            let out = mult * (fits[i] / mean_fit) * age_leader_mod(p);
            raw_outputs.push(out.max(0.05));
        }
    }

    let total_wage: f64 = paid.iter().filter_map(|p| p.wage).sum();
    let total_output: f64 = raw_outputs.iter().map(|&v| v as f64).sum();
    if total_wage <= 0.0 || total_output <= 0.0 {
        return HashMap::new();
    }

    let mut out = HashMap::with_capacity(paid.len());
    for (i, &p) in paid.iter().enumerate() {
        let wage = p.wage.unwrap_or(0.0);
        let wage_share = wage / total_wage;
        let output_share = raw_outputs[i] as f64 / total_output;
        let n = paid.len() as f64;
        let wage_norm = (wage_share * n).max(0.20);
        let out_norm = output_share * n;
        let value = (out_norm / wage_norm).clamp(0.10, 5.00) as f32;
        out.insert(
            p.id.clone(),
            PviEntry {
                value,
                tier: classify_tier(value),
                wage_share_pct: (wage_share * 100.0) as f32,
                output_share_pct: (output_share * 100.0) as f32,
                estimated: !use_match_stats,
            },
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::tactics_data::TEMPLATES;
    use crate::engine::hungarian::tactic_from_template;
    use crate::types::PlayerMatchStats;
    use std::collections::BTreeMap;

    fn mk(id: &str, wage: f64, fit: f32, mins: Option<f32>, rat: Option<f32>) -> Player {
        let mut a = BTreeMap::new();
        for attr in Attr::ALL {
            a.insert(attr, fit);
        }
        let stats = mins.zip(rat).map(|(m, r)| PlayerMatchStats {
            mins: Some(m),
            av_rat: Some(r),
            ..PlayerMatchStats::default()
        });
        Player {
            id: id.into(),
            name: id.into(),
            pos: vec!["MC".into()],
            age: Some(25.0),
            a,
            wage: Some(wage),
            stats,
            ..Player::default()
        }
    }

    #[test]
    fn match_stats_pvi_flags_overpaid_and_elite_value() {
        let tactic = tactic_from_template(&TEMPLATES[0]);
        let squad = vec![
            mk("star_cheap", 10_000.0, 14.0, Some(2400.0), Some(7.45)),
            mk("overpaid", 90_000.0, 12.0, Some(800.0), Some(6.70)),
            mk("fair1", 30_000.0, 13.0, Some(1800.0), Some(7.00)),
            mk("fair2", 30_000.0, 13.0, Some(1800.0), Some(7.00)),
            mk("fair3", 30_000.0, 13.0, Some(1800.0), Some(7.00)),
        ];
        let map = squad_pvi(&squad, &tactic, FitMode::Pure);
        assert_eq!(map.len(), 5);
        assert!(!map["star_cheap"].estimated);
        assert_eq!(map["star_cheap"].tier, PviTier::Elite);
        assert!(map["star_cheap"].value >= 1.85);
        assert_eq!(map["overpaid"].tier, PviTier::Overpaid);
        assert!(map["overpaid"].value < 0.90);
    }

    #[test]
    fn fallback_pvi_uses_tactical_fit_and_starter_status() {
        let mut tactic = tactic_from_template(&TEMPLATES[0]);
        tactic.slots[0].pid = Some("cheap_starter".into());
        let squad = vec![
            mk("cheap_starter", 10_000.0, 15.0, None, None),
            mk("pricey_bench", 80_000.0, 10.0, None, None),
            mk("m1", 25_000.0, 12.0, None, None),
            mk("m2", 25_000.0, 12.0, None, None),
            mk("m3", 25_000.0, 12.0, None, None),
        ];
        let map = squad_pvi(&squad, &tactic, FitMode::Pure);
        assert!(map["cheap_starter"].estimated);
        assert!(map["cheap_starter"].value > map["pricey_bench"].value);
        assert_eq!(map["pricey_bench"].tier, PviTier::Overpaid);
    }
}
