//! My Team screens:
//! - Squad (`render_team_squad`): CSV/HTML/JSON import, fmsave read, FM Bridge live refresh,
//!   search & position filter, 3 sortable table modes (Roles, Ability & Contract, Personality
//!   & Hidden), and a clickable FM-style Player Profile overlay (attributes, personality, best
//!   IP/OOP roles, positions, XI fit).
//! - Best XI (`render_team_best_xi`): slot suitability, better alt role, clickable recommended
//!   PIs, backup & U21 successor, and all systems ranked for the squad.
//! - Sell (`sell::render_team_sell`): open bids, sell-on clauses and the sale plan.
//! - Opponent (`render_team_opponent`): CSV/HTML import or FM Bridge next opponent, 9-sector
//!   comparison vs own XI, top 3 dangerous players + OIs, and 1-click game plan apply.

use crate::state::{NavSection, TacticTab, TeamTab, ToastKind};
use crate::views::generator::render_generator;
use crate::ArchitectApp;
use gpui_kit::component::input::{InputEvent, InputState};

use gpui_kit::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use ta_backend::pick_open_file;
use ta_core::data::l;
use ta_core::engine::hungarian::auto_pick_xi;
use ta_core::engine::parsers::{majority_club, parse_squad};
use ta_core::live::sim_model::sim_model;
use ta_core::types::{
    Lang, Player, PosGroup, Tactic,
};


mod best_xi;
mod ingest;
mod match_plan;
mod opp_suggestions;
mod opponent;
mod sell;
mod sell_peak;
mod squad;

pub use best_xi::*;
pub(crate) use ingest::*;
pub(crate) use match_plan::plan_banner;
pub use opponent::*;
pub use squad::*;

// ============================================================================
// View-Local State (`TeamViewState`) — embed as `pub team_ui: TeamViewState`
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SquadTableMode {
    #[default]
    Roles,
    Ability,
    Personality,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SquadSortCol {
    #[default]
    None,
    Name,
    Age,
    Ca,
    Pa,
    Value,
    Wage,
    ContractEnd,
    Sell,
    Pvi,
    Pers(&'static str),
    Hid(&'static str),
}

/// View-local UI state for My Team screens (Squad table mode/sort/filter/profile modal).
/// Implements `Default` for zero-friction embedding on `ArchitectApp`.
#[derive(Default)]
pub struct TeamViewState {
    pub squad_mode: SquadTableMode,
    pub squad_sort: SquadSortCol,
    pub squad_sort_asc: bool,
    pub pos_filter: Option<PosGroup>,
    /// "Sell candidates" chip: only players with a sell signal.
    pub sell_only: bool,
    /// "First team" chip: hide B / Reserve / Youth players (`team_slot > 0`).
    pub first_team_only: bool,
    /// Sell tab: also list the players to keep.
    pub sale_all: bool,
    /// Sell tab: the player whose buyers and steps are open.
    pub sale_open: Option<String>,
    pub search_query: String,
    pub search_input: Option<Entity<InputState>>,
    pub selected_player_id: Option<String>,
    /// Opponent plan FM scope toggle: `false` = Next Match (temporary, default), `true` = All Matches (permanent).
    pub opp_all_matches: bool,
    /// Recommended TI keys the user unchecked on the Opponent screen (all non-base items start checked).
    pub opp_excluded_ti: std::collections::BTreeSet<String>,
    /// TI keys already sent to FM for the current opponent (keeps Reset in FM available).
    pub opp_sent_keys: std::collections::BTreeSet<String>,
    /// Language the search placeholder was last set in (re-applied when it changes).
    search_placeholder_lang: Option<Lang>,
    _subs: Vec<Subscription>,
}

impl TeamViewState {
    pub fn clear_opponent_ui(&mut self) {
        self.opp_excluded_ti.clear();
        self.opp_sent_keys.clear();
    }
    /// Initializes `TeamViewState` with a live GPUI search `InputState` bound to `search_query`.
    pub fn with_search_input(window: &mut Window, cx: &mut Context<ArchitectApp>) -> Self {
        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
        });
        let sub = cx.subscribe(&search_input, |this, entity, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change | InputEvent::Blur) {
                let val = entity.read(cx).value().to_string();
                if this.team_ui.search_query != val {
                    this.team_ui.search_query = val;
                    cx.notify();
                }
            }
        });
        Self {
            search_input: Some(search_input),
            _subs: vec![sub],
            ..Self::default()
        }
    }

    pub fn toggle_sort(&mut self, col: SquadSortCol) {
        if self.squad_sort == col {
            self.squad_sort_asc = !self.squad_sort_asc;
        } else {
            self.squad_sort = col;
            self.squad_sort_asc = matches!(
                col,
                SquadSortCol::Name
                    | SquadSortCol::Age
                    | SquadSortCol::Value
                    | SquadSortCol::Wage
                    | SquadSortCol::ContractEnd
            );
        }
    }
}

