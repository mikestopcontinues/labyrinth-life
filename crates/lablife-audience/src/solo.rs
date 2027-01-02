//! Game-agnostic Solo 1P BGG audience evaluation, shared-box uplift estimation, and
//! Prediction-Powered Inference (PPI++) variance-reduced human-anchor calibration.
//!
//! This module contains zero Labyrinth Life-specific types and serves directly as part of the
//! reusable platform core for Tabletoss and future games.

use crate::cqr::round4;
use crate::error::{AudienceError, AudienceResult};
use serde::{Deserialize, Serialize};

pub use crate::solo_portfolio::{
    DEFAULT_PAIR_RULES_OVERHEAD_BGG, SharedBoxPairUplift, SharedBoxPortfolioSummary,
    SoloPortfolioEntry, try_evaluate_shared_box_portfolio,
};

#[inline]
fn finite_or(val: f64, fallback: f64) -> f64 {
    if val.is_finite() { val } else { fallback }
}

pub(crate) fn require_finite(name: &str, val: f64) -> AudienceResult<()> {
    if !val.is_finite() {
        return Err(AudienceError::InvalidInput(format!(
            "{name} must be finite, got {val}"
        )));
    }
    Ok(())
}

/// Structured evaluation telemetry input matching the canonical `lablife-labd` solo audience
/// profile mapping so trainers, evaluators, and dashboards stay free of train/serve skew.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloEvalProfileInput {
    pub archetype: String,
    pub label: String,
    pub sk: f64,
    pub dr: f64,
    pub tn: f64,
    pub ae: f64,
    pub sf: f64,
    pub mn: f64,
    pub win_rate: f64,
    pub avg_turns: f64,
    pub pure_rotary_rate: f64,
    pub stall_rotary_rate: f64,
    pub extra_rules_count: usize,
}

/// Combined calibrated solo audience result and shared-box uplift for a [`SoloEvalProfileInput`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloEvalAudienceBundle {
    pub profile: SoloModeProfile,
    pub audience: SoloAudienceResult,
    pub uplift: SharedBoxUplift,
}

fn archetype_narrative_hook(archetype: &str) -> f64 {
    match archetype {
        "shadow-hunt"
        | "usurpers-wake"
        | "the-other-you"
        | "patron-tour"
        | "the-ferryman"
        | "no-honor-among-thieves"
        | "devils-arithmetic" => 0.76,
        _ => 0.65,
    }
}

fn archetype_weight(archetype: &str) -> f64 {
    match archetype {
        "patron-tour" => 1.85,
        "shadow-hunt" => 2.05,
        "the-other-you" => 2.10,
        "usurpers-wake" => 2.15,
        "no-honor-among-thieves" => 2.20,
        _ => 2.00,
    }
}

/// Maps structured solo evaluation telemetry into a canonical [`SoloModeProfile`],
/// matching `lablife-labd/src/solo/audience.rs` bit-for-bit.
#[must_use]
pub fn build_solo_mode_profile(input: &SoloEvalProfileInput) -> SoloModeProfile {
    let extra_rules_count = input.extra_rules_count as f64;
    let sk = finite_or(input.sk, 50.0);
    let dr = finite_or(input.dr, 50.0);
    let tn = finite_or(input.tn, 50.0);
    let ae = finite_or(input.ae, 50.0);
    let sf = finite_or(input.sf, 50.0);
    let mn = finite_or(input.mn, 50.0);
    let win_rate = finite_or(input.win_rate, 0.42).clamp(0.0, 1.0);
    let avg_turns = finite_or(input.avg_turns, 18.0).clamp(6.0, 50.0);
    let pure_rotary = finite_or(input.pure_rotary_rate, 0.0).clamp(0.0, 1.0);
    let stall_rotary = finite_or(input.stall_rotary_rate, 0.0).clamp(0.0, 1.0);

    let exploit_gap = ((100.0 - ae) / 100.0).clamp(0.0, 1.0);
    let upkeep_friction = (0.08
        + 0.045 * extra_rules_count
        + 0.35 * pure_rotary
        + 0.85 * stall_rotary
        + 0.25 * exploit_gap)
        .clamp(0.0, 1.0);

    SoloModeProfile {
        mode_id: input.label.clone(),
        weight: archetype_weight(&input.archetype),
        play_time_min: (avg_turns * 1.4).clamp(12.0, 55.0),
        teach_minutes: (2.4 + 0.45 * extra_rules_count).clamp(1.5, 6.0),
        win_rate,
        skill_lift: (sk / 100.0).clamp(0.0, 1.0),
        tension_score: (tn / 100.0).clamp(0.0, 1.0),
        agency_score: ((0.55 * mn + 0.45 * dr) / 100.0).clamp(0.0, 1.0),
        spatial_puzzle_depth: (sf / 100.0).clamp(0.0, 1.0),
        upkeep_friction,
        narrative_hook: archetype_narrative_hook(&input.archetype),
        beat_your_own_score_only: false,
    }
}

