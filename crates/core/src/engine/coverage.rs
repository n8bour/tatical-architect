//! Zone-coverage model: a 7×5 (35-zone) pitch grid scored from per-player Gaussian influence
//! blobs, separately for in-possession (IP), out-of-possession (OOP) and a weighted combination.
//!
//! Ported from the web project's `computeZoneCoverage` / `resolveTacticPositions` (ball-zone-free
//! path). The web works on a 105 × 68 m pitch with x along the length (own goal at 0) and y across
//! the width (0 = left); this module uses the same space. The app's formation slots live on a
//! 0..100 grid (lateral `x`, depth `y`), so they are mapped onto the web pitch first (see
//! [`web_slot_xy`]). Everything here is pure and deterministic.

use crate::data::roles::{default_role, role_by_id, roles_for};
use crate::data::role_profiles::role_profile;
use crate::data::tactics_data::{
    formation_slots, group_of, slot_info, ti_by_key, ti_val, FORMATIONS,
};
use crate::types::{
    FormationSlot, Lang, Phase, PosGroup, Role, RoleTag, Severity, SlotAssignment, Tactic,
};
use std::collections::BTreeMap;

/// Pitch length in metres (web `PITCH_LENGTH`).
pub const PITCH_LENGTH: f32 = 105.0;
/// Pitch width in metres (web `PITCH_WIDTH`).
pub const PITCH_WIDTH: f32 = 68.0;
/// Grid columns along the pitch length (own box → opposition box).
pub const COLS: usize = 7;
/// Grid rows across the pitch width (left wing → right wing).
pub const ROWS: usize = 5;

const PITCH_CY: f32 = 34.0;
const SAFE_X_MIN: f32 = 4.0;
const SAFE_X_MAX: f32 = 101.0;
const SAFE_Y_MIN: f32 = 5.0;
const SAFE_Y_MAX: f32 = 63.0;

/// Which possession phase(s) a coverage report describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoveragePhase {
    Ip,
    Oop,
    /// IP weighted 0.55, OOP weighted 0.45.
    Combined,
}

/// Coverage level of one zone, ordered from emptiest to most congested.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ZoneStatus {
    Gap,
    Light,
    Covered,
    Strong,
    Crowded,
}

impl ZoneStatus {
    /// Localised status word for legends and findings.
    pub const fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Gap => lang.pick("Vazio", "Gap"),
            Self::Light => lang.pick("Fraco", "Light"),
            Self::Covered => lang.pick("Coberto", "Covered"),
            Self::Strong => lang.pick("Forte", "Strong"),
            Self::Crowded => lang.pick("Congestionado", "Crowded"),
        }
    }
}

/// Defensive / midfield / attacking third of the grid columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoneBand {
    Def,
    Mid,
    Att,
}

/// One cell of the 7×5 grid.
#[derive(Debug, Clone, PartialEq)]
pub struct ZoneCell {
    pub col: usize,
    pub row: usize,
    pub band: ZoneBand,
    /// Cell bounds in metres.
    pub x0: f32,
    pub x1: f32,
    pub y0: f32,
    pub y1: f32,
    /// Smoothed influence, 0..=100.
    pub score: u8,
    pub status: ZoneStatus,
    /// `"CODE (AB)"` labels of every player whose blob reaches this cell, strongest first.
    pub contributors: Vec<String>,
}

impl ZoneCell {
    /// Localised `"column · row"` label (e.g. `Centre Circle · Central`).
    pub fn label(&self, lang: Lang) -> String {
        zone_label(self.col, self.row, lang)
    }
}

/// A suggested role change that would relieve a gap or congested zone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneRoleSwap {
    /// `Warn` or `Info` (the web's `warn` / `tip`).
    pub severity: Severity,
    /// `(col, row)` of the zone that triggered the suggestion.
    pub zone: (usize, usize),
    pub phase: Phase,
    /// Slot code in the formation of `phase`.
    pub slot: String,
    pub current_role: String,
    pub suggested_role: &'static str,
    reason: (&'static str, &'static str),
}

impl ZoneRoleSwap {
    pub fn reason(&self, lang: Lang) -> &'static str {
        lang.pick(self.reason.0, self.reason.1)
    }
}

/// Average cell quality per band, 0..=100.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BandGrades {
    pub defense: u8,
    pub midfield: u8,
    pub attack: u8,
}

/// Full coverage analysis of a tactic for one phase selection.
#[derive(Debug, Clone, PartialEq)]
pub struct ZoneCoverageReport {
    pub phase: CoveragePhase,
    /// 35 cells in column-major order (`cells[col * ROWS + row]`).
    pub cells: Vec<ZoneCell>,
    pub band_grades: BandGrades,
    /// At most 5 suggestions.
    pub swaps: Vec<ZoneRoleSwap>,
}

impl ZoneCoverageReport {
    pub fn cell(&self, col: usize, row: usize) -> &ZoneCell {
        &self.cells[col * ROWS + row]
    }

    pub fn gaps(&self) -> Vec<&ZoneCell> {
        self.cells.iter().filter(|c| c.status == ZoneStatus::Gap).collect()
    }

    pub fn crowded(&self) -> Vec<&ZoneCell> {
        self.cells
            .iter()
            .filter(|c| c.status == ZoneStatus::Crowded)
            .collect()
    }
}

/// Localised column name (own box → opposition box).
pub fn col_label(col: usize, lang: Lang) -> &'static str {
    match col {
        0 => lang.pick("Área própria", "Own Box"),
        1 => lang.pick("Construção recuada", "Deep Build-up"),
        2 => lang.pick("Meio-campo defensivo", "Def Midfield"),
        3 => lang.pick("Círculo central", "Centre Circle"),
        4 => lang.pick("Meio-campo ofensivo", "Att Midfield"),
        5 => lang.pick("Terço final", "Final Third"),
        _ => lang.pick("Área adversária", "Opposition Box"),
    }
}

/// Localised row name (left wing → right wing).
pub fn row_label(row: usize, lang: Lang) -> &'static str {
    match row {
        0 => lang.pick("Ala esquerda", "Left Wing"),
        1 => lang.pick("Meio-espaço esquerdo", "Left Half-Space"),
        2 => lang.pick("Centro", "Central"),
        3 => lang.pick("Meio-espaço direito", "Right Half-Space"),
        _ => lang.pick("Ala direita", "Right Wing"),
    }
}

