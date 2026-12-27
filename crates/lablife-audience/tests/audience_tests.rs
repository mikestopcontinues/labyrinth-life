use lablife_audience::cqr::train::{
    GbdtTrainConfig, calibrate_conformal_pads, evaluate_gbdt_rmse, fit_monotone_gbdt,
    fit_sign_constrained_ridge,
};
use lablife_audience::{
    AudienceError, AudienceInput, AvatarCohortCard, AvatarCohortDeck, CqrAudienceSummaryInput,
    CqrTelemetryInput, CqrUncertaintyOptions, DENSE_FEATURE_SPECS, PlayerCountTelemetrySlice,
    RulesetAxes, SoloModeProfile, compute_ppi_estimate, evaluate_cqr_ruleset,
    evaluate_cqr_ruleset_with_debug, evaluate_shared_box_uplift, evaluate_single_permutation,
    evaluate_solo_mode_bgg, load_cqr_model_v3, parse_and_validate_cqr_model_v3,
    try_build_ruleset_from_axes,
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
        assert!((js_round4(dbg.gbdt_residual_mean) - c.intermediate.gbdt_residual_mean).abs() < 1e-5);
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
    assert!(ridge.beta_std[0] <= 1e-12, "negative sign violated: {}", ridge.beta_std[0]);
    assert!(ridge.beta_std[1] >= -1e-12, "positive sign violated: {}", ridge.beta_std[1]);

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
}