// ============================================================================
// Shared Squad/Tactic Mutation Helpers
// ============================================================================

/// Syncs `animated_pitch` with the current `state.tactic`, `state.squad`, and `state.lang`.
pub(crate) fn sync_animated_pitch(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    let model = app
        .state
        .has_tactic()
        .then(|| sim_model(&app.state.match_tactic(), lang));
    let squad = app.state.squad.clone();
    app.animated_pitch.update(cx, |v, cx| {
        v.lang = lang;
        v.sync_squad(&squad);
        v.set_model(model);
        cx.notify();
    });
}

/// Loads a tactic into `app.state.tactic`, persists, syncs the animated pitch, and optionally
/// switches to `Tactic › Analyse`.
pub(crate) fn apply_tactic_to_app(
    app: &mut ArchitectApp,
    tactic: Tactic,
    open_analyser: bool,
    cx: &mut Context<ArchitectApp>,
) {
    app.state.tactic = tactic;
    app.selected_slot = Some(0);
    app.scout_ui.club_changed();
    if open_analyser {
        app.section = NavSection::Tactic;
        app.tactic_tab = TacticTab::Analyse;
    }
    sync_animated_pitch(app, cx);
    app.state.persist();
    cx.notify();
}

/// Replaces `state.squad` (and `my_club` when `club` is non-empty), drops XI picks of players
/// no longer in the squad, and auto-picks the XI of a loaded tactic when it ends up empty.
/// Callers persist.
pub(crate) fn replace_squad(
    app: &mut ArchitectApp,
    players: Vec<Player>,
    source: String,
    club: Option<String>,
    cx: &mut Context<ArchitectApp>,
) {
    let ids: HashSet<String> = players.iter().map(|p| p.id.clone()).collect();
    let untouched = app.state.is_auto_tactic();
    app.state.squad = players;
    app.training_ui.live_te = None;
    app.training_ui.live_training.clear();
    app.team_ui.sell_only = false;
    app.scout_ui.club_changed();
    app.scout_ui.invalidate_cache();
    app.state.squad_source = source;
    if let Some(club) = club.filter(|c| !c.is_empty()) {
        app.state.my_club = club;
    }
    crate::views::scouting::refresh_league_context(app);
    for s in &mut app.state.tactic.slots {
        if s.pid.as_ref().is_some_and(|pid| !ids.contains(pid)) {
            s.pid = None;
        }
    }
    if app.state.tactic.slots.iter().all(|s| s.pid.is_none()) && app.state.squad.len() >= 11 {
        auto_pick_xi(&mut app.state.tactic, &app.state.squad, app.state.fit_mode);
    }
    if untouched {
        app.state.auto_tactic = Some(app.state.tactic.clone());
    }
    sync_animated_pitch(app, cx);
}

