use lablife_audience::{
    DEFAULT_PAIR_RULES_OVERHEAD_BGG, SoloAudienceResult, SoloEvalProfileInput, SoloModeProfile,
    SoloPortfolioEntry, build_solo_mode_profile, evaluate_shared_box_uplift,
    evaluate_solo_mode_bgg, try_evaluate_shared_box_portfolio, try_evaluate_solo_eval_profile,
};

#[test]
fn solo_eval_profile_matches_labd_audience_mapping_bit_for_bit() {
    let strong = SoloEvalProfileInput {
        archetype: "shadow-hunt".to_owned(),
        label: "shadow/strong".to_owned(),
        sk: 85.1,
        dr: 84.9,
        tn: 98.1,
        ae: 89.1,
        sf: 79.0,
        mn: 94.8,
        win_rate: 0.48,
        avg_turns: 15.0,
        pure_rotary_rate: 0.12,
        stall_rotary_rate: 0.01,
        extra_rules_count: 1,
    };

    // Exact formula mirrored from crates/lablife-labd/src/solo/audience.rs
    let exploit_gap = ((100.0_f64 - 89.1) / 100.0).clamp(0.0, 1.0);
    let upkeep =
        (0.08 + 0.045 * 1.0 + 0.35 * 0.12 + 0.85 * 0.01 + 0.25 * exploit_gap).clamp(0.0, 1.0);
    let expected_profile = SoloModeProfile {
        mode_id: "shadow/strong".to_owned(),
        weight: 2.05,
        play_time_min: (15.0_f64 * 1.4).clamp(12.0, 55.0),
        teach_minutes: (2.4_f64 + 0.45 * 1.0).clamp(1.5, 6.0),
        win_rate: 0.48,
        skill_lift: 0.851,
        tension_score: 0.981,
        agency_score: ((0.55_f64 * 94.8 + 0.45 * 84.9) / 100.0).clamp(0.0, 1.0),
        spatial_puzzle_depth: 0.79,
        upkeep_friction: upkeep,
        narrative_hook: 0.76,
        beat_your_own_score_only: false,
    };
    let expected_aud = evaluate_solo_mode_bgg(&expected_profile);
    let expected_uplift = evaluate_shared_box_uplift(7.50, &expected_aud, 0.22);

    let got_profile = build_solo_mode_profile(&strong);
    assert_eq!(
        got_profile.upkeep_friction.to_bits(),
        expected_profile.upkeep_friction.to_bits()
    );
    assert_eq!(
        got_profile.agency_score.to_bits(),
        expected_profile.agency_score.to_bits()
    );
    assert_eq!(
        got_profile.play_time_min.to_bits(),
        expected_profile.play_time_min.to_bits()
    );
    assert_eq!(
        got_profile.teach_minutes.to_bits(),
        expected_profile.teach_minutes.to_bits()
    );

    let bundle = try_evaluate_solo_eval_profile(&strong, 7.50, 0.22).expect("bundle");
    assert_eq!(
        bundle.audience.solo_bgg.to_bits(),
        expected_aud.solo_bgg.to_bits()
    );
    assert_eq!(
        bundle.audience.solo_best_pct.to_bits(),
        expected_aud.solo_best_pct.to_bits()
    );
    assert_eq!(
        bundle.audience.solo_not_rec_pct.to_bits(),
        expected_aud.solo_not_rec_pct.to_bits()
    );
    assert_eq!(
        bundle.uplift.combined_box_bgg.to_bits(),
        expected_uplift.combined_box_bgg.to_bits()
    );
    assert_eq!(
        bundle.uplift.solo_uplift_delta.to_bits(),
        expected_uplift.solo_uplift_delta.to_bits()
    );

    let mut bad = strong;
    bad.avg_turns = f64::NAN;
    assert!(try_evaluate_solo_eval_profile(&bad, 7.50, 0.22).is_err());
    bad.avg_turns = 15.0;
    assert!(try_evaluate_solo_eval_profile(&bad, 7.50, 1.5).is_err());
}

fn synthetic_entry(id: &str, arch: &str, pt: f64, bl: f64, au: f64) -> SoloPortfolioEntry {
    let solo = 0.45 * pt + 0.35 * bl + 0.20 * au;
    SoloPortfolioEntry {
        config_id: id.to_owned(),
        archetype: arch.to_owned(),
        audience: SoloAudienceResult {
            mode_id: id.to_owned(),
            solo_bgg: solo,
            solo_best_pct: 40.0,
            solo_rec_pct: 45.0,
            solo_not_rec_pct: 15.0,
            puzzle_tactician_bgg: pt,
            brisk_lunchbreak_bgg: bl,
            automa_skeptic_bgg: au,
            bounce_flags: Vec::new(),
        },
    }
}

#[test]
fn shared_box_portfolio_evaluates_complementary_pair_overhead_and_guards() {
    // Complementary pair: A wins puzzle tacticians; B wins brisk + automa skeptics
    let a = synthetic_entry("a-puzzle", "shadow-hunt", 8.10, 7.10, 7.00);
    let b = synthetic_entry("b-brisk", "patron-tour", 7.10, 7.90, 7.70);
    let c_same = synthetic_entry("c-dup", "shadow-hunt", 7.90, 7.00, 6.90);

    let sum_default = try_evaluate_shared_box_portfolio(
        &[a.clone(), b.clone(), c_same],
        7.40,
        0.22,
        DEFAULT_PAIR_RULES_OVERHEAD_BGG,
    )
    .expect("portfolio");
    assert_eq!(sum_default.best_single.config_id, "a-puzzle");
    let pair = sum_default.best_pair.expect("distinct pair");
    assert_eq!(pair.first_config_id, "a-puzzle");
    assert_eq!(pair.second_config_id, "b-brisk");
    assert!((pair.puzzle_tactician_bgg - 8.10).abs() < 1e-9);
    assert!((pair.brisk_lunchbreak_bgg - 7.90).abs() < 1e-9);
    assert!((pair.automa_skeptic_bgg - 7.70).abs() < 1e-9);
    assert!(pair.pair_incremental_uplift > 0.30);
    assert!(pair.recommended_two_modes);

    // Higher overhead monotonically reduces effective_pair_solo_bgg and flips recommendation
    let sum_heavy =
        try_evaluate_shared_box_portfolio(&[a.clone(), b], 7.40, 0.22, 0.60).expect("heavy");
    let heavy_pair = sum_heavy.best_pair.expect("pair");
    assert!(heavy_pair.effective_pair_solo_bgg < pair.effective_pair_solo_bgg);
    assert!(heavy_pair.pair_incremental_uplift < 0.0);
    assert!(!heavy_pair.recommended_two_modes);

    // Single archetype produces None for best_pair
    let single_arch = try_evaluate_shared_box_portfolio(
        &[
            a.clone(),
            synthetic_entry("a2", "shadow-hunt", 7.2, 7.2, 7.2),
        ],
        7.40,
        0.22,
        DEFAULT_PAIR_RULES_OVERHEAD_BGG,
    )
    .expect("single arch");
    assert!(single_arch.best_pair.is_none());

    // Error guards
    assert!(try_evaluate_shared_box_portfolio(&[], 7.40, 0.22, 0.06).is_err());
    assert!(
        try_evaluate_shared_box_portfolio(std::slice::from_ref(&a), 7.40, 0.22, -0.01).is_err()
    );
    assert!(
        try_evaluate_shared_box_portfolio(std::slice::from_ref(&a), f64::NAN, 0.22, 0.06).is_err()
    );
}
