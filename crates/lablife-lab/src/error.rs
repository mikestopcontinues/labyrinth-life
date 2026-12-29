use thiserror::Error;

/// Typed errors returned by the pure, synchronous, zero-I/O `lablife-lab` surrogate crate.
#[derive(Debug, Error)]
pub enum LabError {
    #[error("invalid surrogate blob: {0}")]
    InvalidBlob(String),

    #[error(
        "surrogate model `{metric}` (players={players}) dim {model_dim} does not match feature_plan.dim {expected_dim}"
    )]
    DimensionMismatch {
        metric: String,
        players: i32,
        model_dim: usize,
        expected_dim: usize,
    },

    #[error("invalid factor space: {0}")]
    InvalidFactorSpace(String),

    #[error("fail-loud CQR v3 evaluation inside OnDemandSurrogateEngine: {0}")]
    Audience(#[from] lablife_audience::AudienceError),
}

pub type LabResult<T> = Result<T, LabError>;
