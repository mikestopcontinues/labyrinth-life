use super::axes::{make_spec, schedule_targets};
use super::promotion::{effective_cell_games, is_coherent_void};
use super::*;
use crate::eval::{ArenaMatchAccumulator, AsyncSeatAgent, play_single_arena_game_async};
use lablife_ai::heuristic::AiDifficulty;
use lablife_rules::types::{
    CommandMode, DevianceMode, HazardMoveMode, KnowHowMode, RulesetConfig, SanctuaryMode,
};

#[test]
fn move_first_5p_6p_targets_are_unclamped() {
    let all3 = schedule_targets("move-first", "all-three", 0);
    let canon = schedule_targets("move-first", "canonical", 0);
    let mis = schedule_targets("move-first", "mismatch-only", 0);
    let phys = schedule_targets("move-first", "physical-only", 0);
    // 5P: 7 / 8 / 9 / 10
    assert_eq!([all3[5], canon[5], mis[5], phys[5]], [7, 8, 9, 10]);
    // 6P: 8 / 8 / 9 / 10 (clears 4.8 rounds/player gate without clamping to 7)
    assert_eq!([all3[6], canon[6], mis[6], phys[6]], [8, 8, 9, 10]);
}

#[test]
fn incoherent_zero_pt_void_optional_swap_is_excluded() {
    let make_ax = |hz: &str, vr: &str| RulesLabAxes {
        board: "open".into(),
        turn_order: "choice".into(),
        hazards: hz.into(),
        void_rule: vr.into(),
        hazard_move: "stop".into(),
        luck: "replace-hand".into(),
        sanctuary_slot: "know-how".into(),
        sanctuary_mode: "self-and-perim".into(),
        command: "hijack3".into(),
        rules_weight: 2,
        know_how_override: String::new(),
        deck_exhaustion: String::new(),
        target_offset: 0,
        ..Default::default()
    };
    assert!(!is_coherent_void(&make_ax("canonical", "optional-swap")));
    assert!(!is_coherent_void(&make_ax(
        "mismatch-only",
        "optional-swap"
    )));
    assert!(is_coherent_void(&make_ax("all-three", "optional-swap")));
    assert!(is_coherent_void(&make_ax("physical-only", "optional-swap")));
    assert!(is_coherent_void(&make_ax("canonical", "auto-replace")));
    assert!(is_coherent_void(&make_ax("mismatch-only", "auto-replace")));
}

#[test]
fn playmat_boards_share_identical_targets_with_open_table() {
    let base = RulesLabAxes {
        board: "open".into(),
        turn_order: "choice".into(),
        hazards: "physical-only".into(),
        void_rule: "optional-swap".into(),
        hazard_move: "ricochet".into(),
        luck: "replace-hand".into(),
        sanctuary_slot: "know-how".into(),
        sanctuary_mode: "self-and-perim".into(),
        command: "hijack3".into(),
        rules_weight: 6,
        know_how_override: String::new(),
        deck_exhaustion: String::new(),
        target_offset: 0,
        ..Default::default()
    };
    let open_t = make_spec(base.clone()).expect("open spec").targets_by_p;
    for bd in ["pm9", "pm18"] {
        let mut ax = base.clone();
        ax.board = bd.into();
        assert_eq!(
            make_spec(ax).expect("playmat spec").targets_by_p,
            open_t,
            "board {bd} must match Open Table targets"
        );
    }
}

