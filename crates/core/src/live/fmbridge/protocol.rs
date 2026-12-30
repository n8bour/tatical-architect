use super::*;
use crate::types::{
    Attr, AttrLookup, BridgeError, BridgeFmSchedule, BridgeRecording,
    BridgeStatus,
    BridgeTrainingWeek, BridgeTransport, Lang, MentoringGroupRec, Player,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// Options for [`FmbClient::apply_tactic`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ApplyTacticOptions {
    /// When `true`, creates a new tactic slot in FM27 first (refusing at 3 tactics).
    pub create: bool,
}

// ============================================================================
// Bridge Protocol Client
// ============================================================================

/// High-level client for `TacticalBibleBridge` (`127.0.0.1:27029` line protocol).
pub struct FmbClient<T: BridgeTransport> {
    pub(super) transport: T,
    pub(super) lang: Lang,
    pub(super) state: Option<BridgeStatus>,
    pub(super) checked_at: Option<Instant>,
    pub(super) status_throttle: Duration,
    pub(super) routine_timeout: Duration,
    pub(super) routine_max_polls: Option<usize>,
    pub(super) recording: BridgeRecording,
    pub(super) person_ids: HashMap<String, i64>,
}

impl<T: BridgeTransport> FmbClient<T> {
    pub const STATUS_THROTTLE_MS: u64 = 15_000;
    pub const ROUTINE_TIMEOUT_MS: u64 = 120_000;
    pub const DEFAULT_TIMEOUT_MS: u64 = 15_000;
    pub const PING_TIMEOUT_MS: u64 = 2_500;
    pub const READ_TIMEOUT_MS: u64 = 20_000;
    pub const READ_CHUNK_SIZE: usize = 60;
    /// Sends per formation move or role change before giving up; FM drops events it gets while still busy.
    pub const MOVE_ATTEMPTS: usize = 3;
    /// Read-back delays after each move or role send before re-sending it (900 ms in total, as six 150 ms polls were).
    pub const MOVE_POLL_MS: [u64; 6] = [35, 65, 110, 150, 240, 300];

    pub fn new(transport: T, lang: Lang) -> Self {
        Self {
            transport,
            lang,
            state: None,
            checked_at: None,
            status_throttle: Duration::from_millis(Self::STATUS_THROTTLE_MS),
            routine_timeout: Duration::from_millis(Self::ROUTINE_TIMEOUT_MS),
            routine_max_polls: None,
            recording: BridgeRecording::default(),
            person_ids: HashMap::new(),
        }
    }

    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    pub fn into_transport(self) -> T {
        self.transport
    }

    pub fn state(&self) -> Option<&BridgeStatus> {
        self.state.as_ref()
    }

    pub fn recording(&self) -> &BridgeRecording {
        &self.recording
    }

    /// Session cache mapping `fmsave` `unique_id` -> FM runtime `person_id`.
    pub fn person_id_cache(&self) -> &HashMap<String, i64> {
        &self.person_ids
    }

    /// Seed the session `unique_id -> person_id` cache.
    pub fn seed_person_ids(&mut self, map: &HashMap<String, i64>) {
        for (uniq, &pid) in map {
            let u = uniq.trim();
            if !u.is_empty() && pid != 0 {
                self.person_ids.insert(u.to_string(), pid);
            }
        }
    }

    pub fn with_routine_timeout_ms(mut self, ms: u64) -> Self {
        self.routine_timeout = Duration::from_millis(ms);
        self
    }

    pub fn with_routine_max_polls(mut self, max_polls: usize) -> Self {
        self.routine_max_polls = Some(max_polls);
        self
    }

    pub fn with_status_throttle_ms(mut self, ms: u64) -> Self {
        self.status_throttle = Duration::from_millis(ms);
        self
    }

    #[inline]
    pub(super) fn l<'a>(&self, pt: &'a str, en: &'a str) -> &'a str {
        self.lang.pick(pt, en)
    }

    // ---- Low-level line protocol ----

    pub fn call(&mut self, cmd: &str, timeout_ms: u64) -> Result<String, BridgeError> {
        self.transport.call(cmd, timeout_ms)
    }

