//! Scouting view: 100k+ player database loaded via `export_save_db` or CSV picker,
//! 11 preset pills, 5 collapsible filter groups (incl. dynamic `+ Attribute` rows),
//! Results vs Shortlist tabs, sortable paginated table, CSV export, Player Profile
//! overlay modal, Shortlist -> FM push, and the Scout in FM entry point (`scout_focus`).

use crate::state::{non_empty, AppState, BackendBridgeTransport, ToastKind};
use crate::widgets::common::{
    collapsible_card, empty_state_card, fmt_money, head_font, page_title, pal,
    panel, score_color, sort_header, truncate_graphemes,
};
use crate::widgets::profile::{
    attr_sheet, foot_text, moneyball_and_traits_section, position_map, profile_facts,
    profile_header, profile_heading, profile_overlay, score_bar_row, traits_sheet,
};
use crate::views::scout_clause::{clause_fact, clause_switch};
use crate::views::scout_focus::{self, FocusModal};
use crate::views::scout_filters::{self, num_filter, range_row, NumField};
use crate::views::scout_nations::{self, NationCounts, NationField};
use crate::views::scout_signings::{self, SigningsModal};
use crate::views::scout_similar::{self, SimilarCache};
use crate::views::scout_snapshots::{self, SnapshotState};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use crate::widgets::common::ToggleStyle;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use ta_backend::{
    export_save_db, latest_save, pick_open_file, pick_save_file, read_scout_db_bin_cache,
    scout_db_cache_key, write_scout_db_bin_cache,
};
use ta_core::data::{role_name, t};
use ta_core::planning::{
    apply_release_clauses, best_gain, best_roles, compute_league_context, game_date_from_info,
    infer_game_date, join_likelihood,
    merge_live_players_into_scout_db, parse_club_budget, parse_nations, parse_sale_offers,
    parse_save_league, parse_scout_db,
    reach_likelihood,
    scout_filter, scout_presets, Similar, JOIN_INTERESTED,
};
use ta_core::types::{
    Attr, AttrLookup, Lang, Phase,
    PosGroup, ScoutAttrFilter, ScoutContext, ScoutDb, ScoutFilter, ScoutMatch,
    ScoutPlayer, ScoutPosKey, ScoutSort, ShortlistEntry, SortDir,
};

const PAGE_SIZE: usize = 50;

/// Returns `(page, total_pages, start, end)` for a scouting results list, clamped so
/// `start <= end && end <= total_matches` always holds.
fn scout_page_window(total_matches: usize, raw_page: usize) -> (usize, usize, usize, usize) {
    let total_pages = total_matches.div_ceil(PAGE_SIZE).max(1);
    let page = raw_page.min(total_pages - 1);
    let start = page.saturating_mul(PAGE_SIZE).min(total_matches);
    let end = start.saturating_add(PAGE_SIZE).min(total_matches);
    (page, total_pages, start, end)
}

/// Persistent `InputState` handles for Scouting search text fields.
pub struct ScoutingInputs {
    pub search_q: Entity<InputState>,
    pub club_q: Entity<InputState>,
    pub nation_q: Entity<InputState>,
    pub club_nation_q: Entity<InputState>,
    /// Own value typed in the open numeric filter dropdown (`ScoutingViewState::num_open`).
    pub custom_q: Entity<InputState>,
    pub focus_name: Entity<InputState>,
    _subs: Vec<Subscription>,
}

impl ScoutingInputs {
    pub fn new(lang: Lang, window: &mut Window, cx: &mut Context<ArchitectApp>) -> Self {
        let search_q = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(lang.pick("Procurar nome do jogador…", "Search player name…"))
        });
        let club_q = cx.new(|cx| {
            InputState::new(window, cx).placeholder(lang.pick("Nome do clube…", "Club name…"))
        });
        let nation_search = lang.pick("Procurar nação…", "Search nation…");
        let nation_q = cx.new(|cx| InputState::new(window, cx).placeholder(nation_search));
        let club_nation_q = cx.new(|cx| InputState::new(window, cx).placeholder(nation_search));
        let custom_q = cx.new(|cx| {
            InputState::new(window, cx).placeholder(lang.pick("Outro valor…", "Own value…"))
        });
        let focus_name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Tactical Architect")
                .default_value("Tactical Architect")
        });

        let mut subs = Vec::new();
        subs.push(cx.subscribe(&search_q, |this, entity, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change | InputEvent::Blur) {
                let v = entity.read(cx).value().to_string();
                if this.scout_ui.filter.q != v {
                    this.scout_ui.filter.q = v;
                    this.scout_ui.page = 0;
                    this.scout_ui.invalidate_cache();
                    cx.notify();
                }
            }
        }));
        subs.push(cx.subscribe(&club_q, |this, entity, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change | InputEvent::Blur) {
                let v = entity.read(cx).value().to_string();
                if this.scout_ui.filter.club != v {
                    this.scout_ui.filter.club = v;
                    this.scout_ui.page = 0;
                    this.scout_ui.invalidate_cache();
                    cx.notify();
                }
            }
        }));
        for q in [&nation_q, &club_nation_q] {
            subs.push(cx.subscribe(q, |_, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            }));
        }
        subs.push(cx.subscribe(&custom_q, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                scout_filters::apply_custom(this, cx);
            }
        }));
        subs.push(cx.subscribe(&focus_name, |this, entity, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change | InputEvent::Blur) {
                if let Some(m) = &mut this.scout_ui.focus_modal {
                    m.name = truncate_graphemes(&entity.read(cx).value(), 25);
                }
            }
        }));

        Self {
            search_q,
            club_q,
            nation_q,
            club_nation_q,
            custom_q,
            focus_name,
            _subs: subs,
        }
    }

    pub fn sync_placeholders(&self, lang: Lang, window: &mut Window, cx: &mut App) {
        let nation_search = lang.pick("Procurar nação…", "Search nation…");
        self.search_q.update(cx, |st, cx| {
            st.set_placeholder(
                lang.pick("Procurar nome do jogador…", "Search player name…"),
                window,
                cx,
            );
        });
        self.club_q.update(cx, |st, cx| {
            st.set_placeholder(lang.pick("Nome do clube…", "Club name…"), window, cx);
        });
        self.nation_q.update(cx, |st, cx| {
            st.set_placeholder(nation_search, window, cx);
        });
        self.club_nation_q.update(cx, |st, cx| {
            st.set_placeholder(nation_search, window, cx);
        });
        self.custom_q.update(cx, |st, cx| {
            st.set_placeholder(lang.pick("Outro valor…", "Own value…"), window, cx);
        });
    }

    pub fn sync_filter(&self, f: &ScoutFilter, window: &mut Window, cx: &mut App) {
        let q = f.q.clone();
        let club = f.club.clone();
        self.search_q.update(cx, |st, cx| {
            if st.value().as_ref() != q.as_str() {
                st.set_value(q, window, cx);
            }
        });
        self.club_q.update(cx, |st, cx| {
            if st.value().as_ref() != club.as_str() {
                st.set_value(club, window, cx);
            }
        });
        if f.nation.is_none() {
            self.nation_q.update(cx, |st, cx| {
                if !st.value().is_empty() {
                    st.set_value("", window, cx);
                }
            });
        }
        if f.league.is_none() {
            self.club_nation_q.update(cx, |st, cx| {
                if !st.value().is_empty() {
                    st.set_value("", window, cx);
                }
            });
        }
    }
}

/// View-local UI state for Scouting.
pub struct ScoutingViewState {
    pub filter: ScoutFilter,
    pub preset: String,
    pub page: usize,
    pub show_shortlist: bool,
    pub open_player_id: Option<String>,
    pub focus_modal: Option<FocusModal>,
    /// "Signings package" modal (see `scout_signings`).
    pub signings: Option<SigningsModal>,
    /// My Team › Sell: sale plan of the loaded save.
    pub sale: Option<std::rc::Rc<ta_core::planning::SalePlan>>,
    pub last_err: Option<String>,
    /// A scouting DB load is running (prevents overlapping loads).
    pub loading: bool,
    /// Cache key (save path + mtime) of the DB in `state.scout_db`, when it came from a save.
    pub loaded_key: Option<String>,
    /// Opening Scouting already tried the binary cache this session.
    pub auto_load_tried: bool,
    pub inputs: Option<ScoutingInputs>,
    pub inputs_lang: Option<Lang>,
    pub cached_matches: Vec<ScoutMatch>,
    pub cache_dirty: bool,
    /// Players per nation in `state.scout_db`; rebuilt after `db_changed`.
    pub nation_counts: Option<NationCounts>,
    /// The missing nation names were already requested from FM for this DB.
    pub names_tried: bool,
    pub names_loading: bool,
    pub names_err: bool,
    pub names_gen: u64,
    /// Numeric filter whose dropdown is open, and the error for its own value.
    pub num_open: Option<NumField>,
    pub num_err: Option<String>,
    /// Similar players of the open profile (see `scout_similar`); cleared with the DB.
    pub similar: SimilarCache,
    /// "Changes since" readings of the loaded save and the picked baseline.
    pub snaps: SnapshotState,
}

