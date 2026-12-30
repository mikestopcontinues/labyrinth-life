//! Ranked gap attribution ("where we are losing the most") and actionable opportunity levers
//! ("best opportunity to improve") for [`super::release_convergence::ReleaseConvergenceReport`].

use super::cqr::round4;
use super::release_convergence::{
    EffortLevel, EvidenceTier, GapAttributionItem, OpportunityLever, ReleaseConvergenceConfig,
    ReleaseConvergenceInput, ReleasePillarId, compute_craft_penalty_bgg,
};

pub(super) fn build_gaps(
    input: &ReleaseConvergenceInput,
    cfg: &ReleaseConvergenceConfig,
) -> Vec<GapAttributionItem> {
    let mut gaps = Vec::new();

    if let Some((&weak_p, &weak_bgg)) = input
        .multi
        .player_count_bgg
        .iter()
        .min_by(|a, b| a.1.total_cmp(b.1))
    {
        let drop = (input.multi.cqr_bgg - weak_bgg).max(0.0);
        if drop > 0.02 {
            gaps.push(GapAttributionItem {
                id: "mp_weakest_player_count".to_owned(),
                pillar: ReleasePillarId::MultiRules,
                title: format!("{weak_p}P lags the 2P–5P box mean"),
                severity_bgg: round4(drop),
                metric_evidence: format!(
                    "{weak_p}P = {weak_bgg:.3} vs box mean {:.3} ({drop:+.3} pts)",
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
        let drop = (input.multi.cqr_bgg - seg_bgg).max(0.0);
        if drop > 0.05 {
            gaps.push(GapAttributionItem {
                id: "mp_weakest_buyer_segment".to_owned(),
                pillar: ReleasePillarId::MultiRules,
                title: format!("Buyer segment `{seg}` drags below box mean"),
                severity_bgg: round4(drop * 0.65),
                metric_evidence: format!(
                    "{seg} = {seg_bgg:.3} vs box mean {:.3}",
                    input.multi.cqr_bgg
                ),
                evidence_tier: EvidenceTier::EmpiricalModel,
                route: "/rules".to_owned(),
            });
        }
    }

    if let Some(solo) = &input.solo {
        if let Some(rival_share) = solo.rival_beat_target_share
            && rival_share < 0.25
        {
            gaps.push(GapAttributionItem {
                id: "solo_thematic_defeat_gap".to_owned(),
                pillar: ReleasePillarId::SoloMode,
                title: format!(
                    "Only {:.1}% of solo Expert defeats come from rival winning",
                    rival_share * 100.0
                ),
                severity_bgg: round4(0.12 * (1.0 - rival_share / 0.25).clamp(0.0, 1.0)),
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
                pillar: ReleasePillarId::SoloMode,
                title: "Solo candidate lacks fresh-deal confirmation".to_owned(),
                severity_bgg: 0.08,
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
                pillar: ReleasePillarId::SoloMode,
                title: "Elevated 1P 'Not Recommended' poll share".to_owned(),
                severity_bgg: round4((solo.solo_not_rec_pct - 25.0) * 0.004),
                metric_evidence: format!("solo_not_rec_pct = {:.1}%", solo.solo_not_rec_pct),
                evidence_tier: EvidenceTier::ModeledAssumption,
                route: "/rules/solo".to_owned(),
            });
        }
    }

    if let Some(roles) = &input.roles {
        if let Some(conc) = roles.human_model_pairwise_concordance_pct
            && conc < cfg.concordance_full_trust_pct
        {
            let sev = ((cfg.concordance_full_trust_pct - conc) * 0.005).min(0.20);
            gaps.push(GapAttributionItem {
                id: "role_human_model_concordance".to_owned(),
                pillar: ReleasePillarId::RoleDeck,
                title: "AI role jury disagrees with human ratings".to_owned(),
                severity_bgg: round4(sev),
                metric_evidence: format!(
                    "{conc:.2}% human-model pairwise concordance across {} ratings",
                    roles.human_ratings_count
                ),
                evidence_tier: EvidenceTier::EmpiricalModel,
                route: "/roles/rater".to_owned(),
            });
        }
        if roles.weak_card_count > 0 {
            let sev = (roles.weak_card_count as f64 * 0.0045).min(0.16);
            gaps.push(GapAttributionItem {
                id: "role_weak_tail_cards".to_owned(),
                pillar: ReleasePillarId::RoleDeck,
                title: format!("{} weak role cards drag deck tail", roles.weak_card_count),
                severity_bgg: round4(sev),
                metric_evidence: format!(
                    "weakest = {:.1}/100, mean = {:.1}/100 ({} cards)",
                    roles.weakest_card_score100, roles.mean_composite100, roles.total_cards
                ),
                evidence_tier: EvidenceTier::EmpiricalModel,
                route: "/roles".to_owned(),
            });
        }
    }

    if let Some(craft) = &input.craft {
        let (_, parts) = compute_craft_penalty_bgg(craft, cfg);
        for (reason, pen) in parts {
            gaps.push(GapAttributionItem {
                id: "craft_audit_defect".to_owned(),
                pillar: ReleasePillarId::VisualPrintCraft,
                title: reason,
                severity_bgg: round4(pen),
                metric_evidence: "Audited physical/visual defect".to_owned(),
                evidence_tier: EvidenceTier::ModeledAssumption,
                route: "/style/icons".to_owned(),
            });
        }
        if !craft.release_gates.all_verified() {
            gaps.push(GapAttributionItem {
                id: "craft_unclosed_release_gates".to_owned(),
                pillar: ReleasePillarId::VisualPrintCraft,
                title: "Physical release proofs remain open".to_owned(),
                severity_bgg: 0.04,
                metric_evidence: format!(
                    "print_proof={}, rulebook={}, box_art={}",
                    craft.release_gates.print_proof_verified,
                    craft.release_gates.rulebook_verified,
                    craft.release_gates.box_art_verified
                ),
                evidence_tier: EvidenceTier::ModeledAssumption,
                route: "/style/icons".to_owned(),
            });
        }
        if craft.human_playtest_games_completed < cfg.human_playtest_target_games {
            gaps.push(GapAttributionItem {
                id: "human_playtest_gap".to_owned(),
                pillar: ReleasePillarId::MultiRules,
                title: "Human playtest sample below pre-lock target".to_owned(),
                severity_bgg: 0.06,
                metric_evidence: format!(
                    "{} / {} target games logged",
                    craft.human_playtest_games_completed, cfg.human_playtest_target_games
                ),
                evidence_tier: EvidenceTier::ModeledAssumption,
                route: "/rules".to_owned(),
            });
        }
    }

    gaps.sort_by(|a, b| {
        b.severity_bgg
            .total_cmp(&a.severity_bgg)
            .then_with(|| a.id.cmp(&b.id))
            .then_with(|| a.title.cmp(&b.title))
    });
    gaps
}

pub(super) fn build_opportunities(
    input: &ReleaseConvergenceInput,
    cfg: &ReleaseConvergenceConfig,
) -> Vec<OpportunityLever> {
    let mut opps = Vec::new();

    let mp_gap = (cfg.release_target_bgg - input.multi.cqr_bgg).max(0.0);
    if mp_gap > 0.05 {
        opps.push(OpportunityLever {
            id: "tune_mp_rules_frontier".to_owned(),
            pillar: ReleasePillarId::MultiRules,
            title: "Push 2P–5P rules frontier toward target BGG".to_owned(),
            estimated_upside_bgg: round4((mp_gap * 0.55).min(0.45)),
            upside_metric_label: format!("up to +{:.2} BGG", (mp_gap * 0.55).min(0.45)),
            effort: EffortLevel::Medium,
            evidence_tier: EvidenceTier::EmpiricalModel,
            rationale:
                "Ruleset changes move the largest empirical term in CQR v3 across all 2P–5P buyers."
                    .to_owned(),
            route: "/rules".to_owned(),
        });
    }

    if let Some(roles) = &input.roles {
        if roles
            .human_model_pairwise_concordance_pct
            .is_some_and(|c| c < cfg.concordance_full_trust_pct)
        {
            opps.push(OpportunityLever {
                id: "recalibrate_role_jury_loco".to_owned(),
                pillar: ReleasePillarId::RoleDeck,
                title: "Recalibrate 5-model role jury via 2-human LOCO refit".to_owned(),
                estimated_upside_bgg: 0.14,
                upside_metric_label: "concordance 42.8% -> 60%+".to_owned(),
                effort: EffortLevel::Medium,
                evidence_tier: EvidenceTier::EmpiricalModel,
                rationale: "Unlocks trustworthy deck optimization on the real 120-card calibration pool instead of chasing miscalibrated wit."
                    .to_owned(),
                route: "/roles/rater".to_owned(),
            });
        }
        if roles.weak_card_count > 0 {
            let role_up = (roles.weak_card_count as f64 * 0.0045).min(0.15);
            opps.push(OpportunityLever {
                id: "replace_bottom_tail_roles".to_owned(),
                pillar: ReleasePillarId::RoleDeck,
                title: format!("Replace bottom {} weak role cards", roles.weak_card_count),
                estimated_upside_bgg: round4(role_up),
                upside_metric_label: format!("+{role_up:.2} BGG (capped)"),
                effort: EffortLevel::Medium,
                evidence_tier: EvidenceTier::ModeledAssumption,
                rationale: "External 20-deck backtest confirms calibrated deck quality lifts mechanics-residualized BGG (r = +0.436)."
                    .to_owned(),
                route: "/roles".to_owned(),
            });
        }
    }

    if let Some(solo) = &input.solo {
        let solo_room = (7.90 - solo.solo_bgg).max(0.0);
        if solo_room > 0.05 {
            let up = (solo.solo_voter_share * solo_room * 0.65).min(0.14);
            opps.push(OpportunityLever {
                id: "sharpen_solo_modes_and_confirm".to_owned(),
                pillar: ReleasePillarId::SoloMode,
                title: "Run multi-wave solo tuning + fresh-deal confirmation".to_owned(),
                estimated_upside_bgg: round4(up),
                upside_metric_label: format!("+{up:.2} box BGG"),
                effort: EffortLevel::High,
                evidence_tier: EvidenceTier::ModeledAssumption,
                rationale: "Eliminates deck-exhaustion defeat skew and Winner's Curse before locking 1P mode count."
                    .to_owned(),
                route: "/rules/solo".to_owned(),
            });
        }
    }

    if let Some(craft) = &input.craft {
        let (neg_pen, _) = compute_craft_penalty_bgg(craft, cfg);
        let recoverable = (-neg_pen).max(0.0);
        if recoverable > 0.01 {
            opps.push(OpportunityLever {
                id: "close_cvd_legibility_icon_defects".to_owned(),
                pillar: ReleasePillarId::VisualPrintCraft,
                title: "Fix CVD color pairs, Snellen blurb sizing & tight role wraps".to_owned(),
                estimated_upside_bgg: round4(recoverable),
                upside_metric_label: format!("recover +{recoverable:.2} BGG drag"),
                effort: EffortLevel::Low,
                evidence_tier: EvidenceTier::ModeledAssumption,
                rationale: "26.6% of 4–6P tables include a red-green CVD player; typography & wrap fixes require zero rule changes."
                    .to_owned(),
                route: "/style/icons".to_owned(),
            });
        }
    }

    opps.sort_by(|a, b| {
        b.estimated_upside_bgg
            .total_cmp(&a.estimated_upside_bgg)
            .then_with(|| a.effort.cmp(&b.effort))
            .then_with(|| a.id.cmp(&b.id))
    });
    opps
}
