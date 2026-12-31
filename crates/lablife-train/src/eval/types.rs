use lablife_ai::fast_net::FastNet;
use lablife_ai::heuristic::AiDifficulty;
use lablife_ai::mcts::{AlphaZeroTier, MctsConfig, SearchStrategy};
use lablife_rules::types::Power;

pub(super) const ANCHOR_EASY_ELO: f32 = 1220.0;
pub(super) const ANCHOR_MED_ELO: f32 = 1500.0;
pub(super) const ANCHOR_HARD_ELO: f32 = 1680.0;

#[derive(Debug, Clone, Copy)]
pub enum SeatAgent<'a> {
    Heuristic(AiDifficulty),
    AlphaZero { net: &'a FastNet, cfg: MctsConfig },
}

impl<'a> SeatAgent<'a> {
    pub fn az_eval(net: &'a FastNet, sims: usize, determinizations: usize) -> Self {
        let dets = determinizations.max(1);
        let strategy = if sims == 0 {
            SearchStrategy::Direct { temperature: 0.0 }
        } else if sims >= 4 {
            SearchStrategy::Gumbel {
                simulations: sims,
                determinizations: dets,
                top_k: 16,
                c_puct: 1.4,
                fpu_reduction: 0.24,
                temperature: 0.0,
                gumbel_noise: false,
                fast_argmax_clinch: false,
            }
        } else {
            SearchStrategy::Puct {
                simulations: sims,
                determinizations: dets,
                c_puct: 1.4,
                fpu_reduction: 0.24,
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.0,
                temperature: 0.0,
                prune_policy_target: false,
            }
        };
        Self::AlphaZero {
            net,
            cfg: MctsConfig::from_strategy(strategy, false),
        }
    }

    pub fn az_tier(net: &'a FastNet, tier: AlphaZeroTier) -> Self {
        Self::AlphaZero {
            net,
            cfg: tier.mcts_config(),
        }
    }
}

pub struct ArenaMatchResult {
    pub games: usize,
    pub win_rates: Vec<f32>,
    /// Physical seat win rates (`seat 0 .. N-1`, NOT un-rotated by agent index!).
    pub physical_seat_win_rates: Vec<f32>,
    /// Continuous finishing-rank score per agent (`1.0` = 1st, `0.0` = last; lower variance than binary WR in 4P/6P).
    pub avg_rank_scores: Vec<f32>,
    pub avg_turns: f32,
    pub p95_turns: f32,
    pub turns_cv: f32,
    pub sd_rate: f32,
    pub draw_rate: f32,
    /// Exact union rate `P(sudden_death ∪ draw)` without double-counting overlapping SD+draw games.
    pub sd_or_draw_rate: f32,
    pub avg_spread: f32,
    pub avg_runner_up_margin: f32,
    pub avg_dead_ends: f32,
    pub avg_voids: f32,
    pub avg_sabotage: f32,
    pub avg_lead_changes: f32,
    pub avg_late_lead_changes: f32,
    pub second_half_close_tension: f32,
    pub midpoint_leader_conversion_lift: f32,
    pub avg_policy_entropy: f32,
    pub avg_kl_policy_prior: f32,
    pub prior_top1_overthrown_rate: f32,
    pub avg_q_spread: f32,
    pub midgame_value_brier: f32,
    pub avg_sanctuary_self: f32,
    pub avg_sanctuary_perimeter: f32,
    pub avg_sanctuary_card: f32,
    pub avg_charm_peeks: f32,
    pub avg_charm_swaps: f32,
    pub avg_pick_goal_from_hand: f32,
    pub avg_chapter_pivots: f32,
    pub avg_side_hustle_triggers: f32,
    pub avg_greed_reinventions: f32,
    pub avg_void_swaps: f32,
    pub avg_void_keeps: f32,
    pub void_rate_when_goal_live: f32,
    pub dead_end_dodge_rate: f32,
    pub endowment_loss_turn_rate: f32,
    pub unclamped_punished_turn_rate: f32,
    pub command_damage_ratio: f32,
    pub scoring_turn_rate: f32,
    pub power_usage_totals: [u64; 16],
    pub power_fizzle_totals: [u64; 16],
    /// Involuntary fizzles only (both card powers dead, or dead chained power — excludes voluntary tactical no-op passes!).
    pub forced_power_fizzle_totals: [u64; 16],
    pub power_offered_totals: [u64; 16],
    pub power_chosen_totals: [u64; 16],
    pub hand_turns_held_totals: [u64; 16],
    pub hand_cards_played_totals: [u64; 16],
    pub power_pair_wins: [[u32; 16]; 16],
}

#[derive(Debug, Clone, Copy)]
pub enum AsyncSeatAgent {
    Heuristic(AiDifficulty),
    AlphaZero(MctsConfig),
    AlphaZeroModel(MctsConfig, usize),
}

