use labyrinth_solo::config::{
    ArithmeticContractLaw, ArithmeticPhilosophyMode, ArithmeticSubMode, ArithmeticVerbSet,
    BoardGeometry, CasingBonus, CharmCommandTreatment, ClockCoupling, DefenseSlot, DualCadence,
    ErosionRule, ExtractionZone, FerryValidation, GateRing, HeistSubMode, HunterMotion,
    HunterRelocation, NextDestRule, OtherYouSynergy, OuroborosReward, OverpayPenalty,
    PatronMotion, PatronScoring, RivalBoardMode, RivalMotion, RivalSanctuaryMode,
    ShadowPredatorMode, SoloArchetypeConfig, SoloConfig, SoloLuckMode, StalkerBountyMode,
    StrikeSeverity, TwinCollisionRule, UsurperCoupRule, UsurperObsession,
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

/// Phase-1 calibrated follow-up matrix informed by Cosmo Phase-0 empirical diagnostics:
/// - **The Other You:** calibrated quota (`3/4` goals × `2` entries), `deck=42/48`, `lives=4/5`,
///   and 2-consecutive-pure-rotary restless check vs `restless-off`.
/// - **Shadow Hunt:** 2-consecutive-idle `hunger_ambush`, `5/7` & `4/6` Hunter steps (Law #1!),
///   `target_points=12/15`, `deck=42`, `WallPhaseHalfPerTurn`, `2-hunters`.
/// - **Devil's Arithmetic:** deeper `instant-overpay`, `split-2-4-6`, `contradiction-rotate`,
///   `erosion=WakeCollapse` vs `None`, `StripDeck91` control.
/// - **No Honor Among Thieves:** `bank=6/7/8`, `escapes=3/4`, `lives=3`, `deck=36`,
///   `OriginReturn` vs `VoidLeap`, `AbyssalWager` `bank=8/10/12`.
/// - **Usurper's Wake:** top Phase-0 rules (`cap-1`, `rival-double-steal`, `sanc-freeze`,
///   `rival-cycle`, `base`, `erosion-none`, `StripDeck91` control).
/// - **The Ferryman:** `quota=3/4`, `Open` vs `PM9`, `sep=2/3`, `StripDeck91` control.
/// - **Ouroboros-Hex:** tested with Gate-to-Gate BFS heuristic across `R2`, `R2Midpoints`, `R3`,
///   plus `reward-none` and `allow-revisit-no-filter`.
pub fn build_phase1_matrix() -> Vec<SoloConfig> {
    let mut cfgs = Vec::with_capacity(48);

    // 1. The Other You
    for (label, deck, quota, entries, lives, restless, cadence, tether) in [
        ("other-you/p1-q3-e2-l4-d42", 42, 3, 2, 4, true, DualCadence::Both5, Some(4)),
        ("other-you/p1-q4-e2-l5-d48", 48, 4, 2, 5, true, DualCadence::Both5, Some(4)),
        ("other-you/p1-alt-q3-e2-l4-d42", 42, 3, 2, 4, true, DualCadence::Alternate, Some(4)),
        ("other-you/p1-restless-off-q3-e2-l3", 42, 3, 2, 3, false, DualCadence::Both5, Some(4)),
        ("other-you/p1-strip91-q3-e2-l4-d42", 42, 3, 2, 4, true, DualCadence::Both5, Some(4)),
        ("other-you/p1-q3-e2-l4-tether3", 42, 3, 2, 4, true, DualCadence::Both5, Some(3)),
    ] {
        let mut c = SoloConfig::other_you_baseline();
        c.label = label.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = restless;
        if label.contains("strip91") {
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::StripDeck91;
        }
        if let SoloArchetypeConfig::TheOtherYou {
            tether_radius,
            cadence: cd,
            goal_entries_to_bank,
            goal_quota_each,
            lives: lv,
            ..
        } = &mut c.archetype
        {
            *tether_radius = tether;
            *cd = cadence;
            *goal_entries_to_bank = entries;
            *goal_quota_each = quota;
            *lv = lives;
        }
        cfgs.push(c);
    }

    // 2. Shadow Hunt (hunger_ambush now waits 2 consecutive idle turns!)
    for (label, count, motion, target, entries, deck, hunger, board, strip) in [
        ("shadow-hunt/p1-3-5-t12-e2-d42", 1, HunterMotion::PathFollow { quiet_steps: 3, surge_steps: 5 }, 12, 2, 42, true, BoardGeometry::OpenTable, false),
        ("shadow-hunt/p1-4-6-t12-e2-d42", 1, HunterMotion::PathFollow { quiet_steps: 4, surge_steps: 6 }, 12, 2, 42, true, BoardGeometry::OpenTable, false),
        ("shadow-hunt/p1-5-7-t12-e2-d42", 1, HunterMotion::PathFollow { quiet_steps: 5, surge_steps: 7 }, 12, 2, 42, true, BoardGeometry::OpenTable, false),
        ("shadow-hunt/p1-2h-t12-e2-d42", 2, HunterMotion::PathFollow { quiet_steps: 3, surge_steps: 5 }, 12, 2, 42, true, BoardGeometry::OpenTable, false),
        ("shadow-hunt/p1-wallhalf-t12-e2-d42", 1, HunterMotion::WallPhaseHalfPerTurn, 12, 2, 42, true, BoardGeometry::OpenTable, false),
        ("shadow-hunt/p1-pm9-3-5-t12-e2-d42", 1, HunterMotion::PathFollow { quiet_steps: 3, surge_steps: 5 }, 12, 2, 42, true, BoardGeometry::PlaymatR3Pm9, false),
        ("shadow-hunt/p1-strip91-3-5-t12-e2", 1, HunterMotion::PathFollow { quiet_steps: 3, surge_steps: 5 }, 12, 2, 42, true, BoardGeometry::OpenTable, true),
        ("shadow-hunt/p1-hunger-off-t12-e2", 1, HunterMotion::PathFollow { quiet_steps: 3, surge_steps: 5 }, 12, 2, 42, false, BoardGeometry::OpenTable, false),
    ] {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = label.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.board = board;
        if strip {
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::StripDeck91;
        }
        if let SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            hunter_motion,
            hunger_ambush,
            target_points,
            goal_entries_to_bank,
            ..
        } = &mut c.archetype
        {
            *hunter_count = count;
            *hunter_motion = motion;
            *hunger_ambush = hunger;
            *target_points = target;
            *goal_entries_to_bank = entries;
        }
        cfgs.push(c);
    }

    // 3. Devil's Arithmetic + Contradiction Engine
    for label in [
        "devils-arith/instant-overpay",
        "devils-arith/split-2-4-6",
        "devils-arith/contradiction-rotate",
        "devils-arith/philo-permute",
        "devils-arithmetic/base",
        "devils-arith/erosion-none",
        "devils-arith/strip91-ctrl",
    ] {
        if let Some(c) = build_phase0_matrix().into_iter().find(|x| x.label == label) {
            cfgs.push(c);
        }
    }

    // 4. No Honor Among Thieves + Abyssal Wager
    for (label, sub, bank, esc, lives, deck, zone, strip) in [
        ("no-honor/p1-bank6-e3-l3-d36", HeistSubMode::HaulExtraction, 6, 3, 3, 36, ExtractionZone::VoidLeap, false),
        ("no-honor/p1-bank7-e3-l3-d36", HeistSubMode::HaulExtraction, 7, 3, 3, 36, ExtractionZone::VoidLeap, false),
        ("no-honor/p1-bank8-e4-l3-d36", HeistSubMode::HaulExtraction, 8, 4, 3, 36, ExtractionZone::VoidLeap, false),
        ("no-honor/p1-origin-b7-e3-l3-d36", HeistSubMode::HaulExtraction, 7, 3, 3, 36, ExtractionZone::OriginReturn, false),
        ("no-honor/p1-abyssal-b8-e3-l3-d40", HeistSubMode::AbyssalWager, 8, 3, 3, 40, ExtractionZone::OriginReturn, false),
        ("no-honor/p1-abyssal-b10-e3-l3-d40", HeistSubMode::AbyssalWager, 10, 3, 3, 40, ExtractionZone::OriginReturn, false),
        ("no-honor/p1-strip91-b7-e3-l3-d36", HeistSubMode::HaulExtraction, 7, 3, 3, 36, ExtractionZone::VoidLeap, true),
    ] {
        let mut c = SoloConfig::no_honor_baseline();
        c.label = label.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        if strip {
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::StripDeck91;
        }
        if let SoloArchetypeConfig::NoHonorAmongThieves {
            sub_mode,
            bank_target,
            escapes,
            lives: lv,
            extraction_zone,
            ..
        } = &mut c.archetype
        {
            *sub_mode = sub;
            *bank_target = bank;
            *escapes = esc;
            *lv = lives;
            *extraction_zone = zone;
        }
        cfgs.push(c);
    }

    // 5. Usurper's Wake
    for label in [
        "usurpers-wake/cap-1",
        "usurpers-wake/rival-double-steal",
        "usurpers-wake/rival-cycle",
        "usurpers-wake/sanc-freeze",
        "usurpers-wake/base",
        "usurpers-wake/erosion-none",
        "usurpers-wake/strip91-ctrl",
    ] {
        if let Some(c) = build_phase0_matrix().into_iter().find(|x| x.label == label) {
            cfgs.push(c);
        }
    }

    // 6. The Ferryman
    for label in [
        "ferryman/quota-3",
        "ferryman/base",
        "ferryman/pm9",
        "ferryman/sep-3",
        "ferryman/strip91-ctrl",
    ] {
        if let Some(c) = build_phase0_matrix().into_iter().find(|x| x.label == label) {
            cfgs.push(c);
        }
    }

    // 7. Ouroboros-Hex (now using Gate-to-Gate BFS progress heuristic!)
    for label in [
        "ouroboros/r2-midpoints-max-12",
        "ouroboros/base",
        "ouroboros/r2-max-16",
        "ouroboros/r3-pm9-max-21",
        "ouroboros/allow-revisit-no-filter",
        "ouroboros/strip91-ctrl",
    ] {
        if let Some(c) = build_phase0_matrix().into_iter().find(|x| x.label == label) {
            cfgs.push(c);
        }
    }

    cfgs
}

/// Paired CRN ablation specification: `(base_config, ablated_config, ablation_kind)`.
pub struct AblationPair {
    pub base_label: String,
    pub ablated: SoloConfig,
    pub kind: String,
}