/// Copies save data from `extras` onto `squad` players matched by FM unique id: save-only fields
/// (CA/PA, personality, hidden, contract, value, reputation, nation, loan) replace the current ones
/// when `overwrite`, else only fill gaps; positions/height/feet only ever fill gaps (live data may
/// be newer). Returns how many squad players matched.
pub(crate) fn fill_save_extras(squad: &mut [Player], extras: &[Player], overwrite: bool) -> usize {
    fn take<T: Clone>(cur: &mut T, new: &T, empty: impl Fn(&T) -> bool, overwrite: bool) {
        if !empty(new) && (overwrite || empty(cur)) {
            *cur = new.clone();
        }
    }
    let by_uid: HashMap<&str, &Player> = extras
        .iter()
        .filter_map(|p| p.uniq.as_deref().or(p.meta.uid.as_deref()).map(|u| (u, p)))
        .collect();
    let mut name_counts: HashMap<String, usize> = HashMap::new();
    for p in extras {
        let key = p.name.trim().to_ascii_lowercase();
        if !key.is_empty() {
            *name_counts.entry(key).or_insert(0) += 1;
        }
    }
    let by_unique_name: HashMap<String, &Player> = extras
        .iter()
        .filter_map(|p| {
            let key = p.name.trim().to_ascii_lowercase();
            (!key.is_empty() && name_counts.get(&key) == Some(&1)).then_some((key, p))
        })
        .collect();
    let ow = overwrite;
    let mut matched = 0;
    for p in squad {
        let id_key = p.uniq.as_deref().or(p.meta.uid.as_deref());
        let old = id_key
            .and_then(|u| by_uid.get(u).copied())
            .or_else(|| {
                if id_key.is_none() {
                    let key = p.name.trim().to_ascii_lowercase();
                    by_unique_name.get(&key).copied()
                } else {
                    None
                }
            });
        let Some(old) = old else {
            continue;
        };
        matched += 1;
        take(&mut p.uid, &old.uid, Option::is_none, false);
        take(&mut p.ca, &old.ca, Option::is_none, ow);
        take(&mut p.pa, &old.pa, Option::is_none, ow);
        take(&mut p.pa_range, &old.pa_range, Option::is_none, ow);
        take(&mut p.hid, &old.hid, BTreeMap::is_empty, ow);
        take(&mut p.pers, &old.pers, BTreeMap::is_empty, ow);
        take(&mut p.value, &old.value, Option::is_none, ow);
        take(&mut p.wage, &old.wage, Option::is_none, ow);
        take(&mut p.end, &old.end, Option::is_none, ow);
        take(&mut p.status, &old.status, Option::is_none, ow);
        take(&mut p.rep, &old.rep, Option::is_none, ow);
        take(&mut p.wrep, &old.wrep, Option::is_none, ow);
        take(&mut p.nat, &old.nat, Option::is_none, ow);
        take(&mut p.loan, &old.loan, Option::is_none, ow);
        take(&mut p.loan_from, &old.loan_from, Option::is_none, ow);
        take(&mut p.team_slot, &old.team_slot, Option::is_none, ow);
        take(&mut p.pos_r, &old.pos_r, BTreeMap::is_empty, false);
        take(&mut p.nat_pos, &old.nat_pos, Vec::is_empty, false);
        take(&mut p.height, &old.height, Option::is_none, false);
        take(&mut p.foot, &old.foot, Option::is_none, false);
        take(&mut p.lf, &old.lf, Option::is_none, false);
        take(&mut p.rf, &old.rf, Option::is_none, false);
        take(&mut p.stats, &old.stats, Option::is_none, false);
        take(&mut p.traits, &old.traits, Vec::is_empty, false);
        take(&mut p.sharpness, &old.sharpness, Option::is_none, ow);
    }
    matched
}