    /// Runs `check` after each delay in `delays_ms` until it yields `Some`, so a read-back returns as soon
    /// as FM catches up instead of after a fixed worst-case sleep. Returns `None` when the schedule runs out.
    /// `BridgeError::Transport` stops polling immediately; transient non-transport read hiccups retry across
    /// the remaining delays and only fail if the final poll also errors.
    pub(super) fn poll_until<R>(
        &mut self,
        delays_ms: &[u64],
        mut check: impl FnMut(&mut Self) -> Result<Option<R>, BridgeError>,
    ) -> Result<Option<R>, BridgeError> {
        let mut last_err: Option<BridgeError> = None;
        for &ms in delays_ms {
            self.transport.sleep_ms(ms);
            match check(self) {
                Ok(Some(r)) => return Ok(Some(r)),
                Ok(None) => last_err = None,
                Err(BridgeError::Transport(e)) => return Err(BridgeError::Transport(e)),
                Err(e) => last_err = Some(e),
            }
        }
        match last_err {
            Some(e) => Err(e),
            None => Ok(None),
        }
    }

    /// Reads context nodes from FM's bindings tree (`TREE`, plugin >= 0.4.4), with no FM screen open.
    /// One reply per node, `None` when it is not valid JSON.
    pub(super) fn tree(&mut self, nodes: &[Value]) -> Result<Vec<Option<Value>>, BridgeError> {
        let mut out = Vec::with_capacity(nodes.len());
        for chunk in nodes.chunks(FmbIds::TREE_NODES_PER_CALL) {
            let spec = json!({ "wait": FmbIds::TREE_WAIT_MS, "nodes": chunk });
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
            let mut parts = reply.split('\x1e');
            out.extend(chunk.iter().map(|_| serde_json::from_str(parts.next()?).ok()));
        }
        Ok(out)
    }

    pub fn ok(&mut self, cmd: &str, timeout_ms: u64) -> Result<String, BridgeError> {
        let r = self.call(cmd, timeout_ms)?;
        if !r.starts_with("OK") {
            return Err(BridgeError::Protocol(if r.is_empty() {
                "no reply".to_string()
            } else {
                r
            }));
        }
        Ok(if r.len() > 3 {
            r[3..].to_string()
        } else {
            String::new()
        })
    }

    /// Check bridge status (`PING` + `VERSION`), throttled to 15s unless `force` is true.
    pub fn status(&mut self, force: bool) -> BridgeStatus {
        if !force {
            if let (Some(ts), Some(st)) = (self.checked_at, self.state.as_ref()) {
                if ts.elapsed() < self.status_throttle {
                    return st.clone();
                }
            }
        }
        let st = self.fetch_status();
        self.state = Some(st.clone());
        self.checked_at = Some(Instant::now());
        st
    }

    pub(super) fn fetch_status(&mut self) -> BridgeStatus {
        match self.call("PING", Self::PING_TIMEOUT_MS) {
            Ok(p) if p.starts_with("PONG") => {
                let mut version = String::new();
                let mut fm = String::new();
                if let Ok(v) = self.ok("VERSION", Self::PING_TIMEOUT_MS) {
                    let mut parts = v.split(' ');
                    if let Some(a) = parts.next() {
                        version = a.to_string();
                    }
                    if let Some(b) = parts.next() {
                        fm = b.to_string();
                    }
                }
                BridgeStatus {
                    ok: true,
                    ready: p.contains("ready"),
                    version,
                    fm,
                    err: None,
                }
            }
            Ok(other) => BridgeStatus {
                ok: false,
                ready: false,
                version: String::new(),
                fm: String::new(),
                err: Some(if other.is_empty() {
                    "no reply".to_string()
                } else {
                    other
                }),
            },
            Err(e) => BridgeStatus {
                ok: false,
                ready: false,
                version: String::new(),
                fm: String::new(),
                err: Some(e.to_string()),
            },
        }
    }

    /// Batched `READ` of `(ref_type_short, pairs, prop_id)` tuples (chunks of 60).
    pub fn read(&mut self, reqs: &[(&str, &str, i64)]) -> Result<Vec<Option<Value>>, BridgeError> {
        self.read_at(reqs, None)
    }

