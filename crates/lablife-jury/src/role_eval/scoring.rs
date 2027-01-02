//! Unified Prompt-v2 `lambda = 0.25` Set-Fit scoring, orthogonal ontology/agency gate,
//! and peer set harmony. Obsolete Prompt-v1 double-penalizing syntactic/register/canonical-vs-AI
//! taxes have been removed because Prompt-v2 scores those directly in its rubric.

use super::types::{
    PROMPT_V2_SCORING_WEIGHTS, PooledModelStats, RawModelScores10, UNIFIED_191_PROMPT_V2_STATS,
};
use crate::linguistics::{
    RoleComedicDevice, RoleOntology, RoleRegister, RoleWorldLayer, compute_ontology_agency_gate_z,
    extract_content_stems, infer_default_ontology_from_agency,
};
use lablife_core::Power;
use std::collections::HashMap;

pub(super) fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn safe_weighted_z(weight: f64, raw_opt: Option<f64>, mean: f64, sd: f64) -> f64 {
    if weight == 0.0 || !weight.is_finite() || !mean.is_finite() {
        return 0.0;
    }
    let Some(raw) = raw_opt else {
        return 0.0;
    };
    if !raw.is_finite() || !sd.is_finite() || sd <= 1e-9 {
        return 0.0;
    }
    weight * ((raw - mean) / sd)
}

#[derive(Debug, Clone, Copy)]
pub struct SetFitScoreInput<'a> {
    pub flat_name: &'a str,
    pub raw10: RawModelScores10,
    pub powers: [Power; 2],
    pub inhabitable_agency10: f64,
    pub ontology: Option<RoleOntology>,
    pub register: Option<RoleRegister>,
    pub comedic_device: Option<RoleComedicDevice>,
    pub is_canonical_original: bool,
    pub set_harmony_pts: f64,
    pub plackett_luce_log_worth: f64,
    pub pooled_stats: Option<PooledModelStats>,
}

/// Deterministic Prompt-v2 unified `[0, 100]` Set-Fit Score using one common 191-card scale
/// and the `lambda = 0.25` 3-family frontier simplex weights `(0.0, 0.357, 0.125, 0.0, 0.518)`.
#[must_use]
pub fn compute_unified_set_fit_score_100(input: &SetFitScoreInput<'_>) -> f64 {
    let stats = input.pooled_stats.unwrap_or(UNIFIED_191_PROMPT_V2_STATS);
    let (w_grok, w_fable, w_astra, w_carbon, w_d2) = PROMPT_V2_SCORING_WEIGHTS;

    let opt_z = |w: f64, raw: Option<f64>, stat: Option<crate::role_eval::ModelStatPair>| -> f64 {
        stat.map_or(0.0, |st| safe_weighted_z(w, raw, st.mean10, st.sd10))
    };
    let z_pointwise = opt_z(w_grok, input.raw10.grok, stats.grok)
        + safe_weighted_z(
            w_fable,
            Some(input.raw10.fable),
            stats.fable.mean10,
            stats.fable.sd10,
        )
        + safe_weighted_z(
            w_astra,
            Some(input.raw10.astra),
            stats.astra.mean10,
            stats.astra.sd10,
        )
        + opt_z(w_carbon, input.raw10.carbon, stats.carbon)
        + safe_weighted_z(
            w_d2,
            Some(input.raw10.decision2),
            stats.decision2.mean10,
            stats.decision2.sd10,
        );

    let z_voice = if input.plackett_luce_log_worth.abs() > 1e-12 {
        0.58 * z_pointwise + 0.42 * (input.plackett_luce_log_worth / 1.85).clamp(-1.4, 1.4)
    } else {
        z_pointwise
    };

    let ontology = input
        .ontology
        .unwrap_or_else(|| infer_default_ontology_from_agency(input.inhabitable_agency10));
    // Apply the orthogonal agency gate symmetrically regardless of `is_canonical_original`.
    let gate_z = compute_ontology_agency_gate_z(ontology, input.inhabitable_agency10, false);
    let harm_z = (input.set_harmony_pts / 28.0).clamp(-2.2, 0.65);
    let eta = z_voice + gate_z + harm_z;
    let logit = 0.55 + 0.92 * eta;
    round2(100.0 / (1.0 + (-logit).exp()))
}

const GENERIC_ALLOWED_MULTI_STEMS: &[&str] = &[
    "maze",
    "quadrangle",
    "corridor",
    "hallway",
    "shortcut",
    "detour",
    "theseus",
    "professor",
    "minister",
];

/// Precomputed content-stem frequency index across a deck so per-card peer-harmony scoring runs
/// in `O(stems_per_card)` instead of cloning and re-stemming all `N - 1` peers on every card.
#[derive(Debug, Clone, Default)]
pub struct PeerStemIndex {
    stem_counts: HashMap<String, usize>,
    flat_name_counts: HashMap<String, usize>,
}