/// Parses CSV/HTML/TSV/pipe text into either `state.squad` or `state.opponent`.
pub(crate) fn ingest_squad_text(
    app: &mut ArchitectApp,
    text: &str,
    source_name: &str,
    force_opp: Option<bool>,
    cx: &mut Context<ArchitectApp>,
) {
    let lang = app.state.lang;
    let clean = text.trim_start_matches('\u{feff}');
    let mut parsed = parse_squad(clean, lang);
    if parsed.players.is_empty() {
        app.state.set_toast(
            format!(
                "{}{}",
                l(lang, "Não encontrei jogadores em ", "No players found in "),
                source_name
            ),
            ToastKind::Warn,
        );
        cx.notify();
        return;
    }

    for p in &mut parsed.players {
        if p.ca.is_none() {
            p.ca = p
                .meta
                .ca
                .as_deref()
                .and_then(|s| s.trim().parse::<f32>().ok());
        }
        if p.pa.is_none() {
            p.pa = p
                .meta
                .pa
                .as_deref()
                .and_then(|s| s.trim().parse::<f32>().ok());
        }
    }

    let mc = majority_club(&parsed.players);
    if force_opp.is_none() && mc.club.is_some() && mc.share < 0.6 {
        app.state.set_toast(
            l(
                lang,
                "Exportação com vários clubes ignorada para o plantel.",
                "Multi-club export ignored for squad.",
            ),
            ToastKind::Warn,
        );
        cx.notify();
        return;
    }

    let to_opp = match force_opp {
        Some(v) => v,
        None => {
            !app.state.my_club.is_empty()
                && mc
                    .club
                    .as_deref()
                    .is_some_and(|c| c != app.state.my_club.as_str())
        }
    };

    let count = parsed.players.len();
    // Stats/traits-only FM custom view imports enrich the existing squad without replacing attributes.
    if !to_opp
        && !app.state.squad.is_empty()
        && parsed.players.iter().all(|p| p.a.len() < 10)
        && parsed
            .players
            .iter()
            .any(|p| p.stats.is_some() || !p.traits.is_empty())
    {
        let mut updated = 0usize;
        for imp in &parsed.players {
            let imp_uid = imp
                .uniq
                .as_deref()
                .or(imp.uid.as_deref())
                .or(imp.meta.uid.as_deref());
            let imp_name = imp.name.trim().to_lowercase();
            let target = app.state.squad.iter_mut().find(|sp| {
                if let Some(u) = imp_uid {
                    let su = sp
                        .uniq
                        .as_deref()
                        .or(sp.uid.as_deref())
                        .or(sp.meta.uid.as_deref());
                    if su == Some(u) {
                        return true;
                    }
                }
                !imp_name.is_empty() && sp.name.trim().to_lowercase() == imp_name
            });
            if let Some(sp) = target {
                if let Some(st) = &imp.stats {
                    sp.stats = Some(st.clone());
                }
                for tr in &imp.traits {
                    if !sp.traits.contains(tr) {
                        sp.traits.push(tr.clone());
                    }
                }
                if sp.wage.is_none() && imp.wage.is_some() {
                    sp.wage = imp.wage;
                }
                if sp.value.is_none() && imp.value.is_some() {
                    sp.value = imp.value;
                }
                if sp.end.is_none() && imp.end.is_some() {
                    sp.end = imp.end.clone();
                }
                if sp.status.is_none() && imp.status.is_some() {
                    sp.status = imp.status.clone();
                }
                updated += 1;
            }
        }
        app.state.persist();
        app.state.set_toast(
            match lang {
                Lang::Pt => format!("Estatísticas/características atualizadas para {updated} jogadores."),
                Lang::En => format!("Updated match stats / traits for {updated} squad players."),
            },
            ToastKind::Success,
        );
        cx.notify();
        return;
    }
    if to_opp {
        let prev_key = app.state.opponent_key.clone();
        if app
            .state
            .set_opponent(parsed.players, source_name.to_string())
        {
            sync_animated_pitch(app, cx);
        }
        if app.state.opponent_key != prev_key {
            app.team_ui.clear_opponent_ui();
        }
        let club_str = mc
            .club
            .as_deref()
            .map(|c| format!(" {}", c))
            .unwrap_or_default();
        app.state.set_toast(
            match lang {
                Lang::Pt => format!("Adversário{}: {} jogadores — relatório pronto.", club_str, count),
                Lang::En => format!("Opponent{}: {} players — report ready.", club_str, count),
            },
            ToastKind::Success,
        );
    } else {
        replace_squad(app, parsed.players, source_name.to_string(), mc.club.clone(), cx);
        let club_str = mc
            .club
            .as_deref()
            .map(|c| format!(" — {}", c))
            .unwrap_or_default();
        app.state.set_toast(
            match lang {
                Lang::Pt => format!("Plantel{}: {} jogadores.", club_str, count),
                Lang::En => format!("Squad{}: {} players.", club_str, count),
            },
            ToastKind::Success,
        );
    }
    app.state.persist();
    cx.notify();
}

