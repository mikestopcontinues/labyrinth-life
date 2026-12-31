//! Cross-mode 2D Pareto frontier and unified Stage A (`Screen`) -> Stage B (`High`) batch
//! acquisition over [`MultiModeFactorSpace`] and [`MultiModeSurrogate`].

use super::multi_mode_bayes::{CellPosterior, MultiModeSurrogate};
use super::multi_mode_space::{MultiModeCellId, MultiModeFactorSpace};
use super::multi_mode_sweep::MultiModeActiveMask;
use super::scoring::compute_hypervolume;
use crate::error::{LabError, LabResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// One cell scored on the 2D cross-mode `(score, appeal)` Pareto landscape.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParetoPoint {
    pub cell: MultiModeCellId,
    pub score: f64,
    pub appeal: f64,
    pub is_pareto: bool,
    pub dominated_by_count: usize,
}

/// Exact cross-mode 2D Pareto frontier summary backed by [`compute_hypervolume`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParetoFrontierSummary {
    pub points: Vec<ParetoPoint>,
    pub hypervolume: f64,
    pub ref_score: f64,
    pub ref_appeal: f64,
}

/// Budget and exploration controls for [`select_multi_mode_batch`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiModeBatchConfig {
    pub screen_budget: usize,
    pub promote_budget: usize,
    pub min_per_mode_screen: usize,
    pub min_pairs_per_mode: usize,
    pub frontier_alpha: f64,
    pub ucb_beta: f64,
    pub seed: u64,
}

/// Unified Stage A screening + Stage B high-fidelity promotion batch across all modes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiModeBatchSelection {
    pub screen_cells: Vec<MultiModeCellId>,
    pub promote_cells: Vec<MultiModeCellId>,
}

fn pareto_mask(points: &[(f64, f64)]) -> (Vec<bool>, Vec<usize>) {
    let n = points.len();
    let mut is_pareto = vec![false; n];
    let mut dom_count = vec![0usize; n];
    for i in 0..n {
        let (si, ai) = points[i];
        if !si.is_finite() || !ai.is_finite() {
            continue;
        }
        let mut count = 0usize;
        for (j, &(sj, aj)) in points.iter().enumerate() {
            if i == j || !sj.is_finite() || !aj.is_finite() {
                continue;
            }
            if sj >= si && aj >= ai && (sj > si || aj > ai) {
                count += 1;
            }
        }
        dom_count[i] = count;
        is_pareto[i] = count == 0;
    }
    (is_pareto, dom_count)
}

/// Computes the exact 2D cross-mode `(score, appeal)` Pareto frontier (maximizing both) and its
/// hypervolume relative to `(ref_score, ref_appeal)`.
#[must_use]
pub fn compute_multi_mode_pareto(
    candidates: &[(MultiModeCellId, f64, f64)],
    ref_score: f64,
    ref_appeal: f64,
) -> ParetoFrontierSummary {
    let pts: Vec<(f64, f64)> = candidates.iter().map(|&(_, s, a)| (s, a)).collect();
    let (mask, dom_counts) = pareto_mask(&pts);
    let points: Vec<ParetoPoint> = candidates
        .iter()
        .zip(mask.into_iter().zip(dom_counts))
        .map(
            |(&(cell, score, appeal), (is_pareto, dominated_by_count))| ParetoPoint {
                cell,
                score,
                appeal,
                is_pareto,
                dominated_by_count,
            },
        )
        .collect();
    let front: Vec<(f64, f64)> = points
        .iter()
        .filter(|p| p.is_pareto)
        .map(|p| (p.score, p.appeal))
        .collect();
    let hypervolume = compute_hypervolume(&front, ref_score, ref_appeal);
    ParetoFrontierSummary {
        points,
        hypervolume,
        ref_score,
        ref_appeal,
    }
}

fn normalize(vals: &[f64]) -> Vec<f64> {
    if vals.is_empty() {
        return Vec::new();
    }
    let lo = vals.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = hi - lo;
    if !span.is_finite() || span <= 1e-12 {
        return vec![0.5; vals.len()];
    }
    vals.iter().map(|&v| (v - lo) / span).collect()
}

