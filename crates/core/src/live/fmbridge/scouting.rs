use super::*;
use crate::types::{
    Attr, BridgeContext, BridgeError,
    BridgeFocusArea, BridgeFocusItem, BridgeFocusPosition, BridgeFocusRequest, BridgeLivePerson,
    BridgeNextOpponent,
    BridgeScoutRefreshResult, BridgeSearchProbe, BridgeSearchScreenResult, BridgeShortlistResult, BridgeSquadResult, BridgeTransport,
    Foot, Player, PlayerMeta, ShortlistEntry,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

impl<T: BridgeTransport> FmbClient<T> {
    // ---- Live Squad & Next Opponent ----

    /// Batch-read the 11 core `PersonReference` properties for a list of FM `person_id`s
    /// (deduplicating IDs while preserving order) and seed the session `person_ids` cache.
    pub fn read_persons(
        &mut self,
        person_ids: &[i64],
        default_club: Option<&str>,
    ) -> Result<Vec<BridgeLivePerson>, BridgeError> {
        let mut seen = HashSet::new();
        let mut persons = Vec::new();
        for &pid in person_ids {
            if pid != 0 && seen.insert(pid) {
                persons.push(pid);
            }
        }
        if persons.is_empty() {
            return Ok(Vec::new());
        }
        let props: [i64; 11] = [
            FmbIds::PERSON_NAME,
            FmbIds::PERSON_UNIQUE_ID,
            FmbIds::PERSON_AGE,
            FmbIds::PERSON_HEIGHT,
            FmbIds::PERSON_FOOT,
            FmbIds::PERSON_POSITIONS,
            FmbIds::PERSON_ATTR_LISTS[0],
            FmbIds::PERSON_ATTR_LISTS[1],
            FmbIds::PERSON_ATTR_LISTS[2],
            FmbIds::PERSON_ATTR_LISTS[3],
            FmbIds::PERSON_ATTR_LISTS[4],
        ];
        let pair_strs: Vec<String> = persons.iter().map(|&id| FmbIds::person_pairs(id)).collect();
        let mut reqs: Vec<(&str, &str, i64)> = Vec::with_capacity(persons.len() * props.len());
        for ps in &pair_strs {
            for &pr in &props {
                reqs.push(("PersonReference", ps.as_str(), pr));
            }
        }
        let vals = self.read(&reqs)?;
        let club_opt = default_club.filter(|c| !c.is_empty()).map(str::to_string);

        let mut live_players = Vec::new();
        for (pi, &person_id) in persons.iter().enumerate() {
            let b = pi * props.len();
            let name = Self::text(vals.get(b).and_then(|v| v.as_ref()));
            if name.is_empty() {
                continue;
            }
            let uid_num = Self::num_i64(vals.get(b + 1).and_then(|v| v.as_ref())).unwrap_or(0);
            let uid = (uid_num > 0).then(|| uid_num.to_string());
            let age = Self::num_i64(vals.get(b + 2).and_then(|v| v.as_ref())).map(|n| n as f32);
            let height = Self::num_i64(vals.get(b + 3).and_then(|v| v.as_ref())).map(|n| n as f32);

            let foot_rec = vals.get(b + 4).and_then(|v| v.as_ref());
            let lf = Self::num_i64(Self::field(foot_rec, FmbIds::PERSON_FOOT_LEFT)).map(|n| n as f32);
            let rf =
                Self::num_i64(Self::field(foot_rec, FmbIds::PERSON_FOOT_RIGHT)).map(|n| n as f32);
            let foot = match (lf, rf) {
                (Some(l), Some(r)) => Some(if l >= 15.0 && r >= 15.0 {
                    Foot::B
                } else if l > r {
                    Foot::L
                } else {
                    Foot::R
                }),
                _ => None,
            };

            let mut pos_r: BTreeMap<String, f32> = BTreeMap::new();
            let mut nat_set: Vec<String> = Vec::new();
            let mut pos_entries: Vec<(&'static str, i64, &'static [&'static str])> = Vec::new();
            for item in Self::items(vals.get(b + 5).and_then(|v| v.as_ref())) {
                let bit = Self::num_u64(Self::field(Some(item), FmbIds::PERSON_POS_BIT)).unwrap_or(0);
                let Some((k, tags)) = FmbIds::person_pos_by_bit(bit) else {
                    continue;
                };
                let r = Self::num_i64(Self::field(Some(item), FmbIds::KEY_NUMBER)).unwrap_or(0);
                if r > 0 {
                    pos_r.insert(k.to_string(), r as f32);
                    pos_entries.push((k, r, tags));
                    if r >= 18 {
                        if let Some(&primary) = tags.first() {
                            if !nat_set.iter().any(|x| x == primary) {
                                nat_set.push(primary.to_string());
                            }
                        }
                    }
                }
            }
            let top = pos_entries.iter().map(|&(_, r, _)| r).max().unwrap_or(0);
            let good: Vec<(&'static str, &'static [&'static str])> = pos_entries
                .iter()
                .filter(|&&(_, r, _)| r >= 15 || (top < 15 && r == top))
                .map(|&(k, _, tags)| (k, tags))
                .collect();
            let mut pos: Vec<String> = Vec::new();
            for &(_, tags) in &good {
                for &tag in tags {
                    if !pos.iter().any(|x| x == tag) {
                        pos.push(tag.to_string());
                    }
                }
            }
            let pos_raw = good
                .iter()
                .map(|&(k, _)| k.to_uppercase())
                .collect::<Vec<_>>()
                .join(", ");

            let mut a: BTreeMap<Attr, f32> = BTreeMap::new();
            for li in 0..FmbIds::PERSON_ATTR_LISTS.len() {
                for item in Self::items(vals.get(b + 6 + li).and_then(|v| v.as_ref())) {
                    let info = Self::field(Some(item), FmbIds::PERSON_ATTR_INFO_BOX);
                    let val_box = Self::field(Some(item), FmbIds::PERSON_ATTR_VAL_BOX);
                    let aid = Self::num_i64(Self::field(info, FmbIds::PERSON_ATTR_ID)).unwrap_or(-1);
                    let v = Self::num_i64(Self::field(val_box, FmbIds::PERSON_ATTR_VAL));
                    if let (Some(attr), Some(val)) = (FmbIds::attr_by_fm_id(aid), v) {
                        a.insert(attr, val as f32);
                    }
                }
            }
            if a.len() < 3 {
                continue;
            }

            if let Some(u) = uid.as_deref() {
                self.person_ids.insert(u.to_string(), person_id);
            }

            let id = match uid.as_deref() {
                Some(u) => format!("u{u}"),
                None => format!("fm{person_id}"),
            };
            let foot_label = foot.map(|f| f.en_label().to_string());
            let player = Player {
                id,
                name,
                pos,
                pos_raw,
                age,
                a,
                meta: PlayerMeta {
                    uid: uid.clone(),
                    club: club_opt.clone(),
                    foot: foot_label,
                    height: height.map(|h| (h.round() as i64).to_string()),
                    ..PlayerMeta::default()
                },
                pos_r,
                height,
                lf,
                rf,
                foot,
                uniq: uid,
                club: club_opt.clone(),
                nat_pos: nat_set,
                ..Player::default()
            };
            live_players.push(BridgeLivePerson { person_id, player });
        }

        Ok(live_players)
    }

    /// Read the managed team's live squad from the running FM27 instance
    /// (visible attributes, positions, age, preferred foot, height).
    pub fn read_squad(
        &mut self,
        mut say: impl FnMut(&str),
    ) -> Result<BridgeSquadResult, BridgeError> {
        self.status(true);
        let c = self.context()?;
        let team_pairs = FmbIds::team_pairs(c.team);
        let training_pairs = (c.manager > 0).then(|| FmbIds::training_pairs(c));
        say(self.l("A ler a lista de jogadores", "Reading squad list"));
        let mut reqs = vec![
            ("TeamReference", team_pairs.as_str(), FmbIds::TEAM_NAME),
            ("TeamReference", team_pairs.as_str(), FmbIds::TEAM_PLAYERS),
        ];
        if let Some(tp) = training_pairs.as_deref() {
            reqs.push(("TeamTrainingReference", tp, FmbIds::PROP_TRAINING_PLAYERS));
        }
        let res = self.read(&reqs)?;
        let club = Self::text(res.first().and_then(|v| v.as_ref()));
        // FM27's `TEAM_PLAYERS` includes players loaned out to other clubs, whereas
        // `PROP_TRAINING_PLAYERS` lists only players currently at the club's team.
        let active_at_club: HashSet<i64> =
            Self::collect_person_ids(res.get(2).and_then(|v| v.as_ref()))
                .into_iter()
                .collect();
        let mut seen = HashSet::new();
        let mut persons = Vec::new();
        for x in Self::items(res.get(1).and_then(|v| v.as_ref())) {
            let pid = Self::pair(Some(x), FmbIds::KEY_PERSON_ID);
            if pid != 0
                && (active_at_club.is_empty() || active_at_club.contains(&pid))
                && seen.insert(pid)
            {
                persons.push(pid);
            }
        }
        if persons.is_empty() {
            return Err(BridgeError::State(
                self.l(
                    "Não encontrei jogadores na equipa do FM.",
                    "No players found in the FM team.",
                )
                .to_string(),
            ));
        }
        say(self.lang.pick(
            &format!("A ler {} jogadores do FM", persons.len()),
            &format!("Reading {} players from FM", persons.len()),
        ));
        let club_opt = (!club.is_empty()).then_some(club.as_str());
        let training_filtered = !active_at_club.is_empty();
        let players = self
            .read_persons(&persons, club_opt)?
            .into_iter()
            .map(|mut lp| {
                lp.player.team_slot = Some(0);
                lp.player
            })
            .collect();

        Ok(BridgeSquadResult {
            team: c.team,
            club,
            players,
            training_filtered,
        })
    }

    /// Read the managed team's next scheduled opponent (`team_id`, `name`, `unique_id` list).
    pub fn next_opponent(&mut self) -> Result<Option<BridgeNextOpponent>, BridgeError> {
        let c = self.context()?;
        let my_pairs = FmbIds::team_pairs(c.team);
        let fx_res = self.read(&[("TeamReference", &my_pairs, FmbIds::TEAM_NEXT_FIXTURE)])?;
        let fx = fx_res.first().and_then(|v| v.as_ref());
        let p = Self::pair(fx, FmbIds::FIXTURE_OPP);
        let q = Self::pair(fx, FmbIds::FIXTURE_US);
        let opp = if p != 0 && p != c.team {
            p
        } else if q != 0 && q != c.team {
            q
        } else {
            0
        };
        if opp == 0 {
            return Ok(None);
        }
        let opp_pairs = FmbIds::team_pairs(opp);
        let res = self.read(&[
            ("TeamReference", &opp_pairs, FmbIds::TEAM_NAME),
            ("TeamReference", &opp_pairs, FmbIds::TEAM_PLAYERS),
        ])?;
        let name = Self::text(res.first().and_then(|v| v.as_ref()));
        let persons: Vec<i64> = Self::items(res.get(1).and_then(|v| v.as_ref()))
            .into_iter()
            .map(|x| Self::pair(Some(x), FmbIds::KEY_PERSON_ID))
            .filter(|&id| id != 0)
            .collect();
        let pair_strs: Vec<String> = persons.iter().map(|&id| FmbIds::person_pairs(id)).collect();
        let reqs: Vec<(&str, &str, i64)> = pair_strs
            .iter()
            .map(|ps| ("PersonReference", ps.as_str(), FmbIds::SEARCH_UNIQUE_ID))
            .collect();
        let uq = self.read(&reqs)?;
        let mut uniqs = Vec::new();
        for (&person_id, v) in persons.iter().zip(uq) {
            if let Some(u) = value_to_id_string(v.as_ref()).filter(|s| !s.is_empty()) {
                self.person_ids.insert(u.clone(), person_id);
                uniqs.push(u);
            }
        }
        let fixture_key = fx.and_then(Self::ref_pairs_string);
        Ok(Some(BridgeNextOpponent {
            team: opp,
            name,
            uniqs,
            fixture_key,
        }))
    }

    // ---- Recruitment: Search, Shortlist, Recruitment Focus ----

    /// Look up an FM runtime `person_id` by name using FM's own search, optionally confirming
    /// against `fmsave`'s `unique_id`.
    pub fn find_person(
        &mut self,
        name: &str,
        uniq: Option<&str>,
    ) -> Result<Option<i64>, BridgeError> {
        const FIND_PERSON_POLL_MS: [u64; 10] = [50, 100, 150, 200, 300, 400, 500, 600, 700, 800];
        let sp = FmbIds::search_pairs();
        if let Err(err) = self.write(
            "SearchReference",
            &sp,
            FmbIds::SEARCH_TEXT,
            &json!(["System.String", name]),
        ) {
            if matches!(
                &err,
                BridgeError::Protocol(msg)
                    if msg.contains("SearchReference")
                        && msg.contains("Default constructor not found")
            ) {
                return Err(BridgeError::State(
                    self.l(
                        "A pesquisa do FM27 ainda não foi aberta nesta sessão (Bridge ≤ 0.4.5): clica uma vez na barra de pesquisa do FM27 ou atualiza o plugin Tactical Bible Bridge para 0.4.6 em Definições › Integrações.",
                        "FM27's search bar hasn't been opened yet this session (Bridge ≤ 0.4.5): click FM27's top search bar once, or update Tactical Bible Bridge to 0.4.6 in Settings › Integrations.",
                    )
                    .to_string(),
                ));
            }
            return Err(err);
        }
        let found = self.poll_until(&FIND_PERSON_POLL_MS, |s| {
            let res = s.read(&[("SearchReference", &sp, FmbIds::SEARCH_PEOPLE)])?;
            let ids: Vec<i64> = Self::items(res.first().and_then(|v| v.as_ref()))
                .into_iter()
                .map(|x| Self::pair(Some(x), FmbIds::KEY_PERSON_ID))
                .filter(|&id| id != 0)
                .collect();
            Ok((!ids.is_empty()).then_some(ids))
        })?;
        let Some(ids) = found else {
            return Ok(None);
        };
        let Some(want_uniq) = uniq.filter(|s| !s.is_empty()) else {
            return Ok(if ids.len() == 1 { Some(ids[0]) } else { None });
        };
        let pair_strs: Vec<String> = ids.iter().map(|&id| FmbIds::person_pairs(id)).collect();
        let reqs: Vec<(&str, &str, i64)> = pair_strs
            .iter()
            .map(|ps| ("PersonReference", ps.as_str(), FmbIds::SEARCH_UNIQUE_ID))
            .collect();
        let uq = self.read(&reqs)?;
        let mut matched = None;
        for (&pid, v) in ids.iter().zip(uq.iter()) {
            if let Some(u) = value_to_id_string(v.as_ref()).filter(|s| !s.is_empty()) {
                self.person_ids.insert(u.clone(), pid);
                if u == want_uniq && matched.is_none() {
                    matched = Some(pid);
                }
            }
        }
        Ok(matched)
    }

    /// Refresh a list of shortlist / scouting targets by `unique_id`, checking the session
    /// `person_ids` cache first (0 `WRITE`s), optionally falling back to `find_person`
    /// when `allow_search_lookup` is `true`, and batch-reading all resolved players in one
    /// `read_persons` call.
    pub fn refresh_players_by_uniq(
        &mut self,
        targets: &[ShortlistEntry],
        allow_search_lookup: bool,
        mut say: impl FnMut(&str),
    ) -> Result<BridgeScoutRefreshResult, BridgeError> {
        let mut resolved: Vec<(String, i64)> = Vec::new();
        let mut missing: Vec<String> = Vec::new();
        let mut search_lookups = 0usize;
        let total = targets.len();

        for (idx, target) in targets.iter().enumerate() {
            let label = if !target.name.trim().is_empty() {
                target.name.clone()
            } else {
                target.uniq.clone().unwrap_or_default()
            };
            let Some(uniq) = target
                .uniq
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                missing.push(label);
                continue;
            };

            if let Some(&pid) = self.person_ids.get(uniq).filter(|&&pid| pid != 0) {
                resolved.push((label, pid));
                continue;
            }

            if !allow_search_lookup {
                missing.push(label);
                continue;
            }

            say(self.lang.pick(
                &format!("A procurar {}/{} · {}", idx + 1, total, label),
                &format!("Looking up {}/{} · {}", idx + 1, total, label),
            ));
            search_lookups += 1;
            match self.find_person(&target.name, Some(uniq))? {
                Some(pid) if pid != 0 => {
                    self.person_ids.insert(uniq.to_string(), pid);
                    resolved.push((label, pid));
                }
                _ => missing.push(label),
            }
        }

        let ids: Vec<i64> = resolved.iter().map(|&(_, pid)| pid).collect();
        let refreshed = if ids.is_empty() {
            Vec::new()
        } else {
            say(self.lang.pick(
                &format!("A atualizar {} jogadores do FM", ids.len()),
                &format!("Refreshing {} players from FM", ids.len()),
            ));
            self.read_persons(&ids, None)?
        };

        let returned_pids: HashSet<i64> = refreshed.iter().map(|p| p.person_id).collect();
        for (label, pid) in resolved {
            if !returned_pids.contains(&pid) {
                missing.push(label);
            }
        }

        Ok(BridgeScoutRefreshResult {
            refreshed,
            missing,
            person_ids: self.person_ids.clone(),
            search_lookups,
        })
    }

    /// Read-only probe of FM's Player Search screen via `REFS` + `TAP Search`, extracting
    /// any candidate `KEY_PERSON_ID` values from tapped `PersonReference` JSON payloads.
    pub fn probe_player_search_screen(&mut self) -> Result<BridgeSearchProbe, BridgeError> {
        let refs_raw = self.ok("REFS", Self::DEFAULT_TIMEOUT_MS)?;
        let tap_cmd = format!("TAP {}", FmbIds::SEARCH_SCREEN_TAP_FILTER);
        let tap_raw = self.ok(&tap_cmd, Self::DEFAULT_TIMEOUT_MS)?;

        let mut candidate_person_ids = Vec::new();
        let mut seen = HashSet::new();
        for record in tap_raw.split('\x1e') {
            let record = record.trim();
            if record.is_empty() {
                continue;
            }
            let json_str = record.rsplit('\t').next().unwrap_or(record).trim();
            if let Ok(val) = serde_json::from_str::<Value>(json_str) {
                Self::collect_person_ids_from_value(&val, &mut candidate_person_ids, &mut seen);
            }
        }

        Ok(BridgeSearchProbe {
            refs_raw,
            tap_raw,
            candidate_person_ids,
        })
    }

    /// Read-only capture of players currently exposed on FM's Player Search screen via
    /// `probe_player_search_screen()` + batched `read_persons()`.
    pub fn read_player_search_screen(&mut self) -> Result<BridgeSearchScreenResult, BridgeError> {
        let probe = self.probe_player_search_screen()?;
        if probe.candidate_person_ids.is_empty() {
            return Err(BridgeError::State(
                self.l(
                    "Não encontrei jogadores visíveis no ecrã de Pesquisa do FM. Abre Pesquisa de Jogadores no FM27 (ou usa `fmb probe-search` para inspecionar os dados capturados) e tenta novamente.",
                    "No visible players found on FM's Player Search screen. Open Player Search in FM27 (or run `fmb probe-search` to inspect captured screen data) and try again.",
                )
                .to_string(),
            ));
        }
        let players = self.read_persons(&probe.candidate_person_ids, None)?;
        Ok(BridgeSearchScreenResult {
            players,
            person_ids: self.person_ids.clone(),
            raw_source: probe.tap_raw,
        })
    }

    pub(super) fn collect_person_ids_from_value(
        val: &Value,
        out: &mut Vec<i64>,
        seen: &mut HashSet<i64>,
    ) {
        match val {
            Value::Array(arr) => {
                for item in arr {
                    Self::collect_person_ids_from_value(item, out, seen);
                }
            }
            Value::Object(obj) => {
                let ty = obj.get("type").and_then(Value::as_str);
                let is_person_ref = ty
                    .map(|t| {
                        t == FmbIds::REF_PERSON
                            || t.ends_with("PersonReference")
                            || t.ends_with("SearchResultReference")
                    })
                    .unwrap_or(true);

                if is_person_ref {
                    if let Some(pid) = Self::pair_opt(Some(val), FmbIds::KEY_PERSON_ID) {
                        if pid > 0 && seen.insert(pid) {
                            out.push(pid);
                        }
                    }
                    if let Some(pid) =
                        Self::num_i64(obj.get(&FmbIds::KEY_PERSON_ID.to_string()))
                    {
                        if pid > 0 && seen.insert(pid) {
                            out.push(pid);
                        }
                    }
                }

                if let Some(entries) = obj.get("entries").and_then(Value::as_array) {
                    for entry in entries {
                        if let Some(arr) = entry.as_array() {
                            if let (Some(k), Some(v)) =
                                (arr.first().and_then(Value::as_i64), arr.get(2))
                            {
                                if k == FmbIds::KEY_PERSON_ID {
                                    if let Some(pid) = Self::num_i64(Some(v)) {
                                        if pid > 0 && seen.insert(pid) {
                                            out.push(pid);
                                        }
                                    }
                                }
                                Self::collect_person_ids_from_value(v, out, seen);
                                continue;
                            }
                        }
                        Self::collect_person_ids_from_value(entry, out, seen);
                    }
                }

                for (k, v) in obj {
                    if k != "pairs" && k != "entries" {
                        Self::collect_person_ids_from_value(v, out, seen);
                    }
                }
            }
            _ => {}
        }
    }

    /// Add one FM `person_id` to FM's shortlist.
    pub fn shortlist_add(
        &mut self,
        c: BridgeContext,
        person: i64,
    ) -> Result<String, BridgeError> {
        let p_rec = |id: i64| dyn_ref(vec![dyn_num(FmbIds::KEY_PERSON_ID, id)]);
        let pairs = FmbIds::action_pairs(FmbIds::ACTION_SHORTLIST_ADD);
        let payload = dyn_ref(vec![
            dyn_num(FmbIds::ACTION_KEY_FLAG1, 1),
            dyn_entry(
                FmbIds::ACTION_KEY_STR_LIST,
                "System.Collections.Generic.List`1",
                json!([["System.String", ""]]),
            ),
            dyn_entry(
                FmbIds::ACTION_KEY_MANAGER,
                "SI.Bindable.DynamicReference",
                p_rec(c.manager),
            ),
            dyn_entry(
                FmbIds::KEY_PERSON_ID,
                "SI.Bindable.DynamicReference",
                p_rec(person),
            ),
            dyn_entry(
                FmbIds::ACTION_KEY_PERSON_LIST,
                "System.Collections.Generic.List`1",
                json!([["SI.Bindable.DynamicReference", p_rec(person)]]),
            ),
            dyn_str(FmbIds::ACTION_KEY_EMPTY_STR, ""),
            dyn_num(FmbIds::ACTION_KEY_ZERO1, 0),
            dyn_num(FmbIds::ACTION_KEY_ZERO2, 0),
        ]);
        self.send(FmbIds::ACTION_EV, "ActionReference", &pairs, &payload)
    }

    /// Push the app's shortlist to FM27's shortlist.
    pub fn push_shortlist(
        &mut self,
        list: &[ShortlistEntry],
        mut say: impl FnMut(&str, f32),
    ) -> Result<BridgeShortlistResult, BridgeError> {
        let c = self.context()?;
        let mut out = BridgeShortlistResult::default();
        let total = list.len();
        for (i, p) in list.iter().enumerate() {
            let frac = if total == 0 {
                0.0
            } else {
                i as f32 / total as f32
            };
            say(&format!("{}/{} · {}", i + 1, total, p.name), frac);
            let person = self.find_person(&p.name, p.uniq.as_deref())?;
            match person {
                Some(pid) => {
                    self.shortlist_add(c, pid)?;
                    out.added.push(p.name.clone());
                }
                None => out.missing.push(p.name.clone()),
            }
        }
        Ok(out)
    }

    /// Nation names for fmsave `nation_id`s, read from the running game (the save stores none).
    /// Read-only; ids FM doesn't know are left out.
    pub fn nation_names(&mut self, ids: &[i32]) -> Result<HashMap<i32, String>, BridgeError> {
        let pairs: Vec<String> = ids.iter().map(|&id| FmbIds::nation_pairs(id as i64)).collect();
        let reqs: Vec<(&str, &str, i64)> = pairs
            .iter()
            .map(|p| ("NationReference", p.as_str(), FmbIds::PROP_NAME))
            .collect();
        let res = self.read(&reqs)?;
        Ok(ids
            .iter()
            .zip(res.iter())
            .filter_map(|(&id, v)| {
                let name = Self::text(v.as_ref());
                (!name.is_empty()).then_some((id, name))
            })
            .collect())
    }

    /// Continents and regions FM offers for a recruitment focus, named by the running game (read-only).
    /// Continents first, then regions, each in FM (id) order; ids FM returns nothing for are skipped.
    /// Ids are the full area ids `create_focus` expects in `BridgeFocusArea::id`.
    pub fn area_catalog(&mut self) -> Result<Vec<BridgeFocusArea>, BridgeError> {
        let ids: Vec<i64> = (0..FmbIds::FOCUS_CONTINENT_SCAN)
            .map(|n| FmbIds::FOCUS_CONTINENT_BASE + n)
            .chain((0..FmbIds::FOCUS_REGION_SCAN).map(|n| FmbIds::FOCUS_REGION_BASE + n))
            .collect();
        let pairs: Vec<String> = ids.iter().map(|&id| FmbIds::area_pairs(id)).collect();
        let reqs: Vec<(&str, &str, i64)> = pairs
            .iter()
            .map(|p| ("NationReference", p.as_str(), FmbIds::PROP_NAME))
            .collect();
        let res = self.read(&reqs)?;
        Ok(ids
            .into_iter()
            .zip(res)
            .filter_map(|(id, v)| {
                let label = Self::text(v.as_ref());
                (!label.is_empty()).then_some(BridgeFocusArea { id, label })
            })
            .collect())
    }

    /// Delete recruitment focus `id` (event `53` on the scouting info reference).
    pub fn delete_focus(&mut self, id: i64) -> Result<(), BridgeError> {
        let c = self.context()?;
        let info_pairs = FmbIds::focus_info_pairs(c);
        self.send(
            FmbIds::FOCUS_REMOVE,
            "ScoutingInfoReference",
            &info_pairs,
            &json!(["SI.Core.DynamicNumber", id.to_string()]),
        )?;
        Ok(())
    }

    /// Read all existing recruitment focuses in FM27.
    pub fn focus_list(&mut self, c: BridgeContext) -> Result<Vec<BridgeFocusItem>, BridgeError> {
        let info_pairs = FmbIds::focus_info_pairs(c);
        let res = self.read(&[("ScoutingInfoReference", &info_pairs, FmbIds::FOCUS_LIST)])?;
        let ids: Vec<i64> = Self::items(res.first().and_then(|v| v.as_ref()))
            .into_iter()
            .filter_map(|x| Self::pair_opt(Some(x), FmbIds::FOCUS_ID))
            .collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let pair_strs: Vec<String> = ids.iter().map(|&id| FmbIds::focus_pairs(c, id)).collect();
        let reqs: Vec<(&str, &str, i64)> = pair_strs
            .iter()
            .map(|ps| ("RecruitmentFocusItemReference", ps.as_str(), FmbIds::FOCUS_NAME))
            .collect();
        let names = self.read(&reqs)?;
        Ok(ids
            .into_iter()
            .zip(names)
            .map(|(id, nm)| BridgeFocusItem {
                id,
                name: nm
                    .as_ref()
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            })
            .collect())
    }

    /// Create a recruitment focus (scout assignment) in FM27 and return the created item.
    pub fn create_focus(
        &mut self,
        req: &BridgeFocusRequest,
        mut say: impl FnMut(&str),
    ) -> Result<BridgeFocusItem, BridgeError> {
        let c = self.context()?;
        let p = FmbIds::focus_pairs(c, -1);
        let areas_res = self.read(&[("RecruitmentFocusItemReference", &p, FmbIds::FOCUS_AREAS)])?;
        if !Self::items(areas_res.first().and_then(|v| v.as_ref())).is_empty() {
            return Err(BridgeError::State(
                self.l(
                    "Há um Recruitment Focus a meio no FM (com áreas escolhidas): termine-o ou cancele-o primeiro.",
                    "There is a Recruitment Focus half-created in FM (with areas chosen): finish or cancel it first.",
                )
                .to_string(),
            ));
        }
        let before: HashSet<i64> = self.focus_list(c)?.into_iter().map(|f| f.id).collect();
        say(self.l("Idade e capacidade", "Age and ability"));
        let num_rec = |n: u16| {
            dyn_ref(vec![
                dyn_num(FmbIds::KEY_NUMBER, n),
                dyn_str(FmbIds::KEY_PAYLOAD, &n.to_string()),
            ])
        };
        self.write(
            "RecruitmentFocusItemReference",
            &p,
            FmbIds::FOCUS_AGE_MIN,
            &num_rec(req.age_min),
        )?;
        self.write(
            "RecruitmentFocusItemReference",
            &p,
            FmbIds::FOCUS_AGE_MAX,
            &num_rec(req.age_max),
        )?;

        self.step_focus_stars(&p, FmbIds::FOCUS_CA, FmbIds::FOCUS_CA_STEP, req.ca_stars)?;
        self.step_focus_stars(&p, FmbIds::FOCUS_PA, FmbIds::FOCUS_PA_STEP, req.pa_stars)?;

        say(self.l("Áreas", "Areas"));
        for a in &req.areas {
            let area_rec = dyn_ref(vec![
                dyn_str(FmbIds::KEY_PAYLOAD, &a.label),
                dyn_entry(
                    FmbIds::KEY_NUMBER,
                    "SI.Bindable.DynamicReference",
                    dyn_ref(vec![dyn_num(FmbIds::KEY_PERSON_ID, a.id)]),
                ),
            ]);
            self.write("RecruitmentFocusItemReference", &p, FmbIds::FOCUS_AREA, &area_rec)?;
            self.send(
                FmbIds::FOCUS_ADD_AREA,
                "RecruitmentFocusItemReference",
                &p,
                &Value::Null,
            )?;
            self.transport.sleep_ms(250);
        }

        say(self.l("Posições", "Positions"));
        self.set_focus_positions(&p, req.any_position, &req.positions)?;

        let short_focus_name: String = req.name.chars().take(25).collect();
        self.write(
            "RecruitmentFocusItemReference",
            &p,
            FmbIds::FOCUS_NAME,
            &json!(["System.String", short_focus_name]),
        )?;
        self.transport.sleep_ms(300);

        say(self.l("A confirmar", "Confirming"));
        self.send(
            FmbIds::FOCUS_CONFIRM,
            "RecruitmentFocusItemReference",
            &p,
            &Value::Null,
        )?;
        const FOCUS_CREATE_POLL_MS: [u64; 4] = [150, 200, 250, 300];
        let created = self.poll_until(&FOCUS_CREATE_POLL_MS, |s| {
            let after = s.focus_list(c)?;
            Ok(after.into_iter().find(|f| !before.contains(&f.id)))
        })?;
        created.ok_or_else(|| {
            BridgeError::State(
                self.l(
                    "O FM não criou o Recruitment Focus.",
                    "FM did not create the Recruitment Focus.",
                )
                .to_string(),
            )
        })
    }

    /// Resets the focus item `pairs` (the write clears stale ticks): "Any position" when `any_position` or no
    /// position is given, otherwise "Any position" off and one pitch toggle per distinct cell.
    /// A duplicate cell is sent once: a second toggle would untick the first.
    pub fn set_focus_positions(
        &mut self,
        pairs: &str,
        any_position: bool,
        positions: &[BridgeFocusPosition],
    ) -> Result<(), BridgeError> {
        let any = any_position || positions.is_empty();
        self.write(
            "RecruitmentFocusItemReference",
            pairs,
            FmbIds::FOCUS_ANY_POSITION,
            &json!(["System.Boolean", if any { "True" } else { "False" }]),
        )?;
        self.transport.sleep_ms(250);
        if any {
            return Ok(());
        }
        let mut seen = HashSet::new();
        for pos in positions.iter().filter(|p| seen.insert((p.slot, p.in_possession))) {
            let rec = dyn_ref(vec![
                dyn_bool(FmbIds::FOCUS_POS_IN_POSSESSION, pos.in_possession),
                dyn_num(FmbIds::FOCUS_POS_BITS, pos.bits),
                dyn_num(FmbIds::FOCUS_POS_SLOT, pos.slot),
            ]);
            self.send(
                FmbIds::FOCUS_POSITION_TOGGLE,
                "RecruitmentFocusItemReference",
                pairs,
                &rec,
            )?;
            self.transport.sleep_ms(150);
        }
        Ok(())
    }

    pub(super) fn step_focus_stars(
        &mut self,
        pairs: &str,
        prop: i64,
        step_ev: i64,
        stars: f32,
    ) -> Result<(), BridgeError> {
        let target = (10.0 + 2.0 * stars).round() as i64;
        for _ in 0..14 {
            let res = self.read(&[("RecruitmentFocusItemReference", pairs, prop)])?;
            let r = res.first().and_then(|v| v.as_ref());
            let v = Self::num_i64(Self::field(r, FmbIds::FOCUS_LEVEL)).unwrap_or(target);
            if v == target {
                return Ok(());
            }
            let dir = if v < target { "1" } else { "0" };
            self.send(
                step_ev,
                "RecruitmentFocusItemReference",
                pairs,
                &json!(["SI.Core.DynamicNumber", dir]),
            )?;
            self.transport.sleep_ms(200);
        }
        Ok(())
    }

}
