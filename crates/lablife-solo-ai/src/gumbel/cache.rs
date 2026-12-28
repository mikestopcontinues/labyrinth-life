use crate::encoder::{ACTION_DIM, INPUT_DIM, encode_solo_state_and_actions_into};
use crate::fast_net::{SoloFastNet, SoloFastWorkspace, SoloNetEval, SoloRuleCache};
use crate::gumbel::SoloFeatureRecording;
use crate::gumbel::obs_hash::{active_obs_hash, fast_leaf_cache_key_128};
use lablife_nn::LeafCache;
use lablife_solo::types::{SoloAction, SoloState};
use std::sync::Arc;

/// Allocates a bounded `LeafCache<Arc<SoloNetEval>>` sized for `sims` simulations without evicting
/// mid-search under normal MCTS budgets (zero `Vec<f32>` clones on hits/inserts!).
#[inline]
pub(super) fn new_leaf_cache(sims: usize) -> LeafCache<Arc<SoloNetEval>> {
    LeafCache::new((sims.max(4) * 2).max(256))
}

/// Zero-alloc interior leaf evaluator: checks pre-encode `LeafCache` before touching features,
/// then encodes directly into `ws.leaf_actions` with zero per-leaf heap `Vec` allocation!
pub(super) fn eval_leaf_cached(
    net: &SoloFastNet,
    rule_cache: &SoloRuleCache,
    ws: &mut SoloFastWorkspace,
    state: &SoloState,
    obs_key: u64,
    legal: &[SoloAction],
    cache: &mut LeafCache<Arc<SoloNetEval>>,
) -> Arc<SoloNetEval> {
    let key = fast_leaf_cache_key_128(state, obs_key, legal.len());
    if let Some(hit) = cache.get(key) {
        return Arc::clone(hit);
    }
    let (input, k) = encode_solo_state_and_actions_into(
        state,
        legal,
        &rule_cache.rule_feat,
        &mut ws.leaf_actions,
    );
    let ev = Arc::new(net.evaluate_leaf_in_ws(&input, k, rule_cache, ws));
    cache.insert(key, Arc::clone(&ev));
    ev
}

/// Root evaluator: returns `input_feat` and/or `action_feats` strictly per `record_features`
/// (skipping ~28.7 KB `action_feats` heap clones on fast value-only self-play turns and eval!).
pub(super) fn eval_root_cached(
    net: &SoloFastNet,
    rule_cache: &SoloRuleCache,
    ws: &mut SoloFastWorkspace,
    state: &SoloState,
    legal: &[SoloAction],
    record_features: SoloFeatureRecording,
    cache: &mut LeafCache<Arc<SoloNetEval>>,
) -> (
    Arc<SoloNetEval>,
    Option<[f32; INPUT_DIM]>,
    Vec<[f32; ACTION_DIM]>,
) {
    let obs_key = active_obs_hash(state);
    let key = fast_leaf_cache_key_128(state, obs_key, legal.len());
    let (input, k) = encode_solo_state_and_actions_into(
        state,
        legal,
        &rule_cache.rule_feat,
        &mut ws.leaf_actions,
    );
    let actions_out = match record_features {
        SoloFeatureRecording::Full => ws.leaf_actions[..k].to_vec(),
        SoloFeatureRecording::None | SoloFeatureRecording::InputOnly => Vec::new(),
    };
    let input_out = match record_features {
        SoloFeatureRecording::None => None,
        SoloFeatureRecording::InputOnly | SoloFeatureRecording::Full => Some(input),
    };
    let ev = if let Some(hit) = cache.get(key) {
        Arc::clone(hit)
    } else {
        let computed = Arc::new(net.evaluate_leaf_in_ws(&input, k, rule_cache, ws));
        cache.insert(key, Arc::clone(&computed));
        computed
    };
    (ev, input_out, actions_out)
}
