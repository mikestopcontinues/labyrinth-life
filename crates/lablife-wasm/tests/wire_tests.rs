#![allow(clippy::expect_used, clippy::panic)]

use lablife_core::{
    BoardTopology, CharmMode, CommandMode, DeckGenerationConfig, DefenseSlot, GameReplay,
    GoalSwapMode, LuckMode, MAX_REPLAY_BYTES, MAX_SEED_LEN, PhilosophyMode, Portal,
    RULESET_SCHEMA_VERSION, RulesetSpec, SanctuaryScope, SideHustleMode, StealthMode,
    default_canonical_deck,
};
use lablife_rules::GameSession;
use lablife_rules::engine::get_legal_actions;
use lablife_rules::types::{Facing, GameAction, GameOverReason, GamePhase, Power};
use lablife_wasm::wire::{
    WireCardDef, WireGameAction, WireGameState, WireSanctuaryTarget, WireTilePos,
    core_state_to_wire, wire_state_to_core,
};
use lablife_wasm::{
    WasmGameSession, choose_ai_action_checked, create_game_json_inner,
    create_session_from_request_json, wire_replay_to_canonical_json,
};
use std::collections::BTreeMap;

fn sample_wire_state(ruleset: RulesetSpec, reshuffles: u32) -> WireGameState {
    let mut core = lablife_rules::engine::create_game("wire-test-seed", 2, 10, ruleset, None)
        .expect("create_game");
    core.telemetry.reshuffles = reshuffles;
    let cards_by_id: BTreeMap<String, WireCardDef> = core
        .cards
        .iter()
        .map(|c| (c.id.to_string(), WireCardDef::from(c)))
        .collect();
    let player_meta = vec![
        ("P1".to_owned(), "human".to_owned(), "#e05347".to_owned()),
        ("P2".to_owned(), "human".to_owned(), "#0f9aa8".to_owned()),
    ];
    core_state_to_wire(
        &core,
        "seed".to_owned(),
        ruleset,
        &player_meta,
        cards_by_id,
        Vec::new(),
    )
}

#[test]
fn wire_round_trip_preserves_reshuffles_and_v13_ruleset_spec() {
    assert_eq!(RULESET_SCHEMA_VERSION, 4);
    let mut rs = RulesetSpec::canonical();
    rs.board = BoardTopology::Playmat18;
    rs.goal_swap = GoalSwapMode::Draw1PickHand;
    rs.stealth = StealthMode::LocalTeleport;
    rs.charm = CharmMode::PeekAndSwap;
    rs.command = CommandMode::Hijack3;
    rs.side_hustle = SideHustleMode::LuckOnly;
    rs.defense = DefenseSlot::KnowHow {
        sanctuary: SanctuaryScope::SelfOrCard,
        luck: LuckMode::Draw2Keep3,
        philosophy: PhilosophyMode::KeepGoalHand,
    };

    let ws = sample_wire_state(rs, 2);
    assert_eq!(ws.reshuffles, 2);
    let json = serde_json::to_string(&ws).expect("serialize");
    let parsed: WireGameState = serde_json::from_str(&json).expect("deserialize");
    let core = wire_state_to_core(&parsed).expect("to_core");
    assert_eq!(core.telemetry.reshuffles, 2);
    assert_eq!(*core.ruleset, rs);
    assert_eq!(core.ruleset.spec_hash(), rs.spec_hash());
}

#[test]
fn wire_round_trip_preserves_v13_sanctuary_charm_and_pick_goal_state() {
    use lablife_wasm::wire::{WireGamePhase, WireGoalPickResume};

    let mut rs = RulesetSpec::canonical();
    rs.charm = CharmMode::FlipAndPeek;
    rs.defense = DefenseSlot::KnowHow {
        sanctuary: SanctuaryScope::SelfAndCard,
        luck: LuckMode::Draw3Keep3,
        philosophy: PhilosophyMode::KeepGoalHand,
    };
    let mut ws = sample_wire_state(rs, 0);
    ws.players[0].hand_known_by = vec![0b10; ws.players[0].hand.len()];
    ws.players[0].shielded_card_id = Some(1);
    ws.players[0].card_shield_until_turn = 5;
    ws.phase = WireGamePhase::PickGoalFromHand {
        player_id: 0,
        disallow_card_id: Some(ws.players[0].goal_card_id.unwrap_or(1)),
        resume: WireGoalPickResume::Philosophy {
            is_greed_bonus: false,
        },
    };
    let core = wire_state_to_core(&ws).expect("to_core");
    assert_eq!(core.players[0].shielded_card_id, Some(1));
    assert_eq!(core.players[0].card_shield_until_turn, 5);
    assert_eq!(
        core.players[0].hand_known_by,
        vec![0b10; core.players[0].hand.len()]
    );

    // Verify new v13 actions round-trip through JSON & to_core/from_core.
    let acts = vec![
        WireGameAction::PowerSanctuary {
            protect_self: true,
            target: WireSanctuaryTarget::Card { card_id: 7 },
        },
        WireGameAction::PowerCharm {
            target_player_id: 1,
            facing: None,
        },
        WireGameAction::CharmSwapCards {
            own_card_id: Some(2),
            target_card_id: Some(5),
        },
        WireGameAction::PickGoalFromHand { card_id: 3 },
        WireGameAction::PowerPhilosophy,
    ];
    for act in acts {
        let j = serde_json::to_string(&act).expect("ser act");
        let back: WireGameAction = serde_json::from_str(&j).expect("de act");
        let core_act = back.to_core().expect("to_core");
        let rt = WireGameAction::from_core(core_act);
        assert_eq!(serde_json::to_string(&rt).expect("re-ser"), j);
    }

    // Invalid card_id 0 on SanctuaryTarget::Card must fail.
    let bad_sanc = WireGameAction::PowerSanctuary {
        protect_self: false,
        target: WireSanctuaryTarget::Card { card_id: 0 },
    };
    assert!(bad_sanc.to_core().is_err());
}

#[test]
fn wire_round_trip_preserves_void_keep_goal_hand() {
    use lablife_wasm::wire::{
        WireActiveMoveContext, WireAfterMove, WireGamePhase, WireGoalPickResume,
    };

    let mut rs = RulesetSpec::canonical();
    rs.goal_swap = GoalSwapMode::KeepGoalHand;
    let mut ws = sample_wire_state(rs, 0);
    let old_goal = ws.players[0].goal_card_id.unwrap_or(1);
    ws.phase = WireGamePhase::PickGoalFromHand {
        player_id: 0,
        disallow_card_id: Some(old_goal),
        resume: WireGoalPickResume::VoidMove {
            mv: WireActiveMoveContext {
                target_player_id: 0,
                controller_player_id: 0,
                steps_remaining: 2,
                after_move: WireAfterMove::EndTurn,
                after_move_card_id: None,
                after_move_is_greed: false,
                after_move_greed_depth: 0,
            },
        },
    };

    let json = serde_json::to_string(&ws).expect("serialize");
    assert!(json.contains("\"goalSwap\":\"keep-goal-hand\""));
    let parsed: WireGameState = serde_json::from_str(&json).expect("deserialize");
    let core = wire_state_to_core(&parsed).expect("to_core");
    assert_eq!(core.ruleset.goal_swap, GoalSwapMode::KeepGoalHand);
    assert_eq!(core.ruleset.spec_hash(), rs.spec_hash());
    assert!(matches!(
        core.phase,
        GamePhase::PickGoalFromHand {
            player_id: 0,
            disallow_card_id: Some(id),
            ..
        } if id == old_goal
    ));

    let action = WireGameAction::ChooseVoidGoal { swap_goal: true };
    let aj = serde_json::to_string(&action).expect("ser choose void");
    let back: WireGameAction = serde_json::from_str(&aj).expect("de choose void");
    assert_eq!(
        back.to_core().expect("to_core"),
        GameAction::ChooseVoidGoal { swap_goal: true }
    );
}

