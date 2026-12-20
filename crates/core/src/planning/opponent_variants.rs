//! Opponent-targeted FM27 Tactical Tweaks and tailored Tactic Versions.
//!
//! Combines `OpponentReport`'s 9-sector comparison with `TACTICAL_TWEAKS` and `game_plan` to
//! suggest non-clashing tweaks and match-ready versions of the user's current tactic that target
//! the next opponent's weaknesses (directly usable with Next Match / All Matches in FM).

use crate::data::{
    l, mentality_name, role_by_id, role_name, t, tactical_tweak, ti_by_key, ti_name, ti_opt_name,
    ti_val, tweak_changes_tactic, tweak_ti_step, tweaks_clash,
};
use crate::engine::scoring::FitMode;
use crate::planning::gameplans::game_plan;
use crate::planning::generator::changed_familiarity_areas;
use crate::types::{
    GameStateKind, Lang, Mentality, OpponentReport, OpponentSector, Player, Tactic,
    TacticalTweakDef, TweakMove,
};
use std::collections::{BTreeMap, HashMap};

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

/// Suggests non-clashing FM27 Tactical Tweaks that still change `base` and fit `rep`.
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
        if ti_changes.is_empty() && effect.is_empty() {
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
                    "Adversário superior: bloco mais seguro, menos espaço nas costas e transição rápida.",
                    "Stronger opponent: tighter block, less space behind and quick transitions.",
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
                    "Adversário mais acessível: estica o bloco deles, mete mais gente na área e pressiona cedo.",
                    "Weaker opponent: stretch their block, add box presence and press high.",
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
        let gp = game_plan(base, squad, kind, opp, mode, lang);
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
}
