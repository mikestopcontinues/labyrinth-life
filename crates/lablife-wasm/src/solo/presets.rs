use crate::error::{WasmError, WasmResult};
use crate::wire::WireCardDef;
use lablife_core::DeckGenerationConfig;
use lablife_rules::types::{CardDef, default_canonical_deck};
use lablife_solo::config::{
    CharmCommandTreatment, ClockCoupling, CommonSoloAxes, DualCadence, ErosionRule, HunterMotion,
    HunterRelocation, OtherYouSynergy, PatronMotion, PatronScoring, RivalBoardMode, RivalMotion,
    RivalSanctuaryMode, ShadowPredatorMode, SoloArchetypeConfig, SoloConfig, StalkerBountyMode,
    StrikeSeverity, TwinCollisionRule, UsurperCoupRule, UsurperObsession,
};
use lablife_solo::solo_target_points;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const SOLO_PRESET_SHADOW_HUNT: &str = "shadow-hunt";
pub const SOLO_PRESET_USURPERS_WAKE: &str = "usurpers-wake";
pub const SOLO_PRESET_PATRON_TOUR: &str = "patron-tour";
pub const SOLO_PRESET_THE_OTHER_YOU: &str = "the-other-you";

pub const SOLO_PRESET_SHADOW_HUNT_CLEAN: &str = "shadow-hunt-clean";
pub const SOLO_PRESET_USURPERS_WAKE_CLEAN: &str = "usurpers-wake-clean";
pub const SOLO_PRESET_PATRON_TOUR_DUAL_LENS: &str = "patron-tour-dual-lens";
pub const SOLO_PRESET_THE_OTHER_YOU_CROSS_TWIN: &str = "the-other-you-cross-twin";

pub const ALL_SOLO_PRESET_IDS: [&str; 8] = [
    SOLO_PRESET_SHADOW_HUNT,
    SOLO_PRESET_USURPERS_WAKE,
    SOLO_PRESET_THE_OTHER_YOU,
    SOLO_PRESET_PATRON_TOUR,
    SOLO_PRESET_SHADOW_HUNT_CLEAN,
    SOLO_PRESET_USURPERS_WAKE_CLEAN,
    SOLO_PRESET_THE_OTHER_YOU_CROSS_TWIN,
    SOLO_PRESET_PATRON_TOUR_DUAL_LENS,
];

/// Serializable metadata describing one playable 1P solo mode preset (`v7` baseline or `wave1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct WireSoloPresetMeta {
    pub id: String,
    pub archetype: String,
    pub variant: String,
    pub config_id: String,
    pub recommended_hint_engine: String,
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

