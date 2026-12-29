//! Role Deck Health engine (`POST /api/roles/health` + `initialDeckHealth` on `/api/roles/studio`):
//! Selective Gated soft-share distributions, credible-band Bregman KL objective via
//! `lablife_jury::credible_band_kl_divergence`, repeated stem detection, and live tier derivation.

use super::audience::{load_audience_file_cached, project_writers_room_opt};
use super::role_stems::{
    ROLE_DIMENSIONS, derive_live_role_tier, extract_role_content_stems, lore_stem_allowance,
    normalize_ontology_slug,
};
use crate::cache::{LabdCache, read_json_value_blocking};
use crate::config::LabdConfig;
use lablife_jury::credible_band_kl_divergence;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

#[inline]
fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

/// Request payload for `POST /api/roles/health` representing the user's live edits.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RoleHealthRequest {
    pub chosen_option: HashMap<String, i64>,
    pub chosen_flat_name: HashMap<String, String>,
    pub custom_print: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepeatedStemWire {
    pub stem: String,
    pub count: usize,
    pub card_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleDeckObjectiveWire {
    pub total_objective100: f64,
    pub mean_contextual_utility100: f64,
    pub kl_penalty_total: f64,
    pub kl_by_axis: BTreeMap<String, f64>,
    pub collision_penalty_total: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleDimensionDistributionsWire {
    pub shares: BTreeMap<String, BTreeMap<String, f64>>,
    pub counts: BTreeMap<String, BTreeMap<String, f64>>,
}

/// Complete Rust-computed Role Deck Health payload emitted in `GET /api/roles/studio`
/// (`initialDeckHealth`) and `POST /api/roles/health`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleDeckHealthWire {
    pub objective: RoleDeckObjectiveWire,
    pub distributions: RoleDimensionDistributionsWire,
    pub repeated_stems: Vec<RepeatedStemWire>,
    pub card_ids_by_stem: BTreeMap<String, Vec<String>>,
    pub active_tiers_by_card_id: BTreeMap<String, String>,
    pub modified_count: usize,
}

fn normalize_flat_name(value: &str) -> String {
    value.trim().to_ascii_lowercase()
}

fn collect_writers_room_options<'a>(
    writers_room: Option<&'a Value>,
) -> HashMap<&'a str, Vec<&'a Value>> {
    let mut by_id: HashMap<&'a str, Vec<&'a Value>> = HashMap::new();
    let Some(wr) = writers_room else {
        return by_id;
    };
    for key in ["cards", "priorClinicCards"] {
        if let Some(arr) = wr.get(key).and_then(Value::as_array) {
            for card in arr {
                let Some(id) = card.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let entry = by_id.entry(id).or_default();
                if !entry.is_empty() && key == "priorClinicCards" {
                    continue;
                }
                for opt_key in ["options", "priorOptions"] {
                    if let Some(opts) = card.get(opt_key).and_then(Value::as_array) {
                        entry.extend(opts.iter());
                    }
                }
            }
        }
    }
    by_id
}

fn resolve_active_option<'a>(
    role_id: &str,
    all_opts: Option<&'a Vec<&'a Value>>,
    req: &RoleHealthRequest,
) -> Option<&'a Value> {
    let opts = all_opts?;
    if opts.is_empty() {
        return None;
    }
    if let Some(flat) = req.chosen_flat_name.get(role_id).filter(|s| !s.is_empty()) {
        let target = normalize_flat_name(flat);
        if let Some(hit) = opts.iter().find(|o| {
            o.get("flatName")
                .and_then(Value::as_str)
                .is_some_and(|n| normalize_flat_name(n) == target)
        }) {
            return Some(*hit);
        }
    }
    if let Some(&opt_num) = req.chosen_option.get(role_id)
        && let Some(hit) = opts
            .iter()
            .find(|o| o.get("optionNumber").and_then(Value::as_i64) == Some(opt_num))
    {
        return Some(*hit);
    }
    opts.iter()
        .find(|o| o.get("isOriginal").and_then(Value::as_bool) == Some(true))
        .or_else(|| {
            opts.iter()
                .find(|o| o.get("optionNumber").and_then(Value::as_i64) == Some(1))
        })
        .or_else(|| opts.first())
        .copied()
}

