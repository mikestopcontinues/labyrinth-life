use super::archetype::append_archetype_deltas;
use crate::config::{
    BoardGeometry, CharmCommandTreatment, ClockCoupling, CommonSoloAxes, DefenseSlot, ErosionRule,
    SoloArchetypeConfig, SoloConfig, SoloLuckMode, SoloTurnOrderMode,
};
use crate::error::SoloError;
use crate::modes::SoloMode;
use lablife_rules::hex::INFINITE_PLAYMAT_RADIUS;
use lablife_rules::types::{
    ChaptersMode, CommandMode, CreativityMode, DeckExhaustionMode, DevianceMode, FaithMode,
    FreshHexMode, GoalSwapMode, HazardMoveMode, KnowHowMode, LuckMode, MarketMode, PlaymatRimMode,
    Power, RulesetConfig, SanctuaryMode, SideHustleMode, TurnOrderMode, VoidBehavior,
};

const fn from_mp_turn_order(mode: TurnOrderMode) -> SoloTurnOrderMode {
    match mode {
        TurnOrderMode::MoveThenPlay => SoloTurnOrderMode::MoveThenPlay,
        TurnOrderMode::PlayThenMove => SoloTurnOrderMode::PlayThenMove,
        TurnOrderMode::ChoicePerTurn => SoloTurnOrderMode::ChoicePerTurn,
    }
}

const fn to_mp_turn_order(mode: SoloTurnOrderMode) -> TurnOrderMode {
    match mode {
        SoloTurnOrderMode::MoveThenPlay => TurnOrderMode::MoveThenPlay,
        SoloTurnOrderMode::PlayThenMove => TurnOrderMode::PlayThenMove,
        SoloTurnOrderMode::ChoicePerTurn => TurnOrderMode::ChoicePerTurn,
    }
}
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
    pub(super) fn new(
        axis: &str,
        mp_rule: impl Into<String>,
        solo_rule: impl Into<String>,
    ) -> Self {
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
/// deduplicated list of 1P rulebook exception deltas on top of the MP rulebook.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoloRulebookProjection {
    pub common: CommonSoloAxes,
    pub deltas: Vec<SoloRulebookDelta>,
}

impl SoloRulebookProjection {
    #[inline]
    #[must_use]
    pub fn delta_count(&self) -> usize {
        self.deltas.len()
    }

    #[inline]
    #[must_use]
    pub fn has_delta(&self, axis: &str) -> bool {
        self.deltas.iter().any(|d| d.axis == axis)
    }
}

/// Deep adapter translating multiplayer `RulesetConfig` axes onto solo `CommonSoloAxes` and
/// auditing the exact deduplicated 1P rulebook exception-delta surface against any `SoloConfig`.
pub struct RulesetToSoloAdapter;

impl RulesetToSoloAdapter {
    /// Projects a multiplayer `RulesetConfig` into `CommonSoloAxes` and emits one deduplicated
    /// delta per diverging shared or hardcoded solo rulebook axis.
    #[must_use]
    pub fn project_common(mp: &RulesetConfig) -> SoloRulebookProjection {
        let projected = derive_common_axes(mp);
        let mut deltas = Vec::new();
        collect_common_deltas(mp, &projected, &projected, None, &mut deltas);
        SoloRulebookProjection {
            common: projected,
            deltas,
        }
    }

    /// Computes the exact deduplicated 1P rulebook-delta count and diff list separating a concrete
    /// `SoloConfig` from the multiplayer `RulesetConfig` directly from `(mp, solo)`.
    #[must_use]
    pub fn project_for_config(mp: &RulesetConfig, solo: &SoloConfig) -> SoloRulebookProjection {
        let projected = derive_common_axes(mp);
        let mode = SoloMode::from_config(&solo.archetype);
        let mut deltas = Vec::new();
        collect_common_deltas(mp, &projected, &solo.common, Some(mode), &mut deltas);
        append_archetype_deltas(&solo.archetype, &mut deltas);
        SoloRulebookProjection {
            common: solo.common.clone(),
            deltas,
        }
    }

    /// Applies shared multiplayer axes onto a `SoloConfig` template (keeping off-board
    /// `UsurpersWake` valid under `ModeVerb`) and validates the resulting config.
    pub fn apply_mp_common(
        mp: &RulesetConfig,
        template: &SoloConfig,
    ) -> Result<SoloConfig, SoloError> {
        let projected = derive_common_axes(mp);
        let mut adapted = template.clone();
        adapted.common.board = projected.board;
        adapted.common.turn_order = projected.turn_order;
        adapted.common.luck_mode = projected.luck_mode;
        adapted.common.greed_chain_limit = projected.greed_chain_limit;
        adapted.common.defense_slot = projected.defense_slot;
        adapted.common.charm_command = if projected.charm_command
            == CharmCommandTreatment::VerbatimPawn
            && !adapted.archetype.supports_verbatim_pawn()
        {
            CharmCommandTreatment::ModeVerb
        } else {
            projected.charm_command
        };
        adapted.validate()?;
        Ok(adapted)
    }