impl Default for ScoutingViewState {
    fn default() -> Self {
        Self {
            filter: ScoutFilter::default(),
            preset: String::new(),
            page: 0,
            show_shortlist: false,
            open_player_id: None,
            focus_modal: None,
            signings: None,
            sale: None,
            last_err: None,
            loading: false,
            loaded_key: None,
            auto_load_tried: false,
            inputs: None,
            inputs_lang: None,
            cached_matches: Vec::new(),
            cache_dirty: true,
            nation_counts: None,
            names_tried: false,
            names_loading: false,
            names_err: false,
            names_gen: 0,
            num_open: None,
            num_err: None,
            similar: None,
            snaps: SnapshotState::default(),
        }
    }
}

impl ScoutingViewState {
    pub fn invalidate_cache(&mut self) {
        self.cache_dirty = true;
        self.sale = None;
    }

    /// The squad or the user's club changed: drop what was worked out for them.
    pub fn club_changed(&mut self) {
        self.signings = None;
        self.sale = None;
    }

    /// `state.scout_db` was replaced: drop everything derived from it.
    pub fn db_changed(&mut self, current_date: Option<&str>) {
        self.cache_dirty = true;
        self.club_changed();
        self.nation_counts = None;
        self.names_tried = false;
        self.names_loading = false;
        self.names_err = false;
        self.names_gen = self.names_gen.wrapping_add(1);
        self.num_open = None;
        self.num_err = None;
        self.similar = None;
        self.snaps.db_changed(self.loaded_key.as_deref(), current_date);
        if self.snaps.baseline.is_none() && self.filter.sort == ScoutSort::Growth {
            self.filter.sort = ScoutSort::Ca;
        }
    }
}

fn percentile_i64(mut vals: Vec<i64>, q: f32) -> Option<i64> {
    if vals.is_empty() {
        return None;
    }
    vals.sort_unstable();
    let idx = ((vals.len() as f32 * q) as usize).min(vals.len() - 1);
    Some(vals[idx])
}

/// Resolves the user's club name (as stored in `db.players`) and median `club_rep` in `db`:
/// 1) exact match on `my_club`,
/// 2) majority `club_uid` of the loaded `squad` matched by `uniq`/`uid` (handles short-name
///    differences such as `"Vit. Guimarães"` vs `"Vitória Sport Club"`),
/// 3) the save's managed `club_budget.club_uid` (works straight on Scouting without loading Squad).
fn resolve_my_club_in_db<'a>(
    db: &'a ScoutDb,
    my_club: &'a str,
    squad: &[ta_core::types::Player],
) -> (Option<&'a str>, Option<i32>) {
    let median_for = |iter: Box<dyn Iterator<Item = i32> + '_>| -> Option<i32> {
        let mut reps: Vec<i32> = iter.collect();
        if reps.is_empty() {
            return None;
        }
        reps.sort_unstable();
        Some(reps[reps.len() / 2])
    };

    let by_uid = |uid: &str| -> (Option<&'a str>, Option<i32>) {
        let mut reps = Vec::new();
        let mut club_name: Option<&'a str> = None;
        for p in db.players.iter().filter(|p| p.club_uid == uid) {
            if club_name.is_none() && !p.club.is_empty() {
                club_name = Some(p.club.as_str());
            }
            if let Some(r) = p.club_rep {
                reps.push(r);
            }
        }
        if reps.is_empty() {
            return (club_name, None);
        }
        reps.sort_unstable();
        (club_name, Some(reps[reps.len() / 2]))
    };

    let my_club_trim = my_club.trim();
    if !my_club_trim.is_empty() {
        let my_club_low = my_club_trim.to_lowercase();
        let rep = median_for(Box::new(
            db.players
                .iter()
                .filter(move |p| p.club_lower == my_club_low)
                .filter_map(|p| p.club_rep),
        ));
        if rep.is_some() {
            return (Some(my_club_trim), rep);
        }
    }

    if !squad.is_empty() {
        let ids: HashSet<&str> = squad
            .iter()
            .flat_map(|p| [p.uniq.as_deref(), p.uid.as_deref(), p.meta.uid.as_deref()])
            .flatten()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if !ids.is_empty() {
            let mut counts: HashMap<&str, usize> = HashMap::new();
            for p in &db.players {
                if !p.club_uid.is_empty() {
                    let matched = [p.uniq.as_deref(), p.uid.as_deref()]
                        .into_iter()
                        .flatten()
                        .any(|id| ids.contains(id));
                    if matched {
                        *counts.entry(p.club_uid.as_str()).or_default() += 1;
                    }
                }
            }
            if let Some((uid, _)) = counts
                .into_iter()
                .max_by_key(|&(uid, n)| (n, std::cmp::Reverse(uid)))
            {
                let (club, rep) = by_uid(uid);
                if rep.is_some() {
                    return (club.or(non_empty(my_club)), rep);
                }
            }
        }
    }

    if let Some(uid) = db.club_budget.as_ref().and_then(|b| b.club_uid) {
        let uid_str = uid.to_string();
        let (club, rep) = by_uid(&uid_str);
        if rep.is_some() {
            return (club.or(non_empty(my_club)), rep);
        }
    }

    (non_empty(my_club), None)
}

/// Save id of the user's club in the loaded database.
pub fn my_club_uid(app: &ArchitectApp) -> Option<String> {
    let db = app.state.scout_db.as_ref()?;
    let club = resolve_my_club_in_db(db, &app.state.my_club, &app.state.squad).0?.to_lowercase();
    let me = db.players.iter().find(|p| p.club_lower == club)?;
    Some(me.club_uid.clone())
}

/// Recomputes `state.league_ctx` from the loaded `scout_db` and current club/squad.
/// When a league context appears or changes and the user hasn't manually overridden the
/// Generator's objective, auto-syncs `gen_ui.config.expect` to the detected strength tier.
pub fn refresh_league_context(app: &mut ArchitectApp) {
    let prev_name = app.state.league_ctx.as_ref().map(|l| (l.name.clone(), l.strength_rank, l.club_count));
    let ctx = app.state.scout_db.as_ref().and_then(|db| {
        let uid = my_club_uid(app).unwrap_or_default();
        compute_league_context(db, &uid, &app.state.squad, app.state.lang)
    });
    if let Some(ref lg) = ctx {
        let key = (lg.name.clone(), lg.strength_rank, lg.club_count);
        if prev_name.as_ref() != Some(&key) && !app.gen_ui.expect_manual {
            app.gen_ui.config.expect = lg.suggested_expectation();
        }
    }
    app.state.league_ctx = ctx;
}

/// Updates the remembered sell-on clauses from a newly loaded save.
fn remember_sell_ons(app: &mut ArchitectApp) {
    // A guessed date (CSV import) cannot tell an older save from a newer one.
    if app.state.scout_db.as_ref().is_none_or(|db| db.date_guess) {
        return;
    }
    let Some(uid) = my_club_uid(app) else { return };
    if let Some(db) = &app.state.scout_db {
        ta_core::planning::track_sell_ons(&mut app.state.sell_ons, db, &uid);
        app.state.persist();
    }
}

/// Builds a `ScoutContext` from current app state and loaded `ScoutDb`.
pub fn build_scout_ctx<'a>(app: &'a ArchitectApp) -> ScoutContext<'a> {
    let squad = &app.state.squad;
    let pm: HashMap<&str, &ta_core::types::Player> =
        squad.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut xi_cas: Vec<f32> = app
        .state
        .tactic
        .slots
        .iter()
        .filter_map(|s| s.pid.as_deref().and_then(|id| pm.get(id)))
        .filter_map(|p| p.ca)
        .collect();
    if xi_cas.is_empty() {
        // No XI picked yet: the 11 best players stand in for it.
        xi_cas = squad.iter().filter_map(|p| p.ca).collect();
        xi_cas.sort_by(|a, b| b.total_cmp(a));
        xi_cas.truncate(11);
    }
    let xi_ca = if xi_cas.is_empty() {
        120
    } else {
        (xi_cas.iter().sum::<f32>() / xi_cas.len() as f32).round() as u16
    };

    let (date, cheap_value, bargain_value, my_club, my_rep) =
        if let Some(db) = &app.state.scout_db {
            let cheap = percentile_i64(
                db.players
                    .iter()
                    .filter(|p| p.age.unwrap_or(99) <= 19 && p.pa.unwrap_or(0) >= 150)
                    .filter_map(|p| p.value)
                    .collect(),
                0.35,
            )
            .or(Some(3_000_000));

            let bargain = percentile_i64(
                db.players
                    .iter()
                    .filter(|p| {
                        let age = p.age.unwrap_or(0);
                        (21..=29).contains(&age) && p.ca.unwrap_or(0) + 5 >= xi_ca
                    })
                    .filter_map(|p| p.value)
                    .collect(),
                0.30,
            );

            let (club, rep) = resolve_my_club_in_db(db, &app.state.my_club, squad);
            (db.date.as_deref(), cheap, bargain, club, rep)
        } else {
            (None, Some(3_000_000), None, non_empty(&app.state.my_club), None)
        };

    ScoutContext {
        date,
        my_club,
        tactic: app.state.has_tactic().then_some(&app.state.tactic),
        squad,
        xi_ca,
        cheap_value,
        bargain_value,
        my_rep,
        fit_mode: app.state.fit_mode,
        baseline: app.scout_ui.snaps.baseline.as_ref(),
    }
}

