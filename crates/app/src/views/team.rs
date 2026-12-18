//! My Team screens:
//! - Squad (`render_team_squad`): CSV/HTML/JSON import, fmsave read, FM Bridge live refresh,
//!   search & position filter, 3 sortable table modes (Roles, Ability & Contract, Personality
//!   & Hidden), and a clickable FM-style Player Profile overlay (attributes, personality, best
//!   IP/OOP roles, positions, XI fit).
//! - Best XI (`render_team_best_xi`): slot suitability, better alt role, clickable recommended
//!   PIs, backup & U21 successor, and all systems ranked for the squad.
//! - Opponent (`render_team_opponent`): CSV/HTML import or FM Bridge next opponent, 9-sector
//!   comparison vs own XI, top 3 dangerous players + OIs, and 1-click game plan apply.

use crate::state::{BackendBridgeTransport, NavSection, TacticTab, TeamTab, ToastKind};
use crate::views::generator::render_generator;
use crate::widgets::common::{
    attr_color, badge_pill, collapsible_card, empty_state_card, fmt_money, head_font, page_title,
    pal, panel, panel_title, score_pill, score_ring, sort_header, suitability_bar, with_alpha,
    BadgeTone, RADIUS,
};
use crate::widgets::pitch_interactive::{interactive_pitch, PitchPhaseMode};
use crate::widgets::profile::{
    attr_sheet, foot_text, position_map, profile_facts, profile_header, profile_heading,
    profile_overlay, score_bar_row, traits_sheet,
};
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use crate::widgets::common::ToggleStyle;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use ta_backend::pick_open_file;
use ta_core::data::{
    l, mentality_name, pi_name, pt_terms, role_by_id, role_name,
    slot_info, t, t_name, template_by_id, ti_by_key, ti_name, ti_opt_name, ti_val, TEMPLATES,
};
use ta_core::engine::hungarian::{auto_pick_xi, tactic_from_template};
use ta_core::engine::insights::{bench_and_successors, opponent_report, recommend_pis};
use ta_core::engine::parsers::{majority_club, parse_positions, parse_squad};
use ta_core::engine::scoring::{best_roles_for_player, role_score, slot_score, suggest_tactics};
use ta_core::live::sim_model::sim_model;
use ta_core::planning::best_roles;
use ta_core::types::{
    Attr, AttrLookup, Lang, Phase, Player, PosGroup, ScoutHid, ScoutPers, ScoutPosKey,
    Role, Side, Tactic,
};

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
    pub search_query: String,
    pub search_input: Option<Entity<InputState>>,
    pub selected_player_id: Option<String>,
    /// Language the search placeholder was last set in (re-applied when it changes).
    search_placeholder_lang: Option<Lang>,
    _subs: Vec<Subscription>,
}

impl TeamViewState {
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
    let model = sim_model(&app.state.tactic, lang);
    let squad = app.state.squad.clone();
    app.animated_pitch.update(cx, |v, cx| {
        v.lang = lang;
        v.sync_squad(&squad);
        v.set_model(Some(model));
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
    if open_analyser {
        app.section = NavSection::Tactic;
        app.tactic_tab = TacticTab::Analyse;
    }
    sync_animated_pitch(app, cx);
    app.state.persist();
    cx.notify();
}

/// Replaces `state.squad` (and `my_club` when `club` is non-empty), drops XI picks of players
/// no longer in the squad, and auto-picks the XI when it ends up empty. Callers persist.
pub(crate) fn replace_squad(
    app: &mut ArchitectApp,
    players: Vec<Player>,
    source: String,
    club: Option<String>,
    cx: &mut Context<ArchitectApp>,
) {
    let ids: HashSet<String> = players.iter().map(|p| p.id.clone()).collect();
    app.state.squad = players;
    app.training_ui.live_te = None;
    app.state.squad_source = source;
    if let Some(club) = club.filter(|c| !c.is_empty()) {
        app.state.my_club = club;
    }
    for s in &mut app.state.tactic.slots {
        if s.pid.as_ref().is_some_and(|pid| !ids.contains(pid)) {
            s.pid = None;
        }
    }
    if app.state.tactic.slots.iter().all(|s| s.pid.is_none()) && app.state.squad.len() >= 11 {
        auto_pick_xi(&mut app.state.tactic, &app.state.squad, app.state.fit_mode);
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
    let ow = overwrite;
    let mut matched = 0;
    for p in squad {
        let Some(old) = p.uniq.as_deref().and_then(|u| by_uid.get(u)) else {
            continue;
        };
        matched += 1;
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
        take(&mut p.pos_r, &old.pos_r, BTreeMap::is_empty, false);
        take(&mut p.nat_pos, &old.nat_pos, Vec::is_empty, false);
        take(&mut p.height, &old.height, Option::is_none, false);
        take(&mut p.foot, &old.foot, Option::is_none, false);
        take(&mut p.lf, &old.lf, Option::is_none, false);
        take(&mut p.rf, &old.rf, Option::is_none, false);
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
    if to_opp {
        app.state.opponent = parsed.players;
        app.state.opponent_source = source_name.to_string();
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

fn flatten_json_players_to_tsv(raw: &str) -> Option<String> {
    let val: serde_json::Value = serde_json::from_str(raw).ok()?;
    let arr = val
        .as_array()
        .or_else(|| val.get("players").and_then(|v| v.as_array()))?;
    if arr.is_empty() {
        return None;
    }

    fn flatten_obj(
        v: &serde_json::Value,
        prefix: &str,
        out: &mut BTreeMap<String, String>,
    ) {
        if let Some(map) = v.as_object() {
            for (k, child) in map {
                let key = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{}_{}", prefix, k)
                };
                if child.is_object() {
                    flatten_obj(child, &key, out);
                } else if let Some(a) = child.as_array() {
                    let joined: Vec<String> = a
                        .iter()
                        .map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string()))
                        .collect();
                    out.insert(key, joined.join(", "));
                } else if let Some(s) = child.as_str() {
                    out.insert(key, s.replace('\t', " "));
                } else if !child.is_null() {
                    out.insert(key, child.to_string());
                }
            }
        }
    }

    let mut rows = Vec::with_capacity(arr.len());
    let mut keys = Vec::new();
    let mut key_set = HashSet::new();
    for item in arr {
        let mut flat = BTreeMap::new();
        flatten_obj(item, "", &mut flat);
        for k in flat.keys() {
            if key_set.insert(k.clone()) {
                keys.push(k.clone());
            }
        }
        rows.push(flat);
    }
    let mut lines = Vec::with_capacity(rows.len() + 1);
    lines.push(keys.join("\t"));
    for r in rows {
        let cols: Vec<String> = keys
            .iter()
            .map(|k| r.get(k).cloned().unwrap_or_default())
            .collect();
        lines.push(cols.join("\t"));
    }
    Some(lines.join("\n"))
}

/// Fetches the live managed-club squad from FM27 via `FmbClient::read_squad` on a background thread.
pub(crate) fn spawn_refresh_squad_from_fm(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    app.state.set_busy(
        l(lang, "A ler o plantel do FM…", "Reading squad from FM…"),
        Some(0.4),
    );
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move {
                let mut client = BackendBridgeTransport::client(lang);
                let squad_res = client.read_squad(|_| {});
                let person_ids = client.person_id_cache().clone();
                (squad_res, person_ids)
            })
            .await;

        let _ = this.update(cx, |this, cx| {
            this.state.clear_busy();
            let lang = this.state.lang;
            match res {
                (Ok(mut r), person_ids) if !r.players.is_empty() => {
                    this.state.bridge_person_ids.extend(person_ids);
                    // Keep fmsave-only extras by unique_id: previous squad first, then scout DB.
                    fill_save_extras(&mut r.players, &this.state.squad, false);
                    if let Some(db) = &this.state.scout_db {
                        let uniqs: HashSet<&str> =
                            r.players.iter().filter_map(|p| p.uniq.as_deref()).collect();
                        let extras: Vec<Player> = db
                            .players
                            .iter()
                            .filter(|sp| sp.uniq.as_deref().is_some_and(|u| uniqs.contains(u)))
                            .map(|sp| sp.to_player())
                            .collect();
                        fill_save_extras(&mut r.players, &extras, false);
                    }
                    let count = r.players.len();
                    let club = r.club.clone();
                    replace_squad(
                        this,
                        r.players,
                        l(lang, "FM ao vivo (ponte)", "FM live (bridge)").to_string(),
                        Some(club.clone()),
                        cx,
                    );
                    this.state.persist();
                    let suffix = if club.is_empty() {
                        String::new()
                    } else {
                        format!(" — {}", club)
                    };
                    this.state.set_toast(
                        match lang {
                            Lang::Pt => format!("Plantel atualizado do FM{}: {} jogadores.", suffix, count),
                            Lang::En => format!("Squad refreshed from FM{}: {} players.", suffix, count),
                        },
                        ToastKind::Success,
                    );
                }
                (Ok(_), person_ids) => {
                    this.state.bridge_person_ids.extend(person_ids);
                    this.state.set_toast(
                        l(
                            lang,
                            "Nenhum jogador com atributos foi lido do FM.",
                            "No players with attributes were read from FM.",
                        ),
                        ToastKind::Warn,
                    );
                }
                (Err(err), _) => {
                    this.state.set_toast(err.to_string(), ToastKind::Error);
                }
            }
            cx.notify();
        });
    })
    .detach();
}

