use super::{
    BoardGeometry, CharmCommandTreatment, ClockCoupling, CommonSoloAxes, DefenseSlot, ErosionRule,
    OtherYouSynergy, PatronMotion, PatronScoring, RivalBoardMode, ShadowPredatorMode,
    SoloArchetypeConfig, SoloConfig, SoloLuckMode, StalkerBountyMode, TwinCollisionRule,
    UsurperCoupRule, UsurperObsession,
};
use crate::error::SoloError;
use lablife_rules::hex::INFINITE_PLAYMAT_RADIUS;
use lablife_rules::types::{
    DeckExhaustionMode, DevianceMode, KnowHowMode, LuckMode, PlaymatRimMode, Power, RulesetConfig,
    VoidBehavior,
};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Default deck clock used when projecting a multiplayer `RulesetConfig` onto solo `CommonSoloAxes`.
const DEFAULT_PROJECTED_DECK_SIZE: u8 = 36;

/// Single human-readable exception rule separating a 1P solo mode from a 2P–6P `RulesetConfig`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SoloRulebookDelta {
    pub axis: String,
    pub mp_rule: String,
    pub solo_rule: String,
}

impl SoloRulebookDelta {
    fn new(axis: &str, mp_rule: impl Into<String>, solo_rule: impl Into<String>) -> Self {
        Self {
            axis: axis.to_owned(),
            mp_rule: mp_rule.into(),
            solo_rule: solo_rule.into(),
        }
    }
}

impl fmt::Display for SoloRulebookDelta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: MP={} -> Solo={}",
            self.axis, self.mp_rule, self.solo_rule
        )
    }
}

/// Result of projecting a multiplayer `RulesetConfig` onto `CommonSoloAxes`, paired with the
/// explicit list of 1P rulebook exception deltas a player must learn on top of the MP rulebook.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoloRulebookProjection {
    pub common: CommonSoloAxes,
    pub deltas: Vec<SoloRulebookDelta>,
}

impl SoloRulebookProjection {
    /// Total count of distinct rulebook exception deltas required beyond the MP `RulesetConfig`.
    #[inline]
    #[must_use]
    pub fn delta_count(&self) -> usize {
        self.deltas.len()
    }

    /// Returns `true` if `axis` appears in the delta list.
    #[inline]
    #[must_use]
    pub fn has_delta(&self, axis: &str) -> bool {
        self.deltas.iter().any(|d| d.axis == axis)
    }
}

/// Deep adapter translating multiplayer `RulesetConfig` axes onto solo `CommonSoloAxes` and
/// auditing the exact 1P rulebook exception-delta surface against any concrete `SoloConfig`.
pub struct RulesetToSoloAdapter;

