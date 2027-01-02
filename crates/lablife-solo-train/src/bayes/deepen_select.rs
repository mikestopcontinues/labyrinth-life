//! Frontier + uncertainty/coverage-equalized selection for Phase-2 continuous solo deepening.

use super::deepen_merge::{PersistedCellEvalState, next_rung_games};
use super::eval_cell::EvaluatedCellRecord;
use anyhow::Result;
use lablife_lab::surrogate::{
    EvalFidelity, MultiModeActiveMask, MultiModeCellId, MultiModeFactorSpace, MultiModeSurrogate,
    compute_multi_mode_pareto,
};
use std::collections::{HashMap, HashSet};

const MODE_FRONTIER_TOP_K: usize = 12;

type Ranked = (f64, u32, u64, MultiModeCellId, u32);

struct Eligible {
    cell: MultiModeCellId,
    cur_games: u32,
    next_games: u32,
    s_ucb: f64,
    a_ucb: f64,
    s_gain: f64,
    a_gain: f64,
    mode_rarity: f64,
    level_rarity: f64,
}

/// Parameters controlling Phase-2 continuous deepening selection.
#[derive(Debug, Clone, Copy)]
pub struct DeepenBatchConfig {
    pub budget: usize,
    pub promote_games: u32,
    pub max_cell_games: u32,
    pub frontier_alpha: f64,
    pub seed: u64,
    pub is_neural: bool,
}

