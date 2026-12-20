//! FM-style player profile overlay shared by Scouting and My Team › Squad: header band,
//! facts strip, attribute sheet, personality/hidden columns, position map, and score bars.

use crate::widgets::common::{attr_color, head_font, modal_overlay, pal, with_alpha, RADIUS};
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ta_core::data::attr_name;
use ta_core::types::{Attr, AttrCat, Foot, Lang, ScoutHid, ScoutPers, ScoutPosKey};

/// Personality rows: (key, PT, EN, high-is-bad).
pub const PERS_ROWS: [(ScoutPers, &str, &str, bool); 8] = [
    (ScoutPers::Professionalism, "Profissionalismo", "Professionalism", false),
    (ScoutPers::Ambition, "Ambição", "Ambition", false),
    (ScoutPers::Pressure, "Pressão", "Pressure", false),
    (ScoutPers::Loyalty, "Lealdade", "Loyalty", false),
    (ScoutPers::Temperament, "Temperamento", "Temperament", false),
    (ScoutPers::Adaptability, "Adaptabilidade", "Adaptability", false),
    (ScoutPers::Sportsmanship, "Desportivismo", "Sportsmanship", false),
    (ScoutPers::Controversy, "Controvérsia", "Controversy", true),
];

/// Hidden-attribute rows: (key, PT, EN, high-is-bad).
pub const HID_ROWS: [(ScoutHid, &str, &str, bool); 5] = [
    (ScoutHid::Cons, "Consistência", "Consistency", false),
    (ScoutHid::Imp, "Jogos importantes", "Important matches", false),
    (ScoutHid::Vers, "Versatilidade", "Versatility", false),
    (ScoutHid::Inj, "Propensão a lesões", "Injury proneness", true),
    (ScoutHid::Dirt, "Jogo sujo", "Dirtiness", true),
];

/// Header band in the app bar color: name with a copy button, two info lines, big number
/// tiles, close button.
pub fn profile_header(
    name: String,
    line1: String,
    line2: String,
    stats: Vec<(&'static str, String, Option<String>)>,
    close: impl IntoElement,
    lang: Lang,
) -> Div {
    let ink: Hsla = rgb(pal::BAR_INK).into();
    let ink_soft = with_alpha(ink, 0.75);
    let mut header = div()
        .h_flex()
        .items_center()
        .gap_3()
        .px_5()
        .py_3()
        .bg(rgb(pal::BAR))
        .child(
            div()
                .v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.0))
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .gap_1()
                        .min_w_0()
                        .child(
                            div()
                                .font_family(head_font())
                                .text_size(px(28.0))
                                .line_height(px(30.0))
                                .font_bold()
                                .text_color(ink)
                                .truncate()
                                .child(name.clone()),
                        )
                        .child(
                            Clipboard::new(SharedString::from(format!("profile-copy-name:{name}")))
                                .small()
                                .value(name)
                                .tooltip(lang.pick("Copiar nome", "Copy name")),
                        ),
                )
                .child(div().text_sm().font_semibold().text_color(ink).truncate().child(line1))
                .child(div().text_xs().text_color(ink_soft).truncate().child(line2)),
        );
    // Every tile is the same size whether or not it has a hint line (e.g. PA's reach %).
    for (label, value, hint) in stats {
        header = header.child(
            div()
                .v_flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .w(px(76.0))
                .h(px(64.0))
                .rounded(px(RADIUS))
                .bg(with_alpha(ink, 0.14))
                .child(div().text_size(px(10.0)).font_semibold().text_color(ink_soft).child(label))
                .child(
                    div()
                        .font_family(head_font())
                        .text_size(px(26.0))
                        .line_height(px(28.0))
                        .font_bold()
                        .text_color(ink)
                        .child(value),
                )
                .child(
                    div()
                        .h(px(13.0))
                        .text_size(px(10.0))
                        .line_height(px(13.0))
                        .text_color(ink_soft)
                        .child(hint.unwrap_or_default()),
                ),
        );
    }
    header.child(close)
}

/// Facts strip under the header: equal-width label-over-value cells.
pub fn profile_facts(items: Vec<(&str, String)>, cx: &App) -> Div {
    let theme = cx.theme();
    let mut strip = div()
        .h_flex()
        .w_full()
        .bg(theme.muted)
        .border_b_1()
        .border_color(theme.border);
    for (label, value) in items {
        strip = strip.child(
            div()
                .v_flex()
                .flex_1()
                .min_w_0()
                .px_4()
                .py_2()
                .gap(px(1.0))
                .border_r_1()
                .border_color(theme.border)
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(theme.muted_foreground)
                        .truncate()
                        .child(label.to_uppercase()),
                )
                .child(
                    div()
                        .truncate()
                        .text_sm()
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(value),
                ),
        );
    }
    strip
}

/// Section heading: condensed uppercase with an accent rule (FM panel header).
pub fn profile_heading(text: &str, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .w_full()
        .pb(px(4.0))
        .mb_1()
        .border_b_1()
        .border_color(theme.primary)
        .font_family(head_font())
        .text_size(px(13.0))
        .font_semibold()
        .text_color(theme.foreground)
        .child(text.to_uppercase())
}

