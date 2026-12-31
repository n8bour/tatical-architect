use super::sell_peak::{sell_cell, sell_chip, Signals, SELL_COL_W};
use super::*;
use crate::widgets::common::{
    attr_color, badge_pill, empty_state_card, fmt_money, help_tip, page_title, panel, score_pill,
    sort_header, with_alpha, BadgeTone, RADIUS,
};
use crate::widgets::profile::{
    attr_sheet, foot_text, moneyball_and_traits_section, position_map, profile_facts,
    profile_header, profile_heading, profile_overlay, score_bar_row, traits_sheet,
};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use crate::widgets::common::ToggleStyle;
use gpui_kit::component::input::Input;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use std::collections::BTreeMap;
use ta_core::data::{
    l, role_by_id, role_name,
};
use ta_core::engine::parsers::parse_positions;
use ta_core::engine::scoring::slot_score;
use ta_core::planning::{best_roles, squad_pvi, PviEntry, PviTier};
use ta_core::types::{
    Attr, AttrLookup, Lang, Phase, Player, PosGroup, ScoutHid, ScoutPers, ScoutPosKey,
    Role, Side, Tactic,
};


/// Deterministic 22-player fictional squad for quick demo/testing.
pub fn make_sample_squad() -> Vec<Player> {
    let mut seed: u64 = 7;
    let mut rnd = || -> f32 {
        seed = (seed * 9301 + 49297) % 233280;
        seed as f32 / 233280.0
    };
    let first = [
        "Rui", "Tiago", "Bruno", "Diogo", "Nuno", "André", "Pedro", "João", "Gonçalo", "Miguel",
        "Rafael", "Hugo", "Luís", "Vasco", "Duarte", "Tomás", "Martim", "Simão", "Afonso",
        "Henrique", "Leandro", "Fábio", "Ivo", "Caio",
    ];
    let last = [
        "Matos", "Ferraz", "Lobo", "Teixeira", "Pinheiro", "Carvalho", "Sardinha", "Valente",
        "Brito", "Quaresma", "Antunes", "Seixas", "Cordeiro", "Maia", "Rebelo", "Viana", "Barros",
        "Neves", "Pacheco", "Leal", "Morais", "Bastos", "Paiva", "Rocha",
    ];
    let profiles: &[(&str, &[(Attr, f32)])] = &[
        ("GK", &[(Attr::Han,14.0),(Attr::Ref,15.0),(Attr::Ovo,13.0),(Attr::Pos,13.0),(Attr::Cnt,13.0),(Attr::Agi,13.0),(Attr::Aer,13.0),(Attr::Cmd,12.0),(Attr::Com,12.0),(Attr::Kic,12.0),(Attr::Pas,11.0),(Attr::Fir,10.0),(Attr::Cmp,12.0),(Attr::Dec,12.0),(Attr::Tro,13.0),(Attr::Ant,12.0),(Attr::Acc,10.0)]),
        ("GK", &[(Attr::Han,12.0),(Attr::Ref,13.0),(Attr::Ovo,11.0),(Attr::Pos,12.0),(Attr::Cnt,11.0),(Attr::Agi,12.0),(Attr::Aer,12.0),(Attr::Cmd,11.0),(Attr::Com,11.0),(Attr::Kic,11.0),(Attr::Pas,9.0),(Attr::Fir,9.0),(Attr::Cmp,10.0),(Attr::Dec,10.0),(Attr::Tro,10.0),(Attr::Ant,10.0)]),
        ("D (C)", &[(Attr::Hea,15.0),(Attr::Mar,14.0),(Attr::Tck,14.0),(Attr::Pos,14.0),(Attr::Str,15.0),(Attr::Jum,15.0),(Attr::Cmp,12.0),(Attr::Dec,12.0),(Attr::Cnt,13.0),(Attr::Ant,13.0),(Attr::Pac,11.0),(Attr::Acc,10.0),(Attr::Pas,11.0),(Attr::Bra,14.0),(Attr::Agg,12.0)]),
        ("D (C)", &[(Attr::Hea,13.0),(Attr::Mar,13.0),(Attr::Tck,14.0),(Attr::Pos,13.0),(Attr::Str,12.0),(Attr::Jum,12.0),(Attr::Cmp,14.0),(Attr::Dec,13.0),(Attr::Cnt,12.0),(Attr::Ant,13.0),(Attr::Pac,14.0),(Attr::Acc,14.0),(Attr::Pas,14.0),(Attr::Vis,12.0),(Attr::Fir,12.0),(Attr::Tec,12.0)]),
        ("D (C)", &[(Attr::Hea,14.0),(Attr::Mar,12.0),(Attr::Tck,13.0),(Attr::Pos,12.0),(Attr::Str,14.0),(Attr::Jum,14.0),(Attr::Cmp,10.0),(Attr::Dec,11.0),(Attr::Cnt,11.0),(Attr::Ant,11.0),(Attr::Pac,12.0),(Attr::Acc,11.0),(Attr::Pas,9.0),(Attr::Bra,13.0)]),
        ("D (RL), WB (R)", &[(Attr::Tck,13.0),(Attr::Mar,12.0),(Attr::Pos,12.0),(Attr::Cro,13.0),(Attr::Dri,12.0),(Attr::Wor,15.0),(Attr::Sta,15.0),(Attr::Acc,15.0),(Attr::Pac,15.0),(Attr::Tea,13.0),(Attr::Otb,12.0),(Attr::Ant,12.0),(Attr::Pas,12.0),(Attr::Cnt,11.0),(Attr::Dec,11.0)]),
        ("D (L), WB (L)", &[(Attr::Tck,12.0),(Attr::Mar,12.0),(Attr::Pos,11.0),(Attr::Cro,14.0),(Attr::Dri,13.0),(Attr::Wor,14.0),(Attr::Sta,15.0),(Attr::Acc,14.0),(Attr::Pac,14.0),(Attr::Tea,13.0),(Attr::Otb,13.0),(Attr::Tec,12.0),(Attr::Pas,12.0),(Attr::Fir,12.0),(Attr::Dec,11.0)]),
        ("D (RL)", &[(Attr::Tck,14.0),(Attr::Mar,14.0),(Attr::Pos,14.0),(Attr::Cnt,13.0),(Attr::Ant,13.0),(Attr::Tea,13.0),(Attr::Cro,10.0),(Attr::Pas,12.0),(Attr::Cmp,13.0),(Attr::Dec,13.0),(Attr::Str,13.0),(Attr::Hea,13.0),(Attr::Wor,12.0),(Attr::Sta,13.0),(Attr::Acc,12.0)]),
        ("DM, M (C)", &[(Attr::Tck,15.0),(Attr::Pos,15.0),(Attr::Ant,14.0),(Attr::Cnt,14.0),(Attr::Dec,14.0),(Attr::Tea,15.0),(Attr::Mar,13.0),(Attr::Pas,13.0),(Attr::Cmp,13.0),(Attr::Str,14.0),(Attr::Wor,15.0),(Attr::Sta,14.0),(Attr::Fir,12.0),(Attr::Vis,11.0)]),
        ("DM, M (C)", &[(Attr::Pas,16.0),(Attr::Fir,15.0),(Attr::Tec,15.0),(Attr::Cmp,15.0),(Attr::Dec,15.0),(Attr::Vis,16.0),(Attr::Tea,14.0),(Attr::Ant,13.0),(Attr::Pos,12.0),(Attr::Tck,10.0),(Attr::Wor,12.0),(Attr::Sta,12.0),(Attr::Bal,13.0)]),
        ("M (C)", &[(Attr::Pas,13.0),(Attr::Tck,12.0),(Attr::Otb,14.0),(Attr::Tea,14.0),(Attr::Wor,16.0),(Attr::Sta,16.0),(Attr::Dri,12.0),(Attr::Fin,12.0),(Attr::Fir,13.0),(Attr::Lon,13.0),(Attr::Ant,13.0),(Attr::Cmp,12.0),(Attr::Dec,12.0),(Attr::Acc,13.0),(Attr::Str,13.0)]),
        ("M (C), AM (C)", &[(Attr::Pas,15.0),(Attr::Fir,15.0),(Attr::Tec,16.0),(Attr::Vis,15.0),(Attr::Cmp,14.0),(Attr::Dec,14.0),(Attr::Otb,14.0),(Attr::Tea,12.0),(Attr::Dri,14.0),(Attr::Fla,15.0),(Attr::Ant,13.0),(Attr::Lon,14.0),(Attr::Agi,14.0)]),
        ("M (C)", &[(Attr::Pas,12.0),(Attr::Tck,13.0),(Attr::Dec,12.0),(Attr::Tea,13.0),(Attr::Fir,12.0),(Attr::Wor,14.0),(Attr::Sta,14.0),(Attr::Pos,12.0),(Attr::Ant,12.0),(Attr::Cmp,11.0)]),
        ("AM (RL), ST (C)", &[(Attr::Dri,15.0),(Attr::Fin,14.0),(Attr::Fir,14.0),(Attr::Tec,15.0),(Attr::Otb,14.0),(Attr::Cmp,13.0),(Attr::Acc,16.0),(Attr::Agi,15.0),(Attr::Pac,15.0),(Attr::Fla,14.0),(Attr::Pas,12.0),(Attr::Lon,12.0),(Attr::Ant,12.0),(Attr::Dec,12.0),(Attr::Wor,12.0),(Attr::Sta,13.0)]),
        ("AM (R), M (R)", &[(Attr::Cro,15.0),(Attr::Dri,15.0),(Attr::Tec,14.0),(Attr::Acc,16.0),(Attr::Agi,14.0),(Attr::Pac,16.0),(Attr::Fir,13.0),(Attr::Pas,12.0),(Attr::Otb,13.0),(Attr::Fla,13.0),(Attr::Wor,12.0),(Attr::Sta,13.0),(Attr::Tea,11.0)]),
        ("AM (L)", &[(Attr::Dri,14.0),(Attr::Fin,12.0),(Attr::Fir,13.0),(Attr::Tec,14.0),(Attr::Otb,12.0),(Attr::Cmp,12.0),(Attr::Acc,14.0),(Attr::Agi,14.0),(Attr::Pac,13.0),(Attr::Pas,13.0),(Attr::Vis,13.0),(Attr::Fla,13.0),(Attr::Wor,11.0),(Attr::Sta,12.0)]),
        ("ST (C)", &[(Attr::Fin,15.0),(Attr::Fir,14.0),(Attr::Hea,14.0),(Attr::Tec,13.0),(Attr::Cmp,14.0),(Attr::Otb,15.0),(Attr::Acc,14.0),(Attr::Str,14.0),(Attr::Ant,14.0),(Attr::Dri,12.0),(Attr::Pac,13.0),(Attr::Cnt,12.0),(Attr::Wor,12.0),(Attr::Tea,12.0),(Attr::Dec,12.0)]),
        ("ST (C)", &[(Attr::Hea,16.0),(Attr::Str,16.0),(Attr::Jum,15.0),(Attr::Bra,14.0),(Attr::Fin,13.0),(Attr::Cmp,12.0),(Attr::Bal,14.0),(Attr::Fir,12.0),(Attr::Otb,12.0),(Attr::Tea,13.0),(Attr::Agg,13.0),(Attr::Ant,12.0),(Attr::Pac,10.0),(Attr::Acc,10.0)]),
        ("AM (C), ST (C)", &[(Attr::Fin,13.0),(Attr::Fir,13.0),(Attr::Otb,14.0),(Attr::Cmp,12.0),(Attr::Ant,13.0),(Attr::Acc,14.0),(Attr::Dri,13.0),(Attr::Tec,13.0),(Attr::Dec,12.0),(Attr::Pas,12.0),(Attr::Lon,12.0),(Attr::Agi,13.0),(Attr::Wor,13.0)]),
        ("D (C), DM", &[(Attr::Mar,13.0),(Attr::Tck,13.0),(Attr::Pos,13.0),(Attr::Ant,13.0),(Attr::Cmp,13.0),(Attr::Cnt,12.0),(Attr::Dec,13.0),(Attr::Tea,13.0),(Attr::Pas,12.0),(Attr::Str,13.0),(Attr::Jum,13.0),(Attr::Hea,13.0),(Attr::Fir,11.0)]),
        ("WB (L), M (L)", &[(Attr::Cro,13.0),(Attr::Dri,13.0),(Attr::Tec,12.0),(Attr::Otb,13.0),(Attr::Tea,12.0),(Attr::Wor,14.0),(Attr::Acc,15.0),(Attr::Pac,15.0),(Attr::Sta,14.0),(Attr::Fir,12.0),(Attr::Pas,11.0),(Attr::Tck,10.0),(Attr::Mar,9.0)]),
        ("M (R), AM (R)", &[(Attr::Pas,13.0),(Attr::Cro,13.0),(Attr::Tea,14.0),(Attr::Wor,15.0),(Attr::Dec,12.0),(Attr::Sta,15.0),(Attr::Fir,12.0),(Attr::Tec,12.0),(Attr::Otb,12.0),(Attr::Tck,11.0),(Attr::Pos,11.0),(Attr::Acc,13.0)]),
    ];
    let gk_attrs = [
        Attr::Aer, Attr::Cmd, Attr::Com, Attr::Ecc, Attr::Han, Attr::Kic, Attr::Ovo, Attr::Pun,
        Attr::Ref, Attr::Tro, Attr::Thr,
    ];

    profiles
        .iter()
        .enumerate()
        .map(|(i, &(pos_raw, overrides))| {
            let mut a = BTreeMap::new();
            for &attr in &Attr::ALL {
                a.insert(attr, (6.0 + (rnd() * 5.0).round()).clamp(1.0, 20.0));
            }
            if !pos_raw.starts_with("GK") {
                for &gka in &gk_attrs {
                    a.insert(gka, 1.0 + (rnd() * 3.0).round());
                }
            }
            for &(attr, base) in overrides {
                let jitter = (rnd() * 2.0 - 1.0).round();
                a.insert(attr, (base + jitter).clamp(1.0, 20.0));
            }
            a.insert(Attr::Det, 8.0 + (rnd() * 10.0).round());
            let age = 18.0 + (rnd() * 15.0).round();
            Player {
                id: format!("sample{}", i),
                name: format!("{} {}", first[i % first.len()], last[(i * 7) % last.len()]),
                pos_raw: pos_raw.to_string(),
                pos: parse_positions(pos_raw),
                age: Some(age),
                a,
                ..Player::default()
            }
        })
        .collect()
}

