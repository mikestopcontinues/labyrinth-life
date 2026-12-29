//! Local Axum research API daemon & `lablife dev` orchestrator serving `apps/lllab`
//! directly from Rust (`lablife-store`, `lablife-lab`, `lablife-audience`, `lablife-jury`).
#![forbid(unsafe_code)]

pub mod audience_api;
pub mod cache;
mod cache_pool;
pub mod config;
pub mod error;
pub mod icon_api;
pub mod jobs;
mod jobs_exec;
pub mod manifest;
mod manifest_scan;
pub mod overview;
pub mod rater_api;
pub mod router;
pub mod rules;
mod rules_build;
mod rules_db;
pub mod rules_keys;
pub mod rules_model;
pub mod rules_synth;
mod rules_tuner;
pub mod solo;
pub mod solo_overlay;
mod solo_overlay_types;
mod solo_queries;
mod sweep_api;

pub use config::LabdConfig;
pub use error::{LabdError, LabdResult};
pub use router::{LabdState, build_router};
