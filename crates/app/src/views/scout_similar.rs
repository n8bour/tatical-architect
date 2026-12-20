//! Scouting › player profile "Similar players": the closest attribute profiles in his position,
//! cheaper ones flagged, each row opening that player's profile.

use crate::widgets::common::{badge_pill, fmt_money, score_color, BadgeTone};
use crate::widgets::profile::profile_heading;
use crate::ArchitectApp;
use gpui_kit::component::{ActiveTheme, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ta_core::planning::{similar_players, Similar};
use ta_core::types::{Lang, ScoutDb, ScoutPlayer};

/// Players listed in the profile.
const SHOWN: usize = 5;

/// Players similar to the one whose profile `ScoutingViewState::similar` was computed for.
pub type SimilarCache = Option<(String, Vec<Similar>)>;

/// Computes the open profile's similar players once, not every frame.
pub fn prepare(app: &mut ArchitectApp) {
    let ui = &mut app.scout_ui;
    let (Some(id), Some(db)) = (&ui.open_player_id, &app.state.scout_db) else {
        return;
    };
    if ui.similar.as_ref().is_some_and(|(key, _)| key == id) {
        return;
    }
    let found = db.players.iter().position(|p| p.id == *id);
    let rows = found.map_or_else(Vec::new, |i| similar_players(db, i, SHOWN));
    ui.similar = Some((id.clone(), rows));
}

/// The cached rows when they belong to `id`.
pub fn cached<'a>(cache: &'a SimilarCache, id: &str) -> &'a [Similar] {
    match cache {
        Some((key, rows)) if key == id => rows,
        _ => &[],
    }
}

/// Side-column section; `None` when nobody is comparable.
pub fn similar_section(
    rows: &[Similar],
    db: &ScoutDb,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> Option<Div> {
    if rows.is_empty() {
        return None;
    }
    let mut list = div().v_flex().child(profile_heading(
        lang.pick("Jogadores semelhantes", "Similar players"),
        cx,
    ));
    for (i, s) in rows.iter().enumerate() {
        let Some(p) = db.players.get(s.index) else {
            continue;
        };
        list = list.child(similar_row(i, s, p, lang, cx));
    }
    Some(list)
}

fn similar_row(
    i: usize,
    s: &Similar,
    p: &ScoutPlayer,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> Stateful<Div> {
    let theme = cx.theme();
    let (muted, hover) = (theme.muted_foreground, theme.muted);
    let id = p.id.clone();
    let num = |v: Option<u16>| v.map_or_else(|| "—".to_string(), |v| v.to_string());
    let facts = format!(
        "{} {} · CA {} · {}",
        num(p.age),
        lang.pick("anos", "yrs"),
        num(p.ca),
        fmt_money(p.value.map(|v| v as f64)),
    );
    let top = div()
        .h_flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_xs()
                .font_semibold()
                .text_color(theme.foreground)
                .child(p.name.clone()),
        )
        .when(s.cheaper, |d| {
            d.child(badge_pill(
                lang.pick("Mais barato", "Cheaper"),
                BadgeTone::Good,
                cx,
            ))
        })
        .child(
            div()
                .w(px(30.0))
                .flex_shrink_0()
                .text_right()
                .text_xs()
                .font_bold()
                .text_color(score_color(s.score))
                .child(format!("{}%", s.score)),
        );
    div()
        .id(("similar-row", i))
        .v_flex()
        .gap(px(2.0))
        .px_1()
        .py_1()
        .rounded_sm()
        .cursor_pointer()
        .hover(move |d| d.bg(hover))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.scout_ui.open_player_id = Some(id.clone());
            cx.notify();
        }))
        .child(top)
        .child(
            div()
                .truncate()
                .text_size(px(10.5))
                .text_color(muted)
                .child(facts),
        )
}
