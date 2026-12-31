//! Domestic league parsing (`db_league.csv`) and relative team-strength benchmarks.
//!
//! Prefers the exact league table or pre-season fixture club list extracted from the `.fm` save
//! via `fmsave`; falls back to clustering same-nation clubs by reputation and top-12 CA when the
//! save export has no league membership.

use super::scouting::split_csv_line;
use crate::engine::season_points::{attribute_points, typical_points};
use crate::types::{
    Attr, AttrLookup, Expectation, Lang, LeagueContext, LeagueSource, Player, PosGroup,
    RelativeStrength, SaveLeague, SaveLeagueClub, ScoutDb, ScoutPlayer,
};
use std::collections::{HashMap, HashSet};

const QUALITY_PLAYERS: usize = 12;
const MIN_EXACT_CLUBS: usize = 6;
const MIN_PARSE_CLUBS: usize = 4;
const MIN_PEER_PLAYERS: usize = 12;
const PEER_BAND_SIZE: usize = 18;

/// Parse `db_league.csv` produced by `fmsave_export.py`.
///
/// Expected columns:
/// `competition_id,competition_name,source,objective,club_uid,club_name,position,played,points,goals_for,goals_against`
pub fn parse_save_league(text: &str) -> Option<SaveLeague> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines.next()?;
    let header: Vec<String> = split_csv_line(header_line, ',')
        .into_iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .collect();
    let col = |name: &str| header.iter().position(|h| h == name);

    let i_cid = col("competition_id");
    let i_cname = col("competition_name");
    let i_src = col("source")?;
    let i_obj = col("objective");
    let i_cuid = col("club_uid")?;
    let i_clname = col("club_name");
    let i_pos = col("position");
    let i_played = col("played");
    let i_pts = col("points");
    let i_gf = col("goals_for");
    let i_ga = col("goals_against");

    let mut comp_id: Option<i64> = None;
    let mut comp_name = String::new();
    let mut source: Option<LeagueSource> = None;
    let mut objective: Option<String> = None;
    let mut seen: HashSet<String> = HashSet::new();
    let mut clubs: Vec<SaveLeagueClub> = Vec::new();

    for line in lines {
        let fields = split_csv_line(line, ',');
        let get = |idx: Option<usize>| idx.and_then(|i| fields.get(i)).map(|s| s.trim()).unwrap_or("");
        let club_uid = get(Some(i_cuid));
        if club_uid.is_empty() || !seen.insert(club_uid.to_string()) {
            continue;
        }
        if source.is_none() {
            source = match get(Some(i_src)).to_ascii_lowercase().as_str() {
                "table" => Some(LeagueSource::SaveTable),
                "fixtures" => Some(LeagueSource::SaveFixtures),
                _ => None,
            };
        }
        if comp_id.is_none() {
            comp_id = get(i_cid).parse::<i64>().ok();
        }
        if comp_name.is_empty() {
            let cn = get(i_cname);
            if !cn.is_empty() {
                comp_name = cn.to_string();
            }
        }
        if objective.is_none() {
            let ob = get(i_obj);
            if !ob.is_empty() {
                objective = Some(ob.to_string());
            }
        }
        let club_name = get(i_clname).to_string();
        let position = get(i_pos).parse::<u16>().ok().filter(|&p| p > 0);
        let played = get(i_played).parse::<u16>().unwrap_or(0);
        let points = get(i_pts).parse::<i16>().unwrap_or(0);
        let goals_for = get(i_gf).parse::<u16>().unwrap_or(0);
        let goals_against = get(i_ga).parse::<u16>().unwrap_or(0);
        clubs.push(SaveLeagueClub {
            club_uid: club_uid.to_string(),
            club_name,
            position,
            played,
            points,
            goals_for,
            goals_against,
        });
    }

    if clubs.len() < MIN_PARSE_CLUBS {
        return None;
    }
    Some(SaveLeague {
        competition_id: comp_id,
        name: comp_name,
        source: source?,
        objective,
        clubs,
    })
}

fn map_board_objective(obj: Option<&str>) -> Option<Expectation> {
    let s = obj?.trim().to_ascii_lowercase();
    if s.contains("challenge_for_league_title") || s.contains("title") {
        Some(Expectation::Title)
    } else if s.contains("avoid_relegation") || s.contains("relegation") {
        Some(Expectation::Low)
    } else if s.contains("be_competitive") {
        Some(Expectation::Mid)
    } else {
        None
    }
}

