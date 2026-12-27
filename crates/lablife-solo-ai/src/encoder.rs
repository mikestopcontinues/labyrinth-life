use lablife_core::TileType;
use lablife_rules::graph::{
    card_outer_portal_mask, resolve_outer_neighbor, rotate_portal_mask,
    step_explorer_with_overlay2, BoardOverlay2, BoardOverlayEntry, StepOutcome,
};
use lablife_rules::hex::{hex_distance, neighbor_coord, opposite_edge, ALL_EDGES};
use lablife_rules::types::{CardId, ExplorerState, Facing, HexCoord, Portal, Power};
use lablife_solo::board::{
    explorer_sightline_edge, is_on_sightline, is_on_sightline_with_overlay,
    predict_next_sightline_ray_with_overlay, sightline_ray,
};
use lablife_solo::config::{
    ArithmeticContractLaw, ArithmeticPhilosophyMode, ArithmeticSubMode, ArithmeticVerbSet,
    BoardGeometry, CasingBonus, CharmCommandTreatment, ClockCoupling, DefenseSlot, DualCadence,
    ErosionRule, ExtractionZone, FerryValidation, GateRing, HeistSubMode, HunterMotion,
    HunterRelocation, NextDestRule, OtherYouSynergy, OuroborosReward, OverpayPenalty,
    PatronMotion, PatronScoring, RivalBoardMode, RivalMotion, RivalSanctuaryMode,
    ShadowPredatorMode, SoloArchetypeConfig, SoloConfig, SoloLuckMode, StalkerBountyMode,
    StrikeSeverity, TwinCollisionRule, UsurperCoupRule, UsurperObsession,
};
use lablife_solo::engine::{get_actor_explorer, is_power_live};
use lablife_solo::modes::{lead_actor, objective_anchors};
use lablife_solo::types::{
    ArchetypeState, MarketTarget, MoveKind, SoloAction, SoloActor, SoloPhase, SoloState,
};

/// Fixed tensor dimensions matching 2P–6P `lablife-ai` / Metal GPU `FastNet`.
pub const RULE_DIM: usize = 64;
pub const STATE_DIM: usize = 384;
/// Concatenated `[rule_64 || state_384]` input width for `SoloNet` / `SoloFastNet` (`LLNN` / `SLZ2`).
pub const INPUT_DIM: usize = RULE_DIM + STATE_DIM;
pub const ACTION_DIM: usize = 112;
pub const MAX_CANDIDATE_ACTIONS: usize = 64;

/// Declarative schema fingerprint for the 1P Solo `AlphaZero` encoder (`LLNN` / `LLRB`).
pub const SOLO_ENCODER_SCHEMA: lablife_nn::FeatureSchema = lablife_nn::FeatureSchema::new(
    7,
    &[
        lablife_nn::FeatureGroup {
            name: "solo_rule_film",
            len: RULE_DIM,
        },
        lablife_nn::FeatureGroup {
            name: "solo_state_body",
            len: STATE_DIM,
        },
        lablife_nn::FeatureGroup {
            name: "solo_action_token",
            len: ACTION_DIM,
        },
    ],
);
pub const SOLO_ENCODER_HASH: u64 = SOLO_ENCODER_SCHEMA.schema_hash();

/// Encodes `SoloConfig` into a fixed `RULE_DIM = 64` feature vector.
pub fn encode_solo_rule_features(cfg: &SoloConfig) -> [f32; RULE_DIM] {
    let mut out = [0.0f32; RULE_DIM];
    // [0..8]: archetype one-hot (8 archetypes incl. Wave-3 PatronTour at slot 7!)
    let arch_idx = match cfg.archetype {
        SoloArchetypeConfig::TheOtherYou { .. } => 0,
        SoloArchetypeConfig::ShadowHunt { .. } => 1,
        SoloArchetypeConfig::DevilsArithmetic { .. } => 2,
        SoloArchetypeConfig::NoHonorAmongThieves { .. } => 3,
        SoloArchetypeConfig::UsurpersWake { .. } => 4,
        SoloArchetypeConfig::TheFerryman { .. } => 5,
        SoloArchetypeConfig::OuroborosHex { .. } => 6,
        SoloArchetypeConfig::PatronTour { .. } => 7,
    };
    out[arch_idx] = 1.0;

    // [8..13]: Charm/Command treatment (5 variants incl. DeadCharmCommand)
    out[8 + match cfg.common.charm_command {
        CharmCommandTreatment::VerbatimPawn => 0,
        CharmCommandTreatment::ModeVerb => 1,
        CharmCommandTreatment::CursedSelf => 2,
        CharmCommandTreatment::DeadCharmCommand => 3,
        CharmCommandTreatment::StripDeck91 => 4,
    }] = 1.0;

    // [13..17]: Erosion rule
    out[13 + match cfg.common.erosion {
        ErosionRule::None => 0,
        ErosionRule::WakeCollapse => 1,
        ErosionRule::RemoveGoalMatching => 2,
        ErosionRule::RemoveAnyUninhabited => 3,
    }] = 1.0;

    // [17..19]: Defense slot
    out[17 + match cfg.common.defense_slot {
        DefenseSlot::Sanctuary => 0,
        DefenseSlot::KnowHow => 1,
    }] = 1.0;

    // [19..23]: Board geometry
    out[19 + match cfg.common.board {
        BoardGeometry::OpenTable => 0,
        BoardGeometry::ArenaR2 => 1,
        BoardGeometry::PlaymatR3Pm9 => 2,
        BoardGeometry::PlaymatR3Pm18 => 3,
    }] = 1.0;

    // [23..32]: Clock, turn order, luck mode & core flags (no Wave-1 config collisions!)
    out[23] = match cfg.common.clock {
        ClockCoupling::DeckAsClock { deck_size } => f32::from(deck_size) / 60.0,
        ClockCoupling::SeparateClock { clock_turns } => f32::from(clock_turns) / 30.0,
    };
    out[24] = f32::from(matches!(cfg.common.clock, ClockCoupling::DeckAsClock { .. }));
    out[25] = f32::from(cfg.common.restless_labyrinth);
    out[26] = cfg.common.greed_chain_limit.map_or(1.0, |g| f32::from(g) / 4.0);
    out[27 + match cfg.common.turn_order {
        lablife_rules::types::TurnOrderMode::PlayThenMove => 0,
        lablife_rules::types::TurnOrderMode::MoveThenPlay => 1,
        lablife_rules::types::TurnOrderMode::ChoicePerTurn => 2,
    }] = 1.0;
    out[30] = match cfg.common.luck_mode {
        SoloLuckMode::Draw2Keep3ReturnBottom => 0.0,
        SoloLuckMode::TopDeckPower => 0.5,
        SoloLuckMode::DiscardAndDraw => 1.0,
    };
    out[31] = f32::from(cfg.common.starting_flower);

    // [32..52]: Complete archetype scalars & sub-mode discriminators
    match &cfg.archetype {
        SoloArchetypeConfig::TheOtherYou {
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
        } => {
            out[32] = tether_radius.map_or(0.0, |r| f32::from(r) / 6.0);
            out[33] = max_sync_gap.map_or(0.0, |g| f32::from(g) / 3.0);
            out[34] = f32::from(*goal_entries_to_bank) / 5.0;
            out[35] = f32::from(*goal_quota_each) / 6.0;
            out[36] = f32::from(*lives) / 5.0;
            out[37 + match cadence {
                DualCadence::Both5 => 0,
                DualCadence::Both4 => 1,
                DualCadence::Alternate => 2,
            }] = 1.0;
            // Disambiguate `None` vs `Some(0)` cleanly (Audit Loop 3 M3).
            out[40] = f32::from(tether_radius.is_none());
            out[41] = f32::from(max_sync_gap.is_none());
            // Wave-2 orthogonal rule bits [43..48]
            out[43] = f32::from(*choose_lead);
            out[44] = f32::from(*synergy == OtherYouSynergy::HarmonicOrbit);
            out[45] = f32::from(*synergy == OtherYouSynergy::InHarmony);
            out[46] = f32::from(*synergy == OtherYouSynergy::BandEcho);
            out[47] = f32::from(*collision_rule == TwinCollisionRule::SwapGoals);
            // Wave-3 orthogonal rule bits [48..51] (Wave-2 defaults emit 0.0 for solo-v5 parity!)
            out[48] = f32::from(5u8.saturating_sub(*follow_steps)) / 2.0;
            out[49] = f32::from(*mentor_persona);
            out[50] = f32::from(*spent_reunion);
            // Wave-4/5 orthogonal rule bits [51..55] (legacy Wave-2/3/3.5 emit exact 0.0!)
            out[51] = f32::from(*synergy == OtherYouSynergy::CrossTwinResonance);
            out[52] = f32::from(*synergy == OtherYouSynergy::TwinSightline);
            out[53] = f32::from(*zero_death_burn_cards) / 4.0;
            out[54] = f32::from(*muse_on_bank);
        }
        SoloArchetypeConfig::ShadowHunt {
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
        } => {
            out[32] = f32::from(*hunter_count) / 2.0;
            out[33] = f32::from(*hunger_ambush);
            out[34] = f32::from(*torches) / 5.0;
            out[35] = f32::from(*target_points) / 24.0;
            out[36] = f32::from(*goal_entries_to_bank) / 5.0;
            out[37] = match hunter_motion {
                HunterMotion::PathFollow { .. } => 0.0,
                HunterMotion::WallPhaseHalfPerTurn => 0.5,
                HunterMotion::LoudTriggeredOneHex
                | HunterMotion::AlwaysOneHexToward
                | HunterMotion::ScoreTriggeredOneHex
                | HunterMotion::ClockworkPursue => 1.0,
            };
            // Keep [38..41] bit-identical to Wave-2 (NEVER touch [41] quiet_steps!); Wave-3 severities use [50..52]!
            match strike_severity {
                StrikeSeverity::OneTorchMinus1 => out[38] = 1.0,
                StrikeSeverity::OneTorchBurn2Cards => out[39] = 1.0,
                StrikeSeverity::InstantLoss => out[40] = 1.0,
                StrikeSeverity::OneTorchOnly => out[50] = 1.0,
                StrikeSeverity::OneTorchBurn1Card => out[51] = 1.0,
            }
            if let HunterMotion::PathFollow {
                quiet_steps,
                surge_steps,
            } = hunter_motion
            {
                out[41] = f32::from(*quiet_steps) / 8.0;
                out[42] = f32::from(*surge_steps) / 8.0;
            }
            // Wave-2 orthogonal rule bits [43..50]
            out[43] = f32::from(*strike_relocation == HunterRelocation::ClosestMinDist3);
            out[44] = f32::from(*strike_relocation == HunterRelocation::StayPutStun1);
            out[45] = f32::from(*stalker_signature);
            out[46] = f32::from(*predator_mode == ShadowPredatorMode::BloodScent);
            out[47] = f32::from(*predator_mode == ShadowPredatorMode::BloodScentGoalProwl);
            out[48] = f32::from(*predator_mode == ShadowPredatorMode::TheGaze);
            out[49] = f32::from(*dare_bonus);
            // Wave-3 orthogonal rule bits [52..55] (Wave-2 defaults emit 0.0 for solo-v5 parity!)
            out[52] = f32::from(open_goal_count.saturating_sub(1)) / 2.0;
            out[53] = f32::from(*stalker_bounty == StalkerBountyMode::AnyBank);
            out[54] = f32::from(*stalker_bounty == StalkerBountyMode::DareOnly);
            // Wave-4/4.5/5 orthogonal rule bits [55..60] (legacy Wave-2/3/3.5 emit exact 0.0!)
            out[55] = f32::from(*hunter_motion == HunterMotion::AlwaysOneHexToward);
            out[56] = f32::from(*hunter_motion == HunterMotion::ScoreTriggeredOneHex);
            out[57] = f32::from(*gaze_dare);
            out[58] = f32::from(*hunter_motion == HunterMotion::ClockworkPursue);
            out[59] = f32::from(*stalker_stun_on_match);
        }
        SoloArchetypeConfig::DevilsArithmetic {
            sub_mode,
            tribute_split,
            overpay_penalty,
            philosophy_mode,
            lives,
            contradiction_target,
            contract_law,
            verb_set,
            seal_dividend,
        } => {
            out[32] = f32::from(tribute_split[0]) / 8.0;
            out[33] = f32::from(tribute_split[1]) / 8.0;
            out[34] = f32::from(tribute_split[2]) / 8.0;
            out[35] = f32::from(*lives) / 5.0;
            out[36] = f32::from(*contradiction_target) / 6.0;
            out[37] = f32::from(*sub_mode == ArithmeticSubMode::ContradictionRotate);
            out[38] = f32::from(*overpay_penalty == OverpayPenalty::InstantLoss);
            out[39] = f32::from(
                *philosophy_mode == ArithmeticPhilosophyMode::PermuteTwoContractsKeepCounts,
            );
            // Wave-2 orthogonal rule bits [43..50]
            out[43] = f32::from(*contract_law == ArithmeticContractLaw::FinePrint);
            out[44] = f32::from(*contract_law == ArithmeticContractLaw::AscendingSeal);
            out[45] = f32::from(*contract_law == ArithmeticContractLaw::LowestMonopoly);
            out[46] = f32::from(*overpay_penalty == OverpayPenalty::SoftReopen);
            out[47] = f32::from(*verb_set == ArithmeticVerbSet::MuteAndSwapContracts);
            out[48] = f32::from(*verb_set == ArithmeticVerbSet::LockPowerAndTransferTribute);
            out[49] = f32::from(*seal_dividend);
        }
        SoloArchetypeConfig::NoHonorAmongThieves {
            sub_mode,
            bank_target,
            escapes,
            lives,
            casing_bonus,
            extraction_zone,
        } => {
            out[32] = f32::from(*bank_target) / 16.0;
            out[33] = f32::from(*escapes) / 5.0;
            out[34] = f32::from(*lives) / 4.0;
            out[35] = f32::from(*sub_mode == HeistSubMode::AbyssalWager);
            out[36] = f32::from(*extraction_zone == ExtractionZone::OriginReturn);
            out[37] = f32::from(*casing_bonus == CasingBonus::PeekTop2Reorder);
            out[38] = f32::from(*sub_mode == HeistSubMode::WatchmanSpotlight);
        }
        SoloArchetypeConfig::UsurpersWake {
            market_width,
            rival_motion,
            claim_cap_per_turn,
            rival_sanctuary,
            net_target,
            obsession,
            coup,
            rival_starting_claims,
            rival_board_mode,
            auditor_spotlight,
            win_race_target,
            rival_race_target,
            restless_burn_cards,
        } => {
            out[32] = f32::from(*market_width) / 4.0;
            out[33] = claim_cap_per_turn.map_or(0.0, |c| f32::from(c) / 4.0);
            out[34] = f32::from(*net_target) / 15.0;
            out[35 + match rival_motion {
                RivalMotion::Bounce => 0,
                RivalMotion::Cycle => 1,
                RivalMotion::DoubleOnSteal => 2,
            }] = 1.0;
            out[38] = f32::from(*rival_sanctuary == RivalSanctuaryMode::Freeze);
            out[39] = f32::from(claim_cap_per_turn.is_none());
            // Wave-2 orthogonal rule bits [43..51]
            out[43] = f32::from(*obsession == UsurperObsession::LivingObsession);
            out[44] = f32::from(*obsession == UsurperObsession::FixedRedirectDenyStun);
            match coup {
                UsurperCoupRule::None => {}
                UsurperCoupRule::SimpleCoup { target, margin } => {
                    out[45] = 1.0;
                    out[48] = f32::from(*target) / 15.0;
                    out[49] = f32::from(*margin) / 10.0;
                }
                UsurperCoupRule::DenialCoup { target, margin } => {
                    out[46] = 1.0;
                    out[48] = f32::from(*target) / 15.0;
                    out[49] = f32::from(*margin) / 10.0;
                }
                UsurperCoupRule::ConfirmedMargin { margin, turns } => {
                    out[47] = 1.0;
                    out[48] = f32::from(*turns) / 4.0;
                    out[49] = f32::from(*margin) / 10.0;
                }
            }
            out[50] = f32::from(*rival_starting_claims) / 3.0;
            // Wave-3 On-Maze Rival & Auditor Spotlight bits [51..59] (Wave-2 emits 0.0!)
            out[51] = f32::from(*rival_board_mode == RivalBoardMode::HexArrowSeek);
            out[52] = f32::from(*rival_board_mode == RivalBoardMode::ClockworkStep);
            out[53] = f32::from(*auditor_spotlight);
            out[54] = win_race_target.map_or(0.0, |t| f32::from(t) / 15.0);
            out[55] = f32::from(win_race_target.is_some());
            out[56] = rival_race_target.map_or(0.0, |t| f32::from(t) / 15.0);
            out[57] = f32::from(*rival_board_mode == RivalBoardMode::ClockworkAdvance);
            out[58] = f32::from(*rival_board_mode == RivalBoardMode::HexArrowSeekFast);
            out[59] = f32::from(*rival_board_mode == RivalBoardMode::ClockworkAdvanceGapPause);
            // Wave-5 delta-from-1 gated by restless_labyrinth (exact 0.0 on legacy Wave-2..4.5!).
            out[60] = if cfg.common.restless_labyrinth {
                f32::from(restless_burn_cards.saturating_sub(1)) / 2.0
            } else {
                0.0
            };
        }
        SoloArchetypeConfig::TheFerryman {
            min_separation,
            validation,
            next_destination,
            delivery_quota,
            travel_allowance,
        } => {
            out[32] = f32::from(*min_separation) / 5.0;
            out[33] = f32::from(*delivery_quota) / 6.0;
            out[34] = f32::from(*travel_allowance) / 8.0;
            out[35] = f32::from(*validation == FerryValidation::BothPowersAnyOrder);
            out[36 + match next_destination {
                NextDestRule::MandatoryPlacement => 0,
                NextDestRule::PreviousTurnPlacement => 1,
                NextDestRule::FarthestPlacementThisTurn => 2,
            }] = 1.0;
        }
        SoloArchetypeConfig::OuroborosHex {
            gate_ring,
            max_circuit_cards,
            goal_match_reward,
            lives,
            filter_single_exit_gates,
            allow_single_non_gate_revisit,
        } => {
            out[32] = f32::from(*max_circuit_cards) / 24.0;
            out[33] = f32::from(*lives) / 4.0;
            out[34] = f32::from(*filter_single_exit_gates);
            out[35] = f32::from(*allow_single_non_gate_revisit);
            out[36] = match gate_ring {
                GateRing::Radius2 => 0.0,
                GateRing::Radius2Midpoints => 0.5,
                GateRing::Radius3 => 1.0,
            };
            out[37 + match goal_match_reward {
                OuroborosReward::FreeRotate60 => 0,
                OuroborosReward::FreeRotateAny => 1,
                OuroborosReward::Draw1Discard1 => 2,
                OuroborosReward::None => 3,
            }] = 1.0;
        }
        SoloArchetypeConfig::PatronTour {
            open_commissions,
            target_points,
            motion,
            scoring,
            taste_persona,
            taste_bonus_pts,
            restless_burn_cards,
            diva_selfie,
        } => {
            out[32] = f32::from(*open_commissions) / 3.0;
            out[33] = f32::from(*target_points) / 16.0;
            out[34 + match motion {
                PatronMotion::Rotate60Cw => 0,
                PatronMotion::TurnAwayOnScore => 1,
                PatronMotion::WanderingCelebrity => 2,
            }] = 1.0;
            match scoring {
                PatronScoring::StrictSightline => out[37] = 1.0,
                PatronScoring::DualLens => out[38] = 1.0,
                PatronScoring::DistanceScaled { cap } => {
                    out[42] = 1.0;
                    out[45] = f32::from(*cap) / 5.0;
                }
                PatronScoring::ReverseLantern => out[43] = 1.0,
            }
            out[39] = f32::from(*taste_persona);
            // Wave-3.5 delta-from-default bits [40..42] (exact 0.0 on Wave-3 PatronTour configs!)
            out[40] = if *taste_persona {
                f32::from(taste_bonus_pts.saturating_sub(1)) / 2.0
            } else {
                0.0
            };
            out[41] = if cfg.common.restless_labyrinth {
                f32::from(restless_burn_cards.saturating_sub(1)) / 2.0
            } else {
                0.0
            };
            out[44] = f32::from(*diva_selfie);
        }
    }
    out
}

/// Computes `(positive_goal_mask, hazard_poison_mask, secondary_mask)` cleanly without conflating
/// distinct targets (fixes Carbon High's `encoder.rs` blocker!).
fn observable_target_masks(state: &SoloState) -> (u16, u16, u16) {
    match (&state.config.archetype, &state.mode) {
        (SoloArchetypeConfig::TheOtherYou { .. }, ArchetypeState::OtherYou(oy)) => {
            // Zero out a Spent Twin's Goal mask so heuristics immediately prioritize Reunion / sibling bank!
            let ma = if oy.spent_a {
                0
            } else {
                oy.goal_a.map_or(0, |id| state.card(id).power_mask())
            };
            let mb = if oy.spent_b {
                0
            } else {
                oy.goal_b.map_or(0, |id| state.card(id).power_mask())
            };
            (ma, 0, mb)
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                open_goal_count,
                goal_entries_to_bank,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => {
            let bank_blocked = *open_goal_count >= 2 && sh.banked_this_turn;
            let gm = sh
                .goals
                .iter()
                .enumerate()
                .filter(|&(i, _)| {
                    !bank_blocked
                        || sh.goal_hits.get(i).copied().unwrap_or(0)
                            < goal_entries_to_bank.saturating_sub(1)
                })
                .filter_map(|(_, g)| *g)
                .fold(0u16, |acc, id| acc | state.card(id).power_mask());
            let sec = if let Some(sp) = sh.stalker_persona {
                state.card(sp).power_mask()
            } else {
                state
                    .crossroads_cards
                    .iter()
                    .fold(0u16, |acc, &c| acc | state.card(c).power_mask())
            };
            (gm, 0, sec)
        }
        (
            SoloArchetypeConfig::DevilsArithmetic {
                sub_mode,
                contract_law,
                ..
            },
            ArchetypeState::DevilsArithmetic(da),
        ) => match sub_mode {
            ArithmeticSubMode::ExactTribute => {
                let mut seek = 0u16;
                let mut poison = 0u16;
                let mut fine_print_mask = 0u16;
                let min_open = if *contract_law == ArithmeticContractLaw::LowestMonopoly {
                    (0..3)
                        .filter(|&i| da.tribute_counts[i] > 0 && da.muted_slot != Some(i as u8))
                        .map(|i| da.tribute_counts[i])
                        .min()
                } else {
                    None
                };
                for i in 0..3 {
                    if da.muted_slot == Some(i as u8) {
                        continue;
                    }
                    let m = if let Some(tp) = da.turn_locked_power[i] {
                        tp.bit()
                    } else if da.tribute_counts[i] == 1
                        && *contract_law == ArithmeticContractLaw::FinePrint
                        && let Some(lp) = da.locked_power[i]
                    {
                        fine_print_mask |= lp.bit();
                        lp.bit()
                    } else {
                        state.card(da.contracts[i]).power_mask()
                    };
                    if da.tribute_counts[i] > 0 {
                        // Skip unpayable AscendingSeal 1-tribute slots and non-minimum LowestMonopoly stacks!
                        if *contract_law == ArithmeticContractLaw::AscendingSeal
                            && da.tribute_counts[i] == 1
                            && (0..i).any(|j| da.tribute_counts[j] > 0)
                        {
                            continue;
                        }
                        if let Some(mo) = min_open
                            && da.tribute_counts[i] != mo
                        {
                            continue;
                        }
                        seek |= m;
                    } else {
                        poison |= m;
                    }
                }
                if *contract_law == ArithmeticContractLaw::LowestMonopoly {
                    // Under LowestMonopoly, matching any open contract suppresses reopen on sealed contracts!
                    let any_open_mask = (0..3)
                        .filter(|&i| da.tribute_counts[i] > 0 && da.muted_slot != Some(i as u8))
                        .fold(0u16, |acc, i| acc | state.card(da.contracts[i]).power_mask());
                    poison &= !any_open_mask;
                }
                let sec = if fine_print_mask != 0 {
                    fine_print_mask
                } else {
                    state.card(da.contracts[0]).power_mask()
                };
                (seek, poison, sec)
            }
            ArithmeticSubMode::ContradictionRotate => {
                let seek = state.card(da.contracts[da.role_offset as usize]).power_mask();
                let gate = state
                    .card(da.contracts[((da.role_offset + 1) % 3) as usize])
                    .power_mask();
                let taboo = state
                    .card(da.contracts[((da.role_offset + 2) % 3) as usize])
                    .power_mask();
                (seek | gate, taboo, gate)
            }
        },
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode,
                bank_target,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) => {
            if *sub_mode == HeistSubMode::WatchmanSpotlight {
                let haul_mask = nh
                    .haul
                    .iter()
                    .fold(0u16, |acc, &c| acc | state.card(c).power_mask());
                if nh.stashed_this_turn {
                    return (0, 0, haul_mask);
                }
                let cash_pts = lablife_solo::modes::heist_watchman::satchel_cashout_points(
                    nh.haul.len(),
                );
                let can_win_now = nh.bank_points.saturating_add(cash_pts) >= *bank_target;
                let mut safe_vault = 0u16;
                let mut all_vault = 0u16;
                for &cid in nh.vault_slots.iter().flatten() {
                    let cm = state.card(cid).power_mask();
                    all_vault |= cm;
                    if (cm & haul_mask) == 0 && nh.haul.len() < 3 && !can_win_now {
                        safe_vault |= cm;
                    }
                }
                let bust_vault = all_vault & !safe_vault;
                return (safe_vault, bust_vault, haul_mask);
            }
            let gm = nh.goal.map_or(0, |id| state.card(id).power_mask());
            let concealed = nh.concealed_power.map_or(0u16, Power::bit);
            let poison = match sub_mode {
                HeistSubMode::HaulExtraction => {
                    nh.haul
                        .iter()
                        .fold(0u16, |acc, &c| acc | state.card(c).power_mask())
                        & !concealed
                }
                HeistSubMode::AbyssalWager => {
                    if nh.delve >= 3 && !state.is_sanctuary_active() {
                        state
                            .board
                            .get(&state.explorer.pos.coord)
                            .map_or(0, |p| state.card(p.card_id).power_mask())
                            & !concealed
                    } else {
                        0
                    }
                }
                HeistSubMode::WatchmanSpotlight => 0,
            };
            (gm, poison, concealed)
        }
        (
            SoloArchetypeConfig::UsurpersWake { obsession, .. },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            let mut open_mask = 0u16;
            for (i, slot) in uw.slots.iter().enumerate() {
                if !uw.protected_this_turn[i]
                    && let Some(cid) = slot
                {
                    open_mask |= state.card(*cid).power_mask();
                }
            }
            let obs_card = match obsession {
                UsurperObsession::LivingObsession => {
                    uw.rival_claimed.last().copied().or(uw.usurper_persona)
                }
                UsurperObsession::FixedRedirectDenyStun => uw.usurper_persona,
                UsurperObsession::None => None,
            };
            let sec_mask = if let Some(oc) = obs_card {
                state.card(oc).power_mask()
            } else {
                uw.slots
                    .get(uw.rival_slot as usize)
                    .and_then(|s| *s)
                    .map_or(0, |cid| state.card(cid).power_mask())
            };
            (open_mask, 0, sec_mask)
        }
        (SoloArchetypeConfig::TheFerryman { .. }, ArchetypeState::Ferryman(f)) => {
            let mut need = 0u16;
            if let Some(gid) = f.goal {
                let p = state.card(gid).powers;
                if (f.validation_mask & 0b01) == 0 {
                    need |= p[0].bit();
                }
                if (f.validation_mask & 0b10) == 0 {
                    need |= p[1].bit();
                }
            }
            let full = f.goal.map_or(0, |id| state.card(id).power_mask());
            (need, 0, full)
        }
        (SoloArchetypeConfig::OuroborosHex { .. }, ArchetypeState::Ouroboros(ob)) => {
            let gm = ob.goal.map_or(0, |id| state.card(id).power_mask());
            (gm, 0, 0)
        }
        (SoloArchetypeConfig::PatronTour { .. }, ArchetypeState::PatronTour(pt)) => {
            let cm = pt
                .commissions
                .iter()
                .flatten()
                .fold(0u16, |acc, &id| acc | state.card(id).power_mask());
            let sec = pt.taste_persona.map_or(0, |tp| state.card(tp).power_mask());
            (cm, 0, sec)
        }
        _ => (0, 0, 0),
    }
}

