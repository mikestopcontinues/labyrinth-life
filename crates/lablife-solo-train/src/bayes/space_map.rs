//! Reverse [`SoloConfig`] -> [`MultiModeCellId`] mapping, paired CRN signature ablations,
//! and canonical `solo-v7` crowned anchor configs inside the unified 4-mode space.

use super::space::{BayesAblationSpec, cell_to_solo_config};
use lablife_lab::surrogate::{MultiModeCellId, MultiModeFactorSpace};
use lablife_solo::config::{
    CharmCommandTreatment, ClockCoupling, ErosionRule, HunterMotion, OtherYouSynergy, PatronMotion,
    PatronScoring, RivalBoardMode, SoloArchetypeConfig, SoloConfig, StrikeSeverity,
    TwinCollisionRule, UsurperObsession,
};

/// Maps an existing [`SoloConfig`] back into its exact [`MultiModeCellId`] inside `space`
/// (returning `None` for control/ablation configs or out-of-grid configs).
pub fn solo_config_to_cell(
    space: &MultiModeFactorSpace,
    cfg: &SoloConfig,
) -> Option<MultiModeCellId> {
    if cfg.is_control || !cfg.common.restless_labyrinth {
        return None;
    }
    let ClockCoupling::DeckAsClock { deck_size } = cfg.common.clock else {
        return None;
    };
    let mode_id = cfg.archetype.key();
    let pairs: Vec<(&str, String)> = match &cfg.archetype {
        SoloArchetypeConfig::ShadowHunt {
            hunter_motion,
            target_points,
            torches,
            goal_entries_to_bank,
            open_goal_count,
            stalker_stun_on_match,
            strike_severity,
            ..
        } => {
            if cfg.common.charm_command != CharmCommandTreatment::VerbatimPawn
                || cfg.common.erosion != ErosionRule::None
            {
                return None;
            }
            let hm = match hunter_motion {
                HunterMotion::AlwaysOneHexToward => "always-1",
                HunterMotion::ClockworkPursue => "clockwork-pursue",
                HunterMotion::ScoreTriggeredOneHex => "score-1",
                HunterMotion::PathFollow { .. }
                | HunterMotion::WallPhaseHalfPerTurn
                | HunterMotion::LoudTriggeredOneHex => return None,
            };
            let sev = match strike_severity {
                StrikeSeverity::OneTorchOnly => "torch-only",
                StrikeSeverity::OneTorchMinus1 => "torch-minus1",
                StrikeSeverity::OneTorchBurn1Card
                | StrikeSeverity::OneTorchBurn2Cards
                | StrikeSeverity::InstantLoss => return None,
            };
            vec![
                ("deck_size", deck_size.to_string()),
                ("goal_entries_to_bank", goal_entries_to_bank.to_string()),
                ("hunter_motion", hm.into()),
                ("open_goal_count", open_goal_count.to_string()),
                ("stalker_stun_on_match", stalker_stun_on_match.to_string()),
                ("strike_severity", sev.into()),
                ("target_points", target_points.to_string()),
                ("torches", torches.to_string()),
            ]
        }
        SoloArchetypeConfig::UsurpersWake {
            rival_board_mode,
            win_race_target,
            rival_race_target,
            obsession,
            restless_burn_cards,
            auditor_spotlight: true,
            ..
        } => {
            if cfg.common.charm_command != CharmCommandTreatment::VerbatimPawn {
                return None;
            }
            let er = match cfg.common.erosion {
                ErosionRule::None => "none",
                ErosionRule::WakeCollapse => "wake-collapse",
                ErosionRule::RemoveGoalMatching | ErosionRule::RemoveAnyUninhabited => return None,
            };
            let rbm = match rival_board_mode {
                RivalBoardMode::ClockworkAdvanceGapPause => "gap-pause",
                RivalBoardMode::ClockworkAdvance => "advance",
                RivalBoardMode::HexArrowSeekFast => "seek-fast",
                RivalBoardMode::OffBoardMarket
                | RivalBoardMode::HexArrowSeek
                | RivalBoardMode::ClockworkStep => return None,
            };
            let obs = match obsession {
                UsurperObsession::FixedRedirectDenyStun => "fixed-stun",
                UsurperObsession::None => "none",
                UsurperObsession::LivingObsession => return None,
            };
            vec![
                ("deck_size", deck_size.to_string()),
                ("erosion", er.into()),
                ("obsession", obs.into()),
                ("restless_burn_cards", restless_burn_cards.to_string()),
                ("rival_board_mode", rbm.into()),
                ("rival_race_target", (*rival_race_target)?.to_string()),
                ("win_race_target", (*win_race_target)?.to_string()),
            ]
        }
        SoloArchetypeConfig::UsurpersWake {
            auditor_spotlight: false,
            ..
        } => return None,
        SoloArchetypeConfig::TheOtherYou {
            synergy,
            collision_rule,
            zero_death_burn_cards,
            follow_steps,
            muse_on_bank,
            goal_quota_each,
            lives,
            ..
        } => {
            let expected_lives = if *zero_death_burn_cards == 0 { 3 } else { 4 };
            if cfg.common.charm_command != CharmCommandTreatment::VerbatimPawn
                || *lives != expected_lives
            {
                return None;
            }
            let syn = match synergy {
                OtherYouSynergy::TwinSightline => "twin-sightline",
                OtherYouSynergy::CrossTwinResonance => "cross-twin",
                OtherYouSynergy::None
                | OtherYouSynergy::HarmonicOrbit
                | OtherYouSynergy::InHarmony
                | OtherYouSynergy::BandEcho => return None,
            };
            let coll = match collision_rule {
                TwinCollisionRule::SwapGoals => "swap-goals",
                TwinCollisionRule::LoseLife => "lose-life",
            };
            vec![
                ("collision_rule", coll.into()),
                ("deck_size", deck_size.to_string()),
                ("follow_steps", follow_steps.to_string()),
                ("goal_quota_each", goal_quota_each.to_string()),
                ("muse_on_bank", muse_on_bank.to_string()),
                ("synergy", syn.into()),
                ("zero_death_burn_cards", zero_death_burn_cards.to_string()),
            ]
        }
        SoloArchetypeConfig::PatronTour {
            open_commissions,
            target_points,
            motion,
            scoring,
            taste_persona,
            restless_burn_cards,
            diva_selfie,
            ..
        } => {
            if cfg.common.charm_command != CharmCommandTreatment::VerbatimPawn
                || cfg.common.erosion != ErosionRule::None
            {
                return None;
            }
            let mot = match motion {
                PatronMotion::WanderingCelebrity => "wandering",
                PatronMotion::Rotate60Cw => "rotate-60",
                PatronMotion::TurnAwayOnScore => return None,
            };
            let sc = match scoring {
                PatronScoring::StrictSightline => "strict",
                PatronScoring::DualLens => "dual-lens",
                PatronScoring::DistanceScaled { cap: 3 } => "panorama-3",
                PatronScoring::DistanceScaled { .. } => return None,
            };
            vec![
                ("deck_size", deck_size.to_string()),
                ("diva_selfie", diva_selfie.to_string()),
                ("motion", mot.into()),
                ("open_commissions", open_commissions.to_string()),
                ("restless_burn_cards", restless_burn_cards.to_string()),
                ("scoring", sc.into()),
                ("taste_persona", taste_persona.to_string()),
                ("target_points", target_points.to_string()),
            ]
        }
    };

    let mut sorted = pairs;
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    let mut key = String::from(mode_id);
    key.push(':');
    for (i, (k, v)) in sorted.iter().enumerate() {
        if i > 0 {
            key.push('|');
        }
        key.push_str(k);
        key.push('=');
        key.push_str(v);
    }
    let cell = space.cell_from_key(&key)?;
    let decoded = cell_to_solo_config(space, cell).ok()?;
    if decoded.common != cfg.common || decoded.archetype != cfg.archetype {
        return None;
    }
    Some(cell)
}

