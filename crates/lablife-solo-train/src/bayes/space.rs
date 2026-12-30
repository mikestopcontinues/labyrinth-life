//! Unified 4-mode solo factor space (`shadow-hunt`, `usurpers-wake`, `the-other-you`,
//! `patron-tour`) strictly parameterized over knobs already encoded in
//! `lablife-solo-ai::encoder::rule::encode_solo_rule_features`.

use anyhow::{Context, Result};
use lablife_lab::surrogate::{
    FactorAxisSpec, ModeSliceSpec, MultiModeCellId, MultiModeFactorSpace, MultiModeSpaceSpec,
    SoloFactorSpaceSpec,
};
use lablife_solo::config::{
    CharmCommandTreatment, ClockCoupling, DualCadence, ErosionRule, HunterMotion, HunterRelocation,
    OtherYouSynergy, PatronMotion, PatronScoring, RivalBoardMode, RivalMotion, RivalSanctuaryMode,
    ShadowPredatorMode, SoloArchetypeConfig, SoloConfig, StalkerBountyMode, StrikeSeverity,
    TwinCollisionRule, UsurperCoupRule, UsurperObsession,
};
use std::collections::BTreeMap;

pub const MODE_SHADOW_HUNT: &str = "shadow-hunt";
pub const MODE_USURPERS_WAKE: &str = "usurpers-wake";
pub const MODE_THE_OTHER_YOU: &str = "the-other-you";
pub const MODE_PATRON_TOUR: &str = "patron-tour";

/// Paired CRN ablation specification attached to promoted High-fidelity cells.
#[derive(Debug, Clone)]
pub struct BayesAblationSpec {
    pub kind: &'static str,
    pub ablated: SoloConfig,
}

