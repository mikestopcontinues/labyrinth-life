use crate::encoder::{
    encode_state_and_actions_legal, get_candidate_actions, ACTION_DIM, MAX_PLAYERS, STATE_DIM,
};
use crate::fast_net::FastNet;
use core::future::Future;
use core::hash::{BuildHasherDefault, Hasher};
use core::pin::pin;
use std::collections::HashMap;
use core::task::{Context, Poll, Waker};
use lablife_core::{next_rng, shuffle_in_place};
use lablife_rules::engine::{
    apply_action, apply_action_mut, get_acting_player_index, get_legal_actions,
};
use lablife_rules::types::{
    GameAction, GamePhase, GameState, GoalSwapMode, GoalSwapSource, PlayerId,
};

/// Output of one evaluated state: `(ego_value_probs, raw_action_logits, policy_priors)`.
pub type EvalOutput = ([f32; MAX_PLAYERS], Vec<f32>, Vec<f32>);

/// Zero-runtime async leaf evaluator trait (`wasm32`-safe, zero `tokio` dependency).
/// `FastNet` implements it synchronously via `core::future::ready`; the Metal GPU server
/// suspends cooperative game fibers across 300+ concurrent games to fill `B=256..512` GPU batches.
pub trait AsyncLeafEvaluator {
    fn eval_batch<'a>(
        &'a self,
        states: &'a [[f32; STATE_DIM]],
        actions: &'a [&'a [[f32; ACTION_DIM]]],
        player_count: usize,
    ) -> impl Future<Output = Vec<EvalOutput>> + 'a;

    /// Zero-copy owned-buffer variant: callers that already own `Vec<Vec<[f32; ACTION_DIM]>>`
    /// hand ownership directly to `GpuEvalServer`, avoiding per-leaf `a.to_vec()` copies.
    fn eval_batch_owned(
        &self,
        states: Vec<[f32; STATE_DIM]>,
        actions: Vec<Vec<[f32; ACTION_DIM]>>,
        player_count: usize,
    ) -> impl Future<Output = Vec<EvalOutput>> + '_ {
        async move {
            let slices: Vec<&[[f32; ACTION_DIM]]> = actions.iter().map(std::vec::Vec::as_slice).collect();
            self.eval_batch(&states, &slices, player_count).await
        }
    }
}

impl AsyncLeafEvaluator for FastNet {
    #[inline]
    fn eval_batch<'a>(
        &'a self,
        states: &'a [[f32; STATE_DIM]],
        actions: &'a [&'a [[f32; ACTION_DIM]]],
        player_count: usize,
    ) -> impl Future<Output = Vec<EvalOutput>> + 'a {
        core::future::ready(self.evaluate_batch(states, actions, player_count))
    }
}

#[inline]
fn poll_ready_once<F: Future>(fut: F) -> F::Output {
    let mut cx = Context::from_waker(Waker::noop());
    let mut pinned = pin!(fut);
    loop {
        if let Poll::Ready(out) = pinned.as_mut().poll(&mut cx) {
            return out;
        }
    }
}

#[inline]
fn uniform_eval_output(n: usize, k: usize) -> EvalOutput {
    let mut eq = [0.0f32; MAX_PLAYERS];
    let share = 1.0 / (n.max(1) as f32);
    for v in eq.iter_mut().take(n.min(MAX_PLAYERS)) {
        *v = share;
    }
    let p = if k > 0 { 1.0 / (k as f32) } else { 0.0 };
    (eq, vec![0.0; k], vec![p; k])
}

const GUMBEL_LEAF_CHUNK: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlphaZeroTier {
    Novice,
    Casual,
    Club,
    Expert,
    Master,
    Oracle,
}

impl AlphaZeroTier {
    pub const ALL: [AlphaZeroTier; 6] = [
        AlphaZeroTier::Novice,
        AlphaZeroTier::Casual,
        AlphaZeroTier::Club,
        AlphaZeroTier::Expert,
        AlphaZeroTier::Master,
        AlphaZeroTier::Oracle,
    ];

    pub fn from_difficulty_str(s: &str) -> Option<Self> {
        match s {
            "az-novice" => Some(Self::Novice),
            "az-casual" => Some(Self::Casual),
            "az-club" => Some(Self::Club),
            "az-expert" | "alphazero" => Some(Self::Expert),
            "az-master" => Some(Self::Master),
            "az-oracle" => Some(Self::Oracle),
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
            Self::Oracle => "az-oracle",
        }
    }

    pub const fn strategy(self) -> SearchStrategy {
        match self {
            Self::Novice => SearchStrategy::Direct { temperature: 1.35 },
            Self::Casual => SearchStrategy::Puct {
                simulations: 12,
                determinizations: 1,
                c_puct: 1.4,
                fpu_reduction: 0.24,
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.0,
                temperature: 0.65,
                prune_policy_target: false,
            },
            Self::Club => SearchStrategy::Gumbel {
                simulations: 48,
                determinizations: 1,
                top_k: 12,
                c_puct: 1.4,
                fpu_reduction: 0.24,
                temperature: 0.22,
                gumbel_noise: false,
                fast_argmax_clinch: false,
            },
            Self::Expert => SearchStrategy::Gumbel {
                simulations: 96,
                determinizations: 2,
                top_k: 16,
                c_puct: 1.4,
                fpu_reduction: 0.24,
                temperature: 0.05,
                gumbel_noise: false,
                fast_argmax_clinch: false,
            },
            Self::Master => SearchStrategy::Gumbel {
                simulations: 240,
                determinizations: 2,
                top_k: 16,
                c_puct: 1.4,
                fpu_reduction: 0.24,
                temperature: 0.0,
                gumbel_noise: false,
                fast_argmax_clinch: false,
            },
            Self::Oracle => SearchStrategy::Gumbel {
                simulations: 384,
                determinizations: 2,
                top_k: 16,
                c_puct: 1.4,
                fpu_reduction: 0.24,
                temperature: 0.0,
                gumbel_noise: false,
                fast_argmax_clinch: false,
            },
        }
    }

    pub const fn mcts_config(self) -> MctsConfig {
        MctsConfig::from_strategy(self.strategy(), false)
    }
}

/// Algebraic search mode eliminating contradictory boolean flag combinations (`use_gumbel`,
/// `gumbel_noise`, `prune_policy_target`, `fast_argmax_clinch`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SearchStrategy {
    /// Policy-only single network evaluation (no tree search).
    Direct { temperature: f32 },
    /// Standard FPU-PUCT with optional root Dirichlet noise and `KataGo` policy pruning.
    Puct {
        simulations: usize,
        determinizations: usize,
        c_puct: f32,
        fpu_reduction: f32,
        dirichlet_alpha: f32,
        dirichlet_eps: f32,
        temperature: f32,
        prune_policy_target: bool,
    },
    /// Danihelka Gumbel Top-K Sequential Halving + completed-Q policy improvement.
    Gumbel {
        simulations: usize,
        determinizations: usize,
        top_k: usize,
        c_puct: f32,
        fpu_reduction: f32,
        temperature: f32,
        gumbel_noise: bool,
        fast_argmax_clinch: bool,
    },
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy)]
pub struct MctsConfig {
    /// Simulations per determinization (`0` = Policy-Only Novice mode: 1 network eval, no tree search).
    pub simulations: usize,
    /// Number of independent Root Determinizations (ISMCTS) to average across (`>= 1`).
    pub determinizations: usize,
    pub c_puct: f32,
    /// Parent-value First-Play Urgency (FPU) reduction for unvisited interior children.
    pub fpu_reduction: f32,
    pub dirichlet_alpha: f32,
    pub dirichlet_eps: f32,
    pub temperature: f32,
    /// When `true`, uses Gumbel Top-k Sequential Halving + completed-Q policy improvement target.
    pub use_gumbel: bool,
    pub gumbel_top_k: usize,
    /// Add Gumbel(0, 1) exploration noise at root (true in self-play, false in deterministic eval).
    pub gumbel_noise: bool,
    /// KataGo-style policy target pruning & sharpening for PUCT self-play targets.
    pub prune_policy_target: bool,
    /// When `true`, always populate `SearchResult::{state_feat, action_feats}`.
    pub record_features: bool,
    /// When `true`, enables Gumbel early clinching on deterministic eval matches.
    pub fast_argmax_clinch: bool,
}

impl MctsConfig {
    pub const fn from_strategy(strategy: SearchStrategy, record_features: bool) -> Self {
        match strategy {
            SearchStrategy::Direct { temperature } => Self {
                simulations: 0,
                determinizations: 1,
                c_puct: 1.4,
                fpu_reduction: 0.24,
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.0,
                temperature,
                use_gumbel: false,
                gumbel_top_k: 16,
                gumbel_noise: false,
                prune_policy_target: false,
                record_features,
                fast_argmax_clinch: false,
            },
            SearchStrategy::Puct {
                simulations,
                determinizations,
                c_puct,
                fpu_reduction,
                dirichlet_alpha,
                dirichlet_eps,
                temperature,
                prune_policy_target,
            } => Self {
                simulations,
                determinizations,
                c_puct,
                fpu_reduction,
                dirichlet_alpha,
                dirichlet_eps,
                temperature,
                use_gumbel: false,
                gumbel_top_k: 16,
                gumbel_noise: false,
                prune_policy_target,
                record_features,
                fast_argmax_clinch: false,
            },
            SearchStrategy::Gumbel {
                simulations,
                determinizations,
                top_k,
                c_puct,
                fpu_reduction,
                temperature,
                gumbel_noise,
                fast_argmax_clinch,
            } => Self {
                simulations,
                determinizations,
                c_puct,
                fpu_reduction,
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.0,
                temperature,
                use_gumbel: true,
                gumbel_top_k: top_k,
                gumbel_noise,
                prune_policy_target: false,
                record_features,
                fast_argmax_clinch,
            },
        }
    }

    pub const fn strategy(&self) -> SearchStrategy {
        if self.simulations == 0 {
            SearchStrategy::Direct {
                temperature: self.temperature,
            }
        } else if self.use_gumbel {
            SearchStrategy::Gumbel {
                simulations: self.simulations,
                determinizations: self.determinizations,
                top_k: self.gumbel_top_k,
                c_puct: self.c_puct,
                fpu_reduction: self.fpu_reduction,
                temperature: self.temperature,
                gumbel_noise: self.gumbel_noise,
                fast_argmax_clinch: self.fast_argmax_clinch,
            }
        } else {
            SearchStrategy::Puct {
                simulations: self.simulations,
                determinizations: self.determinizations,
                c_puct: self.c_puct,
                fpu_reduction: self.fpu_reduction,
                dirichlet_alpha: self.dirichlet_alpha,
                dirichlet_eps: self.dirichlet_eps,
                temperature: self.temperature,
                prune_policy_target: self.prune_policy_target,
            }
        }
    }
}

