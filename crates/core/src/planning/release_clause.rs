//! Release clauses: parsing the exporter's per-player clause CSV and deciding which clause fee
//! applies to a bid from the user's club.

use super::scouting::split_csv_line;
use crate::types::{ReleaseClauses, ScoutDb, ScoutPlayer};
use std::collections::HashMap;

/// Nation of the user's club: the most common `club_nat` among its players.
pub fn my_club_nation(db: &ScoutDb, my_club: &str) -> Option<i32> {
    let my_club = my_club.trim().to_lowercase();
    if my_club.is_empty() {
        return None;
    }
    let mut counts: HashMap<i32, usize> = HashMap::new();
    for nat in db
        .players
        .iter()
        .filter(|p| p.club_lower == my_club)
        .filter_map(|p| p.club_nat)
    {
        *counts.entry(nat).or_default() += 1;
    }
    counts
        .into_iter()
        .max_by_key(|&(nat, n)| (n, std::cmp::Reverse(nat)))
        .map(|(nat, _)| nat)
}

/// Lowest release-clause fee that a club of nation `my_nat` and reputation `my_rep` can
/// trigger. The general clause always applies; the domestic one needs the same nation as the
/// player's club, the foreign one a different nation, and with an unknown nation on either
/// side only the general clause counts. The domestic higher-division clause is approximated
/// as "same nation and a higher club reputation" because the export carries no divisions.
pub fn applicable_clause(p: &ScoutPlayer, my_nat: Option<i32>, my_rep: Option<i32>) -> Option<i64> {
    let r = p.release.as_deref()?;
    let (nation_fee, higher_fee) = match my_nat.zip(p.club_nat) {
        Some((mine, theirs)) if mine == theirs => {
            let higher = my_rep.zip(p.club_rep).is_some_and(|(m, c)| m > c);
            (r.domestic, r.domestic_higher.filter(|_| higher))
        }
        Some(_) => (r.foreign, None),
        None => (None, None),
    };
    [r.general, nation_fee, higher_fee]
        .into_iter()
        .flatten()
        .filter(|&v| v > 0)
        .min()
}

/// True when the applicable clause is known and at most the player's transfer value: the
/// selling club cannot refuse, and the fee is no more than he is worth.
pub fn clause_within_value(p: &ScoutPlayer, my_nat: Option<i32>, my_rep: Option<i32>) -> bool {
    matches!(
        (applicable_clause(p, my_nat, my_rep), p.value),
        (Some(clause), Some(value)) if clause > 0 && value > 0 && clause <= value
    )
}

