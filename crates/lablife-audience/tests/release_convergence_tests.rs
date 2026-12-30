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
            hard_clipped_roles: Some(1),
            total_roles_audited: 120,
            power_title_table_arcminutes: 5.3401,
            role_table_arcminutes: 5.2539,
            power_blurb_x_height_mm: 1.2765,
            normal_indistinguishable_pairs: 0,
            mild_rg_cvd_indistinguishable_pairs: 0,
            severe_rg_cvd_indistinguishable_pairs: 15,
            tritanopia_indistinguishable_pairs: 6,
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

    // Cleaning real ergonomic defects reaches 100% readiness and zero drag
    let mut clean_craft = base.clone();
    if let Some(c) = clean_craft.craft.as_mut() {
        c.hard_clipped_roles = Some(0);
        c.severe_rg_cvd_indistinguishable_pairs = 0;
        c.mild_rg_cvd_indistinguishable_pairs = 0;
        c.tritanopia_indistinguishable_pairs = 0;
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

    let mut bad_blurb = base.clone();
    if let Some(c) = bad_blurb.craft.as_mut() {
        c.power_blurb_x_height_mm = -0.5;
    }
    assert!(try_compute_release_convergence(&bad_blurb, &cfg).is_err());

    let mut bad_cohort_cfg = cfg;
    bad_cohort_cfg.vision_cohort.mild_rg_cvd_share = 0.25; // sum > 1.0
    assert!(try_compute_release_convergence(&base, &bad_cohort_cfg).is_err());
}

#[test]
fn population_weighted_vision_protects_normal_majority_and_ignores_pixel_iou() {
    let cfg = ReleaseConvergenceConfig::default();
    let base = studio_snapshot_input();
    let rep_base = try_compute_release_convergence(&base, &cfg).expect("base");
    let base_drag = rep_base
        .contributions
        .iter()
        .find(|c| c.pillar == ReleasePillarId::VisualPrintCraft)
        .expect("craft contrib")
        .delta_bgg;

    // Canonical deck: 15 triple-coded severe R-G pairs (-0.0020) + 1/120 clipped role (-0.0020).
    assert!(
        (-0.006..=-0.002).contains(&base_drag),
        "expected realistic ~-0.004 BGG drag, got {base_drag}"
    );

    // (b) Binary 32x32 pixel IoU has ZERO effect on BGG drag or readiness.
    let mut high_iou = base.clone();
    if let Some(c) = high_iou.craft.as_mut() {
        c.pairs_above_iou_060 = 120;
        c.max_pairwise_rotational_iou = 0.99;
        c.roles_with_4plus_lines = 120;
    }
    let rep_iou = try_compute_release_convergence(&high_iou, &cfg).expect("high iou");
    let iou_drag = rep_iou
        .contributions
        .iter()
        .find(|c| c.pillar == ReleasePillarId::VisualPrintCraft)
        .expect("iou contrib")
        .delta_bgg;
    assert_eq!(iou_drag, base_drag);
    assert_eq!(
        rep_iou
            .pillars
            .iter()
            .find(|p| p.pillar == ReleasePillarId::VisualPrintCraft)
            .and_then(|p| p.current_value),
        rep_base
            .pillars
            .iter()
            .find(|p| p.pillar == ReleasePillarId::VisualPrintCraft)
            .and_then(|p| p.current_value),
    );

    // (c) Degrading normal-vision palette (1 pair) dwarfs eliminating all 15 triple-coded CVD pairs.
    let mut muddy = base.clone();
    if let Some(c) = muddy.craft.as_mut() {
        c.severe_rg_cvd_indistinguishable_pairs = 0;
        c.normal_indistinguishable_pairs = 1;
    }
    let rep_muddy = try_compute_release_convergence(&muddy, &cfg).expect("muddy");
    let muddy_drag = rep_muddy
        .contributions
        .iter()
        .find(|c| c.pillar == ReleasePillarId::VisualPrintCraft)
        .expect("muddy contrib")
        .delta_bgg;
    assert!(
        muddy_drag < base_drag - 0.04,
        "1 normal collision ({muddy_drag}) must vastly outweigh 15 triple-coded CVD pairs ({base_drag})"
    );

    // (d) Dropping WCAG contrast below 7.0 removes triple-coding relief AND triggers majority drag.
    let mut low_wcag = base.clone();
    if let Some(c) = low_wcag.craft.as_mut() {
        c.min_wcag_contrast = 3.5;
    }
    let rep_wcag = try_compute_release_convergence(&low_wcag, &cfg).expect("low wcag");
    let wcag_drag = rep_wcag
        .contributions
        .iter()
        .find(|c| c.pillar == ReleasePillarId::VisualPrintCraft)
        .expect("wcag contrib")
        .delta_bgg;
    assert!(wcag_drag < base_drag - 0.04, "got {wcag_drag}");
    assert!(rep_wcag.gaps.iter().any(|g| g.id == "craft_wcag_contrast"));
    let uncoded_cvd = rep_wcag
        .gaps
        .iter()
        .find(|g| g.id == "craft_severe_rg_cvd")
        .expect("uncoded severe cvd gap");
    assert!(
        uncoded_cvd.title.contains("uncoded") && !uncoded_cvd.title.contains("triple-coded"),
        "expected uncoded label when WCAG < 7.0, got: {}",
        uncoded_cvd.title
    );

    // (e) Genuine in-hand blurb unreadability (0.4 mm -> 3.44' at 400 mm) IS caught.
    let mut tiny_blurb = base;
    if let Some(c) = tiny_blurb.craft.as_mut() {
        c.power_blurb_x_height_mm = 0.4;
    }
    let rep_blurb = try_compute_release_convergence(&tiny_blurb, &cfg).expect("tiny blurb");
    let blurb_drag = rep_blurb
        .contributions
        .iter()
        .find(|c| c.pillar == ReleasePillarId::VisualPrintCraft)
        .expect("blurb contrib")
        .delta_bgg;
    assert!(blurb_drag < base_drag - 0.015, "got {blurb_drag}");
    assert!(rep_blurb.gaps.iter().any(|g| g.id == "craft_hand_acuity"));

    // Non-destructive wording check on canonical CVD gap & opportunity lever.
    let cvd_gap = rep_base
        .gaps
        .iter()
        .find(|g| g.id == "craft_severe_rg_cvd")
        .expect("severe cvd gap");
    assert!(
        cvd_gap.title.contains("triple-coded")
            && cvd_gap
                .metric_evidence
                .contains("preserve normal-vision palette vibrancy")
    );
}

