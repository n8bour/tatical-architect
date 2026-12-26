//! Team and player instructions for generated tactics: the settings the best tested tactics share
//! (`data::tested`), exceptions for what this squad cannot carry (measured against its league when
//! a [`LeagueContext`] is available), and focused player instructions.

use super::far_post;
use crate::data::pi_rules::{pi_allowed, pi_conflicts};
use crate::data::tested::TESTED_TIS;
use crate::data::{l, role_by_id, slot_info, ti_by_key, ti_val, TEAM_INSTRUCTIONS};
use crate::engine::audit::complexity_cap;
use crate::engine::insights::sp_aerial;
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
pub(super) struct Starter<'a> {
    pub(super) idx: usize,
    pub(super) p: &'a Player,
    pub(super) slot: SlotMeta,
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
        "Fica no normal: as melhores táticas testadas não concordam em mudá-la.",
        "Left on default: the best tested tactics do not agree on changing it.",
    );
    for d in &TEAM_INSTRUCTIONS {
        out.set(d.key, d.def, default_why);
    }
    for x in &TESTED_TIS {
        out.set(x.key, x.opt, l(lang, x.pt, x.en));
    }
    adapt_final_third(&mut out, &xi, league, lang);
    adapt_buildup(&mut out, &xi, league, lang);
    adapt_flanks_and_set_pieces(&mut out, &xi, league, lang);
    support_far_post_crosses(&mut out, t, &xi, lang);
    adapt_pressing(&mut out, &xi, exp, league, lang);
    adapt_back_line(&mut out, t, &xi, league, lang);
    out
}

/// `reason (11.2 vs 12.4 in the league).`: a reason with the squad value that triggered it.
fn why_vs(lang: Lang, pt: &str, en: &str, value: f64, league: Option<f32>) -> String {
    match (lang, league) {
        (Lang::Pt, Some(lg)) => format!("{pt} ({value:.1} vs {lg:.1} na liga)."),
        (Lang::En, Some(lg)) => format!("{en} ({value:.1} vs {lg:.1} in the league)."),
        (_, None) => format!("{} ({value:.1}).", lang.pick(pt, en)),
    }
}

/// Dribbling and pass reception that the forwards cannot carry.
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

    let lg_dri = league.map(|lg| lg.league_dri);
    let dri_lim = lg_dri.map_or(10.0, |v| (v as f64 - 1.2).max(9.5));
    let front_dri = avg_where(xi, front, &[Attr::Dri, Attr::Agi]);
    if let Some(v) = front_dri.filter(|&v| v <= dri_lim) {
        let why = why_vs(
            lang,
            "Drible fraco na frente: fica no normal",
            "Weak dribbling up front: left on default",
            v,
            lg_dri,
        );
        out.set("dribbling", 1, why);
    }

    let cb_pace = league.map(|lg| lg.league_cb_pace);
    let space_lim = cb_pace.map_or(10.5, |v| v as f64 - 1.0);
    let front_pace = avg_where(xi, front, &[Attr::Pac, Attr::Acc]);
    if let Some(v) = front_pace.filter(|&v| v <= space_lim) {
        let why = why_vs(
            lang,
            "Ataque mais lento do que os centrais: passar para o espaço só perdia a bola",
            "Attack slower than centre-backs: passes into space would only lose the ball",
            v,
            cb_pace,
        );
        out.set("reception", 1, why);
    }
}

