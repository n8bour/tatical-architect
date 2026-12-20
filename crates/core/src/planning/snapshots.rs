//! "Changes since": slim per-player readings of a save (`ScoutSnapshot`) and the growth of a
//! current player against an older reading (`ScoutBaseline`).
//!
//! The format is independent of the `ScoutDb` binary cache, so changing `ScoutPlayer` never
//! invalidates stored snapshots.

use crate::types::{ScoutDb, ScoutPlayer};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const SNAPSHOT_MAGIC: [u8; 4] = *b"TASS";
const SNAPSHOT_VERSION: u32 = 1;
const HEADER_LEN: usize = 8;

/// The numbers that are compared between two readings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotStats {
    pub ca: Option<u16>,
    pub pa: Option<u16>,
    pub value: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SnapshotPlayer {
    id: String,
    stats: SnapshotStats,
}

/// One reading of a save: the game date and every player's `SnapshotStats`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoutSnapshot {
    pub date: String,
    players: Vec<SnapshotPlayer>,
}

/// Change of a player between a baseline reading and the current one; a field is `None` when
/// either reading lacks the number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Growth {
    pub ca: Option<i32>,
    pub pa: Option<i32>,
    pub value: Option<i64>,
}

/// An older reading indexed by stable player id.
#[derive(Debug, Clone, Default)]
pub struct ScoutBaseline {
    pub date: String,
    stats: HashMap<String, SnapshotStats>,
}

/// Id that identifies a player across readings: `uniq`, else `uid`, else `id`.
pub fn stable_id(p: &ScoutPlayer) -> &str {
    p.uniq
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| p.uid.as_deref().filter(|s| !s.is_empty()))
        .unwrap_or(&p.id)
}

/// Growth of `p` since `baseline`; `None` when the player is not in the baseline.
pub fn growth(p: &ScoutPlayer, baseline: &ScoutBaseline) -> Option<Growth> {
    let old = baseline.stats.get(stable_id(p))?;
    let diff = |new: Option<u16>, old: Option<u16>| Some(i32::from(new?) - i32::from(old?));
    Some(Growth {
        ca: diff(p.ca, old.ca),
        pa: diff(p.pa, old.pa),
        value: p.value.zip(old.value).map(|(n, o)| n.saturating_sub(o)),
    })
}

impl ScoutSnapshot {
    /// Slim copy of `db`; `None` when the database has no game date to file it under.
    pub fn from_db(db: &ScoutDb) -> Option<Self> {
        let date = db.date.clone()?;
        let players = db
            .players
            .iter()
            .map(|p| SnapshotPlayer {
                id: stable_id(p).to_string(),
                stats: SnapshotStats {
                    ca: p.ca,
                    pa: p.pa,
                    value: p.value,
                },
            })
            .collect();
        Some(Self { date, players })
    }

    /// Versioned binary payload (magic, version, postcard body).
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        let body = postcard::to_stdvec(self).map_err(|e| format!("snapshot encode: {e}"))?;
        let mut out = Vec::with_capacity(HEADER_LEN + body.len());
        out.extend_from_slice(&SNAPSHOT_MAGIC);
        out.extend_from_slice(&SNAPSHOT_VERSION.to_le_bytes());
        out.extend_from_slice(&body);
        Ok(out)
    }

    /// Decodes a payload from `to_bytes`; any other content is an error.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let (head, body) = bytes
            .split_at_checked(HEADER_LEN)
            .ok_or("snapshot too short")?;
        if head[..4] != SNAPSHOT_MAGIC {
            return Err("not a snapshot".into());
        }
        if head[4..] != SNAPSHOT_VERSION.to_le_bytes() {
            return Err("unsupported snapshot version".into());
        }
        postcard::from_bytes(body).map_err(|e| format!("snapshot decode: {e}"))
    }
}

impl ScoutBaseline {
    pub fn new(snapshot: ScoutSnapshot) -> Self {
        let stats = snapshot
            .players
            .into_iter()
            .map(|p| (p.id, p.stats))
            .collect();
        Self {
            date: snapshot.date,
            stats,
        }
    }

    /// Change in value since this reading for the player filed under `id` (a `stable_id`);
    /// `None` when absent from the baseline or either value is unknown.
    pub fn value_change(&self, id: &str, value: Option<f64>) -> Option<i64> {
        let old = self.stats.get(id)?.value?;
        let cur = value.filter(|v| v.is_finite())?.round() as i64;
        Some(cur.saturating_sub(old))
    }
}