#[test]
fn wire_round_trip_preserves_game_over_reason_kind() {
    for reason in [
        GameOverReason::TargetReached,
        GameOverReason::DrawExhausted,
        GameOverReason::DeadlockTie,
    ] {
        let mut ws = sample_wire_state(RulesetSpec::canonical(), 0);
        let mut core = wire_state_to_core(&ws).expect("to_core");
        core.phase = GamePhase::GameOver {
            winner_ids: vec![0],
            reason,
        };
        let player_meta = vec![
            ("P1".to_owned(), "human".to_owned(), "#e05347".to_owned()),
            ("P2".to_owned(), "human".to_owned(), "#0f9aa8".to_owned()),
        ];
        ws = core_state_to_wire(
            &core,
            ws.seed,
            ws.ruleset,
            &player_meta,
            ws.cards_by_id,
            Vec::new(),
        );
        let restored = wire_state_to_core(&ws).expect("restore");
        assert_eq!(
            restored.phase,
            GamePhase::GameOver {
                winner_ids: vec![0],
                reason,
            }
        );
    }
}

#[test]
fn wire_validation_rejects_bad_ids_rotations_edges_and_player_indices() {
    let base = sample_wire_state(RulesetSpec::canonical(), 0);

    // 1. active_player_index out of bounds
    let mut bad_active = base.clone();
    bad_active.active_player_index = 9;
    assert!(wire_state_to_core(&bad_active).is_err());

    // 2. card_id == 0 or > cards.len() in draw_pile / hand
    let mut bad_zero = base.clone();
    bad_zero.draw_pile.push(0);
    assert!(wire_state_to_core(&bad_zero).is_err());

    let mut bad_oob = base.clone();
    bad_oob.players[0].hand.push(999);
    assert!(wire_state_to_core(&bad_oob).is_err());

    // 3. Invalid world_edge >= 6 in WireTilePos and WireGameAction
    let bad_pos = WireTilePos {
        card_key: "0,0".to_owned(),
        world_edge: 6,
        portal: Portal::Outer,
    };
    assert!(bad_pos.to_core().is_err());

    let bad_setup_exp = WireGameAction::SetupExplorer {
        pos: bad_pos,
        facing: Facing::In,
    };
    assert!(bad_setup_exp.to_core().is_err());

    // 4. Invalid rotation >= 6 in WireGameAction::to_core
    let bad_logic = WireGameAction::PowerLogic {
        card_key: "0,0".to_owned(),
        rotation: 6,
    };
    assert!(bad_logic.to_core().is_err());

    let bad_brawn = WireGameAction::PowerBrawn {
        from_key: "0,0".to_owned(),
        to_coord: lablife_rules::types::HexCoord::new(1, 0),
        rotation: 7,
    };
    assert!(bad_brawn.to_core().is_err());

    let bad_play = WireGameAction::PlayCard {
        card_id: 0,
        coord: lablife_rules::types::HexCoord::ORIGIN,
        rotation: 0,
    };
    assert!(bad_play.to_core().is_err());
}

#[test]
fn choose_ai_action_checked_returns_err_on_game_over_and_empty_legal_actions() {
    let ws = sample_wire_state(RulesetSpec::canonical(), 0);
    let mut core = wire_state_to_core(&ws).expect("to_core");
    core.phase = GamePhase::GameOver {
        winner_ids: vec![0],
        reason: GameOverReason::TargetReached,
    };
    let mut rng = 7u32;
    assert!(choose_ai_action_checked(&core, "hard", &mut rng, 0, "default").is_err());
    assert!(choose_ai_action_checked(&core, "az-expert", &mut rng, 4, "default").is_err());

    // Synthetic non-terminal deadlock (SetupGoal with empty hand -> 0 legal actions) must also Err cleanly.
    let mut deadlocked = wire_state_to_core(&ws).expect("to_core");
    deadlocked.players[0].hand.clear();
    assert_eq!(get_legal_actions(&deadlocked, 1), [] as [GameAction; 0]);
    assert!(choose_ai_action_checked(&deadlocked, "medium", &mut rng, 0, "default").is_err());
}

#[test]
fn session_creation_forwards_deck_config_matching_canonical_deck() {
    let ws = sample_wire_state(RulesetSpec::canonical(), 0);
    let req_json = serde_json::json!({
        "seed": "deck-cfg-parity",
        "players": [
            { "name": "Alice", "control": "human", "color": "#e05347" },
            { "name": "Bob", "control": "human", "color": "#0f9aa8" }
        ],
        "targetPoints": 10,
        "ruleset": ws.ruleset,
        "deckConfig": {
            "maxDelta": 5.0,
            "maxTries": 1,
            "spanValue": 2.5,
            "exitValue": 0.5
        }
    })
    .to_string();

    let session = create_session_from_request_json(&req_json).expect("create session");
    let custom_cfg = DeckGenerationConfig {
        max_delta: 5.0,
        max_tries: 1,
        span_value: 2.5,
        exit_value: 0.5,
    };
    let (expected_cards, _) =
        default_canonical_deck("deck-cfg-parity", custom_cfg).expect("expected deck");
    assert_eq!(session.state().cards.as_ref(), expected_cards.as_ref());
}

#[test]
fn target_reached_wire_message_reports_score_and_target() {
    let ws = sample_wire_state(RulesetSpec::canonical(), 0);
    let mut core = wire_state_to_core(&ws).expect("to_core");
    core.players[0].score = 10;
    core.phase = GamePhase::GameOver {
        winner_ids: vec![0],
        reason: GameOverReason::TargetReached,
    };
    let player_meta = vec![
        ("Alice".to_owned(), "human".to_owned(), "#e05347".to_owned()),
        ("Bob".to_owned(), "human".to_owned(), "#0f9aa8".to_owned()),
    ];
    let out = core_state_to_wire(
        &core,
        ws.seed,
        ws.ruleset,
        &player_meta,
        ws.cards_by_id,
        Vec::new(),
    );
    let lablife_wasm::wire::WireGamePhase::GameOver { reason, .. } = out.phase else {
        panic!("expected GameOver phase");
    };
    assert!(
        reason.contains("10 points (target 10)"),
        "expected target 10 in GameOver message, got: {reason}"
    );
}