impl Default for MctsConfig {
    fn default() -> Self {
        Self {
            simulations: 64,
            determinizations: 1,
            c_puct: 1.45,
            fpu_reduction: 0.24,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.25,
            temperature: 1.0,
            use_gumbel: false,
            gumbel_top_k: 16,
            gumbel_noise: false,
            prune_policy_target: false,
            record_features: true,
            fast_argmax_clinch: false,
        }
    }
}

pub struct SearchResult {
    pub chosen_action: GameAction,
    pub state_feat: [f32; STATE_DIM],
    pub action_feats: Vec<[f32; ACTION_DIM]>,
    pub visit_policy: Vec<f32>,
    /// Ego-frame backed-up root win probability vector from MCTS (used for TD-lambda value bootstrapping).
    pub root_value: [f32; MAX_PLAYERS],
    pub root_actor: PlayerId,
    /// Search discovery gain: `KL(pi_MCTS` || `pi_prior`) across root actions.
    pub kl_policy_prior: f32,
    /// True when MCTS top-1 action differs from 0-sim policy prior top-1.
    pub prior_top1_overthrown: bool,
    /// Spread between best visited child Q and median visited child Q (proving choice matters).
    pub q_spread: f32,
}

struct MctsNode {
    state: GameState,
    actor_id: Option<PlayerId>,
    actions: Vec<GameAction>,
    logits: Vec<f32>,
    priors: Vec<f32>,
    eval_ego_v: [f32; MAX_PLAYERS],
    children: Vec<Option<usize>>,
    visits: u32,
    in_flight: u16,
    auto_steps: u8,
    noised_priors: bool,
    /// Cumulative backed-up win probability for each absolute seat `0..N-1`.
    value_sum: [f32; MAX_PLAYERS],
    expanded: bool,
    terminal_values: Option<[f32; MAX_PLAYERS]>,
}

impl MctsNode {
    fn new(state: GameState) -> Self {
        Self::new_with_auto_steps(state, 0)
    }

    fn new_with_auto_steps(state: GameState, auto_steps: u8) -> Self {
        let terminal_values = terminal_outcome(&state);
        let actor_id = get_acting_player_index(&state);
        Self {
            state,
            actor_id,
            actions: Vec::new(),
            logits: Vec::new(),
            priors: Vec::new(),
            eval_ego_v: [0.0; MAX_PLAYERS],
            children: Vec::new(),
            visits: 0,
            in_flight: 0,
            auto_steps,
            noised_priors: false,
            value_sum: [0.0; MAX_PLAYERS],
            expanded: terminal_values.is_some(),
            terminal_values,
        }
    }
}

/// Optional within-turn tree cache enabling zero-waste subtree reuse across consecutive phases
/// of the same player's turn (`ChooseTurnOrder -> PlayCard -> ChoosePower -> ResolvePower`)
/// whenever no hidden cards have been drawn or revealed.
#[derive(Default)]
pub struct MctsSession {
    trees: Vec<CachedTree>,
    last_actor: Option<PlayerId>,
    last_turn: u32,
    last_draw_len: usize,
    last_discard_len: usize,
    last_goals: [Option<lablife_core::CardId>; MAX_PLAYERS],
}

struct CachedTree {
    nodes: Vec<MctsNode>,
    root_idx: usize,
    /// Number of forced 1-action steps that MCTS already fast-forwarded inside `nodes[root_idx]`
    /// via `advance_forced_child`. Kept parked across real forced 1-action steps until the live
    /// game catches up (`pending_auto_steps == 0`), where `public_and_actor_state_eq` verifies
    /// exact state identity before reusing the subtree.
    pending_auto_steps: u8,
}

/// Lightweight stack snapshot of pre-action metadata needed by `MctsSession::advance_after_action_meta`
/// (replaces full `GameState::clone()` on every real move in eval/self-play!).
#[derive(Debug, Clone, Copy)]
pub struct SessionPrevMeta {
    pub actor: Option<PlayerId>,
    pub turn: u32,
    pub draw_len: usize,
    pub discard_len: usize,
    pub goals: [Option<lablife_core::CardId>; MAX_PLAYERS],
}

#[inline]
fn capture_all_goals(state: &GameState) -> [Option<lablife_core::CardId>; MAX_PLAYERS] {
    let mut goals = [None; MAX_PLAYERS];
    for p in &state.players {
        goals[p.id as usize] = p.goal_card_id;
    }
    goals
}

use crate::mcts_state::public_and_actor_state_eq;

impl SessionPrevMeta {
    #[inline]
    pub fn capture(state: &GameState) -> Self {
        Self {
            actor: get_acting_player_index(state),
            turn: state.turn,
            draw_len: state.draw_pile.len(),
            discard_len: state.discard_pile.len(),
            goals: capture_all_goals(state),
        }
    }
}