/// Removes the entry with `id` from the shortlist, with its FM unique id. Returns whether it was there.
fn unstar(state: &mut AppState, id: &str) -> bool {
    let Some(pos) = state.shortlist_entries.iter().position(|x| x.id == id) else {
        return false;
    };
    let e = state.shortlist_entries.remove(pos);
    if let Some(uid) = e.fm_uid() {
        state.shortlist.remove(&uid);
    }
    true
}

fn to_shortlist_entry(p: &ScoutPlayer) -> ShortlistEntry {
    let mut pos = Vec::new();
    let mut nat_pos = Vec::new();
    for g in PosGroup::ALL {
        if p.has_pos_group(g) {
            pos.push(g.code().to_string());
        }
        if p.has_nat_group(g) {
            nat_pos.push(g.code().to_string());
        }
    }
    ShortlistEntry {
        id: p.id.clone(),
        uniq: p.uniq.clone().or_else(|| p.uid.clone()),
        nat: p.nat,
        name: p.name.clone(),
        age: p.age,
        club: p.club.clone(),
        pos_raw: p.pos_raw.clone(),
        ca: p.ca,
        pa: p.pa,
        value: p.value,
        wage: p.wage,
        end: p.end.clone(),
        pos,
        nat_pos,
    }
}

/// How `spawn_load_scout_db` was triggered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScoutLoad {
    /// Scouting buttons: always loads (cache or fmsave), busy bar and toasts.
    Manual,
    /// Opening Scouting: loads only from a matching `db_cache.bin`, silently.
    CacheOnly,
    /// After "Read save now": loads (cache or fmsave) without the busy overlay, skipped when
    /// the DB of this exact save is already loaded; toasts only on finish/error.
    Background,
}

/// Parses an already-exported `SaveDb` off-thread into `state.scout_db` and updates the binary cache,
/// avoiding a second `fmsave` decompression when `spawn_read_save_now` already ran single-pass export.
pub fn spawn_parse_exported_scout_db(
    app: &mut ArchitectApp,
    raw: ta_backend::SaveDb,
    key: String,
    cx: &mut Context<ArchitectApp>,
) {
    if app.scout_ui.loading || app.scout_ui.loaded_key.as_deref() == Some(key.as_str()) {
        return;
    }
    app.scout_ui.loading = true;
    let lang = app.state.lang;
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res: Result<(ScoutDb, String), String> = cx
            .background_executor()
            .spawn(async move {
                if let Some(bytes) = read_scout_db_bin_cache(&key) {
                    if let Ok(db) = ScoutDb::from_cache_bytes(&bytes) {
                        scout_snapshots::record(&key, &db, false);
                        return Ok((db, key));
                    }
                }
                let mut db = parse_scout_db(&raw.players, lang, |_, _| {})?;
                db.nations = parse_nations(&raw.nations);
                apply_release_clauses(&mut db, &raw.clauses);
                db.club_budget = parse_club_budget(&raw.budget);
                db.offers = parse_sale_offers(&raw.offers);
                db.league = parse_save_league(&raw.league);
                if let Some(d) = game_date_from_info(&raw.info) {
                    db.date = Some(d);
                    db.date_guess = false;
                } else {
                    db.date = infer_game_date(&db.players);
                    db.date_guess = db.date.is_some();
                }
                db.save = raw.save;
                db.cached = raw.cached;
                let _ = db
                    .to_cache_bytes()
                    .and_then(|b| write_scout_db_bin_cache(&key, &b));
                scout_snapshots::record(&key, &db, true);
                Ok((db, key))
            })
            .await;

        let _ = this.update(cx, |this, cx| {
            this.scout_ui.loading = false;
            match res {
                Ok((db, key)) => {
                    let count = db.players.len();
                    let date = db.date.clone();
                    this.state.scout_db = Some(db);
                    this.scout_ui.loaded_key = Some(key);
                    this.scout_ui.page = 0;
                    this.scout_ui.db_changed(date.as_deref());
                    remember_sell_ons(this);
                    refresh_league_context(this);
                    this.state.set_toast(
                        format!(
                            "{} {}",
                            count,
                            this.state.lang.pick(
                                "jogadores carregados na Prospeção.",
                                "players loaded into Scouting."
                            )
                        ),
                        ToastKind::Success,
                    );
                }
                Err(err) => {
                    this.scout_ui.last_err = Some(err.clone());
                    this.state.set_toast(err, ToastKind::Error);
                }
            }
            cx.notify();
        });
    })
    .detach();
}

/// First visit this session: picks up the binary cache of the current save, if any.
pub fn load_cached_db_once(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    if app.state.scout_db.is_none() && !app.scout_ui.auto_load_tried {
        app.scout_ui.auto_load_tried = true;
        spawn_load_scout_db(app, ScoutLoad::CacheOnly, cx);
    }
}

/// Loads the entire save DB via `ta_backend::export_save_db` + `parse_scout_db` off-thread
/// (binary cache first). Ignored while another load is running.
pub fn spawn_load_scout_db(app: &mut ArchitectApp, mode: ScoutLoad, cx: &mut Context<ArchitectApp>) {
    if app.scout_ui.loading {
        return;
    }
    app.scout_ui.loading = true;
    let lang = app.state.lang;
    let custom = non_empty(&app.state.custom_save_dir).map(str::to_string);
    let loaded_key = app.scout_ui.loaded_key.clone();
    if mode == ScoutLoad::Manual {
        app.state.set_busy(
            lang.pick(
                "A ler todos os jogadores do save (fmsave)…",
                "Reading all players from save (fmsave)…",
            ),
            Some(0.25),
        );
        app.scout_ui.last_err = None;
    }
    cx.notify();

    cx.spawn(async move |this, cx| {
        // Ok(None): nothing to do (no cache in CacheOnly mode, or this save is already loaded).
        let res: Result<Option<(ScoutDb, String)>, String> = cx
            .background_executor()
            .spawn(async move {
                let info = latest_save(custom.as_deref()).ok_or_else(|| {
                    lang.pick(
                        "Nenhum save .fm encontrado nas pastas habituais.",
                        "No .fm save found in standard folders.",
                    )
                    .to_string()
                })?;
                let key = scout_db_cache_key(&info.path);
                if mode == ScoutLoad::Background && loaded_key.as_deref() == Some(key.as_str()) {
                    return Ok(None);
                }
                if let Some(bytes) = read_scout_db_bin_cache(&key) {
                    if let Ok(db) = ScoutDb::from_cache_bytes(&bytes) {
                        scout_snapshots::record(&key, &db, false);
                        return Ok(Some((db, key)));
                    }
                }
                if mode == ScoutLoad::CacheOnly {
                    return Ok(None);
                }
                let raw = export_save_db(&info.path)?;
                let mut db = parse_scout_db(&raw.players, lang, |_, _| {})?;
                db.nations = parse_nations(&raw.nations);
                apply_release_clauses(&mut db, &raw.clauses);
                db.club_budget = parse_club_budget(&raw.budget);
                db.offers = parse_sale_offers(&raw.offers);
                db.league = parse_save_league(&raw.league);
                if let Some(d) = game_date_from_info(&raw.info) {
                    db.date = Some(d);
                    db.date_guess = false;
                } else {
                    db.date = infer_game_date(&db.players);
                    db.date_guess = db.date.is_some();
                }
                db.save = raw.save;
                db.cached = raw.cached;
                let _ = db
                    .to_cache_bytes()
                    .and_then(|b| write_scout_db_bin_cache(&key, &b));
                scout_snapshots::record(&key, &db, true);
                Ok(Some((db, key)))
            })
            .await;

        let _ = this.update(cx, |this, cx| {
            this.scout_ui.loading = false;
            if mode == ScoutLoad::Manual {
                this.state.clear_busy();
            }
            match res {
                Ok(Some((db, key))) => {
                    let count = db.players.len();
                    let date = db.date.clone();
                    this.state.scout_db = Some(db);
                    this.scout_ui.loaded_key = Some(key);
                    this.scout_ui.page = 0;
                    this.scout_ui.db_changed(date.as_deref());
                    remember_sell_ons(this);
                    refresh_league_context(this);
                    if mode != ScoutLoad::CacheOnly {
                        this.state.set_toast(
                            format!(
                                "{} {}",
                                count,
                                this.state.lang.pick(
                                    "jogadores carregados na Prospeção.",
                                    "players loaded into Scouting."
                                )
                            ),
                            ToastKind::Success,
                        );
                    }
                }
                Ok(None) => {}
                // Opening Scouting stays silent; the manual buttons remain available.
                Err(_) if mode == ScoutLoad::CacheOnly => {}
                Err(err) => {
                    this.scout_ui.last_err = Some(err.clone());
                    this.state.set_toast(err, ToastKind::Error);
                }
            }
            cx.notify();
        });
    })
    .detach();
}

/// fmsave export with every player in the save (thousands of rows): belongs to Scouting, not the squad.
pub fn is_full_save_export(text: &str) -> bool {
    let head_end = text.char_indices().nth(5000).map_or(text.len(), |(i, _)| i);
    text.len() > 100_000
        && text[..head_end].contains("ability_current")
        && text.bytes().filter(|&b| b == b'\n').count() > 400
}

