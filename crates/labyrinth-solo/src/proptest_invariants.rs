use crate::config::{
    ArithmeticSubMode, BoardGeometry, CharmCommandTreatment, DefenseSlot, ErosionRule,
    ExtractionZone, GateRing, HeistSubMode, HunterMotion, SoloConfig,
};
use crate::engine::{apply_action, create_solo_game, get_all_legal_actions};
use crate::invariants::assert_solo_invariants;
use crate::types::{SoloPhase, SplitMix64};
use labyrinth_deck::DeckGenerationConfig;
use labyrinth_rules::types::{default_canonical_deck, CardDef};
use proptest::prelude::*;
use std::sync::{Arc, OnceLock};

fn shared_deck() -> Arc<[CardDef]> {
    static DECK: OnceLock<Arc<[CardDef]>> = OnceLock::new();
    DECK.get_or_init(|| {
        default_canonical_deck("solo-proptest", DeckGenerationConfig::default())
            .expect("canonical deck")
            .0
    })
    .clone()
}

fn arb_solo_config() -> impl Strategy<Value = SoloConfig> {
    (
        0u8..10u8,
        prop_oneof![
            Just(ErosionRule::None),
            Just(ErosionRule::WakeCollapse),
            Just(ErosionRule::RemoveGoalMatching),
            Just(ErosionRule::RemoveAnyUninhabited),
        ],
        prop_oneof![Just(DefenseSlot::Sanctuary), Just(DefenseSlot::KnowHow)],
        prop_oneof![
            Just(BoardGeometry::OpenTable),
            Just(BoardGeometry::ArenaR2),
            Just(BoardGeometry::PlaymatR3Pm9),
        ],
        prop_oneof![Just(0u8), Just(1u8), Just(2u8)],
    )
        .prop_map(|(arch_idx, erosion, defense, board, cc_ctrl)| {
            let mut cfg = match arch_idx {
                0 => SoloConfig::other_you_baseline(),
                1 => SoloConfig::shadow_hunt_baseline(),
                2 => {
                    let mut c = SoloConfig::shadow_hunt_baseline();
                    if let crate::config::SoloArchetypeConfig::ShadowHunt {
                        hunter_count,
                        hunter_motion,
                        ..
                    } = &mut c.archetype
                    {
                        *hunter_count = 1;
                        *hunter_motion = HunterMotion::LoudTriggeredOneHex;
                    }
                    c
                }
                3 => SoloConfig::devils_arithmetic_baseline(),
                4 => {
                    let mut c = SoloConfig::devils_arithmetic_baseline();
                    if let crate::config::SoloArchetypeConfig::DevilsArithmetic {
                        sub_mode, ..
                    } = &mut c.archetype
                    {
                        *sub_mode = ArithmeticSubMode::ContradictionRotate;
                    }
                    c
                }
                5 => SoloConfig::no_honor_baseline(),
                6 => {
                    let mut c = SoloConfig::no_honor_baseline();
                    if let crate::config::SoloArchetypeConfig::NoHonorAmongThieves {
                        sub_mode,
                        bank_target,
                        extraction_zone,
                        ..
                    } = &mut c.archetype
                    {
                        *sub_mode = HeistSubMode::AbyssalWager;
                        *bank_target = 12;
                        *extraction_zone = ExtractionZone::OriginReturn;
                    }
                    c
                }
                7 => SoloConfig::usurpers_wake_baseline(),
                8 => SoloConfig::ferryman_baseline(),
                _ => SoloConfig::ouroboros_baseline(),
            };
            cfg.common.erosion = erosion;
            cfg.common.defense_slot = defense;
            cfg.common.board = board;
            if cc_ctrl == 1 {
                cfg.common.charm_command = CharmCommandTreatment::StripDeck91;
            } else if cc_ctrl == 2 {
                cfg.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            }
            cfg
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn random_solo_games_preserve_120_card_conservation_and_invariants(
        cfg in arb_solo_config(),
        seed_val in any::<u64>(),
        action_seed in any::<u64>(),
    ) {
        let deck = shared_deck();
        let seed_str = format!("s-{seed_val:x}");
        let mut state = create_solo_game(&seed_str, cfg, deck).expect("create_solo_game");
        let init_v = assert_solo_invariants(&state);
        prop_assert!(init_v.is_empty(), "init violations: {init_v:?}");

        let mut rng = SplitMix64::new(action_seed);
        for step in 0..800usize {
            if matches!(state.phase, SoloPhase::GameOver { .. }) {
                break;
            }
            let legal = get_all_legal_actions(&state);
            prop_assert!(
                !legal.is_empty(),
                "zero legal actions at step {step} in phase {:?}",
                state.phase
            );
            let act = legal[rng.gen_range_usize(legal.len())];
            state = apply_action(&state, act).expect("apply legal action");
            let v = assert_solo_invariants(&state);
            prop_assert!(v.is_empty(), "violation after {act:?} at step {step}: {v:?}");
        }
    }
}

#[test]
fn ouroboros_r2_r2mid_r3_preserve_invariants_and_validate_triangle_inequality() {
    let deck = shared_deck();
    for (ring, max_c, board) in [
        (GateRing::Radius2, 14, BoardGeometry::OpenTable),
        (GateRing::Radius2Midpoints, 12, BoardGeometry::ArenaR2),
        (GateRing::Radius3, 19, BoardGeometry::PlaymatR3Pm9),
    ] {
        let mut cfg = SoloConfig::ouroboros_baseline();
        cfg.common.board = board;
        if let crate::config::SoloArchetypeConfig::OuroborosHex {
            gate_ring,
            max_circuit_cards,
            ..
        } = &mut cfg.archetype
        {
            *gate_ring = ring;
            *max_circuit_cards = max_c;
        }
        let mut state = create_solo_game("ouro-test", cfg, deck.clone()).expect("create ouroboros");
        assert_eq!(assert_solo_invariants(&state), [] as [String; 0]);
        let mut rng = SplitMix64::new(42);
        for _ in 0..300 {
            if matches!(state.phase, SoloPhase::GameOver { .. }) {
                break;
            }
            let legal = get_all_legal_actions(&state);
            assert_ne!(legal.len(), 0);
            let act = legal[rng.gen_range_usize(legal.len())];
            state = apply_action(&state, act).expect("step");
            assert_eq!(assert_solo_invariants(&state), [] as [String; 0]);
        }
    }

    // Triangle inequality rejection check.
    let mut bad = SoloConfig::ouroboros_baseline();
    if let crate::config::SoloArchetypeConfig::OuroborosHex {
        max_circuit_cards, ..
    } = &mut bad.archetype
    {
        *max_circuit_cards = 10;
    }
    assert!(bad.validate().is_err());
}

#[test]
fn determinize_pools_unseen_reserve_and_preserves_known_top_and_bottom() {
    use crate::cards::determinize_hidden_cards;

    let deck = shared_deck();
    let cfg = SoloConfig::no_honor_baseline();
    let mut state = create_solo_game("det-test", cfg, deck).expect("create no_honor");
    state.known_top_deck_count = 2;
    state.known_bottom_deck_count = 2;

    let orig_top = state.draw_pile[..2].to_vec();
    let orig_bot = state.draw_pile[state.draw_pile.len() - 2..].to_vec();
    let orig_hand = state.hand.clone();
    let orig_reserve = state.unseen_reserve.clone();
    let orig_mid = state.draw_pile[2..state.draw_pile.len() - 2].to_vec();

    let mut changed_reserve = false;
    let mut changed_mid = false;
    let mut rng = SplitMix64::new(999);
    for _ in 0..8 {
        determinize_hidden_cards(&mut state, &mut rng);
        assert_eq!(assert_solo_invariants(&state), [] as [String; 0]);
        assert_eq!(&state.draw_pile[..2], orig_top.as_slice());
        assert_eq!(&state.draw_pile[state.draw_pile.len() - 2..], orig_bot.as_slice());
        assert_eq!(state.hand, orig_hand);
        if state.unseen_reserve != orig_reserve {
            changed_reserve = true;
        }
        if state.draw_pile[2..state.draw_pile.len() - 2] != orig_mid[..] {
            changed_mid = true;
        }
    }
    assert!(changed_reserve, "unseen_reserve must be pooled in determinize_hidden_cards");
    assert!(changed_mid, "draw_pile middle must be shuffled in determinize_hidden_cards");
}

#[test]
fn strip_deck_91_excludes_exact_29_charm_command_cards_and_keeps_120_conservation() {
    use labyrinth_rules::types::Power;
    let deck = shared_deck();
    let mut cfg = SoloConfig::other_you_baseline();
    cfg.common.charm_command = CharmCommandTreatment::StripDeck91;
    let state = create_solo_game("strip91-test", cfg, deck).expect("create strip91");
    assert_eq!(state.stripped_reserve.len(), 29);
    for &cid in &state.stripped_reserve {
        let c = state.card(cid);
        assert!(c.has_power(Power::Charm) || c.has_power(Power::Command));
    }
    for &cid in state.draw_pile.iter().chain(&state.hand).chain(&state.unseen_reserve) {
        let c = state.card(cid);
        assert!(!c.has_power(Power::Charm) && !c.has_power(Power::Command));
    }
    assert_eq!(assert_solo_invariants(&state), [] as [String; 0]);
}

#[test]
fn sanctuary_global_cooldown_blocks_consecutive_turn_reuse() {
    let deck = shared_deck();
    let cfg = SoloConfig::shadow_hunt_baseline();
    let mut state = create_solo_game("sanc-cd", cfg, deck).expect("create shadow hunt");
    state.turn = 3;
    state.sanctuary_last_turn = Some(2);
    assert!(state.is_sanctuary_on_cooldown());
    state.turn = 4;
    assert!(!state.is_sanctuary_on_cooldown());
}

#[test]
fn ouroboros_rejects_disconnected_two_track_false_closure() {
    use crate::board::internal_can_reach_exact;
    use labyrinth_rules::types::{Facing, Portal, TileType};
    // Disconnected two-track tile: edges 0<->1 and 3<->4, separated by Walls at 2 and 5.
    let tiles = [
        TileType::East,
        TileType::West,
        TileType::Wall,
        TileType::East,
        TileType::West,
        TileType::Wall,
    ];
    assert!(internal_can_reach_exact(&tiles, 0, 0, Portal::Outer, Facing::In));
    assert!(!internal_can_reach_exact(&tiles, 3, 0, Portal::Outer, Facing::In));
    assert!(internal_can_reach_exact(&tiles, 0, 1, Portal::Outer, Facing::Out));
    assert!(!internal_can_reach_exact(&tiles, 3, 1, Portal::Outer, Facing::Out));
}

#[test]
fn dead_charm_command_preserves_exact_120_card_crn_shuffle() {
    let deck = shared_deck();
    let base = SoloConfig::usurpers_wake_baseline();
    let mut ctrl = base.clone();
    ctrl.common.charm_command = CharmCommandTreatment::DeadCharmCommand;

    let s_base = create_solo_game("crn-pair-42", base, deck.clone()).expect("base");
    let s_ctrl = create_solo_game("crn-pair-42", ctrl, deck).expect("ctrl");

    assert_eq!(s_base.hand, s_ctrl.hand);
    assert_eq!(s_base.draw_pile, s_ctrl.draw_pile);
    assert_eq!(s_base.unseen_reserve, s_ctrl.unseen_reserve);
    assert_eq!(s_base.board, s_ctrl.board);
    assert_eq!(s_ctrl.stripped_reserve.len(), 0);
    assert_eq!(assert_solo_invariants(&s_ctrl), [] as [String; 0]);
}

#[test]
fn other_you_even_turn_curiosity_stealth_and_wit_act_on_twin_b() {
    use crate::engine::{get_legal_actions};
    use crate::types::{ArchetypeState, SoloAction, SoloPhase};
    use labyrinth_rules::types::Power;

    let deck = shared_deck();
    let cfg = SoloConfig::other_you_baseline();
    let mut state = create_solo_game("twin-b-sym", cfg, deck).expect("create other_you");

    let (orig_a_facing, orig_b_facing, orig_b_coord) =
        if let ArchetypeState::OtherYou(oy) = &mut state.mode {
            oy.lead_is_a = false; // Even turn: Twin B is lead actor!
            (state.explorer.facing, oy.partner.facing, oy.partner.pos.coord)
        } else {
            panic!("expected OtherYou");
        };

    // 1. Curiosity must flip Twin B (NOT Twin A!).
    state.phase = SoloPhase::ResolvePower {
        power: Power::Curiosity,
        source_card_id: state.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let legal_cur = get_legal_actions(&state, 8);
    assert_eq!(
        legal_cur,
        vec![SoloAction::PowerCuriosity {
            facing: orig_b_facing.flip(),
        }]
    );
    let after_cur = apply_action(&state, legal_cur[0]).expect("apply curiosity");
    assert_eq!(after_cur.explorer.facing, orig_a_facing, "Twin A must not flip on even turn");
    if let ArchetypeState::OtherYou(oy) = &after_cur.mode {
        assert_eq!(oy.partner.facing, orig_b_facing.flip(), "Twin B must flip on even turn");
    }

    // 2. Stealth must teleport Twin B (NOT Twin A!).
    state.phase = SoloPhase::ResolvePower {
        power: Power::Stealth,
        source_card_id: state.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let legal_st = get_legal_actions(&state, 32);
    if let Some(SoloAction::PowerStealth { dest, facing }) = legal_st
        .iter()
        .copied()
        .find(|a| matches!(a, SoloAction::PowerStealth { dest, .. } if dest.coord != orig_b_coord))
    {
        let after_st = apply_action(&state, SoloAction::PowerStealth { dest, facing }).expect("apply stealth");
        assert_eq!(
            after_st.explorer.pos, state.explorer.pos,
            "Twin A must stay put when Twin B uses Stealth"
        );
        if let ArchetypeState::OtherYou(oy) = &after_st.mode {
            assert_eq!(oy.partner.pos, dest, "Twin B must teleport on even turn Stealth");
        }
        assert_eq!(assert_solo_invariants(&after_st), [] as [String; 0]);
    }

    // 3. Wit must offer powers from Twin B's card (NOT Twin A's card!).
    let b_powers = state
        .card(state.board.get(&orig_b_coord).expect("twin b card").card_id)
        .powers;
    state.phase = SoloPhase::ResolvePower {
        power: Power::Wit,
        source_card_id: state.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let legal_wit = get_legal_actions(&state, 8);
    for a in &legal_wit {
        if let SoloAction::PowerWit { power } = a {
            assert!(
                b_powers.contains(power),
                "even-turn Wit offered {power:?} which is not on Twin B's hex {b_powers:?}"
            );
        }
    }
}

#[test]
fn devils_arithmetic_step_move_precedes_split_pivot_and_charm_drops_equal_swaps() {
    use crate::engine::get_legal_actions;
    use crate::types::{AfterSoloMove, ArchetypeState, MoveKind, SoloAction, SoloActor, SoloPhase};
    use labyrinth_rules::types::Power;

    let deck = shared_deck();
    let cfg = SoloConfig::devils_arithmetic_baseline();
    let mut state = create_solo_game("da-order", cfg, deck).expect("create da");

    // StepMove MUST precede SplitPivot so rollouts advance forward on tie-breaks!
    state.phase = SoloPhase::Move {
        actor: SoloActor::Primary,
        steps_remaining: 5,
        kind: MoveKind::Command {
            ignore_hazards: false,
            split_pivot_available: true,
        },
        after: AfterSoloMove::EndTurn,
        start_coord: state.explorer.pos.coord,
        hit_hazard_this_move: false,
        entered_other_hex_this_move: false,
    };
    let legal_mv = get_legal_actions(&state, 8);
    assert!(
        matches!(legal_mv.first(), Some(SoloAction::StepMove { .. })),
        "StepMove must precede SplitPivot: {legal_mv:?}"
    );
    assert!(
        matches!(legal_mv.last(), Some(SoloAction::SplitPivot { .. })),
        "SplitPivot must be last: {legal_mv:?}"
    );

    // Equal counts [4, 4, 4] must offer NO Charm swap actions; [0, 0, 2] allows shifting 0-Poison!
    if let ArchetypeState::DevilsArithmetic(da) = &mut state.mode {
        da.tribute_counts = [4, 4, 4];
    }
    state.phase = SoloPhase::ResolvePower {
        power: Power::Charm,
        source_card_id: state.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let equal_charm = get_legal_actions(&state, 8);
    assert_eq!(equal_charm, vec![SoloAction::PowerFizzle]);

    if let ArchetypeState::DevilsArithmetic(da) = &mut state.mode {
        da.tribute_counts = [0, 0, 2];
    }
    let endgame_charm = get_legal_actions(&state, 8);
    assert_eq!(
        endgame_charm,
        vec![
            SoloAction::PowerCharmSwapTributes { slot_a: 0, slot_b: 2 },
            SoloAction::PowerCharmSwapTributes { slot_a: 1, slot_b: 2 },
        ]
    );
}
