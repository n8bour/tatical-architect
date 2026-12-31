#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! FM27 Tactical Architect — native desktop application built with GPUI + `gpui-kit`.
//!
//! - Central persisted `AppState` (`ta-backend::StateStore`) + async background task runners
//! - Global file drag-and-drop (`.json` backup, `.fmf`, squad/opponent CSV/HTML, full-save scouting CSV)
//!   & keyboard shortcuts (`Cmd/Ctrl+B`, `Cmd/Ctrl+Shift+L`)
//! - Screens in `views/`: Home, My Team (Squad, Best XI, Generator, Opponent), Scouting,
//!   Tactic (Analyse, Animated Pitch, Game States, Set Pieces, FM27 Sheet, Import), Training, Settings

mod render_cache;
mod state;
mod views;
mod widgets;

use crate::render_cache::RenderCache;

use crate::state::{
    bind_global_keys, non_empty, AppState, BackendBridgeTransport, NavSection, ReadSaveNow,
    TacticTab, TeamTab, ToastAction, ToastKind, ToggleCompactNav,
};
use crate::views::fm_bridge_ui::spawn_refresh_bridge_status;
use crate::views::tactic_setpieces::{render_setpiece_guide, SetPiecesViewState};
use crate::views::tactic_sheet::SheetViewState;
use crate::views::generator::GeneratorViewState;
use crate::views::home::render_home;
use crate::views::scouting::{render_scouting, ScoutingViewState};
use crate::views::settings::{render_settings, SettingsInputs};
use crate::views::tactic_gameplans::{render_gameplans, GamePlansViewState};
use crate::views::team::{
    apply_tactic_to_app, fill_save_extras, ingest_squad_text, render_team_tab, replace_squad,
    sync_animated_pitch, take_save_tactics, TeamViewState,
};
use crate::views::tactic_analyse::{render_tactic_analyse, AnalyseViewState};
use crate::views::tactic_import::{render_import, spawn_inspect_fmf, ImportViewState};
use crate::views::tactic_setpieces::render_setpieces;
use crate::views::tactic_sheet::render_sheet;
use crate::views::tactic_start::render_no_tactic;
use crate::views::training::{render_training, TrainingViewState};
use crate::views::scouting::{
    is_full_save_export, spawn_ingest_scout_path, spawn_load_scout_db,
    spawn_parse_exported_scout_db, ScoutLoad,
};
use crate::widgets::common::{
    busy_floating_card_clickable, busy_top_bar, head_font, pal, toast_banner, with_alpha,
    ClickHandler, RADIUS,
};
use crate::widgets::pitch_animated::AnimatedPitchView;
use crate::widgets::pitch_interactive::PitchPhaseMode;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::path::PathBuf;
use ta_backend::{
    auto_update_fmsave_if_due, export_save, export_save_db, latest_save, plugin_install,
    plugin_status, save_needs_reload, scout_db_cache_key, SaveDb, SaveExport, SaveInfo,
};
use ta_core::live::sim_model::sim_model;
use ta_core::engine::parsers::majority_club;
use ta_core::planning::parse_save_squad;
use ta_core::types::{Lang, Player};
use ta_core::APP_VERSION;

/// Root GPUI application view.
pub struct ArchitectApp {
    pub state: AppState,
    pub section: NavSection,
    pub team_tab: TeamTab,
    pub tactic_tab: TacticTab,
    pub pitch_mode: PitchPhaseMode,
    pub selected_slot: Option<usize>,
    pub settings_inputs: SettingsInputs,
    pub animated_pitch: Entity<AnimatedPitchView>,
    pub team_ui: TeamViewState,
    pub scout_ui: ScoutingViewState,
    pub gen_ui: GeneratorViewState,
    pub gameplans_ui: GamePlansViewState,
    pub analyse_ui: AnalyseViewState,
    pub import_ui: ImportViewState,
    pub sheet_ui: SheetViewState,
    pub setpiece_ui: SetPiecesViewState,
    pub training_ui: TrainingViewState,
    pub cache: RenderCache,
    focus_handle: FocusHandle,
}