// ============================================================================
// Formatting & Small UI Helpers
// ============================================================================

pub(super) fn pers_val_badge(val: Option<f32>, inverted: bool, cx: &App) -> Div {
    let theme = cx.theme();
    let Some(v) = val else {
        return div()
            .text_xs()
            .text_color(theme.muted_foreground)
            .child("—");
    };
    let eff = if inverted { 21.0 - v } else { v };
    let col = attr_color(eff);
    div()
        .px_2()
        .py(px(1.0))
        .rounded_sm()
        .bg(with_alpha(col, 0.16))
        .text_xs()
        .font_bold()
        .text_color(col)
        .child(format!("{}", v.round() as i32))
}

/// Width of each Personality & Hidden column (header and rows).
pub(super) const PERS_COL_W: f32 = 52.0;

pub(super) const PERS_COLS: &[(&str, &str, &str, bool, bool)] = &[
    // (key, pt, en, is_hid, inverted)
    ("professionalism", "Prof.", "Prof.", false, false),
    ("ambition", "Amb.", "Amb.", false, false),
    ("pressure", "Press.", "Press.", false, false),
    ("loyalty", "Leal.", "Loyal.", false, false),
    ("temperament", "Temp.", "Temp.", false, false),
    ("adaptability", "Adapt.", "Adapt.", false, false),
    ("cons", "Cons.", "Cons.", true, false),
    ("imp", "Imp.", "Imp.", true, false),
    ("inj", "Lesões", "Inj.", true, true),
    ("vers", "Vers.", "Vers.", true, false),
];

