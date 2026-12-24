use crate::eval::{
    ArenaMatchAccumulator, AsyncSeatAgent, SingleGameStats, play_single_arena_game_async_ex,
};
use crate::gpu_eval::{BatchHandle, GpuEvalServer, GpuStreamingPool};
use crate::model::FastNet;
use crate::v7_lab::{
    RawCellAccumulator, V7Axes, V7LabRow, asha_cell_key, az_mcts_cfg,
    az_mcts_cfg_skill_clinch, build_v7_lab_row, count_rules_weight, try_build_ruleset_from_axes,
};
use labyrinth_deck::DeckGenerationConfig;
use labyrinth_rules::types::{CardDef, RulesetConfig, default_canonical_deck};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

/// Minimum seat-balanced & duplicate-deal-complete increment for player count `p`.
/// - 2P: 4 games (2 paired `[E,C]`/`[C,E]` duplicate blocks; divisible by 2)
/// - 3P: 6 games (2 full 3-seat duplicate blocks; divisible by 3)
/// - 4P: 4 games (1 full 4-seat duplicate block; divisible by 4)
/// - 5P: 5 games (1 full 5-seat duplicate block; divisible by 5)
/// - 6P: 6 games (2 interleaved `[E,C,P,E,C,P]` 3-game duplicate blocks; divisible by 6)
#[must_use]
pub const fn block_size_for_players(players: usize) -> usize {
    match players {
        3 | 6 => 6,
        5 => 5,
        _ => 4,
    }
}

/// Number of games sharing a single duplicate deal in skill matches (`Ec`/`Cp`/`Mix`).
#[must_use]
pub const fn dup_deal_len_for_players(players: usize) -> usize {
    match players {
        3 | 6 => 3,
        4 => 4,
        5 => 5,
        _ => 2,
    }
}

/// Running second-moment sufficient statistics (`n, sum, sum_sq`) for empirical SE calculation.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RunningMoments {
    pub count: usize,
    pub sum: f64,
    pub sum_sq: f64,
}

impl RunningMoments {
    #[inline]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    #[inline]
    pub fn push(&mut self, x: f64) {
        self.count += 1;
        self.sum += x;
        self.sum_sq += x * x;
    }

    #[must_use]
    pub fn sample_variance(&self) -> Option<f64> {
        if self.count < 2 {
            return None;
        }
        let n = self.count as f64;
        let mean = self.sum / n;
        let ss = (self.sum_sq - n * mean * mean).max(0.0);
        Some(ss / (n - 1.0))
    }

    #[must_use]
    pub fn se(&self) -> Option<f64> {
        self.sample_variance()
            .map(|v| (v / (self.count as f64)).sqrt())
    }

