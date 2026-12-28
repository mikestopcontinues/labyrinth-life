//! Pure-Rust Streaming Rate-Shrunk Bayesian Explorer (`lablife-az bayes-explore`).
//!
//! Eliminates Node/TypeScript IPC and TS/Rust rule-mapping duplication:
//! - Reads and hot-reloads `sweep-config.json` (uncapped mixed-radix Cartesian space)
//! - Runs `BayesWorkerEngine` directly in-process on Metal GPU
//! - Fits Rayon-parallelized CSR sparse weighted ridge surrogates (22 AI metrics x 5 player counts + 23 audience metrics)
//! - Publishes atomic `sqlx` SQLite WAL snapshots to `mp-sweep.sqlite` alongside `loops.json` & `sweep-status.json`.

mod batch_builder;
mod bgg;
mod publisher;
mod runner;
mod snapshot_bgg;
mod snapshot_mc;
mod snapshot_meta;
mod snapshot_plan;
mod snapshot_pool;
mod snapshot_rows;
mod surrogate_fit;
mod target_opt;
mod types;

#[cfg(test)]
mod tests;

pub use runner::run_bayes_explore;
pub use types::BayesExploreCliConfig;
#[cfg_attr(not(test), allow(unused_imports))]
pub(crate) use types::ConvergencePoint;
