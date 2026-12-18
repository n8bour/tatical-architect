//! Scouting › "Scout in FM (Focus)": modal that creates an FM27 Recruitment Focus over the
//! in-game bridge. Presets (team needs, wonderkids, hidden gems, ready-made starters, current
//! search) fill the age / ability / position / area fields, which stay editable; creation and
//! the "My focuses" list run off-thread and report their steps and errors inside the modal.

use crate::state::{BackendBridgeTransport, ToastKind};
use crate::views::scouting::build_scout_ctx;
use crate::widgets::common::{
    head_font, modal_overlay, pal, truncate_graphemes, with_alpha, ToggleStyle, RADIUS,
};
use crate::widgets::profile::profile_heading;
use crate::ArchitectApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, StyledExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use ta_core::engine::slot_score;
use ta_core::live::fmbridge::FmbIds;
use ta_core::planning::{scout_presets, weak_spots};
use ta_core::types::{
    BridgeFocusArea, BridgeFocusItem, BridgeFocusRequest, Lang, Player, PosGroup, ScoutDb,
    Tactic,
};

/// FM's name field keeps 25 characters.
pub const NAME_MAX: usize = 25;
const AGE_MIN: u16 = 15;
const AGE_MAX: u16 = 45;

/// Cells of FM's Recruitment Focus pitch, goalkeeper first (`FmbIds::focus_position` codes).
pub const FM_POS: [&str; 14] = [
    "GK", "DL", "DC", "DR", "WBL", "WBR", "DM", "ML", "MC", "MR", "AML", "AMC", "AMR", "ST",
];

/// Pitch rows, attack on top (same layout as `profile::position_map`).
const PITCH_ROWS: [[Option<usize>; 3]; 6] = [
    [None, Some(13), None],
    [Some(10), Some(11), Some(12)],
    [Some(7), Some(8), Some(9)],
    [Some(4), Some(6), Some(5)],
    [Some(1), Some(2), Some(3)],
    [None, Some(0), None],
];

static NEXT_GEN: AtomicU64 = AtomicU64::new(1);

/// FM pitch cell for an app tactic slot code (`DCL`/`DCR` -> `DC`, `STL` -> `ST`, ...).
pub fn fm_code(slot: &str) -> Option<&'static str> {
    let base = match slot {
        "DCL" | "DCR" => "DC",
        "DML" | "DMR" => "DM",
        "MCL" | "MCR" => "MC",
        "AMCL" | "AMCR" => "AMC",
        "STL" | "STR" => "ST",
        other => other,
    };
    FM_POS.iter().copied().find(|c| *c == base)
}

/// FM pitch cells of a position group (what the Scouting position filter selects).
fn group_codes(g: PosGroup) -> &'static [&'static str] {
    match g {
        PosGroup::Gk => &["GK"],
        PosGroup::Dc => &["DC"],
        PosGroup::DLr => &["DL", "DR"],
        PosGroup::WbLr => &["WBL", "WBR"],
        PosGroup::Dm => &["DM"],
        PosGroup::Mc => &["MC"],
        PosGroup::MLr => &["ML", "MR"],
        PosGroup::Amc => &["AMC"],
        PosGroup::AmLr => &["AML", "AMR"],
        PosGroup::St => &["ST"],
    }
}

/// Ability stars FM shows for a 0–200 CA (5★ = 200), in 0.5 steps within the focus range.
pub fn stars_for_ca(ca: u16) -> f32 {
    (ca as f32 / 40.0 * 2.0).round().clamp(1.0, 10.0) / 2.0
}

/// Starter slots with the weakest cover: the tactic's urgent weak spots, else the two lowest
/// scored XI slots. Slot codes are the tactic's IP codes, weakest first.
pub fn weakest_slot_codes(t: &Tactic, squad: &[Player], fit_mode: ta_core::types::FitMode) -> Vec<String> {
    let weak = weak_spots(t, squad, fit_mode);
    if !weak.is_empty() {
        return weak.into_iter().map(|w| w.code).collect();
    }
    let pm: HashMap<&str, &Player> = squad.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut scored: Vec<(u8, &str)> = t
        .slots
        .iter()
        .filter_map(|s| {
            let p = pm.get(s.pid.as_deref()?)?;
            Some((slot_score(*p, t, s, fit_mode), s.ip_code.as_str()))
        })
        .collect();
    scored.sort();
    scored.into_iter().take(2).map(|(_, c)| c.to_string()).collect()
}

/// FM pitch cells for tactic slots (`only` = IP codes to keep; `None` = whole XI), reading the
/// in- or out-of-possession slot code. Distinct cells in slot order.
pub fn pitch_codes(t: &Tactic, only: Option<&[String]>, oop: bool) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for s in &t.slots {
        if only.is_some_and(|o| !o.contains(&s.ip_code)) {
            continue;
        }
        let code = if oop { &s.oop_code } else { &s.ip_code };
        if let Some(c) = fm_code(code) {
            if !out.contains(&c) {
                out.push(c);
            }
        }
    }
    out
}

fn has_xi(app: &ArchitectApp) -> bool {
    !app.state.squad.is_empty() && app.state.tactic.slots.iter().any(|s| s.pid.is_some())
}

fn nation_label(nations: &HashMap<i32, String>, nid: i32, lang: Lang) -> String {
    nations
        .get(&nid)
        .cloned()
        .unwrap_or_else(|| format!("{} #{nid}", lang.pick("Nação", "Nation")))
}

fn clip_name(s: &str) -> String {
    truncate_graphemes(s, NAME_MAX)
}

/// One-click starting points for the form; every field stays editable afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    TeamNeeds,
    Wonderkids,
    Gems,
    Starters,
    Search,
}

impl Preset {
    pub const ALL: [Preset; 5] =
        [Self::TeamNeeds, Self::Wonderkids, Self::Gems, Self::Starters, Self::Search];

    fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::TeamNeeds => lang.pick("Necessidades da equipa", "Team needs"),
            Self::Wonderkids => "Wonderkids",
            Self::Gems => lang.pick("Pérolas escondidas", "Hidden gems"),
            Self::Starters => lang.pick("Titulares prontos", "Ready-made starters"),
            Self::Search => lang.pick("Da pesquisa atual", "From current search"),
        }
    }

    fn hint(self, lang: Lang) -> &'static str {
        match self {
            Self::TeamNeeds => lang.pick(
                "Posições onde o teu onze está mais fraco, 18–30 anos, capacidade perto da média do onze.",
                "Positions where your XI is weakest, ages 18–30, ability near your XI average.",
            ),
            Self::Wonderkids => lang.pick(
                "15–19 anos, potencial 4.5★, qualquer posição.",
                "Ages 15–19, potential 4.5★, any position.",
            ),
            Self::Gems => lang.pick(
                "Jovens baratos de 16–21 anos com potencial 4.0★, qualquer posição.",
                "Cheap youth aged 16–21 with potential 4.0★, any position.",
            ),
            Self::Starters => lang.pick(
                "23–29 anos com capacidade ao nível da média do teu onze.",
                "Ages 23–29 with ability at your XI average.",
            ),
            Self::Search => lang.pick(
                "Idades, capacidade e posição do filtro atual; as nações mais comuns dos resultados.",
                "Ages, ability and position of the current filter; the most common nations of the results.",
            ),
        }
    }

    fn short_name(self, lang: Lang) -> &'static str {
        match self {
            Self::TeamNeeds => lang.pick("Precisa", "Needs"),
            Self::Wonderkids => "Wonderkids",
            Self::Gems => lang.pick("Pérolas", "Hidden gems"),
            Self::Starters => lang.pick("Titulares", "Starters"),
            Self::Search => "",
        }
    }
}

