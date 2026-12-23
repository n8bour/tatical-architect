//! Opponent-targeted FM27 Tactical Tweaks and tailored Tactic Versions.
//!
//! Combines `OpponentReport`'s 9-sector comparison with `TACTICAL_TWEAKS` and `game_plan` to
//! suggest non-clashing tweaks and match-ready versions of the user's current tactic that target
//! the next opponent's weaknesses (directly usable with Next Match / All Matches in FM).

use crate::data::{
    formation_slots, l, mentality_name, role_by_id, role_name, slot_info, t, tactical_tweak,
    ti_by_key, ti_name, ti_opt_name, ti_val, tweak_changes_tactic, tweak_ti_step, tweaks_clash,
};
use crate::engine::hungarian::{auto_pick_xi, retarget_tactic};
use crate::engine::scoring::{slot_score, FitMode};
use crate::planning::gameplans::game_plan;
use crate::planning::generator::{
    changed_familiarity_areas, formation_pairs, oop_role, pair_cost,
};
use crate::types::{
    GameStateKind, Lang, Mentality, OpponentReport, OpponentSector, Player, PosGroup, Tactic,
    TacticalTweakDef, TweakMove,
};
use std::collections::{BTreeMap, HashMap, HashSet};

/// One FM27 Tactical Tweak suggested to exploit an opponent weakness or neutralise a threat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpponentTweak {
    /// Catalogued English name in `TACTICAL_TWEAKS`.
    pub id: &'static str,
    /// Localized FM27 card name.
    pub name: String,
    /// Why this tweak fits the loaded opponent.
    pub why: String,
    /// Risks / engine-test notes from `TACTICAL_TWEAKS`.
    pub when: String,
    /// Localized `"Instruction: from → to"` lines that change on the user's tactic.
    pub effect: Vec<String>,
    /// Exact team-instruction target values to apply in FM or the local plan.
    pub ti_changes: BTreeMap<String, usize>,
}

/// A match-ready version of the user's base tactic tailored to the loaded opponent.
#[derive(Debug, Clone, PartialEq)]
pub struct OpponentVariant {
    pub key: &'static str,
    pub name: String,
    pub summary: String,
    /// True when only Team Instructions change (zero formation/role familiarity cost).
    pub ti_only: bool,
    pub tactic: Tactic,
    /// Team instructions that differ from the user's base tactic (`key -> option index`).
    pub ti_diff: BTreeMap<String, usize>,
    pub ment_change: Option<(Mentality, Mentality)>,
    pub role_changes: Vec<String>,
    /// Number of the 8 FM27 familiarity areas changed vs `base`.
    pub familiarity_areas: usize,
}

fn overall_diff(rep: &OpponentReport) -> Option<f32> {
    let mut sum = 0.0f32;
    let mut n = 0usize;
    for s in &rep.sectors {
        if let Some(d) = s.diff {
            sum += d;
            n += 1;
        }
    }
    (n > 0).then(|| sum / n as f32)
}

fn tweak_ti_changes(tw: &TacticalTweakDef, base: &Tactic) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for mv in tw.moves {
        if let Some((key, _, to)) = tweak_ti_step(mv, base) {
            out.insert(key.to_string(), to);
        }
    }
    out
}

fn tweak_effect(tw: &TacticalTweakDef, base: &Tactic, lang: Lang) -> Vec<String> {
    tw.moves
        .iter()
        .filter_map(|mv| match *mv {
            TweakMove::Mentality(m) => (base.ment != m).then(|| {
                format!(
                    "{}: {} → {}",
                    l(lang, "Mentalidade", "Mentality"),
                    mentality_name(base.ment, lang),
                    mentality_name(m, lang)
                )
            }),
            TweakMove::Note { en, pt } => Some(lang.pick(pt, en).to_string()),
            _ => {
                let (key, from, to) = tweak_ti_step(mv, base)?;
                let def = ti_by_key(key)?;
                Some(format!(
                    "{}: {} → {}",
                    ti_name(def, lang),
                    ti_opt_name(def.opts[from], lang),
                    ti_opt_name(def.opts[to], lang)
                ))
            }
        })
        .collect()
}

/// Whether the user's XI can carry out these instructions without going against the match plan.
fn suits_own_team(rep: &OpponentReport, changes: &BTreeMap<String, usize>) -> bool {
    changes.iter().all(|(key, &value)| {
        rep.own.can_do(key, value)
            && rep.plan.iter().all(|i| i.ti != key.as_str() || i.value == value)
    })
}