impl RulesetToSoloAdapter {
    /// Projects a multiplayer `RulesetConfig` into `CommonSoloAxes` and records every axis where
    /// solo semantics diverge from the MP rulebook (clock, unmapped rim/radius/luck/defense/void).
    #[must_use]
    pub fn project_common(mp: &RulesetConfig) -> SoloRulebookProjection {
        let mut deltas = Vec::new();

        let charm_command =
            if mp.is_power_disabled(Power::Charm) && mp.is_power_disabled(Power::Command) {
                CharmCommandTreatment::DeadCharmCommand
            } else {
                if mp.is_power_disabled(Power::Charm) || mp.is_power_disabled(Power::Command) {
                    let charm_s = if mp.is_power_disabled(Power::Charm) {
                        "off"
                    } else {
                        "on"
                    };
                    let cmd_s = if mp.is_power_disabled(Power::Command) {
                        "off"
                    } else {
                        "on"
                    };
                    deltas.push(SoloRulebookDelta::new(
                        "charm-command",
                        format!("Charm={charm_s} Command={cmd_s}"),
                        "VerbatimPawn (shared toggle for Charm & Command)",
                    ));
                }
                CharmCommandTreatment::VerbatimPawn
            };

        let non_cc_disabled =
            mp.disabled_powers_mask & !(Power::Charm.bit() | Power::Command.bit());
        if non_cc_disabled != 0 {
            deltas.push(SoloRulebookDelta::new(
                "disabled-powers",
                format!("mask=0x{non_cc_disabled:04x}"),
                "all non-Charm/Command powers remain live",
            ));
        }

        let defense_slot = match (mp.know_how_mode, mp.deviance_mode, mp.luck_mode) {
            (KnowHowMode::Sanctuary, _, _) => DefenseSlot::Sanctuary,
            (_, DevianceMode::Sanctuary, _) => {
                deltas.push(SoloRulebookDelta::new(
                    "defense-slot",
                    "Deviance=Sanctuary",
                    "KnowHow slot holds Sanctuary",
                ));
                DefenseSlot::Sanctuary
            }
            (_, _, LuckMode::Sanctuary) => {
                deltas.push(SoloRulebookDelta::new(
                    "defense-slot",
                    "Luck=Sanctuary",
                    "KnowHow slot holds Sanctuary",
                ));
                DefenseSlot::Sanctuary
            }
            (KnowHowMode::RemoveOnly | KnowHowMode::RemoveAndDraw, _, _) => DefenseSlot::KnowHow,
        };

        let board = if mp.infinite_playmat {
            match mp.playmat_rim_mode {
                PlaymatRimMode::Full18Loops => {
                    if let Some(r) = mp.board_radius_limit
                        && r != INFINITE_PLAYMAT_RADIUS
                    {
                        deltas.push(SoloRulebookDelta::new(
                            "board-radius",
                            format!("PlaymatR{r}-Full18Loops"),
                            format!("PlaymatR{INFINITE_PLAYMAT_RADIUS}-Pm18"),
                        ));
                    }
                    BoardGeometry::PlaymatR3Pm18
                }
                PlaymatRimMode::Half9Loops => {
                    if let Some(r) = mp.board_radius_limit
                        && r != INFINITE_PLAYMAT_RADIUS
                    {
                        deltas.push(SoloRulebookDelta::new(
                            "board-radius",
                            format!("PlaymatR{r}-Half9Loops"),
                            format!("PlaymatR{INFINITE_PLAYMAT_RADIUS}-Pm9"),
                        ));
                    }
                    BoardGeometry::PlaymatR3Pm9
                }
                PlaymatRimMode::SixLoops => {
                    deltas.push(SoloRulebookDelta::new(
                        "board",
                        "Playmat-SixLoops",
                        "PlaymatR3Pm9",
                    ));
                    BoardGeometry::PlaymatR3Pm9
                }
            }
        } else {
            match mp.board_radius_limit {
                None => BoardGeometry::OpenTable,
                Some(2) => BoardGeometry::ArenaR2,
                Some(other) => {
                    deltas.push(SoloRulebookDelta::new(
                        "board",
                        format!("OpenRadius({other})"),
                        "OpenTable",
                    ));
                    BoardGeometry::OpenTable
                }
            }
        };

        let luck_mode = match mp.luck_mode {
            LuckMode::DiscardAndDraw => SoloLuckMode::DiscardAndDraw,
            LuckMode::Draw2Keep3 => SoloLuckMode::Draw2Keep3ReturnBottom,
            LuckMode::TopDeckPower => SoloLuckMode::TopDeckPower,
            LuckMode::Draw3Keep3 => {
                deltas.push(SoloRulebookDelta::new(
                    "luck-mode",
                    "Draw3Keep3",
                    "Draw2Keep3ReturnBottom",
                ));
                SoloLuckMode::Draw2Keep3ReturnBottom
            }
            LuckMode::Sanctuary => {
                deltas.push(SoloRulebookDelta::new(
                    "luck-mode",
                    "Sanctuary",
                    "Draw2Keep3ReturnBottom",
                ));
                SoloLuckMode::Draw2Keep3ReturnBottom
            }
        };

        deltas.push(SoloRulebookDelta::new(
            "clock",
            format!("{:?}", mp.deck_exhaustion_mode),
            format!("DeckAsClock({DEFAULT_PROJECTED_DECK_SIZE})"),
        ));

        if mp.void_behavior != VoidBehavior::OptionalSwap {
            deltas.push(SoloRulebookDelta::new(
                "void-behavior",
                format!("{:?}", mp.void_behavior),
                "OptionalSwap (Crossroads3 / deck top)",
            ));
        }
        if mp.initial_hand_size != 3 {
            deltas.push(SoloRulebookDelta::new(
                "hand-size",
                format!("{}", mp.initial_hand_size),
                "3",
            ));
        }

        SoloRulebookProjection {
            common: CommonSoloAxes {
                charm_command,
                erosion: ErosionRule::None,
                defense_slot,
                board,
                greed_chain_limit: mp.greed_chain_limit,
                luck_mode,
                restless_labyrinth: false,
                clock: ClockCoupling::DeckAsClock {
                    deck_size: DEFAULT_PROJECTED_DECK_SIZE,
                },
                turn_order: mp.turn_order_mode,
                starting_flower: true,
            },
            deltas,
        }
    }

