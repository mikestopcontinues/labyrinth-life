use lablife_ai::encoder::{
    ACTION_DIM, MP_ENCODER_HASH, RULE_DIM, STATE_DIM, encode_actions, encode_actions_legal,
    encode_state, encode_state_and_actions_legal, get_candidate_actions,
};
use lablife_ai::fast_net::FastNet;
use lablife_ai::heuristic::{AiDifficulty, choose_ai_action};
use lablife_ai::mcts::{
    MctsConfig, MctsSession, SearchStrategy, determinize_hidden_info, hash_encoded_leaf_128,
    run_mcts_with_session,
};
use lablife_ai::simulate::run_heuristic_simulation;
use lablife_core::DeckGenerationConfig;
use lablife_rules::engine::{
    apply_action_mut, create_game, get_legal_actions, validate_invariants,
};
use lablife_rules::types::{
    BoardTopology, ChaptersMode, CharmMode, CommandMode, DefenseSlot, FreshHexMode, GameAction,
    GamePhase, GoalSwapMode, HazardMoveMode, LuckMode, PhilosophyMode, RulesetSpec, SanctuaryScope,
    SideHustleMode, StealthMode, default_canonical_deck,
};

fn v13_presets() -> Vec<RulesetSpec> {
    vec![
        RulesetSpec::canonical(),
        RulesetSpec::playmat18(),
        RulesetSpec {
            board: BoardTopology::Playmat18,
            hazard_move: HazardMoveMode::Ricochet,
            fresh_hex: FreshHexMode::OncePerTurn,
            goal_swap: GoalSwapMode::Draw1PickHand,
            defense: DefenseSlot::KnowHow {
                sanctuary: SanctuaryScope::CardOnly,
                luck: LuckMode::ReplaceHand,
                philosophy: PhilosophyMode::KeepGoalHand,
            },
            command: CommandMode::Hijack3,
            stealth: StealthMode::LocalTeleport,
            charm: CharmMode::PeekAndSwap,
            chapters: ChaptersMode::ThreeAct3366,
            side_hustle: SideHustleMode::LuckOnly,
            greed_reinvention: true,
        },
        RulesetSpec {
            defense: DefenseSlot::Philosophy {
                sanctuary: SanctuaryScope::SelfAndCard,
                luck: LuckMode::Draw2Keep3,
            },
            command: CommandMode::Canon3,
            stealth: StealthMode::WhiteOrSameCard,
            charm: CharmMode::FlipAndPeek,
            chapters: ChaptersMode::Midlife50,
            side_hustle: SideHustleMode::KnowHowOnly,
            ..RulesetSpec::canonical()
        },
        RulesetSpec {
            defense: DefenseSlot::Luck {
                sanctuary: SanctuaryScope::SelfOrCard,
                philosophy: PhilosophyMode::DiscardDraw2Pick1,
            },
            command: CommandMode::Canon5,
            stealth: StealthMode::SameCardOnly,
            chapters: ChaptersMode::LateTwist66,
            side_hustle: SideHustleMode::GreedOnly,
            ..RulesetSpec::canonical()
        },
    ]
}

#[test]
fn full_v13_games_preserve_invariants_across_all_modes() {
    let (deck, _) =
        default_canonical_deck("ai-v13", DeckGenerationConfig::default()).expect("deck");
    let decks = vec![deck; 2];
    for (idx, rs) in v13_presets().into_iter().enumerate() {
        let rep = run_heuristic_simulation(
            &format!("v13-{idx}"),
            &format!("ai-v13-{idx}"),
            2,
            &[AiDifficulty::Medium, AiDifficulty::Hard],
            12,
            &rs,
            Some(&decks),
            240,
            true,
        )
        .expect("simulation");
        assert_eq!(
            rep.invariant_violation_count, 0,
            "preset {idx} violated invariants"
        );
    }
}

#[test]
fn hard_beats_easy_decisively_in_rust() {
    let rep = run_heuristic_simulation(
        "hard-vs-easy",
        "hve-v13",
        16,
        &[AiDifficulty::Hard, AiDifficulty::Easy],
        10,
        &RulesetSpec::canonical(),
        None,
        240,
        true,
    )
    .expect("sim");
    assert_eq!(rep.invariant_violation_count, 0);
    assert!(
        rep.win_rate_by_seat[0] > rep.win_rate_by_seat[1],
        "expected Hard > Easy, got {:?}",
        rep.win_rate_by_seat
    );
}

