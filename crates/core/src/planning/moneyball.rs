//! Mustermann-style Moneyball percentile profile & archetype badges.
//!
//! Uses imported per-90 match statistics (`Player::stats`) against positional benchmarks when
//! present, and falls back to same-position attribute percentiles (`ScoutDb` cohort or calibrated
//! 1–20 distribution) otherwise. Percentiles are quantized to 5% intervals (5..=95) across
//! 20%-tier bands, matching Mustermann Iconic's readability design.

use crate::data::l;
use crate::types::{Attr, AttrLookup, Lang, Player, PosGroup, ScoutDb};

/// Minimum minutes before per-90 statistics carry a small-sample warning (Mustermann standard).
pub const MIN_SAMPLE_MINS: f32 = 700.0;

/// One slice/bar in a Mustermann-style positional percentile profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoneyballSlice {
    pub label: String,
    pub raw_display: String,
    /// Quantized to 5% steps in `5..=95`.
    pub percentile: u8,
}

/// Instant tactical/statistical profile badge earned when related slices clear `>= 75`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchetypeBadge {
    pub id: &'static str,
    pub label: String,
    pub desc: String,
}

/// Complete Moneyball evaluation for one player.
#[derive(Debug, Clone, PartialEq)]
pub struct MoneyballProfile {
    pub primary_group: PosGroup,
    pub slices: Vec<MoneyballSlice>,
    pub badges: Vec<ArchetypeBadge>,
    /// `true` when slices come from imported per-90 match data (`Player::stats`).
    pub is_match_stats: bool,
    /// Minutes played when known from imported stats.
    pub mins: Option<f32>,
    /// `true` when match stats exist but `mins < MIN_SAMPLE_MINS` (small-sample noise risk).
    pub low_sample: bool,
    /// Number of cohort peers compared against (`0` when using static benchmarks).
    pub cohort_size: usize,
}

/// Quantize a continuous `0.0..=1.0` rank to 5% steps in `5..=95`.
#[inline]
fn round_pct_5(frac: f32) -> u8 {
    let raw = (frac.clamp(0.05, 0.95) * 20.0).round() as i32 * 5;
    raw.clamp(5, 95) as u8
}

/// Map a value linearly against `[low, high]` benchmark bounds into 5% percentile steps.
#[inline]
fn bench_pct(val: f32, low: f32, high: f32, lower_is_better: bool) -> u8 {
    let t = if (high - low).abs() < 1e-5 {
        0.5
    } else if lower_is_better {
        (high - val) / (high - low)
    } else {
        (val - low) / (high - low)
    };
    round_pct_5(t)
}

fn primary_pos_group(p: &Player) -> PosGroup {
    if !p.nat_pos.is_empty() {
        for tok in &p.nat_pos {
            if let Some(g) = PosGroup::from_code(tok.split(':').next().unwrap_or(tok)) {
                return g;
            }
        }
    }
    for tok in &p.pos {
        if let Some(g) = PosGroup::from_code(tok.split(':').next().unwrap_or(tok)) {
            return g;
        }
    }
    PosGroup::Mc
}

fn mean_attrs(p: &impl AttrLookup, keys: &[Attr]) -> Option<f32> {
    let mut sum = 0.0_f32;
    let mut n = 0_usize;
    for &k in keys {
        if let Some(v) = p.attr(k) {
            sum += v;
            n += 1;
        }
    }
    (n > 0).then(|| sum / n as f32)
}

fn attr_percentile(
    player_val: f32,
    group: PosGroup,
    keys: &[Attr],
    cohort: Option<&ScoutDb>,
) -> (u8, usize) {
    if let Some(db) = cohort {
        let mut total = 0_usize;
        let mut below = 0_usize;
        for sp in &db.players {
            if !sp.has_pos_group(group) {
                continue;
            }
            if let Some(v) = mean_attrs(sp, keys) {
                total += 1;
                if v < player_val {
                    below += 1;
                }
            }
        }
        if total >= 25 {
            return (round_pct_5(below as f32 / total as f32), total);
        }
    }
    // Calibrated 1–20 distribution fallback when no scouting cohort is loaded.
    (bench_pct(player_val, 7.0, 16.5, false), 0)
}

