//! Team and player instructions for generated tactics: the settings the best tested tactics share
//! (`data::tested`), adaptations calibrated against the squad's actual league and relative strength
//! when a [`LeagueContext`] is available, and focused player instructions.

use crate::data::pi_rules::{pi_allowed, pi_conflicts};
use crate::data::tested::TESTED_TIS;
use crate::data::{l, role_by_id, slot_info, ti_by_key, ti_val, TEAM_INSTRUCTIONS};
use crate::engine::audit::{complexity_cap, shape_gap, SHAPE_GAP_COUNTER_PRESS_MAX};
use crate::engine::insights::sp_aerial;
use crate::engine::scoring::complexity_of;
use crate::types::{
    Attr, AttrLookup, Expectation, Lang, LeagueContext, Mentality, Player, PosGroup,
    RelativeStrength, Role, RoleTag, Side, SlotAssignment, SlotMeta, Tactic,
};
use std::collections::{BTreeMap, HashMap};

pub struct GeneratedTis {
    pub ti: BTreeMap<String, usize>,
    pub reasons: BTreeMap<String, String>,
    pub ment: Mentality,
    pub ment_why: String,
}

impl GeneratedTis {
    /// Sets an instruction and its reason; the game default is stored as "not set".
    fn set(&mut self, key: &str, opt: usize, why: impl Into<String>) {
        if ti_by_key(key).is_some_and(|d| d.def == opt) {
            self.ti.remove(key);
        } else {
            self.ti.insert(key.to_string(), opt);
        }
        self.reasons.insert(key.to_string(), why.into());
    }
}

/// A starter with his slot and roles.
struct Starter<'a> {
    idx: usize,
    p: &'a Player,
    slot: SlotMeta,
    ip: &'static Role,
    oop: &'static Role,
}

fn starters<'a>(t: &Tactic, players: &'a [Player]) -> Vec<Starter<'a>> {
    let by_id: HashMap<&str, &Player> = players.iter().map(|p| (p.id.as_str(), p)).collect();
    t.slots
        .iter()
        .enumerate()
        .filter_map(|(idx, s)| {
            Some(Starter {
                idx,
                p: s.pid.as_deref().and_then(|id| by_id.get(id).copied())?,
                slot: slot_info(&t.ip_form, &s.ip_code)?,
                ip: role_by_id(&s.ip)?,
                oop: role_by_id(&s.oop)?,
            })
        })
        .collect()
}

pub(super) fn avg_of_player(p: &Player, attrs: &[Attr]) -> Option<f64> {
    let (mut s, mut n) = (0.0f64, 0usize);
    for &k in attrs {
        if let Some(v) = p.attr(k) {
            s += v as f64;
            n += 1;
        }
    }
    (n > 0).then(|| s / n as f64)
}

