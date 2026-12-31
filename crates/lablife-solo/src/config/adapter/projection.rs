use super::archetype::append_archetype_deltas;
use crate::config::{
    BoardGeometry, CharmCommandTreatment, ClockCoupling, CommonSoloAxes, DefenseSlot, ErosionRule,
    SoloArchetypeConfig, SoloConfig, SoloLuckMode, SoloTurnOrderMode,
};
use crate::error::SoloError;
use crate::modes::SoloMode;
use lablife_core::{
    BoardTopology, ChaptersMode, CharmMode, CommandMode, DefenseSlot as MpDefenseSlot,
    FreshHexMode, GoalSwapMode, HazardMoveMode, INITIAL_HAND_SIZE, LuckMode, PhilosophyMode,
    RulesetSpec, SanctuaryScope, SideHustleMode, StealthMode,
};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Default deck clock used when projecting a multiplayer `RulesetSpec` onto solo `CommonSoloAxes`.
const DEFAULT_PROJECTED_DECK_SIZE: u8 = 36;

/// Single human-readable exception rule separating a 1P solo mode from a 2P–6P `RulesetSpec`.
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

/// Result of projecting a multiplayer `RulesetSpec` onto `CommonSoloAxes`, paired with the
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

/// Deep adapter translating multiplayer `RulesetSpec` v4 axes onto solo `CommonSoloAxes` and
/// auditing the exact deduplicated 1P rulebook exception-delta surface against any `SoloConfig`.
pub struct RulesetToSoloAdapter;

impl RulesetToSoloAdapter {
    /// Projects a multiplayer `RulesetSpec` into `CommonSoloAxes` and emits one deduplicated
    /// delta per diverging shared or baked-in rulebook axis.
    #[must_use]
    pub fn project_common(mp: &RulesetSpec) -> SoloRulebookProjection {
        let projected = derive_common_axes(mp);
        let mut deltas = Vec::new();
        collect_common_deltas(mp, &projected, &projected, None, &mut deltas);
        SoloRulebookProjection {
            common: projected,
            deltas,
        }
    }

