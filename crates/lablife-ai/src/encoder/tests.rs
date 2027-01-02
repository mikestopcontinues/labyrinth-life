mod stealth_fastpath_tests {
    use super::super::*;
    use crate::heuristic::evaluate_move_outlook_and_runway_with_overlay2;
    use lablife_rules::engine::{apply_action, apply_action_mut, create_game, get_legal_actions};
    use lablife_rules::graph::BoardOverlay2;
    use lablife_rules::types::{
        FreshHexMode, GameAction, GamePhase, PendingPowerContext, Power, PowerSourceKey,
        RulesetSpec, STEPS_PER_MOVE, StealthMode,
    };

    #[test]
    fn power_stealth_fast_path_matches_apply_action_across_all_four_modes() {
        for stealth in [
            StealthMode::WhiteOnly,
            StealthMode::WhiteOrSameCard,
            StealthMode::SameCardOnly,
            StealthMode::LocalTeleport,
        ] {
            for fresh_hex in [FreshHexMode::Off, FreshHexMode::OncePerTurn] {
                let mut checked_actions = 0usize;
                for seed_idx in 0..8usize {
                    let rs = RulesetSpec {
                        stealth,
                        fresh_hex,
                        ..RulesetSpec::canonical()
                    };
                    let mut state =
                        create_game(&format!("stealth-v13-{seed_idx}"), 3, 21, rs, None)
                            .expect("valid game");
                    for step in 0..30usize {
                        if matches!(state.phase, GamePhase::GameOver { .. }) {
                            break;
                        }
                        let la = get_legal_actions(&state, 32);
                        if la.is_empty() {
                            break;
                        }
                        apply_action_mut(&mut state, la[step % la.len()]).expect("legal step");
                    }
                    let actor = state.active_player_index;
                    if state.players[actor as usize].explorer.is_none()
                        || matches!(state.phase, GamePhase::GameOver { .. })
                    {
                        continue;
                    }
                    state.turn_moved = seed_idx % 2 == 0;
                    for (i, &coord) in state.board.keys().enumerate() {
                        if i % 2 == 0 {
                            state.turn_scored_coords.push((actor, coord));
                        }
                    }
                    state.phase = GamePhase::ResolvePower {
                        pending: PendingPowerContext {
                            power: Power::Stealth,
                            source_key: PowerSourceKey::Played(1),
                            chain_sources: vec![PowerSourceKey::Played(1)],
                            chain_powers_mask: Power::Stealth.bit(),
                            greed_depth: 0,
                        },
                        is_greed_bonus: false,
                    };
                    let stealth_actions: Vec<GameAction> = get_legal_actions(&state, 64)
                        .into_iter()
                        .filter(|a| matches!(a, GameAction::PowerStealth { .. }))
                        .collect();
                    if stealth_actions.is_empty() {
                        continue;
                    }
                    let encoded = encode_actions(&state, &stealth_actions);
                    let eff_target = state.effective_target_points().max(1) as f32;
                    let score_before = state.players[actor as usize].score;
                    let ex_before = state.players[actor as usize].explorer.expect("explorer");
                    let (out_before, rw_before) = evaluate_move_outlook_and_runway_with_overlay2(
                        &state,
                        actor,
                        ex_before,
                        STEPS_PER_MOVE,
                        true,
                        2,
                        BoardOverlay2::None,
                        None,
                        None,
                    );
                    for (act, feat) in stealth_actions.iter().zip(encoded.iter()) {
                        let next = apply_action(&state, *act).expect("stealth legal");
                        let expected_delta = ((next.players[actor as usize].score - score_before)
                            as f32
                            / eff_target)
                            .clamp(-1.0, 1.0);
                        assert!(
                            (feat[49] - expected_delta).abs() < 1e-5,
                            "a[49] mismatch ({stealth:?}, {fresh_hex:?}): {} vs {expected_delta}",
                            feat[49]
                        );
                        if !matches!(next.phase, GamePhase::GameOver { .. })
                            && let Some(ex_after) = next.players[actor as usize].explorer
                        {
                            let (out_after, rw_after) =
                                evaluate_move_outlook_and_runway_with_overlay2(
                                    &next,
                                    actor,
                                    ex_after,
                                    STEPS_PER_MOVE,
                                    true,
                                    2,
                                    BoardOverlay2::None,
                                    None,
                                    None,
                                );
                            let exp_out = ((out_after - out_before) / 5.0).clamp(-1.5, 1.5);
                            let exp_rw =
                                ((rw_after as f32 - rw_before as f32) / 5.0).clamp(-1.0, 1.0);
                            assert!(
                                (feat[50] - exp_out).abs() < 1e-4,
                                "a[50] mismatch ({stealth:?}, {fresh_hex:?}): {} vs {exp_out}",
                                feat[50]
                            );
                            assert!(
                                (feat[51] - exp_rw).abs() < 1e-4,
                                "a[51] mismatch ({stealth:?}, {fresh_hex:?}): {} vs {exp_rw}",
                                feat[51]
                            );
                        }
                        checked_actions += 1;
                    }
                }
                assert!(
                    checked_actions >= 6,
                    "expected >= 6 stealth checks for ({stealth:?}, {fresh_hex:?}), got {checked_actions}"
                );
            }
        }
    }
}

