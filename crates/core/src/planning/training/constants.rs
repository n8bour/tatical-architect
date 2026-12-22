use crate::types::{
    AdditionalFocusSpec, Attr, TrainingSessionSpec,
};

pub const ADDITIONAL_FOCUSES: &[AdditionalFocusSpec] = &[
    AdditionalFocusSpec {
        id: -1,
        en: "None",
        pt: "Nenhum",
        attrs: &[],
    },
    AdditionalFocusSpec {
        id: 9,
        en: "Quickness",
        pt: "Rapidez",
        attrs: &[Attr::Pac, Attr::Acc],
    },
    AdditionalFocusSpec {
        id: 10,
        en: "Agility and Balance",
        pt: "Agilidade e Equilíbrio",
        attrs: &[Attr::Agi, Attr::Bal],
    },
    AdditionalFocusSpec {
        id: 11,
        en: "Resistance",
        pt: "Resistência Física",
        attrs: &[Attr::Str, Attr::Jum],
    },
    AdditionalFocusSpec {
        id: 12,
        en: "Endurance",
        pt: "Resistência",
        attrs: &[Attr::Sta, Attr::Wor],
    },
    AdditionalFocusSpec {
        id: 13,
        en: "Chance Conversion",
        pt: "Finalização de Oportunidades",
        attrs: &[
            Attr::Fin,
            Attr::Hea,
            Attr::Lon,
            Attr::Tec,
            Attr::Ant,
            Attr::Cmp,
            Attr::Otb,
        ],
    },
    AdditionalFocusSpec {
        id: 14,
        en: "Chance Creation",
        pt: "Criação de Oportunidades",
        attrs: &[Attr::Cro, Attr::Pas, Attr::Tec, Attr::Dec, Attr::Fla, Attr::Vis],
    },
    AdditionalFocusSpec {
        id: 15,
        en: "Ball Retention",
        pt: "Conservação de Bola",
        attrs: &[Attr::Fir, Attr::Cnt, Attr::Cmp, Attr::Dec, Attr::Tea],
    },
    AdditionalFocusSpec {
        id: 16,
        en: "Ball Progression",
        pt: "Progressão com Bola",
        attrs: &[Attr::Dri, Attr::Pas, Attr::Ant, Attr::Dec, Attr::Tea, Attr::Vis],
    },
    AdditionalFocusSpec {
        id: 17,
        en: "Pressing",
        pt: "Pressão",
        attrs: &[Attr::Tck, Attr::Agg, Attr::Ant, Attr::Dec, Attr::Wor],
    },
    AdditionalFocusSpec {
        id: 18,
        en: "Containment",
        pt: "Contenção",
        attrs: &[Attr::Mar, Attr::Ant, Attr::Cnt, Attr::Pos, Attr::Tea],
    },
    AdditionalFocusSpec {
        id: 19,
        en: "Defensive Positioning",
        pt: "Posicionamento Defensivo",
        attrs: &[Attr::Cnt, Attr::Pos, Attr::Dec],
    },
    AdditionalFocusSpec {
        id: 20,
        en: "Attacking Movement",
        pt: "Movimento Ofensivo",
        attrs: &[Attr::Otb, Attr::Ant, Attr::Dec],
    },
    AdditionalFocusSpec {
        id: 21,
        en: "Final Third",
        pt: "Último Terço",
        attrs: &[Attr::Cmp, Attr::Dec, Attr::Vis],
    },
    AdditionalFocusSpec {
        id: 22,
        en: "Shooting",
        pt: "Remate",
        attrs: &[Attr::Fin, Attr::Lon, Attr::Tec],
    },
    AdditionalFocusSpec {
        id: 23,
        en: "Passing",
        pt: "Passe",
        attrs: &[Attr::Pas, Attr::Tec],
    },
    AdditionalFocusSpec {
        id: 24,
        en: "Crossing",
        pt: "Cruzamento",
        attrs: &[Attr::Cro, Attr::Tec],
    },
    AdditionalFocusSpec {
        id: 25,
        en: "Ball Control",
        pt: "Controlo de Bola",
        attrs: &[Attr::Fir, Attr::Dri, Attr::Tec],
    },
    AdditionalFocusSpec {
        id: 26,
        en: "Tackling",
        pt: "Desarme",
        attrs: &[Attr::Tck, Attr::Agg],
    },
    AdditionalFocusSpec {
        id: 27,
        en: "Marking",
        pt: "Marcação",
        attrs: &[Attr::Mar, Attr::Cnt],
    },
    AdditionalFocusSpec {
        id: 28,
        en: "Aerial",
        pt: "Jogo Aéreo",
        attrs: &[Attr::Hea, Attr::Bra],
    },
    AdditionalFocusSpec {
        id: 29,
        en: "GK Shot Stopping",
        pt: "GR: Defesa de Remates",
        attrs: &[Attr::Ref, Attr::Ant, Attr::Pos, Attr::Agi],
    },
    AdditionalFocusSpec {
        id: 30,
        en: "GK Handling",
        pt: "GR: Jogo de Mãos",
        attrs: &[Attr::Aer, Attr::Han, Attr::Cnt, Attr::Bal],
    },
    AdditionalFocusSpec {
        id: 31,
        en: "GK Sweeping",
        pt: "GR: Saídas",
        attrs: &[Attr::Ovo, Attr::Com, Attr::Cmd, Attr::Tro],
    },
    AdditionalFocusSpec {
        id: 32,
        en: "GK Distribution",
        pt: "GR: Distribuição",
        attrs: &[Attr::Kic, Attr::Thr, Attr::Fir, Attr::Pas, Attr::Cmp, Attr::Vis],
    },
    AdditionalFocusSpec {
        id: 5,
        en: "Free Kick Taking",
        pt: "Livres",
        attrs: &[Attr::Fre, Attr::Tec],
    },
    AdditionalFocusSpec {
        id: 6,
        en: "Corner Taking",
        pt: "Cantos",
        attrs: &[Attr::Cor, Attr::Tec],
    },
    AdditionalFocusSpec {
        id: 7,
        en: "Penalty Taking",
        pt: "Penáltis",
        attrs: &[Attr::Pen, Attr::Tec],
    },
    AdditionalFocusSpec {
        id: 8,
        en: "Long Throws",
        pt: "Lançamentos Longos",
        attrs: &[Attr::Lth],
    },
];

