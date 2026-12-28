use lablife_core::{
    DeckGenerationConfig, GameReplay, MAX_REPLAY_BYTES, MAX_SEED_LEN, Portal,
    RULESET_SCHEMA_VERSION, default_canonical_deck,
};
use lablife_rules::GameSession;
use lablife_rules::engine::get_legal_actions;
use lablife_rules::types::{
    Facing, GameAction, GameOverReason, GamePhase, OverdriveMode, RulesetConfig, TwoPlayerMode,
};
use lablife_wasm::wire::{
    WireCardDef, WireGameAction, WireGameState, WireRulesetConfig, WireTilePos, core_state_to_wire,
    wire_state_to_core,
};
use lablife_wasm::{
    WasmGameSession, choose_ai_action_checked, create_game_json_inner,
    create_session_from_request_json, wire_replay_to_canonical_json,
};
use std::collections::BTreeMap;

fn sample_wire_state(overdrive_mode: OverdriveMode, reshuffles: u32) -> WireGameState {
    let mut core_rs = RulesetConfig::canonical();
    core_rs.overdrive_mode = overdrive_mode;
    let mut core = lablife_rules::engine::create_game("wire-test-seed", 2, 10, core_rs, None)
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
    let mut wire_rs: WireRulesetConfig = serde_json::from_str(
        r#"{
          "id": "test",
          "name": "Test",
          "description": "Test",
          "commandSteps": 5,
          "matchPoints": 2,
          "mismatchPoints": -1,
          "deadEndPenalty": -1,
          "allowNegativeScores": false,
          "initialHandSize": 5,
          "targetPointsByPlayerCount": { "2": 10 },
          "connectivityMode": "touched-only",
          "reorientMustFlip": true,
          "powerChainMode": "no-repeat-power",
          "commandCanWinOnOtherTurn": true,
          "stealthScoring": "all-entered",
          "stealthAllowRevisitCard": true,
          "deckExhaustionMode": "reshuffle-then-sudden-death",
          "voidOnEmptyDeck": "keep-goal",
          "deadlockMode": "draw-tie",
          "placementOverflowMode": "replace-to-discard",
          "infinitePlaymat": false,
          "disabledPowers": []
        }"#,
    )
    .expect("wire ruleset json");
    wire_rs.overdrive_mode = overdrive_mode;
    core_state_to_wire(
        &core,
        "seed".to_owned(),
        wire_rs,
        &player_meta,
        cards_by_id,
        Vec::new(),
    )
}

#[test]
fn wire_round_trip_preserves_reshuffles_for_overdrive_mode() {
    let ws = sample_wire_state(OverdriveMode::BonusMatchPoint, 1);
    assert_eq!(ws.reshuffles, 1);
    let json = serde_json::to_string(&ws).expect("serialize");
    let parsed: WireGameState = serde_json::from_str(&json).expect("deserialize");
    let core = wire_state_to_core(&parsed).expect("to_core");
    assert_eq!(core.telemetry.reshuffles, 1);
    assert!(core.is_overdrive_active());
    assert_eq!(core.effective_match_points(), 3);

    let ws_lower = sample_wire_state(OverdriveMode::LowerTargetByTwo, 2);
    let core_lower = wire_state_to_core(&ws_lower).expect("to_core");
    assert!(core_lower.is_overdrive_active());
    assert_eq!(core_lower.effective_target_points(), 8);
}

