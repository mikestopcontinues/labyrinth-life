use crate::encoder::{
    encode_actions, encode_state, get_candidate_actions, ACTION_DIM, MAX_PLAYERS, STATE_DIM,
};
use crate::fast_net::FastNet;
use labyrinth_deck::{next_rng, shuffle_in_place};
use labyrinth_rules::engine::{
    apply_action, apply_action_mut, get_acting_player_index, get_legal_actions,
};
use labyrinth_rules::types::{GameAction, GamePhase, GameState, PlayerId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlphaZeroTier {
    Novice,
    Casual,
    Club,
    Expert,
    Master,
}

impl AlphaZeroTier {
    pub const ALL: [AlphaZeroTier; 5] = [
        AlphaZeroTier::Novice,
        AlphaZeroTier::Casual,
        AlphaZeroTier::Club,
        AlphaZeroTier::Expert,
        AlphaZeroTier::Master,
    ];

    pub fn from_difficulty_str(s: &str) -> Option<Self> {
        match s {
            "az-novice" => Some(Self::Novice),
            "az-casual" => Some(Self::Casual),
            "az-club" => Some(Self::Club),
            "az-expert" | "alphazero" => Some(Self::Expert),
            "az-master" => Some(Self::Master),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Novice => "az-novice",
            Self::Casual => "az-casual",
            Self::Club => "az-club",
            Self::Expert => "az-expert",
            Self::Master => "az-master",
        }
    }

    pub const fn mcts_config(self) -> MctsConfig {
        match self {
            Self::Novice => MctsConfig {
                simulations: 0,
                determinizations: 1,
                c_puct: 1.4,
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.0,
                temperature: 1.35,
            },
            Self::Casual => MctsConfig {
                simulations: 12,
                determinizations: 1,
                c_puct: 1.4,
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.0,
                temperature: 0.70,
            },
            Self::Club => MctsConfig {
                simulations: 40,
                determinizations: 1,
                c_puct: 1.4,
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.0,
                temperature: 0.30,
            },
            Self::Expert => MctsConfig {
                simulations: 96,
                determinizations: 2,
                c_puct: 1.4,
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.0,
                temperature: 0.08,
            },
            Self::Master => MctsConfig {
                simulations: 160,
                determinizations: 2,
                c_puct: 1.4,
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.0,
                temperature: 0.0,
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MctsConfig {
    /// Simulations per determinization (`0` = Policy-Only Novice mode: 1 network eval, no tree search).
    pub simulations: usize,
    /// Number of independent Root Determinizations (ISMCTS) to average visits across (`>= 1`).
    pub determinizations: usize,
    pub c_puct: f32,
    pub dirichlet_alpha: f32,
    pub dirichlet_eps: f32,
    pub temperature: f32,
}

impl Default for MctsConfig {
    fn default() -> Self {
        Self {
            simulations: 48,
            determinizations: 1,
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
    /// Cumulative backed-up win probability for each absolute seat `0..N-1`.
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

/// Root Determinization (ISMCTS): shuffles all cards hidden from `root_actor`
/// (the draw pile + every opponent's hand) while preserving all public information
/// (board, discard pile, all public Goal cards, scores, explorers, and `root_actor`'s own hand).
pub fn determinize_hidden_info(
    state: &GameState,
    root_actor: PlayerId,
    rng_state: &mut u32,
) -> GameState {
    let mut det = state.clone();
    let mut hidden_pool = Vec::with_capacity(det.draw_pile.len() + 25);
    hidden_pool.extend_from_slice(&det.draw_pile);
    for p in &det.players {
        if p.id != root_actor {
            hidden_pool.extend_from_slice(&p.hand);
        }
    }
    shuffle_in_place(&mut hidden_pool, rng_state);

    let mut cursor = 0usize;
    for p in &mut det.players {
        if p.id != root_actor {
            let hlen = p.hand.len();
            p.hand.clear();
            p.hand.extend_from_slice(&hidden_pool[cursor..cursor + hlen]);
            cursor += hlen;
        }
    }
    det.draw_pile.clear();
    det.draw_pile.extend_from_slice(&hidden_pool[cursor..]);
    let (ns, _) = next_rng(*rng_state);
    *rng_state = ns;
    det.rng_state = ns;
    det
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

#[inline]
fn ego_to_abs(ego: &[f32; MAX_PLAYERS], actor_id: PlayerId, n: usize) -> [f32; MAX_PLAYERS] {
    let mut abs = [0.0f32; MAX_PLAYERS];
    for rel in 0..n {
        let pid = (actor_id as usize + rel) % n;
        abs[pid] = ego[rel];
    }
    abs
}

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
        let z =
            ((-2.0 * u1.max(1e-9).ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()) as f32;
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

fn select_index_from_weights(weights_in: &[f32], temperature: f32, rng_state: &mut u32) -> usize {
    let k = weights_in.len();
    if k <= 1 {
        return 0;
    }
    if temperature <= 0.05 {
        let mut best_i = 0usize;
        let mut best_v = f32::NEG_INFINITY;
        for (i, &v) in weights_in.iter().enumerate() {
            if v > best_v {
                best_v = v;
                best_i = i;
            }
        }
        return best_i;
    }

    let inv_t = 1.0 / temperature;
    let weights: Vec<f32> = weights_in
        .iter()
        .map(|&v| v.max(0.0).powf(inv_t))
        .collect();
    let wsum: f32 = weights.iter().sum();
    if wsum <= 0.0 {
        return 0;
    }
    let (ns, r) = next_rng(*rng_state);
    *rng_state = ns;
    let mut thresh = (r as f32) * wsum;
    for (i, w) in weights.into_iter().enumerate() {
        thresh -= w;
        if thresh <= 0.0 {
            return i;
        }
    }
    k - 1
}

fn run_single_determinized_tree(
    det_root: GameState,
    root_actor: PlayerId,
    root_actions: &[GameAction],
    ego_v: [f32; MAX_PLAYERS],
    mut root_priors: Vec<f32>,
    net: &FastNet,
    cfg: &MctsConfig,
    rng_state: &mut u32,
) -> Vec<f32> {
    let n = det_root.players.len();
    if cfg.dirichlet_eps > 0.0 {
        add_dirichlet_noise(
            &mut root_priors,
            cfg.dirichlet_alpha,
            cfg.dirichlet_eps,
            rng_state,
        );
    }

    let mut nodes: Vec<MctsNode> = Vec::with_capacity(cfg.simulations + 2);
    let mut root = MctsNode::new(det_root);
    root.actions = root_actions.to_vec();
    root.children = vec![None; root.actions.len()];
    root.priors = root_priors;
    root.expanded = true;
    root.visits = 1;
    root.value_sum = ego_to_abs(&ego_v, root_actor, n);
    nodes.push(root);

    for _ in 0..cfg.simulations {
        let mut path: Vec<usize> = Vec::with_capacity(16);
        let mut curr = 0usize;

        // 1. Selection via multiplayer PUCT
        loop {
            path.push(curr);
            if nodes[curr].terminal_values.is_some()
                || !nodes[curr].expanded
                || nodes[curr].actions.is_empty()
            {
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
                // Collapse forced 1-action transitions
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

        // 3. Multiplayer Backup
        for &node_idx in &path {
            nodes[node_idx].visits += 1;
            for p in 0..n {
                nodes[node_idx].value_sum[p] += leaf_vals[p];
            }
        }
    }

    let root_node = &nodes[0];
    (0..root_node.actions.len())
        .map(|i| {
            root_node.children[i]
                .map(|c| nodes[c].visits as f32)
                .unwrap_or(0.0)
        })
        .collect()
}

/// Runs fair Information-Set Determinized Multiplayer PUCT MCTS from `root_state`.
/// - When `cfg.simulations == 0`, runs fast Policy-Only sampling (Novice mode).
/// - When `cfg.determinizations > 1`, averages root visit counts across multiple fair worlds.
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

    if root_actions.len() == 1 {
        return SearchResult {
            chosen_action: root_actions[0],
            state_feat: root_state_feat,
            action_feats: root_action_feats,
            visit_policy: vec![1.0],
            root_actor,
        };
    }

    let (ego_v, root_priors) = net.evaluate(&root_state_feat, &root_action_feats, n);

    // Policy-Only fast mode (Novice difficulty: 0 tree simulations)
    if cfg.simulations == 0 {
        let chosen_idx = select_index_from_weights(&root_priors, cfg.temperature, rng_state);
        return SearchResult {
            chosen_action: root_actions[chosen_idx],
            state_feat: root_state_feat,
            action_feats: root_action_feats,
            visit_policy: root_priors,
            root_actor,
        };
    }

    let k = root_actions.len();
    let dets = cfg.determinizations.max(1);
    let mut agg_visits = vec![0.0f32; k];
    for _ in 0..dets {
        let det_root = determinize_hidden_info(root_state, root_actor, rng_state);
        let visits = run_single_determinized_tree(
            det_root,
            root_actor,
            &root_actions,
            ego_v,
            root_priors.clone(),
            net,
            cfg,
            rng_state,
        );
        for i in 0..k {
            agg_visits[i] += visits[i];
        }
    }

    let sum_v: f32 = agg_visits.iter().sum();
    let visit_policy: Vec<f32> = if sum_v > 0.0 {
        agg_visits.iter().map(|&v| v / sum_v).collect()
    } else {
        vec![1.0 / (k as f32); k]
    };
    let chosen_idx = select_index_from_weights(&agg_visits, cfg.temperature, rng_state);

    SearchResult {
        chosen_action: root_actions[chosen_idx],
        state_feat: root_state_feat,
        action_feats: root_action_feats,
        visit_policy,
        root_actor,
    }
}
