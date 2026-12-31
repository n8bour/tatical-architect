//! "Sell at peak": an estimated sell signal per squad player.
//!
//! Every threshold is a heuristic, not a game rule: the signal says "this player is past (or
//! near) the age where value stops growing, has little room left to improve, and still has a
//! contract long enough to command a fee".

use super::scouting::months_until;
use super::snapshots::ScoutBaseline;
use crate::types::{Attr, AttrLookup, Player, PosGroup};

/// Maximum PA − CA for a player to count as having reached the ceiling.
const CEILING_GAP: i32 = 5;
/// Maximum PA − CA for a player one year short of the peak age to be worth watching.
const WATCH_GAP: i32 = 10;
/// Months left on the contract below which the transfer fee starts to fall.
const FEE_MONTHS: i32 = 12;
/// Average of Pace and Acceleration from which a wide player relies on speed.
const PACE_RELIANT: f32 = 14.0;

/// Which rule set the peak age (`SellReason::Age::peak`) came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeakKind {
    Goalkeeper,
    CentreBack,
    /// Wide player (wing-back, full-back, wide midfielder or winger) whose average of Pace and
    /// Acceleration is at least 14: an estimate that speed fades earlier.
    PaceWide,
    Other,
}

impl PeakKind {
    pub const fn peak_age(self) -> u8 {
        match self {
            Self::Goalkeeper => 32,
            Self::CentreBack => 30,
            Self::PaceWide => 28,
            Self::Other => 29,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SellLevel {
    Watch,
    SellNow,
}

/// A fact behind the signal; the app renders it in the user's language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SellReason {
    /// Age against the peak age of the player's position group.
    Age { age: u8, peak: u8, kind: PeakKind },
    /// PA − CA.
    Gap(i32),
    /// Contract with at least 12 months left: a fee is still obtainable.
    FeeHolds { months: i32 },
    /// Contract with under 12 months left: the fee is falling.
    FeeFalling { months: i32 },
    /// Change in value since the baseline reading dated `since`.
    ValueTrend { delta: i64, since: String },
    /// Durability modifier from Natural Fitness and Professionalism (EBFM/Cleon).
    Durability { nat: u8, prof: Option<u8>, shift: i8 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SellSignal {
    pub level: SellLevel,
    pub reasons: Vec<SellReason>,
}

/// Position group codes the player is natural at, else every listed one (`D_LR:L` -> `D_LR`).
fn base_groups(p: &Player) -> impl Iterator<Item = &str> {
    let tokens = if p.nat_pos.is_empty() {
        &p.pos
    } else {
        &p.nat_pos
    };
    tokens.iter().map(|t| t.split(':').next().unwrap_or(t))
}

fn is_pace_reliant(p: &Player) -> bool {
    match (p.attr(Attr::Pac), p.attr(Attr::Acc)) {
        (Some(pac), Some(acc)) => (pac + acc) / 2.0 >= PACE_RELIANT,
        _ => false,
    }
}

pub fn peak_kind(p: &Player) -> PeakKind {
    let groups: Vec<&str> = base_groups(p).collect();
    let wide = groups
        .iter()
        .any(|g| PosGroup::from_code(g).is_some_and(PosGroup::is_wide_group));
    if groups.contains(&"GK") {
        PeakKind::Goalkeeper
    } else if wide && is_pace_reliant(p) {
        PeakKind::PaceWide
    } else if groups.contains(&"DC") {
        PeakKind::CentreBack
    } else {
        PeakKind::Other
    }
}

/// Id the squad player is filed under in a snapshot (`stable_id` without the `id` fallback,
/// which for a squad is not the save's id).
fn snapshot_id(p: &Player) -> Option<&str> {
    [p.uniq.as_deref(), p.uid.as_deref(), p.meta.uid.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty())
}

fn value_trend(p: &Player, baseline: Option<&ScoutBaseline>) -> Option<SellReason> {
    let baseline = baseline?;
    let delta = baseline.value_change(snapshot_id(p)?, p.value)?;
    Some(SellReason::ValueTrend {
        delta,
        since: baseline.date.clone(),
    })
}

/// Durability shift from extreme Natural Fitness (+ Professionalism for delayed aging).
/// Only applies when `Attr::Nat` is explicitly populated.
fn durability_shift(p: &Player) -> Option<(u8, Option<u8>, i8)> {
    let nat_f = p.attr(Attr::Nat)?;
    let nat = nat_f.round().clamp(1.0, 20.0) as u8;
    let prof = p
        .pers
        .get("professionalism")
        .or_else(|| p.pers.get("pro"))
        .map(|v| v.round().clamp(1.0, 20.0) as u8);
    if nat >= 16 && prof.is_some_and(|pr| pr >= 15) {
        Some((nat, prof, 1))
    } else if nat <= 8 {
        Some((nat, prof, -1))
    } else {
        None
    }
}

/// Sell signal of a squad player; `None` when there is none or age, CA or PA are unknown.
/// An unknown contract end or `game_date` neither blocks the fee test nor adds a reason.
/// Matching `baseline` is done by the player's `uniq`/`uid` only, never by name.
pub fn sell_signal(
    p: &Player,
    game_date: Option<&str>,
    baseline: Option<&ScoutBaseline>,
) -> Option<SellSignal> {
    if p.loan == Some(true) {
        return None;
    }
    let age = p.age?;
    let gap = (p.pa? - p.ca?).round() as i32;
    let kind = peak_kind(p);
    let dur = durability_shift(p);
    let shift = dur.map_or(0, |(_, _, s)| s);
    let peak = (kind.peak_age() as i8 + shift).max(25) as u8;
    let months = game_date
        .zip(p.end.as_deref())
        .and_then(|(date, end)| months_until(end, date));
    let fee_falling = months.is_some_and(|m| m < FEE_MONTHS);

    let at_peak = age >= f32::from(peak);
    let at_ceiling = gap <= CEILING_GAP;
    let level = if at_peak && at_ceiling && !fee_falling {
        SellLevel::SellNow
    } else if (age >= f32::from(peak) - 1.0 && gap <= WATCH_GAP) || (at_peak && at_ceiling) {
        SellLevel::Watch
    } else {
        return None;
    };

    let mut reasons = vec![
        SellReason::Age {
            age: age.floor() as u8,
            peak,
            kind,
        },
        SellReason::Gap(gap),
    ];
    if let Some((nat, prof, shift)) = dur {
        reasons.push(SellReason::Durability { nat, prof, shift });
    }
    reasons.extend(months.map(|months| {
        if fee_falling {
            SellReason::FeeFalling { months }
        } else {
            SellReason::FeeHolds { months }
        }
    }));
    reasons.extend(value_trend(p, baseline));
    Some(SellSignal { level, reasons })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATE: &str = "2026-07-01";

    /// 29-year-old midfielder at his ceiling with a long contract: the baseline "sell now".
    fn player(pos: &str, age: f32) -> Player {
        let mut p = Player {
            pos: vec![pos.into()],
            age: Some(age),
            ca: Some(150.0),
            pa: Some(152.0),
            end: Some("2029-06-30".into()),
            ..Player::default()
        };
        p.a.insert(Attr::Pac, 10.0);
        p.a.insert(Attr::Acc, 10.0);
        p
    }

    fn level(p: &Player) -> Option<SellLevel> {
        sell_signal(p, Some(DATE), None).map(|s| s.level)
    }

    #[test]
    fn peak_age_depends_on_position() {
        assert_eq!(level(&player("GK", 30.0)), None);
        assert_eq!(level(&player("GK", 31.0)), Some(SellLevel::Watch));
        assert_eq!(level(&player("GK", 32.0)), Some(SellLevel::SellNow));
        assert_eq!(level(&player("DC", 29.0)), Some(SellLevel::Watch));
        assert_eq!(level(&player("DC", 30.0)), Some(SellLevel::SellNow));
        assert_eq!(level(&player("MC", 28.0)), Some(SellLevel::Watch));
        assert_eq!(level(&player("MC", 29.0)), Some(SellLevel::SellNow));
    }

    #[test]
    fn fast_wide_player_peaks_at_28_but_slow_or_central_does_not() {
        let mut winger = player("AM_LR:R", 28.0);
        winger.a.insert(Attr::Pac, 16.0);
        winger.a.insert(Attr::Acc, 12.0);
        assert_eq!(level(&winger), Some(SellLevel::SellNow));
        winger.a.insert(Attr::Acc, 11.0);
        assert_eq!(level(&winger), Some(SellLevel::Watch));
        let mut striker = player("ST", 28.0);
        striker.a.insert(Attr::Pac, 18.0);
        striker.a.insert(Attr::Acc, 18.0);
        assert_eq!(level(&striker), Some(SellLevel::Watch));
    }

    #[test]
    fn natural_positions_decide_the_group() {
        let mut p = player("DC", 28.0);
        p.pos.push("D_LR:L".into());
        p.nat_pos = vec!["DC".into()];
        p.a.insert(Attr::Pac, 18.0);
        p.a.insert(Attr::Acc, 18.0);
        assert_eq!(peak_kind(&p), PeakKind::CentreBack);
        p.nat_pos.clear();
        assert_eq!(peak_kind(&p), PeakKind::PaceWide);
    }

    #[test]
    fn ceiling_is_pa_minus_ca_of_at_most_5() {
        let mut p = player("MC", 29.0);
        p.pa = Some(155.0);
        assert_eq!(level(&p), Some(SellLevel::SellNow));
        p.pa = Some(156.0);
        assert_eq!(level(&p), Some(SellLevel::Watch));
        p.pa = Some(160.0);
        assert_eq!(level(&p), Some(SellLevel::Watch));
        p.pa = Some(161.0);
        assert_eq!(level(&p), None);
        p.age = Some(27.0);
        p.pa = Some(152.0);
        assert_eq!(level(&p), None);
    }

    #[test]
    fn fee_needs_twelve_months_left() {
        let mut p = player("MC", 29.0);
        p.end = Some("2027-07-01".into());
        assert_eq!(level(&p), Some(SellLevel::SellNow));
        p.end = Some("2027-06-30".into());
        let signal = sell_signal(&p, Some(DATE), None).unwrap();
        assert_eq!(signal.level, SellLevel::Watch);
        assert!(signal
            .reasons
            .contains(&SellReason::FeeFalling { months: 11 }));
    }

    #[test]
    fn unknown_inputs() {
        let mut p = player("MC", 29.0);
        p.pa = None;
        assert_eq!(level(&p), None);
        let mut p = player("MC", 29.0);
        p.age = None;
        assert_eq!(level(&p), None);

        let mut p = player("MC", 29.0);
        p.end = None;
        let signal = sell_signal(&p, Some(DATE), None).unwrap();
        assert_eq!(signal.level, SellLevel::SellNow);
        assert_eq!(signal.reasons.len(), 2);
        p.end = Some("30/06/2027".into());
        assert_eq!(level(&p), Some(SellLevel::SellNow));
        assert_eq!(
            sell_signal(&p, None, None).unwrap().level,
            SellLevel::SellNow
        );
    }

    #[test]
    fn loaned_in_players_have_no_sell_signal_and_meta_uid_matches_baseline() {
        let mut p = player("MC", 29.0);
        p.loan = Some(true);
        assert_eq!(level(&p), None);

        p.loan = None;
        p.uniq = Some(" ".into());
        p.uid = None;
        p.meta.uid = Some("42".into());
        assert_eq!(snapshot_id(&p), Some("42"));
    }
}