/// One labelled 1–20 row (attribute/personality); `invert` colors high values as bad.
pub fn profile_value_row(label: &str, val: Option<u8>, invert: bool, idx: usize, cx: &App) -> Div {
    let theme = cx.theme();
    let (txt, col) = match val {
        Some(v) => {
            let tier = if invert { 21.0 - v as f32 } else { v as f32 };
            (v.to_string(), attr_color(tier))
        }
        None => ("—".to_string(), theme.muted_foreground),
    };
    div()
        .h_flex()
        .items_center()
        .justify_between()
        .gap_2()
        .h(px(20.0))
        .px_2()
        .when(idx % 2 == 1, |d| d.bg(with_alpha(theme.muted, 0.6)))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_xs()
                .text_color(theme.foreground)
                .child(label.to_string()),
        )
        .child(
            div()
                .w(px(22.0))
                .flex_shrink_0()
                .text_right()
                .text_sm()
                .font_bold()
                .text_color(col)
                .child(txt),
        )
}

/// FM attribute sheet: three columns (Technical or Goalkeeping, Mental, Physical).
pub fn attr_sheet(get: impl Fn(Attr) -> Option<u8>, is_gk: bool, lang: Lang, cx: &App) -> Div {
    let cats = if is_gk {
        [AttrCat::Goalkeeping, AttrCat::Mental, AttrCat::Physical]
    } else {
        [AttrCat::Technical, AttrCat::Mental, AttrCat::Physical]
    };
    let mut cols = div().h_flex().w_full().items_start().gap_3();
    for cat in cats {
        let title = match cat {
            AttrCat::Technical => lang.pick("Técnicos", "Technical"),
            AttrCat::Mental => lang.pick("Mentais", "Mental"),
            AttrCat::Physical => lang.pick("Físicos", "Physical"),
            AttrCat::Goalkeeping => lang.pick("Guarda-redes", "Goalkeeping"),
        };
        let mut col = div().v_flex().flex_1().min_w_0().child(profile_heading(title, cx));
        for (i, a) in Attr::ALL.iter().copied().filter(|a| a.category() == cat).enumerate() {
            col = col.child(profile_value_row(attr_name(a, lang), get(a), false, i, cx));
        }
        cols = cols.child(col);
    }
    cols
}

/// Personality + hidden attribute columns; `None` when the player has neither.
pub fn traits_sheet(
    pers: impl Fn(ScoutPers) -> Option<u8>,
    hid: impl Fn(ScoutHid) -> Option<u8>,
    lang: Lang,
    cx: &App,
) -> Option<Div> {
    let has_any = PERS_ROWS.iter().any(|r| pers(r.0).is_some())
        || HID_ROWS.iter().any(|r| hid(r.0).is_some());
    if !has_any {
        return None;
    }
    let mut pcol = div()
        .v_flex()
        .flex_1()
        .min_w_0()
        .child(profile_heading(lang.pick("Personalidade", "Personality"), cx));
    for (i, (k, pt, en, inv)) in PERS_ROWS.into_iter().enumerate() {
        pcol = pcol.child(profile_value_row(lang.pick(pt, en), pers(k), inv, i, cx));
    }
    let mut hcol = div()
        .v_flex()
        .flex_1()
        .min_w_0()
        .child(profile_heading(lang.pick("Atributos ocultos", "Hidden attributes"), cx));
    for (i, (k, pt, en, inv)) in HID_ROWS.into_iter().enumerate() {
        hcol = hcol.child(profile_value_row(lang.pick(pt, en), hid(k), inv, i, cx));
    }
    Some(
        div()
            .h_flex()
            .w_full()
            .items_start()
            .gap_3()
            .child(pcol)
            .child(hcol)
            .child(div().flex_1().min_w_0()),
    )
}

/// Width of one position marker on the pitch map.
const POS_DOT_W: f32 = 46.0;

/// FM position-proficiency fill: natural (18+), accomplished (15+), competent (10+), else outline.
fn pos_fill(v: u8, cx: &App) -> (Hsla, Hsla, Hsla) {
    let theme = cx.theme();
    let hi: Hsla = rgb(pal::ATT_HI).into();
    let mid: Hsla = rgb(pal::ATT_MID).into();
    if v >= 18 {
        (hi, hi, rgb(pal::BAR_INK).into())
    } else if v >= 15 {
        (with_alpha(hi, 0.45), hi, theme.foreground)
    } else if v >= 10 {
        (with_alpha(mid, 0.3), with_alpha(mid, 0.7), theme.foreground)
    } else {
        (transparent_black(), theme.border, theme.muted_foreground)
    }
}

