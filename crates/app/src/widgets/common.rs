//! Shared GPUI widgets, score ring `canvas()`, attribute chips, collapsible cards,
//! KPI cards, busy progress indicators, toast banner, and 2D vector canvas helpers.

use crate::state::{BusyState, ToastKind, ToastState};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::rc::Rc;

/// Fixed palette colors that the theme (`assets/themes/fm27.json`) has no slot for.
/// Theme-dependent colors come from `cx.theme()`: `primary` (accent red), `secondary` (panel),
/// `muted` (panel2), `border` (line), `success` / `warning` / `danger` / `info`.
pub mod pal {
    /// Club-colored top bar (`--bar`).
    pub const BAR: u32 = 0xb3131d;
    pub const BAR_INK: u32 = 0xffffff;
    pub const WHITE: u32 = 0xffffff;
    pub const BLACK: u32 = 0x000000;
    pub const GOOD: u32 = 0x52b25a;
    pub const WARN: u32 = 0xe3a83f;
    pub const CRIT: u32 = 0xe5553f;
    pub const INFO: u32 = 0xb8ab92;
    /// FM attribute tiers (`--att-hi` / `--att-mid` / average / low).
    pub const ATT_HI: u32 = 0x2f9e4f;
    pub const ATT_MID: u32 = 0xc9a227;
    pub const ATT_AVG: u32 = 0xa69e90;
    pub const ATT_LOW: u32 = 0x6c6558;
    /// Fallback color for unparseable CSS color hints.
    pub const CSS_FALLBACK: u32 = 0x94a3b8;
    /// Toast accent colors.
    pub const TOAST_OK: u32 = 0x16a34a;
    pub const TOAST_WARN: u32 = 0xd97706;
    pub const TOAST_ERR: u32 = 0xdc2626;
    /// Connected-status dot in the top bar.
    pub const DOT_OK: u32 = 0x8ef0a4;

    /// Pitch grass, kit tokens, ball, and highlight colors for canvas diagrams.
    pub mod pitch {
        pub const GRASS: u32 = 0x2c5a36;
        pub const GRASS_STRIPE: u32 = 0x275131;
        pub const IP_TOKEN: u32 = 0x0b5d3a;
        pub const IP_ANIM: u32 = 0x135737;
        pub const IP_ANIM_FOCUS: u32 = 0x0f8a52;
        pub const OOP_TOKEN: u32 = 0x1e3a5f;
        pub const OOP_SHIFT: u32 = 0x3d4a5a;
        pub const OOP_ANIM: u32 = 0x1d416b;
        pub const OOP_ANIM_FOCUS: u32 = 0x2563eb;
        pub const GK_TOKEN: u32 = 0x3c3f46;
        pub const GK_ANIM: u32 = 0x464a52;
        pub const GK_RIM: u32 = 0xfacc15;
        pub const SP_BLUE: u32 = 0x2d5f8f;
        pub const SP_GOLD: u32 = 0xb7791f;
        pub const SELECT_RING: u32 = 0xffe680;
        pub const FOCUS_GOLD: u32 = 0xffe27a;
        pub const SHOT_ORANGE: u32 = 0xff9b42;
        pub const BALL_OUTLINE: u32 = 0x111111;
        pub const BALL_PATCH: u32 = 0x1f2937;
    }

    /// Role-synergy link colors on the synergy pitch map.
    pub mod synergy {
        pub const BUILD: u32 = 0x14b8a6;
        pub const CHAIN: u32 = 0x22c55e;
        pub const CROSS: u32 = 0x3b82f6;
        pub const FRONT: u32 = 0xd97706;
        pub const FLANK: u32 = 0xa855f7;
        pub const PRESS: u32 = 0xef4444;
        pub const COUNTER: u32 = 0xf59e0b;
    }
}

/// Condensed heading face of the browser build (`--font-head`): Bahnschrift on Windows,
/// Arial Narrow elsewhere (falls back to the system face when missing).
pub fn head_font() -> SharedString {
    if cfg!(windows) {
        "Bahnschrift".into()
    } else {
        "Arial Narrow".into()
    }
}

/// Corner radius of the paper skin (3px everywhere, like `.panel` / `.btn`).
pub const RADIUS: f32 = 3.0;

/// A "sheet of paper": panel background, line border, 3px corners, soft shadow (`.panel`).
pub fn panel(cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .v_flex()
        .min_w_0()
        .p_4()
        .gap_2()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .shadow_md()
}

