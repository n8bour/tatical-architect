//! FM27 match-engine attribute weights, per position.
//!
//! Source: DeliciousFM "FM27 Attribute Index (Final)" (22 Dec 2026): league points per 38 games when
//! one real player's attribute goes from 5 to 20 and he stays in position for 90 minutes, 40,960
//! matches per role, margin under one point. On 55 real player swaps it was 0.75 points off on
//! average, against 1.34 for their earlier index (0.61 is match noise). Only values outside the
//! margin are listed; Marking, Tackling, First Touch and Off The Ball are close to zero everywhere.
//!
//! The curves come from FMPortugal's collection and caiograco's thresholds: Work Rate adds nothing
//! above 12, Jumping Reach barely counts up to ~9. App estimates: the 0.5 factor above the soft knee
//! and Stamina's knee at 12.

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
const ANT: Curve = Cap(16.0);
/// Attributes that pay mostly in their first points.
const LOW: Curve = Cap(12.0);

const GK: &[MeWeight] = &[
    w(Attr::Agi, 10.6, Linear),
    w(Attr::Ref, 8.6, Linear),
    w(Attr::Aer, 2.3, Linear),
    w(Attr::Acc, 1.5, ACC),
    w(Attr::Cnt, 1.4, Linear),
    w(Attr::Ant, 1.1, ANT),
    w(Attr::Han, 1.1, Linear),
];
const DC: &[MeWeight] = &[
    w(Attr::Acc, 4.3, ACC),
    w(Attr::Pac, 4.0, PAC),
    w(Attr::Jum, 4.0, JUM),
    w(Attr::Ant, 1.7, ANT),
    w(Attr::Bal, 1.6, LOW),
    w(Attr::Sta, 1.6, STA),
    w(Attr::Str, 1.2, LOW),
    w(Attr::Cnt, 1.1, LOW),
    w(Attr::Wor, 1.0, LOW),
    w(Attr::Pas, 0.9, Linear),
];
const FB: &[MeWeight] = &[
    w(Attr::Pac, 4.4, PAC),
    w(Attr::Sta, 3.5, STA),
    w(Attr::Acc, 3.3, ACC),
    w(Attr::Jum, 2.2, JUM),
    w(Attr::Ant, 2.1, ANT),
    w(Attr::Bal, 0.9, LOW),
    w(Attr::Cro, 0.8, Linear),
    w(Attr::Cnt, 0.8, LOW),
];
const DM: &[MeWeight] = &[
    w(Attr::Pac, 3.9, PAC),
    w(Attr::Acc, 3.3, ACC),
    w(Attr::Sta, 2.9, STA),
    w(Attr::Jum, 2.5, JUM),
    w(Attr::Pos, 1.5, Linear),
    w(Attr::Ant, 1.2, ANT),
    w(Attr::Wor, 1.1, LOW),
    w(Attr::Fin, 1.0, Linear),
];
const MC: &[MeWeight] = &[
    w(Attr::Jum, 2.7, JUM),
    w(Attr::Acc, 2.2, ACC),
    w(Attr::Pac, 2.1, PAC),
    w(Attr::Sta, 1.4, STA),
    w(Attr::Ant, 1.4, ANT),
    w(Attr::Cnt, 1.0, LOW),
];
const AMC: &[MeWeight] = &[
    w(Attr::Acc, 4.4, ACC),
    w(Attr::Pac, 3.4, PAC),
    w(Attr::Sta, 3.4, STA),
    w(Attr::Jum, 2.8, JUM),
    w(Attr::Cnt, 2.0, LOW),
    w(Attr::Ant, 1.8, ANT),
    w(Attr::Fin, 1.7, Linear),
    w(Attr::Tea, 1.4, Linear),
    w(Attr::Hea, 1.4, Linear),
    w(Attr::Cmp, 1.4, Linear),
    w(Attr::Agi, 1.0, Linear),
];
const WIDE: &[MeWeight] = &[
    w(Attr::Pac, 3.5, PAC),
    w(Attr::Jum, 3.5, JUM),
    w(Attr::Acc, 3.4, ACC),
    w(Attr::Sta, 2.9, STA),
    w(Attr::Hea, 1.8, Linear),
    w(Attr::Vis, 1.3, Linear),
    w(Attr::Ant, 1.2, ANT),
    w(Attr::Dri, 1.0, Linear),
    w(Attr::Str, 1.0, LOW),
    w(Attr::Pas, 0.9, Linear),
    w(Attr::Fin, 0.7, Linear),
    w(Attr::Cnt, 0.7, LOW),
];
const ST: &[MeWeight] = &[
    w(Attr::Pac, 10.7, PAC),
    w(Attr::Acc, 6.0, ACC),
    w(Attr::Jum, 3.8, JUM),
    w(Attr::Sta, 3.4, STA),
    w(Attr::Fin, 3.1, Linear),
    w(Attr::Ant, 2.8, ANT),
    w(Attr::Cnt, 2.7, LOW),
    w(Attr::Hea, 2.5, Linear),
    w(Attr::Str, 2.2, LOW),
    w(Attr::Dri, 2.0, Linear),
    w(Attr::Bal, 1.5, LOW),
    w(Attr::Pos, 1.2, Linear),
    w(Attr::Tec, 1.1, Linear),
    w(Attr::Dec, 1.0, Linear),
];

/// Match-engine weights for a position group.
pub fn me_weights_for(group: PosGroup) -> impl Iterator<Item = &'static MeWeight> {
    let table = match group {
        PosGroup::Gk => GK,
        PosGroup::Dc => DC,
        PosGroup::DLr | PosGroup::WbLr => FB,
        PosGroup::Dm => DM,
        PosGroup::Mc => MC,
        PosGroup::Amc => AMC,
        PosGroup::MLr | PosGroup::AmLr => WIDE,
        PosGroup::St => ST,
    };
    table.iter()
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
    fn only_attributes_with_a_measured_effect_count() {
        let has = |g, a| me_weights_for(g).any(|w| w.attr == a);
        for group in PosGroup::ALL {
            assert!(!has(group, Attr::Mar) && !has(group, Attr::Tck));
            assert!(has(group, Attr::Acc), "{group:?}");
        }
    }
}