/// Average of `attrs` over the starters matching `pick`.
fn avg_where(
    xi: &[Starter<'_>],
    pick: impl Fn(&Starter<'_>) -> bool,
    attrs: &[Attr],
) -> Option<f64> {
    let vals: Vec<f64> = xi
        .iter()
        .filter(|x| pick(x))
        .filter_map(|x| avg_of_player(x.p, attrs))
        .collect();
    (!vals.is_empty()).then(|| vals.iter().sum::<f64>() / vals.len() as f64)
}

fn xi_iq(xi: &[Starter<'_>]) -> Option<f32> {
    const IQ_ATTRS: [Attr; 6] = [
        Attr::Dec,
        Attr::Ant,
        Attr::Tea,
        Attr::Pos,
        Attr::Otb,
        Attr::Cnt,
    ];
    avg_where(xi, |_| true, &IQ_ATTRS).map(|v| v as f32)
}

pub fn generate_tis(t: &Tactic, players: &[Player], exp: Expectation, lang: Lang) -> GeneratedTis {
    generate_tis_with_league(t, players, exp, None, lang)
}

pub fn generate_tis_with_league(
    t: &Tactic,
    players: &[Player],
    exp: Expectation,
    league: Option<&LeagueContext>,
    lang: Lang,
) -> GeneratedTis {
    let xi = starters(t, players);
    let mut ment = exp.mentality();
    let mut ment_adjusted = false;
    if let Some(lg) = league {
        if exp == Expectation::Mid
            && lg.strength == RelativeStrength::Dominant
            && lg.ca_delta() >= 7.0
        {
            ment = Mentality::Positive;
            ment_adjusted = true;
        } else if exp == Expectation::Top
            && lg.strength == RelativeStrength::Underdog
            && lg.ca_delta() <= -4.0
        {
            ment = Mentality::Balanced;
            ment_adjusted = true;
        }
    }
    let ment_why = match (lang, league, ment_adjusted) {
        (Lang::Pt, Some(lg), true) => format!(
            "{} ajustado a {} (#{}/{} em {}, {} · {:+.1} CA vs média). A mentalidade altera o risco/largura/ritmo com bola e a altura base da linha e pressão sem bola.",
            exp.label(lang),
            ment.as_str(),
            lg.strength_rank,
            lg.club_count,
            lg.name,
            lg.strength.label(lang),
            lg.ca_delta()
        ),
        (Lang::En, Some(lg), true) => format!(
            "{} adjusted to {} (#{}/{} in {}, {} · {:+.1} CA vs average). Mentality shifts both in-possession risk/width/tempo and out-of-possession line/press baseline.",
            exp.label(lang),
            ment.as_str(),
            lg.strength_rank,
            lg.club_count,
            lg.name,
            lg.strength.label(lang),
            lg.ca_delta()
        ),
        (Lang::Pt, Some(lg), false) => format!(
            "{}: {} (#{}/{} em {}, {} · {:+.1} CA vs média). A mentalidade altera tanto o risco/largura/ritmo com bola como a altura base da linha e pressão sem bola.",
            exp.label(lang),
            ment.as_str(),
            lg.strength_rank,
            lg.club_count,
            lg.name,
            lg.strength.label(lang),
            lg.ca_delta()
        ),
        (Lang::En, Some(lg), false) => format!(
            "{}: {} (#{}/{} in {}, {} · {:+.1} CA vs average). Mentality shifts both in-possession risk/width/tempo and out-of-possession line/press baseline.",
            exp.label(lang),
            ment.as_str(),
            lg.strength_rank,
            lg.club_count,
            lg.name,
            lg.strength.label(lang),
            lg.ca_delta()
        ),
        (Lang::Pt, None, _) => format!(
            "{}: {}. A mentalidade altera tanto o risco/largura/ritmo com bola como a altura base da linha e pressão sem bola.",
            exp.label(lang),
            ment.as_str()
        ),
        (Lang::En, None, _) => format!(
            "{}: {}. Mentality shifts both in-possession risk/width/tempo and out-of-possession line/press baseline.",
            exp.label(lang),
            ment.as_str()
        ),
    };
    let mut out = GeneratedTis {
        ti: BTreeMap::new(),
        reasons: BTreeMap::new(),
        ment,
        ment_why,
    };
    let default_why = l(
        lang,
        "Fica no normal: em testes, menos instruções deram mais pontos.",
        "Left on default: in tests, fewer instructions scored more points.",
    );
    for d in &TEAM_INSTRUCTIONS {
        out.set(d.key, d.def, default_why);
    }
    for x in &TESTED_TIS {
        out.set(x.key, x.opt, l(lang, x.pt, x.en));
    }
    adapt_to_attack(&mut out, &xi, league, lang);
    adapt_to_defence(&mut out, t, &xi, exp, league, lang);
    trim_to_complexity(&mut out, t, &xi, league, lang);
    out
}

/// In-possession choices shaped by both the formation and what these players do best.
fn adapt_to_attack(
    out: &mut GeneratedTis,
    xi: &[Starter<'_>],
    league: Option<&LeagueContext>,
    lang: Lang,
) {
    adapt_passing_and_width(out, xi, league, lang);
    adapt_final_third(out, xi, league, lang);
    adapt_buildup_and_flanks(out, xi, league, lang);
}

fn adapt_passing_and_width(
    out: &mut GeneratedTis,
    xi: &[Starter<'_>],
    league: Option<&LeagueContext>,
    lang: Lang,
) {
    let outfield = |x: &Starter<'_>| x.slot.group != PosGroup::Gk;
    let front = |x: &Starter<'_>| {
        matches!(
            x.slot.group,
            PosGroup::St | PosGroup::AmLr | PosGroup::Amc | PosGroup::MLr
        )
    };
    let tech = avg_where(xi, outfield, &[Attr::Pas, Attr::Tec, Attr::Fir, Attr::Cmp]);
    let pace = avg_where(xi, outfield, &[Attr::Pac, Attr::Acc]);

    if let Some(lg) = league {
        let te = tech.unwrap_or(lg.league_tech as f64);
        let pa = pace.unwrap_or(lg.league_pace as f64);
        let d_tech = te - lg.league_tech as f64;
        let d_pace = pa - lg.league_pace as f64;
        if lg.strength == RelativeStrength::Dominant && d_tech >= 1.4 && te >= 12.0 && d_pace < 0.8
        {
            out.set(
                "passing",
                1,
                match lang {
                    Lang::Pt => format!(
                        "Equipa dominante e mais técnica que a liga ({te:.1} vs {:.1}): passe curto controla o jogo.",
                        lg.league_tech
                    ),
                    Lang::En => format!(
                        "Dominant side far more technical than the league ({te:.1} vs {:.1}): shorter passing controls matches.",
                        lg.league_tech
                    ),
                },
            );
            out.set(
                "tempo",
                3,
                match lang {
                    Lang::Pt => format!(
                        "Superioridade técnica ({te:.1} vs {:.1}): ritmo alto preserva precisão no passe curto.",
                        lg.league_tech
                    ),
                    Lang::En => format!(
                        "Technical edge ({te:.1} vs {:.1}): higher tempo keeps shorter passes crisp and accurate.",
                        lg.league_tech
                    ),
                },
            );
        } else if (d_tech >= 0.8 && d_pace <= 0.0)
            || (lg.strength == RelativeStrength::Dominant && d_tech >= 0.5 && d_pace < 0.8)
        {
            out.set(
                "passing",
                2,
                match lang {
                    Lang::Pt => format!(
                        "XI mais técnico que a média da liga ({te:.1} vs {:.1}) sem grande vantagem de velocidade ({pa:.1} vs {:.1}): passe equilibrado.",
                        lg.league_tech, lg.league_pace
                    ),
                    Lang::En => format!(
                        "XI is more technical than the league ({te:.1} vs {:.1}) without a clear pace edge ({pa:.1} vs {:.1}): balanced passing.",
                        lg.league_tech, lg.league_pace
                    ),
                },
            );
            out.set(
                "tempo",
                3,
                l(
                    lang,
                    "Equipa técnica: ritmo alto em vez de muito alto preserva a precisão.",
                    "Technical side: higher tempo rather than much higher preserves accuracy.",
                ),
            );
        } else if lg.league_avg_ca > 0.0 && lg.league_avg_ca < 105.0 && te < 10.5 {
            out.set(
                "passing",
                3,
                match lang {
                    Lang::Pt => format!(
                        "Escalão baixo (CA médio {:.0}) e técnica {te:.1}: passe directo evita perdas caras.",
                        lg.league_avg_ca
                    ),
                    Lang::En => format!(
                        "Lower tier (avg CA {:.0}) and tech {te:.1}: direct passing avoids costly turnovers.",
                        lg.league_avg_ca
                    ),
                },
            );
            out.set(
                "tempo",
                3,
                l(
                    lang,
                    "Nível técnico limitado no escalão: ritmo alto em vez de muito alto reduz erros forçados.",
                    "Lower-tier technical level: higher tempo instead of much higher cuts forced errors.",
                ),
            );
        } else {
            out.set(
                "passing",
                3,
                match lang {
                    Lang::Pt => format!(
                        "Passe mais directo (técnica {te:.1} vs liga {:.1}, ritmo {pa:.1} vs {:.1}): lidera os testes FM27.",
                        lg.league_tech, lg.league_pace
                    ),
                    Lang::En => format!(
                        "More direct passing (tech {te:.1} vs league {:.1}, pace {pa:.1} vs {:.1}): leads FM27 tests.",
                        lg.league_tech, lg.league_pace
                    ),
                },
            );
        }

        if lg.strength == RelativeStrength::Underdog {
            if let Some(fp) = avg_where(xi, front, &[Attr::Pac, Attr::Acc]) {
                if fp >= lg.league_cb_pace as f64 + 0.6 {
                    out.set(
                        "att_trans",
                        2,
                        match lang {
                            Lang::Pt => format!(
                                "Outsider com ataque ({fp:.1}) mais rápido que os centrais da liga ({:.1}): contra-ataque.",
                                lg.league_cb_pace
                            ),
                            Lang::En => format!(
                                "Underdog with attack ({fp:.1}) faster than league centre-backs ({:.1}): counter-attack.",
                                lg.league_cb_pace
                            ),
                        },
                    );
                }
            }
        }
    } else {
        let technical_slow = matches!((tech, pace), (Some(te), Some(pa)) if te >= 13.0 && pa < 12.5);
        if technical_slow {
            out.set(
                "passing",
                2,
                l(
                    lang,
                    "XI mais técnico do que rápido: passe equilibrado em vez de directo.",
                    "XI is more technical than quick: balanced passing instead of direct.",
                ),
            );
            out.set(
                "tempo",
                3,
                l(
                    lang,
                    "Equipa técnica: ritmo alto em vez de muito alto preserva a precisão no passe curto.",
                    "Technical side: higher tempo rather than much higher keeps short passes accurate.",
                ),
            );
        } else {
            out.set(
                "passing",
                3,
                l(
                    lang,
                    "Passe mais directo: as melhores táticas testadas no FM27 jogam directo.",
                    "More direct passing: the best tested FM27 tactics play direct.",
                ),
            );
        }
    }

    let has_wide_forwards = xi.iter().any(|x| x.slot.group == PosGroup::AmLr);
    let striker_count = xi.iter().filter(|x| x.slot.group == PosGroup::St).count();
    if striker_count >= 2 || !has_wide_forwards {
        out.set(
            "width",
            0,
            l(
                lang,
                "Ataque muito estreito: combina com frente compacta e lidera os testes.",
                "Much narrower attack: fits a compact front line and leads in tests.",
            ),
        );
    } else {
        out.set(
            "width",
            1,
            l(
                lang,
                "Ataque ligeiramente estreito: mantém combinações curtas sem abafar os extremos.",
                "Narrower attack: keeps combinations close without suffocating the wingers.",
            ),
        );
    }
}

fn adapt_final_third(
    out: &mut GeneratedTis,
    xi: &[Starter<'_>],
    league: Option<&LeagueContext>,
    lang: Lang,
) {
    let front = |x: &Starter<'_>| {
        matches!(
            x.slot.group,
            PosGroup::St | PosGroup::AmLr | PosGroup::Amc | PosGroup::MLr
        )
    };
    let strikers = |x: &Starter<'_>| x.slot.group == PosGroup::St;
    let has_target = xi.iter().any(|x| x.ip.id == "tf");
    let st_aerial = avg_where(xi, strikers, &[Attr::Hea, Attr::Jum, Attr::Str]);
    let front_dri = avg_where(xi, front, &[Attr::Dri, Attr::Agi]);
    let front_pace = avg_where(xi, front, &[Attr::Pac, Attr::Acc]);

    if let Some(lg) = league {
        let air_lim = (lg.league_cb_air as f64 + 1.0).max(10.5);
        if has_target || st_aerial.is_some_and(|v| v >= air_lim) {
            let st_val = st_aerial.unwrap_or(air_lim);
            out.set(
                "crossing",
                1,
                match lang {
                    Lang::Pt => format!(
                        "Referência ou jogo aéreo superior ({st_val:.1} vs centrais da liga {:.1}): cruzamentos variados.",
                        lg.league_cb_air
                    ),
                    Lang::En => format!(
                        "Target forward or aerial edge ({st_val:.1} vs league centre-backs {:.1}): mixed crosses.",
                        lg.league_cb_air
                    ),
                },
            );
        } else {
            out.set(
                "crossing",
                0,
                match lang {
                    Lang::Pt => format!(
                        "Sem vantagem aérea clara sobre os centrais da liga ({:.1}): cruzamentos rasteiros.",
                        lg.league_cb_air
                    ),
                    Lang::En => format!(
                        "No clear aerial edge over league centre-backs ({:.1}): low crosses.",
                        lg.league_cb_air
                    ),
                },
            );
        }
        let dri_lim = (lg.league_dri as f64 - 1.2).max(8.0);
        if let Some(d) = front_dri.filter(|&v| v <= dri_lim || v <= 9.5) {
            out.set(
                "dribbling",
                1,
                match lang {
                    Lang::Pt => format!(
                        "Drible na frente ({d:.1}) abaixo da liga ({:.1}): fica no normal.",
                        lg.league_dri
                    ),
                    Lang::En => format!(
                        "Dribbling up front ({d:.1}) trails the league ({:.1}): left on default.",
                        lg.league_dri
                    ),
                },
            );
        }
        let space_lim = (lg.league_cb_pace as f64 + 1.0).max(10.5);
        if let Some(fp) = front_pace.filter(|&v| v >= space_lim) {
            out.set(
                "reception",
                0,
                match lang {
                    Lang::Pt => format!(
                        "Ataque ({fp:.1}) mais rápido que os centrais da liga ({:.1}): passe para o espaço.",
                        lg.league_cb_pace
                    ),
                    Lang::En => format!(
                        "Attack ({fp:.1}) quicker than league centre-backs ({:.1}): pass into space.",
                        lg.league_cb_pace
                    ),
                },
            );
        }
    } else {
        if has_target || st_aerial.is_some_and(|v| v >= 13.5) {
            out.set(
                "crossing",
                1,
                l(
                    lang,
                    "Ponta-de-lança forte no ar: cruzamentos variados em vez de só rasteiros.",
                    "Striker strong in the air: mixed crosses instead of low only.",
                ),
            );
        } else {
            out.set(
                "crossing",
                0,
                l(
                    lang,
                    "Cruzamentos rasteiros: a escolha das melhores táticas testadas.",
                    "Low crosses: the choice of the top tested tactics.",
                ),
            );
        }
        if front_dri.is_some_and(|v| v <= 10.0) {
            let why = l(
                lang,
                "Drible fraco na frente: fica no normal.",
                "Weak dribbling up front: left on default.",
            );
            out.set("dribbling", 1, why);
        }
        if front_pace.is_some_and(|v| v >= 13.0) {
            let why = l(
                lang,
                "Ataque rápido: passe para o espaço.",
                "Quick attack: pass into space.",
            );
            out.set("reception", 0, why);
        }
    }
}

fn adapt_buildup_and_flanks(
    out: &mut GeneratedTis,
    xi: &[Starter<'_>],
    league: Option<&LeagueContext>,
    lang: Lang,
) {
    let back = |x: &Starter<'_>| matches!(x.slot.group, PosGroup::Gk | PosGroup::Dc);
    let strikers = |x: &Starter<'_>| x.slot.group == PosGroup::St;
    let back_ball = avg_where(xi, back, &[Attr::Pas, Attr::Cmp, Attr::Fir]);
    let gk_ball = avg_where(
        xi,
        |x| x.slot.group == PosGroup::Gk,
        &[Attr::Pas, Attr::Fir, Attr::Cmp, Attr::Kic],
    );
    let gk_is_nn = xi
        .iter()
        .any(|x| x.slot.group == PosGroup::Gk && x.ip.id == "nngk");
    let has_ball_player = xi
        .iter()
        .any(|x| matches!(x.ip.id, "bpgk" | "dlp"));

    if let Some(lg) = league {
        let short_lim = (lg.league_tech as f64 - 0.5).max(9.0);
        let heavy_press = lg.strength == RelativeStrength::Underdog && lg.league_energy >= 13.0;
        if let Some(bb) = back_ball {
            if bb >= short_lim && (!heavy_press || bb >= lg.league_tech as f64) {
                let why = match lang {
                    Lang::Pt => format!(
                        "GR e centrais seguros ({bb:.1} vs técnica da liga {:.1}): saída curta pelos centrais.",
                        lg.league_tech
                    ),
                    Lang::En => format!(
                        "Keeper and centre-backs composed ({bb:.1} vs league tech {:.1}): short build-up through CBs.",
                        lg.league_tech
                    ),
                };
                out.set("goal_kicks", 0, why.clone());
                out.set("gk_target", 0, why);
            }
            let gk_lim = (lg.league_tech - 0.8).clamp(8.5, 12.0) as f64;
            if lg.strength == RelativeStrength::Dominant
                && bb >= lg.league_tech as f64 + 1.0
                && bb >= 11.5
                && !gk_is_nn
                && gk_ball.is_some_and(|g| g >= gk_lim)
            {
                out.set(
                    "buildup",
                    0,
                    match lang {
                        Lang::Pt => format!(
                            "Dominante com saída segura ({bb:.1} vs {:.1}): sair a jogar pela pressão.",
                            lg.league_tech
                        ),
                        Lang::En => format!(
                            "Dominant side with secure build-up ({bb:.1} vs {:.1}): play through the press.",
                            lg.league_tech
                        ),
                    },
                );
            } else if lg.strength == RelativeStrength::Underdog
                && bb <= lg.league_tech as f64 - 1.2
                && !has_ball_player
                && avg_where(xi, strikers, &[Attr::Hea, Attr::Jum, Attr::Str])
                    .is_some_and(|a| a >= lg.league_cb_air as f64 + 0.8)
            {
                out.set(
                    "buildup",
                    2,
                    match lang {
                        Lang::Pt => format!(
                            "Outsider com saída limitada ({bb:.1} vs {:.1}) e ponta-de-lança aéreo: saltar a pressão.",
                            lg.league_tech
                        ),
                        Lang::En => format!(
                            "Underdog with limited build-up ({bb:.1} vs {:.1}) and aerial striker: bypass the press.",
                            lg.league_tech
                        ),
                    },
                );
            }
        }
    } else if back_ball.is_some_and(|v| v >= 11.0) {
        let why = l(
            lang,
            "Guarda-redes e centrais seguros com bola: saída curta pelos centrais.",
            "Keeper and centre-backs comfortable on the ball: short build-up through CBs.",
        );
        out.set("goal_kicks", 0, why);
        out.set("gk_target", 0, why);
    }

    let flank = |side: Side| {
        let on_flank = |x: &Starter<'_>| {
            x.slot.side == side && !matches!(x.slot.group, PosGroup::Gk | PosGroup::Dc)
        };
        avg_where(
            xi,
            on_flank,
            &[Attr::Dri, Attr::Cro, Attr::Pas, Attr::Acc, Attr::Otb],
        )
    };
    if let (Some(left), Some(right)) = (flank(Side::L), flank(Side::R)) {
        if left - right >= 1.3 {
            out.set(
                "progress",
                0,
                l(
                    lang,
                    "O teu lado esquerdo é mais forte.",
                    "Your left side is stronger.",
                ),
            );
        } else if right - left >= 1.3 {
            out.set(
                "progress",
                3,
                l(
                    lang,
                    "O teu lado direito é mais forte.",
                    "Your right side is stronger.",
                ),
            );
        }
    }

    let mut aerial: Vec<f64> = xi
        .iter()
        .filter(|x| x.slot.group != PosGroup::Gk)
        .map(|x| sp_aerial(x.p) as f64)
        .collect();
    aerial.sort_by(|a, b| b.total_cmp(a));
    aerial.truncate(4);
    let sp_lim = league
        .map(|lg| (lg.league_cb_air as f64 + 1.2).max(11.5))
        .unwrap_or(14.0);
    if aerial.len() == 4 && aerial.iter().sum::<f64>() / 4.0 >= sp_lim {
        let top4 = aerial.iter().sum::<f64>() / 4.0;
        let why = match (lang, league) {
            (Lang::Pt, Some(lg)) => format!(
                "Quatro jogadores fortes no ar ({top4:.1} vs centrais da liga {:.1}): procura cantos e livres.",
                lg.league_cb_air
            ),
            (Lang::En, Some(lg)) => format!(
                "Four players strong in the air ({top4:.1} vs league centre-backs {:.1}): play for set pieces.",
                lg.league_cb_air
            ),
            (_, None) => l(
                lang,
                "Quatro jogadores fortes no ar: procura cantos e livres.",
                "Four players strong in the air: go for corners and free kicks.",
            )
            .to_string(),
        };
        out.set("set_pieces", 2, why);
    }
}

/// Out-of-possession choices for energy, pace, aerial strength and defensive shape.
fn adapt_to_defence(
    out: &mut GeneratedTis,
    t: &Tactic,
    xi: &[Starter<'_>],
    exp: Expectation,
    league: Option<&LeagueContext>,
    lang: Lang,
) {
    let outfield = |x: &Starter<'_>| x.slot.group != PosGroup::Gk;
    let centre_back = |x: &Starter<'_>| x.slot.group == PosGroup::Dc;

    let energy = avg_where(xi, outfield, &[Attr::Wor, Attr::Sta, Attr::Acc, Attr::Agg]);
    let cb_pace = avg_where(xi, centre_back, &[Attr::Pac, Attr::Acc]);
    let cb_aerial = avg_where(xi, centre_back, &[Attr::Hea, Attr::Jum, Attr::Str]);
    let oop_cbs = t
        .slots
        .iter()
        .filter(|s| slot_info(&t.oop_form, &s.oop_code).is_some_and(|m| m.group == PosGroup::Dc))
        .count();

    if let Some(lg) = league {
        if let Some(en) = energy {
            let d_en = en - lg.league_energy as f64;
            if d_en >= 0.8 || (lg.strength == RelativeStrength::Dominant && d_en >= 0.2) {
                out.set(
                    "trigger",
                    3,
                    match lang {
                        Lang::Pt => format!(
                            "Mais energia que a liga ({en:.1} vs {:.1}): pressiona mais.",
                            lg.league_energy
                        ),
                        Lang::En => format!(
                            "More energy than the league ({en:.1} vs {:.1}): press more.",
                            lg.league_energy
                        ),
                    },
                );
            } else if d_en <= -0.8 {
                out.set(
                    "trigger",
                    1,
                    match lang {
                        Lang::Pt => format!(
                            "Menos energia que a liga ({en:.1} vs {:.1}): pressiona menos.",
                            lg.league_energy
                        ),
                        Lang::En => format!(
                            "Less energy than the league ({en:.1} vs {:.1}): press less.",
                            lg.league_energy
                        ),
                    },
                );
                if exp == Expectation::Low || lg.strength == RelativeStrength::Underdog {
                    out.set(
                        "loe",
                        1,
                        match lang {
                            Lang::Pt => format!(
                                "Outsider com menos energia que a liga ({en:.1} vs {:.1}): bloco médio.",
                                lg.league_energy
                            ),
                            Lang::En => format!(
                                "Underdog with less energy than the league ({en:.1} vs {:.1}): mid block.",
                                lg.league_energy
                            ),
                        },
                    );
                }
            }
            if lg.strength == RelativeStrength::Dominant
                && exp == Expectation::Title
                && d_en >= 0.5
                && shape_gap(t) <= SHAPE_GAP_COUNTER_PRESS_MAX
            {
                out.set(
                    "def_trans",
                    2,
                    match lang {
                        Lang::Pt => format!(
                            "Equipa dominante e intensa ({en:.1} vs {:.1}) com formas próximas: counter-press.",
                            lg.league_energy
                        ),
                        Lang::En => format!(
                            "Dominant, energetic side ({en:.1} vs {:.1}) with close shapes: counter-press.",
                            lg.league_energy
                        ),
                    },
                );
            }
        }
        if lg.strength == RelativeStrength::Underdog
            && exp == Expectation::Low
            && lg.ca_delta() <= -6.0
        {
            out.set(
                "loe",
                1,
                match lang {
                    Lang::Pt => format!(
                        "Grande diferença de CA ({:+.1} vs liga): bloco médio protege melhor.",
                        lg.ca_delta()
                    ),
                    Lang::En => format!(
                        "Wide CA deficit ({:+.1} vs league): mid block protects better.",
                        lg.ca_delta()
                    ),
                },
            );
        }
        if let Some(sp) = cb_pace {
            if sp <= lg.league_fw_pace as f64 - 1.2 {
                out.set(
                    "dline",
                    0,
                    match lang {
                        Lang::Pt => format!(
                            "Centrais ({sp:.1}) muito lentos face aos avançados da liga ({:.1}): linha ainda mais baixa.",
                            lg.league_fw_pace
                        ),
                        Lang::En => format!(
                            "Centre-backs ({sp:.1}) far slower than league forwards ({:.1}): much lower line.",
                            lg.league_fw_pace
                        ),
                    },
                );
            } else if lg.strength == RelativeStrength::Dominant
                && sp >= lg.league_fw_pace as f64 + 0.6
            {
                out.set(
                    "dline",
                    2,
                    match lang {
                        Lang::Pt => format!(
                            "Dominante com centrais ({sp:.1}) mais rápidos que os avançados da liga ({:.1}): linha normal.",
                            lg.league_fw_pace
                        ),
                        Lang::En => format!(
                            "Dominant side with centre-backs ({sp:.1}) faster than league forwards ({:.1}): standard line.",
                            lg.league_fw_pace
                        ),
                    },
                );
            }
        }
        if let Some(air) = cb_aerial {
            if air >= lg.league_st_air as f64 + 1.2
                || (oop_cbs >= 3 && air >= lg.league_st_air as f64 + 0.3)
            {
                out.set(
                    "cross_eng",
                    0,
                    match lang {
                        Lang::Pt => format!(
                            "Centrais dominam no ar ({air:.1} vs avançados da liga {:.1}): convida cruzamentos.",
                            lg.league_st_air
                        ),
                        Lang::En => format!(
                            "Centre-backs dominate in the air ({air:.1} vs league strikers {:.1}): invite crosses.",
                            lg.league_st_air
                        ),
                    },
                );
            } else if air <= lg.league_st_air as f64 - 1.2 {
                out.set(
                    "cross_eng",
                    2,
                    match lang {
                        Lang::Pt => format!(
                            "Centrais vulneráveis no ar ({air:.1} vs avançados da liga {:.1}): impede cruzamentos.",
                            lg.league_st_air
                        ),
                        Lang::En => format!(
                            "Centre-backs vulnerable in the air ({air:.1} vs league strikers {:.1}): stop crosses.",
                            lg.league_st_air
                        ),
                    },
                );
            }
        }
    } else {
        if energy.is_some_and(|v| v >= 14.0) {
            let why = l(
                lang,
                "Muita energia no XI: pressiona mais.",
                "Plenty of energy in the XI: press more.",
            );
            out.set("trigger", 3, why);
        } else if energy.is_some_and(|v| v <= 10.5) {
            let why = l(
                lang,
                "Pouca energia no XI: pressiona menos.",
                "Little energy in the XI: press less.",
            );
            out.set("trigger", 1, why);
            if exp == Expectation::Low {
                out.set(
                    "loe",
                    1,
                    l(
                        lang,
                        "Luta pela manutenção com pouca energia: bloco médio.",
                        "Relegation battle with low energy: mid block.",
                    ),
                );
            }
        }
        if cb_pace.is_some_and(|v| v <= 10.5) {
            let why = l(
                lang,
                "Centrais lentos: linha ainda mais baixa para proteger as costas.",
                "Slow centre-backs: an even lower line protects the space behind.",
            );
            out.set("dline", 0, why);
        }
        if cb_aerial.is_some_and(|v| v >= 13.5 || (oop_cbs >= 3 && v >= 12.0)) {
            let why = l(
                lang,
                "Área bem protegida no ar: convida cruzamentos.",
                "Box well protected in the air: invite crosses.",
            );
            out.set("cross_eng", 0, why);
        }
    }
}

/// Resets the least important generic instructions until the tactic fits what this XI can handle
/// (the limit `audit.rs` uses), preserving squad-specific adaptations as long as possible.
fn trim_to_complexity(
    out: &mut GeneratedTis,
    t: &Tactic,
    xi: &[Starter<'_>],
    league: Option<&LeagueContext>,
    lang: Lang,
) {
    const TRIM_ORDER: [&str; 11] = [
        "gk_target",
        "goal_kicks",
        "cross_eng",
        "long_shots",
        "dribbling",
        "progress",
        "set_pieces",
        "reception",
        "buildup",
        "att_trans",
        "trigger",
    ];
    if xi.len() < 8 {
        return;
    }
    let cap = complexity_cap(xi_iq(xi), league);
    let mut probe = t.clone();
    probe.ment = out.ment;
    probe.ti = out.ti.clone();
    for key in TRIM_ORDER {
        if complexity_of(&probe, lang).cx <= cap {
            break;
        }
        let Some(def) = ti_by_key(key).map(|d| d.def) else {
            continue;
        };
        if probe.ti.remove(key).is_some() {
            let why = match (lang, league) {
                (Lang::Pt, Some(lg)) => format!(
                    "Fica no normal para respeitar o limite de complexidade calibrado à liga {} ({cap}).",
                    lg.name
                ),
                (Lang::En, Some(lg)) => format!(
                    "Left on default to stay inside the league-calibrated complexity cap for {} ({cap}).",
                    lg.name
                ),
                (_, None) => l(
                    lang,
                    "Fica no normal para não ultrapassar a complexidade que este XI aguenta.",
                    "Left on default so the tactic stays within what this XI can handle.",
                )
                .to_string(),
            };
            out.set(key, def, why);
        }
    }
}

/// Most player instructions change nothing measurable in FM27 tests, so only a few are given.
const MAX_PIS: usize = 8;
const MAX_PIS_PER_PLAYER: usize = 2;

struct PiPlan<'t> {
    slots: &'t mut [SlotAssignment],
    total: usize,
    max_total: usize,
    reasons: BTreeMap<String, Vec<(String, String)>>,
}

impl PiPlan<'_> {
    fn add(&mut self, x: &Starter<'_>, pi: &str, why: String) {
        let pis = &mut self.slots[x.idx].pis;
        let clashes = pi_conflicts(pi);
        let blocked = pis.iter().any(|e| e == pi || clashes.contains(&e.as_str()));
        if self.total < self.max_total
            && pis.len() < MAX_PIS_PER_PLAYER
            && !blocked
            && pi_allowed(pi, x.slot.group)
        {
            pis.push(pi.to_string());
            self.total += 1;
            self.reasons
                .entry(x.slot.code.clone())
                .or_default()
                .push((pi.to_string(), why));
        }
    }
}

/// Replaces the tactic's player instructions and returns localised reasons keyed by `slot.ip_code`.
pub(super) fn assign_pis(
    t: &mut Tactic,
    players: &[Player],
    league: Option<&LeagueContext>,
    lang: Lang,
) -> BTreeMap<String, Vec<(String, String)>> {
    let xi = starters(t, players);
    let presses = ti_val(t, "loe") >= 1 || ti_val(t, "trigger") >= 2;
    let squad_level = squad_level(players);
    let cap = complexity_cap(xi_iq(&xi), league);
    let max_total = if league.is_some() {
        if cap <= 6.5 {
            4
        } else if cap <= 10.0 {
            6
        } else {
            MAX_PIS
        }
    } else {
        MAX_PIS
    };
    for s in &mut t.slots {
        s.pis.clear();
    }
    let mut plan = PiPlan {
        slots: &mut t.slots,
        total: 0,
        max_total,
        reasons: BTreeMap::new(),
    };

    // 1. Protective PIs (always prioritized).
    for x in xi.iter().filter(|x| x.slot.group == PosGroup::Dc) {
        plan.add(
            x,
            "Press less",
            l(
                lang,
                "Evita que o central saia da linha para perseguir a pressão.",
                "Keeps the centre-back from stepping out of line to chase the press.",
            )
            .to_string(),
        );
    }
    hold_position(&mut plan, &xi, league, lang);
    for x in &xi {
        if let Some(why) = needs_fewer_risks(x, squad_level, league, lang) {
            plan.add(x, "Take fewer risks", why);
        }
        if presses {
            if let Some(why) = is_tired_presser(x, squad_level, league, lang) {
                plan.add(x, "Press less", why);
            }
        }
    }

    // 2. Proactive league-outlier PIs when a LeagueContext is loaded and complexity headroom allows.
    if let Some(lg) = league {
        let can_add_proactive = |plan: &PiPlan<'_>| -> bool {
            plan.total < plan.max_total && (plan.total as f32) * 0.5 + 0.5 <= cap - 3.5
        };
        let is_top_half = matches!(
            lg.strength,
            RelativeStrength::Dominant | RelativeStrength::Strong
        );
        for x in &xi {
            if !can_add_proactive(&plan) {
                break;
            }
            // Attack the Defensive Line: clear pace edge over league CBs
            if matches!(x.slot.group, PosGroup::St | PosGroup::AmLr | PosGroup::Amc)
                && !x.ip.has_tag(RoleTag::Drop)
            {
                if let (Some(spd), Some(otb)) = (
                    avg_of_player(x.p, &[Attr::Pac, Attr::Acc]),
                    x.p.attr(Attr::Otb).map(f64::from),
                ) {
                    if spd >= lg.league_cb_pace as f64 + 2.0 && otb >= lg.league_iq as f64 {
                        plan.add(
                            x,
                            "Attack the Defensive Line",
                            match lang {
                                Lang::Pt => format!(
                                    "Velocidade ({spd:.1}) muito acima dos centrais da liga ({:.1}): ataca as costas.",
                                    lg.league_cb_pace
                                ),
                                Lang::En => format!(
                                    "Pace ({spd:.1}) far above league centre-backs ({:.1}): runs in behind.",
                                    lg.league_cb_pace
                                ),
                            },
                        );
                    }
                }
            }
            if !can_add_proactive(&plan) {
                break;
            }
            // Dribble more: clear 1v1 edge over league defenders (Strong/Dominant sides)
            if is_top_half
                && matches!(x.slot.group, PosGroup::AmLr | PosGroup::MLr | PosGroup::Amc)
                && !x.ip.has_tag(RoleTag::Drop)
                && !x.ip.has_tag(RoleTag::Rd)
            {
                if let Some(dri) = avg_of_player(x.p, &[Attr::Dri, Attr::Agi]) {
                    if dri >= lg.league_dri as f64 + 2.0 && dri >= lg.league_def as f64 + 1.5 {
                        plan.add(
                            x,
                            "Dribble more",
                            match lang {
                                Lang::Pt => format!(
                                    "Drible/Agilidade ({dri:.1}) muito acima dos defesas da liga ({:.1}): procura o 1v1.",
                                    lg.league_def
                                ),
                                Lang::En => format!(
                                    "Dribbling/Agility ({dri:.1}) far above league defenders ({:.1}): seek 1v1 duels.",
                                    lg.league_def
                                ),
                            },
                        );
                    }
                }
            }
            if !can_add_proactive(&plan) {
                break;
            }
            // Take more risks: elite creator vs league tech (Strong/Dominant sides)
            if is_top_half && x.ip.has_tag(RoleTag::Cr) {
                if let Some(pv) = avg_of_player(x.p, &[Attr::Pas, Attr::Vis]) {
                    if pv >= lg.league_tech as f64 + 2.2 {
                        plan.add(
                            x,
                            "Take more risks",
                            match lang {
                                Lang::Pt => format!(
                                    "Passe/Visão ({pv:.1}) muito acima da técnica da liga ({:.1}): arrisca passes de ruptura.",
                                    lg.league_tech
                                ),
                                Lang::En => format!(
                                    "Passing/Vision ({pv:.1}) far above league tech ({:.1}): try splitting passes.",
                                    lg.league_tech
                                ),
                            },
                        );
                    }
                }
            }
            if !can_add_proactive(&plan) {
                break;
            }
            // Shoot less: weak finishing vs league GKs
            if matches!(
                x.slot.group,
                PosGroup::St | PosGroup::AmLr | PosGroup::Amc | PosGroup::MLr
            ) {
                if let (Some(fin), Some(fl)) = (
                    x.p.attr(Attr::Fin).map(f64::from),
                    avg_of_player(x.p, &[Attr::Fin, Attr::Lon]),
                ) {
                    if fin <= lg.league_gk_shot as f64 - 2.0 && fl <= lg.league_gk_shot as f64 - 2.2
                    {
                        plan.add(
                            x,
                            "Shoot less",
                            match lang {
                                Lang::Pt => format!(
                                    "Finalização ({fin:.1}) abaixo dos GR da liga ({:.1}): privilegia o passe.",
                                    lg.league_gk_shot
                                ),
                                Lang::En => format!(
                                    "Finishing ({fin:.1}) trails league keepers ({:.1}): look for the extra pass.",
                                    lg.league_gk_shot
                                ),
                            },
                        );
                    }
                }
            }
            if !can_add_proactive(&plan) {
                break;
            }
            // Ease off tackles: weak tackler facing league dribblers
            if matches!(x.slot.group, PosGroup::Dc | PosGroup::DLr | PosGroup::Dm) {
                if let Some(tck) = x.p.attr(Attr::Tck).map(f64::from) {
                    if tck <= lg.league_dri as f64 - 2.5 {
                        plan.add(
                            x,
                            "Ease off tackles",
                            match lang {
                                Lang::Pt => format!(
                                    "Desarme ({tck:.1}) muito abaixo do drible da liga ({:.1}): evita faltas.",
                                    lg.league_dri
                                ),
                                Lang::En => format!(
                                    "Tackling ({tck:.1}) far below league dribbling ({:.1}): stay on your feet.",
                                    lg.league_dri
                                ),
                            },
                        );
                    }
                }
            }
        }
    }

    plan.reasons
}

/// Keeps someone back: the deepest midfielder or full-back when fewer than `min_cover` players stay
/// behind the ball, and any slow one who isn't meant to attack.
fn hold_position(
    plan: &mut PiPlan<'_>,
    xi: &[Starter<'_>],
    league: Option<&LeagueContext>,
    lang: Lang,
) {
    let stays = |x: &Starter<'_>| x.ip.has_tag(RoleTag::Rd) || x.ip.has_tag(RoleTag::ToCb);
    let min_cover = if league.is_some_and(|lg| lg.strength == RelativeStrength::Underdog) {
        4
    } else {
        3
    };
    let covering = xi
        .iter()
        .filter(|x| x.slot.group != PosGroup::Gk && stays(x))
        .count();
    if covering < min_cover {
        let deepest = xi
            .iter()
            .filter(|x| {
                matches!(
                    x.slot.group,
                    PosGroup::Dm | PosGroup::Mc | PosGroup::DLr | PosGroup::WbLr
                ) && !x.ip.has_tag(RoleTag::Adv)
            })
            .min_by(|a, b| stays(a).cmp(&stays(b)).then(a.slot.y.total_cmp(&b.slot.y)));
        if let Some(x) = deepest {
            let why = if min_cover == 4 {
                l(
                    lang,
                    "Outsider na liga: mantém mais proteção atrás da bola.",
                    "League underdog: keeps extra protection behind the ball.",
                )
            } else {
                l(
                    lang,
                    "Garante pelo menos 3 jogadores atrás da linha da bola.",
                    "Keeps at least 3 players behind the ball.",
                )
            };
            plan.add(x, "Hold position", why.to_string());
        }
    }
    let slow_lim = league
        .map(|lg| (lg.league_fw_pace - 1.8).clamp(7.5, 11.5) as f64)
        .unwrap_or(9.5);
    for x in xi {
        if let Some(spd) = avg_of_player(x.p, &[Attr::Pac, Attr::Acc]).filter(|&v| v <= slow_lim) {
            if matches!(x.slot.group, PosGroup::Dm | PosGroup::DLr | PosGroup::WbLr)
                && !x.ip.has_tag(RoleTag::Adv)
                && !x.ip.has_tag(RoleTag::Run)
            {
                let why = match (lang, league) {
                    (Lang::Pt, Some(lg)) => format!(
                        "Ritmo ({spd:.1}) abaixo dos avançados da liga ({:.1}): segura posição.",
                        lg.league_fw_pace
                    ),
                    (Lang::En, Some(lg)) => format!(
                        "Pace ({spd:.1}) below league forwards ({:.1}): holds position.",
                        lg.league_fw_pace
                    ),
                    (_, None) => l(
                        lang,
                        "Baixa velocidade: segura posição para proteger as costas.",
                        "Low pace: holds position to protect space in behind.",
                    )
                    .to_string(),
                };
                plan.add(x, "Hold position", why);
            }
        }
    }
}

/// Deep player clearly below the squad's (and league's, when known) level on the ball.
fn needs_fewer_risks(
    x: &Starter<'_>,
    squad_level: f64,
    league: Option<&LeagueContext>,
    lang: Lang,
) -> Option<String> {
    if !matches!(
        x.slot.group,
        PosGroup::Dc | PosGroup::Dm | PosGroup::DLr | PosGroup::WbLr
    ) || x.ip.has_tag(RoleTag::Cr)
        || x.ip.has_tag(RoleTag::Adv)
    {
        return None;
    }
    let v = avg_of_player(x.p, &[Attr::Pas, Attr::Cmp])?;
    let (lim, sq_gap) = match league {
        Some(lg) => ((lg.league_tech - 1.5).clamp(7.5, 11.5) as f64, 0.8),
        None => (9.0, 1.0),
    };
    (v <= lim && v <= squad_level - sq_gap).then(|| match (lang, league) {
        (Lang::Pt, Some(lg)) => format!(
            "Passe/Compostura ({v:.1}) abaixo da técnica da liga ({:.1}): menos riscos.",
            lg.league_tech
        ),
        (Lang::En, Some(lg)) => format!(
            "Passing/Composure ({v:.1}) below league tech ({:.1}): fewer risks.",
            lg.league_tech
        ),
        (_, None) => l(
            lang,
            "Passe/Compostura abaixo do plantel: evita perdas perigosas.",
            "Passing/Composure below squad level: avoids risky turnovers.",
        )
        .to_string(),
    })
}

/// Player without the stamina to press all match relative to squad and league benchmarks.
fn is_tired_presser(
    x: &Starter<'_>,
    squad_level: f64,
    league: Option<&LeagueContext>,
    lang: Lang,
) -> Option<String> {
    if matches!(x.slot.group, PosGroup::Gk | PosGroup::Dc) || x.oop.has_tag(RoleTag::Hp) {
        return None;
    }
    let v = x.p.attr(Attr::Sta).map(f64::from)?;
    let (lim, sq_gap) = match league {
        Some(lg) => ((lg.league_stamina - 1.8).clamp(7.5, 11.5) as f64, 1.0),
        None => (8.5, 1.5),
    };
    (v <= lim && v <= squad_level - sq_gap).then(|| match (lang, league) {
        (Lang::Pt, Some(lg)) => format!(
            "Resistência ({v:.0}) abaixo da liga ({:.1}): poupa energia na pressão.",
            lg.league_stamina
        ),
        (Lang::En, Some(lg)) => format!(
            "Stamina ({v:.0}) below league average ({:.1}): saves energy on the press.",
            lg.league_stamina
        ),
        (_, None) => l(
            lang,
            "Baixa resistência: guarda energia para os 90 minutos.",
            "Low stamina: saves energy for 90 minutes.",
        )
        .to_string(),
    })
}

/// Average level of the 18 best players, without goalkeepers.
fn squad_level(players: &[Player]) -> f64 {
    let mut top: Vec<(&Player, f64)> = players
        .iter()
        .map(|p| (p, avg_of_player(p, &Attr::ALL).unwrap_or(0.0)))
        .collect();
    top.sort_by(|a, b| b.1.total_cmp(&a.1));
    top.truncate(18);
    let attrs = [
        Attr::Pas,
        Attr::Tec,
        Attr::Dec,
        Attr::Pac,
        Attr::Acc,
        Attr::Sta,
        Attr::Wor,
    ];
    let vals: Vec<f64> = top
        .iter()
        .filter(|(p, _)| !p.is_only_gk())
        .filter_map(|(p, _)| avg_of_player(p, &attrs))
        .collect();
    if vals.is_empty() {
        10.0
    } else {
        vals.iter().sum::<f64>() / vals.len() as f64
    }
}
