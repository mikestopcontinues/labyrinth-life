//! Pure, zero-I/O, strictly typed **Box Release Convergence & Gap Attribution** engine for
//! Labyrinth Life (`LLLab Overview`).
//!
//! Combines Multiplayer 2P–5P rules (BGG CQR v3), Solo 1P (or 2-mode portfolio), 120-Card Role
//! Deck health & PPI++ human calibration, and Visual/Icon/Print craft into one transparent
//! [`ReleaseConvergenceReport`] with explicit [`EvidenceTier`] provenance tagging.
//!
//! Grounded in measured repository & `~/.local/share/lablife/audience/` studies:
//! - BGG CQR v3 (`data/audience/bgg-confidence-calibration-study.json`): grouped CV RMSE `0.3867`,
//!   `topTail765Bias = -0.3861` for `Y >= 7.65`, `oofCoverage80 = 83.18%`, `oofCoverage90 = 91.01%`.
//! - External 20-deck BGG backtest (`bgg-external-published-decks-backtest.json`, `n=549,048`
//!   ratings): `fullRidgeBeta_ScaledDeckObj = +0.1895` BGG pts per 1 SD (`sd = 25.13`) of calibrated
//!   `deckObjective100` (partial `r = +0.4355`), vs raw pointwise wit partial `r = -0.215`.
//! - 2-human PPI++ role calibration (`human-2rater-ppi-calibration-study.json`): pairwise
//!   human-model concordance `42.78%` across 240 ratings (Mike + Alvaro).
//! - Solo shared-box uplift & 2-mode portfolio ([`super::solo`], [`super::solo_portfolio`]).

use super::cqr::round4;
use super::error::AudienceResult;
use super::release_convergence_gaps::{build_gaps, build_opportunities};
use super::release_convergence_types::validate_inputs;
pub use super::release_convergence_types::{
    ConvergenceContribution, EffortLevel, EvidenceTier, GapAttributionItem,
    MultiRulesConvergenceInput, OpportunityLever, PhysicalReleaseGates, PillarScorecard,
    ReleaseConvergenceConfig, ReleaseConvergenceInput, ReleaseConvergenceReport, ReleasePillarId,
    RoleDeckConvergenceInput, SoloConvergenceInput, VisualCraftConvergenceInput,
};
use super::solo::{SoloAudienceResult, try_evaluate_shared_box_uplift};

/// Computes the monotone visual/icon/typography drag (always `<= 0.0`) from concrete audit defects.
pub(crate) fn compute_craft_penalty_bgg(
    craft: &VisualCraftConvergenceInput,
    cfg: &ReleaseConvergenceConfig,
) -> (f64, Vec<(String, f64)>) {
    let mut parts = Vec::new();
    if !craft.geometry_locked {
        parts.push(("unlocked card geometry".to_owned(), 0.025));
    }
    if craft.pairs_above_iou_060 > 0 {
        let p = (craft.pairs_above_iou_060 as f64 * 0.008).min(0.040);
        parts.push((
            format!(
                "{} icon pairs >0.60 rotational IoU",
                craft.pairs_above_iou_060
            ),
            p,
        ));
    }
    if craft.lines_exceeding_safe_chord > 0 {
        let p = (craft.lines_exceeding_safe_chord as f64 * 0.0012).min(0.032);
        parts.push((
            format!(
                "{} role lines exceed safe hex chord",
                craft.lines_exceeding_safe_chord
            ),
            p,
        ));
    }
    if craft.power_blurb_below_snellen_20_20 {
        parts.push(("power blurb below Snellen 20/20 limit".to_owned(), 0.028));
    }
    let cvd_pairs = craft
        .deuteranopia_indistinguishable_pairs
        .max(craft.protanopia_indistinguishable_pairs);
    if cvd_pairs > 0 {
        let incidence = (craft.table_rg_cvd_incidence_pct / 100.0).clamp(0.0, 1.0);
        let p = (cvd_pairs as f64 * 0.006 * incidence).min(0.045);
        parts.push((
            format!(
                "{cvd_pairs} indistinguishable red-green CVD pairs ({:.1}% table incidence)",
                craft.table_rg_cvd_incidence_pct
            ),
            p,
        ));
    }
    if craft.normal_indistinguishable_pairs > 0 {
        let p = (craft.normal_indistinguishable_pairs as f64 * 0.015).min(0.045);
        parts.push((
            format!(
                "{} normal-vision indistinguishable color pairs",
                craft.normal_indistinguishable_pairs
            ),
            p,
        ));
    }
    let raw_sum: f64 = parts.iter().map(|(_, v)| *v).sum();
    let clamped = raw_sum.min(cfg.craft_max_penalty_bgg);
    (-clamped, parts)
}