/// Returns the primary geometric navigation destination for spatial solo archetypes.
fn primary_nav_target(state: &SoloState) -> Option<HexCoord> {
    match (&state.config.archetype, &state.mode) {
        (_, ArchetypeState::Ferryman(f)) => Some(if f.carrying {
            f.dest_coord
        } else {
            f.passenger_coord
        }),
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode: HeistSubMode::WatchmanSpotlight,
                bank_target,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) => {
            let cash_pts =
                lablife_solo::modes::heist_watchman::satchel_cashout_points(nh.haul.len());
            (nh.haul.len() >= 2 || nh.bank_points.saturating_add(cash_pts) >= *bank_target)
                .then_some(HexCoord::ORIGIN)
        }
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                extraction_zone: ExtractionZone::OriginReturn,
                ..
            },
            ArchetypeState::NoHonor(_),
        ) => Some(HexCoord::ORIGIN),
        (_, ArchetypeState::OtherYou(oy)) => Some(if oy.lead_is_a {
            oy.partner.pos.coord
        } else {
            state.explorer.pos.coord
        }),
        (_, ArchetypeState::Ouroboros(ob)) => ob
            .gate_coords
            .iter()
            .copied()
            .min_by_key(|&g| hex_distance(state.explorer.pos.coord, g)),
        (_, ArchetypeState::PatronTour(pt)) => {
            if matches!(
                state.config.archetype,
                SoloArchetypeConfig::PatronTour {
                    scoring: PatronScoring::ReverseLantern,
                    ..
                }
            ) {
                return Some(pt.patron.pos.coord);
            }
            let exp_c = state.explorer.pos.coord;
            let comm_mask = pt
                .commissions
                .iter()
                .flatten()
                .fold(0u16, |acc, &id| acc | state.card(id).power_mask());
            let (ray, ext) = sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge);
            // Prefer nearest Commission-matching hex inside Patron's Sightline ray, else nearest ray hex / extension!
            ray.as_slice()
                .iter()
                .copied()
                .filter(|&c| {
                    state
                        .board
                        .get(&c)
                        .is_some_and(|p| (state.card(p.card_id).power_mask() & comm_mask) != 0)
                })
                .min_by_key(|&c| hex_distance(exp_c, c))
                .or_else(|| {
                    ray.as_slice()
                        .iter()
                        .copied()
                        .min_by_key(|&c| hex_distance(exp_c, c))
                })
                .or(ext)
                .or(Some(pt.patron.pos.coord))
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                auditor_spotlight: true,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            if let Some(rp) = uw.rival_pawn {
                let exp_c = state.explorer.pos.coord;
                let open_mask = uw
                    .slots
                    .iter()
                    .flatten()
                    .fold(0u16, |acc, &id| acc | state.card(id).power_mask());
                let (ray, _) = sightline_ray(&state.board, rp.pos.coord, uw.rival_edge);
                ray.as_slice()
                    .iter()
                    .copied()
                    .filter(|&c| {
                        state
                            .board
                            .get(&c)
                            .is_some_and(|p| (state.card(p.card_id).power_mask() & open_mask) != 0)
                    })
                    .min_by_key(|&c| hex_distance(exp_c, c))
            } else {
                None
            }
        }
        (
            _,
            ArchetypeState::ShadowHunt(_)
            | ArchetypeState::DevilsArithmetic(_)
            | ArchetypeState::UsurpersWake(_)
            | ArchetypeState::NoHonor(_),
        ) => None,
    }
}

/// Counts outer portals on `coord` (with rotated outer portal mask `wmask`) that face an empty,
/// in-bounds neighbor cell (open expandable maze frontier!).
fn open_frontier_portals_on(state: &SoloState, coord: HexCoord, wmask: u8) -> u8 {
    let playmat = state.config.common.board.playmat_spec();
    let radius = state.config.common.board.board_radius_limit();
    let mut open = 0u8;
    for e in ALL_EDGES {
        if (wmask & (1u8 << e)) == 0 {
            continue;
        }
        let (nc, _) = resolve_outer_neighbor(coord, e, playmat);
        if !state.board.contains_key(&nc)
            && radius.is_none_or(|r| hex_distance(HexCoord::ORIGIN, nc) <= r)
        {
            open += 1;
        }
    }
    open
}

/// Computes global maze health across the entire board in ONE pass:
/// `(open_frontier_portals, connected_portal_pairs, goal_matching_cards, poison_matching_cards, min_frontier_dist_to_target)`.
fn compute_board_maze_health(
    state: &SoloState,
    pos_mask: u16,
    poison_mask: u16,
    frontier_target: Option<HexCoord>,
) -> (u16, u16, u16, u16, u8) {
    let playmat = state.config.common.board.playmat_spec();
    let radius = state.config.common.board.board_radius_limit();
    let mut open_frontier = 0u16;
    let mut connected_dir_edges = 0u16;
    let mut goal_cards = 0u16;
    let mut poison_cards = 0u16;
    let mut best_fr_dist = 12i16;
    for placed in state.board.values() {
        let cm = state.card(placed.card_id).power_mask();
        if (cm & pos_mask) != 0 {
            goal_cards += 1;
        }
        if (cm & poison_mask) != 0 {
            poison_cards += 1;
        }
        let wmask =
            rotate_portal_mask(card_outer_portal_mask(&state.cards, placed.card_id), placed.rotation);
        for e in ALL_EDGES {
            if (wmask & (1u8 << e)) == 0 {
                continue;
            }
            let (nc, opp_e) = resolve_outer_neighbor(placed.coord, e, playmat);
            if let Some(nbr) = state.board.get(&nc) {
                let nmask = rotate_portal_mask(
                    card_outer_portal_mask(&state.cards, nbr.card_id),
                    nbr.rotation,
                );
                if (nmask & (1u8 << opp_e)) != 0 {
                    connected_dir_edges += 1;
                }
            } else if radius.is_none_or(|r| hex_distance(HexCoord::ORIGIN, nc) <= r) {
                open_frontier += 1;
                if let Some(ft) = frontier_target {
                    best_fr_dist = best_fr_dist.min(hex_distance(nc, ft));
                }
            }
        }
    }
    (
        open_frontier,
        connected_dir_edges / 2,
        goal_cards,
        poison_cards,
        best_fr_dist.clamp(0, 12) as u8,
    )
}

/// Zero-alloc bounded BFS (`d <= 12`) over placed board cards (with optional `BoardOverlay2`)
/// through matching outer portal pairs.
fn board_bfs_portal_dist_with_overlay(
    state: &SoloState,
    overlay: BoardOverlay2,
    src: HexCoord,
    dst: HexCoord,
) -> Option<u8> {
    if src == dst {
        return Some(0);
    }
    if overlay.resolve(&state.board, src).is_none() || overlay.resolve(&state.board, dst).is_none() {
        return None;
    }
    let playmat = state.config.common.board.playmat_spec();
    let mut visited = [HexCoord::ORIGIN; 128];
    let mut vlen = 1usize;
    visited[0] = src;
    let mut queue = [(HexCoord::ORIGIN, 0u8); 128];
    let mut head = 0usize;
    let mut tail = 1usize;
    queue[0] = (src, 0);
    while head < tail {
        let (curr, d) = queue[head];
        head += 1;
        if d >= 12 {
            continue;
        }
        let Some((cid, rot)) = overlay.resolve(&state.board, curr) else {
            continue;
        };
        let wmask = rotate_portal_mask(card_outer_portal_mask(&state.cards, cid), rot);
        for e in ALL_EDGES {
            if (wmask & (1u8 << e)) == 0 {
                continue;
            }
            let (nc, opp_e) = resolve_outer_neighbor(curr, e, playmat);
            if visited[..vlen].contains(&nc) {
                continue;
            }
            let Some((ncid, nrot)) = overlay.resolve(&state.board, nc) else {
                continue;
            };
            let nmask = rotate_portal_mask(card_outer_portal_mask(&state.cards, ncid), nrot);
            if (nmask & (1u8 << opp_e)) == 0 {
                continue;
            }
            if nc == dst {
                return Some(d + 1);
            }
            if vlen < visited.len() && tail < queue.len() {
                visited[vlen] = nc;
                vlen += 1;
                queue[tail] = (nc, d + 1);
                tail += 1;
            }
        }
    }
    None
}

/// Zero-alloc bounded BFS (`d <= 12`) over placed board cards through matching outer portal pairs.
fn board_bfs_portal_dist(state: &SoloState, src: HexCoord, dst: HexCoord) -> Option<u8> {
    board_bfs_portal_dist_with_overlay(state, BoardOverlay2::None, src, dst)
}

/// Exact `PatronTour` Commission + Panorama (`DistanceScaled`) + Taste score (`0..=5`) for a card
/// with power mask `card_mask` sitting at Sightline distance `dist >= 1`.
fn patron_commission_pts_at_dist(
    state: &SoloState,
    pt: &lablife_solo::types::PatronTourState,
    scoring: PatronScoring,
    taste_bonus_pts: u8,
    patron_mask: u16,
    card_mask: u16,
    dist: u8,
) -> u8 {
    let taste_mask = pt.taste_persona.map_or(0u16, |tp| state.card(tp).power_mask());
    let mut best = 0u8;
    for &comm_id in pt.commissions.iter().flatten() {
        let c_m = state.card(comm_id).power_mask();
        if (card_mask & c_m) == 0 {
            continue;
        }
        let is_dual = scoring == PatronScoring::DualLens
            && (patron_mask & c_m) != 0
            && ((card_mask | patron_mask) & c_m) == c_m;
        let base = match scoring {
            PatronScoring::StrictSightline | PatronScoring::ReverseLantern => {
                if dist >= 2 { 2u8 } else { 1u8 }
            }
            PatronScoring::DualLens => {
                if is_dual {
                    3u8
                } else if dist >= 2 {
                    2u8
                } else {
                    1u8
                }
            }
            PatronScoring::DistanceScaled { cap } => dist.min(cap).max(1),
        };
        let is_taste = taste_mask != 0 && (c_m & taste_mask) != 0;
        best = best.max(base + if is_taste { taste_bonus_pts } else { 0 });
    }
    best.min(5)
}

/// Evaluates the highest Panorama+Taste Commission score (`0..=5`) on a Patron Sightline ray slice
/// `ray` (`dist = 1..`) plus Explorer's `board_bfs_portal_dist` to that best matching hex,
/// optionally excluding `skip_coord` (e.g. a hex Diva Selfie will eat at end of turn!).
fn patron_ray_best_pts_and_bfs(
    state: &SoloState,
    pt: &lablife_solo::types::PatronTourState,
    scoring: PatronScoring,
    taste_bonus_pts: u8,
    pos_mask: u16,
    ray: &[HexCoord],
    skip_coord: Option<HexCoord>,
) -> (u8, Option<u8>) {
    let pc = pt.patron.pos.coord;
    let exp_c = state.explorer.pos.coord;
    let patron_mask = state
        .board
        .get(&pc)
        .map_or(0u16, |p| state.card(p.card_id).power_mask());
    let mut best_pts = 0u8;
    let mut best_bfs: Option<u8> = None;
    for (ri, &c) in ray.iter().enumerate() {
        if skip_coord == Some(c) {
            continue;
        }
        let Some(p) = state.board.get(&c) else {
            continue;
        };
        let cm = state.card(p.card_id).power_mask();
        if (cm & pos_mask) == 0 {
            continue;
        }
        let pts = patron_commission_pts_at_dist(
            state,
            pt,
            scoring,
            taste_bonus_pts,
            patron_mask,
            cm,
            (ri + 1) as u8,
        );
        if pts == 0 {
            continue;
        }
        let bfs = board_bfs_portal_dist(state, exp_c, c);
        let better = pts > best_pts
            || (pts == best_pts
                && match (bfs, best_bfs) {
                    (Some(d), Some(bd)) => d < bd,
                    (Some(_), None) => true,
                    _ => false,
                });
        if better {
            best_pts = pts;
            best_bfs = bfs;
        }
    }
    (best_pts, best_bfs)
}

#[derive(Clone, Copy, Default)]
pub(crate) struct PlacementGeom {
    pub wmask: u8,
    pub edge_scores: [f32; 6],
    pub net_open_frontier_delta: i16,
    pub connected_bridges: u8,
    pub blocked_junctions: u8,
}

/// Computes rotated world outer portals, per-edge junction quality, and exact open-frontier delta
/// for placing `card_id` at `(coord, rotation)` (handles both empty-cell `PlayCard` and in-place
/// `PowerLogic`/`PowerCreativity`/`OuroborosFreeRotate` replacements).
pub(crate) fn compute_placement_geom(
    state: &SoloState,
    card_id: CardId,
    coord: HexCoord,
    rotation: u8,
) -> PlacementGeom {
    let playmat = state.config.common.board.playmat_spec();
    let radius = state.config.common.board.board_radius_limit();
    let wmask = rotate_portal_mask(card_outer_portal_mask(&state.cards, card_id), rotation);
    let existing_old_open = state.board.get(&coord).map(|old| {
        let old_wmask =
            rotate_portal_mask(card_outer_portal_mask(&state.cards, old.card_id), old.rotation);
        open_frontier_portals_on(state, coord, old_wmask)
    });

    let mut edge_scores = [0.0f32; 6];
    let mut connected_bridges = 0u8;
    let mut blocked_junctions = 0u8;
    let mut added_open = 0u8;
    let mut consumed_open = 0u8;

    for e in ALL_EDGES {
        let has_p = (wmask & (1u8 << e)) != 0;
        let (nc, opp_e) = resolve_outer_neighbor(coord, e, playmat);
        if nc != coord
            && let Some(nbr) = state.board.get(&nc)
        {
            let nmask = rotate_portal_mask(
                card_outer_portal_mask(&state.cards, nbr.card_id),
                nbr.rotation,
            );
            let nbr_has_p = (nmask & (1u8 << opp_e)) != 0;
            if has_p && nbr_has_p {
                edge_scores[e as usize] = 1.0;
                connected_bridges += 1;
            } else if has_p != nbr_has_p {
                edge_scores[e as usize] = -0.5;
                blocked_junctions += 1;
            }
            if existing_old_open.is_none() && nbr_has_p {
                consumed_open += 1;
            }
        } else {
            let in_bounds = radius.is_none_or(|r| hex_distance(HexCoord::ORIGIN, nc) <= r);
            if has_p && in_bounds {
                edge_scores[e as usize] = 0.5;
                added_open += 1;
            } else if has_p {
                edge_scores[e as usize] = -0.25;
            }
        }
    }

    let net_open_frontier_delta = match existing_old_open {
        Some(old_open) => i16::from(added_open) - i16::from(old_open),
        None => i16::from(added_open) - i16::from(consumed_open),
    };

    PlacementGeom {
        wmask,
        edge_scores,
        net_open_frontier_delta,
        connected_bridges,
        blocked_junctions,
    }
}

/// Exact superset of coordinates read during a 5-step lookahead DFS.
/// If a candidate `BoardOverlay2` does not touch any coordinate in this footprint, the overlaid
/// 5-step outlook is mathematically guaranteed bit-for-bit identical to the baseline outlook!
#[derive(Clone, Copy)]
struct HexFootprint {
    coords: [HexCoord; 24],
    len: u8,
    overflow: bool,
}

impl HexFootprint {
    const fn new() -> Self {
        Self {
            coords: [HexCoord::ORIGIN; 24],
            len: 0,
            overflow: false,
        }
    }

    #[inline]
    fn record(&mut self, c: HexCoord) {
        if self.overflow {
            return;
        }
        let n = self.len as usize;
        if self.coords[..n].contains(&c) {
            return;
        }
        if n < self.coords.len() {
            self.coords[n] = c;
            self.len += 1;
        } else {
            self.overflow = true;
        }
    }

    #[inline]
    fn touches_overlay(&self, overlay: BoardOverlay2) -> bool {
        if self.overflow {
            return true;
        }
        let slice = &self.coords[..self.len as usize];
        let entry_coord = |e: BoardOverlayEntry| match e {
            BoardOverlayEntry::Placed { coord, .. } | BoardOverlayEntry::Removed { coord } => coord,
        };
        match overlay {
            BoardOverlay2::None => false,
            BoardOverlay2::One(e) => slice.contains(&entry_coord(e)),
            BoardOverlay2::Two(e1, e2) => {
                slice.contains(&entry_coord(e1)) || slice.contains(&entry_coord(e2))
            }
        }
    }
}

#[derive(Clone, Copy)]
struct OtherYouFollowCtx {
    actor: SoloActor,
    exp: ExplorerState,
    steps: u8,
    mask: u16,
    target: Option<HexCoord>,
    ob: LookaheadOutlook,
    fp: HexFootprint,
}

/// Hoisted per-state encoding context computed ONCE per `encode_solo_state_and_actions` (or per
/// `PlayCard` pre-scoring loop), eliminating 50% redundant baseline outlooks and 70%–90% untouched
/// overlay lookaheads while producing bit-for-bit identical action vectors!
pub(crate) struct SoloActionEncodeCtx {
    pos_mask: u16,
    poison_mask: u16,
    sec_mask: u16,
    anchors: Vec<HexCoord>,
    nav_target: Option<HexCoord>,
    lead: SoloActor,
    lead_exp: ExplorerState,
    lead_pos_mask: u16,
    lead_poison_mask: u16,
    lead_flip: ExplorerState,
    base_o: Option<(LookaheadOutlook, HexFootprint)>,
    base_flip: Option<(LookaheadOutlook, HexFootprint)>,
    other_oy: Option<OtherYouFollowCtx>,
}

impl SoloActionEncodeCtx {
    pub(crate) fn new(state: &SoloState) -> Self {
        Self::new_with_flags(state, true, true)
    }

    /// Computes ONLY the baseline outlooks actually required by `legal` (skips all 5-step DFS on
    /// `ChoosePower`, `Move`, `ChooseTurnOrder`, etc., eliminating duplicate work!).
    pub(crate) fn for_actions(state: &SoloState, legal: &[SoloAction]) -> Self {
        let mut need_base = false;
        let mut need_overlay_extras = false;
        for &a in legal {
            match a {
                SoloAction::PlayCard { .. }
                | SoloAction::OuroborosFreeRotate { .. }
                | SoloAction::PowerLogic { .. }
                | SoloAction::PowerBrawn { .. }
                | SoloAction::PowerDeviance { .. }
                | SoloAction::PowerCreativity { .. }
                | SoloAction::PowerKnowHow { .. } => {
                    need_base = true;
                    need_overlay_extras = true;
                    break;
                }
                SoloAction::PowerStealth { .. } => {
                    need_base = true;
                }
                SoloAction::AssignTributes { .. }
                | SoloAction::ChooseLead { .. }
                | SoloAction::ChooseTurnOrder { .. }
                | SoloAction::PassSealedPlacement
                | SoloAction::ChoosePower { .. }
                | SoloAction::DeclinePower
                | SoloAction::PowerFizzle
                | SoloAction::StepMove { .. }
                | SoloAction::SplitPivot { .. }
                | SoloAction::ChooseSwapGoal { .. }
                | SoloAction::DiscardLuckCard { .. }
                | SoloAction::ChooseCasingTheft { .. }
                | SoloAction::ChoosePeekOrder { .. }
                | SoloAction::OuroborosSkipRotate
                | SoloAction::PowerCuriosity { .. }
                | SoloAction::PowerCharmPawn { .. }
                | SoloAction::PowerCharmHunterDir { .. }
                | SoloAction::PowerCharmSwapTributes { .. }
                | SoloAction::PowerCharmMuteContract { .. }
                | SoloAction::PowerCharmLockContractPower { .. }
                | SoloAction::PowerCharmRotateContracts { .. }
                | SoloAction::PowerCharmConcealPower { .. }
                | SoloAction::PowerCharmRivalBounce
                | SoloAction::PowerCharmFerryMove { .. }
                | SoloAction::PowerCharmRotateGate { .. }
                | SoloAction::PowerCharmPeekTop2
                | SoloAction::PowerGusto
                | SoloAction::PowerCommandPawn { .. }
                | SoloAction::PowerCommandSplitMove
                | SoloAction::PowerCommandSwapContracts { .. }
                | SoloAction::PowerCommandTransferTribute { .. }
                | SoloAction::PowerCommandSwapGateTaboo
                | SoloAction::PowerCommandSprint
                | SoloAction::PowerCommandRivalPlace { .. }
                | SoloAction::PowerCommandFerryMove2 { .. }
                | SoloAction::PowerCommandTeleportGate { .. }
                | SoloAction::PowerSanctuary
                | SoloAction::PowerLuck
                | SoloAction::PowerPhilosophy { .. }
                | SoloAction::PowerPhilosophyPermute { .. }
                | SoloAction::PowerFaith { .. }
                | SoloAction::PowerWit { .. }
                | SoloAction::PowerGreed
                | SoloAction::PowerLust { .. } => {}
            }
        }
        Self::new_with_flags(state, need_base, need_overlay_extras)
    }

    fn new_with_flags(state: &SoloState, need_base: bool, need_overlay_extras: bool) -> Self {
        let (pos_mask, poison_mask, sec_mask) = observable_target_masks(state);
        let eff_poison_mask = if state.is_sanctuary_active()
            && matches!(state.mode, ArchetypeState::DevilsArithmetic(_))
        {
            0
        } else {
            poison_mask
        };
        let anchors = objective_anchors(state);
        let nav_target = primary_nav_target(state);
        let lead = lead_actor(state);
        let lead_exp = get_actor_explorer(state, lead);
        // Audit Loop 7 `[HIGH-1]`: pass each Twin's own Goal mask; `score_entered_coord` checks
        // exact geometric `HarmonicOrbit` / `CrossTwinResonance` / `TwinSightline` sibling synergy!
        let (lead_pos_mask, lead_poison_mask) = match lead {
            SoloActor::Partner => (sec_mask, 0),
            SoloActor::Primary | SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {
                (pos_mask, eff_poison_mask)
            }
        };
        let base_o = if need_base {
            let mut base_fp = HexFootprint::new();
            let o = compute_5step_outlook_tracked(
                state,
                lead,
                lead_exp,
                BoardOverlay2::None,
                lead_pos_mask,
                lead_poison_mask,
                &anchors,
                nav_target,
                Some(&mut base_fp),
            );
            Some((o, base_fp))
        } else {
            None
        };
        let mut lead_flip = lead_exp;
        lead_flip.facing = lead_flip.facing.flip();
        let base_flip = if need_overlay_extras {
            let mut base_flip_fp = HexFootprint::new();
            let o = compute_5step_outlook_tracked(
                state,
                lead,
                lead_flip,
                BoardOverlay2::None,
                lead_pos_mask,
                lead_poison_mask,
                &anchors,
                nav_target,
                Some(&mut base_flip_fp),
            );
            Some((o, base_flip_fp))
        } else {
            None
        };
        let other_oy = if need_overlay_extras
            && let (
                SoloArchetypeConfig::TheOtherYou { follow_steps, .. },
                ArchetypeState::OtherYou(oy),
            ) = (&state.config.archetype, &state.mode)
        {
            let other_steps = (*follow_steps).clamp(1, 5);
            let (other_actor, other_exp, other_mask, other_target) =
                if matches!(lead, SoloActor::Partner) {
                    (
                        SoloActor::Primary,
                        state.explorer,
                        pos_mask,
                        Some(oy.partner.pos.coord),
                    )
                } else {
                    (
                        SoloActor::Partner,
                        oy.partner,
                        sec_mask,
                        Some(state.explorer.pos.coord),
                    )
                };
            let mut other_fp = HexFootprint::new();
            let ob = compute_nstep_outlook_tracked(
                state,
                other_actor,
                other_exp,
                other_steps,
                BoardOverlay2::None,
                other_mask,
                0,
                &anchors,
                other_target,
                Some(&mut other_fp),
            );
            Some(OtherYouFollowCtx {
                actor: other_actor,
                exp: other_exp,
                steps: other_steps,
                mask: other_mask,
                target: other_target,
                ob,
                fp: other_fp,
            })
        } else {
            None
        };
        Self {
            pos_mask,
            poison_mask,
            sec_mask,
            anchors,
            nav_target,
            lead,
            lead_exp,
            lead_pos_mask,
            lead_poison_mask,
            lead_flip,
            base_o,
            base_flip,
            other_oy,
        }
    }
}

/// Fast observable spatial + 5-step lookahead pre-scorer using a hoisted `SoloActionEncodeCtx`
/// (shared across all candidate placements for `Greedy` and Top-12 progressive widening!).
pub(crate) fn quick_play_card_score_with_ctx(
    state: &SoloState,
    ctx: &SoloActionEncodeCtx,
    card_id: CardId,
    coord: HexCoord,
    rotation: u8,
) -> f32 {
    let geom = compute_placement_geom(state, card_id, coord, rotation);
    let ov = BoardOverlay2::single_placed(coord, card_id, rotation);
    let (base_o, base_fp) = ctx.base_o.unwrap_or_else(|| {
        let mut fp = HexFootprint::new();
        let o = compute_5step_outlook_tracked(
            state,
            ctx.lead,
            ctx.lead_exp,
            BoardOverlay2::None,
            ctx.lead_pos_mask,
            ctx.lead_poison_mask,
            &ctx.anchors,
            ctx.nav_target,
            Some(&mut fp),
        );
        (o, fp)
    });
    let next_o = if base_fp.touches_overlay(ov) {
        compute_5step_outlook_tracked(
            state,
            ctx.lead,
            ctx.lead_exp,
            ov,
            ctx.lead_pos_mask,
            ctx.lead_poison_mask,
            &ctx.anchors,
            ctx.nav_target,
            None,
        )
    } else {
        base_o
    };

    let wants_void = matches!(
        (&state.config.archetype, &state.mode),
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                extraction_zone: ExtractionZone::VoidLeap,
                sub_mode,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) if (*sub_mode == HeistSubMode::WatchmanSpotlight && nh.haul.len() >= 2)
            || nh.haul.len() >= 3
            || nh.delve >= 3
    );

    let mut s = 0.0f32;
    s += 0.25 * (f32::from(next_o.score_hits) - f32::from(base_o.score_hits));
    s -= 0.30 * (f32::from(next_o.poison_hits) - f32::from(base_o.poison_hits));
    let leaves_w = if state.config.common.restless_labyrinth && state.primary_idle_turns >= 1 {
        0.22
    } else {
        0.14
    };
    s += leaves_w * (f32::from(next_o.leaves_start) - f32::from(base_o.leaves_start));
    s += 0.08 * (f32::from(base_o.hits_dead_end) - f32::from(next_o.hits_dead_end));
    let void_delta = f32::from(next_o.hits_void) - f32::from(base_o.hits_void);
    s += if wants_void {
        0.12 * void_delta
    } else {
        -0.05 * void_delta
    };
    s += 0.08 * (f32::from(next_o.max_safe_steps) - f32::from(base_o.max_safe_steps)) / 5.0;
    s += 0.12 * f32::from(base_o.min_nav_dist - next_o.min_nav_dist);
    s += 0.08 * f32::from(geom.net_open_frontier_delta.clamp(-3, 3));
    s += 0.05 * f32::from(geom.connected_bridges) - 0.04 * f32::from(geom.blocked_junctions);

    let cm = state.card(card_id).power_mask();
    let exact_pts = exact_entry_points_at(state, cm, coord, ov, ctx.pos_mask, ctx.sec_mask);
    s += 0.045 * f32::from(exact_pts);
    if (cm & ctx.lead_pos_mask) != 0 {
        s += 0.04;
    }
    if (cm & ctx.lead_poison_mask) != 0 {
        s -= 0.06;
    }
    // Carbon High `[solo-v7b]` Point #2: only reward next-turn Sightline placements when the card
    // actually matches an active Goal/Commission (never stuff 0-pt junk filler onto next ray!).
    if (cm & ctx.pos_mask) != 0
        && let Some((nray, next_ext)) = predict_next_sightline_ray_with_overlay(state, ov)
        && (next_ext == Some(coord) || nray.contains(&coord))
    {
        s += 0.04;
    }
    if let Some(t) = ctx.nav_target {
        s += 0.08 / (1.0 + f32::from(hex_distance(coord, t)));
    } else if hex_distance(coord, ctx.lead_exp.pos.coord) == 1 {
        s += 0.04;
    }
    if state.card(card_id).powers.iter().any(|&p| {
        matches!(
            p,
            Power::Greed | Power::Gusto | Power::Stealth | Power::Logic | Power::Creativity
        ) && is_power_live(state, p)
    }) {
        s += 0.03;
    }
    // Wave-2 / Wave-3 Persona & Sightline sensitivity in Top-12 widening (Audit Loop 3 H4 + Carbon High):
    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::ShadowHunt {
                stalker_stun_on_match: true,
                ..
            },
            _,
        ) => {
            let cpm = causal_persona_target_mask(state);
            if cpm != 0 && (cm & cpm) != 0 {
                s += 0.05;
            }
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                stalker_signature: true,
                ..
            },
            _,
        ) if ctx.sec_mask != 0 => {
            let ps = state.card(card_id).powers;
            let live_quiet = ps
                .iter()
                .any(|&p| is_power_live(state, p) && (p.bit() & ctx.sec_mask) == 0);
            let live_loud = ps
                .iter()
                .any(|&p| is_power_live(state, p) && (p.bit() & ctx.sec_mask) != 0);
            if live_loud && !live_quiet {
                s -= 0.04;
            } else if live_quiet && !live_loud {
                s += 0.02;
            }
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                obsession,
                auditor_spotlight,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            if !matches!(obsession, UsurperObsession::None)
                && ctx.sec_mask != 0
                && (cm & ctx.sec_mask) != 0
            {
                s += 0.04;
            }
            if let Some(rp) = uw.rival_pawn {
                // Audit Loop 5 [HIGH-1]: surface live CHARM/COMMAND cards into Top-12 widening!
                if state
                    .card(card_id)
                    .powers
                    .iter()
                    .any(|&p| matches!(p, Power::Charm | Power::Command) && is_power_live(state, p))
                {
                    s += 0.03;
                }
                if *auditor_spotlight {
                    let (ray, ext) = sightline_ray(&state.board, rp.pos.coord, uw.rival_edge);
                    if ext == Some(coord) || ray.contains(&coord) {
                        s += 0.05;
                    }
                }
            }
        }
        (
            SoloArchetypeConfig::PatronTour {
                motion,
                scoring,
                taste_persona,
                taste_bonus_pts,
                diva_selfie,
                ..
            },
            ArchetypeState::PatronTour(pt),
        ) => {
            if *scoring == PatronScoring::ReverseLantern {
                let (lray, lext) = sightline_ray(
                    &state.board,
                    state.explorer.pos.coord,
                    explorer_sightline_edge(state.explorer),
                );
                let sleep_fwd = neighbor_coord(pt.patron.pos.coord, pt.patron_edge);
                if lext == Some(coord) || lray.contains(&coord) || coord == sleep_fwd {
                    s += 0.06;
                    if (cm & ctx.pos_mask) != 0 {
                        s += 0.06;
                    }
                }
            } else {
                let (ray, ext) = sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge);
                let patron_fwd = neighbor_coord(pt.patron.pos.coord, pt.patron_edge);
                // Carbon High `[HIGH-4]` + `[solo-v7b]` (`!patron_locked_this_turn` guard!):
                // NEVER reward placing an open Commission directly into Diva's end-of-turn Selfie
                // discard step unless Explorer banks it immediately or Patron is locked!
                let diva_trap = *diva_selfie
                    && !pt.patron_locked_this_turn
                    && !pt.patron_command_moved_this_turn
                    && !state.is_sanctuary_active()
                    && coord == patron_fwd
                    && (cm & ctx.pos_mask) != 0
                    && next_o.score_hits <= base_o.score_hits;
                if diva_trap {
                    s -= 0.11;
                } else if ext == Some(coord) {
                    if (cm & ctx.pos_mask) != 0 {
                        s += 0.09;
                    } else {
                        s += 0.02;
                    }
                    // Separate portal-connected rotations at `ext` from wall-blocked rotations!
                    match board_bfs_portal_dist_with_overlay(
                        state,
                        ov,
                        ctx.lead_exp.pos.coord,
                        coord,
                    ) {
                        Some(d) if d <= 4 => s += 0.035,
                        Some(_) => {}
                        None => s -= 0.03,
                    }
                } else if ray.contains(&coord) {
                    s += 0.03;
                }
                // Carbon High `[solo-v7b]` Point #2: score next-turn Panorama+Taste setup across
                // BOTH `WanderingCelebrity` and `Rotate60Cw` (excluding Diva Selfie traps!).
                if !diva_trap
                    && (cm & ctx.pos_mask) != 0
                    && let Some((nray, _)) = predict_next_sightline_ray_with_overlay(state, ov)
                    && let Some(pos_idx) = nray.as_slice().iter().position(|&c| c == coord)
                {
                    let patron_mask = ov
                        .resolve(&state.board, pt.patron.pos.coord)
                        .map_or(0u16, |(pid, _)| state.card(pid).power_mask());
                    let next_pts = patron_commission_pts_at_dist(
                        state,
                        pt,
                        *scoring,
                        *taste_bonus_pts,
                        patron_mask,
                        cm,
                        (pos_idx + 1) as u8,
                    );
                    s += 0.03 * f32::from(next_pts);
                }
                let _ = motion;
            }
            // Audit Loop 5 [MEDIUM-3] + Wave-3.5: scale Taste widening bonus with taste_bonus_pts!
            if *taste_persona && let Some(tp) = pt.taste_persona {
                let tp_mask = state.card(tp).power_mask();
                let taste_comm_mask = pt
                    .commissions
                    .iter()
                    .flatten()
                    .map(|&cid| state.card(cid).power_mask())
                    .filter(|&m| (m & tp_mask) != 0)
                    .fold(0u16, |acc, m| acc | m);
                if (cm & taste_comm_mask) != 0 {
                    s += 0.04 * f32::from(*taste_bonus_pts);
                }
            }
            if state
                .card(card_id)
                .powers
                .iter()
                .any(|&p| matches!(p, Power::Charm | Power::Command) && is_power_live(state, p))
            {
                s += 0.03;
            }
            if *scoring != PatronScoring::ReverseLantern && card_can_invoke_live_charm(state, card_id) {
                let cpts = patron_best_charm_reachable_pts(state, ov, ctx.pos_mask, &next_o);
                s += 0.05 * f32::from(cpts);
            }
        }
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode: HeistSubMode::WatchmanSpotlight,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) => {
            if let Some(w) = nh.watchman {
                if state
                    .card(card_id)
                    .powers
                    .iter()
                    .any(|&p| matches!(p, Power::Charm | Power::Command) && is_power_live(state, p))
                {
                    s += 0.03;
                }
                if !nh.haul.is_empty()
                    && state.turn_moved
                    && is_on_sightline_with_overlay(
                        &state.board,
                        w.pos.coord,
                        nh.watchman_edge,
                        state.explorer.pos.coord,
                        ov,
                    )
                    .is_some()
                {
                    s -= 0.12;
                }
            }
        }
        (
            SoloArchetypeConfig::TheOtherYou {
                mentor_persona,
                muse_on_bank,
                synergy,
                zero_death_burn_cards,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) => {
            if *muse_on_bank {
                let cpm = causal_persona_target_mask(state);
                if cpm != 0 && (cm & cpm) != 0 {
                    s += 0.05;
                }
            }
            if !oy.mentor_triggered_this_turn
                && hex_distance(state.explorer.pos.coord, oy.partner.pos.coord) <= 4
            {
                let trigger_card = if *mentor_persona {
                    oy.mentor_persona
                } else if *synergy == OtherYouSynergy::CrossTwinResonance {
                    if oy.lead_is_a { oy.goal_b } else { oy.goal_a }
                } else {
                    None
                };
                if let Some(tc) = trigger_card {
                    let tc_mask = state.card(tc).power_mask();
                    if state
                        .card(card_id)
                        .powers
                        .iter()
                        .any(|&p| (p.bit() & tc_mask) != 0 && is_power_live(state, p))
                    {
                        s += 0.05;
                    }
                }
            }
            if *synergy == OtherYouSynergy::TwinSightline {
                let (_, ext_a) = sightline_ray(
                    &state.board,
                    state.explorer.pos.coord,
                    explorer_sightline_edge(state.explorer),
                );
                let (_, ext_b) = sightline_ray(
                    &state.board,
                    oy.partner.pos.coord,
                    explorer_sightline_edge(oy.partner),
                );
                if ext_a == Some(coord) || ext_b == Some(coord) {
                    s += 0.04;
                }
            }
            // Carbon High `[HIGH-5]`: include Follow-Twin 3/5-step scoring, collision safety,
            // and Restless un-stall deltas in the PlayCard widening/warmstart prior!
            if let Some(oy_ctx) = ctx.other_oy
                && oy_ctx.fp.touches_overlay(ov)
            {
                let on = compute_nstep_outlook_tracked(
                    state,
                    oy_ctx.actor,
                    oy_ctx.exp,
                    oy_ctx.steps,
                    ov,
                    oy_ctx.mask,
                    0,
                    &ctx.anchors,
                    oy_ctx.target,
                    None,
                );
                let other_idle = if matches!(oy_ctx.actor, SoloActor::Partner) {
                    state.partner_idle_turns
                } else {
                    state.primary_idle_turns
                };
                let other_stall_w = if state.config.common.restless_labyrinth && other_idle >= 1 {
                    0.16
                } else {
                    0.08
                };
                s += 0.16 * (f32::from(on.score_hits) - f32::from(oy_ctx.ob.score_hits))
                    - 0.24 * (f32::from(on.poison_hits) - f32::from(oy_ctx.ob.poison_hits))
                    + other_stall_w
                        * (f32::from(on.leaves_start) - f32::from(oy_ctx.ob.leaves_start));
                if *zero_death_burn_cards > 0 {
                    let dead_d = f32::from(oy_ctx.ob.hits_dead_end) - f32::from(on.hits_dead_end);
                    let void_d = f32::from(oy_ctx.ob.hits_void) - f32::from(on.hits_void);
                    s += 0.07 * (dead_d + void_d);
                }
            }
        }
        _ => {}
    }
    s
}

