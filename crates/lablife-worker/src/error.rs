use lablife_core::ReplayValidationError;
use lablife_solo::SoloError;
use thiserror::Error;

pub type WorkerResult<T> = Result<T, WorkerError>;

#[derive(Debug, Error)]
pub enum WorkerError {
    #[error("bad request: {0}")]
    BadRequest(String),
    #[error("unauthorized: {0}")]
    Unauthorized(String),
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("method not allowed: {0}")]
    MethodNotAllowed(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("payload too large: {0}")]
    PayloadTooLarge(String),
    #[error("storage error: {0}")]
    Storage(String),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

impl WorkerError {
    #[must_use]
    pub const fn status_code(&self) -> u16 {
        match self {
            Self::BadRequest(_) => 400,
            Self::Unauthorized(_) => 401,
            Self::Forbidden(_) => 403,
            Self::NotFound(_) => 404,
            Self::MethodNotAllowed(_) => 405,
            Self::Conflict(_) => 409,
            Self::PayloadTooLarge(_) => 413,
            Self::Storage(_) | Self::Serialization(_) => 500,
        }
    }
}

impl From<ReplayValidationError> for WorkerError {
    fn from(err: ReplayValidationError) -> Self {
        match err {
            ReplayValidationError::PayloadTooLarge { .. } => Self::PayloadTooLarge(err.to_string()),
            ReplayValidationError::Serialization(e) => Self::Serialization(e),
            ReplayValidationError::InvalidJson(_)
            | ReplayValidationError::InvalidSeed(_)
            | ReplayValidationError::InvalidRuleset(_)
            | ReplayValidationError::InvalidReplay(_) => Self::BadRequest(err.to_string()),
        }
    }
}

impl From<SoloError> for WorkerError {
    fn from(err: SoloError) -> Self {
        Self::BadRequest(err.to_string())
    }
}
