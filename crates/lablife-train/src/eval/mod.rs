mod accumulator;
mod async_runner;
mod balance_lab;
mod bench_studies;
mod studies;
mod suite;
mod sync_runner;
mod tracker;
mod types;

#[cfg(test)]
mod tests;

pub use accumulator::ArenaMatchAccumulator;
pub use async_runner::{play_single_arena_game_async, play_single_arena_game_async_ex};
pub use balance_lab::{BalanceLabRow, run_balance_lab};
pub use bench_studies::{
    VariantFunRow, measure_network_health, run_perf_bench, run_search_diagnostics,
    run_variant_fun_harness,
};
pub use studies::{
    CapabilityStudyReport, HorizonPoint, MixedTableResult, PairwiseMatrix, PlayerCountPoint,
    SearchScalePoint, run_balance_sweep, run_capability_study, run_tier_calibration,
};
pub use suite::{RoundEvalReport, evaluate_round_suite};
pub use sync_runner::run_arena_match;
pub use types::{
    ArenaMatchResult, AsyncSeatAgent, SeatAgent, SingleGameStats,
    multiplayer_win_rate_to_elo_delta, ood_power_subset_a, ood_power_subset_b,
    win_rate_to_elo_delta,
};
