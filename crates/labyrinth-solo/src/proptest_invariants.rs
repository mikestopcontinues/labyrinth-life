use crate::config::{
    ArithmeticSubMode, BoardGeometry, CharmCommandTreatment, ClockCoupling, DefenseSlot,
    ErosionRule, ExtractionZone, GateRing, HeistSubMode, HunterMotion, OtherYouSynergy,
    SoloArchetypeConfig, SoloConfig, TwinCollisionRule,
};
use crate::engine::{apply_action, create_solo_game, get_all_legal_actions};
use crate::invariants::assert_solo_invariants;
use crate::types::{ArchetypeState, SoloActor, SoloPhase, SplitMix64};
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
        0u8..26u8,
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
        prop_oneof![
            Just(labyrinth_rules::types::TurnOrderMode::PlayThenMove),
            Just(labyrinth_rules::types::TurnOrderMode::MoveThenPlay),
            Just(labyrinth_rules::types::TurnOrderMode::ChoicePerTurn),
        ],
        prop_oneof![
            Just(crate::config::SoloLuckMode::Draw2Keep3ReturnBottom),
            Just(crate::config::SoloLuckMode::TopDeckPower),
            Just(crate::config::SoloLuckMode::DiscardAndDraw),
        ],
    )
        .prop_map(|(arch_idx, erosion, defense, board, cc_ctrl, turn_order, luck_mode)| {
            use crate::config::{
                ArithmeticContractLaw, ArithmeticVerbSet, HunterRelocation, OtherYouSynergy,
                OverpayPenalty, PatronMotion, PatronScoring, RivalBoardMode, ShadowPredatorMode,
                SoloArchetypeConfig, StalkerBountyMode, StrikeSeverity, TwinCollisionRule,
                UsurperCoupRule, UsurperObsession,
            };
            let mut cfg = match arch_idx {
                0 => SoloConfig::other_you_baseline(),
                1 => SoloConfig::shadow_hunt_baseline(),
                2 => {
                    let mut c = SoloConfig::shadow_hunt_baseline();
                    if let SoloArchetypeConfig::ShadowHunt {
                        hunter_count,
                        hunter_motion,
                        strike_relocation,
                        stalker_signature,
                        predator_mode,
                        dare_bonus,
                        ..
                    } = &mut c.archetype
                    {
                        *hunter_count = 1;
                        *hunter_motion = HunterMotion::LoudTriggeredOneHex;
                        *strike_relocation = HunterRelocation::StayPutStun1;
                        *stalker_signature = true;
                        *predator_mode = ShadowPredatorMode::TheGaze;
                        *dare_bonus = true;
                    }
                    c
                }
                3 => SoloConfig::devils_arithmetic_baseline(),
                4 => {
                    let mut c = SoloConfig::devils_arithmetic_baseline();
                    if let SoloArchetypeConfig::DevilsArithmetic {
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
                    if let SoloArchetypeConfig::NoHonorAmongThieves {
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
                9 => SoloConfig::ouroboros_baseline(),
                10 => {
                    let mut c = SoloConfig::usurpers_wake_baseline();
                    if let SoloArchetypeConfig::UsurpersWake {
                        obsession,
                        coup,
                        rival_starting_claims,
                        ..
                    } = &mut c.archetype
                    {
                        *obsession = UsurperObsession::FixedRedirectDenyStun;
                        *coup = UsurperCoupRule::DenialCoup {
                            target: 10,
                            margin: 6,
                        };
                        *rival_starting_claims = 1;
                    }
                    c
                }
                11 => {
                    let mut c = SoloConfig::devils_arithmetic_baseline();
                    if let SoloArchetypeConfig::DevilsArithmetic {
                        contract_law,
                        verb_set,
                        seal_dividend,
                        ..
                    } = &mut c.archetype
                    {
                        *contract_law = ArithmeticContractLaw::FinePrint;
                        *verb_set = ArithmeticVerbSet::LockPowerAndTransferTribute;
                        *seal_dividend = true;
                    }
                    c
                }
                12 => {
                    let mut c = SoloConfig::devils_arithmetic_baseline();
                    if let SoloArchetypeConfig::DevilsArithmetic {
                        tribute_split,
                        contract_law,
                        verb_set,
                        overpay_penalty,
                        ..
                    } = &mut c.archetype
                    {
                        *tribute_split = [2, 4, 6];
                        *contract_law = ArithmeticContractLaw::LowestMonopoly;
                        *verb_set = ArithmeticVerbSet::MuteAndSwapContracts;
                        *overpay_penalty = OverpayPenalty::SoftReopen;
                    }
                    c
                }
                13 => {
                    let mut c = SoloConfig::other_you_baseline();
                    if let SoloArchetypeConfig::TheOtherYou {
                        choose_lead,
                        synergy,
                        collision_rule,
                        follow_steps,
                        mentor_persona,
                        spent_reunion,
                        max_sync_gap,
                        ..
                    } = &mut c.archetype
                    {
                        *choose_lead = true;
                        *synergy = OtherYouSynergy::HarmonicOrbit;
                        *collision_rule = TwinCollisionRule::SwapGoals;
                        *follow_steps = 3;
                        *mentor_persona = true;
                        *spent_reunion = true;
                        *max_sync_gap = None;
                    }
                    c
                }
                14 => {
                    let mut c = SoloConfig::patron_tour_baseline();
                    if let SoloArchetypeConfig::PatronTour {
                        motion,
                        scoring,
                        taste_persona,
                        ..
                    } = &mut c.archetype
                    {
                        *motion = PatronMotion::Rotate60Cw;
                        *scoring = PatronScoring::DualLens;
                        *taste_persona = true;
                    }
                    c
                }
                15 => {
                    let mut c = SoloConfig::patron_tour_baseline();
                    if let SoloArchetypeConfig::PatronTour {
                        motion,
                        open_commissions,
                        ..
                    } = &mut c.archetype
                    {
                        *motion = PatronMotion::WanderingCelebrity;
                        *open_commissions = 2;
                    }
                    c
                }
                16 => {
                    let mut c = SoloConfig::usurpers_wake_baseline();
                    c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
                    if let SoloArchetypeConfig::UsurpersWake {
                        obsession,
                        rival_board_mode,
                        auditor_spotlight,
                        win_race_target,
                        rival_race_target,
                        ..
                    } = &mut c.archetype
                    {
                        *obsession = UsurperObsession::FixedRedirectDenyStun;
                        *rival_board_mode = RivalBoardMode::HexArrowSeek;
                        *auditor_spotlight = true;
                        *win_race_target = Some(10);
                        *rival_race_target = Some(8);
                    }
                    c
                }
                17 => {
                    let mut c = SoloConfig::usurpers_wake_baseline();
                    c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
                    if let SoloArchetypeConfig::UsurpersWake {
                        obsession,
                        rival_board_mode,
                        auditor_spotlight,
                        win_race_target,
                        rival_race_target,
                        ..
                    } = &mut c.archetype
                    {
                        *obsession = UsurperObsession::FixedRedirectDenyStun;
                        *rival_board_mode = if cc_ctrl == 0 {
                            RivalBoardMode::ClockworkAdvance
                        } else {
                            RivalBoardMode::HexArrowSeekFast
                        };
                        *auditor_spotlight = true;
                        *win_race_target = Some(11);
                        *rival_race_target = Some(5);
                    }
                    c
                }
                18 => {
                    let mut c = SoloConfig::patron_tour_baseline();
                    if let SoloArchetypeConfig::PatronTour {
                        motion,
                        taste_persona,
                        taste_bonus_pts,
                        restless_burn_cards,
                        ..
                    } = &mut c.archetype
                    {
                        *motion = if cc_ctrl == 0 {
                            PatronMotion::Rotate60Cw
                        } else {
                            PatronMotion::WanderingCelebrity
                        };
                        *taste_persona = true;
                        *taste_bonus_pts = 2;
                        *restless_burn_cards = 2;
                    }
                    c
                }
                19 => {
                    let mut c = SoloConfig::shadow_hunt_baseline();
                    if let SoloArchetypeConfig::ShadowHunt {
                        hunter_count,
                        hunter_motion,
                        strike_severity,
                        strike_relocation,
                        stalker_signature,
                        predator_mode,
                        dare_bonus,
                        open_goal_count,
                        stalker_bounty,
                        ..
                    } = &mut c.archetype
                    {
                        *hunter_count = 1;
                        *hunter_motion = HunterMotion::LoudTriggeredOneHex;
                        *strike_severity = StrikeSeverity::OneTorchBurn1Card;
                        *strike_relocation = HunterRelocation::StayPutStun1;
                        *stalker_signature = true;
                        *predator_mode = ShadowPredatorMode::TheGaze;
                        *dare_bonus = true;
                        *open_goal_count = 2;
                        *stalker_bounty = StalkerBountyMode::DareOnly;
                    }
                    c
                }
                20 => {
                    // Wave-4 S3: Always1Hex + Gaze-Dare unified!
                    let mut c = SoloConfig::shadow_hunt_baseline();
                    if let SoloArchetypeConfig::ShadowHunt {
                        hunter_count,
                        hunter_motion,
                        strike_severity,
                        strike_relocation,
                        stalker_signature,
                        predator_mode,
                        dare_bonus,
                        open_goal_count,
                        gaze_dare,
                        ..
                    } = &mut c.archetype
                    {
                        *hunter_count = 1;
                        *hunter_motion = match cc_ctrl % 3 {
                            0 => HunterMotion::AlwaysOneHexToward,
                            1 => HunterMotion::ScoreTriggeredOneHex,
                            _ => HunterMotion::ClockworkPursue,
                        };
                        *strike_severity = StrikeSeverity::OneTorchOnly;
                        *strike_relocation = HunterRelocation::StayPutStun1;
                        *stalker_signature = false;
                        *predator_mode = ShadowPredatorMode::TheGaze;
                        *dare_bonus = false;
                        *open_goal_count = 3;
                        *gaze_dare = true;
                    }
                    c
                }
                21 => {
                    // Wave-4 P1/P3: Diva Selfie + DistanceScaled Panorama!
                    let mut c = SoloConfig::patron_tour_baseline();
                    if let SoloArchetypeConfig::PatronTour {
                        motion,
                        scoring,
                        taste_persona,
                        diva_selfie,
                        ..
                    } = &mut c.archetype
                    {
                        *motion = PatronMotion::WanderingCelebrity;
                        *scoring = if cc_ctrl == 0 {
                            PatronScoring::DistanceScaled { cap: 4 }
                        } else {
                            PatronScoring::StrictSightline
                        };
                        *taste_persona = cc_ctrl != 0;
                        *diva_selfie = true;
                    }
                    c
                }
                22 => {
                    // Wave-4 Wildcard B: Sleepwalker's Lantern (`ReverseLantern`)!
                    let mut c = SoloConfig::patron_tour_baseline();
                    if let SoloArchetypeConfig::PatronTour {
                        motion,
                        scoring,
                        taste_persona,
                        ..
                    } = &mut c.archetype
                    {
                        *motion = PatronMotion::WanderingCelebrity;
                        *scoring = PatronScoring::ReverseLantern;
                        *taste_persona = false;
                    }
                    c
                }
                23 => {
                    // Wave-4 R3: Auditor ClockworkAdvanceGapPause!
                    let mut c = SoloConfig::usurpers_wake_baseline();
                    c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
                    if let SoloArchetypeConfig::UsurpersWake {
                        obsession,
                        rival_board_mode,
                        auditor_spotlight,
                        win_race_target,
                        rival_race_target,
                        ..
                    } = &mut c.archetype
                    {
                        *obsession = UsurperObsession::FixedRedirectDenyStun;
                        *rival_board_mode = RivalBoardMode::ClockworkAdvanceGapPause;
                        *auditor_spotlight = true;
                        *win_race_target = Some(11);
                        *rival_race_target = Some(6);
                    }
                    c
                }
                24 => {
                    // Wave-4 O2/O3/O4: CrossTwinResonance / TwinSightline / ZeroDeath!
                    let mut c = SoloConfig::other_you_baseline();
                    if let SoloArchetypeConfig::TheOtherYou {
                        choose_lead,
                        synergy,
                        collision_rule,
                        max_sync_gap,
                        tether_radius,
                        zero_death_burn_cards,
                        ..
                    } = &mut c.archetype
                    {
                        *choose_lead = true;
                        *max_sync_gap = None;
                        *tether_radius = None;
                        *synergy = if cc_ctrl == 0 {
                            OtherYouSynergy::CrossTwinResonance
                        } else {
                            OtherYouSynergy::TwinSightline
                        };
                        *collision_rule = TwinCollisionRule::SwapGoals;
                        *zero_death_burn_cards = if cc_ctrl == 2 { 2 } else { 0 };
                    }
                    c
                }
                _ => {
                    // Wave-4 Wildcard A: Double-Cross Heist (`WatchmanSpotlight`)!
                    let mut c = SoloConfig::no_honor_baseline();
                    c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
                    if let SoloArchetypeConfig::NoHonorAmongThieves {
                        sub_mode,
                        bank_target,
                        ..
                    } = &mut c.archetype
                    {
                        *sub_mode = HeistSubMode::WatchmanSpotlight;
                        *bank_target = 12;
                    }
                    c
                }
            };
            cfg.common.erosion = erosion;
            cfg.common.defense_slot = defense;
            cfg.common.board = board;
            cfg.common.turn_order = turn_order;
            cfg.common.luck_mode = luck_mode;
            if cc_ctrl == 1 {
                cfg.common.charm_command = CharmCommandTreatment::StripDeck91;
            } else if cc_ctrl == 2 {
                cfg.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            }
            cfg
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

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
    for &cid in state.stripped_reserve.iter() {
        let c = state.card(cid);
        assert!(c.has_power(Power::Charm) || c.has_power(Power::Command));
    }
    for &cid in state.draw_pile.iter().chain(&state.hand).chain(state.unseen_reserve.iter()) {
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

#[test]
fn usurpers_wake_turn1_charm_bounce_reflects_and_command_skips_noop_and_philosophy_guards_empty() {
    use crate::engine::get_legal_actions;
    use crate::types::{ArchetypeState, SoloAction, SoloPhase};
    use labyrinth_rules::types::Power;

    let deck = shared_deck();
    let cfg = SoloConfig::usurpers_wake_baseline();
    let mut state = create_solo_game("uw-audit1", cfg, deck).expect("create uw");

    // Turn 1: rival starts at slot 0 moving right. Charm bounce MUST reflect to slot 1!
    state.phase = SoloPhase::ResolvePower {
        power: Power::Charm,
        source_card_id: state.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let after = apply_action(&state, SoloAction::PowerCharmRivalBounce).expect("bounce");
    if let ArchetypeState::UsurpersWake(uw) = &after.mode {
        assert_eq!(uw.rival_slot, 1, "Turn-1 Charm bounce must move Rival from 0 -> 1");
        assert!(uw.rival_dir_right, "after reflection at 0, direction must point right");
    } else {
        panic!("expected UsurpersWake");
    }

    // Command must NOT emit no-op (slot == rival_slot, swap_others == false).
    state.phase = SoloPhase::ResolvePower {
        power: Power::Command,
        source_card_id: state.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let cmd_actions = get_legal_actions(&state, 16);
    assert!(
        !cmd_actions.contains(&SoloAction::PowerCommandRivalPlace {
            slot: 0,
            swap_others: false,
        }),
        "Command must filter out pure no-op on current rival_slot"
    );
    assert!(cmd_actions.contains(&SoloAction::PowerCommandRivalPlace {
        slot: 0,
        swap_others: true,
    }));

    // Philosophy must NOT swap into an empty already-claimed rival slot!
    if let ArchetypeState::UsurpersWake(uw) = &mut state.mode
        && let Some(c) = uw.slots[0].take()
    {
        uw.player_claimed.push(c);
    }
    state.phase = SoloPhase::ResolvePower {
        power: Power::Philosophy,
        source_card_id: state.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let phil = get_legal_actions(&state, 16);
    assert_eq!(phil, vec![SoloAction::PowerFizzle]);
}

#[test]
fn indirect_faith_and_wit_chains_set_turn_loud_and_track_sanctuary_and_chains() {
    use crate::types::{SoloAction, SoloPhase};
    use labyrinth_rules::types::Power;

    let deck = shared_deck();
    let cfg = SoloConfig::shadow_hunt_baseline();
    let mut state = create_solo_game("sh-indirect-loud", cfg, deck).expect("create sh");
    state.phase = SoloPhase::ResolvePower {
        power: Power::Faith,
        source_card_id: state.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let s1 = apply_action(&state, SoloAction::PowerFaith { power: Power::Gusto }).expect("faith->gusto");
    assert!(s1.turn_loud, "Faith -> Gusto MUST trigger turn_loud in ShadowHunt!");
    assert_eq!(
        s1.telemetry.two_power_chain_counts,
        vec![(Power::Faith.index() as u8, Power::Gusto.index() as u8)]
    );

    let s2 = apply_action(&state, SoloAction::PowerFaith { power: Power::KnowHow }).expect("faith->sanc");
    assert_eq!(s2.telemetry.sanctuary_uses, 1, "Faith -> Sanctuary MUST increment sanctuary_uses");
}

#[test]
fn shadow_hunt_sanctuary_prevents_colocation_and_command_only_skips_commanded_hunter() {
    use crate::types::{ArchetypeState, SoloAction, SoloActor, SoloPhase};
    use labyrinth_rules::types::Power;

    let deck = shared_deck();
    let mut cfg = SoloConfig::shadow_hunt_baseline();
    if let crate::config::SoloArchetypeConfig::ShadowHunt {
        hunter_count,
        hunter_motion,
        ..
    } = &mut cfg.archetype
    {
        *hunter_count = 2;
        *hunter_motion = HunterMotion::LoudTriggeredOneHex;
    }
    let mut state = create_solo_game("sh-2h-cmd", cfg, deck).expect("create 2h sh");
    // Command Hunter 0 -> only Hunter 0 gets command_moved_this_turn = true.
    state.phase = SoloPhase::ResolvePower {
        power: Power::Command,
        source_card_id: state.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let after_cmd = apply_action(
        &state,
        SoloAction::PowerCommandPawn {
            target: SoloActor::Hunter(0),
        },
    )
    .expect("cmd h0");
    if let ArchetypeState::ShadowHunt(sh) = &after_cmd.mode {
        assert!(sh.hunters[0].command_moved_this_turn);
        assert!(!sh.hunters[1].command_moved_this_turn);
    }

    // Sanctuary active when 1-hex stalker tries to step onto Explorer must NOT co-locate!
    let mut s_sanc = state.clone();
    s_sanc.sanctuary_active_turn = Some(s_sanc.turn);
    s_sanc.turn_loud = true;
    let ended = crate::modes::apply_end_of_turn_archetype(&mut s_sanc);
    assert!(!ended);
    if let ArchetypeState::ShadowHunt(sh) = &s_sanc.mode {
        for h in &sh.hunters {
            assert_ne!(
                h.pos.pos.coord, s_sanc.explorer.pos.coord,
                "Sanctuary must never leave Hunter co-located with Explorer"
            );
        }
    }
    assert_eq!(assert_solo_invariants(&s_sanc), [] as [String; 0]);
}

#[test]
fn other_you_move_then_play_both5_runs_both_twins_then_play_card_and_void_swaps_actor_goal() {
    use crate::types::{AfterSoloMove, ArchetypeState, SoloAction, SoloActor, SoloPhase};
    use labyrinth_rules::types::TurnOrderMode;

    let deck = shared_deck();
    let mut cfg = SoloConfig::other_you_baseline();
    cfg.common.turn_order = TurnOrderMode::MoveThenPlay;
    let mut state = create_solo_game("oy-mtp", cfg, deck).expect("create oy mtp");
    assert!(matches!(
        state.phase,
        SoloPhase::Move {
            actor: SoloActor::Primary,
            after: AfterSoloMove::SecondExplorerMove {
                actor: SoloActor::Partner,
                then_play_card: true,
                ..
            },
            ..
        }
    ));

    // Void swap on Partner must swap goal_b (leaving goal_a intact!).
    let orig_a = if let ArchetypeState::OtherYou(oy) = &state.mode {
        oy.goal_a
    } else {
        None
    };
    let orig_b = if let ArchetypeState::OtherYou(oy) = &state.mode {
        oy.goal_b
    } else {
        None
    };
    state.phase = SoloPhase::ChooseSwapGoal {
        actor: SoloActor::Partner,
        after: AfterSoloMove::EndTurn,
    };
    let picked = state.crossroads_cards[0];
    let after = apply_action(
        &state,
        SoloAction::ChooseSwapGoal {
            swap: true,
            card_id: Some(picked),
        },
    )
    .expect("swap partner goal");
    if let ArchetypeState::OtherYou(oy) = &after.mode {
        assert_eq!(oy.goal_a, orig_a, "Partner void swap must not alter Twin A's goal");
        assert_eq!(oy.goal_b, Some(picked), "Partner void swap must replace Twin B's goal");
        assert_ne!(oy.goal_b, orig_b);
    }
    assert_eq!(assert_solo_invariants(&after), [] as [String; 0]);
}

#[test]
fn greed_on_last_deck_card_and_top_deck_power_work_cleanly() {
    use crate::config::SoloLuckMode;
    use crate::types::{SoloAction, SoloPhase};
    use labyrinth_rules::types::Power;

    let deck = shared_deck();
    let mut cfg = SoloConfig::devils_arithmetic_baseline();
    cfg.common.luck_mode = SoloLuckMode::TopDeckPower;
    let mut state = create_solo_game("greed-luck-edge", cfg, deck).expect("create");

    // 1. TopDeckPower discards top card and enters ChoosePower on that top card.
    let top = state.draw_pile[0];
    state.phase = SoloPhase::ResolvePower {
        power: Power::Luck,
        source_card_id: state.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let after_luck = apply_action(&state, SoloAction::PowerLuck).expect("top deck power");
    assert!(matches!(
        after_luck.phase,
        SoloPhase::ChoosePower {
            played_card_id,
            ..
        } if played_card_id == top
    ));
    assert!(after_luck.discard_pile.contains(&top));
    assert_eq!(assert_solo_invariants(&after_luck), [] as [String; 0]);

    // 2. Greed when draw_pile has exactly 1 card left MUST still enter bonus PlayCard!
    let keep = state.draw_pile.drain(1..).collect::<Vec<_>>();
    state.discard_pile.extend(keep);
    assert_eq!(state.draw_pile.len(), 1);
    state.phase = SoloPhase::ResolvePower {
        power: Power::Greed,
        source_card_id: state.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let after_greed = apply_action(&state, SoloAction::PowerGreed).expect("greed last card");
    assert!(
        matches!(
            after_greed.phase,
            SoloPhase::PlayCard {
                is_greed_bonus: true,
                greed_depth: 1
            }
        ),
        "Greed on last deck card must still award bonus PlayCard, got {:?}",
        after_greed.phase
    );
    assert_eq!(assert_solo_invariants(&after_greed), [] as [String; 0]);
}

#[test]
fn apply_action_mut_matches_apply_action_bit_for_bit() {
    use crate::engine::apply_action_mut;

    let deck = shared_deck();
    let cfg = SoloConfig::usurpers_wake_baseline();
    let mut s_clone = create_solo_game("mut-parity", cfg.clone(), deck.clone()).expect("s1");
    let mut s_mut = create_solo_game("mut-parity", cfg, deck).expect("s2");
    let mut rng = SplitMix64::new(12345);
    for _ in 0..200 {
        if matches!(s_clone.phase, SoloPhase::GameOver { .. }) {
            break;
        }
        let legal = get_all_legal_actions(&s_clone);
        let act = legal[rng.gen_range_usize(legal.len())];
        s_clone = apply_action(&s_clone, act).expect("clone");
        apply_action_mut(&mut s_mut, act).expect("mut");
        assert_eq!(s_clone.phase, s_mut.phase);
        assert_eq!(s_clone.board, s_mut.board);
        assert_eq!(s_clone.hand, s_mut.hand);
        assert_eq!(s_clone.draw_pile, s_mut.draw_pile);
        assert_eq!(s_clone.discard_pile, s_mut.discard_pile);
        assert_eq!(s_clone.telemetry, s_mut.telemetry);
        assert_eq!(s_clone.mode, s_mut.mode);
    }
}

#[test]
fn audit_loop2_void_swap_sets_turn_moved_and_hunter_command_hazards_never_dock_player() {
    use crate::types::{AfterSoloMove, ArchetypeState, MoveKind, SoloAction, SoloActor, SoloPhase};
    use labyrinth_rules::types::{Facing, HexCoord, TilePos, TurnOrderMode};

    let deck = shared_deck();

    // H1: In MoveThenPlay, hitting Void -> ChooseSwapGoal MUST set turn_moved = true so no 2nd Move fires!
    let mut cfg = SoloConfig::shadow_hunt_baseline();
    cfg.common.turn_order = TurnOrderMode::MoveThenPlay;
    let mut st = create_solo_game("h1-void-swap", cfg, deck.clone()).expect("create");
    // Place Explorer facing out into an empty neighbor (guaranteed Void step).
    let origin_placed = st.board.get(&HexCoord::ORIGIN).expect("origin");
    let mut void_edge = None;
    for e in 0..6u8 {
        let (nc, _) = labyrinth_rules::graph::resolve_outer_neighbor(HexCoord::ORIGIN, e, None);
        if !st.board.contains_key(&nc)
            && labyrinth_rules::graph::get_world_tile_type(origin_placed, &st.cards, e)
                .has_outer_portal()
        {
            void_edge = Some(e);
            break;
        }
    }
    if let Some(ve) = void_edge {
        st.explorer.pos = TilePos {
            coord: HexCoord::ORIGIN,
            world_edge: ve,
            portal: labyrinth_rules::types::Portal::Outer,
        };
        st.explorer.facing = Facing::Out;
        st.turn_moved = false;
        st.phase = SoloPhase::Move {
            actor: SoloActor::Primary,
            steps_remaining: 5,
            kind: MoveKind::Normal,
            after: AfterSoloMove::PlayCard,
            start_coord: HexCoord::ORIGIN,
            hit_hazard_this_move: false,
            entered_other_hex_this_move: false,
        };
        let after_void = apply_action(&st, SoloAction::StepMove { branch: None }).expect("void");
        assert!(
            matches!(after_void.phase, SoloPhase::ChooseSwapGoal { .. }),
            "expected ChooseSwapGoal on void, got {:?}",
            after_void.phase
        );
        assert!(
            after_void.turn_moved,
            "H1: Void ChooseSwapGoal MUST mark turn_moved = true"
        );
        assert_eq!(after_void.telemetry.total_move_phases, 1);
    }

    // H2: Commanded Hunter hitting Void/DeadEnd must NOT dock player points or dead_ends/voids!
    let mut sh_st =
        create_solo_game("h2-hunter-hazard", SoloConfig::shadow_hunt_baseline(), deck.clone())
            .expect("create sh");
    if let ArchetypeState::ShadowHunt(sh) = &mut sh_st.mode {
        sh.points = 4;
    }
    let h_coord = if let ArchetypeState::ShadowHunt(sh) = &sh_st.mode {
        sh.hunters[0].pos.pos.coord
    } else {
        HexCoord::ORIGIN
    };
    sh_st.phase = SoloPhase::ResolvePower {
        power: labyrinth_rules::types::Power::Command,
        source_card_id: sh_st.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let cmd_st = apply_action(
        &sh_st,
        SoloAction::PowerCommandPawn {
            target: SoloActor::Hunter(0),
        },
    )
    .expect("cmd hunter");
    assert!(matches!(
        cmd_st.phase,
        SoloPhase::Move {
            actor: SoloActor::Hunter(0),
            kind: MoveKind::Command {
                ignore_hazards: true,
                ..
            },
            ..
        }
    ));
    let mut cur = cmd_st;
    for _ in 0..5 {
        if !matches!(cur.phase, SoloPhase::Move { .. }) {
            break;
        }
        let act = get_all_legal_actions(&cur)[0];
        cur = apply_action(&cur, act).expect("step hunter");
    }
    assert_eq!(cur.telemetry.dead_ends, 0);
    assert_eq!(cur.telemetry.voids, 0);
    if let ArchetypeState::ShadowHunt(sh) = &cur.mode {
        assert_eq!(sh.points, 4, "H2: Hunter hazard must not dock Explorer points");
    }
    let _ = h_coord;

    // M2: Mid-turn Power::Luck in Ouroboros Draw1Discard1 must NOT hijack reward_available!
    let mut ob_cfg = SoloConfig::ouroboros_baseline();
    if let crate::config::SoloArchetypeConfig::OuroborosHex {
        goal_match_reward, ..
    } = &mut ob_cfg.archetype
    {
        *goal_match_reward = crate::config::OuroborosReward::Draw1Discard1;
    }
    let mut ob_st = create_solo_game("m2-ob-luck", ob_cfg, deck.clone()).expect("create ob");
    if let ArchetypeState::Ouroboros(ob) = &mut ob_st.mode {
        ob.reward_available = true;
        ob.reward_used_this_turn = false;
    }
    ob_st.turn_moved = false;
    ob_st.phase = SoloPhase::ResolvePower {
        power: labyrinth_rules::types::Power::Luck,
        source_card_id: ob_st.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let mut ob_cur = apply_action(&ob_st, SoloAction::PowerLuck).expect("luck");
    while matches!(ob_cur.phase, SoloPhase::ChooseLuckDiscard { .. }) {
        let act = get_all_legal_actions(&ob_cur)[0];
        ob_cur = apply_action(&ob_cur, act).expect("discard luck");
    }
    assert!(
        matches!(ob_cur.phase, SoloPhase::Move { .. }),
        "M2: mid-turn Power::Luck must advance to Move, not hijack Ouroboros reward and end turn! got {:?}",
        ob_cur.phase
    );
    if let ArchetypeState::Ouroboros(ob) = &ob_cur.mode {
        assert!(
            ob.reward_available,
            "M2: Ouroboros reward_available must remain intact after mid-turn Power::Luck"
        );
    }

    // M3: ExactTribute simultaneous active payment + surviving overpay must still record progress!
    let mut da_st =
        create_solo_game("m3-da-partial", SoloConfig::devils_arithmetic_baseline(), deck.clone())
            .expect("create da");
    let (c0_mask, c1_mask) = if let ArchetypeState::DevilsArithmetic(da) = &mut da_st.mode {
        da.tribute_counts[0] = 0;
        let drained = std::mem::take(&mut da.tribute_piles[0]);
        da_st.discard_pile.extend(drained);
        (
            da_st.cards[(da.contracts[0] as usize) - 1].power_mask(),
            da_st.cards[(da.contracts[1] as usize) - 1].power_mask(),
        )
    } else {
        (0, 0)
    };
    // Find a board or hand card matching BOTH contract 0 (sealed) and contract 1 (active).
    if let Some(both_card) = da_st.cards.iter().find(|c| {
        (c.power_mask() & c0_mask) != 0 && (c.power_mask() & c1_mask) != 0
    }) {
        let test_coord = HexCoord::new(2, 0);
        if !da_st.board.contains_key(&test_coord) {
            da_st.board.insert(
                test_coord,
                labyrinth_rules::types::PlacedCard::new(both_card.id, test_coord, 0),
            );
            let _ = crate::modes::on_hex_entered(&mut da_st, SoloActor::Primary, test_coord);
            assert_eq!(
                da_st.turn_score_gained, 1,
                "M3: surviving partial overpay must still record turn_score_gained"
            );
            assert_eq!(da_st.telemetry.scoring_entries, 1);
        }
    }

    // M4: TheOtherYou with goal_a = None and lead_is_a = true falls back Philosophy & Faith mask to Twin B!
    let mut oy_st =
        create_solo_game("m4-oy-fallback", SoloConfig::other_you_baseline(), deck).expect("oy");
    let goal_b_id = if let ArchetypeState::OtherYou(oy) = &mut oy_st.mode {
        oy.lead_is_a = true;
        if let Some(ga) = oy.goal_a.take() {
            oy_st.discard_pile.push(ga);
        }
        oy.goal_b.expect("goal b")
    } else {
        0
    };
    assert_ne!(
        crate::modes::active_goal_power_mask(&oy_st),
        0,
        "M4: active_goal_power_mask must fall back to Twin B when Twin A finished"
    );
    assert_eq!(
        crate::modes::active_goal_actor(&oy_st),
        Some(SoloActor::Partner)
    );
    let hand_c = oy_st.hand[0];
    oy_st.phase = SoloPhase::ResolvePower {
        power: labyrinth_rules::types::Power::Philosophy,
        source_card_id: hand_c,
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let after_phil = apply_action(
        &oy_st,
        SoloAction::PowerPhilosophy {
            hand_card_id: hand_c,
            slot: 0,
        },
    )
    .expect("phil fallback");
    if let ArchetypeState::OtherYou(oy) = &after_phil.mode {
        assert_eq!(oy.goal_a, None);
        assert_eq!(oy.goal_b, Some(hand_c));
        assert_ne!(oy.goal_b, Some(goal_b_id));
    }
    assert_eq!(assert_solo_invariants(&after_phil), [] as [String; 0]);
}

#[test]
fn wave2_all_top4_mechanisms_preserve_120_conservation_and_crn_deal_identity() {
    use crate::config::{
        ArithmeticContractLaw, ArithmeticVerbSet, HunterRelocation, OtherYouSynergy,
        OverpayPenalty, ShadowPredatorMode, SoloArchetypeConfig, TwinCollisionRule,
        UsurperCoupRule, UsurperObsession,
    };
    use crate::types::ArchetypeState;

    let deck = shared_deck();

    // 1. CRN Hygiene: Usurper Persona + Rival Handicap MUST keep 100% identical board, slots, hand, draw_pile!
    let ctrl_uw = SoloConfig::usurpers_wake_baseline();
    let mut trt_uw = ctrl_uw.clone();
    if let SoloArchetypeConfig::UsurpersWake {
        obsession,
        coup,
        rival_starting_claims,
        ..
    } = &mut trt_uw.archetype
    {
        *obsession = UsurperObsession::FixedRedirectDenyStun;
        *coup = UsurperCoupRule::SimpleCoup {
            target: 10,
            margin: 6,
        };
        *rival_starting_claims = 2;
    }
    let s_ctrl = create_solo_game("crn-wake", ctrl_uw, deck.clone()).expect("ctrl uw");
    let s_trt = create_solo_game("crn-wake", trt_uw.clone(), deck.clone()).expect("trt uw");
    assert_eq!(s_ctrl.board, s_trt.board, "CRN board must match identically");
    assert_eq!(s_ctrl.hand, s_trt.hand, "CRN hand must match identically");
    assert_eq!(s_ctrl.draw_pile, s_trt.draw_pile, "CRN draw_pile must match identically");
    assert_eq!(s_ctrl.crossroads_cards, s_trt.crossroads_cards);
    assert_eq!(assert_solo_invariants(&s_trt), [] as [String; 0]);
    if let ArchetypeState::UsurpersWake(uw) = &s_trt.mode {
        assert!(uw.usurper_persona.is_some());
        assert_eq!(uw.rival_claimed.len(), 2);
    }

    // 2. CRN Hygiene: Shadow Hunt Stalker Signature draws disjoint from starting Goal without shifting deal!
    let mut ctrl_sh = SoloConfig::shadow_hunt_baseline();
    if let SoloArchetypeConfig::ShadowHunt {
        hunter_motion,
        target_points,
        ..
    } = &mut ctrl_sh.archetype
    {
        *hunter_motion = HunterMotion::LoudTriggeredOneHex;
        *target_points = 8;
    }
    let mut trt_sh = ctrl_sh.clone();
    if let SoloArchetypeConfig::ShadowHunt {
        stalker_signature,
        predator_mode,
        strike_relocation,
        dare_bonus,
        ..
    } = &mut trt_sh.archetype
    {
        *stalker_signature = true;
        *predator_mode = ShadowPredatorMode::TheGaze;
        *strike_relocation = HunterRelocation::StayPutStun1;
        *dare_bonus = true;
    }
    let sh_c = create_solo_game("crn-sh", ctrl_sh, deck.clone()).expect("sh ctrl");
    let sh_t = create_solo_game("crn-sh", trt_sh.clone(), deck.clone()).expect("sh trt");
    assert_eq!(sh_c.board, sh_t.board);
    assert_eq!(sh_c.hand, sh_t.hand);
    assert_eq!(sh_c.draw_pile, sh_t.draw_pile);
    assert_eq!(assert_solo_invariants(&sh_t), [] as [String; 0]);
    if let ArchetypeState::ShadowHunt(sh) = &sh_t.mode {
        let sp = sh.stalker_persona.expect("stalker persona");
        let g = sh.goals[0].expect("goal");
        assert!(
            !crate::cards::shares_any_power(&sh_t.cards, sp, g),
            "Stalker persona must be disjoint from starting Goal"
        );
    }

    // 3. Play random full games across ALL new Wave-2 variants asserting 120-card invariants on EVERY step!
    let mut wave2_cfgs = Vec::new();
    wave2_cfgs.push(trt_uw);
    let mut uw_liv = SoloConfig::usurpers_wake_baseline();
    if let SoloArchetypeConfig::UsurpersWake { obsession, coup, .. } = &mut uw_liv.archetype {
        *obsession = UsurperObsession::LivingObsession;
        *coup = UsurperCoupRule::ConfirmedMargin { margin: 4, turns: 2 };
    }
    wave2_cfgs.push(uw_liv);
    wave2_cfgs.push(trt_sh);
    let mut sh_bs = SoloConfig::shadow_hunt_baseline();
    if let SoloArchetypeConfig::ShadowHunt {
        hunter_motion,
        strike_relocation,
        stalker_signature,
        predator_mode,
        dare_bonus,
        ..
    } = &mut sh_bs.archetype
    {
        *hunter_motion = HunterMotion::LoudTriggeredOneHex;
        *strike_relocation = HunterRelocation::ClosestMinDist3;
        *stalker_signature = true;
        *predator_mode = ShadowPredatorMode::BloodScentGoalProwl;
        *dare_bonus = true;
    }
    wave2_cfgs.push(sh_bs);

    for (law, verbs, pen, div) in [
        (
            ArithmeticContractLaw::FinePrint,
            ArithmeticVerbSet::LockPowerAndTransferTribute,
            OverpayPenalty::OneLife,
            true,
        ),
        (
            ArithmeticContractLaw::AscendingSeal,
            ArithmeticVerbSet::MuteAndSwapContracts,
            OverpayPenalty::OneLife,
            false,
        ),
        (
            ArithmeticContractLaw::LowestMonopoly,
            ArithmeticVerbSet::MuteAndSwapContracts,
            OverpayPenalty::SoftReopen,
            false,
        ),
    ] {
        let mut da = SoloConfig::devils_arithmetic_baseline();
        if let SoloArchetypeConfig::DevilsArithmetic {
            contract_law,
            verb_set,
            overpay_penalty,
            seal_dividend,
            ..
        } = &mut da.archetype
        {
            *contract_law = law;
            *verb_set = verbs;
            *overpay_penalty = pen;
            *seal_dividend = div;
        }
        wave2_cfgs.push(da);
    }

    for (syn, coll) in [
        (OtherYouSynergy::HarmonicOrbit, TwinCollisionRule::LoseLife),
        (OtherYouSynergy::InHarmony, TwinCollisionRule::SwapGoals),
        (OtherYouSynergy::BandEcho, TwinCollisionRule::LoseLife),
    ] {
        let mut oy = SoloConfig::other_you_baseline();
        if let SoloArchetypeConfig::TheOtherYou {
            choose_lead,
            synergy,
            collision_rule,
            ..
        } = &mut oy.archetype
        {
            *choose_lead = true;
            *synergy = syn;
            *collision_rule = coll;
        }
        wave2_cfgs.push(oy);
    }

    for (ci, cfg) in wave2_cfgs.into_iter().enumerate() {
        for seed_i in 0..8u32 {
            let mut st =
                create_solo_game(&format!("w2-fuzz-{ci}-{seed_i}"), cfg.clone(), deck.clone())
                    .expect("create w2");
            let mut rng = SplitMix64::new(0xBEEF + (ci as u64) * 97 + u64::from(seed_i) * 13);
            for _ in 0..400 {
                if matches!(st.phase, SoloPhase::GameOver { .. }) {
                    break;
                }
                let legal = get_all_legal_actions(&st);
                assert!(!legal.is_empty(), "empty legal actions in Wave-2 cfg {ci}");
                let act = legal[rng.gen_range_usize(legal.len())];
                st = apply_action(&st, act).expect("apply w2 action");
                let v = assert_solo_invariants(&st);
                assert!(v.is_empty(), "Wave-2 cfg {ci} invariant violations: {v:?}");
            }
        }
    }
}

#[test]
fn wave3_all_four_avenues_invariants_crn_hygiene_and_edge_cases() {
    use crate::config::{
        OtherYouSynergy, PatronMotion, PatronScoring, RivalBoardMode, SoloArchetypeConfig,
        StalkerBountyMode, StrikeSeverity, UsurperObsession,
    };
    use crate::types::{ArchetypeState, SoloAction, SoloActor};
    use labyrinth_rules::hex::neighbor_coord;
    use labyrinth_rules::types::{HexCoord, Power};

    let deck = shared_deck();

    // 1. PatronTour CRN hygiene (`taste_persona` popped from back of reserve) & Sightline rules.
    let pt_base = SoloConfig::patron_tour_baseline();
    let mut pt_taste = pt_base.clone();
    if let SoloArchetypeConfig::PatronTour {
        taste_persona,
        scoring,
        ..
    } = &mut pt_taste.archetype
    {
        *taste_persona = true;
        *scoring = PatronScoring::DualLens;
    }
    let s_pt0 = create_solo_game("w3-pt-crn", pt_base, deck.clone()).expect("pt base");
    let s_pt1 = create_solo_game("w3-pt-crn", pt_taste, deck.clone()).expect("pt taste");
    assert_eq!(s_pt0.board, s_pt1.board);
    assert_eq!(s_pt0.hand, s_pt1.hand);
    assert_eq!(s_pt0.draw_pile, s_pt1.draw_pile);
    assert_eq!(assert_solo_invariants(&s_pt1), [] as [String; 0]);
    if let ArchetypeState::PatronTour(pt) = &s_pt1.mode {
        assert_eq!(pt.patron.pos.coord, HexCoord::ORIGIN);
        assert_eq!(s_pt1.explorer.pos.coord, neighbor_coord(HexCoord::ORIGIN, 0));
        assert!(pt.taste_persona.is_some());
        assert_eq!(pt.commissions.len(), 3);
    } else {
        panic!("expected PatronTour");
    }

    // Command moving Patron NEVER scores points for Explorer!
    let mut s_pt_cmd = s_pt1.clone();
    let edge1_coord = neighbor_coord(HexCoord::ORIGIN, 1);
    let scored_by_patron = crate::modes::on_hex_entered(&mut s_pt_cmd, SoloActor::Patron, edge1_coord);
    assert!(!scored_by_patron);
    if let ArchetypeState::PatronTour(pt) = &s_pt_cmd.mode {
        assert_eq!(pt.points, 0);
    }

    // Sanctuary = Hold Pose skips Rotate60Cw at end of turn!
    let mut s_pt_sanc = s_pt1.clone();
    let orig_edge = if let ArchetypeState::PatronTour(pt) = &s_pt_sanc.mode {
        pt.patron_edge
    } else {
        0
    };
    s_pt_sanc.sanctuary_active_turn = Some(s_pt_sanc.turn);
    let ended = crate::modes::apply_end_of_turn_archetype(&mut s_pt_sanc);
    assert!(!ended);
    if let ArchetypeState::PatronTour(pt) = &s_pt_sanc.mode {
        assert_eq!(pt.patron_edge, orig_edge, "Sanctuary Hold Pose must preserve patron_edge");
    }

    // Restless burn removes 1 deck card cleanly and conserves 120 cards!
    let mut s_pt_rest = s_pt1.clone();
    s_pt_rest.config = Arc::new({
        let mut c = (*s_pt_rest.config).clone();
        c.common.restless_labyrinth = true;
        c
    });
    let deck_before = s_pt_rest.draw_pile.len();
    crate::modes::on_restless_violation(&mut s_pt_rest);
    assert_eq!(s_pt_rest.draw_pile.len(), deck_before - 1);
    assert_eq!(assert_solo_invariants(&s_pt_rest), [] as [String; 0]);

    // 2. On-Maze Rival + Auditor Spotlight: COMMAND must NOT claim for Explorer & must NOT skip Spotlight catch!
    let mut cfg_spot = SoloConfig::usurpers_wake_baseline();
    cfg_spot.common.charm_command = CharmCommandTreatment::VerbatimPawn;
    if let SoloArchetypeConfig::UsurpersWake {
        obsession,
        rival_board_mode,
        auditor_spotlight,
        win_race_target,
        rival_race_target,
        ..
    } = &mut cfg_spot.archetype
    {
        *obsession = UsurperObsession::FixedRedirectDenyStun;
        *rival_board_mode = RivalBoardMode::HexArrowSeek;
        *auditor_spotlight = true;
        *win_race_target = Some(10);
        *rival_race_target = Some(8);
    }
    let mut s_spot = create_solo_game("w3-spot", cfg_spot, deck.clone()).expect("spot");
    assert_eq!(assert_solo_invariants(&s_spot), [] as [String; 0]);
    // Rival pawn entering Explorer's hex (or any hex) via COMMAND never claims for Explorer!
    let _ = crate::modes::on_hex_entered(&mut s_spot, SoloActor::Rival, HexCoord::ORIGIN);
    if let ArchetypeState::UsurpersWake(uw) = &s_spot.mode {
        assert_eq!(uw.player_claimed.len(), 0);
        assert_eq!(uw.score_points, 0);
    }
    // Even if `rival_command_moved_this_turn = true`, Explorer standing in Sightline at (1,0)
    // along edge 0 from (-1,0) MUST still be caught red-handed!
    if let ArchetypeState::UsurpersWake(uw) = &mut s_spot.mode {
        uw.rival_command_moved_this_turn = true;
    }
    let _ = crate::modes::apply_end_of_turn_archetype(&mut s_spot);
    if let ArchetypeState::UsurpersWake(uw) = &s_spot.mode {
        assert_eq!(
            uw.spotlight_catches, 1,
            "COMMAND skips Rival step, NOT Auditor red-handed Sightline catch!"
        );
        assert_eq!(uw.rival_claimed.len(), 1);
    }
    assert_eq!(assert_solo_invariants(&s_spot), [] as [String; 0]);

    // 3. TheOtherYou: Mentor Persona CRN + cap 1/turn, Spent/Reunion tandem vs single bank!
    let mut cfg_oy = SoloConfig::other_you_baseline();
    if let SoloArchetypeConfig::TheOtherYou {
        max_sync_gap,
        synergy,
        follow_steps,
        mentor_persona,
        spent_reunion,
        ..
    } = &mut cfg_oy.archetype
    {
        *max_sync_gap = None;
        *synergy = OtherYouSynergy::HarmonicOrbit;
        *follow_steps = 3;
        *mentor_persona = true;
        *spent_reunion = true;
    }
    let mut s_oy = create_solo_game("w3-oy", cfg_oy, deck.clone()).expect("oy w3");
    assert_eq!(assert_solo_invariants(&s_oy), [] as [String; 0]);
    // Simultaneous Tandem Bank leaves NEITHER Twin Spent!
    if let ArchetypeState::OtherYou(oy) = &mut s_oy.mode {
        oy.pending_bank_a = true;
        oy.pending_bank_b = true;
        oy.hits_a = 2;
        oy.hits_b = 2;
    }
    let _ = crate::modes::apply_end_of_turn_archetype(&mut s_oy);
    if let ArchetypeState::OtherYou(oy) = &s_oy.mode {
        assert!(!oy.spent_a && !oy.spent_b, "Tandem Bank must leave neither Twin Spent");
        assert_eq!(oy.banked_a.len(), 1);
        assert_eq!(oy.banked_b.len(), 1);
    }
    // Single bank marks ONLY Twin A Spent (at dist == 2), then Reunion (`dist <= 1`) clears it!
    if let ArchetypeState::OtherYou(oy) = &mut s_oy.mode {
        oy.pending_bank_a = true;
        oy.hits_a = 2;
    }
    let _ = crate::modes::apply_end_of_turn_archetype(&mut s_oy);
    if let ArchetypeState::OtherYou(oy) = &s_oy.mode {
        assert!(oy.spent_a, "Single bank at dist 2 must mark Twin A Spent");
        assert!(!oy.spent_b);
    }
    s_oy.explorer.pos.coord = HexCoord::ORIGIN;
    crate::modes::check_other_you_reunion(&mut s_oy);
    if let ArchetypeState::OtherYou(oy) = &s_oy.mode {
        assert!(!oy.spent_a && !oy.spent_b, "Reunion (dist <= 1) must un-spend Twins");
    }

    // 4. ShadowHunt 2 Open Goals + Cozy OneTorchOnly zero burn + DareOnly clawback!
    let mut cfg_sh = SoloConfig::shadow_hunt_baseline();
    if let SoloArchetypeConfig::ShadowHunt {
        hunter_count,
        hunter_motion,
        strike_severity,
        torches,
        stalker_signature,
        open_goal_count,
        stalker_bounty,
        dare_bonus,
        ..
    } = &mut cfg_sh.archetype
    {
        *hunter_count = 1;
        *hunter_motion = HunterMotion::LoudTriggeredOneHex;
        *strike_severity = StrikeSeverity::OneTorchOnly;
        *torches = 4;
        *stalker_signature = true;
        *open_goal_count = 2;
        *stalker_bounty = StalkerBountyMode::DareOnly;
        *dare_bonus = true;
    }
    let mut s_sh = create_solo_game("w3-sh", cfg_sh, deck.clone()).expect("sh w3");
    assert_eq!(assert_solo_invariants(&s_sh), [] as [String; 0]);
    if let ArchetypeState::ShadowHunt(sh) = &mut s_sh.mode {
        assert_eq!(sh.goals.len(), 2);
        sh.points = 5;
        sh.dared_this_turn = true;
        sh.dared_bounty_this_turn = true;
    }
    // Activating Command after Dare+DareOnly Bounty must claw back 2 points (5 -> 3)!
    s_sh.phase = SoloPhase::ChoosePower {
        played_card_id: s_sh.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let s_sh_cmd = apply_action(&s_sh, SoloAction::ChoosePower { power: Power::Command }).expect("cmd");
    if let ArchetypeState::ShadowHunt(sh) = &s_sh_cmd.mode {
        assert_eq!(sh.points, 3, "Dare+DareOnly Bounty + Command must claw back 2 pts");
    }

    // 5. Fuzz 12 games on PatronTour TurnAwayOnScore + WanderingCelebrity verifying 120-card invariants!
    for motion in [
        PatronMotion::Rotate60Cw,
        PatronMotion::TurnAwayOnScore,
        PatronMotion::WanderingCelebrity,
    ] {
        let mut c = SoloConfig::patron_tour_baseline();
        if let SoloArchetypeConfig::PatronTour {
            motion: m,
            taste_persona,
            ..
        } = &mut c.archetype
        {
            *m = motion;
            *taste_persona = true;
        }
        for si in 0..4u32 {
            let mut st = create_solo_game(&format!("pt-fuzz-{motion:?}-{si}"), c.clone(), deck.clone())
                .expect("pt");
            let mut rng = SplitMix64::new(0xCAFE + u64::from(si) * 31);
            for _ in 0..350 {
                if matches!(st.phase, SoloPhase::GameOver { .. }) {
                    break;
                }
                let legal = get_all_legal_actions(&st);
                assert_ne!(legal.len(), 0);
                let act = legal[rng.gen_range_usize(legal.len())];
                st = apply_action(&st, act).expect("step pt");
                assert_eq!(assert_solo_invariants(&st), [] as [String; 0]);
            }
        }
    }

    // 6. Audit Loop 5 regression checks ([CRITICAL-1], [HIGH-2], [HIGH-3], [HIGH-4]):
    // [HIGH-2] WanderingCelebrity stepping onto rim hex must auto-pan off empty void (ray.len() >= 1)!
    let mut c_wand = SoloConfig::patron_tour_baseline();
    if let SoloArchetypeConfig::PatronTour { motion, .. } = &mut c_wand.archetype {
        *motion = PatronMotion::WanderingCelebrity;
    }
    let mut s_wand = create_solo_game("a5-wand", c_wand, deck.clone()).expect("wand");
    let _ = crate::modes::apply_end_of_turn_archetype(&mut s_wand);
    if let ArchetypeState::PatronTour(pt) = &s_wand.mode {
        let (ray, _) = crate::board::sightline_ray(&s_wand.board, pt.patron.pos.coord, pt.patron_edge);
        assert!(
            !ray.is_empty(),
            "HIGH-2: WanderingCelebrity must auto-pan off empty void after stepping to rim!"
        );
    }

    // [HIGH-4] PatronTour has_swappable_goal must be false & stationary hazard bump must NOT reset idle turns!
    assert!(
        !crate::modes::has_swappable_goal(&s_wand, SoloActor::Primary),
        "HIGH-4: PatronTour must not grant free Void Commission mulligans"
    );

    // [CRITICAL-1] Multi-hex island marooning: sever bridge leaving Rival on 2-hex disconnected island -> rescued!
    let mut c_seek = SoloConfig::usurpers_wake_baseline();
    c_seek.common.charm_command = CharmCommandTreatment::VerbatimPawn;
    c_seek.common.erosion = ErosionRule::WakeCollapse;
    if let SoloArchetypeConfig::UsurpersWake {
        obsession,
        rival_board_mode,
        win_race_target,
        rival_race_target,
        ..
    } = &mut c_seek.archetype
    {
        *obsession = UsurperObsession::FixedRedirectDenyStun;
        *rival_board_mode = RivalBoardMode::HexArrowSeek;
        *win_race_target = Some(8);
        *rival_race_target = Some(8);
    }
    let mut s_seek = create_solo_game("a5-moat", c_seek, deck).expect("seek");
    // Remove all tiles separating Rival (-1,0) and Explorer (1,0) so Rival is on an isolated island,
    // keeping a 2-hex island (-1,0)+(-1,1) disconnected from Explorer at (1,0)!
    let keep_island = [HexCoord::new(-1, 0), HexCoord::new(-1, 1)];
    let exp_c = s_seek.explorer.pos.coord;
    let to_drop: Vec<HexCoord> = s_seek
        .board
        .keys()
        .copied()
        .filter(|c| {
            *c != exp_c
                && !keep_island.contains(c)
                && labyrinth_rules::hex::hex_distance(*c, exp_c) <= 1
                && *c != HexCoord::new(1, -1)
        })
        .collect();
    for c in to_drop {
        crate::board::discard_hex_with_stack(&mut s_seek, c);
    }
    // Also place one neighbor next to Explorer so Explorer's component has >= 2 tiles!
    let _ = crate::modes::apply_end_of_turn_archetype(&mut s_seek);
    if let ArchetypeState::UsurpersWake(uw) = &s_seek.mode {
        let rc = uw.rival_pawn.expect("rival pawn").pos.coord;
        assert!(
            !keep_island.contains(&rc),
            "CRITICAL-1: multi-hex disconnected island Rival must be rescued into Explorer's component (still at {rc:?})"
        );
    }
    assert_eq!(assert_solo_invariants(&s_seek), [] as [String; 0]);
}

#[test]
fn wave35_clockwork_advance_and_patron_burn2_invariants() {
    use crate::board::sightline_ray;
    use crate::config::{PatronMotion, RivalBoardMode, SoloArchetypeConfig, UsurperObsession};
    use crate::types::{ArchetypeState, SoloOutcome};
    use labyrinth_rules::types::HexCoord;

    let deck = shared_deck();

    // 1. ClockworkAdvance must NEVER lock into 0-tile blind rim orbits on the 7-card flower!
    let mut c_cw = SoloConfig::usurpers_wake_baseline();
    c_cw.common.charm_command = CharmCommandTreatment::VerbatimPawn;
    c_cw.common.erosion = ErosionRule::None;
    if let SoloArchetypeConfig::UsurpersWake {
        obsession,
        rival_board_mode,
        auditor_spotlight,
        win_race_target,
        rival_race_target,
        ..
    } = &mut c_cw.archetype
    {
        *obsession = UsurperObsession::FixedRedirectDenyStun;
        *rival_board_mode = RivalBoardMode::ClockworkAdvance;
        *auditor_spotlight = true;
        *win_race_target = Some(12);
        *rival_race_target = Some(6);
    }
    let mut s_cw = create_solo_game("w35-cw-orbit", c_cw, deck.clone()).expect("cw");
    let mut visited_origin = false;
    for t in 0..8 {
        if matches!(s_cw.phase, SoloPhase::GameOver { .. }) {
            break;
        }
        // Keep Explorer safely out of the way on a non-center hex while advancing Rival 8 turns.
        let _ = crate::modes::apply_end_of_turn_archetype(&mut s_cw);
        assert_eq!(assert_solo_invariants(&s_cw), [] as [String; 0]);
        if let ArchetypeState::UsurpersWake(uw) = &s_cw.mode {
            let rp = uw.rival_pawn.expect("rival");
            if rp.pos.coord == HexCoord::ORIGIN {
                visited_origin = true;
            }
            let (ray, _) = sightline_ray(&s_cw.board, rp.pos.coord, uw.rival_edge);
            assert!(
                !ray.is_empty(),
                "Turn {t}: ClockworkAdvance aimed Spotlight into empty void from {:?} edge {}!",
                rp.pos.coord,
                uw.rival_edge
            );
        }
    }
    assert!(visited_origin, "ClockworkAdvance should traverse interior (0,0) instead of rim-orbiting!");

    // 2. HexArrowSeekFast respects CHARM edge_locked stall when pointed into empty void!
    let mut c_sf = SoloConfig::usurpers_wake_baseline();
    c_sf.common.charm_command = CharmCommandTreatment::VerbatimPawn;
    c_sf.common.erosion = ErosionRule::None;
    if let SoloArchetypeConfig::UsurpersWake {
        obsession,
        rival_board_mode,
        auditor_spotlight,
        win_race_target,
        rival_race_target,
        ..
    } = &mut c_sf.archetype
    {
        *obsession = UsurperObsession::FixedRedirectDenyStun;
        *rival_board_mode = RivalBoardMode::HexArrowSeekFast;
        *auditor_spotlight = true;
        *win_race_target = Some(11);
        *rival_race_target = Some(5);
    }
    let mut s_sf = create_solo_game("w35-sf-charm", c_sf, deck.clone()).expect("sf");
    let start_rc = if let ArchetypeState::UsurpersWake(uw) = &mut s_sf.mode {
        uw.rival_edge = 3; // From (0,1), edge 3 points off the 7-card flower into empty (0,2)!
        uw.rival_edge_locked_this_turn = true;
        uw.rival_pawn.expect("rival").pos.coord
    } else {
        panic!("expected UsurpersWake");
    };
    let _ = crate::modes::apply_end_of_turn_archetype(&mut s_sf);
    if let ArchetypeState::UsurpersWake(uw) = &s_sf.mode {
        assert_eq!(
            uw.rival_pawn.expect("rival").pos.coord,
            start_rc,
            "HexArrowSeekFast must stall when CHARM-locked into empty void!"
        );
    }
    assert_eq!(assert_solo_invariants(&s_sf), [] as [String; 0]);

    // 3. PatronTour restless_burn_cards = 2 burns exact 2 cards & defeats cleanly on 1-card deck!
    let mut c_pt = SoloConfig::patron_tour_baseline();
    if let SoloArchetypeConfig::PatronTour {
        motion,
        taste_persona,
        taste_bonus_pts,
        restless_burn_cards,
        ..
    } = &mut c_pt.archetype
    {
        *motion = PatronMotion::Rotate60Cw;
        *taste_persona = true;
        *taste_bonus_pts = 2;
        *restless_burn_cards = 2;
    }
    let mut s_pt = create_solo_game("w35-pt-burn2", c_pt, deck).expect("pt");
    let before_draw = s_pt.draw_pile.len();
    crate::modes::patron_tour::on_restless_patron_tour(&mut s_pt);
    assert_eq!(s_pt.draw_pile.len(), before_draw - 2);
    if let ArchetypeState::PatronTour(pt) = &s_pt.mode {
        assert_eq!(pt.restless_burns, 2);
    }
    assert_eq!(assert_solo_invariants(&s_pt), [] as [String; 0]);

    // Drain down to 1 card left in draw_pile -> burn2 must burn that 1 card & set DeckExhausted!
    while s_pt.draw_pile.len() > 1 {
        let c = s_pt.draw_pile.remove(0);
        s_pt.discard_pile.push(c);
    }
    crate::modes::patron_tour::on_restless_patron_tour(&mut s_pt);
    assert_eq!(s_pt.draw_pile.len(), 0);
    assert!(matches!(
        s_pt.phase,
        SoloPhase::GameOver {
            outcome: SoloOutcome::Defeat(crate::types::SoloDefeatReason::DeckExhausted)
        }
    ));
    assert_eq!(assert_solo_invariants(&s_pt), [] as [String; 0]);
}

#[test]
fn wave4_mechanics_verify_watchman_lantern_diva_gazedare_twinsight_and_gappause() {
    use crate::board::explorer_sightline_edge;
    use crate::config::{
        OtherYouSynergy, PatronMotion, PatronScoring, RivalBoardMode, ShadowPredatorMode,
        SoloArchetypeConfig, StrikeSeverity, TwinCollisionRule, UsurperObsession,
    };
    use crate::types::{ArchetypeState, SoloAction, SoloActor};
    use labyrinth_rules::hex::neighbor_coord;
    use labyrinth_rules::types::{HexCoord, Power};

    let deck = shared_deck();

    // 1. Wildcard A (`WatchmanSpotlight`): satchel push-your-luck, Void cashout returns true &
    //    respawns at (0,0), Spotlight confiscation drops haul to discard_pile with 120-card parity!
    let mut c_heist = SoloConfig::no_honor_baseline();
    c_heist.common.charm_command = CharmCommandTreatment::VerbatimPawn;
    c_heist.common.restless_labyrinth = true;
    if let SoloArchetypeConfig::NoHonorAmongThieves {
        sub_mode,
        bank_target,
        ..
    } = &mut c_heist.archetype
    {
        *sub_mode = HeistSubMode::WatchmanSpotlight;
        *bank_target = 12;
    }
    let mut s_h = create_solo_game("w4-watchman-test", c_heist, deck.clone()).expect("heist");
    assert_eq!(assert_solo_invariants(&s_h), [] as [String; 0]);
    if let ArchetypeState::NoHonor(nh) = &mut s_h.mode {
        assert_eq!(nh.vault_slots.len(), 3);
        assert!(nh.watchman.is_some());
        // Simulate 2 cards in satchel, then Void-leap cashout (+3 pts, respawn at (0,0), returns true!).
        let v0 = nh.vault_slots[0].take().expect("v0");
        let v1 = nh.vault_slots[1].take().expect("v1");
        nh.haul.push(v0);
        nh.haul.push(v1);
    }
    let terminated = crate::modes::on_hazard_hit(&mut s_h, SoloActor::Primary, true);
    assert!(terminated, "WatchmanSpotlight Void-leap cashout MUST terminate movement immediately");
    if let ArchetypeState::NoHonor(nh) = &s_h.mode {
        assert_eq!(nh.bank_points, 3);
        assert_eq!(nh.haul, [] as [u16; 0]);
    }
    assert_eq!(s_h.explorer.pos.coord, HexCoord::ORIGIN);
    assert_eq!(assert_solo_invariants(&s_h), [] as [String; 0]);

    // Aim Watchman straight at Explorer while carrying 1 haul card -> end-of-turn confiscates!
    if let ArchetypeState::NoHonor(nh) = &mut s_h.mode {
        let v2 = nh.vault_slots[2].take().expect("v2");
        nh.haul.push(v2);
        // Watchman starts at neighbor(ORIGIN, 3); edge 0 points straight back across (0,0)!
        nh.watchman_edge = 0;
    }
    let _ = crate::modes::apply_end_of_turn_archetype(&mut s_h);
    if let ArchetypeState::NoHonor(nh) = &s_h.mode {
        assert!(nh.haul.is_empty(), "Spotlight must confiscate haul at end of turn");
        assert_eq!(nh.watchman_confiscations, 1);
        assert!(nh.vault_slots.iter().all(Option::is_some), "Vault must refill cleanly");
    }
    assert_eq!(assert_solo_invariants(&s_h), [] as [String; 0]);

    // 2. Wildcard B (`ReverseLantern`): Sleepwalker landing inside Explorer's Lantern scores Commission,
    //    AND `CHARM` steers Sleepwalker's end-of-turn step instead of paralyzing it!
    let mut c_lan = SoloConfig::patron_tour_baseline();
    if let SoloArchetypeConfig::PatronTour {
        motion,
        scoring,
        taste_persona,
        ..
    } = &mut c_lan.archetype
    {
        *motion = PatronMotion::WanderingCelebrity;
        *scoring = PatronScoring::ReverseLantern;
        *taste_persona = false;
    }
    let mut s_lan = create_solo_game("w4-lantern-test", c_lan, deck.clone()).expect("lantern");
    let lantern_e = explorer_sightline_edge(s_lan.explorer);
    let target_hex = neighbor_coord(s_lan.explorer.pos.coord, lantern_e);
    if let Some(target_card_id) = s_lan.board.get(&target_hex).map(|p| p.card_id) {
        let matching_card = s_lan.draw_pile.iter().position(|&cid| {
            crate::cards::shares_any_power(&s_lan.cards, cid, target_card_id)
        });
        if let Some(pos) = matching_card {
            let match_cid = s_lan.draw_pile.remove(pos);
            if let ArchetypeState::PatronTour(pt) = &mut s_lan.mode
                && let Some(old) = pt.commissions[0].replace(match_cid)
            {
                s_lan.discard_pile.push(old);
            }
            let _ = crate::modes::on_hex_entered(&mut s_lan, SoloActor::Patron, target_hex);
            if let ArchetypeState::PatronTour(pt) = &s_lan.mode {
                assert!(pt.points >= 1, "ReverseLantern must score Sleepwalker inside Explorer beam");
            }
        }
    }
    // Verify `CHARM` (`patron_locked_this_turn = true`) still allows Sleepwalker to step onto occupied `fwd`!
    let prev_sleep_c = if let ArchetypeState::PatronTour(pt) = &mut s_lan.mode {
        pt.patron_locked_this_turn = true;
        pt.patron_command_moved_this_turn = false;
        // Aim along an occupied neighbor != explorer!
        let open_e = labyrinth_rules::hex::ALL_EDGES
            .into_iter()
            .find(|&e| {
                let nc = neighbor_coord(pt.patron.pos.coord, e);
                s_lan.board.contains_key(&nc) && nc != s_lan.explorer.pos.coord
            })
            .expect("open neighbor for sleepwalker");
        pt.patron_edge = open_e;
        pt.patron.pos.coord
    } else {
        panic!("expected PatronTour");
    };
    let _ = crate::modes::apply_end_of_turn_archetype(&mut s_lan);
    if let ArchetypeState::PatronTour(pt) = &s_lan.mode {
        assert_ne!(
            pt.patron.pos.coord, prev_sleep_c,
            "ReverseLantern CHARM must steer Sleepwalker's step instead of paralyzing it!"
        );
    }
    assert_eq!(assert_solo_invariants(&s_lan), [] as [String; 0]);

    // 3. Wave-4 S3 (`Gaze-Dare`): COMMAND after Gaze-Dare does NOT claw back Dare bonus!
    let mut c_s3 = SoloConfig::shadow_hunt_baseline();
    if let SoloArchetypeConfig::ShadowHunt {
        hunter_motion,
        stalker_signature,
        predator_mode,
        dare_bonus,
        gaze_dare,
        strike_severity,
        open_goal_count,
        ..
    } = &mut c_s3.archetype
    {
        *hunter_motion = HunterMotion::AlwaysOneHexToward;
        *stalker_signature = false;
        *predator_mode = ShadowPredatorMode::TheGaze;
        *dare_bonus = false;
        *gaze_dare = true;
        *strike_severity = StrikeSeverity::OneTorchOnly;
        *open_goal_count = 3;
    }
    let mut s_s3 = create_solo_game("w4-s3-test", c_s3, deck.clone()).expect("s3");
    if let ArchetypeState::ShadowHunt(sh) = &mut s_s3.mode {
        sh.points = 4;
        sh.dared_this_turn = true;
    }
    s_s3.phase = SoloPhase::ResolvePower {
        power: Power::Command,
        source_card_id: s_s3.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let s_s3_after = apply_action(
        &s_s3,
        SoloAction::PowerCommandPawn {
            target: SoloActor::Hunter(0),
        },
    )
    .expect("s3 command");
    if let ArchetypeState::ShadowHunt(sh) = &s_s3_after.mode {
        assert_eq!(sh.points, 4, "S3 Gaze-Dare must omit legacy Dare+COMMAND clawback");
    }
    assert_eq!(assert_solo_invariants(&s_s3_after), [] as [String; 0]);

    // 4. Wave-4 R3 (`ClockworkAdvanceGapPause`): facing empty void spends turn rotating CW without stepping!
    let mut c_r3 = SoloConfig::usurpers_wake_baseline();
    c_r3.common.charm_command = CharmCommandTreatment::VerbatimPawn;
    c_r3.common.erosion = ErosionRule::WakeCollapse;
    if let SoloArchetypeConfig::UsurpersWake {
        obsession,
        rival_board_mode,
        auditor_spotlight,
        win_race_target,
        rival_race_target,
        ..
    } = &mut c_r3.archetype
    {
        *obsession = UsurperObsession::FixedRedirectDenyStun;
        *rival_board_mode = RivalBoardMode::ClockworkAdvanceGapPause;
        *auditor_spotlight = true;
        *win_race_target = Some(11);
        *rival_race_target = Some(6);
    }
    let mut s_r3 = create_solo_game("w4-r3-gappause", c_r3, deck.clone()).expect("r3");
    let orig_rc = if let ArchetypeState::UsurpersWake(uw) = &mut s_r3.mode {
        uw.rival_edge = 3; // Facing off-flower empty hex!
        uw.rival_pawn.expect("rp").pos.coord
    } else {
        panic!("expected UsurpersWake");
    };
    let _ = crate::modes::apply_end_of_turn_archetype(&mut s_r3);
    if let ArchetypeState::UsurpersWake(uw) = &s_r3.mode {
        assert_eq!(
            uw.rival_pawn.expect("rp").pos.coord,
            orig_rc,
            "ClockworkAdvanceGapPause must NOT step when facing empty gap/rim"
        );
        assert_ne!(uw.rival_edge, 3, "ClockworkAdvanceGapPause must re-aim CW away from empty gap");
    }
    assert_eq!(assert_solo_invariants(&s_r3), [] as [String; 0]);

    // 5. Wave-4 O4 (`zero_death_burn_cards`): Restless burns 2 deck cards, NEVER deducts Lives!
    let mut c_o4 = SoloConfig::other_you_baseline();
    c_o4.common.restless_labyrinth = true;
    if let SoloArchetypeConfig::TheOtherYou {
        synergy,
        collision_rule,
        zero_death_burn_cards,
        tether_radius,
        max_sync_gap,
        ..
    } = &mut c_o4.archetype
    {
        *synergy = OtherYouSynergy::HarmonicOrbit;
        *collision_rule = TwinCollisionRule::SwapGoals;
        *zero_death_burn_cards = 2;
        *tether_radius = None;
        *max_sync_gap = None;
    }
    let mut s_o4 = create_solo_game("w4-o4-zerodeath", c_o4, deck).expect("o4");
    let before_draw = s_o4.draw_pile.len();
    let before_lives = if let ArchetypeState::OtherYou(oy) = &s_o4.mode {
        oy.lives
    } else {
        0
    };
    crate::modes::on_restless_violation(&mut s_o4);
    assert_eq!(s_o4.draw_pile.len(), before_draw - 2);
    if let ArchetypeState::OtherYou(oy) = &s_o4.mode {
        assert_eq!(oy.lives, before_lives, "O4 zero-death must never deduct Shared Lives");
    }
    assert_eq!(assert_solo_invariants(&s_o4), [] as [String; 0]);
}

#[test]
fn wave5_mechanics_verify_s5_stalker_stun_o5_muse_two_wave_and_r4_burn2() {
    let (deck, _) =
        default_canonical_deck("wave5-invariants", DeckGenerationConfig::default()).expect("deck");

    // 1. S5 (`stalker_stun_on_match`): deals `stalker_persona` without Loud lookup, sets `has_persona()`,
    //    and banking a Stalker-matching Open Goal stuns the Hunter for 1 turn!
    let mut c_s5 = SoloConfig::shadow_hunt_baseline();
    c_s5.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
    if let SoloArchetypeConfig::ShadowHunt {
        hunter_motion,
        stalker_signature,
        predator_mode,
        gaze_dare,
        open_goal_count,
        goal_entries_to_bank,
        stalker_stun_on_match,
        ..
    } = &mut c_s5.archetype
    {
        *hunter_motion = crate::config::HunterMotion::AlwaysOneHexToward;
        *stalker_signature = false;
        *predator_mode = crate::config::ShadowPredatorMode::TheGaze;
        *gaze_dare = true;
        *open_goal_count = 3;
        *goal_entries_to_bank = 1;
        *stalker_stun_on_match = true;
    }
    assert!(c_s5.archetype.has_persona());
    let mut s_s5 = create_solo_game("w5-s5-stun", c_s5, deck.clone()).expect("s5");
    let sp = if let ArchetypeState::ShadowHunt(sh) = &s_s5.mode {
        sh.stalker_persona.expect("S5 must deal stalker_persona from reserve")
    } else {
        panic!("expected ShadowHunt");
    };
    assert_eq!(assert_solo_invariants(&s_s5), [] as [String; 0]);
    // Plant a Stalker-matching card in Goal slot 0 that also matches a board hex, then enter it.
    let sp_mask = s_s5.card(sp).power_mask();
    let board_mask = s_s5
        .board
        .values()
        .fold(0u16, |acc, p| acc | s_s5.card(p.card_id).power_mask());
    let match_g = s_s5
        .unseen_reserve
        .iter()
        .copied()
        .find(|&c| {
            let m = s_s5.card(c).power_mask();
            (m & sp_mask) != 0 && (m & board_mask) != 0
        })
        .expect("matching reserve card");
    let tc = s_s5
        .board
        .values()
        .find(|p| (s_s5.card(p.card_id).power_mask() & s_s5.card(match_g).power_mask()) != 0)
        .map(|p| p.coord)
        .expect("matching board coord");
    // Swap goal[0] with match_g preserving 120-card conservation!
    let mut res = s_s5.unseen_reserve.to_vec();
    let rpos = res.iter().position(|&c| c == match_g).expect("rpos");
    if let ArchetypeState::ShadowHunt(sh) = &mut s_s5.mode {
        let old = sh.goals[0].replace(match_g).expect("old goal");
        res[rpos] = old;
    }
    s_s5.unseen_reserve = std::sync::Arc::from(res);
    let _ = crate::modes::on_hex_entered(&mut s_s5, SoloActor::Primary, tc);
    if let ArchetypeState::ShadowHunt(sh) = &s_s5.mode {
        assert!(sh.hunters[0].stunned, "S5 banking Stalker-matching Goal must stun Hunter!");
        assert_eq!(sh.bounties_scored, 1);
    }
    assert_eq!(assert_solo_invariants(&s_s5), [] as [String; 0]);

    // 2. O5 (`muse_on_bank`): deals `mentor_persona`, triggers 2-wave non-recursive sibling `+1`
    //    even on simultaneous Tandem Bank, and never corrupts 120-card conservation!
    let mut c_o5 = SoloConfig::other_you_baseline();
    c_o5.common.clock = ClockCoupling::DeckAsClock { deck_size: 32 };
    if let SoloArchetypeConfig::TheOtherYou {
        tether_radius,
        max_sync_gap,
        goal_entries_to_bank,
        goal_quota_each,
        synergy,
        collision_rule,
        follow_steps,
        mentor_persona,
        zero_death_burn_cards,
        muse_on_bank,
        ..
    } = &mut c_o5.archetype
    {
        *tether_radius = None;
        *max_sync_gap = None;
        *goal_entries_to_bank = 2;
        *goal_quota_each = 4;
        *synergy = OtherYouSynergy::TwinSightline;
        *collision_rule = TwinCollisionRule::SwapGoals;
        *follow_steps = 3;
        *mentor_persona = false;
        *zero_death_burn_cards = 1;
        *muse_on_bank = true;
    }
    assert!(c_o5.archetype.has_persona());
    let mut s_o5 = create_solo_game("w5-o5-muse", c_o5, deck.clone()).expect("o5");
    let mp = if let ArchetypeState::OtherYou(oy) = &s_o5.mode {
        oy.mentor_persona.expect("O5 must deal Muse persona from reserve")
    } else {
        panic!("expected OtherYou");
    };
    let mp_mask = s_o5.card(mp).power_mask();
    let muse_g = s_o5
        .unseen_reserve
        .iter()
        .copied()
        .find(|&c| (s_o5.card(c).power_mask() & mp_mask) != 0)
        .expect("muse matching card");
    let mut res = s_o5.unseen_reserve.to_vec();
    let rpos = res.iter().position(|&c| c == muse_g).expect("rpos");
    if let ArchetypeState::OtherYou(oy) = &mut s_o5.mode {
        let old = oy.goal_a.replace(muse_g).expect("old goal_a");
        res[rpos] = old;
        // Simultaneous Tandem Bank: BOTH pending_bank_a & pending_bank_b!
        oy.hits_a = 2;
        oy.pending_bank_a = true;
        oy.hits_b = 2;
        oy.pending_bank_b = true;
    }
    s_o5.unseen_reserve = std::sync::Arc::from(res);
    let _ = crate::modes::apply_end_of_turn_archetype(&mut s_o5);
    if let ArchetypeState::OtherYou(oy) = &s_o5.mode {
        assert_eq!(oy.banked_a.len(), 1);
        assert_eq!(oy.banked_b.len(), 1);
        assert_eq!(
            oy.hits_b, 1,
            "O5 Wave-2 Muse bonus MUST credit +1 onto Twin B's freshly drawn Goal after simultaneous bank!"
        );
        assert!(oy.mentor_triggers >= 1);
    }
    assert_eq!(assert_solo_invariants(&s_o5), [] as [String; 0]);

    // 3. R4 (`UsurpersWake` `restless_burn_cards = 2`): burns 2 cards on Restless!
    let mut c_r4 = SoloConfig::usurpers_wake_baseline();
    c_r4.common.charm_command = CharmCommandTreatment::VerbatimPawn;
    c_r4.common.restless_labyrinth = true;
    c_r4.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
    if let SoloArchetypeConfig::UsurpersWake {
        rival_board_mode,
        auditor_spotlight,
        win_race_target,
        rival_race_target,
        restless_burn_cards,
        ..
    } = &mut c_r4.archetype
    {
        *rival_board_mode = crate::config::RivalBoardMode::ClockworkAdvanceGapPause;
        *auditor_spotlight = true;
        *win_race_target = Some(12);
        *rival_race_target = Some(4);
        *restless_burn_cards = 2;
    }
    let mut s_r4 = create_solo_game("w5-r4-burn2", c_r4, deck).expect("r4");
    let before = s_r4.draw_pile.len();
    crate::modes::on_restless_violation(&mut s_r4);
    assert_eq!(s_r4.draw_pile.len(), before - 2, "R4 Burn-2 must burn 2 cards on Restless");
    assert_eq!(assert_solo_invariants(&s_r4), [] as [String; 0]);
}
