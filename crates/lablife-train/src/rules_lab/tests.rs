use super::axes::{make_spec, schedule_targets};
use super::promotion::{effective_cell_games, is_coherent_void};
use super::*;
use crate::eval::{ArenaMatchAccumulator, AsyncSeatAgent, play_single_arena_game_async};
use lablife_ai::heuristic::AiDifficulty;
use lablife_rules::types::{
    CommandMode, DefenseSlot, GoalSwapMode, HazardMoveMode, LuckMode, PhilosophyMode, RulesetSpec,
    SanctuaryScope, StealthMode,
};

#[test]
fn schedule_targets_applies_offset_without_clamping() {
    let base = schedule_targets(0);
    let plus2 = schedule_targets(2);
    for p in 2..=6 {
        assert_eq!(plus2[p], base[p] + 2);
    }
}

#[test]
fn all_v13_rules_are_coherent_by_construction() {
    let ax = RulesLabAxes::canonical_baseline();
    assert!(is_coherent_void(&ax));
    assert_eq!(effective_cell_games(&ax, 24, Some(8)), 24);
}

#[test]
fn playmat18_shares_identical_targets_with_open_table() {
    let mut open = RulesLabAxes::canonical_baseline();
    open.board = "open".into();
    let mut pm18 = open.clone();
    pm18.board = "pm18".into();
    assert_eq!(
        make_spec(pm18).expect("pm18 spec").targets_by_p,
        make_spec(open).expect("open spec").targets_by_p,
        "pm18 must match Open Table targets"
    );
}

#[test]
fn v13_mechanics_axes_build_expected_rulesets_and_targets() {
    let ax = RulesLabAxes {
        board: "open".into(),
        hazard_move: "ricochet".into(),
        fresh_hex: "once-per-turn".into(),
        goal_swap: "draw1-pick-hand".into(),
        sanctuary_slot: "philosophy".into(),
        sanctuary_mode: "self-or-card".into(),
        luck: "replace-hand".into(),
        philosophy_mode: "sanctuary".into(),
        command: "hijack3".into(),
        stealth_mode: "local-teleport".into(),
        charm_mode: "peek-and-swap".into(),
        chapters_mode: "midlife-50".into(),
        side_hustle_mode: "luck-only".into(),
        greed_reinvention: "on".into(),
        target_offset: 2,
        rules_weight: 0,
    };
    let sp = make_spec(ax).expect("v13 mechanics spec");
    assert_eq!(sp.ruleset.hazard_move, HazardMoveMode::Ricochet);
    assert_eq!(sp.ruleset.goal_swap, GoalSwapMode::Draw1PickHand);
    assert_eq!(sp.ruleset.command, CommandMode::Hijack3);
    assert_eq!(sp.ruleset.stealth, StealthMode::LocalTeleport);
    assert_eq!(
        sp.ruleset.defense,
        DefenseSlot::Philosophy {
            sanctuary: SanctuaryScope::SelfOrCard,
            luck: LuckMode::ReplaceHand,
        }
    );
    let base_t = schedule_targets(0);
    for p in 2..=6 {
        assert_eq!(sp.targets_by_p[p], base_t[p] + 2);
    }
    let _ = PhilosophyMode::KeepGoalHand;
}

#[test]
fn arena_accumulator_prefix_merge_is_bit_exact() {
    let mut mono = ArenaMatchAccumulator::new(4);
    let mut part_a = ArenaMatchAccumulator::new(4);
    let mut part_b = ArenaMatchAccumulator::new(4);
    let rs = RulesetSpec::canonical();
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
            "board": "open", "hazard_move": "ricochet", "fresh_hex": "off",
            "goal_swap": "blind-top", "sanctuary_slot": "philosophy",
            "sanctuary_mode": "card-only", "luck": "draw2-keep3",
            "philosophy_mode": "discard-blind-top", "command": "hijack3",
            "stealth_mode": "white-only", "charm_mode": "flip-only",
            "chapters_mode": "off", "side_hustle_mode": "off",
            "greed_reinvention": "off", "rules_weight": 4
        },
        {
            "axes": {
                "board": "pm18", "hazard_move": "stop", "fresh_hex": "once-per-turn",
                "goal_swap": "draw1-pick-hand", "sanctuary_slot": "luck",
                "sanctuary_mode": "self-or-card", "luck": "draw3-keep3",
                "philosophy_mode": "keep-goal-hand", "command": "canon3",
                "stealth_mode": "local-teleport", "charm_mode": "peek-and-swap",
                "chapters_mode": "midlife-50", "side_hustle_mode": "luck-only",
                "greed_reinvention": "on", "rules_weight": 6
            },
            "targets_override": { "2": 22, "4": 18, "6": 16 }
        }
    ]"#;
    let parsed: Vec<SpecInput> = serde_json::from_str(json).expect("parse SpecInput");
    assert_eq!(parsed.len(), 2);
    assert!(matches!(parsed[0], SpecInput::Axes(_)));
    assert!(matches!(parsed[1], SpecInput::Custom { .. }));
}

