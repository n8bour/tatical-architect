//! Player Traits (Preferred Moves / PPMs) catalog, parser, and tactical conflict audit.
//!
//! Inspired by Crusadertsar (Ihor), RDF Tactics, and Zealand: player traits act as behavioral
//! overrides to role and team instructions and can fight the tactic when misaligned.

use crate::data::roles::role_by_id;
use crate::data::tactics_data::{slot_info, ti_val};
use crate::types::{
    Attr, AttrLookup, AuditCat, AuditFinding, Lang, Player, RoleTag, Severity, Tactic,
};
use std::collections::HashMap;

/// Static definition of a Football Manager player trait (PPM).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PpmSpec {
    pub id: &'static str,
    pub en: &'static str,
    pub pt: &'static str,
    pub aliases: &'static [&'static str],
}

/// Curated catalog of high-impact FM player traits affecting tactical behavior.
pub const PPM_CATALOG: &[PpmSpec] = &[
    PpmSpec {
        id: "holds_up_ball",
        en: "Holds Up Ball",
        pt: "Segura a Bola",
        aliases: &["holds up ball", "segura a bola", "aguenta a bola"],
    },
    PpmSpec {
        id: "dwells_on_ball",
        en: "Dwells On Ball",
        pt: "Demora a Soltar a Bola",
        aliases: &["dwells on ball", "demora a soltar a bola", "prende a bola"],
    },
    PpmSpec {
        id: "stops_play",
        en: "Stops Play",
        pt: "Pára o Jogo",
        aliases: &["stops play", "para o jogo", "pára o jogo"],
    },
    PpmSpec {
        id: "shoots_from_distance",
        en: "Tries Long Range Shots",
        pt: "Remata de Longe",
        aliases: &[
            "tries long range shots",
            "shoots from distance",
            "remata de longe",
            "remates de longe",
        ],
    },
    PpmSpec {
        id: "killer_balls",
        en: "Tries Killer Balls Often",
        pt: "Tenta Passes de Ruptura",
        aliases: &[
            "tries killer balls often",
            "killer balls",
            "tenta passes de ruptura",
            "passes de ruptura",
        ],
    },
    PpmSpec {
        id: "dictates_tempo",
        en: "Dictates Tempo",
        pt: "Dita o Ritmo",
        aliases: &["dictates tempo", "dita o ritmo"],
    },
    PpmSpec {
        id: "moves_into_channels",
        en: "Moves Into Channels",
        pt: "Move-se para os Corredores",
        aliases: &[
            "moves into channels",
            "move-se para os corredores",
            "move se para os corredores",
        ],
    },
    PpmSpec {
        id: "gets_forward",
        en: "Gets Forward Whenever Possible",
        pt: "Sobe Sempre que Possível",
        aliases: &[
            "gets forward whenever possible",
            "gets forward",
            "sobe sempre que possível",
            "sobe sempre que possivel",
        ],
    },
    PpmSpec {
        id: "stays_back",
        en: "Stays Back At All Times",
        pt: "Fica Sempre Atrás",
        aliases: &[
            "stays back at all times",
            "stays back",
            "fica sempre atrás",
            "fica sempre atras",
        ],
    },
    PpmSpec {
        id: "cuts_inside",
        en: "Cuts Inside From Both Wings",
        pt: "Corta para Dentro",
        aliases: &[
            "cuts inside from both wings",
            "cuts inside from left wing",
            "cuts inside from right wing",
            "cuts inside",
            "corta para dentro",
        ],
    },
    PpmSpec {
        id: "hugs_line",
        en: "Hugs Line",
        pt: "Cola-se à Linha",
        aliases: &["hugs line", "cola-se à linha", "cola se a linha"],
    },
    PpmSpec {
        id: "runs_with_ball_often",
        en: "Runs With Ball Often",
        pt: "Conduz a Bola com Frequência",
        aliases: &[
            "runs with ball often",
            "conduz a bola com frequência",
            "conduz a bola com frequencia",
        ],
    },
    PpmSpec {
        id: "runs_with_ball_rarely",
        en: "Runs With Ball Rarely",
        pt: "Raramente Conduz a Bola",
        aliases: &["runs with ball rarely", "raramente conduz a bola"],
    },
    PpmSpec {
        id: "comes_deep",
        en: "Comes Deep To Get Ball",
        pt: "Vem Buscar Jogo Atrás",
        aliases: &[
            "comes deep to get ball",
            "vem buscar jogo atrás",
            "vem buscar jogo atras",
        ],
    },
    PpmSpec {
        id: "arrives_late",
        en: "Arrives Late In Opponent's Area",
        pt: "Chega Tarde à Área",
        aliases: &[
            "arrives late in opponent's area",
            "arrives late in opponents area",
            "arrives late",
            "chega tarde à área",
            "chega tarde a area",
        ],
    },
    PpmSpec {
        id: "dives_into_tackles",
        en: "Dives Into Tackles",
        pt: "Atira-se para o Chão a Desarmar",
        aliases: &[
            "dives into tackles",
            "atira-se para o chão a desarmar",
            "atira se para o chao a desarmar",
        ],
    },
];

