use lablife_nn::NnError;
use thiserror::Error;

/// Typed errors for multiplayer `FastNet` serialization, validation, and SWA operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AiError {
    #[error(transparent)]
    Nn(#[from] NnError),

    #[error("Invalid model weights header {got:?} (expected LLNN)")]
    InvalidWeightsHeader { got: [u8; 4] },

    #[error("cannot SWA average 0 FastNet checkpoints")]
    EmptySwaBatch,

    #[error("FastNet res_block count mismatch in SWA average: expected {expected}, got {found}")]
    ResBlockCountMismatch { expected: usize, found: usize },
}

impl From<AiError> for String {
    fn from(err: AiError) -> Self {
        err.to_string()
    }
}