/// `"column · row"` zone label.
pub fn zone_label(col: usize, row: usize, lang: Lang) -> String {
    format!("{} · {}", col_label(col, lang), row_label(row, lang))
}

fn band_of(col: usize) -> ZoneBand {
    if col <= 1 {
        ZoneBand::Def
    } else if col <= 4 {
        ZoneBand::Mid
    } else {
        ZoneBand::Att
    }
}

/// Classify a 0..=100 zone score. `heavy_count` is the number of players with a strong
/// (>= 0.58) influence on the zone; three of them make a zone crowded from 82 instead of 92.
pub fn classify_zone(score: u8, heavy_count: usize) -> ZoneStatus {
    if score >= 92 || (heavy_count >= 3 && score >= 82) {
        ZoneStatus::Crowded
    } else if score >= 68 {
        ZoneStatus::Strong
    } else if score >= 42 {
        ZoneStatus::Covered
    } else if score >= 22 {
        ZoneStatus::Light
    } else {
        ZoneStatus::Gap
    }
}

fn cell_quality(status: ZoneStatus) -> f32 {
    match status {
        ZoneStatus::Strong => 96.0,
        ZoneStatus::Covered => 84.0,
        ZoneStatus::Crowded => 66.0,
        ZoneStatus::Light => 48.0,
        ZoneStatus::Gap => 15.0,
    }
}

fn round1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

// ----------------------------------------------------------------------------
// Slot geometry: app grid → web pitch
// ----------------------------------------------------------------------------

/// Maps an app formation slot (lateral `x`, depth `y`, both 0..100) onto the 105 × 68 web pitch.
///
/// Depth is a least-squares fit between the app's and the web's 4-3-3/4-2-3-1 slot depths; the
/// lateral axis is compressed around the centre line (web slots span roughly y 12..56). The
/// goalkeeper sits on the web's fixed x = 8.
pub fn web_slot_xy(slot: &FormationSlot) -> (f32, f32) {
    let x = if slot.code == "GK" { 8.0 } else { 2.4 + 0.983 * slot.y };
    let y = PITCH_CY + (slot.x - 50.0) * 0.6;
    (x, y)
}

/// A player position on the 105 × 68 pitch, resolved from slot + role + team instructions.
#[derive(Debug, Clone)]
pub struct ResolvedPlayer {
    pub code: &'static str,
    pub group: PosGroup,
    pub role: &'static Role,
    pub x: f32,
    pub y: f32,
}

struct SlotCtx<'a> {
    code: &'static str,
    group: PosGroup,
    /// Base position on the web pitch.
    bx: f32,
    by: f32,
    role: &'static Role,
    asg: Option<&'a SlotAssignment>,
}

impl SlotCtx<'_> {
    fn has_pi(&self, name: &str) -> bool {
        self.asg.is_some_and(|a| a.pis.iter().any(|p| p == name))
    }

    fn side(&self) -> f32 {
        if self.by < PITCH_CY - 2.0 {
            -1.0
        } else if self.by > PITCH_CY + 2.0 {
            1.0
        } else {
            0.0
        }
    }
}

fn slot_ctxs(t: &Tactic, phase: Phase) -> Vec<SlotCtx<'_>> {
    let ip = phase == Phase::Ip;
    let form = if ip { &t.ip_form } else { &t.oop_form };
    let slots = formation_slots(form).unwrap_or(&FORMATIONS[0].slots);
    slots
        .iter()
        .filter_map(|s| {
            let group = group_of(s.code);
            let asg = t
                .slots
                .iter()
                .find(|a| (if ip { &a.ip_code } else { &a.oop_code }) == s.code);
            let role = asg
                .and_then(|a| role_by_id(if ip { &a.ip } else { &a.oop }))
                .filter(|r| r.phase == phase)
                .or_else(|| role_by_id(default_role(group, phase)))?;
            let (bx, by) = web_slot_xy(s);
            Some(SlotCtx { code: s.code, group, bx, by, role, asg })
        })
        .collect()
}

/// Team-instruction option index clamped to the option count (web `getTi`).
fn ti(t: &Tactic, key: &str) -> i32 {
    let max = ti_by_key(key).map_or(0, |d| d.opts.len().saturating_sub(1));
    ti_val(t, key).min(max) as i32
}

/// `(line, width)` mentality shifts, −0.9..+0.9 and −0.6..+0.6 in steps of 0.3 / 0.2.
fn mentality_shifts(t: &Tactic) -> (f32, f32) {
    let d = t.ment.index() as f32 - 3.0;
    (d * 0.3, d * 0.2)
}

fn defensive_line_x(t: &Tactic) -> f32 {
    const BASE: [f32; 5] = [22.0, 28.0, 34.0, 40.0, 46.0];
    let beh = match ti(t, "dl_behaviour") {
        0 => -2.5,
        2 => 2.5,
        _ => 0.0,
    };
    let x = BASE[ti(t, "dline") as usize] + beh + mentality_shifts(t).0 * 3.5;
    round1(x.clamp(16.0, 54.0))
}

fn line_of_engagement_x(t: &Tactic) -> f32 {
    const BASE: [f32; 3] = [40.0, 56.0, 72.0];
    let short_gk = if ti(t, "short_gk") == 1 { 3.0 } else { 0.0 };
    let x = BASE[ti(t, "loe") as usize] + mentality_shifts(t).0 * 4.0 + short_gk;
    round1(x.max(defensive_line_x(t) + 12.0).clamp(34.0, 84.0))
}

/// Symmetric compression around the centre line: linear to ±18, then tanh towards ±28.4.
fn soft_sym(dy: f32) -> f32 {
    const LINEAR_CUT: f32 = 18.0;
    const LIMIT: f32 = 28.4;
    let abs = dy.abs();
    if abs <= LINEAR_CUT {
        return dy;
    }
    let compressed = LINEAR_CUT + (LIMIT - LINEAR_CUT) * ((abs - LINEAR_CUT) / 11.5).tanh();
    compressed.copysign(dy)
}

