use crate::engine::{apply_action, create_game, get_legal_actions, validate_invariants};
use crate::types::{
    CardDef, ChaptersMode, CommandMode, CreativityMode, DeckExhaustionMode, DevianceMode,
    FaithMode, FreshHexMode, GamePhase, GoalSwapMode, HazardMoveMode, KnowHowMode, LuckMode,
    MarketMode, PlaymatRimMode, RulesetConfig, SanctuaryMode, SideHustleMode, TurnOrderMode,
    TwoPlayerMode, VoidBehavior, default_canonical_deck,
};
use lablife_core::DeckGenerationConfig;
use proptest::prelude::*;
use std::sync::{Arc, OnceLock};

fn shared_test_deck() -> Arc<[CardDef]> {
    static DECK: OnceLock<Arc<[CardDef]>> = OnceLock::new();
    DECK.get_or_init(|| {
        default_canonical_deck("proptest-canonical", DeckGenerationConfig::default())
            .expect("canonical deck")
            .0
    })
    .clone()
}

fn arb_ruleset() -> impl Strategy<Value = RulesetConfig> {
    let part1 = (
        prop_oneof![
            Just(TurnOrderMode::MoveThenPlay),
            Just(TurnOrderMode::PlayThenMove),
            Just(TurnOrderMode::ChoicePerTurn),
        ],
        prop_oneof![
            Just((0i16, -1i16, -1i16)),
            Just((-1, -1, 0)),
            Just((-1, -1, -1)),
            Just((-1, 0, 0)),
        ],
        prop_oneof![
            Just(VoidBehavior::ReplaceGoal),
            Just(VoidBehavior::OptionalSwap),
        ],
        prop_oneof![
            Just(GoalSwapMode::BlindTop),
            Just(GoalSwapMode::Draw2Pick1),
            Just(GoalSwapMode::Crossroads3),
        ],
        prop_oneof![
            Just(HazardMoveMode::StopOnHazard),
            Just(HazardMoveMode::RicochetWallsStopVoid),
            Just(HazardMoveMode::Ricochet),
        ],
        prop_oneof![
            Just(LuckMode::DiscardAndDraw),
            Just(LuckMode::Draw2Keep3),
            Just(LuckMode::Draw3Keep3),
            Just(LuckMode::TopDeckPower),
            Just(LuckMode::Sanctuary),
        ],
    );
    let part2 = (
        prop_oneof![
            Just((KnowHowMode::RemoveOnly, DevianceMode::SwapCards)),
            Just((KnowHowMode::RemoveAndDraw, DevianceMode::SwapCards)),
            Just((KnowHowMode::Sanctuary, DevianceMode::SwapCards)),
            Just((KnowHowMode::RemoveOnly, DevianceMode::Sanctuary)),
        ],
        prop_oneof![
            Just(SanctuaryMode::SelfOnly),
            Just(SanctuaryMode::PerimeterOnly),
            Just(SanctuaryMode::SelfAndPerimeter),
            Just(SanctuaryMode::PerimeterAndInhabitants),
            Just(SanctuaryMode::SelfOrPerimeter),
        ],
        prop_oneof![
            Just((CommandMode::Canonical, 5u8)),
            Just((CommandMode::Canonical, 3u8)),
            Just((CommandMode::PositionalOnly, 5u8)),
            Just((CommandMode::PositionalOnly, 3u8)),
            Just((CommandMode::HijackScore, 3u8)),
        ],
        prop_oneof![
            Just(DeckExhaustionMode::ReshuffleDiscard),
            Just(DeckExhaustionMode::SuddenDeathOnly),
            Just(DeckExhaustionMode::SuddenDeathOrArmageddon),
        ],
        prop_oneof![
            Just(FreshHexMode::Off),
            Just(FreshHexMode::OncePerTurn),
            Just(FreshHexMode::ExcludeTurnStart),
        ],
        (any::<bool>(), any::<bool>()),
    );
    let part3 = (
        any::<bool>(),
        prop_oneof![
            Just(ChaptersMode::Off),
            Just(ChaptersMode::Midlife50),
            Just(ChaptersMode::LateTwist66),
            Just(ChaptersMode::ThreeAct33_66),
        ],
        prop_oneof![
            Just(SideHustleMode::Off),
            Just(SideHustleMode::LuckOnly),
            Just(SideHustleMode::KnowHowOnly),
            Just(SideHustleMode::GreedOnly),
        ],
        any::<bool>(),
        any::<bool>(),
    );
    let part4 = (
        prop_oneof![
            Just(MarketMode::BlindDeck),
            Just(MarketMode::Open2),
            Just(MarketMode::Open3),
        ],
        prop_oneof![
            Just(CreativityMode::BoardOnly),
            Just(CreativityMode::BoardOrMarket),
        ],
        prop_oneof![
            Just(FaithMode::OwnGoalOnly),
            Just(FaithMode::TableGoalFallback),
        ],
        prop_oneof![
            Just(TwoPlayerMode::Standard),
            Just(TwoPlayerMode::TwinExplorersMin),
            Just(TwoPlayerMode::TwinExplorersSum),
        ],
    );
    (part1, part2, part3, part4).prop_map(
        |(
            (turn_order, (mm, de, vp), void_behavior, goal_swap, hazard_move, luck),
            ((kh, dev), sanc_mode, (cmd_mode, cmd_steps), deck_mode, fresh_hex, (opt_pow, playmat)),
            (greed_reinv, chapters_mode, side_hustle, last_lap, mid_stride),
            (market_mode, creativity_mode, faith_mode, two_player_mode),
        )| {
            let (kh, dev) = if luck == LuckMode::Sanctuary {
                (
                    if kh == KnowHowMode::Sanctuary {
                        KnowHowMode::RemoveOnly
                    } else {
                        kh
                    },
                    DevianceMode::SwapCards,
                )
            } else {
                (kh, dev)
            };
            let goal_swap = if market_mode != MarketMode::BlindDeck
                && goal_swap == GoalSwapMode::Crossroads3
            {
                GoalSwapMode::Draw2Pick1
            } else {
                goal_swap
            };
            let creativity_mode = if market_mode == MarketMode::BlindDeck
                && creativity_mode == CreativityMode::BoardOrMarket
            {
                CreativityMode::BoardOnly
            } else {
                creativity_mode
            };
            RulesetConfig {
                turn_order_mode: turn_order,
                match_points: 3,
                mismatch_points: mm,
                dead_end_penalty: de,
                void_points: vp,
                void_behavior,
                goal_swap_mode: goal_swap,
                hazard_move_mode: hazard_move,
                luck_mode: luck,
                know_how_mode: kh,
                deviance_mode: dev,
                sanctuary_mode: sanc_mode,
                command_mode: cmd_mode,
                command_steps: cmd_steps,
                deck_exhaustion_mode: deck_mode,
                fresh_hex_mode: fresh_hex,
                optional_power: opt_pow,
                infinite_playmat: playmat,
                playmat_rim_mode: if playmat {
                    PlaymatRimMode::Half9Loops
                } else {
                    PlaymatRimMode::Full18Loops
                },
                greed_reinvention: greed_reinv,
                chapters_mode,
                side_hustle_mode: side_hustle,
                last_lap_finale: last_lap,
                mid_stride_play: mid_stride,
                market_mode,
                creativity_mode,
                faith_mode,
                two_player_mode,
                ..RulesetConfig::canonical()
            }
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// Unconditional state-machine invariant check across randomized legal action sequences
    /// covering every rule axis, 2P-6P, and running even in `--release` builds!
    #[test]
    fn random_legal_games_preserve_all_invariants_unconditionally(
        ruleset in arb_ruleset(),
        players in 2usize..=6usize,
        target in 10i16..=24i16,
        seed_val in any::<u64>(),
        action_seed in any::<u64>(),
    ) {
        let deck = shared_test_deck();
        let seed_str = format!("prop-{seed_val:x}");
        let mut state = create_game(&seed_str, players, target, ruleset, Some(deck))
            .expect("create_game");
        let init_v = validate_invariants(&state);
        prop_assert!(init_v.is_empty(), "initial invariant violation: {init_v:?}");

        let mut rng = action_seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        for step in 0..320usize {
            if matches!(state.phase, GamePhase::GameOver { .. }) {
                break;
            }
            let legal = get_legal_actions(&state, 64);
            prop_assert!(
                !legal.is_empty(),
                "non-terminal state at step {step} (phase {:?}) had zero legal actions",
                state.phase
            );
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let idx = (rng as usize) % legal.len();
            let act = legal[idx];
            match apply_action(&state, act) {
                Ok(next) => state = next,
                Err(err) => prop_assert!(false, "legal action {act:?} failed at step {step}: {err:?}"),
            }

            // Unconditional invariant check (active in both debug and `--release`!).
            let violations = validate_invariants(&state);
            prop_assert!(
                violations.is_empty(),
                "invariant violation at step {step} after {act:?}: {violations:?}"
            );
        }
    }
}
