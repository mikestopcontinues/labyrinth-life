#![allow(clippy::expect_used, clippy::panic)]

use lablife_audience::{
    AvatarCohortCard, AvatarCohortDeck, CLEAN_BASE_CLUTTER_RATE, CqrAudienceSummaryInput,
    CqrTelemetryInput, CqrUncertaintyOptions, LABYRINTH_BASE_TEACH_MINUTES,
    LABYRINTH_INTRINSIC_CHASSIS_WEIGHT, OverheadElasticity, PROJECTION_VERSION,
    PlayerCountTelemetrySlice, RULE_CLUTTER_BETA, RULE_CLUTTER_BETA_SE,
    RUNTIME_BASELINE_CLUTTER_RATE, RUNTIME_TO_RAW_CLUTTER_SCALE, RulesetAxes, SoloModeProfile,
    compute_deduction_and_teach_diagnostics, evaluate_cqr_mean_bgg,
    evaluate_cqr_mean_bgg_with_elasticity, evaluate_cqr_ruleset_with_debug,
    evaluate_single_permutation, evaluate_solo_mode_bgg, labyrinth_cognitive_overhead,
    labyrinth_cognitive_overhead_from_axes, load_cqr_model_v3, predict_bgg_player_count_poll,
    translate_telemetry_to_design_profile, try_build_ruleset_from_axes,
};
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
        .to_path_buf()
}

fn js_round(val: f64) -> f64 {
    (val + 0.5).floor()
}

fn js_round4(val: f64) -> f64 {
    js_round(val * 10_000.0) / 10_000.0
}

fn clean_axes() -> RulesetAxes {
    RulesetAxes {
        board: "open".to_owned(),
        hazard_move: "stop".to_owned(),
        fresh_hex: "off".to_owned(),
        goal_swap: "blind-top".to_owned(),
        sanctuary_slot: "none".to_owned(),
        sanctuary_mode: "none".to_owned(),
        luck: "draw3-keep3".to_owned(),
        philosophy_mode: "discard-blind-top".to_owned(),
        command: "canon5".to_owned(),
        stealth_mode: "white-only".to_owned(),
        charm_mode: "flip-only".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "off".to_owned(),
        ..Default::default()
    }
}

fn heaviest_axes() -> RulesetAxes {
    RulesetAxes {
        board: "pm18".to_owned(),
        hazard_move: "ricochet".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "keep-goal-hand".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        luck: "draw3-keep3".to_owned(),
        philosophy_mode: "discard-draw1-hand".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "white-or-same-card".to_owned(),
        charm_mode: "peek-and-swap".to_owned(),
        chapters_mode: "three-act-33-66".to_owned(),
        side_hustle_mode: "greed-only".to_owned(),
        greed_reinvention: "on".to_owned(),
        ..Default::default()
    }
}

fn sample_ai() -> CqrTelemetryInput {
    CqrTelemetryInput {
        skill: 82.0,
        pacing: 98.0,
        arc: 88.0,
        fairness: 84.0,
        turns: 36.0,
        p95: 56.0,
        sd_pct: 0.5,
        loss_pct: 6.5,
        ded: 0.1,
        vl: 0.25,
        avg_n: 48.0,
        scoring_rate: Some(0.50),
    }
}

fn sample_aud() -> CqrAudienceSummaryInput {
    CqrAudienceSummaryInput {
        loss_aversion: 0.03,
        teach_min: None,
        play_time_min: None,
    }
}

fn sample_slices() -> Vec<PlayerCountTelemetrySlice> {
    (2..=5)
        .map(|p| PlayerCountTelemetrySlice {
            player_count: p,
            avg_turns: 34.0 + (p as f64) * 1.2,
            dead_ends_per_game: 1.3,
            voids_per_game: 1.2,
            sudden_death_rate: 0.01,
            deadlock_or_timeout_rate: 0.0,
            mean_power_fizzle_rate: 0.03,
            skill_win_rate: Some(1.0 / (p as f64) + (1.0 - 1.0 / (p as f64)) * 0.65),
            negative_sting_turn_rate: Some(0.05),
            dead_end_dodge_rate_per_100_turns: Some(0.05),
            void_rate_when_goal_live_per_100_turns: Some(0.2),
            scoring_turn_rate: Some(0.50),
        })
        .collect()
}

