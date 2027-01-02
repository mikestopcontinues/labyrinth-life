//! Game-agnostic cognitive, teachability, upkeep, and tabletop overhead model.
//!
//! Calibrated directly in the runtime BGG review-incidence units of
//! `data/audience/bgg-confidence-calibration-study.json`:
//! - Total demeaned ratings: `1,080,452`; substantive comments: `177,485`.
//! - `rule_clutter` mentions: `1,803`, giving raw comment mention fraction
//!   [`RAW_EMPIRICAL_CLUTTER_RATE`] `= 0.0102` (`1_803 / 177_485`).
//! - Runtime `withinGameReviewModel.baselineClutterRate` is
//!   [`RUNTIME_BASELINE_CLUTTER_RATE`] `= 0.0459` — exactly `4.5x` the raw comment fraction
//!   (the same ~`3.5x..=5.0x` game-level scaling shared across `ap_downtime` `0.063/0.014`,
//!   `chaos_random` `0.0806/0.0179`, `flat_toothless` `0.0277/0.0079`, and `take_that_mean`
//!   `0.1215/0.0243`).
//! - Estimated within-game effect: [`RULE_CLUTTER_BETA`] `= -0.3834`
//!   ([`RULE_CLUTTER_BETA_SE`] `= 0.0575`, `t = -6.67`). The upper edge of the 95% confidence
//!   interval is `|-0.3834 - 1.959964 * 0.0575| / |-0.3834| = 1.294x` (~`1.3x`), exposed strictly
//!   as a named sensitivity diagnostic ([`OverheadElasticity::Sensitivity13x`]).
//!
//! Component weights are scaled directly onto the `4.5x` runtime `rule_clutter_incidence` axis so
//! a clean baseline game sits slightly below `0.0459` (`~0.030`, raw `~0.67%` comment rate) and
//! the heaviest plausible stacked ruleset lands near `~0.38..=0.40` runtime (`~8.4%..=8.9%` raw
//! comment rate — an observed high-clutter BGG game percentile, yielding `-0.14..-0.16` BGG at
//! empirical `1.0x`, consistent with the independent 1P upkeep-bloat anchor `-0.1516` BGG).
//!
//! Contains zero Labyrinth Life-specific types and serves directly as part of the reusable
//! platform core for Tabletoss and future games.

use serde::{Deserialize, Serialize};

/// Raw fraction of substantive BGG comments mentioning `rule_clutter` (`1_803 / 177_485`).
pub const RAW_EMPIRICAL_CLUTTER_RATE: f64 = 0.0102;

/// Runtime `withinGameReviewModel.baselineClutterRate` (`4.5x` [`RAW_EMPIRICAL_CLUTTER_RATE`]).
pub const RUNTIME_BASELINE_CLUTTER_RATE: f64 = 0.0459;

/// Ratio converting raw comment mention rate into the runtime review-model scale (`4.50`).
pub const RUNTIME_TO_RAW_CLUTTER_SCALE: f64 =
    RUNTIME_BASELINE_CLUTTER_RATE / RAW_EMPIRICAL_CLUTTER_RATE;

/// Baseline runtime clutter incidence for a clean core game before optional rule additions
/// (`0.030` runtime ≈ `0.67%` raw comments — modestly cleaner than `0.0459` corpus mean).
pub const CLEAN_BASE_CLUTTER_RATE: f64 = 0.030;

/// Empirical within-game `rule_clutter` regression slope (`BGG pts` per runtime incidence unit).
pub const RULE_CLUTTER_BETA: f64 = -0.3834;

/// Standard error of [`RULE_CLUTTER_BETA`] (`t = -6.67`, 95% CI upper magnitude `~1.294x`).
pub const RULE_CLUTTER_BETA_SE: f64 = 0.0575;

/// Runtime-scale weight per incremental teachable rule-clause minute (`~0.0089` raw rate/min).
pub const CLUTTER_WEIGHT_TEACH_MIN: f64 = 0.040;

/// Runtime-scale weight per unit of ongoing per-turn upkeep / trigger load (`~0.0267` raw rate).
pub const CLUTTER_WEIGHT_UPKEEP: f64 = 0.120;

/// Runtime-scale weight per unit of unassisted working-memory / arithmetic load (`~0.0333` raw).
pub const CLUTTER_WEIGHT_MEMORY: f64 = 0.150;

/// Runtime-scale weight per unit of conceptual/clause exception overlap (`~0.0356` raw rate).
pub const CLUTTER_WEIGHT_OVERLAP: f64 = 0.160;

