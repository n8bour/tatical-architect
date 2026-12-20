//! Scouting › "Signings package": a modal that picks, within a transfer budget (and an optional
//! weekly wage budget), the signings that raise the user's XI the most for the current tactic.
//! Candidates are the players passing the current Scouting filters; the maths is
//! `ta_core::planning::build_signings`.

use crate::views::scout_filters::parse_money;
use crate::views::scouting::build_scout_ctx;
use crate::widgets::common::{fmt_money, head_font, modal_overlay, select_menu_on};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ta_core::planning::{build_signings, scout_filter, SigningsPackage, SigningsRequest, SLOT_CAP};
use ta_core::types::{ClubBudget, Lang, ScoutDb, ScoutFilter, ScoutSort};

const MAX_SIGNINGS: usize = 5;
const DEFAULT_MAX: usize = 3;

/// Modal state; closing it drops the inputs and the result.
pub struct SigningsModal {
    pub(crate) transfer: Entity<InputState>,
    wage: Entity<InputState>,
    max: usize,
    err: Option<String>,
    /// Result of the last Build; cleared whenever an input changes.
    built: Option<Built>,
    /// What the save said about the club's budgets, for the "from the save" note.
    budget: Option<ClubBudget>,
    _subs: Vec<Subscription>,
}

struct Built {
    package: SigningsPackage,
    /// Players that passed the current filters.
    candidates: usize,
}

/// Why no package can be built yet.
enum Blocked {
    NoTactic,
    NoSquad,
}

fn blocked(app: &ArchitectApp) -> Option<Blocked> {
    if app.state.tactic.slots.is_empty() {
        Some(Blocked::NoTactic)
    } else if app.state.squad.is_empty() {
        Some(Blocked::NoSquad)
    } else {
        None
    }
}

/// A money amount as the budget fields show it; `parse_money` reads it back exactly.
fn money_text(v: i64) -> String {
    if v >= 1_000_000 && v % 100_000 == 0 {
        format!("{}M", v as f64 / 1e6)
    } else if v >= 1_000 && v % 1_000 == 0 {
        format!("{}K", v / 1_000)
    } else {
        v.to_string()
    }
}

fn money_input(
    value: Option<i64>,
    hint: &str,
    window: &mut Window,
    cx: &mut Context<ArchitectApp>,
) -> Entity<InputState> {
    let text = value.map(money_text).unwrap_or_default();
    cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(hint.to_string())
            .default_value(text)
    })
}

/// Opens the modal with the budgets pre-filled from the save (empty when it has none).
pub fn open(app: &mut ArchitectApp, window: &mut Window, cx: &mut Context<ArchitectApp>) {
    let Some(db) = &app.state.scout_db else {
        return;
    };
    let lang = app.state.lang;
    let budget = db.club_budget.clone();
    let transfer = money_input(
        budget.as_ref().and_then(|b| b.transfer_remaining),
        lang.pick("ex. 25M", "e.g. 25M"),
        window,
        cx,
    );
    let wage = money_input(
        budget.as_ref().and_then(ClubBudget::wage_headroom),
        lang.pick("sem limite", "no limit"),
        window,
        cx,
    );
    let subs = [&transfer, &wage]
        .map(|input| {
            cx.subscribe(input, |this, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    if let Some(m) = &mut this.scout_ui.signings {
                        m.built = None;
                        m.err = None;
                    }
                    cx.notify();
                }
            })
        })
        .into();
    app.scout_ui.signings = Some(SigningsModal {
        transfer,
        wage,
        max: DEFAULT_MAX,
        err: None,
        built: None,
        budget,
        _subs: subs,
    });
    cx.notify();
}