    /// Builds a multiplayer `RulesetConfig` aligned with `solo`'s shared and hardcoded rulebook
    /// behavior so `SoloReplay` carries a faithful `mp_ruleset_hint`.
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
        mp.turn_order_mode = to_mp_turn_order(solo.common.turn_order);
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
        mp.optional_power = true;
        mp.fresh_hex_mode = FreshHexMode::OncePerTurn;
        if matches!(solo.archetype, SoloArchetypeConfig::PatronTour { .. }) {
            mp.void_behavior = VoidBehavior::KeepGoal;
            mp.goal_swap_mode = GoalSwapMode::BlindTop;
        } else {
            mp.void_behavior = VoidBehavior::OptionalSwap;
            mp.goal_swap_mode = GoalSwapMode::Crossroads3;
        }
        if matches!(
            solo.common.charm_command,
            CharmCommandTreatment::DeadCharmCommand | CharmCommandTreatment::StripDeck91
        ) {
            mp.disabled_powers_mask |= Power::Charm.bit() | Power::Command.bit();
        }
        mp
    }
}

fn derive_common_axes(mp: &RulesetConfig) -> CommonSoloAxes {
    let charm_command =
        if mp.is_power_disabled(Power::Charm) && mp.is_power_disabled(Power::Command) {
            CharmCommandTreatment::DeadCharmCommand
        } else {
            CharmCommandTreatment::VerbatimPawn
        };
    let defense_slot = match (mp.know_how_mode, mp.deviance_mode, mp.luck_mode) {
        (KnowHowMode::Sanctuary, _, _)
        | (_, DevianceMode::Sanctuary, _)
        | (_, _, LuckMode::Sanctuary) => DefenseSlot::Sanctuary,
        (KnowHowMode::RemoveOnly | KnowHowMode::RemoveAndDraw, _, _) => DefenseSlot::KnowHow,
    };
    let board = if mp.infinite_playmat {
        match mp.playmat_rim_mode {
            PlaymatRimMode::Full18Loops => BoardGeometry::PlaymatR3Pm18,
            PlaymatRimMode::Half9Loops | PlaymatRimMode::SixLoops => BoardGeometry::PlaymatR3Pm9,
        }
    } else {
        match mp.board_radius_limit {
            Some(2) => BoardGeometry::ArenaR2,
            None | Some(_) => BoardGeometry::OpenTable,
        }
    };
    let luck_mode = match mp.luck_mode {
        LuckMode::DiscardAndDraw => SoloLuckMode::DiscardAndDraw,
        LuckMode::TopDeckPower => SoloLuckMode::TopDeckPower,
        LuckMode::Draw2Keep3 | LuckMode::Draw3Keep3 | LuckMode::Sanctuary => {
            SoloLuckMode::Draw2Keep3ReturnBottom
        }
    };
    CommonSoloAxes {
        charm_command,
        erosion: ErosionRule::None,
        defense_slot,
        board,
        greed_chain_limit: mp.greed_chain_limit.filter(|&g| g > 0),
        luck_mode,
        restless_labyrinth: false,
        clock: ClockCoupling::DeckAsClock {
            deck_size: DEFAULT_PROJECTED_DECK_SIZE,
        },
        turn_order: from_mp_turn_order(mp.turn_order_mode),
        starting_flower: true,
    }
}

