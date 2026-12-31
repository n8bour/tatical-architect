//! My Team › Sell: the open bids and what to answer, remembered sell-on clauses, and the sale
//! plan (who to sell, at what price, to whom and how).

use crate::views::scouting::{load_cached_db_once, my_club_uid, spawn_load_scout_db, ScoutLoad};
use crate::widgets::common::{
    badge_pill, empty_state_card, fmt_money, page_title, panel, panel_title, with_alpha, BadgeTone,
    ToggleStyle, RADIUS,
};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::rc::Rc;
use ta_core::data::l;
use ta_core::planning::{
    sale_plan, sell_on_state, Buyer, OfferReview, OfferVerdict, SaleAdvice, SaleEntry, SalePlan,
    SaleReason, SellOnState,
};
use ta_core::types::{Lang, ScoutDb};

const ADVICE_W: f32 = 120.0;
const MONEY_W: f32 = 84.0;
const END_W: f32 = 88.0;
const BUYER_W: f32 = 190.0;

fn money(v: i64) -> String {
    fmt_money(Some(v as f64))
}

/// The sale plan of the loaded save, worked out once until the save, squad or club changes.
fn current_plan(app: &mut ArchitectApp) -> Option<Rc<SalePlan>> {
    if app.scout_ui.sale.is_none() {
        let uid = my_club_uid(app)?;
        let db = app.state.scout_db.as_ref()?;
        let plan = sale_plan(db, &uid, app.scout_ui.snaps.baseline.as_ref());
        app.scout_ui.sale = Some(Rc::new(plan));
    }
    app.scout_ui.sale.clone()
}

pub fn render_team_sell(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) -> AnyElement {
    load_cached_db_once(app, cx);
    let lang = app.state.lang;
    let Some(plan) = current_plan(app) else {
        return empty_state(app, lang, cx);
    };
    let page = div()
        .v_flex()
        .w_full()
        .min_w_0()
        .gap_4()
        .child(header(app, lang, cx))
        .child(offers_panel(&plan.offers, lang, cx));
    let page = match sell_on_panel(app, &plan.club_uid, lang, cx) {
        Some(p) => page.child(p),
        None => page,
    };
    page.child(players_panel(app, &plan, lang, cx))
        .into_any_element()
}

fn load_button(app: &ArchitectApp, lang: Lang, cx: &mut Context<ArchitectApp>) -> Button {
    Button::new("sell-load")
        .primary()
        .small()
        .loading(app.scout_ui.loading)
        .label(l(lang, "Ler save", "Read save"))
        .on_click(cx.listener(|this, _, _, cx| spawn_load_scout_db(this, ScoutLoad::Manual, cx)))
}

fn empty_state(app: &ArchitectApp, lang: Lang, cx: &mut Context<ArchitectApp>) -> AnyElement {
    let body = if app.state.scout_db.is_some() {
        l(
            lang,
            "Não encontrei o teu clube neste save. Lê o plantel em Plantel, ou define o clube nas Definições.",
            "Your club was not found in this save. Read your squad in Squad, or set your club in Settings.",
        )
    } else {
        l(
            lang,
            "Lê o save para veres quem vender, por quanto e a que clubes.",
            "Read your save to see who to sell, for how much and to which clubs.",
        )
    };
    let button = load_button(app, lang, cx).into_any_element();
    empty_state_card(
        l(lang, "Vender jogadores", "Sell players"),
        body,
        Some(button),
        cx,
    )
    .into_any_element()
}

fn header(app: &ArchitectApp, lang: Lang, cx: &mut Context<ArchitectApp>) -> Div {
    let date = app
        .state
        .scout_db
        .as_ref()
        .and_then(|db| db.date.clone())
        .unwrap_or_default();
    let note = l(
        lang,
        "Preços e compradores são estimativas a partir do save, que não traz o interesse real nem a maioria dos orçamentos.",
        "Prices and buyers are estimates from your save, which has neither real interest nor most budgets.",
    );
    div()
        .h_flex()
        .justify_between()
        .gap_3()
        .child(
            div()
                .v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.0))
                .child(page_title(l(lang, "Vender jogadores", "Sell players"), cx))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{date} · {note}")),
                ),
        )
        .child(load_button(app, lang, cx))
}

