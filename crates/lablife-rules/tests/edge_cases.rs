#![allow(clippy::expect_used, clippy::panic)]

use lablife_core::{Portal, TileType};
use lablife_rules::engine::{apply_action, create_game, get_legal_actions, validate_invariants};
use lablife_rules::graph::{get_card_tiles, get_world_tile_type};
use lablife_rules::hex::{neighbor_coord, world_to_local_edge};
use lablife_rules::types::{
    ActiveMoveContext, AfterMove, AvatarAbility, CommandMode, DeckExhaustionMode, DevianceMode,
    EngineError, ExplorerState, Facing, GameAction, GameOverReason, GamePhase, GameState, HexCoord,
    PendingPowerContext, PlacedCard, Power, PowerSourceKey, RulesetConfig, SanctuaryMode, TilePos,
    VoidBehavior, VoidOnEmptyDeck,
};

fn advance_past_setup(mut state: GameState) -> GameState {
    for _ in 0..96 {
        if !matches!(
            state.phase,
            GamePhase::SetupGoal { .. }
                | GamePhase::SetupPlace { .. }
                | GamePhase::SetupExplorer { .. }
        ) {
            break;
        }
        let act = get_legal_actions(&state, 1)[0];
        state = apply_action(&state, act).expect("setup action");
    }
    state
}

fn pending_ctx(power: Power, played: u16, greed_depth: u8) -> PendingPowerContext {
    PendingPowerContext {
        power,
        source_key: PowerSourceKey::Played(played),
        chain_sources: vec![PowerSourceKey::Played(played)],
        chain_powers_mask: power.bit(),
        greed_depth,
    }
}

fn find_card_with_open_edges(state: &GameState, edges: &[u8]) -> (usize, u16, u8) {
    for (idx, &cid) in state.draw_pile.iter().enumerate() {
        let card = state.card(cid);
        for rot in 0..6u8 {
            if edges
                .iter()
                .all(|&e| card.tiles[world_to_local_edge(e, rot) as usize].has_outer_portal())
            {
                return (idx, cid, rot);
            }
        }
    }
    panic!("no card in draw_pile with open edges {edges:?}");
}

fn find_card_matching_pred(
    state: &GameState,
    edges_open: &[u8],
    edges_wall: &[u8],
    pred: impl Fn(&lablife_core::CardDef) -> bool,
) -> (usize, u16, u8) {
    for (idx, &cid) in state.draw_pile.iter().enumerate() {
        let card = state.card(cid);
        if !pred(card) {
            continue;
        }
        for rot in 0..6u8 {
            let open_ok = edges_open
                .iter()
                .all(|&e| card.tiles[world_to_local_edge(e, rot) as usize].has_outer_portal());
            let wall_ok = edges_wall
                .iter()
                .all(|&e| card.tiles[world_to_local_edge(e, rot) as usize] == TileType::Wall);
            if open_ok && wall_ok {
                return (idx, cid, rot);
            }
        }
    }
    panic!("no matching card found in draw_pile");
}

fn find_void_facing_pos(state: &GameState) -> TilePos {
    for placed in state.board.values() {
        for edge in 0..6u8 {
            if get_world_tile_type(placed, &state.cards, edge).has_outer_portal() {
                let n = neighbor_coord(placed.coord, edge);
                if !state.board.contains_key(&n) {
                    return TilePos {
                        coord: placed.coord,
                        world_edge: edge,
                        portal: Portal::Outer,
                    };
                }
            }
        }
    }
    panic!("no outer portal facing void on board");
}

#[test]
fn power_command_vs_ward_blocks_targeting_and_shields_negative_deltas() {
    let mut rs = RulesetConfig::canonical();
    rs.avatar_ability_charges = 1;
    rs.allow_negative_scores = true;
    rs.void_points = -2;
    rs.void_behavior = VoidBehavior::KeepGoal;

    let mut state =
        advance_past_setup(create_game("cmd-vs-ward", 2, 18, rs, None).expect("create_game"));
    state.active_player_index = 0;
    state.players[0].avatar_ability = AvatarAbility::Ward;
    state.players[0].avatar_charges = 1;
    state.players[0].score = 5;

    // Activate Ward on P0's turn -> sets ward_until_turn = turn + 2.
    let start_turn = state.turn;
    state = apply_action(&state, GameAction::UseAvatarAbility).expect("activate Ward");
    assert_eq!(state.players[0].ward_until_turn, start_turn + 2);
    assert_eq!(validate_invariants(&state), Vec::<String>::new());

    // While warded, P0 stepping into Void suffers 0 negative delta (shielded by Ward).
    let void_pos = find_void_facing_pos(&state);
    let mut ward_void = state.clone();
    ward_void.players[0].explorer = Some(ExplorerState {
        pos: void_pos,
        facing: Facing::Out,
    });
    ward_void.phase = GamePhase::Move(ActiveMoveContext {
        target_player_id: 0,
        controller_player_id: 0,
        steps_remaining: 1,
        after_move: AfterMove::PlayCard,
    });
    let after_void =
        apply_action(&ward_void, GameAction::StepMove { branch: None }).expect("void while warded");
    assert_eq!(
        after_void.players[0].score, 5,
        "Ward must zero negative void penalty"
    );

    // On P1's turn (start_turn + 1 < ward_until_turn), P1's Command MUST NOT target P0.
    state.turn = start_turn + 1;
    state.active_player_index = 1;
    let played = state.board.values().next().expect("board").card_id;
    state.phase = GamePhase::ResolvePower {
        pending: pending_ctx(Power::Command, played, 0),
        is_greed_bonus: false,
    };
    assert_eq!(
        get_legal_actions(&state, 16),
        vec![GameAction::PowerFizzle],
        "warded sole opponent must cause Power::Command to fizzle"
    );
    assert!(matches!(
        apply_action(
            &state,
            GameAction::PowerCommand {
                target_player_id: 0
            }
        ),
        Err(EngineError::IllegalTarget(_))
    ));

    // Once turn reaches ward_until_turn, Ward expires and P1 can Command P0 again.
    state.turn = start_turn + 2;
    assert_eq!(
        get_legal_actions(&state, 16),
        vec![GameAction::PowerCommand {
            target_player_id: 0
        }]
    );
    let commanded = apply_action(
        &state,
        GameAction::PowerCommand {
            target_player_id: 0,
        },
    )
    .expect("cmd ok");
    assert!(matches!(
        commanded.phase,
        GamePhase::Move(ActiveMoveContext {
            target_player_id: 0,
            controller_player_id: 1,
            ..
        })
    ));
}

