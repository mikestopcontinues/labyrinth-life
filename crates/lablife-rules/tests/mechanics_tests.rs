use lablife_rules::engine::{
    apply_action, apply_action_mut, create_game, get_legal_actions, is_card_id_shielded,
    power_is_live, validate_invariants,
};
use lablife_rules::session::GameSession;
use lablife_rules::types::{
    CharmMode, DefenseSlot, EngineError, FreshHexMode, GameAction, GamePhase, GameState,
    GoalPickResume, GoalSwapMode, GoalSwapResume, HexCoord, LuckMode, PendingPowerContext,
    PhilosophyMode, PlacedCard, Power, PowerSourceKey, RulesetSpec, SanctuaryScope,
    SanctuaryTarget, StealthMode,
};
use std::collections::HashMap;

fn advance_past_setup(mut state: GameState) -> GameState {
    while matches!(
        state.phase,
        GamePhase::SetupGoal { .. }
            | GamePhase::SetupPlace { .. }
            | GamePhase::SetupExplorer { .. }
    ) {
        let a = get_legal_actions(&state, 4)[0];
        let res = apply_action_mut(&mut state, a);
        assert!(res.is_ok(), "setup action failed: {res:?}");
    }
    state
}

fn grow_board(state: &mut GameState, target_cards: usize) {
    for _ in 0..40 {
        if state.board.len() >= target_cards || matches!(state.phase, GamePhase::GameOver { .. }) {
            break;
        }
        let la = get_legal_actions(state, 32);
        if la.is_empty() {
            break;
        }
        let pick = la
            .iter()
            .copied()
            .find(|a| matches!(a, GameAction::PlayCard { .. }))
            .unwrap_or(la[0]);
        let res = apply_action_mut(state, pick);
        assert!(res.is_ok(), "grow board failed: {res:?}");
    }
}

fn pending(power: Power) -> PendingPowerContext {
    let src = PowerSourceKey::Played(1);
    PendingPowerContext {
        power,
        source_key: src,
        chain_sources: vec![src],
        chain_powers_mask: power.bit(),
        greed_depth: 0,
    }
}