fn muted(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

fn verdict_badge(v: OfferVerdict, lang: Lang, cx: &App) -> Div {
    match v {
        OfferVerdict::Agreed => badge_pill(l(lang, "Acordado", "Agreed"), BadgeTone::Info, cx),
        OfferVerdict::Accept => badge_pill(l(lang, "Aceitar", "Accept"), BadgeTone::Good, cx),
        OfferVerdict::Counter(v) => badge_pill(
            format!("{} {}", l(lang, "Pedir", "Ask for"), money(v)),
            BadgeTone::Warn,
            cx,
        ),
        OfferVerdict::Leverage => badge_pill(
            l(lang, "Usar para subir", "Use as leverage"),
            BadgeTone::Muted,
            cx,
        ),
    }
}

fn verdict_help(v: OfferVerdict, lang: Lang) -> &'static str {
    match v {
        OfferVerdict::Agreed => l(
            lang,
            "Valor acordado; está a negociar o contrato.",
            "Fee agreed; he is discussing his contract.",
        ),
        OfferVerdict::Accept => l(
            lang,
            "Perto do máximo estimado para este clube.",
            "Close to the estimated most this club would pay.",
        ),
        OfferVerdict::Counter(_) => l(
            lang,
            "O clube costuma voltar com cerca de mais 20% depois de cada recusa.",
            "Clubs usually come back about 20% higher after each rejection.",
        ),
        OfferVerdict::Leverage => l(
            lang,
            "Mantém-na aberta enquanto negoceias com os outros clubes.",
            "Keep it open while you negotiate with the other clubs.",
        ),
    }
}

fn offer_terms(o: &OfferReview, lang: Lang) -> String {
    let mut terms = vec![format!(
        "{} {}",
        money(o.offer.fee),
        l(lang, "já", "up front")
    )];
    if o.offer.instalments > 0 {
        terms.push(format!(
            "{} {}",
            money(o.offer.instalments),
            l(lang, "em prestações", "in instalments")
        ));
    }
    if o.offer.conditional > 0 {
        terms.push(format!(
            "{} {}",
            money(o.offer.conditional),
            l(lang, "por jogos", "on appearances")
        ));
    }
    if o.offer.sell_on > 0 {
        let worth = o
            .sell_on_worth
            .map(|v| format!(" (≈ {})", money(v)))
            .unwrap_or_default();
        terms.push(format!(
            "{}% {}{worth}",
            o.offer.sell_on,
            l(lang, "da próxima venda", "of the next sale")
        ));
    }
    terms.join(" · ")
}

fn offers_panel(offers: &[OfferReview], lang: Lang, cx: &App) -> Div {
    let border = cx.theme().border;
    let card = panel(cx).child(panel_title(
        l(lang, "Propostas recebidas", "Bids received"),
        cx,
    ));
    if offers.is_empty() {
        return card.child(muted(
            l(
                lang,
                "Sem propostas abertas neste save. Quando receberes uma, grava no FM e lê o save.",
                "No open bids in this save. When one arrives, save in FM and read the save.",
            ),
            cx,
        ));
    }
    card.children(offers.iter().enumerate().map(|(i, o)| {
        div()
            .h_flex()
            .gap_3()
            .py_1()
            .when(i > 0, |d| d.border_t_1().border_color(border))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .truncate()
                            .child(format!("{} → {}", o.player, o.offer.buyer)),
                    )
                    .child(muted(offer_terms(o, lang), cx))
                    .child(muted(verdict_help(o.verdict, lang), cx)),
            )
            .child(div().text_sm().font_semibold().child(money(o.guaranteed)))
            .child(verdict_badge(o.verdict, lang, cx))
    }))
}

