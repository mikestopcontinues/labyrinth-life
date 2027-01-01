//! Cross-mode 2D Pareto frontier and unified Stage A (`Screen`) -> Stage B (`High`) batch
//! acquisition over [`MultiModeFactorSpace`] and [`MultiModeSurrogate`].

use super::cokriging::sherman_morrison_update;
use super::multi_mode_bayes::{CellPosterior, MultiModeSurrogate};
use super::multi_mode_space::{MultiModeCellId, MultiModeFactorSpace};
use super::multi_mode_sweep::MultiModeActiveMask;
use super::ridge::quad_form_sparse;
use super::scoring::compute_hypervolume;
use super::types::SparseRow;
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

/// Exact `O(N log N)` non-dominated 2D frontier mask matching `pareto_mask(points).0`
/// bit-for-bit (including equal-coordinate ties, signed zeros `±0.0`, and non-finite inputs).
fn pareto_front_mask_fast(points: &[(f64, f64)]) -> Vec<bool> {
    let n = points.len();
    let mut is_pareto = vec![false; n];
    // Canonicalize `-0.0 -> +0.0` via `+ 0.0` so `total_cmp` matches IEEE-754 `==` on signed zeros.
    let norm: Vec<(f64, f64)> = points.iter().map(|&(s, a)| (s + 0.0, a + 0.0)).collect();
    let mut order: Vec<usize> = (0..n)
        .filter(|&i| norm[i].0.is_finite() && norm[i].1.is_finite())
        .collect();
    order.sort_by(|&a, &b| {
        norm[b]
            .0
            .total_cmp(&norm[a].0)
            .then_with(|| norm[b].1.total_cmp(&norm[a].1))
    });
    let mut strict_max_a = f64::NEG_INFINITY;
    let mut idx = 0usize;
    while idx < order.len() {
        let s_group = norm[order[idx]].0;
        let group_max_a = norm[order[idx]].1;
        let mut end = idx + 1;
        while end < order.len() && norm[order[end]].0 >= s_group {
            end += 1;
        }
        if group_max_a > strict_max_a {
            for &pos in &order[idx..end] {
                if norm[pos].1 < group_max_a {
                    break;
                }
                is_pareto[pos] = true;
            }
            strict_max_a = group_max_a;
        }
        idx = end;
    }
    is_pareto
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
    let is_front = pareto_front_mask_fast(&ucb_pts);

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

#[allow(clippy::too_many_arguments)]
fn select_sequential_with_mode_floor<F>(
    posts: &mut [CellPosterior],
    budget: usize,
    floor_per_mode: usize,
    mut mode_counts: Vec<usize>,
    frontier_alpha: f64,
    ucb_beta: f64,
    seed: u64,
    use_base_sd: bool,
    mut on_pick: F,
) -> Vec<MultiModeCellId>
where
    F: FnMut(usize, &mut [CellPosterior], &[bool]),
{
    let n = posts.len();
    let mut picked = vec![false; n];
    let mut out = Vec::with_capacity(budget.min(n));
    let mut cell_to_pos = std::collections::HashMap::with_capacity(n);
    for (i, p) in posts.iter().enumerate() {
        cell_to_pos.insert(p.cell, i);
    }

    while out.len() < budget {
        let ranked = rank_candidates(posts, frontier_alpha, ucb_beta, seed, use_base_sd);
        let min_need = ranked
            .iter()
            .filter_map(|&(_, _, cell)| {
                let pos = cell_to_pos[&cell];
                (!picked[pos] && mode_counts[cell.mode_idx] < floor_per_mode)
                    .then_some(mode_counts[cell.mode_idx])
            })
            .min();
        let next_pick = if let Some(need) = min_need {
            let target = need + 1;
            ranked.iter().find_map(|&(_, _, cell)| {
                let pos = cell_to_pos[&cell];
                (!picked[pos] && mode_counts[cell.mode_idx] < target).then_some((pos, cell))
            })
        } else {
            ranked.iter().find_map(|&(_, _, cell)| {
                let pos = cell_to_pos[&cell];
                (!picked[pos]).then_some((pos, cell))
            })
        };
        let Some((pos, cell)) = next_pick else {
            break;
        };
        picked[pos] = true;
        mode_counts[cell.mode_idx] += 1;
        out.push(cell);
        on_pick(pos, posts, &picked);
    }
    out
}

/// Strictly controlled ablation of [`select_multi_mode_batch_masked`] adding ONLY sequential
/// Sherman-Morrison Kriging Believer covariance conditioning when `enable_kb` is true.
///
/// Shares identical high-discrepancy-corrected means, residual+epistemic variance, candidate-pool
/// min/max normalization, `+0.25` Pareto bonus, seeded tie-breaking, and floor-first mode
/// allocation. When `enable_kb == false`, picks are bit-for-bit identical to
/// [`select_multi_mode_batch_masked`].
pub fn select_multi_mode_batch_masked_with_kb(
    space: &MultiModeFactorSpace,
    surrogate: &MultiModeSurrogate,
    cfg: &MultiModeBatchConfig,
    active_mask: Option<&MultiModeActiveMask>,
    enable_kb: bool,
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
    let mut screen_rows = Vec::new();
    let mut promote_posts = Vec::new();
    for cell in space.enumerate_coherent_cells() {
        if active_mask.is_some_and(|m| !m.is_cell_active(cell)) {
            continue;
        }
        let post = surrogate.predict_cell(space, cell)?;
        if !post.has_screen && !post.has_high {
            screen_rows.push(space.encode_cell(cell)?);
            screen_posts.push(post);
        } else if post.has_screen && !post.has_high {
            promote_posts.push(post);
        }
    }

    let (typ_scr_s, typ_scr_a) = surrogate.typical_screen_se();
    let (typ_hi_s, typ_hi_a) = surrogate.typical_high_se();
    let sb = surrogate.score_base_fit();
    let ab = surrogate.appeal_base_fit();
    let dim = sb.dim;
    let mut cov_s = sb.cov_beta.clone();
    let mut cov_a = ab.cov_beta.clone();
    let noise_s = (sb.tau2 + typ_scr_s * typ_scr_s).max(1e-4);
    let noise_a = (ab.tau2 + typ_scr_a * typ_scr_a).max(1e-6);

    let screen_cells = select_sequential_with_mode_floor(
        &mut screen_posts,
        cfg.screen_budget,
        cfg.min_per_mode_screen,
        vec![0usize; space.mode_count()],
        cfg.frontier_alpha,
        cfg.ucb_beta,
        cfg.seed,
        true,
        |picked_pos, posts, _picked| {
            if !enable_kb {
                return;
            }
            let row = &screen_rows[picked_pos];
            sherman_morrison_update(&mut cov_s, row, dim, noise_s);
            sherman_morrison_update(&mut cov_a, row, dim, noise_a);
            // H1: update EVERY cell in the ranking pool consistently so previously picked cells
            // never retain stale unconditioned uncertainties during reranking/normalization.
            for (j, p) in posts.iter_mut().enumerate() {
                let vs = (quad_form_sparse(&cov_s, &screen_rows[j], dim) + sb.tau2).max(0.0);
                let va = (quad_form_sparse(&cov_a, &screen_rows[j], dim) + ab.tau2).max(0.0);
                p.base_score_sd = vs.sqrt();
                p.base_appeal_sd = va.sqrt();
            }
        },
    );

    let mode_count = space.mode_count();
    let delta_dim = 1 + mode_count;
    let uses_high = surrogate.uses_high_as_base();
    let (_, mut sd_cov, sd_floor) = surrogate.delta_joint_posterior(false, mode_count);
    let (_, mut ad_cov, ad_floor) = surrogate.delta_joint_posterior(true, mode_count);
    let (s_floor, a_floor) = surrogate.delta_noise_floors();
    let promo_pair_noise: Vec<(f64, f64)> = promote_posts
        .iter()
        .map(|p| {
            let (s_se, a_se) = surrogate
                .direct_screen_obs(p.cell)
                .map_or((typ_scr_s, typ_scr_a), |((_, ss), (_, sa))| (ss, sa));
            (
                (s_se * s_se + typ_hi_s * typ_hi_s + sd_floor * sd_floor).max(1e-4),
                (a_se * a_se + typ_hi_a * typ_hi_a + ad_floor * ad_floor).max(1e-6),
            )
        })
        .collect();
    let pair_counts = (0..mode_count).map(|m| surrogate.pair_count(m)).collect();
    let promote_cells = select_sequential_with_mode_floor(
        &mut promote_posts,
        cfg.promote_budget,
        cfg.min_pairs_per_mode,
        pair_counts,
        cfg.frontier_alpha,
        cfg.ucb_beta,
        cfg.seed.wrapping_add(1),
        false,
        |picked_pos, posts, _picked| {
            if !enable_kb || uses_high {
                return;
            }
            let m = posts[picked_pos].cell.mode_idx;
            let d_row = SparseRow {
                idx: vec![0u16, (1 + m) as u16],
                val: vec![1.0, 1.0],
            };
            let (ns, na) = promo_pair_noise[picked_pos];
            sherman_morrison_update(&mut sd_cov, &d_row, delta_dim, ns);
            sherman_morrison_update(&mut ad_cov, &d_row, delta_dim, na);
            for p in posts.iter_mut() {
                let jr = SparseRow {
                    idx: vec![0u16, (1 + p.cell.mode_idx) as u16],
                    val: vec![1.0, 1.0],
                };
                let new_ds = quad_form_sparse(&sd_cov, &jr, delta_dim).max(0.0).sqrt();
                let new_da = quad_form_sparse(&ad_cov, &jr, delta_dim).max(0.0).sqrt();
                p.score_delta_sd = new_ds;
                p.appeal_delta_sd = new_da;
                p.score_sd = p.base_score_sd.hypot(new_ds).hypot(s_floor);
                p.appeal_sd = p.base_appeal_sd.hypot(new_da).hypot(a_floor);
            }
        },
    );

    Ok(MultiModeBatchSelection {
        screen_cells,
        promote_cells,
    })
}

#[cfg(test)]
mod pareto_fast_tests {
    use super::{pareto_front_mask_fast, pareto_mask};

    #[test]
    fn fast_skyline_matches_quadratic_pareto_mask_with_ties_and_nans() {
        let pts = vec![
            (10.0, 5.0),
            (10.0, 5.0),
            (10.0, 4.0),
            (9.0, 5.0),
            (9.0, 6.0),
            (9.0, 6.0),
            (8.0, 6.0),
            (8.0, 7.0),
            (f64::NAN, 9.0),
            (12.0, f64::INFINITY),
            (7.0, 7.0),
            (11.0, 3.0),
            (0.0, 1.0),
            (-0.0, 2.0),
        ];
        assert_eq!(pareto_front_mask_fast(&pts), pareto_mask(&pts).0);
        assert_eq!(
            pareto_front_mask_fast(&[(0.0, 1.0), (-0.0, 2.0)]),
            vec![false, true]
        );
    }

    #[test]
    fn randomized_signed_zero_skyline_matches_quadratic_reference() {
        use crate::surrogate::Mulberry32;
        let special = [
            -0.0,
            0.0,
            1.0,
            -1.0,
            2.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ];
        for seed in 1..=60u32 {
            let mut rng = Mulberry32::new(seed.wrapping_mul(0x9e37_79b9));
            let n = (seed as usize * 7) % 85;
            let mut pts = Vec::with_capacity(n);
            for _ in 0..n {
                let pick_coord = |r: &mut Mulberry32| -> f64 {
                    let u = r.next_f64();
                    if u < 0.25 {
                        special[(r.next_f64() * special.len() as f64) as usize % special.len()]
                    } else if u < 0.55 {
                        let q = ((r.next_f64() * 5.0).floor() - 2.0) * 0.5;
                        if q == 0.0 && r.next_f64() < 0.5 {
                            -0.0
                        } else {
                            q
                        }
                    } else {
                        (r.next_f64() - 0.5) * 20.0
                    }
                };
                pts.push((pick_coord(&mut rng), pick_coord(&mut rng)));
            }
            assert_eq!(
                pareto_front_mask_fast(&pts),
                pareto_mask(&pts).0,
                "seed={seed}, n={n}"
            );
        }
    }
}
