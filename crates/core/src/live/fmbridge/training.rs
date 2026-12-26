use super::*;
use crate::types::{
    BridgeCalendarDay, BridgeCalendarSlot, BridgeCoachAssignments,
    BridgeCoachCategory, BridgeCoachEntry, BridgeContext, BridgeError, BridgeFmSchedule,
    BridgeFmfImportSummary, LiveTacticalEffectiveness, TrainingTeam, BridgeSeasonApplySummary,
    BridgeSeasonFixture, BridgeSeasonScan, BridgeTrainingApplySummary,
    BridgeTrainingWeek, BridgeTransport, CalendarSlotEdit, CoachAssignmentPlan, IndividualTrainingRec, Lang,
    LivePlayerTraining, LiveTraining, MentoringGroupRec, Player, RestConditionRule, SeasonWeekPlan,
    TrainingComplaint, TrainingIntensity, TrainingScheduleTemplate,
};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

impl<T: BridgeTransport> FmbClient<T> {
    // ---- Training ----

    pub(super) fn validate_team_ctx(&self, c: BridgeContext) -> Result<(), BridgeError> {
        if c.team <= 0 {
            return Err(BridgeError::State(
                self.l(
                    "Contexto FM inválido: team_id tem de ser > 0.",
                    "Invalid FM context: team_id must be > 0.",
                )
                .to_string(),
            ));
        }
        Ok(())
    }

    pub(super) fn validate_player_training_ctx(
        &self,
        c: BridgeContext,
        person_id: i64,
    ) -> Result<(), BridgeError> {
        if person_id <= 0 || c.team <= 0 || c.manager <= 0 {
            return Err(BridgeError::State(
                self.l(
                    "Contexto de treino individual inválido: person_id, team e manager têm de ser > 0.",
                    "Invalid player training context: person_id, team, and manager must all be > 0.",
                )
                .to_string(),
            ));
        }
        Ok(())
    }

    /// Read FM27's Tactical Effectiveness report for the active tactic (read-only).
    pub fn read_tactical_effectiveness(
        &mut self,
        c: BridgeContext,
    ) -> Result<LiveTacticalEffectiveness, BridgeError> {
        let pairs = FmbIds::tactic_pairs(c);
        let res = self.read(&[("TeamTacticReference", &pairs, FmbIds::TE_PROP_REPORT)])?;
        res.first()
            .and_then(|v| v.as_ref())
            .filter(|v| !v.is_null())
            .and_then(Self::parse_tactical_effectiveness)
            .ok_or_else(|| {
                BridgeError::State(
                    self.l(
                        "O FM não devolveu a Eficácia Tática: abra uma vez o ecrã Táticas.",
                        "FM returned no Tactical Effectiveness: open the Tactics screen once.",
                    )
                    .to_string(),
                )
            })
    }

    /// `None` when the overall value or the Tactical Understanding node is missing, so an unreadable
    /// report is never presented as 0%.
    pub(super) fn parse_tactical_effectiveness(root: &Value) -> Option<LiveTacticalEffectiveness> {
        let tu = Self::field(Some(root), FmbIds::TE_KEY_TU)?;
        let (overall, tactical_understanding) =
            (Self::te_pct(Some(root))?, Self::te_pct(Some(tu))?);
        let tu = Some(tu);
        let area = |k| Self::field(Some(root), k);
        let feedback = [
            FmbIds::TE_KEY_NEXT_MATCH,
            FmbIds::TE_KEY_ABILITY,
            FmbIds::TE_KEY_BUY_IN,
            FmbIds::TE_KEY_TU,
        ]
        .iter()
        .map(|&k| Self::field(area(k), FmbIds::TE_KEY_FEEDBACK))
        .chain(FmbIds::TE_TU_FEEDBACK.iter().map(|&k| Self::field(tu, k)))
        .filter_map(Self::te_text)
        .collect();
        Some(LiveTacticalEffectiveness {
            overall,
            tactical_understanding,
            player_ability: Self::te_pct(area(FmbIds::TE_KEY_ABILITY)),
            player_buy_in: Self::te_pct(area(FmbIds::TE_KEY_BUY_IN)),
            next_match_info: Self::te_pct(area(FmbIds::TE_KEY_NEXT_MATCH)),
            complexity: Self::te_pct(Self::field(tu, FmbIds::TE_KEY_COMPLEXITY)),
            tu_areas: FmbIds::TE_TU_AREAS
                .iter()
                .filter_map(|&(id, key)| Some((key, Self::te_pct(Self::field(tu, id))?)))
                .collect(),
            feedback,
        })
    }

    /// Percentage (0–100) stored under a report node's value record; `None` when absent.
    pub(super) fn te_pct(node: Option<&Value>) -> Option<u8> {
        let value = Self::field(node, FmbIds::TE_KEY_VALUE);
        Self::num_i64(Self::field(value, FmbIds::TE_KEY_PCT)).map(|p| p.clamp(0, 100) as u8)
    }

    /// Staff text without FM's link markup: `\u{1}payload\u{2}Name\u{1}` becomes `Name`.
    pub(super) fn te_text(rec: Option<&Value>) -> Option<String> {
        let raw = Self::field(rec, FmbIds::TE_KEY_TEXT)?.as_str()?;
        let (mut out, mut in_payload, mut in_name) = (String::new(), false, false);
        for ch in raw.chars() {
            match ch {
                '\u{1}' if in_name => in_name = false,
                '\u{1}' => in_payload = true,
                '\u{2}' => (in_payload, in_name) = (false, true),
                _ if !in_payload => out.push(ch),
                _ => {}
            }
        }
        let out = out.trim();
        (!out.is_empty()).then(|| out.to_string())
    }

    /// Read FM27's live Coaching Assignments screen (`TeamTrainingReference|1700935276`),
    /// batch-reading coach names via `PersonReference|1851878757`.
    pub fn read_coach_assignments(
        &mut self,
        c: BridgeContext,
    ) -> Result<BridgeCoachAssignments, BridgeError> {
        let tp = FmbIds::training_pairs(c);
        let res = self.read(&[(
            "TeamTrainingReference",
            &tp,
            FmbIds::TR_PROP_COACH_ASSIGNMENTS,
        )])?;
        let Some(root) = res.first().and_then(|v| v.as_ref()) else {
            return Ok(BridgeCoachAssignments::default());
        };
        if root.is_null() {
            return Ok(BridgeCoachAssignments::default());
        }

        let workloads = Self::parse_coach_cat_metrics(Self::field(
            Some(root),
            FmbIds::TR_KEY_COACH_WORKLOADS,
        ));
        let best_stars = Self::parse_coach_cat_metrics(Self::field(
            Some(root),
            FmbIds::TR_KEY_COACH_BEST_STARS,
        ));

        let mut coaches = Vec::new();
        for item in Self::items(Self::field(Some(root), FmbIds::TR_KEY_COACH_LIST)) {
            let person_field = Self::field(Some(item), FmbIds::TR_KEY_COACH_PERSON);
            let person_id = Self::pair_opt(person_field, FmbIds::KEY_PERSON_ID)
                .or_else(|| Self::num_i64(person_field))
                .unwrap_or(0);

            let mut internal_id = Self::num_i64(Self::field(
                Some(item),
                FmbIds::TR_KEY_COACH_INTERNAL_ID,
            ))
            .unwrap_or(0);

            let mut categories = Vec::with_capacity(FmbIds::TR_COACH_CAT_KEYS.len());
            for &(cat_id, cat_key) in &FmbIds::TR_COACH_CAT_KEYS {
                let cat_rec = Self::field(Some(item), cat_key);
                let can_assign = Self::bool_val(Self::field(cat_rec, FmbIds::TR_KEY_COACH_CAN))
                    .unwrap_or(false);
                let is_assigned =
                    Self::bool_val(Self::field(cat_rec, FmbIds::TR_KEY_COACH_ASSIGNED))
                        .unwrap_or(false);
                let target_rec = Self::field(cat_rec, FmbIds::TR_KEY_COACH_TARGET);
                let target_internal = Self::num_i64(Self::field(
                    target_rec,
                    FmbIds::TR_KEY_COACH_INTERNAL_ID,
                ))
                .or_else(|| Self::num_i64(Self::field(cat_rec, FmbIds::TR_KEY_COACH_INTERNAL_ID)))
                .unwrap_or(0);
                if internal_id == 0 && target_internal != 0 {
                    internal_id = target_internal;
                }
                let rating_box = Self::field(cat_rec, FmbIds::TR_KEY_COACH_RATING);
                let stars = Self::num_i32(
                    Self::field(rating_box, FmbIds::TR_KEY_COACH_RATING_CUR)
                        .or_else(|| Self::field(cat_rec, FmbIds::TR_KEY_COACH_RATING_CUR)),
                    0,
                );
                let resolved_cat_id = Self::num_i32(
                    Self::field(target_rec, FmbIds::TR_KEY_COACH_CAT_ID),
                    cat_id,
                );
                categories.push(BridgeCoachCategory {
                    cat_id: resolved_cat_id,
                    can_assign,
                    is_assigned,
                    stars,
                });
            }

            if internal_id == 0 {
                internal_id = person_id;
            }
            coaches.push(BridgeCoachEntry {
                person_id,
                internal_id,
                name: String::new(),
                categories,
            });
        }

        let mut seen = HashSet::new();
        let unique_pids: Vec<i64> = coaches
            .iter()
            .map(|x| x.person_id)
            .filter(|&pid| pid > 0 && seen.insert(pid))
            .collect();
        if !unique_pids.is_empty() {
            let pair_strs: Vec<String> = unique_pids
                .iter()
                .map(|&pid| FmbIds::person_pairs(pid))
                .collect();
            let reqs: Vec<(&str, &str, i64)> = pair_strs
                .iter()
                .map(|ps| ("PersonReference", ps.as_str(), FmbIds::PROP_NAME))
                .collect();
            let names = self.read(&reqs)?;
            let name_map: HashMap<i64, String> = unique_pids
                .into_iter()
                .zip(names)
                .filter_map(|(pid, val)| {
                    let nm = Self::text(val.as_ref());
                    (!nm.is_empty()).then_some((pid, nm))
                })
                .collect();
            for coach in &mut coaches {
                if let Some(nm) = name_map.get(&coach.person_id) {
                    coach.name = nm.clone();
                }
            }
        }
        for coach in &mut coaches {
            if coach.name.is_empty() {
                coach.name = format!("Coach #{}", coach.person_id);
            }
        }

        Ok(BridgeCoachAssignments {
            coaches,
            workloads,
            best_stars,
        })
    }

    pub(super) fn parse_coach_cat_metrics(val: Option<&Value>) -> Vec<(i32, i32)> {
        let Some(v) = val else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if v.get("entries").is_some() {
            for &(cat_id, cat_key) in &FmbIds::TR_COACH_CAT_KEYS {
                if let Some(entry_val) = Self::field(Some(v), cat_key) {
                    let metric = Self::num_i64(Some(entry_val))
                        .or_else(|| {
                            Self::num_i64(Self::field(
                                Some(entry_val),
                                FmbIds::TR_KEY_COACH_RATING_CUR,
                            ))
                        })
                        .or_else(|| Self::num_i64(Self::field(Some(entry_val), FmbIds::KEY_NUMBER)))
                        .or_else(|| {
                            let r = Self::field(Some(entry_val), FmbIds::TR_KEY_COACH_RATING);
                            Self::num_i64(Self::field(r, FmbIds::TR_KEY_COACH_RATING_CUR))
                        });
                    if let Some(m) = metric.and_then(|n| i32::try_from(n).ok()) {
                        out.push((cat_id, m));
                    }
                }
            }
            return out;
        }

        for (idx, item) in Self::items(Some(v)).into_iter().enumerate() {
            let cat_id = Self::num_i32(
                Self::field(Some(item), FmbIds::TR_KEY_COACH_CAT_ID),
                idx as i32,
            );
            let metric = Self::num_i64(Some(item))
                .or_else(|| {
                    Self::num_i64(Self::field(Some(item), FmbIds::TR_KEY_COACH_RATING_CUR))
                })
                .or_else(|| Self::num_i64(Self::field(Some(item), FmbIds::KEY_NUMBER)))
                .or_else(|| {
                    let r = Self::field(Some(item), FmbIds::TR_KEY_COACH_RATING);
                    Self::num_i64(Self::field(r, FmbIds::TR_KEY_COACH_RATING_CUR))
                });
            if let Some(m) = metric.and_then(|n| i32::try_from(n).ok()) {
                out.push((cat_id, m));
            }
        }
        out
    }

