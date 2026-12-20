//! Scouting › "Changes since": every save reading is stored as a slim snapshot (`ta_backend`),
//! the dropdown picks an older one as the baseline, and the results table gains a sortable
//! ΔCA column (ΔPA and Δvalue in its tooltip).

use crate::state::ToastKind;
use crate::widgets::common::{fmt_money, pal, select_menu_on};
use crate::ArchitectApp;
use gpui_kit::component::button::Button;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, StyledExt};
use gpui_kit::*;
use ta_backend::{list_scout_snapshots, read_scout_snapshot, write_scout_snapshot};
use ta_core::planning::{Growth, ScoutBaseline, ScoutSnapshot};
use ta_core::types::{Lang, ScoutDb, ScoutSort};

/// Width of the ΔCA column; sized so all 12 scouting columns fit a 1000×680 window.
pub const COL_GROWTH: f32 = 40.0;

/// Baseline state of the Scouting view; reset when the loaded save changes.
#[derive(Default)]
pub struct SnapshotState {
    /// Save whose readings `dates` and `baseline` belong to.
    series: Option<String>,
    /// Stored reading dates of that save, newest first.
    pub dates: Vec<String>,
    pub baseline: Option<ScoutBaseline>,
    /// Date being decoded off-thread.
    loading: Option<String>,
    /// Monotonic request id so completions from a previous save/pick cannot clobber the active one.
    load_seq: u64,
}

impl SnapshotState {
    /// The DB was replaced; `loaded_key` is its cache key (`None` for CSV imports). A baseline
    /// stays only for the same save when it is still strictly older than `current_date`.
    pub fn db_changed(&mut self, loaded_key: Option<&str>, current_date: Option<&str>) {
        let series = loaded_key.map(save_path);
        if self.series.as_deref() != series {
            self.baseline = None;
            self.loading = None;
            self.load_seq = self.load_seq.wrapping_add(1);
        } else if let Some(cur) = current_date {
            if self.baseline.as_ref().is_some_and(|b| b.date.as_str() >= cur) {
                self.baseline = None;
            }
            if self.loading.as_deref().is_some_and(|d| d >= cur) {
                self.loading = None;
                self.load_seq = self.load_seq.wrapping_add(1);
            }
        }
        self.dates = series.map(list_scout_snapshots).unwrap_or_default();
        self.series = series.map(str::to_string);
    }
}

/// Save path of a `scout_db_cache_key` (`"{path}|{mtime}"`): the key of a save's snapshot series.
fn save_path(key: &str) -> &str {
    key.rsplit_once('|').map_or(key, |(path, _)| path)
}

/// Stores the reading behind `db`, called off-thread whenever a DB is built from a save.
/// `fresh` replaces a stored reading of the same game date; a DB read back from the binary
/// cache only fills a missing one. Readings without a real game date are not stored.
pub fn record(key: &str, db: &ScoutDb, fresh: bool) {
    let path = save_path(key);
    let Some(date) = db.date.as_deref().filter(|_| !db.date_guess) else {
        return;
    };
    if !fresh && list_scout_snapshots(path).iter().any(|d| d == date) {
        return;
    }
    let _ = ScoutSnapshot::from_db(db)
        .ok_or_else(String::new)
        .and_then(|s| s.to_bytes())
        .and_then(|b| write_scout_snapshot(path, date, &b));
}

/// Picks (`Some(date)`) or clears (`None`) the baseline. Decoding runs off-thread.
pub fn select(app: &mut ArchitectApp, date: Option<String>, cx: &mut Context<ArchitectApp>) {
    let snaps = &mut app.scout_ui.snaps;
    snaps.load_seq = snaps.load_seq.wrapping_add(1);
    let seq = snaps.load_seq;
    let (Some(date), Some(series)) = (date, snaps.series.clone()) else {
        snaps.baseline = None;
        snaps.loading = None;
        if app.scout_ui.filter.sort == ScoutSort::Growth {
            app.scout_ui.filter.sort = ScoutSort::Ca;
        }
        return baseline_changed(app, cx);
    };
    snaps.loading = Some(date.clone());
    cx.notify();
    cx.spawn(async move |this, cx| {
        let wanted = date.clone();
        let res = cx
            .background_executor()
            .spawn(async move {
                let bytes = read_scout_snapshot(&series, &date).ok_or("missing snapshot")?;
                ScoutSnapshot::from_bytes(&bytes).map(ScoutBaseline::new)
            })
            .await;
        let _ = this.update(cx, |this, cx| {
            if this.scout_ui.snaps.load_seq != seq {
                return; // superseded by a newer pick or a save change
            }
            let snaps = &mut this.scout_ui.snaps;
            snaps.loading = None;
            match res {
                Ok(baseline) => {
                    snaps.baseline = Some(baseline);
                    this.scout_ui.filter.sort = ScoutSort::Growth;
                    this.scout_ui.filter.dir = Default::default();
                }
                Err(_) => {
                    snaps.dates.retain(|d| *d != wanted);
                    let msg = this.state.lang.pick(
                        "Não foi possível ler essa leitura guardada.",
                        "Could not read that stored reading.",
                    );
                    this.state.set_toast(msg.to_string(), ToastKind::Error);
                }
            }
            baseline_changed(this, cx);
        });
    })
    .detach();
}

