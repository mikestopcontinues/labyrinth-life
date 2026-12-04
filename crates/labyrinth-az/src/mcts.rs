use crate::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM, encode_actions, encode_state, get_candidate_actions};
use crate::fast_net::FastNet;
use labyrinth_core::deck::next_rng;
use labyrinth_core::engine::{apply_action, apply_action_mut, get_acting_player_index, get_legal_actions};
use labyrinth_core::types::{GameAction, GamePhase, GameState, PlayerId};

#[derive(Debug, Clone, Copy)]
pub struct MctsConfig {
    pub simulations: usize,
    pub c_puct: f32,
    pub dirichlet_alpha: f32,
    pub dirichlet_eps: f32,
    pub temperature: f32,
}

impl Default for MctsConfig {
    fn default() -> Self {
        Self {
            simulations: 48,
            c_puct: 1.5,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.25,
            temperature: 1.0,
        }
    }
}

pub struct SearchResult {
    pub chosen_action: GameAction,
    pub state_feat: [f32; STATE_DIM],
    pub action_feats: Vec<[f32; ACTION_DIM]>,
    pub visit_policy: Vec<f32>,
    pub root_actor: PlayerId,
}

struct MctsNode {
    state: GameState,
    actor_id: Option<PlayerId>,
    actions: Vec<GameAction>,
    priors: Vec<f32>,
    children: Vec<Option<usize>>,
    visits: u32,
    /// Cumulative backed-up win probability for each absolute seat `0..N-1`!
    value_sum: [f32; MAX_PLAYERS],
    expanded: bool,
    terminal_values: Option<[f32; MAX_PLAYERS]>,
}

impl MctsNode {
    fn new(state: GameState) -> Self {
        let terminal_values = terminal_outcome(&state);
        let actor_id = get_acting_player_index(&state);
        Self {
            state,
            actor_id,
            actions: Vec::new(),
            priors: Vec::new(),
            children: Vec::new(),
            visits: 0,
            value_sum: [0.0; MAX_PLAYERS],
            expanded: terminal_values.is_some(),
            terminal_values,
        }
    }
}

#[inline]
pub fn terminal_outcome(state: &GameState) -> Option<[f32; MAX_PLAYERS]> {
    let GamePhase::GameOver { winner_ids, .. } = &state.phase else {
        return None;
    };
    let n = state.players.len();
    let mut vals = [0.0f32; MAX_PLAYERS];
    if winner_ids.is_empty() {
        let eq = 1.0 / (n as f32);
        for v in vals.iter_mut().take(n) {
            *v = eq;
        }
    } else {
        let share = 1.0 / (winner_ids.len() as f32);
        for &wid in winner_ids {
            vals[wid as usize] = share;
        }
    }
    Some(vals)
}

/// Converts ego-centric value predictions (`slot 0 = actor_id`) into absolute seat order `0..N-1`.
#[inline]
fn ego_to_abs(ego: &[f32; MAX_PLAYERS], actor_id: PlayerId, n: usize) -> [f32; MAX_PLAYERS] {
    let mut abs = [0.0f32; MAX_PLAYERS];
    for rel in 0..n {
        let pid = (actor_id as usize + rel) % n;
        abs[pid] = ego[rel];
    }
    abs
}

/// Converts absolute seat outcomes `0..N-1` into ego-centric order for training targets!
#[inline]
pub fn abs_to_ego(abs: &[f32; MAX_PLAYERS], actor_id: PlayerId, n: usize) -> [f32; MAX_PLAYERS] {
    let mut ego = [0.0f32; MAX_PLAYERS];
    for rel in 0..n {
        let pid = (actor_id as usize + rel) % n;
        ego[rel] = abs[pid];
    }
    ego
}

