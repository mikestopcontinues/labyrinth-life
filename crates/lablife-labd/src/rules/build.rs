//! CPU-heavy blocking assembly for `/api/rules` snapshots (up to 12,000-row SQLite JSON column
//! parsing + active-sweep backfill, CQR v3 enrichment, dual Pareto frontier computation, UI
//! stratification, and JSON serialization) executed on Tokio's blocking thread pool.

use super::keys::{
    compute_pareto_frontier_keys_typed, format_rules_snapshot_version, matches_active_sweep_config,
    select_overview_candidates, select_ui_summary_records_with_sweep_typed,
};
use super::model::{JointConfigDetailRecord, JointSummaryRecord};
use super::synth::enrich_summary_record_with_cqr;
use crate::cache::{RulesSnapshot, RulesSnapshotKey};
use crate::error::LabdResult;
use crate::manifest::MP_SQLITE_FILENAME;
use axum::body::Bytes;
use lablife_audience::BggCqrModelV3;
use lablife_store::mp::SqliteConfigSummaryRow;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub(crate) struct ParsedRulesPool {
    pub records: Vec<JointSummaryRecord>,
    pub pinned: HashSet<String>,
    pub default_key: Option<String>,
}

/// Counts distinct `key` values across `pareto_rows` and `measured_rows` up to `cap`
/// without deserializing any JSON columns.
pub(crate) fn count_unique_keys_capped(
    pareto_rows: &[SqliteConfigSummaryRow],
    measured_rows: &[SqliteConfigSummaryRow],
    cap: usize,
) -> usize {
    let mut seen = HashSet::with_capacity((pareto_rows.len() + measured_rows.len()).min(cap));
    for row in pareto_rows.iter().chain(measured_rows.iter()) {
        if seen.len() >= cap {
            break;
        }
        seen.insert(row.key.as_str());
    }
    seen.len()
}

/// Parses summary rows (chaining `active_rows` ahead of `measured_rows` so active-sweep rows
/// ranked below the global cap in 50k+ row DBs are never dropped), enriches with CQR v3,
/// computes global and active Pareto frontiers, and identifies `default_key`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn parse_and_rank_rules_rows(
    pareto_rows: &[SqliteConfigSummaryRow],
    active_rows: &[SqliteConfigSummaryRow],
    measured_rows: &[SqliteConfigSummaryRow],
    surr_rows: &[SqliteConfigSummaryRow],
    cqr_model: Option<&BggCqrModelV3>,
    trust_cqr: bool,
    top_config_key: Option<&str>,
    active_sweep: Option<&Value>,
    max_ui_summary_records: usize,
    max_client_summary_records: usize,
) -> ParsedRulesPool {
    let est_cap = (pareto_rows.len() + active_rows.len() + measured_rows.len() + surr_rows.len())
        .min(max_ui_summary_records);
    let mut seen = HashSet::with_capacity(est_cap);
    let mut records = Vec::with_capacity(est_cap);

    for row in pareto_rows
        .iter()
        .chain(active_rows.iter())
        .chain(measured_rows.iter())
        .chain(surr_rows.iter())
    {
        if records.len() >= max_ui_summary_records {
            break;
        }
        if let Some(mut rec) = JointSummaryRecord::parse_from_summary_row(row)
            && seen.insert(rec.key.clone())
        {
            enrich_summary_record_with_cqr(&mut rec, cqr_model, trust_cqr);
            records.push(rec);
        }
    }

    let frontier_keys = compute_pareto_frontier_keys_typed(&records);
    let mut pinned = frontier_keys.clone();
    for board in ["open", "pm18"] {
        pinned.extend(compute_pareto_frontier_keys_typed(
            records.iter().filter(|r| r.axes.board == board),
        ));
    }
    if active_sweep.is_some() {
        let active_records: Vec<&JointSummaryRecord> = records
            .iter()
            .filter(|r| matches_active_sweep_config(r, active_sweep))
            .collect();
        pinned.extend(compute_pareto_frontier_keys_typed(
            active_records.iter().copied(),
        ));
        for board in ["open", "pm18"] {
            pinned.extend(compute_pareto_frontier_keys_typed(
                active_records
                    .iter()
                    .copied()
                    .filter(|r| r.axes.board == board),
            ));
        }
        if let Some(top_active) = active_records
            .iter()
            .copied()
            .filter(|r| !r.is_surrogate())
            .max_by(|a, b| a.joint_score_5p.total_cmp(&b.joint_score_5p))
        {
            pinned.insert(top_active.key.clone());
        }
    }
    if let Some(top_hist) = records
        .iter()
        .filter(|r| !r.is_surrogate())
        .max_by(|a, b| a.joint_score_5p.total_cmp(&b.joint_score_5p))
    {
        pinned.insert(top_hist.key.clone());
    }
    for r in &mut records {
        r.joint_pareto_std = frontier_keys.contains(&r.key);
    }

    if let Some(tk) = top_config_key {
        pinned.insert(tk.to_owned());
    }
    if let Some(first) = records.first() {
        pinned.insert(first.key.clone());
    }

    let default_key = top_config_key.map(ToOwned::to_owned).or_else(|| {
        select_ui_summary_records_with_sweep_typed(
            &records,
            &pinned,
            None,
            active_sweep,
            max_client_summary_records,
        )
        .first()
        .map(|r| r.key.clone())
    });

    ParsedRulesPool {
        records,
        pinned,
        default_key,
    }
}