    pub(super) fn parse_calendar_day(d: &Value) -> Option<BridgeCalendarDay> {
        if d.is_null() {
            return None;
        }
        let date = Self::text(Self::field(Some(d), FmbIds::CAL_KEY_DATE));
        let day_name = Self::text(Self::field(Some(d), FmbIds::CAL_KEY_DAY_NAME));
        let flag_match =
            Self::bool_val(Self::field(Some(d), FmbIds::CAL_KEY_IS_MATCH)).unwrap_or(false);

        let mut any_match_slot = false;
        let mut slots = Vec::new();
        for (idx, s) in Self::items(Self::field(Some(d), FmbIds::CAL_KEY_SLOTS))
            .into_iter()
            .enumerate()
        {
            let slot_idx = Self::num_i32(
                Self::field(Some(s), FmbIds::CAL_KEY_SLOT_IDX),
                idx as i32,
            );
            let can_edit = Self::bool_val(Self::field(Some(s), FmbIds::CAL_KEY_SLOT_CAN_EDIT))
                .unwrap_or(false);
            let session_id_opt = Self::num_i64(Self::field(Some(s), FmbIds::CAL_KEY_SESSION_ID))
                .and_then(|n| i32::try_from(n).ok());
            let session_name = Self::text(Self::field(Some(s), FmbIds::CAL_KEY_SESSION_NAME));
            let category_id = Self::num_i32(Self::field(Some(s), FmbIds::CAL_KEY_CAT_ID), -1);

            let match_team = Self::field(Some(s), FmbIds::CAL_KEY_MATCH_TEAM);
            let has_match_team = match match_team {
                Some(v) if !v.is_null() => {
                    if v.get("pairs").is_some() {
                        Self::pair_opt(Some(v), FmbIds::KEY_PERSON_ID).unwrap_or(1) != 0
                    } else {
                        true
                    }
                }
                _ => false,
            };
            let slot_kind = Self::num_i32(Self::field(Some(s), FmbIds::CAL_KEY_SLOT_KIND), 0);
            let has_opponent = Self::field(Some(s), FmbIds::CAL_KEY_SLOT_OPPONENT)
                .is_some_and(|v| !v.is_null());
            let locked_match = !can_edit && session_id_opt.is_none() && !session_name.is_empty();
            if has_match_team
                || slot_kind == FmbIds::CAL_SLOT_KIND_MATCH
                || has_opponent
                || locked_match
            {
                any_match_slot = true;
            }

            slots.push(BridgeCalendarSlot {
                slot_idx,
                can_edit,
                session_id: session_id_opt.unwrap_or(-1),
                session_name,
                category_id,
            });
        }

        if date.is_empty() && slots.is_empty() {
            return None;
        }

        Some(BridgeCalendarDay {
            date,
            day_name,
            is_match_day: flag_match || any_match_slot,
            slots,
        })
    }

    /// Read FM27's live weekly training calendar (`READAT auto CalendarReference|1129607749`,
    /// falling back to plain `READ CalendarReference|1769563753` when Training › Calendar is closed).
    pub fn read_training_calendar(
        &mut self,
        c: BridgeContext,
    ) -> Result<Vec<BridgeCalendarDay>, BridgeError> {
        let pairs = FmbIds::calendar_training_pairs(c);
        let calendar_err_msg = self
            .l(
                "Calendário de treino vazio ou indisponível: abra Treino › Calendário no FM27 uma vez e tente novamente.",
                "Training calendar is empty or unavailable: open Training › Calendar in FM27 once and try again.",
            )
            .to_string();
        let calendar_err = || BridgeError::State(calendar_err_msg.clone());

        let mut days = Vec::new();
        match self.read_at(
            &[("CalendarReference", &pairs, FmbIds::CAL_PROP_DAYS)],
            Some("auto"),
        ) {
            Ok(res) => {
                if let Some(raw_days) = res.first().and_then(|v| v.as_ref()) {
                    for d in Self::items(Some(raw_days)) {
                        if let Some(day) = Self::parse_calendar_day(d) {
                            days.push(day);
                        }
                    }
                }
            }
            Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
            Err(_) => {}
        }

        if days.is_empty() || days.iter().all(|d| d.slots.is_empty()) {
            days.clear();
            let res = match self.read(&[(
                "CalendarReference",
                &pairs,
                FmbIds::CAL_PROP_WEEKS_OVERVIEW,
            )]) {
                Ok(v) => v,
                Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
                Err(_) => return Err(calendar_err()),
            };
            if let Some(raw_weeks) = res.first().and_then(|v| v.as_ref()) {
                for w in Self::items(Some(raw_weeks)) {
                    for &day_key in &FmbIds::CAL_WEEK_DAY_KEYS {
                        if let Some(day_val) = Self::field(Some(w), day_key) {
                            if let Some(day) = Self::parse_calendar_day(day_val) {
                                days.push(day);
                            }
                        }
                    }
                }
            }
        }

        if days.is_empty() || days.iter().all(|d| d.slots.is_empty()) {
            return Err(calendar_err());
        }
        Ok(days)
    }

