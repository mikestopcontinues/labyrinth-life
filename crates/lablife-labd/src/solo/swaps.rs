//! Exact single-knob counterfactual neighbor computation across historical and live solo
//! SQLite configurations via an `O(N * D)` 1-masked-axis hash-bucket index.

use super::audience::pick_primary_tier_json;
use super::tuner_fit::{encode_mode_levels, try_canonical_wave6_multi_mode_space};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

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

fn format_canonical_axis_value(val: &Value) -> String {
    match val {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(arr) => serde_json::to_string(arr).unwrap_or_else(|_| "[]".to_owned()),
        Value::Object(map) => {
            if map.len() == 1
                && let Some((tag, inner)) = map.iter().next()
            {
                return match inner {
                    Value::Object(fields) if fields.is_empty() => tag.clone(),
                    Value::Object(fields) => {
                        let mut entries: Vec<(&String, &Value)> = fields.iter().collect();
                        entries.sort_by_key(|(a, _)| *a);
                        if entries.len() == 1
                            && matches!(entries[0].0.as_str(), "deck_size" | "clock_turns")
                        {
                            format!("{tag}({})", format_canonical_axis_value(entries[0].1))
                        } else {
                            let joined: Vec<String> = entries
                                .into_iter()
                                .map(|(k, v)| format!("{k}={}", format_canonical_axis_value(v)))
                                .collect();
                            format!("{tag}({})", joined.join(","))
                        }
                    }
                    other @ (Value::Null
                    | Value::Bool(_)
                    | Value::Number(_)
                    | Value::String(_)
                    | Value::Array(_)) => format!("{tag}({})", format_canonical_axis_value(other)),
                };
            }
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by_key(|(a, _)| *a);
            let joined: Vec<String> = entries
                .into_iter()
                .map(|(k, v)| format!("{k}={}", format_canonical_axis_value(v)))
                .collect();
            format!("{{{}}}", joined.join(","))
        }
    }
}