#[test]
fn power_command_respects_sabotage_cooldown_turns() {
    let mut rs = RulesetConfig::canonical();
    rs.sabotage_cooldown_turns = 2;

    let mut state =
        advance_past_setup(create_game("cmd-cooldown", 3, 18, rs, None).expect("create_game"));
    let t0 = state.turn;
    let played = state.board.values().next().expect("board").card_id;
    state.active_player_index = 0;
    state.phase = GamePhase::ResolvePower {
        pending: pending_ctx(Power::Command, played, 0),
        is_greed_bonus: false,
    };

    // P0 commands P1 -> sets sabotage_immune_until_turn = t0 + 2 * 3 = t0 + 6.
    state = apply_action(
        &state,
        GameAction::PowerCommand {
            target_player_id: 1,
        },
    )
    .expect("initial command");
    assert_eq!(state.players[1].sabotage_immune_until_turn, t0 + 6);

    // Before expiry (turn = t0 + 5), P2 resolving Command or Charm must exclude & reject P1.
    state.turn = t0 + 5;
    state.active_player_index = 2;
    state.phase = GamePhase::ResolvePower {
        pending: pending_ctx(Power::Command, played, 0),
        is_greed_bonus: false,
    };
    let legal_cmd = get_legal_actions(&state, 16);
    assert_eq!(
        legal_cmd,
        vec![GameAction::PowerCommand {
            target_player_id: 0
        }]
    );
    assert!(matches!(
        apply_action(
            &state,
            GameAction::PowerCommand {
                target_player_id: 1
            }
        ),
        Err(EngineError::IllegalTarget(_))
    ));

    state.phase = GamePhase::ResolvePower {
        pending: pending_ctx(Power::Charm, played, 0),
        is_greed_bonus: false,
    };
    let legal_charm = get_legal_actions(&state, 16);
    assert!(
        legal_charm.iter().all(|a| !matches!(
            a,
            GameAction::PowerCharm {
                target_player_id: 1,
                ..
            }
        )),
        "Charm must also respect sabotage_cooldown_turns"
    );
    let p1_flip = state.players[1].explorer.expect("p1").facing.flip();
    assert!(matches!(
        apply_action(
            &state,
            GameAction::PowerCharm {
                target_player_id: 1,
                facing: p1_flip,
            }
        ),
        Err(EngineError::IllegalTarget(_))
    ));

    // At turn == t0 + 6, cooldown expires and P1 is targetable again.
    state.turn = t0 + 6;
    state.phase = GamePhase::ResolvePower {
        pending: pending_ctx(Power::Command, played, 0),
        is_greed_bonus: false,
    };
    let legal_after = get_legal_actions(&state, 16);
    assert!(legal_after.contains(&GameAction::PowerCommand {
        target_player_id: 1
    }));
    assert!(
        apply_action(
            &state,
            GameAction::PowerCommand {
                target_player_id: 1
            }
        )
        .is_ok()
    );
}