/// Look up a trait specification by canonical id.
pub fn ppm_by_id(id: &str) -> Option<&'static PpmSpec> {
    PPM_CATALOG.iter().find(|spec| spec.id == id)
}

/// Match a raw trait label to a canonical catalog id if recognized.
fn match_ppm_id(raw: &str) -> Option<&'static str> {
    let norm = raw
        .trim()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for spec in PPM_CATALOG {
        if spec.id == norm
            || spec.en.to_lowercase() == norm
            || spec.pt.to_lowercase() == norm
            || spec.aliases.contains(&norm.as_str())
        {
            return Some(spec.id);
        }
    }
    for spec in PPM_CATALOG {
        if spec.aliases.iter().any(|a| norm.contains(a)) {
            return Some(spec.id);
        }
    }
    None
}

/// Parse an FM exported trait cell (comma, semicolon, bullet, or slash separated) into
/// canonical catalog ids when recognized, keeping unknown trimmed labels otherwise.
pub fn parse_traits_cell(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split([',', ';', '•', '/', '\n']) {
        let trimmed = part.trim();
        let low = trimmed.to_lowercase();
        if trimmed.is_empty()
            || matches!(low.as_str(), "-" | "–" | "none" | "n/a" | "nenhuma" | "sem")
        {
            continue;
        }
        let val = match_ppm_id(trimmed)
            .map(str::to_string)
            .unwrap_or_else(|| trimmed.to_string());
        if !out.contains(&val) {
            out.push(val);
        }
    }
    out
}

/// Localized display label for a canonical trait id or unknown raw string.
pub fn trait_label(id_or_raw: &str, lang: Lang) -> String {
    if let Some(spec) = ppm_by_id(id_or_raw) {
        return match lang {
            Lang::Pt => spec.pt.to_string(),
            Lang::En => spec.en.to_string(),
        };
    }
    id_or_raw.to_string()
}