/// App data a preset needs (read once when a preset button is clicked).
struct FillInput {
    lang: Lang,
    xi_ca: u16,
    /// FM pitch cells of the weakest slots (IP).
    weak: Vec<&'static str>,
    filter_age: (Option<u16>, Option<u16>),
    filter_ca_min: Option<u16>,
    filter_pa_min: Option<u16>,
    filter_pos: Option<PosGroup>,
    /// Display name of the active Scouting preset (empty when none).
    search_name: String,
    /// Most common nations of the current results, most common first.
    top_nations: Vec<i32>,
}

/// Values a preset writes into the form.
#[derive(Debug, Clone, PartialEq)]
struct Fill {
    name: String,
    age: (u16, u16),
    ca_stars: f32,
    pa_stars: f32,
    /// IP pitch cells; empty = any position.
    positions: Vec<&'static str>,
    /// Replaces the selected nations when `Some`.
    nations: Option<Vec<i32>>,
}

fn fill_for(preset: Preset, inp: &FillInput) -> Fill {
    let lang = inp.lang;
    let tagged = |s: &str| clip_name(&format!("TA {s}"));
    let xi_stars = stars_for_ca(inp.xi_ca);
    match preset {
        Preset::TeamNeeds => Fill {
            name: tagged(&format!("{} {}", preset.short_name(lang), inp.weak.join(" "))),
            age: (18, 30),
            ca_stars: xi_stars,
            pa_stars: (xi_stars + 0.5).min(5.0),
            positions: inp.weak.clone(),
            nations: None,
        },
        Preset::Wonderkids => Fill {
            name: tagged(preset.short_name(lang)),
            age: (15, 19),
            ca_stars: 1.0,
            pa_stars: 4.5,
            positions: Vec::new(),
            nations: None,
        },
        Preset::Gems => Fill {
            name: tagged(preset.short_name(lang)),
            age: (16, 21),
            ca_stars: 1.0,
            pa_stars: 4.0,
            positions: Vec::new(),
            nations: None,
        },
        Preset::Starters => Fill {
            name: tagged(preset.short_name(lang)),
            age: (23, 29),
            ca_stars: xi_stars,
            pa_stars: xi_stars,
            positions: Vec::new(),
            nations: None,
        },
        Preset::Search => {
            let age_min = inp.filter_age.0.unwrap_or(AGE_MIN).clamp(AGE_MIN, AGE_MAX);
            let age_max = inp.filter_age.1.unwrap_or(28).clamp(age_min, AGE_MAX);
            let ca = inp.filter_ca_min.map_or(1.0, stars_for_ca);
            let pa = inp.filter_pa_min.map_or(3.0, stars_for_ca).max(ca);
            Fill {
                name: if inp.search_name.is_empty() {
                    "Tactical Architect".to_string()
                } else {
                    clip_name(&inp.search_name)
                },
                age: (age_min, age_max),
                ca_stars: ca,
                pa_stars: pa,
                positions: inp.filter_pos.map(group_codes).unwrap_or_default().to_vec(),
                nations: Some(inp.top_nations.iter().take(3).copied().collect()),
            }
        }
    }
}

/// Async load state of data fetched from FM.
#[derive(Debug, Clone)]
pub enum Load<T> {
    Loading,
    Ready(T),
    Failed(String),
}

/// A focus being created: the steps FM reported so far, or the error that stopped it.
#[derive(Debug, Clone, Default)]
pub struct CreateState {
    pub running: bool,
    pub steps: Vec<String>,
    pub err: Option<String>,
}

/// Existing focuses in FM ("My focuses").
#[derive(Debug, Clone, Default)]
pub struct FocusList {
    pub loading: bool,
    pub items: Vec<BridgeFocusItem>,
    pub err: Option<String>,
    /// Delete button clicked once: the next click on it confirms.
    pub confirm: Option<i64>,
    /// Focus being deleted.
    pub deleting: Option<i64>,
}

/// State of the open modal.
pub struct FocusModal {
    gen: u64,
    pub preset: Option<Preset>,
    pub name: String,
    pub age_min: u16,
    pub age_max: u16,
    pub ca_stars: f32,
    pub pa_stars: f32,
    pub any_position: bool,
    /// Pitch shows (and edits) the out-of-possession cells.
    pub oop: bool,
    pub pos_ip: [bool; 14],
    pub pos_oop: [bool; 14],
    /// Selected continent / region area ids (`area_catalog`).
    pub areas: Vec<i64>,
    /// Selected nations (fmsave `nation_id`).
    pub nations: Vec<i32>,
    /// `nations` came from the "current search" preset (a non-search preset clears them).
    auto_nations: bool,
    pub regions_open: bool,
    pub catalog: Load<Vec<BridgeFocusArea>>,
    /// Nation names are being read from FM.
    pub names_loading: bool,
    /// Most common nations of the current results.
    results_nations: Vec<(i32, usize)>,
    /// Every nation in the scout DB, most players first.
    db_nations: Vec<(i32, usize)>,
    nation_q: Entity<InputState>,
    _nation_sub: Subscription,
    /// The on-open reads (areas, nation names, focuses) are still running.
    pub(crate) fetching: bool,
    pub create: CreateState,
    pub focuses: FocusList,
}

impl FocusModal {
    fn net_busy(&self) -> bool {
        self.fetching || self.create.running || self.focuses.loading || self.focuses.deleting.is_some()
    }

    fn pos_set(&mut self) -> &mut [bool; 14] {
        if self.oop {
            &mut self.pos_oop
        } else {
            &mut self.pos_ip
        }
    }

    fn toggle_pos(&mut self, i: usize) {
        self.any_position = false;
        let s = self.pos_set();
        s[i] = !s[i];
    }

    fn set_positions(&mut self, codes: &[&str]) {
        self.any_position = false;
        let s = self.pos_set();
        *s = [false; 14];
        for c in codes {
            if let Some(i) = FM_POS.iter().position(|p| p == c) {
                s[i] = true;
            }
        }
    }

    fn step_age_min(&mut self, d: i32) {
        self.age_min = (self.age_min as i32 + d).clamp(AGE_MIN as i32, AGE_MAX as i32) as u16;
        self.age_max = self.age_max.max(self.age_min);
    }