    /// Computes the exact 1P rulebook-delta count and diff list separating a concrete `SoloConfig`
    /// from the multiplayer `RulesetConfig` (shared-axis divergences + solo mode exception rules).
    #[must_use]
    pub fn project_for_config(mp: &RulesetConfig, solo: &SoloConfig) -> SoloRulebookProjection {
        let base = Self::project_common(mp);
        let mut deltas: Vec<SoloRulebookDelta> = base
            .deltas
            .into_iter()
            .filter(|d| d.axis != "clock")
            .collect();

        if solo.common.charm_command != base.common.charm_command {
            deltas.push(SoloRulebookDelta::new(
                "charm-command",
                format!("{:?}", base.common.charm_command),
                format!("{:?}", solo.common.charm_command),
            ));
        }
        if solo.common.erosion != ErosionRule::None {
            deltas.push(SoloRulebookDelta::new(
                "erosion",
                "None",
                format!("{:?}", solo.common.erosion),
            ));
        }
        if solo.common.defense_slot != base.common.defense_slot {
            deltas.push(SoloRulebookDelta::new(
                "defense-slot",
                format!("{:?}", base.common.defense_slot),
                format!("{:?}", solo.common.defense_slot),
            ));
        }
        if solo.common.board != base.common.board {
            deltas.push(SoloRulebookDelta::new(
                "board",
                format!("{:?}", base.common.board),
                format!("{:?}", solo.common.board),
            ));
        }
        if solo.common.greed_chain_limit != base.common.greed_chain_limit {
            deltas.push(SoloRulebookDelta::new(
                "greed-chain-limit",
                format!("{:?}", base.common.greed_chain_limit),
                format!("{:?}", solo.common.greed_chain_limit),
            ));
        }
        if solo.common.luck_mode != base.common.luck_mode {
            deltas.push(SoloRulebookDelta::new(
                "luck-mode",
                format!("{:?}", base.common.luck_mode),
                format!("{:?}", solo.common.luck_mode),
            ));
        }
        if solo.common.restless_labyrinth {
            deltas.push(SoloRulebookDelta::new(
                "restless-labyrinth",
                "off",
                "penalty on 2 consecutive pure-rotary stalls",
            ));
        }
        deltas.push(SoloRulebookDelta::new(
            "clock",
            format!("{:?}", mp.deck_exhaustion_mode),
            format!("{:?}", solo.common.clock),
        ));
        if solo.common.turn_order != base.common.turn_order {
            deltas.push(SoloRulebookDelta::new(
                "turn-order",
                format!("{:?}", base.common.turn_order),
                format!("{:?}", solo.common.turn_order),
            ));
        }
        if !solo.common.starting_flower {
            deltas.push(SoloRulebookDelta::new(
                "starting-flower",
                "7-card flower",
                "3-card line",
            ));
        }

        append_archetype_deltas(&solo.archetype, &mut deltas);

        SoloRulebookProjection {
            common: solo.common.clone(),
            deltas,
        }
    }