fn extract_priors_and_bands<'a>(
    wb: Option<&'a Value>,
    set_grad: Option<&'a Value>,
    wr: Option<&'a Value>,
) -> (Option<&'a Value>, Option<&'a Value>) {
    let set_opt = set_grad.or_else(|| wr.and_then(|w| w.get("setOptimization")));
    let priors = wb
        .and_then(|w| w.get("priors"))
        .or_else(|| set_opt.and_then(|s| s.get("priors")));
    let prior_bands = wb
        .and_then(|w| w.get("priorBands"))
        .or_else(|| set_opt.and_then(|s| s.get("priorBands")));
    (priors, prior_bands)
}

fn build_dim_bands_for_kl(
    dim: &str,
    priors_root: Option<&Value>,
    prior_bands_root: Option<&Value>,
) -> HashMap<String, (f64, f64)> {
    let mut bands: HashMap<String, (f64, f64)> = HashMap::new();

    if let Some(dim_bands) = prior_bands_root
        .and_then(|root| root.get(dim))
        .and_then(Value::as_object)
    {
        for (raw_k, raw_v) in dim_bands {
            let Some(obj) = raw_v.as_object() else {
                continue;
            };
            let lo = obj
                .get("low95")
                .and_then(Value::as_f64)
                .filter(|x| x.is_finite() && *x > 0.0)
                .unwrap_or(0.0);
            let hi = obj
                .get("high95")
                .and_then(Value::as_f64)
                .filter(|x| x.is_finite() && *x > lo)
                .unwrap_or(lo);
            let norm_k = if dim == "ontology" {
                normalize_ontology_slug(raw_k).to_owned()
            } else {
                raw_k.clone()
            };
            bands
                .entry(norm_k)
                .and_modify(|(prev_lo, prev_hi)| {
                    *prev_lo = (*prev_lo + lo).min(1.0);
                    *prev_hi = (*prev_hi + hi).min(1.0);
                })
                .or_insert((lo, hi));
        }
    }

    if let Some(dim_priors) = priors_root
        .and_then(|root| root.get(dim))
        .and_then(Value::as_object)
    {
        let mut norm_priors: HashMap<String, f64> = HashMap::new();
        for (raw_k, raw_v) in dim_priors {
            let Some(q) = raw_v.as_f64().filter(|x| x.is_finite() && *x > 0.0) else {
                continue;
            };
            let norm_k = if dim == "ontology" {
                normalize_ontology_slug(raw_k).to_owned()
            } else {
                raw_k.clone()
            };
            *norm_priors.entry(norm_k).or_insert(0.0) += q;
        }
        for (k, q) in norm_priors {
            bands.entry(k).or_insert((q, q));
        }
    }

    bands
}

