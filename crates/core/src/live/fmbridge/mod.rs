//! Tactical Bible Bridge — FM27 live bridge protocol client (`127.0.0.1:27029`).
//!
//! ALL FM27-specific numeric IDs live in [`FmbIds`] (`ids.rs`): after an FM27 patch
//! this is the only module to re-check. Capture new IDs with the plugin's
//! `EVENTS` / `RECORD` commands (do the action by hand in FM, then read what FM sent).

mod ids;
mod live_tactic;
mod protocol;
mod scouting;
mod setpieces;
mod tactic;
mod training;

pub use ids::{FmbIds, TacticPiSpec, TacticRoleSpec, TacticTiRead, TacticTiSpec};
pub use live_tactic::LiveTactic;
pub use protocol::{
    calendar_week_schedule_record, core_record, dyn_bool, dyn_entry, dyn_num, dyn_ref, dyn_str,
    load_addon_schedule_record, move_record, pi_press_record, player_person_id, set_role_record,
    synthesize_fmf_file_entry, ApplyTacticOptions, FmbClient, LiveTrainingWeek,
};
use protocol::*;

#[cfg(test)]
mod tests;
