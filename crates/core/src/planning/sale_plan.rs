//! Sale plan: which players of the user's club to sell, at what price and to whom.
//!
//! The market rules (squad-quality band, price limit, intermediary ladder, contract discount)
//! come from the FM-Arena study "FM 27 - Beyond the match engine" (thread 742). fmsave reads
//! neither other clubs' shortlists nor most budgets, so every buyer here is an estimate.

use super::scouting::{date_to_days, join_likelihood};
use super::sell_peak::{sell_signal, SellLevel};
use super::snapshots::ScoutBaseline;
use crate::types::{Lang, ScoutContext, ScoutDb, ScoutPlayer, ScoutPosKey};
use std::collections::HashMap;

/// A club's squad quality is the average CA of its best 12 players.
const QUALITY_PLAYERS: usize = 12;
/// Players a club needs in the save before its squad quality means anything.
const MIN_SQUAD: usize = 18;
/// A first-team target must reach this share of the squad quality.
const FIRST_TEAM_SHARE: f64 = 0.96;
/// Above this multiple of the requirement the player is "too good" and gets skipped.
const TOO_GOOD: f64 = 1.2;
/// How fast a club's price limit grows with the player's margin over the requirement.
const LIMIT_SLOPE: f64 = 8.0;
/// 90th percentile of bids over value in the study: no estimate goes above it.
const MAX_OVER_VALUE: f64 = 2.2;
/// Most a club can pay, as a share of its 12 most valuable players: twice the transfer budget
/// (the intermediary's own limit), which peaked near 6% of that value at the five biggest
/// clubs of a real save.
const SPEND_SHARE: f64 = 0.12;
/// One step down the intermediary's price ladder.
const LADDER_STEP: f64 = 0.75;
/// Position rating (1-20) from which a player counts as an option there.
const NATURAL: u8 = 18;
/// Willingness (0-100) under which a club is not worth approaching.
const MIN_JOIN: u8 = 35;
const MAX_BUYERS: usize = 5;
/// Contract days under which the value starts to fall.
const FULL_VALUE_DAYS: i64 = 450;
/// Contract days under which he can talk to other clubs, so a renewal is no longer a safe plan.
const LAST_MONTHS_DAYS: i64 = 180;
/// Players under this share of the squad quality are left out unless someone bids for them.
const LISTED_SHARE: f64 = 0.75;
/// A sell-on buyout needs the player to be 30 or younger at least 90 days after the move.
pub(super) const SELL_ON_MAX_AGE: u16 = 29;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SaleAdvice {
    Sell,
    /// Worth selling, but a new contract first brings his value back up.
    RenewFirst,
    /// Neither needed nor surplus: sell only at the asking price.
    Listen,
    Keep,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaleReason {
    /// The "sell at peak" signal says sell now.
    AtPeak,
    /// The "sell at peak" signal says watch.
    NearPeak,
    /// Others are ahead of him in every position he plays.
    Surplus {
        ahead: usize,
    },
    FirstChoice,
    /// Young with room to grow (PA − CA).
    Prospect {
        gap: i32,
    },
    /// Contract short enough to lower his value; `uplift` = most a renewal could add, in %.
    ShortContract {
        days: i64,
        uplift: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Buyer {
    pub club: String,
    pub club_uid: String,
    pub nat: Option<i32>,
    /// Estimated most this club would pay.
    pub limit: i64,
    /// Estimated willingness of the player to join it (0-100).
    pub join: u8,
    /// CA of the best player it has in his positions; 0 when it has none.
    pub best_there: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaleEntry {
    /// `ScoutPlayer::id`.
    pub id: String,
    pub name: String,
    pub age: Option<u16>,
    pub ca: u16,
    pub pa: Option<u16>,
    pub value: i64,
    pub end: String,
    pub advice: SaleAdvice,
    pub reasons: Vec<SaleReason>,
    pub asking: i64,
    pub minimum: i64,
    /// Most promising first.
    pub buyers: Vec<Buyer>,
    /// A sell-on clause can still be bought out after he leaves.
    pub sell_on: bool,
}

/// What a club needs and can pay, from the players it has in the save.
struct Club<'a> {
    uid: &'a str,
    name: &'a str,
    nat: Option<i32>,
    rep: Option<i32>,
    quality: f64,
    spend: i64,
    /// Best CA per position.
    best: [u16; ScoutPosKey::COUNT],
}

impl Club<'_> {
    /// Best CA in the positions `p` plays.
    fn best_for(&self, p: &ScoutPlayer) -> u16 {
        natural_keys(p).map(|k| self.best[k]).min().unwrap_or(0)
    }

    /// Estimated most this club would pay for `p`; `None` when he does not improve it, is
    /// below its level or is too good for it.
    fn limit(&self, p: &ScoutPlayer) -> Option<i64> {
        let (ca, value) = (p.ca?, p.value?);
        let margin = f64::from(ca) / (FIRST_TEAM_SHARE * self.quality);
        if !(1.0..=TOO_GOOD).contains(&margin) || self.best_for(p) >= ca {
            return None;
        }
        let over = (1.0 + LIMIT_SLOPE * (margin - 1.0)).min(MAX_OVER_VALUE);
        Some(((value as f64 * over) as i64).min(self.spend))
    }
}

/// Every club with a usable squad in the save.
pub(super) struct Market<'a> {
    clubs: Vec<Club<'a>>,
}

impl<'a> Market<'a> {
    pub(super) fn new(db: &'a ScoutDb) -> Self {
        let mut squads: HashMap<&str, Vec<&ScoutPlayer>> = HashMap::new();
        for p in db
            .players
            .iter()
            .filter(|p| !p.loan && !p.club_uid.is_empty())
        {
            squads.entry(&p.club_uid).or_default().push(p);
        }
        let clubs = squads
            .into_iter()
            .filter(|(_, squad)| squad.len() >= MIN_SQUAD)
            .map(|(uid, squad)| {
                let mut best = [0; ScoutPosKey::COUNT];
                for p in &squad {
                    for k in natural_keys(p) {
                        best[k] = best[k].max(p.ca.unwrap_or(0));
                    }
                }
                let top_value: i64 = top(squad.iter().filter_map(|p| p.value)).iter().sum();
                Club {
                    uid,
                    name: &squad[0].club,
                    nat: squad[0].club_nat,
                    rep: squad[0].club_rep,
                    quality: quality(squad.iter().copied()),
                    spend: (top_value as f64 * SPEND_SHARE) as i64,
                    best,
                }
            })
            .collect();
        Self { clubs }
    }

    /// Estimated most the club `uid` would pay for `p`; `None` when unknown.
    pub(super) fn limit_of(&self, uid: &str, p: &ScoutPlayer) -> Option<i64> {
        self.clubs.iter().find(|c| c.uid == uid)?.limit(p)
    }

    fn buyers(&self, p: &ScoutPlayer, date: Option<&str>) -> Vec<Buyer> {
        let floor = (p.value.unwrap_or(0) as f64 * LADDER_STEP) as i64;
        let mut buyers: Vec<Buyer> = self
            .clubs
            .iter()
            .filter(|c| c.uid != p.club_uid)
            .filter_map(|c| {
                let limit = c.limit(p).filter(|&l| l >= floor)?;
                let ctx = ScoutContext {
                    date,
                    my_rep: c.rep,
                    ..Default::default()
                };
                let join = join_likelihood(p, &ctx, Lang::En)?.score;
                (join >= MIN_JOIN).then(|| Buyer {
                    club: c.name.to_string(),
                    club_uid: c.uid.to_string(),
                    nat: c.nat,
                    limit,
                    join,
                    best_there: c.best_for(p),
                })
            })
            .collect();
        let worth = |b: &Buyer| i128::from(b.limit) * i128::from(b.join);
        buyers.sort_by(|a, b| {
            worth(b)
                .cmp(&worth(a))
                .then_with(|| a.club_uid.cmp(&b.club_uid))
        });
        buyers.truncate(MAX_BUYERS);
        buyers
    }
}

fn natural_keys(p: &ScoutPlayer) -> impl Iterator<Item = usize> + '_ {
    (0..ScoutPosKey::COUNT).filter(|&k| p.pos_r[k] >= NATURAL)
}