mod imperfect_info_and_hash_tests {
    use super::super::{
        MP_ENCODER_HASH, MP_ENCODER_HASH_ID, STATE_DIM, encode_state, encode_state_and_actions,
    };
    use crate::mcts::determinize_hidden_info;
    use lablife_rules::engine::{apply_action_mut, create_game, get_legal_actions};
    use lablife_rules::types::{
        BoardTopology, ChaptersMode, CharmMode, CommandMode, DefenseSlot, FreshHexMode, GamePhase,
        GoalSwapMode, HazardMoveMode, LuckMode, RulesetSpec, SanctuaryScope, SideHustleMode,
        StealthMode,
    };

    #[test]
    fn unpeeked_opponent_hand_never_leaks_and_peeked_cards_stay_pinned() {
        let rs = RulesetSpec {
            charm: CharmMode::PeekAndSwap,
            ..RulesetSpec::canonical()
        };
        let mut s1 = create_game("no-leak-v13", 3, 15, rs, None).expect("game");
        while matches!(
            s1.phase,
            GamePhase::SetupGoal { .. }
                | GamePhase::SetupPlace { .. }
                | GamePhase::SetupExplorer { .. }
        ) {
            let a = get_legal_actions(&s1, 4)[0];
            apply_action_mut(&mut s1, a).expect("setup");
        }
        assert_eq!(s1.active_player_index, 0);

        let mut s2 = s1.clone();
        // Swap an unpeeked card in opponent 1's hand with draw_pile[0].
        assert!(!s2.players[1].card_known_by(0, 0));
        let opp_card = s2.players[1].hand[0];
        let deck_card = s2.draw_pile[0];
        s2.players[1].hand[0] = deck_card;
        s2.draw_pile[0] = opp_card;

        let f1 = encode_state(&s1);
        let f2 = encode_state(&s2);
        for i in 0..STATE_DIM {
            assert_eq!(
                f1[i].to_bits(),
                f2[i].to_bits(),
                "unpeeked opponent hand leaked into state dim {i}!"
            );
        }

        // Now reveal opponent 1's hand to actor 0 and verify determinization pins it.
        s1.players[1].reveal_hand_to(0);
        let revealed_hand = s1.players[1].hand.clone();
        let mut rng = 12345u32;
        for _ in 0..16 {
            let det = determinize_hidden_info(&s1, 0, &mut rng);
            assert_eq!(det.players[1].hand, revealed_hand);
        }
        let f_rev = encode_state(&s1);
        assert!(f_rev[264..280].iter().any(|&v| v > 0.0));
    }

    #[test]
    fn encoder_state_fused_parity_and_v13_hash_check() {
        let rich = RulesetSpec {
            board: BoardTopology::Playmat18,
            hazard_move: HazardMoveMode::Ricochet,
            fresh_hex: FreshHexMode::OncePerTurn,
            goal_swap: GoalSwapMode::Draw1PickHand,
            defense: DefenseSlot::Philosophy {
                sanctuary: SanctuaryScope::SelfAndCard,
                luck: LuckMode::ReplaceHand,
            },
            command: CommandMode::Hijack3,
            stealth: StealthMode::LocalTeleport,
            charm: CharmMode::PeekAndSwap,
            chapters: ChaptersMode::ThreeAct3366,
            side_hustle: SideHustleMode::LuckOnly,
            greed_reinvention: true,
        };
        for player_count in 2..=6usize {
            let mut state = create_game(
                &format!("v13-parity-{player_count}p"),
                player_count,
                18,
                rich,
                None,
            )
            .expect("game");
            for step in 0..35usize {
                if matches!(state.phase, GamePhase::GameOver { .. }) {
                    break;
                }
                let sf = encode_state(&state);
                let la = get_legal_actions(&state, 32);
                let (sf_fused, _) = encode_state_and_actions(&state, &la);
                for i in 0..STATE_DIM {
                    assert_eq!(sf[i].to_bits(), sf_fused[i].to_bits(), "dim {i}");
                }
                if la.is_empty() {
                    break;
                }
                apply_action_mut(&mut state, la[(step * 5 + 1) % la.len()]).expect("step");
            }
        }
        assert_ne!(MP_ENCODER_HASH, 0xdadb_4720_b656_310e, "v13 must bump hash");
        assert_eq!(MP_ENCODER_HASH, MP_ENCODER_HASH_ID.as_u64());
        assert_eq!(MP_ENCODER_HASH, 0x419b_39eb_ac5b_8c57);
    }