/// Smooth clamp along the pitch length.
fn soft_x(x: f32) -> f32 {
    let low_soft = SAFE_X_MIN + 0.5 + 5.0;
    let high_soft = SAFE_X_MAX - 0.5 - 5.0;
    if x < low_soft {
        low_soft - 5.0 * ((low_soft - x) / 8.0).tanh()
    } else if x > high_soft {
        high_soft + 5.0 * ((x - high_soft) / 8.0).tanh()
    } else {
        x
    }
}

fn clamp_playable(x: f32, y: f32) -> (f32, f32) {
    (
        round1(x.clamp(SAFE_X_MIN, SAFE_X_MAX)),
        round1(y.clamp(SAFE_Y_MIN, SAFE_Y_MAX)),
    )
}

/// Resolves every slot of the IP or OOP formation to a pitch position (web
/// `resolveTacticPositions` without a ball zone). Player instructions come from the same
/// [`SlotAssignment`] for both phases.
pub fn resolve_positions(t: &Tactic, phase: Phase) -> Vec<ResolvedPlayer> {
    let ctxs = slot_ctxs(t, phase);
    let (line_shift, width_shift) = mentality_shifts(t);
    let width_ti = (ti(t, "width") - 2) as f32;
    let buildup = ti(t, "buildup");
    let support_runs = ti(t, "support_runs");
    let progress = ti(t, "progress");
    let patience = ti(t, "patience");
    let att_trans = ti(t, "att_trans");
    let def_trans = ti(t, "def_trans");
    let trigger = (ti(t, "trigger") - 2) as f32;
    let press_trap = ti(t, "press_trap");
    let cross_eng = ti(t, "cross_eng");
    let def_line_x = defensive_line_x(t);
    let loe_x = line_of_engagement_x(t);

    let has_half_back = phase == Phase::Ip && ctxs.iter().any(|c| c.role.id == "hb");
    let ifb_side = if phase == Phase::Ip {
        ctxs.iter().find(|c| c.role.id == "ifb").map_or(0.0, SlotCtx::side)
    } else {
        0.0
    };
    let has_ddm = phase == Phase::Oop && ctxs.iter().any(|c| c.role.id == "ddm");

    let (min_out_x, max_out_x) = ctxs
        .iter()
        .filter(|c| c.group != PosGroup::Gk)
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), c| {
            (lo.min(c.bx), hi.max(c.bx))
        });

    ctxs.iter()
        .map(|c| {
            let prof = role_profile(c.role.id);
            let side = c.side();
            let g = c.group;
            let is_full_back_line = matches!(g, PosGroup::DLr | PosGroup::WbLr);
            let is_att_line = matches!(g, PosGroup::St | PosGroup::Amc | PosGroup::AmLr);

            let (x, y) = if g == PosGroup::Gk {
                let mut gx = c.bx + prof.depth * 6.0;
                if phase == Phase::Ip {
                    if buildup == 0 {
                        gx += 2.0;
                    }
                    if buildup == 2 {
                        gx -= 1.2;
                    }
                } else {
                    gx += (def_line_x - 34.0) * 0.22;
                }
                clamp_playable(gx, PITCH_CY)
            } else if phase == Phase::Ip {
                let mut x = c.bx;
                let mut dy = c.by - PITCH_CY;
                x += line_shift * 5.2;
                x += prof.depth * 6.8;
                x -= prof.drop_deep * 4.5;
                x += prof.overlap * 3.8;
                x += prof.line_run * 2.8;
                x += prof.late_box * 2.2;
                x -= (prof.hold_pos - 0.55).max(0.0) * 2.8;

                match c.role.id {
                    "hb" => {
                        x = x.min(24.5 + line_shift * 3.0);
                        dy = 0.0;
                    }
                    "ifb" => {
                        x = x.min(25.0 + line_shift * 3.5);
                        dy = side * 14.5;
                    }
                    "acb" => {
                        x += 8.5;
                        dy *= 0.65;
                    }
                    "ocb" => {
                        x += 6.5;
                        dy += side * 5.5;
                    }
                    "iwb" | "pwb" => dy = side * 7.5,
                    _ => {
                        if side != 0.0 {
                            dy -= side * prof.invert * 10.5;
                            dy += side * prof.width * 2.8;
                        }
                    }
                }

                if has_half_back && g == PosGroup::Dc && side != 0.0 {
                    dy += side * 3.5;
                } else if ifb_side != 0.0 && g == PosGroup::Dc && side != 0.0 {
                    dy = if side == ifb_side { side * 1.5 } else { side * 12.5 };
                }

                // Team instructions (IP)
                if buildup == 0 {
                    if matches!(g, PosGroup::Dc | PosGroup::Dm) {
                        x -= 2.2;
                    }
                    if g == PosGroup::Dc && side != 0.0 {
                        dy += side * 2.2;
                    }
                } else if buildup == 2 && is_att_line {
                    x += 2.5;
                }

                let wide_back = is_full_back_line;
                let wide_mid = matches!(g, PosGroup::AmLr | PosGroup::MLr);
                if support_runs == 2 {
                    if wide_back {
                        x += 3.2;
                        dy += side * 2.0;
                    }
                    if wide_mid {
                        dy -= side * 2.5;
                    }
                } else if support_runs == 0 {
                    if wide_back {
                        x += 2.2;
                        dy -= side * 3.0;
                    }
                    if wide_mid {
                        dy += side * 2.0;
                    }
                }

                if progress == 0 {
                    dy -= 1.8;
                } else if progress == 3 {
                    dy += 1.8;
                } else if progress == 2 {
                    dy *= 0.92;
                }

                if patience == 2 && is_att_line {
                    x += 1.8;
                }
                if att_trans == 2 && matches!(g, PosGroup::St | PosGroup::AmLr) {
                    x += 2.0;
                }

                // Player instructions (IP)
                if c.has_pi("Get further forward") {
                    x += 5.2;
                }
                if c.has_pi("Hold position") {
                    x -= 4.8;
                }
                if c.has_pi("Arrive Late") {
                    x -= 1.8;
                }
                if c.has_pi("Attack the Defensive Line") {
                    x += 4.2;
                }
                if c.has_pi("Move into channels") {
                    x += 2.6;
                    dy += if side != 0.0 { side } else { 1.0 } * 3.2;
                }
                if c.has_pi("Stay wider") {
                    dy += side * 3.8;
                }
                if c.has_pi("Sit narrower") {
                    dy -= side * 4.6;
                }
                if c.has_pi("Target Near Post") {
                    x += 2.2;
                    dy -= 2.2;
                }
                if c.has_pi("Target Centre") {
                    x += 2.2;
                    dy *= 0.55;
                }
                if c.has_pi("Target Far Post") {
                    x += 2.2;
                    dy += 2.4;
                }

                let width_scale = 1.0 + width_ti * 0.115 + width_shift * 0.06;
                clamp_playable(soft_x(x), PITCH_CY + soft_sym(dy * width_scale))
            } else {
                let t_norm = (c.bx - min_out_x) / (max_out_x - min_out_x).max(1.0);
                let mut x = def_line_x + t_norm * (loe_x - def_line_x);
                let mut dy = c.by - PITCH_CY;

                x += prof.depth * 5.5;
                x -= prof.drop_deep * 5.5;
                x += trigger * 1.4;
                if def_trans == 2 {
                    x += 2.2;
                } else if def_trans == 0 {
                    x -= 2.2;
                }

                if c.role.has_tag(RoleTag::Out) {
                    x = x.max(loe_x + 7.0);
                }
                if c.role.id == "ddm" {
                    x = def_line_x + 0.5;
                    dy = 0.0;
                }
                if has_ddm && g == PosGroup::Dc && side != 0.0 {
                    dy += side * 2.5;
                }

                if press_trap == 0 {
                    if matches!(g, PosGroup::MLr | PosGroup::AmLr | PosGroup::DLr) {
                        dy += side * 2.4;
                    }
                } else if press_trap == 2 {
                    if matches!(g, PosGroup::Mc | PosGroup::Dm | PosGroup::Amc) {
                        dy *= 0.85;
                    } else if is_full_back_line {
                        dy += side * 1.8;
                    }
                }

                if cross_eng == 0 && is_full_back_line {
                    dy -= side * 3.2;
                } else if cross_eng == 2 && is_full_back_line {
                    dy += side * 2.8;
                }

                if side != 0.0 {
                    dy += side * prof.width * 2.0;
                    dy -= side * prof.invert * 5.5;
                }

                if c.has_pi("Press more") {
                    x += 3.0;
                }
                if c.has_pi("Press less") {
                    x -= 3.0;
                }

                dy *= 0.88;
                clamp_playable(soft_x(x), PITCH_CY + soft_sym(dy))
            };

            ResolvedPlayer { code: c.code, group: g, role: c.role, x, y }
        })
        .collect()
}