fn top<T: Ord>(values: impl Iterator<Item = T>) -> Vec<T> {
    let mut v: Vec<T> = values.collect();
    v.sort_unstable_by(|a, b| b.cmp(a));
    v.truncate(QUALITY_PLAYERS);
    v
}

fn quality<'a>(squad: impl Iterator<Item = &'a ScoutPlayer>) -> f64 {
    let best = top(squad.filter_map(|p| p.ca));
    best.iter().map(|&ca| f64::from(ca)).sum::<f64>() / best.len().max(1) as f64
}

/// Starters a team usually fields in a position.
fn slots(key: usize) -> usize {
    if key == ScoutPosKey::Dc as usize || key == ScoutPosKey::Mc as usize {
        2
    } else {
        1
    }
}

/// `(teammates ahead of him, starters there)` in the position where he ranks best.
fn depth(p: &ScoutPlayer, squad: &[&ScoutPlayer]) -> Option<(usize, usize)> {
    natural_keys(p)
        .map(|k| {
            let ahead = squad
                .iter()
                .filter(|o| o.pos_r[k] >= NATURAL && o.ca > p.ca)
                .count();
            (ahead, slots(k))
        })
        .min_by_key(|&(ahead, slots)| (ahead / slots, ahead))
}

/// Rounds down to two significant digits: the asking price must stay just under the limit.
fn round_down(v: i64) -> i64 {
    let mut unit = 1;
    while v / unit >= 100 {
        unit *= 10;
    }
    v / unit * unit
}

