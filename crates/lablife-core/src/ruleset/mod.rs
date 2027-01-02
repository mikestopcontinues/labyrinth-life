mod catalog;
mod parse;

pub use catalog::{
    RulesetFieldCatalog, RulesetFieldControl, RulesetFieldSpec, RulesetSelectOptionSpec,
    canonical_ruleset_field_catalog,
};

use crate::axes::{AxisApplyError, AxisAssignment, AxisId};
use crate::id::{INFINITE_PLAYMAT_RADIUS, SpecHash};
use crate::rng::fnv1a_64_bytes;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Monotonic schema version stamped into `GameReplay` and `RulesetSpec` (`v13` algebraic cutover).
pub const RULESET_SCHEMA_VERSION: u32 = 4;

/// Canonical movement budget (5 steps for normal movement and Gusto).
pub const STEPS_PER_MOVE: u8 = 5;

/// Canonical opening hand size.
pub const INITIAL_HAND_SIZE: u8 = 5;

/// Canonical scoring & hazard constants (locked to `physical-only`: `0 / -1 / -1`, match `+3`).
pub const MATCH_POINTS: i16 = 3;
pub const MISMATCH_POINTS: i16 = 0;
pub const DEAD_END_PENALTY: i16 = -1;
pub const VOID_PENALTY: i16 = -1;
pub const ALLOW_NEGATIVE_SCORES: bool = false;

/// Typed errors when constructing a `RulesetSpec` from a flat 14-axis assignment.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum RulesetError {
    #[error("illegal ruleset: sanctuary_slot={0} requires a non-none sanctuary_mode")]
    MissingSanctuaryScope(&'static str),

    #[error("illegal ruleset: sanctuary_slot=none requires sanctuary_mode=none, got '{0}'")]
    UnexpectedSanctuaryScope(String),

    #[error("illegal ruleset: luck={luck} conflicts with sanctuary_slot={slot}")]
    LuckSanctuaryConflict { slot: &'static str, luck: String },

    #[error("illegal ruleset: philosophy_mode={philosophy} conflicts with sanctuary_slot={slot}")]
    PhilosophySanctuaryConflict {
        slot: &'static str,
        philosophy: String,
    },

    #[error("illegal ruleset: {0}")]
    Axis(#[from] AxisApplyError),
}

/// Active-player turn-order choice made at the start of every turn (`turn_order=choice` baked in).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum TurnOrderChoice {
    MoveFirst,
    PlayFirst,
}

/// Open tabletop vs. bounded 37-hex Playmat with 18 full perimeter U-turn loops.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum BoardTopology {
    #[default]
    Open,
    #[serde(rename = "pm18")]
    Playmat18,
}

impl BoardTopology {
    #[must_use]
    pub const fn as_axis_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Playmat18 => "pm18",
        }
    }

    #[must_use]
    pub const fn playmat_radius(self) -> Option<i16> {
        match self {
            Self::Open => None,
            Self::Playmat18 => Some(INFINITE_PLAYMAT_RADIUS),
        }
    }
}

/// Movement behavior upon hitting a dead-end wall or void boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum HazardMoveMode {
    #[default]
    Stop,
    Ricochet,
}

impl HazardMoveMode {
    #[must_use]
    pub const fn as_axis_str(self) -> &'static str {
        match self {
            Self::Stop => "stop",
            Self::Ricochet => "ricochet",
        }
    }
}

/// Fresh-hex exploration bonus rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum FreshHexMode {
    #[default]
    Off,
    OncePerTurn,
}

impl FreshHexMode {
    #[must_use]
    pub const fn as_axis_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::OncePerTurn => "once-per-turn",
        }
    }
}

/// Void goal-swap draw policy (unchosen card on `Draw2Pick1` goes straight to discard).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum GoalSwapMode {
    BlindTop,
    #[default]
    #[serde(rename = "draw2-pick1")]
    Draw2Pick1,
    #[serde(rename = "draw1-pick-hand")]
    Draw1PickHand,
    KeepGoalHand,
}

impl GoalSwapMode {
    #[must_use]
    pub const fn as_axis_str(self) -> &'static str {
        match self {
            Self::BlindTop => "blind-top",
            Self::Draw2Pick1 => "draw2-pick1",
            Self::Draw1PickHand => "draw1-pick-hand",
            Self::KeepGoalHand => "keep-goal-hand",
        }
    }
}

/// Active Sanctuary protection scope (`Self` vs `Perimeter` vs single placed `Card`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum SanctuaryScope {
    #[default]
    #[serde(rename = "self-or-perim")]
    SelfOrPerimeter,
    #[serde(rename = "self-and-perim")]
    SelfAndPerimeter,
    CardOnly,
    SelfOrCard,
    SelfAndCard,
}

