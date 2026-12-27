//! Config-key parsing, active-sweep 1-edit neighbor enumeration, Pareto frontier computation,
//! and bounded UI summary stratification.

use lablife_audience::{RulesetAxes, count_rules_weight};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};

/// Parses a canonical 16-part `|`-delimited config key into `RulesetAxes`.
#[must_use]
pub fn parse_config_key_axes(key: &str) -> Option<RulesetAxes> {
    let parts: Vec<&str> = key.split('|').collect();
    if parts.len() < 10 {
        return None;
    }
    let board = parts[0].to_owned();
    let turn_order = parts[1].to_owned();
    let hazards = parts[2].to_owned();
    let void_rule = parts[3].to_owned();
    let hazard_move = parts[4].to_owned();
    let luck = parts[5].to_owned();
    let sanctuary_slot = parts[6].to_owned();
    let sanctuary_mode = parts[7].to_owned();
    let command = parts[8].to_owned();
    let know_how_override = parts[9].to_owned();
    let deck_exhaustion = parts.get(10).copied().unwrap_or("").to_owned();
    let move_steps = parts
        .get(11)
        .copied()
        .filter(|s| !s.is_empty())
        .unwrap_or("5")
        .to_owned();
    let power_use = parts
        .get(12)
        .copied()
        .filter(|s| !s.is_empty())
        .unwrap_or("mandatory")
        .to_owned();
    let fresh_hex = parts
        .get(13)
        .copied()
        .filter(|s| !s.is_empty())
        .unwrap_or("off")
        .to_owned();
    let goal_swap = parts
        .get(14)
        .copied()
        .filter(|s| !s.is_empty())
        .unwrap_or("blind-top")
        .to_owned();

    let mut axes = RulesetAxes {
        board,
        turn_order,
        hazards,
        void_rule,
        hazard_move,
        luck,
        sanctuary_slot,
        sanctuary_mode,
        command,
        rules_weight: 0,
        know_how_override,
        target_offset: 0,
        deck_exhaustion,
        move_steps,
        power_use,
        fresh_hex,
        goal_swap,
    };
    axes.rules_weight = count_rules_weight(&axes);
    Some(axes)
}

#[must_use]
pub fn format_opt_config_key(axes: &RulesetAxes) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|opt",
        axes.board,
        axes.turn_order,
        axes.hazards,
        axes.void_rule,
        axes.hazard_move,
        axes.luck,
        axes.sanctuary_slot,
        axes.sanctuary_mode,
        axes.command,
        axes.know_how_override,
        axes.deck_exhaustion,
        axes.move_steps,
        axes.power_use,
        axes.fresh_hex,
        axes.goal_swap,
    )
}

fn sweep_axis_list(sweep: Option<&Value>, axis: &str, fallback: &[&str]) -> Vec<String> {
    if let Some(arr) = sweep
        .and_then(|s| s.get("axes"))
        .and_then(|a| a.get(axis))
        .and_then(Value::as_array)
    {
        let vals: Vec<String> = arr
            .iter()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect();
        if !vals.is_empty() {
            return vals;
        }
    }
    fallback.iter().map(|s| (*s).to_owned()).collect()
}

