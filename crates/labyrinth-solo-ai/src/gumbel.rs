use crate::agents::evaluate_state_lexicographic;
use crate::encoder::{
    encode_solo_state_and_actions, ACTION_DIM, INPUT_DIM, MAX_CANDIDATE_ACTIONS,
};
use crate::fast_net::{SoloFastNet, SoloNetEval};
use labyrinth_solo::cards::determinize_hidden_cards;
use labyrinth_solo::engine::{apply_action, get_legal_actions};
use labyrinth_solo::types::{ArchetypeState, SoloAction, SoloOutcome, SoloPhase, SoloState, SplitMix64};
use std::collections::HashMap;

/// Exact blended MCTS leaf & terminal value target in `[-1.0, +1.0]`:
/// `V_mcts = 0.65 * (2 * p_win - 1) + 0.35 * val_z`.
/// Keeps leaves and terminals on the exact same linear scale while dropping the lexicographic
/// expectation crossover from 14.3% to <4.6% and preserving a smooth progress gradient at 0% win!
#[inline]
pub fn mcts_value_from_heads(val_z: f32, val_pwin: f32) -> f32 {
    (0.65 * (2.0 * val_pwin - 1.0) + 0.35 * val_z).clamp(-1.0, 1.0)
}

/// Terminal MCTS value on the exact same linear scale as `mcts_value_from_heads`.
#[inline]
pub fn terminal_mcts_value(state: &SoloState) -> (f32, f32, f32) {
    let z = evaluate_state_lexicographic(state);
    let p_win = if matches!(
        state.phase,
        SoloPhase::GameOver {
            outcome: SoloOutcome::Victory,
        }
    ) {
        1.0
    } else {
        0.0
    };
    (mcts_value_from_heads(z, p_win), z, p_win)
}

/// Configuration for Observation-Keyed Single-Observer Gumbel-16 MCTS.
#[derive(Debug, Clone, Copy)]
pub struct SoloGumbelConfig {
    /// `0` = raw neural policy (`pol`), `16..=96` = Gumbel Sequential Halving + Observation-Keyed PUCT.
    pub sims: usize,
    pub gumbel_top_k: usize,
    pub c_puct: f32,
    /// Scale multiplier on root Gumbel(0, 1) noise (`0.0` for deterministic eval, `0.20..0.45` for self-play).
    pub gumbel_noise_scale: f32,
    pub sample_from_improved_policy: bool,
    pub oracle_perfect_info: bool,
}

impl SoloGumbelConfig {
    pub const fn policy_only() -> Self {
        Self {
            sims: 0,
            gumbel_top_k: 16,
            c_puct: 1.25,
            gumbel_noise_scale: 0.0,
            sample_from_improved_policy: false,
            oracle_perfect_info: false,
        }
    }

    pub const fn eval_az(sims: usize) -> Self {
        Self {
            sims,
            gumbel_top_k: 16,
            c_puct: 1.25,
            gumbel_noise_scale: 0.0,
            sample_from_improved_policy: false,
            oracle_perfect_info: false,
        }
    }

    pub const fn selfplay(sims: usize, noise_scale: f32) -> Self {
        Self {
            sims,
            gumbel_top_k: 16,
            c_puct: 1.25,
            gumbel_noise_scale: noise_scale,
            sample_from_improved_policy: false,
            oracle_perfect_info: false,
        }
    }
}

/// Result of a single Gumbel-16 MCTS (or raw policy) root search.
#[derive(Debug, Clone)]
pub struct SoloSearchOutcome {
    pub action: SoloAction,
    pub improved_policy: Vec<(SoloAction, f32)>,
    pub q_gap: f32,
    pub est_p_win: f32,
    pub root_val_z: f32,
    /// `true` when `root_legal.len() == 1` (forced hallway / single-target step; skipped from replay!).
    pub is_forced: bool,
    pub input_feat: Option<[f32; INPUT_DIM]>,
    pub action_feats: Vec<[f32; ACTION_DIM]>,
}

