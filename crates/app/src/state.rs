//! Central persisted & runtime application state for FM27 Tactical Architect.

use gpui_kit::component::{Theme, ThemeMode, ThemeSet};
use std::rc::Rc;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;
use ta_backend::{
    bridge_call, import_legacy_file, latest_save, plugin_status, BridgeClientError, LegacyBackup,
    PluginStatus, SaveInfo, StateStore, StorageError,
};
use ta_core::data::t;
use ta_core::engine::{new_tactic, FitMode};
use ta_core::planning::training::{
    builtin_app_schedule_templates, fm_schedule_to_template, TrainingFeedback,
};
use ta_core::types::{
    AppBackup, AutoSavePrefs, BridgeError, BridgeFmSchedule, BridgeSeasonScan, BridgeStatus,
    BridgeTransport, Lang, LeagueContext, MatchPlan, OptimizedTrainingPlan, PersistedState, Player,
    ScoutDb, SellOnWatch, SeasonScheduleRules, ShortlistEntry, SquadPack, Tactic,
    TrainingScheduleTemplate,
};

/// `FmbClient` transport over the backend's TCP bridge (`127.0.0.1:27029`).
pub struct BackendBridgeTransport {
    lang: Lang,
}

impl BackendBridgeTransport {
    pub fn new(lang: Lang) -> Self {
        Self { lang }
    }

    pub fn client(lang: Lang) -> ta_core::live::FmbClient<Self> {
        ta_core::live::FmbClient::new(Self::new(lang), lang)
    }
}

pub fn format_bridge_client_error(err: BridgeClientError, lang: Lang) -> String {
    match err {
        BridgeClientError::InvalidCommand => lang.pick("Comando inválido", "Invalid bridge command").to_string(),
        BridgeClientError::NotResponding => lang
            .pick(
                "O Bridge não responde (FM27 aberto com o plugin instalado?)",
                "Bridge is not responding (is FM27 open with the plugin installed?)",
            )
            .to_string(),
        BridgeClientError::Timeout => lang
            .pick("O Bridge não respondeu a tempo (timeout)", "Bridge did not reply: timeout")
            .to_string(),
        BridgeClientError::Closed => lang
            .pick("O Bridge fechou a ligação", "Bridge did not reply: connection closed")
            .to_string(),
        BridgeClientError::ReplyTooLarge => lang
            .pick("Resposta do Bridge demasiado grande", "Bridge did not reply: reply too large")
            .to_string(),
        BridgeClientError::Io(msg) => match lang {
            Lang::Pt => format!("O Bridge não respondeu: {msg}"),
            Lang::En => format!("Bridge did not reply: {msg}"),
        },
        BridgeClientError::LockPoisoned(msg) => match lang {
            Lang::Pt => format!("Erro interno no Bridge: {msg}"),
            Lang::En => format!("Bridge client lock poisoned: {msg}"),
        },
    }
}

pub fn format_storage_error(err: StorageError, lang: Lang) -> String {
    match err {
        StorageError::Io(e) => e.to_string(),
        StorageError::InvalidJson(e) => match lang {
            Lang::Pt => format!("JSON inválido: {e}"),
            Lang::En => format!("Invalid JSON: {e}"),
        },
        StorageError::ExpectedObject => lang
            .pick(
                "Ficheiro de cópia deve ser um objeto JSON",
                "Backup file must be a JSON object",
            )
            .to_string(),
        StorageError::UnsupportedFormat(fmt) => match lang {
            Lang::Pt => format!("Formato de cópia não suportado: {fmt}"),
            Lang::En => format!("Unsupported backup format: {fmt}"),
        },
        StorageError::UnrecognizedBackup => lang
            .pick(
                "JSON não reconhecido como cópia FM27 Tactical Architect / fm27tb.v1",
                "Unrecognized FM27 Tactical Architect / fm27tb.v1 backup JSON",
            )
            .to_string(),
    }
}

impl BridgeTransport for BackendBridgeTransport {
    fn call(&mut self, cmd: &str, timeout_ms: u64) -> Result<String, BridgeError> {
        bridge_call(cmd, Some(timeout_ms))
            .map_err(|e| BridgeError::Transport(format_bridge_client_error(e, self.lang)))
    }
}

// Global keyboard actions bound at app startup.
gpui_kit::actions!(ta_app, [ToggleCompactNav, ReadSaveNow]);

/// Active top-bar section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NavSection {
    Home,
    Team,
    Scouting,
    Tactic,
    Training,
    Settings,
}

impl NavSection {
    pub const ALL: [NavSection; 6] = [
        NavSection::Home,
        NavSection::Team,
        NavSection::Scouting,
        NavSection::Tactic,
        NavSection::Training,
        NavSection::Settings,
    ];

