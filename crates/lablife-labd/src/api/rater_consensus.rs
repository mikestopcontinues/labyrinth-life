//! De-confounded Craft vs. Creator Familiarity and 5 multi-rater consensus matrix buckets
//! (`consensusClassics`, `consensusAiBreakthroughs`, `unanimousAiSlop`, `coldReaderBlindSpots`,
//! `coldReaderSleepers`) supporting `api::rater_stats`.

use lablife_jury::HumanRoleRatingEntry;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[inline]
pub(super) fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

#[inline]
pub(super) fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

#[inline]
pub(super) fn mean_slice(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        0.0
    } else {
        xs.iter().sum::<f64>() / (xs.len() as f64)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PoolRoleLite {
    pub role_key: String,
    pub card_id: String,
    pub powers: [String; 2],
    pub flat_name: String,
    #[serde(default)]
    pub is_canonical_original: bool,
    #[serde(default)]
    pub is_shared_anchor: bool,
    #[serde(default)]
    pub ontology: String,
    #[serde(default)]
    pub world_layer: String,
    #[serde(default)]
    pub register: String,
    #[serde(default)]
    pub syntactic_frame: String,
    pub model_composite100: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsensusMatrixItemWire {
    pub role_key: String,
    pub card_id: String,
    pub powers: [String; 2],
    pub flat_name: String,
    pub is_canonical_original: bool,
    pub register: String,
    pub rater_scores: BTreeMap<String, u8>,
    pub human_mean1_to5: f64,
    pub blend6040_score1_to5: f64,
    pub model_composite100: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeconfoundedCraftWire {
    pub canonical_count: usize,
    pub synthetic_count: usize,
    pub author_rater_slug: Option<String>,
    pub cold_reader_slug: Option<String>,
    pub author_canonical_mean1_to5: Option<f64>,
    pub author_synthetic_mean1_to5: Option<f64>,
    pub cold_reader_canonical_mean1_to5: Option<f64>,
    pub cold_reader_synthetic_mean1_to5: Option<f64>,
    pub cold_reader_craft_gap_stars: Option<f64>,
    pub creator_familiarity_gap_stars: Option<f64>,
    pub canonical_model_mean100: f64,
    pub synthetic_model_mean100: f64,
    pub model_self_preference_pts: f64,
}

pub(super) struct ConsensusOutputs {
    pub craft: DeconfoundedCraftWire,
    pub classics: Vec<ConsensusMatrixItemWire>,
    pub breakthroughs: Vec<ConsensusMatrixItemWire>,
    pub slop: Vec<ConsensusMatrixItemWire>,
    pub blind_spots: Vec<ConsensusMatrixItemWire>,
    pub sleepers: Vec<ConsensusMatrixItemWire>,
}

pub(super) fn compute_consensus_breakdown(
    pool: &[PoolRoleLite],
    pool_by_key: &HashMap<&str, &PoolRoleLite>,
    by_rater: &BTreeMap<&str, Vec<&HumanRoleRatingEntry>>,
    ordered_rater_slugs: &[String],
    raw_by_role_and_rater: &BTreeMap<&str, BTreeMap<&str, u8>>,
    mutual_role_keys: &[&str],
) -> ConsensusOutputs {
    let canon_scores: Vec<f64> = pool
        .iter()
        .filter(|p| p.is_canonical_original)
        .map(|p| p.model_composite100)
        .collect();
    let synth_scores: Vec<f64> = pool
        .iter()
        .filter(|p| !p.is_canonical_original)
        .map(|p| p.model_composite100)
        .collect();
    let canon_model_mean = round2(mean_slice(&canon_scores));
    let synth_model_mean = round2(mean_slice(&synth_scores));

    let author_slug: Option<&str> = if by_rater.contains_key("mike") {
        Some("mike")
    } else {
        ordered_rater_slugs.first().map(String::as_str)
    };
    let cold_slug: Option<&str> = ordered_rater_slugs
        .iter()
        .map(String::as_str)
        .find(|s| Some(*s) != author_slug);

    let mean_for_subset = |slug: Option<&str>, is_canon: bool| -> Option<f64> {
        let s = slug?;
        let vals: Vec<f64> = by_rater
            .get(s)?
            .iter()
            .filter(|r| {
                pool_by_key
                    .get(r.role_key.as_str())
                    .is_some_and(|p| p.is_canonical_original == is_canon)
            })
            .map(|r| f64::from(r.rating1_to5))
            .collect();
        (!vals.is_empty()).then(|| round2(mean_slice(&vals)))
    };

    let auth_canon = mean_for_subset(author_slug, true);
    let auth_synth = mean_for_subset(author_slug, false);
    let cold_canon = mean_for_subset(cold_slug, true);
    let cold_synth = mean_for_subset(cold_slug, false);
    let cold_craft_gap = match (cold_canon, cold_synth) {
        (Some(c), Some(s)) => Some(round2(c - s)),
        _ => None,
    };
    let auth_gap = match (auth_canon, auth_synth) {
        (Some(c), Some(s)) => Some(round2(c - s)),
        _ => None,
    };
    let creator_fam_gap = match (auth_gap, cold_craft_gap) {
        (Some(a), Some(c)) => Some(round2(a - c)),
        _ => None,
    };

    let craft = DeconfoundedCraftWire {
        canonical_count: canon_scores.len(),
        synthetic_count: synth_scores.len(),
        author_rater_slug: author_slug.map(ToOwned::to_owned),
        cold_reader_slug: cold_slug.map(ToOwned::to_owned),
        author_canonical_mean1_to5: auth_canon,
        author_synthetic_mean1_to5: auth_synth,
        cold_reader_canonical_mean1_to5: cold_canon,
        cold_reader_synthetic_mean1_to5: cold_synth,
        cold_reader_craft_gap_stars: cold_craft_gap,
        creator_familiarity_gap_stars: creator_fam_gap,
        canonical_model_mean100: canon_model_mean,
        synthetic_model_mean100: synth_model_mean,
        model_self_preference_pts: round2(synth_model_mean - canon_model_mean),
    };

    let mutual_items: Vec<ConsensusMatrixItemWire> = mutual_role_keys
        .iter()
        .filter_map(|&rk| {
            let role = pool_by_key.get(rk)?;
            let r_map = raw_by_role_and_rater.get(rk)?;
            let scores_obj: BTreeMap<String, u8> =
                r_map.iter().map(|(&s, &v)| (s.to_owned(), v)).collect();
            let vals: Vec<f64> = r_map.values().map(|&v| f64::from(v)).collect();
            let a_score = author_slug.and_then(|s| r_map.get(s).copied());
            let c_score = cold_slug.and_then(|s| r_map.get(s).copied());
            let blend6040 = match (a_score, c_score) {
                (Some(a), Some(c)) => round2(0.6 * f64::from(a) + 0.4 * f64::from(c)),
                _ => round2(mean_slice(&vals)),
            };
            Some(ConsensusMatrixItemWire {
                role_key: rk.to_owned(),
                card_id: role.card_id.clone(),
                powers: role.powers.clone(),
                flat_name: role.flat_name.clone(),
                is_canonical_original: role.is_canonical_original,
                register: role.register.clone(),
                rater_scores: scores_obj,
                human_mean1_to5: round2(mean_slice(&vals)),
                blend6040_score1_to5: blend6040,
                model_composite100: role.model_composite100,
            })
        })
        .collect();

    let mut classics: Vec<ConsensusMatrixItemWire> = mutual_items
        .iter()
        .filter(|x| x.is_canonical_original && x.human_mean1_to5 >= 4.0)
        .cloned()
        .collect();
    classics.sort_by(|a, b| {
        b.human_mean1_to5
            .total_cmp(&a.human_mean1_to5)
            .then_with(|| b.blend6040_score1_to5.total_cmp(&a.blend6040_score1_to5))
    });
    classics.truncate(12);

    let mut breakthroughs: Vec<ConsensusMatrixItemWire> = mutual_items
        .iter()
        .filter(|x| {
            !x.is_canonical_original
                && x.human_mean1_to5 >= 3.5
                && x.rater_scores.values().all(|&v| v >= 3)
        })
        .cloned()
        .collect();
    breakthroughs.sort_by(|a, b| {
        b.human_mean1_to5
            .total_cmp(&a.human_mean1_to5)
            .then_with(|| b.blend6040_score1_to5.total_cmp(&a.blend6040_score1_to5))
    });
    breakthroughs.truncate(10);

    let mut slop: Vec<ConsensusMatrixItemWire> = mutual_items
        .iter()
        .filter(|x| !x.is_canonical_original && x.rater_scores.values().all(|&v| v == 1))
        .cloned()
        .collect();
    slop.sort_by(|a, b| b.model_composite100.total_cmp(&a.model_composite100));
    slop.truncate(12);

    let mut blind_spots = Vec::new();
    let mut sleepers = Vec::new();
    if let (Some(a_slug), Some(c_slug)) = (author_slug, cold_slug) {
        blind_spots = mutual_items
            .iter()
            .filter(|x| {
                x.is_canonical_original
                    && x.rater_scores.get(a_slug).copied().unwrap_or(0) >= 3
                    && x.rater_scores.get(c_slug).copied().unwrap_or(5) <= 2
            })
            .cloned()
            .collect();
        blind_spots.sort_by(|a, b| {
            a.rater_scores
                .get(c_slug)
                .copied()
                .unwrap_or(5)
                .cmp(&b.rater_scores.get(c_slug).copied().unwrap_or(5))
                .then_with(|| {
                    a.rater_scores
                        .get(a_slug)
                        .copied()
                        .unwrap_or(5)
                        .cmp(&b.rater_scores.get(a_slug).copied().unwrap_or(5))
                })
        });
        blind_spots.truncate(12);

        sleepers = mutual_items
            .iter()
            .filter(|x| {
                x.rater_scores.get(c_slug).copied().unwrap_or(0) >= 4
                    && x.rater_scores.get(a_slug).copied().unwrap_or(5) <= 2
            })
            .cloned()
            .collect();
        sleepers.sort_by(|a, b| {
            let da = i16::from(a.rater_scores.get(c_slug).copied().unwrap_or(0))
                - i16::from(a.rater_scores.get(a_slug).copied().unwrap_or(0));
            let db = i16::from(b.rater_scores.get(c_slug).copied().unwrap_or(0))
                - i16::from(b.rater_scores.get(a_slug).copied().unwrap_or(0));
            db.cmp(&da)
        });
        sleepers.truncate(10);
    }

    ConsensusOutputs {
        craft,
        classics,
        breakthroughs,
        slop,
        blind_spots,
        sleepers,
    }
}