/// Applies `action` and auto-forwards up to 16 forced `K == 1` steps (`StepMove { branch: None }`,
/// single-target `PowerGusto` / `PowerSanctuary`, etc.) so 24–64 sim neural trees always reach
/// `end_turn` consequences (Hunter strikes, Rival steals, Tether/Sync, Heist flips)!
pub fn advance_forced_solo_child(state: &SoloState, action: SoloAction) -> Result<SoloState, String> {
    let mut cur = apply_action(state, action)?;
    for _ in 0..16 {
        if matches!(cur.phase, SoloPhase::GameOver { .. }) {
            break;
        }
        let legal = get_legal_actions(&cur, 2);
        if legal.len() != 1 {
            break;
        }
        cur = apply_action(&cur, legal[0])?;
    }
    Ok(cur)
}

#[inline]
fn fnv_mix(mut h: u64, v: u64) -> u64 {
    h ^= v;
    h = h.wrapping_mul(0x0000_0100_0000_01b3);
    h
}

/// Fast `u64` observation hash keying child nodes under stochastic hidden draws.
/// Deliberately EXCLUDES `discard_pile` so deterministic `DevilsArithmetic` tribute pops stay merged,
/// while distinct blind draws (`hand`, `draw_pile[..kt]`, `ChooseCasingTheft`, `ChoosePeekOrder`,
/// active goals/contracts/market slots) separate cleanly with zero `[Safe, Bust]` aliasing!
pub fn active_obs_hash(state: &SoloState) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let phase_tag: u64 = match state.phase {
        SoloPhase::SetupAssignTributes => 1,
        SoloPhase::ChooseTurnOrder => 2,
        SoloPhase::PlayCard { .. } => 3,
        SoloPhase::ChoosePower { played_card_id, .. } => 4 ^ (u64::from(played_card_id) << 8),
        SoloPhase::ResolvePower { power, .. } => 5 ^ (u64::from(power.index() as u16) << 8),
        SoloPhase::Move { actor, steps_remaining, .. } => {
            6 ^ (u64::from(steps_remaining) << 8)
                ^ (match actor {
                    labyrinth_solo::types::SoloActor::Primary => 1,
                    labyrinth_solo::types::SoloActor::Partner => 2,
                    labyrinth_solo::types::SoloActor::Hunter(i) => 3 + u64::from(i),
                } << 16)
        }
        SoloPhase::ChooseSwapGoal { .. } => 7,
        SoloPhase::ChooseLuckDiscard { discard_remaining, .. } => {
            8 ^ (u64::from(discard_remaining) << 8)
        }
        SoloPhase::ChooseOuroborosRewardRotate => 9,
        SoloPhase::ChooseCasingTheft { options } => {
            0x0a ^ (u64::from(options[0]) << 8) ^ (u64::from(options[1]) << 24)
        }
        SoloPhase::ChoosePeekOrder { top_two } => {
            0x0b ^ (u64::from(top_two[0]) << 8) ^ (u64::from(top_two[1]) << 24)
        }
        SoloPhase::GameOver { .. } => 12,
    };
    h = fnv_mix(h, phase_tag);
    h = fnv_mix(h, u64::from(state.turn));
    h = fnv_mix(h, state.hand.len() as u64);
    for &c in &state.hand {
        h = fnv_mix(h, u64::from(c));
    }
    let kt = state.known_top_deck_count.min(state.draw_pile.len());
    h = fnv_mix(h, kt as u64);
    for &c in &state.draw_pile[..kt] {
        h = fnv_mix(h, u64::from(c));
    }
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            h = fnv_mix(h, u64::from(oy.goal_a.unwrap_or(0)));
            h = fnv_mix(h, u64::from(oy.goal_b.unwrap_or(0)));
        }
        ArchetypeState::ShadowHunt(sh) => {
            h = fnv_mix(h, u64::from(sh.goal.unwrap_or(0)));
        }
        ArchetypeState::DevilsArithmetic(da) => {
            for &c in &da.contracts {
                h = fnv_mix(h, u64::from(c));
            }
        }
        ArchetypeState::NoHonor(nh) => {
            h = fnv_mix(h, u64::from(nh.goal.unwrap_or(0)));
            h = fnv_mix(h, nh.haul.len() as u64);
            for &c in &nh.haul {
                h = fnv_mix(h, u64::from(c));
            }
        }
        ArchetypeState::UsurpersWake(uw) => {
            for s in &uw.slots {
                h = fnv_mix(h, u64::from(s.unwrap_or(0)));
            }
        }
        ArchetypeState::Ferryman(f) => {
            h = fnv_mix(h, u64::from(f.goal.unwrap_or(0)));
        }
        ArchetypeState::Ouroboros(ob) => {
            h = fnv_mix(h, u64::from(ob.goal.unwrap_or(0)));
        }
    }
    h
}