    pub fn merge_from(&mut self, other: &Self) {
        self.count += other.count;
        self.sum += other.sum;
        self.sum_sq += other.sum_sq;
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_usize(v: &usize) -> bool {
    *v == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero_f64(v: &f64) -> bool {
    *v == 0.0
}

/// Per-cell empirical variance & binomial count sufficient statistics so the TypeScript
/// Bayesian posterior computes exact empirical SEs (including duplicate-deal block SEs!)
/// without relying on a single hardcoded global noise constant.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CellVarStats {
    #[serde(default, skip_serializing_if = "RunningMoments::is_empty")]
    pub sym_turns: RunningMoments,
    #[serde(default, skip_serializing_if = "RunningMoments::is_empty")]
    pub sym_late_lc: RunningMoments,
    #[serde(default, skip_serializing_if = "RunningMoments::is_empty")]
    pub sym_close_2nd: RunningMoments,
    #[serde(default, skip_serializing_if = "RunningMoments::is_empty")]
    pub sym_ru_margin: RunningMoments,
    #[serde(default, skip_serializing_if = "RunningMoments::is_empty")]
    pub sym_kl: RunningMoments,
    #[serde(default, skip_serializing_if = "RunningMoments::is_empty")]
    pub sym_q_spread: RunningMoments,
    #[serde(default, skip_serializing_if = "RunningMoments::is_empty")]
    pub sym_dead_ends: RunningMoments,
    #[serde(default, skip_serializing_if = "RunningMoments::is_empty")]
    pub sym_voids: RunningMoments,
    /// Per-duplicate-deal-block `exp_minus_clb_rank` moments (seat + deal luck canceled within block!).
    #[serde(default, skip_serializing_if = "RunningMoments::is_empty")]
    pub ec_gap_blocks: RunningMoments,
    /// Per-duplicate-deal-block `clb_minus_pol_rank` moments (seat + deal luck canceled within block!).
    #[serde(default, skip_serializing_if = "RunningMoments::is_empty")]
    pub cp_gap_blocks: RunningMoments,
    /// Per-duplicate-deal-block continuous normalized score-margin moments (`clamp((sc_E - sc_C)/T, -1, 1)`).
    #[serde(default, skip_serializing_if = "RunningMoments::is_empty")]
    pub ec_margin_blocks: RunningMoments,
    /// Per-duplicate-deal-block continuous normalized score-margin moments (`clamp((sc_C - sc_P)/T, -1, 1)`).
    #[serde(default, skip_serializing_if = "RunningMoments::is_empty")]
    pub cp_margin_blocks: RunningMoments,
    /// Cross-sum `sum(ec_gap_b * ec_margin_b)` across blocks for exact within-match sampling covariance.
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub ec_gap_margin_sum: f64,
    /// Cross-sum `sum(cp_gap_b * cp_margin_b)` across blocks for exact within-match sampling covariance.
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub cp_gap_margin_sum: f64,
    /// Paired-CRN `pol0` (`sims=0`) proxy moments for unbiased MFMC control variates.
    #[serde(default, skip_serializing_if = "RunningMoments::is_empty")]
    pub pol0_turns: RunningMoments,
    #[serde(default, skip_serializing_if = "RunningMoments::is_empty")]
    pub pol0_sd: RunningMoments,
    #[serde(default, skip_serializing_if = "RunningMoments::is_empty")]
    pub pol0_dead_ends: RunningMoments,
    #[serde(default, skip_serializing_if = "RunningMoments::is_empty")]
    pub pol0_voids: RunningMoments,
    /// Per-deal (`deal_idx = 0..24`) `Sym` outcomes `[turns, sd_plus_draw, dead_ends, voids]`
    /// using explicit `Option` (never `f32::NAN`, so JSON round-trips cleanly with zero sentinel bugs!).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sym_by_deal: Vec<Option<[f32; 4]>>,
    /// Per-deal (`deal_idx = 0..24`) `pol0` outcomes `[turns, sd_plus_draw, dead_ends, voids]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pol0_by_deal: Vec<Option<[f32; 4]>>,
    /// Partial in-progress block accumulator (always empty after any `block_size_for_players`-aligned batch).
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pending_ec_sum: f64,
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pending_ec_margin_sum: f64,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pending_ec_cnt: usize,
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pending_cp_sum: f64,
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pending_cp_margin_sum: f64,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pending_cp_cnt: usize,
}

const MAX_TRACKED_CRN_DEALS: usize = 24;

impl CellVarStats {
    fn push_sym(&mut self, deal_idx: usize, s: &SingleGameStats) {
        self.sym_turns.push(f64::from(s.turns()));
        self.sym_late_lc.push(f64::from(s.late_lead_changes()));
        self.sym_close_2nd.push(f64::from(s.close_tension_2nd()));
        self.sym_ru_margin.push(f64::from(s.runner_up_margin()));
        self.sym_kl.push(f64::from(s.avg_kl()));
        self.sym_q_spread.push(f64::from(s.avg_q_spread()));
        self.sym_dead_ends.push(f64::from(s.dead_ends()));
        self.sym_voids.push(f64::from(s.voids()));
        if deal_idx < MAX_TRACKED_CRN_DEALS {
            if self.sym_by_deal.len() <= deal_idx {
                self.sym_by_deal.resize(deal_idx + 1, None);
            }
            let sd_draw = f32::from(u8::from(s.sd() || s.is_draw()));
            self.sym_by_deal[deal_idx] = Some([
                s.turns() as f32,
                sd_draw,
                s.dead_ends() as f32,
                s.voids() as f32,
            ]);
        }
    }

    fn push_pol0(&mut self, deal_idx: usize, s: &SingleGameStats) {
        let sd_draw = f64::from(u8::from(s.sd() || s.is_draw()));
        self.pol0_turns.push(f64::from(s.turns()));
        self.pol0_sd.push(sd_draw);
        self.pol0_dead_ends.push(f64::from(s.dead_ends()));
        self.pol0_voids.push(f64::from(s.voids()));
        if deal_idx < MAX_TRACKED_CRN_DEALS {
            if self.pol0_by_deal.len() <= deal_idx {
                self.pol0_by_deal.resize(deal_idx + 1, None);
            }
            self.pol0_by_deal[deal_idx] = Some([
                s.turns() as f32,
                sd_draw as f32,
                s.dead_ends() as f32,
                s.voids() as f32,
            ]);
        }
    }

    fn push_ec_2p(&mut self, s: &SingleGameStats) {
        let gap = 2.0 * f64::from(s.rank_scores()[0]) - 1.0;
        let ns = s.norm_scores();
        let margin = (f64::from(ns[0]) - f64::from(ns[1])).clamp(-1.0, 1.0);
        self.pending_ec_sum += gap;
        self.pending_ec_margin_sum += margin;
        self.pending_ec_cnt += 1;
        if self.pending_ec_cnt >= 2 {
            let denom = self.pending_ec_cnt as f64;
            let gb = self.pending_ec_sum / denom;
            let mb = self.pending_ec_margin_sum / denom;
            self.ec_gap_blocks.push(gb);
            self.ec_margin_blocks.push(mb);
            self.ec_gap_margin_sum += gb * mb;
            self.pending_ec_sum = 0.0;
            self.pending_ec_margin_sum = 0.0;
            self.pending_ec_cnt = 0;
        }
    }

    fn push_cp_2p(&mut self, s: &SingleGameStats) {
        let gap = 2.0 * f64::from(s.rank_scores()[0]) - 1.0;
        let ns = s.norm_scores();
        let margin = (f64::from(ns[0]) - f64::from(ns[1])).clamp(-1.0, 1.0);
        self.pending_cp_sum += gap;
        self.pending_cp_margin_sum += margin;
        self.pending_cp_cnt += 1;
        if self.pending_cp_cnt >= 2 {
            let denom = self.pending_cp_cnt as f64;
            let gb = self.pending_cp_sum / denom;
            let mb = self.pending_cp_margin_sum / denom;
            self.cp_gap_blocks.push(gb);
            self.cp_margin_blocks.push(mb);
            self.cp_gap_margin_sum += gb * mb;
            self.pending_cp_sum = 0.0;
            self.pending_cp_margin_sum = 0.0;
            self.pending_cp_cnt = 0;
        }
    }

    fn push_mix(&mut self, players: usize, s: &SingleGameStats) {
        let r = s.rank_scores();
        let ns = s.norm_scores();
        let (ec_gap, cp_gap, ec_margin, cp_margin) = match players {
            3 => (
                (f64::from(r[0]) - f64::from(r[1])) / 0.50,
                (f64::from(r[1]) - f64::from(r[2])) / 0.50,
                (f64::from(ns[0]) - f64::from(ns[1])).clamp(-1.0, 1.0),
                (f64::from(ns[1]) - f64::from(ns[2])).clamp(-1.0, 1.0),
            ),
            4 => {
                let c = f64::midpoint(f64::from(r[1]), f64::from(r[2]));
                let cn = f64::midpoint(f64::from(ns[1]), f64::from(ns[2]));
                (
                    (f64::from(r[0]) - c) / 0.50,
                    (c - f64::from(r[3])) / 0.50,
                    (f64::from(ns[0]) - cn).clamp(-1.0, 1.0),
                    (cn - f64::from(ns[3])).clamp(-1.0, 1.0),
                )
            }
            5 => {
                let c = f64::midpoint(f64::from(r[1]), f64::from(r[2]));
                let p = f64::midpoint(f64::from(r[3]), f64::from(r[4]));
                let cn = f64::midpoint(f64::from(ns[1]), f64::from(ns[2]));
                let pn = f64::midpoint(f64::from(ns[3]), f64::from(ns[4]));
                (
                    (f64::from(r[0]) - c) / 0.375,
                    (c - p) / 0.50,
                    (f64::from(ns[0]) - cn).clamp(-1.0, 1.0),
                    (cn - pn).clamp(-1.0, 1.0),
                )
            }
            _ => {
                let e = f64::midpoint(f64::from(r[0]), f64::from(r[1]));
                let c = f64::midpoint(f64::from(r[2]), f64::from(r[3]));
                let p = f64::midpoint(f64::from(r[4]), f64::from(r[5]));
                let en = f64::midpoint(f64::from(ns[0]), f64::from(ns[1]));
                let cn = f64::midpoint(f64::from(ns[2]), f64::from(ns[3]));
                let pn = f64::midpoint(f64::from(ns[4]), f64::from(ns[5]));
                (
                    (e - c) / 0.40,
                    (c - p) / 0.40,
                    (en - cn).clamp(-1.0, 1.0),
                    (cn - pn).clamp(-1.0, 1.0),
                )
            }
        };
        let dup_len = dup_deal_len_for_players(players);
        self.pending_ec_sum += ec_gap;
        self.pending_ec_margin_sum += ec_margin;
        self.pending_ec_cnt += 1;
        self.pending_cp_sum += cp_gap;
        self.pending_cp_margin_sum += cp_margin;
        self.pending_cp_cnt += 1;
        if self.pending_ec_cnt >= dup_len {
            let denom = self.pending_ec_cnt as f64;
            let egb = self.pending_ec_sum / denom;
            let emb = self.pending_ec_margin_sum / denom;
            let cgb = self.pending_cp_sum / denom;
            let cmb = self.pending_cp_margin_sum / denom;
            self.ec_gap_blocks.push(egb);
            self.ec_margin_blocks.push(emb);
            self.ec_gap_margin_sum += egb * emb;
            self.cp_gap_blocks.push(cgb);
            self.cp_margin_blocks.push(cmb);
            self.cp_gap_margin_sum += cgb * cmb;
            self.pending_ec_sum = 0.0;
            self.pending_ec_margin_sum = 0.0;
            self.pending_ec_cnt = 0;
            self.pending_cp_sum = 0.0;
            self.pending_cp_margin_sum = 0.0;
            self.pending_cp_cnt = 0;
        }
    }

    pub fn merge_from(&mut self, other: &Self) {
        self.sym_turns.merge_from(&other.sym_turns);
        self.sym_late_lc.merge_from(&other.sym_late_lc);
        self.sym_close_2nd.merge_from(&other.sym_close_2nd);
        self.sym_ru_margin.merge_from(&other.sym_ru_margin);
        self.sym_kl.merge_from(&other.sym_kl);
        self.sym_q_spread.merge_from(&other.sym_q_spread);
        self.sym_dead_ends.merge_from(&other.sym_dead_ends);
        self.sym_voids.merge_from(&other.sym_voids);
        self.ec_gap_blocks.merge_from(&other.ec_gap_blocks);
        self.cp_gap_blocks.merge_from(&other.cp_gap_blocks);
        self.ec_margin_blocks.merge_from(&other.ec_margin_blocks);
        self.cp_margin_blocks.merge_from(&other.cp_margin_blocks);
        self.ec_gap_margin_sum += other.ec_gap_margin_sum;
        self.cp_gap_margin_sum += other.cp_gap_margin_sum;
        self.pol0_turns.merge_from(&other.pol0_turns);
        self.pol0_sd.merge_from(&other.pol0_sd);
        self.pol0_dead_ends.merge_from(&other.pol0_dead_ends);
        self.pol0_voids.merge_from(&other.pol0_voids);
        if other.sym_by_deal.len() > self.sym_by_deal.len() {
            self.sym_by_deal.resize(other.sym_by_deal.len(), None);
        }
        for (dst, src) in self.sym_by_deal.iter_mut().zip(&other.sym_by_deal) {
            if dst.is_none() && src.is_some() {
                *dst = *src;
            }
        }
        if other.pol0_by_deal.len() > self.pol0_by_deal.len() {
            self.pol0_by_deal.resize(other.pol0_by_deal.len(), None);
        }
        for (dst, src) in self.pol0_by_deal.iter_mut().zip(&other.pol0_by_deal) {
            if dst.is_none() && src.is_some() {
                *dst = *src;
            }
        }
    }
}

fn block_pair_corr(a: &RunningMoments, b: &RunningMoments, sum_ab: f64) -> Option<f64> {
    let n = a.count.min(b.count);
    if n < 3 {
        return None;
    }
    let nf = n as f64;
    let va = a.sample_variance()?;
    let vb = b.sample_variance()?;
    if va <= 1e-10 || vb <= 1e-10 {
        return None;
    }
    let cov = (sum_ab - (a.sum * b.sum) / nf) / (nf - 1.0);
    Some((cov / (va * vb).sqrt()).clamp(-0.95, 0.95))
}

/// Compact per-cell uncertainty summary returned alongside `V7LabRow` so the
/// Bayesian posterior has exact per-match sample counts, empirical SEs, score-margin
/// auxiliary moments, and paired-CRN `pol0`/deal records.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CellUncertaintySummary {
    pub key: String,
    pub players: usize,
    pub target: i16,
    pub games_per_match: usize,
    #[serde(default)]
    pub sym_games: usize,
    #[serde(default)]
    pub ec_games: usize,
    #[serde(default)]
    pub cp_games: usize,
    #[serde(default)]
    pub pol0_games: usize,
    pub ec_block_count: usize,
    pub ec_gap_se: Option<f64>,
    pub cp_block_count: usize,
    pub cp_gap_se: Option<f64>,
    #[serde(default)]
    pub ec_margin_mean: Option<f64>,
    #[serde(default)]
    pub ec_margin_se: Option<f64>,
    #[serde(default)]
    pub ec_gap_margin_corr: Option<f64>,
    #[serde(default)]
    pub cp_margin_mean: Option<f64>,
    #[serde(default)]
    pub cp_margin_se: Option<f64>,
    #[serde(default)]
    pub cp_gap_margin_corr: Option<f64>,
    #[serde(default)]
    pub pol0_means: Option<[f64; 4]>,
    #[serde(default)]
    pub sym_by_deal: Vec<Option<[f32; 4]>>,
    #[serde(default)]
    pub pol0_by_deal: Vec<Option<[f32; 4]>>,
    pub turns_se: Option<f64>,
    pub late_lc_se: Option<f64>,
    pub close_2nd_se: Option<f64>,
    pub ru_margin_se: Option<f64>,
    pub kl_se: Option<f64>,
    pub q_spread_se: Option<f64>,
    pub dead_ends_se: Option<f64>,
    pub voids_se: Option<f64>,
    // Exact binomial/Poisson counts for Beta/Gamma conjugate posterior shrinkage
    pub sd_count: u32,
    pub draw_count: u32,
    #[serde(default)]
    pub sd_or_draw_count: Option<u32>,
    pub vvl_tot: u64,
    pub ded_tot: u64,
    pub mv_tot: u64,
    pub unclamp_tot: u64,
    pub scoring_turn_tot: u64,
    pub pturn_tot: u64,
    pub max_fizzle_num: u64,
    pub max_fizzle_den: u64,
}

impl CellUncertaintySummary {
    fn from_cell(key: String, acc: &RawCellAccumulator, var: &CellVarStats) -> Self {
        let mut max_fz = -1.0f64;
        let mut max_fz_num = 0u64;
        let mut max_fz_den = 0u64;
        for i in 0..16 {
            let num = acc.sym.forced_pwr_fizzle_totals[i];
            let den = acc.sym.pwr_totals[i] + num;
            if den >= 10 {
                let rate = (num as f64) / (den as f64);
                if rate > max_fz {
                    max_fz = rate;
                    max_fz_num = num;
                    max_fz_den = den;
                }
            }
        }
        let pol0_means = if var.pol0_turns.count > 0 {
            let n = var.pol0_turns.count as f64;
            Some([
                var.pol0_turns.sum / n,
                var.pol0_sd.sum / n,
                var.pol0_dead_ends.sum / n,
                var.pol0_voids.sum / n,
            ])
        } else {
            None
        };
        Self {
            key,
            players: acc.players,
            target: acc.target,
            games_per_match: acc.effective_games(),
            sym_games: acc.sym_games(),
            ec_games: acc.ec_games(),
            cp_games: acc.cp_games(),
            pol0_games: var.pol0_turns.count,
            ec_block_count: var.ec_gap_blocks.count,
            ec_gap_se: var.ec_gap_blocks.se(),
            cp_block_count: var.cp_gap_blocks.count,
            cp_gap_se: var.cp_gap_blocks.se(),
            ec_margin_mean: (var.ec_margin_blocks.count > 0)
                .then(|| var.ec_margin_blocks.sum / (var.ec_margin_blocks.count as f64)),
            ec_margin_se: var.ec_margin_blocks.se(),
            ec_gap_margin_corr: block_pair_corr(
                &var.ec_gap_blocks,
                &var.ec_margin_blocks,
                var.ec_gap_margin_sum,
            ),
            cp_margin_mean: (var.cp_margin_blocks.count > 0)
                .then(|| var.cp_margin_blocks.sum / (var.cp_margin_blocks.count as f64)),
            cp_margin_se: var.cp_margin_blocks.se(),
            cp_gap_margin_corr: block_pair_corr(
                &var.cp_gap_blocks,
                &var.cp_margin_blocks,
                var.cp_gap_margin_sum,
            ),
            pol0_means,
            sym_by_deal: var.sym_by_deal.clone(),
            pol0_by_deal: var.pol0_by_deal.clone(),
            turns_se: var.sym_turns.se(),
            late_lc_se: var.sym_late_lc.se(),
            close_2nd_se: var.sym_close_2nd.se(),
            ru_margin_se: var.sym_ru_margin.se(),
            kl_se: var.sym_kl.se(),
            q_spread_se: var.sym_q_spread.se(),
            dead_ends_se: var.sym_dead_ends.se(),
            voids_se: var.sym_voids.se(),
            sd_count: acc.sym.sd_sum.round() as u32,
            draw_count: acc.sym.draw_sum.round() as u32,
            sd_or_draw_count: if (acc.sym.sd_sum == 0.0 && acc.sym.draw_sum == 0.0)
                || acc.sym.sd_or_draw_sum + 0.5 >= acc.sym.sd_sum.max(acc.sym.draw_sum)
            {
                Some(acc.sym.sd_or_draw_sum.round() as u32)
            } else {
                None
            },
            vvl_tot: acc.sym.vvl_tot,
            ded_tot: acc.sym.ded_tot,
            mv_tot: acc.sym.mv_tot,
            unclamp_tot: acc.sym.unclamp_tot,
            scoring_turn_tot: acc.sym.scoring_turn_tot,
            pturn_tot: acc.sym.pturn_tot,
            max_fizzle_num: max_fz_num,
            max_fizzle_den: max_fz_den,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BayesCellState {
    id: String,
    label: String,
    axes: V7Axes,
    acc: RawCellAccumulator,
    var: CellVarStats,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct BayesWorkerState {
    #[serde(default)]
    checkpoint_hash: String,
    last_batch_id: u64,
    total_games_run: u64,
    total_leaves_run: u64,
    cells: BTreeMap<String, BayesCellState>,
}

/// Computes a deterministic 64-bit FNV-1a fingerprint over `FastNet` weights so a sweep state
/// directory can NEVER silently mix games generated by two different neural checkpoints!
fn fast_net_fingerprint(net: &FastNet) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |xs: &[f32]| {
        for &v in xs {
            for b in v.to_bits().to_le_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        }
    };
    feed(&net.rule_fc.w_t);
    feed(&net.rule_fc.b);
    feed(&net.in_fc.w_t);
    feed(&net.val_fc2.w_t);
    feed(&net.act_out.w_t);
    format!("{h:016x}")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WalEntry {
    batch_id: u64,
    games_run: usize,
    leaves_run: u64,
    updated_cells: Vec<(String, BayesCellState)>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BayesTaskInput {
    pub id: String,
    pub label: String,
    pub axes: V7Axes,
    pub players: usize,
    pub target: i16,
    /// Target total `games_per_match` for this cell, OR incremental games to add if `target_n` is absent.
    #[serde(default)]
    pub add_games: usize,
    #[serde(default)]
    pub target_n: Option<usize>,
    /// Optional decoupled per-match targets (enables Sym-first micro-scouting & Neyman tapering).
    #[serde(default)]
    pub target_n_sym: Option<usize>,
    #[serde(default)]
    pub target_n_ec: Option<usize>,
    #[serde(default)]
    pub target_n_cp: Option<usize>,
    #[serde(default)]
    pub target_n_pol0: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum WorkerRequest {
    Status,
    Batch {
        batch_id: u64,
        tasks: Vec<BayesTaskInput>,
    },
    Shutdown,
}

#[derive(Debug, Clone, Serialize)]
pub struct CellOutput {
    pub cell_key: String,
    pub row: V7LabRow,
    pub uncertainty: CellUncertaintySummary,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkerResponse {
    pub ok: bool,
    pub batch_id: u64,
    pub wall_sec: f64,
    pub games_run: usize,
    pub leaves_run: u64,
    pub games_per_sec: f64,
    pub evals_per_sec: f64,
    pub avg_batch_size: f64,
    pub total_games_run: u64,
    pub total_leaves_run: u64,
    pub cells: Vec<CellOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Contiguous non-overlapping active GPU busy interval sample for rolling steady-state telemetry.
struct BatchRateSample {
    dt_sec: f64,
    games: u64,
    leaves: u64,
    dispatches: u64,
}

/// Active-GPU-interval rolling throughput tracker:
/// - Tracks only real active GPU busy intervals (`active_gpu_batches > 0`), never idle sleeps
/// - Automatically resets stale history after an idle pause >= 30s (e.g. Sweep Designer edit)
/// - Ignores 0-game empty batches so no-op batches never zero out or dilute live rates
/// - Averages across `>= 2` batches and `>= 30s` to eliminate pipelined straggler sawtooth spikes.
#[derive(Default)]
struct RollingRateTracker {
    active_gpu_batches: usize,
    busy_window_start: Option<Instant>,
    last_idle_at: Option<Instant>,
    rate_window: VecDeque<BatchRateSample>,
}

impl RollingRateTracker {
    fn on_submit(&mut self, now: Instant, has_gpu_work: bool) {
        if !has_gpu_work {
            return;
        }
        if self.active_gpu_batches == 0 {
            if self
                .last_idle_at
                .is_some_and(|t| now.duration_since(t).as_secs_f64() >= 30.0)
            {
                self.rate_window.clear();
            }
            self.busy_window_start = Some(now);
        }
        self.active_gpu_batches += 1;
    }

    fn on_finish(
        &mut self,
        now: Instant,
        started_at: Instant,
        had_gpu_work: bool,
        games: u64,
        leaves: u64,
        dispatches: u64,
    ) -> (f64, f64, f64, f64, f64) {
        if !had_gpu_work {
            let wall_sec = now.duration_since(started_at).as_secs_f64();
            let (win_dt, gps, eps, avg_b) = self.current_rates();
            return (wall_sec, win_dt, gps, eps, avg_b);
        }
        let window_start = self.busy_window_start.unwrap_or(started_at);
        let wall_sec = now.duration_since(window_start).as_secs_f64();
        self.active_gpu_batches = self.active_gpu_batches.saturating_sub(1);
        if self.active_gpu_batches > 0 {
            self.busy_window_start = Some(now);
        } else {
            self.busy_window_start = None;
            self.last_idle_at = Some(now);
        }

        self.rate_window.push_back(BatchRateSample {
            dt_sec: wall_sec,
            games,
            leaves,
            dispatches,
        });
        while self.rate_window.len() > 2 {
            let total_dt: f64 = self.rate_window.iter().map(|s| s.dt_sec).sum();
            let front_dt = self.rate_window.front().map_or(0.0, |s| s.dt_sec);
            if total_dt - front_dt >= 30.0 {
                let _ = self.rate_window.pop_front();
            } else {
                break;
            }
        }
        let (win_dt, gps, eps, avg_b) = self.current_rates();
        (wall_sec, win_dt, gps, eps, avg_b)
    }

    fn current_rates(&self) -> (f64, f64, f64, f64) {
        if self.rate_window.is_empty() {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let win_dt: f64 = self.rate_window.iter().map(|s| s.dt_sec).sum();
        let win_games: u64 = self.rate_window.iter().map(|s| s.games).sum();
        let win_leaves: u64 = self.rate_window.iter().map(|s| s.leaves).sum();
        let win_dispatches: u64 = self.rate_window.iter().map(|s| s.dispatches).sum();
        let gps = (win_games as f64) / win_dt.max(1e-6);
        let eps = (win_leaves as f64) / win_dt.max(1e-6);
        let avg_b = (win_leaves as f64) / (win_dispatches.max(1) as f64);
        (win_dt, gps, eps, avg_b)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BayesMatchKind {
    Sym,
    Ec,
    Cp,
    Mix,
    PolProxy,
}

impl BayesMatchKind {
    const fn label(self) -> &'static str {
        match self {
            Self::Sym => "crn-sym",
            Self::Ec => "crn-ec",
            Self::Cp => "crn-cp",
            Self::Mix => "crn-mix",
            Self::PolProxy => "crn-pol0",
        }
    }
}

struct BayesGameJob {
    cell_key: String,
    spec_idx: usize,
    players: usize,
    target: i16,
    kind: BayesMatchKind,
    game_idx: usize,
    deal_idx: usize,
    is_move_first: bool,
}

struct OwnedStreamJob {
    ruleset: RulesetConfig,
    players: usize,
    target: i16,
    game_idx: usize,
    deal_idx: usize,
    kind: BayesMatchKind,
    deck: Option<Arc<[CardDef]>>,
    agents: Vec<AsyncSeatAgent>,
}

pub struct PendingBayesBatch {
    batch_id: u64,
    started_at: Instant,
    leaves_before: u64,
    dispatches_before: u64,
    touched_keys: Vec<String>,
    sorted_jobs: Vec<BayesGameJob>,
    handle: Option<BatchHandle<SingleGameStats>>,
}

fn truncate_wal(wal_path: &Path) {
    if wal_path.exists() {
        let f = OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(wal_path)
            .expect("truncate bayes wal");
        f.sync_data().expect("fsync truncated bayes wal");
    }
}

/// Typed canonical semantic key (`semantic_cell_key(&axes, players, target)`) used to merge
/// duplicate legacy WAL cell entries instead of silently overwriting or splitting games.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CanonicalCellKey(String);

impl CanonicalCellKey {
    fn from_cell(cell: &BayesCellState) -> Self {
        Self(crate::bayes_surrogate::semantic_cell_key(
            &cell.axes,
            cell.acc.players,
            cell.acc.target,
        ))
    }
}

fn cell_total_games_rank(cell: &BayesCellState) -> (usize, usize) {
    (
        cell.acc.sym.games
            + cell.acc.ec.as_ref().map_or(0, |e| e.games)
            + cell.acc.cp.as_ref().map_or(0, |c| c.games),
        cell.var.pol0_by_deal.len(),
    )
}

fn backfill_legacy_sd_or_draw(state: &mut BayesWorkerState) -> usize {
    let mut fixed = 0usize;
    for cell in state.cells.values_mut() {
        let sym = &mut cell.acc.sym;
        let min_union = sym.sd_sum.max(sym.draw_sum);
        if min_union > 0.0 && sym.sd_or_draw_sum + 0.5 < min_union {
            sym.sd_or_draw_sum = (sym.sd_sum + sym.draw_sum).min(sym.games as f32);
            fixed += 1;
        }
    }
    fixed
}

fn deduplicate_canonical_cells(state: &mut BayesWorkerState) -> usize {
    // Keep the richer duplicate rather than summing overlapping CRN deal prefixes (`0..min(n1, n2)`),
    // which would otherwise double-count identical deterministic CRN games as independent samples.
    let mut by_canonical: HashMap<CanonicalCellKey, String> =
        HashMap::with_capacity(state.cells.len());
    let mut drop_keys: Vec<String> = Vec::new();
    for (key, cell) in &state.cells {
        let ck = CanonicalCellKey::from_cell(cell);
        if let Some(prev_key) = by_canonical.get(&ck) {
            let prev_rank = state
                .cells
                .get(prev_key)
                .map_or((0, 0), cell_total_games_rank);
            if cell_total_games_rank(cell) > prev_rank {
                drop_keys.push(prev_key.clone());
                by_canonical.insert(ck, key.clone());
            } else {
                drop_keys.push(key.clone());
            }
        } else {
            by_canonical.insert(ck, key.clone());
        }
    }
    let dropped = drop_keys.len();
    for k in drop_keys {
        let _ = state.cells.remove(&k);
    }
    dropped
}

fn load_worker_state(
    sidecar_path: &Path,
    wal_path: &Path,
    compact_replayed_wal: bool,
) -> BayesWorkerState {
    let mut state: BayesWorkerState =
        if sidecar_path.exists() && std::fs::metadata(sidecar_path).is_ok_and(|m| m.len() > 0) {
            let file = File::open(sidecar_path).expect("open bayes sidecar");
            let reader = std::io::BufReader::with_capacity(1 << 20, file);
            serde_json::from_reader(reader).expect("parse bayes sidecar")
        } else {
            BayesWorkerState::default()
        };

    if wal_path.exists() {
        let raw_wal = std::fs::read_to_string(wal_path).expect("read bayes wal");
        let lines: Vec<&str> = raw_wal.split('\n').collect();
        let last_non_empty = lines.iter().rposition(|l| !l.trim().is_empty());
        let mut replayed = 0usize;
        let mut valid_byte_end = 0usize;
        let mut cur_offset = 0usize;
        let mut truncated_tail = false;
        for (line_idx, raw_line) in lines.iter().enumerate() {
            let line_bytes = raw_line.len() + usize::from(line_idx + 1 < lines.len());
            let trimmed = raw_line.trim();
            if trimmed.is_empty() {
                cur_offset += line_bytes;
                valid_byte_end = cur_offset;
                continue;
            }
            match serde_json::from_str::<WalEntry>(trimmed) {
                Ok(entry) => {
                    if entry.batch_id > state.last_batch_id {
                        state.last_batch_id = entry.batch_id;
                        state.total_games_run += entry.games_run as u64;
                        state.total_leaves_run += entry.leaves_run;
                        for (k, cell) in entry.updated_cells {
                            state.cells.insert(k, cell);
                        }
                        replayed += 1;
                    }
                    cur_offset += line_bytes;
                    valid_byte_end = cur_offset;
                }
                Err(e) if Some(line_idx) == last_non_empty => {
                    eprintln!(
                        "[bayes-worker] WARNING: recovering torn trailing WAL line {} in {} ({e}); truncating to byte {valid_byte_end}",
                        line_idx + 1,
                        wal_path.display(),
                    );
                    truncated_tail = true;
                    break;
                }
                Err(e) => {
                    panic!(
                        "failed to parse bayes WAL {} line {} (stale v9 schema or corrupt mid-file WAL): {e}",
                        wal_path.display(),
                        line_idx + 1
                    );
                }
            }
        }
        if truncated_tail && compact_replayed_wal
            && let Ok(f) = OpenOptions::new().write(true).open(wal_path)
        {
            let _ = f.set_len(valid_byte_end as u64);
            let _ = f.sync_data();
        }
        if replayed > 0 && compact_replayed_wal {
            let dropped_dups = deduplicate_canonical_cells(&mut state);
            if dropped_dups > 0 {
                eprintln!(
                    "[bayes-worker] deduplicated {dropped_dups} duplicate legacy cell keys (kept richer CRN prefix)"
                );
            }
            let backfilled = backfill_legacy_sd_or_draw(&mut state);
            if backfilled > 0 {
                eprintln!(
                    "[bayes-worker] backfilled sd_or_draw_sum on {backfilled} legacy sidecar/WAL cells"
                );
            }
            eprintln!(
                "[bayes-worker] replayed {replayed} WAL batches (now at batch_id={}, {} cells)",
                state.last_batch_id,
                state.cells.len()
            );
            for cell in state.cells.values_mut() {
                cell.acc.prune_empty_accumulators();
            }
            if atomic_write_compact_json(sidecar_path, &state) {
                truncate_wal(wal_path);
            }
        } else {
            for cell in state.cells.values_mut() {
                cell.acc.prune_empty_accumulators();
            }
            let _ = deduplicate_canonical_cells(&mut state);
            let _ = backfill_legacy_sd_or_draw(&mut state);
        }
    } else {
        for cell in state.cells.values_mut() {
            cell.acc.prune_empty_accumulators();
        }
        let _ = deduplicate_canonical_cells(&mut state);
        let _ = backfill_legacy_sd_or_draw(&mut state);
    }
    state
}

fn atomic_write_compact_json<T: Serialize>(path: &Path, val: &T) -> bool {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    let Ok(file) = File::create(&tmp) else {
        return false;
    };
    let mut writer = std::io::BufWriter::with_capacity(1 << 20, file);
    if serde_json::to_writer(&mut writer, val).is_ok()
        && writer.flush().is_ok()
        && writer.get_ref().sync_all().is_ok()
        && std::fs::rename(&tmp, path).is_ok()
    {
        if let Some(parent) = path.parent()
            && let Ok(dir) = File::open(parent)
        {
            let _ = dir.sync_all();
        }
        true
    } else {
        let _ = std::fs::remove_file(&tmp);
        false
    }
}

fn append_wal_entry(wal_path: &Path, entry: &WalEntry) {
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(wal_path)
        .expect("open bayes wal for append");
    let line = serde_json::to_string(entry).expect("serialize wal entry");
    writeln!(f, "{line}").expect("write wal line");
    f.sync_data().expect("fsync bayes wal");
}

fn build_cell_output(wave: u8, cell_key: &str, cell: &BayesCellState) -> Option<CellOutput> {
    if cell.acc.sym.games == 0 {
        return None;
    }
    let n_done = cell.acc.effective_games();
    let r_sym = cell.acc.sym.finalize();
    let r_ec = cell
        .acc
        .ec
        .as_ref()
        .filter(|a| a.games > 0)
        .map(ArenaMatchAccumulator::finalize);
    let r_cp = cell
        .acc
        .cp
        .as_ref()
        .filter(|a| a.games > 0)
        .map(ArenaMatchAccumulator::finalize);
    let r_mix = cell
        .acc
        .mix
        .as_ref()
        .filter(|a| a.games > 0)
        .map(ArenaMatchAccumulator::finalize);
    let row = build_v7_lab_row(
        wave,
        &cell.id,
        &cell.label,
        &cell.axes,
        cell.acc.players,
        cell.acc.target,
        n_done,
        r_sym,
        r_ec.as_ref(),
        r_cp.as_ref(),
        r_mix.as_ref(),
    );
    let uncertainty = CellUncertaintySummary::from_cell(cell_key.to_string(), &cell.acc, &cell.var);
    Some(CellOutput {
        cell_key: cell_key.to_string(),
        row,
        uncertainty,
    })
}

/// Read-only inspection of persisted WAL cells (for dry-runs & parity benchmarks without touching Metal or WAL).
#[must_use]
pub fn load_persisted_cells_readonly(
    state_dir: &Path,
    wave: u8,
) -> (u64, u64, u64, Vec<CellOutput>) {
    let sidecar_path = state_dir.join("bayes-cells.json");
    let wal_path = state_dir.join("bayes-wal.jsonl");
    let state = load_worker_state(&sidecar_path, &wal_path, false);
    let cells: Vec<CellOutput> = state
        .cells
        .iter()
        .filter_map(|(k, c)| build_cell_output(wave, k, c))
        .collect();
    (
        state.last_batch_id,
        state.total_games_run,
        state.total_leaves_run,
        cells,
    )
}

/// Persistent in-process Metal GPU batch engine shared by both `bayes-worker` (JSON IPC)
/// and `bayes-explore` (native zero-IPC Rust Bayesian Explorer).
pub struct BayesWorkerEngine {
    state: BayesWorkerState,
    _lock_file: File,
    sidecar_path: std::path::PathBuf,
    wal_path: std::path::PathBuf,
    wave: u8,
    max_submitted_batch_id: u64,
    /// CRITICAL drop order: `pool` MUST be declared BEFORE `server` so Rust drops & joins
    /// all streaming worker threads while `GpuEvalServer` is still alive!
    pool: GpuStreamingPool<OwnedStreamJob, SingleGameStats>,
    server: GpuEvalServer,
    warm_sec: f64,
    club_sym: AsyncSeatAgent,
    exp0: AsyncSeatAgent,
    clb0: AsyncSeatAgent,
    pol0: AsyncSeatAgent,
    crn_decks: HashMap<(usize, usize), Arc<[CardDef]>>,
    in_flight_cells: std::collections::HashSet<String>,
    last_leaves_snapshot: u64,
    last_tokens_snapshot: u64,
    last_dispatches_snapshot: u64,
    last_gpu_us_snapshot: u64,
    last_wait_us_snapshot: u64,
    last_pack_us_snapshot: u64,
    last_telemetry_at: Instant,
    rate_tracker: RollingRateTracker,
}

impl BayesWorkerEngine {
    pub fn new(
        net: &FastNet,
        state_dir: &Path,
        wave: u8,
        workers: usize,
        fibers_per_bank: usize,
    ) -> Self {
        std::fs::create_dir_all(state_dir).expect("create bayes state dir");
        let lock_path = state_dir.join(".explorer.lock");
        let lock_file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .expect("open bayes state lockfile");
        lock_file.try_lock().unwrap_or_else(|e| {
            panic!(
                "another explorer process holds exclusive lock on {} ({e})",
                lock_path.display()
            )
        });
        let sidecar_path = state_dir.join("bayes-cells.json");
        let wal_path = state_dir.join("bayes-wal.jsonl");
        let mut state = load_worker_state(&sidecar_path, &wal_path, true);
        let cur_hash = fast_net_fingerprint(net);
        if state.cells.is_empty() {
            state.checkpoint_hash = cur_hash;
        } else {
            assert!(
                state.checkpoint_hash == cur_hash,
                "Refusing to mix checkpoints in {}: persisted checkpoint_hash='{}' != loaded '{}'. Use a fresh --state-dir for a new AlphaZero model!",
                state_dir.display(),
                state.checkpoint_hash,
                cur_hash
            );
        }
        let max_submitted_batch_id = state.last_batch_id;
        eprintln!(
            "[bayes-worker] loaded {} persisted cells (batch_id={}, total_games={}) from {}",
            state.cells.len(),
            state.last_batch_id,
            state.total_games_run,
            state_dir.display()
        );
        let t_warm = Instant::now();
        let server = GpuEvalServer::spawn(net);
        let warm_sec = t_warm.elapsed().as_secs_f64();
        let pool = server.spawn_streaming_pool(
            workers,
            (2 * fibers_per_bank).max(16),
            |job: OwnedStreamJob, eval| async move {
                let label = job.kind.label();
                let collect_full = job.kind == BayesMatchKind::Sym;
                let deal_override = if matches!(job.kind, BayesMatchKind::Sym | BayesMatchKind::PolProxy) {
                    None
                } else {
                    Some(job.deal_idx)
                };
                let mut stats = play_single_arena_game_async_ex(
                    label,
                    &job.agents,
                    &eval,
                    job.target,
                    &job.ruleset,
                    None,
                    job.deck,
                    job.game_idx,
                    deal_override,
                    collect_full,
                )
                .await;
                if job.kind == BayesMatchKind::Mix && job.players == 6 {
                    stats.permute_agents(&[0, 3, 1, 4, 2, 5]);
                }
                stats
            },
        );
        eprintln!(
            "[bayes-worker] {} GpuEvalServer + persistent streaming pool ready in {warm_sec:.2}s (workers={workers}, fibers/worker={})",
            server.backend_label(),
            (2 * fibers_per_bank).max(16)
        );
        Self {
            state,
            _lock_file: lock_file,
            sidecar_path,
            wal_path,
            wave,
            max_submitted_batch_id,
            pool,
            server,
            warm_sec,
            club_sym: AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.05)),
            exp0: AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(112, 1, 0.0)),
            clb0: AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(32, 1, 0.0)),
            pol0: AsyncSeatAgent::AlphaZero(az_mcts_cfg(0, 1, 0.0)),
            crn_decks: HashMap::new(),
            in_flight_cells: std::collections::HashSet::new(),
            last_leaves_snapshot: 0,
            last_tokens_snapshot: 0,
            last_dispatches_snapshot: 0,
            last_gpu_us_snapshot: 0,
            last_wait_us_snapshot: 0,
            last_pack_us_snapshot: 0,
            last_telemetry_at: Instant::now(),
            rate_tracker: RollingRateTracker::default(),
        }
    }

    #[must_use]
    pub fn ready_response(&self) -> WorkerResponse {
        let cells: Vec<CellOutput> = self
            .state
            .cells
            .iter()
            .filter_map(|(k, c)| build_cell_output(self.wave, k, c))
            .collect();
        WorkerResponse {
            ok: true,
            batch_id: self.state.last_batch_id,
            wall_sec: self.warm_sec,
            games_run: 0,
            leaves_run: 0,
            games_per_sec: 0.0,
            evals_per_sec: 0.0,
            avg_batch_size: 0.0,
            total_games_run: self.state.total_games_run,
            total_leaves_run: self.state.total_leaves_run,
            cells,
            error: None,
        }
    }

    #[must_use]
    pub fn status(&self) -> WorkerResponse {
        let cells: Vec<CellOutput> = self
            .state
            .cells
            .iter()
            .filter_map(|(k, c)| build_cell_output(self.wave, k, c))
            .collect();
        let (_, games_per_sec, evals_per_sec, avg_batch_size) = self.rate_tracker.current_rates();
        WorkerResponse {
            ok: true,
            batch_id: self.state.last_batch_id,
            wall_sec: 0.0,
            games_run: 0,
            leaves_run: 0,
            games_per_sec,
            evals_per_sec,
            avg_batch_size,
            total_games_run: self.state.total_games_run,
            total_leaves_run: self.state.total_leaves_run,
            cells,
            error: None,
        }
    }

    pub fn flush_and_compact(&self) {
        if atomic_write_compact_json(&self.sidecar_path, &self.state) {
            truncate_wal(&self.wal_path);
        }
    }

    pub fn run_batch(&mut self, batch_id: u64, tasks: &[BayesTaskInput]) -> WorkerResponse {
        match self.submit_batch(batch_id, tasks) {
            Ok(pending) => self.finish_batch(pending),
            Err(err_resp) => *err_resp,
        }
    }

    /// Enqueues `tasks` into the persistent GPU fiber pool immediately without blocking,
    /// allowing the caller to overlap Batch `t` and Batch `t+1` with zero tail-drain stalls!
    pub fn submit_batch(
        &mut self,
        batch_id: u64,
        tasks: &[BayesTaskInput],
    ) -> Result<PendingBayesBatch, Box<WorkerResponse>> {
        if batch_id <= self.max_submitted_batch_id {
            return Err(Box::new(WorkerResponse {
                ok: false,
                batch_id,
                wall_sec: 0.0,
                games_run: 0,
                leaves_run: 0,
                games_per_sec: 0.0,
                evals_per_sec: 0.0,
                avg_batch_size: 0.0,
                total_games_run: self.state.total_games_run,
                total_leaves_run: self.state.total_leaves_run,
                cells: Vec::new(),
                error: Some(format!(
                    "batch_id {batch_id} must be strictly greater than max_submitted_batch_id {}",
                    self.max_submitted_batch_id
                )),
            }));
        }
        // Phase 1: Pure validation BEFORE mutating `self.state.cells` — enforces in-flight cell
        // locking and block alignment so concurrent overlapping batches can NEVER corrupt a cell!
        let mut seen_cell_keys: std::collections::HashSet<String> =
            std::collections::HashSet::with_capacity(tasks.len());
        let mut validated: Vec<(String, V7Axes, RulesetConfig, usize, usize, usize, usize)> =
            Vec::with_capacity(tasks.len());
        let mut validation_err: Option<String> = None;

        for task in tasks {
            let p = task.players;
            let bsz = block_size_for_players(p);
            let cell_key = asha_cell_key(&task.id, p, task.target);
            if !seen_cell_keys.insert(cell_key.clone()) {
                validation_err = Some(format!(
                    "duplicate cell_key in batch #{batch_id}: {cell_key}"
                ));
                break;
            }
            if self.in_flight_cells.contains(&cell_key) {
                validation_err = Some(format!(
                    "cell_key already in flight in an overlapping batch: {cell_key}"
                ));
                break;
            }
            let existing = self.state.cells.get(&cell_key);
            let cur_sym = existing.map_or(0, |c| c.acc.sym.games);
            let cur_ec = existing.map_or(0, |c| c.acc.ec_games());
            let cur_cp = existing.map_or(0, |c| c.acc.cp_games());
            let cur_pol0 = existing.map_or(0, |c| c.var.pol0_turns.count);
            let cur_comp = existing.map_or(0, |c| c.acc.completed_games());

            let has_decoupled = task.target_n_sym.is_some()
                || task.target_n_ec.is_some()
                || task.target_n_cp.is_some()
                || task.target_n_pol0.is_some();

            let (want_sym, want_ec, want_cp, want_pol0) = if has_decoupled {
                (
                    task.target_n_sym.unwrap_or(cur_sym),
                    task.target_n_ec.unwrap_or(cur_ec),
                    task.target_n_cp.unwrap_or(cur_cp),
                    task.target_n_pol0.unwrap_or(cur_pol0),
                )
            } else {
                let desired_n = match task.target_n {
                    Some(tn) => tn,
                    None => cur_comp + task.add_games,
                };
                (desired_n, desired_n, desired_n, cur_pol0)
            };

            if want_ec > cur_ec && !want_ec.is_multiple_of(bsz) {
                validation_err = Some(format!(
                    "cell {cell_key}: want_ec={want_ec} must be a multiple of block_size({p})={bsz}"
                ));
                break;
            }
            if want_cp > cur_cp && !want_cp.is_multiple_of(bsz) {
                validation_err = Some(format!(
                    "cell {cell_key}: want_cp={want_cp} must be a multiple of block_size({p})={bsz}"
                ));
                break;
            }

            let mut norm_axes = task.axes.clone();
            norm_axes.rules_weight = count_rules_weight(&norm_axes);
            let rs = match try_build_ruleset_from_axes(&norm_axes) {
                Ok(rs) => rs,
                Err(err) => {
                    validation_err = Some(format!("cell {cell_key}: {err}"));
                    break;
                }
            };
            validated.push((cell_key, norm_axes, rs, want_sym, want_ec, want_cp, want_pol0));
        }

        if let Some(err) = validation_err {
            return Err(Box::new(WorkerResponse {
                ok: false,
                batch_id,
                wall_sec: 0.0,
                games_run: 0,
                leaves_run: 0,
                games_per_sec: 0.0,
                evals_per_sec: 0.0,
                avg_batch_size: 0.0,
                total_games_run: self.state.total_games_run,
                total_leaves_run: self.state.total_leaves_run,
                cells: Vec::new(),
                error: Some(err),
            }));
        }

        // Phase 2: Validation passed — insert missing cells, lock `in_flight_cells`, and build jobs.
        let mut rulesets: Vec<RulesetConfig> = Vec::with_capacity(validated.len());
        let mut touched_keys: Vec<String> = Vec::with_capacity(validated.len());
        let mut jobs: Vec<BayesGameJob> = Vec::new();

        for (ti, (task, (cell_key, norm_axes, rs, want_sym, want_ec, want_cp, want_pol0))) in
            tasks.iter().zip(validated).enumerate()
        {
            let p = task.players;
            let is_move_first = norm_axes.turn_order == "move-first";
            rulesets.push(rs);
            self.in_flight_cells.insert(cell_key.clone());
            let cell = self
                .state
                .cells
                .entry(cell_key.clone())
                .or_insert_with(|| BayesCellState {
                    id: task.id.clone(),
                    label: task.label.clone(),
                    axes: norm_axes,
                    acc: RawCellAccumulator::new(task.id.clone(), p, task.target),
                    var: CellVarStats::default(),
                });

            let dup_len = dup_deal_len_for_players(p);
            for g in cell.acc.sym.games..want_sym {
                jobs.push(BayesGameJob {
                    cell_key: cell_key.clone(),
                    spec_idx: ti,
                    players: p,
                    target: task.target,
                    kind: BayesMatchKind::Sym,
                    game_idx: g,
                    deal_idx: g,
                    is_move_first,
                });
            }
            if p == 2 {
                let ec_done = cell.acc.ec.as_ref().map_or(0, |a| a.games);
                for g in ec_done..want_ec {
                    jobs.push(BayesGameJob {
                        cell_key: cell_key.clone(),
                        spec_idx: ti,
                        players: 2,
                        target: task.target,
                        kind: BayesMatchKind::Ec,
                        game_idx: g,
                        deal_idx: g / dup_len,
                        is_move_first,
                    });
                }
                let cp_done = cell.acc.cp.as_ref().map_or(0, |a| a.games);
                for g in cp_done..want_cp {
                    jobs.push(BayesGameJob {
                        cell_key: cell_key.clone(),
                        spec_idx: ti,
                        players: 2,
                        target: task.target,
                        kind: BayesMatchKind::Cp,
                        game_idx: g,
                        deal_idx: g / dup_len,
                        is_move_first,
                    });
                }
            } else {
                let mix_done = cell.acc.mix.as_ref().map_or(0, |a| a.games);
                let want_mix = want_ec.max(want_cp);
                for g in mix_done..want_mix {
                    jobs.push(BayesGameJob {
                        cell_key: cell_key.clone(),
                        spec_idx: ti,
                        players: p,
                        target: task.target,
                        kind: BayesMatchKind::Mix,
                        game_idx: g,
                        deal_idx: g / dup_len,
                        is_move_first,
                    });
                }
            }
            let pol0_done = cell.var.pol0_turns.count;
            for g in pol0_done..want_pol0 {
                jobs.push(BayesGameJob {
                    cell_key: cell_key.clone(),
                    spec_idx: ti,
                    players: p,
                    target: task.target,
                    kind: BayesMatchKind::PolProxy,
                    game_idx: g,
                    deal_idx: g,
                    is_move_first,
                });
            }
            touched_keys.push(cell_key);
        }

        for job in &jobs {
            self.crn_decks
                .entry((job.players, job.deal_idx))
                .or_insert_with(|| {
                    let seed = format!("crn-{}p-g{}", job.players, job.deal_idx);
                    default_canonical_deck(&seed, DeckGenerationConfig::default())
                        .expect("canonical CRN deck")
                        .0
                });
        }

        // Target-, player-count-, and turn-order-aware LPT scheduling so slowest stragglers start first.
        let est_leaves = |j: &BayesGameJob| -> u32 {
            let sims_per_turn: u32 = match j.kind {
                BayesMatchKind::Ec => 72,
                BayesMatchKind::Mix => match j.players {
                    6 | 3 => 48,
                    4 => 44,
                    _ => 36,
                },
                BayesMatchKind::Sym => 32,
                BayesMatchKind::Cp => 16,
                BayesMatchKind::PolProxy => 1,
            };
            let base_turns = (u32::from(j.target.max(6) as u16) * 2) + (j.players as u32 * 3);
            let turn_order_mult = if j.is_move_first { 118 } else { 100 };
            sims_per_turn * (base_turns * turn_order_mult / 100)
        };
        // Coarse-bucket LPT scheduling grouped by `spec_idx`: starts slowest stragglers first
        // while keeping same-ruleset games clustered together so Metal FiLM `u_rules` shrinks ~5x!
        let mut order: Vec<usize> = (0..jobs.len()).collect();
        order.sort_by(|&ia, &ib| {
            let a = &jobs[ia];
            let b = &jobs[ib];
            (est_leaves(b) / 512)
                .cmp(&(est_leaves(a) / 512))
                .then(a.spec_idx.cmp(&b.spec_idx))
                .then(b.players.cmp(&a.players))
                .then(a.game_idx.cmp(&b.game_idx))
        });
        let sorted_jobs: Vec<BayesGameJob> = {
            let mut opt_jobs: Vec<Option<BayesGameJob>> = jobs.into_iter().map(Some).collect();
            order
                .into_iter()
                .filter_map(|i| opt_jobs[i].take())
                .collect()
        };

        let club_sym = self.club_sym;
        let exp0 = self.exp0;
        let clb0 = self.clb0;
        let pol0 = self.pol0;
        let owned_jobs: Vec<OwnedStreamJob> = sorted_jobs
            .iter()
            .map(|job| {
                let p = job.players;
                let agents: Vec<AsyncSeatAgent> = match job.kind {
                    BayesMatchKind::Sym => vec![club_sym; p],
                    BayesMatchKind::Ec => vec![exp0, clb0],
                    BayesMatchKind::Cp => vec![clb0, pol0],
                    BayesMatchKind::Mix => match p {
                        3 => vec![exp0, clb0, pol0],
                        4 => vec![exp0, clb0, clb0, pol0],
                        5 => vec![exp0, clb0, clb0, pol0, pol0],
                        _ => vec![exp0, clb0, pol0, exp0, clb0, pol0],
                    },
                    BayesMatchKind::PolProxy => vec![pol0; p],
                };
                OwnedStreamJob {
                    ruleset: rulesets[job.spec_idx].clone(),
                    players: p,
                    target: job.target,
                    game_idx: job.game_idx,
                    deal_idx: job.deal_idx,
                    kind: job.kind,
                    deck: self.crn_decks.get(&(p, job.deal_idx)).cloned(),
                    agents,
                }
            })
            .collect();

        self.max_submitted_batch_id = batch_id;
        let now_submit = Instant::now();
        let has_gpu_work = !owned_jobs.is_empty();
        self.rate_tracker.on_submit(now_submit, has_gpu_work);
        let gs_before = self.server.stats();
        let handle = if has_gpu_work {
            Some(self.pool.submit_batch(owned_jobs))
        } else {
            None
        };

        Ok(PendingBayesBatch {
            batch_id,
            started_at: now_submit,
            leaves_before: gs_before.total_leaves,
            dispatches_before: gs_before.total_dispatches,
            touched_keys,
            sorted_jobs,
            handle,
        })
    }

    pub fn finish_batch(&mut self, pending: PendingBayesBatch) -> WorkerResponse {
        let PendingBayesBatch {
            batch_id,
            started_at,
            leaves_before,
            dispatches_before,
            mut touched_keys,
            sorted_jobs,
            handle,
        } = pending;

        let had_gpu_work = handle.is_some();
        let results: Vec<SingleGameStats> = match handle {
            Some(h) => h.join(),
            None => Vec::new(),
        };

        let mut pairs: Vec<(BayesGameJob, SingleGameStats)> =
            sorted_jobs.into_iter().zip(results).collect();
        pairs.sort_by(|(a, _), (b, _)| {
            a.cell_key
                .cmp(&b.cell_key)
                .then((a.kind as u8).cmp(&(b.kind as u8)))
                .then(a.game_idx.cmp(&b.game_idx))
        });

        let games_run = pairs.len();
        for (job, res) in &pairs {
            let cell = self
                .state
                .cells
                .get_mut(&job.cell_key)
                .expect("cell exists in state");
            match job.kind {
                BayesMatchKind::Sym => {
                    cell.acc.sym.push(res);
                    cell.var.push_sym(job.deal_idx, res);
                }
                BayesMatchKind::Ec => {
                    cell.acc.ec_mut().push(res);
                    cell.var.push_ec_2p(res);
                }
                BayesMatchKind::Cp => {
                    cell.acc.cp_mut().push(res);
                    cell.var.push_cp_2p(res);
                }
                BayesMatchKind::Mix => {
                    cell.acc.mix_mut().push(res);
                    cell.var.push_mix(job.players, res);
                }
                BayesMatchKind::PolProxy => {
                    cell.var.push_pol0(job.deal_idx, res);
                }
            }
        }

        // Release in-flight cell locks for every key belonging to this completed batch
        for k in &touched_keys {
            self.in_flight_cells.remove(k);
        }

        let now = Instant::now();
        let gs_now = self.server.stats();
        let leaves_delta = gs_now.total_leaves.saturating_sub(self.last_leaves_snapshot);
        let tokens_delta = gs_now.total_tokens.saturating_sub(self.last_tokens_snapshot);
        let dispatches_delta = gs_now
            .total_dispatches
            .saturating_sub(self.last_dispatches_snapshot);
        let gpu_us_delta = gs_now.total_gpu_us.saturating_sub(self.last_gpu_us_snapshot);
        let wait_us_delta = gs_now
            .total_wait_us
            .saturating_sub(self.last_wait_us_snapshot);
        let pack_us_delta = gs_now
            .total_pack_us
            .saturating_sub(self.last_pack_us_snapshot);
        let dt_us = now
            .saturating_duration_since(self.last_telemetry_at)
            .as_micros()
            .max(1) as f64;
        self.last_leaves_snapshot = gs_now.total_leaves;
        self.last_tokens_snapshot = gs_now.total_tokens;
        self.last_dispatches_snapshot = gs_now.total_dispatches;
        self.last_gpu_us_snapshot = gs_now.total_gpu_us;
        self.last_wait_us_snapshot = gs_now.total_wait_us;
        self.last_pack_us_snapshot = gs_now.total_pack_us;
        self.last_telemetry_at = now;
        let gpu_pct = 100.0 * (gpu_us_delta as f64) / dt_us;
        let wait_pct = 100.0 * (wait_us_delta as f64) / dt_us;
        let pack_pct = 100.0 * (pack_us_delta as f64) / dt_us;
        let avg_k = (tokens_delta as f64) / (leaves_delta.max(1) as f64);

        let _ = (leaves_before, dispatches_before);
        let leaves_run = leaves_delta;
        let (wall_sec, win_dt, games_per_sec, evals_per_sec, avg_batch_size) =
            self.rate_tracker.on_finish(
                now,
                started_at,
                had_gpu_work,
                games_run as u64,
                leaves_delta,
                dispatches_delta,
            );

        self.state.last_batch_id = batch_id.max(self.state.last_batch_id);
        self.state.total_games_run += games_run as u64;
        self.state.total_leaves_run += leaves_run;

        touched_keys.sort();
        touched_keys.dedup();
        let updated_cells: Vec<(String, BayesCellState)> = touched_keys
            .iter()
            .filter_map(|k| self.state.cells.get(k).map(|c| (k.clone(), c.clone())))
            .collect();
        append_wal_entry(
            &self.wal_path,
            &WalEntry {
                batch_id,
                games_run,
                leaves_run,
                updated_cells,
            },
        );
        if batch_id.is_multiple_of(50) || games_run == 0 {
            self.flush_and_compact();
        }

        eprintln!(
            "[bayes-worker] batch #{batch_id}: +{games_run} games in {wall_sec:.1}s | rolling({win_dt:.1}s): {games_per_sec:.1} g/s | {evals_per_sec:.0} evals/s | avg B={avg_batch_size:.1} avgK={avg_k:.1} (gpu={gpu_pct:.0}% wait={wait_pct:.0}% pack={pack_pct:.0}%)",
        );

        let out_cells: Vec<CellOutput> = touched_keys
            .iter()
            .filter_map(|k| {
                self.state
                    .cells
                    .get(k)
                    .and_then(|c| build_cell_output(self.wave, k, c))
            })
            .collect();

        WorkerResponse {
            ok: true,
            batch_id,
            wall_sec,
            games_run,
            leaves_run,
            games_per_sec,
            evals_per_sec,
            avg_batch_size,
            total_games_run: self.state.total_games_run,
            total_leaves_run: self.state.total_leaves_run,
            cells: out_cells,
            error: None,
        }
    }
}

/// Persistent Metal GPU batch worker for the Streaming Rate-Shrunk Bayesian Explorer.
/// Warms up `GpuEvalServer` ONCE (~26s), then serves continuous micro-batches over
/// line-delimited JSON stdin/stdout with duplicate-deal skill pairing and crash-safe WAL persistence.
pub fn run_bayes_worker(
    net: &FastNet,
    state_dir: &Path,
    wave: u8,
    workers: usize,
    fibers_per_bank: usize,
) {
    let mut engine = BayesWorkerEngine::new(net, state_dir, wave, workers, fibers_per_bank);
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();

    let ready_resp = engine.ready_response();
    writeln!(
        stdout,
        "{}",
        serde_json::to_string(&ready_resp).expect("serialize ready resp")
    )
    .expect("write ready resp");
    stdout.flush().expect("flush ready resp");

    for line_res in stdin.lock().lines() {
        let Ok(line) = line_res else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: WorkerRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let st = engine.status();
                let err_resp = WorkerResponse {
                    ok: false,
                    batch_id: st.batch_id,
                    wall_sec: 0.0,
                    games_run: 0,
                    leaves_run: 0,
                    games_per_sec: 0.0,
                    evals_per_sec: 0.0,
                    avg_batch_size: 0.0,
                    total_games_run: st.total_games_run,
                    total_leaves_run: st.total_leaves_run,
                    cells: Vec::new(),
                    error: Some(format!("invalid request JSON: {e}")),
                };
                writeln!(
                    stdout,
                    "{}",
                    serde_json::to_string(&err_resp).expect("serialize err resp")
                )
                .expect("write err resp");
                stdout.flush().expect("flush err resp");
                continue;
            }
        };

        match req {
            WorkerRequest::Shutdown => {
                engine.flush_and_compact();
                let st = engine.status();
                let resp = WorkerResponse {
                    ok: true,
                    batch_id: st.batch_id,
                    wall_sec: 0.0,
                    games_run: 0,
                    leaves_run: 0,
                    games_per_sec: 0.0,
                    evals_per_sec: 0.0,
                    avg_batch_size: 0.0,
                    total_games_run: st.total_games_run,
                    total_leaves_run: st.total_leaves_run,
                    cells: Vec::new(),
                    error: None,
                };
                writeln!(
                    stdout,
                    "{}",
                    serde_json::to_string(&resp).expect("serialize shutdown resp")
                )
                .expect("write shutdown resp");
                stdout.flush().expect("flush shutdown resp");
                break;
            }
            WorkerRequest::Status => {
                let resp = engine.status();
                writeln!(
                    stdout,
                    "{}",
                    serde_json::to_string(&resp).expect("serialize status resp")
                )
                .expect("write status resp");
                stdout.flush().expect("flush status resp");
            }
            WorkerRequest::Batch { batch_id, tasks } => {
                let resp = engine.run_batch(batch_id, &tasks);
                writeln!(
                    stdout,
                    "{}",
                    serde_json::to_string(&resp).expect("serialize batch resp")
                )
                .expect("write batch resp");
                stdout.flush().expect("flush batch resp");
            }
        }
    }
    engine.flush_and_compact();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interleaved_6p_3game_block_covers_all_6_seats_for_every_tier() {
        // Agents: [E, C, P, E, C, P] -> tiers [0, 1, 2, 0, 1, 2]
        let tiers = [0usize, 1, 2, 0, 1, 2];
        for block in 0..4usize {
            let mut seen_seats = [[false; 6]; 3];
            for offset in 0..3usize {
                let g = block * 3 + offset;
                let rot = g % 6;
                assert_eq!(g / 3, block);
                #[allow(clippy::needless_range_loop)]
                for seat in 0..6usize {
                    let orig_agent = (seat + rot) % 6;
                    let tier = tiers[orig_agent];
                    assert!(
                        !seen_seats[tier][seat],
                        "tier {tier} played seat {seat} twice in 3-game block {block}"
                    );
                    seen_seats[tier][seat] = true;
                }
            }
            for (tier, seats) in seen_seats.iter().enumerate() {
                assert!(
                    seats.iter().all(|&x| x),
                    "tier {tier} missed a seat in 3-game block {block}: {seats:?}"
                );
            }
        }
    }

    #[test]
    fn running_moments_and_block_sizes_are_exact() {
        let mut rm = RunningMoments::default();
        for x in [2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0] {
            rm.push(x);
        }
        // Sample variance = 32 / 7 = 4.57142857...
        let var = rm.sample_variance().expect("var");
        assert!((var - 32.0 / 7.0).abs() < 1e-12);
        let se = rm.se().expect("se");
        assert!((se - (32.0 / 56.0_f64).sqrt()).abs() < 1e-12);

        for p in 2..=6 {
            let bsz = block_size_for_players(p);
            let dup = dup_deal_len_for_players(p);
            assert_eq!(
                bsz % p,
                0,
                "block_size({p})={bsz} must divide evenly by {p}"
            );
            assert_eq!(
                bsz % dup,
                0,
                "block_size({p})={bsz} must divide evenly by dup_deal_len({p})={dup}"
            );
        }
    }

    #[test]
    fn rolling_rate_tracker_handles_overlap_idle_pause_and_empty_batches() {
        use std::time::Duration;

        let t0 = Instant::now();
        let mut rt = RollingRateTracker::default();

        // Pipelined Batch 1 & Batch 2 overlap: Batch 1 finishes at +20s, Batch 2 finishes at +20.5s.
        rt.on_submit(t0, true);
        rt.on_submit(t0 + Duration::from_secs(1), true);
        let (w1, _, gps1, eps1, ab1) =
            rt.on_finish(t0 + Duration::from_secs(20), t0, true, 3000, 10_000_000, 10_000);
        assert!((w1 - 20.0).abs() < 1e-6);
        assert!((gps1 - 150.0).abs() < 1e-3);
        assert!((eps1 - 500_000.0).abs() < 1.0);
        assert!((ab1 - 1000.0).abs() < 1e-3);

        let (w2, win2, gps2, eps2, ab2) = rt.on_finish(
            t0 + Duration::from_millis(20_500),
            t0 + Duration::from_secs(1),
            true,
            3000,
            250_000,
            250,
        );
        assert!((w2 - 0.5).abs() < 1e-6);
        assert!((win2 - 20.5).abs() < 1e-6);
        // Combined window: 6000 games / 20.5s ~= 292.68 g/s (NO 6000 g/s sawtooth!)
        assert!((gps2 - 6000.0 / 20.5).abs() < 1e-2);
        assert!((eps2 - 10_250_000.0 / 20.5).abs() < 10.0);
        assert!((ab2 - 1000.0).abs() < 1e-3);

        // Empty 0-game batch must NOT perturb rolling rates or active batch tracking!
        let t_empty = t0 + Duration::from_secs(22);
        rt.on_submit(t_empty, false);
        let (_, win_e, gps_e, eps_e, ab_e) = rt.on_finish(t_empty, t_empty, false, 0, 0, 0);
        assert!((win_e - win2).abs() < 1e-9);
        assert!((gps_e - gps2).abs() < 1e-9);
        assert!((eps_e - eps2).abs() < 1e-9);
        assert!((ab_e - ab2).abs() < 1e-9);

        // Long idle pause (>= 30s) resets stale history and NEVER includes idle sleep in wall_sec!
        let t_resume = t0 + Duration::from_secs(600);
        rt.on_submit(t_resume, true);
        let (w3, win3, gps3, eps3, _) = rt.on_finish(
            t_resume + Duration::from_secs(10),
            t_resume,
            true,
            2000,
            4_000_000,
            4_000,
        );
        assert!((w3 - 10.0).abs() < 1e-6, "idle sleep must not leak into wall_sec");
        assert!((win3 - 10.0).abs() < 1e-6, "stale pre-pause window must reset");
        assert!((gps3 - 200.0).abs() < 1e-3);
        assert!((eps3 - 400_000.0).abs() < 1.0);
    }

    #[test]
    fn load_persisted_cells_readonly_never_mutates_sidecar_or_wal() {
        let dir = std::env::temp_dir().join(format!(
            "labyrinth_readonly_wal_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let sidecar = dir.join("bayes-cells.json");
        let wal = dir.join("bayes-wal.jsonl");

        let init_state = BayesWorkerState {
            checkpoint_hash: String::new(),
            last_batch_id: 1,
            total_games_run: 10,
            total_leaves_run: 1000,
            cells: BTreeMap::new(),
        };
        assert!(atomic_write_compact_json(&sidecar, &init_state));
        append_wal_entry(
            &wal,
            &WalEntry {
                batch_id: 2,
                games_run: 25,
                leaves_run: 2500,
                updated_cells: Vec::new(),
            },
        );

        let sidecar_before = std::fs::read_to_string(&sidecar).expect("read sidecar");
        let wal_before = std::fs::read_to_string(&wal).expect("read wal");

        let (batch_id, total_games, total_leaves, _) = load_persisted_cells_readonly(&dir, 9);
        assert_eq!(batch_id, 2);
        assert_eq!(total_games, 35);
        assert_eq!(total_leaves, 3500);

        // CRITICAL: sidecar & WAL must remain byte-for-byte untouched!
        assert_eq!(std::fs::read_to_string(&sidecar).expect("read sidecar"), sidecar_before);
        assert_eq!(std::fs::read_to_string(&wal).expect("read wal"), wal_before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sweep_config_validation_and_neyman_sym_games_denominator() {
        use crate::bayes_surrogate::{
            CartesianSpace, SweepAxesConfig, SweepConfig, SweepConstraints, SweepSamplerConfig,
            cell_to_metrics,
        };

        let base_cfg = SweepConfig {
            schema_version: 1,
            updated_at: "2026-12-22T00:00:00Z".to_owned(),
            updated_by: None,
            axes: SweepAxesConfig {
                board: vec!["open".to_owned()],
                turn_order: vec!["choice".to_owned()],
                hazards: vec!["physical-only".to_owned()],
                void_rule: vec!["optional-swap".to_owned()],
                hazard_move: vec!["ricochet".to_owned()],
                luck: vec!["draw2-keep3".to_owned()],
                sanctuary_slot: vec!["deviance".to_owned()],
                sanctuary_mode: vec!["perim-inhab".to_owned()],
                know_how_override: vec!["remove-only".to_owned()],
                command: vec!["canon5".to_owned()],
                deck_exhaustion: vec!["reshuffle-sd".to_owned()],
                target_ladders: Vec::new(),
                move_steps: Vec::new(),
                power_use: Vec::new(),
                fresh_hex: Vec::new(),
                goal_swap: Vec::new(),
            },
            target_ladders: Vec::new(),
            target_range: crate::bayes_surrogate::TargetRangeConfig::default(),
            constraints: SweepConstraints {
                require_coherent: true,
            },
            sampler: SweepSamplerConfig {
                max_cell_n: 60,
                frontier_alpha: 0.45,
                open_weight: 0.5,
                batch_games: 1000,
            },
        };
        assert!(CartesianSpace::from_sweep_config(base_cfg.clone()).is_ok());

        let mut bad_cfg = base_cfg.clone();
        bad_cfg.axes.sanctuary_slot = vec!["typo-slot".to_owned()];
        assert!(
            CartesianSpace::from_sweep_config(bad_cfg).is_err(),
            "unknown sanctuary_slot must fail closed"
        );

        let mut bad_mode = base_cfg.clone();
        bad_mode.axes.sanctuary_mode = vec!["none".to_owned()];
        assert!(
            CartesianSpace::from_sweep_config(bad_mode).is_err(),
            "sanctuary_mode=none with active sanctuary_slot must fail closed"
        );

        let mut bad_cmd = base_cfg;
        bad_cmd.axes.command = vec!["canon99".to_owned()];
        assert!(
            CartesianSpace::from_sweep_config(bad_cmd).is_err(),
            "unknown command must fail closed"
        );

        // Verify cell_to_metrics uses `sym_games` (72) rather than `games_per_match` (120)
        // when subtracting null binomial seat SE under Phase 3 Neyman tapering!
        let mut axes = V7Axes {
            board: "open".to_owned(),
            turn_order: "choice".to_owned(),
            hazards: "physical-only".to_owned(),
            void_rule: "optional-swap".to_owned(),
            hazard_move: "ricochet".to_owned(),
            luck: "draw2-keep3".to_owned(),
            sanctuary_slot: "deviance".to_owned(),
            sanctuary_mode: "perim-inhab".to_owned(),
            command: "canon5".to_owned(),
            know_how_override: "remove-only".to_owned(),
            deck_exhaustion: "reshuffle-sd".to_owned(),
            target_offset: 0,
            rules_weight: 0,
            ..Default::default()
        };
        axes.rules_weight = count_rules_weight(&axes);
        assert!(try_build_ruleset_from_axes(&axes).is_ok());

        let mut acc = RawCellAccumulator::new("test-ney".to_owned(), 4, 18);
        acc.sym.games = 72;
        acc.sym.total_phys_wins = vec![25.0, 15.0, 16.0, 16.0];
        let mut r_sym = acc.sym.finalize();
        r_sym.games = 72;
        let row = build_v7_lab_row(9, "test-ney", "test-ney", &axes, 4, 18, 120, r_sym, None, None, None);
        let m_72 = cell_to_metrics(&row, 72);
        let m_120 = cell_to_metrics(&row, 120);
        // Larger null SE at sym_n=72 subtracts more noise than at 120 -> smaller shrunk seat skew!
        assert!(
            m_72[14] < m_120[14],
            "expected sym_n=72 shrunk seat skew ({}) < n=120 ({})",
            m_72[14],
            m_120[14]
        );
    }

    #[test]
    fn wal_recovery_truncates_torn_trailing_line_and_merges_canonical_duplicates() {
        let dir = std::env::temp_dir().join(format!(
            "ll-bayes-wal-crash-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let sidecar = dir.join("bayes-state.json");
        let wal = dir.join("bayes-wal.jsonl");

        let axes_a = V7Axes {
            board: "open".to_owned(),
            turn_order: "choice".to_owned(),
            hazards: "physical-only".to_owned(),
            void_rule: "optional-swap".to_owned(),
            hazard_move: "ricochet".to_owned(),
            luck: "draw2-keep3".to_owned(),
            sanctuary_slot: "none".to_owned(),
            sanctuary_mode: "none".to_owned(),
            command: "canon5".to_owned(),
            know_how_override: "remove-only".to_owned(),
            deck_exhaustion: "reshuffle".to_owned(),
            ..Default::default()
        };
        let mut axes_b = axes_a.clone();
        axes_b.deck_exhaustion = String::new(); // canonically identical to "reshuffle"!

        let mut cell_a = BayesCellState {
            id: "legacy-a".to_owned(),
            label: "a".to_owned(),
            axes: axes_a,
            acc: RawCellAccumulator::new("legacy-a".to_owned(), 4, 18),
            var: CellVarStats::default(),
        };
        cell_a.acc.sym.games = 8;
        cell_a.var.sym_turns.push(40.0);
        cell_a.var.sym_turns.push(44.0);

        let mut cell_b = BayesCellState {
            id: "legacy-b".to_owned(),
            label: "b".to_owned(),
            axes: axes_b,
            acc: RawCellAccumulator::new("legacy-b".to_owned(), 4, 18),
            var: CellVarStats::default(),
        };
        cell_b.acc.sym.games = 12;
        cell_b.var.sym_turns.push(42.0);

        let mut init_cells = BTreeMap::new();
        init_cells.insert("legacy-a|4p|t18".to_owned(), cell_a);
        let init_state = BayesWorkerState {
            checkpoint_hash: "test-hash".to_owned(),
            last_batch_id: 1,
            total_games_run: 8,
            total_leaves_run: 800,
            cells: init_cells,
        };
        assert!(atomic_write_compact_json(&sidecar, &init_state));
        append_wal_entry(
            &wal,
            &WalEntry {
                batch_id: 2,
                games_run: 12,
                leaves_run: 1200,
                updated_cells: vec![("legacy-b|4p|t18".to_owned(), cell_b)],
            },
        );
        // Simulate mid-write power loss: append a truncated trailing JSON line to the WAL!
        {
            let mut f = OpenOptions::new().append(true).open(&wal).expect("open wal");
            f.write_all(b"{\"batch_id\":3,\"games_run\":10,\"leaves_run\":")
                .expect("write torn tail");
        }

        let recovered = load_worker_state(&sidecar, &wal, true);
        assert_eq!(recovered.last_batch_id, 2);
        assert_eq!(recovered.total_games_run, 20);
        assert_eq!(
            recovered.cells.len(),
            1,
            "canonically identical legacy keys must deduplicate rather than double-count CRN deals"
        );
        let kept = recovered.cells.values().next().expect("kept cell");
        assert_eq!(kept.acc.sym.games, 12);
        assert_eq!(kept.var.sym_turns.count, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_sd_or_draw_backfill_prevents_partial_undercount_after_incremental_batch() {
        let mut state = BayesWorkerState::default();
        let mut cell = BayesCellState {
            id: "v10-legacy-sd".to_owned(),
            label: "legacy-sd".to_owned(),
            axes: V7Axes::default(),
            acc: RawCellAccumulator::new("v10-legacy-sd".to_owned(), 4, 24),
            var: CellVarStats::default(),
        };
        cell.acc.sym.games = 24;
        cell.acc.sym.sd_sum = 5.0;
        cell.acc.sym.draw_sum = 2.0;
        cell.acc.sym.sd_or_draw_sum = 0.0; // legacy pre-Wave-1 sidecar
        // Even BEFORE backfill, a partial increment (e.g., 1 new SD) must NOT collapse to Some(1)
        let mut partial_cell = cell.clone();
        partial_cell.acc.sym.games += 12;
        partial_cell.acc.sym.sd_sum += 1.0;
        partial_cell.acc.sym.sd_or_draw_sum += 1.0;
        let unc_partial = CellUncertaintySummary::from_cell(
            "k1".to_owned(),
            &partial_cell.acc,
            &partial_cell.var,
        );
        assert_eq!(
            unc_partial.sd_or_draw_count, None,
            "partial sd_or_draw_sum < max(sd_sum, draw_sum) must fall back to None"
        );

        state.cells.insert("k1".to_owned(), cell);
        let fixed = backfill_legacy_sd_or_draw(&mut state);
        assert_eq!(fixed, 1);
        let c = state.cells.get_mut("k1").expect("cell");
        assert!((c.acc.sym.sd_or_draw_sum - 7.0).abs() < 1e-6);
        // After an incremental batch with 1 new SD, union count preserves historical 7 + 1 = 8!
        c.acc.sym.games += 12;
        c.acc.sym.sd_sum += 1.0;
        c.acc.sym.sd_or_draw_sum += 1.0;
        let unc = CellUncertaintySummary::from_cell("k1".to_owned(), &c.acc, &c.var);
        assert_eq!(unc.sd_or_draw_count, Some(8));
    }

    #[test]
    fn duplicate_deal_seat_rotation_is_perfectly_balanced_for_2p_through_6p() {
        for p in 2usize..=6usize {
            let bsz = block_size_for_players(p);
            if p == 2 {
                let mut counts = [[0usize; 2]; 2]; // [tier][seat]
                for gi in 0..bsz {
                    for (s, seat_counts) in counts.iter_mut().enumerate() {
                        let tier = usize::from((gi + s) % 2 == 0);
                        seat_counts[tier] += 1;
                    }
                }
                assert_eq!(counts[0][0], counts[1][0]);
                assert_eq!(counts[0][1], counts[1][1]);
            } else {
                let mut seat_tier = vec![[0usize; 3]; p]; // [seat][E=0, C=1, P=2]
                let base_tiers: Vec<usize> = match p {
                    3 => vec![0, 1, 2],
                    4 => vec![0, 1, 1, 2],
                    5 => vec![0, 1, 1, 2, 2],
                    _ => vec![0, 1, 2, 0, 1, 2],
                };
                for gi in 0..bsz {
                    let shift = gi % p;
                    for seat in 0..p {
                        let tier = base_tiers[(seat + p - shift) % p];
                        seat_tier[seat][tier] += 1;
                    }
                }
                for tier in 0..3 {
                    let first = seat_tier[0][tier];
                    for (seat, st) in seat_tier.iter().enumerate() {
                        assert_eq!(
                            st[tier], first,
                            "p={p} seat={seat} tier={tier} imbalanced across block_size={bsz}"
                        );
                    }
                }
            }
        }
    }

    proptest::proptest! {
        #[test]
        fn running_moments_merge_matches_sequential_push(
            xs in proptest::collection::vec(-100.0f64..100.0f64, 1..25),
            ys in proptest::collection::vec(-100.0f64..100.0f64, 1..25),
        ) {
            let mut a = RunningMoments::default();
            let mut b = RunningMoments::default();
            let mut seq = RunningMoments::default();
            for &x in &xs {
                a.push(x);
                seq.push(x);
            }
            for &y in &ys {
                b.push(y);
                seq.push(y);
            }
            a.merge_from(&b);
            proptest::prop_assert_eq!(a.count, seq.count);
            proptest::prop_assert!((a.sum - seq.sum).abs() < 1e-9);
            proptest::prop_assert!((a.sum_sq - seq.sum_sq).abs() < 1e-7);
            if let (Some(va), Some(vs)) = (a.sample_variance(), seq.sample_variance()) {
                proptest::prop_assert!((va - vs).abs() < 1e-7);
            }
        }
    }

    #[test]
    fn sparse_raw_cell_accumulator_omits_empty_matches_and_prunes_legacy_sidecars() {
        let dir = std::env::temp_dir().join(format!(
            "ll-sparse-sidecar-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let sidecar = dir.join("bayes-cells.json");
        let wal = dir.join("bayes-wal.jsonl");

        // Fresh 2P Sym-only scout cell must serialize WITHOUT `ec`, `cp`, `mix`, or empty `var` fields.
        let mut fresh = BayesCellState {
            id: "cfg-2p-scout".to_owned(),
            label: "cfg-2p-scout".to_owned(),
            axes: V7Axes {
                board: "open".to_owned(),
                turn_order: "choice".to_owned(),
                hazards: "physical-only".to_owned(),
                void_rule: "optional-swap".to_owned(),
                hazard_move: "ricochet".to_owned(),
                luck: "draw2-keep3".to_owned(),
                sanctuary_slot: "none".to_owned(),
                sanctuary_mode: "none".to_owned(),
                command: "canon5".to_owned(),
                know_how_override: "remove-only".to_owned(),
                deck_exhaustion: "reshuffle".to_owned(),
                target_offset: 0,
                rules_weight: 0,
                ..Default::default()
            },
            acc: RawCellAccumulator::new("cfg-2p-scout".to_owned(), 2, 26),
            var: CellVarStats::default(),
        };
        fresh.acc.sym.games = 3;
        fresh.var.sym_turns.push(36.0);
        let sparse_json = serde_json::to_string(&fresh).expect("serialize sparse");
        assert!(!sparse_json.contains("\"ec\""));
        assert!(!sparse_json.contains("\"cp\""));
        assert!(!sparse_json.contains("\"mix\""));
        assert!(!sparse_json.contains("\"ec_gap_blocks\""));
        assert!(!sparse_json.contains("\"pol0_by_deal\""));

        // Legacy sidecar with zero-game `ec`/`cp` accumulators must deserialize cleanly,
        // prune empty accumulators in RAM, and shrink dramatically on re-serialization.
        let mut legacy = fresh.clone();
        legacy.acc.ec = Some(ArenaMatchAccumulator::new(2));
        legacy.acc.cp = Some(ArenaMatchAccumulator::new(2));
        let mut legacy_val = serde_json::to_value(&legacy).expect("to_value");
        legacy_val["acc"]["ec"] =
            serde_json::to_value(ArenaMatchAccumulator::new(2)).expect("ec value");
        legacy_val["acc"]["cp"] =
            serde_json::to_value(ArenaMatchAccumulator::new(2)).expect("cp value");
        let legacy_state = serde_json::json!({
            "last_batch_id": 5,
            "total_games_run": 3,
            "total_leaves_run": 100,
            "checkpoint_hash": "test-hash",
            "cells": { "k1": legacy_val }
        });
        let legacy_str = serde_json::to_string(&legacy_state).expect("legacy json");
        std::fs::write(&sidecar, &legacy_str).expect("write legacy sidecar");

        let loaded = load_worker_state(&sidecar, &wal, false);
        let loaded_cell = loaded.cells.get("k1").expect("loaded cell");
        assert_eq!(loaded_cell.acc.sym.games, 3);
        assert!(loaded_cell.acc.ec.is_none());
        assert!(loaded_cell.acc.cp.is_none());
        assert!(loaded_cell.acc.mix.is_none());

        let compacted_str = serde_json::to_string(&loaded).expect("compacted json");
        assert!(
            compacted_str.len() * 2 < legacy_str.len(),
            "expected >2x shrinkage for 2P Sym-only scout (legacy={}, compacted={})",
            legacy_str.len(),
            compacted_str.len()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
