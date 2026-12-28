#[cfg(any(feature = "metal-train", test))]
mod batched;
pub mod episodes;
pub mod sampler;
pub mod shards;

#[cfg(any(feature = "metal-train", test))]
pub use episodes::run_solo_selfplay_batch;
pub use episodes::run_warmstart_ismcts128_batch;
#[cfg(test)]
pub use sampler::sample_solo_v7_config;
pub use sampler::solo_v7_eval_configs;
pub use shards::{load_solo_replay_shards, save_solo_replay_shard};

use lablife_solo_ai::{ACTION_DIM, INPUT_DIM};

pub const SOLO_V7_ARCHETYPE_COUNT: usize = 4;
pub const SOLO_V7_ARCHETYPE_NAMES: [&str; SOLO_V7_ARCHETYPE_COUNT] = [
    "shadow-hunt",
    "usurpers-wake",
    "patron-tour",
    "other-you",
];

#[derive(Clone)]
pub struct SoloTrainingSample {
    pub input_feat: [f32; INPUT_DIM],
    pub action_feats: Vec<[f32; ACTION_DIM]>,
    pub policy_target: Vec<f32>,
    /// `1.0` for full-search / warm-start moves, `0.0` for fast value-only moves.
    pub policy_weight: f32,
    pub z_target: f32,
    /// Pure terminal `{0.0, 1.0}` game outcome (used directly for exact OOS Brier evaluation!).
    pub win_target: f32,
    /// Search-backed root win probability at this state (blended gently during training BCE!).
    pub root_pwin: f32,
    pub prog_target: f32,
    pub rem_turns_target: f32,
    pub archetype_idx: u8,
}

#[cfg(any(feature = "metal-train", test))]
#[derive(Debug, Clone, Copy)]
pub struct SoloSelfPlayConfig {
    pub games_per_round: usize,
    pub fast_sims: usize,
    pub full_sims: usize,
    pub full_prob: f64,
    pub max_steps_per_game: usize,
    pub temp_drop_turn: u32,
}

#[cfg(any(feature = "metal-train", test))]
impl Default for SoloSelfPlayConfig {
    fn default() -> Self {
        Self {
            games_per_round: 320,
            fast_sims: 32,
            full_sims: 128,
            full_prob: 0.45,
            max_steps_per_game: 650,
            temp_drop_turn: 10,
        }
    }
}

pub struct SoloSelfPlayBatch {
    pub games: usize,
    pub completed: usize,
    pub samples: Vec<SoloTrainingSample>,
    pub full_policy_samples: usize,
    pub avg_turns: f32,
    pub win_rates_by_arch: [f32; SOLO_V7_ARCHETYPE_COUNT],
}