/// Fetches the next scheduled opponent from FM27 via `FmbClient::next_opponent` and matches
/// player `unique_id`s against the loaded Scouting DB.
pub(crate) fn spawn_next_opponent_from_fm(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    app.state.set_busy(
        l(
            lang,
            "A procurar o próximo adversário no FM…",
            "Finding the next opponent in FM…",
        ),
        Some(0.4),
    );
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move {
                let mut client = BackendBridgeTransport::client(lang);
                let next_res = client.next_opponent();
                let person_ids = client.person_id_cache().clone();
                (next_res, person_ids)
            })
            .await;

        let _ = this.update(cx, |this, cx| {
            this.state.clear_busy();
            let lang = this.state.lang;
            match res {
                (Ok(None), person_ids) => {
                    this.state.bridge_person_ids.extend(person_ids);
                    this.state.set_toast(
                        l(
                            lang,
                            "O FM não tem um próximo jogo marcado.",
                            "FM has no next match scheduled.",
                        ),
                        ToastKind::Warn,
                    );
                }
                (Ok(Some(nx)), person_ids) => {
                    this.state.bridge_person_ids.extend(person_ids);
                    let Some(db) = &this.state.scout_db else {
                        this.state.set_toast(
                            format!(
                                "{}: {} — {}",
                                l(lang, "Próximo adversário detetado", "Next opponent detected"),
                                nx.name,
                                l(
                                    lang,
                                    "carregue a base de dados em Prospeção primeiro (ou importe o CSV deles).",
                                    "load the Scouting database first (or import their CSV)."
                                )
                            ),
                            ToastKind::Warn,
                        );
                        cx.notify();
                        return;
                    };
                    let by_uid: HashMap<&str, usize> = db
                        .players
                        .iter()
                        .enumerate()
                        .filter_map(|(i, p)| p.uniq.as_deref().map(|u| (u, i)))
                        .collect();
                    let matched: Vec<Player> = nx
                        .uniqs
                        .iter()
                        .filter_map(|u| by_uid.get(u.as_str()).copied())
                        .map(|idx| {
                            let mut p = db.players[idx].to_player();
                            p.club = Some(nx.name.clone());
                            p.meta.club = Some(nx.name.clone());
                            p
                        })
                        .collect();
                    if matched.len() < 11 {
                        this.state.set_toast(
                            match lang {
                                Lang::Pt => format!(
                                    "Só encontrei {} jogadores do {} na base de dados do save.",
                                    matched.len(),
                                    nx.name
                                ),
                                Lang::En => format!(
                                    "Only found {} {} players in the save database.",
                                    matched.len(),
                                    nx.name
                                ),
                            },
                            ToastKind::Warn,
                        );
                    } else {
                        let count = matched.len();
                        this.state.opponent = matched;
                        this.state.opponent_source = format!(
                            "{}{}",
                            nx.name,
                            l(lang, " (próximo jogo, do FM)", " (next match, from FM)")
                        );
                        this.state.persist();
                        this.state.set_toast(
                            match lang {
                                Lang::Pt => format!("Próximo adversário: {} ({} jogadores).", nx.name, count),
                                Lang::En => format!("Next opponent: {} ({} players).", nx.name, count),
                            },
                            ToastKind::Success,
                        );
                    }
                }
                (Err(err), _) => {
                    this.state.set_toast(err.to_string(), ToastKind::Error);
                }
            }
            cx.notify();
        });
    })
    .detach();
}