fn pos_dot(k: ScoutPosKey, v: u8, cx: &App) -> Div {
    let (bg, border, fg) = pos_fill(v, cx);
    let label = if k == ScoutPosKey::Stc {
        "ST".to_string()
    } else {
        ScoutPosKey::NAMES[k as usize].to_uppercase()
    };
    div()
        .w(px(POS_DOT_W))
        .h(px(22.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_size(px(10.5))
        .font_semibold()
        .text_color(fg)
        .child(label)
}

fn pos_legend_item(v: u8, label: &'static str, cx: &App) -> Div {
    let (bg, border, _) = pos_fill(v, cx);
    div()
        .h_flex()
        .items_center()
        .gap_1()
        .child(div().size(px(9.0)).rounded_full().border_1().border_color(border).bg(bg))
        .child(label)
}

/// Position map (attack at the top), one 1–20 proficiency per `ScoutPosKey` index.
pub fn position_map(pos_r: [u8; ScoutPosKey::COUNT], lang: Lang, cx: &App) -> Div {
    use ScoutPosKey as K;
    let theme = cx.theme();
    let rows: [[Option<ScoutPosKey>; 3]; 6] = [
        [None, Some(K::Stc), None],
        [Some(K::Aml), Some(K::Amc), Some(K::Amr)],
        [Some(K::Ml), Some(K::Mc), Some(K::Mr)],
        [Some(K::Wbl), Some(K::Dm), Some(K::Wbr)],
        [Some(K::Dl), Some(K::Dc), Some(K::Dr)],
        [None, Some(K::Gk), None],
    ];
    let good: Hsla = rgb(pal::GOOD).into();
    let mut pitch = div()
        .v_flex()
        .justify_between()
        .w_full()
        .h(px(214.0))
        .px_3()
        .py_2()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(with_alpha(good, 0.35))
        .bg(with_alpha(good, 0.07));
    for row in rows {
        let mut r = div().h_flex().justify_between();
        for slot in row {
            r = r.child(match slot {
                Some(k) => pos_dot(k, pos_r[k as usize], cx),
                None => div().w(px(POS_DOT_W)),
            });
        }
        pitch = pitch.child(r);
    }
    div()
        .v_flex()
        .gap_2()
        .child(profile_heading(lang.pick("Posições", "Positions"), cx))
        .child(pitch)
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_3()
                .text_size(px(10.5))
                .text_color(theme.muted_foreground)
                .child(pos_legend_item(18, lang.pick("Natural", "Natural"), cx))
                .child(pos_legend_item(15, lang.pick("Experiente", "Accomplished"), cx))
                .child(pos_legend_item(10, lang.pick("Competente", "Competent"), cx)),
        )
}

/// Tag + name + 0–100 bar + score (roles, tactic slots); `strong` bolds the name.
pub fn score_bar_row(
    tag: impl Into<SharedString>,
    name: impl Into<SharedString>,
    score: u8,
    strong: bool,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let col = crate::widgets::common::score_color(score);
    div()
        .h_flex()
        .items_center()
        .gap_2()
        .h(px(20.0))
        .child(
            div()
                .w(px(34.0))
                .flex_shrink_0()
                .text_size(px(10.5))
                .font_semibold()
                .text_color(theme.muted_foreground)
                .truncate()
                .child(tag.into()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_xs()
                .text_color(theme.foreground)
                .when(strong, |d| d.font_semibold())
                .child(name.into()),
        )
        .child(
            div()
                .w(px(60.0))
                .flex_shrink_0()
                .h(px(6.0))
                .rounded_full()
                .bg(theme.border)
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(relative(score.min(100) as f32 / 100.0))
                        .rounded_full()
                        .bg(col),
                ),
        )
        .child(
            div()
                .w(px(24.0))
                .flex_shrink_0()
                .text_right()
                .text_xs()
                .font_bold()
                .text_color(col)
                .child(score.to_string()),
        )
}

/// Preferred foot, with the 1–20 left/right ratings when known.
pub fn foot_text(foot: Option<Foot>, lf: Option<u8>, rf: Option<u8>, lang: Lang) -> String {
    let name = match foot {
        Some(Foot::L) => lang.pick("Esquerdo", "Left"),
        Some(Foot::R) => lang.pick("Direito", "Right"),
        Some(Foot::B) => lang.pick("Ambos", "Either"),
        None => "—",
    };
    match (lf, rf) {
        (Some(l), Some(r)) => format!(
            "{} ({} {} · {} {})",
            name,
            lang.pick("E", "L"),
            l,
            lang.pick("D", "R"),
            r
        ),
        _ => name.to_string(),
    }
}

/// Player profile modal: fixed header + facts strip, scrolling body with the main column and a
/// 290px side column (see `modal_overlay`).
pub fn profile_overlay(
    viewport: Size<Pixels>,
    header: Div,
    facts: Div,
    main: Div,
    side: Div,
    on_backdrop: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Deferred {
    modal_overlay(
        "profile-modal",
        viewport,
        980.0,
        div().v_flex().child(header).child(facts),
        div()
            .h_flex()
            .items_start()
            .gap_5()
            .p_5()
            .child(main.flex_1().min_w_0().gap_4())
            .child(side.w(px(290.0)).flex_shrink_0().gap_4()),
        on_backdrop,
        cx,
    )
}
