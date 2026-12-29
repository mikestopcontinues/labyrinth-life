use lablife_ai::AiError;
use lablife_core::{DeckPairError, ReplayError, ReplayValidationError, RulesetError};
use lablife_rules::types::EngineError;
use lablife_solo::SoloError;
use lablife_solo_ai::SoloAiError;
use thiserror::Error;
use wasm_bindgen::JsValue;

/// Typed error taxonomy for all internal `lablife-wasm` parsing, validation, session,
/// graph, deck, and model-loading helpers. Converted to `JsValue` strictly at
/// `#[wasm_bindgen]` FFI entrypoints.
#[derive(Debug, Error)]
pub enum WasmError {
    #[error("{0}")]
    Json(#[from] serde_json::Error),

    #[error("invalid wire replay JSON: {0}")]
    WireReplayJson(#[source] serde_json::Error),

    #[error("{0}")]
    Seed(&'static str),

    #[error("{0}")]
    Engine(#[from] EngineError),

    #[error("invalid ruleset: {0}")]
    Ruleset(#[from] RulesetError),

    #[error("{0}")]
    Replay(#[from] ReplayError),

    #[error("{0}")]
    ReplayValidation(#[from] ReplayValidationError),

    #[error("{0}")]
    Validation(String),

    #[error("{0}")]
    InvalidCoord(String),

    #[error("{0}")]
    InvalidPlaymat(String),

    #[error("{0}")]
    InvalidDifficulty(String),

    #[error("{0}")]
    AiUnavailable(&'static str),

    #[error("{0}")]
    Deck(#[from] DeckPairError),

    #[error("{0}")]
    Weights(#[from] AiError),

    #[error("{0}")]
    Solo(#[from] SoloError),

    #[error("{0}")]
    SoloWeights(#[from] SoloAiError),
}

pub type WasmResult<T> = Result<T, WasmError>;

impl From<WasmError> for JsValue {
    fn from(err: WasmError) -> Self {
        Self::from_str(&err.to_string())
    }
}