/// Fast zero-clone 5-step lookahead pre-scorer for board-mutating `ResolvePower` actions
/// (`Logic`, `Brawn`, `Deviance`, `Creativity`, `Stealth`) — fixes Carbon High `[CRITICAL-B2]`
/// where 64 tied rotations/shifts starved Top-12 widening of corridor-connecting moves!
pub(crate) fn quick_overlay_action_score_with_ctx(
    state: &SoloState,
    ctx: &SoloActionEncodeCtx,
    action: SoloAction,
) -> Option<f32> {
    let (ov, bonus_pts): (BoardOverlay2, f32) = match action {
        SoloAction::PowerLogic { coord, rotation } => {
            let p = state.board.get(&coord)?;
            (BoardOverlay2::single_placed(coord, p.card_id, rotation), 0.0)
        }
        SoloAction::PowerBrawn { from, to, rotation } => {
            let p = state.board.get(&from)?;
            let ov = BoardOverlay2::Two(
                BoardOverlayEntry::Removed { coord: from },
                BoardOverlayEntry::Placed {
                    coord: to,
                    card_id: p.card_id,
                    rotation,
                },
            );
            let cm = state.card(p.card_id).power_mask();
            let ep = exact_entry_points_at(state, cm, to, ov, ctx.pos_mask, ctx.sec_mask);
            (ov, f32::from(ep) * 0.045)
        }
        SoloAction::PowerDeviance {
            coord_a,
            coord_b,
            rotation_a,
            rotation_b,
        } => {
            let pa = state.board.get(&coord_a)?;
            let pb = state.board.get(&coord_b)?;
            let ov = BoardOverlay2::Two(
                BoardOverlayEntry::Placed {
                    coord: coord_b,
                    card_id: pa.card_id,
                    rotation: rotation_a,
                },
                BoardOverlayEntry::Placed {
                    coord: coord_a,
                    card_id: pb.card_id,
                    rotation: rotation_b,
                },
            );
            let epa = exact_entry_points_at(
                state,
                state.card(pa.card_id).power_mask(),
                coord_b,
                ov,
                ctx.pos_mask,
                ctx.sec_mask,
            );
            let epb = exact_entry_points_at(
                state,
                state.card(pb.card_id).power_mask(),
                coord_a,
                ov,
                ctx.pos_mask,
                ctx.sec_mask,
            );
            (ov, f32::from(epa.max(epb)) * 0.04)
        }
        SoloAction::PowerCreativity {
            hand_card_id,
            target,
            rotation,
        } => {
            let ov = BoardOverlay2::single_placed(target, hand_card_id, rotation);
            let cm = state.card(hand_card_id).power_mask();
            let ep = exact_entry_points_at(state, cm, target, ov, ctx.pos_mask, ctx.sec_mask);
            (ov, f32::from(ep) * 0.045)
        }
        SoloAction::PowerStealth { dest, facing } => {
            let (base_o, _) = ctx.base_o.unwrap_or_else(|| {
                let mut fp = HexFootprint::new();
                let o = compute_5step_outlook_tracked(
                    state,
                    ctx.lead,
                    ctx.lead_exp,
                    BoardOverlay2::None,
                    ctx.lead_pos_mask,
                    ctx.lead_poison_mask,
                    &ctx.anchors,
                    ctx.nav_target,
                    Some(&mut fp),
                );
                (o, fp)
            });
            let next_o = compute_5step_outlook_tracked(
                state,
                ctx.lead,
                ExplorerState { pos: dest, facing },
                BoardOverlay2::None,
                ctx.lead_pos_mask,
                ctx.lead_poison_mask,
                &ctx.anchors,
                ctx.nav_target,
                None,
            );
            let mut s = 0.25 * (f32::from(next_o.score_hits) - f32::from(base_o.score_hits))
                - 0.30 * (f32::from(next_o.poison_hits) - f32::from(base_o.poison_hits))
                + 0.14 * (f32::from(next_o.leaves_start) - f32::from(base_o.leaves_start))
                + 0.12 * f32::from(base_o.min_nav_dist - next_o.min_nav_dist)
                + 0.08 * (f32::from(next_o.max_safe_steps) - f32::from(base_o.max_safe_steps))
                    / 5.0;
            if next_o.can_end_safe {
                s += 0.12;
            }
            return Some(s);
        }
        SoloAction::AssignTributes { .. }
        | SoloAction::ChooseLead { .. }
        | SoloAction::ChooseTurnOrder { .. }
        | SoloAction::PlayCard { .. }
        | SoloAction::PassSealedPlacement
        | SoloAction::ChoosePower { .. }
        | SoloAction::DeclinePower
        | SoloAction::PowerFizzle
        | SoloAction::StepMove { .. }
        | SoloAction::SplitPivot { .. }
        | SoloAction::ChooseSwapGoal { .. }
        | SoloAction::DiscardLuckCard { .. }
        | SoloAction::ChooseCasingTheft { .. }
        | SoloAction::ChoosePeekOrder { .. }
        | SoloAction::OuroborosFreeRotate { .. }
        | SoloAction::OuroborosSkipRotate
        | SoloAction::PowerCuriosity { .. }
        | SoloAction::PowerCharmPawn { .. }
        | SoloAction::PowerCharmHunterDir { .. }
        | SoloAction::PowerCharmSwapTributes { .. }
        | SoloAction::PowerCharmMuteContract { .. }
        | SoloAction::PowerCharmLockContractPower { .. }
        | SoloAction::PowerCharmRotateContracts { .. }
        | SoloAction::PowerCharmConcealPower { .. }
        | SoloAction::PowerCharmRivalBounce
        | SoloAction::PowerCharmFerryMove { .. }
        | SoloAction::PowerCharmRotateGate { .. }
        | SoloAction::PowerCharmPeekTop2
        | SoloAction::PowerGusto
        | SoloAction::PowerCommandPawn { .. }
        | SoloAction::PowerCommandSplitMove
        | SoloAction::PowerCommandSwapContracts { .. }
        | SoloAction::PowerCommandTransferTribute { .. }
        | SoloAction::PowerCommandSwapGateTaboo
        | SoloAction::PowerCommandSprint
        | SoloAction::PowerCommandRivalPlace { .. }
        | SoloAction::PowerCommandFerryMove2 { .. }
        | SoloAction::PowerCommandTeleportGate { .. }
        | SoloAction::PowerKnowHow { .. }
        | SoloAction::PowerSanctuary
        | SoloAction::PowerLuck
        | SoloAction::PowerPhilosophy { .. }
        | SoloAction::PowerPhilosophyPermute { .. }
        | SoloAction::PowerFaith { .. }
        | SoloAction::PowerWit { .. }
        | SoloAction::PowerGreed
        | SoloAction::PowerLust { .. } => return None,
    };

    let (base_o, base_fp) = ctx.base_o.unwrap_or_else(|| {
        let mut fp = HexFootprint::new();
        let o = compute_5step_outlook_tracked(
            state,
            ctx.lead,
            ctx.lead_exp,
            BoardOverlay2::None,
            ctx.lead_pos_mask,
            ctx.lead_poison_mask,
            &ctx.anchors,
            ctx.nav_target,
            Some(&mut fp),
        );
        (o, fp)
    });
    let next_o = if base_fp.touches_overlay(ov) {
        compute_5step_outlook_tracked(
            state,
            ctx.lead,
            ctx.lead_exp,
            ov,
            ctx.lead_pos_mask,
            ctx.lead_poison_mask,
            &ctx.anchors,
            ctx.nav_target,
            None,
        )
    } else {
        base_o
    };
    let leaves_w = if state.config.common.restless_labyrinth && state.primary_idle_turns >= 1 {
        0.22
    } else {
        0.14
    };
    let mut s = bonus_pts
        + 0.25 * (f32::from(next_o.score_hits) - f32::from(base_o.score_hits))
        - 0.30 * (f32::from(next_o.poison_hits) - f32::from(base_o.poison_hits))
        + leaves_w * (f32::from(next_o.leaves_start) - f32::from(base_o.leaves_start))
        + 0.08 * (f32::from(base_o.hits_dead_end) - f32::from(next_o.hits_dead_end))
        + 0.08 * (f32::from(next_o.max_safe_steps) - f32::from(base_o.max_safe_steps)) / 5.0
        + 0.12 * f32::from(base_o.min_nav_dist - next_o.min_nav_dist);
    if next_o.can_end_safe && !base_o.can_end_safe {
        s += 0.12;
    }
    Some(s)
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy)]
pub(crate) struct LookaheadOutlook {
    pub(crate) max_safe_steps: u8,
    pub(crate) score_hits: u8,
    pub(crate) poison_hits: u8,
    pub(crate) hits_dead_end: bool,
    pub(crate) hits_void: bool,
    pub(crate) leaves_start: bool,
    pub(crate) reaches_anchor: bool,
    pub(crate) reaches_origin: bool,
    pub(crate) min_nav_dist: i16,
    /// Terminal reachability summary for `StepMove` survival & `COMMAND` pawn positioning!
    pub(crate) can_end_safe: bool,
    pub(crate) lands_harmonic_orbit: bool,
    pub(crate) max_dist_from_explorer: i16,
    pub(crate) hits_explorer: bool,
    pub(crate) best_pawn_sight_pts: u8,
    pub(crate) best_pawn_ray_len: u8,
    pub(crate) min_pawn_ray_exp_dist: i16,
    pub(crate) can_stall_rival_fwd: bool,
    /// Exact wall-respecting hexes entered during Explorer's N-step DFS (used for rotation-aware
    /// `CHARM + Sightline` reachability without any extra DFS!).
    pub(crate) entered_coords: [HexCoord; 12],
    pub(crate) entered_len: u8,
}

impl Default for LookaheadOutlook {
    fn default() -> Self {
        Self {
            max_safe_steps: 0,
            score_hits: 0,
            poison_hits: 0,
            hits_dead_end: false,
            hits_void: false,
            leaves_start: false,
            reaches_anchor: false,
            reaches_origin: false,
            min_nav_dist: 0,
            can_end_safe: false,
            lands_harmonic_orbit: false,
            max_dist_from_explorer: 0,
            hits_explorer: false,
            best_pawn_sight_pts: 0,
            best_pawn_ray_len: 0,
            min_pawn_ray_exp_dist: 0,
            can_stall_rival_fwd: false,
            entered_coords: [HexCoord::ORIGIN; 12],
            entered_len: 0,
        }
    }
}

impl LookaheadOutlook {
    #[inline]
    fn record_entered(&mut self, c: HexCoord) {
        let n = self.entered_len as usize;
        if self.entered_coords[..n].contains(&c) {
            return;
        }
        if n < self.entered_coords.len() {
            self.entered_coords[n] = c;
            self.entered_len += 1;
        }
    }

    #[inline]
    fn enters(&self, c: HexCoord) -> bool {
        self.entered_coords[..self.entered_len as usize].contains(&c)
    }
}

/// Evaluates whether ending `actor`'s movement on `coord` avoids immediate end-of-turn hazard
/// (`ShadowHunt` Gaze/co-location, `Auditor's Spotlight` Red-Handed Catch, `OtherYou` `LoseLife`
/// Twin collision).
fn coord_is_end_of_move_safe(state: &SoloState, actor: SoloActor, coord: HexCoord) -> bool {
    if state.is_sanctuary_active() {
        return true;
    }
    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::ShadowHunt { predator_mode, .. },
            ArchetypeState::ShadowHunt(sh),
        ) if actor == SoloActor::Primary => {
            for h in &sh.hunters {
                // Stepping onto ANY Hunter (even stunned under StayPutStun1!) triggers lethal strike!
                if h.pos.pos.coord == coord {
                    return false;
                }
                if h.stunned {
                    continue;
                }
                if *predator_mode == ShadowPredatorMode::TheGaze
                    && !h.command_moved_this_turn
                    && is_on_sightline(&state.board, h.pos.pos.coord, h.gaze_edge, coord).is_some()
                {
                    return false;
                }
            }
            true
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                auditor_spotlight: true,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) if actor == SoloActor::Primary => {
            if uw.rival_frozen_this_turn || uw.rival_embargoed_this_turn {
                return true;
            }
            uw.rival_pawn.is_none_or(|rp| {
                is_on_sightline(&state.board, rp.pos.coord, uw.rival_edge, coord).is_none()
            })
        }
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode: HeistSubMode::WatchmanSpotlight,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) if actor == SoloActor::Primary => {
            if nh.haul.is_empty() {
                true
            } else {
                nh.watchman.is_none_or(|w| {
                    is_on_sightline(&state.board, w.pos.coord, nh.watchman_edge, coord).is_none()
                })
            }
        }
        (
            SoloArchetypeConfig::TheOtherYou {
                collision_rule: TwinCollisionRule::LoseLife,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) => {
            let other = if matches!(actor, SoloActor::Partner) {
                state.explorer.pos.coord
            } else {
                oy.partner.pos.coord
            };
            coord != other
        }
        _ => true,
    }
}

/// Computes exact normalized entry points (`0..=5`) for placing/entering `card_mask` at `coord`
/// under `overlay` (shared by `PlayCard` `out[80]` and `quick_play_card_score_with_ctx`!).
pub(crate) fn exact_entry_points_at(
    state: &SoloState,
    card_mask: u16,
    coord: HexCoord,
    overlay: BoardOverlay2,
    pos_mask: u16,
    sec_mask: u16,
) -> u8 {
    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::PatronTour {
                scoring,
                taste_bonus_pts,
                ..
            },
            ArchetypeState::PatronTour(pt),
        ) => {
            if *scoring == PatronScoring::ReverseLantern {
                return 0;
            }
            if (card_mask & pos_mask) == 0 {
                return 0;
            }
            let Some(dist) = is_on_sightline_with_overlay(
                &state.board,
                pt.patron.pos.coord,
                pt.patron_edge,
                coord,
                overlay,
            ) else {
                return 0;
            };
            let patron_mask = overlay
                .resolve(&state.board, pt.patron.pos.coord)
                .map_or(0u16, |(pid, _)| state.card(pid).power_mask());
            let taste_mask = pt.taste_persona.map_or(0u16, |tp| state.card(tp).power_mask());
            let mut best = 0u8;
            for &cid in pt.commissions.iter().flatten() {
                let cm = state.card(cid).power_mask();
                if (card_mask & cm) == 0 {
                    continue;
                }
                let is_dual = *scoring == PatronScoring::DualLens
                    && (patron_mask & cm) != 0
                    && ((card_mask | patron_mask) & cm) == cm;
                let base = match scoring {
                    PatronScoring::StrictSightline | PatronScoring::ReverseLantern => {
                        if dist >= 2 { 2u8 } else { 1u8 }
                    }
                    PatronScoring::DualLens => {
                        if is_dual {
                            3u8
                        } else if dist >= 2 {
                            2u8
                        } else {
                            1u8
                        }
                    }
                    PatronScoring::DistanceScaled { cap } => dist.min(*cap).max(1),
                };
                let is_taste = taste_mask != 0 && (cm & taste_mask) != 0;
                best = best.max(base + if is_taste { *taste_bonus_pts } else { 0 });
            }
            best.min(5)
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                auditor_spotlight: true,
                obsession,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            if (card_mask & pos_mask) == 0 {
                return 0;
            }
            let in_spot = uw.rival_pawn.is_some_and(|rp| {
                is_on_sightline_with_overlay(
                    &state.board,
                    rp.pos.coord,
                    uw.rival_edge,
                    coord,
                    overlay,
                )
                .is_some()
            });
            if !in_spot {
                return 1;
            }
            let obs_mask = if *obsession != UsurperObsession::None
                && let Some(up) = uw.usurper_persona
            {
                let up_m = state.card(up).power_mask();
                uw.slots
                    .iter()
                    .flatten()
                    .map(|&cid| state.card(cid).power_mask())
                    .filter(|&m| (m & up_m) != 0)
                    .fold(0u16, |acc, m| acc | m)
            } else {
                0
            };
            if (card_mask & obs_mask) != 0 { 3 } else { 2 }
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                dare_bonus,
                gaze_dare,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => {
            if (card_mask & pos_mask) == 0 {
                return 0;
            }
            let dare = if *gaze_dare {
                sh.hunters.iter().any(|h| {
                    !h.stunned
                        && is_on_sightline_with_overlay(
                            &state.board,
                            h.pos.pos.coord,
                            h.gaze_edge,
                            coord,
                            overlay,
                        )
                        .is_some()
                })
            } else {
                *dare_bonus
                    && sh
                        .hunters
                        .iter()
                        .any(|h| hex_distance(h.pos.pos.coord, coord) == 1)
            };
            if dare { 2 } else { 1 }
        }
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode: HeistSubMode::WatchmanSpotlight,
                bank_target,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) => {
            let cash_pts =
                lablife_solo::modes::heist_watchman::satchel_cashout_points(nh.haul.len());
            if nh.stashed_this_turn
                || nh.haul.len() >= 3
                || nh.bank_points.saturating_add(cash_pts) >= *bank_target
                || (card_mask & pos_mask) == 0
            {
                return 0;
            }
            if nh.haul.len() >= 2 {
                3
            } else if nh.haul.len() == 1 {
                2
            } else {
                1
            }
        }
        (
            SoloArchetypeConfig::TheOtherYou {
                synergy:
                    OtherYouSynergy::HarmonicOrbit
                    | OtherYouSynergy::CrossTwinResonance
                    | OtherYouSynergy::TwinSightline,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) => {
            let lead = lead_actor(state);
            let other_exp = if matches!(lead, SoloActor::Partner) {
                state.explorer
            } else {
                oy.partner
            };
            let other_c = other_exp.pos.coord;
            let in_synergy = if matches!(
                state.config.archetype,
                SoloArchetypeConfig::TheOtherYou {
                    synergy: OtherYouSynergy::TwinSightline,
                    ..
                }
            ) {
                is_on_sightline_with_overlay(
                    &state.board,
                    other_c,
                    explorer_sightline_edge(other_exp),
                    coord,
                    overlay,
                )
                .is_some()
            } else {
                (2..=3).contains(&hex_distance(coord, other_c))
            };
            let hit_a = u8::from((card_mask & pos_mask) != 0);
            let hit_b = u8::from((card_mask & sec_mask) != 0);
            if in_synergy {
                hit_a + hit_b
            } else if matches!(lead, SoloActor::Partner) {
                hit_b
            } else {
                hit_a
            }
        }
        _ => u8::from((card_mask & pos_mask) != 0),
    }
}

/// Computes causal Persona target union (`PatronTour` Taste-matched Commissions, `UsurpersWake`
/// Obsessed Contracts, `ShadowHunt` `S5` Stalker-matched Open Goals, `TheOtherYou` `O5` Muse-matched
/// active Goals) — fixes `PlayCard` `out[93]` raw-persona blindspot!
pub(crate) fn causal_persona_target_mask(state: &SoloState) -> u16 {
    match (&state.config.archetype, &state.mode) {
        (_, ArchetypeState::PatronTour(pt)) => pt.taste_persona.map_or(0u16, |tp| {
            let tp_m = state.card(tp).power_mask();
            pt.commissions
                .iter()
                .flatten()
                .map(|&cid| state.card(cid).power_mask())
                .filter(|&m| (m & tp_m) != 0)
                .fold(0u16, |acc, m| acc | m)
        }),
        (_, ArchetypeState::UsurpersWake(uw)) => uw.usurper_persona.map_or(0u16, |up| {
            let up_m = state.card(up).power_mask();
            uw.slots
                .iter()
                .flatten()
                .map(|&cid| state.card(cid).power_mask())
                .filter(|&m| (m & up_m) != 0)
                .fold(0u16, |acc, m| acc | m)
        }),
        (
            SoloArchetypeConfig::ShadowHunt {
                stalker_stun_on_match: true,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => sh.stalker_persona.map_or(0u16, |sp| {
            let sp_m = state.card(sp).power_mask();
            sh.goals
                .iter()
                .flatten()
                .map(|&cid| state.card(cid).power_mask())
                .filter(|&m| (m & sp_m) != 0)
                .fold(0u16, |acc, m| acc | m)
        }),
        (_, ArchetypeState::ShadowHunt(sh)) => sh
            .stalker_persona
            .map_or(0u16, |sp| state.card(sp).power_mask()),
        (
            SoloArchetypeConfig::TheOtherYou {
                muse_on_bank: true, ..
            },
            ArchetypeState::OtherYou(oy),
        ) => oy.mentor_persona.map_or(0u16, |mp| {
            let mp_m = state.card(mp).power_mask();
            let mut acc = 0u16;
            for gid in [oy.goal_a, oy.goal_b].into_iter().flatten() {
                let gm = state.card(gid).power_mask();
                if (gm & mp_m) != 0 {
                    acc |= gm;
                }
            }
            acc
        }),
        (_, ArchetypeState::OtherYou(oy)) => oy
            .mentor_persona
            .map_or(0u16, |mp| state.card(mp).power_mask()),
        _ => 0,
    }
}

/// Returns true if `card_id` carries live `Charm` (or `Faith`/`Wit`/`Lust` while `Charm` is live).
fn card_can_invoke_live_charm(state: &SoloState, card_id: CardId) -> bool {
    if !is_power_live(state, Power::Charm) {
        return false;
    }
    state.card(card_id).powers.iter().any(|&p| {
        (p == Power::Charm)
            || (matches!(p, Power::Faith | Power::Wit | Power::Lust) && is_power_live(state, p))
    })
}

/// Carbon High Blindspot #1 + `[HIGH-4]` fix: wall-aware, rotation-aware O(1) scan of all 6 Patron
/// `CHARM` angles under `overlay`, counting ONLY hexes Explorer's 5-step `outlook` actually enters!
fn patron_best_charm_reachable_pts(
    state: &SoloState,
    overlay: BoardOverlay2,
    pos_mask: u16,
    outlook: &LookaheadOutlook,
) -> u8 {
    let (
        SoloArchetypeConfig::PatronTour {
            scoring,
            taste_bonus_pts,
            ..
        },
        ArchetypeState::PatronTour(pt),
    ) = (&state.config.archetype, &state.mode)
    else {
        return 0;
    };
    if *scoring == PatronScoring::ReverseLantern || pt.banked_this_turn {
        return 0;
    }
    let pc = pt.patron.pos.coord;
    let patron_mask = overlay
        .resolve(&state.board, pc)
        .map_or(0u16, |(pid, _)| state.card(pid).power_mask());
    let taste_mask = pt.taste_persona.map_or(0u16, |tp| state.card(tp).power_mask());
    let mut best = 0u8;
    for e in ALL_EDGES {
        let mut cur = pc;
        for dist in 1..=6u8 {
            cur = neighbor_coord(cur, e);
            let Some((cid, _)) = overlay.resolve(&state.board, cur) else {
                break;
            };
            if !outlook.enters(cur) || state.has_actor_scored_coord_this_turn(SoloActor::Primary, cur) {
                continue;
            }
            let cm = state.card(cid).power_mask();
            if (cm & pos_mask) == 0 {
                continue;
            }
            for &comm_id in pt.commissions.iter().flatten() {
                let c_m = state.card(comm_id).power_mask();
                if (cm & c_m) == 0 {
                    continue;
                }
                let is_dual = *scoring == PatronScoring::DualLens
                    && (patron_mask & c_m) != 0
                    && ((cm | patron_mask) & c_m) == c_m;
                let base = match scoring {
                    PatronScoring::StrictSightline | PatronScoring::ReverseLantern => {
                        if dist >= 2 { 2u8 } else { 1u8 }
                    }
                    PatronScoring::DualLens => {
                        if is_dual {
                            3u8
                        } else if dist >= 2 {
                            2u8
                        } else {
                            1u8
                        }
                    }
                    PatronScoring::DistanceScaled { cap } => dist.min(*cap).max(1),
                };
                let is_taste = taste_mask != 0 && (c_m & taste_mask) != 0;
                best = best.max(base + if is_taste { *taste_bonus_pts } else { 0 });
            }
        }
    }
    best.min(5)
}

/// Evaluates `Patron`/`Rival` standing at `pawn_coord` along `edge`:
/// returns `(weighted_ray_pts, ray_len, min_exp_to_ray_dist, fwd_is_stall)`.
fn evaluate_pawn_sightline_at(
    state: &SoloState,
    actor: SoloActor,
    pawn_coord: HexCoord,
    edge: u8,
    pos_mask: u16,
) -> (u8, u8, i16, bool) {
    let exp_c = state.explorer.pos.coord;
    let (ray, _) = sightline_ray(&state.board, pawn_coord, edge);
    let ray_len = ray.len() as u8;
    let mut best_pts = 0u8;
    let mut min_d = 6i16;
    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::PatronTour {
                scoring,
                taste_bonus_pts,
                ..
            },
            ArchetypeState::PatronTour(pt),
        ) if actor == SoloActor::Patron => {
            if *scoring == PatronScoring::ReverseLantern {
                let lantern_e = explorer_sightline_edge(state.explorer);
                let dist = is_on_sightline(&state.board, exp_c, lantern_e, pawn_coord);
                let matches_comm = state
                    .board
                    .get(&pawn_coord)
                    .is_some_and(|p| (state.card(p.card_id).power_mask() & pos_mask) != 0);
                let pts = match (dist, matches_comm) {
                    (Some(d), true) if d >= 2 => 2u8,
                    (Some(_), true) => 1u8,
                    _ => 0u8,
                };
                return (pts, ray_len, hex_distance(exp_c, pawn_coord), false);
            }
            let patron_mask = state
                .board
                .get(&pawn_coord)
                .map_or(0u16, |p| state.card(p.card_id).power_mask());
            let taste_mask = pt.taste_persona.map_or(0u16, |tp| state.card(tp).power_mask());
            for (ri, &rc) in ray.as_slice().iter().enumerate() {
                let dist = (ri + 1) as u8;
                let Some(placed) = state.board.get(&rc) else {
                    continue;
                };
                let cm = state.card(placed.card_id).power_mask();
                if (cm & pos_mask) == 0 {
                    continue;
                }
                min_d = min_d.min(hex_distance(exp_c, rc));
                for &cid in pt.commissions.iter().flatten() {
                    let c_m = state.card(cid).power_mask();
                    if (cm & c_m) == 0 {
                        continue;
                    }
                    let is_dual = *scoring == PatronScoring::DualLens
                        && (patron_mask & c_m) != 0
                        && ((cm | patron_mask) & c_m) == c_m;
                    let base = match scoring {
                        PatronScoring::StrictSightline | PatronScoring::ReverseLantern => {
                            if dist >= 2 { 2u8 } else { 1u8 }
                        }
                        PatronScoring::DualLens => {
                            if is_dual {
                                3u8
                            } else if dist >= 2 {
                                2u8
                            } else {
                                1u8
                            }
                        }
                        PatronScoring::DistanceScaled { cap } => dist.min(*cap).max(1),
                    };
                    let is_taste = taste_mask != 0 && (c_m & taste_mask) != 0;
                    best_pts = best_pts.max(base + if is_taste { *taste_bonus_pts } else { 0 });
                }
            }
            (best_pts.min(5), ray_len, min_d, false)
        }
        (_, ArchetypeState::NoHonor(_)) if actor == SoloActor::Rival => {
            let fwd = neighbor_coord(pawn_coord, edge);
            let fwd_stall = !state.board.contains_key(&fwd) || fwd == exp_c;
            (0, ray_len, hex_distance(exp_c, pawn_coord), fwd_stall)
        }
        (_, ArchetypeState::UsurpersWake(_)) if actor == SoloActor::Rival => {
            let mut hits = 0u8;
            for &rc in ray.as_slice() {
                if let Some(p) = state.board.get(&rc)
                    && (state.card(p.card_id).power_mask() & pos_mask) != 0
                {
                    hits = hits.saturating_add(1);
                    min_d = min_d.min(hex_distance(exp_c, rc));
                }
            }
            let fwd = neighbor_coord(pawn_coord, edge);
            let fwd_stall = !state.board.contains_key(&fwd)
                || fwd == exp_c
                || state
                    .board
                    .get(&fwd)
                    .is_some_and(|p| (state.card(p.card_id).power_mask() & pos_mask) == 0);
            (hits.min(3), ray_len, min_d, fwd_stall)
        }
        _ => (0, ray_len, min_d, false),
    }
}