/// Look up an FM27 Additional Focus specification by ID.
pub fn additional_focus(id: i32) -> Option<&'static AdditionalFocusSpec> {
    ADDITIONAL_FOCUSES.iter().find(|f| f.id == id)
}

/// Verified FM27 calendar training sessions across all 5 categories (`0..=4`).
pub const TRAINING_SESSIONS: &[TrainingSessionSpec] = &[
    // Category 0: Tactical Understanding
    TrainingSessionSpec {
        id: 0,
        category: 0,
        en: "Passing Style",
        pt: "Estilo de Passe",
    },
    TrainingSessionSpec {
        id: 1,
        category: 0,
        en: "Build Up",
        pt: "Construção",
    },
    TrainingSessionSpec {
        id: 2,
        category: 0,
        en: "Chance Creation",
        pt: "Criação de Oportunidades",
    },
    TrainingSessionSpec {
        id: 3,
        category: 0,
        en: "In Possession Shape",
        pt: "Organização com Bola",
    },
    TrainingSessionSpec {
        id: 4,
        category: 0,
        en: "Line of Engagement",
        pt: "Linha de Pressão",
    },
    TrainingSessionSpec {
        id: 5,
        category: 0,
        en: "Pressing Intensity",
        pt: "Intensidade de Pressão",
    },
    TrainingSessionSpec {
        id: 6,
        category: 0,
        en: "Pressing Trap",
        pt: "Armadilha de Pressão",
    },
    TrainingSessionSpec {
        id: 7,
        category: 0,
        en: "Out Of Possession Shape",
        pt: "Organização sem Bola",
    },
    // Category 1: Match Preparation
    TrainingSessionSpec {
        id: 100,
        category: 1,
        en: "Press Avoidance",
        pt: "Saída sob Pressão",
    },
    TrainingSessionSpec {
        id: 101,
        category: 1,
        en: "Ball Progression",
        pt: "Progressão com Bola",
    },
    TrainingSessionSpec {
        id: 102,
        category: 1,
        en: "Final Third",
        pt: "Último Terço",
    },
    TrainingSessionSpec {
        id: 103,
        category: 1,
        en: "Defensive Block",
        pt: "Bloco Defensivo",
    },
    TrainingSessionSpec {
        id: 104,
        category: 1,
        en: "Defensive Positioning",
        pt: "Posicionamento Defensivo",
    },
    TrainingSessionSpec {
        id: 105,
        category: 1,
        en: "Defensive Engagement",
        pt: "Abordagem Defensiva",
    },
    TrainingSessionSpec {
        id: 106,
        category: 1,
        en: "Corners",
        pt: "Cantos",
    },
    TrainingSessionSpec {
        id: 107,
        category: 1,
        en: "Free Kicks",
        pt: "Livres",
    },
    TrainingSessionSpec {
        id: 108,
        category: 1,
        en: "Penalties",
        pt: "Penáltis",
    },
    // Category 2: Footballing Development
    TrainingSessionSpec {
        id: 200,
        category: 2,
        en: "Individual Development",
        pt: "Desenvolvimento Individual",
    },
    TrainingSessionSpec {
        id: 201,
        category: 2,
        en: "Attacking Ball Work",
        pt: "Trabalho Ofensivo com Bola",
    },
    TrainingSessionSpec {
        id: 202,
        category: 2,
        en: "Defensive Ball Work",
        pt: "Trabalho Defensivo com Bola",
    },
    TrainingSessionSpec {
        id: 203,
        category: 2,
        en: "Possession Ball Work",
        pt: "Trabalho de Posse com Bola",
    },
    // Category 3: Physical & Recovery
    TrainingSessionSpec {
        id: 300,
        category: 3,
        en: "Rest",
        pt: "Descanso",
    },
    TrainingSessionSpec {
        id: 301,
        category: 3,
        en: "Recovery",
        pt: "Recuperação",
    },
    TrainingSessionSpec {
        id: 302,
        category: 3,
        en: "Light Conditioning",
        pt: "Condicionamento Ligeiro",
    },
    TrainingSessionSpec {
        id: 303,
        category: 3,
        en: "Conditioning",
        pt: "Condicionamento",
    },
    TrainingSessionSpec {
        id: 304,
        category: 3,
        en: "Heavy Conditioning",
        pt: "Condicionamento Pesado",
    },
    // Category 4: Extra-Curricular
    TrainingSessionSpec {
        id: 400,
        category: 4,
        en: "Team Bonding",
        pt: "Coesão de Equipa",
    },
    TrainingSessionSpec {
        id: 401,
        category: 4,
        en: "Community Outreach",
        pt: "Ação Comunitária",
    },
];