fn parse_request(
    transfer: &str,
    wage: &str,
    max: usize,
    lang: Lang,
) -> Result<SigningsRequest, String> {
    let bad = |what: &str| {
        format!(
            "{what}: {}",
            lang.pick(
                "escreve um valor como 25M, 750K ou 1.200.000.",
                "enter an amount such as 25M, 750K or 1,200,000."
            )
        )
    };
    let budget = parse_money(transfer)
        .ok_or_else(|| bad(lang.pick("Orçamento de transferências", "Transfer budget")))?;
    let wage_budget = match wage.trim() {
        "" => None,
        w => Some(
            parse_money(w).ok_or_else(|| bad(lang.pick("Orçamento salarial", "Wage budget")))?,
        ),
    };
    Ok(SigningsRequest {
        budget,
        wage_budget,
        max,
    })
}

/// Builds the package for the typed budgets on the current filters. The filtered set is already
/// computed in tens of milliseconds, so this runs on the UI thread.
pub(crate) fn build(this: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let Some(m) = &this.scout_ui.signings else {
        return;
    };
    let lang = this.state.lang;
    let (transfer, wage) = (
        m.transfer.read(cx).value().to_string(),
        m.wage.read(cx).value().to_string(),
    );
    let outcome = parse_request(&transfer, &wage, m.max, lang).map(|req| compute(this, req));
    if let Some(m) = &mut this.scout_ui.signings {
        match outcome {
            Ok(built) => (m.built, m.err) = (built, None),
            Err(e) => (m.built, m.err) = (None, Some(e)),
        }
    }
    cx.notify();
}

fn compute(app: &ArchitectApp, req: SigningsRequest) -> Option<Built> {
    let db = app.state.scout_db.as_ref()?;
    let ctx = build_scout_ctx(app);
    let filter = ScoutFilter {
        sort: ScoutSort::Ca,
        ..app.scout_ui.filter.clone()
    };
    let matches: Vec<usize> = scout_filter(db, &filter, &ctx, app.state.lang)
        .into_iter()
        .map(|m| m.index)
        .collect();
    let package = build_signings(db, &matches, &ctx, req);
    Some(Built {
        package,
        candidates: matches.len(),
    })
}

/// The built package and the input error of the open modal.
#[cfg(test)]
pub(crate) fn outcome(app: &ArchitectApp) -> (Option<&SigningsPackage>, Option<&str>) {
    let m = app.scout_ui.signings.as_ref().expect("signings modal open");
    (m.built.as_ref().map(|b| &b.package), m.err.as_deref())
}

fn close(this: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    this.scout_ui.signings = None;
    cx.notify();
}

#[derive(Clone, Copy)]
struct Col {
    fg: Hsla,
    mfg: Hsla,
    border: Hsla,
    muted: Hsla,
    warning: Hsla,
    success: Hsla,
}

fn colors(cx: &App) -> Col {
    let t = cx.theme();
    Col {
        fg: t.foreground,
        mfg: t.muted_foreground,
        border: t.border,
        muted: t.muted,
        warning: t.warning,
        success: t.success,
    }
}

fn note(text: impl Into<SharedString>, color: Hsla) -> Div {
    div().text_xs().text_color(color).child(text.into())
}

fn field(label: &str, input: &Entity<InputState>, c: Col) -> Div {
    div()
        .v_flex()
        .gap_1()
        .w(px(170.0))
        .child(note(label.to_string(), c.mfg))
        .child(Input::new(input))
}

fn money_or_zero(v: i64) -> String {
    if v <= 0 {
        "€0".into()
    } else {
        fmt_money(Some(v as f64))
    }
}

fn weekly(v: i64, lang: Lang) -> String {
    format!("{}{}", money_or_zero(v), lang.pick("/sem.", "/wk"))
}

/// Where the pre-filled budgets came from and what to doubt about them.
fn source_note(budget: Option<&ClubBudget>, lang: Lang) -> String {
    let Some(b) = budget else {
        return lang
            .pick(
                "O save não traz o orçamento do teu clube: escreve os valores.",
                "The save has no budget for your club: type your own figures.",
            )
            .to_string();
    };
    let wage = match (b.wage_budget, b.wage_payroll) {
        (Some(budget), Some(payroll)) => format!(
            " {} {} − {} {}.",
            lang.pick(
                "Margem salarial = orçamento semanal",
                "Wage room = weekly budget"
            ),
            money_or_zero(budget),
            lang.pick("folha salarial", "payroll"),
            money_or_zero(payroll),
        ),
        _ => String::new(),
    };
    format!(
        "{} {} ({}). {}{}",
        lang.pick(
            "Preenchido a partir do save, mês",
            "Pre-filled from the save, month"
        ),
        b.month,
        lang.pick(
            "não confirmado: o fmsave não confirma qual é o teu clube",
            "unconfirmed: fmsave does not confirm which club is yours"
        ),
        lang.pick(
            "Valores como guardados; o jogo pode mostrá-los noutra moeda.",
            "Amounts as stored; the game can show them in another currency."
        ),
        wage,
    )
}