#[test]
fn power_command_vs_perimeter_and_inhabitants_sanctuary() {
    let mut rs = RulesetConfig::canonical();
    rs.deviance_mode = DevianceMode::Sanctuary;
    rs.sanctuary_mode = SanctuaryMode::PerimeterAndInhabitants;

    let mut state = advance_past_setup(
        create_game("cmd-perimeter-inhabitants", 4, 18, rs, None).expect("create_game"),
    );
    // Ensure board contains (-2,0), (0,0), (1,0), (2,0) so we can place seats at exact distances.
    let coords = [
        HexCoord::new(-2, 0),
        HexCoord::new(-1, 0),
        HexCoord::new(0, 0),
        HexCoord::new(1, 0),
        HexCoord::new(2, 0),
    ];
    for c in coords {
        if !state.board.contains_key(&c) {
            let cid = state.draw_pile.remove(0);
            state.board.insert(c, PlacedCard::new(cid, c, 0));
        }
    }
    let place_ex = |s: &mut GameState, pid: usize, c: HexCoord| {
        let pos = get_card_tiles(s.board.get(&c).expect("card"), &s.cards)[0];
        s.players[pid].explorer = Some(ExplorerState {
            pos,
            facing: Facing::In,
        });
    };
    place_ex(&mut state, 0, HexCoord::new(0, 0)); // attacker
    place_ex(&mut state, 1, HexCoord::new(1, 0)); // sanctuary caster (dist 0 from shield)
    place_ex(&mut state, 2, HexCoord::new(2, 0)); // adjacent inhabitant (dist 1 from shield)
    place_ex(&mut state, 3, HexCoord::new(-2, 0)); // far seat (dist 3 from shield)

    let played = state.board.get(&HexCoord::new(0, 0)).expect("0,0").card_id;
    state.active_player_index = 1;
    state.phase = GamePhase::ResolvePower {
        pending: pending_ctx(Power::Deviance, played, 0),
        is_greed_bonus: false,
    };
    state = apply_action(
        &state,
        GameAction::PowerSanctuary {
            protect_perimeter: true,
        },
    )
    .expect("activate PerimeterAndInhabitants");
    assert!(state.players[1].perimeter_protects_inhabitants);
    assert_eq!(
        state.players[1].perimeter_shield_coord,
        Some(HexCoord::new(1, 0))
    );

    // P0 tries Power::Command: P1 (dist 0) & P2 (dist 1) are shielded; only P3 (dist 3) is legal!
    state.active_player_index = 0;
    state.phase = GamePhase::ResolvePower {
        pending: pending_ctx(Power::Command, played, 0),
        is_greed_bonus: false,
    };
    assert_eq!(
        get_legal_actions(&state, 16),
        vec![GameAction::PowerCommand {
            target_player_id: 3
        }]
    );
    assert!(matches!(
        apply_action(
            &state,
            GameAction::PowerCommand {
                target_player_id: 1
            }
        ),
        Err(EngineError::IllegalTarget(_))
    ));
    assert!(matches!(
        apply_action(
            &state,
            GameAction::PowerCommand {
                target_player_id: 2
            }
        ),
        Err(EngineError::IllegalTarget(_))
    ));
    assert!(
        apply_action(
            &state,
            GameAction::PowerCommand {
                target_player_id: 3
            }
        )
        .is_ok()
    );

    // Contrast: PerimeterOnly sets perimeter_protects_inhabitants = false -> P1 and P2 remain targetable!
    state.players[1].perimeter_protects_inhabitants = false;
    let legal_perim_only = get_legal_actions(&state, 16);
    assert!(legal_perim_only.contains(&GameAction::PowerCommand {
        target_player_id: 1
    }));
    assert!(legal_perim_only.contains(&GameAction::PowerCommand {
        target_player_id: 2
    }));
}

#[test]
fn power_command_positional_only_zeroes_negative_deltas_and_preserves_positive() {
    let mut rs = RulesetConfig::canonical();
    rs.command_mode = CommandMode::PositionalOnly;
    rs.match_points = 3;
    rs.mismatch_points = -2;
    rs.dead_end_penalty = -2;
    rs.void_points = -2;
    rs.allow_negative_scores = true;
    rs.void_behavior = VoidBehavior::KeepGoal;

    let mut state = create_game("cmd-positional", 2, 20, rs, None).expect("create_game");
    for p_idx in 0..2 {
        let gid = state.players[p_idx].hand.remove(0);
        state.players[p_idx].goal_card_id = Some(gid);
        let extra = state.players[p_idx].hand.remove(0);
        state.discard_pile.push(extra);
    }
    let p1_goal_mask = state
        .card(state.players[1].goal_card_id.expect("g1"))
        .power_mask();

    // Build a hub at (0,0) with open portals on edges 0, 1, 2, 3:
    // - edge 2 -> (1,0): mismatch card for P1
    // - edge 5 -> (-1,0): matching card for P1
    // - edge 0 -> (0,-1): wall facing edge 3 (DeadEnd)
    // - edge 3 -> (0,1): empty hex (Void)
    let (i_hub, c_hub, r_hub) = find_card_with_open_edges(&state, &[0, 2, 3, 5]);
    state.draw_pile.remove(i_hub);
    let (i_mis, c_mis, r_mis) =
        find_card_matching_pred(&state, &[5], &[], |c| (c.power_mask() & p1_goal_mask) == 0);
    state.draw_pile.remove(i_mis);
    let (i_mat, c_mat, r_mat) =
        find_card_matching_pred(&state, &[2], &[], |c| (c.power_mask() & p1_goal_mask) != 0);
    state.draw_pile.remove(i_mat);
    let (i_wall, c_wall, r_wall) = find_card_matching_pred(&state, &[], &[3], |_| true);
    state.draw_pile.remove(i_wall);

    state.board.insert(
        HexCoord::new(0, 0),
        PlacedCard::new(c_hub, HexCoord::new(0, 0), r_hub),
    );
    state.board.insert(
        HexCoord::new(1, 0),
        PlacedCard::new(c_mis, HexCoord::new(1, 0), r_mis),
    );
    state.board.insert(
        HexCoord::new(-1, 0),
        PlacedCard::new(c_mat, HexCoord::new(-1, 0), r_mat),
    );
    state.board.insert(
        HexCoord::new(0, -1),
        PlacedCard::new(c_wall, HexCoord::new(0, -1), r_wall),
    );
    state.turn = 1;
    state.active_player_index = 0;
    state.players[0].score = 5;
    state.players[1].score = 5;
    let p0_tile = get_card_tiles(
        state.board.get(&HexCoord::new(0, 0)).expect("hub"),
        &state.cards,
    )[0];
    state.players[0].explorer = Some(ExplorerState {
        pos: p0_tile,
        facing: Facing::In,
    });

    let run_cmd_step = |base: &GameState, edge: u8| -> GameState {
        let mut s = base.clone();
        s.players[1].explorer = Some(ExplorerState {
            pos: TilePos {
                coord: HexCoord::new(0, 0),
                world_edge: edge,
                portal: Portal::Outer,
            },
            facing: Facing::Out,
        });
        s.phase = GamePhase::Move(ActiveMoveContext {
            target_player_id: 1,
            controller_player_id: 0,
            steps_remaining: 2,
            after_move: AfterMove::FinishPower {
                is_greed_bonus: false,
            },
        });
        apply_action(&s, GameAction::StepMove { branch: None }).expect("cmd step")
    };

    // 1. Mismatch card -> negative delta zeroed; P1 still moves onto (1,0)!
    let after_mis = run_cmd_step(&state, 2);
    assert_eq!(
        after_mis.players[1].explorer.expect("p1").pos.coord,
        HexCoord::new(1, 0)
    );
    assert_eq!(after_mis.players[1].score, 5);
    assert_eq!(after_mis.telemetry.command_damage_pts, 0);

    // 2. Dead end -> negative penalty zeroed; P1 flips facing!
    let after_dead = run_cmd_step(&state, 0);
    assert_eq!(after_dead.players[1].score, 5);
    assert_eq!(
        after_dead.players[1].explorer.expect("p1").facing,
        Facing::In
    );
    assert_eq!(
        after_dead.telemetry.dead_ends,
        state.telemetry.dead_ends + 1
    );
    assert_eq!(after_dead.telemetry.command_damage_pts, 0);

    // 3. Void -> negative penalty zeroed; P1 flips facing!
    let after_void = run_cmd_step(&state, 3);
    assert_eq!(after_void.players[1].score, 5);
    assert_eq!(
        after_void.players[1].explorer.expect("p1").facing,
        Facing::In
    );
    assert_eq!(after_void.telemetry.voids, state.telemetry.voids + 1);
    assert_eq!(after_void.telemetry.command_damage_pts, 0);

    // 4. Matching card -> positive +3 match points ARE still awarded to P1!
    let after_mat = run_cmd_step(&state, 5);
    assert_eq!(
        after_mat.players[1].explorer.expect("p1").pos.coord,
        HexCoord::new(-1, 0)
    );
    assert_eq!(after_mat.players[1].score, 8);
}

