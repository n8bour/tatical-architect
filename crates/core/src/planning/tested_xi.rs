//! Fits the squad into complete tested tactics, and ranks every candidate in estimated season points.

use super::generator::{build_plan_summary, changed_familiarity_areas};
use crate::data::tested::TESTED_TIS;
use crate::data::tested_tactics::{TestedTactic, TESTED_TACTICS};
use crate::data::{l, role_by_id, slot_info};
use crate::engine::audit::audit_tactic_with_league;
use crate::engine::hungarian::hungarian;
use crate::engine::scoring::{foot_factor, role_score, slot_score};
use crate::engine::season_points::{
    attribute_points, combined_loss, position_loss, role_fit_points, typical_points,
};
use crate::engine::synergy::synergy_report;
use crate::types::{
    GeneratedCandidate, GeneratorConfig, Lang, LeagueContext, Player, PosGroup, Side, SlotMeta,
    Tactic,
};
use std::collections::BTreeMap;

/// Every player's season points by position group, and what each position costs him.
pub(super) struct PointTable {
    attributes: Vec<[f32; PosGroup::COUNT]>,
    losses: Vec<[[f32; 3]; PosGroup::COUNT]>,
    /// An average league starter by position group.
    starter: [f32; PosGroup::COUNT],
}

impl PointTable {
    pub(super) fn new(players: &[Player], league: Option<&LeagueContext>) -> Self {
        let sides = [Side::L, Side::C, Side::R];
        Self {
            attributes: players
                .iter()
                .map(|p| PosGroup::ALL.map(|g| attribute_points(p, g)))
                .collect(),
            losses: players
                .iter()
                .map(|p| PosGroup::ALL.map(|g| sides.map(|s| position_loss(p, g, s))))
                .collect(),
            starter: league
                .and_then(|l| l.starter_points)
                .unwrap_or_else(|| PosGroup::ALL.map(typical_points)),
        }
    }

    /// Season points a player loses to his ratings in both of the slot's positions.
    pub(super) fn loss(&self, pi: usize, ip: &SlotMeta, oop: &SlotMeta) -> f32 {
        let lost = |s: &SlotMeta| self.losses[pi][s.group as usize][s.side as usize];
        combined_loss(lost(ip), lost(oop))
    }

    /// Season points of a player in a slot, over an average league starter there.
    fn over_average(&self, pi: usize, ip: &SlotMeta, oop: &SlotMeta) -> f64 {
        let g = ip.group as usize;
        (self.attributes[pi][g] - self.starter[g] - self.loss(pi, ip, oop)) as f64
    }

    fn xi_points(&self, t: &Tactic, players: &[Player]) -> f64 {
        t.slots
            .iter()
            .filter_map(|s| {
                let pi = players.iter().position(|p| s.pid.as_ref() == Some(&p.id))?;
                let ip = slot_info(&t.ip_form, &s.ip_code)?;
                let oop = slot_info(&t.oop_form, &s.oop_code)?;
                Some(self.over_average(pi, &ip, &oop))
            })
            .sum()
    }
}

/// Points per game credited to a tactic the app builds itself, as none has been tested. App estimate,
/// from the only 4-4-2 style tactic found on metaFM for 27.2.1 (4-4-2 DRAGN, 1.759).
const UNTESTED_PPG: f64 = 1.76;
/// Share of a tested tactic's lead that counts. App estimate: the tests use identical squads.
const TESTED_LEAD_SHARE: f64 = 1.0 / 3.0;
const SEASON_MATCHES: f64 = 38.0;
/// Season points per familiarity area to relearn. App estimate: an unlearned tactic costs about 11
/// points over a season, and most of it comes back within half of one.
const SWITCH_POINTS_PER_AREA: f64 = 0.6;
/// The base tactic opens the list unless another candidate beats its total by more than this.
const BASE_MARGIN: u8 = 5;