/// Loads the deterministic 22-player sample squad into `app.state.squad` and auto-picks the XI.
pub(crate) fn load_sample_squad(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    let ps = make_sample_squad();
    app.state.squad = ps;
    app.training_ui.live_te = None;
    app.state.squad_source = l(lang, "exemplo (fictício)", "sample (fictional)").to_string();
    app.state.my_club.clear();
    auto_pick_xi(&mut app.state.tactic, &app.state.squad, app.state.fit_mode);
    sync_animated_pitch(app, cx);
    app.state.persist();
    app.state.set_toast(
        l(
            lang,
            "Plantel de exemplo carregado (22 jogadores fictícios).",
            "Sample squad loaded (22 fictional players).",
        ),
        ToastKind::Success,
    );
    cx.notify();
}

/// Deterministic 22-player fictional squad ported from `makeSample()` in `src/ui/state.js`.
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

fn pers_val_badge(val: Option<f32>, inverted: bool, cx: &App) -> Div {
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
const PERS_COL_W: f32 = 52.0;

const PERS_COLS: &[(&str, &str, &str, bool, bool)] = &[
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
                                this.state.squad_source.clear();
                                this.state.my_club.clear();
                                for s in &mut this.state.tactic.slots {
                                    s.pid = None;
                                }
                                this.team_ui.selected_player_id = None;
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

    let mode_row = div()
        .h_flex()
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
        );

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
    let mut filtered: Vec<&Player> = squad
        .iter()
        .filter(|p| {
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
        filtered.sort_by(|a, b| {
            let ord = match sort_col {
                SquadSortCol::None => std::cmp::Ordering::Equal,
                SquadSortCol::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SquadSortCol::Age => cmp_opt(a.age, b.age),
                SquadSortCol::Ca => cmp_opt(a.ca, b.ca),
                SquadSortCol::Pa => cmp_opt(a.pa, b.pa),
                SquadSortCol::Value => cmp_opt(a.value, b.value),
                SquadSortCol::Wage => cmp_opt(a.wage, b.wage),
                SquadSortCol::ContractEnd => cmp_opt(a.end.as_deref(), b.end.as_deref()),
                SquadSortCol::Pers(k) => cmp_opt(a.pers.get(k), b.pers.get(k)),
                SquadSortCol::Hid(k) => cmp_opt(a.hid.get(k), b.hid.get(k)),
            };
            if sort_asc { ord } else { ord.reverse() }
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
        .child(div().w(px(150.0)).flex_shrink_0().child(sort_btn(
            ("sq-h-name", 0),
            l(lang, "Jogador", "Player").to_string(),
            SquadSortCol::Name,
            cx,
        )))
        .child(
            div()
                .w(px(95.0))
                .flex_shrink_0()
                .text_xs()
                .font_semibold()
                .text_color(theme.muted_foreground)
                .child(l(lang, "Pos", "Pos")),
        )
        .child(div().w(px(48.0)).flex_shrink_0().child(sort_btn(
            ("sq-h-age", 1),
            l(lang, "Idade", "Age").to_string(),
            SquadSortCol::Age,
            cx,
        )));

    match ui.squad_mode {
        SquadTableMode::Roles => {
            if has_ca {
                thead = thead.child(div().w(px(56.0)).flex_shrink_0().child(sort_btn(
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
                .child(div().w(px(56.0)).flex_shrink_0().child(sort_btn(("sq-h-ca2", 10), "CA".into(), SquadSortCol::Ca, cx)))
                .child(div().w(px(56.0)).flex_shrink_0().child(sort_btn(("sq-h-pa", 11), "PA".into(), SquadSortCol::Pa, cx)))
                .child(div().w(px(86.0)).flex_shrink_0().child(sort_btn(
                    ("sq-h-val", 12),
                    l(lang, "Valor", "Value").into(),
                    SquadSortCol::Value,
                    cx,
                )))
                .child(div().w(px(86.0)).flex_shrink_0().child(sort_btn(
                    ("sq-h-wage", 13),
                    l(lang, "Salário", "Wage").into(),
                    SquadSortCol::Wage,
                    cx,
                )))
                .child(div().w(px(96.0)).flex_shrink_0().child(sort_btn(
                    ("sq-h-end", 14),
                    l(lang, "Contrato", "Contract").into(),
                    SquadSortCol::ContractEnd,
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
                    .w(px(150.0))
                    .flex_shrink_0()
                    .text_xs()
                    .font_semibold()
                    .text_color(theme.foreground)
                    .truncate()
                    .child(p.name.clone()),
            )
            .child(
                div()
                    .w(px(95.0))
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
                    .w(px(48.0))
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
                            .w(px(56.0))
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
                let ip_best = best_roles(*p, Phase::Ip, 3, app.state.fit_mode);
                let oop_best = best_roles(*p, Phase::Oop, 3, app.state.fit_mode);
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
                row = row
                    .child(
                        div()
                            .w(px(56.0))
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
                            .w(px(56.0))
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
                            .w(px(86.0))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(theme.foreground)
                            .child(fmt_money(p.value)),
                    )
                    .child(
                        div()
                            .w(px(86.0))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(theme.foreground)
                            .child(fmt_money(p.wage)),
                    )
                    .child(
                        div()
                            .w(px(96.0))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(p.end.clone().unwrap_or_else(|| "—".to_string())),
                    )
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
fn profile_pos_ratings(p: &Player) -> [u8; ScoutPosKey::COUNT] {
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

fn render_player_profile(
    p: &Player,
    tactic: &Tactic,
    my_club: &str,
    fit_mode: ta_core::types::FitMode,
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
        .when_some(traits, |d, t| d.child(t));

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

/// Orders present values before missing ones (incomparable values, e.g. NaN, count as equal).
fn cmp_opt<T: PartialOrd>(a: Option<T>, b: Option<T>) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a, b) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

// ============================================================================
// 2. My Team › Best XI & Systems (`render_team_best_xi`)
// ============================================================================

pub fn render_team_best_xi(app: &ArchitectApp, cx: &mut Context<ArchitectApp>) -> impl IntoElement {
    let lang = app.state.lang;
    let theme = cx.theme();
    let squad = &app.state.squad;
    let tactic = &app.state.tactic;

    if squad.len() < 11 {
        let mut tpl_grid = div().h_flex().flex_wrap().gap_3();
        for (ti, tp) in TEMPLATES.iter().enumerate() {
            let tpl_id = tp.id;
            tpl_grid = tpl_grid.child(
                panel(cx)
                    .flex_1()
                    .min_w(px(260.0))
                    .p_3()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child(t(lang, tp.name_pt)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!(
                                "{} → {} · {}",
                                tp.ip,
                                tp.oop,
                                mentality_name(tp.ment, lang)
                            )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(t(lang, tp.desc_pt)),
                    )
                    .child(
                        Button::new(("xi-tpl", ti))
                            .outline()
                            .small()
                            .label(l(lang, "Abrir no analisador", "Open in analyser"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(tp) = template_by_id(tpl_id) {
                                    let mut tac = tactic_from_template(tp);
                                    if this.state.squad.len() >= 11 {
                                        auto_pick_xi(&mut tac, &this.state.squad, this.state.fit_mode);
                                    }
                                    apply_tactic_to_app(this, tac, true, cx);
                                }
                            })),
                    ),
            );
        }

        return div()
            .v_flex()
            .w_full()
            .gap_4()
            .child(empty_state_card(
                l(lang, "Carregue o plantel primeiro", "Load your squad first"),
                l(
                    lang,
                    "Com pelo menos 11 jogadores, a app escolhe o melhor XI, recomenda instruções individuais pelos atributos, mostra suplentes/sucessores e ordena os sistemas.",
                    "With at least 11 players, the app picks the best XI, recommends player instructions from attributes, shows backups/successors, and ranks tactical systems.",
                ),
                Some(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Button::new("xi-empty-save")
                                .primary()
                                .small()
                                .label(l(lang, "Ler save agora", "Read save now"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.spawn_read_save_now(cx);
                                })),
                        )
                        .child(
                            Button::new("xi-empty-sample")
                                .outline()
                                .small()
                                .label(l(lang, "Usar exemplo", "Use sample"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    load_sample_squad(this, cx);
                                })),
                        )
                        .into_any_element(),
                ),
                cx,
            ))
            .child(
                div()
                    .v_flex()
                    .gap_2()
                    .child(panel_title(l(lang, "Modelos disponíveis", "Available templates"), cx))
                    .child(tpl_grid),
            );
    }

    let pmap: HashMap<&str, &Player> = squad.iter().map(|p| (p.id.as_str(), p)).collect();
    let fit_mode = app.state.fit_mode;
    let benches = bench_and_successors(tactic, squad, fit_mode);
    let slot_scores: Vec<u8> = tactic
        .slots
        .iter()
        .map(|s| {
            s.pid
                .as_deref()
                .and_then(|pid| pmap.get(pid).copied())
                .map_or(0, |p| slot_score(p, tactic, s, fit_mode))
        })
        .collect();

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
                .child(page_title(
                    format!(
                        "{} — {}",
                        l(lang, "Melhor XI", "Best XI"),
                        t_name(tactic, lang)
                    ),
                    cx,
                ))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(l(
                            lang,
                            "Clique numa instrução recomendada para a aplicar ou remover na tática e na Ficha FM27.",
                            "Click any recommended instruction to toggle it in your tactic and FM27 Sheet.",
                        )),
                ),
        )
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("xi-auto-pick")
                        .outline()
                        .small()
                        .label(l(lang, "Escolher XI automaticamente", "Auto-pick XI"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            auto_pick_xi(&mut this.state.tactic, &this.state.squad, this.state.fit_mode);
                            sync_animated_pitch(this, cx);
                            this.state.persist();
                            this.state.set_toast(
                                this.state.lang.pick(
                                    "XI escolhido pela melhor adequação.",
                                    "XI picked by best suitability.",
                                ),
                                ToastKind::Success,
                            );
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("xi-apply-all-pis")
                        .primary()
                        .small()
                        .label(l(
                            lang,
                            "Aplicar a principal PI de cada jogador",
                            "Apply top PI per player",
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let lang = this.state.lang;
                            let pm: HashMap<String, Player> = this
                                .state
                                .squad
                                .iter()
                                .map(|p| (p.id.clone(), p.clone()))
                                .collect();
                            let ip_form = this.state.tactic.ip_form.clone();
                            let mut added = 0usize;
                            for s in &mut this.state.tactic.slots {
                                let Some(pid) = &s.pid else { continue };
                                let Some(p) = pm.get(pid) else { continue };
                                let Some(a) = slot_info(&ip_form, &s.ip_code) else { continue };
                                let recs = recommend_pis(
                                    p,
                                    role_by_id(&s.ip),
                                    role_by_id(&s.oop),
                                    a.group,
                                    &s.pis,
                                    lang,
                                );
                                if let Some(first) = recs.first() {
                                    if !s.pis.iter().any(|x| x == first.pi) {
                                        s.pis.push(first.pi.to_string());
                                        added += 1;
                                    }
                                }
                            }
                            this.state.persist();
                            this.state.set_toast(
                                match lang {
                                    Lang::Pt => format!("{} instruções individuais aplicadas.", added),
                                    Lang::En => format!("{} player instructions applied.", added),
                                },
                                ToastKind::Success,
                            );
                            cx.notify();
                        })),
                ),
        );

    let pitch = interactive_pitch(
        tactic,
        squad,
        Some(&slot_scores),
        PitchPhaseMode::Ip,
        app.selected_slot,
        lang,
        cx.listener(|this, mode: &PitchPhaseMode, _, cx| {
            this.pitch_mode = *mode;
            cx.notify();
        }),
        cx.listener(|this, idx: &usize, _, cx| {
            this.selected_slot = Some(*idx);
            cx.notify();
        }),
        cx,
    );

    let mut xi_table = div()
        .v_flex()
        .flex_1()
        .min_w(px(480.0))
        .rounded(px(RADIUS))
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .shadow_md()
        .overflow_hidden()
        .child(
            div()
                .h_flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.background)
                .text_xs()
                .font_family(head_font())
                .font_semibold()
                .text_color(theme.muted_foreground)
                .child(div().w(px(40.0)).flex_shrink_0().child(l(lang, "POS", "POS")))
                .child(
                    div()
                        .w(px(170.0))
                        .flex_shrink_0()
                        .child(l(lang, "JOGADOR E PAPÉIS", "PLAYER AND ROLES")),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(100.0))
                        .child(l(lang, "INSTRUÇÕES RECOMENDADAS", "RECOMMENDED INSTRUCTIONS")),
                )
                .child(div().w(px(96.0)).flex_shrink_0().child(l(lang, "SUPLENTE", "BACK-UP")))
                .child(
                    div()
                        .w(px(96.0))
                        .flex_shrink_0()
                        .child(l(lang, "SUCESSOR (≤ 21)", "SUCCESSOR (≤ 21)")),
                ),
        );

    for (i, s) in tactic.slots.iter().enumerate() {
        let p = s.pid.as_deref().and_then(|pid| pmap.get(pid).copied());
        let ri = role_by_id(&s.ip);
        let ro = role_by_id(&s.oop);
        let a = slot_info(&tactic.ip_form, &s.ip_code);
        let sc = slot_scores.get(i).copied().unwrap_or(0);
        let alt = match (p, &a) {
            (Some(pl), Some(meta)) => {
                best_roles_for_player(
                    pl,
                    meta.group,
                    Phase::Ip,
                    Some(&meta.code),
                    meta.wide_cb,
                    1,
                    fit_mode,
                )
                    .into_iter()
                    .next()
            }
            _ => None,
        };
        let cur_ip_sc = match (p, ri, &a) {
            (Some(pl), Some(r), Some(meta)) => {
                role_score(pl, r, meta.group, fit_mode).map_or(0, |rf| rf.score)
            }
            _ => 0,
        };
        let recs = match (p, &a) {
            (Some(pl), Some(meta)) => recommend_pis(pl, ri, ro, meta.group, &s.pis, lang),
            _ => Vec::new(),
        };
        let bench_info = benches.get(i);

        let ip_label = ri
            .map(|r| role_name(r, lang))
            .unwrap_or_else(|| s.ip.clone());
        let oop_label = ro
            .map(|r| role_name(r, lang))
            .unwrap_or_else(|| s.oop.clone());

        let alt_hint = alt.and_then(|cand| {
            if cand.role_id != s.ip && cand.score >= cur_ip_sc.saturating_add(5) {
                let alt_name = role_by_id(cand.role_id)
                    .map(|r| role_name(r, lang))
                    .unwrap_or_else(|| cand.role_id.to_string());
                Some(format!(
                    "{} {} ({})",
                    l(lang, "melhor como", "better as"),
                    alt_name,
                    cand.score
                ))
            } else {
                None
            }
        });

        let mut pi_col = div().h_flex().flex_wrap().flex_1().min_w(px(100.0)).gap_1();
        if recs.is_empty() {
            pi_col = pi_col.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("—"),
            );
        } else {
            for (rj, rec) in recs.iter().enumerate() {
                let applied = s.pis.iter().any(|x| x == rec.pi);
                let pi_key = rec.pi.to_string();
                let label = format!(
                    "{} {}",
                    if applied { "✓" } else { "+" },
                    pi_name(rec.pi, lang)
                );
                pi_col = pi_col.child(
                    Button::new(("xi-pi", i * 16 + rj))
                        .xsmall()
                        .toggle_style(applied)
                        .label(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(slot) = this.state.tactic.slots.get_mut(i) {
                                if let Some(pos) = slot.pis.iter().position(|x| x == &pi_key) {
                                    slot.pis.remove(pos);
                                } else {
                                    slot.pis.push(pi_key.clone());
                                }
                                this.state.persist();
                                cx.notify();
                            }
                        })),
                );
            }
        }

        let bench_cell = match bench_info.and_then(|b| b.bench.as_ref()) {
            Some(c) => div()
                .v_flex()
                .items_start()
                .gap(px(2.0))
                .w(px(96.0))
                .flex_shrink_0()
                .child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(theme.foreground)
                        .truncate()
                        .child(c.player_name.clone()),
                )
                .child(score_pill(c.score)),
            None => div()
                .w(px(96.0))
                .flex_shrink_0()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("—"),
        };

        let succ_cell = match bench_info.and_then(|b| b.succ.as_ref()) {
            Some(c) => div()
                .v_flex()
                .items_start()
                .gap(px(2.0))
                .w(px(96.0))
                .flex_shrink_0()
                .child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(theme.foreground)
                        .truncate()
                        .child(format!(
                            "{}{}",
                            c.player_name,
                            c.age
                                .map(|ag| format!(" ({})", ag.round() as i32))
                                .unwrap_or_default()
                        )),
                )
                .child(score_pill(c.score)),
            None => div()
                .w(px(96.0))
                .flex_shrink_0()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("—"),
        };

        let player_cell = div()
            .v_flex()
            .w(px(170.0))
            .flex_shrink_0()
            .gap(px(2.0))
            .child(match p {
                Some(pl) => div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .child(score_pill(sc))
                    .child(
                        div()
                            .min_w_0()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .truncate()
                            .child(pl.name.clone()),
                    )
                    .when_some(pl.age, |d, ag| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!("{}a", ag.round() as i32)),
                        )
                    }),
                None => div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(l(lang, "vazio", "empty")),
            })
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .truncate()
                    .child(format!("{} / {}", ip_label, oop_label)),
            )
            .when_some(alt_hint, |d, hint| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(rgb(pal::WARN))
                        .truncate()
                        .child(hint),
                )
            });

        xi_table = xi_table.child(
            div()
                .h_flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(theme.border)
                .child(
                    div()
                        .w(px(40.0))
                        .flex_shrink_0()
                        .text_xs()
                        .font_bold()
                        .text_color(theme.foreground)
                        .child(s.ip_code.clone()),
                )
                .child(player_cell)
                .child(pi_col)
                .child(bench_cell)
                .child(succ_cell),
        );
    }

    // ------------------------------------------------------------------------
    // Systems Ranked for Your Squad (`suggest_tactics`)
    // ------------------------------------------------------------------------
    let suggestions = suggest_tactics(squad, fit_mode, lang);
    let mut sugg_list = div().v_flex().gap_3();
    for (idx, s) in suggestions.into_iter().enumerate() {
        let tp = template_by_id(s.template_id);
        let name = tp
            .map(|x| t(lang, x.name_pt))
            .unwrap_or_else(|| s.tactic.name.clone());
        let desc = tp.map(|x| t(lang, x.desc_pt)).unwrap_or_default();
        let meta_line = format!(
            "{} → {} · {}",
            s.tactic.ip_form,
            s.tactic.oop_form,
            mentality_name(s.tactic.ment, lang)
        );
        let strong_str: Vec<String> = s
            .strongest
            .iter()
            .map(|sl| {
                let rn = role_by_id(&sl.ip_role)
                    .map(|r| role_name(r, lang))
                    .unwrap_or_else(|| sl.ip_role.clone());
                format!(
                    "{} {} {} ({})",
                    sl.player_name.as_deref().unwrap_or("?"),
                    l(lang, "como", "as"),
                    rn,
                    sl.score
                )
            })
            .collect();
        let weak_str: Vec<String> = s
            .weakest
            .iter()
            .map(|sl| {
                format!(
                    "{} {} {} ({})",
                    sl.player_name.as_deref().unwrap_or("?"),
                    l(lang, "em", "at"),
                    sl.ip_code,
                    sl.score
                )
            })
            .collect();

        let tactic_clone = s.tactic.clone();
        sugg_list = sugg_list.child(
            panel(cx)
                .gap_3()
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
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
                                        .gap_2()
                                        .child(badge_pill(
                                            format!("#{}", idx + 1),
                                            if idx == 0 {
                                                BadgeTone::Good
                                            } else {
                                                BadgeTone::Muted
                                            },
                                            cx,
                                        ))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_bold()
                                                .text_color(theme.foreground)
                                                .child(name),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(meta_line),
                                )
                                .when(!desc.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(desc),
                                    )
                                }),
                        )
                        .child(score_ring(s.total, 62.0, cx)),
                )
                .child(
                    div()
                        .v_flex()
                        .max_w(px(460.0))
                        .gap_1()
                        .child(suitability_bar("XI", s.xi_avg, 100, cx))
                        .child(suitability_bar(
                            l(lang, "Estilo", "Style"),
                            s.fit,
                            100,
                            cx,
                        ))
                        .child(suitability_bar(
                            l(lang, "Profundidade", "Depth"),
                            s.depth,
                            100,
                            cx,
                        ))
                        .child(suitability_bar(
                            l(lang, "Coerência", "Coherence"),
                            s.audit.overall,
                            100,
                            cx,
                        )),
                )
                .child(
                    div()
                        .v_flex()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(format!(
                                    "{}: {}",
                                    l(lang, "Pontos fortes", "Strongest"),
                                    strong_str.join(" · ")
                                )),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!(
                                    "{}: {} {}",
                                    l(lang, "Pontos fracos", "Weakest"),
                                    weak_str.join(" · "),
                                    l(
                                        lang,
                                        "— alvo de recrutamento/treino.",
                                        "— recruitment/training target."
                                    )
                                )),
                        ),
                )
                .child(
                    div().h_flex().gap_2().child(
                        Button::new(("xi-use-sugg", idx))
                            .primary()
                            .small()
                            .label(l(lang, "Abrir no analisador", "Open in analyser"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                apply_tactic_to_app(this, tactic_clone.clone(), true, cx);
                            })),
                    ),
                ),
        );
    }

    let systems_section = collapsible_card(
        "xi-card-systems",
        l(
            lang,
            "Sistemas ordenados para o seu plantel",
            "Systems ranked for your squad",
        ),
        Some(
            l(
                lang,
                "Pontuação = adequação do XI (55%) + estilo (20%) + profundidade (15%) + coerência (10%)",
                "Score = XI suitability (55%) + style fit (20%) + depth (15%) + coherence (10%)",
            )
            .into(),
        ),
        app.state.is_panel_collapsed("xi-systems"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("xi-systems");
            cx.notify();
        }),
        sugg_list,
        cx,
    );

    div()
        .v_flex()
        .w_full()
        .gap_4()
        .child(header)
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_start()
                .gap_4()
                .child(pitch)
                .child(xi_table),
        )
        .child(systems_section)
}

