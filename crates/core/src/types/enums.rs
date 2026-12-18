use serde::{Deserialize, Serialize};

// ============================================================================
// Core Enums
// ============================================================================

/// Active UI / report language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    En,
    Pt,
}

impl Lang {
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Pt => "pt",
        }
    }

    pub const fn locale(self) -> &'static str {
        match self {
            Self::En => "en-GB",
            Self::Pt => "pt-PT",
        }
    }

    pub const fn toggle(self) -> Self {
        match self {
            Self::Pt => Self::En,
            Self::En => Self::Pt,
        }
    }

    #[inline]
    pub const fn pick<'a>(self, pt: &'a str, en: &'a str) -> &'a str {
        match self {
            Self::Pt => pt,
            Self::En => en,
        }
    }
}

/// Attribute group in FM (Technical, Mental, Physical, Goalkeeping).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AttrCat {
    #[serde(rename = "T")]
    Technical,
    #[serde(rename = "M")]
    Mental,
    #[serde(rename = "F")]
    Physical,
    #[serde(rename = "G")]
    Goalkeeping,
}

/// All 47 visible FM player attributes (14 technical, 14 mental, 8 physical, 11 GK).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Attr {
    // Technical (0..14)
    Cor,
    Cro,
    Dri,
    Fin,
    Fir,
    Fre,
    Hea,
    Lon,
    Lth,
    Mar,
    Pas,
    Pen,
    Tck,
    Tec,
    // Mental (14..28)
    Agg,
    Ant,
    Bra,
    Cmp,
    Cnt,
    Dec,
    Det,
    Fla,
    Ldr,
    Otb,
    Pos,
    Tea,
    Vis,
    Wor,
    // Physical (28..36)
    Acc,
    Agi,
    Bal,
    Jum,
    Nat,
    Pac,
    Sta,
    Str,
    // Goalkeeping (36..47)
    Aer,
    Cmd,
    Com,
    Ecc,
    Han,
    Kic,
    Ovo,
    Pun,
    Ref,
    Tro,
    Thr,
}

impl Attr {
    pub const COUNT: usize = 47;

