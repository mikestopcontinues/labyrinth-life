use lablife_audience::{
    EvidenceTier, MultiRulesConvergenceInput, PhysicalReleaseGates, ReleaseConvergenceConfig,
    ReleaseConvergenceInput, ReleasePillarId, RoleDeckConvergenceInput, SoloConvergenceInput,
    VisualCraftConvergenceInput, try_compute_release_convergence,
};
use std::collections::BTreeMap;

fn studio_snapshot_input() -> ReleaseConvergenceInput {
    let mut pc = BTreeMap::new();
    pc.insert(2, 7.22);
    pc.insert(3, 7.41);
    pc.insert(4, 7.36);
    pc.insert(5, 7.29);

    let mut seg = BTreeMap::new();
    seg.insert("C1_tacticians".to_owned(), 7.62);
    seg.insert("C2_mischief".to_owned(), 7.48);
    seg.insert("C5_euro_purists".to_owned(), 6.81);

    ReleaseConvergenceInput {
        multi: MultiRulesConvergenceInput {
            label: "candidate-opt".to_owned(),
            cqr_bgg: 7.361,
            cqr80: Some([6.916, 7.708]),
            cqr90: Some([6.696, 7.800]),
            player_count_bgg: pc,
            buyer_segment_bgg: seg,
            cv_rmse_bgg: 0.3867,
            top_tail_bias_bgg: -0.3861,
            measured_games_on_selected: 1200,
            is_surrogate_estimate: false,
        },
        solo: Some(SoloConvergenceInput {
            mode_id: "shadow-4".to_owned(),
            archetype: "shadow-hunt".to_owned(),
            solo_bgg: 7.6547,
            solo_not_rec_pct: 14.0,
            solo_voter_share: 0.22,
            pair_second_mode_id: Some("auditor-spotlight".to_owned()),
            pair_effective_bgg: Some(7.72),
            pair_rules_overhead_bgg: 0.06,
            rival_beat_target_share: Some(0.055),
            confirmed_fresh_deals: 192,
        }),
        roles: Some(RoleDeckConvergenceInput {
            total_cards: 120,
            mean_composite100: 67.35,
            weak_card_count: 23,
            weakest_card_score100: 18.9,
            human_model_pairwise_concordance_pct: Some(42.78),
            human_ratings_count: 240,
            human_mean_rating_1_to_5: Some(2.60),
            human_ppi_se: Some(0.11),
            deck_objective_100: None,
            baseline_composite100: 67.35,
        }),
        craft: Some(VisualCraftConvergenceInput {
            geometry_locked: true,
            geometry_composite100: Some(72.52),
            icon_count: 16,
            min_wcag_contrast: 11.17,
            max_pairwise_rotational_iou: 0.7195,
            pairs_above_iou_060: 5,
            max_cvd_pair_rotational_iou: 0.5708,
            roles_with_4plus_lines: 34,
            lines_exceeding_safe_chord: 26,
            power_blurb_below_snellen_20_20: true,
            deuteranopia_indistinguishable_pairs: 15,
            protanopia_indistinguishable_pairs: 10,
            normal_indistinguishable_pairs: 0,
            table_rg_cvd_incidence_pct: 26.61,
            release_gates: PhysicalReleaseGates::default(),
            human_playtest_games_completed: 2,
        }),
    }
}

#[test]
fn release_convergence_reports_provenance_gaps_and_opportunities_on_studio_state() {
    let cfg = ReleaseConvergenceConfig::default();
    let input = studio_snapshot_input();
    let rep = try_compute_release_convergence(&input, &cfg).expect("report");

    assert!(rep.expected_box_bgg.is_finite());
    assert!(rep.uncertainty_ci90[0] < rep.uncertainty_ci80[0]);
    assert!(rep.uncertainty_ci80[0] < rep.expected_box_bgg);
    assert!(rep.expected_box_bgg < rep.uncertainty_ci80[1]);
    assert!(rep.uncertainty_ci80[1] < rep.uncertainty_ci90[1]);
    assert_eq!(rep.pillars.len(), 4);
    assert!(rep.empirical_contribution_count >= 1);
    assert!(rep.modeled_contribution_count >= 2);
    assert_ne!(rep.assumptions_summary.len(), 0);

    // Gaps are sorted descending by severity_bgg and catch real audited leaks
    for pair in rep.gaps.windows(2) {
        assert!(pair[0].severity_bgg >= pair[1].severity_bgg);
    }
    assert!(rep.gaps.iter().any(|g| g.id == "mp_weakest_player_count"));
    assert!(rep.gaps.iter().any(|g| g.id == "solo_thematic_defeat_gap"));
    assert!(
        rep.gaps
            .iter()
            .any(|g| g.id == "role_human_model_concordance")
    );
    assert!(
        rep.gaps
            .iter()
            .any(|g| g.id == "craft_unclosed_release_gates")
    );

    // Opportunities are sorted descending by upside
    for pair in rep.opportunities.windows(2) {
        assert!(pair[0].estimated_upside_bgg >= pair[1].estimated_upside_bgg);
    }
    assert!(
        rep.opportunities
            .iter()
            .any(|o| o.id == "recalibrate_role_jury_loco")
    );
    assert!(
        rep.opportunities
            .iter()
            .any(|o| o.pillar == ReleasePillarId::VisualPrintCraft)
    );
    assert!(
        rep.contributions
            .iter()
            .any(|c| c.evidence_tier == EvidenceTier::EmpiricalModel)
    );
}

