mod stealth_fastpath_tests {
    use super::super::*;
    use crate::heuristic::evaluate_move_outlook_and_runway_with_overlay2;
    use lablife_rules::engine::{apply_action, apply_action_mut, create_game, get_legal_actions};
    use lablife_rules::graph::BoardOverlay2;
    use lablife_rules::types::{
        ExplorerState, FreshHexMode, GameAction, GamePhase, PendingPowerContext, Power,
        PowerSourceKey, RulesetConfig, StealthScoring,
    };

    #[test]
    fn power_stealth_fast_path_matches_apply_action_under_all_entered_and_fresh_hex() {
        use lablife_rules::types::TurnOrderMode;
        for turn_order in [TurnOrderMode::MoveThenPlay, TurnOrderMode::PlayThenMove] {
            for stealth_scoring in [StealthScoring::AllEntered, StealthScoring::DestinationOnly] {
                for fresh_hex_mode in [
                    FreshHexMode::Off,
                    FreshHexMode::OncePerTurn,
                    FreshHexMode::ExcludeTurnStart,
                ] {
                    let mut checked_actions = 0usize;
                    for seed_idx in 0..12usize {
                        let mut rs = RulesetConfig::canonical();
                        rs.turn_order_mode = turn_order;
                        rs.stealth_scoring = stealth_scoring;
                        rs.fresh_hex_mode = fresh_hex_mode;
                        let mut state = create_game(
                            &format!("stealth-parity-seed-{seed_idx}"),
                            3,
                            21,
                            rs,
                            None,
                        )
                        .expect("valid game");
                        // Advance ~30 legal actions so the maze has ~10+ tiles and rich Stealth shortcuts.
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
                        // Exercise both `turn_moved == true` (MoveThenPlay) and `false` (PlayThenMove)!
                        state.turn_moved = turn_order == TurnOrderMode::MoveThenPlay;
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
                        let actions = get_legal_actions(&state, 64);
                        let stealth_actions: Vec<GameAction> = actions
                            .into_iter()
                            .filter(|a| matches!(a, GameAction::PowerStealth { .. }))
                            .collect();
                        if stealth_actions.is_empty() {
                            continue;
                        }
                        let encoded = encode_actions(&state, &stealth_actions);
                        // Compare against ground-truth `apply_action` by disabling fast-path via `sudden_death = true`?
                        // Better: directly verify `a[49]` score delta and `a[50]` outlook delta against `apply_action`!
                        let eff_target = state.effective_target_points().max(1) as f32;
                        let score_before = state.players[actor as usize].score;
                        let ex_before = state.players[actor as usize].explorer.expect("explorer");
                        let steps = lablife_rules::types::STEPS_PER_MOVE + state.bonus_move_steps;
                        let (out_before, rw_before) =
                            lablife_ai_outlook_ref(&state, actor, ex_before, steps);
                        for (act, feat) in stealth_actions.iter().zip(encoded.iter()) {
                            let next = apply_action(&state, *act).expect("stealth legal");
                            let expected_delta =
                                ((next.players[actor as usize].score - score_before) as f32
                                    / eff_target)
                                    .clamp(-1.0, 1.0);
                            assert!(
                                (feat[49] - expected_delta).abs() < 1e-5,
                                "PowerStealth a[49] mismatch ({turn_order:?}, {stealth_scoring:?}, {fresh_hex_mode:?}): got {} vs expected {}",
                                feat[49],
                                expected_delta
                            );
                            if !matches!(next.phase, GamePhase::GameOver { .. })
                                && let Some(ex_after) = next.players[actor as usize].explorer
                            {
                                let (out_after, rw_after) =
                                    lablife_ai_outlook_ref(&next, actor, ex_after, steps);
                                let exp_out = ((out_after - out_before) / 5.0).clamp(-1.5, 1.5);
                                let exp_rw =
                                    ((rw_after as f32 - rw_before as f32) / 5.0).clamp(-1.0, 1.0);
                                assert!(
                                    (feat[50] - exp_out).abs() < 1e-4,
                                    "PowerStealth a[50] mismatch ({turn_order:?}, {stealth_scoring:?}, {fresh_hex_mode:?}): got {} vs expected {}",
                                    feat[50],
                                    exp_out
                                );
                                assert!(
                                    (feat[51] - exp_rw).abs() < 1e-4,
                                    "PowerStealth a[51] mismatch ({turn_order:?}, {stealth_scoring:?}, {fresh_hex_mode:?}): got {} vs expected {}",
                                    feat[51],
                                    exp_rw
                                );
                            }
                            checked_actions += 1;
                        }
                    }
                    assert!(
                        checked_actions >= 10,
                        "expected >= 10 verified stealth actions for ({turn_order:?}, {stealth_scoring:?}, {fresh_hex_mode:?}), got {checked_actions}"
                    );
                }
            }
        }
    }

