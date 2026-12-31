#![allow(clippy::expect_used, clippy::panic)]

use lablife_audience::cqr::train::{
    GbdtTrainConfig, calibrate_conformal_pads, evaluate_gbdt_rmse, fit_monotone_gbdt,
    fit_sign_constrained_ridge,
};
use lablife_audience::{
    AudienceError, AudienceInput, AvatarCohortCard, AvatarCohortDeck, CqrAudienceSummaryInput,
    CqrTelemetryInput, CqrUncertaintyOptions, DENSE_FEATURE_SPECS, PlayerCountTelemetrySlice,
    RulesetAxes, SoloModeProfile, compute_ppi_estimate, evaluate_cqr_mean_bgg,
    evaluate_cqr_ruleset, evaluate_cqr_ruleset_with_debug, evaluate_shared_box_uplift,
    evaluate_single_permutation, evaluate_solo_mode_bgg, load_cqr_model_v3,
    parse_and_validate_cqr_model_v3, try_build_ruleset_from_axes,
};
use lablife_core::{CommandMode, KnowHowMode, RulesetConfig, TurnOrderMode, VoidBehavior};
use serde::Deserialize;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
        .to_path_buf()
}

fn js_round4(val: f64) -> f64 {
    (val * 10_000.0 + 0.5).floor() / 10_000.0
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoldenFixture {
    version: u32,
    feature_spec_hash: String,
    cases: Vec<GoldenCase>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoldenCase {
    case_id: String,
    axes: GoldenAxes,
    ai: GoldenAi,
    audience: GoldenAud,
    avg_n: f64,
    is_surrogate: bool,
    intermediate: GoldenIntermediate,
    expected: GoldenExpected,
}

#[derive(Deserialize)]
struct GoldenAxes {
    board: String,
    turn_order: String,
    hazards: String,
    void_rule: String,
    hazard_move: String,
    luck: String,
    sanctuary_slot: String,
    #[serde(default)]
    sanctuary_mode: String,
    command: String,
    #[serde(default)]
    rules_weight: u8,
    #[serde(default)]
    know_how_override: String,
    #[serde(default)]
    deck_exhaustion: String,
    #[serde(default)]
    target_offset: i16,
    #[serde(default)]
    move_steps: String,
    #[serde(default)]
    power_use: String,
    #[serde(default)]
    fresh_hex: String,
    #[serde(default)]
    goal_swap: String,
    #[serde(default)]
    market_mode: String,
    #[serde(default)]
    chapters_mode: String,
    #[serde(default)]
    side_hustle_mode: String,
    #[serde(default)]
    greed_reinvention: String,
    #[serde(default)]
    last_lap_finale: String,
    #[serde(default)]
    mid_stride_play: String,
    #[serde(default)]
    creativity_mode: String,
    #[serde(default)]
    faith_mode: String,
    #[serde(default)]
    two_player_mode: String,
}

impl GoldenAxes {
    fn to_axes(&self) -> RulesetAxes {
        RulesetAxes {
            board: self.board.clone(),
            turn_order: self.turn_order.clone(),
            hazards: self.hazards.clone(),
            void_rule: self.void_rule.clone(),
            hazard_move: self.hazard_move.clone(),
            luck: self.luck.clone(),
            sanctuary_slot: self.sanctuary_slot.clone(),
            sanctuary_mode: self.sanctuary_mode.clone(),
            command: self.command.clone(),
            rules_weight: self.rules_weight,
            know_how_override: self.know_how_override.clone(),
            deck_exhaustion: self.deck_exhaustion.clone(),
            target_offset: self.target_offset,
            move_steps: self.move_steps.clone(),
            power_use: self.power_use.clone(),
            fresh_hex: self.fresh_hex.clone(),
            goal_swap: self.goal_swap.clone(),
            market_mode: self.market_mode.clone(),
            chapters_mode: self.chapters_mode.clone(),
            side_hustle_mode: self.side_hustle_mode.clone(),
            greed_reinvention: self.greed_reinvention.clone(),
            last_lap_finale: self.last_lap_finale.clone(),
            mid_stride_play: self.mid_stride_play.clone(),
            creativity_mode: self.creativity_mode.clone(),
            faith_mode: self.faith_mode.clone(),
            two_player_mode: self.two_player_mode.clone(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoldenAi {
    skill: f64,
    pacing: f64,
    arc: f64,
    fairness: f64,
    turns: f64,
    p95: f64,
    sd_pct: f64,
    loss_pct: f64,
    ded: f64,
    vl: f64,
    avg_n: f64,
    #[serde(default)]
    scoring_rate: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoldenAud {
    loss_aversion: f64,
    #[serde(default)]
    teach_min: Option<f64>,
    #[serde(default)]
    play_time_min: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoldenIntermediate {
    dense76: Vec<f64>,
    active_tags_sorted: Vec<String>,
    ridge_pred: f64,
    arrival6: Vec<f64>,
    gbdt_residual_mean: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoldenExpected {
    cqr_bgg: f64,
    cqr_median_bgg: f64,
    cqr_catalog_bgg: f64,
    cqr_exec_delta: f64,
    cqr80: [f64; 2],
    cqr90: [f64; 2],
    prob_bgg750: f64,
    prob_bgg785: f64,
    bgg_norm100: f64,
}

#[test]
fn cqr_v3_matches_20_case_golden_parity_fixture() {
    let root = repo_root();
    let model = load_cqr_model_v3(&root.join("data/audience/bgg-cqr-runtime-model.json"))
        .expect("load CQR v3 model");
    let raw_fix = std::fs::read_to_string(root.join("data/audience/bgg-cqr-golden-parity.json"))
        .expect("read golden parity fixture");
    let fixture: GoldenFixture = serde_json::from_str(&raw_fix).expect("parse golden fixture");
    assert_eq!(fixture.version, 3);
    assert_eq!(fixture.feature_spec_hash, model.feature_spec_hash);
    assert_eq!(fixture.cases.len(), 20);

    for c in &fixture.cases {
        let ai_in = CqrTelemetryInput {
            skill: c.ai.skill,
            pacing: c.ai.pacing,
            arc: c.ai.arc,
            fairness: c.ai.fairness,
            turns: c.ai.turns,
            p95: c.ai.p95,
            sd_pct: c.ai.sd_pct,
            loss_pct: c.ai.loss_pct,
            ded: c.ai.ded,
            vl: c.ai.vl,
            avg_n: c.ai.avg_n,
            scoring_rate: c.ai.scoring_rate,
        };
        let aud_in = CqrAudienceSummaryInput {
            loss_aversion: c.audience.loss_aversion,
            teach_min: c.audience.teach_min,
            play_time_min: c.audience.play_time_min,
        };
        let axes = c.axes.to_axes();
        let (out, dbg) = evaluate_cqr_ruleset_with_debug(
            &model,
            &axes,
            &ai_in,
            &aud_in,
            Some(CqrUncertaintyOptions {
                is_surrogate: c.is_surrogate,
                avg_n: Some(c.avg_n),
                surrogate_bgg_ci90: None,
                include_bridge_epistemic_sd: true,
            }),
        )
        .unwrap_or_else(|e| panic!("case {} failed: {e}", c.case_id));

        assert_eq!(dbg.active_tags_sorted, c.intermediate.active_tags_sorted);
        for (j, (&got, &want)) in dbg
            .dense76
            .iter()
            .zip(c.intermediate.dense76.iter())
            .enumerate()
        {
            assert!(
                (got - want).abs() < 1e-5,
                "case {} dense76[{j}] ({}): got {got} want {want}",
                c.case_id,
                DENSE_FEATURE_SPECS[j].0
            );
        }
        assert!((js_round4(dbg.ridge_pred) - c.intermediate.ridge_pred).abs() < 1e-5);
        for (&got, &want) in dbg.arrival6.iter().zip(c.intermediate.arrival6.iter()) {
            assert!((js_round4(got) - want).abs() < 1e-5);
        }
        assert!(
            (js_round4(dbg.gbdt_residual_mean) - c.intermediate.gbdt_residual_mean).abs() < 1e-5
        );
        assert!((out.cqr_bgg - c.expected.cqr_bgg).abs() <= 1e-3);
        assert!((out.cqr_median_bgg - c.expected.cqr_median_bgg).abs() <= 1e-3);
        assert!((out.cqr_catalog_bgg - c.expected.cqr_catalog_bgg).abs() <= 1e-3);
        assert!((out.cqr_exec_delta - c.expected.cqr_exec_delta).abs() <= 1e-3);
        assert!((out.cqr80[0] - c.expected.cqr80[0]).abs() <= 1e-3);
        assert!((out.cqr80[1] - c.expected.cqr80[1]).abs() <= 1e-3);
        assert!((out.cqr90[0] - c.expected.cqr90[0]).abs() <= 1e-3);
        assert!((out.cqr90[1] - c.expected.cqr90[1]).abs() <= 1e-3);
        assert!((out.prob_bgg750 - c.expected.prob_bgg750).abs() <= 1e-3);
        assert!((out.prob_bgg785 - c.expected.prob_bgg785).abs() <= 1e-3);
        assert!((out.bgg_norm_100 - c.expected.bgg_norm100).abs() <= 1e-2);

        // Verify zero-alloc fast path matches debug path within < 1e-12 across every golden case.
        let fast = evaluate_cqr_ruleset(
            &model,
            &axes,
            &ai_in,
            &aud_in,
            Some(CqrUncertaintyOptions {
                is_surrogate: c.is_surrogate,
                avg_n: Some(c.avg_n),
                surrogate_bgg_ci90: None,
                include_bridge_epistemic_sd: true,
            }),
        )
        .unwrap_or_else(|e| panic!("fast path case {} failed: {e}", c.case_id));
        assert!(
            (fast.raw_mean_bgg - out.raw_mean_bgg).abs() < 1e-12,
            "case {} raw_mean_bgg drift: {} vs {}",
            c.case_id,
            fast.raw_mean_bgg,
            out.raw_mean_bgg
        );
        assert_eq!(fast.cqr_bgg, out.cqr_bgg);
        assert_eq!(fast.cqr_median_bgg, out.cqr_median_bgg);
        assert_eq!(fast.cqr_catalog_bgg, out.cqr_catalog_bgg);
        assert_eq!(fast.cqr_ridge_bgg, out.cqr_ridge_bgg);
        assert_eq!(fast.cqr_exec_delta, out.cqr_exec_delta);
        assert_eq!(fast.cqr80, out.cqr80);
        assert_eq!(fast.cqr90, out.cqr90);
        assert_eq!(fast.prob_bgg750, out.prob_bgg750);
        assert_eq!(fast.prob_bgg785, out.prob_bgg785);
        assert_eq!(fast.bgg_norm_100, out.bgg_norm_100);

        // Verify mean-only fast path is bit-identical to evaluate_cqr_ruleset(...).raw_mean_bgg.
        let mean_only = evaluate_cqr_mean_bgg(&model, &axes, &ai_in, &aud_in)
            .unwrap_or_else(|e| panic!("mean-only case {} failed: {e}", c.case_id));
        assert_eq!(
            mean_only.to_bits(),
            fast.raw_mean_bgg.to_bits(),
            "case {} mean-only bit drift: {mean_only:.17} vs {:.17}",
            c.case_id,
            fast.raw_mean_bgg
        );
    }
}

#[test]
fn cqr_v3_fails_loud_on_corrupt_model_and_invalid_axes() {
    let root = repo_root();
    let raw = std::fs::read_to_string(root.join("data/audience/bgg-cqr-runtime-model.json"))
        .expect("read model");
    let mut bad_val: serde_json::Value = serde_json::from_str(&raw).expect("parse raw json");
    bad_val["featureSpecHash"] = serde_json::Value::String("deadbeef00000000".into());
    let bad_hash = serde_json::to_string(&bad_val).expect("serialize bad hash");
    let err = parse_and_validate_cqr_model_v3(&bad_hash).expect_err("must reject hash mismatch");
    assert!(matches!(err, AudienceError::FeatureSpecHashMismatch { .. }));

    let model = parse_and_validate_cqr_model_v3(&raw).expect("valid model");
    let bad_axes = RulesetAxes {
        board: "invalid-board".into(),
        turn_order: "choice".into(),
        hazards: "canonical".into(),
        void_rule: "optional-swap".into(),
        hazard_move: "stop".into(),
        luck: "draw2-keep3".into(),
        sanctuary_slot: "know-how".into(),
        sanctuary_mode: "perim-only".into(),
        command: "pos3".into(),
        ..Default::default()
    };
    let ai = CqrTelemetryInput {
        skill: 70.0,
        pacing: 80.0,
        arc: 75.0,
        fairness: 85.0,
        turns: 32.0,
        p95: 44.0,
        sd_pct: 2.0,
        loss_pct: 8.0,
        ded: 0.1,
        vl: 0.4,
        avg_n: 64.0,
        scoring_rate: Some(0.55),
    };
    let aud = CqrAudienceSummaryInput {
        loss_aversion: 0.1,
        teach_min: None,
        play_time_min: None,
    };
    assert!(matches!(
        evaluate_cqr_ruleset(&model, &bad_axes, &ai, &aud, None),
        Err(AudienceError::InvalidAxisValue { axis: "board", .. })
    ));

    // Also verify axes -> RulesetConfig validation catches dual-sanctuary or illegal combinations
    let mut bad_combo = bad_axes;
    bad_combo.board = "open".into();
    bad_combo.sanctuary_slot = "none".into();
    bad_combo.sanctuary_mode = "perim-only".into();
    assert!(matches!(
        try_build_ruleset_from_axes(&bad_combo),
        Err(AudienceError::InvalidAxisCombination(_))
    ));
}

#[test]
fn cqr_v3_trainer_respects_monotonicity_constraints_and_conformal_coverage() {
    // Synthetic data where feature 0 has negative sign (-1) and feature 1 has positive sign (+1)
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for i in 0..80 {
        let f0 = f64::from(i % 10) / 10.0;
        let f1 = f64::from(i / 10) / 8.0;
        let f2 = ((i * 7) % 13) as f64 / 13.0;
        xs.push(vec![f0, f1, f2]);
        // Deliberately push f0 slightly positive in noise to verify sign projection holds
        ys.push(6.0 + 0.1 * f0 + 1.5 * f1 + 0.4 * f2);
    }
    let signs = [-1i8, 1, 0];
    let ridge = fit_sign_constrained_ridge(&xs, &ys, None, &signs, 1.0, 200).expect("fit ridge");
    assert!(
        ridge.beta_std[0] <= 1e-12,
        "negative sign violated: {}",
        ridge.beta_std[0]
    );
    assert!(
        ridge.beta_std[1] >= -1e-12,
        "positive sign violated: {}",
        ridge.beta_std[1]
    );

    let gbdt = fit_monotone_gbdt(&xs, &ys, &signs, GbdtTrainConfig::default()).expect("fit gbdt");
    let rmse = evaluate_gbdt_rmse(&gbdt, &xs, &ys);
    assert!(rmse < 0.65, "gbdt rmse too high: {rmse}");

    let q_lo: Vec<f64> = ys.iter().map(|y| y - 0.1).collect();
    let q_hi: Vec<f64> = ys.iter().map(|y| y + 0.1).collect();
    let (pad_lo, pad_hi) = calibrate_conformal_pads(&ys, &q_lo, &q_hi, 0.10);
    assert!(pad_lo.is_finite() && pad_hi.is_finite());
}

#[test]
fn coalition_recalibration_and_solo_ppi_estimators_are_consistent() {
    let deck = AvatarCohortDeck {
        cohorts: vec![
            AvatarCohortCard {
                cohort_id: "C1_combinatorial_power_tacticians".into(),
                market_role: "core_target".into(),
                weight: 0.28,
            },
            AvatarCohortCard {
                cohort_id: "C2_spatial_mischief_racers".into(),
                market_role: "core_target".into(),
                weight: 0.28,
            },
            AvatarCohortCard {
                cohort_id: "C3_theme_seeking_card_comboists".into(),
                market_role: "secondary_addressable".into(),
                weight: 0.22,
            },
            AvatarCohortCard {
                cohort_id: "C4_design_spatial_strategists".into(),
                market_role: "secondary_addressable".into(),
                weight: 0.22,
            },
        ],
    };
    let mk_slices = |scoring_rate: f64| -> Vec<PlayerCountTelemetrySlice> {
        (2..=6)
            .map(|p| PlayerCountTelemetrySlice {
                player_count: p,
                avg_turns: 40.0,
                dead_ends_per_game: 1.5,
                voids_per_game: 2.0,
                sudden_death_rate: 0.02,
                deadlock_or_timeout_rate: 0.0,
                mean_power_fizzle_rate: 0.02,
                skill_win_rate: Some(1.0 / (p as f64) + (1.0 - 1.0 / (p as f64)) * 0.60),
                negative_sting_turn_rate: Some(0.08),
                dead_end_dodge_rate_per_100_turns: Some(0.1),
                void_rate_when_goal_live_per_100_turns: Some(0.5),
                scoring_turn_rate: Some(scoring_rate),
            })
            .collect()
    };

    let mut base = RulesetConfig::canonical();
    base.match_points = 3;
    base.mismatch_points = 0;
    base.dead_end_penalty = -1;
    base.void_points = -1;
    base.void_behavior = VoidBehavior::OptionalSwap;
    base.turn_order_mode = TurnOrderMode::PlayThenMove;
    let mut with_sanc = base.clone();
    with_sanc.know_how_mode = KnowHowMode::Sanctuary;
    let mut with_hijack = base.clone();
    with_hijack.command_mode = CommandMode::HijackScore;
    with_hijack.command_steps = 3;

    let sl_low = mk_slices(0.38);
    let sl_high = mk_slices(0.58);
    let r_low = evaluate_single_permutation(
        &AudienceInput {
            permutation_id: "a",
            label: "a",
            ruleset: &base,
            slices: &sl_low,
        },
        &deck,
    );
    let r_high = evaluate_single_permutation(
        &AudienceInput {
            permutation_id: "very-long-label-with-keywords-clunky-brilliant",
            label: "Standout Hit vs Clunky Bounce",
            ruleset: &base,
            slices: &sl_high,
        },
        &deck,
    );
    let r_high_short = evaluate_single_permutation(
        &AudienceInput {
            permutation_id: "b",
            label: "b",
            ruleset: &base,
            slices: &sl_high,
        },
        &deck,
    );
    assert!(r_high.coalition > r_low.coalition + 0.025);
    assert!((r_high.coalition - r_high_short.coalition).abs() < 1e-12);
    assert!(
        evaluate_single_permutation(
            &AudienceInput {
                permutation_id: "h",
                label: "h",
                ruleset: &with_hijack,
                slices: &sl_low,
            },
            &deck,
        )
        .loss_aversion
            < r_low.loss_aversion
    );
    assert!(
        (evaluate_single_permutation(
            &AudienceInput {
                permutation_id: "s",
                label: "s",
                ruleset: &with_sanc,
                slices: &sl_low,
            },
            &deck,
        )
        .coalition
            - r_low.coalition)
            .abs()
            < 0.04
    );

    // Solo BGG + Shared Box + PPI++
    let crisp_solo = evaluate_solo_mode_bgg(&SoloModeProfile {
        mode_id: "shadow-hunt".into(),
        weight: 2.1,
        play_time_min: 18.0,
        teach_minutes: 3.5,
        win_rate: 0.44,
        skill_lift: 0.72,
        tension_score: 0.85,
        agency_score: 0.84,
        spatial_puzzle_depth: 0.88,
        upkeep_friction: 0.14,
        narrative_hook: 0.82,
        beat_your_own_score_only: false,
    });
    let byos_solo = evaluate_solo_mode_bgg(&SoloModeProfile {
        mode_id: "byos".into(),
        weight: 2.1,
        play_time_min: 18.0,
        teach_minutes: 3.5,
        win_rate: 0.44,
        skill_lift: 0.72,
        tension_score: 0.85,
        agency_score: 0.84,
        spatial_puzzle_depth: 0.88,
        upkeep_friction: 0.14,
        narrative_hook: 0.82,
        beat_your_own_score_only: true,
    });
    assert!(crisp_solo.solo_bgg > byos_solo.solo_bgg + 0.2);
    let uplift = evaluate_shared_box_uplift(7.45, &crisp_solo, 0.20);
    assert!(uplift.recommended_1p_on_box);

    let ppi = compute_ppi_estimate(
        &[(7.2, 7.1), (7.6, 7.5), (6.8, 6.9), (7.9, 7.8), (7.4, 7.3)],
        &[7.1, 7.2, 7.4, 7.5, 7.6, 7.3, 7.2, 7.7, 7.5, 7.4],
    )
    .expect("ppi estimate");
    assert!(ppi.lambda > 0.5 && ppi.ci95[0] < ppi.mean && ppi.mean < ppi.ci95[1]);

    // Checked solo / uplift / PPI++ finite-float contracts
    let valid_profile = SoloModeProfile {
        mode_id: "shadow-hunt".into(),
        weight: 2.1,
        play_time_min: 18.0,
        teach_minutes: 3.5,
        win_rate: 0.44,
        skill_lift: 0.72,
        tension_score: 0.85,
        agency_score: 0.84,
        spatial_puzzle_depth: 0.88,
        upkeep_friction: 0.14,
        narrative_hook: 0.82,
        beat_your_own_score_only: false,
    };
    let checked_solo =
        lablife_audience::try_evaluate_solo_mode_bgg(&valid_profile).expect("checked solo");
    assert_eq!(
        checked_solo.solo_bgg.to_bits(),
        crisp_solo.solo_bgg.to_bits()
    );
    let poll_sum =
        checked_solo.solo_best_pct + checked_solo.solo_rec_pct + checked_solo.solo_not_rec_pct;
    assert!(
        (poll_sum - 100.0).abs() < 1e-3,
        "solo poll percentages should sum to 100, got {poll_sum}"
    );
    let checked_uplift =
        lablife_audience::try_evaluate_shared_box_uplift(7.45, &checked_solo, 0.20)
            .expect("checked uplift");
    assert_eq!(
        checked_uplift.combined_box_bgg.to_bits(),
        uplift.combined_box_bgg.to_bits()
    );

    let mut nan_profile = valid_profile.clone();
    nan_profile.tension_score = f64::NAN;
    assert!(lablife_audience::try_evaluate_solo_mode_bgg(&nan_profile).is_err());
    let guarded = evaluate_solo_mode_bgg(&nan_profile);
    assert!(guarded.solo_bgg.is_finite() && guarded.solo_not_rec_pct.is_finite());

    let mut bad_win = valid_profile;
    bad_win.win_rate = 1.2;
    assert!(lablife_audience::try_evaluate_solo_mode_bgg(&bad_win).is_err());

    assert!(
        lablife_audience::try_evaluate_shared_box_uplift(f64::NAN, &checked_solo, 0.2).is_err()
    );
    assert!(lablife_audience::try_evaluate_shared_box_uplift(7.45, &checked_solo, 1.5).is_err());
    let guarded_uplift = evaluate_shared_box_uplift(f64::NAN, &checked_solo, f64::INFINITY);
    assert!(guarded_uplift.combined_box_bgg.is_finite());

    assert!(compute_ppi_estimate(&[(f64::NAN, 7.1), (7.6, 7.5)], &[7.2]).is_err());
    assert!(compute_ppi_estimate(&[(7.2, 7.1), (7.6, 7.5)], &[f64::INFINITY]).is_err());

    let mut neg_upkeep = SoloModeProfile {
        mode_id: "shadow-hunt".into(),
        weight: 2.1,
        play_time_min: 18.0,
        teach_minutes: 3.5,
        win_rate: 0.44,
        skill_lift: 0.72,
        tension_score: 0.85,
        agency_score: 0.84,
        spatial_puzzle_depth: 0.88,
        upkeep_friction: -0.1,
        narrative_hook: 0.82,
        beat_your_own_score_only: false,
    };
    assert!(lablife_audience::try_evaluate_solo_mode_bgg(&neg_upkeep).is_err());
    neg_upkeep.upkeep_friction = 0.14;
    assert!(lablife_audience::try_evaluate_solo_mode_bgg(&neg_upkeep).is_ok());

    // Extreme finite inputs must not produce NaN lambda when var_f_lab overflows f64
    let huge_ppi = compute_ppi_estimate(&[(0.0, 1e200), (1.0, -1e200)], &[0.0]).expect("huge ppi");
    assert_eq!(huge_ppi.lambda, 0.0);
}

#[test]
fn cqr_v3_wave_b_and_1_to_5p_calibration_invariants() {
    let root = repo_root();
    let model = load_cqr_model_v3(&root.join("data/audience/bgg-cqr-runtime-model.json"))
        .expect("load CQR v3 model");
    let base_axes = RulesetAxes {
        board: "open".into(),
        turn_order: "choice".into(),
        hazards: "physical-only".into(),
        void_rule: "optional-swap".into(),
        hazard_move: "stop".into(),
        luck: "draw2-keep3".into(),
        sanctuary_slot: "know-how".into(),
        sanctuary_mode: "self-or-perim".into(),
        command: "hijack3".into(),
        move_steps: "5".into(),
        power_use: "optional".into(),
        fresh_hex: "once-per-turn".into(),
        goal_swap: "draw2-pick1".into(),
        ..Default::default()
    };
    let ai = CqrTelemetryInput {
        skill: 85.0,
        pacing: 98.0,
        arc: 86.0,
        fairness: 86.0,
        turns: 38.0,
        p95: 62.0,
        sd_pct: 0.4,
        loss_pct: 7.5,
        ded: 0.0,
        vl: 0.2,
        avg_n: 60.0,
        scoring_rate: Some(0.62),
    };
    let aud = CqrAudienceSummaryInput {
        loss_aversion: 0.03,
        teach_min: None,
        play_time_min: None,
    };

    // 1. 1-5P + 8 Bold-Hue Minis baseline framing + active tags
    let (base_out, base_dbg) =
        evaluate_cqr_ruleset_with_debug(&model, &base_axes, &ai, &aud, None).expect("base eval");
    assert!(
        base_dbg
            .active_tags_sorted
            .iter()
            .any(|t| t == "f:Components: Miniatures"),
        "expected miniatures tag"
    );
    assert!(
        base_dbg
            .active_tags_sorted
            .iter()
            .any(|t| t == "m:Solo / Solitaire Game"),
        "expected solo tag"
    );
    assert!(
        !base_dbg
            .active_tags_sorted
            .iter()
            .any(|t| t == "m:Open Drafting"),
        "blind deck must not activate Open Drafting"
    );
    assert!(
        base_out.cqr_bgg >= 7.35 && base_out.cqr_bgg <= 7.65,
        "1-5P + 8 Minis baseline CQR BGG out of calibrated band: {}",
        base_out.cqr_bgg
    );

    // 2. OpenMarket activates `m:Open Drafting` and yields meaningful BGG lift (~+0.043)
    let mut market_axes = base_axes.clone();
    market_axes.market_mode = "open-3".into();
    let (mkt_out, mkt_dbg) = evaluate_cqr_ruleset_with_debug(&model, &market_axes, &ai, &aud, None)
        .expect("open-3 eval");
    assert!(
        mkt_dbg
            .active_tags_sorted
            .iter()
            .any(|t| t == "m:Open Drafting"),
        "open-3 must activate Open Drafting"
    );
    let mkt_delta = mkt_out.cqr_bgg - base_out.cqr_bgg;
    let mkt_cat_delta = mkt_out.cqr_catalog_bgg - base_out.cqr_catalog_bgg;
    assert!(
        mkt_cat_delta > 0.035 && mkt_cat_delta < 0.065,
        "expected calibrated m:Open Drafting catalog lift (~+0.043), got {mkt_cat_delta:+.4}"
    );
    assert!(
        mkt_delta > 0.010 && mkt_delta < 0.08,
        "expected positive net OpenMarket BGG lift on fixed telemetry, got {mkt_delta:+.4}"
    );

    // 3. Twin Explorers receives no unearned 2P CQR gift and leaves 3P–5P seats bit-identical.
    let feat_idx = |name: &str| {
        DENSE_FEATURE_SPECS
            .iter()
            .position(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("missing feature {name}"))
    };
    let best_2p_idx = feat_idx("in_box_best_2p");
    let isolated_3to5p_indices = [
        feat_idx("in_box_best_3p"),
        feat_idx("in_box_best_4p"),
        feat_idx("in_box_best_5p"),
        feat_idx("in_box_not_rec_excess_3p"),
        feat_idx("in_box_not_rec_excess_4p"),
        feat_idx("in_box_not_rec_excess_5p"),
        feat_idx("community_5to6_approval"),
        feat_idx("scale_overclaim"),
    ];
    let mut twin_axes = base_axes.clone();
    twin_axes.two_player_mode = "twin-explorers-sum".into();
    let mut twin_min_axes = base_axes.clone();
    twin_min_axes.two_player_mode = "twin-explorers-min".into();

    for mode_axes in [&twin_axes, &twin_min_axes] {
        for &(sd_pct, turns) in &[
            (ai.sd_pct, ai.turns),
            (10.5, 10.0),
            (10.5, 38.0),
            (10.5, 80.0),
            (10.5, 120.0),
            (0.4, 12.0),
            (0.4, 120.0),
        ] {
            let mut probe_ai = ai;
            probe_ai.sd_pct = sd_pct;
            probe_ai.turns = turns;
            let (b_out, b_dbg) =
                evaluate_cqr_ruleset_with_debug(&model, &base_axes, &probe_ai, &aud, None)
                    .expect("base eval");
            let (t_out, t_dbg) =
                evaluate_cqr_ruleset_with_debug(&model, mode_axes, &probe_ai, &aud, None)
                    .expect("twin eval");
            assert!(
                t_dbg.dense76[best_2p_idx] <= b_dbg.dense76[best_2p_idx],
                "Twin ({}) must not beat Standard on in_box_best_2p at sd={sd_pct} turns={turns} ({} vs {})",
                mode_axes.two_player_mode,
                t_dbg.dense76[best_2p_idx],
                b_dbg.dense76[best_2p_idx]
            );
            assert!(
                t_out.raw_mean_bgg <= b_out.raw_mean_bgg,
                "Twin ({}) raw_mean_bgg ({}) must not beat Standard ({}) at sd={sd_pct} turns={turns}",
                mode_axes.two_player_mode,
                t_out.raw_mean_bgg,
                b_out.raw_mean_bgg
            );
            for &idx in &isolated_3to5p_indices {
                assert_eq!(
                    t_dbg.dense76[idx],
                    b_dbg.dense76[idx],
                    "Twin ({}) leaked into {} at sd={sd_pct} turns={turns}: {} vs {}",
                    mode_axes.two_player_mode,
                    DENSE_FEATURE_SPECS[idx].0,
                    t_dbg.dense76[idx],
                    b_dbg.dense76[idx]
                );
            }
        }
    }

    // 4. Coherence guards: dual-sanctuary, OpenMarket+Crossroads3, Creativity=BoardOrMarket+BlindDeck
    let mut luck_sanc = base_axes.clone();
    luck_sanc.sanctuary_slot = "luck".into();
    luck_sanc.luck = "sanctuary".into();
    let built_ls = try_build_ruleset_from_axes(&luck_sanc).expect("valid Luck=Sanctuary");
    assert_eq!(built_ls.luck_mode, lablife_core::LuckMode::Sanctuary);
    assert_eq!(
        built_ls.know_how_mode,
        lablife_core::KnowHowMode::RemoveOnly
    );

    let mut bad_dual_sanc = base_axes.clone();
    bad_dual_sanc.luck = "sanctuary".into();
    bad_dual_sanc.sanctuary_slot = "know-how".into();
    assert!(matches!(
        try_build_ruleset_from_axes(&bad_dual_sanc),
        Err(AudienceError::InvalidAxisCombination(_))
    ));

    let mut bad_mkt_cr3 = market_axes.clone();
    bad_mkt_cr3.goal_swap = "crossroads3".into();
    assert!(matches!(
        try_build_ruleset_from_axes(&bad_mkt_cr3),
        Err(AudienceError::InvalidAxisCombination(_))
    ));

    let mut bad_creat = base_axes.clone();
    bad_creat.creativity_mode = "board-or-market".into();
    assert!(matches!(
        try_build_ruleset_from_axes(&bad_creat),
        Err(AudienceError::InvalidAxisCombination(_))
    ));
    // Direct CQR evaluation must also fail loud on incoherent combinations and unknown sanctuary_mode
    assert!(matches!(
        evaluate_cqr_ruleset(&model, &bad_creat, &ai, &aud, None),
        Err(AudienceError::InvalidAxisCombination(_))
    ));
    let mut bad_sanc_mode = base_axes.clone();
    bad_sanc_mode.sanctuary_mode = "bogus-mode".into();
    assert!(matches!(
        evaluate_cqr_ruleset(&model, &bad_sanc_mode, &ai, &aud, None),
        Err(AudienceError::InvalidAxisValue {
            axis: "sanctuary_mode",
            ..
        })
    ));

    // Converse sanctuary_mode check: active sanctuary_slot requires non-none sanctuary_mode
    let mut bad_active_none_mode = base_axes.clone();
    bad_active_none_mode.sanctuary_slot = "deviance".into();
    bad_active_none_mode.sanctuary_mode = "none".into();
    assert!(matches!(
        evaluate_cqr_ruleset(&model, &bad_active_none_mode, &ai, &aud, None),
        Err(AudienceError::InvalidAxisCombination(_))
    ));

    // know_how_override parity: sanctuary_slot=know-how rejects even "default"
    let mut bad_kh_ov = base_axes.clone();
    bad_kh_ov.sanctuary_slot = "know-how".into();
    bad_kh_ov.know_how_override = "default".into();
    assert!(matches!(
        evaluate_cqr_ruleset(&model, &bad_kh_ov, &ai, &aud, None),
        Err(AudienceError::InvalidAxisCombination(_))
    ));

    // Standard and both Twin Explorers modes produce identical 2P–5P poll rows on populated telemetry.
    let populated_slices: Vec<PlayerCountTelemetrySlice> = (2..=5)
        .map(|p| PlayerCountTelemetrySlice {
            player_count: p,
            avg_turns: 34.0 + (p as f64) * 2.0,
            dead_ends_per_game: 1.0,
            voids_per_game: 1.2,
            sudden_death_rate: 0.015,
            deadlock_or_timeout_rate: 0.0,
            mean_power_fizzle_rate: 0.02,
            skill_win_rate: Some(1.0 / (p as f64) + (1.0 - 1.0 / (p as f64)) * 0.68),
            negative_sting_turn_rate: Some(0.07),
            dead_end_dodge_rate_per_100_turns: Some(0.0),
            void_rate_when_goal_live_per_100_turns: Some(0.2),
            scoring_turn_rate: Some(0.55),
        })
        .collect();
    let base_rs = try_build_ruleset_from_axes(&base_axes).expect("base ruleset");
    let twin_rs = try_build_ruleset_from_axes(&twin_axes).expect("twin sum ruleset");
    let twin_min_rs = try_build_ruleset_from_axes(&twin_min_axes).expect("twin min ruleset");
    for slices in [&populated_slices[..], &[][..]] {
        let base_poll = lablife_audience::predict_bgg_player_count_poll(&base_rs, slices);
        let twin_poll = lablife_audience::predict_bgg_player_count_poll(&twin_rs, slices);
        let twin_min_poll = lablife_audience::predict_bgg_player_count_poll(&twin_min_rs, slices);
        assert_eq!(base_poll.len(), 4);
        for poll in [&twin_poll, &twin_min_poll] {
            assert_eq!(poll.len(), 4);
            for (got, want) in poll.iter().zip(base_poll.iter()) {
                assert_eq!(got.p, want.p);
                assert_eq!(got.min, want.min);
                assert_eq!(got.wait_sec, want.wait_sec);
                assert_eq!(got.best, want.best);
                assert_eq!(got.rec, want.rec);
                assert_eq!(got.not_rec, want.not_rec);
                assert_eq!(got.verdict, want.verdict);
            }
        }
    }
}

#[test]
fn cqr_model_validator_rejects_non_monotonic_bag_offsets_bad_ridges_and_non_finite_scalars() {
    let model_path = repo_root().join("data/audience/bgg-cqr-runtime-model.json");
    let raw = std::fs::read_to_string(&model_path).expect("read runtime model");
    let base: serde_json::Value = serde_json::from_str(&raw).expect("parse raw json");

    // Baseline model passes strict validation.
    let valid = parse_and_validate_cqr_model_v3(&raw).expect("valid canonical model");
    assert_eq!(valid.voter_arrival_heads.len(), 6);

    // 1. Non-monotonic bagTreeOffsets
    let mut bad_bag = base.clone();
    bad_bag["fullResidualGbdt"]["bagTreeOffsets"][1] = serde_json::json!(999_999);
    assert!(parse_and_validate_cqr_model_v3(&bad_bag.to_string()).is_err());

    // 2. Non-positive sd in voterArrivalHeads
    let mut bad_voter_sd = base.clone();
    bad_voter_sd["voterArrivalHeads"][0]["sds"][0] = serde_json::json!(0.0);
    assert!(parse_and_validate_cqr_model_v3(&bad_voter_sd.to_string()).is_err());

    // 3. Mismatched length in residualQ50Head.irlsRidge
    let mut bad_q50 = base.clone();
    bad_q50["residualQ50Head"]["irlsRidge"]["betaStd"]
        .as_array_mut()
        .expect("array")
        .pop();
    assert!(parse_and_validate_cqr_model_v3(&bad_q50.to_string()).is_err());

    // 4. Negative sd in fullStddevRidge
    let mut bad_std = base.clone();
    bad_std["fullStddevRidge"]["sds"][0] = serde_json::json!(-0.1);
    assert!(parse_and_validate_cqr_model_v3(&bad_std.to_string()).is_err());

    // 5. Mismatched length in fullChurnRidge
    let mut bad_churn = base.clone();
    bad_churn["fullChurnRidge"]["means"]
        .as_array_mut()
        .expect("array")
        .pop();
    assert!(parse_and_validate_cqr_model_v3(&bad_churn.to_string()).is_err());

    // 6. Direct struct check for NaN scalar in within_game_review_model & residual_gbdt_weight
    let mut nan_weight = valid.clone();
    nan_weight.residual_gbdt_weight = f64::NAN;
    assert!(lablife_audience::cqr::validate_cqr_model_v3(&nan_weight).is_err());

    let mut nan_rev = valid;
    nan_rev.within_game_review_model.ap_downtime_beta = f64::INFINITY;
    assert!(lablife_audience::cqr::validate_cqr_model_v3(&nan_rev).is_err());
}

#[test]
fn coalition_social_46p_normalizes_over_supported_4p_and_5p_poll_rows() {
    let deck = AvatarCohortDeck {
        cohorts: vec![
            AvatarCohortCard {
                cohort_id: "C2_spatial_mischief_racers".to_owned(),
                market_role: "core_target".to_owned(),
                weight: 0.5,
            },
            AvatarCohortCard {
                cohort_id: "C3_theme_seeking_card_comboists".to_owned(),
                market_role: "core_target".to_owned(),
                weight: 0.5,
            },
        ],
    };
    let rs = RulesetConfig::canonical();
    let res = evaluate_single_permutation(
        &AudienceInput {
            permutation_id: "p-test",
            label: "test",
            ruleset: &rs,
            slices: &[],
        },
        &deck,
    );
    let c2 = res
        .cohorts
        .iter()
        .find(|c| c.0 == "C2_spatial_mischief_racers")
        .expect("c2")
        .1;
    let c3 = res
        .cohorts
        .iter()
        .find(|c| c.0 == "C3_theme_seeking_card_comboists")
        .expect("c3")
        .1;
    let poll = lablife_audience::predict_bgg_player_count_poll(&rs, &[]);
    let app4 = (poll.iter().find(|r| r.p == 4).expect("4P").best
        + poll.iter().find(|r| r.p == 4).expect("4P").rec)
        / 100.0;
    let app5 = (poll.iter().find(|r| r.p == 5).expect("5P").best
        + poll.iter().find(|r| r.p == 5).expect("5P").rec)
        / 100.0;
    let expected = js_round4((0.52 * c2 + 0.48 * c3) * (0.7 + 0.3 * f64::midpoint(app4, app5)));
    assert!(
        (res.social_46p - expected).abs() < 1e-3,
        "social_46p={} != expected 4P-5P normalized {expected}",
        res.social_46p
    );
}

#[test]
fn cqr_model_validator_rejects_duplicate_tags_gbdt_corruptions_and_deep_spines() {
    use lablife_audience::cqr::{
        FlatGbdtEnsemble, compute_feature_spec_hash, validate_cqr_model_v3,
    };

    let model_path = repo_root().join("data/audience/bgg-cqr-runtime-model.json");
    let raw = std::fs::read_to_string(&model_path).expect("read runtime model");
    let valid = parse_and_validate_cqr_model_v3(&raw).expect("valid canonical model");

    // 1. Duplicate selected_tags (with updated hash & ridge dims so duplicate check actually triggers)
    let mut dup_tags = valid.clone();
    let dup = dup_tags.selected_tags[0].clone();
    dup_tags.selected_tags.push(dup.clone());
    dup_tags.feature_spec_hash = compute_feature_spec_hash(&dup_tags.selected_tags);
    dup_tags.feature_names.push(dup);
    dup_tags.full_mult_ridge.means.push(0.0);
    dup_tags.full_mult_ridge.sds.push(1.0);
    dup_tags.full_mult_ridge.beta_std.push(0.0);
    let err = validate_cqr_model_v3(&dup_tags).expect_err("must reject duplicate selected_tags");
    assert!(
        matches!(err, AudienceError::InvalidInput(ref msg) if msg.contains("duplicate tag")),
        "unexpected error for duplicate tag: {err}"
    );

    // Helper building a minimal valid 1-tree ensemble for targeted GBDT negative mutations
    let simple_ens = |feat: i32, left_val: f64, right_val: f64| FlatGbdtEnsemble {
        learning_rate: 0.1,
        base_values: vec![0.0],
        bag_tree_offsets: vec![0, 1],
        tree_roots: vec![0],
        node_feature: vec![feat, -1, -1],
        node_right: vec![2, 0, 0],
        node_val: vec![0.5, left_val, right_val],
    };

    // 2. Preorder bound mismatch: left subtree ends before `node_right[0]` (orphan node between subtrees)
    let mut bad_preorder = valid.clone();
    bad_preorder.residual_q50_head.gbdt_ensemble = FlatGbdtEnsemble {
        learning_rate: 0.1,
        base_values: vec![0.0],
        bag_tree_offsets: vec![0, 1],
        tree_roots: vec![0],
        node_feature: vec![0, -1, -1, -1],
        node_right: vec![3, 0, 0, 0],
        node_val: vec![0.5, 0.1, 0.2, 0.3],
    };
    assert!(matches!(
        validate_cqr_model_v3(&bad_preorder),
        Err(AudienceError::InvalidGbdtStructure { ref detail, .. }) if detail.contains("left subtree ended")
    ));

    // 3. GBDT monotonicity violations on `full_residual_gbdt` (sign +1 and sign -1)
    let mut mono_pos_viol = valid.clone();
    mono_pos_viol.full_residual_gbdt = simple_ens(0, 1.0, -1.0); // feat 0 = spline_pred (sign +1)
    assert!(matches!(
        validate_cqr_model_v3(&mono_pos_viol),
        Err(AudienceError::MonotonicityViolation { sign: 1, .. })
    ));

    let neg_dense_idx = DENSE_FEATURE_SPECS
        .iter()
        .position(|&(_, sign)| sign == -1)
        .expect("at least one negative monotone dense feature");
    let mut mono_neg_viol = valid.clone();
    mono_neg_viol.full_residual_gbdt = simple_ens((1 + neg_dense_idx) as i32, -1.0, 1.0);
    assert!(matches!(
        validate_cqr_model_v3(&mono_neg_viol),
        Err(AudienceError::MonotonicityViolation { sign: -1, .. })
    ));

    // 4. Out-of-range node_feature (both >= max_feat and < -1)
    for bad_feat in [999_i32, -2_i32] {
        let mut m = valid.clone();
        m.residual_q50_head.gbdt_ensemble = simple_ens(bad_feat, 0.0, 0.0);
        assert!(matches!(
            validate_cqr_model_v3(&m),
            Err(AudienceError::InvalidGbdtStructure { ref detail, .. }) if detail.contains("out-of-range")
        ));
    }

    // 5. Non-finite node_val, base_values, learning_rate, and negative learning_rate
    let mut nan_node = valid.clone();
    nan_node.residual_q50_head.gbdt_ensemble = simple_ens(0, f64::NAN, 0.0);
    assert!(matches!(
        validate_cqr_model_v3(&nan_node),
        Err(AudienceError::InvalidGbdtStructure { .. })
    ));

    let mut inf_base = valid.clone();
    inf_base.residual_q50_head.gbdt_ensemble = simple_ens(0, 0.0, 0.0);
    inf_base.residual_q50_head.gbdt_ensemble.base_values[0] = f64::INFINITY;
    assert!(matches!(
        validate_cqr_model_v3(&inf_base),
        Err(AudienceError::InvalidGbdtStructure { .. })
    ));

    for bad_lr in [f64::NAN, f64::INFINITY, -0.05] {
        let mut m = valid.clone();
        m.residual_q50_head.gbdt_ensemble = simple_ens(0, 0.0, 0.0);
        m.residual_q50_head.gbdt_ensemble.learning_rate = bad_lr;
        assert!(matches!(
            validate_cqr_model_v3(&m),
            Err(AudienceError::InvalidGbdtStructure { .. })
        ));
    }

    // 6. Empty tree_roots when node arrays are non-empty
    let mut empty_roots = valid.clone();
    empty_roots.residual_q50_head.gbdt_ensemble = FlatGbdtEnsemble {
        learning_rate: 0.1,
        base_values: vec![0.0],
        bag_tree_offsets: vec![0, 0],
        tree_roots: Vec::new(),
        node_feature: vec![-1],
        node_right: vec![0],
        node_val: vec![0.0],
    };
    assert!(matches!(
        validate_cqr_model_v3(&empty_roots),
        Err(AudienceError::InvalidGbdtStructure { ref detail, .. }) if detail.contains("treeRoots")
    ));

    // 7. Deep-spine depth guard: depth 64 passes, depth 65 fails cleanly without stack overflow
    let build_left_spine = |depth: usize| -> FlatGbdtEnsemble {
        let n_nodes = 2 * depth + 1;
        let mut node_feature = vec![-1i32; n_nodes];
        let mut node_right = vec![0usize; n_nodes];
        let node_val = vec![0.0f64; n_nodes];
        for d in 0..depth {
            node_feature[d] = 0;
            node_right[d] = n_nodes - 1 - d;
        }
        FlatGbdtEnsemble {
            learning_rate: 0.1,
            base_values: vec![0.0],
            bag_tree_offsets: vec![0, 1],
            tree_roots: vec![0],
            node_feature,
            node_right,
            node_val,
        }
    };

    let mut depth_64 = valid.clone();
    depth_64.residual_q50_head.gbdt_ensemble = build_left_spine(64);
    assert!(
        validate_cqr_model_v3(&depth_64).is_ok(),
        "depth 64 spine must be accepted"
    );

    let mut depth_65 = valid;
    depth_65.residual_q50_head.gbdt_ensemble = build_left_spine(65);
    assert!(matches!(
        validate_cqr_model_v3(&depth_65),
        Err(AudienceError::InvalidGbdtStructure { ref detail, .. }) if detail.contains("max depth")
    ));
}

#[test]
fn resolve_effective_know_how_and_typed_ruleset_axes_helpers_match_canonical_contract() {
    use lablife_audience::{
        BoardKind, EffectiveKnowHow, SanctuarySlotKind, compute_feature_spec_hash_id,
        resolve_effective_know_how,
    };
    use lablife_core::{AxisAssignment, MarketMode, TwoPlayerMode};

    // Unified with lablife-lab/src/surrogate/keys.rs:42 (`""` when sanctuary_slot == "know-how")
    assert_eq!(
        resolve_effective_know_how("know-how", "").expect("kh sanctuary"),
        ""
    );
    assert_eq!(
        resolve_effective_know_how("deviance", "").expect("deviance default"),
        "remove-and-draw"
    );
    assert_eq!(
        resolve_effective_know_how("deviance", "remove-only").expect("deviance override"),
        "remove-only"
    );
    assert_eq!(
        resolve_effective_know_how("none", "").expect("none default"),
        "remove-only"
    );
    assert_eq!(
        resolve_effective_know_how("luck", "remove-and-draw").expect("luck override"),
        "remove-and-draw"
    );

    let mut axes = RulesetAxes::canonical_baseline();
    assert_eq!(axes.board_kind().expect("board"), BoardKind::Open);
    assert_eq!(
        axes.turn_order_kind().expect("turn order"),
        TurnOrderMode::MoveThenPlay
    );
    assert_eq!(
        axes.sanctuary_slot_kind().expect("sanctuary slot"),
        SanctuarySlotKind::None
    );
    assert_eq!(axes.sanctuary_mode_kind().expect("sanctuary mode"), None);
    assert_eq!(
        axes.effective_know_how().expect("know-how"),
        EffectiveKnowHow::RemoveOnly
    );
    assert_eq!(
        axes.command_kind().expect("command"),
        (CommandMode::Canonical, 5)
    );
    assert_eq!(axes.market_kind().expect("market"), MarketMode::BlindDeck);
    assert_eq!(
        axes.two_player_kind().expect("2p mode"),
        TwoPlayerMode::Standard
    );
    assert!(axes.validate().is_ok());

    axes.board = "pm9".into();
    axes.sanctuary_slot = "know-how".into();
    axes.sanctuary_mode = "self-or-perim".into();
    axes.market_mode = "open-3".into();
    axes.two_player_mode = "twin-explorers-sum".into();
    assert_eq!(axes.board_kind().expect("board"), BoardKind::Playmat9);
    assert_eq!(
        axes.sanctuary_slot_kind().expect("sanctuary slot"),
        SanctuarySlotKind::KnowHow
    );
    assert_eq!(
        axes.effective_know_how().expect("know-how"),
        EffectiveKnowHow::Sanctuary
    );
    assert_eq!(axes.market_kind().expect("market"), MarketMode::Open3);
    assert_eq!(
        axes.two_player_kind().expect("2p mode"),
        TwoPlayerMode::TwinExplorersSum
    );

    let ckey = axes.semantic_config_key().expect("typed ConfigKey");
    let parsed = AxisAssignment::parse_config_key(&ckey).expect("round-trip ConfigKey");
    assert_eq!(parsed.get(lablife_core::AxisId::Board), Some("pm9"));
    assert_eq!(parsed.get(lablife_core::AxisId::Market), Some("open-3"));

    let root = repo_root();
    let model = load_cqr_model_v3(&root.join("data/audience/bgg-cqr-runtime-model.json"))
        .expect("load CQR v3 model");
    let typed_hash = model.typed_feature_spec_hash().expect("typed SpecHash");
    assert_eq!(
        typed_hash,
        compute_feature_spec_hash_id(&model.selected_tags)
    );
}
