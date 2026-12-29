//! Multi-rater anchor-aligned scale calibration and Empirical-Bayes shrunk `PPI++` category
//! bias rectifiers backed by `lablife_jury::map_model_composite100_to_1to5`.

pub use super::rater_consensus::{ConsensusMatrixItemWire, DeconfoundedCraftWire};
use super::rater_consensus::{
    PoolRoleLite, compute_consensus_breakdown, mean_slice, round2, round4,
};
use lablife_jury::{HumanRoleRatingEntry, HumanRoleRatingsStore, map_model_composite100_to_1to5};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};

const RATER_ONTOLOGIES: &[&str] = &[
    "human_vocational_aspirational",
    "human_relational_persona",
    "mythic_creature_or_oddity",
];
const RATER_WORLD_LAYERS: &[&str] = &[
    "universal_human_mosaic",
    "diegetic_labyrinth_lore",
    "life_navigation_metaphor",
];
const RATER_REGISTERS: &[&str] = &[
    "highbrow_intellectual_wit",
    "wry_institutional_civic_satire",
    "transgressive_adult_boundary",
    "sly_and_mischievous",
    "deadpan_meta_restraint",
    "aspirational_human_warmth",
    "absurdist_mythic_play",
];
const RATER_SYNTACTIC_FRAMES: &[&str] = &[
    "compact_archetype_np",
    "genitive_of_title",
    "named_character_vignette",
    "parenthetical_or_appositive_twist",
    "participial_or_relative_clause",
    "possessive_genitive_title",
    "prepositional_trait_portrait",
];

