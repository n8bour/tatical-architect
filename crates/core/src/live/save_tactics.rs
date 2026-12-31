//! The first team's tactics, as `fmsave_export.py` writes them from the save. The save stores
//! positions and roles as the same bits the bridge uses. Team and player instructions are not
//! decoded, so they stay empty.

use super::FmbIds;
use crate::data::{default_role, roles_for, slot_info, FORMATIONS};
use crate::types::{Formation, Mentality, Phase, Player, SlotAssignment, Tactic};
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct RawTactic {
    pub(super) name: String,
    /// 1-based, as FM counts.
    pub(super) mentality: usize,
    pub(super) selected: bool,
    pub(super) slots: Vec<RawSlot>,
}

#[derive(Deserialize)]
pub(super) struct RawSlot {
    pub(super) ip: u64,
    pub(super) ip_role: u64,
    pub(super) oop: u64,
    pub(super) oop_role: u64,
    /// Save-internal `fmsave` player `uid` (`selections.player_uid`).
    pub(super) player: Option<i64>,
    /// FM database `unique_id` matching bridge / CSV squads when `p.uid` is absent.
    #[serde(default)]
    pub(super) player_unique_id: Option<i64>,
}

#[derive(Debug, Default)]
pub struct SaveTactics {
    /// In FM's order.
    pub tactics: Vec<Tactic>,
    /// Index in `tactics` of the one selected in FM, unless it was skipped.
    pub selected: Option<usize>,
    /// Names of the tactics whose shape the app does not have.
    pub skipped: Vec<String>,
    /// Roles the app has no FM id for, replaced by the position's default role.
    pub unknown_roles: usize,
}

/// Parses the exporter's JSON. Text that is not a tactic list (an older export) gives none.
pub fn parse_save_tactics(text: &str, squad: &[Player]) -> SaveTactics {
    let raw: Vec<RawTactic> = serde_json::from_str(text).unwrap_or_default();
    let mut out = SaveTactics::default();
    for r in &raw {
        match to_tactic(r, squad, &mut out.unknown_roles) {
            Some(t) => {
                if r.selected {
                    out.selected = Some(out.tactics.len());
                }
                out.tactics.push(t);
            }
            None => out.skipped.push(r.name.clone()),
        }
    }
    out
}