fn player_attr_avg(p: &ScoutPlayer, attrs: &[Attr]) -> Option<f32> {
    let (mut s, mut n) = (0.0_f32, 0_usize);
    for &k in attrs {
        let v = p.attrs[k.index()];
        if v > 0 {
            s += v as f32;
            n += 1;
        }
    }
    (n > 0).then(|| s / n as f32)
}

fn player_quality_key(p: &ScoutPlayer) -> f32 {
    if let Some(ca) = p.ca.filter(|&v| v > 0) {
        ca as f32
    } else {
        player_attr_avg(p, &Attr::ALL).unwrap_or(0.0) * 10.0
    }
}

fn resolve_club_uid(db: &ScoutDb, my_club_uid: &str, squad: &[Player]) -> Option<String> {
    let cand = my_club_uid.trim();
    if !cand.is_empty() && db.players.iter().any(|p| p.club_uid == cand) {
        return Some(cand.to_string());
    }
    if !squad.is_empty() {
        let ids: HashSet<&str> = squad
            .iter()
            .flat_map(|p| [p.uniq.as_deref(), p.uid.as_deref(), p.meta.uid.as_deref()])
            .flatten()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if !ids.is_empty() {
            let mut counts: HashMap<&str, usize> = HashMap::new();
            for p in &db.players {
                if p.club_uid.is_empty() {
                    continue;
                }
                let matched = [p.uniq.as_deref(), p.uid.as_deref()]
                    .into_iter()
                    .flatten()
                    .any(|id| ids.contains(id));
                if matched {
                    *counts.entry(p.club_uid.as_str()).or_default() += 1;
                }
            }
            if let Some((uid, _)) = counts
                .into_iter()
                .max_by_key(|&(uid, n)| (n, std::cmp::Reverse(uid)))
            {
                return Some(uid.to_string());
            }
        }
        // Fallback to majority club name in the loaded squad
        let mut name_counts: HashMap<String, usize> = HashMap::new();
        for p in squad {
            if let Some(c) = p.club.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                *name_counts.entry(c.to_lowercase()).or_default() += 1;
            }
        }
        if let Some((name_low, _)) = name_counts.into_iter().max_by_key(|(_, n)| *n) {
            if let Some(p) = db
                .players
                .iter()
                .find(|p| p.club_lower == name_low && !p.club_uid.is_empty())
            {
                return Some(p.club_uid.clone());
            }
        }
    }
    if let Some(uid) = db.club_budget.as_ref().and_then(|b| b.club_uid) {
        let uid_s = uid.to_string();
        if db.players.iter().any(|p| p.club_uid == uid_s) {
            return Some(uid_s);
        }
    }
    None
}

#[derive(Default)]
struct Accum {
    sum: f32,
    n: usize,
}

impl Accum {
    fn push(&mut self, v: Option<f32>) {
        if let Some(x) = v {
            self.sum += x;
            self.n += 1;
        }
    }

    fn mean_or(&self, fallback: f32) -> f32 {
        if self.n > 0 {
            self.sum / self.n as f32
        } else {
            fallback
        }
    }
}

fn club_top_quality(players: &[&ScoutPlayer]) -> f32 {
    let mut qs: Vec<f32> = players.iter().map(|p| player_quality_key(p)).collect();
    qs.sort_by(|a, b| b.total_cmp(a));
    qs.truncate(QUALITY_PLAYERS);
    if qs.is_empty() {
        0.0
    } else {
        qs.iter().sum::<f32>() / qs.len() as f32
    }
}

fn median_i32(mut vals: Vec<i32>) -> Option<i32> {
    if vals.is_empty() {
        return None;
    }
    vals.sort_unstable();
    Some(vals[vals.len() / 2])
}