    /// Batched `READ` or `READAT <at>` (use `Some("auto")` for screen-scoped properties
    /// such as FM27 set-piece routines on plugin >= 0.3).
    pub fn read_at(
        &mut self,
        reqs: &[(&str, &str, i64)],
        at: Option<&str>,
    ) -> Result<Vec<Option<Value>>, BridgeError> {
        let mut out = Vec::with_capacity(reqs.len());
        for chunk in reqs.chunks(Self::READ_CHUNK_SIZE) {
            let prefix = match at {
                Some(a) => format!("READAT {a} "),
                None => "READ ".to_string(),
            };
            let body = chunk
                .iter()
                .map(|(ty, pairs, prop)| format!("FM.UI.{ty}|{pairs}|{prop}"))
                .collect::<Vec<_>>()
                .join(";;");
            let r = self.ok(&format!("{prefix}{body}"), Self::READ_TIMEOUT_MS)?;
            let parts: Vec<&str> = r.split('\x1e').collect();
            for j in 0..chunk.len() {
                let p = parts.get(j).copied().unwrap_or("ERR");
                if p.starts_with("ERR") {
                    out.push(None);
                    continue;
                }
                let cleaned: String = p
                    .chars()
                    .map(|ch| if (ch as u32) <= 0x1F { ' ' } else { ch })
                    .collect();
                match serde_json::from_str::<Value>(&cleaned) {
                    Ok(v) => out.push(Some(v)),
                    Err(_) => out.push(None),
                }
            }
        }
        Ok(out)
    }

    /// `WRITE FM.UI.<ref_type>|<pairs>|<prop> <json>`.
    pub fn write(
        &mut self,
        ref_type: &str,
        pairs: &str,
        prop: i64,
        val: &Value,
    ) -> Result<String, BridgeError> {
        let encoded =
            serde_json::to_string(val).map_err(|e| BridgeError::Parse(e.to_string()))?;
        self.ok(
            &format!("WRITE FM.UI.{ref_type}|{pairs}|{prop} {encoded}"),
            Self::DEFAULT_TIMEOUT_MS,
        )
    }

    /// `SENDJ <ev> FM.UI.<ref_type> <pairs> <json>`.
    pub fn send(
        &mut self,
        ev: i64,
        ref_type: &str,
        pairs: &str,
        rec: &Value,
    ) -> Result<String, BridgeError> {
        let encoded =
            serde_json::to_string(rec).map_err(|e| BridgeError::Parse(e.to_string()))?;
        self.ok(
            &format!("SENDJ {ev} FM.UI.{ref_type} {pairs} {encoded}"),
            Self::DEFAULT_TIMEOUT_MS,
        )
    }

    // ---- Live event recorder ----

    /// Start recording FM27 UI events (`RECORD 1` + flush `EVENTS`).
    pub fn rec_start(&mut self) -> Result<(), BridgeError> {
        self.ok("RECORD 1", Self::DEFAULT_TIMEOUT_MS)?;
        self.ok("EVENTS", Self::DEFAULT_TIMEOUT_MS)?;
        self.recording = BridgeRecording {
            on: true,
            out: String::new(),
        };
        Ok(())
    }

    /// Collect recorded events via `EVENTS`, store formatted JSON in `self.recording`,
    /// and return the captured event count.
    pub fn rec_stop(&mut self) -> Result<usize, BridgeError> {
        let r = self.ok("EVENTS", Self::DEFAULT_TIMEOUT_MS)?;
        let evs: Vec<Value> = if r.is_empty() {
            Vec::new()
        } else {
            r.split('\x1e')
                .filter(|s| !s.is_empty())
                .map(|x| serde_json::from_str(x).unwrap_or_else(|_| Value::String(x.to_string())))
                .collect()
        };
        let count = evs.len();
        let payload = json!({
            "fm": self.state.as_ref().map(|s| s.fm.as_str()),
            "plugin": self.state.as_ref().map(|s| s.version.as_str()),
            "events": evs,
        });
        let out = serde_json::to_string_pretty(&payload)
            .map_err(|e| BridgeError::Parse(e.to_string()))?;
        self.recording = BridgeRecording { on: false, out };
        Ok(count)
    }

    // ---- JSON helpers over plugin format ----

