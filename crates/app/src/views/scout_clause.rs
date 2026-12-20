//! Scouting › release clause: the "clause ≤ value" filter switch and the clause shown in
//! the player profile.

use crate::widgets::common::fmt_money;
use crate::ArchitectApp;
use gpui_kit::component::switch::Switch;
use gpui_kit::*;
use ta_core::planning::{applicable_clause, my_club_nation};
use ta_core::types::{Lang, ScoutContext, ScoutDb, ScoutPlayer};

/// "Release clause ≤ value" filter in the club group.
pub fn clause_switch(on: bool, lang: Lang, cx: &mut Context<ArchitectApp>) -> Switch {
    Switch::new("sf-clause")
        .checked(on)
        .label(lang.pick("Cláusula ≤ valor", "Release clause ≤ value"))
        .tooltip(lang.pick(
            "Cláusula de rescisão que o teu clube pode pagar, igual ou inferior ao valor de mercado. Sem o teu clube definido, só conta a cláusula geral.",
            "Release clause your club can pay that is at most the market value. Without your club set, only the general clause counts.",
        ))
        .on_change(cx.listener(|this, v: &bool, _, cx| {
            this.scout_ui.filter.clause_within_value = *v;
            this.scout_ui.page = 0;
            this.scout_ui.invalidate_cache();
            cx.notify();
        }))
}

/// Profile fact: the release clause that applies to the user's club, `—` when none does.
pub fn clause_fact(
    p: &ScoutPlayer,
    db: &ScoutDb,
    ctx: &ScoutContext<'_>,
    lang: Lang,
) -> (&'static str, String) {
    let fee = if p.release.is_some() {
        let my_nat = ctx.my_club.and_then(|club| my_club_nation(db, club));
        applicable_clause(p, my_nat, ctx.my_rep)
    } else {
        None
    };
    (
        lang.pick("Cláusula", "Release clause"),
        fmt_money(fee.map(|v| v as f64)),
    )
}
