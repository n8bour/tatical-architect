//! What the best tested FM27 tactics have in common, used by the tactic generator.
//!
//! Roles and shapes: metaFM results on 27.2.1 (480 ranked tactics, equal squads). Instructions: the
//! median points per game of those tactics by setting, the 11 tactics leading on 24 Dec 2026 (17 to
//! 22 instructions each), and DeliciousFM's one-change-at-a-time test (308,448 matches, one tactic),
//! where 14 instructions beat both all 22 (+2.8 points a season) and only 4 (+5.6). The medians
//! compare different tactics, so they show what goes with points, not what causes them.
//! Links are in `data::sources`.

use crate::data::ti_by_key;
use crate::types::PosGroup;
use std::collections::BTreeMap;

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

/// Preferred in-possession roles for each position, used as a soft tie-breaker (+2 fit) rather
/// than a ban on other roles. Combines the roles common in metaFM's top tactics (`bpcb`, `ocb`,
/// `pwb`, `awb`, `dm_ip`, `am_ip`, `chm`, `w_ip`, `ss`, `cf_ip`, `chf`) with standard back-four
/// and midfield roles (`cb_ip`, `fb_ip`, `wb_ip`, `iwb`, `dlp`, `hb`, `cm_ip`) so conventional
/// shapes are not penalised. Wide forwards are chosen purely by player fit.
pub const fn tested_ip_roles(group: PosGroup) -> &'static [&'static str] {
    match group {
        PosGroup::Gk => &["bpgk", "gk_ip"],
        PosGroup::Dc => &["bpcb", "cb_ip", "ocb"],
        PosGroup::DLr => &["fb_ip", "wb_ip", "iwb", "pwb"],
        PosGroup::WbLr => &["wb_ip", "awb", "pwb"],
        PosGroup::Dm => &["dm_ip", "dlp", "hb"],
        PosGroup::Mc => &["cm_ip", "chm", "am_ip"],
        PosGroup::MLr => &["w_ip"],
        PosGroup::Amc => &["ss", "am_ip", "chm"],
        PosGroup::AmLr => &[],
        PosGroup::St => &["cf_ip", "chf"],
    }
}

