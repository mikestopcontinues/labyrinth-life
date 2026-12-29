use lablife_nn::NnError;
use lablife_solo::SoloError;
use thiserror::Error;

/// Typed errors for 1P Solo neural weight I/O, SWA averaging, search advancement, and evaluation.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SoloAiError {
    #[error(transparent)]
    Nn(#[from] NnError),

    #[error(transparent)]
    Solo(#[from] SoloError),

    #[error("cannot SWA average 0 nets")]
    EmptySwaBatch,

    #[error(
        "SoloFastNet res_block count mismatch in SWA average: expected {expected}, got {found}"
    )]
    ResBlockCountMismatch { expected: usize, found: usize },
}

impl From<SoloAiError> for String {
    fn from(err: SoloAiError) -> Self {
        err.to_string()
    }
}