    fn step_age_max(&mut self, d: i32) {
        self.age_max = (self.age_max as i32 + d).clamp(AGE_MIN as i32, AGE_MAX as i32) as u16;
        self.age_min = self.age_min.min(self.age_max);
    }

    fn step_ca(&mut self, d: f32) {
        self.ca_stars = (self.ca_stars + d).clamp(0.5, 5.0);
        self.pa_stars = self.pa_stars.max(self.ca_stars);
    }

    fn step_pa(&mut self, d: f32) {
        self.pa_stars = (self.pa_stars + d).clamp(0.5, 5.0);
        self.ca_stars = self.ca_stars.min(self.pa_stars);
    }

    fn toggle_area(&mut self, id: i64) {
        self.auto_nations = false;
        match self.areas.iter().position(|&a| a == id) {
            Some(i) => {
                self.areas.remove(i);
            }
            None => self.areas.push(id),
        }
    }

    fn toggle_nation(&mut self, nid: i32) {
        self.auto_nations = false;
        match self.nations.iter().position(|&n| n == nid) {
            Some(i) => {
                self.nations.remove(i);
            }
            None => self.nations.push(nid),
        }
    }

    fn area_count(&self) -> usize {
        self.areas.len() + self.nations.len()
    }

    fn selected_cells(&self, ip: bool) -> Vec<&'static str> {
        let s = if ip { &self.pos_ip } else { &self.pos_oop };
        FM_POS.iter().zip(s).filter(|(_, on)| **on).map(|(c, _)| *c).collect()
    }

    /// FM treats "any position" and an empty pitch the same.
    fn effective_any(&self) -> bool {
        self.any_position || (!self.pos_ip.contains(&true) && !self.pos_oop.contains(&true))
    }

    /// Why Create is unavailable, if it is.
    fn blocked(&self, lang: Lang) -> Option<&'static str> {
        (self.area_count() == 0).then(|| {
            lang.pick(
                "Escolhe pelo menos uma área (continente, região ou nação).",
                "Pick at least one area (continent, region or nation).",
            )
        })
    }

    /// One line with what will be sent.
    fn summary(&self, lang: Lang) -> String {
        let positions = if self.effective_any() {
            lang.pick("qualquer posição", "any position").to_string()
        } else {
            let (ip, oop) = (self.selected_cells(true).len(), self.selected_cells(false).len());
            let n = if oop == 0 {
                ip.to_string()
            } else {
                format!("{ip} IP + {oop} OOP")
            };
            format!("{n} {}", lang.pick("posições", "positions"))
        };
        format!(
            "{} {}–{} · CA ≥ {:.1}★ · PA ≥ {:.1}★ · {} · {} {}",
            lang.pick("Idade", "Age"),
            self.age_min,
            self.age_max,
            self.ca_stars,
            self.pa_stars,
            positions,
            self.area_count(),
            lang.pick("áreas", "areas"),
        )
    }

    /// The bridge request for the current form.
    fn request(&self, nations: &HashMap<i32, String>, lang: Lang) -> BridgeFocusRequest {
        let mut areas: Vec<BridgeFocusArea> = Vec::new();
        if let Load::Ready(cat) = &self.catalog {
            for id in &self.areas {
                if let Some(a) = cat.iter().find(|a| a.id == *id) {
                    areas.push(a.clone());
                }
            }
        }
        for &nid in &self.nations {
            areas.push(BridgeFocusArea {
                id: FmbIds::focus_nation(nid as i64),
                label: nation_label(nations, nid, lang),
            });
        }
        let any = self.effective_any();
        let mut positions = Vec::new();
        if !any {
            for (ip, set) in [(true, &self.pos_ip), (false, &self.pos_oop)] {
                for (i, on) in set.iter().enumerate() {
                    if *on {
                        positions.extend(FmbIds::focus_position(FM_POS[i], ip));
                    }
                }
            }
        }
        let name = clip_name(self.name.trim());
        BridgeFocusRequest {
            name: if name.is_empty() { "Tactical Architect".to_string() } else { name },
            age_min: self.age_min,
            age_max: self.age_max,
            ca_stars: self.ca_stars,
            pa_stars: self.pa_stars,
            areas,
            any_position: any,
            positions,
        }
    }
}

fn modal_mut(app: &mut ArchitectApp, gen: u64) -> Option<&mut FocusModal> {
    app.scout_ui.focus_modal.as_mut().filter(|m| m.gen == gen)
}

fn edit(this: &mut ArchitectApp, cx: &mut Context<ArchitectApp>, f: impl FnOnce(&mut FocusModal)) {
    if let Some(m) = &mut this.scout_ui.focus_modal {
        f(m);
        cx.notify();
    }
}

// ============================================================================
// Opening, presets
// ============================================================================

/// Builds the modal for the loaded scouting DB, preselects a preset, and starts the reads from FM
/// (area catalog, nation names, existing focuses). No-op without a scouting DB.
pub fn open(app: &mut ArchitectApp, window: &mut Window, cx: &mut Context<ArchitectApp>) {
    let Some((gen, missing)) = build_modal(app, window, cx) else { return };
    spawn_open_fetch(app, gen, missing, cx);
}

/// Creates the modal state (no bridge traffic). Returns its generation and the nation ids whose
/// names the save does not have.
pub(crate) fn build_modal(
    app: &mut ArchitectApp,
    window: &mut Window,
    cx: &mut Context<ArchitectApp>,
) -> Option<(u64, Vec<i32>)> {
    let db = app.state.scout_db.as_ref()?;
    let lang = app.state.lang;
    let mut counts: HashMap<i32, usize> = HashMap::new();
    for p in &db.players {
        if let Some(n) = p.nat {
            *counts.entry(n).or_insert(0) += 1;
        }
    }
    let missing: Vec<i32> = counts.keys().copied().filter(|n| !db.nations.contains_key(n)).collect();
    let mut db_nations: Vec<(i32, usize)> = counts.into_iter().collect();
    db_nations.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let results_nations = top_nations(db, &app.scout_ui.cached_matches);

    let nation_q = cx.new(|cx| {
        InputState::new(window, cx).placeholder(lang.pick("Procurar nação…", "Search nation…"))
    });
    let nation_sub = cx.subscribe(&nation_q, |_, _, ev: &InputEvent, cx| {
        if matches!(ev, InputEvent::Change) {
            cx.notify();
        }
    });
    let gen = NEXT_GEN.fetch_add(1, Ordering::Relaxed);
    app.scout_ui.focus_modal = Some(FocusModal {
        gen,
        preset: None,
        name: String::new(),
        age_min: 15,
        age_max: 28,
        ca_stars: 1.0,
        pa_stars: 3.0,
        any_position: true,
        oop: false,
        pos_ip: [false; 14],
        pos_oop: [false; 14],
        areas: Vec::new(),
        nations: Vec::new(),
        auto_nations: false,
        regions_open: false,
        catalog: Load::Loading,
        names_loading: !missing.is_empty(),
        results_nations,
        db_nations,
        nation_q,
        _nation_sub: nation_sub,
        fetching: true,
        create: CreateState::default(),
        focuses: FocusList { loading: true, ..Default::default() },
    });
    let first = if !app.scout_ui.cached_matches.is_empty() {
        Preset::Search
    } else if has_xi(app) {
        Preset::TeamNeeds
    } else {
        Preset::Wonderkids
    };
    apply_preset(app, first, window, cx);
    Some((gen, missing))
}

