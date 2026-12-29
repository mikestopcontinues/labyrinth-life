//! Calibrated 2-human PPI++ Set-Fit scoring, syntactic anti-AI-slop gates, and peer set harmony.

use super::types::{
    AI_1222_POOLED_STATS, CANONICAL_120_POOLED_STATS, PooledModelStats, RawModelScores10,
};
use crate::linguistics::{
    RoleComedicDevice, RoleOntology, RoleRegister, RoleSlopSignal, RoleSyntacticFrame,
    RoleWorldLayer, compute_ontology_agency_gate_z, extract_content_stems,
    extract_role_linguistic_features_with_canon, infer_default_ontology_from_agency,
    is_boundary_power_pair,
};
use lablife_core::Power;
use regex::Regex;
use std::collections::HashMap;
use std::sync::OnceLock;

pub(super) fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

pub(super) fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

fn rx_reused_canonical_lore() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    #[allow(clippy::expect_used)]
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(l\.?\s*l\.?\s*u\.?|labyrinth life university|hallball|mazonia|mazeton|mazeland|mazeman|brawntown|leftward province|exit[-\s]+seekers|junior maze explorers|gingerbread hallways|whose maze|critical maze theory|maze pope)\b",
        )
        .expect("static regex")
    })
}

fn rx_crisp_who_twist() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    #[allow(clippy::expect_used)]
    RE.get_or_init(|| Regex::new(r"(?i)\bwho\s+[a-z]+\b").expect("static regex"))
}

/// Syntactic compression & anti-AI-slop z-score adjustment calibrated via 2-human PPI++ + LOCO.
#[must_use]
pub fn compute_syntactic_compression_gate_z(flat_name: &str, is_canonical: bool) -> f64 {
    if is_canonical {
        return 0.0;
    }
    let ling = extract_role_linguistic_features_with_canon(flat_name, false);
    let mut adj = 0.0;
    if ling.has_signal(RoleSlopSignal::BareVerbFragment) {
        adj -= 0.85;
    } else if ling.syntactic_frame == RoleSyntacticFrame::ParticipialOrRelativeClause {
        let crisp_who = rx_crisp_who_twist().is_match(flat_name) && ling.word_count <= 8;
        if !crisp_who {
            adj -= 0.42;
        }
    }
    if ling.has_signal(RoleSlopSignal::PunPlaceCliche) {
        adj -= 0.95;
    } else if ling.syntactic_frame == RoleSyntacticFrame::PossessiveGenitiveTitle {
        adj -= 0.22;
    }
    if ling.has_signal(RoleSlopSignal::FakeFirstNameVignette) {
        adj -= 1.25;
    }
    if ling.has_signal(RoleSlopSignal::AcademicSatJargon) {
        adj -= 1.15;
    }
    if ling.word_count > 6 {
        adj -= 0.11 * ((ling.word_count - 6) as f64);
    }
    if ling.has_alliteration_or_assonance
        && !ling.has_signal(RoleSlopSignal::PunPlaceCliche)
        && !ling.has_signal(RoleSlopSignal::BareVerbFragment)
        && !ling.has_signal(RoleSlopSignal::FakeFirstNameVignette)
    {
        adj += 0.08;
    }
    round4(adj)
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

/// Deterministic 2-human PPI++ calibrated `[0, 100]` Set-Fit Score.
#[must_use]
pub fn compute_unified_set_fit_score_100(input: &SetFitScoreInput<'_>) -> f64 {
    let is_canon = input.is_canonical_original;
    let stats = input.pooled_stats.unwrap_or(if is_canon {
        CANONICAL_120_POOLED_STATS
    } else {
        AI_1222_POOLED_STATS
    });
    let (w_grok, w_fable, w_astra, w_carbon, w_d2) = if is_canon {
        (0.12, 0.24, 0.20, 0.10, 0.34)
    } else {
        (0.02, 0.34, 0.22, 0.14, 0.28)
    };

    let z_pointwise = w_grok * ((input.raw10.grok - stats.grok.mean10) / stats.grok.sd10)
        + w_fable * ((input.raw10.fable - stats.fable.mean10) / stats.fable.sd10)
        + w_astra * ((input.raw10.astra - stats.astra.mean10) / stats.astra.sd10)
        + w_carbon * ((input.raw10.carbon - stats.carbon.mean10) / stats.carbon.sd10)
        + w_d2 * ((input.raw10.decision2 - stats.decision2.mean10) / stats.decision2.sd10);

    let z_voice = if !is_canon && input.plackett_luce_log_worth.abs() > 1e-12 {
        0.58 * z_pointwise + 0.42 * (input.plackett_luce_log_worth / 1.85).clamp(-1.4, 1.4)
    } else {
        z_pointwise
    };

    let ontology = input
        .ontology
        .unwrap_or_else(|| infer_default_ontology_from_agency(input.inhabitable_agency10));
    let gate_z = compute_ontology_agency_gate_z(ontology, input.inhabitable_agency10, is_canon);
    let syntactic_z = compute_syntactic_compression_gate_z(input.flat_name, is_canon);
    let ling = extract_role_linguistic_features_with_canon(input.flat_name, is_canon);

    let mut ppi_tax_z = if is_canon { 0.22 } else { -0.12 };
    match input.register {
        Some(RoleRegister::DeadpanMetaRestraint) => ppi_tax_z += 0.28,
        Some(RoleRegister::AbsurdistMythicPlay) => ppi_tax_z += 0.12,
        Some(RoleRegister::AspirationalHumanWarmth) if !is_canon => ppi_tax_z -= 0.36,
        _ => {}
    }
    if !is_canon {
        match input.comedic_device {
            Some(RoleComedicDevice::SelfDetonatingOxymoron) => ppi_tax_z += 0.22,
            Some(RoleComedicDevice::LexicalBlendIdiomTwist)
                if ling.has_signal(RoleSlopSignal::BareProperNamePun) =>
            {
                ppi_tax_z -= if input.register == Some(RoleRegister::HighbrowIntellectualWit) {
                    1.05
                } else {
                    0.65
                };
            }
            Some(RoleComedicDevice::NamedCharacterPathos) => ppi_tax_z -= 0.55,
            _ => {}
        }
    }

    let non_boundary_clunker_z = if is_canon
        && !is_boundary_power_pair(input.powers)
        && input.raw10.fable < 5.4
        && input.raw10.decision2 < 3.9
    {
        -0.28
    } else {
        0.0
    };
    let reused_canon_z = if !is_canon && rx_reused_canonical_lore().is_match(input.flat_name) {
        -0.85
    } else {
        0.0
    };
    let harm_z = (input.set_harmony_pts / 28.0).clamp(-2.2, 0.65);
    let eta = z_voice
        + ppi_tax_z
        + syntactic_z
        + gate_z
        + harm_z
        + reused_canon_z
        + non_boundary_clunker_z;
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
