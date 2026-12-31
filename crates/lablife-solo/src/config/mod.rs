mod adapter;
mod archetypes;
mod common;
mod validate;

pub use adapter::{RulesetToSoloAdapter, SoloRulebookDelta, SoloRulebookProjection};

pub use archetypes::{
    DualCadence, HunterMotion, HunterRelocation, OtherYouSynergy, PatronMotion, PatronScoring,
    RivalBoardMode, RivalMotion, RivalSanctuaryMode, ShadowPredatorMode, SoloArchetypeConfig,
    StalkerBountyMode, StrikeSeverity, TwinCollisionRule, UsurperCoupRule, UsurperObsession,
};
pub use common::{
    BoardGeometry, CharmCommandTreatment, ClockCoupling, CommonSoloAxes, DefenseSlot, ErosionRule,
    SoloLuckMode, SoloPlaymatRimMode, SoloTurnOrderMode,
};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SoloConfig {
    pub label: String,
    pub is_control: bool,
    pub common: CommonSoloAxes,
    pub archetype: SoloArchetypeConfig,
}

impl SoloConfig {
    pub fn config_id(&self) -> String {
        let canonical = format!("{:?}|{:?}", self.common, self.archetype);
        let h = lablife_core::hash_seed_64(&canonical);
        format!("{}-{h:016x}", self.archetype.key())
    }

    // ---- Canonical Baseline Constructors for All 4 Crowned Archetypes ----

    pub fn other_you_baseline() -> Self {
        let mut common = CommonSoloAxes::default_with_deck(38, CharmCommandTreatment::VerbatimPawn);
        common.restless_labyrinth = true;
        Self {
            label: "other-you/base".into(),
            is_control: false,
            common,
            archetype: SoloArchetypeConfig::TheOtherYou {
                tether_radius: Some(4),
                max_sync_gap: Some(1),
                cadence: DualCadence::Both5,
                goal_entries_to_bank: 3,
                goal_quota_each: 5,
                lives: 3,
                choose_lead: false,
                synergy: OtherYouSynergy::None,
                collision_rule: TwinCollisionRule::LoseLife,
                follow_steps: 5,
                mentor_persona: false,
                spent_reunion: false,
                zero_death_burn_cards: 0,
                muse_on_bank: false,
            },
        }
    }

    pub fn shadow_hunt_baseline() -> Self {
        let common = CommonSoloAxes::default_with_deck(36, CharmCommandTreatment::VerbatimPawn);
        Self {
            label: "shadow-hunt/base".into(),
            is_control: false,
            common,
            archetype: SoloArchetypeConfig::ShadowHunt {
                hunter_count: 1,
                hunter_motion: HunterMotion::PathFollow {
                    quiet_steps: 3,
                    surge_steps: 5,
                },
                hunger_ambush: true,
                strike_severity: StrikeSeverity::OneTorchMinus1,
                torches: 3,
                target_points: 18,
                goal_entries_to_bank: 3,
                strike_relocation: HunterRelocation::Farthest,
                stalker_signature: false,
                predator_mode: ShadowPredatorMode::Classic,
                dare_bonus: false,
                open_goal_count: 1,
                stalker_bounty: StalkerBountyMode::None,
                gaze_dare: false,
                stalker_stun_on_match: false,
            },
        }
    }

    pub fn usurpers_wake_baseline() -> Self {
        let mut common = CommonSoloAxes::default_with_deck(48, CharmCommandTreatment::ModeVerb);
        common.erosion = ErosionRule::WakeCollapse;
        Self {
            label: "usurpers-wake/base".into(),
            is_control: false,
            common,
            archetype: SoloArchetypeConfig::UsurpersWake {
                market_width: 3,
                rival_motion: RivalMotion::Bounce,
                claim_cap_per_turn: Some(2),
                rival_sanctuary: RivalSanctuaryMode::Embargo,
                net_target: 10,
                obsession: UsurperObsession::None,
                coup: UsurperCoupRule::None,
                rival_starting_claims: 0,
                rival_board_mode: RivalBoardMode::OffBoardMarket,
                auditor_spotlight: false,
                win_race_target: None,
                rival_race_target: None,
                restless_burn_cards: 1,
            },
        }
    }

    pub fn patron_tour_baseline() -> Self {
        let mut common = CommonSoloAxes::default_with_deck(34, CharmCommandTreatment::VerbatimPawn);
        common.erosion = ErosionRule::None;
        common.restless_labyrinth = true;
        Self {
            label: "patron-tour/base".into(),
            is_control: false,
            common,
            archetype: SoloArchetypeConfig::PatronTour {
                open_commissions: 3,
                target_points: 11,
                motion: PatronMotion::Rotate60Cw,
                scoring: PatronScoring::StrictSightline,
                taste_persona: false,
                taste_bonus_pts: 1,
                restless_burn_cards: 1,
                diva_selfie: false,
            },
        }
    }
}