#[test]
fn power_command_hijack_score_attributes_matches_mismatches_and_hazards_to_commander() {
    let mut rs = RulesetConfig::canonical();
    rs.command_mode = CommandMode::HijackScore;
    rs.match_points = 3;
    rs.mismatch_points = -1;
    rs.dead_end_penalty = -1;
    rs.void_points = -2;
    rs.allow_negative_scores = true;
    rs.void_behavior = VoidBehavior::ReplaceGoal;

    let mut state = create_game("cmd-hijack-attr", 2, 20, rs, None).expect("create_game");
    for p_idx in 0..2 {
        let gid = state.players[p_idx].hand.remove(0);
        state.players[p_idx].goal_card_id = Some(gid);
        let extra = state.players[p_idx].hand.remove(0);
        state.discard_pile.push(extra);
    }
    let p0_goal_mask = state
        .card(state.players[0].goal_card_id.expect("g0"))
        .power_mask();
    let p1_goal_mask = state
        .card(state.players[1].goal_card_id.expect("g1"))
        .power_mask();

    let (i_hub, c_hub, r_hub) = find_card_with_open_edges(&state, &[0, 2, 3, 5]);
    state.draw_pile.remove(i_hub);
    // Card matching P0's goal (and NOT P1's if disjoint, else at least matching P0)
    let (i_p0_match, c_p0_match, r_p0_match) =
        find_card_matching_pred(&state, &[5], &[], |c| (c.power_mask() & p0_goal_mask) != 0);
    state.draw_pile.remove(i_p0_match);
    // Card mismatching P0's goal (even if matching P1's goal!)
    let (i_p0_mis, c_p0_mis, r_p0_mis) = find_card_matching_pred(&state, &[2], &[], |c| {
        (c.power_mask() & p0_goal_mask) == 0 && (c.power_mask() & p1_goal_mask) != 0
    });
    state.draw_pile.remove(i_p0_mis);
    let (i_wall, c_wall, r_wall) = find_card_matching_pred(&state, &[], &[3], |_| true);
    state.draw_pile.remove(i_wall);

    state.board.insert(
        HexCoord::new(0, 0),
        PlacedCard::new(c_hub, HexCoord::new(0, 0), r_hub),
    );
    state.board.insert(
        HexCoord::new(1, 0),
        PlacedCard::new(c_p0_match, HexCoord::new(1, 0), r_p0_match),
    );
    state.board.insert(
        HexCoord::new(-1, 0),
        PlacedCard::new(c_p0_mis, HexCoord::new(-1, 0), r_p0_mis),
    );
    state.board.insert(
        HexCoord::new(0, -1),
        PlacedCard::new(c_wall, HexCoord::new(0, -1), r_wall),
    );
    state.turn = 1;
    state.active_player_index = 0;
    state.players[0].score = 5;
    state.players[1].score = 5;
    let p0_tile = get_card_tiles(
        state.board.get(&HexCoord::new(0, 0)).expect("hub"),
        &state.cards,
    )[0];
    state.players[0].explorer = Some(ExplorerState {
        pos: p0_tile,
        facing: Facing::In,
    });
    let orig_p1_goal = state.players[1].goal_card_id;

    let run_hijack_step = |base: &GameState, edge: u8| -> GameState {
        let mut s = base.clone();
        s.players[1].explorer = Some(ExplorerState {
            pos: TilePos {
                coord: HexCoord::new(0, 0),
                world_edge: edge,
                portal: Portal::Outer,
            },
            facing: Facing::Out,
        });
        s.phase = GamePhase::Move(ActiveMoveContext {
            target_player_id: 1,
            controller_player_id: 0,
            steps_remaining: 2,
            after_move: AfterMove::FinishPower {
                is_greed_bonus: false,
            },
        });
        apply_action(&s, GameAction::StepMove { branch: None }).expect("hijack step")
    };

    // 1. P0 goal match -> P0 gets +3, P1 unchanged
    let s_mat = run_hijack_step(&state, 2);
    assert_eq!(s_mat.players[0].score, 8);
    assert_eq!(s_mat.players[1].score, 5);

    // 2. P0 goal mismatch (even though it matches P1's goal!) -> P0 gets -1, P1 unchanged
    let s_mis = run_hijack_step(&state, 5);
    assert_eq!(s_mis.players[0].score, 4);
    assert_eq!(s_mis.players[1].score, 5);

    // 3. Dead end -> P0 gets -1, P1 unchanged
    let s_dead = run_hijack_step(&state, 0);
    assert_eq!(s_dead.players[0].score, 4);
    assert_eq!(s_dead.players[1].score, 5);

    // 4. Void -> P0 gets -2, P1 unchanged AND P1's goal is NOT swapped under HijackScore
    let s_void = run_hijack_step(&state, 3);
    assert_eq!(s_void.players[0].score, 3);
    assert_eq!(s_void.players[1].score, 5);
    assert_eq!(s_void.players[1].goal_card_id, orig_p1_goal);
}