/// Reads the exporter's `uid,general,domestic,domestic_higher,foreign` CSV into `db`.
/// Returns how many players received a clause; unknown columns or rows are skipped.
pub fn apply_release_clauses(db: &mut ScoutDb, text: &str) -> usize {
    let mut lines = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .lines()
        .filter(|l| !l.trim().is_empty());
    let Some(head) = lines.next() else {
        return 0;
    };
    let head = split_csv_line(head.trim_end_matches('\r'), ',');
    let col = |name: &str| head.iter().position(|h| h.trim() == name);
    let Some(uid_col) = col("uid") else {
        return 0;
    };
    let fee_cols = ["general", "domestic", "domestic_higher", "foreign"].map(col);

    let mut by_uid: HashMap<String, ReleaseClauses> = HashMap::new();
    let parse_fee = |s: &str| -> Option<i64> {
        let s = s.trim();
        let v = s
            .parse::<i64>()
            .ok()
            .or_else(|| s.parse::<f64>().ok().filter(|f| f.is_finite()).map(|f| f.round() as i64))?;
        (v > 0).then_some(v)
    };
    let min_opt = |a: Option<i64>, b: Option<i64>| match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (x, y) => x.or(y),
    };
    for line in lines {
        let row = split_csv_line(line.trim_end_matches('\r'), ',');
        let fee = |i: usize| fee_cols[i].and_then(|c| row.get(c)).and_then(|s| parse_fee(s));
        let clauses = ReleaseClauses {
            general: fee(0),
            domestic: fee(1),
            domestic_higher: fee(2),
            foreign: fee(3),
        };
        if clauses != ReleaseClauses::default() {
            if let Some(uid) = row.get(uid_col).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                by_uid
                    .entry(uid.to_string())
                    .and_modify(|cur| {
                        cur.general = min_opt(cur.general, clauses.general);
                        cur.domestic = min_opt(cur.domestic, clauses.domestic);
                        cur.domestic_higher = min_opt(cur.domestic_higher, clauses.domestic_higher);
                        cur.foreign = min_opt(cur.foreign, clauses.foreign);
                    })
                    .or_insert(clauses);
            }
        }
    }

    let mut applied = 0;
    for p in &mut db.players {
        if let Some(clauses) = p.uid.as_ref().and_then(|u| by_uid.get(u)) {
            p.release = Some(Box::new(*clauses));
            applied += 1;
        }
    }
    applied
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planning::{parse_scout_db, scout_filter, scout_presets};
    use crate::types::{Lang, ScoutContext, ScoutFilter};

    const PLAYERS: &str = "\
uid,name,ability_current,club_name,club_nation_id,club_reputation,transfer_value
1,Home Domestic,130,Home FC,1,5000,10000000
2,Abroad Pricey,130,Abroad FC,2,5000,10000000
3,Abroad Foreign,130,Abroad FC,2,5000,10000000
4,Abroad General,130,Abroad FC,2,5000,10000000
5,No Clause,130,Abroad FC,2,5000,10000000
6,My Own,130,My FC,1,9000,10000000
7,My Squad,130,My FC,1,9000,10000000
8,Abroad Equal,130,Abroad FC,2,5000,10000000
";
    const CLAUSES: &str = "\
uid,general,domestic,domestic_higher,foreign
1,,8000000,,30000000
2,,8000000,,12000000
3,,20000000,,9000000
4,7000000,,,
6,,,,
8,10000000,,,
99,1,,,
";

    fn db() -> ScoutDb {
        let mut db = parse_scout_db(PLAYERS, Lang::En, |_, _| {}).unwrap();
        assert_eq!(apply_release_clauses(&mut db, CLAUSES), 5);
        db
    }

    fn matched(db: &ScoutDb, f: &ScoutFilter, ctx: &ScoutContext<'_>) -> Vec<String> {
        let mut uids: Vec<String> = scout_filter(db, f, ctx, Lang::En)
            .iter()
            .map(|m| db.players[m.index].uid.clone().unwrap())
            .collect();
        uids.sort();
        uids
    }

    #[test]
    fn parses_fees_and_skips_empty_or_unknown_rows() {
        let db = db();
        let r = db.players[0].release.as_deref().unwrap();
        assert_eq!(
            (r.general, r.domestic, r.foreign),
            (None, Some(8_000_000), Some(30_000_000))
        );
        assert!(db.players[4].release.is_none());
        assert!(db.players[5].release.is_none());
    }

    #[test]
    fn applicable_clause_follows_buyer_nation() {
        let db = db();
        let domestic_and_foreign = &db.players[0];
        assert_eq!(
            applicable_clause(domestic_and_foreign, Some(1), None),
            Some(8_000_000)
        );
        assert_eq!(
            applicable_clause(domestic_and_foreign, Some(2), None),
            Some(30_000_000)
        );
        assert_eq!(applicable_clause(domestic_and_foreign, None, None), None);
        let general = &db.players[3];
        assert_eq!(applicable_clause(general, None, None), Some(7_000_000));
        assert_eq!(applicable_clause(general, Some(1), None), Some(7_000_000));
    }

    #[test]
    fn higher_division_clause_needs_a_higher_reputation_buyer() {
        let mut p = db().players[0].clone();
        p.release = Some(Box::new(ReleaseClauses {
            domestic: Some(9_000_000),
            domestic_higher: Some(4_000_000),
            ..ReleaseClauses::default()
        }));
        assert_eq!(applicable_clause(&p, Some(1), Some(6000)), Some(4_000_000));
        assert_eq!(applicable_clause(&p, Some(1), Some(4000)), Some(9_000_000));
        assert_eq!(applicable_clause(&p, Some(2), Some(6000)), None);
    }

    #[test]
    fn my_club_nation_is_the_clubs_most_common_nation() {
        let mut db = db();
        assert_eq!(my_club_nation(&db, " my fc "), Some(1));
        assert_eq!(my_club_nation(&db, "Nowhere"), None);
        db.players[5].club_nat = Some(2);
        db.players[6].club_nat = Some(2);
        db.players[0].club_lower = "my fc".into();
        assert_eq!(my_club_nation(&db, "My FC"), Some(2));
    }

    #[test]
    fn clause_preset_selects_players_whose_clause_is_at_most_their_value() {
        let db = db();
        let ctx = ScoutContext {
            my_club: Some("My FC"),
            ..ScoutContext::default()
        };
        let preset = scout_presets(&ctx, Lang::En)
            .into_iter()
            .find(|p| p.key == "clause")
            .expect("clause preset");
        assert!(preset.filter.clause_within_value);
        // Home Domestic (8M), Abroad Foreign (9M), Abroad General (7M) and Abroad Equal (10M,
        // exactly his value); Abroad Pricey's foreign fee (12M) is above value and its domestic
        // one is not ours.
        assert_eq!(matched(&db, &preset.filter, &ctx), ["1", "3", "4", "8"]);
    }

    #[test]
    fn without_my_club_only_general_clauses_count() {
        let db = db();
        let f = ScoutFilter {
            clause_within_value: true,
            ..ScoutFilter::default()
        };
        assert_eq!(matched(&db, &f, &ScoutContext::default()), ["4", "8"]);
    }

    #[test]
    fn zero_or_negative_clauses_are_ignored_and_duplicates_merge_minimum() {
        let mut db = parse_scout_db(PLAYERS, Lang::En, |_, _| {}).unwrap();
        let csv = "\
uid,general,domestic,domestic_higher,foreign
1,0,9000000.0,,
1,-500,8000000,,
2,0,,,
";
        assert_eq!(apply_release_clauses(&mut db, csv), 1);
        assert_eq!(applicable_clause(&db.players[0], Some(1), None), Some(8_000_000));
        assert_eq!(applicable_clause(&db.players[1], Some(1), None), None);
        assert!(!clause_within_value(&db.players[1], Some(1), None));
    }
}
