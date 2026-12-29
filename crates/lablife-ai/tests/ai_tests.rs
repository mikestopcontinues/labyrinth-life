use lablife_ai::heuristic::{AiDifficulty, choose_ai_action};
use lablife_core::{DeckGenerationConfig, DeckSpec, RoleCandidate, generate_deck, hash_seed};
use lablife_rules::engine::{
    apply_action_mut, create_game, get_acting_player_index, validate_invariants,
};
use lablife_rules::{DeckExhaustionMode, GamePhase, Power, RulesetConfig, resolve_deck_cards};

fn load_test_fast_net() -> Result<lablife_ai::fast_net::FastNet, lablife_ai::AiError> {
    let v12_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../checkpoints/generalist-v12-clean/alphazero-generalist-v12.llnn");
    if let Ok(bytes) = std::fs::read(&v12_path) {
        lablife_ai::fast_net::FastNet::from_bytes(&bytes)
    } else {
        Ok(lablife_ai::fast_net::FastNet::deterministic_random(2026))
    }
}

#[test]
fn full_games_preserve_invariants_across_modes_and_subset_decks() {
    let configs = vec![
        ("canon-2p", 2, 7, RulesetConfig::canonical()),
        ("canon-4p", 4, 7, RulesetConfig::canonical()),
        ("canon-6p", 6, 7, RulesetConfig::canonical()),
        ("playmat-3p", 3, 7, RulesetConfig::infinite_playmat()),
        ("sd-only-4p", 4, 7, {
            let mut r = RulesetConfig::canonical();
            r.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;
            r
        }),
        ("arm-only-3p", 3, 7, {
            let mut r = RulesetConfig::canonical();
            r.deck_exhaustion_mode = DeckExhaustionMode::ArmageddonOnly;
            r
        }),
    ];

    for (seed, players, target, ruleset) in configs {
        let mut state = create_game(seed, players, target, ruleset, None).expect("valid config");
        let mut ai_rng = hash_seed(&format!("ai:{seed}"));
        let mut steps = 0usize;
        while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 12000 {
            let violations = validate_invariants(&state);
            assert!(
                violations.is_empty(),
                "invariant violations in {seed} at step {steps}: {violations:?}"
            );
            let act = choose_ai_action(&state, AiDifficulty::Medium, &mut ai_rng);
            apply_action_mut(&mut state, act).expect("legal AI action must apply");
            steps += 1;
        }
        assert!(
            matches!(state.phase, GamePhase::GameOver { .. }),
            "{seed} did not finish within 12000 steps"
        );
        let final_v = validate_invariants(&state);
        assert!(
            final_v.is_empty(),
            "final violations in {seed}: {final_v:?}"
        );
    }

    // Play a complete 3-player game on a 12-power (66-card) subset deck!
    let subset: Vec<String> = Power::ALL
        .iter()
        .take(12)
        .map(|p| p.id().to_string())
        .collect();
    let mut pool = Vec::new();
    for i in 0..subset.len() {
        for j in (i + 1)..subset.len() {
            pool.push(RoleCandidate {
                id: format!("s-{i}-{j}"),
                powers: [subset[i].clone(), subset[j].clone()],
                name: format!("subset {i}-{j}"),
                canon: true,
            });
        }
    }
    let deck = generate_deck(&DeckSpec {
        seed: "subset-game-12".to_string(),
        powers: subset,
        role_pool: pool,
        config: DeckGenerationConfig::default(),
    })
    .expect("generate subset deck");
    let cards = resolve_deck_cards(&deck).expect("resolve subset deck");
    let mut state = create_game(
        "subset-game-12",
        3,
        7,
        RulesetConfig::canonical(),
        Some(cards),
    )
    .expect("valid subset game");
    let mut ai_rng = hash_seed("ai:subset-game-12");
    let mut steps = 0usize;
    while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 12000 {
        let violations = validate_invariants(&state);
        assert!(
            violations.is_empty(),
            "subset-12 violations: {violations:?}"
        );
        let act = choose_ai_action(&state, AiDifficulty::Medium, &mut ai_rng);
        apply_action_mut(&mut state, act).expect("apply subset action");
        steps += 1;
    }
    assert!(matches!(state.phase, GamePhase::GameOver { .. }));
    assert_eq!(validate_invariants(&state), Vec::<String>::new());
}

#[test]
fn hard_beats_easy_decisively_in_rust() {
    let mut hard_wins = 0.0f32;
    let games = 16;
    for g in 0..games {
        let seed = format!("hve-{g}");
        let mut state =
            create_game(&seed, 2, 7, RulesetConfig::canonical(), None).expect("valid config");
        let mut ai_rng = hash_seed(&format!("ai:{seed}"));
        let hard_seat = (g % 2) as u8;
        while !matches!(state.phase, GamePhase::GameOver { .. }) {
            let actor = get_acting_player_index(&state).expect("acting player");
            let diff = if actor == hard_seat {
                AiDifficulty::Hard
            } else {
                AiDifficulty::Easy
            };
            let act = choose_ai_action(&state, diff, &mut ai_rng);
            apply_action_mut(&mut state, act).expect("apply action");
        }
        if let GamePhase::GameOver { winner_ids, .. } = &state.phase
            && winner_ids.contains(&hard_seat)
        {
            hard_wins += 1.0 / (winner_ids.len() as f32);
        }
    }
    assert!(
        hard_wins >= 13.0,
        "expected hard to dominate easy (>=13/16), got {hard_wins}/{games}"
    );
}

#[test]
fn encoder_never_peeks_at_hidden_draw_pile_and_gates_film_features() {
    use lablife_ai::encoder::{encode_actions, encode_state};
    use lablife_rules::{ActiveMoveContext, AfterMove, GameAction, VoidBehavior};

    let mut r = RulesetConfig::canonical();
    r.void_behavior = VoidBehavior::OptionalSwap;
    let mut s1 = create_game("blind-check", 2, 11, r, None).expect("valid config");
    let mut rng = hash_seed("ai:blind-check");
    // Advance past setup into active play
    while s1.turn == 0 && !matches!(s1.phase, GamePhase::GameOver { .. }) {
        let act = choose_ai_action(&s1, AiDifficulty::Medium, &mut rng);
        apply_action_mut(&mut s1, act).expect("apply action");
    }
    // Synthesize a ChooseVoidGoal phase and verify swapping draw_pile[0] never alters encoded features!
    s1.phase = GamePhase::ChooseVoidGoal {
        player_id: 0,
        mv: ActiveMoveContext {
            target_player_id: 0,
            controller_player_id: 0,
            steps_remaining: 2,
            after_move: AfterMove::PlayCard,
        },
    };
    let mut s2 = s1.clone();
    s2.draw_pile.reverse();
    assert_ne!(s1.draw_pile[0], s2.draw_pile[0]);

    let acts = vec![
        GameAction::ChooseVoidGoal { swap_goal: false },
        GameAction::ChooseVoidGoal { swap_goal: true },
    ];
    let f1 = encode_actions(&s1, &acts);
    let f2 = encode_actions(&s2, &acts);
    assert_eq!(
        f1, f2,
        "ChooseVoidGoal encoding must be 100% invariant to hidden draw_pile order"
    );

    // Verify Open Table strictly gates PlaymatRimMode (f[62..64] == 0.0) and inactive SanctuaryMode (f[48..53] == 0.0)
    let st = encode_state(&s1);
    assert_eq!(
        st[62], 0.0,
        "Open Table must not leak playmat_rim_mode into f[62]"
    );
    assert_eq!(
        st[63], 0.0,
        "Open Table must not leak playmat NoLoops flag into f[63]"
    );
    for (i, &val) in st.iter().enumerate().take(53).skip(48) {
        assert_eq!(
            val, 0.0,
            "Inactive Sanctuary must zero gated SanctuaryMode dim f[{i}]"
        );
    }

    // P0-3: StepMove into a ReplaceGoal Void must ALSO be 100% invariant to hidden draw_pile order!
    let mut r_rep = RulesetConfig::canonical();
    r_rep.void_behavior = VoidBehavior::ReplaceGoal;
    let mut sv1 = create_game("blind-void-step", 2, 11, r_rep, None).expect("valid config");
    let mut rng_v = hash_seed("ai:blind-void-step");
    while sv1.turn == 0 && !matches!(sv1.phase, GamePhase::GameOver { .. }) {
        let act = choose_ai_action(&sv1, AiDifficulty::Medium, &mut rng_v);
        apply_action_mut(&mut sv1, act).expect("apply action");
    }
    // Find an explorer position/facing that steps immediately into Void
    let mut found_void = false;
    'find_void: for pos in lablife_rules::graph::get_all_board_tiles(&sv1.board, &sv1.cards) {
        for &facing in &[lablife_rules::Facing::Out, lablife_rules::Facing::In] {
            let ex = lablife_rules::ExplorerState { pos, facing };
            if matches!(
                lablife_rules::graph::step_explorer(&sv1.board, &sv1.cards, ex, None),
                lablife_rules::graph::StepOutcome::Void
            ) {
                sv1.players[0].explorer = Some(ex);
                sv1.active_player_index = 0;
                sv1.phase = GamePhase::Move(ActiveMoveContext {
                    target_player_id: 0,
                    controller_player_id: 0,
                    steps_remaining: 3,
                    after_move: AfterMove::PlayCard,
                });
                found_void = true;
                break 'find_void;
            }
        }
    }
    assert!(found_void, "expected a board tile stepping into Void");
    let mut sv2 = sv1.clone();
    sv2.draw_pile.reverse();
    let step_acts = vec![GameAction::StepMove { branch: None }];
    assert_eq!(
        encode_actions(&sv1, &step_acts),
        encode_actions(&sv2, &step_acts),
        "StepMove into ReplaceGoal Void must never leak hidden draw_pile[0] into encode_actions!"
    );
}