#[test]
fn power_greed_chain_limit_and_chained_bonus_single_draw() {
    let mut rs = RulesetConfig::canonical();
    rs.greed_chain_limit = Some(2);
    rs.optional_power = true;

    let mut state =
        advance_past_setup(create_game("greed-chain-limit", 2, 18, rs, None).expect("create_game"));
    let played = state.players[0].hand.remove(0);
    state.discard_pile.push(played);
    let hand_before = state.players[0].hand.len();
    assert_eq!(hand_before, 2);

    // 1. First PowerGreed (is_greed_bonus = false, depth = 0) draws TWO cards (refill + bonus).
    state.phase = GamePhase::ResolvePower {
        pending: pending_ctx(Power::Greed, played, 0),
        is_greed_bonus: false,
    };
    state = apply_action(&state, GameAction::PowerGreed).expect("first greed");
    assert_eq!(state.players[0].hand.len(), hand_before + 2);
    assert_eq!(
        state.phase,
        GamePhase::PlayCard {
            is_greed_bonus: true,
            greed_depth: 1,
        }
    );
    assert_eq!(validate_invariants(&state), Vec::<String>::new());

    // 2. Chained PowerGreed (is_greed_bonus = true, depth = 1 < 2) draws ONLY ONE card!
    let played2 = state.players[0].hand.remove(0);
    state.discard_pile.push(played2);
    let hand_before_2 = state.players[0].hand.len();
    state.phase = GamePhase::ResolvePower {
        pending: pending_ctx(Power::Greed, played2, 1),
        is_greed_bonus: true,
    };
    state = apply_action(&state, GameAction::PowerGreed).expect("second greed");
    assert_eq!(
        state.players[0].hand.len(),
        hand_before_2 + 1,
        "chained is_greed_bonus=true PowerGreed must draw exactly 1 card (not 2)"
    );
    assert_eq!(
        state.phase,
        GamePhase::PlayCard {
            is_greed_bonus: true,
            greed_depth: 2,
        }
    );
    assert_eq!(validate_invariants(&state), Vec::<String>::new());

    // 3. At depth == greed_chain_limit (2), PowerGreed MUST fizzle and reject direct execution.
    let played3 = state.players[0].hand.remove(0);
    state.discard_pile.push(played3);
    let hand_before_3 = state.players[0].hand.len();
    state.turn_moved = true;
    state.phase = GamePhase::ResolvePower {
        pending: pending_ctx(Power::Greed, played3, 2),
        is_greed_bonus: true,
    };
    assert_eq!(get_legal_actions(&state, 16), vec![GameAction::PowerFizzle]);
    assert!(matches!(
        apply_action(&state, GameAction::PowerGreed),
        Err(EngineError::IllegalTarget(_))
    ));
    let after_fizzle = apply_action(&state, GameAction::PowerFizzle).expect("fizzle at limit");
    assert_eq!(
        after_fizzle.players[0].hand.len(),
        hand_before_3,
        "is_greed_bonus=true fizzle must NOT draw an extra end-of-turn card"
    );
    assert_eq!(after_fizzle.active_player_index, 1);
    assert_eq!(validate_invariants(&after_fizzle), Vec::<String>::new());
}

