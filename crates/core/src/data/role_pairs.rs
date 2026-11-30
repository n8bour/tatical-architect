//! Curated IP/OOP role-pair synergy (FM26/FM27), ported from the web project's
//! `evaluatePairSynergy`. Bonuses are in role-fit score points (0..100 scale), so they
//! can be added directly to a combined IP/OOP fit score.

use crate::data::role_by_id;
use crate::data::role_profiles::role_profile;
use crate::types::{Role, RoleTag};

/// Synergy of one slot's IP role paired with its OOP role.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PairSynergy {
    /// Fit-score points added to the pair (negative = penalty).
    pub bonus: f32,
    pub note_pt: &'static str,
    pub note_en: &'static str,
}

struct Curated {
    ip: &'static str,
    oop: &'static str,
    bonus: f32,
    note_pt: &'static str,
    note_en: &'static str,
}

const CURATED: &[Curated] = &[
    Curated { ip: "bpgk", oop: "swk", bonus: 3.0, note_pt: "Par moderno de guarda-redes com linha alta: quebra o pressing com a bola nos pés e varre a profundidade sem ela.", note_en: "Modern high-line keeper pair: breaks press on the ball and sweeps depth off it." },
    Curated { ip: "nngk", oop: "lhk", bonus: 2.5, note_pt: "Par puro de bloco baixo: zero risco na construção aliado a defesa de remates na linha de golo.", note_en: "Pure low-block keeper pair: zero build-up risk paired with goal-line shot-stopping." },
    Curated { ip: "bpcb", oop: "scb", bonus: 2.0, note_pt: "Central proativo: sai para ganhar duelos sem bola e quebra linhas com ela.", note_en: "Proactive front-foot CB: steps out to win duels OOP and breaks lines IP." },
    Curated { ip: "cb_ip", oop: "ccb", bonus: 2.0, note_pt: "Central âncora disciplinado: segura a rest-defence na posse e cobre a profundidade sem bola.", note_en: "Disciplined anchor CB: holds rest-defence IP and sweeps depth OOP." },
    Curated { ip: "ocb", oop: "cwcb", bonus: 1.5, note_pt: "Especialista de linha de três pelos corredores: equilibra as sobreposições com cobertura do corredor lateral.", note_en: "Wide back-three specialist balancing overlapping runs with wide channel cover." },
    Curated { ip: "ifb", oop: "hfb", bonus: 3.0, note_pt: "Âncora perfeita da linha de três: fica fechado junto aos centrais nas duas fases.", note_en: "Seamless back-three anchor: stays tucked beside CBs in both phases." },
    Curated { ip: "wb_ip", oop: "pfb", bonus: 2.0, note_pt: "Dupla de alta energia na linha lateral: bloqueia as armadilhas de pressing pelo exterior e sobrepõe alto.", note_en: "High-energy touchline pair locking outside pressing traps and overlapping high." },
    Curated { ip: "awb", oop: "prwb", bonus: 2.5, note_pt: "Ala incansável de linha alta que domina toda a linha lateral nas duas fases.", note_en: "Relentless high-line wing-back dominating the entire touchline both ways." },
    Curated { ip: "iwb", oop: "fb_oop", bonus: 2.0, note_pt: "Entra para o pivô central na posse e recupera limpo para o alinhamento normal de linha de quatro sem bola.", note_en: "Inverts into central pivot IP then recovers cleanly to standard back-four alignment OOP." },
    Curated { ip: "dlp", oop: "sdm", bonus: 3.0, note_pt: "Par ideal de pivô único: dita o ritmo na posse e sela a Zona 14 sem bola sem se deixar arrastar.", note_en: "Ideal single-pivot pair: dictates tempo IP and seals Zone 14 OOP without getting dragged out." },
    Curated { ip: "dm_ip", oop: "sdm", bonus: 2.5, note_pt: "Escudo central sólido como rocha que trava as transições nas duas fases.", note_en: "Rock-solid central shield locking transitions in both phases." },
    Curated { ip: "hb", oop: "ddm", bonus: 2.5, note_pt: "Híbrido central/médio defensivo: ancora a linha de três na construção e uma linha de cinco sem bola.", note_en: "Hybrid CB/DM anchoring a back three in build-up and a back five without the ball." },
    Curated { ip: "b2b", oop: "pcm", bonus: 2.5, note_pt: "Médio de alto motor e pressing: invade a área na posse e caça a bola sem ela.", note_en: "High-engine pressing midfielder crashing the box IP and hunting the ball OOP." },
    Curated { ip: "chm", oop: "pcm", bonus: 2.0, note_pt: "Corredor agressivo de meio-espaço que se junta naturalmente à primeira vaga de pressing.", note_en: "Aggressive half-space runner who seamlessly joins the first pressing wave." },
    Curated { ip: "wcm", oop: "wccm", bonus: 3.0, note_pt: "Médio natural de corredor lateral: dá largura na posse e cobertura de flanco sem bola.", note_en: "Natural wide-channel midfielder providing IP width and OOP flank cover." },
    Curated { ip: "w_ip", oop: "tw", bonus: 2.5, note_pt: "Extremo disciplinado de linha lateral: estica o jogo na posse e dobra os laterais adversários sem bola.", note_en: "Disciplined touchline winger who stretches play IP and doubles up on opposing FBs OOP." },
    Curated { ip: "w_ip", oop: "twm", bonus: 2.5, note_pt: "Médio-ala incansável que une cruzamentos pela linha a um acompanhamento defensivo profundo.", note_en: "Tireless wide midfielder pairing touchline crossing with deep defensive tracking." },
    Curated { ip: "if_ip", oop: "iow", bonus: 2.0, note_pt: "Avançado letal em transição: fica alto no meio-espaço para rebentar por dentro nas perdas de bola.", note_en: "Lethal transition forward staying high in the half-space to burst inside on turnovers." },
    Curated { ip: "wf_ip", oop: "wow", bonus: 2.0, note_pt: "Saída explosiva pelo flanco: ameaça o segundo poste na posse e o espaço de contra-ataque sem ela.", note_en: "Explosive wide outlet threatening the far post IP and counter space OOP." },
    Curated { ip: "ap", oop: "tam", bonus: 1.5, note_pt: "Eixo criativo da Zona 14 que mesmo assim recua para o meio-campo e preserva os números do bloco.", note_en: "Creative Zone-14 hub who still drops into midfield to preserve block numbers." },
    Curated { ip: "cf_ip", oop: "tcf", bonus: 2.5, note_pt: "Avançado completo de pé na frente: lidera o pressing sem bola e fixa os centrais na posse.", note_en: "Complete front-foot striker leading the press OOP and pinning CBs IP." },
    Curated { ip: "chf", oop: "socf", bonus: 2.5, note_pt: "Ameaça de corrida em canal que estica os laterais adversários, em jogo aberto e em contra-ataques.", note_en: "Channel-running threat stretching opposing full-backs in both open play and counters." },
    Curated { ip: "poa", oop: "cocf", bonus: 2.0, note_pt: "Finalizador puro da última linha que poupa energia sem bola para estar pronto para lançamentos verticais diretos.", note_en: "Pure last-line finisher conserving energy OOP to stay ready for direct vertical releases." },
];

