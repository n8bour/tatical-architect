//! Shared domain, analysis, simulation, scouting, bridge, and persistence types
//! for `ta-core`.
//!
//! Designed to be:
//! - Zero-UI, pure `std` + `serde` + `serde_json` + `thiserror`.
//! - Serde-compatible with legacy `fm27tb.v1` localStorage and `.fm27tb.json` exports.
//! - Compact for 100k+ scouting databases (`ScoutPlayer` uses fixed arrays & bitmasks).

mod analysis;
mod bridge;
mod data_defs;
mod enums;
mod planning;
mod sim;
mod storage;
mod tactic;

pub use analysis::*;
pub use bridge::*;
pub use data_defs::*;
pub use enums::*;
pub use planning::*;
pub use sim::*;
pub use storage::*;
pub use tactic::*;

#[cfg(test)]
mod tests;