// ============================================================================
// 3. My Team › Opponent (`render_team_opponent`)
// ============================================================================

pub fn render_team_opponent(app: &ArchitectApp, cx: &mut Context<ArchitectApp>) -> impl IntoElement {
    let lang = app.state.lang;
    let theme = cx.theme();
    let opp = &app.state.opponent;
    let squad = &app.state.squad;
    let tactic = &app.state.tactic;

    if opp.is_empty() {
        let left_card = panel(cx)
            .flex_1()
            .min_w(px(300.0))
            .gap_3()
            .child(page_title(l(lang, "Relatório do adversário", "Opponent report"), cx))
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(l(
                        lang,
                        "Carregue o plantel do próximo adversário para comparar 9 setores com o seu XI, identificar os 3 mais perigosos e aplicar ajustes com 1 clique.",
                        "Load your next opponent's squad to compare 9 units against your XI, highlight their 3 biggest threats, and apply tactical adjustments in 1 click.",
                    )),
            )
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("opp-empty-fm")
                            .primary()
                            .small()
                            .label(l(lang, "Próximo adversário do FM", "Next opponent from FM"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                spawn_next_opponent_from_fm(this, cx);
                            })),
                    )
                    .child(
                        Button::new("opp-empty-file")
                            .outline()
                            .small()
                            .label(l(
                                lang,
                                "Escolher ficheiro do adversário (CSV/HTML)",
                                "Import opponent file (CSV/HTML)",
                            ))
                            .on_click(cx.listener(|this, _, _, cx| {
                                import_squad_from_picker(this, true, cx);
                            })),
                    ),
            );

        let bullets = [
            l(
                lang,
                "• Velocidade e jogo aéreo dos centrais deles contra os seus avançados.",
                "• Their centre-backs' pace and aerial strength vs your forwards.",
            ),
            l(
                lang,
                "• Laterais, criação no meio-campo, pressão, extremos, finalização e ataque aéreo.",
                "• Full-backs, midfield creativity, pressing, wingers, finishing, and aerial attack.",
            ),
            l(
                lang,
                "• Os 3 jogadores mais perigosos e as instruções de adversário recomendadas.",
                "• Their 3 most dangerous players with recommended opposition instructions.",
            ),
            l(
                lang,
                "• Plano de ajustes aplicável à tática com um clique e visível no campo animado.",
                "• One-click tactical adjustment plan ready to preview on the animated pitch.",
            ),
        ];

        let mut right_card = panel(cx)
            .flex_1()
            .min_w(px(300.0))
            .child(panel_title(l(lang, "O que vai ver", "What you'll see"), cx));
        for b in bullets {
            right_card = right_card.child(
                div()
                    .text_xs()
                    .text_color(theme.foreground)
                    .child(b),
            );
        }

        return div()
            .h_flex()
            .flex_wrap()
            .items_stretch()
            .w_full()
            .gap_4()
            .child(left_card)
            .child(right_card);
    }

    let rep = opponent_report(tactic, squad, opp, app.state.fit_mode, lang);
    let club_label = rep
        .club
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| app.state.opponent_source.clone());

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
                .child(page_title(
                    format!("{}: {}", l(lang, "Relatório", "Report"), club_label),
                    cx,
                ))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(match lang {
                            Lang::Pt => format!(
                                "{} jogadores · onze provável (4-2-3-1). {}",
                                opp.len(),
                                if squad.is_empty() {
                                    "Carregue o seu plantel para comparar."
                                } else {
                                    "Comparado com o seu XI."
                                }
                            ),
                            Lang::En => format!(
                                "{} players · probable XI (4-2-3-1). {}",
                                opp.len(),
                                if squad.is_empty() {
                                    "Load your squad to compare."
                                } else {
                                    "Compared against your XI."
                                }
                            ),
                        }),
                ),
        )
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("opp-refresh-fm")
                        .outline()
                        .small()
                        .label(l(lang, "Atualizar do FM", "Update from FM"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            spawn_next_opponent_from_fm(this, cx);
                        })),
                )
                .child(
                    Button::new("opp-import-other")
                        .outline()
                        .small()
                        .label(l(lang, "Importar outro", "Import another"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            import_squad_from_picker(this, true, cx);
                        })),
                )
                .child(
                    Button::new("opp-clear")
                        .ghost()
                        .small()
                        .label(l(lang, "Limpar adversário", "Clear opponent"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.state.opponent.clear();
                            this.state.opponent_source.clear();
                            this.state.persist();
                            cx.notify();
                        })),
                ),
        );

    // ------------------------------------------------------------------------
    // Left column: 9-unit sector comparison
    // ------------------------------------------------------------------------
    let mut sectors_body = div().v_flex().gap_2();
    for s in &rep.sectors {
        let tv = s.them_val.unwrap_or(0.0);
        let pct = ((tv - 1.0) / 19.0).clamp(0.0, 1.0);
        let bar_col: Hsla = if tv >= 14.0 {
            rgb(pal::CRIT).into()
        } else if tv <= 10.5 {
            rgb(pal::GOOD).into()
        } else {
            rgb(pal::WARN).into()
        };
        let us_marker = s.us_val.map(|uv| ((uv - 1.0) / 19.0).clamp(0.0, 1.0));
        let cmp_txt = match (s.them_val, s.us_val) {
            (Some(t_v), Some(u_v)) => {
                let d = t_v - u_v;
                format!("{:.1} ({:+.1})", t_v, d)
            }
            (Some(t_v), None) => format!("{:.1}", t_v),
            _ => "—".to_string(),
        };

        sectors_body = sectors_body.child(
            div()
                .h_flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .w(px(150.0))
                        .flex_shrink_0()
                        .text_xs()
                        .text_color(theme.foreground)
                        .truncate()
                        .child(t(lang, s.name_pt)),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .h(px(9.0))
                        .rounded_full()
                        .bg(theme.background)
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(relative(pct))
                                .rounded_full()
                                .bg(bar_col),
                        )
                        .when_some(us_marker, |d, u_pct| {
                            d.child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .left(relative(u_pct))
                                    .w(px(3.0))
                                    .bg(theme.foreground),
                            )
                        }),
                )
                .child(
                    div()
                        .w(px(74.0))
                        .flex_shrink_0()
                        .text_xs()
                        .font_semibold()
                        .text_right()
                        .text_color(theme.foreground)
                        .child(cmp_txt),
                ),
        );
    }
    sectors_body = sectors_body.child(
        div()
            .pt_2()
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(l(
                lang,
                "Vermelho = ponto forte deles · verde = ponto fraco · traço vertical = o seu XI.",
                "Red = their strength · green = their weakness · vertical marker = your XI.",
            )),
    );

    let sectors_card = collapsible_card(
        "opp-card-sectors",
        l(lang, "Setor a setor (9 unidades)", "Sector by sector (9 units)"),
        None,
        app.state.is_panel_collapsed("opp-sectors"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("opp-sectors");
            cx.notify();
        }),
        sectors_body,
        cx,
    );

    // ------------------------------------------------------------------------
    // Right column: Adjustment Plan + Top 3 Dangers
    // ------------------------------------------------------------------------
    let plan_items = rep.plan.clone();
    let mut plan_body = div().v_flex().gap_2();
    if !plan_items.is_empty() {
        let all_plan = plan_items.clone();
        plan_body = plan_body.child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_2()
                .pb_1()
                .child(
                    Button::new("opp-apply-all")
                        .primary()
                        .small()
                        .label(l(lang, "Aplicar plano completo", "Apply full plan"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            for item in &all_plan {
                                if let Some(def) = ti_by_key(item.ti) {
                                    if item.value == def.def {
                                        this.state.tactic.ti.remove(item.ti);
                                    } else {
                                        this.state.tactic.ti.insert(item.ti.to_string(), item.value);
                                    }
                                }
                            }
                            sync_animated_pitch(this, cx);
                            this.state.persist();
                            this.state.set_toast(
                                this.state.lang.pick(
                                    "Plano de jogo aplicado à tática.",
                                    "Adjustment plan applied to tactic.",
                                ),
                                ToastKind::Success,
                            );
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("opp-open-sim")
                        .outline()
                        .small()
                        .label(l(lang, "▶ Ver em campo", "▶ View on pitch"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.section = NavSection::Tactic;
                            this.tactic_tab = TacticTab::AnimatedPitch;
                            cx.notify();
                        })),
                ),
        );

        for (pi, item) in plan_items.iter().enumerate() {
            let applied = ti_val(tactic, item.ti) == item.value;
            let ti_title = ti_by_key(item.ti)
                .map(|def| {
                    let opt = def.opts.get(item.value).copied().unwrap_or("");
                    format!("{} → {}", ti_name(def, lang), ti_opt_name(opt, lang))
                })
                .unwrap_or_else(|| item.ti.to_string());
            let ti_key = item.ti;
            let ti_val_target = item.value;
            let toast_title = ti_title.clone();

            plan_body = plan_body.child(
                div()
                    .h_flex()
                    .items_start()
                    .gap_2()
                    .p_2()
                    .rounded(px(RADIUS))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .child(badge_pill(
                        if applied {
                            "✓".to_string()
                        } else {
                            format!("{}", pi + 1)
                        },
                        if applied {
                            BadgeTone::Good
                        } else {
                            BadgeTone::Info
                        },
                        cx,
                    ))
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child(ti_title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(item.why.clone()),
                            ),
                    )
                    .when(!applied, |d| {
                        d.child(
                            Button::new(("opp-apply-one", pi))
                                .outline()
                                .xsmall()
                                .label(l(lang, "Aplicar", "Apply"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(def) = ti_by_key(ti_key) {
                                        if ti_val_target == def.def {
                                            this.state.tactic.ti.remove(ti_key);
                                        } else {
                                            this.state
                                                .tactic
                                                .ti
                                                .insert(ti_key.to_string(), ti_val_target);
                                        }
                                    }
                                    sync_animated_pitch(this, cx);
                                    this.state.persist();
                                    this.state.set_toast(toast_title.clone(), ToastKind::Success);
                                    cx.notify();
                                })),
                        )
                    }),
            );
        }
    } else {
        plan_body = plan_body.child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(l(
                    lang,
                    "Sem diferenças marcadas entre as equipas: mantenha o seu plano.",
                    "No major gaps between the two squads: stick to your base plan.",
                )),
        );
    }

    // Top 3 Dangerous Players + OIs
    let mut dangers_body = div().v_flex().gap_2();
    for d in &rep.dangers {
        let mut oi_row = div().h_flex().flex_wrap().gap_1();
        for oi in &d.ois {
            let lbl = match lang {
                Lang::Pt => pt_terms(oi),
                Lang::En => (*oi).to_string(),
            };
            oi_row = oi_row.child(badge_pill(lbl, BadgeTone::Warn, cx));
        }
        dangers_body = dangers_body.child(
            div()
                .h_flex()
                .items_start()
                .gap_2()
                .p_2()
                .rounded(px(RADIUS))
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .child(badge_pill("!", BadgeTone::Crit, cx))
                .child(
                    div()
                        .v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(theme.foreground)
                                        .child(d.player_name.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(d.code.clone()),
                                ),
                        )
                        .child(oi_row),
                ),
        );
    }

    let plan_card = collapsible_card(
        "opp-card-plan",
        l(lang, "Plano de jogo & ameaças", "Game plan & top threats"),
        None,
        app.state.is_panel_collapsed("opp-plan"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("opp-plan");
            cx.notify();
        }),
        div()
            .v_flex()
            .gap_3()
            .child(plan_body)
            .child(
                div()
                    .v_flex()
                    .gap_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child(l(
                                lang,
                                "Jogadores mais perigosos (OIs)",
                                "Most dangerous players (OIs)",
                            )),
                    )
                    .child(dangers_body),
            ),
        cx,
    );

    // Probable XI strip
    let mut xi_chips = div().h_flex().flex_wrap().gap_2();
    for m in &rep.them {
        xi_chips = xi_chips.child(
            div()
                .h_flex()
                .items_center()
                .gap_1()
                .px_2()
                .py(px(3.0))
                .rounded(px(RADIUS))
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .child(
                    div()
                        .text_xs()
                        .font_bold()
                        .text_color(theme.primary)
                        .child(m.code.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.foreground)
                        .child(m.player_name.clone()),
                ),
        );
    }
    let xi_card = collapsible_card(
        "opp-card-xi",
        l(lang, "Onze provável do adversário", "Opponent probable XI"),
        None,
        app.state.is_panel_collapsed("opp-xi"),
        cx.listener(|this, _, _, cx| {
            this.state.toggle_panel("opp-xi");
            cx.notify();
        }),
        xi_chips,
        cx,
    );

    div()
        .v_flex()
        .w_full()
        .gap_4()
        .child(header)
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_start()
                .gap_4()
                .child(div().flex_1().min_w(px(320.0)).child(sectors_card))
                .child(div().flex_1().min_w(px(320.0)).child(plan_card)),
        )
        .child(xi_card)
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
    }
}