fn advise(
    p: &ScoutPlayer,
    squad: &[&ScoutPlayer],
    date: Option<&str>,
    baseline: Option<&ScoutBaseline>,
) -> (SaleAdvice, Vec<SaleReason>) {
    let mut reasons = Vec::new();
    let peak = sell_signal(&p.to_player(), date, baseline).map(|s| s.level);
    reasons.extend(peak.map(|level| match level {
        SellLevel::SellNow => SaleReason::AtPeak,
        SellLevel::Watch => SaleReason::NearPeak,
    }));

    let gap = i32::from(p.pa.unwrap_or(0)) - i32::from(p.ca.unwrap_or(0));
    let prospect = p.age.is_some_and(|a| a <= 23) && gap >= 10;
    if prospect {
        reasons.push(SaleReason::Prospect { gap });
    }

    let depth = depth(p, squad);
    let first_choice = depth.is_some_and(|(ahead, slots)| ahead < slots);
    let surplus = depth.filter(|&(ahead, slots)| ahead >= 2 * slots);
    if first_choice {
        reasons.push(SaleReason::FirstChoice);
    } else if let Some((ahead, _)) = surplus {
        reasons.push(SaleReason::Surplus { ahead });
    }

    let days = date
        .and_then(date_to_days)
        .zip(date_to_days(&p.end))
        .map(|(now, end)| end - now)
        .filter(|d| (1..FULL_VALUE_DAYS).contains(d));
    if let Some(days) = days {
        let uplift = ((FULL_VALUE_DAYS - days) * 100 / days) as u32;
        reasons.push(SaleReason::ShortContract { days, uplift });
    }

    let for_sale = peak == Some(SellLevel::SellNow) || (surplus.is_some() && !prospect);
    let advice = if for_sale {
        if days.is_some_and(|d| d >= LAST_MONTHS_DAYS) {
            SaleAdvice::RenewFirst
        } else {
            SaleAdvice::Sell
        }
    } else if prospect || (first_choice && peak.is_none()) {
        SaleAdvice::Keep
    } else {
        SaleAdvice::Listen
    };
    (advice, reasons)
}