impl MctsSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.trees.clear();
        self.last_actor = None;
    }

    /// Call right after `chosen_action` is applied to advance cached subtrees cleanly.
    pub fn advance_after_action(&mut self, prev_state: &GameState, chosen_action: GameAction, next_state: &GameState) {
        self.advance_after_action_meta(SessionPrevMeta::capture(prev_state), chosen_action, next_state);
    }

    /// Zero-clone variant using a pre-captured `SessionPrevMeta`.
    pub fn advance_after_action_meta(&mut self, prev: SessionPrevMeta, chosen_action: GameAction, next_state: &GameState) {
        if self.trees.is_empty() {
            self.last_actor = None;
            return;
        }
        let next_actor = get_acting_player_index(next_state);
        if prev.actor != next_actor
            || prev.turn != next_state.turn
            || prev.draw_len != next_state.draw_pile.len()
            || prev.discard_len != next_state.discard_pile.len()
        {
            self.clear();
            return;
        }
        if let Some(pid) = next_actor {
            let next_goals = capture_all_goals(next_state);
            if prev.goals != next_goals {
                self.clear();
                return;
            }
            let mut next_trees = Vec::with_capacity(self.trees.len());
            for mut t in self.trees.drain(..) {
                if t.pending_auto_steps > 0 {
                    t.pending_auto_steps -= 1;
                    if t.pending_auto_steps > 0
                        || t.nodes[t.root_idx].state.phase == next_state.phase
                    {
                        next_trees.push(t);
                    }
                    continue;
                }
                let r = &t.nodes[t.root_idx];
                if let Some(slot) = r.actions.iter().position(|&a| a == chosen_action)
                    && let Some(child_idx) = r.children[slot]
                {
                    let child = &t.nodes[child_idx];
                    if child.auto_steps == 0 {
                        if child.state.phase == next_state.phase {
                            t.root_idx = child_idx;
                            t.pending_auto_steps = 0;
                            next_trees.push(t);
                        }
                    } else {
                        // MCTS fast-forwarded `child.auto_steps` forced 1-action steps ahead of
                        // `next_state`; park the subtree until those forced steps execute live.
                        t.root_idx = child_idx;
                        t.pending_auto_steps = child.auto_steps;
                        next_trees.push(t);
                    }
                }
            }
            self.trees = next_trees;
            self.last_actor = Some(pid);
            self.last_turn = next_state.turn;
            self.last_draw_len = next_state.draw_pile.len();
            self.last_discard_len = next_state.discard_pile.len();
            self.last_goals = next_goals;
        } else {
            self.clear();
        }
    }

    fn matches_state(&self, state: &GameState, actor: PlayerId) -> bool {
        !self.trees.is_empty()
            && self.last_actor == Some(actor)
            && self.last_turn == state.turn
            && self.last_draw_len == state.draw_pile.len()
            && self.last_discard_len == state.discard_pile.len()
            && self.last_goals == capture_all_goals(state)
    }

    /// Non-destructive peek for cached root evaluation metadata (`actions, ego_v, logits, priors`)
    /// so forced 1-action roots can never accidentally destroy parked subtrees.
    #[allow(clippy::type_complexity)]
    fn peek_cached_root_eval(
        &self,
        root_state: &GameState,
        root_actor: PlayerId,
    ) -> Option<(Vec<GameAction>, [f32; MAX_PLAYERS], Vec<f32>, Vec<f32>)> {
        if !self.matches_state(root_state, root_actor) {
            return None;
        }
        self.trees.iter().find_map(|ct| {
            if ct.pending_auto_steps != 0 {
                return None;
            }
            let r = &ct.nodes[ct.root_idx];
            if r.expanded
                && !r.noised_priors
                && !r.actions.is_empty()
                && r.logits.len() == r.actions.len()
                && r.priors.len() == r.actions.len()
                && public_and_actor_state_eq(&r.state, root_state, root_actor)
            {
                Some((
                    r.actions.clone(),
                    r.eval_ego_v,
                    r.logits.clone(),
                    r.priors.clone(),
                ))
            } else {
                None
            }
        })
    }

    /// Consumes matching ready (`pending_auto_steps == 0`) subtrees for a real multi-action search.
    fn take_matching_trees(
        &mut self,
        root_state: &GameState,
        root_actor: PlayerId,
    ) -> Vec<CachedTree> {
        if self.matches_state(root_state, root_actor) {
            std::mem::take(&mut self.trees)
                .into_iter()
                .filter(|ct| {
                    ct.pending_auto_steps == 0
                        && public_and_actor_state_eq(
                            &ct.nodes[ct.root_idx].state,
                            root_state,
                            root_actor,
                        )
                })
                .collect()
        } else {
            self.clear();
            Vec::new()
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
    for (rel, &val) in ego.iter().take(n).enumerate() {
        let pid = (actor_id as usize + rel) % n;
        abs[pid] = val;
    }
    abs
}

#[inline]
pub fn abs_to_ego(abs: &[f32; MAX_PLAYERS], actor_id: PlayerId, n: usize) -> [f32; MAX_PLAYERS] {
    let mut ego = [0.0f32; MAX_PLAYERS];
    for (rel, slot) in ego.iter_mut().take(n).enumerate() {
        let pid = (actor_id as usize + rel) % n;
        *slot = abs[pid];
    }
    ego
}

#[inline]
fn sample_gumbel(rng_state: &mut u32) -> f32 {
    let (ns, u) = next_rng(*rng_state);
    *rng_state = ns;
    lablife_nn::sample_gumbel_from_unit((u as f32).clamp(1e-6, 1.0 - 1e-6))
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
    for (p, g) in priors.iter_mut().zip(noise) {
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
            if v.is_finite() && v > best_v {
                best_v = v;
                best_i = i;
            }
        }
        return best_i;
    }

    let inv_t = 1.0 / temperature;
    let max_w = weights_in
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .fold(0.0f32, f32::max);
    if !max_w.is_finite() || max_w <= 0.0 {
        return 0;
    }
    let weights: Vec<f32> = weights_in
        .iter()
        .map(|&v| {
            if v.is_finite() && v > 0.0 {
                (v / max_w).powf(inv_t)
            } else {
                0.0
            }
        })
        .collect();
    let wsum: f32 = weights.iter().sum();
    if !wsum.is_finite() || wsum <= 0.0 {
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

#[inline]
fn advance_forced_child(parent_state: &GameState, action: GameAction) -> (GameState, u8) {
    let Ok(mut next_state) = apply_action(parent_state, action) else {
        return (parent_state.clone(), 0);
    };
    let mut auto_steps = 0u8;
    while !matches!(next_state.phase, GamePhase::GameOver { .. }) && auto_steps < 12 {
        // Interior ChooseVoidGoal must NOT peek at determinized draw_pile[0] via hindsight branching!
        // Resolve interior ChooseVoidGoal via public board-match expectation (+ public Crossroads if Crossroads3).
        if let GamePhase::ChooseVoidGoal { player_id, .. } = next_state.phase {
            let p = &next_state.players[player_id as usize];
            let cur_m = crate::heuristic::count_board_goal_matches(&next_state, p) as f32;
            let want_swap = if next_state.ruleset.goal_swap_mode == GoalSwapMode::Crossroads3
                && !next_state.crossroads_cards.is_empty()
            {
                let best_cr = next_state
                    .crossroads_cards
                    .iter()
                    .map(|&cid| crate::heuristic::count_board_matches_for_card(&next_state, cid))
                    .max()
                    .unwrap_or(0) as f32;
                best_cr > cur_m
            } else if next_state.ruleset.goal_swap_mode == GoalSwapMode::Draw2Pick1 {
                let exp_best2 = 0.312 * (next_state.board.len() as f32);
                cur_m + 0.35 < exp_best2
            } else {
                let exp_rand = 0.2353 * (next_state.board.len() as f32);
                cur_m + 0.5 < exp_rand
            };
            let forced = get_legal_actions(&next_state, 4);
            let chosen = if want_swap
                && forced.contains(&GameAction::ChooseVoidGoal { swap_goal: true })
            {
                GameAction::ChooseVoidGoal { swap_goal: true }
            } else {
                GameAction::ChooseVoidGoal { swap_goal: false }
            };
            if apply_action_mut(&mut next_state, chosen).is_err() {
                break;
            }
            auto_steps += 1;
            continue;
        }
        if let GamePhase::SelectSwappedGoal {
            player_id,
            ref source,
            ..
        } = next_state.phase
        {
            let cands: Vec<lablife_core::CardId> = match source {
                GoalSwapSource::Crossroads => next_state.crossroads_cards.clone(),
                GoalSwapSource::Drawn(c) => c.clone(),
            };
            if let Some(&best_cid) = cands.iter().max_by(|&&a, &&b| {
                let ma = crate::heuristic::count_board_matches_for_card(&next_state, a);
                let mb = crate::heuristic::count_board_matches_for_card(&next_state, b);
                ma.cmp(&mb).then_with(|| {
                    let steps = lablife_rules::types::STEPS_PER_MOVE;
                    let ex_opt = next_state.players[player_id as usize].explorer;
                    let oa = ex_opt
                        .and_then(|ex| {
                            apply_action(&next_state, GameAction::SelectSwappedGoal { card_id: a })
                                .ok()
                                .map(|s| {
                                    crate::heuristic::evaluate_move_outlook(
                                        &s, player_id, ex, steps, true, 1,
                                    )
                                })
                        })
                        .unwrap_or(0.0);
                    let ob = ex_opt
                        .and_then(|ex| {
                            apply_action(&next_state, GameAction::SelectSwappedGoal { card_id: b })
                                .ok()
                                .map(|s| {
                                    crate::heuristic::evaluate_move_outlook(
                                        &s, player_id, ex, steps, true, 1,
                                    )
                                })
                        })
                        .unwrap_or(0.0);
                    oa.total_cmp(&ob)
                })
            }) {
                if apply_action_mut(
                    &mut next_state,
                    GameAction::SelectSwappedGoal { card_id: best_cid },
                )
                .is_err()
                {
                    break;
                }
                auto_steps += 1;
                continue;
            }
        }
        let forced = get_legal_actions(&next_state, 2);
        if forced.len() == 1 {
            if apply_action_mut(&mut next_state, forced[0]).is_err() {
                break;
            }
            auto_steps += 1;
        } else {
            break;
        }
    }
    (next_state, auto_steps)
}

#[inline]
fn actor_val_sum(is_twin: bool, value_sum: &[f32; MAX_PLAYERS], actor: usize) -> f32 {
    if is_twin { value_sum[actor] + value_sum[actor ^ 2] } else { value_sum[actor] }
}

#[inline]
fn select_puct_slot(
    nodes: &[MctsNode],
    node_idx: usize,
    actor: usize,
    c_puct: f32,
    fpu_reduction: f32,
) -> usize {
    let node = &nodes[node_idx];
    let is_twin = node.state.is_twin_explorers;
    let total_v = (node.visits + node.in_flight as u32).max(1) as f32;
    let parent_sqrt = total_v.sqrt();
    let parent_q = if node.visits > 0 {
        actor_val_sum(is_twin, &node.value_sum, actor) / (node.visits as f32)
    } else if is_twin {
        0.5
    } else {
        1.0 / (node.state.players.len().max(1) as f32)
    };
    let fpu_q = (parent_q - fpu_reduction).clamp(0.0, 1.0);

    let mut best_slot = 0usize;
    let mut best_ucb = f32::NEG_INFINITY;
    for (i, &prior) in node.priors.iter().enumerate() {
        let (q, cv) = match node.children[i] {
            Some(c_idx) => {
                let cn = &nodes[c_idx];
                let eff_v = cn.visits + cn.in_flight as u32;
                if cn.visits > 0 {
                    let base_q = actor_val_sum(is_twin, &cn.value_sum, actor) / (cn.visits as f32);
                    let vl_q = (base_q - 0.04 * (cn.in_flight as f32)).max(0.0);
                    (vl_q, eff_v)
                } else {
                    let vl_q = (fpu_q - 0.04 * (cn.in_flight as f32)).max(0.0);
                    (vl_q, eff_v)
                }
            }
            None => (fpu_q, 0),
        };
        let u = c_puct * prior * parent_sqrt / (1.0 + cv as f32);
        let sc = q + u;
        if sc > best_ucb {
            best_ucb = sc;
            best_slot = i;
        }
    }
    best_slot
}

/// Zero-overhead identity hasher for pre-hashed 128-bit `(u64, u64)` keys (eliminates SipHash-1-3).
#[derive(Default)]
struct PrehashedU64Hasher(u64);

impl Hasher for PrehashedU64Hasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        if bytes.len() >= 8 {
            self.0 = u64::from_ne_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ]);
        }
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        if self.0 == 0 {
            self.0 = i;
        }
    }
}

/// 4-way ILP 128-bit hash over exact `(state_feat, action_feats)` neural-net inputs (~100 ns/leaf).
/// Breaks the serial multiply dependency chain so Apple Silicon executes 4 lanes per cycle while
/// staying L1-hot inside a single MCTS decision (`< 4 KB`).
#[inline]
#[must_use]
pub fn hash_encoded_leaf_128(
    sf: &[f32; STATE_DIM],
    af: &[[f32; ACTION_DIM]],
) -> (u64, u64) {
    const P1: u64 = 0x0000_0100_0000_01b3;
    const P2: u64 = 0xbf58_476d_1ce4_e5b9;
    const P3: u64 = 0x94d0_49bb_1331_11eb;
    const P4: u64 = 0x517c_c1b7_2722_0a95;

    let k = af.len() as u64;
    let mut h0: u64 = 0xcbf2_9ce4_8422_2325 ^ k.wrapping_mul(P1);
    let mut h1: u64 = 0x9e37_79b9_7f4a_7c15 ^ k.wrapping_mul(P2);
    let mut h2: u64 = 0xa076_1d64_78bd_642f ^ k.wrapping_mul(P3);
    let mut h3: u64 = 0xe703_7ed1_a0b4_28db ^ k.wrapping_mul(P4);

    // STATE_DIM (216) and ACTION_DIM (112) are both exact multiples of 8 f32s (4 u64s).
    let (s_octs, _) = sf.as_chunks::<8>();
    for c in s_octs {
        let w0 = u64::from(c[0].to_bits()) | (u64::from(c[1].to_bits()) << 32);
        let w1 = u64::from(c[2].to_bits()) | (u64::from(c[3].to_bits()) << 32);
        let w2 = u64::from(c[4].to_bits()) | (u64::from(c[5].to_bits()) << 32);
        let w3 = u64::from(c[6].to_bits()) | (u64::from(c[7].to_bits()) << 32);
        h0 = (h0 ^ w0).wrapping_mul(P1);
        h1 = (h1 ^ w1).wrapping_mul(P2);
        h2 = (h2 ^ w2).wrapping_mul(P3);
        h3 = (h3 ^ w3).wrapping_mul(P4);
    }
    for act in af {
        let (a_octs, _) = act.as_chunks::<8>();
        for c in a_octs {
            let w0 = u64::from(c[0].to_bits()) | (u64::from(c[1].to_bits()) << 32);
            let w1 = u64::from(c[2].to_bits()) | (u64::from(c[3].to_bits()) << 32);
            let w2 = u64::from(c[4].to_bits()) | (u64::from(c[5].to_bits()) << 32);
            let w3 = u64::from(c[6].to_bits()) | (u64::from(c[7].to_bits()) << 32);
            h0 = (h0 ^ w0).wrapping_mul(P1);
            h1 = (h1 ^ w1).wrapping_mul(P2);
            h2 = (h2 ^ w2).wrapping_mul(P3);
            h3 = (h3 ^ w3).wrapping_mul(P4);
        }
    }
    let lo = (h0 ^ h2.rotate_left(29)).wrapping_mul(P2);
    let hi = (h1 ^ h3.rotate_left(31)).wrapping_mul(P3);
    (lo ^ (lo >> 33), hi ^ (hi >> 31))
}

