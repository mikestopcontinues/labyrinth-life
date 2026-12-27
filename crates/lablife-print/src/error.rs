use thiserror::Error;

/// Typed errors for maze generation, print SVG rendering, PNG rasterization, and TGC shipping.
#[derive(Debug, Error)]
pub enum PrintError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("HTTP request error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("TGC API error ({status}): {detail}")]
    TgcApi { status: u16, detail: String },

    #[error("maze solver failed: {0}")]
    MazeSolver(String),

    #[error("PNG encoding/rasterization error: {0}")]
    Raster(String),

    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
}

pub type PrintResult<T> = Result<T, PrintError>;
