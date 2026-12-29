//! Pure, synchronous, zero-I/O, zero-Burn, zero-`unsafe` research surrogate engine for
//! Labyrinth Life:
//! - Canonical per-cell telemetry row (`LabRow`, `CellUncertaintySummary`, `CellOutput`)
//! - Modular Bayesian surrogate, CSR sparse ridge, hierarchical pooling, CRN control variates,
//!   and mixed-radix `CartesianSpace`
//! - Self-describing `FeaturePlanSpec` on-demand surrogate + fail-loud CQR v3 evaluator.
#![forbid(unsafe_code)]

pub mod error;
pub mod on_demand;
pub mod row;
pub mod surrogate;

pub use error::{LabError, LabResult};
pub use on_demand::{
    LoadedSurrogateModel, OnDemandCellPrediction, OnDemandEvaluation, OnDemandSurrogateEngine,
};
pub use row::{
    CellOutput, CellUncertaintySummary, LabRow, block_size_for_players, dup_deal_len_for_players,
};
