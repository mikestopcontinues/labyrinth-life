//! Strictly typed input, config, and output schemas for
//! [`super::release_convergence::try_compute_release_convergence`].

use super::error::{AudienceError, AudienceResult};
use super::solo::require_finite;
use super::solo_portfolio::DEFAULT_PAIR_RULES_OVERHEAD_BGG;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Explicit provenance tag separating empirically estimated model outputs from modeled assumptions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceTier {
    EmpiricalModel,
    ModeledAssumption,
}

/// Top-level studio pillar participating in box release convergence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleasePillarId {
    MultiRules,
    SoloMode,
    RoleDeck,
    VisualPrintCraft,
}

/// Qualitative implementation effort band for ranked improvement levers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffortLevel {
    Low,
    Medium,
    High,
}

/// One additive step inside the Box Release BGG convergence waterfall.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvergenceContribution {
    pub label: String,
    pub pillar: ReleasePillarId,
    pub delta_bgg: f64,
    pub evidence_tier: EvidenceTier,
    pub note: String,
}

/// Current selected Multiplayer (2P–5P) ruleset evaluation from BGG CQR v3.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiRulesConvergenceInput {
    pub label: String,
    pub cqr_bgg: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cqr80: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cqr90: Option<[f64; 2]>,
    #[serde(default)]
    pub player_count_bgg: BTreeMap<u8, f64>,
    #[serde(default)]
    pub buyer_segment_bgg: BTreeMap<String, f64>,
    pub cv_rmse_bgg: f64,
    pub top_tail_bias_bgg: f64,
    pub measured_games_on_selected: usize,
    pub is_surrogate_estimate: bool,
}

/// Current selected 1P Solo mode (or 2-mode pair) evaluation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloConvergenceInput {
    pub mode_id: String,
    pub archetype: String,
    pub solo_bgg: f64,
    pub solo_not_rec_pct: f64,
    pub solo_voter_share: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_second_mode_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_effective_bgg: Option<f64>,
    pub pair_rules_overhead_bgg: f64,
    /// Fraction of Expert defeats caused by `RivalBeatTarget` (e.g. `0.055` on Auditor's Spotlight).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rival_beat_target_share: Option<f64>,
    /// Number of fresh held-out confirmation deals (0 = screening estimate prone to Winner's Curse).
    pub confirmed_fresh_deals: usize,
}

/// Current 120-card role deck audit and 2-human PPI++ calibration inputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleDeckConvergenceInput {
    pub total_cards: usize,
    pub mean_composite100: f64,
    pub weak_card_count: usize,
    pub weakest_card_score100: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub human_model_pairwise_concordance_pct: Option<f64>,
    pub human_ratings_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub human_mean_rating_1_to_5: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub human_ppi_se: Option<f64>,
    /// Optional external-backtest `deckObjective100` when scored by the calibrated deck objective.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deck_objective_100: Option<f64>,
    /// Baseline `mean_composite100` already priced into CQR v3's `c:Humor` / warmth baseline.
    pub baseline_composite100: f64,
}

/// Physical pre-press verification milestones (tracked as release risk, never fake BGG bonuses).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhysicalReleaseGates {
    pub print_proof_verified: bool,
    pub rulebook_verified: bool,
    pub box_art_verified: bool,
}

impl PhysicalReleaseGates {
    #[must_use]
    pub const fn all_verified(self) -> bool {
        self.print_proof_verified && self.rulebook_verified && self.box_art_verified
    }
}

/// Current visual, icon, typography, CVD, and physical print-readiness audit inputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualCraftConvergenceInput {
    pub geometry_locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry_composite100: Option<f64>,
    pub icon_count: usize,
    pub min_wcag_contrast: f64,
    pub max_pairwise_rotational_iou: f64,
    pub pairs_above_iou_060: usize,
    pub max_cvd_pair_rotational_iou: f64,
    pub roles_with_4plus_lines: usize,
    pub lines_exceeding_safe_chord: usize,
    pub power_blurb_below_snellen_20_20: bool,
    pub deuteranopia_indistinguishable_pairs: usize,
    pub protanopia_indistinguishable_pairs: usize,
    pub normal_indistinguishable_pairs: usize,
    pub table_rg_cvd_incidence_pct: f64,
    #[serde(default)]
    pub release_gates: PhysicalReleaseGates,
    pub human_playtest_games_completed: usize,
}

