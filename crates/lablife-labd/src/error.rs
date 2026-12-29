use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use thiserror::Error;

/// Typed HTTP/service errors returned by `lablife-labd` handlers.
#[derive(Debug, Error)]
pub enum LabdError {
    #[error("bad request: {0}")]
    BadRequest(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("conflict: {0}")]
    Conflict(String),

    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("SQLite error: {0}")]
    Sqlx(#[from] sqlx::Error),

    #[error("internal error: {0}")]
    Internal(#[from] anyhow::Error),
}

pub type LabdResult<T> = Result<T, LabdError>;

impl From<lablife_store::StoreError> for LabdError {
    fn from(err: lablife_store::StoreError) -> Self {
        match err {
            lablife_store::StoreError::Io { path, source, .. } => Self::Io { path, source },
            lablife_store::StoreError::Json(source) => Self::Json(source),
            lablife_store::StoreError::Sqlx(source) => Self::Sqlx(source),
            other @ (lablife_store::StoreError::Validation(_)
            | lablife_store::StoreError::MissingData(_)
            | lablife_store::StoreError::InvalidData(_)
            | lablife_store::StoreError::Signal(_)
            | lablife_store::StoreError::WriteCallback { .. }
            | lablife_store::StoreError::GpuBusy { .. }) => {
                Self::Internal(anyhow::anyhow!("{other}"))
            }
        }
    }
}

impl IntoResponse for LabdError {
    fn into_response(self) -> Response {
        let status = match &self {
            Self::BadRequest(_) => StatusCode::BAD_REQUEST,
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::Conflict(_) => StatusCode::CONFLICT,
            Self::Io { .. } | Self::Json(_) | Self::Sqlx(_) | Self::Internal(_) => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        let body = json!({ "error": self.to_string() });
        (status, Json(body)).into_response()
    }
}