/// Sets `total`, `score_v` and `xi_points` from season points, so tested and app-built tactics
/// compare on one scale: 50 is an average league XI in an untested tactic.
fn rate(
    c: &mut GeneratedCandidate,
    table: &PointTable,
    players: &[Player],
    cfg: &GeneratorConfig,
    ppg: f64,
) {
    /// Flattens the ends of the scale instead of clamping them.
    const SPREAD: f64 = 60.0;
    let xi = table.xi_points(&c.tactic, players);
    let lead = (ppg - UNTESTED_PPG) * SEASON_MATCHES * TESTED_LEAD_SHARE;
    let relearn = cfg.current.as_ref().map_or(0.0, |cur| {
        changed_familiarity_areas(cur, &c.tactic) as f64 * SWITCH_POINTS_PER_AREA
    });
    c.score_v = xi + lead - relearn;
    c.total = (50.0 + 50.0 * (c.score_v / SPREAD).tanh()).round() as u8;
    // Without league data the average is a made-up player, so the number would mean little.
    let has_average = cfg
        .league
        .as_ref()
        .is_some_and(|l| l.starter_points.is_some());
    c.xi_points = has_average.then_some(xi);
}

/// Adds the tested tactics to the app-built `candidates` and puts them all in order.
pub(super) fn rank_with_tested(
    mut candidates: Vec<GeneratedCandidate>,
    table: &PointTable,
    players: &[Player],
    cfg: &GeneratorConfig,
    lang: Lang,
) -> Vec<GeneratedCandidate> {
    for c in &mut candidates {
        rate(c, table, players, cfg, UNTESTED_PPG);
    }
    for x in &TESTED_TACTICS {
        let mut c = candidate(x, table, players, cfg, lang);
        rate(&mut c, table, players, cfg, x.ppg);
        candidates.push(c);
    }
    candidates.sort_by(|a, b| b.score_v.total_cmp(&a.score_v));
    let best = candidates.first().map_or(0, |c| c.total);
    let base = candidates
        .iter()
        .position(|c| c.tactic.name == TESTED_TACTICS[0].name);
    if let Some(i) = base.filter(|&i| candidates[i].total + BASE_MARGIN >= best) {
        candidates[..=i].rotate_right(1);
    }
    candidates
}

fn candidate(
    x: &TestedTactic,
    table: &PointTable,
    players: &[Player],
    cfg: &GeneratorConfig,
    lang: Lang,
) -> GeneratedCandidate {
    let mut t = x.tactic();
    pick_players(&mut t, table, players, cfg);
    let league = cfg.league.as_ref();
    let audit = audit_tactic_with_league(&t, players, cfg.fit_mode, league, lang);
    let synergy = synergy_report(&t, players, lang);
    let whole = l(
        lang,
        "Parte da tática testada, que só foi avaliada inteira.",
        "Part of the tested tactic, which was only measured as a whole.",
    );
    let reasons = t.ti.keys().map(|key| {
        let core = TESTED_TIS.iter().find(|i| i.key == key);
        let why = core.map_or(whole, |i| lang.pick(i.pt, i.en));
        (key.clone(), why.to_string())
    });
    let pi_reasons = t.slots.iter().filter(|s| !s.pis.is_empty()).map(|s| {
        let whys = s.pis.iter().map(|p| (p.clone(), whole.to_string()));
        (s.ip_code.clone(), whys.collect())
    });
    let fits: Vec<f64> = t
        .slots
        .iter()
        .filter_map(|s| {
            let p = players.iter().find(|p| s.pid.as_ref() == Some(&p.id))?;
            Some(slot_score(p, &t, s, cfg.fit_mode) as f64)
        })
        .collect();
    GeneratedCandidate {
        ip_form: x.ip_form.to_string(),
        oop_form: x.oop_form.to_string(),
        fit_avg: (fits.iter().sum::<f64>() / fits.len().max(1) as f64).round() as u8,
        balance: audit.overall,
        syn: synergy.score,
        total: 0,
        score_v: 0.0,
        xi_points: None,
        reasons: reasons.collect(),
        pi_reasons: pi_reasons.collect::<BTreeMap<_, _>>(),
        ment_why: whole.to_string(),
        plan_summary: format!(
            "{} {}",
            credit(x, lang),
            build_plan_summary(x.ip_form, x.oop_form, &t, &synergy, cfg.style, league, lang)
        ),
        audit,
        synergy,
        tactic: t,
    }
}