/// Enumerates all 1-edit active-sweep neighbors of `focus_key`.
#[must_use]
pub fn enumerate_active_one_edit_keys(
    focus_key: &str,
    active_sweep: Option<&Value>,
) -> Vec<String> {
    let Some(base) = parse_config_key_axes(focus_key) else {
        return Vec::new();
    };
    let mut out = BTreeSet::new();
    let suffix = focus_key.rsplit('|').next().unwrap_or("opt");
    let make_key = |a: &RulesetAxes| -> String {
        format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{suffix}",
            a.board,
            a.turn_order,
            a.hazards,
            a.void_rule,
            a.hazard_move,
            a.luck,
            a.sanctuary_slot,
            a.sanctuary_mode,
            a.command,
            a.know_how_override,
            a.deck_exhaustion,
            a.move_steps,
            a.power_use,
            a.fresh_hex,
            a.goal_swap,
        )
    };

    for v in sweep_axis_list(active_sweep, "board", &["open", "pm18", "pm9"]) {
        let mut a = base.clone();
        a.board = v;
        out.insert(make_key(&a));
    }
    for v in sweep_axis_list(
        active_sweep,
        "turn_order",
        &["move-first", "play-then-move", "choice"],
    ) {
        let mut a = base.clone();
        a.turn_order = v;
        out.insert(make_key(&a));
    }
    for v in sweep_axis_list(
        active_sweep,
        "hazards",
        &["physical-only", "mismatch-only", "canonical", "all-three"],
    ) {
        let mut a = base.clone();
        a.hazards = v;
        out.insert(make_key(&a));
    }
    for v in sweep_axis_list(
        active_sweep,
        "void_rule",
        &["auto-replace", "optional-swap"],
    ) {
        let mut a = base.clone();
        a.void_rule = v;
        out.insert(make_key(&a));
    }
    for v in sweep_axis_list(
        active_sweep,
        "hazard_move",
        &["stop", "ricochet", "ricochet-walls-stop-void"],
    ) {
        let mut a = base.clone();
        a.hazard_move = v;
        out.insert(make_key(&a));
    }
    for v in sweep_axis_list(
        active_sweep,
        "luck",
        &["replace-hand", "draw2-keep3", "draw3-keep3", "top-deck-power"],
    ) {
        let mut a = base.clone();
        a.luck = v;
        out.insert(make_key(&a));
    }
    for v in sweep_axis_list(active_sweep, "command", &["canon3", "canon5", "hijack3"]) {
        let mut a = base.clone();
        a.command = v;
        out.insert(make_key(&a));
    }
    for v in sweep_axis_list(active_sweep, "deck_exhaustion", &["", "reshuffle", "no-reshuffle-sd"]) {
        let mut a = base.clone();
        a.deck_exhaustion = v;
        out.insert(make_key(&a));
    }
    for v in sweep_axis_list(active_sweep, "move_steps", &["5"]) {
        let mut a = base.clone();
        a.move_steps = v;
        out.insert(make_key(&a));
    }
    for v in sweep_axis_list(active_sweep, "power_use", &["mandatory", "optional"]) {
        let mut a = base.clone();
        a.power_use = v;
        out.insert(make_key(&a));
    }
    for v in sweep_axis_list(
        active_sweep,
        "fresh_hex",
        &["off", "once-per-turn", "exclude-turn-start"],
    ) {
        let mut a = base.clone();
        a.fresh_hex = v;
        out.insert(make_key(&a));
    }
    for v in sweep_axis_list(
        active_sweep,
        "goal_swap",
        &["blind-top", "draw2-pick1", "crossroads3"],
    ) {
        let mut a = base.clone();
        a.goal_swap = v;
        out.insert(make_key(&a));
    }

    let slots = sweep_axis_list(active_sweep, "sanctuary_slot", &["none", "know-how", "deviance"]);
    let modes = sweep_axis_list(
        active_sweep,
        "sanctuary_mode",
        &["none", "self-only", "self-and-perim", "self-or-perim"],
    );
    for slot in &slots {
        if slot == "none" {
            let mut a = base.clone();
            "none".clone_into(&mut a.sanctuary_slot);
            "none".clone_into(&mut a.sanctuary_mode);
            out.insert(make_key(&a));
        } else {
            for mode in &modes {
                if mode == "none" {
                    continue;
                }
                let mut a = base.clone();
                a.sanctuary_slot.clone_from(slot);
                a.sanctuary_mode.clone_from(mode);
                out.insert(make_key(&a));
            }
        }
    }

    out.remove(focus_key);
    out.into_iter().collect()
}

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