/// Top 10 nationalities among the matches, by fmsave `nation_id`, with counts.
fn top_nations(db: &ScoutDb, matches: &[ta_core::types::ScoutMatch]) -> Vec<(i32, usize)> {
    let mut counts: HashMap<i32, usize> = HashMap::new();
    for m in matches {
        if let Some(nat) = db.players.get(m.index).and_then(|p| p.nat) {
            *counts.entry(nat).or_insert(0) += 1;
        }
    }
    let mut top: Vec<(i32, usize)> = counts.into_iter().collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    top.truncate(10);
    top
}

/// Writes a preset into the form (and the name input).
pub fn apply_preset(
    app: &mut ArchitectApp,
    preset: Preset,
    window: &mut Window,
    cx: &mut Context<ArchitectApp>,
) {
    let lang = app.state.lang;
    let (xi_ca, search_name) = {
        let ctx = build_scout_ctx(app);
        let search_name = scout_presets(&ctx, lang)
            .into_iter()
            .find(|p| p.key == app.scout_ui.preset)
            .map(|p| p.name.to_string())
            .unwrap_or_default();
        (ctx.xi_ca, search_name)
    };
    let weak: Vec<&'static str> = if has_xi(app) {
        let codes = weakest_slot_codes(&app.state.tactic, &app.state.squad, app.state.fit_mode);
        pitch_codes(&app.state.tactic, Some(&codes), false)
    } else {
        Vec::new()
    };
    let f = &app.scout_ui.filter;
    let inp = FillInput {
        lang,
        xi_ca,
        weak,
        filter_age: (f.age_min, f.age_max),
        filter_ca_min: f.ca_min,
        filter_pa_min: f.pa_min,
        filter_pos: f.pos,
        search_name,
        top_nations: app
            .scout_ui
            .focus_modal
            .as_ref()
            .map(|m| m.results_nations.iter().map(|&(n, _)| n).collect())
            .unwrap_or_default(),
    };
    let fill = fill_for(preset, &inp);
    let Some(m) = &mut app.scout_ui.focus_modal else { return };
    m.preset = Some(preset);
    m.name = fill.name.clone();
    (m.age_min, m.age_max) = fill.age;
    m.ca_stars = fill.ca_stars;
    m.pa_stars = fill.pa_stars;
    m.pos_ip = [false; 14];
    m.pos_oop = [false; 14];
    m.any_position = fill.positions.is_empty();
    if !fill.positions.is_empty() {
        let was_oop = std::mem::replace(&mut m.oop, false);
        m.set_positions(&fill.positions);
        m.oop = was_oop;
    }
    match fill.nations {
        Some(n) => {
            m.nations = n;
            m.auto_nations = true;
        }
        None if m.auto_nations => {
            m.nations.clear();
            m.auto_nations = false;
        }
        None => {}
    }
    set_name_input(app, &fill.name, window, cx);
    cx.notify();
}

fn set_name_input(app: &ArchitectApp, name: &str, window: &mut Window, cx: &mut Context<ArchitectApp>) {
    if let Some(inp) = &app.scout_ui.inputs {
        let name = name.to_string();
        inp.focus_name.update(cx, |s, cx| s.set_value(name, window, cx));
    }
}

// ============================================================================
// Bridge work (all off-thread)
// ============================================================================

fn fetch_focus_list(lang: Lang) -> Result<Vec<BridgeFocusItem>, String> {
    let mut client = BackendBridgeTransport::client(lang);
    let ctx = client.context().map_err(|e| e.to_string())?;
    client.focus_list(ctx).map_err(|e| e.to_string())
}

/// Reads, one after the other, the area catalog, the missing nation names and the focus list.
fn spawn_open_fetch(app: &mut ArchitectApp, gen: u64, missing: Vec<i32>, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    cx.notify();
    cx.spawn(async move |this, cx| {
        let catalog = cx
            .background_executor()
            .spawn(async move { BackendBridgeTransport::client(lang).area_catalog() })
            .await
            .map_err(|e| e.to_string());
        let failed = catalog.as_ref().err().cloned();
        let _ = this.update(cx, |this, cx| {
            if let Some(m) = modal_mut(this, gen) {
                match catalog {
                    Ok(v) => m.catalog = Load::Ready(v),
                    Err(e) => {
                        m.catalog = Load::Failed(e.clone());
                        m.names_loading = false;
                        m.fetching = false;
                        m.focuses.loading = false;
                        m.focuses.err = Some(e);
                    }
                }
            }
            cx.notify();
        });
        if failed.is_some() {
            return;
        }

        if !missing.is_empty() {
            let names = cx
                .background_executor()
                .spawn(async move { BackendBridgeTransport::client(lang).nation_names(&missing) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let (Ok(names), Some(db)) = (names, &mut this.state.scout_db) {
                    db.nations.extend(names);
                }
                if let Some(m) = modal_mut(this, gen) {
                    m.names_loading = false;
                }
                cx.notify();
            });
        }

        let list = cx.background_executor().spawn(async move { fetch_focus_list(lang) }).await;
        let _ = this.update(cx, |this, cx| {
            if let Some(m) = modal_mut(this, gen) {
                m.fetching = false;
                m.focuses.loading = false;
                apply_list(&mut m.focuses, list);
            }
            cx.notify();
        });
    })
    .detach();
}

fn apply_list(f: &mut FocusList, list: Result<Vec<BridgeFocusItem>, String>) {
    match list {
        Ok(items) => {
            f.items = items;
            f.err = None;
        }
        Err(e) => f.err = Some(e),
    }
}

fn spawn_refresh_focuses(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    let Some(m) = &mut app.scout_ui.focus_modal else { return };
    if m.net_busy() {
        return;
    }
    let gen = m.gen;
    m.focuses.loading = true;
    m.focuses.confirm = None;
    cx.notify();
    cx.spawn(async move |this, cx| {
        let list = cx.background_executor().spawn(async move { fetch_focus_list(lang) }).await;
        let _ = this.update(cx, |this, cx| {
            if let Some(m) = modal_mut(this, gen) {
                m.focuses.loading = false;
                apply_list(&mut m.focuses, list);
            }
            cx.notify();
        });
    })
    .detach();
}

fn spawn_delete_focus(app: &mut ArchitectApp, id: i64, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    let Some(m) = &mut app.scout_ui.focus_modal else { return };
    if m.net_busy() {
        return;
    }
    let gen = m.gen;
    m.focuses.deleting = Some(id);
    m.focuses.confirm = None;
    m.focuses.err = None;
    cx.notify();
    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move {
                BackendBridgeTransport::client(lang)
                    .delete_focus(id)
                    .map_err(|e| e.to_string())?;
                fetch_focus_list(lang)
            })
            .await;
        let _ = this.update(cx, |this, cx| {
            if let Some(m) = modal_mut(this, gen) {
                m.focuses.deleting = None;
                apply_list(&mut m.focuses, res);
            }
            cx.notify();
        });
    })
    .detach();
}

