//! Exact single-knob counterfactual neighbor computation across historical and live solo
//! SQLite configurations, reusing `lablife_lab::surrogate::find_single_knob_neighbors`.

use super::audience::pick_primary_tier_json;
use lablife_lab::surrogate::find_single_knob_neighbors;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// Single-axis counterfactual swap from a selected solo config to a verified 1-edit neighbor.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloSingleKnobSwap {
    pub axis: String,
    pub from_value: String,
    pub to_value: String,
    pub neighbor_config_id: String,
    pub neighbor_label: String,
    pub neighbor_is_control: bool,
    pub delta_solo_score: f64,
    pub delta_solo_bgg: Option<f64>,
    pub delta_win_rate: Option<f64>,
}

fn round4(val: f64) -> f64 {
    (val * 10_000.0).round() / 10_000.0
}

fn flatten_json_value(val: &Value, prefix: &str, out: &mut BTreeMap<String, String>) {
    match val {
        Value::Null => {
            out.insert(prefix.to_owned(), "null".to_owned());
        }
        Value::Bool(b) => {
            out.insert(prefix.to_owned(), b.to_string());
        }
        Value::Number(n) => {
            out.insert(prefix.to_owned(), n.to_string());
        }
        Value::String(s) => {
            out.insert(prefix.to_owned(), s.clone());
        }
        Value::Array(arr) => {
            if let Ok(encoded) = serde_json::to_string(arr) {
                out.insert(prefix.to_owned(), encoded);
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                if prefix == "archetype" && k == "archetype" {
                    continue;
                }
                let next_key = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                flatten_json_value(v, &next_key, out);
            }
        }
    }
}

/// Flattens `common.*` and `archetype.*` scalar/enum fields from a solo config's `config_json`
/// into a canonical sorted axis map suitable for `find_single_knob_neighbors`.
#[must_use]
pub fn flatten_solo_config_axes(config_json: &str) -> Option<BTreeMap<String, String>> {
    let parsed: Value = serde_json::from_str(config_json).ok()?;
    let obj = parsed.as_object()?;
    let mut out = BTreeMap::new();
    if let Some(common) = obj.get("common") {
        flatten_json_value(common, "common", &mut out);
    }
    if let Some(archetype) = obj.get("archetype") {
        flatten_json_value(archetype, "archetype", &mut out);
    }
    if out.is_empty() { None } else { Some(out) }
}

struct ConfigSwapMeta {
    config_id: String,
    label: String,
    is_control: bool,
    total_score: Option<f64>,
    solo_bgg: Option<f64>,
    win_rate: Option<f64>,
    axes: BTreeMap<String, String>,
}

fn finite_opt(val: Option<f64>) -> Option<f64> {
    val.filter(|v| v.is_finite())
}