fn credit(x: &TestedTactic, lang: Lang) -> String {
    let (name, author, ppg) = (x.name, x.author, x.ppg);
    match lang {
        Lang::Pt => format!(
            "{name}, de {author}: tática testada completa ({ppg:.2} pontos por jogo no metaFM, com plantéis iguais). Defina à mão no FM: {}.",
            x.by_hand_pt
        ),
        Lang::En => format!(
            "{name} by {author}: a complete tested tactic ({ppg:.2} points a game on metaFM, with equal squads). Set by hand in FM: {}.",
            x.by_hand_en
        ),
    }
}

/// Puts the best XI in the tactic's fixed slots and roles.
fn pick_players(t: &mut Tactic, table: &PointTable, players: &[Player], cfg: &GeneratorConfig) {
    /// Outweighs any difference between two players.
    const MUST_PLAY: f64 = 1000.0;
    const YOUTH_POINTS: f64 = 3.0;
    const EMPTY: f64 = 1e5;
    let columns = players.len().max(t.slots.len());
    let cost: Vec<Vec<f64>> = t
        .slots
        .iter()
        .map(|s| {
            let ip = slot_info(&t.ip_form, &s.ip_code).expect("tested slot");
            let oop = slot_info(&t.oop_form, &s.oop_code).expect("tested slot");
            let ip_role = role_by_id(&s.ip);
            let fit = |p: &Player, role: &str, m: &SlotMeta| {
                role_by_id(role)
                    .and_then(|r| role_score(p, r, m.group, cfg.fit_mode))
                    .map_or(0.0, |f| f.score as f32)
            };
            let mut row = vec![EMPTY; columns];
            for (pi, p) in players.iter().enumerate() {
                let ff = if cfg.weak_foot_flanks {
                    ip_role.map_or(1.0, |r| foot_factor(p, &ip, r))
                } else {
                    1.0
                };
                let role_fit = fit(p, &s.ip, &ip) * ff * 0.55 + fit(p, &s.oop, &oop) * 0.45;
                let foot_penalty = (1.0 - ff) as f64 * 1.5;
                let named = cfg.must.contains(&p.id) || cfg.star.as_ref() == Some(&p.id);
                row[pi] = -(table.over_average(pi, &ip, &oop)
                    + role_fit_points(role_fit) as f64
                    - foot_penalty
                    + f64::from(named) * MUST_PLAY
                    + f64::from(cfg.youth.contains(&p.id)) * YOUTH_POINTS);
            }
            row
        })
        .collect();
    let picked = hungarian(&cost);
    for (s, pi) in t.slots.iter_mut().zip(picked) {
        s.pid = players.get(pi).map(|p| p.id.clone());
    }
}

