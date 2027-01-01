//! Human rater PPI++ calibration store, per-rater anchor offset alignment, and
//! human-vs-model pairwise concordance powered by `lablife_audience::compute_ppi_estimate`.

use crate::error::{JuryError, JuryResult};
use crate::role_eval::All120Audit;
use lablife_audience::{PpiEstimate, compute_ppi_estimate};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

pub const CALIBRATION_POOL_FILENAME: &str = "human-role-calibration-pool.json";
const MAX_DROPPED_ROLE_KEY_SAMPLE: usize = 25;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanRoleCalibrationPoolEntry {
    pub role_key: String,
    pub model_composite100: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanRoleCalibrationPool {
    #[serde(default)]
    pub pool_id: String,
    pub roles: Vec<HumanRoleCalibrationPoolEntry>,
}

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
    pub dropped_rating_count: usize,
    pub dropped_role_keys: Vec<String>,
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
    let mut valid: Vec<&HumanRoleRatingEntry> = Vec::with_capacity(store.ratings.len());
    let mut dropped_rating_count = 0usize;
    let mut dropped_key_set: BTreeSet<&str> = BTreeSet::new();
    for r in &store.ratings {
        if model_composite100_by_role_key.contains_key(&r.role_key) {
            valid.push(r);
        } else {
            dropped_rating_count += 1;
            dropped_key_set.insert(r.role_key.as_str());
        }
    }
    let dropped_role_keys: Vec<String> = dropped_key_set
        .into_iter()
        .take(MAX_DROPPED_ROLE_KEY_SAMPLE)
        .map(ToOwned::to_owned)
        .collect();

    if valid.is_empty() {
        return HumanPpiCalibrationSummary {
            total_ratings_count: 0,
            distinct_raters_count: 0,
            distinct_roles_rated_count: 0,
            dropped_rating_count,
            dropped_role_keys,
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
    // Enforce PPI++'s disjoint labeled/unlabeled sample assumption: exclude any role already
    // represented in `aligned_by_role` from the unlabeled pool. When 100% of the pool is rated
    // (`unlabeled_f.is_empty()`), `compute_ppi_estimate` cleanly reduces to the sample mean & SE.
    let unlabeled_f: Vec<f64> = model_composite100_by_role_key
        .iter()
        .filter(|(rk, _)| !aligned_by_role.contains_key(rk.as_str()))
        .map(|(_, &m100)| map_model_composite100_to_1to5(m100))
        .collect();
    let ppi = if labeled_pairs.len() >= 2 {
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
        dropped_rating_count,
        dropped_role_keys,
        overall_human_model_pairwise_concordance_pct: (total_pairs > 0)
            .then(|| round2((wins as f64) * 100.0 / (total_pairs as f64))),
        ppi_mean_human_rating_1_to_5: ppi,
        mean_residual_human_minus_model: round2(mean_slice(&residuals)),
        raters,
    }
}

/// Resolves the calibration pool path, preferring an explicit `--pool` path or auto-discovering
/// a sibling `human-role-calibration-pool.json` next to `--ratings` when present.
#[must_use]
pub fn resolve_calibration_pool_path(
    ratings_path: &Path,
    explicit_pool: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(p) = explicit_pool {
        return Some(p.to_path_buf());
    }
    let sibling = ratings_path.parent()?.join(CALIBRATION_POOL_FILENAME);
    sibling.is_file().then_some(sibling)
}

/// Merges `All120Audit::ranked120` canonical roles and `HumanRoleCalibrationPool::roles`
/// (including non-canonical AI / Writers'-Room candidates) into a single `role_key -> composite100`
/// lookup map. Pool scores take precedence for overlapping roles so calibration aligns with the
/// active `human-role-calibration-pool.json` scale.
#[must_use]
pub fn build_calibration_model_map(
    all120: Option<&All120Audit>,
    pool: Option<&HumanRoleCalibrationPool>,
) -> HashMap<String, f64> {
    let cap = all120.map_or(0, |a| a.ranked120.len()) + pool.map_or(0, |p| p.roles.len());
    let mut model_map = HashMap::with_capacity(cap);
    if let Some(audit) = all120 {
        for r in &audit.ranked120 {
            model_map.insert(format!("{}::{}", r.id, r.flat_name), r.deck_composite100);
        }
    }
    if let Some(cal_pool) = pool {
        for entry in &cal_pool.roles {
            model_map.insert(entry.role_key.clone(), entry.model_composite100);
        }
    }
    model_map
}

fn read_json_file<T: serde::de::DeserializeOwned>(path: &Path) -> JuryResult<T> {
    let raw = std::fs::read_to_string(path).map_err(|source| JuryError::Io {
        path: path.display().to_string(),
        source,
    })?;
    Ok(serde_json::from_str(&raw)?)
}

/// Runs end-to-end human calibration from disk, merging auto-discovered/explicit calibration pool
/// entries with optional `all120` audit entries and failing loud on unmatched ratings unless
/// `allow_unmatched` is `true`.
pub fn run_calibrate_files(
    ratings_path: &Path,
    audit_path: Option<&Path>,
    explicit_pool_path: Option<&Path>,
    allow_unmatched: bool,
) -> JuryResult<HumanPpiCalibrationSummary> {
    let store: HumanRoleRatingsStore = read_json_file(ratings_path)?;
    let all120: Option<All120Audit> = match audit_path {
        Some(p) => Some(read_json_file(p)?),
        None => None,
    };
    let resolved_pool = resolve_calibration_pool_path(ratings_path, explicit_pool_path);
    let pool: Option<HumanRoleCalibrationPool> = match resolved_pool.as_deref() {
        Some(p) => Some(read_json_file(p)?),
        None => None,
    };

    if all120.is_none() && pool.is_none() {
        return Err(JuryError::InvalidInput(format!(
            "provide --pool <path> or --audit/--all120 <path> (no sibling `{CALIBRATION_POOL_FILENAME}` found next to `{}`)",
            ratings_path.display()
        )));
    }

    let model_map = build_calibration_model_map(all120.as_ref(), pool.as_ref());
    let summary = compute_human_ppi_calibration_summary(&store, &model_map);

    if summary.dropped_rating_count > 0 {
        if !allow_unmatched {
            return Err(JuryError::InvalidInput(format!(
                "dropped {} of {} human ratings unmatched by model map (sample keys: [{}]); pass --pool <path> with `{CALIBRATION_POOL_FILENAME}` or --allow-unmatched to proceed",
                summary.dropped_rating_count,
                store.ratings.len(),
                summary.dropped_role_keys.join(", ")
            )));
        }
        tracing::warn!(
            dropped_rating_count = summary.dropped_rating_count,
            total_input_ratings = store.ratings.len(),
            dropped_role_keys = ?summary.dropped_role_keys,
            "proceeding with unmatched human ratings because --allow-unmatched was set"
        );
    }

    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_ppi_excludes_labeled_roles_from_unlabeled_pool_and_handles_full_pool() {
        let mut store = HumanRoleRatingsStore::default();
        store = upsert_human_role_rating(
            &store,
            &UpsertHumanRatingInput {
                rater_name: "Mike",
                role_key: "c1::role one",
                card_id: "c1",
                flat_name: "role one",
                rating1_to5: 5,
                response_ms: None,
                now_iso: "2026-01-01T00:00:00Z",
            },
        )
        .expect("r1");
        store = upsert_human_role_rating(
            &store,
            &UpsertHumanRatingInput {
                rater_name: "Mike",
                role_key: "c2::role two",
                card_id: "c2",
                flat_name: "role two",
                rating1_to5: 3,
                response_ms: None,
                now_iso: "2026-01-01T00:00:01Z",
            },
        )
        .expect("r2");
        let mut model_map = HashMap::new();
        model_map.insert("c1::role one".to_owned(), 90.0);
        model_map.insert("c2::role two".to_owned(), 50.0);

        // When 100% of the pool is rated (m == 0 unlabeled), PPI++ reduces cleanly to sample mean.
        let full = compute_human_ppi_calibration_summary(&store, &model_map);
        let ppi_full = full
            .ppi_mean_human_rating_1_to_5
            .expect("m == 0 must still return exact sample-mean PPI estimate");
        assert_eq!(ppi_full.n_unlabeled, 0);
        assert_eq!(ppi_full.lambda, 0.0);
        assert!((ppi_full.mean - 4.0).abs() < 1e-6);

        // Adding 3 unrated pool entries yields exactly m = 3 disjoint unlabeled entries (not 5).
        model_map.insert("c3::role three".to_owned(), 70.0);
        model_map.insert("c4::role four".to_owned(), 80.0);
        model_map.insert("c5::role five".to_owned(), 60.0);
        let partial = compute_human_ppi_calibration_summary(&store, &model_map);
        let ppi_partial = partial
            .ppi_mean_human_rating_1_to_5
            .expect("disjoint unlabeled pool produces PPI++ estimate");
        assert_eq!(ppi_partial.n_labeled, 2);
        assert_eq!(ppi_partial.n_unlabeled, 3);
    }
}