#[test]
fn wire_replay_to_canonical_json_round_trips_into_game_session() {
    let ws = sample_wire_state(RulesetSpec::canonical(), 0);
    let mut session = GameSession::new(
        "playtest-replay-seed",
        vec!["Player 1".to_owned(), "Player 2".to_owned()],
        10,
        ws.ruleset,
        None,
        std::collections::HashMap::new(),
    )
    .expect("create session");

    let mut wire_actions = Vec::new();
    for _ in 0..16 {
        if session.is_game_over() {
            break;
        }
        let act = session.legal_actions(16)[0];
        session.apply(act).expect("apply action");
        wire_actions.push(WireGameAction::from_core(act));
    }

    let wire_replay_json = serde_json::json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": "playtest-replay-seed",
        "playerCount": 2,
        "targetPoints": 10,
        "ruleset": ws.ruleset,
        "actions": wire_actions,
    })
    .to_string();

    let canonical_json =
        wire_replay_to_canonical_json(&wire_replay_json).expect("canonicalize wire replay");
    let canonical: GameReplay<GameAction> =
        serde_json::from_str(&canonical_json).expect("parse canonical GameReplay");
    let replayed = GameSession::replay_from(&canonical, None, None).expect("replay canonical");
    assert_eq!(replayed.state().turn, session.state().turn);
    assert_eq!(replayed.state().phase, session.state().phase);
    assert_eq!(replayed.state().board, session.state().board);

    // Reject invalid schema version or invalid action rotation cleanly.
    let bad_ver = serde_json::json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION + 1,
        "seed": "playtest-replay-seed",
        "playerCount": 2,
        "targetPoints": 10,
        "ruleset": ws.ruleset,
        "actions": [],
    })
    .to_string();
    assert!(wire_replay_to_canonical_json(&bad_ver).is_err());

    let bad_act = serde_json::json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": "playtest-replay-seed",
        "playerCount": 2,
        "targetPoints": 10,
        "ruleset": ws.ruleset,
        "actions": [{ "type": "power-logic", "cardKey": "0,0", "rotation": 6 }],
    })
    .to_string();
    assert!(wire_replay_to_canonical_json(&bad_act).is_err());
}