/// Panel heading (`.panel > h3`): condensed, uppercase, 15px, ruled underneath.
pub fn panel_title(text: impl Into<SharedString>, cx: &App) -> Div {
    let theme = cx.theme();
    let text: SharedString = text.into();
    div()
        .w_full()
        .pb(px(7.0))
        .mb_1()
        .border_b_1()
        .border_color(theme.border)
        .font_family(head_font())
        .text_size(px(16.0))
        .font_semibold()
        .text_color(theme.foreground)
        .child(SharedString::from(text.to_uppercase()))
}

/// Screen heading (`.top h2`): condensed, 24px, normal case.
pub fn page_title(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .font_family(head_font())
        .text_size(px(26.0))
        .font_semibold()
        .line_height(px(30.0))
        .text_color(cx.theme().foreground)
        .child(text.into())
}

/// Semantic tone for pills and badges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeTone {
    Good,
    Warn,
    Crit,
    Info,
    Muted,
}

/// Maps a 0–100 tactical/suitability score to good / warn / crit.
pub fn score_color(score: u8) -> Hsla {
    if score >= 75 {
        rgb(pal::GOOD).into()
    } else if score >= 55 {
        rgb(pal::WARN).into()
    } else {
        rgb(pal::CRIT).into()
    }
}

/// Toggle-group button: `primary` when selected, `outline` otherwise, and marked as a toggle
/// (pressed state) for accessibility.
pub trait ToggleStyle {
    fn toggle_style(self, on: bool) -> Self;
}

impl ToggleStyle for Button {
    fn toggle_style(self, on: bool) -> Self {
        if on { self.primary() } else { self.outline() }.toggled(on)
    }
}

/// Opens a menu of `items` (label, checked) from `button`; `on_pick(index)` runs on `entity`.
pub fn select_menu_on<T: 'static>(
    button: Button,
    items: Vec<(SharedString, bool)>,
    entity: &Entity<T>,
    on_pick: impl Fn(usize, &mut T, &mut Context<T>) + 'static,
) -> impl IntoElement {
    let items = Rc::new(items);
    let on_pick = Rc::new(on_pick);
    let entity = entity.clone();
    button.dropdown_caret(true).dropdown_menu(move |mut menu, _, _| {
        menu = menu.scrollable(true).max_h(px(420.0)).min_w(px(220.0));
        for (ix, (label, checked)) in items.iter().enumerate() {
            let entity = entity.clone();
            let on_pick = on_pick.clone();
            menu = menu.item(PopupMenuItem::new(label.clone()).checked(*checked).on_click(
                move |_, _, cx| {
                    entity.update(cx, |this, cx| on_pick(ix, this, cx));
                },
            ));
        }
        menu
    })
}

