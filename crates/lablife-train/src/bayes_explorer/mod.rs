mod batch_builder;
mod bgg;
pub mod canaries;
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

pub use canaries::{CanaryAlert, CanaryReport, MechanicActivationTotals, evaluate_canaries};
pub use runner::run_bayes_explore;
pub use types::BayesExploreCliConfig;
#[cfg(test)]
pub(crate) use types::ConvergencePoint;
