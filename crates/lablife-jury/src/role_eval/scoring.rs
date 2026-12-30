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

    let z_pointwise = w_grok * ((input.raw10.grok - stats.grok.mean10) / stats.grok.sd10)
        + w_fable * ((input.raw10.fable - stats.fable.mean10) / stats.fable.sd10)
        + w_astra * ((input.raw10.astra - stats.astra.mean10) / stats.astra.sd10)
        + w_carbon * ((input.raw10.carbon - stats.carbon.mean10) / stats.carbon.sd10)
        + w_d2 * ((input.raw10.decision2 - stats.decision2.mean10) / stats.decision2.sd10);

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

#[must_use]
pub fn compute_peer_set_harmony_pts(
    candidate_flat_name: &str,
    candidate_world_layer: RoleWorldLayer,
    peer_flat_names: &[String],
) -> f64 {
    let mut peer_counts: HashMap<String, usize> = HashMap::new();
    for pf in peer_flat_names {
        for st in extract_content_stems(pf) {
            *peer_counts.entry(st).or_insert(0) += 1;
        }
    }
    let mut collision_pts = 0.0;
    for st in extract_content_stems(candidate_flat_name) {
        let cnt = peer_counts.get(&st).copied().unwrap_or(0);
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
