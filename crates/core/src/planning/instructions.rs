//! Team and player instructions for generated tactics: the settings the best tested tactics share
//! (`data::tested`), a few exceptions for what this squad can't do, and few player instructions.

use crate::data::pi_rules::{pi_allowed, pi_conflicts};
use crate::data::tested::TESTED_TIS;
use crate::data::{l, role_by_id, slot_info, ti_by_key, ti_val, TEAM_INSTRUCTIONS};
use crate::engine::insights::sp_aerial;
use crate::engine::scoring::complexity_of;
use crate::types::{
    Attr, AttrLookup, Expectation, Lang, Mentality, Player, PosGroup, Role, RoleTag, Side,
    SlotAssignment, SlotMeta, Tactic,
};
use std::collections::{BTreeMap, HashMap};

pub struct GeneratedTis {
    pub ti: BTreeMap<String, usize>,
    pub reasons: BTreeMap<String, String>,
    pub ment: Mentality,
    pub ment_why: String,
}

impl GeneratedTis {
    /// Sets an instruction and its reason; the game default is stored as "not set".
    fn set(&mut self, key: &str, opt: usize, why: impl Into<String>) {
        if ti_by_key(key).is_some_and(|d| d.def == opt) {
            self.ti.remove(key);
        } else {
            self.ti.insert(key.to_string(), opt);
        }
        self.reasons.insert(key.to_string(), why.into());
    }
}

/// A starter with his slot and roles.
struct Starter<'a> {
    idx: usize,
    p: &'a Player,
    slot: SlotMeta,
    ip: &'static Role,
    oop: &'static Role,
}

fn starters<'a>(t: &Tactic, players: &'a [Player]) -> Vec<Starter<'a>> {
    let by_id: HashMap<&str, &Player> = players.iter().map(|p| (p.id.as_str(), p)).collect();
    t.slots
        .iter()
        .enumerate()
        .filter_map(|(idx, s)| {
            Some(Starter {
                idx,
                p: s.pid.as_deref().and_then(|id| by_id.get(id).copied())?,
                slot: slot_info(&t.ip_form, &s.ip_code)?,
                ip: role_by_id(&s.ip)?,
                oop: role_by_id(&s.oop)?,
            })
        })
        .collect()
}

pub(super) fn avg_of_player(p: &Player, attrs: &[Attr]) -> Option<f64> {
    let (mut s, mut n) = (0.0f64, 0usize);
    for &k in attrs {
        if let Some(v) = p.attr(k) {
            s += v as f64;
            n += 1;
        }
    }
    (n > 0).then(|| s / n as f64)
}