fn six_cohort_deck() -> AvatarCohortDeck {
    AvatarCohortDeck {
        cohorts: vec![
            AvatarCohortCard {
                cohort_id: "C1_combinatorial_power_tacticians".into(),
                market_role: "core_target".into(),
                weight: 0.1384,
            },
            AvatarCohortCard {
                cohort_id: "C2_spatial_mischief_racers".into(),
                market_role: "core_target".into(),
                weight: 0.1999,
            },
            AvatarCohortCard {
                cohort_id: "C3_theme_seeking_card_comboists".into(),
                market_role: "swing_persuadable".into(),
                weight: 0.1895,
            },
            AvatarCohortCard {
                cohort_id: "C4_design_spatial_strategists".into(),
                market_role: "swing_persuadable".into(),
                weight: 0.2476,
            },
            AvatarCohortCard {
                cohort_id: "C5_chaos_allergic_euro_purists".into(),
                market_role: "anti_avatar_guardrail".into(),
                weight: 0.1232,
            },
            AvatarCohortCard {
                cohort_id: "C6_cozy_gateway_tile_layers".into(),
                market_role: "anti_avatar_guardrail".into(),
                weight: 0.1014,
            },
        ],
    }
}

#[test]
fn overhead_v9_calibrates_review_incidence_elasticity_and_freezes_weight() {
    assert_eq!(PROJECTION_VERSION, "proj-v9-rules-v13");
    assert!((RUNTIME_TO_RAW_CLUTTER_SCALE - 4.5).abs() < 0.01);
    let upper_ci_ratio =
        (RULE_CLUTTER_BETA - 1.959_964 * RULE_CLUTTER_BETA_SE).abs() / RULE_CLUTTER_BETA.abs();
    assert!((1.28..=1.31).contains(&upper_ci_ratio));
    assert_eq!(OverheadElasticity::Empirical1x.multiplier(), 1.0);
    assert_eq!(OverheadElasticity::Sensitivity13x.multiplier(), 1.3);

    let clean = clean_axes();
    let heavy = heaviest_axes();
    let ov_clean = labyrinth_cognitive_overhead_from_axes(&clean).expect("clean ov");
    let ov_heavy = labyrinth_cognitive_overhead_from_axes(&heavy).expect("heavy ov");

    let cl_clean = ov_clean.rule_clutter_incidence(OverheadElasticity::Empirical1x);
    let cl_heavy = ov_heavy.rule_clutter_incidence(OverheadElasticity::Empirical1x);
    assert!(
        cl_clean > CLEAN_BASE_CLUTTER_RATE && cl_clean < RUNTIME_BASELINE_CLUTTER_RATE,
        "clean clutter {cl_clean} must sit between {CLEAN_BASE_CLUTTER_RATE} and {RUNTIME_BASELINE_CLUTTER_RATE}"
    );
    // Heavy stacked ruleset lands in observed high-clutter BGG comment percentile (~7.5%..=9.5% raw).
    let raw_heavy = ov_heavy.raw_comment_clutter_rate(OverheadElasticity::Empirical1x);
    assert!(
        (0.075..=0.095).contains(&raw_heavy),
        "heavy raw comment clutter rate {raw_heavy:.4} outside [0.075, 0.095]"
    );
    assert!((0.34..=0.43).contains(&cl_heavy));

    let model = load_cqr_model_v3(&repo_root().join("data/audience/bgg-cqr-runtime-model.json"))
        .expect("load model");
    let ai = sample_ai();
    let aud = sample_aud();
    let slices = sample_slices();

    let (clean_out, clean_dbg) =
        evaluate_cqr_ruleset_with_debug(&model, &clean, &ai, &aud, None).expect("clean cqr");
    let (heavy_out, heavy_dbg) =
        evaluate_cqr_ruleset_with_debug(&model, &heavy, &ai, &aud, None).expect("heavy cqr");

    // Frozen intrinsic weight in CQR (`dense76[0]` = (2.06 - 1.95) / 0.55 = 0.2) and Coalition.
    assert!(
        (clean_dbg.dense76[0] - (LABYRINTH_INTRINSIC_CHASSIS_WEIGHT - 1.95) / 0.55).abs() < 1e-12
    );
    assert_eq!(
        clean_dbg.dense76[0].to_bits(),
        heavy_dbg.dense76[0].to_bits()
    );
    // Decoupled physical card legibility (`dense76[17] == 0.91`) — zero double-counting with clutter!
    assert_eq!(clean_dbg.dense76[17], 0.91);
    assert_eq!(heavy_dbg.dense76[17], 0.91);

    let clean_rs = try_build_ruleset_from_axes(&clean).expect("clean rs");
    let heavy_rs = try_build_ruleset_from_axes(&heavy).expect("heavy rs");
    let clean_poll = predict_bgg_player_count_poll(&clean_rs, &slices);
    let heavy_poll = predict_bgg_player_count_poll(&heavy_rs, &slices);
    let clean_diag = compute_deduction_and_teach_diagnostics(&clean_rs, &slices);
    let heavy_diag = compute_deduction_and_teach_diagnostics(&heavy_rs, &slices);
    let clean_prof = translate_telemetry_to_design_profile(
        "c",
        "c",
        &clean_rs,
        &slices,
        &clean_diag,
        &clean_poll,
    );
    let heavy_prof = translate_telemetry_to_design_profile(
        "h",
        "h",
        &heavy_rs,
        &slices,
        &heavy_diag,
        &heavy_poll,
    );

    assert_eq!(clean_prof.weight, LABYRINTH_INTRINSIC_CHASSIS_WEIGHT);
    assert_eq!(heavy_prof.weight, LABYRINTH_INTRINSIC_CHASSIS_WEIGHT);
    assert!(
        (clean_diag.estimated_teach_minutes - (LABYRINTH_BASE_TEACH_MINUTES + 0.05)).abs() < 1e-4
    );
    assert!(heavy_diag.estimated_teach_minutes > clean_diag.estimated_teach_minutes + 2.5);

    // Apples-to-apples clutter delta holding `sanctuary_slot` and `command` identical so
    // Sanctuary protection / hijack3 crowd-chaos effects do not mask pure CognitiveOverhead.
    let mut matched_clean = clean;
    matched_clean.sanctuary_slot = heavy.sanctuary_slot.clone();
    matched_clean.sanctuary_mode = heavy.sanctuary_mode.clone();
    matched_clean.command = heavy.command.clone();
    let matched_clean_out =
        evaluate_cqr_ruleset_with_debug(&model, &matched_clean, &ai, &aud, None)
            .expect("matched clean cqr")
            .0;
    let pure_clutter_delta = heavy_out.raw_mean_bgg - matched_clean_out.raw_mean_bgg;
    assert!(
        pure_clutter_delta < -0.10,
        "pure heavy vs clean clutter delta {pure_clutter_delta:+.4} (raw clean={:.4}, heavy={:.4}) must be < -0.10",
        clean_out.raw_mean_bgg,
        heavy_out.raw_mean_bgg
    );

    // 1.3x sensitivity bound strictly penalizes heavy clutter more than 1.0x empirical default.
    let heavy_10 = evaluate_cqr_mean_bgg_with_elasticity(
        &model,
        &heavy,
        &ai,
        &aud,
        OverheadElasticity::Empirical1x,
    )
    .expect("1x");
    let heavy_13 = evaluate_cqr_mean_bgg_with_elasticity(
        &model,
        &heavy,
        &ai,
        &aud,
        OverheadElasticity::Sensitivity13x,
    )
    .expect("1.3x");
    assert!(heavy_13 < heavy_10 - 0.03);
}

