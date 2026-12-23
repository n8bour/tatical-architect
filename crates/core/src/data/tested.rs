//! What the best tested FM27 tactics have in common, used by the tactic generator.
//!
//! Roles and shapes: metaFM results on 27.2.1 (480 ranked tactics, equal squads). Instructions: the
//! same leaders, FM-Arena's playbook, and DeliciousFM's one-change-at-a-time test (308,448 matches),
//! where 14 instructions scored more than all 22.

use crate::types::PosGroup;

/// `(in possession, out of possession)` shapes of the leading tactics. The in-possession shapes are
/// only used with these partners: on their own they would defend with two or three at the back.
pub const TESTED_SHAPES: [(&str, &str); 7] = [
    ("2-3-2-3 DM", "5-2-3 WB"),
    ("2-3-2-3 DM", "5-2-3"),
    ("2-5-3 DM", "5-2-3 WB"),
    ("2-4-1-3 DM", "5-2-3 WB"),
    ("3-4-3 DM", "5-2-3 WB"),
    ("3-4-3 DM", "5-2-3"),
    ("3-3-1-3 DM", "5-2-3 WB"),
];

pub fn is_tested_shape(ip_form: &str, oop_form: &str) -> bool {
    TESTED_SHAPES.contains(&(ip_form, oop_form))
}

/// In-possession roles the leading tactics use in a position. Full-backs and wing-backs are rare
/// there, so theirs are the two with the best median. No clear winner for wide forwards.
pub const fn tested_ip_roles(group: PosGroup) -> &'static [&'static str] {
    match group {
        PosGroup::Gk => &["bpgk", "gk_ip"],
        PosGroup::Dc => &["bpcb", "ocb"],
        PosGroup::DLr => &["pwb"],
        PosGroup::WbLr => &["pwb", "awb"],
        PosGroup::Dm => &["dm_ip"],
        PosGroup::Mc => &["am_ip", "chm"],
        PosGroup::MLr => &["w_ip"],
        PosGroup::Amc => &["ss", "am_ip", "chm"],
        PosGroup::AmLr => &[],
        PosGroup::St => &["cf_ip", "chf"],
    }
}

/// One team instruction of the leading tactics: option index in `TEAM_INSTRUCTIONS` and why.
pub struct TestedTi {
    pub key: &'static str,
    pub opt: usize,
    pub pt: &'static str,
    pub en: &'static str,
}

/// Instructions left out on purpose cost points when tested alone: Work Ball Into Box (-8.1 a
/// season), Much Shorter Passing (-5.3), Discourage Dribbling (-4.7), Outside trap (-3.4).
pub const TESTED_TIS: [TestedTi; 12] = [
    TestedTi {
        key: "passing",
        opt: 3,
        pt: "As melhores táticas testadas no FM27 jogam directo.",
        en: "The best tested FM27 tactics play direct.",
    },
    TestedTi {
        key: "tempo",
        opt: 4,
        pt: "Ritmo muito alto: comum a quase todas as melhores táticas testadas.",
        en: "Much higher tempo: shared by almost every top tested tactic.",
    },
    TestedTi {
        key: "width",
        opt: 0,
        pt: "Ataque muito estreito: 15 das 16 melhores táticas do FM-Arena.",
        en: "Much narrower attack: 15 of FM-Arena's 16 top tactics.",
    },
    TestedTi {
        key: "crossing",
        opt: 0,
        pt: "Cruzamentos rasteiros: a escolha das melhores táticas testadas.",
        en: "Low crosses: the choice of the top tested tactics.",
    },
    TestedTi {
        key: "long_shots",
        opt: 0,
        pt: "Menos remates de longe: a bola chega à área.",
        en: "Fewer long shots: the ball reaches the box.",
    },
    TestedTi {
        key: "dribbling",
        opt: 2,
        pt: "Incentiva o drible: desencorajá-lo custou 4,7 pontos por época em testes.",
        en: "Encourage dribbling: discouraging it cost 4.7 points a season in tests.",
    },
    TestedTi {
        key: "goal_kicks",
        opt: 0,
        pt: "Pontapés de baliza curtos, como nas melhores táticas testadas.",
        en: "Short goal kicks, as in the top tested tactics.",
    },
    TestedTi {
        key: "gk_target",
        opt: 0,
        pt: "O guarda-redes começa pelos centrais.",
        en: "The keeper starts through the centre-backs.",
    },
    TestedTi {
        key: "loe",
        opt: 2,
        pt: "Pressão alta: usada pelas 10 melhores táticas do metaFM.",
        en: "High press: used by metaFM's 10 best tactics.",
    },
    TestedTi {
        key: "dline",
        opt: 1,
        pt: "Linha mais baixa atrás da pressão alta: menos espaço nas costas.",
        en: "A lower line behind the high press: less space in behind.",
    },
    TestedTi {
        key: "def_trans",
        opt: 0,
        pt: "Reagrupa na perda: usado pelas 10 melhores táticas do metaFM.",
        en: "Regroup after losing the ball: used by metaFM's 10 best tactics.",
    },
    TestedTi {
        key: "cross_eng",
        opt: 0,
        pt: "Convida cruzamentos, como as melhores táticas testadas.",
        en: "Invite crosses, as the top tested tactics do.",
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{role_by_id, role_fits, ti_by_key};
    use crate::engine::hungarian::match_formations;
    use crate::types::Phase;

    #[test]
    fn tested_roles_and_instructions_exist() {
        for group in PosGroup::ALL {
            for id in tested_ip_roles(group) {
                let role = role_by_id(id).unwrap_or_else(|| panic!("unknown role {id}"));
                assert!(
                    role_fits(role, group, Phase::Ip, None, true),
                    "{id} at {group:?}"
                );
            }
        }
        for ti in &TESTED_TIS {
            let def = ti_by_key(ti.key).unwrap_or_else(|| panic!("unknown TI {}", ti.key));
            assert!(ti.opt < def.opts.len() && ti.opt != def.def, "{}", ti.key);
        }
    }

    /// Players must drop into the same places as in the tested tactics.
    #[test]
    fn tested_shapes_move_players_as_the_tested_tactics_do() {
        let drops = |ip: &str, oop: &str, code: &str| {
            match_formations(ip, oop)
                .into_iter()
                .find(|(from, _)| from == code)
                .map(|(_, to)| to)
                .unwrap_or_else(|| panic!("{code} missing in {ip}"))
        };
        for (ip, oop) in TESTED_SHAPES {
            let (left, right) = if oop == "5-2-3" {
                ("DL", "DR")
            } else {
                ("WBL", "WBR")
            };
            for (from, to) in [
                ("ML", left),
                ("MR", right),
                ("STL", "AML"),
                ("ST", "AMC"),
                ("STR", "AMR"),
                ("DCL", "DCL"),
                ("DCR", "DCR"),
            ] {
                assert_eq!(drops(ip, oop, from), to, "{ip} -> {oop}: {from}");
            }
            // With two centre-backs the holding midfielder completes the back five.
            let holder = drops(ip, oop, "DM");
            assert_eq!(
                holder == "DC",
                ip.starts_with('2'),
                "{ip} -> {oop}: DM drops to {holder}"
            );
        }
    }
}