fn pearson_corr(xs: &[f64], ys: &[f64]) -> Option<f64> {
    if xs.len() < 4 || xs.len() != ys.len() {
        return None;
    }
    let mx = mean_slice(xs);
    let my = mean_slice(ys);
    let mut num = 0.0;
    let mut dx = 0.0;
    let mut dy = 0.0;
    for (&x, &y) in xs.iter().zip(ys) {
        let u = x - mx;
        let w = y - my;
        num += u * w;
        dx += u * u;
        dy += w * w;
    }
    (dx > 1e-6 && dy > 1e-6).then(|| round4(num / (dx * dy).sqrt()))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RaterProfileWire {
    pub rater_slug: String,
    pub rater_name: String,
    pub ratings_count: usize,
    pub mean_rating1_to5: f64,
    pub sd_rating1_to5: f64,
    pub anchor_offset_vs_group: f64,
    pub model_pairwise_agreement_pct: f64,
    pub favorite_tone: Option<String>,
    pub last_rated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryPpiShiftWire {
    pub category: String,
    pub human_sample_count: usize,
    pub mean_normalized_human1_to5: f64,
    pub mean_model_implied1_to5: f64,
    pub ppi_residual_human_minus_model: f64,
    pub half_width95: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleDisagreementWire {
    pub role_key: String,
    pub card_id: String,
    pub powers: [String; 2],
    pub flat_name: String,
    pub human_mean1_to5: f64,
    pub model_composite100: f64,
    pub rater_count: usize,
}

/// Complete multi-rater calibration summary served directly by `/api/roles/rater`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanRaterSummaryWire {
    pub total_ratings_count: usize,
    pub distinct_raters_count: usize,
    pub distinct_roles_rated_count: usize,
    pub shared_anchor_inter_rater_correlation: Option<f64>,
    pub mutual_overlap_count: usize,
    pub mutual_overlap_inter_rater_correlation: Option<f64>,
    pub mutual_overlap_within_ai_pairwise_pct: Option<f64>,
    pub overall_human_model_pairwise_concordance_pct: Option<f64>,
    pub raters: Vec<RaterProfileWire>,
    pub ppi_by_register: Vec<CategoryPpiShiftWire>,
    pub ppi_by_ontology: Vec<CategoryPpiShiftWire>,
    pub ppi_by_world_layer: Vec<CategoryPpiShiftWire>,
    pub ppi_by_syntactic_frame: Vec<CategoryPpiShiftWire>,
    pub human_loved_sleepers: Vec<RoleDisagreementWire>,
    pub model_overrated_false_positives: Vec<RoleDisagreementWire>,
    pub deconfounded_craft_vs_familiarity: Option<DeconfoundedCraftWire>,
    pub consensus_classics: Vec<ConsensusMatrixItemWire>,
    pub consensus_ai_breakthroughs: Vec<ConsensusMatrixItemWire>,
    pub unanimous_ai_slop: Vec<ConsensusMatrixItemWire>,
    pub cold_reader_blind_spots: Vec<ConsensusMatrixItemWire>,
    pub cold_reader_sleepers: Vec<ConsensusMatrixItemWire>,
}

fn build_category_ppi(
    base_keys: &[&str],
    pool: &[PoolRoleLite],
    pool_by_key: &HashMap<&str, &PoolRoleLite>,
    valid_ratings: &[&HumanRoleRatingEntry],
    rater_offset: &HashMap<&str, f64>,
    pick_key: fn(&PoolRoleLite) -> &str,
) -> Vec<CategoryPpiShiftWire> {
    let mut key_set: BTreeSet<&str> = base_keys.iter().copied().collect();
    for item in pool {
        key_set.insert(pick_key(item));
    }

    let mut out: Vec<CategoryPpiShiftWire> = key_set
        .into_iter()
        .filter_map(|cat| {
            let mut hs = Vec::new();
            let mut ms = Vec::new();
            let mut diffs = Vec::new();
            for r in valid_ratings {
                let Some(item) = pool_by_key.get(r.role_key.as_str()) else {
                    continue;
                };
                if pick_key(item) != cat {
                    continue;
                }
                let off = rater_offset
                    .get(r.rater_slug.as_str())
                    .copied()
                    .unwrap_or(0.0);
                let h = (f64::from(r.rating1_to5) - off).clamp(1.0, 5.0);
                let m = map_model_composite100_to_1to5(item.model_composite100);
                hs.push(h);
                ms.push(m);
                diffs.push(h - m);
            }
            if diffs.is_empty() {
                return None;
            }
            let n = diffs.len() as f64;
            let m_diff = mean_slice(&diffs);
            let sd_diff = if diffs.len() > 1 {
                let var = diffs.iter().map(|d| (d - m_diff).powi(2)).sum::<f64>() / (n - 1.0);
                var.sqrt()
            } else {
                0.75
            };
            let shrunk_diff = (n / (n + 2.0)) * m_diff;
            let hw95 = 1.96 * (sd_diff / n.sqrt());
            Some(CategoryPpiShiftWire {
                category: cat.to_owned(),
                human_sample_count: diffs.len(),
                mean_normalized_human1_to5: round2(mean_slice(&hs)),
                mean_model_implied1_to5: round2(mean_slice(&ms)),
                ppi_residual_human_minus_model: round2(shrunk_diff),
                half_width95: round2(hw95),
            })
        })
        .collect();
    out.sort_by(|a, b| {
        b.ppi_residual_human_minus_model
            .total_cmp(&a.ppi_residual_human_minus_model)
            .then_with(|| a.category.cmp(&b.category))
    });
    out
}

fn compute_inter_rater_metrics(
    by_rater: &BTreeMap<&str, Vec<&HumanRoleRatingEntry>>,
    pool_by_key: &HashMap<&str, &PoolRoleLite>,
    rater_offset: &HashMap<&str, f64>,
) -> (Option<f64>, Option<f64>, Option<f64>) {
    if by_rater.len() < 2 {
        return (None, None, None);
    }
    let mut anc_x = Vec::new();
    let mut anc_y = Vec::new();
    let mut mut_x = Vec::new();
    let mut mut_y = Vec::new();
    let mut ai_x: Vec<i16> = Vec::new();
    let mut ai_y: Vec<i16> = Vec::new();
    let slugs: Vec<&str> = by_rater.keys().copied().collect();
    for a in 0..slugs.len() {
        for b in (a + 1)..slugs.len() {
            let s_a = slugs[a];
            let s_b = slugs[b];
            let map_a: HashMap<&str, u8> = by_rater[s_a]
                .iter()
                .map(|r| (r.role_key.as_str(), r.rating1_to5))
                .collect();
            let map_b: HashMap<&str, u8> = by_rater[s_b]
                .iter()
                .map(|r| (r.role_key.as_str(), r.rating1_to5))
                .collect();
            for (&rk, &va) in &map_a {
                let Some(&vb) = map_b.get(rk) else { continue };
                let Some(item) = pool_by_key.get(rk) else {
                    continue;
                };
                let adj_a = f64::from(va) - rater_offset.get(s_a).copied().unwrap_or(0.0);
                let adj_b = f64::from(vb) - rater_offset.get(s_b).copied().unwrap_or(0.0);
                mut_x.push(adj_a);
                mut_y.push(adj_b);
                if item.is_shared_anchor {
                    anc_x.push(adj_a);
                    anc_y.push(adj_b);
                }
                if !item.is_canonical_original {
                    ai_x.push(i16::from(va));
                    ai_y.push(i16::from(vb));
                }
            }
        }
    }
    let shared_corr = pearson_corr(&anc_x, &anc_y);
    let mutual_corr = pearson_corr(&mut_x, &mut_y);
    let mut within_ai = None;
    if ai_x.len() >= 6 {
        let mut ok = 0usize;
        let mut tot = 0usize;
        for i in 0..ai_x.len() {
            for j in (i + 1)..ai_x.len() {
                let da = ai_x[i] - ai_x[j];
                let db = ai_y[i] - ai_y[j];
                if da == 0 || db == 0 {
                    continue;
                }
                tot += 1;
                if i32::from(da) * i32::from(db) > 0 {
                    ok += 1;
                }
            }
        }
        if tot > 0 {
            within_ai = Some(round2(100.0 * (ok as f64) / (tot as f64)));
        }
    }
    (shared_corr, mutual_corr, within_ai)
}

fn build_rater_profiles(
    by_rater: &BTreeMap<&str, Vec<&HumanRoleRatingEntry>>,
    pool_by_key: &HashMap<&str, &PoolRoleLite>,
    rater_offset: &HashMap<&str, f64>,
) -> Vec<RaterProfileWire> {
    let mut raters: Vec<RaterProfileWire> = by_rater
        .iter()
        .map(|(&slug, list)| {
            let latest = list.iter().max_by(|a, b| a.rated_at.cmp(&b.rated_at));
            let vals: Vec<f64> = list.iter().map(|x| f64::from(x.rating1_to5)).collect();
            let m = mean_slice(&vals);
            let sd = if vals.len() > 1 {
                let var =
                    vals.iter().map(|v| (v - m).powi(2)).sum::<f64>() / ((vals.len() - 1) as f64);
                var.sqrt()
            } else {
                0.0
            };

            let mut pw_win = 0usize;
            let mut pw_tot = 0usize;
            for i in 0..list.len() {
                for j in (i + 1)..list.len() {
                    let ri = list[i];
                    let rj = list[j];
                    if ri.rating1_to5 == rj.rating1_to5 {
                        continue;
                    }
                    let (Some(pi), Some(pj)) = (
                        pool_by_key.get(ri.role_key.as_str()),
                        pool_by_key.get(rj.role_key.as_str()),
                    ) else {
                        continue;
                    };
                    if (pi.model_composite100 - pj.model_composite100).abs() < 1e-12 {
                        continue;
                    }
                    pw_tot += 1;
                    let dh = f64::from(ri.rating1_to5) - f64::from(rj.rating1_to5);
                    if dh * (pi.model_composite100 - pj.model_composite100) > 0.0 {
                        pw_win += 1;
                    }
                }
            }

            let mut by_tone: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
            for r in list {
                if let Some(item) = pool_by_key.get(r.role_key.as_str()) {
                    by_tone
                        .entry(item.register.as_str())
                        .or_default()
                        .push(f64::from(r.rating1_to5));
                }
            }
            let favorite_tone = by_tone
                .into_iter()
                .filter(|(_, xs)| xs.len() >= 2)
                .max_by(|a, b| mean_slice(&a.1).total_cmp(&mean_slice(&b.1)))
                .map(|(k, _)| k.to_owned());

            RaterProfileWire {
                rater_slug: slug.to_owned(),
                rater_name: latest.map_or_else(|| slug.to_owned(), |l| l.rater_name.clone()),
                ratings_count: list.len(),
                mean_rating1_to5: round2(m),
                sd_rating1_to5: round2(sd),
                anchor_offset_vs_group: round2(rater_offset.get(slug).copied().unwrap_or(0.0)),
                model_pairwise_agreement_pct: if pw_tot > 0 {
                    round2((pw_win as f64) * 100.0 / (pw_tot as f64))
                } else {
                    50.0
                },
                favorite_tone,
                last_rated_at: latest.map_or_else(String::new, |l| l.rated_at.clone()),
            }
        })
        .collect();
    raters.sort_by(|a, b| {
        b.ratings_count
            .cmp(&a.ratings_count)
            .then_with(|| b.last_rated_at.cmp(&a.last_rated_at))
    });
    raters
}

/// Computes the complete multi-rater PPI++ calibration and consensus summary from a raw
/// calibration pool JSON document and a `HumanRoleRatingsStore`.
#[must_use]
pub fn compute_rater_calibration_summary(
    pool_doc: Option<&Value>,
    store: &HumanRoleRatingsStore,
) -> HumanRaterSummaryWire {
    let pool: Vec<PoolRoleLite> = pool_doc
        .and_then(|doc| doc.get("roles"))
        .and_then(Value::as_array)
        .map_or_default(|arr| {
            arr.iter()
                .filter_map(|v| serde_json::from_value::<PoolRoleLite>(v.clone()).ok())
                .collect()
        });
    let pool_by_key: HashMap<&str, &PoolRoleLite> =
        pool.iter().map(|p| (p.role_key.as_str(), p)).collect();
    let valid_ratings: Vec<&HumanRoleRatingEntry> = store
        .ratings
        .iter()
        .filter(|r| pool_by_key.contains_key(r.role_key.as_str()))
        .collect();

    if valid_ratings.is_empty() {
        return HumanRaterSummaryWire::default();
    }

    let mut by_rater: BTreeMap<&str, Vec<&HumanRoleRatingEntry>> = BTreeMap::new();
    let mut raw_by_role_and_rater: BTreeMap<&str, BTreeMap<&str, u8>> = BTreeMap::new();
    for r in &valid_ratings {
        by_rater.entry(r.rater_slug.as_str()).or_default().push(*r);
        raw_by_role_and_rater
            .entry(r.role_key.as_str())
            .or_default()
            .insert(r.rater_slug.as_str(), r.rating1_to5);
    }

    let mutual_role_keys: Vec<&str> = raw_by_role_and_rater
        .iter()
        .filter_map(|(&rk, m)| (m.len() >= 2).then_some(rk))
        .collect();

    let use_full_mutual = mutual_role_keys.len() >= 16;
    let mut alignment_group_mean: HashMap<&str, f64> = HashMap::new();
    for (&rk, m) in &raw_by_role_and_rater {
        let Some(item) = pool_by_key.get(rk) else {
            continue;
        };
        if if use_full_mutual {
            m.len() >= 2
        } else {
            item.is_shared_anchor
        } {
            let vals: Vec<f64> = m.values().map(|&v| f64::from(v)).collect();
            alignment_group_mean.insert(rk, mean_slice(&vals));
        }
    }

    let mut rater_offset: HashMap<&str, f64> = HashMap::new();
    for (&slug, list) in &by_rater {
        let diffs: Vec<f64> = list
            .iter()
            .filter_map(|r| {
                alignment_group_mean
                    .get(r.role_key.as_str())
                    .map(|&gm| f64::from(r.rating1_to5) - gm)
            })
            .collect();
        let offset = if diffs.is_empty() {
            0.0
        } else {
            let n = diffs.len() as f64;
            round4((n / (n + 3.0)) * mean_slice(&diffs))
        };
        rater_offset.insert(slug, offset);
    }

    let raters = build_rater_profiles(&by_rater, &pool_by_key, &rater_offset);
    let (shared_anchor_corr, mutual_overlap_corr, mutual_within_ai_pw) =
        compute_inter_rater_metrics(&by_rater, &pool_by_key, &rater_offset);

    let mut aligned_by_role: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for r in &valid_ratings {
        let off = rater_offset
            .get(r.rater_slug.as_str())
            .copied()
            .unwrap_or(0.0);
        let adj = (f64::from(r.rating1_to5) - off).clamp(1.0, 5.0);
        aligned_by_role
            .entry(r.role_key.as_str())
            .or_default()
            .push(adj);
    }

    let rated_entries: Vec<(&PoolRoleLite, f64, usize)> = aligned_by_role
        .iter()
        .filter_map(|(&rk, xs)| {
            pool_by_key
                .get(rk)
                .map(|&role| (role, mean_slice(xs), xs.len()))
        })
        .collect();

    let mut g_win = 0usize;
    let mut g_tot = 0usize;
    for i in 0..rated_entries.len() {
        for j in (i + 1)..rated_entries.len() {
            let (ra, ha, _) = rated_entries[i];
            let (rb, hb, _) = rated_entries[j];
            if (ha - hb).abs() < 0.25
                || (ra.model_composite100 - rb.model_composite100).abs() < 1e-12
            {
                continue;
            }
            g_tot += 1;
            if (ha - hb) * (ra.model_composite100 - rb.model_composite100) > 0.0 {
                g_win += 1;
            }
        }
    }

    let mut sleepers: Vec<(&PoolRoleLite, f64, usize, f64)> = rated_entries
        .iter()
        .filter_map(|&(role, h_mean, n)| {
            let gap = h_mean - map_model_composite100_to_1to5(role.model_composite100);
            (h_mean >= 3.9 && gap >= 0.55).then_some((role, h_mean, n, gap))
        })
        .collect();
    sleepers.sort_by(|a, b| b.3.total_cmp(&a.3));
    let human_loved_sleepers: Vec<RoleDisagreementWire> = sleepers
        .into_iter()
        .take(8)
        .map(|(role, h_mean, n, _)| RoleDisagreementWire {
            role_key: role.role_key.clone(),
            card_id: role.card_id.clone(),
            powers: role.powers.clone(),
            flat_name: role.flat_name.clone(),
            human_mean1_to5: round2(h_mean),
            model_composite100: role.model_composite100,
            rater_count: n,
        })
        .collect();

    let mut false_pos: Vec<(&PoolRoleLite, f64, usize, f64)> = rated_entries
        .iter()
        .filter_map(|&(role, h_mean, n)| {
            let gap = map_model_composite100_to_1to5(role.model_composite100) - h_mean;
            (h_mean <= 2.6 && gap >= 0.65).then_some((role, h_mean, n, gap))
        })
        .collect();
    false_pos.sort_by(|a, b| b.3.total_cmp(&a.3));
    let model_overrated_false_positives: Vec<RoleDisagreementWire> = false_pos
        .into_iter()
        .take(8)
        .map(|(role, h_mean, n, _)| RoleDisagreementWire {
            role_key: role.role_key.clone(),
            card_id: role.card_id.clone(),
            powers: role.powers.clone(),
            flat_name: role.flat_name.clone(),
            human_mean1_to5: round2(h_mean),
            model_composite100: role.model_composite100,
            rater_count: n,
        })
        .collect();

    let ordered_slugs: Vec<String> = raters.iter().map(|r| r.rater_slug.clone()).collect();
    let consensus = compute_consensus_breakdown(
        &pool,
        &pool_by_key,
        &by_rater,
        &ordered_slugs,
        &raw_by_role_and_rater,
        &mutual_role_keys,
    );

    HumanRaterSummaryWire {
        total_ratings_count: valid_ratings.len(),
        distinct_raters_count: by_rater.len(),
        distinct_roles_rated_count: aligned_by_role.len(),
        shared_anchor_inter_rater_correlation: shared_anchor_corr,
        mutual_overlap_count: mutual_role_keys.len(),
        mutual_overlap_inter_rater_correlation: mutual_overlap_corr,
        mutual_overlap_within_ai_pairwise_pct: mutual_within_ai_pw,
        overall_human_model_pairwise_concordance_pct: (g_tot > 0)
            .then(|| round2((g_win as f64) * 100.0 / (g_tot as f64))),
        raters,
        ppi_by_register: build_category_ppi(
            RATER_REGISTERS,
            &pool,
            &pool_by_key,
            &valid_ratings,
            &rater_offset,
            |p| p.register.as_str(),
        ),
        ppi_by_ontology: build_category_ppi(
            RATER_ONTOLOGIES,
            &pool,
            &pool_by_key,
            &valid_ratings,
            &rater_offset,
            |p| p.ontology.as_str(),
        ),
        ppi_by_world_layer: build_category_ppi(
            RATER_WORLD_LAYERS,
            &pool,
            &pool_by_key,
            &valid_ratings,
            &rater_offset,
            |p| p.world_layer.as_str(),
        ),
        ppi_by_syntactic_frame: build_category_ppi(
            RATER_SYNTACTIC_FRAMES,
            &pool,
            &pool_by_key,
            &valid_ratings,
            &rater_offset,
            |p| p.syntactic_frame.as_str(),
        ),
        human_loved_sleepers,
        model_overrated_false_positives,
        deconfounded_craft_vs_familiarity: Some(consensus.craft),
        consensus_classics: consensus.classics,
        consensus_ai_breakthroughs: consensus.breakthroughs,
        unanimous_ai_slop: consensus.slop,
        cold_reader_blind_spots: consensus.blind_spots,
        cold_reader_sleepers: consensus.sleepers,
    }
}
