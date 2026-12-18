use super::*;
use serde::{Deserialize, Serialize};

// ============================================================================
// Live Animated Pitch Simulation Types (Non-Bible 6-Phase Match Model)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SimPhase {
    Build = 0,
    Prog = 1,
    Final = 2,
    Loss = 3,
    Oop = 4,
    Win = 5,
}

impl SimPhase {
    pub const COUNT: usize = 6;
    pub const ALL: [SimPhase; Self::COUNT] = [
        Self::Build,
        Self::Prog,
        Self::Final,
        Self::Loss,
        Self::Oop,
        Self::Win,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(idx: usize) -> Self {
        Self::ALL[idx % Self::COUNT]
    }

    pub const fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Build, Lang::Pt) => "Construção",
            (Self::Build, Lang::En) => "Build-up",
            (Self::Prog, Lang::Pt) => "Progressão",
            (Self::Prog, Lang::En) => "Progression",
            (Self::Final, Lang::Pt) => "Último terço",
            (Self::Final, Lang::En) => "Final third",
            (Self::Loss, Lang::Pt) => "Perda da bola",
            (Self::Loss, Lang::En) => "Ball lost",
            (Self::Oop, Lang::Pt) => "Bloco sem bola",
            (Self::Oop, Lang::En) => "Out-of-possession block",
            (Self::Win, Lang::Pt) => "Recuperação",
            (Self::Win, Lang::En) => "Ball won",
        }
    }

    /// `"IP"`, `"OOP"`, or `"T"` (transition).
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Build | Self::Prog | Self::Final => "IP",
            Self::Oop => "OOP",
            Self::Loss | Self::Win => "T",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SimPoint {
    pub x: f32,
    pub y: f32,
}

impl SimPoint {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BallKind {
    #[default]
    Pass,
    Loft,
    Curve,
    Dribble,
    Shot,
    Opp,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BallPoint {
    pub x: f32,
    pub y: f32,
    pub kind: BallKind,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BallSample {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub kind: BallKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimArrowKind {
    Run,
    Press,
    Cover,
    Role,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimArrow {
    pub from: SimPoint,
    pub to: SimPoint,
    pub color: &'static str,
    pub kind: SimArrowKind,
    pub dim: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimZoneKind {
    Trap,
    Lane,
    Circle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SimZone {
    pub kind: SimZoneKind,
    pub x1: f32,
    pub x2: f32,
    pub y1: f32,
    pub y2: f32,
    pub cx: f32,
    pub cy: f32,
    pub r: f32,
    pub color: &'static str,
    pub stroke: &'static str,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SimLine {
    pub y: f32,
    pub color: &'static str,
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimOverlayKind {
    Gap,
    Behind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SimOverlay {
    pub kind: SimOverlayKind,
    pub y1: f32,
    pub y2: f32,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SimPlayer {
    pub idx: usize,
    pub slot: SlotAssignment,
    pub ip_role: &'static str,
    pub oop_role: &'static str,
    pub sg: i8,
    pub sgb: i8,
    pub pressing: bool,
    /// Position for each of the 6 `SimPhase`s indexed by `SimPhase::index()`.
    pub pos: [SimPoint; SimPhase::COUNT],
}

#[derive(Debug, Clone, PartialEq)]
pub struct SimModel {
    pub players: Vec<SimPlayer>,
    pub ball: [Vec<BallPoint>; SimPhase::COUNT],
    pub opp: [Vec<SimPoint>; SimPhase::COUNT],
    pub overlays: Vec<SimOverlay>,
    pub arrows: [Vec<SimArrow>; SimPhase::COUNT],
    pub zones: [Vec<SimZone>; SimPhase::COUNT],
    pub lines: [Vec<SimLine>; SimPhase::COUNT],
    pub d_line: f32,
    pub front: f32,
    pub bs: i8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhaseCaption {
    pub text: String,
    /// `(role_ab, slot_code, note_text)`
    pub notes: Vec<(String, String, String)>,
}