fn match_stats_slices(
    p: &Player,
    group: PosGroup,
    lang: Lang,
) -> Option<Vec<MoneyballSlice>> {
    let st = p.stats.as_ref()?;
    let mut out: Vec<MoneyballSlice> = Vec::new();
    let mut push = |label: &str, val: Option<f32>, low: f32, high: f32, fmt: &str, inv: bool| {
        if let Some(v) = val {
            let raw_display = match fmt {
                "pct" => format!("{v:.0}%"),
                "signed" => format!("{v:+.2}"),
                _ => format!("{v:.2}"),
            };
            out.push(MoneyballSlice {
                label: label.to_string(),
                raw_display,
                percentile: bench_pct(v, low, high, inv),
            });
        }
    };

    match group {
        PosGroup::Gk => {
            push("xGP/90", st.xgp_90, -0.25, 0.25, "signed", false);
            push(l(lang, "Defesas %", "Save %"), st.save_pct, 62.0, 82.0, "pct", false);
            push(l(lang, "Sofridos/90", "Conceded/90"), st.conceded_90, 0.55, 1.85, "num", true);
            push(l(lang, "Passes %", "Pass %"), st.pass_pct, 60.0, 90.0, "pct", false);
            push(l(lang, "Nota méd.", "Av. rating"), st.av_rat, 6.50, 7.35, "num", false);
        }
        PosGroup::Dc => {
            push(l(lang, "Aéreo %", "Header win %"), st.hdr_pct, 48.0, 80.0, "pct", false);
            push(l(lang, "Interceções/90", "Interceptions/90"), st.interceptions_90, 1.2, 4.5, "num", false);
            push(l(lang, "Posse ganha/90", "Poss. won/90"), st.poss_won_90, 5.0, 13.0, "num", false);
            push(l(lang, "Passes prog./90", "Prog. passes/90"), st.prog_passes_90, 1.0, 6.5, "num", false);
            push(l(lang, "Cortes/90", "Clearances/90"), st.clearances_90, 0.8, 3.5, "num", false);
        }
        PosGroup::DLr | PosGroup::WbLr => {
            let tck_int = match (st.tackles_90, st.interceptions_90) {
                (Some(t), Some(i)) => Some(t + i),
                (Some(t), None) => Some(t),
                (None, Some(i)) => Some(i),
                (None, None) => None,
            };
            push(l(lang, "Des.+Int./90", "Tck+Int/90"), tck_int, 2.2, 7.5, "num", false);
            push(l(lang, "Passes prog./90", "Prog. passes/90"), st.prog_passes_90, 2.0, 7.5, "num", false);
            push(l(lang, "Cruzamentos/90", "Crosses/90"), st.crosses_90, 0.2, 2.4, "num", false);
            push(l(lang, "Passes-chave/90", "Key passes/90"), st.key_passes_90, 0.4, 2.5, "num", false);
            push(l(lang, "Pressões/90", "Pressures/90"), st.pressures_90, 6.0, 18.0, "num", false);
        }
        PosGroup::Dm | PosGroup::Mc => {
            let tck_int = match (st.tackles_90, st.interceptions_90) {
                (Some(t), Some(i)) => Some(t + i),
                (Some(t), None) => Some(t),
                (None, Some(i)) => Some(i),
                (None, None) => None,
            };
            push(l(lang, "Passes %", "Pass %"), st.pass_pct, 76.0, 93.0, "pct", false);
            push(l(lang, "Passes prog./90", "Prog. passes/90"), st.prog_passes_90, 2.5, 9.0, "num", false);
            push(l(lang, "Des.+Int./90", "Tck+Int/90"), tck_int, 2.0, 6.5, "num", false);
            push(l(lang, "Passes-chave/90", "Key passes/90"), st.key_passes_90, 0.5, 3.0, "num", false);
            push(l(lang, "Posse perdida/90", "Poss. lost/90"), st.poss_lost_90, 5.0, 16.0, "num", true);
        }
        PosGroup::Amc | PosGroup::AmLr | PosGroup::MLr => {
            push("NP-xG/90", st.np_xg_90, 0.08, 0.55, "num", false);
            push(l(lang, "xA / PC/90", "xA / KP/90"), st.xa_90.or(st.key_passes_90), 0.12, 0.48, "num", false);
            push(l(lang, "Dribles/90", "Dribbles/90"), st.dribbles_90, 0.8, 5.0, "num", false);
            push(l(lang, "Passes prog./90", "Prog. passes/90"), st.prog_passes_90, 1.5, 7.0, "num", false);
            push(l(lang, "Pressões/90", "Pressures/90"), st.pressures_90, 6.0, 20.0, "num", false);
        }
        PosGroup::St => {
            push(l(lang, "Golos / xG/90", "NP-xG / G/90"), st.np_xg_90.or(st.goals_90), 0.20, 0.80, "num", false);
            push(l(lang, "Aéreo /90", "Headers/90"), st.headers_90, 0.5, 6.0, "num", false);
            push(l(lang, "Aéreo %", "Header win %"), st.hdr_pct, 30.0, 70.0, "pct", false);
            push(l(lang, "Passes-chave/90", "Key passes/90"), st.key_passes_90, 0.4, 2.2, "num", false);
            push(l(lang, "Dribles/90", "Dribbles/90"), st.dribbles_90, 0.5, 3.8, "num", false);
            push(l(lang, "Pressões/90", "Pressures/90"), st.pressures_90, 5.0, 18.0, "num", false);
        }
    }
    (out.len() >= 3).then_some(out)
}

