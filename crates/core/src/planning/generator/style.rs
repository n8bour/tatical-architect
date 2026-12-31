//! Out-of-possession plan overlays and localized generator plan summaries.

use crate::data::l;
use crate::engine::audit::{slow_cb_threshold, SHAPE_GAP_COUNTER_PRESS_MAX};
use crate::planning::instructions::GeneratedTis;
use crate::types::{Expectation, Lang, LeagueContext, Mentality, PlanStyle, SynergyReport, Tactic};

/// Apply the chosen out-of-possession plan on top of the squad-driven instructions.
/// Line and trigger press move in opposite directions; counter-press only when shapes stay close.
/// Never pushes the line higher than Standard when centre-backs sit below the league-calibrated pace floor.
pub(super) fn apply_style(
    g: &mut GeneratedTis,
    style: PlanStyle,
    exp: Expectation,
    gap: f64,
    cb_pace: Option<f32>,
    league: Option<&LeagueContext>,
    lang: Lang,
) {
    let trigger = g.ti.get("trigger").copied().unwrap_or(2);
    let cb_lim = slow_cb_threshold(league);
    let slow_cbs = cb_pace.filter(|&sp| sp < cb_lim);
    let slow_cb_why = |sp: f32| match (lang, league) {
        (Lang::Pt, Some(lg)) => format!(
            "Centrais ({sp:.1}) abaixo do ritmo dos avançados da liga ({:.1}): linha mantida em Normal para proteger as costas.",
            lg.league_fw_pace
        ),
        (Lang::En, Some(lg)) => format!(
            "Centre-backs ({sp:.1}) below league forwards' pace ({:.1}): defensive line held at Standard to protect space in behind.",
            lg.league_fw_pace
        ),
        (Lang::Pt, None) => format!("Centrais lentos ({sp:.1}): linha mantida em Normal para proteger as costas."),
        (Lang::En, None) => format!("Slow centre-backs ({sp:.1}): defensive line held at Standard to protect space in behind."),
    };
    let mut set = |k: &str, v: usize, why: &str| {
        g.ti.insert(k.to_string(), v);
        g.reasons.insert(k.to_string(), why.to_string());
    };
    match style {
        PlanStyle::Auto => {}
        PlanStyle::HighBlock => {
            set("loe", 2, l(lang, "Plano bloco alto: pressão alta para prender o adversário.", "High block plan: a high press pins the opponent back."));
            if let Some(sp) = slow_cbs {
                set("dline", 2, &slow_cb_why(sp));
            } else {
                set("dline", 3, l(lang, "Plano bloco alto: linha subida comprime o espaço.", "High block plan: a higher line compresses the space."));
            }
            if trigger > 2 {
                set("trigger", 2, l(lang, "Linha subida: pressão por gatilho equilibrada para não abrir as costas.", "Higher line: balanced trigger press so the space in behind stays shut."));
            }
            if gap <= SHAPE_GAP_COUNTER_PRESS_MAX {
                set("def_trans", 2, l(lang, "Plano bloco alto com formas próximas: counter-press.", "High block plan with close shapes: counter-press."));
            } else {
                set("def_trans", 1, l(lang, "Formas com e sem bola muito diferentes: counter-press chegaria tarde.", "In- and out-of-possession shapes differ a lot: a counter-press would arrive late."));
            }
        }
        PlanStyle::ShiftingBlock => {
            if let Some(sp) = slow_cbs {
                set("dline", 2, &slow_cb_why(sp));
            } else {
                set("dline", 3, l(lang, "Plano segurar a linha: linha subida mantém o bloco compacto.", "Hold-the-line plan: a higher line keeps the block compact."));
            }
            let (v, why) = if exp == Expectation::Low {
                (0, l(lang, "Plano segurar a linha: bloco baixo.", "Hold-the-line plan: low block."))
            } else {
                (1, l(lang, "Plano segurar a linha: bloco médio.", "Hold-the-line plan: mid block."))
            };
            set("loe", v, why);
            if trigger > 2 {
                set("trigger", 2, l(lang, "Plano segurar a linha: não sai do bloco para pressionar.", "Hold-the-line plan: the block does not break to press."));
            }
            set("def_trans", 0, l(lang, "Plano segurar a linha: reagrupa primeiro.", "Hold-the-line plan: regroup first."));
        }
        PlanStyle::ControlledPossession => {
            g.ment = Mentality::Cautious;
            g.ment_why = l(
                lang,
                "Posse controlada (Maddux): Cautious reduz risco com bola e estreita conexões, permitindo subir a linha e a pressão sem descompactar o bloco.",
                "Controlled possession (Maddux): Cautious cuts on-ball risk and tightens connections while letting you push lines and press higher in shape.",
            )
            .to_string();
            set("passing", 1, l(lang, "Posse controlada: passe curto entre apoios próximos.", "Controlled possession: shorter passing between close links."));
            set("tempo", 2, l(lang, "Posse controlada: ritmo equilibrado evita perdas desnecessárias.", "Controlled possession: balanced tempo avoids careless turnovers."));
            set("width", 2, l(lang, "Cautious já estreita o bloco: largura normal mantém linhas de passe limpas.", "Cautious already narrows the shape: standard width keeps passing lanes open."));
            set("att_trans", 0, l(lang, "Ao recuperar, reorganiza a posse com calma.", "After recovery, hold shape and secure possession."));
            set("buildup", 0, l(lang, "Sair a jogar pela pressão com apoios curtos.", "Play through the press with close build-up links."));
            set("goal_kicks", 0, l(lang, "Pontapés de baliza curtos para manter a bola.", "Short goal kicks to retain possession."));
            set("gk_speed", 0, l(lang, "Reposicionar a equipa com calma.", "Slow keeper pace to let the team set up."));
            set("long_shots", 0, l(lang, "Evita remates de longe de baixo valor.", "Discourage low-value long shots."));
            set("loe", 2, l(lang, "Cautious baixa a linha base: pressão alta para recuperar em bloco.", "Cautious drops the baseline: high press to win the ball back upfield."));
            if let Some(sp) = slow_cbs {
                set("dline", 2, &slow_cb_why(sp));
            } else {
                set("dline", 3, l(lang, "Linha subida compensa o Cautious e comprime o meio-campo.", "Higher line offsets Cautious and compresses midfield."));
            }
            set("trigger", 3, l(lang, "Em Cautious, Pressionar Mais equivale a pressão neutra e disciplinada.", "Under Cautious, More Often nets out to a disciplined, shape-holding press."));
            set("press_trap", 0, l(lang, "Canaliza o adversário para dentro onde os DMs recuperam.", "Trap opponents inside toward the DM recovery zone."));
            set("cross_eng", 2, l(lang, "Impede cruzamentos nas alas.", "Stop crosses out wide."));
            if gap <= SHAPE_GAP_COUNTER_PRESS_MAX {
                set("def_trans", 2, l(lang, "Formas próximas: counter-press imediato após a perda.", "Close shapes: counter-press straight after losing the ball."));
            } else {
                set("def_trans", 1, l(lang, "Formas IP/OOP distantes: transição equilibrada evita contra-pressão fora de forma.", "Wide IP/OOP shape gap: balanced transition avoids out-of-shape counter-pressing."));
            }
        }
    }
}

