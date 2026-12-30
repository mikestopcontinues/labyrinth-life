use lablife_audience::{
    AttributionKind, EXTERNAL_DECK_OBJECTIVE_MEAN, EvidenceTier, MultiRulesConvergenceInput,
    PhysicalReleaseGates, ReleaseConvergenceConfig, ReleaseConvergenceInput, ReleasePillarId,
    RoleDeckConvergenceInput, SoloConvergenceInput, VisualCraftConvergenceInput,
    try_compute_release_convergence,
};
use std::collections::{BTreeMap, HashSet};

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
            pair_raw_envelope_bgg: Some(7.78),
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
            deck_objective_100: Some(39.04), // +1 SD above 13.91 external mean
            baseline_deck_objective_100: Some(EXTERNAL_DECK_OBJECTIVE_MEAN),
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
fn provenance_attribution_kinds_and_unique_craft_ids_are_exact() {
    let cfg = ReleaseConvergenceConfig::default();
    let input = studio_snapshot_input();
    let rep = try_compute_release_convergence(&input, &cfg).expect("report");

    assert!(rep.expected_box_bgg.is_finite());
    assert!(rep.uncertainty_ci90[0] < rep.uncertainty_ci80[0]);
    assert!(rep.uncertainty_ci80[0] < rep.expected_box_bgg);
    assert!(rep.expected_box_bgg < rep.uncertainty_ci80[1]);
    assert!(rep.uncertainty_ci80[1] < rep.uncertainty_ci90[1]);

    // HIGH-3: Only MultiRules has EmpiricalModel BGG conversion tier
    for p in &rep.pillars {
        let expected_bgg_tier = if p.pillar == ReleasePillarId::MultiRules {
            EvidenceTier::EmpiricalModel
        } else {
            EvidenceTier::ModeledAssumption
        };
        assert_eq!(p.bgg_evidence_tier, expected_bgg_tier);
    }

    // HIGH-2: Exact counterfactual sum for apportioned craft defect drags
    let craft_contrib = rep
        .contributions
        .iter()
        .find(|c| c.pillar == ReleasePillarId::VisualPrintCraft)
        .expect("craft contribution");
    let craft_gaps: Vec<_> = rep
        .gaps
        .iter()
        .filter(|g| {
            g.pillar == ReleasePillarId::VisualPrintCraft && g.kind == AttributionKind::DirectBoxBgg
        })
        .collect();
    let unique_craft_ids: HashSet<_> = craft_gaps.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(
        unique_craft_ids.len(),
        craft_gaps.len(),
        "craft gap IDs must be unique"
    );
    let craft_gap_sum: f64 = craft_gaps.iter().filter_map(|g| g.bgg_impact).sum();
    assert!(
        (craft_gap_sum - (-craft_contrib.delta_bgg)).abs() < 1e-3,
        "apportioned craft gaps ({craft_gap_sum:.4}) must equal -craft_contrib ({:.4})",
        -craft_contrib.delta_bgg
    );

    // Only DirectBoxBgg carries bgg_impact / bgg_upside
    for g in &rep.gaps {
        assert_eq!(
            g.bgg_impact.is_some(),
            g.kind == AttributionKind::DirectBoxBgg
        );
    }
    for o in &rep.opportunities {
        assert_eq!(
            o.bgg_upside.is_some(),
            o.kind == AttributionKind::DirectBoxBgg
        );
    }
    assert!(rep.gaps.iter().any(|g| g.id == "role_concordance_low"));
    assert!(rep.gaps.iter().any(|g| g.id == "mp_weakest_player_count"));
    assert!(rep.gaps.iter().any(|g| g.id == "solo_thematic_defeat_gap"));
    assert!(
        rep.gaps
            .iter()
            .any(|g| g.id == "craft_unclosed_release_gates")
    );
    assert_ne!(rep.assumptions_summary.len(), 0);
}