/// Window-level modal: dimmed backdrop (click calls `on_backdrop`) and a card up to `max_w`
/// wide, capped to the viewport so it fits a 1000×680 window. `header` stays fixed; `body`
/// scrolls when the card is taller than the window.
pub fn modal_overlay(
    id: &'static str,
    viewport: Size<Pixels>,
    max_w: f32,
    header: impl IntoElement,
    body: impl IntoElement,
    on_backdrop: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Deferred {
    let theme = cx.theme();
    let card_w = (f32::from(viewport.width) - 32.0).clamp(320.0_f32.min(max_w), max_w);
    let card_h = (f32::from(viewport.height) - 32.0).max(240.0);
    let card = div()
        .id((id, 1usize))
        .v_flex()
        .w(px(card_w))
        .max_h(px(card_h))
        .overflow_hidden()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .shadow_lg()
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(header)
        .child(div().id((id, 2usize)).flex_1().min_h_0().overflow_y_scroll().child(body));
    deferred(
        anchored().position(point(px(0.0), px(0.0))).child(
            div()
                .id((id, 0usize))
                .occlude()
                .w(viewport.width)
                .h(viewport.height)
                .flex()
                .items_center()
                .justify_center()
                .bg(hsla(0.0, 0.0, 0.0, 0.6))
                .on_click(on_backdrop)
                .child(card),
        ),
    )
    .priority(1)
}

/// Clickable table column header: plain text that fits (and truncates in) its fixed-width
/// column, highlighted with ▲/▼ when it is the active sort. Callers add `.on_click`.
pub fn sort_header(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    asc: bool,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let fg = theme.foreground;
    let label: SharedString = label.into();
    let text = match (active, asc) {
        (false, _) => label.to_string(),
        (true, true) => format!("{label} ▲"),
        (true, false) => format!("{label} ▼"),
    };
    div()
        .id(id)
        .w_full()
        .min_w_0()
        .truncate()
        .cursor_pointer()
        .text_xs()
        .font_semibold()
        .text_color(if active { fg } else { theme.muted_foreground })
        .hover(move |s| s.text_color(fg))
        .child(text)
}

/// Solid 0–100 score pill (white number on the `score_color` tier).
pub fn score_pill(score: u8) -> Div {
    div()
        .px_2()
        .py(px(1.0))
        .rounded(px(RADIUS))
        .bg(score_color(score))
        .text_xs()
        .font_bold()
        .text_color(rgb(pal::BAR_INK))
        .child(score.to_string())
}

/// Euro amount as `€1.2M` / `€350K` / `€900`; missing or non-positive values show `—`.
pub fn fmt_money(v: Option<f64>) -> String {
    match v {
        Some(val) if val >= 1_000_000.0 => format!("€{:.1}M", val / 1_000_000.0),
        Some(val) if val >= 1_000.0 => format!("€{:.0}K", val / 1_000.0),
        Some(val) if val > 0.0 => format!("€{:.0}", val),
        _ => "—".to_string(),
    }
}

/// FM 1–20 attribute tiers of the browser build (`.attr .v.v4…v1`): ≥16 green, ≥13 gold,
/// ≥10 plain, below muted grey.
pub fn attr_color(val: f32) -> Hsla {
    if val >= 16.0 {
        rgb(pal::ATT_HI).into()
    } else if val >= 13.0 {
        rgb(pal::ATT_MID).into()
    } else if val >= 10.0 {
        rgb(pal::ATT_AVG).into()
    } else {
        rgb(pal::ATT_LOW).into()
    }
}

/// Parses a `#rgb`, `#rrggbb`, or CSS named/rgba hint into `Hsla`.
pub fn parse_css_color(s: &str) -> Hsla {
    let t = s.trim();
    if let Some(hex) = t.strip_prefix('#') {
        if hex.len() == 6 {
            if let Ok(v) = u32::from_str_radix(hex, 16) {
                return rgb(v).into();
            }
        } else if hex.len() == 3 {
            let cs: Vec<char> = hex.chars().collect();
            let expanded = format!(
                "{0}{0}{1}{1}{2}{2}",
                cs[0], cs[1], cs[2]
            );
            if let Ok(v) = u32::from_str_radix(&expanded, 16) {
                return rgb(v).into();
            }
        }
    }
    if let Some(inner) = t.strip_prefix("rgba(").and_then(|r| r.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 4 {
            let r = parts[0].trim().parse::<f32>().unwrap_or(255.0) / 255.0;
            let g = parts[1].trim().parse::<f32>().unwrap_or(255.0) / 255.0;
            let b = parts[2].trim().parse::<f32>().unwrap_or(255.0) / 255.0;
            let a = parts[3].trim().parse::<f32>().unwrap_or(1.0);
            return rgba_f32(r, g, b, a);
        }
    }
    rgb(pal::CSS_FALLBACK).into()
}

/// Converts normalized `r, g, b, a` (`0.0..=1.0`) into `Hsla`.
pub fn rgba_f32(r: f32, g: f32, b: f32, a: f32) -> Hsla {
    let r8 = (r.clamp(0.0, 1.0) * 255.0).round() as u32;
    let g8 = (g.clamp(0.0, 1.0) * 255.0).round() as u32;
    let b8 = (b.clamp(0.0, 1.0) * 255.0).round() as u32;
    let a8 = (a.clamp(0.0, 1.0) * 255.0).round() as u32;
    rgba((r8 << 24) | (g8 << 16) | (b8 << 8) | a8).into()
}

/// Truncates `s` to at most `max_graphemes` extended grapheme clusters so combining
/// diacritics are never detached from their base character.
pub fn truncate_graphemes(s: &str, max_graphemes: usize) -> String {
    unicode_segmentation::UnicodeSegmentation::graphemes(s, true)
        .take(max_graphemes)
        .collect()
}

/// Extracts a player's short surname (last whitespace-separated token, or trimmed input)
/// truncated to 11 grapheme clusters for pitch token labels.
pub fn short_surname(full: &str) -> String {
    let trimmed = full.trim();
    let last = trimmed.split_whitespace().last().unwrap_or("");
    truncate_graphemes(last, 11)
}

/// Returns a copy of `color` with alpha scaled by `factor`.
pub fn with_alpha(mut color: Hsla, alpha: f32) -> Hsla {
    color.a = alpha.clamp(0.0, 1.0);
    color
}

// ============================================================================
// Low-Level GPUI Canvas 2D Drawing Helpers
// ============================================================================

/// Paints a filled circle (approximated with a smooth polygon) into `window`.
pub fn paint_circle_fill(
    window: &mut Window,
    center: Point<Pixels>,
    radius: f32,
    color: Hsla,
    segments: usize,
) {
    if radius <= 0.1 {
        return;
    }
    let n = segments.max(12);
    let mut pts = Vec::with_capacity(n);
    for i in 0..n {
        let a = (i as f32 / n as f32) * TAU;
        pts.push(point(
            center.x + px(a.cos() * radius),
            center.y + px(a.sin() * radius),
        ));
    }
    let mut pb = PathBuilder::fill();
    pb.add_polygon(&pts, true);
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

/// Paints a filled ellipse (used for player & ball ground shadows).
pub fn paint_ellipse_fill(
    window: &mut Window,
    center: Point<Pixels>,
    rx: f32,
    ry: f32,
    color: Hsla,
    segments: usize,
) {
    if rx <= 0.1 || ry <= 0.1 {
        return;
    }
    let n = segments.max(12);
    let mut pts = Vec::with_capacity(n);
    for i in 0..n {
        let a = (i as f32 / n as f32) * TAU;
        pts.push(point(
            center.x + px(a.cos() * rx),
            center.y + px(a.sin() * ry),
        ));
    }
    let mut pb = PathBuilder::fill();
    pb.add_polygon(&pts, true);
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

/// Geometry and stroke options for [`paint_arc_stroke`].
pub struct ArcStroke<'a> {
    pub center: Point<Pixels>,
    pub radius: f32,
    pub start_rad: f32,
    pub end_rad: f32,
    pub width: f32,
    pub color: Hsla,
    pub dash: Option<&'a [Pixels]>,
    pub segments: usize,
}

/// Paints a stroked circular arc (`start_rad..=end_rad`, clockwise in screen coords).
pub fn paint_arc_stroke(window: &mut Window, arc: ArcStroke<'_>) {
    if arc.radius <= 0.1 || arc.width <= 0.05 {
        return;
    }
    let steps = arc.segments.max(8);
    let mut pb = PathBuilder::stroke(px(arc.width));
    if let Some(d) = arc.dash {
        pb = pb.dash_array(d);
    }
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = arc.start_rad + (arc.end_rad - arc.start_rad) * t;
        let p = point(
            arc.center.x + px(a.cos() * arc.radius),
            arc.center.y + px(a.sin() * arc.radius),
        );
        if i == 0 {
            pb.move_to(p);
        } else {
            pb.line_to(p);
        }
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, arc.color);
    }
}