/// Check player traits (PPMs) of the active XI against roles, team instructions, and PIs.
/// All findings use `Severity::Warn` (never `Severity::Crit`).
pub fn audit_player_traits(tactic: &Tactic, players: &[Player], lang: Lang) -> Vec<AuditFinding> {
    if players.is_empty() {
        return Vec::new();
    }
    let pm: HashMap<&str, &Player> = players.iter().map(|p| (p.id.as_str(), p)).collect();
    let tempo = ti_val(tactic, "tempo");
    let att_trans = ti_val(tactic, "att_trans");
    let long_shots = ti_val(tactic, "long_shots");

    let box_n = tactic
        .slots
        .iter()
        .filter(|s| role_by_id(&s.ip).is_some_and(|r| r.has_tag(RoleTag::Box)))
        .count();
    let st_count = tactic
        .slots
        .iter()
        .filter(|s| slot_info(&tactic.ip_form, &s.ip_code).is_some_and(|si| si.group == crate::types::PosGroup::St))
        .count();
    let has_box_runner = tactic.slots.iter().any(|s| {
        matches!(s.ip.as_str(), "ss" | "if_ip" | "chm" | "chf")
            || role_by_id(&s.ip).is_some_and(|r| r.has_tag(RoleTag::Box))
    });

    let mut findings = Vec::new();
    for s in &tactic.slots {
        let Some(p) = s.pid.as_deref().and_then(|id| pm.get(id).copied()) else {
            continue;
        };
        if p.traits.is_empty() {
            continue;
        }
        let ip_role = role_by_id(&s.ip);
        let has_tag = |tag: RoleTag| ip_role.is_some_and(|r| r.has_tag(tag));
        let is_st = slot_info(&tactic.ip_form, &s.ip_code)
            .is_some_and(|si| si.group == crate::types::PosGroup::St);
        let has_pi = |pi: &str| s.pis.iter().any(|x| x == pi);

        let is_rd_anchor = has_tag(RoleTag::Rd) || has_tag(RoleTag::ToCb) || has_pi("Hold position");
        let is_adv_or_box = has_tag(RoleTag::Adv) || has_tag(RoleTag::Box);

        for raw in &p.traits {
            let id = match_ppm_id(raw).unwrap_or(raw.as_str());
            let label = trait_label(id, lang);
            match id {
                "holds_up_ball" | "dwells_on_ball" | "stops_play"
                    if tempo >= 3 || att_trans == 2 =>
                {
                    findings.push(AuditFinding {
                        cat: AuditCat::Squad,
                        sev: Severity::Warn,
                        title: match lang {
                            Lang::Pt => format!("Característica em conflito: {} ({label})", p.name),
                            Lang::En => format!("Trait conflict: {} ({label})", p.name),
                        },
                        text: match lang {
                            Lang::Pt => format!(
                                "«{label}» trava a bola e pode contrariar o ritmo alto ou o contra-ataque."
                            ),
                            Lang::En => format!(
                                "“{label}” slows possession and can fight high tempo or counter-attacking transitions."
                            ),
                        },
                        fix: Some(match lang {
                            Lang::Pt => "Considere retirar a característica ou usar ritmo mais equilibrado.".to_string(),
                            Lang::En => "Consider retraining the trait or lowering tempo slightly.".to_string(),
                        }),
                    });
                }
                "shoots_from_distance"
                    if (long_shots == 0 && p.attr(Attr::Lon).unwrap_or(0.0) < 14.0)
                        || has_pi("Shoot less") =>
                {
                    findings.push(AuditFinding {
                        cat: AuditCat::Squad,
                        sev: Severity::Warn,
                        title: match lang {
                            Lang::Pt => format!("Característica em conflito: {} ({label})", p.name),
                            Lang::En => format!("Trait conflict: {} ({label})", p.name),
                        },
                        text: match lang {
                            Lang::Pt => "Tenta remates de longe apesar da instrução ou de baixa qualidade de remate.".to_string(),
                            Lang::En => "Attempts long shots despite discouraged shooting or modest Long Shots.".to_string(),
                        },
                        fix: Some(match lang {
                            Lang::Pt => "Retire «Remata de Longe» no treino ou aceite menor eficiência de remate.".to_string(),
                            Lang::En => "Train off “Tries Long Range Shots” or keep him away from shoot-less zones.".to_string(),
                        }),
                    });
                }
                "gets_forward" if is_rd_anchor => {
                    findings.push(AuditFinding {
                        cat: AuditCat::Squad,
                        sev: Severity::Warn,
                        title: match lang {
                            Lang::Pt => format!("Característica em conflito: {} ({label})", p.name),
                            Lang::En => format!("Trait conflict: {} ({label})", p.name),
                        },
                        text: match lang {
                            Lang::Pt => format!(
                                "Em {} tem função de rest-defence, mas «{label}» empurra-o à frente da bola.",
                                s.ip_code
                            ),
                            Lang::En => format!(
                                "At {} he anchors rest-defence, yet “{label}” pulls him ahead of the ball.",
                                s.ip_code
                            ),
                        },
                        fix: Some(match lang {
                            Lang::Pt => "Use um papel mais ofensivo ou coloque um jogador mais contido na âncora.".to_string(),
                            Lang::En => "Use an advancing role here or put a more disciplined holder at the anchor.".to_string(),
                        }),
                    });
                }
                "stays_back" if is_adv_or_box => {
                    findings.push(AuditFinding {
                        cat: AuditCat::Squad,
                        sev: Severity::Warn,
                        title: match lang {
                            Lang::Pt => format!("Característica em conflito: {} ({label})", p.name),
                            Lang::En => format!("Trait conflict: {} ({label})", p.name),
                        },
                        text: match lang {
                            Lang::Pt => format!(
                                "Em {} o papel pede projeção ofensiva, mas «{label}» segura o jogador atrás.",
                                s.ip_code
                            ),
                            Lang::En => format!(
                                "At {} the role demands forward runs, yet “{label}” keeps him anchored deep.",
                                s.ip_code
                            ),
                        },
                        fix: Some(match lang {
                            Lang::Pt => "Mude o papel para um mais contido ou troque o jogador deste corredor.".to_string(),
                            Lang::En => "Switch to a holding role or move a more progressive runner into this slot.".to_string(),
                        }),
                    });
                }
                "comes_deep" if is_st && st_count == 1 && (!has_box_runner || box_n <= 1) => {
                    findings.push(AuditFinding {
                        cat: AuditCat::Squad,
                        sev: Severity::Warn,
                        title: match lang {
                            Lang::Pt => format!("Característica em conflito: {} ({label})", p.name),
                            Lang::En => format!("Trait conflict: {} ({label})", p.name),
                        },
                        text: match lang {
                            Lang::Pt => "Avançado único vem buscar jogo atrás sem apoio suficiente a atacar a área.".to_string(),
                            Lang::En => "Lone striker drops deep without enough teammates attacking the box behind him.".to_string(),
                        },
                        fix: Some(match lang {
                            Lang::Pt => "Junte um Shadow Striker, Inside Forward ou Channel Midfielder a atacar o espaço vazio.".to_string(),
                            Lang::En => "Pair him with a Shadow Striker, Inside Forward, or Channel Midfielder attacking the vacated space.".to_string(),
                        }),
                    });
                }
                "runs_with_ball_often"
                    if has_pi("Dribble less")
                        || p.attr(Attr::Dri).is_some_and(|d| d > 0.0 && d < 11.0) =>
                {
                    findings.push(AuditFinding {
                        cat: AuditCat::Squad,
                        sev: Severity::Warn,
                        title: match lang {
                            Lang::Pt => format!("Característica em conflito: {} ({label})", p.name),
                            Lang::En => format!("Trait conflict: {} ({label})", p.name),
                        },
                        text: match lang {
                            Lang::Pt => "Conduz a bola com frequência apesar de Drible baixo ou instrução para driblar menos.".to_string(),
                            Lang::En => "Carries the ball frequently despite low Dribbling or a dribble-less instruction.".to_string(),
                        },
                        fix: Some(match lang {
                            Lang::Pt => "Retire a característica ou priorize passes rápidos e simples.".to_string(),
                            Lang::En => "Train off the trait or assign a simpler passing role.".to_string(),
                        }),
                    });
                }
                _ => {}
            }
        }
    }

    findings
}
