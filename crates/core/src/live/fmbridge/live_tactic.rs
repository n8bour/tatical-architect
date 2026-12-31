//! Reads FM's active tactic with its team and player instructions. Read-only (`TREE`, plugin >= 0.4.4).

use super::*;
use crate::data::{has_player_instruction, ti_by_key};
use crate::live::save_tactics::{to_tactic, RawSlot, RawTactic};
use crate::types::{BridgeContext, BridgeError, BridgeTransport, Player, Tactic};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The tactic active in FM, and what the app could not take over from it.
#[derive(Debug, Clone)]
pub struct LiveTactic {
    pub tactic: Tactic,
    /// Instructions set in FM that the app has no option for.
    pub not_in_app: BTreeSet<String>,
    /// Roles the app has no FM id for, replaced by the position's default role.
    pub unknown_roles: usize,
    /// Picked players who are not in the app's squad.
    pub unknown_players: usize,
}

/// Player instructions set by the user, by FM slot. The ones a role brings are left out.
type SlotInstructions = HashMap<i32, Vec<&'static str>>;

struct TeamSettings {
    name: String,
    /// 1-based, as FM counts.
    mentality: usize,
    ti: BTreeMap<String, usize>,
    /// Instructions whose value the app has no option for. They are left out of `ti`.
    not_in_app: BTreeSet<String>,
}

impl<T: BridgeTransport> FmbClient<T> {
    pub fn read_active_tactic(&mut self, squad: &[Player]) -> Result<LiveTactic, BridgeError> {
        let c = self.context()?;
        let slots = self.read_tactic_slots(c)?;
        let picked: HashMap<i32, i64> = self
            .read_tactic(c)?
            .slots
            .iter()
            .filter(|s| s.person != 0)
            .map(|s| (s.index, s.person))
            .collect();
        let uids = self.read_person_uid_map(picked.values().copied().collect())?;
        let player_ids: HashMap<i64, &str> = squad
            .iter()
            .filter_map(|p| Some((player_person_id(p, &uids)?, p.id.as_str())))
            .collect();
        let TeamSettings { name, mentality, ti, mut not_in_app } = self.read_team_settings(c)?;
        let raw = RawTactic {
            name,
            mentality,
            selected: true,
            slots: slots
                .iter()
                .map(|s| RawSlot {
                    ip: s.ip,
                    ip_role: s.ip_role.unwrap_or(0),
                    oop: s.oop,
                    oop_role: s.oop_role.unwrap_or(0),
                    player: None,
                    player_unique_id: None,
                })
                .collect(),
        };
        let mut unknown_roles = 0;
        let mut tactic = to_tactic(&raw, squad, &mut unknown_roles).ok_or_else(|| {
            let why = self.l(
                "A app não tem a formação da tática activa no FM:",
                "The app doesn't have the shape of FM's active tactic:",
            );
            BridgeError::State(format!("{why} {}", raw.name))
        })?;
        tactic.source = Tactic::LIVE_SOURCE.to_string();
        tactic.ti = ti;

        let ids: Vec<i32> = slots.iter().map(|s| s.slot).collect();
        let mut set = self.read_player_instructions(c, &ids)?;
        for (assignment, id) in tactic.slots.iter_mut().zip(&ids) {
            let player = picked.get(id).and_then(|person| player_ids.get(person));
            assignment.pid = player.map(|p| p.to_string());
            let (known, unknown): (Vec<_>, Vec<_>) = set
                .remove(id)
                .unwrap_or_default()
                .into_iter()
                .partition(|pi| has_player_instruction(pi));
            assignment.pis = known.into_iter().map(String::from).collect();
            not_in_app.extend(unknown.into_iter().map(String::from));
        }
        let in_squad = tactic.slots.iter().filter(|s| s.pid.is_some()).count();
        Ok(LiveTactic { tactic, not_in_app, unknown_roles, unknown_players: picked.len() - in_squad })
    }