/// Zero-alloc bounded `max_depth`-step path lookahead using `step_explorer_with_overlay2` with
/// optional coordinate footprint tracking so untouched overlays skip DFS bit-identically!
#[allow(clippy::too_many_arguments)]
fn compute_nstep_outlook_tracked(
    state: &SoloState,
    actor: SoloActor,
    start: ExplorerState,
    max_depth: u8,
    overlay: BoardOverlay2,
    pos_mask: u16,
    poison_mask: u16,
    anchors: &[HexCoord],
    nav_target: Option<HexCoord>,
    mut footprint: Option<&mut HexFootprint>,
) -> LookaheadOutlook {
    let playmat = state.config.common.board.playmat_spec();
    // Record Sightline ray + first empty extension in footprint so ray-bridging placements
    // ALWAYS re-run overlaid Sightline evaluation (exact bit-for-bit parity!).
    if let Some(fp) = footprint.as_deref_mut() {
        let record_ray_fp = |fp: &mut HexFootprint, origin: HexCoord, edge: u8| {
            let (ray, ext) = sightline_ray(&state.board, origin, edge);
            if ray.len() >= 8 {
                fp.overflow = true;
            }
            for &c in ray.as_slice() {
                fp.record(c);
            }
            if let Some(ec) = ext {
                fp.record(ec);
            }
        };
        match (&state.config.archetype, &state.mode) {
            (
                SoloArchetypeConfig::PatronTour {
                    scoring: PatronScoring::ReverseLantern,
                    ..
                },
                ArchetypeState::PatronTour(pt),
            ) => {
                let sleep_c = pt.patron.pos.coord;
                let fwd = neighbor_coord(sleep_c, pt.patron_edge);
                fp.record(sleep_c);
                fp.record(fwd);
                for e in ALL_EDGES {
                    record_ray_fp(fp, sleep_c, e);
                }
                if state.board.contains_key(&fwd) {
                    for e in ALL_EDGES {
                        record_ray_fp(fp, fwd, e);
                    }
                }
            }
            (_, ArchetypeState::PatronTour(pt)) => {
                record_ray_fp(fp, pt.patron.pos.coord, pt.patron_edge);
            }
            (
                SoloArchetypeConfig::UsurpersWake {
                    auditor_spotlight: true,
                    ..
                },
                ArchetypeState::UsurpersWake(uw),
            ) => {
                if let Some(rp) = uw.rival_pawn {
                    record_ray_fp(fp, rp.pos.coord, uw.rival_edge);
                }
            }
            (
                SoloArchetypeConfig::ShadowHunt {
                    gaze_dare: true, ..
                },
                ArchetypeState::ShadowHunt(sh),
            ) => {
                for h in &sh.hunters {
                    if !h.stunned {
                        record_ray_fp(fp, h.pos.pos.coord, h.gaze_edge);
                    }
                }
            }
            (
                SoloArchetypeConfig::TheOtherYou {
                    synergy: OtherYouSynergy::TwinSightline,
                    ..
                },
                ArchetypeState::OtherYou(oy),
            ) => {
                let other_c = if matches!(actor, SoloActor::Partner) {
                    state.explorer.pos.coord
                } else {
                    oy.partner.pos.coord
                };
                fp.record(other_c);
                for e in ALL_EDGES {
                    record_ray_fp(fp, other_c, e);
                }
            }
            _ => {}
        }
    }
    let exp_c = state.explorer.pos.coord;
    let is_commanded_npc = matches!(
        actor,
        SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron
    );
    let mut out = LookaheadOutlook {
        min_nav_dist: nav_target.map_or(0, |t| hex_distance(start.pos.coord, t)),
        min_pawn_ray_exp_dist: 6,
        max_dist_from_explorer: hex_distance(start.pos.coord, exp_c),
        ..LookaheadOutlook::default()
    };
    let record_terminal = |term_exp: ExplorerState, out: &mut LookaheadOutlook| {
        let coord = term_exp.pos.coord;
        if is_commanded_npc {
            out.max_dist_from_explorer =
                out.max_dist_from_explorer.max(hex_distance(coord, exp_c));
            if coord == exp_c {
                out.hits_explorer = true;
            }
            match (&state.mode, actor) {
                (ArchetypeState::PatronTour(pt), SoloActor::Patron) => {
                    let (pts, rlen, md, _) =
                        evaluate_pawn_sightline_at(state, actor, coord, pt.patron_edge, pos_mask);
                    out.best_pawn_sight_pts = out.best_pawn_sight_pts.max(pts);
                    out.best_pawn_ray_len = out.best_pawn_ray_len.max(rlen);
                    out.min_pawn_ray_exp_dist = out.min_pawn_ray_exp_dist.min(md);
                }
                (ArchetypeState::UsurpersWake(uw), SoloActor::Rival) => {
                    let (hits, rlen, md, stall) =
                        evaluate_pawn_sightline_at(state, actor, coord, uw.rival_edge, pos_mask);
                    out.best_pawn_sight_pts = out.best_pawn_sight_pts.max(hits);
                    out.best_pawn_ray_len = out.best_pawn_ray_len.max(rlen);
                    out.min_pawn_ray_exp_dist = out.min_pawn_ray_exp_dist.min(md);
                    if is_on_sightline(&state.board, coord, uw.rival_edge, exp_c).is_none() {
                        out.can_end_safe = true;
                    }
                    if stall {
                        out.can_stall_rival_fwd = true;
                    }
                }
                (ArchetypeState::NoHonor(nh), SoloActor::Rival) if nh.watchman.is_some() => {
                    let (_, rlen, md, stall) =
                        evaluate_pawn_sightline_at(state, actor, coord, nh.watchman_edge, pos_mask);
                    out.best_pawn_ray_len = out.best_pawn_ray_len.max(rlen);
                    out.min_pawn_ray_exp_dist = out.min_pawn_ray_exp_dist.min(md);
                    if is_on_sightline(&state.board, coord, nh.watchman_edge, exp_c).is_none() {
                        out.can_end_safe = true;
                    }
                    if stall {
                        out.can_stall_rival_fwd = true;
                    }
                }
                _ => {}
            }
        } else {
            if coord_is_end_of_move_safe(state, actor, coord) {
                out.can_end_safe = true;
            }
            match (&state.config.archetype, &state.mode) {
                (
                    SoloArchetypeConfig::PatronTour {
                        scoring: PatronScoring::ReverseLantern,
                        ..
                    },
                    ArchetypeState::PatronTour(pt),
                ) if actor == SoloActor::Primary => {
                    let lantern_e = explorer_sightline_edge(term_exp);
                    let sleep_c = pt.patron.pos.coord;
                    let fwd = neighbor_coord(sleep_c, pt.patron_edge);
                    let sleep_target = if overlay.resolve(&state.board, fwd).is_some()
                        && fwd != coord
                    {
                        fwd
                    } else {
                        sleep_c
                    };
                    if let Some(d) = is_on_sightline_with_overlay(
                        &state.board,
                        coord,
                        lantern_e,
                        sleep_target,
                        overlay,
                    ) {
                        let matches_comm = overlay
                            .resolve(&state.board, sleep_target)
                            .is_some_and(|(cid, _)| {
                                (state.card(cid).power_mask() & pos_mask) != 0
                            });
                        let pts = if matches_comm {
                            if d >= 2 { 3u8 } else { 2u8 }
                        } else {
                            1u8
                        };
                        out.best_pawn_sight_pts = out.best_pawn_sight_pts.max(pts);
                    }
                }
                (SoloArchetypeConfig::TheOtherYou { synergy, .. }, ArchetypeState::OtherYou(oy)) => {
                    let other_exp = if matches!(actor, SoloActor::Partner) {
                        state.explorer
                    } else {
                        oy.partner
                    };
                    let other_c = other_exp.pos.coord;
                    let in_syn = match synergy {
                        OtherYouSynergy::HarmonicOrbit
                        | OtherYouSynergy::CrossTwinResonance
                        | OtherYouSynergy::BandEcho => (2..=3).contains(&hex_distance(coord, other_c)),
                        OtherYouSynergy::TwinSightline => {
                            is_on_sightline_with_overlay(
                                &state.board,
                                coord,
                                explorer_sightline_edge(term_exp),
                                other_c,
                                overlay,
                            )
                            .is_some()
                                || is_on_sightline_with_overlay(
                                    &state.board,
                                    other_c,
                                    explorer_sightline_edge(other_exp),
                                    coord,
                                    overlay,
                                )
                                .is_some()
                        }
                        OtherYouSynergy::None | OtherYouSynergy::InHarmony => false,
                    };
                    if in_syn {
                        out.lands_harmonic_orbit = true;
                    }
                }
                _ => {}
            }
        }
    };

    let mut stack = [(start, 0u8, 0u8, 0u8); 24];
    stack[0] = (start, 0, 0, 0);
    let mut sp = 1usize;
    let mut expanded = 0u8;

    while sp > 0 && expanded < 28 {
        sp -= 1;
        expanded += 1;
        let (exp, depth, hits, pois) = stack[sp];
        out.max_safe_steps = out.max_safe_steps.max(depth);
        out.score_hits = out.score_hits.max(hits);
        out.poison_hits = out.poison_hits.max(pois);
        if depth >= max_depth {
            record_terminal(exp, &mut out);
            continue;
        }
        if let Some(fp) = footprint.as_deref_mut() {
            fp.record(exp.pos.coord);
            if exp.pos.portal == Portal::Outer && exp.facing == Facing::Out {
                let (nc, _) = resolve_outer_neighbor(exp.pos.coord, exp.pos.world_edge, playmat);
                fp.record(nc);
            }
        }
        match step_explorer_with_overlay2(&state.board, &state.cards, exp, playmat, overlay, None) {
            StepOutcome::DeadEnd => {
                out.hits_dead_end = true;
                let mut flipped_exp = exp;
                flipped_exp.facing = flipped_exp.facing.flip();
                record_terminal(flipped_exp, &mut out);
            }
            StepOutcome::Void => {
                out.hits_void = true;
                let mut flipped_exp = exp;
                flipped_exp.facing = flipped_exp.facing.flip();
                record_terminal(flipped_exp, &mut out);
            }
            StepOutcome::Move {
                next,
                entered_coord,
            } => {
                if is_commanded_npc && entered_coord == Some(exp_c) {
                    out.hits_explorer = true;
                }
                let (nh, np) = score_entered_coord(
                    state,
                    actor,
                    next,
                    overlay,
                    entered_coord,
                    start.pos.coord,
                    pos_mask,
                    poison_mask,
                    anchors,
                    nav_target,
                    &mut out,
                );
                if sp < stack.len() {
                    stack[sp] = (next, depth + 1, hits.saturating_add(nh), pois.saturating_add(np));
                    sp += 1;
                }
            }
            StepOutcome::Choice { options } => {
                for opt in options {
                    if is_commanded_npc && opt.entered_coord == Some(exp_c) {
                        out.hits_explorer = true;
                    }
                    let (nh, np) = score_entered_coord(
                        state,
                        actor,
                        opt.next,
                        overlay,
                        opt.entered_coord,
                        start.pos.coord,
                        pos_mask,
                        poison_mask,
                        anchors,
                        nav_target,
                        &mut out,
                    );
                    if sp < stack.len() {
                        stack[sp] = (
                            opt.next,
                            depth + 1,
                            hits.saturating_add(nh),
                            pois.saturating_add(np),
                        );
                        sp += 1;
                    }
                }
            }
        }
    }
    out
}

/// Zero-alloc bounded 5-step path lookahead wrapper (used by state & overlay encoders).
#[allow(clippy::too_many_arguments)]
fn compute_5step_outlook_tracked(
    state: &SoloState,
    actor: SoloActor,
    start: ExplorerState,
    overlay: BoardOverlay2,
    pos_mask: u16,
    poison_mask: u16,
    anchors: &[HexCoord],
    nav_target: Option<HexCoord>,
    footprint: Option<&mut HexFootprint>,
) -> LookaheadOutlook {
    compute_nstep_outlook_tracked(
        state,
        actor,
        start,
        5,
        overlay,
        pos_mask,
        poison_mask,
        anchors,
        nav_target,
        footprint,
    )
}

