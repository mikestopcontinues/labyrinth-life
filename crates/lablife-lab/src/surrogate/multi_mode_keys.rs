//! Bijective key escaping and generic single-knob counterfactual diffing for
//! [`super::multi_mode_space::MultiModeFactorSpace`] and historical solo SQLite configs.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Single-axis counterfactual difference between two named configurations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SingleKnobDiff {
    pub candidate_id: String,
    pub axis_name: String,
    pub from_level: String,
    pub to_level: String,
}

pub(super) fn escape_key_part(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' | '|' | '=' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Splits `input` on unescaped occurrences of `delim`, preserving escape sequences so a
/// subsequent [`split_escaped_pair`] can unambiguously split and unescape keys/values.
pub(super) fn split_escaped(input: &str, delim: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut escaped = false;
    for ch in input.chars() {
        if escaped {
            cur.push('\\');
            cur.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == delim {
            parts.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    if escaped {
        cur.push('\\');
    }
    parts.push(cur);
    parts
}

pub(super) fn split_escaped_pair(input: &str, delim: char) -> Option<(String, String)> {
    let mut left = String::new();
    let mut right = String::new();
    let mut escaped = false;
    let mut seen_delim = false;
    for ch in input.chars() {
        if escaped {
            if seen_delim {
                right.push(ch);
            } else {
                left.push(ch);
            }
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == delim && !seen_delim {
            seen_delim = true;
        } else if seen_delim {
            right.push(ch);
        } else {
            left.push(ch);
        }
    }
    if !seen_delim || escaped {
        return None;
    }
    Some((left, right))
}

/// Finds all exact 1-edit single-knob counterfactual neighbors of `target_axes` among
/// arbitrary labeled candidate configurations (e.g. historical solo SQLite rows).
///
/// Two configs match iff they have the exact same axis key set and differ in exactly 1 value.
#[must_use]
pub fn find_single_knob_neighbors(
    target_axes: &BTreeMap<String, String>,
    candidates: &[(String, BTreeMap<String, String>)],
) -> Vec<SingleKnobDiff> {
    let mut out = Vec::new();
    for (cand_id, cand_axes) in candidates {
        if cand_axes.len() != target_axes.len() {
            continue;
        }
        let mut diff: Option<(&String, &String, &String)> = None;
        let mut valid = true;
        for (axis, from_val) in target_axes {
            let Some(to_val) = cand_axes.get(axis) else {
                valid = false;
                break;
            };
            if from_val != to_val {
                if diff.is_some() {
                    valid = false;
                    break;
                }
                diff = Some((axis, from_val, to_val));
            }
        }
        if valid && let Some((axis_name, from_level, to_level)) = diff {
            out.push(SingleKnobDiff {
                candidate_id: cand_id.clone(),
                axis_name: axis_name.clone(),
                from_level: from_level.clone(),
                to_level: to_level.clone(),
            });
        }
    }
    out.sort_by(|a, b| {
        a.axis_name
            .cmp(&b.axis_name)
            .then_with(|| a.to_level.cmp(&b.to_level))
            .then_with(|| a.candidate_id.cmp(&b.candidate_id))
    });
    out
}
