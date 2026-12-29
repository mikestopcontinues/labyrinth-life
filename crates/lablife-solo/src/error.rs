use crate::types::SoloAction;
use thiserror::Error;

/// Typed domain errors for 1P Solo configuration validation, setup, and action execution.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SoloError {
    #[error("{0}")]
    InvalidConfig(String),

    #[error("{0}")]
    InvalidSeed(&'static str),

    #[error("shuffled playable pool exhausted during {context}")]
    SetupPoolExhausted { context: &'static str },

    #[error("{0}")]
    InvalidSetupPosition(&'static str),

    #[error("game is already over")]
    GameOver,

    #[error("{0}")]
    InvalidPhase(&'static str),

    #[error("card not in hand")]
    CardNotInHand,

    #[error("selected power is not live")]
    PowerNotLive,

    #[error("unexpected action in ResolvePower: {action:?}")]
    UnexpectedResolvePowerAction { action: SoloAction },

    #[error("illegal action in current state: {action:?}")]
    IllegalAction { action: SoloAction },

    #[error("invalid solo replay: {0}")]
    InvalidReplay(String),
}

impl From<SoloError> for String {
    fn from(err: SoloError) -> Self {
        err.to_string()
    }
}