fn tally_card_dimensions(
    role: &Value,
    active_opt: Option<&Value>,
    counts: &mut BTreeMap<String, BTreeMap<String, f64>>,
) {
    let soft_root = match active_opt {
        Some(opt) => opt.get("softShares").or_else(|| {
            (opt.get("isOriginal").and_then(Value::as_bool) == Some(true))
                .then(|| role.get("softShares"))
                .flatten()
        }),
        None => role.get("softShares"),
    };

    for &dim in &ROLE_DIMENSIONS {
        let Some(dim_counts) = counts.get_mut(dim) else {
            continue;
        };
        let mut used_soft = false;
        if let Some(soft_map) = soft_root
            .and_then(|sr| sr.get(dim))
            .and_then(Value::as_object)
        {
            let mut weight_sum = 0.0f64;
            let mut pos_entries: Vec<(String, f64)> = Vec::new();
            for (k, v) in soft_map {
                if let Some(w) = v.as_f64().filter(|x| x.is_finite() && *x > 0.0) {
                    let norm_k = if dim == "ontology" {
                        normalize_ontology_slug(k).to_owned()
                    } else {
                        k.clone()
                    };
                    pos_entries.push((norm_k, w));
                    weight_sum += w;
                }
            }
            if weight_sum > 0.0 {
                for (k, w) in pos_entries {
                    *dim_counts.entry(k).or_insert(0.0) += w / weight_sum;
                }
                used_soft = true;
            }
        }
        if !used_soft {
            let raw_val = active_opt
                .and_then(|o| o.get(dim).and_then(Value::as_str))
                .or_else(|| role.get(dim).and_then(Value::as_str));
            if let Some(val) = raw_val {
                let norm_k = if dim == "ontology" {
                    normalize_ontology_slug(val).to_owned()
                } else {
                    val.to_owned()
                };
                *dim_counts.entry(norm_k).or_insert(0.0) += 1.0;
            }
        }
    }
}

/// Computes complete Role Deck Health from the audit, writers-room, working-baseline /
/// set-gradient priors, and optional live user selection overrides.
#[must_use]
pub fn compute_role_deck_health(
    audit: Option<&Value>,
    writers_room: Option<&Value>,
    set_grad: Option<&Value>,
    working_baseline: Option<&Value>,
    req: &RoleHealthRequest,
) -> Option<RoleDeckHealthWire> {
    let ranked = audit
        .and_then(|a| a.get("ranked120"))
        .and_then(Value::as_array)?;
    if ranked.is_empty() {
        return None;
    }

    let opts_by_id = collect_writers_room_options(writers_room);
    let mut counts: BTreeMap<String, BTreeMap<String, f64>> = ROLE_DIMENSIONS
        .iter()
        .map(|&d| (d.to_owned(), BTreeMap::new()))
        .collect();
    let mut card_ids_by_stem: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut active_tiers_by_card_id: BTreeMap<String, String> = BTreeMap::new();
    let mut score_sum = 0.0f64;
    let mut modified_count = 0usize;

    for role in ranked {
        let Some(role_id) = role.get("id").and_then(Value::as_str) else {
            continue;
        };
        let orig_print = role.get("printName").and_then(Value::as_str).unwrap_or("");
        let orig_tier = role
            .get("tier")
            .and_then(Value::as_str)
            .unwrap_or("solid_keeper");
        let orig_score = role
            .get("deckComposite100")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);

        let active_opt = resolve_active_option(role_id, opts_by_id.get(role_id), req);
        let is_opt_non_orig =
            active_opt.is_some_and(|o| o.get("isOriginal").and_then(Value::as_bool) != Some(true));
        let custom_text = req.custom_print.get(role_id);
        let is_edited =
            custom_text.is_some_and(|c| c.trim() != orig_print.trim()) || is_opt_non_orig;
        if is_edited {
            modified_count += 1;
        }

        let active_text = if let Some(custom) = custom_text {
            custom.as_str()
        } else if is_opt_non_orig {
            active_opt
                .and_then(|o| o.get("printName").and_then(Value::as_str))
                .unwrap_or(orig_print)
        } else {
            orig_print
        };

        let score100 = active_opt
            .and_then(|o| o.get("composite100").and_then(Value::as_f64))
            .unwrap_or(orig_score);
        score_sum += score100;

        let active_tier = if is_edited {
            derive_live_role_tier(score100).to_owned()
        } else {
            orig_tier.to_owned()
        };
        active_tiers_by_card_id.insert(role_id.to_owned(), active_tier);

        for stem in extract_role_content_stems(active_text) {
            card_ids_by_stem
                .entry(stem)
                .or_default()
                .push(role_id.to_owned());
        }
        tally_card_dimensions(role, active_opt, &mut counts);
    }

    let total = ranked.len() as f64;
    let mut shares: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    for &dim in &ROLE_DIMENSIONS {
        let mut dim_shares = BTreeMap::new();
        if let Some(dim_counts) = counts.get(dim) {
            for (cat, &c) in dim_counts {
                dim_shares.insert(cat.clone(), c / total);
            }
        }
        shares.insert(dim.to_owned(), dim_shares);
    }

    let mut repeated_stems: Vec<RepeatedStemWire> = card_ids_by_stem
        .iter()
        .filter_map(|(stem, ids)| {
            let allow = lore_stem_allowance(stem);
            (ids.len() > allow).then(|| RepeatedStemWire {
                stem: stem.clone(),
                count: ids.len(),
                card_ids: ids.clone(),
            })
        })
        .collect();
    repeated_stems.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.stem.cmp(&b.stem)));

    let (priors_root, prior_bands_root) =
        extract_priors_and_bands(working_baseline, set_grad, writers_room);
    let mut kl_by_axis: BTreeMap<String, f64> = BTreeMap::new();
    let mut kl_sum = 0.0f64;
    for &dim in &ROLE_DIMENSIONS {
        let obs_hash: HashMap<String, f64> = shares
            .get(dim)
            .map_or_default(|m| m.iter().map(|(k, &v)| (k.clone(), v)).collect());
        let bands = build_dim_bands_for_kl(dim, priors_root, prior_bands_root);
        let axis_kl = round4(credible_band_kl_divergence(&obs_hash, &bands)).max(0.0);
        kl_by_axis.insert(dim.to_owned(), axis_kl);
        kl_sum += axis_kl;
    }

    let excess_stem_occurrences: usize = repeated_stems
        .iter()
        .map(|entry| entry.count.saturating_sub(lore_stem_allowance(&entry.stem)))
        .sum();

    let kl_penalty_total = round4(kl_sum * 5.5);
    let collision_penalty_total = round4((excess_stem_occurrences as f64) * 0.11);
    let mean_contextual_utility100 = round4(score_sum / total);
    let total_objective100 =
        round4(mean_contextual_utility100 - kl_penalty_total - collision_penalty_total);

    Some(RoleDeckHealthWire {
        objective: RoleDeckObjectiveWire {
            total_objective100,
            mean_contextual_utility100,
            kl_penalty_total,
            kl_by_axis,
            collision_penalty_total,
        },
        distributions: RoleDimensionDistributionsWire { shares, counts },
        repeated_stems,
        card_ids_by_stem,
        active_tiers_by_card_id,
        modified_count,
    })
}

