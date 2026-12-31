//! Scouting filter controls: dropdowns of preset values; numeric filters also take an own value,
//! typed in the same popover and checked against the filter's range before it applies.

use crate::widgets::common::{fmt_money, select_menu_on};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ta_core::data::{attr_name, role_name, ROLES};
use ta_core::types::{Attr, Foot, Lang, LoanFilter, Phase, PosLevel, ScoutFilter};

/// A numeric scouting filter. `AttrMin(i)` is the minimum of the i-th attribute row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumField {
    AgeMin,
    AgeMax,
    CaMin,
    CaMax,
    PaMin,
    PaMax,
    HeightMin,
    ValueMax,
    WageMax,
    EndMonths,
    ProfMin,
    DetMin,
    ConsMin,
    ImpMin,
    InjMax,
    LikelyMin,
    RoleMin,
    AttrMin(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Unit {
    Num,
    Money,
    Months,
    Cm,
}

struct Spec {
    pt: &'static str,
    en: &'static str,
    at_most: bool,
    presets: &'static [i64],
    lo: i64,
    hi: i64,
    unit: Unit,
}

const fn spec(
    pt: &'static str,
    en: &'static str,
    at_most: bool,
    presets: &'static [i64],
    (lo, hi): (i64, i64),
    unit: Unit,
) -> Spec {
    Spec {
        pt,
        en,
        at_most,
        presets,
        lo,
        hi,
        unit,
    }
}

impl NumField {
    fn spec(self) -> Spec {
        use Unit::*;
        match self {
            Self::AgeMin => spec("Idade", "Age", false, &[18, 21, 24, 27, 30], (14, 45), Num),
            Self::AgeMax => spec(
                "Idade",
                "Age",
                true,
                &[19, 21, 23, 25, 28, 31],
                (14, 45),
                Num,
            ),
            Self::CaMax => spec("CA", "CA", true, &[100, 120, 140, 160], (1, 200), Num),
            Self::PaMax => spec("PA", "PA", true, &[120, 140, 160, 180], (1, 200), Num),
            Self::HeightMin => spec(
                "Altura",
                "Height",
                false,
                &[175, 180, 185, 190, 195],
                (150, 215),
                Cm,
            ),
            Self::CaMin => spec(
                "CA",
                "CA",
                false,
                &[100, 110, 125, 140, 155, 170],
                (1, 200),
                Num,
            ),
            Self::PaMin => spec(
                "PA",
                "PA",
                false,
                &[120, 130, 145, 160, 175, 190],
                (1, 200),
                Num,
            ),
            Self::ValueMax => spec(
                "Valor",
                "Value",
                true,
                &[
                    500_000,
                    2_000_000,
                    5_000_000,
                    15_000_000,
                    40_000_000,
                    100_000_000,
                ],
                (1_000, 2_000_000_000),
                Money,
            ),
            Self::WageMax => spec(
                "Salário",
                "Wage",
                true,
                &[2_000, 5_000, 15_000, 40_000, 100_000, 250_000],
                (100, 10_000_000),
                Money,
            ),
            Self::EndMonths => spec(
                "Contrato",
                "Contract",
                true,
                &[6, 12, 18, 24],
                (0, 120),
                Months,
            ),
            Self::ProfMin => spec("Prof", "Prof", false, &[10, 13, 15, 17], (1, 20), Num),
            Self::DetMin => spec("Det", "Det", false, &[10, 13, 15, 17], (1, 20), Num),
            Self::ConsMin => spec("Cons", "Cons", false, &[10, 12, 14, 16], (1, 20), Num),
            Self::ImpMin => spec(
                "Jogos imp.",
                "Imp. matches",
                false,
                &[10, 12, 14, 16],
                (1, 20),
                Num,
            ),
            Self::InjMax => spec("Lesões", "Inj", true, &[12, 10, 8, 6], (1, 20), Num),
            Self::LikelyMin => spec("PA%", "PA%", false, &[50, 60, 75, 85], (0, 100), Num),
            Self::RoleMin => spec("Papel", "Role", false, &[55, 65, 75, 82], (0, 100), Num),
            Self::AttrMin(_) => spec("", "", false, &[10, 12, 14, 15, 16, 18], (1, 20), Num),
        }
    }

    /// Stable element-id index per field.
    fn key(self) -> usize {
        match self {
            Self::AgeMax => 0,
            Self::CaMin => 1,
            Self::PaMin => 2,
            Self::ValueMax => 3,
            Self::WageMax => 4,
            Self::EndMonths => 5,
            Self::ProfMin => 6,
            Self::DetMin => 7,
            Self::ConsMin => 8,
            Self::InjMax => 9,
            Self::LikelyMin => 10,
            Self::RoleMin => 11,
            Self::AgeMin => 12,
            Self::CaMax => 13,
            Self::PaMax => 14,
            Self::HeightMin => 15,
            Self::ImpMin => 16,
            Self::AttrMin(i) => 100 + i,
        }
    }

    /// Attribute rows always have a minimum; every other filter can be off ("Any").
    fn optional(self) -> bool {
        !matches!(self, Self::AttrMin(_))
    }

    pub fn get(self, f: &ScoutFilter) -> Option<i64> {
        match self {
            Self::AgeMin => f.age_min.map(i64::from),
            Self::AgeMax => f.age_max.map(i64::from),
            Self::CaMin => f.ca_min.map(i64::from),
            Self::CaMax => f.ca_max.map(i64::from),
            Self::PaMin => f.pa_min.map(i64::from),
            Self::PaMax => f.pa_max.map(i64::from),
            Self::HeightMin => f.height_min.map(i64::from),
            Self::ValueMax => f.value_max,
            Self::WageMax => f.wage_max,
            Self::EndMonths => f.end_months.map(i64::from),
            Self::ProfMin => f.prof_min.map(i64::from),
            Self::DetMin => f.det_min.map(i64::from),
            Self::ConsMin => f.cons_min.map(i64::from),
            Self::ImpMin => f.imp_min.map(i64::from),
            Self::InjMax => f.inj_max.map(i64::from),
            Self::LikelyMin => f.likely_min.map(i64::from),
            Self::RoleMin => f.role_min.map(i64::from),
            Self::AttrMin(i) => f.attrs.get(i).and_then(|a| a.min).map(i64::from),
        }
    }

    /// `v` comes from `spec().presets` or `parse`, so it is inside the field's range and the
    /// narrowing casts below cannot truncate.
    fn set(self, f: &mut ScoutFilter, v: Option<i64>) {
        let small = v.map(|x| x as u8);
        let wide = v.map(|x| x as u16);
        match self {
            Self::AgeMin => {
                f.age_min = wide;
                if let (Some(lo), Some(hi)) = (f.age_min, f.age_max) {
                    if lo > hi {
                        f.age_max = None;
                    }
                }
            }
            Self::AgeMax => {
                f.age_max = wide;
                if let (Some(lo), Some(hi)) = (f.age_min, f.age_max) {
                    if lo > hi {
                        f.age_min = None;
                    }
                }
            }
            Self::CaMin => {
                f.ca_min = wide;
                if let (Some(lo), Some(hi)) = (f.ca_min, f.ca_max) {
                    if lo > hi {
                        f.ca_max = None;
                    }
                }
            }
            Self::CaMax => {
                f.ca_max = wide;
                if let (Some(lo), Some(hi)) = (f.ca_min, f.ca_max) {
                    if lo > hi {
                        f.ca_min = None;
                    }
                }
            }
            Self::PaMin => {
                f.pa_min = wide;
                if let (Some(lo), Some(hi)) = (f.pa_min, f.pa_max) {
                    if lo > hi {
                        f.pa_max = None;
                    }
                }
            }
            Self::PaMax => {
                f.pa_max = wide;
                if let (Some(lo), Some(hi)) = (f.pa_min, f.pa_max) {
                    if lo > hi {
                        f.pa_min = None;
                    }
                }
            }
            Self::HeightMin => f.height_min = wide,
            Self::ValueMax => f.value_max = v,
            Self::WageMax => f.wage_max = v,
            Self::EndMonths => f.end_months = wide,
            Self::ProfMin => f.prof_min = small,
            Self::DetMin => f.det_min = small,
            Self::ConsMin => f.cons_min = small,
            Self::ImpMin => f.imp_min = small,
            Self::InjMax => f.inj_max = small,
            Self::LikelyMin => f.likely_min = small,
            Self::RoleMin => f.role_min = small,
            Self::AttrMin(i) => {
                if let (Some(a), Some(_)) = (f.attrs.get_mut(i), small) {
                    a.min = small;
                }
            }
        }
    }

    fn fmt(self, v: i64) -> String {
        match self.spec().unit {
            Unit::Num => v.to_string(),
            Unit::Money => fmt_money(Some(v as f64)),
            Unit::Months => format!("{v}m"),
            Unit::Cm => format!("{v} cm"),
        }
    }

    /// "≤ 23", or "Any" when off.
    fn value_label(self, v: Option<i64>, lang: Lang) -> String {
        match v {
            Some(v) => format!("{} {}", self.sym(), self.fmt(v)),
            None => lang.pick("Qualquer", "Any").to_string(),
        }
    }

    /// "Age ≤ 23"; when off, "Age ≤ Any" so the two ends of a range stay apart.
    fn trigger_label(self, f: &ScoutFilter, lang: Lang) -> String {
        let sp = self.spec();
        let name = lang.pick(sp.pt, sp.en);
        let cur = self.get(f);
        let value = self.value_label(cur, lang);
        match cur {
            _ if name.is_empty() => value,
            Some(_) => format!("{name} {value}"),
            None => format!("{name} {} {value}", self.sym()),
        }
    }

    fn sym(self) -> &'static str {
        if self.spec().at_most {
            "≤"
        } else {
            "≥"
        }
    }

    /// What the own-value field accepts, shown under it.
    fn hint(self, lang: Lang) -> String {
        let sp = self.spec();
        match sp.unit {
            Unit::Money => lang
                .pick("Ex.: 750K, 2,5M ou 1200000", "E.g. 750K, 2.5M or 1200000")
                .into(),
            _ => format!(
                "{} {}–{}",
                lang.pick("Valor entre", "A value from"),
                sp.lo,
                sp.hi
            ),
        }
    }

    /// Parses an own value; `Err` holds the message to show under the field.
    pub fn parse(self, text: &str, lang: Lang) -> Result<i64, String> {
        let sp = self.spec();
        let v = match sp.unit {
            Unit::Money => parse_money(text),
            _ => text
                .trim()
                .trim_end_matches(|c: char| c.is_alphabetic() || c == '%')
                .trim()
                .parse()
                .ok(),
        };
        match v {
            Some(v) if (sp.lo..=sp.hi).contains(&v) => Ok(v),
            _ => Err(format!(
                "{} {} – {}",
                lang.pick("Escreve um valor entre", "Enter a value from"),
                self.fmt(sp.lo),
                self.fmt(sp.hi)
            )),
        }
    }
}