/// In-possession roles of the leading metaFM tactics (role guides, 27 Dec 2026; 129 tactics), used
/// by the generator in match-engine mode. Deep-Lying Playmaker, False Nine, Deep-Lying Forward,
/// Poacher and Target Forward appear in none of the top 100. `wide_cb` is an outer centre-back of
/// a back three.
pub const fn leading_ip_roles(group: PosGroup, wide_cb: bool) -> &'static [&'static str] {
    match group {
        PosGroup::Gk => &["gk_ip", "bpgk"],
        PosGroup::Dc if wide_cb => &["ocb", "bpcb"],
        PosGroup::Dc => &["bpcb"],
        PosGroup::DLr => &["pwb"],
        PosGroup::WbLr => &["pwb", "awb"],
        PosGroup::Dm => &["dm_ip"],
        PosGroup::Mc => &["cm_ip", "chm", "am_ip"],
        PosGroup::MLr => &["w_ip"],
        PosGroup::Amc => &["am_ip", "ss", "chm"],
        PosGroup::AmLr => &["if_ip", "w_ip"],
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

/// Instructions that cost points on their own in tests. Opponent advice never suggests them.
pub fn costs_points(key: &str, opt: usize) -> bool {
    matches!(
        (key, opt),
        ("patience", 2) | ("passing", 0) | ("dribbling", 0) | ("press_trap", 2)
    )
}

/// Complexity spent on tested settings. metaFM's tactic pages show an in-game team complexity of 43
/// to 59 out of 100 for the leaders, which use nearly all of them. Inference: a squad can absorb
/// them, so they do not count against its limit.
pub fn tested_complexity(ti: &BTreeMap<String, usize>) -> f32 {
    TESTED_TIS
        .iter()
        .filter(|x| ti.get(x.key) == Some(&x.opt))
        .filter_map(|x| ti_by_key(x.key))
        .map(|d| ti[d.key].abs_diff(d.def) as f32 * d.cx)
        .sum()
}

/// Core shared by the best tested FM27 tactics at every strength level, as favourite and underdog.
/// `planning::instructions` steps away from it when the players cannot carry a setting, or to play
/// for set pieces with a tall side (the tests used default set pieces, so they cannot judge that).
/// Instructions left out on purpose cost points when tested alone: Work Ball Into Box (-8.1 a
/// season), Much Shorter Passing (-5.3), Discourage Dribbling (-4.7), Outside trap (-3.4).
pub const TESTED_TIS: [TestedTi; 19] = [
    TestedTi {
        key: "passing",
        opt: 3,
        pt: "Passe mais directo: 2,11 pontos por jogo em testes, contra 1,71 no normal e 1,56 no curto.",
        en: "More direct passing: 2.11 points a game in tests, against 1.71 on default and 1.56 shorter.",
    },
    TestedTi {
        key: "tempo",
        opt: 4,
        pt: "Ritmo muito alto: 2,13 pontos por jogo em testes, contra 1,77 no alto.",
        en: "Much higher tempo: 2.13 points a game in tests, against 1.77 for higher.",
    },
    TestedTi {
        key: "width",
        opt: 0,
        pt: "Ataque muito estreito: 2,15 pontos por jogo em testes, contra 1,86 no estreito.",
        en: "Much narrower attack: 2.15 points a game in tests, against 1.86 for narrower.",
    },
    TestedTi {
        key: "att_trans",
        opt: 0,
        pt: "Mantém a forma ao recuperar: 2,14 pontos por jogo em testes, contra 1,64 no contra-ataque.",
        en: "Hold shape after winning the ball: 2.14 points a game in tests, against 1.64 for counter-attack.",
    },
    TestedTi {
        key: "buildup",
        opt: 0,
        pt: "Sair a jogar pela pressão: 2,10 pontos por jogo em testes, contra 1,70 no normal.",
        en: "Play through the press: 2.10 points a game in tests, against 1.70 on default.",
    },
    TestedTi {
        key: "goal_kicks",
        opt: 0,
        pt: "Pontapés de baliza curtos: usados por todas as táticas no topo dos testes.",
        en: "Short goal kicks: used by every tactic at the top of the tests.",
    },
    TestedTi {
        key: "gk_target",
        opt: 0,
        pt: "O guarda-redes joga nos centrais: comum às táticas no topo dos testes.",
        en: "The keeper plays to the centre-backs: common at the top of the tests.",
    },
    TestedTi {
        key: "gk_speed",
        opt: 2,
        pt: "Reposição rápida do guarda-redes: usada pela maioria das táticas no topo dos testes.",
        en: "Quick keeper distribution: used by most tactics at the top of the tests.",
    },
    TestedTi {
        key: "reception",
        opt: 0,
        pt: "Passe para o espaço: comum às táticas no topo dos testes.",
        en: "Pass into space: common at the top of the tests.",
    },
    TestedTi {
        key: "crossing",
        opt: 0,
        pt: "Cruzamentos rasteiros: usados por todas as táticas no topo dos testes.",
        en: "Low crosses: used by every tactic at the top of the tests.",
    },
    TestedTi {
        key: "set_pieces",
        opt: 0,
        pt: "Mantém a bola em jogo: comum às táticas no topo dos testes.",
        en: "Keep the ball in play: common at the top of the tests.",
    },
    TestedTi {
        key: "timewaste",
        opt: 0,
        pt: "Menos perdas de tempo: comum às táticas no topo dos testes.",
        en: "Less time wasting: common at the top of the tests.",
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
        key: "loe",
        opt: 2,
        pt: "Pressão alta: comum às táticas no topo dos testes.",
        en: "High press: common at the top of the tests.",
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
        pt: "Reagrupa na perda: 2,12 pontos por jogo em testes, contra 1,63 no counter-press.",
        en: "Regroup after losing the ball: 2.12 points a game in tests, against 1.63 for counter-press.",
    },
    TestedTi {
        key: "trigger",
        opt: 4,
        pt: "Pressiona muito mais: comum às táticas no topo dos testes.",
        en: "Press much more often: common at the top of the tests.",
    },
    TestedTi {
        key: "cross_eng",
        opt: 0,
        pt: "Convida cruzamentos: usado por todas as táticas no topo dos testes.",
        en: "Invite crosses: used by every tactic at the top of the tests.",
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{role_by_id, role_fits};
    use crate::engine::hungarian::match_formations;
    use crate::types::Phase;

    #[test]
    fn tested_roles_and_instructions_exist() {
        for group in PosGroup::ALL {
            let leading = [true, false].map(|wide| leading_ip_roles(group, wide)).concat();
            for id in tested_ip_roles(group).iter().chain(&leading) {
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
