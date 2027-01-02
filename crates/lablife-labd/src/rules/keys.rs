//! Centralized config-key delegation (`lablife_lab::surrogate`), Pareto frontier computation,
//! and bounded UI summary stratification over typed `JointSummaryRecord` values.

use super::model::JointSummaryRecord;
use crate::cache::{FileStamp, RulesSnapshotKey};
use lablife_core::{AxisId, canonical_axis_catalog};
pub use lablife_lab::surrogate::{
    enumerate_active_one_edit_keys, format_opt_config_key, parse_config_key_axes,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};

fn record_axis_value(rec: &JointSummaryRecord, axis: AxisId) -> &str {
    match axis {
        AxisId::Board => &rec.axes.board,
        AxisId::HazardMove => &rec.axes.hazard_move,
        AxisId::FreshHex => &rec.axes.fresh_hex,
        AxisId::GoalSwap => &rec.axes.goal_swap,
        AxisId::SanctuarySlot => &rec.axes.sanctuary_slot,
        AxisId::SanctuaryMode => &rec.axes.sanctuary_mode,
        AxisId::Luck => &rec.axes.luck,
        AxisId::Philosophy => &rec.axes.philosophy_mode,
        AxisId::Command => &rec.axes.command,
        AxisId::Stealth => &rec.axes.stealth_mode,
        AxisId::Charm => &rec.axes.charm_mode,
        AxisId::Chapters => &rec.axes.chapters_mode,
        AxisId::SideHustle => &rec.axes.side_hustle_mode,
        AxisId::GreedReinvention => &rec.axes.greed_reinvention,
    }
}

fn is_axis_active_for_slot(axis: AxisId, sanctuary_slot: &str) -> bool {
    match axis {
        AxisId::SanctuaryMode => sanctuary_slot != "none",
        AxisId::Luck => sanctuary_slot != "luck",
        AxisId::Philosophy => sanctuary_slot != "philosophy",
        AxisId::Board
        | AxisId::HazardMove
        | AxisId::FreshHex
        | AxisId::GoalSwap
        | AxisId::SanctuarySlot
        | AxisId::Command
        | AxisId::Stealth
        | AxisId::Charm
        | AxisId::Chapters
        | AxisId::SideHustle
        | AxisId::GreedReinvention => true,
    }
}

/// Returns `true` when `rec` falls inside `active_sweep.axes` (matching conditional sanctuary
/// activation and using canonical axis defaults for omitted optional axes). Returns `false` when
/// `active_sweep` is absent or malformed so callers never treat missing sweep metadata as a match.
#[must_use]
pub(crate) fn matches_active_sweep_config(
    rec: &JointSummaryRecord,
    active_sweep: Option<&Value>,
) -> bool {
    let Some(axes_obj) = active_sweep
        .and_then(|v| v.get("axes"))
        .and_then(Value::as_object)
    else {
        return false;
    };
    let catalog = canonical_axis_catalog();
    let slot = rec.axes.sanctuary_slot.as_str();
    for spec in &catalog.axes {
        if !is_axis_active_for_slot(spec.id, slot) {
            continue;
        }
        let raw_val = record_axis_value(rec, spec.id);
        let rec_val = if raw_val.is_empty() {
            spec.default_value
        } else {
            raw_val
        };
        let allowed = axes_obj
            .get(spec.sweep_key)
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty());
        if let Some(arr) = allowed {
            if !arr.iter().any(|v| v.as_str() == Some(rec_val)) {
                return false;
            }
        } else if matches!(
            spec.id,
            AxisId::FreshHex
                | AxisId::GoalSwap
                | AxisId::Philosophy
                | AxisId::Stealth
                | AxisId::Charm
                | AxisId::Chapters
                | AxisId::SideHustle
                | AxisId::GreedReinvention
        ) && rec_val != spec.default_value
        {
            return false;
        }
    }
    true
}

fn format_file_stamp(st: FileStamp) -> String {
    format!(
        "{:x}:{}:{}.{}",
        st.inode.ino, st.len, st.mtime_sec, st.mtime_nsec
    )
}

/// Deterministic version token changing whenever SQLite `publishSeq`, DB/WAL stat identity,
/// or the live `bgg-cqr-runtime-model.json` fingerprint/stat identity changes.
#[must_use]
pub(crate) fn format_rules_snapshot_version(key: &RulesSnapshotKey) -> String {
    let main = format_file_stamp(key.wal_stamp.main);
    let wal = key
        .wal_stamp
        .wal
        .map_or_else(|| "none".to_owned(), format_file_stamp);
    let cqr_fp = key.cqr_model_fp.as_deref().unwrap_or("none");
    let cqr_st = key
        .cqr_model_stamp
        .as_ref()
        .map_or_else(|| "none".to_owned(), |(_, st)| format_file_stamp(*st));
    format!("p{}:{main}/{wal}:{cqr_fp}@{cqr_st}", key.publish_seq)
}