    /// Sections in the red top bar; Settings sits behind the gear on the right.
    pub const MAIN: [NavSection; 5] = [
        NavSection::Home,
        NavSection::Team,
        NavSection::Scouting,
        NavSection::Tactic,
        NavSection::Training,
    ];

    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            NavSection::Home => lang.pick("Início", "Home"),
            NavSection::Team => lang.pick("A minha equipa", "My Team"),
            NavSection::Scouting => lang.pick("Prospeção", "Scouting"),
            NavSection::Tactic => lang.pick("Tática", "Tactic"),
            NavSection::Training => lang.pick("Treino", "Training"),
            NavSection::Settings => lang.pick("Definições", "Settings"),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            NavSection::Home => "⌂",
            NavSection::Team => "☰",
            NavSection::Scouting => "⌕",
            NavSection::Tactic => "◎",
            NavSection::Training => "◷",
            NavSection::Settings => "⚙",
        }
    }
}

/// Sub-tabs under My Team.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TeamTab {
    Squad,
    BestXi,
    Generator,
    Opponent,
    Sell,
}

impl TeamTab {
    pub const ALL: [TeamTab; 5] = [
        TeamTab::Squad,
        TeamTab::BestXi,
        TeamTab::Generator,
        TeamTab::Opponent,
        TeamTab::Sell,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&t| t == self).unwrap_or(0)
    }

    pub fn from_index(ix: usize) -> Self {
        Self::ALL.get(ix).copied().unwrap_or(TeamTab::Squad)
    }

    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            TeamTab::Squad => lang.pick("Plantel", "Squad"),
            TeamTab::BestXi => lang.pick("Melhor XI", "Best XI"),
            TeamTab::Generator => lang.pick("Gerador", "Generator"),
            TeamTab::Opponent => lang.pick("Adversário", "Opponent"),
            TeamTab::Sell => lang.pick("Vender", "Sell"),
        }
    }
}

/// Sub-tabs under Tactic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TacticTab {
    Analyse,
    AnimatedPitch,
    GameStates,
    SetPieces,
    Fm27Sheet,
    Import,
}

impl TacticTab {
    pub const ALL: [TacticTab; 6] = [
        TacticTab::Analyse,
        TacticTab::AnimatedPitch,
        TacticTab::GameStates,
        TacticTab::SetPieces,
        TacticTab::Fm27Sheet,
        TacticTab::Import,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&t| t == self).unwrap_or(0)
    }

    pub fn from_index(ix: usize) -> Self {
        Self::ALL.get(ix).copied().unwrap_or(TacticTab::Analyse)
    }

    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            TacticTab::Analyse => lang.pick("Analisar", "Analyse"),
            TacticTab::AnimatedPitch => lang.pick("Campo Animado", "Animated Pitch"),
            TacticTab::GameStates => lang.pick("Situações de Jogo", "Game States"),
            TacticTab::SetPieces => lang.pick("Bolas Paradas", "Set Pieces"),
            TacticTab::Fm27Sheet => lang.pick("Ficha FM27", "FM27 Sheet"),
            TacticTab::Import => lang.pick("Importar", "Import"),
        }
    }
}

/// Active background operation shown in the non-obscuring top bar & activity card.
#[derive(Debug, Clone)]
pub struct BusyState {
    pub label: String,
    pub started_at: Instant,
    pub pct: Option<f32>,
}

impl BusyState {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            started_at: Instant::now(),
            pct: None,
        }
    }

    pub fn with_pct(mut self, pct: f32) -> Self {
        self.pct = Some(pct.clamp(0.0, 1.0));
        self
    }

    pub fn elapsed_secs(&self) -> f32 {
        self.started_at.elapsed().as_secs_f32()
    }
}

/// Visual tone for transient toast messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warn,
    Error,
}

/// Optional clickable action shown inside a toast notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToastAction {
    Navigate {
        label: String,
        section: NavSection,
        team_tab: Option<TeamTab>,
        tactic_tab: Option<TacticTab>,
    },
    OpenSetPieceApply {
        label: String,
    },
}

impl ToastAction {
    pub fn navigate(
        label: impl Into<String>,
        section: NavSection,
        team_tab: Option<TeamTab>,
        tactic_tab: Option<TacticTab>,
    ) -> Self {
        Self::Navigate {
            label: label.into(),
            section,
            team_tab,
            tactic_tab,
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Self::Navigate { label, .. } | Self::OpenSetPieceApply { label } => label.as_str(),
        }
    }
}

/// Transient notification toast.
#[derive(Debug, Clone)]
pub struct ToastState {
    pub message: String,
    pub kind: ToastKind,
    pub created_at: Instant,
    pub action: Option<ToastAction>,
}

impl ToastState {
    pub fn new(message: impl Into<String>, kind: ToastKind) -> Self {
        Self {
            message: message.into(),
            kind,
            created_at: Instant::now(),
            action: None,
        }
    }

    pub fn with_action(mut self, action: ToastAction) -> Self {
        self.action = Some(action);
        self
    }
}