#[test]
fn release_convergence_is_monotone_across_all_four_pillars() {
    let cfg = ReleaseConvergenceConfig::default();
    let base = studio_snapshot_input();
    let r_base = try_compute_release_convergence(&base, &cfg).expect("base");

    let mut better_mp = base.clone();
    better_mp.multi.cqr_bgg += 0.25;
    let r_mp = try_compute_release_convergence(&better_mp, &cfg).expect("better mp");
    assert!(r_mp.expected_box_bgg > r_base.expected_box_bgg);

    let mut better_solo = base.clone();
    if let Some(s) = better_solo.solo.as_mut() {
        s.solo_bgg = 8.10;
        s.pair_effective_bgg = Some(8.15);
    }
    let r_solo = try_compute_release_convergence(&better_solo, &cfg).expect("better solo");
    assert!(r_solo.expected_box_bgg > r_base.expected_box_bgg);

    let mut better_roles = base.clone();
    if let Some(r) = better_roles.roles.as_mut() {
        r.mean_composite100 = 78.0;
        r.human_model_pairwise_concordance_pct = Some(62.0);
    }
    let r_roles = try_compute_release_convergence(&better_roles, &cfg).expect("better roles");
    assert!(r_roles.expected_box_bgg > r_base.expected_box_bgg);

    let mut worse_roles = base.clone();
    if let Some(r) = worse_roles.roles.as_mut() {
        r.mean_composite100 = 55.0;
        r.human_model_pairwise_concordance_pct = Some(62.0);
    }
    let r_worse_roles = try_compute_release_convergence(&worse_roles, &cfg).expect("worse roles");
    assert!(r_worse_roles.expected_box_bgg < r_base.expected_box_bgg);

    let mut clean_craft = base.clone();
    if let Some(c) = clean_craft.craft.as_mut() {
        c.pairs_above_iou_060 = 0;
        c.lines_exceeding_safe_chord = 0;
        c.power_blurb_below_snellen_20_20 = false;
        c.deuteranopia_indistinguishable_pairs = 0;
        c.protanopia_indistinguishable_pairs = 0;
        c.release_gates = PhysicalReleaseGates {
            print_proof_verified: true,
            rulebook_verified: true,
            box_art_verified: true,
        };
        c.human_playtest_games_completed = 25;
    }
    let r_craft = try_compute_release_convergence(&clean_craft, &cfg).expect("clean craft");
    assert!(r_craft.expected_box_bgg > r_base.expected_box_bgg);
    assert_eq!(
        r_craft
            .pillars
            .iter()
            .find(|p| p.pillar == ReleasePillarId::VisualPrintCraft)
            .and_then(|p| p.current_value),
        Some(100.0)
    );
}

#[test]
fn release_convergence_handles_partial_optional_pillars_and_rejects_invalid_inputs() {
    let cfg = ReleaseConvergenceConfig::default();
    let minimal = ReleaseConvergenceInput {
        multi: MultiRulesConvergenceInput {
            label: "mp-only".to_owned(),
            cqr_bgg: 7.10,
            cqr80: None,
            cqr90: None,
            player_count_bgg: BTreeMap::new(),
            buyer_segment_bgg: BTreeMap::new(),
            cv_rmse_bgg: 0.3867,
            top_tail_bias_bgg: -0.3861,
            measured_games_on_selected: 0,
            is_surrogate_estimate: true,
        },
        solo: None,
        roles: None,
        craft: None,
    };
    let rep = try_compute_release_convergence(&minimal, &cfg).expect("minimal");
    assert!(rep.expected_box_bgg.is_finite());
    assert!((rep.expected_box_bgg - 7.10).abs() < 1e-6);
    assert_eq!(rep.pillars.iter().filter(|p| !p.available).count(), 3);

    // Invalid inputs rejected loudly
    let mut bad_nan = minimal.clone();
    bad_nan.multi.cqr_bgg = f64::NAN;
    assert!(try_compute_release_convergence(&bad_nan, &cfg).is_err());

    let mut bad_ci = minimal.clone();
    bad_ci.multi.cqr80 = Some([7.8, 7.1]);
    assert!(try_compute_release_convergence(&bad_ci, &cfg).is_err());

    let mut bad_p = minimal;
    bad_p.multi.player_count_bgg.insert(9, 7.0);
    assert!(try_compute_release_convergence(&bad_p, &cfg).is_err());

    let mut bad_share = studio_snapshot_input();
    if let Some(s) = bad_share.solo.as_mut() {
        s.solo_voter_share = 1.5;
    }
    assert!(try_compute_release_convergence(&bad_share, &cfg).is_err());
}