fn sample_gamma_approx(alpha: f32, rng_state: &mut u32) -> f32 {
    // Marsaglia-Tsang / Johnk simple positive Gamma(alpha, 1) sampler for Dirichlet noise
    let a = alpha.max(0.05);
    if a < 1.0 {
        let (ns, u) = next_rng(*rng_state);
        *rng_state = ns;
        let g = sample_gamma_approx(a + 1.0, rng_state);
        return g * (u.max(1e-9) as f32).powf(1.0 / a);
    }
    let d = a - 1.0 / 3.0;
    let c = 1.0 / (9.0 * d).sqrt();
    loop {
        let (ns1, u1) = next_rng(*rng_state);
        let (ns2, u2) = next_rng(ns1);
        *rng_state = ns2;
        let z = ((-2.0 * u1.max(1e-9).ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()) as f32;
        let v = (1.0 + c * z).powi(3);
        if v <= 0.0 {
            continue;
        }
        let (ns3, u) = next_rng(*rng_state);
        *rng_state = ns3;
        let u = u.max(1e-9) as f32;
        if u < 1.0 - 0.0331 * z.powi(4) || u.ln() < 0.5 * z * z + d * (1.0 - v + v.ln()) {
            return d * v;
        }
    }
}

fn add_dirichlet_noise(priors: &mut [f32], alpha: f32, eps: f32, rng_state: &mut u32) {
    if priors.len() <= 1 || eps <= 0.0 {
        return;
    }
    let mut noise = Vec::with_capacity(priors.len());
    let mut sum = 0.0f32;
    for _ in 0..priors.len() {
        let g = sample_gamma_approx(alpha, rng_state);
        noise.push(g);
        sum += g;
    }
    let inv = 1.0 / sum.max(1e-9);
    for (p, g) in priors.iter_mut().zip(noise.into_iter()) {
        *p = (1.0 - eps) * (*p) + eps * (g * inv);
    }
}

/// Runs multi-player PUCT MCTS from `root_state` and returns chosen action + training sample!
pub fn run_mcts(
    root_state: &GameState,
    net: &FastNet,
    cfg: &MctsConfig,
    rng_state: &mut u32,
) -> SearchResult {
    let n = root_state.players.len();
    let root_actor = get_acting_player_index(root_state).expect("non-terminal state");
    let root_actions = get_candidate_actions(root_state, rng_state);
    let root_state_feat = encode_state(root_state);
    let root_action_feats = encode_actions(root_state, &root_actions);

    // Fast path when only 1 legal action exists (e.g., forced step-move or power-gusto)
    if root_actions.len() == 1 {
        return SearchResult {
            chosen_action: root_actions[0],
            state_feat: root_state_feat,
            action_feats: root_action_feats,
            visit_policy: vec![1.0],
            root_actor,
        };
    }

    let (ego_v, mut root_priors) = net.evaluate(&root_state_feat, &root_action_feats, n);
    if cfg.dirichlet_eps > 0.0 {
        add_dirichlet_noise(&mut root_priors, cfg.dirichlet_alpha, cfg.dirichlet_eps, rng_state);
    }

    let mut nodes: Vec<MctsNode> = Vec::with_capacity(cfg.simulations + 2);
    let mut root = MctsNode::new(root_state.clone());
    root.actions = root_actions;
    root.children = vec![None; root.actions.len()];
    root.priors = root_priors;
    root.expanded = true;
    root.visits = 1;
    root.value_sum = ego_to_abs(&ego_v, root_actor, n);
    nodes.push(root);

    for _ in 0..cfg.simulations {
        let mut path: Vec<usize> = Vec::with_capacity(16);
        let mut curr = 0usize;

        // 1. Selection via multiplayer PUCT (each actor maximizes THEIR OWN seat's Q-value!)
        loop {
            path.push(curr);
            if nodes[curr].terminal_values.is_some() || !nodes[curr].expanded || nodes[curr].actions.is_empty() {
                break;
            }
            let actor = nodes[curr].actor_id.unwrap() as usize;
            let parent_sqrt = ((nodes[curr].visits.max(1)) as f32).sqrt();
            let mut best_child_slot = 0usize;
            let mut best_ucb = f32::NEG_INFINITY;

            for (i, &prior) in nodes[curr].priors.iter().enumerate() {
                let (q, child_visits) = match nodes[curr].children[i] {
                    Some(c_idx) => {
                        let cn = &nodes[c_idx];
                        let cv = cn.visits;
                        let q_val = if cv > 0 {
                            cn.value_sum[actor] / (cv as f32)
                        } else {
                            1.0 / (n as f32)
                        };
                        (q_val, cv)
                    }
                    None => (1.0 / (n as f32), 0),
                };
                let u = cfg.c_puct * prior * parent_sqrt / (1.0 + child_visits as f32);
                let score = q + u;
                if score > best_ucb {
                    best_ucb = score;
                    best_child_slot = i;
                }
            }

            if let Some(next_idx) = nodes[curr].children[best_child_slot] {
                curr = next_idx;
            } else {
                let action = nodes[curr].actions[best_child_slot];
                let mut next_state = apply_action(&nodes[curr].state, action)
                    .expect("candidate action must be legal");
                // Collapse forced 1-action transitions (e.g. non-fork movement steps) so every
                // MCTS tree level represents a genuine multi-option player decision!
                let mut auto_steps = 0u8;
                while !matches!(next_state.phase, GamePhase::GameOver { .. }) && auto_steps < 12 {
                    let forced = get_legal_actions(&next_state, 2);
                    if forced.len() == 1 {
                        apply_action_mut(&mut next_state, forced[0])
                            .expect("forced action must be legal");
                        auto_steps += 1;
                    } else {
                        break;
                    }
                }
                let new_idx = nodes.len();
                nodes.push(MctsNode::new(next_state));
                nodes[curr].children[best_child_slot] = Some(new_idx);
                curr = new_idx;
                path.push(curr);
                break;
            }
        }

        // 2. Expansion & Evaluation
        let leaf_vals = if let Some(tv) = nodes[curr].terminal_values {
            tv
        } else {
            let leaf_actor = nodes[curr].actor_id.unwrap();
            let cand = get_candidate_actions(&nodes[curr].state, rng_state);
            let sf = encode_state(&nodes[curr].state);
            let af = encode_actions(&nodes[curr].state, &cand);
            let (ev, priors) = net.evaluate(&sf, &af, n);
            nodes[curr].actions = cand;
            nodes[curr].children = vec![None; nodes[curr].actions.len()];
            nodes[curr].priors = priors;
            nodes[curr].expanded = true;
            ego_to_abs(&ev, leaf_actor, n)
        };

        // 3. Multiplayer Backup (every seat accumulates its own backed-up win probability!)
        for &node_idx in &path {
            nodes[node_idx].visits += 1;
            for p in 0..n {
                nodes[node_idx].value_sum[p] += leaf_vals[p];
            }
        }
    }

    // 4. Extract visit-count policy & sample/pick action
    let root_node = &nodes[0];
    let k = root_node.actions.len();
    let mut visits_f = Vec::with_capacity(k);
    let mut sum_v = 0.0f32;
    for i in 0..k {
        let v = root_node.children[i]
            .map(|c| nodes[c].visits as f32)
            .unwrap_or(0.0);
        visits_f.push(v);
        sum_v += v;
    }

    let visit_policy: Vec<f32> = if sum_v > 0.0 {
        visits_f.iter().map(|&v| v / sum_v).collect()
    } else {
        vec![1.0 / (k as f32); k]
    };

    let chosen_idx = if cfg.temperature <= 0.05 {
        let mut best_i = 0usize;
        let mut best_v = -1.0f32;
        for (i, &v) in visits_f.iter().enumerate() {
            if v > best_v {
                best_v = v;
                best_i = i;
            }
        }
        best_i
    } else {
        let inv_t = 1.0 / cfg.temperature;
        let mut weights: Vec<f32> = visits_f.iter().map(|&v| v.powf(inv_t)).collect();
        let wsum: f32 = weights.iter().sum();
        if wsum <= 0.0 {
            0
        } else {
            let (ns, r) = next_rng(*rng_state);
            *rng_state = ns;
            let mut thresh = (r as f32) * wsum;
            let mut pick = k - 1;
            for (i, w) in weights.drain(..).enumerate() {
                thresh -= w;
                if thresh <= 0.0 {
                    pick = i;
                    break;
                }
            }
            pick
        }
    };

    SearchResult {
        chosen_action: root_node.actions[chosen_idx],
        state_feat: root_state_feat,
        action_feats: root_action_feats,
        visit_policy,
        root_actor,
    }
}
