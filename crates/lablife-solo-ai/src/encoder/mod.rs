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
pub(crate) use quick_scores::{
    quick_overlay_action_score_with_ctx, quick_play_card_score_with_ctx,
};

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
/// Branded 64-bit schema fingerprint for the 1P Solo `AlphaZero` encoder (`LLNN` / `LLRB`).
pub const SOLO_ENCODER_HASH_ID: lablife_core::EncoderHash =
    lablife_core::EncoderHash::new(SOLO_ENCODER_SCHEMA.schema_hash());
pub const SOLO_ENCODER_HASH: u64 = SOLO_ENCODER_HASH_ID.as_u64();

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
/// returns the canonical `INPUT_DIM = 448` input vector using a precomputed `rule_feat`,
/// reusing state 5-step outlooks and anchors inside `SoloActionEncodeCtx` whenever `active_actor == lead`.
pub fn encode_solo_state_and_actions_into(
    state: &SoloState,
    legal: &[SoloAction],
    rule_feat: &[f32; RULE_DIM],
    dst: &mut [[f32; ACTION_DIM]],
) -> ([f32; INPUT_DIM], usize) {
    let (need_base, need_overlay_extras) = SoloActionEncodeCtx::flags_for_actions(legal);
    let (st, shared) =
        state::encode_solo_state_features_with_shared(state, need_base, need_overlay_extras);
    let mut input = [0.0f32; INPUT_DIM];
    input[0..RULE_DIM].copy_from_slice(rule_feat);
    input[RULE_DIM..INPUT_DIM].copy_from_slice(&st);
    let ctx = SoloActionEncodeCtx::from_state_shared(state, shared, need_base, need_overlay_extras);
    let k = legal.len().min(dst.len());
    for (i, &a) in legal.iter().take(k).enumerate() {
        dst[i] = action::encode_solo_action_features_with_ctx(state, &ctx, a);
    }
    (input, k)
}

/// Encodes both the canonical `INPUT_DIM = 448` state/rule vector and all `legal` action vectors
/// using a single lazy hoisted `SoloActionEncodeCtx` reusing state 5-step outlooks (zero wasted DFS!).
pub fn encode_solo_state_and_actions(
    state: &SoloState,
    legal: &[SoloAction],
) -> ([f32; INPUT_DIM], Vec<[f32; ACTION_DIM]>) {
    let rule = encode_solo_rule_features(&state.config);
    let (need_base, need_overlay_extras) = SoloActionEncodeCtx::flags_for_actions(legal);
    let (st, shared) =
        state::encode_solo_state_features_with_shared(state, need_base, need_overlay_extras);
    let mut input = [0.0f32; INPUT_DIM];
    input[0..RULE_DIM].copy_from_slice(&rule);
    input[RULE_DIM..INPUT_DIM].copy_from_slice(&st);
    let ctx = SoloActionEncodeCtx::from_state_shared(state, shared, need_base, need_overlay_extras);
    let actions = legal
        .iter()
        .map(|&a| action::encode_solo_action_features_with_ctx(state, &ctx, a))
        .collect();
    (input, actions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lablife_core::DeckGenerationConfig;
    use lablife_rules::types::default_canonical_deck;
    use lablife_solo::config::SoloConfig;
    use lablife_solo::engine::{apply_action_mut, create_solo_game, get_legal_actions};
    use lablife_solo::types::{SoloPhase, SplitMix64};

    #[test]
    fn shared_state_action_encoder_matches_standalone_bit_for_bit_across_all_4_archetypes() {
        let (cards, _) =
            default_canonical_deck("solo-enc-shared-parity", DeckGenerationConfig::default())
                .expect("deck");
        let configs = [
            SoloConfig::other_you_baseline(),
            SoloConfig::shadow_hunt_baseline(),
            SoloConfig::usurpers_wake_baseline(),
            SoloConfig::patron_tour_baseline(),
        ];
        let mut dst = vec![[0.0f32; ACTION_DIM]; MAX_CANDIDATE_ACTIONS];
        let mut total_states = 0usize;
        let mut total_actions = 0usize;

        for (ci, cfg) in configs.iter().enumerate() {
            let mut state =
                create_solo_game(&format!("shared-parity-{ci}"), cfg.clone(), cards.clone())
                    .expect("create solo game");
            let rule = encode_solo_rule_features(&state.config);
            let mut rng = SplitMix64::new(0xBEEF_0001u64 + ci as u64 * 97);

            for step in 0..80usize {
                if matches!(state.phase, SoloPhase::GameOver { .. }) {
                    break;
                }
                let legal = get_legal_actions(&state, MAX_CANDIDATE_ACTIONS);
                if legal.is_empty() {
                    break;
                }

                let exp_input = encode_solo_input(&state);
                let (got_into_input, k_into) =
                    encode_solo_state_and_actions_into(&state, &legal, &rule, &mut dst);
                let (got_vec_input, got_vec_acts) = encode_solo_state_and_actions(&state, &legal);

                assert_eq!(k_into, legal.len());
                assert_eq!(got_vec_acts.len(), legal.len());
                for d in 0..INPUT_DIM {
                    assert_eq!(
                        got_into_input[d].to_bits(),
                        exp_input[d].to_bits(),
                        "into input[{d}] mismatch arch={} step={step}",
                        cfg.label
                    );
                    assert_eq!(
                        got_vec_input[d].to_bits(),
                        exp_input[d].to_bits(),
                        "vec input[{d}] mismatch arch={} step={step}",
                        cfg.label
                    );
                }

                // Compare every action vector bit-for-bit against standalone `encode_solo_action_features`.
                for (ai, &act) in legal.iter().enumerate() {
                    let exp_act = encode_solo_action_features(&state, act);
                    for d in 0..ACTION_DIM {
                        assert_eq!(
                            dst[ai][d].to_bits(),
                            exp_act[d].to_bits(),
                            "into action[{ai}][{d}] mismatch arch={} step={step} act={act:?}",
                            cfg.label
                        );
                        assert_eq!(
                            got_vec_acts[ai][d].to_bits(),
                            exp_act[d].to_bits(),
                            "vec action[{ai}][{d}] mismatch arch={} step={step} act={act:?}",
                            cfg.label
                        );
                    }
                    total_actions += 1;
                }
                total_states += 1;

                let pick = legal[rng.gen_range_usize(legal.len())];
                apply_action_mut(&mut state, pick).expect("apply legal");
            }
        }
        assert!(
            total_states >= 40 && total_actions >= 200,
            "expected broad multi-phase coverage, checked {total_states} states / {total_actions} actions"
        );
    }
}