/// Stratifies UI records, constructs `overview_ruleset`, and serializes the full `/api/rules`
/// JSON `Bytes` (intended for `tokio::task::spawn_blocking`).
pub(crate) fn finalize_rules_snapshot(
    pool: &ParsedRulesPool,
    meta: &HashMap<String, String>,
    initial_details: HashMap<String, JointConfigDetailRecord>,
    top_config_key: Option<String>,
    snap_key: &RulesSnapshotKey,
    max_client_summary_records: usize,
    cacheable: bool,
) -> LabdResult<Arc<RulesSnapshot>> {
    let active_sweep = meta
        .get("activeSweepConfigJson")
        .and_then(|s| serde_json::from_str::<Value>(s).ok());
    let ui_records = select_ui_summary_records_with_sweep_typed(
        &pool.records,
        &pool.pinned,
        top_config_key.as_deref(),
        active_sweep.as_ref(),
        max_client_summary_records,
    );
    let default_key = top_config_key.or_else(|| ui_records.first().map(|r| r.key.clone()));

    let mut details_map = Map::new();
    for (k, v) in initial_details {
        details_map.insert(k, serde_json::to_value(v)?);
    }

    let bayesian_run = meta
        .get("bayesianRunJson")
        .and_then(|s| serde_json::from_str::<Value>(s).ok());
    let model_name = meta.get("model").cloned();
    let generated_at = meta.get("generatedAt").cloned();

    let snapshot_version = format_rules_snapshot_version(snap_key);
    let initial_details_val = Value::Object(details_map);
    let overview_candidates =
        select_overview_candidates(&ui_records, default_key.as_deref(), &pool.pinned, 240);
    let overview_ruleset = json!({
        "ready": true,
        "epoch": "mp",
        "model": model_name,
        "generatedAt": generated_at,
        "snapshotVersion": snapshot_version,
        "bayesianRun": bayesian_run,
        "defaultKey": default_key,
        "candidates": overview_candidates,
        "initialDetails": initial_details_val,
    });
    let payload = json!({
        "ready": true,
        "epoch": "mp",
        "availableEpochs": ["mp"],
        "bayesianRun": bayesian_run,
        "model": model_name,
        "sourceFile": MP_SQLITE_FILENAME,
        "records": ui_records,
        "topPeakKey": default_key,
        "initialDetails": initial_details_val,
        "activeSweepConfig": active_sweep,
        "generatedAt": generated_at,
        "snapshotVersion": snapshot_version,
    });
    let raw_json = Bytes::from(serde_json::to_vec(&payload)?);
    Ok(RulesSnapshot::new(raw_json, overview_ruleset, cacheable))
}