impl SanctuaryScope {
    #[must_use]
    pub const fn as_axis_str(self) -> &'static str {
        match self {
            Self::SelfOrPerimeter => "self-or-perim",
            Self::SelfAndPerimeter => "self-and-perim",
            Self::CardOnly => "card-only",
            Self::SelfOrCard => "self-or-card",
            Self::SelfAndCard => "self-and-card",
        }
    }
}

/// Non-Sanctuary Luck power variant (`Sanctuary` lives exclusively on `DefenseSlot::Luck`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum LuckMode {
    #[default]
    #[serde(rename = "draw3-keep3")]
    Draw3Keep3,
    #[serde(rename = "draw2-keep3")]
    Draw2Keep3,
    ReplaceHand,
}

impl LuckMode {
    #[must_use]
    pub const fn as_axis_str(self) -> &'static str {
        match self {
            Self::Draw3Keep3 => "draw3-keep3",
            Self::Draw2Keep3 => "draw2-keep3",
            Self::ReplaceHand => "replace-hand",
        }
    }
}

/// Non-Sanctuary Philosophy goal-swap power variant (decoupled from Void goal swap; unchosen card
/// on `DiscardDraw2Pick1` goes straight to discard).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum PhilosophyMode {
    #[default]
    DiscardBlindTop,
    #[serde(rename = "discard-draw2-pick1")]
    DiscardDraw2Pick1,
    #[serde(rename = "discard-draw1-hand")]
    DiscardDraw1Hand,
    KeepGoalHand,
}

impl PhilosophyMode {
    #[must_use]
    pub const fn as_axis_str(self) -> &'static str {
        match self {
            Self::DiscardBlindTop => "discard-blind-top",
            Self::DiscardDraw2Pick1 => "discard-draw2-pick1",
            Self::DiscardDraw1Hand => "discard-draw1-hand",
            Self::KeepGoalHand => "keep-goal-hand",
        }
    }
}

/// At most one power slot may hold Sanctuary — makes dual-Sanctuary, missing scopes, and
/// mismatched Luck/Philosophy variants unrepresentable by construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "slot", rename_all = "kebab-case")]
#[cfg_attr(not(feature = "ts"), serde(deny_unknown_fields))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum DefenseSlot {
    None {
        luck: LuckMode,
        philosophy: PhilosophyMode,
    },
    KnowHow {
        sanctuary: SanctuaryScope,
        luck: LuckMode,
        philosophy: PhilosophyMode,
    },
    Luck {
        sanctuary: SanctuaryScope,
        philosophy: PhilosophyMode,
    },
    Philosophy {
        sanctuary: SanctuaryScope,
        luck: LuckMode,
    },
}

impl Default for DefenseSlot {
    fn default() -> Self {
        Self::KnowHow {
            sanctuary: SanctuaryScope::SelfOrPerimeter,
            luck: LuckMode::Draw3Keep3,
            philosophy: PhilosophyMode::DiscardBlindTop,
        }
    }
}

impl DefenseSlot {
    #[must_use]
    pub const fn slot_key(self) -> &'static str {
        match self {
            Self::None { .. } => "none",
            Self::KnowHow { .. } => "know-how",
            Self::Luck { .. } => "luck",
            Self::Philosophy { .. } => "philosophy",
        }
    }

    #[must_use]
    pub const fn sanctuary_scope(self) -> Option<SanctuaryScope> {
        match self {
            Self::None { .. } => None,
            Self::KnowHow { sanctuary, .. }
            | Self::Luck { sanctuary, .. }
            | Self::Philosophy { sanctuary, .. } => Some(sanctuary),
        }
    }

    #[must_use]
    pub const fn luck_mode(self) -> Option<LuckMode> {
        match self {
            Self::Luck { .. } => None,
            Self::None { luck, .. }
            | Self::KnowHow { luck, .. }
            | Self::Philosophy { luck, .. } => Some(luck),
        }
    }

    #[must_use]
    pub const fn philosophy_mode(self) -> Option<PhilosophyMode> {
        match self {
            Self::Philosophy { .. } => None,
            Self::None { philosophy, .. }
            | Self::KnowHow { philosophy, .. }
            | Self::Luck { philosophy, .. } => Some(philosophy),
        }
    }

    #[must_use]
    pub const fn sanctuary_axis_str(self) -> &'static str {
        match self.sanctuary_scope() {
            Some(scope) => scope.as_axis_str(),
            None => "none",
        }
    }

    #[must_use]
    pub const fn luck_axis_str(self) -> &'static str {
        match self.luck_mode() {
            Some(luck) => luck.as_axis_str(),
            None => "sanctuary",
        }
    }

    #[must_use]
    pub const fn philosophy_axis_str(self) -> &'static str {
        match self.philosophy_mode() {
            Some(phil) => phil.as_axis_str(),
            None => "sanctuary",
        }
    }
}