#[test]
fn single_card_sanctuary_scopes_fizzle_and_block_board_powers_but_not_explorers() {
    // 1. CardOnly fizzles when all placed board cards are already shielded.
    let rs_card_only = RulesetSpec {
        defense: DefenseSlot::KnowHow {
            sanctuary: SanctuaryScope::CardOnly,
            luck: LuckMode::Draw3Keep3,
            philosophy: PhilosophyMode::DiscardBlindTop,
        },
        ..RulesetSpec::canonical()
    };
    let mut state =
        advance_past_setup(create_game("sanc-card-only", 3, 15, rs_card_only, None).expect("game"));
    let board_ids: Vec<_> = state.board.values().map(|p| p.card_id).collect();
    assert_eq!(board_ids.len(), 3);
    for (idx, &cid) in board_ids.iter().enumerate() {
        state.players[idx].shielded_card_id = Some(cid);
        state.players[idx].card_shield_until_turn = state.turn + 3;
    }
    state.phase = GamePhase::ResolvePower {
        pending: pending(Power::KnowHow),
        is_greed_bonus: true,
    };
    assert!(!power_is_live(&state, &pending(Power::KnowHow)));
    let la = get_legal_actions(&state, 16);
    assert_eq!(la, vec![GameAction::PowerFizzle]);

    // 2. SelfAndCard falls back to self-only when every card is shielded.
    let rs_self_and = RulesetSpec {
        defense: DefenseSlot::KnowHow {
            sanctuary: SanctuaryScope::SelfAndCard,
            luck: LuckMode::Draw3Keep3,
            philosophy: PhilosophyMode::DiscardBlindTop,
        },
        ..RulesetSpec::canonical()
    };
    state.ruleset = std::sync::Arc::new(rs_self_and);
    let la = get_legal_actions(&state, 16);
    assert_eq!(
        la,
        vec![GameAction::PowerSanctuary {
            protect_self: true,
            target: SanctuaryTarget::None,
        }]
    );

    // 3. Shielding a card blocks Logic/KnowHow/Brawn/Deviance/Creativity, NOT Charm on standing explorer.
    let mut s =
        advance_past_setup(create_game("sanc-block", 2, 15, rs_card_only, None).expect("game"));
    grow_board(&mut s, 6);
    s.active_player_index = 0;
    s.turn_moved = true;
    let uninh_coord = s
        .board
        .keys()
        .copied()
        .find(|c| {
            s.players
                .iter()
                .all(|p| p.explorer.map(|e| e.pos.coord) != Some(*c))
        })
        .expect("uninhabited card");
    let shielded_cid = s.board.get(&uninh_coord).expect("card").card_id;
    let p1_coord = s.players[1].explorer.expect("p1 exp").pos.coord;
    let p1_cid = s.board.get(&p1_coord).expect("p1 card").card_id;
    s.players[1].shielded_card_id = Some(p1_cid);
    s.players[1].card_shield_until_turn = s.turn + 2;
    assert!(is_card_id_shielded(&s, p1_cid));

    // Standing explorer on shielded card is STILL vulnerable to Charm!
    s.phase = GamePhase::ResolvePower {
        pending: pending(Power::Charm),
        is_greed_bonus: true,
    };
    let charm_acts = get_legal_actions(&s, 8);
    assert!(charm_acts.iter().any(|a| matches!(
        a,
        GameAction::PowerCharm {
            target_player_id: 1,
            ..
        }
    )));

    // Card shield blocks Logic on `uninh_coord` when shielded.
    s.players[1].shielded_card_id = Some(shielded_cid);
    s.players[1].card_shield_until_turn = s.turn + 2;
    s.phase = GamePhase::ResolvePower {
        pending: pending(Power::Logic),
        is_greed_bonus: true,
    };
    let err = apply_action(
        &s,
        GameAction::PowerLogic {
            coord: uninh_coord,
            rotation: (s.board.get(&uninh_coord).expect("c").rotation + 1) % 6,
        },
    )
    .expect_err("logic must reject shielded card");
    assert!(matches!(err, EngineError::IllegalTarget(_)));

    // Card shield blocks KnowHow removal too.
    s.ruleset = std::sync::Arc::new(RulesetSpec {
        defense: DefenseSlot::None {
            luck: LuckMode::Draw3Keep3,
            philosophy: PhilosophyMode::DiscardBlindTop,
        },
        ..RulesetSpec::canonical()
    });
    s.phase = GamePhase::ResolvePower {
        pending: pending(Power::KnowHow),
        is_greed_bonus: true,
    };
    assert!(apply_action(&s, GameAction::PowerKnowHow { coord: uninh_coord }).is_err());

    // And blocks Creativity overwrite.
    s.phase = GamePhase::ResolvePower {
        pending: pending(Power::Creativity),
        is_greed_bonus: true,
    };
    let hc = s.players[0].hand[0];
    assert!(
        apply_action(
            &s,
            GameAction::PowerCreativity {
                hand_card_id: hc,
                target: uninh_coord,
                rotation: 0,
            }
        )
        .is_err()
    );
}