/// Playing out short needs a keeper and centre-backs who can pass. Bypassing the press is never the
/// answer: it scored lowest in tests, so a weak back line stays on the default build-up.
fn adapt_buildup(
    out: &mut GeneratedTis,
    xi: &[Starter<'_>],
    league: Option<&LeagueContext>,
    lang: Lang,
) {
    let back = |x: &Starter<'_>| matches!(x.slot.group, PosGroup::Gk | PosGroup::Dc);
    let lg_tech = league.map(|lg| lg.league_tech);
    let ball_lim = lg_tech.map_or(10.0, |v| v as f64 - 1.5);
    let back_ball = avg_where(xi, back, &[Attr::Pas, Attr::Cmp, Attr::Fir]);
    let why = if let Some(v) = back_ball.filter(|&v| v < ball_lim) {
        why_vs(
            lang,
            "Guarda-redes e centrais fracos com bola: não arrisca sair curto",
            "Keeper and centre-backs weak on the ball: no risky short build-up",
            v,
            lg_tech,
        )
    } else if xi.iter().any(|x| matches!(x.ip.id, "nngk" | "nncb")) {
        l(
            lang,
            "Há um papel que alivia a bola atrás: sair curto ia contra ele.",
            "A role at the back clears the ball: short build-up would work against it.",
        )
        .to_string()
    } else {
        return;
    };
    for key in ["buildup", "goal_kicks", "gk_target"] {
        if let Some(d) = ti_by_key(key) {
            out.set(key, d.def, why.clone());
        }
    }
}

/// Brings play to the player told to cross to the far post (see [`far_post`]).
fn support_far_post_crosses(out: &mut GeneratedTis, t: &Tactic, xi: &[Starter<'_>], lang: Lang) {
    let Some(crosser) = xi
        .iter()
        .find(|x| t.slots[x.idx].pis.iter().any(|p| p == CROSS_FAR_POST))
    else {
        return;
    };
    let side = crosser.slot.side;
    let why = match lang {
        Lang::Pt => format!(
            "Leva a bola até {}, que cruza para o segundo poste.",
            crosser.p.name
        ),
        Lang::En => format!(
            "Brings the ball to {}, who crosses to the far post.",
            crosser.p.name
        ),
    };
    out.set("progress", if side == Side::L { 0 } else { 3 }, why);
    // With wing-backs the inside run would leave the flank empty.
    let has_full_back = xi
        .iter()
        .any(|x| x.slot.group == PosGroup::DLr && x.slot.side == side);
    if has_full_back {
        let why = l(
            lang,
            "O lateral sobe por dentro e abre espaço para o cruzamento.",
            "The full-back runs inside and frees space for the cross.",
        );
        out.set("support_runs", 0, why);
    }
}

fn adapt_flanks_and_set_pieces(
    out: &mut GeneratedTis,
    xi: &[Starter<'_>],
    league: Option<&LeagueContext>,
    lang: Lang,
) {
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
            let why = l(
                lang,
                "O teu lado esquerdo é mais forte.",
                "Your left side is stronger.",
            );
            out.set("progress", 0, why);
        } else if right - left >= 1.3 {
            let why = l(
                lang,
                "O teu lado direito é mais forte.",
                "Your right side is stronger.",
            );
            out.set("progress", 3, why);
        }
    }

    let mut aerial: Vec<f64> = xi
        .iter()
        .filter(|x| x.slot.group != PosGroup::Gk)
        .map(|x| sp_aerial(x.p) as f64)
        .collect();
    aerial.sort_by(|a, b| b.total_cmp(a));
    aerial.truncate(4);
    let cb_air = league.map(|lg| lg.league_cb_air);
    let sp_lim = cb_air.map_or(14.0, |v| (v as f64 + 1.2).max(11.5));
    let top4 = aerial.iter().sum::<f64>() / 4.0;
    if aerial.len() == 4 && top4 >= sp_lim {
        let why = why_vs(
            lang,
            "Quatro jogadores fortes no ar: procura cantos e livres",
            "Four players strong in the air: play for set pieces",
            top4,
            cb_air,
        );
        out.set("set_pieces", 2, why);
    }
}

/// How often to press follows the squad's energy: tests found no steady gain from pressing more.
fn adapt_pressing(
    out: &mut GeneratedTis,
    xi: &[Starter<'_>],
    exp: Expectation,
    league: Option<&LeagueContext>,
    lang: Lang,
) {
    let outfield = |x: &Starter<'_>| x.slot.group != PosGroup::Gk;
    let Some(energy) = avg_where(xi, outfield, &[Attr::Wor, Attr::Sta, Attr::Acc, Attr::Agg])
    else {
        return;
    };
    let lg_energy = league.map(|lg| lg.league_energy);
    let (tired, fresh) = lg_energy.map_or((10.5, 12.0), |v| (v as f64 - 0.8, v as f64));
    if energy >= fresh {
        return;
    }
    if energy > tired {
        let why = why_vs(
            lang,
            "Energia abaixo do necessário para pressionar sempre: fica no normal",
            "Not enough energy to press all the time: left on default",
            energy,
            lg_energy,
        );
        out.set("trigger", 2, why);
        return;
    }
    let why = why_vs(
        lang,
        "Pouca energia no XI: pressiona menos",
        "Little energy in the XI: press less",
        energy,
        lg_energy,
    );
    out.set("trigger", 1, why);
    let underdog = league.is_some_and(|lg| lg.strength == RelativeStrength::Underdog);
    if exp == Expectation::Low || underdog {
        let why = why_vs(
            lang,
            "Equipa mais fraca e com pouca energia: bloco médio",
            "Weaker side with little energy: mid block",
            energy,
            lg_energy,
        );
        out.set("loe", 1, why);
    }
}

/// Line height and crosses that the centre-backs cannot carry.
fn adapt_back_line(
    out: &mut GeneratedTis,
    t: &Tactic,
    xi: &[Starter<'_>],
    league: Option<&LeagueContext>,
    lang: Lang,
) {
    let centre_back = |x: &Starter<'_>| x.slot.group == PosGroup::Dc;

    let fw_pace = league.map(|lg| lg.league_fw_pace);
    let pace_lim = fw_pace.map_or(10.5, |v| v as f64 - 1.2);
    let cb_pace = avg_where(xi, centre_back, &[Attr::Pac, Attr::Acc]);
    if let Some(v) = cb_pace.filter(|&v| v <= pace_lim) {
        let why = why_vs(
            lang,
            "Centrais lentos face aos avançados: linha ainda mais baixa",
            "Centre-backs slow against forwards: an even lower line",
            v,
            fw_pace,
        );
        out.set("dline", 0, why);
    }

    // A third centre-back out of possession makes up for some weakness in the air.
    let oop_cbs = t
        .slots
        .iter()
        .filter(|s| slot_info(&t.oop_form, &s.oop_code).is_some_and(|m| m.group == PosGroup::Dc))
        .count();
    let st_air = league.map(|lg| lg.league_st_air);
    let margin = if oop_cbs >= 3 { 1.5 } else { 0.8 };
    let air_lim = st_air.map_or(12.0, f64::from) - margin;
    let cb_aerial = avg_where(xi, centre_back, &[Attr::Hea, Attr::Jum, Attr::Str]);
    if let Some(v) = cb_aerial.filter(|&v| v < air_lim) {
        let why = why_vs(
            lang,
            "Centrais fracos no ar: não convida cruzamentos",
            "Centre-backs weak in the air: do not invite crosses",
            v,
            st_air,
        );
        out.set("cross_eng", 1, why);
    }
}

/// Most player instructions change nothing measurable in FM27 tests, so only a few are given.
const MAX_PIS: usize = 8;
const MAX_PIS_PER_PLAYER: usize = 2;
const CROSS_FAR_POST: &str = "Cross to far post";
const ATTACK_FAR_POST: &str = "Target Far Post";

struct PiPlan<'t> {
    slots: &'t mut [SlotAssignment],
    total: usize,
    max_total: usize,
    reasons: BTreeMap<String, Vec<(String, String)>>,
}

impl PiPlan<'_> {
    fn can_add(&self, x: &Starter<'_>, pi: &str) -> bool {
        let pis = &self.slots[x.idx].pis;
        let clashes = pi_conflicts(pi);
        let blocked = pis.iter().any(|e| e == pi || clashes.contains(&e.as_str()));
        self.total < self.max_total
            && pis.len() < MAX_PIS_PER_PLAYER
            && !blocked
            && pi_allowed(pi, x.slot.group)
    }

    fn add(&mut self, x: &Starter<'_>, pi: &str, why: String) {
        if self.can_add(x, pi) {
            self.slots[x.idx].pis.push(pi.to_string());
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
    cross_to_far_post(&mut plan, &xi, league, lang);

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

/// Gives the crosser and the far-post target their instructions when the XI suits the pattern and
/// there is room for both.
fn cross_to_far_post(
    plan: &mut PiPlan<'_>,
    xi: &[Starter<'_>],
    league: Option<&LeagueContext>,
    lang: Lang,
) {
    if plan.max_total - plan.total < 2 {
        return;
    }
    let can_cross = |x: &Starter<'_>| plan.can_add(x, CROSS_FAR_POST);
    let can_attack = |x: &Starter<'_>| plan.can_add(x, ATTACK_FAR_POST);
    let Some(fp) = far_post::find(xi, league, can_cross, can_attack) else {
        return;
    };
    let (target, support) = (&fp.target.p.name, &fp.support.p.name);
    let why = match lang {
        Lang::Pt => format!(
            "Pé forte por dentro: o cruzamento curva para a baliza, onde aparecem {target} e {support}."
        ),
        Lang::En => format!(
            "Stronger foot inside: his cross curls towards goal, where {target} and {support} arrive."
        ),
    };
    plan.add(fp.crosser, CROSS_FAR_POST, why);
    let crosser = &fp.crosser.p.name;
    let why = match lang {
        Lang::Pt => format!("Forte no ar: ataca os cruzamentos de {crosser}."),
        Lang::En => format!("Strong in the air: attacks the crosses from {crosser}."),
    };
    plan.add(fp.target, ATTACK_FAR_POST, why);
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
