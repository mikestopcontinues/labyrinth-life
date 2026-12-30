//! Strictly typed input, config, and output schemas for
//! [`super::release_convergence::try_compute_release_convergence`].

use super::error::{AudienceError, AudienceResult};
use super::solo::require_finite;
use super::solo_portfolio::DEFAULT_PAIR_RULES_OVERHEAD_BGG;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Maximum solo voter share accepted by `evaluate_shared_box_uplift` (`solo.rs`).
pub const MAX_SOLO_VOTER_SHARE: f64 = 0.45;
/// Mean `deckObjective100` across the 20 published BGG decks (`bgg-external-published-decks-backtest.json`).
pub const EXTERNAL_DECK_OBJECTIVE_MEAN: f64 = 13.91;

/// Explicit provenance tag separating empirically estimated model outputs from modeled assumptions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceTier {
    EmpiricalModel,
    ModeledAssumption,
}

/// Separates direct additive box-BGG drags/levers from dispersion, confidence, and release-gate signals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttributionKind {
    /// Exact counterfactual delta computed directly by the convergence model (`bgg_impact` is `Some`).
    DirectBoxBgg,
    /// Epistemic / calibration / Winner's Curse / pathology risk (`bgg_impact` is `None`).
    ConfidenceRisk,
    /// Player-count or buyer-cohort spread below the box mean (`bgg_impact` is `None`).
    CohortDispersion,
    /// Physical pre-press or playtest milestone gate (`bgg_impact` is `None`).
    ReleaseGate,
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
    /// Clamped/validated to `[0.0, MAX_SOLO_VOTER_SHARE]` to match `solo.rs` shared-box math.
    pub solo_voter_share: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_second_mode_id: Option<String>,
    /// Raw persona-envelope Solo BGG BEFORE subtracting `pair_rules_overhead_bgg`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_raw_envelope_bgg: Option<f64>,
    /// Explicit rules-overhead BGG subtracted from `pair_raw_envelope_bgg`.
    pub pair_rules_overhead_bgg: f64,
    /// Fraction of Expert defeats caused by `RivalBeatTarget` (e.g. `0.055` on Auditor's Spotlight).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rival_beat_target_share: Option<f64>,
    /// Number of fresh held-out confirmation deals (0 = screening estimate prone to Winner's Curse).
    pub confirmed_fresh_deals: usize,
}

/// Current 120-card role deck audit and 2-human PPI++ calibration inputs.
///
/// `mean_composite100` (Set-Fit `/100`) is shown strictly on the scorecard and weak-card
/// diagnostics. Only `deck_objective_100` (on the exact scale of the external 20-deck BGG
/// backtest) is ever multiplied by `external_deck_beta_per_sd / external_deck_sd`.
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
    /// External-backtest `deckObjective100` score when computed; if `None`, role BGG delta is `0.0`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deck_objective_100: Option<f64>,
    /// Reference `deckObjective100` priced into the CQR v3 baseline (defaults to `13.91` when omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_deck_objective_100: Option<f64>,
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

    #[must_use]
    pub const fn open_count(self) -> usize {
        (!self.print_proof_verified as usize)
            + (!self.rulebook_verified as usize)
            + (!self.box_art_verified as usize)
    }
}

