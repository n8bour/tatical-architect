//! Reusable GPUI components and 4 custom 2D `canvas()` renderers.
//!
//! Widgets here (`synergy_map`, `setpieces_diagram`, `suitability_bar`, `attr_chip`, the
//! FM-style player `profile` overlay, etc.) are shared across the screens in `views/`.

pub mod common;
pub mod coverage_map;
pub mod pitch_animated;
pub mod pitch_interactive;
pub mod setpieces_diagram;
pub mod synergy_map;
pub mod profile;