#[test]
fn axes_to_ruleset_covers_all_v13_defense_slots_and_scopes() {
    let mk = |slot: &str, mode: &str| RulesLabAxes {
        sanctuary_slot: slot.to_string(),
        sanctuary_mode: mode.to_string(),
        luck: if slot == "luck" {
            "sanctuary".to_string()
        } else {
            "draw3-keep3".to_string()
        },
        philosophy_mode: if slot == "philosophy" {
            "sanctuary".to_string()
        } else {
            "discard-blind-top".to_string()
        },
        ..RulesLabAxes::canonical_baseline()
    };

    assert_eq!(count_rules_weight(&RulesLabAxes::canonical_baseline()), 0);
    let r_none = try_build_ruleset_from_axes(&mk("none", "none")).expect("none slot");
    assert!(matches!(r_none.defense, DefenseSlot::None { .. }));
    assert_eq!(count_rules_weight(&mk("none", "none")), 1);

    for (mode_str, expected_scope) in [
        ("self-or-perim", SanctuaryScope::SelfOrPerimeter),
        ("self-and-perim", SanctuaryScope::SelfAndPerimeter),
        ("card-only", SanctuaryScope::CardOnly),
        ("self-or-card", SanctuaryScope::SelfOrCard),
        ("self-and-card", SanctuaryScope::SelfAndCard),
    ] {
        let r_kh = try_build_ruleset_from_axes(&mk("know-how", mode_str)).expect("know-how");
        assert!(matches!(
            r_kh.defense,
            DefenseSlot::KnowHow { sanctuary, .. } if sanctuary == expected_scope
        ));
        let r_lk = try_build_ruleset_from_axes(&mk("luck", mode_str)).expect("luck");
        assert!(matches!(
            r_lk.defense,
            DefenseSlot::Luck { sanctuary, .. } if sanctuary == expected_scope
        ));
        let r_ph = try_build_ruleset_from_axes(&mk("philosophy", mode_str)).expect("philosophy");
        assert!(matches!(
            r_ph.defense,
            DefenseSlot::Philosophy { sanctuary, .. } if sanctuary == expected_scope
        ));
    }
}

#[test]
fn axes_to_ruleset_rejects_unknown_sanctuary_mode() {
    let mut ax = RulesLabAxes::canonical_baseline();
    ax.sanctuary_slot = "philosophy".to_string();
    ax.sanctuary_mode = "typo-mode".to_string();
    let err = try_build_ruleset_from_axes(&ax).expect_err("unknown sanctuary_mode must fail");
    assert!(err.contains("sanctuary_mode"), "unexpected err: {err}");
}

#[test]
fn overlapping_sd_and_draw_games_do_not_double_count_hard_gate_asha_or_promotion() {
    use super::asha_select::select_asha_survivors;
    use super::promotion::select_promoted_axes;
    use crate::eval::ArenaMatchResult;
    use std::collections::HashMap;

    let mk_axes = |goal_swap: &str, cmd: &str| RulesLabAxes {
        goal_swap: goal_swap.into(),
        command: cmd.into(),
        sanctuary_slot: "know-how".into(),
        sanctuary_mode: "self-and-perim".into(),
        rules_weight: 3,
        ..RulesLabAxes::canonical_baseline()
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
        avg_sanctuary_card: 0.25,
        avg_charm_peeks: 0.4,
        avg_charm_swaps: 0.2,
        avg_pick_goal_from_hand: 0.1,
        avg_chapter_pivots: 0.3,
        avg_side_hustle_triggers: 0.2,
        avg_greed_reinventions: 0.5,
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
    let ax_overlap = mk_axes("draw1-pick-hand", "hijack3");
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
    let ax_weak = mk_axes("blind-top", "canon5");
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
        Some("hijack3"),
        "overlapping 0.20 SD+draw candidate must not be disqualified by promotion catastrophic > 0.30"
    );
}
