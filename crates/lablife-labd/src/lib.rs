//! Local Axum research API daemon & `lablife dev` orchestrator serving `apps/lllab`
//! directly from Rust (`lablife-store`, `lablife-lab`, `lablife-audience`, `lablife-jury`).
#![forbid(unsafe_code)]

pub mod api;
pub mod cache;
pub mod config;
pub mod error;
pub mod jobs;
pub mod manifest;
pub mod option_perf;
pub mod router;
pub mod rules;
pub mod solo;

pub use config::LabdConfig;
pub use error::{LabdError, LabdResult};
pub use router::{LabdState, build_router};