#[test]
fn positional_command_shield_only_applies_during_active_command_move() {
    use lablife_ai::heuristic::evaluate_move_outlook;
    use lablife_rules::{ActiveMoveContext, AfterMove, CommandMode};

    let mut r = RulesetConfig::canonical();
    r.command_mode = CommandMode::PositionalOnly;
    r.mismatch_points = -1;
    r.dead_end_penalty = -1;
    let mut state = create_game("pos3-shield-check", 2, 11, r, None).expect("valid config");
    let mut rng = hash_seed("ai:pos3-shield-check");
    while state.turn == 0 && !matches!(state.phase, GamePhase::GameOver { .. }) {
        let act = choose_ai_action(&state, AiDifficulty::Medium, &mut rng);
        apply_action_mut(&mut state, act).expect("apply action");
    }
    // Position opponent (player 1) facing directly into a Void/DeadEnd or Mismatch during P0's PlayCard phase
    let opp_id = 1u8;
    state.active_player_index = 0;
    state.phase = GamePhase::PlayCard {
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let mut r_canon = (*state.ruleset).clone();
    r_canon.command_mode = CommandMode::Canonical;
    let mut state_canon = state.clone();
    state_canon.ruleset = std::sync::Arc::new(r_canon);

    let opp_ex = state.players[opp_id as usize]
        .explorer
        .expect("opponent explorer");
    let out_pos3_play = evaluate_move_outlook(&state, opp_id, opp_ex, 5, true, 2);
    let out_canon_play = evaluate_move_outlook(&state_canon, opp_id, opp_ex, 5, true, 2);
    assert!(
        (out_pos3_play - out_canon_play).abs() < 1e-5,
        "PositionalOnly must NOT shield opponent during non-Command phases ({out_pos3_play} vs {out_canon_play})"
    );

    // During an active Command move targeting opponent, PositionalOnly SHOULD shield negative penalties
    state.phase = GamePhase::Move(ActiveMoveContext {
        target_player_id: opp_id,
        controller_player_id: 0,
        steps_remaining: 3,
        after_move: AfterMove::EndTurn,
    });
    state_canon.phase = state.phase.clone();
    let out_pos3_cmd = evaluate_move_outlook(&state, opp_id, opp_ex, 3, false, 0);
    let out_canon_cmd = evaluate_move_outlook(&state_canon, opp_id, opp_ex, 3, false, 0);
    assert!(
        out_pos3_cmd >= out_canon_cmd - 1e-5,
        "PositionalOnly during Command move should shield opponent penalties ({out_pos3_cmd} vs {out_canon_cmd})"
    );
}

#[test]
fn encoder_v7_unblinds_power_identity_zeros_opp_goals_and_tags_sanctuary() {
    use lablife_ai::encoder::{encode_actions, encode_state};
    use lablife_rules::{GameAction, KnowHowMode, Power};

    let mut r = RulesetConfig::canonical();
    r.know_how_mode = KnowHowMode::Sanctuary;
    let mut state = create_game("power-id-check", 2, 11, r, None).expect("valid config");
    let mut rng = hash_seed("ai:power-id-check");
    while state.turn == 0 && !matches!(state.phase, GamePhase::GameOver { .. }) {
        let act = choose_ai_action(&state, AiDifficulty::Medium, &mut rng);
        apply_action_mut(&mut state, act).expect("apply action");
    }

    // 1. v12 slots 232..264 expose permutation-invariant opponent Goal demand & next-seat mask
    //    (sum over 232..248 == 2.0 for 2-power opponent goal; market slots 264..280 == 0.0 on BlindDeck).
    let sf = encode_state(&state);
    let opp_demand_sum: f32 = sf[232..248].iter().sum();
    let next_goal_sum: f32 = sf[248..264].iter().sum();
    assert!(
        (opp_demand_sum - 2.0).abs() < 1e-4,
        "v12 threat-weighted opp goal demand must sum to 2.0, got {opp_demand_sum}"
    );
    assert!(
        (next_goal_sum - 2.0).abs() < 1e-4,
        "v12 next-seat opp goal mask must sum to 2.0, got {next_goal_sum}"
    );
    for (i, &val) in sf.iter().enumerate().take(280).skip(264) {
        assert_eq!(val, 0.0, "BlindDeck OpenMarket col f[{i}] must be zeroed");
    }

    // 2. ChoosePower action encodings for colliding pairs must be strictly distinct
    //    and Sanctuary (KnowHow) must carry shield tag a[28]=1.0, sabotage a[29]=0.0!
    let acts = vec![
        GameAction::ChoosePower {
            power: Power::Faith,
        },
        GameAction::ChoosePower { power: Power::Wit },
        GameAction::ChoosePower { power: Power::Lust },
        GameAction::ChoosePower {
            power: Power::Philosophy,
        },
        GameAction::ChoosePower { power: Power::Luck },
        GameAction::ChoosePower {
            power: Power::Brawn,
        },
        GameAction::ChoosePower {
            power: Power::Logic,
        },
        GameAction::ChoosePower {
            power: Power::KnowHow,
        },
    ];
    let af = encode_actions(&state, &acts);
    assert_ne!(
        af[0], af[1],
        "Faith and Wit must have distinct action encodings"
    );
    assert_ne!(
        af[1], af[2],
        "Wit and Lust must have distinct action encodings"
    );
    assert_ne!(
        af[3], af[4],
        "Philosophy and Luck must have distinct action encodings"
    );
    assert_ne!(
        af[5], af[6],
        "Brawn and Logic must have distinct action encodings"
    );
    assert_eq!(
        af[7][28], 1.0,
        "Active Sanctuary power must set shield flag a[28]=1.0"
    );
    assert_eq!(
        af[7][29], 0.0,
        "Active Sanctuary power must NOT set sabotage flag a[29]"
    );
    assert_eq!(
        af[7][96 + Power::KnowHow.index()],
        1.0,
        "a[96..112] must set power identity one-hot"
    );

    // 3. C2 regression: PowerCreativityMarket must produce distinct 128-float action vectors
    //    for different outgoing hand cards swapped with the same market card!
    let mut rs_mkt = RulesetConfig::canonical();
    rs_mkt.market_mode = lablife_rules::types::MarketMode::Open3;
    rs_mkt.creativity_mode = lablife_rules::types::CreativityMode::BoardOrMarket;
    let mut ms = create_game("v12-creativity-mkt", 3, 18, rs_mkt, None).expect("create");
    let mut mrng = hash_seed("v12-creativity-mkt");
    while ms.turn == 0 && !matches!(ms.phase, GamePhase::GameOver { .. }) {
        let act = choose_ai_action(&ms, AiDifficulty::Medium, &mut mrng);
        apply_action_mut(&mut ms, act).expect("step");
    }
    let aid = ms.active_player_index as usize;
    if ms.players[aid].hand.len() >= 2 && !ms.market_cards.is_empty() {
        let h0 = ms.players[aid].hand[0];
        let h1 = ms.players[aid].hand[1];
        let m0 = ms.market_cards[0];
        ms.phase = GamePhase::ResolvePower {
            pending: lablife_rules::types::PendingPowerContext {
                power: Power::Creativity,
                source_key: lablife_rules::types::PowerSourceKey::Played(1),
                chain_sources: vec![lablife_rules::types::PowerSourceKey::Played(1)],
                chain_powers_mask: Power::Creativity.bit(),
                greed_depth: 0,
            },
            is_greed_bonus: false,
        };
        let cm_acts = vec![
            GameAction::PowerCreativityMarket {
                hand_card_id: h0,
                market_card_id: m0,
            },
            GameAction::PowerCreativityMarket {
                hand_card_id: h1,
                market_card_id: m0,
            },
        ];
        let cm_feats = encode_actions(&ms, &cm_acts);
        assert_ne!(
            cm_feats[0], cm_feats[1],
            "PowerCreativityMarket must distinguish outgoing hand cards {h0} vs {h1}"
        );
    }

    // 4. C1 + H4 regression: Twin Explorers Heuristic(Hard) treats partner as ally & runs cleanly!
    let mut rs_twin = RulesetConfig::canonical();
    rs_twin.two_player_mode = lablife_rules::types::TwoPlayerMode::TwinExplorersMin;
    let sim = lablife_ai::simulate::run_heuristic_simulation(
        "twin-regression",
        "twin-reg",
        2,
        &[AiDifficulty::Hard, AiDifficulty::Medium],
        10,
        &rs_twin,
        None,
        2000,
        true,
    )
    .expect("twin simulation must not panic");
    assert_eq!(sim.invariant_violation_count, 0);
    assert_eq!(sim.win_rate_by_seat.len(), 2);
}

#[test]
fn hijack_command_heuristic_maximizes_caster_score_and_encoder_exposes_mover() {
    use lablife_ai::encoder::encode_state;
    use lablife_rules::engine::{apply_action, get_legal_actions};
    use lablife_rules::{
        ActiveMoveContext, AfterMove, CommandMode, GameAction, GamePhase, RulesetConfig,
    };

    let mut r = RulesetConfig::canonical();
    r.match_points = 3;
    r.mismatch_points = 0;
    r.dead_end_penalty = -1;
    r.void_points = -1;
    r.command_mode = CommandMode::HijackScore;
    r.command_steps = 3;

    // Scan deterministic games until we find a hijack fork where one branch scores strictly more for caster (player 0)
    let mut tested_forks = 0usize;
    for seed_i in 0..40usize {
        let mut st = create_game(&format!("hijack-fork-{seed_i}"), 2, 24, r.clone(), None)
            .expect("valid config");
        let mut rng = hash_seed(&format!("hf:{seed_i}"));
        for _ in 0..60 {
            if matches!(st.phase, GamePhase::GameOver { .. }) {
                break;
            }
            if st.turn >= 4
                && st.active_player_index == 0
                && st.players[0].hand.len() <= 3
                && st.players[1].explorer.is_some()
            {
                let mut probe = st.clone();
                probe.phase = GamePhase::Move(ActiveMoveContext {
                    target_player_id: 1,
                    controller_player_id: 0,
                    steps_remaining: 3,
                    after_move: AfterMove::FinishPower {
                        is_greed_bonus: false,
                    },
                });
                // Advance deterministic single-step segments until we hit an actual Hijack fork
                for _ in 0..3 {
                    if !matches!(probe.phase, GamePhase::Move(mv) if mv.target_player_id == 1 && mv.controller_player_id == 0)
                    {
                        break;
                    }
                    let la = get_legal_actions(&probe, 8);
                    if la.len() == 1 && matches!(la[0], GameAction::StepMove { .. }) {
                        apply_action_mut(&mut probe, la[0]).expect("auto step");
                    } else {
                        break;
                    }
                }
                let legal = get_legal_actions(&probe, 8);
                if matches!(probe.phase, GamePhase::Move(mv) if mv.target_player_id == 1 && mv.controller_player_id == 0)
                    && legal.len() >= 2
                    && legal
                        .iter()
                        .all(|a| matches!(a, GameAction::StepMove { .. }))
                {
                    let sf = encode_state(&probe);
                    assert_eq!(sf[224], 1.0, "Hijack active flag f[224] must be 1.0");
                    assert_eq!(
                        sf[226], 1.0,
                        "Ego-relative mover one-hot f[225+1] must be 1.0"
                    );
                    assert_eq!(sf[231], 1.0, "Opponent-mover flag f[231] must be 1.0");

                    let base_s0 = probe.players[0].score;
                    // Measure total caster score gain over each fork branch's remaining 3-step walk
                    let branch_best_gain = |first_act: GameAction| -> i16 {
                        let mut cur = apply_action(&probe, first_act).expect("legal fork");
                        for _ in 0..4 {
                            if !matches!(cur.phase, GamePhase::Move(_)) {
                                break;
                            }
                            let la = get_legal_actions(&cur, 8);
                            if la.is_empty() {
                                break;
                            }
                            cur = apply_action(&cur, la[0]).expect("step");
                        }
                        cur.players[0].score - base_s0
                    };
                    let gains: Vec<i16> = legal.iter().map(|&a| branch_best_gain(a)).collect();
                    let max_g = *gains.iter().max().unwrap_or(&0);
                    let min_g = *gains.iter().min().unwrap_or(&0);
                    if max_g > min_g && max_g >= 3 {
                        let chosen = choose_ai_action(&probe, AiDifficulty::Hard, &mut rng);
                        let chosen_gain = branch_best_gain(chosen);
                        assert!(
                            chosen_gain == max_g,
                            "Hard AI must pick positive-scoring Hijack fork branch: chosen_gain={chosen_gain}, max={max_g}, gains={gains:?}"
                        );
                        tested_forks += 1;
                        break;
                    }
                }
            }
            let act = choose_ai_action(&st, AiDifficulty::Medium, &mut rng);
            apply_action_mut(&mut st, act).expect("step");
        }
        if tested_forks >= 3 {
            break;
        }
    }
    assert!(
        tested_forks >= 1,
        "Expected at least 1 hijack scoring fork to verify Hard AI orientation"
    );
}

#[test]
fn layer2a_footprint_overlay_and_candidate_parity_across_1000_states() {
    use lablife_ai::encoder::{encode_actions, get_candidate_actions};
    use lablife_ai::heuristic::{
        count_board_goal_matches, evaluate_move_outlook, measure_safe_runway,
        opponent_threat_weight,
    };
    use lablife_rules::engine::{
        apply_action, create_game, get_acting_player_index, get_legal_actions,
    };
    use lablife_rules::types::{
        DevianceMode, GameAction, GamePhase, HazardMoveMode, KnowHowMode, LuckMode, PlacedCard,
        PlaymatRimMode, RulesetConfig, SanctuaryMode, TurnOrderMode, VoidBehavior,
    };

    let configs: Vec<(usize, RulesetConfig)> = vec![
        (2, {
            let mut r = RulesetConfig::canonical();
            r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            r.hazard_move_mode = HazardMoveMode::Ricochet;
            r.void_behavior = VoidBehavior::OptionalSwap;
            r
        }),
        (4, {
            let mut r = RulesetConfig::canonical();
            r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            r.hazard_move_mode = HazardMoveMode::RicochetWallsStopVoid;
            r.void_behavior = VoidBehavior::ReplaceGoal;
            r.deviance_mode = DevianceMode::Sanctuary;
            r.sanctuary_mode = SanctuaryMode::PerimeterAndInhabitants;
            r.luck_mode = LuckMode::Draw2Keep3;
            r
        }),
        (6, {
            let mut r = RulesetConfig::infinite_playmat();
            r.playmat_rim_mode = PlaymatRimMode::Half9Loops;
            r.hazard_move_mode = HazardMoveMode::Ricochet;
            r.void_behavior = VoidBehavior::OptionalSwap;
            r.know_how_mode = KnowHowMode::Sanctuary;
            r.sanctuary_mode = SanctuaryMode::SelfAndPerimeter;
            r
        }),
        (4, {
            let mut r = RulesetConfig::infinite_playmat();
            r.playmat_rim_mode = PlaymatRimMode::Full18Loops;
            r.hazard_move_mode = HazardMoveMode::StopOnHazard;
            r.void_behavior = VoidBehavior::KeepGoal;
            r
        }),
        (6, {
            let mut r = RulesetConfig::infinite_playmat();
            r.playmat_rim_mode = PlaymatRimMode::Half9Loops;
            r.turn_order_mode = TurnOrderMode::PlayThenMove;
            r.hazard_move_mode = HazardMoveMode::RicochetWallsStopVoid;
            r
        }),
    ];

    let mut checked_states = 0usize;
    let mut checked_playcard_actions = 0usize;
    let mut checked_logic_actions = 0usize;
    let mut rng = 0x1234_5678u32;

    for (ci, (np, rs)) in configs.into_iter().enumerate() {
        for game_i in 0..4 {
            let mut state = create_game(
                &format!("layer2a-parity-{ci}-{game_i}"),
                np,
                7,
                rs.clone(),
                None,
            )
            .expect("valid config");
            for _step in 0..160 {
                if matches!(state.phase, GamePhase::GameOver { .. }) {
                    break;
                }
                let mut r_copy = rng;
                let cands = get_candidate_actions(&state, &mut r_copy);
                assert!(!cands.is_empty(), "candidate actions must be non-empty");
                // Check uniqueness of candidate actions
                for i in 0..cands.len() {
                    for j in (i + 1)..cands.len() {
                        assert_ne!(cands[i], cands[j], "duplicate candidate action");
                    }
                }
                let enc_fast = encode_actions(&state, &cands);

                // Verify PlayCard (empty hex) and PowerLogic fast-paths match unpruned board-clone reference bit-for-bit!
                let actor_id = get_acting_player_index(&state).unwrap_or(state.active_player_index);
                let steps = lablife_rules::types::STEPS_PER_MOVE;
                let mut out_before = [0.0f32; 6];
                let mut rw_before = [0.0f32; 6];
                let mut opp_w = [0.0f32; 6];
                let mut opp_w_sum = 0.0f32;
                let my_score = state.players[actor_id as usize].score;
                for p in &state.players {
                    let i = p.id as usize;
                    if let Some(ex) = p.explorer {
                        out_before[i] = evaluate_move_outlook(&state, p.id, ex, steps, true, 2);
                        rw_before[i] = measure_safe_runway(&state, ex, steps) as f32;
                    }
                    if p.id != actor_id {
                        let w = opponent_threat_weight(&state, p, my_score);
                        opp_w[i] = w;
                        opp_w_sum += w;
                    }
                }
                let inv_opp_w = if opp_w_sum > 1e-6 {
                    1.0 / opp_w_sum
                } else {
                    0.0
                };

                for (ai_idx, &act) in cands.iter().enumerate() {
                    match act {
                        GameAction::PlayCard {
                            card_id,
                            coord,
                            rotation,
                        } if !state.board.contains_key(&coord) => {
                            checked_playcard_actions += 1;
                            let mut ref_state = state.clone();
                            ref_state
                                .board
                                .insert(coord, PlacedCard::new(card_id, coord, rotation));
                            let mut w_od = 0.0f32;
                            let mut w_rd = 0.0f32;
                            for p in &state.players {
                                let pi = p.id as usize;
                                let (od, rd) = if let Some(ex) = p.explorer {
                                    let oa =
                                        evaluate_move_outlook(&ref_state, p.id, ex, steps, true, 2);
                                    let ra = measure_safe_runway(&ref_state, ex, steps) as f32;
                                    (
                                        ((oa - out_before[pi]) / 5.0).clamp(-1.5, 1.5),
                                        ((ra - rw_before[pi]) / 5.0).clamp(-1.0, 1.0),
                                    )
                                } else {
                                    (0.0, 0.0)
                                };
                                if p.id == actor_id {
                                    assert_eq!(
                                        enc_fast[ai_idx][50], od,
                                        "PlayCard actor outlook delta mismatch at {coord:?}"
                                    );
                                    assert_eq!(
                                        enc_fast[ai_idx][51], rd,
                                        "PlayCard actor runway delta mismatch at {coord:?}"
                                    );
                                } else {
                                    w_od += opp_w[pi] * od;
                                    w_rd += opp_w[pi] * rd;
                                }
                            }
                            assert_eq!(
                                enc_fast[ai_idx][62],
                                (w_od * inv_opp_w).clamp(-1.5, 1.5),
                                "PlayCard weighted opp outlook mismatch"
                            );
                            assert_eq!(
                                enc_fast[ai_idx][63],
                                (w_rd * inv_opp_w).clamp(-1.0, 1.0),
                                "PlayCard weighted opp runway mismatch"
                            );
                            let _ = count_board_goal_matches(
                                &ref_state,
                                &ref_state.players[actor_id as usize],
                            );
                        }
                        GameAction::PowerLogic { coord, rotation }
                            if state.board.contains_key(&coord)
                                && !state.sudden_death
                                && (!state.draw_pile.is_empty()
                                    || !state.discard_pile.is_empty()) =>
                        {
                            checked_logic_actions += 1;
                            let mut ref_state = state.clone();
                            ref_state
                                .board
                                .get_mut(&coord)
                                .expect("board card present")
                                .rotation = rotation;
                            let mut w_od = 0.0f32;
                            let mut w_rd = 0.0f32;
                            for p in &state.players {
                                let pi = p.id as usize;
                                let (od, rd) = if let Some(ex) = p.explorer {
                                    let oa =
                                        evaluate_move_outlook(&ref_state, p.id, ex, steps, true, 2);
                                    let ra = measure_safe_runway(&ref_state, ex, steps) as f32;
                                    (
                                        ((oa - out_before[pi]) / 5.0).clamp(-1.5, 1.5),
                                        ((ra - rw_before[pi]) / 5.0).clamp(-1.0, 1.0),
                                    )
                                } else {
                                    (0.0, 0.0)
                                };
                                if p.id == actor_id {
                                    assert_eq!(
                                        enc_fast[ai_idx][50], od,
                                        "PowerLogic actor outlook delta mismatch"
                                    );
                                    assert_eq!(
                                        enc_fast[ai_idx][51], rd,
                                        "PowerLogic actor runway delta mismatch"
                                    );
                                } else {
                                    w_od += opp_w[pi] * od;
                                    w_rd += opp_w[pi] * rd;
                                }
                            }
                            assert_eq!(
                                enc_fast[ai_idx][62],
                                (w_od * inv_opp_w).clamp(-1.5, 1.5),
                                "PowerLogic weighted opp outlook mismatch"
                            );
                            assert_eq!(
                                enc_fast[ai_idx][63],
                                (w_rd * inv_opp_w).clamp(-1.0, 1.0),
                                "PowerLogic weighted opp runway mismatch"
                            );
                        }
                        GameAction::PlayCard { .. }
                        | GameAction::PowerLogic { .. }
                        | GameAction::SetupGoal { .. }
                        | GameAction::SetupPlace { .. }
                        | GameAction::SetupExplorer { .. }
                        | GameAction::StepMove { .. }
                        | GameAction::ChooseTurnOrder { .. }
                        | GameAction::UseAvatarAbility
                        | GameAction::ChoosePower { .. }
                        | GameAction::DeclinePower
                        | GameAction::PowerCuriosity { .. }
                        | GameAction::PowerCharm { .. }
                        | GameAction::PowerGusto
                        | GameAction::PowerCommand { .. }
                        | GameAction::PowerStealth { .. }
                        | GameAction::PowerBrawn { .. }
                        | GameAction::PowerDeviance { .. }
                        | GameAction::PowerCreativity { .. }
                        | GameAction::PowerCreativityMarket { .. }
                        | GameAction::DraftMarketCard { .. }
                        | GameAction::PowerKnowHow { .. }
                        | GameAction::PowerSanctuary { .. }
                        | GameAction::PowerLuck
                        | GameAction::PowerPhilosophy { .. }
                        | GameAction::PowerFaith { .. }
                        | GameAction::PowerWit { .. }
                        | GameAction::PowerGreed
                        | GameAction::PowerLust { .. }
                        | GameAction::DiscardHandCard { .. }
                        | GameAction::PowerFizzle
                        | GameAction::ChooseVoidGoal { .. }
                        | GameAction::SelectSwappedGoal { .. }
                        | GameAction::ChooseExhaustion { .. }
                        | GameAction::GreedReinventGoal { .. }
                        | GameAction::PauseMoveToPlay => {}
                    }
                }

                checked_states += 1;
                let (ns, r) = lablife_core::next_rng(rng);
                rng = ns;
                let legal = get_legal_actions(&state, 360);
                // Prefer PowerLogic if available to guarantee coverage
                let pick = legal
                    .iter()
                    .copied()
                    .find(|a| {
                        matches!(
                            a,
                            GameAction::ChoosePower {
                                power: Power::Logic
                            }
                        )
                    })
                    .unwrap_or_else(|| {
                        cands[((r * cands.len() as f64) as usize).min(cands.len() - 1)]
                    });
                state = apply_action(&state, pick).expect("valid action");
            }
        }
    }

    assert!(
        checked_states >= 1000,
        "checked only {checked_states} states"
    );
    assert!(
        checked_playcard_actions >= 2000,
        "checked only {checked_playcard_actions} PlayCard actions"
    );
    assert!(
        checked_logic_actions >= 50,
        "checked only {checked_logic_actions} PowerLogic actions"
    );
}

#[test]
fn tier2_fused_encoder_overlay2_placement_frontier_and_session_oracle() {
    use lablife_ai::encoder::{
        encode_actions, encode_state, encode_state_and_actions, get_candidate_actions,
    };
    use lablife_ai::heuristic::{
        evaluate_move_outlook, measure_safe_runway, opponent_threat_weight,
    };
    use lablife_ai::mcts::{MctsConfig, MctsSession, SessionPrevMeta, run_mcts_with_session};
    use lablife_rules::engine::{
        apply_action, create_game, get_acting_player_index, get_legal_actions,
    };
    use lablife_rules::graph::has_any_path_connection_at;
    use lablife_rules::types::{
        ConnectivityMode, DevianceMode, GameAction, GamePhase, HazardMoveMode, KnowHowMode,
        LuckMode, PlaymatRimMode, Power, RulesetConfig, SanctuaryMode, TurnOrderMode, VoidBehavior,
    };

    let configs: Vec<(usize, RulesetConfig)> = vec![
        (2, {
            let mut r = RulesetConfig::canonical();
            r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            r.hazard_move_mode = HazardMoveMode::Ricochet;
            r.void_behavior = VoidBehavior::OptionalSwap;
            r.know_how_mode = KnowHowMode::RemoveOnly;
            r.deviance_mode = DevianceMode::SwapCards;
            r
        }),
        (4, {
            let mut r = RulesetConfig::canonical();
            r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            r.hazard_move_mode = HazardMoveMode::RicochetWallsStopVoid;
            r.void_behavior = VoidBehavior::ReplaceGoal;
            r.know_how_mode = KnowHowMode::RemoveAndDraw;
            r.deviance_mode = DevianceMode::SwapCards;
            r.luck_mode = LuckMode::Draw2Keep3;
            r
        }),
        (6, {
            let mut r = RulesetConfig::infinite_playmat();
            r.playmat_rim_mode = PlaymatRimMode::Half9Loops;
            r.hazard_move_mode = HazardMoveMode::Ricochet;
            r.void_behavior = VoidBehavior::OptionalSwap;
            r.know_how_mode = KnowHowMode::Sanctuary;
            r.sanctuary_mode = SanctuaryMode::SelfAndPerimeter;
            r
        }),
        (4, {
            let mut r = RulesetConfig::canonical();
            r.turn_order_mode = TurnOrderMode::PlayThenMove;
            r.connectivity_mode = ConnectivityMode::AllCards;
            r.hazard_move_mode = HazardMoveMode::StopOnHazard;
            r.know_how_mode = KnowHowMode::RemoveOnly;
            r.deviance_mode = DevianceMode::SwapCards;
            r
        }),
    ];

    let mut checked_states = 0usize;
    let mut checked_logic = 0usize;
    let mut checked_brawn = 0usize;
    let mut checked_deviance = 0usize;
    let mut checked_know_how = 0usize;
    let mut checked_creativity = 0usize;
    let mut checked_playcard_legal = 0usize;
    let mut rng = 0x51A7_BEEFu32;

    for (ci, (np, rs)) in configs.into_iter().enumerate() {
        for game_i in 0..3 {
            let mut state = create_game(
                &format!("tier2-oracle-{ci}-{game_i}"),
                np,
                7,
                rs.clone(),
                None,
            )
            .expect("valid config");
            for _step in 0..140 {
                if matches!(state.phase, GamePhase::GameOver { .. }) {
                    break;
                }
                let mut r_copy = rng;
                let cands = get_candidate_actions(&state, &mut r_copy);

                // 1. Fused encoder must match separate `encode_state` + `encode_actions` bit-for-bit!
                let (sf_fused, af_fused) = encode_state_and_actions(&state, &cands);
                let sf_ref = encode_state(&state);
                let af_ref = encode_actions(&state, &cands);
                assert_eq!(
                    sf_fused, sf_ref,
                    "fused state_feat diverged from encode_state"
                );
                assert_eq!(
                    af_fused, af_ref,
                    "fused action_feats diverged from encode_actions"
                );

                // 2. 6-bit PlacementFrontier check: every emitted empty-hex PlayCard under TouchedOnly
                //    must satisfy brute-force `has_any_path_connection_at`!
                if state.ruleset.connectivity_mode == ConnectivityMode::TouchedOnly
                    && matches!(state.phase, GamePhase::PlayCard { .. })
                    && !state.board.is_empty()
                {
                    let legal = get_legal_actions(&state, 360);
                    for &la in &legal {
                        if let GameAction::PlayCard {
                            card_id,
                            coord,
                            rotation,
                        } = la
                            && !state.board.contains_key(&coord)
                        {
                            checked_playcard_legal += 1;
                            assert!(
                                has_any_path_connection_at(
                                    &state.board,
                                    &state.cards,
                                    card_id,
                                    coord,
                                    rotation,
                                    None,
                                    None,
                                    state.ruleset.effective_playmat_spec(),
                                ),
                                "PlacementFrontier emitted non-connecting placement {la:?}"
                            );
                        }
                    }
                }

                // 3. BoardOverlay2 fast paths (`Brawn`, `Deviance`, `KnowHow`, `Creativity`) must match
                //    full `apply_action` clone reference within < 1e-6 on `a[50..64]`!
                let actor_id = get_acting_player_index(&state).unwrap_or(state.active_player_index);
                let steps = lablife_rules::types::STEPS_PER_MOVE;
                let my_score = state.players[actor_id as usize].score;
                let mut out_before = [0.0f32; 6];
                let mut rw_before = [0.0f32; 6];
                let mut opp_w = [0.0f32; 6];
                let mut opp_w_sum = 0.0f32;
                for p in &state.players {
                    let i = p.id as usize;
                    if let Some(ex) = p.explorer {
                        out_before[i] = evaluate_move_outlook(&state, p.id, ex, steps, true, 2);
                        rw_before[i] = measure_safe_runway(&state, ex, steps) as f32;
                    }
                    if p.id != actor_id {
                        let w = opponent_threat_weight(&state, p, my_score);
                        opp_w[i] = w;
                        opp_w_sum += w;
                    }
                }
                let inv_opp_w = if opp_w_sum > 1e-6 {
                    1.0 / opp_w_sum
                } else {
                    0.0
                };

                for (ai_idx, &act) in cands.iter().enumerate() {
                    match act {
                        GameAction::PowerLogic { .. } => checked_logic += 1,
                        GameAction::PowerBrawn { .. } => checked_brawn += 1,
                        GameAction::PowerDeviance { .. } => checked_deviance += 1,
                        GameAction::PowerKnowHow { .. } => checked_know_how += 1,
                        GameAction::PowerCreativity { .. } => checked_creativity += 1,
                        GameAction::SetupGoal { .. }
                        | GameAction::SetupPlace { .. }
                        | GameAction::SetupExplorer { .. }
                        | GameAction::ChooseTurnOrder { .. }
                        | GameAction::UseAvatarAbility
                        | GameAction::StepMove { .. }
                        | GameAction::ChooseVoidGoal { .. }
                        | GameAction::SelectSwappedGoal { .. }
                        | GameAction::PlayCard { .. }
                        | GameAction::ChoosePower { .. }
                        | GameAction::DeclinePower
                        | GameAction::PowerFizzle
                        | GameAction::PowerCuriosity { .. }
                        | GameAction::PowerCharm { .. }
                        | GameAction::PowerGusto
                        | GameAction::PowerCommand { .. }
                        | GameAction::PowerStealth { .. }
                        | GameAction::PowerSanctuary { .. }
                        | GameAction::PowerLuck
                        | GameAction::PowerPhilosophy { .. }
                        | GameAction::PowerFaith { .. }
                        | GameAction::PowerWit { .. }
                        | GameAction::PowerGreed
                        | GameAction::PowerLust { .. }
                        | GameAction::DiscardHandCard { .. }
                        | GameAction::ChooseExhaustion { .. }
                        | GameAction::GreedReinventGoal { .. }
                        | GameAction::PowerCreativityMarket { .. }
                        | GameAction::DraftMarketCard { .. }
                        | GameAction::PauseMoveToPlay => continue,
                    }
                    let Ok(ref_state) = apply_action(&state, act) else {
                        continue;
                    };
                    let ref_over = matches!(ref_state.phase, GamePhase::GameOver { .. });
                    let (ref_win, ref_loss, ref_draw) =
                        if let GamePhase::GameOver { winner_ids, .. } = &ref_state.phase {
                            if winner_ids.is_empty() {
                                (0.0f32, 0.0f32, 1.0f32)
                            } else if winner_ids.contains(&actor_id) {
                                (1.0 / (winner_ids.len() as f32), 0.0, 0.0)
                            } else {
                                (0.0, 1.0, 0.0)
                            }
                        } else {
                            (0.0, 0.0, 0.0)
                        };
                    assert!(
                        (af_fused[ai_idx][46] - ref_win).abs() < 1e-5
                            && (af_fused[ai_idx][47] - ref_loss).abs() < 1e-5
                            && (af_fused[ai_idx][48] - ref_draw).abs() < 1e-5,
                        "overlay2 terminal flags mismatch on {act:?} (over={ref_over})"
                    );
                    let mut w_od = 0.0f32;
                    let mut w_rd = 0.0f32;
                    for p in &state.players {
                        let pi = p.id as usize;
                        let (od, rd) = if let Some(ex) = ref_state.players[pi].explorer {
                            let oa = evaluate_move_outlook(&ref_state, p.id, ex, steps, true, 2);
                            let ra = measure_safe_runway(&ref_state, ex, steps) as f32;
                            (
                                ((oa - out_before[pi]) / 5.0).clamp(-1.5, 1.5),
                                ((ra - rw_before[pi]) / 5.0).clamp(-1.0, 1.0),
                            )
                        } else {
                            (0.0, 0.0)
                        };
                        if p.id == actor_id {
                            assert!(
                                (af_fused[ai_idx][50] - od).abs() < 1e-5,
                                "overlay2 actor outlook mismatch on {act:?}: got {} vs ref {}",
                                af_fused[ai_idx][50],
                                od
                            );
                            assert!(
                                (af_fused[ai_idx][51] - rd).abs() < 1e-5,
                                "overlay2 actor runway mismatch on {act:?}: got {} vs ref {}",
                                af_fused[ai_idx][51],
                                rd
                            );
                        } else {
                            w_od += opp_w[pi] * od;
                            w_rd += opp_w[pi] * rd;
                        }
                    }
                    let ref_w_od = (w_od * inv_opp_w).clamp(-1.5, 1.5);
                    let ref_w_rd = (w_rd * inv_opp_w).clamp(-1.0, 1.0);
                    assert!(
                        (af_fused[ai_idx][62] - ref_w_od).abs() < 1e-5,
                        "overlay2 opp outlook mismatch on {act:?}: got {} vs ref {}",
                        af_fused[ai_idx][62],
                        ref_w_od
                    );
                    assert!(
                        (af_fused[ai_idx][63] - ref_w_rd).abs() < 1e-5,
                        "overlay2 opp runway mismatch on {act:?}: got {} vs ref {}",
                        af_fused[ai_idx][63],
                        ref_w_rd
                    );
                }

                checked_states += 1;
                let (ns, r) = lablife_core::next_rng(rng);
                rng = ns;
                let legal = get_legal_actions(&state, 360);
                // Bias toward choosing overlay powers so every power path gets deep coverage!
                let pick = legal
                    .iter()
                    .copied()
                    .find(|a| {
                        matches!(
                            a,
                            GameAction::ChoosePower {
                                power: Power::Brawn
                                    | Power::Deviance
                                    | Power::KnowHow
                                    | Power::Creativity
                            }
                        )
                    })
                    .unwrap_or_else(|| {
                        cands[((r * cands.len() as f64) as usize).min(cands.len() - 1)]
                    });
                state = apply_action(&state, pick).expect("valid action");
            }
        }
    }

    assert!(
        checked_states >= 500,
        "checked only {checked_states} states"
    );
    assert!(
        checked_playcard_legal >= 500,
        "checked only {checked_playcard_legal} PlayCard placements"
    );
    assert!(
        checked_logic + checked_brawn + checked_deviance + checked_know_how + checked_creativity
            >= 80,
        "checked too few overlay2 power actions: logic={checked_logic} brawn={checked_brawn} dev={checked_deviance} kh={checked_know_how} cr={checked_creativity}"
    );

    // 4. MctsSession root-eval skip parity: `record_features: false` must produce identical
    //    `chosen_action`, `visit_policy`, and `root_value` as `record_features: true` across
    //    multi-phase turns (`ChooseTurnOrder -> PlayCard -> ChoosePower -> ResolvePower`)!
    let net = load_test_fast_net().expect("load test FastNet");
    let mut rs = RulesetConfig::canonical();
    rs.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    rs.hazard_move_mode = HazardMoveMode::Ricochet;
    rs.void_behavior = VoidBehavior::OptionalSwap;
    for np in [2usize, 4usize] {
        let mut s_true = create_game(&format!("sess-skip-{np}p"), np, 10, rs.clone(), None)
            .expect("valid config");
        let mut s_false = s_true.clone();
        let mut rng_true = 0xDEAD_BEEFu32;
        let mut rng_false = 0xDEAD_BEEFu32;
        let mut sess_true: Vec<MctsSession> = (0..np).map(|_| MctsSession::new()).collect();
        let mut sess_false: Vec<MctsSession> = (0..np).map(|_| MctsSession::new()).collect();
        let cfg_true = MctsConfig::from_strategy(
            lablife_ai::mcts::SearchStrategy::Gumbel {
                simulations: 16,
                determinizations: 1,
                top_k: 8,
                c_puct: 1.4,
                fpu_reduction: 0.24,
                temperature: 0.0,
                gumbel_noise: false,
                fast_argmax_clinch: false,
            },
            true,
        );
        let cfg_false = cfg_true.with_record_features(false);
        for step in 0..45 {
            if matches!(s_true.phase, GamePhase::GameOver { .. }) {
                break;
            }
            let actor = get_acting_player_index(&s_true).expect("actor") as usize;
            let r_t = run_mcts_with_session(
                &s_true,
                &net,
                &cfg_true,
                &mut rng_true,
                Some(&mut sess_true[actor]),
            );
            let r_f = run_mcts_with_session(
                &s_false,
                &net,
                &cfg_false,
                &mut rng_false,
                Some(&mut sess_false[actor]),
            );
            assert_eq!(
                r_t.chosen_action, r_f.chosen_action,
                "root-eval skip changed chosen_action at {np}P step {step}"
            );
            assert_eq!(
                r_t.visit_policy.len(),
                r_f.visit_policy.len(),
                "root-eval skip changed visit_policy len at {np}P step {step}"
            );
            for (i, (&pt, &pf)) in r_t
                .visit_policy
                .iter()
                .zip(r_f.visit_policy.iter())
                .enumerate()
            {
                assert!(
                    (pt - pf).abs() < 2e-5,
                    "root-eval skip changed visit_policy[{i}] at {np}P step {step}: {pt} vs {pf}"
                );
            }
            for p in 0..np {
                assert!(
                    (r_t.root_value[p] - r_f.root_value[p]).abs() < 2e-5,
                    "root-eval skip changed root_value[{p}] at {np}P step {step}: {} vs {}",
                    r_t.root_value[p],
                    r_f.root_value[p]
                );
            }
            let pm_t = SessionPrevMeta::capture(&s_true);
            let pm_f = SessionPrevMeta::capture(&s_false);
            apply_action_mut(&mut s_true, r_t.chosen_action).expect("apply true");
            apply_action_mut(&mut s_false, r_f.chosen_action).expect("apply false");
            sess_true[actor].advance_after_action_meta(pm_t, r_t.chosen_action, &s_true);
            sess_false[actor].advance_after_action_meta(pm_f, r_f.chosen_action, &s_false);
        }
    }
}

#[test]
fn gumbel_waterfilling_and_fast_argmax_clinch_parity() {
    use lablife_ai::mcts::{MctsConfig, MctsSession, SessionPrevMeta, run_mcts_with_session};
    use lablife_rules::engine::{apply_action_mut, create_game, get_acting_player_index};
    use lablife_rules::types::{GamePhase, HazardMoveMode, RulesetConfig, TurnOrderMode};

    let net = load_test_fast_net().expect("load test FastNet");

    let mut rs = RulesetConfig::canonical();
    rs.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    rs.hazard_move_mode = HazardMoveMode::Ricochet;
    let mut state = create_game("clinch-parity-4p", 4, 18, rs, None).expect("valid game");

    let base_cfg = MctsConfig::from_strategy(
        lablife_ai::mcts::SearchStrategy::Gumbel {
            simulations: 32,
            determinizations: 1,
            top_k: 8,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            temperature: 0.0,
            gumbel_noise: false,
            fast_argmax_clinch: false,
        },
        false,
    );
    let clinch_cfg = MctsConfig::from_strategy(
        lablife_ai::mcts::SearchStrategy::Gumbel {
            simulations: 32,
            determinizations: 1,
            top_k: 8,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            temperature: 0.0,
            gumbel_noise: false,
            fast_argmax_clinch: true,
        },
        false,
    );

    let mut total_decisions = 0usize;
    let mut exact_matches = 0usize;
    let mut det2_checked = 0usize;
    let mut rng_drive = 0x1234_5678u32;
    let mut sessions: Vec<MctsSession> = (0..4).map(|_| MctsSession::new()).collect();

    for step in 0..80 {
        if matches!(state.phase, GamePhase::GameOver { .. }) {
            break;
        }
        let actor = get_acting_player_index(&state).expect("actor") as usize;
        let mut r1 = rng_drive;
        let mut r2 = rng_drive;
        let full = run_mcts_with_session(&state, &net, &base_cfg, &mut r1, None);
        let clinched = run_mcts_with_session(&state, &net, &clinch_cfg, &mut r2, None);

        if full.visit_policy.len() >= 2 {
            total_decisions += 1;
            if full.chosen_action == clinched.chosen_action {
                exact_matches += 1;
            }
            // Verify blind-root / multi-determinization guard: dets=2 MUST match bit-for-bit!
            if step % 15 == 0 {
                let d2_full_cfg = MctsConfig::from_strategy(
                    lablife_ai::mcts::SearchStrategy::Gumbel {
                        simulations: 16,
                        determinizations: 2,
                        top_k: 8,
                        c_puct: 1.4,
                        fpu_reduction: 0.24,
                        temperature: 0.0,
                        gumbel_noise: false,
                        fast_argmax_clinch: false,
                    },
                    false,
                );
                let d2_clinch_cfg = MctsConfig::from_strategy(
                    lablife_ai::mcts::SearchStrategy::Gumbel {
                        simulations: 16,
                        determinizations: 2,
                        top_k: 8,
                        c_puct: 1.4,
                        fpu_reduction: 0.24,
                        temperature: 0.0,
                        gumbel_noise: false,
                        fast_argmax_clinch: true,
                    },
                    false,
                );
                let mut ra = rng_drive;
                let mut rb = rng_drive;
                let res_a = run_mcts_with_session(&state, &net, &d2_full_cfg, &mut ra, None);
                let res_b = run_mcts_with_session(&state, &net, &d2_clinch_cfg, &mut rb, None);
                assert_eq!(
                    res_a.chosen_action, res_b.chosen_action,
                    "fast_argmax_clinch must be strictly disabled when determinizations > 1"
                );
                assert_eq!(res_a.visit_policy, res_b.visit_policy);
                det2_checked += 1;
            }
        }

        // Advance with persistent session to exercise per-candidate water-filling reuse!
        let mut rsess = rng_drive;
        let sess_res = run_mcts_with_session(
            &state,
            &net,
            &base_cfg,
            &mut rsess,
            Some(&mut sessions[actor]),
        );
        let pm = SessionPrevMeta::capture(&state);
        apply_action_mut(&mut state, sess_res.chosen_action).expect("apply");
        sessions[actor].advance_after_action_meta(pm, sess_res.chosen_action, &state);
        rng_drive = rng_drive
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
    }

    assert!(
        total_decisions >= 30,
        "too few decisions checked: {total_decisions}"
    );
    assert!(
        det2_checked >= 2,
        "too few det=2 guards checked: {det2_checked}"
    );
    let match_rate = (exact_matches as f64) / (total_decisions as f64);
    assert!(
        match_rate >= 0.96,
        "fast_argmax_clinch diverged too often: {exact_matches}/{total_decisions} ({:.1}%)",
        match_rate * 100.0
    );
}

#[test]
#[ignore = "empirical probe for MCTS transposition cache hit rate & clinch savings"]
fn probe_mcts_transposition_and_clinch() {
    use lablife_ai::encoder::STATE_DIM;
    use lablife_ai::fast_net::FastNet;
    use lablife_ai::mcts::{
        AsyncLeafEvaluator, EvalOutput, MctsConfig, MctsSession, SessionPrevMeta,
        run_mcts_with_session_async,
    };
    use lablife_rules::engine::{apply_action_mut, create_game, get_acting_player_index};
    use lablife_rules::types::{
        CommandMode, FreshHexMode, GamePhase, GoalSwapMode, HazardMoveMode, LuckMode,
        RulesetConfig, TurnOrderMode, VoidBehavior,
    };
    use std::cell::RefCell;
    use std::collections::HashSet;

    struct CountingEval<'a> {
        net: &'a FastNet,
        total: RefCell<usize>,
        hits_decision: RefCell<usize>,
        hits_game: RefCell<usize>,
        state_only_collisions: RefCell<usize>,
        seen_decision: RefCell<HashSet<u64>>,
        seen_game: RefCell<HashSet<u64>>,
        state_to_full: RefCell<std::collections::HashMap<u64, u64>>,
    }

    fn hash_f32_slice(xs: &[f32]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &x in xs {
            h = (h ^ u64::from(x.to_bits())).wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    impl AsyncLeafEvaluator<STATE_DIM, { lablife_ai::encoder::ACTION_DIM }> for CountingEval<'_> {
        type Output = EvalOutput;

        fn eval_batch<'a>(
            &'a self,
            states: &'a [[f32; STATE_DIM]],
            actions: &'a [&'a [[f32; lablife_ai::encoder::ACTION_DIM]]],
            player_count: usize,
        ) -> impl core::future::Future<Output = Vec<EvalOutput>> + 'a {
            let mut out = Vec::with_capacity(states.len());
            let mut seen_dec = self.seen_decision.borrow_mut();
            let mut seen_game = self.seen_game.borrow_mut();
            let mut s2f = self.state_to_full.borrow_mut();
            let mut tot = self.total.borrow_mut();
            let mut h_dec = self.hits_decision.borrow_mut();
            let mut h_game = self.hits_game.borrow_mut();
            let mut coll = self.state_only_collisions.borrow_mut();
            for (s, a) in states.iter().zip(actions.iter()) {
                *tot += 1;
                let hs = hash_f32_slice(s) ^ ((a.len() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
                let mut hf = hs;
                for act in *a {
                    hf = (hf ^ hash_f32_slice(act)).wrapping_mul(0x0000_0100_0000_01b3);
                }
                if let Some(&prev_hf) = s2f.get(&hs) {
                    if prev_hf != hf {
                        *coll += 1;
                    }
                } else {
                    s2f.insert(hs, hf);
                }
                if !seen_dec.insert(hf) {
                    *h_dec += 1;
                }
                if !seen_game.insert(hf) {
                    *h_game += 1;
                }
                out.push(self.net.evaluate_with_logits(s, a, player_count));
            }
            async move { out }
        }
    }

    fn block_on_ready<F: core::future::Future>(f: F) -> F::Output {
        use core::task::{Context, Poll, Waker};
        let mut cx = Context::from_waker(Waker::noop());
        let mut pinned = core::pin::pin!(f);
        match pinned.as_mut().poll(&mut cx) {
            Poll::Ready(v) => v,
            Poll::Pending => panic!("expected immediate future"),
        }
    }

    let net = load_test_fast_net().expect("load test FastNet");

    let mut rs = RulesetConfig::canonical();
    rs.match_points = 3;
    rs.mismatch_points = 0;
    rs.dead_end_penalty = -1;
    rs.void_points = -1;
    rs.turn_order_mode = TurnOrderMode::PlayThenMove;
    rs.optional_power = true;
    rs.void_behavior = VoidBehavior::OptionalSwap;
    rs.goal_swap_mode = GoalSwapMode::Draw2Pick1;
    rs.hazard_move_mode = HazardMoveMode::Ricochet;
    rs.luck_mode = LuckMode::TopDeckPower;
    rs.command_mode = CommandMode::HijackScore;
    rs.command_steps = 3;
    rs.fresh_hex_mode = FreshHexMode::OncePerTurn;

    for (label, sims, clinch) in [
        ("exp112-clinch", 112usize, true),
        ("club32-sym", 32usize, false),
    ] {
        let cfg = MctsConfig::from_strategy(
            lablife_ai::mcts::SearchStrategy::Gumbel {
                simulations: sims,
                determinizations: 1,
                top_k: if sims <= 40 { 8 } else { 16 },
                c_puct: 1.4,
                fpu_reduction: 0.24,
                temperature: if clinch { 0.0 } else { 0.05 },
                gumbel_noise: false,
                fast_argmax_clinch: clinch,
            },
            false,
        );
        let eval = CountingEval {
            net: &net,
            total: RefCell::new(0),
            hits_decision: RefCell::new(0),
            hits_game: RefCell::new(0),
            state_only_collisions: RefCell::new(0),
            seen_decision: RefCell::new(HashSet::new()),
            seen_game: RefCell::new(HashSet::new()),
            state_to_full: RefCell::new(std::collections::HashMap::new()),
        };
        let mut state = create_game("probe-v10-2p", 2, 24, rs.clone(), None).expect("valid");
        let mut sessions = [MctsSession::new(), MctsSession::new()];
        let mut rng = 0xCAFE_BABEu32;
        let mut decisions = 0usize;
        for _ in 0..400 {
            if matches!(state.phase, GamePhase::GameOver { .. }) {
                break;
            }
            eval.seen_decision.borrow_mut().clear();
            let actor = get_acting_player_index(&state).expect("actor") as usize;
            let sr = block_on_ready(run_mcts_with_session_async(
                &state,
                &eval,
                &cfg,
                &mut rng,
                Some(&mut sessions[actor]),
            ));
            decisions += 1;
            let pm = SessionPrevMeta::capture(&state);
            apply_action_mut(&mut state, sr.chosen_action).expect("apply");
            sessions[actor].advance_after_action_meta(pm, sr.chosen_action, &state);
            sessions[1 - actor].clear();
        }
        let tot = *eval.total.borrow();
        let h_dec = *eval.hits_decision.borrow();
        let h_game = *eval.hits_game.borrow();
        let coll = *eval.state_only_collisions.borrow();
        eprintln!(
            "[probe {label}] decisions={decisions} total_leaves={tot} ({:.1}/dec) | per_decision_hits={h_dec} ({:.1}%) | per_game_hits={h_game} ({:.1}%) | state_only_collisions={coll}",
            tot as f64 / decisions.max(1) as f64,
            100.0 * h_dec as f64 / tot.max(1) as f64,
            100.0 * h_game as f64 / tot.max(1) as f64
        );
    }
}