// ----------------------------------------------------------------------------
// Gaussian reach model
// ----------------------------------------------------------------------------

struct ReachPoint {
    x: f32,
    y: f32,
    sigma: f32,
    weight: f32,
    label: String,
}

fn reach_points(positions: &[ResolvedPlayer], phase: Phase) -> Vec<ReachPoint> {
    let mut pts = Vec::new();
    for pos in positions {
        let role = pos.role;
        let p = role_profile(role.id);
        let (x, y) = (pos.x, pos.y);
        let label = format!("{} ({})", pos.code, role.ab);
        let mut push = |x: f32, y: f32, sigma: f32, weight: f32| {
            pts.push(ReachPoint { x, y, sigma, weight, label: label.clone() });
        };

        if pos.group == PosGroup::Gk {
            let sigma = if role.id == "swk" || role.id == "bpgk" { 11.5 } else { 9.0 };
            push(x, y, sigma, 0.95);
            continue;
        }

        let base_sigma = 10.2
            + p.roam * 2.4
            + if phase == Phase::Oop { p.press * 1.8 } else { p.line_run * 1.4 };
        push(x, y, base_sigma, 1.0);

        if phase == Phase::Ip {
            if p.late_box >= 0.65 || p.line_run >= 0.75 {
                let dy = if y < 34.0 {
                    2.5
                } else if y > 34.0 {
                    -2.5
                } else {
                    0.0
                };
                push((x + 11.0).clamp(8.0, 98.0), (y + dy).clamp(7.0, 61.0), 9.5, 0.55);
            }
            if p.overlap >= 0.7 {
                let side = if y < 34.0 { -1.0 } else { 1.0 };
                push(
                    (x + 14.0).clamp(10.0, 96.0),
                    (34.0_f32 + side * 26.0).clamp(7.0, 61.0),
                    9.0,
                    0.55,
                );
            }
            if p.drop_deep >= 0.7 {
                push((x - 11.0).clamp(12.0, 92.0), y, 9.2, 0.5);
            }
        } else {
            if p.press >= 0.8 {
                push((x + 8.0).clamp(12.0, 94.0), y, 9.0, 0.48);
            }
            if role.has_tag(RoleTag::Cw) {
                let side = if y < 34.0 {
                    -1.0
                } else if y > 34.0 {
                    1.0
                } else {
                    0.0
                };
                if side != 0.0 {
                    push(x, (34.0_f32 + side * 24.0).clamp(8.0, 60.0), 9.5, 0.55);
                }
            }
        }
    }
    pts
}

fn build_cells(sets: &[(Vec<ReachPoint>, f32)]) -> Vec<ZoneCell> {
    let col_w = PITCH_LENGTH / COLS as f32;
    let row_h = PITCH_WIDTH / ROWS as f32;
    let mut cells = Vec::with_capacity(COLS * ROWS);
    for col in 0..COLS {
        let x0 = round1(col as f32 * col_w);
        let x1 = round1((col + 1) as f32 * col_w);
        let cx = (x0 + x1) / 2.0;
        for row in 0..ROWS {
            let y0 = round1(row as f32 * row_h);
            let y1 = round1((row + 1) as f32 * row_h);
            let cy = (y0 + y1) / 2.0;

            let mut total = 0.0_f32;
            let mut contrib: BTreeMap<&str, f32> = BTreeMap::new();
            for (pts, set_w) in sets {
                for pt in pts {
                    let d = (cx - pt.x).hypot(cy - pt.y);
                    let g = pt.weight * (-(d * d) / (2.0 * pt.sigma * pt.sigma)).exp();
                    total += g * set_w;
                    if g >= 0.3 {
                        let e = contrib.entry(pt.label.as_str()).or_insert(0.0);
                        *e = e.max(g);
                    }
                }
            }

            let score = (total * 44.0).clamp(0.0, 100.0).round() as u8;
            let heavy = contrib.values().filter(|&&v| v >= 0.58).count();
            let mut ordered: Vec<(&str, f32)> = contrib.into_iter().collect();
            // BTreeMap order is already label-ascending; the stable sort keeps it as the tiebreak.
            ordered.sort_by(|a, b| b.1.total_cmp(&a.1));
            cells.push(ZoneCell {
                col,
                row,
                band: band_of(col),
                x0,
                x1,
                y0,
                y1,
                score,
                status: classify_zone(score, heavy),
                contributors: ordered.into_iter().map(|(l, _)| l.to_string()).collect(),
            });
        }
    }
    cells
}