fn result_row(
    i: usize,
    s: &ta_core::planning::Signing,
    name: &str,
    id: &str,
    lang: Lang,
    c: Col,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let id = id.to_string();
    let cost = if s.cost == 0 {
        lang.pick("Livre", "Free").to_string()
    } else {
        fmt_money(Some(s.cost as f64))
    };
    div()
        .h_flex()
        .items_center()
        .gap_2()
        .py_1()
        .border_b_1()
        .border_color(c.border)
        .child(
            div()
                .w(px(54.0))
                .text_xs()
                .font_semibold()
                .text_color(c.mfg)
                .child(s.slot.clone()),
        )
        .child(
            div()
                .id(("sig-name", i))
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .text_color(c.fg)
                .cursor_pointer()
                .hover(|d| d.underline())
                .child(name.to_string())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.scout_ui.open_player_id = Some(id.clone());
                    cx.notify();
                })),
        )
        .child(
            div()
                .w(px(48.0))
                .text_sm()
                .font_semibold()
                .text_color(c.success)
                .child(format!("+{}", s.gain)),
        )
        .child(
            div()
                .v_flex()
                .w(px(96.0))
                .child(div().text_sm().text_color(c.fg).child(cost))
                .when(s.clause, |d| {
                    d.child(note(lang.pick("cláusula", "release clause"), c.mfg))
                }),
        )
        .child(
            div()
                .w(px(88.0))
                .text_xs()
                .text_color(c.mfg)
                .child(s.wage.map_or("—".to_string(), |w| weekly(w, lang))),
        )
}

fn msg(text: &str, color: Hsla) -> Div {
    div().py_3().child(note(text.to_string(), color))
}

fn blocked_msg(why: Blocked, lang: Lang, c: Col) -> Div {
    let text = match why {
        Blocked::NoTactic => lang.pick(
            "Sem tática: gera uma (A minha equipa › Gerador) ou importa uma (Tática › Importar) primeiro.",
            "No tactic: generate one (My Team › Generator) or import one (Tactic › Import) first.",
        ),
        Blocked::NoSquad => lang.pick(
            "Sem plantel: lê o plantel do teu clube primeiro (A minha equipa › Plantel).",
            "No squad: load your club's squad first (My Team › Squad).",
        ),
    };
    msg(text, c.warning)
}

fn results(app: &ArchitectApp, m: &SigningsModal, c: Col, cx: &mut Context<ArchitectApp>) -> Div {
    let lang = app.state.lang;
    if let Some(why) = blocked(app) {
        return blocked_msg(why, lang, c);
    }
    let (Some(b), Some(db)) = (&m.built, &app.state.scout_db) else {
        return msg(
            lang.pick(
                "Define os orçamentos e prime Calcular.",
                "Set the budgets and press Build.",
            ),
            c.mfg,
        );
    };
    let p = &b.package;
    if b.candidates == 0 {
        return msg(
            lang.pick(
                "Nenhum jogador passa os filtros atuais da Prospeção.",
                "No player passes the current Scouting filters.",
            ),
            c.warning,
        );
    }
    let col = if p.signings.is_empty() {
        div().child(msg(
            lang.pick(
                "Nada cabe: nenhum candidato melhora o onze dentro destes orçamentos. Aumenta-os ou alarga os filtros.",
                "Nothing fits: no candidate improves the XI within these budgets. Raise them or loosen the filters.",
            ),
            c.warning,
        ))
    } else {
        package_rows(p, db, lang, c, cx)
    };
    col.child(candidates_notes(b, lang, c))
}