// ============================================================================
// 1. My Team › Squad (`render_team_squad`)
// ============================================================================

pub fn render_team_squad(
    app: &ArchitectApp,
    viewport: Size<Pixels>,
    cx: &mut Context<ArchitectApp>,
) -> impl IntoElement {
    let lang = app.state.lang;
    let theme = cx.theme().clone();
    let squad = &app.state.squad;
    let ui = &app.team_ui;

    let club_title = if app.state.my_club.is_empty() {
        l(lang, "Plantel", "Squad").to_string()
    } else {
        format!("{} — {}", l(lang, "Plantel", "Squad"), app.state.my_club)
    };
    let subtitle = if squad.is_empty() {
        l(lang, "Ainda sem plantel carregado.", "No squad loaded yet.").to_string()
    } else {
        match lang {
            Lang::Pt => format!("{} jogadores · {}", squad.len(), app.state.squad_source),
            Lang::En => format!("{} players · {}", squad.len(), app.state.squad_source),
        }
    };

    let header = div()
        .h_flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .v_flex()
                .min_w_0()
                .gap(px(2.0))
                .child(page_title(club_title, cx))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(subtitle),
                ),
        )
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("sq-read-save")
                        .primary()
                        .small()
                        .label(l(lang, "Ler save agora", "Read save now"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.spawn_read_save_now(cx);
                        })),
                )
                .child(
                    Button::new("sq-refresh-fm")
                        .outline()
                        .small()
                        .label(l(lang, "Atualizar do FM", "Refresh from FM"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            spawn_refresh_squad_from_fm(this, cx);
                        })),
                )
                .child(
                    Button::new("sq-import-file")
                        .outline()
                        .small()
                        .label(l(lang, "Importar CSV/HTML/JSON", "Import CSV/HTML/JSON"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            import_squad_from_picker(this, false, cx);
                        })),
                )
                .child(
                    Button::new("sq-sample")
                        .ghost()
                        .small()
                        .label(l(lang, "Usar exemplo", "Use sample"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            load_sample_squad(this, cx);
                        })),
                )
                .when(!squad.is_empty(), |d| {
                    d.child(
                        Button::new("sq-clear")
                            .ghost()
                            .small()
                            .label(l(lang, "Limpar", "Clear"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.state.squad.clear();
                                this.training_ui.live_te = None;
                                this.training_ui.live_training.clear();
                                this.state.squad_source.clear();
                                this.state.my_club.clear();
                                for s in &mut this.state.tactic.slots {
                                    s.pid = None;
                                }
                                this.team_ui.selected_player_id = None;
                                this.team_ui.sell_only = false;
                                this.scout_ui.club_changed();
                                this.scout_ui.invalidate_cache();
                                sync_animated_pitch(this, cx);
                                this.state.persist();
                                cx.notify();
                            })),
                    )
                }),
        );

    if squad.is_empty() {
        let empty = empty_state_card(
            l(lang, "Carregue o seu plantel do FM27", "Load your FM27 squad"),
            l(
                lang,
                "Leia diretamente do save (.fm) via fmsave, atualize ao vivo via Ponte FM27, importe um CSV/HTML/JSON ou carregue o plantel de exemplo.",
                "Read directly from your .fm save via fmsave, refresh live from FM27 Bridge, import a CSV/HTML/JSON file, or try the sample squad.",
            ),
            Some(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("sq-empty-save")
                            .primary()
                            .small()
                            .label(l(lang, "Ler save agora", "Read save now"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.spawn_read_save_now(cx);
                            })),
                    )
                    .child(
                        Button::new("sq-empty-file")
                            .outline()
                            .small()
                            .label(l(lang, "Importar ficheiro", "Import file"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                import_squad_from_picker(this, false, cx);
                            })),
                    )
                    .child(
                        Button::new("sq-empty-sample")
                            .outline()
                            .small()
                            .label(l(lang, "Usar plantel de exemplo", "Use sample squad"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                load_sample_squad(this, cx);
                            })),
                    )
                    .into_any_element(),
            ),
            cx,
        );
        return div().v_flex().w_full().gap_4().child(header).child(empty);
    }

    // ------------------------------------------------------------------------
    // Filter & Mode Controls
    // ------------------------------------------------------------------------
    let mut pos_row = div().h_flex().flex_wrap().items_center().gap_1().child(
        Button::new("sq-pos-all")
            .xsmall()
            .toggle_style(ui.pos_filter.is_none())
            .label(l(lang, "Todas", "All"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.team_ui.pos_filter = None;
                cx.notify();
            })),
    );
    for (idx, g) in PosGroup::ALL.iter().copied().enumerate() {
        let on = ui.pos_filter == Some(g);
        pos_row = pos_row.child(
            Button::new(("sq-pos", idx))
                .xsmall()
                .toggle_style(on)
                .label(g.code())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.team_ui.pos_filter = if this.team_ui.pos_filter == Some(g) {
                        None
                    } else {
                        Some(g)
                    };
                    cx.notify();
                })),
        );
    }

    let has_reserves = squad.iter().any(|p| p.team_slot.is_some_and(|s| s > 0));
    pos_row = pos_row
        .when(has_reserves, |d| {
            d.child(
                Button::new("sq-first-team-only")
                    .xsmall()
                    .toggle_style(ui.first_team_only)
                    .label(l(lang, "Equipa principal", "First team"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.team_ui.first_team_only = !this.team_ui.first_team_only;
                        cx.notify();
                    })),
            )
            .child(help_tip(
                "sq-first-team-tip",
                l(
                    lang,
                    "Esconde jogadores das equipas B, Reservas ou Sub-19/Sub-21 lidos do save.",
                    "Hides B, Reserve, or Youth team players read from the save.",
                ),
                cx,
            ))
        })
        .child(sell_chip(ui.sell_only, lang, cx));

    let mode_row = div()
        .h_flex()
        .items_center()
        .gap_1()
        .child(
            Button::new("sq-mode-roles")
                .small()
                .toggle_style(ui.squad_mode == SquadTableMode::Roles)
                .label(l(lang, "Papéis", "Roles"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.team_ui.squad_mode = SquadTableMode::Roles;
                    cx.notify();
                })),
        )
        .child(
            Button::new("sq-mode-ability")
                .small()
                .toggle_style(ui.squad_mode == SquadTableMode::Ability)
                .label(l(lang, "Habilidade e contrato", "Ability & contract"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.team_ui.squad_mode = SquadTableMode::Ability;
                    cx.notify();
                })),
        )
        .child(
            Button::new("sq-mode-pers")
                .small()
                .toggle_style(ui.squad_mode == SquadTableMode::Personality)
                .label(l(lang, "Personalidade e ocultos", "Personality & hidden"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.team_ui.squad_mode = SquadTableMode::Personality;
                    cx.notify();
                })),
        )
        .child(help_tip(
            "sq-mode-tip",
            l(
                lang,
                "Papéis: melhores funções IP/OOP. Habilidade e contrato: CA/PA, PVI e situação contratual. Personalidade e ocultos: atributos mentais escondidos lidos do save.",
                "Roles: best IP/OOP roles. Ability & contract: CA/PA, PVI, and contract status. Personality & hidden: hidden mental attributes read from the save.",
            ),
            cx,
        ));

    let controls_bar = panel(cx)
        .p_3()
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_3()
                .when_some(ui.search_input.as_ref(), |d, inp| {
                    d.child(div().w(px(260.0)).child(Input::new(inp)))
                })
                .child(mode_row),
        )
        .child(pos_row);

    // ------------------------------------------------------------------------
    // Filter + Sort Players
    // ------------------------------------------------------------------------
    let q = ui.search_query.trim().to_lowercase();
    let signals = Signals::new(app);
    let pvi_map = squad_pvi(squad, &app.state.tactic, app.state.fit_mode);
    let mut filtered: Vec<&Player> = squad
        .iter()
        .filter(|p| {
            if ui.first_team_only && p.team_slot.is_some_and(|s| s > 0) {
                return false;
            }
            if ui.sell_only && signals.get(p).is_none() {
                return false;
            }
            if let Some(g) = ui.pos_filter {
                if !p.pos.iter().any(|tok| tok == g.code()) {
                    return false;
                }
            }
            if !q.is_empty() {
                let hay = format!("{} {}", p.name, p.pos_raw).to_lowercase();
                if !hay.contains(&q) {
                    return false;
                }
            }
            true
        })
        .collect();

    let sort_col = ui.squad_sort;
    let sort_asc = ui.squad_sort_asc;
    if sort_col != SquadSortCol::None {
        filtered.sort_by(|a, b| match sort_col {
            SquadSortCol::None => std::cmp::Ordering::Equal,
            SquadSortCol::Sell => cmp_opt(signals.level(a), signals.level(b), sort_asc),
            SquadSortCol::Pvi => cmp_opt(
                pvi_map.get(&a.id).map(|e| e.value),
                pvi_map.get(&b.id).map(|e| e.value),
                sort_asc,
            ),
            SquadSortCol::Name => {
                let o = a.name.to_lowercase().cmp(&b.name.to_lowercase());
                if sort_asc {
                    o
                } else {
                    o.reverse()
                }
            }
            SquadSortCol::Age => cmp_opt(a.age, b.age, sort_asc),
            SquadSortCol::Ca => cmp_opt(a.ca, b.ca, sort_asc),
            SquadSortCol::Pa => cmp_opt(a.pa, b.pa, sort_asc),
            SquadSortCol::Value => cmp_opt(a.value, b.value, sort_asc),
            SquadSortCol::Wage => cmp_opt(a.wage, b.wage, sort_asc),
            SquadSortCol::ContractEnd => cmp_opt(a.end.as_deref(), b.end.as_deref(), sort_asc),
            SquadSortCol::Pers(k) => cmp_opt(a.pers.get(k), b.pers.get(k), sort_asc),
            SquadSortCol::Hid(k) => cmp_opt(a.hid.get(k), b.hid.get(k), sort_asc),
        });
    }

    let has_ca = squad.iter().any(|p| p.ca.is_some());
    let has_pers = squad.iter().any(|p| !p.pers.is_empty());

    // ------------------------------------------------------------------------
    // Table Header
    // ------------------------------------------------------------------------
    let sort_btn = |id: (&'static str, usize), label: String, col: SquadSortCol, cx: &mut Context<ArchitectApp>| {
        sort_header(id, label, sort_col == col, sort_asc, cx).on_click(cx.listener(move |this, _, _, cx| {
            this.team_ui.toggle_sort(col);
            cx.notify();
        }))
    };

    let mut thead = div()
        .h_flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.background)
        .child(div().w(px(144.0)).flex_shrink_0().child(sort_btn(
            ("sq-h-name", 0),
            l(lang, "Jogador", "Player").to_string(),
            SquadSortCol::Name,
            cx,
        )))
        .child(
            div()
                .w(px(82.0))
                .flex_shrink_0()
                .text_xs()
                .font_semibold()
                .text_color(theme.muted_foreground)
                .child(l(lang, "Pos", "Pos")),
        )
        .child(div().w(px(44.0)).flex_shrink_0().child(sort_btn(
            ("sq-h-age", 1),
            l(lang, "Idade", "Age").to_string(),
            SquadSortCol::Age,
            cx,
        )));

    match ui.squad_mode {
        SquadTableMode::Roles => {
            if has_ca {
                thead = thead.child(div().w(px(48.0)).flex_shrink_0().child(sort_btn(
                    ("sq-h-ca", 2),
                    "CA".to_string(),
                    SquadSortCol::Ca,
                    cx,
                )));
            }
            thead = thead
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .font_semibold()
                        .text_color(theme.muted_foreground)
                        .child(l(lang, "Melhores papéis IP", "Best IP roles")),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .font_semibold()
                        .text_color(theme.muted_foreground)
                        .child(l(lang, "Melhores papéis OOP", "Best OOP roles")),
                );
        }
        SquadTableMode::Ability => {
            thead = thead
                .child(div().w(px(48.0)).flex_shrink_0().child(sort_btn(("sq-h-ca2", 10), "CA".into(), SquadSortCol::Ca, cx)))
                .child(div().w(px(48.0)).flex_shrink_0().child(sort_btn(("sq-h-pa", 11), "PA".into(), SquadSortCol::Pa, cx)))
                .child(div().w(px(76.0)).flex_shrink_0().child(sort_btn(
                    ("sq-h-val", 12),
                    l(lang, "Valor", "Value").into(),
                    SquadSortCol::Value,
                    cx,
                )))
                .child(div().w(px(76.0)).flex_shrink_0().child(sort_btn(
                    ("sq-h-wage", 13),
                    l(lang, "Salário", "Wage").into(),
                    SquadSortCol::Wage,
                    cx,
                )))
                .child(div().w(px(84.0)).flex_shrink_0().child(sort_btn(
                    ("sq-h-end", 14),
                    l(lang, "Contrato", "Contract").into(),
                    SquadSortCol::ContractEnd,
                    cx,
                )))
                .child(div().w(px(62.0)).flex_shrink_0().child(sort_btn(
                    ("sq-h-pvi", 16),
                    "PVI".into(),
                    SquadSortCol::Pvi,
                    cx,
                )))
                .child(div().w(px(SELL_COL_W)).flex_shrink_0().child(sort_btn(
                    ("sq-h-sell", 15),
                    l(lang, "Venda", "Sell").into(),
                    SquadSortCol::Sell,
                    cx,
                )))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .font_semibold()
                        .text_color(theme.muted_foreground)
                        .child(l(lang, "Estatuto", "Status")),
                );
        }
        SquadTableMode::Personality => {
            for (ci, &(key, pt, en, is_hid, _)) in PERS_COLS.iter().enumerate() {
                let col = if is_hid {
                    SquadSortCol::Hid(key)
                } else {
                    SquadSortCol::Pers(key)
                };
                thead = thead.child(div().w(px(PERS_COL_W)).flex_shrink_0().child(sort_btn(
                    ("sq-h-pers", ci),
                    l(lang, pt, en).to_string(),
                    col,
                    cx,
                )));
            }
        }
    }

    // ------------------------------------------------------------------------
    // Table Rows
    // ------------------------------------------------------------------------
    let mut table_rows = div().v_flex();
    for (ri, p) in filtered.iter().enumerate() {
        let pid = p.id.clone();
        let selected = ui.selected_player_id.as_deref() == Some(p.id.as_str());
        let mut row = div()
            .id(("sq-row", ri))
            .h_flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .cursor_pointer()
            .when(selected, |d| d.bg(with_alpha(theme.primary, 0.14)))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.team_ui.selected_player_id.as_deref() == Some(pid.as_str()) {
                    this.team_ui.selected_player_id = None;
                } else {
                    this.team_ui.selected_player_id = Some(pid.clone());
                }
                cx.notify();
            }))
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .w(px(144.0))
                    .flex_shrink_0()
                    .min_w_0()
                    .child(
                        div()
                            .min_w_0()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .truncate()
                            .child(p.name.clone()),
                    )
                    .when(p.team_slot.is_some_and(|s| s > 0), |d| {
                        let tag = match p.team_slot {
                            Some(1) => "B",
                            _ => "U",
                        };
                        d.child(badge_pill(tag, BadgeTone::Muted, cx))
                    }),
            )
            .child(
                div()
                    .w(px(82.0))
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .truncate()
                    .child(if p.pos_raw.is_empty() {
                        "—".to_string()
                    } else {
                        p.pos_raw.clone()
                    }),
            )
            .child(
                div()
                    .w(px(44.0))
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(theme.foreground)
                    .child(
                        p.age
                            .map(|a| format!("{}", a.round() as i32))
                            .unwrap_or_else(|| "—".to_string()),
                    ),
            );

        match ui.squad_mode {
            SquadTableMode::Roles => {
                if has_ca {
                    row = row.child(
                        div()
                            .w(px(48.0))
                            .flex_shrink_0()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child(
                                p.ca.map(|v| format!("{}", v.round() as i32))
                                    .unwrap_or_else(|| "—".to_string()),
                            ),
                    );
                }
                let get_roles = app.cache.squad_top3_roles(&app.state.squad, app.state.fit_mode);
                let (ip_best, oop_best) = get_roles(&p.id);
                let render_role_list = |items: Vec<(PosGroup, &'static Role, u8)>| {
                    let mut col = div().v_flex().flex_1().min_w_0().gap(px(2.0));
                    for (_, r, sc) in items {
                        let rname = role_name(r, lang);
                        col = col.child(
                            div()
                                .h_flex()
                                .items_center()
                                .gap_1()
                                .child(score_pill(sc))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.foreground)
                                        .truncate()
                                        .child(rname),
                                ),
                        );
                    }
                    col
                };
                row = row
                    .child(render_role_list(ip_best))
                    .child(render_role_list(oop_best));
            }
            SquadTableMode::Ability => {
                let pvi_cell = {
                    let cell = div()
                        .id(("sq-pvi", ri))
                        .w(px(62.0))
                        .flex_shrink_0()
                        .text_xs();
                    if let Some(entry) = pvi_map.get(&p.id) {
                        let tone = match entry.tier {
                            PviTier::Overpaid => BadgeTone::Warn,
                            PviTier::Fair => BadgeTone::Muted,
                            PviTier::Good => BadgeTone::Info,
                            PviTier::Elite => BadgeTone::Good,
                        };
                        let prefix = if entry.estimated { "~" } else { "" };
                        let tip: SharedString = match lang {
                            Lang::Pt => format!(
                                "PVI ({}): {:.2} · {}\nQuota produção: {:.1}% · Quota salarial: {:.1}%",
                                if entry.estimated { "encaixe tático" } else { "dados de jogo" },
                                entry.value,
                                entry.tier.label(lang),
                                entry.output_share_pct,
                                entry.wage_share_pct
                            ),
                            Lang::En => format!(
                                "PVI ({}): {:.2} · {}\nOutput share: {:.1}% · Wage share: {:.1}%",
                                if entry.estimated { "tactical fit est." } else { "match stats" },
                                entry.value,
                                entry.tier.label(lang),
                                entry.output_share_pct,
                                entry.wage_share_pct
                            ),
                        }
                        .into();
                        cell.child(div().child(badge_pill(
                            format!("{prefix}{:.2}", entry.value),
                            tone,
                            cx,
                        )))
                        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    } else {
                        cell.child("—")
                    }
                };
                row = row
                    .child(
                        div()
                            .w(px(48.0))
                            .flex_shrink_0()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child(
                                p.ca.map(|v| format!("{}", v.round() as i32))
                                    .unwrap_or_else(|| "—".to_string()),
                            ),
                    )
                    .child(
                        div()
                            .w(px(48.0))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(theme.foreground)
                            .child(
                                p.pa.map(|v| {
                                    format!(
                                        "{}{}",
                                        v.round() as i32,
                                        if p.pa_range.is_some() { "*" } else { "" }
                                    )
                                })
                                .unwrap_or_else(|| "—".to_string()),
                            ),
                    )
                    .child(
                        div()
                            .w(px(76.0))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(theme.foreground)
                            .child(fmt_money(p.value)),
                    )
                    .child(
                        div()
                            .w(px(76.0))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(theme.foreground)
                            .child(fmt_money(p.wage)),
                    )
                    .child(
                        div()
                            .w(px(84.0))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(p.end.clone().unwrap_or_else(|| "—".to_string())),
                    )
                    .child(pvi_cell)
                    .child(sell_cell(signals.get(p), &signals, ri, lang, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .truncate()
                            .child(p.status.clone().unwrap_or_else(|| "—".to_string())),
                    );
            }
            SquadTableMode::Personality => {
                for &(key, _, _, is_hid, inv) in PERS_COLS {
                    let val = if is_hid {
                        p.hid.get(key).copied()
                    } else {
                        p.pers.get(key).copied()
                    };
                    row = row.child(div().w(px(PERS_COL_W)).flex_shrink_0().child(pers_val_badge(val, inv, cx)));
                }
            }
        }
        table_rows = table_rows.child(row);
    }

    let missing_rich_notice = if (ui.squad_mode == SquadTableMode::Ability && !has_ca)
        || (ui.squad_mode == SquadTableMode::Personality && !has_pers)
    {
        Some(
            div()
                .p_2()
                .rounded_sm()
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(l(
                    lang,
                    "Estes dados vêm do save: leia o plantel com «Ler save agora» (fmsave) para ver CA/PA, personalidade, atributos ocultos, contrato e valor.",
                    "This data comes from your save: read the squad with \"Read save now\" (fmsave) to see CA/PA, personality, hidden attributes, contract, and value.",
                )),
        )
    } else {
        None
    };

    let table_card = div()
        .v_flex()
        .w_full()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .shadow_md()
        .overflow_hidden()
        .when_some(missing_rich_notice, |d, n| d.child(div().p_3().child(n)))
        .child(
            div()
                .px_3()
                .py_2()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(match lang {
                    Lang::Pt => format!(
                        "{} de {} jogadores · clique num jogador para abrir a ficha completa.",
                        filtered.len(),
                        squad.len()
                    ),
                    Lang::En => format!(
                        "{} of {} players · click any player row to open the full profile.",
                        filtered.len(),
                        squad.len()
                    ),
                }),
        )
        .child(thead)
        .child(table_rows);

    // ------------------------------------------------------------------------
    // Clickable Player Profile (FM-style overlay)
    // ------------------------------------------------------------------------
    let profile_modal = ui
        .selected_player_id
        .as_deref()
        .and_then(|id| squad.iter().find(|p| p.id == id))
        .map(|p| {
            render_player_profile(
                p,
                &app.state.tactic,
                &app.state.my_club,
                app.state.fit_mode,
                app.state.scout_db.as_ref(),
                pvi_map.get(&p.id),
                lang,
                viewport,
                cx,
            )
        });

    div()
        .v_flex()
        .w_full()
        .gap_4()
        .child(header)
        .child(controls_bar)
        .child(table_card)
        .when_some(profile_modal, |d, m| d.child(m))
}

