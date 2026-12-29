use crate::encoder::RULE_DIM;
use lablife_solo::config::{
    BoardGeometry, CharmCommandTreatment, ClockCoupling, DefenseSlot, DualCadence, ErosionRule,
    HunterMotion, HunterRelocation, OtherYouSynergy, PatronMotion, PatronScoring, RivalBoardMode,
    RivalMotion, RivalSanctuaryMode, ShadowPredatorMode, SoloArchetypeConfig, SoloConfig,
    SoloLuckMode, StalkerBountyMode, StrikeSeverity, TwinCollisionRule, UsurperCoupRule,
    UsurperObsession,
};

/// Encodes `SoloConfig` into a fixed `RULE_DIM = 64` feature vector.
pub fn encode_solo_rule_features(cfg: &SoloConfig) -> [f32; RULE_DIM] {
    let mut out = [0.0f32; RULE_DIM];
    // [0..8]: archetype one-hot (preserving exact solo-v7b slots 0, 1, 4, 7; retired 2, 3, 5, 6 stay 0.0!)
    let arch_idx = match cfg.archetype {
        SoloArchetypeConfig::TheOtherYou { .. } => 0,
        SoloArchetypeConfig::ShadowHunt { .. } => 1,
        SoloArchetypeConfig::UsurpersWake { .. } => 4,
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
    out[13
        + match cfg.common.erosion {
            ErosionRule::None => 0,
            ErosionRule::WakeCollapse => 1,
            ErosionRule::RemoveGoalMatching => 2,
            ErosionRule::RemoveAnyUninhabited => 3,
        }] = 1.0;

    // [17..19]: Defense slot
    out[17
        + match cfg.common.defense_slot {
            DefenseSlot::Sanctuary => 0,
            DefenseSlot::KnowHow => 1,
        }] = 1.0;

    // [19..23]: Board geometry
    out[19
        + match cfg.common.board {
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
    out[24] = f32::from(matches!(
        cfg.common.clock,
        ClockCoupling::DeckAsClock { .. }
    ));
    out[25] = f32::from(cfg.common.restless_labyrinth);
    out[26] = cfg
        .common
        .greed_chain_limit
        .map_or(1.0, |g| f32::from(g) / 4.0);
    out[27
        + match cfg.common.turn_order {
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
            out[37
                + match cadence {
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
            out[35
                + match rival_motion {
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
            out[34
                + match motion {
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