#[test]
fn encoder_never_peeks_hidden_draw_pile_or_unpeeked_opponent_hand() {
    let mut s1 = create_game("blind-v13", 3, 14, RulesetSpec::canonical(), None).expect("game");
    while matches!(
        s1.phase,
        GamePhase::SetupGoal { .. }
            | GamePhase::SetupPlace { .. }
            | GamePhase::SetupExplorer { .. }
    ) {
        let a = get_legal_actions(&s1, 4)[0];
        apply_action_mut(&mut s1, a).expect("setup");
    }
    let mut s2 = s1.clone();
    let dlen = s2.draw_pile.len();
    s2.draw_pile.swap(0, dlen - 1);
    std::mem::swap(&mut s2.players[1].hand[0], &mut s2.draw_pile[1]);

    let sf1 = encode_state(&s1);
    let sf2 = encode_state(&s2);
    assert_eq!(sf1, sf2, "state leaked hidden draw_pile or opponent hand");

    let mut rng = 77u32;
    let cands = get_candidate_actions(&s1, &mut rng);
    let af1 = encode_actions(&s1, &cands);
    let af2 = encode_actions(&s2, &cands);
    assert_eq!(af1, af2, "actions leaked hidden draw_pile or opponent hand");
}

#[test]
fn determinize_preserves_revealed_hand_cards_and_shuffles_hidden_cards() {
    let rs = RulesetSpec {
        charm: CharmMode::FlipAndPeek,
        ..RulesetSpec::canonical()
    };
    let mut state = create_game("det-v13", 3, 14, rs, None).expect("game");
    while matches!(
        state.phase,
        GamePhase::SetupGoal { .. }
            | GamePhase::SetupPlace { .. }
            | GamePhase::SetupExplorer { .. }
    ) {
        let a = get_legal_actions(&state, 4)[0];
        apply_action_mut(&mut state, a).expect("setup");
    }
    state.players[1].reveal_hand_to(0);
    let p1_expected = state.players[1].hand.clone();
    let mut p2_changed = false;
    let p2_orig = state.players[2].hand.clone();
    let mut rng = 999u32;
    for _ in 0..16 {
        let det = determinize_hidden_info(&state, 0, &mut rng);
        assert_eq!(det.players[1].hand, p1_expected);
        if det.players[2].hand != p2_orig {
            p2_changed = true;
        }
        assert_eq!(validate_invariants(&det), Vec::<String>::new());
    }
    assert!(p2_changed, "unrevealed opponent hand should shuffle");
}

#[test]
fn fast_net_round_trip_rejects_bad_headers() {
    assert_eq!(RULE_DIM, 64);
    assert_eq!(STATE_DIM, 384);
    assert_eq!(ACTION_DIM, 128);

    let net = FastNet::deterministic_random(42);
    let bytes = net.to_bytes();
    let loaded = FastNet::from_bytes(&bytes).expect("round-trip LLNN");
    assert!(loaded.validate_finite().is_ok());

    let mut bad_hdr = bytes.clone();
    bad_hdr[..4].copy_from_slice(b"LAZ4");
    assert!(FastNet::from_bytes(&bad_hdr).is_err());

    let mut bad_hash = bytes;
    bad_hash[28..36].copy_from_slice(&(!MP_ENCODER_HASH).to_le_bytes());
    assert!(FastNet::from_bytes(&bad_hash).is_err());
}

#[test]
#[should_panic(expected = "64")]
fn fast_net_evaluate_rejects_oversized_k() {
    let net = FastNet::deterministic_random(42);
    let sf = [0.0f32; STATE_DIM];
    let too_many = vec![[0.0f32; ACTION_DIM]; 65];
    let _ = net.evaluate(&sf, &too_many, 2);
}

#[test]
#[should_panic(expected = "64")]
fn fast_net_evaluate_batch_rejects_oversized_k() {
    let net = FastNet::deterministic_random(42);
    let sf = [0.0f32; STATE_DIM];
    let too_many = vec![[0.0f32; ACTION_DIM]; 65];
    let _ = net.evaluate_batch(&[sf], &[too_many.as_slice()], 2);
}

#[test]
fn mcts_and_leaf_hash_and_session_work_cleanly_on_v13() {
    let net = FastNet::deterministic_random(7);
    let rs = RulesetSpec {
        charm: CharmMode::PeekAndSwap,
        defense: DefenseSlot::KnowHow {
            sanctuary: SanctuaryScope::SelfOrCard,
            luck: LuckMode::ReplaceHand,
            philosophy: PhilosophyMode::KeepGoalHand,
        },
        ..RulesetSpec::canonical()
    };
    let mut state = create_game("mcts-v13", 2, 12, rs, None).expect("game");
    let mut rng = 55u32;
    let mut sess = MctsSession::new();
    let cfg = MctsConfig {
        strategy: SearchStrategy::Gumbel {
            simulations: 12,
            determinizations: 1,
            top_k: 4,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            gumbel_noise: false,
            fast_argmax_clinch: true,
            temperature: 0.0,
        },
        record_features: true,
    };
    for _ in 0..8 {
        if matches!(state.phase, GamePhase::GameOver { .. }) {
            break;
        }
        let res = run_mcts_with_session(&state, &net, &cfg, &mut rng, Some(&mut sess));
        let (sf, af) = encode_state_and_actions_legal(&state, &[res.chosen_action]);
        let h1 = hash_encoded_leaf_128(&sf, &af);
        let af2 = encode_actions_legal(&state, &[res.chosen_action]);
        let h2 = hash_encoded_leaf_128(&sf, &af2);
        assert_eq!(h1, h2);
        let prev = state.clone();
        apply_action_mut(&mut state, res.chosen_action).expect("apply mcts action");
        sess.advance_after_action(&prev, res.chosen_action, &state);
    }
    let _ = choose_ai_action(&state, AiDifficulty::Hard, &mut rng);
    let _ = GameAction::PowerFizzle;
}

