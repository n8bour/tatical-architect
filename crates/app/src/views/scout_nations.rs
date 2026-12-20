//! Scouting › Nationality and Club country filters: players per nation, nation names read from
//! FM through the bridge (the save stores none), and the searchable chip picker.

use crate::state::BackendBridgeTransport;
use crate::views::fm_bridge_ui::bridge_ready;
use crate::views::scouting::ScoutingInputs;
use crate::widgets::common::ToggleStyle;
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::HashMap;
use ta_core::planning::id_counts;
use ta_core::types::{Lang, ScoutDb, ScoutFilter};

/// Chips shown without a search (most common nations) and with one (best matches).
const TOP_CHIPS: usize = 6;
const FOUND_CHIPS: usize = 8;

/// Players per nation in the loaded DB, most common first.
pub struct NationCounts {
    nat: Vec<(i32, usize)>,
    club: Vec<(i32, usize)>,
}

impl NationCounts {
    pub fn of(db: &ScoutDb) -> Self {
        Self {
            nat: id_counts(db.players.iter().filter_map(|p| p.nat)),
            club: id_counts(db.players.iter().filter_map(|p| p.club_nat)),
        }
    }

    /// Nation ids (nationalities and club countries) that `names` does not name yet.
    fn unnamed<'a>(&'a self, names: &'a HashMap<i32, String>) -> impl Iterator<Item = i32> + 'a {
        self.nat
            .iter()
            .chain(&self.club)
            .map(|&(id, _)| id)
            .filter(|id| !names.contains_key(id))
    }
}

/// Which `ScoutFilter` nation field a picker edits.
#[derive(Clone, Copy)]
pub enum NationField {
    /// The player's nationality (`ScoutFilter::nation`).
    Nationality,
    /// The country of the player's club (`ScoutFilter::league`).
    ClubCountry,
}

impl NationField {
    fn id(self) -> &'static str {
        match self {
            Self::Nationality => "sf-nat",
            Self::ClubCountry => "sf-club-nat",
        }
    }

    fn title(self, lang: Lang) -> &'static str {
        match self {
            Self::Nationality => lang.pick("Nacionalidade", "Nationality"),
            Self::ClubCountry => lang.pick("País do clube", "Club country"),
        }
    }

    fn slot(self, f: &mut ScoutFilter) -> &mut Option<i32> {
        match self {
            Self::Nationality => &mut f.nation,
            Self::ClubCountry => &mut f.league,
        }
    }

    fn get(self, f: &ScoutFilter) -> Option<i32> {
        match self {
            Self::Nationality => f.nation,
            Self::ClubCountry => f.league,
        }
    }

    fn counts(self, c: &NationCounts) -> &[(i32, usize)] {
        match self {
            Self::Nationality => &c.nat,
            Self::ClubCountry => &c.club,
        }
    }

    fn query(self, inputs: &ScoutingInputs) -> &Entity<InputState> {
        match self {
            Self::Nationality => &inputs.nation_q,
            Self::ClubCountry => &inputs.club_nation_q,
        }
    }
}

pub fn nation_label(nations: &HashMap<i32, String>, nid: i32, lang: Lang) -> String {
    nations
        .get(&nid)
        .cloned()
        .unwrap_or_else(|| format!("{} #{nid}", lang.pick("Nação", "Nation")))
}

/// Counts the DB's nations once per load and, when FM is connected, reads the names the save
/// lacks (once per loaded DB).
pub fn prepare(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let Some(db) = &app.state.scout_db else {
        return;
    };
    let ui = &mut app.scout_ui;
    let counts = ui.nation_counts.get_or_insert_with(|| NationCounts::of(db));
    if ui.names_tried || !bridge_ready(&app.state.bridge_status) {
        return;
    }
    ui.names_tried = true;
    ui.names_err = false;
    let mut unnamed: Vec<i32> = counts.unnamed(&db.nations).collect();
    if unnamed.is_empty() {
        return;
    }
    unnamed.sort_unstable();
    unnamed.dedup();
    ui.names_loading = true;
    ui.names_gen = ui.names_gen.wrapping_add(1);
    let gen = ui.names_gen;
    let lang = app.state.lang;
    cx.spawn(async move |this, cx| {
        let names = cx
            .background_executor()
            .spawn(async move { BackendBridgeTransport::client(lang).nation_names(&unnamed) })
            .await;
        let _ = this.update(cx, |this, cx| {
            if this.scout_ui.names_gen != gen {
                return;
            }
            this.scout_ui.names_loading = false;
            match (names, &mut this.state.scout_db) {
                (Ok(names), Some(db)) => {
                    db.nations.extend(names);
                    this.scout_ui.names_err = false;
                }
                (Err(_), _) => {
                    this.scout_ui.names_err = true;
                }
                _ => {}
            }
            cx.notify();
        });
    })
    .detach();
}