/// Fast zero-clone fork-branch scorer shared by `greedy_action_score` and `fast_rollout` (`[HIGH-5]`),
/// replacing 100%-tied `s0 == s1` 1-step fork evaluation!
pub(crate) fn quick_step_branch_score(state: &SoloState, branch: Option<Portal>) -> f32 {
    let SoloPhase::Move {
        actor,
        steps_remaining,
        start_coord,
        entered_other_hex_this_move,
        ..
    } = state.phase
    else {
        return 0.0;
    };
    let wants_void = match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode: HeistSubMode::WatchmanSpotlight,
                bank_target,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) => {
            let cash_pts =
                lablife_solo::modes::heist_watchman::satchel_cashout_points(nh.haul.len());
            nh.haul.len() >= 2
                || nh.bank_points.saturating_add(cash_pts) >= *bank_target
                || (!nh.haul.is_empty() && state.remaining_clock() <= 4)
        }
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                extraction_zone: ExtractionZone::VoidLeap,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) => nh.haul.len() >= 3 || nh.delve >= 3,
        _ => false,
    };
    let step_exp = get_actor_explorer(state, actor);
    let playmat = state.config.common.board.playmat_spec();
    let next_exp = match step_explorer_with_overlay2(
        &state.board,
        &state.cards,
        step_exp,
        playmat,
        BoardOverlay2::None,
        None,
    ) {
        StepOutcome::Choice { options } => {
            if branch == Some(options[1].branch) {
                options[1].next
            } else {
                options[0].next
            }
        }
        StepOutcome::Move { next, .. } => next,
        StepOutcome::DeadEnd => return -0.35,
        StepOutcome::Void => {
            return if wants_void { 0.35 } else { -0.25 };
        }
    };
    let (pos_mask, poison_mask, sec_mask) = observable_target_masks(state);
    let (actor_pos, actor_poison) = match actor {
        SoloActor::Primary => (pos_mask, poison_mask),
        SoloActor::Partner => (sec_mask, 0),
        SoloActor::Patron | SoloActor::Rival => (pos_mask, 0),
        SoloActor::Hunter(_) => (0, 0),
    };
    let anchors = objective_anchors(state);
    let nav_target = if let ArchetypeState::OtherYou(oy) = &state.mode {
        match actor {
            SoloActor::Primary => Some(oy.partner.pos.coord),
            SoloActor::Partner => Some(state.explorer.pos.coord),
            SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => primary_nav_target(state),
        }
    } else {
        primary_nav_target(state)
    };
    let rem = steps_remaining.saturating_sub(1);
    let o = compute_nstep_outlook_tracked(
        state,
        actor,
        next_exp,
        rem,
        BoardOverlay2::None,
        actor_pos,
        actor_poison,
        &anchors,
        nav_target,
        None,
    );
    match actor {
        SoloActor::Hunter(_) => {
            let mut s = f32::from(o.max_dist_from_explorer) * 0.14;
            if o.hits_explorer {
                s -= 0.45;
            }
            if !o.hits_dead_end && !o.hits_void {
                s += 0.04;
            }
            s
        }
        SoloActor::Patron => {
            let mut s = f32::from(o.best_pawn_sight_pts) * 0.14
                + f32::from(o.best_pawn_ray_len) * 0.03
                - f32::from(o.min_pawn_ray_exp_dist) * 0.025;
            if o.hits_explorer {
                s -= 0.12;
            }
            s
        }
        SoloActor::Rival => {
            let mut s = 0.0f32;
            if !state.turn_moved {
                s += f32::from(o.best_pawn_sight_pts) * 0.10;
            }
            if o.can_end_safe {
                s += 0.16;
            }
            if o.can_stall_rival_fwd {
                s += 0.10;
            }
            if o.hits_explorer {
                s -= 0.25;
            }
            s
        }
        SoloActor::Primary | SoloActor::Partner => {
            let mut s = f32::from(o.score_hits) * 0.28 - f32::from(o.poison_hits) * 0.35;
            let exited = entered_other_hex_this_move
                || o.leaves_start
                || next_exp.pos.coord != start_coord;
            if exited {
                let idle = if matches!(actor, SoloActor::Partner) {
                    state.partner_idle_turns
                } else {
                    state.primary_idle_turns
                };
                s += if state.config.common.restless_labyrinth && idle >= 1 {
                    0.32
                } else {
                    0.12
                };
            } else if state.config.common.restless_labyrinth {
                s -= 0.22;
            }
            if o.can_end_safe {
                s += 0.18;
            } else {
                s -= 0.24;
            }
            if o.lands_harmonic_orbit {
                s += 0.10;
            }
            if o.best_pawn_sight_pts > 0 {
                s += 0.22 * f32::from(o.best_pawn_sight_pts);
            }
            if o.hits_dead_end {
                s -= 0.06;
            }
            if o.hits_void {
                s += if wants_void { 0.38 } else { -0.04 };
            }
            s += f32::from(o.max_safe_steps) * 0.025;
            if let Some(t) = nav_target {
                let mut d_start = hex_distance(step_exp.pos.coord, t);
                if let (
                    SoloArchetypeConfig::TheOtherYou {
                        collision_rule: TwinCollisionRule::LoseLife,
                        ..
                    },
                    ArchetypeState::OtherYou(oy),
                ) = (&state.config.archetype, &state.mode)
                    && !oy.spent_a
                    && !oy.spent_b
                {
                    d_start = d_start.max(2);
                }
                s += f32::from(d_start - o.min_nav_dist) * 0.06;
            }
            s
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn score_entered_coord(
    state: &SoloState,
    actor: SoloActor,
    next_exp: ExplorerState,
    overlay: BoardOverlay2,
    entered: Option<HexCoord>,
    start_coord: HexCoord,
    pos_mask: u16,
    poison_mask: u16,
    anchors: &[HexCoord],
    nav_target: Option<HexCoord>,
    out: &mut LookaheadOutlook,
) -> (u8, u8) {
    let Some(ec) = entered else {
        return (0, 0);
    };
    out.record_entered(ec);
    if ec != start_coord {
        out.leaves_start = true;
    }
    if ec == HexCoord::ORIGIN {
        out.reaches_origin = true;
    }
    if anchors.contains(&ec) && ec != start_coord {
        out.reaches_anchor = true;
    }
    if let Some(t) = nav_target {
        let mut d = hex_distance(ec, t);
        if let (
            SoloArchetypeConfig::TheOtherYou {
                collision_rule: TwinCollisionRule::LoseLife,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) = (&state.config.archetype, &state.mode)
            && !oy.spent_a
            && !oy.spent_b
        {
            // Clamp at HarmonicOrbit sweet spot (d = 2) so nav reward never pulls Twins into d = 0 collision!
            d = d.max(2);
        }
        out.min_nav_dist = out.min_nav_dist.min(d);
    }
    let Some((cid, _)) = overlay.resolve(&state.board, ec) else {
        return (0, 0);
    };
    let cm = state.card(cid).power_mask();
    let already_scored = state.has_actor_scored_coord_this_turn(actor, ec);
    let hit = match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::PatronTour {
                scoring,
                taste_bonus_pts,
                ..
            },
            ArchetypeState::PatronTour(pt),
        ) => {
            if *scoring == PatronScoring::ReverseLantern {
                if actor == SoloActor::Patron
                    && !pt.banked_this_turn
                    && (cm & pos_mask) != 0
                    && let Some(dist) = is_on_sightline_with_overlay(
                        &state.board,
                        state.explorer.pos.coord,
                        explorer_sightline_edge(state.explorer),
                        ec,
                        overlay,
                    )
                {
                    if dist >= 2 { 2 } else { 1 }
                } else {
                    0
                }
            } else if actor == SoloActor::Primary
                && !pt.banked_this_turn
                && !already_scored
                && (cm & pos_mask) != 0
                && let Some(dist) = is_on_sightline_with_overlay(
                    &state.board,
                    pt.patron.pos.coord,
                    pt.patron_edge,
                    ec,
                    overlay,
                )
            {
                let patron_mask = overlay
                    .resolve(&state.board, pt.patron.pos.coord)
                    .map_or(0u16, |(pid, _)| state.card(pid).power_mask());
                let taste_mask = pt.taste_persona.map_or(0u16, |tp| state.card(tp).power_mask());
                let mut best_pts = 0u8;
                for &comm_id in pt.commissions.iter().flatten() {
                    let c_mask = state.card(comm_id).power_mask();
                    if (cm & c_mask) == 0 {
                        continue;
                    }
                    let is_dual = *scoring == PatronScoring::DualLens
                        && (patron_mask & c_mask) != 0
                        && ((cm | patron_mask) & c_mask) == c_mask;
                    let base = match scoring {
                        PatronScoring::StrictSightline | PatronScoring::ReverseLantern => {
                            if dist >= 2 { 2u8 } else { 1u8 }
                        }
                        PatronScoring::DualLens => {
                            if is_dual {
                                3u8
                            } else if dist >= 2 {
                                2u8
                            } else {
                                1u8
                            }
                        }
                        PatronScoring::DistanceScaled { cap } => dist.min(*cap).max(1),
                    };
                    let is_taste = taste_mask != 0 && (c_mask & taste_mask) != 0;
                    best_pts = best_pts.max(base + if is_taste { *taste_bonus_pts } else { 0 });
                }
                best_pts
            } else {
                0
            }
        }
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode: HeistSubMode::WatchmanSpotlight,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) => {
            if actor == SoloActor::Primary {
                if ec == HexCoord::ORIGIN && !nh.haul.is_empty() {
                    nh.haul.len().min(3) as u8
                } else {
                    u8::from(!nh.stashed_this_turn && !already_scored && (cm & pos_mask) != 0)
                }
            } else {
                0
            }
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                auditor_spotlight: true,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            if actor == SoloActor::Primary && !already_scored && (cm & pos_mask) != 0 {
                let in_spot = uw.rival_pawn.is_some_and(|rp| {
                    is_on_sightline_with_overlay(
                        &state.board,
                        rp.pos.coord,
                        uw.rival_edge,
                        ec,
                        overlay,
                    )
                    .is_some()
                });
                if in_spot { 2 } else { 1 }
            } else {
                0
            }
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                dare_bonus,
                gaze_dare,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => {
            if actor == SoloActor::Primary && !already_scored && (cm & pos_mask) != 0 {
                let is_dare = if *gaze_dare {
                    sh.hunters.iter().any(|h| {
                        !h.stunned
                            && is_on_sightline_with_overlay(
                                &state.board,
                                h.pos.pos.coord,
                                h.gaze_edge,
                                ec,
                                overlay,
                            )
                            .is_some()
                    })
                } else {
                    *dare_bonus
                        && sh
                            .hunters
                            .iter()
                            .any(|h| hex_distance(h.pos.pos.coord, ec) == 1)
                };
                if is_dare { 2 } else { 1 }
            } else {
                0
            }
        }
        (SoloArchetypeConfig::TheOtherYou { synergy, .. }, ArchetypeState::OtherYou(oy)) => {
            if matches!(actor, SoloActor::Primary | SoloActor::Partner) {
                let (other_actor, other_exp, own_spent, other_spent, other_goal) =
                    if matches!(actor, SoloActor::Partner) {
                        (SoloActor::Primary, state.explorer, oy.spent_b, oy.spent_a, oy.goal_a)
                    } else {
                        (SoloActor::Partner, oy.partner, oy.spent_a, oy.spent_b, oy.goal_b)
                    };
                let other_c = other_exp.pos.coord;
                let other_mask = if other_spent {
                    0
                } else {
                    other_goal.map_or(0, |id| state.card(id).power_mask())
                };
                let (in_synergy, eye_contact) = match synergy {
                    OtherYouSynergy::HarmonicOrbit | OtherYouSynergy::CrossTwinResonance => {
                        ((2..=3).contains(&hex_distance(ec, other_c)), false)
                    }
                    OtherYouSynergy::TwinSightline => {
                        let a_sees_b = is_on_sightline_with_overlay(
                            &state.board,
                            ec,
                            explorer_sightline_edge(next_exp),
                            other_c,
                            overlay,
                        )
                        .is_some();
                        let b_sees_a = is_on_sightline_with_overlay(
                            &state.board,
                            other_c,
                            explorer_sightline_edge(other_exp),
                            ec,
                            overlay,
                        )
                        .is_some();
                        (a_sees_b || b_sees_a, a_sees_b && b_sees_a)
                    }
                    OtherYouSynergy::None
                    | OtherYouSynergy::InHarmony
                    | OtherYouSynergy::BandEcho => (false, false),
                };
                let own_hit = !own_spent && !already_scored && (cm & pos_mask) != 0;
                let sib_hit = in_synergy
                    && !other_spent
                    && !state.has_actor_scored_coord_this_turn(other_actor, ec)
                    && (cm & other_mask) != 0;
                let base_hits = u8::from(own_hit) + u8::from(sib_hit);
                if base_hits > 0 && eye_contact && !oy.mentor_triggered_this_turn {
                    base_hits.saturating_add(1)
                } else {
                    base_hits
                }
            } else {
                0
            }
        }
        _ => u8::from((cm & pos_mask) != 0 && !already_scored),
    };
    let mut pois = u8::from((cm & poison_mask) != 0);
    // Mid-move lethal collision check (`solo-v7` fix): both ShadowHunt Hunter contact (even when
    // stunned!) and OtherYou LoseLife Twin contact trigger immediately on hex entry (Steps 1..5)!
    if !state.is_sanctuary_active() {
        match (&state.config.archetype, &state.mode) {
            (SoloArchetypeConfig::ShadowHunt { .. }, ArchetypeState::ShadowHunt(sh))
                if actor == SoloActor::Primary
                    && sh.hunters.iter().any(|h| h.pos.pos.coord == ec) =>
            {
                pois = pois.saturating_add(1);
            }
            (
                SoloArchetypeConfig::TheOtherYou {
                    collision_rule: TwinCollisionRule::LoseLife,
                    ..
                },
                ArchetypeState::OtherYou(oy),
            ) if matches!(actor, SoloActor::Primary | SoloActor::Partner) => {
                let other_c = if matches!(actor, SoloActor::Partner) {
                    state.explorer.pos.coord
                } else {
                    oy.partner.pos.coord
                };
                if ec == other_c {
                    pois = pois.saturating_add(1);
                }
            }
            _ => {}
        }
    }
    (hit, pois)
}

fn write_outlook_slice(dst: &mut [f32], o: LookaheadOutlook) {
    dst[0] = f32::from(o.max_safe_steps) / 5.0;
    dst[1] = f32::from(o.score_hits.min(3)) / 3.0;
    dst[2] = f32::from(o.poison_hits.min(2)) / 2.0;
    dst[3] = f32::from(o.hits_dead_end);
    dst[4] = f32::from(o.hits_void);
    dst[5] = f32::from(o.leaves_start);
    dst[6] = f32::from(o.reaches_anchor);
    dst[7] = f32::from(o.reaches_origin);
}

/// Strictly **observable-only** GPU-ready state encoder (`STATE_DIM = 384`).
/// Never inspects `draw_pile[known_top .. len-known_bottom]`, `clock_pile`, `unseen_reserve`,
/// or unrevealed `tribute_piles` card IDs!
pub fn encode_solo_state_features(state: &SoloState) -> [f32; STATE_DIM] {
    let mut out = [0.0f32; STATE_DIM];
    // [0..12]: phase one-hot (`ChooseLead` occupies slot 11; `GameOver` is all-zeros)
    let phase_idx = match state.phase {
        SoloPhase::SetupAssignTributes => Some(0),
        SoloPhase::ChooseTurnOrder => Some(1),
        SoloPhase::PlayCard { .. } => Some(2),
        SoloPhase::ChoosePower { .. } => Some(3),
        SoloPhase::ResolvePower { .. } => Some(4),
        SoloPhase::Move { .. } => Some(5),
        SoloPhase::ChooseSwapGoal { .. } => Some(6),
        SoloPhase::ChooseLuckDiscard { .. } => Some(7),
        SoloPhase::ChooseOuroborosRewardRotate => Some(8),
        SoloPhase::ChooseCasingTheft { .. } => Some(9),
        SoloPhase::ChoosePeekOrder { .. } => Some(10),
        SoloPhase::ChooseLead => Some(11),
        SoloPhase::GameOver { .. } => None,
    };
    if let Some(pi) = phase_idx {
        out[pi] = 1.0;
    }

    // [12..24]: core global observable scalars
    out[12] = state.turn as f32 / 40.0;
    out[13] = state.remaining_clock() as f32 / 48.0;
    out[14] = state.board.len() as f32 / 37.0;
    out[15] = state.hand.len() as f32 / 5.0;
    out[16] = state.discard_pile.len() as f32 / 60.0;
    out[17] = f32::from(state.is_sanctuary_active());
    out[18] = f32::from(state.is_sanctuary_on_cooldown());
    out[19] = f32::from(state.turn_played_card);
    out[20] = f32::from(state.turn_moved);
    out[21] = f32::from(state.turn_loud);
    out[22] = f32::from(state.turn_score_gained) / 4.0;
    out[23] = f32::from(state.primary_triggered_hex.is_some());

    // [24..32]: primary explorer state & rotary streaks
    out[24] = f32::from(state.explorer.pos.coord.q) / 6.0;
    out[25] = f32::from(state.explorer.pos.coord.r) / 6.0;
    out[26] = f32::from(state.explorer.pos.world_edge) / 5.0;
    out[27] = state.explorer.pos.portal as u8 as f32 / 2.0;
    out[28] = state.explorer.facing as u8 as f32;
    out[29] = f32::from(state.primary_idle_turns.min(3)) / 3.0;
    out[30] = f32::from(state.partner_idle_turns.min(3)) / 3.0;
    out[31] = if state.telemetry.total_move_phases > 0 {
        state.telemetry.stall_rotary_move_phases as f32 / state.telemetry.total_move_phases as f32
    } else {
        0.0
    };

    // [32..48]: hand power counts
    for &cid in &state.hand {
        for p in state.card(cid).powers {
            out[32 + p.index()] += 0.33;
        }
    }

    // [48..64]: board power density (public)
    let inv_board = if state.board.is_empty() {
        0.0
    } else {
        1.0 / state.board.len() as f32
    };
    for placed in state.board.values() {
        for p in state.card(placed.card_id).powers {
            out[48 + p.index()] += inv_board;
        }
    }

    // [64..80]: discard power counts (public card counting!)
    for &cid in &state.discard_pile {
        for p in state.card(cid).powers {
            out[64 + p.index()] += 0.1;
        }
    }

    // [80..96]: active chain powers mask
    for p in Power::ALL {
        if (state.turn_chain_powers_mask & p.bit()) != 0 {
            out[80 + p.index()] = 1.0;
        }
    }

    // [96..112]: ONLY observable top peeked deck cards (1.0 for immediate flip draw_pile[0],
    // 0.35 for deeper known cards so NoHonor distinguishes lethal flip from safe hand refill!).
    let kt = state.known_top_deck_count.min(state.draw_pile.len());
    for (idx, &cid) in state.draw_pile[..kt].iter().enumerate() {
        let w = if idx == 0 { 1.0 } else { 0.35 };
        for p in state.card(cid).powers {
            out[96 + p.index()] += w;
        }
    }

    // [112..128]: ONLY observable bottom-tucked deck cards
    let len = state.draw_pile.len();
    let kb = state.known_bottom_deck_count.min(len.saturating_sub(kt));
    for &cid in &state.draw_pile[len - kb..] {
        for p in state.card(cid).powers {
            out[112 + p.index()] += 0.5;
        }
    }

    // [128..144]: positive target mask; [144..160]: poison / bust mask; [192..208]: secondary target mask
    let (pos_mask, poison_mask, sec_mask) = observable_target_masks(state);
    for p in Power::ALL {
        if (pos_mask & p.bit()) != 0 {
            out[128 + p.index()] = 1.0;
        }
        if (poison_mask & p.bit()) != 0 {
            out[144 + p.index()] = 1.0;
        }
        if (sec_mask & p.bit()) != 0 {
            out[192 + p.index()] = 1.0;
        }
    }

    // [160..192]: archetype-specific observable state
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            out[160] = f32::from(oy.partner.pos.coord.q) / 6.0;
            out[161] = f32::from(oy.partner.pos.coord.r) / 6.0;
            out[162] = f32::from(oy.hits_a) / 4.0;
            out[163] = f32::from(oy.hits_b) / 4.0;
            out[164] = oy.banked_a.len() as f32 / 6.0;
            out[165] = oy.banked_b.len() as f32 / 6.0;
            out[166] = f32::from(oy.lives) / 5.0;
            out[167] = f32::from(oy.lead_is_a);
            out[168] = f32::from(oy.pending_bank_a);
            out[169] = f32::from(oy.pending_bank_b);
            let twin_dist = hex_distance(state.explorer.pos.coord, oy.partner.pos.coord);
            out[170] = f32::from(twin_dist) / 6.0;
            out[171] = oy.partner.facing as u8 as f32;
            out[172] = f32::from(oy.partner.pos.world_edge) / 5.0;
            out[173] = oy.partner.pos.portal as u8 as f32 / 2.0;
            out[174] = f32::from(oy.partner_triggered_hex.is_some());
            out[175] = f32::from((2..=3).contains(&twin_dist));
        }
        ArchetypeState::ShadowHunt(sh) => {
            out[160] = f32::from(sh.points) / 20.0;
            out[161] = f32::from(sh.torches) / 4.0;
            out[162] = f32::from(sh.goal_hits.iter().copied().max().unwrap_or(0)) / 4.0;
            out[163] = f32::from(sh.wall_phase_parity);
            out[164] = f32::from(sh.hunters.first().is_some_and(|h| h.command_moved_this_turn));
            out[165] = f32::from(sh.hunters.get(1).is_some_and(|h| h.command_moved_this_turn));
            for (i, h) in sh.hunters.iter().take(2).enumerate() {
                let b = 166 + i * 5;
                out[b] = f32::from(h.pos.pos.coord.q) / 6.0;
                out[b + 1] = f32::from(h.pos.pos.coord.r) / 6.0;
                out[b + 2] = f32::from(hex_distance(h.pos.pos.coord, state.explorer.pos.coord)) / 6.0;
                out[b + 3] = f32::from(h.idle_turns.min(3)) / 3.0;
                out[b + 4] = h.mislead_edge.map_or(-0.2, |e| f32::from(e) / 5.0);
            }
            if sh.hunters.len() == 1 && sh.goals.len() >= 2 {
                out[171] = f32::from(sh.banked_this_turn);
                out[172] = sh.goals.iter().filter(|g| g.is_some()).count() as f32 / 3.0;
                out[173] = f32::from(sh.goal_hits.get(1).copied().unwrap_or(0)) / 4.0;
                out[174] = f32::from(sh.goal_hits.get(2).copied().unwrap_or(0)) / 4.0;
            }
        }
        ArchetypeState::DevilsArithmetic(da) => {
            for i in 0..3 {
                out[160 + i] = f32::from(da.tribute_counts[i]) / 6.0;
                out[163 + i] = f32::from(da.tribute_counts[i] == 0);
                out[166 + i] = f32::from(da.contradiction_scores[i]) / 5.0;
            }
            out[169 + (da.role_offset as usize).min(2)] = 1.0;
            out[172] = f32::from(da.lives) / 4.0;
            out[173] = da.overpay_events as f32 / 4.0;
            out[174] = da.muted_slot.map_or(-0.2, |s| f32::from(s) / 2.0);
            out[175] = da.dividend_used.iter().filter(|&&b| b).count() as f32 / 3.0;
        }
        ArchetypeState::NoHonor(nh) => {
            out[160] = nh.haul.len() as f32 / 6.0;
            out[161] = nh.bank.len() as f32 / 10.0;
            out[162] = f32::from(nh.delve) / 10.0;
            out[163] = f32::from(nh.bank_points) / 16.0;
            out[164] = f32::from(nh.escapes_remaining) / 4.0;
            out[165] = f32::from(nh.lives) / 3.0;
            out[166] = f32::from(nh.cased_this_turn);
            out[167] = f32::from(nh.escaped_this_turn);
            out[168] = f32::from(hex_distance(state.explorer.pos.coord, HexCoord::ORIGIN)) / 6.0;
            // Exact exposed haul power count (proxy for next-flip bust risk!).
            out[169] = poison_mask.count_ones() as f32 / 16.0;
            // Explicit observable top-card & ChooseCasingTheft bust indicators (fixes value blindspot!).
            out[170] = if kt >= 1 {
                f32::from((state.card(state.draw_pile[0]).power_mask() & poison_mask) != 0)
            } else {
                0.0
            };
            out[171] = f32::from(kt >= 1);
            if let SoloPhase::ChooseCasingTheft { options } = state.phase {
                let b0 = (state.card(options[0]).power_mask() & poison_mask) != 0;
                let b1 = (state.card(options[1]).power_mask() & poison_mask) != 0;
                out[172] = f32::from(b0 && b1);
                out[173] = f32::from(b0 || b1);
            }
            out[174] = if kt >= 2 {
                f32::from((state.card(state.draw_pile[1]).power_mask() & poison_mask) != 0)
            } else {
                0.0
            };
            out[175] = f32::from(kt >= 2);
        }
        ArchetypeState::UsurpersWake(uw) => {
            out[160] = uw.player_claimed.len() as f32 / 15.0;
            out[161] = uw.rival_claimed.len() as f32 / 15.0;
            out[162] = f32::from(uw.hazard_debt) / 8.0;
            out[164] = f32::from(uw.claims_this_turn) / 3.0;
            out[165] = f32::from(uw.rival_embargoed_this_turn);
            out[166] = f32::from(uw.rival_frozen_this_turn);
            for i in 0..uw.slots.len().min(4) {
                out[168 + i] = f32::from(uw.slots[i].is_some());
            }
            out[172] = f32::from(uw.rival_stunned);
            out[173] = f32::from(uw.rival_stunned_pending);
            out[174] = f32::from(uw.denied_rival_this_turn);
            if let Some(rp) = uw.rival_pawn {
                out[163] = f32::from(uw.rival_edge) / 5.0;
                out[167] = f32::from(uw.score_points) / 15.0;
                out[175] = f32::from(hex_distance(rp.pos.coord, state.explorer.pos.coord)) / 6.0;
            } else {
                out[163] = f32::from(uw.rival_dir_right);
                out[167] = f32::from(uw.rival_slot) / 3.0;
                out[175] = f32::from(uw.lead_streak) / 3.0;
            }
        }
        ArchetypeState::PatronTour(pt) => {
            let (ray, _) = sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge);
            let in_sight = is_on_sightline(
                &state.board,
                pt.patron.pos.coord,
                pt.patron_edge,
                state.explorer.pos.coord,
            )
            .is_some();
            out[160] = f32::from(pt.patron.pos.coord.q) / 6.0;
            out[161] = f32::from(pt.patron.pos.coord.r) / 6.0;
            out[162] = f32::from(pt.patron_edge) / 5.0;
            out[163] = f32::from(pt.points) / 16.0;
            out[164] = pt.commissions.iter().filter(|c| c.is_some()).count() as f32 / 3.0;
            out[165] = f32::from(pt.banked_this_turn);
            out[166] = f32::from(pt.patron_locked_this_turn);
            out[167] = f32::from(pt.patron_command_moved_this_turn);
            out[168] = f32::from(hex_distance(pt.patron.pos.coord, state.explorer.pos.coord)) / 6.0;
            out[169] = f32::from(in_sight);
            out[170] = ray.len() as f32 / 6.0;
            out[171] = f32::from(pt.taste_persona.is_some());
            out[172] = pt.banked_commissions.len() as f32 / 10.0;
            out[173] = pt.restless_burns as f32 / 4.0;
        }
        ArchetypeState::Ferryman(f) => {
            out[160] = f32::from(f.passenger_coord.q) / 6.0;
            out[161] = f32::from(f.passenger_coord.r) / 6.0;
            out[162] = f32::from(f.dest_coord.q) / 6.0;
            out[163] = f32::from(f.dest_coord.r) / 6.0;
            out[164] = f32::from(f.carrying);
            out[165] = f32::from(f.validation_mask) / 3.0;
            out[166] = f.delivered_fares.len() as f32 / 5.0;
            out[167] = f32::from(f.travel_allowance) / 8.0;
            out[168] = f32::from(hex_distance(state.explorer.pos.coord, f.passenger_coord)) / 6.0;
            out[169] = f32::from(hex_distance(state.explorer.pos.coord, f.dest_coord)) / 6.0;
        }
        ArchetypeState::Ouroboros(ob) => {
            for (i, g) in ob.gate_coords.iter().enumerate() {
                out[160 + i * 3] = f32::from(g.q) / 6.0;
                out[161 + i * 3] = f32::from(g.r) / 6.0;
                out[162 + i * 3] = f32::from(hex_distance(state.explorer.pos.coord, *g)) / 6.0;
            }
            out[169] = f32::from(ob.lives) / 4.0;
            out[170] = f32::from(ob.reward_available);
        }
    }

    // [176..180] + [190..192]: uniform `last_placed_coord` context across ALL 7 archetypes
    // (eliminates 100% of Depth-1 `ChoosePower` cache collisions on dist >= 2 placements/rotations!).
    let nav_target = primary_nav_target(state);
    if let Some(lp) = state.last_placed_coord {
        out[176] = f32::from(lp.q) / 6.0;
        out[177] = f32::from(lp.r) / 6.0;
        let ref_coord = nav_target.unwrap_or(state.explorer.pos.coord);
        out[178] = 1.0 / (1.0 + f32::from(hex_distance(lp, ref_coord)));
        if let Some(placed) = state.board.get(&lp) {
            let wm = rotate_portal_mask(
                card_outer_portal_mask(&state.cards, placed.card_id),
                placed.rotation,
            );
            out[179] = f32::from(open_frontier_portals_on(state, lp, wm)) / 4.0;
            out[190] = f32::from(placed.rotation) / 5.0;
            out[191] = f32::from(wm) / 63.0;
        }
    }

    // [180..190]: active SoloPhase::Move context (active actor, remaining steps, MoveKind, flags)
    if let SoloPhase::Move {
        actor,
        steps_remaining,
        kind,
        hit_hazard_this_move,
        entered_other_hex_this_move,
        ..
    } = state.phase
    {
        out[180] = f32::from(matches!(actor, SoloActor::Primary));
        out[181] = f32::from(matches!(actor, SoloActor::Partner));
        out[182] = f32::from(matches!(
            actor,
            SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron
        ));
        out[183] = f32::from(steps_remaining) / 5.0;
        out[184] = f32::from(matches!(kind, MoveKind::Gusto));
        out[185] = f32::from(matches!(kind, MoveKind::Command { .. }));
        out[186] = f32::from(matches!(
            kind,
            MoveKind::Command {
                split_pivot_available: true,
                ..
            }
        ));
        out[187] = f32::from(entered_other_hex_this_move);
        out[188] = f32::from(hit_hazard_this_move);
        out[189] = f32::from(matches!(kind, MoveKind::CursedMarch));
    }

    // Audit Loop 7 `[CRITICAL-1]`: NEVER overwrite `out[192..208]` (`sec_mask`)!
    // Write spatial scalars strictly into verified permanently-zero per-archetype slots:
    // - `UsurpersWake` (8), `PatronTour` (4), `ShadowHunt` (2) all have `poison_mask == 0` -> `out[144..152]`.
    // - `NoHonor` (`WatchmanSpotlight`) writes into `out[370..378]` below (after `[364..370]`).
    // - `OtherYou` writes into permanently-zero `poison_hits` outlook slots `out[350, 358, 366]` below!
    match (&state.config.archetype, &state.mode) {
        (_, ArchetypeState::UsurpersWake(uw)) if uw.rival_pawn.is_some() => {
            if let Some(rp) = uw.rival_pawn {
                let (ray, _) = sightline_ray(&state.board, rp.pos.coord, uw.rival_edge);
                let in_spot = is_on_sightline(
                    &state.board,
                    rp.pos.coord,
                    uw.rival_edge,
                    state.explorer.pos.coord,
                )
                .is_some();
                let fwd = neighbor_coord(rp.pos.coord, uw.rival_edge);
                let open_mask = uw
                    .slots
                    .iter()
                    .flatten()
                    .fold(0u16, |acc, &id| acc | state.card(id).power_mask());
                out[144] = f32::from(rp.pos.coord.q) / 6.0;
                out[145] = f32::from(rp.pos.coord.r) / 6.0;
                out[146] = f32::from(in_spot);
                out[147] = ray.len() as f32 / 6.0;
                out[148] = f32::from(!state.board.contains_key(&fwd) || fwd == state.explorer.pos.coord);
                out[149] = f32::from(
                    state
                        .board
                        .get(&fwd)
                        .is_some_and(|p| (state.card(p.card_id).power_mask() & open_mask) != 0),
                );
                out[150] = f32::from(uw.rival_edge_locked_this_turn);
                out[151] = f32::from(uw.rival_command_moved_this_turn);
            }
        }
        (_, ArchetypeState::PatronTour(pt)) => {
            if let Some((nray, _)) =
                predict_next_sightline_ray_with_overlay(state, BoardOverlay2::None)
            {
                out[144] = nray.len() as f32 / 6.0;
            }
            let taste_m = causal_persona_target_mask(state);
            let taste_slots = pt
                .commissions
                .iter()
                .flatten()
                .filter(|&&cid| (state.card(cid).power_mask() & taste_m) != 0)
                .count();
            out[145] = taste_slots as f32 / 3.0;
            out[146] = (pt.diva_selfies as f32 / 4.0).clamp(0.0, 1.0);
            let exp_beam = is_on_sightline(
                &state.board,
                state.explorer.pos.coord,
                explorer_sightline_edge(state.explorer),
                pt.patron.pos.coord,
            )
            .is_some();
            out[147] = f32::from(exp_beam);
        }
        (_, ArchetypeState::ShadowHunt(sh)) => {
            let in_gaze = sh.hunters.iter().any(|h| {
                !h.stunned
                    && is_on_sightline(
                        &state.board,
                        h.pos.pos.coord,
                        h.gaze_edge,
                        state.explorer.pos.coord,
                    )
                    .is_some()
            });
            out[144] = f32::from(in_gaze);
            out[145] = f32::from(sh.dared_this_turn);
            if matches!(
                state.config.archetype,
                SoloArchetypeConfig::ShadowHunt {
                    stalker_stun_on_match: true,
                    ..
                }
            ) && let Some(sp) = sh.stalker_persona
            {
                let sp_m = state.card(sp).power_mask();
                let matching = sh
                    .goals
                    .iter()
                    .flatten()
                    .filter(|&&gid| (state.card(gid).power_mask() & sp_m) != 0)
                    .count();
                out[146] = matching as f32 / 3.0;
            }
        }
        _ => {}
    }

    // [208..348] (7 × 20 = 140 dims): local 7-hex neighborhood centered on the actively moving
    // actor (including `COMMAND`ed `Patron`/`Rival`/`Hunter`, `[CRITICAL-3]`!).
    let active_actor = match state.phase {
        SoloPhase::Move { actor, .. } => actor,
        SoloPhase::SetupAssignTributes
        | SoloPhase::ChooseLead
        | SoloPhase::ChooseTurnOrder
        | SoloPhase::PlayCard { .. }
        | SoloPhase::ChoosePower { .. }
        | SoloPhase::ResolvePower { .. }
        | SoloPhase::ChooseSwapGoal { .. }
        | SoloPhase::ChooseLuckDiscard { .. }
        | SoloPhase::ChooseOuroborosRewardRotate
        | SoloPhase::ChooseCasingTheft { .. }
        | SoloPhase::ChoosePeekOrder { .. }
        | SoloPhase::GameOver { .. } => lead_actor(state),
    };
    let active_exp = get_actor_explorer(state, active_actor);
    let eff_poison_mask = if state.is_sanctuary_active()
        && matches!(state.mode, ArchetypeState::DevilsArithmetic(_))
    {
        0
    } else {
        poison_mask
    };
    let (active_pos_mask, active_poison_mask) = match active_actor {
        SoloActor::Partner => (sec_mask, 0),
        SoloActor::Primary | SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {
            (pos_mask, eff_poison_mask)
        }
    };
    let active_trig = match active_actor {
        SoloActor::Partner => {
            if let ArchetypeState::OtherYou(oy) = &state.mode {
                oy.partner_triggered_hex
            } else {
                None
            }
        }
        SoloActor::Primary | SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {
            state.primary_triggered_hex
        }
    };
    let center = active_exp.pos.coord;
    let anchors = objective_anchors(state);
    let mut ring = [center; 7];
    for e in ALL_EDGES {
        ring[1 + e as usize] = neighbor_coord(center, e);
    }
    let center_portal_mask = state.board.get(&center).map_or(0u8, |p| {
        rotate_portal_mask(card_outer_portal_mask(&state.cards, p.card_id), p.rotation)
    });
    for (slot_idx, coord) in ring.into_iter().enumerate() {
        let base = 208 + slot_idx * 20;
        let Some(placed) = state.board.get(&coord) else {
            continue;
        };
        let card = state.card(placed.card_id);
        out[base] = 1.0;
        let wmask = rotate_portal_mask(card_outer_portal_mask(&state.cards, placed.card_id), placed.rotation);
        for e in ALL_EDGES {
            out[base + 1 + e as usize] = f32::from((wmask & (1u8 << e)) != 0);
        }
        let mut counts = [0u8; 5];
        for t in card.tiles {
            let idx = match t {
                TileType::Wall => 0,
                TileType::Loop => 1,
                TileType::East => 2,
                TileType::West => 3,
                TileType::Fork => 4,
            };
            counts[idx] += 1;
        }
        for k in 0..5 {
            out[base + 7 + k] = f32::from(counts[k]) / 6.0;
        }
        // Edge connectivity to center hex
        out[base + 12] = if slot_idx == 0 {
            1.0
        } else {
            let e = (slot_idx - 1) as u8;
            let opp = opposite_edge(e);
            f32::from((center_portal_mask & (1u8 << e)) != 0 && (wmask & (1u8 << opp)) != 0)
        };
        let cm = card.power_mask();
        out[base + 13] = f32::from((cm & active_pos_mask) != 0);
        out[base + 14] = f32::from((cm & active_poison_mask) != 0);
        out[base + 15] = if matches!(
            active_actor,
            SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron
        ) {
            f32::from(state.explorer.pos.coord == coord)
        } else {
            match &state.mode {
                ArchetypeState::OtherYou(oy) => {
                    let other_c = if matches!(active_actor, SoloActor::Partner) {
                        state.explorer.pos.coord
                    } else {
                        oy.partner.pos.coord
                    };
                    f32::from(other_c == coord)
                }
                ArchetypeState::ShadowHunt(sh) => {
                    f32::from(sh.hunters.iter().any(|h| h.pos.pos.coord == coord))
                }
                ArchetypeState::UsurpersWake(uw) => {
                    f32::from(uw.rival_pawn.is_some_and(|rp| rp.pos.coord == coord))
                }
                ArchetypeState::PatronTour(pt) => f32::from(pt.patron.pos.coord == coord),
                ArchetypeState::NoHonor(nh) => {
                    f32::from(nh.watchman.is_some_and(|w| w.pos.coord == coord))
                }
                ArchetypeState::DevilsArithmetic(_)
                | ArchetypeState::Ferryman(_)
                | ArchetypeState::Ouroboros(_) => 0.0,
            }
        };
        out[base + 16] = f32::from(anchors.contains(&coord) && coord != center);
        out[base + 17] = f32::from(state.has_actor_scored_coord_this_turn(active_actor, coord));
        out[base + 18] = f32::from(active_trig == Some(coord));
        out[base + 19] = f32::from(hex_distance(coord, HexCoord::ORIGIN)) / 6.0;
    }

    // [348..384] (36 dims): exact 5-step lookahead + archetype spatial/BFS + global maze health!
    let fwd = compute_5step_outlook_tracked(
        state,
        active_actor,
        active_exp,
        BoardOverlay2::None,
        active_pos_mask,
        active_poison_mask,
        &anchors,
        nav_target,
        None,
    );
    write_outlook_slice(&mut out[348..356], fwd);

    let mut flipped = active_exp;
    flipped.facing = flipped.facing.flip();
    let rev = compute_5step_outlook_tracked(
        state,
        active_actor,
        flipped,
        BoardOverlay2::None,
        active_pos_mask,
        active_poison_mask,
        &anchors,
        nav_target,
        None,
    );
    write_outlook_slice(&mut out[356..364], rev);

    // Carbon High `[CRITICAL-B2]` + `[solo-v7b]` Point #1: expose un-clamped PatronTour Panorama
    // score (`0..=5`), live `CHARM + Sightline` points, Diva Selfie forward threat (with
    // `!patron_locked_this_turn`!), AND depth-1 `STATE_DIM[151..156]` Sightline points + portal-BFS!
    if let (
        SoloArchetypeConfig::PatronTour {
            scoring,
            taste_bonus_pts,
            diva_selfie,
            ..
        },
        ArchetypeState::PatronTour(pt),
    ) = (&state.config.archetype, &state.mode)
    {
        out[148] = f32::from(fwd.score_hits.max(rev.score_hits).min(5)) / 5.0;
        let charm_ready = match state.phase {
            SoloPhase::ChoosePower { played_card_id, .. } => {
                card_can_invoke_live_charm(state, played_card_id)
            }
            SoloPhase::ResolvePower { power, .. } => {
                is_power_live(state, Power::Charm)
                    && matches!(power, Power::Charm | Power::Faith | Power::Wit | Power::Lust)
            }
            SoloPhase::SetupAssignTributes
            | SoloPhase::ChooseLead
            | SoloPhase::ChooseTurnOrder
            | SoloPhase::PlayCard { .. }
            | SoloPhase::Move { .. }
            | SoloPhase::ChooseSwapGoal { .. }
            | SoloPhase::ChooseLuckDiscard { .. }
            | SoloPhase::ChooseOuroborosRewardRotate
            | SoloPhase::ChooseCasingTheft { .. }
            | SoloPhase::ChoosePeekOrder { .. }
            | SoloPhase::GameOver { .. } => false,
        };
        if charm_ready {
            out[149] = f32::from(patron_best_charm_reachable_pts(
                state,
                BoardOverlay2::None,
                pos_mask,
                &fwd,
            )) / 5.0;
        }
        let fwd_c = neighbor_coord(pt.patron.pos.coord, pt.patron_edge);
        let diva_threat = *diva_selfie
            && !pt.patron_locked_this_turn
            && !pt.patron_command_moved_this_turn
            && !state.is_sanctuary_active()
            && fwd_c != state.explorer.pos.coord
            && state
                .board
                .get(&fwd_c)
                .is_some_and(|p| (state.card(p.card_id).power_mask() & pos_mask) != 0);
        out[150] = f32::from(diva_threat);

        if *scoring != PatronScoring::ReverseLantern {
            let pc = pt.patron.pos.coord;
            let exp_c = state.explorer.pos.coord;
            let (curr_ray, _) = sightline_ray(&state.board, pc, pt.patron_edge);
            let (curr_pts, curr_bfs) = patron_ray_best_pts_and_bfs(
                state,
                pt,
                *scoring,
                *taste_bonus_pts,
                pos_mask,
                curr_ray.as_slice(),
                None,
            );
            out[151] = f32::from(curr_pts) / 5.0;
            out[152] = curr_bfs.map_or(0.0, |d| 1.0 / (1.0 + f32::from(d)));

            if let Some((next_ray, _)) =
                predict_next_sightline_ray_with_overlay(state, BoardOverlay2::None)
            {
                let skip = diva_threat.then_some(fwd_c);
                let (next_pts, next_bfs) = patron_ray_best_pts_and_bfs(
                    state,
                    pt,
                    *scoring,
                    *taste_bonus_pts,
                    pos_mask,
                    next_ray.as_slice(),
                    skip,
                );
                out[153] = f32::from(next_pts) / 5.0;
                out[154] = next_bfs.map_or(0.0, |d| 1.0 / (1.0 + f32::from(d)));
            }

            if is_power_live(state, Power::Charm) {
                let mut best_charm_pts = 0u8;
                let patron_mask = state
                    .board
                    .get(&pc)
                    .map_or(0u16, |p| state.card(p.card_id).power_mask());
                for e in ALL_EDGES {
                    let (eray, _) = sightline_ray(&state.board, pc, e);
                    for (ri, &c) in eray.as_slice().iter().enumerate() {
                        let Some(p) = state.board.get(&c) else {
                            continue;
                        };
                        let cm = state.card(p.card_id).power_mask();
                        if (cm & pos_mask) == 0 {
                            continue;
                        }
                        let pts = patron_commission_pts_at_dist(
                            state,
                            pt,
                            *scoring,
                            *taste_bonus_pts,
                            patron_mask,
                            cm,
                            (ri + 1) as u8,
                        );
                        if pts > best_charm_pts
                            && board_bfs_portal_dist(state, exp_c, c).is_some_and(|d| d <= 5)
                        {
                            best_charm_pts = pts;
                        }
                    }
                }
                out[155] = f32::from(best_charm_pts) / 5.0;
            }
        }
    }

    let frontier_target = match &state.mode {
        ArchetypeState::Ferryman(f) => Some(if f.carrying {
            f.dest_coord
        } else {
            f.passenger_coord
        }),
        ArchetypeState::NoHonor(_) => Some(HexCoord::ORIGIN),
        ArchetypeState::OtherYou(_)
        | ArchetypeState::ShadowHunt(_)
        | ArchetypeState::DevilsArithmetic(_)
        | ArchetypeState::UsurpersWake(_)
        | ArchetypeState::Ouroboros(_)
        | ArchetypeState::PatronTour(_) => None,
    };
    let (open_fr, conn_pairs, goal_cnt, poison_cnt, min_fr_dist) =
        compute_board_maze_health(state, pos_mask, poison_mask, frontier_target);

    match (&state.config.archetype, &state.mode) {
        (_, ArchetypeState::OtherYou(oy)) => {
            let (other_actor, other_exp, other_mask, other_nav) =
                if matches!(active_actor, SoloActor::Partner) {
                    (
                        SoloActor::Primary,
                        state.explorer,
                        pos_mask,
                        Some(oy.partner.pos.coord),
                    )
                } else {
                    (
                        SoloActor::Partner,
                        oy.partner,
                        sec_mask,
                        Some(state.explorer.pos.coord),
                    )
                };
            let p_out = compute_5step_outlook_tracked(
                state,
                other_actor,
                other_exp,
                BoardOverlay2::None,
                other_mask,
                0,
                &anchors,
                other_nav,
                None,
            );
            write_outlook_slice(&mut out[364..372], p_out);
            let mut p_flip = other_exp;
            p_flip.facing = p_flip.facing.flip();
            let p_rev = compute_5step_outlook_tracked(
                state,
                other_actor,
                p_flip,
                BoardOverlay2::None,
                other_mask,
                0,
                &anchors,
                other_nav,
                None,
            );
            write_outlook_slice(&mut out[372..380], p_rev);
            // Wave-2 / Wave-3 OtherYou flags (Wave-2 mentor/spent emit 0.0 for solo-v5 parity!):
            out[355] = f32::from(oy.swapped_goals_this_turn);
            out[371] = f32::from(oy.hit_a_this_turn);
            out[379] = f32::from(oy.hit_b_this_turn);
            if let Some(mp) = oy.mentor_persona {
                for p in state.card(mp).powers {
                    out[144 + p.index()] = 1.0;
                }
            }
            if oy.spent_a || oy.spent_b || oy.mentor_triggered_this_turn {
                out[363] = f32::from(oy.spent_a) * 0.5 + f32::from(oy.spent_b) * 0.25
                    + f32::from(oy.mentor_triggered_this_turn) * 0.125;
            }
            // Audit Loop 7 `[CRITICAL-1]`: write `OtherYou` synergy flags into permanently-zero
            // `poison_hits` slots `out[350, 358, 366]` without clobbering `sec_mask` (`[192..208]`)!
            let a_sees_b = is_on_sightline(
                &state.board,
                state.explorer.pos.coord,
                explorer_sightline_edge(state.explorer),
                oy.partner.pos.coord,
            )
            .is_some();
            let b_sees_a = is_on_sightline(
                &state.board,
                oy.partner.pos.coord,
                explorer_sightline_edge(oy.partner),
                state.explorer.pos.coord,
            )
            .is_some();
            out[350] = f32::from(oy.mentor_triggered_this_turn);
            out[358] = f32::from(a_sees_b || b_sees_a);
            out[366] = f32::from(a_sees_b && b_sees_a);
        }
        (
            SoloArchetypeConfig::DevilsArithmetic {
                sub_mode,
                contradiction_target,
                contract_law,
                ..
            },
            ArchetypeState::DevilsArithmetic(da),
        ) => {
            // [364..380]: per-power remaining effective contract demand across all 3 contracts (Audit Loop 3 M3)!
            for i in 0..3 {
                if da.muted_slot == Some(i as u8) {
                    continue;
                }
                let w = match sub_mode {
                    ArithmeticSubMode::ExactTribute => f32::from(da.tribute_counts[i]) / 6.0,
                    ArithmeticSubMode::ContradictionRotate => {
                        f32::from(contradiction_target.saturating_sub(da.contradiction_scores[i]))
                            / 5.0
                    }
                };
                if w <= 0.0 {
                    continue;
                }
                let eff_m = if let Some(tp) = da.turn_locked_power[i] {
                    tp.bit()
                } else if *sub_mode == ArithmeticSubMode::ExactTribute
                    && da.tribute_counts[i] == 1
                    && *contract_law == ArithmeticContractLaw::FinePrint
                    && let Some(lp) = da.locked_power[i]
                {
                    lp.bit()
                } else {
                    state.card(da.contracts[i]).power_mask()
                };
                for p in state.card(da.contracts[i]).powers {
                    if (eff_m & p.bit()) != 0 {
                        out[364 + p.index()] += w;
                    }
                }
            }
        }
        (_, ArchetypeState::UsurpersWake(uw)) => {
            // [364..380]: per-power market slot urgency (on-maze weights Obsessed at 1.0;
            // off-board weights rival_slot at 1.0 for bit-identical Wave-2 parity!).
            let pers_mask = uw
                .usurper_persona
                .map_or(0u16, |p| state.card(p).power_mask());
            for (i, slot) in uw.slots.iter().enumerate() {
                if let Some(cid) = slot {
                    let w = if uw.rival_pawn.is_some() {
                        if uw.protected_this_turn[i] {
                            0.15
                        } else if pers_mask != 0 && (state.card(*cid).power_mask() & pers_mask) != 0 {
                            1.0
                        } else {
                            0.5
                        }
                    } else if i == uw.rival_slot as usize {
                        1.0
                    } else if uw.protected_this_turn[i] {
                        0.15
                    } else {
                        0.5
                    };
                    for p in state.card(*cid).powers {
                        out[364 + p.index()] += w;
                    }
                }
            }
        }
        (
            SoloArchetypeConfig::TheFerryman { min_separation, .. },
            ArchetypeState::Ferryman(f),
        ) => {
            let exp_c = state.explorer.pos.coord;
            let active_target = if f.carrying {
                f.dest_coord
            } else {
                f.passenger_coord
            };
            out[364] = board_bfs_portal_dist(state, exp_c, f.passenger_coord)
                .map_or(0.0, |d| 1.0 / (1.0 + f32::from(d)));
            out[365] = board_bfs_portal_dist(state, exp_c, f.dest_coord)
                .map_or(0.0, |d| 1.0 / (1.0 + f32::from(d)));
            out[366] = board_bfs_portal_dist(state, f.passenger_coord, f.dest_coord)
                .map_or(0.0, |d| 1.0 / (1.0 + f32::from(d)));
            out[367] = 1.0 / (1.0 + f32::from(min_fr_dist));
            out[368] = f32::from(
                f.last_placed_coord
                    .is_some_and(|c| hex_distance(c, f.dest_coord) >= *min_separation),
            );
            out[369] = f32::from(
                f.prev_turn_placed_coord
                    .is_some_and(|c| hex_distance(c, f.dest_coord) >= *min_separation),
            );
            out[370] = f32::from(f.delivered_this_turn);
            out[371] = f32::from(f.last_placed_coord.is_some());
            out[372] = 1.0 / (1.0 + f32::from(hex_distance(exp_c, active_target)));
            out[373] = f32::from(f.carrying && f.validation_mask == 0b11);
            out[374] = f32::from((f.validation_mask & 0b01) != 0);
            out[375] = f32::from((f.validation_mask & 0b10) != 0);
        }
        (_, ArchetypeState::NoHonor(nh)) => {
            let exp_c = state.explorer.pos.coord;
            out[364] = board_bfs_portal_dist(state, exp_c, HexCoord::ORIGIN)
                .map_or(0.0, |d| 1.0 / (1.0 + f32::from(d)));
            out[365] = 1.0 / (1.0 + f32::from(min_fr_dist));
            out[366] = f32::from(fwd.hits_void || rev.hits_void);
            out[367] = f32::from(fwd.reaches_origin || rev.reaches_origin);
            out[368] = f32::from(nh.concealed_power.is_some());
            out[369] = nh.busts as f32 / 4.0;
            // Audit Loop 7 `[CRITICAL-1]`: Watchman spatial scalars in unused `out[370..378]`!
            if let Some(w) = nh.watchman {
                let (ray, _) = sightline_ray(&state.board, w.pos.coord, nh.watchman_edge);
                let in_spot =
                    is_on_sightline(&state.board, w.pos.coord, nh.watchman_edge, exp_c).is_some();
                out[370] = f32::from(w.pos.coord.q) / 6.0;
                out[371] = f32::from(w.pos.coord.r) / 6.0;
                out[372] = f32::from(in_spot);
                out[373] = ray.len() as f32 / 6.0;
                out[374] = f32::from(nh.watchman_edge) / 5.0;
                out[375] = f32::from(nh.stashed_this_turn);
                out[376] = f32::from(nh.watchman_locked_this_turn);
                out[377] = f32::from(nh.watchman_command_moved_this_turn);
            }
        }
        (_, ArchetypeState::ShadowHunt(sh)) => {
            if let Some(h0) = sh.hunters.first() {
                let h_out = compute_5step_outlook_tracked(
                    state,
                    SoloActor::Hunter(0),
                    h0.pos,
                    BoardOverlay2::None,
                    0,
                    0,
                    &[state.explorer.pos.coord],
                    Some(state.explorer.pos.coord),
                    None,
                );
                write_outlook_slice(&mut out[364..372], h_out);
                out[372] = 1.0 / (1.0 + f32::from(h_out.min_nav_dist));
                out[373] =
                    board_bfs_portal_dist(state, h0.pos.pos.coord, state.explorer.pos.coord)
                        .map_or(0.0, |d| 1.0 / (1.0 + f32::from(d)));
                // Wave-2 `TheGaze` & `StayPutStun1` observable Hunter state!
                out[374] = f32::from(h0.gaze_edge) / 5.0;
                out[375] = f32::from(h0.stunned);
                out[376] = f32::from(h0.gaze_locked_this_turn);
                out[377] = f32::from(
                    is_on_sightline(&state.board, h0.pos.pos.coord, h0.gaze_edge, state.explorer.pos.coord)
                        .is_some(),
                );
            }
            if let Some(h1) = sh.hunters.get(1) {
                out[378] = f32::from(h1.gaze_edge) / 5.0;
                out[379] = f32::from(h1.stunned);
            }
        }
        (
            SoloArchetypeConfig::PatronTour {
                taste_bonus_pts, ..
            },
            ArchetypeState::PatronTour(pt),
        ) => {
            // [364..380]: per-power Commission urgency weighted by Sightline & Taste Persona!
            let (ray, _) = sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge);
            let mut ray_mask = 0u16;
            for &c in ray.as_slice() {
                if let Some(p) = state.board.get(&c) {
                    ray_mask |= state.card(p.card_id).power_mask();
                }
            }
            let taste_mask = pt.taste_persona.map_or(0u16, |tp| state.card(tp).power_mask());
            for cid in pt.commissions.iter().flatten() {
                let c_mask = state.card(*cid).power_mask();
                let is_taste = (c_mask & taste_mask) != 0;
                let w = if is_taste {
                    0.5 + 0.3 * f32::from(*taste_bonus_pts)
                } else {
                    0.5
                } + if (c_mask & ray_mask) != 0 { 0.2 } else { 0.0 };
                for p in state.card(*cid).powers {
                    out[364 + p.index()] += w;
                }
            }
        }
        _ => {}
    }

    // [380..384]: global maze health across ALL 7 archetypes (anti-MazeSealed & board density!)
    out[380] = (f32::from(open_fr) / 24.0).clamp(0.0, 2.0);
    out[381] = (f32::from(conn_pairs) / 36.0).clamp(0.0, 2.0);
    out[382] = (f32::from(goal_cnt) / 12.0).clamp(0.0, 2.0);
    out[383] = (f32::from(poison_cnt) / 12.0).clamp(0.0, 2.0);

    out
}

