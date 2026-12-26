//! Player-instruction rules: which position groups may carry each PI, which attributes
//! it relies on, and which PIs are mutually exclusive. Ported from the web project's
//! `instructions.ts` (`allowedGroups`, `need`, `incompatibleWith`). PIs are identified by the
//! same `name` strings stored in `SlotAssignment::pis`.

use crate::data::i18n::pi_name;
use crate::data::roles::group_name;
use crate::data::tactics_data::group_of;
use crate::types::{Attr, Lang, PosGroup, Tactic};

/// Rule entry of one player instruction.
pub struct PiRule {
    pub name: &'static str,
    pub groups: &'static [PosGroup],
    pub need: &'static [Attr],
    pub conflicts: &'static [&'static str],
}

const OUTFIELD: &[PosGroup] = &[
    PosGroup::Dc,
    PosGroup::DLr,
    PosGroup::WbLr,
    PosGroup::Dm,
    PosGroup::Mc,
    PosGroup::MLr,
    PosGroup::Amc,
    PosGroup::AmLr,
    PosGroup::St,
];

const ALL: &[PosGroup] = &[
    PosGroup::Gk,
    PosGroup::Dc,
    PosGroup::DLr,
    PosGroup::WbLr,
    PosGroup::Dm,
    PosGroup::Mc,
    PosGroup::MLr,
    PosGroup::Amc,
    PosGroup::AmLr,
    PosGroup::St,
];

const WIDE: &[PosGroup] = &[PosGroup::DLr, PosGroup::WbLr, PosGroup::MLr, PosGroup::AmLr];

const FORWARD_RUNNERS: &[PosGroup] = &[
    PosGroup::Mc,
    PosGroup::MLr,
    PosGroup::Amc,
    PosGroup::AmLr,
    PosGroup::St,
];