#[test]
fn philosophy_sanctuary_and_all_four_philosophy_modes_work() {
    // 1. DefenseSlot::Philosophy routes Philosophy to Sanctuary.
    let rs_sanc = RulesetSpec {
        defense: DefenseSlot::Philosophy {
            sanctuary: SanctuaryScope::SelfOrCard,
            luck: LuckMode::ReplaceHand,
        },
        ..RulesetSpec::canonical()
    };
    let mut s = advance_past_setup(create_game("phil-sanc", 2, 12, rs_sanc, None).expect("game"));
    s.phase = GamePhase::ResolvePower {
        pending: pending(Power::Philosophy),
        is_greed_bonus: true,
    };
    let la = get_legal_actions(&s, 16);
    assert!(
        la.iter()
            .any(|a| matches!(a, GameAction::PowerSanctuary { .. }))
    );

    // 2. DiscardDraw2Pick1 sends unchosen card straight to discard pile (`1A`).
    let rs_d2 = RulesetSpec {
        defense: DefenseSlot::None {
            luck: LuckMode::Draw3Keep3,
            philosophy: PhilosophyMode::DiscardDraw2Pick1,
        },
        ..RulesetSpec::canonical()
    };
    let mut s = advance_past_setup(create_game("phil-d2", 2, 12, rs_d2, None).expect("game"));
    let draw0 = s.draw_pile.len();
    let disc0 = s.discard_pile.len();
    let old_goal = s.players[0].goal_card_id.expect("old goal");
    s.phase = GamePhase::ResolvePower {
        pending: pending(Power::Philosophy),
        is_greed_bonus: true,
    };
    apply_action_mut(&mut s, GameAction::PowerPhilosophy).expect("phil d2");
    let GamePhase::SelectSwappedGoal {
        candidates, resume, ..
    } = s.phase.clone()
    else {
        panic!("expected SelectSwappedGoal");
    };
    assert_eq!(
        resume,
        GoalSwapResume::Philosophy {
            is_greed_bonus: true
        }
    );
    let (chosen, unchosen) = (candidates[0], candidates[1]);
    apply_action_mut(&mut s, GameAction::SelectSwappedGoal { card_id: chosen }).expect("pick");
    assert_eq!(s.draw_pile.len(), draw0 - 2);
    assert_eq!(s.discard_pile.len(), disc0 + 2);
    assert!(s.discard_pile.contains(&old_goal));
    assert!(s.discard_pile.contains(&unchosen));
    assert_eq!(validate_invariants(&s), Vec::<String>::new());

    // 3. DiscardDraw1Hand discards old goal, draws 1 into hand, then picks from hand.
    let rs_d1h = RulesetSpec {
        defense: DefenseSlot::None {
            luck: LuckMode::Draw3Keep3,
            philosophy: PhilosophyMode::DiscardDraw1Hand,
        },
        ..RulesetSpec::canonical()
    };
    let mut s = advance_past_setup(create_game("phil-d1h", 2, 12, rs_d1h, None).expect("game"));
    let old_goal = s.players[0].goal_card_id.expect("old goal");
    let hand_before = s.players[0].hand.len();
    s.phase = GamePhase::ResolvePower {
        pending: pending(Power::Philosophy),
        is_greed_bonus: true,
    };
    apply_action_mut(&mut s, GameAction::PowerPhilosophy).expect("phil d1h");
    assert!(matches!(
        s.phase,
        GamePhase::PickGoalFromHand {
            disallow_card_id: None,
            resume: GoalPickResume::Philosophy {
                is_greed_bonus: true
            },
            ..
        }
    ));
    assert_eq!(s.players[0].hand.len(), hand_before + 1);
    assert!(s.discard_pile.contains(&old_goal));
    let pick = s.players[0].hand[0];
    apply_action_mut(&mut s, GameAction::PickGoalFromHand { card_id: pick }).expect("pick goal");
    assert_eq!(s.players[0].goal_card_id, Some(pick));
    assert_eq!(validate_invariants(&s), Vec::<String>::new());

    // 4. KeepGoalHand adds old goal to hand with public mask, disallows old goal, fizzles when hand empty.
    let rs_kgh = RulesetSpec {
        defense: DefenseSlot::None {
            luck: LuckMode::Draw3Keep3,
            philosophy: PhilosophyMode::KeepGoalHand,
        },
        ..RulesetSpec::canonical()
    };
    let mut s = advance_past_setup(create_game("phil-kgh", 2, 12, rs_kgh, None).expect("game"));
    let old_goal = s.players[0].goal_card_id.expect("old goal");
    s.phase = GamePhase::ResolvePower {
        pending: pending(Power::Philosophy),
        is_greed_bonus: true,
    };
    apply_action_mut(&mut s, GameAction::PowerPhilosophy).expect("phil kgh");
    assert!(matches!(
        s.phase,
        GamePhase::PickGoalFromHand {
            disallow_card_id: Some(d), ..
        } if d == old_goal
    ));
    let pos = s.players[0]
        .hand
        .iter()
        .position(|&c| c == old_goal)
        .expect("old goal in hand");
    assert_eq!(s.players[0].known_mask_at(pos), 0b11);
    assert!(apply_action(&s, GameAction::PickGoalFromHand { card_id: old_goal }).is_err());
    let alt = s.players[0].hand[0];
    assert_ne!(alt, old_goal);
    apply_action_mut(&mut s, GameAction::PickGoalFromHand { card_id: alt }).expect("pick alt");
    assert_eq!(s.players[0].goal_card_id, Some(alt));
    assert!(s.players[0].hand.contains(&old_goal));
    assert_eq!(validate_invariants(&s), Vec::<String>::new());

    // Empty-hand fizzle check for KeepGoalHand.
    let drained = s.players[0].clear_hand();
    s.discard_pile.extend(drained);
    s.active_player_index = 0;
    s.phase = GamePhase::ResolvePower {
        pending: pending(Power::Philosophy),
        is_greed_bonus: true,
    };
    assert_eq!(get_legal_actions(&s, 8), vec![GameAction::PowerFizzle]);
}