/// Money typed by the user: plain non-negative digits (`.`/`,` as thousands separators), or a
/// non-negative number with a K/M suffix where `,` or `.` is the decimal mark ("2,5M", "2.5m",
/// "€750K", "2,5M €").
pub(crate) fn parse_money(text: &str) -> Option<i64> {
    let t: String = text
        .trim()
        .trim_matches('€')
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '€')
        .collect::<String>()
        .to_lowercase();
    let mult = match t.chars().last()? {
        'k' => 1e3,
        'm' => 1e6,
        _ => return t.replace([',', '.'], "").parse::<i64>().ok().filter(|&v| v >= 0),
    };
    let x: f64 = t[..t.len() - 1].replace(',', ".").parse().ok()?;
    (x.is_finite() && x >= 0.0).then(|| (x * mult).round() as i64)
}

/// Dropdown for a numeric filter: preset values, "Any", and an own-value field.
pub fn num_filter(app: &ArchitectApp, field: NumField, cx: &mut Context<ArchitectApp>) -> Popover {
    let lang = app.state.lang;
    let f = &app.scout_ui.filter;
    let open = app.scout_ui.num_open == Some(field);
    let entity = cx.entity();
    let trigger = Button::new(("sf-num-btn", field.key()))
        .outline()
        .xsmall()
        .dropdown_caret(true)
        .label(field.trigger_label(f, lang));
    let on_open = entity.clone();
    let pop = Popover::new(("sf-num", field.key()))
        .open(open)
        .trigger(trigger)
        .on_open_change(move |open, window, cx| {
            on_open.update(cx, |this, cx| set_open(this, field, *open, window, cx));
        });
    let Some(input) = app
        .scout_ui
        .inputs
        .as_ref()
        .map(|i| i.custom_q.clone())
        .filter(|_| open)
    else {
        return pop;
    };
    let menu = NumMenu {
        field,
        cur: field.get(f),
        lang,
        err: app.scout_ui.num_err.clone(),
        input: input.clone(),
        entity,
    };
    pop.track_focus(&input.read(cx).focus_handle(cx))
        .content(move |_, _, cx| menu.render(cx))
}