fn baseline_changed(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    app.scout_ui.page = 0;
    app.scout_ui.invalidate_cache();
    cx.notify();
}

/// "Changes since: <date>" dropdown listing the stored readings older than the loaded one.
pub fn since_filter(
    app: &ArchitectApp,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> impl IntoElement {
    let snaps = &app.scout_ui.snaps;
    let current = app
        .state
        .scout_db
        .as_ref()
        .and_then(|db| db.date.as_deref());
    let dates: Vec<String> = snaps
        .dates
        .iter()
        .filter(|d| current.is_none_or(|cur| d.as_str() < cur))
        .cloned()
        .collect();
    let chosen = snaps
        .loading
        .as_deref()
        .or(snaps.baseline.as_ref().map(|b| b.date.as_str()));
    let mut items = vec![(
        SharedString::from(lang.pick("nenhuma", "none")),
        chosen.is_none(),
    )];
    items.extend(
        dates
            .iter()
            .map(|d| (SharedString::from(d.clone()), chosen == Some(d.as_str()))),
    );
    let label = format!(
        "{}: {}",
        lang.pick("Alterações desde", "Changes since"),
        chosen.unwrap_or(lang.pick("nenhuma", "none"))
    );
    let button = Button::new("sf-since")
        .outline()
        .xsmall()
        .disabled(dates.is_empty() && chosen.is_none())
        .label(label)
        .tooltip(lang.pick(
            "Compara com uma leitura anterior do save: quem cresceu em CA, PA e valor. Cada leitura do save fica guardada (as 12 mais recentes).",
            "Compare with an earlier reading of the save: who grew in CA, PA and value. Every save reading is kept (the 12 newest).",
        ));
    select_menu_on(button, items, &cx.entity(), move |ix, this, cx| {
        select(
            this,
            ix.checked_sub(1).and_then(|i| dates.get(i).cloned()),
            cx,
        );
    })
}

fn signed(v: i64) -> String {
    if v > 0 {
        format!("+{v}")
    } else {
        v.to_string()
    }
}

fn signed_money(v: i64) -> String {
    if v == 0 {
        return "€0".into();
    }
    let sign = if v < 0 { "−" } else { "+" };
    format!("{sign}{}", fmt_money(Some(v.unsigned_abs() as f64)))
}

fn delta_text(label: &str, v: Option<String>) -> String {
    format!("{label} {}", v.unwrap_or_else(|| "—".into()))
}

/// Results-table ΔCA, green when grown and red when dropped; the tooltip adds ΔPA, Δvalue and
/// the baseline date. Players absent from the baseline show "new".
pub fn growth_cell(
    growth: Option<Growth>,
    since: &str,
    row: usize,
    lang: Lang,
    cx: &App,
) -> Stateful<Div> {
    let cell = div()
        .id(("sc-growth", row))
        .w(px(COL_GROWTH))
        .flex_shrink_0()
        .text_xs();
    let Some(g) = growth else {
        return cell
            .text_color(cx.theme().muted_foreground)
            .child(lang.pick("novo", "new"));
    };
    let color = match g.ca {
        Some(d) if d > 0 => rgb(pal::GOOD).into(),
        Some(d) if d < 0 => rgb(pal::CRIT).into(),
        _ => cx.theme().muted_foreground,
    };
    let tip: SharedString = format!(
        "{} {since}: {} · {} · {}",
        lang.pick("Desde", "Since"),
        delta_text("CA", g.ca.map(|v| signed(v.into()))),
        delta_text("PA", g.pa.map(|v| signed(v.into()))),
        delta_text(lang.pick("Valor", "Value"), g.value.map(signed_money)),
    )
    .into();
    cell.font_semibold()
        .text_color(color)
        .child(g.ca.map_or_else(|| "—".to_string(), |v| signed(v.into())))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}
