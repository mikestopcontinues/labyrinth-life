//! Human rater PPI++ calibration store, per-rater anchor offset alignment, and
//! human-vs-model pairwise concordance powered by `lablife_audience::compute_ppi_estimate`.

use crate::error::{JuryError, JuryResult};
use lablife_audience::{PpiEstimate, compute_ppi_estimate};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanRoleRatingEntry {
    pub rater_name: String,
    pub rater_slug: String,
    pub role_key: String,
    pub card_id: String,
    pub flat_name: String,
    pub rating1_to5: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_ms: Option<u64>,
    pub rated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanRoleRatingsStore {
    pub version: u32,
    pub updated_at: String,
    pub ratings: Vec<HumanRoleRatingEntry>,
}

impl Default for HumanRoleRatingsStore {
    fn default() -> Self {
        Self {
            version: 1,
            updated_at: String::new(),
            ratings: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RaterProfileSummary {
    pub rater_slug: String,
    pub rater_name: String,
    pub ratings_count: usize,
    pub mean_rating1_to5: f64,
    pub sd_rating1_to5: f64,
    pub anchor_offset_vs_group: f64,
    pub last_rated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanPpiCalibrationSummary {
    pub total_ratings_count: usize,
    pub distinct_raters_count: usize,
    pub distinct_roles_rated_count: usize,
    pub overall_human_model_pairwise_concordance_pct: Option<f64>,
    pub ppi_mean_human_rating_1_to_5: Option<PpiEstimate>,
    pub mean_residual_human_minus_model: f64,
    pub raters: Vec<RaterProfileSummary>,
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

fn mean_slice(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        0.0
    } else {
        xs.iter().sum::<f64>() / (xs.len() as f64)
    }
}

#[must_use]
pub fn normalize_rater_slug(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = true;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_owned()
}

/// Maps a model `composite100` score onto the 1..5 human rating scale using the canonical
/// empirically calibrated curve shared with `apps/lllab/src/lib/domain/humanRoleRater.ts`.
#[must_use]
pub fn map_model_composite100_to_1to5(composite100: f64) -> f64 {
    let t = ((composite100 - 25.0) / 68.0).clamp(0.0, 1.0);
    round4((1.15 + 3.7 * t).clamp(1.0, 5.0))
}

#[derive(Debug, Clone, Copy)]
pub struct UpsertHumanRatingInput<'a> {
    pub rater_name: &'a str,
    pub role_key: &'a str,
    pub card_id: &'a str,
    pub flat_name: &'a str,
    pub rating1_to5: u8,
    pub response_ms: Option<u64>,
    pub now_iso: &'a str,
}

/// Pure immutable upsert of a human `1..=5` rating for `(rater_slug, role_key)`.
pub fn upsert_human_role_rating(
    store: &HumanRoleRatingsStore,
    input: &UpsertHumanRatingInput<'_>,
) -> JuryResult<HumanRoleRatingsStore> {
    let clean_name = input.rater_name.trim();
    let slug = normalize_rater_slug(clean_name);
    if slug.is_empty() {
        return Err(JuryError::InvalidInput(
            "rater name cannot be empty".to_owned(),
        ));
    }
    if !(1..=5).contains(&input.rating1_to5) {
        return Err(JuryError::InvalidInput(format!(
            "rating must be an integer 1..=5, received {}",
            input.rating1_to5
        )));
    }

    let next_entry = HumanRoleRatingEntry {
        rater_name: clean_name.to_owned(),
        rater_slug: slug.clone(),
        role_key: input.role_key.to_owned(),
        card_id: input.card_id.to_owned(),
        flat_name: input.flat_name.to_owned(),
        rating1_to5: input.rating1_to5,
        response_ms: input.response_ms,
        rated_at: input.now_iso.to_owned(),
    };

    let mut next_ratings = store.ratings.clone();
    if let Some(existing) = next_ratings
        .iter_mut()
        .find(|r| r.rater_slug == slug && r.role_key == input.role_key)
    {
        *existing = next_entry;
    } else {
        next_ratings.push(next_entry);
    }

    Ok(HumanRoleRatingsStore {
        version: 1,
        updated_at: input.now_iso.to_owned(),
        ratings: next_ratings,
    })
}

/// Pure immutable removal of a rater's rating on a specific `role_key`.
#[must_use]
pub fn remove_human_role_rating(
    store: &HumanRoleRatingsStore,
    rater_name: &str,
    role_key: &str,
    now_iso: &str,
) -> HumanRoleRatingsStore {
    let slug = normalize_rater_slug(rater_name);
    let ratings = store
        .ratings
        .iter()
        .filter(|r| !(r.rater_slug == slug && r.role_key == role_key))
        .cloned()
        .collect();
    HumanRoleRatingsStore {
        version: 1,
        updated_at: now_iso.to_owned(),
        ratings,
    }
}

/// Computes per-rater offset alignment, pairwise human-vs-model concordance, and a PPI++
/// calibrated mean human rating estimate (`lablife_audience::compute_ppi_estimate`) against
/// the full pool of model `composite100` predictions keyed by `role_key`.
#[must_use]
pub fn compute_human_ppi_calibration_summary<S: std::hash::BuildHasher>(
    store: &HumanRoleRatingsStore,
    model_composite100_by_role_key: &HashMap<String, f64, S>,
) -> HumanPpiCalibrationSummary {
    let valid: Vec<&HumanRoleRatingEntry> = store
        .ratings
        .iter()
        .filter(|r| model_composite100_by_role_key.contains_key(&r.role_key))
        .collect();

    if valid.is_empty() {
        return HumanPpiCalibrationSummary {
            total_ratings_count: 0,
            distinct_raters_count: 0,
            distinct_roles_rated_count: 0,
            overall_human_model_pairwise_concordance_pct: None,
            ppi_mean_human_rating_1_to_5: None,
            mean_residual_human_minus_model: 0.0,
            raters: Vec::new(),
        };
    }

    let mut by_rater: BTreeMap<&str, Vec<&HumanRoleRatingEntry>> = BTreeMap::new();
    for r in &valid {
        by_rater.entry(&r.rater_slug).or_default().push(*r);
    }

    let global_mean = mean_slice(
        &valid
            .iter()
            .map(|r| f64::from(r.rating1_to5))
            .collect::<Vec<_>>(),
    );

    let mut rater_offsets: HashMap<&str, f64> = HashMap::new();
    let mut raters = Vec::with_capacity(by_rater.len());
    for (slug, entries) in &by_rater {
        let vals: Vec<f64> = entries.iter().map(|e| f64::from(e.rating1_to5)).collect();
        let m = mean_slice(&vals);
        let sd = if vals.len() > 1 {
            let var = vals.iter().map(|v| (v - m).powi(2)).sum::<f64>() / ((vals.len() - 1) as f64);
            var.sqrt()
        } else {
            0.0
        };
        let offset = round2(m - global_mean);
        rater_offsets.insert(*slug, offset);
        let last_rated_at = entries
            .iter()
            .map(|e| e.rated_at.as_str())
            .max()
            .unwrap_or("")
            .to_owned();
        raters.push(RaterProfileSummary {
            rater_slug: (*slug).to_owned(),
            rater_name: entries
                .first()
                .map_or_else(|| (*slug).to_owned(), |e| e.rater_name.clone()),
            ratings_count: entries.len(),
            mean_rating1_to5: round2(m),
            sd_rating1_to5: round2(sd),
            anchor_offset_vs_group: offset,
            last_rated_at,
        });
    }

    let mut aligned_by_role: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for r in &valid {
        let off = rater_offsets
            .get(r.rater_slug.as_str())
            .copied()
            .unwrap_or(0.0);
        let adj = (f64::from(r.rating1_to5) - off).clamp(1.0, 5.0);
        aligned_by_role.entry(&r.role_key).or_default().push(adj);
    }

    let mut labeled_y = Vec::with_capacity(aligned_by_role.len());
    let mut labeled_f = Vec::with_capacity(aligned_by_role.len());
    let mut rated_pairs: Vec<(f64, f64)> = Vec::with_capacity(aligned_by_role.len());

    for (rk, xs) in &aligned_by_role {
        let h_mean = mean_slice(xs);
        if let Some(&m100) = model_composite100_by_role_key.get(*rk) {
            let m5 = map_model_composite100_to_1to5(m100);
            labeled_y.push(h_mean);
            labeled_f.push(m5);
            rated_pairs.push((h_mean, m100));
        }
    }

    let mut wins = 0usize;
    let mut total_pairs = 0usize;
    for i in 0..rated_pairs.len() {
        for j in (i + 1)..rated_pairs.len() {
            let (ha, ma) = rated_pairs[i];
            let (hb, mb) = rated_pairs[j];
            if (ha - hb).abs() < 0.25 || (ma - mb).abs() < 1e-9 {
                continue;
            }
            total_pairs += 1;
            if (ha - hb) * (ma - mb) > 0.0 {
                wins += 1;
            }
        }
    }

    let labeled_pairs: Vec<(f64, f64)> = labeled_y
        .iter()
        .copied()
        .zip(labeled_f.iter().copied())
        .collect();
    let unlabeled_f: Vec<f64> = model_composite100_by_role_key
        .values()
        .map(|&m100| map_model_composite100_to_1to5(m100))
        .collect();
    let ppi = if labeled_pairs.len() >= 2 && unlabeled_f.len() >= 2 {
        compute_ppi_estimate(&labeled_pairs, &unlabeled_f).ok()
    } else {
        None
    };

    let residuals: Vec<f64> = labeled_y
        .iter()
        .zip(&labeled_f)
        .map(|(y, f)| y - f)
        .collect();

    HumanPpiCalibrationSummary {
        total_ratings_count: valid.len(),
        distinct_raters_count: by_rater.len(),
        distinct_roles_rated_count: aligned_by_role.len(),
        overall_human_model_pairwise_concordance_pct: (total_pairs > 0)
            .then(|| round2((wins as f64) * 100.0 / (total_pairs as f64))),
        ppi_mean_human_rating_1_to_5: ppi,
        mean_residual_human_minus_model: round2(mean_slice(&residuals)),
        raters,
    }
}
