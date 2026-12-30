//! Mathematically faithful gap attribution and opportunity ranking for
//! [`super::release_convergence::ReleaseConvergenceReport`].
//!
//! Only [`AttributionKind::DirectBoxBgg`] items carry `bgg_impact` / `bgg_upside`, and every value
//! is derived directly from the convergence model functions with zero fabricated BGG constants.

use super::cqr::round4;
use super::release_convergence::{
    AttributionKind, EffortLevel, EvidenceTier, GapAttributionItem, OpportunityLever,
    ReleaseConvergenceConfig, ReleaseConvergenceInput, ReleasePillarId, compute_role_delta_bgg,
};
use super::release_convergence_craft::compute_craft_penalty_bgg;

pub(super) fn build_gaps(
    input: &ReleaseConvergenceInput,
    cfg: &ReleaseConvergenceConfig,
    solo_delta: f64,
    role_delta: f64,
) -> Vec<GapAttributionItem> {
    let mut gaps = Vec::new();

    // Direct additive drags computed directly by the convergence model
    if input.multi.cqr_bgg < cfg.release_target_bgg {
        let gap = cfg.release_target_bgg - input.multi.cqr_bgg;
        gaps.push(GapAttributionItem {
            id: "mp_below_release_target".to_owned(),
            kind: AttributionKind::DirectBoxBgg,
            pillar: ReleasePillarId::MultiRules,
            title: "Multiplayer 2P–5P baseline sits below release target".to_owned(),
            bgg_impact: Some(round4(gap)),
            metric_evidence: format!(
                "CQR v3 = {:.3} vs target {:.3} ({:+.3} pts)",
                input.multi.cqr_bgg, cfg.release_target_bgg, -gap
            ),
            evidence_tier: EvidenceTier::EmpiricalModel,
            route: "/rules".to_owned(),
        });
    }
    if solo_delta < -1e-6 {
        gaps.push(GapAttributionItem {
            id: "solo_negative_box_drag".to_owned(),
            kind: AttributionKind::DirectBoxBgg,
            pillar: ReleasePillarId::SoloMode,
            title: "Selected solo mode drags down shared-box BGG".to_owned(),
            bgg_impact: Some(round4(-solo_delta)),
            metric_evidence: format!("shared-box delta = {solo_delta:+.4} BGG"),
            evidence_tier: EvidenceTier::ModeledAssumption,
            route: "/rules/solo".to_owned(),
        });
    }
    if role_delta < -1e-6 {
        gaps.push(GapAttributionItem {
            id: "role_deck_negative_drag".to_owned(),
            kind: AttributionKind::DirectBoxBgg,
            pillar: ReleasePillarId::RoleDeck,
            title: "Role deck objective sits below external baseline".to_owned(),
            bgg_impact: Some(round4(-role_delta)),
            metric_evidence: format!("modeled deckObjective100 delta = {role_delta:+.4} BGG"),
            evidence_tier: EvidenceTier::ModeledAssumption,
            route: "/roles/health".to_owned(),
        });
    }
    if let Some(craft) = &input.craft {
        let (_, defects) = compute_craft_penalty_bgg(craft, cfg);
        for d in defects {
            gaps.push(GapAttributionItem {
                id: d.id.to_owned(),
                kind: AttributionKind::DirectBoxBgg,
                pillar: ReleasePillarId::VisualPrintCraft,
                title: d.title,
                bgg_impact: Some(round4(d.apportioned_bgg_drag)),
                metric_evidence: d.evidence,
                evidence_tier: EvidenceTier::ModeledAssumption,
                route: "/style/icons".to_owned(),
            });
        }
    }

    // Cohort dispersion (native BGG spread — NOT added onto expected_box_bgg)
    if let Some((&weak_p, &weak_bgg)) = input
        .multi
        .player_count_bgg
        .iter()
        .min_by(|a, b| a.1.total_cmp(b.1))
    {
        let drop = input.multi.cqr_bgg - weak_bgg;
        if drop > 0.02 {
            gaps.push(GapAttributionItem {
                id: "mp_weakest_player_count".to_owned(),
                kind: AttributionKind::CohortDispersion,
                pillar: ReleasePillarId::MultiRules,
                title: format!("{weak_p}P lags the 2P–5P box mean"),
                bgg_impact: None,
                metric_evidence: format!(
                    "{weak_p}P = {weak_bgg:.3} vs box mean {:.3} (-{drop:.3} pts)",
                    input.multi.cqr_bgg
                ),
                evidence_tier: EvidenceTier::EmpiricalModel,
                route: "/rules".to_owned(),
            });
        }
    }
    if let Some((seg, &seg_bgg)) = input
        .multi
        .buyer_segment_bgg
        .iter()
        .min_by(|a, b| a.1.total_cmp(b.1))
    {
        let drop = input.multi.cqr_bgg - seg_bgg;
        if drop > 0.05 {
            gaps.push(GapAttributionItem {
                id: "mp_weakest_buyer_segment".to_owned(),
                kind: AttributionKind::CohortDispersion,
                pillar: ReleasePillarId::MultiRules,
                title: format!("Buyer segment `{seg}` lags box mean"),
                bgg_impact: None,
                metric_evidence: format!(
                    "{seg} = {seg_bgg:.3} vs box mean {:.3} (-{drop:.3} pts)",
                    input.multi.cqr_bgg
                ),
                evidence_tier: EvidenceTier::EmpiricalModel,
                route: "/rules".to_owned(),
            });
        }
    }

    // Confidence & pathology risks
    if let Some(roles) = &input.roles {
        match roles.human_model_pairwise_concordance_pct {
            Some(conc) if conc < cfg.concordance_full_trust_pct => {
                gaps.push(GapAttributionItem {
                    id: "role_concordance_low".to_owned(),
                    kind: AttributionKind::ConfidenceRisk,
                    pillar: ReleasePillarId::RoleDeck,
                    title: "AI role jury disagrees with human ratings".to_owned(),
                    bgg_impact: None,
                    metric_evidence: format!(
                        "{conc:.2}% human-model pairwise concordance across {} ratings (< {:.1}% full trust; <=50% = 0% trust)",
                        roles.human_ratings_count, cfg.concordance_full_trust_pct
                    ),
                    evidence_tier: EvidenceTier::EmpiricalModel,
                    route: "/roles/rater".to_owned(),
                });
            }
            None => {
                gaps.push(GapAttributionItem {
                    id: "role_concordance_missing".to_owned(),
                    kind: AttributionKind::ConfidenceRisk,
                    pillar: ReleasePillarId::RoleDeck,
                    title: "No human-model concordance measured for role jury".to_owned(),
                    bgg_impact: None,
                    metric_evidence: "trust held at 0% until calibrated against human ratings"
                        .to_owned(),
                    evidence_tier: EvidenceTier::EmpiricalModel,
                    route: "/roles/rater".to_owned(),
                });
            }
            Some(_) => {}
        }
        if roles.weak_card_count > 0 {
            gaps.push(GapAttributionItem {
                id: "role_weak_tail_cards".to_owned(),
                kind: AttributionKind::ConfidenceRisk,
                pillar: ReleasePillarId::RoleDeck,
                title: format!("{} weak role cards sit in deck tail", roles.weak_card_count),
                bgg_impact: None,
                metric_evidence: format!(
                    "weakest = {:.1}/100, mean = {:.1}/100 ({} cards)",
                    roles.weakest_card_score100, roles.mean_composite100, roles.total_cards
                ),
                evidence_tier: EvidenceTier::EmpiricalModel,
                route: "/roles/cards".to_owned(),
            });
        }
    }
    if let Some(solo) = &input.solo {
        if let Some(rival_share) = solo.rival_beat_target_share
            && rival_share < 0.25
        {
            gaps.push(GapAttributionItem {
                id: "solo_thematic_defeat_gap".to_owned(),
                kind: AttributionKind::ConfidenceRisk,
                pillar: ReleasePillarId::SoloMode,
                title: format!(
                    "Only {:.1}% of solo Expert defeats come from rival winning",
                    rival_share * 100.0
                ),
                bgg_impact: None,
                metric_evidence: format!(
                    "{:.1}% of defeats end via deck exhaustion on `{}`",
                    (1.0 - rival_share) * 100.0,
                    solo.mode_id
                ),
                evidence_tier: EvidenceTier::EmpiricalModel,
                route: "/rules/solo".to_owned(),
            });
        }
        if solo.confirmed_fresh_deals < 128 {
            gaps.push(GapAttributionItem {
                id: "solo_unconfirmed_winners_curse".to_owned(),
                kind: AttributionKind::ConfidenceRisk,
                pillar: ReleasePillarId::SoloMode,
                title: "Solo candidate lacks fresh-deal confirmation".to_owned(),
                bgg_impact: None,
                metric_evidence: format!(
                    "{} fresh confirm deals (< 128 minimum); screening Winner's Curse risk",
                    solo.confirmed_fresh_deals
                ),
                evidence_tier: EvidenceTier::EmpiricalModel,
                route: "/rules/solo".to_owned(),
            });
        }
        if solo.solo_not_rec_pct > 25.0 {
            gaps.push(GapAttributionItem {
                id: "solo_poll_not_rec".to_owned(),
                kind: AttributionKind::ConfidenceRisk,
                pillar: ReleasePillarId::SoloMode,
                title: "Elevated 1P 'Not Recommended' poll share".to_owned(),
                bgg_impact: None,
                metric_evidence: format!(
                    "solo_not_rec_pct = {:.1}% (> 25.0%)",
                    solo.solo_not_rec_pct
                ),
                evidence_tier: EvidenceTier::ModeledAssumption,
                route: "/rules/solo".to_owned(),
            });
        }
    }

    // Physical release & playtest gates
    if let Some(craft) = &input.craft {
        if !craft.release_gates.all_verified() {
            gaps.push(GapAttributionItem {
                id: "craft_unclosed_release_gates".to_owned(),
                kind: AttributionKind::ReleaseGate,
                pillar: ReleasePillarId::VisualPrintCraft,
                title: format!(
                    "{} physical release proofs remain open",
                    craft.release_gates.open_count()
                ),
                bgg_impact: None,
                metric_evidence: format!(
                    "print_proof={}, rulebook={}, box_art={}",
                    craft.release_gates.print_proof_verified,
                    craft.release_gates.rulebook_verified,
                    craft.release_gates.box_art_verified
                ),
                evidence_tier: EvidenceTier::EmpiricalModel,
                route: "/style/icons".to_owned(),
            });
        }
        if craft.human_playtest_games_completed < cfg.human_playtest_target_games {
            gaps.push(GapAttributionItem {
                id: "human_playtest_gap".to_owned(),
                kind: AttributionKind::ReleaseGate,
                pillar: ReleasePillarId::MultiRules,
                title: "Human playtest sample below pre-lock target".to_owned(),
                bgg_impact: None,
                metric_evidence: format!(
                    "{} / {} target games logged",
                    craft.human_playtest_games_completed, cfg.human_playtest_target_games
                ),
                evidence_tier: EvidenceTier::EmpiricalModel,
                route: "/rules".to_owned(),
            });
        }
    }

    gaps.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| {
                b.bgg_impact
                    .unwrap_or(0.0)
                    .total_cmp(&a.bgg_impact.unwrap_or(0.0))
            })
            .then_with(|| a.id.cmp(&b.id))
    });
    gaps
}