    fn read_team_settings(&mut self, c: BridgeContext) -> Result<TeamSettings, BridgeError> {
        let mut read = vec!["tactic.Name".to_string(), "tactic.Mentality".to_string()];
        read.extend(FmbIds::TACTIC_TI_READS.iter().map(|r| format!("tactic.{}", r.prop)));
        let node = json!({ "set": [tactic_context(c)], "bind": [], "read": read });
        let values = self.tree(&[node])?.pop().flatten();
        let value = |i: usize| values.as_ref().and_then(|v| v.get(i));
        let mentality = Self::num_i64(value(1)).and_then(|m| usize::try_from(m).ok());
        let Some(mentality) = mentality else {
            return Err(self.instructions_not_read());
        };

        let mut ti = BTreeMap::new();
        let mut not_in_app = BTreeSet::new();
        for (i, spec) in FmbIds::TACTIC_TI_READS.iter().enumerate() {
            let code = Self::num_i64(value(i + 2)).ok_or_else(|| self.instructions_not_read())?;
            match spec.options.iter().find(|(fm, _)| *fm == code) {
                Some(&(_, option)) => {
                    ti.insert(spec.key.to_string(), option);
                }
                None => not_in_app.extend(ti_by_key(spec.key).map(|d| d.name.to_string())),
            }
        }
        Ok(TeamSettings { name: Self::text(value(0)), mentality, ti, not_in_app })
    }

    pub(super) fn read_player_instructions(
        &mut self,
        c: BridgeContext,
        slots: &[i32],
    ) -> Result<SlotInstructions, BridgeError> {
        let asked: Vec<(i32, i64)> = slots
            .iter()
            .flat_map(|&slot| (0..FmbIds::TACTIC_PI_CATEGORIES).map(move |category| (slot, category)))
            .collect();
        let nodes: Vec<Value> = asked
            .iter()
            .map(|&(slot, category)| player_instruction_node(c, slot, category))
            .collect();
        let mut out = SlotInstructions::new();
        for (&(slot, _), reply) in asked.iter().zip(self.tree(&nodes)?) {
            let value = |i: usize| reply.as_ref().and_then(|v| v.get(i));
            let (Some(id), Some(set)) = (Self::num_i64(value(0)), Self::bool_val(value(1))) else {
                return Err(self.instructions_not_read());
            };
            if set {
                let name = usize::try_from(id).ok().and_then(|i| FmbIds::TACTIC_PI_NAMES.get(i));
                out.entry(slot).or_default().push(name.copied().unwrap_or("?"));
            }
        }
        Ok(out)
    }

    fn instructions_not_read(&self) -> BridgeError {
        BridgeError::State(
            self.l(
                "O FM não devolveu as instruções da tática activa. Tenta outra vez.",
                "FM didn't return the active tactic's instructions. Try again.",
            )
            .to_string(),
        )
    }
}

/// Whether FM already has exactly these instructions on a slot. The ones the app does not have are
/// ignored, so they survive when nothing else changed.
pub(super) fn same_instructions(in_fm: Option<&Vec<&'static str>>, wanted: &[String]) -> bool {
    let in_fm: BTreeSet<&str> =
        in_fm.into_iter().flatten().copied().filter(|pi| has_player_instruction(pi)).collect();
    in_fm == wanted.iter().map(String::as_str).collect()
}

fn tactic_context(c: BridgeContext) -> Value {
    let pairs = [
        (FmbIds::PAIR_TYPE_KEY, FmbIds::PAIR_TYPE_TACTIC),
        (FmbIds::PAIR_SESSION_KEY, FmbIds::PAIR_SESSION_DEFAULT),
        (FmbIds::PAIR_TACTIC_FLAG_KEY, FmbIds::PAIR_TACTIC_FLAG_VAL),
        (FmbIds::KEY_PERSON_ID, c.team),
    ];
    json!(["tactic", { "type": "FM.UI.TeamTacticReference", "pairs": pairs }])
}

fn player_instruction_node(c: BridgeContext, slot: i32, category: i64) -> Value {
    let in_possession = !FmbIds::TACTIC_PI_OOP_CATEGORIES.contains(&category);
    json!({
        "set": [
            tactic_context(c),
            ["TeamSelectionIndex", ["SI.Core.DynamicNumber", slot.to_string()]],
            ["PlayerInstructionGroupID", ["SI.Core.DynamicNumber", category.to_string()]],
            ["InPossession", ["System.Boolean", if in_possession { "True" } else { "False" }]],
        ],
        "bind": [],
        "read": ["tactic.SelectedPlayerInstruction", "tactic.PlayerInstructionGroupIsTweaked"],
    })
}
