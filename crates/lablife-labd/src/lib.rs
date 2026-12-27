//! Local Axum research API daemon & `lablife dev` orchestrator serving `apps/lllab`
//! directly from Rust (`lablife-lab`, `lablife-audience`, `lablife-jury`).
#![forbid(unsafe_code)]

pub mod audience_api;
pub mod config;
pub mod error;
pub mod icon_api;
pub mod jobs;
mod jobs_exec;
pub mod manifest;
pub mod overview;
pub mod router;
pub mod rules;
pub mod rules_keys;
pub mod rules_synth;
pub mod solo;
pub mod solo_overlay;
mod solo_overlay_types;

pub use config::LabdConfig;
pub use error::{LabdError, LabdResult};
pub use router::{LabdState, build_router};

static PQ_TLS_PROVIDER_INIT: std::sync::Once = std::sync::Once::new();

/// Installs the hybrid post-quantum `aws-lc-rs` `rustls` crypto provider (`X25519MLKEM768`)
/// once per process before any outbound `reqwest` HTTPS calls (e.g. jury jobs or tests).
pub fn ensure_pq_tls_provider() {
    PQ_TLS_PROVIDER_INIT.call_once(|| {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    });
}