/// Rule table for the 25 PIs, in the same order as `PLAYER_INSTRUCTIONS`.
pub const PI_RULES: [PiRule; 25] = [
    PiRule {
        name: "Shoot more",
        groups: OUTFIELD,
        need: &[Attr::Lon, Attr::Fin, Attr::Tec, Attr::Cmp],
        conflicts: &["Shoot less"],
    },
    PiRule {
        name: "Shoot less",
        groups: OUTFIELD,
        need: &[Attr::Pas, Attr::Dec, Attr::Tea, Attr::Vis],
        conflicts: &["Shoot more"],
    },
    PiRule {
        name: "Dribble more",
        groups: OUTFIELD,
        need: &[Attr::Dri, Attr::Agi, Attr::Bal, Attr::Fla, Attr::Acc],
        conflicts: &["Dribble less"],
    },
    PiRule {
        name: "Dribble less",
        groups: OUTFIELD,
        need: &[Attr::Pas, Attr::Fir, Attr::Dec, Attr::Tea],
        conflicts: &["Dribble more"],
    },
    PiRule {
        name: "Take more risks",
        groups: ALL,
        need: &[Attr::Pas, Attr::Vis, Attr::Dec, Attr::Tec, Attr::Cmp],
        conflicts: &["Take fewer risks"],
    },
    PiRule {
        name: "Take fewer risks",
        groups: ALL,
        need: &[Attr::Cmp, Attr::Dec, Attr::Pas, Attr::Cnt],
        conflicts: &["Take more risks"],
    },
    PiRule {
        name: "Cross from byline",
        groups: WIDE,
        need: &[Attr::Cro, Attr::Acc, Attr::Pac, Attr::Dri, Attr::Agi],
        conflicts: &["Cross from deep"],
    },
    PiRule {
        name: "Cross from deep",
        groups: WIDE,
        need: &[Attr::Cro, Attr::Vis, Attr::Tec, Attr::Dec],
        conflicts: &["Cross from byline"],
    },
    PiRule {
        name: "Cross to far post",
        groups: &[
            PosGroup::DLr,
            PosGroup::WbLr,
            PosGroup::MLr,
            PosGroup::Amc,
            PosGroup::AmLr,
        ],
        need: &[Attr::Cro, Attr::Vis, Attr::Tec],
        conflicts: &[],
    },
    PiRule {
        name: "Roam from position",
        groups: &[
            PosGroup::Dm,
            PosGroup::Mc,
            PosGroup::MLr,
            PosGroup::Amc,
            PosGroup::AmLr,
            PosGroup::St,
        ],
        need: &[Attr::Otb, Attr::Dec, Attr::Ant, Attr::Vis, Attr::Sta],
        conflicts: &["Hold position"],
    },
    PiRule {
        name: "Stay wider",
        groups: &[
            PosGroup::Dc,
            PosGroup::DLr,
            PosGroup::WbLr,
            PosGroup::Mc,
            PosGroup::MLr,
            PosGroup::Amc,
            PosGroup::AmLr,
            PosGroup::St,
        ],
        need: &[Attr::Cro, Attr::Dri, Attr::Otb, Attr::Pac],
        conflicts: &["Sit narrower"],
    },
    PiRule {
        name: "Sit narrower",
        groups: WIDE,
        need: &[Attr::Fir, Attr::Pas, Attr::Otb, Attr::Dec, Attr::Tec],
        conflicts: &["Stay wider"],
    },
    PiRule {
        name: "Hold position",
        groups: &[
            PosGroup::Dc,
            PosGroup::DLr,
            PosGroup::WbLr,
            PosGroup::Dm,
            PosGroup::Mc,
            PosGroup::MLr,
            PosGroup::Amc,
            PosGroup::AmLr,
        ],
        need: &[Attr::Pos, Attr::Cnt, Attr::Dec, Attr::Ant, Attr::Tea],
        conflicts: &[
            "Get further forward",
            "Arrive Late",
            "Move into channels",
            "Roam from position",
            "Attack the Defensive Line",
            "Target Near Post",
            "Target Centre",
            "Target Far Post",
        ],
    },
    PiRule {
        name: "Get further forward",
        groups: &[
            PosGroup::Dc,
            PosGroup::DLr,
            PosGroup::WbLr,
            PosGroup::Dm,
            PosGroup::Mc,
            PosGroup::MLr,
            PosGroup::Amc,
            PosGroup::AmLr,
        ],
        need: &[Attr::Otb, Attr::Sta, Attr::Wor, Attr::Acc, Attr::Ant],
        conflicts: &["Hold position"],
    },
    PiRule {
        name: "Move into channels",
        groups: &[PosGroup::Mc, PosGroup::Amc, PosGroup::AmLr, PosGroup::St],
        need: &[Attr::Otb, Attr::Acc, Attr::Pac, Attr::Ant, Attr::Dri],
        conflicts: &["Hold position"],
    },
    PiRule {
        name: "Press more",
        groups: OUTFIELD,
        need: &[Attr::Wor, Attr::Sta, Attr::Agg, Attr::Acc, Attr::Ant, Attr::Tea],
        conflicts: &["Press less"],
    },
    PiRule {
        name: "Press less",
        groups: OUTFIELD,
        need: &[Attr::Pos, Attr::Cnt, Attr::Dec],
        conflicts: &["Press more"],
    },
    PiRule {
        name: "Mark tighter",
        groups: OUTFIELD,
        need: &[Attr::Mar, Attr::Ant, Attr::Cnt, Attr::Agi, Attr::Acc],
        conflicts: &[],
    },
    PiRule {
        name: "Tackle harder",
        groups: OUTFIELD,
        need: &[Attr::Tck, Attr::Agg, Attr::Bra, Attr::Str, Attr::Dec],
        conflicts: &["Ease off tackles"],
    },
    PiRule {
        name: "Ease off tackles",
        groups: OUTFIELD,
        need: &[Attr::Pos, Attr::Ant, Attr::Cnt, Attr::Dec],
        conflicts: &["Tackle harder"],
    },
    PiRule {
        name: "Arrive Late",
        groups: &[
            PosGroup::Dm,
            PosGroup::Mc,
            PosGroup::MLr,
            PosGroup::Amc,
            PosGroup::AmLr,
        ],
        need: &[Attr::Otb, Attr::Ant, Attr::Sta, Attr::Fin, Attr::Dec],
        conflicts: &["Hold position", "Attack the Defensive Line"],
    },
    PiRule {
        name: "Attack the Defensive Line",
        groups: &[PosGroup::MLr, PosGroup::Amc, PosGroup::AmLr, PosGroup::St],
        need: &[Attr::Otb, Attr::Ant, Attr::Acc, Attr::Pac, Attr::Cmp],
        conflicts: &["Hold position", "Arrive Late"],
    },
    PiRule {
        name: "Target Near Post",
        groups: FORWARD_RUNNERS,
        need: &[Attr::Ant, Attr::Otb, Attr::Acc, Attr::Fin],
        conflicts: &["Target Centre", "Target Far Post", "Hold position"],
    },
    PiRule {
        name: "Target Centre",
        groups: FORWARD_RUNNERS,
        need: &[Attr::Jum, Attr::Hea, Attr::Str, Attr::Otb, Attr::Ant],
        conflicts: &["Target Near Post", "Target Far Post", "Hold position"],
    },
    PiRule {
        name: "Target Far Post",
        groups: FORWARD_RUNNERS,
        need: &[Attr::Otb, Attr::Ant, Attr::Jum, Attr::Hea, Attr::Fin],
        conflicts: &["Target Near Post", "Target Centre", "Hold position"],
    },
];

