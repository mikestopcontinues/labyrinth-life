#![allow(clippy::expect_used)]

use lablife_audience::{
    CqrAudienceSummaryInput, CqrTelemetryInput, PROJECTION_VERSION, PlayerCountTelemetrySlice,
    RulesetAxes, compute_deduction_and_teach_diagnostics, evaluate_cqr_mean_bgg,
    evaluate_cqr_ruleset, evaluate_cqr_ruleset_with_debug, load_cqr_model_v3,
    predict_bgg_player_count_poll, translate_telemetry_to_design_profile,
    try_build_ruleset_from_axes,
};
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
        .to_path_buf()
}

fn sample_ai() -> CqrTelemetryInput {
    CqrTelemetryInput {
        skill: 84.0,
        pacing: 92.0,
        arc: 85.0,
        fairness: 86.0,
        turns: 36.0,
        p95: 56.0,
        sd_pct: 1.0,
        loss_pct: 7.0,
        ded: 0.0,
        vl: 0.25,
        avg_n: 64.0,
        scoring_rate: Some(0.58),
    }
}

fn sample_aud() -> CqrAudienceSummaryInput {
    CqrAudienceSummaryInput {
        loss_aversion: 0.05,
        teach_min: None,
        play_time_min: None,
    }
}

fn base_axes(board: &str) -> RulesetAxes {
    RulesetAxes {
        board: board.to_owned(),
        turn_order: "choice".to_owned(),
        hazards: "physical-only".to_owned(),
        void_rule: "optional-swap".to_owned(),
        hazard_move: "stop".to_owned(),
        luck: "draw2-keep3".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        command: "hijack3".to_owned(),
        move_steps: "5".to_owned(),
        power_use: "optional".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "draw2-pick1".to_owned(),
        ..Default::default()
    }
}

#[test]
fn playmat_boards_carry_no_unjustified_cqr_advantage_and_share_modular_board_tag() {
    let model = load_cqr_model_v3(&repo_root().join("data/audience/bgg-cqr-runtime-model.json"))
        .expect("load CQR model");
    assert!(
        model.fingerprint().contains(PROJECTION_VERSION),
        "fingerprint `{}` must contain `{PROJECTION_VERSION}`",
        model.fingerprint()
    );

    let ai = sample_ai();
    let aud = sample_aud();
    let mut results = Vec::new();
    for board in ["open", "pm9", "pm18"] {
        let axes = base_axes(board);
        let (out, dbg) = evaluate_cqr_ruleset_with_debug(&model, &axes, &ai, &aud, None)
            .expect("debug evaluation");
        assert!(
            dbg.active_tags_sorted
                .iter()
                .any(|t| t == "m:Modular Board"),
            "{board} must include m:Modular Board"
        );
        let fast = evaluate_cqr_ruleset(&model, &axes, &ai, &aud, None).expect("fast eval");
        let mean_only = evaluate_cqr_mean_bgg(&model, &axes, &ai, &aud).expect("mean-only eval");
        assert_eq!(mean_only.to_bits(), fast.raw_mean_bgg.to_bits());
        assert!(
            (fast.raw_mean_bgg - out.raw_mean_bgg).abs() < 1e-12,
            "{board} fast/debug mismatch"
        );
        results.push((board, out));
    }

    let open = &results[0].1;
    let pm9 = &results[1].1;
    let pm18 = &results[2].1;
    assert!(
        pm9.raw_mean_bgg <= open.raw_mean_bgg,
        "pm9 ({}) must not beat open ({}) on identical telemetry",
        pm9.raw_mean_bgg,
        open.raw_mean_bgg
    );
    assert!(
        pm18.raw_mean_bgg <= open.raw_mean_bgg,
        "pm18 ({}) must not beat open ({}) on identical telemetry",
        pm18.raw_mean_bgg,
        open.raw_mean_bgg
    );

    // Also confirm across play-then-move / canonical hazards baseline.
    let mut alt_open = base_axes("open");
    alt_open.turn_order = "play-then-move".to_owned();
    alt_open.hazards = "canonical".to_owned();
    alt_open.sanctuary_slot = "none".to_owned();
    alt_open.sanctuary_mode = "none".to_owned();
    alt_open.command = "pos3".to_owned();
    let mut alt_pm9 = alt_open.clone();
    alt_pm9.board = "pm9".to_owned();
    let mut alt_pm18 = alt_open.clone();
    alt_pm18.board = "pm18".to_owned();
    let b_open = evaluate_cqr_mean_bgg(&model, &alt_open, &ai, &aud).expect("alt open");
    let b_pm9 = evaluate_cqr_mean_bgg(&model, &alt_pm9, &ai, &aud).expect("alt pm9");
    let b_pm18 = evaluate_cqr_mean_bgg(&model, &alt_pm18, &ai, &aud).expect("alt pm18");
    assert!(b_pm9 <= b_open && b_pm18 <= b_open);
}

#[test]
fn coalition_profile_and_poll_remove_playmat_craft_speed_and_weight_bonuses() {
    let slices: Vec<PlayerCountTelemetrySlice> = (2..=5)
        .map(|p| PlayerCountTelemetrySlice {
            player_count: p,
            avg_turns: 34.0,
            dead_ends_per_game: 1.4,
            voids_per_game: 1.2,
            sudden_death_rate: 0.01,
            deadlock_or_timeout_rate: 0.0,
            mean_power_fizzle_rate: 0.03,
            skill_win_rate: Some(0.65),
            negative_sting_turn_rate: Some(0.06),
            dead_end_dodge_rate_per_100_turns: Some(0.0),
            void_rate_when_goal_live_per_100_turns: Some(0.2),
            scoring_turn_rate: Some(0.55),
        })
        .collect();

    let rs_open = try_build_ruleset_from_axes(&base_axes("open")).expect("open");
    let rs_pm9 = try_build_ruleset_from_axes(&base_axes("pm9")).expect("pm9");
    let rs_pm18 = try_build_ruleset_from_axes(&base_axes("pm18")).expect("pm18");

    let poll_open = predict_bgg_player_count_poll(&rs_open, &slices);
    let poll_pm9 = predict_bgg_player_count_poll(&rs_pm9, &slices);
    let poll_pm18 = predict_bgg_player_count_poll(&rs_pm18, &slices);
    for (o, p) in poll_open.iter().zip(poll_pm9.iter()) {
        assert_eq!(o.wait_sec, p.wait_sec);
        assert_eq!(o.min, p.min);
    }

    let prof_for = |id: &str, rs: &_, poll: &_| {
        let diag = compute_deduction_and_teach_diagnostics(rs, &slices);
        translate_telemetry_to_design_profile(id, id, rs, &slices, &diag, poll)
    };
    let p_open = prof_for("open", &rs_open, &poll_open);
    let p_pm9 = prof_for("pm9", &rs_pm9, &poll_pm9);
    let p_pm18 = prof_for("pm18", &rs_pm18, &poll_pm18);

    assert_eq!(p_open.craft_visual_presence, 0.9);
    assert_eq!(p_pm9.craft_visual_presence, 0.9);
    assert_eq!(p_pm18.craft_visual_presence, 0.9);
    assert_eq!(p_open.ergonomic_legibility, p_pm9.ergonomic_legibility);
    assert_eq!(p_open.weight, p_pm9.weight);
    assert_eq!(
        p_open.play_time_minutes_exact,
        p_pm9.play_time_minutes_exact
    );
    assert_eq!(
        p_open.play_time_minutes_exact,
        p_pm18.play_time_minutes_exact
    );
}