const fn encode_actor_scalar(actor: SoloActor) -> f32 {
    match actor {
        SoloActor::Primary => 0.0,
        SoloActor::Partner => 0.33,
        SoloActor::Hunter(0) => 0.67,
        SoloActor::Hunter(_) | SoloActor::Rival => 1.0,
        SoloActor::Patron => 0.50,
    }
}

const fn encode_market_target_scalar(target: MarketTarget) -> f32 {
    match target {
        MarketTarget::Passenger => -1.0,
        MarketTarget::Destination => 1.0,
    }
}

/// Writes rotated world portals (`[35..41]`), per-edge junction scores (`[41..47]`),
/// `net_open_frontier_delta` (`[47]`), tile counts (`[64..68]`), live power bits (`[68..72]`),
/// and navigation/bridge/safety geometry (`[72..78]`) into an `ACTION_DIM` vector.
fn write_placement_action_geometry(
    out: &mut [f32; ACTION_DIM],
    state: &SoloState,
    card_id: CardId,
    coord: HexCoord,
    rotation: u8,
    nav_target: Option<HexCoord>,
) {
    let geom = compute_placement_geom(state, card_id, coord, rotation);
    for e in ALL_EDGES {
        out[35 + e as usize] = f32::from((geom.wmask & (1u8 << e)) != 0);
        out[41 + e as usize] = geom.edge_scores[e as usize];
    }
    out[47] = (f32::from(geom.net_open_frontier_delta) / 4.0).clamp(-1.5, 1.5);

    let card = state.card(card_id);
    let mut walls = 0u8;
    let mut loops = 0u8;
    let mut bends = 0u8;
    let mut forks = 0u8;
    for t in card.tiles {
        match t {
            TileType::Wall => walls += 1,
            TileType::Loop => loops += 1,
            TileType::East | TileType::West => bends += 1,
            TileType::Fork => forks += 1,
        }
    }
    out[64] = f32::from(walls) / 6.0;
    out[65] = f32::from(loops) / 6.0;
    out[66] = f32::from(bends) / 6.0;
    out[67] = f32::from(forks) / 6.0;

    let live0 = is_power_live(state, card.powers[0]);
    let live1 = is_power_live(state, card.powers[1]);
    out[68] = f32::from(live0);
    out[69] = f32::from(live1);
    out[70] = f32::from(live0 || live1);
    out[71] = f32::from(
        (live0
            && matches!(
                card.powers[0],
                Power::Greed | Power::Gusto | Power::Stealth | Power::Logic | Power::Creativity
            ))
            || (live1
                && matches!(
                    card.powers[1],
                    Power::Greed | Power::Gusto | Power::Stealth | Power::Logic | Power::Creativity
                )),
    );

    out[72] = nav_target.map_or(0.0, |t| 1.0 / (1.0 + f32::from(hex_distance(coord, t))));
    out[74] = f32::from(geom.connected_bridges) / 4.0;
    out[75] = f32::from(geom.blocked_junctions) / 4.0;
    out[76] = match (&state.config.archetype, &state.mode) {
        (SoloArchetypeConfig::TheFerryman { min_separation, .. }, ArchetypeState::Ferryman(f)) => {
            f32::from(hex_distance(coord, f.dest_coord) >= *min_separation)
        }
        (_, ArchetypeState::ShadowHunt(sh)) => sh
            .hunters
            .iter()
            .map(|h| hex_distance(coord, h.pos.pos.coord))
            .min()
            .map_or(1.0, |d| f32::from(d) / 6.0),
        (_, ArchetypeState::OtherYou(oy)) => {
            1.0 / (1.0 + f32::from(hex_distance(coord, oy.partner.pos.coord)))
        }
        (_, ArchetypeState::NoHonor(_)) => {
            1.0 / (1.0 + f32::from(hex_distance(coord, HexCoord::ORIGIN)))
        }
        (_, ArchetypeState::PatronTour(pt)) => {
            1.0 / (1.0 + f32::from(hex_distance(coord, pt.patron.pos.coord)))
        }
        (_, ArchetypeState::UsurpersWake(uw)) if uw.rival_pawn.is_some() => {
            let rc = uw.rival_pawn.map_or(HexCoord::ORIGIN, |rp| rp.pos.coord);
            f32::from(hex_distance(coord, rc)) / 6.0
        }
        _ => 1.0 / (1.0 + f32::from(hex_distance(coord, state.explorer.pos.coord))),
    };
    out[77] = f32::from(hex_distance(coord, HexCoord::ORIGIN)) / 6.0;
}

/// Fixed `ACTION_DIM = 112` GPU-ready action encoding with rotated portal/junction/frontier
/// geometry (`[35..48]`, `[64..80]`), zero-alloc `BoardOverlay2` 5-step move-outlook deltas
/// (`[80..112]`), and `ChooseCasingTheft` bust features!
pub fn encode_solo_action_features(state: &SoloState, action: SoloAction) -> [f32; ACTION_DIM] {
    let ctx = SoloActionEncodeCtx::new(state);
    encode_solo_action_features_with_ctx(state, &ctx, action)
}