/// Fail-loud canonical evaluator producing [`SoloModeProfile`], [`SoloAudienceResult`], and
/// [`SharedBoxUplift`] from structured evaluation telemetry (eliminating train/serve skew).
pub fn try_evaluate_solo_eval_profile(
    input: &SoloEvalProfileInput,
    base_mp_bgg: f64,
    solo_voter_share: f64,
) -> AudienceResult<SoloEvalAudienceBundle> {
    for (name, val) in [
        ("input.sk", input.sk),
        ("input.dr", input.dr),
        ("input.tn", input.tn),
        ("input.ae", input.ae),
        ("input.sf", input.sf),
        ("input.mn", input.mn),
        ("input.winRate", input.win_rate),
        ("input.avgTurns", input.avg_turns),
        ("input.pureRotaryRate", input.pure_rotary_rate),
        ("input.stallRotaryRate", input.stall_rotary_rate),
    ] {
        require_finite(name, val)?;
    }
    let profile = build_solo_mode_profile(input);
    let audience = try_evaluate_solo_mode_bgg(&profile)?;
    let uplift = try_evaluate_shared_box_uplift(base_mp_bgg, &audience, solo_voter_share)?;
    Ok(SoloEvalAudienceBundle {
        profile,
        audience,
        uplift,
    })
}

/// Pure design & telemetry profile for a single 1P Solo mode candidate.
///
/// `weight` and `teach_minutes` are retained for UI and portfolio diagnostics; cohort rating math
/// prices optional-rule complexity smoothly and solely through `upkeep_friction` (zero `4.0m`
/// teach dead-zone cliff and zero double-stacking against `0.045 * extra_rules_count`, aligning
/// 4 extra rules at `-0.145 BGG` with the empirical 1P upkeep-bloat anchor `-0.1516 BGG` in
/// `solo-cqr-v3-calibration.json`). Respects the double-sided hex-card tracker constraint and
/// keeps the 1 vs. 2 vs. 4 solo mode count open pending human playtesting.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloModeProfile {
    pub mode_id: String,
    pub weight: f64,
    pub play_time_min: f64,
    pub teach_minutes: f64,
    pub win_rate: f64,
    pub skill_lift: f64,
    pub tension_score: f64,
    pub agency_score: f64,
    pub spatial_puzzle_depth: f64,
    pub upkeep_friction: f64,
    pub narrative_hook: f64,
    pub beat_your_own_score_only: bool,
}

impl SoloModeProfile {
    /// Validates that every numeric field is finite and domain-bounded.
    pub fn validate(&self) -> AudienceResult<()> {
        for (name, val) in [
            ("solo.weight", self.weight),
            ("solo.playTimeMin", self.play_time_min),
            ("solo.teachMinutes", self.teach_minutes),
            ("solo.winRate", self.win_rate),
            ("solo.skillLift", self.skill_lift),
            ("solo.tensionScore", self.tension_score),
            ("solo.agencyScore", self.agency_score),
            ("solo.spatialPuzzleDepth", self.spatial_puzzle_depth),
            ("solo.upkeepFriction", self.upkeep_friction),
            ("solo.narrativeHook", self.narrative_hook),
        ] {
            require_finite(name, val)?;
        }
        if self.weight < 0.0
            || self.play_time_min < 0.0
            || self.teach_minutes < 0.0
            || self.upkeep_friction < 0.0
        {
            return Err(AudienceError::InvalidInput(
                "solo weight, playTimeMin, teachMinutes, and upkeepFriction must be non-negative"
                    .to_owned(),
            ));
        }
        if !(0.0..=1.0).contains(&self.win_rate) {
            return Err(AudienceError::InvalidInput(format!(
                "solo.winRate must be in [0, 1], got {}",
                self.win_rate
            )));
        }
        Ok(())
    }
}