/// Computes the conservative role-deck BGG delta anchored on the external 20-deck backtest
/// elasticity (`+0.1895 / 25.13` BGG per point), discounted by human-model concordance trust.
pub(crate) fn compute_role_delta_bgg(
    roles: &RoleDeckConvergenceInput,
    cfg: &ReleaseConvergenceConfig,
) -> (f64, f64, f64) {
    let trust = match roles.human_model_pairwise_concordance_pct {
        Some(c) => ((c - 40.0) / (cfg.concordance_full_trust_pct - 40.0)).clamp(0.15, 1.0),
        None => 0.15,
    };
    let raw_delta_pts = roles.mean_composite100 - roles.baseline_composite100;
    let slope_per_pt = cfg.external_deck_beta_per_sd / cfg.external_deck_sd;
    let raw_bgg = raw_delta_pts * slope_per_pt;
    let scaled = (raw_bgg * trust).clamp(-cfg.max_role_delta_bgg, cfg.max_role_delta_bgg);
    (scaled, trust, slope_per_pt)
}

fn solo_not_rec_proxy(solo_bgg: f64) -> f64 {
    let approval = ((solo_bgg - 5.2) / 2.6).clamp(0.05, 0.96);
    ((1.0 - approval) * 90.0).clamp(2.0, 92.0)
}

fn craft_readiness_pct(craft: &VisualCraftConvergenceInput, cfg: &ReleaseConvergenceConfig) -> f64 {
    let mut score = 0.0;
    if craft.geometry_locked {
        score += 20.0;
    }
    if craft.min_wcag_contrast >= 7.0 {
        score += 15.0;
    }
    if craft.pairs_above_iou_060 == 0 {
        score += 15.0;
    }
    if !craft.power_blurb_below_snellen_20_20 && craft.lines_exceeding_safe_chord == 0 {
        score += 15.0;
    }
    if craft.deuteranopia_indistinguishable_pairs == 0
        && craft.protanopia_indistinguishable_pairs == 0
    {
        score += 10.0;
    }
    if craft.release_gates.print_proof_verified {
        score += 10.0;
    }
    if craft.release_gates.rulebook_verified {
        score += 5.0;
    }
    if craft.release_gates.box_art_verified {
        score += 5.0;
    }
    let pt_denom = cfg.human_playtest_target_games.max(1) as f64;
    score += 5.0 * (craft.human_playtest_games_completed as f64 / pt_denom).clamp(0.0, 1.0);
    score.clamp(0.0, 100.0)
}