#[test]
fn power_greed_empty_draw_sudden_death_only_and_mid_stride_deferred() {
    // Part A: Empty draw pile under SuddenDeathOnly triggers Sudden Death cleanly.
    let mut rs_sd = RulesetConfig::canonical();
    rs_sd.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;
    let mut s_sd =
        advance_past_setup(create_game("greed-empty-sd", 2, 18, rs_sd, None).expect("create_game"));
    let drained = std::mem::take(&mut s_sd.draw_pile);
    s_sd.discard_pile.extend(drained);
    let played = s_sd.players[0].hand.remove(0);
    s_sd.discard_pile.push(played);
    let hand_before = s_sd.players[0].hand.len();
    assert!(hand_before >= 1);
    s_sd.phase = GamePhase::ResolvePower {
        pending: pending_ctx(Power::Greed, played, 0),
        is_greed_bonus: false,
    };

    let after_sd = apply_action(&s_sd, GameAction::PowerGreed).expect("greed triggers SD");
    assert!(after_sd.sudden_death);
    assert!(after_sd.telemetry.sudden_death_triggered);
    assert_eq!(after_sd.players[0].hand.len(), hand_before);
    assert_eq!(
        after_sd.phase,
        GamePhase::PlayCard {
            is_greed_bonus: true,
            greed_depth: 1,
        }
    );
    assert_eq!(validate_invariants(&after_sd), Vec::<String>::new());

    // Empty hand AND empty draw pile under SuddenDeathOnly -> Greed cannot play and must fizzle.
    let mut s_empty_hand = s_sd.clone();
    let hand_cards = std::mem::take(&mut s_empty_hand.players[0].hand);
    s_empty_hand.discard_pile.extend(hand_cards);
    assert_eq!(
        get_legal_actions(&s_empty_hand, 16),
        vec![GameAction::PowerFizzle]
    );
    assert!(matches!(
        apply_action(&s_empty_hand, GameAction::PowerGreed),
        Err(EngineError::IllegalTarget(_))
    ));

    // Part B: MidStride defers Greed until the active stride finishes!
    let mut rs_ms = RulesetConfig::canonical();
    rs_ms.mid_stride_play = true;
    let mut s_ms = advance_past_setup(
        create_game("greed-mid-stride", 2, 30, rs_ms, None).expect("create_game"),
    );
    assert!(matches!(
        s_ms.phase,
        GamePhase::Move(ActiveMoveContext {
            steps_remaining: 5,
            ..
        })
    ));

    // Take 1 step (4 steps remaining), then PauseMoveToPlay!
    let step1 = get_legal_actions(&s_ms, 8)
        .into_iter()
        .find(|a| matches!(a, GameAction::StepMove { .. }))
        .expect("step1");
    s_ms = apply_action(&s_ms, step1).expect("apply step1");
    let GamePhase::Move(mv_after_step1) = s_ms.phase else {
        panic!("expected Move after step1, got {:?}", s_ms.phase);
    };
    let rem_before_pause = mv_after_step1.steps_remaining;
    assert!(rem_before_pause >= 1);

    s_ms = apply_action(&s_ms, GameAction::PauseMoveToPlay).expect("pause move");
    assert!(s_ms.paused_move.is_some());
    assert!(matches!(
        s_ms.phase,
        GamePhase::PlayCard {
            is_greed_bonus: false,
            ..
        }
    ));

    // Play a card, then inject Power::Greed resolution during the paused stride.
    let play_act = get_legal_actions(&s_ms, 1)[0];
    let GameAction::PlayCard {
        card_id: played_ms, ..
    } = play_act
    else {
        panic!("expected PlayCard");
    };
    s_ms = apply_action(&s_ms, play_act).expect("play mid-stride");
    let hand_after_play = s_ms.players[0].hand.len();
    s_ms.phase = GamePhase::ResolvePower {
        pending: pending_ctx(Power::Greed, played_ms, 0),
        is_greed_bonus: false,
    };

    // PowerGreed during paused move sets deferred_greed_depth, draws 1 refill card, and resumes Move!
    s_ms = apply_action(&s_ms, GameAction::PowerGreed).expect("deferred greed");
    assert_eq!(s_ms.deferred_greed_depth, Some(1));
    assert_eq!(s_ms.players[0].hand.len(), hand_after_play + 1);
    assert_eq!(
        s_ms.phase,
        GamePhase::Move(ActiveMoveContext {
            target_player_id: 0,
            controller_player_id: 0,
            steps_remaining: rem_before_pause,
            after_move: AfterMove::EndTurn,
        })
    );
    assert_eq!(validate_invariants(&s_ms), Vec::<String>::new());

    // Finish the remaining stride steps; finish_move_phase must draw the 1 Greed bonus card and
    // enter PlayCard { is_greed_bonus: true, greed_depth: 1 }!
    let hand_before_finish = s_ms.players[0].hand.len();
    for _ in 0..16 {
        if matches!(
            s_ms.phase,
            GamePhase::PlayCard {
                is_greed_bonus: true,
                greed_depth: 1
            }
        ) {
            break;
        }
        let act = get_legal_actions(&s_ms, 1)[0];
        s_ms = apply_action(&s_ms, act).expect("finish paused move");
        assert_eq!(validate_invariants(&s_ms), Vec::<String>::new());
    }
    assert_eq!(
        s_ms.phase,
        GamePhase::PlayCard {
            is_greed_bonus: true,
            greed_depth: 1,
        }
    );
    assert_eq!(s_ms.deferred_greed_depth, None);
    assert_eq!(s_ms.players[0].hand.len(), hand_before_finish + 1);
}

