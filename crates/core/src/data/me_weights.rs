//! FM27 match-engine attribute weights.
//!
//! Ported from the web project's `FM27_ME_WEIGHTS` (`src/data/attributes.ts`). Source: Sortitoutsi FM27
//! attribute testing (confidence "conf"): Pace/Acceleration are the top outfield match-engine impact drivers,
//! Stamina/Jumping/Strength/Anticipation/Marking follow; Agility/Reflexes lead goalkeeper shot-stopping.
//! Attributes not listed here weigh 1.0 and do not take part in the match-engine bonus.

use crate::types::Attr;

/// One curated match-engine weight. `gk` selects whether it applies to goalkeeper roles or outfield roles.
#[derive(Debug, Clone, Copy)]
pub struct MeWeight {
    pub attr: Attr,
    pub weight: f32,
    pub gk: bool,
}

/// Curated FM27 match-engine weights (web `FM27_ME_WEIGHTS`, in source order).
pub const FM27_ME_WEIGHTS: [MeWeight; 9] = [
    MeWeight { attr: Attr::Pac, weight: 1.35, gk: false },
    MeWeight { attr: Attr::Acc, weight: 1.35, gk: false },
    MeWeight { attr: Attr::Sta, weight: 1.15, gk: false },
    MeWeight { attr: Attr::Jum, weight: 1.10, gk: false },
    MeWeight { attr: Attr::Str, weight: 0.95, gk: false },
    MeWeight { attr: Attr::Ant, weight: 0.90, gk: false },
    MeWeight { attr: Attr::Mar, weight: 0.85, gk: false },
    MeWeight { attr: Attr::Agi, weight: 1.00, gk: true },
    MeWeight { attr: Attr::Ref, weight: 1.00, gk: true },
];

/// FM27 match-engine weight of an attribute (1.0 when not listed).
pub fn me_weight(a: Attr) -> f32 {
    FM27_ME_WEIGHTS
        .iter()
        .find(|w| w.attr == a)
        .map_or(1.0, |w| w.weight)
}

/// Weights that apply to a goalkeeper role (`gk = true`) or to an outfield role.
pub fn me_weights_for(gk: bool) -> impl Iterator<Item = &'static MeWeight> {
    FM27_ME_WEIGHTS.iter().filter(move |w| w.gk == gk)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unlisted_attr_defaults_to_one_and_pace_leads() {
        assert_eq!(me_weight(Attr::Pas), 1.0);
        assert!(me_weight(Attr::Pac) > me_weight(Attr::Sta));
        assert_eq!(me_weights_for(true).count(), 2);
        assert_eq!(me_weights_for(false).count(), 7);
    }
}
