//! Atomic JSON status sidecar (`<db-stem>-status.json`, e.g. `solo-bayes-wave6-status.json`)
//! summarizing cross-mode progress, Pareto frontier, 1-mode vs. 2-mode shared-box portfolio
//! uplift, and multi-fidelity residuals.

use super::eval_cell::EvaluatedCellRecord;
use anyhow::Result;
use jiff::Timestamp;
use lablife_audience::solo::{
    DEFAULT_PAIR_RULES_OVERHEAD_BGG, SharedBoxPortfolioSummary, SoloPortfolioEntry,
    try_evaluate_shared_box_portfolio,
};
use lablife_lab::surrogate::{
    EvalFidelity, MultiModeActiveMask, MultiModeCellId, MultiModeFactorSpace, MultiModeSurrogate,
    compute_multi_mode_pareto,
};
use lablife_store::io::write_json_atomic;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModeStatusRow {
    pub mode_id: String,
    pub total_cells: usize,
    #[serde(default)]
    pub active_cells: usize,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub screened: usize,
    pub promoted: usize,
    pub calibration_pairs: usize,
    pub score_delta_mean: f64,
    pub score_delta_sd: f64,
    pub appeal_delta_mean: f64,
    pub appeal_delta_sd: f64,
    pub inversion_rate: f64,
    pub mean_high_minus_clb32: f64,
    #[serde(default)]
    pub deepened: usize,
    #[serde(default)]
    pub mean_high_games: f64,
    #[serde(default)]
    pub max_high_games: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParetoStatusEntry {
    pub mode_id: String,
    pub cell_key: String,
    pub label: String,
    pub fidelity: EvalFidelity,
    pub score: f64,
    pub appeal: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BayesStatusSnapshot {
    pub run_id: String,
    pub state: String,
    pub engine_mode: String,
    #[serde(default)]
    pub deck_mode: String,
    pub host: String,
    pub updated_at: String,
    pub iteration: usize,
    pub total_coherent_cells: usize,
    #[serde(default)]
    pub active_grid_size: usize,
    #[serde(default)]
    pub max_cell_games: u32,
    #[serde(default)]
    pub deepened_cells: usize,
    #[serde(default)]
    pub config_updated_at: Option<String>,
    #[serde(default)]
    pub enabled_modes: Vec<String>,
    #[serde(default)]
    pub warning: Option<String>,
    pub base_mp_bgg: f64,
    pub solo_voter_share: f64,
    pub modes: Vec<ModeStatusRow>,
    pub pareto_hypervolume: f64,
    pub pareto_frontier: Vec<ParetoStatusEntry>,
    pub portfolio: Option<SharedBoxPortfolioSummary>,
}

/// Reads an existing `<db-stem>-status.json` sidecar (returning `None` if missing or unreadable).
#[must_use]
pub fn read_existing_status(db_path: &Path) -> Option<BayesStatusSnapshot> {
    let raw = std::fs::read_to_string(status_path_for_db(db_path)).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Returns the default atomic status JSON sidecar path derived from `--db`'s file stem
/// (`<stem>-status.json`, so `solo-bayes-wave6.sqlite` never overwrites `solo-bayes-status.json`).
#[must_use]
pub fn status_path_for_db(db_path: &Path) -> PathBuf {
    let stem = db_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("solo-bayes");
    let filename = format!("{stem}-status.json");
    db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from(&filename), |p| p.join(&filename))
}

/// Run-level metadata required to serialize `solo-bayes-status.json`.
#[derive(Debug, Clone, Copy)]
pub struct StatusWriteCtx<'a> {
    pub db_path: &'a Path,
    pub run_id: &'a str,
    pub state: &'a str,
    pub engine_mode: &'a str,
    pub deck_mode: &'a str,
    pub host: &'a str,
    pub iteration: usize,
    pub base_mp_bgg: f64,
    pub solo_voter_share: f64,
    pub active_mask: Option<&'a MultiModeActiveMask>,
    pub config_updated_at: Option<&'a str>,
    pub warning: Option<&'a str>,
    pub promote_games: u32,
    pub max_cell_games: u32,
}

/// Builds and atomically writes `<db-stem>-status.json` next to `ctx.db_path`.
pub fn write_status_snapshot(
    ctx: &StatusWriteCtx<'_>,
    space: &MultiModeFactorSpace,
    surrogate: &MultiModeSurrogate,
    records: &HashMap<MultiModeCellId, EvaluatedCellRecord>,
) -> Result<BayesStatusSnapshot> {
    let StatusWriteCtx {
        db_path,
        run_id,
        state,
        engine_mode,
        deck_mode,
        host,
        iteration,
        base_mp_bgg,
        solo_voter_share,
        active_mask,
        config_updated_at,
        warning,
        promote_games,
        max_cell_games,
    } = *ctx;
    let mut modes = Vec::with_capacity(space.mode_count());
    let mut total_coherent_cells = 0usize;
    let mut total_deepened_cells = 0usize;
    let mut fallback_enabled_modes = Vec::with_capacity(space.mode_count());
    for m_idx in 0..space.mode_count() {
        let mode_id = space.mode_id(m_idx).unwrap_or("").to_owned();
        fallback_enabled_modes.push(mode_id.clone());
        let total_cells = space.enumerate_mode_cells(m_idx).len();
        total_coherent_cells += total_cells;
        let (enabled, active_cells) = active_mask.map_or((true, total_cells), |m| {
            (m.is_mode_enabled(m_idx), m.active_mode_cell_count(m_idx))
        });
        let screened = records.keys().filter(|c| c.mode_idx == m_idx).count();
        let promoted = records
            .values()
            .filter(|r| r.cell.mode_idx == m_idx && r.fidelity == EvalFidelity::High)
            .count();
        let (score_delta_mean, score_delta_sd) = surrogate.mode_score_delta(m_idx);
        let (appeal_delta_mean, appeal_delta_sd) = surrogate.mode_appeal_delta(m_idx);
        let high_deltas: Vec<(f64, bool)> = records
            .values()
            .filter(|r| r.cell.mode_idx == m_idx && r.fidelity == EvalFidelity::High)
            .filter_map(|r| Some((r.high_minus_clb32?, r.is_inverted?)))
            .collect();
        let (inversion_rate, mean_high_minus_clb32) = if high_deltas.is_empty() {
            (0.0, 0.0)
        } else {
            let n = high_deltas.len() as f64;
            let inv = high_deltas.iter().filter(|&&(_, i)| i).count() as f64 / n;
            let mean_d = high_deltas.iter().map(|&(d, _)| d).sum::<f64>() / n;
            (inv, mean_d)
        };
        let high_depths: Vec<u32> = records
            .values()
            .filter(|r| r.cell.mode_idx == m_idx && r.fidelity == EvalFidelity::High)
            .filter_map(|r| r.high_games)
            .collect();
        let deepened = high_depths.iter().filter(|&&g| g > promote_games).count();
        total_deepened_cells += deepened;
        let (mean_high_games, max_high_games) = if high_depths.is_empty() {
            (0.0, 0)
        } else {
            let sum: u64 = high_depths.iter().map(|&g| u64::from(g)).sum();
            let max_g = high_depths.iter().copied().max().unwrap_or(0);
            (sum as f64 / high_depths.len() as f64, max_g)
        };
        modes.push(ModeStatusRow {
            mode_id,
            total_cells,
            active_cells,
            enabled,
            screened,
            promoted,
            calibration_pairs: surrogate.pair_count(m_idx),
            score_delta_mean,
            score_delta_sd,
            appeal_delta_mean,
            appeal_delta_sd,
            inversion_rate,
            mean_high_minus_clb32,
            deepened,
            mean_high_games,
            max_high_games,
        });
    }
    let active_grid_size =
        active_mask.map_or(total_coherent_cells, MultiModeActiveMask::active_cell_count);
    let enabled_modes =
        active_mask.map_or(fallback_enabled_modes, |m| m.enabled_mode_ids().to_vec());

    let cands: Vec<(MultiModeCellId, f64, f64)> = records
        .values()
        .map(|r| (r.cell, r.score, r.audience.solo_bgg))
        .collect();
    let pareto = compute_multi_mode_pareto(&cands, 40.0, 5.5);
    let mut pareto_frontier: Vec<ParetoStatusEntry> = pareto
        .points
        .iter()
        .filter(|p| p.is_pareto)
        .filter_map(|p| {
            let rec = records.get(&p.cell)?;
            let cell_key = space.key_for_cell(p.cell).ok()?;
            Some(ParetoStatusEntry {
                mode_id: rec.archetype.clone(),
                cell_key,
                label: rec.label.clone(),
                fidelity: rec.fidelity,
                score: p.score,
                appeal: p.appeal,
            })
        })
        .collect();
    pareto_frontier.sort_by(|a, b| {
        b.appeal
            .total_cmp(&a.appeal)
            .then_with(|| b.score.total_cmp(&a.score))
    });

    // Prefer promoted High-fidelity records for portfolio recommendation; fall back to all if none yet.
    let high_entries: Vec<SoloPortfolioEntry> = records
        .values()
        .filter(|r| r.fidelity == EvalFidelity::High)
        .map(|r| SoloPortfolioEntry {
            config_id: r.config_id.clone(),
            archetype: r.archetype.clone(),
            audience: r.audience.clone(),
        })
        .collect();
    let portfolio_entries = if high_entries.is_empty() {
        records
            .values()
            .map(|r| SoloPortfolioEntry {
                config_id: r.config_id.clone(),
                archetype: r.archetype.clone(),
                audience: r.audience.clone(),
            })
            .collect()
    } else {
        high_entries
    };
    let portfolio = if portfolio_entries.is_empty() {
        None
    } else {
        Some(
            try_evaluate_shared_box_portfolio(
                &portfolio_entries,
                base_mp_bgg,
                solo_voter_share,
                DEFAULT_PAIR_RULES_OVERHEAD_BGG,
            )
            .map_err(|e| anyhow::anyhow!("portfolio evaluation failed: {e}"))?,
        )
    };

    let snapshot = BayesStatusSnapshot {
        run_id: run_id.to_owned(),
        state: state.to_owned(),
        engine_mode: engine_mode.to_owned(),
        deck_mode: deck_mode.to_owned(),
        host: host.to_owned(),
        updated_at: Timestamp::now().to_string(),
        iteration,
        total_coherent_cells,
        active_grid_size,
        max_cell_games,
        deepened_cells: total_deepened_cells,
        config_updated_at: config_updated_at.map(str::to_owned),
        enabled_modes,
        warning: warning.map(str::to_owned),
        base_mp_bgg,
        solo_voter_share,
        modes,
        pareto_hypervolume: pareto.hypervolume,
        pareto_frontier,
        portfolio,
    };
    let out_path = status_path_for_db(db_path);
    write_json_atomic(&out_path, &snapshot, true)?;
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::status_path_for_db;
    use std::path::{Path, PathBuf};

    #[test]
    fn status_path_for_db_derives_sidecar_from_db_stem() {
        assert_eq!(
            status_path_for_db(Path::new("/tmp/data/solo-bayes.sqlite")),
            PathBuf::from("/tmp/data/solo-bayes-status.json")
        );
        assert_eq!(
            status_path_for_db(Path::new("/tmp/data/solo-bayes-wave6.sqlite")),
            PathBuf::from("/tmp/data/solo-bayes-wave6-status.json")
        );
        assert_eq!(
            status_path_for_db(Path::new("solo-bayes-wave6.sqlite")),
            PathBuf::from("solo-bayes-wave6-status.json")
        );
    }
}