fn grade_band(cells: &[ZoneCell], band: ZoneBand) -> u8 {
    let (sum, n) = cells
        .iter()
        .filter(|c| c.band == band)
        .fold((0.0_f32, 0usize), |(s, n), c| (s + cell_quality(c.status), n + 1));
    (sum / n.max(1) as f32).clamp(0.0, 100.0).round() as u8
}

// ----------------------------------------------------------------------------
// Role-swap suggestions
// ----------------------------------------------------------------------------

struct SwapBuilder<'a> {
    t: &'a Tactic,
    swaps: Vec<ZoneRoleSwap>,
}

impl SwapBuilder<'_> {
    fn try_add(
        &mut self,
        phase: Phase,
        slot: &str,
        suggested: &'static str,
        zone: (usize, usize),
        severity: Severity,
        reason: (&'static str, &'static str),
    ) {
        let ip = phase == Phase::Ip;
        let form = if ip { &self.t.ip_form } else { &self.t.oop_form };
        let Some(meta) = slot_info(form, slot) else {
            return;
        };
        if !roles_for(meta.group, phase, Some(slot), meta.wide_cb)
            .iter()
            .any(|r| r.id == suggested)
        {
            return;
        }
        let asg = self
            .t
            .slots
            .iter()
            .find(|a| (if ip { &a.ip_code } else { &a.oop_code }) == slot);
        let current = asg
            .map(|a| if ip { a.ip.as_str() } else { a.oop.as_str() })
            .filter(|r| !r.is_empty())
            .unwrap_or_else(|| default_role(meta.group, phase));
        if current == suggested {
            return;
        }
        if self.swaps.iter().any(|s| {
            s.phase == phase && s.slot == slot && s.suggested_role == suggested
        }) {
            return;
        }
        self.swaps.push(ZoneRoleSwap {
            severity,
            zone,
            phase,
            slot: slot.to_string(),
            current_role: current.to_string(),
            suggested_role: suggested,
            reason,
        });
    }
}