const fn syn(bonus: f32, note_pt: &'static str, note_en: &'static str) -> PairSynergy {
    PairSynergy { bonus, note_pt, note_en }
}

fn heuristic(ip: &Role, oop: &Role) -> PairSynergy {
    if ip.wide_cb != oop.wide_cb {
        return syn(
            -3.0,
            "Âmbito táctico misto de central lateral e central puro; verifique o alinhamento da linha de três.",
            "Mixed wide-CB and central-CB tactical scope; check back-three alignment.",
        );
    }
    if ip.has_tag(RoleTag::Rd) && oop.has_tag(RoleTag::Low) {
        return syn(
            2.0,
            "Âncora disciplinada nas duas fases: mantém a rest-defence e o espaçamento do bloco baixo compactos.",
            "Disciplined two-way anchor keeping rest-defence and low-block spacing tight.",
        );
    }
    if (ip.has_tag(RoleTag::Adv) || ip.has_tag(RoleTag::Run)) && oop.has_tag(RoleTag::Hp) {
        return syn(
            1.5,
            "Dupla de ritmo alto e pé na frente: corridas ofensivas agressivas com pressing imediato.",
            "High-tempo front-foot pairing combining aggressive attacking runs with immediate pressing.",
        );
    }
    if oop.has_tag(RoleTag::Out) && ip.has_tag(RoleTag::Run) {
        return syn(
            1.5,
            "Dupla pronta para a transição: minimiza a distância de recuperação para lançar rupturas verticais rápidas.",
            "Transition-ready pairing minimising recovery distance to spring fast vertical breaks.",
        );
    }
    // Compared in whole hundredths so the web's `> 1.1` threshold is exact for the 2-decimal profile data.
    let shift = ((role_profile(ip.id).depth - role_profile(oop.id).depth).abs() * 100.0).round();
    if shift > 110.0 {
        return syn(
            -1.5,
            "Grande deslocamento vertical entre as funções IP e OOP; exige muita Resistência e Capacidade de trabalho.",
            "Large vertical shift between IP and OOP duties; demands high Stamina and Work Rate.",
        );
    }
    syn(
        0.5,
        "Par equilibrado de duas fases, com funções neutras entre posse e sem bola.",
        "Balanced dual-phase pairing with neutral duties across both phases.",
    )
}