#[test]
#[ignore = "manual CPU per-leaf micro-profiler"]
fn profile_cpu_mcts_leaf_breakdown() {
    use lablife_ai::encoder::{encode_state_and_actions_legal, get_candidate_actions};
    use lablife_rules::engine::{apply_action_mut, create_game};
    use lablife_rules::types::{GamePhase, HazardMoveMode, RulesetConfig, TurnOrderMode};
    use std::time::Instant;

    let mut rs = RulesetConfig::canonical();
    rs.match_points = 3;
    rs.mismatch_points = 0;
    rs.void_points = -1;
    rs.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    rs.hazard_move_mode = HazardMoveMode::Ricochet;

    let mut rng = 0x51A7_9999u32;
    let mut ns_cands = 0u128;
    let mut ns_encode = 0u128;
    let mut ns_clone_apply = 0u128;
    let mut n_leaves = 0u64;
    let mut n_playcard = 0u64;
    let mut ns_cands_pc = 0u128;
    let mut ns_encode_pc = 0u128;
    let mut sum_k = 0u64;

    for g in 0..40 {
        let mut st = create_game(&format!("prof-{g}"), 4, 18, rs.clone(), None).expect("game");
        for _ in 0..250 {
            if matches!(st.phase, GamePhase::GameOver { .. }) {
                break;
            }
            let is_pc = matches!(st.phase, GamePhase::PlayCard { .. });
            let t0 = Instant::now();
            let cands = get_candidate_actions(&st, &mut rng);
            let dt_c = t0.elapsed().as_nanos();
            ns_cands += dt_c;
            if is_pc {
                ns_cands_pc += dt_c;
                n_playcard += 1;
            }

            let t1 = Instant::now();
            let (_sf, af) = encode_state_and_actions_legal(&st, &cands);
            let dt_e = t1.elapsed().as_nanos();
            ns_encode += dt_e;
            if is_pc {
                ns_encode_pc += dt_e;
            }
            sum_k += af.len() as u64;
            n_leaves += 1;

            let pick = cands[(rng as usize) % cands.len()];
            rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let t2 = Instant::now();
            let mut next = st.clone();
            apply_action_mut(&mut next, pick).expect("apply");
            ns_clone_apply += t2.elapsed().as_nanos();
            st = next;
        }
    }
    let nf = n_leaves.max(1) as f64;
    let npc = n_playcard.max(1) as f64;
    eprintln!(
        "[cpu-prof] {n_leaves} leaves (mean K={:.1}, PlayCard={n_playcard} {:.0}%): cands={:.1}us | encode={:.1}us | clone+apply={:.1}us | TOTAL={:.1}us/leaf",
        sum_k as f64 / nf,
        100.0 * npc / nf,
        ns_cands as f64 / nf / 1000.0,
        ns_encode as f64 / nf / 1000.0,
        ns_clone_apply as f64 / nf / 1000.0,
        (ns_cands + ns_encode + ns_clone_apply) as f64 / nf / 1000.0,
    );
    eprintln!(
        "[cpu-prof] PlayCard only: cands={:.1}us | encode={:.1}us",
        ns_cands_pc as f64 / npc / 1000.0,
        ns_encode_pc as f64 / npc / 1000.0,
    );
}