/// Paints a stroked rectangle outline.
pub fn paint_rect_stroke(
    window: &mut Window,
    origin: Point<Pixels>,
    w: f32,
    h: f32,
    stroke_w: f32,
    color: Hsla,
    dash: Option<&[Pixels]>,
) {
    let mut pb = PathBuilder::stroke(px(stroke_w));
    if let Some(d) = dash {
        pb = pb.dash_array(d);
    }
    pb.move_to(origin);
    pb.line_to(point(origin.x + px(w), origin.y));
    pb.line_to(point(origin.x + px(w), origin.y + px(h)));
    pb.line_to(point(origin.x, origin.y + px(h)));
    pb.close();
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

/// Paints a straight or quadratic-curved arrow with a solid triangular arrowhead.
pub fn paint_arrow(
    window: &mut Window,
    a: Point<Pixels>,
    b: Point<Pixels>,
    color: Hsla,
    width: f32,
    dash: Option<&[Pixels]>,
    bend_px: f32,
) {
    let x1: f32 = a.x.into();
    let y1: f32 = a.y.into();
    let x2: f32 = b.x.into();
    let y2: f32 = b.y.into();
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len = dx.hypot(dy);
    if len < 3.0 {
        return;
    }

    let mut cx = (x1 + x2) * 0.5;
    let mut cy = (y1 + y2) * 0.5;
    if bend_px.abs() > 0.05 {
        cx -= (dy / len) * bend_px;
        cy += (dx / len) * bend_px;
    }

    let mut pb = PathBuilder::stroke(px(width));
    if let Some(d) = dash {
        pb = pb.dash_array(d);
    }
    pb.move_to(a);
    if bend_px.abs() > 0.05 {
        pb.curve_to(b, point(px(cx), px(cy)));
    } else {
        pb.line_to(b);
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }

    // Arrowhead
    let ang = if bend_px.abs() > 0.05 {
        (y2 - cy).atan2(x2 - cx)
    } else {
        dy.atan2(dx)
    };
    let hs = (width * 3.1).max(6.0);
    let p_left = point(
        px(x2 - hs * (ang - 0.48).cos()),
        px(y2 - hs * (ang - 0.48).sin()),
    );
    let p_right = point(
        px(x2 - hs * (ang + 0.48).cos()),
        px(y2 - hs * (ang + 0.48).sin()),
    );
    let mut head = PathBuilder::fill();
    head.add_polygon(&[b, p_left, p_right], true);
    if let Ok(path) = head.build() {
        window.paint_path(path, color);
    }
}

/// Paints a single-line centered text label directly onto the GPUI window canvas.
pub fn paint_centered_text(
    window: &mut Window,
    cx: &mut App,
    text: &str,
    center: Point<Pixels>,
    font_size: f32,
    color: Hsla,
    bold: bool,
) {
    if text.is_empty() {
        return;
    }
    let s: SharedString = text.to_string().into();
    let mut font = window.text_style().font();
    font.weight = if bold {
        FontWeight::BOLD
    } else {
        FontWeight::SEMIBOLD
    };
    let run = TextRun {
        len: s.len(),
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let fs = px(font_size.max(7.0));
    let line = window.text_system().shape_line(s, fs, &[run], None);
    let origin = point(
        center.x - line.width * 0.5,
        center.y - fs * 0.62,
    );
    let _ = line.paint(origin, fs * 1.25, TextAlign::Left, None, window, cx);
}

/// Options for [`paint_canvas_pill`].
pub struct CanvasPill<'a> {
    pub bounds: Bounds<Pixels>,
    pub text: &'a str,
    pub center: Point<Pixels>,
    pub fg: Hsla,
    pub bg: Hsla,
    pub font_size: f32,
}

/// Paints a rounded dark pill badge with centered text inside a canvas (clamped to `bounds`).
pub fn paint_canvas_pill(window: &mut Window, cx: &mut App, pill: CanvasPill<'_>) {
    let CanvasPill {
        bounds,
        text,
        center,
        fg,
        bg,
        font_size,
    } = pill;
    if text.is_empty() {
        return;
    }
    let s: SharedString = text.to_string().into();
    let mut font = window.text_style().font();
    font.weight = FontWeight::BOLD;
    let run = TextRun {
        len: s.len(),
        font,
        color: fg,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let fs = px(font_size.max(8.0));
    let line = window.text_system().shape_line(s, fs, &[run], None);
    let pad_x = px(7.0);
    let pill_w = line.width + pad_x * 2.0;
    let pill_h = fs + px(6.0);

    let min_x = bounds.origin.x + px(4.0);
    let max_x = (bounds.origin.x + bounds.size.width - pill_w - px(4.0)).max(min_x);
    let min_y = bounds.origin.y + px(4.0);
    let max_y = (bounds.origin.y + bounds.size.height - pill_h - px(4.0)).max(min_y);

    let rx = (center.x - pill_w * 0.5).clamp(min_x, max_x);
    let ry = (center.y - pill_h * 0.5).clamp(min_y, max_y);

    window.paint_quad(PaintQuad {
        bounds: Bounds::new(point(rx, ry), size(pill_w, pill_h)),
        corner_radii: Corners::all(px(5.0)),
        background: bg.into(),
        border_widths: Edges::default(),
        border_color: transparent_black(),
        border_style: BorderStyle::Solid,
    });

    let text_origin = point(rx + pad_x, ry + px(2.5));
    let _ = line.paint(text_origin, fs * 1.2, TextAlign::Left, None, window, cx);
}

// ============================================================================
// Reusable UI Components
// ============================================================================

/// Circular 0–100 score ring rendered via GPUI `canvas()`.
pub fn score_ring(score: u8, size_px: f32, cx: &App) -> impl IntoElement {
    let clamped = score.min(100);
    let fg = score_color(clamped);
    let track = cx.theme().border;
    let text_col = cx.theme().foreground;

    div()
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
        .child(
            canvas(
                move |_, _, _| {},
                move |bounds, _, window, cx| {
                    let cx_p = bounds.origin.x + bounds.size.width * 0.5;
                    let cy_p = bounds.origin.y + bounds.size.height * 0.5;
                    let center = point(cx_p, cy_p);
                    let stroke = (size_px * 0.11).max(4.0);
                    let r = (size_px * 0.5 - stroke * 0.7).max(6.0);

                    paint_arc_stroke(
                        window,
                        ArcStroke {
                            center,
                            radius: r,
                            start_rad: 0.0,
                            end_rad: TAU,
                            width: stroke,
                            color: track,
                            dash: None,
                            segments: 40,
                        },
                    );
                    if clamped > 0 {
                        let sweep = TAU * (clamped as f32 / 100.0);
                        paint_arc_stroke(
                            window,
                            ArcStroke {
                                center,
                                radius: r,
                                start_rad: -FRAC_PI_2,
                                end_rad: -FRAC_PI_2 + sweep,
                                width: stroke,
                                color: fg,
                                dash: None,
                                segments: 40,
                            },
                        );
                    }
                    paint_centered_text(
                        window,
                        cx,
                        &clamped.to_string(),
                        center,
                        size_px * 0.28,
                        text_col,
                        true,
                    );
                },
            )
            .size_full(),
        )
}

/// Horizontal progress / suitability bar with label and numeric value.
pub fn suitability_bar(
    label: impl Into<SharedString>,
    value: u8,
    max: u8,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let denom = max.max(1) as f32;
    let pct = (value as f32 / denom).clamp(0.0, 1.0);
    let bar_col = score_color(((pct * 100.0).round() as u8).min(100));

    div()
        .h_flex()
        .w_full()
        .items_center()
        .gap_2()
        .child(
            div()
                .w(px(120.0))
                .text_xs()
                .text_color(theme.muted_foreground)
                .truncate()
                .child(label.into()),
        )
        .child(
            div()
                .flex_1()
                .h(px(7.0))
                .rounded_full()
                .bg(theme.border)
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(relative(pct))
                        .rounded_full()
                        .bg(bar_col),
                ),
        )
        .child(
            div()
                .w(px(28.0))
                .text_xs()
                .font_semibold()
                .text_right()
                .text_color(theme.foreground)
                .child(value.to_string()),
        )
}

/// Color-coded FM attribute chip (e.g. `PAS 16`).
pub fn attr_chip(code: &str, value: f32, cx: &App) -> impl IntoElement {
    let col = attr_color(value);
    let theme = cx.theme();
    div()
        .h_flex()
        .items_center()
        .gap_1()
        .px_2()
        .py(px(2.0))
        .rounded_sm()
        .border_1()
        .border_color(with_alpha(col, 0.45))
        .bg(with_alpha(col, 0.14))
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(code.to_uppercase()),
        )
        .child(
            div()
                .text_xs()
                .font_bold()
                .text_color(col)
                .child(format!("{}", value.round() as i32)),
        )
}