/// Starters below 80% match sharpness, with their percentage. A whole team at 75% lost 0.37 points
/// a game in caiograco's tests.
pub fn short_of_sharpness<'a>(t: &Tactic, players: &'a [Player]) -> Vec<(&'a str, u8)> {
    const SHARP: f32 = 80.0;
    t.slots
        .iter()
        .filter_map(|s| players.iter().find(|p| s.pid.as_ref() == Some(&p.id)))
        .filter_map(|p| Some((p.name.as_str(), p.sharpness.filter(|&v| v < SHARP)? as u8)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::tested_tactics::matching_tested_tactic;
    use crate::engine::parse_squad;
    use crate::planning::generate_tactic;
    use crate::types::{FitMode, PlanStyle};

    fn squad() -> Vec<Player> {
        parse_squad(
            include_str!("../../../../tests/fixtures/squad_en.csv"),
            Lang::En,
        )
        .players
    }

    fn config() -> GeneratorConfig {
        GeneratorConfig {
            fit_mode: FitMode::Me,
            ..GeneratorConfig::default()
        }
    }

    fn generate(players: &[Player], cfg: &GeneratorConfig) -> Vec<GeneratedCandidate> {
        let r = generate_tactic(players, cfg, Lang::En, |_| {}).unwrap();
        std::iter::once(r.main).chain(r.alts).collect()
    }

    #[test]
    fn opens_with_the_whole_3133_and_offers_conventional_shapes() {
        let all = generate(&squad(), &config());
        assert_eq!(all[0].tactic.name, TESTED_TACTICS[0].name);
        assert!(matching_tested_tactic(&all[0].tactic).is_some());
        assert!(all
            .iter()
            .any(|c| matching_tested_tactic(&c.tactic).is_none()));
    }

    #[test]
    fn an_edited_tested_tactic_is_judged_like_any_other() {
        let mut t = TESTED_TACTICS[0].tactic();
        t.slots[1].pis.push("Stay wider".into());
        assert!(matching_tested_tactic(&t).is_none());
    }

    #[test]
    fn a_chosen_plan_never_gets_a_tested_tactic() {
        let cfg = GeneratorConfig {
            style: PlanStyle::HighBlock,
            ..config()
        };
        for c in generate(&squad(), &cfg) {
            assert!(matching_tested_tactic(&c.tactic).is_none());
        }
    }

    #[test]
    fn players_the_user_asked_for_start() {
        let players = squad();
        let outfield: Vec<&Player> = players
            .iter()
            .filter(|p| !p.pos.iter().any(|x| x == "GK"))
            .collect();
        let cfg = GeneratorConfig {
            must: vec![outfield[outfield.len() - 1].id.clone()],
            star: Some(outfield[outfield.len() - 2].id.clone()),
            ..config()
        };
        let t = &generate(&players, &cfg)[0].tactic;
        for id in cfg.must.iter().chain(&cfg.star) {
            assert!(t.slots.iter().any(|s| s.pid.as_ref() == Some(id)));
        }
    }

    #[test]
    fn a_switch_costs_points_only_for_what_changes() {
        let players = squad();
        let score = |current: Option<Tactic>| {
            let cfg = GeneratorConfig {
                current,
                ..config()
            };
            let all = generate(&players, &cfg);
            let base = all.iter().find(|c| c.tactic.name == TESTED_TACTICS[0].name);
            base.unwrap().score_v
        };
        let free = score(None);
        assert_eq!(score(Some(TESTED_TACTICS[0].tactic())), free);
        assert!(score(Some(TESTED_TACTICS[1].tactic())) < free);
    }

    #[test]
    fn unsharp_starters_are_named() {
        let mut players = squad();
        let mut t = generate(&players, &config()).remove(0).tactic;
        let starter = t.slots[1].pid.clone();
        for p in &mut players {
            let is_starter = starter.as_ref() == Some(&p.id);
            p.sharpness = Some(if is_starter { 56.0 } else { 94.0 });
        }
        let name = players.iter().find(|p| starter.as_ref() == Some(&p.id));
        let name = name.unwrap().name.as_str();
        assert_eq!(short_of_sharpness(&t, &players), [(name, 56)]);
        t.slots[1].pid = None;
        assert!(short_of_sharpness(&t, &players).is_empty());
    }

    #[test]
    fn pick_players_respects_weak_foot_flanks() {
        use crate::types::{Attr, Foot};
        let mut base_squad = squad();
        // Give two identical wide players opposing preferred feet on the left wing slot (ML).
        let mk_wide = |id: &str, foot: Foot| {
            let mut p = Player {
                id: id.into(),
                name: id.into(),
                pos: vec!["M_LR".into(), "M_LR:L".into(), "WB_LR".into(), "WB_LR:L".into()],
                pos_raw: "ML, WBL".into(),
                foot: Some(foot),
                ..Player::default()
            };
            for &a in &Attr::ALL {
                p.a.insert(a, 15.0);
            }
            p.pos_r.insert("ml".into(), 20.0);
            p.pos_r.insert("wbl".into(), 20.0);
            p
        };
        // Right-footed first, left-footed second — ML Winger prefers left foot.
        base_squad.push(mk_wide("right_ml", Foot::R));
        base_squad.push(mk_wide("left_ml", Foot::L));

        let mut t = TESTED_TACTICS[0].tactic();
        let table = PointTable::new(&base_squad, None);
        let cfg = GeneratorConfig {
            fit_mode: FitMode::Me,
            weak_foot_flanks: true,
            ..GeneratorConfig::default()
        };
        pick_players(&mut t, &table, &base_squad, &cfg);
        let ml = t.slots.iter().find(|s| s.ip_code == "ML").unwrap();
        assert_eq!(ml.pid.as_deref(), Some("left_ml"));
    }
}