/// Typed 2D Pareto frontier maximizing `(ai.eb5 || ai.eb246)` and `(cqrBgg || coalition)`.
#[must_use]
pub(crate) fn compute_pareto_frontier_keys_typed<'a>(
    records: impl IntoIterator<Item = &'a JointSummaryRecord>,
) -> HashSet<String> {
    let mut pts: Vec<(&str, f64, f64)> = records
        .into_iter()
        .filter_map(|r| {
            if !r.coherent || !r.ok_all {
                return None;
            }
            let x = r.ai.pareto_x()?;
            let y = r.audience.pareto_y()?;
            Some((r.key.as_str(), x, y))
        })
        .collect();
    pts.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| b.2.total_cmp(&a.2)));
    let mut frontier = HashSet::new();
    let mut max_y = f64::NEG_INFINITY;
    for (k, _, y) in pts {
        if y > max_y + 1e-9 {
            max_y = y;
            frontier.insert(k.to_owned());
        }
    }
    frontier
}

/// Computes the 2D Pareto frontier maximizing `(ai.eb5 || ai.eb246)` and `(cqrBgg || coalition)`.
#[must_use]
pub fn compute_pareto_frontier_keys(records: &[Value]) -> HashSet<String> {
    let typed: Vec<JointSummaryRecord> = records
        .iter()
        .filter_map(|v| serde_json::from_value(v.clone()).ok())
        .collect();
    compute_pareto_frontier_keys_typed(&typed)
}

fn push_unique_typed(
    chosen: &mut Vec<JointSummaryRecord>,
    seen: &mut HashSet<String>,
    max_records: usize,
    r: &JointSummaryRecord,
) {
    if chosen.len() < max_records && seen.insert(r.key.clone()) {
        chosen.push(r.clone());
    }
}

fn fill_board_balanced_quota(
    chosen: &mut Vec<JointSummaryRecord>,
    seen: &mut HashSet<String>,
    ranked: &[&JointSummaryRecord],
    quota_limit: usize,
    max_records: usize,
    only_active: Option<&HashSet<String>>,
) {
    let target_len = chosen.len().saturating_add(quota_limit).min(max_records);
    let per_board_quota = ((target_len.saturating_sub(chosen.len())) / 6).max(40);
    let mut board_counts: HashMap<&str, usize> = HashMap::new();
    for r in ranked {
        if chosen.len() >= target_len {
            break;
        }
        if !(r.coherent && r.ok_all) {
            continue;
        }
        if let Some(active_set) = only_active
            && !active_set.contains(&r.key)
        {
            continue;
        }
        let board = if r.axes.board.is_empty() {
            "open"
        } else {
            r.axes.board.as_str()
        };
        let cnt = board_counts.entry(board).or_insert(0);
        if *cnt < per_board_quota {
            *cnt += 1;
            push_unique_typed(chosen, seen, max_records, r);
        }
    }
    for r in ranked {
        if chosen.len() >= target_len {
            break;
        }
        if let Some(active_set) = only_active
            && !active_set.contains(&r.key)
        {
            continue;
        }
        if !r.is_surrogate() {
            push_unique_typed(chosen, seen, max_records, r);
        }
    }
}

/// Typed bounded stratified UI subset preserving `priority_key` first, then all pinned/Pareto
/// keys (global + active-sweep frontiers), a dedicated quota of top active-sweep measured
/// configs, per-board top historical measured configs, and representative scatter cloud.
#[must_use]
pub(crate) fn select_ui_summary_records_with_sweep_typed<S: std::hash::BuildHasher>(
    records: &[JointSummaryRecord],
    pinned_keys: &HashSet<String, S>,
    priority_key: Option<&str>,
    active_sweep: Option<&Value>,
    max_records: usize,
) -> Vec<JointSummaryRecord> {
    if records.len() <= max_records {
        return records.to_vec();
    }
    let mut chosen: Vec<JointSummaryRecord> = Vec::with_capacity(max_records);
    let mut seen: HashSet<String> = HashSet::with_capacity(max_records);

    if let Some(pk) = priority_key
        && let Some(top) = records.iter().find(|r| r.key == pk)
    {
        push_unique_typed(&mut chosen, &mut seen, max_records, top);
    }

    for r in records {
        if r.joint_pareto_std || pinned_keys.contains(&r.key) {
            push_unique_typed(&mut chosen, &mut seen, max_records, r);
        }
    }

    let mut ranked: Vec<&JointSummaryRecord> = records.iter().collect();
    ranked.sort_by(|a, b| b.joint_score_5p.total_cmp(&a.joint_score_5p));

    if active_sweep.is_some() {
        let active_keys: HashSet<String> = records
            .iter()
            .filter(|r| matches_active_sweep_config(r, active_sweep))
            .map(|r| r.key.clone())
            .collect();
        if !active_keys.is_empty() {
            let remaining = max_records.saturating_sub(chosen.len());
            let active_quota = remaining / 2;
            fill_board_balanced_quota(
                &mut chosen,
                &mut seen,
                &ranked,
                active_quota,
                max_records,
                Some(&active_keys),
            );
        }
    }

    let remaining = max_records.saturating_sub(chosen.len());
    fill_board_balanced_quota(
        &mut chosen,
        &mut seen,
        &ranked,
        remaining,
        max_records,
        None,
    );

    for r in &ranked {
        if chosen.len() >= max_records {
            break;
        }
        push_unique_typed(&mut chosen, &mut seen, max_records, r);
    }
    chosen
}