/// Compute the managed club's domestic league attribute benchmarks and relative squad strength.
///
/// Uses `db.league` when it holds at least 6 clubs including our club; otherwise estimates a
/// same-nation peer band of up to 18 closest clubs by reputation and top-12 CA quality.
pub fn compute_league_context(
    db: &ScoutDb,
    my_club_uid: &str,
    squad: &[Player],
    lang: Lang,
) -> Option<LeagueContext> {
    let our_uid = resolve_club_uid(db, my_club_uid, squad)?;

    let exact_league = db.league.as_ref().filter(|sl| {
        sl.clubs.len() >= MIN_EXACT_CLUBS && sl.clubs.iter().any(|c| c.club_uid == our_uid)
    });

    let (league_name, source, table_position, table_played, board_expect, peer_uids): (
        String,
        LeagueSource,
        Option<u16>,
        u16,
        Option<Expectation>,
        HashSet<String>,
    ) = if let Some(sl) = exact_league {
        let ours = sl.clubs.iter().find(|c| c.club_uid == our_uid);
        let name = if sl.name.trim().is_empty() {
            match lang {
                Lang::Pt => "Liga doméstica".to_string(),
                Lang::En => "Domestic league".to_string(),
            }
        } else {
            sl.name.clone()
        };
        let uids = sl.clubs.iter().map(|c| c.club_uid.clone()).collect();
        (
            name,
            sl.source,
            ours.and_then(|c| c.position),
            ours.map(|c| c.played).unwrap_or(0),
            map_board_objective(sl.objective.as_deref()),
            uids,
        )
    } else {
        // Fallback: same-nation peer band around our club's reputation & top-12 CA quality.
        struct ClubPeerStats {
            nat: Option<i32>,
            reps: Vec<i32>,
            qualities: Vec<f32>,
        }
        let mut by_club: HashMap<&str, ClubPeerStats> = HashMap::new();
        for p in &db.players {
            if p.club_uid.is_empty() {
                continue;
            }
            let e = by_club.entry(p.club_uid.as_str()).or_insert(ClubPeerStats {
                nat: None,
                reps: Vec::new(),
                qualities: Vec::new(),
            });
            if e.nat.is_none() {
                e.nat = p.club_nat;
            }
            if let Some(r) = p.club_rep {
                e.reps.push(r);
            }
            e.qualities.push(player_quality_key(p));
        }
        let our_entry = by_club.get(our_uid.as_str())?;
        let our_nat = our_entry.nat?;
        let our_rep = median_i32(our_entry.reps.clone()).unwrap_or(5000);
        let mut our_qs = our_entry.qualities.clone();
        our_qs.sort_by(|a, b| b.total_cmp(a));
        our_qs.truncate(QUALITY_PLAYERS);
        if our_qs.is_empty() {
            return None;
        }
        let our_q = our_qs.iter().sum::<f32>() / our_qs.len() as f32;

        let mut peers: Vec<(f32, &str)> = Vec::new();
        for (&uid, stats) in &by_club {
            if uid == our_uid.as_str() {
                peers.push((0.0, uid));
                continue;
            }
            if stats.nat != Some(our_nat) || stats.qualities.len() < MIN_PEER_PLAYERS {
                continue;
            }
            let rep = median_i32(stats.reps.clone()).unwrap_or(our_rep);
            let mut qcopy = stats.qualities.clone();
            qcopy.sort_by(|a, b| b.total_cmp(a));
            qcopy.truncate(QUALITY_PLAYERS);
            let q = qcopy.iter().sum::<f32>() / qcopy.len() as f32;
            let rep_dist = ((rep - our_rep).abs() as f32) / 1000.0;
            let ca_dist = (q - our_q).abs() / 15.0;
            let dist = rep_dist * 0.6 + ca_dist * 0.4;
            peers.push((dist, uid));
        }
        if peers.len() < MIN_EXACT_CLUBS {
            return None;
        }
        peers.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)));
        peers.truncate(PEER_BAND_SIZE);

        let nat_name = db
            .nations
            .get(&our_nat)
            .map(String::as_str)
            .unwrap_or_else(|| match lang {
                Lang::Pt => "Doméstico",
                Lang::En => "Domestic",
            });
        let label = match lang {
            Lang::Pt => format!("{nat_name} (escalão estimado)"),
            Lang::En => format!("{nat_name} (tier peers)"),
        };
        let uids = peers.into_iter().map(|(_, u)| u.to_string()).collect();
        (label, LeagueSource::PeerBand, None, 0, None, uids)
    };

    // Single linear scan over db.players filtered to selected peer clubs.
    let mut buckets: HashMap<&str, Vec<&ScoutPlayer>> = HashMap::with_capacity(peer_uids.len());
    for p in &db.players {
        if peer_uids.contains(p.club_uid.as_str()) {
            buckets.entry(p.club_uid.as_str()).or_default().push(p);
        }
    }
    if !buckets.contains_key(our_uid.as_str()) || buckets.len() < MIN_EXACT_CLUBS {
        return None;
    }

    let mut club_qualities: Vec<(&str, f32)> = Vec::with_capacity(buckets.len());
    let mut pace_acc = Accum::default();
    let mut fw_pace_acc = Accum::default();
    let mut cb_pace_acc = Accum::default();
    let mut cb_air_acc = Accum::default();
    let mut st_air_acc = Accum::default();
    let mut tech_acc = Accum::default();
    let mut energy_acc = Accum::default();
    let mut dri_acc = Accum::default();
    let mut iq_acc = Accum::default();
    let mut sta_acc = Accum::default();
    let mut gk_shot_acc = Accum::default();
    let mut def_acc = Accum::default();
    let mut starter_acc: [Accum; PosGroup::COUNT] = Default::default();

    for (uid, mut plist) in buckets {
        if plist.is_empty() {
            continue;
        }
        plist.sort_by(|a, b| player_quality_key(b).total_cmp(&player_quality_key(a)));
        let q = club_top_quality(&plist);
        club_qualities.push((uid, q));

        // Best 11 outfield players
        for &p in plist.iter().filter(|p| !p.is_only_gk()).take(11) {
            pace_acc.push(player_attr_avg(p, &[Attr::Pac, Attr::Acc]));
            tech_acc.push(player_attr_avg(p, &[Attr::Pas, Attr::Tec, Attr::Fir, Attr::Cmp]));
            energy_acc.push(player_attr_avg(p, &[Attr::Wor, Attr::Sta, Attr::Acc, Attr::Agg]));
            iq_acc.push(player_attr_avg(
                p,
                &[Attr::Dec, Attr::Ant, Attr::Tea, Attr::Pos, Attr::Otb, Attr::Cnt],
            ));
            sta_acc.push(player_attr_avg(p, &[Attr::Sta]));
        }
        // Best 3 DCs
        for &p in plist
            .iter()
            .filter(|p| p.has_pos_group(PosGroup::Dc))
            .take(3)
        {
            cb_pace_acc.push(player_attr_avg(p, &[Attr::Pac, Attr::Acc]));
            cb_air_acc.push(player_attr_avg(p, &[Attr::Hea, Attr::Jum, Attr::Str]));
            def_acc.push(player_attr_avg(p, &[Attr::Tck, Attr::Mar, Attr::Pos]));
        }
        // Best 4 attackers
        for &p in plist
            .iter()
            .filter(|p| {
                p.has_pos_group(PosGroup::St)
                    || p.has_pos_group(PosGroup::AmLr)
                    || p.has_pos_group(PosGroup::Amc)
            })
            .take(4)
        {
            fw_pace_acc.push(player_attr_avg(p, &[Attr::Pac, Attr::Acc]));
            dri_acc.push(player_attr_avg(p, &[Attr::Dri, Attr::Agi]));
        }
        // Best 2 strikers
        for &p in plist
            .iter()
            .filter(|p| p.has_pos_group(PosGroup::St))
            .take(2)
        {
            st_air_acc.push(player_attr_avg(p, &[Attr::Hea, Attr::Jum, Attr::Str]));
        }
        for group in PosGroup::ALL {
            let starters = if group == PosGroup::Gk { 1 } else { 2 };
            for &p in plist.iter().filter(|p| p.has_pos_group(group)).take(starters) {
                starter_acc[group as usize].push(Some(attribute_points(p, group)));
            }
        }
        // Best 1 GK
        if let Some(&gk) = plist.iter().find(|p| p.has_pos_group(PosGroup::Gk)) {
            gk_shot_acc.push(player_attr_avg(gk, &[Attr::Ref, Attr::Han, Attr::Ovo]));
        }
    }

    if club_qualities.len() < MIN_EXACT_CLUBS {
        return None;
    }
    club_qualities.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));

    let club_count = club_qualities.len();
    let rank_idx = club_qualities.iter().position(|&(u, _)| u == our_uid.as_str())?;
    let strength_rank = rank_idx + 1;
    let our_ca = club_qualities[rank_idx].1;
    let league_avg_ca =
        club_qualities.iter().map(|&(_, q)| q).sum::<f32>() / club_count as f32;
    let ca_delta = our_ca - league_avg_ca;
    let strength_pct =
        (((club_count - strength_rank) as f32 / (club_count - 1).max(1) as f32) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8;

    let strength = if ca_delta >= 7.0 || (strength_pct >= 82 && ca_delta >= 4.0) {
        RelativeStrength::Dominant
    } else if ca_delta >= 2.5 || (strength_pct >= 60 && ca_delta >= 1.0) {
        RelativeStrength::Strong
    } else if ca_delta <= -3.0 || (strength_pct <= 25 && ca_delta <= -1.5) {
        RelativeStrength::Underdog
    } else {
        RelativeStrength::Mid
    };

    let league_pace = pace_acc.mean_or(11.5);
    let league_tech = tech_acc.mean_or(11.5);
    let league_energy = energy_acc.mean_or(11.5);
    let league_iq = iq_acc.mean_or(11.5);

    Some(LeagueContext {
        name: league_name,
        source,
        club_count,
        strength_rank,
        table_position,
        table_played,
        our_ca,
        league_avg_ca,
        strength_pct,
        strength,
        board_expect,
        league_pace,
        league_fw_pace: fw_pace_acc.mean_or(league_pace),
        league_cb_pace: cb_pace_acc.mean_or(league_pace),
        league_cb_air: cb_air_acc.mean_or(12.0),
        league_st_air: st_air_acc.mean_or(12.0),
        league_tech,
        league_energy,
        league_dri: dri_acc.mean_or(league_tech),
        league_iq,
        league_stamina: sta_acc.mean_or(league_energy),
        league_gk_shot: gk_shot_acc.mean_or(league_tech),
        league_def: def_acc.mean_or(league_tech),
        starter_points: Some(PosGroup::ALL.map(|g| {
            starter_acc[g as usize].mean_or(typical_points(g))
        })),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ScoutPosKey;

    fn mk_scout(
        id: &str,
        club_uid: &str,
        club_nat: i32,
        club_rep: i32,
        ca: u16,
        pos: PosGroup,
        attr_val: u8,
    ) -> ScoutPlayer {
        let mut attrs = [attr_val; Attr::COUNT];
        if pos == PosGroup::St {
            attrs[Attr::Pac.index()] = attr_val.saturating_add(1).min(20);
            attrs[Attr::Acc.index()] = attr_val.saturating_add(1).min(20);
        }
        let mut pos_r = [0u8; ScoutPosKey::COUNT];
        let key = match pos {
            PosGroup::Gk => ScoutPosKey::Gk,
            PosGroup::Dc => ScoutPosKey::Dc,
            PosGroup::St => ScoutPosKey::Stc,
            PosGroup::AmLr => ScoutPosKey::Aml,
            _ => ScoutPosKey::Mc,
        };
        pos_r[key as usize] = 20;
        ScoutPlayer {
            id: id.into(),
            uid: Some(id.into()),
            uniq: Some(id.into()),
            name: id.into(),
            name_lower: id.to_lowercase(),
            age: Some(24),
            nat: Some(club_nat),
            height: Some(182),
            ca: Some(ca),
            pa: Some(ca),
            pa_range: None,
            rep: Some(club_rep),
            wrep: None,
            club: format!("Club {club_uid}"),
            club_lower: format!("club {club_uid}"),
            club_uid: club_uid.into(),
            club_nat: Some(club_nat),
            club_rep: Some(club_rep),
            loan: false,
            loan_from: String::new(),
            value: None,
            wage: None,
            release: None,
            end: String::new(),
            status: String::new(),
            foot: None,
            lf: None,
            rf: None,
            attrs,
            pos_r,
            pos_mask: pos.bit(),
            nat_pos_mask: pos.bit() as u16,
            pos_raw: pos.code().into(),
            pers: [12; 8],
            hid: [12; 5],
        }
    }

    fn club_roster(club_uid: &str, nat: i32, rep: i32, ca: u16, attr_val: u8) -> Vec<ScoutPlayer> {
        let mut out = Vec::new();
        out.push(mk_scout(&format!("{club_uid}_gk"), club_uid, nat, rep, ca, PosGroup::Gk, attr_val));
        for i in 0..3 {
            out.push(mk_scout(&format!("{club_uid}_dc{i}"), club_uid, nat, rep, ca, PosGroup::Dc, attr_val));
        }
        for i in 0..5 {
            out.push(mk_scout(&format!("{club_uid}_mc{i}"), club_uid, nat, rep, ca, PosGroup::Mc, attr_val));
        }
        for i in 0..2 {
            out.push(mk_scout(&format!("{club_uid}_am{i}"), club_uid, nat, rep, ca, PosGroup::AmLr, attr_val));
        }
        for i in 0..2 {
            out.push(mk_scout(&format!("{club_uid}_st{i}"), club_uid, nat, rep, ca, PosGroup::St, attr_val));
        }
        out
    }

    #[test]
    fn parse_save_league_handles_table_fixtures_and_empty() {
        assert!(parse_save_league("").is_none());
        assert!(parse_save_league(
            "competition_id,competition_name,source,objective,club_uid,club_name,position,played,points,goals_for,goals_against\n"
        )
        .is_none());

        let csv = "\
competition_id,competition_name,source,objective,club_uid,club_name,position,played,points,goals_for,goals_against
11,Liga Portugal,table,challenge_for_league_title,1,Club 1,1,12,32,28,7
11,Liga Portugal,table,challenge_for_league_title,2,Club 2,2,12,27,22,11
11,Liga Portugal,table,challenge_for_league_title,3,Club 3,3,12,24,19,12
11,Liga Portugal,table,challenge_for_league_title,4,Club 4,4,12,21,17,15
11,Liga Portugal,table,challenge_for_league_title,4,Club 4 dup,4,12,21,17,15
";
        let sl = parse_save_league(csv).expect("parse table");
        assert_eq!(sl.competition_id, Some(11));
        assert_eq!(sl.name, "Liga Portugal");
        assert_eq!(sl.source, LeagueSource::SaveTable);
        assert_eq!(sl.objective.as_deref(), Some("challenge_for_league_title"));
        assert_eq!(sl.clubs.len(), 4);
        assert_eq!(sl.clubs[0].position, Some(1));
        assert_eq!(sl.clubs[0].points, 32);

        let fx_csv = "\
competition_id,competition_name,source,objective,club_uid,club_name,position,played,points,goals_for,goals_against
22,League Two,fixtures,avoid_relegation,1,Club 1,,0,0,0,0
22,League Two,fixtures,avoid_relegation,2,Club 2,,0,0,0,0
22,League Two,fixtures,avoid_relegation,3,Club 3,,0,0,0,0
22,League Two,fixtures,avoid_relegation,4,Club 4,,0,0,0,0
";
        let fx = parse_save_league(fx_csv).expect("parse fixtures");
        assert_eq!(fx.source, LeagueSource::SaveFixtures);
        assert_eq!(fx.clubs[0].position, None);
    }

    #[test]
    fn compute_league_context_exact_table_and_peer_band_fallback() {
        let mut players = Vec::new();
        let mut league_clubs = Vec::new();
        // Club 1 is clearly dominant; clubs 2..=6 are mid-level
        players.extend(club_roster("1", 10, 7500, 140, 14));
        league_clubs.push(SaveLeagueClub {
            club_uid: "1".into(),
            club_name: "Club 1".into(),
            position: Some(1),
            played: 10,
            points: 28,
            goals_for: 25,
            goals_against: 6,
        });
        for i in 2..=6 {
            let uid = i.to_string();
            players.extend(club_roster(&uid, 10, 6200, 120, 11));
            league_clubs.push(SaveLeagueClub {
                club_uid: uid.clone(),
                club_name: format!("Club {i}"),
                position: Some(i as u16),
                played: 10,
                points: 18 - i as i16,
                goals_for: 14,
                goals_against: 14,
            });
        }
        // Unrelated foreign club should be ignored by SaveTable & PeerBand
        players.extend(club_roster("99", 99, 7500, 160, 17));

        let mut db = ScoutDb {
            players,
            nations: HashMap::from([(10, "Portugal".into())]),
            league: Some(SaveLeague {
                competition_id: Some(11),
                name: "Liga Portugal".into(),
                source: LeagueSource::SaveTable,
                objective: Some("challenge_for_league_title".into()),
                clubs: league_clubs,
            }),
            ..ScoutDb::default()
        };

        let ctx = compute_league_context(&db, "1", &[], Lang::En).expect("exact league ctx");
        assert_eq!(ctx.source, LeagueSource::SaveTable);
        assert_eq!(ctx.name, "Liga Portugal");
        assert_eq!(ctx.club_count, 6);
        assert_eq!(ctx.strength_rank, 1);
        assert_eq!(ctx.table_position, Some(1));
        assert_eq!(ctx.table_played, 10);
        assert_eq!(ctx.strength, RelativeStrength::Dominant);
        assert_eq!(ctx.board_expect, Some(Expectation::Title));
        assert!(ctx.ca_delta() > 15.0);
        assert!(ctx.league_fw_pace > ctx.league_pace);

        // Without db.league, falls back cleanly to same-nation peer band
        db.league = None;
        let peer_ctx = compute_league_context(&db, "6", &[], Lang::Pt).expect("peer band ctx");
        assert_eq!(peer_ctx.source, LeagueSource::PeerBand);
        assert!(peer_ctx.name.contains("Portugal"));
        assert_eq!(peer_ctx.club_count, 6);
        assert!(peer_ctx.strength_rank >= 2);
        assert_eq!(peer_ctx.strength, RelativeStrength::Underdog);
    }
}
