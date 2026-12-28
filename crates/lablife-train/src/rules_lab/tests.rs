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
    let make_ax = |hz: &str, vr: &str| V7Axes {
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
    assert!(!is_coherent_void(&make_ax("mismatch-only", "optional-swap")));
    assert!(is_coherent_void(&make_ax("all-three", "optional-swap")));
    assert!(is_coherent_void(&make_ax("physical-only", "optional-swap")));
    assert!(is_coherent_void(&make_ax("canonical", "auto-replace")));
    assert!(is_coherent_void(&make_ax("mismatch-only", "auto-replace")));
}

#[test]
fn playmat_boards_share_identical_targets_with_open_table() {
    let base = V7Axes {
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
    let open_t = make_spec(base.clone()).targets_by_p;
    for bd in ["pm9", "pm18"] {
        let mut ax = base.clone();
        ax.board = bd.into();
        assert_eq!(
            make_spec(ax).targets_by_p,
            open_t,
            "board {bd} must match Open Table targets"
        );
    }
}

#[test]
fn gap1_decoupled_axes_build_expected_rulesets_and_targets() {
    let ax = V7Axes {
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
    let sp = make_spec(ax);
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
    let mut ax = V7Axes {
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

    let dummy_net = crate::model::LabyrinthNet::new(
        &crate::model::LabyrinthNetConfig::new(),
        &burn::prelude::Device::default(),
    )
    .to_fast_net();

    for g in 0..8 {
        let fut = play_single_arena_game_async("crn-sym", &agents, &dummy_net, 5, &rs, None, g);
        // Poll sync heuristic game to completion
        let mut cx = core::task::Context::from_waker(core::task::Waker::noop());
        let mut pinned = core::pin::pin!(fut);
        let st = match pinned.as_mut().poll(&mut cx) {
            core::task::Poll::Ready(s) => s,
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
    let mk = |slot: &str, mode: &str, kh_ov: &str| V7Axes {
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

    let r_none_ro = build_ruleset_from_axes(&mk("none", "none", "remove-only"));
    assert_eq!(r_none_ro.know_how_mode, KnowHowMode::RemoveOnly);
    assert_eq!(r_none_ro.deviance_mode, DevianceMode::SwapCards);
    assert_eq!(count_rules_weight(&mk("none", "none", "remove-only")), 5);

    let r_none_rd = build_ruleset_from_axes(&mk("none", "none", "remove-and-draw"));
    assert_eq!(r_none_rd.know_how_mode, KnowHowMode::RemoveAndDraw);
    assert_eq!(r_none_rd.deviance_mode, DevianceMode::SwapCards);
    assert_eq!(count_rules_weight(&mk("none", "none", "remove-and-draw")), 6);

    for (mode_str, expected_mode) in [
        ("perim-only", SanctuaryMode::PerimeterOnly),
        ("perim-inhab", SanctuaryMode::PerimeterAndInhabitants),
        ("self-and-perim", SanctuaryMode::SelfAndPerimeter),
        ("self-only", SanctuaryMode::SelfOnly),
    ] {
        let r_kh = build_ruleset_from_axes(&mk("know-how", mode_str, ""));
        assert_eq!(r_kh.know_how_mode, KnowHowMode::Sanctuary);
        assert_eq!(r_kh.deviance_mode, DevianceMode::SwapCards);
        assert_eq!(r_kh.sanctuary_mode, expected_mode);
        assert_eq!(count_rules_weight(&mk("know-how", mode_str, "")), 6);

        let r_dev = build_ruleset_from_axes(&mk("deviance", mode_str, "remove-only"));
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
#[should_panic(expected = "invalid `sanctuary_mode` axis value")]
fn axes_to_ruleset_rejects_unknown_sanctuary_mode() {
    let ax = V7Axes {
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
    let _ = build_ruleset_from_axes(&ax);
}