/// Searchable nation chips (players per nation); the picked nation shows as a removable chip.
pub fn nation_picker(
    app: &ArchitectApp,
    field: NationField,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    let lang = app.state.lang;
    let muted = cx.theme().muted_foreground;
    let body = div()
        .v_flex()
        .gap_1()
        .child(div().text_xs().text_color(muted).child(field.title(lang)));
    let (Some(db), Some(counts), Some(inputs)) = (
        &app.state.scout_db,
        &app.scout_ui.nation_counts,
        &app.scout_ui.inputs,
    ) else {
        return body;
    };
    let names = &db.nations;

    if let Some(nid) = field.get(&app.scout_ui.filter) {
        let chip = Button::new((field.id(), 0usize))
            .xsmall()
            .label(format!("{} ✕", nation_label(names, nid, lang)))
            .toggle_style(true)
            .on_click(cx.listener(move |this, _, _, cx| pick(this, field, None, cx)));
        return body.child(div().h_flex().child(chip));
    }

    let query = field.query(inputs);
    let q = query.read(cx).value().trim().to_lowercase();
    let limit = if q.is_empty() { TOP_CHIPS } else { FOUND_CHIPS };
    let mut chips = div().h_flex().flex_wrap().gap_1();
    let mut shown = 0usize;
    for &(nid, cnt) in field.counts(counts) {
        if shown == limit {
            break;
        }
        let label = nation_label(names, nid, lang);
        if !q.is_empty() && !label.to_lowercase().contains(&q) {
            continue;
        }
        chips = chips.child(
            Button::new((field.id(), shown + 1))
                .xsmall()
                .label(format!("{label} · {cnt}"))
                .toggle_style(false)
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(inp) = &this.scout_ui.inputs {
                        field
                            .query(inp)
                            .update(cx, |s, cx| s.set_value("", window, cx));
                    }
                    pick(this, field, Some(nid), cx);
                })),
        );
        shown += 1;
    }
    body.child(Input::new(query).xsmall())
        .child(chips)
        .when(shown == 0, |d| {
            d.child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(lang.pick("Nenhuma nação encontrada.", "No nation found.")),
            )
        })
}

/// Why some nations show as "Nation #id": names are being read, a fetch failed, or FM is not connected.
pub fn names_hint(app: &ArchitectApp, cx: &mut Context<ArchitectApp>) -> Option<Div> {
    let lang = app.state.lang;
    if app.scout_ui.names_loading {
        return Some(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(lang.pick(
                    "A ler nomes de nações do FM…",
                    "Reading nation names from FM…",
                )),
        );
    }
    let db = app.state.scout_db.as_ref()?;
    let counts = app.scout_ui.nation_counts.as_ref()?;
    counts.unnamed(&db.nations).next()?;
    if app.scout_ui.names_err && bridge_ready(&app.state.bridge_status) {
        return Some(
            div()
                .h_flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(lang.pick(
                            "Falha ao ler nomes das nações do FM.",
                            "Failed to read nation names from FM.",
                        )),
                )
                .child(
                    Button::new("sf-nat-retry")
                        .ghost()
                        .xsmall()
                        .label(lang.pick("Tentar novamente", "Retry"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.scout_ui.names_tried = false;
                            this.scout_ui.names_err = false;
                            prepare(this, cx);
                            cx.notify();
                        })),
                ),
        );
    }
    if bridge_ready(&app.state.bridge_status) {
        return None;
    }
    Some(
        div()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(lang.pick(
                "Abre o FM com o plugin Bridge para ver os nomes das nações.",
                "Open FM with the Bridge plugin to see nation names.",
            )),
    )
}

fn pick(
    app: &mut ArchitectApp,
    field: NationField,
    nid: Option<i32>,
    cx: &mut Context<ArchitectApp>,
) {
    *field.slot(&mut app.scout_ui.filter) = nid;
    app.scout_ui.preset.clear();
    app.scout_ui.page = 0;
    app.scout_ui.invalidate_cache();
    cx.notify();
}