impl ArchitectApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_state(AppState::load_default(), window, cx)
    }

    pub fn with_state(state: AppState, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings_inputs = SettingsInputs::new(
            &state.custom_save_dir,
            &state.custom_fm_dir,
            &state.my_club,
            window,
            cx,
        );
        let lang = state.lang;
        let initial_sim = state.has_tactic().then(|| sim_model(&state.match_tactic(), lang));
        let initial_squad = state.squad.clone();
        let animated_pitch = cx.new(|_| {
            let mut v = AnimatedPitchView::new(lang);
            v.sync_squad(&initial_squad);
            v.set_model(initial_sim);
            v
        });
        let focus_handle = cx.focus_handle();
        let team_ui = TeamViewState::with_search_input(window, cx);

        Self {
            state,
            section: NavSection::Home,
            team_tab: TeamTab::Squad,
            tactic_tab: TacticTab::Analyse,
            pitch_mode: PitchPhaseMode::Ip,
            selected_slot: Some(0),
            settings_inputs,
            animated_pitch,
            team_ui,
            scout_ui: ScoutingViewState::default(),
            gen_ui: GeneratorViewState::default(),
            gameplans_ui: GamePlansViewState::default(),
            analyse_ui: AnalyseViewState::default(),
            import_ui: ImportViewState::default(),
            sheet_ui: SheetViewState::default(),
            setpiece_ui: SetPiecesViewState::default(),
            training_ui: TrainingViewState::default(),
            cache: RenderCache::default(),
            focus_handle,
        }
    }

    /// Makes `tactic` the active tactic (persisted, animated pitch re-synced) without changing screen.
    pub fn apply_active_tactic(&mut self, tactic: ta_core::types::Tactic, cx: &mut Context<Self>) {
        apply_tactic_to_app(self, tactic, false, cx);
    }

    pub fn set_lang(&mut self, lang: Lang, cx: &mut Context<Self>) {
        if self.state.lang != lang {
            self.state.lang = lang;
            self.state.persist();
            self.scout_ui.club_changed();
            let updated_sim =
                self.state.has_tactic().then(|| sim_model(&self.state.match_tactic(), lang));
            self.animated_pitch.update(cx, |v, cx| {
                v.lang = lang;
                v.set_model(updated_sim);
                cx.notify();
            });
            cx.notify();
        }
    }

    pub fn set_dark_mode(&mut self, dark: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.state.dark_mode = dark;
        self.state.apply_theme(Some(window), cx);
        self.state.persist();
        cx.notify();
    }

    /// Scans for the newest `.fm` save on a background thread.
    pub fn spawn_scan_latest_save(&mut self, cx: &mut Context<Self>) {
        let custom = non_empty(&self.state.custom_save_dir).map(str::to_string);
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { latest_save(custom.as_deref()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.state.last_save_info = found;
                cx.notify();
            });
        })
        .detach();
    }

    /// Runs `latest_save` + single-pass `export_save_db` (`fmsave`: managed club + full scouting DB
    /// in one `.fm` decompression, falling back to `export_save` if needed) on a background thread
    /// and loads the managed squad into `state.squad`.
    pub fn spawn_read_save_now(&mut self, cx: &mut Context<Self>) {
        let lang = self.state.lang;
        let custom = non_empty(&self.state.custom_save_dir).map(str::to_string);
        self.state.set_busy(
            lang.pick("A ler save do FM27 (fmsave)…", "Reading FM27 save (fmsave)…"),
            Some(0.3),
        );
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let info = latest_save(custom.as_deref())?;
                    let db_key = scout_db_cache_key(&info.path);
                    let (export, preloaded_db): (Result<SaveExport, String>, Option<SaveDb>) =
                        match export_save_db(&info.path) {
                            Ok(raw) if !raw.squad.trim().is_empty() => {
                                let exp = SaveExport {
                                    save: raw.save.clone(),
                                    modified: raw.modified,
                                    content: raw.squad.clone(),
                                    runner: raw.runner.clone(),
                                };
                                (Ok(exp), Some(raw))
                            }
                            Ok(raw) => (export_save(&info.path), Some(raw)),
                            Err(_) => (export_save(&info.path), None),
                        };
                    // Keep fmsave-only extras (sharpness, traits, team_slot) when reading the managed club.
                    let squad: Vec<Player> = export
                        .as_ref()
                        .ok()
                        .map(|e| parse_save_squad(&e.content, lang))
                        .unwrap_or_default();
                    Some((info, db_key, export, squad, preloaded_db))
                })
                .await;

            let _ = this.update(cx, |this, cx| {
                this.state.clear_busy();
                match result {
                    None => {
                        let msg = this.state.lang.pick(
                            "Nenhum save .fm encontrado nas pastas habituais.",
                            "No .fm save found in standard folders.",
                        );
                        this.state.last_save_info = None;
                        this.state.last_save_err = Some(msg.to_string());
                        this.state.set_toast_action(
                            msg,
                            ToastKind::Warn,
                            ToastAction::navigate(
                                this.state.lang.pick("Abrir Definições", "Open Settings"),
                                NavSection::Settings,
                                None,
                                None,
                            ),
                        );
                    }
                    Some((info, db_key, Ok(exp), squad, preloaded_db)) => {
                        let lines = exp.content.lines().count().saturating_sub(1);
                        let summary = format!("{} ({} linhas via {})", exp.save, lines, exp.runner);
                        this.state.last_save_info = Some(info);
                        this.state.last_save_mtime = exp.modified;
                        this.state.last_save_read = Some(summary.clone());
                        this.state.last_save_err = None;
                        let lang = this.state.lang;
                        if squad.is_empty() {
                            this.state.set_toast(
                                format!("{}: {}", lang.pick("Save lido", "Save read"), summary),
                                ToastKind::Success,
                            );
                        } else {
                            let n = this.state.squad.len();
                            let matched = fill_save_extras(&mut this.state.squad, &squad, true);
                            if matched > 0 && matched * 2 >= n {
                                // Same club as the loaded (e.g. live) squad: keep its players and
                                // fill in what only the save has.
                                this.scout_ui.club_changed();
                                sync_animated_pitch(this, cx);
                                this.state.set_toast_action(
                                    match lang {
                                        Lang::Pt => format!("Dados do save adicionados a {} de {} jogadores.", matched, n),
                                        Lang::En => format!("Save data added to {} of {} players.", matched, n),
                                    },
                                    ToastKind::Success,
                                    ToastAction::navigate(
                                        lang.pick("Ver plantel", "View squad"),
                                        NavSection::Team,
                                        Some(TeamTab::Squad),
                                        None,
                                    ),
                                );
                            } else {
                                let count = squad.len();
                                let club = majority_club(&squad).club;
                                let suffix = club.as_deref().map(|c| format!(" — {}", c)).unwrap_or_default();
                                replace_squad(this, squad, format!("{} (fmsave)", exp.save), club, cx);
                                this.state.set_toast_action(
                                    match lang {
                                        Lang::Pt => format!("Plantel lido do save{}: {} jogadores.", suffix, count),
                                        Lang::En => format!("Squad read from save{}: {} players.", suffix, count),
                                    },
                                    ToastKind::Success,
                                    ToastAction::navigate(
                                        lang.pick("Gerar tática", "Generate tactic"),
                                        NavSection::Team,
                                        Some(TeamTab::Generator),
                                        None,
                                    ),
                                );
                            }
                        }
                        this.state.persist();
                        if let Some(raw_db) = &preloaded_db {
                            take_save_tactics(this, &raw_db.tactics, cx);
                        }
                        // Parse the already-exported Scouting DB off-thread without re-running fmsave.
                        if let Some(raw_db) = preloaded_db {
                            spawn_parse_exported_scout_db(this, raw_db, db_key, cx);
                        } else {
                            spawn_load_scout_db(this, ScoutLoad::Background, cx);
                        }
                    }
                    Some((info, _, Err(err), _, _)) => {
                        this.state.last_save_info = Some(info);
                        this.state.last_save_err = Some(err.clone());
                        this.state.persist();
                        this.state.set_toast(err, ToastKind::Error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// While `auto_save_poll` is on, re-reads the newest `.fm` save (via `spawn_read_save_now`)
    /// once it is newer than the last one read and has stopped changing. Scans every 5 s off-thread.
    pub fn start_save_poll(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut prev: Option<SaveInfo> = None;
            let mut attempted = 0u64;
            loop {
                let Ok(dir) = this.update(cx, |this, _| this.save_poll_dir()) else {
                    break;
                };
                if let Some(dir) = dir {
                    let latest = cx
                        .background_executor()
                        .spawn(async move { latest_save(dir.as_deref()) })
                        .await;
                    let started = this.update(cx, |this, cx| {
                        this.read_save_if_due(latest.as_ref(), prev.as_ref(), attempted, cx)
                    });
                    match started {
                        Ok(Some(modified)) => attempted = modified,
                        Ok(None) => {}
                        Err(_) => break,
                    }
                    prev = latest;
                } else {
                    (prev, attempted) = (None, 0);
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(5))
                    .await;
            }
        })
        .detach();
    }

    /// Save folder to poll (`Some(None)` = the default folders), or `None` while auto-poll is off.
    fn save_poll_dir(&self) -> Option<Option<String>> {
        let st = &self.state;
        st.auto_save_poll
            .then(|| non_empty(&st.custom_save_dir).map(str::to_string))
    }

    /// Starts a save read when `latest` is due (see `save_needs_reload`) and nothing else is
    /// running. Returns the mtime it started reading.
    fn read_save_if_due(
        &mut self,
        latest: Option<&SaveInfo>,
        prev: Option<&SaveInfo>,
        attempted: u64,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let st = &self.state;
        let save = latest.filter(|_| st.auto_save_poll && st.busy.is_none())?;
        if !save_needs_reload(save, prev, st.last_save_mtime, attempted) {
            return None;
        }
        let modified = save.modified;
        self.spawn_read_save_now(cx);
        Some(modified)
    }

    /// Non-blocking 24h background check to keep the cached `uvx` `fmsave` runner up to date.
    /// Deferred 60s after launch so it never contends with `uv` cache locks during initial save reads.
    /// Offline-safe: silently does nothing when offline or already on the latest version.
    pub fn start_fmsave_update_check(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(60))
                .await;
            let upgraded = cx
                .background_executor()
                .spawn(async move { auto_update_fmsave_if_due() })
                .await;
            if let Some((prev, next)) = upgraded {
                let _ = this.update(cx, |this, cx| {
                    let msg = format!(
                        "{}: {} → {}",
                        this.state
                            .lang
                            .pick("fmsave atualizado", "fmsave updated"),
                        prev,
                        next
                    );
                    this.state.set_toast(msg, ToastKind::Info);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Refreshes `plugin_status` off-thread.
    pub fn spawn_refresh_plugin_status(&mut self, cx: &mut Context<Self>) {
        let custom_fm = non_empty(&self.state.custom_fm_dir).map(str::to_string);
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move { plugin_status(custom_fm.as_deref()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.state.plugin_info = status;
                cx.notify();
            });
        })
        .detach();
    }

    /// Installs or updates the embedded `TacticalBibleBridge.dll` off-thread.
    pub fn spawn_install_plugin(&mut self, cx: &mut Context<Self>) {
        let lang = self.state.lang;
        let custom_fm = non_empty(&self.state.custom_fm_dir).map(str::to_string);
        self.state.set_busy(
            lang.pick("A instalar plugin no FM27…", "Installing FM27 plugin…"),
            Some(0.5),
        );
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { plugin_install(custom_fm.as_deref()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.state.clear_busy();
                match res {
                    Ok(status) => {
                        this.state.plugin_info = status;
                        this.state.set_toast(
                            this.state.lang.pick(
                                "Plugin instalado em BepInEx/plugins/TacticalBibleBridge.",
                                "Plugin installed in BepInEx/plugins/TacticalBibleBridge.",
                            ),
                            ToastKind::Success,
                        );
                    }
                    Err(err) => {
                        let lang = this.state.lang;
                        let msg = match err {
                            ta_backend::PluginError::FmDirNotFound => lang
                                .pick("Não encontrei a pasta do FM27", "FM27 installation folder not found")
                                .to_string(),
                            ta_backend::PluginError::BepInExMissing => lang
                                .pick("O BepInEx não está instalado no FM27", "BepInEx is not installed in FM27")
                                .to_string(),
                            ta_backend::PluginError::PluginInUse => lang
                                .pick(
                                    "Feche o FM27 e tente outra vez (o plugin está em uso)",
                                    "Close FM27 and try again (the plugin DLL is in use)",
                                )
                                .to_string(),
                            ta_backend::PluginError::Io(e) => e.to_string(),
                        };
                        this.state.set_toast_action(
                            msg,
                            ToastKind::Error,
                            ToastAction::navigate(
                                lang.pick("Abrir Definições", "Open Settings"),
                                NavSection::Settings,
                                None,
                                None,
                            ),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Settings › "check connection": PING/VERSION over the bridge (forced), with a toast.
    pub fn spawn_ping_bridge(&mut self, cx: &mut Context<Self>) {
        let lang = self.state.lang;
        self.state.set_busy(
            lang.pick("A verificar ligação ao Bridge…", "Checking FM27 Bridge connection…"),
            Some(0.5),
        );
        cx.notify();

        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move { BackendBridgeTransport::client(lang).status(true) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.state.clear_busy();
                let lang = this.state.lang;
                if status.ok && status.ready {
                    this.state.set_toast(lang.pick("Bridge FM27 ligado.", "FM27 Bridge connected."), ToastKind::Success);
                } else if status.ok {
                    this.state.set_toast(
                        lang.pick(
                            "O FM está aberto mas ainda não carregou um jogo.",
                            "FM is open but has not loaded a game yet.",
                        ),
                        ToastKind::Warn,
                    );
                } else {
                    this.state.set_toast(
                        status.err.clone().unwrap_or_else(|| "no reply".into()),
                        ToastKind::Warn,
                    );
                }
                this.state.bridge_status = status;
                cx.notify();
            });
        })
        .detach();
    }

    /// Keeps `state.bridge_status` fresh (as the browser build's `fmbRefresh`, 15 s throttle),
    /// so the "… in FM" buttons reflect whether FM and the plugin are up.
    pub fn start_bridge_status_poll(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            if this.update(cx, spawn_refresh_bridge_status).is_err() {
                break;
            }
            cx.background_executor().timer(std::time::Duration::from_secs(15)).await;
        })
        .detach();
    }

    fn handle_dropped_paths(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        self.state.last_dropped_files = paths.to_vec();

        for path in paths {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();
            if ext == "json" {
                match self.state.import_backup_path(path) {
                    Ok(msg) => {
                        self.state.apply_theme(Some(window), cx);
                        self.settings_inputs.sync_from_state(self, window, cx);
                        self.training_ui.live_te = None;
                        self.team_ui.clear_opponent_ui();
                        self.scout_ui.club_changed();
                        self.scout_ui.invalidate_cache();
                        sync_animated_pitch(self, cx);
                        self.state.set_toast(msg, ToastKind::Success);
                    }
                    Err(err) => self.state.set_toast(err, ToastKind::Error),
                }
            } else if ext == "fmf" {
                self.section = NavSection::Tactic;
                self.tactic_tab = TacticTab::Import;
                spawn_inspect_fmf(self, path.clone(), cx);
            } else {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                match std::fs::read(path) {
                    Ok(bytes) => {
                        let text = String::from_utf8_lossy(&bytes);
                        if is_full_save_export(&text) {
                            spawn_ingest_scout_path(self, path.clone(), cx);
                            self.section = NavSection::Scouting;
                        } else {
                            ingest_squad_text(self, &text, &name, None, cx);
                            self.section = NavSection::Team;
                            self.team_tab = if self.state.opponent_source == name {
                                TeamTab::Opponent
                            } else {
                                TeamTab::Squad
                            };
                        }
                    }
                    Err(err) => self.state.set_toast(format!("{name}: {err}"), ToastKind::Error),
                }
            }
        }
        cx.notify();
    }

    /// Red club-colored top bar (browser build `#nav .tb-row`): FM27 badge, main sections in
    /// condensed capitals, status lights, read-save, EN|PT and the Settings gear. Narrow windows
    /// drop the labels first (status, brand, button text), as the browser build's media queries.
    fn render_topbar(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.state.lang;
        let ink: Hsla = rgb(pal::BAR_INK).into();
        let ink_soft = with_alpha(ink, 0.86);
        let shade = |a: f32| -> Hsla { with_alpha(rgb(pal::BLACK).into(), a) };
        let compact = self.state.nav_compact || width < 760.0;
        let show_status_labels = width >= 1560.0;
        let show_brand_label = width >= 1366.0;
        let tight = width < 1180.0;

        let mut nav = div().h_flex().h_full().min_w_0().overflow_hidden();
        for section in NavSection::MAIN {
            let active = section == self.section;
            nav = nav.child(
                div()
                    .id(("nav", section as usize))
                    .relative()
                    .h_full()
                    .flex()
                    .flex_none()
                    .items_center()
                    .px(px(if tight { 9.0 } else { 13.0 }))
                    .cursor_pointer()
                    .font_family(head_font())
                    .text_size(px(if tight { 15.0 } else { 16.0 }))
                    .font_semibold()
                    .text_color(if active { ink } else { ink_soft })
                    .when(active, |d| d.bg(shade(0.24)))
                    .hover(|s| s.bg(shade(0.14)).text_color(ink))
                    .child(if compact {
                        section.icon().to_string()
                    } else {
                        section.label(lang).to_uppercase()
                    })
                    .when(active, |d| {
                        d.child(div().absolute().left(px(10.0)).right(px(10.0)).bottom_0().h(px(3.0)).bg(ink))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.section = section;
                        cx.notify();
                    })),
            );
        }

        let dot = |on: bool| {
            div()
                .flex_none()
                .size(px(8.0))
                .rounded_full()
                .bg(if on { rgb(pal::DOT_OK).into() } else { with_alpha(ink, 0.35) })
        };
        let stat = |id: &'static str, on: bool, label: String, tip: String| {
            div()
                .id(id)
                .h_flex()
                .items_center()
                .gap(px(6.0))
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(RADIUS))
                .cursor_pointer()
                .hover(|s| s.bg(shade(0.18)))
                .text_xs()
                .text_color(ink)
                .child(dot(on))
                .when(show_status_labels, |d| d.child(label))
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        };
        let squad_n = self.state.squad.len();
        let squad_label = if squad_n > 0 {
            let mut s = format!("{squad_n} {}", lang.pick("jogadores", "players"));
            if !self.state.my_club.is_empty() {
                s.push_str(" · ");
                s.push_str(&self.state.my_club);
            }
            s
        } else {
            lang.pick("Sem plantel", "No squad").to_string()
        };
        let save_tip = match (&self.state.last_save_err, &self.state.last_save_read) {
            (Some(_), _) => lang.pick("Save: erro (ver Definições)", "Save: error (see Settings)").to_string(),
            (None, Some(msg)) => format!("Save: {msg}"),
            (None, None) => lang.pick("Save: ainda não lido", "Save: not read yet").to_string(),
        };
        let has_opp = !self.state.opponent.is_empty();
        let bst = &self.state.bridge_status;
        let fm_tip = if bst.ok && bst.ready {
            lang.pick("FM ligado (Tactical Bible Bridge)", "FM connected (Tactical Bible Bridge)")
        } else if bst.ok {
            lang.pick("FM aberto, à espera do jogo", "FM open, waiting for the game")
        } else {
            lang.pick(
                "FM não ligado (plugin opcional, ver Definições)",
                "FM not connected (optional plugin, see Settings)",
            )
        };

        let bar_btn = |id: &'static str, label: String, on: bool| {
            div()
                .id(id)
                .h(px(30.0))
                .px(px(10.0))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .rounded(px(RADIUS))
                .border_1()
                .cursor_pointer()
                .text_sm()
                .when(on, |d| d.bg(ink).border_color(ink).text_color(rgb(pal::BAR)))
                .when(!on, |d| {
                    d.bg(shade(0.2))
                        .border_color(with_alpha(ink, 0.28))
                        .text_color(ink)
                        .hover(|s| s.border_color(ink))
                })
                .child(label)
        };
        let read_label = if show_brand_label {
            format!("📂  {}", lang.pick("Ler save agora", "Read save now"))
        } else {
            "📂".to_string()
        };
        let lang_seg = div()
            .h_flex()
            .flex_none()
            .rounded(px(RADIUS))
            .border_1()
            .border_color(with_alpha(ink, 0.3))
            .overflow_hidden()
            .children([(Lang::En, "EN"), (Lang::Pt, "PT")].map(|(l, n)| {
                let on = lang == l;
                div()
                    .id(n)
                    .h(px(28.0))
                    .px(px(12.0))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .text_sm()
                    .when(on, |d| d.bg(ink).text_color(rgb(pal::BAR)))
                    .when(!on, |d| d.text_color(ink).hover(|s| s.bg(shade(0.14))))
                    .child(n)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_lang(l, cx)))
            }));
        let settings_on = self.section == NavSection::Settings;

        div()
            .h_flex()
            .flex_none()
            .w_full()
            .h(px(48.0))
            .pl(px(6.0))
            .pr(px(10.0))
            .gap_1()
            .items_center()
            .bg(rgb(pal::BAR))
            .text_color(ink)
            .shadow_md()
            .child(
                div()
                    .id("brand")
                    .h_flex()
                    .flex_none()
                    .h_full()
                    .items_center()
                    .gap(px(9.0))
                    .pl(px(6.0))
                    .pr(px(10.0))
                    .cursor_pointer()
                    .child(
                        div()
                            .size(px(34.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(RADIUS))
                            .bg(ink)
                            .text_color(rgb(pal::BAR))
                            .font_family(head_font())
                            .text_size(px(12.0))
                            .font_bold()
                            .child("FM27"),
                    )
                    .when(show_brand_label, |d| {
                        d.child(
                            div()
                                .font_family(head_font())
                                .text_size(px(17.0))
                                .font_bold()
                                .child("TACTICAL ARCHITECT"),
                        )
                    })
                    .tooltip(|window, cx| {
                        Tooltip::new(format!("FM27 Tactical Architect v{APP_VERSION}")).build(window, cx)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.section = NavSection::Home;
                        cx.notify();
                    })),
            )
            .child(nav)
            .child(
                div()
                    .ml_auto()
                    .h_flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap(px(if show_status_labels { 12.0 } else { 8.0 }))
                            .child(stat("st-squad", squad_n > 0, squad_label, save_tip).on_click(
                                cx.listener(|this, _, _, cx| {
                                    if this.state.last_save_err.is_some() {
                                        this.section = NavSection::Settings;
                                    } else {
                                        this.section = NavSection::Team;
                                        this.team_tab = TeamTab::Squad;
                                    }
                                    cx.notify();
                                }),
                            ))
                            .child(
                                stat(
                                    "st-opp",
                                    has_opp,
                                    lang.pick(
                                        if has_opp { "Adversário carregado" } else { "Sem adversário" },
                                        if has_opp { "Opponent loaded" } else { "No opponent" },
                                    )
                                    .to_string(),
                                    lang.pick("Adversário", "Opponent").to_string(),
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.section = NavSection::Team;
                                    this.team_tab = TeamTab::Opponent;
                                    cx.notify();
                                })),
                            )
                            .child(
                                stat("st-fm", bst.ok && bst.ready, "FM".into(), fm_tip.to_string())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.section = NavSection::Settings;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        bar_btn("read-save-now", read_label, false)
                            .tooltip(move |window, cx| {
                                Tooltip::new(lang.pick(
                                    "Ler o save mais recente do FM27 (Ctrl+Shift+L)",
                                    "Read the latest FM27 save (Ctrl+Shift+L)",
                                ))
                                .build(window, cx)
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.spawn_read_save_now(cx))),
                    )
                    .child(lang_seg)
                    .child(
                        div()
                            .id("nav-settings")
                            .size(px(34.0))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded(px(RADIUS))
                            .cursor_pointer()
                            .text_size(px(18.0))
                            .text_color(ink)
                            .when(settings_on, |d| d.bg(shade(0.24)))
                            .hover(|s| s.bg(shade(0.24)))
                            .child("⚙")
                            .tooltip(move |window, cx| {
                                Tooltip::new(NavSection::Settings.label(lang)).build(window, cx)
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.section = NavSection::Settings;
                                cx.notify();
                            })),
                    ),
            )
    }

    /// Screen tabs or breadcrumb under the top bar (browser build `.tb-sub`).
    fn render_subbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let lang = self.state.lang;
        let bar = div()
            .h_flex()
            .flex_none()
            .w_full()
            .h(px(36.0))
            .px_4()
            .gap(px(2.0))
            .items_stretch()
            .bg(theme.tab_bar)
            .border_b_1()
            .border_color(theme.border);
        let tab = |id: (&'static str, usize), label: &'static str, on: bool| {
            div()
                .id(id)
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .px(px(12.0))
                .cursor_pointer()
                .text_sm()
                .when(on, |d| {
                    d.text_color(theme.foreground)
                        .font_semibold()
                        .child(div().absolute().left_0().right_0().bottom_0().h(px(2.0)).bg(rgb(pal::BAR)))
                })
                .when(!on, |d| d.text_color(theme.muted_foreground).hover(|s| s.text_color(theme.foreground)))
                .child(label)
        };
        match self.section {
            NavSection::Team => bar.children(TeamTab::ALL.map(|t| {
                tab(("team-tab", t.index()), t.label(lang), t == self.team_tab).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.team_tab = t;
                        cx.notify();
                    },
                ))
            })),
            NavSection::Tactic => bar.children(TacticTab::ALL.map(|t| {
                tab(("tactic-tab", t.index()), t.label(lang), t == self.tactic_tab).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.tactic_tab = t;
                        cx.notify();
                    },
                ))
            })),
            section => bar.child(
                div()
                    .flex()
                    .items_center()
                    .font_family(head_font())
                    .text_size(px(14.0))
                    .font_semibold()
                    .text_color(theme.muted_foreground)
                    .child(section.label(lang).to_uppercase()),
            ),
        }
    }

    /// Whether the current screen has nothing to show until a tactic is loaded. Best XI and
    /// Opponent ask for their players first.
    fn lacks_tactic(&self) -> bool {
        let needs_tactic = match self.section {
            NavSection::Tactic => self.tactic_tab != TacticTab::Import,
            NavSection::Training => true,
            NavSection::Team => match self.team_tab {
                TeamTab::BestXi => self.state.squad.len() >= 11,
                TeamTab::Opponent => !self.state.opponent.is_empty(),
                TeamTab::Squad | TeamTab::Generator | TeamTab::Sell => false,
            },
            NavSection::Home | NavSection::Scouting | NavSection::Settings => false,
        };
        needs_tactic && !self.state.has_tactic()
    }

    fn render_content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.lacks_tactic() {
            return render_no_tactic(self, cx);
        }
        match self.section {
            NavSection::Home => render_home(self, cx).into_any_element(),
            NavSection::Team => render_team_tab(self, window, cx),
            NavSection::Scouting => render_scouting(self, window, cx).into_any_element(),
            NavSection::Tactic => match self.tactic_tab {
                TacticTab::Analyse => render_tactic_analyse(self, window, cx).into_any_element(),
                TacticTab::AnimatedPitch => self.animated_pitch.clone().into_any_element(),
                TacticTab::GameStates => render_gameplans(self, cx).into_any_element(),
                TacticTab::SetPieces => render_setpieces(self, cx).into_any_element(),
                TacticTab::Fm27Sheet => render_sheet(self, cx).into_any_element(),
                TacticTab::Import => render_import(self, cx).into_any_element(),
            },
            NavSection::Training => render_training(self, cx).into_any_element(),
            NavSection::Settings => render_settings(self, cx).into_any_element(),
        }
    }
}