fn attribute_composites(group: PosGroup, lang: Lang) -> Vec<(&'static str, &'static [Attr])> {
    match group {
        PosGroup::Gk => vec![
            (l(lang, "Entre postes", "Shot stopping"), &[Attr::Ref, Attr::Ovo, Attr::Han]),
            (l(lang, "Área aérea", "Aerial command"), &[Attr::Aer, Attr::Cmd, Attr::Com]),
            (l(lang, "Distribuição", "Distribution"), &[Attr::Kic, Attr::Thr, Attr::Pas, Attr::Fir]),
            (l(lang, "Líbero", "Sweeping"), &[Attr::Tro, Attr::Agi, Attr::Ant, Attr::Acc]),
            (l(lang, "Mental", "Mental"), &[Attr::Cnt, Attr::Pos, Attr::Dec, Attr::Cmp]),
        ],
        PosGroup::Dc => vec![
            (l(lang, "Aéreo", "Aerial"), &[Attr::Jum, Attr::Hea, Attr::Str, Attr::Bra]),
            (l(lang, "Duelo defensivo", "Defending"), &[Attr::Tck, Attr::Mar, Attr::Pos, Attr::Ant]),
            (l(lang, "Recuperação", "Recovery speed"), &[Attr::Pac, Attr::Acc, Attr::Agi]),
            (l(lang, "Construção", "Progression"), &[Attr::Pas, Attr::Cmp, Attr::Fir, Attr::Vis]),
            (l(lang, "Consistência", "Focus"), &[Attr::Cnt, Attr::Dec, Attr::Tea, Attr::Wor]),
        ],
        PosGroup::DLr | PosGroup::WbLr => vec![
            (l(lang, "Motor", "Engine"), &[Attr::Pac, Attr::Acc, Attr::Sta, Attr::Wor]),
            (l(lang, "Defesa 1x1", "1v1 defending"), &[Attr::Tck, Attr::Mar, Attr::Pos, Attr::Ant]),
            (l(lang, "Cruzamento", "Delivery"), &[Attr::Cro, Attr::Tec, Attr::Pas]),
            (l(lang, "Progressão", "Carrying"), &[Attr::Dri, Attr::Otb, Attr::Fir, Attr::Agi]),
            (l(lang, "Aéreo", "Aerial"), &[Attr::Jum, Attr::Hea, Attr::Str]),
        ],
        PosGroup::Dm | PosGroup::Mc => vec![
            (l(lang, "Progressão", "Progression"), &[Attr::Pas, Attr::Vis, Attr::Tec, Attr::Cmp]),
            (l(lang, "Destruição", "Ball winning"), &[Attr::Tck, Attr::Pos, Attr::Ant, Attr::Agg]),
            (l(lang, "Motor", "Engine"), &[Attr::Sta, Attr::Wor, Attr::Acc, Attr::Pac]),
            (l(lang, "Resistência pressão", "Press resist."), &[Attr::Fir, Attr::Dri, Attr::Bal, Attr::Dec]),
            (l(lang, "Chegada", "Box threat"), &[Attr::Otb, Attr::Lon, Attr::Fin]),
        ],
        PosGroup::Amc | PosGroup::AmLr | PosGroup::MLr => vec![
            (l(lang, "Ameaça golo", "Goal threat"), &[Attr::Fin, Attr::Otb, Attr::Cmp, Attr::Ant]),
            (l(lang, "Criação", "Creation"), &[Attr::Vis, Attr::Pas, Attr::Fla, Attr::Tec]),
            (l(lang, "Drible 1x1", "1v1 isolation"), &[Attr::Dri, Attr::Agi, Attr::Acc, Attr::Pac]),
            (l(lang, "Trabalho", "Pressing"), &[Attr::Wor, Attr::Sta, Attr::Tea, Attr::Agg]),
            (l(lang, "Aéreo", "Aerial"), &[Attr::Jum, Attr::Hea, Attr::Str]),
        ],
        PosGroup::St => vec![
            (l(lang, "Finalização", "Finishing"), &[Attr::Fin, Attr::Cmp, Attr::Otb, Attr::Ant]),
            (l(lang, "Profundidade", "Channel speed"), &[Attr::Pac, Attr::Acc, Attr::Agi]),
            (l(lang, "Aéreo", "Aerial"), &[Attr::Jum, Attr::Hea, Attr::Str, Attr::Bra]),
            (l(lang, "Ligação", "Link-up"), &[Attr::Fir, Attr::Pas, Attr::Tec, Attr::Vis]),
            (l(lang, "Pressão", "Pressing"), &[Attr::Wor, Attr::Sta, Attr::Agg, Attr::Tea]),
        ],
    }
}

