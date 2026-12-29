use crate::error::{WasmError, WasmResult};
use crate::wire::WireCardDef;
use lablife_core::DeckGenerationConfig;
use lablife_rules::types::{CardDef, default_canonical_deck};
use lablife_solo::config::{
    CharmCommandTreatment, ClockCoupling, DualCadence, ErosionRule, HunterMotion, HunterRelocation,
    OtherYouSynergy, PatronMotion, PatronScoring, RivalBoardMode, ShadowPredatorMode,
    SoloArchetypeConfig, SoloConfig, StalkerBountyMode, StrikeSeverity, TwinCollisionRule,
    UsurperCoupRule, UsurperObsession,
};
use lablife_solo::solo_target_points;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const SOLO_PRESET_SHADOW_HUNT: &str = "shadow-hunt";
pub const SOLO_PRESET_USURPERS_WAKE: &str = "usurpers-wake";
pub const SOLO_PRESET_PATRON_TOUR: &str = "patron-tour";
pub const SOLO_PRESET_THE_OTHER_YOU: &str = "the-other-you";

pub const ALL_SOLO_PRESET_IDS: [&str; 4] = [
    SOLO_PRESET_SHADOW_HUNT,
    SOLO_PRESET_USURPERS_WAKE,
    SOLO_PRESET_PATRON_TOUR,
    SOLO_PRESET_THE_OTHER_YOU,
];

/// Serializable metadata describing one crowned 1P solo mode preset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct WireSoloPresetMeta {
    pub id: String,
    pub archetype: String,
    pub title: String,
    pub description: String,
    pub config_label: String,
    pub target_points: i16,
    pub deck_size: u8,
    pub resource_label: String,
    pub resource_count: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub rival_target: Option<u8>,
}

/// Builds the exact crowned `solo-v7` `SoloConfig` for one of the 4 canonical preset IDs.
pub fn build_solo_preset_config(preset_id: &str) -> WasmResult<SoloConfig> {
    let cfg = match preset_id {
        SOLO_PRESET_SHADOW_HUNT => build_shadow_hunt_v7(),
        SOLO_PRESET_USURPERS_WAKE => build_usurpers_wake_v7(),
        SOLO_PRESET_PATRON_TOUR => build_patron_tour_v7(),
        SOLO_PRESET_THE_OTHER_YOU => build_the_other_you_v7(),
        other => {
            return Err(WasmError::Validation(format!(
                "Unknown solo preset id '{other}'. Expected one of: {}",
                ALL_SOLO_PRESET_IDS.join(", ")
            )));
        }
    };
    cfg.validate()?;
    Ok(cfg)
}

/// Identifies the matching canonical preset ID for a `SoloConfig`, falling back to its archetype key.
#[must_use]
pub fn detect_solo_preset_id(config: &SoloConfig) -> String {
    for &id in &ALL_SOLO_PRESET_IDS {
        if let Ok(preset) = build_solo_preset_config(id)
            && preset == *config
        {
            return id.to_owned();
        }
    }
    config.archetype.key().to_owned()
}

/// Returns metadata for all 4 crowned `solo-v7` presets.
pub fn all_solo_preset_meta() -> WasmResult<Vec<WireSoloPresetMeta>> {
    let entries = [
        (
            SOLO_PRESET_SHADOW_HUNT,
            "Shadow Hunt",
            "Score 11 points across 3 open goals while dodging the stalking Hunter's Gaze.",
            "Torches",
            3u8,
            None,
        ),
        (
            SOLO_PRESET_USURPERS_WAKE,
            "Auditor's Spotlight",
            "Out-score the roaming Rival to 12 points before it steals 4 market cards.",
            "Deck",
            30u8,
            Some(4u8),
        ),
        (
            SOLO_PRESET_THE_OTHER_YOU,
            "Twin Sightline",
            "Guide two linked explorers to bank 4 goals each before the 30-card deck runs dry.",
            "Lives",
            4u8,
            None,
        ),
        (
            SOLO_PRESET_PATRON_TOUR,
            "The Grand Tour",
            "Score 14 points along the wandering Celebrity Patron's open commission sightlines.",
            "Deck",
            30u8,
            None,
        ),
    ];
    let mut out = Vec::with_capacity(entries.len());
    for (id, title, description, resource_label, resource_count, rival_target) in entries {
        let cfg = build_solo_preset_config(id)?;
        let deck_size = match cfg.common.clock {
            ClockCoupling::DeckAsClock { deck_size } => deck_size,
            ClockCoupling::SeparateClock { clock_turns } => clock_turns,
        };
        out.push(WireSoloPresetMeta {
            id: id.to_owned(),
            archetype: cfg.archetype.key().to_owned(),
            title: title.to_owned(),
            description: description.to_owned(),
            target_points: solo_target_points(&cfg),
            config_label: cfg.label,
            deck_size,
            resource_label: resource_label.to_owned(),
            resource_count,
            rival_target,
        });
    }
    Ok(out)
}

