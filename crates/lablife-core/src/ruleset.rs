use crate::id::INFINITE_PLAYMAT_RADIUS;
use crate::power::Power;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Monotonic schema version stamped into `GameReplay` and `RulesetSpec`.
pub const RULESET_SCHEMA_VERSION: u32 = 2;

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
    Midlife50,
    /// One late Goal pivot at `round(2 * target / 3)`.
    LateTwist66,
    /// Two symmetric Goal pivots ("Three-Act Life") at `round(target / 3)` and `round(2 * target / 3)`.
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

// ============================================================================
// Nested Algebraic `RulesetSpec` — Illegal states unrepresentable by construction
// ============================================================================

/// Know-How's non-Sanctuary removal behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum KnowHowAction {
    RemoveOnly,
    RemoveAndDraw,
}

/// Non-Sanctuary Luck behavior (with `draw_count` carried exclusively by `DiscardAndDraw`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum LuckRule {
    DiscardAndDraw { draw_count: u8 },
    Draw2Keep3,
    Draw3Keep3,
    TopDeckPower,
}

/// At most ONE power may occupy the Sanctuary defense slot (makes dual-Sanctuary unrepresentable).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "slot", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum DefenseSlot {
    None {
        know_how: KnowHowAction,
        luck: LuckRule,
    },
    Deviance {
        sanctuary: SanctuaryMode,
        know_how: KnowHowAction,
        luck: LuckRule,
    },
    KnowHow {
        sanctuary: SanctuaryMode,
        luck: LuckRule,
    },
    Luck {
        sanctuary: SanctuaryMode,
        know_how: KnowHowAction,
    },
}

