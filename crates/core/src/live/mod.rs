//! Live FM27 bridge integration (`TacticalBibleBridge`, `127.0.0.1:27029`)
//! and 6-phase animated tactical pitch simulation model.

pub mod fmbridge;
mod save_tactics;
pub mod sim_model;

pub use fmbridge::{
    ApplyTacticOptions, FmbClient, FmbIds, LiveTactic, TacticPiSpec, TacticRoleSpec, TacticTiSpec,
};
pub use save_tactics::{parse_save_tactics, SaveTactics};
