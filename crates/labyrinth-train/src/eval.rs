use crate::model::FastNet;
use crate::selfplay::build_subset_deck;
use labyrinth_ai::encoder::{encode_actions, encode_state, get_candidate_actions};
use labyrinth_ai::heuristic::{choose_ai_action, evaluate_move_outlook, AiDifficulty};
use labyrinth_ai::mcts::{
    run_mcts_with_session, run_mcts_with_session_async, AlphaZeroTier, AsyncLeafEvaluator,
    MctsConfig, MctsSession,
};
use labyrinth_deck::hash_seed;
use labyrinth_rules::engine::{
    apply_action, apply_action_mut, create_game, get_acting_player_index, get_legal_actions,
};
use labyrinth_rules::types::{
    BoardModifyScope, CommandMode, DeckExhaustionMode, DevianceMode, FreshHexMode, GameAction,
    GamePhase, GoalSwapMode, HazardMoveMode, KnowHowMode, LuckMode, PlaymatRimMode, Power,
    RulesetConfig, SanctuaryMode, TurnOrderMode, VoidBehavior, STEPS_PER_MOVE,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Debug, Clone, Copy)]
pub enum SeatAgent<'a> {
    Heuristic(AiDifficulty),
    AlphaZero { net: &'a FastNet, cfg: MctsConfig },
}

