mod catalog;
mod spec;
mod wire;

pub use catalog::{
    RulesetFieldCatalog, RulesetFieldControl, RulesetFieldSpec, RulesetSelectOptionSpec,
    canonical_ruleset_field_catalog,
};
pub(crate) use spec::RawRulesetSpec;
pub use spec::{
    AvatarRules, BoardTopology, DeckRules, DefenseSlot, HazardRules, KnowHowAction, LuckRule,
    PowerRules, RulesetSpec, ScoringRules, TurnRules,
};
pub use wire::{RulesetTunableDefaults, WireRulesetConfig};

use crate::id::INFINITE_PLAYMAT_RADIUS;
use crate::power::Power;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Monotonic schema version stamped into `GameReplay` and `RulesetSpec`.
pub const RULESET_SCHEMA_VERSION: u32 = 3;

/// Canonical movement budget (always 5 steps for both normal movement and Gusto).
pub const STEPS_PER_MOVE: u8 = 5;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum RulesetError {
    #[error("illegal ruleset: multiple powers assigned Sanctuary ({0})")]
    MultipleSanctuarySlots(&'static str),

    #[error("illegal ruleset: luck_draw_count must be 1..=7, got {0}")]
    InvalidLuckDrawCount(u8),

    #[error("illegal ruleset: initial_hand_size must be 3..=7, got {0}")]
    InvalidInitialHandSize(u8),

    #[error("illegal ruleset: playmat radius must be 1..=12, got {0}")]
    InvalidPlaymatRadius(i16),

    #[error(
        "illegal ruleset: PlaymatRimMode::SixLoops requires an odd playmat radius, got even radius {0}"
    )]
    EvenRadiusSixLoops(i16),

    #[error("illegal ruleset: open board radius_limit must be 1..=24, got {0}")]
    InvalidBoardRadiusLimit(i16),

    #[error("illegal ruleset: command_steps must be 1..=12, got {0}")]
    InvalidCommandSteps(u8),

    #[error("illegal ruleset: {field} must be -50..=50, got {value}")]
    InvalidScoringDelta { field: &'static str, value: i16 },

    #[error("illegal ruleset: disabled_powers_mask has invalid bits outside 0xFFFF: 0x{0:04x}")]
    InvalidDisabledPowersMask(u16),

    #[error("illegal ruleset: sabotage_cooldown_turns must be <= 10, got {0}")]
    InvalidSabotageCooldown(u8),

    #[error("illegal ruleset: {0} must not be Some(0)")]
    ZeroChainLimit(&'static str),

    #[error(
        "illegal ruleset: OpenMarket cannot be combined with Crossroads3 duplicate face-up river"
    )]
    MarketAndCrossroadsConflict,

    #[error("illegal ruleset: creativity_mode=board-or-market requires an active OpenMarket")]
    CreativityMarketRequiresOpenMarket,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[repr(u8)]
pub enum AvatarAbility {
    QuickStep = 0,
    FreeReorient = 1,
    CycleHand = 2,
    Ward = 3,
}