/// Runtime-scale weight per unit of physical setup / extra-component burden (`~0.0178` raw rate).
pub const CLUTTER_WEIGHT_COMPONENT: f64 = 0.080;

/// Named clutter-elasticity scale: production empirical `1.0x` vs. 95% CI upper diagnostic `1.3x`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OverheadElasticity {
    /// Production default: empirical `ruleClutterBeta` (`-0.3834`, `1.0x`).
    #[default]
    Empirical1x,
    /// Diagnostic sensitivity bound: upper 95% CI edge (`~1.294x`, rounded to `1.3x`).
    Sensitivity13x,
}

impl OverheadElasticity {
    /// Returns the dimensionless multiplier applied to incremental overhead above baseline.
    #[must_use]
    pub const fn multiplier(self) -> f64 {
        match self {
            Self::Empirical1x => 1.0,
            Self::Sensitivity13x => 1.3,
        }
    }
}

/// Game-agnostic decomposition of rules teachability, upkeep, working memory, clause overlap,
/// and physical component burden for a single rules configuration.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CognitiveOverhead {
    /// Incremental first-night teach time from distinct rule clauses and printed-card overrides.
    pub teach_clauses_min: f64,
    /// Ongoing per-turn trigger checks, state toggles, or ritual upkeep (`[0, 1]` scale).
    pub per_turn_upkeep: f64,
    /// Working-memory retention or dynamic arithmetic lacking dedicated physical trackers (`[0, 1]`).
    pub memory_and_arithmetic: f64,
    /// Structural collision/dilution when multiple rules govern the same concept differently (`[0, 1]`).
    pub exception_overlap: f64,
    /// Extra physical setup or component footprint beyond the core deck + pawns + hex tracker (`[0, 1]`).
    pub setup_and_component_burden: f64,
    /// Net seconds-per-turn delta at the reference multiplayer table (may be negative when removing steps).
    pub extra_sec_per_turn_4p: f64,
}

impl CognitiveOverhead {
    /// Unscaled incremental clutter load in runtime `rule_clutter_incidence` units (`4.5x` raw).
    #[must_use]
    pub fn raw_clutter_delta(&self) -> f64 {
        let raw = CLUTTER_WEIGHT_TEACH_MIN * self.teach_clauses_min.max(0.0)
            + CLUTTER_WEIGHT_UPKEEP * self.per_turn_upkeep.max(0.0)
            + CLUTTER_WEIGHT_MEMORY * self.memory_and_arithmetic.max(0.0)
            + CLUTTER_WEIGHT_OVERLAP * self.exception_overlap.max(0.0)
            + CLUTTER_WEIGHT_COMPONENT * self.setup_and_component_burden.max(0.0);
        if raw.is_finite() { raw } else { 0.0 }
    }

    /// Runtime `rule_clutter_incidence` (`[0, 1]`) fed into BOTH CQR `withinGameReviewModel` and
    /// Coalition cohort scoring so both pipelines share a single source of truth.
    #[must_use]
    pub fn rule_clutter_incidence(&self, elasticity: OverheadElasticity) -> f64 {
        (CLEAN_BASE_CLUTTER_RATE + elasticity.multiplier() * self.raw_clutter_delta())
            .clamp(0.0, 1.0)
    }

    /// Equivalent raw BGG comment mention rate (`empiricalRate` denominator, `1_803 / 177_485`).
    #[must_use]
    pub fn raw_comment_clutter_rate(&self, elasticity: OverheadElasticity) -> f64 {
        self.rule_clutter_incidence(elasticity) / RUNTIME_TO_RAW_CLUTTER_SCALE
    }

    /// Centered runtime clutter delta relative to `baseline_rate` (default `0.0459`).
    #[must_use]
    pub fn clutter_delta_from_baseline(
        &self,
        elasticity: OverheadElasticity,
        baseline_rate: f64,
    ) -> f64 {
        self.rule_clutter_incidence(elasticity) - baseline_rate.clamp(0.02, 0.25)
    }

    /// Direct empirical BGG rating shift from clutter relative to `baseline_rate` using `beta`
    /// (typically [`RULE_CLUTTER_BETA`] `= -0.3834`).
    #[must_use]
    pub fn cohort_clutter_bgg_delta(
        &self,
        elasticity: OverheadElasticity,
        baseline_rate: f64,
        beta: f64,
    ) -> f64 {
        beta * self.clutter_delta_from_baseline(elasticity, baseline_rate)
    }
}