/// Command power step budget and hijack scoring rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum CommandMode {
    Canon5,
    Canon3,
    #[default]
    Hijack3,
}

impl CommandMode {
    #[must_use]
    pub const fn steps(self) -> u8 {
        match self {
            Self::Canon5 => 5,
            Self::Canon3 | Self::Hijack3 => 3,
        }
    }

    #[must_use]
    pub const fn as_axis_str(self) -> &'static str {
        match self {
            Self::Canon5 => "canon5",
            Self::Canon3 => "canon3",
            Self::Hijack3 => "hijack3",
        }
    }
}

/// Stealth movement shortcut / teleport scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum StealthMode {
    #[default]
    WhiteOnly,
    WhiteOrSameCard,
    SameCardOnly,
    LocalTeleport,
}

impl StealthMode {
    #[must_use]
    pub const fn as_axis_str(self) -> &'static str {
        match self {
            Self::WhiteOnly => "white-only",
            Self::WhiteOrSameCard => "white-or-same-card",
            Self::SameCardOnly => "same-card-only",
            Self::LocalTeleport => "local-teleport",
        }
    }
}

/// Charm opponent-interaction variant (`PeekAndSwap` replaces explorer flip).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum CharmMode {
    #[default]
    FlipOnly,
    PeekAndSwap,
    FlipAndPeek,
}

impl CharmMode {
    #[must_use]
    pub const fn as_axis_str(self) -> &'static str {
        match self {
            Self::FlipOnly => "flip-only",
            Self::PeekAndSwap => "peek-and-swap",
            Self::FlipAndPeek => "flip-and-peek",
        }
    }
}

/// Proportional milestone Goal pivot(s) (`50%`, `66%`, or `33%+66%` of target, one-way ratchet).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum ChaptersMode {
    #[default]
    Off,
    #[serde(rename = "midlife-50")]
    Midlife50,
    #[serde(rename = "late-twist-66")]
    LateTwist66,
    #[serde(rename = "three-act-33-66")]
    ThreeAct3366,
}

impl ChaptersMode {
    #[must_use]
    pub const fn as_axis_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Midlife50 => "midlife-50",
            Self::LateTwist66 => "late-twist-66",
            Self::ThreeAct3366 => "three-act-33-66",
        }
    }

    /// Returns ascending milestone thresholds (`< target_points`) and their count (`0`, `1`, or `2`).
    #[must_use]
    pub const fn thresholds(self, target_points: i16) -> ([i16; 2], u8) {
        if target_points <= 2 {
            return ([0, 0], 0);
        }
        match self {
            Self::Off => ([0, 0], 0),
            Self::Midlife50 => {
                let t = (target_points + 1) / 2;
                if t > 0 && t < target_points {
                    ([t, 0], 1)
                } else {
                    ([0, 0], 0)
                }
            }
            Self::LateTwist66 => {
                let t = (target_points * 2 + 1) / 3;
                if t > 0 && t < target_points {
                    ([t, 0], 1)
                } else {
                    ([0, 0], 0)
                }
            }
            Self::ThreeAct3366 => {
                let t1 = (target_points + 1) / 3;
                let t2 = (target_points * 2 + 1) / 3;
                if t1 > 0 && t2 > t1 && t2 < target_points {
                    ([t1, t2], 2)
                } else if t1 > 0 && t1 < target_points {
                    ([t1, 0], 1)
                } else {
                    ([0, 0], 0)
                }
            }
        }
    }
}

/// Single-power Side Hustle granting the played card's other power as a free follow-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum SideHustleMode {
    #[default]
    Off,
    LuckOnly,
    KnowHowOnly,
    GreedOnly,
}

impl SideHustleMode {
    #[must_use]
    pub const fn as_axis_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::LuckOnly => "luck-only",
            Self::KnowHowOnly => "know-how-only",
            Self::GreedOnly => "greed-only",
        }
    }
}