#[test]
fn decoupled_mechanics_axes_build_expected_rulesets_and_targets() {
    let ax = RulesLabAxes {
        board: "open".into(),
        turn_order: "choice".into(),
        hazards: "physical-only".into(),
        void_rule: "optional-swap".into(),
        hazard_move: "ricochet-walls-stop-void".into(),
        luck: "replace-hand".into(),
        sanctuary_slot: "deviance".into(),
        sanctuary_mode: "self-and-perim".into(),
        command: "pos3".into(),
        rules_weight: 6,
        know_how_override: "remove-only".into(),
        deck_exhaustion: "no-reshuffle-sd".into(),
        target_offset: 2,
        ..Default::default()
    };
    let sp = make_spec(ax).expect("mechanics spec");
    assert_eq!(
        sp.ruleset.hazard_move_mode,
        HazardMoveMode::RicochetWallsStopVoid
    );
    assert_eq!(sp.ruleset.command_mode, CommandMode::PositionalOnly);
    assert_eq!(sp.ruleset.command_steps, 3);
    assert_eq!(sp.ruleset.deviance_mode, DevianceMode::Sanctuary);
    assert_eq!(sp.ruleset.know_how_mode, KnowHowMode::RemoveOnly);
    assert_eq!(
        sp.ruleset.deck_exhaustion_mode,
        lablife_rules::types::DeckExhaustionMode::SuddenDeathOnly
    );
    assert_eq!(sp.targets_by_p[2], 20);
    assert_eq!(sp.targets_by_p[4], 19);
    assert_eq!(sp.targets_by_p[6], 17);
}

#[test]
fn incoherent_games_override_only_applies_to_incoherent_configs() {
    let mut ax = RulesLabAxes {
        board: "open".into(),
        turn_order: "choice".into(),
        hazards: "canonical".into(),
        void_rule: "optional-swap".into(),
        hazard_move: "stop".into(),
        luck: "draw2-keep3".into(),
        sanctuary_slot: "none".into(),
        sanctuary_mode: "none".into(),
        command: "canon5".into(),
        rules_weight: 0,
        know_how_override: String::new(),
        deck_exhaustion: String::new(),
        target_offset: 0,
        ..Default::default()
    };
    assert_eq!(effective_cell_games(&ax, 24, None), 24);
    assert_eq!(effective_cell_games(&ax, 24, Some(8)), 8);

    ax.void_rule = "auto-replace".into();
    assert_eq!(effective_cell_games(&ax, 24, Some(8)), 24);

    ax.void_rule = "optional-swap".into();
    ax.hazards = "physical-only".into();
    assert_eq!(effective_cell_games(&ax, 24, Some(8)), 24);
}

#[test]
fn arena_accumulator_prefix_merge_is_bit_exact() {
    let mut mono = ArenaMatchAccumulator::new(4);
    let mut part_a = ArenaMatchAccumulator::new(4);
    let mut part_b = ArenaMatchAccumulator::new(4);
    let rs = RulesetConfig::canonical();
    let agents = vec![AsyncSeatAgent::Heuristic(AiDifficulty::Easy); 4];

    let dummy_net = lablife_ai::fast_net::FastNet::deterministic_random(42);

    for g in 0..8 {
        let fut = play_single_arena_game_async("crn-sym", &agents, &dummy_net, 5, &rs, None, g);
        // Poll sync heuristic game to completion
        let mut cx = core::task::Context::from_waker(core::task::Waker::noop());
        let mut pinned = core::pin::pin!(fut);
        let st = match pinned.as_mut().poll(&mut cx) {
            core::task::Poll::Ready(s) => s.expect("heuristic arena game"),
            core::task::Poll::Pending => panic!("heuristic game must not suspend"),
        };
        mono.push(&st);
        if g < 4 {
            part_a.push(&st);
        } else {
            part_b.push(&st);
        }
    }
    part_a.merge(&part_b);
    let m = mono.finalize();
    let p = part_a.finalize();
    assert_eq!(m.avg_turns, p.avg_turns);
    assert_eq!(m.p95_turns, p.p95_turns);
    assert!((m.turns_cv - p.turns_cv).abs() < 1e-6);
    for i in 0..4 {
        assert!((m.win_rates[i] - p.win_rates[i]).abs() < 1e-6);
        assert!((m.physical_seat_win_rates[i] - p.physical_seat_win_rates[i]).abs() < 1e-6);
        assert!((m.avg_rank_scores[i] - p.avg_rank_scores[i]).abs() < 1e-6);
    }
    assert_eq!(m.power_pair_wins, p.power_pair_wins);
}