fn collect_common_deltas(
    mp: &RulesetConfig,
    projected: &CommonSoloAxes,
    target: &CommonSoloAxes,
    mode: Option<SoloMode>,
    deltas: &mut Vec<SoloRulebookDelta>,
) {
    let partial_cc_disabled =
        mp.is_power_disabled(Power::Charm) != mp.is_power_disabled(Power::Command);
    if target.charm_command != projected.charm_command {
        deltas.push(SoloRulebookDelta::new(
            "charm-command",
            format!("{:?}", projected.charm_command),
            format!("{:?}", target.charm_command),
        ));
    } else if partial_cc_disabled {
        deltas.push(SoloRulebookDelta::new(
            "charm-command",
            format!(
                "Charm={} Command={}",
                if mp.is_power_disabled(Power::Charm) {
                    "off"
                } else {
                    "on"
                },
                if mp.is_power_disabled(Power::Command) {
                    "off"
                } else {
                    "on"
                },
            ),
            format!(
                "{:?} (shared toggle for Charm & Command)",
                target.charm_command
            ),
        ));
    }

    let non_cc_disabled = mp.disabled_powers_mask & !(Power::Charm.bit() | Power::Command.bit());
    if non_cc_disabled != 0 {
        deltas.push(SoloRulebookDelta::new(
            "disabled-powers",
            format!("mask=0x{non_cc_disabled:04x}"),
            "all non-Charm/Command powers remain live",
        ));
    }

    if target.erosion != ErosionRule::None {
        deltas.push(SoloRulebookDelta::new(
            "erosion",
            "None",
            format!("{:?}", target.erosion),
        ));
    }

    if target.defense_slot != projected.defense_slot {
        deltas.push(SoloRulebookDelta::new(
            "defense-slot",
            format!("{:?}", projected.defense_slot),
            format!("{:?}", target.defense_slot),
        ));
    } else if mp.know_how_mode != KnowHowMode::Sanctuary
        && (mp.deviance_mode == DevianceMode::Sanctuary || mp.luck_mode == LuckMode::Sanctuary)
    {
        let holder = if mp.deviance_mode == DevianceMode::Sanctuary {
            "Deviance=Sanctuary"
        } else {
            "Luck=Sanctuary"
        };
        deltas.push(SoloRulebookDelta::new(
            "defense-slot",
            holder,
            "KnowHow slot holds Sanctuary",
        ));
    }
    if mp.know_how_mode == KnowHowMode::RemoveAndDraw {
        deltas.push(SoloRulebookDelta::new(
            "know-how-mode",
            "RemoveAndDraw",
            "RemoveOnly (no draw)",
        ));
    }
    if mp.sanctuary_mode != SanctuaryMode::SelfOrPerimeter {
        deltas.push(SoloRulebookDelta::new(
            "sanctuary-mode",
            format!("{:?}", mp.sanctuary_mode),
            "SelfOrPerimeter",
        ));
    }

    let board_lossy = if mp.infinite_playmat {
        mp.playmat_rim_mode == PlaymatRimMode::SixLoops
            || mp
                .board_radius_limit
                .is_some_and(|r| r != INFINITE_PLAYMAT_RADIUS)
    } else {
        mp.board_radius_limit.is_some_and(|r| r != 2)
    };
    if target.board != projected.board {
        deltas.push(SoloRulebookDelta::new(
            "board",
            format!("{:?}", projected.board),
            format!("{:?}", target.board),
        ));
    } else if board_lossy {
        deltas.push(SoloRulebookDelta::new(
            "board",
            format!(
                "infinite={} rim={:?} radius={:?}",
                mp.infinite_playmat, mp.playmat_rim_mode, mp.board_radius_limit
            ),
            format!("{:?}", target.board),
        ));
    }

    if mp.greed_chain_limit == Some(0) || target.greed_chain_limit != projected.greed_chain_limit {
        deltas.push(SoloRulebookDelta::new(
            "greed-chain-limit",
            format!("{:?}", mp.greed_chain_limit),
            format!("{:?}", target.greed_chain_limit),
        ));
    }

    let luck_lossy = matches!(mp.luck_mode, LuckMode::Draw3Keep3 | LuckMode::Sanctuary);
    if target.luck_mode != projected.luck_mode {
        deltas.push(SoloRulebookDelta::new(
            "luck-mode",
            format!("{:?}", projected.luck_mode),
            format!("{:?}", target.luck_mode),
        ));
    } else if luck_lossy {
        deltas.push(SoloRulebookDelta::new(
            "luck-mode",
            format!("{:?}", mp.luck_mode),
            format!("{:?}", target.luck_mode),
        ));
    }
    if mp.luck_draw_count != 3 {
        deltas.push(SoloRulebookDelta::new(
            "luck-draw-count",
            format!("{}", mp.luck_draw_count),
            "3",
        ));
    }

    if target.restless_labyrinth {
        deltas.push(SoloRulebookDelta::new(
            "restless-labyrinth",
            "off",
            "penalty on 2 consecutive pure-rotary stalls",
        ));
    }
    deltas.push(SoloRulebookDelta::new(
        "clock",
        format!("{:?}", mp.deck_exhaustion_mode),
        format!("{:?}", target.clock),
    ));
    if target.turn_order != projected.turn_order {
        deltas.push(SoloRulebookDelta::new(
            "turn-order",
            format!("{:?}", projected.turn_order),
            format!("{:?}", target.turn_order),
        ));
    }
    if !target.starting_flower {
        deltas.push(SoloRulebookDelta::new(
            "starting-flower",
            "7-card flower",
            "3-card line",
        ));
    }
    if mp.initial_hand_size != 3 {
        deltas.push(SoloRulebookDelta::new(
            "hand-size",
            format!("{}", mp.initial_hand_size),
            "3",
        ));
    }

    let expected_void = if mode == Some(SoloMode::PatronTour) {
        VoidBehavior::KeepGoal
    } else {
        VoidBehavior::OptionalSwap
    };
    if mp.void_behavior != expected_void {
        deltas.push(SoloRulebookDelta::new(
            "void-behavior",
            format!("{:?}", mp.void_behavior),
            format!("{expected_void:?}"),
        ));
    }
    if mp.hazard_move_mode != HazardMoveMode::StopOnHazard {
        deltas.push(SoloRulebookDelta::new(
            "hazard-move-mode",
            format!("{:?}", mp.hazard_move_mode),
            "StopOnHazard",
        ));
    }
    if mp.dead_end_penalty != -1
        || mp.void_points != 0
        || mp.match_points != 2
        || mp.mismatch_points != -1
        || mp.allow_negative_scores
    {
        deltas.push(SoloRulebookDelta::new(
            "hazards-scoring",
            format!(
                "match={} mismatch={} dead_end={} void={} neg={}",
                mp.match_points,
                mp.mismatch_points,
                mp.dead_end_penalty,
                mp.void_points,
                mp.allow_negative_scores
            ),
            "mode-defined solo scoring & hazard penalties",
        ));
    }
    if !mp.optional_power {
        deltas.push(SoloRulebookDelta::new(
            "optional-power",
            "false (must activate live power)",
            "true (always may DeclinePower)",
        ));
    }
    if mp.fresh_hex_mode != FreshHexMode::OncePerTurn {
        deltas.push(SoloRulebookDelta::new(
            "fresh-hex-mode",
            format!("{:?}", mp.fresh_hex_mode),
            "OncePerTurn",
        ));
    }
    if mode != Some(SoloMode::PatronTour) && mp.goal_swap_mode != GoalSwapMode::Crossroads3 {
        deltas.push(SoloRulebookDelta::new(
            "goal-swap-mode",
            format!("{:?}", mp.goal_swap_mode),
            "Crossroads3",
        ));
    }
    if mp.greed_reinvention {
        deltas.push(SoloRulebookDelta::new(
            "greed-reinvention",
            "true",
            "false (no Goal reinvention on Greed)",
        ));
    }
    if mp.command_mode != CommandMode::Canonical {
        deltas.push(SoloRulebookDelta::new(
            "command-mode",
            format!("{:?}", mp.command_mode),
            "Canonical",
        ));
    }
    if mp.command_steps != 5 {
        deltas.push(SoloRulebookDelta::new(
            "command-steps",
            format!("{}", mp.command_steps),
            "5",
        ));
    }
    append_unsupported_mp_variants(mp, deltas);
}