impl AvatarAbility {
    pub const ALL: [Self; 4] = [
        Self::QuickStep,
        Self::FreeReorient,
        Self::CycleHand,
        Self::Ward,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum TurnOrderMode {
    MoveThenPlay,
    PlayThenMove,
    ChoicePerTurn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum TurnOrderChoice {
    MoveFirst,
    PlayFirst,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum BoardModifyScope {
    AnyBoard,
    AdjacentToAnyPlayer,
    AdjacentToSelf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum ConnectivityMode {
    TouchedOnly,
    AllCards,
    SingleComponent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum PowerChainMode {
    NoRepeatSource,
    NoRepeatPower,
    MaxDepth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum StealthScoring {
    AllEntered,
    DestinationOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum DeckExhaustionMode {
    ReshuffleThenSuddenDeath,
    ReshuffleDiscard,
    NoReshuffleDraw,
    SuddenDeathOnly,
    ArmageddonOnly,
    SuddenDeathOrArmageddon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum VoidOnEmptyDeck {
    KeepGoal,
    DrawDiscard,
    NoGoal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum DeadlockMode {
    DrawTie,
    FallbackPlace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum PlacementOverflowMode {
    ReplaceToDiscard,
    Stack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum PlaymatRimMode {
    Full18Loops,
    Half9Loops,
    SixLoops,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum OverdriveMode {
    None,
    BonusMatchPoint,
    LowerTargetByTwo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum DevianceMode {
    SwapCards,
    Sanctuary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum SanctuaryMode {
    SelfOrPerimeter,
    SelfAndPerimeter,
    PerimeterAndInhabitants,
    SelfOnly,
    PerimeterOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum KnowHowMode {
    RemoveOnly,
    RemoveAndDraw,
    Sanctuary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum LuckMode {
    DiscardAndDraw,
    Draw2Keep3,
    Draw3Keep3,
    TopDeckPower,
    Sanctuary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum CommandMode {
    Canonical,
    PositionalOnly,
    HijackScore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum VoidBehavior {
    ReplaceGoal,
    KeepGoal,
    OptionalSwap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum HazardMoveMode {
    StopOnHazard,
    Ricochet,
    RicochetWallsStopVoid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum FreshHexMode {
    #[default]
    Off,
    OncePerTurn,
    ExcludeTurnStart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum GoalSwapMode {
    #[default]
    BlindTop,
    Draw2Pick1,
    Crossroads3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlaymatSpec {
    pub radius: i16,
    pub rim_mode: PlaymatRimMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum ChaptersMode {
    #[default]
    Off,
    /// One midpoint Goal pivot ("Midlife Crisis") at `ceil(target / 2)`.
    #[serde(rename = "midlife-50")]
    Midlife50,
    /// One late Goal pivot at `round(2 * target / 3)`.
    #[serde(rename = "late-twist-66")]
    LateTwist66,
    /// Two symmetric Goal pivots ("Three-Act Life") at `round(target / 3)` and `round(2 * target / 3)`.
    #[serde(rename = "three-act-33-66")]
    ThreeAct33_66,
}

impl ChaptersMode {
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
            Self::ThreeAct33_66 => {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum SideHustleMode {
    #[default]
    Off,
    /// Choosing `Luck` on a played card also lets you optionally trigger that card's other power.
    LuckOnly,
    /// Choosing `KnowHow` on a played card also lets you optionally trigger that card's other power.
    KnowHowOnly,
    /// Choosing `Greed` on a played card also lets you optionally trigger that card's other power after the bonus play.
    GreedOnly,
}

/// Wave-B: Open Replacement Market (`m:Open Drafting`) with Zero-Click Conveyor auto-flush.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum MarketMode {
    #[default]
    BlindDeck,
    /// 2 face-up market cards + blind top of draw pile on end-of-play replacement draw.
    Open2,
    /// 3 face-up market cards + blind top of draw pile on end-of-play replacement draw.
    Open3,
}

impl MarketMode {
    #[inline]
    #[must_use]
    pub const fn size(self) -> usize {
        match self {
            Self::BlindDeck => 0,
            Self::Open2 => 2,
            Self::Open3 => 3,
        }
    }
}

/// Wave-B: Creativity swap scope (`BoardOnly` vs `BoardOrMarket` when `OpenMarket` is active).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum CreativityMode {
    #[default]
    BoardOnly,
    /// Swap a hand card with either an uninhabited board card OR a face-up `OpenMarket` card.
    BoardOrMarket,
}

/// Wave-B: Faith fallback scope when your own Goal card has no legal live power.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum FaithMode {
    #[default]
    OwnGoalOnly,
    /// If your own Goal yields no legal live power, channel a live power from any other face-up Goal at the table.
    TableGoalFallback,
}

/// Wave-B: 2P Twin Explorers prototype (4 interleaved seats `[P0_A, P1_A, P0_B, P1_B]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum TwoPlayerMode {
    #[default]
    Standard,
    /// 2P with 2 explorers per player (`4` interleaved seats); Knizia `min(A, B) >= target` win condition.
    TwinExplorersMin,
    /// 2P with 2 explorers per player (`4` interleaved seats); shared `A + B >= target` win condition.
    TwinExplorersSum,
}

// ============================================================================
// Flat Runtime `RulesetConfig` (fast Copy-like engine fields + serde defaults)
// ============================================================================

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesetConfig {
    pub command_steps: u8,
    pub match_points: i16,
    pub mismatch_points: i16,
    pub dead_end_penalty: i16,
    pub void_points: i16,
    pub allow_negative_scores: bool,
    pub initial_hand_size: u8,
    pub luck_draw_count: u8,
    pub connectivity_mode: ConnectivityMode,
    pub reorient_must_flip: bool,
    pub power_chain_mode: PowerChainMode,
    pub max_chain_depth: Option<u8>,
    pub command_can_win_on_other_turn: bool,
    pub stealth_scoring: StealthScoring,
    pub stealth_allow_revisit_card: bool,
    pub deck_exhaustion_mode: DeckExhaustionMode,
    pub void_on_empty_deck: VoidOnEmptyDeck,
    pub greed_chain_limit: Option<u8>,
    pub deadlock_mode: DeadlockMode,
    pub placement_overflow_mode: PlacementOverflowMode,
    pub infinite_playmat: bool,
    pub playmat_rim_mode: PlaymatRimMode,
    pub overdrive_mode: OverdriveMode,
    pub deviance_mode: DevianceMode,
    pub know_how_mode: KnowHowMode,
    pub sanctuary_mode: SanctuaryMode,
    pub luck_mode: LuckMode,
    pub command_mode: CommandMode,
    pub void_behavior: VoidBehavior,
    pub hazard_move_mode: HazardMoveMode,
    pub board_radius_limit: Option<i16>,
    pub disabled_powers_mask: u16,
    pub turn_order_mode: TurnOrderMode,
    pub board_modify_scope: BoardModifyScope,
    pub placement_scope: BoardModifyScope,
    pub sabotage_cooldown_turns: u8,
    pub avatar_single_power_goal: bool,
    pub avatar_ability_charges: u8,
    #[serde(default)]
    pub optional_power: bool,
    #[serde(default)]
    pub fresh_hex_mode: FreshHexMode,
    #[serde(default)]
    pub goal_swap_mode: GoalSwapMode,
    /// Wave-A: `Greed` bonus play may swap a hand card directly into your Goal (ending the chain).
    #[serde(default)]
    pub greed_reinvention: bool,
    /// Wave-A: Proportional milestone Goal pivot(s) (`50%`, `66%`, or `33%+66%` of target, one-way ratchet).
    #[serde(default)]
    pub chapters_mode: ChaptersMode,
    /// Wave-A: Single-power Side Hustle (`LuckOnly`, `KnowHowOnly`, or `GreedOnly`) grants the card's other power as a free follow-up.
    #[serde(default)]
    pub side_hustle_mode: SideHustleMode,
    /// Wave-A: Reverse `SetupExplorer` (`N-1..=0`) + equal-turns final round with earliest-seat tiebreak.
    #[serde(default)]
    pub last_lap_finale: bool,
    /// Wave-A: Unified move loop where you may pause once at any step `0..=5` to play 1 card + power, then finish remaining steps.
    #[serde(default)]
    pub mid_stride_play: bool,
    /// Wave-B: Open replacement market (`BlindDeck`, `Open2`, or `Open3`) with Zero-Click Conveyor.
    #[serde(default)]
    pub market_mode: MarketMode,
    /// Wave-B: Creativity swap scope (`BoardOnly` or `BoardOrMarket`).
    #[serde(default)]
    pub creativity_mode: CreativityMode,
    /// Wave-B: Faith fallback scope (`OwnGoalOnly` or `TableGoalFallback`).
    #[serde(default)]
    pub faith_mode: FaithMode,
    /// Wave-B: 2P mode (`Standard`, `TwinExplorersMin`, or `TwinExplorersSum`).
    #[serde(default)]
    pub two_player_mode: TwoPlayerMode,
}

impl RulesetConfig {
    pub fn canonical() -> Self {
        Self {
            command_steps: 5,
            match_points: 2,
            mismatch_points: -1,
            dead_end_penalty: -1,
            void_points: 0,
            allow_negative_scores: false,
            initial_hand_size: 5,
            luck_draw_count: 3,
            connectivity_mode: ConnectivityMode::TouchedOnly,
            reorient_must_flip: true,
            power_chain_mode: PowerChainMode::NoRepeatPower,
            max_chain_depth: None,
            command_can_win_on_other_turn: true,
            stealth_scoring: StealthScoring::AllEntered,
            stealth_allow_revisit_card: true,
            deck_exhaustion_mode: DeckExhaustionMode::ReshuffleThenSuddenDeath,
            void_on_empty_deck: VoidOnEmptyDeck::KeepGoal,
            greed_chain_limit: None,
            deadlock_mode: DeadlockMode::DrawTie,
            placement_overflow_mode: PlacementOverflowMode::ReplaceToDiscard,
            infinite_playmat: false,
            playmat_rim_mode: PlaymatRimMode::Full18Loops,
            overdrive_mode: OverdriveMode::None,
            deviance_mode: DevianceMode::SwapCards,
            know_how_mode: KnowHowMode::RemoveOnly,
            sanctuary_mode: SanctuaryMode::SelfOrPerimeter,
            luck_mode: LuckMode::DiscardAndDraw,
            command_mode: CommandMode::Canonical,
            void_behavior: VoidBehavior::ReplaceGoal,
            hazard_move_mode: HazardMoveMode::StopOnHazard,
            board_radius_limit: None,
            disabled_powers_mask: 0,
            turn_order_mode: TurnOrderMode::MoveThenPlay,
            board_modify_scope: BoardModifyScope::AnyBoard,
            placement_scope: BoardModifyScope::AnyBoard,
            sabotage_cooldown_turns: 0,
            avatar_single_power_goal: false,
            avatar_ability_charges: 0,
            optional_power: false,
            fresh_hex_mode: FreshHexMode::Off,
            goal_swap_mode: GoalSwapMode::BlindTop,
            greed_reinvention: false,
            chapters_mode: ChaptersMode::Off,
            side_hustle_mode: SideHustleMode::Off,
            last_lap_finale: false,
            mid_stride_play: false,
            market_mode: MarketMode::BlindDeck,
            creativity_mode: CreativityMode::BoardOnly,
            faith_mode: FaithMode::OwnGoalOnly,
            two_player_mode: TwoPlayerMode::Standard,
        }
    }

    pub fn infinite_playmat() -> Self {
        let mut r = Self::canonical();
        r.infinite_playmat = true;
        r.playmat_rim_mode = PlaymatRimMode::Full18Loops;
        r.board_radius_limit = Some(INFINITE_PLAYMAT_RADIUS);
        r.placement_overflow_mode = PlacementOverflowMode::ReplaceToDiscard;
        r
    }

    #[inline]
    pub fn effective_board_radius(&self) -> Option<i16> {
        if self.infinite_playmat {
            Some(self.board_radius_limit.unwrap_or(INFINITE_PLAYMAT_RADIUS))
        } else {
            self.board_radius_limit
        }
    }

    #[inline]
    pub fn effective_playmat_spec(&self) -> Option<PlaymatSpec> {
        if self.infinite_playmat {
            Some(PlaymatSpec {
                radius: self.board_radius_limit.unwrap_or(INFINITE_PLAYMAT_RADIUS),
                rim_mode: self.playmat_rim_mode,
            })
        } else {
            None
        }
    }

    #[inline]
    pub fn effective_playmat_radius(&self) -> Option<i16> {
        self.effective_playmat_spec().map(|s| s.radius)
    }

    #[inline]
    pub const fn is_power_disabled(&self, power: Power) -> bool {
        (self.disabled_powers_mask & power.bit()) != 0
    }
}