/// Creates the focus; the `say` steps appear in the modal as they happen.
fn spawn_create(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    let Some(db) = &app.state.scout_db else { return };
    let Some(m) = &mut app.scout_ui.focus_modal else { return };
    if m.net_busy() || m.blocked(lang).is_some() {
        return;
    }
    let req = m.request(&db.nations, lang);
    let gen = m.gen;
    m.create = CreateState { running: true, steps: Vec::new(), err: None };
    m.focuses.confirm = None;
    cx.notify();

    cx.spawn(async move |this, cx| {
        let steps: Arc<Mutex<Vec<String>>> = Arc::default();
        let done = Arc::new(AtomicBool::new(false));
        let job = cx.background_executor().spawn({
            let (steps, done) = (steps.clone(), done.clone());
            async move {
                struct DoneGuard(Arc<AtomicBool>);
                impl Drop for DoneGuard {
                    fn drop(&mut self) {
                        self.0.store(true, Ordering::Release);
                    }
                }
                let _done = DoneGuard(done);
                let mut client = BackendBridgeTransport::client(lang);
                let res = client.create_focus(&req, |s| {
                    if let Ok(mut v) = steps.lock() {
                        v.push(s.to_string());
                    }
                });
                res.map_err(|e| e.to_string())
            }
        });
        while !done.load(Ordering::Acquire) {
            cx.background_executor().timer(Duration::from_millis(120)).await;
            let snap = steps.lock().map(|v| v.clone()).unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                if let Some(m) = modal_mut(this, gen) {
                    if m.create.steps != snap {
                        m.create.steps = snap;
                        cx.notify();
                    }
                }
            });
        }
        let res = job.await;
        let _ = this.update(cx, |this, cx| {
            match res {
                Ok(item) => {
                    if this.scout_ui.focus_modal.as_ref().is_some_and(|m| m.gen == gen) {
                        this.scout_ui.focus_modal = None;
                    }
                    this.state.set_toast(
                        format!(
                            "{}: {}",
                            lang.pick("Recruitment Focus criado no FM27", "Recruitment Focus created in FM27"),
                            item.name
                        ),
                        ToastKind::Success,
                    );
                }
                Err(e) => {
                    if let Some(m) = modal_mut(this, gen) {
                        m.create.running = false;
                        m.create.err = Some(e);
                    }
                }
            }
            cx.notify();
        });
    })
    .detach();
}

// ============================================================================
// Render
// ============================================================================

#[derive(Clone, Copy)]
struct Col {
    fg: Hsla,
    mfg: Hsla,
    border: Hsla,
    primary: Hsla,
    danger: Hsla,
    warning: Hsla,
    muted: Hsla,
    bg: Hsla,
    ink: Hsla,
}

fn colors(cx: &App) -> Col {
    let t = cx.theme();
    Col {
        fg: t.foreground,
        mfg: t.muted_foreground,
        border: t.border,
        primary: t.primary,
        danger: t.danger,
        warning: t.warning,
        muted: t.muted,
        bg: t.background,
        ink: rgb(pal::BAR_INK).into(),
    }
}

fn note(text: impl Into<SharedString>, color: Hsla) -> Div {
    div().text_xs().text_color(color).child(text.into())
}

fn stepper(
    id: &'static str,
    label: &str,
    value: String,
    on_dec: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_inc: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    c: Col,
) -> Div {
    div()
        .v_flex()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(note(label.to_string(), c.mfg))
        .child(
            div()
                .h_flex()
                .items_center()
                .gap_1()
                .child(Button::new((id, 0usize)).outline().xsmall().label("−").on_click(on_dec))
                .child(
                    div()
                        .min_w(px(58.0))
                        .text_center()
                        .text_sm()
                        .font_semibold()
                        .text_color(c.fg)
                        .child(value),
                )
                .child(Button::new((id, 1usize)).outline().xsmall().label("+").on_click(on_inc)),
        )
}

fn pos_cell(i: usize, on: bool, c: Col, cx: &mut Context<ArchitectApp>) -> Stateful<Div> {
    div()
        .id(("fm-pos", i))
        .w(px(46.0))
        .h(px(24.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS))
        .border_1()
        .cursor_pointer()
        .text_size(px(11.0))
        .font_semibold()
        .border_color(if on { c.primary } else { c.border })
        .bg(if on { c.primary } else { c.bg })
        .text_color(if on { c.ink } else { c.fg })
        .when(!on, |d| d.hover(move |s| s.bg(c.muted)))
        .on_click(cx.listener(move |this, _, _, cx| edit(this, cx, |m| m.toggle_pos(i))))
        .child(FM_POS[i])
}

fn render_pitch(m: &FocusModal, c: Col, cx: &mut Context<ArchitectApp>) -> Div {
    let good: Hsla = rgb(pal::GOOD).into();
    let set = if m.oop { &m.pos_oop } else { &m.pos_ip };
    let mut pitch = div()
        .v_flex()
        .justify_between()
        .w_full()
        .h(px(176.0))
        .px_3()
        .py_2()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(with_alpha(good, 0.35))
        .bg(with_alpha(good, 0.07))
        .when(m.any_position, |d| d.opacity(0.45));
    for row in PITCH_ROWS {
        let mut r = div().h_flex().justify_between();
        for cell in row {
            r = r.child(match cell {
                Some(i) => pos_cell(i, set[i], c, cx).into_any_element(),
                None => div().w(px(46.0)).into_any_element(),
            });
        }
        pitch = pitch.child(r);
    }
    pitch
}

