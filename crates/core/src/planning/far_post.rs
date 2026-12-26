//! Far-post crossing: an inverted wide player curls the ball over the box to strong headers arriving
//! from the other side. Idea from BusttheNet's FM27 crossing guide (`data::sources`); the limits
//! below are this app's own judgement, not test results.

use super::instructions::{avg_of_player, Starter};
use crate::types::{Attr, AttrLookup, LeagueContext, PosGroup, Side};

const MIN_HEADERS: usize = 2;

pub(super) struct FarPost<'a, 'p> {
    pub crosser: &'a Starter<'p>,
    /// Who attacks the far post: the winger on that side when he heads well, else the best header.
    pub target: &'a Starter<'p>,
    /// The best of the other headers arriving in the box.
    pub support: &'a Starter<'p>,
}

/// The pattern this XI can play, if it has a suitable crosser and enough headers. `can_cross` and
/// `can_attack` say whether a player's other instructions leave room for his part.
pub(super) fn find<'a, 'p>(
    xi: &'a [Starter<'p>],
    league: Option<&LeagueContext>,
    can_cross: impl Fn(&Starter<'_>) -> bool,
    can_attack: impl Fn(&Starter<'_>) -> bool,
) -> Option<FarPost<'a, 'p>> {
    let min_cross = league.map_or(12.0, |lg| lg.league_tech - 1.0);
    let crossing = |x: &Starter<'_>| x.p.attr(Attr::Cro).unwrap_or(0.0);
    let mut crossers: Vec<&Starter<'_>> = xi
        .iter()
        .filter(|x| is_inverted_winger(x) && has_full_back(xi, x.slot.side))
        .filter(|x| crossing(x) >= min_cross && can_cross(x))
        .collect();
    crossers.sort_by(|a, b| crossing(b).total_cmp(&crossing(a)));

    crossers.into_iter().find_map(|crosser| {
        let mut headers = headers_for(xi, crosser, league);
        headers.retain(|x| can_attack(x));
        if headers.len() < MIN_HEADERS {
            return None;
        }
        let target = *headers.iter().find(|x| is_winger(x)).unwrap_or(&headers[0]);
        let support = *headers.iter().find(|x| x.idx != target.idx)?;
        Some(FarPost {
            crosser,
            target,
            support,
        })
    })
}

fn is_winger(x: &Starter<'_>) -> bool {
    matches!(x.slot.group, PosGroup::AmLr | PosGroup::MLr)
}

/// A winger whose stronger foot is the inside one, so his cross curls towards goal.
fn is_inverted_winger(x: &Starter<'_>) -> bool {
    let foot = x.p.foot_side().and_then(|f| f.as_side());
    is_winger(x) && foot.is_some_and(|side| side != x.slot.side)
}

fn has_full_back(xi: &[Starter<'_>], side: Side) -> bool {
    xi.iter()
        .any(|x| x.slot.side == side && matches!(x.slot.group, PosGroup::DLr | PosGroup::WbLr))
}

/// Starters who can attack a cross from `crosser`, best in the air first.
fn headers_for<'a, 'p>(
    xi: &'a [Starter<'p>],
    crosser: &Starter<'_>,
    league: Option<&LeagueContext>,
) -> Vec<&'a Starter<'p>> {
    let min_air = league.map_or(13.0, |lg| f64::from(lg.league_st_air));
    let mut headers: Vec<(f64, &Starter<'_>)> = xi
        .iter()
        .filter(|x| x.slot.side != crosser.slot.side)
        .filter(|x| {
            is_winger(x) || matches!(x.slot.group, PosGroup::St | PosGroup::Amc | PosGroup::Mc)
        })
        .filter_map(|x| Some((avg_of_player(x.p, &[Attr::Jum, Attr::Hea])?, x)))
        .filter(|(air, _)| *air >= min_air)
        .collect();
    headers.sort_by(|a, b| b.0.total_cmp(&a.0));
    headers.into_iter().map(|(_, x)| x).collect()
}

#[cfg(test)]
mod tests {
    use crate::data::{ti_val, TEMPLATES};
    use crate::engine::hungarian::tactic_from_template;
    use crate::planning::instructions::{assign_pis, generate_tis};
    use crate::types::{Attr, Expectation, Lang, Player, Tactic};

    /// A back four with wingers, where the left winger is right-footed and the right winger and
    /// striker head well.
    fn setup() -> (Tactic, Vec<Player>) {
        let mut t = TEMPLATES
            .iter()
            .map(tactic_from_template)
            .find(|t| {
                ["DL", "AML", "AMR", "ST"]
                    .iter()
                    .all(|c| t.slots.iter().any(|s| s.ip_code == *c))
            })
            .expect("template with a back four and wingers");
        let players = t
            .slots
            .iter_mut()
            .map(|s| {
                let mut p = Player {
                    id: s.ip_code.clone(),
                    name: s.ip_code.clone(),
                    ..Default::default()
                };
                for &a in &Attr::ALL {
                    p.a.insert(a, 11.0);
                }
                match s.ip_code.as_str() {
                    "AML" => {
                        p.a.insert(Attr::Cro, 14.0);
                        p.meta.foot = Some("Right".into());
                    }
                    "AMR" | "ST" => {
                        p.a.insert(Attr::Jum, 14.0);
                        p.a.insert(Attr::Hea, 14.0);
                    }
                    _ => {}
                }
                s.pid = Some(p.id.clone());
                p
            })
            .collect();
        (t, players)
    }

    fn plan(t: &mut Tactic, ps: &[Player]) {
        assign_pis(t, ps, None, Lang::En);
        t.ti = generate_tis(t, ps, Expectation::Mid, Lang::En).ti;
    }

    fn has(t: &Tactic, code: &str, pi: &str) -> bool {
        t.slots
            .iter()
            .any(|s| s.ip_code == code && s.pis.iter().any(|p| p == pi))
    }

    fn player<'a>(ps: &'a mut [Player], id: &str) -> &'a mut Player {
        ps.iter_mut().find(|p| p.id == id).unwrap()
    }

    #[test]
    fn inverted_winger_and_two_headers_get_the_whole_pattern() {
        let (mut t, ps) = setup();
        plan(&mut t, &ps);
        assert!(has(&t, "AML", "Cross to far post"));
        assert!(has(&t, "AMR", "Target Far Post"));
        assert_eq!(ti_val(&t, "progress"), 0, "play down the crosser's side");
        assert_eq!(ti_val(&t, "support_runs"), 0, "underlap");
        assert!(crate::data::pi_violations(&t).is_empty());
    }

    #[test]
    fn pattern_stays_off_when_one_piece_is_missing() {
        type Break = fn(&mut [Player]);
        let breaks: [(&str, Break); 5] = [
            ("two-footed left winger", |ps| {
                player(ps, "AML").meta.foot = Some("Either".into())
            }),
            ("left-footed left winger", |ps| {
                player(ps, "AML").meta.foot = Some("Left".into())
            }),
            ("unknown foot", |ps| player(ps, "AML").meta.foot = None),
            ("poor crosser", |ps| {
                player(ps, "AML").a.insert(Attr::Cro, 9.0);
            }),
            ("only one header", |ps| {
                player(ps, "ST").a.insert(Attr::Hea, 6.0);
            }),
        ];
        for (name, break_it) in breaks {
            let (mut t, mut ps) = setup();
            break_it(&mut ps);
            plan(&mut t, &ps);
            assert!(!has(&t, "AML", "Cross to far post"), "{name}");
            assert_eq!(ti_val(&t, "support_runs"), 1, "{name}");
        }
    }
}
