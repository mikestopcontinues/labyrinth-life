use crate::encoder::{ACTION_DIM, MAX_PLAYERS, RULE_DIM, STATE_DIM};
use crate::fast_net::{FastNet, MpRuleCache};
use core::cell::{Cell, RefCell};
use core::future::Future;
use core::pin::pin;
use core::task::{Context, Poll, Waker};
use lablife_rules::types::{GameAction, PlayerId};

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
            let slices: Vec<&[[f32; ACTION_DIM]]> =
                actions.iter().map(std::vec::Vec::as_slice).collect();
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

/// `AsyncLeafEvaluator` wrapper around `&FastNet` that lazily builds and reuses an `MpRuleCache`
/// across all single-leaf and batched evaluations sharing the same `rule_feat` during an MCTS
/// search (or across an entire match via `reset_search_root` / `with_optional_rule_cache`).
pub struct CachedFastNet<'a> {
    net: &'a FastNet,
    cache: RefCell<Option<MpRuleCache>>,
    root_checked: Cell<bool>,
}

impl<'a> CachedFastNet<'a> {
    #[inline]
    pub fn new(net: &'a FastNet) -> Self {
        Self {
            net,
            cache: RefCell::new(None),
            root_checked: Cell::new(false),
        }
    }

    #[inline]
    pub fn with_optional_rule_cache(net: &'a FastNet, rule_cache: Option<MpRuleCache>) -> Self {
        Self {
            net,
            cache: RefCell::new(rule_cache),
            root_checked: Cell::new(false),
        }
    }

    /// Marks the next `eval_batch` call as a fresh search root so a permanent mid-game ruleset
    /// transition (e.g., Overdrive or Sudden Death) refreshes the cached `MpRuleCache` once.
    #[inline]
    pub fn reset_search_root(&self) {
        self.root_checked.set(false);
    }

    #[inline]
    pub fn into_rule_cache(self) -> Option<MpRuleCache> {
        self.cache.into_inner()
    }
}

impl AsyncLeafEvaluator for CachedFastNet<'_> {
    #[inline]
    fn eval_batch<'a>(
        &'a self,
        states: &'a [[f32; STATE_DIM]],
        actions: &'a [&'a [[f32; ACTION_DIM]]],
        player_count: usize,
    ) -> impl Future<Output = Vec<EvalOutput>> + 'a {
        if let Some(first) = states.first()
            && !self.root_checked.replace(true)
        {
            let mut slot = self.cache.borrow_mut();
            let first_rule = &first[0..RULE_DIM];
            if !slot
                .as_ref()
                .is_some_and(|c| c.matches_rule_feat(first_rule))
            {
                let mut rf = [0.0f32; RULE_DIM];
                rf.copy_from_slice(first_rule);
                *slot = Some(self.net.prepare_rule_cache(&rf));
            }
        }
        let cache_ref = self.cache.borrow();
        let out = self.net.evaluate_batch_with_rule_cache(
            states,
            actions,
            player_count,
            cache_ref.as_ref(),
        );
        core::future::ready(out)
    }
}

#[inline]
pub(super) fn poll_ready_once<F: Future>(fut: F) -> F::Output {
    let mut cx = Context::from_waker(Waker::noop());
    let mut pinned = pin!(fut);
    loop {
        if let Poll::Ready(out) = pinned.as_mut().poll(&mut cx) {
            return out;
        }
    }
}

#[inline]
pub(super) fn uniform_eval_output(n: usize, k: usize) -> EvalOutput {
    let mut eq = [0.0f32; MAX_PLAYERS];
    let share = 1.0 / (n.max(1) as f32);
    for v in eq.iter_mut().take(n.min(MAX_PLAYERS)) {
        *v = share;
    }
    let p = if k > 0 { 1.0 / (k as f32) } else { 0.0 };
    (eq, vec![0.0; k], vec![p; k])
}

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