/// Semantic pill badge (`Good`, `Warn`, `Crit`, `Info`, `Muted`).
pub fn badge_pill(text: impl Into<SharedString>, tone: BadgeTone, cx: &App) -> Div {
    let theme = cx.theme();
    let tone_col = |c: u32| -> (Hsla, Hsla, Hsla) {
        let col: Hsla = rgb(c).into();
        (with_alpha(col, 0.22), col, with_alpha(col, 0.45))
    };
    let (bg, fg, border) = match tone {
        BadgeTone::Good => tone_col(pal::GOOD),
        BadgeTone::Warn => tone_col(pal::WARN),
        BadgeTone::Crit => tone_col(pal::CRIT),
        BadgeTone::Info => tone_col(pal::INFO),
        BadgeTone::Muted => (theme.muted, theme.muted_foreground, theme.border),
    };

    div()
        .px_2()
        .py(px(2.0))
        .rounded_full()
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_xs()
        .font_semibold()
        .text_color(fg)
        .child(text.into())
}

/// Collapsible card panel with clickable header and chevron indicator.
pub fn collapsible_card<F>(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    subtitle: Option<SharedString>,
    collapsed: bool,
    on_toggle: F,
    body: impl IntoElement,
    cx: &App,
) -> impl IntoElement
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let theme = cx.theme();
    let chevron = if collapsed { "▸" } else { "▾" };

    div()
        .v_flex()
        .w_full()
        .min_w_0()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .shadow_md()
        .overflow_hidden()
        .child(
            div()
                .id(id)
                .h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .px_4()
                .py_3()
                .cursor_pointer()
                .when(!collapsed, |d| d.border_b_1().border_color(theme.border))
                .on_click(on_toggle)
                .child(
                    div()
                        .v_flex()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(
                            div()
                                .font_family(head_font())
                                .text_size(px(16.0))
                                .font_semibold()
                                .text_color(theme.foreground)
                                .child(SharedString::from(title.into().to_uppercase())),
                        )
                        .when_some(subtitle, |d, sub| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(sub),
                            )
                        }),
                )
                .child(
                    div()
                        .flex_none()
                        .size(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(RADIUS))
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(chevron),
                ),
        )
        .when(!collapsed, |d| d.child(div().p_4().min_w_0().child(body)))
}