fn normalize_vals(vals: &[f64]) -> Vec<f64> {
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

/// Selects the next batch of active High-fidelity cells below `max_cell_games` using
/// Multi-style frontier focus (`frontier_alpha`, e.g. `0.75`) plus uncertainty and
/// under-sampled mode/axis-level coverage equalization (`1 - frontier_alpha`).
pub fn select_deepen_batch(
    space: &MultiModeFactorSpace,
    surrogate: &MultiModeSurrogate,
    records: &HashMap<MultiModeCellId, EvaluatedCellRecord>,
    states: &HashMap<String, PersistedCellEvalState>,
    active_mask: Option<&MultiModeActiveMask>,
    cfg: &DeepenBatchConfig,
) -> Result<Vec<(MultiModeCellId, u32)>> {
    if cfg.budget == 0 {
        return Ok(Vec::new());
    }
    let alpha = cfg.frontier_alpha.clamp(0.0, 1.0);
    let mut active_high: Vec<&EvaluatedCellRecord> = Vec::new();
    let mut mode_games = vec![0u64; space.mode_count()];
    let mut level_games: HashMap<(usize, String, String), u64> = HashMap::new();
    for rec in records.values() {
        if rec.fidelity != EvalFidelity::High
            || active_mask.is_some_and(|m| !m.is_cell_active(rec.cell))
        {
            continue;
        }
        let g = states
            .get(&rec.config_id)
            .and_then(|s| s.primary_games(cfg.is_neural).ok().flatten())
            .or(rec.high_games)
            .unwrap_or(cfg.promote_games);
        mode_games[rec.cell.mode_idx] = mode_games[rec.cell.mode_idx].saturating_add(u64::from(g));
        if let Ok(lvls) = space.cell_axis_levels(rec.cell) {
            for (ax, lv) in lvls {
                *level_games.entry((rec.cell.mode_idx, ax, lv)).or_insert(0) += u64::from(g);
            }
        }
        active_high.push(rec);
    }

    let pareto_input: Vec<(MultiModeCellId, f64, f64)> = active_high
        .iter()
        .map(|r| (r.cell, r.score, r.audience.solo_bgg))
        .collect();
    let global_pareto: HashSet<MultiModeCellId> =
        compute_multi_mode_pareto(&pareto_input, 40.0, 5.5)
            .points
            .into_iter()
            .filter(|p| p.is_pareto)
            .map(|p| p.cell)
            .collect();

    let mut mode_top_k: HashSet<MultiModeCellId> = HashSet::new();
    for m_idx in 0..space.mode_count() {
        let m_recs: Vec<&EvaluatedCellRecord> = active_high
            .iter()
            .copied()
            .filter(|r| r.cell.mode_idx == m_idx)
            .collect();
        if m_recs.is_empty() {
            continue;
        }
        let sc_n = normalize_vals(&m_recs.iter().map(|r| r.score).collect::<Vec<_>>());
        let ap_n = normalize_vals(
            &m_recs
                .iter()
                .map(|r| r.audience.solo_bgg)
                .collect::<Vec<_>>(),
        );
        let mut ranked: Vec<(f64, MultiModeCellId)> = m_recs
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let sd = surrogate
                    .predict_cell(space, r.cell)
                    .map_or(0.0, |p| p.score_sd);
                (sc_n[i] + ap_n[i] + 0.02 * sd, r.cell)
            })
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        for (_, cell) in ranked.into_iter().take(MODE_FRONTIER_TOP_K) {
            mode_top_k.insert(cell);
        }
    }

    let mut eligible = Vec::new();
    for rec in active_high {
        let Some(state) = states.get(&rec.config_id) else {
            continue;
        };
        let Some(cur_games) = state.primary_games(cfg.is_neural)? else {
            continue;
        };
        let Some(next_games) = next_rung_games(cur_games, cfg.promote_games, cfg.max_cell_games)
        else {
            continue;
        };
        let post = surrogate.predict_cell(space, rec.cell)?;
        let shrink_frac = 1.0 - (f64::from(cur_games) / f64::from(next_games)).sqrt();
        let mode_rarity = 1.0 / (mode_games[rec.cell.mode_idx] as f64 + 1.0).sqrt();
        let level_rarity = match space.cell_axis_levels(rec.cell) {
            Ok(lvls) if !lvls.is_empty() => {
                let n_ax = lvls.len() as f64;
                let sum: f64 = lvls
                    .into_iter()
                    .map(|(ax, lv)| {
                        let cnt = level_games
                            .get(&(rec.cell.mode_idx, ax, lv))
                            .copied()
                            .unwrap_or(0);
                        1.0 / (cnt as f64 + 1.0).sqrt()
                    })
                    .sum();
                sum / n_ax
            }
            Ok(_) | Err(_) => mode_rarity,
        };
        eligible.push(Eligible {
            cell: rec.cell,
            cur_games,
            next_games,
            s_ucb: rec.score + post.score_sd,
            a_ucb: rec.audience.solo_bgg + post.appeal_sd,
            s_gain: post.score_sd * shrink_frac,
            a_gain: post.appeal_sd * shrink_frac,
            mode_rarity,
            level_rarity,
        });
    }
    if eligible.is_empty() {
        return Ok(Vec::new());
    }

    let s_ucb_n = normalize_vals(&eligible.iter().map(|e| e.s_ucb).collect::<Vec<_>>());
    let a_ucb_n = normalize_vals(&eligible.iter().map(|e| e.a_ucb).collect::<Vec<_>>());
    let s_gain_n = normalize_vals(&eligible.iter().map(|e| e.s_gain).collect::<Vec<_>>());
    let a_gain_n = normalize_vals(&eligible.iter().map(|e| e.a_gain).collect::<Vec<_>>());
    let mr_n = normalize_vals(&eligible.iter().map(|e| e.mode_rarity).collect::<Vec<_>>());
    let lr_n = normalize_vals(&eligible.iter().map(|e| e.level_rarity).collect::<Vec<_>>());

    let mut frontier_ranked: Vec<Ranked> = Vec::with_capacity(eligible.len());
    let mut coverage_ranked: Vec<Ranked> = Vec::with_capacity(eligible.len());
    for (i, e) in eligible.iter().enumerate() {
        let se_gain = f64::midpoint(s_gain_n[i], a_gain_n[i]);
        let exploit = f64::midpoint(s_ucb_n[i], a_ucb_n[i])
            + if global_pareto.contains(&e.cell) {
                0.35
            } else {
                0.0
            }
            + if mode_top_k.contains(&e.cell) {
                0.25
            } else {
                0.0
            };
        let th = tie_hash(cfg.seed, e.cell);
        frontier_ranked.push((
            0.65 * exploit + 0.35 * se_gain,
            e.cur_games,
            th,
            e.cell,
            e.next_games,
        ));
        coverage_ranked.push((
            0.50 * se_gain + 0.25 * mr_n[i] + 0.25 * lr_n[i],
            e.cur_games,
            th,
            e.cell,
            e.next_games,
        ));
    }
    let cmp = |a: &Ranked, b: &Ranked| {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.cmp(&b.3))
    };
    frontier_ranked.sort_by(cmp);
    coverage_ranked.sort_by(cmp);

    let frontier_quota = ((cfg.budget as f64) * alpha).round() as usize;
    let mut chosen = HashSet::with_capacity(cfg.budget);
    let mut out = Vec::with_capacity(cfg.budget.min(eligible.len()));
    for &(_, _, _, cell, next_games) in &frontier_ranked {
        if out.len() >= frontier_quota || out.len() >= cfg.budget {
            break;
        }
        if chosen.insert(cell) {
            out.push((cell, next_games));
        }
    }
    for &(_, _, _, cell, next_games) in &coverage_ranked {
        if out.len() >= cfg.budget {
            break;
        }
        if chosen.insert(cell) {
            out.push((cell, next_games));
        }
    }
    Ok(out)
}