/// Builds the Wave-6 unified 4-mode [`MultiModeFactorSpace`] (`18,288` coherent cells total).
///
/// Expands every boundary axis hit by our confirmed per-seed champions (`shadow-4`, `tour-3`,
/// `auditor-4`, `twin-4`) and unlocks already-encoded `UsurpersWake` rival-threat knobs
/// (`rival_starting_claims`, `market_width`, tighter `rival_race_target = 3`, `deck_size = 34`)
/// while leaving `SOLO_ENCODER_HASH` (`0xe2b9_57c3_8b25_e161`) bit-identical.
pub fn build_solo_multi_mode_space() -> Result<MultiModeFactorSpace> {
    let shadow_hunt = ModeSliceSpec {
        mode_id: MODE_SHADOW_HUNT.to_owned(),
        space: SoloFactorSpaceSpec {
            axes: vec![
                FactorAxisSpec::new("deck_size", ["24", "26", "28", "30", "32"]),
                FactorAxisSpec::new("hunter_motion", ["always-1", "clockwork-pursue", "score-1"]),
                FactorAxisSpec::new("target_points", ["7", "8", "9", "11", "12"]),
                FactorAxisSpec::new("torches", ["2", "3", "4"]),
                FactorAxisSpec::new("goal_entries_to_bank", ["1", "2"]),
                FactorAxisSpec::new("open_goal_count", ["2", "3"]),
                FactorAxisSpec::new("stalker_stun_on_match", ["false", "true"]),
                FactorAxisSpec::new("strike_severity", ["torch-only", "torch-minus1"]),
            ],
            forbidden_pairs: vec![],
            interactions: vec![
                (
                    "target_points".into(),
                    "12".into(),
                    "deck_size".into(),
                    "24".into(),
                ),
                (
                    "target_points".into(),
                    "7".into(),
                    "torches".into(),
                    "2".into(),
                ),
                (
                    "goal_entries_to_bank".into(),
                    "2".into(),
                    "target_points".into(),
                    "12".into(),
                ),
            ],
        },
    };

    let usurpers_wake = ModeSliceSpec {
        mode_id: MODE_USURPERS_WAKE.to_owned(),
        space: SoloFactorSpaceSpec {
            axes: vec![
                FactorAxisSpec::new("deck_size", ["28", "30", "32", "34"]),
                FactorAxisSpec::new("erosion", ["none", "wake-collapse"]),
                FactorAxisSpec::new("rival_board_mode", ["gap-pause", "advance", "seek-fast"]),
                FactorAxisSpec::new("win_race_target", ["9", "10", "11", "12"]),
                FactorAxisSpec::new("rival_race_target", ["3", "4", "5", "6"]),
                FactorAxisSpec::new("rival_starting_claims", ["0", "1", "2"]),
                FactorAxisSpec::new("market_width", ["3", "4"]),
                FactorAxisSpec::new("obsession", ["fixed-stun", "none"]),
                FactorAxisSpec::new("restless_burn_cards", ["1", "2"]),
            ],
            // Prevent trivial 1-steal instant-loss races (`starting = 2` vs `target = 3`).
            forbidden_pairs: vec![(
                "rival_starting_claims".into(),
                "2".into(),
                "rival_race_target".into(),
                "3".into(),
            )],
            interactions: vec![
                (
                    "erosion".into(),
                    "wake-collapse".into(),
                    "rival_board_mode".into(),
                    "gap-pause".into(),
                ),
                (
                    "market_width".into(),
                    "4".into(),
                    "rival_board_mode".into(),
                    "seek-fast".into(),
                ),
                (
                    "rival_starting_claims".into(),
                    "1".into(),
                    "rival_race_target".into(),
                    "4".into(),
                ),
                (
                    "win_race_target".into(),
                    "12".into(),
                    "rival_race_target".into(),
                    "3".into(),
                ),
            ],
        },
    };

    let the_other_you = ModeSliceSpec {
        mode_id: MODE_THE_OTHER_YOU.to_owned(),
        space: SoloFactorSpaceSpec {
            axes: vec![
                FactorAxisSpec::new("deck_size", ["24", "26", "29", "30", "32"]),
                FactorAxisSpec::new("synergy", ["twin-sightline", "cross-twin"]),
                FactorAxisSpec::new("collision_rule", ["swap-goals", "lose-life"]),
                FactorAxisSpec::new("zero_death_burn_cards", ["0", "1", "2"]),
                FactorAxisSpec::new("follow_steps", ["2", "3", "4", "5"]),
                FactorAxisSpec::new("muse_on_bank", ["false", "true"]),
                FactorAxisSpec::new("goal_quota_each", ["3", "4", "5", "6"]),
            ],
            forbidden_pairs: vec![],
            interactions: vec![
                (
                    "collision_rule".into(),
                    "swap-goals".into(),
                    "muse_on_bank".into(),
                    "true".into(),
                ),
                (
                    "follow_steps".into(),
                    "2".into(),
                    "goal_quota_each".into(),
                    "6".into(),
                ),
                (
                    "zero_death_burn_cards".into(),
                    "0".into(),
                    "collision_rule".into(),
                    "lose-life".into(),
                ),
            ],
        },
    };

    let patron_tour = ModeSliceSpec {
        mode_id: MODE_PATRON_TOUR.to_owned(),
        space: SoloFactorSpaceSpec {
            axes: vec![
                FactorAxisSpec::new("deck_size", ["22", "24", "26", "28", "30", "32"]),
                FactorAxisSpec::new("motion", ["wandering", "rotate-60"]),
                FactorAxisSpec::new("diva_selfie", ["false", "true"]),
                FactorAxisSpec::new(
                    "scoring",
                    ["strict", "dual-lens", "panorama-2", "panorama-3"],
                ),
                FactorAxisSpec::new("open_commissions", ["2", "3", "4"]),
                FactorAxisSpec::new("target_points", ["10", "11", "13", "14", "15"]),
                FactorAxisSpec::new("taste_persona", ["false", "true"]),
                FactorAxisSpec::new("restless_burn_cards", ["1", "2"]),
            ],
            // `diva_selfie` only triggers on `WanderingCelebrity` steps; eliminate dead twins.
            forbidden_pairs: vec![(
                "motion".into(),
                "rotate-60".into(),
                "diva_selfie".into(),
                "true".into(),
            )],
            interactions: vec![
                (
                    "scoring".into(),
                    "panorama-3".into(),
                    "diva_selfie".into(),
                    "true".into(),
                ),
                (
                    "scoring".into(),
                    "panorama-2".into(),
                    "open_commissions".into(),
                    "4".into(),
                ),
                (
                    "scoring".into(),
                    "dual-lens".into(),
                    "taste_persona".into(),
                    "true".into(),
                ),
            ],
        },
    };

    let spec = MultiModeSpaceSpec {
        modes: vec![shadow_hunt, usurpers_wake, the_other_you, patron_tour],
        shared_axes: vec!["deck_size".into(), "restless_burn_cards".into()],
    };
    MultiModeFactorSpace::try_new(&spec).context("build unified 4-mode solo factor space")
}