/// Sale entry of every valued player the club `my_uid` owns, those to sell first. Players far
/// below the squad's level are left out unless they are in the open bids.
pub(super) fn sale_entries(
    db: &ScoutDb,
    market: &Market<'_>,
    my_uid: &str,
    baseline: Option<&ScoutBaseline>,
) -> Vec<SaleEntry> {
    let squad: Vec<&ScoutPlayer> = db
        .players
        .iter()
        .filter(|p| p.club_uid == my_uid && !p.loan)
        .collect();
    let listed = quality(squad.iter().copied()) * LISTED_SHARE;
    let date = db.date.as_deref();
    let has_bid = |p: &ScoutPlayer| {
        db.offers
            .iter()
            .any(|o| Some(&o.player_uid) == p.uid.as_ref())
    };

    let mut entries: Vec<SaleEntry> = squad
        .iter()
        .filter_map(|p| {
            let ca = p.ca?;
            let value = p.value.filter(|&v| v > 0)?;
            if f64::from(ca) < listed && !has_bid(p) {
                return None;
            }
            let (advice, reasons) = advise(p, &squad, date, baseline);
            let buyers = market.buyers(p, date);
            let limit = buyers.first().map(|b| b.limit);
            let asking = round_down(limit.unwrap_or(value).max(value));
            let lowest = limit.unwrap_or((value as f64 * LADDER_STEP) as i64);
            let minimum = round_down(lowest.min(value));
            Some(SaleEntry {
                id: p.id.clone(),
                name: p.name.clone(),
                age: p.age,
                ca,
                pa: p.pa,
                value,
                end: p.end.clone(),
                advice,
                reasons,
                asking,
                minimum,
                buyers,
                sell_on: p.age.is_some_and(|a| a <= SELL_ON_MAX_AGE),
            })
        })
        .collect();
    entries.sort_by(|a, b| a.advice.cmp(&b.advice).then(b.asking.cmp(&a.asking)));
    entries
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::planning::parse_scout_sync;

    const HEAD: &str = "uid,unique_id,name,age,ability_current,ability_potential,club_uid,club_name,club_reputation,transfer_value,contract_end,positions_mc";

    pub(crate) struct Row {
        pub uid: u32,
        pub club: u32,
        pub age: u16,
        pub ca: u16,
        pub pa: u16,
        pub value: i64,
        pub end: &'static str,
    }

    /// Central midfielders; every club has reputation 6000. Dated 2027-07-01.
    pub(crate) fn db(rows: &[Row]) -> ScoutDb {
        let mut text = HEAD.to_string();
        for r in rows {
            text.push_str(&format!(
                "\n{u},{uniq},P{u},{},{},{},{c},Club {c},6000,{},{},20",
                r.age,
                r.ca,
                r.pa,
                r.value,
                r.end,
                u = r.uid,
                uniq = r.uid + 1,
                c = r.club,
            ));
        }
        ScoutDb {
            players: parse_scout_sync(&text, Lang::En).expect("valid csv"),
            date: Some("2027-07-01".into()),
            ..Default::default()
        }
    }

    /// 20 equal players: squad quality `ca`, spending power 0.12 × 12 × `value`.
    pub(crate) fn squad(club: u32, ca: u16, value: i64) -> Vec<Row> {
        (0..20)
            .map(|i| Row {
                uid: club * 1000 + i * 10,
                club,
                age: 26,
                ca,
                pa: ca + 8,
                value,
                end: "2031-06-30",
            })
            .collect()
    }

    pub(crate) fn plan(db: &ScoutDb) -> Vec<SaleEntry> {
        sale_entries(db, &Market::new(db), "1", None)
    }

    fn entry(plan: &[SaleEntry], uid: u32) -> SaleEntry {
        let name = format!("P{uid}");
        plan.iter()
            .find(|e| e.name == name)
            .cloned()
            .expect("listed")
    }

    fn star(age: u16, end: &'static str) -> Row {
        Row {
            uid: 1,
            club: 1,
            age,
            ca: 130,
            pa: 131,
            value: 10_000_000,
            end,
        }
    }

    #[test]
    fn only_clubs_he_improves_without_being_too_good_or_too_dear_are_buyers() {
        let mut rows = vec![star(26, "2031-06-30")];
        rows.extend(squad(1, 120, 5_000_000));
        rows.extend(squad(2, 125, 20_000_000)); // fits
        rows.extend(squad(3, 100, 20_000_000)); // he is too good
        rows.extend(squad(4, 140, 20_000_000)); // he is not good enough
        rows.extend(squad(5, 125, 1_000_000)); // cannot afford him
        let buyers = entry(&plan(&db(&rows)), 1).buyers;
        let clubs: Vec<&str> = buyers.iter().map(|b| b.club.as_str()).collect();
        assert_eq!(clubs, ["Club 2"]);
        // 130 / (0.96 × 125) = 1.083 → 1 + 8 × 0.083 = 1.67 × value.
        assert!(
            (16_600_000..=16_700_000).contains(&buyers[0].limit),
            "{}",
            buyers[0].limit
        );
    }

    #[test]
    fn asking_stays_under_the_best_limit_and_never_below_the_minimum() {
        let mut rows = vec![star(26, "2031-06-30")];
        rows.extend(squad(1, 120, 5_000_000));
        rows.extend(squad(2, 125, 20_000_000));
        let e = entry(&plan(&db(&rows)), 1);
        assert_eq!((e.asking, e.minimum), (16_000_000, 10_000_000));

        let mut alone = vec![star(26, "2031-06-30")];
        alone.extend(squad(1, 120, 5_000_000));
        let e = entry(&plan(&db(&alone)), 1);
        assert_eq!((e.asking, e.minimum), (10_000_000, 7_500_000));

        // The only buyer can stretch to 0.12 × 12 × 6M = 8.64M, under his value.
        alone.extend(squad(2, 125, 6_000_000));
        let e = entry(&plan(&db(&alone)), 1);
        assert_eq!((e.asking, e.minimum), (10_000_000, 8_600_000));
    }

    #[test]
    fn short_contract_turns_a_sale_into_renew_first_until_the_last_six_months() {
        let advice = |end| {
            let mut rows = vec![star(33, end)];
            rows.extend(squad(1, 120, 5_000_000));
            entry(&plan(&db(&rows)), 1).advice
        };
        assert_eq!(advice("2031-06-30"), SaleAdvice::Sell);
        assert_ne!(advice("2027-10-01"), SaleAdvice::RenewFirst);
        // Surplus player with 365 days left.
        let mut rows = squad(1, 120, 5_000_000);
        rows.push(Row {
            uid: 1,
            club: 1,
            age: 27,
            ca: 110,
            pa: 112,
            value: 1_000_000,
            end: "2028-06-30",
        });
        let e = entry(&plan(&db(&rows)), 1);
        assert_eq!(e.advice, SaleAdvice::RenewFirst);
        assert!(e.reasons.contains(&SaleReason::ShortContract {
            days: 365,
            uplift: 23
        }));
    }

    #[test]
    fn prospects_and_first_choices_are_kept() {
        let mut rows = squad(1, 120, 5_000_000);
        rows.push(Row {
            uid: 1,
            club: 1,
            age: 19,
            ca: 105,
            pa: 150,
            value: 4_000_000,
            end: "2031-06-30",
        });
        rows.push(star(25, "2031-06-30"));
        rows[21].uid = 2;
        let plan = plan(&db(&rows));
        assert_eq!(entry(&plan, 1).advice, SaleAdvice::Keep);
        assert_eq!(entry(&plan, 2).advice, SaleAdvice::Keep);
    }
}