type DecisionTransTable = HashMap<(u64, u64), EvalOutput, BuildHasherDefault<PrehashedU64Hasher>>;

/// Expands & evaluates `unique_leaves` with L1-hot per-decision transposition lookup over exact
/// neural-net input tensors `(sf, af)` (deduplicating both across waves and within the same wave!).
async fn expand_and_eval_leaves_async<E: AsyncLeafEvaluator>(
    nodes: &mut [MctsNode],
    unique_leaves: &[usize],
    n: usize,
    eval: &E,
    rng_state: &mut u32,
    trans: &mut DecisionTransTable,
) -> Vec<(usize, [f32; MAX_PLAYERS])> {
    let mut evaluated_vals: Vec<(usize, [f32; MAX_PLAYERS])> =
        Vec::with_capacity(unique_leaves.len());
    if unique_leaves.is_empty() {
        return evaluated_vals;
    }

    let mut miss_keys: Vec<(u64, u64)> = Vec::new();
    let mut state_feats: Vec<[f32; STATE_DIM]> = Vec::new();
    let mut action_vecs: Vec<Vec<[f32; ACTION_DIM]>> = Vec::new();
    let mut miss_consumers: Vec<(usize, Vec<GameAction>, usize)> = Vec::new();

    for &leaf_idx in unique_leaves {
        let cand = get_candidate_actions(&nodes[leaf_idx].state, rng_state);
        let (sf, af) = encode_state_and_actions_legal(&nodes[leaf_idx].state, &cand);
        let key = hash_encoded_leaf_128(&sf, &af);
        if let Some((ev, logits, priors)) = trans.get(&key) {
            let leaf_actor = nodes[leaf_idx]
                .actor_id
                .unwrap_or(nodes[leaf_idx].state.active_player_index);
            nodes[leaf_idx].actions = cand;
            nodes[leaf_idx].children = vec![None; nodes[leaf_idx].actions.len()];
            nodes[leaf_idx].logits.clone_from(logits);
            nodes[leaf_idx].priors.clone_from(priors);
            nodes[leaf_idx].eval_ego_v = *ev;
            nodes[leaf_idx].expanded = true;
            evaluated_vals.push((leaf_idx, ego_to_abs(ev, leaf_actor, n)));
        } else if let Some(pos) = miss_keys.iter().position(|&k| k == key) {
            miss_consumers.push((leaf_idx, cand, pos));
        } else {
            let pos = miss_keys.len();
            miss_keys.push(key);
            state_feats.push(sf);
            action_vecs.push(af);
            miss_consumers.push((leaf_idx, cand, pos));
        }
    }

    if !state_feats.is_empty() {
        let batch_out = eval.eval_batch_owned(state_feats, action_vecs, n).await;
        for (key, out) in miss_keys.iter().zip(batch_out.iter()) {
            trans.insert(*key, out.clone());
        }
        for (leaf_idx, cand, pos) in miss_consumers {
            let (ev, logits, priors) = batch_out
                .get(pos)
                .cloned()
                .unwrap_or_else(|| uniform_eval_output(n, cand.len()));
            let leaf_actor = nodes[leaf_idx]
                .actor_id
                .unwrap_or(nodes[leaf_idx].state.active_player_index);
            nodes[leaf_idx].actions = cand;
            nodes[leaf_idx].children = vec![None; nodes[leaf_idx].actions.len()];
            nodes[leaf_idx].logits = logits;
            nodes[leaf_idx].priors = priors;
            nodes[leaf_idx].eval_ego_v = ev;
            nodes[leaf_idx].expanded = true;
            evaluated_vals.push((leaf_idx, ego_to_abs(&ev, leaf_actor, n)));
        }
    }

    evaluated_vals
}

