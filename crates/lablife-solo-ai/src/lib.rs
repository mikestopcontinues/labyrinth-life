#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

pub mod agents;
pub mod encoder;
pub mod error;
pub mod eval;
pub mod fast_net;
mod fast_net_batch;
mod fast_net_scratch;
pub mod gumbel;

pub use agents::{
    SoloActionDecision, SoloAgentConfig, SoloAgentTier, choose_action_with_policy,
    choose_action_with_policy_with_legal, choose_action_with_q_policy,
    choose_action_with_q_policy_sims, choose_action_with_q_policy_sims_with_legal,
    evaluate_state_lexicographic, is_progress_value,
};
pub use encoder::{
    ACTION_DIM, INPUT_DIM, MAX_CANDIDATE_ACTIONS, RULE_DIM, SOLO_ENCODER_HASH,
    SOLO_ENCODER_HASH_ID, STATE_DIM, encode_solo_action_features, encode_solo_input,
    encode_solo_input_with_rule_feat, encode_solo_rule_features, encode_solo_state_and_actions,
    encode_solo_state_and_actions_into, encode_solo_state_features,
};
pub use error::SoloAiError;
pub use eval::{
    SOLO_SCORE_VERSION_PREFIX, SOLO_SCREEN_SCORE_VERSION_PREFIX, SoloAblationSignal,
    SoloEvalSummary, SoloGameResult, SoloScoreBreakdown, compute_policy_jsd, compute_solo_score,
    compute_solo_screen_score, measure_identity_policy_jsd, measure_identity_policy_jsd_seed,
    measure_identity_policy_jsd_seed_with_net, measure_identity_policy_jsd_with_net,
    measure_paired_crn_policy_jsd, measure_paired_crn_policy_jsd_seed,
    measure_paired_crn_policy_jsd_seed_with_net, measure_paired_crn_policy_jsd_with_net,
    paired_win_delta_se, play_solo_game, play_solo_game_with_net, play_solo_games_with_net_batched,
    reduce_jsd_samples, summarize_results,
};
pub use fast_net::{
    FastActionSetBlock, SOLO_ACTION_HIDDEN_DIM, SOLO_ATTN_HEAD_DIM, SOLO_ATTN_HEADS,
    SOLO_HIDDEN_DIM, SOLO_NUM_RES_BLOCKS, SOLO_RULE_HIDDEN_DIM, SoloFastLayerNorm, SoloFastLinear,
    SoloFastNet, SoloFastResBlock, SoloFastWorkspace, SoloNetEval, SoloRuleCache, f16_to_f32,
    f32_to_f16,
};
pub use fast_net_batch::{MAX_SOLO_TRUNK_BATCH, SoloFastBatchWorkspace};
pub use gumbel::{
    SearchStepStatus, SoloFeatureRecording, SoloGumbelConfig, SoloSearchOutcome, SoloSearchStepper,
    active_obs_hash, advance_forced_solo_child, advance_forced_solo_child_mut, gumbel_sigma,
    mcts_value_from_heads, run_solo_gumbel_mcts, run_solo_gumbel_mcts_with_cache,
    terminal_mcts_value,
};
