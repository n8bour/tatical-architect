//! Offer desk: the open bids for the user's players, what to answer, and the sell-on clauses
//! of players already sold.
//!
//! fmsave only lists bids that are open when the game is saved and marks their fields as
//! unconfirmed. It does not list clauses of past sales, so those are remembered from the bids.

use super::sale_plan::{sale_entries, Market, SaleEntry, SELL_ON_MAX_AGE};
use super::scouting::{date_to_days, split_csv_line};
use super::snapshots::ScoutBaseline;
use crate::types::{SaleOffer, ScoutDb, ScoutPlayer, SellOnWatch};

/// A buyout is offered from this many days after the move.
const BUYOUT_DAYS: i64 = 90;
const BUYOUT_MAX_AGE: u16 = 30;
const BUYOUT_CONTRACT_DAYS: i64 = 365;
/// Clubs above this reputation pay the higher share of the clause.
const BIG_CLUB_REP: i32 = 6_250;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfferVerdict {
    /// Fee already agreed: he is discussing his contract.
    Agreed,
    Accept,
    /// Ask for this total.
    Counter(i64),
    /// Too low to win: keep it open only to push the other clubs.
    Leverage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferReview {
    pub offer: SaleOffer,
    pub player: String,
    /// Up-front fee plus instalments, without the conditional payments.
    pub guaranteed: i64,
    pub verdict: OfferVerdict,
    /// What the sell-on clause could be bought out for at his value today.
    pub sell_on_worth: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct SalePlan {
    pub entries: Vec<SaleEntry>,
    /// Highest guaranteed money first.
    pub offers: Vec<OfferReview>,
    /// Save id of the user's club.
    pub club_uid: String,
}

/// Sale plan of the club `my_uid`, with its open bids reviewed.
pub fn sale_plan(db: &ScoutDb, my_uid: &str, baseline: Option<&ScoutBaseline>) -> SalePlan {
    let market = Market::new(db);
    let entries = sale_entries(db, &market, my_uid, baseline);
    let mut offers: Vec<OfferReview> = db
        .offers
        .iter()
        .filter_map(|o| {
            let p = player_of(db, o)?;
            let entry = entries.iter().find(|e| e.id == p.id)?;
            Some(review(o, p, entry, market.limit_of(&o.buyer_uid, p)))
        })
        .collect();
    offers.sort_by_key(|r| std::cmp::Reverse(r.guaranteed));
    // Only the best bid for a player is worth accepting; the others help push it up.
    for i in 1..offers.len() {
        let beaten = offers[..i]
            .iter()
            .any(|o| o.offer.player_uid == offers[i].offer.player_uid);
        if beaten && offers[i].verdict == OfferVerdict::Accept {
            offers[i].verdict = OfferVerdict::Leverage;
        }
    }
    SalePlan {
        entries,
        offers,
        club_uid: my_uid.to_string(),
    }
}

fn player_of<'a>(db: &'a ScoutDb, o: &SaleOffer) -> Option<&'a ScoutPlayer> {
    db.players
        .iter()
        .find(|p| p.uid.as_deref() == Some(&o.player_uid))
}

fn review(o: &SaleOffer, p: &ScoutPlayer, e: &SaleEntry, limit: Option<i64>) -> OfferReview {
    let guaranteed = o.fee + o.instalments;
    let goal = limit.map_or(e.asking, |l| l.min(e.asking));
    let verdict = if o.agreed {
        OfferVerdict::Agreed
    } else if guaranteed >= goal.max(e.minimum) {
        OfferVerdict::Accept
    } else if goal < e.minimum {
        OfferVerdict::Leverage
    } else {
        OfferVerdict::Counter(goal)
    };
    let sell_on_worth = (o.sell_on > 0 && p.age.is_some_and(|a| a <= SELL_ON_MAX_AGE))
        .then(|| buyout(o.sell_on, e.value, None));
    OfferReview {
        offer: o.clone(),
        player: p.name.clone(),
        guaranteed,
        verdict,
        sell_on_worth,
    }
}

/// Buyout the study found for a clause of `percent`: a share of his value at the new club.
fn buyout(percent: u8, value: i64, club_rep: Option<i32>) -> i64 {
    let v = value as f64;
    let trimmed = if v > 50e6 {
        v * 0.75
    } else if v > 30e6 {
        v * 0.9
    } else {
        v
    };
    let factor = if club_rep.is_some_and(|r| r > BIG_CLUB_REP) {
        0.8
    } else {
        0.65
    };
    (trimmed * factor * f64::from(percent) / 100.0) as i64
}