impl Render for ArchitectApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = f32::from(window.viewport_size().width);
        let content = self.render_content(window, cx);
        let on_set_pieces =
            self.section == NavSection::Tactic && self.tactic_tab == TacticTab::SetPieces;
        let setpiece_guide = (on_set_pieces && !self.lacks_tactic())
            .then(|| render_setpiece_guide(self, cx))
            .flatten();
        let topbar = self.render_topbar(width, cx).into_any_element();
        let subbar = self.render_subbar(cx).into_any_element();
        let theme = cx.theme();

        div()
            .id("architect-root")
            .key_context("ArchitectApp")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &ToggleCompactNav, _, cx| {
                this.state.nav_compact = !this.state.nav_compact;
                this.state.persist();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ReadSaveNow, _, cx| {
                this.spawn_read_save_now(cx);
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.handle_dropped_paths(paths.paths(), window, cx);
            }))
            .relative()
            .v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(topbar)
            .child(subbar)
            .when_some(self.state.busy.as_ref(), |d, busy| d.child(busy_top_bar(busy, cx)))
            .child(
                div()
                    .id("main-scroll-area")
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(22.0))
                    .pt(px(18.0))
                    .pb(px(60.0))
                    .child(div().w_full().min_w_0().child(content)),
            )
            .when_some(self.state.busy.as_ref(), |d, busy| {
                let reopen_sp = self
                    .setpiece_ui
                    .apply
                    .as_ref()
                    .is_some_and(|a| a.running && !a.open);
                let cb: Option<ClickHandler> = reopen_sp.then(|| {
                    Box::new(cx.listener(|this, _, _, cx| {
                        this.section = NavSection::Tactic;
                        this.tactic_tab = TacticTab::SetPieces;
                        if let Some(a) = this.setpiece_ui.apply.as_mut() {
                            a.open = true;
                        }
                        cx.notify();
                    })) as ClickHandler
                });
                d.child(busy_floating_card_clickable(busy, cb, cx))
            })
            .when_some(setpiece_guide, |d, g| d.child(g))
            .when_some(self.state.toast.as_ref(), |d, toast| {
                let action_cb = toast.action.clone().map(|action| {
                    cx.listener(move |this, _, _, cx| {
                        match &action {
                            ToastAction::Navigate {
                                section,
                                team_tab,
                                tactic_tab,
                                ..
                            } => {
                                this.section = *section;
                                if let Some(tt) = team_tab {
                                    this.team_tab = *tt;
                                }
                                if let Some(tac) = tactic_tab {
                                    this.tactic_tab = *tac;
                                }
                            }
                            ToastAction::OpenSetPieceApply { .. } => {
                                this.section = NavSection::Tactic;
                                this.tactic_tab = TacticTab::SetPieces;
                                if let Some(a) = this.setpiece_ui.apply.as_mut() {
                                    a.open = true;
                                }
                            }
                        }
                        this.state.clear_toast();
                        cx.notify();
                    })
                });
                d.child(toast_banner(
                    toast,
                    cx.listener(|this, _, _, cx| {
                        this.state.clear_toast();
                        cx.notify();
                    }),
                    action_cb,
                    cx,
                ))
            })
    }
}

