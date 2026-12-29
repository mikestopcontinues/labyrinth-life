use thiserror::Error;

/// Typed, fail-loud errors across CQR v3 validation, axis decoding, and audience scoring.
#[derive(Debug, Error)]
pub enum AudienceError {
    #[error("failed to read CQR model at {path}: {source}")]
    ModelIo {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to parse CQR v3 model JSON: {0}")]
    ModelParse(#[from] serde_json::Error),

    #[error("expected CQR runtime model version 3, got {0}")]
    InvalidVersion(u32),

    #[error("CQR v3 parameter `{name}` must be finite, got {value}")]
    NonFiniteParameter { name: &'static str, value: f64 },

    #[error("CQR v3 featureSpecHash mismatch: model has `{actual}`, expected `{expected}`")]
    FeatureSpecHashMismatch { actual: String, expected: String },

    #[error("CQR v3 dimension mismatch in {field}: got {actual}, expected {expected}")]
    DimensionMismatch {
        field: &'static str,
        actual: usize,
        expected: usize,
    },

    #[error(
        "CQR v3 feature name mismatch at column {index}: got `{actual}`, expected `{expected}`"
    )]
    FeatureNameMismatch {
        index: usize,
        actual: String,
        expected: &'static str,
    },

    #[error("CQR v3 monotonicity violation on `{feature}` (sign {sign}): {detail}")]
    MonotonicityViolation {
        feature: String,
        sign: i8,
        detail: String,
    },

    #[error("CQR v3 invalid GBDT structure in `{label}`: {detail}")]
    InvalidGbdtStructure { label: String, detail: String },

    #[error("invalid `{axis}` axis value: `{value}`")]
    InvalidAxisValue { axis: &'static str, value: String },

    #[error("invalid ruleset axis combination: {0}")]
    InvalidAxisCombination(String),

    #[error("invalid training or evaluation input: {0}")]
    InvalidInput(String),
}

pub type AudienceResult<T> = Result<T, AudienceError>;