/// Suggests non-clashing FM27 Tactical Tweaks that still change `base`, fit `rep` and that the
/// user's own XI can carry out.
pub fn opponent_tweaks(base: &Tactic, rep: &OpponentReport, lang: Lang) -> Vec<OpponentTweak> {
    let by_key: HashMap<&str, &OpponentSector> = rep.sectors.iter().map(|s| (s.key, s)).collect();
    let them = |k: &str| by_key.get(k).and_then(|s| s.them_val);
    let diff = |k: &str| by_key.get(k).and_then(|s| s.diff);
    let avg_d = overall_diff(rep);

    let mut raw: Vec<(&'static str, String)> = Vec::new();

    // 1. Flanks vs middle: target weak full-backs, or go narrower when their full-backs are strong.
    if them("fb_def").is_some_and(|v| v <= 11.5) || diff("fb_def").is_some_and(|d| d >= 1.5) {
        let tv = them("fb_def").unwrap_or(11.0);
        raw.push((
            "Exploit the Width",
            match lang {
                Lang::Pt => format!(
                    "Os laterais deles defendem mal ({tv:.1}): estica o campo e sobrecarrega as alas."
                ),
                Lang::En => format!(
                    "Their full-backs defend poorly ({tv:.1}): stretch the pitch and overload the flanks."
                ),
            },
        ));
    } else if them("fb_def").is_some_and(|v| v >= 13.5)
        && (them("cb_pace").is_some_and(|v| v <= 11.5)
            || them("mid_create").is_some_and(|v| v <= 11.5))
    {
        let tv = them("fb_def").unwrap_or(14.0);
        raw.push((
            "Go Narrower",
            match lang {
                Lang::Pt => format!(
                    "Os laterais deles são sólidos ({tv:.1}): concentra combinações curtas pelo corredor central."
                ),
                Lang::En => format!(
                    "Their full-backs are solid ({tv:.1}): focus short combinations through the middle."
                ),
            },
        ));
    }

    // 2. Build-up vs opponent press.
    if let Some(pr) = them("press") {
        if pr >= 13.5 {
            raw.push((
                "Go Long",
                match lang {
                    Lang::Pt => format!(
                        "Pressionam muito alto ({pr:.1}): passa direto por cima da primeira linha."
                    ),
                    Lang::En => format!(
                        "They press aggressively ({pr:.1}): go long to bypass their first line."
                    ),
                },
            ));
        } else if pr <= 10.5 {
            raw.push((
                "Play Out From the Back",
                match lang {
                    Lang::Pt => format!(
                        "Pressionam pouco ({pr:.1}): sai curto de trás para atrair a equipa deles e abrir espaço."
                    ),
                    Lang::En => format!(
                        "They press passively ({pr:.1}): play out from the back to invite pressure and open space."
                    ),
                },
            ));
        }
    }

    // 3. Tempo / urgency against slow centre-backs.
    if them("cb_pace").is_some_and(|v| v <= 11.0) || diff("cb_pace").is_some_and(|d| d >= 1.5) {
        let tv = them("cb_pace").unwrap_or(11.0);
        raw.push((
            "Play With More Urgency",
            match lang {
                Lang::Pt => format!(
                    "Centrais lentos ({tv:.1}): aumenta o ritmo e ataca antes de se organizarem."
                ),
                Lang::En => format!(
                    "Slow centre-backs ({tv:.1}): raise tempo and attack before they can reset."
                ),
            },
        ));
    }

    // 4. Pressing intensity vs opponent pace & creativity.
    if diff("fw_pace").is_some_and(|d| d <= -1.5)
        || (them("wing").is_some_and(|v| v >= 14.0) && diff("wing").is_some_and(|d| d <= -1.0))
    {
        raw.push((
            "Press Less Aggressively",
            l(
                lang,
                "Têm avançados/extremos rápidos para atacar as costas: baixa a pressão e protege a profundidade.",
                "Their quick forwards/wingers punish high pressing: ease off the press and protect the space behind.",
            )
            .to_string(),
        ));
    } else if them("mid_create").is_some_and(|v| v <= 11.5)
        && (diff("fw_pace").is_some_and(|d| d >= 1.0) || them("fw_pace").is_some_and(|v| v <= 11.5))
    {
        raw.push((
            "Press Aggressively",
            l(
                lang,
                "Pouca criatividade no meio-campo e avançados lentos: pressiona alto para recuperar cedo.",
                "Low midfield creativity and slow forwards: press high to force early turnovers.",
            )
            .to_string(),
        ));
    }

    // 5. Physical / aerial dominance.
    if diff("cb_air").is_some_and(|d| d >= 1.5) {
        raw.push((
            "Get Physical",
            l(
                lang,
                "Dominas os duelos aéreos sobre os centrais deles: endurece o jogo e procura bolas paradas.",
                "You dominate their centre-backs in the air: get physical and win set pieces.",
            )
            .to_string(),
        ));
    }

    // 6. Disrupt a stronger, highly creative midfield.
    if them("mid_create").is_some_and(|v| v >= 14.0) && avg_d.is_some_and(|d| d <= -0.5) {
        raw.push((
            "Disrupt",
            l(
                lang,
                "O meio-campo deles tem muita qualidade criativa: quebra o ritmo para os tirar de zona de conforto.",
                "Their midfield has high creative quality: break the rhythm so they cannot settle.",
            )
            .to_string(),
        ));
    }

    let mut kept: Vec<&TacticalTweakDef> = Vec::new();
    let mut out = Vec::new();
    for (name, why) in raw {
        let Some(tw) = tactical_tweak(name) else {
            continue;
        };
        if !tweak_changes_tactic(tw, base) || kept.iter().any(|k| tweaks_clash(k, tw)) {
            continue;
        }
        let ti_changes = tweak_ti_changes(tw, base);
        let effect = tweak_effect(tw, base, lang);
        if (ti_changes.is_empty() && effect.is_empty()) || !suits_own_team(rep, &ti_changes) {
            continue;
        }
        kept.push(tw);
        out.push(OpponentTweak {
            id: tw.name,
            name: lang.pick(tw.name_pt, tw.name).to_string(),
            why,
            when: t(lang, tw.when_pt),
            effect,
            ti_changes,
        });
    }
    out
}

fn ti_diff_vs(base: &Tactic, variant: &Tactic) -> BTreeMap<String, usize> {
    let mut keys: Vec<&str> = base
        .ti
        .keys()
        .chain(variant.ti.keys())
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    keys.dedup();
    let mut diff = BTreeMap::new();
    for k in keys {
        let bv = ti_val(base, k);
        let vv = ti_val(variant, k);
        if bv != vv {
            diff.insert(k.to_string(), vv);
        }
    }
    diff
}

fn role_diff_vs(base: &Tactic, variant: &Tactic, lang: Lang) -> Vec<String> {
    let mut out = Vec::new();
    for (b, v) in base.slots.iter().zip(&variant.slots) {
        if b.ip != v.ip {
            let from = role_by_id(&b.ip)
                .map(|r| role_name(r, lang))
                .unwrap_or_else(|| b.ip.clone());
            let to = role_by_id(&v.ip)
                .map(|r| role_name(r, lang))
                .unwrap_or_else(|| v.ip.clone());
            out.push(format!("{} (IP): {from} → {to}", v.ip_code));
        }
        if b.oop != v.oop {
            let from = role_by_id(&b.oop)
                .map(|r| role_name(r, lang))
                .unwrap_or_else(|| b.oop.clone());
            let to = role_by_id(&v.oop)
                .map(|r| role_name(r, lang))
                .unwrap_or_else(|| v.oop.clone());
            out.push(format!("{} (OOP): {from} → {to}", v.ip_code));
        }
    }
    out
}

fn set_ti(t: &mut Tactic, key: &str, value: usize) {
    match ti_by_key(key) {
        Some(def) if def.def == value => {
            t.ti.remove(key);
        }
        _ => {
            t.ti.insert(key.to_string(), value);
        }
    }
}

fn weakness_summary(rep: &OpponentReport, lang: Lang) -> String {
    if rep.weaknesses.is_empty() {
        return l(
            lang,
            "Ajusta apenas instruções de equipa às diferenças face ao adversário, mantendo papéis e familiaridade.",
            "Adjusts only team instructions to target matchup edges while keeping roles and familiarity intact.",
        )
        .to_string();
    }
    let list: Vec<String> = rep
        .weaknesses
        .iter()
        .take(3)
        .map(|s| t(lang, s.name_pt))
        .collect();
    match lang {
        Lang::Pt => format!(
            "Explora os pontos fracos deles ({}) apenas com instruções de equipa (sem perder familiaridade).",
            list.join(", ")
        ),
        Lang::En => format!(
            "Targets their weak units ({}) using team instructions only (zero familiarity loss).",
            list.join(", ")
        ),
    }
}

fn build_variant(
    key: &'static str,
    name: String,
    summary: String,
    base: &Tactic,
    mut tactic: Tactic,
    lang: Lang,
) -> Option<OpponentVariant> {
    let ti_diff = ti_diff_vs(base, &tactic);
    let ment_change = (base.ment != tactic.ment).then_some((base.ment, tactic.ment));
    let role_changes = role_diff_vs(base, &tactic, lang);
    if ti_diff.is_empty() && ment_change.is_none() && role_changes.is_empty() {
        return None;
    }
    let ti_only = ment_change.is_none() && role_changes.is_empty();
    let familiarity_areas = changed_familiarity_areas(base, &tactic);
    tactic.name = format!("{} — {}", base.name, name);
    Some(OpponentVariant {
        key,
        name,
        summary,
        ti_only,
        tactic,
        ti_diff,
        ment_change,
        role_changes,
        familiarity_areas,
    })
}

/// A recommended `(ip_form, oop_form)` formation pair for the loaded opponent, scored by
/// matchup fit against the opponent's 9 sectors and (when loaded) the user's squad suitability.
#[derive(Debug, Clone, PartialEq)]
pub struct OpponentFormation {
    pub ip_form: &'static str,
    pub oop_form: &'static str,
    /// True when this matches the user's current `(base.ip_form, base.oop_form)`.
    pub same_as_base: bool,
    /// Combined matchup + squad-fit score (0..=100).
    pub score: u8,
    /// Average XI suitability in this shape when the user's squad is loaded (0..=100).
    pub squad_fit: Option<u8>,
    /// Tactical reasons linking this shape to the opponent's weaknesses / threats.
    pub reasons: Vec<String>,
    /// Honest FM27 familiarity note (changing shape costs familiarity for a single match).
    pub familiarity_note: String,
    /// Ready-to-use tactic retargeted to this shape with the opponent's recommended TIs applied.
    pub tactic: Tactic,
}

#[derive(Default)]
struct ShapeCounts {
    dc: usize,
    dm: usize,
    mc: usize,
    amc: usize,
    wide_att: usize, // AML/AMR
    wide_mid: usize, // ML/MR
    fb_wb: usize,    // DL/DR/WBL/WBR
    st: usize,
}

fn shape_counts(form: &str) -> ShapeCounts {
    let mut c = ShapeCounts::default();
    let Some(slots) = formation_slots(form) else {
        return c;
    };
    for s in slots {
        let Some(meta) = slot_info(form, s.code) else {
            continue;
        };
        match meta.group {
            PosGroup::Dc => c.dc += 1,
            PosGroup::Dm => c.dm += 1,
            PosGroup::Mc => c.mc += 1,
            PosGroup::Amc => c.amc += 1,
            PosGroup::AmLr => c.wide_att += 1,
            PosGroup::MLr => c.wide_mid += 1,
            PosGroup::DLr | PosGroup::WbLr => c.fb_wb += 1,
            PosGroup::St => c.st += 1,
            PosGroup::Gk => {}
        }
    }
    c
}

fn matchup_for_pair(
    ip_form: &str,
    oop_form: &str,
    rep: &OpponentReport,
    lang: Lang,
) -> (f64, Vec<String>) {
    let by_key: HashMap<&str, &OpponentSector> = rep.sectors.iter().map(|s| (s.key, s)).collect();
    let them = |k: &str| by_key.get(k).and_then(|s| s.them_val);
    let diff = |k: &str| by_key.get(k).and_then(|s| s.diff);
    let avg_d = overall_diff(rep).unwrap_or(0.0);

    let ip = shape_counts(ip_form);
    let oop = shape_counts(oop_form);
    let mut pts = 55.0f64;
    let mut reasons: Vec<(f64, String)> = Vec::new();

    // 1. Weak opponent full-backs -> attack with high wingers (AML/AMR) or wing-backs + wingers.
    if rep.own.beats_fbs != Some(false)
        && (them("fb_def").is_some_and(|v| v <= 11.8) || diff("fb_def").is_some_and(|d| d >= 1.2))
    {
        if ip.wide_att >= 2 {
            pts += 12.0;
            reasons.push((
                12.0,
                l(
                    lang,
                    "Extremos altos (AML/AMR) exploram os laterais vulneráveis deles.",
                    "High wingers (AML/AMR) isolate and exploit their vulnerable full-backs.",
                )
                .to_string(),
            ));
        } else if ip.wide_mid >= 2 {
            pts += 6.0;
            reasons.push((
                6.0,
                l(
                    lang,
                    "Largura natural nas alas para testar os laterais deles.",
                    "Natural flank width to stretch their full-backs.",
                )
                .to_string(),
            ));
        }
    } else if them("fb_def").is_some_and(|v| v >= 13.5) && ip.amc + ip.st >= 3 {
        pts += 7.0;
        reasons.push((
            7.0,
            l(
                lang,
                "Laterais fortes deles: concentra mais gente no corredor central.",
                "Strong opponent full-backs: overload the central corridor instead.",
            )
            .to_string(),
        ));
    }

    // 2. Vulnerable centre-backs (slow or weak in the air) -> 2 strikers, ST + wide forwards or ST + AMC.
    let slow_cbs = them("cb_pace").is_some_and(|v| v <= 11.5)
        || diff("cb_pace").is_some_and(|d| d >= 1.5);
    if rep.own.beats_cbs != Some(false)
        && (slow_cbs || diff("cb_air").is_some_and(|d| d >= 1.5))
    {
        if ip.st >= 2 {
            pts += 12.0;
            reasons.push((
                12.0,
                l(
                    lang,
                    "Dois avançados para fixar e punir os centrais vulneráveis deles.",
                    "Two strikers pin and punish their vulnerable centre-backs.",
                )
                .to_string(),
            ));
        } else if slow_cbs && ip.st == 1 && ip.wide_att >= 2 {
            pts += 10.0;
            reasons.push((
                10.0,
                l(
                    lang,
                    "Extremos altos e avançado atacam as costas dos centrais deles, mais lentos.",
                    "High wide forwards and the striker run in behind their slower centre-backs.",
                )
                .to_string(),
            ));
        } else if ip.st == 1 && ip.amc >= 1 {
            pts += 8.0;
            reasons.push((
                8.0,
                l(
                    lang,
                    "Avançado + médio ofensivo (AMC) atacam os espaços entre os centrais.",
                    "Striker + attacking midfielder (AMC) attack the gaps around their centre-backs.",
                )
                .to_string(),
            ));
        }
    }

    // 3. Creative opponent midfield -> DM screen + 3-man central block out of possession.
    if them("mid_create").is_some_and(|v| v >= 13.5) {
        let oop_mid = oop.dm + oop.mc;
        if oop.dm >= 1 && oop_mid >= 3 {
            pts += 11.0;
            reasons.push((
                11.0,
                l(
                    lang,
                    "Trinco (DM) e bloco central a 3 fecham o meio-campo criativo deles.",
                    "Holding DM and 3-man central block shut down their creative midfield.",
                )
                .to_string(),
            ));
        } else if oop.dm >= 2 {
            pts += 9.0;
            reasons.push((
                9.0,
                l(
                    lang,
                    "Duplo pivô defensivo (2 DM) trava a criação interior deles.",
                    "Double pivot (2 DMs) screens their central creators.",
                )
                .to_string(),
            ));
        }
    }

    // 4. Dangerous opponent wingers -> double up on the flanks out of possession.
    if them("wing").is_some_and(|v| v >= 13.8) || diff("wing").is_some_and(|d| d <= -1.0) {
        if oop.fb_wb >= 2 && oop.wide_mid >= 2 {
            pts += 11.0;
            reasons.push((
                11.0,
                l(
                    lang,
                    "Dobras defensivas nos flancos sem bola (lateral + médio ala) travam os extremos deles.",
                    "Flank doubling out of possession (full-back + wide midfielder) contains their wingers.",
                )
                .to_string(),
            ));
        } else if oop.dc >= 3 && oop.fb_wb >= 2 {
            pts += 9.0;
            reasons.push((
                9.0,
                l(
                    lang,
                    "Linha de 5 sem bola dá cobertura imediata aos alas contra os extremos deles.",
                    "Back-5 out of possession gives immediate cover against their dangerous wingers.",
                )
                .to_string(),
            ));
        }
    }

    // 5. Fast/dangerous opponent forwards or stronger opponent overall -> back-3/5 or double pivot.
    if diff("fw_pace").is_some_and(|d| d <= -1.5)
        || diff("air_att").is_some_and(|d| d <= -1.5)
        || avg_d <= -1.0
    {
        if oop.dc >= 3 {
            pts += 10.0;
            reasons.push((
                10.0,
                l(
                    lang,
                    "Terceiro central sem bola protege a profundidade e a área contra o ataque deles.",
                    "Extra centre-back out of possession protects space in behind and the box.",
                )
                .to_string(),
            ));
        } else if oop.dm >= 2 {
            pts += 7.0;
            reasons.push((
                7.0,
                l(
                    lang,
                    "Dois trincos protegem os centrais perante avançados fortes/rápidos.",
                    "Two holding midfielders shield the centre-backs against dangerous forwards.",
                )
                .to_string(),
            ));
        }
    }

    // 6. Passive press / weaker opponent -> push extra attackers into the final third.
    if them("press").is_some_and(|v| v <= 10.8) || avg_d >= 1.0 {
        let att_lines = ip.st + ip.amc + ip.wide_att;
        if att_lines >= 4 {
            pts += 9.0;
            reasons.push((
                9.0,
                l(
                    lang,
                    "Adversário passivo: mais unidades no último terço para desmontar o bloco.",
                    "Passive opponent: extra bodies in the final third to break down their block.",
                )
                .to_string(),
            ));
        }
    }

    // Small penalty for very awkward IP->OOP transitions so realistic pairs win ties.
    let pc = pair_cost(ip_form, oop_form);
    pts -= (pc * 0.45).min(8.0);

    reasons.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out_reasons: Vec<String> = reasons.into_iter().take(3).map(|(_, r)| r).collect();
    if out_reasons.is_empty() {
        out_reasons.push(
            l(
                lang,
                "Equilíbrio sólido entre posse e organização defensiva para este confronto.",
                "Balanced transition between possession and defensive solidity for this matchup.",
            )
            .to_string(),
        );
    }
    (pts.clamp(35.0, 99.0), out_reasons)
}

fn eval_squad_fit(tactic: &Tactic, squad: &[Player], mode: FitMode) -> Option<u8> {
    if squad.len() < 11 {
        return None;
    }
    let pm: HashMap<&str, &Player> = squad.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut sum = 0u32;
    let mut n = 0u32;
    for s in &tactic.slots {
        if let Some(&p) = s.pid.as_deref().and_then(|id| pm.get(id)) {
            sum += u32::from(slot_score(p, tactic, s, mode));
            n += 1;
        }
    }
    (n > 0).then(|| ((sum as f32) / (n as f32)).round() as u8)
}

/// How far below the current shape's XI fit an alternative may fall.
const MAX_FIT_LOSS: u8 = 2;

/// Puts the plain defensive role of each position in a shape the user doesn't play yet.
fn use_plain_oop_roles(t: &mut Tactic) {
    for s in &mut t.slots {
        if let Some(m) = slot_info(&t.oop_form, &s.oop_code) {
            s.oop = oop_role(m.group).to_string();
        }
    }
}

/// Keeps a game-plan version within what the user's team can do: the match plan wins, instructions
/// the XI can't carry out go back to `base`, and so do specialist defensive roles.
fn fit_to_own_team(tactic: &mut Tactic, base: &Tactic, rep: &OpponentReport) {
    for (key, value) in ti_diff_vs(base, tactic) {
        if !rep.own.can_do(&key, value) {
            set_ti(tactic, &key, ti_val(base, &key));
        }
    }
    for item in &rep.plan {
        set_ti(tactic, item.ti, item.value);
    }
    for (s, b) in tactic.slots.iter_mut().zip(&base.slots) {
        let plain = slot_info(&base.oop_form, &b.oop_code).map(|m| oop_role(m.group));
        if s.oop != b.oop && plain != Some(s.oop.as_str()) {
            s.oop.clone_from(&b.oop);
        }
    }
}

/// The user's current shape plus up to 2 alternatives, best first. An alternative is only listed
/// when it beats the current shape here and the user's squad fits it nearly as well.
pub fn opponent_formations(
    base: &Tactic,
    squad: &[Player],
    rep: &OpponentReport,
    mode: FitMode,
    lang: Lang,
) -> Vec<OpponentFormation> {
    let mut pairs: Vec<(&'static str, &'static str)> = formation_pairs(3)
        .into_iter()
        .map(|fp| (fp.ip, fp.oop))
        .collect();

    // Ensure the user's current `(base.ip_form, base.oop_form)` is evaluated if catalogued.
    let base_pair = crate::data::FORMATIONS
        .iter()
        .find(|f| f.name == base.ip_form)
        .zip(
            crate::data::FORMATIONS
                .iter()
                .find(|f| f.name == base.oop_form),
        )
        .map(|(ip, oop)| (ip.name, oop.name));
    if let Some(bp) = base_pair {
        if !pairs.contains(&bp) {
            pairs.push(bp);
        }
    }

    let mut scored: Vec<(f64, OpponentFormation)> = pairs
        .into_iter()
        .map(|(ip, oop)| {
            let (mscore, reasons) = matchup_for_pair(ip, oop, rep, lang);
            let same_as_base = base.ip_form == ip && base.oop_form == oop;
            let mut tac = if same_as_base {
                base.clone()
            } else {
                let mut other = retarget_tactic(base, ip, oop, lang);
                use_plain_oop_roles(&mut other);
                other
            };
            for item in &rep.plan {
                set_ti(&mut tac, item.ti, item.value);
            }
            if squad.len() >= 11 {
                auto_pick_xi(&mut tac, squad, mode);
            }
            tac.name = format!("{} ({ip})", base.name);
            let squad_fit = eval_squad_fit(&tac, squad, mode);
            // Weight matchup + squad fit (with a gentle +3 familiarity bonus for staying in the base shape).
            let raw = match squad_fit {
                Some(sf) => mscore * 0.55 + f64::from(sf) * 0.45,
                None => mscore,
            } + if same_as_base { 3.0 } else { 0.0 };
            let familiarity_note = if same_as_base {
                l(
                    lang,
                    "Mesma forma da tua tática base: zero perda de familiaridade.",
                    "Matches your current shape: zero familiarity loss.",
                )
                .to_string()
            } else {
                l(
                    lang,
                    "Muda a forma (afeta a familiaridade tática): ideal se a preparares como versão alternativa.",
                    "Changes shape (affects tactical familiarity): best saved or trained as an alternative tactic.",
                )
                .to_string()
            };
            (
                raw,
                OpponentFormation {
                    ip_form: ip,
                    oop_form: oop,
                    same_as_base,
                    score: raw.clamp(1.0, 99.0).round() as u8,
                    squad_fit,
                    reasons,
                    familiarity_note,
                    tactic: tac,
                },
            )
        })
        .collect();

    scored.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| (a.1.ip_form, a.1.oop_form).cmp(&(b.1.ip_form, b.1.oop_form)))
    });

    let current = scored
        .iter()
        .position(|(_, f)| f.same_as_base)
        .map(|i| scored.remove(i));
    let current_score = current.as_ref().map_or(f64::NEG_INFINITY, |(v, _)| *v);
    let current_fit = current.as_ref().and_then(|(_, f)| f.squad_fit);
    let reference_fit = current_fit.or_else(|| scored.iter().filter_map(|(_, f)| f.squad_fit).max());

    // Distinct in-possession shapes, so the alternatives are genuinely different.
    let mut seen_ip: HashSet<&str> = current.iter().map(|(_, f)| f.ip_form).collect();
    let limit = 3 - seen_ip.len();
    let mut out: Vec<OpponentFormation> = scored
        .into_iter()
        .filter(|(v, f)| {
            let fits = f
                .squad_fit
                .zip(reference_fit)
                .is_none_or(|(fit, reference)| fit + MAX_FIT_LOSS >= reference);
            *v > current_score && fits
        })
        .map(|(_, f)| f)
        .filter(|f| seen_ip.insert(f.ip_form))
        .take(limit)
        .collect();
    if let Some(reference) = current_fit {
        for f in &mut out {
            if let Some(fit) = f.squad_fit {
                f.reasons.push(match lang {
                    Lang::Pt => format!("O teu XI encaixa a {fit}%, contra {reference}% na tua forma atual."),
                    Lang::En => format!("Your XI fits it at {fit}%, against {reference}% in your current shape."),
                });
            }
        }
    }
    out.extend(current.map(|(_, f)| f));
    out
}

