//! "Similar players": the closest attribute profiles to a given scouted player, in his position.

use crate::data::me_weights_for;
use crate::types::{Attr, AttrCat, PosGroup, ScoutDb, ScoutPlayer};

/// Mean weighted attribute gap (1-20 scale) at which the similarity reaches 0.
const MAX_GAP: f32 = 8.0;
/// Share of the attribute weight both players must have known for a pair to be comparable.
const MIN_COVERAGE: f32 = 0.5;
/// Extra weight per match-engine weight point: attributes that matter for the position count more.
const ME_BOOST: f32 = 0.2;
const BASE_GROUPS: u32 = (1 << PosGroup::COUNT) - 1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Similar {
    pub index: usize,
    /// 0..=100, 100 = identical attributes.
    pub score: u8,
    /// Known value strictly below the compared player's known value.
    pub cheaper: bool,
}

/// Per-attribute weights for the compared player: goalkeepers use goalkeeping, mental and
/// physical attributes; outfielders use technical, mental and physical; both tilted towards
/// the attributes the position's match engine rewards.
fn attr_weights(group: PosGroup) -> [f32; Attr::COUNT] {
    let excluded = if group == PosGroup::Gk {
        AttrCat::Technical
    } else {
        AttrCat::Goalkeeping
    };
    let mut w = [0.0; Attr::COUNT];
    for a in Attr::ALL {
        if a.category() != excluded {
            w[a.index()] = 1.0;
        }
    }
    for me in me_weights_for(group) {
        if w[me.attr.index()] > 0.0 {
            w[me.attr.index()] += me.weight * ME_BOOST;
        }
    }
    w
}

/// Groups candidates must share (natural positions when known, else the accomplished ones) and the
/// group whose weights apply.
fn target_groups(p: &ScoutPlayer) -> Option<(u32, PosGroup)> {
    let mask = match u32::from(p.nat_pos_mask) & BASE_GROUPS {
        0 => p.pos_mask & BASE_GROUPS,
        nat => nat,
    };
    let group = PosGroup::ALL.into_iter().find(|g| mask & g.bit() != 0)?;
    Some((mask, group))
}

/// Weighted mean absolute attribute gap over the attributes known for both, or `None` when too
/// few of them are.
fn attr_gap(a: &ScoutPlayer, b: &ScoutPlayer, w: &[f32; Attr::COUNT], total: f32) -> Option<f32> {
    let (mut gap, mut seen) = (0.0, 0.0);
    for i in 0..Attr::COUNT {
        let (x, y) = (a.attrs[i], b.attrs[i]);
        if w[i] > 0.0 && x > 0 && y > 0 {
            gap += w[i] * f32::from(x.abs_diff(y));
            seen += w[i];
        }
    }
    (seen >= total * MIN_COVERAGE).then(|| gap / seen)
}

/// Keep `best` sorted by ascending gap (ties: lower index first), at most `n` long.
fn insert_best(best: &mut Vec<(f32, usize)>, n: usize, gap: f32, index: usize) {
    if best.len() == n && best.last().is_some_and(|l| gap >= l.0) {
        return;
    }
    let at = best.partition_point(|b| b.0 <= gap);
    if best.len() == n {
        best.pop();
    }
    best.insert(at, (gap, index));
}

/// The `n` players most alike `db.players[idx]` among those sharing his position, best first.
pub fn similar_players(db: &ScoutDb, idx: usize, n: usize) -> Vec<Similar> {
    let Some(target) = db.players.get(idx).filter(|_| n > 0) else {
        return Vec::new();
    };
    let Some((groups, group)) = target_groups(target) else {
        return Vec::new();
    };
    let w = attr_weights(group);
    let total: f32 = w.iter().sum();
    let mut best: Vec<(f32, usize)> = Vec::with_capacity(n + 1);
    for (i, p) in db.players.iter().enumerate() {
        if i == idx || p.pos_mask & groups == 0 {
            continue;
        }
        if let Some(gap) = attr_gap(target, p, &w, total) {
            insert_best(&mut best, n, gap, i);
        }
    }
    best.into_iter()
        .map(|(gap, index)| Similar {
            index,
            score: ((1.0 - gap / MAX_GAP).clamp(0.0, 1.0) * 100.0).round() as u8,
            cheaper: matches!((db.players[index].value, target.value), (Some(v), Some(t)) if v > 0 && v < t),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gk_weights_include_mental_physical_and_top_me_weights() {
        let w = attr_weights(PosGroup::Gk);
        assert!(w[Attr::Agi.index()] > 1.0, "GK Agility ME weight must apply");
        assert!(w[Attr::Cnt.index()] > 1.0, "GK Concentration ME weight must apply");
        assert!(w[Attr::Ref.index()] > 1.0, "GK Reflexes must be weighted");
        assert!(w[Attr::Pos.index()] >= 1.0, "GK Positioning must be weighted");
        assert_eq!(w[Attr::Fin.index()], 0.0, "Technical attrs excluded for GK");
    }
}