/// The signings, their totals and how the gain is computed.
fn package_rows(
    p: &SigningsPackage,
    db: &ScoutDb,
    lang: Lang,
    c: Col,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let mut col = div().v_flex().gap_1();
    for (i, s) in p.signings.iter().enumerate() {
        let pl = &db.players[s.index];
        col = col.child(result_row(i, s, &pl.name, &pl.id, lang, c, cx));
    }
    col.child(totals_row(p, lang, c)).child(note(
        lang.pick(
            "Ganho = nota do jogador na posição menos a do titular atual (0–100), somada: estimativa pelos atributos e papéis, não uma garantia. Clica num nome para ver o perfil.",
            "Gain = the player's slot score minus the current starter's (0–100), summed: an estimate from attributes and roles, not a guarantee. Click a name to open the profile.",
        ),
        c.mfg,
    ))
}

fn totals_row(p: &SigningsPackage, lang: Lang, c: Col) -> Div {
    let cost = if p.total_cost() == 0 {
        lang.pick("Livre", "Free").to_string()
    } else {
        fmt_money(Some(p.total_cost() as f64))
    };
    div()
        .h_flex()
        .gap_2()
        .pt_1()
        .child(
            div()
                .w(px(54.0))
                .text_xs()
                .font_semibold()
                .text_color(c.fg)
                .child("Σ"),
        )
        .child(div().flex_1().text_xs().text_color(c.mfg).child(match (lang, p.signings.len()) {
            (Lang::Pt, 1) => "1 contratação".to_string(),
            (Lang::Pt, n) => format!("{n} contratações"),
            (Lang::En, 1) => "1 signing".to_string(),
            (Lang::En, n) => format!("{n} signings"),
        }))
        .child(
            div()
                .w(px(48.0))
                .text_sm()
                .font_semibold()
                .text_color(c.success)
                .child(format!("+{}", p.total_gain())),
        )
        .child(
            div()
                .w(px(96.0))
                .text_sm()
                .font_semibold()
                .text_color(c.fg)
                .child(cost),
        )
        .child(
            div()
                .w(px(88.0))
                .text_xs()
                .text_color(c.mfg)
                .child({
                    let known = p.signings.iter().filter(|s| s.wage.is_some()).count();
                    if known == 0 {
                        "—".to_string()
                    } else if known < p.signings.len() {
                        format!("{}+", weekly(p.total_wage(), lang))
                    } else {
                        weekly(p.total_wage(), lang)
                    }
                }),
        )
}

/// How many candidates were searched or skipped, and whether the search was capped.
fn candidates_notes(b: &Built, lang: Lang, c: Col) -> Div {
    let p = &b.package;
    let cand_str = match (lang, b.candidates) {
        (Lang::Pt, 1) => "1 candidato passa os filtros atuais.".to_string(),
        (Lang::Pt, n) => format!("{n} candidatos passam os filtros atuais."),
        (Lang::En, 1) => "1 candidate passes the current filters.".to_string(),
        (Lang::En, n) => format!("{n} candidates pass the current filters."),
    };
    div()
        .v_flex()
        .gap_1()
        .child(note(
            format!(
                "{cand_str}{}",
                if p.skipped > 0 {
                    format!(
                        " {} {}",
                        p.skipped,
                        lang.pick(
                            "ignorados por preço (ou salário, com orçamento salarial) desconhecido.",
                            "skipped: unknown price (or wage, with a wage budget).",
                        )
                    )
                } else {
                    String::new()
                }
            ),
            c.mfg,
        ))
        .when(p.capped, |d| {
            d.child(note(
                format!(
                    "{} {SLOT_CAP} {}",
                    lang.pick("Pesquisa limitada aos", "Search limited to the"),
                    lang.pick(
                        "melhores candidatos por posição: o resultado pode não ser o ótimo.",
                        "best candidates per slot: the result may fall short of the optimum.",
                    )
                ),
                c.warning,
            ))
        })
}