    /// Applies the shared multiplayer axes (`board`, `turn_order`, `luck_mode`, `greed_chain_limit`,
    /// `defense_slot`, and compatible `charm_command`) onto a `SoloConfig` template and validates it.
    pub fn apply_mp_common(
        mp: &RulesetConfig,
        template: &SoloConfig,
    ) -> Result<SoloConfig, SoloError> {
        let projected = Self::project_common(mp);
        let mut adapted = template.clone();
        adapted.common.board = projected.common.board;
        adapted.common.turn_order = projected.common.turn_order;
        adapted.common.luck_mode = projected.common.luck_mode;
        adapted.common.greed_chain_limit = projected.common.greed_chain_limit;
        adapted.common.defense_slot = projected.common.defense_slot;
        adapted.common.charm_command = if projected.common.charm_command
            == CharmCommandTreatment::VerbatimPawn
            && !adapted.archetype.supports_verbatim_pawn()
        {
            CharmCommandTreatment::ModeVerb
        } else {
            projected.common.charm_command
        };
        adapted.validate()?;
        Ok(adapted)
    }

    /// Builds a multiplayer `RulesetConfig` carrying the shared axes of `solo` so `SoloSession`
    /// can emit a faithful `lablife_core::GameReplay<SoloAction>` ruleset envelope.
    #[must_use]
    pub fn to_mp_ruleset_hint(solo: &SoloConfig) -> RulesetConfig {
        let mut mp = RulesetConfig::canonical();
        match solo.common.board {
            BoardGeometry::OpenTable => {
                mp.infinite_playmat = false;
                mp.board_radius_limit = None;
            }
            BoardGeometry::ArenaR2 => {
                mp.infinite_playmat = false;
                mp.board_radius_limit = Some(2);
            }
            BoardGeometry::PlaymatR3Pm9 => {
                mp.infinite_playmat = true;
                mp.playmat_rim_mode = PlaymatRimMode::Half9Loops;
                mp.board_radius_limit = Some(INFINITE_PLAYMAT_RADIUS);
            }
            BoardGeometry::PlaymatR3Pm18 => {
                mp.infinite_playmat = true;
                mp.playmat_rim_mode = PlaymatRimMode::Full18Loops;
                mp.board_radius_limit = Some(INFINITE_PLAYMAT_RADIUS);
            }
        }
        mp.turn_order_mode = solo.common.turn_order;
        mp.greed_chain_limit = solo.common.greed_chain_limit.filter(|&g| g > 0);
        mp.know_how_mode = match solo.common.defense_slot {
            DefenseSlot::Sanctuary => KnowHowMode::Sanctuary,
            DefenseSlot::KnowHow => KnowHowMode::RemoveOnly,
        };
        mp.luck_mode = match solo.common.luck_mode {
            SoloLuckMode::Draw2Keep3ReturnBottom => LuckMode::Draw2Keep3,
            SoloLuckMode::TopDeckPower => LuckMode::TopDeckPower,
            SoloLuckMode::DiscardAndDraw => LuckMode::DiscardAndDraw,
        };
        mp.initial_hand_size = 3;
        mp.deck_exhaustion_mode = DeckExhaustionMode::NoReshuffleDraw;
        mp.void_behavior = VoidBehavior::OptionalSwap;
        if matches!(
            solo.common.charm_command,
            CharmCommandTreatment::DeadCharmCommand | CharmCommandTreatment::StripDeck91
        ) {
            mp.disabled_powers_mask |= Power::Charm.bit() | Power::Command.bit();
        }
        mp
    }
}

fn append_archetype_deltas(archetype: &SoloArchetypeConfig, deltas: &mut Vec<SoloRulebookDelta>) {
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
            if *collision_rule != TwinCollisionRule::LoseLife {
                deltas.push(SoloRulebookDelta::new(
                    "twin-collision",
                    "none",
                    format!("{collision_rule:?}"),
                ));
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