/// Opens a native OS file picker and imports a CSV/HTML/TSV/TXT/JSON squad or opponent file.
pub(crate) fn import_squad_from_picker(
    app: &mut ArchitectApp,
    force_opp: bool,
    cx: &mut Context<ArchitectApp>,
) {
    let lang = app.state.lang;
    let title = if force_opp {
        l(
            lang,
            "Escolher ficheiro do plantel adversário",
            "Choose opponent squad file",
        )
    } else {
        l(lang, "Escolher ficheiro do plantel", "Choose squad file")
    };
    let filters = &[
        ("Squad exports", &["csv", "html", "htm", "tsv", "txt", "json"][..]),
    ];
    let Some(path) = pick_open_file(title, filters) else {
        return;
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();

    if ext == "json" && !force_opp {
        match app.state.import_backup_path(&path) {
            Ok(msg) => {
                app.training_ui.live_te = None;
                sync_animated_pitch(app, cx);
                app.state.set_toast(msg, ToastKind::Success);
                cx.notify();
                return;
            }
            Err(_) => {
                // Fall through: might be a flat player array JSON (e.g. FMLibreEditor)
            }
        }
    }

    match std::fs::read_to_string(&path) {
        Ok(raw) => {
            if ext == "json" {
                if let Some(tsv) = flatten_json_players_to_tsv(&raw) {
                    ingest_squad_text(app, &tsv, &name, Some(force_opp), cx);
                } else {
                    app.state.set_toast(
                        l(lang, "Ficheiro JSON não reconhecido.", "Unrecognised JSON file."),
                        ToastKind::Error,
                    );
                    cx.notify();
                }
            } else {
                ingest_squad_text(app, &raw, &name, Some(force_opp), cx);
            }
        }
        Err(err) => {
            app.state
                .set_toast(format!("{}: {}", name, err), ToastKind::Error);
            cx.notify();
        }
    }
}


/// Dispatcher for the My Team tabs. Keeps the squad search placeholder in the UI language
/// (needs the `Window`, which the per-tab renders don't get).
pub fn render_team_tab(
    app: &mut ArchitectApp,
    window: &mut Window,
    cx: &mut Context<ArchitectApp>,
) -> AnyElement {
    let lang = app.state.lang;
    if app.team_ui.search_placeholder_lang != Some(lang) {
        if let Some(inp) = app.team_ui.search_input.clone() {
            let text = l(lang, "Filtrar por nome ou posição…", "Filter by player name or position…");
            inp.update(cx, |s, cx| s.set_placeholder(text, window, cx));
        }
        app.team_ui.search_placeholder_lang = Some(lang);
    }
    match app.team_tab {
        TeamTab::Squad => render_team_squad(app, window.viewport_size(), cx).into_any_element(),
        TeamTab::BestXi => render_team_best_xi(app, cx).into_any_element(),
        TeamTab::Opponent => render_team_opponent(app, cx).into_any_element(),
        TeamTab::Generator => render_generator(app, cx).into_any_element(),
        TeamTab::Sell => sell::render_team_sell(app, cx),
    }
}


#[cfg(test)]
mod tests;