/// Builds 1–3 tailored versions of `base` matched to the opponent's weaknesses and strength gap:
/// 1) a TI-only "Exploit Weaknesses" version (ideal for FM's Next Match scope), plus
/// 2) 1–2 matchup-calibrated full variants (`Dominate`, `Balanced Control`, or `Compact & Counter`).
pub fn opponent_variants(
    base: &Tactic,
    squad: &[Player],
    opp: &[Player],
    rep: &OpponentReport,
    mode: FitMode,
    lang: Lang,
) -> Vec<OpponentVariant> {
    let mut out = Vec::new();
    let tweaks = opponent_tweaks(base, rep, lang);

    // 1. TI-only version targeting every identified opponent weakness (zero role/mentality churn).
    let mut exploit = base.clone();
    for item in &rep.plan {
        set_ti(&mut exploit, item.ti, item.value);
    }
    for tw in &tweaks {
        for (k, &v) in &tw.ti_changes {
            if !rep.plan.iter().any(|i| i.ti == k.as_str()) {
                set_ti(&mut exploit, k, v);
            }
        }
    }
    if let Some(v) = build_variant(
        "exploit",
        l(lang, "Explorar fragilidades", "Exploit weaknesses").to_string(),
        weakness_summary(rep, lang),
        base,
        exploit,
        lang,
    ) {
        out.push(v);
    }

    // 2. Matchup-calibrated full variants from `game_plan` (only when squad is loaded or base has slots).
    let avg_d = overall_diff(rep).unwrap_or(0.0);
    let stronger_opp = avg_d <= -0.75 || rep.strengths.len() > rep.weaknesses.len() + 1;
    let weaker_opp = avg_d >= 0.75 || rep.weaknesses.len() > rep.strengths.len() + 1;

    let kinds: [(&'static str, GameStateKind, &str, &str); 2] = if stronger_opp {
        [
            (
                "counter",
                GameStateKind::AwayStrong,
                l(lang, "Compacto e transição", "Compact & counter"),
                l(
                    lang,
                    "Adversário superior: versão mais prudente, à procura da transição.",
                    "Stronger opponent: a more cautious version that looks for the break.",
                ),
            ),
            (
                "control",
                GameStateKind::AwayEqual,
                l(lang, "Controlo equilibrado", "Balanced control"),
                l(
                    lang,
                    "Alternativa equilibrada: mantém estrutura defensiva sem abdicar da posse.",
                    "Measured alternative: stay solid without surrendering possession.",
                ),
            ),
        ]
    } else if weaker_opp {
        [
            (
                "dominate",
                GameStateKind::HomeWeak,
                l(lang, "Dominar e desmontar", "Dominate & break down"),
                l(
                    lang,
                    "Adversário mais acessível: assume o jogo com o que a tua equipa faz bem.",
                    "Weaker opponent: take the initiative with what your team does well.",
                ),
            ),
            (
                "control",
                GameStateKind::AwayEqual,
                l(lang, "Controlo equilibrado", "Balanced control"),
                l(
                    lang,
                    "Alternativa mais prudente para jogos fora: controla o ritmo sem expor a defesa.",
                    "Cautious away alternative: control the tempo without exposing rest-defence.",
                ),
            ),
        ]
    } else {
        let second = if rep.weaknesses.len() >= rep.strengths.len() {
            (
                "dominate",
                GameStateKind::HomeWeak,
                l(lang, "Dominar e desmontar", "Dominate & break down"),
                l(
                    lang,
                    "Versão mais agressiva para atacar os setores frágeis deles desde o início.",
                    "Front-foot version to attack their weaker units from the start.",
                ),
            )
        } else {
            (
                "counter",
                GameStateKind::AwayStrong,
                l(lang, "Compacto e transição", "Compact & counter"),
                l(
                    lang,
                    "Versão mais prudente para neutralizar os pontos fortes deles e sair em transição.",
                    "Cautious version to neutralise their threats and hit on the break.",
                ),
            )
        };
        [
            (
                "control",
                GameStateKind::AwayEqual,
                l(lang, "Controlo equilibrado", "Balanced control"),
                l(
                    lang,
                    "Equipas equilibradas: mantém solidez e explora os pequenos desajustes deles.",
                    "Evenly matched sides: stay organised and exploit their smaller edges.",
                ),
            ),
            second,
        ]
    };

    for (key, kind, title, summary) in kinds {
        let mut gp = game_plan(base, squad, kind, opp, mode, lang);
        fit_to_own_team(&mut gp.tactic, base, rep);
        if let Some(v) = build_variant(
            key,
            title.to_string(),
            summary.to_string(),
            base,
            gp.tactic,
            lang,
        ) {
            out.push(v);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::TEMPLATES;
    use crate::engine::hungarian::{auto_pick_xi, tactic_from_template};
    use crate::engine::insights::opponent_report;
    use crate::engine::parsers::parse_squad;
    use crate::types::Attr;

    fn sample_squad() -> Vec<Player> {
        let csv = std::fs::read_to_string(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/fmsave_players.csv"),
        )
        .unwrap();
        parse_squad(&csv, Lang::En).players
    }

    #[test]
    fn opponent_tweaks_are_non_clashing_and_change_base() {
        let squad = sample_squad();
        let mut opp = squad.clone();
        // Make opponent slow with weak full-backs and passive pressing.
        for p in &mut opp {
            for a in [
                Attr::Pac,
                Attr::Acc,
                Attr::Mar,
                Attr::Tck,
                Attr::Pos,
                Attr::Wor,
                Attr::Agg,
                Attr::Sta,
            ] {
                p.a.insert(a, 8.0);
            }
        }
        let mut base = tactic_from_template(&TEMPLATES[1]); // balanced 4-2-3-1 (no TIs)
        auto_pick_xi(&mut base, &squad, FitMode::Pure);
        let rep = opponent_report(&base, &squad, &opp, FitMode::Pure, Lang::En);
        let tweaks = opponent_tweaks(&base, &rep, Lang::En);
        assert!(!tweaks.is_empty(), "expected tweaks for weak opponent");
        for (i, a) in tweaks.iter().enumerate() {
            let da = tactical_tweak(a.id).unwrap();
            assert!(tweak_changes_tactic(da, &base));
            for b in &tweaks[i + 1..] {
                let db = tactical_tweak(b.id).unwrap();
                assert!(!tweaks_clash(da, db), "{} clashes with {}", a.id, b.id);
            }
        }
    }

    #[test]
    fn opponent_variants_include_ti_only_exploit_and_matchup_variants() {
        let squad = sample_squad();
        let mut opp = squad.clone();
        for p in &mut opp {
            for a in Attr::ALL {
                p.a.insert(a, 9.0);
            }
        }
        let mut base = tactic_from_template(&TEMPLATES[1]);
        auto_pick_xi(&mut base, &squad, FitMode::Pure);
        let rep = opponent_report(&base, &squad, &opp, FitMode::Pure, Lang::En);
        let variants = opponent_variants(&base, &squad, &opp, &rep, FitMode::Pure, Lang::En);
        assert!(variants.len() >= 2, "expected exploit + matchup variants");
        assert_eq!(variants[0].key, "exploit");
        assert!(variants[0].ti_only);
        assert!(!variants[0].ti_diff.is_empty());
        assert!(variants.iter().any(|v| v.key == "dominate"));
    }

    #[test]
    fn formations_compare_with_the_current_shape_and_respect_squad_fit() {
        let squad = sample_squad();
        let mut opp = squad.clone();
        for p in &mut opp {
            for a in [Attr::Pac, Attr::Acc, Attr::Mar, Attr::Tck, Attr::Pos] {
                p.a.insert(a, 8.0);
            }
        }
        let mut base = tactic_from_template(&TEMPLATES[1]);
        auto_pick_xi(&mut base, &squad, FitMode::Pure);
        let rep = opponent_report(&base, &squad, &opp, FitMode::Pure, Lang::En);
        let forms = opponent_formations(&base, &squad, &rep, FitMode::Pure, Lang::En);
        let ips: HashSet<&str> = forms.iter().map(|f| f.ip_form).collect();
        assert_eq!(ips.len(), forms.len(), "alternatives should offer distinct IP shapes");
        assert!(forms.iter().all(|f| f.squad_fit.is_some() && !f.reasons.is_empty()));

        let current = forms.iter().find(|f| f.same_as_base).expect("current shape listed");
        for f in &forms {
            assert!(f.score >= current.score, "{} is worse than the current shape", f.ip_form);
            assert!(f.squad_fit.unwrap() + MAX_FIT_LOSS >= current.squad_fit.unwrap());
        }
    }

    /// Opponent better than us everywhere, with a fierce press: the old advice was to go long to
    /// forwards who lose every duel and to bring in tracking roles.
    #[test]
    fn advice_never_asks_for_what_the_own_team_cannot_do() {
        let squad = sample_squad();
        let mut opp = squad.clone();
        for p in &mut opp {
            for v in p.a.values_mut() {
                *v = 18.0;
            }
        }
        let mut base = tactic_from_template(&TEMPLATES[1]);
        auto_pick_xi(&mut base, &squad, FitMode::Pure);
        let rep = opponent_report(&base, &squad, &opp, FitMode::Pure, Lang::En);
        assert_eq!(rep.own.beats_cbs, Some(false));
        assert!(rep.plan.iter().all(|i| i.ti != "buildup"), "plan goes long");
        let tweaks = opponent_tweaks(&base, &rep, Lang::En);
        assert!(!tweaks.is_empty());
        assert!(tweaks.iter().all(|t| t.id != "Go Long"));

        for v in opponent_variants(&base, &squad, &opp, &rep, FitMode::Pure, Lang::En) {
            for (key, &value) in &v.ti_diff {
                assert!(rep.own.can_do(key, value), "{}: {key}={value}", v.key);
            }
            for item in &rep.plan {
                assert_eq!(ti_val(&v.tactic, item.ti), item.value, "{} fights the plan", v.key);
            }
            for (s, b) in v.tactic.slots.iter().zip(&base.slots) {
                let plain = slot_info(&base.oop_form, &b.oop_code).map(|m| oop_role(m.group));
                assert!(s.oop == b.oop || plain == Some(s.oop.as_str()), "{}: {}", v.key, s.oop);
            }
        }
    }

    #[test]
    fn attacks_a_weak_full_back_only_down_a_flank_the_team_uses() {
        let squad = sample_squad();
        let mut base = tactic_from_template(&TEMPLATES[1]);
        auto_pick_xi(&mut base, &squad, FitMode::Pure);
        let mut own = opponent_report(&base, &squad, &squad, FitMode::Pure, Lang::En).own;
        own.left.attack = Some(13.0);
        own.right.attack = Some(13.0);
        assert!(own.can_do("progress", 3));
        own.right.attack = Some(11.0);
        assert!(!own.can_do("progress", 3), "right flank is much weaker");
        own.right.attack = Some(15.0);
        own.right.players = 0;
        assert!(!own.can_do("progress", 3), "nobody plays on the right");
    }
}
