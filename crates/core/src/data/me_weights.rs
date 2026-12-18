//! FM27 match-engine attribute weights, per position.
//!
//! Source: FMPortugal "The most important attributes in FM27" (Dec 2026), which collects DeliciousFM's
//! 1.9M-match test (points per 38 games from 5 to 20, per position, only results beyond the 95% margin),
//! Purity's and caiograco's 3-4-2-1 tests and the value curves per attribute. Marking, Positioning, Passing,
//! Technique, Tackling, Crossing, Vision and Decisions showed no effect and take no part in the bonus.
//! Attributes not listed for a position do not take part in its match-engine bonus.
//!
//! Measured: the per-position weights (DeliciousFM table), GK Agility/Reflexes, Work Rate adding
//! nothing above 12, Jumping Reach barely counting up to ~9. App estimates, not in the tests: the
//! 0.5 factor above the soft knee, Stamina's knee at 12, the `OUTFIELD_COMMON` weights and caps
//! (the article ranks those attributes but gives no per-position values), the 1.0 weights for GK
//! Aerial Reach, Concentration and Handling (the article only says they are far behind) and the 2.0
//! weights for Dribbling (AM) and Finishing (ST), which Purity's test confirms without a comparable
//! number.

use crate::types::{Attr, PosGroup};

/// How an attribute's value turns into match-engine value (1–20 scale).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Curve {
    Linear,
    /// Worth nothing above the cap: only low values hurt (Work Rate: 12 to 18 adds nothing).
    Cap(f32),
    /// Barely counts up to the floor (Jumping Reach up to ~9).
    Floor(f32),
    /// Points above the knee are worth less (Pace and Acceleration pay more below 12); the 0.5
    /// factor is an app estimate.
    SoftAbove(f32),
}

impl Curve {
    pub fn apply(self, v: f32) -> f32 {
        match self {
            Curve::Linear => v,
            Curve::Cap(c) => v.min(c),
            Curve::Floor(f) => v.max(f),
            Curve::SoftAbove(k) if v > k => k + (v - k) * 0.5,
            Curve::SoftAbove(_) => v,
        }
    }
}

/// One match-engine weight: relative value of the attribute for the position, and its value curve.
#[derive(Debug, Clone, Copy)]
pub struct MeWeight {
    pub attr: Attr,
    pub weight: f32,
    pub curve: Curve,
}

const fn w(attr: Attr, weight: f32, curve: Curve) -> MeWeight {
    MeWeight {
        attr,
        weight,
        curve,
    }
}

use Curve::{Cap, Floor, Linear, SoftAbove};

const PAC: Curve = SoftAbove(12.0);
const ACC: Curve = SoftAbove(12.0);
const JUM: Curve = Floor(9.0);
const STA: Curve = SoftAbove(12.0);

/// Goalkeepers: Agility +6.6, Reflexes +4.4; Aerial Reach, Concentration and Handling far behind.
const GK: &[MeWeight] = &[
    w(Attr::Agi, 6.6, Linear),
    w(Attr::Ref, 4.4, Linear),
    w(Attr::Aer, 1.0, Linear),
    w(Attr::Cnt, 1.0, Linear),
    w(Attr::Han, 1.0, Linear),
];
const DC: &[MeWeight] = &[
    w(Attr::Jum, 8.8, JUM),
    w(Attr::Acc, 7.8, ACC),
    w(Attr::Pac, 6.6, PAC),
];
const FB: &[MeWeight] = &[
    w(Attr::Acc, 5.8, ACC),
    w(Attr::Wor, 4.8, Cap(12.0)),
    w(Attr::Jum, 4.5, JUM),
];
const DM: &[MeWeight] = &[
    w(Attr::Acc, 7.6, ACC),
    w(Attr::Pac, 5.8, PAC),
    w(Attr::Ant, 3.8, Cap(16.0)),
];
const MC: &[MeWeight] = &[
    w(Attr::Pac, 8.0, PAC),
    w(Attr::Acc, 7.5, ACC),
    w(Attr::Sta, 4.0, STA),
];
/// Dribbling is confirmed only for attacking midfielders (Purity).
const AMC: &[MeWeight] = &[w(Attr::Pac, 6.7, PAC), w(Attr::Dri, 2.0, Linear)];
const WIDE: &[MeWeight] = &[
    w(Attr::Acc, 9.9, ACC),
    w(Attr::Pac, 8.3, PAC),
    w(Attr::Jum, 7.7, JUM),
];
/// Finishing really only counts for the striker (Purity).
const ST: &[MeWeight] = &[
    w(Attr::Pac, 6.9, PAC),
    w(Attr::Acc, 6.1, ACC),
    w(Attr::Jum, 5.5, JUM),
    w(Attr::Fin, 2.0, Linear),
];

/// Second group for every outfield position (Stamina +2.8 overall; Anticipation, Strength, Work Rate,
/// Concentration, Balance and Determination pay mostly in their first points). Skipped when the position
/// table already lists the attribute.
const OUTFIELD_COMMON: &[MeWeight] = &[
    w(Attr::Sta, 2.8, STA),
    w(Attr::Ant, 2.5, Cap(16.0)),
    w(Attr::Str, 2.0, Cap(12.0)),
    w(Attr::Wor, 2.0, Cap(12.0)),
    w(Attr::Cnt, 1.5, Cap(12.0)),
    w(Attr::Bal, 1.5, Cap(12.0)),
    w(Attr::Det, 1.5, Cap(12.0)),
];

/// Match-engine weights for a position group: its own table, then the outfield second group.
pub fn me_weights_for(group: PosGroup) -> impl Iterator<Item = &'static MeWeight> {
    let (own, common): (&'static [MeWeight], &'static [MeWeight]) = match group {
        PosGroup::Gk => (GK, &[]),
        PosGroup::Dc => (DC, OUTFIELD_COMMON),
        PosGroup::DLr | PosGroup::WbLr => (FB, OUTFIELD_COMMON),
        PosGroup::Dm => (DM, OUTFIELD_COMMON),
        PosGroup::Mc => (MC, OUTFIELD_COMMON),
        PosGroup::Amc => (AMC, OUTFIELD_COMMON),
        PosGroup::MLr | PosGroup::AmLr => (WIDE, OUTFIELD_COMMON),
        PosGroup::St => (ST, OUTFIELD_COMMON),
    };
    own.iter().chain(
        common
            .iter()
            .filter(move |c| own.iter().all(|o| o.attr != c.attr)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_match_the_tested_shapes() {
        assert_eq!(
            Cap(12.0).apply(18.0),
            12.0,
            "Work Rate above 12 adds nothing"
        );
        assert_eq!(
            Floor(9.0).apply(4.0),
            9.0,
            "Jumping Reach barely counts up to 9"
        );
        assert_eq!(SoftAbove(12.0).apply(18.0), 15.0, "Pace pays less above 12");
        assert_eq!(SoftAbove(12.0).apply(8.0), 8.0);
    }

    #[test]
    fn jumping_reach_counts_in_the_boxes_not_in_central_midfield() {
        let has = |g, a| me_weights_for(g).any(|w| w.attr == a);
        assert!(has(PosGroup::Dc, Attr::Jum) && has(PosGroup::St, Attr::Jum));
        assert!(!has(PosGroup::Mc, Attr::Jum) && !has(PosGroup::Amc, Attr::Jum));
        assert!(!me_weights_for(PosGroup::Dc).any(|w| w.attr == Attr::Mar));
        assert_eq!(
            me_weights_for(PosGroup::Mc)
                .filter(|w| w.attr == Attr::Sta)
                .count(),
            1
        );
    }
}