/// Current visual, icon, typography, buyer-cohort vision, and physical print-readiness inputs.
///
/// Binary 32x32 pixel-IoU fields are strictly informational and never contribute BGG drag or
/// readiness cliffs. Subtitle legibility is evaluated from `power_blurb_x_height_mm` at in-hand
/// distance (`400 mm / 0°`), never across-table (`900 mm / 45°`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualCraftConvergenceInput {
    pub geometry_locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry_composite100: Option<f64>,
    pub icon_count: usize,
    pub min_wcag_contrast: f64,
    /// Informational only — never penalized in BGG drag or readiness.
    #[serde(default)]
    pub max_pairwise_rotational_iou: f64,
    /// Informational only — never penalized in BGG drag or readiness.
    #[serde(default)]
    pub pairs_above_iou_060: usize,
    /// Informational only — never penalized in BGG drag or readiness.
    #[serde(default)]
    pub max_cvd_pair_rotational_iou: f64,
    /// Informational count of roles wrapping to 4+ lines (safe margin != hard clipping).
    #[serde(default)]
    pub roles_with_4plus_lines: usize,
    /// Count of roles with analytical print border clearance `< 0.0 mm` (genuine hard clipping).
    /// `None` indicates no clip census ran (readiness abstains from the `+10%` zero-clip credit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hard_clipped_roles: Option<usize>,
    /// Total roles checked for hard clipping (must be `> 0` when `hard_clipped_roles` is `Some`).
    #[serde(default)]
    pub total_roles_audited: usize,
    /// Across-table (`900 mm / 45°`) angular height of the power title in arcminutes (`>= 5.0'`).
    pub power_title_table_arcminutes: f64,
    /// Across-table (`900 mm / 45°`) angular height of the role title in arcminutes (`>= 5.0'`).
    pub role_table_arcminutes: f64,
    /// Physical x-height of the power subtitle blurb in mm, evaluated in hand at `400 mm / 0°`.
    pub power_blurb_x_height_mm: f64,
    /// Color pairs under ΔE2000 < 6 for normal trichromatic vision.
    pub normal_indistinguishable_pairs: usize,
    /// Color pairs under ΔE2000 < 6 for mild anomalous trichromacy (severity ~0.5).
    #[serde(default)]
    pub mild_rg_cvd_indistinguishable_pairs: usize,
    /// Worst-case full R–G dichromacy collisions (`deuteranopia.max(protanopia)`).
    pub severe_rg_cvd_indistinguishable_pairs: usize,
    /// Color pairs under ΔE2000 < 6 for tritanopia.
    #[serde(default)]
    pub tritanopia_indistinguishable_pairs: usize,
    #[serde(default)]
    pub release_gates: PhysicalReleaseGates,
    pub human_playtest_games_completed: usize,
}

/// Per-rater buyer-cohort vision and ergonomics prevalence aligned with a ~75% M / 25% F hobby
/// tabletop BGG audience.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisionCohortWeights {
    /// Share of buyers with normal trichromatic vision (`0.935`).
    pub normal_vision_share: f64,
    /// Share of buyers with mild/moderate R–G anomalous trichromacy (`0.045`, severity `~0.5`).
    pub mild_rg_cvd_share: f64,
    /// Share of buyers with full R–G dichromacy (`0.018`, severity `1.0`).
    pub severe_rg_cvd_share: f64,
    /// Share of buyers with tritanopia (`0.0001`).
    pub tritanopia_share: f64,
    /// Share of buyers benefiting from extra in-hand reading-acuity comfort (`0.18`).
    pub presbyopia_hand_share: f64,
    /// Residual-friction relief fraction when cards are triple-coded
    /// (color + `icon_count >= 16` + `min_wcag_contrast >= 7.0` + printed power name).
    pub triple_coding_relief_factor: f64,
}

impl Default for VisionCohortWeights {
    fn default() -> Self {
        Self {
            normal_vision_share: 0.935,
            mild_rg_cvd_share: 0.045,
            severe_rg_cvd_share: 0.018,
            tritanopia_share: 0.0001,
            presbyopia_hand_share: 0.18,
            triple_coding_relief_factor: 0.85,
        }
    }
}

/// Transparent calibration constants controlling release convergence computation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseConvergenceConfig {
    /// From `bgg-external-published-decks-backtest.json` (`+0.1895` BGG pts per SD of `deckObjective100`).
    pub external_deck_beta_per_sd: f64,
    /// Empirical SD (`25.13`) of `deckObjective100` across the 20 published BGG decks.
    pub external_deck_sd: f64,
    /// Mean `deckObjective100` (`13.91`) across the 20 published BGG decks.
    pub external_deck_baseline_mean: f64,
    /// Conservative cap on linear role-deck BGG delta relative to baseline deck.
    pub max_role_delta_bgg: f64,
    /// Maximum modeled BGG drag from unresolved visual/ergonomic/clipping defects.
    pub craft_max_penalty_bgg: f64,
    /// Buyer-cohort prevalence weights for population-weighted vision and ergonomics modeling.
    #[serde(default)]
    pub vision_cohort: VisionCohortWeights,
    /// Box-level release target BGG used for pillar gaps and executive readout.
    pub release_target_bgg: f64,
    /// Target natural human playtest games before locking rules & box print.
    pub human_playtest_target_games: usize,
    /// Baseline `pair_rules_overhead_bgg` default matching `solo_portfolio`.
    pub default_pair_rules_overhead_bgg: f64,
    /// Pairwise concordance (%) where trust reaches `1.0` (`50.0%` random chance maps to `0.0`).
    pub concordance_full_trust_pct: f64,
}