pub(super) fn build_opportunities(
    input: &ReleaseConvergenceInput,
    cfg: &ReleaseConvergenceConfig,
) -> Vec<OpportunityLever> {
    let mut opps = Vec::new();

    if input.multi.cqr_bgg < cfg.release_target_bgg {
        let gap = cfg.release_target_bgg - input.multi.cqr_bgg;
        opps.push(OpportunityLever {
            id: "tune_mp_rules_frontier".to_owned(),
            kind: AttributionKind::DirectBoxBgg,
            pillar: ReleasePillarId::MultiRules,
            title: "Close 2P–5P rules gap to release target".to_owned(),
            bgg_upside: Some(round4(gap)),
            upside_metric_label: format!("+{gap:.2} BGG to reach {:.2}", cfg.release_target_bgg),
            effort: EffortLevel::Medium,
            evidence_tier: EvidenceTier::EmpiricalModel,
            rationale:
                "Ruleset changes move the primary CQR v3 empirical term across all 2P–5P buyers."
                    .to_owned(),
            route: "/rules".to_owned(),
        });
    }

    if let Some(craft) = &input.craft {
        let (neg_pen, defects) = compute_craft_penalty_bgg(craft, cfg);
        let recoverable = (-neg_pen).max(0.0);
        if recoverable > 1e-6 {
            let has_normal_issue =
                craft.normal_indistinguishable_pairs > 0 || craft.min_wcag_contrast < 7.0;
            let title = if has_normal_issue {
                "Restore normal-vision color separation & WCAG ink contrast"
            } else if craft.hard_clipped_roles.unwrap_or(0) > 0 {
                "Fix hard-clipped role border wrap & evaluate non-destructive cues"
            } else {
                "Evaluate non-destructive accessibility cues or digital assist"
            };
            let rationale = if has_normal_issue {
                format!(
                    "Majority-vision issues impact {:.1}% of buyers directly and outweigh minority CVD adjustments.",
                    cfg.vision_cohort.normal_vision_share * 100.0
                )
            } else {
                format!(
                    "{} defect(s) remain under buyer-cohort weighting; prefer non-destructive cues, clean line breaks, or digital assist — preserve normal-vision palette vibrancy.",
                    defects.len()
                )
            };
            opps.push(OpportunityLever {
                id: "close_craft_ergonomic_defects".to_owned(),
                kind: AttributionKind::DirectBoxBgg,
                pillar: ReleasePillarId::VisualPrintCraft,
                title: title.to_owned(),
                bgg_upside: Some(round4(recoverable)),
                upside_metric_label: format!("recover +{recoverable:.3} BGG modeled drag"),
                effort: EffortLevel::Low,
                evidence_tier: EvidenceTier::ModeledAssumption,
                rationale,
                route: "/style/icons".to_owned(),
            });
        }
    }

    if let Some(roles) = &input.roles {
        let (cur_delta, trust, _, has_obj) = compute_role_delta_bgg(roles, cfg);
        if roles
            .human_model_pairwise_concordance_pct
            .is_none_or(|c| c < cfg.concordance_full_trust_pct)
        {
            let label = roles.human_model_pairwise_concordance_pct.map_or_else(
                || {
                    format!(
                        "concordance unmeasured -> {:.0}%+",
                        cfg.concordance_full_trust_pct
                    )
                },
                |c| {
                    format!(
                        "concordance {c:.1}% -> {:.0}%+",
                        cfg.concordance_full_trust_pct
                    )
                },
            );
            opps.push(OpportunityLever {
                id: "recalibrate_role_jury_loco".to_owned(),
                kind: AttributionKind::ConfidenceRisk,
                pillar: ReleasePillarId::RoleDeck,
                title: "Recalibrate 5-model role jury via 2-human LOCO refit".to_owned(),
                bgg_upside: None,
                upside_metric_label: label,
                effort: EffortLevel::Medium,
                evidence_tier: EvidenceTier::EmpiricalModel,
                rationale: "Moves judge trust above random chance (50%) on the 120-role calibration pool so deck optimization tracks human taste."
                    .to_owned(),
                route: "/roles/rater".to_owned(),
            });
        }
        if has_obj && trust > 0.0 && cur_delta < cfg.max_role_delta_bgg {
            let mut improved = roles.clone();
            improved.deck_objective_100 =
                Some(roles.deck_objective_100.unwrap_or(0.0) + cfg.external_deck_sd * 0.5);
            let (next_delta, _, _, _) = compute_role_delta_bgg(&improved, cfg);
            let upside = (next_delta - cur_delta).max(0.0);
            if upside > 1e-6 {
                opps.push(OpportunityLever {
                    id: "lift_deck_objective_half_sd".to_owned(),
                    kind: AttributionKind::DirectBoxBgg,
                    pillar: ReleasePillarId::RoleDeck,
                    title: "Lift calibrated deck objective by +0.5 SD".to_owned(),
                    bgg_upside: Some(round4(upside)),
                    upside_metric_label: format!("+{upside:.3} BGG (modeled, capped)"),
                    effort: EffortLevel::Medium,
                    evidence_tier: EvidenceTier::ModeledAssumption,
                    rationale: "External 20-deck backtest estimates +0.1895 BGG per SD of deckObjective100 (partial r = +0.4355)."
                        .to_owned(),
                    route: "/roles/health".to_owned(),
                });
            }
        }
    }

    if let Some(solo) = &input.solo
        && (solo.confirmed_fresh_deals < 128
            || solo.rival_beat_target_share.is_some_and(|r| r < 0.25))
    {
        opps.push(OpportunityLever {
            id: "confirm_and_sharpen_solo_modes".to_owned(),
            kind: AttributionKind::ConfidenceRisk,
            pillar: ReleasePillarId::SoloMode,
            title: "Run multi-wave solo tuning + fresh-deal confirmation".to_owned(),
            bgg_upside: None,
            upside_metric_label: "eliminate Winner's Curse & deck-out skew".to_owned(),
            effort: EffortLevel::High,
            evidence_tier: EvidenceTier::EmpiricalModel,
            rationale: "Confirms true solo win/defeat balance before locking 1P mode count."
                .to_owned(),
            route: "/rules/solo".to_owned(),
        });
    }

    opps.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| {
                b.bgg_upside
                    .unwrap_or(0.0)
                    .total_cmp(&a.bgg_upside.unwrap_or(0.0))
            })
            .then_with(|| a.effort.cmp(&b.effort))
            .then_with(|| a.id.cmp(&b.id))
    });
    opps
}