/// Imports a scouting CSV file via native file picker off-thread.
pub fn spawn_import_scout_csv(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    let Some(path) = pick_open_file(
        lang.pick("Importar CSV de prospeção", "Import scouting CSV"),
        &[("CSV", &["csv", "txt"])],
    ) else {
        return;
    };
    spawn_ingest_scout_path(app, path, cx);
}

/// Parses a scouting CSV (fmsave full export) off-thread into `state.scout_db`.
pub fn spawn_ingest_scout_path(
    app: &mut ArchitectApp,
    path: std::path::PathBuf,
    cx: &mut Context<ArchitectApp>,
) {
    let lang = app.state.lang;
    app.state.set_busy(
        lang.pick("A analisar CSV de prospeção…", "Parsing scouting CSV…"),
        Some(0.4),
    );
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res: Result<ScoutDb, String> = cx
            .background_executor()
            .spawn(async move {
                let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
                let mut db = parse_scout_db(&text, lang, |_, _| {})?;
                db.date = infer_game_date(&db.players);
                db.date_guess = db.date.is_some();
                db.save = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                Ok(db)
            })
            .await;

        let _ = this.update(cx, |this, cx| {
            this.state.clear_busy();
            match res {
                Ok(db) => {
                    let count = db.players.len();
                    let date = db.date.clone();
                    this.state.scout_db = Some(db);
                    this.scout_ui.loaded_key = None;
                    this.scout_ui.page = 0;
                    this.scout_ui.db_changed(date.as_deref());
                    remember_sell_ons(this);
                    this.state.set_toast(
                        format!(
                            "{} {}",
                            count,
                            this.state
                                .lang
                                .pick("jogadores importados.", "players imported.")
                        ),
                        ToastKind::Success,
                    );
                }
                Err(err) => {
                    this.scout_ui.last_err = Some(err.clone());
                    this.state.set_toast(err, ToastKind::Error);
                }
            }
            cx.notify();
        });
    })
    .detach();
}

fn spawn_live_refresh_scout_players(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    let targets: Vec<ShortlistEntry> = if app.scout_ui.show_shortlist {
        app.state.shortlist_entries.clone()
    } else {
        let Some(db) = &app.state.scout_db else {
            return;
        };
        let matches = &app.scout_ui.cached_matches;
        let (_, _, start, end) = scout_page_window(matches.len(), app.scout_ui.page);
        matches
            .get(start..end)
            .unwrap_or(&[])
            .iter()
            .filter_map(|m| db.players.get(m.index))
            .map(to_shortlist_entry)
            .collect()
    };
    if targets.is_empty() {
        app.state.set_toast(
            lang.pick(
                "Sem jogadores nesta página/lista para atualizar.",
                "No players on this page/shortlist to refresh.",
            ),
            ToastKind::Warn,
        );
        cx.notify();
        return;
    }

    let seed_ids = app.state.bridge_person_ids.clone();
    app.state.set_busy(
        lang.pick(
            "A atualizar jogadores ao vivo do FM27…",
            "Live refreshing players from FM27…",
        ),
        Some(0.35),
    );
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move {
                let mut client = BackendBridgeTransport::client(lang);
                client.seed_person_ids(&seed_ids);
                client.refresh_players_by_uniq(&targets, true, |_| {})
            })
            .await;

        let _ = this.update(cx, |this, cx| {
            this.state.clear_busy();
            let lang = this.state.lang;
            match res {
                Ok(r) => {
                    let live_players: Vec<_> =
                        r.refreshed.iter().map(|lp| lp.player.clone()).collect();
                    let updated = if let Some(db) = this.state.scout_db.as_mut() {
                        merge_live_players_into_scout_db(db, &live_players)
                    } else {
                        0
                    };
                    this.state.bridge_person_ids.extend(r.person_ids);
                    if updated > 0 {
                        this.scout_ui.similar = None;
                    }
                    this.scout_ui.invalidate_cache();
                    let missing = r.missing.len();
                    let kind = if updated > 0 {
                        ToastKind::Success
                    } else {
                        ToastKind::Warn
                    };
                    this.state.set_toast(
                        format!(
                            "{}: {} · {}: {}",
                            lang.pick("Atualizados ao vivo (FM)", "Live updated (FM)"),
                            updated,
                            lang.pick("não encontrados", "missing"),
                            missing
                        ),
                        kind,
                    );
                }
                Err(e) => {
                    this.state.set_toast(e.to_string(), ToastKind::Error);
                }
            }
            cx.notify();
        });
    })
    .detach();
}

fn spawn_push_shortlist_to_fm(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    let list = app.state.shortlist_entries.clone();
    if list.is_empty() {
        return;
    }
    app.state.set_busy(
        lang.pick("A enviar shortlist para o FM27…", "Pushing shortlist to FM27…"),
        Some(0.35),
    );
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move {
                let mut client = BackendBridgeTransport::client(lang);
                client.push_shortlist(&list, |_, _| {})
            })
            .await;

        let _ = this.update(cx, |this, cx| {
            this.state.clear_busy();
            match res {
                Ok(r) => this.state.set_toast(
                    format!(
                        "{}: {} · {}: {}",
                        this.state.lang.pick("Adicionados no FM", "Added in FM"),
                        r.added.len(),
                        this.state.lang.pick("não encontrados", "missing"),
                        r.missing.len()
                    ),
                    ToastKind::Success,
                ),
                Err(e) => this.state.set_toast(e.to_string(), ToastKind::Error),
            }
            cx.notify();
        });
    })
    .detach();
}

fn export_matches_csv(db: &ScoutDb, matches: &[ScoutMatch]) -> String {
    let mut lines = Vec::with_capacity(matches.len() + 1);
    lines.push("name,age,pos,club,ca,pa,value,wage,contract_end".to_string());
    for m in matches {
        if let Some(p) = db.players.get(m.index) {
            let esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
            lines.push(format!(
                "{},{},{},{},{},{},{},{},{}",
                esc(&p.name),
                p.age.map(|v| v.to_string()).unwrap_or_default(),
                esc(&p.pos_raw),
                esc(&p.club),
                p.ca.map(|v| v.to_string()).unwrap_or_default(),
                p.pa.map(|v| v.to_string()).unwrap_or_default(),
                p.value.map(|v| v.to_string()).unwrap_or_default(),
                p.wage.map(|v| v.to_string()).unwrap_or_default(),
                esc(&p.end),
            ));
        }
    }
    lines.join("\n")
}

/// Ensures cached scouting matches are up to date (call before rendering).
pub fn refresh_scout_cache_if_needed(app: &mut ArchitectApp) {
    if !app.scout_ui.cache_dirty {
        return;
    }
    if let Some(db) = &app.state.scout_db {
        let ctx = build_scout_ctx(app);
        let matches = scout_filter(db, &app.scout_ui.filter, &ctx, app.state.lang);
        app.scout_ui.cached_matches = matches;
    } else {
        app.scout_ui.cached_matches.clear();
    }
    app.scout_ui.cache_dirty = false;
}

