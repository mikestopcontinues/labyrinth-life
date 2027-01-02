#![allow(clippy::expect_used, clippy::panic)]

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
        hazard_move: "stop".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "draw2-pick1".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        luck: luck.to_owned(),
        philosophy_mode: "discard-blind-top".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "white-only".to_owned(),
        charm_mode: "flip-only".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "on".to_owned(),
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
        assert_eq!(fast.raw_mean_bgg.to_bits(), d3_fast.raw_mean_bgg.to_bits());
        assert_eq!(out.raw_mean_bgg.to_bits(), d3_out.raw_mean_bgg.to_bits());
        assert_eq!(dbg.dense76, d3_dbg.dense76);
        assert_eq!(dbg.active_tags_sorted, d3_dbg.active_tags_sorted);

        let rs = try_build_ruleset_from_axes(&axes).expect("rs");
        let poll = predict_bgg_player_count_poll(&rs, &slices);
        let diag = compute_deduction_and_teach_diagnostics(&rs, &slices);
        let prof = translate_telemetry_to_design_profile(luck, luck, &rs, &slices, &diag, &poll);
        assert_eq!(
            prof.agency_control.to_bits(),
            d3_prof.agency_control.to_bits()
        );
        assert_eq!(
            prof.arbitrary_chaos_risk.to_bits(),
            d3_prof.arbitrary_chaos_risk.to_bits()
        );
        assert_eq!(prof.weight.to_bits(), d3_prof.weight.to_bits());
        assert_eq!(
            prof.play_time_minutes_exact.to_bits(),
            d3_prof.play_time_minutes_exact.to_bits()
        );
    }
}