    pub fn field(rec: Option<&Value>, key: i64) -> Option<&Value> {
        let entries = rec?.get("entries")?.as_array()?;
        entries
            .iter()
            .find(|x| x.as_array().and_then(|a| a.first()).and_then(Value::as_i64) == Some(key))
            .and_then(|x| x.as_array())
            .and_then(|a| a.get(2))
    }

    pub fn num_i64(val: Option<&Value>) -> Option<i64> {
        let v = val?;
        if let Some(i) = v.as_i64() {
            return Some(i);
        }
        if let Some(u) = v.as_u64() {
            return i64::try_from(u).ok();
        }
        if let Some(f) = v.as_f64() {
            return f.is_finite().then_some(f.round() as i64);
        }
        if let Some(s) = v.as_str() {
            let t = s.trim();
            if let Ok(i) = t.parse::<i64>() {
                return Some(i);
            }
            if let Ok(f) = t.parse::<f64>() {
                if f.is_finite() {
                    return Some(f.round() as i64);
                }
            }
        }
        None
    }

    pub fn num_i32(val: Option<&Value>, default: i32) -> i32 {
        Self::num_i64(val)
            .and_then(|n| i32::try_from(n).ok())
            .unwrap_or(default)
    }

    pub fn num_u64(val: Option<&Value>) -> Option<u64> {
        let v = val?;
        if let Some(u) = v.as_u64() {
            return Some(u);
        }
        if let Some(i) = v.as_i64() {
            return u64::try_from(i).ok();
        }
        if let Some(s) = v.as_str() {
            let t = s.trim();
            if let Ok(u) = t.parse::<u64>() {
                return Some(u);
            }
            if let Ok(f) = t.parse::<f64>() {
                if f.is_finite() && f >= 0.0 {
                    return Some(f.round() as u64);
                }
            }
        }
        if let Some(f) = v.as_f64() {
            if f.is_finite() && f >= 0.0 {
                return Some(f.round() as u64);
            }
        }
        None
    }

    pub fn pair_opt(ref_val: Option<&Value>, key: i64) -> Option<i64> {
        let pairs = ref_val?.get("pairs")?.as_array()?;
        pairs
            .iter()
            .find(|p| p.as_array().and_then(|a| a.first()).and_then(Value::as_i64) == Some(key))
            .and_then(|p| p.as_array())
            .and_then(|a| a.get(1))
            .and_then(|v| Self::num_i64(Some(v)))
    }

    pub fn pair(ref_val: Option<&Value>, key: i64) -> i64 {
        Self::pair_opt(ref_val, key).unwrap_or(0)
    }