/// Returns paired 120-card CRN ablations for a promoted High-fidelity cell (`dead-charm-command-120`
/// plus every enabled mode-specific rule toggle evaluated independently).
pub fn signature_ablations_for(cfg: &SoloConfig) -> Vec<BayesAblationSpec> {
    let mut out = Vec::with_capacity(4);
    if matches!(
        cfg.common.charm_command,
        CharmCommandTreatment::VerbatimPawn | CharmCommandTreatment::ModeVerb
    ) {
        let mut dead_cc = cfg.clone();
        dead_cc.label = format!("{}#dead-cc", cfg.label);
        dead_cc.is_control = true;
        dead_cc.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
        out.push(BayesAblationSpec {
            kind: "dead-charm-command-120",
            ablated: dead_cc,
        });
    }

    if cfg.common.erosion == ErosionRule::WakeCollapse {
        let mut no_er = cfg.clone();
        no_er.label = format!("{}#no-erosion", cfg.label);
        no_er.is_control = true;
        no_er.common.erosion = ErosionRule::None;
        out.push(BayesAblationSpec {
            kind: "no-erosion",
            ablated: no_er,
        });
    }

    match &cfg.archetype {
        SoloArchetypeConfig::ShadowHunt {
            stalker_stun_on_match: true,
            ..
        } => {
            let mut c = cfg.clone();
            c.label = format!("{}#no-stalker-stun", cfg.label);
            c.is_control = true;
            if let SoloArchetypeConfig::ShadowHunt {
                stalker_stun_on_match,
                ..
            } = &mut c.archetype
            {
                *stalker_stun_on_match = false;
            }
            out.push(BayesAblationSpec {
                kind: "no-stalker-stun",
                ablated: c,
            });
        }
        SoloArchetypeConfig::UsurpersWake {
            rival_board_mode,
            obsession,
            ..
        } => {
            if *rival_board_mode == RivalBoardMode::ClockworkAdvanceGapPause {
                let mut c = cfg.clone();
                c.label = format!("{}#no-gap-pause", cfg.label);
                c.is_control = true;
                if let SoloArchetypeConfig::UsurpersWake {
                    rival_board_mode, ..
                } = &mut c.archetype
                {
                    *rival_board_mode = RivalBoardMode::ClockworkAdvance;
                }
                out.push(BayesAblationSpec {
                    kind: "no-gap-pause",
                    ablated: c,
                });
            }
            if *obsession != UsurperObsession::None {
                let mut c = cfg.clone();
                c.label = format!("{}#no-obsession", cfg.label);
                c.is_control = true;
                if let SoloArchetypeConfig::UsurpersWake { obsession, .. } = &mut c.archetype {
                    *obsession = UsurperObsession::None;
                }
                out.push(BayesAblationSpec {
                    kind: "no-obsession",
                    ablated: c,
                });
            }
        }
        SoloArchetypeConfig::TheOtherYou {
            muse_on_bank: true, ..
        } => {
            let mut c = cfg.clone();
            c.label = format!("{}#no-muse", cfg.label);
            c.is_control = true;
            if let SoloArchetypeConfig::TheOtherYou { muse_on_bank, .. } = &mut c.archetype {
                *muse_on_bank = false;
            }
            out.push(BayesAblationSpec {
                kind: "no-muse",
                ablated: c,
            });
        }
        SoloArchetypeConfig::PatronTour {
            diva_selfie,
            scoring,
            taste_persona,
            ..
        } => {
            if *diva_selfie {
                let mut c = cfg.clone();
                c.label = format!("{}#no-diva", cfg.label);
                c.is_control = true;
                if let SoloArchetypeConfig::PatronTour { diva_selfie, .. } = &mut c.archetype {
                    *diva_selfie = false;
                }
                out.push(BayesAblationSpec {
                    kind: "no-diva-selfie",
                    ablated: c,
                });
            }
            if *scoring == PatronScoring::DualLens {
                let mut c = cfg.clone();
                c.label = format!("{}#no-dual-lens", cfg.label);
                c.is_control = true;
                if let SoloArchetypeConfig::PatronTour { scoring, .. } = &mut c.archetype {
                    *scoring = PatronScoring::StrictSightline;
                }
                out.push(BayesAblationSpec {
                    kind: "no-dual-lens",
                    ablated: c,
                });
            }
            if *taste_persona {
                let mut c = cfg.clone();
                c.label = format!("{}#no-taste", cfg.label);
                c.is_control = true;
                if let SoloArchetypeConfig::PatronTour { taste_persona, .. } = &mut c.archetype {
                    *taste_persona = false;
                }
                out.push(BayesAblationSpec {
                    kind: "no-taste-persona",
                    ablated: c,
                });
            }
        }
        SoloArchetypeConfig::ShadowHunt { .. } | SoloArchetypeConfig::TheOtherYou { .. } => {}
    }

    out
}

