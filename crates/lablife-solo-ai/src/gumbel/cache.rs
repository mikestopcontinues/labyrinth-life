use crate::encoder::{encode_solo_state_and_actions_into, ACTION_DIM, INPUT_DIM};
use crate::fast_net::{SoloFastNet, SoloFastWorkspace, SoloNetEval, SoloRuleCache};
use crate::gumbel::obs_hash::{active_obs_hash, fast_leaf_cache_key_128};
use lablife_nn::LeafCache;
use lablife_solo::types::{SoloAction, SoloState};

/// Allocates a bounded `LeafCache<SoloNetEval>` sized for `sims` simulations without evicting
/// mid-search under normal MCTS budgets.
#[inline]
pub(super) fn new_leaf_cache(sims: usize) -> LeafCache<SoloNetEval> {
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
    cache: &mut LeafCache<SoloNetEval>,
) -> SoloNetEval {
    let key = fast_leaf_cache_key_128(state, obs_key, legal.len());
    if let Some(hit) = cache.get(key) {
        return hit.clone();
    }
    let (input, k) = encode_solo_state_and_actions_into(
        state,
        legal,
        &rule_cache.rule_feat,
        &mut ws.leaf_actions,
    );
    let ev = net.evaluate_leaf_in_ws(&input, k, rule_cache, ws);
    cache.insert(key, ev.clone());
    ev
}

/// Root evaluator: optionally returns `(input, actions)` ONLY when `record_features == true`!
pub(super) fn eval_root_cached(
    net: &SoloFastNet,
    rule_cache: &SoloRuleCache,
    ws: &mut SoloFastWorkspace,
    state: &SoloState,
    legal: &[SoloAction],
    record_features: bool,
    cache: &mut LeafCache<SoloNetEval>,
) -> (SoloNetEval, Option<[f32; INPUT_DIM]>, Vec<[f32; ACTION_DIM]>) {
    let obs_key = active_obs_hash(state);
    let key = fast_leaf_cache_key_128(state, obs_key, legal.len());
    let (input, k) = encode_solo_state_and_actions_into(
        state,
        legal,
        &rule_cache.rule_feat,
        &mut ws.leaf_actions,
    );
    let actions_out = if record_features {
        ws.leaf_actions[..k].to_vec()
    } else {
        Vec::new()
    };
    let ev = if let Some(hit) = cache.get(key) {
        hit.clone()
    } else {
        let computed = net.evaluate_leaf_in_ws(&input, k, rule_cache, ws);
        cache.insert(key, computed.clone());
        computed
    };
    (ev, record_features.then_some(input), actions_out)
}