/// Flattens direct fields of `common` and `archetype` (excluding redundant inner `archetype`
/// discriminator) as **1-level axis keys** so externally-tagged serde enum swaps such as
/// `strict-sightline` ↔ `distance-scaled(cap=3)` or `none` ↔ `simple-coup(target=10,margin=6)`
/// share identical key sets for `find_single_knob_neighbors`.
#[must_use]
pub fn flatten_solo_config_axes(config_json: &str) -> Option<BTreeMap<String, String>> {
    let parsed: Value = serde_json::from_str(config_json).ok()?;
    let obj = parsed.as_object()?;
    let mut out = BTreeMap::new();
    if let Some(common) = obj.get("common").and_then(Value::as_object) {
        for (k, v) in common {
            out.insert(format!("common.{k}"), format_canonical_axis_value(v));
        }
    }
    if let Some(archetype) = obj.get("archetype").and_then(Value::as_object) {
        for (k, v) in archetype {
            if k == "archetype" {
                continue;
            }
            out.insert(format!("archetype.{k}"), format_canonical_axis_value(v));
        }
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

fn axis_entry_hash(ax_idx: usize, val: &str) -> u64 {
    let mut h = lablife_core::fnv1a_64_mix(lablife_core::FNV1A_64_OFFSET, ax_idx as u64);
    for b in val.as_bytes() {
        h = lablife_core::fnv1a_64_mix(h, u64::from(*b));
    }
    let mut z = h.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn matches_all_other_axes(a: &[&str], b: &[&str], skip_idx: usize) -> bool {
    a[..skip_idx] == b[..skip_idx] && a[skip_idx + 1..] == b[skip_idx + 1..]
}

/// Identifies configs whose `POST /api/solo/tuner` request returns `supported: false` (controls,
/// non-finite scores, missing tuner tiers, or configs outside the Wave-6 4-mode parameter space)
/// so large Bayes payloads still preserve exact inline 1-knob neighbors for unsupported configs.
#[must_use]
pub(super) fn collect_tuner_unsupported_config_ids(
    configs: &[Value],
    config_jsons: &HashMap<String, String>,
) -> Option<HashSet<String>> {
    let space = try_canonical_wave6_multi_mode_space().ok()?;
    let mut unsupported = HashSet::new();
    for cfg in configs {
        let Some(cfg_id) = cfg.get("configId").and_then(Value::as_str) else {
            continue;
        };
        let is_control = cfg
            .get("isControl")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let finite_total = cfg
            .get("score")
            .and_then(|s| s.get("total"))
            .and_then(Value::as_f64)
            .is_some_and(f64::is_finite);
        let has_tuner_tier = cfg
            .get("tiers")
            .and_then(Value::as_array)
            .is_some_and(|tiers| {
                let (mut high, mut rnd, mut grd, mut clb) = (false, false, false, false);
                for t in tiers {
                    match t.get("agentTier").and_then(Value::as_str) {
                        Some("az" | "exp128") => high = true,
                        Some("rnd") => rnd = true,
                        Some("grd") => grd = true,
                        Some("clb32") => clb = true,
                        _ => {}
                    }
                }
                high || (rnd && grd && clb)
            });
        let has_live_bgg = cfg
            .get("liveAudience")
            .and_then(|a| a.get("soloBgg"))
            .and_then(Value::as_f64)
            .is_some_and(f64::is_finite);
        let mapped = !is_control
            && finite_total
            && has_tuner_tier
            && has_live_bgg
            && config_jsons
                .get(cfg_id)
                .and_then(|raw| lablife_audience::solo_space::solo_config_json_to_wave6_parts(raw))
                .and_then(|(mode_id, levels)| encode_mode_levels(space, mode_id, &levels))
                .is_some();
        if !mapped {
            unsupported.insert(cfg_id.to_owned());
        }
    }
    Some(unsupported)
}

/// Computes exact 1-knob counterfactual swaps grouped by archetype so candidates share
/// compatible axis schemas, keyed by `configId`.
#[must_use]
pub fn compute_single_knob_swaps_by_config<S: std::hash::BuildHasher>(
    configs: &[Value],
    config_jsons: &HashMap<String, String, S>,
) -> BTreeMap<String, Vec<SoloSingleKnobSwap>> {
    compute_single_knob_swaps_by_config_filtered::<S, std::collections::hash_map::RandomState>(
        configs,
        config_jsons,
        None,
    )
}

/// Computes exact 1-knob counterfactual swaps, optionally restricting emitted source keys to
/// `only_source_ids` (while still indexing all configs as candidate neighbors).
#[must_use]
pub fn compute_single_knob_swaps_by_config_filtered<
    S: std::hash::BuildHasher,
    S2: std::hash::BuildHasher,
>(
    configs: &[Value],
    config_jsons: &HashMap<String, String, S>,
    only_source_ids: Option<&HashSet<String, S2>>,
) -> BTreeMap<String, Vec<SoloSingleKnobSwap>> {
    if only_source_ids.is_some_and(HashSet::is_empty) {
        return BTreeMap::new();
    }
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
        // Partition configs within an archetype by identical sorted axis-key schema so Hamming-1
        // neighbors share the exact same key vector and can be indexed in O(N * D) via 1-masked
        // axis buckets instead of O(N^2 * D) pairwise map scans.
        let mut by_schema: HashMap<Vec<&str>, Vec<usize>> = HashMap::new();
        for (idx, meta) in group.iter().enumerate() {
            let keys: Vec<&str> = meta.axes.keys().map(String::as_str).collect();
            by_schema.entry(keys).or_default().push(idx);
        }

        for (schema_keys, indices) in by_schema {
            if indices.len() < 2 {
                continue;
            }
            let values_by_pos: Vec<Vec<&str>> = indices
                .iter()
                .map(|&idx| group[idx].axes.values().map(String::as_str).collect())
                .collect();
            let include_source: Vec<bool> = indices
                .iter()
                .map(|&idx| {
                    only_source_ids.is_none_or(|allowed| allowed.contains(&group[idx].config_id))
                })
                .collect();
            if !include_source.iter().any(|&flag| flag) {
                continue;
            }

            // Precompute per-axis hashes and full XOR fingerprints once in O(N * D) so each
            // 1-masked axis bucket key is computed in O(1) without cloning masked value vectors.
            let axis_hashes: Vec<Vec<u64>> = values_by_pos
                .iter()
                .map(|vals| {
                    vals.iter()
                        .enumerate()
                        .map(|(ax_idx, val)| axis_entry_hash(ax_idx, val))
                        .collect()
                })
                .collect();
            let full_hashes: Vec<u64> = axis_hashes
                .iter()
                .map(|hs| hs.iter().fold(0u64, |acc, &h| acc ^ h))
                .collect();

            let mut swaps_by_pos: Vec<Vec<SoloSingleKnobSwap>> =
                (0..indices.len()).map(|_| Vec::new()).collect();

            for (ax_idx, &axis_name) in schema_keys.iter().enumerate() {
                let mut buckets: HashMap<u64, Vec<usize>> = HashMap::with_capacity(indices.len());
                for pos in 0..indices.len() {
                    let masked_fp = full_hashes[pos] ^ axis_hashes[pos][ax_idx];
                    buckets.entry(masked_fp).or_default().push(pos);
                }
                for bucket in buckets.into_values() {
                    if bucket.len() < 2 || !bucket.iter().any(|&pos| include_source[pos]) {
                        continue;
                    }
                    // Group by differing axis value so duplicate configs with identical values
                    // never compare quadratically against one another.
                    let mut by_val: HashMap<&str, Vec<usize>> = HashMap::new();
                    for &pos in &bucket {
                        by_val
                            .entry(values_by_pos[pos][ax_idx])
                            .or_default()
                            .push(pos);
                    }
                    if by_val.len() < 2 {
                        continue;
                    }
                    for (&from_val, group_a) in &by_val {
                        for &pos_a in group_a {
                            if !include_source[pos_a] {
                                continue;
                            }
                            let me = &group[indices[pos_a]];
                            let vals_a = &values_by_pos[pos_a];
                            for (&to_val, group_b) in &by_val {
                                if to_val == from_val {
                                    continue;
                                }
                                for &pos_b in group_b {
                                    let other = &group[indices[pos_b]];
                                    if other.config_id == me.config_id
                                        || !matches_all_other_axes(
                                            vals_a,
                                            &values_by_pos[pos_b],
                                            ax_idx,
                                        )
                                    {
                                        continue;
                                    }
                                    let delta_solo_score = match (other.total_score, me.total_score)
                                    {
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
                                    swaps_by_pos[pos_a].push(SoloSingleKnobSwap {
                                        axis: axis_name.to_owned(),
                                        from_value: from_val.to_owned(),
                                        to_value: to_val.to_owned(),
                                        neighbor_config_id: other.config_id.clone(),
                                        neighbor_label: other.label.clone(),
                                        neighbor_is_control: other.is_control,
                                        delta_solo_score,
                                        delta_solo_bgg,
                                        delta_win_rate,
                                    });
                                }
                            }
                        }
                    }
                }
            }

            for (pos, mut swaps) in swaps_by_pos.into_iter().enumerate() {
                if swaps.is_empty() {
                    continue;
                }
                swaps.sort_by(|a, b| {
                    a.neighbor_is_control
                        .cmp(&b.neighbor_is_control)
                        .then_with(|| a.axis.cmp(&b.axis))
                        .then_with(|| a.to_value.cmp(&b.to_value))
                        .then_with(|| a.neighbor_config_id.cmp(&b.neighbor_config_id))
                });
                out.insert(group[indices[pos]].config_id.clone(), swaps);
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
    fn flattens_common_and_archetype_as_one_level_keys_with_canonical_enum_values() {
        let raw = r#"{
            "common": {
                "board": "open-table",
                "clock": { "deck-as-clock": { "deck_size": 30 } },
                "restless_labyrinth": true
            },
            "archetype": {
                "archetype": "patron-tour",
                "scoring": { "distance-scaled": { "cap": 3 } },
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
                m.get("common.clock").map(String::as_str),
                Some("deck-as-clock(30)")
            );
            assert_eq!(
                m.get("archetype.scoring").map(String::as_str),
                Some("distance-scaled(cap=3)")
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
    fn finds_tagged_enum_one_knob_swaps_for_scoring_clock_and_coup() {
        let patron_strict = r#"{"common":{"clock":{"deck-as-clock":{"deck_size":30}}},"archetype":{"archetype":"patron-tour","scoring":"strict-sightline"}}"#;
        let patron_dist = r#"{"common":{"clock":{"deck-as-clock":{"deck_size":30}}},"archetype":{"archetype":"patron-tour","scoring":{"distance-scaled":{"cap":3}}}}"#;
        let patron_sep_clock = r#"{"common":{"clock":{"separate-clock":{"clock_turns":24}}},"archetype":{"archetype":"patron-tour","scoring":"strict-sightline"}}"#;

        let wake_none = r#"{"common":{"clock":{"deck-as-clock":{"deck_size":30}}},"archetype":{"archetype":"usurpers-wake","coup":"none"}}"#;
        let wake_coup = r#"{"common":{"clock":{"deck-as-clock":{"deck_size":30}}},"archetype":{"archetype":"usurpers-wake","coup":{"simple-coup":{"target":10,"margin":6}}}}"#;

        let sh_a = r#"{"common":{"clock":{"deck-as-clock":{"deck_size":30}}},"archetype":{"archetype":"shadow-hunt","hunter_motion":"always-one-hex-toward"}}"#;
        let sh_b = r#"{"common":{"clock":{"deck-as-clock":{"deck_size":30}}},"archetype":{"archetype":"shadow-hunt","hunter_motion":{"path-follow":{"quiet":4,"surge":6}}}}"#;

        let configs = vec![
            json!({ "configId": "p1", "archetype": "patron-tour", "label": "p/strict", "isControl": false, "score": { "total": 80.0 }, "liveAudience": { "soloBgg": 7.40 }, "tiers": [{ "agentTier": "az", "winRate": 0.42 }] }),
            json!({ "configId": "p2", "archetype": "patron-tour", "label": "p/dist", "isControl": false, "score": { "total": 83.0 }, "liveAudience": { "soloBgg": 7.52 }, "tiers": [{ "agentTier": "az", "winRate": 0.46 }] }),
            json!({ "configId": "p3", "archetype": "patron-tour", "label": "p/sep", "isControl": false, "score": { "total": 79.0 }, "liveAudience": { "soloBgg": 7.36 }, "tiers": [{ "agentTier": "az", "winRate": 0.40 }] }),
            json!({ "configId": "w1", "archetype": "usurpers-wake", "label": "w/none", "isControl": false, "score": { "total": 81.0 }, "liveAudience": { "soloBgg": 7.41 }, "tiers": [{ "agentTier": "az", "winRate": 0.44 }] }),
            json!({ "configId": "w2", "archetype": "usurpers-wake", "label": "w/coup", "isControl": false, "score": { "total": 84.0 }, "liveAudience": { "soloBgg": 7.55 }, "tiers": [{ "agentTier": "az", "winRate": 0.49 }] }),
            json!({ "configId": "s1", "archetype": "shadow-hunt", "label": "s/toward", "isControl": false, "score": { "total": 82.0 }, "liveAudience": { "soloBgg": 7.45 }, "tiers": [{ "agentTier": "az", "winRate": 0.45 }] }),
            json!({ "configId": "s2", "archetype": "shadow-hunt", "label": "s/path", "isControl": false, "score": { "total": 85.0 }, "liveAudience": { "soloBgg": 7.60 }, "tiers": [{ "agentTier": "az", "winRate": 0.48 }] }),
        ];
        let mut jsons = HashMap::new();
        jsons.insert("p1".to_owned(), patron_strict.to_owned());
        jsons.insert("p2".to_owned(), patron_dist.to_owned());
        jsons.insert("p3".to_owned(), patron_sep_clock.to_owned());
        jsons.insert("w1".to_owned(), wake_none.to_owned());
        jsons.insert("w2".to_owned(), wake_coup.to_owned());
        jsons.insert("s1".to_owned(), sh_a.to_owned());
        jsons.insert("s2".to_owned(), sh_b.to_owned());

        let swaps = compute_single_knob_swaps_by_config(&configs, &jsons);
        let p1 = swaps.get("p1").map_or(&[][..], Vec::as_slice);
        assert_eq!(p1.len(), 2);
        assert_eq!(p1[0].axis, "archetype.scoring");
        assert_eq!(p1[0].from_value, "strict-sightline");
        assert_eq!(p1[0].to_value, "distance-scaled(cap=3)");
        assert_eq!(p1[1].axis, "common.clock");
        assert_eq!(p1[1].from_value, "deck-as-clock(30)");
        assert_eq!(p1[1].to_value, "separate-clock(24)");

        let w1 = swaps.get("w1").map_or(&[][..], Vec::as_slice);
        assert_eq!(w1.len(), 1);
        assert_eq!(w1[0].axis, "archetype.coup");
        assert_eq!(w1[0].from_value, "none");
        assert_eq!(w1[0].to_value, "simple-coup(margin=6,target=10)");

        let s1 = swaps.get("s1").map_or(&[][..], Vec::as_slice);
        assert_eq!(s1.len(), 1);
        assert_eq!(s1[0].axis, "archetype.hunter_motion");
        assert_eq!(s1[0].from_value, "always-one-hex-toward");
        assert_eq!(s1[0].to_value, "path-follow(quiet=4,surge=6)");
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
        assert_eq!(a_swaps[0].neighbor_config_id, "b");
        assert_eq!(a_swaps[0].axis, "common.clock");
        assert_eq!(a_swaps[0].from_value, "deck-as-clock(30)");
        assert_eq!(a_swaps[0].to_value, "deck-as-clock(32)");
        assert!((a_swaps[0].delta_solo_score - 2.5).abs() < 1e-6);
        assert_eq!(a_swaps[0].delta_solo_bgg, Some(0.13));
        assert_eq!(a_swaps[0].delta_win_rate, Some(0.06));
        assert!(!a_swaps[0].neighbor_is_control);

        assert_eq!(a_swaps[1].neighbor_config_id, "ctrl");
        assert!(a_swaps[1].neighbor_is_control);
        assert!(!swaps.contains_key("other"));
    }

    #[test]
    fn indexed_single_knob_swaps_match_bruteforce_find_single_knob_neighbors() {
        use lablife_lab::surrogate::find_single_knob_neighbors;

        let mut configs = Vec::new();
        let mut jsons = HashMap::new();
        for deck in [24, 28, 32] {
            for torches in [2, 3] {
                for target in [6, 8] {
                    let id = format!("c-{deck}-{torches}-{target}");
                    let raw = format!(
                        r#"{{"common":{{"clock":{{"deck-as-clock":{{"deck_size":{deck}}}}}}},"archetype":{{"archetype":"shadow-hunt","torches":{torches},"target_points":{target}}}}}"#
                    );
                    let score =
                        70.0 + f64::from(deck) * 0.2 + f64::from(torches) + f64::from(target);
                    configs.push(json!({
                        "configId": id, "archetype": "shadow-hunt", "label": id, "isControl": false,
                        "score": { "total": score }, "liveAudience": { "soloBgg": 7.0 + score * 0.01 },
                        "tiers": [{ "agentTier": "az", "winRate": 0.5 }]
                    }));
                    jsons.insert(id, raw);
                }
            }
        }

        let indexed = compute_single_knob_swaps_by_config(&configs, &jsons);
        let all_axes: Vec<(String, BTreeMap<String, String>)> = jsons
            .iter()
            .map(|(k, v)| (k.clone(), flatten_solo_config_axes(v).expect("flat")))
            .collect();
        for (cfg_id, axes) in &all_axes {
            let mut expected: Vec<(String, String, String)> =
                find_single_knob_neighbors(axes, &all_axes)
                    .into_iter()
                    .filter(|d| d.candidate_id != *cfg_id)
                    .map(|d| (d.axis_name, d.to_level, d.candidate_id))
                    .collect();
            expected.sort();
            let got: Vec<(String, String, String)> = indexed
                .get(cfg_id)
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .map(|s| {
                    (
                        s.axis.clone(),
                        s.to_value.clone(),
                        s.neighbor_config_id.clone(),
                    )
                })
                .collect();
            assert_eq!(got, expected, "mismatch for {cfg_id}");
        }

        // Filtered mode emits swaps ONLY for requested source IDs while still finding all
        // matching neighbors in the full config pool.
        let mut only = HashSet::new();
        only.insert("c-24-2-6".to_owned());
        let filtered = compute_single_knob_swaps_by_config_filtered(&configs, &jsons, Some(&only));
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered.get("c-24-2-6"), indexed.get("c-24-2-6"));
    }
}
