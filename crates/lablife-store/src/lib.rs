//! Shared crash-safe I/O, provenance, shutdown, and SQLite WAL storage layer for
//! Labyrinth Life multiplayer sweeps (`mp`), solo sweeps (`solo`), and runtime tools (`io`).
//!
//! Zero `lablife-audience`, zero `lablife-lab`, zero `reqwest`/`rustls`, zero `burn`.
#![forbid(unsafe_code)]

pub mod error;
pub mod io;
pub mod mp;
pub mod solo;

pub use error::{StoreError, StoreResult};
pub use io::{
    DEFAULT_GPU_LOCK_FILENAME, GpuLease, GpuLeaseRecord, RunMetadata, ShutdownGuard,
    atomic_write_bytes, atomic_write_json, atomic_write_with_tmp, default_gpu_lock_path,
    init_tracing, inspect_gpu_lease, is_pid_alive_os, open_sqlite_read_only,
    resolve_default_data_dir, spawn_shutdown_signal_listener, unique_sibling_tmp_path,
    wal_checkpoint_truncate, write_json_atomic,
};
pub use mp::{
    IN_CLAUSE_CHUNK_SIZE, MP_SWEEP_SCHEMA_META_KEY, MP_SWEEP_SCHEMA_VERSION, MpTargetCurveRecord,
    PublishSummary, SqliteConfigRow, SqliteConfigSummaryRow, SqliteSurrogateRow,
    SqliteTargetCurveRow, StoredSurrogateModel, SweepSqliteReader, SweepSqliteWriter,
};
pub use solo::{
    SoloAblationRow, SoloConfigRow, SoloDatasetConfigRow, SoloDatasetEvalRow, SoloDatasetSnapshot,
    SoloEvalRow, SoloRunRow, SoloScoreRow, SoloSqliteReader, SoloSqliteWriter, SoloSummaryRow,
    SoloWaveArchRow, SoloWaveEvalRow, SoloWaveSnapshot, validate_solo_ablation_finite,
    validate_solo_eval_finite, validate_solo_score_finite, validate_solo_snapshot_finite,
};
