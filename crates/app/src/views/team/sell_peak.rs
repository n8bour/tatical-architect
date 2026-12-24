//! "Sell at peak" in My team › Squad: the estimated sell signal of every squad player, its
//! badge cell (reasons as tooltip) and the "Sell candidates" filter chip.

use crate::widgets::common::{badge_pill, BadgeTone, ToggleStyle};
use crate::ArchitectApp;
use gpui_kit::component::button::Button;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::Sizable;
use gpui_kit::*;
use std::collections::HashMap;
use ta_core::data::l;
use ta_core::planning::{sell_signal, PeakKind, SellLevel, SellReason, SellSignal};
use ta_core::types::{Lang, Player};

/// Width of the Sell column (header and rows): the badge only.
pub(super) const SELL_COL_W: f32 = 74.0;

/// Sell signals of the squad, computed once per render.
pub(super) struct Signals<'a> {
    by_player: HashMap<&'a str, SellSignal>,
    /// The game date comes from a guessed scouting date, so months left are approximate.
    date_guess: bool,
}

impl<'a> Signals<'a> {
    /// Game date and "Changes since" baseline come from Scouting: the squad itself carries
    /// neither. Without a loaded scouting DB the contract is not part of the signal.
    pub(super) fn new(app: &'a ArchitectApp) -> Self {
        let db = app.state.scout_db.as_ref();
        let date = db.and_then(|db| db.date.as_deref());
        let baseline = app.scout_ui.snaps.baseline.as_ref();
        let by_player = app
            .state
            .squad
            .iter()
            .filter_map(|p| Some((p.id.as_str(), sell_signal(p, date, baseline)?)))
            .collect();
        Self {
            by_player,
            date_guess: db.is_some_and(|db| db.date_guess),
        }
    }

    pub(super) fn get(&self, p: &Player) -> Option<&SellSignal> {
        self.by_player.get(p.id.as_str())
    }

    pub(super) fn level(&self, p: &Player) -> Option<SellLevel> {
        self.get(p).map(|s| s.level)
    }
}

fn level_label(level: SellLevel, lang: Lang) -> &'static str {
    match level {
        SellLevel::SellNow => l(lang, "Vender", "Sell now"),
        SellLevel::Watch => l(lang, "Observar", "Watch"),
    }
}

fn peak_note(kind: PeakKind, lang: Lang) -> &'static str {
    match kind {
        PeakKind::Goalkeeper => l(lang, "guarda-redes", "goalkeeper"),
        PeakKind::CentreBack => l(lang, "defesa central", "centre-back"),
        PeakKind::PaceWide => l(
            lang,
            "ala dependente de velocidade",
            "pace-reliant wide player",
        ),
        PeakKind::Other => l(lang, "restantes posições", "other positions"),
    }
}

fn money_delta(delta: i64, lang: Lang) -> String {
    if delta == 0 {
        return l(lang, "sem alteração", "unchanged").to_string();
    }
    let sign = if delta < 0 { "−" } else { "+" };
    let abs = delta.unsigned_abs();
    if abs >= 1_000_000 {
        format!("{sign}€{:.1}M", abs as f64 / 1_000_000.0)
    } else if abs >= 1_000 {
        format!("{sign}€{}K", (abs + 500) / 1_000)
    } else {
        format!("{sign}€{abs}")
    }
}