/// Canonical Batch-0 anchor and control configs (7 in-grid cells):
/// the 4 crowned `solo-v7` champions, `PatronTour` cozy rung-1 anchor, paired `PatronTour`
/// `diva_selfie=false` positive fix control, and `ShadowHunt` over-easy cozy negative control.
#[must_use]
pub fn crowned_v7_anchor_configs() -> Vec<SoloConfig> {
    let (cfgs, _) = crate::matrix::build_wave5_final_matrix();
    let keep = [
        "v7-shadow/r3-s5-1entry-t12-d30-l3",
        "v7-shadow/r1-s3-1entry-cozy-t9-d30-l4",
        "v7-rival/r3-r4-moatpause-burn2-t12-r4-d30",
        "v7-orbit/r3-o5-muse-zerodeath-53-burn2-d29",
        "v7-patron/alt-panorama-diva-notaste-t13-d30",
        "v7-patron/r1-panorama-cozy-t13-d32",
    ];
    let mut out: Vec<SoloConfig> = cfgs
        .into_iter()
        .filter(|c| keep.contains(&c.label.as_str()))
        .collect();
    if let Some(mut nodiva) = out
        .iter()
        .find(|c| c.label == "v7-patron/alt-panorama-diva-notaste-t13-d30")
        .cloned()
    {
        nodiva.label = "v7-patron/alt-panorama-nodiva-notaste-t13-d30".into();
        if let SoloArchetypeConfig::PatronTour { diva_selfie, .. } = &mut nodiva.archetype {
            *diva_selfie = false;
        }
        out.push(nodiva);
    }
    out
}