/// On-disk persistence envelope combining legacy-compatible `PersistedState` with desktop UI prefs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoredAppData {
    pub persisted: PersistedState,
    pub dark_mode: bool,
    /// Top-bar menu shows icons only (Ctrl/Cmd+B), like the browser build's `navMini`.
    pub nav_compact: bool,
    pub collapsed_panels: Vec<String>,
    pub shortlist_uids: Vec<i64>,
    /// Role-fit scoring mode (`pure` by default, also for state files written before this setting).
    pub fit_mode: FitMode,
    /// The Set Pieces "set it up in FM27" popup was closed once (it no longer opens by itself).
    pub setpiece_guide_seen: bool,
    #[serde(default)]
    pub imported_schedules: Vec<TrainingScheduleTemplate>,
    #[serde(default)]
    pub season_schedule_rules: SeasonScheduleRules,
    /// What players rejected in their individual training.
    pub training_feedback: TrainingFeedback,
}

/// A blank board for users who build a tactic by hand: 4-3-3 DM Wide → 4-1-4-1 DM Wide,
/// Balanced, default roles per slot, no instructions.
pub fn blank_tactic(lang: Lang) -> Tactic {
    new_tactic("4-3-3 DM Wide", "4-1-4-1 DM Wide", lang)
}

/// Central mutable state owned by the root GPUI view.
pub struct AppState {
    store: StateStore,

    // Preferences & UI layout
    pub lang: Lang,
    pub dark_mode: bool,
    pub nav_compact: bool,
    pub collapsed_panels: HashSet<String>,
    /// Role-fit scoring: pure attribute average or FM27 match-engine weighting.
    pub fit_mode: FitMode,
    pub setpiece_guide_seen: bool,

    // Domain data
    /// Has no slots until the user generates, picks or opens one (see `has_tactic`).
    pub tactic: Tactic,
    pub saved_tactics: Vec<Tactic>,
    /// The first team's tactics in the save read last (runtime only).
    pub save_tactics: Vec<Tactic>,
    /// The tactic the app opened from the save by itself, as it opened it (runtime only). While
    /// `tactic` equals it, the user has not touched it and the next save read may replace it.
    pub auto_tactic: Option<Tactic>,
    pub squad: Vec<Player>,
    pub squad_source: String,
    pub opponent: Vec<Player>,
    pub opponent_source: String,
    /// Stable, language-independent key for `opponent` (used to scope `match_plan`).
    pub opponent_key: String,
    /// Next-match changes made on the Opponent screen; only valid for `opponent_key`.
    pub match_plan: MatchPlan,
    /// Sell-on clauses of players sold, remembered from the bids in the saves.
    pub sell_ons: Vec<SellOnWatch>,
    pub my_club: String,
    /// FM27 sheet in PT: `false` keeps the in-game (English) names, `true` translates them.
    pub sheet_names_pt: bool,

    // Scouting DB & shortlist
    pub scout_db: Option<ScoutDb>,
    /// Derived domestic league benchmarks & relative squad strength (runtime only).
    pub league_ctx: Option<LeagueContext>,
    pub shortlist: HashSet<i64>,
    pub shortlist_entries: Vec<ShortlistEntry>,

    // Save / Bridge / OS integration state
    pub auto_save_poll: bool,
    pub custom_save_dir: String,
    pub custom_fm_dir: String,
    pub last_save_read: Option<String>,
    pub last_save_mtime: u64,
    pub last_save_info: Option<SaveInfo>,
    pub last_save_err: Option<String>,
    pub plugin_info: PluginStatus,
    pub bridge_status: BridgeStatus,
    /// Session-only cache mapping `fmsave` `unique_id` -> FM runtime `person_id`.
    pub bridge_person_ids: HashMap<String, i64>,

    // Training schedule library & season planner (persisted + live session)
    pub imported_schedules: Vec<TrainingScheduleTemplate>,
    pub season_schedule_rules: SeasonScheduleRules,
    pub training_feedback: TrainingFeedback,
    pub training_fm_schedules: Vec<BridgeFmSchedule>,
    pub training_season_scan: Option<BridgeSeasonScan>,
    pub training_season_status: Option<String>,
    pub training_season_busy: bool,

    // Activity & transient feedback
    pub busy: Option<BusyState>,
    pub toast: Option<ToastState>,
    pub last_dropped_files: Vec<PathBuf>,
}

impl AppState {
    /// Loads state from the default OS `StateStore`, falling back to clean defaults.
    pub fn load_default() -> Self {
        Self::load_from(StateStore::default_store())
    }

    /// Loads preferences & saved tactics from a specific `StateStore` while starting every
    /// app launch on a clean session state (no squad, tactic, opponent, club or shortlist).
    /// Full session data can still be restored explicitly via `import_backup_path`.
    pub fn load_from(store: StateStore) -> Self {
        let mut state = Self::fresh(store);
        if let Ok(Some(stored)) = state.store.load::<StoredAppData>() {
            state.apply_stored_prefs(stored);
        }
        // Quick local filesystem probe for initial status display (never mutates saves).
        let custom_save = non_empty(&state.custom_save_dir).map(str::to_string);
        let custom_fm = non_empty(&state.custom_fm_dir).map(str::to_string);
        state.last_save_info = latest_save(custom_save.as_deref());
        state.plugin_info = plugin_status(custom_fm.as_deref());
        state
    }