fn encode_solo_action_features_with_ctx(
    state: &SoloState,
    ctx: &SoloActionEncodeCtx,
    action: SoloAction,
) -> [f32; ACTION_DIM] {
    let mut out = [0.0f32; ACTION_DIM];
    let pos_mask = ctx.pos_mask;
    let poison_mask = ctx.poison_mask;
    let sec_mask = ctx.sec_mask;
    let anchors = &ctx.anchors;
    let nav_target = ctx.nav_target;
    let lead = ctx.lead;
    let lead_pos_mask = ctx.lead_pos_mask;
    let lead_poison_mask = ctx.lead_poison_mask;

    let mut overlay: Option<BoardOverlay2> = None;

    match action {
        SoloAction::AssignTributes { counts } => {
            out[0] = 1.0;
            out[32] = f32::from(counts[0]) / 8.0;
            out[33] = f32::from(counts[1]) / 8.0;
            out[34] = f32::from(counts[2]) / 8.0;
        }
        SoloAction::ChooseLead { primary } => {
            out[1] = 1.0;
            out[32] = if primary { 1.0 } else { -1.0 };
            out[33] = 1.0;
            if let (
                SoloArchetypeConfig::TheOtherYou {
                    goal_entries_to_bank,
                    ..
                },
                ArchetypeState::OtherYou(oy),
            ) = (&state.config.archetype, &state.mode)
            {
                let pa = oy.banked_a.len() * (*goal_entries_to_bank as usize) + usize::from(oy.hits_a);
                let pb = oy.banked_b.len() * (*goal_entries_to_bank as usize) + usize::from(oy.hits_b);
                let chosen_lag = if primary {
                    pb as i32 - pa as i32
                } else {
                    pa as i32 - pb as i32
                };
                out[80] = (chosen_lag as f32 / 4.0).clamp(-1.0, 1.0);
                out[81] = f32::from(if primary {
                    state.primary_idle_turns
                } else {
                    state.partner_idle_turns
                }) / 2.0;
                out[82] = f32::from(if primary { !oy.spent_a } else { !oy.spent_b });
                let (chosen_actor, chosen_exp, chosen_mask, other_c) = if primary {
                    (SoloActor::Primary, state.explorer, pos_mask, oy.partner.pos.coord)
                } else {
                    (SoloActor::Partner, oy.partner, sec_mask, state.explorer.pos.coord)
                };
                let o = compute_5step_outlook_tracked(
                    state,
                    chosen_actor,
                    chosen_exp,
                    BoardOverlay2::None,
                    chosen_mask,
                    0,
                    anchors,
                    Some(other_c),
                    None,
                );
                write_outlook_slice(&mut out[96..104], o);
            }
        }
        SoloAction::ChooseTurnOrder { play_first } => {
            out[1] = 1.0;
            out[32] = if play_first { 1.0 } else { -1.0 };
        }
        SoloAction::PlayCard {
            card_id,
            coord,
            rotation,
        } => {
            out[2] = 1.0;
            out[32] = f32::from(coord.q) / 6.0;
            out[33] = f32::from(coord.r) / 6.0;
            out[34] = f32::from(rotation) / 5.0;
            let card = state.card(card_id);
            let cm = card.power_mask();
            for p in card.powers {
                out[48 + p.index()] = 1.0;
            }
            write_placement_action_geometry(&mut out, state, card_id, coord, rotation, nav_target);
            let cand_ov = BoardOverlay2::single_placed(coord, card_id, rotation);
            let wmask = rotate_portal_mask(card_outer_portal_mask(&state.cards, card_id), rotation);
            let playmat = state.config.common.board.playmat_spec();
            let lead_c = ctx.lead_exp.pos.coord;

            // `[CRITICAL-3]` PlayCard out[80..87]: exact entry points, Explorer & corridor alignment,
            // direct lead-portal escape, self-exposure / Rival-feed hazard, live CC / Sanctuary!
            let entry_pts = exact_entry_points_at(state, cm, coord, cand_ov, pos_mask, sec_mask);
            out[80] = f32::from(entry_pts) / 5.0;
            let cur_d_lead = hex_distance(coord, lead_c);
            let opens_toward_lead = ALL_EDGES.iter().any(|&e| {
                (wmask & (1u8 << e)) != 0
                    && hex_distance(neighbor_coord(coord, e), lead_c) < cur_d_lead
            });
            out[81] = f32::from(opens_toward_lead);
            let corridor_cont = match &state.mode {
                ArchetypeState::PatronTour(pt) => (wmask & (1u8 << (pt.patron_edge % 6))) != 0,
                ArchetypeState::UsurpersWake(uw) if uw.rival_pawn.is_some() => {
                    (wmask & (1u8 << (uw.rival_edge % 6))) != 0
                }
                ArchetypeState::OtherYou(_)
                | ArchetypeState::ShadowHunt(_)
                | ArchetypeState::DevilsArithmetic(_)
                | ArchetypeState::NoHonor(_)
                | ArchetypeState::UsurpersWake(_)
                | ArchetypeState::Ferryman(_)
                | ArchetypeState::Ouroboros(_) => nav_target.is_some_and(|nt| {
                    let cur_dn = hex_distance(coord, nt);
                    ALL_EDGES.iter().any(|&e| {
                        (wmask & (1u8 << e)) != 0
                            && hex_distance(neighbor_coord(coord, e), nt) < cur_dn
                    })
                }),
            };
            out[82] = f32::from(corridor_cont);
            let mut direct_lead_escape = 0.0f32;
            for we in ALL_EDGES {
                if (wmask & (1u8 << we)) == 0 {
                    continue;
                }
                let (nc, te) = resolve_outer_neighbor(coord, we, playmat);
                if nc == lead_c
                    && let Some(lp) = state.board.get(&lead_c)
                    && lablife_rules::graph::get_world_tile_type(lp, &state.cards, te)
                        .has_outer_portal()
                {
                    if ctx.lead_exp.pos.portal == Portal::Outer
                        && ctx.lead_exp.facing == Facing::Out
                        && ctx.lead_exp.pos.world_edge == te
                    {
                        direct_lead_escape = 1.0;
                        break;
                    }
                    direct_lead_escape = direct_lead_escape.max(0.5);
                }
            }
            out[83] = direct_lead_escape;
            let mut exposure_haz = 0.0f32;
            match (&state.config.archetype, &state.mode) {
                (
                    SoloArchetypeConfig::ShadowHunt {
                        predator_mode: ShadowPredatorMode::TheGaze,
                        ..
                    },
                    ArchetypeState::ShadowHunt(sh),
                ) if state.turn_moved && !state.is_sanctuary_active() => {
                    for h in &sh.hunters {
                        if !h.stunned
                            && is_on_sightline(&state.board, h.pos.pos.coord, h.gaze_edge, state.explorer.pos.coord)
                                .is_none()
                            && is_on_sightline_with_overlay(
                                &state.board,
                                h.pos.pos.coord,
                                h.gaze_edge,
                                state.explorer.pos.coord,
                                cand_ov,
                            )
                            .is_some()
                        {
                            exposure_haz = -1.0;
                            break;
                        }
                    }
                }
                (
                    SoloArchetypeConfig::UsurpersWake {
                        auditor_spotlight, ..
                    },
                    ArchetypeState::UsurpersWake(uw),
                ) if uw.rival_pawn.is_some() => {
                    if let Some(rp) = uw.rival_pawn {
                        let exp_c = state.explorer.pos.coord;
                        let bridges_spot_catch = *auditor_spotlight
                            && state.turn_moved
                            && !state.is_sanctuary_active()
                            && is_on_sightline(&state.board, rp.pos.coord, uw.rival_edge, exp_c)
                                .is_none()
                            && is_on_sightline_with_overlay(
                                &state.board,
                                rp.pos.coord,
                                uw.rival_edge,
                                exp_c,
                                cand_ov,
                            )
                            .is_some();
                        let feeds_rival_fwd = neighbor_coord(rp.pos.coord, uw.rival_edge) == coord
                            && (cm & pos_mask) != 0;
                        if bridges_spot_catch || feeds_rival_fwd {
                            exposure_haz = -1.0;
                        }
                    }
                }
                (
                    SoloArchetypeConfig::NoHonorAmongThieves {
                        sub_mode: HeistSubMode::WatchmanSpotlight,
                        ..
                    },
                    ArchetypeState::NoHonor(nh),
                ) if !nh.haul.is_empty() && state.turn_moved && !state.is_sanctuary_active() => {
                    if let Some(w) = nh.watchman
                        && is_on_sightline(
                            &state.board,
                            w.pos.coord,
                            nh.watchman_edge,
                            state.explorer.pos.coord,
                        )
                        .is_none()
                        && is_on_sightline_with_overlay(
                            &state.board,
                            w.pos.coord,
                            nh.watchman_edge,
                            state.explorer.pos.coord,
                            cand_ov,
                        )
                        .is_some()
                    {
                        exposure_haz = -1.0;
                    }
                }
                (
                    SoloArchetypeConfig::PatronTour {
                        diva_selfie: true,
                        ..
                    },
                    ArchetypeState::PatronTour(pt),
                ) if !pt.patron_locked_this_turn
                    && !pt.patron_command_moved_this_turn
                    && !state.is_sanctuary_active() =>
                {
                    let fwd = neighbor_coord(pt.patron.pos.coord, pt.patron_edge);
                    if coord == fwd && (cm & pos_mask) != 0 {
                        exposure_haz = -1.0;
                    }
                }
                _ => {}
            }
            out[84] = exposure_haz;
            out[85] = f32::from(
                card.powers
                    .iter()
                    .any(|&p| matches!(p, Power::Charm | Power::Command) && is_power_live(state, p)),
            );
            out[86] = f32::from(
                card.powers
                    .iter()
                    .any(|&p| state.is_sanctuary_power(p) && is_power_live(state, p)),
            );
            // (`out[87]` is populated below once `next_o` / Follow-Twin `on` are computed!)

            out[88] = f32::from((cm & pos_mask) != 0);
            out[89] = f32::from((cm & poison_mask) != 0);
            out[90] = f32::from(hex_distance(coord, state.explorer.pos.coord)) / 6.0;
            out[91] = f32::from((cm & sec_mask) != 0);
            let causal_pm = causal_persona_target_mask(state);
            match &state.mode {
                ArchetypeState::OtherYou(oy) => {
                    out[92] = f32::from(hex_distance(coord, oy.partner.pos.coord)) / 6.0;
                    out[93] = if matches!(
                        state.config.archetype,
                        SoloArchetypeConfig::TheOtherYou {
                            muse_on_bank: true,
                            ..
                        }
                    ) {
                        f32::from((cm & causal_pm) != 0)
                    } else {
                        f32::from(
                            card.powers
                                .iter()
                                .any(|&p| (p.bit() & causal_pm) != 0 && is_power_live(state, p)),
                        )
                    };
                }
                ArchetypeState::ShadowHunt(sh) => {
                    if let Some(h0) = sh.hunters.first() {
                        out[92] = f32::from(hex_distance(coord, h0.pos.pos.coord)) / 6.0;
                    }
                    out[93] = if matches!(
                        state.config.archetype,
                        SoloArchetypeConfig::ShadowHunt {
                            stalker_stun_on_match: true,
                            ..
                        }
                    ) {
                        f32::from((cm & causal_pm) != 0)
                    } else {
                        f32::from(
                            card.powers
                                .iter()
                                .any(|&p| (p.bit() & causal_pm) != 0 && is_power_live(state, p)),
                        )
                    };
                }
                ArchetypeState::PatronTour(pt) => {
                    out[92] = f32::from(hex_distance(coord, pt.patron.pos.coord)) / 6.0;
                    // `[CRITICAL-3]` Causal Taste-Commission union (not raw taste_persona!).
                    out[93] = f32::from((cm & causal_pm) != 0);
                    if matches!(
                        state.config.archetype,
                        SoloArchetypeConfig::PatronTour {
                            scoring: PatronScoring::ReverseLantern,
                            ..
                        }
                    ) {
                        let (lray, lext) = sightline_ray(
                            &state.board,
                            state.explorer.pos.coord,
                            explorer_sightline_edge(state.explorer),
                        );
                        out[94] = f32::from(lray.contains(&coord) || lext == Some(coord));
                        out[95] = f32::from(neighbor_coord(pt.patron.pos.coord, pt.patron_edge) == coord);
                    } else {
                        let (ray, ext) = sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge);
                        out[94] = f32::from(ray.contains(&coord) || ext == Some(coord));
                        if let SoloArchetypeConfig::PatronTour {
                            scoring,
                            taste_bonus_pts,
                            diva_selfie,
                            ..
                        } = state.config.archetype
                        {
                            let patron_fwd = neighbor_coord(pt.patron.pos.coord, pt.patron_edge);
                            let eaten_by_diva = diva_selfie
                                && !pt.patron_locked_this_turn
                                && !pt.patron_command_moved_this_turn
                                && !state.is_sanctuary_active()
                                && coord == patron_fwd
                                && (cm & pos_mask) != 0;
                            if !eaten_by_diva
                                && (cm & pos_mask) != 0
                                && let Some((nray, _)) =
                                    predict_next_sightline_ray_with_overlay(state, cand_ov)
                                && let Some(pos_idx) =
                                    nray.as_slice().iter().position(|&c| c == coord)
                            {
                                let patron_mask = cand_ov
                                    .resolve(&state.board, pt.patron.pos.coord)
                                    .map_or(0u16, |(pid, _)| state.card(pid).power_mask());
                                let npts = patron_commission_pts_at_dist(
                                    state,
                                    pt,
                                    scoring,
                                    taste_bonus_pts,
                                    patron_mask,
                                    cm,
                                    (pos_idx + 1) as u8,
                                );
                                out[95] = f32::from(npts) / 5.0;
                            }
                        }
                        // Carbon High `[solo-v7b]` Point #2: expose portal-BFS connectivity under
                        // `cand_ov` so connected rotations at `ext` cleanly beat wall-blocked ones!
                        let conn = board_bfs_portal_dist_with_overlay(
                            state,
                            cand_ov,
                            state.explorer.pos.coord,
                            coord,
                        )
                        .map_or(0.0, |d| 1.0 / (1.0 + f32::from(d)));
                        out[110] = conn;
                        out[111] = out[80] * conn;
                    }
                }
                ArchetypeState::UsurpersWake(uw) => {
                    if let Some(rp) = uw.rival_pawn {
                        out[92] = f32::from(hex_distance(coord, rp.pos.coord)) / 6.0;
                        let (ray, ext) = sightline_ray(&state.board, rp.pos.coord, uw.rival_edge);
                        out[94] = f32::from(ray.contains(&coord) || ext == Some(coord));
                        if let Some((nray, next_ext)) =
                            predict_next_sightline_ray_with_overlay(state, cand_ov)
                        {
                            out[95] = f32::from(nray.contains(&coord) || next_ext == Some(coord));
                        }
                    }
                    // `[CRITICAL-3]` Causal Obsessed-Contract union (not raw usurper_persona!).
                    out[93] = f32::from((cm & causal_pm) != 0);
                }
                ArchetypeState::NoHonor(nh) if nh.watchman.is_some() => {
                    if let Some(w) = nh.watchman {
                        out[92] = f32::from(hex_distance(coord, w.pos.coord)) / 6.0;
                        let (ray, ext) = sightline_ray(&state.board, w.pos.coord, nh.watchman_edge);
                        out[94] = f32::from(ray.contains(&coord) || ext == Some(coord));
                        if let Some((nray, next_ext)) =
                            predict_next_sightline_ray_with_overlay(state, cand_ov)
                        {
                            out[95] = f32::from(nray.contains(&coord) || next_ext == Some(coord));
                        }
                    }
                }
                ArchetypeState::DevilsArithmetic(_)
                | ArchetypeState::NoHonor(_)
                | ArchetypeState::Ferryman(_)
                | ArchetypeState::Ouroboros(_) => {}
            }
            overlay = Some(cand_ov);
        }
        SoloAction::PassSealedPlacement => out[3] = 1.0,
        SoloAction::ChoosePower { power } => {
            out[4] = 1.0;
            out[48 + power.index()] = 1.0;
            write_power_choice_cross_terms(&mut out, state, ctx, power);
        }
        SoloAction::DeclinePower => out[5] = 1.0,
        SoloAction::PowerFizzle => out[6] = 1.0,
        SoloAction::StepMove { branch } => {
            out[7] = 1.0;
            out[32] = branch.map_or(0.0, |b| b as u8 as f32 + 1.0) / 3.0;
            let (move_actor, step_exp, actor_pos, actor_poison, rem_steps, start_coord, entered_other) =
                if let SoloPhase::Move {
                    actor,
                    steps_remaining,
                    start_coord,
                    entered_other_hex_this_move,
                    ..
                } = state.phase
                {
                    let exp = get_actor_explorer(state, actor);
                    let (pm, zm) = match actor {
                        SoloActor::Primary => (pos_mask, poison_mask),
                        SoloActor::Partner => (sec_mask, 0),
                        SoloActor::Patron | SoloActor::Rival => (pos_mask, 0),
                        SoloActor::Hunter(_) => (0, 0),
                    };
                    (
                        actor,
                        exp,
                        pm,
                        zm,
                        steps_remaining.saturating_sub(1),
                        start_coord,
                        entered_other_hex_this_move,
                    )
                } else {
                    (
                        SoloActor::Primary,
                        state.explorer,
                        pos_mask,
                        poison_mask,
                        4,
                        state.explorer.pos.coord,
                        false,
                    )
                };
            out[33] = encode_actor_scalar(move_actor);
            let playmat = state.config.common.board.playmat_spec();
            match step_explorer_with_overlay2(
                &state.board,
                &state.cards,
                step_exp,
                playmat,
                BoardOverlay2::None,
                None,
            ) {
                StepOutcome::DeadEnd => out[80] = -1.0,
                StepOutcome::Void => out[81] = 1.0,
                StepOutcome::Move {
                    next,
                    entered_coord,
                } => {
                    if matches!(move_actor, SoloActor::Hunter(_)) {
                        out[85] =
                            f32::from(hex_distance(next.pos.coord, state.explorer.pos.coord)) / 6.0;
                    }
                    if let Some(ec) = entered_coord
                        && let Some(p) = state.board.get(&ec)
                    {
                        let cm = state.card(p.card_id).power_mask();
                        out[82] = 1.0;
                        out[83] = f32::from((cm & actor_pos) != 0);
                        out[84] = f32::from((cm & actor_poison) != 0);
                    }
                }
                StepOutcome::Choice { options } => {
                    let opt = if branch == Some(options[1].branch) {
                        options[1]
                    } else {
                        options[0]
                    };
                    let move_nav = if let ArchetypeState::OtherYou(oy) = &state.mode {
                        match move_actor {
                            SoloActor::Primary => Some(oy.partner.pos.coord),
                            SoloActor::Partner => Some(state.explorer.pos.coord),
                            SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {
                                nav_target
                            }
                        }
                    } else {
                        nav_target
                    };
                    // `[CRITICAL-3]` Exact `rem_steps` bounded lookahead (fixes Step 3/4 Restless
                    // blindness + `Patron`/`Rival`/`Hunter` `COMMAND` branch differentiation!).
                    let after_step = compute_nstep_outlook_tracked(
                        state,
                        move_actor,
                        opt.next,
                        rem_steps,
                        BoardOverlay2::None,
                        actor_pos,
                        actor_poison,
                        anchors,
                        move_nav,
                        None,
                    );
                    write_outlook_slice(&mut out[96..104], after_step);
                    out[73] = move_nav.map_or(0.0, |t| {
                        let mut d_start = hex_distance(step_exp.pos.coord, t);
                        if let (
                            SoloArchetypeConfig::TheOtherYou {
                                collision_rule: TwinCollisionRule::LoseLife,
                                ..
                            },
                            ArchetypeState::OtherYou(oy),
                        ) = (&state.config.archetype, &state.mode)
                            && !oy.spent_a
                            && !oy.spent_b
                        {
                            d_start = d_start.max(2);
                        }
                        f32::from(d_start - after_step.min_nav_dist) / 4.0
                    });
                    match move_actor {
                        SoloActor::Patron => {
                            out[83] = f32::from(after_step.best_pawn_sight_pts) / 5.0;
                            out[84] = f32::from(after_step.best_pawn_ray_len) / 6.0;
                            out[85] = f32::from(after_step.min_pawn_ray_exp_dist) / 6.0;
                        }
                        SoloActor::Rival => {
                            out[83] = if state.turn_moved {
                                0.0
                            } else {
                                f32::from(after_step.best_pawn_sight_pts) / 3.0
                            };
                            out[84] = f32::from(after_step.can_end_safe);
                            out[85] = f32::from(after_step.can_stall_rival_fwd);
                        }
                        SoloActor::Hunter(_) => {
                            out[84] = if after_step.hits_explorer { -1.0 } else { 0.0 };
                            out[85] = f32::from(after_step.max_dist_from_explorer) / 6.0;
                        }
                        SoloActor::Primary | SoloActor::Partner => {
                            let exited = entered_other
                                || after_step.leaves_start
                                || opt.next.pos.coord != start_coord;
                            if state.config.common.restless_labyrinth && !exited {
                                let idle = if matches!(move_actor, SoloActor::Partner) {
                                    state.partner_idle_turns
                                } else {
                                    state.primary_idle_turns
                                };
                                out[86] = if idle >= 1 { 1.0 } else { 0.5 };
                            }
                            out[87] = f32::from(!after_step.can_end_safe);
                            out[88] = f32::from(after_step.lands_harmonic_orbit);
                        }
                    }
                }
            }
        }
        SoloAction::SplitPivot { facing } => {
            out[8] = 1.0;
            out[32] = facing as u8 as f32;
        }
        SoloAction::ChooseSwapGoal { swap, card_id } => {
            out[9] = 1.0;
            out[32] = f32::from(swap);
            if let Some(cid) = card_id {
                for p in state.card(cid).powers {
                    out[48 + p.index()] = 1.0;
                }
            }
        }
        SoloAction::DiscardLuckCard { card_id } => {
            out[10] = 1.0;
            let cm = state.card(card_id).power_mask();
            for p in state.card(card_id).powers {
                out[48 + p.index()] = 1.0;
            }
            let causal_pm = causal_persona_target_mask(state);
            out[80] = f32::from((cm & pos_mask) != 0);
            out[81] = f32::from((cm & poison_mask) != 0);
            out[82] = f32::from((cm & (sec_mask | causal_pm)) != 0);
            out[83] = card_outer_portal_mask(&state.cards, card_id).count_ones() as f32 / 6.0;
        }
        SoloAction::ChooseCasingTheft { keep_index } => {
            out[11] = 1.0;
            out[32] = f32::from(keep_index);
            if let SoloPhase::ChooseCasingTheft { options } = state.phase {
                let keep_id = options[usize::from(keep_index != 0)];
                let drop_id = options[usize::from(keep_index == 0)];
                let km = state.card(keep_id).power_mask();
                let dm = state.card(drop_id).power_mask();
                for p in state.card(keep_id).powers {
                    out[48 + p.index()] = 1.0;
                }
                for p in state.card(drop_id).powers {
                    out[64 + p.index()] = 1.0;
                }
                out[80] = f32::from((km & poison_mask) != 0);
                out[81] = f32::from((dm & poison_mask) != 0);
                out[82] = (km & !poison_mask).count_ones() as f32 / 2.0;
            }
        }
        SoloAction::ChoosePeekOrder { swap_top_two } => {
            out[12] = 1.0;
            out[32] = f32::from(swap_top_two);
            if let SoloPhase::ChoosePeekOrder { top_two } = state.phase {
                let chosen = top_two[usize::from(swap_top_two)];
                let cm = state.card(chosen).power_mask();
                for p in state.card(chosen).powers {
                    out[48 + p.index()] = 1.0;
                }
                out[80] = f32::from((cm & poison_mask) != 0);
            }
        }
        SoloAction::OuroborosFreeRotate { coord, rotation } => {
            out[13] = 1.0;
            out[32] = f32::from(coord.q) / 6.0;
            out[33] = f32::from(coord.r) / 6.0;
            out[34] = f32::from(rotation) / 5.0;
            if let Some(p) = state.board.get(&coord) {
                write_placement_action_geometry(&mut out, state, p.card_id, coord, rotation, nav_target);
                overlay = Some(BoardOverlay2::single_placed(coord, p.card_id, rotation));
            }
        }
        SoloAction::OuroborosSkipRotate => out[14] = 1.0,
        SoloAction::PowerCuriosity { facing } => {
            out[15] = 1.0;
            out[32] = facing as u8 as f32;
        }
        SoloAction::PowerCharmPawn { target, facing } => {
            out[16] = 1.0;
            out[32] = facing as u8 as f32;
            out[33] = encode_actor_scalar(target);
            // Carbon High `[solo-v7b]` Point #5: expose Twin flip outlook & TwinSightline alignment!
            if let ArchetypeState::OtherYou(oy) = &state.mode {
                let (base_exp, tmask, other_exp, steps) = match target {
                    SoloActor::Partner => {
                        let s = if matches!(lead, SoloActor::Partner) {
                            5
                        } else if let SoloArchetypeConfig::TheOtherYou { follow_steps, .. } =
                            state.config.archetype
                        {
                            follow_steps.clamp(1, 5)
                        } else {
                            5
                        };
                        (oy.partner, sec_mask, state.explorer, s)
                    }
                    SoloActor::Primary | SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {
                        let s = if matches!(lead, SoloActor::Primary) {
                            5
                        } else if let SoloArchetypeConfig::TheOtherYou { follow_steps, .. } =
                            state.config.archetype
                        {
                            follow_steps.clamp(1, 5)
                        } else {
                            5
                        };
                        (state.explorer, pos_mask, oy.partner, s)
                    }
                };
                let mut next_exp = base_exp;
                next_exp.facing = facing;
                let ob = compute_nstep_outlook_tracked(
                    state,
                    target,
                    base_exp,
                    steps,
                    BoardOverlay2::None,
                    tmask,
                    0,
                    anchors,
                    Some(other_exp.pos.coord),
                    None,
                );
                let on = compute_nstep_outlook_tracked(
                    state,
                    target,
                    next_exp,
                    steps,
                    BoardOverlay2::None,
                    tmask,
                    0,
                    anchors,
                    Some(other_exp.pos.coord),
                    None,
                );
                out[80] = (f32::from(on.score_hits) - f32::from(ob.score_hits)) / 3.0;
                out[81] = f32::from(on.leaves_start) - f32::from(ob.leaves_start);
                out[82] = (f32::from(ob.poison_hits) - f32::from(on.poison_hits)) / 2.0;
                let aligns_sight = is_on_sightline(
                    &state.board,
                    next_exp.pos.coord,
                    explorer_sightline_edge(next_exp),
                    other_exp.pos.coord,
                )
                .is_some();
                out[83] = f32::from(aligns_sight);
            }
        }
        SoloAction::PowerCharmHunterDir { hunter_idx, edge } => {
            out[16] = 1.0;
            out[32] = f32::from(hunter_idx);
            out[33] = f32::from(edge) / 5.0;
            let exp_c = state.explorer.pos.coord;
            match &state.mode {
                ArchetypeState::ShadowHunt(sh) => {
                    if let Some(h) = sh.hunters.get(hunter_idx as usize) {
                        let hc = h.pos.pos.coord;
                        let fwd = neighbor_coord(hc, edge);
                        let cur_d = hex_distance(hc, exp_c);
                        let next_d = hex_distance(fwd, exp_c);
                        out[80] = f32::from(next_d - cur_d) / 2.0;
                        let (ray, _) = sightline_ray(&state.board, hc, edge);
                        out[81] = f32::from(is_on_sightline(&state.board, hc, edge, exp_c).is_some());
                        let goal_hits = ray
                            .as_slice()
                            .iter()
                            .filter(|&&c| {
                                state
                                    .board
                                    .get(&c)
                                    .is_some_and(|p| (state.card(p.card_id).power_mask() & pos_mask) != 0)
                            })
                            .count();
                        out[82] = (goal_hits as f32 / 3.0).clamp(0.0, 1.0);
                        out[83] = f32::from(!state.board.contains_key(&fwd));
                    }
                }
                ArchetypeState::PatronTour(pt) => {
                    let pc = pt.patron.pos.coord;
                    let (scoring, taste_bonus_pts) = if let SoloArchetypeConfig::PatronTour {
                        scoring,
                        taste_bonus_pts,
                        ..
                    } = state.config.archetype
                    {
                        (scoring, taste_bonus_pts)
                    } else {
                        (PatronScoring::StrictSightline, 1)
                    };
                    if scoring == PatronScoring::ReverseLantern {
                        let fwd = neighbor_coord(pc, edge);
                        let valid_step = state.board.contains_key(&fwd) && fwd != exp_c;
                        let lantern_e = explorer_sightline_edge(state.explorer);
                        let in_beam = valid_step
                            .then(|| is_on_sightline(&state.board, exp_c, lantern_e, fwd))
                            .flatten();
                        let matches_comm = valid_step
                            && state
                                .board
                                .get(&fwd)
                                .is_some_and(|p| (state.card(p.card_id).power_mask() & pos_mask) != 0);
                        out[80] = f32::from(matches_comm);
                        out[81] = f32::from(in_beam.is_some());
                        out[82] = match (in_beam, matches_comm) {
                            (Some(d), true) if d >= 2 => 1.0,
                            (Some(_), true) => 0.5,
                            _ => 0.0,
                        };
                        out[83] = f32::from(!valid_step);
                    } else {
                        let (ray, _) = sightline_ray(&state.board, pc, edge);
                        let mut hits = 0usize;
                        let mut best_enter_pts = 0u8;
                        let mut best_bfs_pts = 0u8;
                        let mut best_flip_pts = 0u8;
                        let fwd_o = ctx.base_o.map_or_else(
                            || {
                                compute_5step_outlook_tracked(
                                    state,
                                    SoloActor::Primary,
                                    state.explorer,
                                    BoardOverlay2::None,
                                    pos_mask,
                                    poison_mask,
                                    anchors,
                                    nav_target,
                                    None,
                                )
                            },
                            |(o, _)| o,
                        );
                        let flip_o = if is_power_live(state, Power::Curiosity) {
                            Some(ctx.base_flip.map_or_else(
                                || {
                                    compute_5step_outlook_tracked(
                                        state,
                                        SoloActor::Primary,
                                        ctx.lead_flip,
                                        BoardOverlay2::None,
                                        pos_mask,
                                        poison_mask,
                                        anchors,
                                        nav_target,
                                        None,
                                    )
                                },
                                |(o, _)| o,
                            ))
                        } else {
                            None
                        };
                        let patron_mask = state
                            .board
                            .get(&pc)
                            .map_or(0u16, |p| state.card(p.card_id).power_mask());
                        for (ri, &c) in ray.as_slice().iter().enumerate() {
                            let dist = (ri + 1) as u8;
                            let Some(p) = state.board.get(&c) else {
                                continue;
                            };
                            let cm = state.card(p.card_id).power_mask();
                            if (cm & pos_mask) == 0 {
                                continue;
                            }
                            hits += 1;
                            let c_best = patron_commission_pts_at_dist(
                                state,
                                pt,
                                scoring,
                                taste_bonus_pts,
                                patron_mask,
                                cm,
                                dist,
                            );
                            if fwd_o.enters(c) {
                                best_enter_pts = best_enter_pts.max(c_best);
                            }
                            if board_bfs_portal_dist(state, exp_c, c).is_some_and(|d| d <= 6) {
                                best_bfs_pts = best_bfs_pts.max(c_best);
                            }
                            if let Some(fo) = flip_o
                                && fo.enters(c)
                            {
                                best_flip_pts = best_flip_pts.max(c_best);
                            }
                        }
                        out[80] = (hits as f32 / 3.0).clamp(0.0, 1.0);
                        out[81] = ray.len() as f32 / 6.0;
                        out[82] = f32::from(best_enter_pts) / 5.0;
                        out[83] = f32::from(best_bfs_pts) / 5.0;
                        out[84] = f32::from(best_flip_pts) / 5.0;
                    }
                }
                ArchetypeState::UsurpersWake(uw) => {
                    if let Some(rp) = uw.rival_pawn {
                        let rc = rp.pos.coord;
                        let fwd = neighbor_coord(rc, edge);
                        let cur_d = hex_distance(rc, exp_c);
                        let next_d = hex_distance(fwd, exp_c);
                        out[80] = f32::from(next_d - cur_d) / 2.0;
                        out[81] = f32::from(is_on_sightline(&state.board, rc, edge, exp_c).is_some());
                        let (ray, _) = sightline_ray(&state.board, rc, edge);
                        let spot_hits = ray
                            .as_slice()
                            .iter()
                            .filter(|&&c| {
                                state
                                    .board
                                    .get(&c)
                                    .is_some_and(|p| (state.card(p.card_id).power_mask() & pos_mask) != 0)
                            })
                            .count();
                        out[82] = (spot_hits as f32 / 3.0).clamp(0.0, 1.0);
                        out[83] = f32::from(!state.board.contains_key(&fwd) || fwd == exp_c);
                        out[84] = f32::from(
                            state
                                .board
                                .get(&fwd)
                                .is_some_and(|p| (state.card(p.card_id).power_mask() & pos_mask) != 0),
                        );
                    }
                }
                ArchetypeState::NoHonor(nh) if nh.watchman.is_some() => {
                    if let Some(w) = nh.watchman {
                        let wc = w.pos.coord;
                        let fwd = neighbor_coord(wc, edge);
                        let cur_d = hex_distance(wc, exp_c);
                        let next_d = hex_distance(fwd, exp_c);
                        out[80] = f32::from(next_d - cur_d) / 2.0;
                        out[81] = f32::from(is_on_sightline(&state.board, wc, edge, exp_c).is_some());
                        out[83] = f32::from(!state.board.contains_key(&fwd) || fwd == exp_c);
                    }
                }
                ArchetypeState::OtherYou(_)
                | ArchetypeState::DevilsArithmetic(_)
                | ArchetypeState::NoHonor(_)
                | ArchetypeState::Ferryman(_)
                | ArchetypeState::Ouroboros(_) => {}
            }
        }
        SoloAction::PowerCharmSwapTributes { slot_a, slot_b } => {
            out[16] = 1.0;
            out[32] = f32::from(slot_a) / 3.0;
            out[33] = f32::from(slot_b) / 3.0;
            if let ArchetypeState::DevilsArithmetic(da) = &state.mode {
                for p in state.card(da.contracts[slot_a as usize]).powers {
                    out[48 + p.index()] = 1.0;
                }
                for p in state.card(da.contracts[slot_b as usize]).powers {
                    out[64 + p.index()] = 1.0;
                }
                out[80] = f32::from(da.tribute_counts[slot_a as usize]) / 6.0;
                out[81] = f32::from(da.tribute_counts[slot_b as usize]) / 6.0;
            }
        }
        SoloAction::PowerCharmMuteContract { slot } => {
            out[16] = 1.0;
            out[32] = f32::from(slot) / 3.0;
            out[34] = 1.0;
            if let ArchetypeState::DevilsArithmetic(da) = &state.mode {
                let s = (slot as usize).min(2);
                for p in state.card(da.contracts[s]).powers {
                    out[48 + p.index()] = 1.0;
                }
                out[80] = f32::from(da.tribute_counts[s]) / 6.0;
                out[81] = f32::from(da.tribute_counts[s] == 0);
            }
        }
        SoloAction::PowerCharmLockContractPower { slot, power } => {
            out[16] = 1.0;
            out[32] = f32::from(slot) / 3.0;
            out[35] = 1.0;
            out[48 + power.index()] = 1.0;
            if let ArchetypeState::DevilsArithmetic(da) = &state.mode {
                let s = (slot as usize).min(2);
                for p in state.card(da.contracts[s]).powers {
                    out[64 + p.index()] = 1.0;
                }
                out[80] = f32::from(da.tribute_counts[s]) / 6.0;
                out[81] = f32::from(da.tribute_counts[s] == 0);
            }
        }
        SoloAction::PowerCharmRotateContracts { delta } => {
            out[16] = 1.0;
            out[32] = f32::from(delta);
        }
        SoloAction::PowerCharmConcealPower { power } => {
            out[16] = 1.0;
            out[48 + power.index()] = 1.0;
        }
        SoloAction::PowerCharmRivalBounce | SoloAction::PowerCharmPeekTop2 => out[16] = 1.0,
        SoloAction::PowerCharmFerryMove { target, coord } => {
            out[16] = 1.0;
            out[32] = f32::from(coord.q) / 6.0;
            out[33] = f32::from(coord.r) / 6.0;
            out[34] = encode_market_target_scalar(target);
            out[80] = f32::from(hex_distance(coord, state.explorer.pos.coord)) / 6.0;
        }
        SoloAction::PowerCharmRotateGate { gate_idx, delta } => {
            out[16] = 1.0;
            out[32] = f32::from(gate_idx) / 3.0;
            out[33] = f32::from(delta);
        }
        SoloAction::PowerGusto => out[17] = 1.0,
        SoloAction::PowerCommandPawn { target } => {
            out[18] = 1.0;
            out[32] = encode_actor_scalar(target);
            // Carbon High `[solo-v7b]` Point #5: expose 5-step commanded Twin outlook!
            if let ArchetypeState::OtherYou(oy) = &state.mode {
                let (texp, tmask, other_c) = match target {
                    SoloActor::Partner => (oy.partner, sec_mask, state.explorer.pos.coord),
                    SoloActor::Primary | SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {
                        (state.explorer, pos_mask, oy.partner.pos.coord)
                    }
                };
                let o5 = compute_5step_outlook_tracked(
                    state,
                    target,
                    texp,
                    BoardOverlay2::None,
                    tmask,
                    0,
                    anchors,
                    Some(other_c),
                    None,
                );
                out[80] = f32::from(o5.score_hits) / 3.0;
                out[81] = f32::from(o5.leaves_start);
                out[82] = f32::from(o5.poison_hits) / 2.0;
                out[83] = f32::from(o5.hits_dead_end || o5.hits_void);
            }
        }
        SoloAction::PowerCommandSplitMove
        | SoloAction::PowerCommandSwapGateTaboo
        | SoloAction::PowerCommandSprint => out[18] = 1.0,
        SoloAction::PowerCommandSwapContracts { slot_a, slot_b } => {
            out[18] = 1.0;
            out[32] = f32::from(slot_a) / 3.0;
            out[33] = f32::from(slot_b) / 3.0;
            out[34] = 1.0;
            if let ArchetypeState::DevilsArithmetic(da) = &state.mode {
                for p in state.card(da.contracts[(slot_a as usize).min(2)]).powers {
                    out[48 + p.index()] = 1.0;
                }
                for p in state.card(da.contracts[(slot_b as usize).min(2)]).powers {
                    out[64 + p.index()] = 1.0;
                }
                out[80] = f32::from(da.tribute_counts[(slot_a as usize).min(2)]) / 6.0;
                out[81] = f32::from(da.tribute_counts[(slot_b as usize).min(2)]) / 6.0;
            }
        }
        SoloAction::PowerCommandTransferTribute { from_slot, to_slot } => {
            out[18] = 1.0;
            out[32] = f32::from(from_slot) / 3.0;
            out[33] = f32::from(to_slot) / 3.0;
            out[35] = 1.0;
            if let ArchetypeState::DevilsArithmetic(da) = &state.mode {
                let f = (from_slot as usize).min(2);
                let t = (to_slot as usize).min(2);
                for p in state.card(da.contracts[f]).powers {
                    out[48 + p.index()] = 1.0;
                }
                for p in state.card(da.contracts[t]).powers {
                    out[64 + p.index()] = 1.0;
                }
                out[80] = f32::from(da.tribute_counts[f]) / 6.0;
                out[81] = f32::from(da.tribute_counts[t]) / 6.0;
            }
        }
        SoloAction::PowerCommandRivalPlace { slot, swap_others } => {
            out[18] = 1.0;
            out[32] = f32::from(slot) / 4.0;
            out[33] = f32::from(swap_others);
            if let ArchetypeState::UsurpersWake(uw) = &state.mode {
                let s = slot as usize;
                if let Some(Some(cid)) = uw.slots.get(s) {
                    for p in state.card(*cid).powers {
                        out[64 + p.index()] = 1.0;
                    }
                }
                if let Some(&prot) = uw.protected_this_turn.get(s) {
                    out[80] = f32::from(prot);
                }
            }
        }
        SoloAction::PowerCommandFerryMove2 { target, coord } => {
            out[18] = 1.0;
            out[32] = f32::from(coord.q) / 6.0;
            out[33] = f32::from(coord.r) / 6.0;
            out[34] = encode_market_target_scalar(target);
            out[80] = f32::from(hex_distance(coord, state.explorer.pos.coord)) / 6.0;
        }
        SoloAction::PowerCommandTeleportGate {
            gate_idx,
            portal_edge,
        } => {
            out[18] = 1.0;
            out[32] = f32::from(gate_idx) / 3.0;
            out[33] = f32::from(portal_edge) / 5.0;
        }
        SoloAction::PowerStealth { dest, facing } => {
            out[19] = 1.0;
            out[32] = f32::from(dest.coord.q) / 6.0;
            out[33] = f32::from(dest.coord.r) / 6.0;
            out[34] = f32::from(dest.world_edge) / 5.0;
            out[35] = dest.portal as u8 as f32 / 2.0;
            out[36] = facing as u8 as f32;
            if let Some(p) = state.board.get(&dest.coord) {
                let cm = state.card(p.card_id).power_mask();
                out[80] = f32::from((cm & lead_pos_mask) != 0);
                out[81] = f32::from((cm & lead_poison_mask) != 0);
            }
            let base_o = ctx.base_o.map_or_else(
                || {
                    compute_5step_outlook_tracked(
                        state,
                        lead,
                        ctx.lead_exp,
                        BoardOverlay2::None,
                        lead_pos_mask,
                        lead_poison_mask,
                        anchors,
                        nav_target,
                        None,
                    )
                },
                |(o, _)| o,
            );
            let next_o = compute_5step_outlook_tracked(
                state,
                lead,
                ExplorerState { pos: dest, facing },
                BoardOverlay2::None,
                lead_pos_mask,
                lead_poison_mask,
                anchors,
                nav_target,
                None,
            );
            write_outlook_slice(&mut out[96..104], next_o);
            out[73] = f32::from(base_o.min_nav_dist - next_o.min_nav_dist) / 4.0;
            out[104] = (f32::from(next_o.score_hits) - f32::from(base_o.score_hits)) / 3.0;
            out[105] = (f32::from(base_o.poison_hits) - f32::from(next_o.poison_hits)) / 2.0;
            out[106] = (f32::from(next_o.max_safe_steps) - f32::from(base_o.max_safe_steps)) / 5.0;
            out[107] = f32::from(next_o.leaves_start) - f32::from(base_o.leaves_start);
            out[108] = f32::from(base_o.hits_dead_end) - f32::from(next_o.hits_dead_end);
            out[109] = f32::from(base_o.hits_void) - f32::from(next_o.hits_void);
        }
        SoloAction::PowerLogic { coord, rotation } => {
            out[20] = 1.0;
            out[32] = f32::from(coord.q) / 6.0;
            out[33] = f32::from(coord.r) / 6.0;
            out[34] = f32::from(rotation) / 5.0;
            if let Some(p) = state.board.get(&coord) {
                write_placement_action_geometry(&mut out, state, p.card_id, coord, rotation, nav_target);
                let cand_ov = BoardOverlay2::single_placed(coord, p.card_id, rotation);
                let cm = state.card(p.card_id).power_mask();
                out[80] = f32::from(exact_entry_points_at(state, cm, coord, cand_ov, pos_mask, sec_mask)) / 5.0;
                overlay = Some(cand_ov);
            }
        }
        SoloAction::PowerBrawn { from, to, rotation } => {
            out[21] = 1.0;
            out[32] = f32::from(from.q) / 6.0;
            out[33] = f32::from(from.r) / 6.0;
            out[34] = f32::from(to.q) / 6.0;
            out[35] = f32::from(to.r) / 6.0;
            out[36] = f32::from(rotation) / 5.0;
            if let Some(p) = state.board.get(&from) {
                write_placement_action_geometry(&mut out, state, p.card_id, to, rotation, nav_target);
                let cand_ov = BoardOverlay2::Two(
                    BoardOverlayEntry::Removed { coord: from },
                    BoardOverlayEntry::Placed {
                        coord: to,
                        card_id: p.card_id,
                        rotation,
                    },
                );
                let cm = state.card(p.card_id).power_mask();
                out[80] = f32::from(exact_entry_points_at(state, cm, to, cand_ov, pos_mask, sec_mask)) / 5.0;
                overlay = Some(cand_ov);
            }
        }
        SoloAction::PowerDeviance {
            coord_a,
            coord_b,
            rotation_a,
            rotation_b,
        } => {
            out[22] = 1.0;
            out[32] = f32::from(coord_a.q) / 6.0;
            out[33] = f32::from(coord_a.r) / 6.0;
            out[34] = f32::from(coord_b.q) / 6.0;
            out[35] = f32::from(coord_b.r) / 6.0;
            if let (Some(pa), Some(pb)) = (state.board.get(&coord_a), state.board.get(&coord_b)) {
                overlay = Some(BoardOverlay2::Two(
                    BoardOverlayEntry::Placed {
                        coord: coord_b,
                        card_id: pa.card_id,
                        rotation: rotation_a,
                    },
                    BoardOverlayEntry::Placed {
                        coord: coord_a,
                        card_id: pb.card_id,
                        rotation: rotation_b,
                    },
                ));
            }
        }
        SoloAction::PowerCreativity {
            hand_card_id,
            target,
            rotation,
        } => {
            out[23] = 1.0;
            out[32] = f32::from(target.q) / 6.0;
            out[33] = f32::from(target.r) / 6.0;
            out[34] = f32::from(rotation) / 5.0;
            let cm = state.card(hand_card_id).power_mask();
            for p in state.card(hand_card_id).powers {
                out[48 + p.index()] = 1.0;
            }
            write_placement_action_geometry(
                &mut out,
                state,
                hand_card_id,
                target,
                rotation,
                nav_target,
            );
            let cand_ov = BoardOverlay2::single_placed(target, hand_card_id, rotation);
            let entry_pts = exact_entry_points_at(state, cm, target, cand_ov, pos_mask, sec_mask);
            out[80] = f32::from(entry_pts) / 5.0;
            out[88] = f32::from((cm & pos_mask) != 0);
            out[89] = f32::from((cm & poison_mask) != 0);
            out[90] = f32::from(hex_distance(target, state.explorer.pos.coord)) / 6.0;
            if let ArchetypeState::PatronTour(pt) = &state.mode {
                let (ray, ext) = sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge);
                out[94] = f32::from(ray.contains(&target) || ext == Some(target));
            }
            overlay = Some(cand_ov);
        }
        SoloAction::PowerKnowHow { coord } => {
            out[24] = 1.0;
            out[32] = f32::from(coord.q) / 6.0;
            out[33] = f32::from(coord.r) / 6.0;
            overlay = Some(BoardOverlay2::single_removed(coord));
        }
        SoloAction::PowerSanctuary => out[25] = 1.0,
        SoloAction::PowerLuck => out[26] = 1.0,
        SoloAction::PowerPhilosophy { hand_card_id, slot } => {
            out[27] = 1.0;
            out[32] = f32::from(slot) / 3.0;
            let hm = state.card(hand_card_id).power_mask();
            for p in state.card(hand_card_id).powers {
                out[48 + p.index()] = 1.0;
            }
            let mut old_slot_mask = 0u16;
            match &state.mode {
                ArchetypeState::DevilsArithmetic(da) => {
                    let s = slot as usize;
                    old_slot_mask = state.card(da.contracts[s]).power_mask();
                    for p in state.card(da.contracts[s]).powers {
                        out[64 + p.index()] = 1.0;
                    }
                    out[80] = f32::from(da.tribute_counts[s]) / 6.0;
                }
                ArchetypeState::UsurpersWake(uw) => {
                    if let Some(Some(cid)) = uw.slots.get(slot as usize) {
                        old_slot_mask = state.card(*cid).power_mask();
                        for p in state.card(*cid).powers {
                            out[64 + p.index()] = 1.0;
                        }
                    }
                }
                ArchetypeState::PatronTour(pt) => {
                    if let Some(Some(cid)) = pt.commissions.get(slot as usize) {
                        old_slot_mask = state.card(*cid).power_mask();
                        for p in state.card(*cid).powers {
                            out[64 + p.index()] = 1.0;
                        }
                    }
                }
                ArchetypeState::ShadowHunt(sh) => {
                    if let Some(Some(cid)) = sh.goals.get(slot as usize) {
                        old_slot_mask = state.card(*cid).power_mask();
                        for p in state.card(*cid).powers {
                            out[64 + p.index()] = 1.0;
                        }
                        out[80] = f32::from(sh.goal_hits.get(slot as usize).copied().unwrap_or(0)) / 4.0;
                    }
                }
                ArchetypeState::NoHonor(nh) if !nh.vault_slots.is_empty() => {
                    if let Some(Some(cid)) = nh.vault_slots.get(slot as usize) {
                        old_slot_mask = state.card(*cid).power_mask();
                        for p in state.card(*cid).powers {
                            out[64 + p.index()] = 1.0;
                        }
                    }
                }
                ArchetypeState::OtherYou(_)
                | ArchetypeState::NoHonor(_)
                | ArchetypeState::Ferryman(_)
                | ArchetypeState::Ouroboros(_) => {
                    old_slot_mask = lead_pos_mask;
                    for p in Power::ALL {
                        if (old_slot_mask & p.bit()) != 0 {
                            out[64 + p.index()] = 1.0;
                        }
                    }
                }
            }
            // Carbon High Wave-5 polish: explicit Persona-upgrade bit (`hand matches Persona & old slot didn't`)!
            let persona_mask = match (&state.config.archetype, &state.mode) {
                (
                    SoloArchetypeConfig::ShadowHunt {
                        stalker_stun_on_match: true,
                        ..
                    },
                    ArchetypeState::ShadowHunt(sh),
                ) => sh.stalker_persona.map_or(0, |c| state.card(c).power_mask()),
                (
                    SoloArchetypeConfig::TheOtherYou {
                        muse_on_bank: true,
                        ..
                    },
                    ArchetypeState::OtherYou(oy),
                ) => oy.mentor_persona.map_or(0, |c| state.card(c).power_mask()),
                (
                    SoloArchetypeConfig::PatronTour {
                        taste_persona: true,
                        ..
                    },
                    ArchetypeState::PatronTour(pt),
                ) => pt.taste_persona.map_or(0, |c| state.card(c).power_mask()),
                (
                    SoloArchetypeConfig::UsurpersWake { obsession, .. },
                    ArchetypeState::UsurpersWake(uw),
                ) if !matches!(obsession, UsurperObsession::None) => {
                    uw.usurper_persona.map_or(0, |c| state.card(c).power_mask())
                }
                _ => 0,
            };
            if persona_mask != 0 {
                out[81] = f32::from((hm & persona_mask) != 0 && (old_slot_mask & persona_mask) == 0);
            }
        }
        SoloAction::PowerPhilosophyPermute { slot_a, slot_b } => {
            out[27] = 1.0;
            out[32] = f32::from(slot_a) / 3.0;
            out[33] = f32::from(slot_b) / 3.0;
            if let ArchetypeState::DevilsArithmetic(da) = &state.mode {
                for p in state.card(da.contracts[slot_a as usize]).powers {
                    out[48 + p.index()] = 1.0;
                }
                for p in state.card(da.contracts[slot_b as usize]).powers {
                    out[64 + p.index()] = 1.0;
                }
                out[80] = f32::from(da.tribute_counts[slot_a as usize]) / 6.0;
                out[81] = f32::from(da.tribute_counts[slot_b as usize]) / 6.0;
            }
        }
        SoloAction::PowerFaith { power } => {
            out[28] = 1.0;
            out[48 + power.index()] = 1.0;
            write_power_choice_cross_terms(&mut out, state, ctx, power);
        }
        SoloAction::PowerWit { power } => {
            out[29] = 1.0;
            out[48 + power.index()] = 1.0;
            write_power_choice_cross_terms(&mut out, state, ctx, power);
        }
        SoloAction::PowerGreed => out[30] = 1.0,
        SoloAction::PowerLust {
            hand_card_id,
            power,
        } => {
            out[31] = 1.0;
            out[48 + power.index()] = 1.0;
            for p in state.card(hand_card_id).powers {
                out[64 + p.index()] = 1.0;
            }
            write_power_choice_cross_terms(&mut out, state, ctx, power);
        }
    }

    // Zero-alloc hoisted BoardOverlay2 5-step move-outlook features in [96..112] + nav/flipped deltas!
    // Uses `HexFootprint` to skip untouched candidate overlays bit-for-bit identically!
    if let Some(ov) = overlay {
        let (base_o, base_fp) = ctx.base_o.unwrap_or_else(|| {
            let mut fp = HexFootprint::new();
            let o = compute_5step_outlook_tracked(
                state,
                lead,
                ctx.lead_exp,
                BoardOverlay2::None,
                lead_pos_mask,
                lead_poison_mask,
                anchors,
                nav_target,
                Some(&mut fp),
            );
            (o, fp)
        });
        let next_o = if base_fp.touches_overlay(ov) {
            compute_5step_outlook_tracked(
                state,
                lead,
                ctx.lead_exp,
                ov,
                lead_pos_mask,
                lead_poison_mask,
                anchors,
                nav_target,
                None,
            )
        } else {
            base_o
        };
        write_outlook_slice(&mut out[96..104], next_o);
        out[73] = f32::from(base_o.min_nav_dist - next_o.min_nav_dist) / 4.0;
        out[104] = (f32::from(next_o.score_hits) - f32::from(base_o.score_hits)) / 3.0;
        out[105] = (f32::from(base_o.poison_hits) - f32::from(next_o.poison_hits)) / 2.0;
        out[106] = (f32::from(next_o.max_safe_steps) - f32::from(base_o.max_safe_steps)) / 5.0;
        out[107] = f32::from(next_o.leaves_start) - f32::from(base_o.leaves_start);
        out[108] = f32::from(base_o.hits_dead_end) - f32::from(next_o.hits_dead_end);
        out[109] = f32::from(base_o.hits_void) - f32::from(next_o.hits_void);

        // Carbon High Blindspot #1 + `[HIGH-4]`: exact wall/rotation-aware `CHARM + Sightline`
        // points using `next_o.enters(cur)`!
        if matches!(state.mode, ArchetypeState::PatronTour(_))
            && let SoloAction::PlayCard { card_id, .. } = action
            && card_can_invoke_live_charm(state, card_id)
        {
            out[87] =
                f32::from(patron_best_charm_reachable_pts(state, ov, pos_mask, &next_o)) / 5.0;
        }

        // Flipped-facing 5-step synergy deltas (Curiosity / Charm self-flip lookahead!).
        let (base_flip, base_flip_fp) = ctx.base_flip.unwrap_or_else(|| {
            let mut fp = HexFootprint::new();
            let o = compute_5step_outlook_tracked(
                state,
                lead,
                ctx.lead_flip,
                BoardOverlay2::None,
                lead_pos_mask,
                lead_poison_mask,
                anchors,
                nav_target,
                Some(&mut fp),
            );
            (o, fp)
        });
        let next_flip = if base_flip_fp.touches_overlay(ov) {
            compute_5step_outlook_tracked(
                state,
                lead,
                ctx.lead_flip,
                ov,
                lead_pos_mask,
                lead_poison_mask,
                anchors,
                nav_target,
                None,
            )
        } else {
            base_flip
        };
        out[78] = (f32::from(next_flip.score_hits) - f32::from(base_flip.score_hits)) / 3.0;
        out[79] = f32::from(next_flip.leaves_start) - f32::from(base_flip.leaves_start);

        if let Some(oy_ctx) = ctx.other_oy {
            let on = if oy_ctx.fp.touches_overlay(ov) {
                compute_nstep_outlook_tracked(
                    state,
                    oy_ctx.actor,
                    oy_ctx.exp,
                    oy_ctx.steps,
                    ov,
                    oy_ctx.mask,
                    0,
                    anchors,
                    oy_ctx.target,
                    None,
                )
            } else {
                oy_ctx.ob
            };
            // Carbon High `[HIGH-5]` + `[solo-v7b]` Point #5: expose Follow-Twin hazard avoidance
            // (`DeadEnd`/`Void` clock-burn under Zero-Death, or `LoseLife` collision under Lives)!
            out[87] = if matches!(
                state.config.archetype,
                SoloArchetypeConfig::TheOtherYou {
                    zero_death_burn_cards,
                    ..
                } if zero_death_burn_cards > 0
            ) {
                f32::midpoint(
                    f32::from(oy_ctx.ob.hits_dead_end) - f32::from(on.hits_dead_end),
                    f32::from(oy_ctx.ob.hits_void) - f32::from(on.hits_void),
                )
            } else {
                (f32::from(oy_ctx.ob.poison_hits) - f32::from(on.poison_hits)) / 2.0
            };
            out[110] = (f32::from(on.score_hits) - f32::from(oy_ctx.ob.score_hits)) / 3.0;
            out[111] = f32::from(on.leaves_start) - f32::from(oy_ctx.ob.leaves_start);
        }
    }

    out
}

