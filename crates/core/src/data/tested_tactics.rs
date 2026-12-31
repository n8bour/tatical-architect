//! Complete tested FM27 tactics. The generator takes them whole and only chooses the players: tests
//! compare whole tactics, and none shows that a role or an instruction keeps its value in another
//! shape. Read from metaFM on 27 Dec 2026 (FM 27.2.1, 6,976 matches each).

use super::tested::TESTED_TIS;
use crate::types::{Mentality, SlotAssignment, Tactic};
use std::collections::BTreeMap;

/// One player: in-possession slot and role, out-of-possession slot and role, instructions.
pub struct TestedSlot {
    pub ip_code: &'static str,
    pub ip: &'static str,
    pub oop_code: &'static str,
    pub oop: &'static str,
    pub pis: &'static [&'static str],
}

pub struct TestedTactic {
    pub name: &'static str,
    pub author: &'static str,
    /// Combined points per game over metaFM's four tests.
    pub ppg: f64,
    pub ip_form: &'static str,
    pub oop_form: &'static str,
    /// Team instructions on top of [`TESTED_TIS`], which every one of these tactics uses.
    pub extra_ti: &'static [(&'static str, usize)],
    pub slots: [TestedSlot; 11],
    /// Settings of the original that the app has no instruction for.
    pub by_hand_pt: &'static str,
    pub by_hand_en: &'static str,
}

const fn slot(
    ip_code: &'static str,
    ip: &'static str,
    oop_code: &'static str,
    oop: &'static str,
    pis: &'static [&'static str],
) -> TestedSlot {
    TestedSlot {
        ip_code,
        ip,
        oop_code,
        oop,
        pis,
    }
}

const WINGER: &[&str] = &[
    "Dribble more",
    "Get further forward",
    "Shoot less",
    "Cross to far post",
    "Cross from byline",
    "Arrive Late",
    "Tackle harder",
];

/// The first one is the generator's base: the 3-1-3-3.
pub const TESTED_TACTICS: [TestedTactic; 2] = [
    TestedTactic {
        name: "LXS 3133 WB",
        author: "LLXS",
        ppg: 2.247,
        ip_form: "3-4-3 DM",
        oop_form: "5-2-3 WB",
        extra_ti: &[("support_runs", 0)],
        slots: [
            slot("GK", "bpgk", "GK", "swk", &[]),
            slot(
                "DCL",
                "ocb",
                "DCL",
                "cb_oop",
                &["Shoot less", "Take more risks", "Press less", "Tackle harder"],
            ),
            slot("DC", "bpcb", "DC", "ccb", &["Shoot less"]),
            slot(
                "DCR",
                "ocb",
                "DCR",
                "cb_oop",
                &["Shoot less", "Take more risks", "Press less", "Tackle harder"],
            ),
            slot(
                "DM",
                "dm_ip",
                "DMR",
                "dm_oop",
                &["Shoot less", "Take more risks", "Tackle harder"],
            ),
            slot("ML", "w_ip", "WBL", "wb_oop", WINGER),
            slot("MC", "chm", "DML", "dm_oop", &["Get further forward", "Tackle harder"]),
            slot("MR", "w_ip", "WBR", "wb_oop", WINGER),
            slot(
                "STL",
                "cf_ip",
                "AML",
                "w_oop",
                &["Attack the Defensive Line", "Press more", "Tackle harder"],
            ),
            slot(
                "ST",
                "cf_ip",
                "AMC",
                "am_oop",
                &[
                    "Target Near Post",
                    "Attack the Defensive Line",
                    "Press more",
                    "Tackle harder",
                ],
            ),
            slot("STR", "chf", "AMR", "w_oop", &["Press more", "Tackle harder"]),
        ],
        by_hand_pt: "passe mais curto no guarda-redes e nos centrais, passe mais directo no médio defensivo, avançados laterais a atacar o seu lado da área, e marcação aos médios (DMR ao AMCL, DML ao AMCR, AMC ao DMC)",
        by_hand_en: "shorter passing for the keeper and centre-backs, more direct passing for the defensive midfielder, wide strikers attacking their own side of the box, and marking of midfielders (DMR on AMCL, DML on AMCR, AMC on DMC)",
    },
    TestedTactic {
        name: "LXS 2143 v29.6 WB",
        author: "LLXS",
        ppg: 2.230,
        ip_form: "2-5-3 DM",
        oop_form: "5-2-3 WB",
        extra_ti: &[("support_runs", 2)],
        slots: [
            slot("GK", "gk_ip", "GK", "swk", &["Take fewer risks"]),
            slot("DCL", "bpcb", "DCL", "cb_oop", &["Press less"]),
            slot("DCR", "bpcb", "DCR", "cb_oop", &["Press less"]),
            slot("DM", "dm_ip", "DC", "cb_oop", &["Shoot less", "Press less"]),
            slot(
                "ML",
                "w_ip",
                "WBL",
                "wb_oop",
                &[
                    "Dribble more",
                    "Get further forward",
                    "Shoot less",
                    "Cross to far post",
                    "Cross from byline",
                    "Arrive Late",
                    "Press less",
                    "Tackle harder",
                ],
            ),
            slot("MCL", "am_ip", "DML", "dm_oop", RUNNER),
            slot("MCR", "am_ip", "DMR", "dm_oop", RUNNER),
            slot(
                "MR",
                "w_ip",
                "WBR",
                "wb_oop",
                &[
                    "Dribble more",
                    "Get further forward",
                    "Shoot less",
                    "Cross to far post",
                    "Cross from byline",
                    "Arrive Late",
                    "Press less",
                    "Tackle harder",
                ],
            ),
            slot("STL", "cf_ip", "AML", "wow", STRIKER),
            slot(
                "ST",
                "cf_ip",
                "AMC",
                "am_oop",
                &[
                    "Take more risks",
                    "Target Near Post",
                    "Attack the Defensive Line",
                    "Press more",
                    "Tackle harder",
                ],
            ),
            slot("STR", "cf_ip", "AMR", "wow", STRIKER),
        ],
        by_hand_pt: "passe mais curto no guarda-redes, os dois médios a cruzar ao segundo poste, avançados laterais a atacar o seu lado da área, e marcação aos médios (DMR ao AMCL, DML ao AMCR, AMC ao DMC)",
        by_hand_en: "shorter passing for the keeper, both central midfielders crossing to the far post, wide strikers attacking their own side of the box, and marking of midfielders (DMR on AMCL, DML on AMCR, AMC on DMC)",
    },
];

