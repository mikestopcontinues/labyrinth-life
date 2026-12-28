//! Zero-Burn, zero-`unsafe` research engine for Labyrinth Life:
//! - Universal `RunMetadata` provenance, structured `tracing`, and WAL checkpoint lifecycle
//! - `sqlx` SQLite WAL `SweepSqliteWriter` & read-only `SweepSqliteReader`
//! - Modular Bayesian surrogate, CSR sparse ridge, hierarchical pooling, CRN control variates,
//!   and mixed-radix `CartesianSpace`
//! - Self-describing `FeaturePlanSpec` on-demand surrogate + fail-loud CQR v3 evaluator.
#![forbid(unsafe_code)]

pub mod atomic_io;
pub mod on_demand;
pub mod provenance;
pub mod row;
pub mod store;
pub mod surrogate;

pub use atomic_io::{
    atomic_write_bytes, atomic_write_json, atomic_write_with_tmp, unique_sibling_tmp_path,
};

pub use on_demand::{
    OnDemandCellPrediction, OnDemandEvaluation, OnDemandSurrogateEngine,
};
pub use provenance::{
    RunMetadata, init_tracing, spawn_shutdown_signal_listener, wal_checkpoint_truncate,
};
pub use row::{
    CellOutput, CellUncertaintySummary, LabRow, block_size_for_players, dup_deal_len_for_players,
};
pub use store::{
    PublishSummary, SqliteConfigRow, SqliteSurrogateRow, SqliteTargetCurveRow,
    SweepSqliteReader, SweepSqliteWriter, open_sqlite_read_only,
};