/// Evaluated 1P Solo BGG audience output across calibrated solo gamer cohorts.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloAudienceResult {
    pub mode_id: String,
    pub solo_bgg: f64,
    pub solo_best_pct: f64,
    pub solo_rec_pct: f64,
    pub solo_not_rec_pct: f64,
    pub puzzle_tactician_bgg: f64,
    pub brisk_lunchbreak_bgg: f64,
    pub automa_skeptic_bgg: f64,
    pub bounce_flags: Vec<String>,
}

/// Shared-box MP + 1P portfolio uplift estimate.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedBoxUplift {
    pub base_mp_bgg: f64,
    pub solo_bgg: f64,
    pub combined_box_bgg: f64,
    pub solo_uplift_delta: f64,
    pub recommended_1p_on_box: bool,
}

/// Prediction-Powered Inference (PPI++) estimate combining human labels with surrogate predictions.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PpiEstimate {
    pub mean: f64,
    pub se: f64,
    pub ci95: [f64; 2],
    pub lambda: f64,
    pub n_labeled: usize,
    pub n_unlabeled: usize,
}

fn score_solo_mode_bgg_finite(p: &SoloModeProfile) -> SoloAudienceResult {
    let play_time_min = finite_or(p.play_time_min, 30.0);
    let teach_minutes = finite_or(p.teach_minutes, 4.0);
    let win_rate = finite_or(p.win_rate, 0.42);
    let skill_lift = finite_or(p.skill_lift, 0.0);
    let tension_score = finite_or(p.tension_score, 0.0);
    let agency_score = finite_or(p.agency_score, 0.0);
    let spatial_puzzle_depth = finite_or(p.spatial_puzzle_depth, 0.0);
    let upkeep_friction = finite_or(p.upkeep_friction, 0.0);
    let narrative_hook = finite_or(p.narrative_hook, 0.0);

    let mut bounce_flags = Vec::new();
    let win_target_err = (win_rate - 0.42).abs();
    let win_sweet_bonus = (0.16 - 0.55 * win_target_err).clamp(-0.35, 0.16);
    let byos_pen = if p.beat_your_own_score_only {
        0.34
    } else {
        0.0
    };
    if p.beat_your_own_score_only {
        bounce_flags.push("BYOS-only solo loses ~0.34 BGG vs win/loss crisis modes".to_owned());
    }
    if upkeep_friction > 0.45 {
        bounce_flags.push("High bot/upkeep overhead (>0.45) triggers solo table bounce".to_owned());
    }
    if !(0.12..=0.85).contains(&win_rate) {
        bounce_flags.push(format!(
            "Extreme solo win rate ({:.0}%) breaks replayable tension",
            win_rate * 100.0
        ));
    }

    let brisk = (1.0 - (play_time_min - 20.0).max(0.0) / 40.0).clamp(0.0, 1.0);
    // Smooth single-channel rule-overhead pricing via `upkeep_friction` (applied to all 3 solo
    // cohorts including `automa_skeptic` at -1.15); removes the legacy `teach_minutes > 4.0`
    // dead-zone cliff without double-stacking on top of `0.045 * extra_rules_count`.
    let _ = teach_minutes;

    let puzzle_tactician = (6.15
        + 0.72 * agency_score
        + 0.65 * spatial_puzzle_depth
        + 0.48 * skill_lift
        + 0.35 * tension_score
        + win_sweet_bonus
        - 0.62 * upkeep_friction
        - byos_pen)
        .clamp(3.0, 9.2);

    let brisk_lunchbreak = (6.05
        + 0.68 * brisk
        + 0.45 * agency_score
        + 0.38 * narrative_hook
        + 0.28 * tension_score
        + win_sweet_bonus
        - 0.85 * upkeep_friction
        - 0.5 * byos_pen)
        .clamp(3.0, 9.2);

    let automa_skeptic = (5.85
        + 0.58 * spatial_puzzle_depth
        + 0.48 * narrative_hook
        + 0.42 * agency_score
        + win_sweet_bonus
        - 1.15 * upkeep_friction
        - 0.75 * byos_pen)
        .clamp(3.0, 9.2);

    let solo_bgg =
        (0.45 * puzzle_tactician + 0.35 * brisk_lunchbreak + 0.20 * automa_skeptic).clamp(3.0, 9.2);

    let approval = ((solo_bgg - 5.2) / 2.6).clamp(0.05, 0.96);
    let not_rec = ((1.0 - approval) * 90.0).clamp(2.0, 92.0);
    let best = ((100.0 - not_rec) * ((approval - 0.35) * 1.15).clamp(0.05, 0.72)).clamp(2.0, 75.0);
    let rec = (100.0 - not_rec - best).max(0.0);

    SoloAudienceResult {
        mode_id: p.mode_id.clone(),
        solo_bgg: round4(solo_bgg),
        solo_best_pct: round4(best),
        solo_rec_pct: round4(rec),
        solo_not_rec_pct: round4(not_rec),
        puzzle_tactician_bgg: round4(puzzle_tactician),
        brisk_lunchbreak_bgg: round4(brisk_lunchbreak),
        automa_skeptic_bgg: round4(automa_skeptic),
        bounce_flags,
    }
}

