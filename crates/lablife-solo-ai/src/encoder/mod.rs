mod action;
mod action_cross;
mod action_modes;
mod action_play;
mod ctx;
mod geom;
mod masks;
mod outlook;
mod outlook_entry;
mod outlook_sim;
mod quick_scores;
mod rule;
mod state;
mod state_modes;

use lablife_solo::types::{SoloAction, SoloState};

pub use action::encode_solo_action_features;
pub use rule::encode_solo_rule_features;
pub use state::encode_solo_state_features;

pub(crate) use ctx::SoloActionEncodeCtx;
pub(crate) use masks::causal_persona_target_mask;
pub(crate) use outlook_entry::exact_entry_points_at;
pub(crate) use outlook_sim::quick_step_branch_score;
pub(crate) use quick_scores::{quick_overlay_action_score_with_ctx, quick_play_card_score_with_ctx};

/// Fixed tensor dimensions matching 2P–6P `lablife-ai` / Metal GPU `FastNet`.
pub const RULE_DIM: usize = 64;
pub const STATE_DIM: usize = 384;
/// Concatenated `[rule_64 || state_384]` input width for `SoloNet` / `SoloFastNet` (`LLNN`).
pub const INPUT_DIM: usize = RULE_DIM + STATE_DIM;
pub const ACTION_DIM: usize = 112;
pub const MAX_CANDIDATE_ACTIONS: usize = 64;

/// Declarative schema fingerprint for the 1P Solo `AlphaZero` encoder (`LLNN` / `LLRB`).
pub const SOLO_ENCODER_SCHEMA: lablife_nn::FeatureSchema = lablife_nn::FeatureSchema::new(
    7,
    &[
        lablife_nn::FeatureGroup {
            name: "solo_rule_film",
            len: RULE_DIM,
        },
        lablife_nn::FeatureGroup {
            name: "solo_state_body",
            len: STATE_DIM,
        },
        lablife_nn::FeatureGroup {
            name: "solo_action_token",
            len: ACTION_DIM,
        },
    ],
);
pub const SOLO_ENCODER_HASH: u64 = SOLO_ENCODER_SCHEMA.schema_hash();

/// Concatenates `[rule_64 || state_384]` into the canonical `INPUT_DIM = 448` vector for
/// `SoloNet` / `SoloFastNet` (`LLNN`).
pub fn encode_solo_input(state: &SoloState) -> [f32; INPUT_DIM] {
    let rule = encode_solo_rule_features(&state.config);
    encode_solo_input_with_rule_feat(state, &rule)
}

/// Concatenates a precomputed `rule_feat` with freshly encoded `state_384` (skips re-encoding rules per leaf!).
pub fn encode_solo_input_with_rule_feat(
    state: &SoloState,
    rule_feat: &[f32; RULE_DIM],
) -> [f32; INPUT_DIM] {
    let mut out = [0.0f32; INPUT_DIM];
    let st = encode_solo_state_features(state);
    out[0..RULE_DIM].copy_from_slice(rule_feat);
    out[RULE_DIM..INPUT_DIM].copy_from_slice(&st);
    out
}

/// Zero-alloc leaf encoder: writes encoded `legal` action vectors directly into `dst[..k]` and
/// returns the canonical `INPUT_DIM = 448` input vector using a precomputed `rule_feat`.
pub fn encode_solo_state_and_actions_into(
    state: &SoloState,
    legal: &[SoloAction],
    rule_feat: &[f32; RULE_DIM],
    dst: &mut [[f32; ACTION_DIM]],
) -> ([f32; INPUT_DIM], usize) {
    let input = encode_solo_input_with_rule_feat(state, rule_feat);
    let ctx = SoloActionEncodeCtx::for_actions(state, legal);
    let k = legal.len().min(dst.len());
    for (i, &a) in legal.iter().take(k).enumerate() {
        dst[i] = action::encode_solo_action_features_with_ctx(state, &ctx, a);
    }
    (input, k)
}

/// Encodes both the canonical `INPUT_DIM = 448` state/rule vector and all `legal` action vectors
/// using a single lazy hoisted `SoloActionEncodeCtx` (zero wasted DFS on non-overlay phases!).
pub fn encode_solo_state_and_actions(
    state: &SoloState,
    legal: &[SoloAction],
) -> ([f32; INPUT_DIM], Vec<[f32; ACTION_DIM]>) {
    let input = encode_solo_input(state);
    let ctx = SoloActionEncodeCtx::for_actions(state, legal);
    let actions = legal
        .iter()
        .map(|&a| action::encode_solo_action_features_with_ctx(state, &ctx, a))
        .collect();
    (input, actions)
}
