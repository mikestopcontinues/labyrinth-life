//! Solo (1P) sweep SQLite WAL store (`runs`, `solo_runs`, `solo_configs`, `solo_evaluations`,
//! `solo_scores`, and `solo_ablations`) with `STRICT` tables, float-finiteness validation,
//! `RunMetadata` provenance embedding, and snapshot-transactional readers.

mod reader;
mod writer;

pub use reader::SoloSqliteReader;
pub use writer::SoloSqliteWriter;

use crate::error::{StoreError, StoreResult};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoloRunRow {
    pub run_id: String,
    pub started_at: String,
    pub git_sha: String,
    pub host: String,
    pub games_per_tier: i64,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoloConfigRow {
    pub config_id: String,
    pub archetype: String,
    pub label: String,
    pub is_control: bool,
    pub config_json: String,
}

#[derive(Debug, Clone)]
pub struct SoloEvalRow {
    pub run_id: String,
    pub config_id: String,
    pub agent_tier: String,
    pub num_games: i64,
    pub win_rate: f64,
    pub avg_turns: f64,
    pub avg_progress_norm: f64,
    pub zero_exit_rate: f64,
    pub pure_rotary_rate: f64,
    pub stall_rotary_rate: f64,
    pub unique_coord_ratio: f64,
    pub charm_cmd_pick_rate: f64,
    pub charm_cmd_offer_rate: f64,
    pub sanctuary_use_rate: f64,
    pub clutch_rate: f64,
    pub walking_dead_frac: f64,
    pub avg_q_gap: f64,
    pub avg_max_no_progress: f64,
    pub min_power_pick_rate: f64,
    pub defeat_reasons_json: String,
    pub power_offered_json: String,
    pub power_picked_json: String,
    pub mode_metrics_json: String,
}

#[derive(Debug, Clone)]
pub struct SoloScoreRow {
    pub run_id: String,
    pub config_id: String,
    pub total: f64,
    pub sk: f64,
    pub dr: f64,
    pub tn: f64,
    pub ae: f64,
    pub sf: f64,
    pub mn: f64,
    pub pass_phase0: bool,
    pub notes: String,
}

#[derive(Debug, Clone)]
pub struct SoloAblationRow {
    pub run_id: String,
    pub base_config_id: String,
    pub ablation_config_id: String,
    pub ablation_kind: String,
    pub win_rate_delta: f64,
    pub progress_delta: f64,
    pub policy_jsd: f64,
    pub num_seeds: i64,
}

/// Compact summary row returned by `SoloSqliteReader::read_summary_rows` (used by `lablife-solo-az summary`).
#[derive(Debug, Clone)]
pub struct SoloSummaryRow {
    pub archetype: String,
    pub label: String,
    pub total: f64,
    pub sk: f64,
    pub dr: f64,
    pub tn: f64,
    pub ae: f64,
    pub clb32_win_rate: Option<f64>,
}

/// Best non-control config per archetype inside a solo wave DB.
#[derive(Debug, Clone)]
pub struct SoloWaveArchRow {
    pub config_id: String,
    pub label: String,
    pub total: f64,
    pub sk: f64,
    pub dr: f64,
    pub tn: f64,
    pub ae: f64,
    pub sf: f64,
    pub mn: f64,
}

/// Tier evaluation projection used for wave convergence summary.
#[derive(Debug, Clone)]
pub struct SoloWaveEvalRow {
    pub agent_tier: String,
    pub win_rate: f64,
    pub mode_metrics_json: String,
}

/// Snapshot-consistent wave summary extracted inside one `BEGIN DEFERRED` transaction.
#[derive(Debug, Clone)]
pub struct SoloWaveSnapshot {
    pub games_per_tier: i64,
    pub counts_by_arch: HashMap<String, usize>,
    pub best_by_arch: HashMap<String, SoloWaveArchRow>,
    pub evals_by_config: HashMap<String, Vec<SoloWaveEvalRow>>,
}

/// Decoded evaluation row for `SoloDatasetSnapshot` (tolerating legacy DBs lacking `stall_rotary_rate`).
#[derive(Debug, Clone)]
pub struct SoloDatasetEvalRow {
    pub config_id: String,
    pub agent_tier: String,
    pub num_games: i64,
    pub win_rate: f64,
    pub avg_turns: f64,
    pub avg_progress_norm: f64,
    pub zero_exit_rate: f64,
    pub pure_rotary_rate: f64,
    pub stall_rotary_rate: Option<f64>,
    pub unique_coord_ratio: f64,
    pub charm_cmd_pick_rate: f64,
    pub charm_cmd_offer_rate: f64,
    pub sanctuary_use_rate: f64,
    pub clutch_rate: f64,
    pub walking_dead_frac: f64,
    pub avg_q_gap: f64,
    pub avg_max_no_progress: f64,
    pub min_power_pick_rate: f64,
    pub defeat_reasons_json: String,
    pub power_offered_json: String,
    pub power_picked_json: String,
    pub mode_metrics_json: String,
}

/// Joined config + score row inside `SoloDatasetSnapshot`.
#[derive(Debug, Clone)]
pub struct SoloDatasetConfigRow {
    pub config_id: String,
    pub archetype: String,
    pub label: String,
    pub is_control: bool,
    pub config_json: String,
    pub total: f64,
    pub sk: f64,
    pub dr: f64,
    pub tn: f64,
    pub ae: f64,
    pub sf: f64,
    pub mn: f64,
    pub pass_phase0: bool,
    pub notes: String,
}

/// Snapshot-consistent full solo dataset extracted inside one `BEGIN DEFERRED` transaction.
#[derive(Debug, Clone)]
pub struct SoloDatasetSnapshot {
    pub run: Option<SoloRunRow>,
    pub configs: Vec<SoloDatasetConfigRow>,
    pub evals: Vec<SoloDatasetEvalRow>,
    pub ablations: Vec<SoloAblationRow>,
}

/// Validates that every float in a `SoloEvalRow` is finite before writing to SQLite.
pub fn validate_solo_eval_finite(row: &SoloEvalRow) -> StoreResult<()> {
    let fields = [
        ("win_rate", row.win_rate),
        ("avg_turns", row.avg_turns),
        ("avg_progress_norm", row.avg_progress_norm),
        ("zero_exit_rate", row.zero_exit_rate),
        ("pure_rotary_rate", row.pure_rotary_rate),
        ("stall_rotary_rate", row.stall_rotary_rate),
        ("unique_coord_ratio", row.unique_coord_ratio),
        ("charm_cmd_pick_rate", row.charm_cmd_pick_rate),
        ("charm_cmd_offer_rate", row.charm_cmd_offer_rate),
        ("sanctuary_use_rate", row.sanctuary_use_rate),
        ("clutch_rate", row.clutch_rate),
        ("walking_dead_frac", row.walking_dead_frac),
        ("avg_q_gap", row.avg_q_gap),
        ("avg_max_no_progress", row.avg_max_no_progress),
        ("min_power_pick_rate", row.min_power_pick_rate),
    ];
    for (name, val) in fields {
        if !val.is_finite() {
            return Err(StoreError::Validation(format!(
                "non-finite {name}={val} in SoloEvalRow run={} config={} tier={}",
                row.run_id, row.config_id, row.agent_tier
            )));
        }
    }
    Ok(())
}

/// Validates that every float in a `SoloScoreRow` is finite before writing to SQLite.
pub fn validate_solo_score_finite(row: &SoloScoreRow) -> StoreResult<()> {
    let fields = [
        ("total", row.total),
        ("sk", row.sk),
        ("dr", row.dr),
        ("tn", row.tn),
        ("ae", row.ae),
        ("sf", row.sf),
        ("mn", row.mn),
    ];
    for (name, val) in fields {
        if !val.is_finite() {
            return Err(StoreError::Validation(format!(
                "non-finite {name}={val} in SoloScoreRow run={} config={}",
                row.run_id, row.config_id
            )));
        }
    }
    Ok(())
}

/// Validates that every float in a `SoloAblationRow` is finite before writing to SQLite.
pub fn validate_solo_ablation_finite(row: &SoloAblationRow) -> StoreResult<()> {
    let fields = [
        ("win_rate_delta", row.win_rate_delta),
        ("progress_delta", row.progress_delta),
        ("policy_jsd", row.policy_jsd),
    ];
    for (name, val) in fields {
        if !val.is_finite() {
            return Err(StoreError::Validation(format!(
                "non-finite {name}={val} in SoloAblationRow run={} base={} ablation={}",
                row.run_id, row.base_config_id, row.ablation_config_id
            )));
        }
    }
    Ok(())
}

/// Validates that every float across a full solo write batch (`evals`, `scores`, `ablations`)
/// is finite (no `NaN` or `±Inf`) BEFORE opening a write transaction.
pub fn validate_solo_snapshot_finite(
    evals: &[SoloEvalRow],
    scores: &[SoloScoreRow],
    ablations: &[SoloAblationRow],
) -> StoreResult<()> {
    for row in evals {
        validate_solo_eval_finite(row)?;
    }
    for row in scores {
        validate_solo_score_finite(row)?;
    }
    for row in ablations {
        validate_solo_ablation_finite(row)?;
    }
    Ok(())
}