fn main() {
    // gpui-kit's bundled icons (select chevrons, checkbox ticks, …) render only with its assets.
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(|cx| {
        gpui_kit::init(cx);
        bind_global_keys(cx);

        let initial_state = AppState::load_default();
        initial_state.apply_theme(None, cx);

        let bounds = Bounds::centered(None, size(px(1440.0), px(920.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("FM27 Tactical Architect".into()),
                ..Default::default()
            }),
            window_min_size: Some(size(px(1000.0), px(680.0))),
            ..Default::default()
        };

        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| {
                let mut app = ArchitectApp::with_state(initial_state, window, cx);
                app.start_bridge_status_poll(cx);
                app.start_save_poll(cx);
                app.start_fmsave_update_check(cx);
                app
            })
        })
        .expect("failed to open FM27 Tactical Architect window");
    });
}

#[cfg(test)]
mod tests {
    use super::state::{blank_tactic, AppState, NavSection, TacticTab, TeamTab};
    use super::views::tactic_start::start_tactic;
    use super::views::team::load_sample_squad;
    use super::ArchitectApp;
    use gpui_kit::{AppContext, TestAppContext, WindowBounds, WindowOptions};
    use ta_backend::StateStore;
    use ta_core::Lang;
    use super::views::scout_focus::{self, Load, Preset};
    use ta_core::types::{
        Attr, BridgeFocusArea, BridgeFocusItem, PosGroup, ReleaseClauses, ScoutDb, ScoutHid,
        ScoutPers, ScoutPlayer, ScoutPosKey,
    };