/// Renders the Scouting screen.
pub fn render_scouting(
    app: &mut ArchitectApp,
    window: &mut Window,
    cx: &mut Context<ArchitectApp>,
) -> impl IntoElement {
    if app.scout_ui.inputs.is_none() {
        app.scout_ui.inputs = Some(ScoutingInputs::new(app.state.lang, window, cx));
        app.scout_ui.inputs_lang = Some(app.state.lang);
    } else if app.scout_ui.inputs_lang != Some(app.state.lang) {
        if let Some(inp) = &app.scout_ui.inputs {
            inp.sync_placeholders(app.state.lang, window, cx);
        }
        app.scout_ui.inputs_lang = Some(app.state.lang);
    }
    refresh_scout_cache_if_needed(app);
    scout_nations::prepare(app, cx);
    scout_similar::prepare(app);
    load_cached_db_once(app, cx);

    let lang = app.state.lang;
    let theme = cx.theme().clone();

    let Some(db) = app.state.scout_db.as_ref() else {
        let mut actions = div()
            .h_flex()
            .flex_wrap()
            .justify_center()
            .gap_2()
            .child(
                Button::new("scout-load-save")
                    .primary()
                    .small()
                    .disabled(app.scout_ui.loading)
                    .label(if app.scout_ui.loading {
                        lang.pick("A carregar jogadores…", "Loading players…")
                    } else {
                        lang.pick("Ler todos os jogadores do save", "Read every player in save")
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        spawn_load_scout_db(this, ScoutLoad::Manual, cx);
                    })),
            )
            .child(
                Button::new("scout-import-csv")
                    .outline()
                    .small()
                    .label(lang.pick("Importar CSV…", "Import CSV…"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        spawn_import_scout_csv(this, cx);
                    })),
            );
        if let Some(err) = &app.scout_ui.last_err {
            actions = actions.child(
                div()
                    .w_full()
                    .pt_2()
                    .text_xs()
                    .text_color(theme.warning)
                    .text_center()
                    .child(t(lang, err)),
            );
        }
        return div()
            .v_flex()
            .w_full()
            .gap_3()
            .child(
                div()
                    .v_flex()
                    .gap_1()
                    .child(page_title(lang.pick("Prospeção", "Scouting"), cx))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(lang.pick(
                                "Todos os jogadores do save, com atributos, CA/PA, personalidade, contrato e valor.",
                                "Every player in your save, with attributes, CA/PA, personality, contract and value.",
                            )),
                    ),
            )
            .child(empty_state_card(
                lang.pick("Carregar base de dados de prospeção", "Load scouting database"),
                lang.pick(
                    "Lê todos os jogadores do save (100k+) via fmsave com cache automática, ou importe um CSV de jogadores.",
                    "Reads every player from your FM27 save (100k+) via cached fmsave, or import a players CSV directly.",
                ),
                Some(actions.into_any_element()),
                cx,
            ));
    };

    let ctx = build_scout_ctx(app);
    let presets = scout_presets(&ctx, lang);
    let matches = &app.scout_ui.cached_matches;
    let total_matches = matches.len();
    let (page, total_pages, page_start, page_end) =
        scout_page_window(total_matches, app.scout_ui.page);
    let shortlist_ids: HashSet<&str> = app
        .state
        .shortlist_entries
        .iter()
        .map(|s| s.id.as_str())
        .collect();

    // Top bar
    let meta_str = format!(
        "{} {} · {} · {} {} ({})",
        db.players.len(),
        lang.pick("jogadores", "players"),
        db.save,
        lang.pick("data", "date"),
        db.date.as_deref().unwrap_or("—"),
        if db.cached {
            lang.pick("cache", "cached").to_string()
        } else {
            format!("{:.1}s", db.parse_ms as f64 / 1000.0)
        }
    );

    let live_targets_empty = if app.scout_ui.show_shortlist {
        app.state.shortlist_entries.is_empty()
    } else {
        total_matches == 0
    };

    let top_bar = div()
        .h_flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            div()
                .v_flex()
                .min_w_0()
                .gap(px(2.0))
                .child(page_title(lang.pick("Prospeção", "Scouting"), cx))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(meta_str),
                ),
        )
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("scout-refresh")
                        .outline()
                        .small()
                        .label(lang.pick("Atualizar do save", "Refresh from save"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            spawn_load_scout_db(this, ScoutLoad::Manual, cx);
                        })),
                )
                .child(
                    Button::new("scout-live-refresh")
                        .outline()
                        .small()
                        .disabled(live_targets_empty)
                        .label(lang.pick("Atualizar ao vivo (FM)", "Live refresh (FM)"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            spawn_live_refresh_scout_players(this, cx);
                        })),
                )
                .child(
                    Button::new("scout-csv-in")
                        .outline()
                        .small()
                        .label(lang.pick("Importar CSV", "Import CSV"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            spawn_import_scout_csv(this, cx);
                        })),
                )
                .child(
                    Button::new("scout-csv-out")
                        .outline()
                        .small()
                        .label(lang.pick("Exportar CSV", "Export CSV"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let Some(db) = &this.state.scout_db else {
                                return;
                            };
                            let title = this
                                .state
                                .lang
                                .pick("Exportar resultados CSV", "Export results CSV");
                            if let Some(path) =
                                pick_save_file(title, "scouting_results.csv", &[("CSV", &["csv"])])
                            {
                                let csv = export_matches_csv(db, &this.scout_ui.cached_matches);
                                match std::fs::write(&path, csv) {
                                    Ok(()) => this.state.set_toast(
                                        format!(
                                            "{}: {}",
                                            this.state.lang.pick("CSV exportado", "CSV exported"),
                                            path.display()
                                        ),
                                        ToastKind::Success,
                                    ),
                                    Err(e) => {
                                        this.state.set_toast(e.to_string(), ToastKind::Error);
                                    }
                                }
                                cx.notify();
                            }
                        })),
                )
                .when(!app.state.shortlist_entries.is_empty(), |d| {
                    d.child(
                        Button::new("scout-push-shortlist")
                            .primary()
                            .small()
                            .label(lang.pick("Shortlist → FM", "Shortlist → FM"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                spawn_push_shortlist_to_fm(this, cx);
                            })),
                    )
                })
                .child(
                    Button::new("scout-open-signings")
                        .outline()
                        .small()
                        .label(lang.pick("Pacote de contratações", "Signings package"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            scout_signings::open(this, window, cx);
                        })),
                )
                .child(
                    Button::new("scout-open-focus")
                        .outline()
                        .small()
                        .label(lang.pick("Observar no FM (Focus)", "Scout in FM (Focus)"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            scout_focus::open(this, window, cx);
                        })),
                ),
        );

    // 11 Preset pills
    let mut preset_row = div().h_flex().flex_wrap().gap_1();
    for (i, pre) in presets.iter().enumerate() {
        let key = pre.key.to_string();
        let filt = pre.filter.clone();
        let active = app.scout_ui.preset == pre.key;
        // Presets that need the squad rank by gain over the tactic's current starters.
        let can_rank_gain = !app.state.squad.is_empty() && app.state.has_tactic();
        let disabled = (pre.need_squad && !can_rank_gain)
            || (pre.need_my_club && ctx.my_rep.is_none());
        preset_row = preset_row.child(
            Button::new(("scout-preset", i))
                .xsmall()
                .label(format!("{} {}", pre.icon, pre.name))
                .disabled(disabled)
                .toggle_style(active)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.scout_ui.preset = key.clone();
                    this.scout_ui.filter = filt.clone();
                    this.scout_ui.page = 0;
                    this.scout_ui.show_shortlist = false;
                    this.scout_ui.num_open = None;
                    this.scout_ui.num_err = None;
                    if let Some(inp) = &this.scout_ui.inputs {
                        inp.sync_filter(&this.scout_ui.filter, window, cx);
                    }
                    this.scout_ui.invalidate_cache();
                    cx.notify();
                })),
        );
    }

    // Left Filters Panel (5 collapsible groups)
    let f = &app.scout_ui.filter;
    let inputs = app.scout_ui.inputs.as_ref().unwrap();

    // Group 1: Player
    let mut pos_chips = div().h_flex().flex_wrap().gap_1().child(
        Button::new("sf-pos-all")
            .xsmall()
            .label(lang.pick("Todas", "All"))
            .toggle_style(f.pos.is_none())
            .on_click(cx.listener(|this, _, _, cx| {
                this.scout_ui.filter.pos = None;
                this.scout_ui.page = 0;
                this.scout_ui.invalidate_cache();
                cx.notify();
            })),
    );
    for g in PosGroup::ALL {
        let active = f.pos == Some(g);
        pos_chips = pos_chips.child(
            Button::new(("sf-pos", g.index()))
                .xsmall()
                .label(g.code())
                .toggle_style(active)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.scout_ui.filter.pos = Some(g);
                    this.scout_ui.page = 0;
                    this.scout_ui.invalidate_cache();
                    cx.notify();
                })),
        );
    }

    let player_group_body = div()
        .v_flex()
        .gap_2()
        .child(Input::new(&inputs.search_q))
        .child(range_row(app, NumField::AgeMin, NumField::AgeMax, cx))
        .child(range_row(app, NumField::CaMin, NumField::CaMax, cx))
        .child(range_row(app, NumField::PaMin, NumField::PaMax, cx))
        .child(pos_chips)
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_1()
                .child(scout_filters::pos_level_filter(f, lang, cx))
                .child(scout_filters::foot_filter(f, lang, cx))
                .child(num_filter(app, NumField::HeightMin, cx)),
        )
        .child(scout_snapshots::since_filter(app, lang, cx))
        .child(scout_nations::nation_picker(app, NationField::Nationality, cx))
        .children(scout_nations::names_hint(app, cx));

    let g1 = collapsible_card(
        "sf-g1",
        lang.pick("1. Jogador", "1. Player"),
        None,
        app.state.is_panel_collapsed("scout-g1"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("scout-g1");
            cx.notify();
        }),
        player_group_body,
        cx,
    );

    // Group 2: Club, contract & value
    let club_group_body = div()
        .v_flex()
        .gap_2()
        .child(Input::new(&inputs.club_q))
        .child(scout_nations::nation_picker(app, NationField::ClubCountry, cx))
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_1()
                .child(num_filter(app, NumField::ValueMax, cx))
                .child(num_filter(app, NumField::WageMax, cx))
                .child(num_filter(app, NumField::EndMonths, cx))
                .child(scout_filters::loan_filter(f, lang, cx)),
        )
        .child(
            Switch::new("sf-free")
                .checked(f.free)
                .label(lang.pick("Só jogadores livres", "Free agents only"))
                .on_change(cx.listener(|this, v: &bool, _, cx| {
                    this.scout_ui.filter.free = *v;
                    this.scout_ui.page = 0;
                    this.scout_ui.invalidate_cache();
                    cx.notify();
                })),
        )
        .child(
            Switch::new("sf-excl-mine")
                .checked(f.exclude_mine)
                .label(lang.pick("Excluir o meu clube", "Exclude my club"))
                .on_change(cx.listener(|this, v: &bool, _, cx| {
                    this.scout_ui.filter.exclude_mine = *v;
                    this.scout_ui.page = 0;
                    this.scout_ui.invalidate_cache();
                    cx.notify();
                })),
        )
        .child(join_switch(f.join_min.is_some(), ctx.my_rep.is_some(), lang, cx))
        .child(clause_switch(f.clause_within_value, lang, cx));

    let g2 = collapsible_card(
        "sf-g2",
        lang.pick("2. Clube, contrato e valor", "2. Club, contract & value"),
        None,
        app.state.is_panel_collapsed("scout-g2"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("scout-g2");
            cx.notify();
        }),
        club_group_body,
        cx,
    );

    // Group 3: Personality & hidden
    let pers_group_body = div()
        .h_flex()
        .flex_wrap()
        .gap_1()
        .child(num_filter(app, NumField::ProfMin, cx))
        .child(num_filter(app, NumField::DetMin, cx))
        .child(num_filter(app, NumField::ConsMin, cx))
        .child(num_filter(app, NumField::ImpMin, cx))
        .child(num_filter(app, NumField::InjMax, cx))
        .child(num_filter(app, NumField::LikelyMin, cx));

    let g3 = collapsible_card(
        "sf-g3",
        lang.pick("3. Personalidade e ocultos", "3. Personality & hidden"),
        None,
        app.state.is_panel_collapsed("scout-g3"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("scout-g3");
            cx.notify();
        }),
        pers_group_body,
        cx,
    );

    // Group 4: Dynamic minimum attribute rows
    let mut attr_rows = div().v_flex().gap_1();
    for (i, row) in f.attrs.iter().enumerate() {
        let cur_attr = row.k.unwrap_or(Attr::Pac);
        attr_rows = attr_rows.child(
            div()
                .h_flex()
                .items_center()
                .gap_1()
                .child(div().flex_1().min_w_0().child(scout_filters::attr_key_filter(i, cur_attr, lang, cx)))
                .child(num_filter(app, NumField::AttrMin(i), cx))
                .child(
                    Button::new(("sf-attr-del", i))
                        .ghost()
                        .xsmall()
                        .label("×")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if i < this.scout_ui.filter.attrs.len() {
                                this.scout_ui.filter.attrs.remove(i);
                                this.scout_ui.num_open = None;
                                this.scout_ui.num_err = None;
                                this.scout_ui.preset.clear();
                                this.scout_ui.page = 0;
                                this.scout_ui.invalidate_cache();
                                cx.notify();
                            }
                        })),
                ),
        );
    }
    attr_rows = attr_rows.child(
        Button::new("sf-attr-add")
            .outline()
            .xsmall()
            .label(lang.pick("+ Atributo", "+ Attribute"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.scout_ui.filter.attrs.push(ScoutAttrFilter {
                    k: Some(Attr::Pac),
                    min: Some(14),
                });
                this.scout_ui.page = 0;
                this.scout_ui.invalidate_cache();
                cx.notify();
            })),
    );
    let g4 = collapsible_card(
        "sf-g4",
        format!(
            "4. {} ({})",
            lang.pick("Atributos mínimos", "Minimum attributes"),
            f.attrs.len()
        ),
        None,
        app.state.is_panel_collapsed("scout-g4"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("scout-g4");
            cx.notify();
        }),
        attr_rows,
        cx,
    );

    // Group 5: Role fit
    let role_group_body = div()
        .v_flex()
        .gap_2()
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                .child(div().flex_1().min_w(px(120.0)).child(scout_filters::role_filter(f, lang, cx)))
                .when(f.role.is_some(), |d| d.child(num_filter(app, NumField::RoleMin, cx))),
        );
    let g5 = collapsible_card(
        "sf-g5",
        lang.pick("5. Papel tático", "5. Tactical role"),
        None,
        app.state.is_panel_collapsed("scout-g5"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("scout-g5");
            cx.notify();
        }),
        role_group_body,
        cx,
    );

    let filters_col = div()
        .v_flex()
        .w(px(260.0))
        .flex_shrink_0()
        .gap_2()
        .child(
            div()
                .h_flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .font_family(head_font())
                        .text_size(px(16.0))
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(lang.pick("FILTROS", "FILTERS")),
                )
                .child(
                    Button::new("sf-reset")
                        .ghost()
                        .xsmall()
                        .label(lang.pick("Limpar", "Clear"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.scout_ui.filter = ScoutFilter::default();
                            this.scout_ui.preset.clear();
                            this.scout_ui.page = 0;
                            this.scout_ui.num_open = None;
                            this.scout_ui.num_err = None;
                            if let Some(inp) = &this.scout_ui.inputs {
                                inp.sync_filter(&this.scout_ui.filter, window, cx);
                            }
                            this.scout_ui.invalidate_cache();
                            cx.notify();
                        })),
                ),
        )
        .child(g1)
        .child(g2)
        .child(g3)
        .child(g4)
        .child(g5);

    // Right Table Panel (Results vs Shortlist)
    let sort_btn = |id: &'static str, sort: ScoutSort, lbl: &'static str, cur_sort: ScoutSort, cur_dir: SortDir, cx: &mut Context<ArchitectApp>| {
        sort_header(id, lbl, cur_sort == sort, cur_dir == SortDir::Asc, cx)
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.scout_ui.filter.sort == sort {
                    this.scout_ui.filter.dir = match this.scout_ui.filter.dir {
                        SortDir::Asc => SortDir::Desc,
                        SortDir::Desc => SortDir::Asc,
                    };
                } else {
                    this.scout_ui.filter.sort = sort;
                    this.scout_ui.filter.dir = SortDir::Desc;
                }
                this.scout_ui.page = 0;
                this.scout_ui.invalidate_cache();
                cx.notify();
            }))
    };

    let cur_sort = f.sort;
    let cur_dir = f.dir;
    let show_growth = !app.scout_ui.show_shortlist && ctx.baseline.is_some();
    let growth_head = show_growth.then(|| {
        div()
            .h_flex()
            .w(px(scout_snapshots::COL_GROWTH))
            .flex_shrink_0()
            .overflow_hidden()
            .child(sort_btn("th-growth", ScoutSort::Growth, "ΔCA", cur_sort, cur_dir, cx))
    });
    let show_join = !app.scout_ui.show_shortlist && shows_join(f, &ctx);
    let join_head = show_join.then(|| {
        div().h_flex().w(px(COL_NUM)).flex_shrink_0().overflow_hidden().child(sort_btn(
            "th-join",
            ScoutSort::Join,
            lang.pick("Vir %", "Join %"),
            cur_sort,
            cur_dir,
            cx,
        ))
    });
    let table_head = div()
        .h_flex()
        .items_center()
        .gap(px(COL_GAP))
        .pb_1()
        .border_b_1()
        .border_color(theme.border)
        .child(div().w(px(COL_STAR)).flex_shrink_0().text_xs().text_color(theme.muted_foreground).child("☆"))
        .child(div().h_flex().flex_1().min_w(px(COL_NAME_MIN)).overflow_hidden().child(sort_btn("th-name", ScoutSort::Name, lang.pick("Nome", "Name"), cur_sort, cur_dir, cx)))
        .child(div().h_flex().w(px(COL_AGE)).flex_shrink_0().overflow_hidden().child(sort_btn("th-age", ScoutSort::Age, lang.pick("Id.", "Age"), cur_sort, cur_dir, cx)))
        .child(div().w(px(COL_POS)).flex_shrink_0().text_xs().text_color(theme.muted_foreground).child("Pos"))
        .child(div().flex_1().min_w(px(COL_CLUB_MIN)).text_xs().text_color(theme.muted_foreground).truncate().child(lang.pick("Clube", "Club")))
        .child(div().h_flex().w(px(COL_NUM)).flex_shrink_0().overflow_hidden().child(sort_btn("th-ca", ScoutSort::Ca, "CA", cur_sort, cur_dir, cx)))
        .child(div().h_flex().w(px(COL_NUM)).flex_shrink_0().overflow_hidden().child(sort_btn("th-pa", ScoutSort::Pa, "PA", cur_sort, cur_dir, cx)))
        .children(growth_head)
        .children(join_head)
        .child(div().h_flex().w(px(COL_MONEY)).flex_shrink_0().overflow_hidden().child(sort_btn("th-val", ScoutSort::Value, lang.pick("Valor", "Value"), cur_sort, cur_dir, cx)))
        .child(div().h_flex().w(px(COL_MONEY)).flex_shrink_0().overflow_hidden().child(sort_btn("th-wage", ScoutSort::Wage, lang.pick("Sal.", "Wage"), cur_sort, cur_dir, cx)))
        .child(div().h_flex().w(px(COL_END)).flex_shrink_0().overflow_hidden().child(sort_btn("th-end", ScoutSort::End, lang.pick("Contr.", "End"), cur_sort, cur_dir, cx)));

    let mut rows_box = div().v_flex();
    if app.scout_ui.show_shortlist {
        for (row_i, entry) in app.state.shortlist_entries.iter().enumerate() {
            let pid = entry.id.clone();
            let pid_star = entry.id.clone();
            rows_box = rows_box.child(
                div()
                    .id(("sl-row", row_i))
                    .h_flex()
                    .items_center()
                    .gap(px(COL_GAP))
                    .py_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.scout_ui.open_player_id = Some(pid.clone());
                        cx.notify();
                    }))
                    .child(
                        div().w(px(COL_STAR)).flex_shrink_0().child(
                            Button::new(("sl-star", row_i))
                                .ghost()
                                .xsmall()
                                .label("★")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    unstar(&mut this.state, &pid_star);
                                    this.state.persist();
                                    cx.notify();
                                })),
                        ),
                    )
                    .child(div().flex_1().min_w(px(COL_NAME_MIN)).text_xs().font_semibold().truncate().child(entry.name.clone()))
                    .child(div().w(px(COL_AGE)).flex_shrink_0().text_xs().child(entry.age.map(|v| v.to_string()).unwrap_or_else(|| "—".into())))
                    .child(div().w(px(COL_POS)).flex_shrink_0().text_xs().text_color(theme.muted_foreground).truncate().child(entry.pos_raw.clone()))
                    .child(div().flex_1().min_w(px(COL_CLUB_MIN)).text_xs().text_color(theme.muted_foreground).truncate().child(if entry.club.is_empty() { lang.pick("livre", "free").to_string() } else { entry.club.clone() }))
                    .child(div().w(px(COL_NUM)).flex_shrink_0().text_xs().font_semibold().child(entry.ca.map(|v| v.to_string()).unwrap_or_else(|| "—".into())))
                    .child(div().w(px(COL_NUM)).flex_shrink_0().text_xs().child(entry.pa.map(|v| v.to_string()).unwrap_or_else(|| "—".into())))
                    .child(div().w(px(COL_MONEY)).flex_shrink_0().text_xs().child(fmt_money(entry.value.map(|v| v as f64))))
                    .child(div().w(px(COL_MONEY)).flex_shrink_0().text_xs().child(fmt_money(entry.wage.map(|v| v as f64))))
                    .child(div().w(px(COL_END)).flex_shrink_0().text_xs().text_color(theme.muted_foreground).truncate().child(entry.end.clone())),
            );
        }
    } else {
        for (offset, m) in matches
            .get(page_start..page_end)
            .unwrap_or(&[])
            .iter()
            .enumerate()
        {
            let Some(p) = db.players.get(m.index) else {
                continue;
            };
            let starred = shortlist_ids.contains(p.id.as_str());
            let pid_open = p.id.clone();
            let entry_star = to_shortlist_entry(p);
            let pid_star = p.id.clone();
            let growth_cell = ctx
                .baseline
                .map(|b| scout_snapshots::growth_cell(m.growth, &b.date, offset, lang, cx));
            let join_cell = show_join.then(|| join_cell(p, m.join, &ctx, offset, lang));

            rows_box = rows_box.child(
                div()
                    .id(("sc-row", offset))
                    .h_flex()
                    .items_center()
                    .gap(px(COL_GAP))
                    .py_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.scout_ui.open_player_id = Some(pid_open.clone());
                        cx.notify();
                    }))
                    .child(
                        div().w(px(COL_STAR)).flex_shrink_0().child(
                            Button::new(("sc-star", offset))
                                .ghost()
                                .xsmall()
                                .label(if starred { "★" } else { "☆" })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !unstar(&mut this.state, &pid_star) {
                                        if let Some(uid) = entry_star.fm_uid() {
                                            this.state.shortlist.insert(uid);
                                        }
                                        this.state.shortlist_entries.push(entry_star.clone());
                                    }
                                    this.state.persist();
                                    cx.notify();
                                })),
                        ),
                    )
                    .child(div().flex_1().min_w(px(COL_NAME_MIN)).text_xs().font_semibold().truncate().child(p.name.clone()))
                    .child(div().w(px(COL_AGE)).flex_shrink_0().text_xs().child(p.age.map(|v| v.to_string()).unwrap_or_else(|| "—".into())))
                    .child(div().w(px(COL_POS)).flex_shrink_0().text_xs().text_color(theme.muted_foreground).truncate().child(p.pos_raw.clone()))
                    .child(div().flex_1().min_w(px(COL_CLUB_MIN)).text_xs().text_color(theme.muted_foreground).truncate().child(if p.club.is_empty() { lang.pick("livre", "free").to_string() } else { p.club.clone() }))
                    .child(div().w(px(COL_NUM)).flex_shrink_0().text_xs().font_semibold().child(p.ca.map(|v| v.to_string()).unwrap_or_else(|| "—".into())))
                    .child(div().w(px(COL_NUM)).flex_shrink_0().text_xs().child(p.pa.map(|v| v.to_string()).unwrap_or_else(|| "—".into())))
                    .children(growth_cell)
                    .children(join_cell)
                    .child(div().w(px(COL_MONEY)).flex_shrink_0().text_xs().child(fmt_money(p.value.map(|v| v as f64))))
                    .child(div().w(px(COL_MONEY)).flex_shrink_0().text_xs().child(fmt_money(p.wage.map(|v| v as f64))))
                    .child(div().w(px(COL_END)).flex_shrink_0().text_xs().text_color(theme.muted_foreground).truncate().child(p.end.clone())),
            );
        }
    }

    let table_panel = panel(cx)
        .flex_1()
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .h_flex()
                        .gap_1()
                        .child(
                            Button::new("sc-tab-res")
                                .xsmall()
                                .label(format!("{} ({})", lang.pick("Resultados", "Results"), total_matches))
                                .toggle_style(!app.scout_ui.show_shortlist)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.scout_ui.show_shortlist = false;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("sc-tab-sl")
                                .xsmall()
                                .label(format!(
                                    "★ {} ({})",
                                    lang.pick("Lista de observação", "Shortlist"),
                                    app.state.shortlist_entries.len()
                                ))
                                .toggle_style(app.scout_ui.show_shortlist)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.scout_ui.show_shortlist = true;
                                    cx.notify();
                                })),
                        ),
                )
                .when(!app.scout_ui.show_shortlist && total_pages > 1, |d| {
                    d.child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("sc-prev")
                                    .outline()
                                    .xsmall()
                                    .disabled(page == 0)
                                    .label("‹")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.scout_ui.page = page.saturating_sub(1);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(format!("{} / {}", page + 1, total_pages)),
                            )
                            .child(
                                Button::new("sc-next")
                                    .outline()
                                    .xsmall()
                                    .disabled(page + 1 >= total_pages)
                                    .label("›")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.scout_ui.page = (page + 1).min(total_pages - 1);
                                        cx.notify();
                                    })),
                            ),
                    )
                }),
        )
        .child(table_head)
        .child(rows_box);

    // Optional Player Profile Modal
    let open_player = app
        .scout_ui
        .open_player_id
        .as_deref()
        .and_then(|id| db.players.iter().find(|p| p.id == id));
    let viewport = window.viewport_size();
    let similar = scout_similar::cached(&app.scout_ui.similar, app.scout_ui.open_player_id.as_deref().unwrap_or(""));
    let profile_modal =
        open_player.map(|p| render_player_profile_modal(p, db, &ctx, similar, lang, viewport, cx));

    // Optional Scout in FM (Recruitment Focus) Modal
    let focus_modal_el = scout_focus::render_focus_modal(app, viewport, cx);
    // Under the profile so a clicked signing opens his profile on top.
    let signings_el = scout_signings::render(app, viewport, cx);

    div()
        .relative()
        .v_flex()
        .w_full()
        .gap_3()
        .child(top_bar)
        .child(preset_row)
        .child(
            div()
                .h_flex()
                .w_full()
                .items_start()
                .gap_4()
                .child(filters_col)
                .child(table_panel),
        )
        .when_some(signings_el, |d, m| d.child(m))
        .when_some(profile_modal, |d, m| d.child(m))
        .when_some(focus_modal_el, |d, m| d.child(m))
}