    pub fn items(list: Option<&Value>) -> Vec<&Value> {
        list.and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| {
                        let pair = x.as_array()?;
                        (pair.len() == 2).then_some(&pair[1])
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// FM display strings come as `"\u{0001}<formatting>\u{0002}<text>\u{0001}"`: keep the text.
    pub fn text(val: Option<&Value>) -> String {
        val.and_then(Value::as_str)
            .map(|s| {
                s.rsplit('\x02')
                    .next()
                    .unwrap_or("")
                    .replace('\x01', "")
                    .trim()
                    .to_string()
            })
            .unwrap_or_default()
    }

    pub fn bool_val(val: Option<&Value>) -> Option<bool> {
        let v = val?;
        if let Some(b) = v.as_bool() {
            return Some(b);
        }
        if let Some(s) = v.as_str() {
            let t = s.trim();
            if t.eq_ignore_ascii_case("true") || t == "1" {
                return Some(true);
            }
            if t.eq_ignore_ascii_case("false") || t == "0" {
                return Some(false);
            }
        }
        if let Some(n) = v.as_i64() {
            return Some(n != 0);
        }
        None
    }

}

// ============================================================================
// Pure Protocol & Helper Functions (record builders are `pub`: shared with the `fmb` CLI)
// ============================================================================

pub fn dyn_entry(key: i64, ty: &str, val: Value) -> Value {
    json!([key, ty, val])
}

pub fn dyn_num(key: i64, val: impl ToString) -> Value {
    json!([key, "SI.Core.DynamicNumber", val.to_string()])
}

pub fn dyn_bool(key: i64, val: bool) -> Value {
    json!([key, "System.Boolean", if val { "True" } else { "False" }])
}

pub fn dyn_str(key: i64, val: &str) -> Value {
    json!([key, "System.String", val])
}

pub fn dyn_ref(entries: Vec<Value>) -> Value {
    json!({
        "type": "SI.Bindable.DynamicReference",
        "entries": entries,
    })
}

pub fn core_record(entries: Vec<Value>) -> Value {
    json!({
        "type": "SI.Core.Record",
        "entries": entries,
    })
}

/// Resolve a `Player`'s FM runtime `person_id` against a live `unique_id -> person_id` map.
pub fn player_person_id(player: &Player, uid_map: &HashMap<String, i64>) -> Option<i64> {
    let raw_id = player.id.trim();
    player
        .meta
        .uid
        .as_deref()
        .or(player.uniq.as_deref())
        .or(player.uid.as_deref())
        .and_then(|u| uid_map.get(u.trim()).copied())
        .or_else(|| uid_map.get(raw_id).copied())
        .or_else(|| raw_id.strip_prefix('u').and_then(|u| uid_map.get(u).copied()))
        .filter(|&id| id > 0)
}

/// FM `person_id`s of a mentoring group's members, deduplicated in member order.
pub(super) fn mentoring_group_pids(
    group: &MentoringGroupRec,
    squad: &[Player],
    uid_map: &HashMap<String, i64>,
) -> Vec<i64> {
    let mut seen = HashSet::new();
    let mut pids = Vec::new();
    for m in &group.members {
        let raw = m.player_id.trim();
        let from_squad = squad
            .iter()
            .find(|p| p.id == raw)
            .and_then(|p| player_person_id(p, uid_map));
        let pid = from_squad
            .or_else(|| uid_map.get(raw).copied())
            .or_else(|| raw.strip_prefix('u').and_then(|u| uid_map.get(u).copied()))
            .or_else(|| raw.strip_prefix("fm").and_then(|s| s.parse::<i64>().ok()))
            .filter(|&id| id > 0);
        if let Some(id) = pid {
            if seen.insert(id) {
                pids.push(id);
            }
        }
    }
    pids
}

pub(super) fn person_ref(person_id: i64) -> Value {
    json!({
        "type": FmbIds::REF_PERSON,
        "pairs": [
            [FmbIds::PAIR_TYPE_KEY, FmbIds::PAIR_TYPE_PERSON_OR_TEAM],
            [FmbIds::PAIR_SESSION_KEY, FmbIds::PAIR_SESSION_DEFAULT],
            [FmbIds::KEY_PERSON_ID, person_id],
        ]
    })
}

pub(super) fn team_ref(team_id: i64) -> Value {
    json!({
        "type": FmbIds::REF_TEAM,
        "pairs": [
            [FmbIds::PAIR_TYPE_KEY, FmbIds::PAIR_TYPE_PERSON_OR_TEAM],
            [FmbIds::PAIR_SESSION_KEY, FmbIds::PAIR_SESSION_DEFAULT],
            [FmbIds::KEY_PERSON_ID, team_id],
        ]
    })
}

/// Synthesize a `1936487524` `SI.Bindable.DynamicReference` `.fmf` file entry matching FM27's
/// Load dialog schema for disk-scan fallback imports.
pub fn synthesize_fmf_file_entry(folder_with_slash: &str, name: &str, data1_ms: i64) -> Value {
    dyn_ref(vec![
        dyn_bool(FmbIds::FILE_ENTRY_KEY_IS_DIR, false),
        dyn_entry(
            FmbIds::FILE_ENTRY_KEY_DATE,
            "SI.Core.DateTime",
            Value::String(data1_ms.to_string()),
        ),
        dyn_str(FmbIds::FILE_ENTRY_KEY_DESC, name),
        dyn_entry(
            FmbIds::FILE_ENTRY_KEY_SMALL_MSG,
            "SI.Core.SmallMessage",
            Value::String("b64:".to_string()),
        ),
        dyn_str(FmbIds::FILE_ENTRY_KEY_LONG_NAME, name),
        dyn_str(FmbIds::FILE_ENTRY_KEY_EXT, ""),
        dyn_str(FmbIds::FILE_ENTRY_KEY_FOLDER, folder_with_slash),
        dyn_num(FmbIds::FILE_ENTRY_KEY_EXTRA1, 0),
        dyn_num(FmbIds::FILE_ENTRY_KEY_EXTRA2, 0),
        dyn_str(FmbIds::FILE_ENTRY_KEY_NAME, name),
    ])
}

/// Build the `EventLoadAddOn` (`1330932841`) payload for importing one `.fmf` file entry
/// into FM27's Custom Training Schedules.
pub fn load_addon_schedule_record(team_id: i64, file_entry: &Value) -> Value {
    dyn_ref(vec![
        dyn_num(FmbIds::ADDON_KEY_TYPE, FmbIds::ADDON_TYPE_TRAINING_SCHEDULE),
        dyn_entry(FmbIds::ADDON_KEY_TEAM, FmbIds::REF_TEAM, team_ref(team_id)),
        dyn_str(FmbIds::ADDON_KEY_FILTER, ""),
        dyn_num(FmbIds::KEY_SEL, 0),
        dyn_num(FmbIds::ADDON_KEY_FLAG0, 0),
        dyn_num(FmbIds::ADDON_KEY_NEG1_A, -1),
        dyn_num(FmbIds::ADDON_KEY_NEG1_B, -1),
        dyn_entry(FmbIds::KEY_PERSON, "null", Value::Null),
        dyn_entry(
            FmbIds::ADDON_KEY_SELECTED,
            "SI.Bindable.DynamicReference",
            file_entry.clone(),
        ),
    ])
}

pub(super) fn set_record_entry(rec: &mut Value, key: i64, ty: &str, val: Value) {
    if let Some(entries) = rec.get_mut("entries").and_then(Value::as_array_mut) {
        for item in entries.iter_mut() {
            if let Some(arr) = item.as_array_mut() {
                if arr.first().and_then(Value::as_i64) == Some(key) && arr.len() >= 3 {
                    arr[1] = Value::String(ty.to_string());
                    arr[2] = val;
                    return;
                }
            }
        }
        entries.push(dyn_entry(key, ty, val));
    }
}

/// A week still to apply: Monday, schedule, and the week's last live state.
pub(super) type PendingWeek<'a> = (&'a str, &'a BridgeFmSchedule, LiveTrainingWeek);

/// A training week read through the bindings tree, with what applying a schedule to it needs.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveTrainingWeek {
    pub week: BridgeTrainingWeek,
    /// FM's `GeneralTrainingHumanControlled` record, sent back as the apply payload's control.
    pub control: Option<Value>,
    /// Pairs of the `CalendarReference` the week belongs to.
    pub calendar_pairs: Option<String>,
}

pub(super) fn calendar_slot_record(date: &str, slot_idx: i32, session_id: i32) -> Value {
    dyn_ref(vec![
        dyn_entry(
            FmbIds::CAL_KEY_DATE,
            "FM.GamePlugin.GameDate",
            Value::String(date.to_string()),
        ),
        dyn_num(FmbIds::CAL_KEY_SLOT_IDX, slot_idx),
        dyn_num(FmbIds::CAL_KEY_SESSION_ID, session_id),
    ])
}

/// Build the `CAL_EV_CONFIRM_SCHEDULE` payload for applying a built-in or custom FM27 schedule
/// to the week starting on `week_monday` (`YYYY-MM-DD`). `control` is FM's live
/// `GeneralTrainingHumanControlled` record; `None` sends the recorded manager-controlled default.
pub fn calendar_week_schedule_record(
    week_monday: &str,
    sched: &BridgeFmSchedule,
    control: Option<&Value>,
) -> Value {
    let control = control.cloned().unwrap_or_else(|| {
        dyn_ref(vec![
            dyn_bool(FmbIds::CAL_SCHED_KEY_MANAGER_CTRL, true),
            dyn_entry(
                FmbIds::CAL_SCHED_KEY_STAFF_REF,
                "SI.Bindable.DynamicReference",
                dyn_ref(vec![dyn_num(
                    FmbIds::KEY_PERSON_ID,
                    FmbIds::CAL_SCHED_NO_STAFF_ID,
                )]),
            ),
        ])
    });
    let control_type = control
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("SI.Bindable.DynamicReference")
        .to_string();
    dyn_ref(vec![
        dyn_entry(
            FmbIds::CAL_KEY_DATE,
            "FM.GamePlugin.GameDate",
            Value::String(week_monday.to_string()),
        ),
        dyn_entry(FmbIds::CAL_SCHED_KEY_CONTROL, &control_type, control),
        dyn_entry(FmbIds::CAL_SCHED_KEY_NULL_SLOT, "null", Value::Null),
        dyn_entry(
            FmbIds::CAL_SCHED_KEY_DESCRIPTOR,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![
                dyn_num(FmbIds::SCHED_KEY_TYPE, 0),
                dyn_bool(FmbIds::SCHED_KEY_IS_CUSTOM, sched.is_custom),
                dyn_num(FmbIds::SCHED_KEY_BUILTIN_CAT, sched.builtin_cat_id),
                dyn_num(FmbIds::SCHED_KEY_MATCH_COUNT, sched.match_variant),
                dyn_num(FmbIds::SCHED_KEY_SUB_VARIANT, sched.sub_variant),
                dyn_num(FmbIds::SCHED_KEY_UID, sched.uid),
                dyn_entry(FmbIds::SCHED_KEY_DESC, "null", Value::Null),
            ]),
        ),
    ])
}

