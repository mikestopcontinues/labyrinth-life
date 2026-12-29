use crate::io::GpuLeaseRecord;
use thiserror::Error;

/// Typed errors across `lablife-store` atomic I/O, signal handling, and SQLite WAL stores.
#[derive(Debug, Error)]
pub enum StoreError {
    #[error("I/O error ({op}) at {path}: {source}")]
    Io {
        op: &'static str,
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("JSON serialization/deserialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("SQLite error: {0}")]
    Sqlx(#[from] sqlx::Error),

    #[error("validation error: {0}")]
    Validation(String),

    #[error("missing required data: {0}")]
    MissingData(String),

    #[error("invalid stored data: {0}")]
    InvalidData(String),

    #[error("shutdown signal handler error: {0}")]
    Signal(String),

    #[error("atomic write callback failed at {path}: {detail}")]
    WriteCallback { path: String, detail: String },

    #[error(
        "Metal GPU lease at {path} is already held by `{}` (pid {}, command `{}`, started {} on {})",
        holder.owner,
        holder.pid,
        holder.command,
        holder.started_at,
        holder.host
    )]
    GpuBusy {
        path: String,
        holder: Box<GpuLeaseRecord>,
    },
}

pub type StoreResult<T> = Result<T, StoreError>;

impl StoreError {
    #[must_use]
    pub fn io(op: &'static str, path: &std::path::Path, source: std::io::Error) -> Self {
        Self::Io {
            op,
            path: path.display().to_string(),
            source,
        }
    }
}