// Scouting table column widths (all 12 columns incl. ΔCA + Join % fit next to the 260px filter column at 1000px).
const COL_GAP: f32 = 4.0;
const COL_STAR: f32 = 22.0;
const COL_NAME_MIN: f32 = 96.0;
const COL_AGE: f32 = 32.0;
const COL_POS: f32 = 48.0;
const COL_CLUB_MIN: f32 = 50.0;
const COL_NUM: f32 = 40.0;
const COL_MONEY: f32 = 52.0;
const COL_END: f32 = 62.0;

/// "Interested in joining us" filter; disabled until the user's club is known (unless still on,
/// so the user can always turn it back off).
fn join_switch(on: bool, has_club: bool, lang: Lang, cx: &mut Context<ArchitectApp>) -> Switch {
    let tip = if has_club {
        lang.pick(
            "Estimativa pela reputação dos clubes, fim de contrato e estatuto no plantel (o FM não expõe o interesse real).",
            "Estimate from club reputation, contract end and squad status (FM does not expose real interest).",
        )
    } else {
        lang.pick(
            "Define o teu clube em Definições › O meu clube.",
            "Set your club in Settings › My club.",
        )
    };
    Switch::new("sf-join")
        .checked(on)
        .disabled(!has_club && !on)
        .label(lang.pick("Interessados em vir (estimativa)", "Interested in joining us (estimate)"))
        .tooltip(tip)
        .on_change(cx.listener(|this, v: &bool, _, cx| {
            this.scout_ui.filter.join_min = v.then_some(JOIN_INTERESTED);
            this.scout_ui.preset.clear();
            this.scout_ui.page = 0;
            this.scout_ui.invalidate_cache();
            cx.notify();
        }))
}