/// Remembered clauses of players that already left; `None` when there are none.
fn sell_on_panel(app: &ArchitectApp, club_uid: &str, lang: Lang, cx: &App) -> Option<Div> {
    let db = app.state.scout_db.as_ref()?;
    let rows: Vec<Div> = app
        .state
        .sell_ons
        .iter()
        .filter(|w| w.seller_uid == club_uid)
        .filter_map(|w| {
            let (text, tone) = match sell_on_state(w, db)? {
                SellOnState::Wait(days) => (
                    format!(
                        "{} {days} {}",
                        l(lang, "Esperar", "Wait"),
                        l(lang, "dias", "days")
                    ),
                    BadgeTone::Muted,
                ),
                SellOnState::Check(v) => (
                    format!(
                        "{} ≈ {}",
                        l(lang, "Ver cláusulas", "Check clauses"),
                        money(v)
                    ),
                    BadgeTone::Good,
                ),
                SellOnState::OnLoan => (
                    l(lang, "Emprestado", "On loan").to_string(),
                    BadgeTone::Muted,
                ),
                SellOnState::Expired => (
                    l(lang, "Já não deve render", "Unlikely to pay now").to_string(),
                    BadgeTone::Crit,
                ),
            };
            Some(
                div()
                    .h_flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .child(format!("{} · {} · {}%", w.name, w.buyer, w.percent)),
                    )
                    .child(badge_pill(text, tone, cx)),
            )
        })
        .collect();
    (!rows.is_empty()).then(|| {
        panel(cx)
            .child(panel_title(l(lang, "Cláusulas de próxima venda", "Sell-on clauses"), cx))
            .child(muted(
                l(
                    lang,
                    "90 dias depois da venda, o clube pode oferecer-se para comprar a cláusula. O FM não avisa: vê o ecrã de cláusulas.",
                    "From 90 days after the sale the club may offer to buy the clause out. FM does not tell you: look at the clauses screen.",
                ),
                cx,
            ))
            .children(rows)
    })
}

fn advice_badge(advice: SaleAdvice, lang: Lang, cx: &App) -> Div {
    let (text, tone) = match advice {
        SaleAdvice::Sell => (l(lang, "Vender", "Sell"), BadgeTone::Crit),
        SaleAdvice::RenewFirst => (l(lang, "Renovar antes", "Renew first"), BadgeTone::Warn),
        SaleAdvice::Listen => (l(lang, "Ouvir", "Listen"), BadgeTone::Info),
        SaleAdvice::Keep => (l(lang, "Manter", "Keep"), BadgeTone::Good),
    };
    badge_pill(text, tone, cx)
}

fn reason_text(r: &SaleReason, lang: Lang) -> String {
    match (r, lang) {
        (SaleReason::AtPeak, _) => l(
            lang,
            "está no auge do valor",
            "he is at the peak of his value",
        )
        .into(),
        (SaleReason::NearPeak, _) => l(
            lang,
            "está perto do auge do valor",
            "he is near the peak of his value",
        )
        .into(),
        (SaleReason::Surplus { ahead }, Lang::Pt) => {
            format!("{ahead} jogadores à frente dele na posição")
        }
        (SaleReason::Surplus { ahead }, Lang::En) => {
            format!("{ahead} players ahead of him in his position")
        }
        (SaleReason::FirstChoice, _) => l(
            lang,
            "é titular: arranja substituto antes",
            "first choice: line up a replacement first",
        )
        .into(),
        (SaleReason::Prospect { gap }, Lang::Pt) => {
            format!("jovem com margem para crescer (+{gap} CA)")
        }
        (SaleReason::Prospect { gap }, Lang::En) => format!("young with room to grow (+{gap} CA)"),
        (SaleReason::ShortContract { days, uplift }, Lang::Pt) => {
            format!("{days} dias de contrato: renovar pode subir o valor até {uplift}%")
        }
        (SaleReason::ShortContract { days, uplift }, Lang::En) => {
            format!(
                "{days} days of contract left: renewing could raise his value by up to {uplift}%"
            )
        }
    }
}

fn is_for_sale(e: &SaleEntry) -> bool {
    e.advice != SaleAdvice::Keep
}

fn players_panel(
    app: &ArchitectApp,
    plan: &SalePlan,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let all = app.team_ui.sale_all;
    let for_sale = plan.entries.iter().filter(|e| is_for_sale(e)).count();
    let chip =
        |id: &'static str, on: bool, label: String, value: bool, cx: &mut Context<ArchitectApp>| {
            Button::new(id)
                .xsmall()
                .toggle_style(on)
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.team_ui.sale_all = value;
                    cx.notify();
                }))
        };
    let chips = div()
        .h_flex()
        .gap_2()
        .child(chip(
            "sell-out",
            !all,
            format!("{} ({for_sale})", l(lang, "Para vender", "For sale")),
            false,
            cx,
        ))
        .child(chip(
            "sell-all",
            all,
            format!("{} ({})", l(lang, "Todos", "All"), plan.entries.len()),
            true,
            cx,
        ));

    let rows: Vec<AnyElement> = plan
        .entries
        .iter()
        .filter(|e| all || is_for_sale(e))
        .enumerate()
        .map(|(i, e)| player_row(app, e, i, lang, cx))
        .collect();
    let empty = rows.is_empty();
    panel(cx)
        .child(panel_title(l(lang, "Plano de vendas", "Sale plan"), cx))
        .child(chips)
        .child(columns(lang, cx))
        .children(rows)
        .when(empty, |d| {
            d.child(muted(
                l(
                    lang,
                    "Ninguém para vender agora.",
                    "Nobody to sell right now.",
                ),
                cx,
            ))
        })
}