#[test]
fn hard_clip_census_fails_closed_and_scales_by_actual_deck_size() {
    let cfg = ReleaseConvergenceConfig::default();
    let mut clean_with_census = studio_snapshot_input();
    if let Some(c) = clean_with_census.craft.as_mut() {
        c.hard_clipped_roles = Some(0);
        c.total_roles_audited = 120;
    }
    let rep_with_census =
        try_compute_release_convergence(&clean_with_census, &cfg).expect("with census");
    let r_with = rep_with_census
        .pillars
        .iter()
        .find(|p| p.pillar == ReleasePillarId::VisualPrintCraft)
        .and_then(|p| p.current_value)
        .expect("readiness with census");
    // geometry (25%) + WCAG/normal (20%) + zero-clip (10%) + 2/20 playtests (1%) = 56.0%
    assert_eq!(r_with, 56.0);

    // Missing clip census (None, 0) abstains from the +10% zero-clip readiness credit.
    let mut missing_census = clean_with_census.clone();
    if let Some(c) = missing_census.craft.as_mut() {
        c.hard_clipped_roles = None;
        c.total_roles_audited = 0;
    }
    let rep_missing = try_compute_release_convergence(&missing_census, &cfg).expect("missing");
    let r_missing = rep_missing
        .pillars
        .iter()
        .find(|p| p.pillar == ReleasePillarId::VisualPrintCraft)
        .and_then(|p| p.current_value)
        .expect("readiness without census");
    assert_eq!(r_missing, 46.0);
    assert!(
        rep_missing
            .gaps
            .iter()
            .all(|g| g.id != "craft_hard_clipping")
    );

    // Partial 10-role deck with 5 clipped scales by 5 / 10 (not 5 / 120).
    let mut partial = studio_snapshot_input();
    if let Some(c) = partial.craft.as_mut() {
        c.severe_rg_cvd_indistinguishable_pairs = 0;
        c.hard_clipped_roles = Some(5);
        c.total_roles_audited = 10;
    }
    let rep_partial = try_compute_release_convergence(&partial, &cfg).expect("partial");
    let partial_gap = rep_partial
        .gaps
        .iter()
        .find(|g| g.id == "craft_hard_clipping")
        .expect("partial clip gap");
    assert_eq!(partial_gap.bgg_impact, Some(0.06));
    assert!(partial_gap.title.contains("5 / 10 roles"));

    // Inconsistent census inputs are rejected strictly.
    let mut zero_total = studio_snapshot_input();
    if let Some(c) = zero_total.craft.as_mut() {
        c.hard_clipped_roles = Some(0);
        c.total_roles_audited = 0;
    }
    assert!(try_compute_release_convergence(&zero_total, &cfg).is_err());

    let mut exceeds_total = studio_snapshot_input();
    if let Some(c) = exceeds_total.craft.as_mut() {
        c.hard_clipped_roles = Some(11);
        c.total_roles_audited = 10;
    }
    assert!(try_compute_release_convergence(&exceeds_total, &cfg).is_err());

    let mut none_with_total = studio_snapshot_input();
    if let Some(c) = none_with_total.craft.as_mut() {
        c.hard_clipped_roles = None;
        c.total_roles_audited = 120;
    }
    assert!(try_compute_release_convergence(&none_with_total, &cfg).is_err());
}