/// Join chances exist only when the join filter or sort asked for them (see `scout_filter`).
fn shows_join(f: &ScoutFilter, ctx: &ScoutContext<'_>) -> bool {
    ctx.my_rep.is_some() && (f.join_min.is_some() || f.sort == ScoutSort::Join)
}

/// Results-table join chance, coloured by score, with the reasons as its tooltip.
fn join_cell(
    p: &ScoutPlayer,
    join: Option<u8>,
    ctx: &ScoutContext<'_>,
    row: usize,
    lang: Lang,
) -> Stateful<Div> {
    let cell = div().id(("sc-join", row)).w(px(COL_NUM)).flex_shrink_0().text_xs();
    let Some(score) = join else {
        return cell.child("—");
    };
    let why_text = join_likelihood(p, ctx, lang)
        .map(|j| j.why.join(" · "))
        .unwrap_or_default();
    let cell = cell
        .font_semibold()
        .text_color(score_color(score))
        .child(format!("{score}%"));
    if why_text.is_empty() {
        cell
    } else {
        let why: SharedString = why_text.into();
        cell.tooltip(move |window, cx| Tooltip::new(why.clone()).build(window, cx))
    }
}

/// FM-style player profile (shared `widgets::profile` layout): header band with CA/PA, facts
/// strip, attribute sheet with personality/hidden underneath, and a side column with the
/// position map, best roles, XI fit, and join chance.
fn render_player_profile_modal(
    p: &ScoutPlayer,
    db: &ScoutDb,
    ctx: &ScoutContext<'_>,
    similar: &[Similar],
    lang: Lang,
    viewport: Size<Pixels>,
    cx: &mut Context<ArchitectApp>,
) -> impl IntoElement {
    let similar_box = scout_similar::similar_section(similar, db, lang, cx);
    let theme = cx.theme();
    let jn = join_likelihood(p, ctx, lang);
    let gain = if !ctx.squad.is_empty() {
        ctx.tactic.and_then(|t| best_gain(p, t, ctx.squad, ctx.fit_mode))
    } else {
        None
    };
    let lk = reach_likelihood(p);
    let nat_name = p
        .nat
        .map(|id| scout_nations::nation_label(&db.nations, id, lang))
        .unwrap_or_else(|| "—".to_string());
    let opt_num = |v: Option<u16>| v.map(|v| v.to_string()).unwrap_or_else(|| "—".into());

    let mut meta: Vec<String> = Vec::new();
    if !p.pos_raw.is_empty() {
        meta.push(p.pos_raw.clone());
    }
    if let Some(a) = p.age {
        meta.push(format!("{} {}", a, lang.pick("anos", "years old")));
    }
    meta.push(nat_name.to_string());
    let club_line = if p.club.is_empty() {
        lang.pick("Sem clube", "Free agent").to_string()
    } else if p.loan && !p.loan_from.is_empty() {
        format!("{} · {} {}", p.club, lang.pick("emprestado pelo", "on loan from"), p.loan_from)
    } else {
        p.club.clone()
    };
    let header = profile_header(
        p.name.clone(),
        club_line,
        meta.join(" · "),
        vec![
            ("CA", opt_num(p.ca), None),
            ("PA", opt_num(p.pa), lk.map(|v| format!("{}% PA", v))),
        ],
        Button::new("close-scout-profile")
            .ghost()
            .small()
            .label("✕")
            .on_click(cx.listener(|this, _, _, cx| {
                this.scout_ui.open_player_id = None;
                cx.notify();
            })),
        lang,
    );

    let facts = profile_facts(
        vec![
            (lang.pick("Valor", "Value"), fmt_money(p.value.map(|v| v as f64))),
            (lang.pick("Salário", "Wage"), fmt_money(p.wage.map(|v| v as f64))),
            clause_fact(p, db, ctx, lang),
            (
                lang.pick("Contrato até", "Contract ends"),
                if p.end.is_empty() { "—".to_string() } else { p.end.clone() },
            ),
            (
                lang.pick("Altura", "Height"),
                p.height.map(|h| format!("{} cm", h)).unwrap_or_else(|| "—".into()),
            ),
            (lang.pick("Pé preferido", "Preferred foot"), foot_text(p.foot, p.lf, p.rf, lang)),
        ],
        cx,
    );

    let is_gk = p.is_only_gk() || p.pos_r[ScoutPosKey::Gk as usize] >= 15;
    let p_full = p.to_player();
    let main = div()
        .v_flex()
        .child(attr_sheet(|a| Some(p.attrs[a.index()]).filter(|&v| v > 0), is_gk, lang, cx))
        .when_some(traits_sheet(|k| p.pers_val(k), |k| p.hid_val(k), lang, cx), |d, t| d.child(t))
        .child(moneyball_and_traits_section(&p_full, Some(db), None, lang, cx));

    let mut roles_box = div()
        .v_flex()
        .child(profile_heading(lang.pick("Melhores papéis", "Best roles"), cx));
    for (i, (g, r, sc)) in best_roles(p, Phase::Ip, 6, ctx.fit_mode).into_iter().enumerate() {
        roles_box = roles_box.child(score_bar_row(g.code(), role_name(r, lang), sc, i == 0, cx));
    }

    let side = div()
        .v_flex()
        .child(position_map(p.pos_r, lang, cx))
        .child(roles_box)
        .when_some(similar_box, |d, s| d.child(s))
        .when_some(gain, |d, g| {
            d.child(
                div()
                    .v_flex()
                    .child(profile_heading(lang.pick("Melhor casa no teu XI", "Best slot in your XI"), cx))
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .child(div().font_bold().text_color(theme.foreground).child(g.code.clone()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(theme.muted_foreground)
                                    .child(if g.starter.is_empty() {
                                        format!("{} vs {}", g.his, g.cur)
                                    } else {
                                        format!("{} vs {} ({})", g.his, g.cur, g.starter)
                                    }),
                            )
                            .child(
                                div()
                                    .font_bold()
                                    .text_color(if g.gain > 0 { rgb(pal::GOOD) } else { rgb(pal::WARN) })
                                    .child(format!("{:+}", g.gain)),
                            ),
                    ),
            )
        })
        .when_some(jn, |d, j| {
            d.child(
                div()
                    .v_flex()
                    .gap_1()
                    .child(profile_heading(lang.pick("Prob. querer vir", "Join chance"), cx))
                    .child(
                        div()
                            .h_flex()
                            .items_end()
                            .gap_1()
                            .child(
                                div()
                                    .font_family(head_font())
                                    .text_size(px(24.0))
                                    .line_height(px(26.0))
                                    .font_bold()
                                    .text_color(score_color(j.score))
                                    .child(j.score.to_string()),
                            )
                            .child(div().text_xs().text_color(theme.muted_foreground).child("/100")),
                    )
                    .when(!j.why.is_empty(), |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(j.why.join(" · ")),
                        )
                    }),
            )
        });

    profile_overlay(
        viewport,
        header,
        facts,
        main,
        side,
        cx.listener(|this, _, _, cx| {
            this.scout_ui.open_player_id = None;
            cx.notify();
        }),
        cx,
    )
}