#[test]
fn wave3_encoder_fast_paths_bit_exact_and_illegal_action_oracle() {
    use lablife_ai::encoder::{encode_actions, encode_actions_legal, get_candidate_actions};
    use lablife_ai::heuristic::{
        count_board_goal_matches, evaluate_move_outlook, measure_safe_runway,
        opponent_threat_weight,
    };
    use lablife_rules::engine::{
        apply_action, apply_action_mut, create_game, get_acting_player_index, get_legal_actions,
        shares_power_with_goal,
    };
    use lablife_rules::types::{
        CommandMode, DeadlockMode, Facing, GameAction, GamePhase, HazardMoveMode, KnowHowMode,
        LuckMode, OverdriveMode, Power, RulesetConfig, SanctuaryMode, TurnOrderMode, VoidBehavior,
    };

    // Exercises canonical DrawTie, PositionalOnly Command, BonusMatchPoint Overdrive + Luck,
    // Sanctuary, Curiosity, Charm, Greed, TrimHand, and arbitrary illegal public-API calls!
    let mut configs = Vec::new();
    {
        let mut r = RulesetConfig::canonical();
        r.match_points = 3;
        r.mismatch_points = -1;
        r.dead_end_penalty = -1;
        r.void_points = -1;
        r.deadlock_mode = DeadlockMode::DrawTie;
        r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
        r.command_mode = CommandMode::PositionalOnly;
        r.overdrive_mode = OverdriveMode::BonusMatchPoint;
        r.luck_mode = LuckMode::Draw2Keep3;
        r.know_how_mode = KnowHowMode::Sanctuary;
        r.sanctuary_mode = SanctuaryMode::SelfAndPerimeter;
        r.hazard_move_mode = HazardMoveMode::Ricochet;
        r.void_behavior = VoidBehavior::OptionalSwap;
        configs.push((4usize, r));
    }
    {
        let mut r = RulesetConfig::canonical();
        r.match_points = 3;
        r.deadlock_mode = DeadlockMode::DrawTie;
        r.turn_order_mode = TurnOrderMode::MoveThenPlay;
        r.luck_mode = LuckMode::Draw3Keep3;
        r.overdrive_mode = OverdriveMode::BonusMatchPoint;
        configs.push((3usize, r));
    }
    {
        let mut r = RulesetConfig::canonical();
        r.match_points = 3;
        r.deadlock_mode = DeadlockMode::DrawTie;
        r.turn_order_mode = TurnOrderMode::PlayThenMove;
        r.know_how_mode = KnowHowMode::RemoveAndDraw;
        r.infinite_playmat = true;
        r.board_radius_limit = Some(lablife_rules::hex::INFINITE_PLAYMAT_RADIUS);
        r.playmat_rim_mode = lablife_rules::types::PlaymatRimMode::Half9Loops;
        configs.push((4usize, r));
    }
    {
        let mut r = RulesetConfig::canonical();
        r.match_points = 3;
        r.mismatch_points = 0;
        r.void_points = -1;
        r.deadlock_mode = DeadlockMode::DrawTie;
        r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
        r.deviance_mode = lablife_rules::types::DevianceMode::Sanctuary;
        r.sanctuary_mode = SanctuaryMode::PerimeterAndInhabitants;
        r.know_how_mode = KnowHowMode::RemoveAndDraw;
        configs.push((2usize, r));
    }

    let mut checked_actions = 0usize;
    let mut rng = 0x9182_7364u32;

    for (ci, (np, rs)) in configs.into_iter().enumerate() {
        for gi in 0..4 {
            let mut state = create_game(&format!("w3-oracle-{ci}-{gi}"), np, 14, rs.clone(), None)
                .expect("valid game");
            for _step in 0..160 {
                if matches!(state.phase, GamePhase::GameOver { .. }) {
                    break;
                }
                let actor_id = get_acting_player_index(&state).expect("actor");
                let ai = actor_id as usize;
                let legal_actions = get_candidate_actions(&state, &mut rng);
                let enc_legal = encode_actions_legal(&state, &legal_actions);
                // Also inject intentionally ILLEGAL actions (including out-of-range rotation=7,
                // inhabited coords, self-swaps, and unreachable Stealth) to test public-API parity!
                let mut actions = legal_actions.clone();
                let my_coord = state.players[ai]
                    .explorer
                    .map_or(lablife_rules::types::HexCoord::ORIGIN, |e| e.pos.coord);
                actions.push(GameAction::DiscardHandCard { card_id: 1 });
                actions.push(GameAction::PowerCuriosity { facing: Facing::In });
                actions.push(GameAction::PowerCharm {
                    target_player_id: ((ai + 1) % np) as u8,
                    facing: Facing::Out,
                });
                actions.push(GameAction::PowerSanctuary {
                    protect_perimeter: true,
                });
                actions.push(GameAction::PowerCommand {
                    target_player_id: ((ai + 1) % np) as u8,
                });
                actions.push(GameAction::PowerLogic {
                    coord: my_coord,
                    rotation: 7,
                });
                actions.push(GameAction::PowerDeviance {
                    coord_a: my_coord,
                    coord_b: my_coord,
                    rotation_a: 7,
                    rotation_b: 0,
                });
                actions.push(GameAction::PowerKnowHow { coord: my_coord });
                actions.push(GameAction::PlayCard {
                    card_id: 1,
                    coord: my_coord,
                    rotation: 7,
                });

                let enc_pub = encode_actions(&state, &actions);
                // Verify legal fast-path encoder matches public safe encoder bit-for-bit on ALL legal actions!
                for (li, (a_leg, a_pub)) in enc_legal.iter().zip(enc_pub.iter()).enumerate() {
                    for d in 0..lablife_ai::encoder::ACTION_DIM {
                        assert!(
                            (a_leg[d] - a_pub[d]).abs() <= 1e-6,
                            "encode_actions_legal vs encode_actions drift at cfg={ci} g={gi} act={:?} dim={d}: {} vs {}",
                            legal_actions[li],
                            a_leg[d],
                            a_pub[d]
                        );
                    }
                }
                let enc = enc_pub;
                let steps = lablife_rules::types::STEPS_PER_MOVE;
                let target = state.effective_target_points().max(1) as f32;
                let mut scores_before = [0i16; 6];
                let mut outlook_before = [0.0f32; 6];
                let mut runway_before = [0.0f32; 6];
                let mut matches_before = [0.0f32; 6];
                let mut opp_weights = [0.0f32; 6];
                let mut opp_list: Vec<(u8, f32)> = Vec::new();
                for p in &state.players {
                    let pi = p.id as usize;
                    scores_before[pi] = p.score;
                    if let Some(ex) = p.explorer {
                        outlook_before[pi] =
                            evaluate_move_outlook(&state, p.id, ex, steps, true, 2);
                        runway_before[pi] = measure_safe_runway(&state, ex, steps) as f32;
                    }
                    matches_before[pi] = count_board_goal_matches(&state, p) as f32;
                    if p.id != actor_id {
                        let w = opponent_threat_weight(&state, p, state.players[ai].score);
                        opp_weights[pi] = w;
                        opp_list.push((p.id, w));
                    }
                }
                opp_list.sort_by(|x, y| y.1.total_cmp(&x.1));
                let t1_opt = opp_list.first().map(|x| x.0);
                let t2_opt = opp_list.get(1).map(|x| x.0);
                let opp_w_sum: f32 = opp_list.iter().map(|x| x.1).sum();
                let inv_opp_w = if opp_w_sum > 1e-6 {
                    1.0 / opp_w_sum
                } else {
                    0.0
                };

                for (idx, &act) in actions.iter().enumerate() {
                    // Check every newly fast-pathed action type + illegal injections!
                    let check_this = matches!(
                        act,
                        GameAction::ChooseTurnOrder { .. }
                            | GameAction::ChoosePower { .. }
                            | GameAction::PowerGusto
                            | GameAction::PowerCommand { .. }
                            | GameAction::PowerFaith { .. }
                            | GameAction::PowerWit { .. }
                            | GameAction::PowerLust { .. }
                            | GameAction::PowerGreed
                            | GameAction::PowerSanctuary { .. }
                            | GameAction::DeclinePower
                            | GameAction::PowerFizzle
                            | GameAction::DiscardHandCard { .. }
                            | GameAction::PowerCuriosity { .. }
                            | GameAction::PowerCharm { .. }
                            | GameAction::PowerLogic { .. }
                            | GameAction::PowerBrawn { .. }
                            | GameAction::PowerDeviance { .. }
                            | GameAction::PowerKnowHow { .. }
                            | GameAction::PowerCreativity { .. }
                            | GameAction::PowerStealth { .. }
                    );
                    if !check_this {
                        continue;
                    }
                    checked_actions += 1;
                    let mut expected_46_68 = [0.0f32; 22];
                    let mut expected_91_94 = [0.0f32; 3];
                    if let Ok(next) = apply_action(&state, act) {
                        if let GamePhase::GameOver { winner_ids, .. } = &next.phase {
                            if winner_ids.contains(&actor_id) {
                                expected_46_68[0] = 1.0;
                            } else if winner_ids.is_empty() {
                                expected_46_68[2] = 1.0;
                            } else {
                                expected_46_68[1] = 1.0;
                            }
                        }
                        let me_after = &next.players[ai];
                        let my_goal_blind = me_after.goal_card_id != state.players[ai].goal_card_id;
                        expected_46_68[3] =
                            ((me_after.score - scores_before[ai]) as f32 / target).clamp(-1.0, 1.0);
                        let my_rw_after = me_after
                            .explorer
                            .map_or(0.0, |ex| measure_safe_runway(&next, ex, steps) as f32);
                        expected_46_68[5] =
                            ((my_rw_after - runway_before[ai]) / 5.0).clamp(-1.0, 1.0);
                        if !my_goal_blind {
                            let my_out_after = me_after.explorer.map_or(0.0, |ex| {
                                evaluate_move_outlook(&next, actor_id, ex, steps, true, 2)
                            });
                            let my_m_after = count_board_goal_matches(&next, me_after) as f32;
                            expected_46_68[4] =
                                ((my_out_after - outlook_before[ai]) / 5.0).clamp(-1.5, 1.5);
                            expected_46_68[6] =
                                ((my_m_after - matches_before[ai]) / 5.0).clamp(-1.0, 1.0);
                        }
                        let mut w_sd = 0.0f32;
                        let mut w_od = 0.0f32;
                        let mut w_rd = 0.0f32;
                        for p_after in &next.players {
                            if p_after.id == actor_id {
                                continue;
                            }
                            let pi = p_after.id as usize;
                            let sd = ((p_after.score - scores_before[pi]) as f32 / target)
                                .clamp(-1.0, 1.0);
                            let rw_after = p_after
                                .explorer
                                .map_or(0.0, |ex| measure_safe_runway(&next, ex, steps) as f32);
                            let rd = ((rw_after - runway_before[pi]) / 5.0).clamp(-1.0, 1.0);
                            let out_after = p_after.explorer.map_or(0.0, |ex| {
                                evaluate_move_outlook(&next, p_after.id, ex, steps, true, 2)
                            });
                            let od = ((out_after - outlook_before[pi]) / 5.0).clamp(-1.5, 1.5);
                            let md = ((count_board_goal_matches(&next, p_after) as f32
                                - matches_before[pi])
                                / 5.0)
                                .clamp(-1.0, 1.0);
                            let w = opp_weights[pi];
                            w_sd += w * sd;
                            w_od += w * od;
                            w_rd += w * rd;
                            if Some(p_after.id) == t1_opt {
                                expected_46_68[7] = sd;
                                expected_46_68[8] = od;
                                expected_46_68[9] = rd;
                                expected_46_68[10] = md;
                            } else if Some(p_after.id) == t2_opt {
                                expected_46_68[11] = sd;
                                expected_46_68[12] = od;
                                expected_46_68[13] = rd;
                                expected_46_68[14] = md;
                            }
                        }
                        expected_46_68[15] = (w_sd * inv_opp_w).clamp(-1.0, 1.0);
                        expected_46_68[16] = (w_od * inv_opp_w).clamp(-1.5, 1.5);
                        expected_46_68[17] = (w_rd * inv_opp_w).clamp(-1.0, 1.0);
                        if matches!(act, GameAction::PowerFizzle) {
                            expected_46_68[21] = -1.0;
                        }
                        if matches!(act, GameAction::DiscardHandCard { .. })
                            && !me_after.hand.is_empty()
                        {
                            let mut hm = 0.0f32;
                            let mut pmask = 0u16;
                            let mut hexits = 0.0f32;
                            for &cid in &me_after.hand {
                                if shares_power_with_goal(&next, me_after, cid) {
                                    hm += 1.0;
                                }
                                let c = next.card(cid);
                                pmask |= c.power_mask();
                                for t in c.tiles {
                                    if t.has_outer_portal() {
                                        hexits += 1.0;
                                    }
                                }
                            }
                            let hlen = me_after.hand.len() as f32;
                            expected_91_94[0] = (hm / hlen).clamp(0.0, 1.0);
                            expected_91_94[1] =
                                (pmask.count_ones() as f32 / (hlen * 2.0)).clamp(0.0, 1.0);
                            expected_91_94[2] = (hexits / (hlen * 6.0)).clamp(0.0, 1.0);
                        }
                    }
                    assert_eq!(
                        &enc[idx][46..68],
                        &expected_46_68,
                        "fast-path delta mismatch for {act:?} in phase {:?}",
                        state.phase
                    );
                    assert_eq!(
                        &enc[idx][91..94],
                        &expected_91_94,
                        "fast-path trim-hand mismatch for {act:?} in phase {:?}",
                        state.phase
                    );
                }

                // Prefer Power::Luck / Command / Curiosity / Charm / Greed when offered for high coverage
                let legal = get_legal_actions(&state, 360);
                let pick = legal
                    .iter()
                    .copied()
                    .find(|a| {
                        matches!(
                            a,
                            GameAction::ChoosePower {
                                power: Power::Luck
                                    | Power::Command
                                    | Power::Curiosity
                                    | Power::Charm
                                    | Power::Greed
                                    | Power::KnowHow
                            }
                        )
                    })
                    .unwrap_or_else(|| {
                        let c = legal[(rng as usize) % legal.len()];
                        rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        c
                    });
                apply_action_mut(&mut state, pick).expect("apply valid action");
            }
        }
    }
    assert!(
        checked_actions >= 2000,
        "too few actions checked: {checked_actions}"
    );
}