impl<'a> SeatAgent<'a> {
    pub fn az_eval(net: &'a FastNet, sims: usize, determinizations: usize) -> Self {
        Self::AlphaZero {
            net,
            cfg: MctsConfig {
                simulations: sims,
                determinizations: determinizations.max(1),
                c_puct: 1.4,
                fpu_reduction: 0.24,
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.0,
                temperature: 0.0,
                use_gumbel: sims >= 4,
                gumbel_top_k: 16,
                gumbel_noise: false,
                prune_policy_target: false,
                record_features: false,
                fast_argmax_clinch: false,
            },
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
    pub avg_void_swaps: f32,
    pub avg_void_keeps: f32,
    pub void_rate_when_goal_live: f32,
    pub dead_end_dodge_rate: f32,
    pub endowment_loss_turn_rate: f32,
    pub unclamped_punished_turn_rate: f32,
    pub command_damage_ratio: f32,
    pub constructive_turn_rate: f32,
    pub dual_purpose_turn_rate: f32,
    pub pure_grief_turn_rate: f32,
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
    wins: Vec<f32>,
    phys_wins: Vec<f32>,
    rank_scores: Vec<f32>,
    norm_scores: Vec<f32>,
    turns: u32,
    sd: bool,
    is_draw: bool,
    spread: f32,
    runner_up_margin: f32,
    dead_ends: u32,
    voids: u32,
    sabotage: u32,
    lead_changes: u32,
    late_lead_changes: u32,
    close_tension_2nd: f32,
    mid_leader_won: f32,
    has_mid: bool,
    avg_ent: f32,
    avg_kl: f32,
    overthrow_rate: f32,
    avg_q_spread: f32,
    brier_sum: f32,
    brier_cnt: u32,
    sanc_self: u32,
    sanc_perim: u32,
    void_swaps: u32,
    void_keeps: u32,
    voluntary_voids_live: u32,
    dead_end_dodges: u32,
    total_move_turns: u32,
    endowment_loss_turns: u32,
    unclamped_punished_turns: u32,
    scoring_turns: u32,
    total_player_turns: u32,
    command_damage_pts: u32,
    self_move_gain_pts: u32,
    constructive: u32,
    dual_purpose: u32,
    pure_grief: u32,
    spatial_classified: u32,
    power_usage: [u32; 16],
    power_fizzles: [u32; 16],
    forced_power_fizzles: [u32; 16],
    power_offered: [u32; 16],
    power_chosen: [u32; 16],
    hand_turns_held: [u32; 16],
    hand_cards_played: [u32; 16],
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

/// Lossless, associative per-match accumulator enabling prefix-preserving CRN ASHA
/// (`merge(acc(0..12), acc(12..24)).finalize()` is bit-identical to monolithic `acc(0..24)`!).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArenaMatchAccumulator {
    pub n: usize,
    pub games: usize,
    pub total_wins: Vec<f32>,
    pub total_phys_wins: Vec<f32>,
    pub total_ranks: Vec<f32>,
    pub turns_vec: Vec<u32>,
    pub turn_sum: f32,
    pub sd_sum: f32,
    pub draw_sum: f32,
    #[serde(default)]
    pub sd_or_draw_sum: f32,
    pub spread_sum: f32,
    pub ru_margin_sum: f32,
    pub de_sum: f32,
    pub void_sum: f32,
    pub sab_sum: f32,
    pub lc_sum: f32,
    pub late_lc_sum: f32,
    pub close_2nd_sum: f32,
    pub mid_won_sum: f32,
    pub mid_cnt: f32,
    pub ent_sum: f32,
    pub kl_sum: f32,
    pub overthrow_sum: f32,
    pub q_spread_sum: f32,
    pub brier_sum: f32,
    pub brier_cnt: u64,
    pub sanc_self_sum: f32,
    pub sanc_perim_sum: f32,
    pub void_swap_sum: f32,
    pub void_keep_sum: f32,
    pub vvl_tot: u64,
    pub ded_tot: u64,
    pub mv_tot: u64,
    pub end_loss_tot: u64,
    pub unclamp_tot: u64,
    pub scoring_turn_tot: u64,
    pub pturn_tot: u64,
    pub cmd_dmg_tot: u64,
    pub self_gain_tot: u64,
    pub const_tot: u64,
    pub dual_tot: u64,
    pub grief_tot: u64,
    pub sp_tot: u64,
    pub pwr_totals: [u64; 16],
    pub pwr_fizzle_totals: [u64; 16],
    pub forced_pwr_fizzle_totals: [u64; 16],
    pub pwr_off_totals: [u64; 16],
    pub pwr_cho_totals: [u64; 16],
    pub h_held_totals: [u64; 16],
    pub h_play_totals: [u64; 16],
    pub pair_wins_totals: [[u32; 16]; 16],
}

impl ArenaMatchAccumulator {
    pub fn new(n: usize) -> Self {
        Self {
            n,
            games: 0,
            total_wins: vec![0.0; n],
            total_phys_wins: vec![0.0; n],
            total_ranks: vec![0.0; n],
            turns_vec: Vec::new(),
            turn_sum: 0.0,
            sd_sum: 0.0,
            draw_sum: 0.0,
            sd_or_draw_sum: 0.0,
            spread_sum: 0.0,
            ru_margin_sum: 0.0,
            de_sum: 0.0,
            void_sum: 0.0,
            sab_sum: 0.0,
            lc_sum: 0.0,
            late_lc_sum: 0.0,
            close_2nd_sum: 0.0,
            mid_won_sum: 0.0,
            mid_cnt: 0.0,
            ent_sum: 0.0,
            kl_sum: 0.0,
            overthrow_sum: 0.0,
            q_spread_sum: 0.0,
            brier_sum: 0.0,
            brier_cnt: 0,
            sanc_self_sum: 0.0,
            sanc_perim_sum: 0.0,
            void_swap_sum: 0.0,
            void_keep_sum: 0.0,
            vvl_tot: 0,
            ded_tot: 0,
            mv_tot: 0,
            end_loss_tot: 0,
            unclamp_tot: 0,
            scoring_turn_tot: 0,
            pturn_tot: 0,
            cmd_dmg_tot: 0,
            self_gain_tot: 0,
            const_tot: 0,
            dual_tot: 0,
            grief_tot: 0,
            sp_tot: 0,
            pwr_totals: [0; 16],
            pwr_fizzle_totals: [0; 16],
            forced_pwr_fizzle_totals: [0; 16],
            pwr_off_totals: [0; 16],
            pwr_cho_totals: [0; 16],
            h_held_totals: [0; 16],
            h_play_totals: [0; 16],
            pair_wins_totals: [[0; 16]; 16],
        }
    }

    pub fn push(&mut self, r: &SingleGameStats) {
        self.games += 1;
        for i in 0..self.n {
            self.total_wins[i] += r.wins[i];
            self.total_phys_wins[i] += r.phys_wins[i];
            self.total_ranks[i] += r.rank_scores[i];
        }
        self.turns_vec.push(r.turns);
        self.turn_sum += r.turns as f32;
        if r.sd {
            self.sd_sum += 1.0;
        }
        if r.is_draw {
            self.draw_sum += 1.0;
        }
        if r.sd || r.is_draw {
            self.sd_or_draw_sum += 1.0;
        }
        self.spread_sum += r.spread;
        self.ru_margin_sum += r.runner_up_margin;
        self.de_sum += r.dead_ends as f32;
        self.void_sum += r.voids as f32;
        self.sab_sum += r.sabotage as f32;
        self.lc_sum += r.lead_changes as f32;
        self.late_lc_sum += r.late_lead_changes as f32;
        self.close_2nd_sum += r.close_tension_2nd;
        if r.has_mid {
            self.mid_won_sum += r.mid_leader_won;
            self.mid_cnt += 1.0;
        }
        self.ent_sum += r.avg_ent;
        self.kl_sum += r.avg_kl;
        self.overthrow_sum += r.overthrow_rate;
        self.q_spread_sum += r.avg_q_spread;
        if r.brier_cnt > 0 {
            self.brier_sum += r.brier_sum / (r.brier_cnt as f32);
            self.brier_cnt += 1;
        }
        self.sanc_self_sum += r.sanc_self as f32;
        self.sanc_perim_sum += r.sanc_perim as f32;
        self.void_swap_sum += r.void_swaps as f32;
        self.void_keep_sum += r.void_keeps as f32;
        self.vvl_tot += r.voluntary_voids_live as u64;
        self.ded_tot += r.dead_end_dodges as u64;
        self.mv_tot += r.total_move_turns as u64;
        self.end_loss_tot += r.endowment_loss_turns as u64;
        self.unclamp_tot += r.unclamped_punished_turns as u64;
        self.scoring_turn_tot += r.scoring_turns as u64;
        self.pturn_tot += r.total_player_turns as u64;
        self.cmd_dmg_tot += r.command_damage_pts as u64;
        self.self_gain_tot += r.self_move_gain_pts as u64;
        self.const_tot += r.constructive as u64;
        self.dual_tot += r.dual_purpose as u64;
        self.grief_tot += r.pure_grief as u64;
        self.sp_tot += r.spatial_classified as u64;
        for i in 0..16 {
            self.pwr_totals[i] += r.power_usage[i] as u64;
            self.pwr_fizzle_totals[i] += r.power_fizzles[i] as u64;
            self.forced_pwr_fizzle_totals[i] += r.forced_power_fizzles[i] as u64;
            self.pwr_off_totals[i] += r.power_offered[i] as u64;
            self.pwr_cho_totals[i] += r.power_chosen[i] as u64;
            self.h_held_totals[i] += r.hand_turns_held[i] as u64;
            self.h_play_totals[i] += r.hand_cards_played[i] as u64;
            for j in 0..16 {
                self.pair_wins_totals[i][j] += r.power_pair_wins[i][j];
            }
        }
    }

    pub fn merge(&mut self, other: &Self) {
        assert_eq!(self.n, other.n);
        self.games += other.games;
        for i in 0..self.n {
            self.total_wins[i] += other.total_wins[i];
            self.total_phys_wins[i] += other.total_phys_wins[i];
            self.total_ranks[i] += other.total_ranks[i];
        }
        self.turns_vec.extend_from_slice(&other.turns_vec);
        self.turn_sum += other.turn_sum;
        self.sd_sum += other.sd_sum;
        self.draw_sum += other.draw_sum;
        self.sd_or_draw_sum += other.sd_or_draw_sum;
        self.spread_sum += other.spread_sum;
        self.ru_margin_sum += other.ru_margin_sum;
        self.de_sum += other.de_sum;
        self.void_sum += other.void_sum;
        self.sab_sum += other.sab_sum;
        self.lc_sum += other.lc_sum;
        self.late_lc_sum += other.late_lc_sum;
        self.close_2nd_sum += other.close_2nd_sum;
        self.mid_won_sum += other.mid_won_sum;
        self.mid_cnt += other.mid_cnt;
        self.ent_sum += other.ent_sum;
        self.kl_sum += other.kl_sum;
        self.overthrow_sum += other.overthrow_sum;
        self.q_spread_sum += other.q_spread_sum;
        self.brier_sum += other.brier_sum;
        self.brier_cnt += other.brier_cnt;
        self.sanc_self_sum += other.sanc_self_sum;
        self.sanc_perim_sum += other.sanc_perim_sum;
        self.void_swap_sum += other.void_swap_sum;
        self.void_keep_sum += other.void_keep_sum;
        self.vvl_tot += other.vvl_tot;
        self.ded_tot += other.ded_tot;
        self.mv_tot += other.mv_tot;
        self.end_loss_tot += other.end_loss_tot;
        self.unclamp_tot += other.unclamp_tot;
        self.scoring_turn_tot += other.scoring_turn_tot;
        self.pturn_tot += other.pturn_tot;
        self.cmd_dmg_tot += other.cmd_dmg_tot;
        self.self_gain_tot += other.self_gain_tot;
        self.const_tot += other.const_tot;
        self.dual_tot += other.dual_tot;
        self.grief_tot += other.grief_tot;
        self.sp_tot += other.sp_tot;
        for i in 0..16 {
            self.pwr_totals[i] += other.pwr_totals[i];
            self.pwr_fizzle_totals[i] += other.pwr_fizzle_totals[i];
            self.forced_pwr_fizzle_totals[i] += other.forced_pwr_fizzle_totals[i];
            self.pwr_off_totals[i] += other.pwr_off_totals[i];
            self.pwr_cho_totals[i] += other.pwr_cho_totals[i];
            self.h_held_totals[i] += other.h_held_totals[i];
            self.h_play_totals[i] += other.h_play_totals[i];
            for j in 0..16 {
                self.pair_wins_totals[i][j] += other.pair_wins_totals[i][j];
            }
        }
    }

    pub fn finalize(&self) -> ArenaMatchResult {
        let denom = self.games.max(1) as f32;
        let avg_turns = self.turn_sum / denom;
        let mut turns_sorted = self.turns_vec.clone();
        turns_sorted.sort_unstable();
        let p95_idx = (((turns_sorted.len() as f32) * 0.95).floor() as usize)
            .min(turns_sorted.len().saturating_sub(1));
        let p95_turns = turns_sorted.get(p95_idx).copied().unwrap_or(0) as f32;
        let var_denom = if self.games > 1 {
            (self.games - 1) as f32
        } else {
            1.0
        };
        let var_turns = turns_sorted
            .iter()
            .map(|&t| {
                let d = (t as f32) - avg_turns;
                d * d
            })
            .sum::<f32>()
            / var_denom;
        let turns_cv = if avg_turns > 1e-3 {
            var_turns.sqrt() / avg_turns
        } else {
            0.0
        };
        let mid_conv_lift = if self.mid_cnt > 0.0 {
            (self.mid_won_sum / self.mid_cnt) * (self.n as f32)
        } else {
            1.0
        };

        ArenaMatchResult {
            games: self.games,
            win_rates: self.total_wins.iter().map(|&w| w / denom).collect(),
            physical_seat_win_rates: self.total_phys_wins.iter().map(|&w| w / denom).collect(),
            avg_rank_scores: self.total_ranks.iter().map(|&r| r / denom).collect(),
            avg_turns,
            p95_turns,
            turns_cv,
            sd_rate: self.sd_sum / denom,
            draw_rate: self.draw_sum / denom,
            avg_spread: self.spread_sum / denom,
            avg_runner_up_margin: self.ru_margin_sum / denom,
            avg_dead_ends: self.de_sum / denom,
            avg_voids: self.void_sum / denom,
            avg_sabotage: self.sab_sum / denom,
            avg_lead_changes: self.lc_sum / denom,
            avg_late_lead_changes: self.late_lc_sum / denom,
            second_half_close_tension: self.close_2nd_sum / denom,
            midpoint_leader_conversion_lift: mid_conv_lift,
            avg_policy_entropy: self.ent_sum / denom,
            avg_kl_policy_prior: self.kl_sum / denom,
            prior_top1_overthrown_rate: self.overthrow_sum / denom,
            avg_q_spread: self.q_spread_sum / denom,
            midgame_value_brier: if self.brier_cnt > 0 {
                self.brier_sum / (self.brier_cnt as f32)
            } else {
                0.0
            },
            avg_sanctuary_self: self.sanc_self_sum / denom,
            avg_sanctuary_perimeter: self.sanc_perim_sum / denom,
            avg_void_swaps: self.void_swap_sum / denom,
            avg_void_keeps: self.void_keep_sum / denom,
            void_rate_when_goal_live: (self.vvl_tot as f32) / (self.mv_tot.max(1) as f32) * 100.0,
            dead_end_dodge_rate: (self.ded_tot as f32) / (self.mv_tot.max(1) as f32) * 100.0,
            endowment_loss_turn_rate: (self.end_loss_tot as f32) / (self.pturn_tot.max(1) as f32),
            unclamped_punished_turn_rate: (self.unclamp_tot as f32)
                / (self.pturn_tot.max(1) as f32),
            command_damage_ratio: (self.cmd_dmg_tot as f32) / (self.self_gain_tot.max(1) as f32),
            constructive_turn_rate: (self.const_tot as f32) / (self.sp_tot.max(1) as f32),
            dual_purpose_turn_rate: (self.dual_tot as f32) / (self.sp_tot.max(1) as f32),
            pure_grief_turn_rate: (self.grief_tot as f32) / (self.sp_tot.max(1) as f32),
            scoring_turn_rate: (self.scoring_turn_tot as f32) / (self.pturn_tot.max(1) as f32),
            power_usage_totals: self.pwr_totals,
            power_fizzle_totals: self.pwr_fizzle_totals,
            forced_power_fizzle_totals: self.forced_pwr_fizzle_totals,
            power_offered_totals: self.pwr_off_totals,
            power_chosen_totals: self.pwr_cho_totals,
            hand_turns_held_totals: self.h_held_totals,
            hand_cards_played_totals: self.h_play_totals,
            power_pair_wins: self.pair_wins_totals,
        }
    }
}

/// Async single-game runner driving cooperative GPU fibers (identical CRN seeding, rotation,
/// telemetry, and scoring logic to `run_arena_match`!).
pub async fn play_single_arena_game_async<E: AsyncLeafEvaluator>(
    label: &str,
    agents: &[AsyncSeatAgent],
    eval: &E,
    target_points: i16,
    ruleset: &RulesetConfig,
    power_subset: Option<&[Power]>,
    g: usize,
) -> SingleGameStats {
    play_single_arena_game_async_ex(label, agents, eval, target_points, ruleset, power_subset, None, g, None, true).await
}

#[allow(clippy::too_many_arguments)]
pub async fn play_single_arena_game_async_ex<E: AsyncLeafEvaluator>(
    label: &str,
    agents: &[AsyncSeatAgent],
    eval: &E,
    target_points: i16,
    ruleset: &RulesetConfig,
    power_subset: Option<&[Power]>,
    cached_deck: Option<std::sync::Arc<[labyrinth_rules::types::CardDef]>>,
    g: usize,
    deal_idx_override: Option<usize>,
    collect_full_telemetry: bool,
) -> SingleGameStats {
    let n = agents.len();
    let use_crn = label.starts_with("crn");
    let deal_idx = deal_idx_override.unwrap_or(g);
    let seed = if use_crn {
        format!("crn-{n}p-g{deal_idx}")
    } else {
        format!("arena-{label}-{n}p-T{target_points}-{deal_idx}")
    };
    let prebuilt = cached_deck.or_else(|| power_subset.map(|sub| build_subset_deck(&seed, sub)));
    let mut state = create_game(&seed, n, target_points, ruleset.clone(), prebuilt)
        .expect("valid arena game config");
    let mut rng = hash_seed(&format!("play:{seed}:g{g}"));
    let rot = g % n;
    let mut sessions: Vec<MctsSession> = (0..n).map(|_| MctsSession::new()).collect();

    let mut steps = 0usize;
    let mut lead_changes = 0u32;
    let mut late_lead_changes = 0u32;
    let mut last_sole_leader: Option<usize> = None;
    let mut last_late_leader: Option<usize> = None;
    let late_threshold = ((target_points as f32) * 0.35).ceil().max(1.0) as i16;
    let mut turn_scores_history: Vec<(u32, Vec<i16>)> = Vec::with_capacity(80);
    let mut last_recorded_turn = 0u32;

    let mut entropy_sum = 0.0f32;
    let mut entropy_cnt = 0u32;
    let mut kl_sum = 0.0f32;
    let mut overthrow_sum = 0u32;
    let mut q_spread_sum = 0.0f32;
    let mut search_cnt = 0u32;
    let mut midgame_preds: Vec<(usize, f32)> = Vec::new();
    let mut last_brier_turn = 0u32;
    let mut power_pair_wins = [[0u32; 16]; 16];
    let mut forced_power_fizzles = [0u32; 16];
    let mut last_choose_other_was_live = false;
    let mut constructive = 0u32;
    let mut dual_purpose = 0u32;
    let mut pure_grief = 0u32;
    let mut spatial_classified = 0u32;

    while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 3500 {
        let actor = get_acting_player_index(&state).expect("acting player") as usize;
        let orig_agent_idx = (actor + rot) % n;
        let action = match agents[orig_agent_idx] {
            AsyncSeatAgent::Heuristic(diff) => choose_ai_action(&state, diff, &mut rng),
            AsyncSeatAgent::AlphaZero(cfg) | AsyncSeatAgent::AlphaZeroModel(cfg, _) => {
                let sr = run_mcts_with_session_async(
                    &state,
                    eval,
                    &cfg,
                    &mut rng,
                    Some(&mut sessions[actor]),
                )
                .await;
                if collect_full_telemetry {
                    if sr.visit_policy.len() >= 2 {
                        let h: f32 = sr
                            .visit_policy
                            .iter()
                            .filter(|&&p| p > 1e-6)
                            .map(|&p| -p * p.ln())
                            .sum();
                        entropy_sum += h / (sr.visit_policy.len() as f32).ln().max(1e-6);
                        entropy_cnt += 1;
                        if cfg.simulations > 0 {
                            kl_sum += sr.kl_policy_prior;
                            if sr.prior_top1_overthrown {
                                overthrow_sum += 1;
                            }
                            q_spread_sum += sr.q_spread;
                            search_cnt += 1;
                        }
                    }
                    if sr.visit_policy.len() >= 2
                        && state.turn >= 6
                        && state.turn <= 42
                        && (state.turn - 6).is_multiple_of(n as u32 + 1)
                        && state.turn != last_brier_turn
                        && midgame_preds.len() < 12
                    {
                        last_brier_turn = state.turn;
                        midgame_preds.push((actor, sr.root_value[0]));
                    }
                }
                sr.chosen_action
            }
        };

        if collect_full_telemetry {
            if let GamePhase::ChoosePower {
                played_card_id,
                ref luck_chain,
                ..
            } = state.phase
            {
                if let GameAction::ChoosePower { power } = action {
                    let ps = state.card(played_card_id).powers;
                    let other = if ps[0] == power { ps[1] } else { ps[0] };
                    if luck_chain.is_none() {
                        power_pair_wins[power.index()][other.index()] += 1;
                    }
                    last_choose_other_was_live =
                        apply_action(&state, GameAction::ChoosePower { power: other }).is_ok_and(
                            |alt| {
                                let la = get_legal_actions(&alt, 2);
                                !(la.len() == 1 && matches!(la[0], GameAction::PowerFizzle))
                            },
                        );
                } else {
                    last_choose_other_was_live = false;
                }
            } else if let GamePhase::ResolvePower { ref pending, .. } = state.phase {
                if matches!(action, GameAction::PowerFizzle)
                    && (pending.chain_sources.len() > 1 || !last_choose_other_was_live)
                {
                    forced_power_fizzles[pending.power.index()] += 1;
                }
                last_choose_other_was_live = false;
            } else {
                last_choose_other_was_live = false;
            }
        }

        let track_spatial = collect_full_telemetry
            && matches!(
                action,
                GameAction::PlayCard { .. }
                    | GameAction::PowerLogic { .. }
                    | GameAction::PowerBrawn { .. }
                    | GameAction::PowerDeviance { .. }
                    | GameAction::PowerCreativity { .. }
                    | GameAction::PowerKnowHow { .. }
            );
        let (pre_self_out, pre_opp_out, top_opp_id) = if track_spatial {
            let s_out = state.players[actor]
                .explorer
                .map_or(0.0, |ex| {
                    evaluate_move_outlook(
                        &state,
                        actor as u8,
                        ex,
                        STEPS_PER_MOVE,
                        true,
                        0,
                    )
                });
            let mut best_opp = None;
            let mut best_sc = i16::MIN;
            for p in &state.players {
                if p.id as usize != actor && p.explorer.is_some() && p.score > best_sc {
                    best_sc = p.score;
                    best_opp = Some(p.id);
                }
            }
            let o_out = best_opp
                .and_then(|oid| {
                    state.players[oid as usize].explorer.map(|ex| {
                        evaluate_move_outlook(
                            &state,
                            oid,
                            ex,
                            STEPS_PER_MOVE,
                            true,
                            0,
                        )
                    })
                })
                .unwrap_or(0.0);
            (s_out, o_out, best_opp)
        } else {
            (0.0, 0.0, None)
        };

        let prev_meta = labyrinth_ai::mcts::SessionPrevMeta::capture(&state);
        apply_action_mut(&mut state, action).expect("arena action legal");
        sessions[actor].advance_after_action_meta(prev_meta, action, &state);
        for (si, sess) in sessions.iter_mut().enumerate() {
            if si != actor {
                sess.clear();
            }
        }

        if track_spatial {
            let post_self_out = state.players[actor]
                .explorer
                .map_or(0.0, |ex| {
                    evaluate_move_outlook(
                        &state,
                        actor as u8,
                        ex,
                        STEPS_PER_MOVE,
                        true,
                        0,
                    )
                });
            let post_opp_out = top_opp_id
                .and_then(|oid| {
                    state.players[oid as usize].explorer.map(|ex| {
                        evaluate_move_outlook(
                            &state,
                            oid,
                            ex,
                            STEPS_PER_MOVE,
                            true,
                            0,
                        )
                    })
                })
                .unwrap_or(0.0);
            let d_self = post_self_out - pre_self_out;
            let d_opp = post_opp_out - pre_opp_out;
            spatial_classified += 1;
            if d_self > 0.15 && d_opp < -0.15 {
                dual_purpose += 1;
            } else if d_self > 0.15 {
                constructive += 1;
            } else if d_opp < -0.15 {
                pure_grief += 1;
            }
        }

        if collect_full_telemetry {
            if state.turn > last_recorded_turn {
                last_recorded_turn = state.turn;
                turn_scores_history
                    .push((state.turn, state.players.iter().map(|p| p.score).collect()));
            }

            let max_sc = state.players.iter().map(|p| p.score).max().unwrap_or(0);
            if max_sc > 0 {
                let leaders: Vec<usize> = state
                    .players
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.score == max_sc)
                    .map(|(i, _)| i)
                    .collect();
                if leaders.len() == 1 {
                    let sole = Some(leaders[0]);
                    if last_sole_leader.is_some() && last_sole_leader != sole {
                        lead_changes += 1;
                    }
                    last_sole_leader = sole;
                    if max_sc >= late_threshold {
                        if last_late_leader.is_some() && last_late_leader != sole {
                            late_lead_changes += 1;
                        }
                        last_late_leader = sole;
                    }
                }
            }
        }
        steps += 1;
    }

    let mut wins = vec![0.0f32; n];
    let mut phys_wins = vec![0.0f32; n];
    let mut is_draw = true;
    if let GamePhase::GameOver { winner_ids, .. } = &state.phase
        && !winner_ids.is_empty() {
            is_draw = false;
            let share = 1.0 / (winner_ids.len() as f32);
            for &wid in winner_ids {
                let seat = wid as usize;
                phys_wins[seat] += share;
                let orig = (seat + rot) % n;
                wins[orig] += share;
            }
        }

    let mut rank_scores = vec![0.0f32; n];
    if n > 1 {
        let mut scores_by_seat: Vec<(usize, i16, bool)> = state
            .players
            .iter()
            .enumerate()
            .map(|(i, p)| (i, p.score, phys_wins[i] > 0.0))
            .collect();
        scores_by_seat.sort_by(|a, b| b.2.cmp(&a.2).then(b.1.cmp(&a.1)));
        let mut idx = 0usize;
        while idx < n {
            let mut end = idx + 1;
            while end < n
                && scores_by_seat[end].2 == scores_by_seat[idx].2
                && scores_by_seat[end].1 == scores_by_seat[idx].1
            {
                end += 1;
            }
            let avg_pos = ((idx + end - 1) as f32) * 0.5;
            let r_score = 1.0 - (avg_pos / ((n - 1) as f32));
            for &(seat, _, _) in &scores_by_seat[idx..end] {
                let orig = (seat + rot) % n;
                rank_scores[orig] = r_score;
            }
            idx = end;
        }
    }

    let mut close_tension_2nd = 0.0f32;
    let mut mid_leader_won = 0.0f32;
    let mut has_mid = false;
    if turn_scores_history.len() >= 4 {
        let mid_i = turn_scores_history.len() / 2;
        let half_slice = &turn_scores_history[mid_i..];
        let mp = state.ruleset.match_points.max(1);
        let mut close_cnt = 0u32;
        for (_, scs) in half_slice {
            let mut s_sorted = scs.clone();
            s_sorted.sort_by(|a, b| b.cmp(a));
            if s_sorted.len() >= 2 && (s_sorted[0] - s_sorted[1]) <= mp {
                close_cnt += 1;
            }
        }
        close_tension_2nd = (close_cnt as f32) / (half_slice.len() as f32);

        let mid_scs = &turn_scores_history[mid_i].1;
        let mid_max = *mid_scs.iter().max().unwrap_or(&0);
        if mid_max > 0 && !is_draw {
            let mid_tied = mid_scs.iter().filter(|&&sc| sc == mid_max).count() as f32;
            has_mid = true;
            for (seat, &sc) in mid_scs.iter().enumerate() {
                if sc == mid_max && phys_wins[seat] > 0.0 {
                    mid_leader_won += phys_wins[seat] / mid_tied;
                }
            }
        }
    }

    let mut brier_sum = 0.0f32;
    let mut brier_cnt = 0u32;
    for (seat, pred) in midgame_preds {
        let actual = phys_wins[seat];
        let err = pred - actual;
        brier_sum += err * err;
        brier_cnt += 1;
    }

    let mut sorted_final: Vec<i16> = state.players.iter().map(|p| p.score).collect();
    sorted_final.sort_by(|a, b| b.cmp(a));
    let max_s = sorted_final.first().copied().unwrap_or(0);
    let second_s = sorted_final.get(1).copied().unwrap_or(max_s);
    let min_s = sorted_final.last().copied().unwrap_or(0);
    let runner_up_margin = ((max_s - second_s) as f32) / (target_points.max(1) as f32);

    let mut norm_scores = vec![0.0f32; n];
    let inv_target = 1.0 / (target_points.max(1) as f32);
    for (seat, p) in state.players.iter().enumerate() {
        let orig = (seat + rot) % n;
        norm_scores[orig] = (p.score as f32) * inv_target;
    }

    SingleGameStats {
        wins,
        phys_wins,
        rank_scores,
        norm_scores,
        turns: state.turn,
        sd: state.telemetry.sudden_death_triggered,
        is_draw,
        spread: (max_s - min_s) as f32,
        runner_up_margin,
        dead_ends: state.telemetry.dead_ends,
        voids: state.telemetry.voids,
        sabotage: state.telemetry.sabotage_powers,
        lead_changes,
        late_lead_changes,
        close_tension_2nd,
        mid_leader_won,
        has_mid,
        avg_ent: if entropy_cnt > 0 { entropy_sum / entropy_cnt as f32 } else { 0.0 },
        avg_kl: if search_cnt > 0 { kl_sum / search_cnt as f32 } else { 0.0 },
        overthrow_rate: if search_cnt > 0 {
            overthrow_sum as f32 / search_cnt as f32
        } else {
            0.0
        },
        avg_q_spread: if search_cnt > 0 {
            q_spread_sum / search_cnt as f32
        } else {
            0.0
        },
        brier_sum,
        brier_cnt,
        sanc_self: state.telemetry.sanctuary_self_uses,
        sanc_perim: state.telemetry.sanctuary_perimeter_uses,
        void_swaps: state.telemetry.void_goal_swaps,
        void_keeps: state.telemetry.void_goal_keeps,
        voluntary_voids_live: state.telemetry.voluntary_voids_live_goal,
        dead_end_dodges: state.telemetry.dead_end_dodges,
        total_move_turns: state.telemetry.total_move_turns,
        endowment_loss_turns: state.telemetry.endowment_loss_turns,
        unclamped_punished_turns: state.telemetry.unclamped_punished_turns,
        scoring_turns: state.telemetry.scoring_turns,
        total_player_turns: state.telemetry.total_player_turns,
        command_damage_pts: state.telemetry.command_damage_pts,
        self_move_gain_pts: state.telemetry.self_move_gain_pts,
        constructive,
        dual_purpose,
        pure_grief,
        spatial_classified,
        power_usage: state.telemetry.power_usage,
        power_fizzles: state.telemetry.power_fizzles,
        forced_power_fizzles,
        power_offered: state.telemetry.power_offered,
        power_chosen: state.telemetry.power_chosen,
        hand_turns_held: state.telemetry.hand_turns_held,
        hand_cards_played: state.telemetry.hand_cards_played,
        power_pair_wins,
    }
}

/// Plays `games` seat-rotated matches in parallel across all CPU cores (optionally on a custom power subset).
/// When `label` starts with `"crn"`, uses Common Random Numbers (`crn-{n}p-g{g}`) so every ruleset shares
/// identical deck shuffles and opening hands.
pub fn run_arena_match(
    label: &str,
    agents: &[SeatAgent<'_>],
    target_points: i16,
    ruleset: &RulesetConfig,
    power_subset: Option<&[Power]>,
    games: usize,
) -> ArenaMatchResult {
    let n = agents.len();
    let use_crn = label.starts_with("crn");
    let results: Vec<SingleGameStats> = (0..games)
        .into_par_iter()
        .map(|g| {
            let seed = if use_crn {
                format!("crn-{n}p-g{g}")
            } else {
                format!("arena-{label}-{n}p-T{target_points}-{g}")
            };
            let prebuilt = power_subset.map(|sub| build_subset_deck(&seed, sub));
            let mut state = create_game(&seed, n, target_points, ruleset.clone(), prebuilt)
        .expect("valid arena game config");
            let mut rng = hash_seed(&format!("play:{seed}"));
            let rot = g % n;
            let mut sessions: Vec<MctsSession> = (0..n).map(|_| MctsSession::new()).collect();

            let mut steps = 0usize;
            let mut lead_changes = 0u32;
            let mut late_lead_changes = 0u32;
            let mut last_sole_leader: Option<usize> = None;
            let mut last_late_leader: Option<usize> = None;
            let late_threshold = ((target_points as f32) * 0.35).ceil().max(1.0) as i16;
            let mut turn_scores_history: Vec<(u32, Vec<i16>)> = Vec::with_capacity(80);
            let mut last_recorded_turn = 0u32;

            let mut entropy_sum = 0.0f32;
            let mut entropy_cnt = 0u32;
            let mut kl_sum = 0.0f32;
            let mut overthrow_sum = 0u32;
            let mut q_spread_sum = 0.0f32;
            let mut search_cnt = 0u32;
            let mut midgame_preds: Vec<(usize, f32)> = Vec::new();
            let mut last_brier_turn = 0u32;
            let mut power_pair_wins = [[0u32; 16]; 16];
            let mut forced_power_fizzles = [0u32; 16];
            let mut last_choose_other_was_live = false;
            let mut constructive = 0u32;
            let mut dual_purpose = 0u32;
            let mut pure_grief = 0u32;
            let mut spatial_classified = 0u32;

            while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 3500 {
                let actor = get_acting_player_index(&state).expect("acting player") as usize;
                let orig_agent_idx = (actor + rot) % n;
                let action = match agents[orig_agent_idx] {
                    SeatAgent::Heuristic(diff) => choose_ai_action(&state, diff, &mut rng),
                    SeatAgent::AlphaZero { net, cfg } => {
                        let sr = run_mcts_with_session(
                            &state,
                            net,
                            &cfg,
                            &mut rng,
                            Some(&mut sessions[actor]),
                        );
                        if sr.visit_policy.len() >= 2 {
                            let h: f32 = sr
                                .visit_policy
                                .iter()
                                .filter(|&&p| p > 1e-6)
                                .map(|&p| -p * p.ln())
                                .sum();
                            entropy_sum += h / (sr.visit_policy.len() as f32).ln().max(1e-6);
                            entropy_cnt += 1;
                            if cfg.simulations > 0 {
                                kl_sum += sr.kl_policy_prior;
                                if sr.prior_top1_overthrown {
                                    overthrow_sum += 1;
                                }
                                q_spread_sum += sr.q_spread;
                                search_cnt += 1;
                            }
                        }
                        if sr.visit_policy.len() >= 2
                            && state.turn >= 6
                            && state.turn <= 42
                            && (state.turn - 6).is_multiple_of(n as u32 + 1)
                            && state.turn != last_brier_turn
                            && midgame_preds.len() < 12
                        {
                            last_brier_turn = state.turn;
                            midgame_preds.push((actor, sr.root_value[0]));
                        }
                        sr.chosen_action
                    }
                };

                // Record Bradley-Terry power pair choices & involuntary fizzle tracking
                if let GamePhase::ChoosePower {
                    played_card_id,
                    ref luck_chain,
                    ..
                } = state.phase
                {
                    if let GameAction::ChoosePower { power } = action {
                        let ps = state.card(played_card_id).powers;
                        let other = if ps[0] == power { ps[1] } else { ps[0] };
                        if luck_chain.is_none() {
                            power_pair_wins[power.index()][other.index()] += 1;
                        }
                        last_choose_other_was_live = apply_action(
                            &state,
                            GameAction::ChoosePower { power: other },
                        ).is_ok_and(|alt| {
                            let la = get_legal_actions(&alt, 2);
                            !(la.len() == 1 && matches!(la[0], GameAction::PowerFizzle))
                        });
                    } else {
                        last_choose_other_was_live = false;
                    }
                } else if let GamePhase::ResolvePower { ref pending, .. } = state.phase {
                    if matches!(action, GameAction::PowerFizzle)
                        && (pending.chain_sources.len() > 1 || !last_choose_other_was_live) {
                            forced_power_fizzles[pending.power.index()] += 1;
                        }
                    last_choose_other_was_live = false;
                } else {
                    last_choose_other_was_live = false;
                }
                let track_spatial = matches!(
                    action,
                    GameAction::PlayCard { .. }
                        | GameAction::PowerLogic { .. }
                        | GameAction::PowerBrawn { .. }
                        | GameAction::PowerDeviance { .. }
                        | GameAction::PowerCreativity { .. }
                        | GameAction::PowerKnowHow { .. }
                );
                let (pre_self_out, pre_opp_out, top_opp_id) = if track_spatial {
                    let s_out = state.players[actor]
                        .explorer
                        .map_or(0.0, |ex| {
                            evaluate_move_outlook(
                                &state,
                                actor as u8,
                                ex,
                                STEPS_PER_MOVE,
                                true,
                                0,
                            )
                        });
                    let mut best_opp = None;
                    let mut best_sc = i16::MIN;
                    for p in &state.players {
                        if p.id as usize != actor && p.explorer.is_some() && p.score > best_sc {
                            best_sc = p.score;
                            best_opp = Some(p.id);
                        }
                    }
                    let o_out = best_opp
                        .and_then(|oid| {
                            state.players[oid as usize].explorer.map(|ex| {
                                evaluate_move_outlook(
                                    &state,
                                    oid,
                                    ex,
                                    STEPS_PER_MOVE,
                                    true,
                                    0,
                                )
                            })
                        })
                        .unwrap_or(0.0);
                    (s_out, o_out, best_opp)
                } else {
                    (0.0, 0.0, None)
                };

                let prev_snap = state.clone();
                apply_action_mut(&mut state, action).expect("arena action legal");
                sessions[actor].advance_after_action(&prev_snap, action, &state);
                for (si, sess) in sessions.iter_mut().enumerate() {
                    if si != actor {
                        sess.clear();
                    }
                }

                if track_spatial {
                    let post_self_out = state.players[actor]
                        .explorer
                        .map_or(0.0, |ex| {
                            evaluate_move_outlook(
                                &state,
                                actor as u8,
                                ex,
                                STEPS_PER_MOVE,
                                true,
                                0,
                            )
                        });
                    let post_opp_out = top_opp_id
                        .and_then(|oid| {
                            state.players[oid as usize].explorer.map(|ex| {
                                evaluate_move_outlook(
                                    &state,
                                    oid,
                                    ex,
                                    STEPS_PER_MOVE,
                                    true,
                                    0,
                                )
                            })
                        })
                        .unwrap_or(0.0);
                    let d_self = post_self_out - pre_self_out;
                    let d_opp = post_opp_out - pre_opp_out;
                    spatial_classified += 1;
                    if d_self > 0.15 && d_opp < -0.15 {
                        dual_purpose += 1;
                    } else if d_self > 0.15 {
                        constructive += 1;
                    } else if d_opp < -0.15 {
                        pure_grief += 1;
                    }
                }

                if state.turn > last_recorded_turn {
                    last_recorded_turn = state.turn;
                    turn_scores_history
                        .push((state.turn, state.players.iter().map(|p| p.score).collect()));
                }

                // Track sole-leader changes (both all-game and late-game >= 35% target!)
                let max_sc = state.players.iter().map(|p| p.score).max().unwrap_or(0);
                if max_sc > 0 {
                    let leaders: Vec<usize> = state
                        .players
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| p.score == max_sc)
                        .map(|(i, _)| i)
                        .collect();
                    if leaders.len() == 1 {
                        let sole = Some(leaders[0]);
                        if last_sole_leader.is_some() && last_sole_leader != sole {
                            lead_changes += 1;
                        }
                        last_sole_leader = sole;
                        if max_sc >= late_threshold {
                            if last_late_leader.is_some() && last_late_leader != sole {
                                late_lead_changes += 1;
                            }
                            last_late_leader = sole;
                        }
                    }
                }
                steps += 1;
            }

            let mut wins = vec![0.0f32; n];
            let mut phys_wins = vec![0.0f32; n];
            let mut is_draw = true;
            if let GamePhase::GameOver { winner_ids, .. } = &state.phase
                && !winner_ids.is_empty() {
                    is_draw = false;
                    let share = 1.0 / (winner_ids.len() as f32);
                    for &wid in winner_ids {
                        let seat = wid as usize;
                        phys_wins[seat] += share;
                        let orig = (seat + rot) % n;
                        wins[orig] += share;
                    }
                }

            // Continuous finishing-rank score per original agent (1.0 = 1st, 0.0 = last; ties split evenly)
            let mut rank_scores = vec![0.0f32; n];
            if n > 1 {
                let mut scores_by_seat: Vec<(usize, i16, bool)> = state
                    .players
                    .iter()
                    .enumerate()
                    .map(|(i, p)| (i, p.score, phys_wins[i] > 0.0))
                    .collect();
                scores_by_seat.sort_by(|a, b| b.2.cmp(&a.2).then(b.1.cmp(&a.1)));
                let mut idx = 0usize;
                while idx < n {
                    let mut end = idx + 1;
                    while end < n
                        && scores_by_seat[end].2 == scores_by_seat[idx].2
                        && scores_by_seat[end].1 == scores_by_seat[idx].1
                    {
                        end += 1;
                    }
                    let avg_pos = ((idx + end - 1) as f32) * 0.5;
                    let r_score = 1.0 - (avg_pos / ((n - 1) as f32));
                    for &(seat, _, _) in &scores_by_seat[idx..end] {
                        let orig = (seat + rot) % n;
                        rank_scores[orig] = r_score;
                    }
                    idx = end;
                }
            }

            // 2nd-half close tension & midpoint leader conversion
            let mut close_tension_2nd = 0.0f32;
            let mut mid_leader_won = 0.0f32;
            let mut has_mid = false;
            if turn_scores_history.len() >= 4 {
                let mid_i = turn_scores_history.len() / 2;
                let half_slice = &turn_scores_history[mid_i..];
                let mp = state.ruleset.match_points.max(1);
                let mut close_cnt = 0u32;
                for (_, scs) in half_slice {
                    let mut s_sorted = scs.clone();
                    s_sorted.sort_by(|a, b| b.cmp(a));
                    if s_sorted.len() >= 2 && (s_sorted[0] - s_sorted[1]) <= mp {
                        close_cnt += 1;
                    }
                }
                close_tension_2nd = (close_cnt as f32) / (half_slice.len() as f32);

                let mid_scs = &turn_scores_history[mid_i].1;
                let mid_max = *mid_scs.iter().max().unwrap_or(&0);
                if mid_max > 0 && !is_draw {
                    let mid_tied = mid_scs.iter().filter(|&&sc| sc == mid_max).count() as f32;
                    has_mid = true;
                    for (seat, &sc) in mid_scs.iter().enumerate() {
                        if sc == mid_max && phys_wins[seat] > 0.0 {
                            mid_leader_won += phys_wins[seat] / mid_tied;
                        }
                    }
                }
            }

            let mut brier_sum = 0.0f32;
            let mut brier_cnt = 0u32;
            for (seat, pred) in midgame_preds {
                let actual = phys_wins[seat];
                let err = pred - actual;
                brier_sum += err * err;
                brier_cnt += 1;
            }

            let mut sorted_final: Vec<i16> = state.players.iter().map(|p| p.score).collect();
            sorted_final.sort_by(|a, b| b.cmp(a));
            let max_s = sorted_final.first().copied().unwrap_or(0);
            let second_s = sorted_final.get(1).copied().unwrap_or(max_s);
            let min_s = sorted_final.last().copied().unwrap_or(0);
            let runner_up_margin =
                ((max_s - second_s) as f32) / (target_points.max(1) as f32);

            let mut norm_scores = vec![0.0f32; n];
            let inv_target = 1.0 / (target_points.max(1) as f32);
            for (seat, p) in state.players.iter().enumerate() {
                let orig = (seat + rot) % n;
                norm_scores[orig] = (p.score as f32) * inv_target;
            }

            SingleGameStats {
                wins,
                phys_wins,
                rank_scores,
                norm_scores,
                turns: state.turn,
                sd: state.telemetry.sudden_death_triggered,
                is_draw,
                spread: (max_s - min_s) as f32,
                runner_up_margin,
                dead_ends: state.telemetry.dead_ends,
                voids: state.telemetry.voids,
                sabotage: state.telemetry.sabotage_powers,
                lead_changes,
                late_lead_changes,
                close_tension_2nd,
                mid_leader_won,
                has_mid,
                avg_ent: if entropy_cnt > 0 { entropy_sum / entropy_cnt as f32 } else { 0.0 },
                avg_kl: if search_cnt > 0 { kl_sum / search_cnt as f32 } else { 0.0 },
                overthrow_rate: if search_cnt > 0 {
                    overthrow_sum as f32 / search_cnt as f32
                } else {
                    0.0
                },
                avg_q_spread: if search_cnt > 0 {
                    q_spread_sum / search_cnt as f32
                } else {
                    0.0
                },
                brier_sum,
                brier_cnt,
                sanc_self: state.telemetry.sanctuary_self_uses,
                sanc_perim: state.telemetry.sanctuary_perimeter_uses,
                void_swaps: state.telemetry.void_goal_swaps,
                void_keeps: state.telemetry.void_goal_keeps,
                voluntary_voids_live: state.telemetry.voluntary_voids_live_goal,
                dead_end_dodges: state.telemetry.dead_end_dodges,
                total_move_turns: state.telemetry.total_move_turns,
                endowment_loss_turns: state.telemetry.endowment_loss_turns,
                unclamped_punished_turns: state.telemetry.unclamped_punished_turns,
                scoring_turns: state.telemetry.scoring_turns,
                total_player_turns: state.telemetry.total_player_turns,
                command_damage_pts: state.telemetry.command_damage_pts,
                self_move_gain_pts: state.telemetry.self_move_gain_pts,
                constructive,
                dual_purpose,
                pure_grief,
                spatial_classified,
                power_usage: state.telemetry.power_usage,
                power_fizzles: state.telemetry.power_fizzles,
                forced_power_fizzles,
                power_offered: state.telemetry.power_offered,
                power_chosen: state.telemetry.power_chosen,
                hand_turns_held: state.telemetry.hand_turns_held,
                hand_cards_played: state.telemetry.hand_cards_played,
                power_pair_wins,
            }
        })
        .collect();

    let mut acc = ArenaMatchAccumulator::new(n);
    for r in &results {
        acc.push(r);
    }
    acc.finalize()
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
        .filter(|p| !matches!(p, Power::Gusto | Power::Command | Power::Deviance | Power::Brawn))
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoundEvalReport {
    pub canon_2p_vs_easy: f32,
    pub canon_2p_vs_med: f32,
    pub canon_2p_vs_hard: f32,
    pub canon_4p_vs_med: f32,
    pub canon_4p_vs_hard: f32,
    #[serde(default)]
    pub canon_5p_vs_hard: f32,
    pub vs_prev_best_2p: Option<f32>,
    pub ood_sub_a_2p_vs_hard: f32,
    pub ood_sub_b_2p_vs_hard: f32,
    pub ood_playmat_3p_vs_hard: f32,
    pub ood_sd_4p_vs_med: f32,
    pub ood_skyscraper_3p_vs_med: f32,
    #[serde(default)]
    pub ood_choice_adj_2p_vs_hard: f32,
    #[serde(default)]
    pub ood_avatar_3p_vs_hard: f32,
    /// Anchored Elo (`Stage-1 Medium = 1500`, `Hard ≈ 1680`) on Canonical Flat-7 suite.
    pub canon_elo: f32,
    /// Anchored Elo across the held-out OOD Robustness suite (power subsets + rule variants).
    pub ood_elo: f32,
    /// Weighted combined Elo (55% Canonical + 45% OOD) used for best-checkpoint gating & plateau detection.
    pub combined_elo: f32,
}

const ANCHOR_EASY_ELO: f32 = 1220.0;
const ANCHOR_MED_ELO: f32 = 1500.0;
const ANCHOR_HARD_ELO: f32 = 1680.0;

struct EvalSuiteJob {
    match_id: usize,
    label: &'static str,
    agents: Vec<AsyncSeatAgent>,
    target: i16,
    ruleset: RulesetConfig,
    game_idx: usize,
}

type EvalMatchDef = (usize, &'static str, Vec<AsyncSeatAgent>, i16, RulesetConfig, usize);

pub fn evaluate_round_suite(
    net: &FastNet,
    prev_best: Option<&FastNet>,
    sims: usize,
    games_per_match: usize,
) -> RoundEvalReport {
    let az_cfg = MctsConfig {
        simulations: sims,
        determinizations: 1,
        c_puct: 1.45,
        fpu_reduction: 0.24,
        dirichlet_alpha: 0.35,
        dirichlet_eps: 0.0,
        temperature: 0.0,
        use_gumbel: true,
        gumbel_top_k: 16,
        gumbel_noise: false,
        prune_policy_target: false,
        record_features: false,
        fast_argmax_clinch: true,
    };
    let az = AsyncSeatAgent::AlphaZeroModel(az_cfg, 0);
    let pb_agent = AsyncSeatAgent::AlphaZeroModel(az_cfg, 1);
    let easy = AsyncSeatAgent::Heuristic(AiDifficulty::Easy);
    let med = AsyncSeatAgent::Heuristic(AiDifficulty::Medium);
    let hard = AsyncSeatAgent::Heuristic(AiDifficulty::Hard);

    let canon = RulesetConfig::canonical();
    // Stratified v11 Broad Anchor Suite covering ALL 5 player counts (2P..6P), Open + PM9 + PM18,
    // and every previously starved active axis (pos3/5, self-or-perim, mismatch-only, move-first, no-reshuffle-sd)!
    let mut v11_open_ch = RulesetConfig::canonical();
    v11_open_ch.match_points = 3;
    v11_open_ch.mismatch_points = 0;
    v11_open_ch.dead_end_penalty = -1;
    v11_open_ch.void_points = -1;
    v11_open_ch.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    v11_open_ch.optional_power = true;
    v11_open_ch.void_behavior = VoidBehavior::OptionalSwap;
    v11_open_ch.goal_swap_mode = GoalSwapMode::Draw2Pick1;
    v11_open_ch.fresh_hex_mode = FreshHexMode::OncePerTurn;
    v11_open_ch.hazard_move_mode = HazardMoveMode::Ricochet;
    v11_open_ch.luck_mode = LuckMode::TopDeckPower;
    v11_open_ch.command_mode = CommandMode::HijackScore;
    v11_open_ch.command_steps = 3;

    let mut v11_pos_sanc = RulesetConfig::canonical();
    v11_pos_sanc.match_points = 3;
    v11_pos_sanc.mismatch_points = -1;
    v11_pos_sanc.dead_end_penalty = -1;
    v11_pos_sanc.void_points = 0;
    v11_pos_sanc.turn_order_mode = TurnOrderMode::PlayThenMove;
    v11_pos_sanc.optional_power = true;
    v11_pos_sanc.void_behavior = VoidBehavior::ReplaceGoal;
    v11_pos_sanc.hazard_move_mode = HazardMoveMode::StopOnHazard;
    v11_pos_sanc.luck_mode = LuckMode::Draw2Keep3;
    v11_pos_sanc.know_how_mode = KnowHowMode::Sanctuary;
    v11_pos_sanc.sanctuary_mode = SanctuaryMode::SelfOrPerimeter;
    v11_pos_sanc.command_mode = CommandMode::PositionalOnly;
    v11_pos_sanc.command_steps = 3;

    let mut v11_pm9_3p = RulesetConfig::canonical();
    v11_pm9_3p.match_points = 3;
    v11_pm9_3p.mismatch_points = 0;
    v11_pm9_3p.dead_end_penalty = -1;
    v11_pm9_3p.void_points = -1;
    v11_pm9_3p.infinite_playmat = true;
    v11_pm9_3p.board_radius_limit = Some(labyrinth_rules::hex::INFINITE_PLAYMAT_RADIUS);
    v11_pm9_3p.playmat_rim_mode = PlaymatRimMode::Half9Loops;
    v11_pm9_3p.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    v11_pm9_3p.optional_power = true;
    v11_pm9_3p.void_behavior = VoidBehavior::OptionalSwap;
    v11_pm9_3p.goal_swap_mode = GoalSwapMode::Crossroads3;
    v11_pm9_3p.fresh_hex_mode = FreshHexMode::ExcludeTurnStart;
    v11_pm9_3p.hazard_move_mode = HazardMoveMode::RicochetWallsStopVoid;
    v11_pm9_3p.deviance_mode = DevianceMode::Sanctuary;
    v11_pm9_3p.know_how_mode = KnowHowMode::RemoveOnly;
    v11_pm9_3p.sanctuary_mode = SanctuaryMode::PerimeterAndInhabitants;
    v11_pm9_3p.command_mode = CommandMode::PositionalOnly;
    v11_pm9_3p.command_steps = 5;
    v11_pm9_3p.luck_mode = LuckMode::Draw3Keep3;

    let mut v11_mm_mf_4p = RulesetConfig::canonical();
    v11_mm_mf_4p.match_points = 3;
    v11_mm_mf_4p.mismatch_points = -1;
    v11_mm_mf_4p.dead_end_penalty = 0;
    v11_mm_mf_4p.void_points = 0;
    v11_mm_mf_4p.turn_order_mode = TurnOrderMode::MoveThenPlay;
    v11_mm_mf_4p.void_behavior = VoidBehavior::ReplaceGoal;
    v11_mm_mf_4p.hazard_move_mode = HazardMoveMode::StopOnHazard;
    v11_mm_mf_4p.luck_mode = LuckMode::DiscardAndDraw;
    v11_mm_mf_4p.know_how_mode = KnowHowMode::RemoveAndDraw;
    v11_mm_mf_4p.command_mode = CommandMode::Canonical;
    v11_mm_mf_4p.command_steps = 3;
    v11_mm_mf_4p.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;

    let mut v11_pm18_3p = RulesetConfig::canonical();
    v11_pm18_3p.match_points = 3;
    v11_pm18_3p.mismatch_points = -1;
    v11_pm18_3p.dead_end_penalty = -1;
    v11_pm18_3p.void_points = -1;
    v11_pm18_3p.infinite_playmat = true;
    v11_pm18_3p.board_radius_limit = Some(labyrinth_rules::hex::INFINITE_PLAYMAT_RADIUS);
    v11_pm18_3p.playmat_rim_mode = PlaymatRimMode::Full18Loops;
    v11_pm18_3p.turn_order_mode = TurnOrderMode::PlayThenMove;
    v11_pm18_3p.void_behavior = VoidBehavior::OptionalSwap;
    v11_pm18_3p.hazard_move_mode = HazardMoveMode::Ricochet;
    v11_pm18_3p.know_how_mode = KnowHowMode::Sanctuary;
    v11_pm18_3p.sanctuary_mode = SanctuaryMode::PerimeterOnly;
    v11_pm18_3p.command_mode = CommandMode::Canonical;
    v11_pm18_3p.command_steps = 5;
    v11_pm18_3p.luck_mode = LuckMode::Draw2Keep3;

    let mut v11_all3_5p = RulesetConfig::canonical();
    v11_all3_5p.match_points = 3;
    v11_all3_5p.mismatch_points = -1;
    v11_all3_5p.dead_end_penalty = -1;
    v11_all3_5p.void_points = -1;
    v11_all3_5p.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    v11_all3_5p.optional_power = true;
    v11_all3_5p.void_behavior = VoidBehavior::OptionalSwap;
    v11_all3_5p.goal_swap_mode = GoalSwapMode::Draw2Pick1;
    v11_all3_5p.hazard_move_mode = HazardMoveMode::Ricochet;
    v11_all3_5p.know_how_mode = KnowHowMode::Sanctuary;
    v11_all3_5p.sanctuary_mode = SanctuaryMode::SelfAndPerimeter;
    v11_all3_5p.command_mode = CommandMode::PositionalOnly;
    v11_all3_5p.command_steps = 3;
    v11_all3_5p.luck_mode = LuckMode::Draw2Keep3;

    let mut v11_dev_6p = RulesetConfig::canonical();
    v11_dev_6p.match_points = 3;
    v11_dev_6p.mismatch_points = 0;
    v11_dev_6p.dead_end_penalty = -1;
    v11_dev_6p.void_points = -1;
    v11_dev_6p.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    v11_dev_6p.optional_power = true;
    v11_dev_6p.void_behavior = VoidBehavior::OptionalSwap;
    v11_dev_6p.goal_swap_mode = GoalSwapMode::Draw2Pick1;
    v11_dev_6p.deviance_mode = DevianceMode::Sanctuary;
    v11_dev_6p.know_how_mode = KnowHowMode::RemoveAndDraw;
    v11_dev_6p.sanctuary_mode = SanctuaryMode::SelfOnly;
    v11_dev_6p.command_mode = CommandMode::HijackScore;
    v11_dev_6p.command_steps = 3;
    v11_dev_6p.luck_mode = LuckMode::Draw3Keep3;
    v11_dev_6p.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;

    // Run ALL 13–14 round-eval matches concurrently in ONE Multi-Model Native Metal FP16 pass!
    let games_2p = games_per_match.max(2).div_ceil(2) * 2;
    let games_4p = games_per_match.div_ceil(4) * 4;
    let games_5p = games_per_match.max(15).div_ceil(5) * 5;
    let ood_games = (games_per_match * 3 / 4).max(12).div_ceil(12) * 12;
    let ood_games_5p = (games_per_match * 3 / 4).max(15).div_ceil(5) * 5;

    let match_defs: Vec<EvalMatchDef> = vec![
        (0, "eval-2e", vec![az, easy], 7, canon.clone(), games_2p),
        (1, "eval-2m", vec![az, med], 7, canon.clone(), games_2p),
        (2, "eval-2h", vec![az, hard], 7, canon.clone(), games_2p),
        (3, "eval-4m", vec![az, med, med, med], 7, canon.clone(), games_4p),
        (4, "eval-4h", vec![az, hard, hard, hard], 7, canon.clone(), games_4p),
        (5, "eval-5h", vec![az, hard, hard, hard, hard], 7, canon, games_5p),
        (6, "v11-open-ch-2p", vec![az, hard], 30, v11_open_ch.clone(), ood_games),
        (7, "v11-pos-sanc-2p", vec![az, hard], 28, v11_pos_sanc, ood_games),
        (8, "v11-pm9-3p", vec![az, hard, hard], 22, v11_pm9_3p, ood_games),
        (9, "v11-mm-mf-4p", vec![az, hard, hard, hard], 18, v11_mm_mf_4p, ood_games),
        (10, "v11-pm18-3p", vec![az, hard, hard], 22, v11_pm18_3p, ood_games),
        (11, "v11-all3-5p", vec![az, hard, hard, hard, hard], 18, v11_all3_5p, ood_games_5p),
        (12, "v11-dev-6p", vec![az, hard, hard, hard, hard, hard], 17, v11_dev_6p, ood_games),
    ];

    let mut jobs: Vec<EvalSuiteJob> = Vec::with_capacity(320);
    for (mid, label, agents, target, ruleset, cnt) in match_defs {
        for g in 0..cnt {
            jobs.push(EvalSuiteJob {
                match_id: mid,
                label,
                agents: agents.clone(),
                target,
                ruleset: ruleset.clone(),
                game_idx: g,
            });
        }
    }
    if prev_best.is_some() {
        for g in 0..games_2p {
            jobs.push(EvalSuiteJob {
                match_id: 13,
                label: "eval-prev",
                agents: vec![az, pb_agent],
                target: 30,
                ruleset: v11_open_ch.clone(),
                game_idx: g,
            });
        }
    }

    let mut model_refs = vec![net];
    if let Some(pb) = prev_best {
        model_refs.push(pb);
    }
    let gpu = crate::gpu_eval::GpuEvalServer::spawn_multi(&model_refs);
    let workers = 11usize.min(jobs.len().max(1));
    let fibers_per_bank = jobs.len().div_ceil(workers * 2).clamp(8, 64);

    let results: Vec<(usize, f32)> = gpu.run_jobs_batched(
        &jobs,
        workers,
        fibers_per_bank,
        |job, eval| {
            let match_id = job.match_id;
            let label = job.label;
            let agents = job.agents.clone();
            let target = job.target;
            let ruleset = job.ruleset.clone();
            let g = job.game_idx;
            async move {
                let win0 = play_eval_suite_game_gpu(label, &agents, &eval, target, &ruleset, g).await;
                (match_id, win0)
            }
        },
    );
    drop(gpu);

    let mut win_sums = [0.0f32; 14];
    let mut cnts = [0usize; 14];
    for (mid, w0) in results {
        win_sums[mid] += w0;
        cnts[mid] += 1;
    }
    let wr = |mid: usize| -> f32 { win_sums[mid] / (cnts[mid].max(1) as f32) };

    let vs_prev_best_2p = if prev_best.is_some() {
        Some(wr(13))
    } else {
        None
    };

    // Anchored Elo calculation
    let elo_2e = ANCHOR_EASY_ELO + win_rate_to_elo_delta(wr(0));
    let elo_2m = ANCHOR_MED_ELO + win_rate_to_elo_delta(wr(1));
    let elo_2h = ANCHOR_HARD_ELO + win_rate_to_elo_delta(wr(2));
    let elo_4m = ANCHOR_MED_ELO + multiplayer_win_rate_to_elo_delta(wr(3), 4);
    let elo_4h = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(wr(4), 4);
    let elo_5h = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(wr(5), 5);
    let canon_elo = 0.08 * elo_2e
        + 0.20 * elo_2m
        + 0.27 * elo_2h
        + 0.13 * elo_4m
        + 0.17 * elo_4h
        + 0.15 * elo_5h;

    let elo_suba = ANCHOR_HARD_ELO + win_rate_to_elo_delta(wr(6));
    let elo_subb = ANCHOR_HARD_ELO + win_rate_to_elo_delta(wr(7));
    let elo_pm = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(wr(8), 3);
    let elo_sd = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(wr(9), 4);
    let elo_sky = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(wr(10), 3);
    let elo_ca = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(wr(11), 5);
    let elo_av = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(wr(12), 6);
    let ood_elo = 0.15 * elo_suba
        + 0.15 * elo_subb
        + 0.14 * elo_pm
        + 0.14 * elo_sd
        + 0.14 * elo_sky
        + 0.14 * elo_ca
        + 0.14 * elo_av;

    let combined_elo = 0.15 * canon_elo + 0.85 * ood_elo;

    RoundEvalReport {
        canon_2p_vs_easy: wr(0),
        canon_2p_vs_med: wr(1),
        canon_2p_vs_hard: wr(2),
        canon_4p_vs_med: wr(3),
        canon_4p_vs_hard: wr(4),
        canon_5p_vs_hard: wr(5),
        vs_prev_best_2p,
        ood_sub_a_2p_vs_hard: wr(6),
        ood_sub_b_2p_vs_hard: wr(7),
        ood_playmat_3p_vs_hard: wr(8),
        ood_sd_4p_vs_med: wr(9),
        ood_skyscraper_3p_vs_med: wr(10),
        ood_choice_adj_2p_vs_hard: wr(11),
        ood_avatar_3p_vs_hard: wr(12),
        canon_elo,
        ood_elo,
        combined_elo,
    }
}

async fn play_eval_suite_game_gpu(
    label: &str,
    agents: &[AsyncSeatAgent],
    eval: &crate::gpu_eval::LocalBankEval,
    target_points: i16,
    ruleset: &RulesetConfig,
    g: usize,
) -> f32 {
    let n = agents.len();
    let seed = format!("arena-{label}-{n}p-T{target_points}-{g}");
    let mut state = create_game(&seed, n, target_points, ruleset.clone(), None)
        .expect("valid arena eval game config");
    let mut rng = hash_seed(&format!("play:{seed}:g{g}"));
    let rot = g % n;
    let mut sessions: Vec<MctsSession> = (0..n).map(|_| MctsSession::new()).collect();
    let mut steps = 0usize;

    while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 3500 {
        let actor = get_acting_player_index(&state).expect("acting player") as usize;
        let orig_agent_idx = (actor + rot) % n;
        let action = match agents[orig_agent_idx] {
            AsyncSeatAgent::Heuristic(diff) => choose_ai_action(&state, diff, &mut rng),
            AsyncSeatAgent::AlphaZero(cfg) => {
                run_mcts_with_session_async(
                    &state,
                    eval,
                    &cfg,
                    &mut rng,
                    Some(&mut sessions[actor]),
                )
                .await
                .chosen_action
            }
            AsyncSeatAgent::AlphaZeroModel(cfg, model_id) => {
                let m_eval = eval.with_model(model_id);
                run_mcts_with_session_async(
                    &state,
                    &m_eval,
                    &cfg,
                    &mut rng,
                    Some(&mut sessions[actor]),
                )
                .await
                .chosen_action
            }
        };
        let prev_meta = labyrinth_ai::mcts::SessionPrevMeta::capture(&state);
        apply_action_mut(&mut state, action).expect("eval arena action legal");
        sessions[actor].advance_after_action_meta(prev_meta, action, &state);
        for (si, sess) in sessions.iter_mut().enumerate() {
            if si != actor {
                sess.clear();
            }
        }
        steps += 1;
    }

    let outcome = labyrinth_ai::mcts::terminal_outcome(&state).unwrap_or_else(|| {
        let best = state.players.iter().map(|p| p.score).max().unwrap_or(0);
        let leaders: Vec<usize> = state
            .players
            .iter()
            .enumerate()
            .filter(|(_, p)| p.score == best)
            .map(|(i, _)| i)
            .collect();
        let mut vals = [0.0f32; labyrinth_ai::encoder::MAX_PLAYERS];
        let share = 1.0 / (leaders.len().max(1) as f32);
        for i in leaders {
            vals[i] = share;
        }
        vals
    });
    // Seat for original agent 0 under `orig_agent_idx = (seat + rot) % n` is `(n - rot) % n`
    let seat0 = (n - rot) % n;
    outcome[seat0]
}

pub fn run_tier_calibration(net: &FastNet, games: usize) {
    let canon = RulesetConfig::canonical();
    let easy = SeatAgent::Heuristic(AiDifficulty::Easy);
    let med = SeatAgent::Heuristic(AiDifficulty::Medium);
    let hard = SeatAgent::Heuristic(AiDifficulty::Hard);

    println!("\n=== AlphaZero Difficulty Tier Calibration ({games}g/match, Canonical Flat-7) ===");
    println!(
        "{:<12} | {:>5} | {:>4} | {:>8} | {:>8} | {:>8} | {:>7}",
        "Tier", "Sims", "Temp", "vs Easy", "vs Med", "vs Hard", "Est Elo"
    );
    println!("{}", "-".repeat(72));

    for tier in AlphaZeroTier::ALL {
        let cfg = tier.mcts_config();
        let agent = SeatAgent::az_tier(net, tier);
        let re = run_arena_match(&format!("cal-e-{}", tier.label()), &[agent, easy], 7, &canon, None, games);
        let rm = run_arena_match(&format!("cal-m-{}", tier.label()), &[agent, med], 7, &canon, None, games);
        let rh = run_arena_match(&format!("cal-h-{}", tier.label()), &[agent, hard], 7, &canon, None, games);
        let est_elo = 0.25 * (ANCHOR_EASY_ELO + win_rate_to_elo_delta(re.win_rates[0]))
            + 0.40 * (ANCHOR_MED_ELO + win_rate_to_elo_delta(rm.win_rates[0]))
            + 0.35 * (ANCHOR_HARD_ELO + win_rate_to_elo_delta(rh.win_rates[0]));
        println!(
            "{:<12} | {:>2}x{:<2} | {:>4.2} | {:>7.1}% | {:>7.1}% | {:>7.1}% | {:>7.0}",
            tier.label(),
            cfg.simulations,
            cfg.determinizations,
            cfg.temperature,
            re.win_rates[0] * 100.0,
            rm.win_rates[0] * 100.0,
            rh.win_rates[0] * 100.0,
            est_elo,
        );
    }
}

pub fn run_balance_sweep(net: &FastNet, sims: usize, games_per_cell: usize) {
    let modes: Vec<(&str, RulesetConfig)> = vec![
        ("canonical", RulesetConfig::canonical()),
        ("infinite-playmat", RulesetConfig::infinite_playmat()),
        ("sudden-death-only", {
            let mut r = RulesetConfig::canonical();
            r.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;
            r
        }),
    ];

    println!(
        "\n=== Stage 3 AlphaZero Balance Telemetry ({sims} MCTS sims, {games_per_cell} games/cell) ==="
    );

    for (mode_name, ruleset) in &modes {
        println!("\n-- Mode: {mode_name} --");
        for target in [7i16, 8, 9, 11] {
            if *mode_name == "sudden-death-only" && target > 8 {
                continue;
            }
            if *mode_name == "infinite-playmat" && target > 8 {
                continue;
            }
            println!("  [Target = {target}]");
            for p in 2..=6 {
                let agents = vec![SeatAgent::az_eval(net, sims, 1); p];
                let res = run_arena_match(
                    &format!("sw-{mode_name}"),
                    &agents,
                    target,
                    ruleset,
                    None,
                    games_per_cell,
                );
                let tp = res.avg_turns / (p as f32);
                println!(
                    "    {p}P | total {:>5.1}t ({:>4.1}/p) | SD {:>3.0}% | spread {:>4.1} | deadEnd {:>4.1} | void {:>3.1} | sabPwr {:>4.1}",
                    res.avg_turns,
                    tp,
                    res.sd_rate * 100.0,
                    res.avg_spread,
                    res.avg_dead_ends,
                    res.avg_voids,
                    res.avg_sabotage,
                );
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchScalePoint {
    pub label: String,
    pub total_sims: usize,
    pub vs_easy: f32,
    pub vs_med: f32,
    pub vs_hard: f32,
    pub elo: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HorizonPoint {
    pub target_points: i16,
    pub matchup: String,
    pub win_rate: f32,
    pub avg_turns: f32,
    pub elo_delta: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerCountPoint {
    pub player_count: usize,
    pub matchup: String,
    pub strong_win_rate: f32,
    pub fair_share: f32,
    pub lift_ratio: f32,
    pub implied_elo_delta: f32,
    pub avg_turns: f32,
    pub avg_sabotage: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MixedTableResult {
    pub label: String,
    pub seats: Vec<String>,
    pub win_rates: Vec<f32>,
    pub avg_turns: f32,
    pub avg_sabotage: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairwiseMatrix {
    pub labels: Vec<String>,
    /// Row i vs Col j: win rate of Row i in 2P Canonical Flat-7.
    pub win_rates: Vec<Vec<f32>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapabilityStudyReport {
    pub games_per_match: usize,
    pub search_scaling: Vec<SearchScalePoint>,
    pub horizon_scaling: Vec<HorizonPoint>,
    pub player_count_compression: Vec<PlayerCountPoint>,
    pub mixed_tables: Vec<MixedTableResult>,
    pub pairwise_2p: PairwiseMatrix,
}

/// Runs a comprehensive empirical study disentangling game-intrinsic skill normalization
/// (horizon luck, multiplayer bash-the-leader, player count) from search/network ceilings.
pub fn run_capability_study(net: &FastNet, games: usize, out_path: &std::path::Path) {
    let canon = RulesetConfig::canonical();
    let easy = SeatAgent::Heuristic(AiDifficulty::Easy);
    let med = SeatAgent::Heuristic(AiDifficulty::Medium);
    let hard = SeatAgent::Heuristic(AiDifficulty::Hard);
    let az_nov = SeatAgent::az_tier(net, AlphaZeroTier::Novice);
    let az_cas = SeatAgent::az_tier(net, AlphaZeroTier::Casual);
    let az_clb = SeatAgent::az_tier(net, AlphaZeroTier::Club);
    let az_exp = SeatAgent::az_tier(net, AlphaZeroTier::Expert);

    println!("=== Running Capability & Skill-Normalization Study ({games}g/match) ===");

    // 1. Search-budget scaling (0 -> 768 total sims)
    println!("[1/5] Search-budget scaling (0..768 sims)...");
    let mk_cfg = |simulations: usize, determinizations: usize, temperature: f32| MctsConfig {
        simulations,
        determinizations,
        c_puct: 1.4,
        fpu_reduction: 0.24,
        dirichlet_alpha: 0.35,
        dirichlet_eps: 0.0,
        temperature,
        use_gumbel: false,
        gumbel_top_k: 16,
        gumbel_noise: false,
        prune_policy_target: false,
        record_features: false,
        fast_argmax_clinch: false,
    };
    let budgets: Vec<(&str, MctsConfig)> = vec![
        ("0 (Policy T=1.0)", mk_cfg(0, 1, 1.0)),
        ("0 (Policy Greedy)", mk_cfg(0, 1, 0.0)),
        ("12x1 (12)", mk_cfg(12, 1, 0.0)),
        ("48x1 (48)", mk_cfg(48, 1, 0.0)),
        ("96x2 (192)", mk_cfg(96, 2, 0.0)),
        ("240x2 (480)", mk_cfg(240, 2, 0.0)),
        ("384x2 (768)", mk_cfg(384, 2, 0.0)),
    ];
    let mut search_scaling = Vec::new();
    for (lbl, cfg) in budgets {
        let a = SeatAgent::AlphaZero { net, cfg };
        let re = run_arena_match(&format!("sc-e-{lbl}"), &[a, easy], 7, &canon, None, games);
        let rm = run_arena_match(&format!("sc-m-{lbl}"), &[a, med], 7, &canon, None, games);
        let rh = run_arena_match(&format!("sc-h-{lbl}"), &[a, hard], 7, &canon, None, games);
        let elo = 0.25 * (ANCHOR_EASY_ELO + win_rate_to_elo_delta(re.win_rates[0]))
            + 0.40 * (ANCHOR_MED_ELO + win_rate_to_elo_delta(rm.win_rates[0]))
            + 0.35 * (ANCHOR_HARD_ELO + win_rate_to_elo_delta(rh.win_rates[0]));
        println!("  {:<18} | E:{:>5.1}% M:{:>5.1}% H:{:>5.1}% | Elo {:>4.0}", lbl, re.win_rates[0]*100.0, rm.win_rates[0]*100.0, rh.win_rates[0]*100.0, elo);
        search_scaling.push(SearchScalePoint {
            label: lbl.to_string(),
            total_sims: cfg.simulations * cfg.determinizations,
            vs_easy: re.win_rates[0],
            vs_med: rm.win_rates[0],
            vs_hard: rh.win_rates[0],
            elo,
        });
    }

    // 2. Horizon / Game-length scaling (Target 7 vs 11 vs 15, 2P)
    println!("[2/5] Horizon scaling (Target = 7, 11, 15)...");
    let mut horizon_scaling = Vec::new();
    let horizon_pairs: Vec<(&str, SeatAgent<'_>, SeatAgent<'_>)> = vec![
        ("AZ-Expert vs Easy", az_exp, easy),
        ("AZ-Expert vs Medium", az_exp, med),
        ("AZ-Expert vs Hard", az_exp, hard),
        ("Hard vs Easy", hard, easy),
        ("Hard vs Medium", hard, med),
        ("Medium vs Easy", med, easy),
    ];
    for target in [7i16, 11, 15] {
        for (name, a, b) in &horizon_pairs {
            let res = run_arena_match(&format!("hor-{name}-T{target}"), &[*a, *b], target, &canon, None, games);
            horizon_scaling.push(HorizonPoint {
                target_points: target,
                matchup: (*name).to_string(),
                win_rate: res.win_rates[0],
                avg_turns: res.avg_turns,
                elo_delta: win_rate_to_elo_delta(res.win_rates[0]),
            });
        }
    }

    // 3. Player-count skill compression (2P..6P, Flat-7): 1 Strong vs (N-1) Weak
    println!("[3/5] Player-count skill compression (2P..6P)...");
    let mut player_count_compression = Vec::new();
    let pc_matchups: Vec<(&str, SeatAgent<'_>, SeatAgent<'_>)> = vec![
        ("1x AZ-Expert vs Easy", az_exp, easy),
        ("1x AZ-Expert vs Medium", az_exp, med),
        ("1x AZ-Expert vs Hard", az_exp, hard),
        ("1x Hard vs Easy", hard, easy),
        ("1x Hard vs Medium", hard, med),
        ("1x Medium vs Easy", med, easy),
    ];
    for p in 2..=6 {
        for (name, strong, weak) in &pc_matchups {
            let mut agents = Vec::with_capacity(p);
            agents.push(*strong);
            for _ in 1..p {
                agents.push(*weak);
            }
            let res = run_arena_match(&format!("pc-{name}-{p}p"), &agents, 7, &canon, None, games);
            let fair = 1.0 / (p as f32);
            let wr = res.win_rates[0];
            player_count_compression.push(PlayerCountPoint {
                player_count: p,
                matchup: (*name).to_string(),
                strong_win_rate: wr,
                fair_share: fair,
                lift_ratio: wr / fair,
                implied_elo_delta: multiplayer_win_rate_to_elo_delta(wr, p),
                avg_turns: res.avg_turns,
                avg_sabotage: res.avg_sabotage,
            });
        }
    }

    // 4. Mixed-capability tables (seat-rotated)
    println!("[4/5] Mixed-capability tables...");
    let mixed_specs: Vec<(&str, Vec<(&str, SeatAgent<'_>)>)> = vec![
        ("4P Full Spectrum", vec![("Easy", easy), ("Medium", med), ("Hard", hard), ("AZ-Expert", az_exp)]),
        ("4P AlphaZero Ladder", vec![("AZ-Novice", az_nov), ("AZ-Casual", az_cas), ("AZ-Club", az_clb), ("AZ-Expert", az_exp)]),
        ("5P All Capabilities", vec![("Easy", easy), ("AZ-Casual", az_cas), ("Medium", med), ("Hard", hard), ("AZ-Expert", az_exp)]),
        ("4P 2x Strong vs 2x Med", vec![("AZ-Expert", az_exp), ("Hard", hard), ("Medium A", med), ("Medium B", med)]),
        ("6P Mixed Table", vec![("Easy", easy), ("AZ-Novice", az_nov), ("Medium", med), ("AZ-Club", az_clb), ("Hard", hard), ("AZ-Expert", az_exp)]),
    ];
    let mut mixed_tables = Vec::new();
    let mix_games = (games * 3 / 2).max(36);
    for (label, seats) in mixed_specs {
        let names: Vec<String> = seats.iter().map(|(s, _)| (*s).to_string()).collect();
        let agents: Vec<SeatAgent<'_>> = seats.iter().map(|(_, a)| *a).collect();
        let res = run_arena_match(&format!("mix-{label}"), &agents, 7, &canon, None, mix_games);
        println!("  {:<24} | {:?}", label, names.iter().zip(res.win_rates.iter()).map(|(n, w)| format!("{n}:{:.0}%", w*100.0)).collect::<Vec<_>>());
        mixed_tables.push(MixedTableResult {
            label: label.to_string(),
            seats: names,
            win_rates: res.win_rates,
            avg_turns: res.avg_turns,
            avg_sabotage: res.avg_sabotage,
        });
    }

    // 5. Full 2P pairwise matrix (7x7)
    println!("[5/5] 2P pairwise round-robin matrix (7x7)...");
    let roster: Vec<(&str, SeatAgent<'_>)> = vec![
        ("Easy", easy),
        ("AZ-Novice", az_nov),
        ("AZ-Casual", az_cas),
        ("Medium", med),
        ("AZ-Club", az_clb),
        ("Hard", hard),
        ("AZ-Expert", az_exp),
    ];
    let k = roster.len();
    let mut mat = vec![vec![0.5f32; k]; k];
    for i in 0..k {
        for j in (i + 1)..k {
            let res = run_arena_match(
                &format!("rr-{}-vs-{}", roster[i].0, roster[j].0),
                &[roster[i].1, roster[j].1],
                7,
                &canon,
                None,
                games,
            );
            mat[i][j] = res.win_rates[0];
            mat[j][i] = res.win_rates[1];
        }
    }

    let report = CapabilityStudyReport {
        games_per_match: games,
        search_scaling,
        horizon_scaling,
        player_count_compression,
        mixed_tables,
        pairwise_2p: PairwiseMatrix {
            labels: roster.into_iter().map(|(s, _)| s.to_string()).collect(),
            win_rates: mat,
        },
    };

    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).expect("create study out parent");
    }
    std::fs::write(
        out_path,
        serde_json::to_string_pretty(&report).expect("serialize capability study"),
    )
        .expect("write capability study json");
    println!("Saved capability study JSON -> {}", out_path.display());
}

/// Micro-profiles every component of MCTS (`get_candidate_actions`, `encode_state`,
/// `encode_actions`, `FastNet::evaluate_with_logits`, and full `run_mcts` at 64/256 sims)
/// on realistic mid-game 2P & 4P states so we can optimize throughput empirically before training!
pub fn run_perf_bench(net: &FastNet) {
    println!("=== Labyrinth-AZ v4 Micro-Profiler & Throughput Benchmark ===");
    for n in [2usize, 4, 6] {
        let mut state = create_game(&format!("bench-{n}p"), n, 7, RulesetConfig::canonical(), None)
            .expect("valid bench game config");
        let mut rng = 0xCAFE_BABEu32;
        // Advance ~35 actions into a rich mid-game PlayCard state
        for _ in 0..80 {
            if matches!(state.phase, GamePhase::GameOver { .. }) {
                break;
            }
            if matches!(state.phase, GamePhase::PlayCard { .. }) && state.board.len() >= 10 {
                break;
            }
            let act = choose_ai_action(&state, AiDifficulty::Medium, &mut rng);
            apply_action_mut(&mut state, act).expect("apply bench action");
        }

        let iters = 100usize;
        let t0 = Instant::now();
        let mut cand = Vec::new();
        for _ in 0..iters {
            cand = get_candidate_actions(&state, &mut rng);
        }
        let cand_us = t0.elapsed().as_micros() as f64 / iters as f64;

        let t1 = Instant::now();
        let mut sf = [0.0f32; labyrinth_ai::encoder::STATE_DIM];
        for _ in 0..iters {
            sf = encode_state(&state);
        }
        let state_us = t1.elapsed().as_micros() as f64 / iters as f64;

        let t2 = Instant::now();
        let mut af = Vec::new();
        for _ in 0..iters {
            af = encode_actions(&state, &cand);
        }
        let act_us = t2.elapsed().as_micros() as f64 / iters as f64;

        let t2f = Instant::now();
        for _ in 0..iters {
            let _ = labyrinth_ai::encoder::encode_state_and_actions(&state, &cand);
        }
        let fused_us = t2f.elapsed().as_micros() as f64 / iters as f64;

        let t3 = Instant::now();
        for _ in 0..iters {
            let _ = net.evaluate_with_logits(&sf, &af, n);
        }
        let net_us = t3.elapsed().as_micros() as f64 / iters as f64;

        let batch_sf = [sf; 8];
        let batch_af = [af.as_slice(); 8];
        let t3b = Instant::now();
        for _ in 0..(iters / 4).max(1) {
            let _ = net.evaluate_batch(&batch_sf, &batch_af, n);
        }
        let batch8_us_per_leaf =
            t3b.elapsed().as_micros() as f64 / (((iters / 4).max(1) * 8) as f64);

        let t4 = Instant::now();
        let cfg = MctsConfig {
            simulations: 64,
            determinizations: 1,
            c_puct: 1.45,
            fpu_reduction: 0.24,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.0,
            temperature: 0.0,
            use_gumbel: false,
            gumbel_top_k: 16,
            gumbel_noise: false,
            prune_policy_target: false,
            record_features: false,
            fast_argmax_clinch: false,
        };
        let _ = run_mcts_with_session(&state, net, &cfg, &mut rng, None);
        let mcts64_ms = t4.elapsed().as_secs_f64() * 1000.0;

        println!(
            "  {n}P (board={}, K={:>2}) | cand {:>5.1}us | enc_st {:>5.1}us | enc_act {:>6.1}us | fused {:>6.1}us | FastNet 1x {:>6.1}us | Batch8 {:>6.1}us/leaf ({:.2}x) | 64-sim MCTS {:>5.1}ms",
            state.board.len(),
            cand.len(),
            cand_us,
            state_us,
            act_us,
            fused_us,
            net_us,
            batch8_us_per_leaf,
            net_us / batch8_us_per_leaf.max(1e-6),
            mcts64_ms
        );
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VariantFunRow {
    pub variant_id: String,
    pub label: String,
    pub player_count: usize,
    pub skill_gap_strong_vs_club: f32,
    pub skill_gap_club_vs_novice: f32,
    pub avg_turns: f32,
    pub avg_lead_changes: f32,
    pub avg_spread: f32,
    pub avg_policy_entropy: f32,
    pub avg_sabotage: f32,
    pub sd_rate: f32,
    pub power_entropy: f32,
}

/// Strategy & Fun Variant Comparison Harness: compares Canonical vs Mike's new game-design
/// variants across Skill Expressiveness, Comeback Tension, Decision Richness, and Pacing!
pub fn run_variant_fun_harness(net: &FastNet, games: usize, out_path: &std::path::Path) {
    type VariantSpec<'a> = (&'a str, &'a str, i16, RulesetConfig, Option<Vec<Power>>);

    let nov = SeatAgent::az_tier(net, AlphaZeroTier::Novice);
    let clb = SeatAgent::az_tier(net, AlphaZeroTier::Club);
    let exp = SeatAgent::az_tier(net, AlphaZeroTier::Expert);

    let low_sab_subset: Vec<Power> = Power::ALL
        .iter()
        .copied()
        .filter(|p| !matches!(p, Power::Charm | Power::Command | Power::KnowHow | Power::Deviance))
        .collect();

    let variants: Vec<VariantSpec<'_>> = vec![
        ("canonical", "Canonical Flat-7", 7, RulesetConfig::canonical(), None),
        ("choice-turn-order", "Choice Per Turn (Move/Play)", 7, {
            let mut r = RulesetConfig::canonical();
            r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            r
        }, None),
        ("play-then-move", "Play First, Then Move", 7, {
            let mut r = RulesetConfig::canonical();
            r.turn_order_mode = TurnOrderMode::PlayThenMove;
            r
        }, None),
        ("adjacent-modify", "Adjacent-Only Board Modify", 7, {
            let mut r = RulesetConfig::canonical();
            r.board_modify_scope = BoardModifyScope::AdjacentToAnyPlayer;
            r
        }, None),
        ("avatar-abilities", "Avatar 1-Power + 1-Time Ability", 7, {
            let mut r = RulesetConfig::canonical();
            r.avatar_single_power_goal = true;
            r.avatar_ability_charges = 1;
            r
        }, None),
        ("sabotage-cooldown", "Sabotage Cooldown (1 Round)", 7, {
            let mut r = RulesetConfig::canonical();
            r.sabotage_cooldown_turns = 1;
            r
        }, None),
        ("low-sabotage-12p", "Low-Sabotage 12-Power Deck", 7, RulesetConfig::canonical(), Some(low_sab_subset)),
        ("infinite-playmat", "Infinite Play Mat (37 Hex)", 7, RulesetConfig::infinite_playmat(), None),
        ("scoring-3-0-void-1", "High-Reward (+3/0, Void -1, T=9)", 9, {
            let mut r = RulesetConfig::canonical();
            r.match_points = 3;
            r.mismatch_points = 0;
            r.void_points = -1;
            r
        }, None),
    ];

    let mut rows = Vec::new();
    println!("=== Strategy & Fun Variant Harness ({games}g/cell) ===");
    for (vid, label, target, rs, sub) in &variants {
        for &p in &[2usize, 4usize] {
            let mut a_exp_vs_clb = vec![clb; p];
            a_exp_vs_clb[0] = exp;
            let r_ec = run_arena_match(&format!("vf-ec-{vid}-{p}p"), &a_exp_vs_clb, *target, rs, sub.as_deref(), games);

            let mut a_clb_vs_nov = vec![nov; p];
            a_clb_vs_nov[0] = clb;
            let r_cn = run_arena_match(&format!("vf-cn-{vid}-{p}p"), &a_clb_vs_nov, *target, rs, sub.as_deref(), games);

            let a_sym = vec![exp; p];
            let r_sym = run_arena_match(&format!("vf-sym-{vid}-{p}p"), &a_sym, *target, rs, sub.as_deref(), games);

            let total_p: f32 = r_sym.power_usage_totals.iter().sum::<u64>() as f32;
            let active_p = r_sym.power_usage_totals.iter().filter(|&&c| c > 0).count().max(2) as f32;
            let p_ent = if total_p > 0.0 {
                let h: f32 = r_sym
                    .power_usage_totals
                    .iter()
                    .filter(|&&c| c > 0)
                    .map(|&c| {
                        let pr = (c as f32) / total_p;
                        -pr * pr.ln()
                    })
                    .sum();
                h / active_p.ln()
            } else {
                0.0
            };

            let fair = 1.0 / (p as f32);
            let row = VariantFunRow {
                variant_id: (*vid).to_string(),
                label: (*label).to_string(),
                player_count: p,
                skill_gap_strong_vs_club: r_ec.win_rates[0] / fair,
                skill_gap_club_vs_novice: r_cn.win_rates[0] / fair,
                avg_turns: r_sym.avg_turns,
                avg_lead_changes: r_sym.avg_lead_changes,
                avg_spread: r_sym.avg_spread,
                avg_policy_entropy: r_sym.avg_policy_entropy,
                avg_sabotage: r_sym.avg_sabotage,
                sd_rate: r_sym.sd_rate,
                power_entropy: p_ent,
            };
            println!(
                "  {:<20} {p}P | Exp/Clb {:>4.2}x | Clb/Nov {:>4.2}x | Turns {:>4.1} | LeadChg {:>3.1} | Ent {:>4.2} | PwrDiv {:>4.2} | Sab {:>4.1}",
                vid,
                row.skill_gap_strong_vs_club,
                row.skill_gap_club_vs_novice,
                row.avg_turns,
                row.avg_lead_changes,
                row.avg_policy_entropy,
                row.power_entropy,
                row.avg_sabotage,
            );
            rows.push(row);
        }
    }

    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).expect("create variants out parent");
    }
    std::fs::write(
        out_path,
        serde_json::to_string_pretty(&rows).expect("serialize variant report"),
    )
        .expect("write variants json");
    println!("Saved Strategy & Fun variant report -> {}", out_path.display());
}

/// Measures raw network policy sharpness (normalized entropy, max prior prob) and mid-game value
/// calibration (`|V - 0.5|`) in `< 50ms` so training logs catch policy stagnation or value overfitting immediately!
pub fn measure_network_health(net: &FastNet) -> (f32, f32, f32) {
    let canon = RulesetConfig::canonical();
    let mut ent_sum = 0.0f32;
    let mut maxp_sum = 0.0f32;
    let mut v_std_sum = 0.0f32;
    let mut cnt = 0usize;
    for g in 0..32usize {
        let mut st = create_game(&format!("diag-ent-{g}"), 2, 7, canon.clone(), None)
            .expect("valid diag game config");
        let mut rng = hash_seed(&format!("diag-r-{g}"));
        for _ in 0..160 {
            if matches!(st.phase, GamePhase::GameOver { .. }) {
                break;
            }
            if st.turn >= 6 {
                let cand = get_candidate_actions(&st, &mut rng);
                if cand.len() >= 4 {
                    let sf = encode_state(&st);
                    let af = encode_actions(&st, &cand);
                    let (ev, _, priors) = net.evaluate_with_logits(&sf, &af, 2);
                    let h: f32 = priors.iter().filter(|&&p| p > 1e-6).map(|&p| -p * p.ln()).sum();
                    let norm_h = h / (priors.len() as f32).ln();
                    let mp = priors.iter().copied().fold(0.0f32, f32::max);
                    ent_sum += norm_h;
                    maxp_sum += mp;
                    v_std_sum += (ev[0] - 0.5).abs();
                    cnt += 1;
                    break;
                }
            }
            let a = choose_ai_action(&st, AiDifficulty::Medium, &mut rng);
            apply_action_mut(&mut st, a).expect("apply diag action");
        }
    }
    let d = cnt.max(1) as f32;
    (ent_sum / d, maxp_sum / d, v_std_sum / d)
}

/// Fast A/B search & network diagnostic: isolates raw policy quality, Gumbel vs FPU-PUCT
/// search scaling (`64x2` and `240x2`), and head-to-head checkpoint progression!
pub fn run_search_diagnostics(checkpoints: &[(String, FastNet)], games: usize) {
    let canon = RulesetConfig::canonical();
    let hard = SeatAgent::Heuristic(AiDifficulty::Hard);
    let med = SeatAgent::Heuristic(AiDifficulty::Medium);

    println!("=== Search & Network Diagnostic ({games}g/match) ===");
    for (name, net) in checkpoints {
        let (norm_ent, max_p, v_spread) = measure_network_health(net);
        println!(
            "\n--- Checkpoint: {name} (Raw Policy NormEnt={norm_ent:.3}, MaxP={max_p:.3}, |V-0.5|={v_spread:.3}) ---"
        );

        let mk_cfg = |sims: usize, dets: usize, use_gumbel: bool, top_k: usize| MctsConfig {
            simulations: sims,
            determinizations: dets,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.0,
            temperature: 0.0,
            use_gumbel,
            gumbel_top_k: top_k,
            gumbel_noise: false,
            prune_policy_target: false,
            record_features: false,
            fast_argmax_clinch: false,
        };

        let modes: [(&str, MctsConfig); 5] = [
            ("Policy-Only (0)", mk_cfg(0, 1, false, 16)),
            ("Gumbel-16 @ 64x2", mk_cfg(64, 2, true, 16)),
            ("FPU-PUCT  @ 64x2", mk_cfg(64, 2, false, 16)),
            ("Gumbel-16 @ 240x2", mk_cfg(240, 2, true, 16)),
            ("FPU-PUCT  @ 240x2", mk_cfg(240, 2, false, 16)),
        ];

        for (mlabel, cfg) in &modes {
            let az = SeatAgent::AlphaZero { net, cfg: *cfg };
            let r2h = run_arena_match(&format!("dg-{name}-{mlabel}-2h"), &[az, hard], 7, &canon, None, games);
            let r4h = run_arena_match(
                &format!("dg-{name}-{mlabel}-4h"),
                &[az, hard, hard, hard],
                7,
                &canon,
                None,
                games,
            );
            let r2m = run_arena_match(&format!("dg-{name}-{mlabel}-2m"), &[az, med], 7, &canon, None, games);
            println!(
                "  {:<18} | 2P vs Med {:>5.1}% | 2P vs Hard {:>5.1}% | 4P vs 3xHard {:>5.1}% (fair 25%)",
                mlabel,
                r2m.win_rates[0] * 100.0,
                r2h.win_rates[0] * 100.0,
                r4h.win_rates[0] * 100.0,
            );
        }

        // Direct head-to-head: FPU-PUCT vs Gumbel-16 on same checkpoint @ 64x2
        let puct = SeatAgent::AlphaZero { net, cfg: mk_cfg(64, 2, false, 16) };
        let gumb = SeatAgent::AlphaZero { net, cfg: mk_cfg(64, 2, true, 16) };
        let h2h = run_arena_match(&format!("dg-{name}-puct-vs-gumb"), &[puct, gumb], 7, &canon, None, games);
        println!(
            "  H2H 64x2: FPU-PUCT vs Gumbel-16 = {:>5.1}% vs {:>5.1}%",
            h2h.win_rates[0] * 100.0,
            h2h.win_rates[1] * 100.0,
        );
    }

    if checkpoints.len() >= 2 {
        let (n0, net0) = &checkpoints[0];
        let (n1, net1) = &checkpoints[checkpoints.len() - 1];
        let cfg = MctsConfig {
            simulations: 64,
            determinizations: 2,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.0,
            temperature: 0.0,
            use_gumbel: false,
            gumbel_top_k: 16,
            gumbel_noise: false,
            prune_policy_target: false,
            record_features: false,
            fast_argmax_clinch: false,
        };
        let a0 = SeatAgent::AlphaZero { net: net0, cfg };
        let a1 = SeatAgent::AlphaZero { net: net1, cfg };
        let r = run_arena_match("dg-ckpt-h2h", &[a1, a0], 7, &canon, None, games);
        println!(
            "\n=== Checkpoint H2H (FPU-PUCT 64x2): {n1} vs {n0} = {:>5.1}% vs {:>5.1}% ===",
            r.win_rates[0] * 100.0,
            r.win_rates[1] * 100.0,
        );
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BalanceLabRow {
    pub stage: u8,
    pub id: String,
    pub label: String,
    pub category: String,
    pub target_points: i16,
    pub player_count: usize,
    // Structured axis labels for exact ANOVA / Decision-Tree / Interactive Explorer UI
    #[serde(default)]
    pub board_type: String,
    #[serde(default)]
    pub turn_order: String,
    #[serde(default)]
    pub board_scope: String,
    #[serde(default)]
    pub hazards: String,
    #[serde(default)]
    pub void_rule: String,
    #[serde(default)]
    pub hazard_move: String,
    #[serde(default)]
    pub power_pkg: String,
    #[serde(default)]
    pub sanctuary_mode: String,
    pub exp_vs_clb_lift: f32,
    pub clb_vs_nov_lift: f32,
    pub clb_vs_nov_wr: f32,
    pub avg_turns: f32,
    pub avg_lead_changes: f32,
    pub avg_spread: f32,
    pub avg_policy_entropy: f32,
    pub avg_sabotage: f32,
    pub avg_dead_ends: f32,
    pub avg_voids: f32,
    pub sd_rate: f32,
    pub draw_rate: f32,
    pub power_entropy: f32,
    pub goldilocks_score: f32,
    #[serde(default)]
    pub avg_sanctuary_self: f32,
    #[serde(default)]
    pub avg_sanctuary_perimeter: f32,
    #[serde(default)]
    pub avg_void_swaps: f32,
    #[serde(default)]
    pub avg_void_keeps: f32,
}

fn compute_goldilocks_score(
    p: usize,
    exp_clb: f32,
    clb_nov: f32,
    turns: f32,
    lead_changes: f32,
    sd_plus_draw: f32,
    ent: f32,
) -> f32 {
    let band_score = |v: f32, lo: f32, hi: f32, slack: f32| -> f32 {
        if v >= lo && v <= hi {
            1.0
        } else if v < lo {
            (1.0 - (lo - v) / slack).clamp(0.0, 1.0)
        } else {
            (1.0 - (v - hi) / slack).clamp(0.0, 1.0)
        }
    };
    let pf = (p.clamp(2, 6) - 2) as f32;
    let s_turns = band_score(turns, 28.0, 75.0, 35.0);
    let s_exp = band_score(exp_clb, 1.20 + pf * 0.05, 1.85 + pf * 0.25, 0.70 + pf * 0.15);
    let s_nov = band_score(clb_nov, 1.30 + pf * 0.22, 1.72 + pf * 0.52, 0.50 + pf * 0.20);
    let s_lead = band_score(lead_changes, 2.8, 7.5 + pf * 0.8, 2.8);
    let s_clean = (1.0 - (sd_plus_draw - 0.10).max(0.0) / 0.45).clamp(0.0, 1.0);
    let s_ent = ((ent - 0.58) / 0.12).clamp(0.0, 1.0);

    s_turns * 24.0 + s_exp * 18.0 + s_nov * 16.0 + s_lead * 16.0 + s_clean * 18.0 + s_ent * 8.0
}

struct LabAxes {
    board_type: String,
    turn_order: String,
    board_scope: String,
    hazards: String,
    void_rule: String,
    hazard_move: String,
    power_pkg: String,
    sanctuary_mode: String,
}

struct LabConfig {
    stage: u8,
    id: String,
    label: String,
    category: String,
    target: i16,
    ruleset: RulesetConfig,
    player_counts: Vec<usize>,
    axes: LabAxes,
}

fn parse_sanctuary_mode(s: &str) -> SanctuaryMode {
    match s {
        "self-or-perimeter" => SanctuaryMode::SelfOrPerimeter,
        "self-and-perimeter" => SanctuaryMode::SelfAndPerimeter,
        "perimeter-and-inhabitants" => SanctuaryMode::PerimeterAndInhabitants,
        "self-only" => SanctuaryMode::SelfOnly,
        "perimeter-only" => SanctuaryMode::PerimeterOnly,
        other => panic!("Unknown sanctuary_mode: {other}"),
    }
}

/// v6 Balance Exploration Lab:
/// - `--stage 1`: Complete 5-Variant Sanctuary Lab (5 Sanctuary modes × 2 slots × 2 turn orders × 2 boards = 40 configs × {2P, 4P, 6P})
/// - `--stage 2`: TRUE 100% Full-Factorial Matrix (2 `TurnOrder` × 2 Scope × 4 Hazards × 2 Void × 2 `HazardMove` × 3 `PowerPkg` × 2 Boards = 384 configs × {2P, 4P, 6P})
pub fn run_balance_lab(
    net: &FastNet,
    stage_filter: u8,
    games: usize,
    sanctuary_mode_str: &str,
    out_path: &std::path::Path,
) {
    let nov = SeatAgent::az_tier(net, AlphaZeroTier::Novice);
    let mk_az = |sims: usize, dets: usize, temp: f32| SeatAgent::AlphaZero {
        net,
        cfg: MctsConfig {
            simulations: sims,
            determinizations: dets,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.0,
            temperature: temp,
            use_gumbel: false,
            gumbel_top_k: 16,
            gumbel_noise: false,
            prune_policy_target: false,
            record_features: false,
            fast_argmax_clinch: false,
        },
    };
    // Stage 1 (40 configs) uses high-budget MCTS; Stage 2 (384 full-factorial configs) uses crisp
    // calibrated MCTS so all 1,152 table runs complete cleanly in ~100 min with massive cross-cell power!
    let (exp, clb_vs_exp, clb) = if stage_filter == 2 {
        (mk_az(32, 1, 0.05), mk_az(16, 1, 0.20), mk_az(24, 1, 0.20))
    } else {
        (mk_az(48, 2, 0.05), mk_az(24, 1, 0.20), mk_az(36, 1, 0.20))
    };

    let p_counts = vec![2usize, 4, 6];
    let mut configs: Vec<LabConfig> = Vec::new();

    if stage_filter == 1 {
        let sanc_variants: &[(&str, &str, SanctuaryMode)] = &[
            ("self-and-perim", "Self + Perimeter", SanctuaryMode::SelfAndPerimeter),
            ("perim-inhab", "7-Card Perimeter + Inhabitants", SanctuaryMode::PerimeterAndInhabitants),
            ("self-only", "Self Only", SanctuaryMode::SelfOnly),
            ("perim-only", "Perimeter Only", SanctuaryMode::PerimeterOnly),
            ("self-or-perim", "Self OR Perimeter (Choice)", SanctuaryMode::SelfOrPerimeter),
        ];
        for &(sid, slbl, smode) in sanc_variants {
            for &(slot_id, slot_lbl, is_kh) in &[
                ("kh", "Sanctuary→Know-How", true),
                ("dev", "Sanctuary→Deviance (+KH Draw1/Keep3)", false),
            ] {
                for &(to_id, to_lbl, is_choice, tgt) in &[
                    ("mp", "Move-First", false, 9i16),
                    ("ch", "Choice-Per-Turn", true, 13i16),
                ] {
                    for &(bd_id, bd_lbl, is_pm) in &[
                        ("open", "Standard Play", false),
                        ("pm9", "Play Mat (9L)", true),
                    ] {
                        let mut r = RulesetConfig::canonical();
                        r.match_points = 3;
                        r.mismatch_points = -1;
                        r.dead_end_penalty = -1;
                        r.void_points = -1;
                        r.board_modify_scope = BoardModifyScope::AdjacentToAnyPlayer;
                        if is_choice {
                            r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
                        }
                        if is_kh {
                            r.know_how_mode = KnowHowMode::Sanctuary;
                        } else {
                            r.deviance_mode = DevianceMode::Sanctuary;
                            r.know_how_mode = KnowHowMode::RemoveAndDraw;
                        }
                        r.sanctuary_mode = smode;
                        r.luck_mode = LuckMode::Draw2Keep3;
                        r.command_mode = CommandMode::PositionalOnly;
                        r.command_steps = 3;
                        if is_pm {
                            r.infinite_playmat = true;
                            r.playmat_rim_mode = PlaymatRimMode::Half9Loops;
                            r.board_radius_limit = Some(labyrinth_rules::hex::INFINITE_PLAYMAT_RADIUS);
                        }
                        configs.push(LabConfig {
                            stage: 1,
                            id: format!("sanc-{sid}-{slot_id}-{to_id}-{bd_id}"),
                            label: format!("{slbl} · {slot_lbl} · {to_lbl} · {bd_lbl}"),
                            category: "SanctuaryLab".to_string(),
                            target: tgt,
                            ruleset: r,
                            player_counts: p_counts.clone(),
                            axes: LabAxes {
                                board_type: bd_id.to_string(),
                                turn_order: to_id.to_string(),
                                board_scope: "adj".to_string(),
                                hazards: "all-3".to_string(),
                                void_rule: "auto-replace".to_string(),
                                hazard_move: "stop".to_string(),
                                power_pkg: if is_kh { "rework-kh" } else { "rework-dev" }.to_string(),
                                sanctuary_mode: sid.to_string(),
                            },
                        });
                    }
                }
            }
        }
    }

    if stage_filter == 2 {
        let smode = parse_sanctuary_mode(sanctuary_mode_str);
        // TRUE 100% FULL FACTORIAL: 2 × 2 × 4 × 2 × 2 × 3 × 2 = 384 exact configs!
        for &(to_id, to_lbl, is_choice) in &[
            ("move-first", "Move-First", false),
            ("choice", "Choice-Per-Turn", true),
        ] {
            for &(sc_id, sc_lbl, is_adj) in &[
                ("any-board", "Any Board", false),
                ("adjacent", "Adjacent Only", true),
            ] {
                for &(hz_id, hz_lbl, mis, de, vp) in &[
                    ("mismatch-only", "Mismatch -1 Only", -1i16, 0i16, 0i16),
                    ("physical-only", "Physical Only (0/-1/-1)", 0, -1, -1),
                    ("canonical", "Canonical (-1/-1/0)", -1, -1, 0),
                    ("all-three", "All Three -1 (-1/-1/-1)", -1, -1, -1),
                ] {
                    let tgt = if is_choice {
                        13i16
                    } else if de < 0 {
                        9i16
                    } else {
                        11i16
                    };
                    for &(vd_id, vd_lbl, vb) in &[
                        ("auto-replace", "Auto-Replace Goal", VoidBehavior::ReplaceGoal),
                        ("optional-swap", "Voluntary Void Swap", VoidBehavior::OptionalSwap),
                    ] {
                        for &(hm_id, hm_lbl, hm) in &[
                            ("stop", "Stop on Hazard", HazardMoveMode::StopOnHazard),
                            ("ricochet", "Ricochet Bounce", HazardMoveMode::Ricochet),
                        ] {
                            for &(pw_id, pw_lbl) in &[
                                ("canonical", "Canonical 16 Powers"),
                                ("rework-kh", "Rework A (Sanctuary→KH + Luck D2K3 + Cmd Pos3)"),
                                ("rework-dev", "Rework B (Sanctuary→Dev + KH Draw1/Keep3 + Luck D2K3 + Cmd Pos3)"),
                            ] {
                                for &(bd_id, bd_lbl, is_pm) in &[
                                    ("open", "Standard Play", false),
                                    ("playmat", "Play Mat (9L)", true),
                                ] {
                                    let mut r = RulesetConfig::canonical();
                                    r.match_points = 3;
                                    r.mismatch_points = mis;
                                    r.dead_end_penalty = de;
                                    r.void_points = vp;
                                    if is_choice {
                                        r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
                                    }
                                    if is_adj {
                                        r.board_modify_scope = BoardModifyScope::AdjacentToAnyPlayer;
                                    }
                                    r.void_behavior = vb;
                                    r.hazard_move_mode = hm;
                                    match pw_id {
                                        "rework-kh" => {
                                            r.know_how_mode = KnowHowMode::Sanctuary;
                                            r.sanctuary_mode = smode;
                                            r.luck_mode = LuckMode::Draw2Keep3;
                                            r.command_mode = CommandMode::PositionalOnly;
                                            r.command_steps = 3;
                                        }
                                        "rework-dev" => {
                                            r.deviance_mode = DevianceMode::Sanctuary;
                                            r.know_how_mode = KnowHowMode::RemoveAndDraw;
                                            r.sanctuary_mode = smode;
                                            r.luck_mode = LuckMode::Draw2Keep3;
                                            r.command_mode = CommandMode::PositionalOnly;
                                            r.command_steps = 3;
                                        }
                                        _ => {}
                                    }
                                    if is_pm {
                                        r.infinite_playmat = true;
                                        r.playmat_rim_mode = PlaymatRimMode::Half9Loops;
                                        r.board_radius_limit =
                                            Some(labyrinth_rules::hex::INFINITE_PLAYMAT_RADIUS);
                                    }
                                    configs.push(LabConfig {
                                        stage: 2,
                                        id: format!(
                                            "ff-{to_id}-{sc_id}-{hz_id}-{vd_id}-{hm_id}-{pw_id}-{bd_id}"
                                        ),
                                        label: format!(
                                            "{to_lbl} · {sc_lbl} · {hz_lbl} · {vd_lbl} · {hm_lbl} · {pw_lbl} · {bd_lbl}"
                                        ),
                                        category: "FullFactorial".to_string(),
                                        target: tgt,
                                        ruleset: r,
                                        player_counts: p_counts.clone(),
                                        axes: LabAxes {
                                            board_type: bd_id.to_string(),
                                            turn_order: to_id.to_string(),
                                            board_scope: sc_id.to_string(),
                                            hazards: hz_id.to_string(),
                                            void_rule: vd_id.to_string(),
                                            hazard_move: hm_id.to_string(),
                                            power_pkg: pw_id.to_string(),
                                            sanctuary_mode: sanctuary_mode_str.to_string(),
                                        },
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let total_runs: usize = configs.iter().map(|c| c.player_counts.len()).sum();
    println!(
        "=== v6 Balance Exploration Lab (Stage {stage_filter}, {} configs / {total_runs} table runs, {games}g/match, sanc={sanctuary_mode_str}) ===",
        configs.len()
    );
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).expect("create balance-lab parent");
    }
    let mut rows = Vec::with_capacity(total_runs);

    for (idx, cfg) in configs.iter().enumerate() {
        for &p in &cfg.player_counts {
            let mut a_ec = vec![clb_vs_exp; p];
            a_ec[0] = exp;
            let r_ec = run_arena_match(
                &format!("v6-ec-{}-{p}p", cfg.id),
                &a_ec,
                cfg.target,
                &cfg.ruleset,
                None,
                games,
            );

            let mut a_cn = vec![nov; p];
            a_cn[0] = clb;
            let r_cn = run_arena_match(
                &format!("v6-cn-{}-{p}p", cfg.id),
                &a_cn,
                cfg.target,
                &cfg.ruleset,
                None,
                games,
            );

            let a_sym = vec![clb; p];
            let r_sym = run_arena_match(
                &format!("v6-sym-{}-{p}p", cfg.id),
                &a_sym,
                cfg.target,
                &cfg.ruleset,
                None,
                games,
            );

            let total_p: f32 = r_sym.power_usage_totals.iter().sum::<u64>() as f32;
            let active_p = r_sym
                .power_usage_totals
                .iter()
                .filter(|&&c| c > 0)
                .count()
                .max(2) as f32;
            let p_ent = if total_p > 0.0 {
                let h: f32 = r_sym
                    .power_usage_totals
                    .iter()
                    .filter(|&&c| c > 0)
                    .map(|&c| {
                        let pr = (c as f32) / total_p;
                        -pr * pr.ln()
                    })
                    .sum();
                h / active_p.ln()
            } else {
                0.0
            };

            let fair = 1.0 / (p as f32);
            let exp_lift = r_ec.win_rates[0] / fair;
            let clb_lift = r_cn.win_rates[0] / fair;
            let gs = compute_goldilocks_score(
                p,
                exp_lift,
                clb_lift,
                r_sym.avg_turns,
                r_sym.avg_lead_changes,
                r_sym.sd_rate + r_sym.draw_rate,
                r_sym.avg_policy_entropy,
            );
            let mut extra = String::new();
            if r_sym.avg_sanctuary_self + r_sym.avg_sanctuary_perimeter > 0.0 {
                use std::fmt::Write as _;
                let _ = write!(
                    extra,
                    " | Sanc S:{:.1}/P:{:.1}",
                    r_sym.avg_sanctuary_self, r_sym.avg_sanctuary_perimeter
                );
            }
            if r_sym.avg_void_swaps + r_sym.avg_void_keeps > 0.0 {
                use std::fmt::Write as _;
                let _ = write!(
                    extra,
                    " | Void Sw:{:.1}/Kp:{:.1}",
                    r_sym.avg_void_swaps, r_sym.avg_void_keeps
                );
            }
            println!(
                "  [{:>3}/{}] {:<42} {p}P | Sc {:>4.1} | E/C {:>4.2}x | C/N {:>3.0}% | {:>4.1}t | LC {:>3.1} | SD {:>3.0}% | Ent {:>4.2}{}",
                idx + 1,
                configs.len(),
                &cfg.id[..cfg.id.len().min(42)],
                gs,
                exp_lift,
                r_cn.win_rates[0] * 100.0,
                r_sym.avg_turns,
                r_sym.avg_lead_changes,
                r_sym.sd_rate * 100.0,
                r_sym.avg_policy_entropy,
                extra,
            );
            rows.push(BalanceLabRow {
                stage: cfg.stage,
                id: cfg.id.clone(),
                label: cfg.label.clone(),
                category: cfg.category.clone(),
                target_points: cfg.target,
                player_count: p,
                board_type: cfg.axes.board_type.clone(),
                turn_order: cfg.axes.turn_order.clone(),
                board_scope: cfg.axes.board_scope.clone(),
                hazards: cfg.axes.hazards.clone(),
                void_rule: cfg.axes.void_rule.clone(),
                hazard_move: cfg.axes.hazard_move.clone(),
                power_pkg: cfg.axes.power_pkg.clone(),
                sanctuary_mode: cfg.axes.sanctuary_mode.clone(),
                exp_vs_clb_lift: exp_lift,
                clb_vs_nov_lift: clb_lift,
                clb_vs_nov_wr: r_cn.win_rates[0],
                avg_turns: r_sym.avg_turns,
                avg_lead_changes: r_sym.avg_lead_changes,
                avg_spread: r_sym.avg_spread,
                avg_policy_entropy: r_sym.avg_policy_entropy,
                avg_sabotage: r_sym.avg_sabotage,
                avg_dead_ends: r_sym.avg_dead_ends,
                avg_voids: r_sym.avg_voids,
                sd_rate: r_sym.sd_rate,
                draw_rate: r_sym.draw_rate,
                power_entropy: p_ent,
                goldilocks_score: gs,
                avg_sanctuary_self: r_sym.avg_sanctuary_self,
                avg_sanctuary_perimeter: r_sym.avg_sanctuary_perimeter,
                avg_void_swaps: r_sym.avg_void_swaps,
                avg_void_keeps: r_sym.avg_void_keeps,
            });
        }
        // Crash-safe incremental flush every 16 configs
        if (idx + 1) % 16 == 0 || idx + 1 == configs.len() {
            std::fs::write(
                out_path,
                serde_json::to_string(&rows).expect("serialize balance-lab json"),
            )
                .expect("flush balance-lab json");
        }
    }

    println!("Saved v6 Balance Exploration Lab JSON -> {}", out_path.display());
}