fn reason_text(reason: &SellReason, lang: Lang) -> String {
    match reason {
        SellReason::Age { age, peak, kind } => {
            let rel = match age.cmp(peak) {
                std::cmp::Ordering::Less => l(lang, "1 ano antes do auge", "1 year before peak"),
                std::cmp::Ordering::Equal => l(lang, "no auge", "at peak"),
                std::cmp::Ordering::Greater => l(lang, "depois do auge", "past peak"),
            };
            match lang {
                Lang::Pt => format!("{age} anos, {rel} ({peak}, {})", peak_note(*kind, lang)),
                Lang::En => format!("age {age}, {rel} ({peak}, {})", peak_note(*kind, lang)),
            }
        }
        SellReason::Gap(gap) => match lang {
            Lang::Pt => format!("PA − CA = {gap}: pouca margem de evolução"),
            Lang::En => format!("PA − CA = {gap}: little room to improve"),
        },
        SellReason::FeeHolds { months } => match (lang, *months) {
            (Lang::Pt, 1) => "1 mês de contrato: ainda há valor de transferência".into(),
            (Lang::Pt, m) => format!("{m} meses de contrato: ainda há valor de transferência"),
            (Lang::En, 1) => "1 month of contract left: a fee is still possible".into(),
            (Lang::En, m) => format!("{m} months of contract left: a fee is still possible"),
        },
        SellReason::FeeFalling { months } => match (lang, *months) {
            (Lang::Pt, m) if m <= 0 => {
                "contrato expirado / mensal: o valor de transferência está a cair".into()
            }
            (Lang::Pt, 1) => "1 mês de contrato: o valor de transferência está a cair".into(),
            (Lang::Pt, m) => format!("{m} meses de contrato: o valor de transferência está a cair"),
            (Lang::En, m) if m <= 0 => "contract expired / rolling: the fee is falling".into(),
            (Lang::En, 1) => "1 month of contract left: the fee is falling".into(),
            (Lang::En, m) => format!("{m} months of contract left: the fee is falling"),
        },
        SellReason::ValueTrend { delta, since } => match lang {
            Lang::Pt => format!("valor {} desde {since}", money_delta(*delta, lang)),
            Lang::En => format!("value {} since {since}", money_delta(*delta, lang)),
        },
        SellReason::Durability { nat, prof, shift } => {
            let sign = if *shift > 0 { "+" } else { "" };
            match (lang, prof) {
                (Lang::Pt, Some(pr)) => format!("durabilidade (Aptidão Natural {nat}, Prof. {pr}): auge {sign}{shift} ano"),
                (Lang::Pt, None) => format!("durabilidade (Aptidão Natural {nat}): auge {sign}{shift} ano"),
                (Lang::En, Some(pr)) => format!("durability (Natural Fitness {nat}, Prof. {pr}): peak {sign}{shift} yr"),
                (Lang::En, None) => format!("durability (Natural Fitness {nat}): peak {sign}{shift} yr"),
            }
        }
    }
}

fn tooltip_text(signal: &SellSignal, date_guess: bool, lang: Lang) -> String {
    let mut lines = vec![format!(
        "{} — {}",
        level_label(signal.level, lang),
        l(lang, "estimativa", "estimate")
    )];
    lines.extend(
        signal
            .reasons
            .iter()
            .map(|r| format!("• {}", reason_text(r, lang))),
    );
    let has_contract_reason = signal
        .reasons
        .iter()
        .any(|r| matches!(r, SellReason::FeeHolds { .. } | SellReason::FeeFalling { .. }));
    if date_guess && has_contract_reason {
        lines.push(
            l(
                lang,
                "Data do jogo estimada: os meses de contrato são aproximados.",
                "Game date is estimated: months of contract are approximate.",
            )
            .to_string(),
        );
    }
    lines.join("\n")
}

/// Badge cell of the Sell column; empty (just "—") when the player has no signal.
pub(super) fn sell_cell(
    signal: Option<&SellSignal>,
    signals: &Signals<'_>,
    row: usize,
    lang: Lang,
    cx: &App,
) -> Stateful<Div> {
    let cell = div()
        .id(("sq-sell", row))
        .w(px(SELL_COL_W))
        .flex_shrink_0()
        .text_xs();
    let Some(signal) = signal else {
        return cell.child("—");
    };
    let tone = match signal.level {
        SellLevel::SellNow => BadgeTone::Crit,
        SellLevel::Watch => BadgeTone::Warn,
    };
    let text: SharedString = tooltip_text(signal, signals.date_guess, lang).into();
    cell.child(div().child(badge_pill(level_label(signal.level, lang), tone, cx)))
        .tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
}

/// "Sell candidates" chip: keeps only players with a signal and switches to Ability mode so
/// the Sell column is visible.
pub(super) fn sell_chip(on: bool, lang: Lang, cx: &mut Context<ArchitectApp>) -> Button {
    Button::new("sq-sell-only")
        .xsmall()
        .toggle_style(on)
        .label(l(lang, "Candidatos a venda", "Sell candidates"))
        .on_click(cx.listener(|this, _, _, cx| {
            this.team_ui.sell_only = !this.team_ui.sell_only;
            if this.team_ui.sell_only {
                this.team_ui.squad_mode = super::SquadTableMode::Ability;
            }
            cx.notify();
        }))
}