    fn fresh(store: StateStore) -> Self {
        Self {
            store,
            lang: Lang::En,
            dark_mode: true,
            nav_compact: false,
            collapsed_panels: HashSet::new(),
            fit_mode: FitMode::default(),
            setpiece_guide_seen: false,
            tactic: Tactic::default(),
            saved_tactics: Vec::new(),
            save_tactics: Vec::new(),
            auto_tactic: None,
            squad: Vec::new(),
            squad_source: String::new(),
            opponent: Vec::new(),
            opponent_source: String::new(),
            opponent_key: String::new(),
            match_plan: MatchPlan::default(),
            sell_ons: Vec::new(),
            my_club: String::new(),
            sheet_names_pt: false,
            scout_db: None,
            league_ctx: None,
            shortlist: HashSet::new(),
            shortlist_entries: Vec::new(),
            auto_save_poll: false,
            custom_save_dir: String::new(),
            custom_fm_dir: String::new(),
            last_save_read: None,
            last_save_mtime: 0,
            last_save_info: None,
            last_save_err: None,
            plugin_info: PluginStatus {
                fm_dir: None,
                bepinex: false,
                installed: false,
                up_to_date: false,
                version: ta_backend::PLUGIN_VERSION.to_string(),
            },
            bridge_status: BridgeStatus::default(),
            bridge_person_ids: HashMap::new(),
            imported_schedules: Vec::new(),
            season_schedule_rules: SeasonScheduleRules::default(),
            training_feedback: TrainingFeedback::default(),
            training_fm_schedules: Vec::new(),
            training_season_scan: None,
            training_season_status: None,
            training_season_busy: false,
            busy: None,
            toast: None,
            last_dropped_files: Vec::new(),
        }
    }

    pub fn is_auto_tactic(&self) -> bool {
        self.auto_tactic.as_ref() == Some(&self.tactic)
    }

    pub fn has_tactic(&self) -> bool {
        !self.tactic.slots.is_empty()
    }

    /// Restores user preferences, paths, and saved tactic library on app launch while leaving
    /// save-specific session state (squad, active tactic, opponent, club, shortlist) clean.
    fn apply_stored_prefs(&mut self, stored: StoredAppData) {
        let p = stored.persisted;
        self.lang = p.lang;
        self.dark_mode = if p.theme == "light" {
            false
        } else if p.theme == "dark" {
            true
        } else {
            stored.dark_mode
        };
        self.nav_compact = stored.nav_compact;
        self.collapsed_panels = stored.collapsed_panels.into_iter().collect();
        self.fit_mode = stored.fit_mode;
        self.setpiece_guide_seen = stored.setpiece_guide_seen;
        self.imported_schedules = stored.imported_schedules;
        self.season_schedule_rules = stored.season_schedule_rules;
        self.training_feedback = stored.training_feedback;
        self.saved_tactics = p.saved;
        self.sheet_names_pt = p.sheet_names.as_deref() == Some("pt");
        self.auto_save_poll = p.auto.save;
        self.custom_save_dir = p.auto.save_dir;
        self.custom_fm_dir = p.fm_dir.unwrap_or_default();
    }

    fn apply_stored(&mut self, stored: StoredAppData) {
        let p = stored.persisted;
        self.lang = p.lang;
        self.dark_mode = if p.theme == "light" {
            false
        } else if p.theme == "dark" {
            true
        } else {
            stored.dark_mode
        };
        self.nav_compact = stored.nav_compact;
        self.collapsed_panels = stored.collapsed_panels.into_iter().collect();
        self.fit_mode = stored.fit_mode;
        self.setpiece_guide_seen = stored.setpiece_guide_seen;
        self.imported_schedules = stored.imported_schedules;
        self.season_schedule_rules = stored.season_schedule_rules;
        self.training_feedback = stored.training_feedback;

        self.tactic = p.tactic;
        self.saved_tactics = p.saved;
        self.squad = p.squad.players;
        self.squad_source = p.squad.source;
        self.opponent = p.opp.players;
        self.opponent_source = p.opp.source;
        self.opponent_key = opponent_fingerprint(&self.opponent, &self.opponent_source);
        self.match_plan = if p.match_plan.opponent == self.opponent_key {
            p.match_plan
        } else {
            MatchPlan::default()
        };
        self.my_club = p.my_club.unwrap_or_default();
        self.sell_ons = p.sell_ons;
        self.sheet_names_pt = p.sheet_names.as_deref() == Some("pt");
        self.shortlist_entries = p.shortlist;
        self.shortlist = stored.shortlist_uids.into_iter().collect();
        self.shortlist
            .extend(self.shortlist_entries.iter().filter_map(ShortlistEntry::fm_uid));

        self.auto_save_poll = p.auto.save;
        self.custom_save_dir = p.auto.save_dir;
        self.last_save_mtime = p.auto.save_mtime;
        self.last_save_read = non_empty(&p.auto.save_last).map(str::to_string);
        self.last_save_err = non_empty(&p.auto.save_err).map(str::to_string);
        self.custom_fm_dir = p.fm_dir.unwrap_or_default();
    }