/// Reads the exporter's `player_uid,buyer_uid,buyer,fee,instalments,conditional,sell_on,status`
/// CSV of bids for the user's players.
pub fn parse_sale_offers(text: &str) -> Vec<SaleOffer> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let c = split_csv_line(line.trim_end_matches('\r'), ',');
            let money = |i: usize| c.get(i)?.parse::<i64>().ok();
            Some(SaleOffer {
                player_uid: c.first().filter(|s| !s.is_empty())?.clone(),
                buyer_uid: c.get(1)?.clone(),
                buyer: c.get(2)?.clone(),
                fee: money(3)?,
                instalments: money(4).unwrap_or(0),
                conditional: money(5).unwrap_or(0),
                sell_on: money(6).and_then(|v| u8::try_from(v).ok()).unwrap_or(0),
                agreed: c.get(7).is_some_and(|s| s == "contract"),
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SellOnState {
    /// Days until a buyout can appear.
    Wait(i64),
    /// Check the clauses screen: a buyout of about this much may be on offer.
    Check(i64),
    /// No buyout while he is on loan.
    OnLoan,
    /// Too old, or under a year of contract left.
    Expired,
}

fn watched<'a>(db: &'a ScoutDb, w: &SellOnWatch) -> Option<&'a ScoutPlayer> {
    db.players.iter().find(|p| stable_uid(p) == Some(&w.player))
}

fn stable_uid(p: &ScoutPlayer) -> Option<&str> {
    p.uniq.as_deref().or(p.uid.as_deref())
}

/// Remembers the sell-on clauses in the open bids of the club `my_uid`, dates each one when the
/// player shows up at the buyer, and forgets it once the deal fell through or he moved on.
/// Clauses of other clubs (another career), or last updated by a newer save, are left alone.
pub fn track_sell_ons(watches: &mut Vec<SellOnWatch>, db: &ScoutDb, my_uid: &str) {
    let Some(today) = db.date.as_deref() else {
        return;
    };
    watches.retain_mut(|w| {
        let settled = w.seller_uid != my_uid || w.seen.as_str() > today;
        settled || still_owed(w, db, today)
    });
    for o in db.offers.iter().filter(|o| o.sell_on > 0) {
        let Some((p, uid)) = player_of(db, o).and_then(|p| Some((p, stable_uid(p)?))) else {
            continue;
        };
        let known = watches
            .iter()
            .any(|w| w.seller_uid == my_uid && w.player == uid && w.buyer_uid == o.buyer_uid);
        if !known {
            watches.push(SellOnWatch {
                player: uid.to_string(),
                name: p.name.clone(),
                seller_uid: my_uid.to_string(),
                buyer_uid: o.buyer_uid.clone(),
                buyer: o.buyer.clone(),
                percent: o.sell_on,
                joined: None,
                seen: today.to_string(),
            });
        }
    }
}

/// Brings one clause up to date with the save; `false` once there is nothing left to collect.
fn still_owed(w: &mut SellOnWatch, db: &ScoutDb, today: &str) -> bool {
    let Some(p) = watched(db, w) else {
        return false;
    };
    w.seen = today.to_string();
    // While he is on loan the save lists the borrowing club as his club.
    let at_buyer = p.club_uid == w.buyer_uid || (p.loan && p.loan_from == w.buyer);
    if at_buyer {
        w.joined.get_or_insert_with(|| today.to_string());
        return true;
    }
    let bid = db.offers.iter().find(|o| {
        o.sell_on > 0 && o.buyer_uid == w.buyer_uid && Some(&o.player_uid) == p.uid.as_ref()
    });
    if let Some(o) = bid {
        w.percent = o.sell_on;
    }
    w.joined.is_none() && bid.is_some()
}

