#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

pub mod encoder;
pub mod fast_net;
mod fast_net_batch;
mod fast_net_io;
mod fast_net_scratch;
pub mod heuristic;
mod heuristic_market;
pub mod mcts;
pub mod simulate;

pub use fast_net::{FastNet, MpFastWorkspace, MpRuleCache};
pub use heuristic::{AiDifficulty, choose_ai_action};
pub use mcts::{
    AlphaZeroTier, CachedFastNet, MctsConfig, MctsSession, SearchStrategy, determinize_hidden_info,
    run_mcts, run_mcts_with_cached_net, run_mcts_with_session,
};
pub use simulate::{SimulationReport, run_simulation_with_policy, run_single_game_with_policy};