#[test]
fn spec_input_parses_plain_and_custom_targets() {
    let json = r#"[
        {
            "board": "open", "turn_order": "choice", "hazards": "physical-only",
            "void_rule": "optional-swap", "hazard_move": "ricochet",
            "luck": "draw2-keep3", "sanctuary_slot": "deviance",
            "sanctuary_mode": "perim-inhab", "command": "hijack3", "rules_weight": 5
        },
        {
            "axes": {
                "board": "open", "turn_order": "choice", "hazards": "physical-only",
                "void_rule": "optional-swap", "hazard_move": "ricochet",
                "luck": "replace-hand", "sanctuary_slot": "know-how",
                "sanctuary_mode": "self-and-perim", "command": "hijack3", "rules_weight": 5
            },
            "targets_override": { "2": 18, "4": 16, "6": 15 }
        }
    ]"#;
    let parsed: Vec<SpecInput> = serde_json::from_str(json).expect("parse SpecInput");
    assert_eq!(parsed.len(), 2);
    assert!(matches!(parsed[0], SpecInput::Axes(_)));
    assert!(matches!(parsed[1], SpecInput::Custom { .. }));
}

#[test]
fn axes_to_ruleset_covers_all_10_sanctuary_kh_states() {
    let mk = |slot: &str, mode: &str, kh_ov: &str| RulesLabAxes {
        board: "open".to_string(),
        turn_order: "choice".to_string(),
        hazards: "physical-only".to_string(),
        void_rule: "optional-swap".to_string(),
        hazard_move: "stop".to_string(),
        luck: "draw3-keep3".to_string(),
        sanctuary_slot: slot.to_string(),
        sanctuary_mode: mode.to_string(),
        command: "hijack3".to_string(),
        rules_weight: 0,
        know_how_override: kh_ov.to_string(),
        deck_exhaustion: String::new(),
        target_offset: 0,
        ..Default::default()
    };

    let r_none_ro =
        try_build_ruleset_from_axes(&mk("none", "none", "remove-only")).expect("none/remove-only");
    assert_eq!(r_none_ro.know_how_mode, KnowHowMode::RemoveOnly);
    assert_eq!(r_none_ro.deviance_mode, DevianceMode::SwapCards);
    assert_eq!(count_rules_weight(&mk("none", "none", "remove-only")), 5);

    let r_none_rd = try_build_ruleset_from_axes(&mk("none", "none", "remove-and-draw"))
        .expect("none/remove-and-draw");
    assert_eq!(r_none_rd.know_how_mode, KnowHowMode::RemoveAndDraw);
    assert_eq!(r_none_rd.deviance_mode, DevianceMode::SwapCards);
    assert_eq!(
        count_rules_weight(&mk("none", "none", "remove-and-draw")),
        6
    );

    for (mode_str, expected_mode) in [
        ("perim-only", SanctuaryMode::PerimeterOnly),
        ("perim-inhab", SanctuaryMode::PerimeterAndInhabitants),
        ("self-and-perim", SanctuaryMode::SelfAndPerimeter),
        ("self-only", SanctuaryMode::SelfOnly),
    ] {
        let r_kh =
            try_build_ruleset_from_axes(&mk("know-how", mode_str, "")).expect("know-how sanctuary");
        assert_eq!(r_kh.know_how_mode, KnowHowMode::Sanctuary);
        assert_eq!(r_kh.deviance_mode, DevianceMode::SwapCards);
        assert_eq!(r_kh.sanctuary_mode, expected_mode);
        assert_eq!(count_rules_weight(&mk("know-how", mode_str, "")), 6);

        let r_dev = try_build_ruleset_from_axes(&mk("deviance", mode_str, "remove-only"))
            .expect("deviance sanctuary");
        assert_eq!(r_dev.deviance_mode, DevianceMode::Sanctuary);
        assert_eq!(r_dev.know_how_mode, KnowHowMode::RemoveOnly);
        assert_eq!(r_dev.sanctuary_mode, expected_mode);
        assert_eq!(
            count_rules_weight(&mk("deviance", mode_str, "remove-only")),
            6
        );
    }
}

