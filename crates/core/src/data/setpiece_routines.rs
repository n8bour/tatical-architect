//! Curated FM26/FM27 set-piece routine catalogue (ported from the web build's
//! `SET_PIECES` guide): 4 categories, 12 routines. Each routine carries bilingual text plus
//! structured attribute thresholds so the engine can evaluate it against the active XI
//! (see `engine::routines`).
//!
//! `Threshold`s are derived from the routine's "best when" prose and its pitfalls (the web
//! guide only states them as text); every threshold is checked on the player(s) assigned to
//! the key role it names.

use crate::types::Attr;

/// The four set-piece families of the guide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SetPieceCategory {
    AttackingCorners,
    DefensiveCorners,
    FreeKicks,
    ThrowIns,
}

impl SetPieceCategory {
    pub const ALL: [SetPieceCategory; 4] = [
        Self::AttackingCorners,
        Self::DefensiveCorners,
        Self::FreeKicks,
        Self::ThrowIns,
    ];
}

/// Which players may fill a key role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RolePool {
    Outfield,
    Keeper,
}

/// One slot-group of a routine (e.g. "Near-Post Primary Target").
#[derive(Debug, Clone, Copy)]
pub struct KeyRole {
    pub assignment_pt: &'static str,
    pub assignment_en: &'static str,
    /// Attributes that make a player suited to the role (equal weight).
    pub target_attrs: &'static [Attr],
    /// How many players the role needs (the guide's "x3", "x2").
    pub slots: u8,
    pub pool: RolePool,
    pub note_pt: &'static str,
    pub note_en: &'static str,
}

/// `attr >= min` required of every player assigned to key role `role` (index into `roles`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Threshold {
    pub role: usize,
    pub attr: Attr,
    pub min: u8,
}

#[derive(Debug, Clone, Copy)]
pub struct SetPieceRoutine {
    pub id: &'static str,
    pub category: SetPieceCategory,
    pub name_pt: &'static str,
    pub name_en: &'static str,
    pub delivery_pt: &'static str,
    pub delivery_en: &'static str,
    pub setup_pt: &'static str,
    pub setup_en: &'static str,
    pub best_when_pt: &'static str,
    pub best_when_en: &'static str,
    pub rest_defence_pt: &'static str,
    pub rest_defence_en: &'static str,
    pub roles: &'static [KeyRole],
    pub thresholds: &'static [Threshold],
    pub pitfalls_pt: &'static [&'static str],
    pub pitfalls_en: &'static [&'static str],
}

#[derive(Debug, Clone, Copy)]
pub struct SetPieceCategoryInfo {
    pub category: SetPieceCategory,
    pub id: &'static str,
    pub title_pt: &'static str,
    pub title_en: &'static str,
    pub summary_pt: &'static str,
    pub summary_en: &'static str,
}

pub const SET_PIECES_OVERVIEW_PT: &str = "No FM26 e FM27, as bolas paradas continuam a ser das formas de maior retorno para decidir jogos equilibrados — sobretudo quando uma vantagem aérea (Impulsão, Cabeceamento, Força, Bravura) vem com uma rest-defence disciplinada contra contra-ataques. Cada rotina equilibra a ameaça na área com a segurança na transição: pôr defesas a mais na área sem cobertura rápida transforma os teus cantos em contra-ataques do adversário.";
pub const SET_PIECES_OVERVIEW_EN: &str = "In FM26 and FM27, set pieces remain one of the highest-leverage ways to swing tight matches — especially when aerial mismatches (Jumping Reach, Heading, Strength, Bravery) are paired with disciplined rest-defence against counter-attacks. Every routine balances box threat with transition security: committing too many defenders without fast recovery cover turns your own corners into opposition breakaways.";

pub const SET_PIECE_CATEGORIES: [SetPieceCategoryInfo; 4] = [
    SetPieceCategoryInfo {
        category: SetPieceCategory::AttackingCorners,
        id: "attacking-corners",
        title_pt: "Cantos ofensivos",
        title_en: "Attacking Corners",
        summary_pt: "Cria vantagens aéreas limpas no primeiro ou no segundo poste, mantendo 2–3 defesas de cobertura atrás.",
        summary_en: "Create clean aerial mismatches at the near or far post while holding 2–3 recovery defenders back.",
    },
    SetPieceCategoryInfo {
        category: SetPieceCategory::DefensiveCorners,
        id: "defensive-corners",
        title_pt: "Cantos defensivos",
        title_en: "Defensive Corners",
        summary_pt: "Protege o corredor da pequena área com âncoras aéreas à zona, marca individualmente as ameaças principais e calibra as saídas.",
        summary_en: "Shield the six-yard corridor with aerial zonal anchors, man-mark primary threats, and calibrate outlets.",
    },
    SetPieceCategoryInfo {
        category: SetPieceCategory::FreeKicks,
        id: "free-kicks",
        title_pt: "Livres (ofensivos e defensivos)",
        title_en: "Free Kicks (Attacking & Defensive)",
        summary_pt: "Explora os ângulos de cruzamento em diagonal, põe os marcadores à entrada da área com bons Livres e mantém a disciplina da linha defensiva.",
        summary_en: "Exploit diagonal crossing angles, match edge-of-box takers to Free Kick Taking, and keep defensive line discipline.",
    },
    SetPieceCategoryInfo {
        category: SetPieceCategory::ThrowIns,
        id: "throw-ins",
        title_pt: "Lançamentos de linha lateral (ofensivos e defensivos)",
        title_en: "Throw-Ins (Attacking & Defensive)",
        summary_pt: "Usa os Lançamentos Longos no último terço ou mantém a bola e troca de flanco com limpeza.",
        summary_en: "Weaponise Long Throws in the final third or retain possession and switch flanks cleanly.",
    },
];