#[test]
fn void_on_empty_deck_draw_discard_fallback_and_no_goal() {
    let setup_void_state = |mode: VoidOnEmptyDeck| -> GameState {
        let mut rs = RulesetConfig::canonical();
        rs.void_behavior = VoidBehavior::ReplaceGoal;
        rs.void_on_empty_deck = mode;
        rs.deck_exhaustion_mode = DeckExhaustionMode::NoReshuffleDraw;
        rs.void_points = 0;

        let mut s = advance_past_setup(
            create_game("void-empty-deck", 2, 18, rs, None).expect("create_game"),
        );
        let void_pos = find_void_facing_pos(&s);
        s.players[0].explorer = Some(ExplorerState {
            pos: void_pos,
            facing: Facing::Out,
        });
        s.active_player_index = 0;
        s.phase = GamePhase::Move(ActiveMoveContext {
            target_player_id: 0,
            controller_player_id: 0,
            steps_remaining: 1,
            after_move: AfterMove::PlayCard,
        });
        s
    };

    // Part A: VoidOnEmptyDeck::DrawDiscard with non-empty discard_pile draws replacement from discard.
    let mut s_dd = setup_void_state(VoidOnEmptyDeck::DrawDiscard);
    let old_goal = s_dd.players[0].goal_card_id.expect("old goal");
    let drained = std::mem::take(&mut s_dd.draw_pile);
    s_dd.discard_pile.extend(drained);
    let discard_len_before = s_dd.discard_pile.len();
    assert!(discard_len_before > 0);
    assert_eq!(validate_invariants(&s_dd), Vec::<String>::new());

    let after_dd =
        apply_action(&s_dd, GameAction::StepMove { branch: None }).expect("void draw discard");
    let new_goal = after_dd.players[0]
        .goal_card_id
        .expect("must draw goal from non-empty discard");
    assert_ne!(new_goal, old_goal);
    assert!(after_dd.discard_pile.contains(&old_goal));
    assert_eq!(after_dd.discard_pile.len(), discard_len_before);
    assert_eq!(validate_invariants(&after_dd), Vec::<String>::new());

    // Part B: VoidOnEmptyDeck::DrawDiscard with EMPTY discard_pile falls back cleanly to None!
    let mut s_dd_empty = setup_void_state(VoidOnEmptyDeck::DrawDiscard);
    let old_goal_empty = s_dd_empty.players[0].goal_card_id.expect("old goal");
    for (q, cid) in (20i16..).zip(
        std::mem::take(&mut s_dd_empty.draw_pile)
            .into_iter()
            .chain(std::mem::take(&mut s_dd_empty.discard_pile)),
    ) {
        let c = HexCoord::new(q, 0);
        s_dd_empty.board.insert(c, PlacedCard::new(cid, c, 0));
    }
    assert_eq!(s_dd_empty.draw_pile, [] as [u16; 0]);
    assert_eq!(s_dd_empty.discard_pile, [] as [u16; 0]);
    assert_eq!(validate_invariants(&s_dd_empty), Vec::<String>::new());

    let after_empty =
        apply_action(&s_dd_empty, GameAction::StepMove { branch: None }).expect("void fallback");
    assert_eq!(after_empty.players[0].goal_card_id, None);
    assert_eq!(after_empty.discard_pile, vec![old_goal_empty]);
    assert_eq!(validate_invariants(&after_empty), Vec::<String>::new());

    // Part C: VoidOnEmptyDeck::NoGoal discards goal -> None even when discard_pile is non-empty!
    let mut s_ng = setup_void_state(VoidOnEmptyDeck::NoGoal);
    let old_goal_ng = s_ng.players[0].goal_card_id.expect("old goal");
    let drained_ng = std::mem::take(&mut s_ng.draw_pile);
    s_ng.discard_pile.extend(drained_ng);
    let disc_before_ng = s_ng.discard_pile.len();
    assert!(disc_before_ng > 0);
    assert_eq!(validate_invariants(&s_ng), Vec::<String>::new());

    let after_ng =
        apply_action(&s_ng, GameAction::StepMove { branch: None }).expect("void no goal");
    assert_eq!(after_ng.players[0].goal_card_id, None);
    assert!(after_ng.discard_pile.contains(&old_goal_ng));
    assert_eq!(after_ng.discard_pile.len(), disc_before_ng + 1);
    assert_eq!(validate_invariants(&after_ng), Vec::<String>::new());
}