const RUNNER: &[&str] = &[
    "Move into channels",
    "Get further forward",
    "Take more risks",
    "Tackle harder",
];
const STRIKER: &[&str] = &[
    "Take more risks",
    "Attack the Defensive Line",
    "Press more",
    "Tackle harder",
];

impl TestedTactic {
    /// Every team instruction it changes, by key.
    pub fn team_instructions(&self) -> BTreeMap<String, usize> {
        TESTED_TIS
            .iter()
            .map(|x| (x.key, x.opt))
            .chain(self.extra_ti.iter().copied())
            .map(|(k, v)| (k.to_string(), v))
            .collect()
    }

    /// The tactic with no players yet.
    pub fn tactic(&self) -> Tactic {
        Tactic {
            name: self.name.to_string(),
            ip_form: self.ip_form.to_string(),
            oop_form: self.oop_form.to_string(),
            ment: Mentality::Attacking,
            ti: self.team_instructions(),
            slots: self
                .slots
                .iter()
                .map(|s| SlotAssignment {
                    ip_code: s.ip_code.to_string(),
                    oop_code: s.oop_code.to_string(),
                    ip: s.ip.to_string(),
                    oop: s.oop.to_string(),
                    pid: None,
                    pis: s.pis.iter().map(|p| p.to_string()).collect(),
                })
                .collect(),
            ..Tactic::default()
        }
    }
}

/// The tested tactic `t` is, unchanged, whoever plays in it.
pub fn matching_tested_tactic(t: &Tactic) -> Option<&'static TestedTactic> {
    TESTED_TACTICS.iter().find(|x| {
        t.ip_form == x.ip_form
            && t.oop_form == x.oop_form
            && t.ment == Mentality::Attacking
            && t.ti == x.team_instructions()
            && x.slots.iter().all(|s| {
                t.slots.iter().any(|o| {
                    o.ip_code == s.ip_code
                        && o.ip == s.ip
                        && o.oop_code == s.oop_code
                        && o.oop == s.oop
                        && o.pis.len() == s.pis.len()
                        && s.pis.iter().all(|p| o.pis.iter().any(|q| q == p))
                })
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::pi_rules::pi_violations;
    use crate::data::{role_by_id, role_fits, slot_info, ti_by_key};
    use crate::types::Phase;
    use std::collections::HashSet;

    #[test]
    fn tested_tactics_are_valid_and_complete() {
        for x in &TESTED_TACTICS {
            let t = x.tactic();
            assert!(pi_violations(&t).is_empty(), "{}", x.name);
            let oop: HashSet<&str> = x.slots.iter().map(|s| s.oop_code).collect();
            assert_eq!(oop.len(), 11, "{}", x.name);
            for s in &x.slots {
                for (form, code, role, phase) in [
                    (x.ip_form, s.ip_code, s.ip, Phase::Ip),
                    (x.oop_form, s.oop_code, s.oop, Phase::Oop),
                ] {
                    let m = slot_info(form, code).unwrap_or_else(|| panic!("{form} {code}"));
                    let r = role_by_id(role).unwrap_or_else(|| panic!("{role}"));
                    assert!(
                        role_fits(r, m.group, phase, Some(code), m.wide_cb),
                        "{role} at {code}"
                    );
                }
            }
            for (key, opt) in &t.ti {
                assert!(*opt < ti_by_key(key).unwrap().opts.len(), "{key}");
            }
            assert_eq!(matching_tested_tactic(&t).unwrap().name, x.name);
        }
    }
}