/// Group `YYYY-MM-DD` dates by their ISO Monday epoch day so multi-week edits commit cleanly per week.
pub(super) fn week_key_from_date(date: &str) -> Option<i64> {
    let mut parts = date.trim().split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || parts.next().is_some() {
        return None;
    }
    let y_adj = y - if m <= 2 { 1 } else { 0 };
    let era = y_adj.div_euclid(400);
    let yoe = y_adj.rem_euclid(400);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    // 1970-01-01 (days == 0) was Thursday (Monday-offset = 3).
    let monday_offset = (days + 3).rem_euclid(7);
    Some(days - monday_offset)
}

pub fn move_record(slot: i32, from: u64, to: u64, in_possession: bool) -> Value {
    core_record(vec![
        dyn_entry(
            FmbIds::TACTIC_MOVE_FROM,
            "SI.Core.Record",
            core_record(vec![
                dyn_num(FmbIds::TACTIC_MOVE_FROM, from),
                dyn_bool(FmbIds::TACTIC_MOVE_IP, in_possession),
                dyn_num(FmbIds::TACTIC_MOVE_SLOT, slot),
            ]),
        ),
        dyn_entry(
            FmbIds::TACTIC_MOVE_TO,
            "SI.Core.Record",
            core_record(vec![
                dyn_num(FmbIds::TACTIC_MOVE_TO, to),
                dyn_bool(FmbIds::TACTIC_MOVE_IP, in_possession),
            ]),
        ),
    ])
}