#[test]
fn wire_round_trip_preserves_game_over_reason_kind() {
    for reason in [
        GameOverReason::TargetReached,
        GameOverReason::SuddenDeathEnded,
        GameOverReason::DrawExhausted,
        GameOverReason::DeadlockTie,
    ] {
        let mut ws = sample_wire_state(OverdriveMode::None, 0);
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
    let base = sample_wire_state(OverdriveMode::None, 0);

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
    let ws = sample_wire_state(OverdriveMode::None, 0);
    let mut core = wire_state_to_core(&ws).expect("to_core");
    core.phase = GamePhase::GameOver {
        winner_ids: vec![0],
        reason: GameOverReason::TargetReached,
    };
    let mut rng = 7u32;
    assert!(choose_ai_action_checked(&core, "hard", &mut rng, 0, "default").is_err());
    assert!(choose_ai_action_checked(&core, "alphazero-standard", &mut rng, 4, "default").is_err());

    // Synthetic non-terminal deadlock (SetupGoal with empty hand -> 0 legal actions) must also Err cleanly.
    let mut deadlocked = wire_state_to_core(&ws).expect("to_core");
    deadlocked.players[0].hand.clear();
    assert_eq!(get_legal_actions(&deadlocked, 1), [] as [GameAction; 0]);
    assert!(choose_ai_action_checked(&deadlocked, "medium", &mut rng, 0, "default").is_err());
}

#[test]
fn session_creation_forwards_deck_config_matching_canonical_deck() {
    let ws = sample_wire_state(OverdriveMode::None, 0);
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
fn target_reached_wire_message_uses_effective_team_score_and_target() {
    // 1. Overdrive LowerTargetByTwo: target 10 -> effective target 8.
    let ws = sample_wire_state(OverdriveMode::LowerTargetByTwo, 1);
    let mut core = wire_state_to_core(&ws).expect("to_core");
    core.players[0].score = 8;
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
        ws.seed.clone(),
        ws.ruleset.clone(),
        &player_meta,
        ws.cards_by_id.clone(),
        Vec::new(),
    );
    let lablife_wasm::wire::WireGamePhase::GameOver { reason, .. } = out.phase else {
        panic!("expected GameOver phase");
    };
    assert!(
        reason.contains("8 points (target 8)"),
        "expected effective target 8 in GameOver message, got: {reason}"
    );

    // 2. TwinExplorersSum: seats 0 & 2 combine (5 + 6 = 11) against target 10.
    let mut twin_rs = RulesetConfig::canonical();
    twin_rs.two_player_mode = TwoPlayerMode::TwinExplorersSum;
    let mut twin_core =
        lablife_rules::engine::create_game("twin-msg", 2, 10, twin_rs, None).expect("twin game");
    twin_core.players[0].score = 5;
    twin_core.players[2].score = 6;
    twin_core.phase = GamePhase::GameOver {
        winner_ids: vec![0, 2],
        reason: GameOverReason::TargetReached,
    };
    let mut twin_wire_rs = ws.ruleset;
    twin_wire_rs.two_player_mode = TwoPlayerMode::TwinExplorersSum;
    let twin_out = core_state_to_wire(
        &twin_core,
        "twin-msg".to_owned(),
        twin_wire_rs,
        &player_meta,
        ws.cards_by_id,
        Vec::new(),
    );
    let lablife_wasm::wire::WireGamePhase::GameOver { reason, .. } = twin_out.phase else {
        panic!("expected GameOver phase");
    };
    assert!(
        reason.contains("11 points (target 10)"),
        "expected combined team score 11 in GameOver message, got: {reason}"
    );
}

#[test]
fn wire_replay_to_canonical_json_round_trips_into_game_session() {
    let ws = sample_wire_state(OverdriveMode::None, 0);
    let mut session = GameSession::new(
        "playtest-replay-seed",
        vec!["Player 1".to_owned(), "Player 2".to_owned()],
        10,
        ws.ruleset.to_core(),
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
    let mut ws = sample_wire_state(OverdriveMode::None, 0);
    ws.ruleset.turn_order_mode = lablife_rules::types::TurnOrderMode::ChoicePerTurn;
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
            .is_board_connectivity_valid_inner(r#"["0,0"]"#, None, None)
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
        WireActiveMoveContext, WireAfterMove, WireGamePhase, parse_coord_key, wire_cards_to_slice,
        wire_deck_to_map_and_slice,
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

    // 3. wire_state_to_core rejects unknown source_kind, missing reason_kind, luck_chain_powers
    //    without sources, mismatched player id, invalid player count, invalid twin seats,
    //    invalid ruleset, and invalid side_hustle_followup
    let base = sample_wire_state(OverdriveMode::None, 0);

    let mut bad_source = base.clone();
    bad_source.phase = WireGamePhase::SelectSwappedGoal {
        player_id: 0,
        candidate_card_ids: vec![1, 2],
        source_kind: "bogus".to_owned(),
        mv: WireActiveMoveContext {
            target_player_id: 0,
            controller_player_id: 0,
            steps_remaining: 1,
            after_move: WireAfterMove::PlayCard,
            after_move_card_id: None,
            after_move_is_greed: false,
            after_move_greed_depth: 0,
        },
    };
    assert!(wire_state_to_core(&bad_source).is_err());

    let mut bad_reason = base.clone();
    bad_reason.phase = WireGamePhase::GameOver {
        winner_ids: vec![0],
        reason: "done".to_owned(),
        reason_kind: None,
    };
    assert!(wire_state_to_core(&bad_reason).is_err());

    let mut bad_lc = base.clone();
    bad_lc.phase = WireGamePhase::ChoosePower {
        played_card_id: 1,
        is_greed_bonus: false,
        greed_depth: 0,
        luck_chain_sources: None,
        luck_chain_powers: Some(vec![lablife_rules::types::Power::Luck]),
    };
    assert!(wire_state_to_core(&bad_lc).is_err());

    let mut bad_pid = base.clone();
    bad_pid.players[0].id = 1;
    assert!(wire_state_to_core(&bad_pid).is_err());

    let mut bad_pcount = base.clone();
    bad_pcount.players.truncate(1);
    assert!(wire_state_to_core(&bad_pcount).is_err());

    let mut bad_twin = base.clone();
    bad_twin.is_twin_explorers = true; // only 2 seats -> must fail!
    assert!(wire_state_to_core(&bad_twin).is_err());

    let mut bad_rs = base.clone();
    bad_rs.ruleset.deviance_mode = lablife_rules::types::DevianceMode::Sanctuary;
    bad_rs.ruleset.know_how_mode = lablife_rules::types::KnowHowMode::Sanctuary;
    assert!(wire_state_to_core(&bad_rs).is_err());

    let mut bad_sh = base.clone();
    bad_sh.side_hustle_followup = Some((1, lablife_rules::types::Power::Curiosity, 0));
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

    // 5. parse_playmat_spec_inner validates i16 bounds, 1..=12 radius, even six-loops, and rim modes
    assert_eq!(parse_playmat_spec_inner(-1, None).expect("open"), None);
    assert!(parse_playmat_spec_inner(0, None).is_err());
    assert!(parse_playmat_spec_inner(13, None).is_err());
    assert!(parse_playmat_spec_inner(i32::MAX, None).is_err());
    assert!(parse_playmat_spec_inner(2, Some("six-loops")).is_err());
    assert!(parse_playmat_spec_inner(3, Some("six-loops")).is_ok());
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
        wire_err.contains("exceeds maximum size"),
        "expected size error before JSON parse, got: {wire_err}"
    );

    let session_err = WasmGameSession::from_replay_with_options_inner(&huge_malformed, None, None)
        .err()
        .expect("oversized session replay must fail before JSON parsing");
    assert!(
        session_err.contains("exceeds maximum size"),
        "expected size error before JSON parse, got: {session_err}"
    );
}

#[test]
fn wasm_create_game_and_session_validate_and_trim_seed_consistently() {
    let base = sample_wire_state(OverdriveMode::None, 0);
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