#[test]
fn sanctuary_luck_philosophy_and_new_v13_options_stay_honestly_neutral() {
    let model = load_cqr_model_v3(&repo_root().join("data/audience/bgg-cqr-runtime-model.json"))
        .expect("load CQR model");
    let ai = live_mean_ai();
    let aud = live_mean_aud();
    let slices = sample_slices();

    let d3_axes = base_axes("draw3-keep3");
    let (d3_out, d3_dbg) =
        evaluate_cqr_ruleset_with_debug(&model, &d3_axes, &ai, &aud, None).expect("d3");
    let d3_mean = evaluate_cqr_mean_bgg(&model, &d3_axes, &ai, &aud).expect("d3 mean");
    let d3_rs = try_build_ruleset_from_axes(&d3_axes).expect("d3 rs");
    let d3_poll = predict_bgg_player_count_poll(&d3_rs, &slices);
    let d3_diag = compute_deduction_and_teach_diagnostics(&d3_rs, &slices);
    let d3_prof =
        translate_telemetry_to_design_profile("d3", "d3", &d3_rs, &slices, &d3_diag, &d3_poll);

    // 1. sanctuary_slot=luck & philosophy both keep uniform 0.14 teach tax and add m:Map Reduction.
    let mut sl_axes = d3_axes.clone();
    sl_axes.sanctuary_slot = "luck".to_owned();
    sl_axes.luck = "sanctuary".to_owned();
    let (sl_out, sl_dbg) =
        evaluate_cqr_ruleset_with_debug(&model, &sl_axes, &ai, &aud, None).expect("sanc luck");
    let sl_delta = sl_out.raw_mean_bgg - d3_out.raw_mean_bgg;
    assert!((-0.025..=-0.010).contains(&sl_delta));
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
    assert!(sl_prof.play_time_minutes_exact < d3_prof.play_time_minutes_exact);
    assert_eq!(
        sl_diag.estimated_teach_minutes.to_bits(),
        d3_diag.estimated_teach_minutes.to_bits()
    );

    let mut ph_axes = d3_axes.clone();
    ph_axes.sanctuary_slot = "philosophy".to_owned();
    ph_axes.philosophy_mode = "sanctuary".to_owned();
    let (ph_out, ph_dbg) =
        evaluate_cqr_ruleset_with_debug(&model, &ph_axes, &ai, &aud, None).expect("sanc phil");
    assert!(
        ph_dbg
            .active_tags_sorted
            .iter()
            .any(|t| t == "m:Map Reduction")
    );
    let ph_rs = try_build_ruleset_from_axes(&ph_axes).expect("ph rs");
    let ph_diag = compute_deduction_and_teach_diagnostics(&ph_rs, &slices);
    assert_eq!(
        ph_diag.estimated_teach_minutes.to_bits(),
        d3_diag.estimated_teach_minutes.to_bits()
    );
    assert!(
        (-0.026..=-0.015).contains(&(ph_out.raw_mean_bgg - d3_out.raw_mean_bgg)),
        "sanc=philosophy delta must reflect only m:Map Reduction"
    );

    // 2. All 5 Sanctuary scopes are bit-identical on fixed telemetry.
    for sm in [
        "self-and-perim",
        "card-only",
        "self-or-card",
        "self-and-card",
    ] {
        let mut ax = d3_axes.clone();
        ax.sanctuary_mode = sm.to_owned();
        assert_eq!(
            evaluate_cqr_mean_bgg(&model, &ax, &ai, &aud)
                .expect("scope eval")
                .to_bits(),
            d3_mean.to_bits(),
            "sanctuary_mode={sm} drifted"
        );
    }

    // 3. Stealth, Charm, and non-Sanctuary Philosophy variants follow strict monotonic
    //    CognitiveOverhead ordering (no unpriced peeking, memory, or conditional clauses).
    let mut prev_st = d3_mean;
    for st in ["same-card-only", "local-teleport", "white-or-same-card"] {
        let mut ax = d3_axes.clone();
        ax.stealth_mode = st.to_owned();
        let val = evaluate_cqr_mean_bgg(&model, &ax, &ai, &aud).expect("stealth eval");
        assert!(
            val < prev_st,
            "stealth_mode={st} ({val}) must sit strictly below previous ({prev_st})"
        );
        prev_st = val;
    }
    let mut prev_ca = d3_mean;
    for ca in ["flip-and-peek", "peek-and-swap"] {
        let mut ax = d3_axes.clone();
        ax.charm_mode = ca.to_owned();
        let val = evaluate_cqr_mean_bgg(&model, &ax, &ai, &aud).expect("charm eval");
        assert!(
            val < prev_ca,
            "charm_mode={ca} ({val}) must sit strictly below previous ({prev_ca})"
        );
        prev_ca = val;
    }
    // Philosophy variants matched to Void goal_swap=draw2-pick1 remove the Void!=Phil overlap
    // (0.10), while discard-blind-top carries overlap 0.10; keep-goal-hand adds memory load.
    let mut ph_d2 = d3_axes.clone();
    ph_d2.philosophy_mode = "discard-draw2-pick1".to_owned();
    let ph_d2_mean = evaluate_cqr_mean_bgg(&model, &ph_d2, &ai, &aud).expect("ph d2");
    assert!(
        ph_d2_mean > d3_mean,
        "matching Philosophy to Void goal_swap=draw2-pick1 reduces clause overlap"
    );
    let mut prev_ph = ph_d2_mean;
    for ph in ["discard-draw1-hand", "keep-goal-hand"] {
        let mut ax = d3_axes.clone();
        ax.philosophy_mode = ph.to_owned();
        let val = evaluate_cqr_mean_bgg(&model, &ax, &ai, &aud).expect("philosophy eval");
        assert!(
            val < prev_ph,
            "philosophy_mode={ph} ({val}) must sit strictly below previous ({prev_ph})"
        );
        prev_ph = val;
    }

    // 4. goal_swap=draw1-pick-hand and keep-goal-hand price incremental teach/memory overhead
    //    strictly above blind-top on both CQR and Coalition (no free agency/chaos bonuses).
    let mut bt_axes = d3_axes.clone();
    bt_axes.goal_swap = "blind-top".to_owned();
    bt_axes.philosophy_mode = "discard-blind-top".to_owned();
    let bt_mean = evaluate_cqr_mean_bgg(&model, &bt_axes, &ai, &aud).expect("bt");
    let bt_rs = try_build_ruleset_from_axes(&bt_axes).expect("bt rs");
    let bt_diag = compute_deduction_and_teach_diagnostics(&bt_rs, &slices);
    let bt_poll = predict_bgg_player_count_poll(&bt_rs, &slices);
    let bt_prof =
        translate_telemetry_to_design_profile("bt", "bt", &bt_rs, &slices, &bt_diag, &bt_poll);
    let mut prev_gs_tm = bt_diag.estimated_teach_minutes;
    let mut prev_gs_cqr = bt_mean;
    for gs in ["draw1-pick-hand", "keep-goal-hand"] {
        let mut gs_axes = bt_axes.clone();
        gs_axes.goal_swap = gs.to_owned();
        let gs_mean = evaluate_cqr_mean_bgg(&model, &gs_axes, &ai, &aud).expect(gs);
        let gs_rs = try_build_ruleset_from_axes(&gs_axes).expect("gs rs");
        let gs_diag = compute_deduction_and_teach_diagnostics(&gs_rs, &slices);
        let gs_poll = predict_bgg_player_count_poll(&gs_rs, &slices);
        let gs_prof =
            translate_telemetry_to_design_profile(gs, gs, &gs_rs, &slices, &gs_diag, &gs_poll);
        assert!(
            gs_diag.estimated_teach_minutes > prev_gs_tm,
            "goal_swap={gs} teach_minutes must exceed previous"
        );
        assert!(
            gs_mean < prev_gs_cqr,
            "goal_swap={gs} CQR ({gs_mean}) must sit strictly below previous ({prev_gs_cqr})"
        );
        assert_eq!(
            gs_prof.agency_control.to_bits(),
            bt_prof.agency_control.to_bits(),
            "goal_swap={gs} must not inject synthetic agency_control"
        );
        assert_eq!(
            gs_prof.arbitrary_chaos_risk.to_bits(),
            bt_prof.arbitrary_chaos_risk.to_bits(),
            "goal_swap={gs} must not inject synthetic arbitrary_chaos_risk"
        );
        prev_gs_tm = gs_diag.estimated_teach_minutes;
        prev_gs_cqr = gs_mean;
    }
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
        (-0.025..=-0.008).contains(&rc_delta),
        "ricochet vs stop delta {rc_delta:+.5} outside [-0.025, -0.008]"
    );
    let rc_rs = try_build_ruleset_from_axes(&rc_axes).expect("rc rs");
    let rc_poll = predict_bgg_player_count_poll(&rc_rs, &slices);
    let rc_diag = compute_deduction_and_teach_diagnostics(&rc_rs, &slices);
    let rc_prof =
        translate_telemetry_to_design_profile("rc", "rc", &rc_rs, &slices, &rc_diag, &rc_poll);
    assert_eq!(
        rc_prof.agency_control.to_bits(),
        d3_prof.agency_control.to_bits()
    );
    assert_eq!(
        rc_prof.arbitrary_chaos_risk.to_bits(),
        d3_prof.arbitrary_chaos_risk.to_bits()
    );

    // 2. sanc=none keeps modest gap without unjustified take-that double penalty.
    let mut sn_axes = d3_axes;
    sn_axes.sanctuary_slot = "none".to_owned();
    sn_axes.sanctuary_mode = "none".to_owned();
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
        assert_eq!(p.narrative_hook.to_bits(), sh.narrative_hook.to_bits());
    }
    assert_eq!(sh.narrative_hook, 0.76);
    assert_eq!(
        lablife_audience::build_solo_mode_profile(&mk_solo("unknown-archetype")).narrative_hook,
        0.65
    );
}
