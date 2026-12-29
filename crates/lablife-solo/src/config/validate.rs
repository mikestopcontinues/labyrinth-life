use super::{
    CharmCommandTreatment, ClockCoupling, HunterMotion, RivalBoardMode, SoloArchetypeConfig,
    SoloConfig, StalkerBountyMode, UsurperObsession,
};

impl SoloConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.common.charm_command == CharmCommandTreatment::VerbatimPawn
            && !self.archetype.supports_verbatim_pawn()
        {
            return Err(format!(
                "VerbatimPawn Charm/Command requires a board-pawn archetype, not '{}'",
                self.archetype.key()
            ));
        }

        match self.common.clock {
            ClockCoupling::DeckAsClock { deck_size } => {
                if deck_size < 6 {
                    return Err(format!("deck_size must be >= 6, got {deck_size}"));
                }
            }
            ClockCoupling::SeparateClock { clock_turns } => {
                if clock_turns < 4 {
                    return Err(format!("clock_turns must be >= 4, got {clock_turns}"));
                }
            }
        }

        match &self.archetype {
            SoloArchetypeConfig::TheOtherYou {
                goal_entries_to_bank,
                goal_quota_each,
                lives,
                follow_steps,
                mentor_persona,
                muse_on_bank,
                ..
            } => {
                if *goal_entries_to_bank == 0 || *goal_quota_each == 0 || *lives == 0 {
                    return Err("TheOtherYou entries, quota, and lives must be >= 1".into());
                }
                if !matches!(follow_steps, 1..=5) {
                    return Err(format!(
                        "TheOtherYou follow_steps must be 1..=5, got {follow_steps}"
                    ));
                }
                if *mentor_persona || *muse_on_bank {
                    match self.common.clock {
                        ClockCoupling::SeparateClock { .. } => {
                            return Err(
                                "TheOtherYou Persona requires DeckAsClock with unused reserve cards"
                                    .into(),
                            );
                        }
                        ClockCoupling::DeckAsClock { deck_size } if deck_size > 70 => {
                            return Err(
                                "TheOtherYou Persona requires deck_size <= 70 for reserve draw"
                                    .into(),
                            );
                        }
                        ClockCoupling::DeckAsClock { .. } => {}
                    }
                }
            }
            SoloArchetypeConfig::ShadowHunt {
                hunter_count,
                hunter_motion,
                torches,
                target_points,
                goal_entries_to_bank,
                stalker_signature,
                stalker_stun_on_match,
                open_goal_count,
                stalker_bounty,
                ..
            } => {
                if !matches!(hunter_count, 1 | 2) {
                    return Err(format!("hunter_count must be 1 or 2, got {hunter_count}"));
                }
                if !matches!(open_goal_count, 1..=3) {
                    return Err(format!(
                        "ShadowHunt open_goal_count must be 1..=3, got {open_goal_count}"
                    ));
                }
                if *stalker_bounty != StalkerBountyMode::None
                    && !(*stalker_signature || *stalker_stun_on_match)
                {
                    return Err("ShadowHunt stalker_bounty requires a Stalker Persona".into());
                }
                if let HunterMotion::PathFollow {
                    quiet_steps,
                    surge_steps,
                } = hunter_motion
                    && (*quiet_steps == 0 || *surge_steps == 0)
                {
                    return Err("PathFollow steps must be >= 1".into());
                }
                if *torches == 0 || *target_points <= 0 || *goal_entries_to_bank == 0 {
                    return Err(
                        "ShadowHunt torches, target_points, and entries must be >= 1".into(),
                    );
                }
                if *stalker_signature || *stalker_stun_on_match {
                    match self.common.clock {
                        ClockCoupling::SeparateClock { .. } => {
                            return Err(
                                "ShadowHunt Stalker Persona requires DeckAsClock with unused reserve cards"
                                    .into(),
                            );
                        }
                        ClockCoupling::DeckAsClock { deck_size } if deck_size > 70 => {
                            return Err(
                                "ShadowHunt Stalker Persona requires deck_size <= 70 for reserve draw"
                                    .into(),
                            );
                        }
                        ClockCoupling::DeckAsClock { .. } => {}
                    }
                }
            }
            SoloArchetypeConfig::UsurpersWake {
                market_width,
                net_target,
                obsession,
                rival_starting_claims,
                rival_board_mode,
                auditor_spotlight,
                win_race_target,
                rival_race_target,
                restless_burn_cards,
                ..
            } => {
                if !matches!(restless_burn_cards, 1..=3) {
                    return Err(format!(
                        "UsurpersWake restless_burn_cards must be 1..=3, got {restless_burn_cards}"
                    ));
                }
                if !matches!(market_width, 2..=4) {
                    return Err(format!("market_width must be 2..=4, got {market_width}"));
                }
                if *net_target <= 0 {
                    return Err("UsurpersWake net_target must be >= 1".into());
                }
                if *rival_starting_claims > 4 {
                    return Err(format!(
                        "rival_starting_claims must be <= 4, got {rival_starting_claims}"
                    ));
                }
                if *auditor_spotlight && *rival_board_mode == RivalBoardMode::OffBoardMarket {
                    return Err(
                        "UsurpersWake auditor_spotlight requires an on-maze rival_board_mode"
                            .into(),
                    );
                }
                if let Some(wt) = win_race_target
                    && *wt == 0
                {
                    return Err("UsurpersWake win_race_target must be >= 1".into());
                }
                if let Some(rt) = rival_race_target
                    && *rt == 0
                {
                    return Err("UsurpersWake rival_race_target must be >= 1".into());
                }
                if *obsession != UsurperObsession::None || *rival_starting_claims > 0 {
                    match self.common.clock {
                        ClockCoupling::SeparateClock { .. } => {
                            return Err(
                                "UsurpersWake Persona/handicap requires DeckAsClock with unused reserve cards"
                                    .into(),
                            );
                        }
                        ClockCoupling::DeckAsClock { deck_size } if deck_size > 70 => {
                            return Err(
                                "UsurpersWake Persona/handicap requires deck_size <= 70 for reserve draw"
                                    .into(),
                            );
                        }
                        ClockCoupling::DeckAsClock { .. } => {}
                    }
                }
            }
            SoloArchetypeConfig::PatronTour {
                open_commissions,
                target_points,
                taste_persona,
                taste_bonus_pts,
                restless_burn_cards,
                ..
            } => {
                if !matches!(open_commissions, 1..=4) {
                    return Err(format!(
                        "PatronTour open_commissions must be 1..=4, got {open_commissions}"
                    ));
                }
                if *target_points <= 0 {
                    return Err("PatronTour target_points must be >= 1".into());
                }
                if !matches!(taste_bonus_pts, 1..=3) {
                    return Err(format!(
                        "PatronTour taste_bonus_pts must be 1..=3, got {taste_bonus_pts}"
                    ));
                }
                if !matches!(restless_burn_cards, 1..=4) {
                    return Err(format!(
                        "PatronTour restless_burn_cards must be 1..=4, got {restless_burn_cards}"
                    ));
                }
                if *taste_persona {
                    match self.common.clock {
                        ClockCoupling::SeparateClock { .. } => {
                            return Err(
                                "PatronTour taste_persona requires DeckAsClock with unused reserve cards"
                                    .into(),
                            );
                        }
                        ClockCoupling::DeckAsClock { deck_size } if deck_size > 70 => {
                            return Err(
                                "PatronTour taste_persona requires deck_size <= 70 for reserve draw"
                                    .into(),
                            );
                        }
                        ClockCoupling::DeckAsClock { .. } => {}
                    }
                }
            }
        }
        Ok(())
    }
}