#[test]
fn overhead_v9_enforces_monotonicity_sanctuary_scope_neutrality_and_zero_synthetic_bonuses() {
    let model = load_cqr_model_v3(&repo_root().join("data/audience/bgg-cqr-runtime-model.json"))
        .expect("load model");
    let ai = sample_ai();
    let aud = sample_aud();
    let slices = sample_slices();
    let deck = six_cohort_deck();

    // 1. Chapters strict monotonicity under double-sided hex-card tracker constraint.
    let mut prev_cqr = f64::INFINITY;
    let mut prev_coal = f64::INFINITY;
    let mut prev_tm = f64::NEG_INFINITY;
    for ch in ["off", "midlife-50", "late-twist-66", "three-act-33-66"] {
        let mut ax = clean_axes();
        ax.chapters_mode = ch.to_owned();
        let ov = labyrinth_cognitive_overhead_from_axes(&ax).expect("ov");
        let bgg = evaluate_cqr_mean_bgg(&model, &ax, &ai, &aud).expect("cqr");
        let rs = try_build_ruleset_from_axes(&ax).expect("rs");
        let res = evaluate_single_permutation(
            &lablife_audience::AudienceInput {
                permutation_id: ch,
                label: ch,
                ruleset: &rs,
                slices: &slices,
            },
            &deck,
        );
        assert!(
            ov.teach_clauses_min > prev_tm,
            "chapters {ch} teach not monotonic"
        );
        assert!(
            bgg < prev_cqr,
            "chapters {ch} cqr {bgg} not strictly below {prev_cqr}"
        );
        assert!(
            res.coalition < prev_coal,
            "chapters {ch} coalition {} not strictly below {prev_coal}",
            res.coalition
        );
        prev_tm = ov.teach_clauses_min;
        prev_cqr = bgg;
        prev_coal = res.coalition;
    }

    // 2. All 5 sanctuary_mode scopes share strictly identical CQR, Coalition, and overhead (H3).
    let mut sanc_base = clean_axes();
    sanc_base.sanctuary_slot = "know-how".to_owned();
    sanc_base.sanctuary_mode = "self-or-perim".to_owned();
    let base_ov = labyrinth_cognitive_overhead_from_axes(&sanc_base).expect("ov");
    let base_cqr = evaluate_cqr_mean_bgg(&model, &sanc_base, &ai, &aud).expect("cqr");
    let base_rs = try_build_ruleset_from_axes(&sanc_base).expect("rs");
    let base_coal = evaluate_single_permutation(
        &lablife_audience::AudienceInput {
            permutation_id: "s0",
            label: "s0",
            ruleset: &base_rs,
            slices: &slices,
        },
        &deck,
    )
    .coalition;

    for sm in [
        "self-and-perim",
        "card-only",
        "self-or-card",
        "self-and-card",
    ] {
        let mut ax = sanc_base.clone();
        ax.sanctuary_mode = sm.to_owned();
        let ov = labyrinth_cognitive_overhead_from_axes(&ax).expect("ov");
        let bgg = evaluate_cqr_mean_bgg(&model, &ax, &ai, &aud).expect("cqr");
        let rs = try_build_ruleset_from_axes(&ax).expect("rs");
        let coal = evaluate_single_permutation(
            &lablife_audience::AudienceInput {
                permutation_id: sm,
                label: sm,
                ruleset: &rs,
                slices: &slices,
            },
            &deck,
        )
        .coalition;
        assert_eq!(ov, base_ov, "sanctuary_mode={sm} overhead drifted");
        assert_eq!(
            bgg.to_bits(),
            base_cqr.to_bits(),
            "sanctuary_mode={sm} cqr drifted"
        );
        assert_eq!(
            coal.to_bits(),
            base_coal.to_bits(),
            "sanctuary_mode={sm} coalition drifted"
        );
    }

    // 3. Synthetic double-counted bonuses stripped: draw2-pick1 & fresh_hex=once-per-turn do NOT
    //    get free agency/chaos/spatial lifts on fixed telemetry (M3).
    let base_ax = clean_axes();
    let (_, base_dbg) =
        evaluate_cqr_ruleset_with_debug(&model, &base_ax, &ai, &aud, None).expect("base dbg");
    let mut gs2 = base_ax.clone();
    gs2.goal_swap = "draw2-pick1".to_owned();
    let (gs2_out, gs2_dbg) =
        evaluate_cqr_ruleset_with_debug(&model, &gs2, &ai, &aud, None).expect("gs2 dbg");
    assert_eq!(
        gs2_dbg.dense76[12].to_bits(),
        base_dbg.dense76[12].to_bits(),
        "draw2 agency leak"
    );
    assert_eq!(
        gs2_dbg.dense76[14].to_bits(),
        base_dbg.dense76[14].to_bits(),
        "draw2 chaos leak"
    );
    let base_mean = evaluate_cqr_mean_bgg(&model, &base_ax, &ai, &aud).expect("base mean");
    assert!(
        gs2_out.raw_mean_bgg < base_mean,
        "draw2-pick1 must not beat blind-top on fixed telemetry"
    );

    let mut fh = base_ax.clone();
    fh.fresh_hex = "once-per-turn".to_owned();
    let (fh_out, fh_dbg) =
        evaluate_cqr_ruleset_with_debug(&model, &fh, &ai, &aud, None).expect("fh dbg");
    assert_eq!(
        fh_dbg.dense76[8].to_bits(),
        base_dbg.dense76[8].to_bits(),
        "fresh_hex spatial leak"
    );
    assert_eq!(
        fh_dbg.dense76[12].to_bits(),
        base_dbg.dense76[12].to_bits(),
        "fresh_hex agency leak"
    );
    assert!(
        fh_out.raw_mean_bgg < base_mean,
        "fresh_hex must not beat off on fixed telemetry"
    );

    // 4. Side Hustle, Greed Reinvention, Charm, Philosophy, Stealth ordering + Coalition clutter parity.
    let cqr_of = |mutate: &dyn Fn(&mut RulesetAxes)| -> f64 {
        let mut ax = clean_axes();
        mutate(&mut ax);
        evaluate_cqr_mean_bgg(&model, &ax, &ai, &aud).expect("cqr")
    };
    assert!(
        cqr_of(&|a| a.side_hustle_mode = "greed-only".into())
            < cqr_of(&|a| a.side_hustle_mode = "luck-only".into())
    );
    assert_eq!(
        cqr_of(&|a| a.side_hustle_mode = "luck-only".into()).to_bits(),
        cqr_of(&|a| a.side_hustle_mode = "know-how-only".into()).to_bits()
    );
    assert!(cqr_of(&|a| a.greed_reinvention = "on".into()) < base_mean);
    assert!(
        cqr_of(&|a| a.charm_mode = "peek-and-swap".into())
            < cqr_of(&|a| a.charm_mode = "flip-and-peek".into())
    );
    assert!(cqr_of(&|a| a.charm_mode = "flip-and-peek".into()) < base_mean);
    assert!(
        cqr_of(&|a| a.philosophy_mode = "keep-goal-hand".into())
            < cqr_of(&|a| a.philosophy_mode = "discard-draw1-hand".into())
    );
    assert!(
        cqr_of(&|a| a.stealth_mode = "white-or-same-card".into())
            < cqr_of(&|a| a.stealth_mode = "local-teleport".into())
    );

    // Coalition: removing the 5.4m dead-zone separates clean (4.99m) vs midlife-50 (5.34m)!
    let mid_rs = try_build_ruleset_from_axes(&{
        let mut ax = clean_axes();
        ax.chapters_mode = "midlife-50".to_owned();
        ax
    })
    .expect("mid rs");
    let clean_diag = compute_deduction_and_teach_diagnostics(
        &try_build_ruleset_from_axes(&base_ax).expect("rs"),
        &slices,
    );
    let mid_diag = compute_deduction_and_teach_diagnostics(&mid_rs, &slices);
    assert!(clean_diag.estimated_teach_minutes < 5.4 && mid_diag.estimated_teach_minutes < 5.4);
    let clean_coal = evaluate_single_permutation(
        &lablife_audience::AudienceInput {
            permutation_id: "c",
            label: "c",
            ruleset: &try_build_ruleset_from_axes(&base_ax).expect("rs"),
            slices: &slices,
        },
        &deck,
    );
    let mid_coal = evaluate_single_permutation(
        &lablife_audience::AudienceInput {
            permutation_id: "m",
            label: "m",
            ruleset: &mid_rs,
            slices: &slices,
        },
        &deck,
    );
    // Exact midlife-50 vs off clutter delta: 0.0482 * -0.3834 ≈ -0.0185 BGG (+ slight play-time drag).
    assert!(
        mid_coal.coalition < clean_coal.coalition - 0.015,
        "midlife-50 coalition {} vs clean {} (delta {:+.4}) must be < -0.015",
        mid_coal.coalition,
        clean_coal.coalition,
        mid_coal.coalition - clean_coal.coalition
    );

    // Every cohort in Coalition receives the exact same negative clutter shift (mean multiplier = 1.0).
    let base_ov = labyrinth_cognitive_overhead(&try_build_ruleset_from_axes(&base_ax).expect("rs"));
    let mid_ov = labyrinth_cognitive_overhead(&mid_rs);
    assert!(mid_ov.raw_clutter_delta() > base_ov.raw_clutter_delta());

    // 5. 1P Solo removes the 4.0m dead-zone cliff with zero double-stacking (M5).
    let mk_solo = |teach: f64| SoloModeProfile {
        mode_id: "m".into(),
        weight: 2.0,
        play_time_min: 18.0,
        teach_minutes: teach,
        win_rate: 0.42,
        skill_lift: 0.72,
        tension_score: 0.80,
        agency_score: 0.80,
        spatial_puzzle_depth: 0.80,
        upkeep_friction: 0.215,
        narrative_hook: 0.76,
        beat_your_own_score_only: false,
    };
    let s375 = evaluate_solo_mode_bgg(&mk_solo(3.75));
    let s465 = evaluate_solo_mode_bgg(&mk_solo(4.65));
    assert_eq!(s375.solo_bgg.to_bits(), s465.solo_bgg.to_bits());
    let low_upk = evaluate_solo_mode_bgg(&SoloModeProfile {
        upkeep_friction: 0.08,
        ..mk_solo(2.4)
    });
    let high_upk = evaluate_solo_mode_bgg(&SoloModeProfile {
        upkeep_friction: 0.08 + 0.045 * 4.0,
        ..mk_solo(4.2)
    });
    let solo_4rule_delta = high_upk.solo_bgg - low_upk.solo_bgg;
    assert!(
        (-0.165..=-0.125).contains(&solo_4rule_delta),
        "4-rule solo upkeep delta {solo_4rule_delta:+.4} outside [-0.165, -0.125]"
    );
}