/// Transparent calibration constants controlling release convergence computation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseConvergenceConfig {
    /// From `bgg-external-published-decks-backtest.json` (`+0.1895` BGG pts per SD of `deckObjective100`).
    pub external_deck_beta_per_sd: f64,
    /// Empirical SD (`25.13`) of `deckObjective100` across the 20 published BGG decks.
    pub external_deck_sd: f64,
    /// Conservative cap on linear role-deck BGG delta relative to baseline deck.
    pub max_role_delta_bgg: f64,
    /// Maximum modeled BGG drag from unresolved visual/icon/legibility audit defects.
    pub craft_max_penalty_bgg: f64,
    /// Box-level release target BGG used for pillar gaps and executive readout.
    pub release_target_bgg: f64,
    /// Target natural human playtest games before locking rules & box print.
    pub human_playtest_target_games: usize,
    /// Baseline `pair_rules_overhead_bgg` default matching `solo_portfolio`.
    pub default_pair_rules_overhead_bgg: f64,
    /// Human-model pairwise concordance (%) below which role delta shrinks toward zero trust floor.
    pub concordance_full_trust_pct: f64,
}

impl Default for ReleaseConvergenceConfig {
    fn default() -> Self {
        Self {
            external_deck_beta_per_sd: 0.1895,
            external_deck_sd: 25.13,
            max_role_delta_bgg: 0.25,
            craft_max_penalty_bgg: 0.18,
            release_target_bgg: 7.75,
            human_playtest_target_games: 20,
            default_pair_rules_overhead_bgg: DEFAULT_PAIR_RULES_OVERHEAD_BGG,
            concordance_full_trust_pct: 70.0,
        }
    }
}

/// Complete studio snapshot fed into release convergence evaluation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseConvergenceInput {
    pub multi: MultiRulesConvergenceInput,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solo: Option<SoloConvergenceInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roles: Option<RoleDeckConvergenceInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub craft: Option<VisualCraftConvergenceInput>,
}

/// Per-pillar convergence readout linking current state, realistic target, and `LLLab` route.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PillarScorecard {
    pub pillar: ReleasePillarId,
    pub title: String,
    pub available: bool,
    pub current_value: Option<f64>,
    pub target_value: f64,
    pub delta_to_target: Option<f64>,
    pub unit_label: String,
    pub bgg_contribution: f64,
    pub evidence_tier: EvidenceTier,
    pub route: String,
    pub confidence_note: String,
}

/// Concrete quantified leak ordered from largest estimated BGG impact to smallest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GapAttributionItem {
    pub id: String,
    pub pillar: ReleasePillarId,
    pub title: String,
    pub severity_bgg: f64,
    pub metric_evidence: String,
    pub evidence_tier: EvidenceTier,
    pub route: String,
}

/// Ranked actionable improvement lever ordered by estimated release impact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpportunityLever {
    pub id: String,
    pub pillar: ReleasePillarId,
    pub title: String,
    pub estimated_upside_bgg: f64,
    pub upside_metric_label: String,
    pub effort: EffortLevel,
    pub evidence_tier: EvidenceTier,
    pub rationale: String,
    pub route: String,
}

/// Executive Box Release Convergence report returned to `LLLab` Overview (`/`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseConvergenceReport {
    pub expected_box_bgg: f64,
    pub uncertainty_ci80: [f64; 2],
    pub uncertainty_ci90: [f64; 2],
    pub mp_plus_solo_bgg: f64,
    pub release_target_bgg: f64,
    pub gap_to_target_bgg: f64,
    pub empirical_contribution_count: usize,
    pub modeled_contribution_count: usize,
    pub contributions: Vec<ConvergenceContribution>,
    pub pillars: Vec<PillarScorecard>,
    pub gaps: Vec<GapAttributionItem>,
    pub opportunities: Vec<OpportunityLever>,
    pub assumptions_summary: Vec<String>,
}

fn validate_opt_finite(name: &str, v: Option<f64>) -> AudienceResult<()> {
    if let Some(x) = v {
        require_finite(name, x)?;
    }
    Ok(())
}

fn validate_interval(name: &str, pair: Option<[f64; 2]>) -> AudienceResult<()> {
    if let Some([lo, hi]) = pair {
        require_finite(name, lo)?;
        require_finite(name, hi)?;
        if lo > hi {
            return Err(AudienceError::InvalidInput(format!(
                "{name} lower bound {lo} exceeds upper bound {hi}"
            )));
        }
    }
    Ok(())
}

