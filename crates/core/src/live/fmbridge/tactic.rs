use super::live_tactic::same_instructions;
use super::*;
use crate::types::{
    BridgeContext, BridgeError, BridgeSlot, BridgeTacticSlotInfo, BridgeTacticState, BridgeTransport, BridgeXiResult, Player, SlotAssignment, Tactic,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Team instructions a full apply sends: all of them, on default when the tactic does not set them.
/// A tactic from the game sends only the ones it has, because the app does not know the rest.
pub(super) fn tis_to_send(t: &Tactic) -> impl Iterator<Item = (&'static TacticTiSpec, usize)> + '_ {
    FmbIds::TACTIC_TIS.iter().filter_map(|spec| {
        let unset = (!t.is_from_game()).then_some(spec.default_opt);
        Some((spec, t.ti.get(spec.key).copied().or(unset)?))
    })
}

impl<T: BridgeTransport> FmbClient<T> {
    // ---- Context & Active Tactic ----

    /// Discover `(manager, team)` IDs from `REFS` (`TeamTrainingReference`, `CalendarReference`,
    /// or `ScoutingInfoReference`), ignoring cached references from earlier FM sessions.
    pub fn context(&mut self) -> Result<BridgeContext, BridgeError> {
        let refs = self.ok("REFS", Self::DEFAULT_TIMEOUT_MS)?;
        let mut live_session: Option<i64> = None;
        let mut map: HashMap<String, HashMap<i64, i64>> = HashMap::new();
        for raw_part in refs.split(" | ") {
            let mut part = raw_part.trim();
            if let Some(rest) = part.strip_prefix("session=") {
                let (tok, tail) = match rest.find(' ') {
                    Some(sp) => (&rest[..sp], rest[sp + 1..].trim()),
                    None => (rest, ""),
                };
                if let Ok(s) = tok.trim().parse::<i64>() {
                    if s > 0 {
                        live_session = Some(s);
                    }
                }
                part = tail;
            }
            let Some(eq) = part.find('=') else {
                continue;
            };
            let ty = part[..eq].trim();
            let mut kv_map = HashMap::new();
            for kv in part[eq + 1..].split(';') {
                if let Some((k, v)) = kv.split_once('=') {
                    if let (Ok(ki), Ok(vi)) = (k.trim().parse::<i64>(), v.trim().parse::<i64>()) {
                        kv_map.insert(ki, vi);
                    }
                }
            }
            map.insert(ty.to_string(), kv_map);
        }
        let session_matches = |kv: &HashMap<i64, i64>| -> bool {
            match (live_session, kv.get(&FmbIds::PAIR_SESSION_KEY).copied()) {
                (Some(live), Some(ref_sess)) if ref_sess != 0 => ref_sess == live,
                _ => true,
            }
        };
        let candidates = [
            (
                FmbIds::REF_TEAM_TRAINING,
                FmbIds::REF_TEAM_TRAINING_MANAGER,
                FmbIds::REF_TEAM_TRAINING_TEAM,
            ),
            (
                FmbIds::REF_CALENDAR,
                FmbIds::REF_CALENDAR_MANAGER,
                FmbIds::REF_CALENDAR_TEAM,
            ),
            (
                FmbIds::REF_SCOUTING_INFO,
                FmbIds::REF_TEAM_TRAINING_MANAGER,
                FmbIds::PAIR_FOCUS_TEAM_KEY,
            ),
        ];
        for (ty, mgr_key, team_key) in candidates {
            if let Some(kv) = map.get(ty) {
                if !session_matches(kv) {
                    continue;
                }
                if let Some(&team) = kv.get(&team_key) {
                    if team != 0 {
                        let manager = kv.get(&mgr_key).copied().unwrap_or(0);
                        return Ok(BridgeContext { manager, team });
                    }
                }
            }
        }
        Err(BridgeError::State(
            self.l(
                "Jogo ainda não reconhecido: abra uma vez o ecrã Treino no FM.",
                "Game not recognised yet: open the Training screen in FM once.",
            )
            .to_string(),
        ))
    }

    /// Read active tactic in FM27 (name, 11 slots + persons, selection order index).
    pub fn read_tactic(&mut self, c: BridgeContext) -> Result<BridgeTacticState, BridgeError> {
        let pairs = FmbIds::tactic_pairs(c);
        let res = self.read(&[
            ("TeamTacticReference", &pairs, FmbIds::PROP_NAME),
            ("TeamTacticReference", &pairs, FmbIds::PROP_SLOTS),
            ("TeamTacticReference", &pairs, FmbIds::PROP_SELECTION),
        ])?;
        let name = res
            .first()
            .and_then(|v| v.as_ref())
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let mut slots = Vec::new();
        for r in Self::items(res.get(1).and_then(|v| v.as_ref())) {
            let index = Self::num_i32(Self::field(Some(r), FmbIds::KEY_SLOT), -1);
            if index < 0 {
                continue;
            }
            let pos_bits = Self::num_u64(Self::field(Some(r), FmbIds::KEY_POS)).unwrap_or(0);
            let person = Self::pair(Self::field(Some(r), FmbIds::KEY_PERSON), FmbIds::KEY_PERSON_ID);
            slots.push(BridgeSlot {
                index,
                pos: FmbIds::position(pos_bits).to_string(),
                person,
            });
        }
        let mut sel_index = HashMap::new();
        for r in Self::items(res.get(2).and_then(|v| v.as_ref())) {
            let person = Self::pair(Self::field(Some(r), FmbIds::KEY_PERSON), FmbIds::KEY_PERSON_ID);
            let s = Self::num_i32(Self::field(Some(r), FmbIds::KEY_SEL), -1);
            if person != 0 && s >= 0 {
                sel_index.insert(person, s);
            }
        }
        Ok(BridgeTacticState {
            name,
            slots,
            sel_index,
        })
    }

    pub(super) fn read_person_uid_map(
        &mut self,
        persons: Vec<i64>,
    ) -> Result<HashMap<String, i64>, BridgeError> {
        if persons.is_empty() {
            return Ok(HashMap::new());
        }
        let pair_strs: Vec<String> = persons.iter().map(|&p| FmbIds::person_pairs(p)).collect();
        let reqs: Vec<(&str, &str, i64)> = pair_strs
            .iter()
            .map(|ps| ("PersonReference", ps.as_str(), FmbIds::PERSON_UNIQUE_ID))
            .collect();
        let vals = self.read(&reqs)?;
        let mut map = HashMap::new();
        for (&p, val) in persons.iter().zip(vals.iter()) {
            let uid = Self::num_i64(val.as_ref()).unwrap_or(0);
            if uid > 0 {
                let u = uid.to_string();
                self.person_ids.insert(u.clone(), p);
                map.insert(u, p);
            }
        }
        Ok(map)
    }

    pub(super) fn collect_person_ids(val: Option<&Value>) -> Vec<i64> {
        let mut seen = HashSet::new();
        let mut persons = Vec::new();
        for x in Self::items(val) {
            let pid = Self::pair(Some(x), FmbIds::KEY_PERSON_ID);
            if pid > 0 && seen.insert(pid) {
                persons.push(pid);
            }
        }
        persons
    }

    /// Map `fmsave unique_id (string)` -> FM runtime `person_id`.
    pub fn persons_of(&mut self, c: BridgeContext) -> Result<HashMap<String, i64>, BridgeError> {
        let tp = FmbIds::training_pairs(c);
        let list = self.read(&[(
            "TeamTrainingReference",
            &tp,
            FmbIds::PROP_TRAINING_PLAYERS,
        )])?;
        let persons = Self::collect_person_ids(list.first().and_then(|v| v.as_ref()));
        self.read_person_uid_map(persons)
    }

    /// Map `fmsave unique_id (string)` -> FM runtime `person_id` for players eligible for
    /// mentoring in FM27 (`TR_PROP_MENTORING_PLAYERS` unioned with members of currently active
    /// mentoring groups, since FM27 omits already-assigned players from `TR_PROP_MENTORING_PLAYERS`),
    /// falling back to `persons_of` when empty or unavailable.
    pub fn mentoring_persons_of(
        &mut self,
        c: BridgeContext,
    ) -> Result<HashMap<String, i64>, BridgeError> {
        let tp = FmbIds::training_pairs(c);
        let list = self.read(&[(
            "TeamTrainingReference",
            &tp,
            FmbIds::TR_PROP_MENTORING_PLAYERS,
        )]);
        if let Ok(res) = list {
            let root = res.first().and_then(|v| v.as_ref());
            let eligible = Self::field(root, FmbIds::TR_KEY_MG_ELIGIBLE).or(root);
            let mut persons = Self::collect_person_ids(eligible);
            match self.read_mentoring_group_ids(c) {
                Ok(gids) if !gids.is_empty() => {
                    match self.read_mentoring_groups(c, &gids) {
                        Ok(Some(groups)) => {
                            for (_, members) in groups {
                                persons.extend(members);
                            }
                        }
                        Ok(None) => {}
                        Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
                        Err(_) => {}
                    }
                }
                Ok(_) => {}
                Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
                Err(_) => {}
            }
            persons.sort_unstable();
            persons.dedup();
            if !persons.is_empty() {
                return self.read_person_uid_map(persons);
            }
        } else if let Err(BridgeError::Transport(e)) = list {
            return Err(BridgeError::Transport(e));
        }
        self.persons_of(c)
    }

    // ---- Place XI ----

    /// Read-back delays after placing one XI player (250 ms in total, the old fixed wait).
    pub(super) const XI_POLL_MS: [u64; 3] = [40, 80, 130];
    /// Read-back delays for the new tactic after the wizard's last step.
    pub(super) const CREATE_TACTIC_POLL_MS: [u64; 5] = [150, 250, 350, 400, 400];

    /// Place the app's XI into FM's active tactic, matching by position.
    pub fn apply_xi(
        &mut self,
        tactic: &Tactic,
        squad: &[Player],
    ) -> Result<BridgeXiResult, BridgeError> {
        let c = self.context()?;
        let pairs = FmbIds::tactic_pairs(c);
        let person_of = self.persons_of(c)?;
        let st = self.read_tactic(c)?;

        let mut by_base: BTreeMap<String, Vec<&SlotAssignment>> = BTreeMap::new();
        for s in &tactic.slots {
            if s.pid.is_none() {
                continue;
            }
            by_base
                .entry(slot_base_code(&s.ip_code).to_string())
                .or_default()
                .push(s);
        }
        let mut fm_by_base: BTreeMap<String, Vec<&BridgeSlot>> = BTreeMap::new();
        for s in &st.slots {
            fm_by_base.entry(s.pos.clone()).or_default().push(s);
        }

        let mut wanted: BTreeMap<i32, i64> = BTreeMap::new();
        let mut skipped: Vec<String> = Vec::new();
        for (b, mut mine) in by_base {
            mine.sort_by_key(|s| slot_lateral_order(&s.ip_code));
            let mut theirs = fm_by_base.remove(&b).unwrap_or_default();
            theirs.sort_by_key(|s| s.index);
            for (i, s) in mine.into_iter().enumerate() {
                let pid = s.pid.as_deref().unwrap_or("");
                let player = squad.iter().find(|x| x.id == pid);
                let label = player.map(|p| p.name.as_str()).unwrap_or(pid);
                let Some(fm_slot) = theirs.get(i) else {
                    skipped.push(format!(
                        "{label}: {}",
                        self.lang.pick(
                            &format!("sem casa {b} na tática do FM"),
                            &format!("no {b} slot in the FM tactic"),
                        )
                    ));
                    continue;
                };
                let person = player
                    .and_then(|p| p.meta.uid.as_deref())
                    .and_then(|uid| person_of.get(uid).copied());
                let Some(person) = person else {
                    skipped.push(format!(
                        "{label}: {}",
                        self.l("não encontrado no FM (uid)", "not found in FM (uid)")
                    ));
                    continue;
                };
                wanted.insert(fm_slot.index, person);
            }
        }

        let mut placed = 0usize;
        let mut now = st;
        for (idx, person) in wanted {
            let Some(slot) = now.slots.iter().find(|x| x.index == idx) else {
                continue;
            };
            if slot.person == person {
                continue;
            }
            let sel = now.sel_index.get(&person).copied().unwrap_or(-1);
            let rec = dyn_ref(vec![
                dyn_num(FmbIds::KEY_NUMBER, 2),
                dyn_entry(
                    FmbIds::KEY_PAYLOAD,
                    "SI.Bindable.DynamicReference",
                    dyn_ref(vec![
                        dyn_entry(FmbIds::KEY_PERSON, FmbIds::REF_PERSON, person_ref(person)),
                        dyn_num(FmbIds::KEY_SEL_IDX, sel),
                        dyn_num(FmbIds::KEY_SEL, person & 0xFF_FFFF),
                        dyn_num(FmbIds::KEY_SLOT, idx),
                    ]),
                ),
            ]);
            match self.send(FmbIds::EV_PLACE, "TeamTacticReference", &pairs, &rec) {
                Ok(_) => {
                    placed += 1;
                    now = self.read_after_place(c, idx, person)?;
                }
                Err(e) => skipped.push(format!("#{idx}: {e}")),
            }
        }
        Ok(BridgeXiResult { placed, skipped })
    }

    /// Polls until slot `idx` holds `person` (or the schedule runs out). Returns the last state read,
    /// which the next placement reuses instead of reading the tactic again.
    pub(super) fn read_after_place(
        &mut self,
        c: BridgeContext,
        idx: i32,
        person: i64,
    ) -> Result<BridgeTacticState, BridgeError> {
        let mut last = None;
        self.poll_until(&Self::XI_POLL_MS, |me| {
            let s = me.read_tactic(c)?;
            let landed = s.slots.iter().any(|x| x.index == idx && x.person == person);
            last = Some(s);
            Ok(landed.then_some(()))
        })?;
        last.ok_or_else(|| {
            BridgeError::State(
                self.l(
                    "Não foi possível ler a tática após colocar o jogador.",
                    "Could not read tactic after placing player.",
                )
                .to_string(),
            )
        })
    }

    // ---- Tactic slots, tactic list, create tactic, apply full tactic ----

    /// Read IP/OOP positions and 64-bit IP/OOP role masks for all 11 FM slots.
    pub fn read_tactic_slots(
        &mut self,
        c: BridgeContext,
    ) -> Result<Vec<BridgeTacticSlotInfo>, BridgeError> {
        let p = FmbIds::tactic_pairs(c);
        let res = self.read(&[
            ("TeamTacticReference", &p, FmbIds::TACTIC_SLOTS),
            ("TeamTacticReference", &p, FmbIds::TACTIC_IP_ROLES),
            ("TeamTacticReference", &p, FmbIds::TACTIC_OOP_ROLES),
        ])?;
        let mut ip_r: HashMap<i32, u64> = HashMap::new();
        let mut oop_r: HashMap<i32, u64> = HashMap::new();
        for r in Self::items(res.get(1).and_then(|v| v.as_ref())) {
            let slot = Self::num_i32(Self::field(Some(r), FmbIds::TACTIC_SLOT_IDX), -1);
            if let Some(bits) = Self::num_u64(Self::field(Some(r), FmbIds::TACTIC_IP_ROLE)) {
                ip_r.insert(slot, bits);
            }
        }
        let oop_list = Self::field(res.get(2).and_then(|v| v.as_ref()), FmbIds::TACTIC_OOP_ROLE_LIST);
        for r in Self::items(oop_list) {
            let slot = Self::num_i32(Self::field(Some(r), FmbIds::TACTIC_SLOT_IDX), -1);
            if let Some(raw) = Self::num_u64(Self::field(Some(r), FmbIds::TACTIC_OOP_ROLE)) {
                oop_r.insert(slot, raw & !FmbIds::TACTIC_OOP_ROLE_SIDE_MASK);
            }
        }
        let mut out = Vec::new();
        for r in Self::items(res.first().and_then(|v| v.as_ref())) {
            let slot = Self::num_i32(Self::field(Some(r), FmbIds::TACTIC_SLOT_IDX), -1);
            let ip = Self::num_u64(Self::field(Some(r), FmbIds::TACTIC_IP_POS)).unwrap_or(0);
            let oop = Self::num_u64(Self::field(Some(r), FmbIds::TACTIC_OOP_POS)).unwrap_or(0);
            out.push(BridgeTacticSlotInfo {
                slot,
                ip,
                oop,
                ip_role: ip_r.get(&slot).copied(),
                oop_role: oop_r.get(&slot).copied(),
            });
        }
        Ok(out)
    }

    /// Send one formation move and wait until FM reports it. FM drops moves that arrive while it is
    /// still busy with the previous one (most of them when its Tactics screen is closed), so each move
    /// is read back and re-sent while the slot still sits at `from`. Returns whether it landed.
    pub(super) fn move_confirmed(
        &mut self,
        c: BridgeContext,
        p: &str,
        slot: i32,
        from: u64,
        to: u64,
        in_possession: bool,
    ) -> Result<bool, BridgeError> {
        for _attempt in 0..Self::MOVE_ATTEMPTS {
            let rec = move_record(slot, from, to, in_possession);
            self.send(FmbIds::TACTIC_MOVE, "TeamTacticReference", p, &rec)?;
            let outcome = self.poll_until(&Self::MOVE_POLL_MS, |me| {
                let now = me.read_tactic_slots(c)?;
                let Some(s) = now.iter().find(|s| s.slot == slot) else {
                    return Ok(Some(false));
                };
                let at = if in_possession { s.ip } else { s.oop };
                if at == to {
                    return Ok(Some(true));
                }
                Ok((at != from).then_some(false))
            })?;
            if let Some(landed) = outcome {
                return Ok(landed);
            }
        }
        Ok(false)
    }

    /// Set one slot's role and wait until FM reports it, re-sending while the role read back has not
    /// changed (see `move_confirmed`). Returns whether FM now holds `bits`.
    pub(super) fn role_confirmed(
        &mut self,
        c: BridgeContext,
        p: &str,
        slot: i32,
        bits: u64,
        name: &str,
        in_possession: bool,
    ) -> Result<bool, BridgeError> {
        let role_at = |now: &[BridgeTacticSlotInfo]| {
            now.iter()
                .find(|s| s.slot == slot)
                .and_then(|s| if in_possession { s.ip_role } else { s.oop_role })
        };
        let before = role_at(&self.read_tactic_slots(c)?);
        for _attempt in 0..Self::MOVE_ATTEMPTS {
            let rec = set_role_record(slot, bits, name, in_possession);
            self.send(FmbIds::TACTIC_SET_ROLE, "TeamTacticReference", p, &rec)?;
            let outcome = self.poll_until(&Self::MOVE_POLL_MS, |me| {
                let at = role_at(&me.read_tactic_slots(c)?);
                if at == Some(bits) {
                    return Ok(Some(true));
                }
                Ok((at != before).then_some(false))
            })?;
            if let Some(landed) = outcome {
                return Ok(landed);
            }
        }
        Ok(false)
    }

    /// Read FM's live tactic names from the tactic menu's "Copy Tactic" submenu.
    pub fn tactic_list(&mut self, c: BridgeContext) -> Result<Vec<String>, BridgeError> {
        let p = FmbIds::tactic_pairs(c);
        let res = self.read(&[("TeamTacticReference", &p, FmbIds::TACTIC_MENU)])?;
        let menu = res.first().and_then(|v| v.as_ref());
        let copy = Self::items(menu).into_iter().find(|m| {
            let inner = Self::field(Some(m), FmbIds::TACTIC_MENU_ITEM);
            Self::num_i32(Self::field(inner, FmbIds::KEY_NUMBER), -1) == FmbIds::TACTIC_MENU_COPY
        });
        let sub = Self::field(copy, FmbIds::TACTIC_MENU_SUB);
        Ok(Self::items(sub)
            .into_iter()
            .map(|x| {
                Self::field(Some(x), FmbIds::KEY_PAYLOAD)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            })
            .collect())
    }

    /// Create a NEW tactic in FM27 by replaying the Clean Slate wizard (no event 90!).
    /// Refuses when FM already has 3 tactics (`FmbIds::TACTIC_MAX_TACTICS`).
    pub fn create_tactic(&mut self, mut say: impl FnMut(&str)) -> Result<String, BridgeError> {
        let c = self.context()?;
        let p = FmbIds::tactic_pairs(c);
        let have = self.tactic_list(c)?;
        if have.len() >= FmbIds::TACTIC_MAX_TACTICS {
            return Err(BridgeError::State(
                self.lang
                    .pick(
                        &format!(
                            "O FM já tem {} táticas (o máximo): apague uma no FM primeiro, ou use “Aplicar no FM”, que escreve na tática activa.",
                            have.len()
                        ),
                        &format!(
                            "FM already has {} tactics (the maximum): delete one in FM first, or use “Apply in FM”, which writes into the active tactic.",
                            have.len()
                        ),
                    )
                    .to_string(),
            ));
        }
        say(self.l("A criar uma tática nova", "Creating a new tactic"));
        self.send(FmbIds::TACTIC_WIZARD_OPEN, "TeamTacticReference", &p, &Value::Null)?;
        self.transport.sleep_ms(600);
        let style_val = json!(["SI.Core.DynamicNumber", FmbIds::TACTIC_WIZARD_STYLE_BASE.to_string()]);
        self.write("TeamTacticReference", &p, FmbIds::TACTIC_WIZARD_STYLE, &style_val)?;
        self.transport.sleep_ms(3_500);
        self.send(FmbIds::TACTIC_WIZARD_NEXT, "TeamTacticReference", &p, &Value::Null)?;
        self.transport.sleep_ms(400);
        self.send(FmbIds::TACTIC_WIZARD_NEXT, "TeamTacticReference", &p, &Value::Null)?;
        self.transport.sleep_ms(400);
        self.send(FmbIds::TACTIC_WIZARD_FINISH, "TeamTacticReference", &p, &Value::Null)?;
        let mut now = Vec::new();
        self.poll_until(&Self::CREATE_TACTIC_POLL_MS, |me| {
            now = me.tactic_list(c)?;
            Ok((now.len() == have.len() + 1).then_some(()))
        })?;
        if now.len() != have.len() + 1 {
            return Err(BridgeError::State(
                self.l(
                    "O FM não criou a tática nova.",
                    "FM did not create the new tactic.",
                )
                .to_string(),
            ));
        }
        let nm = self.read(&[("TeamTacticReference", &p, FmbIds::TACTIC_NAME)])?;
        Ok(nm
            .first()
            .and_then(|v| v.as_ref())
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string())
    }

    /// Apply a full tactic to FM27's active tactic (or a newly created one if `opts.create`):
    /// IP formation, OOP formation (with cycle breaking), XI, 64-bit IP/OOP roles,
    /// player instructions, mentality, and 27 team instructions.
    pub fn apply_tactic(
        &mut self,
        t: &Tactic,
        squad: &[Player],
        opts: ApplyTacticOptions,
        mut say: impl FnMut(&str),
    ) -> Result<Vec<String>, BridgeError> {
        self.require_tactic_writes()?;
        let c = self.context()?;
        let p = FmbIds::tactic_pairs(c);
        let mut done: Vec<String> = Vec::new();
        if opts.create {
            let nm = self.create_tactic(&mut say)?;
            done.push(
                self.lang
                    .pick(
                        &format!("Tática nova no FM: {nm}"),
                        &format!("New tactic in FM: {nm}"),
                    )
                    .to_string(),
            );
        }

        // 1. In-possession formation
        say(self.l("Formação", "Formation"));
        let mut want: Vec<u64> = Vec::with_capacity(t.slots.len());
        for s in &t.slots {
            match FmbIds::ip_bits(&s.ip_code) {
                Some(b) => want.push(b),
                None => {
                    return Err(BridgeError::State(
                        self.l(
                            "Posição da formação sem equivalente no FM.",
                            "Formation position with no FM equivalent.",
                        )
                        .to_string(),
                    ));
                }
            }
        }
        let cur = self.read_tactic_slots(c)?;
        let mut free = want;
        let mut movers: Vec<BridgeTacticSlotInfo> = Vec::new();
        for s in cur {
            if let Some(pos_idx) = free.iter().position(|&b| b == s.ip) {
                free.remove(pos_idx);
            } else {
                movers.push(s);
            }
        }
        let mut ip_ok = 0usize;
        for (i, s) in movers.iter().enumerate() {
            let Some(&to) = free.get(i) else {
                break;
            };
            if self.move_confirmed(c, &p, s.slot, s.ip, to, true)? {
                ip_ok += 1;
            }
        }
        done.push(
            self.lang
                .pick(
                    &format!(
                        "Formação com bola: {} ({} posições mudadas, {ip_ok} confirmadas)",
                        t.ip_form,
                        movers.len()
                    ),
                    &format!(
                        "In-possession formation: {} ({} positions moved, {ip_ok} confirmed)",
                        t.ip_form,
                        movers.len()
                    ),
                )
                .to_string(),
        );

        // 1b. Out-of-possession formation (with cycle-breaking through spare slots)
        let cur = self.read_tactic_slots(c)?;
        let mut want_oop: BTreeMap<i32, u64> = BTreeMap::new();
        let mut used_s: HashSet<i32> = HashSet::new();
        for s in &t.slots {
            let Some(ip_b) = FmbIds::ip_bits(&s.ip_code) else {
                continue;
            };
            if let Some(fm) = cur.iter().find(|x| x.ip == ip_b && !used_s.contains(&x.slot)) {
                used_s.insert(fm.slot);
                let Some(oop_b) = FmbIds::ip_bits(&s.oop_code) else {
                    return Err(BridgeError::State(
                        self.l(
                            "Posição sem bola sem equivalente no FM.",
                            "Out-of-possession position with no FM equivalent.",
                        )
                        .to_string(),
                    ));
                };
                want_oop.insert(fm.slot, oop_b);
            }
        }
        let mut pos: BTreeMap<i32, u64> = cur.iter().map(|x| (x.slot, x.oop)).collect();
        let spare: Vec<u64> = FmbIds::TACTIC_OOP_SPARE_POSITIONS
            .iter()
            .copied()
            .filter(|b| !want_oop.values().any(|&w| w == *b))
            .collect();
        let mut moved_oop = 0usize;
        let mut stuck_oop: HashSet<i32> = HashSet::new();
        for _guard in 0..40 {
            let todo: Vec<i32> = want_oop
                .iter()
                .filter_map(|(&slot, &target)| {
                    (!stuck_oop.contains(&slot) && pos.get(&slot).copied() != Some(target))
                        .then_some(slot)
                })
                .collect();
            if todo.is_empty() {
                break;
            }
            if let Some(&s) = todo.iter().find(|&&slot| {
                let target = want_oop[&slot];
                !pos.values().any(|&cur_p| cur_p == target)
            }) {
                let from = pos[&s];
                let to = want_oop[&s];
                if self.move_confirmed(c, &p, s, from, to, false)? {
                    pos.insert(s, to);
                    moved_oop += 1;
                } else {
                    stuck_oop.insert(s);
                    pos = self.read_tactic_slots(c)?.iter().map(|x| (x.slot, x.oop)).collect();
                }
            } else {
                let x = todo[0];
                let Some(&tmp) = spare
                    .iter()
                    .find(|&&b| !pos.values().any(|&cur_p| cur_p == b))
                else {
                    break;
                };
                let from = pos[&x];
                if self.move_confirmed(c, &p, x, from, tmp, false)? {
                    pos.insert(x, tmp);
                } else {
                    stuck_oop.insert(x);
                    pos = self.read_tactic_slots(c)?.iter().map(|x| (x.slot, x.oop)).collect();
                }
            }
        }
        let after_oop = self.read_tactic_slots(c)?;
        let ok_oop_pos = after_oop
            .iter()
            .filter(|x| want_oop.get(&x.slot).copied() == Some(x.oop))
            .count();
        done.push(
            self.lang
                .pick(
                    &format!(
                        "Formação sem bola: {} ({moved_oop} mudadas, {ok_oop_pos}/11 confirmadas)",
                        t.oop_form
                    ),
                    &format!(
                        "Out-of-possession formation: {} ({moved_oop} moved, {ok_oop_pos}/11 confirmed)",
                        t.oop_form
                    ),
                )
                .to_string(),
        );

        // 2. XI
        say("XI");
        let xi = self.apply_xi(t, squad)?;
        let mut xi_line = self
            .lang
            .pick(
                &format!("XI: {} trocas", xi.placed),
                &format!("XI: {} swaps", xi.placed),
            )
            .to_string();
        if !xi.skipped.is_empty() {
            let preview: Vec<&str> = xi.skipped.iter().take(3).map(String::as_str).collect();
            xi_line.push_str(" — ");
            xi_line.push_str(&preview.join("; "));
        }
        done.push(xi_line);

        // 3. Roles (64-bit IP & OOP bitmasks)
        say(self.l("Papéis", "Roles"));
        let cur = self.read_tactic_slots(c)?;
        let mut used: HashSet<i32> = HashSet::new();
        let mut missing: Vec<String> = Vec::new();
        let mut fm_slot_of: Vec<(&SlotAssignment, i32)> = Vec::new();
        for s in &t.slots {
            let Some(bits) = FmbIds::ip_bits(&s.ip_code) else {
                continue;
            };
            let Some(fm) = cur.iter().find(|x| x.ip == bits && !used.contains(&x.slot)) else {
                continue;
            };
            used.insert(fm.slot);
            fm_slot_of.push((s, fm.slot));
            for (rid, ip) in [(&s.ip, true), (&s.oop, false)] {
                if rid.is_empty() {
                    continue;
                }
                let Some(spec) = FmbIds::role_spec(rid) else {
                    if !missing.iter().any(|m| m == rid) {
                        missing.push(rid.clone());
                    }
                    continue;
                };
                self.role_confirmed(c, &p, fm.slot, spec.bits, spec.en_name, ip)?;
            }
        }
        let after = self.read_tactic_slots(c)?;
        let mut ok_ip = 0usize;
        let mut ok_oop = 0usize;
        let mut n_slots = 0usize;
        for s in &t.slots {
            let Some(bits) = FmbIds::ip_bits(&s.ip_code) else {
                continue;
            };
            let Some(fm) = after.iter().find(|x| x.ip == bits) else {
                continue;
            };
            n_slots += 1;
            if fm.ip_role.is_some() && fm.ip_role == FmbIds::role_bits(&s.ip) {
                ok_ip += 1;
            }
            if fm.oop_role.is_some() && fm.oop_role == FmbIds::role_bits(&s.oop) {
                ok_oop += 1;
            }
        }
        let mut role_line = self
            .lang
            .pick(
                &format!("Papéis: {ok_ip}/{n_slots} com bola e {ok_oop}/{n_slots} sem bola confirmados no FM"),
                &format!("Roles: {ok_ip}/{n_slots} in possession and {ok_oop}/{n_slots} out of possession confirmed in FM"),
            )
            .to_string();
        if !missing.is_empty() {
            role_line.push_str(self.l(" · sem equivalente: ", " · no FM equivalent: "));
            role_line.push_str(&missing.join(", "));
        }
        done.push(role_line);

        // 3b. Player instructions (revert to role defaults, then ‹ presses from Standard)
        say(self.l("Instruções individuais", "Player instructions"));
        let mut n_pi = 0usize;
        let mut no_pi: BTreeSet<String> = BTreeSet::new();
        if FmbIds::TACTIC_PI_ENABLED {
            let in_fm = if t.is_live() {
                let slots: Vec<i32> = fm_slot_of.iter().map(|&(_, slot)| slot).collect();
                Some(self.read_player_instructions(c, &slots)?)
            } else {
                None
            };
            for &(s, slot) in &fm_slot_of {
                let nothing_to_do = match &in_fm {
                    Some(set) => same_instructions(set.get(&slot), &s.pis),
                    None => s.pis.is_empty(),
                };
                if nothing_to_do {
                    continue;
                }
                let rev_ip = pi_revert_record(slot, true);
                self.send(FmbIds::TACTIC_PI_REVERT, "TeamTacticReference", &p, &rev_ip)?;
                self.transport.sleep_ms(150);
                let rev_oop = pi_revert_record(slot, false);
                self.send(FmbIds::TACTIC_PI_REVERT, "TeamTacticReference", &p, &rev_oop)?;
                self.transport.sleep_ms(250);
                for pi_name in &s.pis {
                    let Some(spec) = FmbIds::pi_spec(pi_name) else {
                        no_pi.insert(pi_name.clone());
                        continue;
                    };
                    let press_rec = pi_press_record(slot, spec.category, spec.in_possession);
                    for _ in 0..spec.prev_presses {
                        self.send(FmbIds::TACTIC_PI_PREV, "TeamTacticReference", &p, &press_rec)?;
                        self.transport.sleep_ms(150);
                    }
                    n_pi += 1;
                }
            }
            let mut pi_line = self
                .lang
                .pick(
                    &format!("Instruções individuais: {n_pi} aplicadas (o FM ignora as que o papel bloqueia)"),
                    &format!("Player instructions: {n_pi} applied (FM ignores the ones a role locks)"),
                )
                .to_string();
            if !no_pi.is_empty() {
                pi_line.push_str(self.l(
                    " · não enviadas, define à mão no FM se as tiver: ",
                    " · not sent, set by hand if FM offers them: ",
                ));
                let list: Vec<&str> = no_pi.iter().map(String::as_str).collect();
                pi_line.push_str(&list.join(", "));
            }
            done.push(pi_line);
        }

        // 4. Mentality
        let mi = t.ment.index();
        let ment_val = dyn_ref(vec![
            dyn_num(FmbIds::KEY_NUMBER, mi + 1),
            dyn_str(FmbIds::KEY_PAYLOAD, t.ment.as_str()),
        ]);
        self.write("TeamTacticReference", &p, FmbIds::TACTIC_MENTALITY, &ment_val)?;
        done.push(format!(
            "{}{}",
            self.l("Mentalidade: ", "Mentality: "),
            t.ment.as_str()
        ));

        // 5. Team instructions (always switch Set For back to All Matches so a prior
        // next-match apply never redirects a full base tactic apply).
        say(self.l("Instruções de equipa", "Team instructions"));
        let all_matches = json!(["System.Boolean", "False"]);
        self.send(
            FmbIds::TACTIC_SET_FOR_NEXT_MATCH,
            "TeamTacticReference",
            &p,
            &all_matches,
        )?;
        self.transport.sleep_ms(150);
        let mut line = self.press_tis(&p, tis_to_send(t))?;
        if t.is_from_game() && t.ti.len() < FmbIds::TACTIC_TIS.len() {
            line.push_str(if opts.create {
                self.l(
                    " · as outras ficaram no normal: a app não sabe o valor delas",
                    " · the others are on default: the app doesn't know their value",
                )
            } else {
                self.l(
                    " · as outras ficaram como estavam na tática activa do FM",
                    " · the others stay as they were in FM's active tactic",
                )
            });
        }
        done.push(line);

        Ok(done)
    }

    /// Writes `ti` (app key → option index) directly to FM after toggling Team Instructions ›
    /// Set For to either Next Match (`next_match = true`, temporary — FM puts the previous
    /// instructions back after the match) or All Matches (`next_match = false`, permanent).
    pub fn apply_team_instructions(
        &mut self,
        ti: &BTreeMap<String, usize>,
        next_match: bool,
    ) -> Result<Vec<String>, BridgeError> {
        self.require_tactic_writes()?;
        let p = FmbIds::tactic_pairs(self.context()?);
        let scope_val = json!(["System.Boolean", if next_match { "True" } else { "False" }]);
        self.send(
            FmbIds::TACTIC_SET_FOR_NEXT_MATCH,
            "TeamTacticReference",
            &p,
            &scope_val,
        )?;
        self.transport.sleep_ms(150);
        let chosen = ti
            .iter()
            .filter_map(|(key, &v)| FmbIds::ti_spec(key).map(|spec| (spec, v)));
        let line = self.press_tis(&p, chosen)?;
        let scope_label = if next_match {
            self.l("Definir para: próximo jogo", "Set For: Next Match")
        } else {
            self.l("Definir para: todos os jogos", "Set For: All Matches")
        };
        Ok(vec![scope_label.to_string(), line])
    }

    /// Writes `ti` for the next match only (`Set For: Next Match`).
    pub fn apply_next_match_tis(
        &mut self,
        ti: &BTreeMap<String, usize>,
    ) -> Result<Vec<String>, BridgeError> {
        self.apply_team_instructions(ti, true)
    }

    /// Tactic writes use 64-bit role events and need plugin 0.4.2 or newer.
    fn require_tactic_writes(&mut self) -> Result<(), BridgeError> {
        if version_at_least(&self.status(true).version, 0, 4, 2) {
            return Ok(());
        }
        Err(BridgeError::State(
            self.l(
                "Aplicar a tática precisa do Tactical Bible Bridge 0.4.2 ou mais recente (Definições › Integrações).",
                "Applying the tactic needs Tactical Bible Bridge 0.4.2 or newer (Settings › Integrations).",
            )
            .to_string(),
        ))
    }

    /// Sets each team instruction (‹ to the first option, then › to the target, 150 ms apart:
    /// FM drops faster presses) and returns the summary line.
    fn press_tis<'a>(
        &mut self,
        p: &str,
        settings: impl Iterator<Item = (&'a TacticTiSpec, usize)>,
    ) -> Result<String, BridgeError> {
        let mut n_ti = 0usize;
        let mut no_ti: Vec<&'static str> = Vec::new();
        for (spec, v) in settings {
            let Some(target_idx) = spec.map.get(v).copied().flatten() else {
                no_ti.push(spec.name);
                continue;
            };
            let id_val = json!(["SI.Core.DynamicNumber", spec.fm_id.to_string()]);
            for _ in 0..spec.fm_count {
                self.send(FmbIds::TACTIC_TI_PREV, "TeamTacticReference", p, &id_val)?;
                self.transport.sleep_ms(150);
            }
            for _ in 0..target_idx {
                self.send(FmbIds::TACTIC_TI_NEXT, "TeamTacticReference", p, &id_val)?;
                self.transport.sleep_ms(150);
            }
            n_ti += 1;
        }
        let mut line = self
            .lang
            .pick(
                &format!("Instruções de equipa: {n_ti} aplicadas"),
                &format!("Team instructions: {n_ti} applied"),
            )
            .to_string();
        if !no_ti.is_empty() {
            line.push_str(self.l(" · sem opção igual no FM: ", " · no matching FM option: "));
            line.push_str(&no_ti.join(", "));
        }
        Ok(line)
    }

}