/// Computes a transparent, strictly typed [`ReleaseConvergenceReport`] from live studio inputs.
pub fn try_compute_release_convergence(
    input: &ReleaseConvergenceInput,
    cfg: &ReleaseConvergenceConfig,
) -> AudienceResult<ReleaseConvergenceReport> {
    validate_inputs(input, cfg)?;

    let mut contributions = Vec::new();
    let mut pillars = Vec::new();
    let mut assumptions = Vec::new();
    let mut extra_var_sd2 = 0.0f64;

    let mp_bgg = input.multi.cqr_bgg;
    contributions.push(ConvergenceContribution {
        label: format!("Multiplayer 2P-5P baseline ({})", input.multi.label),
        pillar: ReleasePillarId::MultiRules,
        delta_bgg: round4(mp_bgg),
        evidence_tier: EvidenceTier::EmpiricalModel,
        note: format!(
            "BGG CQR v3 (grouped CV RMSE {:.3}, top-tail >=7.65 bias {:+.3} pts)",
            input.multi.cv_rmse_bgg, input.multi.top_tail_bias_bgg
        ),
    });
    pillars.push(PillarScorecard {
        pillar: ReleasePillarId::MultiRules,
        title: "Multiplayer Rules (2P–5P)".to_owned(),
        available: true,
        current_value: Some(round4(mp_bgg)),
        target_value: round4(cfg.release_target_bgg),
        delta_to_target: Some(round4(cfg.release_target_bgg - mp_bgg)),
        unit_label: "BGG".to_owned(),
        bgg_contribution: round4(mp_bgg),
        evidence_tier: EvidenceTier::EmpiricalModel,
        route: "/rules".to_owned(),
        confidence_note: if input.multi.is_surrogate_estimate {
            "Surrogate estimate; confirm with dedicated match simulations".to_owned()
        } else {
            format!(
                "{} measured games on selected config",
                input.multi.measured_games_on_selected
            )
        },
    });
    let (base_lo80, base_hi80) = input.multi.cqr80.map_or_else(
        || {
            let h = 1.281_551_6 * input.multi.cv_rmse_bgg;
            (h, h)
        },
        |[lo, hi]| (mp_bgg - lo, hi - mp_bgg),
    );
    let (base_lo90, base_hi90) = input.multi.cqr90.map_or_else(
        || {
            let h = 1.644_853_6 * input.multi.cv_rmse_bgg;
            (h, h)
        },
        |[lo, hi]| (mp_bgg - lo, hi - mp_bgg),
    );

    let mut solo_delta = 0.0f64;
    if let Some(solo) = &input.solo {
        let effective_solo_bgg = solo
            .pair_effective_bgg
            .map_or(solo.solo_bgg, |pair| pair.max(solo.solo_bgg));
        let effective_not_rec = if solo.pair_effective_bgg.is_some_and(|p| p > solo.solo_bgg) {
            solo_not_rec_proxy(effective_solo_bgg)
        } else {
            solo.solo_not_rec_pct
        };
        let proxy = SoloAudienceResult {
            mode_id: solo.mode_id.clone(),
            solo_bgg: effective_solo_bgg,
            solo_best_pct: 0.0,
            solo_rec_pct: 0.0,
            solo_not_rec_pct: effective_not_rec,
            puzzle_tactician_bgg: effective_solo_bgg,
            brisk_lunchbreak_bgg: effective_solo_bgg,
            automa_skeptic_bgg: effective_solo_bgg,
            bounce_flags: Vec::new(),
        };
        let uplift = try_evaluate_shared_box_uplift(mp_bgg, &proxy, solo.solo_voter_share)?;
        solo_delta = uplift.solo_uplift_delta;
        let label = match &solo.pair_second_mode_id {
            Some(second) if solo.pair_effective_bgg.is_some_and(|p| p > solo.solo_bgg) => {
                format!("Solo 1P pair ({} + {second})", solo.mode_id)
            }
            _ => format!("Solo 1P uplift ({})", solo.mode_id),
        };
        contributions.push(ConvergenceContribution {
            label,
            pillar: ReleasePillarId::SoloMode,
            delta_bgg: round4(solo_delta),
            evidence_tier: EvidenceTier::ModeledAssumption,
            note: format!(
                "{:.0}% solo voter share + shelf halo (modeled assumption; {} fresh confirm deals)",
                solo.solo_voter_share * 100.0,
                solo.confirmed_fresh_deals
            ),
        });
        assumptions.push(format!(
            "Solo shared-box uplift uses modeled {:.0}% solo voter share plus shelf-halo rule; 1P mode count remains open pending human playtesting.",
            solo.solo_voter_share * 100.0
        ));
        let solo_epistemic_sd = if solo.confirmed_fresh_deals >= 128 {
            0.035
        } else {
            0.085
        };
        extra_var_sd2 += solo_epistemic_sd * solo_epistemic_sd;
        pillars.push(PillarScorecard {
            pillar: ReleasePillarId::SoloMode,
            title: "Solo Mode (1P)".to_owned(),
            available: true,
            current_value: Some(round4(effective_solo_bgg)),
            target_value: 7.75,
            delta_to_target: Some(round4(7.75 - effective_solo_bgg)),
            unit_label: "Solo BGG".to_owned(),
            bgg_contribution: round4(solo_delta),
            evidence_tier: if solo.confirmed_fresh_deals >= 128 {
                EvidenceTier::EmpiricalModel
            } else {
                EvidenceTier::ModeledAssumption
            },
            route: "/rules/solo".to_owned(),
            confidence_note: if solo.confirmed_fresh_deals >= 128 {
                format!("Confirmed on {} fresh deals", solo.confirmed_fresh_deals)
            } else {
                "Screening-tier solo estimate (Winner's Curse risk until confirmed)".to_owned()
            },
        });
    } else {
        extra_var_sd2 += 0.08 * 0.08;
        pillars.push(PillarScorecard {
            pillar: ReleasePillarId::SoloMode,
            title: "Solo Mode (1P)".to_owned(),
            available: false,
            current_value: None,
            target_value: 7.75,
            delta_to_target: None,
            unit_label: "Solo BGG".to_owned(),
            bgg_contribution: 0.0,
            evidence_tier: EvidenceTier::ModeledAssumption,
            route: "/rules/solo".to_owned(),
            confidence_note: "No solo mode selected yet".to_owned(),
        });
    }
    let mp_plus_solo_bgg = (mp_bgg + solo_delta).clamp(3.0, 9.5);

    let mut role_delta = 0.0f64;
    if let Some(roles) = &input.roles {
        let (rd, trust, slope) = compute_role_delta_bgg(roles, cfg);
        role_delta = rd;
        contributions.push(ConvergenceContribution {
            label: "120-card role deck delta vs baseline".to_owned(),
            pillar: ReleasePillarId::RoleDeck,
            delta_bgg: round4(role_delta),
            evidence_tier: EvidenceTier::ModeledAssumption,
            note: format!(
                "External 20-deck slope {:.4} BGG/pt x {:.0}% concordance trust (raw pointwise wit partial r = -0.215; full deck obj r = +0.436)",
                slope,
                trust * 100.0
            ),
        });
        assumptions.push(
            "Role-deck BGG delta applies conservative concordance-discounted elasticity from the 20-deck external backtest (capped at ±0.25 BGG) pending 5-model frontier rescore + LOCO refit."
                .to_owned(),
        );
        extra_var_sd2 += 0.055 * 0.055;
        let conc_note = roles.human_model_pairwise_concordance_pct.map_or_else(
            || "No human-model concordance measured".to_owned(),
            |c| {
                format!(
                    "{c:.1}% human-model pairwise concordance ({} ratings)",
                    roles.human_ratings_count
                )
            },
        );
        pillars.push(PillarScorecard {
            pillar: ReleasePillarId::RoleDeck,
            title: "120-Card Role Deck".to_owned(),
            available: true,
            current_value: Some(round4(roles.mean_composite100)),
            target_value: 78.0,
            delta_to_target: Some(round4(78.0 - roles.mean_composite100)),
            unit_label: "Set-Fit /100".to_owned(),
            bgg_contribution: round4(role_delta),
            evidence_tier: EvidenceTier::EmpiricalModel,
            route: "/roles".to_owned(),
            confidence_note: conc_note,
        });
    } else {
        extra_var_sd2 += 0.05 * 0.05;
        pillars.push(PillarScorecard {
            pillar: ReleasePillarId::RoleDeck,
            title: "120-Card Role Deck".to_owned(),
            available: false,
            current_value: None,
            target_value: 78.0,
            delta_to_target: None,
            unit_label: "Set-Fit /100".to_owned(),
            bgg_contribution: 0.0,
            evidence_tier: EvidenceTier::ModeledAssumption,
            route: "/roles".to_owned(),
            confidence_note: "Role deck audit not provided".to_owned(),
        });
    }

    let mut craft_delta = 0.0f64;
    if let Some(craft) = &input.craft {
        let (cd, _) = compute_craft_penalty_bgg(craft, cfg);
        craft_delta = cd;
        contributions.push(ConvergenceContribution {
            label: "Visual, icon & legibility craft drag".to_owned(),
            pillar: ReleasePillarId::VisualPrintCraft,
            delta_bgg: round4(craft_delta),
            evidence_tier: EvidenceTier::ModeledAssumption,
            note: "Zero penalty at full CVD/Snellen/IoU pass; capped modeled drag from audited defects"
                .to_owned(),
        });
        assumptions.push(
            "Visual/icon/legibility defect drag is a modeled conservative ceiling (<= 0.18 BGG); physical print/rulebook/box-art gates are tracked as release risk rather than fake BGG bonuses."
                .to_owned(),
        );
        extra_var_sd2 += 0.04 * 0.04;
        let readiness_pct = craft_readiness_pct(craft, cfg);
        pillars.push(PillarScorecard {
            pillar: ReleasePillarId::VisualPrintCraft,
            title: "Visual, Icon & Print Craft".to_owned(),
            available: true,
            current_value: Some(round4(readiness_pct)),
            target_value: 100.0,
            delta_to_target: Some(round4(100.0 - readiness_pct)),
            unit_label: "Readiness %".to_owned(),
            bgg_contribution: round4(craft_delta),
            evidence_tier: EvidenceTier::EmpiricalModel,
            route: "/style/icons".to_owned(),
            confidence_note: format!(
                "WCAG min {:.1}:1, {} playtest games logged",
                craft.min_wcag_contrast, craft.human_playtest_games_completed
            ),
        });
    } else {
        extra_var_sd2 += 0.04 * 0.04;
        pillars.push(PillarScorecard {
            pillar: ReleasePillarId::VisualPrintCraft,
            title: "Visual, Icon & Print Craft".to_owned(),
            available: false,
            current_value: None,
            target_value: 100.0,
            delta_to_target: None,
            unit_label: "Readiness %".to_owned(),
            bgg_contribution: 0.0,
            evidence_tier: EvidenceTier::ModeledAssumption,
            route: "/style/icons".to_owned(),
            confidence_note: "Visual/print craft audit not provided".to_owned(),
        });
    }

    let expected_box_bgg = (mp_bgg + solo_delta + role_delta + craft_delta).clamp(3.0, 9.5);
    let inflate = |half: f64, z: f64| -> f64 {
        let base_sd = half.max(0.05) / z;
        z * (base_sd * base_sd + extra_var_sd2).sqrt()
    };
    let ci80 = [
        round4((expected_box_bgg - inflate(base_lo80, 1.281_551_6)).clamp(1.0, 10.0)),
        round4((expected_box_bgg + inflate(base_hi80, 1.281_551_6)).clamp(1.0, 10.0)),
    ];
    let ci90 = [
        round4((expected_box_bgg - inflate(base_lo90, 1.644_853_6)).clamp(1.0, 10.0)),
        round4((expected_box_bgg + inflate(base_hi90, 1.644_853_6)).clamp(1.0, 10.0)),
    ];

    let empirical_contribution_count = contributions
        .iter()
        .filter(|c| c.evidence_tier == EvidenceTier::EmpiricalModel)
        .count();
    let modeled_contribution_count = contributions
        .iter()
        .filter(|c| c.evidence_tier == EvidenceTier::ModeledAssumption)
        .count();

    Ok(ReleaseConvergenceReport {
        expected_box_bgg: round4(expected_box_bgg),
        uncertainty_ci80: ci80,
        uncertainty_ci90: ci90,
        mp_plus_solo_bgg: round4(mp_plus_solo_bgg),
        release_target_bgg: round4(cfg.release_target_bgg),
        gap_to_target_bgg: round4(cfg.release_target_bgg - expected_box_bgg),
        empirical_contribution_count,
        modeled_contribution_count,
        contributions,
        pillars,
        gaps: build_gaps(input, cfg),
        opportunities: build_opportunities(input, cfg),
        assumptions_summary: assumptions,
    })
}