impl Default for ReleaseConvergenceConfig {
    fn default() -> Self {
        Self {
            external_deck_beta_per_sd: 0.1895,
            external_deck_sd: 25.13,
            external_deck_baseline_mean: EXTERNAL_DECK_OBJECTIVE_MEAN,
            max_role_delta_bgg: 0.25,
            craft_max_penalty_bgg: 0.18,
            vision_cohort: VisionCohortWeights::default(),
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

/// Per-pillar convergence readout separating underlying audit provenance from BGG conversion provenance.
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
    /// Provenance of the underlying raw metric (`current_value`).
    pub audit_evidence_tier: EvidenceTier,
    /// Provenance of the headline `bgg_contribution` conversion.
    pub bgg_evidence_tier: EvidenceTier,
    pub route: String,
    pub confidence_note: String,
}

/// Concrete quantified gap separating direct additive BGG drags from dispersion/risk/gate signals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GapAttributionItem {
    pub id: String,
    pub kind: AttributionKind,
    pub pillar: ReleasePillarId,
    pub title: String,
    /// Populated strictly for [`AttributionKind::DirectBoxBgg`] using exact counterfactual deltas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bgg_impact: Option<f64>,
    pub metric_evidence: String,
    pub evidence_tier: EvidenceTier,
    pub route: String,
}

/// Ranked actionable improvement lever separating direct counterfactual BGG upside from risk reduction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpportunityLever {
    pub id: String,
    pub kind: AttributionKind,
    pub pillar: ReleasePillarId,
    pub title: String,
    /// Populated strictly for [`AttributionKind::DirectBoxBgg`] using exact counterfactual deltas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bgg_upside: Option<f64>,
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

fn require_range(name: &str, val: f64, lo: f64, hi: f64) -> AudienceResult<()> {
    require_finite(name, val)?;
    if !(lo..=hi).contains(&val) {
        return Err(AudienceError::InvalidInput(format!(
            "{name} must be in [{lo}, {hi}], got {val}"
        )));
    }
    Ok(())
}

fn validate_opt_range(name: &str, v: Option<f64>, lo: f64, hi: f64) -> AudienceResult<()> {
    if let Some(x) = v {
        require_range(name, x, lo, hi)?;
    }
    Ok(())
}

fn validate_opt_finite(name: &str, v: Option<f64>) -> AudienceResult<()> {
    if let Some(x) = v {
        require_finite(name, x)?;
    }
    Ok(())
}

fn validate_interval_contains(
    name: &str,
    pair: Option<[f64; 2]>,
    center: f64,
) -> AudienceResult<()> {
    if let Some([lo, hi]) = pair {
        require_finite(name, lo)?;
        require_finite(name, hi)?;
        if lo > hi {
            return Err(AudienceError::InvalidInput(format!(
                "{name} lower bound {lo} exceeds upper bound {hi}"
            )));
        }
        if lo > center || hi < center {
            return Err(AudienceError::InvalidInput(format!(
                "{name} [{lo}, {hi}] must contain multi.cqrBgg {center}"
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
        ("externalDeckBaselineMean", cfg.external_deck_baseline_mean),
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
        || cfg.default_pair_rules_overhead_bgg < 0.0
        || !(50.0 < cfg.concordance_full_trust_pct && cfg.concordance_full_trust_pct <= 100.0)
    {
        return Err(AudienceError::InvalidInput(
            "invalid ReleaseConvergenceConfig bounds".to_owned(),
        ));
    }
    let vc = &cfg.vision_cohort;
    for (n, v) in [
        ("visionCohort.normalVisionShare", vc.normal_vision_share),
        ("visionCohort.mildRgCvdShare", vc.mild_rg_cvd_share),
        ("visionCohort.severeRgCvdShare", vc.severe_rg_cvd_share),
        ("visionCohort.tritanopiaShare", vc.tritanopia_share),
        ("visionCohort.presbyopiaHandShare", vc.presbyopia_hand_share),
        (
            "visionCohort.tripleCodingReliefFactor",
            vc.triple_coding_relief_factor,
        ),
    ] {
        require_range(n, v, 0.0, 1.0)?;
    }
    let cv_sum = vc.normal_vision_share
        + vc.mild_rg_cvd_share
        + vc.severe_rg_cvd_share
        + vc.tritanopia_share;
    if cv_sum > 1.0 + 1e-6 {
        return Err(AudienceError::InvalidInput(format!(
            "visionCohort color-vision shares sum to {cv_sum:.4}, exceeding 1.0"
        )));
    }

    let mp = input.multi.cqr_bgg;
    require_finite("multi.cqrBgg", mp)?;
    require_finite("multi.cvRmseBgg", input.multi.cv_rmse_bgg)?;
    require_finite("multi.topTailBiasBgg", input.multi.top_tail_bias_bgg)?;
    if input.multi.cv_rmse_bgg < 0.0 {
        return Err(AudienceError::InvalidInput(
            "multi.cvRmseBgg must be non-negative".to_owned(),
        ));
    }
    validate_interval_contains("multi.cqr80", input.multi.cqr80, mp)?;
    validate_interval_contains("multi.cqr90", input.multi.cqr90, mp)?;
    if let (Some(c80), Some(c90)) = (input.multi.cqr80, input.multi.cqr90)
        && (c90[0] > c80[0] || c90[1] < c80[1])
    {
        return Err(AudienceError::InvalidInput(format!(
            "multi.cqr90 [{}, {}] must enclose multi.cqr80 [{}, {}]",
            c90[0], c90[1], c80[0], c80[1]
        )));
    }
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
        require_range("solo.soloNotRecPct", solo.solo_not_rec_pct, 0.0, 100.0)?;
        require_range(
            "solo.soloVoterShare",
            solo.solo_voter_share,
            0.0,
            MAX_SOLO_VOTER_SHARE,
        )?;
        validate_opt_finite("solo.pairRawEnvelopeBgg", solo.pair_raw_envelope_bgg)?;
        require_finite("solo.pairRulesOverheadBgg", solo.pair_rules_overhead_bgg)?;
        if solo.pair_rules_overhead_bgg < 0.0 {
            return Err(AudienceError::InvalidInput(
                "solo.pairRulesOverheadBgg must be non-negative".to_owned(),
            ));
        }
        validate_opt_range(
            "solo.rivalBeatTargetShare",
            solo.rival_beat_target_share,
            0.0,
            1.0,
        )?;
    }
    if let Some(roles) = &input.roles {
        require_finite("roles.meanComposite100", roles.mean_composite100)?;
        require_finite("roles.weakestCardScore100", roles.weakest_card_score100)?;
        validate_opt_range(
            "roles.humanModelPairwiseConcordancePct",
            roles.human_model_pairwise_concordance_pct,
            0.0,
            100.0,
        )?;
        validate_opt_finite("roles.humanMeanRating1To5", roles.human_mean_rating_1_to_5)?;
        validate_opt_finite("roles.humanPpiSe", roles.human_ppi_se)?;
        validate_opt_finite("roles.deckObjective100", roles.deck_objective_100)?;
        validate_opt_finite(
            "roles.baselineDeckObjective100",
            roles.baseline_deck_objective_100,
        )?;
    }
    if let Some(craft) = &input.craft {
        validate_opt_finite("craft.geometryComposite100", craft.geometry_composite100)?;
        require_finite("craft.minWcagContrast", craft.min_wcag_contrast)?;
        if craft.min_wcag_contrast < 0.0 {
            return Err(AudienceError::InvalidInput(
                "craft.minWcagContrast must be non-negative".to_owned(),
            ));
        }
        require_range(
            "craft.maxPairwiseRotationalIou",
            craft.max_pairwise_rotational_iou,
            0.0,
            1.0,
        )?;
        require_range(
            "craft.maxCvdPairRotationalIou",
            craft.max_cvd_pair_rotational_iou,
            0.0,
            1.0,
        )?;
        for (n, v) in [
            (
                "craft.powerTitleTableArcminutes",
                craft.power_title_table_arcminutes,
            ),
            ("craft.roleTableArcminutes", craft.role_table_arcminutes),
            ("craft.powerBlurbXHeightMm", craft.power_blurb_x_height_mm),
        ] {
            require_finite(n, v)?;
            if v < 0.0 {
                return Err(AudienceError::InvalidInput(format!(
                    "{n} must be non-negative, got {v}"
                )));
            }
        }
        match craft.hard_clipped_roles {
            Some(clipped) => {
                if craft.total_roles_audited == 0 {
                    return Err(AudienceError::InvalidInput(
                        "craft.totalRolesAudited must be > 0 when hardClippedRoles is present"
                            .to_owned(),
                    ));
                }
                if clipped > craft.total_roles_audited {
                    return Err(AudienceError::InvalidInput(format!(
                        "craft.hardClippedRoles ({clipped}) exceeds totalRolesAudited ({})",
                        craft.total_roles_audited
                    )));
                }
            }
            None if craft.total_roles_audited > 0 => {
                return Err(AudienceError::InvalidInput(
                    "craft.totalRolesAudited must be 0 when hardClippedRoles is absent".to_owned(),
                ));
            }
            None => {}
        }
    }
    Ok(())
}