const fn role(
    assignment_pt: &'static str,
    assignment_en: &'static str,
    target_attrs: &'static [Attr],
    slots: u8,
    note_pt: &'static str,
    note_en: &'static str,
) -> KeyRole {
    KeyRole { assignment_pt, assignment_en, target_attrs, slots, pool: RolePool::Outfield, note_pt, note_en }
}

const fn keeper(
    assignment_pt: &'static str,
    assignment_en: &'static str,
    target_attrs: &'static [Attr],
    note_pt: &'static str,
    note_en: &'static str,
) -> KeyRole {
    KeyRole { assignment_pt, assignment_en, target_attrs, slots: 1, pool: RolePool::Keeper, note_pt, note_en }
}

const fn th(role: usize, attr: Attr, min: u8) -> Threshold {
    Threshold { role, attr, min }
}

pub const SET_PIECE_ROUTINES: [SetPieceRoutine; 12] = [
    // ── Attacking corners ───────────────────────────────────────────────────────────────────
    SetPieceRoutine {
        id: "near-post-inswinger",
        category: SetPieceCategory::AttackingCorners,
        name_pt: "Sobrecarga aérea no primeiro poste (para dentro)",
        name_en: "Near-Post Aerial Overload (Inswinger)",
        delivery_pt: "Cruzamento para dentro (inswinger) apontado ao primeiro poste (pé esquerdo a partir da direita, pé direito a partir da esquerda).",
        delivery_en: "Inswinging delivery aimed at the near post (left-footed from the right, right-footed from the left).",
        setup_pt: "Ataca o primeiro poste com o jogador de maior Impulsão, põe um segundo cabeceador no corredor central da pequena área para fixar o marcador à zona, coloca um bloqueador sobre o guarda-redes e deixa um finalizador/recuperador à entrada da área.",
        setup_en: "Attack the near post with your highest Jumping Reach player, station a second header in the central six-yard corridor to pin the zonal blocker, place one blocker on the keeper, and lurk a shooter/recycler on the edge of the box.",
        best_when_pt: "Tens um DC ou avançado dominante no ar (Impulsão 15+, Cabeceamento 13+) e um marcador com Cantos 13+.",
        best_when_en: "You have a dominant aerial CB or striker (Jumping Reach 15+, Heading 13+) and a 13+ Corners taker.",
        rest_defence_pt: "Mantém 2 defesas rápidos e compostos atrás, mais 1 trinco à entrada da área para evitar contra-ataques 2x1.",
        rest_defence_en: "Keep 2 fast, composed defenders back plus 1 edge-of-box screener to prevent 2v1 breakaways.",
        roles: &[
            role(
                "Alvo principal do primeiro poste",
                "Near-Post Primary Target",
                &[Attr::Jum, Attr::Hea, Attr::Bra, Attr::Ant, Attr::Str],
                1,
                "Ataca a zona do primeiro poste em velocidade para ganhar ao primeiro defesa à zona.",
                "Attacks the front-post zone at speed to beat the first zonal defender.",
            ),
            role(
                "Marcador do canto (para dentro)",
                "Corner Taker (Inswinger)",
                &[Attr::Cor, Attr::Tec, Attr::Cro, Attr::Dec],
                1,
                "Dá velocidade e efeito constantes à bola, passando o primeiro defesa.",
                "Whips consistent pace and curl past the first defender.",
            ),
            role(
                "Recuperador / trinco à entrada da área",
                "Edge-of-Box Recycler / Screener",
                &[Attr::Lon, Attr::Fir, Attr::Ant, Attr::Pas, Attr::Pac],
                1,
                "Apanha os alívios curtos para remates de primeira ou atrasa os contra-ataques imediatos.",
                "Collects half-clearances for volleys or delays immediate counters.",
            ),
        ],
        thresholds: &[th(0, Attr::Jum, 15), th(0, Attr::Hea, 13), th(1, Attr::Cor, 13)],
        pitfalls_pt: &[
            "Cruzamentos para fora (outswinger) atrasam a chegada da bola e deixam o guarda-redes a segurá-la à vontade.",
            "Mandar os dois laterais rápidos para a área deixa DC lentos expostos a saídas pelas alas.",
        ],
        pitfalls_en: &[
            "Outswinging feet slow ball arrival and let the keeper claim comfortably.",
            "Sending both rapid full-backs into the box leaves slow CBs exposed to wide outlets.",
        ],
    },
    SetPieceRoutine {
        id: "far-post-mismatch",
        category: SetPieceCategory::AttackingCorners,
        name_pt: "Vantagem no segundo poste e desvio atrás",
        name_en: "Far-Post Mismatch & Back-Post Flick",
        delivery_pt: "Cruzamento para dentro ou para fora, alto, por cima do grupo da pequena área, ao segundo poste.",
        delivery_en: "Inswinging or high outswinging delivery lofted over the six-yard cluster to the back post.",
        setup_pt: "Empilha dois isco junto ao primeiro poste e ao centro para ocupar os DC mais altos do adversário, enquanto a tua melhor vantagem aérea surge ao segundo poste contra um lateral mais baixo.",
        setup_en: "Stack two decoys near and central to occupy the opponent’s tallest CBs while your best aerial mismatch ghosts onto the back post against a smaller full-back.",
        best_when_pt: "O adversário carrega o primeiro poste com gigantes mas deixa jogadores mais baixos a guardar o segundo poste.",
        best_when_en: "Opponents load the near post with giants but leave shorter wide players guarding the far post.",
        rest_defence_pt: "Mantém 2 defesas de recuperação na linha de meio-campo e 1 médio mais recuado pronto a varrer os alívios.",
        rest_defence_en: "Hold 2 recovery defenders on halfway plus 1 deeper midfielder ready to sweep clearances.",
        roles: &[
            role(
                "Alvo do segundo poste",
                "Far-Post Target",
                &[Attr::Jum, Attr::Hea, Attr::Otb, Attr::Str, Attr::Ant],
                1,
                "Chega fora do campo de visão do guarda-redes para cabecear à baliza ou devolver pela pequena área.",
                "Arrives behind the keeper’s line of sight to nod on goal or back across the six-yard box.",
            ),
            role(
                "Isco central e finalizador de recarga",
                "Central Decoy & Tap-In Runner",
                &[Attr::Ant, Attr::Otb, Attr::Fin, Attr::Bra],
                1,
                "Fixa os centrais e aproveita os desvios devolvidos à frente da baliza.",
                "Pins central defenders and pounces on knockdowns steered back across goal.",
            ),
            role(
                "Varredor de rest-defence",
                "Rest-Defence Sweeper",
                &[Attr::Pac, Attr::Acc, Attr::Pos, Attr::Ant, Attr::Tck],
                1,
                "Acompanha a velocidade das saídas altas do adversário (SOCF/WOW) quando o guarda-redes segura a bola.",
                "Matches the speed of opposition high outlets (SOCF/WOW) on keeper claims.",
            ),
        ],
        thresholds: &[
            th(0, Attr::Jum, 14),
            th(0, Attr::Hea, 12),
            th(1, Attr::Ant, 12),
            th(2, Attr::Pac, 13),
        ],
        pitfalls_pt: &[
            "Cantos/Técnica baixos a passar o cruzamento direto para fora do campo.",
            "Guarda-redes com Alcance Aéreo/Domínio da Área altos a segurar bolas paradas no ar sem oposição.",
        ],
        pitfalls_en: &[
            "Low Corners/Technique over-hitting deliveries straight out of play.",
            "High Aerial Reach/Command keepers claiming hanging balls unchallenged.",
        ],
    },
    SetPieceRoutine {
        id: "short-corner-overload",
        category: SetPieceCategory::AttackingCorners,
        name_pt: "Canto curto com sobrecarga no meio-espaço",
        name_en: "Short Corner Half-Space Overload",
        delivery_pt: "Passe curto para um receptor no canto da área, seguido de um passe atrás ou de um cruzamento picado.",
        delivery_en: "Short pass to a receiver at the corner of the box, followed by a cut-back or clipped cross.",
        setup_pt: "Oferece 1 criativo técnico em curto para forçar um 2x1, enquanto 3 corredores atrasam a entrada junto à marca de penálti e ao segundo poste para atacar a linha defensiva deslocada.",
        setup_en: "Offer 1 technical creator short to force a 2v1, while 3 runners delay near the penalty spot and back post to attack the shifted defensive line.",
        best_when_pt: "O plantel não tem altura ou queres gerir o relógio com pouco risco no fim do jogo.",
        best_when_en: "Your squad lacks aerial height or you want low-risk clock management late in a match.",
        rest_defence_pt: "Mantém 3 jogadores atrás (2 DC + 1 MDC): perder uma rotina curta convida a rupturas pelo centro.",
        rest_defence_en: "Keep 3 players back (2 CBs + 1 DM) because losing a short routine invites central breaks.",
        roles: &[
            role(
                "Receptor curto / criativo",
                "Short Receiver / Creator",
                &[Attr::Fir, Attr::Dri, Attr::Cro, Attr::Pas, Attr::Vis],
                1,
                "Atrai o defesa para fora e conduz até à linha de fundo ou vai por dentro para um cruzamento em ângulo.",
                "Draws the defender out and drives to the byline or shifts inside for an angled cross.",
            ),
            role(
                "Chegada tardia à área",
                "Late Box Arriver",
                &[Attr::Otb, Attr::Ant, Attr::Fin, Attr::Cmp],
                1,
                "Aproveita o instante em que os marcadores avançam para o passe curto.",
                "Exploits the split second when markers step towards the short pass.",
            ),
        ],
        thresholds: &[
            th(0, Attr::Fir, 13),
            th(0, Attr::Pas, 12),
            th(1, Attr::Otb, 12),
            th(1, Attr::Ant, 12),
        ],
        pitfalls_pt: &[
            "Armadilhas de fora-de-jogo se o marcador ficar junto à bandeirola no passe de volta.",
            "Perder um 1x1 junto à bandeirola sem apoio de pressão pós-perda.",
        ],
        pitfalls_en: &[
            "Offside traps if the taker lingers near the flag on the return pass.",
            "Losing a 1v1 near the corner flag without counter-press support.",
        ],
    },
    // ── Defensive corners ───────────────────────────────────────────────────────────────────
    SetPieceRoutine {
        id: "hybrid-zonal-man",
        category: SetPieceCategory::DefensiveCorners,
        name_pt: "Escudo híbrido: zona + marcação individual na pequena área",
        name_en: "Hybrid Zonal + Man-Marking Six-Yard Shield",
        delivery_pt: "Esquema defensivo equilibrado, eficaz contra cruzamentos para dentro e para fora.",
        delivery_en: "Balanced defensive corner shell effective against both inswingers and outswingers.",
        setup_pt: "Põe os teus 3 jogadores mais fortes no ar nas zonas do primeiro poste, centro e segundo poste da pequena área, marca individualmente os 3–4 corredores mais altos, põe 1 jogador à entrada da área e deixa 1 saída rápida lá à frente.",
        setup_en: "Put your 3 strongest aerial players on near, central, and far zonal six-yard slots, man-mark their 3–4 tallest runners, station 1 player on the edge of the box, and leave 1 fast outlet high.",
        best_when_pt: "Na maioria dos jogos — é o esquema defensivo de cantos mais fiável e polivalente no FM26/FM27.",
        best_when_en: "Most matches — the most reliable all-round FM26/FM27 defensive corner shape.",
        rest_defence_pt: "Uma saída rápida na linha de meio-campo prende 2 defesas adversários atrás, reduzindo os corpos na tua área.",
        rest_defence_en: "One fast outlet on halfway pins 2 opposition defenders back, lowering bodies in your box.",
        roles: &[
            role(
                "Âncoras à zona da pequena área (x3)",
                "Zonal Six-Yard Anchors (x3)",
                &[Attr::Jum, Attr::Hea, Attr::Pos, Attr::Bra, Attr::Str],
                3,
                "Atacam a trajectória da bola com agressividade sem se deixarem arrastar pelos bloqueios de isco.",
                "Attack ball flight aggressively without being pulled away by decoy screens.",
            ),
            role(
                "Marcadores individuais altos",
                "Tall Man-Markers",
                &[Attr::Mar, Attr::Jum, Attr::Str, Attr::Cnt, Attr::Ant],
                3,
                "Perturbam a corrida de balanço das principais ameaças aéreas do adversário.",
                "Disrupt the run-ups of the opponent’s primary aerial threats.",
            ),
            role(
                "Bloqueador de remates à entrada da área",
                "Edge-of-Box Shot Blocker",
                &[Attr::Acc, Attr::Ant, Attr::Pos, Attr::Tck],
                1,
                "Fecha os cantos curtos e bloqueia os remates de segunda bola.",
                "Closes down short corners and blocks second-ball strikes.",
            ),
        ],
        thresholds: &[
            th(0, Attr::Jum, 13),
            th(0, Attr::Hea, 12),
            th(0, Attr::Pos, 11),
            th(1, Attr::Mar, 12),
            th(1, Attr::Str, 11),
            th(2, Attr::Ant, 12),
        ],
        pitfalls_pt: &[
            "Gastar o teu melhor cabeceador a marcar um isco em vez de ocupar a zona do primeiro poste/centro.",
            "Deixar a entrada da área vazia contra ameaças de remate de longe.",
        ],
        pitfalls_en: &[
            "Wasting your best header man-marking a decoy instead of owning the near/central zonal slot.",
            "Leaving the edge of the box empty against long-shot threats.",
        ],
    },
    SetPieceRoutine {
        id: "counter-launch-two-outlets",
        category: SetPieceCategory::DefensiveCorners,
        name_pt: "Alívio no primeiro poste e contra-ataque com duas saídas",
        name_en: "Near-Post Clearance & Two-Outlet Counter Launch",
        delivery_pt: "Esquema agressivo de alívio para contra-ataque que castiga cantos adversários demasiado carregados.",
        delivery_en: "Aggressive clearance-to-counter setup punishing top-heavy opposition corners.",
        setup_pt: "Guarda os corredores do primeiro poste e do centro com os melhores cabeceadores, mantém 1 intercetor à entrada da área e deixa 2 avançados rápidos lá à frente perto da linha de meio-campo (um central + um pelo corredor lateral).",
        setup_en: "Guard near and central six-yard corridors with top headers, keep 1 edge-of-box interceptor, and station 2 rapid forwards high near halfway (central + wide channel).",
        best_when_pt: "Contra um favorito agressivo que arrisca 7+ jogadores à frente, quando tens Velocidade 15+ no ataque.",
        best_when_en: "Facing an aggressive favourite committing 7+ players forward when you hold 15+ Pace up front.",
        rest_defence_pt: "Deixar 2 avançados lá à frente obriga o adversário a manter 3 defesas atrás ou a arriscar uma ruptura 2x2 imediata.",
        rest_defence_en: "Leaving 2 forwards high forces the opponent to hold 3 defenders back or risk an instant 2v2 break.",
        roles: &[
            role(
                "Saídas altas para o contra-ataque (x2)",
                "High Counter Outlets (x2)",
                &[Attr::Pac, Attr::Acc, Attr::Otb, Attr::Dri, Attr::Cmp],
                2,
                "Disparam para os meios-espaços livres assim que a bola muda de mãos.",
                "Sprint into open half-spaces the instant possession turns over.",
            ),
            keeper(
                "Guarda-redes que segura e lança",
                "Goalkeeper Claimer / Launcher",
                &[Attr::Aer, Attr::Cmd, Attr::Han, Attr::Thr, Attr::Kic],
                "Segura limpo e lança contra-ataques rápidos à mão ou com o pé.",
                "Claims cleanly and launches fast counters by throw or kick.",
            ),
        ],
        thresholds: &[
            th(0, Attr::Pac, 15),
            th(0, Attr::Acc, 13),
            th(1, Attr::Aer, 12),
            th(1, Attr::Han, 12),
        ],
        pitfalls_pt: &[
            "Deixar a área em inferioridade física contra especialistas dominantes em bolas paradas.",
            "Alcance Aéreo ou Jogo de Mãos fracos do guarda-redes a transformar defesas em ressaltos soltos.",
        ],
        pitfalls_en: &[
            "Leaving the box undermanned against physically dominant set-piece specialists.",
            "Weak keeper Aerial Reach or Handling turning claims into loose rebounds.",
        ],
    },
    SetPieceRoutine {
        id: "full-box-late-lead",
        category: SetPieceCategory::DefensiveCorners,
        name_pt: "Proteção total com pouco risco (a fechar um resultado)",
        name_en: "Full-Box Low-Risk Protection (Closing Out a Lead)",
        delivery_pt: "Esquema ultra compacto de fim de jogo que prioriza os primeiros contactos e os remates bloqueados em vez dos contra-ataques.",
        delivery_en: "Ultra-compact late-match shell prioritising first contacts and shot blocks over counters.",
        setup_pt: "Traz os 10 jogadores de campo para trás: 3 cabeceadores à zona na pequena área, 4–5 marcadores individuais apertados, 1 guarda do canto curto e 1 varredor à entrada da área.",
        setup_en: "Bring all 10 outfielders back: 3 zonal six-yard headers, 4–5 tight man-markers, 1 short-corner guard, and 1 edge-of-box sweeper.",
        best_when_pt: "Nos últimos 10–15 minutos a defender uma vantagem de um golo ou contra várias ameaças com Impulsão 17+.",
        best_when_en: "Final 10–15 minutes defending a one-goal lead or facing multiple 17+ Jumping Reach threats.",
        rest_defence_pt: "Troca deliberadamente as saídas de contra-ataque por segurança total na área.",
        rest_defence_en: "Deliberately trades counter outlets for total box security.",
        roles: &[
            role(
                "Perturbador do canto curto",
                "Short-Corner Disruptor",
                &[Attr::Acc, Attr::Wor, Attr::Tck, Attr::Ant],
                1,
                "Trava de imediato os cantos curtos em 2x1.",
                "Stops quick short-corner 2v1s immediately.",
            ),
            role(
                "Organizador central da área",
                "Central Box Organiser",
                &[Attr::Cnt, Attr::Pos, Attr::Jum, Attr::Hea, Attr::Ldr],
                1,
                "Mantém o foco no fim do jogo, quando a fadiga de resistência do FM27 é máxima.",
                "Maintains late-game focus when FM27 stamina fatigue peaks.",
            ),
        ],
        thresholds: &[
            th(0, Attr::Acc, 12),
            th(0, Attr::Ant, 12),
            th(1, Attr::Cnt, 13),
            th(1, Attr::Jum, 13),
        ],
        pitfalls_pt: &[
            "Convidar ondas sucessivas de pressão quando os alívios regressam logo.",
            "Deixar marcadores cansados e com Concentração baixa em marcações apertadas em vez de lançar suplentes frescos e fortes no ar.",
        ],
        pitfalls_en: &[
            "Inviting repeat waves of pressure as clearances come straight back.",
            "Leaving tired, low-Concentration markers on tight assignments instead of bringing on fresh aerial subs.",
        ],
    },
    // ── Free kicks ──────────────────────────────────────────────────────────────────────────
    SetPieceRoutine {
        id: "wide-inswinging-fk",
        category: SetPieceCategory::FreeKicks,
        name_pt: "Livre lateral para dentro — corrida em diagonal ao segundo poste",
        name_en: "Wide Inswinging Free Kick — Back-Post Diagonal Run",
        delivery_pt: "Cruzamento para dentro com efeito, apontado ao corredor entre a marca de penálti e o segundo poste.",
        delivery_en: "Whipped inswinger aimed at the corridor between penalty spot and back post.",
        setup_pt: "Alinha 3–4 ameaças aéreas em jogo ao longo da linha adversária, dispara corridas diagonais ao segundo poste, mantém 1 opção curta aberta e deixa 2–3 defesas atrás.",
        setup_en: "Line 3–4 aerial threats onside along the opposing line, trigger diagonal back-post runs, keep 1 short option wide, and hold 2–3 defenders back.",
        best_when_pt: "Livres laterais no último terço em que o ângulo prende o guarda-redes à linha de golo.",
        best_when_en: "Wide attacking-third free kicks where the angle freezes the goalkeeper on his line.",
        rest_defence_pt: "Mantém 2 defesas rápidos e 1 médio no topo da área contra alívios em contra-ataque.",
        rest_defence_en: "Hold 2 rapid defenders plus 1 midfielder at the top of the box against cleared counters.",
        roles: &[
            role(
                "Marcador do livre lateral",
                "Wide Free-Kick Taker",
                &[Attr::Fre, Attr::Cro, Attr::Tec, Attr::Vis],
                1,
                "Dá queda e velocidade atrás da linha para que qualquer desvio bata o guarda-redes.",
                "Whips dip and pace behind the line so any flick beats the keeper.",
            ),
            role(
                "Corredor diagonal ao segundo poste",
                "Back-Post Diagonal Runner",
                &[Attr::Jum, Attr::Hea, Attr::Otb, Attr::Ant, Attr::Bra],
                1,
                "Cronometra a corrida em jogo para atacar a bola com embalo.",
                "Times the run onside to attack the ball with momentum.",
            ),
        ],
        thresholds: &[
            th(0, Attr::Cro, 13),
            th(0, Attr::Fre, 12),
            th(1, Attr::Jum, 13),
            th(1, Attr::Otb, 12),
            th(1, Attr::Ant, 12),
        ],
        pitfalls_pt: &[
            "Sem Bola/Antecipação baixos a provocar fora-de-jogos repetidos.",
            "Mandar DC altos para a frente em livres no meio-campo recuado.",
        ],
        pitfalls_en: &[
            "Low Off the Ball/Anticipation causing repeated offside flags.",
            "Committing tall CBs forward on deep midfield free kicks.",
        ],
    },
    SetPieceRoutine {
        id: "central-direct-vs-layoff",
        category: SetPieceCategory::FreeKicks,
        name_pt: "Livre central à entrada da área: remate direto vs. passe curto",
        name_en: "Central Edge-of-Box Direct Strike vs Lay-Off",
        delivery_pt: "Remate direto a menos de 25 m para um especialista com Livres 15+; passe curto ou bola picada nos restantes casos.",
        delivery_en: "Direct shot within 25 m for a 15+ Free Kick specialist; short lay-off or clip otherwise.",
        setup_pt: "Escolhe o teu melhor avançado em Livres + Técnica, põe 1 perturbador da barreira ao lado da barreira e 2 caçadores de ressaltos prontos para as defesas para a frente.",
        setup_en: "Assign your top Free Kick Taking + Technique striker, place 1 wall disruptor beside the wall, and station 2 rebound hunters ready for parries.",
        best_when_pt: "Faltas centrais a 18–26 m da baliza.",
        best_when_en: "Central fouls 18–26 m from goal.",
        rest_defence_pt: "Mantém 3 defesas atrás da bola — remates bloqueados na barreira ressaltam depressa para contra-ataques.",
        rest_defence_en: "Hold 3 defenders behind play — blocked wall strikes rebound fast into breaks.",
        roles: &[
            role(
                "Especialista em livres diretos",
                "Direct Free-Kick Specialist",
                &[Attr::Fre, Attr::Tec, Attr::Lon, Attr::Cmp],
                1,
                "Produz curva e queda fiáveis por cima da barreira.",
                "Produces reliable curl and dip over the defensive wall.",
            ),
            role(
                "Caçador de ressaltos",
                "Rebound Hunter",
                &[Attr::Ant, Attr::Acc, Attr::Fin, Attr::Otb],
                1,
                "Reage primeiro às defesas para a frente e aos desvios na barreira.",
                "Reacts first to parries and deflections off the wall.",
            ),
        ],
        thresholds: &[
            th(0, Attr::Fre, 15),
            th(0, Attr::Tec, 13),
            th(1, Attr::Ant, 12),
            th(1, Attr::Fin, 12),
        ],
        pitfalls_pt: &[
            "Deixar um marcador com nota 10 tentar remates de especulação a mais de 30 m.",
            "Não cobrir o corredor de ressalto saído da barreira.",
        ],
        pitfalls_en: &[
            "Letting a 10-rated taker fire speculative shots from 30+ m.",
            "Failing to cover the rebound lane off the wall.",
        ],
    },
    SetPieceRoutine {
        id: "defensive-wide-fk-line",
        category: SetPieceCategory::FreeKicks,
        name_pt: "Livre lateral defensivo — linha disciplinada e barreira equilibrada",
        name_en: "Defensive Wide Free Kick — Disciplined Line & Wall Balance",
        delivery_pt: "Linha defensiva coordenada e barreira mínima contra cruzamentos em ângulo de 22–38 m.",
        delivery_en: "Coordinated defensive line and minimal wall against angled crosses from 22–38 m.",
        setup_pt: "Usa uma barreira de 1–2 jogadores só para bloquear passes curtos/remates ao primeiro poste, mantém uma linha plana perto da entrada da área emparelhando os marcadores mais altos com os saltadores, e deixa 1 saída lá à frente.",
        setup_en: "Use a 1–2 man wall purely to block short passes/near-post drives, hold a flat line near the edge of the box matching tallest markers to jumpers, and leave 1 outlet high.",
        best_when_pt: "A defender livres laterais em que o adversário manda a bola para as costas da linha.",
        best_when_en: "Defending wide free kicks where opponents whip balls behind the line.",
        rest_defence_pt: "Uma saída à frente mantém os laterais adversários honestos e dá uma válvula de escape.",
        rest_defence_en: "One outlet forward keeps opposing full-backs honest and provides an escape valve.",
        roles: &[
            role(
                "Âncoras da linha defensiva",
                "Defensive Line Anchor",
                &[Attr::Pos, Attr::Cnt, Attr::Jum, Attr::Hea, Attr::Ant],
                2,
                "Mantêm a linha plana e recuam juntos quando o adversário bate o livre.",
                "Holds a flat line and drops together as the kicker strikes.",
            ),
            keeper(
                "Guarda-redes que segura",
                "Goalkeeper Claimer",
                &[Attr::Aer, Attr::Cmd, Attr::Dec, Attr::Han, Attr::Pos],
                "Decide com firmeza se segura as bolas que caem atrás da linha.",
                "Judges decisively whether to claim balls dropped behind the line.",
            ),
        ],
        thresholds: &[
            th(0, Attr::Pos, 12),
            th(0, Attr::Cnt, 12),
            th(0, Attr::Jum, 12),
            th(1, Attr::Aer, 13),
            th(1, Attr::Cmd, 13),
        ],
        pitfalls_pt: &[
            "Pôr 3–4 jogadores numa barreira lateral onde um remate direto é improvável.",
            "Defesas com Concentração baixa a subir tarde e a dar toda a gente em jogo.",
        ],
        pitfalls_en: &[
            "Putting 3–4 players in a wide wall where a direct shot is unlikely.",
            "Low-Concentration defenders stepping late and playing everyone onside.",
        ],
    },
    // ── Throw-ins ───────────────────────────────────────────────────────────────────────────
    SetPieceRoutine {
        id: "long-throw-box-overload",
        category: SetPieceCategory::ThrowIns,
        name_pt: "Lançamento longo para a zona de caos da pequena área",
        name_en: "Long Throw Into the Six-Yard Chaos Zone",
        delivery_pt: "Lançamento longo, tenso e rasante, para o corredor do primeiro poste / pequena área (Lançamentos Longos 15+).",
        delivery_en: "Flat, driven long throw hurled into the near-post / six-yard corridor (Long Throws 15+).",
        setup_pt: "Põe o jogador de maior Impulsão no primeiro poste para o desvio, 2 finalizadores ao centro/segundo poste, 1 rematador de primeira à entrada da área e 1 isco curto.",
        setup_en: "Put your highest Jumping Reach player at the near post for the flick-on, 2 finishers central/far post, 1 edge-of-box volleyer, and 1 short decoy.",
        best_when_pt: "Lançamentos no último terço com um especialista de Lançamentos Longos 15+ e alvos aéreos na área.",
        best_when_en: "Attacking-third throws with a 15+ Long Throws specialist and aerial box targets.",
        rest_defence_pt: "Mantém 2 defesas rápidos + 1 MC atrás — não há fora-de-jogo em lançamentos de linha lateral, por isso o adversário pode ficar lá à frente.",
        rest_defence_en: "Keep 2 rapid defenders + 1 CM back — throw-ins have NO offside, so opponents can camp high.",
        roles: &[
            role(
                "Especialista de lançamento longo",
                "Long-Throw Specialist",
                &[Attr::Lth, Attr::Str, Attr::Bal],
                1,
                "Gera distância rasante até à pequena área; abaixo de 14 a bola fica curta.",
                "Generates flat distance into the six-yard box; below 14 hangs too short.",
            ),
            role(
                "Alvo do desvio no primeiro poste",
                "Near-Post Flick-On Target",
                &[Attr::Jum, Attr::Hea, Attr::Bra, Attr::Str],
                1,
                "Desvia no primeiro contacto para a frente da baliza, onde os defesas estão de costas para a sua baliza.",
                "Glances first contact across goal where defenders face their own net.",
            ),
        ],
        thresholds: &[
            th(0, Attr::Lth, 15),
            th(0, Attr::Str, 12),
            th(1, Attr::Jum, 14),
            th(1, Attr::Hea, 12),
        ],
        pitfalls_pt: &[
            "Usar lançamentos longos com um marcador abaixo de 14 em Lançamentos Longos.",
            "Esquecer que o fora-de-jogo não existe nos lançamentos de linha lateral.",
        ],
        pitfalls_en: &[
            "Using long throws with a taker below 14 Long Throws.",
            "Forgetting offside does not apply on throw-ins.",
        ],
    },
    SetPieceRoutine {
        id: "short-triangle-switch",
        category: SetPieceCategory::ThrowIns,
        name_pt: "Triângulo curto para reter a bola e trocar para o flanco oposto",
        name_en: "Short Triangle Retention & Opposite-Flank Switch",
        delivery_pt: "Lançamento curto para os pés com passe de parede atrás ou por dentro para trocar o jogo longe da pressão.",
        delivery_en: "Short throw to feet with a bounce-pass back or inside to switch play away from pressure.",
        setup_pt: "Oferece 1 receptor curto para os pés, 1 médio no meio-espaço e 1 avançado a fixar a linha, para poderes devolver por dentro e trocar para o extremo isolado do lado oposto.",
        setup_en: "Offer 1 short receiver to feet, 1 half-space midfielder, and 1 forward pinning the line so you can bounce inside and switch to the isolated far-side winger.",
        best_when_pt: "Lançamentos no terço médio e defensivo, ou no ofensivo sem um especialista de lançamento longo.",
        best_when_en: "Middle- and defensive-third throws, or attacking throws without a long-throw taker.",
        rest_defence_pt: "Mantém 3 defesas + 1 MDC de trinco atrás da bola contra intercepções junto à linha lateral.",
        rest_defence_en: "Hold 3 defenders + 1 screening DM behind play against touchline interceptions.",
        roles: &[
            role(
                "Receptor curto",
                "Short Receiver",
                &[Attr::Fir, Attr::Cmp, Attr::Bal, Attr::Pas, Attr::Str],
                1,
                "Protege a bola sob pressão imediata junto à linha e devolve com limpeza.",
                "Shields the ball under immediate touchline pressure and lays off cleanly.",
            ),
            role(
                "Distribuidor no meio-espaço",
                "Half-Space Switcher",
                &[Attr::Pas, Attr::Vis, Attr::Dec, Attr::Tec],
                1,
                "Recebe o segundo passe e troca o jogo para o espaço livre.",
                "Takes the second pass and switches play into open grass.",
            ),
        ],
        thresholds: &[
            th(0, Attr::Fir, 12),
            th(0, Attr::Cmp, 12),
            th(1, Attr::Pas, 13),
            th(1, Attr::Vis, 12),
        ],
        pitfalls_pt: &[
            "Atirar às cegas para trás sob pressão alta sem uma linha de passe segura para o DC/GR.",
            "Amontoar 4+ jogadores na linha lateral do lançamento sem ninguém para onde trocar.",
        ],
        pitfalls_en: &[
            "Throwing blindly backwards under a high press without a safe CB/GK lane.",
            "Crowding 4+ players onto the throw-in sideline with nobody left to switch to.",
        ],
    },
    SetPieceRoutine {
        id: "defensive-throw-touchline-lock",
        category: SetPieceCategory::ThrowIns,
        name_pt: "Lançamento defensivo — pressão encostada à linha lateral",
        name_en: "Defensive Throw-In Touchline Press Lock",
        delivery_pt: "Armadilha de marcação do lado da bola que encosta os lançamentos adversários à linha lateral.",
        delivery_en: "Ball-side marking trap pinning opposing throws against the touchline.",
        setup_pt: "Marca individualmente de perto cada receptor curto a menos de 15 m, põe 1 MC a cortar a troca para dentro e mantém os defesas do lado contrário fechados contra desvios pela linha.",
        setup_en: "Man-mark every short receiver within 15 m tightly, position 1 CM to cut off the inward switch, and keep far-side defenders tucked narrow against flick-ons down the line.",
        best_when_pt: "A defender lançamentos adversários no seu terço ou no meio-campo, onde a linha lateral funciona como mais um defesa.",
        best_when_en: "Defending opposing throws in their own or middle third where the sideline acts as an extra defender.",
        rest_defence_pt: "Mantém profundidade contra lançamentos pela linha lateral, já que o fora-de-jogo não se aplica.",
        rest_defence_en: "Hold depth against throws down the touchline since offside does not apply.",
        roles: &[
            role(
                "Marcadores apertados do lado da bola",
                "Ball-Side Tight Markers",
                &[Attr::Mar, Attr::Ant, Attr::Acc, Attr::Agg, Attr::Wor],
                2,
                "Negam as paredes fáceis e forçam lançamentos disputados no ar pela linha.",
                "Deny easy bounce-passes and force contested aerial throws down the line.",
            ),
            role(
                "Varredor do corredor lateral",
                "Line-Channel Sweeper",
                &[Attr::Pos, Attr::Pac, Attr::Jum, Attr::Hea, Attr::Cnt],
                1,
                "Cobre as costas do lateral contra lançamentos rápidos pelo corredor.",
                "Covers behind the full-back against quick throws down the channel.",
            ),
        ],
        thresholds: &[
            th(0, Attr::Mar, 12),
            th(0, Attr::Ant, 12),
            th(1, Attr::Pos, 12),
            th(1, Attr::Pac, 12),
        ],
        pitfalls_pt: &[
            "Comprometer todos os MC com a linha lateral e deixar o pivô central livre para trocar.",
            "Tentar uma armadilha de fora-de-jogo num lançamento de linha lateral.",
        ],
        pitfalls_en: &[
            "Over-committing every CM to the touchline and leaving the central pivot free to switch.",
            "Trying to play an offside trap on a throw-in.",
        ],
    },
];

/// All routines of one category, in catalogue order.
pub fn routines_in(category: SetPieceCategory) -> impl Iterator<Item = &'static SetPieceRoutine> {
    SET_PIECE_ROUTINES.iter().filter(move |r| r.category == category)
}

pub fn routine_by_id(id: &str) -> Option<&'static SetPieceRoutine> {
    SET_PIECE_ROUTINES.iter().find(|r| r.id == id)
}

pub fn category_info(category: SetPieceCategory) -> &'static SetPieceCategoryInfo {
    SET_PIECE_CATEGORIES
        .iter()
        .find(|c| c.category == category)
        .expect("every category has an entry")
}