#[test]
fn fresh_hex_and_goal_swap_modes_preserve_120_card_invariants_and_semantics() {
    use lablife_ai::simulate::run_heuristic_simulation;
    use lablife_rules::types::{FreshHexMode, GoalSwapMode, VoidBehavior};

    for fresh_mode in [
        FreshHexMode::Off,
        FreshHexMode::OncePerTurn,
        FreshHexMode::ExcludeTurnStart,
    ] {
        for swap_mode in [
            GoalSwapMode::BlindTop,
            GoalSwapMode::Draw2Pick1,
            GoalSwapMode::Crossroads3,
        ] {
            let mut rs = RulesetConfig::canonical();
            rs.fresh_hex_mode = fresh_mode;
            rs.goal_swap_mode = swap_mode;
            rs.void_behavior = VoidBehavior::OptionalSwap;

            let g0 = create_game("inv-check-0", 3, 16, rs.clone(), None).expect("create_game");
            assert!(
                lablife_rules::engine::validate_invariants(&g0).is_empty(),
                "initial invariant violation for {fresh_mode:?}/{swap_mode:?}"
            );
            if swap_mode == GoalSwapMode::Crossroads3 {
                assert_eq!(g0.crossroads_cards.len(), 3);
            } else {
                assert_eq!(g0.crossroads_cards.len(), 0);
            }

            let rep = run_heuristic_simulation(
                "fresh-swap-check",
                "inv-seed",
                6,
                &[AiDifficulty::Hard, AiDifficulty::Medium],
                16,
                &rs,
                None,
                1600,
                true,
            )
            .expect("run_heuristic_simulation");
            assert_eq!(
                rep.invariant_violation_count, 0,
                "invariant violations in {fresh_mode:?}/{swap_mode:?}"
            );
            assert_eq!(rep.completed_games, 6);
        }
    }
}

#[test]
fn encoded_leaf_hash_zero_collisions_and_determinization_invariant() {
    use lablife_ai::encoder::{encode_state_and_actions_legal, get_candidate_actions};
    use lablife_ai::mcts::{determinize_hidden_info, hash_encoded_leaf_128};
    use lablife_rules::engine::{apply_action_mut, create_game, get_acting_player_index};
    use lablife_rules::types::{
        CommandMode, FreshHexMode, GamePhase, GoalSwapMode, HazardMoveMode, LuckMode,
        RulesetConfig, TurnOrderMode, VoidBehavior,
    };
    use std::collections::HashMap;
    type EncodedPair = (
        [f32; lablife_ai::encoder::STATE_DIM],
        Vec<[f32; lablife_ai::encoder::ACTION_DIM]>,
    );

    let mut rs = RulesetConfig::canonical();
    rs.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    rs.optional_power = true;
    rs.void_behavior = VoidBehavior::OptionalSwap;
    rs.goal_swap_mode = GoalSwapMode::Draw2Pick1;
    rs.hazard_move_mode = HazardMoveMode::Ricochet;
    rs.luck_mode = LuckMode::TopDeckPower;
    rs.command_mode = CommandMode::HijackScore;
    rs.fresh_hex_mode = FreshHexMode::OncePerTurn;

    let mut state = create_game("obs-hash-test", 4, 18, rs, None).expect("create_game");
    let mut rng = 0xDEAD_BEEFu32;
    let mut seen: HashMap<(u64, u64), EncodedPair> = HashMap::new();
    let mut det_matches = 0usize;

    for _ in 0..220 {
        if matches!(state.phase, GamePhase::GameOver { .. }) {
            break;
        }
        let actor = get_acting_player_index(&state).unwrap_or(state.active_player_index);
        let mut r_c = rng;
        let cand = get_candidate_actions(&state, &mut r_c);
        let (sf, af) = encode_state_and_actions_legal(&state, &cand);
        let key = hash_encoded_leaf_128(&sf, &af);

        if let Some((prev_sf, prev_af)) = seen.get(&key) {
            assert_eq!(prev_sf, &sf, "encoded hash state feature collision!");
            assert_eq!(prev_af, &af, "encoded hash action feature collision!");
        } else {
            seen.insert(key, (sf, af.clone()));
        }

        // Hidden-info determinization must yield the EXACT same encoded tensors and hash!
        let mut r_det = rng ^ 0x5555_AAAA;
        let det = determinize_hidden_info(&state, actor, &mut r_det);
        let mut r_cd = rng;
        let det_cand = get_candidate_actions(&det, &mut r_cd);
        assert_eq!(cand, det_cand);
        let (dsf, daf) = encode_state_and_actions_legal(&det, &det_cand);
        assert_eq!(sf, dsf);
        assert_eq!(af, daf);
        assert_eq!(key, hash_encoded_leaf_128(&dsf, &daf));
        det_matches += 1;

        let pick = (rng as usize) % cand.len();
        apply_action_mut(&mut state, cand[pick]).expect("apply");
        rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    }
    assert!(
        det_matches >= 60,
        "expected >=60 verified steps, got {det_matches}"
    );
}

#[test]
fn hard_beam_is_deterministic_and_choose_power_picks_winning_decline() {
    use lablife_rules::engine::apply_action;
    use lablife_rules::types::GameAction;

    // 1. Determinism: identical PlayCard states + identical RNG seeds produce identical Hard moves.
    let mut state =
        create_game("hard-det-beam", 3, 14, RulesetConfig::canonical(), None).expect("create_game");
    let mut setup_rng = hash_seed("hard-det-setup");
    while !matches!(state.phase, GamePhase::PlayCard { .. })
        && !matches!(state.phase, GamePhase::GameOver { .. })
    {
        let act = choose_ai_action(&state, AiDifficulty::Medium, &mut setup_rng);
        apply_action_mut(&mut state, act).expect("advance to PlayCard");
    }
    assert!(matches!(state.phase, GamePhase::PlayCard { .. }));

    let mut r0 = hash_seed("beam-fixed-seed");
    let expected = choose_ai_action(&state, AiDifficulty::Hard, &mut r0);
    for _ in 0..16 {
        let mut r = hash_seed("beam-fixed-seed");
        let got = choose_ai_action(&state, AiDifficulty::Hard, &mut r);
        assert_eq!(
            got, expected,
            "Hard PlayCard beam search must be 100% deterministic"
        );
        assert_eq!(
            r, r0,
            "Hard PlayCard beam RNG consumption must be 100% deterministic"
        );
    }

    // 2. ChoosePower lookahead: winning DeclinePower (LastLap final seat) must NOT score -Inf!
    let mut rs = RulesetConfig::canonical();
    rs.optional_power = true;
    rs.last_lap_finale = true;
    let mut s = create_game("decline-win-lastlap", 2, 10, rs, None).expect("create_game");
    let mut srng = hash_seed("decline-win-setup");
    while s.turn == 0 && !matches!(s.phase, GamePhase::GameOver { .. }) {
        let act = choose_ai_action(&s, AiDifficulty::Easy, &mut srng);
        apply_action_mut(&mut s, act).expect("setup");
    }
    // Seat 1 is the final seat in a triggered LastLap round and leads 12 vs 5.
    // Declining a power immediately ends the turn -> next_idx == 0 -> Seat 1 wins immediately!
    // Give Seat 1 a played card with two non-winning powers (e.g. Curiosity/Luck or Philosophy/Logic).
    let played = s.players[1].hand.remove(0);
    s.discard_pile.push(played);
    s.active_player_index = 1;
    s.final_round_triggered = true;
    s.turn_moved = true;
    s.turn_played_card = true;
    s.players[0].score = 5;
    s.players[1].score = 12;
    s.phase = GamePhase::ChoosePower {
        played_card_id: played,
        is_greed_bonus: false,
        greed_depth: 0,
        luck_chain: None,
    };
    // Verify DeclinePower actually wins immediately.
    let declined = apply_action(&s, GameAction::DeclinePower).expect("decline");
    assert!(matches!(
        declined.phase,
        GamePhase::GameOver { ref winner_ids, .. } if winner_ids == &[1]
    ));

    let mut choose_rng = hash_seed("decline-win-pick");
    let chosen = choose_ai_action(&s, AiDifficulty::Hard, &mut choose_rng);
    let after = apply_action(&s, chosen).expect("apply chosen power decision");
    // Either DeclinePower directly wins (preferred) or any chosen action must NOT lose/crash.
    if chosen == GameAction::DeclinePower {
        assert!(matches!(after.phase, GamePhase::GameOver { .. }));
    } else {
        // At minimum, confirm DeclinePower itself wasn't mis-scored as -Inf by verifying Hard
        // picks DeclinePower when the played card only offers fizzling/non-winning actions.
        let mut s_forced = s.clone();
        s_forced.players[1].hand.clear();
        s_forced.players[1].explorer = None;
        s_forced.draw_pile.clear();
        s_forced.discard_pile.clear();
        let mut r_f = hash_seed("decline-forced-win");
        assert_eq!(
            choose_ai_action(&s_forced, AiDifficulty::Hard, &mut r_f),
            GameAction::DeclinePower,
            "Hard AI must pick winning DeclinePower when it ends the game in victory"
        );
    }
}

#[test]
fn fast_net_scratch_reuses_buffers_with_bit_exact_consistency_across_varying_k() {
    use lablife_ai::encoder::{ACTION_DIM, STATE_DIM};
    use lablife_ai::fast_net::FastNet;

    let net = FastNet::deterministic_random(2026);
    let make_sf = |seed: usize| -> [f32; STATE_DIM] {
        core::array::from_fn(|i| (((seed * 31 + i) as f32) * 0.037).sin())
    };
    let make_af = |seed: usize, k: usize| -> Vec<[f32; ACTION_DIM]> {
        (0..k)
            .map(|a| core::array::from_fn(|i| (((seed * 17 + a * 13 + i) as f32) * 0.053).cos()))
            .collect()
    };

    let ks = [64usize, 1, 37, 0, 13, 64, 5, 29, 8, 19, 3];
    let sfs: Vec<[f32; STATE_DIM]> = (0..ks.len()).map(make_sf).collect();
    let afs: Vec<Vec<[f32; ACTION_DIM]>> =
        ks.iter().enumerate().map(|(i, &k)| make_af(i, k)).collect();

    // First single-leaf pass across varying K (large -> tiny -> empty -> large)
    let pass1: Vec<_> = sfs
        .iter()
        .zip(afs.iter())
        .map(|(sf, af)| net.evaluate_with_logits(sf, af, 4))
        .collect();

    // Reverse order pass must be 100% bit-exact identical (zero stale scratch leakage!)
    for i in (0..ks.len()).rev() {
        let got = net.evaluate_with_logits(&sfs[i], &afs[i], 4);
        assert_eq!(got.0, pass1[i].0, "single value mismatch at idx {i}");
        assert_eq!(got.1, pass1[i].1, "single logits mismatch at idx {i}");
        assert_eq!(got.2, pass1[i].2, "single priors mismatch at idx {i}");
    }

    // Batched pass crossing MAX_LEAF_BATCH (11 leaves = chunk 8 + chunk 3) matches single pass <= 1e-5
    let slices: Vec<&[[f32; ACTION_DIM]]> = afs.iter().map(Vec::as_slice).collect();
    let batch1 = net.evaluate_batch(&sfs, &slices, 4);
    let batch2 = net.evaluate_batch(&sfs, &slices, 4);
    assert_eq!(batch1, batch2, "repeated evaluate_batch must be bit-exact");
    for i in 0..ks.len() {
        for p in 0..4 {
            assert!(
                (batch1[i].0[p] - pass1[i].0[p]).abs() < 1e-5,
                "batch vs single value drift at idx {i} p={p}"
            );
        }
        assert_eq!(batch1[i].1.len(), pass1[i].1.len());
        for a in 0..batch1[i].1.len() {
            assert!(
                (batch1[i].1[a] - pass1[i].1[a]).abs() < 1e-5,
                "batch vs single logit drift at idx {i} a={a}"
            );
            assert!(
                (batch1[i].2[a] - pass1[i].2[a]).abs() < 1e-5,
                "batch vs single prior drift at idx {i} a={a}"
            );
        }
    }
}

#[test]
#[should_panic(expected = "at most 64 candidate actions")]
fn fast_net_evaluate_rejects_more_than_64_candidate_actions() {
    use lablife_ai::encoder::{ACTION_DIM, MAX_CANDIDATE_ACTIONS, STATE_DIM};
    use lablife_ai::fast_net::FastNet;

    let net = FastNet::deterministic_random(99);
    let sf = [0.0f32; STATE_DIM];
    let af = vec![[0.0f32; ACTION_DIM]; MAX_CANDIDATE_ACTIONS + 1];
    let _ = net.evaluate_with_logits(&sf, &af, 2);
}

#[test]
#[should_panic(expected = "at most 64 candidate actions")]
fn fast_net_evaluate_batch_rejects_more_than_64_candidate_actions() {
    use lablife_ai::encoder::{ACTION_DIM, MAX_CANDIDATE_ACTIONS, STATE_DIM};
    use lablife_ai::fast_net::FastNet;

    let net = FastNet::deterministic_random(101);
    let sfs = [[0.0f32; STATE_DIM]; 2];
    let ok_af = vec![[0.0f32; ACTION_DIM]; 4];
    let bad_af = vec![[0.0f32; ACTION_DIM]; MAX_CANDIDATE_ACTIONS + 1];
    let slices: [&[[f32; ACTION_DIM]]; 2] = [ok_af.as_slice(), bad_af.as_slice()];
    let _ = net.evaluate_batch(&sfs, &slices, 2);
}

