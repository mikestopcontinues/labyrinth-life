//! Centralized config-key delegation (`lablife_lab::surrogate`), Pareto frontier computation,
//! and bounded UI summary stratification.

pub use lablife_lab::surrogate::{
    enumerate_active_one_edit_keys, format_opt_config_key, parse_config_key_axes,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Computes the 2D Pareto frontier maximizing `(ai.eb5 || ai.eb246)` and `(cqrBgg || coalition)`.
#[must_use]
pub fn compute_pareto_frontier_keys(records: &[Value]) -> HashSet<String> {
    let mut pts: Vec<(&str, f64, f64)> = records
        .iter()
        .filter_map(|r| {
            let coh = r.get("coherent").and_then(Value::as_bool).unwrap_or(false);
            let ok = r.get("okAll").and_then(Value::as_bool).unwrap_or(false);
            let haz = r
                .get("axes")
                .and_then(|a| a.get("hazards"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if !coh || !ok || haz == "none" {
                return None;
            }
            let key = r.get("key").and_then(Value::as_str)?;
            let ai = r.get("ai")?;
            let x = ai
                .get("eb5")
                .or_else(|| ai.get("eb246"))
                .and_then(Value::as_f64)?;
            let aud = r.get("audience")?;
            let y = aud
                .get("cqrBgg")
                .or_else(|| aud.get("coalition"))
                .and_then(Value::as_f64)?;
            Some((key, x, y))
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

fn push_unique(
    chosen: &mut Vec<Value>,
    seen: &mut HashSet<String>,
    max_records: usize,
    r: &Value,
) {
    if chosen.len() >= max_records {
        return;
    }
    if let Some(k) = r.get("key").and_then(Value::as_str)
        && seen.insert(k.to_owned())
    {
        chosen.push(r.clone());
    }
}

/// Selects a bounded stratified UI subset preserving all pinned keys, per-board top passing
/// rulesets, and representative scatter cloud.
#[must_use]
pub fn select_ui_summary_records<S: std::hash::BuildHasher>(
    records: &[Value],
    pinned_keys: &HashSet<String, S>,
    max_records: usize,
) -> Vec<Value> {
    if records.len() <= max_records {
        return records.to_vec();
    }
    let mut chosen: Vec<Value> = Vec::with_capacity(max_records);
    let mut seen: HashSet<String> = HashSet::with_capacity(max_records);

    for r in records {
        let is_p = r
            .get("jointParetoStd")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let is_pin = r
            .get("key")
            .and_then(Value::as_str)
            .is_some_and(|k| pinned_keys.contains(k));
        if is_p || is_pin {
            push_unique(&mut chosen, &mut seen, max_records, r);
        }
    }

    let mut ranked: Vec<&Value> = records.iter().collect();
    ranked.sort_by(|a, b| {
        let sa = a
            .get("jointScore5p")
            .or_else(|| a.get("jointScore"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let sb = b
            .get("jointScore5p")
            .or_else(|| b.get("jointScore"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        sb.total_cmp(&sa)
    });

    let per_board_quota = ((max_records.saturating_sub(chosen.len())) / 6).max(80);
    let mut board_counts: HashMap<String, usize> = HashMap::new();
    for r in &ranked {
        if chosen.len() >= max_records {
            break;
        }
        let pass = r.get("coherent").and_then(Value::as_bool).unwrap_or(false)
            && r.get("okAll").and_then(Value::as_bool).unwrap_or(false);
        if !pass {
            continue;
        }
        let b = r
            .get("axes")
            .and_then(|a| a.get("board"))
            .and_then(Value::as_str)
            .unwrap_or("open");
        let cnt = board_counts.entry(b.to_owned()).or_insert(0);
        if *cnt < per_board_quota {
            *cnt += 1;
            push_unique(&mut chosen, &mut seen, max_records, r);
        }
    }

    for r in &ranked {
        if chosen.len() >= max_records {
            break;
        }
        push_unique(&mut chosen, &mut seen, max_records, r);
    }
    chosen
}