/// Builds the focused Phase-1.5 verification matrix (`26` configs + `10` paired 120-card CRN
/// ablations) incorporating every Carbon High & Sims 1P BGG calibration finding:
/// - **Usurper's Wake:** `base`, `sanc-freeze`, `rival-cycle`, `cap-1`
/// - **The Other You:** `p1-q3-e2-l4-d42` (5-step Command + flip Charm), `p1-alt-q3-e2-l4-d42`, `tether-3`
/// - **Shadow Hunt:** `p15-loud-1hex-t12-e2-d36` (Sims synthesis!), `p15-loud-1hex-t12-e2-d40`,
///   `p15-wallhalf-t12-e2-d36`, `p1-wallhalf-t12-e2-d42`, `p1-4-6-t12-e2-d42` (wired `command_moved_hunter`)
/// - **Devil's Arithmetic (Restless Fix!):** `p15-restless-345-d26`, `p15-restless-345-d24`,
///   `p15-restless-444-d26`, `p15-restless-instant-d26`, `p15-restless-contradiction-d30`
/// - **No Honor Among Thieves:** `p1-abyssal-b8-e3-l3-d40`, `p1-bank7-e3-l3-d36`,
///   `p15-bank7-peek2-e3-l3-d36` (Carbon High agency variant)
/// - **The Ferryman:** `quota-3`, `p15-pm9-quota3`
/// - **Ouroboros-Hex (Lab Verification):** `r2-max-16`, `allow-revisit-no-filter`
pub fn build_phase15_matrix() -> (Vec<SoloConfig>, Vec<AblationPair>) {
    let p1 = build_phase1_matrix();
    let find_p1 = |lbl: &str| -> Option<SoloConfig> { p1.iter().find(|c| c.label == lbl).cloned() };

    let mut cfgs: Vec<SoloConfig> = Vec::with_capacity(32);

    // 1. Usurper's Wake
    for lbl in [
        "usurpers-wake/base",
        "usurpers-wake/sanc-freeze",
        "usurpers-wake/rival-cycle",
        "usurpers-wake/cap-1",
    ] {
        if let Some(c) = find_p1(lbl) {
            cfgs.push(c);
        }
    }

    // 2. The Other You (including d38 sharper-clutch variant recommended by Sims!)
    for lbl in [
        "other-you/p1-q3-e2-l4-d42",
        "other-you/p1-alt-q3-e2-l4-d42",
        "other-you/p1-q3-e2-l4-tether3",
    ] {
        if let Some(c) = find_p1(lbl) {
            cfgs.push(c);
        }
    }
    if let Some(mut c) = find_p1("other-you/p1-q3-e2-l4-d42") {
        c.label = "other-you/p15-q3-e2-l4-d38".into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: 38 };
        cfgs.push(c);
    }

    // 3. Shadow Hunt (including new Loud-Triggered 1-Hex Stalker!)
    for (label, motion, deck) in [
        ("shadow-hunt/p15-loud-1hex-t12-e2-d36", HunterMotion::LoudTriggeredOneHex, 36),
        ("shadow-hunt/p15-loud-1hex-t12-e2-d40", HunterMotion::LoudTriggeredOneHex, 40),
        ("shadow-hunt/p15-wallhalf-t12-e2-d36", HunterMotion::WallPhaseHalfPerTurn, 36),
    ] {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = label.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        if let SoloArchetypeConfig::ShadowHunt {
            hunter_motion,
            target_points,
            goal_entries_to_bank,
            ..
        } = &mut c.archetype
        {
            *hunter_motion = motion;
            *target_points = 12;
            *goal_entries_to_bank = 2;
        }
        cfgs.push(c);
    }
    for lbl in ["shadow-hunt/p1-wallhalf-t12-e2-d42", "shadow-hunt/p1-4-6-t12-e2-d42"] {
        if let Some(c) = find_p1(lbl) {
            cfgs.push(c);
        }
    }

    // 4. Devil's Arithmetic (Restless Labyrinth cure for 40-44% waiting-room stall!)
    for (label, sub, split, overpay, deck) in [
        ("devils-arith/p15-restless-345-d26", ArithmeticSubMode::ExactTribute, [3, 4, 5], OverpayPenalty::OneLife, 26),
        ("devils-arith/p15-restless-345-d24", ArithmeticSubMode::ExactTribute, [3, 4, 5], OverpayPenalty::OneLife, 24),
        ("devils-arith/p15-restless-444-d26", ArithmeticSubMode::ExactTribute, [4, 4, 4], OverpayPenalty::OneLife, 26),
        ("devils-arith/p15-restless-instant-d26", ArithmeticSubMode::ExactTribute, [3, 4, 5], OverpayPenalty::InstantLoss, 26),
        ("devils-arith/p15-restless-contradiction-d30", ArithmeticSubMode::ContradictionRotate, [3, 4, 5], OverpayPenalty::OneLife, 30),
    ] {
        let mut c = SoloConfig::devils_arithmetic_baseline();
        c.label = label.into();
        c.common.restless_labyrinth = true;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        if let SoloArchetypeConfig::DevilsArithmetic {
            sub_mode,
            tribute_split,
            overpay_penalty,
            ..
        } = &mut c.archetype
        {
            *sub_mode = sub;
            *tribute_split = split;
            *overpay_penalty = overpay;
        }
        cfgs.push(c);
    }

    // 5. No Honor Among Thieves
    for lbl in ["no-honor/p1-abyssal-b8-e3-l3-d40", "no-honor/p1-bank7-e3-l3-d36"] {
        if let Some(c) = find_p1(lbl) {
            cfgs.push(c);
        }
    }
    if let Some(mut c) = find_p1("no-honor/p1-bank7-e3-l3-d36") {
        c.label = "no-honor/p15-bank7-peek2-e3-l3-d36".into();
        if let SoloArchetypeConfig::NoHonorAmongThieves { casing_bonus, .. } = &mut c.archetype {
            *casing_bonus = CasingBonus::PeekTop2Reorder;
        }
        cfgs.push(c);
    }

    // 6. The Ferryman
    if let Some(c) = find_p1("ferryman/quota-3") {
        cfgs.push(c);
    }
    if let Some(mut c) = find_p1("ferryman/quota-3") {
        c.label = "ferryman/p15-pm9-quota3".into();
        c.common.board = BoardGeometry::PlaymatR3Pm9;
        cfgs.push(c);
    }

    // 7. Ouroboros-Hex (Lab Verification with 3-arc Gate BFS + Gate FreeRotate!)
    for lbl in ["ouroboros/r2-max-16", "ouroboros/allow-revisit-no-filter"] {
        if let Some(c) = find_p1(lbl) {
            cfgs.push(c);
        }
    }

    // ---- Unconfounded 120-card Paired CRN Ablations (exact same 120-card shuffle!) ----
    let mut ablations = Vec::with_capacity(14);
    let add_dead_cc = |cfgs: &[SoloConfig], ablations: &mut Vec<AblationPair>, base_lbl: &str| {
        if let Some(mut c) = cfgs.iter().find(|x| x.label == base_lbl).cloned() {
            c.label = format!("{base_lbl}#dead-cc");
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            ablations.push(AblationPair {
                base_label: base_lbl.into(),
                ablated: c,
                kind: "dead-charm-command-120".into(),
            });
        }
    };

    // Attach matched `#dead-cc` ablation to EVERY non-control candidate config so no candidate
    // is artificially docked -8..-10 SoloScore points (`MN = 0.0`) on leaderboards (Audit Loop 2 M1).
    let non_control_labels: Vec<String> = cfgs
        .iter()
        .filter(|c| !c.is_control)
        .map(|c| c.label.clone())
        .collect();
    for lbl in &non_control_labels {
        add_dead_cc(&cfgs, &mut ablations, lbl);
    }

    // Signature-mechanic ablations (same 120-card shuffle!).
    if let Some(mut c) = cfgs.iter().find(|x| x.label == "usurpers-wake/base").cloned() {
        c.label = "usurpers-wake/base#no-erosion".into();
        c.is_control = true;
        c.common.erosion = ErosionRule::None;
        ablations.push(AblationPair {
            base_label: "usurpers-wake/base".into(),
            ablated: c,
            kind: "no-wake-collapse".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "devils-arith/p15-restless-345-d26")
        .cloned()
    {
        c.label = "devils-arith/p15-restless-345-d26#no-restless".into();
        c.is_control = true;
        c.common.restless_labyrinth = false;
        ablations.push(AblationPair {
            base_label: "devils-arith/p15-restless-345-d26".into(),
            ablated: c,
            kind: "no-restless-labyrinth".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "other-you/p1-q3-e2-l4-d42")
        .cloned()
    {
        c.label = "other-you/p1-q3-e2-l4-d42#no-tether-sync".into();
        c.is_control = true;
        if let SoloArchetypeConfig::TheOtherYou {
            tether_radius,
            max_sync_gap,
            ..
        } = &mut c.archetype
        {
            *tether_radius = None;
            *max_sync_gap = None;
        }
        ablations.push(AblationPair {
            base_label: "other-you/p1-q3-e2-l4-d42".into(),
            ablated: c,
            kind: "no-tether-sync".into(),
        });
    }

    (cfgs, ablations)
}

/// Focused Top-4 Wave-2 orthogonal screening matrix (30 configs across Usurper's Wake, Shadow Hunt,
/// Devil's Arithmetic, and The Other You) synthesized from the 5-model brainstorm + Sims `SoloCQR` v2
/// pre-flight guardrails, paired with matched 120-card CRN `#dead-cc` ablations!
pub fn build_wave2_matrix() -> (Vec<SoloConfig>, Vec<AblationPair>) {
    let mut cfgs = Vec::new();
    let mut ablations = Vec::new();

    // 1. THE USURPER'S WAKE (8 configs — exact `d48` cap=2 control + Persona x Coup 2x2)
    let wake_base = |lbl: &str, obsession: UsurperObsession, coup: UsurperCoupRule| -> SoloConfig {
        let mut c = SoloConfig::usurpers_wake_baseline();
        c.label = lbl.into();
        if let SoloArchetypeConfig::UsurpersWake {
            obsession: ob,
            coup: cp,
            ..
        } = &mut c.archetype
        {
            *ob = obsession;
            *cp = coup;
        }
        c
    };
    let mut wake_ctrl = wake_base(
        "wake-w2/ctrl-d48",
        UsurperObsession::None,
        UsurperCoupRule::None,
    );
    wake_ctrl.is_control = true;
    cfgs.push(wake_ctrl);
    cfgs.push(wake_base(
        "wake-w2/living-obsession",
        UsurperObsession::LivingObsession,
        UsurperCoupRule::None,
    ));
    cfgs.push(wake_base(
        "wake-w2/obs-redirect-stun",
        UsurperObsession::FixedRedirectDenyStun,
        UsurperCoupRule::None,
    ));
    cfgs.push(wake_base(
        "wake-w2/simple-coup-10-6",
        UsurperObsession::None,
        UsurperCoupRule::SimpleCoup {
            target: 10,
            margin: 6,
        },
    ));
    cfgs.push(wake_base(
        "wake-w2/denial-coup-10-6",
        UsurperObsession::None,
        UsurperCoupRule::DenialCoup {
            target: 10,
            margin: 6,
        },
    ));
    cfgs.push(wake_base(
        "wake-w2/confirmed-margin-4x2",
        UsurperObsession::None,
        UsurperCoupRule::ConfirmedMargin {
            margin: 4,
            turns: 2,
        },
    ));
    cfgs.push(wake_base(
        "wake-w2/living-obs+simple-coup",
        UsurperObsession::LivingObsession,
        UsurperCoupRule::SimpleCoup {
            target: 10,
            margin: 6,
        },
    ));
    cfgs.push(wake_base(
        "wake-w2/obs-redirect+simple-coup",
        UsurperObsession::FixedRedirectDenyStun,
        UsurperCoupRule::SimpleCoup {
            target: 10,
            margin: 6,
        },
    ));

    // 2. SHADOW HUNT (8 configs — compressed 8pts/d26-d28 + minimalist Stalker + BloodScent vs Gaze x Dare)
    let shadow_mk = |lbl: &str,
                     deck: u8,
                     restless: bool,
                     severity: StrikeSeverity,
                     reloc: HunterRelocation,
                     stalker: bool,
                     pred: ShadowPredatorMode,
                     dare: bool|
     -> SoloConfig {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = restless;
        if let SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            hunter_motion,
            hunger_ambush,
            strike_severity,
            torches,
            target_points,
            goal_entries_to_bank,
            strike_relocation,
            stalker_signature,
            predator_mode,
            dare_bonus,
            ..
        } = &mut c.archetype
        {
            *hunter_count = 1;
            *hunter_motion = HunterMotion::LoudTriggeredOneHex;
            *hunger_ambush = false;
            *strike_severity = severity;
            *torches = 3;
            *target_points = 8;
            *goal_entries_to_bank = 2;
            *strike_relocation = reloc;
            *stalker_signature = stalker;
            *predator_mode = pred;
            *dare_bonus = dare;
        }
        c
    };
    let mut sh_ctrl = shadow_mk(
        "shadow-w2/ctrl-d26-min3",
        26,
        false,
        StrikeSeverity::OneTorchMinus1,
        HunterRelocation::ClosestMinDist3,
        false,
        ShadowPredatorMode::Classic,
        false,
    );
    sh_ctrl.is_control = true;
    cfgs.push(sh_ctrl);
    cfgs.push(shadow_mk(
        "shadow-w2/minimal-stalker-d26",
        26,
        false,
        StrikeSeverity::OneTorchMinus1,
        HunterRelocation::ClosestMinDist3,
        true,
        ShadowPredatorMode::Classic,
        false,
    ));
    cfgs.push(shadow_mk(
        "shadow-w2/blood-scent-d26",
        26,
        true,
        StrikeSeverity::OneTorchBurn2Cards,
        HunterRelocation::ClosestMinDist3,
        true,
        ShadowPredatorMode::BloodScent,
        false,
    ));
    cfgs.push(shadow_mk(
        "shadow-w2/blood-scent-prowl-d26",
        26,
        true,
        StrikeSeverity::OneTorchBurn2Cards,
        HunterRelocation::ClosestMinDist3,
        true,
        ShadowPredatorMode::BloodScentGoalProwl,
        false,
    ));
    cfgs.push(shadow_mk(
        "shadow-w2/blood-scent-dare-d26",
        26,
        true,
        StrikeSeverity::OneTorchBurn2Cards,
        HunterRelocation::ClosestMinDist3,
        true,
        ShadowPredatorMode::BloodScent,
        true,
    ));
    cfgs.push(shadow_mk(
        "shadow-w2/the-gaze-d26",
        26,
        true,
        StrikeSeverity::OneTorchBurn2Cards,
        HunterRelocation::StayPutStun1,
        true,
        ShadowPredatorMode::TheGaze,
        false,
    ));
    cfgs.push(shadow_mk(
        "shadow-w2/the-gaze-dare-d26",
        26,
        true,
        StrikeSeverity::OneTorchBurn2Cards,
        HunterRelocation::StayPutStun1,
        true,
        ShadowPredatorMode::TheGaze,
        true,
    ));
    cfgs.push(shadow_mk(
        "shadow-w2/the-gaze-dare-d28",
        28,
        true,
        StrikeSeverity::OneTorchBurn2Cards,
        HunterRelocation::StayPutStun1,
        true,
        ShadowPredatorMode::TheGaze,
        true,
    ));

    // 3. THE DEVIL'S ARITHMETIC (7 configs — ctrl-345-d24 + FinePrint / Ascending / LowestMonopoly)
    let devil_mk = |lbl: &str,
                    deck: u8,
                    split: [u8; 3],
                    overpay: OverpayPenalty,
                    law: ArithmeticContractLaw,
                    verbs: ArithmeticVerbSet,
                    dividend: bool|
     -> SoloConfig {
        let mut c = SoloConfig::devils_arithmetic_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        c.common.erosion = ErosionRule::WakeCollapse;
        if let SoloArchetypeConfig::DevilsArithmetic {
            sub_mode,
            tribute_split,
            overpay_penalty,
            lives,
            philosophy_mode,
            contract_law,
            verb_set,
            seal_dividend,
            ..
        } = &mut c.archetype
        {
            *sub_mode = ArithmeticSubMode::ExactTribute;
            *tribute_split = split;
            *overpay_penalty = overpay;
            *lives = 3;
            *philosophy_mode = ArithmeticPhilosophyMode::SwapWithHandKeepCount;
            *contract_law = law;
            *verb_set = verbs;
            *seal_dividend = dividend;
        }
        c
    };
    let mut da_ctrl = devil_mk(
        "devil-w2/ctrl-345-d24",
        24,
        [3, 4, 5],
        OverpayPenalty::OneLife,
        ArithmeticContractLaw::Standard,
        ArithmeticVerbSet::LegacySwapAndSplit,
        false,
    );
    da_ctrl.is_control = true;
    cfgs.push(da_ctrl);
    cfgs.push(devil_mk(
        "devil-w2/fine-print-transfer-d24",
        24,
        [3, 4, 5],
        OverpayPenalty::OneLife,
        ArithmeticContractLaw::FinePrint,
        ArithmeticVerbSet::LockPowerAndTransferTribute,
        false,
    ));
    cfgs.push(devil_mk(
        "devil-w2/fine-print-mute-swap-d24",
        24,
        [3, 4, 5],
        OverpayPenalty::OneLife,
        ArithmeticContractLaw::FinePrint,
        ArithmeticVerbSet::MuteAndSwapContracts,
        false,
    ));
    cfgs.push(devil_mk(
        "devil-w2/fine-print-dividend-d24",
        24,
        [3, 4, 5],
        OverpayPenalty::OneLife,
        ArithmeticContractLaw::FinePrint,
        ArithmeticVerbSet::LockPowerAndTransferTribute,
        true,
    ));
    cfgs.push(devil_mk(
        "devil-w2/ascending-mute-swap-246-d24",
        24,
        [2, 4, 6],
        OverpayPenalty::OneLife,
        ArithmeticContractLaw::AscendingSeal,
        ArithmeticVerbSet::MuteAndSwapContracts,
        false,
    ));
    cfgs.push(devil_mk(
        "devil-w2/monopoly-reopen-246-d24",
        24,
        [2, 4, 6],
        OverpayPenalty::SoftReopen,
        ArithmeticContractLaw::LowestMonopoly,
        ArithmeticVerbSet::MuteAndSwapContracts,
        false,
    ));
    cfgs.push(devil_mk(
        "devil-w2/monopoly-reopen-246-d22",
        22,
        [2, 4, 6],
        OverpayPenalty::SoftReopen,
        ArithmeticContractLaw::LowestMonopoly,
        ArithmeticVerbSet::MuteAndSwapContracts,
        false,
    ));

    // 4. THE OTHER YOU (7 configs — ctrl-d42 & ctrl-d38 + T9 + ChooseLead x 3 positive synergies!)
    let oy_mk = |lbl: &str,
                 deck: u8,
                 tether: Option<u8>,
                 sync: Option<u8>,
                 choose: bool,
                 syn: OtherYouSynergy,
                 coll: TwinCollisionRule|
     -> SoloConfig {
        let mut c = SoloConfig::other_you_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::TheOtherYou {
            tether_radius,
            max_sync_gap,
            cadence,
            goal_entries_to_bank,
            goal_quota_each,
            lives,
            choose_lead,
            synergy,
            collision_rule,
            ..
        } = &mut c.archetype
        {
            *tether_radius = tether;
            *max_sync_gap = sync;
            *cadence = DualCadence::Both5;
            *goal_entries_to_bank = 2;
            *goal_quota_each = 3;
            *lives = 4;
            *choose_lead = choose;
            *synergy = syn;
            *collision_rule = coll;
        }
        c
    };
    let mut oy_ctrl42 = oy_mk(
        "other-w2/ctrl-d42",
        42,
        Some(4),
        Some(1),
        false,
        OtherYouSynergy::None,
        TwinCollisionRule::LoseLife,
    );
    oy_ctrl42.is_control = true;
    cfgs.push(oy_ctrl42);
    let mut oy_ctrl38 = oy_mk(
        "other-w2/ctrl-d38",
        38,
        Some(4),
        Some(1),
        false,
        OtherYouSynergy::None,
        TwinCollisionRule::LoseLife,
    );
    oy_ctrl38.is_control = true;
    cfgs.push(oy_ctrl38);
    cfgs.push(oy_mk(
        "other-w2/t9-tether-only-d38",
        38,
        Some(4),
        None,
        false,
        OtherYouSynergy::None,
        TwinCollisionRule::LoseLife,
    ));
    cfgs.push(oy_mk(
        "other-w2/lead-harmonic-orbit-d38",
        38,
        None,
        Some(1),
        true,
        OtherYouSynergy::HarmonicOrbit,
        TwinCollisionRule::LoseLife,
    ));
    cfgs.push(oy_mk(
        "other-w2/lead-inharmony-swap-d42",
        42,
        Some(4),
        Some(1),
        true,
        OtherYouSynergy::InHarmony,
        TwinCollisionRule::SwapGoals,
    ));
    cfgs.push(oy_mk(
        "other-w2/lead-inharmony-swap-d38",
        38,
        Some(4),
        Some(1),
        true,
        OtherYouSynergy::InHarmony,
        TwinCollisionRule::SwapGoals,
    ));
    cfgs.push(oy_mk(
        "other-w2/lead-band-echo-d36",
        36,
        None,
        Some(1),
        true,
        OtherYouSynergy::BandEcho,
        TwinCollisionRule::LoseLife,
    ));

    // Matched 120-card CRN `#dead-cc` ablations on EVERY Wave-2 config!
    let labels: Vec<String> = cfgs.iter().map(|c| c.label.clone()).collect();
    for lbl in &labels {
        if let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned() {
            c.label = format!("{lbl}#dead-cc");
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "dead-charm-command-120".into(),
            });
        }
    }

    (cfgs, ablations)
}

/// Focused Wave-2.5 calibration micro-screen (`16` tuned Top-4 finalist cells + matched 120-card
/// CRN `#dead-cc` ablations) to lock exact Rung-2 default + 3-rung difficulty ladders BEFORE
/// training the focused 4-mode `solo-v5` specialist:
/// - **Usurper's Wake (4):** `FixedRedirectDenyStun` x `{SimpleCoup(10,+6), ConfirmedMargin(4,2)}` x `rival_starting_claims = {1, 2}` (`d48`).
/// - **Shadow Hunt (4):** `TheGaze + Dare` raised to `target = 10` (`d26/d28`, `3/2` Torches) + `BloodScentProwl` Rung-3 `2`-Torch check.
/// - **Devil's Arithmetic (4):** `LowestMonopoly + SoftReopen` (`d26`, `3/4/5` Rung 1, `LockPowerAndTransferTribute` combo) + `FinePrint + Transfer` (`2/4/6 d26`).
/// - **The Other You (4):** Raised to `goal_quota_each = 4, lives = 3` across calibrated control + all 3 positive Twin synergies (`InHarmony+Swap`, `HarmonicOrbit`, `BandEcho`).
pub fn build_wave25_matrix() -> (Vec<SoloConfig>, Vec<AblationPair>) {
    let mut cfgs = Vec::with_capacity(16);
    let mut ablations = Vec::with_capacity(16);

    // 1. THE USURPER'S WAKE (4 cells)
    let wake_mk = |lbl: &str, coup: UsurperCoupRule, rival_start: u8| -> SoloConfig {
        let mut c = SoloConfig::usurpers_wake_baseline();
        c.label = lbl.into();
        if let SoloArchetypeConfig::UsurpersWake {
            obsession,
            coup: cp,
            rival_starting_claims,
            ..
        } = &mut c.archetype
        {
            *obsession = UsurperObsession::FixedRedirectDenyStun;
            *cp = coup;
            *rival_starting_claims = rival_start;
        }
        c
    };
    cfgs.push(wake_mk(
        "wake-w25/obs-simple-r1-d48",
        UsurperCoupRule::SimpleCoup {
            target: 10,
            margin: 6,
        },
        1,
    ));
    cfgs.push(wake_mk(
        "wake-w25/obs-simple-r2-d48",
        UsurperCoupRule::SimpleCoup {
            target: 10,
            margin: 6,
        },
        2,
    ));
    cfgs.push(wake_mk(
        "wake-w25/obs-margin-r1-d48",
        UsurperCoupRule::ConfirmedMargin {
            margin: 4,
            turns: 2,
        },
        1,
    ));
    cfgs.push(wake_mk(
        "wake-w25/obs-margin-r2-d48",
        UsurperCoupRule::ConfirmedMargin {
            margin: 4,
            turns: 2,
        },
        2,
    ));

    // 2. SHADOW HUNT (4 cells)
    let shadow_mk = |lbl: &str,
                     deck: u8,
                     target: i16,
                     torches: u8,
                     reloc: HunterRelocation,
                     pred: ShadowPredatorMode,
                     dare: bool|
     -> SoloConfig {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            hunter_motion,
            hunger_ambush,
            strike_severity,
            torches: t,
            target_points,
            goal_entries_to_bank,
            strike_relocation,
            stalker_signature,
            predator_mode,
            dare_bonus,
            ..
        } = &mut c.archetype
        {
            *hunter_count = 1;
            *hunter_motion = HunterMotion::LoudTriggeredOneHex;
            *hunger_ambush = false;
            *strike_severity = StrikeSeverity::OneTorchBurn2Cards;
            *t = torches;
            *target_points = target;
            *goal_entries_to_bank = 2;
            *strike_relocation = reloc;
            *stalker_signature = true;
            *predator_mode = pred;
            *dare_bonus = dare;
        }
        c
    };
    cfgs.push(shadow_mk(
        "shadow-w25/gaze-dare-t10-d26-l3",
        26,
        10,
        3,
        HunterRelocation::StayPutStun1,
        ShadowPredatorMode::TheGaze,
        true,
    ));
    cfgs.push(shadow_mk(
        "shadow-w25/gaze-dare-t10-d28-l3",
        28,
        10,
        3,
        HunterRelocation::StayPutStun1,
        ShadowPredatorMode::TheGaze,
        true,
    ));
    cfgs.push(shadow_mk(
        "shadow-w25/gaze-dare-t10-d28-l2",
        28,
        10,
        2,
        HunterRelocation::StayPutStun1,
        ShadowPredatorMode::TheGaze,
        true,
    ));
    cfgs.push(shadow_mk(
        "shadow-w25/blood-prowl-t8-d26-l2",
        26,
        8,
        2,
        HunterRelocation::ClosestMinDist3,
        ShadowPredatorMode::BloodScentGoalProwl,
        false,
    ));

    // 3. THE DEVIL'S ARITHMETIC (4 cells)
    let devil_mk = |lbl: &str,
                    deck: u8,
                    split: [u8; 3],
                    overpay: OverpayPenalty,
                    law: ArithmeticContractLaw,
                    verbs: ArithmeticVerbSet|
     -> SoloConfig {
        let mut c = SoloConfig::devils_arithmetic_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        c.common.erosion = ErosionRule::WakeCollapse;
        if let SoloArchetypeConfig::DevilsArithmetic {
            sub_mode,
            tribute_split,
            overpay_penalty,
            lives,
            philosophy_mode,
            contract_law,
            verb_set,
            seal_dividend,
            ..
        } = &mut c.archetype
        {
            *sub_mode = ArithmeticSubMode::ExactTribute;
            *tribute_split = split;
            *overpay_penalty = overpay;
            *lives = 3;
            *philosophy_mode = ArithmeticPhilosophyMode::SwapWithHandKeepCount;
            *contract_law = law;
            *verb_set = verbs;
            *seal_dividend = false;
        }
        c
    };
    cfgs.push(devil_mk(
        "devil-w25/monopoly-reopen-246-d26",
        26,
        [2, 4, 6],
        OverpayPenalty::SoftReopen,
        ArithmeticContractLaw::LowestMonopoly,
        ArithmeticVerbSet::MuteAndSwapContracts,
    ));
    cfgs.push(devil_mk(
        "devil-w25/monopoly-transfer-246-d24",
        24,
        [2, 4, 6],
        OverpayPenalty::SoftReopen,
        ArithmeticContractLaw::LowestMonopoly,
        ArithmeticVerbSet::LockPowerAndTransferTribute,
    ));
    cfgs.push(devil_mk(
        "devil-w25/monopoly-reopen-345-d26",
        26,
        [3, 4, 5],
        OverpayPenalty::SoftReopen,
        ArithmeticContractLaw::LowestMonopoly,
        ArithmeticVerbSet::MuteAndSwapContracts,
    ));
    cfgs.push(devil_mk(
        "devil-w25/fine-print-transfer-246-d26",
        26,
        [2, 4, 6],
        OverpayPenalty::OneLife,
        ArithmeticContractLaw::FinePrint,
        ArithmeticVerbSet::LockPowerAndTransferTribute,
    ));

    // 4. THE OTHER YOU (4 cells — raised to `goal_quota_each = 4, lives = 3`)
    let oy_mk = |lbl: &str,
                 deck: u8,
                 tether: Option<u8>,
                 choose: bool,
                 syn: OtherYouSynergy,
                 coll: TwinCollisionRule|
     -> SoloConfig {
        let mut c = SoloConfig::other_you_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::TheOtherYou {
            tether_radius,
            max_sync_gap,
            cadence,
            goal_entries_to_bank,
            goal_quota_each,
            lives,
            choose_lead,
            synergy,
            collision_rule,
            ..
        } = &mut c.archetype
        {
            *tether_radius = tether;
            *max_sync_gap = Some(1);
            *cadence = DualCadence::Both5;
            *goal_entries_to_bank = 2;
            *goal_quota_each = 4;
            *lives = 3;
            *choose_lead = choose;
            *synergy = syn;
            *collision_rule = coll;
        }
        c
    };
    let mut oy25_ctrl = oy_mk(
        "other-w25/ctrl-q4-l3-d38",
        38,
        Some(4),
        false,
        OtherYouSynergy::None,
        TwinCollisionRule::LoseLife,
    );
    oy25_ctrl.is_control = true;
    cfgs.push(oy25_ctrl);
    cfgs.push(oy_mk(
        "other-w25/lead-inharmony-swap-q4-l3-d36",
        36,
        Some(4),
        true,
        OtherYouSynergy::InHarmony,
        TwinCollisionRule::SwapGoals,
    ));
    cfgs.push(oy_mk(
        "other-w25/lead-harmonic-orbit-q4-l3-d32",
        32,
        None,
        true,
        OtherYouSynergy::HarmonicOrbit,
        TwinCollisionRule::LoseLife,
    ));
    cfgs.push(oy_mk(
        "other-w25/lead-band-echo-q4-l3-d36",
        36,
        None,
        true,
        OtherYouSynergy::BandEcho,
        TwinCollisionRule::LoseLife,
    ));

    let labels: Vec<String> = cfgs.iter().map(|c| c.label.clone()).collect();
    for lbl in &labels {
        if let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned() {
            c.label = format!("{lbl}#dead-cc");
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "dead-charm-command-120".into(),
            });
        }
    }

    (cfgs, ablations)
}