/// Centered empty-state card with title, explanation, and optional action element.
pub fn empty_state_card(
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    action: Option<AnyElement>,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    div()
        .v_flex()
        .w_full()
        .items_center()
        .justify_center()
        .gap_2()
        .p_6()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .shadow_md()
        .child(
            div()
                .font_family(head_font())
                .text_size(px(18.0))
                .font_semibold()
                .text_color(theme.foreground)
                .child(title.into()),
        )
        .child(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .max_w(px(520.0))
                .text_center()
                .child(body.into()),
        )
        .when_some(action, |d, act| d.child(div().pt_2().child(act)))
}

/// Slim top progress strip shown while a background task is active.
pub fn busy_top_bar(busy: &BusyState, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let pct = busy.pct.unwrap_or(0.35).clamp(0.08, 1.0);
    div()
        .w_full()
        .h(px(3.0))
        .bg(theme.border)
        .overflow_hidden()
        .child(div().h_full().w(relative(pct)).bg(theme.primary))
}

/// Compact circular `?` badge with a hover tooltip explaining a control or metric.
pub fn help_tip(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let tip: SharedString = text.into();
    let fg = theme.foreground;
    let border = theme.primary;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(16.0))
        .h(px(16.0))
        .rounded_full()
        .border_1()
        .border_color(theme.border)
        .bg(theme.muted)
        .text_size(px(10.0))
        .font_bold()
        .text_color(theme.muted_foreground)
        .cursor_pointer()
        .hover(move |s| s.text_color(fg).border_color(border))
        .child("?")
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}

