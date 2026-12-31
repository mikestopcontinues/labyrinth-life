use super::SoloRulebookDelta;
use crate::config::{
    OtherYouSynergy, PatronMotion, PatronScoring, RivalBoardMode, ShadowPredatorMode,
    SoloArchetypeConfig, StalkerBountyMode, TwinCollisionRule, UsurperCoupRule, UsurperObsession,
};

pub(super) fn append_archetype_deltas(
    archetype: &SoloArchetypeConfig,
    deltas: &mut Vec<SoloRulebookDelta>,
) {
    match archetype {
        SoloArchetypeConfig::TheOtherYou {
            tether_radius,
            max_sync_gap,
            choose_lead,
            synergy,
            collision_rule,
            mentor_persona,
            spent_reunion,
            zero_death_burn_cards,
            muse_on_bank,
            ..
        } => {
            deltas.push(SoloRulebookDelta::new(
                "solo-mode",
                "multiplayer race to target",
                "TheOtherYou (dual Twins with dual Goals)",
            ));
            if tether_radius.is_some() || max_sync_gap.is_some() {
                deltas.push(SoloRulebookDelta::new(
                    "twin-constraints",
                    "none",
                    format!("tether={tether_radius:?} sync_gap={max_sync_gap:?}"),
                ));
            }
            if *choose_lead {
                deltas.push(SoloRulebookDelta::new(
                    "choose-lead",
                    "fixed turn actor",
                    "choose lead Twin each turn",
                ));
            }
            if *synergy != OtherYouSynergy::None {
                deltas.push(SoloRulebookDelta::new(
                    "twin-synergy",
                    "none",
                    format!("{synergy:?}"),
                ));
            }
            match collision_rule {
                TwinCollisionRule::None | TwinCollisionRule::LoseLife => {}
                TwinCollisionRule::SwapGoals => {
                    deltas.push(SoloRulebookDelta::new(
                        "twin-collision",
                        "none",
                        format!("{collision_rule:?}"),
                    ));
                }
            }
            if *mentor_persona || *muse_on_bank {
                deltas.push(SoloRulebookDelta::new(
                    "persona-card",
                    "none",
                    format!("mentor={mentor_persona} muse_on_bank={muse_on_bank}"),
                ));
            }
            if *spent_reunion || *zero_death_burn_cards > 0 {
                deltas.push(SoloRulebookDelta::new(
                    "twin-exhaustion",
                    "none",
                    format!(
                        "spent_reunion={spent_reunion} zero_death_burn={zero_death_burn_cards}"
                    ),
                ));
            }
        }
        SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            strike_relocation,
            stalker_signature,
            predator_mode,
            dare_bonus,
            open_goal_count,
            stalker_bounty,
            gaze_dare,
            stalker_stun_on_match,
            ..
        } => {
            deltas.push(SoloRulebookDelta::new(
                "solo-mode",
                "multiplayer race to target",
                format!("ShadowHunt ({hunter_count} Hunter(s), {open_goal_count} Goals)"),
            ));
            if *predator_mode != ShadowPredatorMode::Classic {
                deltas.push(SoloRulebookDelta::new(
                    "predator-mode",
                    "none",
                    format!("{predator_mode:?} / {strike_relocation:?}"),
                ));
            }
            if *dare_bonus || *gaze_dare {
                deltas.push(SoloRulebookDelta::new(
                    "dare-bonus",
                    "none",
                    format!("dare={dare_bonus} gaze_dare={gaze_dare}"),
                ));
            }
            if *stalker_signature
                || *stalker_stun_on_match
                || *stalker_bounty != StalkerBountyMode::None
            {
                deltas.push(SoloRulebookDelta::new(
                    "persona-card",
                    "none",
                    format!(
                        "signature={stalker_signature} stun={stalker_stun_on_match} bounty={stalker_bounty:?}"
                    ),
                ));
            }
        }
        SoloArchetypeConfig::UsurpersWake {
            rival_board_mode,
            obsession,
            coup,
            auditor_spotlight,
            win_race_target,
            rival_race_target,
            ..
        } => {
            deltas.push(SoloRulebookDelta::new(
                "solo-mode",
                "multiplayer race to target",
                format!("UsurpersWake ({rival_board_mode:?})"),
            ));
            if *rival_board_mode != RivalBoardMode::OffBoardMarket && *auditor_spotlight {
                deltas.push(SoloRulebookDelta::new(
                    "auditor-spotlight",
                    "none",
                    "Sightline catch & bonus heist",
                ));
            }
            if *obsession != UsurperObsession::None {
                deltas.push(SoloRulebookDelta::new(
                    "persona-card",
                    "none",
                    format!("{obsession:?}"),
                ));
            }
            if *coup != UsurperCoupRule::None {
                deltas.push(SoloRulebookDelta::new(
                    "early-coup",
                    "none",
                    format!("{coup:?}"),
                ));
            }
            if win_race_target.is_some() || rival_race_target.is_some() {
                deltas.push(SoloRulebookDelta::new(
                    "race-targets",
                    "target score only",
                    format!("player={win_race_target:?} rival={rival_race_target:?}"),
                ));
            }
        }
        SoloArchetypeConfig::PatronTour {
            open_commissions,
            motion,
            scoring,
            taste_persona,
            diva_selfie,
            ..
        } => {
            deltas.push(SoloRulebookDelta::new(
                "solo-mode",
                "multiplayer race to target",
                format!("PatronTour ({open_commissions} Commissions, {motion:?})"),
            ));
            if *scoring != PatronScoring::StrictSightline {
                deltas.push(SoloRulebookDelta::new(
                    "patron-scoring",
                    "fixed match points",
                    format!("{scoring:?}"),
                ));
            }
            if *taste_persona {
                deltas.push(SoloRulebookDelta::new(
                    "persona-card",
                    "none",
                    "Taste Persona bonus",
                ));
            }
            if *diva_selfie {
                deltas.push(SoloRulebookDelta::new(
                    "diva-selfie",
                    "none",
                    "Patron discards matching Commission on step",
                ));
            }
            if *motion == PatronMotion::TurnAwayOnScore {
                deltas.push(SoloRulebookDelta::new(
                    "patron-rotation",
                    "none",
                    "spins 180° away on score",
                ));
            }
        }
    }
}
