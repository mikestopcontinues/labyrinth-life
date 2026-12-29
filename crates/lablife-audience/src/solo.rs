//! Calibrated Solo 1P BGG audience evaluation, shared-box uplift estimation, and
//! Prediction-Powered Inference (PPI++) variance-reduced human-anchor calibration.

use crate::cqr::round4;
use crate::error::{AudienceError, AudienceResult};
use serde::{Deserialize, Serialize};

/// Pure design & telemetry profile for a single 1P Solo mode candidate.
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
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PpiEstimate {
    pub mean: f64,
    pub se: f64,
    pub ci95: [f64; 2],
    pub lambda: f64,
    pub n_labeled: usize,
    pub n_unlabeled: usize,
}

/// Scores a Solo 1P mode across 3 calibrated solo buyer archetypes and predicts the BGG 1P poll.
#[must_use]
pub fn evaluate_solo_mode_bgg(p: &SoloModeProfile) -> SoloAudienceResult {
    let mut bounce_flags = Vec::new();
    let win_target_err = (p.win_rate - 0.42).abs();
    let win_sweet_bonus = (0.16 - 0.55 * win_target_err).clamp(-0.35, 0.16);
    let byos_pen = if p.beat_your_own_score_only {
        0.34
    } else {
        0.0
    };
    if p.beat_your_own_score_only {
        bounce_flags.push("BYOS-only solo loses ~0.34 BGG vs win/loss crisis modes".to_owned());
    }
    if p.upkeep_friction > 0.45 {
        bounce_flags.push("High bot/upkeep overhead (>0.45) triggers solo table bounce".to_owned());
    }
    if p.win_rate < 0.12 || p.win_rate > 0.85 {
        bounce_flags.push(format!(
            "Extreme solo win rate ({:.0}%) breaks replayable tension",
            p.win_rate * 100.0
        ));
    }

    let brisk = (1.0 - (p.play_time_min - 20.0).max(0.0) / 40.0).clamp(0.0, 1.0);
    let teach_pen = (p.teach_minutes - 4.0).max(0.0) * 0.12;

    let puzzle_tactician = (6.15
        + 0.72 * p.agency_score
        + 0.65 * p.spatial_puzzle_depth
        + 0.48 * p.skill_lift
        + 0.35 * p.tension_score
        + win_sweet_bonus
        - 0.62 * p.upkeep_friction
        - byos_pen)
        .clamp(3.0, 9.2);

    let brisk_lunchbreak = (6.05
        + 0.68 * brisk
        + 0.45 * p.agency_score
        + 0.38 * p.narrative_hook
        + 0.28 * p.tension_score
        + win_sweet_bonus
        - 0.85 * p.upkeep_friction
        - teach_pen
        - 0.5 * byos_pen)
        .clamp(3.0, 9.2);

    let automa_skeptic = (5.85
        + 0.58 * p.spatial_puzzle_depth
        + 0.48 * p.narrative_hook
        + 0.42 * p.agency_score
        + win_sweet_bonus
        - 1.15 * p.upkeep_friction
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

/// Estimates net BGG uplift of shipping a 1P solo mode inside a 2P–6P multiplayer box.
#[must_use]
pub fn evaluate_shared_box_uplift(
    base_mp_bgg: f64,
    solo: &SoloAudienceResult,
    solo_voter_share: f64,
) -> SharedBoxUplift {
    let share = solo_voter_share.clamp(0.0, 0.45);
    let raw_delta = share * (solo.solo_bgg - base_mp_bgg);
    // Strong 1P (>= 7.3) also adds modest shelf/value halo even for non-solo voters
    let halo = if solo.solo_bgg >= 7.3 && solo.solo_not_rec_pct < 25.0 {
        0.03 * (solo.solo_bgg - 7.2).min(0.8)
    } else if solo.solo_bgg < 6.4 {
        -0.05 * (6.4 - solo.solo_bgg).min(1.0)
    } else {
        0.0
    };
    let delta = raw_delta + halo;
    let combined = (base_mp_bgg + delta).clamp(3.0, 9.5);
    SharedBoxUplift {
        base_mp_bgg: round4(base_mp_bgg),
        solo_bgg: solo.solo_bgg,
        combined_box_bgg: round4(combined),
        solo_uplift_delta: round4(delta),
        recommended_1p_on_box: solo.solo_not_rec_pct <= 28.0 && solo.solo_bgg >= 7.0,
    }
}

/// Computes the optimal-tuning PPI++ mean estimator and 95% normal confidence interval
/// combining `labeled_pairs = [(y_human, f_hat)]` with `unlabeled_preds = [f_hat_u]`.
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
    let lambda = if denom > 1e-12 && m > 0 {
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