#[test]
fn void_draw1_pick_hand_swaps_via_hand() {
    let rs = RulesetSpec {
        goal_swap: GoalSwapMode::Draw1PickHand,
        ..RulesetSpec::canonical()
    };
    let mut s = advance_past_setup(create_game("void-d1h", 2, 12, rs, None).expect("game"));
    let old_goal = s.players[0].goal_card_id.expect("old");
    let mv = lablife_rules::types::ActiveMoveContext {
        target_player_id: 0,
        controller_player_id: 0,
        steps_remaining: 3,
        after_move: lablife_rules::types::AfterMove::EndTurn,
    };
    s.phase = GamePhase::ChooseVoidGoal { player_id: 0, mv };
    apply_action_mut(&mut s, GameAction::ChooseVoidGoal { swap_goal: true }).expect("swap");
    assert!(matches!(s.phase, GamePhase::PickGoalFromHand { .. }));
    assert!(s.discard_pile.contains(&old_goal));
    let pick = s.players[0].hand[0];
    apply_action_mut(&mut s, GameAction::PickGoalFromHand { card_id: pick }).expect("pick");
    assert_eq!(s.players[0].goal_card_id, Some(pick));
    assert_eq!(validate_invariants(&s), Vec::<String>::new());
}

fn find_valid_void_pose(s: &GameState) -> Option<lablife_rules::types::ExplorerState> {
    use lablife_core::Portal;
    use lablife_rules::graph::{StepOutcome, is_valid_tile_pos, step_explorer};
    use lablife_rules::types::{ExplorerState, Facing, TilePos};
    let rad = s.effective_playmat_spec();
    s.board.keys().find_map(|&coord| {
        (0..6u8).find_map(|world_edge| {
            [Portal::Outer, Portal::Ccw, Portal::Cw]
                .into_iter()
                .find_map(|portal| {
                    let pos = TilePos {
                        coord,
                        world_edge,
                        portal,
                    };
                    is_valid_tile_pos(&s.board, &s.cards, pos).then_some(())?;
                    [Facing::Out, Facing::In]
                        .into_iter()
                        .map(|facing| ExplorerState { pos, facing })
                        .find(|&ex| {
                            matches!(
                                step_explorer(&s.board, &s.cards, ex, rad),
                                StepOutcome::Void
                            )
                        })
                })
        })
    })
}

#[test]
fn void_keep_goal_hand_works_without_piles_and_skips_when_hand_empty() {
    use lablife_core::DeckGenerationConfig;
    use lablife_rules::types::{ActiveMoveContext, AfterMove, default_canonical_deck};
    let rs = RulesetSpec {
        goal_swap: GoalSwapMode::KeepGoalHand,
        ..RulesetSpec::canonical()
    };
    let (deck, _) = default_canonical_deck("vk", DeckGenerationConfig::default()).expect("deck");
    let mini: std::sync::Arc<[_]> = deck.iter().take(10).copied().collect();
    let mut s = advance_past_setup(create_game("vk", 2, 12, rs, Some(mini)).expect("game"));
    assert!(s.draw_pile.is_empty() && s.discard_pile.is_empty());
    let ex_void = find_valid_void_pose(&s).expect("valid void pose");
    s.active_player_index = 0;
    s.players[0].explorer = Some(ex_void);
    let old_goal = s.players[0].goal_card_id.expect("old goal");
    let mv = ActiveMoveContext {
        target_player_id: 0,
        controller_player_id: 0,
        steps_remaining: 3,
        after_move: AfterMove::EndTurn,
    };
    s.phase = GamePhase::Move(mv);
    apply_action_mut(&mut s, GameAction::StepMove { branch: None }).expect("step void");
    assert!(matches!(s.phase, GamePhase::ChooseVoidGoal { .. }));
    apply_action_mut(&mut s, GameAction::ChooseVoidGoal { swap_goal: true }).expect("swap");
    assert!(
        matches!(s.phase, GamePhase::PickGoalFromHand { disallow_card_id: Some(d), .. } if d == old_goal)
    );
    let pos = s.players[0]
        .hand
        .iter()
        .position(|&c| c == old_goal)
        .expect("old in hand");
    assert_eq!(s.players[0].known_mask_at(pos), 0b11);
    assert!(apply_action(&s, GameAction::PickGoalFromHand { card_id: old_goal }).is_err());
    let alt = s.players[0].hand[0];
    apply_action_mut(&mut s, GameAction::PickGoalFromHand { card_id: alt }).expect("pick alt");
    assert_eq!(s.players[0].goal_card_id, Some(alt));
    assert!(s.players[0].hand.contains(&old_goal));
    let drained = s.players[0].clear_hand();
    s.discard_pile.extend(drained);
    s.players[0].explorer = Some(ex_void);
    s.active_player_index = 0;
    s.phase = GamePhase::Move(mv);
    let keeps_before = s.telemetry.void_goal_keeps;
    apply_action_mut(&mut s, GameAction::StepMove { branch: None }).expect("step void empty");
    assert!(!matches!(s.phase, GamePhase::ChooseVoidGoal { .. }));
    assert_eq!(s.telemetry.void_goal_keeps, keeps_before + 1);
    assert_eq!(validate_invariants(&s), Vec::<String>::new());
    let names = vec!["Alice".into(), "Bob".into()];
    let mut sess =
        GameSession::new("vk-r", names.clone(), 12, rs, None, HashMap::new()).expect("s");
    for step in 0..16usize {
        if sess.is_game_over() {
            break;
        }
        let acts = sess.legal_actions(16);
        sess.apply(acts[step % acts.len()]).expect("apply");
    }
    let rebuilt = GameSession::replay_from(&sess.to_replay(), Some(names), None).expect("replay");
    assert_eq!(rebuilt.events(), sess.events());
}