pub(super) fn validate_inputs(
    input: &ReleaseConvergenceInput,
    cfg: &ReleaseConvergenceConfig,
) -> AudienceResult<()> {
    for (n, v) in [
        ("externalDeckBetaPerSd", cfg.external_deck_beta_per_sd),
        ("externalDeckSd", cfg.external_deck_sd),
        ("maxRoleDeltaBgg", cfg.max_role_delta_bgg),
        ("craftMaxPenaltyBgg", cfg.craft_max_penalty_bgg),
        ("releaseTargetBgg", cfg.release_target_bgg),
        (
            "defaultPairRulesOverheadBgg",
            cfg.default_pair_rules_overhead_bgg,
        ),
        ("concordanceFullTrustPct", cfg.concordance_full_trust_pct),
    ] {
        require_finite(n, v)?;
    }
    if cfg.external_deck_sd <= 0.0
        || cfg.max_role_delta_bgg < 0.0
        || cfg.craft_max_penalty_bgg < 0.0
        || cfg.concordance_full_trust_pct <= 40.0
    {
        return Err(AudienceError::InvalidInput(
            "invalid ReleaseConvergenceConfig bounds".to_owned(),
        ));
    }

    require_finite("multi.cqrBgg", input.multi.cqr_bgg)?;
    require_finite("multi.cvRmseBgg", input.multi.cv_rmse_bgg)?;
    require_finite("multi.topTailBiasBgg", input.multi.top_tail_bias_bgg)?;
    if input.multi.cv_rmse_bgg < 0.0 {
        return Err(AudienceError::InvalidInput(
            "multi.cvRmseBgg must be non-negative".to_owned(),
        ));
    }
    validate_interval("multi.cqr80", input.multi.cqr80)?;
    validate_interval("multi.cqr90", input.multi.cqr90)?;
    for (&p, &v) in &input.multi.player_count_bgg {
        if !(2..=6).contains(&p) {
            return Err(AudienceError::InvalidInput(format!(
                "invalid player count {p} in multi.playerCountBgg"
            )));
        }
        require_finite("multi.playerCountBgg", v)?;
    }
    for v in input.multi.buyer_segment_bgg.values() {
        require_finite("multi.buyerSegmentBgg", *v)?;
    }
    if let Some(solo) = &input.solo {
        require_finite("solo.soloBgg", solo.solo_bgg)?;
        require_finite("solo.soloNotRecPct", solo.solo_not_rec_pct)?;
        require_finite("solo.soloVoterShare", solo.solo_voter_share)?;
        validate_opt_finite("solo.pairEffectiveBgg", solo.pair_effective_bgg)?;
        require_finite("solo.pairRulesOverheadBgg", solo.pair_rules_overhead_bgg)?;
        validate_opt_finite("solo.rivalBeatTargetShare", solo.rival_beat_target_share)?;
        if !(0.0..=1.0).contains(&solo.solo_voter_share) {
            return Err(AudienceError::InvalidInput(format!(
                "solo.soloVoterShare must be in [0, 1], got {}",
                solo.solo_voter_share
            )));
        }
        if let Some(r) = solo.rival_beat_target_share
            && !(0.0..=1.0).contains(&r)
        {
            return Err(AudienceError::InvalidInput(format!(
                "solo.rivalBeatTargetShare must be in [0, 1], got {r}"
            )));
        }
    }
    if let Some(roles) = &input.roles {
        require_finite("roles.meanComposite100", roles.mean_composite100)?;
        require_finite("roles.weakestCardScore100", roles.weakest_card_score100)?;
        require_finite("roles.baselineComposite100", roles.baseline_composite100)?;
        validate_opt_finite(
            "roles.humanModelPairwiseConcordancePct",
            roles.human_model_pairwise_concordance_pct,
        )?;
        validate_opt_finite("roles.humanMeanRating1To5", roles.human_mean_rating_1_to_5)?;
        validate_opt_finite("roles.humanPpiSe", roles.human_ppi_se)?;
        validate_opt_finite("roles.deckObjective100", roles.deck_objective_100)?;
    }
    if let Some(craft) = &input.craft {
        validate_opt_finite("craft.geometryComposite100", craft.geometry_composite100)?;
        require_finite("craft.minWcagContrast", craft.min_wcag_contrast)?;
        require_finite(
            "craft.maxPairwiseRotationalIou",
            craft.max_pairwise_rotational_iou,
        )?;
        require_finite(
            "craft.maxCvdPairRotationalIou",
            craft.max_cvd_pair_rotational_iou,
        )?;
        require_finite(
            "craft.tableRgCvdIncidencePct",
            craft.table_rg_cvd_incidence_pct,
        )?;
    }
    Ok(())
}