/// Average of `attrs` over the starters matching `pick`.
fn avg_where(
    xi: &[Starter<'_>],
    pick: impl Fn(&Starter<'_>) -> bool,
    attrs: &[Attr],
) -> Option<f64> {
    let vals: Vec<f64> = xi
        .iter()
        .filter(|x| pick(x))
        .filter_map(|x| avg_of_player(x.p, attrs))
        .collect();
    (!vals.is_empty()).then(|| vals.iter().sum::<f64>() / vals.len() as f64)
}

pub fn generate_tis(t: &Tactic, players: &[Player], exp: Expectation, lang: Lang) -> GeneratedTis {
    let xi = starters(t, players);
    let ment = exp.mentality();
    let mut out = GeneratedTis {
        ti: BTreeMap::new(),
        reasons: BTreeMap::new(),
        ment,
        ment_why: match lang {
            Lang::Pt => format!(
                "{}: {}. A mentalidade altera tanto o risco/largura/ritmo com bola como a altura base da linha e pressão sem bola.",
                exp.label(lang),
                ment.as_str()
            ),
            Lang::En => format!(
                "{}: {}. Mentality shifts both in-possession risk/width/tempo and out-of-possession line/press baseline.",
                exp.label(lang),
                ment.as_str()
            ),
        },
    };
    let default_why = l(
        lang,
        "Fica no normal: em testes, menos instruções deram mais pontos.",
        "Left on default: in tests, fewer instructions scored more points.",
    );
    for d in &TEAM_INSTRUCTIONS {
        out.set(d.key, d.def, default_why);
    }
    for x in &TESTED_TIS {
        out.set(x.key, x.opt, l(lang, x.pt, x.en));
    }
    adapt_to_attack(&mut out, &xi, lang);
    adapt_to_defence(&mut out, t, &xi, exp, lang);
    trim_to_complexity(&mut out, t, &xi, lang);
    out
}

/// In-possession choices shaped by both the formation and what these players do best.
fn adapt_to_attack(out: &mut GeneratedTis, xi: &[Starter<'_>], lang: Lang) {
    adapt_passing_and_width(out, xi, lang);
    adapt_final_third(out, xi, lang);
    adapt_buildup_and_flanks(out, xi, lang);
}

fn adapt_passing_and_width(out: &mut GeneratedTis, xi: &[Starter<'_>], lang: Lang) {
    let outfield = |x: &Starter<'_>| x.slot.group != PosGroup::Gk;
    let tech = avg_where(xi, outfield, &[Attr::Pas, Attr::Tec, Attr::Fir, Attr::Cmp]);
    let pace = avg_where(xi, outfield, &[Attr::Pac, Attr::Acc]);
    let technical_slow = matches!((tech, pace), (Some(te), Some(pa)) if te >= 13.0 && pa < 12.5);
    if technical_slow {
        out.set(
            "passing",
            2,
            l(
                lang,
                "XI mais técnico do que rápido: passe equilibrado em vez de directo.",
                "XI is more technical than quick: balanced passing instead of direct.",
            ),
        );
        out.set(
            "tempo",
            3,
            l(
                lang,
                "Equipa técnica: ritmo alto em vez de muito alto preserva a precisão no passe curto.",
                "Technical side: higher tempo rather than much higher keeps short passes accurate.",
            ),
        );
    } else {
        out.set(
            "passing",
            3,
            l(
                lang,
                "Passe mais directo: as melhores táticas testadas no FM27 jogam directo.",
                "More direct passing: the best tested FM27 tactics play direct.",
            ),
        );
    }

    let has_wide_forwards = xi.iter().any(|x| x.slot.group == PosGroup::AmLr);
    let striker_count = xi.iter().filter(|x| x.slot.group == PosGroup::St).count();
    if striker_count >= 2 || !has_wide_forwards {
        out.set(
            "width",
            0,
            l(
                lang,
                "Ataque muito estreito: combina com frente compacta e lidera os testes.",
                "Much narrower attack: fits a compact front line and leads in tests.",
            ),
        );
    } else {
        out.set(
            "width",
            1,
            l(
                lang,
                "Ataque ligeiramente estreito: mantém combinações curtas sem abafar os extremos.",
                "Narrower attack: keeps combinations close without suffocating the wingers.",
            ),
        );
    }
}

fn adapt_final_third(out: &mut GeneratedTis, xi: &[Starter<'_>], lang: Lang) {
    let front = |x: &Starter<'_>| {
        matches!(
            x.slot.group,
            PosGroup::St | PosGroup::AmLr | PosGroup::Amc | PosGroup::MLr
        )
    };
    let strikers = |x: &Starter<'_>| x.slot.group == PosGroup::St;
    let has_target = xi.iter().any(|x| x.ip.id == "tf");
    let st_aerial = avg_where(xi, strikers, &[Attr::Hea, Attr::Jum, Attr::Str]);
    if has_target || st_aerial.is_some_and(|v| v >= 13.5) {
        out.set(
            "crossing",
            1,
            l(
                lang,
                "Ponta-de-lança forte no ar: cruzamentos variados em vez de só rasteiros.",
                "Striker strong in the air: mixed crosses instead of low only.",
            ),
        );
    } else {
        out.set(
            "crossing",
            0,
            l(
                lang,
                "Cruzamentos rasteiros: a escolha das melhores táticas testadas.",
                "Low crosses: the choice of the top tested tactics.",
            ),
        );
    }
    if avg_where(xi, front, &[Attr::Dri, Attr::Agi]).is_some_and(|v| v <= 10.0) {
        let why = l(
            lang,
            "Drible fraco na frente: fica no normal.",
            "Weak dribbling up front: left on default.",
        );
        out.set("dribbling", 1, why);
    }
    if avg_where(xi, front, &[Attr::Pac, Attr::Acc]).is_some_and(|v| v >= 13.0) {
        let why = l(
            lang,
            "Ataque rápido: passe para o espaço.",
            "Quick attack: pass into space.",
        );
        out.set("reception", 0, why);
    }
}

fn adapt_buildup_and_flanks(out: &mut GeneratedTis, xi: &[Starter<'_>], lang: Lang) {
    let back = |x: &Starter<'_>| matches!(x.slot.group, PosGroup::Gk | PosGroup::Dc);
    if avg_where(xi, back, &[Attr::Pas, Attr::Cmp, Attr::Fir]).is_some_and(|v| v >= 11.0) {
        let why = l(
            lang,
            "Guarda-redes e centrais seguros com bola: saída curta pelos centrais.",
            "Keeper and centre-backs comfortable on the ball: short build-up through CBs.",
        );
        out.set("goal_kicks", 0, why);
        out.set("gk_target", 0, why);
    }

    let flank = |side: Side| {
        let on_flank = |x: &Starter<'_>| {
            x.slot.side == side && !matches!(x.slot.group, PosGroup::Gk | PosGroup::Dc)
        };
        avg_where(
            xi,
            on_flank,
            &[Attr::Dri, Attr::Cro, Attr::Pas, Attr::Acc, Attr::Otb],
        )
    };
    if let (Some(left), Some(right)) = (flank(Side::L), flank(Side::R)) {
        if left - right >= 1.3 {
            out.set(
                "progress",
                0,
                l(
                    lang,
                    "O teu lado esquerdo é mais forte.",
                    "Your left side is stronger.",
                ),
            );
        } else if right - left >= 1.3 {
            out.set(
                "progress",
                3,
                l(
                    lang,
                    "O teu lado direito é mais forte.",
                    "Your right side is stronger.",
                ),
            );
        }
    }

    let mut aerial: Vec<f64> = xi
        .iter()
        .filter(|x| x.slot.group != PosGroup::Gk)
        .map(|x| sp_aerial(x.p) as f64)
        .collect();
    aerial.sort_by(|a, b| b.total_cmp(a));
    aerial.truncate(4);
    if aerial.len() == 4 && aerial.iter().sum::<f64>() / 4.0 >= 14.0 {
        let why = l(
            lang,
            "Quatro jogadores fortes no ar: procura cantos e livres.",
            "Four players strong in the air: go for corners and free kicks.",
        );
        out.set("set_pieces", 2, why);
    }
}

/// Out-of-possession choices for energy, pace, aerial strength and defensive shape.
fn adapt_to_defence(
    out: &mut GeneratedTis,
    t: &Tactic,
    xi: &[Starter<'_>],
    exp: Expectation,
    lang: Lang,
) {
    let outfield = |x: &Starter<'_>| x.slot.group != PosGroup::Gk;
    let centre_back = |x: &Starter<'_>| x.slot.group == PosGroup::Dc;

    let energy = avg_where(xi, outfield, &[Attr::Wor, Attr::Sta, Attr::Acc, Attr::Agg]);
    if energy.is_some_and(|v| v >= 14.0) {
        let why = l(
            lang,
            "Muita energia no XI: pressiona mais.",
            "Plenty of energy in the XI: press more.",
        );
        out.set("trigger", 3, why);
    } else if energy.is_some_and(|v| v <= 10.5) {
        let why = l(
            lang,
            "Pouca energia no XI: pressiona menos.",
            "Little energy in the XI: press less.",
        );
        out.set("trigger", 1, why);
        if exp == Expectation::Low {
            out.set(
                "loe",
                1,
                l(
                    lang,
                    "Luta pela manutenção com pouca energia: bloco médio.",
                    "Relegation battle with low energy: mid block.",
                ),
            );
        }
    }
    if avg_where(xi, centre_back, &[Attr::Pac, Attr::Acc]).is_some_and(|v| v <= 10.5) {
        let why = l(
            lang,
            "Centrais lentos: linha ainda mais baixa para proteger as costas.",
            "Slow centre-backs: an even lower line protects the space behind.",
        );
        out.set("dline", 0, why);
    }
    let oop_cbs = t
        .slots
        .iter()
        .filter(|s| slot_info(&t.oop_form, &s.oop_code).is_some_and(|m| m.group == PosGroup::Dc))
        .count();
    let cb_aerial = avg_where(xi, centre_back, &[Attr::Hea, Attr::Jum, Attr::Str]);
    if cb_aerial.is_some_and(|v| v >= 13.5 || (oop_cbs >= 3 && v >= 12.0)) {
        let why = l(
            lang,
            "Área bem protegida no ar: convida cruzamentos.",
            "Box well protected in the air: invite crosses.",
        );
        out.set("cross_eng", 0, why);
    }
}

/// Resets the least important generic instructions until the tactic fits what this XI can handle
/// (the limit `audit.rs` uses), preserving squad-specific adaptations as long as possible.
fn trim_to_complexity(out: &mut GeneratedTis, t: &Tactic, xi: &[Starter<'_>], lang: Lang) {
    const TRIM_ORDER: [&str; 9] = [
        "gk_target",
        "goal_kicks",
        "cross_eng",
        "long_shots",
        "dribbling",
        "progress",
        "set_pieces",
        "reception",
        "trigger",
    ];
    if xi.len() < 8 {
        return;
    }
    let iq_attrs = [
        Attr::Dec,
        Attr::Ant,
        Attr::Tea,
        Attr::Pos,
        Attr::Otb,
        Attr::Cnt,
    ];
    let cap = match avg_where(xi, |_| true, &iq_attrs) {
        Some(v) if v >= 14.0 => 16.0_f32,
        Some(v) if v >= 12.0 => 12.0,
        Some(v) if v >= 10.0 => 9.0,
        _ => 6.0,
    };
    let mut probe = t.clone();
    probe.ment = out.ment;
    probe.ti = out.ti.clone();
    for key in TRIM_ORDER {
        if complexity_of(&probe, lang).cx <= cap {
            break;
        }
        let Some(def) = ti_by_key(key).map(|d| d.def) else {
            continue;
        };
        if probe.ti.remove(key).is_some() {
            let why = l(
                lang,
                "Fica no normal para não ultrapassar a complexidade que este XI aguenta.",
                "Left on default so the tactic stays within what this XI can handle.",
            );
            out.set(key, def, why);
        }
    }
}

/// Most player instructions change nothing measurable in FM27 tests, so only a few are given.
const MAX_PIS: usize = 8;
const MAX_PIS_PER_PLAYER: usize = 2;

struct PiPlan<'t> {
    slots: &'t mut [SlotAssignment],
    total: usize,
}

impl PiPlan<'_> {
    fn add(&mut self, x: &Starter<'_>, pi: &str) {
        let pis = &mut self.slots[x.idx].pis;
        let clashes = pi_conflicts(pi);
        let blocked = pis.iter().any(|e| e == pi || clashes.contains(&e.as_str()));
        if self.total < MAX_PIS
            && pis.len() < MAX_PIS_PER_PLAYER
            && !blocked
            && pi_allowed(pi, x.slot.group)
        {
            pis.push(pi.to_string());
            self.total += 1;
        }
    }
}

/// Replaces the tactic's player instructions.
pub(super) fn assign_pis(t: &mut Tactic, players: &[Player]) {
    let xi = starters(t, players);
    let presses = ti_val(t, "loe") >= 1 || ti_val(t, "trigger") >= 2;
    let squad_level = squad_level(players);
    for s in &mut t.slots {
        s.pis.clear();
    }
    let mut plan = PiPlan {
        slots: &mut t.slots,
        total: 0,
    };

    // The leading tactics keep their centre-backs from chasing the press.
    for x in xi.iter().filter(|x| x.slot.group == PosGroup::Dc) {
        plan.add(x, "Press less");
    }
    hold_position(&mut plan, &xi);
    for x in &xi {
        if needs_fewer_risks(x, squad_level) {
            plan.add(x, "Take fewer risks");
        }
        if presses && is_tired_presser(x, squad_level) {
            plan.add(x, "Press less");
        }
    }
}

/// Keeps someone back: the deepest midfielder or full-back when fewer than three players stay
/// behind the ball, and any slow one who isn't meant to attack.
fn hold_position(plan: &mut PiPlan<'_>, xi: &[Starter<'_>]) {
    let stays = |x: &Starter<'_>| x.ip.has_tag(RoleTag::Rd) || x.ip.has_tag(RoleTag::ToCb);
    let covering = xi
        .iter()
        .filter(|x| x.slot.group != PosGroup::Gk && stays(x))
        .count();
    if covering < 3 {
        let deepest = xi
            .iter()
            .filter(|x| {
                matches!(
                    x.slot.group,
                    PosGroup::Dm | PosGroup::Mc | PosGroup::DLr | PosGroup::WbLr
                ) && !x.ip.has_tag(RoleTag::Adv)
            })
            .min_by(|a, b| stays(a).cmp(&stays(b)).then(a.slot.y.total_cmp(&b.slot.y)));
        if let Some(x) = deepest {
            plan.add(x, "Hold position");
        }
    }
    for x in xi {
        let slow = avg_of_player(x.p, &[Attr::Pac, Attr::Acc]).is_some_and(|v| v <= 9.5);
        if slow
            && matches!(x.slot.group, PosGroup::Dm | PosGroup::DLr | PosGroup::WbLr)
            && !x.ip.has_tag(RoleTag::Adv)
            && !x.ip.has_tag(RoleTag::Run)
        {
            plan.add(x, "Hold position");
        }
    }
}

/// Deep player clearly below the squad's level on the ball.
fn needs_fewer_risks(x: &Starter<'_>, squad_level: f64) -> bool {
    matches!(
        x.slot.group,
        PosGroup::Dc | PosGroup::Dm | PosGroup::DLr | PosGroup::WbLr
    ) && !x.ip.has_tag(RoleTag::Cr)
        && !x.ip.has_tag(RoleTag::Adv)
        && avg_of_player(x.p, &[Attr::Pas, Attr::Cmp])
            .is_some_and(|v| v <= 9.0 && v <= squad_level - 1.0)
}

/// Player without the stamina to press all match.
fn is_tired_presser(x: &Starter<'_>, squad_level: f64) -> bool {
    !matches!(x.slot.group, PosGroup::Gk | PosGroup::Dc)
        && !x.oop.has_tag(RoleTag::Hp)
        && x.p
            .attr(Attr::Sta)
            .is_some_and(|v| v <= 8.5 && f64::from(v) <= squad_level - 1.5)
}

/// Average level of the 18 best players, without goalkeepers.
fn squad_level(players: &[Player]) -> f64 {
    let mut top: Vec<(&Player, f64)> = players
        .iter()
        .map(|p| (p, avg_of_player(p, &Attr::ALL).unwrap_or(0.0)))
        .collect();
    top.sort_by(|a, b| b.1.total_cmp(&a.1));
    top.truncate(18);
    let attrs = [
        Attr::Pas,
        Attr::Tec,
        Attr::Dec,
        Attr::Pac,
        Attr::Acc,
        Attr::Sta,
        Attr::Wor,
    ];
    let vals: Vec<f64> = top
        .iter()
        .filter(|(p, _)| !p.is_only_gk())
        .filter_map(|(p, _)| avg_of_player(p, &attrs))
        .collect();
    if vals.is_empty() {
        10.0
    } else {
        vals.iter().sum::<f64>() / vals.len() as f64
    }
}
