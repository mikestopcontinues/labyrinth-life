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