    /// Parse active mentoring group IDs belonging to `team` from a `UIKEYS MentoringGroupReference` reply.
    pub(super) fn parse_mentoring_uikeys(raw: &str, team: i64) -> Vec<i64> {
        let mut ids = Vec::new();
        for line in raw.split('\x1e') {
            let Some(chan) = line.split_whitespace().nth(2) else {
                continue;
            };
            let mut segs = chan.split('|');
            let Some(ref_type) = segs.next() else {
                continue;
            };
            if ref_type != FmbIds::REF_MENTORING_GROUP {
                continue;
            }
            let Some(pairs) = segs.next() else {
                continue;
            };
            let mut is_mg_type = false;
            let mut pair_team = None;
            let mut group_id = None;
            for kv in pairs.split(';') {
                let Some((k, v)) = kv.split_once('=') else {
                    continue;
                };
                let (Ok(k), Ok(v)) = (k.parse::<i64>(), v.parse::<i64>()) else {
                    continue;
                };
                if k == FmbIds::PAIR_TYPE_KEY && v == FmbIds::PAIR_TYPE_MENTORING_GROUP {
                    is_mg_type = true;
                } else if k == FmbIds::PAIR_FOCUS_TEAM_KEY {
                    pair_team = Some(v);
                } else if k == FmbIds::PAIR_MG_GROUP_KEY {
                    group_id = Some(v);
                }
            }
            if is_mg_type && pair_team == Some(team) {
                if let Some(gid) = group_id.filter(|&id| id > 0) {
                    ids.push(gid);
                }
            }
        }
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// Window size for probing `MentoringGroupReference` IDs in a single batched `READ`.
    const MG_PROBE_CHUNK: i64 = Self::READ_CHUNK_SIZE as i64;
    /// Default upper bound when probing for active or newly created mentoring group IDs.
    const MG_PROBE_MAX: i64 = 360;
    /// Read-back delays after sending `TR_EV_MENTORING_ADD` to discover FM27's monotonic group ID.
    const MG_ADD_POLL_MS: [u64; 4] = [100, 180, 300, 450];

    /// Probe `MentoringGroupReference` IDs `lo..=hi` via `MG_PROP_NAME` (`1851878757`).
    /// Returns `Ok(None)` if every slot returned `ERR` (unreadable / unsupported), otherwise
    /// `Ok(Some(live_ids))` containing every ID whose name is non-null JSON.
    fn probe_mentoring_window(
        &mut self,
        c: BridgeContext,
        lo: i64,
        hi: i64,
    ) -> Result<Option<Vec<i64>>, BridgeError> {
        if hi < lo {
            return Ok(Some(Vec::new()));
        }
        let pairs: Vec<(i64, String)> = (lo..=hi)
            .map(|gid| (gid, FmbIds::mentoring_group_pairs(c, gid)))
            .collect();
        let reqs: Vec<(&str, &str, i64)> = pairs
            .iter()
            .map(|(_, p)| ("MentoringGroupReference", p.as_str(), FmbIds::MG_PROP_NAME))
            .collect();
        let res = self.read(&reqs)?;
        if res.iter().all(Option::is_none) {
            return Ok(None);
        }
        let live = pairs
            .iter()
            .zip(res.iter())
            .filter_map(|((gid, _), val)| {
                val.as_ref().filter(|v| !v.is_null()).map(|_| *gid)
            })
            .collect();
        Ok(Some(live))
    }

    /// Read active mentoring group IDs from `TeamTrainingReference|2035896393`, falling back to
    /// probing `MentoringGroupReference` directly (seeded by `UIKEYS MentoringGroupReference` so
    /// high monotonic IDs are always covered and Training › Mentoring does not need to be open).
    fn read_mentoring_group_ids_with_ceiling(
        &mut self,
        c: BridgeContext,
        min_ceiling: i64,
    ) -> Result<Vec<i64>, BridgeError> {
        let tp = FmbIds::training_pairs(c);
        let res = self.read(&[(
            "TeamTrainingReference",
            &tp,
            FmbIds::TR_PROP_MENTORING_GROUPS,
        )])?;
        let root = res.first().and_then(|v| v.as_ref());
        let list_val = Self::field(root, FmbIds::TR_KEY_MG_LIST).or(root);
        let mut ids = Vec::new();
        for item in Self::items(list_val) {
            if let Some(gid) = Self::pair_opt(Some(item), FmbIds::PAIR_MG_GROUP_KEY)
                .or_else(|| Self::num_i64(Some(item)))
            {
                if gid > 0 {
                    ids.push(gid);
                }
            }
        }
        ids.sort_unstable();
        ids.dedup();
        if !ids.is_empty() {
            return Ok(ids);
        }

        // On FM27 27.2.1 `2035896393` returns `PersonReference`s instead of mentoring groups.
        // Read `UIKEYS` first (fast hint for high IDs), then probe `MentoringGroupReference`
        // directly so active groups are found even when Training › Mentoring is closed and
        // ghost/deleted IDs lingering in `UIKEYS` are filtered out.
        let uikey_ids = match self.ok("UIKEYS MentoringGroupReference", Self::READ_TIMEOUT_MS) {
            Ok(raw) => Self::parse_mentoring_uikeys(&raw, c.team),
            Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
            Err(_) => Vec::new(),
        };
        let max_uikey = uikey_ids.iter().copied().max().unwrap_or(0);
        let hard_cap = Self::MG_PROBE_MAX.max(max_uikey.saturating_add(Self::MG_PROBE_CHUNK));
        let mut live = Vec::new();
        let mut lo = 1i64;
        while lo <= hard_cap {
            let hi = (lo + Self::MG_PROBE_CHUNK - 1).min(hard_cap);
            match self.probe_mentoring_window(c, lo, hi) {
                Ok(Some(found)) => live.extend(found),
                Ok(None) => {
                    if lo == 1 {
                        return Ok(uikey_ids);
                    }
                    break;
                }
                Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
                Err(_) => {
                    if lo == 1 {
                        return Ok(uikey_ids);
                    }
                    break;
                }
            }
            let max_live = live.iter().copied().max().unwrap_or(0);
            let need_more = hi < min_ceiling
                || max_uikey > hi
                || (max_live > 0 && max_live + 15 >= hi);
            if !need_more {
                break;
            }
            lo = hi + 1;
        }
        live.sort_unstable();
        live.dedup();
        Ok(live)
    }

    /// Read active mentoring group IDs from `TeamTrainingReference|2035896393`, falling back to
    /// `UIKEYS MentoringGroupReference` + direct `MentoringGroupReference` probing (FM27 27.2.1).
    pub fn read_mentoring_group_ids(&mut self, c: BridgeContext) -> Result<Vec<i64>, BridgeError> {
        self.read_mentoring_group_ids_with_ceiling(c, Self::MG_PROBE_CHUNK)
    }

    /// Read `(name, sorted member person_ids)` of each mentoring group in `ids` in one `READ`
    /// using live-verified `MG_PROP_NAME` (`1851878757`) and `MG_PROP_MEMBERS` (`1919492167`).
    /// Returns `None` if any group read failed (`ERR`) or returned `null`.
    #[allow(clippy::type_complexity)]
    pub(super) fn read_mentoring_groups(
        &mut self,
        c: BridgeContext,
        ids: &[i64],
    ) -> Result<Option<Vec<(String, Vec<i64>)>>, BridgeError> {
        let pairs: Vec<String> = ids
            .iter()
            .map(|&gid| FmbIds::mentoring_group_pairs(c, gid))
            .collect();
        let reqs: Vec<(&str, &str, i64)> = pairs
            .iter()
            .flat_map(|p| {
                [FmbIds::MG_PROP_NAME, FmbIds::MG_PROP_MEMBERS]
                    .map(|prop| ("MentoringGroupReference", p.as_str(), prop))
            })
            .collect();
        let res = self.read(&reqs)?;
        if res.len() != ids.len() * 2
            || res.iter().any(Option::is_none)
            || res
                .chunks(2)
                .any(|r| r[0].as_ref().is_some_and(Value::is_null))
        {
            return Ok(None);
        }
        Ok(Some(
            res.chunks(2)
                .map(|r| {
                    let mut members: Vec<i64> = Self::items(r[1].as_ref())
                        .into_iter()
                        .map(|x| Self::pair(Some(x), FmbIds::KEY_PERSON_ID))
                        .filter(|&pid| pid > 0)
                        .collect();
                    members.sort_unstable();
                    (Self::text(r[0].as_ref()), members)
                })
                .collect(),
        ))
    }

    /// Read live condition intensity rules (`(tier, intensity_id, label)`), trying `READAT auto`
    /// first and falling back to plain `READ`.
    pub fn read_rest_conditions(
        &mut self,
        c: BridgeContext,
    ) -> Result<Vec<(i32, i32, String)>, BridgeError> {
        let tp = FmbIds::training_pairs(c);
        let parse_row = |item: &Value| -> Option<(i32, i32, String)> {
            let tier = Self::num_i32(Self::field(Some(item), FmbIds::TR_KEY_REST_TIER), -1);
            let rec_field = Self::field(Some(item), FmbIds::TR_KEY_REST_REC);
            let val_field = Self::field(Some(item), FmbIds::TR_KEY_REST_VAL);
            let intensity_id = Self::num_i32(
                Self::field(rec_field, FmbIds::KEY_NUMBER)
                    .or_else(|| Self::field(val_field, FmbIds::KEY_NUMBER))
                    .or(val_field),
                -1,
            );
            let label = Self::text(
                Self::field(rec_field, FmbIds::KEY_PAYLOAD)
                    .or_else(|| Self::field(val_field, FmbIds::KEY_PAYLOAD)),
            );
            if tier >= 0 && intensity_id >= 0 {
                Some((tier, intensity_id, label))
            } else {
                None
            }
        };
        let parse_rows = |val: Option<&Value>| -> Vec<(i32, i32, String)> {
            let mut out = Vec::new();
            let list = Self::items(val);
            if !list.is_empty() {
                for item in list {
                    if let Some(row) = parse_row(item) {
                        out.push(row);
                    }
                }
            } else if let Some(single) = val.filter(|v| v.is_object()) {
                if let Some(row) = parse_row(single) {
                    out.push(row);
                }
            }
            out
        };

        if let Ok(at_res) = self.read_at(
            &[(
                "TeamTrainingReference",
                &tp,
                FmbIds::TR_PROP_REST_CONDITIONS,
            )],
            Some("auto"),
        ) {
            let rows = parse_rows(at_res.first().and_then(|v| v.as_ref()));
            if !rows.is_empty() {
                return Ok(rows);
            }
        }

        let res = self.read(&[(
            "TeamTrainingReference",
            &tp,
            FmbIds::TR_PROP_REST_CONDITIONS,
        )])?;
        Ok(parse_rows(res.first().and_then(|v| v.as_ref())))
    }

    pub(super) fn set_player_focus_inner(
        &mut self,
        c: BridgeContext,
        person_id: i64,
        focus_id: i32,
        focus_label: &str,
    ) -> Result<(bool, Option<i64>), BridgeError> {
        self.validate_player_training_ctx(c, person_id)?;
        let pairs = FmbIds::player_training_pairs(c, person_id);
        let res = self.read(&[("PlayerTrainingReference", &pairs, FmbIds::PT_PROP_FOCUS)])?;
        let rec = self.player_rec(res.into_iter().next().flatten(), Self::FOCUS_UNAVAILABLE)?;
        self.write_focus(&pairs, rec, focus_id, focus_label)
    }

    pub(super) const FOCUS_UNAVAILABLE: (&'static str, &'static str) = (
        "Dados de foco individual indisponíveis para o jogador.",
        "Individual focus data unavailable for player.",
    );
    pub(super) const OOP_UNAVAILABLE: (&'static str, &'static str) = (
        "Dados de treino sem bola indisponíveis para o jogador.",
        "Out-of-possession training data unavailable for player.",
    );
    pub(super) const POS_UNAVAILABLE: (&'static str, &'static str) = (
        "Dados de posição/papel individual indisponíveis para o jogador.",
        "Individual position/role data unavailable for player.",
    );

    /// The player's training record, or the `unavailable` error when FM returned nothing usable.
    pub(super) fn player_rec(
        &self,
        value: Option<Value>,
        unavailable: (&str, &str),
    ) -> Result<Value, BridgeError> {
        value
            .filter(|v| !v.is_null())
            .ok_or_else(|| BridgeError::State(self.l(unavailable.0, unavailable.1).to_string()))
    }

    /// Current id under `key` (`PT_KEY_FOCUS_CUR` or `PT_KEY_OOP_CUR`) of a focus or OOP record.
    pub(super) fn cur_id_of(rec: &Value, key: i64) -> Option<i32> {
        let cur = Self::field(Some(rec), key);
        Self::num_i64(Self::field(cur, FmbIds::KEY_NUMBER)).and_then(|n| i32::try_from(n).ok())
    }

    /// Staff id FM reports on a focus record, if positive.
    pub(super) fn staff_of(rec: &Value) -> Option<i64> {
        let ctx = Self::field(Some(rec), FmbIds::PT_KEY_CTX);
        let staff_ref = Self::field(ctx, FmbIds::PT_KEY_STAFF);
        Self::num_i64(Self::field(staff_ref, FmbIds::KEY_PERSON_ID))
            .or_else(|| Self::pair_opt(staff_ref, FmbIds::KEY_PERSON_ID))
            .filter(|&id| id > 0)
    }

    /// Current (position bits, role bits) of a position record; handles both record shapes.
    pub(super) fn pos_role_of(rec: &Value) -> (Option<u64>, Option<u64>) {
        let cur_entry = Self::field(Some(rec), FmbIds::PT_KEY_POS_CUR);
        let cur_inner = Self::field(cur_entry, FmbIds::KEY_NUMBER);
        if cur_inner.is_some_and(|v| v.is_object()) {
            (
                Self::num_u64(Self::field(cur_inner, FmbIds::PT_KEY_POS_BIT)),
                Self::num_u64(Self::field(cur_inner, FmbIds::KEY_NUMBER)),
            )
        } else {
            (
                Self::num_u64(Self::field(cur_entry, FmbIds::PT_KEY_POS_BIT)),
                Self::num_u64(cur_inner),
            )
        }
    }

    /// Focus or OOP record with `key` (`PT_KEY_FOCUS_CUR` or `PT_KEY_OOP_CUR`) set to `id`.
    pub(super) fn cur_write(mut rec: Value, key: i64, id: i32, label: &str) -> Value {
        let new_val = dyn_ref(vec![
            dyn_num(FmbIds::KEY_NUMBER, id),
            dyn_str(FmbIds::KEY_PAYLOAD, label),
        ]);
        set_record_entry(&mut rec, key, "SI.Bindable.DynamicReference", new_val);
        rec
    }

    /// Position record with the new position/role set in place.
    pub(super) fn pos_write(mut rec: Value, pos_bits: u64, role_bits: u64, label: &str) -> Value {
        let new_val = dyn_ref(vec![
            dyn_str(FmbIds::KEY_PAYLOAD, label),
            dyn_entry(
                FmbIds::KEY_NUMBER,
                "SI.Bindable.DynamicReference",
                dyn_ref(vec![
                    dyn_num(FmbIds::PT_KEY_POS_BIT, pos_bits),
                    dyn_str(FmbIds::KEY_PAYLOAD, label),
                    dyn_num(FmbIds::KEY_NUMBER, role_bits),
                ]),
            ),
        ]);
        set_record_entry(
            &mut rec,
            FmbIds::PT_KEY_POS_CUR,
            "SI.Bindable.DynamicReference",
            new_val,
        );
        rec
    }

    /// Set a player's Additional Focus (`1347709286` -> mutate `1916366157` -> `SENDJ 1280659764`).
    pub fn set_player_focus(
        &mut self,
        c: BridgeContext,
        person_id: i64,
        focus_id: i32,
        focus_label: &str,
    ) -> Result<bool, BridgeError> {
        Ok(self
            .set_player_focus_inner(c, person_id, focus_id, focus_label)?
            .0)
    }

    /// Set a player's Out-of-Possession role training (`1180201071` -> mutate `1177831020` -> `SENDJ 1176516205`).
    pub fn set_player_oop_training(
        &mut self,
        c: BridgeContext,
        person_id: i64,
        oop_id: i32,
        oop_label: &str,
    ) -> Result<bool, BridgeError> {
        self.validate_player_training_ctx(c, person_id)?;
        let pairs = FmbIds::player_training_pairs(c, person_id);
        let res = self.read(&[("PlayerTrainingReference", &pairs, FmbIds::PT_PROP_OOP)])?;
        let rec = self.player_rec(res.into_iter().next().flatten(), Self::OOP_UNAVAILABLE)?;
        self.write_oop(&pairs, rec, oop_id, oop_label)
    }

    /// Set a player's individual training intensity (`SENDJ 1735948081`).
    pub fn set_player_intensity(
        &mut self,
        c: BridgeContext,
        person_id: i64,
        intensity: TrainingIntensity,
        staff_id: i64,
    ) -> Result<(), BridgeError> {
        self.validate_player_training_ctx(c, person_id)?;
        let pairs = FmbIds::player_training_pairs(c, person_id);
        let resolved_staff = if staff_id > 0 { staff_id } else { c.manager };
        let rec = dyn_ref(vec![
            dyn_str(FmbIds::KEY_PAYLOAD, intensity.fm_label()),
            dyn_entry(
                FmbIds::PT_KEY_CTX,
                "SI.Bindable.DynamicReference",
                dyn_ref(vec![
                    dyn_entry(
                        FmbIds::REF_TEAM_TRAINING_TEAM,
                        "SI.Bindable.DynamicReference",
                        dyn_ref(vec![dyn_num(FmbIds::KEY_PERSON_ID, c.team)]),
                    ),
                    dyn_entry(
                        FmbIds::PT_KEY_STAFF,
                        "SI.Bindable.DynamicReference",
                        dyn_ref(vec![dyn_num(FmbIds::KEY_PERSON_ID, resolved_staff)]),
                    ),
                ]),
            ),
            dyn_bool(FmbIds::PT_KEY_INT_FLAG1, true),
            dyn_bool(FmbIds::PT_KEY_INT_FLAG2, false),
            dyn_num(FmbIds::KEY_NUMBER, intensity.fm_id()),
        ]);
        self.send(
            FmbIds::TR_EV_PLAYER_INTENSITY,
            "PlayerTrainingReference",
            &pairs,
            &rec,
        )?;
        Ok(())
    }

    /// Set a player's In-Possession position/role training (`1347707238` -> mutate `1484020313` -> `SENDJ 2052018511`).
    pub fn set_player_position_role(
        &mut self,
        c: BridgeContext,
        person_id: i64,
        pos_bits: u64,
        role_bits: u64,
        role_label: &str,
    ) -> Result<bool, BridgeError> {
        self.validate_player_training_ctx(c, person_id)?;
        let pairs = FmbIds::player_training_pairs(c, person_id);
        let res = self.read(&[("PlayerTrainingReference", &pairs, FmbIds::PT_PROP_POS)])?;
        let rec = self.player_rec(res.into_iter().next().flatten(), Self::POS_UNAVAILABLE)?;
        self.write_position(&pairs, rec, pos_bits, role_bits, role_label)
    }

    /// Writes only the focus, OOP and position/role props that differ from FM's current values.
    /// Returns the staff id FM reports on the focus record, if any.
    pub(super) fn apply_player_props(
        &mut self,
        pairs: &str,
        rec: &IndividualTrainingRec,
        [focus, oop, pos]: [Option<Value>; 3],
    ) -> Result<Option<i64>, BridgeError> {
        let focus = self.player_rec(focus, Self::FOCUS_UNAVAILABLE)?;
        let (_, staff_id) = self.write_focus(pairs, focus, rec.focus_id, rec.focus_en)?;
        let base_code = slot_base_code(&rec.slot_code);
        let is_gk = base_code.eq_ignore_ascii_case("GK");
        if !is_gk {
            let oop = self.player_rec(oop, Self::OOP_UNAVAILABLE)?;
            self.write_oop(pairs, oop, rec.oop_training_id, rec.oop_training_label)?;
        }
        let Some((pos_bits, role_spec)) =
            FmbIds::ip_bits(base_code).zip(FmbIds::tactic_role(rec.ip_role_id))
        else {
            return Ok(staff_id);
        };
        if pos_bits != 1 && !is_gk {
            let pos = self.player_rec(pos, Self::POS_UNAVAILABLE)?;
            self.write_position(pairs, pos, pos_bits, role_spec.bits, role_spec.en_name)?;
        }
        Ok(staff_id)
    }

    /// Sends the focus record unless FM already holds `focus_id`. Returns whether it was sent and the staff id.
    pub(super) fn write_focus(
        &mut self,
        pairs: &str,
        rec: Value,
        focus_id: i32,
        label: &str,
    ) -> Result<(bool, Option<i64>), BridgeError> {
        let staff_id = Self::staff_of(&rec);
        if Self::cur_id_of(&rec, FmbIds::PT_KEY_FOCUS_CUR) == Some(focus_id) {
            return Ok((false, staff_id));
        }
        let rec = Self::cur_write(rec, FmbIds::PT_KEY_FOCUS_CUR, focus_id, label);
        self.send(
            FmbIds::TR_EV_PLAYER_FOCUS,
            "PlayerTrainingReference",
            pairs,
            &rec,
        )?;
        Ok((true, staff_id))
    }

    /// Sends the OOP record unless FM already holds `oop_id`. Returns whether it was sent.
    pub(super) fn write_oop(
        &mut self,
        pairs: &str,
        rec: Value,
        oop_id: i32,
        label: &str,
    ) -> Result<bool, BridgeError> {
        if Self::cur_id_of(&rec, FmbIds::PT_KEY_OOP_CUR) == Some(oop_id) {
            return Ok(false);
        }
        let rec = Self::cur_write(rec, FmbIds::PT_KEY_OOP_CUR, oop_id, label);
        self.send(
            FmbIds::TR_EV_PLAYER_OOP,
            "PlayerTrainingReference",
            pairs,
            &rec,
        )?;
        Ok(true)
    }

    /// Sends the position/role record unless FM already holds both values. Returns whether it was sent.
    pub(super) fn write_position(
        &mut self,
        pairs: &str,
        rec: Value,
        pos_bits: u64,
        role_bits: u64,
        label: &str,
    ) -> Result<bool, BridgeError> {
        if Self::pos_role_of(&rec) == (Some(pos_bits), Some(role_bits)) {
            return Ok(false);
        }
        let rec = Self::pos_write(rec, pos_bits, role_bits, label);
        self.send(
            FmbIds::TR_EV_PLAYER_POS,
            "PlayerTrainingReference",
            pairs,
            &rec,
        )?;
        Ok(true)
    }

    /// Matches each rec to a FM person by uid. Unmatched recs are counted as skipped with a note.
    pub(super) fn resolve_training_targets(
        &self,
        recs: &[IndividualTrainingRec],
        squad: &[Player],
        uid_map: &HashMap<String, i64>,
        summary: &mut BridgeTrainingApplySummary,
    ) -> Vec<(usize, i64)> {
        let mut resolved = Vec::with_capacity(recs.len());
        for (idx, rec) in recs.iter().enumerate() {
            let player = squad.iter().find(|p| p.id == rec.player_id);
            let person_id = player
                .and_then(|p| {
                    p.meta
                        .uid
                        .as_deref()
                        .or(p.uniq.as_deref())
                        .or(p.uid.as_deref())
                })
                .and_then(|u| uid_map.get(u.trim()).copied())
                .filter(|&pid| pid > 0);
            let Some(person_id) = person_id else {
                summary.skipped += 1;
                summary.notes.push(format!(
                    "{}: {}",
                    rec.player_name,
                    self.l("não encontrado no FM (uid)", "not found in FM (uid)")
                ));
                continue;
            };
            resolved.push((idx, person_id));
        }
        resolved
    }

    /// Reads focus, OOP and position props for each player in one batched READ.
    pub(super) fn read_training_rows(
        &mut self,
        pairs: &[String],
    ) -> Result<Vec<[Option<Value>; 3]>, BridgeError> {
        let reqs: Vec<(&str, &str, i64)> = pairs
            .iter()
            .flat_map(|pair| {
                [
                    FmbIds::PT_PROP_FOCUS,
                    FmbIds::PT_PROP_OOP,
                    FmbIds::PT_PROP_POS,
                ]
                .map(|prop| ("PlayerTrainingReference", pair.as_str(), prop))
            })
            .collect();
        let mut props = self.read(&reqs)?.into_iter();
        Ok(pairs
            .iter()
            .map(|_| std::array::from_fn(|_| props.next().flatten()))
            .collect())
    }

    /// Reads the individual training and training complaints FM currently holds for each player in
    /// `squad`, by player id. Players FM can't match or can't train here (FM reports focus `-2` for
    /// players loaned out) are left out.
    pub fn read_player_training(
        &mut self,
        squad: &[Player],
    ) -> Result<LiveTraining, BridgeError> {
        let c = self.context()?;
        let uid_map = self.persons_of(c)?;
        let targets: Vec<(&Player, i64)> = squad
            .iter()
            .filter_map(|p| player_person_id(p, &uid_map).map(|pid| (p, pid)))
            .collect();
        for &(_, pid) in &targets {
            self.validate_player_training_ctx(c, pid)?;
        }
        let pairs: Vec<(String, String)> = targets
            .iter()
            .map(|&(_, pid)| (FmbIds::player_training_pairs(c, pid), FmbIds::person_pairs(pid)))
            .collect();
        let reqs: Vec<(&str, &str, i64)> = pairs
            .iter()
            .flat_map(|(training, person)| {
                [
                    ("PlayerTrainingReference", training.as_str(), FmbIds::PT_PROP_FOCUS),
                    ("PlayerTrainingReference", training.as_str(), FmbIds::PT_PROP_OOP),
                    ("PersonReference", person.as_str(), FmbIds::PROP_TRAINING_HAPPINESS),
                ]
            })
            .collect();
        let recs = self.read(&reqs)?;
        let players = targets
            .iter()
            .zip(recs.as_chunks::<3>().0)
            .filter_map(|(&(p, _), rec)| Some((p.id.clone(), Self::live_training_of(rec)?)))
            .collect();
        let day = self.read_week_start(c)?;
        Ok(LiveTraining { day, players })
    }

    /// Start of the current game week, from the calendar overview FM keeps without its screen open.
    fn read_week_start(&mut self, c: BridgeContext) -> Result<Option<i64>, BridgeError> {
        let pairs = FmbIds::calendar_training_pairs(c);
        let weeks = self.read(&[(
            "CalendarReference",
            &pairs,
            FmbIds::CAL_PROP_WEEKS_OVERVIEW,
        )])?;
        let first = Self::items(weeks.first().and_then(|v| v.as_ref())).into_iter().next();
        let (y, m, d) = match Self::field(first, FmbIds::CAL_WEEK_KEY_START_DATE)
            .and_then(Value::as_str)
            .and_then(crate::planning::training::parse_ymd)
        {
            Some(date) => date,
            None => return Ok(None),
        };
        Ok(Some(crate::planning::training::ymd_to_days(y, m, d)))
    }

    /// Focus, out-of-possession and happiness records of one player, in that order.
    fn live_training_of(rec: &[Option<Value>; 3]) -> Option<LivePlayerTraining> {
        let focus_id = Self::cur_id_of(rec[0].as_ref()?, FmbIds::PT_KEY_FOCUS_CUR)?;
        (focus_id >= -1).then(|| LivePlayerTraining {
            focus_id,
            oop_id: rec[1].as_ref().and_then(|r| Self::cur_id_of(r, FmbIds::PT_KEY_OOP_CUR)),
            complaints: Self::complaints_of(rec[2].as_ref()),
        })
    }

    fn complaints_of(happiness: Option<&Value>) -> Option<BTreeSet<TrainingComplaint>> {
        let texts = Self::field(happiness, FmbIds::KEY_HAPPINESS_NEGATIVES)?.as_array()?;
        Some(
            texts
                .iter()
                .filter_map(|typed| typed.get(1)?.as_str())
                .filter_map(TrainingComplaint::from_fm_text)
                .collect(),
        )
    }

    /// Apply individual training recommendations (focus, OOP role, IP position/role, intensity)
    /// for all matched players in `squad`.
    pub fn apply_individual_training(
        &mut self,
        recs: &[IndividualTrainingRec],
        squad: &[Player],
        mut say: impl FnMut(&str),
    ) -> Result<BridgeTrainingApplySummary, BridgeError> {
        let c = self.context()?;
        self.validate_team_ctx(c)?;
        if c.manager <= 0 {
            return Err(BridgeError::State(
                self.l(
                    "Contexto FM inválido: manager_id tem de ser > 0.",
                    "Invalid FM context: manager_id must be > 0.",
                )
                .to_string(),
            ));
        }
        let uid_map = self.persons_of(c)?;
        let mut summary = BridgeTrainingApplySummary {
            section: "individual".to_string(),
            ..Default::default()
        };
        let total = recs.len();

        let resolved = self.resolve_training_targets(recs, squad, &uid_map, &mut summary);
        for &(_, pid) in &resolved {
            self.validate_player_training_ctx(c, pid)?;
        }
        let pairs: Vec<String> = resolved
            .iter()
            .map(|&(_, pid)| FmbIds::player_training_pairs(c, pid))
            .collect();
        let rows = self.read_training_rows(&pairs)?;
        for (n, (&(idx, person_id), row)) in resolved.iter().zip(rows).enumerate() {
            let rec = &recs[idx];
            say(&format!("{}/{} · {}", idx + 1, total, rec.player_name));
            let staff = self.apply_player_props(&pairs[n], rec, row)?;
            self.set_player_intensity(c, person_id, rec.intensity, staff.unwrap_or(c.manager))?;
            summary.applied += 1;
            self.transport.sleep_ms(50);
        }

        Ok(summary)
    }

    /// Apply rest/condition intensity rules (`tier 0..=4`, `intensity 0..=3`).
    pub fn apply_rest_intensity(
        &mut self,
        rules: &[RestConditionRule],
    ) -> Result<BridgeTrainingApplySummary, BridgeError> {
        let c = self.context()?;
        self.validate_team_ctx(c)?;
        let tp = FmbIds::training_pairs(c);
        let mut summary = BridgeTrainingApplySummary {
            section: "rest".to_string(),
            ..Default::default()
        };
        // Best effort: if the live read fails, every rule is written, as before.
        let live = self.read_rest_conditions(c).unwrap_or_default();

        for rule in rules {
            if !(0..=4).contains(&rule.tier) || !(0..=3).contains(&rule.intensity_id) {
                summary.skipped += 1;
                summary.notes.push(format!(
                    "tier {} / intensity {} out of range",
                    rule.tier, rule.intensity_id
                ));
                continue;
            }
            if live
                .iter()
                .any(|&(tier, id, _)| tier == rule.tier && id == rule.intensity_id)
            {
                summary.applied += 1;
                continue;
            }
            let payload = dyn_ref(vec![
                dyn_num(FmbIds::KEY_NUMBER, rule.intensity_id),
                dyn_str(FmbIds::KEY_PAYLOAD, rule.intensity_label),
                dyn_num(FmbIds::TR_KEY_REST_TIER, rule.tier),
            ]);
            self.send(
                FmbIds::TR_EV_SET_REST_INTENSITY,
                "TeamTrainingReference",
                &tp,
                &payload,
            )?;
            summary.applied += 1;
            self.transport.sleep_ms(100);
        }

        Ok(summary)
    }

    /// Apply coach-to-category assignment changes (`TR_EV_ASSIGN_COACH` / `TR_EV_UNASSIGN_COACH`).
    pub fn apply_coach_assignments(
        &mut self,
        plan: &CoachAssignmentPlan,
    ) -> Result<BridgeTrainingApplySummary, BridgeError> {
        let c = self.context()?;
        self.validate_team_ctx(c)?;
        let tp = FmbIds::training_pairs(c);
        let mut summary = BridgeTrainingApplySummary {
            section: "coaches".to_string(),
            ..Default::default()
        };

        for ch in &plan.changes {
            let ev = if ch.assign {
                FmbIds::TR_EV_ASSIGN_COACH
            } else {
                FmbIds::TR_EV_UNASSIGN_COACH
            };
            let payload = dyn_ref(vec![
                dyn_num(FmbIds::TR_KEY_COACH_INTERNAL_ID, ch.coach_internal_id),
                dyn_num(FmbIds::TR_KEY_COACH_CAT_ID, ch.cat_id),
            ]);
            self.send(ev, "TeamTrainingReference", &tp, &payload)?;
            summary.applied += 1;
            self.transport.sleep_ms(100);
        }

        Ok(summary)
    }

    fn validate_mentoring_group_args(
        &self,
        c: BridgeContext,
        group_id: i64,
        person_ids: &[i64],
    ) -> Result<Vec<i64>, BridgeError> {
        self.validate_team_ctx(c)?;
        if group_id <= 0 {
            return Err(BridgeError::State(
                self.l(
                    "ID de grupo de mentoria inválido (tem de ser > 0).",
                    "Invalid mentoring group ID (must be > 0).",
                )
                .to_string(),
            ));
        }
        let valid_pids: Vec<i64> = person_ids.iter().copied().filter(|&pid| pid > 0).collect();
        if valid_pids.len() < 3 || valid_pids.len() != person_ids.len() {
            return Err(BridgeError::State(
                self.l(
                    "Um grupo de mentoria precisa de pelo menos 3 jogadores válidos (person_id > 0).",
                    "A mentoring group requires at least 3 valid players (person_id > 0).",
                )
                .to_string(),
            ));
        }
        Ok(valid_pids)
    }

    fn write_mentoring_group_contents(
        &mut self,
        c: BridgeContext,
        group_id: i64,
        name: &str,
        valid_pids: &[i64],
    ) -> Result<(), BridgeError> {
        let mg_pairs = FmbIds::mentoring_group_pairs(c, group_id);
        let members_payload = Value::Array(
            valid_pids
                .iter()
                .map(|&pid| json!([FmbIds::REF_PERSON, person_ref(pid)]))
                .collect(),
        );
        // FM27 27.2.1 ignores MG_EV_EDIT (64) unless MG_PROP_MEMBERS (1919492167) is written first.
        self.write(
            "MentoringGroupReference",
            &mg_pairs,
            FmbIds::MG_PROP_MEMBERS,
            &members_payload,
        )?;
        self.transport.sleep_ms(100);
        self.send(
            FmbIds::MG_EV_EDIT,
            "MentoringGroupReference",
            &mg_pairs,
            &members_payload,
        )?;
        self.transport.sleep_ms(150);

        self.send(
            FmbIds::MG_EV_RENAME,
            "MentoringGroupReference",
            &mg_pairs,
            &json!(["System.String", name]),
        )?;
        self.transport.sleep_ms(150);
        Ok(())
    }

    /// Discover the newly created mentoring group ID after sending `TR_EV_MENTORING_ADD`.
    /// FM27 assigns monotonically increasing group IDs and never reuses deleted IDs, so guessing
    /// `max + 1` targets non-existent IDs whenever groups were previously deleted.
    fn discover_new_mentoring_group_id(
        &mut self,
        c: BridgeContext,
        known: &HashSet<i64>,
    ) -> Result<Option<i64>, BridgeError> {
        let fast_ceiling = known
            .iter()
            .copied()
            .max()
            .unwrap_or(0)
            .saturating_add(20)
            .max(Self::MG_PROBE_CHUNK);
        for (attempt, &delay_ms) in Self::MG_ADD_POLL_MS.iter().enumerate() {
            self.transport.sleep_ms(delay_ms);
            let ceiling = if attempt < 2 {
                fast_ceiling
            } else {
                Self::MG_PROBE_MAX.max(fast_ceiling)
            };
            let ids = self.read_mentoring_group_ids_with_ceiling(c, ceiling)?;
            if let Some(new_gid) = ids.into_iter().find(|gid| !known.contains(gid)) {
                return Ok(Some(new_gid));
            }
        }
        Ok(None)
    }

    /// Create a single mentoring group by explicit FM `person_id`s (`>= 3`, all `> 0`) at a
    /// caller-supplied `group_id`. Prefer `create_mentoring_group_auto` when FM27 may assign a
    /// non-sequential monotonic group ID.
    pub fn create_mentoring_group(
        &mut self,
        c: BridgeContext,
        group_id: i64,
        name: &str,
        person_ids: &[i64],
    ) -> Result<(), BridgeError> {
        let valid_pids = self.validate_mentoring_group_args(c, group_id, person_ids)?;
        let tp = FmbIds::training_pairs(c);
        let null_ref = json!(["SI.Bindable.NullReference", "SI.Bindable.NullReference"]);
        self.send(
            FmbIds::TR_EV_MENTORING_ADD,
            "TeamTrainingReference",
            &tp,
            &null_ref,
        )?;
        self.transport.sleep_ms(150);
        self.write_mentoring_group_contents(c, group_id, name, &valid_pids)
    }

    /// Create a mentoring group via `TR_EV_MENTORING_ADD`, discover the real monotonic group ID
    /// FM27 created (not in `known`), write its members and name, and return the assigned ID.
    pub fn create_mentoring_group_auto(
        &mut self,
        c: BridgeContext,
        known: &mut HashSet<i64>,
        name: &str,
        person_ids: &[i64],
    ) -> Result<i64, BridgeError> {
        let fallback_id = known.iter().copied().max().unwrap_or(0) + 1;
        let valid_pids = self.validate_mentoring_group_args(c, fallback_id, person_ids)?;
        let tp = FmbIds::training_pairs(c);
        let null_ref = json!(["SI.Bindable.NullReference", "SI.Bindable.NullReference"]);
        self.send(
            FmbIds::TR_EV_MENTORING_ADD,
            "TeamTrainingReference",
            &tp,
            &null_ref,
        )?;
        let gid = self
            .discover_new_mentoring_group_id(c, known)?
            .unwrap_or(fallback_id);
        known.insert(gid);
        self.write_mentoring_group_contents(c, gid, name, &valid_pids)?;
        Ok(gid)
    }

    /// Update an existing mentoring group's members and name in place.
    pub fn update_mentoring_group(
        &mut self,
        c: BridgeContext,
        group_id: i64,
        name: &str,
        person_ids: &[i64],
    ) -> Result<(), BridgeError> {
        let valid_pids = self.validate_mentoring_group_args(c, group_id, person_ids)?;
        self.write_mentoring_group_contents(c, group_id, name, &valid_pids)
    }

    /// Delete one mentoring group by FM group ID (`TR_EV_MENTORING_DELETE`).
    pub fn delete_mentoring_group(
        &mut self,
        c: BridgeContext,
        group_id: i64,
    ) -> Result<(), BridgeError> {
        self.validate_team_ctx(c)?;
        if group_id <= 0 {
            return Err(BridgeError::State(
                self.l(
                    "ID de grupo de mentoria inválido (tem de ser > 0).",
                    "Invalid mentoring group ID (must be > 0).",
                )
                .to_string(),
            ));
        }
        let tp = FmbIds::training_pairs(c);
        self.send(
            FmbIds::TR_EV_MENTORING_DELETE,
            "TeamTrainingReference",
            &tp,
            &json!(["SI.Core.DynamicNumber", group_id.to_string()]),
        )?;
        Ok(())
    }

    /// Delete all active mentoring groups in descending ID order.
    pub fn delete_all_mentoring_groups(
        &mut self,
        c: BridgeContext,
    ) -> Result<BridgeTrainingApplySummary, BridgeError> {
        self.validate_team_ctx(c)?;
        let mut existing = self.read_mentoring_group_ids(c)?;
        let mut summary = BridgeTrainingApplySummary {
            section: "mentoring".to_string(),
            ..Default::default()
        };
        if existing.is_empty() {
            summary.skipped = 1;
            summary.notes.push(
                self.l(
                    "Nenhum grupo de mentoria ativo encontrado.",
                    "No active mentoring groups found.",
                )
                .to_string(),
            );
            return Ok(summary);
        }
        existing.sort_unstable_by(|a, b| b.cmp(a));
        for gid in existing {
            self.delete_mentoring_group(c, gid)?;
            summary.applied += 1;
            self.transport.sleep_ms(150);
        }
        Ok(summary)
    }

    /// Replace all live FM27 mentoring groups with `groups` (keeping exact matches, deleting
    /// extra or member-conflicting groups first in descending order, updating non-conflicting
    /// slots in place, and creating extra targets at FM27's newly discovered group IDs).
    pub fn apply_mentoring_groups(
        &mut self,
        groups: &[MentoringGroupRec],
        squad: &[Player],
    ) -> Result<BridgeTrainingApplySummary, BridgeError> {
        let c = self.context()?;
        self.validate_team_ctx(c)?;
        let uid_map = self.persons_of(c)?;
        self.apply_mentoring_groups_with_map(c, groups, squad, &uid_map)
    }

    /// Replace all live FM27 mentoring groups using an already-fetched `unique_id -> person_id` map.
    /// Keeps exact-matching live groups untouched, deletes extra or member-conflicting existing
    /// groups first (freeing their players in FM27), updates non-conflicting slots in place, and
    /// creates additional groups by discovering FM27's real monotonic group IDs. Refuses to wipe
    /// existing groups when every requested group fails to resolve 3 players.
    pub fn apply_mentoring_groups_with_map(
        &mut self,
        c: BridgeContext,
        groups: &[MentoringGroupRec],
        squad: &[Player],
        uid_map: &HashMap<String, i64>,
    ) -> Result<BridgeTrainingApplySummary, BridgeError> {
        self.validate_team_ctx(c)?;
        let mut summary = BridgeTrainingApplySummary {
            section: "mentoring".to_string(),
            ..Default::default()
        };

        let mut targets = Vec::new();
        for group in groups {
            let pids = mentoring_group_pids(group, squad, uid_map);
            if pids.len() < 3 {
                summary.skipped += 1;
                summary.notes.push(format!(
                    "{}: < 3 resolved players ({})",
                    group.name,
                    pids.len()
                ));
                continue;
            }
            targets.push((group.name.as_str(), pids));
        }

        if targets.is_empty() && summary.skipped > 0 {
            return Ok(summary);
        }

        let existing = self.read_mentoring_group_ids(c)?;
        let live_details = if existing.is_empty() {
            None
        } else {
            self.read_mentoring_groups(c, &existing).ok().flatten()
        };

        // Fast path: nothing changed when live groups already match targets (in any order).
        if existing.len() == targets.len() {
            if let Some(ref live) = live_details {
                let mut live_sorted = live.clone();
                let mut want_sorted: Vec<(String, Vec<i64>)> = targets
                    .iter()
                    .map(|(name, pids)| {
                        let mut p = pids.clone();
                        p.sort_unstable();
                        ((*name).to_string(), p)
                    })
                    .collect();
                live_sorted.sort_unstable();
                want_sorted.sort_unstable();
                if live_sorted == want_sorted {
                    summary.applied = targets.len();
                    return Ok(summary);
                }
            } else if existing.is_empty() {
                return Ok(summary);
            }
        }

        let mut known: HashSet<i64> = existing.iter().copied().collect();

        if let Some(live) = live_details {
            // 1. Keep every existing group that already matches a target exactly (name + members).
            let mut matched_existing = vec![false; existing.len()];
            let mut matched_target = vec![false; targets.len()];
            for (ti, (tname, tpids)) in targets.iter().enumerate() {
                let mut want = tpids.clone();
                want.sort_unstable();
                if let Some(ei) = (0..existing.len()).find(|&ei| {
                    !matched_existing[ei] && live[ei].0 == *tname && live[ei].1 == want
                }) {
                    matched_existing[ei] = true;
                    matched_target[ti] = true;
                    summary.applied += 1;
                }
            }

            let rem_e: Vec<usize> = (0..existing.len()).filter(|&i| !matched_existing[i]).collect();
            let rem_t: Vec<usize> = (0..targets.len()).filter(|&i| !matched_target[i]).collect();

            // 2. Pair remaining existing slots to remaining targets by maximum member overlap so
            //    minor edits stay in place.
            let mut pairs: Vec<(usize, usize)> = Vec::new();
            let mut used_e = HashSet::new();
            let mut used_t = HashSet::new();
            let mut candidates: Vec<(usize, usize, usize)> = Vec::new();
            for &ei in &rem_e {
                for &ti in &rem_t {
                    let overlap = live[ei]
                        .1
                        .iter()
                        .filter(|pid| targets[ti].1.contains(pid))
                        .count();
                    candidates.push((overlap, ei, ti));
                }
            }
            candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));
            for (_, ei, ti) in candidates {
                if used_e.insert(ei) && used_t.insert(ti) {
                    pairs.push((ei, ti));
                }
            }

            // 3. Any existing group that is unpaired (extra) OR holds a player needed by a
            //    *different* remaining target must be deleted first so FM27 frees those players.
            let mut to_delete: Vec<i64> = rem_e
                .iter()
                .filter(|ei| !used_e.contains(ei))
                .map(|&ei| existing[ei])
                .collect();
            let mut to_update: Vec<(i64, usize)> = Vec::new();
            let mut to_create: Vec<usize> = rem_t
                .iter()
                .copied()
                .filter(|ti| !used_t.contains(ti))
                .collect();

            for (ei, ti) in pairs {
                let conflicts_other_target = rem_t.iter().any(|&other_ti| {
                    other_ti != ti
                        && live[ei]
                            .1
                            .iter()
                            .any(|pid| targets[other_ti].1.contains(pid))
                });
                if conflicts_other_target {
                    to_delete.push(existing[ei]);
                    to_create.push(ti);
                } else {
                    to_update.push((existing[ei], ti));
                }
            }

            to_delete.sort_unstable_by(|a, b| b.cmp(a));
            for gid in to_delete {
                self.delete_mentoring_group(c, gid)?;
                known.remove(&gid);
                self.transport.sleep_ms(150);
            }

            for (gid, ti) in to_update {
                let (name, pids) = &targets[ti];
                self.update_mentoring_group(c, gid, name, pids)?;
                summary.applied += 1;
            }

            to_create.sort_unstable();
            for ti in to_create {
                let (name, pids) = &targets[ti];
                self.create_mentoring_group_auto(c, &mut known, name, pids)?;
                summary.applied += 1;
            }
        } else {
            // Live group contents unreadable: delete extras first in descending order, update
            // shared slots in place, then create any extra targets with real ID discovery.
            if existing.len() > targets.len() {
                let mut extras: Vec<i64> = existing[targets.len()..].to_vec();
                extras.sort_unstable_by(|a, b| b.cmp(a));
                for gid in extras {
                    self.delete_mentoring_group(c, gid)?;
                    known.remove(&gid);
                    self.transport.sleep_ms(150);
                }
            }

            let shared = existing.len().min(targets.len());
            for i in 0..shared {
                let gid = existing[i];
                let (name, pids) = &targets[i];
                self.update_mentoring_group(c, gid, name, pids)?;
                summary.applied += 1;
            }

            if targets.len() > existing.len() {
                for (name, pids) in &targets[existing.len()..] {
                    self.create_mentoring_group_auto(c, &mut known, name, pids)?;
                    summary.applied += 1;
                }
            }
        }