#[test]
fn deck_exhaustion_no_reshuffle_draw_and_reshuffle_then_sudden_death() {
    // Part A: NoReshuffleDraw never reshuffles discard_pile and ends in DrawExhausted when hands empty.
    let mut rs_nrd = RulesetConfig::canonical();
    rs_nrd.deck_exhaustion_mode = DeckExhaustionMode::NoReshuffleDraw;
    rs_nrd.optional_power = true;

    let mut s_nrd = advance_past_setup(
        create_game("exhaust-no-reshuffle", 2, 18, rs_nrd, None).expect("create_game"),
    );
    let drained = std::mem::take(&mut s_nrd.draw_pile);
    s_nrd.discard_pile.extend(drained);
    let played = s_nrd.players[0].hand.remove(0);
    s_nrd.discard_pile.push(played);
    s_nrd.turn_moved = true;
    s_nrd.turn_played_card = true;
    s_nrd.phase = GamePhase::ChoosePower {
        played_card_id: played,
        is_greed_bonus: false,
        greed_depth: 0,
        luck_chain: None,
    };

    // With cards still in hands, turn advances without reshuffling or triggering Sudden Death.
    let after_turn = apply_action(&s_nrd, GameAction::DeclinePower).expect("decline nrd");
    assert_eq!(after_turn.telemetry.reshuffles, 0);
    assert!(!after_turn.sudden_death);
    assert_eq!(after_turn.draw_pile, [] as [u16; 0]);
    assert_ne!(after_turn.discard_pile, [] as [u16; 0]);
    assert_eq!(after_turn.active_player_index, 1);

    // When all hands are empty (even with non-empty discard_pile!), ends in DrawExhausted tie!
    let mut s_nrd_end = s_nrd.clone();
    for p in &mut s_nrd_end.players {
        let cards = std::mem::take(&mut p.hand);
        s_nrd_end.discard_pile.extend(cards);
    }
    assert_ne!(s_nrd_end.discard_pile, [] as [u16; 0]);
    let ended_nrd = apply_action(&s_nrd_end, GameAction::DeclinePower).expect("end nrd");
    assert_eq!(
        ended_nrd.phase,
        GamePhase::GameOver {
            winner_ids: Vec::new(),
            reason: GameOverReason::DrawExhausted,
        }
    );
    assert_eq!(validate_invariants(&ended_nrd), Vec::<String>::new());

    // Part B: ReshuffleThenSuddenDeath reshuffles once when discard is non-empty, then triggers
    // Sudden Death when both draw_pile and discard_pile are empty, crowning highest scorer once
    // all hands empty!
    let mut rs_rtsd = RulesetConfig::canonical();
    rs_rtsd.deck_exhaustion_mode = DeckExhaustionMode::ReshuffleThenSuddenDeath;
    rs_rtsd.optional_power = true;

    let mut s_rtsd =
        advance_past_setup(create_game("exhaust-rtsd", 2, 18, rs_rtsd, None).expect("create_game"));
    // Stage 1: empty draw_pile + non-empty discard_pile -> reshuffles cleanly!
    let drained_r = std::mem::take(&mut s_rtsd.draw_pile);
    s_rtsd.discard_pile.extend(drained_r);
    let played_r = s_rtsd.players[0].hand.remove(0);
    s_rtsd.discard_pile.push(played_r);
    s_rtsd.turn_moved = true;
    s_rtsd.turn_played_card = true;
    s_rtsd.phase = GamePhase::ChoosePower {
        played_card_id: played_r,
        is_greed_bonus: false,
        greed_depth: 0,
        luck_chain: None,
    };
    let after_reshuf = apply_action(&s_rtsd, GameAction::DeclinePower).expect("stage 1 reshuffle");
    assert_eq!(after_reshuf.telemetry.reshuffles, 1);
    assert!(!after_reshuf.sudden_death);
    assert_ne!(after_reshuf.draw_pile, [] as [u16; 0]);
    assert_eq!(after_reshuf.discard_pile, [] as [u16; 0]);

    // Stage 2: empty BOTH draw_pile and discard_pile (move all cards to board), keep 1 card in P1's hand.
    let mut s_sd = after_reshuf.clone();
    let mut q = 20i16;
    let remaining_cards: Vec<u16> = std::mem::take(&mut s_sd.draw_pile)
        .into_iter()
        .chain(std::mem::take(&mut s_sd.discard_pile))
        .chain(std::mem::take(&mut s_sd.players[0].hand))
        .collect();
    for cid in remaining_cards {
        let c = HexCoord::new(q, 0);
        s_sd.board.insert(c, PlacedCard::new(cid, c, 0));
        q += 1;
    }
    // Keep exactly 1 card in P1's hand, move rest onto board.
    while s_sd.players[1].hand.len() > 1 {
        let cid = s_sd.players[1].hand.pop().expect("hand");
        let c = HexCoord::new(q, 0);
        s_sd.board.insert(c, PlacedCard::new(cid, c, 0));
        q += 1;
    }
    s_sd.players[0].score = 9;
    s_sd.players[1].score = 4;
    s_sd.active_player_index = 0;
    s_sd.turn_moved = true;
    s_sd.turn_played_card = true;
    let dummy_board_cid = s_sd.board.values().next().expect("board").card_id;
    s_sd.phase = GamePhase::ChoosePower {
        played_card_id: dummy_board_cid,
        is_greed_bonus: false,
        greed_depth: 0,
        luck_chain: None,
    };
    assert_eq!(validate_invariants(&s_sd), Vec::<String>::new());

    // Triggers Sudden Death (does NOT end yet because P1 still holds 1 playable card!).
    let after_sd_trigger = apply_action(&s_sd, GameAction::DeclinePower).expect("stage 2 SD");
    assert!(after_sd_trigger.sudden_death);
    assert!(after_sd_trigger.telemetry.sudden_death_triggered);
    assert!(!matches!(
        after_sd_trigger.phase,
        GamePhase::GameOver { .. }
    ));

    // Empty P1's final card onto board and end P1's turn -> SuddenDeathEnded crowns leader P0!
    let mut s_finish = after_sd_trigger;
    let last_card = s_finish.players[1].hand.pop().expect("last card");
    s_finish.board.insert(
        HexCoord::new(q, 0),
        PlacedCard::new(last_card, HexCoord::new(q, 0), 0),
    );
    s_finish.active_player_index = 1;
    s_finish.turn_moved = true;
    s_finish.turn_played_card = true;
    s_finish.phase = GamePhase::ChoosePower {
        played_card_id: last_card,
        is_greed_bonus: false,
        greed_depth: 0,
        luck_chain: None,
    };
    let ended_sd = apply_action(&s_finish, GameAction::DeclinePower).expect("end SD");
    assert_eq!(
        ended_sd.phase,
        GamePhase::GameOver {
            winner_ids: vec![0],
            reason: GameOverReason::SuddenDeathEnded,
        }
    );
    assert_eq!(validate_invariants(&ended_sd), Vec::<String>::new());
}