/// `POST /api/roles/health` handler computing live Role Deck Health over cached studio data.
pub async fn evaluate_role_deck_health_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    req: RoleHealthRequest,
) -> Option<RoleDeckHealthWire> {
    let (audit, wr, set_grad, wb) = tokio::join!(
        load_audience_file_cached(cfg, cache, "all-120-roles-deck-audit.json"),
        async {
            let wr_cands = cfg.audience_candidate_paths("role-writers-room-32.json");
            cache
                .writers_room
                .get_or_load_candidates("role-writers-room-32.json", &wr_cands, |path| {
                    project_writers_room_opt(read_json_value_blocking(path).as_ref())
                })
                .await
        },
        load_audience_file_cached(cfg, cache, "deck-set-gradient-study.json"),
        load_audience_file_cached(cfg, cache, "working-baseline-v1-audit.json"),
    );

    tokio::task::spawn_blocking(move || {
        compute_role_deck_health(
            audit.as_ref().map(|(v, _, _)| v.as_ref()),
            wr.as_ref().map(|(v, _, _)| v.as_ref()),
            set_grad.as_ref().map(|(v, _, _)| v.as_ref()),
            wb.as_ref().map(|(v, _, _)| v.as_ref()),
            &req,
        )
    })
    .await
    .ok()
    .flatten()
}