/// 128-bit content hash over encoded `(input_448, actions_K)` for per-decision transposition caching.
fn hash_encoded_leaf_128(input: &[f32; INPUT_DIM], actions: &[[f32; ACTION_DIM]]) -> u128 {
    let mut h1 = 0xcbf2_9ce4_8422_2325u64;
    let mut h2 = 0x9e37_79b9_7f4a_7c15u64;
    for &v in input {
        let b = u64::from(v.to_bits());
        h1 = fnv_mix(h1, b);
        h2 = fnv_mix(h2.rotate_left(13), b ^ 0x517c_c1b7_2722_0a95);
    }
    h1 = fnv_mix(h1, actions.len() as u64);
    h2 = fnv_mix(h2, actions.len() as u64);
    for a in actions {
        for &v in a {
            let b = u64::from(v.to_bits());
            h1 = fnv_mix(h1, b);
            h2 = fnv_mix(h2.rotate_left(7), b);
        }
    }
    (u128::from(h1) << 64) | u128::from(h2)
}

#[inline]
fn next_unit_f64(rng: &mut SplitMix64) -> f64 {
    (rng.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
}

#[inline]
fn sample_gumbel(rng: &mut SplitMix64) -> f32 {
    let u = next_unit_f64(rng).clamp(1e-7, 1.0 - 1e-7) as f32;
    -(-u.ln()).ln()
}

#[inline]
fn gumbel_sigma(delta_q: f32, max_visit: u32) -> f32 {
    // Calibrated for V_mcts in [-1.0, +1.0] and 32–128 sim solo search: (16 + N_max) * 0.18 * delta_q.
    (16.0 + max_visit as f32) * 0.18 * delta_q
}

struct ObsEdge {
    action: SoloAction,
    prior: f32,
    visits: u32,
    value_sum: f32,
    /// Children keyed by `active_obs_hash(next_state)` (len == 1 for all deterministic transitions!).
    children: Vec<(u64, usize)>,
}

struct ObsNode {
    v_eval: f32,
    visits: u32,
    edges: Vec<ObsEdge>,
}

/// Evaluates `state` via `net` with per-search 128-bit transposition cache.
fn eval_cached(
    net: &SoloFastNet,
    state: &SoloState,
    legal: &[SoloAction],
    cache: &mut HashMap<u128, SoloNetEval>,
) -> (SoloNetEval, [f32; INPUT_DIM], Vec<[f32; ACTION_DIM]>) {
    let (input, actions) = encode_solo_state_and_actions(state, legal);
    let key = hash_encoded_leaf_128(&input, &actions);
    if let Some(hit) = cache.get(&key) {
        return (hit.clone(), input, actions);
    }
    let ev = net.evaluate_with_logits(&input, &actions);
    cache.insert(key, ev.clone());
    (ev, input, actions)
}

/// Runs Observation-Keyed Single-Observer Gumbel-16 MCTS (or raw policy when `cfg.sims == 0`).
/// Immediately fast-paths `root_legal.len() == 1` without feature encoding or neural eval!
pub fn run_solo_gumbel_mcts(
    root_state: &SoloState,
    net: &SoloFastNet,
    cfg: SoloGumbelConfig,
    rng: &mut SplitMix64,
) -> SoloSearchOutcome {
    let root_legal = get_legal_actions(root_state, MAX_CANDIDATE_ACTIONS);
    if root_legal.is_empty() {
        return SoloSearchOutcome {
            action: SoloAction::DeclinePower,
            improved_policy: Vec::new(),
            q_gap: 0.0,
            est_p_win: 0.0,
            root_val_z: -1.0,
            is_forced: true,
            input_feat: None,
            action_feats: Vec::new(),
        };
    }
    if root_legal.len() == 1 {
        let a = root_legal[0];
        return SoloSearchOutcome {
            action: a,
            improved_policy: vec![(a, 1.0)],
            q_gap: 0.0,
            est_p_win: 0.5,
            root_val_z: 0.0,
            is_forced: true,
            input_feat: None,
            action_feats: Vec::new(),
        };
    }

    let mut cache: HashMap<u128, SoloNetEval> = HashMap::with_capacity(cfg.sims.max(4) * 2);
    let (root_ev, root_input, root_actions) = eval_cached(net, root_state, &root_legal, &mut cache);
    let root_v = mcts_value_from_heads(root_ev.val_z, root_ev.val_pwin);
    let k = root_legal.len();

    // Pure policy tier (`pol`): pick argmax of raw policy priors directly.
    if cfg.sims == 0 {
        let mut best_i = 0usize;
        let mut best_p = f32::NEG_INFINITY;
        let mut second_p = f32::NEG_INFINITY;
        for (i, &p) in root_ev.priors.iter().enumerate() {
            if p > best_p {
                second_p = best_p;
                best_p = p;
                best_i = i;
            } else if p > second_p {
                second_p = p;
            }
        }
        let policy: Vec<(SoloAction, f32)> = root_legal
            .iter()
            .copied()
            .zip(root_ev.priors.iter().copied())
            .collect();
        return SoloSearchOutcome {
            action: root_legal[best_i],
            improved_policy: policy,
            q_gap: (best_p - second_p).max(0.0),
            est_p_win: root_ev.val_pwin,
            root_val_z: root_ev.val_z,
            is_forced: false,
            input_feat: Some(root_input),
            action_feats: root_actions,
        };
    }

    // Build root node in arena.
    let mut arena: Vec<ObsNode> = Vec::with_capacity(cfg.sims + 2);
    let root_edges: Vec<ObsEdge> = root_legal
        .iter()
        .copied()
        .zip(root_ev.priors.iter().copied())
        .map(|(action, prior)| ObsEdge {
            action,
            prior,
            visits: 0,
            value_sum: 0.0,
            children: Vec::new(),
        })
        .collect();
    arena.push(ObsNode {
        v_eval: root_v,
        visits: 1,
        edges: root_edges,
    });

    // Gumbel Top-K Sequential Halving schedule at root!
    let gumbels: Vec<f32> = if cfg.gumbel_noise_scale > 0.0 {
        (0..k)
            .map(|_| sample_gumbel(rng) * cfg.gumbel_noise_scale)
            .collect()
    } else {
        vec![0.0f32; k]
    };

    // Cap `m_init` to `sims / 4` so low-budget searches (32-48 sims) get real multi-visit depth!
    let m_init = k
        .min(cfg.gumbel_top_k.max(2))
        .min((cfg.sims / 4).max(2));
    let mut active: Vec<usize> = (0..k).collect();
    active.sort_by(|&a, &b| {
        (gumbels[b] + root_ev.logits[b]).total_cmp(&(gumbels[a] + root_ev.logits[a]))
    });
    active.truncate(m_init);

    let mut phases = 0usize;
    {
        let mut rem = active.len();
        while rem > 1 {
            phases += 1;
            rem = rem.div_ceil(2);
        }
    }
    let phases = phases.max(1);
    let mut sims_left = cfg.sims;
    let mut path: Vec<(usize, usize)> = Vec::with_capacity(24);

    for phase_idx in 0..phases {
        if sims_left == 0 || active.is_empty() {
            break;
        }
        let phases_rem = phases - phase_idx;
        let phase_budget = if phase_idx + 1 == phases {
            sims_left
        } else {
            (sims_left / phases_rem).max(active.len())
        };
        let visits_each = (phase_budget / active.len()).max(1);

        for _ in 0..visits_each {
            for &root_ei in &active {
                if sims_left == 0 {
                    break;
                }
                sims_left -= 1;
                simulate_from_root_edge(
                    root_state,
                    root_ei,
                    net,
                    cfg.c_puct,
                    cfg.oracle_perfect_info,
                    &mut arena,
                    &mut cache,
                    &mut path,
                    rng,
                );
            }
            if sims_left == 0 {
                break;
            }
        }

        if active.len() > 1 && phase_idx + 1 < phases {
            let max_v = arena[0].edges.iter().map(|e| e.visits).max().unwrap_or(1);
            let v_mix = compute_v_mix(root_v, &arena[0].edges);
            active.sort_by(|&a, &b| {
                let qa = edge_completed_q(&arena[0].edges[a], v_mix);
                let qb = edge_completed_q(&arena[0].edges[b], v_mix);
                let sa = gumbels[a] + root_ev.logits[a] + gumbel_sigma(qa - v_mix, max_v);
                let sb = gumbels[b] + root_ev.logits[b] + gumbel_sigma(qb - v_mix, max_v);
                sb.total_cmp(&sa)
            });
            let next_len = active.len().div_ceil(2).max(1);
            active.truncate(next_len);
        }
    }

    // Drain any residual simulations into the surviving leader(s).
    while sims_left > 0 && !active.is_empty() {
        let root_ei = active[sims_left % active.len()];
        sims_left -= 1;
        simulate_from_root_edge(
            root_state,
            root_ei,
            net,
            cfg.c_puct,
            cfg.oracle_perfect_info,
            &mut arena,
            &mut cache,
            &mut path,
            rng,
        );
    }

    // Compute Danihelka et al. (2022) improved policy `softmax(logits + sigma(completedQ - v_mix))`!
    let max_v = arena[0].edges.iter().map(|e| e.visits).max().unwrap_or(1);
    let v_mix = compute_v_mix(root_v, &arena[0].edges);
    let mut imp_logits = Vec::with_capacity(k);
    let mut max_il = f32::NEG_INFINITY;
    let mut best_q = f32::NEG_INFINITY;
    let mut second_q = f32::NEG_INFINITY;
    let mut best_action_idx = active.first().copied().unwrap_or(0);
    let mut best_score = f32::NEG_INFINITY;

    for i in 0..k {
        let q = edge_completed_q(&arena[0].edges[i], v_mix);
        if arena[0].edges[i].visits > 0 {
            if q > best_q {
                second_q = best_q;
                best_q = q;
            } else if q > second_q {
                second_q = q;
            }
        }
        let il = root_ev.logits[i] + gumbel_sigma(q - v_mix, max_v);
        if il > max_il {
            max_il = il;
        }
        imp_logits.push(il);

        if active.contains(&i) {
            let sc = gumbels[i] + il;
            if sc > best_score {
                best_score = sc;
                best_action_idx = i;
            }
        }
    }

    let mut imp_probs = Vec::with_capacity(k);
    let mut sum_ip = 0.0f32;
    for &il in &imp_logits {
        let e = (il - max_il).exp();
        imp_probs.push(e);
        sum_ip += e;
    }
    let inv_ip = 1.0 / sum_ip.max(1e-12);
    for p in &mut imp_probs {
        *p *= inv_ip;
    }

    if cfg.sample_from_improved_policy {
        let u = next_unit_f64(rng) as f32;
        let mut cdf = 0.0f32;
        for (i, &p) in imp_probs.iter().enumerate() {
            cdf += p;
            if u <= cdf || i + 1 == k {
                best_action_idx = i;
                break;
            }
        }
    }

    let improved_policy: Vec<(SoloAction, f32)> = root_legal
        .iter()
        .copied()
        .zip(imp_probs)
        .collect();
    let q_gap = if second_q.is_finite() {
        (best_q - second_q).max(0.0)
    } else {
        0.0
    };

    SoloSearchOutcome {
        action: root_legal[best_action_idx],
        improved_policy,
        q_gap,
        est_p_win: root_ev.val_pwin,
        root_val_z: root_ev.val_z,
        is_forced: false,
        input_feat: Some(root_input),
        action_feats: root_actions,
    }
}

#[inline]
fn edge_completed_q(e: &ObsEdge, v_mix: f32) -> f32 {
    if e.visits > 0 {
        e.value_sum / e.visits as f32
    } else {
        v_mix
    }
}

fn compute_v_mix(root_v: f32, edges: &[ObsEdge]) -> f32 {
    let mut sum_n = 0.0f32;
    let mut sum_p = 0.0f32;
    let mut sum_pq = 0.0f32;
    for e in edges {
        if e.visits > 0 {
            let n = e.visits as f32;
            sum_n += n;
            sum_p += e.prior;
            sum_pq += e.prior * (e.value_sum / n);
        }
    }
    if sum_p > 1e-8 {
        (root_v + sum_n * (sum_pq / sum_p)) / (1.0 + sum_n)
    } else {
        root_v
    }
}

#[allow(clippy::too_many_arguments)]
fn simulate_from_root_edge(
    root_state: &SoloState,
    root_ei: usize,
    net: &SoloFastNet,
    c_puct: f32,
    oracle_perfect_info: bool,
    arena: &mut Vec<ObsNode>,
    cache: &mut HashMap<u128, SoloNetEval>,
    path: &mut Vec<(usize, usize)>,
    rng: &mut SplitMix64,
) {
    let mut det = root_state.clone();
    if !oracle_perfect_info {
        determinize_hidden_cards(&mut det, rng);
    }
    path.clear();

    let mut node_idx = 0usize;
    let mut chosen_ei = root_ei;
    let mut depth = 0usize;

    let leaf_v = loop {
        path.push((node_idx, chosen_ei));
        let act = arena[node_idx].edges[chosen_ei].action;
        let Ok(next) = advance_forced_solo_child(&det, act) else {
            break -1.0;
        };
        det = next;
        depth += 1;

        if matches!(det.phase, SoloPhase::GameOver { .. }) {
            break terminal_mcts_value(&det).0;
        }

        let obs_key = active_obs_hash(&det);
        let existing_child = arena[node_idx].edges[chosen_ei]
            .children
            .iter()
            .find(|&&(k, _)| k == obs_key)
            .map(|&(_, idx)| idx);

        if let Some(child_idx) = existing_child {
            if depth >= 18 || arena[child_idx].edges.is_empty() {
                break arena[child_idx].v_eval;
            }
            node_idx = child_idx;
            // Internal PUCT with mild FPU reduction (`v_eval - 0.10`).
            let parent_sqrt = (arena[node_idx].visits.max(1) as f32).sqrt();
            let fpu = (arena[node_idx].v_eval - 0.10).clamp(-1.0, 1.0);
            let mut best_ei = 0usize;
            let mut best_ucb = f32::NEG_INFINITY;
            for (ei, e) in arena[node_idx].edges.iter().enumerate() {
                let q = if e.visits > 0 {
                    e.value_sum / e.visits as f32
                } else {
                    fpu
                };
                let u = c_puct * e.prior * parent_sqrt / (1.0 + e.visits as f32);
                let sc = q + u;
                if sc > best_ucb {
                    best_ucb = sc;
                    best_ei = ei;
                }
            }
            chosen_ei = best_ei;
        } else {
            let legal = get_legal_actions(&det, MAX_CANDIDATE_ACTIONS);
            if legal.is_empty() {
                break terminal_mcts_value(&det).0;
            }
            let (ev, _, _) = eval_cached(net, &det, &legal, cache);
            let v = mcts_value_from_heads(ev.val_z, ev.val_pwin);
            let edges = legal
                .into_iter()
                .zip(ev.priors)
                .map(|(action, prior)| ObsEdge {
                    action,
                    prior,
                    visits: 0,
                    value_sum: 0.0,
                    children: Vec::new(),
                })
                .collect();
            let child_idx = arena.len();
            arena.push(ObsNode {
                v_eval: v,
                visits: 1,
                edges,
            });
            arena[node_idx].edges[chosen_ei]
                .children
                .push((obs_key, child_idx));
            break v;
        }
    };

    for &(ni, ei) in path.iter() {
        arena[ni].visits += 1;
        let e = &mut arena[ni].edges[ei];
        e.visits += 1;
        e.value_sum += leaf_v;
    }
}
