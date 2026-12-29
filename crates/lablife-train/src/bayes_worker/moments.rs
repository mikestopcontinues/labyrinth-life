use super::{CellUncertaintySummary, dup_deal_len_for_players};
use crate::eval::SingleGameStats;
use crate::rules_lab::RawCellAccumulator;
use serde::{Deserialize, Serialize};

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
    pub(super) fn push_sym(&mut self, deal_idx: usize, s: &SingleGameStats) {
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

    pub(super) fn push_pol0(&mut self, deal_idx: usize, s: &SingleGameStats) {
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

    pub(super) fn push_ec_2p(&mut self, s: &SingleGameStats) {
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

    pub(super) fn push_cp_2p(&mut self, s: &SingleGameStats) {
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

    pub(super) fn push_mix(&mut self, players: usize, s: &SingleGameStats) {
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

pub(super) fn build_uncertainty_summary(
    key: String,
    acc: &RawCellAccumulator,
    var: &CellVarStats,
) -> CellUncertaintySummary {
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
    CellUncertaintySummary {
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
            .then_some(var.ec_margin_blocks.sum / (var.ec_margin_blocks.count as f64)),
        ec_margin_se: var.ec_margin_blocks.se(),
        ec_gap_margin_corr: block_pair_corr(
            &var.ec_gap_blocks,
            &var.ec_margin_blocks,
            var.ec_gap_margin_sum,
        ),
        cp_margin_mean: (var.cp_margin_blocks.count > 0)
            .then_some(var.cp_margin_blocks.sum / (var.cp_margin_blocks.count as f64)),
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