#[cfg(test)]
mod tests {
    use super::fill_save_extras;
    use ta_core::types::Player;

    fn player(uniq: &str, ca: Option<f32>) -> Player {
        Player { id: uniq.into(), uniq: Some(uniq.into()), ca, ..Player::default() }
    }

    #[test]
    fn save_extras_fill_or_overwrite_by_unique_id() {
        let mut save = player("7", Some(140.0));
        save.pers.insert("professionalism".into(), 18.0);
        save.pos_r.insert("dc".into(), 20.0);
        save.height = Some(190.0);
        let extras = vec![save, player("9", Some(99.0))];

        let mut live = player("7", Some(130.0));
        live.height = Some(188.0);
        let mut squad = vec![live.clone(), player("8", None)];
        assert_eq!(fill_save_extras(&mut squad, &extras, false), 1);
        assert_eq!(squad[0].ca, Some(130.0), "fill mode keeps existing values");
        assert_eq!(squad[0].pers.get("professionalism"), Some(&18.0));
        assert_eq!(squad[0].pos_r.get("dc"), Some(&20.0));
        assert_eq!(squad[1].ca, None, "unmatched players are untouched");

        let mut squad = vec![live];
        assert_eq!(fill_save_extras(&mut squad, &extras, true), 1);
        assert_eq!(squad[0].ca, Some(140.0), "overwrite mode takes the save's CA");
        assert_eq!(squad[0].height, Some(188.0), "live height is never overwritten");
    }
}
