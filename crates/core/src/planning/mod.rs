//! Planning engine (Module C): Tactic Generator, Match-State Game Plans, and Scouting DB.

pub mod gameplans;
pub mod generator;
pub mod instructions;
pub mod league;
pub mod match_plan;
pub mod moneyball;
pub mod opponent_variants;
pub mod pvi;
pub mod release_clause;
pub mod sale_offers;
pub mod sale_plan;
pub mod scout_similar;
pub mod sell_peak;
pub mod scouting;
pub mod signings;
pub mod snapshots;
mod tested_xi;
pub mod training;

pub use gameplans::{game_intent, game_plan, scenario_meta};
pub use generator::{
    changed_familiarity_areas, depth_chart, filter_generator_pool, filter_generator_squad,
    form_depth, formation_pairs, generate_tactic, pair_cost, tactic_change_note, weak_spots,
    FilteredSquad, FormationPair,
};
mod far_post;
pub use tested_xi::short_of_sharpness;
pub use instructions::{generate_tis, generate_tis_with_league, GeneratedTis};
pub use league::{compute_league_context, parse_save_league};
pub use moneyball::{moneyball_profile, ArchetypeBadge, MoneyballProfile, MoneyballSlice, MIN_SAMPLE_MINS};
pub use pvi::{squad_pvi, PviEntry, PviTier};
pub use release_clause::{
    applicable_clause, apply_release_clauses, clause_within_value, my_club_nation,
};
pub use scouting::{
    best_gain, best_roles, enrich_from_scout, game_date_from_info, id_counts, infer_game_date,
    join_likelihood, merge_live_players_into_scout_db, months_until, pa_range, parse_nations,
    parse_save_squad, parse_scout_db, parse_scout_sync, reach_likelihood, reach_likelihood_player,
    scout_filter, scout_presets, split_csv_line, JOIN_INTERESTED, SCOUT_COLUMNS,
};
pub use scout_similar::{similar_players, Similar};
pub use match_plan::TiSection;
pub use opponent_variants::{
    opponent_formations, opponent_tweaks, opponent_variants, OpponentFormation, OpponentTweak,
    OpponentVariant,
};
pub use sale_offers::{
    parse_sale_offers, sale_plan, sell_on_state, track_sell_ons, OfferReview, OfferVerdict, SalePlan,
    SellOnState,
};
pub use sale_plan::{Buyer, SaleAdvice, SaleEntry, SaleReason};
pub use sell_peak::{sell_signal, PeakKind, SellLevel, SellReason, SellSignal};
pub use signings::{
    build_signings, parse_club_budget, Signing, SigningsPackage, SigningsRequest, SLOT_CAP,
};
pub use snapshots::{growth, stable_id, Growth, ScoutBaseline, ScoutSnapshot};
pub use training::{
    additional_focus, area_key_to_session_id, build_calendar_week_edits, build_mentoring,
    oop_role_to_training_id, optimize_coach_assignments, optimize_training, suggest_friendly_days,
    training_session, ADDITIONAL_FOCUSES, TRAINING_SESSIONS,
};


#[cfg(test)]
mod tests;
