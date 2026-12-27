//! Local Axum research API daemon & `lablife dev` orchestrator serving `apps/lllab`
//! directly from Rust (`lablife-lab`, `lablife-audience`, `lablife-jury`).
#![forbid(unsafe_code)]

pub mod audience_api;
pub mod config;
pub mod error;
pub mod jobs;
pub mod manifest;
pub mod overview;
pub mod router;
pub mod rules;
pub mod rules_keys;
pub mod rules_synth;
pub mod solo;

pub use config::LabdConfig;
pub use error::{LabdError, LabdResult};
pub use router::{LabdState, build_router};
