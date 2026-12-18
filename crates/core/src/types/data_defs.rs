use super::*;

// ============================================================================
// Static Knowledge-Base Types (populated by Module A: `data`)
// ============================================================================

#[derive(Debug, Clone, Copy)]
pub struct AttrMeta {
    pub attr: Attr,
    pub pt: &'static str,
    pub en: &'static str,
    pub cat: AttrCat,
    pub aliases: &'static [&'static str],
}

/// Provenance of a role's key/preferred attribute lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttrSrc {
    /// Confirmed by public sources (SI / Sortitoutsi).
    Conf,
    /// Estimated.
    Est,
}

#[derive(Debug, Clone, Copy)]
pub struct Role {
    pub id: &'static str,
    pub ab: &'static str,
    pub name: &'static str,
    pub phase: Phase,
    pub groups: &'static [PosGroup],
    pub tags: &'static [RoleTag],
    pub key: &'static [Attr],
    pub pref: &'static [Attr],
    pub desc_pt: &'static str,
    pub tip_pt: &'static str,
    pub src: AttrSrc,
    pub wide_cb: bool,
    pub slot: Option<SlotConstraint>,
}

impl Role {
    #[inline]
    pub fn has_tag(&self, tag: RoleTag) -> bool {
        self.tags.contains(&tag)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FormationSlot {
    pub code: &'static str,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct Formation {
    pub name: &'static str,
    pub slots: [FormationSlot; 11],
}

/// Resolved metadata for one slot in a specific formation.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotMeta {
    pub code: String,
    pub x: f32,
    pub y: f32,
    pub group: PosGroup,
    pub side: Side,
    pub wide_cb: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct TiNeed {
    pub low: &'static [Attr],
    pub high: &'static [Attr],
}

#[derive(Debug, Clone, Copy)]
pub struct TeamInstructionDef {
    pub key: &'static str,
    pub name: &'static str,
    pub phase: Phase,
    pub area_pt: &'static str,
    pub opts: &'static [&'static str],
    pub def: usize,
    pub cx: f32,
    pub fm27: bool,
    pub unconf: bool,
    pub desc_pt: &'static str,
    pub pro_pt: &'static str,
    pub con_pt: &'static str,
    pub need: Option<TiNeed>,
}

#[derive(Debug, Clone, Copy)]
pub struct PlayerInstructionDef {
    pub name: &'static str,
    pub group_pt: &'static str,
    pub desc_pt: &'static str,
    pub tip_pt: &'static str,
    pub fm27: bool,
}

/// One instruction a Tactical Tweak moves, as FM27's tweak card lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TweakMove {
    /// Team instruction `key` set to option index.
    Set(&'static str, usize),
    /// Team instruction `key` one step up.
    Up(&'static str),
    /// Team instruction `key` one step down.
    Down(&'static str),
    Mentality(Mentality),
    /// Listed on the card but not modelled by the app (player instructions, unmodelled options).
    Note {
        en: &'static str,
        pt: &'static str,
    },
}

/// One FM27 Tactical Tweak (team or individual) with the game's EN and PT names.
#[derive(Debug, Clone, Copy)]
pub struct TacticalTweakDef {
    pub name: &'static str,
    pub name_pt: &'static str,
    pub individual: bool,
    pub moves: &'static [TweakMove],
    pub desc_pt: &'static str,
    pub when_pt: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct Template {
    pub id: &'static str,
    pub name_pt: &'static str,
    pub ip: &'static str,
    pub oop: &'static str,
    pub ment: Mentality,
    pub style: &'static str,
    pub desc_pt: &'static str,
    /// `(ip_code, ip_role_id, oop_role_id)`
    pub roles: &'static [(&'static str, &'static str, &'static str)],
    /// `(ti_key, option_index)`
    pub ti: &'static [(&'static str, usize)],
}

#[derive(Debug, Clone, Copy)]
pub struct StyleProfile {
    pub id: &'static str,
    pub name_pt: &'static str,
    pub attrs: &'static [Attr],
}

#[derive(Debug, Clone, Copy)]
pub struct TrainingAreaDef {
    pub key: &'static str,
    pub name: &'static str,
    pub session_pt: &'static str,
    /// Team-instruction keys this area trains; empty for the two shape areas (formations).
    pub ti_keys: &'static [&'static str],
}

#[derive(Debug, Clone, Copy)]
pub struct FmSection {
    pub title: &'static str,
    pub keys: &'static [&'static str],
}