fn build_swaps(
    t: &Tactic,
    phase: CoveragePhase,
    cells: &[ZoneCell],
    ip_pos: &[ResolvedPlayer],
    oop_pos: &[ResolvedPlayer],
) -> Vec<ZoneRoleSwap> {
    use Severity::{Info as Tip, Warn};
    let mut b = SwapBuilder { t, swaps: Vec::new() };
    let at = |col: usize, row: usize| &cells[col * ROWS + row];
    let is_gap = |c: &ZoneCell| c.status == ZoneStatus::Gap;
    let is_thin = |c: &ZoneCell| matches!(c.status, ZoneStatus::Gap | ZoneStatus::Light);

    if matches!(phase, CoveragePhase::Ip | CoveragePhase::Combined) {
        // Left wing gap (cols 4–5, row 0)
        if is_gap(at(4, 0)) || is_gap(at(5, 0)) {
            let (z_final, z_att) = ((5, 0), (4, 0));
            b.try_add(Phase::Ip, "DL", "wb_ip", z_final, Warn, (
                "Avance o DL como ala (Wing-Back) para segurar a largura na esquerda.",
                "Push DL forward as a Wing-Back to hold left touchline width.",
            ));
            b.try_add(Phase::Ip, "WBL", "awb", z_final, Warn, (
                "Suba o WBL para Advanced Wing-Back para esticar o flanco esquerdo.",
                "Upgrade WBL to Advanced Wing-Back to stretch the left flank.",
            ));
            b.try_add(Phase::Ip, "AML", "w_ip", z_final, Tip, (
                "Passe o AML a Winger de linha para ocupar o flanco esquerdo vazio.",
                "Switch AML to a touchline Winger to occupy the empty left flank.",
            ));
            b.try_add(Phase::Ip, "MCL", "wcm", z_att, Tip, (
                "Use um Wide Central Midfielder à esquerda para derivar para a ala vazia.",
                "Use a Wide Central Midfielder on the left to drift into the vacant wing.",
            ));
        }

        // Right wing gap (cols 4–5, row 4)
        if is_gap(at(4, 4)) || is_gap(at(5, 4)) {
            let (z_final, z_att) = ((5, 4), (4, 4));
            b.try_add(Phase::Ip, "DR", "wb_ip", z_final, Warn, (
                "Avance o DR como ala (Wing-Back) para segurar a largura na direita.",
                "Push DR forward as a Wing-Back to hold right touchline width.",
            ));
            b.try_add(Phase::Ip, "WBR", "awb", z_final, Warn, (
                "Suba o WBR para Advanced Wing-Back para esticar o flanco direito.",
                "Upgrade WBR to Advanced Wing-Back to stretch the right flank.",
            ));
            b.try_add(Phase::Ip, "AMR", "w_ip", z_final, Tip, (
                "Passe o AMR a Winger de linha para ocupar o flanco direito vazio.",
                "Switch AMR to a touchline Winger to occupy the empty right flank.",
            ));
            b.try_add(Phase::Ip, "MCR", "wcm", z_att, Tip, (
                "Use um Wide Central Midfielder à direita para derivar para a ala vazia.",
                "Use a Wide Central Midfielder on the right to drift into the vacant wing.",
            ));
        }

        // Opposition box, central
        let opp_box = at(6, 2);
        if is_thin(opp_box) {
            let z = (6, 2);
            if let Some(st) = ip_pos.iter().find(|p| p.group == PosGroup::St) {
                if st.role.id == "f9" || st.role.id == "dlf" {
                    b.try_add(Phase::Ip, st.code, "cf_ip", z, Warn, (
                        "Passe o avançado que recua a Centre Forward para fixar a área.",
                        "Switch the dropping striker to Centre Forward to anchor the box.",
                    ));
                }
            }
            b.try_add(Phase::Ip, "AMC", "ss", z, Tip, (
                "Passe o AMC a Second Striker para atacar a marca de penálti.",
                "Turn AMC into a Second Striker to crash the penalty spot.",
            ));
            b.try_add(Phase::Ip, "MCL", "chm", z, Tip, (
                "Use um Channel Midfielder para somar corridas verticais à área.",
                "Use a Channel Midfielder to add aggressive vertical box runs.",
            ));
            b.try_add(Phase::Ip, "MCR", "b2b", z, Tip, (
                "Use um Box-To-Box Midfielder para chegar tarde à área.",
                "Use a Box-To-Box Midfielder to arrive late in the penalty area.",
            ));
        }

        // Defensive midfield, central
        if is_thin(at(2, 2)) {
            let z = (2, 2);
            b.try_add(Phase::Ip, "DM", "dm_ip", z, Warn, (
                "Fixe o DM como Defensive Midfielder de contenção para travar a defesa central.",
                "Anchor DM as a holding Defensive Midfielder to lock central rest-defence.",
            ));
            b.try_add(Phase::Ip, "DML", "dm_ip", z, Warn, (
                "Fixe o DML como Defensive Midfielder de contenção para proteger a Zona 14.",
                "Anchor DML as a holding Defensive Midfielder to shield Zone 14.",
            ));
            b.try_add(Phase::Ip, "DL", "iwb", z, Tip, (
                "Inverta o DL como Inside Wing-Back para somar um corpo no meio-campo defensivo.",
                "Invert DL as an Inside Wing-Back to add a body in defensive midfield.",
            ));
            b.try_add(Phase::Ip, "DR", "iwb", z, Tip, (
                "Inverta o DR como Inside Wing-Back para reforçar a construção central.",
                "Invert DR as an Inside Wing-Back to reinforce central build-up.",
            ));
        }

        // Crowded central / half-space resolution
        for c in cells {
            if c.status != ZoneStatus::Crowded || !(1..=3).contains(&c.row) {
                continue;
            }
            let z = (c.col, c.row);
            match c.row {
                1 => {
                    b.try_add(Phase::Ip, "AML", "w_ip", z, Tip, (
                        "Abra o AML a Winger de linha para descongestionar o meio-espaço esquerdo.",
                        "Widen AML to a touchline Winger to decongest the left half-space.",
                    ));
                    b.try_add(Phase::Ip, "DL", "ifb", z, Tip, (
                        "Feche o DL num papel de Inside Full-Back para limpar o meio-campo esquerdo.",
                        "Tuck DL into an Inside Full-Back role to declutter left midfield.",
                    ));
                }
                3 => {
                    b.try_add(Phase::Ip, "AMR", "w_ip", z, Tip, (
                        "Abra o AMR a Winger de linha para descongestionar o meio-espaço direito.",
                        "Widen AMR to a touchline Winger to decongest the right half-space.",
                    ));
                    b.try_add(Phase::Ip, "DR", "ifb", z, Tip, (
                        "Feche o DR num papel de Inside Full-Back para limpar o meio-campo direito.",
                        "Tuck DR into an Inside Full-Back role to declutter right midfield.",
                    ));
                }
                _ => {
                    b.try_add(Phase::Ip, "MCL", "wcm", z, Tip, (
                        "Abra o MCL como Wide Central Midfielder para aliviar o congestionamento central.",
                        "Pull MCL wider as a Wide Central Midfielder to relieve central congestion.",
                    ));
                }
            }
        }
    }

    if matches!(phase, CoveragePhase::Oop | CoveragePhase::Combined) {
        let def_mid = at(2, 2);
        if is_thin(def_mid) {
            let z = (2, 2);
            b.try_add(Phase::Oop, "DM", "sdm", z, Warn, (
                "Use um Screening DM para proteger a Zona 14 sem bola.",
                "Use a Screening DM to protect Zone 14 out of possession.",
            ));
            b.try_add(Phase::Oop, "MCL", "scm", z, Tip, (
                "Use um Screening CM para manter fechadas as linhas de passe centrais.",
                "Use a Screening CM to keep central passing lanes closed.",
            ));
            b.try_add(Phase::Oop, "AMC", "tam", z, Tip, (
                "Use um Tracking AM para recuar ao meio-campo e selar o centro.",
                "Use a Tracking AM to drop into midfield and seal the centre.",
            ));
        }

        if is_thin(at(1, 0)) {
            let z = (1, 0);
            b.try_add(Phase::Oop, "ML", "twm", z, Warn, (
                "Atribua um Tracking Wide Midfielder à esquerda para proteger o flanco.",
                "Assign Tracking Wide Midfielder on the left to protect the flank.",
            ));
            b.try_add(Phase::Oop, "AML", "tw", z, Tip, (
                "Atribua um Tracking Winger à esquerda para acompanhar os laterais adversários.",
                "Assign Tracking Winger on the left to track opposing full-backs.",
            ));
            b.try_add(Phase::Oop, "MCL", "wccm", z, Tip, (
                "Use um Wide Covering CM para cobrir o corredor defensivo esquerdo.",
                "Use a Wide Covering CM to cover the left defensive channel.",
            ));
        }

        if is_thin(at(1, 4)) {
            let z = (1, 4);
            b.try_add(Phase::Oop, "MR", "twm", z, Warn, (
                "Atribua um Tracking Wide Midfielder à direita para proteger o flanco.",
                "Assign Tracking Wide Midfielder on the right to protect the flank.",
            ));
            b.try_add(Phase::Oop, "AMR", "tw", z, Tip, (
                "Atribua um Tracking Winger à direita para acompanhar os laterais adversários.",
                "Assign Tracking Winger on the right to track opposing full-backs.",
            ));
            b.try_add(Phase::Oop, "MCR", "wccm", z, Tip, (
                "Use um Wide Covering CM para cobrir o corredor defensivo direito.",
                "Use a Wide Covering CM to cover the right defensive channel.",
            ));
        }

        // High line without a sweeper keeper
        let gk_oop = oop_pos.iter().find(|p| p.group == PosGroup::Gk);
        if ti(t, "dline") >= 3 && gk_oop.is_some_and(|g| g.role.id != "swk") {
            b.try_add(Phase::Oop, "GK", "swk", (1, 2), Warn, (
                "Passe o GK a Sweeper Keeper para cobrir o espaço atrás da linha defensiva alta.",
                "Switch GK to Sweeper Keeper to cover space behind the high defensive line.",
            ));
        }
    }

    b.swaps.truncate(5);
    b.swaps
}