    fn sample_scout_db() -> ScoutDb {
        let player = |i: i32, age: u16, ca: u16, pa: u16, nat: i32| ScoutPlayer {
            id: format!("db{i}"),
            uid: Some(i.to_string()),
            uniq: Some(i.to_string()),
            name: format!("Test Player {i}"),
            name_lower: format!("test player {i}"),
            age: Some(age),
            nat: Some(nat),
            height: Some(180),
            ca: Some(ca),
            pa: Some(pa),
            pa_range: None,
            rep: Some(3000),
            wrep: Some(3000),
            club: "Club A".into(),
            club_lower: "club a".into(),
            club_uid: "10".into(),
            club_nat: Some(nat),
            club_rep: Some(4000),
            loan: false,
            loan_from: String::new(),
            value: Some(1_000_000),
            wage: Some(5_000),
            release: None,
            end: "2029-06-30".into(),
            status: "First Team".into(),
            foot: None,
            lf: Some(10),
            rf: Some(18),
            attrs: [10; Attr::COUNT],
            pos_r: [0; ScoutPosKey::COUNT],
            pos_mask: PosGroup::St.bit(),
            nat_pos_mask: PosGroup::St.bit() as u16,
            pos_raw: "STC".into(),
            pers: [0; ScoutPers::COUNT],
            hid: [0; ScoutHid::COUNT],
        };
        let mut with_clause = player(2, 24, 130, 140, 1);
        with_clause.release = Some(Box::new(ReleaseClauses {
            general: Some(2_000_000),
            domestic: Some(800_000),
            ..ReleaseClauses::default()
        }));
        ScoutDb {
            players: vec![
                player(1, 17, 80, 160, 1),
                with_clause,
                player(3, 19, 90, 170, 99),
            ],
            nations: [(1, "England".to_string())].into_iter().collect(),
            date: Some("2027-01-15".into()),
            ..ScoutDb::default()
        }
    }