    fn lablife_ai_outlook_ref(
        state: &GameState,
        actor: PlayerId,
        ex: ExplorerState,
        steps: u8,
    ) -> (f32, u8) {
        evaluate_move_outlook_and_runway_with_overlay2(
            state,
            actor,
            ex,
            steps,
            true,
            2,
            BoardOverlay2::None,
            None,
            None,
        )
    }
}

mod state_split_parity_tests {
    use super::super::{MP_ENCODER_HASH, STATE_DIM, encode_state, encode_state_and_actions};
    use lablife_rules::engine::{apply_action_mut, create_game, get_legal_actions};
    use lablife_rules::types::{
        ChaptersMode, CommandMode, CreativityMode, FaithMode, FreshHexMode, GamePhase,
        GoalSwapMode, HazardMoveMode, KnowHowMode, LuckMode, MarketMode, RulesetConfig,
        SanctuaryMode, SideHustleMode, TurnOrderMode, TwoPlayerMode, VoidBehavior,
    };

    fn hash_f32_bits(vals: &[f32; STATE_DIM]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &v in vals {
            let bits = v.to_bits();
            for b in bits.to_le_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        }
        h
    }

    fn v12_rich_ruleset(player_count: usize) -> RulesetConfig {
        let mut rs = RulesetConfig::canonical();
        rs.turn_order_mode = TurnOrderMode::ChoicePerTurn;
        rs.void_behavior = VoidBehavior::OptionalSwap;
        rs.goal_swap_mode = GoalSwapMode::Draw2Pick1;
        rs.hazard_move_mode = HazardMoveMode::Ricochet;
        rs.luck_mode = LuckMode::Sanctuary;
        rs.know_how_mode = KnowHowMode::RemoveAndDraw;
        rs.sanctuary_mode = SanctuaryMode::SelfAndPerimeter;
        rs.command_mode = CommandMode::HijackScore;
        rs.fresh_hex_mode = FreshHexMode::OncePerTurn;
        rs.market_mode = MarketMode::Open3;
        rs.creativity_mode = CreativityMode::BoardOrMarket;
        rs.faith_mode = FaithMode::TableGoalFallback;
        rs.chapters_mode = ChaptersMode::Midlife50;
        rs.side_hustle_mode = SideHustleMode::LuckOnly;
        rs.mid_stride_play = true;
        rs.last_lap_finale = true;
        if player_count == 2 {
            rs.two_player_mode = TwoPlayerMode::TwinExplorersMin;
        }
        rs
    }

    #[test]
    fn encoder_state_bit_exact_across_2p_to_6p() {
        let mut actual_hashes = Vec::new();
        for player_count in 2..=6usize {
            for variant in 0..2usize {
                let rs = if variant == 0 {
                    RulesetConfig::canonical()
                } else {
                    v12_rich_ruleset(player_count)
                };
                let mut state = create_game(
                    &format!("state-split-parity-{player_count}p-v{variant}"),
                    player_count,
                    18,
                    rs,
                    None,
                )
                .expect("valid game");

                let mut traj_hash: u64 = 0xcbf2_9ce4_8422_2325;
                for step in 0..60usize {
                    if matches!(state.phase, GamePhase::GameOver { .. }) {
                        break;
                    }
                    let sf = encode_state(&state);
                    let la = get_legal_actions(&state, 32);
                    let (sf_fused, _) = encode_state_and_actions(&state, &la);
                    for i in 0..STATE_DIM {
                        assert_eq!(
                            sf[i].to_bits(),
                            sf_fused[i].to_bits(),
                            "encode_state vs fused mismatch at dim {i}"
                        );
                    }
                    let sh = hash_f32_bits(&sf);
                    traj_hash ^= sh;
                    traj_hash = traj_hash.wrapping_mul(0x0100_0000_01b3);
                    if la.is_empty() {
                        break;
                    }
                    apply_action_mut(&mut state, la[(step * 7 + 3) % la.len()])
                        .expect("legal step");
                }
                actual_hashes.push((player_count, variant, traj_hash));
            }
        }
        assert_eq!(
            MP_ENCODER_HASH, 0xdadb_4720_b656_310e,
            "MP_ENCODER_HASH must remain invariant"
        );
        let expected_hashes = [
            (2usize, 0usize, 0xba95_fcbf_4d05_0077u64),
            (2, 1, 0x7a45_e4f7_3eb7_f84c),
            (3, 0, 0xa447_4831_5f81_2317),
            (3, 1, 0x070d_7d19_3b1b_d206),
            (4, 0, 0x8110_38f0_71fc_0e09),
            (4, 1, 0x6f38_4b41_b144_6e28),
            (5, 0, 0xb5b6_6929_1a7a_a1a4),
            (5, 1, 0x0de8_5622_10d0_4ca6),
            (6, 0, 0xadf3_d50b_4610_c2c3),
            (6, 1, 0xaf31_754c_67e2_3f31),
        ];
        assert_eq!(
            actual_hashes.as_slice(),
            &expected_hashes,
            "encode_state_with_ctx must produce bit-for-bit identical f32 vectors across 2P-6P"
        );
    }
}