/// Builds the exact `SoloConfig` for one of the 8 playable solo presets (`v7` + `wave1`).
pub fn build_solo_preset_config(preset_id: &str) -> WasmResult<SoloConfig> {
    let cfg = match preset_id {
        SOLO_PRESET_SHADOW_HUNT => build_shadow_hunt_v7(),
        SOLO_PRESET_USURPERS_WAKE => build_usurpers_wake_v7(),
        SOLO_PRESET_PATRON_TOUR => build_patron_tour_v7(),
        SOLO_PRESET_THE_OTHER_YOU => build_the_other_you_v7(),
        SOLO_PRESET_SHADOW_HUNT_CLEAN => build_shadow_hunt_clean(),
        SOLO_PRESET_USURPERS_WAKE_CLEAN => build_usurpers_wake_clean(),
        SOLO_PRESET_PATRON_TOUR_DUAL_LENS => build_patron_tour_dual_lens(),
        SOLO_PRESET_THE_OTHER_YOU_CROSS_TWIN => build_the_other_you_cross_twin(),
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
/// Matches `common` and `archetype` structurally so altered `label` / `is_control` metadata on
/// imported replays never misclassifies a Wave 1 preset as `v7` or a raw archetype key.
#[must_use]
pub fn detect_solo_preset_id(config: &SoloConfig) -> String {
    for &id in &ALL_SOLO_PRESET_IDS {
        if let Ok(preset) = build_solo_preset_config(id)
            && preset.common == config.common
            && preset.archetype == config.archetype
        {
            return id.to_owned();
        }
    }
    config.archetype.key().to_owned()
}

/// Returns metadata for all 8 playable solo presets (4 `v7` baselines + 4 `wave1` winners).
pub fn all_solo_preset_meta() -> WasmResult<Vec<WireSoloPresetMeta>> {
    let entries = [
        (
            SOLO_PRESET_SHADOW_HUNT,
            "v7",
            "az",
            "Shadow Hunt",
            "Evade a stalking Hunter to score 11 points across 3 open goals—risk +2 dares in its gaze and stun it on Stalker matches.",
        ),
        (
            SOLO_PRESET_USURPERS_WAKE,
            "v7",
            "az",
            "Auditor's Spotlight",
            "Outrace a roaming Auditor to 12 points before it steals 4 market cards, daring spotlight heists across crumbling tiles.",
        ),
        (
            SOLO_PRESET_THE_OTHER_YOU,
            "v7",
            "az",
            "Twin Sightline",
            "Guide two linked explorers to finish 4 goals each—line up straight sightlines so matching hexes score for both.",
        ),
        (
            SOLO_PRESET_PATRON_TOUR,
            "v7",
            "az",
            "The Grand Tour",
            "Lead a wandering Patron through the maze and score 14 points by framing commissions along its straight sightline.",
        ),
        (
            SOLO_PRESET_SHADOW_HUNT_CLEAN,
            "wave1",
            "ismcts32",
            "Shadow Hunt",
            "Evade a stalking Hunter to score 9 points across 3 open goals—risk +2 dares inside its straight gaze.",
        ),
        (
            SOLO_PRESET_USURPERS_WAKE_CLEAN,
            "wave1",
            "ismcts32",
            "Auditor's Spotlight",
            "Outrace a roaming Auditor to 11 points before it claims 4 market cards, risking +2 heists inside its spotlight.",
        ),
        (
            SOLO_PRESET_THE_OTHER_YOU_CROSS_TWIN,
            "wave1",
            "ismcts32",
            "Twin Sightline",
            "Guide two linked explorers to finish 5 goals each—keep them 2–3 hexes apart so matching hexes score for both.",
        ),
        (
            SOLO_PRESET_PATRON_TOUR_DUAL_LENS,
            "wave1",
            "ismcts32",
            "The Grand Tour",
            "Lead a wandering Patron through the maze and score 13 points by framing commissions down its straight sightline.",
        ),
    ];
    let mut out = Vec::with_capacity(entries.len());
    for (id, variant, recommended_hint_engine, title, description) in entries {
        let cfg = build_solo_preset_config(id)?;
        let config_id = cfg.config_id();
        let deck_size = match cfg.common.clock {
            ClockCoupling::DeckAsClock { deck_size } => deck_size,
            ClockCoupling::SeparateClock { clock_turns } => clock_turns,
        };
        let (resource_label, resource_count, rival_target) = match &cfg.archetype {
            SoloArchetypeConfig::ShadowHunt { torches, .. } => ("Torches", *torches, None),
            SoloArchetypeConfig::UsurpersWake {
                rival_race_target, ..
            } => ("Deck", deck_size, *rival_race_target),
            SoloArchetypeConfig::TheOtherYou { .. } | SoloArchetypeConfig::PatronTour { .. } => {
                ("Deck", deck_size, None)
            }
        };
        out.push(WireSoloPresetMeta {
            id: id.to_owned(),
            archetype: cfg.archetype.key().to_owned(),
            variant: variant.to_owned(),
            config_id,
            recommended_hint_engine: recommended_hint_engine.to_owned(),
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
    build_solo_deck_with_roles(seed, None)
}

fn canonical_power_pair(a: &str, b: &str) -> (String, String) {
    let la = a.to_ascii_lowercase();
    let lb = b.to_ascii_lowercase();
    if la <= lb { (la, lb) } else { (lb, la) }
}

struct RoleOverlayMeta {
    id: Option<String>,
    name: String,
    print_name: Option<String>,
}

/// Builds the authoritative 120-card solo deck for `seed` (preserving 100% bit-exact card IDs,
/// powers, and tile loops with headless `lablife-solo` & `solo-v7b` AI) and optionally overlays
/// canonical Role presentation metadata (`role_id`, `role_name`, `role_print_name`) matched by
/// unique unordered power pair from `deck_json`.
pub fn build_solo_deck_with_roles(
    seed: &str,
    deck_json: Option<&str>,
) -> WasmResult<SoloDeckWithWire> {
    let (arr, _) = default_canonical_deck(seed, DeckGenerationConfig::default())?;
    let mut by_id = BTreeMap::new();
    for c in arr.iter() {
        by_id.insert(c.id.to_string(), WireCardDef::from(c));
    }
    if let Some(raw_json) = deck_json
        && !raw_json.trim().is_empty()
    {
        let role_cards: Vec<WireCardDef> = serde_json::from_str(raw_json)?;
        let mut by_pair: BTreeMap<(String, String), RoleOverlayMeta> = BTreeMap::new();
        for rc in role_cards {
            let pair = canonical_power_pair(&rc.powers[0], &rc.powers[1]);
            by_pair.insert(
                pair,
                RoleOverlayMeta {
                    id: rc.role_id,
                    name: rc.role_name,
                    print_name: rc.role_print_name,
                },
            );
        }
        for wc in by_id.values_mut() {
            let pair = canonical_power_pair(&wc.powers[0], &wc.powers[1]);
            if let Some(meta) = by_pair.get(&pair) {
                wc.role_id.clone_from(&meta.id);
                wc.role_name.clone_from(&meta.name);
                wc.role_print_name.clone_from(&meta.print_name);
            }
        }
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

fn wave1_common(deck_size: u8, erosion: ErosionRule) -> CommonSoloAxes {
    let mut common =
        CommonSoloAxes::default_with_deck(deck_size, CharmCommandTreatment::VerbatimPawn);
    common.erosion = erosion;
    common.restless_labyrinth = true;
    common
}

fn build_shadow_hunt_clean() -> SoloConfig {
    SoloConfig {
        label: "bx/shadow-hunt:deck_size=26|goal_entries_to_bank=1|hunter_motion=always-1|open_goal_count=3|stalker_stun_on_match=false|strike_severity=torch-only|target_points=9|torches=3".into(),
        is_control: false,
        common: wave1_common(26, ErosionRule::None),
        archetype: SoloArchetypeConfig::ShadowHunt {
            hunter_count: 1,
            hunter_motion: HunterMotion::AlwaysOneHexToward,
            hunger_ambush: false,
            strike_severity: StrikeSeverity::OneTorchOnly,
            torches: 3,
            target_points: 9,
            goal_entries_to_bank: 1,
            strike_relocation: HunterRelocation::StayPutStun1,
            stalker_signature: false,
            predator_mode: ShadowPredatorMode::TheGaze,
            dare_bonus: false,
            open_goal_count: 3,
            stalker_bounty: StalkerBountyMode::None,
            gaze_dare: true,
            stalker_stun_on_match: false,
        },
    }
}

fn build_patron_tour_dual_lens() -> SoloConfig {
    SoloConfig {
        label: "bx/patron-tour:deck_size=26|diva_selfie=false|motion=wandering|open_commissions=3|restless_burn_cards=1|scoring=panorama-3|target_points=13|taste_persona=false".into(),
        is_control: false,
        common: wave1_common(26, ErosionRule::None),
        archetype: SoloArchetypeConfig::PatronTour {
            open_commissions: 3,
            target_points: 13,
            motion: PatronMotion::WanderingCelebrity,
            scoring: PatronScoring::DistanceScaled { cap: 3 },
            taste_persona: false,
            taste_bonus_pts: 1,
            restless_burn_cards: 1,
            diva_selfie: false,
        },
    }
}

fn build_usurpers_wake_clean() -> SoloConfig {
    SoloConfig {
        label: "bx/usurpers-wake:deck_size=28|erosion=none|obsession=none|restless_burn_cards=1|rival_board_mode=advance|rival_race_target=4|win_race_target=11".into(),
        is_control: false,
        common: wave1_common(28, ErosionRule::None),
        archetype: SoloArchetypeConfig::UsurpersWake {
            market_width: 3,
            rival_motion: RivalMotion::Bounce,
            claim_cap_per_turn: Some(1),
            rival_sanctuary: RivalSanctuaryMode::Embargo,
            net_target: 10,
            obsession: UsurperObsession::None,
            coup: UsurperCoupRule::None,
            rival_starting_claims: 0,
            rival_board_mode: RivalBoardMode::ClockworkAdvance,
            auditor_spotlight: true,
            win_race_target: Some(11),
            rival_race_target: Some(4),
            restless_burn_cards: 1,
        },
    }
}

fn build_the_other_you_cross_twin() -> SoloConfig {
    SoloConfig {
        label: "bx/the-other-you:collision_rule=swap-goals|deck_size=29|follow_steps=3|goal_quota_each=5|muse_on_bank=true|synergy=cross-twin|zero_death_burn_cards=0".into(),
        is_control: false,
        common: wave1_common(29, ErosionRule::None),
        archetype: SoloArchetypeConfig::TheOtherYou {
            tether_radius: None,
            max_sync_gap: None,
            cadence: DualCadence::Both5,
            goal_entries_to_bank: 2,
            goal_quota_each: 5,
            lives: 3,
            choose_lead: true,
            synergy: OtherYouSynergy::CrossTwinResonance,
            collision_rule: TwinCollisionRule::SwapGoals,
            follow_steps: 3,
            mentor_persona: false,
            spent_reunion: false,
            zero_death_burn_cards: 0,
            muse_on_bank: true,
        },
    }
}