pub fn set_role_record(slot: i32, bits: u64, name: &str, in_possession: bool) -> Value {
    core_record(vec![
        dyn_num(FmbIds::TACTIC_SLOT_IDX, slot),
        dyn_entry(
            FmbIds::TACTIC_ROLE_REC,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![
                dyn_num(FmbIds::KEY_NUMBER, 1),
                dyn_entry(
                    FmbIds::KEY_PAYLOAD,
                    "SI.Bindable.DynamicReference",
                    dyn_ref(vec![
                        dyn_num(FmbIds::TACTIC_ROLE_REC, bits),
                        dyn_entry(
                            FmbIds::TACTIC_ROLE_RATING_REC,
                            "SI.Bindable.DynamicReference",
                            dyn_ref(vec![
                                dyn_num(FmbIds::TACTIC_ROLE_RATING_CUR, 14),
                                dyn_num(FmbIds::TACTIC_ROLE_RATING_MAX, 14),
                                dyn_bool(FmbIds::TACTIC_ROLE_RATING_FLAG, false),
                            ]),
                        ),
                        dyn_bool(FmbIds::TACTIC_ROLE_LOCK_FLAG, false),
                        dyn_str(FmbIds::TACTIC_ROLE_NAME, name),
                    ]),
                ),
            ]),
        ),
        dyn_bool(FmbIds::TACTIC_ROLE_IP, in_possession),
    ])
}