/// Single canonical algebraic multiplayer ruleset specification (`RULESET_SCHEMA_VERSION = 4`).
///
/// Replaces the former flat `RulesetConfig`, `WireRulesetConfig`, and `RulesetTunableDefaults`
/// mirrors: illegal flag combinations (dual Sanctuary, missing scope, mismatched Luck/Philosophy,
/// Playmat rim mode on an Open table) cannot be represented.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(feature = "ts"), serde(deny_unknown_fields))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesetSpec {
    pub board: BoardTopology,
    pub hazard_move: HazardMoveMode,
    pub fresh_hex: FreshHexMode,
    pub goal_swap: GoalSwapMode,
    pub defense: DefenseSlot,
    pub command: CommandMode,
    pub stealth: StealthMode,
    pub charm: CharmMode,
    pub chapters: ChaptersMode,
    pub side_hustle: SideHustleMode,
    pub greed_reinvention: bool,
}

impl Default for RulesetSpec {
    fn default() -> Self {
        Self::canonical()
    }
}

impl RulesetSpec {
    #[must_use]
    pub const fn canonical() -> Self {
        Self {
            board: BoardTopology::Open,
            hazard_move: HazardMoveMode::Stop,
            fresh_hex: FreshHexMode::Off,
            goal_swap: GoalSwapMode::Draw2Pick1,
            defense: DefenseSlot::KnowHow {
                sanctuary: SanctuaryScope::SelfOrPerimeter,
                luck: LuckMode::Draw3Keep3,
                philosophy: PhilosophyMode::DiscardBlindTop,
            },
            command: CommandMode::Hijack3,
            stealth: StealthMode::WhiteOnly,
            charm: CharmMode::FlipOnly,
            chapters: ChaptersMode::Off,
            side_hustle: SideHustleMode::Off,
            greed_reinvention: true,
        }
    }

    #[must_use]
    pub const fn playmat18() -> Self {
        Self {
            board: BoardTopology::Playmat18,
            ..Self::canonical()
        }
    }

    #[inline]
    #[must_use]
    pub const fn effective_board_radius(self) -> Option<i16> {
        self.board.playmat_radius()
    }

    #[inline]
    #[must_use]
    pub const fn effective_playmat_radius(self) -> Option<i16> {
        self.board.playmat_radius()
    }

    #[inline]
    #[must_use]
    pub const fn command_steps(self) -> u8 {
        self.command.steps()
    }

    #[inline]
    #[must_use]
    pub const fn sanctuary_slot(self) -> &'static str {
        self.defense.slot_key()
    }

    #[inline]
    #[must_use]
    pub const fn sanctuary_scope(self) -> Option<SanctuaryScope> {
        self.defense.sanctuary_scope()
    }

    #[inline]
    #[must_use]
    pub const fn luck_mode(self) -> Option<LuckMode> {
        self.defense.luck_mode()
    }

    #[inline]
    #[must_use]
    pub const fn philosophy_mode(self) -> Option<PhilosophyMode> {
        self.defense.philosophy_mode()
    }

    /// Projects this `RulesetSpec` into its exact canonical 14-axis `AxisAssignment`.
    #[must_use]
    pub fn to_axis_assignment(self) -> AxisAssignment {
        let mut a = AxisAssignment::new();
        a.set(AxisId::Board, self.board.as_axis_str());
        a.set(AxisId::HazardMove, self.hazard_move.as_axis_str());
        a.set(AxisId::FreshHex, self.fresh_hex.as_axis_str());
        a.set(AxisId::GoalSwap, self.goal_swap.as_axis_str());
        a.set(AxisId::SanctuarySlot, self.defense.slot_key());
        a.set(AxisId::SanctuaryMode, self.defense.sanctuary_axis_str());
        a.set(AxisId::Luck, self.defense.luck_axis_str());
        a.set(AxisId::Philosophy, self.defense.philosophy_axis_str());
        a.set(AxisId::Command, self.command.as_axis_str());
        a.set(AxisId::Stealth, self.stealth.as_axis_str());
        a.set(AxisId::Charm, self.charm.as_axis_str());
        a.set(AxisId::Chapters, self.chapters.as_axis_str());
        a.set(AxisId::SideHustle, self.side_hustle.as_axis_str());
        a.set(
            AxisId::GreedReinvention,
            if self.greed_reinvention { "on" } else { "off" },
        );
        a
    }

    /// Deterministic FNV-1a spec hash over the canonical 14-axis semantic key.
    #[must_use]
    pub fn spec_hash(self) -> SpecHash {
        let key = self.to_axis_assignment().semantic_key();
        let digest = fnv1a_64_bytes(key.as_str().as_bytes());
        SpecHash::from_internal(format!("rs4-{digest:016x}"))
    }

    /// Strictly validates and constructs a `RulesetSpec` from a 14-axis `AxisAssignment`.
    pub fn try_from_axis_assignment(assignment: &AxisAssignment) -> Result<Self, RulesetError> {
        parse::try_from_axis_assignment(assignment)
    }
}