fn append_unsupported_mp_variants(mp: &RulesetConfig, deltas: &mut Vec<SoloRulebookDelta>) {
    if mp.chapters_mode != ChaptersMode::Off {
        deltas.push(SoloRulebookDelta::new(
            "chapters-mode",
            format!("{:?}", mp.chapters_mode),
            "Off",
        ));
    }
    if mp.side_hustle_mode != SideHustleMode::Off {
        deltas.push(SoloRulebookDelta::new(
            "side-hustle-mode",
            format!("{:?}", mp.side_hustle_mode),
            "Off",
        ));
    }
    if mp.last_lap_finale {
        deltas.push(SoloRulebookDelta::new("last-lap-finale", "true", "false"));
    }
    if mp.mid_stride_play {
        deltas.push(SoloRulebookDelta::new("mid-stride-play", "true", "false"));
    }
    if mp.market_mode != MarketMode::BlindDeck {
        deltas.push(SoloRulebookDelta::new(
            "market-mode",
            format!("{:?}", mp.market_mode),
            "BlindDeck",
        ));
    }
    if mp.creativity_mode != CreativityMode::BoardOnly {
        deltas.push(SoloRulebookDelta::new(
            "creativity-mode",
            format!("{:?}", mp.creativity_mode),
            "BoardOnly",
        ));
    }
    if mp.faith_mode != FaithMode::OwnGoalOnly {
        deltas.push(SoloRulebookDelta::new(
            "faith-mode",
            format!("{:?}", mp.faith_mode),
            "OwnGoalOnly",
        ));
    }
}