pub(super) fn pi_revert_record(slot: i32, in_possession: bool) -> Value {
    core_record(vec![
        dyn_num(FmbIds::TACTIC_SLOT_IDX, slot),
        dyn_bool(FmbIds::TACTIC_ROLE_IP, in_possession),
        dyn_entry(
            FmbIds::TACTIC_PI_REVERT_REC,
            "SI.Bindable.DynamicReference",
            dyn_ref(vec![
                dyn_num(FmbIds::KEY_NUMBER, 0),
                dyn_str(FmbIds::KEY_PAYLOAD, "Revert to Role"),
            ]),
        ),
    ])
}

pub fn pi_press_record(slot: i32, cat: i64, in_possession: bool) -> Value {
    dyn_ref(vec![
        dyn_num(FmbIds::TACTIC_SLOT_IDX, slot),
        dyn_num(FmbIds::TACTIC_PI_CAT, cat),
        dyn_bool(FmbIds::TACTIC_ROLE_IP, in_possession),
    ])
}

pub(super) fn split_central_side(code: &str) -> (&str, u64) {
    for prefix in ["DC", "DM", "MC", "AMC", "ST"] {
        if let Some(rest) = code.strip_prefix(prefix) {
            if rest == "L" {
                return (prefix, FmbIds::TACTIC_LEFT);
            }
            if rest == "R" {
                return (prefix, FmbIds::TACTIC_RIGHT);
            }
        }
    }
    (code, 0)
}

pub(super) fn slot_base_code(code: &str) -> &str {
    split_central_side(code).0
}

pub(super) fn slot_lateral_order(code: &str) -> u8 {
    match split_central_side(code).1 {
        FmbIds::TACTIC_LEFT => 0,
        0 => 1,
        _ => 2,
    }
}

pub(super) fn normalize_sp_role_key(key: &str) -> &str {
    if let Some(rest) = key.strip_prefix("back") {
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit() {
            return "back";
        }
    }
    if let Some(rest) = key.strip_prefix('m') {
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit() {
            return "m";
        }
    }
    key
}

pub(super) fn version_at_least(version: &str, min_major: u32, min_minor: u32, min_patch: u32) -> bool {
    let mut parts = version.trim().split('.').map(|s| s.parse::<u32>().unwrap_or(0));
    let maj = parts.next().unwrap_or(0);
    let min = parts.next().unwrap_or(0);
    let pat = parts.next().unwrap_or(0);
    (maj, min, pat) >= (min_major, min_minor, min_patch)
}

pub(super) fn value_to_id_string(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        other => Some(other.to_string()),
    }
}

pub(super) fn sp_corner_score(p: &Player) -> f32 {
    let a = |attr: Attr| p.attr(attr).unwrap_or(8.0);
    (a(Attr::Cor) * 1.6 + a(Attr::Cro) + a(Attr::Tec) * 0.5) / 3.1
}

pub(super) fn sp_fk_direct_score(p: &Player) -> f32 {
    let a = |attr: Attr| p.attr(attr).unwrap_or(8.0);
    (a(Attr::Fre) * 1.7 + a(Attr::Tec) + a(Attr::Lon) * 0.6 + a(Attr::Cmp) * 0.3) / 3.6
}

pub(super) const NAME_PARTICLES: &[&str] = &[
    "de", "da", "das", "do", "dos", "di", "del", "della", "van", "von", "der", "den", "ten", "ter",
    "le", "la", "du", "mac", "al", "el", "bin", "st.",
];

pub(super) fn is_name_suffix(word: &str) -> bool {
    matches!(
        word.to_lowercase().as_str(),
        "junior" | "júnior" | "jr" | "jr." | "filho" | "neto" | "sobrinho" | "ii" | "iii"
    )
}

pub(super) fn short_name(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    if words.is_empty() {
        return "—".to_string();
    }
    if words.len() == 1 {
        return words[0].to_string();
    }
    let mut i = words.len() - 1;
    if i > 1 && is_name_suffix(words[i]) {
        i -= 1;
    }
    while i > 0 && NAME_PARTICLES.contains(&words[i - 1].to_lowercase().as_str()) {
        i -= 1;
    }
    words[i..].join(" ")
}

