//! Domain HTTP endpoint builders for Overview, Audience Calibration, Role Studio & Deck Health,
//! Human Role Rater & PPI++ Summary, Icon Studio, and Sweep / Priority Queue.

pub mod audience;
pub(crate) mod convergence;
pub mod deck_tiles;
pub mod icon;
pub mod overview;
pub mod rater;
mod rater_consensus;
pub mod rater_stats;
pub mod role_health;
pub mod role_stems;
pub mod sweep;