/// Computes the 7×5 zone coverage of `t` for `phase`.
pub fn compute_zone_coverage(t: &Tactic, phase: CoveragePhase) -> ZoneCoverageReport {
    let ip_pos = resolve_positions(t, Phase::Ip);
    let oop_pos = resolve_positions(t, Phase::Oop);
    let sets: Vec<(Vec<ReachPoint>, f32)> = match phase {
        CoveragePhase::Ip => vec![(reach_points(&ip_pos, Phase::Ip), 1.0)],
        CoveragePhase::Oop => vec![(reach_points(&oop_pos, Phase::Oop), 1.0)],
        CoveragePhase::Combined => vec![
            (reach_points(&ip_pos, Phase::Ip), 0.55),
            (reach_points(&oop_pos, Phase::Oop), 0.45),
        ],
    };
    let cells = build_cells(&sets);
    let band_grades = BandGrades {
        defense: grade_band(&cells, ZoneBand::Def),
        midfield: grade_band(&cells, ZoneBand::Mid),
        attack: grade_band(&cells, ZoneBand::Att),
    };
    let swaps = build_swaps(t, phase, &cells, &ip_pos, &oop_pos);
    ZoneCoverageReport { phase, cells, band_grades, swaps }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::hungarian::new_tactic;

    fn tactic(ip: &str, oop: &str) -> Tactic {
        new_tactic(ip, oop, Lang::En)
    }

    #[test]
    fn classification_boundaries() {
        assert_eq!(classify_zone(0, 0), ZoneStatus::Gap);
        assert_eq!(classify_zone(21, 0), ZoneStatus::Gap);
        assert_eq!(classify_zone(22, 0), ZoneStatus::Light);
        assert_eq!(classify_zone(41, 0), ZoneStatus::Light);
        assert_eq!(classify_zone(42, 0), ZoneStatus::Covered);
        assert_eq!(classify_zone(67, 0), ZoneStatus::Covered);
        assert_eq!(classify_zone(68, 0), ZoneStatus::Strong);
        assert_eq!(classify_zone(91, 0), ZoneStatus::Strong);
        assert_eq!(classify_zone(92, 0), ZoneStatus::Crowded);
        assert_eq!(classify_zone(100, 0), ZoneStatus::Crowded);
    }

    #[test]
    fn three_heavy_players_crowd_from_82() {
        assert_eq!(classify_zone(82, 3), ZoneStatus::Crowded);
        assert_eq!(classify_zone(81, 3), ZoneStatus::Strong);
        assert_eq!(classify_zone(82, 2), ZoneStatus::Strong);
        assert_eq!(classify_zone(60, 5), ZoneStatus::Covered);
    }

    #[test]
    fn report_has_35_cells_in_column_major_order() {
        let r = compute_zone_coverage(&tactic("4-4-2", "4-4-2"), CoveragePhase::Ip);
        assert_eq!(r.cells.len(), COLS * ROWS);
        for (i, c) in r.cells.iter().enumerate() {
            assert_eq!((c.col, c.row), (i / ROWS, i % ROWS));
            assert!(c.score <= 100);
        }
        assert_eq!(r.cell(3, 2).x0, 45.0);
        assert_eq!(r.cell(3, 2).x1, 60.0);
        assert_eq!(r.cell(6, 4).band, ZoneBand::Att);
        assert_eq!(r.cell(0, 0).band, ZoneBand::Def);
    }

    #[test]
    fn four_four_two_covers_central_midfield_where_a_front_four_does_not() {
        let flat = compute_zone_coverage(&tactic("4-4-2", "4-4-2"), CoveragePhase::Ip);
        for col in 2..=3 {
            for row in 1..=3 {
                let c = flat.cell(col, row);
                assert!(
                    c.status > ZoneStatus::Gap,
                    "4-4-2 IP zone ({col},{row}) is {:?} (score {})",
                    c.status,
                    c.score
                );
            }
        }
        assert!(flat.cell(4, 2).status > ZoneStatus::Gap);

        // 4-2-4 DM Wide pushes four players ahead of a double pivot: the attacking midfield
        // behind them is empty.
        let front_four =
            compute_zone_coverage(&tactic("4-2-4 DM Wide", "4-2-4 DM Wide"), CoveragePhase::Ip);
        assert_eq!(front_four.cell(4, 2).status, ZoneStatus::Gap);
        assert!(front_four.gaps().iter().any(|c| (c.col, c.row) == (4, 2)));
        assert!(
            front_four.band_grades.midfield < flat.band_grades.midfield,
            "front four midfield {} should grade below 4-4-2 {}",
            front_four.band_grades.midfield,
            flat.band_grades.midfield
        );
    }

    #[test]
    fn lone_striker_leaves_the_box_empty_while_a_front_four_fills_it() {
        let lone = compute_zone_coverage(&tactic("5-4-1", "5-4-1"), CoveragePhase::Ip);
        let four =
            compute_zone_coverage(&tactic("4-2-4 DM Wide", "4-2-4 DM Wide"), CoveragePhase::Ip);
        assert_eq!(lone.cell(6, 2).status, ZoneStatus::Gap);
        assert!(four.cell(6, 2).status >= ZoneStatus::Covered);
        assert!(lone.band_grades.attack < four.band_grades.attack);
    }

    #[test]
    fn flat_four_four_two_defending_asks_for_tracking_wide_midfielders() {
        let r = compute_zone_coverage(&tactic("4-4-2", "4-4-2"), CoveragePhase::Oop);
        assert_eq!(r.cell(1, 0).status, ZoneStatus::Light);
        let wide: Vec<_> = r
            .swaps
            .iter()
            .filter(|s| s.suggested_role == "twm")
            .map(|s| (s.slot.as_str(), s.severity, s.zone))
            .collect();
        assert_eq!(
            wide,
            vec![("ML", Severity::Warn, (1, 0)), ("MR", Severity::Warn, (1, 4))]
        );
        // An OOP-only report never carries IP suggestions.
        assert!(r.swaps.iter().all(|s| s.phase == Phase::Oop));
    }

    #[test]
    fn symmetric_formation_gives_mirrored_scores() {
        for phase in [CoveragePhase::Ip, CoveragePhase::Oop, CoveragePhase::Combined] {
            let r = compute_zone_coverage(&tactic("4-4-2", "4-4-2"), phase);
            for col in 0..COLS {
                for row in 0..ROWS / 2 {
                    let a = r.cell(col, row).score as i32;
                    let b = r.cell(col, ROWS - 1 - row).score as i32;
                    assert!(
                        (a - b).abs() <= 2,
                        "{phase:?} ({col},{row})={a} vs mirror {b} differ by more than rounding"
                    );
                }
            }
        }
    }

    #[test]
    fn output_is_deterministic() {
        let t = tactic("4-3-3 DM Wide", "4-1-4-1 DM Wide");
        let a = compute_zone_coverage(&t, CoveragePhase::Combined);
        let b = compute_zone_coverage(&t, CoveragePhase::Combined);
        assert_eq!(a, b);
    }

    #[test]
    fn combined_lies_between_ip_and_oop_extremes() {
        let t = tactic("4-3-3 DM Wide", "4-1-4-1 DM Wide");
        let ip = compute_zone_coverage(&t, CoveragePhase::Ip);
        let oop = compute_zone_coverage(&t, CoveragePhase::Oop);
        let both = compute_zone_coverage(&t, CoveragePhase::Combined);
        for i in 0..COLS * ROWS {
            let (a, b, c) = (ip.cells[i].score as i32, oop.cells[i].score as i32, both.cells[i].score as i32);
            // total = 0.55 * ip + 0.45 * oop before clamping to 100 and rounding
            assert!(c <= a.max(b) + 1, "cell {i}: combined {c} above max({a},{b})");
            assert!(c >= a.min(b) - 1 || a.min(b) == 100, "cell {i}: combined {c} below min({a},{b})");
        }
    }

    #[test]
    fn positions_stay_on_the_playable_pitch_for_every_formation() {
        for f in FORMATIONS.iter() {
            let t = tactic(f.name, f.name);
            for phase in [Phase::Ip, Phase::Oop] {
                let pos = resolve_positions(&t, phase);
                assert_eq!(pos.len(), 11, "{} {phase:?}", f.name);
                for p in pos {
                    assert!((SAFE_X_MIN..=SAFE_X_MAX).contains(&p.x), "{} {} x={}", f.name, p.code, p.x);
                    assert!((SAFE_Y_MIN..=SAFE_Y_MAX).contains(&p.y), "{} {} y={}", f.name, p.code, p.y);
                }
            }
        }
    }

    #[test]
    fn higher_defensive_line_pushes_the_oop_block_up() {
        let mut t = tactic("4-4-2", "4-4-2");
        t.ti.insert("dline".into(), 0);
        let low = resolve_positions(&t, Phase::Oop);
        t.ti.insert("dline".into(), 4);
        let high = resolve_positions(&t, Phase::Oop);
        for (l, h) in low.iter().zip(&high) {
            assert!(h.x >= l.x, "{} dropped when the line was raised", l.code);
        }
        assert!(high.iter().map(|p| p.x).sum::<f32>() > low.iter().map(|p| p.x).sum::<f32>());
    }

    #[test]
    fn swaps_only_suggest_roles_valid_for_the_slot() {
        for f in FORMATIONS.iter() {
            let t = tactic(f.name, f.name);
            let r = compute_zone_coverage(&t, CoveragePhase::Combined);
            assert!(r.swaps.len() <= 5);
            for s in &r.swaps {
                let form = if s.phase == Phase::Ip { &t.ip_form } else { &t.oop_form };
                let meta = slot_info(form, &s.slot).expect("slot exists");
                assert!(
                    roles_for(meta.group, s.phase, Some(&s.slot), meta.wide_cb)
                        .iter()
                        .any(|r| r.id == s.suggested_role),
                    "{}: {} not valid at {}",
                    f.name,
                    s.suggested_role,
                    s.slot
                );
                assert_ne!(s.current_role, s.suggested_role);
                assert!(matches!(s.severity, Severity::Warn | Severity::Info));
            }
        }
    }

    #[test]
    fn high_line_without_sweeper_keeper_suggests_one() {
        let mut t = tactic("4-4-2", "4-4-2");
        t.ti.insert("dline".into(), 4);
        let r = compute_zone_coverage(&t, CoveragePhase::Oop);
        assert!(r
            .swaps
            .iter()
            .any(|s| s.slot == "GK" && s.suggested_role == "swk" && s.severity == Severity::Warn));
        // Already a sweeper keeper: no suggestion.
        for a in &mut t.slots {
            if a.oop_code == "GK" {
                a.oop = "swk".into();
            }
        }
        let r = compute_zone_coverage(&t, CoveragePhase::Oop);
        assert!(!r.swaps.iter().any(|s| s.slot == "GK"));
    }

    #[test]
    fn audit_reports_coverage_only_as_warnings_or_tips() {
        use crate::engine::audit::audit_tactic;
        let t = tactic("4-4-2", "4-4-2");
        let en = audit_tactic(&t, &[], crate::types::FitMode::Pure, Lang::En);
        let cov: Vec<_> = en.findings.iter().filter(|f| f.title.starts_with("Coverage (")).collect();
        assert!(!cov.is_empty(), "4-4-2 has thin wings, so coverage tips are expected");
        for f in &cov {
            assert!(matches!(f.sev, Severity::Warn | Severity::Info), "{}", f.title);
            assert!(f.fix.as_deref().is_some_and(|s| !s.is_empty()), "{}", f.title);
        }
        let pt = audit_tactic(&t, &[], crate::types::FitMode::Pure, Lang::Pt);
        assert_eq!(
            pt.findings.iter().filter(|f| f.title.starts_with("Cobertura (")).count(),
            cov.len()
        );
    }

    #[test]
    fn labels_are_bilingual() {
        assert_eq!(zone_label(3, 2, Lang::En), "Centre Circle · Central");
        assert_eq!(zone_label(3, 2, Lang::Pt), "Círculo central · Centro");
        for c in 0..COLS {
            assert_ne!(col_label(c, Lang::Pt), col_label(c, Lang::En));
        }
    }
}