/// 1–20 position ratings for the profile's pitch map: fmsave/bridge `pos_r` when present, else
/// derived from position tokens (natural positions 20, other listed positions 15).
pub(super) fn profile_pos_ratings(p: &Player) -> [u8; ScoutPosKey::COUNT] {
    let mut out = [0u8; ScoutPosKey::COUNT];
    for k in ScoutPosKey::ALL {
        let i = k as usize;
        if !p.pos_r.is_empty() {
            out[i] = p
                .pos_r
                .get(ScoutPosKey::NAMES[i])
                .map_or(0, |v| v.round().clamp(0.0, 20.0) as u8);
            continue;
        }
        let (g, side) = k.group_and_side();
        let plays = match side {
            Some(s) => {
                p.has_pos_side(g, s)
                    || (p.has_pos_group(g)
                        && !p.has_pos_side(g, Side::L)
                        && !p.has_pos_side(g, Side::R))
            }
            None => p.has_pos_group(g),
        };
        if plays {
            out[i] = if p.nat_pos.iter().any(|n| n == g.code()) { 20 } else { 15 };
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_player_profile(
    p: &Player,
    tactic: &Tactic,
    my_club: &str,
    fit_mode: ta_core::types::FitMode,
    cohort: Option<&ta_core::types::ScoutDb>,
    pvi: Option<&PviEntry>,
    lang: Lang,
    viewport: Size<Pixels>,
    cx: &mut Context<ArchitectApp>,
) -> impl IntoElement {
    let to_u8 = |v: f32| v.round().clamp(0.0, 20.0) as u8;
    let opt_num =
        |v: Option<f32>| v.map(|v| format!("{}", v.round() as i32)).unwrap_or_else(|| "—".into());
    let or_dash = |v: Option<&String>| {
        v.filter(|s| !s.is_empty()).cloned().unwrap_or_else(|| "—".to_string())
    };

    let club = p.club.as_deref().filter(|c| !c.is_empty()).unwrap_or(my_club);
    let club_line = match p.loan_from.as_deref().filter(|f| p.loan == Some(true) && !f.is_empty()) {
        Some(from) => format!("{} · {} {}", club, l(lang, "emprestado pelo", "on loan from"), from),
        None if club.is_empty() => "—".to_string(),
        None => club.to_string(),
    };
    let meta = [
        (!p.pos_raw.is_empty()).then(|| p.pos_raw.clone()),
        p.age.map(|a| format!("{} {}", a.round() as i32, l(lang, "anos", "years old"))),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");

    let header = profile_header(
        p.name.clone(),
        club_line,
        meta,
        vec![
            ("CA", opt_num(p.ca), None),
            ("PA", opt_num(p.pa), p.pa_range.map(|[lo, hi]| format!("{lo}–{hi}"))),
        ],
        Button::new("sq-close-profile")
            .ghost()
            .small()
            .label("✕")
            .on_click(cx.listener(|this, _, _, cx| {
                this.team_ui.selected_player_id = None;
                cx.notify();
            })),
        lang,
    );

    let facts = profile_facts(
        vec![
            (l(lang, "Valor", "Value"), fmt_money(p.value)),
            (l(lang, "Salário", "Wage"), fmt_money(p.wage)),
            (l(lang, "Contrato até", "Contract ends"), or_dash(p.end.as_ref())),
            (l(lang, "Estatuto", "Status"), or_dash(p.status.as_ref())),
            (
                l(lang, "Altura", "Height"),
                p.height.map(|h| format!("{} cm", h.round() as i32)).unwrap_or_else(|| "—".into()),
            ),
            (
                l(lang, "Pé preferido", "Preferred foot"),
                foot_text(p.foot_side(), p.lf.map(to_u8), p.rf.map(to_u8), lang),
            ),
        ],
        cx,
    );

    let is_gk = p.pos.iter().any(|x| x == "GK");
    let traits = traits_sheet(
        |k| p.pers.get(ScoutPers::NAMES[k as usize]).map(|&v| to_u8(v)),
        |k| p.hid.get(ScoutHid::KEYS[k as usize]).map(|&v| to_u8(v)),
        lang,
        cx,
    );
    let main = div()
        .v_flex()
        .child(attr_sheet(|a| p.a.get(&a).map(|&v| to_u8(v)), is_gk, lang, cx))
        .when_some(traits, |d, t| d.child(t))
        .child(moneyball_and_traits_section(p, cohort, pvi, lang, cx));

    let role_rows = |title: &str, items: Vec<(PosGroup, &'static Role, u8)>, cx: &App| {
        let mut col = div().v_flex().child(profile_heading(title, cx));
        for (i, (_, r, sc)) in items.into_iter().enumerate() {
            let (tag, name) = (r.ab, role_name(r, lang));
            col = col.child(score_bar_row(tag, name, sc, i == 0, cx));
        }
        col
    };

    let mut slot_fits: Vec<_> = tactic
        .slots
        .iter()
        .map(|s| (s, slot_score(p, tactic, s, fit_mode)))
        .collect();
    slot_fits.sort_by_key(|a| std::cmp::Reverse(a.1));
    let mut fit_box = div().v_flex().child(profile_heading(
        l(lang, "Encaixe na tática atual (XI)", "Fit in current tactic (XI)"),
        cx,
    ));
    for (i, (s, sc)) in slot_fits.into_iter().take(5).enumerate() {
        let name = role_by_id(&s.ip)
            .map(|r| role_name(r, lang))
            .unwrap_or_else(|| s.ip.clone());
        fit_box = fit_box.child(score_bar_row(s.ip_code.clone(), name, sc, i == 0, cx));
    }

    let side = div()
        .v_flex()
        .child(position_map(profile_pos_ratings(p), lang, cx))
        .child(role_rows(
            l(lang, "Melhores papéis IP", "Best IP roles"),
            best_roles(p, Phase::Ip, 5, fit_mode),
            cx,
        ))
        .child(role_rows(
            l(lang, "Melhores papéis OOP", "Best OOP roles"),
            best_roles(p, Phase::Oop, 5, fit_mode),
            cx,
        ))
        .when(!tactic.slots.is_empty(), |d| d.child(fit_box));

    profile_overlay(
        viewport,
        header,
        facts,
        main,
        side,
        cx.listener(|this, _, _, cx| {
            this.team_ui.selected_player_id = None;
            cx.notify();
        }),
        cx,
    )
}

/// Orders present values ascending or descending, always before missing ones (incomparable
/// values, e.g. NaN, count as equal).
pub(super) fn cmp_opt<T: PartialOrd>(a: Option<T>, b: Option<T>, asc: bool) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a, b) {
        (Some(x), Some(y)) if asc => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
        (Some(x), Some(y)) => y.partial_cmp(&x).unwrap_or(Ordering::Equal),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

// ============================================================================
// 2. My Team › Best XI & Systems (`render_team_best_xi`)
// ============================================================================