/// Typed bounded stratified UI subset preserving `priority_key` first, then all pinned/Pareto
/// keys, per-board top passing rulesets, and representative scatter cloud.
#[must_use]
pub(crate) fn select_ui_summary_records_typed<S: std::hash::BuildHasher>(
    records: &[JointSummaryRecord],
    pinned_keys: &HashSet<String, S>,
    priority_key: Option<&str>,
    max_records: usize,
) -> Vec<JointSummaryRecord> {
    select_ui_summary_records_with_sweep_typed(
        records,
        pinned_keys,
        priority_key,
        None,
        max_records,
    )
}

/// Slices up to `max_records` candidates for `/api/overview`, guaranteeing that `priority_key`
/// (e.g. `topConfigKey`) is included even when more than `max_records` Pareto entries precede it.
#[must_use]
pub(crate) fn select_overview_candidates<'a>(
    ui_records: &'a [JointSummaryRecord],
    priority_key: Option<&str>,
    max_records: usize,
) -> Vec<&'a JointSummaryRecord> {
    let cap = ui_records.len().min(max_records);
    let mut out: Vec<&'a JointSummaryRecord> = ui_records[..cap].iter().collect();
    if let Some(pk) = priority_key
        && !out.is_empty()
        && !out.iter().any(|r| r.key == pk)
        && let Some(top) = ui_records[cap..].iter().find(|r| r.key == pk)
        && let Some(last) = out.last_mut()
    {
        *last = top;
    }
    out
}

/// Selects up to `max_keys` tuner keys by first guaranteeing every focus key in `clean_focus`
/// and then round-robining 1-edit active-sweep neighbors fairly across all focus configs so
/// later focus configs are never starved by earlier ones.
#[must_use]
pub fn build_fair_tuner_wanted_keys(
    clean_focus: &[String],
    active_sweep: Option<&Value>,
    max_keys: usize,
) -> Vec<String> {
    if max_keys == 0 || clean_focus.is_empty() {
        return Vec::new();
    }
    let mut wanted_set = HashSet::with_capacity(max_keys);
    let mut wanted = Vec::with_capacity(max_keys);

    for fk in clean_focus {
        if wanted.len() >= max_keys {
            break;
        }
        if wanted_set.insert(fk.clone()) {
            wanted.push(fk.clone());
        }
    }

    let mut queues: Vec<VecDeque<String>> = clean_focus
        .iter()
        .map(|fk| enumerate_active_one_edit_keys(fk, active_sweep).into())
        .collect();

    while wanted.len() < max_keys {
        let mut progressed = false;
        for q in &mut queues {
            if wanted.len() >= max_keys {
                break;
            }
            while let Some(nk) = q.pop_front() {
                if wanted_set.insert(nk.clone()) {
                    wanted.push(nk);
                    progressed = true;
                    break;
                }
            }
        }
        if !progressed {
            break;
        }
    }

    wanted
}

/// Selects a bounded stratified UI subset preserving all pinned keys, per-board top passing
/// rulesets, and representative scatter cloud.
#[must_use]
pub fn select_ui_summary_records<S: std::hash::BuildHasher>(
    records: &[Value],
    pinned_keys: &HashSet<String, S>,
    max_records: usize,
) -> Vec<Value> {
    let typed: Vec<JointSummaryRecord> = records
        .iter()
        .filter_map(|v| serde_json::from_value(v.clone()).ok())
        .collect();
    select_ui_summary_records_typed(&typed, pinned_keys, None, max_records)
        .into_iter()
        .filter_map(|r| serde_json::to_value(r).ok())
        .collect()
}

#[cfg(test)]
#[path = "keys_tests.rs"]
mod tests;