pub(in crate::planning) fn build_plan_summary(
    ip_form: &str,
    oop_form: &str,
    t: &Tactic,
    sr: &SynergyReport,
    style: PlanStyle,
    league: Option<&LeagueContext>,
    lang: Lang,
) -> String {
    let loe = t.ti.get("loe").copied().unwrap_or(1);
    let dline = t.ti.get("dline").copied().unwrap_or(2);
    let def_trans = t.ti.get("def_trans").copied().unwrap_or(1);
    let press_txt = match loe {
        2 => l(lang, "pressão alta", "high press"),
        1 => l(lang, "bloco médio", "mid block"),
        _ => l(lang, "bloco baixo", "low block"),
    };
    let line_txt = match dline {
        3 | 4 => l(lang, "linha subida", "higher line"),
        2 => l(lang, "linha normal", "standard line"),
        _ => l(lang, "linha baixa", "lower line"),
    };
    let trans_txt = match def_trans {
        2 => l(lang, "contra-pressão", "counter-press"),
        0 => l(lang, "reagrupamento", "regroup"),
        _ => l(lang, "transição equilibrada", "balanced transition"),
    };
    let plan_lbl = style.label(lang);
    let prefix = league
        .map(|lg| {
            format!(
                "[{} · #{}/{} {}, {:+.1} CA] ",
                lg.name,
                lg.strength_rank,
                lg.club_count,
                lg.strength.label(lang),
                lg.ca_delta()
            )
        })
        .unwrap_or_default();
    match lang {
        Lang::Pt => format!(
            "{prefix}{ip_form} → {oop_form} ({plan_lbl}): {} na área, {} criativo(s), {} na rest-defence; {press_txt}, {line_txt}, {trans_txt}.",
            sr.box_n, sr.creators, sr.rd_n
        ),
        Lang::En => format!(
            "{prefix}{ip_form} → {oop_form} ({plan_lbl}): {} box attacker(s), {} creator(s), {} in rest-defence; {press_txt}, {line_txt}, {trans_txt}.",
            sr.box_n, sr.creators, sr.rd_n
        ),
    }
}