    pub const ALL: [Attr; Self::COUNT] = [
        // Technical
        Self::Cor,
        Self::Cro,
        Self::Dri,
        Self::Fin,
        Self::Fir,
        Self::Fre,
        Self::Hea,
        Self::Lon,
        Self::Lth,
        Self::Mar,
        Self::Pas,
        Self::Pen,
        Self::Tck,
        Self::Tec,
        // Mental
        Self::Agg,
        Self::Ant,
        Self::Bra,
        Self::Cmp,
        Self::Cnt,
        Self::Dec,
        Self::Det,
        Self::Fla,
        Self::Ldr,
        Self::Otb,
        Self::Pos,
        Self::Tea,
        Self::Vis,
        Self::Wor,
        // Physical
        Self::Acc,
        Self::Agi,
        Self::Bal,
        Self::Jum,
        Self::Nat,
        Self::Pac,
        Self::Sta,
        Self::Str,
        // Goalkeeping
        Self::Aer,
        Self::Cmd,
        Self::Com,
        Self::Ecc,
        Self::Han,
        Self::Kic,
        Self::Ovo,
        Self::Pun,
        Self::Ref,
        Self::Tro,
        Self::Thr,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(idx: usize) -> Option<Self> {
        if idx < Self::COUNT {
            Some(Self::ALL[idx])
        } else {
            None
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Cor => "cor",
            Self::Cro => "cro",
            Self::Dri => "dri",
            Self::Fin => "fin",
            Self::Fir => "fir",
            Self::Fre => "fre",
            Self::Hea => "hea",
            Self::Lon => "lon",
            Self::Lth => "lth",
            Self::Mar => "mar",
            Self::Pas => "pas",
            Self::Pen => "pen",
            Self::Tck => "tck",
            Self::Tec => "tec",
            Self::Agg => "agg",
            Self::Ant => "ant",
            Self::Bra => "bra",
            Self::Cmp => "cmp",
            Self::Cnt => "cnt",
            Self::Dec => "dec",
            Self::Det => "det",
            Self::Fla => "fla",
            Self::Ldr => "ldr",
            Self::Otb => "otb",
            Self::Pos => "pos",
            Self::Tea => "tea",
            Self::Vis => "vis",
            Self::Wor => "wor",
            Self::Acc => "acc",
            Self::Agi => "agi",
            Self::Bal => "bal",
            Self::Jum => "jum",
            Self::Nat => "nat",
            Self::Pac => "pac",
            Self::Sta => "sta",
            Self::Str => "str",
            Self::Aer => "aer",
            Self::Cmd => "cmd",
            Self::Com => "com",
            Self::Ecc => "ecc",
            Self::Han => "han",
            Self::Kic => "kic",
            Self::Ovo => "ovo",
            Self::Pun => "pun",
            Self::Ref => "ref",
            Self::Tro => "tro",
            Self::Thr => "thr",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        match s {
            "cor" => Some(Self::Cor),
            "cro" => Some(Self::Cro),
            "dri" => Some(Self::Dri),
            "fin" => Some(Self::Fin),
            "fir" => Some(Self::Fir),
            "fre" => Some(Self::Fre),
            "hea" => Some(Self::Hea),
            "lon" => Some(Self::Lon),
            "lth" => Some(Self::Lth),
            "mar" => Some(Self::Mar),
            "pas" => Some(Self::Pas),
            "pen" => Some(Self::Pen),
            "tck" => Some(Self::Tck),
            "tec" => Some(Self::Tec),
            "agg" => Some(Self::Agg),
            "ant" => Some(Self::Ant),
            "bra" => Some(Self::Bra),
            "cmp" => Some(Self::Cmp),
            "cnt" => Some(Self::Cnt),
            "dec" => Some(Self::Dec),
            "det" => Some(Self::Det),
            "fla" => Some(Self::Fla),
            "ldr" => Some(Self::Ldr),
            "otb" => Some(Self::Otb),
            "pos" => Some(Self::Pos),
            "tea" => Some(Self::Tea),
            "vis" => Some(Self::Vis),
            "wor" => Some(Self::Wor),
            "acc" => Some(Self::Acc),
            "agi" => Some(Self::Agi),
            "bal" => Some(Self::Bal),
            "jum" => Some(Self::Jum),
            "nat" => Some(Self::Nat),
            "pac" => Some(Self::Pac),
            "sta" => Some(Self::Sta),
            "str" => Some(Self::Str),
            "aer" => Some(Self::Aer),
            "cmd" => Some(Self::Cmd),
            "com" => Some(Self::Com),
            "ecc" => Some(Self::Ecc),
            "han" => Some(Self::Han),
            "kic" => Some(Self::Kic),
            "ovo" => Some(Self::Ovo),
            "pun" => Some(Self::Pun),
            "ref" => Some(Self::Ref),
            "tro" => Some(Self::Tro),
            "thr" => Some(Self::Thr),
            _ => None,
        }
    }

    pub const fn category(self) -> AttrCat {
        match self.index() {
            0..=13 => AttrCat::Technical,
            14..=27 => AttrCat::Mental,
            28..=35 => AttrCat::Physical,
            _ => AttrCat::Goalkeeping,
        }
    }
}

/// 10 position groups matching `GROUPS` in `src/core/roles.js`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PosGroup {
    #[serde(rename = "GK")]
    Gk,
    #[serde(rename = "DC")]
    Dc,
    #[serde(rename = "D_LR")]
    DLr,
    #[serde(rename = "WB_LR")]
    WbLr,
    #[serde(rename = "DM")]
    Dm,
    #[serde(rename = "MC")]
    Mc,
    #[serde(rename = "M_LR")]
    MLr,
    #[serde(rename = "AMC")]
    Amc,
    #[serde(rename = "AM_LR")]
    AmLr,
    #[serde(rename = "ST")]
    St,
}

impl PosGroup {
    pub const COUNT: usize = 10;