#[test]
fn concordance_trust_curve_and_deck_objective_scale_are_strictly_honest() {
    let cfg = ReleaseConvergenceConfig::default();
    let mut input = studio_snapshot_input();

    // 0%, 42.78%, 50%, and None all yield exactly 0.0 role BGG delta (<= chance => zero trust)
    for conc in [Some(0.0), Some(42.78), Some(50.0), None] {
        if let Some(r) = input.roles.as_mut() {
            r.human_model_pairwise_concordance_pct = conc;
        }
        let rep = try_compute_release_convergence(&input, &cfg).expect("rep");
        let role_contrib = rep
            .contributions
            .iter()
            .find(|c| c.pillar == ReleasePillarId::RoleDeck)
            .expect("role contrib");
        assert_eq!(
            role_contrib.delta_bgg, 0.0,
            "expected 0 trust at conc={conc:?}"
        );
        assert!(
            rep.gaps
                .iter()
                .any(|g| g.id == "role_concordance_low" || g.id == "role_concordance_missing")
        );
    }

    // At 60% concordance (halfway from 50% to 70% full trust) and +1 SD deckObjective100 => ~0.5 * 0.1895
    if let Some(r) = input.roles.as_mut() {
        r.human_model_pairwise_concordance_pct = Some(60.0);
    }
    let rep_60 = try_compute_release_convergence(&input, &cfg).expect("60%");
    let d_60 = rep_60
        .contributions
        .iter()
        .find(|c| c.pillar == ReleasePillarId::RoleDeck)
        .expect("role 60")
        .delta_bgg;
    assert!((d_60 - 0.5 * 0.1895).abs() < 1e-3, "got {d_60}");

    // At 100% concordance => full +0.1895
    if let Some(r) = input.roles.as_mut() {
        r.human_model_pairwise_concordance_pct = Some(100.0);
    }
    let rep_100 = try_compute_release_convergence(&input, &cfg).expect("100%");
    let d_100 = rep_100
        .contributions
        .iter()
        .find(|c| c.pillar == ReleasePillarId::RoleDeck)
        .expect("role 100")
        .delta_bgg;
    assert!((d_100 - 0.1895).abs() < 1e-3, "got {d_100}");

    // HIGH-4: Changing Set-Fit mean_composite100 NEVER changes role delta when deckObjective100 is None
    if let Some(r) = input.roles.as_mut() {
        r.deck_objective_100 = None;
        r.mean_composite100 = 99.0;
    }
    let rep_no_obj = try_compute_release_convergence(&input, &cfg).expect("no obj");
    let d_no_obj = rep_no_obj
        .contributions
        .iter()
        .find(|c| c.pillar == ReleasePillarId::RoleDeck)
        .expect("no obj contrib")
        .delta_bgg;
    assert_eq!(d_no_obj, 0.0);
}

#[test]
fn pair_overhead_monotonicity_and_strict_validation_guards() {
    let cfg = ReleaseConvergenceConfig::default();
    let base = studio_snapshot_input();
    let r_base = try_compute_release_convergence(&base, &cfg).expect("base");

    // Increasing pair_rules_overhead_bgg lowers effective solo contribution
    let mut higher_oh = base.clone();
    if let Some(s) = higher_oh.solo.as_mut() {
        s.pair_rules_overhead_bgg = 0.25; // 7.78 - 0.25 = 7.53 < single 7.6547 => falls back to single
    }
    let r_oh = try_compute_release_convergence(&higher_oh, &cfg).expect("higher oh");
    assert!(r_oh.expected_box_bgg < r_base.expected_box_bgg);

    // Cleaning craft defects reaches 100% readiness and zero drag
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
    let r_clean = try_compute_release_convergence(&clean_craft, &cfg).expect("clean craft");
    assert!(r_clean.expected_box_bgg > r_base.expected_box_bgg);
    assert_eq!(
        r_clean
            .pillars
            .iter()
            .find(|p| p.pillar == ReleasePillarId::VisualPrintCraft)
            .and_then(|p| p.current_value),
        Some(100.0)
    );

    // Validation rejections: NaN, Inf, unnested CIs, voter share > 0.45, pct > 100
    let mut bad_inf = base.clone();
    bad_inf.multi.cqr_bgg = f64::INFINITY;
    assert!(try_compute_release_convergence(&bad_inf, &cfg).is_err());

    let mut bad_center = base.clone();
    bad_center.multi.cqr80 = Some([7.40, 7.80]); // excludes 7.361
    assert!(try_compute_release_convergence(&bad_center, &cfg).is_err());

    let mut bad_nest = base.clone();
    bad_nest.multi.cqr90 = Some([7.00, 7.75]); // narrower than cqr80 [6.916, 7.708]
    assert!(try_compute_release_convergence(&bad_nest, &cfg).is_err());

    let mut bad_share = base.clone();
    if let Some(s) = bad_share.solo.as_mut() {
        s.solo_voter_share = 0.50; // exceeds MAX_SOLO_VOTER_SHARE (0.45)
    }
    assert!(try_compute_release_convergence(&bad_share, &cfg).is_err());

    let mut bad_not_rec = base.clone();
    if let Some(s) = bad_not_rec.solo.as_mut() {
        s.solo_not_rec_pct = 101.0;
    }
    assert!(try_compute_release_convergence(&bad_not_rec, &cfg).is_err());

    let mut bad_conc = base.clone();
    if let Some(r) = bad_conc.roles.as_mut() {
        r.human_model_pairwise_concordance_pct = Some(105.0);
    }
    assert!(try_compute_release_convergence(&bad_conc, &cfg).is_err());

    let mut bad_cvd = base;
    if let Some(c) = bad_cvd.craft.as_mut() {
        c.table_rg_cvd_incidence_pct = -1.0;
    }
    assert!(try_compute_release_convergence(&bad_cvd, &cfg).is_err());
}