    /// Computes the exact deduplicated 1P rulebook-delta count and diff list separating a concrete
    /// `SoloConfig` from the multiplayer `RulesetSpec` directly from `(mp, solo)`.
    #[must_use]
    pub fn project_for_config(mp: &RulesetSpec, solo: &SoloConfig) -> SoloRulebookProjection {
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
        mp: &RulesetSpec,
        template: &SoloConfig,
    ) -> Result<SoloConfig, SoloError> {
        let projected = derive_common_axes(mp);
        let mut adapted = template.clone();
        adapted.common.board = projected.board;
        adapted.common.turn_order = projected.turn_order;
        adapted.common.luck_mode = projected.luck_mode;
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

    /// Builds a multiplayer `RulesetSpec` aligned with `solo`'s shared and hardcoded rulebook
    /// behavior so `SoloReplay` carries a faithful `mp_ruleset_hint`.
    #[must_use]
    pub fn to_mp_ruleset_hint(solo: &SoloConfig) -> RulesetSpec {
        let board = match solo.common.board {
            BoardGeometry::PlaymatR3Pm18 => BoardTopology::Playmat18,
            BoardGeometry::OpenTable | BoardGeometry::ArenaR2 | BoardGeometry::PlaymatR3Pm9 => {
                BoardTopology::Open
            }
        };
        let luck = match solo.common.luck_mode {
            SoloLuckMode::DiscardAndDraw => LuckMode::ReplaceHand,
            SoloLuckMode::Draw2Keep3ReturnBottom | SoloLuckMode::TopDeckPower => {
                LuckMode::Draw2Keep3
            }
        };
        let defense = match solo.common.defense_slot {
            DefenseSlot::Sanctuary => MpDefenseSlot::KnowHow {
                sanctuary: SanctuaryScope::SelfOrPerimeter,
                luck,
                philosophy: PhilosophyMode::DiscardBlindTop,
            },
            DefenseSlot::KnowHow => MpDefenseSlot::None {
                luck,
                philosophy: PhilosophyMode::DiscardBlindTop,
            },
        };
        let goal_swap = if matches!(solo.archetype, SoloArchetypeConfig::PatronTour { .. }) {
            GoalSwapMode::BlindTop
        } else {
            GoalSwapMode::Draw2Pick1
        };
        RulesetSpec {
            board,
            hazard_move: HazardMoveMode::Stop,
            fresh_hex: FreshHexMode::OncePerTurn,
            goal_swap,
            defense,
            command: CommandMode::Canon5,
            stealth: StealthMode::WhiteOnly,
            charm: CharmMode::FlipOnly,
            chapters: ChaptersMode::Off,
            side_hustle: SideHustleMode::Off,
            greed_reinvention: false,
        }
    }
}

fn derive_common_axes(mp: &RulesetSpec) -> CommonSoloAxes {
    let defense_slot = match mp.defense {
        MpDefenseSlot::None { .. } => DefenseSlot::KnowHow,
        MpDefenseSlot::KnowHow { .. }
        | MpDefenseSlot::Luck { .. }
        | MpDefenseSlot::Philosophy { .. } => DefenseSlot::Sanctuary,
    };
    let board = match mp.board {
        BoardTopology::Open => BoardGeometry::OpenTable,
        BoardTopology::Playmat18 => BoardGeometry::PlaymatR3Pm18,
    };
    let luck_mode = match mp.luck_mode() {
        Some(LuckMode::ReplaceHand) => SoloLuckMode::DiscardAndDraw,
        Some(LuckMode::Draw2Keep3 | LuckMode::Draw3Keep3) | None => {
            SoloLuckMode::Draw2Keep3ReturnBottom
        }
    };
    CommonSoloAxes {
        charm_command: CharmCommandTreatment::VerbatimPawn,
        erosion: ErosionRule::None,
        defense_slot,
        board,
        greed_chain_limit: None,
        luck_mode,
        restless_labyrinth: false,
        clock: ClockCoupling::DeckAsClock {
            deck_size: DEFAULT_PROJECTED_DECK_SIZE,
        },
        turn_order: SoloTurnOrderMode::ChoicePerTurn,
        starting_flower: true,
    }
}

fn collect_common_deltas(
    mp: &RulesetSpec,
    projected: &CommonSoloAxes,
    target: &CommonSoloAxes,
    mode: Option<SoloMode>,
    deltas: &mut Vec<SoloRulebookDelta>,
) {
    if target.charm_command != projected.charm_command {
        deltas.push(SoloRulebookDelta::new(
            "charm-command",
            format!("{:?}", projected.charm_command),
            format!("{:?}", target.charm_command),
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
    } else if matches!(
        mp.defense,
        MpDefenseSlot::Luck { .. } | MpDefenseSlot::Philosophy { .. }
    ) {
        deltas.push(SoloRulebookDelta::new(
            "defense-slot",
            format!("{} holds Sanctuary", mp.sanctuary_slot()),
            "KnowHow slot holds Sanctuary",
        ));
    }

    if let Some(scope) = mp.sanctuary_scope()
        && scope != SanctuaryScope::SelfOrPerimeter
    {
        deltas.push(SoloRulebookDelta::new(
            "sanctuary-mode",
            format!("{scope:?}"),
            "SelfOrPerimeter",
        ));
    }

    if let Some(phil) = mp.philosophy_mode()
        && phil != PhilosophyMode::DiscardBlindTop
    {
        deltas.push(SoloRulebookDelta::new(
            "philosophy-mode",
            format!("{phil:?}"),
            "DiscardBlindTop",
        ));
    }

    if target.board != projected.board {
        deltas.push(SoloRulebookDelta::new(
            "board",
            format!("{:?}", projected.board),
            format!("{:?}", target.board),
        ));
    }

    let luck_lossy = matches!(mp.luck_mode(), None | Some(LuckMode::Draw3Keep3));
    if target.luck_mode != projected.luck_mode {
        deltas.push(SoloRulebookDelta::new(
            "luck-mode",
            format!("{:?}", projected.luck_mode),
            format!("{:?}", target.luck_mode),
        ));
    } else if luck_lossy {
        deltas.push(SoloRulebookDelta::new(
            "luck-mode",
            mp.defense.luck_axis_str(),
            format!("{:?}", target.luck_mode),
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
        "reshuffle-sudden-death",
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
    if INITIAL_HAND_SIZE != 3 {
        deltas.push(SoloRulebookDelta::new(
            "hand-size",
            format!("{INITIAL_HAND_SIZE}"),
            "3",
        ));
    }

    if mode == Some(SoloMode::PatronTour) {
        deltas.push(SoloRulebookDelta::new(
            "void-behavior",
            "OptionalSwap",
            "KeepGoal",
        ));
    }
    if mp.hazard_move != HazardMoveMode::Stop {
        deltas.push(SoloRulebookDelta::new(
            "hazard-move-mode",
            format!("{:?}", mp.hazard_move),
            "Stop",
        ));
    }
    if mp.fresh_hex != FreshHexMode::OncePerTurn {
        deltas.push(SoloRulebookDelta::new(
            "fresh-hex-mode",
            format!("{:?}", mp.fresh_hex),
            "OncePerTurn",
        ));
    }
    if mode != Some(SoloMode::PatronTour) && mp.goal_swap != GoalSwapMode::Draw2Pick1 {
        deltas.push(SoloRulebookDelta::new(
            "goal-swap-mode",
            format!("{:?}", mp.goal_swap),
            "Draw2Pick1",
        ));
    }
    if mp.greed_reinvention {
        deltas.push(SoloRulebookDelta::new(
            "greed-reinvention",
            "true",
            "false (no Goal reinvention on Greed)",
        ));
    }
    if mp.command != CommandMode::Canon5 {
        deltas.push(SoloRulebookDelta::new(
            "command-mode",
            format!("{:?}", mp.command),
            "Canon5",
        ));
    }
    if mp.stealth != StealthMode::WhiteOnly {
        deltas.push(SoloRulebookDelta::new(
            "stealth-mode",
            format!("{:?}", mp.stealth),
            "WhiteOnly",
        ));
    }
    if mp.charm != CharmMode::FlipOnly {
        deltas.push(SoloRulebookDelta::new(
            "charm-mode",
            format!("{:?}", mp.charm),
            "FlipOnly",
        ));
    }
    if mp.chapters != ChaptersMode::Off {
        deltas.push(SoloRulebookDelta::new(
            "chapters-mode",
            format!("{:?}", mp.chapters),
            "Off",
        ));
    }
    if mp.side_hustle != SideHustleMode::Off {
        deltas.push(SoloRulebookDelta::new(
            "side-hustle-mode",
            format!("{:?}", mp.side_hustle),
            "Off",
        ));
    }
}