/// Fail-loud checked counterpart to [`evaluate_solo_mode_bgg`] rejecting non-finite or
/// out-of-range profile inputs.
pub fn try_evaluate_solo_mode_bgg(p: &SoloModeProfile) -> AudienceResult<SoloAudienceResult> {
    p.validate()?;
    Ok(score_solo_mode_bgg_finite(p))
}

/// Scores a Solo 1P mode across 3 calibrated solo buyer archetypes and predicts the BGG 1P poll.
///
/// Exact on all finite inputs and finite-float guarded against non-finite inputs so serialized
/// outputs never emit `NaN` or `Infinity`. New callers that should fail loudly on invalid profiles
/// should prefer [`try_evaluate_solo_mode_bgg`].
#[must_use]
pub fn evaluate_solo_mode_bgg(p: &SoloModeProfile) -> SoloAudienceResult {
    score_solo_mode_bgg_finite(p)
}

fn score_shared_box_uplift_finite(
    base_mp_bgg: f64,
    solo: &SoloAudienceResult,
    solo_voter_share: f64,
) -> SharedBoxUplift {
    let mp = finite_or(base_mp_bgg, 6.5);
    let sb = finite_or(solo.solo_bgg, mp);
    let not_rec = finite_or(solo.solo_not_rec_pct, 50.0);
    let share = finite_or(solo_voter_share, 0.0).clamp(0.0, 0.45);
    let raw_delta = share * (sb - mp);
    // Strong 1P (>= 7.3) also adds modest shelf/value halo even for non-solo voters
    let halo = if sb >= 7.3 && not_rec < 25.0 {
        0.03 * (sb - 7.2).min(0.8)
    } else if sb < 6.4 {
        -0.05 * (6.4 - sb).min(1.0)
    } else {
        0.0
    };
    let delta = raw_delta + halo;
    let combined = (mp + delta).clamp(3.0, 9.5);
    SharedBoxUplift {
        base_mp_bgg: round4(mp),
        solo_bgg: round4(sb),
        combined_box_bgg: round4(combined),
        solo_uplift_delta: round4(delta),
        recommended_1p_on_box: not_rec <= 28.0 && sb >= 7.0,
    }
}

/// Fail-loud checked counterpart to [`evaluate_shared_box_uplift`] rejecting non-finite ratings
/// or `solo_voter_share` outside `[0, 1]`.
pub fn try_evaluate_shared_box_uplift(
    base_mp_bgg: f64,
    solo: &SoloAudienceResult,
    solo_voter_share: f64,
) -> AudienceResult<SharedBoxUplift> {
    require_finite("baseMpBgg", base_mp_bgg)?;
    require_finite("solo.soloBgg", solo.solo_bgg)?;
    require_finite("solo.soloNotRecPct", solo.solo_not_rec_pct)?;
    require_finite("soloVoterShare", solo_voter_share)?;
    if !(0.0..=1.0).contains(&solo_voter_share) {
        return Err(AudienceError::InvalidInput(format!(
            "soloVoterShare must be in [0, 1], got {solo_voter_share}"
        )));
    }
    Ok(score_shared_box_uplift_finite(
        base_mp_bgg,
        solo,
        solo_voter_share,
    ))
}