pub fn render(
    app: &ArchitectApp,
    viewport: Size<Pixels>,
    cx: &mut Context<ArchitectApp>,
) -> Option<Deferred> {
    let m = app.scout_ui.signings.as_ref()?;
    let lang = app.state.lang;
    let c = colors(cx);
    let body = div()
        .v_flex()
        .gap_3()
        .p_4()
        .child(note(
            lang.pick(
                "Os filtros atuais da Prospeção aplicam-se (predefinições incluídas); os teus jogadores ficam de fora. Cada contratação ocupa uma posição diferente do onze da tática atual; o custo é o menor entre o valor e a cláusula que se aplica ao teu clube (livres custam 0).",
                "The current Scouting filters apply (presets included) and your own players are left out. Each signing fills a different slot of the current tactic's XI; the cost is the lower of his value and the release clause that applies to your club (free agents cost 0).",
            ),
            c.mfg,
        ))
        .child(controls(app, m, c, cx))
        .child(note(source_note(m.budget.as_ref(), lang), c.mfg))
        .when_some(m.err.clone(), |d, e| d.child(note(e, c.warning)))
        .child(div().v_flex().rounded(px(4.0)).bg(c.muted).px_3().py_2().child(results(app, m, c, cx)));
    Some(modal_overlay(
        "signings-modal",
        viewport,
        760.0,
        header(lang, c, cx),
        body,
        cx.listener(|this, _, _, cx| close(this, cx)),
        cx,
    ))
}

/// Budget fields, the max-signings dropdown and the Build button.
fn controls(app: &ArchitectApp, m: &SigningsModal, c: Col, cx: &mut Context<ArchitectApp>) -> Div {
    let lang = app.state.lang;
    let items: Vec<(SharedString, bool)> = (1..=MAX_SIGNINGS)
        .map(|n| (SharedString::from(n.to_string()), n == m.max))
        .collect();
    let max_button = Button::new("sig-max").outline().small().label(format!(
        "{}: {}",
        lang.pick("Máx. contratações", "Max signings"),
        m.max
    ));
    div()
        .h_flex()
        .flex_wrap()
        .items_end()
        .gap_3()
        .child(field(
            lang.pick("Orçamento de transferências", "Transfer budget"),
            &m.transfer,
            c,
        ))
        .child(field(
            lang.pick("Salários semanais (opcional)", "Weekly wages (optional)"),
            &m.wage,
            c,
        ))
        .child(select_menu_on(
            max_button,
            items,
            &cx.entity(),
            |ix, this, cx| {
                if let Some(m) = &mut this.scout_ui.signings {
                    m.max = ix + 1;
                    m.built = None;
                    m.err = None;
                }
                cx.notify();
            },
        ))
        .child(
            Button::new("sig-build")
                .primary()
                .small()
                .disabled(blocked(app).is_some())
                .label(lang.pick("Calcular", "Build"))
                .on_click(cx.listener(|this, _, _, cx| build(this, cx))),
        )
}

fn header(lang: Lang, c: Col, cx: &mut Context<ArchitectApp>) -> Div {
    div()
        .h_flex()
        .justify_between()
        .items_center()
        .px_4()
        .py_2()
        .child(
            div()
                .font_family(head_font())
                .text_size(px(18.0))
                .font_semibold()
                .text_color(c.fg)
                .child(lang.pick("Pacote de contratações", "Signings package")),
        )
        .child(
            Button::new("sig-close")
                .ghost()
                .xsmall()
                .label("✕")
                .on_click(cx.listener(|this, _, _, cx| close(this, cx))),
        )
}

#[cfg(test)]
mod tests {
    use super::money_text;
    use crate::views::scout_filters::parse_money;

    #[test]
    fn budget_text_reads_back_exactly() {
        for v in [
            0, 750, 839_262, 12_000, 25_000_000, 12_500_000, 1_234_000, 1_200_001,
        ] {
            assert_eq!(parse_money(&money_text(v)), Some(v), "{v}");
        }
    }
}
