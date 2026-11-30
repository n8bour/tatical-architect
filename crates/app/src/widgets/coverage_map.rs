//! Compact 7×5 zone-coverage heat grid (`ta_core::engine::coverage`) with a bilingual legend.
//!
//! Columns run along the pitch (own goal on the left, opposition goal on the right); rows run
//! across it (left wing on top). Each cell shows its 0–100 score and is tinted by its status.

use crate::widgets::common::{pal, with_alpha, RADIUS};
use gpui_kit::component::{ActiveTheme, StyledExt};
use gpui_kit::*;
use ta_core::engine::coverage::{ZoneCoverageReport, ZoneStatus, COLS, ROWS};
use ta_core::types::Lang;

const CELL_H: f32 = 26.0;

/// Fill colour of a zone status: red gap → amber light → green covered/strong → beige crowded.
pub fn coverage_status_color(status: ZoneStatus) -> Hsla {
    match status {
        ZoneStatus::Gap => with_alpha(rgb(pal::CRIT).into(), 0.55),
        ZoneStatus::Light => with_alpha(rgb(pal::WARN).into(), 0.5),
        ZoneStatus::Covered => with_alpha(rgb(pal::GOOD).into(), 0.4),
        ZoneStatus::Strong => with_alpha(rgb(pal::GOOD).into(), 0.75),
        ZoneStatus::Crowded => with_alpha(rgb(pal::INFO).into(), 0.7),
    }
}

/// One heat grid for `report`: 5 rows × 7 columns that stretch to the available width.
pub fn coverage_map(report: &ZoneCoverageReport, lang: Lang, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let mut grid = div()
        .v_flex()
        .w_full()
        .rounded(px(RADIUS))
        .overflow_hidden()
        .border_1()
        .border_color(theme.border);
    for row in 0..ROWS {
        let mut line = div().h_flex().w_full();
        for col in 0..COLS {
            let cell = report.cell(col, row);
            line = line.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(CELL_H))
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .border_color(theme.border)
                    .bg(coverage_status_color(cell.status))
                    .text_size(px(10.0))
                    .text_color(theme.foreground)
                    .child(cell.score.to_string()),
            );
        }
        grid = grid.child(line);
    }

    div().v_flex().w_full().gap_1().child(grid).child(
        div()
            .h_flex()
            .w_full()
            .justify_between()
            .text_size(px(10.0))
            .text_color(theme.muted_foreground)
            .child(lang.pick("← baliza própria", "← own goal"))
            .child(lang.pick("baliza adversária →", "opposition goal →")),
    )
}

/// Colour key for the five statuses with their localised names and score thresholds.
pub fn coverage_legend(lang: Lang, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let items = [
        (ZoneStatus::Gap, "<22"),
        (ZoneStatus::Light, "22+"),
        (ZoneStatus::Covered, "42+"),
        (ZoneStatus::Strong, "68+"),
        (ZoneStatus::Crowded, ""),
    ];
    let mut row = div().h_flex().flex_wrap().items_center().gap_x_3().gap_y_1();
    for (status, range) in items {
        row = row.child(
            div()
                .h_flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .size(px(10.0))
                        .rounded(px(2.0))
                        .border_1()
                        .border_color(theme.border)
                        .bg(coverage_status_color(status)),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.muted_foreground)
                        .child(format!("{} {range}", status.label(lang)).trim_end().to_string()),
                ),
        );
    }
    row
}