fn chip(id: impl Into<ElementId>, label: String, on: bool, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Button {
    Button::new(id).xsmall().label(label).toggle_style(on).on_click(on_click)
}

/// Renders the modal when it is open (needs the loaded scouting DB, like its open button).
pub fn render_focus_modal(
    app: &ArchitectApp,
    viewport: Size<Pixels>,
    cx: &mut Context<ArchitectApp>,
) -> Option<Deferred> {
    let m = app.scout_ui.focus_modal.as_ref()?;
    let db = app.state.scout_db.as_ref()?;
    let inputs = app.scout_ui.inputs.as_ref()?;
    let lang = app.state.lang;
    let c = colors(cx);

    // ---- Presets ----
    let xi = has_xi(app);
    let has_results = !app.scout_ui.cached_matches.is_empty();
    let mut preset_row = div().h_flex().flex_wrap().gap_1();
    for (i, p) in Preset::ALL.iter().copied().enumerate() {
        let disabled = match p {
            Preset::TeamNeeds | Preset::Starters => !xi,
            Preset::Search => !has_results,
            _ => false,
        };
        preset_row = preset_row.child(
            Button::new(("fm-preset", i))
                .xsmall()
                .label(p.label(lang))
                .disabled(disabled)
                .toggle_style(m.preset == Some(p))
                .on_click(cx.listener(move |this, _, window, cx| apply_preset(this, p, window, cx))),
        );
    }
    let presets = div()
        .v_flex()
        .gap_2()
        .child(profile_heading(lang.pick("Pré-definições", "Presets"), cx))
        .child(preset_row)
        .child(note(m.preset.map_or("", |p| p.hint(lang)), c.mfg))
        .when(!xi, |d| {
            d.child(note(
                lang.pick(
                    "Necessidades da equipa e titulares prontos precisam de um plantel com onze definido (Equipa › Plantel).",
                    "Team needs and ready-made starters need a squad with a lineup (Team › Squad).",
                ),
                c.warning,
            ))
        })
        .when(!has_results, |d| {
            d.child(note(
                lang.pick(
                    "“Da pesquisa atual” precisa de resultados na Prospeção.",
                    "“From current search” needs results in Scouting.",
                ),
                c.mfg,
            ))
        });

    // ---- Name ----
    let name_len = m.name.chars().count();
    let name = div()
        .v_flex()
        .gap_1()
        .child(
            div()
                .h_flex()
                .justify_between()
                .child(note(lang.pick("Nome do focus no FM", "Focus name in FM"), c.mfg))
                .child(note(format!("{name_len}/{NAME_MAX}"), c.mfg)),
        )
        .child(Input::new(&inputs.focus_name));

    // ---- Age & ability ----
    let ability = div()
        .v_flex()
        .gap_2()
        .child(profile_heading(lang.pick("Idade e capacidade", "Age and ability"), cx))
        .child(
            div()
                .h_flex()
                .gap_3()
                .child(stepper(
                    "fm-age-min",
                    lang.pick("Idade mín.", "Min age"),
                    m.age_min.to_string(),
                    cx.listener(|this, _, _, cx| edit(this, cx, |m| m.step_age_min(-1))),
                    cx.listener(|this, _, _, cx| edit(this, cx, |m| m.step_age_min(1))),
                    c,
                ))
                .child(stepper(
                    "fm-age-max",
                    lang.pick("Idade máx.", "Max age"),
                    m.age_max.to_string(),
                    cx.listener(|this, _, _, cx| edit(this, cx, |m| m.step_age_max(-1))),
                    cx.listener(|this, _, _, cx| edit(this, cx, |m| m.step_age_max(1))),
                    c,
                )),
        )
        .child(
            div()
                .h_flex()
                .gap_3()
                .child(stepper(
                    "fm-ca",
                    lang.pick("Capacidade atual (mín.)", "Current ability (min)"),
                    format!("{:.1} ★", m.ca_stars),
                    cx.listener(|this, _, _, cx| edit(this, cx, |m| m.step_ca(-0.5))),
                    cx.listener(|this, _, _, cx| edit(this, cx, |m| m.step_ca(0.5))),
                    c,
                ))
                .child(stepper(
                    "fm-pa",
                    lang.pick("Potencial (mín.)", "Potential (min)"),
                    format!("{:.1} ★", m.pa_stars),
                    cx.listener(|this, _, _, cx| edit(this, cx, |m| m.step_pa(-0.5))),
                    cx.listener(|this, _, _, cx| edit(this, cx, |m| m.step_pa(0.5))),
                    c,
                )),
        );

    // ---- Positions ----
    let positions = div()
        .v_flex()
        .gap_2()
        .child(profile_heading(lang.pick("Posições", "Positions"), cx))
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    Switch::new("fm-any-pos")
                        .checked(m.any_position)
                        .label(lang.pick("Qualquer posição", "Any position"))
                        .on_change(cx.listener(|this, v: &bool, _, cx| {
                            let v = *v;
                            edit(this, cx, |m| m.any_position = v);
                        })),
                )
                .child(
                    div()
                        .h_flex()
                        .gap_1()
                        .child(
                            Button::new("fm-ip")
                                .xsmall()
                                .label(lang.pick("Com bola (IP)", "In possession (IP)"))
                                .toggle_style(!m.oop)
                                .on_click(cx.listener(|this, _, _, cx| edit(this, cx, |m| m.oop = false))),
                        )
                        .child(
                            Button::new("fm-oop")
                                .xsmall()
                                .label(lang.pick("Sem bola (OOP)", "Out of possession (OOP)"))
                                .toggle_style(m.oop)
                                .on_click(cx.listener(|this, _, _, cx| edit(this, cx, |m| m.oop = true))),
                        ),
                ),
        )
        .child(render_pitch(m, c, cx))
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_1()
                .child(
                    Button::new("fm-pos-tactic")
                        .outline()
                        .xsmall()
                        .disabled(!xi)
                        .label(lang.pick("Da minha tática", "From my tactic"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let oop = this.scout_ui.focus_modal.as_ref().is_some_and(|m| m.oop);
                            let codes = pitch_codes(&this.state.tactic, None, oop);
                            edit(this, cx, |m| m.set_positions(&codes));
                        })),
                )
                .child(
                    Button::new("fm-pos-weak")
                        .outline()
                        .xsmall()
                        .disabled(!xi)
                        .label(lang.pick("Posições mais fracas", "Weakest slots"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let oop = this.scout_ui.focus_modal.as_ref().is_some_and(|m| m.oop);
                            let weak = weakest_slot_codes(&this.state.tactic, &this.state.squad, this.state.fit_mode);
                            let codes = pitch_codes(&this.state.tactic, Some(&weak), oop);
                            edit(this, cx, |m| m.set_positions(&codes));
                        })),
                )
                .child(
                    Button::new("fm-pos-clear")
                        .ghost()
                        .xsmall()
                        .label(lang.pick("Limpar", "Clear"))
                        .on_click(cx.listener(|this, _, _, cx| edit(this, cx, |m| *m.pos_set() = [false; 14]))),
                ),
        )
        .child(note(
            if m.oop {
                lang.pick(
                    "Sem bola: o FM aceita estas posições, mas só as com bola foram verificadas.",
                    "Out of possession: FM accepts these cells, but only in-possession ones were verified.",
                )
            } else {
                lang.pick(
                    "Sem posições marcadas o FM procura em qualquer posição.",
                    "With no cell ticked FM searches every position.",
                )
            },
            c.mfg,
        ));

    let left = div()
        .v_flex()
        .flex_1()
        .min_w_0()
        .gap_4()
        .child(presets)
        .child(name)
        .child(ability)
        .child(positions);

    // ---- Areas ----
    let nl = |nid: i32| nation_label(&db.nations, nid, lang);
    let mut areas = div()
        .v_flex()
        .gap_2()
        .child(profile_heading(lang.pick("Áreas", "Areas"), cx));
    match &m.catalog {
        Load::Loading => {
            areas = areas.child(note(lang.pick("A ler áreas do FM…", "Reading areas from FM…"), c.mfg));
        }
        Load::Failed(e) => {
            areas = areas.child(note(
                format!(
                    "{} {e}",
                    lang.pick(
                        "Continentes e regiões precisam do FM aberto com a ponte:",
                        "Continents and regions need FM open with the bridge:"
                    )
                ),
                c.mfg,
            ));
        }
        Load::Ready(cat) => {
            let (continents, regions): (Vec<_>, Vec<_>) =
                cat.iter().partition(|a| a.id < FmbIds::FOCUS_REGION_BASE);
            let mut conts = div().h_flex().flex_wrap().gap_1();
            for (i, a) in continents.iter().enumerate() {
                let id = a.id;
                conts = conts.child(chip(
                    ("fm-cont", i),
                    a.label.clone(),
                    m.areas.contains(&id),
                    cx.listener(move |this, _, _, cx| edit(this, cx, |m| m.toggle_area(id))),
                ));
            }
            areas = areas
                .child(note(lang.pick("Continentes", "Continents"), c.mfg))
                .child(conts);
            if !regions.is_empty() {
                let picked = regions.iter().filter(|a| m.areas.contains(&a.id)).count();
                areas = areas.child(div().h_flex().child(
                    Button::new("fm-regions-toggle")
                        .ghost()
                        .xsmall()
                        .label(format!(
                            "{} {} ({}){}",
                            if m.regions_open { "▾" } else { "▸" },
                            lang.pick("Regiões", "Regions"),
                            regions.len(),
                            if picked > 0 { format!(" · {picked} ✓") } else { String::new() }
                        ))
                        .on_click(cx.listener(|this, _, _, cx| edit(this, cx, |m| m.regions_open = !m.regions_open))),
                ));
                if m.regions_open {
                    let mut regs = div().h_flex().flex_wrap().gap_1();
                    for (i, a) in regions.iter().enumerate() {
                        let id = a.id;
                        regs = regs.child(chip(
                            ("fm-reg", i),
                            a.label.clone(),
                            m.areas.contains(&id),
                            cx.listener(move |this, _, _, cx| edit(this, cx, |m| m.toggle_area(id))),
                        ));
                    }
                    areas = areas.child(regs);
                }
            }
        }
    }

    // Nations: top of the current results + search over every nation in the DB.
    let mut top = div().h_flex().flex_wrap().gap_1();
    for (i, &(nid, cnt)) in m.results_nations.iter().enumerate() {
        top = top.child(chip(
            ("fm-nat", i),
            format!("{} · {cnt}", nl(nid)),
            m.nations.contains(&nid),
            cx.listener(move |this, _, _, cx| edit(this, cx, |m| m.toggle_nation(nid))),
        ));
    }
    let q = m.nation_q.read(cx).value().trim().to_lowercase();
    let mut found = div().h_flex().flex_wrap().gap_1();
    let mut found_n = 0usize;
    if !q.is_empty() {
        for &(nid, cnt) in &m.db_nations {
            if found_n >= 14 {
                break;
            }
            let label = nl(nid);
            if label.to_lowercase().contains(&q) {
                found = found.child(chip(
                    ("fm-nats", found_n),
                    format!("{label} · {cnt}"),
                    m.nations.contains(&nid),
                    cx.listener(move |this, _, _, cx| edit(this, cx, |m| m.toggle_nation(nid))),
                ));
                found_n += 1;
            }
        }
    }
    areas = areas
        .child(note(lang.pick("Nações dos resultados atuais", "Nations in the current results"), c.mfg))
        .child(top)
        .when(m.results_nations.is_empty(), |d| {
            d.child(note(lang.pick("Sem resultados na pesquisa atual.", "No results in the current search."), c.mfg))
        })
        .child(note(lang.pick("Procurar entre todas as nações do save", "Search every nation in the save"), c.mfg))
        .child(Input::new(&m.nation_q))
        .when(found_n > 0, |d| d.child(found))
        .when(!q.is_empty() && found_n == 0, |d| {
            d.child(note(lang.pick("Nenhuma nação encontrada.", "No nation found."), c.mfg))
        })
        .when(m.names_loading, |d| {
            d.child(note(
                lang.pick("A ler nomes de nações do FM…", "Reading nation names from FM…"),
                c.mfg,
            ))
        });

    // Selected areas as removable pills.
    let mut picked = div().h_flex().flex_wrap().gap_1();
    for (i, &id) in m.areas.iter().enumerate() {
        let label = match &m.catalog {
            Load::Ready(cat) => cat.iter().find(|a| a.id == id).map(|a| a.label.clone()),
            _ => None,
        }
        .unwrap_or_else(|| format!("#{id}"));
        picked = picked.child(chip(
            ("fm-sel-area", i),
            format!("{label} ✕"),
            true,
            cx.listener(move |this, _, _, cx| edit(this, cx, |m| m.toggle_area(id))),
        ));
    }
    for (i, &nid) in m.nations.iter().enumerate() {
        picked = picked.child(chip(
            ("fm-sel-nat", i),
            format!("{} ✕", nl(nid)),
            true,
            cx.listener(move |this, _, _, cx| edit(this, cx, |m| m.toggle_nation(nid))),
        ));
    }
    let selected = div()
        .v_flex()
        .gap_1()
        .child(note(
            format!("{} ({})", lang.pick("Áreas escolhidas", "Selected areas"), m.area_count()),
            c.mfg,
        ))
        .child(if m.area_count() == 0 {
            note(lang.pick("Nenhuma.", "None."), c.mfg).into_any_element()
        } else {
            picked.into_any_element()
        });
    areas = areas.child(selected);

    // ---- My focuses ----
    let busy = m.net_busy();
    let mut list = div().v_flex().gap_1();
    for (i, f) in m.focuses.items.iter().enumerate() {
        let id = f.id;
        let confirming = m.focuses.confirm == Some(id);
        let deleting = m.focuses.deleting == Some(id);
        let mut row = div()
            .h_flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .rounded(px(RADIUS))
            .border_1()
            .border_color(c.border)
            .bg(c.bg)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(c.fg)
                    .font_semibold()
                    .child(if f.name.is_empty() { format!("#{id}") } else { f.name.clone() }),
            )
            .child(note(format!("#{id}"), c.mfg));
        if confirming {
            row = row
                .child(
                    Button::new(("fm-del-no", i))
                        .ghost()
                        .xsmall()
                        .label(lang.pick("Cancelar", "Cancel"))
                        .on_click(cx.listener(|this, _, _, cx| edit(this, cx, |m| m.focuses.confirm = None))),
                )
                .child(
                    Button::new(("fm-del-yes", i))
                        .primary()
                        .xsmall()
                        .disabled(busy)
                        .label(lang.pick("Confirmar", "Confirm"))
                        .on_click(cx.listener(move |this, _, _, cx| spawn_delete_focus(this, id, cx))),
                );
        } else {
            row = row.child(
                Button::new(("fm-del", i))
                    .outline()
                    .xsmall()
                    .disabled(busy)
                    .label(if deleting {
                        lang.pick("A apagar…", "Deleting…")
                    } else {
                        lang.pick("Apagar", "Delete")
                    })
                    .on_click(cx.listener(move |this, _, _, cx| edit(this, cx, |m| m.focuses.confirm = Some(id)))),
            );
        }
        list = list.child(row);
    }
    let focuses = div()
        .v_flex()
        .gap_2()
        .child(profile_heading(
            &format!("{} ({})", lang.pick("Os meus focuses", "My focuses"), m.focuses.items.len()),
            cx,
        ))
        .child(list)
        .when(m.focuses.loading, |d| d.child(note(lang.pick("A ler do FM…", "Reading from FM…"), c.mfg)))
        .when(!m.focuses.loading && m.focuses.err.is_none() && m.focuses.items.is_empty(), |d| {
            d.child(note(lang.pick("Sem Recruitment Focuses no FM.", "No Recruitment Focuses in FM."), c.mfg))
        })
        .when_some(m.focuses.err.clone(), |d, e| d.child(note(e, c.danger)))
        .child(
            div().h_flex().child(
                Button::new("fm-focus-refresh")
                    .ghost()
                    .xsmall()
                    .disabled(busy)
                    .label(lang.pick("Atualizar lista", "Refresh list"))
                    .on_click(cx.listener(|this, _, _, cx| spawn_refresh_focuses(this, cx))),
            ),
        );

    let right = div()
        .v_flex()
        .flex_1()
        .min_w_0()
        .gap_4()
        .child(areas)
        .child(focuses);

    let body = div().h_flex().items_start().gap_4().p_4().child(left).child(right);

    // ---- Header: title + sticky summary / Create ----
    let blocked = m.blocked(lang);
    let status = if let Some(e) = &m.create.err {
        note(e.clone(), c.danger)
    } else if m.create.running {
        let n = m.create.steps.len();
        let mut s = div().h_flex().flex_wrap().gap_2().text_xs().text_color(c.fg);
        if n == 0 {
            s = s.child(lang.pick("A ligar ao FM…", "Connecting to FM…"));
        }
        for (i, step) in m.create.steps.iter().enumerate() {
            s = s.child(if i + 1 < n { format!("✓ {step}") } else { format!("… {step}") });
        }
        s
    } else if let Some(why) = blocked {
        note(why, c.warning)
    } else {
        note(lang.pick("Pronto a criar no FM27.", "Ready to create in FM27."), c.mfg)
    };
    let header = div()
        .v_flex()
        .border_b_1()
        .border_color(c.border)
        .child(
            div()
                .h_flex()
                .justify_between()
                .items_center()
                .px_4()
                .py_2()
                .child(
                    div()
                        .font_family(head_font())
                        .text_size(px(18.0))
                        .font_semibold()
                        .text_color(c.fg)
                        .child(lang.pick(
                            "Criar Recruitment Focus no FM27",
                            "Create Recruitment Focus in FM27",
                        )),
                )
                .child(
                    Button::new("fm-focus-close")
                        .ghost()
                        .xsmall()
                        .label("✕")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.scout_ui.focus_modal = None;
                            cx.notify();
                        })),
                ),
        )
        .child(
            div()
                .h_flex()
                .items_center()
                .gap_3()
                .px_4()
                .py_2()
                .bg(c.muted)
                .child(
                    div()
                        .v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(div().text_xs().font_semibold().text_color(c.fg).child(m.summary(lang)))
                        .child(status),
                )
                .child(
                    Button::new("fm-focus-create")
                        .primary()
                        .small()
                        .disabled(blocked.is_some() || busy)
                        .label(if m.create.running {
                            lang.pick("A criar…", "Creating…")
                        } else {
                            lang.pick("Criar no FM27", "Create in FM27")
                        })
                        .on_click(cx.listener(|this, _, _, cx| spawn_create(this, cx))),
                ),
        );

    Some(modal_overlay(
        viewport,
        900.0,
        header,
        body,
        cx.listener(|this, _, _, cx| {
            this.scout_ui.focus_modal = None;
            cx.notify();
        }),
        cx,
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        fill_for, fm_code, stars_for_ca, FillInput, FmbIds, Lang, PosGroup, Preset, FM_POS,
        NAME_MAX, PITCH_ROWS,
    };

    fn input() -> FillInput {
        FillInput {
            lang: Lang::En,
            xi_ca: 120,
            weak: vec!["DC", "AMR"],
            filter_age: (None, None),
            filter_ca_min: None,
            filter_pa_min: None,
            filter_pos: None,
            search_name: String::new(),
            top_nations: vec![5, 4, 3, 2, 1],
        }
    }

    #[test]
    fn slot_codes_map_to_fm_cells() {
        for (slot, fm) in [("DCL", "DC"), ("STR", "ST"), ("AMCL", "AMC"), ("DML", "DM"), ("WBR", "WBR"), ("GK", "GK")] {
            assert_eq!(fm_code(slot), Some(fm));
        }
        assert_eq!(fm_code("SW"), None);
        for code in FM_POS {
            assert!(FmbIds::focus_position(code, true).is_some(), "{code}");
        }
    }

    #[test]
    fn pitch_layout_covers_every_cell_once() {
        let mut seen: Vec<usize> = PITCH_ROWS.iter().flatten().flatten().copied().collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..14).collect::<Vec<_>>());
    }

    #[test]
    fn stars_follow_ca() {
        assert_eq!(stars_for_ca(0), 0.5);
        assert_eq!(stars_for_ca(120), 3.0);
        assert_eq!(stars_for_ca(150), 4.0);
        assert_eq!(stars_for_ca(200), 5.0);
    }

    #[test]
    fn presets_fill_the_form() {
        let inp = input();
        let needs = fill_for(Preset::TeamNeeds, &inp);
        assert_eq!(needs.age, (18, 30));
        assert_eq!((needs.ca_stars, needs.pa_stars), (3.0, 3.5));
        assert_eq!(needs.positions, vec!["DC", "AMR"]);
        assert!(needs.name.chars().count() <= NAME_MAX, "{}", needs.name);

        let kids = fill_for(Preset::Wonderkids, &inp);
        assert_eq!((kids.age, kids.ca_stars, kids.pa_stars), ((15, 19), 1.0, 4.5));
        assert!(kids.positions.is_empty());

        let gems = fill_for(Preset::Gems, &inp);
        assert_eq!((gems.age, gems.pa_stars), ((16, 21), 4.0));

        let starters = fill_for(Preset::Starters, &inp);
        assert_eq!((starters.age, starters.ca_stars), ((23, 29), 3.0));

        let search = fill_for(Preset::Search, &inp);
        assert_eq!(search.age, (15, 28));
        assert_eq!(search.nations, Some(vec![5, 4, 3]));
        assert_eq!(search.name, "Tactical Architect");
        let mut inp = input();
        inp.filter_age = (Some(17), Some(21));
        inp.filter_pos = Some(PosGroup::AmLr);
        inp.search_name = "x".repeat(40);
        let search = fill_for(Preset::Search, &inp);
        assert_eq!(search.age, (17, 21));
        assert_eq!(search.positions, vec!["AML", "AMR"]);
        assert_eq!(search.name.chars().count(), NAME_MAX);
    }
}