/// `None` when the app does not have the shape. Slots keep their order.
pub(super) fn to_tactic(r: &RawTactic, squad: &[Player], unknown_roles: &mut usize) -> Option<Tactic> {
    let ip_form = formation_of(r.slots.iter().map(|s| s.ip))?;
    let oop_form = formation_of(r.slots.iter().map(|s| s.oop))?;
    let mut role = |form, code, phase, bits| {
        role_id(form, code, phase, bits).unwrap_or_else(|| {
            *unknown_roles += 1;
            default_role(crate::data::group_of(code), phase)
        })
    };
    let slots = r
        .slots
        .iter()
        .map(|s| {
            let ip_code = code_of(ip_form, s.ip)?;
            let oop_code = code_of(oop_form, s.oop)?;
            Some(SlotAssignment {
                ip_code: ip_code.to_string(),
                oop_code: oop_code.to_string(),
                ip: role(ip_form, ip_code, Phase::Ip, s.ip_role).to_string(),
                oop: role(oop_form, oop_code, Phase::Oop, s.oop_role).to_string(),
                pid: player_id(squad, s.player, s.player_unique_id),
                pis: Vec::new(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Tactic {
        name: r.name.clone(),
        ment: Mentality::from_index(r.mentality.checked_sub(1)?)?,
        ip_form: ip_form.name.to_string(),
        oop_form: oop_form.name.to_string(),
        slots,
        source: Tactic::SAVE_SOURCE.to_string(),
        ..Default::default()
    })
}

/// The app formation with exactly these positions.
fn formation_of(positions: impl Iterator<Item = u64>) -> Option<&'static Formation> {
    let bits: Vec<u64> = positions.collect();
    FORMATIONS.iter().find(|f| {
        bits.len() == f.slots.len()
            && f.slots
                .iter()
                .all(|z| FmbIds::ip_bits(z.code).is_some_and(|b| bits.contains(&b)))
    })
}

fn code_of(form: &'static Formation, bits: u64) -> Option<&'static str> {
    let slot = form.slots.iter().find(|z| FmbIds::ip_bits(z.code) == Some(bits))?;
    Some(slot.code)
}

/// FM reuses role bits between positions and phases, so only roles valid in the slot count.
fn role_id(form: &Formation, code: &str, phase: Phase, bits: u64) -> Option<&'static str> {
    let slot = slot_info(form.name, code)?;
    roles_for(slot.group, phase, Some(code), slot.wide_cb)
        .into_iter()
        .find(|r| FmbIds::role_bits(r.id) == Some(bits))
        .map(|r| r.id)
}

fn player_id(squad: &[Player], uid: Option<i64>, unique_id: Option<i64>) -> Option<String> {
    if let Some(u) = uid {
        let u_str = u.to_string();
        if let Some(p) = squad.iter().find(|p| p.uid.as_deref() == Some(u_str.as_str())) {
            return Some(p.id.clone());
        }
    }
    if let Some(uq) = unique_id {
        let uq_str = uq.to_string();
        if let Some(p) = squad.iter().find(|p| {
            p.uniq.as_deref() == Some(uq_str.as_str())
                || p.meta.uid.as_deref() == Some(uq_str.as_str())
                || p.id.strip_prefix('u') == Some(uq_str.as_str())
        }) {
            return Some(p.id.clone());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{known_ti, reset_tis, set_ti};
    use crate::planning::game_plan;
    use crate::types::{FitMode, GameStateKind, Lang};

    /// An "Attacking 3-1-3-3 DM - Custom" from a real save. The centre-back and the right one swap
    /// places without the ball.
    const TACTIC_3133: &str = r#"[{"name":"3-1-3-3","mentality":6,"selected":true,"slots":[
        {"ip":1,"ip_role":4096,"oop":1,"oop_role":2,"player":77},
        {"ip":16,"ip_role":16777216,"oop":2097168,"oop_role":8,"player":null},
        {"ip":2097168,"ip_role":2,"oop":16,"oop_role":32,"player":null},
        {"ip":1048592,"ip_role":2,"oop":1048592,"oop_role":8,"player":null},
        {"ip":128,"ip_role":16,"oop":2097280,"oop_role":32768,"player":null},
        {"ip":256,"ip_role":128,"oop":32,"oop_role":8,"player":null},
        {"ip":1024,"ip_role":72057594037927936,"oop":1048704,"oop_role":32768,"player":null},
        {"ip":16384,"ip_role":2048,"oop":8192,"oop_role":1073741824,"player":null},
        {"ip":512,"ip_role":128,"oop":64,"oop_role":8,"player":null},
        {"ip":2113536,"ip_role":2147483648,"oop":2048,"oop_role":274877906944,"player":null},
        {"ip":1064960,"ip_role":2048,"oop":4096,"oop_role":274877906944,"player":null}]}]"#;

    #[test]
    fn a_saved_tactic_keeps_its_shapes_roles_and_players() {
        let keeper = Player { id: "k".into(), uid: Some("77".into()), ..Default::default() };
        let read = parse_save_tactics(TACTIC_3133, &[keeper]);
        assert_eq!((read.skipped.len(), read.unknown_roles), (0, 0));
        let t = &read.tactics[0];
        assert_eq!((t.ip_form.as_str(), t.oop_form.as_str()), ("3-4-3 DM", "5-2-3 WB"));
        assert_eq!(t.ment, Mentality::Attacking);
        assert_eq!(t.slots[0].pid.as_deref(), Some("k"));
        let slots: Vec<_> = t.slots.iter().map(|s| [&s.ip_code, &s.ip, &s.oop_code, &s.oop]).collect();
        assert_eq!(slots[1], ["DC", "bpcb", "DCR", "cb_oop"]);
        assert_eq!(slots[2], ["DCR", "cb_ip", "DC", "ccb"]);
        assert_eq!(slots[5], ["MR", "w_ip", "WBR", "wb_oop"]);
        assert_eq!(slots[6], ["MC", "chm", "DML", "dm_oop"]);
        assert_eq!(slots[9], ["STR", "chf", "AMR", "w_oop"]);
    }

    #[test]
    fn unread_instructions_are_never_taken_for_defaults() {
        let mut t = parse_save_tactics(TACTIC_3133, &[]).tactics.remove(0);
        assert_eq!(known_ti(&t, "tempo"), None);
        set_ti(&mut t, "tempo", 2);
        assert_eq!(known_ti(&t, "tempo"), Some(2));
        reset_tis(&mut t);
        assert_eq!(known_ti(&t, "passing"), Some(2));

        let plan = game_plan(&t, &[], GameStateKind::Chase, &[], FitMode::Pure, Lang::En);
        assert!(plan.tactic.is_from_save());
    }

    #[test]
    fn the_selected_tactic_need_not_be_the_first() {
        let (selected, _) = TACTIC_3133[1..].rsplit_once(']').unwrap();
        let other = selected.replace("\"selected\":true", "\"selected\":false");
        let read = parse_save_tactics(&format!("[{other},{selected}]"), &[]);
        assert_eq!((read.tactics.len(), read.selected), (2, Some(1)));
    }

    #[test]
    fn unknown_shapes_and_roles_are_reported() {
        let odd_shape = TACTIC_3133.replace("\"ip\":128,", "\"ip\":8192,");
        let read = parse_save_tactics(&odd_shape, &[]);
        assert!(read.tactics.is_empty());
        assert_eq!(read.skipped, ["3-1-3-3"]);
        assert_eq!(read.selected, None);

        let odd_role = TACTIC_3133.replace("\"ip_role\":4096", "\"ip_role\":12345");
        let read = parse_save_tactics(&odd_role, &[]);
        assert_eq!((read.tactics[0].slots[0].ip.as_str(), read.unknown_roles), ("gk_ip", 1));
    }

    #[test]
    fn links_players_via_player_unique_id_when_uid_absent() {
        let json = TACTIC_3133.replace("\"player\":77", "\"player\":77,\"player_unique_id\":9001");
        let bridge_keeper = Player {
            id: "u9001".into(),
            uid: None,
            uniq: Some("9001".into()),
            ..Default::default()
        };
        let read = parse_save_tactics(&json, &[bridge_keeper]);
        assert_eq!(read.tactics[0].slots[0].pid.as_deref(), Some("u9001"));

        let csv_keeper = Player {
            id: "n:keeper".into(),
            uid: None,
            uniq: None,
            meta: crate::types::PlayerMeta {
                uid: Some("9001".into()),
                ..Default::default()
            },
            ..Default::default()
        };
        let read2 = parse_save_tactics(&json, &[csv_keeper]);
        assert_eq!(read2.tactics[0].slots[0].pid.as_deref(), Some("n:keeper"));
    }
}