#[test]
fn local_teleport_stealth_pruning_retains_goal_scoring_and_preserves_encoder_hash() {
    use lablife_ai::heuristic::{measure_safe_runway, prune_candidate_indices};
    use lablife_rules::engine::shares_power_with_goal;
    use lablife_rules::hex::{ALL_EDGES, neighbor_coord};
    use lablife_rules::types::{
        ExplorerState, PendingPowerContext, PlacedCard, Power, PowerSourceKey,
    };

    assert_eq!(MP_ENCODER_HASH, 0x419b_39eb_ac5b_8c57);

    let rs = RulesetSpec {
        stealth: StealthMode::LocalTeleport,
        fresh_hex: FreshHexMode::OncePerTurn,
        ..RulesetSpec::canonical()
    };
    let mut state = create_game("stealth-prune-v13", 2, 16, rs, None).expect("game");
    while matches!(
        state.phase,
        GamePhase::SetupGoal { .. }
            | GamePhase::SetupPlace { .. }
            | GamePhase::SetupExplorer { .. }
    ) {
        let a = get_legal_actions(&state, 4)[0];
        apply_action_mut(&mut state, a).expect("setup");
    }

    // Surround the actor's origin hex with 6 cards from the draw pile so LocalTeleport exposes
    // far more than 48 (up to ~84) legal PowerStealth destination/facing actions.
    let me_id = state.active_player_index;
    let my_card_coord = state.players[me_id as usize]
        .explorer
        .expect("explorer")
        .pos
        .coord;
    for edge in ALL_EDGES {
        let n_coord = neighbor_coord(my_card_coord, edge);
        if !state.board.contains_key(&n_coord)
            && let Some(cid) = state.draw_pile.pop()
        {
            state.board.insert(
                n_coord,
                PlacedCard {
                    coord: n_coord,
                    card_id: cid,
                    rotation: 0,
                    under_stack: None,
                },
            );
        }
    }
    let has_goal_neighbor = ALL_EDGES.iter().any(|&edge| {
        let nc = neighbor_coord(my_card_coord, edge);
        state.board.get(&nc).is_some_and(|p| {
            shares_power_with_goal(&state, &state.players[me_id as usize], p.card_id)
        })
    });
    if !has_goal_neighbor
        && let Some(pos) = state
            .draw_pile
            .iter()
            .position(|&cid| shares_power_with_goal(&state, &state.players[me_id as usize], cid))
    {
        let goal_match_cid = state.draw_pile.swap_remove(pos);
        let nc = neighbor_coord(my_card_coord, 0);
        if let Some(slot) = state.board.get_mut(&nc) {
            state.draw_pile.push(slot.card_id);
            slot.card_id = goal_match_cid;
        }
    }

    let source_key = PowerSourceKey::Played(state.players[me_id as usize].hand[0]);
    state.phase = GamePhase::ResolvePower {
        pending: PendingPowerContext {
            power: Power::Stealth,
            source_key,
            chain_sources: vec![source_key],
            chain_powers_mask: Power::Stealth.bit(),
            greed_depth: 0,
        },
        is_greed_bonus: false,
    };

    let all_actions = get_legal_actions(&state, 200);
    let stealth_count = all_actions
        .iter()
        .filter(|a| matches!(a, GameAction::PowerStealth { .. }))
        .count();
    assert!(
        stealth_count > 48,
        "expected > 48 legal LocalTeleport PowerStealth actions, got {stealth_count}"
    );

    let goal_matching_best_idx = all_actions
        .iter()
        .enumerate()
        .filter_map(|(idx, &a)| {
            if let GameAction::PowerStealth { dest, facing } = a
                && dest.coord != my_card_coord
                && state.board.get(&dest.coord).is_some_and(|p| {
                    shares_power_with_goal(&state, &state.players[me_id as usize], p.card_id)
                })
            {
                let rw = measure_safe_runway(&state, ExplorerState { pos: dest, facing }, 3);
                Some((idx, rw))
            } else {
                None
            }
        })
        .max_by_key(|&(_, rw)| rw)
        .expect("at least one goal-matching teleport destination");

    // Repeatedly prune down to 16 slots across varying RNG seeds; the best goal-scoring target
    // must be retained every single time instead of randomly discarded.
    for seed in [1u32, 7, 42, 1337, 99_999] {
        let mut rng = seed;
        let kept = prune_candidate_indices(&state, &all_actions, 16, &mut rng, me_id);
        assert_eq!(kept.len(), 16);
        assert!(
            kept.contains(&goal_matching_best_idx.0),
            "seed={seed}: expected top goal-scoring PowerStealth action (idx={}, rw={}) to survive pruning",
            goal_matching_best_idx.0,
            goal_matching_best_idx.1
        );
    }
}
