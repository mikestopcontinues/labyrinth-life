use labyrinth_solo::config::{
    ArithmeticPhilosophyMode, ArithmeticSubMode, BoardGeometry, CasingBonus,
    CharmCommandTreatment, ClockCoupling, DefenseSlot, DualCadence, ErosionRule, ExtractionZone,
    FerryValidation, GateRing, HeistSubMode, HunterMotion, NextDestRule, OuroborosReward,
    OverpayPenalty, RivalMotion, RivalSanctuaryMode, SoloArchetypeConfig, SoloConfig,
    SoloLuckMode, StrikeSeverity,
};

/// Builds the full Phase-0 broad experimentation matrix covering ALL 7 solo archetypes ×
/// orthogonal rule variations + cross-cutting controls (`StripDeck91`, `CursedSelf`, erosion,
/// defense slot, board geometry).
pub fn build_phase0_matrix() -> Vec<SoloConfig> {
    let mut cfgs = Vec::with_capacity(64);

    // 1. THE OTHER YOU (Synchronized Dual-Explorer Solitaire)
    cfgs.push(SoloConfig::other_you_baseline());
    for (label, mutate) in [
        ("other-you/tether-3", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::TheOtherYou { tether_radius, .. } = &mut c.archetype {
                *tether_radius = Some(3);
            }
        }) as Box<dyn Fn(&mut SoloConfig)>),
        ("other-you/tether-5", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::TheOtherYou { tether_radius, .. } = &mut c.archetype {
                *tether_radius = Some(5);
            }
        })),
        ("other-you/tether-off", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::TheOtherYou { tether_radius, .. } = &mut c.archetype {
                *tether_radius = None;
            }
        })),
        ("other-you/sync-gap-0", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::TheOtherYou { max_sync_gap, .. } = &mut c.archetype {
                *max_sync_gap = Some(0);
            }
        })),
        ("other-you/sync-gap-off", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::TheOtherYou { max_sync_gap, .. } = &mut c.archetype {
                *max_sync_gap = None;
            }
        })),
        ("other-you/cadence-both4", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::TheOtherYou { cadence, .. } = &mut c.archetype {
                *cadence = DualCadence::Both4;
            }
        })),
        ("other-you/cadence-alternate", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::TheOtherYou { cadence, .. } = &mut c.archetype {
                *cadence = DualCadence::Alternate;
            }
        })),
        ("other-you/restless-off", Box::new(|c: &mut SoloConfig| {
            c.common.restless_labyrinth = false;
        })),
        ("other-you/deck-42-entries2", Box::new(|c: &mut SoloConfig| {
            c.common.clock = ClockCoupling::DeckAsClock { deck_size: 42 };
            if let SoloArchetypeConfig::TheOtherYou { goal_entries_to_bank, .. } = &mut c.archetype {
                *goal_entries_to_bank = 2;
            }
        })),
        ("other-you/knowhow", Box::new(|c: &mut SoloConfig| {
            c.common.defense_slot = DefenseSlot::KnowHow;
        })),
        ("other-you/cursed-self-ctrl", Box::new(|c: &mut SoloConfig| {
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::CursedSelf;
        })),
        ("other-you/strip91-ctrl", Box::new(|c: &mut SoloConfig| {
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::StripDeck91;
        })),
    ] {
        let mut c = SoloConfig::other_you_baseline();
        c.label = label.into();
        mutate(&mut c);
        cfgs.push(c);
    }

    // 2. SHADOW HUNT (Autonomous Pursuing/Devouring Predator Pawn)
    cfgs.push(SoloConfig::shadow_hunt_baseline());
    for (label, mutate) in [
        ("shadow-hunt/2-hunters", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::ShadowHunt { hunter_count, .. } = &mut c.archetype {
                *hunter_count = 2;
            }
        }) as Box<dyn Fn(&mut SoloConfig)>),
        ("shadow-hunt/path-2-4", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::ShadowHunt { hunter_motion, .. } = &mut c.archetype {
                *hunter_motion = HunterMotion::PathFollow { quiet_steps: 2, surge_steps: 4 };
            }
        })),
        ("shadow-hunt/path-flat-3", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::ShadowHunt { hunter_motion, .. } = &mut c.archetype {
                *hunter_motion = HunterMotion::PathFollow { quiet_steps: 3, surge_steps: 3 };
            }
        })),
        ("shadow-hunt/wall-phase-half", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::ShadowHunt { hunter_motion, .. } = &mut c.archetype {
                *hunter_motion = HunterMotion::WallPhaseHalfPerTurn;
            }
        })),
        ("shadow-hunt/hunger-off", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::ShadowHunt { hunger_ambush, .. } = &mut c.archetype {
                *hunger_ambush = false;
            }
        })),
        ("shadow-hunt/strike-burn2", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::ShadowHunt { strike_severity, .. } = &mut c.archetype {
                *strike_severity = StrikeSeverity::OneTorchBurn2Cards;
            }
        })),
        ("shadow-hunt/strike-instant", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::ShadowHunt { strike_severity, .. } = &mut c.archetype {
                *strike_severity = StrikeSeverity::InstantLoss;
            }
        })),
        ("shadow-hunt/arena-r2", Box::new(|c: &mut SoloConfig| {
            c.common.board = BoardGeometry::ArenaR2;
        })),
        ("shadow-hunt/pm9", Box::new(|c: &mut SoloConfig| {
            c.common.board = BoardGeometry::PlaymatR3Pm9;
        })),
        ("shadow-hunt/strip91-ctrl", Box::new(|c: &mut SoloConfig| {
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::StripDeck91;
        })),
    ] {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = label.into();
        mutate(&mut c);
        cfgs.push(c);
    }

    // 3. DEVIL'S ARITHMETIC + CONTRADICTION ENGINE
    cfgs.push(SoloConfig::devils_arithmetic_baseline());
    for (label, mutate) in [
        ("devils-arith/split-4-4-4", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::DevilsArithmetic { tribute_split, .. } = &mut c.archetype {
                *tribute_split = [4, 4, 4];
            }
        }) as Box<dyn Fn(&mut SoloConfig)>),
        ("devils-arith/split-2-4-6", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::DevilsArithmetic { tribute_split, .. } = &mut c.archetype {
                *tribute_split = [2, 4, 6];
            }
        })),
        ("devils-arith/instant-overpay", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::DevilsArithmetic { overpay_penalty, .. } = &mut c.archetype {
                *overpay_penalty = OverpayPenalty::InstantLoss;
            }
        })),
        ("devils-arith/erosion-none", Box::new(|c: &mut SoloConfig| {
            c.common.erosion = ErosionRule::None;
        })),
        ("devils-arith/erosion-goal", Box::new(|c: &mut SoloConfig| {
            c.common.erosion = ErosionRule::RemoveGoalMatching;
        })),
        ("devils-arith/philo-permute", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::DevilsArithmetic { philosophy_mode, .. } = &mut c.archetype {
                *philosophy_mode = ArithmeticPhilosophyMode::PermuteTwoContractsKeepCounts;
            }
        })),
        ("devils-arith/contradiction-rotate", Box::new(|c: &mut SoloConfig| {
            c.common.clock = ClockCoupling::DeckAsClock { deck_size: 34 };
            if let SoloArchetypeConfig::DevilsArithmetic { sub_mode, .. } = &mut c.archetype {
                *sub_mode = ArithmeticSubMode::ContradictionRotate;
            }
        })),
        ("devils-arith/strip91-ctrl", Box::new(|c: &mut SoloConfig| {
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::StripDeck91;
        })),
    ] {
        let mut c = SoloConfig::devils_arithmetic_baseline();
        c.label = label.into();
        mutate(&mut c);
        cfgs.push(c);
    }

    // 4. NO HONOR AMONG THIEVES + ABYSSAL WAGER
    cfgs.push(SoloConfig::no_honor_baseline());
    for (label, mutate) in [
        ("no-honor/bank-7", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::NoHonorAmongThieves { bank_target, .. } = &mut c.archetype {
                *bank_target = 7;
            }
        }) as Box<dyn Fn(&mut SoloConfig)>),
        ("no-honor/bank-9", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::NoHonorAmongThieves { bank_target, .. } = &mut c.archetype {
                *bank_target = 9;
            }
        })),
        ("no-honor/escapes-4-lives-2", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::NoHonorAmongThieves { escapes, lives, .. } = &mut c.archetype {
                *escapes = 4;
                *lives = 2;
            }
        })),
        ("no-honor/escapes-3-lives-3", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::NoHonorAmongThieves { escapes, lives, .. } = &mut c.archetype {
                *escapes = 3;
                *lives = 3;
            }
        })),
        ("no-honor/peek-top-2", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::NoHonorAmongThieves { casing_bonus, .. } = &mut c.archetype {
                *casing_bonus = CasingBonus::PeekTop2Reorder;
            }
        })),
        ("no-honor/origin-return", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::NoHonorAmongThieves { extraction_zone, .. } = &mut c.archetype {
                *extraction_zone = ExtractionZone::OriginReturn;
            }
        })),
        ("no-honor/abyssal-wager-12", Box::new(|c: &mut SoloConfig| {
            c.common.clock = ClockCoupling::DeckAsClock { deck_size: 38 };
            if let SoloArchetypeConfig::NoHonorAmongThieves { sub_mode, bank_target, extraction_zone, .. } = &mut c.archetype {
                *sub_mode = HeistSubMode::AbyssalWager;
                *bank_target = 12;
                *extraction_zone = ExtractionZone::OriginReturn;
            }
        })),
        ("no-honor/strip91-ctrl", Box::new(|c: &mut SoloConfig| {
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::StripDeck91;
        })),
    ] {
        let mut c = SoloConfig::no_honor_baseline();
        c.label = label.into();
        mutate(&mut c);
        cfgs.push(c);
    }

    // 5. THE USURPER'S WAKE
    cfgs.push(SoloConfig::usurpers_wake_baseline());
    for (label, mutate) in [
        ("usurpers-wake/width-2", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::UsurpersWake { market_width, net_target, .. } = &mut c.archetype {
                *market_width = 2;
                *net_target = 8;
            }
        }) as Box<dyn Fn(&mut SoloConfig)>),
        ("usurpers-wake/width-4", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::UsurpersWake { market_width, .. } = &mut c.archetype {
                *market_width = 4;
            }
        })),
        ("usurpers-wake/rival-cycle", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::UsurpersWake { rival_motion, .. } = &mut c.archetype {
                *rival_motion = RivalMotion::Cycle;
            }
        })),
        ("usurpers-wake/rival-double-steal", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::UsurpersWake { rival_motion, .. } = &mut c.archetype {
                *rival_motion = RivalMotion::DoubleOnSteal;
            }
        })),
        ("usurpers-wake/cap-1", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::UsurpersWake { claim_cap_per_turn, .. } = &mut c.archetype {
                *claim_cap_per_turn = Some(1);
            }
        })),
        ("usurpers-wake/sanc-freeze", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::UsurpersWake { rival_sanctuary, .. } = &mut c.archetype {
                *rival_sanctuary = RivalSanctuaryMode::Freeze;
            }
        })),
        ("usurpers-wake/erosion-none", Box::new(|c: &mut SoloConfig| {
            c.common.erosion = ErosionRule::None;
        })),
        ("usurpers-wake/strip91-ctrl", Box::new(|c: &mut SoloConfig| {
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::StripDeck91;
        })),
    ] {
        let mut c = SoloConfig::usurpers_wake_baseline();
        c.label = label.into();
        mutate(&mut c);
        cfgs.push(c);
    }

    // 6. THE FERRYMAN
    cfgs.push(SoloConfig::ferryman_baseline());
    for (label, mutate) in [
        ("ferryman/sep-3", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::TheFerryman { min_separation, .. } = &mut c.archetype {
                *min_separation = 3;
            }
        }) as Box<dyn Fn(&mut SoloConfig)>),
        ("ferryman/sep-4", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::TheFerryman { min_separation, .. } = &mut c.archetype {
                *min_separation = 4;
            }
        })),
        ("ferryman/validate-both", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::TheFerryman { validation, .. } = &mut c.archetype {
                *validation = FerryValidation::BothPowersAnyOrder;
            }
        })),
        ("ferryman/dest-prev-turn", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::TheFerryman { next_destination, .. } = &mut c.archetype {
                *next_destination = NextDestRule::PreviousTurnPlacement;
            }
        })),
        ("ferryman/quota-3", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::TheFerryman { delivery_quota, .. } = &mut c.archetype {
                *delivery_quota = 3;
            }
        })),
        ("ferryman/quota-5", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::TheFerryman { delivery_quota, .. } = &mut c.archetype {
                *delivery_quota = 5;
            }
        })),
        ("ferryman/pm9", Box::new(|c: &mut SoloConfig| {
            c.common.board = BoardGeometry::PlaymatR3Pm9;
        })),
        ("ferryman/strip91-ctrl", Box::new(|c: &mut SoloConfig| {
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::StripDeck91;
        })),
    ] {
        let mut c = SoloConfig::ferryman_baseline();
        c.label = label.into();
        mutate(&mut c);
        cfgs.push(c);
    }

    // 7. OUROBOROS-HEX (Circuit measured in DISTINCT HEX CARDS, triangle-inequality valid!)
    cfgs.push(SoloConfig::ouroboros_baseline());
    for (label, mutate) in [
        ("ouroboros/r2-max-12", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::OuroborosHex { max_circuit_cards, .. } = &mut c.archetype {
                *max_circuit_cards = 12;
            }
        }) as Box<dyn Fn(&mut SoloConfig)>),
        ("ouroboros/r2-max-16", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::OuroborosHex { max_circuit_cards, .. } = &mut c.archetype {
                *max_circuit_cards = 16;
            }
        })),
        ("ouroboros/r2-midpoints-max-12", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::OuroborosHex { gate_ring, max_circuit_cards, .. } = &mut c.archetype {
                *gate_ring = GateRing::Radius2Midpoints;
                *max_circuit_cards = 12;
            }
        })),
        ("ouroboros/r3-pm9-max-21", Box::new(|c: &mut SoloConfig| {
            c.common.board = BoardGeometry::PlaymatR3Pm9;
            if let SoloArchetypeConfig::OuroborosHex { gate_ring, max_circuit_cards, .. } = &mut c.archetype {
                *gate_ring = GateRing::Radius3;
                *max_circuit_cards = 21;
            }
        })),
        ("ouroboros/reward-any-rot", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::OuroborosHex { goal_match_reward, .. } = &mut c.archetype {
                *goal_match_reward = OuroborosReward::FreeRotateAny;
            }
        })),
        ("ouroboros/reward-draw1-disc1", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::OuroborosHex { goal_match_reward, .. } = &mut c.archetype {
                *goal_match_reward = OuroborosReward::Draw1Discard1;
            }
        })),
        ("ouroboros/reward-none", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::OuroborosHex { goal_match_reward, .. } = &mut c.archetype {
                *goal_match_reward = OuroborosReward::None;
            }
        })),
        ("ouroboros/luck-top-deck", Box::new(|c: &mut SoloConfig| {
            c.common.luck_mode = SoloLuckMode::TopDeckPower;
        })),
        ("ouroboros/allow-revisit-no-filter", Box::new(|c: &mut SoloConfig| {
            if let SoloArchetypeConfig::OuroborosHex { filter_single_exit_gates, allow_single_non_gate_revisit, .. } = &mut c.archetype {
                *filter_single_exit_gates = false;
                *allow_single_non_gate_revisit = true;
            }
        })),
        ("ouroboros/strip91-ctrl", Box::new(|c: &mut SoloConfig| {
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::StripDeck91;
        })),
    ] {
        let mut c = SoloConfig::ouroboros_baseline();
        c.label = label.into();
        mutate(&mut c);
        cfgs.push(c);
    }

    cfgs
}