/// Canonical 120-card deck paired with its `WireCardDef` lookup map for a solo session seed.
pub type SoloDeckWithWire = (Arc<[CardDef]>, BTreeMap<String, WireCardDef>);

/// Builds the canonical 120-card deck plus its `WireCardDef` lookup map for a solo session seed.
pub fn build_solo_deck(seed: &str) -> WasmResult<SoloDeckWithWire> {
    let (arr, _) = default_canonical_deck(seed, DeckGenerationConfig::default())?;
    let mut by_id = BTreeMap::new();
    for c in arr.iter() {
        by_id.insert(c.id.to_string(), WireCardDef::from(c));
    }
    Ok((arr, by_id))
}

fn build_shadow_hunt_v7() -> SoloConfig {
    let mut sh = SoloConfig::shadow_hunt_baseline();
    sh.label = "v7-shadow/r2-s5-1entry-t11-d30-l3".into();
    sh.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
    sh.common.restless_labyrinth = true;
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
    } = &mut sh.archetype
    {
        *hunter_count = 1;
        *hunter_motion = HunterMotion::AlwaysOneHexToward;
        *hunger_ambush = false;
        *strike_severity = StrikeSeverity::OneTorchOnly;
        *torches = 3;
        *target_points = 11;
        *goal_entries_to_bank = 1;
        *strike_relocation = HunterRelocation::StayPutStun1;
        *stalker_signature = false;
        *predator_mode = ShadowPredatorMode::TheGaze;
        *dare_bonus = false;
        *open_goal_count = 3;
        *stalker_bounty = StalkerBountyMode::None;
        *gaze_dare = true;
        *stalker_stun_on_match = true;
    }
    sh
}

fn build_usurpers_wake_v7() -> SoloConfig {
    let mut uw = SoloConfig::usurpers_wake_baseline();
    uw.label = "v7-rival/r3-r4-moatpause-burn2-t12-r4-d30".into();
    uw.common.charm_command = CharmCommandTreatment::VerbatimPawn;
    uw.common.erosion = ErosionRule::WakeCollapse;
    uw.common.restless_labyrinth = true;
    uw.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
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
    } = &mut uw.archetype
    {
        *market_width = 3;
        *claim_cap_per_turn = Some(1);
        *obsession = UsurperObsession::FixedRedirectDenyStun;
        *coup = UsurperCoupRule::None;
        *rival_starting_claims = 0;
        *rival_board_mode = RivalBoardMode::ClockworkAdvanceGapPause;
        *auditor_spotlight = true;
        *win_race_target = Some(12);
        *rival_race_target = Some(4);
        *restless_burn_cards = 2;
    }
    uw
}

fn build_patron_tour_v7() -> SoloConfig {
    let mut pt = SoloConfig::patron_tour_baseline();
    pt.label = "v7-patron/r2-panorama-diva-taste1-t14-d30".into();
    pt.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
    pt.common.restless_labyrinth = true;
    pt.common.erosion = ErosionRule::None;
    if let SoloArchetypeConfig::PatronTour {
        open_commissions,
        target_points,
        motion,
        scoring,
        taste_persona,
        taste_bonus_pts,
        restless_burn_cards,
        diva_selfie,
    } = &mut pt.archetype
    {
        *open_commissions = 3;
        *target_points = 14;
        *motion = PatronMotion::WanderingCelebrity;
        *scoring = PatronScoring::DistanceScaled { cap: 3 };
        *taste_persona = true;
        *taste_bonus_pts = 1;
        *restless_burn_cards = 2;
        *diva_selfie = true;
    }
    pt
}

fn build_the_other_you_v7() -> SoloConfig {
    let mut oy = SoloConfig::other_you_baseline();
    oy.label = "v7-orbit/r2-o5-muse-zerodeath-53-burn2-d30".into();
    oy.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
    oy.common.restless_labyrinth = true;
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
    } = &mut oy.archetype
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
    oy
}