        Ok(summary)
    }

    pub(super) fn send_single_slot_edit(
        &mut self,
        cal_pairs: &str,
        null_ref: &Value,
        date: &str,
        slot_idx: i32,
        current_session_id: i32,
        new_session_id: i32,
    ) -> Result<(), BridgeError> {
        let sel_rec = calendar_slot_record(date, slot_idx, current_session_id);
        if let Err(e) = self.send(
            FmbIds::CAL_EV_SELECT_SESSION,
            "CalendarReference",
            cal_pairs,
            &sel_rec,
        ) {
            let _ = self.send(
                FmbIds::CAL_EV_CANCEL_WEEK,
                "CalendarReference",
                cal_pairs,
                null_ref,
            );
            return Err(e);
        }
        self.transport.sleep_ms(25);

        let confirm_rec = dyn_ref(vec![dyn_num(FmbIds::CAL_KEY_SESSION_ID, new_session_id)]);
        if let Err(e) = self.send(
            FmbIds::CAL_EV_CONFIRM_SESSION,
            "CalendarReference",
            cal_pairs,
            &confirm_rec,
        ) {
            let _ = self.send(
                FmbIds::CAL_EV_CANCEL_WEEK,
                "CalendarReference",
                cal_pairs,
                null_ref,
            );
            return Err(e);
        }
        self.transport.sleep_ms(25);
        Ok(())
    }

    pub(super) fn find_calendar_slot<'a>(
        days: &'a [BridgeCalendarDay],
        date: &str,
        slot_idx: i32,
    ) -> Option<&'a BridgeCalendarSlot> {
        days.iter()
            .find(|d| d.date == date)
            .and_then(|d| d.slots.iter().find(|s| s.slot_idx == slot_idx))
    }

    pub(super) const CALENDAR_POLL_MS: [u64; 3] = [60, 100, 150];

    pub(super) fn is_unconfirmed(readback: &[BridgeCalendarDay], edit: &CalendarSlotEdit) -> bool {
        Self::find_calendar_slot(readback, &edit.date, edit.slot_idx)
            .is_some_and(|slot| slot.session_id != edit.new_session_id)
    }

    /// Poll the calendar after a commit until no edited slot in `batch` still shows its old session.
    /// Returns the readback that settled the batch. Returns `None` when a read fails: polling stops
    /// there (no retry) and the caller treats the batch as applied.
    pub(super) fn poll_calendar_readback(
        &mut self,
        c: BridgeContext,
        batch: &[&CalendarSlotEdit],
    ) -> Result<Option<Vec<BridgeCalendarDay>>, BridgeError> {
        let mut last = None;
        self.poll_until(&Self::CALENDAR_POLL_MS, |s| {
            let readback = match s.read_training_calendar(c) {
                Ok(readback) => readback,
                Err(_) => {
                    last = None;
                    return Ok(Some(()));
                }
            };
            let settled = !batch.iter().any(|e| Self::is_unconfirmed(&readback, e));
            last = Some(readback);
            Ok(settled.then_some(()))
        })?;
        Ok(last)
    }

    /// Apply weekly calendar slot edits, grouped by calendar week (`Begin` -> `Select` + `Confirm` -> `Commit`),
    /// with best-effort read-back verification and one single-slot retry per unconfirmed slot.
    pub fn apply_calendar_edits(
        &mut self,
        edits: &[CalendarSlotEdit],
        mut say: impl FnMut(&str),
    ) -> Result<BridgeTrainingApplySummary, BridgeError> {
        let c = self.context()?;
        self.validate_team_ctx(c)?;
        let mut summary = BridgeTrainingApplySummary {
            section: "calendar".to_string(),
            ..Default::default()
        };
        if edits.is_empty() {
            return Ok(summary);
        }

        let cal_pairs = FmbIds::calendar_training_pairs(c);
        let null_ref = json!(["SI.Bindable.NullReference", "SI.Bindable.NullReference"]);

        let mut week_batches: Vec<(Option<i64>, Vec<&CalendarSlotEdit>)> = Vec::new();
        for edit in edits {
            let wk = week_key_from_date(&edit.date);
            if let Some((_, batch)) = week_batches.iter_mut().find(|(k, _)| *k == wk) {
                batch.push(edit);
            } else {
                week_batches.push((wk, vec![edit]));
            }
        }

        let total = edits.len();
        let mut done = 0usize;
        for (_, batch) in week_batches {
            let Some(first) = batch.first() else {
                continue;
            };
            let begin_rec =
                calendar_slot_record(&first.date, first.slot_idx, first.current_session_id);
            self.send(
                FmbIds::CAL_EV_BEGIN_WEEK_EDIT,
                "CalendarReference",
                &cal_pairs,
                &begin_rec,
            )?;
            self.transport.sleep_ms(50);

            for edit in &batch {
                done += 1;
                say(&format!(
                    "{}/{} · {} #{}",
                    done, total, edit.date, edit.slot_idx
                ));
                self.send_single_slot_edit(
                    &cal_pairs,
                    &null_ref,
                    &edit.date,
                    edit.slot_idx,
                    edit.current_session_id,
                    edit.new_session_id,
                )?;
            }

            self.send(
                FmbIds::CAL_EV_COMMIT_WEEK,
                "CalendarReference",
                &cal_pairs,
                &null_ref,
            )?;
            let Some(readback) = self.poll_calendar_readback(c, &batch)? else {
                summary.applied += batch.len();
                continue;
            };

            let mut unconfirmed: Vec<(&CalendarSlotEdit, i32)> = Vec::new();
            for edit in &batch {
                match Self::find_calendar_slot(&readback, &edit.date, edit.slot_idx) {
                    Some(slot) if slot.session_id != edit.new_session_id => {
                        unconfirmed.push((edit, slot.session_id));
                    }
                    _ => summary.applied += 1,
                }
            }

            if !unconfirmed.is_empty() {
                let (first_retry, first_obs) = unconfirmed[0];
                let retry_begin =
                    calendar_slot_record(&first_retry.date, first_retry.slot_idx, first_obs);
                self.send(
                    FmbIds::CAL_EV_BEGIN_WEEK_EDIT,
                    "CalendarReference",
                    &cal_pairs,
                    &retry_begin,
                )?;
                self.transport.sleep_ms(50);
                for &(edit, observed) in &unconfirmed {
                    self.send_single_slot_edit(
                        &cal_pairs,
                        &null_ref,
                        &edit.date,
                        edit.slot_idx,
                        observed,
                        edit.new_session_id,
                    )?;
                }
                self.send(
                    FmbIds::CAL_EV_COMMIT_WEEK,
                    "CalendarReference",
                    &cal_pairs,
                    &null_ref,
                )?;
                self.transport.sleep_ms(120);

                if let Ok(recheck) = self.read_training_calendar(c) {
                    for (edit, _) in unconfirmed {
                        match Self::find_calendar_slot(&recheck, &edit.date, edit.slot_idx) {
                            Some(slot) if slot.session_id != edit.new_session_id => {
                                summary.failed += 1;
                                summary.notes.push(format!(
                                    "{} #{}: expected {}, observed {}",
                                    edit.date, edit.slot_idx, edit.new_session_id, slot.session_id
                                ));
                            }
                            _ => summary.applied += 1,
                        }
                    }
                } else {
                    summary.applied += unconfirmed.len();
                }
            }
        }

        Ok(summary)
    }

    pub(super) fn parse_fm_schedule_descriptor(
        desc: Option<&Value>,
        name: String,
        category: String,
        require_is_custom_flag: bool,
    ) -> Option<BridgeFmSchedule> {
        let uid = Self::num_i64(Self::field(desc, FmbIds::SCHED_KEY_UID))?;
        let is_custom_opt = Self::bool_val(Self::field(desc, FmbIds::SCHED_KEY_IS_CUSTOM));
        if require_is_custom_flag && is_custom_opt.is_none() {
            return None;
        }
        let is_custom = is_custom_opt.unwrap_or(false);
        let builtin_cat_id =
            Self::num_i64(Self::field(desc, FmbIds::SCHED_KEY_BUILTIN_CAT)).unwrap_or(0);
        let match_variant =
            Self::num_i64(Self::field(desc, FmbIds::SCHED_KEY_MATCH_COUNT)).unwrap_or(0);
        let sub_variant =
            Self::num_i64(Self::field(desc, FmbIds::SCHED_KEY_SUB_VARIANT)).unwrap_or(0);
        let description = Self::field(desc, FmbIds::SCHED_KEY_DESC)
            .filter(|v| !v.is_null())
            .map(|v| Self::text(Some(v)))
            .filter(|s| !s.is_empty());
        let resolved_name = if name.is_empty() {
            Self::text(Self::field(desc, FmbIds::SCHED_KEY_NAME))
        } else {
            name
        };

        Some(BridgeFmSchedule {
            uid,
            name: resolved_name,
            category,
            is_custom,
            builtin_cat_id,
            match_variant,
            sub_variant,
            description,
        })
    }

    /// Read all FM27 training schedules (Custom schedules first, then Built-in schedules)
    /// from `CustomTrainingScheduleReference|2004448103`.
    pub fn read_fm_schedules(
        &mut self,
        c: BridgeContext,
    ) -> Result<Vec<BridgeFmSchedule>, BridgeError> {
        let pairs = FmbIds::custom_schedule_pairs(c);
        let res = self.read(&[(
            "CustomTrainingScheduleReference",
            &pairs,
            FmbIds::SCHED_PROP_ALL_LIST,
        )])?;
        let raw = res.first().and_then(|v| v.as_ref());

        let mut custom = Vec::new();
        let mut builtin = Vec::new();

        for cat in Self::items(raw) {
            let header = Self::field(Some(cat), FmbIds::SCHED_KEY_HEADER);
            let category_name = Self::text(Self::field(header, FmbIds::KEY_PAYLOAD));
            if category_name == "Delete Schedule" || category_name == "New Schedule" {
                continue;
            }
            let Some(cat_num) = Self::num_i64(Self::field(header, FmbIds::KEY_NUMBER)) else {
                continue;
            };
            let Some(children) = Self::field(Some(cat), FmbIds::SCHED_KEY_CHILDREN) else {
                continue;
            };

            if cat_num == 7 {
                for leaf in Self::items(Some(children)) {
                    if Self::field(Some(leaf), FmbIds::SCHED_KEY_HEADER).is_some() {
                        continue;
                    }
                    let name = Self::text(Self::field(Some(leaf), FmbIds::KEY_PAYLOAD));
                    let desc = Self::field(Some(leaf), FmbIds::KEY_NUMBER);
                    if let Some(sched) = Self::parse_fm_schedule_descriptor(
                        desc,
                        name,
                        category_name.clone(),
                        true,
                    ) {
                        custom.push(sched);
                    }
                }
            } else {
                for group in Self::items(Some(children)) {
                    let grp_header = Self::field(Some(group), FmbIds::SCHED_KEY_HEADER);
                    let group_name = Self::text(Self::field(grp_header, FmbIds::KEY_PAYLOAD));
                    let variants = Self::field(Some(group), FmbIds::SCHED_KEY_CHILDREN);
                    for leaf in Self::items(variants) {
                        let variant_label =
                            Self::text(Self::field(Some(leaf), FmbIds::KEY_PAYLOAD));
                        let desc = Self::field(Some(leaf), FmbIds::KEY_NUMBER);
                        let name = match (group_name.is_empty(), variant_label.is_empty()) {
                            (false, false) => format!("{group_name} ({variant_label})"),
                            (false, true) => group_name.clone(),
                            (true, false) => variant_label,
                            (true, true) => String::new(),
                        };
                        if let Some(sched) = Self::parse_fm_schedule_descriptor(
                            desc,
                            name,
                            category_name.clone(),
                            false,
                        ) {
                            builtin.push(sched);
                        }
                    }
                }
            }
        }

        custom.extend(builtin);
        Ok(custom)
    }

    pub(super) fn ref_pairs_string(val: &Value) -> Option<String> {
        let pairs = val.get("pairs")?.as_array()?;
        let parts: Vec<String> = pairs
            .iter()
            .filter_map(|p| {
                let arr = p.as_array()?;
                if arr.len() < 2 {
                    return None;
                }
                let k = Self::num_i64(arr.first())?;
                let v = Self::num_i64(arr.get(1))?;
                Some(format!("{k}={v}"))
            })
            .collect();
        (!parts.is_empty()).then(|| parts.join(";"))
    }

    pub(super) fn is_friendly_comp_name(name: &str) -> bool {
        let lower = name.to_lowercase();
        lower.contains("friendly") || lower.contains("amig") || lower.contains("amistoso")
    }

    /// Scan FM27 season months, current calendar date, and upcoming/season fixtures.
    pub fn read_season_fixtures(
        &mut self,
        c: BridgeContext,
    ) -> Result<BridgeSeasonScan, BridgeError> {
        self.validate_team_ctx(c)?;
        let gen_pairs = FmbIds::calendar_general_pairs(c);
        let train_pairs = FmbIds::calendar_training_pairs(c);

        let mut season_months = Vec::new();
        let mut first_editable_date: Option<String> = None;
        let mut first_week_start: Option<String> = None;
        let mut first_any_date: Option<String> = None;

        match self.read(&[
            ("CalendarReference", &gen_pairs, FmbIds::CAL_PROP_MONTHS),
            (
                "CalendarReference",
                &train_pairs,
                FmbIds::CAL_PROP_WEEKS_OVERVIEW,
            ),
        ]) {
            Ok(cal_res) => {
                if let Some(months_val) = cal_res.first().and_then(|v| v.as_ref()) {
                    for m in Self::items(Some(months_val)) {
                        let label = Self::text(Self::field(Some(m), FmbIds::KEY_PAYLOAD));
                        if !label.is_empty() {
                            season_months.push(label);
                        }
                    }
                }
                if let Some(weeks_val) = cal_res.get(1).and_then(|v| v.as_ref()) {
                    for w in Self::items(Some(weeks_val)) {
                        if first_week_start.is_none() {
                            let ws =
                                Self::text(Self::field(Some(w), FmbIds::CAL_WEEK_KEY_START_DATE));
                            if !ws.is_empty() {
                                first_week_start = Some(ws);
                            }
                        }
                        for &day_key in &FmbIds::CAL_WEEK_DAY_KEYS {
                            let Some(day_val) = Self::field(Some(w), day_key) else {
                                continue;
                            };
                            let Some(day) = Self::parse_calendar_day(day_val) else {
                                continue;
                            };
                            if !day.date.is_empty() {
                                if first_any_date.is_none() {
                                    first_any_date = Some(day.date.clone());
                                }
                                if first_editable_date.is_none()
                                    && day.slots.iter().any(|s| s.can_edit)
                                {
                                    first_editable_date = Some(day.date);
                                }
                            }
                        }
                    }
                }
            }
            Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
            Err(_) => {}
        }

        let current_date = first_editable_date
            .or(first_week_start)
            .or(first_any_date)
            .unwrap_or_default();

        let team_pairs = FmbIds::team_pairs(c.team);
        let mut raw_fixtures = Vec::new();
        match self.read_at(
            &[("TeamReference", &team_pairs, FmbIds::TEAM_FIXTURE_LIST)],
            Some("auto"),
        ) {
            Ok(res) => {
                if let Some(fx_list) = res.first().and_then(|v| v.as_ref()) {
                    for fx in Self::items(Some(fx_list)) {
                        let Some(pairs) = Self::ref_pairs_string(fx) else {
                            continue;
                        };
                        let home_team_id = Self::pair(Some(fx), FmbIds::FIXTURE_US);
                        let away_team_id = Self::pair(Some(fx), FmbIds::FIXTURE_OPP);
                        raw_fixtures.push((pairs, home_team_id, away_team_id));
                    }
                }
            }
            Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
            Err(_) => {}
        }

        let mut fixtures = Vec::new();
        if !raw_fixtures.is_empty() {
            let mut parsed_meta: Vec<(String, i64, i64, i64)> = Vec::new();
            let mut comp_ids: BTreeSet<i64> = BTreeSet::new();
            for chunk in raw_fixtures.chunks(40) {
                let mut reqs: Vec<(&str, &str, i64)> = Vec::with_capacity(chunk.len() * 2);
                for (pairs, _, _) in chunk {
                    reqs.push(("FixtureReference", pairs.as_str(), FmbIds::FIXTURE_PROP_DATE));
                    reqs.push(("FixtureReference", pairs.as_str(), FmbIds::FIXTURE_PROP_COMP));
                }
                let vals = self.read(&reqs)?;
                for (idx, &(_, home_team_id, away_team_id)) in chunk.iter().enumerate() {
                    let date_val = vals.get(idx * 2).and_then(|v| v.as_ref());
                    let comp_val = vals.get(idx * 2 + 1).and_then(|v| v.as_ref());
                    let date = Self::text(date_val);
                    if date.is_empty() {
                        continue;
                    }
                    let comp_id = Self::pair_opt(comp_val, FmbIds::KEY_PERSON_ID)
                        .or_else(|| Self::num_i64(comp_val))
                        .unwrap_or(0);
                    if comp_id > 0 {
                        comp_ids.insert(comp_id);
                    }
                    parsed_meta.push((date, comp_id, home_team_id, away_team_id));
                }
            }

            let mut comp_names: HashMap<i64, String> = HashMap::new();
            if !comp_ids.is_empty() {
                let unique_comps: Vec<i64> = comp_ids.into_iter().collect();
                let comp_pair_strs: Vec<String> =
                    unique_comps.iter().map(|&id| FmbIds::comp_pairs(id)).collect();
                let comp_reqs: Vec<(&str, &str, i64)> = comp_pair_strs
                    .iter()
                    .map(|ps| ("CompReference", ps.as_str(), FmbIds::PROP_NAME))
                    .collect();
                let comp_vals = self.read(&comp_reqs)?;
                for (&comp_id, val) in unique_comps.iter().zip(comp_vals.iter()) {
                    let name = Self::text(val.as_ref());
                    if !name.is_empty() {
                        comp_names.insert(comp_id, name);
                    }
                }
            }

            for (date, comp_id, home_team_id, away_team_id) in parsed_meta {
                let comp_name = comp_names.get(&comp_id).cloned().unwrap_or_default();
                let is_friendly = Self::is_friendly_comp_name(&comp_name);
                fixtures.push(BridgeSeasonFixture {
                    date,
                    comp_id,
                    comp_name,
                    is_friendly,
                    home_team_id,
                    away_team_id,
                });
            }
        } else {
            match self.read(&[("CalendarReference", &gen_pairs, FmbIds::CAL_PROP_DAYS)]) {
                Ok(res) => {
                    if let Some(raw_days) = res.first().and_then(|v| v.as_ref()) {
                        for d in Self::items(Some(raw_days)) {
                            let date = Self::text(Self::field(Some(d), FmbIds::CAL_KEY_DATE));
                            if date.is_empty() {
                                continue;
                            }
                            for s in Self::items(Self::field(Some(d), FmbIds::CAL_KEY_SLOTS)) {
                                let slot_kind = Self::num_i32(
                                    Self::field(Some(s), FmbIds::CAL_KEY_SLOT_KIND),
                                    -1,
                                );
                                let Some(opp_val) = Self::field(Some(s), FmbIds::CAL_KEY_SLOT_OPPONENT)
                                    .filter(|v| !v.is_null())
                                else {
                                    continue;
                                };
                                if slot_kind != FmbIds::CAL_GENERAL_KIND_FIRST_TEAM_MATCH {
                                    continue;
                                }
                                let away_team_id = Self::pair_opt(Some(opp_val), FmbIds::KEY_PERSON_ID)
                                    .or_else(|| Self::num_i64(Some(opp_val)))
                                    .unwrap_or(0);
                                let comp_name =
                                    Self::text(Self::field(Some(s), FmbIds::CAL_KEY_SESSION_NAME));
                                let is_friendly = Self::is_friendly_comp_name(&comp_name);
                                fixtures.push(BridgeSeasonFixture {
                                    date: date.clone(),
                                    comp_id: 0,
                                    comp_name,
                                    is_friendly,
                                    home_team_id: c.team,
                                    away_team_id,
                                });
                            }
                        }
                    }
                }
                Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
                Err(_) => {}
            }
        }

        let mut seen_fixtures: HashSet<(String, i64, i64)> = HashSet::new();
        fixtures.retain(|f| seen_fixtures.insert((f.date.clone(), f.home_team_id, f.away_team_id)));
        fixtures.sort_by(|a, b| {
            a.date
                .cmp(&b.date)
                .then(a.home_team_id.cmp(&b.home_team_id))
                .then(a.away_team_id.cmp(&b.away_team_id))
        });

        let span_days = match (
            fixtures
                .first()
                .and_then(|f| crate::planning::training::parse_ymd(&f.date)),
            fixtures
                .last()
                .and_then(|f| crate::planning::training::parse_ymd(&f.date)),
        ) {
            (Some((y1, m1, d1)), Some((y2, m2, d2))) => {
                crate::planning::training::ymd_to_days(y2, m2, d2)
                    - crate::planning::training::ymd_to_days(y1, m1, d1)
            }
            _ => 0,
        };
        let is_complete = fixtures.len() > 10 || span_days >= 90;

        Ok(BridgeSeasonScan {
            current_date,
            season_months,
            fixtures,
            is_complete,
        })
    }

    /// Read FM27 training weeks for any Mondays (`YYYY-MM-DD`) through the bindings tree (`TREE`,
    /// plugin >= 0.4.4), with no FM screen open. `None` marks a week FM did not resolve.
    pub fn read_training_weeks(
        &mut self,
        mondays: &[String],
        team: TrainingTeam,
    ) -> Result<Vec<Option<LiveTrainingWeek>>, BridgeError> {
        let team_path = match team {
            TrainingTeam::First => FmbIds::TREE_MAIN_TEAM,
            TrainingTeam::Youth => FmbIds::TREE_YOUTH_TEAM,
        };
        let mut out = Vec::with_capacity(mondays.len());
        for chunk in mondays.chunks(FmbIds::TREE_WEEKS_PER_CALL) {
            let nodes: Vec<Value> = chunk
                .iter()
                .map(|monday| {
                    json!({
                        "set": [
                            ["Human", FmbIds::TREE_MANAGER],
                            ["team", team_path],
                            ["Date", ["FM.GamePlugin.GameDate", monday]],
                            ["calendar", FmbIds::TREE_CALENDAR],
                        ],
                        "bind": FmbIds::TREE_WEEK_BINDS,
                        "read": FmbIds::TREE_WEEK_READS,
                    })
                })
                .collect();
            let spec = json!({ "wait": FmbIds::TREE_WAIT_MS, "nodes": nodes });
            let reply = match self.ok(&format!("TREE {spec}"), Self::READ_TIMEOUT_MS) {
                Err(BridgeError::Protocol(msg)) if msg.contains("unknown command") => {
                    return Err(BridgeError::State(
                        self.l(
                            "Este passo precisa do plugin 0.4.4+: reinstale o plugin em Definições › Integrações e reinicie o FM27.",
                            "This step needs plugin 0.4.4+: reinstall the plugin from Settings › Integrations and restart FM27.",
                        )
                        .to_string(),
                    ));
                }
                other => other?,
            };
            let parts: Vec<&str> = reply.split('\x1e').collect();
            for (i, monday) in chunk.iter().enumerate() {
                let node = parts
                    .get(i)
                    .and_then(|p| serde_json::from_str::<Value>(p).ok());
                out.push(node.and_then(|v| Self::parse_tree_week(monday, &v)));
            }
        }
        Ok(out)
    }

    /// Parse one `TREE` node reply (values in `FmbIds::TREE_WEEK_READS` order) for `monday`.
    /// A null week accessor means past the plannable horizon; `None` when FM resolved another week.
    pub(super) fn parse_tree_week(monday: &str, node: &Value) -> Option<LiveTrainingWeek> {
        let v = |i: usize| node.get(i).filter(|x| !x.is_null());
        let mut week = BridgeTrainingWeek {
            monday: monday.to_string(),
            ..Default::default()
        };
        if v(0).is_none() {
            return Some(LiveTrainingWeek {
                week,
                control: None,
                calendar_pairs: None,
            });
        }
        if Self::text(v(1)) != monday {
            return None;
        }
        let control = v(5).filter(|c| c.get("entries").is_some()).cloned();
        week.in_horizon = true;
        week.editable = Self::bool_val(v(2)) == Some(true);
        week.schedule_id = Self::num_i64(v(3)).filter(|&id| id != 0);
        week.schedule_name = Self::text(v(4));
        week.human_controlled = control
            .as_ref()
            .and_then(|c| Self::bool_val(Self::field(Some(c), FmbIds::CAL_SCHED_KEY_MANAGER_CTRL)));
        let calendar_pairs = v(6)
            .and_then(|cal| cal.get("pairs"))
            .and_then(Value::as_array)
            .map(|pairs| {
                pairs
                    .iter()
                    .filter_map(|p| Some(format!("{}={}", p.get(0)?, p.get(1)?)))
                    .collect::<Vec<_>>()
                    .join(";")
            })
            .filter(|s| !s.is_empty());
        Some(LiveTrainingWeek {
            week,
            control,
            calendar_pairs,
        })
    }

    /// Apply native FM27 schedules to whole weeks, the way FM27AutoTraining does: skip weeks past the
    /// horizon, locked weeks and weeks already on the schedule, send with FM's live training-control record,
    /// read every week back, and resend the unconfirmed ones once.
    pub fn apply_native_weeks(
        &mut self,
        c: BridgeContext,
        team: TrainingTeam,
        items: &[(String, BridgeFmSchedule)],
        summary: &mut BridgeSeasonApplySummary,
        say: &mut impl FnMut(&str),
    ) -> Result<(), BridgeError> {
        self.validate_team_ctx(c)?;
        say(self.l("A ler semanas no FM27…", "Reading FM27 weeks…"));
        let mondays: Vec<String> = items.iter().map(|(m, _)| m.clone()).collect();
        let live = self.read_training_weeks(&mondays, team)?;
        let mut pending = self.weeks_to_apply(items, live, team, summary);
        for last_pass in [false, true] {
            if pending.is_empty() {
                break;
            }
            pending = self.send_and_verify(c, team, pending, last_pass, summary, say)?;
        }
        Ok(())
    }

    /// Count the weeks that need nothing (past the horizon, locked, already set, delegated) and
    /// return the rest with their live state. Youth weeks delegated to staff are still sent, with
    /// the manager-control record (FM applies the schedule and keeps the staff in charge).
    pub(super) fn weeks_to_apply<'a>(
        &self,
        items: &'a [(String, BridgeFmSchedule)],
        live: Vec<Option<LiveTrainingWeek>>,
        team: TrainingTeam,
        summary: &mut BridgeSeasonApplySummary,
    ) -> Vec<PendingWeek<'a>> {
        let mut pending = Vec::new();
        for ((monday, sched), state) in items.iter().zip(live) {
            match state {
                None => {
                    summary.weeks_skipped += 1;
                    summary.errors.push(format!(
                        "{monday}: {}",
                        self.l("semana não lida no FM27", "FM27 did not resolve this week")
                    ));
                }
                Some(s) if !s.week.in_horizon => summary.weeks_skipped += 1,
                Some(s) if !s.week.editable => summary.weeks_locked += 1,
                Some(s) if s.week.has_schedule(sched) => summary.weeks_unchanged += 1,
                Some(mut s)
                    if team == TrainingTeam::Youth && s.week.human_controlled == Some(false) =>
                {
                    s.control = None;
                    pending.push((monday.as_str(), sched, s));
                }
                Some(s) if s.week.human_controlled == Some(false) => {
                    summary.weeks_skipped += 1;
                    summary.errors.push(format!(
                        "{monday}: {}",
                        self.l(
                            "treino delegado na equipa técnica",
                            "training is delegated to staff"
                        )
                    ));
                }
                Some(s) => pending.push((monday.as_str(), sched, s)),
            }
        }
        pending
    }

    /// Send every pending week, read them all back, and return the ones FM did not confirm
    /// (on the last pass those are reported as `expected "X", found "Y"` instead).
    pub(super) fn send_and_verify<'a>(
        &mut self,
        c: BridgeContext,
        team: TrainingTeam,
        pending: Vec<PendingWeek<'a>>,
        last_pass: bool,
        summary: &mut BridgeSeasonApplySummary,
        say: &mut impl FnMut(&str),
    ) -> Result<Vec<PendingWeek<'a>>, BridgeError> {
        let total = pending.len();
        let mut sent = Vec::with_capacity(total);
        for (i, (monday, sched, state)) in pending.into_iter().enumerate() {
            say(&format!("{}/{total} · {monday} -> {}", i + 1, sched.name));
            match self.send_week_schedule(c, team, monday, sched, &state) {
                Ok(()) => sent.push((monday, sched, state)),
                Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
                Err(e) => summary.errors.push(format!("{monday}: {e}")),
            }
        }

        say(self.l("A verificar semanas…", "Verifying weeks…"));
        self.transport.sleep_ms(250);
        let sent_mondays: Vec<String> = sent.iter().map(|(m, _, _)| m.to_string()).collect();
        let recheck = self.read_training_weeks(&sent_mondays, team)?;
        let mut unconfirmed = Vec::new();
        for ((monday, sched, state), after) in sent.into_iter().zip(recheck) {
            match after {
                Some(a) if a.week.has_schedule(sched) => summary.weeks_applied += 1,
                after if last_pass => {
                    let found = after.map(|a| a.week.schedule_name).unwrap_or_default();
                    summary
                        .errors
                        .push(self.unconfirmed_week_error(monday, sched, &found));
                }
                after => {
                    let mut retry = after
                        .filter(|a| a.calendar_pairs.is_some())
                        .unwrap_or(state);
                    if team == TrainingTeam::Youth {
                        retry.control = None;
                    }
                    unconfirmed.push((monday, sched, retry));
                }
            }
        }
        Ok(unconfirmed)
    }

    pub(super) fn unconfirmed_week_error(
        &self,
        monday: &str,
        sched: &BridgeFmSchedule,
        found: &str,
    ) -> String {
        let found = if found.is_empty() { "-" } else { found };
        format!(
            "{monday}: {} \"{}\", {} \"{found}\"",
            self.l("esperado", "expected"),
            sched.name,
            self.l("encontrado", "found"),
        )
    }

    /// Send `CAL_EV_CONFIRM_SCHEDULE` for one week to the calendar the tree resolved, with FM's own
    /// training-control record; if the plugin cannot rebuild that record, resend with the recorded default.
    pub(super) fn send_week_schedule(
        &mut self,
        c: BridgeContext,
        team: TrainingTeam,
        monday: &str,
        sched: &BridgeFmSchedule,
        state: &LiveTrainingWeek,
    ) -> Result<(), BridgeError> {
        // The context calendar is the first team's: never a fallback for another team.
        let pairs = match (&state.calendar_pairs, team) {
            (Some(pairs), _) => pairs.clone(),
            (None, TrainingTeam::First) => FmbIds::calendar_training_pairs(c),
            (None, TrainingTeam::Youth) => {
                return Err(BridgeError::State(
                    self.l(
                        "calendário da equipa de juniores não resolvido no FM27",
                        "FM27 did not resolve the youth team calendar",
                    )
                    .to_string(),
                ));
            }
        };
        let rec = calendar_week_schedule_record(monday, sched, state.control.as_ref());
        match self.send(
            FmbIds::CAL_EV_CONFIRM_SCHEDULE,
            "CalendarReference",
            &pairs,
            &rec,
        ) {
            Err(BridgeError::Protocol(_)) if state.control.is_some() => {
                let rec = calendar_week_schedule_record(monday, sched, None);
                self.send(
                    FmbIds::CAL_EV_CONFIRM_SCHEDULE,
                    "CalendarReference",
                    &pairs,
                    &rec,
                )?;
            }
            res => {
                res?;
            }
        }
        self.transport.sleep_ms(40);
        Ok(())
    }

    /// Apply a season-long weekly schedule plan: native FM schedules go week by week through
    /// `apply_native_weeks` (any week FM can plan), grid templates through per-slot edits on the
    /// readable FM calendar window only.
    pub fn apply_season_schedules(
        &mut self,
        team: TrainingTeam,
        weeks: &[SeasonWeekPlan],
        templates: &[TrainingScheduleTemplate],
        mut say: impl FnMut(&str),
    ) -> Result<BridgeSeasonApplySummary, BridgeError> {
        let c = self.context()?;
        self.validate_team_ctx(c)?;
        let mut summary = BridgeSeasonApplySummary {
            weeks_planned: weeks.len(),
            ..Default::default()
        };

        let mut native: Vec<(String, BridgeFmSchedule)> = Vec::new();
        let mut grids: Vec<(&SeasonWeekPlan, [[i32; 3]; 7])> = Vec::new();
        for wk in weeks {
            match templates.iter().find(|t| t.id == wk.template_id) {
                None => {
                    summary.weeks_skipped += 1;
                    summary.errors.push(format!(
                        "{}: template '{}' not found",
                        wk.week_start, wk.template_id
                    ));
                }
                Some(tpl) => match (&tpl.fm_schedule, tpl.grid) {
                    (Some(sched), _) => native.push((wk.week_start.clone(), sched.clone())),
                    (None, Some(grid)) => grids.push((wk, grid)),
                    (None, None) => summary.weeks_skipped += 1,
                },
            }
        }

        if !native.is_empty() {
            self.apply_native_weeks(c, team, &native, &mut summary, &mut say)?;
        }
        if team == TrainingTeam::Youth {
            summary.weeks_skipped += grids.len();
            summary.errors.extend(grids.iter().map(|(wk, _)| {
                format!(
                    "{}: {}",
                    wk.week_start,
                    self.l(
                        "grelhas 7×3 só se aplicam à equipa principal",
                        "7×3 grids only apply to the first team"
                    )
                )
            }));
        } else if !grids.is_empty() {
            self.apply_grid_weeks(c, &grids, &mut summary, &mut say)?;
        }
        Ok(summary)
    }

    /// Per-slot grid edits for weeks inside the calendar window FM currently exposes; weeks outside it
    /// are skipped. Each dropped edit is reported as `date #slot: expected X, observed Y`.
    pub(super) fn apply_grid_weeks(
        &mut self,
        c: BridgeContext,
        grids: &[(&SeasonWeekPlan, [[i32; 3]; 7])],
        summary: &mut BridgeSeasonApplySummary,
        say: &mut impl FnMut(&str),
    ) -> Result<(), BridgeError> {
        let live_calendar = self.read_training_calendar(c).ok();
        let total = grids.len();
        for (idx, (wk, grid)) in grids.iter().enumerate() {
            say(&format!(
                "{}/{total} · {} -> {}",
                idx + 1,
                wk.week_start,
                wk.template_name
            ));
            let week_days: Vec<BridgeCalendarDay> = live_calendar
                .iter()
                .flatten()
                .filter(|d| {
                    d.date.as_str() >= wk.week_start.as_str()
                        && d.date.as_str() <= wk.week_end.as_str()
                })
                .cloned()
                .collect();
            let has_editable = week_days
                .iter()
                .any(|d| !d.is_match_day && d.slots.iter().any(|s| s.can_edit));
            if !has_editable {
                summary.weeks_skipped += 1;
                continue;
            }
            let edits = crate::planning::training::build_calendar_grid_edits(&week_days, grid);
            if edits.is_empty() {
                summary.weeks_unchanged += 1;
                continue;
            }
            match self.apply_calendar_edits(&edits, |_| {}) {
                Ok(res) => {
                    summary.slot_edits_applied += res.applied;
                    if res.failed == 0 {
                        summary.weeks_applied += 1;
                    } else {
                        summary.errors.push(format!(
                            "{}: {} slot edit(s) failed ({})",
                            wk.week_start,
                            res.failed,
                            res.notes.join("; ")
                        ));
                    }
                }
                Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
                Err(e) => summary.errors.push(format!("{}: {e}", wk.week_start)),
            }
        }
        Ok(())
    }

    /// Read visible `.fmf` training schedule entries from FM27's open Load dialog (`READAT auto`).
    ///
    /// Skips directory entries (`542196834 = True`) and entries without a usable name.
    /// Returns `BridgeError::State` when no `.fmf` files are visible (e.g. Load popup is closed).
    pub fn read_fmf_schedule_files(&mut self) -> Result<Vec<(String, Value)>, BridgeError> {
        let res = self.read_at(
            &[(
                "ApplicationReference",
                FmbIds::APP_PAIRS,
                FmbIds::APP_PROP_FILE_LIST,
            )],
            Some("auto"),
        )?;
        let raw = res.first().and_then(|v| v.as_ref());

        let mut files = Vec::new();
        for entry in Self::items(raw) {
            if Self::bool_val(Self::field(Some(entry), FmbIds::FILE_ENTRY_KEY_IS_DIR))
                == Some(true)
            {
                continue;
            }
            let name = [
                FmbIds::FILE_ENTRY_KEY_NAME,
                FmbIds::FILE_ENTRY_KEY_DESC,
                FmbIds::FILE_ENTRY_KEY_LONG_NAME,
            ]
            .into_iter()
            .map(|key| Self::text(Self::field(Some(entry), key)))
            .find(|s| !s.is_empty())
            .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            files.push((name, entry.clone()));
        }

        if files.is_empty() {
            return Err(BridgeError::State(
                self.l(
                    "Nenhum ficheiro .fmf visível no diálogo de carga do FM27. Abra Treino › Horários › Personalizado › Carregar no FM27 e deixe a janela aberta.",
                    "No .fmf files visible in FM27's Load dialog. Open Training › Schedules › Custom › Load in FM27 and leave the popup open.",
                )
                .to_string(),
            ));
        }

        Ok(files)
    }

    /// Batch-import `.fmf` custom training schedules from FM27's open Load dialog, or fall back to
    /// synthesizing entries from `disk_files` (`(stem_name, folder_with_slash, data1_ms)`) when the
    /// Load dialog isn't open.
    ///
    /// Requires plugin `0.4.3+`, reads existing custom schedules first to skip duplicates
    /// case-insensitively, and optionally filters by case-insensitive substring (`filter_names`).
    /// When `disk_files` fallback is used, primes FM27's custom schedule loader and verifies on
    /// read-back after the first import that FM27's custom schedule count actually increased.
    pub fn batch_import_fmf_schedules_with_fallback(
        &mut self,
        disk_files: &[(String, String, i64)],
        filter_names: Option<&[String]>,
        mut say: impl FnMut(&str),
    ) -> Result<BridgeFmfImportSummary, BridgeError> {
        let st = self.status(true);
        if !st.ok {
            return Err(BridgeError::Transport(st.err.unwrap_or_else(|| {
                self.l(
                    "Não foi possível ligar ao Tactical Bible Bridge.",
                    "Could not connect to Tactical Bible Bridge.",
                )
                .to_string()
            })));
        }
        if !version_at_least(&st.version, 0, 4, 3) {
            return Err(BridgeError::State(
                self.l(
                    "Importar horários .fmf precisa do Tactical Bible Bridge 0.4.3 ou mais recente (atualize em Definições › Integrações e reinicie o FM27).",
                    "Importing .fmf schedules needs Tactical Bible Bridge 0.4.3 or newer (update via Settings › Integrations and restart FM27).",
                )
                .to_string(),
            ));
        }

        let c = self.context()?;
        self.validate_team_ctx(c)?;
        let existing_schedules = self.read_fm_schedules(c)?;
        let before_custom_count = existing_schedules.iter().filter(|s| s.is_custom).count();
        let existing_custom: HashSet<String> = existing_schedules
            .iter()
            .filter(|s| s.is_custom)
            .map(|s| s.name.trim().to_lowercase())
            .collect();

        let (files, used_disk_fallback) = match self.read_fmf_schedule_files() {
            Ok(live_entries) => (live_entries, false),
            Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
            Err(live_err) => {
                if !disk_files.is_empty() {
                    let entries = disk_files
                        .iter()
                        .map(|(name, folder, data1_ms)| {
                            (name.clone(), synthesize_fmf_file_entry(folder, name, *data1_ms))
                        })
                        .collect();
                    (entries, true)
                } else {
                    return Err(live_err);
                }
            }
        };

        let needles: Vec<String> = filter_names
            .unwrap_or(&[])
            .iter()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        let matched: Vec<(String, Value)> = if needles.is_empty() {
            files
        } else {
            files
                .into_iter()
                .filter(|(name, _)| {
                    let lower = name.to_lowercase();
                    needles.iter().any(|n| lower.contains(n))
                })
                .collect()
        };

        let mut summary = BridgeFmfImportSummary {
            found_files: matched.len(),
            ..Default::default()
        };
        let total = matched.len();
        let mut disk_verified = false;
        let custom_pairs = FmbIds::custom_schedule_pairs(c);
        let null_ref = json!(["SI.Bindable.NullReference", "SI.Bindable.NullReference"]);
        let open_load_rec = dyn_ref(vec![
            dyn_num(FmbIds::SCHED_KEY_TYPE, FmbIds::SCHED_LOAD_MENU_TYPE),
            dyn_num(FmbIds::KEY_NUMBER, FmbIds::SCHED_LOAD_MENU_ACTION),
        ]);

        for (idx, (name, entry)) in matched.into_iter().enumerate() {
            if existing_custom.contains(&name.trim().to_lowercase()) {
                summary.skipped_existing += 1;
                say(&format!(
                    "{}/{} · {} ({})",
                    idx + 1,
                    total,
                    name,
                    self.l("já existe", "already loaded")
                ));
                continue;
            }

            if used_disk_fallback && !disk_verified {
                self.send(
                    FmbIds::SCHED_EV_BEGIN_CUSTOM,
                    "CustomTrainingScheduleReference",
                    &custom_pairs,
                    &null_ref,
                )?;
                self.transport.sleep_ms(120);
                self.send(
                    FmbIds::CAL_EV_CONFIRM_SCHEDULE,
                    "CustomTrainingScheduleReference",
                    &custom_pairs,
                    &open_load_rec,
                )?;
                self.transport.sleep_ms(120);
            }

            say(&format!("{}/{} · {}", idx + 1, total, name));
            let payload = load_addon_schedule_record(c.team, &entry);
            match self.send(
                FmbIds::APP_EV_LOAD_ADDON,
                "ApplicationReference",
                FmbIds::APP_PAIRS,
                &payload,
            ) {
                Ok(_) => {
                    if used_disk_fallback && !disk_verified {
                        self.transport.sleep_ms(300);
                        let after_first = self
                            .read_fm_schedules(c)?
                            .iter()
                            .filter(|s| s.is_custom)
                            .count();
                        if after_first <= before_custom_count {
                            return Err(BridgeError::State(
                                match self.lang {
                                    Lang::Pt => format!(
                                        "Encontrados {total} ficheiros .fmf em schedules/, mas o carregador do FM27 não está ativo. Abra Treino › Horários › Personalizado › Carregar no FM27, deixe a janela aberta e volte a clicar em Importar .fmf."
                                    ),
                                    Lang::En => format!(
                                        "Found {total} .fmf file(s) in schedules/, but FM27's add-on loader isn't active yet. Open Training › Schedules › Custom › Load in FM27, leave the popup open, and click Import All .fmf again."
                                    ),
                                },
                            ));
                        }
                        disk_verified = true;
                    }
                    summary.imported += 1;
                    summary.imported_names.push(name);
                }
                Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
                Err(e) => {
                    summary.failed += 1;
                    summary.errors.push(format!("{name}: {e}"));
                }
            }
            self.transport.sleep_ms(150);
        }

        if summary.imported > 0 {
            self.transport.sleep_ms(350);
        }

        Ok(summary)
    }

    /// Batch-import visible `.fmf` custom training schedules from FM27's open Load dialog.
    ///
    /// Requires plugin `0.4.3+`, reads existing custom schedules first to skip duplicates
    /// case-insensitively, optionally filters by case-insensitive substring (`filter_names`),
    /// and dispatches `EventLoadAddOn` (`1330932841`) with `150 ms` spacing between imports.
    pub fn batch_import_fmf_schedules(
        &mut self,
        filter_names: Option<&[String]>,
        say: impl FnMut(&str),
    ) -> Result<BridgeFmfImportSummary, BridgeError> {
        self.batch_import_fmf_schedules_with_fallback(&[], filter_names, say)
    }
}