#[test]
fn fast_net_from_bytes_rejects_malformed_llnn_and_laz4_envelopes() {
    use lablife_ai::encoder::{ACTION_DIM, MP_ENCODER_HASH, RULE_DIM, STATE_DIM};
    use lablife_ai::fast_net::{
        ACTION_HIDDEN_DIM, FastNet, HIDDEN_DIM, LlnnHeader, ModelFamily, NUM_RES_BLOCKS,
        RULE_HIDDEN_DIM,
    };

    let net = FastNet::deterministic_random(7);
    let valid_llnn = net.to_bytes();
    assert!(
        FastNet::from_bytes(&valid_llnn).is_ok(),
        "positive control: serialized LLNN must parse"
    );

    // Synthesize matching LAZ4 buffer (4-byte magic + 7 u32 dims + shared layer payload)
    let payload = &valid_llnn[LlnnHeader::BYTE_LEN..];
    let mut valid_laz4 = Vec::with_capacity(32 + payload.len());
    valid_laz4.extend_from_slice(b"LAZ4");
    for d in [
        RULE_DIM,
        STATE_DIM,
        ACTION_DIM,
        HIDDEN_DIM,
        RULE_HIDDEN_DIM,
        ACTION_HIDDEN_DIM,
        NUM_RES_BLOCKS,
    ] {
        valid_laz4.extend_from_slice(&(d as u32).to_le_bytes());
    }
    valid_laz4.extend_from_slice(payload);
    assert!(
        FastNet::from_bytes(&valid_laz4).is_ok(),
        "positive control: synthesized LAZ4 must parse"
    );

    // 1. Empty, tiny, and wrong magic buffers
    assert!(FastNet::from_bytes(&[]).is_err());
    assert!(FastNet::from_bytes(&[0x4c, 0x4c]).is_err());
    let mut wrong_magic = valid_llnn[..64].to_vec();
    wrong_magic[0..4].copy_from_slice(b"BAD!");
    assert!(FastNet::from_bytes(&wrong_magic).is_err());

    // 2. Truncated LLNN and LAZ4 headers & payloads
    for trunc in [
        12usize,
        31,
        LlnnHeader::BYTE_LEN,
        1024,
        valid_llnn.len() - 1,
    ] {
        assert!(
            FastNet::from_bytes(&valid_llnn[..trunc]).is_err(),
            "truncated LLNN at {trunc} must fail"
        );
    }
    for trunc in [12usize, 28, 32, 1024, valid_laz4.len() - 1] {
        assert!(
            FastNet::from_bytes(&valid_laz4[..trunc]).is_err(),
            "truncated LAZ4 at {trunc} must fail"
        );
    }

    // 3. Trailing bytes appended to valid LLNN and LAZ4
    let mut trailing_llnn = valid_llnn.clone();
    trailing_llnn.push(0);
    assert!(FastNet::from_bytes(&trailing_llnn).is_err());

    let mut trailing_laz4 = valid_laz4.clone();
    trailing_laz4.push(0);
    assert!(FastNet::from_bytes(&trailing_laz4).is_err());

    // 4. Wrong encoder_hash in LLNN header (bytes 40..48)
    let mut wrong_hash = valid_llnn.clone();
    let bad_hash = MP_ENCODER_HASH ^ 0x1;
    wrong_hash[40..48].copy_from_slice(&bad_hash.to_le_bytes());
    let hash_err = FastNet::from_bytes(&wrong_hash).expect_err("wrong encoder_hash must fail");
    assert!(
        hash_err.to_string().contains("hash"),
        "expected encoder hash mismatch message, got: {hash_err}"
    );

    // 5. Wrong ModelFamily in LLNN header (bytes 8..12)
    let mut wrong_fam = valid_llnn.clone();
    wrong_fam[8..12].copy_from_slice(&(ModelFamily::SoloAz as u32).to_le_bytes());
    assert!(FastNet::from_bytes(&wrong_fam).is_err());

    // 6. Mismatched block count and hidden/state/action dims in LLNN (bytes 12..40) and LAZ4 (bytes 4..32)
    for (field_idx, bad_val) in [
        (0usize, (RULE_DIM + 4) as u32),
        (1, (STATE_DIM + 4) as u32),
        (2, 99u32),
        (3, 256u32),
        (6, (NUM_RES_BLOCKS - 1) as u32),
    ] {
        let mut bad_llnn = valid_llnn.clone();
        let off = 12 + field_idx * 4;
        bad_llnn[off..off + 4].copy_from_slice(&bad_val.to_le_bytes());
        assert!(
            FastNet::from_bytes(&bad_llnn).is_err(),
            "LLNN dim field {field_idx} = {bad_val} must fail"
        );

        let mut bad_laz4 = valid_laz4.clone();
        let laz_off = 4 + field_idx * 4;
        bad_laz4[laz_off..laz_off + 4].copy_from_slice(&bad_val.to_le_bytes());
        assert!(
            FastNet::from_bytes(&bad_laz4).is_err(),
            "LAZ4 dim field {field_idx} = {bad_val} must fail"
        );
    }

    // 7. Corrupt inner layer dims right after valid LLNN header (rule_fc out_dim tampered)
    let mut bad_inner = valid_llnn.clone();
    let rule_fc_off = LlnnHeader::BYTE_LEN;
    bad_inner[rule_fc_off + 4..rule_fc_off + 8]
        .copy_from_slice(&((RULE_HIDDEN_DIM + 1) as u32).to_le_bytes());
    assert!(FastNet::from_bytes(&bad_inner).is_err());

    // 8. Inject NaN and Inf into f16 weights and f32 biases inside full LLNN & LAZ4 envelopes
    // Layout of rule_fc at payload_offset: [in_dim: u32][out_dim: u32][w_t: f16 * (in*out)][b: f32 * out]
    let w_rel = 8usize;
    let b_rel = 8 + RULE_DIM * RULE_HIDDEN_DIM * 2;
    let f16_nan: u16 = 0x7E00;
    let f16_inf: u16 = 0x7C00;

    for (label, base, payload_off) in [
        ("LLNN", &valid_llnn, LlnnHeader::BYTE_LEN),
        ("LAZ4", &valid_laz4, 32usize),
    ] {
        let mut nan_w = base.clone();
        nan_w[payload_off + w_rel..payload_off + w_rel + 2].copy_from_slice(&f16_nan.to_le_bytes());
        assert!(
            FastNet::from_bytes(&nan_w).is_err(),
            "{label}: f16 NaN weight must be rejected"
        );

        let mut inf_w = base.clone();
        inf_w[payload_off + w_rel..payload_off + w_rel + 2].copy_from_slice(&f16_inf.to_le_bytes());
        assert!(
            FastNet::from_bytes(&inf_w).is_err(),
            "{label}: f16 Inf weight must be rejected"
        );

        let mut nan_b = base.clone();
        nan_b[payload_off + b_rel..payload_off + b_rel + 4]
            .copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(
            FastNet::from_bytes(&nan_b).is_err(),
            "{label}: f32 NaN bias must be rejected"
        );

        let mut inf_b = base.clone();
        inf_b[payload_off + b_rel..payload_off + b_rel + 4]
            .copy_from_slice(&f32::NEG_INFINITY.to_le_bytes());
        assert!(
            FastNet::from_bytes(&inf_b).is_err(),
            "{label}: f32 -Inf bias must be rejected"
        );
    }

    // 9. Inject invalid LayerNorm eps (0.0) into in_ln inside full LLNN envelope
    let mut prefix = Vec::new();
    net.rule_fc.write_bytes_f16(&mut prefix);
    net.in_fc.write_bytes_f16(&mut prefix);
    let in_ln_eps_off = LlnnHeader::BYTE_LEN + prefix.len() + 4; // skip dim: u32
    let mut bad_eps = valid_llnn;
    bad_eps[in_ln_eps_off..in_ln_eps_off + 4].copy_from_slice(&0.0f32.to_le_bytes());
    assert!(
        FastNet::from_bytes(&bad_eps).is_err(),
        "LLNN: LayerNorm eps=0.0 must be rejected"
    );
}

