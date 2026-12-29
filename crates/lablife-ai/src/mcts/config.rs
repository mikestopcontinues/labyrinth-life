use crate::encoder::{ACTION_DIM, MAX_PLAYERS, RULE_DIM, STATE_DIM};
use crate::fast_net::{FastNet, MpRuleCache};
use core::cell::{Cell, RefCell};
use core::future::Future;
pub use lablife_nn::AsyncLeafEvaluator;
#[cfg(test)]
pub(super) use lablife_nn::poll_ready_once;
use lablife_rules::types::{GameAction, PlayerId};

/// Output of one evaluated state: `(ego_value_probs, raw_action_logits, policy_priors)`.
pub type EvalOutput = ([f32; MAX_PLAYERS], Vec<f32>, Vec<f32>);

impl AsyncLeafEvaluator<STATE_DIM, ACTION_DIM> for FastNet {
    type Output = EvalOutput;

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

impl AsyncLeafEvaluator<STATE_DIM, ACTION_DIM> for CachedFastNet<'_> {
    type Output = EvalOutput;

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

/// Algebraic search mode eliminating contradictory boolean flag combinations.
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MctsConfig {
    /// Search algorithm and its strictly scoped parameters.
    pub strategy: SearchStrategy,
    /// When `true`, always populate `SearchResult::{state_feat, action_feats}`.
    pub record_features: bool,
}

impl MctsConfig {
    pub const fn from_strategy(strategy: SearchStrategy, record_features: bool) -> Self {
        Self {
            strategy,
            record_features,
        }
    }

    pub const fn strategy(&self) -> SearchStrategy {
        self.strategy
    }

    pub const fn simulations(&self) -> usize {
        match self.strategy {
            SearchStrategy::Direct { .. } => 0,
            SearchStrategy::Puct { simulations, .. }
            | SearchStrategy::Gumbel { simulations, .. } => simulations,
        }
    }

    pub const fn determinizations(&self) -> usize {
        match self.strategy {
            SearchStrategy::Direct { .. } => 1,
            SearchStrategy::Puct {
                determinizations, ..
            }
            | SearchStrategy::Gumbel {
                determinizations, ..
            } => determinizations,
        }
    }

    pub const fn temperature(&self) -> f32 {
        match self.strategy {
            SearchStrategy::Direct { temperature }
            | SearchStrategy::Puct { temperature, .. }
            | SearchStrategy::Gumbel { temperature, .. } => temperature,
        }
    }

    #[must_use]
    pub const fn with_eval_budget(self, determinizations: usize, simulations: usize) -> Self {
        let strategy = match self.strategy {
            SearchStrategy::Direct { temperature } => SearchStrategy::Direct { temperature },
            SearchStrategy::Puct {
                c_puct,
                fpu_reduction,
                dirichlet_alpha,
                dirichlet_eps,
                temperature,
                prune_policy_target,
                ..
            } => SearchStrategy::Puct {
                simulations,
                determinizations,
                c_puct,
                fpu_reduction,
                dirichlet_alpha,
                dirichlet_eps,
                temperature,
                prune_policy_target,
            },
            SearchStrategy::Gumbel {
                top_k,
                c_puct,
                fpu_reduction,
                temperature,
                gumbel_noise,
                fast_argmax_clinch,
                ..
            } => SearchStrategy::Gumbel {
                simulations,
                determinizations,
                top_k,
                c_puct,
                fpu_reduction,
                temperature,
                gumbel_noise,
                fast_argmax_clinch: fast_argmax_clinch && determinizations <= 1,
            },
        };
        Self {
            strategy,
            record_features: self.record_features,
        }
    }

    #[must_use]
    pub const fn with_record_features(self, record_features: bool) -> Self {
        Self {
            strategy: self.strategy,
            record_features,
        }
    }
}

impl Default for MctsConfig {
    fn default() -> Self {
        Self::from_strategy(
            SearchStrategy::Puct {
                simulations: 64,
                determinizations: 1,
                c_puct: 1.45,
                fpu_reduction: 0.24,
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.25,
                temperature: 1.0,
                prune_policy_target: false,
            },
            true,
        )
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