/// Synergy of pairing `ip_role` (in possession) with `oop_role` (out of possession).
/// Curated pairs win; otherwise profile heuristics apply. Unknown role ids get the +0.5 default.
pub fn pair_synergy(ip_role: &str, oop_role: &str) -> PairSynergy {
    if let Some(c) = CURATED.iter().find(|c| c.ip == ip_role && c.oop == oop_role) {
        return syn(c.bonus, c.note_pt, c.note_en);
    }
    match (role_by_id(ip_role), role_by_id(oop_role)) {
        (Some(ip), Some(oop)) => heuristic(ip, oop),
        _ => syn(
            0.5,
            "Par equilibrado de duas fases, com funções neutras entre posse e sem bola.",
            "Balanced dual-phase pairing with neutral duties across both phases.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::ROLES;
    use crate::types::Phase;

    #[test]
    fn curated_pairs_return_their_bonus() {
        let s = pair_synergy("dlp", "sdm");
        assert_eq!(s.bonus, 3.0);
        assert!(s.note_en.starts_with("Ideal single-pivot"));
        assert_eq!(pair_synergy("ifb", "hfb").bonus, 3.0);
        assert_eq!(pair_synergy("wcm", "wccm").bonus, 3.0);
        assert_eq!(pair_synergy("ap", "tam").bonus, 1.5);
    }

    #[test]
    fn curated_ids_exist_with_correct_phase() {
        assert_eq!(CURATED.len(), 23);
        for c in CURATED {
            let ip = role_by_id(c.ip).unwrap_or_else(|| panic!("unknown ip {}", c.ip));
            let oop = role_by_id(c.oop).unwrap_or_else(|| panic!("unknown oop {}", c.oop));
            assert_eq!(ip.phase, Phase::Ip, "{} must be IP", c.ip);
            assert_eq!(oop.phase, Phase::Oop, "{} must be OOP", c.oop);
            // The web lists b2b under DM and MC; the app keeps it DM-only, so b2b+pcm (MC) is a cross-group pair.
            if (c.ip, c.oop) != ("b2b", "pcm") {
                assert!(ip.groups.iter().any(|g| oop.groups.contains(g)), "{}+{} share no group", c.ip, c.oop);
            }
        }
    }

    #[test]
    fn heuristics_and_defaults() {
        // Unknown ids and plain same-group pairs fall back to the neutral default.
        assert_eq!(pair_synergy("nope", "sdm").bonus, 0.5);
        assert_eq!(pair_synergy("gk_ip", "gk_oop").bonus, 0.5);
        // Wide-CB vs central-CB mismatch is penalised, a curated wide pair is not.
        assert_eq!(pair_synergy("cb_ip", "cwcb").bonus, -3.0);
        assert_eq!(pair_synergy("ocb", "cwcb").bonus, 1.5);
        // RD + LOW heuristic.
        assert_eq!(pair_synergy("nncb", "ccb").bonus, 2.0);
        // Large IP<->OOP depth shift (awb 0.90 vs hwb -0.45).
        assert_eq!(pair_synergy("awb", "hwb").bonus, -1.5);
    }

    #[test]
    fn every_pair_resolves_to_finite_bonus_and_notes() {
        for ip in ROLES.iter().filter(|r| r.phase == Phase::Ip) {
            for oop in ROLES.iter().filter(|r| r.phase == Phase::Oop) {
                let s = pair_synergy(ip.id, oop.id);
                assert!(s.bonus.abs() <= 3.0 && !s.note_pt.is_empty() && !s.note_en.is_empty());
            }
        }
    }
}
