//! Centralized config-key delegation (`lablife_lab::surrogate`), Pareto frontier computation,
//! and bounded UI summary stratification over typed `JointSummaryRecord` values.

use crate::cache::{FileStamp, RulesSnapshotKey};
use crate::rules_model::JointSummaryRecord;
pub use lablife_lab::surrogate::{
    enumerate_active_one_edit_keys, format_opt_config_key, parse_config_key_axes,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};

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
            if !r.coherent || !r.ok_all || r.axes.hazards == "none" {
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

/// Typed bounded stratified UI subset preserving `priority_key` first, then all pinned/Pareto
/// keys, per-board top passing rulesets, and representative scatter cloud.
#[must_use]
pub(crate) fn select_ui_summary_records_typed<S: std::hash::BuildHasher>(
    records: &[JointSummaryRecord],
    pinned_keys: &HashSet<String, S>,
    priority_key: Option<&str>,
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

    let per_board_quota = ((max_records.saturating_sub(chosen.len())) / 6).max(80);
    let mut board_counts: HashMap<&str, usize> = HashMap::new();
    for r in &ranked {
        if chosen.len() >= max_records {
            break;
        }
        if !(r.coherent && r.ok_all) {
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
            push_unique_typed(&mut chosen, &mut seen, max_records, r);
        }
    }

    for r in &ranked {
        if chosen.len() >= max_records {
            break;
        }
        push_unique_typed(&mut chosen, &mut seen, max_records, r);
    }
    chosen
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