fn rule(pi: &str) -> Option<&'static PiRule> {
    PI_RULES.iter().find(|r| r.name == pi)
}

/// May `pi` be set on a player in position group `g`? Unknown PI names are not restricted.
pub fn pi_allowed(pi: &str, g: PosGroup) -> bool {
    rule(pi).is_none_or(|r| r.groups.contains(&g))
}

/// PIs that cannot be combined with `pi` on the same player.
pub fn pi_conflicts(pi: &str) -> &'static [&'static str] {
    rule(pi).map_or(&[], |r| r.conflicts)
}

/// Attributes `pi` relies on (the player should be strong in them).
pub fn pi_need(pi: &str) -> &'static [Attr] {
    rule(pi).map_or(&[], |r| r.need)
}

/// First entry of `existing` that conflicts with `pi` (never `pi` itself).
pub fn pi_conflict_in<'a>(pi: &str, existing: &'a [String]) -> Option<&'a str> {
    let c = pi_conflicts(pi);
    existing
        .iter()
        .map(String::as_str)
        .find(|e| *e != pi && c.contains(e))
}

/// Why `pi` cannot be added to a slot of group `g` that already carries `existing`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PiViolationKind {
    NotAllowed { group: PosGroup },
    Conflict { other: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PiViolation {
    /// Index into `Tactic::slots`.
    pub slot_idx: usize,
    /// IP position code of the slot (`"GK"`, `"AMR"`, ...).
    pub code: String,
    pub pi: String,
    pub kind: PiViolationKind,
}

impl PiViolation {
    /// One-line bilingual description.
    pub fn message(&self, lang: Lang) -> String {
        let pi = pi_name(&self.pi, lang);
        match &self.kind {
            PiViolationKind::NotAllowed { group } => {
                let g = group_name(*group, lang);
                match lang {
                    Lang::Pt => format!("{}: «{pi}» não é permitida a «{g}»", self.code),
                    Lang::En => format!("{}: “{pi}” is not allowed for {g}", self.code),
                }
            }
            PiViolationKind::Conflict { other } => {
                let o = pi_name(other, lang);
                match lang {
                    Lang::Pt => format!("{}: «{pi}» é incompatível com «{o}»", self.code),
                    Lang::En => format!("{}: “{pi}” conflicts with “{o}”", self.code),
                }
            }
        }
    }
}

/// Hover/tip text for a PI that is blocked on a slot of group `g` holding `existing`;
/// `None` when it can be set.
pub fn pi_block_reason(pi: &str, g: PosGroup, existing: &[String], lang: Lang) -> Option<String> {
    if !pi_allowed(pi, g) {
        let gn = group_name(g, lang);
        return Some(match lang {
            Lang::Pt => format!("Não permitida a «{gn}»"),
            Lang::En => format!("Not allowed for {gn}"),
        });
    }
    pi_conflict_in(pi, existing).map(|o| {
        let on = pi_name(o, lang);
        match lang {
            Lang::Pt => format!("Incompatível com «{on}»"),
            Lang::En => format!("Conflicts with “{on}”"),
        }
    })
}

/// Every rule violation in `t`: PIs on a position group that may not carry them, and
/// mutually exclusive pairs on one player (reported once per pair).
pub fn pi_violations(t: &Tactic) -> Vec<PiViolation> {
    let mut out = Vec::new();
    for (slot_idx, s) in t.slots.iter().enumerate() {
        let g = group_of(&s.ip_code);
        for (i, pi) in s.pis.iter().enumerate() {
            if !pi_allowed(pi, g) {
                out.push(PiViolation {
                    slot_idx,
                    code: s.ip_code.clone(),
                    pi: pi.clone(),
                    kind: PiViolationKind::NotAllowed { group: g },
                });
            }
            let c = pi_conflicts(pi);
            for other in &s.pis[i + 1..] {
                if other != pi && c.contains(&other.as_str()) {
                    out.push(PiViolation {
                        slot_idx,
                        code: s.ip_code.clone(),
                        pi: pi.clone(),
                        kind: PiViolationKind::Conflict {
                            other: other.clone(),
                        },
                    });
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::tactics_data::PLAYER_INSTRUCTIONS;
    use crate::types::SlotAssignment;

    fn slot(code: &str, pis: &[&str]) -> SlotAssignment {
        SlotAssignment {
            ip_code: code.into(),
            oop_code: code.into(),
            pis: pis.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    fn tactic(slots: Vec<SlotAssignment>) -> Tactic {
        Tactic {
            slots,
            ..Default::default()
        }
    }

    #[test]
    fn every_pi_has_one_rule_in_order() {
        for (def, r) in PLAYER_INSTRUCTIONS.iter().zip(PI_RULES.iter()) {
            assert_eq!(def.name, r.name);
            assert!(!r.groups.is_empty());
            assert!(!r.need.is_empty());
        }
    }

    #[test]
    fn conflicts_are_symmetric_and_name_real_pis() {
        for r in &PI_RULES {
            for c in r.conflicts {
                assert!(rule(c).is_some(), "{} names unknown PI {c}", r.name);
                assert!(
                    pi_conflicts(c).contains(&r.name),
                    "{} -> {c} is not symmetric",
                    r.name
                );
            }
        }
    }

    #[test]
    fn conflicting_pair_yields_conflict_violation_once() {
        let t = tactic(vec![slot("MC", &["Hold position", "Get further forward"])]);
        let v = pi_violations(&t);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].pi, "Hold position");
        assert_eq!(
            v[0].kind,
            PiViolationKind::Conflict {
                other: "Get further forward".into()
            }
        );
    }

    #[test]
    fn striker_only_pi_on_goalkeeper_is_not_allowed() {
        let t = tactic(vec![slot("GK", &["Attack the Defensive Line"])]);
        let v = pi_violations(&t);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].kind, PiViolationKind::NotAllowed { group: PosGroup::Gk });
        assert!(!pi_allowed("Attack the Defensive Line", PosGroup::Gk));
        assert!(pi_allowed("Attack the Defensive Line", PosGroup::St));
        assert!(!pi_allowed("Cross from byline", PosGroup::St));
    }

    #[test]
    fn valid_tactic_has_no_violations() {
        let t = tactic(vec![
            slot("GK", &["Take fewer risks"]),
            slot("ST", &["Shoot more", "Attack the Defensive Line", "Press more"]),
        ]);
        assert!(pi_violations(&t).is_empty());
    }

    #[test]
    fn block_reason_names_conflict() {
        let ex = vec!["Press less".to_string()];
        assert!(pi_block_reason("Press more", PosGroup::St, &ex, Lang::En)
            .unwrap()
            .contains("Press less"));
        assert!(pi_block_reason("Press less", PosGroup::St, &ex, Lang::En).is_none());
    }
}