fn pick_badges(p: &Player, group: PosGroup, slices: &[MoneyballSlice], lang: Lang) -> Vec<ArchetypeBadge> {
    let mut badges = Vec::new();
    let pct_of = |idx: usize| slices.get(idx).map_or(0, |s| s.percentile);
    let mut add = |id: &'static str, pt: &str, en: &str, desc_pt: &str, desc_en: &str| {
        badges.push(ArchetypeBadge {
            id,
            label: l(lang, pt, en).to_string(),
            desc: l(lang, desc_pt, desc_en).to_string(),
        });
    };

    match group {
        PosGroup::Gk => {
            if pct_of(0) >= 75 && pct_of(3) >= 70 {
                add("sweeper_wall", "Muro Líbero", "Sweeper Wall",
                    "Combina defesa de baliza com ação fora da área.",
                    "Combines shot stopping with active sweeping.");
            }
        }
        PosGroup::Dc => {
            if pct_of(0) >= 75 && pct_of(1) >= 70 {
                add("aerial_dominator", "Dominador Aéreo", "Aerial Dominator",
                    "Forte nos duelos aéreos e na leitura defensiva.",
                    "Dominant in aerial duels and defensive reads.");
            }
            if pct_of(3) >= 75 && (pct_of(1) >= 65 || pct_of(2) >= 70) {
                add("ball_playing_cb", "Central Construtor", "Ball-Playing Stopper",
                    "Progride com bola mantendo segurança defensiva.",
                    "Progresses the ball while staying defensively solid.");
            }
        }
        PosGroup::Dm | PosGroup::Mc => {
            if pct_of(0) >= 75 && pct_of(3) >= 70 {
                add("quarterback", "Maestro Recuado", "Quarterback",
                    "Elevado volume criativo e progressivo entre linhas.",
                    "High progressive passing and creative volume.");
            }
            if pct_of(1) >= 75 && pct_of(2) >= 70 {
                add("destroyer", "Destruidor", "Destroyer",
                    "Recupera posse e cobre terreno com alta intensidade.",
                    "Wins possession back and covers ground relentlessly.");
            }
        }
        PosGroup::DLr | PosGroup::WbLr => {
            if pct_of(0) >= 75 && pct_of(2) >= 70 {
                add("two_way_fb", "Lateral Completo", "Two-Way Runner",
                    "Combina motor físico com produção de cruzamentos.",
                    "Combines high running capacity with final-third delivery.");
            }
        }
        PosGroup::Amc | PosGroup::AmLr | PosGroup::MLr => {
            if pct_of(2) >= 75 && (pct_of(0) >= 70 || pct_of(1) >= 70) {
                add("isolator", "Desequilibrador 1x1", "1v1 Isolator",
                    "Quebra blocos em drible e gera perigo direto.",
                    "Breaks blocks via dribbling and produces direct threat.");
            }
            if pct_of(3) >= 75 && pct_of(1) >= 70 {
                add("pressing_creator", "Criador de Pressão", "Pressing Creator",
                    "Pressiona alto e cria ocasiões rapidamente.",
                    "Presses intensely and creates chances quickly.");
            }
        }
        PosGroup::St => {
            if pct_of(0) >= 75 && pct_of(4) >= 70 {
                add("pressing_forward", "Avançado de Pressão", "Pressing Forward",
                    "Ameaça constante na área com trabalho intenso sem bola.",
                    "Constant box threat backed by relentless pressing.");
            }
            if pct_of(2) >= 75 && (pct_of(0) >= 65 || p.height_cm().is_some_and(|h| h >= 188.0)) {
                add("aerial_target", "Dominador Aéreo", "Aerial Dominator",
                    "Referência aérea forte para cruzamentos e bola direta.",
                    "Strong aerial reference for crosses and direct play.");
            }
        }
    }
    badges
}