    #[test]
    fn card_sanctuary_action_encodes_sanctuary_slot_not_target_card_powers() {
        use lablife_rules::types::{GameAction, Power, SanctuaryTarget};
        let rs = RulesetSpec {
            defense: DefenseSlot::Philosophy {
                sanctuary: SanctuaryScope::CardOnly,
                luck: LuckMode::Draw3Keep3,
            },
            ..RulesetSpec::canonical()
        };
        let mut s = create_game("card-sanc-enc", 2, 15, rs, None).expect("game");
        while matches!(
            s.phase,
            GamePhase::SetupGoal { .. }
                | GamePhase::SetupPlace { .. }
                | GamePhase::SetupExplorer { .. }
        ) {
            let la = get_legal_actions(&s, 32);
            apply_action_mut(&mut s, la[0]).expect("setup");
        }
        let target_cid = s
            .board
            .values()
            .find(|placed| {
                let c = s.card(placed.card_id);
                c.powers[0] != Power::Philosophy && c.powers[1] != Power::Philosophy
            })
            .expect("board card without Philosophy")
            .card_id;
        let act = GameAction::PowerSanctuary {
            protect_self: false,
            target: SanctuaryTarget::Card(target_cid),
        };
        let (_, af) = encode_state_and_actions(&s, &[act]);
        let a = &af[0];
        assert!((a[28] - 1.0).abs() < 1e-6, "is_sanctuary must be 1.0");
        assert!(a[29].abs() < 1e-6, "is_sabotage must be 0.0");
        assert!(
            a[68..80].iter().all(|&v| v.abs() < 1e-6),
            "Sanctuary semantic tags must stay zeroed"
        );
        assert!(
            (a[96 + Power::Philosophy.index()] - 1.0).abs() < 1e-6,
            "Sanctuary slot power must be encoded"
        );
        for p in Power::ALL {
            if p != Power::Philosophy {
                assert!(a[96 + p.index()].abs() < 1e-6);
            }
        }
    }

    #[test]
    fn goal_swap_keep_goal_hand_proxies_v13_encoding_and_runs_mcts() {
        use crate::encoder::RULE_DIM;
        use crate::fast_net::FastNet;
        use crate::heuristic::should_swap_void_goal;
        use crate::mcts::{MctsConfig, SearchStrategy, run_mcts_with_session};
        use lablife_rules::engine::validate_invariants;
        use lablife_rules::types::{ActiveMoveContext, AfterMove, GameAction};

        assert_eq!(MP_ENCODER_HASH, 0x419b_39eb_ac5b_8c57);
        let rs_d1h = RulesetSpec {
            goal_swap: GoalSwapMode::Draw1PickHand,
            ..RulesetSpec::canonical()
        };
        let rs_kgh = RulesetSpec {
            goal_swap: GoalSwapMode::KeepGoalHand,
            ..RulesetSpec::canonical()
        };
        let mut s_d1h = create_game("kgh-proxy", 2, 14, rs_d1h, None).expect("d1h game");
        let mut s_kgh = create_game("kgh-proxy", 2, 14, rs_kgh, None).expect("kgh game");
        while matches!(
            s_d1h.phase,
            GamePhase::SetupGoal { .. }
                | GamePhase::SetupPlace { .. }
                | GamePhase::SetupExplorer { .. }
        ) {
            let a = get_legal_actions(&s_d1h, 4)[0];
            apply_action_mut(&mut s_d1h, a).expect("d1h setup");
            apply_action_mut(&mut s_kgh, a).expect("kgh setup");
        }
        let f_d1h = encode_state(&s_d1h);
        let f_kgh = encode_state(&s_kgh);
        assert_eq!(f_kgh[13], 0.0);
        assert_eq!(f_kgh[14], 0.0);
        assert_eq!(f_kgh[15], 1.0);
        assert!(f_kgh[54..64].iter().all(|&v| v == 0.0));
        assert_eq!(&f_kgh[..RULE_DIM], &f_d1h[..RULE_DIM]);

        let mv = ActiveMoveContext {
            target_player_id: 0,
            controller_player_id: 0,
            steps_remaining: 3,
            after_move: AfterMove::EndTurn,
        };
        s_kgh.phase = GamePhase::ChooseVoidGoal { player_id: 0, mv };
        let acts = vec![
            GameAction::ChooseVoidGoal { swap_goal: false },
            GameAction::ChooseVoidGoal { swap_goal: true },
        ];
        let (_, af) = encode_state_and_actions(&s_kgh, &acts);
        assert_eq!(af[1][94], 1.0);
        assert!((0.0..=1.0).contains(&af[1][95]) && af[1][95].is_finite());
        let _ = should_swap_void_goal(&s_kgh, 0);

        let net = FastNet::deterministic_random(7);
        let cfg = MctsConfig {
            strategy: SearchStrategy::Gumbel {
                simulations: 12,
                determinizations: 1,
                top_k: 2,
                c_puct: 1.4,
                fpu_reduction: 0.24,
                gumbel_noise: false,
                fast_argmax_clinch: true,
                temperature: 0.0,
            },
            record_features: false,
        };
        let mut rng = 12345u32;
        let res = run_mcts_with_session(&s_kgh, &net, &cfg, &mut rng, None);
        assert!(acts.contains(&res.chosen_action));
        apply_action_mut(&mut s_kgh, res.chosen_action).expect("apply best void action");
        assert_eq!(validate_invariants(&s_kgh), Vec::<String>::new());
    }
}