/// Final focused Top-4 `solo-v5` neural evaluation matrix (`21` finalist + 3-rung ladder + control
/// configs, plus `21` matched `#dead-cc` ablations + `4` signature-mechanic ablations).
pub fn build_wave2_final_matrix() -> (Vec<SoloConfig>, Vec<AblationPair>) {
    let mut cfgs = Vec::with_capacity(21);
    let mut ablations = Vec::with_capacity(25);

    // 1. THE USURPER'S WAKE (5 configs: R1/R2/R2.5/R3 ladder + Wave-1 ctrl)
    let wake_mk = |lbl: &str,
                   obs: UsurperObsession,
                   coup: UsurperCoupRule,
                   rival_start: u8|
     -> SoloConfig {
        let mut c = SoloConfig::usurpers_wake_baseline();
        c.label = lbl.into();
        if let SoloArchetypeConfig::UsurpersWake {
            obsession,
            coup: cp,
            rival_starting_claims,
            ..
        } = &mut c.archetype
        {
            *obsession = obs;
            *cp = coup;
            *rival_starting_claims = rival_start;
        }
        c
    };
    let simple_coup = UsurperCoupRule::SimpleCoup {
        target: 10,
        margin: 6,
    };
    cfgs.push(wake_mk(
        "wake-final/r1-obs-simple-r0-d48",
        UsurperObsession::FixedRedirectDenyStun,
        simple_coup,
        0,
    ));
    cfgs.push(wake_mk(
        "wake-final/r2-obs-simple-r2-d48",
        UsurperObsession::FixedRedirectDenyStun,
        simple_coup,
        2,
    ));
    cfgs.push(wake_mk(
        "wake-final/r25-obs-simple-r3-d48",
        UsurperObsession::FixedRedirectDenyStun,
        simple_coup,
        3,
    ));
    cfgs.push(wake_mk(
        "wake-final/r3-obs-simple-r4-d48",
        UsurperObsession::FixedRedirectDenyStun,
        simple_coup,
        4,
    ));
    let mut wake_fin_ctrl = wake_mk(
        "wake-final/ctrl-d48",
        UsurperObsession::None,
        UsurperCoupRule::None,
        0,
    );
    wake_fin_ctrl.is_control = true;
    cfgs.push(wake_fin_ctrl);

    // 2. SHADOW HUNT (6 configs: Gaze+Dare 3-rung ladder + t9 check + BloodScentGoalProwl co-finalists)
    let shadow_mk = |lbl: &str,
                     deck: u8,
                     target: i16,
                     torches: u8,
                     reloc: HunterRelocation,
                     pred: ShadowPredatorMode,
                     dare: bool|
     -> SoloConfig {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            hunter_motion,
            hunger_ambush,
            strike_severity,
            torches: t,
            target_points,
            goal_entries_to_bank,
            strike_relocation,
            stalker_signature,
            predator_mode,
            dare_bonus,
            ..
        } = &mut c.archetype
        {
            *hunter_count = 1;
            *hunter_motion = HunterMotion::LoudTriggeredOneHex;
            *hunger_ambush = false;
            *strike_severity = StrikeSeverity::OneTorchBurn2Cards;
            *t = torches;
            *target_points = target;
            *goal_entries_to_bank = 2;
            *strike_relocation = reloc;
            *stalker_signature = true;
            *predator_mode = pred;
            *dare_bonus = dare;
        }
        c
    };
    cfgs.push(shadow_mk(
        "shadow-final/r1-gaze-dare-t8-d28-l3",
        28,
        8,
        3,
        HunterRelocation::StayPutStun1,
        ShadowPredatorMode::TheGaze,
        true,
    ));
    cfgs.push(shadow_mk(
        "shadow-final/r2-gaze-dare-t8-d26-l3",
        26,
        8,
        3,
        HunterRelocation::StayPutStun1,
        ShadowPredatorMode::TheGaze,
        true,
    ));
    cfgs.push(shadow_mk(
        "shadow-final/r25-gaze-dare-t9-d28-l3",
        28,
        9,
        3,
        HunterRelocation::StayPutStun1,
        ShadowPredatorMode::TheGaze,
        true,
    ));
    cfgs.push(shadow_mk(
        "shadow-final/r3-gaze-dare-t8-d26-l2",
        26,
        8,
        2,
        HunterRelocation::StayPutStun1,
        ShadowPredatorMode::TheGaze,
        true,
    ));
    cfgs.push(shadow_mk(
        "shadow-final/alt-blood-prowl-t8-d26-l3",
        26,
        8,
        3,
        HunterRelocation::ClosestMinDist3,
        ShadowPredatorMode::BloodScentGoalProwl,
        false,
    ));
    cfgs.push(shadow_mk(
        "shadow-final/alt-blood-prowl-t8-d26-l2",
        26,
        8,
        2,
        HunterRelocation::ClosestMinDist3,
        ShadowPredatorMode::BloodScentGoalProwl,
        false,
    ));

    // 3. THE DEVIL'S ARITHMETIC (5 configs: Monopoly+Transfer 3-rung ladder + Mute comparison + ctrl)
    let devil_mk = |lbl: &str,
                    deck: u8,
                    split: [u8; 3],
                    overpay: OverpayPenalty,
                    law: ArithmeticContractLaw,
                    verbs: ArithmeticVerbSet|
     -> SoloConfig {
        let mut c = SoloConfig::devils_arithmetic_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        c.common.erosion = ErosionRule::WakeCollapse;
        if let SoloArchetypeConfig::DevilsArithmetic {
            sub_mode,
            tribute_split,
            overpay_penalty,
            lives,
            philosophy_mode,
            contract_law,
            verb_set,
            seal_dividend,
            ..
        } = &mut c.archetype
        {
            *sub_mode = ArithmeticSubMode::ExactTribute;
            *tribute_split = split;
            *overpay_penalty = overpay;
            *lives = 3;
            *philosophy_mode = ArithmeticPhilosophyMode::SwapWithHandKeepCount;
            *contract_law = law;
            *verb_set = verbs;
            *seal_dividend = false;
        }
        c
    };
    cfgs.push(devil_mk(
        "devil-final/r1-monopoly-transfer-345-d26",
        26,
        [3, 4, 5],
        OverpayPenalty::SoftReopen,
        ArithmeticContractLaw::LowestMonopoly,
        ArithmeticVerbSet::LockPowerAndTransferTribute,
    ));
    cfgs.push(devil_mk(
        "devil-final/r2-monopoly-transfer-246-d24",
        24,
        [2, 4, 6],
        OverpayPenalty::SoftReopen,
        ArithmeticContractLaw::LowestMonopoly,
        ArithmeticVerbSet::LockPowerAndTransferTribute,
    ));
    cfgs.push(devil_mk(
        "devil-final/r3-monopoly-transfer-246-d22",
        22,
        [2, 4, 6],
        OverpayPenalty::SoftReopen,
        ArithmeticContractLaw::LowestMonopoly,
        ArithmeticVerbSet::LockPowerAndTransferTribute,
    ));
    cfgs.push(devil_mk(
        "devil-final/alt-monopoly-mute-246-d24",
        24,
        [2, 4, 6],
        OverpayPenalty::SoftReopen,
        ArithmeticContractLaw::LowestMonopoly,
        ArithmeticVerbSet::MuteAndSwapContracts,
    ));
    let mut devil_fin_ctrl = devil_mk(
        "devil-final/ctrl-345-d24",
        24,
        [3, 4, 5],
        OverpayPenalty::OneLife,
        ArithmeticContractLaw::Standard,
        ArithmeticVerbSet::LegacySwapAndSplit,
    );
    devil_fin_ctrl.is_control = true;
    cfgs.push(devil_fin_ctrl);

    // 4. THE OTHER YOU (5 configs: HarmonicOrbit 3-rung ladder + BandEcho + InHarmony+Swap)
    let oy_mk = |lbl: &str,
                 deck: u8,
                 lives: u8,
                 tether: Option<u8>,
                 choose: bool,
                 syn: OtherYouSynergy,
                 coll: TwinCollisionRule|
     -> SoloConfig {
        let mut c = SoloConfig::other_you_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::TheOtherYou {
            tether_radius,
            max_sync_gap,
            cadence,
            goal_entries_to_bank,
            goal_quota_each,
            lives: lv,
            choose_lead,
            synergy,
            collision_rule,
            ..
        } = &mut c.archetype
        {
            *tether_radius = tether;
            *max_sync_gap = Some(1);
            *cadence = DualCadence::Both5;
            *goal_entries_to_bank = 2;
            *goal_quota_each = 4;
            *lv = lives;
            *choose_lead = choose;
            *synergy = syn;
            *collision_rule = coll;
        }
        c
    };
    cfgs.push(oy_mk(
        "other-final/r1-harmonic-orbit-q4-l4-d34",
        34,
        4,
        None,
        true,
        OtherYouSynergy::HarmonicOrbit,
        TwinCollisionRule::LoseLife,
    ));
    cfgs.push(oy_mk(
        "other-final/r2-harmonic-orbit-q4-l3-d32",
        32,
        3,
        None,
        true,
        OtherYouSynergy::HarmonicOrbit,
        TwinCollisionRule::LoseLife,
    ));
    cfgs.push(oy_mk(
        "other-final/r3-harmonic-orbit-q4-l2-d30",
        30,
        2,
        None,
        true,
        OtherYouSynergy::HarmonicOrbit,
        TwinCollisionRule::LoseLife,
    ));
    cfgs.push(oy_mk(
        "other-final/alt-band-echo-q4-l3-d36",
        36,
        3,
        None,
        true,
        OtherYouSynergy::BandEcho,
        TwinCollisionRule::LoseLife,
    ));
    cfgs.push(oy_mk(
        "other-final/alt-inharmony-swap-q4-l3-d36",
        36,
        3,
        Some(4),
        true,
        OtherYouSynergy::InHarmony,
        TwinCollisionRule::SwapGoals,
    ));

    // Matched 120-card CRN `#dead-cc` ablation on EVERY finalist config
    let labels: Vec<String> = cfgs.iter().map(|c| c.label.clone()).collect();
    for lbl in &labels {
        if let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned() {
            c.label = format!("{lbl}#dead-cc");
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "dead-charm-command-120".into(),
            });
        }
    }

    // 4 Signature-Mechanic CRN ablations on the 4 Rung-2 Champions
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "wake-final/r2-obs-simple-r2-d48")
        .cloned()
    {
        c.label = "wake-final/r2-obs-simple-r2-d48#no-obsession".into();
        c.is_control = true;
        if let SoloArchetypeConfig::UsurpersWake { obsession, .. } = &mut c.archetype {
            *obsession = UsurperObsession::None;
        }
        ablations.push(AblationPair {
            base_label: "wake-final/r2-obs-simple-r2-d48".into(),
            ablated: c,
            kind: "no-obsession".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "shadow-final/r2-gaze-dare-t8-d26-l3")
        .cloned()
    {
        c.label = "shadow-final/r2-gaze-dare-t8-d26-l3#no-gaze-dare".into();
        c.is_control = true;
        if let SoloArchetypeConfig::ShadowHunt {
            predator_mode,
            dare_bonus,
            ..
        } = &mut c.archetype
        {
            *predator_mode = ShadowPredatorMode::Classic;
            *dare_bonus = false;
        }
        ablations.push(AblationPair {
            base_label: "shadow-final/r2-gaze-dare-t8-d26-l3".into(),
            ablated: c,
            kind: "no-gaze-dare".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "devil-final/r2-monopoly-transfer-246-d24")
        .cloned()
    {
        c.label = "devil-final/r2-monopoly-transfer-246-d24#no-monopoly".into();
        c.is_control = true;
        if let SoloArchetypeConfig::DevilsArithmetic {
            contract_law,
            overpay_penalty,
            ..
        } = &mut c.archetype
        {
            *contract_law = ArithmeticContractLaw::Standard;
            *overpay_penalty = OverpayPenalty::OneLife;
        }
        ablations.push(AblationPair {
            base_label: "devil-final/r2-monopoly-transfer-246-d24".into(),
            ablated: c,
            kind: "no-monopoly-reopen".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "other-final/r2-harmonic-orbit-q4-l3-d32")
        .cloned()
    {
        c.label = "other-final/r2-harmonic-orbit-q4-l3-d32#no-harmonic-orbit".into();
        c.is_control = true;
        if let SoloArchetypeConfig::TheOtherYou {
            choose_lead,
            synergy,
            ..
        } = &mut c.archetype
        {
            *choose_lead = false;
            *synergy = OtherYouSynergy::None;
        }
        ablations.push(AblationPair {
            base_label: "other-final/r2-harmonic-orbit-q4-l3-d32".into(),
            ablated: c,
            kind: "no-harmonic-orbit".into(),
        });
    }

    (cfgs, ablations)
}

/// Wave-3 28-cell orthogonal Cosmo CRN screening matrix (`--matrix wave3`) covering ALL FOUR
/// Wave-3 avenues (plus the *Auditor's Spotlight* unification bet) and 28 matched 120-card CRN
/// `#dead-cc` ablations:
/// - **Avenue 1 (8 cells):** On-Maze Rival + 3 Open Contracts (`Usurper's Court` & `Auditor's Spotlight`).
/// - **Avenue 2 (6 cells):** Open-Goal `Shadow Hunt` (`2` & `3` Open Goals, Stalker Bounty, Cozy Rung 1).
/// - **Avenue 3 (8 cells):** Constructive `The Grand Tour` (`PatronTour` — intact-maze Patron Sightlines).
/// - **Avenue 4 (6 cells):** `Harmonic Orbit` Polish (naked `nogap`, `SwapGoals`, `Spent/Reunion`, `Mentor`, `Lead5/Shadow3`).
pub fn build_wave3_matrix() -> (Vec<SoloConfig>, Vec<AblationPair>) {
    let mut cfgs = Vec::with_capacity(28);
    let mut ablations = Vec::with_capacity(28);

    // ---- Avenue 1: On-Maze Rival + 3 Open Contracts (8 cells) ----
    // Cell 1: Wave-2 off-board control (`r3-obs-simple-r4-d48`, bit-for-bit parity!)
    let mut rival_ctrl = SoloConfig::usurpers_wake_baseline();
    rival_ctrl.label = "w3-rival/ctrl-offboard-r4-d48".into();
    rival_ctrl.is_control = true;
    if let SoloArchetypeConfig::UsurpersWake {
        obsession,
        coup,
        rival_starting_claims,
        ..
    } = &mut rival_ctrl.archetype
    {
        *obsession = UsurperObsession::FixedRedirectDenyStun;
        *coup = UsurperCoupRule::SimpleCoup {
            target: 10,
            margin: 6,
        };
        *rival_starting_claims = 4;
    }
    cfgs.push(rival_ctrl);

    let on_maze_mk = |lbl: &str,
                      board_mode: RivalBoardMode,
                      erosion: ErosionRule,
                      spotlight: bool,
                      win_t: u8,
                      riv_t: u8,
                      deck: u8|
     -> SoloConfig {
        let mut c = SoloConfig::usurpers_wake_baseline();
        c.label = lbl.into();
        c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
        c.common.erosion = erosion;
        c.common.restless_labyrinth = true;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        if let SoloArchetypeConfig::UsurpersWake {
            market_width,
            claim_cap_per_turn,
            obsession,
            coup,
            rival_starting_claims,
            rival_board_mode,
            auditor_spotlight,
            win_race_target,
            rival_race_target,
            ..
        } = &mut c.archetype
        {
            *market_width = 3;
            *claim_cap_per_turn = Some(1);
            *obsession = UsurperObsession::FixedRedirectDenyStun;
            *coup = UsurperCoupRule::None;
            *rival_starting_claims = 0;
            *rival_board_mode = board_mode;
            *auditor_spotlight = spotlight;
            *win_race_target = Some(win_t);
            *rival_race_target = Some(riv_t);
        }
        c
    };
    cfgs.push(on_maze_mk(
        "w3-rival/seek-wake-t8-d36",
        RivalBoardMode::HexArrowSeek,
        ErosionRule::WakeCollapse,
        false,
        8,
        8,
        36,
    ));
    cfgs.push(on_maze_mk(
        "w3-rival/seek-intact-t8-d36",
        RivalBoardMode::HexArrowSeek,
        ErosionRule::None,
        false,
        8,
        8,
        36,
    ));
    cfgs.push(on_maze_mk(
        "w3-rival/clockwork-wake-t8-d36",
        RivalBoardMode::ClockworkStep,
        ErosionRule::WakeCollapse,
        false,
        8,
        8,
        36,
    ));
    cfgs.push(on_maze_mk(
        "w3-rival/clockwork-intact-t8-d36",
        RivalBoardMode::ClockworkStep,
        ErosionRule::None,
        false,
        8,
        8,
        36,
    ));
    cfgs.push(on_maze_mk(
        "w3-rival/spotlight-intact-t10-d36",
        RivalBoardMode::HexArrowSeek,
        ErosionRule::None,
        true,
        10,
        8,
        36,
    ));
    cfgs.push(on_maze_mk(
        "w3-rival/spotlight-wake-t10-d36",
        RivalBoardMode::HexArrowSeek,
        ErosionRule::WakeCollapse,
        true,
        10,
        8,
        36,
    ));
    cfgs.push(on_maze_mk(
        "w3-rival/spotlight-cozy-t8-d36",
        RivalBoardMode::HexArrowSeek,
        ErosionRule::None,
        true,
        8,
        8,
        36,
    ));

    // ---- Avenue 2: Open-Goal Shadow Hunt + Cozy Rung 1 (6 cells) ----
    let sh3_mk = |lbl: &str,
                  open_goals: u8,
                  target: i16,
                  deck: u8,
                  torches: u8,
                  severity: StrikeSeverity,
                  bounty: StalkerBountyMode,
                  is_ctrl: bool|
     -> SoloConfig {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = lbl.into();
        c.is_control = is_ctrl;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            hunter_motion,
            hunger_ambush,
            strike_severity,
            torches: t,
            target_points,
            goal_entries_to_bank,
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
            *hunger_ambush = false;
            *strike_severity = severity;
            *t = torches;
            *target_points = target;
            *goal_entries_to_bank = 2;
            *strike_relocation = HunterRelocation::StayPutStun1;
            *stalker_signature = true;
            *predator_mode = ShadowPredatorMode::TheGaze;
            *dare_bonus = true;
            *open_goal_count = open_goals;
            *stalker_bounty = bounty;
        }
        c
    };
    // Cell 9: Wave-2 `#1` control (`r25-gaze-dare-t9-d28-l3`, bit-for-bit parity!)
    cfgs.push(sh3_mk(
        "w3-shadow/ctrl-1goal-t9-d28-l3",
        1,
        9,
        28,
        3,
        StrikeSeverity::OneTorchBurn2Cards,
        StalkerBountyMode::None,
        true,
    ));
    cfgs.push(sh3_mk(
        "w3-shadow/open2-t10-d28-l3",
        2,
        10,
        28,
        3,
        StrikeSeverity::OneTorchBurn1Card,
        StalkerBountyMode::None,
        false,
    ));
    cfgs.push(sh3_mk(
        "w3-shadow/open2-bounty-dare-t10-d28-l3",
        2,
        10,
        28,
        3,
        StrikeSeverity::OneTorchBurn1Card,
        StalkerBountyMode::DareOnly,
        false,
    ));
    cfgs.push(sh3_mk(
        "w3-shadow/open2-bounty-any-t10-d28-l3",
        2,
        10,
        28,
        3,
        StrikeSeverity::OneTorchBurn1Card,
        StalkerBountyMode::AnyBank,
        false,
    ));
    cfgs.push(sh3_mk(
        "w3-shadow/open3-t11-d28-l3",
        3,
        11,
        28,
        3,
        StrikeSeverity::OneTorchBurn1Card,
        StalkerBountyMode::None,
        false,
    ));
    cfgs.push(sh3_mk(
        "w3-shadow/cozy-r1-open2-t9-d32-l4",
        2,
        9,
        32,
        4,
        StrikeSeverity::OneTorchOnly,
        StalkerBountyMode::None,
        false,
    ));

    // ---- Avenue 3: Constructive The Grand Tour — Patron Sightlines (8 cells) ----
    let patron_mk = |lbl: &str,
                     open_n: u8,
                     target: i16,
                     deck: u8,
                     motion: PatronMotion,
                     scoring: PatronScoring,
                     taste: bool|
     -> SoloConfig {
        let mut c = SoloConfig::patron_tour_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        c.common.erosion = ErosionRule::None;
        if let SoloArchetypeConfig::PatronTour {
            open_commissions,
            target_points,
            motion: m,
            scoring: sc,
            taste_persona,
            ..
        } = &mut c.archetype
        {
            *open_commissions = open_n;
            *target_points = target;
            *m = motion;
            *sc = scoring;
            *taste_persona = taste;
        }
        c
    };
    cfgs.push(patron_mk(
        "w3-patron/sweep60-3open-t11-d34",
        3,
        11,
        34,
        PatronMotion::Rotate60Cw,
        PatronScoring::StrictSightline,
        false,
    ));
    cfgs.push(patron_mk(
        "w3-patron/sweep60-3open-t13-d36",
        3,
        13,
        36,
        PatronMotion::Rotate60Cw,
        PatronScoring::StrictSightline,
        false,
    ));
    cfgs.push(patron_mk(
        "w3-patron/sweep60-taste-t12-d34",
        3,
        12,
        34,
        PatronMotion::Rotate60Cw,
        PatronScoring::StrictSightline,
        true,
    ));
    cfgs.push(patron_mk(
        "w3-patron/sweep60-duallens-t13-d34",
        3,
        13,
        34,
        PatronMotion::Rotate60Cw,
        PatronScoring::DualLens,
        false,
    ));
    cfgs.push(patron_mk(
        "w3-patron/turnaway-3open-t11-d34",
        3,
        11,
        34,
        PatronMotion::TurnAwayOnScore,
        PatronScoring::StrictSightline,
        false,
    ));
    cfgs.push(patron_mk(
        "w3-patron/turnaway-2open-t9-d34",
        2,
        9,
        34,
        PatronMotion::TurnAwayOnScore,
        PatronScoring::StrictSightline,
        false,
    ));
    cfgs.push(patron_mk(
        "w3-patron/wander-3open-t11-d34",
        3,
        11,
        34,
        PatronMotion::WanderingCelebrity,
        PatronScoring::StrictSightline,
        false,
    ));
    cfgs.push(patron_mk(
        "w3-patron/wander-taste-t12-d34",
        3,
        12,
        34,
        PatronMotion::WanderingCelebrity,
        PatronScoring::StrictSightline,
        true,
    ));

    // ---- Avenue 4: Harmonic Orbit Polish (6 cells) ----
    let orbit_mk = |lbl: &str,
                    sync_gap: Option<u8>,
                    coll: TwinCollisionRule,
                    follow: u8,
                    mentor: bool,
                    spent: bool,
                    is_ctrl: bool|
     -> SoloConfig {
        let mut c = SoloConfig::other_you_baseline();
        c.label = lbl.into();
        c.is_control = is_ctrl;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::TheOtherYou {
            tether_radius,
            max_sync_gap,
            cadence,
            goal_entries_to_bank,
            goal_quota_each,
            lives,
            choose_lead,
            synergy,
            collision_rule,
            follow_steps,
            mentor_persona,
            spent_reunion,
            ..
        } = &mut c.archetype
        {
            *tether_radius = None;
            *max_sync_gap = sync_gap;
            *cadence = DualCadence::Both5;
            *goal_entries_to_bank = 2;
            *goal_quota_each = 4;
            *lives = 2;
            *choose_lead = true;
            *synergy = OtherYouSynergy::HarmonicOrbit;
            *collision_rule = coll;
            *follow_steps = follow;
            *mentor_persona = mentor;
            *spent_reunion = spent;
        }
        c
    };
    // Cell 23: Wave-2 control (`r3-harmonic-orbit-q4-l2-d30`, bit-for-bit parity!)
    cfgs.push(orbit_mk(
        "w3-orbit/ctrl-gap1-l2-d30",
        Some(1),
        TwinCollisionRule::LoseLife,
        5,
        false,
        false,
        true,
    ));
    cfgs.push(orbit_mk(
        "w3-orbit/nogap-l2-d30",
        None,
        TwinCollisionRule::LoseLife,
        5,
        false,
        false,
        false,
    ));
    cfgs.push(orbit_mk(
        "w3-orbit/nogap-swap-d30",
        None,
        TwinCollisionRule::SwapGoals,
        5,
        false,
        false,
        false,
    ));
    cfgs.push(orbit_mk(
        "w3-orbit/spent-reunion-d30",
        None,
        TwinCollisionRule::LoseLife,
        5,
        false,
        true,
        false,
    ));
    cfgs.push(orbit_mk(
        "w3-orbit/nogap-mentor-d30",
        None,
        TwinCollisionRule::LoseLife,
        5,
        true,
        false,
        false,
    ));
    cfgs.push(orbit_mk(
        "w3-orbit/nogap-lead5-shadow3-d30",
        None,
        TwinCollisionRule::LoseLife,
        3,
        false,
        false,
        false,
    ));

    // Matched 120-card CRN `#dead-cc` ablation on EVERY Wave-3 cell!
    let labels: Vec<String> = cfgs.iter().map(|c| c.label.clone()).collect();
    for lbl in &labels {
        if let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned() {
            c.label = format!("{lbl}#dead-cc");
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "dead-charm-command-120".into(),
            });
        }
    }

    (cfgs, ablations)
}

/// Wave-3.5 20-cell calibration & zero-BFS table-cleanliness matrix (`--matrix wave35`) +
/// 20 matched 120-card CRN `#dead-cc` ablations:
/// - **Avenue 1 (6 cells):** Zero-BFS Fast *Auditor's Spotlight* (`ClockworkAdvance` Intact & Wake + `HexArrowSeekFast` control).
/// - **Avenue 2 (5 cells):** Unified Zero-Burn *Open-Goal Shadow Hunt* (`OneTorchOnly` across ALL 3 rungs + `DareOnly` Bounty).
/// - **Avenue 3 (6 cells):** Anti-Stall & Retuned *The Grand Tour* (`restless_burn_cards = 2`, `taste_bonus_pts = 1|2`, `WanderingCelebrity` 3-rung ladder).
/// - **Avenue 4 (3 cells):** Pure-Geometry `Lead-5 / Shadow-3` vs tightened `Mentor` *Harmonic Orbit* Pareto resolution.
pub fn build_wave35_matrix() -> (Vec<SoloConfig>, Vec<AblationPair>) {
    let mut cfgs = Vec::with_capacity(20);
    let mut ablations = Vec::with_capacity(20);

    // ---- Avenue 1: Zero-BFS Fast Auditor's Spotlight (6 cells) ----
    let spot_mk = |lbl: &str,
                   board_mode: RivalBoardMode,
                   erosion: ErosionRule,
                   win_t: u8,
                   riv_t: u8,
                   deck: u8,
                   is_ctrl: bool|
     -> SoloConfig {
        let mut c = SoloConfig::usurpers_wake_baseline();
        c.label = lbl.into();
        c.is_control = is_ctrl;
        c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
        c.common.erosion = erosion;
        c.common.restless_labyrinth = true;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        if let SoloArchetypeConfig::UsurpersWake {
            market_width,
            claim_cap_per_turn,
            obsession,
            coup,
            rival_starting_claims,
            rival_board_mode,
            auditor_spotlight,
            win_race_target,
            rival_race_target,
            ..
        } = &mut c.archetype
        {
            *market_width = 3;
            *claim_cap_per_turn = Some(1);
            *obsession = UsurperObsession::FixedRedirectDenyStun;
            *coup = UsurperCoupRule::None;
            *rival_starting_claims = 0;
            *rival_board_mode = board_mode;
            *auditor_spotlight = true;
            *win_race_target = Some(win_t);
            *rival_race_target = Some(riv_t);
        }
        c
    };
    cfgs.push(spot_mk(
        "w35-rival/spotlight-cw-intact-t12-r6-d28",
        RivalBoardMode::ClockworkAdvance,
        ErosionRule::None,
        12,
        6,
        28,
        false,
    ));
    cfgs.push(spot_mk(
        "w35-rival/spotlight-cw-intact-t12-r5-d28",
        RivalBoardMode::ClockworkAdvance,
        ErosionRule::None,
        12,
        5,
        28,
        false,
    ));
    cfgs.push(spot_mk(
        "w35-rival/spotlight-cw-wake-t11-r6-d28",
        RivalBoardMode::ClockworkAdvance,
        ErosionRule::WakeCollapse,
        11,
        6,
        28,
        false,
    ));
    cfgs.push(spot_mk(
        "w35-rival/spotlight-cw-wake-t11-r5-d28",
        RivalBoardMode::ClockworkAdvance,
        ErosionRule::WakeCollapse,
        11,
        5,
        28,
        false,
    ));
    cfgs.push(spot_mk(
        "w35-rival/spotlight-cw-wake-t12-r5-d26",
        RivalBoardMode::ClockworkAdvance,
        ErosionRule::WakeCollapse,
        12,
        5,
        26,
        false,
    ));
    cfgs.push(spot_mk(
        "w35-rival/spotlight-seekfast-wake-t11-r5-d28",
        RivalBoardMode::HexArrowSeekFast,
        ErosionRule::WakeCollapse,
        11,
        5,
        28,
        true,
    ));

    // ---- Avenue 2: Unified Zero-Burn Open-Goal Shadow Hunt (5 cells) ----
    let sh35_mk = |lbl: &str,
                   open_goals: u8,
                   target: i16,
                   deck: u8,
                   torches: u8,
                   bounty: StalkerBountyMode,
                   is_ctrl: bool|
     -> SoloConfig {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = lbl.into();
        c.is_control = is_ctrl;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            hunter_motion,
            hunger_ambush,
            strike_severity,
            torches: t,
            target_points,
            goal_entries_to_bank,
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
            *hunger_ambush = false;
            *strike_severity = StrikeSeverity::OneTorchOnly;
            *t = torches;
            *target_points = target;
            *goal_entries_to_bank = 2;
            *strike_relocation = HunterRelocation::StayPutStun1;
            *stalker_signature = true;
            *predator_mode = ShadowPredatorMode::TheGaze;
            *dare_bonus = true;
            *open_goal_count = open_goals;
            *stalker_bounty = bounty;
        }
        c
    };
    cfgs.push(sh35_mk(
        "w35-shadow/open3-noburn-bounty-r1-t11-d30-l4",
        3,
        11,
        30,
        4,
        StalkerBountyMode::DareOnly,
        false,
    ));
    cfgs.push(sh35_mk(
        "w35-shadow/open3-noburn-t11-d28-l3",
        3,
        11,
        28,
        3,
        StalkerBountyMode::None,
        true,
    ));
    cfgs.push(sh35_mk(
        "w35-shadow/open3-noburn-bounty-r2-t12-d28-l3",
        3,
        12,
        28,
        3,
        StalkerBountyMode::DareOnly,
        false,
    ));
    cfgs.push(sh35_mk(
        "w35-shadow/open2-noburn-bounty-t12-d28-l3",
        2,
        12,
        28,
        3,
        StalkerBountyMode::DareOnly,
        false,
    ));
    cfgs.push(sh35_mk(
        "w35-shadow/open3-noburn-bounty-r3-t12-d26-l2",
        3,
        12,
        26,
        2,
        StalkerBountyMode::DareOnly,
        false,
    ));

    // ---- Avenue 3: Anti-Stall & Retuned The Grand Tour (6 cells) ----
    let pt35_mk = |lbl: &str,
                   motion: PatronMotion,
                   target: i16,
                   deck: u8,
                   taste_bonus: u8,
                   burn_cards: u8|
     -> SoloConfig {
        let mut c = SoloConfig::patron_tour_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        c.common.erosion = ErosionRule::None;
        if let SoloArchetypeConfig::PatronTour {
            open_commissions,
            target_points,
            motion: m,
            scoring,
            taste_persona,
            taste_bonus_pts,
            restless_burn_cards,
            ..
        } = &mut c.archetype
        {
            *open_commissions = 3;
            *target_points = target;
            *m = motion;
            *scoring = PatronScoring::StrictSightline;
            *taste_persona = true;
            *taste_bonus_pts = taste_bonus;
            *restless_burn_cards = burn_cards;
        }
        c
    };
    cfgs.push(pt35_mk(
        "w35-patron/sweep60-taste1-burn2-t12-d34",
        PatronMotion::Rotate60Cw,
        12,
        34,
        1,
        2,
    ));
    cfgs.push(pt35_mk(
        "w35-patron/sweep60-taste2-burn2-t13-d34",
        PatronMotion::Rotate60Cw,
        13,
        34,
        2,
        2,
    ));
    cfgs.push(pt35_mk(
        "w35-patron/wander-r1-taste1-t12-d32",
        PatronMotion::WanderingCelebrity,
        12,
        32,
        1,
        2,
    ));
    cfgs.push(pt35_mk(
        "w35-patron/wander-r2-taste1-t14-d30",
        PatronMotion::WanderingCelebrity,
        14,
        30,
        1,
        2,
    ));
    cfgs.push(pt35_mk(
        "w35-patron/wander-r3-taste1-t16-d30",
        PatronMotion::WanderingCelebrity,
        16,
        30,
        1,
        2,
    ));
    cfgs.push(pt35_mk(
        "w35-patron/wander-taste2-t15-d30",
        PatronMotion::WanderingCelebrity,
        15,
        30,
        2,
        2,
    ));

    // ---- Avenue 4: Harmonic Orbit Pure-Geometry vs Mentor Resolution (3 cells) ----
    let oy35_mk = |lbl: &str,
                   sync_gap: Option<u8>,
                   follow: u8,
                   mentor: bool,
                   lives: u8,
                   deck: u8|
     -> SoloConfig {
        let mut c = SoloConfig::other_you_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::TheOtherYou {
            tether_radius,
            max_sync_gap,
            cadence,
            goal_entries_to_bank,
            goal_quota_each,
            lives: lv,
            choose_lead,
            synergy,
            collision_rule,
            follow_steps,
            mentor_persona,
            spent_reunion,
            ..
        } = &mut c.archetype
        {
            *tether_radius = None;
            *max_sync_gap = sync_gap;
            *cadence = DualCadence::Both5;
            *goal_entries_to_bank = 2;
            *goal_quota_each = 4;
            *lv = lives;
            *choose_lead = true;
            *synergy = OtherYouSynergy::HarmonicOrbit;
            *collision_rule = TwinCollisionRule::LoseLife;
            *follow_steps = follow;
            *mentor_persona = mentor;
            *spent_reunion = false;
        }
        c
    };
    cfgs.push(oy35_mk(
        "w35-orbit/nogap-lead5-shadow3-d30",
        None,
        3,
        false,
        2,
        30,
    ));
    cfgs.push(oy35_mk(
        "w35-orbit/gap1-lead5-shadow3-d32",
        Some(1),
        3,
        false,
        3,
        32,
    ));
    cfgs.push(oy35_mk(
        "w35-orbit/nogap-mentor-d28",
        None,
        5,
        true,
        2,
        28,
    ));

    // Matched 120-card CRN `#dead-cc` ablation on EVERY Wave-3.5 cell!
    let labels: Vec<String> = cfgs.iter().map(|c| c.label.clone()).collect();
    for lbl in &labels {
        if let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned() {
            c.label = format!("{lbl}#dead-cc");
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "dead-charm-command-120".into(),
            });
        }
    }

    (cfgs, ablations)
}

