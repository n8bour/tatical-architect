//! Squad eligibility filtering for the tactic generator.

use crate::types::{GeneratorConfig, Player};
use std::collections::{HashMap, HashSet};

/// Detailed breakdown of players kept and excluded when preparing the generator pool.
#[derive(Debug, Clone, PartialEq)]
pub struct FilteredSquad {
    pub eligible: Vec<Player>,
    pub excluded_away: usize,
    pub excluded_reserves: usize,
    pub excluded_manual: usize,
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

/// Filter `players` for the tactic generator using club membership, manual exclusions
/// (e.g. long-term injuries/suspensions), and first-team vs B/Youth reserve handling.
pub fn filter_generator_pool(
    players: &[Player],
    my_club: Option<&str>,
    cfg: &GeneratorConfig,
) -> FilteredSquad {
    let (at_club, excluded_away) = filter_generator_squad(players, my_club);
    let excluded_set: HashSet<&str> = cfg.exclude.iter().map(String::as_str).collect();
    let pinned: HashSet<&str> = cfg
        .must
        .iter()
        .chain(&cfg.youth)
        .map(String::as_str)
        .chain(cfg.star.as_deref().filter(|s| !s.is_empty()))
        .collect();

    let mut after_manual = Vec::with_capacity(at_club.len());
    let mut excluded_manual = 0usize;
    for p in at_club {
        if excluded_set.contains(p.id.as_str()) {
            excluded_manual += 1;
        } else {
            after_manual.push(p);
        }
    }

    if cfg.include_reserves {
        return FilteredSquad {
            eligible: after_manual,
            excluded_away,
            excluded_reserves: 0,
            excluded_manual,
        };
    }

    let has_first_team_tag = after_manual.iter().any(|p| p.team_slot == Some(0));
    if !has_first_team_tag {
        return FilteredSquad {
            eligible: after_manual,
            excluded_away,
            excluded_reserves: 0,
            excluded_manual,
        };
    }

    let first_team_count = after_manual
        .iter()
        .filter(|p| p.team_slot.is_none_or(|s| s == 0) || pinned.contains(p.id.as_str()))
        .count();
    if first_team_count < 11 {
        return FilteredSquad {
            eligible: after_manual,
            excluded_away,
            excluded_reserves: 0,
            excluded_manual,
        };
    }

    let mut eligible = Vec::with_capacity(first_team_count);
    let mut excluded_reserves = 0usize;
    for p in after_manual {
        if p.team_slot.is_some_and(|s| s > 0) && !pinned.contains(p.id.as_str()) {
            excluded_reserves += 1;
        } else {
            eligible.push(p);
        }
    }

    FilteredSquad {
        eligible,
        excluded_away,
        excluded_reserves,
        excluded_manual,
    }
}