/// Open tabletop vs. bounded 37-hex Playmat (rim loops exist ONLY when `Playmat` is selected).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum BoardTopology {
    Open {
        radius_limit: Option<i16>,
        overflow: PlacementOverflowMode,
    },
    Playmat {
        radius: i16,
        rim_mode: PlaymatRimMode,
        overflow: PlacementOverflowMode,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TurnRules {
    pub order: TurnOrderMode,
    pub initial_hand_size: u8,
    pub optional_power: bool,
    pub mid_stride_play: bool,
    pub last_lap_finale: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ScoringRules {
    pub match_points: i16,
    pub mismatch_points: i16,
    pub dead_end_penalty: i16,
    pub void_points: i16,
    pub allow_negative_scores: bool,
    pub fresh_hex: FreshHexMode,
    pub overdrive: OverdriveMode,
    pub stealth_scoring: StealthScoring,
    pub stealth_allow_revisit_card: bool,
    pub chapters: ChaptersMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct HazardRules {
    pub move_mode: HazardMoveMode,
    pub void_behavior: VoidBehavior,
    pub goal_swap: GoalSwapMode,
    pub void_on_empty_deck: VoidOnEmptyDeck,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PowerRules {
    pub defense: DefenseSlot,
    pub command: CommandMode,
    pub command_steps: u8,
    pub command_can_win_on_other_turn: bool,
    pub reorient_must_flip: bool,
    pub chain_mode: PowerChainMode,
    pub max_chain_depth: Option<u8>,
    pub greed_chain_limit: Option<u8>,
    pub greed_reinvention: bool,
    pub side_hustle: SideHustleMode,
    pub sabotage_cooldown_turns: u8,
    pub disabled_powers_mask: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DeckRules {
    pub exhaustion: DeckExhaustionMode,
    pub deadlock: DeadlockMode,
    pub connectivity: ConnectivityMode,
    pub board_modify_scope: BoardModifyScope,
    pub placement_scope: BoardModifyScope,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AvatarRules {
    pub single_power_goal: bool,
    pub charges: u8,
}

/// Nested algebraic ruleset specification where illegal flag combinations (dual Sanctuary,
/// Playmat rim mode on an Open board, etc.) cannot be represented.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesetSpec {
    pub topology: BoardTopology,
    pub turn: TurnRules,
    pub scoring: ScoringRules,
    pub hazards: HazardRules,
    pub powers: PowerRules,
    pub deck: DeckRules,
    pub avatar: Option<AvatarRules>,
}

impl RulesetSpec {
    /// Converts a validated algebraic `RulesetSpec` into the flat engine runtime `RulesetConfig`.
    #[must_use]
    pub fn to_config(&self) -> RulesetConfig {
        let (infinite_playmat, board_radius_limit, playmat_rim_mode, placement_overflow_mode) =
            match self.topology {
                BoardTopology::Open {
                    radius_limit,
                    overflow,
                } => (false, radius_limit, PlaymatRimMode::Full18Loops, overflow),
                BoardTopology::Playmat {
                    radius,
                    rim_mode,
                    overflow,
                } => (true, Some(radius), rim_mode, overflow),
            };

        let map_kh = |kh: KnowHowAction| match kh {
            KnowHowAction::RemoveOnly => KnowHowMode::RemoveOnly,
            KnowHowAction::RemoveAndDraw => KnowHowMode::RemoveAndDraw,
        };
        let map_luck = |l: LuckRule| match l {
            LuckRule::DiscardAndDraw { draw_count } => (LuckMode::DiscardAndDraw, draw_count),
            LuckRule::Draw2Keep3 => (LuckMode::Draw2Keep3, 3),
            LuckRule::Draw3Keep3 => (LuckMode::Draw3Keep3, 3),
            LuckRule::TopDeckPower => (LuckMode::TopDeckPower, 3),
        };

        let (deviance_mode, know_how_mode, sanctuary_mode, luck_mode, luck_draw_count) =
            match self.powers.defense {
                DefenseSlot::None { know_how, luck } => {
                    let (lm, ldc) = map_luck(luck);
                    (
                        DevianceMode::SwapCards,
                        map_kh(know_how),
                        SanctuaryMode::SelfOrPerimeter,
                        lm,
                        ldc,
                    )
                }
                DefenseSlot::Deviance {
                    sanctuary,
                    know_how,
                    luck,
                } => {
                    let (lm, ldc) = map_luck(luck);
                    (
                        DevianceMode::Sanctuary,
                        map_kh(know_how),
                        sanctuary,
                        lm,
                        ldc,
                    )
                }
                DefenseSlot::KnowHow { sanctuary, luck } => {
                    let (lm, ldc) = map_luck(luck);
                    (
                        DevianceMode::SwapCards,
                        KnowHowMode::Sanctuary,
                        sanctuary,
                        lm,
                        ldc,
                    )
                }
                DefenseSlot::Luck {
                    sanctuary,
                    know_how,
                } => (
                    DevianceMode::SwapCards,
                    map_kh(know_how),
                    sanctuary,
                    LuckMode::Sanctuary,
                    3,
                ),
            };

        let (avatar_single_power_goal, avatar_ability_charges) = match self.avatar {
            Some(av) => (av.single_power_goal, av.charges),
            None => (false, 0),
        };

        RulesetConfig {
            command_steps: self.powers.command_steps,
            match_points: self.scoring.match_points,
            mismatch_points: self.scoring.mismatch_points,
            dead_end_penalty: self.scoring.dead_end_penalty,
            void_points: self.scoring.void_points,
            allow_negative_scores: self.scoring.allow_negative_scores,
            initial_hand_size: self.turn.initial_hand_size,
            luck_draw_count,
            connectivity_mode: self.deck.connectivity,
            reorient_must_flip: self.powers.reorient_must_flip,
            power_chain_mode: self.powers.chain_mode,
            max_chain_depth: self.powers.max_chain_depth,
            command_can_win_on_other_turn: self.powers.command_can_win_on_other_turn,
            stealth_scoring: self.scoring.stealth_scoring,
            stealth_allow_revisit_card: self.scoring.stealth_allow_revisit_card,
            deck_exhaustion_mode: self.deck.exhaustion,
            void_on_empty_deck: self.hazards.void_on_empty_deck,
            greed_chain_limit: self.powers.greed_chain_limit,
            deadlock_mode: self.deck.deadlock,
            placement_overflow_mode,
            infinite_playmat,
            playmat_rim_mode,
            overdrive_mode: self.scoring.overdrive,
            deviance_mode,
            know_how_mode,
            sanctuary_mode,
            luck_mode,
            command_mode: self.powers.command,
            void_behavior: self.hazards.void_behavior,
            hazard_move_mode: self.hazards.move_mode,
            board_radius_limit,
            disabled_powers_mask: self.powers.disabled_powers_mask,
            turn_order_mode: self.turn.order,
            board_modify_scope: self.deck.board_modify_scope,
            placement_scope: self.deck.placement_scope,
            sabotage_cooldown_turns: self.powers.sabotage_cooldown_turns,
            avatar_single_power_goal,
            avatar_ability_charges,
            optional_power: self.turn.optional_power,
            fresh_hex_mode: self.scoring.fresh_hex,
            goal_swap_mode: self.hazards.goal_swap,
            greed_reinvention: self.powers.greed_reinvention,
            chapters_mode: self.scoring.chapters,
            side_hustle_mode: self.powers.side_hustle,
            last_lap_finale: self.turn.last_lap_finale,
            mid_stride_play: self.turn.mid_stride_play,
        }
    }

    /// Validates a flat `RulesetConfig` and lifts it into the illegal-state-free `RulesetSpec`.
    pub fn try_from_config(cfg: &RulesetConfig) -> Result<Self, RulesetError> {
        if !(3..=7).contains(&cfg.initial_hand_size) {
            return Err(RulesetError::InvalidInitialHandSize(cfg.initial_hand_size));
        }
        if !(1..=7).contains(&cfg.luck_draw_count) {
            return Err(RulesetError::InvalidLuckDrawCount(cfg.luck_draw_count));
        }

        let dev_sanc = cfg.deviance_mode == DevianceMode::Sanctuary;
        let kh_sanc = cfg.know_how_mode == KnowHowMode::Sanctuary;
        let luck_sanc = cfg.luck_mode == LuckMode::Sanctuary;
        let sanc_count = u8::from(dev_sanc) + u8::from(kh_sanc) + u8::from(luck_sanc);
        if sanc_count > 1 {
            let desc = match (dev_sanc, kh_sanc, luck_sanc) {
                (true, true, true) => "deviance + know-how + luck",
                (true, true, false) => "deviance + know-how",
                (true, false, true) => "deviance + luck",
                (false, true, true) => "know-how + luck",
                _ => "multiple",
            };
            return Err(RulesetError::MultipleSanctuarySlots(desc));
        }

        let kh_action = match cfg.know_how_mode {
            KnowHowMode::RemoveAndDraw => KnowHowAction::RemoveAndDraw,
            KnowHowMode::RemoveOnly | KnowHowMode::Sanctuary => KnowHowAction::RemoveOnly,
        };
        let luck_rule = match cfg.luck_mode {
            LuckMode::DiscardAndDraw => LuckRule::DiscardAndDraw {
                draw_count: cfg.luck_draw_count,
            },
            LuckMode::Draw2Keep3 => LuckRule::Draw2Keep3,
            LuckMode::Draw3Keep3 => LuckRule::Draw3Keep3,
            LuckMode::TopDeckPower => LuckRule::TopDeckPower,
            LuckMode::Sanctuary => LuckRule::DiscardAndDraw { draw_count: 3 },
        };

        let defense = if dev_sanc {
            DefenseSlot::Deviance {
                sanctuary: cfg.sanctuary_mode,
                know_how: kh_action,
                luck: luck_rule,
            }
        } else if kh_sanc {
            DefenseSlot::KnowHow {
                sanctuary: cfg.sanctuary_mode,
                luck: luck_rule,
            }
        } else if luck_sanc {
            DefenseSlot::Luck {
                sanctuary: cfg.sanctuary_mode,
                know_how: kh_action,
            }
        } else {
            DefenseSlot::None {
                know_how: kh_action,
                luck: luck_rule,
            }
        };

        let topology = if cfg.infinite_playmat {
            BoardTopology::Playmat {
                radius: cfg.board_radius_limit.unwrap_or(INFINITE_PLAYMAT_RADIUS),
                rim_mode: cfg.playmat_rim_mode,
                overflow: cfg.placement_overflow_mode,
            }
        } else {
            BoardTopology::Open {
                radius_limit: cfg.board_radius_limit,
                overflow: cfg.placement_overflow_mode,
            }
        };

        let avatar = if cfg.avatar_single_power_goal || cfg.avatar_ability_charges > 0 {
            Some(AvatarRules {
                single_power_goal: cfg.avatar_single_power_goal,
                charges: cfg.avatar_ability_charges,
            })
        } else {
            None
        };

        Ok(Self {
            topology,
            turn: TurnRules {
                order: cfg.turn_order_mode,
                initial_hand_size: cfg.initial_hand_size,
                optional_power: cfg.optional_power,
                mid_stride_play: cfg.mid_stride_play,
                last_lap_finale: cfg.last_lap_finale,
            },
            scoring: ScoringRules {
                match_points: cfg.match_points,
                mismatch_points: cfg.mismatch_points,
                dead_end_penalty: cfg.dead_end_penalty,
                void_points: cfg.void_points,
                allow_negative_scores: cfg.allow_negative_scores,
                fresh_hex: cfg.fresh_hex_mode,
                overdrive: cfg.overdrive_mode,
                stealth_scoring: cfg.stealth_scoring,
                stealth_allow_revisit_card: cfg.stealth_allow_revisit_card,
                chapters: cfg.chapters_mode,
            },
            hazards: HazardRules {
                move_mode: cfg.hazard_move_mode,
                void_behavior: cfg.void_behavior,
                goal_swap: cfg.goal_swap_mode,
                void_on_empty_deck: cfg.void_on_empty_deck,
            },
            powers: PowerRules {
                defense,
                command: cfg.command_mode,
                command_steps: cfg.command_steps,
                command_can_win_on_other_turn: cfg.command_can_win_on_other_turn,
                reorient_must_flip: cfg.reorient_must_flip,
                chain_mode: cfg.power_chain_mode,
                max_chain_depth: cfg.max_chain_depth,
                greed_chain_limit: cfg.greed_chain_limit,
                greed_reinvention: cfg.greed_reinvention,
                side_hustle: cfg.side_hustle_mode,
                sabotage_cooldown_turns: cfg.sabotage_cooldown_turns,
                disabled_powers_mask: cfg.disabled_powers_mask,
            },
            deck: DeckRules {
                exhaustion: cfg.deck_exhaustion_mode,
                deadlock: cfg.deadlock_mode,
                connectivity: cfg.connectivity_mode,
                board_modify_scope: cfg.board_modify_scope,
                placement_scope: cfg.placement_scope,
            },
            avatar,
        })
    }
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