/// Final converged 4-mode verbatim-pawn `solo-v6` neural evaluation matrix (`--matrix wave35-final`):
/// `18` finalist/ladder/control configs + `18` matched 120-card `#dead-cc` ablations + `4` signature
/// ablations (`#no-gaze-dare`, `#no-obsession`, `#no-taste`, `#no-mentor`) = `40` configs!
pub fn build_wave35_final_matrix() -> (Vec<SoloConfig>, Vec<AblationPair>) {
    let mut cfgs = Vec::with_capacity(18);
    let mut ablations = Vec::with_capacity(22);

    // 1. SHADOW HUNT — Unified Zero-Burn Open-3 Ladder (4 configs, NO Stalker Bounty!)
    let sh_mk = |lbl: &str, target: i16, deck: u8, torches: u8| -> SoloConfig {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            hunter_motion,
            hunger_ambush,
            strike_severity,
            torches: t,
            target_points,
            goal_entries_to_bank,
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
            *hunger_ambush = false;
            *strike_severity = StrikeSeverity::OneTorchOnly;
            *t = torches;
            *target_points = target;
            *goal_entries_to_bank = 2;
            *strike_relocation = HunterRelocation::StayPutStun1;
            *stalker_signature = true;
            *predator_mode = ShadowPredatorMode::TheGaze;
            *dare_bonus = true;
            *open_goal_count = 3;
            *stalker_bounty = StalkerBountyMode::None;
        }
        c
    };
    cfgs.push(sh_mk("v6-shadow/r1-open3-noburn-t11-d30-l4", 11, 30, 4));
    cfgs.push(sh_mk("v6-shadow/r2-open3-noburn-t11-d28-l3", 11, 28, 3));
    cfgs.push(sh_mk("v6-shadow/r2-open3-noburn-t12-d28-l3", 12, 28, 3));
    cfgs.push(sh_mk("v6-shadow/r3-open3-noburn-t12-d26-l2", 12, 26, 2));

    // 2. AUDITOR'S SPOTLIGHT & WAKE — Zero-BFS Intact + Zero-BFS Wake + Off-Board Control (5 configs)
    let spot_mk = |lbl: &str, erosion: ErosionRule, win_t: u8, riv_t: u8, deck: u8| -> SoloConfig {
        let mut c = SoloConfig::usurpers_wake_baseline();
        c.label = lbl.into();
        c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
        c.common.erosion = erosion;
        c.common.restless_labyrinth = true;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        if let SoloArchetypeConfig::UsurpersWake {
            market_width,
            claim_cap_per_turn,
            obsession,
            coup,
            rival_starting_claims,
            rival_board_mode,
            auditor_spotlight,
            win_race_target,
            rival_race_target,
            ..
        } = &mut c.archetype
        {
            *market_width = 3;
            *claim_cap_per_turn = Some(1);
            *obsession = UsurperObsession::FixedRedirectDenyStun;
            *coup = UsurperCoupRule::None;
            *rival_starting_claims = 0;
            *rival_board_mode = RivalBoardMode::ClockworkAdvance;
            *auditor_spotlight = true;
            *win_race_target = Some(win_t);
            *rival_race_target = Some(riv_t);
        }
        c
    };
    cfgs.push(spot_mk("v6-rival/intact-r1-cw-t11-r6-d30", ErosionRule::None, 11, 6, 30));
    cfgs.push(spot_mk("v6-rival/intact-r2-cw-t12-r6-d28", ErosionRule::None, 12, 6, 28));
    cfgs.push(spot_mk("v6-rival/wake-r2-cw-t11-r6-d28", ErosionRule::WakeCollapse, 11, 6, 28));
    cfgs.push(spot_mk("v6-rival/wake-r3-cw-t11-r5-d28", ErosionRule::WakeCollapse, 11, 5, 28));
    let mut offboard_ctrl = SoloConfig::usurpers_wake_baseline();
    offboard_ctrl.label = "v6-rival/ctrl-offboard-r4-d48".into();
    offboard_ctrl.is_control = true;
    if let SoloArchetypeConfig::UsurpersWake {
        obsession,
        coup,
        rival_starting_claims,
        ..
    } = &mut offboard_ctrl.archetype
    {
        *obsession = UsurperObsession::FixedRedirectDenyStun;
        *coup = UsurperCoupRule::SimpleCoup {
            target: 10,
            margin: 6,
        };
        *rival_starting_claims = 4;
    }
    cfgs.push(offboard_ctrl);

    // 3. THE GRAND TOUR — WanderingCelebrity 3-Rung Ladder + Co-Finalists (5 configs)
    let pt_mk = |lbl: &str, motion: PatronMotion, target: i16, deck: u8, taste_bonus: u8| -> SoloConfig {
        let mut c = SoloConfig::patron_tour_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        c.common.erosion = ErosionRule::None;
        if let SoloArchetypeConfig::PatronTour {
            open_commissions,
            target_points,
            motion: m,
            scoring,
            taste_persona,
            taste_bonus_pts,
            restless_burn_cards,
            ..
        } = &mut c.archetype
        {
            *open_commissions = 3;
            *target_points = target;
            *m = motion;
            *scoring = PatronScoring::StrictSightline;
            *taste_persona = true;
            *taste_bonus_pts = taste_bonus;
            *restless_burn_cards = 2;
        }
        c
    };
    cfgs.push(pt_mk("v6-patron/r1-wander-taste2-t13-d32", PatronMotion::WanderingCelebrity, 13, 32, 2));
    cfgs.push(pt_mk("v6-patron/r2-wander-taste2-t15-d30", PatronMotion::WanderingCelebrity, 15, 30, 2));
    cfgs.push(pt_mk("v6-patron/r3-wander-taste2-t17-d30", PatronMotion::WanderingCelebrity, 17, 30, 2));
    cfgs.push(pt_mk("v6-patron/alt-wander-taste1-t14-d30", PatronMotion::WanderingCelebrity, 14, 30, 1));
    cfgs.push(pt_mk("v6-patron/alt-sweep60-taste1-t12-d34", PatronMotion::Rotate60Cw, 12, 34, 1));

    // 4. HARMONIC ORBIT — Mentor Ladder + Pure-Geometry Lead-5/Shadow-3 + W2 Gap-1 Control (4 configs)
    let oy_mk = |lbl: &str, sync_gap: Option<u8>, follow: u8, mentor: bool, lives: u8, deck: u8, ctrl: bool| -> SoloConfig {
        let mut c = SoloConfig::other_you_baseline();
        c.label = lbl.into();
        c.is_control = ctrl;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::TheOtherYou {
            tether_radius,
            max_sync_gap,
            cadence,
            goal_entries_to_bank,
            goal_quota_each,
            lives: lv,
            choose_lead,
            synergy,
            collision_rule,
            follow_steps,
            mentor_persona,
            spent_reunion,
            ..
        } = &mut c.archetype
        {
            *tether_radius = None;
            *max_sync_gap = sync_gap;
            *cadence = DualCadence::Both5;
            *goal_entries_to_bank = 2;
            *goal_quota_each = 4;
            *lv = lives;
            *choose_lead = true;
            *synergy = OtherYouSynergy::HarmonicOrbit;
            *collision_rule = TwinCollisionRule::LoseLife;
            *follow_steps = follow;
            *mentor_persona = mentor;
            *spent_reunion = false;
        }
        c
    };
    cfgs.push(oy_mk("v6-orbit/r2-nogap-mentor-d30-l3", None, 5, true, 3, 30, false));
    cfgs.push(oy_mk("v6-orbit/r3-nogap-mentor-d28-l2", None, 5, true, 2, 28, false));
    cfgs.push(oy_mk("v6-orbit/r3-nogap-lead5-shadow3-d30", None, 3, false, 2, 30, false));
    cfgs.push(oy_mk("v6-orbit/ctrl-w2-gap1-d30-l2", Some(1), 5, false, 2, 30, true));

    // Matched 120-card CRN `#dead-cc` ablation on EVERY finalist config
    let labels: Vec<String> = cfgs.iter().map(|c| c.label.clone()).collect();
    for lbl in &labels {
        if let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned() {
            c.label = format!("{lbl}#dead-cc");
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "dead-charm-command-120".into(),
            });
        }
    }

    // 4 Signature-Mechanic CRN ablations across the 4 Champions!
    if let Some(mut c) = cfgs.iter().find(|x| x.label == "v6-shadow/r2-open3-noburn-t12-d28-l3").cloned() {
        c.label = "v6-shadow/r2-open3-noburn-t12-d28-l3#no-gaze-dare".into();
        c.is_control = true;
        if let SoloArchetypeConfig::ShadowHunt { predator_mode, dare_bonus, .. } = &mut c.archetype {
            *predator_mode = ShadowPredatorMode::Classic;
            *dare_bonus = false;
        }
        ablations.push(AblationPair {
            base_label: "v6-shadow/r2-open3-noburn-t12-d28-l3".into(),
            ablated: c,
            kind: "no-gaze-dare".into(),
        });
    }
    if let Some(mut c) = cfgs.iter().find(|x| x.label == "v6-rival/wake-r2-cw-t11-r6-d28").cloned() {
        c.label = "v6-rival/wake-r2-cw-t11-r6-d28#no-obsession".into();
        c.is_control = true;
        if let SoloArchetypeConfig::UsurpersWake { obsession, .. } = &mut c.archetype {
            *obsession = UsurperObsession::None;
        }
        ablations.push(AblationPair {
            base_label: "v6-rival/wake-r2-cw-t11-r6-d28".into(),
            ablated: c,
            kind: "no-obsession".into(),
        });
    }
    if let Some(mut c) = cfgs.iter().find(|x| x.label == "v6-patron/r2-wander-taste2-t15-d30").cloned() {
        c.label = "v6-patron/r2-wander-taste2-t15-d30#no-taste".into();
        c.is_control = true;
        if let SoloArchetypeConfig::PatronTour { taste_persona, taste_bonus_pts, .. } = &mut c.archetype {
            *taste_persona = false;
            *taste_bonus_pts = 1;
        }
        ablations.push(AblationPair {
            base_label: "v6-patron/r2-wander-taste2-t15-d30".into(),
            ablated: c,
            kind: "no-taste".into(),
        });
    }
    if let Some(mut c) = cfgs.iter().find(|x| x.label == "v6-orbit/r3-nogap-mentor-d28-l2").cloned() {
        c.label = "v6-orbit/r3-nogap-mentor-d28-l2#no-mentor".into();
        c.is_control = true;
        if let SoloArchetypeConfig::TheOtherYou { mentor_persona, .. } = &mut c.archetype {
            *mentor_persona = false;
        }
        ablations.push(AblationPair {
            base_label: "v6-orbit/r3-nogap-mentor-d28-l2".into(),
            ablated: c,
            kind: "no-mentor".into(),
        });
    }

    (cfgs, ablations)
}