    pub fn to_stored(&self) -> StoredAppData {
        let persisted = PersistedState {
            tactic: self.tactic.clone(),
            squad: SquadPack {
                players: self.squad.clone(),
                source: self.squad_source.clone(),
                ..SquadPack::default()
            },
            opp: SquadPack {
                players: self.opponent.clone(),
                source: self.opponent_source.clone(),
                ..SquadPack::default()
            },
            my_club: non_empty(&self.my_club).map(str::to_string),
            saved: self.saved_tactics.clone(),
            theme: if self.dark_mode {
                "dark".to_string()
            } else {
                "light".to_string()
            },
            auto: AutoSavePrefs {
                save: self.auto_save_poll,
                save_dir: self.custom_save_dir.clone(),
                save_mtime: self.last_save_mtime,
                save_err: self.last_save_err.clone().unwrap_or_default(),
                save_last: self.last_save_read.clone().unwrap_or_default(),
            },
            lang: self.lang,
            sheet_names: Some(if self.sheet_names_pt { "pt" } else { "en" }.to_string()),
            fm_dir: non_empty(&self.custom_fm_dir).map(str::to_string),
            plan_k: None,
            shortlist: self.shortlist_entries.clone(),
            sq_mode: None,
            match_plan: self.match_plan.clone(),
            sell_ons: self.sell_ons.clone(),
        };

        let mut collapsed_panels: Vec<String> = self.collapsed_panels.iter().cloned().collect();
        collapsed_panels.sort();
        let mut shortlist_uids: Vec<i64> = self.shortlist.iter().copied().collect();
        shortlist_uids.sort();

        StoredAppData {
            persisted,
            dark_mode: self.dark_mode,
            nav_compact: self.nav_compact,
            collapsed_panels,
            shortlist_uids,
            fit_mode: self.fit_mode,
            setpiece_guide_seen: self.setpiece_guide_seen,
            imported_schedules: self.imported_schedules.clone(),
            season_schedule_rules: self.season_schedule_rules.clone(),
            training_feedback: self.training_feedback.clone(),
        }
    }

    /// Switches the role-fit scoring mode globally and persists it.
    pub fn set_fit_mode(&mut self, mode: FitMode) {
        self.fit_mode = mode;
        self.persist();
    }

    /// Persists the current state to disk. Logs failures into toast rather than panicking.
    pub fn persist(&mut self) {
        if let Err(err) = self.store.save(&self.to_stored()) {
            self.set_toast(
                format!(
                    "{}: {}",
                    self.lang
                        .pick("Erro ao guardar definições", "Failed to save state"),
                    err
                ),
                ToastKind::Error,
            );
        }
    }

    /// Replaces the opponent using a content-derived identity key. Returns whether an active
    /// plan ended (the animated pitch then needs a resync).
    pub fn set_opponent(&mut self, players: Vec<Player>, source: String) -> bool {
        self.set_opponent_with_key(players, source, None)
    }

    /// Replaces the opponent with an explicit language-independent `key` (e.g. FM team + fixture)
    /// or falls back to a player/club fingerprint. A next-match plan made against another opponent
    /// ends. Returns whether an active plan ended.
    pub fn set_opponent_with_key(
        &mut self,
        players: Vec<Player>,
        source: String,
        key: Option<String>,
    ) -> bool {
        let new_key = if players.is_empty() {
            String::new()
        } else {
            key.filter(|k| !k.trim().is_empty())
                .unwrap_or_else(|| opponent_fingerprint(&players, &source))
        };
        let changed = new_key != self.opponent_key;
        let ended = changed && self.active_plan().is_some();
        if changed {
            self.match_plan = MatchPlan::default();
        }
        self.opponent = players;
        self.opponent_source = source;
        self.opponent_key = new_key;
        ended
    }

    /// The next-match plan of the loaded opponent, if it changes anything.
    pub fn active_plan(&self) -> Option<&MatchPlan> {
        Some(&self.match_plan).filter(|p| p.is_active_for(&self.opponent_key))
    }

    /// The plan to edit for the loaded opponent (a fresh one if the stored plan is stale).
    pub fn plan_mut(&mut self) -> &mut MatchPlan {
        if self.match_plan.opponent != self.opponent_key {
            self.match_plan = MatchPlan {
                opponent: self.opponent_key.clone(),
                ..MatchPlan::default()
            };
        }
        &mut self.match_plan
    }