/// Look up an FM27 calendar training session by ID.
pub fn training_session(id: i32) -> Option<&'static TrainingSessionSpec> {
    TRAINING_SESSIONS.iter().find(|s| s.id == id)
}

/// Map a Tactical Understanding training area key to its FM27 calendar session ID (`0..=7`).
pub fn area_key_to_session_id(key: &str) -> i32 {
    match key {
        "passing" => 0,
        "buildup" => 1,
        "chance" => 2,
        "ip_shape" => 3,
        "loe" => 4,
        "trigger" => 5,
        "trap" => 6,
        "oop_shape" => 7,
        _ => 3,
    }
}

/// Map an internal OOP role ID (from `crates/core/src/data/roles.rs`) to FM27's OOP
/// individual training ID (`-28..=7`, or `50` for GK / None) and canonical label.
pub fn oop_role_to_training_id(role_id: &str) -> (i32, &'static str) {
    match role_id {
        "cb_oop" => (-28, "Centre-Back"),
        "scb" => (-27, "Stopping Centre-Back"),
        "ccb" => (-26, "Covering Centre-Back"),
        "wcb_oop" => (-25, "Wide Centre-Back"),
        "swcb" => (-24, "Stopping Wide Centre-Back"),
        "cwcb" => (-23, "Covering Wide Centre-Back"),
        "fb_oop" => (-22, "Full-Back"),
        "pfb" => (-21, "Pressing Full-Back"),
        "hfb" => (-20, "Holding Full-Back"),
        "wb_oop" => (-19, "Wing-Back"),
        "prwb" | "pwb" => (-18, "Pressing Wing-Back"),
        "hwb" => (-17, "Holding Wing-Back"),
        "dm_oop" => (-16, "Defensive Midfielder"),
        "ddm" => (-15, "Dropping Defensive Midfielder"),
        "pdm" => (-14, "Pressing Defensive Midfielder"),
        "sdm" => (-13, "Screening Defensive Midfielder"),
        "wcdm" => (-12, "Wide Covering Defensive Midfielder"),
        "cm_oop" => (-11, "Central Midfielder"),
        "pcm" => (-10, "Pressing Central Midfielder"),
        "scm" => (-9, "Screening Central Midfielder"),
        "wccm" => (-8, "Wide Covering Central Midfielder"),
        "am_oop" => (-7, "Attacking Midfielder"),
        "tam" => (-6, "Tracking Attacking Midfielder"),
        "coam" => (-5, "Central Outlet Attacking Midfielder"),
        "soam" => (-4, "Splitting Outlet Attacking Midfielder"),
        "wm_oop" => (-3, "Wide Midfielder"),
        "twm" => (-2, "Tracking Wide Midfielder"),
        "wowm" => (-1, "Wide Outlet Wide Midfielder"),
        "w_oop" => (0, "Winger"),
        "tw" => (1, "Tracking Winger"),
        "iow" => (2, "Inside Outlet Winger"),
        "wow" => (3, "Wide Outlet Winger"),
        "cf_oop" => (4, "Centre Forward"),
        "tcf" => (5, "Tracking Centre Forward"),
        "cocf" => (6, "Central Outlet Centre Forward"),
        "socf" => (7, "Splitting Outlet Centre Forward"),
        _ => (50, "None"),
    }
}

