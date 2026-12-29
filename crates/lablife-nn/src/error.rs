use thiserror::Error;

/// Typed errors for neural weight serialization, envelope validation, and SWA operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum NnError {
    #[error("buffer too short: need {needed} bytes, have {available}")]
    ShortBuffer { needed: usize, available: usize },

    #[error("invalid binary magic: expected {expected}, got {got:?}")]
    InvalidMagic {
        expected: &'static str,
        got: [u8; 4],
    },

    #[error("unsupported {format} schema version {found} (supported: {expected})")]
    UnsupportedVersion {
        format: &'static str,
        found: u32,
        expected: u32,
    },

    #[error("unknown model family id {0}")]
    UnknownFamily(u32),

    #[error("model family mismatch: expected {expected}, got {found}")]
    FamilyMismatch {
        expected: &'static str,
        found: &'static str,
    },

    #[error("encoder schema hash mismatch: file has 0x{found:016x}, expected 0x{expected:016x}")]
    EncoderHashMismatch { expected: u64, found: u64 },

    #[error("dimension mismatch for {context}: expected {expected}, got {found}")]
    DimensionMismatch {
        context: String,
        expected: String,
        found: String,
    },

    #[error("invalid LayerNorm eps: {0}")]
    InvalidLayerNormEps(String),

    #[error("invalid non-finite/non-positive eps {eps} in {layer}")]
    InvalidLayerNormEpsInLayer { layer: String, eps: String },

    #[error("non-finite or f16-overflow weight {value} in {layer}.w_t[{index}]")]
    InvalidWeightF16 {
        layer: String,
        index: usize,
        value: String,
    },

    #[error("non-finite {param} {value} in {layer}.{param}[{index}]")]
    NonFiniteParam {
        layer: String,
        param: &'static str,
        index: usize,
        value: String,
    },

    #[error("non-finite weight value in {0}")]
    NonFiniteValue(&'static str),

    #[error("integer overflow computing size for {0}")]
    Overflow(&'static str),

    #[error("unexpected trailing bytes in binary payload: {0} remaining")]
    TrailingBytes(usize),

    #[error("cannot compute SWA average over empty slice")]
    EmptyAverage,
}

impl From<NnError> for String {
    fn from(err: NnError) -> Self {
        err.to_string()
    }
}