#[test]
fn axes_to_ruleset_rejects_unknown_sanctuary_mode() {
    let ax = RulesLabAxes {
        board: "open".to_string(),
        turn_order: "choice".to_string(),
        hazards: "physical-only".to_string(),
        void_rule: "optional-swap".to_string(),
        hazard_move: "stop".to_string(),
        luck: "draw3-keep3".to_string(),
        sanctuary_slot: "deviance".to_string(),
        sanctuary_mode: "typo-mode".to_string(),
        command: "hijack3".to_string(),
        rules_weight: 0,
        know_how_override: "remove-only".to_string(),
        deck_exhaustion: String::new(),
        target_offset: 0,
        ..Default::default()
    };
    let err = try_build_ruleset_from_axes(&ax).expect_err("unknown sanctuary_mode must fail");
    assert!(
        err.contains("invalid `sanctuary_mode` axis value"),
        "unexpected err: {err}"
    );
}

#[test]
fn overlapping_sd_and_draw_games_do_not_double_count_hard_gate_asha_or_promotion() {
    use super::asha_select::select_asha_survivors;
    use super::promotion::select_promoted_axes;
    use crate::eval::ArenaMatchResult;
    use std::collections::HashMap;

    let mk_axes = |hz: &str, cmd: &str| RulesLabAxes {
        board: "open".into(),
        turn_order: "choice".into(),
        hazards: hz.into(),
        void_rule: "auto-replace".into(),
        hazard_move: "stop".into(),
        luck: "draw2-keep3".into(),
        sanctuary_slot: "know-how".into(),
        sanctuary_mode: "self-and-perim".into(),
        command: cmd.into(),
        rules_weight: 3,
        ..Default::default()
    };

    let mk_sym = |sd_rate: f32, draw_rate: f32, sd_or_draw_rate: f32| ArenaMatchResult {
        games: 20,
        win_rates: vec![0.25; 4],
        physical_seat_win_rates: vec![0.25; 4],
        avg_rank_scores: vec![0.5; 4],
        avg_turns: 44.0,
        p95_turns: 64.0,
        turns_cv: 0.18,
        sd_rate,
        draw_rate,
        sd_or_draw_rate,
        avg_spread: 4.0,
        avg_runner_up_margin: 0.12,
        avg_dead_ends: 1.0,
        avg_voids: 1.0,
        avg_sabotage: 1.0,
        avg_lead_changes: 4.0,
        avg_late_lead_changes: 2.5,
        second_half_close_tension: 0.55,
        midpoint_leader_conversion_lift: 1.4,
        avg_policy_entropy: 0.7,
        avg_kl_policy_prior: 0.25,
        prior_top1_overthrown_rate: 0.3,
        avg_q_spread: 0.08,
        midgame_value_brier: 0.12,
        avg_sanctuary_self: 0.5,
        avg_sanctuary_perimeter: 0.5,
        avg_void_swaps: 0.0,
        avg_void_keeps: 0.0,
        void_rate_when_goal_live: 0.4,
        dead_end_dodge_rate: 0.4,
        endowment_loss_turn_rate: 0.05,
        unclamped_punished_turn_rate: 0.05,
        command_damage_ratio: 0.2,
        scoring_turn_rate: 0.48,
        power_usage_totals: [20; 16],
        power_fizzle_totals: [0; 16],
        forced_power_fizzle_totals: [0; 16],
        power_offered_totals: [30; 16],
        power_chosen_totals: [20; 16],
        hand_turns_held_totals: [40; 16],
        hand_cards_played_totals: [20; 16],
        power_pair_wins: [[1; 16]; 16],
    };

    // 1. Hard gate (`sd_plus_draw > 0.20`): 3/20 overlapping SD+draw games -> exact union = 0.15 (PASS),
    //    whereas naive `sd_rate + draw_rate = 0.30` would falsely fail the > 20% hard gate!
    let ax_overlap = mk_axes("physical-only", "pos3");
    let row_pass = build_rules_lab_row(
        1,
        "overlap-pass",
        "overlap-pass",
        &ax_overlap,
        4,
        18,
        20,
        mk_sym(0.15, 0.15, 0.15),
        None,
        None,
        None,
    );
    assert_eq!(row_pass.sd_or_draw_rate, Some(0.15));
    assert!(
        row_pass.hard_gate_passed,
        "exact union 0.15 must pass <= 0.20 hard gate; failures={:?}",
        row_pass.gate_failures
    );

    // 5/20 overlapping SD+draw games -> exact union = 0.25 (> 0.20), must fail hard gate cleanly.
    let row_fail = build_rules_lab_row(
        1,
        "overlap-fail",
        "overlap-fail",
        &ax_overlap,
        4,
        18,
        20,
        mk_sym(0.25, 0.25, 0.25),
        None,
        None,
        None,
    );
    assert_eq!(row_fail.sd_or_draw_rate, Some(0.25));
    assert!(!row_fail.hard_gate_passed);
    assert!(
        row_fail
            .gate_failures
            .iter()
            .any(|g| g.contains("SD+Draw 25% > 20%")),
        "expected exact 25% SD+Draw failure, got {:?}",
        row_fail.gate_failures
    );

    // 2. ASHA survivor selection (`early = true` catastrophic threshold > 0.40 & soft pass <= 0.20 + sd_slack):
    //    Candidate 0 has sd_rate=0.25, draw_rate=0.25, exact union=0.25 (naive sum=0.50 > 0.40 catastrophic!).
    //    With exact union 0.25 <= 0.20 + sd_slack (~0.322 at N=24) and <= 0.40, Candidate 0 stays eligible
    //    and beats Candidate 1 (lower pareto_mean).
    let ax_weak = mk_axes("all-three", "canon5");
    let specs = vec![
        make_spec(ax_overlap.clone()).expect("overlap spec"),
        make_spec(ax_weak.clone()).expect("weak spec"),
    ];
    let mut r0 = row_fail.clone();
    r0.pareto_mean = 92.0;
    r0.pillar_skill = 90.0;
    let mut r1 = build_rules_lab_row(
        1,
        "weak-clean",
        "weak-clean",
        &ax_weak,
        4,
        18,
        20,
        mk_sym(0.0, 0.0, 0.0),
        None,
        None,
        None,
    );
    r1.pareto_mean = 70.0;
    r1.pillar_skill = 70.0;
    let mut rows_by_spec = HashMap::new();
    rows_by_spec.insert(0usize, vec![r0]);
    rows_by_spec.insert(1usize, vec![r1.clone()]);
    let kept = select_asha_survivors(&[0, 1], &specs, &rows_by_spec, 24, 1);
    assert_eq!(
        kept,
        vec![0],
        "overlapping 0.25 SD+draw candidate must not be flagged catastrophic (>0.40) by naive 0.50 sum"
    );

    // 3. Promotion (`catastrophic > 0.30`):
    //    Candidate with sd_rate=0.20, draw_rate=0.20, exact union=0.20 (naive sum=0.40 > 0.30!)
    //    must remain eligible and outrank weaker clean candidates in `select_promoted_axes`.
    let mut promo_overlap = build_rules_lab_row(
        1,
        "promo-overlap",
        "promo-overlap",
        &ax_overlap,
        4,
        18,
        20,
        mk_sym(0.20, 0.20, 0.20),
        None,
        None,
        None,
    );
    assert!(promo_overlap.hard_gate_passed);
    promo_overlap.pareto_mean = 95.0;
    let promoted = select_promoted_axes(&[promo_overlap, r1], 3);
    assert_eq!(
        promoted.first().map(|a| a.command.as_str()),
        Some("pos3"),
        "overlapping 0.20 SD+draw candidate must not be disqualified by promotion catastrophic > 0.30"
    );
}