#[test]
fn wasm_game_session_state_preview_rewind_and_graph_queries_match_stateless() {
    let ws = sample_wire_state(RulesetSpec::canonical(), 0);
    let req_json = serde_json::json!({
        "seed": "session-parity-rust",
        "players": [
            { "name": "Alice", "control": "human", "color": "#e05347" },
            { "name": "Bob", "control": "medium", "color": "#0f9aa8" }
        ],
        "targetPoints": 10,
        "ruleset": ws.ruleset,
        "deck": null,
        "deckConfig": null
    })
    .to_string();

    let mut session = WasmGameSession::from_request_json_inner(&req_json).expect("create session");
    let full_state_json = session.state_json_inner(true).expect("full state");
    let slim_state_json = session.state_json_inner(false).expect("slim state");
    let full_state: WireGameState = serde_json::from_str(&full_state_json).expect("parse full");
    let slim_state: WireGameState = serde_json::from_str(&slim_state_json).expect("parse slim");
    assert_eq!(full_state.cards_by_id.len(), 120);
    assert!(slim_state.cards_by_id.is_empty());
    assert!(
        slim_state_json.len() * 5 < full_state_json.len(),
        "expected slim state ({}) to be <20% of full state ({})",
        slim_state_json.len(),
        full_state_json.len()
    );
    assert_eq!(full_state.events.len(), 1);
    assert_eq!(full_state.events[0].kind, "game-start");
    assert_eq!(full_state.events[0].seq, 1);

    // Advance through all 6 setup actions (2 goals, 2 placements, 2 explorers) to ChooseTurnOrder
    let mut checkpoints: Vec<String> = vec![slim_state_json];
    for _ in 0..6 {
        let legal_raw = session.legal_actions_json_inner(0).expect("legal actions");
        let legal: Vec<WireGameAction> = serde_json::from_str(&legal_raw).expect("parse legal");
        assert!(!legal.is_empty());
        let act_json = serde_json::to_string(&legal[0]).expect("serialize act");
        let applied_raw = session
            .apply_action_and_state_inner(&act_json, false)
            .expect("apply");
        let val: serde_json::Value = serde_json::from_str(&applied_raw).expect("parse apply");
        assert_eq!(val["ok"], true);
        checkpoints.push(session.state_json_inner(false).expect("checkpoint state"));
    }

    assert_eq!(session.action_count(), 6);

    // Preview choose-turn-order without mutating live session
    let before_preview = session.state_json_inner(false).expect("before preview");
    let move_first_json = r#"{"type":"choose-turn-order","order":"move-first"}"#;
    let play_first_json = r#"{"type":"choose-turn-order","order":"play-first"}"#;
    let preview_raw = session
        .preview_action_inner(move_first_json, false)
        .expect("preview");
    let preview_val: serde_json::Value = serde_json::from_str(&preview_raw).expect("parse preview");
    assert_eq!(preview_val["ok"], true);
    assert_eq!(preview_val["value"]["phase"]["kind"], "move");
    assert_eq!(
        session.state_json_inner(false).expect("after preview"),
        before_preview
    );
    assert_eq!(session.action_count(), 6);

    let play_legal_raw = session
        .preview_legal_actions_inner(play_first_json, 0)
        .expect("preview legal");
    let play_legal: Vec<WireGameAction> =
        serde_json::from_str(&play_legal_raw).expect("parse preview legal");
    assert!(!play_legal.is_empty());
    assert_eq!(session.action_count(), 6);

    // Session-backed graph queries work directly on in-memory board + cards
    let tiles_raw = session
        .all_board_tiles_inner(None)
        .expect("all board tiles");
    let tiles: Vec<WireTilePos> = serde_json::from_str(&tiles_raw).expect("parse tiles");
    assert!(!tiles.is_empty());
    let neighbors_raw = session
        .path_connected_neighbors_inner("0,0", None)
        .expect("neighbors");
    let neighbors: Vec<String> = serde_json::from_str(&neighbors_raw).expect("parse neighbors");
    assert_ne!(neighbors, Vec::<String>::new());
    assert!(
        session
            .is_board_connectivity_valid_inner(r#"["0,0"]"#, None)
            .expect("connectivity")
    );

    // Rewind deterministically to action 2, then 0, and reject out-of-range
    assert!(session.rewind_to_inner(7, false).is_err());
    assert_eq!(session.action_count(), 6);

    let rewound_2 = session.rewind_to_inner(2, false).expect("rewind 2");
    assert_eq!(session.action_count(), 2);
    assert_eq!(rewound_2, checkpoints[2]);

    let rewound_0 = session.rewind_to_inner(0, false).expect("rewind 0");
    assert_eq!(session.action_count(), 0);
    assert_eq!(rewound_0, checkpoints[0]);
}

#[test]
fn strict_wire_validation_rejects_malformed_coords_contexts_decks_states_playmats_and_ai() {
    use lablife_wasm::wire::{
        WireActiveMoveContext, WireAfterMove, WireGamePhase, WireGoalSwapResume, parse_coord_key,
        wire_cards_to_slice, wire_deck_to_map_and_slice,
    };
    use lablife_wasm::{parse_playmat_spec_inner, run_simulation_json_inner};

    // 1. parse_coord_key rejects trailing segments
    assert_eq!(parse_coord_key("1,-2").expect("valid coord").q, 1);
    assert!(parse_coord_key("1,2,3").is_err());

    // 2. WireActiveMoveContext rejects ChoosePower without after_move_card_id
    let bad_mv = WireActiveMoveContext {
        target_player_id: 0,
        controller_player_id: 0,
        steps_remaining: 3,
        after_move: WireAfterMove::ChoosePower,
        after_move_card_id: None,
        after_move_is_greed: false,
        after_move_greed_depth: 0,
    };
    assert!(bad_mv.to_core().is_err());

    // 3. wire_state_to_core rejects missing reason_kind, mismatched player id, invalid player count,
    //    hand_known_by length mismatch, invalid side_hustle_followup, and side_hustle_chain_powers without sources
    let base = sample_wire_state(RulesetSpec::canonical(), 0);

    let mut bad_resume = base.clone();
    bad_resume.phase = WireGamePhase::SelectSwappedGoal {
        player_id: 0,
        candidates: vec![1, 2],
        resume: WireGoalSwapResume::VoidMove {
            mv: WireActiveMoveContext {
                target_player_id: 0,
                controller_player_id: 0,
                steps_remaining: 1,
                after_move: WireAfterMove::ChoosePower,
                after_move_card_id: None,
                after_move_is_greed: false,
                after_move_greed_depth: 0,
            },
        },
    };
    assert!(wire_state_to_core(&bad_resume).is_err());

    let mut bad_reason = base.clone();
    bad_reason.phase = WireGamePhase::GameOver {
        winner_ids: vec![0],
        reason: "done".to_owned(),
        reason_kind: None,
    };
    assert!(wire_state_to_core(&bad_reason).is_err());

    let mut bad_sh_chain = base.clone();
    bad_sh_chain.phase = WireGamePhase::ChoosePower {
        played_card_id: 1,
        is_greed_bonus: false,
        greed_depth: 0,
        side_hustle_chain_sources: None,
        side_hustle_chain_powers: Some(vec![Power::Luck]),
    };
    assert!(wire_state_to_core(&bad_sh_chain).is_err());

    let mut bad_pid = base.clone();
    bad_pid.players[0].id = 1;
    assert!(wire_state_to_core(&bad_pid).is_err());

    let mut bad_pcount = base.clone();
    bad_pcount.players.truncate(1);
    assert!(wire_state_to_core(&bad_pcount).is_err());

    let mut bad_known = base.clone();
    bad_known.players[0].hand_known_by = vec![1]; // len 1 != hand.len()
    assert!(wire_state_to_core(&bad_known).is_err());

    let mut bad_sh = base.clone();
    bad_sh.side_hustle_followup = Some((1, Power::Curiosity, 0));
    assert!(wire_state_to_core(&bad_sh).is_err());

    // 4. wire_cards_to_slice / wire_deck_to_map_and_slice reject key/id mismatch, gaps, dupes, oversized IDs
    let sample_card = base.cards_by_id["1"].clone();
    let mut mismatch_map = BTreeMap::new();
    mismatch_map.insert("2".to_owned(), sample_card.clone());
    assert!(wire_cards_to_slice(&mismatch_map).is_err());

    let mut sparse_map = BTreeMap::new();
    let mut card_3 = sample_card.clone();
    card_3.id = 3;
    sparse_map.insert("1".to_owned(), sample_card.clone());
    sparse_map.insert("3".to_owned(), card_3);
    assert!(wire_cards_to_slice(&sparse_map).is_err());

    let mut huge_map = BTreeMap::new();
    let mut huge_card = sample_card.clone();
    huge_card.id = u16::MAX;
    huge_map.insert(u16::MAX.to_string(), huge_card);
    assert!(wire_cards_to_slice(&huge_map).is_err());

    assert!(wire_deck_to_map_and_slice(vec![sample_card.clone(), sample_card]).is_err());

    // 5. parse_playmat_spec_inner validates i16 bounds, 1..=12 radius, and rim modes (full18-loops | half9-loops)
    assert_eq!(parse_playmat_spec_inner(-1, None).expect("open"), None);
    assert!(parse_playmat_spec_inner(0, None).is_err());
    assert!(parse_playmat_spec_inner(13, None).is_err());
    assert!(parse_playmat_spec_inner(i32::MAX, None).is_err());
    assert!(parse_playmat_spec_inner(3, Some("six-loops")).is_err());
    assert!(parse_playmat_spec_inner(3, Some("full18-loops")).is_ok());
    assert!(parse_playmat_spec_inner(3, Some("half9-loops")).is_ok());
    assert!(parse_playmat_spec_inner(3, Some("")).is_err());
    assert!(parse_playmat_spec_inner(3, Some("bogus-rim")).is_err());

    // 6. choose_ai_action_checked & run_simulation_json_inner reject unknown/empty difficulties
    let live_core = wire_state_to_core(&base).expect("live core");
    let mut rng = 42u32;
    assert!(
        choose_ai_action_checked(&live_core, "not-a-difficulty", &mut rng, 0, "default").is_err()
    );
    assert!(choose_ai_action_checked(&live_core, "medium", &mut rng, 0, "default").is_ok());

    let empty_sim = serde_json::json!({
        "games": 1,
        "difficulties": [],
        "ruleset": base.ruleset,
        "targetPoints": 7,
        "seedPrefix": "sim-err",
        "maxStepsPerGame": 50,
        "checkInvariants": false,
        "prebuiltDecks": null,
        "alphazeroSims": null
    })
    .to_string();
    assert!(run_simulation_json_inner(&empty_sim).is_err());

    let bad_diff_sim = serde_json::json!({
        "games": 1,
        "difficulties": ["medium", "bogus"],
        "ruleset": base.ruleset,
        "targetPoints": 7,
        "seedPrefix": "sim-err",
        "maxStepsPerGame": 50,
        "checkInvariants": false,
        "prebuiltDecks": null,
        "alphazeroSims": null
    })
    .to_string();
    assert!(run_simulation_json_inner(&bad_diff_sim).is_err());
}

#[test]
fn replay_entry_points_enforce_max_replay_bytes_before_json_parsing() {
    // Deliberately malformed JSON exceeding MAX_REPLAY_BYTES proves size rejection runs BEFORE
    // serde_json::from_str allocates or parses the payload.
    let huge_malformed = "{".repeat(MAX_REPLAY_BYTES + 1);

    let wire_err = wire_replay_to_canonical_json(&huge_malformed)
        .expect_err("oversized wire replay must fail before JSON parsing");
    assert!(
        matches!(
            wire_err,
            lablife_wasm::WasmError::ReplayValidation(
                lablife_core::ReplayValidationError::PayloadTooLarge { .. }
            )
        ),
        "expected typed PayloadTooLarge error, got: {wire_err:?}"
    );
    assert!(
        wire_err.to_string().contains("exceeds maximum size"),
        "expected size error before JSON parse, got: {wire_err}"
    );

    let session_err = WasmGameSession::from_replay_with_options_inner(&huge_malformed, None, None)
        .err()
        .expect("oversized session replay must fail before JSON parsing");
    assert!(
        matches!(
            session_err,
            lablife_wasm::WasmError::ReplayValidation(
                lablife_core::ReplayValidationError::PayloadTooLarge { .. }
            )
        ),
        "expected typed PayloadTooLarge error, got: {session_err:?}"
    );

    let solo_err = lablife_wasm::WasmSoloSession::from_replay_json_inner(&huge_malformed)
        .err()
        .expect("oversized solo replay must fail before JSON parsing");
    assert!(
        matches!(
            solo_err,
            lablife_wasm::WasmError::ReplayValidation(
                lablife_core::ReplayValidationError::PayloadTooLarge { .. }
            )
        ),
        "expected typed PayloadTooLarge error, got: {solo_err:?}"
    );
    assert!(
        session_err.to_string().contains("exceeds maximum size"),
        "expected size error before JSON parse, got: {session_err}"
    );
}

#[test]
fn wasm_create_game_and_session_validate_and_trim_seed_consistently() {
    let base = sample_wire_state(RulesetSpec::canonical(), 0);
    let make_req = |seed: &str| {
        serde_json::json!({
            "seed": seed,
            "players": [
                { "name": "Alice", "control": "human", "color": "#e05347" },
                { "name": "Bob", "control": "human", "color": "#0f9aa8" }
            ],
            "targetPoints": 10,
            "ruleset": base.ruleset,
            "deck": null,
            "deckConfig": null
        })
        .to_string()
    };

    let oversized_seed = "z".repeat(MAX_SEED_LEN + 1);
    for bad_seed in ["", "   \t\n ", oversized_seed.as_str()] {
        let req = make_req(bad_seed);
        assert!(
            create_game_json_inner(&req).is_err(),
            "wasm_create_game must reject invalid seed of len {}",
            bad_seed.len()
        );
        assert!(
            WasmGameSession::from_request_json_inner(&req).is_err(),
            "WasmGameSession must reject invalid seed of len {}",
            bad_seed.len()
        );
    }

    let padded_req = make_req("  trimmed-wasm-seed  ");
    let clean_req = make_req("trimmed-wasm-seed");

    let padded_wire: WireGameState = serde_json::from_str(
        &create_game_json_inner(&padded_req).expect("padded wasm_create_game"),
    )
    .expect("parse padded wire state");
    let clean_wire: WireGameState =
        serde_json::from_str(&create_game_json_inner(&clean_req).expect("clean wasm_create_game"))
            .expect("parse clean wire state");

    assert_eq!(padded_wire.seed, "trimmed-wasm-seed");
    assert_eq!(padded_wire.draw_pile, clean_wire.draw_pile);
    assert_eq!(padded_wire.players[0].hand, clean_wire.players[0].hand);

    let session =
        WasmGameSession::from_request_json_inner(&padded_req).expect("padded session creation");
    let session_wire: WireGameState =
        serde_json::from_str(&session.state_json_inner(false).expect("session state json"))
            .expect("parse session wire state");
    assert_eq!(session_wire.seed, "trimmed-wasm-seed");
    assert_eq!(session_wire.draw_pile, clean_wire.draw_pile);
    assert_eq!(session_wire.players[0].hand, clean_wire.players[0].hand);
}

#[test]
#[ignore = "m3-mp perf benchmark: WasmGameSession apply_action_and_state latency across 80-turn match"]
fn bench_m3_wasm_session_80_turn_latency() {
    use std::hint::black_box;
    use std::time::Instant;

    let ws = sample_wire_state(RulesetSpec::canonical(), 0);
    // High target so a 2P match easily exceeds 80 turns with realistic board & event growth.
    let req_json = serde_json::json!({
        "seed": "m3-wasm-80-turn-bench",
        "players": [
            { "name": "Alice", "control": "human", "color": "#e05347" },
            { "name": "Bob", "control": "human", "color": "#0f9aa8" }
        ],
        "targetPoints": 60,
        "ruleset": ws.ruleset,
        "deck": null,
        "deckConfig": null
    })
    .to_string();

    // First precompute the deterministic action JSON sequence across an 80+ turn match
    // so timing measures ONLY WasmGameSession::apply_action_and_state_inner (excluding AI/legal lookup).
    let mut driver = WasmGameSession::from_request_json_inner(&req_json).expect("driver session");
    let mut action_log: Vec<(u32, String)> = Vec::new();
    let mut step_rng = 0x5EED_1234u32;
    loop {
        if driver.is_game_over() {
            break;
        }
        let state_snapshot: WireGameState =
            serde_json::from_str(&driver.state_json_inner(false).expect("snap")).expect("parse");
        let cur_turn = state_snapshot.turn;
        if cur_turn > 85 {
            break;
        }
        let legal_raw = driver.legal_actions_json_inner(0).expect("legal");
        let legal: Vec<WireGameAction> = serde_json::from_str(&legal_raw).expect("parse legal");
        if legal.is_empty() {
            break;
        }
        step_rng = step_rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let pick = &legal[(step_rng as usize) % legal.len()];
        let act_json = serde_json::to_string(pick).expect("ser act");
        let res = driver
            .apply_action_and_state_inner(&act_json, false)
            .expect("apply");
        assert!(
            res.contains("\"ok\":true"),
            "action failed at turn {cur_turn}"
        );
        action_log.push((cur_turn, act_json));
    }

    let final_snap: WireGameState =
        serde_json::from_str(&driver.state_json_inner(false).expect("final")).expect("parse final");
    eprintln!(
        "[bench] Recorded {} actions reaching turn={} with {} events",
        action_log.len(),
        final_snap.turn,
        final_snap.events.len()
    );
    assert!(
        final_snap.turn >= 80,
        "expected >= 80 turns, reached {}",
        final_snap.turn
    );

    // Replay the exact recorded action_log 5 times to average out jitter, measuring
    // apply_action_and_state_inner per action bucketed by turn (turn 5, turn 30, turn 80, and full match).
    let reps = 5usize;
    let mut sum_total_ns = 0u128;
    let mut bucket_t5 = (0u128, 0usize);
    let mut bucket_t30 = (0u128, 0usize);
    let mut bucket_t80 = (0u128, 0usize);
    let mut state_probe_t5 = 0.0f64;
    let mut state_probe_t30 = 0.0f64;
    let mut state_probe_t80 = 0.0f64;
    let mut events_t5 = 0usize;
    let mut events_t30 = 0usize;
    let mut events_t80 = 0usize;

    for rep in 0..reps {
        let mut sess = WasmGameSession::from_request_json_inner(&req_json).expect("sess");
        let mut probed_5 = false;
        let mut probed_30 = false;
        let mut probed_80 = false;
        for (turn, act_json) in &action_log {
            let t0 = Instant::now();
            let out = sess
                .apply_action_and_state_inner(black_box(act_json), false)
                .expect("apply");
            let dt = t0.elapsed().as_nanos();
            black_box(out);
            sum_total_ns += dt;
            if *turn == 5 {
                bucket_t5.0 += dt;
                bucket_t5.1 += 1;
            } else if *turn == 30 {
                bucket_t30.0 += dt;
                bucket_t30.1 += 1;
            } else if *turn == 80 {
                bucket_t80.0 += dt;
                bucket_t80.1 += 1;
            }
            if rep == reps - 1 {
                let probe = |s: &WasmGameSession| -> (f64, usize) {
                    let parsed: WireGameState =
                        serde_json::from_str(&s.state_json_inner(false).expect("s")).expect("p");
                    let ev_cnt = parsed.events.len();
                    for _ in 0..20 {
                        black_box(s.state_json_inner(false).expect("w"));
                    }
                    let pt = Instant::now();
                    for _ in 0..200 {
                        black_box(s.state_json_inner(false).expect("p"));
                    }
                    (pt.elapsed().as_secs_f64() * 1e6 / 200.0, ev_cnt)
                };
                if *turn == 5 && !probed_5 {
                    probed_5 = true;
                    (state_probe_t5, events_t5) = probe(&sess);
                } else if *turn == 30 && !probed_30 {
                    probed_30 = true;
                    (state_probe_t30, events_t30) = probe(&sess);
                } else if *turn == 80 && !probed_80 {
                    probed_80 = true;
                    (state_probe_t80, events_t80) = probe(&sess);
                }
            }
        }
    }

    let avg_us = |b: (u128, usize)| b.0 as f64 / (b.1.max(1) as f64) / 1000.0;
    let total_ms = sum_total_ns as f64 / (reps as f64) / 1e6;
    let avg_all_us = sum_total_ns as f64 / ((action_log.len() * reps) as f64) / 1000.0;
    eprintln!(
        "[bench] WasmGameSession::apply_action_and_state_inner ({} actions, {reps} reps):",
        action_log.len()
    );
    eprintln!(
        "  turn  5 ({events_t5:3} events): apply={:6.1} us/act | state_json={state_probe_t5:6.1} us",
        avg_us(bucket_t5)
    );
    eprintln!(
        "  turn 30 ({events_t30:3} events): apply={:6.1} us/act | state_json={state_probe_t30:6.1} us",
        avg_us(bucket_t30)
    );
    eprintln!(
        "  turn 80 ({events_t80:3} events): apply={:6.1} us/act | state_json={state_probe_t80:6.1} us",
        avg_us(bucket_t80)
    );
    eprintln!("  full match: {total_ms:6.2} ms total ({avg_all_us:6.1} us/act avg)");
}

#[test]
fn wasm_game_session_incremental_wire_events_matches_reference_verbatim() {
    let ws = sample_wire_state(RulesetSpec::canonical(), 0);
    let players_json = serde_json::json!([
        { "name": "Alice", "control": "human", "color": "#e05347" },
        { "name": "Bob", "control": "medium", "color": "#0f9aa8" }
    ]);
    let req_json = serde_json::json!({
        "seed": "wire-events-cache-parity",
        "players": players_json,
        "targetPoints": 15,
        "ruleset": ws.ruleset,
        "deck": null,
        "deckConfig": null
    })
    .to_string();

    let assert_matches_reference = |sess: &WasmGameSession, label: &str| {
        let ref_slim = sess.build_wire_state_reference(false);
        let ref_full = sess.build_wire_state_reference(true);
        assert_eq!(
            sess.cached_wire_events(),
            ref_slim.events.as_slice(),
            "cached_wire_events mismatch at {label}"
        );
        let expected_slim_json = serde_json::to_string(&ref_slim).expect("ser ref slim");
        let expected_full_json = serde_json::to_string(&ref_full).expect("ser ref full");
        assert_eq!(
            sess.state_json_inner(false).expect("slim json"),
            expected_slim_json,
            "slim state_json byte mismatch at {label}"
        );
        assert_eq!(
            sess.state_json_inner(true).expect("full json"),
            expected_full_json,
            "full state_json byte mismatch at {label}"
        );
    };

    let mut session = WasmGameSession::from_request_json_inner(&req_json).expect("create session");
    // 1. Initial state
    assert_matches_reference(&session, "initial");

    // 2. Multi-turn play mixing apply_action_and_state_inner, apply_action_inner, and preview_action_inner
    let mut rng = 0x1357_9BDFu32;
    for step in 0..45 {
        if session.is_game_over() {
            break;
        }
        let legal_raw = session.legal_actions_json_inner(0).expect("legal");
        let legal: Vec<WireGameAction> = serde_json::from_str(&legal_raw).expect("parse legal");
        assert!(!legal.is_empty());
        rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let pick = &legal[(rng as usize) % legal.len()];
        let act_json = serde_json::to_string(pick).expect("ser act");

        // Preview before applying must match post-apply state verbatim without mutating session
        let preview_raw = session
            .preview_action_inner(&act_json, false)
            .expect("preview");
        assert_matches_reference(&session, &format!("after-preview-{step}"));

        if step % 5 == 4 {
            let _ = session.apply_action_inner(&act_json).expect("apply delta");
            let post_wrap = format!(
                "{{\"ok\":true,\"value\":{}}}",
                serde_json::to_string(&session.build_wire_state_reference(false)).expect("ser")
            );
            assert_eq!(
                preview_raw, post_wrap,
                "preview_action_inner mismatch vs post-apply reference at step {step}"
            );
        } else {
            let applied_raw = session
                .apply_action_and_state_inner(&act_json, false)
                .expect("apply_and_state");
            let ref_wrap = format!(
                "{{\"ok\":true,\"value\":{}}}",
                serde_json::to_string(&session.build_wire_state_reference(false)).expect("ser")
            );
            assert_eq!(
                applied_raw, ref_wrap,
                "apply_action_and_state_inner byte mismatch at step {step}"
            );
            assert_eq!(
                preview_raw, applied_raw,
                "preview_action_inner mismatch vs apply_action_and_state_inner at step {step}"
            );
        }
        assert_matches_reference(&session, &format!("after-step-{step}"));
    }

    assert!(
        session.cached_wire_events().len() > 10,
        "expected >10 accumulated events, got {}",
        session.cached_wire_events().len()
    );

    // 3. from_replay_with_options_inner preserves exact wire_events cache parity
    let replay_json = session.to_replay_json_inner().expect("to_replay");
    let players_str = players_json.to_string();
    let replayed =
        WasmGameSession::from_replay_with_options_inner(&replay_json, Some(&players_str), None)
            .expect("from_replay");
    assert_matches_reference(&replayed, "from-replay");
    assert_eq!(
        replayed.cached_wire_events().len(),
        session.cached_wire_events().len()
    );
    // All non-init events (seq >= 2) must match the live session verbatim
    assert_eq!(
        &replayed.cached_wire_events()[1..],
        &session.cached_wire_events()[1..]
    );

    // 4. rewind_to_inner syncs wire_events & wire_events_json verbatim across multiple points
    let total_actions = session.action_count();
    for target in [total_actions / 2, 6, 1, 0] {
        let rewound_json = session.rewind_to_inner(target, false).expect("rewind");
        let ref_json =
            serde_json::to_string(&session.build_wire_state_reference(false)).expect("ser");
        assert_eq!(
            rewound_json, ref_json,
            "rewind_to({target}) json byte mismatch"
        );
        assert_matches_reference(&session, &format!("rewind-{target}"));
    }
    assert_eq!(session.cached_wire_events().len(), 1);
}

#[test]
fn model_slots_validate_magic_isolate_distinct_slots_and_reset_rule_cache_on_overwrite() {
    use lablife_ai::fast_net::FastNet;
    use lablife_wasm::{
        load_model_slot_inner, model_slot_has_rule_cache, wasm_has_model_slot,
        wasm_last_weight_load_error, wasm_load_model_slot,
    };

    let slot_a = "test-slot-alpha";
    let slot_b = "test-slot-beta";
    assert!(!wasm_has_model_slot(slot_a));
    assert!(!wasm_has_model_slot(slot_b));
    assert!(!model_slot_has_rule_cache(slot_a));

    // 1. Invalid magic bytes are rejected, leave slot unloaded, and populate wasm_last_weight_load_error.
    let bad_err = load_model_slot_inner(slot_a, b"NOPE-INVALID-MAGIC-BYTES")
        .expect_err("invalid magic bytes must be rejected");
    assert!(
        matches!(bad_err, lablife_wasm::WasmError::Weights(_)),
        "expected WasmError::Weights, got: {bad_err:?}"
    );
    let bad_msg = bad_err.to_string();
    assert_ne!(bad_msg, "", "expected descriptive invalid-magic error");
    assert!(!wasm_has_model_slot(slot_a));
    assert_eq!(
        wasm_last_weight_load_error().as_deref(),
        Some(bad_msg.as_str())
    );

    // 2. Valid LLNN bytes load into slot A via wasm_load_model_slot and clear last_weight_load_error.
    let bytes_a1 = FastNet::deterministic_random(101).to_bytes();
    wasm_load_model_slot(slot_a, &bytes_a1).expect("valid LLNN load into slot A");
    assert!(wasm_has_model_slot(slot_a));
    assert!(!wasm_has_model_slot(slot_b));
    assert_eq!(wasm_last_weight_load_error(), None);
    assert!(
        !model_slot_has_rule_cache(slot_a),
        "freshly loaded slot starts with empty rule_cache"
    );

    // 3. Running AlphaZero MCTS on slot A populates slot A's rule_cache while keeping slot B isolated.
    let ws = sample_wire_state(RulesetSpec::canonical(), 0);
    let live_core = wire_state_to_core(&ws).expect("live core");
    let mut rng = 77u32;
    let chosen_a1 = choose_ai_action_checked(&live_core, "az-club", &mut rng, 2, slot_a)
        .expect("AZ action on slot A");
    assert!(get_legal_actions(&live_core, 64).contains(&chosen_a1));
    assert!(
        model_slot_has_rule_cache(slot_a),
        "MCTS evaluation must populate rule_cache on slot A"
    );
    assert!(!wasm_has_model_slot(slot_b));
    assert!(!model_slot_has_rule_cache(slot_b));

    // 4. Load distinct model into slot B; verify slot isolation and that a failed reload on slot B
    //    records wasm_last_weight_load_error WITHOUT clobbering slot B or slot A's cached state.
    let bytes_b = FastNet::deterministic_random(202).to_bytes();
    load_model_slot_inner(slot_b, &bytes_b).expect("load slot B");
    assert!(wasm_has_model_slot(slot_a));
    assert!(wasm_has_model_slot(slot_b));
    assert!(model_slot_has_rule_cache(slot_a));
    assert!(!model_slot_has_rule_cache(slot_b));

    let bad_b_err =
        load_model_slot_inner(slot_b, b"BAD!").expect_err("corrupt reload on slot B must fail");
    let bad_b_msg = bad_b_err.to_string();
    assert_eq!(
        wasm_last_weight_load_error().as_deref(),
        Some(bad_b_msg.as_str())
    );
    assert!(
        wasm_has_model_slot(slot_b),
        "failed reload must preserve prior valid model in slot B"
    );
    assert!(
        model_slot_has_rule_cache(slot_a),
        "failed reload on slot B must not affect slot A"
    );

    // 5. Overwriting slot A with a new model clears wasm_last_weight_load_error AND resets
    //    slot A's rule_cache cleanly to None before the next evaluation rebuilds it.
    let bytes_a2 = FastNet::deterministic_random(303).to_bytes();
    load_model_slot_inner(slot_a, &bytes_a2).expect("overwrite slot A");
    assert!(wasm_has_model_slot(slot_a));
    assert_eq!(wasm_last_weight_load_error(), None);
    assert!(
        !model_slot_has_rule_cache(slot_a),
        "overwriting an existing slot MUST reset its rule_cache cleanly"
    );
    let chosen_a2 = choose_ai_action_checked(&live_core, "az-club", &mut rng, 2, slot_a)
        .expect("AZ action on overwritten slot A");
    assert!(get_legal_actions(&live_core, 64).contains(&chosen_a2));
    assert!(model_slot_has_rule_cache(slot_a));
}

#[test]
fn wasm_error_taxonomy_maps_structured_variants_cleanly() {
    use lablife_wasm::wire::parse_coord_key;
    use lablife_wasm::{WasmError, parse_playmat_spec_inner};

    assert!(matches!(
        parse_coord_key("1,2,3"),
        Err(WasmError::InvalidCoord(_))
    ));
    assert!(matches!(
        parse_playmat_spec_inner(3, Some("bogus")),
        Err(WasmError::InvalidPlaymat(_))
    ));
    let ws = sample_wire_state(RulesetSpec::canonical(), 0);
    let core = wire_state_to_core(&ws).expect("core");
    let mut rng = 1u32;
    assert!(matches!(
        choose_ai_action_checked(&core, "bogus-tier", &mut rng, 0, "default"),
        Err(WasmError::InvalidDifficulty(_))
    ));
    let mut over = core;
    over.phase = GamePhase::GameOver {
        winner_ids: vec![0],
        reason: GameOverReason::TargetReached,
    };
    assert!(matches!(
        choose_ai_action_checked(&over, "hard", &mut rng, 0, "default"),
        Err(WasmError::AiUnavailable(_))
    ));
}

#[cfg(feature = "ts")]
#[test]
fn wasm_wire_types_ts_matches_generated_contract() {
    let generated = lablife_wasm::wire::render_wasm_types_ts();
    let target = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/contract/src/generated/wasmTypes.ts");
    if std::env::var("UPDATE_WASM_TYPES").as_deref() == Ok("1") {
        std::fs::write(&target, &generated).expect("write wasmTypes.ts");
    }
    let on_disk = std::fs::read_to_string(&target)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", target.display()));
    assert_eq!(
        on_disk, generated,
        "packages/contract/src/generated/wasmTypes.ts drifted from lablife-wasm wire DTOs; rerun with UPDATE_WASM_TYPES=1"
    );
}

#[test]
fn solo_wasm_sessions_cover_all_eight_presets_replay_rewind_and_hints() {
    use lablife_wasm::WasmSoloSession;
    use lablife_wasm::solo::{
        ALL_SOLO_PRESET_IDS, WireSoloAction, WireSoloState, all_solo_preset_meta,
        load_solo_model_slot_inner, wasm_has_solo_model_slot,
    };

    let presets = all_solo_preset_meta().expect("solo preset metadata");
    assert_eq!(presets.len(), 8);

    // Pin exact confirmed solo-confirm-v1-26 champion config_id hashes + hint engine routing.
    let expected_wave1 = [
        ("shadow-hunt-clean", "shadow-hunt-f8cd55a158d18e8e"),
        ("patron-tour-dual-lens", "patron-tour-9ac81a18ce80104a"),
        ("usurpers-wake-clean", "usurpers-wake-5f592673edd14b9a"),
        ("the-other-you-cross-twin", "the-other-you-e0eb804cc036cdf1"),
    ];
    for (id, expected_cfg_id) in expected_wave1 {
        let meta = presets
            .iter()
            .find(|p| p.id == id)
            .unwrap_or_else(|| panic!("missing wave1 preset {id}"));
        assert_eq!(meta.variant, "wave1");
        assert_eq!(meta.recommended_hint_engine, "ismcts32");
        assert_eq!(meta.config_id, expected_cfg_id, "config_id drift for {id}");
    }
    for meta in presets.iter().filter(|p| p.variant == "v7") {
        assert_eq!(meta.recommended_hint_engine, "az");
    }

    for &preset_id in &ALL_SOLO_PRESET_IDS {
        let meta = presets
            .iter()
            .find(|p| p.id == preset_id)
            .expect("preset meta");
        let seed = format!("solo-wire-{preset_id}");
        let mut sess =
            WasmSoloSession::from_preset_inner(&seed, preset_id).expect("create solo session");
        let full_raw = sess.state_json_inner(true).expect("full solo state");
        let full: WireSoloState = serde_json::from_str(&full_raw).expect("parse full solo state");
        assert_eq!(full.preset_id, preset_id);
        assert_eq!(full.cards_by_id.len(), 120);
        assert_eq!(full.events.len(), 1);
        assert_eq!(full.events[0].kind, "game-start");
        assert_eq!(full.action_count, 0);
        if let lablife_wasm::solo::WireSoloModeState::TheOtherYou {
            goal_quota_each, ..
        } = full.mode
        {
            let expected_quota = if preset_id == "the-other-you-cross-twin" {
                5
            } else {
                4
            };
            assert_eq!(goal_quota_each, expected_quota);
        }

        let slim_raw = sess.state_json_inner(false).expect("slim solo state");
        let slim: WireSoloState = serde_json::from_str(&slim_raw).expect("parse slim solo state");
        assert!(slim.cards_by_id.is_empty());

        let invariants: Vec<String> = serde_json::from_str(
            &sess
                .validate_invariants_json_inner()
                .expect("solo invariants"),
        )
        .expect("parse invariants");
        assert_eq!(invariants, Vec::<String>::new());

        // Illegal action rejected cleanly with ok:false + typed code.
        let bad_res: serde_json::Value = serde_json::from_str(
            &sess
                .apply_action_and_state_inner(r#"{"type":"power-gusto"}"#, false)
                .expect("illegal solo action JSON"),
        )
        .expect("parse illegal result");
        assert_eq!(bad_res["ok"], false);
        assert_eq!(sess.action_count(), 0);

        let bad_rot: serde_json::Value = serde_json::from_str(
            &sess
                .apply_action_and_state_inner(
                    r#"{"type":"play-card","cardId":1,"coord":{"q":0,"r":0},"rotation":6}"#,
                    false,
                )
                .expect("bad rotation JSON"),
        )
        .expect("parse bad rotation");
        assert_eq!(bad_rot["ok"], false);
        assert_eq!(bad_rot["error"]["code"], "INVALID_ACTION");

        // Step 6 legal actions via hint fallback (works even without loaded LLNN weights).
        for step in 0..6 {
            if sess.is_game_over() {
                break;
            }
            let hint_raw = sess
                .choose_hint_action_json_inner(
                    &meta.recommended_hint_engine,
                    &format!("{seed}-{step}"),
                    16,
                    None,
                )
                .expect("hint action");
            let hint_act: WireSoloAction =
                serde_json::from_str(&hint_raw).expect("parse hint action");
            let legal: Vec<WireSoloAction> =
                serde_json::from_str(&sess.legal_actions_json_inner(0).expect("legal actions"))
                    .expect("parse legal");
            assert!(!legal.is_empty());
            let apply_res: serde_json::Value = serde_json::from_str(
                &sess
                    .apply_action_and_state_inner(
                        &serde_json::to_string(&hint_act).expect("ser"),
                        false,
                    )
                    .expect("apply hint action"),
            )
            .expect("parse apply result");
            assert_eq!(
                apply_res["ok"], true,
                "hint action must be legal for {preset_id}"
            );
        }

        let count_after = sess.action_count();
        assert!(count_after >= 1);

        // Replay export + restore matches state & events.
        let replay_json = sess.to_replay_json_inner().expect("export solo replay");
        let restored =
            WasmSoloSession::from_replay_json_inner(&replay_json).expect("restore solo replay");
        assert_eq!(restored.action_count(), count_after);
        assert_eq!(
            restored.state_json_inner(false).expect("restored state"),
            sess.state_json_inner(false).expect("orig state")
        );

        // Label/is_control mutations on Wave 1 replays must still preserve exact Wave 1 presetId.
        if meta.variant == "wave1" {
            let mut altered: serde_json::Value =
                serde_json::from_str(&replay_json).expect("parse replay json");
            altered["config"]["label"] = serde_json::json!("custom/altered-label");
            altered["config"]["is_control"] = serde_json::json!(true);
            let altered_restored = WasmSoloSession::from_replay_json_inner(
                &serde_json::to_string(&altered).expect("serialize altered replay"),
            )
            .expect("restore altered-label wave1 replay");
            let altered_state: WireSoloState = serde_json::from_str(
                &altered_restored
                    .state_json_inner(false)
                    .expect("altered state"),
            )
            .expect("parse altered state");
            assert_eq!(
                altered_state.preset_id, preset_id,
                "altered label/is_control must still detect {preset_id}"
            );
        }

        // Rewind deterministically to action 0 and reject out-of-range.
        assert!(sess.rewind_to_inner(count_after + 1, false).is_err());
        let rewound = sess.rewind_to_inner(0, false).expect("rewind to 0");
        assert_eq!(sess.action_count(), 0);
        assert_eq!(rewound, slim_raw);

        // Unknown preset rejected cleanly.
        assert!(WasmSoloSession::from_preset_inner("bad", "unknown-preset").is_err());
    }

    // apply_action_inner delta event seq matches state_json / events_json (shifted past game-start seq=1).
    let mut seq_sess =
        WasmSoloSession::from_preset_inner("solo-seq-parity", "the-other-you").expect("seq sess");
    let first_hint = seq_sess
        .choose_hint_action_json_inner("greedy", "seq-hint", 0, None)
        .expect("greedy hint");
    let delta: serde_json::Value = serde_json::from_str(
        &seq_sess
            .apply_action_inner(&first_hint)
            .expect("apply_action_inner"),
    )
    .expect("parse delta");
    let delta_events = delta["events"].as_array().expect("delta events array");
    assert_ne!(delta_events.len(), 0);
    let state_after: WireSoloState =
        serde_json::from_str(&seq_sess.state_json_inner(false).expect("state after"))
            .expect("parse state after");
    let events_after: serde_json::Value =
        serde_json::from_str(&seq_sess.events_json_inner().expect("events after"))
            .expect("parse events after");
    let state_tail: Vec<u32> = state_after.events[1..].iter().map(|e| e.seq).collect();
    let delta_seqs: Vec<u32> = delta_events
        .iter()
        .map(|e| e["seq"].as_u64().expect("u64 seq") as u32)
        .collect();
    let events_tail: Vec<u32> = events_after.as_array().expect("events array")[1..]
        .iter()
        .map(|e| e["seq"].as_u64().expect("u64 seq") as u32)
        .collect();
    assert_eq!(delta_seqs, state_tail);
    assert_eq!(delta_seqs, events_tail);
    assert!(delta_seqs[0] > 1);

    // Solo model slot rejects corrupt bytes and validates LLNN round-trip cleanly.
    assert!(load_solo_model_slot_inner("test-solo", b"not-llnn").is_err());
    assert!(!wasm_has_solo_model_slot("test-solo"));
    let fake_bytes = lablife_solo_ai::SoloFastNet::deterministic_random(42).to_bytes();
    load_solo_model_slot_inner("test-solo", &fake_bytes).expect("load deterministic SoloFastNet");
    assert!(wasm_has_solo_model_slot("test-solo"));
    let sess = WasmSoloSession::from_preset_inner("solo-nn-seed", "shadow-hunt").expect("session");
    let nn_hint = sess
        .choose_hint_action_json_inner("pol", "nn-hint", 0, Some("test-solo"))
        .expect("neural policy hint");
    assert!(serde_json::from_str::<WireSoloAction>(&nn_hint).is_ok());
}