fn columns(lang: Lang, cx: &App) -> Div {
    let col = |w: f32, text: &'static str| muted(text, cx).w(px(w)).flex_shrink_0();
    div()
        .h_flex()
        .gap_2()
        .px_2()
        .child(muted(l(lang, "Jogador", "Player"), cx).flex_1())
        .child(col(ADVICE_W, l(lang, "Conselho", "Advice")))
        .child(col(MONEY_W, l(lang, "Valor", "Value")))
        .child(col(MONEY_W, l(lang, "Pedir", "Ask")))
        .child(col(MONEY_W, l(lang, "Mínimo", "Minimum")))
        .child(col(END_W, l(lang, "Contrato", "Contract")))
        .child(col(BUYER_W, l(lang, "Melhor comprador", "Best buyer")))
}

fn player_row(
    app: &ArchitectApp,
    e: &SaleEntry,
    row: usize,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let theme = cx.theme().clone();
    let open = app.team_ui.sale_open.as_deref() == Some(e.id.as_str());
    let id = e.id.clone();
    let cell = |w: f32, text: String| {
        div()
            .w(px(w))
            .flex_shrink_0()
            .text_sm()
            .truncate()
            .child(text)
    };
    let facts = [
        e.age.map(|a| format!("{a} {}", l(lang, "anos", "yrs"))),
        Some(format!("CA {}", e.ca)),
        e.pa.map(|pa| format!("PA {pa}")),
    ];
    let facts: Vec<String> = facts.into_iter().flatten().collect();
    let best = e.buyers.first().map_or("—".to_string(), |b| b.club.clone());
    let summary = div()
        .id(("sell-row", row))
        .h_flex()
        .gap_2()
        .px_2()
        .py_1()
        .cursor_pointer()
        .hover(|s| s.bg(with_alpha(theme.foreground, 0.05)))
        .child(
            div()
                .v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .truncate()
                        .child(e.name.clone()),
                )
                .child(muted(facts.join(" · "), cx)),
        )
        .child(
            div()
                .w(px(ADVICE_W))
                .flex_shrink_0()
                .h_flex()
                .child(advice_badge(e.advice, lang, cx)),
        )
        .child(cell(MONEY_W, money(e.value)))
        .child(cell(MONEY_W, money(e.asking)).font_semibold())
        .child(cell(MONEY_W, money(e.minimum)))
        .child(cell(END_W, e.end.clone()))
        .child(cell(BUYER_W, best))
        .on_click(cx.listener(move |this, _, _, cx| {
            let open = this.team_ui.sale_open.as_deref() == Some(id.as_str());
            this.team_ui.sale_open = (!open).then(|| id.clone());
            cx.notify();
        }));
    div()
        .v_flex()
        .border_t_1()
        .border_color(theme.border)
        .child(summary)
        .when_some(app.state.scout_db.as_ref().filter(|_| open), |d, db| {
            d.child(details(e, db, lang, cx))
        })
        .into_any_element()
}

