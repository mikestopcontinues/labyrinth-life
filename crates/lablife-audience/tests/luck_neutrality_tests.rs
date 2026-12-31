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

fn live_mean_ai() -> CqrTelemetryInput {
    CqrTelemetryInput {
        skill: 83.4,
        pacing: 99.5,
        arc: 90.0,
        fairness: 81.5,
        turns: 37.6,
        p95: 57.4,
        sd_pct: 0.1,
        loss_pct: 7.0,
        ded: 0.0,
        vl: 0.14,
        avg_n: 30.0,
        scoring_rate: Some(0.47),
    }
}

fn live_mean_aud() -> CqrAudienceSummaryInput {
    CqrAudienceSummaryInput {
        loss_aversion: 0.02,
        teach_min: None,
        play_time_min: None,
    }
}

fn base_axes(luck: &str) -> RulesetAxes {
    RulesetAxes {
        board: "open".to_owned(),
        turn_order: "choice".to_owned(),
        hazards: "physical-only".to_owned(),
        void_rule: "optional-swap".to_owned(),
        hazard_move: "stop".to_owned(),
        luck: luck.to_owned(),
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

fn sample_slices() -> Vec<PlayerCountTelemetrySlice> {
    (2..=5)
        .map(|p| PlayerCountTelemetrySlice {
            player_count: p,
            avg_turns: 34.0 + (p as f64) * 1.5,
            dead_ends_per_game: 1.4,
            voids_per_game: 1.2,
            sudden_death_rate: 0.01,
            deadlock_or_timeout_rate: 0.0,
            mean_power_fizzle_rate: 0.03,
            skill_win_rate: Some(1.0 / (p as f64) + (1.0 - 1.0 / (p as f64)) * 0.65),
            negative_sting_turn_rate: Some(0.06),
            dead_end_dodge_rate_per_100_turns: Some(0.0),
            void_rate_when_goal_live_per_100_turns: Some(0.2),
            scoring_turn_rate: Some(0.47),
        })
        .collect()
}

#[test]
fn draw3_draw2_and_replace_hand_are_bit_identical_on_fixed_telemetry() {
    let model = load_cqr_model_v3(&repo_root().join("data/audience/bgg-cqr-runtime-model.json"))
        .expect("load CQR model");
    assert!(
        model.fingerprint().contains(PROJECTION_VERSION),
        "fingerprint `{}` must contain `{PROJECTION_VERSION}`",
        model.fingerprint()
    );
    let ai = live_mean_ai();
    let aud = live_mean_aud();
    let slices = sample_slices();

    let (d3_out, d3_dbg) =
        evaluate_cqr_ruleset_with_debug(&model, &base_axes("draw3-keep3"), &ai, &aud, None)
            .expect("d3 eval");
    let d3_fast =
        evaluate_cqr_ruleset(&model, &base_axes("draw3-keep3"), &ai, &aud, None).expect("d3 fast");
    let d3_mean =
        evaluate_cqr_mean_bgg(&model, &base_axes("draw3-keep3"), &ai, &aud).expect("d3 mean");
    let d3_rs = try_build_ruleset_from_axes(&base_axes("draw3-keep3")).expect("d3 rs");
    let d3_poll = predict_bgg_player_count_poll(&d3_rs, &slices);
    let d3_diag = compute_deduction_and_teach_diagnostics(&d3_rs, &slices);
    let d3_prof =
        translate_telemetry_to_design_profile("d3", "d3", &d3_rs, &slices, &d3_diag, &d3_poll);

    for luck in ["draw2-keep3", "replace-hand"] {
        let axes = base_axes(luck);
        let (out, dbg) = evaluate_cqr_ruleset_with_debug(&model, &axes, &ai, &aud, None)
            .unwrap_or_else(|e| panic!("{luck} failed: {e}"));
        let fast = evaluate_cqr_ruleset(&model, &axes, &ai, &aud, None).expect("fast");
        let mean = evaluate_cqr_mean_bgg(&model, &axes, &ai, &aud).expect("mean");
        assert_eq!(mean.to_bits(), d3_mean.to_bits(), "{luck} mean_bgg drifted");
        assert_eq!(
            fast.raw_mean_bgg.to_bits(),
            d3_fast.raw_mean_bgg.to_bits(),
            "{luck} fast raw_mean_bgg drifted"
        );
        assert_eq!(
            out.raw_mean_bgg.to_bits(),
            d3_out.raw_mean_bgg.to_bits(),
            "{luck} debug raw_mean_bgg drifted"
        );
        assert_eq!(
            out.cqr_catalog_bgg.to_bits(),
            d3_out.cqr_catalog_bgg.to_bits(),
            "{luck} cqr_catalog_bgg drifted"
        );
        assert_eq!(
            out.cqr_exec_delta.to_bits(),
            d3_out.cqr_exec_delta.to_bits(),
            "{luck} cqr_exec_delta drifted"
        );
        assert_eq!(dbg.dense76, d3_dbg.dense76, "{luck} dense76 drifted");
        assert_eq!(dbg.active_tags_sorted, d3_dbg.active_tags_sorted);

        let rs = try_build_ruleset_from_axes(&axes).expect("rs");
        let poll = predict_bgg_player_count_poll(&rs, &slices);
        let diag = compute_deduction_and_teach_diagnostics(&rs, &slices);
        let prof = translate_telemetry_to_design_profile(luck, luck, &rs, &slices, &diag, &poll);
        assert_eq!(
            prof.agency_control.to_bits(),
            d3_prof.agency_control.to_bits(),
            "{luck} coalition agency_control drifted"
        );
        assert_eq!(
            prof.arbitrary_chaos_risk.to_bits(),
            d3_prof.arbitrary_chaos_risk.to_bits(),
            "{luck} coalition arbitrary_chaos_risk drifted"
        );
        assert_eq!(
            prof.weight.to_bits(),
            d3_prof.weight.to_bits(),
            "{luck} coalition weight drifted"
        );
        assert_eq!(
            prof.play_time_minutes_exact.to_bits(),
            d3_prof.play_time_minutes_exact.to_bits(),
            "{luck} coalition play_time_minutes_exact drifted"
        );
        assert_eq!(
            prof.multi_use_card_combo.to_bits(),
            d3_prof.multi_use_card_combo.to_bits(),
            "{luck} coalition multi_use_card_combo drifted"
        );
    }
}

#[test]
fn sanctuary_luck_and_top_deck_power_reflect_only_honest_mechanics() {
    let model = load_cqr_model_v3(&repo_root().join("data/audience/bgg-cqr-runtime-model.json"))
        .expect("load CQR model");
    let ai = live_mean_ai();
    let aud = live_mean_aud();
    let slices = sample_slices();

    let d3_axes = base_axes("draw3-keep3");
    let (d3_out, d3_dbg) =
        evaluate_cqr_ruleset_with_debug(&model, &d3_axes, &ai, &aud, None).expect("d3");
    let d3_rs = try_build_ruleset_from_axes(&d3_axes).expect("d3 rs");
    let d3_poll = predict_bgg_player_count_poll(&d3_rs, &slices);
    let d3_diag = compute_deduction_and_teach_diagnostics(&d3_rs, &slices);
    let d3_prof =
        translate_telemetry_to_design_profile("d3", "d3", &d3_rs, &slices, &d3_diag, &d3_poll);

    // 1. sanctuary_slot=luck (remove-only) loses zero luck_filter points and shares the uniform
    // 0.14 sanctuary teach tax; delta is strictly m:Map Reduction (-0.02335) + -1.2s/turn speed.
    let mut sl_axes = d3_axes.clone();
    sl_axes.sanctuary_slot = "luck".to_owned();
    sl_axes.luck = "sanctuary".to_owned();
    sl_axes.know_how_override = "remove-only".to_owned();
    let (sl_out, sl_dbg) =
        evaluate_cqr_ruleset_with_debug(&model, &sl_axes, &ai, &aud, None).expect("sanc luck");
    let sl_delta = sl_out.raw_mean_bgg - d3_out.raw_mean_bgg;
    assert!(
        (-0.025..=-0.010).contains(&sl_delta),
        "sanc=luck vs draw3 delta {sl_delta:+.5} outside [-0.025, -0.010]"
    );
    let tag_diff: Vec<&String> = sl_dbg
        .active_tags_sorted
        .iter()
        .filter(|t| !d3_dbg.active_tags_sorted.contains(t))
        .collect();
    assert_eq!(tag_diff, vec!["m:Map Reduction"]);

    let sl_rs = try_build_ruleset_from_axes(&sl_axes).expect("sl rs");
    let sl_poll = predict_bgg_player_count_poll(&sl_rs, &slices);
    let sl_diag = compute_deduction_and_teach_diagnostics(&sl_rs, &slices);
    let sl_prof =
        translate_telemetry_to_design_profile("sl", "sl", &sl_rs, &slices, &sl_diag, &sl_poll);
    assert_eq!(
        sl_prof.agency_control.to_bits(),
        d3_prof.agency_control.to_bits(),
        "sanc=luck coalition agency_control drifted"
    );
    assert_eq!(
        sl_prof.arbitrary_chaos_risk.to_bits(),
        d3_prof.arbitrary_chaos_risk.to_bits(),
        "sanc=luck coalition arbitrary_chaos_risk drifted"
    );
    assert!(
        sl_prof.play_time_minutes_exact < d3_prof.play_time_minutes_exact,
        "sanc=luck must carry the -1.2s/turn speed credit in coalition profile"
    );
    assert_eq!(
        sl_diag.estimated_teach_minutes.to_bits(),
        d3_diag.estimated_teach_minutes.to_bits(),
        "sanc=luck and sanc=know-how must share uniform 0.14 teach tax"
    );

    // 2. top-deck-power retains its light chaos (0.015) + teach (0.10) guard and zero combo bonus.
    let td_axes = base_axes("top-deck-power");
    let (td_out, td_dbg) =
        evaluate_cqr_ruleset_with_debug(&model, &td_axes, &ai, &aud, None).expect("top deck");
    let td_delta = td_out.raw_mean_bgg - d3_out.raw_mean_bgg;
    assert!(
        (-0.020..=-0.008).contains(&td_delta),
        "top-deck-power vs draw3 delta {td_delta:+.5} outside [-0.020, -0.008]"
    );
    assert_eq!(td_dbg.active_tags_sorted, d3_dbg.active_tags_sorted);

    let td_rs = try_build_ruleset_from_axes(&td_axes).expect("td rs");
    let td_poll = predict_bgg_player_count_poll(&td_rs, &slices);
    let td_diag = compute_deduction_and_teach_diagnostics(&td_rs, &slices);
    let td_prof =
        translate_telemetry_to_design_profile("td", "td", &td_rs, &slices, &td_diag, &td_poll);
    assert_eq!(
        td_prof.agency_control.to_bits(),
        d3_prof.agency_control.to_bits()
    );
    assert_eq!(
        td_prof.multi_use_card_combo.to_bits(),
        d3_prof.multi_use_card_combo.to_bits(),
        "top-deck-power must not receive an unearned coalition multi_use_card_combo boost"
    );
    assert!(
        ((td_prof.arbitrary_chaos_risk - d3_prof.arbitrary_chaos_risk) - 0.015).abs() < 1e-4,
        "top-deck-power chaos delta {} != 0.015",
        td_prof.arbitrary_chaos_risk - d3_prof.arbitrary_chaos_risk
    );
}

#[test]
fn ricochet_sanctuary_none_and_solo_narrative_carry_no_unjustified_priors() {
    let model = load_cqr_model_v3(&repo_root().join("data/audience/bgg-cqr-runtime-model.json"))
        .expect("load CQR model");
    let ai = live_mean_ai();
    let aud = live_mean_aud();
    let slices = sample_slices();

    let d3_axes = base_axes("draw3-keep3");
    let (d3_out, _) =
        evaluate_cqr_ruleset_with_debug(&model, &d3_axes, &ai, &aud, None).expect("d3");
    let d3_rs = try_build_ruleset_from_axes(&d3_axes).expect("d3 rs");
    let d3_poll = predict_bgg_player_count_poll(&d3_rs, &slices);
    let d3_diag = compute_deduction_and_teach_diagnostics(&d3_rs, &slices);
    let d3_prof =
        translate_telemetry_to_design_profile("d3", "d3", &d3_rs, &slices, &d3_diag, &d3_poll);

    // 1. ricochet carries only honest bounce clutter (no blind-void agency/chaos hit)
    let mut rc_axes = d3_axes.clone();
    rc_axes.hazard_move = "ricochet".to_owned();
    let (rc_out, _) =
        evaluate_cqr_ruleset_with_debug(&model, &rc_axes, &ai, &aud, None).expect("ricochet");
    let rc_delta = rc_out.raw_mean_bgg - d3_out.raw_mean_bgg;
    assert!(
        (-0.020..=-0.008).contains(&rc_delta),
        "ricochet vs stop delta {rc_delta:+.5} outside [-0.020, -0.008] (clutter-only)"
    );
    let rc_rs = try_build_ruleset_from_axes(&rc_axes).expect("rc rs");
    let rc_poll = predict_bgg_player_count_poll(&rc_rs, &slices);
    let rc_diag = compute_deduction_and_teach_diagnostics(&rc_rs, &slices);
    let rc_prof =
        translate_telemetry_to_design_profile("rc", "rc", &rc_rs, &slices, &rc_diag, &rc_poll);
    assert_eq!(
        rc_prof.agency_control.to_bits(),
        d3_prof.agency_control.to_bits(),
        "ricochet must not penalize coalition agency_control"
    );
    assert_eq!(
        rc_prof.arbitrary_chaos_risk.to_bits(),
        d3_prof.arbitrary_chaos_risk.to_bits(),
        "ricochet must not penalize coalition arbitrary_chaos_risk"
    );

    // 2. sanc=none (remove-only) drops from -0.090 to ~-0.056 (m:Map Reduction + modest guard)
    let mut sn_axes = d3_axes;
    sn_axes.sanctuary_slot = "none".to_owned();
    sn_axes.sanctuary_mode = "none".to_owned();
    sn_axes.know_how_override = "remove-only".to_owned();
    let (sn_out, _) =
        evaluate_cqr_ruleset_with_debug(&model, &sn_axes, &ai, &aud, None).expect("sanc none");
    let sn_delta = sn_out.raw_mean_bgg - d3_out.raw_mean_bgg;
    assert!(
        (-0.068..=-0.042).contains(&sn_delta),
        "sanc=none vs know-how delta {sn_delta:+.5} outside [-0.068, -0.042]"
    );

    // 3. All 7 named solo archetypes share uniform narrative_hook = 0.76; unknown falls back to 0.65.
    let mk_solo = |arch: &str| lablife_audience::SoloEvalProfileInput {
        archetype: arch.to_owned(),
        label: arch.to_owned(),
        sk: 85.0,
        dr: 85.0,
        tn: 90.0,
        ae: 85.0,
        sf: 80.0,
        mn: 85.0,
        win_rate: 0.44,
        avg_turns: 16.0,
        pure_rotary_rate: 0.20,
        stall_rotary_rate: 0.02,
        extra_rules_count: 2,
    };
    let sh = lablife_audience::build_solo_mode_profile(&mk_solo("shadow-hunt"));
    for arch in [
        "usurpers-wake",
        "the-other-you",
        "patron-tour",
        "the-ferryman",
        "no-honor-among-thieves",
        "devils-arithmetic",
    ] {
        let p = lablife_audience::build_solo_mode_profile(&mk_solo(arch));
        assert_eq!(
            p.narrative_hook.to_bits(),
            sh.narrative_hook.to_bits(),
            "{arch} narrative_hook drifted from shadow-hunt"
        );
    }
    assert_eq!(sh.narrative_hook, 0.76);
    let fallback = lablife_audience::build_solo_mode_profile(&mk_solo("unknown-archetype"));
    assert_eq!(fallback.narrative_hook, 0.65);
}