#[test]
fn mcts_session_invalidates_cached_subtree_on_state_and_auto_step_divergences() {
    use lablife_ai::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM, encode_state};
    use lablife_ai::heuristic::count_board_matches_for_card;
    use lablife_ai::mcts::{
        AsyncLeafEvaluator, EvalOutput, MctsConfig, MctsSession, run_mcts_with_session_async,
    };
    use lablife_rules::engine::{apply_action, get_legal_actions};
    use lablife_rules::graph::{StepOutcome, get_all_board_tiles, step_explorer};
    use lablife_rules::types::{
        ExplorerState, Facing, GameAction, GoalSwapMode, TurnOrderChoice, TurnOrderMode,
        VoidBehavior,
    };
    use std::cell::RefCell;

    fn block_on_ready<F: core::future::Future>(f: F) -> F::Output {
        use core::task::{Context, Poll, Waker};
        let mut cx = Context::from_waker(Waker::noop());
        let mut pinned = core::pin::pin!(f);
        match pinned.as_mut().poll(&mut cx) {
            Poll::Ready(v) => v,
            Poll::Pending => panic!("expected immediate future"),
        }
    }

    struct SpyEvaluator {
        seen_states: RefCell<Vec<[f32; STATE_DIM]>>,
        total_leaves: RefCell<usize>,
        bias_slot0: bool,
    }

    impl SpyEvaluator {
        fn new(bias_slot0: bool) -> Self {
            Self {
                seen_states: RefCell::new(Vec::new()),
                total_leaves: RefCell::new(0),
                bias_slot0,
            }
        }

        fn reset(&self) {
            self.seen_states.borrow_mut().clear();
            *self.total_leaves.borrow_mut() = 0;
        }

        fn saw_state(&self, sf: &[f32; STATE_DIM]) -> bool {
            self.seen_states.borrow().iter().any(|s| {
                s.iter()
                    .zip(sf.iter())
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            })
        }

        fn total_leaves(&self) -> usize {
            *self.total_leaves.borrow()
        }
    }

    impl AsyncLeafEvaluator<STATE_DIM, ACTION_DIM> for SpyEvaluator {
        type Output = EvalOutput;

        fn eval_batch<'a>(
            &'a self,
            states: &'a [[f32; STATE_DIM]],
            actions: &'a [&'a [[f32; ACTION_DIM]]],
            player_count: usize,
        ) -> impl core::future::Future<Output = Vec<EvalOutput>> + 'a {
            let mut seen = self.seen_states.borrow_mut();
            let mut total = self.total_leaves.borrow_mut();
            let eq = 1.0 / (player_count.max(1) as f32);
            let mut v = [0.0f32; MAX_PLAYERS];
            for slot in v.iter_mut().take(player_count) {
                *slot = eq;
            }
            let out: Vec<EvalOutput> = states
                .iter()
                .zip(actions.iter())
                .map(|(sf, af)| {
                    seen.push(*sf);
                    *total += 1;
                    let k = af.len();
                    let mut logits = vec![0.0f32; k];
                    let mut priors = vec![if k > 0 { 1.0 / (k as f32) } else { 0.0 }; k];
                    if self.bias_slot0 && k >= 2 {
                        logits[0] = 6.0;
                        priors.fill(0.05 / ((k - 1) as f32));
                        priors[0] = 0.95;
                    }
                    (v, logits, priors)
                })
                .collect();
            async move { out }
        }
    }

    let cfg = MctsConfig::from_strategy(
        lablife_ai::mcts::SearchStrategy::Puct {
            simulations: 16,
            determinizations: 1,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.0,
            temperature: 0.0,
            prune_policy_target: false,
        },
        false,
    );

    let spy = SpyEvaluator::new(false);

    // Build a clean multi-action PlayCard state with Crossroads3 + OptionalSwap active.
    let mut rs = RulesetConfig::canonical();
    rs.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    rs.void_behavior = VoidBehavior::OptionalSwap;
    rs.goal_swap_mode = GoalSwapMode::Crossroads3;

    let mut base = create_game("mcts-sess-neg", 2, 14, rs, None).expect("valid game");
    let mut setup_rng = hash_seed("mcts-sess-neg-setup");
    while !matches!(base.phase, GamePhase::ChooseTurnOrder)
        && !matches!(base.phase, GamePhase::GameOver { .. })
    {
        let act = choose_ai_action(&base, AiDifficulty::Medium, &mut setup_rng);
        apply_action_mut(&mut base, act).expect("setup step");
    }
    assert!(matches!(base.phase, GamePhase::ChooseTurnOrder));
    let actor = get_acting_player_index(&base).expect("actor") as usize;
    let opp = 1 - actor;

    // Advance into a multi-action PlayCard state for direct state-mutation invalidation checks.
    let play_state = apply_action(
        &base,
        GameAction::ChooseTurnOrder {
            order: TurnOrderChoice::PlayFirst,
        },
    )
    .expect("enter PlayCard");
    assert!(matches!(play_state.phase, GamePhase::PlayCard { .. }));
    assert!(get_legal_actions(&play_state, 8).len() >= 2);

    // Helper: prime a fresh session on `play_state`, assert positive cache HIT on identical state,
    // then run on `mutated` and assert full cache MISS (root re-evaluated!).
    let assert_mutated_invalidates =
        |label: &str, mutate: &dyn Fn(&mut lablife_rules::GameState)| {
            let mut sess_hit = MctsSession::new();
            let mut rng_prime = 0x1111_2222u32;
            spy.reset();
            let _ = block_on_ready(run_mcts_with_session_async(
                &play_state,
                &spy,
                &cfg,
                &mut rng_prime,
                Some(&mut sess_hit),
            ));
            let base_sf = encode_state(&play_state);
            assert!(
                spy.saw_state(&base_sf),
                "{label}: priming search must evaluate root"
            );

            // Positive control: unmutated state skips root eval cleanly (cache HIT).
            spy.reset();
            let mut rng_hit = 0x3333_4444u32;
            let _ = block_on_ready(run_mcts_with_session_async(
                &play_state,
                &spy,
                &cfg,
                &mut rng_hit,
                Some(&mut sess_hit),
            ));
            assert!(
                !spy.saw_state(&base_sf),
                "{label}: positive control must reuse cached root without re-evaluating it"
            );

            // Negative test: fresh primed session queried with mutated state MUST reset subtree & re-eval root!
            let mut sess_miss = MctsSession::new();
            let mut rng_p2 = 0x1111_2222u32;
            let _ = block_on_ready(run_mcts_with_session_async(
                &play_state,
                &spy,
                &cfg,
                &mut rng_p2,
                Some(&mut sess_miss),
            ));

            let mut mutated = play_state.clone();
            mutate(&mut mutated);
            assert_eq!(
                mutated.draw_pile.len(),
                play_state.draw_pile.len(),
                "{label}: draw_pile.len() must stay unchanged"
            );
            assert_eq!(
                mutated.discard_pile.len(),
                play_state.discard_pile.len(),
                "{label}: discard_pile.len() must stay unchanged"
            );

            let mut_sf = encode_state(&mutated);
            spy.reset();
            let mut rng_miss = 0x5555_6666u32;
            let _ = block_on_ready(run_mcts_with_session_async(
                &mutated,
                &spy,
                &cfg,
                &mut rng_miss,
                Some(&mut sess_miss),
            ));
            assert!(
                spy.saw_state(&mut_sf),
                "{label}: mutated state MUST invalidate cached subtree and re-evaluate root"
            );
            assert!(
                spy.total_leaves() >= 2,
                "{label}: invalidated session must run fresh search (saw {} leaves)",
                spy.total_leaves()
            );
        };

    // (b) Opponent goal swap (matching draw_len/discard_len) invalidates cached subtree
    assert_mutated_invalidates("opponent-goal-swap", &|st| {
        let old_goal = st.players[opp].goal_card_id.expect("opp goal");
        let replacement = st.draw_pile[0];
        assert_ne!(old_goal, replacement);
        st.players[opp].goal_card_id = Some(replacement);
        st.draw_pile[0] = old_goal;
    });

    // (c1) Board mutation (rotating a placed card) with matching draw_len/discard_len
    assert_mutated_invalidates("board-rotation-mutation", &|st| {
        let coord = *st.board.keys().next().expect("at least one board card");
        let placed = st.board.get_mut(&coord).expect("placed card");
        placed.rotation = (placed.rotation + 1) % 6;
    });

    // (c2) Shield mutations (`ward_until_turn` & `perimeter_shield_until_turn`) with matching piles
    assert_mutated_invalidates("ward-shield-mutation", &|st| {
        st.players[actor].ward_until_turn = st.players[actor].ward_until_turn.wrapping_add(3);
    });
    assert_mutated_invalidates("perimeter-shield-mutation", &|st| {
        st.players[opp].perimeter_shield_until_turn =
            st.players[opp].perimeter_shield_until_turn.wrapping_add(3);
    });

    // (d) Turn-telemetry field mismatches (all 7 newly enforced fields in public_and_actor_state_eq)
    assert_mutated_invalidates("telemetry-armageddons", &|st| {
        st.telemetry.armageddons += 1;
    });
    assert_mutated_invalidates("turn-start-score", &|st| {
        st.turn_start_score += 1;
    });
    assert_mutated_invalidates("turn-raw-score-delta", &|st| {
        st.turn_raw_score_delta += 1;
    });
    assert_mutated_invalidates("turn-scored-positive", &|st| {
        st.turn_scored_positive = !st.turn_scored_positive;
    });
    assert_mutated_invalidates("move-start-had-safe-path", &|st| {
        st.move_start_had_safe_path = !st.move_start_had_safe_path;
    });
    assert_mutated_invalidates("move-start-had-safe-neg-path", &|st| {
        st.move_start_had_safe_neg_path = !st.move_start_had_safe_neg_path;
    });
    assert_mutated_invalidates("actor-last-score-change-turn", &|st| {
        st.players[actor].last_score_change_turn += 1;
    });
    assert_mutated_invalidates("opp-last-score-change-turn", &|st| {
        st.players[opp].last_score_change_turn += 1;
    });

    // (a) `pending_auto_steps` divergence across `ChooseVoidGoal` and `SelectSwappedGoal`:
    // Position `actor`'s explorer so MoveFirst executes 1 forced StepMove straight into Void!
    let void_ex = get_all_board_tiles(&base.board, &base.cards)
        .into_iter()
        .find_map(|pos| {
            [Facing::Out, Facing::In].into_iter().find_map(|facing| {
                let ex = ExplorerState { pos, facing };
                matches!(
                    step_explorer(&base.board, &base.cards, ex, None),
                    StepOutcome::Void
                )
                .then_some(ex)
            })
        })
        .expect("board tile facing directly into Void");

    let mut s_keep_bias = base.clone();
    s_keep_bias.players[actor].explorer = Some(void_ex);
    // Pick a goal card whose board match count >= all crossroads cards so `should_swap_void_goal`
    // is FALSE and MCTS fast-forwards `MoveFirst -> StepMove -> ChooseVoidGoal(false) -> PlayCard`
    // (`auto_steps = 2`).
    let best_cr_matches = s_keep_bias
        .crossroads_cards
        .iter()
        .map(|&cid| count_board_matches_for_card(&s_keep_bias, cid))
        .max()
        .unwrap_or(0);
    if count_board_matches_for_card(
        &s_keep_bias,
        s_keep_bias.players[actor].goal_card_id.expect("actor goal"),
    ) < best_cr_matches
        && let Some((pos, &better_cid)) =
            s_keep_bias.draw_pile.iter().enumerate().find(|&(_, &cid)| {
                count_board_matches_for_card(&s_keep_bias, cid) >= best_cr_matches
            })
    {
        let prev_goal = s_keep_bias.players[actor].goal_card_id.expect("actor goal");
        s_keep_bias.players[actor].goal_card_id = Some(better_cid);
        s_keep_bias.draw_pile[pos] = prev_goal;
    }

    let bias_spy = SpyEvaluator::new(true);
    let move_first = GameAction::ChooseTurnOrder {
        order: TurnOrderChoice::MoveFirst,
    };
    let s1_move = apply_action(&s_keep_bias, move_first).expect("MoveFirst");
    let forced_step = get_legal_actions(&s1_move, 4);
    assert_eq!(forced_step.len(), 1, "expected 1 forced step into Void");
    let s2_void = apply_action(&s1_move, forced_step[0]).expect("step into Void");
    assert!(matches!(s2_void.phase, GamePhase::ChooseVoidGoal { .. }));

    // Subtest (a1): Positive control vs ChooseVoidGoal divergence (`swap_goal: true` when MCTS assumed `false`).
    let mut sess_a1_hit = MctsSession::new();
    let mut sess_a1_div = MctsSession::new();
    let mut rng_a1 = 0x7777_8888u32;
    let _ = block_on_ready(run_mcts_with_session_async(
        &s_keep_bias,
        &bias_spy,
        &cfg,
        &mut rng_a1,
        Some(&mut sess_a1_hit),
    ));
    let mut rng_a1b = 0x7777_8888u32;
    let _ = block_on_ready(run_mcts_with_session_async(
        &s_keep_bias,
        &bias_spy,
        &cfg,
        &mut rng_a1b,
        Some(&mut sess_a1_div),
    ));

    // Park both sessions across `MoveFirst` (pending_auto_steps = 2) and forced `StepMove` (pending = 1).
    sess_a1_hit.advance_after_action(&s_keep_bias, move_first, &s1_move);
    sess_a1_hit.advance_after_action(&s1_move, forced_step[0], &s2_void);
    sess_a1_div.advance_after_action(&s_keep_bias, move_first, &s1_move);
    sess_a1_div.advance_after_action(&s1_move, forced_step[0], &s2_void);

    // Agreeing path (`swap_goal: false` -> PlayCard): pending_auto_steps hits 0 with matching PlayCard -> CACHE HIT!
    let s3_keep =
        apply_action(&s2_void, GameAction::ChooseVoidGoal { swap_goal: false }).expect("keep goal");
    assert!(matches!(s3_keep.phase, GamePhase::PlayCard { .. }));
    sess_a1_hit.advance_after_action(
        &s2_void,
        GameAction::ChooseVoidGoal { swap_goal: false },
        &s3_keep,
    );
    bias_spy.reset();
    let _ = block_on_ready(run_mcts_with_session_async(
        &s3_keep,
        &bias_spy,
        &cfg,
        &mut rng_a1,
        Some(&mut sess_a1_hit),
    ));
    assert!(
        !bias_spy.saw_state(&encode_state(&s3_keep)),
        "matching ChooseVoidGoal fast-forward must hit cached PlayCard root"
    );

    // Diverging path (`swap_goal: true` -> SelectSwappedGoal): phase mismatches PlayCard -> CACHE MISS!
    let s3_swap =
        apply_action(&s2_void, GameAction::ChooseVoidGoal { swap_goal: true }).expect("swap goal");
    assert!(matches!(s3_swap.phase, GamePhase::SelectSwappedGoal { .. }));
    sess_a1_div.advance_after_action(
        &s2_void,
        GameAction::ChooseVoidGoal { swap_goal: true },
        &s3_swap,
    );
    bias_spy.reset();
    let _ = block_on_ready(run_mcts_with_session_async(
        &s3_swap,
        &bias_spy,
        &cfg,
        &mut rng_a1b,
        Some(&mut sess_a1_div),
    ));
    assert!(
        bias_spy.saw_state(&encode_state(&s3_swap)),
        "diverging ChooseVoidGoal -> SelectSwappedGoal must invalidate parked subtree"
    );

    // Subtest (a2): MCTS assumes `ChooseVoidGoal(true) -> SelectSwappedGoal(best_cid) -> PlayCard`
    // (`auto_steps = 3`), then live diverges by EITHER choosing `swap_goal: false` (arriving at
    // PlayCard while `pending_auto_steps == 1 != 0`) OR choosing a non-best card in `SelectSwappedGoal`!
    let mut s_swap_bias = s_keep_bias.clone();
    // Ensure actor's goal has STRICTLY fewer board matches than at least one crossroads card.
    if let Some((zero_pos, &zero_cid)) = s_swap_bias
        .draw_pile
        .iter()
        .enumerate()
        .find(|&(_, &cid)| count_board_matches_for_card(&s_swap_bias, cid) == 0)
        && let Some((cr_pos, &match_cid)) =
            s_swap_bias.draw_pile.iter().enumerate().find(|&(_, &cid)| {
                count_board_matches_for_card(&s_swap_bias, cid) > 0 && cid != zero_cid
            })
    {
        let prev_goal = s_swap_bias.players[actor].goal_card_id.expect("actor goal");
        s_swap_bias.players[actor].goal_card_id = Some(zero_cid);
        s_swap_bias.draw_pile[zero_pos] = prev_goal;
        if s_swap_bias
            .crossroads_cards
            .iter()
            .all(|&c| count_board_matches_for_card(&s_swap_bias, c) == 0)
        {
            let prev_cr = s_swap_bias.crossroads_cards[0];
            s_swap_bias.crossroads_cards[0] = match_cid;
            s_swap_bias.draw_pile[cr_pos] = prev_cr;
        }
    }
    let cr_max = s_swap_bias
        .crossroads_cards
        .iter()
        .map(|&c| count_board_matches_for_card(&s_swap_bias, c))
        .max()
        .unwrap_or(0);
    let cur_m = count_board_matches_for_card(
        &s_swap_bias,
        s_swap_bias.players[actor].goal_card_id.expect("actor goal"),
    );
    assert!(
        cr_max > cur_m,
        "expected crossroads card with strictly more matches ({cr_max} > {cur_m})"
    );

    let s1_m = apply_action(&s_swap_bias, move_first).expect("MoveFirst swap-bias");
    let step_m = get_legal_actions(&s1_m, 4)[0];
    let s2_v = apply_action(&s1_m, step_m).expect("step into Void swap-bias");
    let s3_early_play = apply_action(&s2_v, GameAction::ChooseVoidGoal { swap_goal: false })
        .expect("early PlayCard");
    assert!(matches!(s3_early_play.phase, GamePhase::PlayCard { .. }));

    // Early arrival at PlayCard while `pending_auto_steps == 1` MUST NOT reuse the parked tree!
    let mut sess_a2_early = MctsSession::new();
    let mut rng_a2 = 0x9999_AAAAu32;
    let _ = block_on_ready(run_mcts_with_session_async(
        &s_swap_bias,
        &bias_spy,
        &cfg,
        &mut rng_a2,
        Some(&mut sess_a2_early),
    ));
    sess_a2_early.advance_after_action(&s_swap_bias, move_first, &s1_m);
    sess_a2_early.advance_after_action(&s1_m, step_m, &s2_v);
    sess_a2_early.advance_after_action(
        &s2_v,
        GameAction::ChooseVoidGoal { swap_goal: false },
        &s3_early_play,
    );
    bias_spy.reset();
    let _ = block_on_ready(run_mcts_with_session_async(
        &s3_early_play,
        &bias_spy,
        &cfg,
        &mut rng_a2,
        Some(&mut sess_a2_early),
    ));
    assert!(
        bias_spy.saw_state(&encode_state(&s3_early_play)),
        "reaching PlayCard with pending_auto_steps > 0 must reset subtree instead of reusing"
    );

    // Diverging card pick at `SelectSwappedGoal` MUST ALSO reset subtree when landing in PlayCard!
    let s3_sel = apply_action(&s2_v, GameAction::ChooseVoidGoal { swap_goal: true })
        .expect("enter SelectSwappedGoal");
    let sel_acts = get_legal_actions(&s3_sel, 8);
    assert!(sel_acts.len() >= 2, "Crossroads3 offers >= 2 choices");
    let s4_play = apply_action(&s3_sel, sel_acts[sel_acts.len() - 1]).expect("select crossroads");
    let mut sess_a2_sel = MctsSession::new();
    let mut rng_a2s = 0x9999_AAAAu32;
    let _ = block_on_ready(run_mcts_with_session_async(
        &s_swap_bias,
        &bias_spy,
        &cfg,
        &mut rng_a2s,
        Some(&mut sess_a2_sel),
    ));
    sess_a2_sel.advance_after_action(&s_swap_bias, move_first, &s1_m);
    sess_a2_sel.advance_after_action(&s1_m, step_m, &s2_v);
    sess_a2_sel.advance_after_action(
        &s2_v,
        GameAction::ChooseVoidGoal { swap_goal: true },
        &s3_sel,
    );
    sess_a2_sel.advance_after_action(&s3_sel, sel_acts[sel_acts.len() - 1], &s4_play);
    bias_spy.reset();
    let _ = block_on_ready(run_mcts_with_session_async(
        &s4_play,
        &bias_spy,
        &cfg,
        &mut rng_a2s,
        Some(&mut sess_a2_sel),
    ));
    assert!(
        bias_spy.saw_state(&encode_state(&s4_play)),
        "SelectSwappedGoal transition altering goal must reset subtree"
    );
}

#[test]
fn luck_overdrive_fast_path_matches_fallback_across_both_overdrive_modes_and_empty_mcts_safe() {
    use lablife_ai::encoder::{MAX_PLAYERS, encode_actions};
    use lablife_ai::fast_net::FastNet;
    use lablife_ai::mcts::{MctsConfig, run_mcts};
    use lablife_rules::engine::{apply_action, create_game, get_legal_actions};
    use lablife_rules::types::{
        GameAction, GameOverReason, GamePhase, LuckMode, OverdriveMode, Power, RulesetConfig,
    };

    // 1. OverdriveMode::BonusMatchPoint AND OverdriveMode::LowerTargetByTwo parity for ChoosePower::Luck
    for od_mode in [
        OverdriveMode::BonusMatchPoint,
        OverdriveMode::LowerTargetByTwo,
    ] {
        let mut rs = RulesetConfig::canonical();
        rs.luck_mode = LuckMode::Draw3Keep3;
        rs.overdrive_mode = od_mode;
        let mut st = create_game("od-enc-parity", 2, 10, rs, None).expect("game");
        while !matches!(st.phase, GamePhase::Move(_)) {
            let a = get_legal_actions(&st, 1)[0];
            st = apply_action(&st, a).expect("setup");
        }
        let luck_cid = st
            .cards
            .iter()
            .find(|c| c.has_power(Power::Luck))
            .expect("luck card")
            .id;
        // 1 card in draw pile + discards + active score 8 -> choosing Luck triggers reshuffle,
        // and under LowerTargetByTwo immediately wins the game (a[46] == 1.0)!
        let rest: Vec<_> = st.draw_pile.drain(1..).collect();
        st.discard_pile.extend(rest);
        st.players[0].score = 8;
        st.phase = GamePhase::ChoosePower {
            played_card_id: luck_cid,
            is_greed_bonus: false,
            greed_depth: 0,
            luck_chain: None,
        };
        let act = GameAction::ChoosePower { power: Power::Luck };
        let feats = encode_actions(&st, &[act]);
        let next = apply_action(&st, act).expect("apply choose luck");
        if od_mode == OverdriveMode::LowerTargetByTwo {
            assert!(
                matches!(next.phase, GamePhase::GameOver { ref winner_ids, .. } if winner_ids.contains(&0)),
                "LowerTargetByTwo should trigger immediate seat-0 win"
            );
            assert_eq!(
                feats[0][46], 1.0,
                "encode_actions must encode immediate Overdrive LowerTargetByTwo win at a[46]"
            );
        } else {
            assert_eq!(feats[0][46], 0.0);
        }
    }

    // 2. run_mcts handles empty legal actions (GameOver) cleanly without panicking
    let net = FastNet::deterministic_random(123);
    let mut over = create_game("mcts-empty", 2, 7, RulesetConfig::canonical(), None).expect("game");
    over.phase = GamePhase::GameOver {
        winner_ids: vec![0],
        reason: GameOverReason::TargetReached,
    };
    let mut rng = 7u32;
    let res = run_mcts(&over, &net, &MctsConfig::default(), &mut rng);
    assert_eq!(res.visit_policy, [] as [f32; 0]);
    assert!((res.root_value[0] - 1.0).abs() < 1e-6);

    // 3. FastNet::evaluate_with_logits clamps player_count > MAX_PLAYERS safely without panic
    let sf = [0.0f32; lablife_ai::encoder::STATE_DIM];
    let (v_probs, _, _) = net.evaluate_with_logits(&sf, &[], MAX_PLAYERS + 4);
    let v_sum: f32 = v_probs.iter().sum();
    assert!((v_sum - 1.0).abs() < 1e-5);
}