#[test]
fn charm_flip_and_peek_and_peek_and_swap_track_visibility_accurately() {
    // 1. FlipAndPeek flips opponent explorer AND sets caster bit on all opponent hand cards.
    let rs_fp = RulesetSpec {
        charm: CharmMode::FlipAndPeek,
        ..RulesetSpec::canonical()
    };
    let mut s = advance_past_setup(create_game("charm-fp", 3, 12, rs_fp, None).expect("game"));
    let before_facing = s.players[1].explorer.expect("p1").facing;
    s.phase = GamePhase::ResolvePower {
        pending: pending(Power::Charm),
        is_greed_bonus: true,
    };
    apply_action_mut(
        &mut s,
        GameAction::PowerCharm {
            target_player_id: 1,
            facing: Some(before_facing.flip()),
        },
    )
    .expect("flip and peek");
    assert_eq!(
        s.players[1].explorer.expect("p1").facing,
        before_facing.flip()
    );
    for pos in 0..s.players[1].hand.len() {
        assert!(s.players[1].card_known_by(pos, 0));
        assert!(!s.players[1].card_known_by(pos, 2));
    }

    // 2. PeekAndSwap replaces explorer flip, reveals hand, swaps cards, updates known_by bits.
    let rs_ps = RulesetSpec {
        charm: CharmMode::PeekAndSwap,
        ..RulesetSpec::canonical()
    };
    let mut s = advance_past_setup(create_game("charm-ps", 3, 12, rs_ps, None).expect("game"));
    let before_facing = s.players[1].explorer.expect("p1").facing;
    let own_cid = s.players[0].hand[0];
    let tgt_cid = s.players[1].hand[0];
    s.phase = GamePhase::ResolvePower {
        pending: pending(Power::Charm),
        is_greed_bonus: true,
    };
    // Passing Some(facing) under PeekAndSwap must fail.
    assert!(
        apply_action(
            &s,
            GameAction::PowerCharm {
                target_player_id: 1,
                facing: Some(before_facing.flip()),
            }
        )
        .is_err()
    );
    apply_action_mut(
        &mut s,
        GameAction::PowerCharm {
            target_player_id: 1,
            facing: None,
        },
    )
    .expect("peek and swap");
    assert_eq!(s.players[1].explorer.expect("p1").facing, before_facing);
    assert!(matches!(
        s.phase,
        GamePhase::CharmSwap {
            target_player_id: 1,
            ..
        }
    ));
    assert!(s.players[1].card_known_by(0, 0));
    apply_action_mut(
        &mut s,
        GameAction::CharmSwapCards {
            own_card_id: Some(own_cid),
            target_card_id: Some(tgt_cid),
        },
    )
    .expect("swap cards");
    let pos_on_p1 = s.players[1]
        .hand
        .iter()
        .position(|&c| c == own_cid)
        .expect("p1 received own_cid");
    let pos_on_p0 = s.players[0]
        .hand
        .iter()
        .position(|&c| c == tgt_cid)
        .expect("p0 received tgt_cid");
    assert_eq!(s.players[1].known_mask_at(pos_on_p1), 1u8 << 0);
    assert_eq!(s.players[0].known_mask_at(pos_on_p0), 1u8 << 1);
    assert!(!s.players[1].card_known_by(pos_on_p1, 2));
    assert_eq!(s.telemetry.charm_peeks, 1);
    assert_eq!(s.telemetry.charm_swaps, 1);
    assert_eq!(validate_invariants(&s), Vec::<String>::new());
}