/// Build a Mustermann-style percentile profile and archetype badges for `p`.
pub fn moneyball_profile(p: &Player, cohort: Option<&ScoutDb>, lang: Lang) -> MoneyballProfile {
    let primary_group = primary_pos_group(p);
    let mins = p.stats.as_ref().and_then(|s| s.mins);
    let low_sample = mins.is_some_and(|m| m < MIN_SAMPLE_MINS);

    if let Some(slices) = match_stats_slices(p, primary_group, lang) {
        let badges = pick_badges(p, primary_group, &slices, lang);
        return MoneyballProfile {
            primary_group,
            slices,
            badges,
            is_match_stats: true,
            mins,
            low_sample,
            cohort_size: 0,
        };
    }

    let mut cohort_size = 0_usize;
    let slices: Vec<MoneyballSlice> = attribute_composites(primary_group, lang)
        .into_iter()
        .map(|(label, keys)| {
            let val = mean_attrs(p, keys).unwrap_or(10.0);
            let (pct, sz) = attr_percentile(val, primary_group, keys, cohort);
            if sz > cohort_size {
                cohort_size = sz;
            }
            MoneyballSlice {
                label: label.to_string(),
                raw_display: format!("{val:.1}"),
                percentile: pct,
            }
        })
        .collect();
    let badges = pick_badges(p, primary_group, &slices, lang);

    MoneyballProfile {
        primary_group,
        slices,
        badges,
        is_match_stats: false,
        mins,
        low_sample: false,
        cohort_size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::PlayerMatchStats;
    use std::collections::BTreeMap;

    #[test]
    fn match_stats_drive_percentiles_badges_and_low_sample_guardrail() {
        let p = Player {
            id: "cm1".into(),
            name: "Maestro".into(),
            pos: vec!["MC".into()],
            stats: Some(PlayerMatchStats {
                mins: Some(540.0), // below 700 min floor
                pass_pct: Some(92.0),
                prog_passes_90: Some(8.5),
                tackles_90: Some(2.0),
                interceptions_90: Some(1.5),
                key_passes_90: Some(2.8),
                poss_lost_90: Some(8.0),
                ..PlayerMatchStats::default()
            }),
            ..Player::default()
        };
        let prof = moneyball_profile(&p, None, Lang::En);
        assert!(prof.is_match_stats);
        assert!(prof.low_sample);
        assert!(prof.slices.iter().all(|s| s.percentile % 5 == 0 && (5..=95).contains(&s.percentile)));
        assert!(prof.badges.iter().any(|b| b.id == "quarterback"));
    }

    #[test]
    fn attribute_fallback_builds_five_percent_step_slices() {
        let mut a = BTreeMap::new();
        for attr in Attr::ALL {
            a.insert(attr, 16.0);
        }
        let p = Player {
            id: "cb1".into(),
            name: "Stopper".into(),
            pos: vec!["DC".into()],
            a,
            ..Player::default()
        };
        let prof = moneyball_profile(&p, None, Lang::En);
        assert!(!prof.is_match_stats);
        assert!(!prof.low_sample);
        assert_eq!(prof.slices.len(), 5);
        assert!(prof.badges.iter().any(|b| b.id == "aerial_dominator"));
    }
}