/// Estimates net BGG uplift of shipping a 1P solo mode inside a 2P–6P multiplayer box.
///
/// Exact on all finite inputs and finite-float guarded so serialized outputs never contain `NaN`.
/// New callers that should fail loudly on invalid inputs should prefer
/// [`try_evaluate_shared_box_uplift`].
#[must_use]
pub fn evaluate_shared_box_uplift(
    base_mp_bgg: f64,
    solo: &SoloAudienceResult,
    solo_voter_share: f64,
) -> SharedBoxUplift {
    score_shared_box_uplift_finite(base_mp_bgg, solo, solo_voter_share)
}

/// Computes the optimal-tuning PPI++ mean estimator and 95% normal confidence interval
/// combining `labeled_pairs = [(y_human, f_hat)]` with `unlabeled_preds = [f_hat_u]`.
///
/// Rejects fewer than 2 labeled pairs or any non-finite human/surrogate value.
pub fn compute_ppi_estimate(
    labeled_pairs: &[(f64, f64)],
    unlabeled_preds: &[f64],
) -> AudienceResult<PpiEstimate> {
    let n = labeled_pairs.len();
    if n < 2 {
        return Err(AudienceError::InvalidInput(
            "PPI++ requires at least 2 labeled (human, surrogate) pairs".to_owned(),
        ));
    }
    for (idx, &(y, f)) in labeled_pairs.iter().enumerate() {
        if !y.is_finite() || !f.is_finite() {
            return Err(AudienceError::InvalidInput(format!(
                "PPI++ labeled pair [{idx}] contains non-finite value ({y}, {f})"
            )));
        }
    }
    for (idx, &f) in unlabeled_preds.iter().enumerate() {
        if !f.is_finite() {
            return Err(AudienceError::InvalidInput(format!(
                "PPI++ unlabeled prediction [{idx}] is non-finite ({f})"
            )));
        }
    }
    let m = unlabeled_preds.len();
    let nf = n as f64;

    let y_bar = labeled_pairs.iter().map(|&(y, _)| y).sum::<f64>() / nf;
    let f_lab_bar = labeled_pairs.iter().map(|&(_, f)| f).sum::<f64>() / nf;
    let f_unlab_bar = if m > 0 {
        unlabeled_preds.iter().sum::<f64>() / (m as f64)
    } else {
        f_lab_bar
    };

    let cov_yf: f64 = labeled_pairs
        .iter()
        .map(|&(y, f)| (y - y_bar) * (f - f_lab_bar))
        .sum::<f64>()
        / (nf - 1.0);
    let var_f_lab: f64 = labeled_pairs
        .iter()
        .map(|&(_, f)| (f - f_lab_bar).powi(2))
        .sum::<f64>()
        / (nf - 1.0);
    let var_f_unlab = if m >= 2 {
        unlabeled_preds
            .iter()
            .map(|&f| (f - f_unlab_bar).powi(2))
            .sum::<f64>()
            / ((m - 1) as f64)
    } else {
        var_f_lab
    };

    // Optimal PPI++ tuning parameter: lambda* = Cov(Y, f) / ((1 + n/N) * Var(f))
    let ratio = if m > 0 { nf / (m as f64) } else { 1.0 };
    let denom = (1.0 + ratio) * var_f_lab;
    let lambda = if cov_yf.is_finite() && denom.is_finite() && denom > 1e-12 && m > 0 {
        (cov_yf / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let rect_mean = labeled_pairs
        .iter()
        .map(|&(y, f)| y - lambda * f)
        .sum::<f64>()
        / nf;
    let mean = lambda * f_unlab_bar + rect_mean;

    let var_rect = labeled_pairs
        .iter()
        .map(|&(y, f)| ((y - lambda * f) - rect_mean).powi(2))
        .sum::<f64>()
        / (nf - 1.0);
    let var_est = var_rect / nf
        + if m > 0 {
            (lambda * lambda * var_f_unlab) / (m as f64)
        } else {
            0.0
        };
    let se = var_est.max(0.0).sqrt();

    Ok(PpiEstimate {
        mean: round4(mean),
        se: round4(se),
        ci95: [round4(mean - 1.959_964 * se), round4(mean + 1.959_964 * se)],
        lambda: round4(lambda),
        n_labeled: n,
        n_unlabeled: m,
    })
}
