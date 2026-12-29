use thiserror::Error;

/// Typed errors across role/icon jury evaluation, provider HTTP/CLI calls, and file I/O.
#[derive(Debug, Error)]
pub enum JuryError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),

    #[cfg(feature = "http")]
    #[error("HTTP request error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("provider `{provider}` failed: {detail}")]
    ProviderFailed { provider: String, detail: String },

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("forbidden board-game rule blurb `{blurb}` leaked into prompt ({context})")]
    RuleBlurbLeak { blurb: String, context: String },

    #[error("audience calibration error: {0}")]
    Audience(#[from] lablife_audience::AudienceError),

    #[error("store error: {0}")]
    Store(#[from] lablife_store::StoreError),
}

pub type JuryResult<T> = Result<T, JuryError>;