impl PeerStemIndex {
    #[must_use]
    pub fn from_flat_names<'a>(flat_names: impl IntoIterator<Item = &'a str>) -> Self {
        let mut idx = Self::default();
        for name in flat_names {
            idx.insert_flat_name(name);
        }
        idx
    }

    pub fn insert_flat_name(&mut self, flat_name: &str) {
        *self
            .flat_name_counts
            .entry(flat_name.to_owned())
            .or_insert(0) += 1;
        for st in extract_content_stems(flat_name) {
            *self.stem_counts.entry(st).or_insert(0) += 1;
        }
    }

    pub fn remove_flat_name(&mut self, flat_name: &str) {
        let Some(entry_cnt) = self.flat_name_counts.get_mut(flat_name) else {
            return;
        };
        if *entry_cnt <= 1 {
            self.flat_name_counts.remove(flat_name);
        } else {
            *entry_cnt -= 1;
        }
        for st in extract_content_stems(flat_name) {
            if let Some(cnt) = self.stem_counts.get_mut(&st) {
                if *cnt <= 1 {
                    self.stem_counts.remove(&st);
                } else {
                    *cnt -= 1;
                }
            }
        }
    }

    /// Scores `candidate_flat_name` against all indexed peers while excluding one card's active
    /// `excluded_self_flat_name` (only if actually present in the index), matching
    /// `compute_peer_set_harmony_pts` bit-for-bit.
    #[must_use]
    pub fn score_excluding(
        &self,
        candidate_flat_name: &str,
        candidate_world_layer: RoleWorldLayer,
        excluded_self_flat_name: Option<&str>,
    ) -> f64 {
        let excluded_stems = excluded_self_flat_name
            .filter(|name| self.flat_name_counts.get(*name).copied().unwrap_or(0) > 0)
            .map(extract_content_stems);
        let mut collision_pts = 0.0;
        for st in extract_content_stems(candidate_flat_name) {
            let total = self.stem_counts.get(&st).copied().unwrap_or(0);
            let self_cnt = excluded_stems
                .as_deref()
                .map_or(0, |xs| xs.iter().filter(|s| s.as_str() == st).count());
            let cnt = total.saturating_sub(self_cnt);
            let allow = if GENERIC_ALLOWED_MULTI_STEMS.contains(&st.as_str()) {
                2
            } else {
                1
            };
            if cnt >= allow {
                collision_pts -= 13.2 * ((cnt - allow + 1) as f64);
            }
        }
        let layer_bonus = match candidate_world_layer {
            RoleWorldLayer::DiegeticLabyrinthLore => 3.2,
            RoleWorldLayer::LifeNavigationMetaphor => 2.6,
            RoleWorldLayer::UniversalHumanMosaic => 1.4,
        };
        round2(collision_pts + layer_bonus)
    }
}

#[must_use]
pub fn compute_peer_set_harmony_pts(
    candidate_flat_name: &str,
    candidate_world_layer: RoleWorldLayer,
    peer_flat_names: &[String],
) -> f64 {
    let idx = PeerStemIndex::from_flat_names(peer_flat_names.iter().map(String::as_str));
    idx.score_excluding(candidate_flat_name, candidate_world_layer, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::role_eval::ModelStatPair;

    #[test]
    fn zero_sd_and_zero_weight_never_produce_nan() {
        let zero_stats = PooledModelStats {
            grok: Some(ModelStatPair {
                mean10: 7.0,
                sd10: 0.0,
            }),
            fable: ModelStatPair {
                mean10: 7.0,
                sd10: 0.0,
            },
            astra: ModelStatPair {
                mean10: 7.0,
                sd10: 0.0,
            },
            carbon: Some(ModelStatPair {
                mean10: 7.0,
                sd10: 0.0,
            }),
            decision2: ModelStatPair {
                mean10: 7.0,
                sd10: 0.0,
            },
        };
        let score = compute_unified_set_fit_score_100(&SetFitScoreInput {
            flat_name: "a velvet shortcut auditor",
            raw10: RawModelScores10 {
                grok: Some(7.0),
                fable: 7.0,
                astra: 8.5,
                carbon: Some(6.0),
                decision2: 7.0,
            },
            powers: [Power::Curiosity, Power::Logic],
            inhabitable_agency10: 8.0,
            ontology: None,
            register: None,
            comedic_device: None,
            is_canonical_original: false,
            set_harmony_pts: 2.6,
            plackett_luce_log_worth: 0.0,
            pooled_stats: Some(zero_stats),
        });
        assert!(
            score.is_finite(),
            "score must remain finite on zero-SD stats: {score}"
        );
        assert!((0.0..=100.0).contains(&score));
    }

    #[test]
    fn peer_stem_index_matches_compute_peer_set_harmony_pts_exactly() {
        let deck = [
            "a velvet shortcut auditor".to_owned(),
            "a bronze velvet clerk".to_owned(),
            "a maze corridor cartographer".to_owned(),
            "an impatient lantern broker".to_owned(),
        ];
        let idx = PeerStemIndex::from_flat_names(deck.iter().map(String::as_str));
        for (i, flat) in deck.iter().enumerate() {
            let peers: Vec<String> = deck
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, s)| s.clone())
                .collect();
            for layer in [
                RoleWorldLayer::DiegeticLabyrinthLore,
                RoleWorldLayer::LifeNavigationMetaphor,
                RoleWorldLayer::UniversalHumanMosaic,
            ] {
                assert_eq!(
                    idx.score_excluding(flat, layer, Some(flat)),
                    compute_peer_set_harmony_pts(flat, layer, &peers)
                );
            }
        }
        // Excluding a flat name that was never indexed must NOT subtract legitimate peer stems.
        assert_eq!(
            idx.score_excluding(
                "a velvet ledger clerk",
                RoleWorldLayer::UniversalHumanMosaic,
                Some("a velvet phantom never indexed"),
            ),
            compute_peer_set_harmony_pts(
                "a velvet ledger clerk",
                RoleWorldLayer::UniversalHumanMosaic,
                &deck,
            )
        );
    }
}
