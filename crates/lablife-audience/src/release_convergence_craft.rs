//! Buyer-cohort population-weighted vision, distance-matched acuity, and physical border
//! clipping calculations for [`super::release_convergence`].

use super::release_convergence_types::{ReleaseConvergenceConfig, VisualCraftConvergenceInput};

const IN_HAND_VIEWING_DISTANCE_MM: f64 = 400.0;
const SNELLEN_20_20_ARCMIN: f64 = 5.0;
const PRESBYOPIA_HAND_COMFORT_ARCMIN: f64 = 7.5;
const PER_PAIR_COLOR_FRICTION_BGG: f64 = 0.05;
const MILD_CVD_SEVERITY: f64 = 0.5;
const MIN_REPORTED_DRAG_BGG: f64 = 0.0001;

#[must_use]
pub(super) fn in_hand_arcminutes(x_height_mm: f64) -> f64 {
    (x_height_mm / IN_HAND_VIEWING_DISTANCE_MM) * (180.0 / std::f64::consts::PI) * 60.0
}

#[derive(Debug, Clone)]
pub(super) struct CraftDefect {
    pub id: &'static str,
    pub title: String,
    pub apportioned_bgg_drag: f64,
    pub evidence: String,
}

/// Computes the buyer-cohort population-weighted visual, distance-matched acuity, and physical
/// clipping drag (`<= 0.0`) with apportioned per-defect drags summing to `-craft_penalty_bgg`.
///
/// Binary 32x32 pixel-IoU and non-clipping 4+ line wraps intentionally contribute `0.0 BGG`.
pub(super) fn compute_craft_penalty_bgg(
    craft: &VisualCraftConvergenceInput,
    cfg: &ReleaseConvergenceConfig,
) -> (f64, Vec<CraftDefect>) {
    let vc = &cfg.vision_cohort;
    let triple_coded = craft.icon_count >= 16 && craft.min_wcag_contrast >= 7.0;
    let cvd_relief = if triple_coded {
        1.0 - vc.triple_coding_relief_factor
    } else {
        1.0
    };
    let mut raw: Vec<(&'static str, String, f64, String)> = Vec::new();

    if !craft.geometry_locked {
        raw.push((
            "craft_geometry_unlocked",
            "Card geometry not locked".to_owned(),
            0.025,
            "Locked micro-rounded Card_N beats sharp geometry (+16.22 composite100)".to_owned(),
        ));
    }

    // Normal-vision majority protection (weighted at full normal_vision_share = 93.5%).
    if craft.normal_indistinguishable_pairs > 0 {
        let p = (craft.normal_indistinguishable_pairs as f64
            * PER_PAIR_COLOR_FRICTION_BGG
            * vc.normal_vision_share)
            .min(0.12);
        raw.push((
            "craft_normal_color",
            format!(
                "{} normal-vision indistinguishable color pairs",
                craft.normal_indistinguishable_pairs
            ),
            p,
            format!(
                "ΔE2000 < 6 collision affecting {:.1}% normal-vision buyer share (protect vibrancy & contrast)",
                vc.normal_vision_share * 100.0
            ),
        ));
    }
    if craft.min_wcag_contrast < 7.0 {
        let shortfall = ((7.0 - craft.min_wcag_contrast) / 7.0).clamp(0.0, 1.0);
        let p = shortfall * 0.08 * vc.normal_vision_share;
        raw.push((
            "craft_wcag_contrast",
            format!(
                "Minimum icon ink contrast {:.2}:1 below WCAG AAA (7.0:1)",
                craft.min_wcag_contrast
            ),
            p,
            format!(
                "Weighted at {:.1}% normal-vision majority share",
                vc.normal_vision_share * 100.0
            ),
        ));
    }

    // Minority CVD residual drags weighted by buyer-cohort per-rater prevalence & triple-coding.
    if craft.mild_rg_cvd_indistinguishable_pairs > 0 {
        let p = craft.mild_rg_cvd_indistinguishable_pairs as f64
            * PER_PAIR_COLOR_FRICTION_BGG
            * MILD_CVD_SEVERITY
            * vc.mild_rg_cvd_share
            * cvd_relief;
        if p >= MIN_REPORTED_DRAG_BGG {
            raw.push((
                "craft_mild_rg_cvd",
                format!(
                    "{} mild R–G anomalous trichromacy pairs ({:.1}% buyer share)",
                    craft.mild_rg_cvd_indistinguishable_pairs,
                    vc.mild_rg_cvd_share * 100.0
                ),
                p,
                format!(
                    "severity={MILD_CVD_SEVERITY:.1}, triple-coded={triple_coded}; prefer non-destructive cues or digital assist — preserve normal-vision palette vibrancy"
                ),
            ));
        }
    }
    if craft.severe_rg_cvd_indistinguishable_pairs > 0 {
        let p = craft.severe_rg_cvd_indistinguishable_pairs as f64
            * PER_PAIR_COLOR_FRICTION_BGG
            * vc.severe_rg_cvd_share
            * cvd_relief;
        if p >= MIN_REPORTED_DRAG_BGG {
            let coding_label = if triple_coded {
                "triple-coded"
            } else {
                "uncoded"
            };
            raw.push((
                "craft_severe_rg_cvd",
                format!(
                    "{} severe R–G dichromacy pairs ({:.1}% buyer share, {coding_label})",
                    craft.severe_rg_cvd_indistinguishable_pairs,
                    vc.severe_rg_cvd_share * 100.0
                ),
                p,
                format!(
                    "Per-rater buyer share {:.1}%, relief {:.0}% (color + {} icons + WCAG {:.1}:1 + text); prefer non-destructive cues or digital assist — preserve normal-vision palette vibrancy",
                    vc.severe_rg_cvd_share * 100.0,
                    if triple_coded {
                        vc.triple_coding_relief_factor * 100.0
                    } else {
                        0.0
                    },
                    craft.icon_count,
                    craft.min_wcag_contrast
                ),
            ));
        }
    }
    if craft.tritanopia_indistinguishable_pairs > 0 {
        let p = craft.tritanopia_indistinguishable_pairs as f64
            * PER_PAIR_COLOR_FRICTION_BGG
            * vc.tritanopia_share
            * cvd_relief;
        if p >= MIN_REPORTED_DRAG_BGG {
            raw.push((
                "craft_tritanopia_cvd",
                format!(
                    "{} tritanopia pairs ({:.2}% buyer share)",
                    craft.tritanopia_indistinguishable_pairs,
                    vc.tritanopia_share * 100.0
                ),
                p,
                "Prefer non-destructive cues or digital assist — preserve normal-vision palette vibrancy"
                    .to_owned(),
            ));
        }
    }

    // Distance-matched acuity: titles at across-table 900 mm / 45°, blurb in hand at 400 mm / 0°.
    let min_table_arcmin = craft
        .power_title_table_arcminutes
        .min(craft.role_table_arcminutes);
    if min_table_arcmin < SNELLEN_20_20_ARCMIN {
        let shortfall =
            ((SNELLEN_20_20_ARCMIN - min_table_arcmin) / SNELLEN_20_20_ARCMIN).clamp(0.0, 1.0);
        raw.push((
            "craft_table_acuity",
            format!("Across-table title acuity {min_table_arcmin:.2}' below 5.0' target"),
            shortfall * 0.05,
            format!(
                "900 mm / 45° table check: power title {:.2}', role {:.2}'",
                craft.power_title_table_arcminutes, craft.role_table_arcminutes
            ),
        ));
    }
    let hand_arcmin = in_hand_arcminutes(craft.power_blurb_x_height_mm);
    if hand_arcmin < PRESBYOPIA_HAND_COMFORT_ARCMIN {
        let presby_drag = ((PRESBYOPIA_HAND_COMFORT_ARCMIN - hand_arcmin)
            / PRESBYOPIA_HAND_COMFORT_ARCMIN)
            .clamp(0.0, 1.0)
            * 0.03
            * vc.presbyopia_hand_share;
        let normal_drag = if hand_arcmin < SNELLEN_20_20_ARCMIN {
            ((SNELLEN_20_20_ARCMIN - hand_arcmin) / SNELLEN_20_20_ARCMIN).clamp(0.0, 1.0)
                * 0.06
                * vc.normal_vision_share
        } else {
            0.0
        };
        let p = normal_drag + presby_drag;
        if p >= MIN_REPORTED_DRAG_BGG {
            raw.push((
                "craft_hand_acuity",
                format!(
                    "In-hand power blurb {hand_arcmin:.2}' below comfortable reading threshold"
                ),
                p,
                format!(
                    "400 mm / 0° hand check from {:.4} mm x-height (normal 5.0', presbyopia 7.5')",
                    craft.power_blurb_x_height_mm
                ),
            ));
        }
    }

    // Genuine physical border clipping (`clearance < 0.0 mm`) scaled by actual audited deck size.
    if let Some(clipped) = craft.hard_clipped_roles
        && clipped > 0
        && craft.total_roles_audited > 0
    {
        let denom = craft.total_roles_audited as f64;
        let p = ((clipped as f64 / denom) * 0.24).min(0.06);
        raw.push((
            "craft_hard_clipping",
            format!(
                "{clipped} / {} roles clip the Role Hex border (< 0.0 mm clearance)",
                craft.total_roles_audited
            ),
            p,
            "Fix wrapped line break or wording on clipped card(s) without shrinking global Role Hex font"
                .to_owned(),
        ));
    }

    let raw_sum: f64 = raw.iter().map(|(_, _, v, _)| *v).sum();
    let clamped = raw_sum.min(cfg.craft_max_penalty_bgg);
    let scale = if raw_sum > 1e-12 {
        clamped / raw_sum
    } else {
        0.0
    };
    let defects = raw
        .into_iter()
        .map(|(id, title, v, evidence)| CraftDefect {
            id,
            title,
            apportioned_bgg_drag: v * scale,
            evidence,
        })
        .collect();
    (-clamped, defects)
}

#[must_use]
pub(super) fn craft_readiness_pct(
    craft: &VisualCraftConvergenceInput,
    cfg: &ReleaseConvergenceConfig,
) -> f64 {
    let mut score = 0.0;
    if craft.geometry_locked {
        score += 25.0;
    }
    if craft.min_wcag_contrast >= 7.0 && craft.normal_indistinguishable_pairs == 0 {
        score += 20.0;
    }
    // Fail-closed: only award the +10% zero-clip credit when a real clip census ran.
    if craft.total_roles_audited > 0 && craft.hard_clipped_roles == Some(0) {
        score += 10.0;
    }
    if craft.release_gates.print_proof_verified {
        score += 15.0;
    }
    if craft.release_gates.rulebook_verified {
        score += 10.0;
    }
    if craft.release_gates.box_art_verified {
        score += 10.0;
    }
    let pt_denom = cfg.human_playtest_target_games.max(1) as f64;
    score += 10.0 * (craft.human_playtest_games_completed as f64 / pt_denom).clamp(0.0, 1.0);
    score.clamp(0.0, 100.0)
}