/// Computes exact 1-knob counterfactual swaps grouped by archetype so candidates share
/// compatible axis schemas, keyed by `configId`.
#[must_use]
pub fn compute_single_knob_swaps_by_config<S: std::hash::BuildHasher>(
    configs: &[Value],
    config_jsons: &HashMap<String, String, S>,
) -> BTreeMap<String, Vec<SoloSingleKnobSwap>> {
    let mut by_arch: BTreeMap<String, Vec<ConfigSwapMeta>> = BTreeMap::new();
    for cfg in configs {
        let Some(cfg_id) = cfg.get("configId").and_then(Value::as_str) else {
            continue;
        };
        let Some(arch) = cfg.get("archetype").and_then(Value::as_str) else {
            continue;
        };
        let Some(raw_json) = config_jsons.get(cfg_id) else {
            continue;
        };
        let Some(axes) = flatten_solo_config_axes(raw_json) else {
            continue;
        };
        let label = cfg
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or(cfg_id)
            .to_owned();
        let is_control = cfg
            .get("isControl")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let total_score = finite_opt(
            cfg.get("score")
                .and_then(|s| s.get("total"))
                .and_then(Value::as_f64),
        );
        let solo_bgg = finite_opt(
            cfg.get("liveAudience")
                .and_then(|a| a.get("soloBgg"))
                .and_then(Value::as_f64),
        );
        let tiers = cfg
            .get("tiers")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        let win_rate = finite_opt(
            pick_primary_tier_json(tiers)
                .and_then(|t| t.get("winRate"))
                .and_then(Value::as_f64),
        );
        by_arch
            .entry(arch.to_owned())
            .or_default()
            .push(ConfigSwapMeta {
                config_id: cfg_id.to_owned(),
                label,
                is_control,
                total_score,
                solo_bgg,
                win_rate,
                axes,
            });
    }

    let mut out: BTreeMap<String, Vec<SoloSingleKnobSwap>> = BTreeMap::new();
    for group in by_arch.values() {
        let candidates: Vec<(String, BTreeMap<String, String>)> = group
            .iter()
            .map(|m| (m.config_id.clone(), m.axes.clone()))
            .collect();
        let meta_by_id: HashMap<&str, &ConfigSwapMeta> =
            group.iter().map(|m| (m.config_id.as_str(), m)).collect();

        for me in group {
            let diffs = find_single_knob_neighbors(&me.axes, &candidates);
            if diffs.is_empty() {
                continue;
            }
            let mut swaps: Vec<SoloSingleKnobSwap> = diffs
                .into_iter()
                .filter_map(|diff| {
                    let other = meta_by_id.get(diff.candidate_id.as_str())?;
                    if other.config_id == me.config_id {
                        return None;
                    }
                    let delta_solo_score = match (other.total_score, me.total_score) {
                        (Some(o), Some(m)) => round4(o - m),
                        _ => 0.0,
                    };
                    let delta_solo_bgg = match (other.solo_bgg, me.solo_bgg) {
                        (Some(o), Some(m)) => Some(round4(o - m)),
                        _ => None,
                    };
                    let delta_win_rate = match (other.win_rate, me.win_rate) {
                        (Some(o), Some(m)) => Some(round4(o - m)),
                        _ => None,
                    };
                    Some(SoloSingleKnobSwap {
                        axis: diff.axis_name,
                        from_value: diff.from_level,
                        to_value: diff.to_level,
                        neighbor_config_id: other.config_id.clone(),
                        neighbor_label: other.label.clone(),
                        neighbor_is_control: other.is_control,
                        delta_solo_score,
                        delta_solo_bgg,
                        delta_win_rate,
                    })
                })
                .collect();
            swaps.sort_by(|a, b| {
                a.neighbor_is_control
                    .cmp(&b.neighbor_is_control)
                    .then_with(|| a.axis.cmp(&b.axis))
                    .then_with(|| a.to_value.cmp(&b.to_value))
                    .then_with(|| a.neighbor_config_id.cmp(&b.neighbor_config_id))
            });
            if !swaps.is_empty() {
                out.insert(me.config_id.clone(), swaps);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn flattens_common_and_archetype_preserving_null_keys() {
        let raw = r#"{
            "common": {
                "board": "open-table",
                "clock": { "deck-as-clock": { "deck_size": 30 } },
                "restless_labyrinth": true
            },
            "archetype": {
                "archetype": "the-other-you",
                "tether_radius": null,
                "lives": 4
            }
        }"#;
        let flat = flatten_solo_config_axes(raw);
        let map = flat.as_ref();
        assert!(map.is_some());
        if let Some(m) = map {
            assert_eq!(
                m.get("common.board").map(String::as_str),
                Some("open-table")
            );
            assert_eq!(
                m.get("common.clock.deck-as-clock.deck_size")
                    .map(String::as_str),
                Some("30")
            );
            assert_eq!(
                m.get("common.restless_labyrinth").map(String::as_str),
                Some("true")
            );
            assert_eq!(
                m.get("archetype.tether_radius").map(String::as_str),
                Some("null")
            );
            assert_eq!(m.get("archetype.lives").map(String::as_str), Some("4"));
            assert!(!m.contains_key("archetype.archetype"));
        }
    }

    #[test]
    fn finds_only_exact_one_knob_neighbors_within_same_archetype() {
        let cfg_a_json = r#"{"common":{"board":"open-table","charm_command":"verbatim-pawn","clock":{"deck-as-clock":{"deck_size":30}}},"archetype":{"archetype":"shadow-hunt","torches":4,"target_points":9}}"#;
        let cfg_b_json = r#"{"common":{"board":"open-table","charm_command":"verbatim-pawn","clock":{"deck-as-clock":{"deck_size":32}}},"archetype":{"archetype":"shadow-hunt","torches":4,"target_points":9}}"#;
        let cfg_two_diff_json = r#"{"common":{"board":"open-table","charm_command":"verbatim-pawn","clock":{"deck-as-clock":{"deck_size":32}}},"archetype":{"archetype":"shadow-hunt","torches":3,"target_points":9}}"#;
        let cfg_ctrl_json = r#"{"common":{"board":"open-table","charm_command":"dead-charm-command","clock":{"deck-as-clock":{"deck_size":30}}},"archetype":{"archetype":"shadow-hunt","torches":4,"target_points":9}}"#;
        let cfg_other_arch_json = r#"{"common":{"board":"open-table","charm_command":"verbatim-pawn","clock":{"deck-as-clock":{"deck_size":30}}},"archetype":{"archetype":"patron-tour","torches":4,"target_points":9}}"#;

        let configs = vec![
            json!({
                "configId": "a", "archetype": "shadow-hunt", "label": "s/a", "isControl": false,
                "score": { "total": 82.0 }, "liveAudience": { "soloBgg": 7.42 },
                "tiers": [{ "agentTier": "az", "winRate": 0.44 }]
            }),
            json!({
                "configId": "b", "archetype": "shadow-hunt", "label": "s/b", "isControl": false,
                "score": { "total": 84.5 }, "liveAudience": { "soloBgg": 7.55 },
                "tiers": [{ "agentTier": "az", "winRate": 0.50 }]
            }),
            json!({
                "configId": "two", "archetype": "shadow-hunt", "label": "s/two", "isControl": false,
                "score": { "total": 80.0 }, "liveAudience": { "soloBgg": 7.30 },
                "tiers": [{ "agentTier": "az", "winRate": 0.39 }]
            }),
            json!({
                "configId": "ctrl", "archetype": "shadow-hunt", "label": "s/a#dead-cc", "isControl": true,
                "score": { "total": 60.0 }, "liveAudience": { "soloBgg": 6.80 },
                "tiers": [{ "agentTier": "az", "winRate": 0.20 }]
            }),
            json!({
                "configId": "other", "archetype": "patron-tour", "label": "p/o", "isControl": false,
                "score": { "total": 81.0 }, "liveAudience": { "soloBgg": 7.40 },
                "tiers": [{ "agentTier": "az", "winRate": 0.45 }]
            }),
        ];
        let mut jsons = HashMap::new();
        jsons.insert("a".to_owned(), cfg_a_json.to_owned());
        jsons.insert("b".to_owned(), cfg_b_json.to_owned());
        jsons.insert("two".to_owned(), cfg_two_diff_json.to_owned());
        jsons.insert("ctrl".to_owned(), cfg_ctrl_json.to_owned());
        jsons.insert("other".to_owned(), cfg_other_arch_json.to_owned());

        let swaps = compute_single_knob_swaps_by_config(&configs, &jsons);
        let a_swaps = swaps.get("a").map_or(&[][..], Vec::as_slice);
        assert_eq!(a_swaps.len(), 2);
        // Non-control rule swap sorts before control ablation swap
        assert_eq!(a_swaps[0].neighbor_config_id, "b");
        assert_eq!(a_swaps[0].axis, "common.clock.deck-as-clock.deck_size");
        assert_eq!(a_swaps[0].from_value, "30");
        assert_eq!(a_swaps[0].to_value, "32");
        assert!((a_swaps[0].delta_solo_score - 2.5).abs() < 1e-6);
        assert_eq!(a_swaps[0].delta_solo_bgg, Some(0.13));
        assert_eq!(a_swaps[0].delta_win_rate, Some(0.06));
        assert!(!a_swaps[0].neighbor_is_control);

        assert_eq!(a_swaps[1].neighbor_config_id, "ctrl");
        assert!(a_swaps[1].neighbor_is_control);
        assert!(!swaps.contains_key("other"));
    }
}