fn tie_hash(seed: u64, cell: MultiModeCellId) -> u64 {
    let mut x = seed
        ^ (cell.mode_idx as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (cell.local_cell_idx as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn rank_candidates(
    posts: &[CellPosterior],
    frontier_alpha: f64,
    ucb_beta: f64,
    seed: u64,
    use_base_sd: bool,
) -> Vec<(f64, u64, MultiModeCellId)> {
    let s_sd: Vec<f64> = posts
        .iter()
        .map(|p| {
            if use_base_sd {
                p.base_score_sd
            } else {
                p.score_sd
            }
        })
        .collect();
    let a_sd: Vec<f64> = posts
        .iter()
        .map(|p| {
            if use_base_sd {
                p.base_appeal_sd
            } else {
                p.appeal_sd
            }
        })
        .collect();
    let s_ucb: Vec<f64> = posts
        .iter()
        .zip(s_sd.iter())
        .map(|(p, &sd)| p.score_mean + ucb_beta * sd)
        .collect();
    let a_ucb: Vec<f64> = posts
        .iter()
        .zip(a_sd.iter())
        .map(|(p, &sd)| p.appeal_mean + ucb_beta * sd)
        .collect();

    let s_ucb_n = normalize(&s_ucb);
    let a_ucb_n = normalize(&a_ucb);
    let s_sd_n = normalize(&s_sd);
    let a_sd_n = normalize(&a_sd);
    let ucb_pts: Vec<(f64, f64)> = s_ucb.iter().copied().zip(a_ucb).collect();
    let (is_front, _) = pareto_mask(&ucb_pts);

    let mut ranked: Vec<(f64, u64, MultiModeCellId)> = posts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let exploit =
                f64::midpoint(s_ucb_n[i], a_ucb_n[i]) + if is_front[i] { 0.25 } else { 0.0 };
            let explore = f64::midpoint(s_sd_n[i], a_sd_n[i]);
            let acq = frontier_alpha * exploit + (1.0 - frontier_alpha) * explore;
            (acq, tie_hash(seed, p.cell), p.cell)
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    ranked
}

fn select_with_mode_floor(
    ranked: &[(f64, u64, MultiModeCellId)],
    budget: usize,
    floor_per_mode: usize,
    mut mode_counts: Vec<usize>,
) -> Vec<MultiModeCellId> {
    let mut chosen = HashSet::new();
    let mut out = Vec::with_capacity(budget.min(ranked.len()));
    while out.len() < budget {
        let Some(min_need) = ranked
            .iter()
            .filter(|&&(_, _, cell)| {
                !chosen.contains(&cell) && mode_counts[cell.mode_idx] < floor_per_mode
            })
            .map(|&(_, _, cell)| mode_counts[cell.mode_idx])
            .min()
        else {
            break;
        };
        let target = min_need + 1;
        for &(_, _, cell) in ranked {
            if out.len() >= budget {
                break;
            }
            if mode_counts[cell.mode_idx] < target && chosen.insert(cell) {
                mode_counts[cell.mode_idx] += 1;
                out.push(cell);
            }
        }
    }
    for &(_, _, cell) in ranked {
        if out.len() >= budget {
            break;
        }
        if chosen.insert(cell) {
            out.push(cell);
        }
    }
    out
}

/// Selects both Stage A (`Screen`) and Stage B (`High`) promotion batches across all enabled
/// modes inside `active_mask` (or across the full coherent space when `active_mask` is `None`).
///
/// - Stage A enforces `min_per_mode_screen` only on enabled modes with eligible active cells.
/// - Stage B enforces `min_pairs_per_mode` `(Screen, High)` calibration pairs only on enabled
///   modes with eligible active cells, leaving historical observations intact for surrogate training.
pub fn select_multi_mode_batch_masked(
    space: &MultiModeFactorSpace,
    surrogate: &MultiModeSurrogate,
    cfg: &MultiModeBatchConfig,
    active_mask: Option<&MultiModeActiveMask>,
) -> LabResult<MultiModeBatchSelection> {
    if !cfg.frontier_alpha.is_finite() || !(0.0..=1.0).contains(&cfg.frontier_alpha) {
        return Err(LabError::InvalidFactorSpace(format!(
            "frontier_alpha must be finite in [0, 1], got {}",
            cfg.frontier_alpha
        )));
    }
    if !cfg.ucb_beta.is_finite() || cfg.ucb_beta < 0.0 {
        return Err(LabError::InvalidFactorSpace(format!(
            "ucb_beta must be finite and >= 0, got {}",
            cfg.ucb_beta
        )));
    }

    let mut screen_posts = Vec::new();
    let mut promote_posts = Vec::new();
    for cell in space.enumerate_coherent_cells() {
        if active_mask.is_some_and(|m| !m.is_cell_active(cell)) {
            continue;
        }
        let post = surrogate.predict_cell(space, cell)?;
        if !post.has_screen && !post.has_high {
            screen_posts.push(post);
        } else if post.has_screen && !post.has_high {
            promote_posts.push(post);
        }
    }

    let screen_ranked = rank_candidates(
        &screen_posts,
        cfg.frontier_alpha,
        cfg.ucb_beta,
        cfg.seed,
        true,
    );
    let screen_cells = select_with_mode_floor(
        &screen_ranked,
        cfg.screen_budget,
        cfg.min_per_mode_screen,
        vec![0usize; space.mode_count()],
    );

    let promo_ranked = rank_candidates(
        &promote_posts,
        cfg.frontier_alpha,
        cfg.ucb_beta,
        cfg.seed.wrapping_add(1),
        false,
    );
    let pair_counts = (0..space.mode_count())
        .map(|m| surrogate.pair_count(m))
        .collect();
    let promote_cells = select_with_mode_floor(
        &promo_ranked,
        cfg.promote_budget,
        cfg.min_pairs_per_mode,
        pair_counts,
    );

    Ok(MultiModeBatchSelection {
        screen_cells,
        promote_cells,
    })
}

/// Selects both Stage A (`Screen`) and Stage B (`High`) promotion batches across all modes.
/// Delegates directly to [`select_multi_mode_batch_masked`] with `active_mask = None`.
pub fn select_multi_mode_batch(
    space: &MultiModeFactorSpace,
    surrogate: &MultiModeSurrogate,
    cfg: &MultiModeBatchConfig,
) -> LabResult<MultiModeBatchSelection> {
    select_multi_mode_batch_masked(space, surrogate, cfg, None)
}