/// Explicit additive-bottleneck cross-terms on `ChoosePower` / `Faith` / `Wit` / `Lust` (`[CRITICAL-3]`):
/// exposes Mentor bonus hit, Shadow loudness, Dare+Command clawback, Curiosity flip delta, and Sanctuary urgency!
fn write_power_choice_cross_terms(
    out: &mut [f32; ACTION_DIM],
    state: &SoloState,
    ctx: &SoloActionEncodeCtx,
    power: Power,
) {
    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::TheOtherYou {
                mentor_persona,
                muse_on_bank,
                synergy,
                follow_steps,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) => {
            if *mentor_persona || *synergy == OtherYouSynergy::CrossTwinResonance {
                let trigger_card = if *mentor_persona {
                    oy.mentor_persona
                } else if oy.lead_is_a {
                    oy.goal_b
                } else {
                    oy.goal_a
                };
                let triggers = !oy.mentor_triggered_this_turn
                    && trigger_card
                        .is_some_and(|tc| (state.card(tc).power_mask() & power.bit()) != 0)
                    && (2..=3).contains(&hex_distance(state.explorer.pos.coord, oy.partner.pos.coord));
                out[80] = f32::from(triggers);
            } else {
                // Carbon High `[solo-v7b]` Point #5: Wave-5.5 TwinSightline + O5 Muse `ChoosePower`
                // cross-terms (`CHARM`, `COMMAND`, `PHILOSOPHY`)!
                let (other_actor, other_exp, other_mask, other_idle) =
                    if matches!(ctx.lead, SoloActor::Partner) {
                        (
                            SoloActor::Primary,
                            state.explorer,
                            ctx.pos_mask,
                            state.primary_idle_turns,
                        )
                    } else {
                        (
                            SoloActor::Partner,
                            oy.partner,
                            ctx.sec_mask,
                            state.partner_idle_turns,
                        )
                    };
                let fsteps = (*follow_steps).clamp(1, 5);
                if power == Power::Charm {
                    let ob = compute_nstep_outlook_tracked(
                        state,
                        other_actor,
                        other_exp,
                        fsteps,
                        BoardOverlay2::None,
                        other_mask,
                        0,
                        &ctx.anchors,
                        Some(ctx.lead_exp.pos.coord),
                        None,
                    );
                    let mut flipped = other_exp;
                    flipped.facing = flipped.facing.flip();
                    let of = compute_nstep_outlook_tracked(
                        state,
                        other_actor,
                        flipped,
                        fsteps,
                        BoardOverlay2::None,
                        other_mask,
                        0,
                        &ctx.anchors,
                        Some(ctx.lead_exp.pos.coord),
                        None,
                    );
                    let flip_gain = ((f32::from(of.score_hits) - f32::from(ob.score_hits)) / 2.0
                        + 0.35 * (f32::from(of.leaves_start) - f32::from(ob.leaves_start)))
                    .max(0.0);
                    let lead_o = ctx.base_o.map_or_else(
                        || {
                            compute_5step_outlook_tracked(
                                state,
                                ctx.lead,
                                ctx.lead_exp,
                                BoardOverlay2::None,
                                ctx.lead_pos_mask,
                                ctx.lead_poison_mask,
                                &ctx.anchors,
                                ctx.nav_target,
                                None,
                            )
                        },
                        |(o, _)| o,
                    );
                    let f_edge = explorer_sightline_edge(flipped);
                    let aligns_lead = is_on_sightline(
                        &state.board,
                        flipped.pos.coord,
                        f_edge,
                        ctx.lead_exp.pos.coord,
                    )
                    .is_some()
                        || (0..lead_o.entered_len as usize).any(|i| {
                            is_on_sightline(
                                &state.board,
                                flipped.pos.coord,
                                f_edge,
                                lead_o.entered_coords[i],
                            )
                            .is_some()
                        });
                    out[80] = (flip_gain + if aligns_lead { 0.45 } else { 0.0 }).clamp(0.0, 1.0);
                } else if power == Power::Command {
                    let o5 = compute_5step_outlook_tracked(
                        state,
                        other_actor,
                        other_exp,
                        BoardOverlay2::None,
                        other_mask,
                        0,
                        &ctx.anchors,
                        Some(ctx.lead_exp.pos.coord),
                        None,
                    );
                    let unstall = state.config.common.restless_labyrinth
                        && other_idle >= 1
                        && o5.leaves_start;
                    out[81] = (f32::from(o5.score_hits) / 3.0 + if unstall { 0.45 } else { 0.0 })
                        .clamp(0.0, 1.0);
                } else if power == Power::Philosophy
                    && *muse_on_bank
                    && let Some(mp) = oy.mentor_persona
                {
                    let mm = state.card(mp).power_mask();
                    let hand_has = state
                        .hand
                        .iter()
                        .any(|&c| (state.card(c).power_mask() & mm) != 0);
                    let slot_missing = oy
                        .goal_a
                        .is_some_and(|g| (state.card(g).power_mask() & mm) == 0)
                        || oy
                            .goal_b
                            .is_some_and(|g| (state.card(g).power_mask() & mm) == 0);
                    out[82] = f32::from(hand_has && slot_missing);
                }
            }
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                hunter_motion,
                stalker_signature,
                gaze_dare,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => {
            let loud_matters = !matches!(
                hunter_motion,
                HunterMotion::AlwaysOneHexToward
                    | HunterMotion::ScoreTriggeredOneHex
                    | HunterMotion::ClockworkPursue
            );
            let loud = loud_matters
                && if *stalker_signature {
                    sh.stalker_persona
                        .is_some_and(|sp| (state.card(sp).power_mask() & power.bit()) != 0)
                } else {
                    matches!(power, Power::Gusto | Power::Greed | Power::Stealth)
                };
            out[81] = f32::from(loud);
            if !*gaze_dare && power == Power::Command && sh.dared_this_turn {
                out[82] = -1.0;
            }
        }
        (
            SoloArchetypeConfig::PatronTour {
                scoring,
                diva_selfie,
                ..
            },
            ArchetypeState::PatronTour(pt),
        ) if *scoring != PatronScoring::ReverseLantern => {
            let pc = pt.patron.pos.coord;
            let fwd = neighbor_coord(pc, pt.patron_edge);
            let diva_threat = *diva_selfie
                && !pt.patron_locked_this_turn
                && !pt.patron_command_moved_this_turn
                && !state.is_sanctuary_active()
                && fwd != state.explorer.pos.coord
                && state
                    .board
                    .get(&fwd)
                    .is_some_and(|p| (state.card(p.card_id).power_mask() & ctx.pos_mask) != 0);
            let (cur_pts, _, _, _) =
                evaluate_pawn_sightline_at(state, SoloActor::Patron, pc, pt.patron_edge, ctx.pos_mask);
            if power == Power::Charm {
                let best_pts = ALL_EDGES
                    .iter()
                    .map(|&e| {
                        evaluate_pawn_sightline_at(state, SoloActor::Patron, pc, e, ctx.pos_mask).0
                    })
                    .max()
                    .unwrap_or(cur_pts);
                let gain = f32::from(best_pts.saturating_sub(cur_pts)) / 5.0;
                out[80] = (gain + if diva_threat { 0.45 } else { 0.0 }).clamp(0.0, 1.0);
            } else if power == Power::Command {
                out[81] = if diva_threat {
                    1.0
                } else if cur_pts == 0 {
                    0.65
                } else {
                    0.25
                };
            } else if power == Power::Philosophy {
                let (ray, _) = sightline_ray(&state.board, pc, pt.patron_edge);
                let ray_mask = ray.as_slice().iter().fold(0u16, |acc, &c| {
                    acc | state
                        .board
                        .get(&c)
                        .map_or(0u16, |p| state.card(p.card_id).power_mask())
                });
                let taste_mask = pt.taste_persona.map_or(0u16, |tp| state.card(tp).power_mask());
                let upgrade = state.hand.iter().any(|&cid| {
                    let hm = state.card(cid).power_mask();
                    (hm & ray_mask) != 0 || (taste_mask != 0 && (hm & taste_mask) != 0)
                });
                out[82] = f32::from(upgrade);
            }
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                auditor_spotlight, ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) if uw.rival_pawn.is_some() => {
            if let Some(rp) = uw.rival_pawn {
                let rc = rp.pos.coord;
                let exp_c = state.explorer.pos.coord;
                let fwd = neighbor_coord(rc, uw.rival_edge);
                let steal_threat = !uw.rival_frozen_this_turn
                    && !uw.rival_embargoed_this_turn
                    && fwd != exp_c
                    && state
                        .board
                        .get(&fwd)
                        .is_some_and(|p| (state.card(p.card_id).power_mask() & ctx.pos_mask) != 0);
                let catch_threat = *auditor_spotlight
                    && !state.is_sanctuary_active()
                    && is_on_sightline(&state.board, rc, uw.rival_edge, exp_c).is_some();
                if power == Power::Charm {
                    out[80] = if steal_threat || catch_threat {
                        1.0
                    } else if !state.turn_moved && *auditor_spotlight {
                        0.45
                    } else {
                        0.15
                    };
                } else if power == Power::Command {
                    out[81] = if steal_threat || catch_threat { 1.0 } else { 0.40 };
                }
            }
        }
        _ => {}
    }
    if power == Power::Curiosity {
        let base_o = compute_5step_outlook_tracked(
            state,
            ctx.lead,
            ctx.lead_exp,
            BoardOverlay2::None,
            ctx.lead_pos_mask,
            ctx.lead_poison_mask,
            &ctx.anchors,
            ctx.nav_target,
            None,
        );
        let flip_o = compute_5step_outlook_tracked(
            state,
            ctx.lead,
            ctx.lead_flip,
            BoardOverlay2::None,
            ctx.lead_pos_mask,
            ctx.lead_poison_mask,
            &ctx.anchors,
            ctx.nav_target,
            None,
        );
        out[83] = ((f32::from(flip_o.score_hits) + f32::from(flip_o.best_pawn_sight_pts))
            - (f32::from(base_o.score_hits) + f32::from(base_o.best_pawn_sight_pts)))
            / 3.0;
        out[84] = f32::from(flip_o.leaves_start) - f32::from(base_o.leaves_start);
    } else if state.is_sanctuary_power(power) {
        let threat = !coord_is_end_of_move_safe(state, SoloActor::Primary, state.explorer.pos.coord)
            || (state.config.common.restless_labyrinth && state.primary_idle_turns >= 1);
        out[85] = f32::from(threat);
    } else if power == Power::Gusto {
        // Carbon High `[solo-v7b]` Point #5: direct Gusto scoring / Restless un-stall signal
        // across all modes (cures `28.5% -> 8.6%` Gusto collapse under interior K=64 drift!).
        let base_o = ctx.base_o.map_or_else(
            || {
                compute_5step_outlook_tracked(
                    state,
                    ctx.lead,
                    ctx.lead_exp,
                    BoardOverlay2::None,
                    ctx.lead_pos_mask,
                    ctx.lead_poison_mask,
                    &ctx.anchors,
                    ctx.nav_target,
                    None,
                )
            },
            |(o, _)| o,
        );
        let lead_idle = if matches!(ctx.lead, SoloActor::Partner) {
            state.partner_idle_turns
        } else {
            state.primary_idle_turns
        };
        let unstall = if state.config.common.restless_labyrinth && lead_idle >= 1 && base_o.leaves_start {
            0.5
        } else {
            0.0
        };
        out[86] = (f32::from(base_o.score_hits) / 3.0).max(unstall).clamp(0.0, 1.0);
    }
}

/// Concatenates `[rule_64 || state_384]` into the canonical `INPUT_DIM = 448` vector for
/// `SoloNet` / `SoloFastNet` (`SLZ1`).
pub fn encode_solo_input(state: &SoloState) -> [f32; INPUT_DIM] {
    let rule = encode_solo_rule_features(&state.config);
    encode_solo_input_with_rule_feat(state, &rule)
}

/// Concatenates a precomputed `rule_feat` with freshly encoded `state_384` (skips re-encoding rules per leaf!).
pub fn encode_solo_input_with_rule_feat(
    state: &SoloState,
    rule_feat: &[f32; RULE_DIM],
) -> [f32; INPUT_DIM] {
    let mut out = [0.0f32; INPUT_DIM];
    let st = encode_solo_state_features(state);
    out[0..RULE_DIM].copy_from_slice(rule_feat);
    out[RULE_DIM..INPUT_DIM].copy_from_slice(&st);
    out
}

/// Zero-alloc leaf encoder: writes encoded `legal` action vectors directly into `dst[..k]` and
/// returns the canonical `INPUT_DIM = 448` input vector using a precomputed `rule_feat`.
pub fn encode_solo_state_and_actions_into(
    state: &SoloState,
    legal: &[SoloAction],
    rule_feat: &[f32; RULE_DIM],
    dst: &mut [[f32; ACTION_DIM]],
) -> ([f32; INPUT_DIM], usize) {
    let input = encode_solo_input_with_rule_feat(state, rule_feat);
    let ctx = SoloActionEncodeCtx::for_actions(state, legal);
    let k = legal.len().min(dst.len());
    for (i, &a) in legal.iter().take(k).enumerate() {
        dst[i] = encode_solo_action_features_with_ctx(state, &ctx, a);
    }
    (input, k)
}

/// Encodes both the canonical `INPUT_DIM = 448` state/rule vector and all `legal` action vectors
/// using a single lazy hoisted `SoloActionEncodeCtx` (zero wasted DFS on non-overlay phases!).
pub fn encode_solo_state_and_actions(
    state: &SoloState,
    legal: &[SoloAction],
) -> ([f32; INPUT_DIM], Vec<[f32; ACTION_DIM]>) {
    let input = encode_solo_input(state);
    let ctx = SoloActionEncodeCtx::for_actions(state, legal);
    let actions = legal
        .iter()
        .map(|&a| encode_solo_action_features_with_ctx(state, &ctx, a))
        .collect();
    (input, actions)
}