/// Boxed click callback for optional interactive widgets.
pub type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Floating top-right activity card with an optional click handler (e.g. reopen hidden apply popup).
pub fn busy_floating_card_clickable(
    busy: &BusyState,
    on_click: Option<ClickHandler>,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let meta = match busy.pct {
        Some(p) => format!("{}% · {:.1}s", (p * 100.0).round() as u8, busy.elapsed_secs()),
        None => format!("{:.1}s", busy.elapsed_secs()),
    };
    let clickable = on_click.is_some();

    let mut card = div()
        .id("busy-floating-card")
        .absolute()
        .top(px(56.0))
        .right(px(16.0))
        .w(px(280.0))
        .p_3()
        .rounded_md()
        .border_1()
        .border_color(theme.primary)
        .bg(theme.secondary)
        .shadow_md()
        .v_flex()
        .gap_1()
        .when(clickable, |d| d.cursor_pointer())
        .child(
            div()
                .h_flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(theme.foreground)
                        .truncate()
                        .child(busy.label.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(meta),
                ),
        )
        .child(busy_top_bar(busy, cx));
    if let Some(cb) = on_click {
        card = card.on_click(move |ev, window, cx| cb(ev, window, cx));
    }
    card
}

/// Floating bottom-right toast notification with optional action button and dismiss button.
pub fn toast_banner<F, A>(
    toast: &ToastState,
    on_dismiss: F,
    on_action: Option<A>,
    cx: &App,
) -> impl IntoElement
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    A: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let theme = cx.theme();
    let accent: Hsla = match toast.kind {
        ToastKind::Success => rgb(pal::TOAST_OK).into(),
        ToastKind::Warn => rgb(pal::TOAST_WARN).into(),
        ToastKind::Error => rgb(pal::TOAST_ERR).into(),
        ToastKind::Info => theme.primary,
    };
    let action_label = toast.action.as_ref().map(|a| a.label().to_string());

    let mut row = div()
        .absolute()
        .bottom(px(16.0))
        .right(px(16.0))
        .max_w(px(500.0))
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(accent)
        .bg(theme.secondary)
        .shadow_md()
        .h_flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .w(px(8.0))
                .h(px(8.0))
                .rounded_full()
                .flex_shrink_0()
                .bg(accent),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .text_color(theme.foreground)
                .child(toast.message.clone()),
        );
    if let (Some(label), Some(cb)) = (action_label, on_action) {
        row = row.child(
            Button::new("toast-action")
                .outline()
                .xsmall()
                .flex_none()
                .label(label)
                .on_click(cb),
        );
    }
    row.child(
        Button::new("dismiss-toast")
            .ghost()
            .xsmall()
            .flex_none()
            .label("✕")
            .on_click(on_dismiss),
    )
}