    /// The tactic for the next match: the base tactic with the active plan on top.
    pub fn match_tactic(&self) -> Cow<'_, Tactic> {
        match self.active_plan() {
            Some(plan) => Cow::Owned(plan.tactic(&self.tactic)),
            None => Cow::Borrowed(&self.tactic),
        }
    }

    pub fn is_panel_collapsed(&self, id: &str) -> bool {
        self.collapsed_panels.contains(id)
    }

    pub fn toggle_panel(&mut self, id: &str) {
        if !self.collapsed_panels.remove(id) {
            self.collapsed_panels.insert(id.to_string());
        }
        self.persist();
    }

    pub fn set_busy(&mut self, label: impl Into<String>, pct: Option<f32>) {
        let mut b = BusyState::new(label);
        if let Some(p) = pct {
            b = b.with_pct(p);
        }
        self.busy = Some(b);
    }

    pub fn clear_busy(&mut self) {
        self.busy = None;
    }

    /// Shows a toast. Backend errors are Portuguese-only, so they are translated in EN mode.
    pub fn set_toast(&mut self, message: impl Into<String>, kind: ToastKind) {
        let message = message.into();
        let message = match self.lang {
            Lang::En => t(Lang::En, &message),
            Lang::Pt => message,
        };
        self.toast = Some(ToastState::new(message, kind));
    }

    /// Shows an interactive toast carrying an action button.
    pub fn set_toast_action(
        &mut self,
        message: impl Into<String>,
        kind: ToastKind,
        action: ToastAction,
    ) {
        let message = message.into();
        let message = match self.lang {
            Lang::En => t(Lang::En, &message),
            Lang::Pt => message,
        };
        self.toast = Some(ToastState::new(message, kind).with_action(action));
    }

    pub fn clear_toast(&mut self) {
        self.toast = None;
    }

    /// Applies the "Dark Paper" / "Paper" skin of the browser build (`src/styles.css`).
    pub fn apply_theme(&self, window: Option<&mut Window>, cx: &mut App) {
        let mode = if self.dark_mode {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        if !cx.has_global::<Theme>() {
            Theme::change(mode, None, cx);
        }
        let set: ThemeSet = serde_json::from_str(include_str!("../assets/themes/fm27.json"))
            .expect("bundled FM27 theme is valid");
        let theme = Theme::global_mut(cx);
        for config in set.themes {
            if config.mode.is_dark() {
                theme.dark_theme = Rc::new(config);
            } else {
                theme.light_theme = Rc::new(config);
            }
        }
        Theme::change(mode, window, cx);
    }

    /// Builds a legacy-compatible `fm27tb-all` JSON backup envelope.
    pub fn export_backup_json(&self) -> Result<String, String> {
        let backup = AppBackup::All {
            v: 1,
            tactic: Some(self.tactic.clone()),
            squad: Some(SquadPack {
                players: self.squad.clone(),
                source: self.squad_source.clone(),
                ..SquadPack::default()
            }),
            opp: Some(SquadPack {
                players: self.opponent.clone(),
                source: self.opponent_source.clone(),
                ..SquadPack::default()
            }),
            saved: Some(self.saved_tactics.clone()),
            my_club: non_empty(&self.my_club).map(str::to_string),
            match_plan: self.active_plan().cloned(),
        };
        serde_json::to_string_pretty(&backup).map_err(|e| e.to_string())
    }

    /// Imports either our `StoredAppData`, an `AppBackup` (`fm27tb-all` / `fm27tb-tactic`),
    /// or a raw `fm27tb.v1` JSON snapshot from disk.
    pub fn import_backup_path(&mut self, path: &std::path::Path) -> Result<String, String> {
        let legacy = import_legacy_file(path).map_err(|e| format_storage_error(e, self.lang))?;
        match legacy {
            LegacyBackup::SingleTactic(val) => {
                let tac: Tactic = serde_json::from_value(val).map_err(|e| match self.lang {
                    Lang::Pt => format!("Tática inválida: {e}"),
                    Lang::En => format!("Invalid tactic: {e}"),
                })?;
                let name = tac.name.clone();
                if !tac.slots.is_empty() {
                    self.tactic = tac;
                }
                self.persist();
                Ok(format!(
                    "{}: {}",
                    self.lang.pick("Tática importada", "Tactic imported"),
                    name
                ))
            }
            LegacyBackup::FullState(val) => {
                // Support both `AppBackup::All` and raw `PersistedState` (`fm27tb.v1`).
                if let Ok(AppBackup::All {
                    tactic,
                    squad,
                    opp,
                    saved,
                    my_club,
                    match_plan,
                    ..
                }) = serde_json::from_value::<AppBackup>(val.clone())
                {
                    if let Some(t) = tactic {
                        self.tactic = t;
                    }
                    if let Some(s) = squad {
                        self.squad = s.players;
                        self.squad_source = s.source;
                    }
                    if let Some(o) = opp {
                        self.set_opponent(o.players, o.source);
                    }
                    if let Some(mut mp) = match_plan.filter(|p| !p.is_empty()) {
                        if !self.opponent_key.is_empty()
                            && (mp.opponent == self.opponent_key
                                || mp.opponent == self.opponent_source)
                        {
                            mp.opponent = self.opponent_key.clone();
                            self.match_plan = mp;
                        }
                    }
                    if let Some(sv) = saved {
                        self.saved_tactics = sv;
                    }
                    if let Some(c) = my_club {
                        self.my_club = c;
                    }
                    self.persist();
                    return Ok(self
                        .lang
                        .pick("Cópia completa restaurada.", "Full backup restored.")
                        .to_string());
                }

                let persisted: PersistedState = serde_json::from_value(val)
                    .map_err(|e| format!("Estado JSON inválido: {}", e))?;
                let dark = self.dark_mode;
                let nav_compact = self.nav_compact;
                let collapsed: Vec<String> = self.collapsed_panels.iter().cloned().collect();
                let uids: Vec<i64> = self.shortlist.iter().copied().collect();
                self.apply_stored(StoredAppData {
                    persisted,
                    dark_mode: dark,
                    nav_compact,
                    collapsed_panels: collapsed,
                    shortlist_uids: uids,
                    fit_mode: self.fit_mode,
                    setpiece_guide_seen: self.setpiece_guide_seen,
                    imported_schedules: self.imported_schedules.clone(),
                    season_schedule_rules: self.season_schedule_rules.clone(),
                    training_feedback: self.training_feedback.clone(),
                });
                self.persist();
                Ok(self
                    .lang
                    .pick("Cópia fm27tb.v1 restaurada.", "Legacy fm27tb.v1 state restored.")
                    .to_string())
            }
        }
    }

    /// Wipes persisted data and resets state back to clean defaults (preserving current lang/theme).
    pub fn wipe_local_data(&mut self) {
        let lang = self.lang;
        let dark = self.dark_mode;
        let fit_mode = self.fit_mode;
        let store = self.store.clone();
        let _ = std::fs::remove_file(store.path());
        *self = Self::fresh(store);
        self.lang = lang;
        self.dark_mode = dark;
        self.fit_mode = fit_mode;
        self.persist();
        self.set_toast(
            lang.pick("Dados locais apagados.", "Local data wiped."),
            ToastKind::Info,
        );
    }

    pub fn store_path_display(&self) -> String {
        self.store.path().display().to_string()
    }

    /// Returns all selectable weekly schedule templates ordered by source:
    /// 1) Live FM27 custom schedules, 2) Live FM27 built-in schedules,
    /// 3) Imported JSON schedules, 4) Built-in App Meta presets.
    pub fn combined_schedule_templates(
        &self,
        plan: &OptimizedTrainingPlan,
    ) -> Vec<TrainingScheduleTemplate> {
        let mut out = Vec::new();
        for sched in self.training_fm_schedules.iter().filter(|s| s.is_custom) {
            out.push(fm_schedule_to_template(sched));
        }
        for sched in self.training_fm_schedules.iter().filter(|s| !s.is_custom) {
            out.push(fm_schedule_to_template(sched));
        }
        out.extend(self.imported_schedules.iter().cloned());
        out.extend(builtin_app_schedule_templates(plan));
        out
    }

    /// Merges imported JSON schedule templates into `imported_schedules`, replacing duplicate IDs.
    pub fn merge_imported_schedules(&mut self, incoming: Vec<TrainingScheduleTemplate>) -> usize {
        let count = incoming.len();
        for tpl in incoming {
            if let Some(existing) = self
                .imported_schedules
                .iter_mut()
                .find(|cur| cur.id == tpl.id)
            {
                *existing = tpl;
            } else {
                self.imported_schedules.push(tpl);
            }
        }
        count
    }
}