/// The two ends of a range ("Age ≥ … / Age ≤ …") side by side, wrapping when narrow.
pub fn range_row(
    app: &ArchitectApp,
    min: NumField,
    max: NumField,
    cx: &mut Context<ArchitectApp>,
) -> Div {
    div()
        .h_flex()
        .flex_wrap()
        .gap_1()
        .child(num_filter(app, min, cx))
        .child(num_filter(app, max, cx))
}

/// Popover body of `num_filter`; rebuilt on every render while open.
struct NumMenu {
    field: NumField,
    cur: Option<i64>,
    lang: Lang,
    err: Option<String>,
    input: Entity<InputState>,
    entity: Entity<ArchitectApp>,
}

impl NumMenu {
    fn render(&self, cx: &App) -> Div {
        let theme = cx.theme();
        let field = self.field;
        let mut values: Vec<Option<i64>> = Vec::new();
        if field.optional() {
            values.push(None);
        }
        values.extend(field.spec().presets.iter().copied().map(Some));
        let mut list = div().v_flex().w(px(190.0)).gap_1();
        for (i, v) in values.into_iter().enumerate() {
            let mark = if v == self.cur { "✓ " } else { "" };
            let entity = self.entity.clone();
            list = list.child(
                Button::new(("sf-num-opt", i))
                    .ghost()
                    .xsmall()
                    .w_full()
                    .justify_start()
                    .label(format!("{mark}{}", field.value_label(v, self.lang)))
                    .on_click(move |_, _, cx| {
                        entity.update(cx, |this, cx| choose(this, field, v, cx))
                    }),
            );
        }
        let entity = self.entity.clone();
        list.child(div().h(px(1.0)).bg(theme.border))
            .child(
                div()
                    .h_flex()
                    .gap_1()
                    .child(div().flex_1().child(Input::new(&self.input).xsmall()))
                    .child(
                        Button::new("sf-num-ok")
                            .primary()
                            .xsmall()
                            .label("OK")
                            .on_click(move |_, _, cx| entity.update(cx, apply_custom)),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(field.hint(self.lang)),
            )
            .when_some(self.err.clone(), |d, e| {
                d.child(div().text_xs().text_color(theme.danger).child(e))
            })
    }
}

pub fn pos_level_filter(
    f: &ScoutFilter,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> impl IntoElement {
    let options = vec![
        (
            PosLevel::Acc,
            lang.pick("Comp/Nat (≥15)", "Acc/Nat (≥15)").into(),
        ),
        (
            PosLevel::Nat,
            lang.pick("Só Natural (≥18)", "Natural (≥18)").into(),
        ),
    ];
    choice_filter(
        "sf-pos-lvl",
        "Pos",
        options,
        f.pos_level,
        |f, v| f.pos_level = v,
        cx,
    )
}

pub fn foot_filter(
    f: &ScoutFilter,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> impl IntoElement {
    let options = vec![
        (None, lang.pick("Qualquer", "Any").into()),
        (Some(Foot::L), lang.pick("Esquerdo", "Left").into()),
        (Some(Foot::R), lang.pick("Direito", "Right").into()),
        (Some(Foot::B), lang.pick("Ambos", "Both").into()),
    ];
    choice_filter(
        "sf-foot",
        lang.pick("Pé", "Foot"),
        options,
        f.foot,
        |f, v| f.foot = v,
        cx,
    )
}

pub fn loan_filter(
    f: &ScoutFilter,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> impl IntoElement {
    let options = vec![
        (LoanFilter::Any, lang.pick("Todos", "Any").into()),
        (LoanFilter::Exclude, lang.pick("Excluir", "Exclude").into()),
        (LoanFilter::Only, lang.pick("Só emprestados", "Only").into()),
    ];
    choice_filter(
        "sf-loan",
        lang.pick("Emprést.", "Loans"),
        options,
        f.loan,
        |f, v| f.loan = v,
        cx,
    )
}

/// Attribute of the i-th minimum-attribute row.
pub fn attr_key_filter(
    i: usize,
    cur: Attr,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> impl IntoElement {
    let options = (0..Attr::COUNT)
        .filter_map(Attr::from_index)
        .map(|a| (a, attr_name(a, lang).into()))
        .collect();
    let set = move |f: &mut ScoutFilter, a| {
        if let Some(row) = f.attrs.get_mut(i) {
            row.k = Some(a);
        }
    };
    choice_filter(("sf-attr-k", i), "", options, cur, set, cx)
}

/// In-possession role to rate players for (or none).
pub fn role_filter(
    f: &ScoutFilter,
    lang: Lang,
    cx: &mut Context<ArchitectApp>,
) -> impl IntoElement {
    let mut options: Vec<(Option<&'static str>, SharedString)> =
        vec![(None, lang.pick("— nenhum —", "— none —").into())];
    options.extend(ROLES.iter().filter(|r| r.phase == Phase::Ip).map(|r| {
        (
            Some(r.id),
            format!("{} ({})", role_name(r, lang), r.ab).into(),
        )
    }));
    let cur = ROLES
        .iter()
        .find(|r| Some(r.id) == f.role.as_deref())
        .map(|r| r.id);
    choice_filter(
        "sf-role",
        "",
        options,
        cur,
        |f, v| f.role = v.map(str::to_string),
        cx,
    )
}

/// Dropdown of fixed options for a non-numeric filter, labelled "prefix: option";
/// `set` writes the picked option.
fn choice_filter<T: Copy + PartialEq + 'static>(
    id: impl Into<ElementId>,
    prefix: &str,
    options: Vec<(T, SharedString)>,
    current: T,
    set: impl Fn(&mut ScoutFilter, T) + 'static,
    cx: &mut Context<ArchitectApp>,
) -> impl IntoElement {
    let cur_label = options
        .iter()
        .find(|(v, _)| *v == current)
        .map(|(_, l)| l.clone())
        .unwrap_or_default();
    let label = if prefix.is_empty() {
        cur_label.to_string()
    } else {
        format!("{prefix}: {cur_label}")
    };
    let items = options
        .iter()
        .map(|(v, l)| (l.clone(), *v == current))
        .collect();
    let values: Vec<T> = options.into_iter().map(|(v, _)| v).collect();
    let button = Button::new(id).outline().xsmall().w_full().label(label);
    select_menu_on(button, items, &cx.entity(), move |ix, this, cx| {
        if let Some(&v) = values.get(ix) {
            set(&mut this.scout_ui.filter, v);
            refilter(this, cx);
        }
    })
}

/// Applies the own value typed for the open numeric filter (OK button or Enter).
pub fn apply_custom(this: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let (Some(field), Some(inputs)) = (this.scout_ui.num_open, &this.scout_ui.inputs) else {
        return;
    };
    let text = inputs.custom_q.read(cx).value().to_string();
    match field.parse(&text, this.state.lang) {
        Ok(v) => choose(this, field, Some(v), cx),
        Err(e) => {
            this.scout_ui.num_err = Some(e);
            cx.notify();
        }
    }
}

fn choose(
    this: &mut ArchitectApp,
    field: NumField,
    v: Option<i64>,
    cx: &mut Context<ArchitectApp>,
) {
    field.set(&mut this.scout_ui.filter, v);
    this.scout_ui.num_open = None;
    this.scout_ui.num_err = None;
    refilter(this, cx);
}

fn set_open(
    this: &mut ArchitectApp,
    field: NumField,
    open: bool,
    window: &mut Window,
    cx: &mut Context<ArchitectApp>,
) {
    if open {
        this.scout_ui.num_open = Some(field);
        this.scout_ui.num_err = None;
        if let Some(inputs) = &this.scout_ui.inputs {
            inputs
                .custom_q
                .update(cx, |s, cx| s.set_value("", window, cx));
        }
    } else if this.scout_ui.num_open == Some(field) {
        this.scout_ui.num_open = None;
    }
    cx.notify();
}

fn refilter(this: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    this.scout_ui.preset.clear();
    this.scout_ui.page = 0;
    this.scout_ui.invalidate_cache();
    cx.notify();
}

#[cfg(test)]
mod tests {
    use super::{parse_money, NumField};
    use ta_core::types::Lang;

    #[test]
    fn money_accepts_suffixes_decimal_commas_and_separators() {
        for (text, want) in [
            ("2.5M", Some(2_500_000)),
            ("2,5m", Some(2_500_000)),
            ("€ 750K", Some(750_000)),
            ("2,5M €", Some(2_500_000)),
            ("500.000€", Some(500_000)),
            ("1.200.000", Some(1_200_000)),
            ("1,200,000", Some(1_200_000)),
            ("15000", Some(15_000)),
            ("", None),
            ("m", None),
            ("-1M", None),
            ("-500", None),
            ("abc", None),
        ] {
            assert_eq!(parse_money(text), want, "{text:?}");
        }
    }

    #[test]
    fn own_values_outside_the_range_are_rejected() {
        assert_eq!(NumField::AgeMax.parse(" 24 ", Lang::En), Ok(24));
        assert_eq!(NumField::LikelyMin.parse("75%", Lang::En), Ok(75));
        assert!(NumField::AgeMax.parse("200", Lang::En).is_err());
        assert!(NumField::AttrMin(0).parse("21", Lang::En).is_err());
        assert_eq!(NumField::EndMonths.parse("9m", Lang::En), Ok(9));
        assert_eq!(NumField::HeightMin.parse("185 cm", Lang::En), Ok(185));
        assert!(NumField::HeightMin.parse("120", Lang::En).is_err());
        assert!(NumField::ValueMax.parse("0", Lang::En).is_err());
        assert_eq!(NumField::ImpMin.parse("14", Lang::En), Ok(14));
        assert!(NumField::ImpMin.parse("21", Lang::En).is_err());
        let mut filter = super::ScoutFilter::default();
        NumField::ImpMin.set(&mut filter, Some(14));
        assert_eq!(filter.imp_min, Some(14));
        assert_eq!(NumField::ImpMin.get(&filter), Some(14));
        // Every preset is inside its own range, so `set` never truncates.
        use NumField::*;
        for f in [
            AgeMin,
            AgeMax,
            CaMin,
            CaMax,
            PaMin,
            PaMax,
            HeightMin,
            ValueMax,
            WageMax,
            EndMonths,
            ProfMin,
            DetMin,
            ConsMin,
            ImpMin,
            InjMax,
            LikelyMin,
            RoleMin,
            AttrMin(0),
        ] {
            let sp = f.spec();
            assert!(
                sp.presets.iter().all(|v| (sp.lo..=sp.hi).contains(v)),
                "{f:?}"
            );
        }
    }
}