/// Runs `batch_size` parallel PUCT descents using virtual loss, evaluates all unique unexpanded
/// leaves in a single batched evaluator call, and backs up all paths.
#[allow(clippy::too_many_arguments)]
async fn simulate_puct_batch_async<E: AsyncLeafEvaluator>(
    nodes: &mut Vec<MctsNode>,
    root_idx: usize,
    root_actor: usize,
    forced_first_slot: Option<usize>,
    batch_size: usize,
    n: usize,
    eval: &E,
    cfg: &MctsConfig,
    rng_state: &mut u32,
    trans: &mut DecisionTransTable,
) {
    let mut paths: Vec<(Vec<usize>, usize)> = Vec::with_capacity(batch_size);
    let mut unique_leaves: Vec<usize> = Vec::with_capacity(batch_size);

    for _ in 0..batch_size {
        let mut path: Vec<usize> = Vec::with_capacity(16);
        path.push(root_idx);
        let first_slot = forced_first_slot.unwrap_or_else(|| {
            select_puct_slot(
                nodes,
                root_idx,
                root_actor,
                cfg.c_puct,
                cfg.fpu_reduction * 0.75,
            )
        });
        let mut curr = if let Some(child_idx) = nodes[root_idx].children[first_slot] {
            child_idx
        } else {
            let action = nodes[root_idx].actions[first_slot];
            let (next_state, auto_steps) = advance_forced_child(&nodes[root_idx].state, action);
            let new_idx = nodes.len();
            nodes.push(MctsNode::new_with_auto_steps(next_state, auto_steps));
            nodes[root_idx].children[first_slot] = Some(new_idx);
            new_idx
        };

        loop {
            path.push(curr);
            if nodes[curr].terminal_values.is_some()
                || !nodes[curr].expanded
                || nodes[curr].actions.is_empty()
            {
                break;
            }
            let Some(actor_id) = nodes[curr].actor_id else {
                break;
            };
            let actor = actor_id as usize;
            let best_slot = select_puct_slot(nodes, curr, actor, cfg.c_puct, cfg.fpu_reduction);
            if let Some(next_idx) = nodes[curr].children[best_slot] {
                curr = next_idx;
            } else {
                let action = nodes[curr].actions[best_slot];
                let (next_state, auto_steps) = advance_forced_child(&nodes[curr].state, action);
                let new_idx = nodes.len();
                nodes.push(MctsNode::new_with_auto_steps(next_state, auto_steps));
                nodes[curr].children[best_slot] = Some(new_idx);
                curr = new_idx;
                path.push(curr);
                break;
            }
        }

        // Apply virtual loss along path
        for &node_idx in &path {
            nodes[node_idx].in_flight += 1;
        }
        if nodes[curr].terminal_values.is_none()
            && !nodes[curr].expanded
            && !unique_leaves.contains(&curr)
        {
            unique_leaves.push(curr);
        }
        paths.push((path, curr));
    }

    // Batched leaf encoding & neural network evaluation (with L1-hot per-decision transposition table)
    let evaluated_vals =
        expand_and_eval_leaves_async(nodes, &unique_leaves, n, eval, rng_state, trans).await;

    // Clear virtual loss and perform multiplayer backup for all paths
    for (path, leaf_idx) in paths {
        let leaf_vals = if let Some(tv) = nodes[leaf_idx].terminal_values {
            tv
        } else if let Some(&(_, vals)) = evaluated_vals.iter().find(|&&(idx, _)| idx == leaf_idx) {
            vals
        } else {
            // Fallback for rare expanded action-less node
            let mut eq = [0.0f32; MAX_PLAYERS];
            for v in eq.iter_mut().take(n) {
                *v = 1.0 / (n as f32);
            }
            eq
        };
        for &node_idx in &path {
            nodes[node_idx].in_flight -= 1;
            nodes[node_idx].visits += 1;
            for p in 0..n {
                nodes[node_idx].value_sum[p] += leaf_vals[p];
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn simulate_from_child_async<E: AsyncLeafEvaluator>(
    nodes: &mut Vec<MctsNode>,
    root_idx: usize,
    first_slot: usize,
    n: usize,
    eval: &E,
    cfg: &MctsConfig,
    rng_state: &mut u32,
    trans: &mut DecisionTransTable,
) {
    let mut path: Vec<usize> = Vec::with_capacity(16);
    path.push(root_idx);

    let mut curr = if let Some(child_idx) = nodes[root_idx].children[first_slot] {
        child_idx
    } else {
        let action = nodes[root_idx].actions[first_slot];
        let (next_state, auto_steps) = advance_forced_child(&nodes[root_idx].state, action);
        let new_idx = nodes.len();
        nodes.push(MctsNode::new_with_auto_steps(next_state, auto_steps));
        nodes[root_idx].children[first_slot] = Some(new_idx);
        new_idx
    };

    // Descend interior nodes via Multiplayer PUCT + Parent-Value FPU Reduction
    loop {
        path.push(curr);
        if nodes[curr].terminal_values.is_some()
            || !nodes[curr].expanded
            || nodes[curr].actions.is_empty()
        {
            break;
        }
        let Some(actor_id) = nodes[curr].actor_id else {
            break;
        };
        let actor = actor_id as usize;
        let is_twin = nodes[curr].state.is_twin_explorers;
        let visits = nodes[curr].visits.max(1) as f32;
        let parent_sqrt = visits.sqrt();
        let parent_q = actor_val_sum(is_twin, &nodes[curr].value_sum, actor) / visits;
        let fpu_q = (parent_q - cfg.fpu_reduction).clamp(0.0, 1.0);

        let mut best_slot = 0usize;
        let mut best_ucb = f32::NEG_INFINITY;
        for (i, &prior) in nodes[curr].priors.iter().enumerate() {
            let (q, cv) = match nodes[curr].children[i] {
                Some(c_idx) => {
                    let cn = &nodes[c_idx];
                    if cn.visits > 0 {
                        (actor_val_sum(is_twin, &cn.value_sum, actor) / (cn.visits as f32), cn.visits)
                    } else {
                        (fpu_q, 0)
                    }
                }
                None => (fpu_q, 0),
            };
            let u = cfg.c_puct * prior * parent_sqrt / (1.0 + cv as f32);
            let sc = q + u;
            if sc > best_ucb {
                best_ucb = sc;
                best_slot = i;
            }
        }

        if let Some(next_idx) = nodes[curr].children[best_slot] {
            curr = next_idx;
        } else {
            let action = nodes[curr].actions[best_slot];
            let (next_state, auto_steps) = advance_forced_child(&nodes[curr].state, action);
            let new_idx = nodes.len();
            nodes.push(MctsNode::new_with_auto_steps(next_state, auto_steps));
            nodes[curr].children[best_slot] = Some(new_idx);
            curr = new_idx;
            path.push(curr);
            break;
        }
    }

    // Expand & evaluate leaf
    let leaf_vals = if let Some(tv) = nodes[curr].terminal_values {
        tv
    } else {
        if nodes[curr].actor_id.is_none() {
            return;
        }
        let evaluated =
            expand_and_eval_leaves_async(nodes, &[curr], n, eval, rng_state, trans).await;
        evaluated
            .into_iter()
            .next()
            .map_or([0.0; MAX_PLAYERS], |(_, v)| v)
    };

    // Multiplayer backup
    for &node_idx in &path {
        nodes[node_idx].visits += 1;
        for p in 0..n {
            nodes[node_idx].value_sum[p] += leaf_vals[p];
        }
    }
}

/// Batched Gumbel root-sweep over up to `GUMBEL_LEAF_CHUNK` distinct active root slots in a single
/// evaluator batch (zero root collision, mathematically identical to serial sweep!).
#[allow(clippy::too_many_arguments)]
async fn simulate_batch_from_children_async<E: AsyncLeafEvaluator>(
    nodes: &mut Vec<MctsNode>,
    root_idx: usize,
    slots: &[usize],
    n: usize,
    eval: &E,
    cfg: &MctsConfig,
    rng_state: &mut u32,
    trans: &mut DecisionTransTable,
) {
    if slots.len() <= 1 {
        if let Some(&s) = slots.first() {
            simulate_from_child_async(nodes, root_idx, s, n, eval, cfg, rng_state, trans).await;
        }
        return;
    }

    let mut paths: Vec<(Vec<usize>, usize)> = Vec::with_capacity(slots.len());
    let mut unique_leaves: Vec<usize> = Vec::with_capacity(slots.len());

    for &first_slot in slots {
        let mut path: Vec<usize> = Vec::with_capacity(16);
        path.push(root_idx);

        let mut curr = if let Some(child_idx) = nodes[root_idx].children[first_slot] {
            child_idx
        } else {
            let action = nodes[root_idx].actions[first_slot];
            let (next_state, auto_steps) = advance_forced_child(&nodes[root_idx].state, action);
            let new_idx = nodes.len();
            nodes.push(MctsNode::new_with_auto_steps(next_state, auto_steps));
            nodes[root_idx].children[first_slot] = Some(new_idx);
            new_idx
        };

        loop {
            path.push(curr);
            if nodes[curr].terminal_values.is_some()
                || !nodes[curr].expanded
                || nodes[curr].actions.is_empty()
            {
                break;
            }
            let Some(actor_id) = nodes[curr].actor_id else {
                break;
            };
            let actor = actor_id as usize;
            let best_slot = select_puct_slot(nodes, curr, actor, cfg.c_puct, cfg.fpu_reduction);
            if let Some(next_idx) = nodes[curr].children[best_slot] {
                curr = next_idx;
            } else {
                let action = nodes[curr].actions[best_slot];
                let (next_state, auto_steps) = advance_forced_child(&nodes[curr].state, action);
                let new_idx = nodes.len();
                nodes.push(MctsNode::new_with_auto_steps(next_state, auto_steps));
                nodes[curr].children[best_slot] = Some(new_idx);
                curr = new_idx;
                path.push(curr);
                break;
            }
        }

        // Apply visit-only virtual loss along path so sub-batched repeated slots spread cleanly
        // across distinct grandchildren in a single GPU round-trip.
        for &node_idx in &path {
            nodes[node_idx].in_flight += 1;
        }
        if nodes[curr].terminal_values.is_none()
            && !nodes[curr].expanded
            && !unique_leaves.contains(&curr)
        {
            unique_leaves.push(curr);
        }
        paths.push((path, curr));
    }

    let evaluated_vals =
        expand_and_eval_leaves_async(nodes, &unique_leaves, n, eval, rng_state, trans).await;

    for (path, leaf_idx) in paths {
        let leaf_vals = if let Some(tv) = nodes[leaf_idx].terminal_values {
            tv
        } else if let Some(&(_, v)) = evaluated_vals.iter().find(|&&(id, _)| id == leaf_idx) {
            v
        } else {
            let v = nodes[leaf_idx].visits.max(1) as f32;
            let mut avg = [0.0f32; MAX_PLAYERS];
            for p in 0..n {
                avg[p] = nodes[leaf_idx].value_sum[p] / v;
            }
            avg
        };
        for node_idx in path {
            nodes[node_idx].in_flight -= 1;
            nodes[node_idx].visits += 1;
            for p in 0..n {
                nodes[node_idx].value_sum[p] += leaf_vals[p];
            }
        }
    }
}

#[inline]
fn ego_team_val(is_twin: bool, ego_v: &[f32; MAX_PLAYERS]) -> f32 {
    if is_twin { ego_v[0] + ego_v[2] } else { ego_v[0] }
}

#[inline]
fn sigma_q(q: f32, max_visits: f32, player_count: usize) -> f32 {
    // Multiplayer-normalized Gumbel AlphaZero transformation (Danihelka et al., ICLR 2022):
    // Win-probability spread scales as ~1/N in N-player games, so scaling by (N * 0.5)
    // gives 3P..6P the exact same sharp policy improvement gain as 2P!
    const C_VISIT: f32 = 50.0;
    const C_SCALE: f32 = 0.25;
    let mp_scale = (player_count.max(2) as f32) * 0.5;
    (C_VISIT + max_visits) * C_SCALE * mp_scale * q
}

/// Runs one determinized tree (reusing `existing_tree` if present) and returns:
/// `(visit_counts, q_sums, q_counts, updated_tree)`.
#[allow(clippy::too_many_arguments)]
async fn run_single_determinized_tree_async<E: AsyncLeafEvaluator>(
    existing_tree: Option<CachedTree>,
    det_root: GameState,
    root_actor: PlayerId,
    root_actions: &[GameAction],
    ego_v: [f32; MAX_PLAYERS],
    root_logits: &[f32],
    mut root_priors: Vec<f32>,
    eval: &E,
    cfg: &MctsConfig,
    rng_state: &mut u32,
    trans: &mut DecisionTransTable,
) -> (Vec<f32>, Vec<f32>, Vec<f32>, CachedTree) {
    let n = det_root.players.len();
    let k = root_actions.len();
    let applied_dirichlet = !cfg.use_gumbel && cfg.dirichlet_eps > 0.0;
    if applied_dirichlet {
        add_dirichlet_noise(
            &mut root_priors,
            cfg.dirichlet_alpha,
            cfg.dirichlet_eps,
            rng_state,
        );
    }

    let mut reused_valid_sims = 0usize;
    let (mut nodes, root_idx) = if let Some(mut ct) = existing_tree {
        // Ensure cached root is expanded and aligned with `root_actions`
        let r = &mut ct.nodes[ct.root_idx];
        if !r.expanded || r.actions.len() != k || r.actions.as_slice() != root_actions {
            r.actions = root_actions.to_vec();
            r.children = vec![None; k];
            r.logits = root_logits.to_vec();
            r.priors = root_priors;
            r.eval_ego_v = ego_v;
            r.noised_priors = applied_dirichlet;
            r.expanded = true;
            if r.visits == 0 {
                r.visits = 1;
                r.value_sum = ego_to_abs(&ego_v, root_actor, n);
            }
        } else {
            reused_valid_sims = (r.visits as usize).saturating_sub(1);
            r.logits = root_logits.to_vec();
            r.priors = root_priors;
            r.eval_ego_v = ego_v;
            r.noised_priors = applied_dirichlet;
        }
        (ct.nodes, ct.root_idx)
    } else {
        let mut nodes: Vec<MctsNode> = Vec::with_capacity(cfg.simulations + 4);
        let mut root = MctsNode::new(det_root);
        root.actions = root_actions.to_vec();
        root.children = vec![None; k];
        root.logits = root_logits.to_vec();
        root.priors = root_priors;
        root.eval_ego_v = ego_v;
        root.noised_priors = applied_dirichlet;
        root.expanded = true;
        root.visits = 1;
        root.value_sum = ego_to_abs(&ego_v, root_actor, n);
        nodes.push(root);
        (nodes, 0)
    };

    let actor_u = root_actor as usize;
    let m_init = cfg.gumbel_top_k.min(k).max(2);
    // Gate fast argmax clinching strictly to single-determinization deterministic eval searches
    // so multi-world (`dets > 1` / `is_blind_root`) visit-weighted aggregation is never distorted.
    let can_fast_clinch = cfg.fast_argmax_clinch
        && cfg.determinizations <= 1
        && !cfg.gumbel_noise
        && cfg.temperature <= 0.05;

    if cfg.use_gumbel && k > 1 && cfg.simulations >= 4 {
        // Gumbel Top-k Sequential Halving (Danihelka et al., ICLR 2022) with per-candidate
        // water-filling: every active candidate in every phase is guaranteed >= cold-search visit
        // depth, while cached subtree visits skip 100% of redundant leaves on deep children!
        let mut gumbel = vec![0.0f32; k];
        if cfg.gumbel_noise {
            for g in &mut gumbel {
                *g = sample_gumbel(rng_state);
            }
        }
        let mut candidates: Vec<usize> = (0..k).collect();
        candidates.sort_by(|&a, &b| {
            (gumbel[b] + root_logits[b]).total_cmp(&(gumbel[a] + root_logits[a]))
        });
        candidates.truncate(m_init);

        let phases = ((m_init as f32).log2().ceil() as usize).max(1);
        let mut budget_used = 0usize;
        let mut cum_target_visits = 0u32;
        let mut active = candidates;
        let mut need_slots: Vec<usize> = Vec::with_capacity(GUMBEL_LEAF_CHUNK);
        let mut sub_batch_slots: Vec<usize> = Vec::with_capacity(GUMBEL_LEAF_CHUNK);
        let mut clinched_early = false;

        for phase in 0..phases {
            if active.len() <= 1 || budget_used >= cfg.simulations || clinched_early {
                break;
            }
            let rem_phases = phases - phase;
            let rem_budget = cfg.simulations - budget_used;
            let phase_budget = (rem_budget / rem_phases).max(active.len());
            let visits_per_cand = (phase_budget / active.len()).max(1);
            let phase_start_target = cum_target_visits;

            let mut round = 0usize;
            while round < visits_per_cand && budget_used < cfg.simulations {
                let desired_v = phase_start_target + (round as u32) + 1;
                // Early clinching in deterministic skill eval matches:
                // 1) Exact adversarial [0, 1] Q-bound clinch on `2 <= active.len() <= 4` (0.00% move flip!)
                // 2) Conservative 4*SE clinch on 2-candidate finals evaluated at BOTH `max_v_now` and `max_v_final`.
                if can_fast_clinch && (2..=4).contains(&active.len()) && round >= 2 {
                    let rem_rounds_left = (visits_per_cand - round) as f32;
                    let rem_total_f = (cfg.simulations.saturating_sub(budget_used)) as f32;
                    let mut best_idx = 0usize;
                    let mut best_score = f32::NEG_INFINITY;
                    let mut min_v = u32::MAX;
                    let mut max_v_now_u = 0u32;
                    let mut stats_buf = [(0usize, 0u32, 0.0f32, 0.0f32); 4];
                    let is_twin = nodes[root_idx].state.is_twin_explorers;
                    let eff_sides = if is_twin { 2 } else { n };
                    let root_ego_v = ego_team_val(is_twin, &ego_v);
                    for (ai, &s) in active.iter().enumerate() {
                        let (vv, ss) = nodes[root_idx].children[s].map_or((0u32, 0.0f32), |c| {
                            (nodes[c].visits, actor_val_sum(is_twin, &nodes[c].value_sum, actor_u))
                        });
                        min_v = min_v.min(vv);
                        max_v_now_u = max_v_now_u.max(vv);
                        let qq = if vv > 0 { ss / (vv as f32) } else { root_ego_v };
                        stats_buf[ai] = (s, vv, ss, qq);
                    }
                    let max_v_now = max_v_now_u as f32;
                    for (ai, &(s, _, _, qq)) in stats_buf[..active.len()].iter().enumerate() {
                        let sc = root_logits[s] + sigma_q(qq, max_v_now, eff_sides);
                        if sc > best_score {
                            best_score = sc;
                            best_idx = ai;
                        }
                    }

                    let (lead_s, lead_v, lead_sum, lead_q) = stats_buf[best_idx];
                    let exact_clinched = if min_v >= 4 {
                        // Adversarial worst-case across ALL remaining phase + post-phase budget!
                        let adv_rem = if active.len() == 2 {
                            rem_rounds_left
                        } else {
                            rem_total_f
                        };
                        let max_v_final = (max_v_now_u as f32) + adv_rem;
                        let lead_q_min = lead_sum / ((lead_v as f32) + adv_rem);
                        let lead_floor = root_logits[lead_s] + sigma_q(lead_q_min, max_v_final, eff_sides);
                        stats_buf[..active.len()]
                            .iter()
                            .enumerate()
                            .all(|(ai, &(ts, tv, tsum, _))| {
                                if ai == best_idx {
                                    return true;
                                }
                                let trail_q_max = (tsum + adv_rem) / ((tv as f32) + adv_rem);
                                lead_floor
                                    > root_logits[ts] + sigma_q(trail_q_max, max_v_final, eff_sides)
                            })
                    } else {
                        false
                    };

                    let max_v_final_2p = (max_v_now_u as f32) + rem_rounds_left;
                    let se_clinched = if !exact_clinched && active.len() == 2 && min_v >= 12 {
                        let other_idx = 1 - best_idx;
                        let (trail_s, trail_v, _, trail_q) = stats_buf[other_idx];
                        let var_l = (lead_q * (1.0 - lead_q)).max(0.02) / (lead_v as f32);
                        let var_t = (trail_q * (1.0 - trail_q)).max(0.02) / (trail_v as f32);
                        let q_se = (var_l + var_t).sqrt();
                        let slope_final = sigma_q(1.0, max_v_final_2p, eff_sides);
                        let margin_now = (root_logits[lead_s] + sigma_q(lead_q, max_v_now, eff_sides))
                            - (root_logits[trail_s] + sigma_q(trail_q, max_v_now, eff_sides));
                        let margin_final = (root_logits[lead_s]
                            + sigma_q(lead_q, max_v_final_2p, eff_sides))
                            - (root_logits[trail_s] + sigma_q(trail_q, max_v_final_2p, eff_sides));
                        margin_now.min(margin_final) > 4.0 * slope_final * q_se
                    } else {
                        false
                    };

                    if exact_clinched || se_clinched {
                        let check_v_fin = if exact_clinched && active.len() > 2 {
                            (max_v_now_u as f32) + rem_total_f
                        } else {
                            max_v_final_2p
                        };
                        let lead_now = root_logits[lead_s] + sigma_q(lead_q, max_v_now, eff_sides);
                        let lead_fin = root_logits[lead_s] + sigma_q(lead_q, check_v_fin, eff_sides);
                        let mut beats_all = true;
                        for i in 0..k {
                            if i == lead_s {
                                continue;
                            }
                            if let Some(ci) = nodes[root_idx].children[i] {
                                let cn = &nodes[ci];
                                if cn.visits > 0 {
                                    let qi = actor_val_sum(is_twin, &cn.value_sum, actor_u) / (cn.visits as f32);
                                    if root_logits[i] + sigma_q(qi, max_v_now, eff_sides) >= lead_now
                                        || root_logits[i] + sigma_q(qi, check_v_fin, eff_sides) >= lead_fin
                                    {
                                        beats_all = false;
                                        break;
                                    }
                                }
                            }
                        }
                        if beats_all {
                            active.clear();
                            active.push(lead_s);
                            clinched_early = true;
                            break;
                        }
                    }
                }

                // Per-candidate water-filling: only simulate active candidates whose visits are
                // still below `desired_v` (skipping redundant GPU leaves on already-deep cached children).
                need_slots.clear();
                for &s in &active {
                    let cv = nodes[root_idx].children[s].map_or(0, |c| nodes[c].visits);
                    if cv < desired_v {
                        need_slots.push(s);
                    }
                }
                if need_slots.is_empty() {
                    budget_used = (budget_used + active.len()).min(cfg.simulations);
                    round += 1;
                    continue;
                }

                // Gumbel sub-batching (`VL = 2..4` on `need_slots.len() <= 4`): once every needy
                // candidate is expanded and all active candidates share the same deficit, send
                // `sub_reps` virtual-loss visits per candidate in one GPU round-trip!
                let all_expanded = need_slots
                    .iter()
                    .all(|&s| nodes[root_idx].children[s].is_some_and(|c| nodes[c].expanded));
                let phase_end_target = phase_start_target + (visits_per_cand as u32);
                let min_deficit = need_slots
                    .iter()
                    .map(|&s| {
                        let cv = nodes[root_idx].children[s].map_or(0, |c| nodes[c].visits);
                        phase_end_target.saturating_sub(cv) as usize
                    })
                    .min()
                    .unwrap_or(1);
                let sub_reps = if need_slots.len() <= 4
                    && need_slots.len() == active.len()
                    && all_expanded
                {
                    let target_vl = (8 / need_slots.len()).clamp(1, 4);
                    let rem_rounds = visits_per_cand - round;
                    let max_by_sims = (cfg.simulations - budget_used) / active.len();
                    target_vl
                        .min(rem_rounds)
                        .min(min_deficit)
                        .min(max_by_sims)
                        .max(1)
                } else {
                    1
                };

                if sub_reps > 1 {
                    sub_batch_slots.clear();
                    for _ in 0..sub_reps {
                        sub_batch_slots.extend_from_slice(&need_slots);
                    }
                    simulate_batch_from_children_async(
                        &mut nodes,
                        root_idx,
                        &sub_batch_slots,
                        n,
                        eval,
                        cfg,
                        rng_state,
                        trans,
                    )
                    .await;
                    budget_used = (budget_used + active.len() * sub_reps).min(cfg.simulations);
                    round += sub_reps;
                } else {
                    for chunk in need_slots.chunks(GUMBEL_LEAF_CHUNK) {
                        let rem = cfg.simulations.saturating_sub(budget_used);
                        if rem == 0 {
                            break;
                        }
                        let take = chunk.len().min(rem);
                        simulate_batch_from_children_async(
                            &mut nodes,
                            root_idx,
                            &chunk[..take],
                            n,
                            eval,
                            cfg,
                            rng_state,
                            trans,
                        )
                        .await;
                        budget_used = (budget_used + take).min(cfg.simulations);
                    }
                    // Credit cached-satisfied active slots toward phase budget
                    let cached_satisfied = active.len().saturating_sub(need_slots.len());
                    budget_used = (budget_used + cached_satisfied).min(cfg.simulations);
                    round += 1;
                }
            }

            cum_target_visits = phase_start_target + (round as u32);
            if clinched_early {
                break;
            }

            // Halve active candidates by g + logit + sigma(Q)
            let max_v = active
                .iter()
                .map(|&s| {
                    nodes[root_idx].children[s]
                        .map_or(0, |c| nodes[c].visits)
                })
                .max()
                .unwrap_or(1) as f32;

            let is_twin_r = nodes[root_idx].state.is_twin_explorers;
            let eff_sides_r = if is_twin_r { 2 } else { n };
            let root_ego_r = ego_team_val(is_twin_r, &ego_v);
            active.sort_by(|&a, &b| {
                let qa = nodes[root_idx].children[a]
                    .and_then(|c| {
                        let cn = &nodes[c];
                        (cn.visits > 0).then(|| actor_val_sum(is_twin_r, &cn.value_sum, actor_u) / (cn.visits as f32))
                    })
                    .unwrap_or(root_ego_r);
                let qb = nodes[root_idx].children[b]
                    .and_then(|c| {
                        let cn = &nodes[c];
                        (cn.visits > 0).then(|| actor_val_sum(is_twin_r, &cn.value_sum, actor_u) / (cn.visits as f32))
                    })
                    .unwrap_or(root_ego_r);
                let sa = gumbel[a] + root_logits[a] + sigma_q(qa, max_v, eff_sides_r);
                let sb = gumbel[b] + root_logits[b] + sigma_q(qb, max_v, eff_sides_r);
                sb.total_cmp(&sa)
            });
            let next_len = (active.len() / 2).max(1);
            active.truncate(next_len);
        }

        // Spend any remaining sims on the winning finalist(s), batched up to B=4 to avoid serial tail.
        // Under `can_fast_clinch`, allow stopping the solo-finalist loop ONLY once the finalist
        // already has `>= cfg.simulations / 2` visits AND mathematically clinches over all visited
        // alternatives (preserving strong subtree lookahead for `MctsSession` reuse and 0% flip).
        while budget_used < cfg.simulations && !active.is_empty() {
            if can_fast_clinch && active.len() == 1 {
                let lead_s = active[0];
                let is_twin_f = nodes[root_idx].state.is_twin_explorers;
                let eff_sides_f = if is_twin_f { 2 } else { n };
                let (lv, lsum) = nodes[root_idx].children[lead_s].map_or((0u32, 0.0f32), |c| {
                    (nodes[c].visits, actor_val_sum(is_twin_f, &nodes[c].value_sum, actor_u))
                });
                if (lv as usize) >= (cfg.simulations / 5).max(12) {
                    let rem_f = (cfg.simulations - budget_used) as f32;
                    let max_v_fin = (lv as f32) + rem_f;
                    let lq_min = lsum / ((lv as f32) + rem_f);
                    let lead_floor = root_logits[lead_s] + sigma_q(lq_min, max_v_fin, eff_sides_f);
                    let mut exact_safe = true;
                    for i in 0..k {
                        if i == lead_s {
                            continue;
                        }
                        if let Some(ci) = nodes[root_idx].children[i] {
                            let cn = &nodes[ci];
                            if cn.visits > 0 {
                                let qi = actor_val_sum(is_twin_f, &cn.value_sum, actor_u) / (cn.visits as f32);
                                if root_logits[i] + sigma_q(qi, max_v_fin, eff_sides_f) >= lead_floor {
                                    exact_safe = false;
                                    break;
                                }
                            }
                        }
                    }
                    if exact_safe {
                        break;
                    }
                }
            }
            let rem = cfg.simulations - budget_used;
            if active.len() == 1 && rem > 1 {
                let b = rem.min(4);
                simulate_puct_batch_async(
                    &mut nodes,
                    root_idx,
                    actor_u,
                    Some(active[0]),
                    b,
                    n,
                    eval,
                    cfg,
                    rng_state,
                    trans,
                )
                .await;
                budget_used += b;
            } else if active.len() > 1 && rem >= active.len() {
                let take = active.len().min(GUMBEL_LEAF_CHUNK);
                simulate_batch_from_children_async(
                    &mut nodes,
                    root_idx,
                    &active[..take],
                    n,
                    eval,
                    cfg,
                    rng_state,
                    trans,
                )
                .await;
                budget_used += take;
            } else {
                let slot = active[budget_used % active.len()];
                simulate_from_child_async(&mut nodes, root_idx, slot, n, eval, cfg, rng_state, trans)
                    .await;
                budget_used += 1;
            }
        }
    } else {
        // Gentle Visit-Only Virtual-Loss Batched PUCT (B=4 for >=48 sims, B=2 for >=16 sims):
        // preserves full tree depth and sharp policy targets while accelerating leaves!
        let min_fresh_puct = (cfg.simulations / 4).max(4).min(cfg.simulations);
        let target_puct_sims = cfg
            .simulations
            .saturating_sub(reused_valid_sims)
            .max(min_fresh_puct);
        let leaf_batch = if cfg.simulations >= 48 {
            4usize
        } else if cfg.simulations >= 16 {
            2usize
        } else {
            1usize
        };
        let mut remaining = target_puct_sims;
        while remaining > 0 {
            let b = remaining.min(leaf_batch);
            if b > 1 {
                simulate_puct_batch_async(
                    &mut nodes, root_idx, actor_u, None, b, n, eval, cfg, rng_state, trans,
                )
                .await;
            } else {
                let best_slot = select_puct_slot(
                    &nodes,
                    root_idx,
                    actor_u,
                    cfg.c_puct,
                    cfg.fpu_reduction * 0.75,
                );
                simulate_from_child_async(
                    &mut nodes, root_idx, best_slot, n, eval, cfg, rng_state, trans,
                )
                .await;
            }
            remaining -= b;
        }
    }

    let r = &nodes[root_idx];
    let mut visits = vec![0.0f32; k];
    let mut q_sums = vec![0.0f32; k];
    let mut q_counts = vec![0.0f32; k];
    for i in 0..k {
        if let Some(c_idx) = r.children[i] {
            let cn = &nodes[c_idx];
            if cn.visits > 0 {
                let v = cn.visits as f32;
                visits[i] = v;
                q_sums[i] = actor_val_sum(r.state.is_twin_explorers, &cn.value_sum, actor_u);
                q_counts[i] = v;
            }
        }
    }

    (
        visits,
        q_sums,
        q_counts,
        CachedTree {
            nodes,
            root_idx,
            pending_auto_steps: 0,
        },
    )
}

/// Runs fair Information-Set Determinized Multiplayer MCTS asynchronously over any `AsyncLeafEvaluator`.
pub async fn run_mcts_with_session_async<E: AsyncLeafEvaluator>(
    root_state: &GameState,
    eval: &E,
    cfg: &MctsConfig,
    rng_state: &mut u32,
    mut session: Option<&mut MctsSession>,
) -> SearchResult {
    let n = root_state.players.len();
    let root_actor = get_acting_player_index(root_state).unwrap_or(root_state.active_player_index);

    // On blind-draw decision roots (ChooseVoidGoal, or ChoosePower offering Luck/Greed),
    // automatically split the simulation budget across >= 8 independent determinizations so
    // MCTS estimates E[V(drawn)] instead of probability-matching a single sampled card!
    let is_blind_void_root = matches!(root_state.phase, GamePhase::ChooseVoidGoal { .. })
        && (root_state.ruleset.goal_swap_mode != GoalSwapMode::Crossroads3
            || root_state.crossroads_cards.is_empty());
    let is_blind_root = is_blind_void_root
        || matches!(root_state.phase, GamePhase::DraftMarket { .. })
        || matches!(root_state.phase, GamePhase::ChoosePower { played_card_id, .. } if {
            let ps = root_state.card(played_card_id).powers;
            (ps.contains(&lablife_rules::types::Power::Luck)
                && root_state.ruleset.luck_mode != lablife_rules::types::LuckMode::Sanctuary)
                || ps.contains(&lablife_rules::types::Power::Greed)
        });

    // Non-destructive peek for cached root evaluation metadata (`actions, ego_v, logits, priors`):
    // NEVER consumes `sess.trees` before checking `root_actions.len() == 1`, so forced 1-action
    // steps preserve parked subtrees (`pending_auto_steps > 0`) for the next multi-action choice!
    let cached_root_eval = if !cfg.record_features && !is_blind_root && cfg.simulations > 0 {
        session
            .as_deref()
            .and_then(|sess| sess.peek_cached_root_eval(root_state, root_actor))
    } else {
        None
    };

    let (root_actions, root_state_feat, root_action_feats, ego_v, root_logits, root_priors) =
        if let Some((acts, ev, logits, priors)) = cached_root_eval {
            if acts.len() == 1 {
                let mut eq = [0.0f32; MAX_PLAYERS];
                for v in eq.iter_mut().take(n) {
                    *v = 1.0 / (n as f32);
                }
                return SearchResult {
                    chosen_action: acts[0],
                    state_feat: [0.0f32; STATE_DIM],
                    action_feats: Vec::new(),
                    visit_policy: vec![1.0],
                    root_value: eq,
                    root_actor,
                    kl_policy_prior: 0.0,
                    prior_top1_overthrown: false,
                    q_spread: 0.0,
                };
            }
            (
                acts,
                [0.0f32; STATE_DIM],
                Vec::new(),
                ev,
                logits,
                priors,
            )
        } else {
            let root_actions = get_candidate_actions(root_state, rng_state);
            // Tier 1 quick win: skip full state+action feature encoding on forced 1-action roots (~40-60% of steps!)
            if root_actions.len() == 1 {
                let mut eq = [0.0f32; MAX_PLAYERS];
                for v in eq.iter_mut().take(n) {
                    *v = 1.0 / (n as f32);
                }
                return SearchResult {
                    chosen_action: root_actions[0],
                    state_feat: [0.0f32; STATE_DIM],
                    action_feats: Vec::new(),
                    visit_policy: vec![1.0],
                    root_value: eq,
                    root_actor,
                    kl_policy_prior: 0.0,
                    prior_top1_overthrown: false,
                    q_spread: 0.0,
                };
            }

            let (sf, af) = encode_state_and_actions_legal(root_state, &root_actions);
            let (ev, logits, priors, saved_sf, saved_af) = if cfg.record_features {
                let root_s_arr = [sf];
                let root_a_arr = [af.as_slice()];
                let (ev, logits, priors) = eval
                    .eval_batch(&root_s_arr, &root_a_arr, n)
                    .await
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| uniform_eval_output(n, root_actions.len()));
                (ev, logits, priors, sf, af)
            } else {
                let (ev, logits, priors) = eval
                    .eval_batch_owned(vec![sf], vec![af], n)
                    .await
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| uniform_eval_output(n, root_actions.len()));
                (ev, logits, priors, [0.0f32; STATE_DIM], Vec::new())
            };
            (root_actions, saved_sf, saved_af, ev, logits, priors)
        };

    // Policy-Only fast mode (Novice difficulty: 0 tree simulations)
    if cfg.simulations == 0 {
        let chosen_idx = select_index_from_weights(&root_priors, cfg.temperature, rng_state);
        return SearchResult {
            chosen_action: root_actions[chosen_idx],
            state_feat: root_state_feat,
            action_feats: root_action_feats,
            visit_policy: root_priors,
            root_value: ego_v,
            root_actor,
            kl_policy_prior: 0.0,
            prior_top1_overthrown: false,
            q_spread: 0.0,
        };
    }

    let mut reusable: Vec<CachedTree> = if let Some(ref mut sess) = session {
        if is_blind_root {
            sess.clear();
            Vec::new()
        } else {
            sess.take_matching_trees(root_state, root_actor)
        }
    } else {
        Vec::new()
    };

    let k = root_actions.len();
    let mut eff_cfg = *cfg;
    let dets = if is_blind_root && cfg.simulations >= 16 && cfg.determinizations < 8 {
        let d = 8usize;
        eff_cfg.determinizations = d;
        eff_cfg.simulations = (cfg.simulations / d).max(2);
        d
    } else {
        cfg.determinizations.max(1)
    };
    if dets > 1 {
        eff_cfg.fast_argmax_clinch = false;
    }
    let mut agg_visits = vec![0.0f32; k];
    let mut agg_q_sum = vec![0.0f32; k];
    let mut agg_q_cnt = vec![0.0f32; k];

    let mut new_trees = Vec::with_capacity(dets);
    let mut agg_root_abs_val = [0.0f32; MAX_PLAYERS];
    let mut agg_root_visits = 0.0f32;
    let mut trans_table: DecisionTransTable =
        HashMap::with_capacity_and_hasher(64, BuildHasherDefault::default());
    for _ in 0..dets {
        let cached = reusable.pop();
        let det_root = if cached.is_some() {
            root_state.clone()
        } else {
            determinize_hidden_info(root_state, root_actor, rng_state)
        };
        let (visits, qs, qc, tree) = run_single_determinized_tree_async(
            cached,
            det_root,
            root_actor,
            &root_actions,
            ego_v,
            &root_logits,
            root_priors.clone(),
            eval,
            &eff_cfg,
            rng_state,
            &mut trans_table,
        )
        .await;
        for i in 0..k {
            agg_visits[i] += visits[i];
            agg_q_sum[i] += qs[i];
            agg_q_cnt[i] += qc[i];
        }
        let rnode = &tree.nodes[tree.root_idx];
        if rnode.visits > 0 {
            agg_root_visits += rnode.visits as f32;
            for p in 0..n {
                agg_root_abs_val[p] += rnode.value_sum[p];
            }
        }
        new_trees.push(tree);
    }

    let root_value = if agg_root_visits > 0.0 {
        let mut abs_v = [0.0f32; MAX_PLAYERS];
        for p in 0..n {
            abs_v[p] = (agg_root_abs_val[p] / agg_root_visits).clamp(0.0, 1.0);
        }
        abs_to_ego(&abs_v, root_actor, n)
    } else {
        ego_v
    };

    if let Some(sess) = session {
        if is_blind_root {
            sess.clear();
        } else {
            sess.trees = new_trees;
            sess.last_actor = Some(root_actor);
            sess.last_turn = root_state.turn;
            sess.last_draw_len = root_state.draw_pile.len();
            sess.last_discard_len = root_state.discard_pile.len();
            sess.last_goals = capture_all_goals(root_state);
        }
    }

    // Compute completed-Q improved policy target when Gumbel is enabled, or visit-distribution otherwise
    let (visit_policy, chosen_idx) = if cfg.use_gumbel {
        let total_v: f32 = agg_visits.iter().sum();
        let mut weighted_q_sum = 0.0f32;
        let mut visited_prior_sum = 0.0f32;
        let mut max_v = 0.0f32;
        for i in 0..k {
            if agg_q_cnt[i] > 0.0 {
                let qi = agg_q_sum[i] / agg_q_cnt[i];
                weighted_q_sum += root_priors[i] * qi;
                visited_prior_sum += root_priors[i];
                if agg_visits[i] > max_v {
                    max_v = agg_visits[i];
                }
            }
        }
        let is_twin_root = root_state.is_twin_explorers;
        let eff_sides_root = if is_twin_root { 2 } else { n };
        let root_ego_v = ego_team_val(is_twin_root, &ego_v);
        let v_mix = if visited_prior_sum > 1e-6 {
            (root_ego_v + total_v * (weighted_q_sum / visited_prior_sum)) / (1.0 + total_v)
        } else {
            root_ego_v
        };

        let mut imp_logits = Vec::with_capacity(k);
        let mut lmax = f32::NEG_INFINITY;
        for i in 0..k {
            let cq = if agg_q_cnt[i] > 0.0 {
                agg_q_sum[i] / agg_q_cnt[i]
            } else {
                v_mix
            };
            let l = root_logits[i] + sigma_q(cq - v_mix, max_v, eff_sides_root);
            if l > lmax {
                lmax = l;
            }
            imp_logits.push(l);
        }

        let mut policy = Vec::with_capacity(k);
        let mut psum = 0.0f32;
        for &l in &imp_logits {
            let e = (l - lmax).exp();
            policy.push(e);
            psum += e;
        }
        let inv_p = 1.0 / psum.max(1e-12);
        for p in &mut policy {
            *p *= inv_p;
        }

        // For deterministic/low-temp selection, pick the visited action with highest completed score
        let chosen = if cfg.temperature <= 0.05 {
            let mut best_i = 0usize;
            let mut best_s = f32::NEG_INFINITY;
            for i in 0..k {
                if agg_q_cnt[i] > 0.0 {
                    let s = imp_logits[i];
                    if s > best_s {
                        best_s = s;
                        best_i = i;
                    }
                }
            }
            if best_s == f32::NEG_INFINITY {
                select_index_from_weights(&policy, 0.0, rng_state)
            } else {
                best_i
            }
        } else {
            select_index_from_weights(&policy, cfg.temperature, rng_state)
        };
        (policy, chosen)
    } else {
        let sum_v: f32 = agg_visits.iter().sum();
        let policy: Vec<f32> = if sum_v > 0.0 {
            if cfg.prune_policy_target {
                // KataGo-style policy target pruning: strip low-Q exploration probes
                // and gently sharpen visit weights so the policy head learns a crisp prior
                // across K=40..64 actions without collapsing to one-hot.
                let mut best_i = 0usize;
                let mut best_v = -1.0f32;
                for (i, &v) in agg_visits.iter().take(k).enumerate() {
                    if v > best_v {
                        best_v = v;
                        best_i = i;
                    }
                }
                let best_q = if agg_q_cnt[best_i] > 0.0 {
                    agg_q_sum[best_i] / agg_q_cnt[best_i]
                } else {
                    ego_team_val(root_state.is_twin_explorers, &ego_v)
                };
                let mut pruned = vec![0.0f32; k];
                let mut p_sum = 0.0f32;
                for i in 0..k {
                    let v = agg_visits[i];
                    if v <= 0.0 {
                        continue;
                    }
                    let qi = if agg_q_cnt[i] > 0.0 {
                        agg_q_sum[i] / agg_q_cnt[i]
                    } else {
                        0.0
                    };
                    // Drop 1-2 visit exploration probes that are clearly worse than the best move
                    if i != best_i && v <= 2.0 && qi < best_q - 0.015 {
                        continue;
                    }
                    let w = v.powf(1.30);
                    pruned[i] = w;
                    p_sum += w;
                }
                if p_sum > 0.0 {
                    for w in &mut pruned {
                        *w /= p_sum;
                    }
                    pruned
                } else {
                    agg_visits.iter().map(|&v| v / sum_v).collect()
                }
            } else {
                agg_visits.iter().map(|&v| v / sum_v).collect()
            }
        } else {
            vec![1.0 / (k as f32); k]
        };
        let chosen = select_index_from_weights(&agg_visits, cfg.temperature, rng_state);
        (policy, chosen)
    };

    let mut prior_top = 0usize;
    let mut prior_max = f32::NEG_INFINITY;
    let mut search_top = 0usize;
    let mut search_max = f32::NEG_INFINITY;
    let mut kl_policy_prior = 0.0f32;
    let mut visited_qs: Vec<f32> = Vec::with_capacity(k);
    for i in 0..k {
        if root_priors[i] > prior_max {
            prior_max = root_priors[i];
            prior_top = i;
        }
        if visit_policy[i] > search_max {
            search_max = visit_policy[i];
            search_top = i;
        }
        if visit_policy[i] > 1e-6 {
            kl_policy_prior += visit_policy[i] * (visit_policy[i] / root_priors[i].max(1e-6)).ln();
        }
        if agg_q_cnt[i] > 0.0 {
            visited_qs.push(agg_q_sum[i] / agg_q_cnt[i]);
        }
    }
    let q_spread = if visited_qs.len() >= 2 {
        visited_qs.sort_by(f32::total_cmp);
        let q_max = visited_qs[visited_qs.len() - 1];
        let q_med = visited_qs[visited_qs.len() / 2];
        (q_max - q_med).max(0.0)
    } else {
        0.0
    };

    SearchResult {
        chosen_action: root_actions[chosen_idx],
        state_feat: root_state_feat,
        action_feats: root_action_feats,
        visit_policy,
        root_value,
        root_actor,
        kl_policy_prior: kl_policy_prior.max(0.0),
        prior_top1_overthrown: search_top != prior_top,
        q_spread,
    }
}

/// Runs fair Information-Set Determinized Multiplayer MCTS (with optional within-turn subtree reuse).
#[inline]
pub fn run_mcts_with_session(
    root_state: &GameState,
    net: &FastNet,
    cfg: &MctsConfig,
    rng_state: &mut u32,
    session: Option<&mut MctsSession>,
) -> SearchResult {
    poll_ready_once(run_mcts_with_session_async(
        root_state, net, cfg, rng_state, session,
    ))
}

/// Stateless convenience entrypoint (no cross-turn session reuse).
#[inline]
pub fn run_mcts(
    root_state: &GameState,
    net: &FastNet,
    cfg: &MctsConfig,
    rng_state: &mut u32,
) -> SearchResult {
    run_mcts_with_session(root_state, net, cfg, rng_state, None)
}

#[cfg(test)]
mod weight_selection_tests {
    use super::select_index_from_weights;

    #[test]
    fn select_index_from_weights_guards_non_finite_and_large_counts() {
        let mut rng = 99u32;
        assert_eq!(select_index_from_weights(&[f32::NAN, f32::NAN], 1.0, &mut rng), 0);
        assert_eq!(select_index_from_weights(&[f32::INFINITY, f32::NEG_INFINITY], 1.0, &mut rng), 0);
        assert_eq!(select_index_from_weights(&[0.0, 0.0, 0.0], 1.0, &mut rng), 0);
        assert_eq!(select_index_from_weights(&[1.0, 500.0], 0.06, &mut rng), 1);
    }
}