    /// Every screen renders a full frame in both languages with a loaded squad (no panics
    /// from indexing, empty states or engine calls inside render paths).
    #[gpui_kit::test]
    fn every_screen_renders_in_both_languages(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let dir = std::env::temp_dir().join(format!("ta-app-render-{}", std::process::id()));
        for lang in [Lang::En, Lang::Pt] {
            let mut state = AppState::load_from(StateStore::new(dir.join("state.json")));
            state.lang = lang;
            let (handle, app) = cx.update(|cx| {
                gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(gpui_kit::Bounds::centered(
                            None,
                            gpui_kit::size(gpui_kit::px(1440.0), gpui_kit::px(920.0)),
                            cx,
                        ))),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| cx.new(|cx| ArchitectApp::with_state(state, window, cx)),
                )
                .expect("open test window")
            });
            let mut screens = vec![(NavSection::Home, None, None)];
            screens.extend(TeamTab::ALL.iter().map(|t| (NavSection::Team, Some(*t), None)));
            screens.push((NavSection::Scouting, None, None));
            screens.extend(TacticTab::ALL.iter().map(|t| (NavSection::Tactic, None, Some(*t))));
            screens.push((NavSection::Training, None, None));
            screens.push((NavSection::Settings, None, None));
            assert_eq!(screens.len(), 15);
            for (squad, tactic) in [(false, false), (true, false), (true, true)] {
                for &(section, team_tab, tactic_tab) in &screens {
                    cx.update_window(handle, |_, window, cx| {
                        app.update(cx, |app, cx| {
                            if squad && app.state.squad.is_empty() {
                                load_sample_squad(app, cx);
                            }
                            assert!(tactic || !app.state.has_tactic(), "nothing may preload a tactic");
                            // An opponent without a tactic must not reach the match report.
                            let opponent = if squad && !tactic {
                                app.state.squad.clone()
                            } else {
                                Vec::new()
                            };
                            app.state.set_opponent(opponent, "Sample FC".into());
                            if tactic && !app.state.has_tactic() {
                                start_tactic(app, blank_tactic(lang), cx);
                            }
                            app.section = section;
                            if let Some(t) = team_tab {
                                app.team_tab = t;
                            }
                            if let Some(t) = tactic_tab {
                                app.tactic_tab = t;
                            }
                            // With a squad, also render the Squad screen's player profile overlay.
                            app.team_ui.selected_player_id =
                                app.state.squad.first().filter(|_| squad).map(|p| p.id.clone());
                        });
                        window.draw(cx).clear(cx);
                    })
                    .unwrap_or_else(|e| panic!("{lang:?} {section:?} {team_tab:?} {tactic_tab:?}: {e}"));
                }
            }
            // Squad › Ability and contract with the "Sell candidates" chip on: a sell-now player
            // with a falling-fee neighbour, and the column sorted by signal.
            cx.update_window(handle, |_, window, cx| {
                app.update(cx, |app, _| {
                    let mut db = sample_scout_db();
                    db.date = Some("2026-07-01".into());
                    app.state.scout_db = Some(db);
                    for (p, end) in app.state.squad.iter_mut().zip(["2029-06-30", "2027-06-30"]) {
                        (p.age, p.ca, p.pa, p.end) =
                            (Some(33.0), Some(140.0), Some(142.0), Some(end.into()));
                        p.pos = vec!["MC".into()];
                    }
                    let levels: Vec<_> = app.state.squad[..2]
                        .iter()
                        .map(|p| {
                            ta_core::planning::sell_signal(p, Some("2026-07-01"), None).map(|s| s.level)
                        })
                        .collect();
                    assert_eq!(
                        levels,
                        [
                            Some(ta_core::planning::SellLevel::SellNow),
                            Some(ta_core::planning::SellLevel::Watch)
                        ]
                    );
                    app.section = NavSection::Team;
                    app.team_tab = TeamTab::Squad;
                    app.team_ui.squad_mode = crate::views::team::SquadTableMode::Ability;
                    app.team_ui.sell_only = true;
                    app.team_ui.squad_sort = crate::views::team::SquadSortCol::Sell;
                });
                window.draw(cx).clear(cx);
                app.update(cx, |app, _| {
                    app.team_ui.sell_only = false;
                    app.team_ui.squad_sort = crate::views::team::SquadSortCol::None;
                    app.team_ui.squad_mode = crate::views::team::SquadTableMode::Roles;
                    app.state.scout_db = None;
                });
            })
            .unwrap_or_else(|e| panic!("{lang:?} squad sell candidates: {e}"));
            // Sell: a bid with every kind of payment, a clause of a past sale and an open player.
            cx.update_window(handle, |_, window, cx| {
                app.update(cx, |app, _| {
                    let mut db = sample_scout_db();
                    let me = db.players[0].clone();
                    db.offers = ta_core::planning::parse_sale_offers(&format!(
                        "head\n{},9,Buyer FC,900000,300000,100000,40,submitted",
                        me.uid.clone().unwrap()
                    ));
                    app.state.my_club = me.club.clone();
                    app.state.sell_ons = vec![ta_core::types::SellOnWatch {
                        player: me.uniq.clone().or(me.uid.clone()).unwrap(),
                        name: me.name.clone(),
                        seller_uid: me.club_uid.clone(),
                        buyer_uid: me.club_uid.clone(),
                        buyer: me.club.clone(),
                        percent: 40,
                        joined: Some("2026-01-01".into()),
                        seen: "2026-01-01".into(),
                    }];
                    app.state.scout_db = Some(db);
                    app.scout_ui.club_changed();
                    app.section = NavSection::Team;
                    app.team_tab = TeamTab::Sell;
                    app.team_ui.sale_all = true;
                    app.team_ui.sale_open = Some(me.id);
                });
                window.draw(cx).clear(cx);
                app.update(cx, |app, _| {
                    let plan = app.scout_ui.sale.take().expect("the plan was worked out");
                    assert_eq!(plan.offers.len(), 1);
                    app.state.my_club.clear();
                    app.state.sell_ons.clear();
                    app.state.scout_db = None;
                });
            })
            .unwrap_or_else(|e| panic!("{lang:?} sell: {e}"));
            // Opponent › next-match plan with one planned instruction and one ticked OI, then the
            // Analyse banner it raises.
            cx.update_window(handle, |_, window, cx| {
                app.update(cx, |app, _| {
                    let mut opp = app.state.squad.clone();
                    for v in opp.iter_mut().flat_map(|p| p.a.values_mut()) {
                        *v = 20.0;
                    }
                    app.state.set_opponent(opp, "Sample FC".into());
                    let rep = ta_core::engine::insights::opponent_report(
                        &app.state.tactic,
                        &app.state.squad,
                        &app.state.opponent,
                        app.state.fit_mode,
                        lang,
                    );
                    let item = rep.plan.first().expect("a stronger opponent yields a plan");
                    let danger = rep
                        .dangers
                        .first()
                        .expect("a stronger opponent has threats");
                    let oi = ta_core::types::MatchPlan::oi_key(&danger.player_id, danger.ois[0]);
                    let plan = app.state.plan_mut();
                    plan.ti.insert(item.ti.to_string(), item.value);
                    plan.ois_done.insert(oi);
                    app.section = NavSection::Team;
                    app.team_tab = TeamTab::Opponent;
                });
                window.draw(cx).clear(cx);
                app.update(cx, |app, _| {
                    app.section = NavSection::Tactic;
                    app.tactic_tab = TacticTab::Analyse;
                });
                window.draw(cx).clear(cx);
                app.update(cx, |app, _| {
                    assert!(
                        app.state.set_opponent(Vec::new(), String::new()),
                        "the plan ends with the opponent"
                    );
                    assert!(app.state.active_plan().is_none());
                });
            })
            .unwrap_or_else(|e| panic!("{lang:?} next-match plan: {e}"));
            // Apply-in-FM popup phases (state set directly: no bridge connection is opened).
            for phase in 0..3 {
                cx.update_window(handle, |_, window, cx| {
                    app.update(cx, |app, cx| {
                        app.section = NavSection::Tactic;
                        app.tactic_tab = TacticTab::SetPieces;
                        let plan = ta_core::engine::set_piece_plan(
                            &app.state.tactic,
                            &app.state.squad,
                            &app.state.opponent,
                            app.state.fit_mode,
                            lang,
                        )
                        .expect("set-piece plan with the sample squad");
                        app.setpiece_ui.apply = Some(crate::views::tactic_setpieces::SpApplyState {
                            plan,
                            log: vec!["No FM, abra Táticas › Bolas paradas › Cantos".into(), "A aplicar o canto ofensivo".into()],
                            running: phase == 0,
                            open: true,
                            result: match phase {
                                0 => None,
                                1 => Some(Ok(vec!["Corner takers set".into()])),
                                _ => Some(Err("Bridge not connected".into())),
                            },
                        });
                        cx.notify();
                    });
                    window.draw(cx).clear(cx);
                })
                .unwrap_or_else(|e| panic!("{lang:?} apply popup phase {phase}: {e}"));
            }
            // Scouting with a loaded DB: the Scout in FM modal in every preset and state.
            cx.update_window(handle, |_, window, cx| {
                app.update(cx, |app, cx| {
                    if app.state.squad.is_empty() {
                        load_sample_squad(app, cx);
                    }
                    let db = sample_scout_db();
                    let date = db.date.clone();
                    app.state.scout_db = Some(db);
                    app.section = NavSection::Scouting;
                    app.scout_ui.db_changed(date.as_deref());
                });
                window.draw(cx).clear(cx);
                // Release clause: filter on (my club known) and the profile of a player with one.
                app.update(cx, |app, _| {
                    app.state.my_club = "Club A".into();
                    app.scout_ui.filter.exclude_mine = false;
                    app.scout_ui.filter.clause_within_value = true;
                    app.scout_ui.filter.age_min = Some(18);
                    app.scout_ui.filter.pa_max = Some(180);
                    app.scout_ui.filter.height_min = Some(175);
                    app.scout_ui.open_player_id = Some("db2".into());
                    app.scout_ui.invalidate_cache();
                });
                window.draw(cx).clear(cx);
                app.update(cx, |app, _| {
                    app.state.my_club.clear();
                    app.scout_ui.filter = Default::default();
                    app.scout_ui.open_player_id = None;
                    app.scout_ui.invalidate_cache();
                });
                window.draw(cx).clear(cx);
                app.update(cx, |app, cx| {
                    scout_focus::build_modal(app, window, cx).expect("modal opens with a DB");
                });
                window.draw(cx).clear(cx);
                for preset in Preset::ALL {
                    app.update(cx, |app, cx| scout_focus::apply_preset(app, preset, window, cx));
                    window.draw(cx).clear(cx);
                }
                app.update(cx, |app, _| {
                    let m = app.scout_ui.focus_modal.as_mut().expect("modal open");
                    m.fetching = false;
                    m.focuses.loading = false;
                    m.catalog = Load::Ready(vec![
                        BridgeFocusArea { id: 83_886_080, label: "Africa".into() },
                        BridgeFocusArea { id: 83_886_082, label: "Europe".into() },
                        BridgeFocusArea { id: 318_767_104, label: "Western Europe".into() },
                    ]);
                    m.regions_open = true;
                    m.areas = vec![83_886_082, 318_767_104];
                    m.nations = vec![1, 99];
                    m.oop = true;
                    m.focuses.items = vec![
                        BridgeFocusItem { id: 7, name: "TA Wonderkids".into() },
                        BridgeFocusItem { id: 8, name: String::new() },
                    ];
                    m.focuses.confirm = Some(7);
                });
                window.draw(cx).clear(cx);
                app.update(cx, |app, _| {
                    let m = app.scout_ui.focus_modal.as_mut().expect("modal open");
                    m.create.running = true;
                    m.create.steps = vec!["Age and ability".into(), "Areas".into()];
                });
                window.draw(cx).clear(cx);
                app.update(cx, |app, _| {
                    let m = app.scout_ui.focus_modal.as_mut().expect("modal open");
                    m.create.running = false;
                    m.create.err = Some("FM did not create the Recruitment Focus.".into());
                    m.focuses.err = Some("bridge offline".into());
                    m.catalog = Load::Failed("bridge offline".into());
                });
                window.draw(cx).clear(cx);
                app.update(cx, |app, _| app.scout_ui.focus_modal = None);
                // Nation picked, club-country search typed, join chances shown in the table.
                app.update(cx, |app, cx| {
                    app.state.my_club = "Club A".into();
                    app.scout_ui.filter = ta_core::types::ScoutFilter {
                        nation: Some(1),
                        exclude_mine: false,
                        sort: ta_core::types::ScoutSort::Join,
                        ..Default::default()
                    };
                    app.scout_ui.invalidate_cache();
                    let inp = app.scout_ui.inputs.as_ref().expect("scouting inputs");
                    inp.club_nation_q.update(cx, |s, cx| s.set_value("eng", window, cx));
                });
                window.draw(cx).clear(cx);
                app.update(cx, |app, _| {
                    let m = &app.scout_ui.cached_matches;
                    assert!(!m.is_empty() && m.iter().all(|m| m.join.is_some()));
                });
                // "Changes since": an older reading shows the ΔCA column (next to Join %),
                // sorted by growth; clearing it drops the column and the sort.
                app.update(cx, |app, _| {
                    let mut old = app.state.scout_db.clone().expect("scout db");
                    old.date = Some("2027-01-15".into());
                    old.players.pop();
                    for p in &mut old.players {
                        p.ca = p.ca.map(|c| c - 5);
                    }
                    let snap = ta_core::planning::ScoutSnapshot::from_db(&old).expect("dated");
                    app.scout_ui.snaps.dates = vec!["2027-01-15".into()];
                    app.scout_ui.snaps.baseline = Some(ta_core::planning::ScoutBaseline::new(snap));
                    app.scout_ui.filter = ta_core::types::ScoutFilter {
                        exclude_mine: false,
                        join_min: Some(1),
                        sort: ta_core::types::ScoutSort::Growth,
                        ..Default::default()
                    };
                    app.scout_ui.invalidate_cache();
                });
                window.draw(cx).clear(cx);
                app.update(cx, |app, _| {
                    let m = &app.scout_ui.cached_matches;
                    assert_eq!(m.iter().filter(|m| m.growth.is_none()).count(), 1);
                    assert!(m.iter().filter_map(|m| m.growth).all(|g| g.ca == Some(5)));
                    assert!(m[..m.len() - 1].iter().all(|m| m.growth.is_some()));
                });
                app.update(cx, |app, cx| crate::views::scout_snapshots::select(app, None, cx));
                window.draw(cx).clear(cx);
                app.update(cx, |app, _| {
                    assert!(app.scout_ui.snaps.baseline.is_none());
                    assert_ne!(app.scout_ui.filter.sort, ta_core::types::ScoutSort::Growth);
                    assert!(app.scout_ui.cached_matches.iter().all(|m| m.growth.is_none()));
                });
                // Signings package: pre-filled from the save, built, nothing fitting, a typo,
                // and a save without a budget.
                {
                    use crate::views::scout_signings;
                    let saved = app.read(cx).state.scout_db.clone();
                    app.update(cx, |app, cx| {
                        app.state.my_club.clear();
                        app.scout_ui.filter = Default::default();
                        let db = app.state.scout_db.as_mut().expect("scout db");
                        db.players.iter_mut().for_each(|p| p.attrs = [20; Attr::COUNT]);
                        db.club_budget = Some(ta_core::types::ClubBudget {
                            club_uid: None,
                            month: "2027-01-01".into(),
                            transfer_remaining: Some(12_500_000),
                            wage_budget: Some(400_000),
                            wage_payroll: Some(350_000),
                        });
                        app.scout_ui.invalidate_cache();
                        scout_signings::open(app, window, cx);
                    });
                    window.draw(cx).clear(cx);
                    app.update(cx, scout_signings::build);
                    window.draw(cx).clear(cx);
                    app.update(cx, |app, _| {
                        let (pkg, err) = scout_signings::outcome(app);
                        let pkg = pkg.expect("package built from the prefilled budgets");
                        assert!(err.is_none() && !pkg.signings.is_empty());
                        assert!(pkg.total_cost() <= 12_500_000 && pkg.total_wage() <= 50_000);
                    });
                    let set = |app: &Entity<ArchitectApp>, text: &'static str, window: &mut Window, cx: &mut App| {
                        app.update(cx, |app, cx| {
                            let m = app.scout_ui.signings.as_ref().expect("modal");
                            m.transfer.update(cx, |s, cx| s.set_value(text, window, cx));
                            scout_signings::build(app, cx);
                        });
                    };
                    set(&app, "0", window, cx);
                    window.draw(cx).clear(cx);
                    app.update(cx, |app, _| {
                        let pkg = scout_signings::outcome(app).0.expect("built");
                        assert!(pkg.signings.is_empty(), "players cost money, the budget is 0");
                    });
                    set(&app, "lots", window, cx);
                    window.draw(cx).clear(cx);
                    app.update(cx, |app, _| {
                        let (pkg, err) = scout_signings::outcome(app);
                        assert!(pkg.is_none() && err.is_some());
                    });
                    app.update(cx, |app, cx| {
                        app.scout_ui.club_changed();
                        app.state.scout_db.as_mut().expect("scout db").club_budget = None;
                        scout_signings::open(app, window, cx);
                    });
                    window.draw(cx).clear(cx);
                    app.update(cx, |app, _| {
                        app.scout_ui.club_changed();
                        app.state.scout_db = saved;
                        app.scout_ui.invalidate_cache();
                    });
                    window.draw(cx).clear(cx);
                }
                // Numeric filter dropdown open: an out-of-range own value is refused with a
                // message, a valid one applies and closes the dropdown.
                use crate::views::scout_filters::{apply_custom, NumField};
                use gpui_kit::{App, Entity, Window};
                let type_own = |app: &Entity<ArchitectApp>, text: &'static str, window: &mut Window, cx: &mut App| {
                    app.update(cx, |app, cx| {
                        app.scout_ui.num_open = Some(NumField::AgeMax);
                        let inp = app.scout_ui.inputs.as_ref().expect("scouting inputs");
                        inp.custom_q.update(cx, |s, cx| s.set_value(text, window, cx));
                        apply_custom(app, cx);
                    });
                };
                type_own(&app, "200", window, cx);
                window.draw(cx).clear(cx);
                app.update(cx, |app, _| {
                    assert!(app.scout_ui.num_err.is_some());
                    assert_eq!(app.scout_ui.filter.age_max, None);
                });
                type_own(&app, "24", window, cx);
                app.update(cx, |app, _| {
                    assert_eq!(app.scout_ui.filter.age_max, Some(24));
                    assert_eq!(app.scout_ui.num_open, None);
                });
                window.draw(cx).clear(cx);
                // Player profile overlay (header with the copy-name button).
                app.update(cx, |app, _| {
                    if let Some(db) = app.state.scout_db.as_mut() {
                        db.players[2].value = Some(500_000);
                    }
                    app.scout_ui.open_player_id = Some("db1".into());
                });
                window.draw(cx).clear(cx);
                // The profile's similar players: both other strikers, the cheaper one flagged.
                app.update(cx, |app, _| {
                    let (key, rows) = app.scout_ui.similar.as_ref().expect("similar cached");
                    assert_eq!(key, "db1");
                    assert_eq!(rows.len(), 2);
                    assert_eq!(rows.iter().filter(|s| s.cheaper).count(), 1);
                    app.scout_ui.open_player_id = Some("db2".into());
                });
                window.draw(cx).clear(cx);
                app.update(cx, |app, _| {
                    assert_eq!(app.scout_ui.similar.as_ref().map(|(k, _)| k.as_str()), Some("db2"));
                });
            })
            .unwrap_or_else(|e| panic!("{lang:?} scout focus modal: {e}"));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Visual review: renders every screen with the real Metal renderer into
    /// `target/screens/<w>x<h>-<lang>-<screen>.png` (dark theme, sample squad).
    /// Run with `cargo test -p ta-app screenshots -- --ignored`.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn screenshots() {
        use gpui_kit::{px, size, HeadlessAppContext};
        let text = std::sync::Arc::new(gpui_apple::AppleTextSystem::new());
        let mut cx = HeadlessAppContext::with_platform(
            text,
            std::sync::Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screens");
        std::fs::create_dir_all(&out).unwrap();
        let dir = std::env::temp_dir().join(format!("ta-app-shots-{}", std::process::id()));
        let only = std::env::var("TA_SHOTS").ok();
        for (w, h) in [(1000.0, 680.0), (1000.0, 2400.0), (1440.0, 2400.0)] {
            for lang in [Lang::En, Lang::Pt] {
                let mut state = AppState::load_from(StateStore::new(dir.join("state.json")));
                state.lang = lang;
                state.dark_mode = true;
                cx.update(|cx| state.apply_theme(None, cx));
                let mut app = None;
                let win = cx
                    .open_window(size(px(w), px(h)), |window, cx| {
                        let v = cx.new(|cx| ArchitectApp::with_state(state, window, cx));
                        app = Some(v.clone());
                        cx.new(|cx| gpui_kit::base::Root::new(v, window, cx))
                    })
                    .unwrap();
                let app = app.unwrap();
                for (name, section, team_tab, tactic_tab) in screen_list() {
                    if only.as_deref().is_some_and(|o| !name.contains(o)) {
                        continue;
                    }
                    cx.update_window(win.into(), |_, window, cx| {
                        app.update(cx, |app, cx| {
                            if app.state.squad.is_empty() {
                                load_sample_squad(app, cx);
                                start_tactic(app, blank_tactic(lang), cx);
                            }
                            app.state.toast = None;
                            app.section = section;
                            if let Some(t) = team_tab {
                                app.team_tab = t;
                            }
                            if let Some(t) = tactic_tab {
                                app.tactic_tab = t;
                            }
                            app.team_ui.squad_mode = if name == "team-Squad-personality" {
                                crate::views::team::SquadTableMode::Personality
                            } else {
                                crate::views::team::SquadTableMode::Roles
                            };
                            app.team_ui.selected_player_id = (name == "team-Squad-profile")
                                .then(|| app.state.squad.first().map(|p| p.id.clone()))
                                .flatten();
                            app.gen_ui.result = (name == "team-Generator-result")
                                .then(|| {
                                    ta_core::planning::generate_tactic(
                                        &app.state.squad,
                                        &app.gen_ui.config,
                                        app.state.lang,
                                        |_| {},
                                    )
                                })
                                .flatten();
                        });
                        window.refresh();
                        window.draw(cx).clear(cx);
                    })
                    .unwrap();
                    cx.run_until_parked();
                    cx.update_window(win.into(), |_, window, cx| {
                        window.refresh();
                        window.draw(cx).clear(cx);
                    })
                    .unwrap();
                    let img = cx.capture_screenshot(win.into()).unwrap();
                    img.save(out.join(format!("{w}x{h}-{lang:?}-{name}.png"))).unwrap();
                }
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(target_os = "macos")]
    fn screen_list() -> Vec<(String, NavSection, Option<TeamTab>, Option<TacticTab>)> {
        let mut v = vec![("home".to_string(), NavSection::Home, None, None)];
        v.extend(TeamTab::ALL.iter().map(|t| (format!("team-{t:?}"), NavSection::Team, Some(*t), None)));
        v.push(("team-Generator-result".into(), NavSection::Team, Some(TeamTab::Generator), None));
        v.push(("team-Squad-personality".into(), NavSection::Team, Some(TeamTab::Squad), None));
        v.push(("team-Squad-profile".into(), NavSection::Team, Some(TeamTab::Squad), None));
        v.push(("scouting".into(), NavSection::Scouting, None, None));
        v.extend(TacticTab::ALL.iter().map(|t| (format!("tactic-{t:?}"), NavSection::Tactic, None, Some(*t))));
        v.push(("training".into(), NavSection::Training, None, None));
        v.push(("settings".into(), NavSection::Settings, None, None));
        v
    }

    #[test]
    fn navigation_tabs_roundtrip_and_localize() {
        for (i, tab) in TeamTab::ALL.iter().enumerate() {
            assert_eq!(tab.index(), i);
            assert_eq!(TeamTab::from_index(i), *tab);
            assert!(!tab.label(Lang::Pt).is_empty());
            assert!(!tab.label(Lang::En).is_empty());
        }
        for (i, tab) in TacticTab::ALL.iter().enumerate() {
            assert_eq!(tab.index(), i);
            assert_eq!(TacticTab::from_index(i), *tab);
            assert!(!tab.label(Lang::Pt).is_empty());
            assert!(!tab.label(Lang::En).is_empty());
        }
        assert_eq!(NavSection::ALL.len(), 6);
        assert_ne!(
            NavSection::Scouting.label(Lang::Pt),
            NavSection::Scouting.label(Lang::En)
        );
    }
}