fn details(e: &SaleEntry, db: &ScoutDb, lang: Lang, cx: &App) -> Div {
    let why: Vec<String> = e.reasons.iter().map(|r| reason_text(r, lang)).collect();
    let heading = |text: &'static str| div().text_xs().font_semibold().child(text);
    let buyers = div()
        .v_flex()
        .flex_1()
        .min_w(px(300.0))
        .gap_1()
        .child(heading(l(lang, "Compradores prováveis", "Likely buyers")))
        .when(e.buyers.is_empty(), |d| {
            d.child(muted(
                l(
                    lang,
                    "Nenhum clube encaixa: oferece-o a todos e aceita à volta do valor.",
                    "No club is a clear fit: offer him to everyone and accept around his value.",
                ),
                cx,
            ))
        })
        .children(e.buyers.iter().map(|b| buyer_row(b, db, lang, cx)));
    let how = div()
        .v_flex()
        .flex_1()
        .min_w(px(300.0))
        .gap_1()
        .child(heading(l(lang, "Como vender", "How to sell him")))
        .children(
            steps(e, lang)
                .into_iter()
                .enumerate()
                .map(|(i, s)| muted(format!("{}. {s}", i + 1), cx)),
        );
    div()
        .v_flex()
        .gap_2()
        .m_2()
        .p_3()
        .rounded(px(RADIUS))
        .bg(cx.theme().background)
        .when(!why.is_empty(), |d| {
            d.child(div().text_sm().child(format!(
                "{}: {}.",
                l(lang, "Porquê", "Why"),
                why.join("; ")
            )))
        })
        .child(
            div()
                .h_flex()
                .items_start()
                .flex_wrap()
                .gap_4()
                .child(buyers)
                .child(how),
        )
}

fn buyer_row(b: &Buyer, db: &ScoutDb, lang: Lang, cx: &App) -> Div {
    let nation = b.nat.and_then(|n| db.nations.get(&n));
    let club = nation.map_or_else(|| b.club.clone(), |n| format!("{} ({n})", b.club));
    let there = if b.best_there == 0 {
        l(lang, "ninguém na posição", "nobody in his position").to_string()
    } else {
        format!(
            "{} CA {}",
            l(lang, "melhor lá:", "best there:"),
            b.best_there
        )
    };
    div()
        .h_flex()
        .gap_2()
        .child(
            div()
                .v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().truncate().child(club))
                .child(muted(
                    format!(
                        "{there} · {} {}%",
                        l(lang, "quer ir:", "would join:"),
                        b.join
                    ),
                    cx,
                )),
        )
        .child(
            div()
                .text_sm()
                .child(format!("{} {}", l(lang, "até", "up to"), money(b.limit))),
        )
}

fn steps(e: &SaleEntry, lang: Lang) -> Vec<String> {
    let (ask, min) = (money(e.asking), money(e.minimum));
    let mut s = Vec::with_capacity(6);
    if e.advice == SaleAdvice::RenewFirst {
        s.push(
            l(
                lang,
                "Renova o contrato e lê o save outra vez.",
                "Renew his contract, then read the save again.",
            )
            .into(),
        );
    }
    s.push(match lang {
        Lang::Pt => {
            format!("Não o ponhas na lista de transferências. Define o preço pedido em {ask}.")
        }
        Lang::En => format!("Don't transfer-list him. Set his asking price to {ask}."),
    });
    s.push(
        l(
            lang,
            "Com a janela aberta: Transferência > Oferecer via TransferRoom > Alvos. Escolhe o comprador se aparecer em «Escolher um clube»; senão, marca clubes estrangeiros ou nacionais, ou contrata um intermediário.",
            "With the window open: Transfer > Offer via TransferRoom > Targets. Pick the buyer if it is listed under \"Choose a club\"; if not, tick Overseas or Domestic Clubs, or hire an intermediary.",
        )
        .into(),
    );
    s.push(match lang {
        Lang::Pt => format!("Sem propostas? Baixa o preço aos poucos, nunca abaixo de {min}."),
        Lang::En => format!("No bids? Lower the price in small steps, never below {min}."),
    });
    s.push(
        l(
            lang,
            "Com várias propostas, sobe uma de cada vez e fica com a melhor.",
            "With several bids, push them up one at a time and keep the best.",
        )
        .into(),
    );
    s.push(if e.sell_on {
        l(
            lang,
            "Pede uma percentagem da próxima venda, subindo 10 pontos de cada vez até 50%. Os clubes de Estados (PSG, Al Hilal, Al Nassr) nunca a compram.",
            "Ask for a sell-on clause, 10 points at a time up to 50%. State-owned clubs (PSG, Al Hilal, Al Nassr) never buy it out.",
        )
        .into()
    } else {
        l(
            lang,
            "Pede o dinheiro à cabeça: na idade dele, a cláusula de próxima venda vale pouco.",
            "Ask for the money up front: at his age a sell-on clause is worth little.",
        )
        .into()
    });
    s
}