/// Where a remembered clause stands; `None` while the player has not joined the buyer.
pub fn sell_on_state(w: &SellOnWatch, db: &ScoutDb) -> Option<SellOnState> {
    let p = watched(db, w)?;
    let today = date_to_days(db.date.as_deref()?)?;
    let since = today - date_to_days(w.joined.as_deref()?)?;
    let contract = date_to_days(&p.end).map(|end| end - today);
    Some(
        if p.age.is_some_and(|a| a > BUYOUT_MAX_AGE)
            || contract.is_some_and(|d| d < BUYOUT_CONTRACT_DAYS)
        {
            SellOnState::Expired
        } else if p.loan {
            SellOnState::OnLoan
        } else if since < BUYOUT_DAYS {
            SellOnState::Wait(BUYOUT_DAYS - since)
        } else {
            SellOnState::Check(buyout(w.percent, p.value.unwrap_or(0), p.club_rep))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::super::sale_plan::tests::{db, squad, Row};
    use super::*;

    const HEAD: &str = "player_uid,buyer_uid,buyer,fee,instalments,conditional,sell_on,status";

    /// P1 (value 10M, asking 16M, minimum 10M) at club 1; club 2 can pay 16.6M, club 5 only 1.4M.
    fn market(offers: &[&str]) -> ScoutDb {
        let mut rows = vec![Row {
            uid: 1,
            club: 1,
            age: 26,
            ca: 130,
            pa: 131,
            value: 10_000_000,
            end: "2031-06-30",
        }];
        rows.extend(squad(1, 120, 5_000_000));
        rows.extend(squad(2, 125, 20_000_000));
        rows.extend(squad(5, 125, 1_000_000));
        let mut db = db(&rows);
        db.offers = parse_sale_offers(&format!("{HEAD}\n{}", offers.join("\n")));
        db
    }

    fn verdicts(offers: &[&str]) -> Vec<OfferVerdict> {
        sale_plan(&market(offers), "1", None)
            .offers
            .iter()
            .map(|o| o.verdict)
            .collect()
    }

    #[test]
    fn a_bid_is_answered_by_what_that_club_can_pay() {
        assert_eq!(
            verdicts(&["1,2,Club 2,8000000,0,0,0,submitted"]),
            [OfferVerdict::Counter(16_000_000)]
        );
        assert_eq!(
            verdicts(&["1,2,Club 2,9000000,7000000,0,0,submitted"]),
            [OfferVerdict::Accept]
        );
        assert_eq!(
            verdicts(&["1,5,Club 5,1000000,0,0,0,submitted"]),
            [OfferVerdict::Leverage]
        );
        assert_eq!(
            verdicts(&["1,2,Club 2,8000000,0,0,0,contract"]),
            [OfferVerdict::Agreed]
        );
    }

    #[test]
    fn conditional_money_never_makes_a_bid_acceptable() {
        assert_eq!(
            verdicts(&["1,2,Club 2,8000000,0,20000000,0,submitted"]),
            [OfferVerdict::Counter(16_000_000)]
        );
    }

    #[test]
    fn only_the_best_of_two_good_bids_is_accepted() {
        assert_eq!(
            verdicts(&[
                "1,2,Club 2,16500000,0,0,0,submitted",
                "1,9,Club 9,18000000,0,0,0,submitted"
            ]),
            [OfferVerdict::Accept, OfferVerdict::Leverage]
        );
    }

    #[test]
    fn a_sold_players_clause_is_remembered_until_it_can_be_cashed() {
        let bid = "1,2,Club 2,16500000,0,0,40,contract";
        let mut db = market(&[bid]);
        let mut watches = Vec::new();
        track_sell_ons(&mut watches, &db, "1");
        assert_eq!(watches.len(), 1);
        assert_eq!(sell_on_state(&watches[0], &db), None);

        db.offers.clear();
        db.players[0].club_uid = "2".into();
        track_sell_ons(&mut watches, &db, "1");
        assert_eq!(sell_on_state(&watches[0], &db), Some(SellOnState::Wait(90)));

        db.date = Some("2027-09-29".into());
        track_sell_ons(&mut watches, &db, "1");
        // 40% × 10M × 0.65 (club reputation 6000).
        assert_eq!(
            sell_on_state(&watches[0], &db),
            Some(SellOnState::Check(2_600_000))
        );

        track_sell_ons(&mut watches, &db, "77");
        assert_eq!(watches.len(), 1, "another career must not drop it");
        db.players[0].club_uid = "5".into();
        track_sell_ons(&mut watches, &db, "1");
        assert!(watches.is_empty());
    }

    #[test]
    fn an_older_save_or_a_loan_does_not_lose_a_clause() {
        let mut db = market(&["1,2,Club 2,16500000,0,0,40,contract"]);
        let mut watches = Vec::new();
        track_sell_ons(&mut watches, &db, "1");
        let mut sold = db.clone();
        sold.offers.clear();
        sold.players[0].club_uid = "2".into();
        sold.date = Some("2027-08-01".into());
        track_sell_ons(&mut watches, &sold, "1");
        let remembered = watches.clone();

        track_sell_ons(&mut watches, &db, "1");
        db.offers.clear();
        db.date = Some("2027-06-01".into());
        track_sell_ons(&mut watches, &db, "1");
        assert_eq!(watches, remembered);

        // Loaned out by the buyer: the save lists the borrower as his club.
        sold.players[0].club_uid = "5".into();
        sold.players[0].loan = true;
        sold.players[0].loan_from = "Club 2".into();
        track_sell_ons(&mut watches, &sold, "1");
        assert_eq!(sell_on_state(&watches[0], &sold), Some(SellOnState::OnLoan));
    }

    #[test]
    fn a_failed_deal_is_forgotten() {
        let mut db = market(&["1,2,Club 2,16500000,0,0,40,submitted"]);
        let mut watches = Vec::new();
        track_sell_ons(&mut watches, &db, "1");
        db.offers.clear();
        track_sell_ons(&mut watches, &db, "1");
        assert!(watches.is_empty());
    }
}