    pub const ALL: [PosGroup; Self::COUNT] = [
        Self::Gk,
        Self::Dc,
        Self::DLr,
        Self::WbLr,
        Self::Dm,
        Self::Mc,
        Self::MLr,
        Self::Amc,
        Self::AmLr,
        Self::St,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Bit for the base position group (bits 0..10).
    #[inline]
    pub const fn bit(self) -> u32 {
        1u32 << (self as u32)
    }

    /// Bit for a sided flank tag (`D_LR:L` -> bit 10, `D_LR:R` -> bit 11, etc.).
    #[inline]
    pub const fn side_bit(self, side: Side) -> u32 {
        let off = match self {
            Self::DLr => 10,
            Self::WbLr => 12,
            Self::MLr => 14,
            Self::AmLr => 16,
            _ => return 0,
        };
        match side {
            Side::L => 1u32 << off,
            Side::R => 1u32 << (off + 1),
            Side::C => 0,
        }
    }

    pub const fn is_wide_group(self) -> bool {
        matches!(self, Self::DLr | Self::WbLr | Self::MLr | Self::AmLr)
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Gk => "GK",
            Self::Dc => "DC",
            Self::DLr => "D_LR",
            Self::WbLr => "WB_LR",
            Self::Dm => "DM",
            Self::Mc => "MC",
            Self::MLr => "M_LR",
            Self::Amc => "AMC",
            Self::AmLr => "AM_LR",
            Self::St => "ST",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        match s {
            "GK" => Some(Self::Gk),
            "DC" => Some(Self::Dc),
            "D_LR" => Some(Self::DLr),
            "WB_LR" => Some(Self::WbLr),
            "DM" => Some(Self::Dm),
            "MC" => Some(Self::Mc),
            "M_LR" => Some(Self::MLr),
            "AMC" => Some(Self::Amc),
            "AM_LR" => Some(Self::AmLr),
            "ST" => Some(Self::St),
            _ => None,
        }
    }
}

/// Lateral side of a pitch slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    L,
    C,
    R,
}

impl Side {
    pub const fn code(self) -> &'static str {
        match self {
            Self::L => "L",
            Self::C => "C",
            Self::R => "R",
        }
    }
}

/// Preferred foot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Foot {
    L,
    R,
    B,
}

impl Foot {
    pub fn parse_label(s: &str) -> Option<Self> {
        let low = s.to_lowercase();
        if low.contains("either") || low.contains("ambos") || low.contains("both") || low == "b" {
            Some(Self::B)
        } else if low.contains("left") || low.contains("esq") || low == "l" {
            Some(Self::L)
        } else if low.contains("right") || low.contains("dir") || low == "r" {
            Some(Self::R)
        } else {
            None
        }
    }

    pub const fn as_side(self) -> Option<Side> {
        match self {
            Self::L => Some(Side::L),
            Self::R => Some(Side::R),
            Self::B => None,
        }
    }

    pub const fn en_label(self) -> &'static str {
        match self {
            Self::L => "Left",
            Self::R => "Right",
            Self::B => "Either",
        }
    }
}

/// Possession phase (`IP` or `OOP`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Phase {
    #[serde(rename = "IP")]
    Ip,
    #[serde(rename = "OOP")]
    Oop,
}

/// Exact-slot restriction for FM26/27 roles (e.g. `b2b` only in off-centre DM slots `DML`/`DMR`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SlotConstraint {
    #[serde(rename = "C")]
    Central,
    #[serde(rename = "S")]
    Side,
}

/// Behavioral tags attached to roles (used by audit, synergy, gameplans, sim).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RoleTag {
    // IP
    W,
    In,
    Rd,
    Box,
    Cr,
    Link,
    Run,
    Drop,
    Air,
    Adv,
    ToCb,
    ToDm,
    // OOP
    Hp,
    Low,
    Out,
    Cw,
    Trk,
}

/// Team mentality (7 ordered levels).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub enum Mentality {
    #[serde(rename = "Very Defensive")]
    VeryDefensive,
    #[serde(rename = "Defensive")]
    Defensive,
    #[serde(rename = "Cautious")]
    Cautious,
    #[default]
    #[serde(rename = "Balanced")]
    Balanced,
    #[serde(rename = "Positive")]
    Positive,
    #[serde(rename = "Attacking")]
    Attacking,
    #[serde(rename = "Very Attacking")]
    VeryAttacking,
}

impl Mentality {
    pub const ALL: [Mentality; 7] = [
        Self::VeryDefensive,
        Self::Defensive,
        Self::Cautious,
        Self::Balanced,
        Self::Positive,
        Self::Attacking,
        Self::VeryAttacking,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(idx: usize) -> Option<Self> {
        if idx < 7 {
            Some(Self::ALL[idx])
        } else {
            None
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::VeryDefensive => "Very Defensive",
            Self::Defensive => "Defensive",
            Self::Cautious => "Cautious",
            Self::Balanced => "Balanced",
            Self::Positive => "Positive",
            Self::Attacking => "Attacking",
            Self::VeryAttacking => "Very Attacking",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|m| m.as_str() == s)
    }
}