#[cfg(test)]
mod tests {
    use super::{scout_page_window, PAGE_SIZE};

    #[test]
    fn page_window_counts_exact_pages_and_never_inverts_slice_bounds() {
        assert_eq!(scout_page_window(0, 0), (0, 1, 0, 0));
        assert_eq!(scout_page_window(0, 5), (0, 1, 0, 0));
        assert_eq!(scout_page_window(1, 0), (0, 1, 0, 1));
        assert_eq!(scout_page_window(PAGE_SIZE, 0), (0, 1, 0, PAGE_SIZE));
        assert_eq!(scout_page_window(PAGE_SIZE, 1), (0, 1, 0, PAGE_SIZE));
        assert_eq!(scout_page_window(PAGE_SIZE + 1, 1), (1, 2, PAGE_SIZE, PAGE_SIZE + 1));
        // Previously `(52 + 49).div_ceil(50) == 3`, causing `matches[100..52]` panic on page 2.
        assert_eq!(scout_page_window(PAGE_SIZE + 2, 2), (1, 2, PAGE_SIZE, PAGE_SIZE + 2));
        assert_eq!(scout_page_window(PAGE_SIZE * 2, 1), (1, 2, PAGE_SIZE, PAGE_SIZE * 2));
        assert_eq!(scout_page_window(PAGE_SIZE * 2, 99), (1, 2, PAGE_SIZE, PAGE_SIZE * 2));
        assert_eq!(
            scout_page_window(PAGE_SIZE * 2 + 1, 2),
            (2, 3, PAGE_SIZE * 2, PAGE_SIZE * 2 + 1)
        );
        for total in [0, 1, 2, 49, 50, 51, 52, 99, 100, 101] {
            for raw in [0, 1, 2, 3, 10, usize::MAX] {
                let (page, total_pages, start, end) = scout_page_window(total, raw);
                assert!(total_pages >= 1);
                assert!(page < total_pages);
                assert!(start <= end && end <= total);
            }
        }
    }
}