fn get_level<'a>(levels: &'a BTreeMap<String, String>, name: &str) -> Result<&'a str> {
    levels
        .get(name)
        .map(String::as_str)
        .with_context(|| format!("missing axis level `{name}`"))
}

fn parse_u8(levels: &BTreeMap<String, String>, name: &str) -> Result<u8> {
    get_level(levels, name)?
        .parse::<u8>()
        .with_context(|| format!("invalid u8 for axis `{name}`"))
}

fn parse_i16(levels: &BTreeMap<String, String>, name: &str) -> Result<i16> {
    get_level(levels, name)?
        .parse::<i16>()
        .with_context(|| format!("invalid i16 for axis `{name}`"))
}

fn parse_bool(levels: &BTreeMap<String, String>, name: &str) -> Result<bool> {
    match get_level(levels, name)? {
        "true" => Ok(true),
        "false" => Ok(false),
        other => anyhow::bail!("invalid bool `{other}` for axis `{name}`"),
    }
}

/// Decodes a coherent [`MultiModeCellId`] into its validated [`SoloConfig`].
pub fn cell_to_solo_config(
    space: &MultiModeFactorSpace,
    cell: MultiModeCellId,
) -> Result<SoloConfig> {
    let mode_id = space
        .mode_id(cell.mode_idx)
        .with_context(|| format!("unknown mode_idx {}", cell.mode_idx))?;
    let lvls = space.cell_axis_levels(cell)?;
    let deck_size = parse_u8(&lvls, "deck_size")?;
    let label = format!("bx/{}", space.key_for_cell(cell)?);

    let cfg = match mode_id {
        MODE_SHADOW_HUNT => {
            let mut c = SoloConfig::shadow_hunt_baseline();
            c.label = label;
            c.common.clock = ClockCoupling::DeckAsClock { deck_size };
            c.common.restless_labyrinth = true;
            let hunter_motion = match get_level(&lvls, "hunter_motion")? {
                "always-1" => HunterMotion::AlwaysOneHexToward,
                "clockwork-pursue" => HunterMotion::ClockworkPursue,
                "score-1" => HunterMotion::ScoreTriggeredOneHex,
                other => anyhow::bail!("unknown shadow-hunt hunter_motion `{other}`"),
            };
            let strike_severity = match get_level(&lvls, "strike_severity")? {
                "torch-only" => StrikeSeverity::OneTorchOnly,
                "torch-minus1" => StrikeSeverity::OneTorchMinus1,
                other => anyhow::bail!("unknown shadow-hunt strike_severity `{other}`"),
            };
            c.archetype = SoloArchetypeConfig::ShadowHunt {
                hunter_count: 1,
                hunter_motion,
                hunger_ambush: false,
                strike_severity,
                torches: parse_u8(&lvls, "torches")?,
                target_points: parse_i16(&lvls, "target_points")?,
                goal_entries_to_bank: parse_u8(&lvls, "goal_entries_to_bank")?,
                strike_relocation: HunterRelocation::StayPutStun1,
                stalker_signature: false,
                predator_mode: ShadowPredatorMode::TheGaze,
                dare_bonus: false,
                open_goal_count: parse_u8(&lvls, "open_goal_count")?,
                stalker_bounty: StalkerBountyMode::None,
                gaze_dare: true,
                stalker_stun_on_match: parse_bool(&lvls, "stalker_stun_on_match")?,
            };
            c
        }
        MODE_USURPERS_WAKE => {
            let mut c = SoloConfig::usurpers_wake_baseline();
            c.label = label;
            c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
            c.common.clock = ClockCoupling::DeckAsClock { deck_size };
            c.common.restless_labyrinth = true;
            c.common.erosion = match get_level(&lvls, "erosion")? {
                "none" => ErosionRule::None,
                "wake-collapse" => ErosionRule::WakeCollapse,
                other => anyhow::bail!("unknown usurpers-wake erosion `{other}`"),
            };
            let rival_board_mode = match get_level(&lvls, "rival_board_mode")? {
                "gap-pause" => RivalBoardMode::ClockworkAdvanceGapPause,
                "advance" => RivalBoardMode::ClockworkAdvance,
                "seek-fast" => RivalBoardMode::HexArrowSeekFast,
                other => anyhow::bail!("unknown usurpers-wake rival_board_mode `{other}`"),
            };
            let obsession = match get_level(&lvls, "obsession")? {
                "fixed-stun" => UsurperObsession::FixedRedirectDenyStun,
                "none" => UsurperObsession::None,
                other => anyhow::bail!("unknown usurpers-wake obsession `{other}`"),
            };
            c.archetype = SoloArchetypeConfig::UsurpersWake {
                market_width: parse_u8(&lvls, "market_width")?,
                rival_motion: RivalMotion::Bounce,
                claim_cap_per_turn: Some(1),
                rival_sanctuary: RivalSanctuaryMode::Embargo,
                net_target: 10,
                obsession,
                coup: UsurperCoupRule::None,
                rival_starting_claims: parse_u8(&lvls, "rival_starting_claims")?,
                rival_board_mode,
                auditor_spotlight: true,
                win_race_target: Some(parse_u8(&lvls, "win_race_target")?),
                rival_race_target: Some(parse_u8(&lvls, "rival_race_target")?),
                restless_burn_cards: parse_u8(&lvls, "restless_burn_cards")?,
            };
            c
        }
        MODE_THE_OTHER_YOU => {
            let mut c = SoloConfig::other_you_baseline();
            c.label = label;
            c.common.clock = ClockCoupling::DeckAsClock { deck_size };
            c.common.restless_labyrinth = true;
            let synergy = match get_level(&lvls, "synergy")? {
                "twin-sightline" => OtherYouSynergy::TwinSightline,
                "cross-twin" => OtherYouSynergy::CrossTwinResonance,
                other => anyhow::bail!("unknown the-other-you synergy `{other}`"),
            };
            let collision_rule = match get_level(&lvls, "collision_rule")? {
                "swap-goals" => TwinCollisionRule::SwapGoals,
                "lose-life" => TwinCollisionRule::LoseLife,
                other => anyhow::bail!("unknown the-other-you collision_rule `{other}`"),
            };
            let zero_death_burn_cards = parse_u8(&lvls, "zero_death_burn_cards")?;
            let lives = if zero_death_burn_cards == 0 { 3 } else { 4 };
            c.archetype = SoloArchetypeConfig::TheOtherYou {
                tether_radius: None,
                max_sync_gap: None,
                cadence: DualCadence::Both5,
                goal_entries_to_bank: 2,
                goal_quota_each: parse_u8(&lvls, "goal_quota_each")?,
                lives,
                choose_lead: true,
                synergy,
                collision_rule,
                follow_steps: parse_u8(&lvls, "follow_steps")?,
                mentor_persona: false,
                spent_reunion: false,
                zero_death_burn_cards,
                muse_on_bank: parse_bool(&lvls, "muse_on_bank")?,
            };
            c
        }
        MODE_PATRON_TOUR => {
            let mut c = SoloConfig::patron_tour_baseline();
            c.label = label;
            c.common.clock = ClockCoupling::DeckAsClock { deck_size };
            c.common.restless_labyrinth = true;
            c.common.erosion = ErosionRule::None;
            let motion = match get_level(&lvls, "motion")? {
                "wandering" => PatronMotion::WanderingCelebrity,
                "rotate-60" => PatronMotion::Rotate60Cw,
                other => anyhow::bail!("unknown patron-tour motion `{other}`"),
            };
            let scoring = match get_level(&lvls, "scoring")? {
                "strict" => PatronScoring::StrictSightline,
                "dual-lens" => PatronScoring::DualLens,
                "panorama-2" => PatronScoring::DistanceScaled { cap: 2 },
                "panorama-3" => PatronScoring::DistanceScaled { cap: 3 },
                other => anyhow::bail!("unknown patron-tour scoring `{other}`"),
            };
            c.archetype = SoloArchetypeConfig::PatronTour {
                open_commissions: parse_u8(&lvls, "open_commissions")?,
                target_points: parse_i16(&lvls, "target_points")?,
                motion,
                scoring,
                taste_persona: parse_bool(&lvls, "taste_persona")?,
                taste_bonus_pts: 1,
                restless_burn_cards: parse_u8(&lvls, "restless_burn_cards")?,
                diva_selfie: parse_bool(&lvls, "diva_selfie")?,
            };
            c
        }
        other => anyhow::bail!("unexpected mode_id `{other}`"),
    };

    cfg.validate()
        .map_err(|e| anyhow::anyhow!("invalid SoloConfig for `{}`: {e}", cfg.label))?;
    Ok(cfg)
}
