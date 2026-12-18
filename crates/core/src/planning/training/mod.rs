//! FM27 Training Optimizer: verified FM27 session/focus/OOP role constants and
//! pure-Rust planners for weekly schedules, rest/intensity rules, individual training,
//! mentoring groups, live calendar edits, coach assignments, friendlies, and season plans.

mod calendar;
mod constants;
mod optimizer;
mod season;

pub use calendar::*;
pub use constants::*;
pub use optimizer::*;
pub use season::*;

#[cfg(test)]
mod tests;