/// Wave-4 24-cell ruleset breakthrough & exception-pruning CRN matrix (`--matrix wave4`) +
/// 24 matched 120-card `#dead-cc` ablations + 5 signature-mechanic ablations = 53 configs:
/// - **Avenue 1 (5 cells):** *Shadow Hunt* (`ctrl`, `S1a` `Always1Hex`, `S1b` `Score1Hex`/no-Restless, `S2` 1-Entry Goals, `S3` Unified Gaze-Dare + `#no-gaze-dare`).
/// - **Avenue 2 (5 cells):** *The Grand Tour* (`ctrl`, `P1` Diva Attention Span + `#no-diva`, `P2` `DualLens`+Taste1, `P3` Panorama/no-Taste, `P4` Diva/no-Restless).
/// - **Avenue 3 (6 cells):** *Auditor's Spotlight* (`ctrl`, `R1a`/`R1b` zero-Obsession, `R2a`/`R2b` zero-Restless, `R3` Wake `GapPause` + `#no-gappause`).
/// - **Avenue 4 (5 cells):** *Harmonic Orbit* (`ctrl`, `O1` Lead-5/Shadow-3 Rung 2, `O2` `CrossTwinResonance` + `#no-crosstwin`, `O3` `TwinSightline` + `#no-twinsight`, `O4` Zero-Death Burn-2).
/// - **Avenue 5 (3 cells):** Wildcard Breakthroughs (`Double-Cross Heist` Intact & Wake + `Sleepwalker's Lantern`).
pub fn build_wave4_matrix() -> (Vec<SoloConfig>, Vec<AblationPair>) {
    let mut cfgs = Vec::with_capacity(24);
    let mut ablations = Vec::with_capacity(29);

    // ---- Avenue 1: Shadow Hunt (5 cells) ----
    #[allow(clippy::too_many_arguments)]
    let sh4_mk = |lbl: &str,
                  motion: HunterMotion,
                  stalker: bool,
                  restless: bool,
                  entries: u8,
                  target: i16,
                  deck: u8,
                  dare: bool,
                  gdare: bool,
                  ctrl: bool|
     -> SoloConfig {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = lbl.into();
        c.is_control = ctrl;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = restless;
        if let SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            hunter_motion,
            hunger_ambush,
            strike_severity,
            torches,
            target_points,
            goal_entries_to_bank,
            strike_relocation,
            stalker_signature,
            predator_mode,
            dare_bonus,
            open_goal_count,
            stalker_bounty,
            gaze_dare,
            stalker_stun_on_match,
        } = &mut c.archetype
        {
            *hunter_count = 1;
            *hunter_motion = motion;
            *hunger_ambush = false;
            *strike_severity = StrikeSeverity::OneTorchOnly;
            *torches = 3;
            *target_points = target;
            *goal_entries_to_bank = entries;
            *strike_relocation = HunterRelocation::StayPutStun1;
            *stalker_signature = stalker;
            *predator_mode = ShadowPredatorMode::TheGaze;
            *dare_bonus = dare;
            *open_goal_count = 3;
            *stalker_bounty = StalkerBountyMode::None;
            *stalker_stun_on_match = false;
            *gaze_dare = gdare;
        }
        c
    };
    cfgs.push(sh4_mk(
        "w4-shadow/ctrl-w35-open3-t12-d28-l3",
        HunterMotion::LoudTriggeredOneHex,
        true,
        true,
        2,
        12,
        28,
        true,
        false,
        true,
    ));
    cfgs.push(sh4_mk(
        "w4-shadow/s1a-always1hex-nostalker-t12-d28-l3",
        HunterMotion::AlwaysOneHexToward,
        false,
        true,
        2,
        12,
        28,
        true,
        false,
        false,
    ));
    cfgs.push(sh4_mk(
        "w4-shadow/s1b-score1hex-norestless-t12-d28-l3",
        HunterMotion::ScoreTriggeredOneHex,
        false,
        false,
        2,
        12,
        28,
        true,
        false,
        false,
    ));
    cfgs.push(sh4_mk(
        "w4-shadow/s2-1entry-goals-t10-d26-l3",
        HunterMotion::LoudTriggeredOneHex,
        true,
        true,
        1,
        10,
        26,
        true,
        false,
        false,
    ));
    cfgs.push(sh4_mk(
        "w4-shadow/s3-gazedare-unified-t12-d28-l3",
        HunterMotion::AlwaysOneHexToward,
        false,
        true,
        2,
        12,
        28,
        false,
        true,
        false,
    ));

    // ---- Avenue 2: The Grand Tour (5 cells) ----
    #[allow(clippy::too_many_arguments)]
    let pt4_mk = |lbl: &str,
                  scoring: PatronScoring,
                  taste: bool,
                  taste_pts: u8,
                  diva: bool,
                  restless: bool,
                  target: i16,
                  deck: u8,
                  ctrl: bool|
     -> SoloConfig {
        let mut c = SoloConfig::patron_tour_baseline();
        c.label = lbl.into();
        c.is_control = ctrl;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = restless;
        c.common.erosion = ErosionRule::None;
        if let SoloArchetypeConfig::PatronTour {
            open_commissions,
            target_points,
            motion,
            scoring: sc,
            taste_persona,
            taste_bonus_pts,
            restless_burn_cards,
            diva_selfie,
        } = &mut c.archetype
        {
            *open_commissions = 3;
            *target_points = target;
            *motion = PatronMotion::WanderingCelebrity;
            *sc = scoring;
            *taste_persona = taste;
            *taste_bonus_pts = taste_pts;
            *restless_burn_cards = 2;
            *diva_selfie = diva;
        }
        c
    };
    cfgs.push(pt4_mk(
        "w4-patron/ctrl-w35-wander-taste2-t15-d30",
        PatronScoring::StrictSightline,
        true,
        2,
        false,
        true,
        15,
        30,
        true,
    ));
    cfgs.push(pt4_mk(
        "w4-patron/p1-diva-selfie-t14-d30",
        PatronScoring::StrictSightline,
        true,
        2,
        true,
        true,
        14,
        30,
        false,
    ));
    cfgs.push(pt4_mk(
        "w4-patron/p2-duallens-taste1-t15-d30",
        PatronScoring::DualLens,
        true,
        1,
        false,
        true,
        15,
        30,
        false,
    ));
    cfgs.push(pt4_mk(
        "w4-patron/p3-panorama-notaste-t15-d30",
        PatronScoring::DistanceScaled { cap: 4 },
        false,
        1,
        false,
        true,
        15,
        30,
        false,
    ));
    cfgs.push(pt4_mk(
        "w4-patron/p4-diva-norestless-t14-d28",
        PatronScoring::StrictSightline,
        true,
        2,
        true,
        false,
        14,
        28,
        false,
    ));

    // ---- Avenue 3: Auditor's Spotlight (6 cells) ----
    #[allow(clippy::too_many_arguments)]
    let riv4_mk = |lbl: &str,
                   board_mode: RivalBoardMode,
                   erosion: ErosionRule,
                   obs: UsurperObsession,
                   restless: bool,
                   win_t: u8,
                   riv_t: u8,
                   deck: u8,
                   ctrl: bool|
     -> SoloConfig {
        let mut c = SoloConfig::usurpers_wake_baseline();
        c.label = lbl.into();
        c.is_control = ctrl;
        c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
        c.common.erosion = erosion;
        c.common.restless_labyrinth = restless;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        if let SoloArchetypeConfig::UsurpersWake {
            market_width,
            claim_cap_per_turn,
            obsession,
            coup,
            rival_starting_claims,
            rival_board_mode,
            auditor_spotlight,
            win_race_target,
            rival_race_target,
            ..
        } = &mut c.archetype
        {
            *market_width = 3;
            *claim_cap_per_turn = Some(1);
            *obsession = obs;
            *coup = UsurperCoupRule::None;
            *rival_starting_claims = 0;
            *rival_board_mode = board_mode;
            *auditor_spotlight = true;
            *win_race_target = Some(win_t);
            *rival_race_target = Some(riv_t);
        }
        c
    };
    cfgs.push(riv4_mk(
        "w4-rival/ctrl-w35-intact-t12-r6-d28",
        RivalBoardMode::ClockworkAdvance,
        ErosionRule::None,
        UsurperObsession::FixedRedirectDenyStun,
        true,
        12,
        6,
        28,
        true,
    ));
    cfgs.push(riv4_mk(
        "w4-rival/r1a-intact-noobs-t12-r6-d28",
        RivalBoardMode::ClockworkAdvance,
        ErosionRule::None,
        UsurperObsession::None,
        true,
        12,
        6,
        28,
        false,
    ));
    cfgs.push(riv4_mk(
        "w4-rival/r1b-wake-noobs-t11-r6-d28",
        RivalBoardMode::ClockworkAdvance,
        ErosionRule::WakeCollapse,
        UsurperObsession::None,
        true,
        11,
        6,
        28,
        false,
    ));
    cfgs.push(riv4_mk(
        "w4-rival/r2a-intact-norestless-t12-r6-d28",
        RivalBoardMode::ClockworkAdvance,
        ErosionRule::None,
        UsurperObsession::FixedRedirectDenyStun,
        false,
        12,
        6,
        28,
        false,
    ));
    cfgs.push(riv4_mk(
        "w4-rival/r2b-wake-norestless-t11-r6-d28",
        RivalBoardMode::ClockworkAdvance,
        ErosionRule::WakeCollapse,
        UsurperObsession::FixedRedirectDenyStun,
        false,
        11,
        6,
        28,
        false,
    ));
    cfgs.push(riv4_mk(
        "w4-rival/r3-wake-gappause-t11-r6-d28",
        RivalBoardMode::ClockworkAdvanceGapPause,
        ErosionRule::WakeCollapse,
        UsurperObsession::FixedRedirectDenyStun,
        true,
        11,
        6,
        28,
        false,
    ));

    // ---- Avenue 4: Harmonic Orbit (5 cells) ----
    #[allow(clippy::too_many_arguments)]
    let oy4_mk = |lbl: &str,
                  follow: u8,
                  synergy: OtherYouSynergy,
                  coll: TwinCollisionRule,
                  mentor: bool,
                  zero_death_burn: u8,
                  lives: u8,
                  deck: u8,
                  ctrl: bool|
     -> SoloConfig {
        let mut c = SoloConfig::other_you_baseline();
        c.label = lbl.into();
        c.is_control = ctrl;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::TheOtherYou {
            tether_radius,
            max_sync_gap,
            cadence,
            goal_entries_to_bank,
            goal_quota_each,
            lives: lv,
            choose_lead,
            synergy: syn,
            collision_rule,
            follow_steps,
            mentor_persona,
            spent_reunion,
            zero_death_burn_cards,
            muse_on_bank,
        } = &mut c.archetype
        {
            *tether_radius = None;
            *max_sync_gap = None;
            *cadence = DualCadence::Both5;
            *goal_entries_to_bank = 2;
            *goal_quota_each = 4;
            *lv = lives;
            *choose_lead = true;
            *syn = synergy;
            *collision_rule = coll;
            *follow_steps = follow;
            *mentor_persona = mentor;
            *spent_reunion = false;
            *zero_death_burn_cards = zero_death_burn;
            *muse_on_bank = false;
        }
        c
    };
    cfgs.push(oy4_mk(
        "w4-orbit/ctrl-w35-mentor-d28-l2",
        5,
        OtherYouSynergy::HarmonicOrbit,
        TwinCollisionRule::LoseLife,
        true,
        0,
        2,
        28,
        true,
    ));
    cfgs.push(oy4_mk(
        "w4-orbit/o1-lead5-shadow3-r2-d34-l3",
        3,
        OtherYouSynergy::HarmonicOrbit,
        TwinCollisionRule::LoseLife,
        false,
        0,
        3,
        34,
        false,
    ));
    cfgs.push(oy4_mk(
        "w4-orbit/o2-crosstwin-nomentor-d30-l3",
        5,
        OtherYouSynergy::CrossTwinResonance,
        TwinCollisionRule::LoseLife,
        false,
        0,
        3,
        30,
        false,
    ));
    cfgs.push(oy4_mk(
        "w4-orbit/o3-twinsightline-d30-l3",
        5,
        OtherYouSynergy::TwinSightline,
        TwinCollisionRule::LoseLife,
        false,
        0,
        3,
        30,
        false,
    ));
    cfgs.push(oy4_mk(
        "w4-orbit/o4-zerodeath-burn2-swap-d32",
        5,
        OtherYouSynergy::HarmonicOrbit,
        TwinCollisionRule::SwapGoals,
        false,
        2,
        4,
        32,
        false,
    ));

    // ---- Avenue 5: Wildcard Breakthroughs (3 cells) ----
    let heist_mk = |lbl: &str, erosion: ErosionRule, restless: bool, target: u8, deck: u8| -> SoloConfig {
        let mut c = SoloConfig::no_honor_baseline();
        c.label = lbl.into();
        c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
        c.common.erosion = erosion;
        c.common.restless_labyrinth = restless;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        if let SoloArchetypeConfig::NoHonorAmongThieves {
            sub_mode,
            bank_target,
            escapes,
            lives,
            casing_bonus,
            extraction_zone,
        } = &mut c.archetype
        {
            *sub_mode = HeistSubMode::WatchmanSpotlight;
            *bank_target = target;
            *escapes = 3;
            *lives = 3;
            *casing_bonus = CasingBonus::Reveal2Pick1;
            *extraction_zone = ExtractionZone::VoidLeap;
        }
        c
    };
    cfgs.push(heist_mk(
        "w4-heist/watchman-intact-t12-d28",
        ErosionRule::None,
        true,
        12,
        28,
    ));
    cfgs.push(heist_mk(
        "w4-heist/watchman-wake-t11-d28",
        ErosionRule::WakeCollapse,
        false,
        11,
        28,
    ));
    cfgs.push(pt4_mk(
        "w4-sleepwalk/lantern-t11-d30",
        PatronScoring::ReverseLantern,
        false,
        1,
        false,
        true,
        11,
        30,
        false,
    ));

    // Matched 120-card CRN `#dead-cc` ablation on EVERY Wave-4 cell!
    let labels: Vec<String> = cfgs.iter().map(|c| c.label.clone()).collect();
    for lbl in &labels {
        if let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned() {
            c.label = format!("{lbl}#dead-cc");
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "dead-charm-command-120".into(),
            });
        }
    }

    // 5 Targeted Signature-Mechanic CRN Ablations!
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w4-shadow/s3-gazedare-unified-t12-d28-l3")
        .cloned()
    {
        c.label = "w4-shadow/s3-gazedare-unified-t12-d28-l3#no-gaze-dare".into();
        c.is_control = true;
        if let SoloArchetypeConfig::ShadowHunt { gaze_dare, .. } = &mut c.archetype {
            *gaze_dare = false;
        }
        ablations.push(AblationPair {
            base_label: "w4-shadow/s3-gazedare-unified-t12-d28-l3".into(),
            ablated: c,
            kind: "no-gaze-dare".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w4-patron/p1-diva-selfie-t14-d30")
        .cloned()
    {
        c.label = "w4-patron/p1-diva-selfie-t14-d30#no-diva".into();
        c.is_control = true;
        if let SoloArchetypeConfig::PatronTour { diva_selfie, .. } = &mut c.archetype {
            *diva_selfie = false;
        }
        ablations.push(AblationPair {
            base_label: "w4-patron/p1-diva-selfie-t14-d30".into(),
            ablated: c,
            kind: "no-diva-selfie".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w4-rival/r3-wake-gappause-t11-r6-d28")
        .cloned()
    {
        c.label = "w4-rival/r3-wake-gappause-t11-r6-d28#no-gappause".into();
        c.is_control = true;
        if let SoloArchetypeConfig::UsurpersWake {
            rival_board_mode, ..
        } = &mut c.archetype
        {
            *rival_board_mode = RivalBoardMode::ClockworkAdvance;
        }
        ablations.push(AblationPair {
            base_label: "w4-rival/r3-wake-gappause-t11-r6-d28".into(),
            ablated: c,
            kind: "no-gap-pause".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w4-orbit/o2-crosstwin-nomentor-d30-l3")
        .cloned()
    {
        c.label = "w4-orbit/o2-crosstwin-nomentor-d30-l3#no-crosstwin".into();
        c.is_control = true;
        if let SoloArchetypeConfig::TheOtherYou { synergy, .. } = &mut c.archetype {
            *synergy = OtherYouSynergy::HarmonicOrbit;
        }
        ablations.push(AblationPair {
            base_label: "w4-orbit/o2-crosstwin-nomentor-d30-l3".into(),
            ablated: c,
            kind: "no-cross-twin".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w4-orbit/o3-twinsightline-d30-l3")
        .cloned()
    {
        c.label = "w4-orbit/o3-twinsightline-d30-l3#no-twinsight".into();
        c.is_control = true;
        if let SoloArchetypeConfig::TheOtherYou { synergy, .. } = &mut c.archetype {
            *synergy = OtherYouSynergy::None;
        }
        ablations.push(AblationPair {
            base_label: "w4-orbit/o3-twinsightline-d30-l3".into(),
            ablated: c,
            kind: "no-twin-sightline".into(),
        });
    }

    (cfgs, ablations)
}

/// Wave-4.5 20-cell stacking champions CRN matrix (`--matrix wave45`) + 20 `#dead-cc` + 4 signature
/// ablations = 44 configs, directly stacking the four `65.8%–75.0%` `SoloCQR v3.3.0` Wave-4
/// Play-Trace breakthroughs toward `7.93–8.00+` Unified 1P BGG:
/// - **Stack 1 (5 cells):** *The Grand Tour* (`P3 Panorama 1–4 + P1 Diva Selfie`, ZERO Taste card + Cozy Rung 1 + Taste-1 A/B).
/// - **Stack 2 (6 cells):** *Shadow Hunt* (Re-centered `S3` Gaze-Beam Dare, `S3 + S2` 1-Entry Instant Open Goals, Zero-BFS `ClockworkPursue` Hunter).
/// - **Stack 3 (4 cells):** *Auditor's Spotlight* (Tightened `R3` Wake Moat-Pause `t12 vs 6/5/4, d30` + Intact Rung 1 Cozy).
/// - **Stack 4 (5 cells):** *Harmonic Orbit* (`O3` Twin Sightline & Eye Contact + `5-Lead / 3-Follow` 3-rung ladder + Zero-Death Burn-2/Swap).
pub fn build_wave45_matrix() -> (Vec<SoloConfig>, Vec<AblationPair>) {
    let mut cfgs = Vec::with_capacity(20);
    let mut ablations = Vec::with_capacity(24);

    // ---- Stack 1: The Grand Tour — Panorama + Diva Selfie (5 cells) ----
    #[allow(clippy::too_many_arguments)]
    let pt45_mk = |lbl: &str,
                   scoring: PatronScoring,
                   taste: bool,
                   taste_pts: u8,
                   diva: bool,
                   target: i16,
                   deck: u8,
                   ctrl: bool|
     -> SoloConfig {
        let mut c = SoloConfig::patron_tour_baseline();
        c.label = lbl.into();
        c.is_control = ctrl;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        c.common.erosion = ErosionRule::None;
        if let SoloArchetypeConfig::PatronTour {
            open_commissions,
            target_points,
            motion,
            scoring: sc,
            taste_persona,
            taste_bonus_pts,
            restless_burn_cards,
            diva_selfie,
        } = &mut c.archetype
        {
            *open_commissions = 3;
            *target_points = target;
            *motion = PatronMotion::WanderingCelebrity;
            *sc = scoring;
            *taste_persona = taste;
            *taste_bonus_pts = taste_pts;
            *restless_burn_cards = 2;
            *diva_selfie = diva;
        }
        c
    };
    cfgs.push(pt45_mk(
        "w45-patron/ctrl-w4-diva-taste2-t14-d30",
        PatronScoring::StrictSightline,
        true,
        2,
        true,
        14,
        30,
        true,
    ));
    cfgs.push(pt45_mk(
        "w45-patron/r1-panorama-cozy-t13-d32",
        PatronScoring::DistanceScaled { cap: 4 },
        false,
        1,
        false,
        13,
        32,
        false,
    ));
    cfgs.push(pt45_mk(
        "w45-patron/r2-panorama-diva-notaste-t15-d30",
        PatronScoring::DistanceScaled { cap: 4 },
        false,
        1,
        true,
        15,
        30,
        false,
    ));
    cfgs.push(pt45_mk(
        "w45-patron/r3-panorama-diva-notaste-t16-d30",
        PatronScoring::DistanceScaled { cap: 4 },
        false,
        1,
        true,
        16,
        30,
        false,
    ));
    cfgs.push(pt45_mk(
        "w45-patron/alt-panorama-diva-taste1-t16-d30",
        PatronScoring::DistanceScaled { cap: 4 },
        true,
        1,
        true,
        16,
        30,
        false,
    ));

    // ---- Stack 2: Shadow Hunt — Re-centered S3 + S2 1-Entry + ClockworkPursue (6 cells) ----
    let sh45_mk = |lbl: &str,
                   motion: HunterMotion,
                   entries: u8,
                   target: i16,
                   deck: u8,
                   ctrl: bool|
     -> SoloConfig {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = lbl.into();
        c.is_control = ctrl;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            hunter_motion,
            hunger_ambush,
            strike_severity,
            torches,
            target_points,
            goal_entries_to_bank,
            strike_relocation,
            stalker_signature,
            predator_mode,
            dare_bonus,
            open_goal_count,
            stalker_bounty,
            gaze_dare,
            stalker_stun_on_match,
        } = &mut c.archetype
        {
            *hunter_count = 1;
            *hunter_motion = motion;
            *hunger_ambush = false;
            *strike_severity = StrikeSeverity::OneTorchOnly;
            *torches = 3;
            *target_points = target;
            *goal_entries_to_bank = entries;
            *strike_relocation = HunterRelocation::StayPutStun1;
            *stalker_signature = false;
            *predator_mode = ShadowPredatorMode::TheGaze;
            *dare_bonus = false;
            *open_goal_count = 3;
            *stalker_bounty = StalkerBountyMode::None;
            *gaze_dare = true;
            *stalker_stun_on_match = false;
        }
        c
    };
    cfgs.push(sh45_mk(
        "w45-shadow/ctrl-w4-s3-t12-d28-l3",
        HunterMotion::AlwaysOneHexToward,
        2,
        12,
        28,
        true,
    ));
    cfgs.push(sh45_mk(
        "w45-shadow/s3-recenter-t10-d30-l3",
        HunterMotion::AlwaysOneHexToward,
        2,
        10,
        30,
        false,
    ));
    cfgs.push(sh45_mk(
        "w45-shadow/s3-recenter-t11-d31-l3",
        HunterMotion::AlwaysOneHexToward,
        2,
        11,
        31,
        false,
    ));
    cfgs.push(sh45_mk(
        "w45-shadow/s3-s2-1entry-t13-d28-l3",
        HunterMotion::AlwaysOneHexToward,
        1,
        13,
        28,
        false,
    ));
    cfgs.push(sh45_mk(
        "w45-shadow/s3-s2-1entry-t14-d30-l3",
        HunterMotion::AlwaysOneHexToward,
        1,
        14,
        30,
        false,
    ));
    cfgs.push(sh45_mk(
        "w45-shadow/s3-clockwork-t11-d30-l3",
        HunterMotion::ClockworkPursue,
        2,
        11,
        30,
        false,
    ));

    // ---- Stack 3: Auditor's Spotlight — Re-centered R3 Wake Moat-Pause + Intact Cozy (4 cells) ----
    let riv45_mk = |lbl: &str,
                    board_mode: RivalBoardMode,
                    erosion: ErosionRule,
                    win_t: u8,
                    riv_t: u8,
                    deck: u8|
     -> SoloConfig {
        let mut c = SoloConfig::usurpers_wake_baseline();
        c.label = lbl.into();
        c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
        c.common.erosion = erosion;
        c.common.restless_labyrinth = true;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        if let SoloArchetypeConfig::UsurpersWake {
            market_width,
            claim_cap_per_turn,
            obsession,
            coup,
            rival_starting_claims,
            rival_board_mode,
            auditor_spotlight,
            win_race_target,
            rival_race_target,
            ..
        } = &mut c.archetype
        {
            *market_width = 3;
            *claim_cap_per_turn = Some(1);
            *obsession = UsurperObsession::FixedRedirectDenyStun;
            *coup = UsurperCoupRule::None;
            *rival_starting_claims = 0;
            *rival_board_mode = board_mode;
            *auditor_spotlight = true;
            *win_race_target = Some(win_t);
            *rival_race_target = Some(riv_t);
        }
        c
    };
    cfgs.push(riv45_mk(
        "w45-rival/r1-intact-cozy-t11-r6-d32",
        RivalBoardMode::ClockworkAdvance,
        ErosionRule::None,
        11,
        6,
        32,
    ));
    cfgs.push(riv45_mk(
        "w45-rival/r3-moatpause-t12-r6-d30",
        RivalBoardMode::ClockworkAdvanceGapPause,
        ErosionRule::WakeCollapse,
        12,
        6,
        30,
    ));
    cfgs.push(riv45_mk(
        "w45-rival/r3-moatpause-t12-r5-d30",
        RivalBoardMode::ClockworkAdvanceGapPause,
        ErosionRule::WakeCollapse,
        12,
        5,
        30,
    ));
    cfgs.push(riv45_mk(
        "w45-rival/r3-moatpause-t12-r4-d30",
        RivalBoardMode::ClockworkAdvanceGapPause,
        ErosionRule::WakeCollapse,
        12,
        4,
        30,
    ));

    // ---- Stack 4: Harmonic Orbit — O3 Twin Sightline + 5-Lead/3-Follow + Zero-Death (5 cells) ----
    #[allow(clippy::too_many_arguments)]
    let oy45_mk = |lbl: &str,
                   follow: u8,
                   coll: TwinCollisionRule,
                   zero_death_burn: u8,
                   lives: u8,
                   deck: u8,
                   ctrl: bool|
     -> SoloConfig {
        let mut c = SoloConfig::other_you_baseline();
        c.label = lbl.into();
        c.is_control = ctrl;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::TheOtherYou {
            tether_radius,
            max_sync_gap,
            cadence,
            goal_entries_to_bank,
            goal_quota_each,
            lives: lv,
            choose_lead,
            synergy,
            collision_rule,
            follow_steps,
            mentor_persona,
            spent_reunion,
            zero_death_burn_cards,
            muse_on_bank,
        } = &mut c.archetype
        {
            *tether_radius = None;
            *max_sync_gap = None;
            *cadence = DualCadence::Both5;
            *goal_entries_to_bank = 2;
            *goal_quota_each = 4;
            *lv = lives;
            *choose_lead = true;
            *synergy = OtherYouSynergy::TwinSightline;
            *collision_rule = coll;
            *follow_steps = follow;
            *mentor_persona = false;
            *spent_reunion = false;
            *zero_death_burn_cards = zero_death_burn;
            *muse_on_bank = false;
        }
        c
    };
    cfgs.push(oy45_mk(
        "w45-orbit/ctrl-w4-o3-55-d30-l3",
        5,
        TwinCollisionRule::LoseLife,
        0,
        3,
        30,
        true,
    ));
    cfgs.push(oy45_mk(
        "w45-orbit/o3-lead5-shadow3-d30-l3",
        3,
        TwinCollisionRule::LoseLife,
        0,
        3,
        30,
        false,
    ));
    cfgs.push(oy45_mk(
        "w45-orbit/o3-lead5-shadow3-d32-l3",
        3,
        TwinCollisionRule::LoseLife,
        0,
        3,
        32,
        false,
    ));
    cfgs.push(oy45_mk(
        "w45-orbit/o3-lead5-shadow3-d28-l2",
        3,
        TwinCollisionRule::LoseLife,
        0,
        2,
        28,
        false,
    ));
    cfgs.push(oy45_mk(
        "w45-orbit/o3-zerodeath-burn2-d28",
        3,
        TwinCollisionRule::SwapGoals,
        2,
        4,
        28,
        false,
    ));

    // Matched 120-card CRN `#dead-cc` ablation on EVERY Wave-4.5 cell!
    let labels: Vec<String> = cfgs.iter().map(|c| c.label.clone()).collect();
    for lbl in &labels {
        if let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned() {
            c.label = format!("{lbl}#dead-cc");
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "dead-charm-command-120".into(),
            });
        }
    }

    // 4 Targeted Signature-Mechanic CRN Ablations across the 4 flagship Wave-4.5 stacks!
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w45-patron/r2-panorama-diva-notaste-t15-d30")
        .cloned()
    {
        c.label = "w45-patron/r2-panorama-diva-notaste-t15-d30#no-diva".into();
        c.is_control = true;
        if let SoloArchetypeConfig::PatronTour { diva_selfie, .. } = &mut c.archetype {
            *diva_selfie = false;
        }
        ablations.push(AblationPair {
            base_label: "w45-patron/r2-panorama-diva-notaste-t15-d30".into(),
            ablated: c,
            kind: "no-diva-selfie".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w45-shadow/s3-s2-1entry-t14-d30-l3")
        .cloned()
    {
        c.label = "w45-shadow/s3-s2-1entry-t14-d30-l3#no-gaze-dare".into();
        c.is_control = true;
        if let SoloArchetypeConfig::ShadowHunt { gaze_dare, .. } = &mut c.archetype {
            *gaze_dare = false;
        }
        ablations.push(AblationPair {
            base_label: "w45-shadow/s3-s2-1entry-t14-d30-l3".into(),
            ablated: c,
            kind: "no-gaze-dare".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w45-rival/r3-moatpause-t12-r5-d30")
        .cloned()
    {
        c.label = "w45-rival/r3-moatpause-t12-r5-d30#no-gappause".into();
        c.is_control = true;
        if let SoloArchetypeConfig::UsurpersWake {
            rival_board_mode, ..
        } = &mut c.archetype
        {
            *rival_board_mode = RivalBoardMode::ClockworkAdvance;
        }
        ablations.push(AblationPair {
            base_label: "w45-rival/r3-moatpause-t12-r5-d30".into(),
            ablated: c,
            kind: "no-gap-pause".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w45-orbit/o3-lead5-shadow3-d30-l3")
        .cloned()
    {
        c.label = "w45-orbit/o3-lead5-shadow3-d30-l3#no-twinsight".into();
        c.is_control = true;
        if let SoloArchetypeConfig::TheOtherYou { synergy, .. } = &mut c.archetype {
            *synergy = OtherYouSynergy::None;
        }
        ablations.push(AblationPair {
            base_label: "w45-orbit/o3-lead5-shadow3-d30-l3".into(),
            ablated: c,
            kind: "no-twin-sightline".into(),
        });
    }

    (cfgs, ablations)
}

/// Wave-5 `8.00+` Unified 1P BGG Breakthrough Matrix (21 configs + 26 matched 120-card CRN ablations):
/// 1. **The Grand Tour (5 cells):** Progressive 3-rung Panorama+Diva ladder — R1 Cozy (`t13-d32`),
///    re-centered R2 Zero-Taste (`t13`/`t14-d30`), centered R2 Taste+1 (`t14-d30`), R3 Virtuoso Taste+1 (`t15-d30`).
/// 2. **Shadow Hunt (6 cells):** Cozy R1 (`l4`), re-centered `S3+S2` 1-visit Instant Gaze Dare (`t9/t10/t11-d30`),
///    plus **`S5` Zero-Lookup Bank-Time Stalker Stun-on-Match** (2-entry `t11` & 1-entry `t10`).
/// 3. **Auditor's Spotlight (5 cells):** **`R4` Restless Burn-2** curing `4.6%` Wake Moat-Pause stall +
///    live Rival race (`r5`/`r4`/`r3`) + R1 Cozy Intact Burn-2.
/// 4. **The Other You / Twin Sightline (5 cells):** Locked `5-Lead / 3-Follow` (`82.5%` H2H), re-centered
///    Zero-Death `SwapGoals` (`d34-burn1`, `d32-burn1`, `d32-burn2`), plus **`O5` Zero-Lookup Bank-Time Twin Muse**
///    (Zero-Death `d32-burn1` & 3-Lives `d32-l3`).
pub fn build_wave5_matrix() -> (Vec<SoloConfig>, Vec<AblationPair>) {
    let mut cfgs = Vec::with_capacity(21);
    let mut ablations = Vec::with_capacity(26);

    // ---- Stack 1: The Grand Tour — Progressive 3-Rung Panorama + Diva Ladder (5 cells) ----
    let pt5_mk = |lbl: &str, diva: bool, taste: bool, target: i16, deck: u8| -> SoloConfig {
        let mut c = SoloConfig::patron_tour_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        c.common.erosion = ErosionRule::None;
        if let SoloArchetypeConfig::PatronTour {
            open_commissions,
            target_points,
            motion,
            scoring,
            taste_persona,
            taste_bonus_pts,
            restless_burn_cards,
            diva_selfie,
        } = &mut c.archetype
        {
            *open_commissions = 3;
            *target_points = target;
            *motion = PatronMotion::WanderingCelebrity;
            *scoring = PatronScoring::DistanceScaled { cap: 4 };
            *taste_persona = taste;
            *taste_bonus_pts = 1;
            *restless_burn_cards = 2;
            *diva_selfie = diva;
        }
        c
    };
    cfgs.push(pt5_mk("w5-patron/r1-panorama-cozy-t13-d32", false, false, 13, 32));
    cfgs.push(pt5_mk("w5-patron/r2-panorama-diva-notaste-t13-d30", true, false, 13, 30));
    cfgs.push(pt5_mk("w5-patron/r2-panorama-diva-notaste-t14-d30", true, false, 14, 30));
    cfgs.push(pt5_mk("w5-patron/r2-panorama-diva-taste1-t14-d30", true, true, 14, 30));
    cfgs.push(pt5_mk("w5-patron/r3-panorama-diva-taste1-t15-d30", true, true, 15, 30));

    // ---- Stack 2: Shadow Hunt — Cozy R1 + S3+S2 Re-Centered + S5 Bank-Time Stalker Stun (6 cells) ----
    let sh5_mk = |lbl: &str,
                  entries: u8,
                  target: i16,
                  deck: u8,
                  torches: u8,
                  s5_stun: bool|
     -> SoloConfig {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            hunter_motion,
            hunger_ambush,
            strike_severity,
            torches: t,
            target_points,
            goal_entries_to_bank,
            strike_relocation,
            stalker_signature,
            predator_mode,
            dare_bonus,
            open_goal_count,
            stalker_bounty,
            gaze_dare,
            stalker_stun_on_match,
        } = &mut c.archetype
        {
            *hunter_count = 1;
            *hunter_motion = HunterMotion::AlwaysOneHexToward;
            *hunger_ambush = false;
            *strike_severity = StrikeSeverity::OneTorchOnly;
            *t = torches;
            *target_points = target;
            *goal_entries_to_bank = entries;
            *strike_relocation = HunterRelocation::StayPutStun1;
            *stalker_signature = false;
            *predator_mode = ShadowPredatorMode::TheGaze;
            *dare_bonus = false;
            *open_goal_count = 3;
            *stalker_bounty = StalkerBountyMode::None;
            *gaze_dare = true;
            *stalker_stun_on_match = s5_stun;
        }
        c
    };
    cfgs.push(sh5_mk("w5-shadow/r1-s3-cozy-t10-d30-l4", 2, 10, 30, 4, false));
    cfgs.push(sh5_mk("w5-shadow/s3-s2-1entry-t9-d30-l3", 1, 9, 30, 3, false));
    cfgs.push(sh5_mk("w5-shadow/s3-s2-1entry-t10-d30-l3", 1, 10, 30, 3, false));
    cfgs.push(sh5_mk("w5-shadow/s3-s2-1entry-t11-d30-l3", 1, 11, 30, 3, false));
    cfgs.push(sh5_mk("w5-shadow/s5-stalker-stun-2entry-t11-d30-l3", 2, 11, 30, 3, true));
    cfgs.push(sh5_mk("w5-shadow/s5-stalker-stun-1entry-t10-d30-l3", 1, 10, 30, 3, true));

    // ---- Stack 3: Auditor's Spotlight — R4 Burn-2 Anti-Stall + Live Rival Race (5 cells) ----
    let riv5_mk = |lbl: &str,
                   board_mode: RivalBoardMode,
                   erosion: ErosionRule,
                   win_t: u8,
                   riv_t: u8,
                   deck: u8|
     -> SoloConfig {
        let mut c = SoloConfig::usurpers_wake_baseline();
        c.label = lbl.into();
        c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
        c.common.erosion = erosion;
        c.common.restless_labyrinth = true;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        if let SoloArchetypeConfig::UsurpersWake {
            market_width,
            claim_cap_per_turn,
            obsession,
            coup,
            rival_starting_claims,
            rival_board_mode,
            auditor_spotlight,
            win_race_target,
            rival_race_target,
            restless_burn_cards,
            ..
        } = &mut c.archetype
        {
            *market_width = 3;
            *claim_cap_per_turn = Some(1);
            *obsession = UsurperObsession::FixedRedirectDenyStun;
            *coup = UsurperCoupRule::None;
            *rival_starting_claims = 0;
            *rival_board_mode = board_mode;
            *auditor_spotlight = true;
            *win_race_target = Some(win_t);
            *rival_race_target = Some(riv_t);
            *restless_burn_cards = 2;
        }
        c
    };
    cfgs.push(riv5_mk(
        "w5-rival/r1-intact-cozy-burn2-t11-r6-d32",
        RivalBoardMode::ClockworkAdvance,
        ErosionRule::None,
        11,
        6,
        32,
    ));
    cfgs.push(riv5_mk(
        "w5-rival/r4-moatpause-burn2-t12-r5-d30",
        RivalBoardMode::ClockworkAdvanceGapPause,
        ErosionRule::WakeCollapse,
        12,
        5,
        30,
    ));
    cfgs.push(riv5_mk(
        "w5-rival/r4-moatpause-burn2-t12-r4-d30",
        RivalBoardMode::ClockworkAdvanceGapPause,
        ErosionRule::WakeCollapse,
        12,
        4,
        30,
    ));
    cfgs.push(riv5_mk(
        "w5-rival/r4-moatpause-burn2-t12-r3-d30",
        RivalBoardMode::ClockworkAdvanceGapPause,
        ErosionRule::WakeCollapse,
        12,
        3,
        30,
    ));
    cfgs.push(riv5_mk(
        "w5-rival/r4-moatpause-burn2-t11-r3-d28",
        RivalBoardMode::ClockworkAdvanceGapPause,
        ErosionRule::WakeCollapse,
        11,
        3,
        28,
    ));

    // ---- Stack 4: Twin Sightline (Locked 5/3) — Re-Centered Zero-Death + O5 Bank-Time Twin Muse (5 cells) ----
    let oy5_mk = |lbl: &str,
                  coll: TwinCollisionRule,
                  zero_death_burn: u8,
                  lives: u8,
                  deck: u8,
                  muse: bool|
     -> SoloConfig {
        let mut c = SoloConfig::other_you_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::TheOtherYou {
            tether_radius,
            max_sync_gap,
            cadence,
            goal_entries_to_bank,
            goal_quota_each,
            lives: lv,
            choose_lead,
            synergy,
            collision_rule,
            follow_steps,
            mentor_persona,
            spent_reunion,
            zero_death_burn_cards,
            muse_on_bank,
        } = &mut c.archetype
        {
            *tether_radius = None;
            *max_sync_gap = None;
            *cadence = DualCadence::Both5;
            *goal_entries_to_bank = 2;
            *goal_quota_each = 4;
            *lv = lives;
            *choose_lead = true;
            *synergy = OtherYouSynergy::TwinSightline;
            *collision_rule = coll;
            *follow_steps = 3;
            *mentor_persona = false;
            *spent_reunion = false;
            *zero_death_burn_cards = zero_death_burn;
            *muse_on_bank = muse;
        }
        c
    };
    cfgs.push(oy5_mk("w5-orbit/r1-zerodeath-53-burn1-d34", TwinCollisionRule::SwapGoals, 1, 4, 34, false));
    cfgs.push(oy5_mk("w5-orbit/r2-zerodeath-53-burn1-d32", TwinCollisionRule::SwapGoals, 1, 4, 32, false));
    cfgs.push(oy5_mk("w5-orbit/r2-zerodeath-53-burn2-d32", TwinCollisionRule::SwapGoals, 2, 4, 32, false));
    cfgs.push(oy5_mk("w5-orbit/o5-muse-zerodeath-53-burn1-d32", TwinCollisionRule::SwapGoals, 1, 4, 32, true));
    cfgs.push(oy5_mk("w5-orbit/o5-muse-lives-53-d32-l3", TwinCollisionRule::LoseLife, 0, 3, 32, true));

    // Matched 120-card CRN `#dead-cc` ablation on EVERY Wave-5 cell!
    let labels: Vec<String> = cfgs.iter().map(|c| c.label.clone()).collect();
    for lbl in &labels {
        if let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned() {
            c.label = format!("{lbl}#dead-cc");
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "dead-charm-command-120".into(),
            });
        }
    }

    // 5 Targeted Signature-Mechanic CRN Ablations (all collision-free with base cells!)
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w5-patron/r2-panorama-diva-notaste-t13-d30")
        .cloned()
    {
        c.label = "w5-patron/r2-panorama-diva-notaste-t13-d30#no-diva".into();
        c.is_control = true;
        if let SoloArchetypeConfig::PatronTour { diva_selfie, .. } = &mut c.archetype {
            *diva_selfie = false;
        }
        ablations.push(AblationPair {
            base_label: "w5-patron/r2-panorama-diva-notaste-t13-d30".into(),
            ablated: c,
            kind: "no-diva-selfie".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w5-patron/r3-panorama-diva-taste1-t15-d30")
        .cloned()
    {
        c.label = "w5-patron/r3-panorama-diva-taste1-t15-d30#no-taste".into();
        c.is_control = true;
        if let SoloArchetypeConfig::PatronTour { taste_persona, .. } = &mut c.archetype {
            *taste_persona = false;
        }
        ablations.push(AblationPair {
            base_label: "w5-patron/r3-panorama-diva-taste1-t15-d30".into(),
            ablated: c,
            kind: "no-taste-persona".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w5-shadow/s5-stalker-stun-2entry-t11-d30-l3")
        .cloned()
    {
        c.label = "w5-shadow/s5-stalker-stun-2entry-t11-d30-l3#no-stalker-stun".into();
        c.is_control = true;
        if let SoloArchetypeConfig::ShadowHunt {
            stalker_stun_on_match,
            ..
        } = &mut c.archetype
        {
            *stalker_stun_on_match = false;
        }
        ablations.push(AblationPair {
            base_label: "w5-shadow/s5-stalker-stun-2entry-t11-d30-l3".into(),
            ablated: c,
            kind: "no-stalker-stun".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w5-rival/r4-moatpause-burn2-t12-r4-d30")
        .cloned()
    {
        c.label = "w5-rival/r4-moatpause-burn2-t12-r4-d30#no-gappause".into();
        c.is_control = true;
        if let SoloArchetypeConfig::UsurpersWake {
            rival_board_mode, ..
        } = &mut c.archetype
        {
            *rival_board_mode = RivalBoardMode::ClockworkAdvance;
        }
        ablations.push(AblationPair {
            base_label: "w5-rival/r4-moatpause-burn2-t12-r4-d30".into(),
            ablated: c,
            kind: "no-gap-pause".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w5-orbit/o5-muse-lives-53-d32-l3")
        .cloned()
    {
        c.label = "w5-orbit/o5-muse-lives-53-d32-l3#no-muse".into();
        c.is_control = true;
        if let SoloArchetypeConfig::TheOtherYou { muse_on_bank, .. } = &mut c.archetype {
            *muse_on_bank = false;
        }
        ablations.push(AblationPair {
            base_label: "w5-orbit/o5-muse-lives-53-d32-l3".into(),
            ablated: c,
            kind: "no-muse".into(),
        });
    }

    (cfgs, ablations)
}

/// Wave-5.5 Targeted Numeric Centering Micro-Sweep (7 configs + 13 matched 120-card CRN ablations = 20 cells):
/// Centers the two landslide Wave-5 AB/BA H2H winners before locking all 4 champions for 20-round `solo-v7`:
/// 1. **Twin Sightline (`83.8%` H2H winner):** `O5` Bank-Time Muse + Zero-Death Goal-Swap + `5/3` + `Burn-2` at `d29`, `d30`, `d31`
/// 2. **Shadow Hunt (`76.7%` H2H winner):** `S5` Bank-Time Stalker Stun + 1-Visit Instant Open Goals + Gaze Dare at `t11-d30`, `t11-d29`, `t12-d30` + Cozy Rung-1 `r1-s3-1entry-cozy-t9-d30-l4`.
#[must_use]
pub fn build_wave55_matrix() -> (Vec<SoloConfig>, Vec<AblationPair>) {
    let mut cfgs = Vec::new();
    let mut ablations = Vec::new();

    // ---- 1. Twin Sightline: O5 Bank-Time Twin Muse + Zero-Death Goal-Swap + 5/3 + Burn-2 (3 cells) ----
    let oy55_mk = |lbl: &str, deck: u8| -> SoloConfig {
        let mut c = SoloConfig::other_you_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::TheOtherYou {
            tether_radius,
            max_sync_gap,
            cadence,
            goal_entries_to_bank,
            goal_quota_each,
            lives,
            choose_lead,
            synergy,
            collision_rule,
            follow_steps,
            mentor_persona,
            spent_reunion,
            zero_death_burn_cards,
            muse_on_bank,
        } = &mut c.archetype
        {
            *tether_radius = None;
            *max_sync_gap = None;
            *cadence = DualCadence::Both5;
            *goal_entries_to_bank = 2;
            *goal_quota_each = 4;
            *lives = 4;
            *choose_lead = true;
            *synergy = OtherYouSynergy::TwinSightline;
            *collision_rule = TwinCollisionRule::SwapGoals;
            *follow_steps = 3;
            *mentor_persona = false;
            *spent_reunion = false;
            *zero_death_burn_cards = 2;
            *muse_on_bank = true;
        }
        c
    };
    for (lbl, deck) in [
        ("w55-orbit/o5-muse-zerodeath-53-burn2-d29", 29u8),
        ("w55-orbit/o5-muse-zerodeath-53-burn2-d30", 30u8),
        ("w55-orbit/o5-muse-zerodeath-53-burn2-d31", 31u8),
    ] {
        cfgs.push(oy55_mk(lbl, deck));
    }

    // ---- 2. Shadow Hunt: S5 Bank-Time Stalker Stun + 1-Visit Instant Open Goals + Cozy R1 (4 cells) ----
    let sh55_mk = |lbl: &str, target: i16, deck: u8, torches: u8, s5_stun: bool| -> SoloConfig {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            hunter_motion,
            hunger_ambush,
            strike_severity,
            torches: t,
            target_points,
            goal_entries_to_bank,
            strike_relocation,
            stalker_signature,
            predator_mode,
            dare_bonus,
            open_goal_count,
            stalker_bounty,
            gaze_dare,
            stalker_stun_on_match,
        } = &mut c.archetype
        {
            *hunter_count = 1;
            *hunter_motion = HunterMotion::AlwaysOneHexToward;
            *hunger_ambush = false;
            *strike_severity = StrikeSeverity::OneTorchOnly;
            *t = torches;
            *target_points = target;
            *goal_entries_to_bank = 1;
            *strike_relocation = HunterRelocation::StayPutStun1;
            *stalker_signature = false;
            *predator_mode = ShadowPredatorMode::TheGaze;
            *dare_bonus = false;
            *open_goal_count = 3;
            *stalker_bounty = StalkerBountyMode::None;
            *gaze_dare = true;
            *stalker_stun_on_match = s5_stun;
        }
        c
    };
    cfgs.push(sh55_mk("w55-shadow/r1-s3-1entry-cozy-t9-d30-l4", 9, 30, 4, false));
    cfgs.push(sh55_mk("w55-shadow/s5-stalker-stun-1entry-t11-d30-l3", 11, 30, 3, true));
    cfgs.push(sh55_mk("w55-shadow/s5-stalker-stun-1entry-t11-d29-l3", 11, 29, 3, true));
    cfgs.push(sh55_mk("w55-shadow/s5-stalker-stun-1entry-t12-d30-l3", 12, 30, 3, true));

    // Matched 120-card CRN `#dead-cc` ablation on all 7 cells + `#no-muse` / `#no-stalker-stun` on all 6 Persona cells!
    let labels: Vec<String> = cfgs.iter().map(|c| c.label.clone()).collect();
    for lbl in &labels {
        if let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned() {
            c.label = format!("{lbl}#dead-cc");
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "dead-charm-command-120".into(),
            });
        }
        if lbl.starts_with("w55-orbit/o5-muse-")
            && let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned()
        {
            c.label = format!("{lbl}#no-muse");
            c.is_control = true;
            if let SoloArchetypeConfig::TheOtherYou { muse_on_bank, .. } = &mut c.archetype {
                *muse_on_bank = false;
            }
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "no-muse".into(),
            });
        }
        if lbl.starts_with("w55-shadow/s5-stalker-stun-")
            && let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned()
        {
            c.label = format!("{lbl}#no-stalker-stun");
            c.is_control = true;
            if let SoloArchetypeConfig::ShadowHunt {
                stalker_stun_on_match,
                ..
            } = &mut c.archetype
            {
                *stalker_stun_on_match = false;
            }
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "no-stalker-stun".into(),
            });
        }
    }

    (cfgs, ablations)
}

/// Wave-5/5.5 Final Crowned Champions & 3-Rung Ladders Neural Eval Matrix (`--matrix wave5-final`):
/// 16 base configs (`v7-*` labels matching `LLLab` UI `solo-v7-final.sqlite`) + 16 `#dead-cc` +
/// 5 signature-mechanic CRN ablations = 37 cells!
#[must_use]
pub fn build_wave5_final_matrix() -> (Vec<SoloConfig>, Vec<AblationPair>) {
    let mut cfgs = Vec::new();
    let mut ablations = Vec::new();

    // ---- 1. Shadow Hunt (`v7-shadow/` — 5 cells) ----
    let sh_mk = |lbl: &str, entries: u8, target: i16, deck: u8, torches: u8, s5_stun: bool| -> SoloConfig {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            hunter_motion,
            hunger_ambush,
            strike_severity,
            torches: t,
            target_points,
            goal_entries_to_bank,
            strike_relocation,
            stalker_signature,
            predator_mode,
            dare_bonus,
            open_goal_count,
            stalker_bounty,
            gaze_dare,
            stalker_stun_on_match,
        } = &mut c.archetype
        {
            *hunter_count = 1;
            *hunter_motion = HunterMotion::AlwaysOneHexToward;
            *hunger_ambush = false;
            *strike_severity = StrikeSeverity::OneTorchOnly;
            *t = torches;
            *target_points = target;
            *goal_entries_to_bank = entries;
            *strike_relocation = HunterRelocation::StayPutStun1;
            *stalker_signature = false;
            *predator_mode = ShadowPredatorMode::TheGaze;
            *dare_bonus = false;
            *open_goal_count = 3;
            *stalker_bounty = StalkerBountyMode::None;
            *gaze_dare = true;
            *stalker_stun_on_match = s5_stun;
        }
        c
    };
    cfgs.push(sh_mk("v7-shadow/r1-s3-1entry-cozy-t9-d30-l4", 1, 9, 30, 4, false));
    cfgs.push(sh_mk("v7-shadow/r2-s5-1entry-t11-d30-l3", 1, 11, 30, 3, true));
    cfgs.push(sh_mk("v7-shadow/r3-s5-1entry-t12-d30-l3", 1, 12, 30, 3, true));
    cfgs.push(sh_mk("v7-shadow/alt-s5-2entry-t11-d30-l3", 2, 11, 30, 3, true));
    cfgs.push(sh_mk("v7-shadow/alt-s3-s2-1entry-t9-d30-l3", 1, 9, 30, 3, false));

    // ---- 2. Auditor's Spotlight (`v7-rival/` — 3 cells) ----
    let rw_mk = |lbl: &str, erosion: ErosionRule, win_t: u8, riv_t: u8, deck: u8| -> SoloConfig {
        let mut c = SoloConfig::usurpers_wake_baseline();
        c.label = lbl.into();
        c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
        c.common.erosion = erosion;
        c.common.restless_labyrinth = true;
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        if let SoloArchetypeConfig::UsurpersWake {
            market_width,
            claim_cap_per_turn,
            obsession,
            coup,
            rival_starting_claims,
            rival_board_mode,
            auditor_spotlight,
            win_race_target,
            rival_race_target,
            restless_burn_cards,
            ..
        } = &mut c.archetype
        {
            *market_width = 3;
            *claim_cap_per_turn = Some(1);
            *obsession = UsurperObsession::FixedRedirectDenyStun;
            *coup = UsurperCoupRule::None;
            *rival_starting_claims = 0;
            *rival_board_mode = RivalBoardMode::ClockworkAdvanceGapPause;
            *auditor_spotlight = true;
            *win_race_target = Some(win_t);
            *rival_race_target = Some(riv_t);
            *restless_burn_cards = 2;
        }
        c
    };
    cfgs.push(rw_mk("v7-rival/r1-intact-cozy-burn2-t11-r6-d32", ErosionRule::None, 11, 6, 32));
    cfgs.push(rw_mk("v7-rival/r2-r4-moatpause-burn2-t12-r5-d30", ErosionRule::WakeCollapse, 12, 5, 30));
    cfgs.push(rw_mk("v7-rival/r3-r4-moatpause-burn2-t12-r4-d30", ErosionRule::WakeCollapse, 12, 4, 30));

    // ---- 3. The Grand Tour (`v7-patron/` — 4 cells) ----
    let pt_mk = |lbl: &str, target: i16, deck: u8, diva: bool, taste: bool| -> SoloConfig {
        let mut c = SoloConfig::patron_tour_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        c.common.erosion = ErosionRule::None;
        if let SoloArchetypeConfig::PatronTour {
            open_commissions,
            target_points,
            motion,
            scoring,
            taste_persona,
            taste_bonus_pts,
            restless_burn_cards,
            diva_selfie,
            ..
        } = &mut c.archetype
        {
            *open_commissions = 3;
            *target_points = target;
            *motion = PatronMotion::WanderingCelebrity;
            *scoring = PatronScoring::DistanceScaled { cap: 3 };
            *taste_persona = taste;
            *taste_bonus_pts = 1;
            *restless_burn_cards = 2;
            *diva_selfie = diva;
        }
        c
    };
    cfgs.push(pt_mk("v7-patron/r1-panorama-cozy-t13-d32", 13, 32, false, false));
    cfgs.push(pt_mk("v7-patron/r2-panorama-diva-taste1-t14-d30", 14, 30, true, true));
    cfgs.push(pt_mk("v7-patron/r3-panorama-diva-taste1-t15-d30", 15, 30, true, true));
    cfgs.push(pt_mk("v7-patron/alt-panorama-diva-notaste-t13-d30", 13, 30, true, false));

    // ---- 4. Twin Sightline (`v7-orbit/` — 4 cells) ----
    let oy_mk = |lbl: &str, coll: TwinCollisionRule, burn: u8, lives: u8, deck: u8, muse: bool| -> SoloConfig {
        let mut c = SoloConfig::other_you_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        if let SoloArchetypeConfig::TheOtherYou {
            tether_radius,
            max_sync_gap,
            cadence,
            goal_entries_to_bank,
            goal_quota_each,
            lives: lv,
            choose_lead,
            synergy,
            collision_rule,
            follow_steps,
            mentor_persona,
            spent_reunion,
            zero_death_burn_cards,
            muse_on_bank,
        } = &mut c.archetype
        {
            *tether_radius = None;
            *max_sync_gap = None;
            *cadence = DualCadence::Both5;
            *goal_entries_to_bank = 2;
            *goal_quota_each = 4;
            *lv = lives;
            *choose_lead = true;
            *synergy = OtherYouSynergy::TwinSightline;
            *collision_rule = coll;
            *follow_steps = 3;
            *mentor_persona = false;
            *spent_reunion = false;
            *zero_death_burn_cards = burn;
            *muse_on_bank = muse;
        }
        c
    };
    cfgs.push(oy_mk("v7-orbit/r1-zerodeath-53-burn1-d34", TwinCollisionRule::SwapGoals, 1, 4, 34, false));
    cfgs.push(oy_mk("v7-orbit/r2-o5-muse-zerodeath-53-burn2-d30", TwinCollisionRule::SwapGoals, 2, 4, 30, true));
    cfgs.push(oy_mk("v7-orbit/r3-o5-muse-zerodeath-53-burn2-d29", TwinCollisionRule::SwapGoals, 2, 4, 29, true));
    cfgs.push(oy_mk("v7-orbit/alt-o5-muse-lives-53-d32-l3", TwinCollisionRule::LoseLife, 0, 3, 32, true));

    // Matched 120-card CRN `#dead-cc` on all 16 cells
    let labels: Vec<String> = cfgs.iter().map(|c| c.label.clone()).collect();
    for lbl in &labels {
        if let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned() {
            c.label = format!("{lbl}#dead-cc");
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "dead-charm-command-120".into(),
            });
        }
    }

    // 5 Collision-Free Signature-Mechanic Neural Ablations
    if let Some(mut c) = cfgs.iter().find(|x| x.label == "v7-shadow/r2-s5-1entry-t11-d30-l3").cloned() {
        c.label = "v7-shadow/r2-s5-1entry-t11-d30-l3#no-stalker-stun".into();
        c.is_control = true;
        if let SoloArchetypeConfig::ShadowHunt { stalker_stun_on_match, .. } = &mut c.archetype {
            *stalker_stun_on_match = false;
        }
        ablations.push(AblationPair {
            base_label: "v7-shadow/r2-s5-1entry-t11-d30-l3".into(),
            ablated: c,
            kind: "no-stalker-stun".into(),
        });
    }
    if let Some(mut c) = cfgs.iter().find(|x| x.label == "v7-rival/r3-r4-moatpause-burn2-t12-r4-d30").cloned() {
        c.label = "v7-rival/r3-r4-moatpause-burn2-t12-r4-d30#no-gappause".into();
        c.is_control = true;
        if let SoloArchetypeConfig::UsurpersWake { rival_board_mode, .. } = &mut c.archetype {
            *rival_board_mode = RivalBoardMode::ClockworkAdvance;
        }
        ablations.push(AblationPair {
            base_label: "v7-rival/r3-r4-moatpause-burn2-t12-r4-d30".into(),
            ablated: c,
            kind: "no-gap-pause".into(),
        });
    }
    if let Some(mut c) = cfgs.iter().find(|x| x.label == "v7-patron/alt-panorama-diva-notaste-t13-d30").cloned() {
        c.label = "v7-patron/alt-panorama-diva-notaste-t13-d30#no-diva".into();
        c.is_control = true;
        if let SoloArchetypeConfig::PatronTour { diva_selfie, .. } = &mut c.archetype {
            *diva_selfie = false;
        }
        ablations.push(AblationPair {
            base_label: "v7-patron/alt-panorama-diva-notaste-t13-d30".into(),
            ablated: c,
            kind: "no-diva-selfie".into(),
        });
    }
    if let Some(mut c) = cfgs.iter().find(|x| x.label == "v7-patron/r3-panorama-diva-taste1-t15-d30").cloned() {
        c.label = "v7-patron/r3-panorama-diva-taste1-t15-d30#no-taste".into();
        c.is_control = true;
        if let SoloArchetypeConfig::PatronTour { taste_persona, .. } = &mut c.archetype {
            *taste_persona = false;
        }
        ablations.push(AblationPair {
            base_label: "v7-patron/r3-panorama-diva-taste1-t15-d30".into(),
            ablated: c,
            kind: "no-taste-persona".into(),
        });
    }
    if let Some(mut c) = cfgs.iter().find(|x| x.label == "v7-orbit/r2-o5-muse-zerodeath-53-burn2-d30").cloned() {
        c.label = "v7-orbit/r2-o5-muse-zerodeath-53-burn2-d30#no-muse".into();
        c.is_control = true;
        if let SoloArchetypeConfig::TheOtherYou { muse_on_bank, .. } = &mut c.archetype {
            *muse_on_bank = false;
        }
        ablations.push(AblationPair {
            base_label: "v7-orbit/r2-o5-muse-zerodeath-53-burn2-d30".into(),
            ablated: c,
            kind: "no-muse".into(),
        });
    }

    (cfgs, ablations)
}