#[cfg(test)]
mod tests {
    use super::{parse_css_color, short_surname, truncate_graphemes};

    #[test]
    fn css_color_parser_handles_hex_and_rgba() {
        let c1 = parse_css_color("#14b8a6");
        assert!((c1.a - 1.0).abs() < 0.01);
        let c2 = parse_css_color("#fff");
        assert!((c2.l - 1.0).abs() < 0.01);
        let c3 = parse_css_color("rgba(255,107,90,0.5)");
        assert!((c3.a - 0.5).abs() < 0.02);
    }

    #[test]
    fn truncate_graphemes_handles_ascii_precomposed_and_combining_marks() {
        assert_eq!(truncate_graphemes("Fernandes", 11), "Fernandes");
        assert_eq!(truncate_graphemes("Alexandropoulos", 11), "Alexandropo");

        // Precomposed accents stay intact
        assert_eq!(truncate_graphemes("Gonçalves", 11), "Gonçalves");
        assert_eq!(truncate_graphemes("Müller", 11), "Müller");
        assert_eq!(truncate_graphemes("Gonçalves", 4), "Gonç");

        // Combining diacritics are never detached from their base character
        let combined_goncalves = "Gonc\u{0327}alves";
        assert_eq!(truncate_graphemes(combined_goncalves, 11), combined_goncalves);
        assert_eq!(truncate_graphemes(combined_goncalves, 4), "Gonc\u{0327}");
        assert_eq!(truncate_graphemes(combined_goncalves, 3), "Gon");

        let combined_muller = "Mu\u{0308}ller";
        assert_eq!(truncate_graphemes(combined_muller, 11), combined_muller);
        assert_eq!(truncate_graphemes(combined_muller, 2), "Mu\u{0308}");

        // Boundary check: 11th grapheme has a combining mark (12 scalar values, 11 graphemes)
        let boundary = "abcdefghijk\u{0301}lmn";
        assert_eq!(truncate_graphemes(boundary, 11), "abcdefghijk\u{0301}");
    }

    #[test]
    fn short_surname_extracts_last_word_and_truncates_by_grapheme() {
        assert_eq!(short_surname(""), "");
        assert_eq!(short_surname("   "), "");
        assert_eq!(short_surname("  Neymar  "), "Neymar");
        assert_eq!(short_surname("Bruno Fernandes"), "Fernandes");
        assert_eq!(short_surname("Pedro Gonçalves"), "Gonçalves");
        assert_eq!(short_surname("Thomas Müller"), "Müller");
        assert_eq!(short_surname("Pedro Gonc\u{0327}alves"), "Gonc\u{0327}alves");
        assert_eq!(short_surname("  Thomas   Mu\u{0308}ller  "), "Mu\u{0308}ller");
        assert_eq!(
            short_surname("Kostas Papadopoulo\u{0301}s"),
            "Papadopoulo\u{0301}"
        );
        assert_eq!(
            short_surname("Test Abcdefghijk\u{0301}lmn"),
            "Abcdefghijk\u{0301}"
        );
    }
}