/// Language-independent identity key for an imported opponent squad: hashes the club name and
/// sorted player ids/names so reusing a filename for a different club resets the plan, while
/// switching EN↔PT preserves it.
fn opponent_fingerprint(players: &[Player], source: &str) -> String {
    if players.is_empty() {
        return String::new();
    }
    let mut keys: Vec<&str> = players
        .iter()
        .map(|p| {
            p.uniq
                .as_deref()
                .filter(|s| !s.is_empty())
                .or_else(|| p.uid.as_deref().filter(|s| !s.is_empty()))
                .or_else(|| p.meta.uid.as_deref().filter(|s| !s.is_empty()))
                .unwrap_or(p.name.as_str())
        })
        .collect();
    keys.sort_unstable();
    let club = players
        .iter()
        .filter_map(|p| p.club.as_deref().or(p.meta.club.as_deref()))
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or(source.trim());
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in club.to_lowercase().bytes().chain([0u8]) {
        hash = (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    for k in keys {
        for b in k.bytes().chain([0u8]) {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("opp:{hash:016x}")
}

pub fn non_empty(s: &str) -> Option<&str> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

/// Registers global keyboard shortcuts (`Cmd/Ctrl+B` collapse sidebar, `Cmd/Ctrl+Shift+L` read save).
pub fn bind_global_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-b", ToggleCompactNav, None),
        KeyBinding::new("ctrl-b", ToggleCompactNav, None),
        KeyBinding::new("cmd-shift-l", ReadSaveNow, None),
        KeyBinding::new("ctrl-shift-l", ReadSaveNow, None),
    ]);
}

#[cfg(test)]
mod tests {
    use super::AppState;
    use std::time::{SystemTime, UNIX_EPOCH};
    use ta_backend::StateStore;
    use ta_core::types::Lang;

    fn temp_store(label: &str) -> StateStore {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "ta_app_state_{}_{}_{}",
            label,
            std::process::id(),
            nanos
        ));
        StateStore::new(dir.join("state.json"))
    }

    #[test]
    fn state_persists_and_imports_legacy_backup() {
        let store = temp_store("persist");
        let mut st = AppState::load_from(store.clone());
        assert!(!st.has_tactic());

        st.tactic = super::blank_tactic(Lang::En);
        st.lang = Lang::En;
        st.dark_mode = false;
        st.my_club = "SL Benfica".into();
        st.squad_source = "save.fm".into();
        st.nav_compact = true;
        st.toggle_panel("settings-about");
        st.bridge_person_ids.insert("9001".into(), 42);
        st.persist();

        // Reloading on app launch preserves preferences but starts with a clean session state.
        let reloaded = AppState::load_from(store.clone());
        assert_eq!(reloaded.lang, Lang::En);
        assert!(!reloaded.dark_mode);
        assert!(reloaded.my_club.is_empty());
        assert!(reloaded.squad.is_empty());
        assert!(!reloaded.has_tactic());
        assert!(reloaded.squad_source.is_empty());
        assert!(reloaded.opponent.is_empty());
        assert!(reloaded.shortlist.is_empty());
        assert!(reloaded.nav_compact);
        assert!(reloaded.is_panel_collapsed("settings-about"));
        assert!(reloaded.bridge_person_ids.is_empty());

        // Export + import roundtrip still restores full session state explicitly.
        let json = st.export_backup_json().unwrap();
        let backup_path = store.path().with_file_name("backup.fm27tb.json");
        std::fs::write(&backup_path, json).unwrap();

        let mut st2 = AppState::load_from(temp_store("import"));
        let msg = st2.import_backup_path(&backup_path).unwrap();
        assert!(!msg.is_empty());
        assert_eq!(st2.my_club, "SL Benfica");
        assert_eq!(st2.tactic, st.tactic);

        let _ = std::fs::remove_dir_all(store.path().parent().unwrap());
    }

    #[test]
    fn training_schedules_and_rules_persist_and_order_cleanly() {
        use ta_core::planning::optimize_training;
        use ta_core::types::{
            BridgeFmSchedule, ScheduleMode, ScheduleTemplateSource, SeasonScheduleRules,
            TrainingScheduleTemplate,
        };

        let store = temp_store("training_sched");
        let mut st = AppState::load_from(store.clone());
        assert!(st.imported_schedules.is_empty());
        assert_eq!(st.season_schedule_rules, SeasonScheduleRules::default());

        let tpl = TrainingScheduleTemplate {
            id: "json:high-press".into(),
            name: "High Press".into(),
            category: "Imported".into(),
            source: ScheduleTemplateSource::ImportedJson,
            fm_schedule: None,
            grid: Some([[300; 3]; 7]),
            recommended_mode: Some(ScheduleMode::OneMatch),
        };
        assert_eq!(st.merge_imported_schedules(vec![tpl.clone()]), 1);
        let mut updated = tpl.clone();
        updated.name = "High Press v2".into();
        assert_eq!(st.merge_imported_schedules(vec![updated]), 1);
        assert_eq!(st.imported_schedules.len(), 1);
        assert_eq!(st.imported_schedules[0].name, "High Press v2");

        st.season_schedule_rules.set(ScheduleMode::OneMatch, "json:high-press".into());
        st.persist();

        let reloaded = AppState::load_from(store.clone());
        assert_eq!(reloaded.imported_schedules.len(), 1);
        assert_eq!(reloaded.imported_schedules[0].name, "High Press v2");
        assert_eq!(
            reloaded.season_schedule_rules.get(ScheduleMode::OneMatch),
            "json:high-press"
        );

        // Old StoredAppData JSON lacking the new fields still deserializes cleanly.
        let legacy: super::StoredAppData = serde_json::from_str(r#"{"darkMode":true}"#).unwrap();
        assert!(legacy.imported_schedules.is_empty());
        assert_eq!(legacy.season_schedule_rules, SeasonScheduleRules::default());

        // Ordering: FM Custom -> FM Built-in -> Imported JSON -> App Meta Presets.
        let mut st_order = reloaded;
        st_order.training_fm_schedules = vec![
            BridgeFmSchedule {
                uid: 2,
                name: "Builtin".into(),
                category: "General".into(),
                is_custom: false,
                builtin_cat_id: 0,
                match_variant: 1,
                sub_variant: 0,
                description: None,
            },
            BridgeFmSchedule {
                uid: 1,
                name: "Custom".into(),
                category: "Custom".into(),
                is_custom: true,
                builtin_cat_id: 7,
                match_variant: 1,
                sub_variant: 0,
                description: None,
            },
        ];
        let audit = ta_core::engine::audit::audit_tactic(
            &st_order.tactic,
            &st_order.squad,
            st_order.fit_mode,
            Lang::En,
        );
        let plan = optimize_training(
            &st_order.tactic,
            &st_order.squad,
            &audit,
            ScheduleMode::OneMatch,
            st_order.fit_mode,
            None,
            Lang::En,
        );
        let combined = st_order.combined_schedule_templates(&plan);
        assert_eq!(combined[0].source, ScheduleTemplateSource::FmCustom);
        assert_eq!(combined[1].source, ScheduleTemplateSource::FmBuiltin);
        assert_eq!(combined[2].source, ScheduleTemplateSource::ImportedJson);
        assert_eq!(combined[3].source, ScheduleTemplateSource::AppPreset);

        let _ = std::fs::remove_dir_all(store.path().parent().unwrap());
    }
}