#[test]
fn round2_critic_fixes_exact_cqr_slope_sanctuary_fallback_and_utf8_prefix() {
    let model = load_cqr_model_v3(&repo_root().join("data/audience/bgg-cqr-runtime-model.json"))
        .expect("load model");
    let ai = CqrTelemetryInput {
        sd_pct: 6.0,
        turns: 48.0,
        ded: 2.0,
        vl: 2.0,
        ..sample_ai()
    };
    let aud = sample_aud();
    let heavy_ax = heaviest_axes();
    let ov = labyrinth_cognitive_overhead_from_axes(&heavy_ax).expect("overhead");
    let inc_1x = js_round4(ov.rule_clutter_incidence(OverheadElasticity::Empirical1x));
    let inc_13x = js_round4(ov.rule_clutter_incidence(OverheadElasticity::Sensitivity13x));
    let bgg_1x = evaluate_cqr_mean_bgg_with_elasticity(
        &model,
        &heavy_ax,
        &ai,
        &aud,
        OverheadElasticity::Empirical1x,
    )
    .expect("1x");
    let bgg_13x = evaluate_cqr_mean_bgg_with_elasticity(
        &model,
        &heavy_ax,
        &ai,
        &aud,
        OverheadElasticity::Sensitivity13x,
    )
    .expect("1.3x");
    let eff_slope = (bgg_13x - bgg_1x) / (inc_13x - inc_1x);
    assert!(
        (eff_slope - RULE_CLUTTER_BETA).abs() < 2e-3,
        "end-to-end CQR clutter slope {eff_slope:.5} != {RULE_CLUTTER_BETA:.5}"
    );

    let no_skill_slices: Vec<PlayerCountTelemetrySlice> = sample_slices()
        .into_iter()
        .map(|s| PlayerCountTelemetrySlice {
            skill_win_rate: None,
            ..s
        })
        .collect();
    let prof_for = |slot: &str, mode: &str| {
        let mut ax = clean_axes();
        ax.sanctuary_slot = slot.to_owned();
        ax.sanctuary_mode = mode.to_owned();
        let rs = try_build_ruleset_from_axes(&ax).expect("rs");
        let diag = compute_deduction_and_teach_diagnostics(&rs, &no_skill_slices);
        let poll = predict_bgg_player_count_poll(&rs, &no_skill_slices);
        translate_telemetry_to_design_profile(slot, slot, &rs, &no_skill_slices, &diag, &poll)
    };
    let agency_diff = prof_for("know-how", "self-or-perim").agency_control
        - prof_for("none", "none").agency_control;
    assert!(
        (agency_diff - 0.02).abs() < 1e-6,
        "missing-skill Sanctuary agency diff {agency_diff:.6} != 0.020000"
    );

    let utf8_deck = AvatarCohortDeck {
        cohorts: vec![AvatarCohortCard {
            cohort_id: "éα_test".to_owned(),
            market_role: "core_target".to_owned(),
            weight: 1.0,
        }],
    };
    let rs = try_build_ruleset_from_axes(&clean_axes()).expect("rs");
    let res = evaluate_single_permutation(
        &lablife_audience::AudienceInput {
            permutation_id: "u",
            label: "u",
            ruleset: &rs,
            slices: &no_skill_slices,
        },
        &utf8_deck,
    );
    assert!(
        res.frictions.iter().any(|f| f.starts_with("[éα] ")),
        "expected UTF-8 [éα] gate prefix in {:?}",
        res.frictions
    );
}