#[test]
#[ignore = "m3-mp perf benchmark: FastNet single/batch and 16-sim CPU MCTS"]
fn bench_m3_fast_net_and_cpu_mcts() {
    use lablife_ai::encoder::{
        ACTION_DIM, STATE_DIM, encode_state_and_actions_legal, get_candidate_actions,
    };
    use lablife_ai::mcts::{
        MctsConfig, MctsSession, SearchStrategy, SessionPrevMeta, run_mcts, run_mcts_with_session,
    };
    use lablife_ai::simulate::run_single_game_with_policy;
    use lablife_rules::engine::create_game;
    use lablife_rules::types::RulesetConfig;
    use std::hint::black_box;
    use std::time::Instant;

    let net = load_test_fast_net().expect("load test FastNet");

    // Generate realistic encoded state & action features from a live board.
    let rs = RulesetConfig::canonical();
    let st = create_game("m3-bench-state", 3, 12, rs.clone(), None).expect("create_game");
    let mut rng_gen = 0x1234_5678u32;
    let cands = get_candidate_actions(&st, &mut rng_gen);
    let (base_sf, _) = encode_state_and_actions_legal(&st, &cands);

    let make_actions = |k: usize| -> Vec<[f32; ACTION_DIM]> {
        (0..k)
            .map(|i| core::array::from_fn(|j| (((i * 31 + j * 7 + 3) as f32) * 0.037).sin()))
            .collect()
    };
    let make_states = |b: usize| -> Vec<[f32; STATE_DIM]> {
        (0..b)
            .map(|row| {
                let mut sf = base_sf;
                // Keep rule_feat [0..64] identical across the batch (same game/ruleset),
                // vary board/player state features [64..STATE_DIM].
                for (j, slot) in sf.iter_mut().enumerate().skip(64) {
                    *slot += (((row * 17 + j * 3) as f32) * 0.011).cos() * 0.1;
                }
                sf
            })
            .collect()
    };

    // 1. Single leaf evaluate_with_logits (k=16, k=48) + evaluate_with_rule_cache_ws (k=16, k=48)
    let mut rule_feat = [0.0f32; lablife_ai::encoder::RULE_DIM];
    rule_feat.copy_from_slice(&base_sf[0..lablife_ai::encoder::RULE_DIM]);
    let rule_cache = net.prepare_rule_cache(&rule_feat);
    let mut ws = lablife_ai::MpFastWorkspace::new();
    for k in [16usize, 48usize] {
        let af = make_actions(k);
        for _ in 0..20 {
            black_box(net.evaluate_with_logits(black_box(&base_sf), black_box(&af), 3));
        }
        let iters = 300usize;
        let t0 = Instant::now();
        for _ in 0..iters {
            black_box(net.evaluate_with_logits(black_box(&base_sf), black_box(&af), 3));
        }
        let us = t0.elapsed().as_secs_f64() * 1e6 / (iters as f64);
        eprintln!("[bench] FastNet::evaluate_with_logits (k={k:2}): {us:7.1} us/eval");

        for _ in 0..20 {
            black_box(net.evaluate_with_rule_cache_ws(
                black_box(&base_sf),
                black_box(&af),
                3,
                &rule_cache,
                &mut ws,
            ));
        }
        let t1 = Instant::now();
        for _ in 0..iters {
            black_box(net.evaluate_with_rule_cache_ws(
                black_box(&base_sf),
                black_box(&af),
                3,
                &rule_cache,
                &mut ws,
            ));
        }
        let us_rc = t1.elapsed().as_secs_f64() * 1e6 / (iters as f64);
        eprintln!("[bench] FastNet::evaluate_with_rule_cache_ws (k={k:2}): {us_rc:7.1} us/eval");
    }

    // 2. Batched evaluate_batch (B=4 and B=8, k=16 and k=48, identical rule_feat)
    for b in [4usize, 8usize] {
        let sfs = make_states(b);
        for k in [16usize, 48usize] {
            let afs: Vec<Vec<[f32; ACTION_DIM]>> = (0..b).map(|_| make_actions(k)).collect();
            let slices: Vec<&[[f32; ACTION_DIM]]> = afs.iter().map(Vec::as_slice).collect();
            for _ in 0..10 {
                black_box(net.evaluate_batch(black_box(&sfs), black_box(&slices), 3));
            }
            let iters = 100usize;
            let t0 = Instant::now();
            for _ in 0..iters {
                black_box(net.evaluate_batch(black_box(&sfs), black_box(&slices), 3));
            }
            let us_batch = t0.elapsed().as_secs_f64() * 1e6 / (iters as f64);
            let us_leaf = us_batch / (b as f64);
            eprintln!(
                "[bench] FastNet::evaluate_batch (B={b}, k={k:2}): {us_batch:7.1} us/batch ({us_leaf:6.1} us/leaf)"
            );

            for _ in 0..10 {
                black_box(net.evaluate_batch_with_rule_cache(
                    black_box(&sfs),
                    black_box(&slices),
                    3,
                    Some(&rule_cache),
                ));
            }
            let t1 = Instant::now();
            for _ in 0..iters {
                black_box(net.evaluate_batch_with_rule_cache(
                    black_box(&sfs),
                    black_box(&slices),
                    3,
                    Some(&rule_cache),
                ));
            }
            let us_rc_batch = t1.elapsed().as_secs_f64() * 1e6 / (iters as f64);
            let us_rc_leaf = us_rc_batch / (b as f64);
            eprintln!(
                "[bench] FastNet::evaluate_batch_with_rule_cache (B={b}, k={k:2}): {us_rc_batch:7.1} us/batch ({us_rc_leaf:6.1} us/leaf)"
            );
        }
    }

    // 3. 16-sim CPU MCTS match (Gumbel 16-sim with MctsSession, plus PUCT 16-sim stateless)
    let gumbel_cfg = MctsConfig::from_strategy(
        SearchStrategy::Gumbel {
            simulations: 16,
            determinizations: 1,
            top_k: 8,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            temperature: 0.0,
            gumbel_noise: false,
            fast_argmax_clinch: false,
        },
        false,
    );
    let mut sessions: Vec<MctsSession> = (0..3).map(|_| MctsSession::new()).collect();
    let mut prev_meta: Option<(usize, SessionPrevMeta, lablife_rules::types::GameAction)> = None;
    let mut moves = 0usize;
    let t0 = Instant::now();
    let (final_st, violations, _) = run_single_game_with_policy(
        "m3-mcts-gumbel-16",
        3,
        10,
        &rs,
        None,
        240,
        false,
        |state, actor, rng| {
            if let Some((prev_actor, meta, prev_act)) = prev_meta.take() {
                sessions[prev_actor].advance_after_action_meta(meta, prev_act, state);
            }
            let meta = SessionPrevMeta::capture(state);
            let res =
                run_mcts_with_session(state, &net, &gumbel_cfg, rng, Some(&mut sessions[actor]));
            moves += 1;
            prev_meta = Some((actor, meta, res.chosen_action));
            res.chosen_action
        },
    )
    .expect("gumbel 16-sim game");
    let gumbel_ms = t0.elapsed().as_secs_f64() * 1e3;
    let scores: Vec<i16> = final_st.players.iter().map(|p| p.score).collect();
    eprintln!(
        "[bench] MCTS Gumbel-16 (session, 3P, target=10): {gumbel_ms:7.1} ms total | {moves} moves | {:.2} ms/move | turn={} scores={scores:?} violations={violations}",
        gumbel_ms / (moves.max(1) as f64),
        final_st.turn
    );

    let puct_cfg = MctsConfig::from_strategy(
        SearchStrategy::Puct {
            simulations: 16,
            determinizations: 1,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.0,
            temperature: 0.0,
            prune_policy_target: false,
        },
        false,
    );
    let mut puct_moves = 0usize;
    let t1 = Instant::now();
    let (final_puct, _, _) = run_single_game_with_policy(
        "m3-mcts-puct-16",
        3,
        10,
        &rs,
        None,
        240,
        false,
        |state, _actor, rng| {
            let res = run_mcts(state, &net, &puct_cfg, rng);
            puct_moves += 1;
            res.chosen_action
        },
    )
    .expect("puct 16-sim game");
    let puct_ms = t1.elapsed().as_secs_f64() * 1e3;
    let puct_scores: Vec<i16> = final_puct.players.iter().map(|p| p.score).collect();
    eprintln!(
        "[bench] MCTS PUCT-16 (stateless, 3P, target=10): {puct_ms:7.1} ms total | {puct_moves} moves | {:.2} ms/move | turn={} scores={puct_scores:?}",
        puct_ms / (puct_moves.max(1) as f64),
        final_puct.turn
    );

    // 4. Match-scoped CachedFastNet (amortizing MpRuleCache across the entire game)
    let cached_eval = lablife_ai::CachedFastNet::new(&net);
    let mut cached_sessions: Vec<MctsSession> = (0..3).map(|_| MctsSession::new()).collect();
    let mut c_prev: Option<(usize, SessionPrevMeta, lablife_rules::types::GameAction)> = None;
    let mut c_moves = 0usize;
    let t2 = Instant::now();
    let (final_cached, _, _) = run_single_game_with_policy(
        "m3-mcts-gumbel-16",
        3,
        10,
        &rs,
        None,
        240,
        false,
        |state, actor, rng| {
            if let Some((prev_actor, meta, prev_act)) = c_prev.take() {
                cached_sessions[prev_actor].advance_after_action_meta(meta, prev_act, state);
            }
            let meta = SessionPrevMeta::capture(state);
            let res = lablife_ai::run_mcts_with_cached_net(
                state,
                &cached_eval,
                &gumbel_cfg,
                rng,
                Some(&mut cached_sessions[actor]),
            );
            c_moves += 1;
            c_prev = Some((actor, meta, res.chosen_action));
            res.chosen_action
        },
    )
    .expect("cached gumbel 16-sim game");
    let c_ms = t2.elapsed().as_secs_f64() * 1e3;
    let c_scores: Vec<i16> = final_cached.players.iter().map(|p| p.score).collect();
    eprintln!(
        "[bench] MCTS Gumbel-16 (CachedFastNet + session, 3P): {c_ms:7.1} ms total | {c_moves} moves | {:.2} ms/move | turn={} scores={c_scores:?}",
        c_ms / (c_moves.max(1) as f64),
        final_cached.turn
    );
}

#[test]
fn mp_rule_cache_and_shared_film_batch_parity_across_rulesets_and_all_k() {
    use lablife_ai::encoder::{
        ACTION_DIM, RULE_DIM, STATE_DIM, encode_state_and_actions_legal, get_candidate_actions,
    };
    use lablife_ai::fast_net::MpFastWorkspace;
    use lablife_ai::mcts::{
        CachedFastNet, MctsConfig, SearchStrategy, run_mcts_with_cached_net,
        run_mcts_with_session_async,
    };
    use lablife_rules::engine::create_game;
    use lablife_rules::types::{
        MarketMode, OverdriveMode, RulesetConfig, TurnOrderMode, TwoPlayerMode,
    };

    let net = load_test_fast_net().expect("load test FastNet");

    let argmax = |xs: &[f32]| -> usize {
        xs.iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .map_or(0, |(i, _)| i)
    };

    // Build 4 distinct live rulesets (including Overdrive + TwinExplorers + Open3 + SuddenDeath)
    let rs_a = RulesetConfig::canonical();
    let mut rs_b = RulesetConfig::canonical();
    rs_b.overdrive_mode = OverdriveMode::BonusMatchPoint;
    rs_b.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    let mut rs_c = RulesetConfig::canonical();
    rs_c.two_player_mode = TwoPlayerMode::TwinExplorersSum;
    let mut rs_d = RulesetConfig::canonical();
    rs_d.market_mode = MarketMode::Open3;
    rs_d.overdrive_mode = OverdriveMode::LowerTargetByTwo;

    let mut rule_states: Vec<([f32; STATE_DIM], usize)> = Vec::new();
    for (idx, (rs, np, sd, resh)) in [
        (rs_a, 3usize, false, 0u32),
        (rs_b, 4, false, 1),
        (rs_c, 2, false, 0),
        (rs_d, 3, true, 2),
    ]
    .into_iter()
    .enumerate()
    {
        let mut st = create_game(&format!("rc-parity-{idx}"), np, 12, rs, None).expect("game");
        st.sudden_death = sd;
        st.telemetry.reshuffles = resh;
        let mut rng = 100 + idx as u32;
        let cands = get_candidate_actions(&st, &mut rng);
        let (sf, _) = encode_state_and_actions_legal(&st, &cands);
        rule_states.push((sf, st.players.len()));
    }

    let mut ws = MpFastWorkspace::new();

    // 1. Exhaustive k = 1..=64 single-leaf parity across all 4 rulesets
    for (r_idx, (sf, np)) in rule_states.iter().enumerate() {
        let mut rf = [0.0f32; RULE_DIM];
        rf.copy_from_slice(&sf[0..RULE_DIM]);
        let cache = net.prepare_rule_cache(&rf);
        assert!(cache.matches_rule_feat(&sf[0..RULE_DIM]));
        assert_eq!(cache.films.len(), net.res_blocks.len());
        let (g, b) = cache.block_gamma_beta(0);
        assert_eq!(g.len(), lablife_ai::fast_net::HIDDEN_DIM);
        assert_eq!(b.len(), lablife_ai::fast_net::HIDDEN_DIM);

        for k in 1usize..=64 {
            let af: Vec<[f32; ACTION_DIM]> = (0..k)
                .map(|a| {
                    core::array::from_fn(|j| {
                        (((r_idx * 97 + k * 31 + a * 17 + j * 7) as f32) * 0.041).sin()
                    })
                })
                .collect();
            let (v_ref, l_ref, p_ref) = net.evaluate_with_logits(sf, &af, *np);
            let (v_ws, l_ws, p_ws) = net.evaluate_with_rule_cache_ws(sf, &af, *np, &cache, &mut ws);
            let (v_ev, p_ev) = net.evaluate(sf, &af, *np);

            for p in 0..*np {
                assert!(
                    (v_ws[p] - v_ref[p]).abs() <= 1e-5,
                    "value drift ruleset={r_idx} k={k} p={p}: {} vs {}",
                    v_ws[p],
                    v_ref[p]
                );
                assert_eq!(
                    v_ev[p].to_bits(),
                    v_ref[p].to_bits(),
                    "evaluate value must match"
                );
            }
            assert_eq!(l_ws.len(), k);
            assert_eq!(p_ws.len(), k);
            assert_eq!(
                argmax(&l_ws),
                argmax(&l_ref),
                "logit argmax drift r={r_idx} k={k}"
            );
            assert_eq!(
                argmax(&p_ws),
                argmax(&p_ref),
                "prior argmax drift r={r_idx} k={k}"
            );
            for i in 0..k {
                assert!(
                    (l_ws[i] - l_ref[i]).abs() <= 1e-5,
                    "logit drift r={r_idx} k={k} i={i}: {} vs {}",
                    l_ws[i],
                    l_ref[i]
                );
                assert!(
                    (p_ws[i] - p_ref[i]).abs() <= 1e-5,
                    "prior drift r={r_idx} k={k} i={i}: {} vs {}",
                    p_ws[i],
                    p_ref[i]
                );
                assert_eq!(
                    p_ev[i].to_bits(),
                    p_ref[i].to_bits(),
                    "evaluate() priors-only path must match bit-for-bit r={r_idx} k={k} i={i}"
                );
            }
        }
    }

    // 2. Mismatched rule_cache fallback (simulating mid-tree Overdrive / SuddenDeath flip)
    let mut rf0 = [0.0f32; RULE_DIM];
    rf0.copy_from_slice(&rule_states[0].0[0..RULE_DIM]);
    let cache0 = net.prepare_rule_cache(&rf0);
    assert!(!cache0.matches_rule_feat(&rule_states[3].0[0..RULE_DIM]));
    let af_test: Vec<[f32; ACTION_DIM]> = (0..12)
        .map(|a| core::array::from_fn(|j| (((a * 19 + j * 5) as f32) * 0.06).cos()))
        .collect();
    let expected_d = net.evaluate_with_logits(&rule_states[3].0, &af_test, 3);
    let fallback_d =
        net.evaluate_with_rule_cache_ws(&rule_states[3].0, &af_test, 3, &cache0, &mut ws);
    assert_eq!(
        fallback_d, expected_d,
        "mismatched MpRuleCache must fall back bit-identically"
    );

    // 3. Batched shared-FiLM parity across: all-same, two runs, outlier+run, and alternating
    let vary_board = |base: &[f32; STATE_DIM], tag: usize| -> [f32; STATE_DIM] {
        let mut s = *base;
        for (j, slot) in s.iter_mut().enumerate().skip(RULE_DIM) {
            *slot += (((tag * 23 + j * 3) as f32) * 0.017).sin() * 0.15;
        }
        s
    };
    let patterns: Vec<Vec<[f32; STATE_DIM]>> = vec![
        // All-same crossing MAX_LEAF_BATCH (10 rows)
        (0..10).map(|t| vary_board(&rule_states[0].0, t)).collect(),
        // Consecutive runs [A*3, B*4, D*2]
        vec![
            vary_board(&rule_states[0].0, 1),
            vary_board(&rule_states[0].0, 2),
            vary_board(&rule_states[0].0, 3),
            vary_board(&rule_states[1].0, 4),
            vary_board(&rule_states[1].0, 5),
            vary_board(&rule_states[1].0, 6),
            vary_board(&rule_states[1].0, 7),
            vary_board(&rule_states[3].0, 8),
            vary_board(&rule_states[3].0, 9),
        ],
        // Outlier + same run [D, A, A, A, A]
        vec![
            vary_board(&rule_states[3].0, 10),
            vary_board(&rule_states[0].0, 11),
            vary_board(&rule_states[0].0, 12),
            vary_board(&rule_states[0].0, 13),
            vary_board(&rule_states[0].0, 14),
        ],
        // Strictly alternating heterogeneous [A, B, D, A, B, D]
        vec![
            vary_board(&rule_states[0].0, 20),
            vary_board(&rule_states[1].0, 21),
            vary_board(&rule_states[3].0, 22),
            vary_board(&rule_states[0].0, 23),
            vary_board(&rule_states[1].0, 24),
            vary_board(&rule_states[3].0, 25),
        ],
    ];
    for (p_idx, batch_sfs) in patterns.iter().enumerate() {
        let afs: Vec<Vec<[f32; ACTION_DIM]>> = batch_sfs
            .iter()
            .enumerate()
            .map(|(i, _)| {
                let k = [7usize, 16, 1, 0, 29, 48, 12, 5, 3, 21][i % 10];
                (0..k)
                    .map(|a| core::array::from_fn(|j| (((i * 11 + a * 7 + j) as f32) * 0.05).sin()))
                    .collect()
            })
            .collect();
        let slices: Vec<&[[f32; ACTION_DIM]]> = afs.iter().map(Vec::as_slice).collect();
        let out_plain = net.evaluate_batch(batch_sfs, &slices, 3);
        let out_ext = net.evaluate_batch_with_rule_cache(batch_sfs, &slices, 3, Some(&cache0));
        assert_eq!(out_plain.len(), batch_sfs.len());
        assert_eq!(out_ext.len(), batch_sfs.len());
        for (i, sf) in batch_sfs.iter().enumerate() {
            let single = net.evaluate_with_logits(sf, &afs[i], 3);
            for (label, got) in [("plain", &out_plain[i]), ("ext", &out_ext[i])] {
                for p in 0..3 {
                    assert!(
                        (got.0[p] - single.0[p]).abs() <= 1e-5,
                        "batch({label}) pattern={p_idx} row={i} val p={p}: {} vs {}",
                        got.0[p],
                        single.0[p]
                    );
                }
                if !single.1.is_empty() {
                    assert_eq!(argmax(&got.1), argmax(&single.1));
                    assert_eq!(argmax(&got.2), argmax(&single.2));
                }
                for a in 0..single.1.len() {
                    let dl = (got.1[a] - single.1[a]).abs();
                    let dp = (got.2[a] - single.2[a]).abs();
                    let logit_tol = 1e-5 * (1.0 + single.1[a].abs());
                    assert!(
                        dl <= logit_tol,
                        "batch({label}) pattern={p_idx} row={i} logit a={a}: {} vs {} (diff={dl:e}, tol={logit_tol:e})",
                        got.1[a],
                        single.1[a]
                    );
                    assert!(
                        dp <= 1e-5,
                        "batch({label}) pattern={p_idx} row={i} prior a={a}: {} vs {} (diff={dp:e})",
                        got.2[a],
                        single.2[a]
                    );
                }
            }
            // Shared external cache vs on-demand local cache must be bit-identical
            assert_eq!(
                out_plain[i], out_ext[i],
                "plain vs ext batch mismatch pattern={p_idx} row={i}"
            );
        }
    }

    // 4. CachedFastNet MCTS parity vs direct FastNet AsyncLeafEvaluator
    let st = create_game("rc-mcts-parity", 3, 10, RulesetConfig::canonical(), None).expect("game");
    let cfg = MctsConfig::from_strategy(
        SearchStrategy::Gumbel {
            simulations: 16,
            determinizations: 1,
            top_k: 8,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            temperature: 0.0,
            gumbel_noise: false,
            fast_argmax_clinch: false,
        },
        false,
    );
    let mut r1 = 0xCAFE_BABEu32;
    let mut r2 = 0xCAFE_BABEu32;
    let cached = CachedFastNet::new(&net);
    let res_cached = run_mcts_with_cached_net(&st, &cached, &cfg, &mut r1, None);
    let res_direct = {
        use core::pin::pin;
        use core::task::{Context, Poll, Waker};
        let mut cx = Context::from_waker(Waker::noop());
        let mut fut = pin!(run_mcts_with_session_async(&st, &net, &cfg, &mut r2, None));
        loop {
            if let Poll::Ready(out) = fut.as_mut().poll(&mut cx) {
                break out;
            }
        }
    };
    assert_eq!(res_cached.chosen_action, res_direct.chosen_action);
    assert_eq!(res_cached.visit_policy.len(), res_direct.visit_policy.len());
    for (a, b) in res_cached
        .visit_policy
        .iter()
        .zip(res_direct.visit_policy.iter())
    {
        assert!((a - b).abs() <= 1e-5, "MCTS policy drift: {a} vs {b}");
    }
}