#[test]
fn stealth_all_four_modes_and_local_teleport_scoring() {
    for mode in [
        StealthMode::WhiteOnly,
        StealthMode::WhiteOrSameCard,
        StealthMode::SameCardOnly,
        StealthMode::LocalTeleport,
    ] {
        let rs = RulesetSpec {
            stealth: mode,
            fresh_hex: FreshHexMode::OncePerTurn,
            ..RulesetSpec::canonical()
        };
        let mut s = advance_past_setup(create_game("stealth-4", 2, 15, rs, None).expect("game"));
        grow_board(&mut s, 4);
        s.active_player_index = 0;
        let my_coord = s.players[0].explorer.expect("exp").pos.coord;
        if mode == StealthMode::LocalTeleport {
            // Guarantee an adjacent card matching player 0's goal.
            let adj = HexCoord::new(my_coord.q + 1, my_coord.r);
            if !s.board.contains_key(&adj) {
                let goal_cid = s.players[0].goal_card_id.expect("goal");
                let match_cid = s
                    .draw_pile
                    .iter()
                    .copied()
                    .find(|&id| (s.card(id).power_mask() & s.card(goal_cid).power_mask()) != 0)
                    .expect("matching card in deck");
                s.draw_pile.retain(|&c| c != match_cid);
                s.board.insert(adj, PlacedCard::new(match_cid, adj, 0));
            }
            s.phase = GamePhase::ResolvePower {
                pending: pending(Power::Stealth),
                is_greed_bonus: true,
            };
            let la = get_legal_actions(&s, 128);
            let hop = la
                .into_iter()
                .find(|a| matches!(a, GameAction::PowerStealth { dest, .. } if dest.coord != my_coord))
                .expect("adjacent teleport destination");
            let GameAction::PowerStealth { dest, .. } = hop else {
                unreachable!()
            };
            let target_matches = lablife_rules::engine::shares_power_with_goal(
                &s,
                &s.players[0],
                s.board.get(&dest.coord).expect("dest").card_id,
            );
            let before = s.players[0].score;
            apply_action_mut(&mut s, hop).expect("teleport");
            if target_matches {
                assert_eq!(s.players[0].score, before + 3);
            }
            assert_eq!(validate_invariants(&s), Vec::<String>::new());
        } else {
            s.phase = GamePhase::ResolvePower {
                pending: pending(Power::Stealth),
                is_greed_bonus: true,
            };
            let la = get_legal_actions(&s, 64);
            assert_ne!(la, []);
            if matches!(
                mode,
                StealthMode::SameCardOnly | StealthMode::WhiteOrSameCard
            ) {
                assert!(!matches!(la[0], GameAction::PowerFizzle));
            }
        }
    }
}

#[test]
fn game_session_emits_v13_events_and_replays_cleanly() {
    let rs = RulesetSpec {
        charm: CharmMode::PeekAndSwap,
        stealth: StealthMode::LocalTeleport,
        defense: DefenseSlot::KnowHow {
            sanctuary: SanctuaryScope::SelfOrCard,
            luck: LuckMode::ReplaceHand,
            philosophy: PhilosophyMode::KeepGoalHand,
        },
        ..RulesetSpec::canonical()
    };
    let mut sess = GameSession::new(
        "sess-v13",
        vec!["Alice".into(), "Bob".into()],
        14,
        rs,
        None,
        HashMap::new(),
    )
    .expect("session");
    for step in 0..40usize {
        if sess.is_game_over() {
            break;
        }
        let legal = sess.legal_actions(32);
        sess.apply(legal[step % legal.len()]).expect("apply");
    }
    let replay = sess.to_replay();
    let replayed =
        GameSession::replay_from(&replay, Some(vec!["Alice".into(), "Bob".into()]), None)
            .expect("replay");
    assert_eq!(replayed.state().board, sess.state().board);
    assert_eq!(replayed.events(), sess.events());
}