#[test]
#[ignore = "Manual deterministic generator for data/audience/bgg-cqr-golden-parity.json (v9)"]
fn regenerate_cqr_v9_golden_parity_fixture() {
    let root = repo_root();
    let model = load_cqr_model_v3(&root.join("data/audience/bgg-cqr-runtime-model.json"))
        .expect("load model");
    let v8_path = root.join("data/audience/bgg-cqr-golden-parity-v8.json");
    let raw = std::fs::read_to_string(&v8_path).expect("read v8 fixture");
    let mut doc: serde_json::Value = serde_json::from_str(&raw).expect("parse v8 json");
    doc["projectionVersion"] = serde_json::json!(PROJECTION_VERSION);
    assert_eq!(
        doc["projectionVersion"],
        serde_json::json!(PROJECTION_VERSION)
    );
    let cases = doc["cases"].as_array_mut().expect("cases array");
    assert_eq!(cases.len(), 20);
    for c in cases.iter_mut() {
        let axes: RulesetAxes = serde_json::from_value(c["axes"].clone()).expect("axes");
        let ai_v = &c["ai"];
        let ai_in = CqrTelemetryInput {
            skill: ai_v["skill"].as_f64().expect("skill"),
            pacing: ai_v["pacing"].as_f64().expect("pacing"),
            arc: ai_v["arc"].as_f64().expect("arc"),
            fairness: ai_v["fairness"].as_f64().expect("fairness"),
            turns: ai_v["turns"].as_f64().expect("turns"),
            p95: ai_v["p95"].as_f64().expect("p95"),
            sd_pct: ai_v["sdPct"].as_f64().expect("sdPct"),
            loss_pct: ai_v["lossPct"].as_f64().expect("lossPct"),
            ded: ai_v["ded"].as_f64().expect("ded"),
            vl: ai_v["vl"].as_f64().expect("vl"),
            avg_n: ai_v["avgN"].as_f64().expect("avgN"),
            scoring_rate: ai_v.get("scoringRate").and_then(serde_json::Value::as_f64),
        };
        let aud_v = &c["audience"];
        let aud_in = CqrAudienceSummaryInput {
            loss_aversion: aud_v["lossAversion"].as_f64().expect("lossAversion"),
            teach_min: aud_v.get("teachMin").and_then(serde_json::Value::as_f64),
            play_time_min: aud_v.get("playTimeMin").and_then(serde_json::Value::as_f64),
        };
        let is_surrogate = c["isSurrogate"].as_bool().expect("isSurrogate");
        let avg_n = c["avgN"].as_f64().expect("avgN");
        let (out, dbg) = evaluate_cqr_ruleset_with_debug(
            &model,
            &axes,
            &ai_in,
            &aud_in,
            Some(CqrUncertaintyOptions {
                is_surrogate,
                avg_n: Some(avg_n),
                surrogate_bgg_ci90: None,
                include_bridge_epistemic_sd: true,
            }),
        )
        .expect("eval v9");
        assert_eq!(dbg.dense76.len(), 76);
        assert_eq!(dbg.arrival6.len(), 6);
        c["intermediate"] = serde_json::json!({
            "activeTagsSorted": dbg.active_tags_sorted,
            "arrival6": dbg.arrival6.iter().map(|&v| js_round4(v)).collect::<Vec<_>>(),
            "dense76": dbg.dense76.iter().map(|&v| js_round(v * 1_000_000.0) / 1_000_000.0).collect::<Vec<_>>(),
            "gbdtResidualMean": js_round4(dbg.gbdt_residual_mean),
            "ridgePred": js_round4(dbg.ridge_pred),
        });
        c["expected"] = serde_json::json!({
            "bggNorm100": out.bgg_norm_100,
            "cqr80": out.cqr80,
            "cqr90": out.cqr90,
            "cqrBgg": out.cqr_bgg,
            "cqrCatalogBgg": out.cqr_catalog_bgg,
            "cqrExecDelta": out.cqr_exec_delta,
            "cqrMedianBgg": out.cqr_median_bgg,
            "probBgg750": out.prob_bgg750,
            "probBgg785": out.prob_bgg785,
        });
    }
    let out_json = serde_json::to_string_pretty(&doc).expect("serialize v9");
    std::fs::write(
        root.join("data/audience/bgg-cqr-golden-parity.json"),
        format!("{out_json}\n"),
    )
    .expect("write v9 fixture");
}
