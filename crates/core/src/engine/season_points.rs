//! What a player is worth in a position, in league points per 38-match season.
//!
//! Attributes: DeliciousFM's final FM27 index (see `data::me_weights`). Position ratings: caiograco's
//! 20,000 random line-ups (nothing lost from 16 up, about 1.4 points at 10, more for forwards, about
//! 10 for a goalkeeper) and DeliciousFM's groups rated 1 (5 to 6 points for a pair, almost nothing
//! when only the out-of-possession rating is low). The tests used other teams and tactics, so the
//! order of two players is safer than the size of the gap between them.

use crate::data::me_weights::me_weights_for;
use crate::engine::scoring::pos_factor;
use crate::types::{Attr, AttrLookup, Player, PosGroup, Side, SlotMeta};

/// Attribute value used for anything unknown, and the reference player without league data.
const TYPICAL: f32 = 12.0;
/// The tests move one attribute from 5 to 20.
const TEST_LOW: f32 = 5.0;
const TEST_HIGH: f32 = 20.0;

/// Points a season the attributes are worth in `group`, against a player with 5 in all of them.
pub fn attribute_points(p: &impl AttrLookup, group: PosGroup) -> f32 {
    points_for(group, |a| p.attr(a).unwrap_or(TYPICAL))
}

/// `attribute_points` of a player with 12 in everything.
pub fn typical_points(group: PosGroup) -> f32 {
    points_for(group, |_| TYPICAL)
}

fn points_for(group: PosGroup, value: impl Fn(Attr) -> f32) -> f32 {
    me_weights_for(group)
        .map(|w| {
            let low = w.curve.apply(TEST_LOW);
            let high = w.curve.apply(TEST_HIGH);
            w.weight * (w.curve.apply(value(w.attr).clamp(1.0, 20.0)) - low) / (high - low)
        })
        .sum()
}

/// FM's 1-20 rating of `p` in a position; estimated from his listed positions when it is unknown.
pub(crate) fn position_rating(p: &impl AttrLookup, group: PosGroup, side: Side) -> f32 {
    p.pos_rating(group, side).unwrap_or_else(|| match pos_factor(p, group, side) {
        f if f >= 1.0 => 20.0,
        f if f >= 0.9 => 12.0,
        f if f >= 0.8 => 8.0,
        _ => 1.0,
    })
}

/// Points a season lost by a player rated `rating` in his position.
fn rating_loss(rating: f32, group: PosGroup) -> f32 {
    let (at_10, at_1) = match group {
        PosGroup::Gk => (10.0, 15.0),
        PosGroup::St | PosGroup::Amc | PosGroup::AmLr => (1.9, 3.2),
        _ => (1.4, 2.6),
    };
    if rating >= 16.0 {
        0.0
    } else if rating >= 10.0 {
        at_10 * (16.0 - rating) / 6.0
    } else {
        at_10 + (at_1 - at_10) * (10.0 - rating) / 9.0
    }
}

/// Points a season `p` loses to his rating in a position.
pub fn position_loss(p: &impl AttrLookup, group: PosGroup, side: Side) -> f32 {
    rating_loss(position_rating(p, group, side), group)
}

/// Share of the loss that comes from the out-of-possession position.
const OOP_SHARE: f32 = 0.1;

/// Both phases' position losses as one.
pub fn combined_loss(ip: f32, oop: f32) -> f32 {
    ip * (1.0 - OOP_SHARE) + oop * OOP_SHARE
}

/// Points a season `p` is worth in a slot, position ratings included.
pub fn slot_points(p: &Player, ip: &SlotMeta, oop: &SlotMeta) -> f32 {
    let lost = |s: &SlotMeta| position_loss(p, s.group, s.side);
    attribute_points(p, ip.group) - combined_loss(lost(ip), lost(oop))
}

/// Points a season one point of role fit (0-100) counts for. Role attribute lists are not measured,
/// so they only separate players the tests see as equal: 10 points of fit are half a point here.
const ROLE_FIT_POINTS: f32 = 0.05;
/// Role fit that neither adds nor takes points.
const NEUTRAL_ROLE_FIT: f32 = 60.0;

pub fn role_fit_points(fit: f32) -> f32 {
    (fit - NEUTRAL_ROLE_FIT) * ROLE_FIT_POINTS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::slot_info;

    fn player(ratings: &[(&str, f32)], attrs: &[(Attr, f32)]) -> Player {
        let mut p = Player::default();
        p.a.extend(attrs.iter().copied());
        p.pos_r
            .extend(ratings.iter().map(|&(k, v)| (k.to_string(), v)));
        p
    }

    fn at(p: &Player, ip: &str, oop: &str) -> f32 {
        slot_points(
            p,
            &slot_info("4-4-2", ip).unwrap(),
            &slot_info("4-4-2", oop).unwrap(),
        )
    }

    #[test]
    fn position_rating_costs_what_the_tests_measured() {
        let cost = |rating: f32| {
            at(&player(&[("dl", 20.0)], &[]), "DL", "DL")
                - at(&player(&[("dl", rating)], &[]), "DL", "DL")
        };
        assert_eq!(cost(16.0), 0.0);
        assert!((cost(10.0) - 1.4).abs() < 0.01);
        assert!((cost(1.0) - 2.6).abs() < 0.01);
    }

    #[test]
    fn a_much_faster_player_beats_a_natural_one() {
        let natural = player(&[("dl", 20.0)], &[(Attr::Pac, 9.0), (Attr::Acc, 9.0)]);
        let fast = player(&[("dl", 10.0)], &[(Attr::Pac, 16.0), (Attr::Acc, 16.0)]);
        assert!(at(&fast, "DL", "DL") > at(&natural, "DL", "DL"));
    }

    #[test]
    fn a_low_rating_only_out_of_possession_costs_little() {
        let p = player(&[("dl", 20.0), ("ml", 1.0)], &[]);
        assert!(at(&p, "DL", "DL") - at(&p, "DL", "ML") < 0.5);
    }

    #[test]
    fn position_rating_recognizes_legacy_keys_and_aligns_slot_score_me() {
        use crate::engine::hungarian::new_tactic;
        use crate::engine::scoring::{slot_score, FitMode};
        use crate::types::Lang;

        let st = player(&[("st", 18.0)], &[]);
        let sc = player(&[("sc", 14.0)], &[]);
        let dmc = player(&[("dmc", 17.0)], &[]);
        assert_eq!(position_rating(&st, PosGroup::St, Side::C), 18.0);
        assert_eq!(position_rating(&sc, PosGroup::St, Side::C), 14.0);
        assert_eq!(position_rating(&dmc, PosGroup::Dm, Side::C), 17.0);

        let t = new_tactic("4-3-3 DM Wide", "4-1-4-1 DM Wide", Lang::En);
        let dl_slot = t.slots.iter().find(|s| s.ip_code == "DL").unwrap();
        let mut p_mid = player(&[("dl", 14.0)], &[]);
        let mut p_low = player(&[("dl", 1.0)], &[]);
        for &a in &Attr::ALL {
            p_mid.a.insert(a, 14.0);
            p_low.a.insert(a, 14.0);
        }
        assert!(slot_score(&p_mid, &t, dl_slot, FitMode::Me) > slot_score(&p_low, &t, dl_slot, FitMode::Me));
    }
}