pub struct SingleGameStats {
    pub(super) wins: Vec<f32>,
    pub(super) phys_wins: Vec<f32>,
    pub(super) rank_scores: Vec<f32>,
    pub(super) norm_scores: Vec<f32>,
    pub(super) turns: u32,
    pub(super) sd: bool,
    pub(super) is_draw: bool,
    pub(super) spread: f32,
    pub(super) runner_up_margin: f32,
    pub(super) dead_ends: u32,
    pub(super) voids: u32,
    pub(super) sabotage: u32,
    pub(super) lead_changes: u32,
    pub(super) late_lead_changes: u32,
    pub(super) close_tension_2nd: f32,
    pub(super) mid_leader_won: f32,
    pub(super) has_mid: bool,
    pub(super) avg_ent: f32,
    pub(super) avg_kl: f32,
    pub(super) overthrow_rate: f32,
    pub(super) avg_q_spread: f32,
    pub(super) brier_sum: f32,
    pub(super) brier_cnt: u32,
    pub(super) sanc_self: u32,
    pub(super) sanc_perim: u32,
    pub(super) sanc_card: u32,
    pub(super) charm_peeks: u32,
    pub(super) charm_swaps: u32,
    pub(super) pick_goal_from_hand_actions: u32,
    pub(super) chapter_pivots: u32,
    pub(super) side_hustle_triggers: u32,
    pub(super) greed_reinventions: u32,
    pub(super) void_swaps: u32,
    pub(super) void_keeps: u32,
    pub(super) voluntary_voids_live: u32,
    pub(super) dead_end_dodges: u32,
    pub(super) total_move_turns: u32,
    pub(super) endowment_loss_turns: u32,
    pub(super) unclamped_punished_turns: u32,
    pub(super) scoring_turns: u32,
    pub(super) total_player_turns: u32,
    pub(super) command_damage_pts: u32,
    pub(super) self_move_gain_pts: u32,
    pub(super) power_usage: [u32; 16],
    pub(super) power_fizzles: [u32; 16],
    pub(super) forced_power_fizzles: [u32; 16],
    pub(super) power_offered: [u32; 16],
    pub(super) power_chosen: [u32; 16],
    pub(super) hand_turns_held: [u32; 16],
    pub(super) hand_cards_played: [u32; 16],
    pub power_pair_wins: [[u32; 16]; 16],
}

impl SingleGameStats {
    /// Reorders agent-indexed `wins` and `rank_scores` according to `perm` (`new[i] = old[perm[i]]`).
    /// Used for interleaved 6P duplicate-deal pairing (`[E, C, P, E, C, P]` -> `[E, E, C, C, P, P]`).
    pub fn permute_agents(&mut self, perm: &[usize]) {
        debug_assert_eq!(perm.len(), self.wins.len());
        debug_assert_eq!(perm.len(), self.rank_scores.len());
        debug_assert_eq!(perm.len(), self.norm_scores.len());
        let new_wins: Vec<f32> = perm.iter().map(|&idx| self.wins[idx]).collect();
        let new_ranks: Vec<f32> = perm.iter().map(|&idx| self.rank_scores[idx]).collect();
        let new_norms: Vec<f32> = perm.iter().map(|&idx| self.norm_scores[idx]).collect();
        self.wins = new_wins;
        self.rank_scores = new_ranks;
        self.norm_scores = new_norms;
    }

    #[inline]
    pub fn rank_scores(&self) -> &[f32] {
        &self.rank_scores
    }

    #[inline]
    pub fn norm_scores(&self) -> &[f32] {
        &self.norm_scores
    }

    #[inline]
    pub fn sd(&self) -> bool {
        self.sd
    }

    #[inline]
    pub fn is_draw(&self) -> bool {
        self.is_draw
    }

    #[inline]
    pub fn turns(&self) -> u32 {
        self.turns
    }

    #[inline]
    pub fn late_lead_changes(&self) -> u32 {
        self.late_lead_changes
    }

    #[inline]
    pub fn close_tension_2nd(&self) -> f32 {
        self.close_tension_2nd
    }

    #[inline]
    pub fn runner_up_margin(&self) -> f32 {
        self.runner_up_margin
    }

    #[inline]
    pub fn avg_kl(&self) -> f32 {
        self.avg_kl
    }

    #[inline]
    pub fn avg_q_spread(&self) -> f32 {
        self.avg_q_spread
    }

    #[inline]
    pub fn dead_ends(&self) -> u32 {
        self.dead_ends
    }

    #[inline]
    pub fn voids(&self) -> u32 {
        self.voids
    }
}

/// Converts a 2-player win rate `p` into a logistic Elo delta relative to an opponent.
#[inline]
pub fn win_rate_to_elo_delta(p: f32) -> f32 {
    let clamped = p.clamp(0.015, 0.985);
    400.0 * (clamped / (1.0 - clamped)).log10()
}

/// Converts an N-player win rate (1 agent vs N-1 identical opponents) into an equivalent 2P Elo delta
/// via Bradley-Terry odds `p / ((1 - p) / (N - 1))`.
#[inline]
pub fn multiplayer_win_rate_to_elo_delta(p: f32, n: usize) -> f32 {
    let clamped = p.clamp(0.015, 0.985);
    let opp_count = (n.saturating_sub(1)).max(1) as f32;
    let odds = (clamped * opp_count) / (1.0 - clamped);
    400.0 * odds.log10()
}

/// Held-out OOD 12-power subset A: drops Gusto, Command, Deviance, Brawn.
pub fn ood_power_subset_a() -> Vec<Power> {
    Power::ALL
        .iter()
        .copied()
        .filter(|p| {
            !matches!(
                p,
                Power::Gusto | Power::Command | Power::Deviance | Power::Brawn
            )
        })
        .collect()
}

/// Held-out OOD 12-power subset B: drops Faith, Wit, Lust, Greed (zero chaining / zero bonus turns).
pub fn ood_power_subset_b() -> Vec<Power> {
    Power::ALL
        .iter()
        .copied()
        .filter(|p| !matches!(p, Power::Faith | Power::Wit | Power::Lust | Power::Greed))
        .collect()
}
