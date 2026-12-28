use super::{
    BoardModifyScope, ChaptersMode, CommandMode, ConnectivityMode, CreativityMode, DeadlockMode,
    DeckExhaustionMode, DevianceMode, FaithMode, FreshHexMode, GoalSwapMode, HazardMoveMode,
    KnowHowMode, LuckMode, MarketMode, OverdriveMode, PlacementOverflowMode, PlaymatRimMode,
    PowerChainMode, RulesetConfig, SanctuaryMode, SideHustleMode, StealthScoring, TurnOrderMode,
    TwoPlayerMode, VoidBehavior, VoidOnEmptyDeck,
};
use crate::power::Power;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const fn default_luck_draw_count() -> u8 {
    3
}

const fn default_turn_order_mode() -> TurnOrderMode {
    TurnOrderMode::MoveThenPlay
}

const fn default_board_modify_scope() -> BoardModifyScope {
    BoardModifyScope::AnyBoard
}

const fn default_playmat_rim_mode() -> PlaymatRimMode {
    PlaymatRimMode::Full18Loops
}

const fn default_overdrive_mode() -> OverdriveMode {
    OverdriveMode::None
}

const fn default_deviance_mode() -> DevianceMode {
    DevianceMode::SwapCards
}

const fn default_know_how_mode() -> KnowHowMode {
    KnowHowMode::RemoveOnly
}

const fn default_sanctuary_mode() -> SanctuaryMode {
    SanctuaryMode::SelfOrPerimeter
}

const fn default_luck_mode() -> LuckMode {
    LuckMode::DiscardAndDraw
}

const fn default_command_mode() -> CommandMode {
    CommandMode::Canonical
}

const fn default_void_behavior() -> VoidBehavior {
    VoidBehavior::ReplaceGoal
}

const fn default_hazard_move_mode() -> HazardMoveMode {
    HazardMoveMode::StopOnHazard
}

/// Canonical camelCase JSON representation of a flat ruleset exchanged with TypeScript clients
/// (`@lablife/engine`, `apps/playtest`, `lablife-wasm`, and `lablife-worker`).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct WireRulesetConfig {
    pub id: String,
    pub name: String,
    pub description: String,
    pub command_steps: u8,
    pub match_points: i16,
    pub mismatch_points: i16,
    pub dead_end_penalty: i16,
    #[serde(default)]
    pub void_points: i16,
    pub allow_negative_scores: bool,
    pub initial_hand_size: u8,
    #[serde(default = "default_luck_draw_count")]
    pub luck_draw_count: u8,
    pub target_points_by_player_count: BTreeMap<String, i16>,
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
    #[serde(default = "default_playmat_rim_mode")]
    pub playmat_rim_mode: PlaymatRimMode,
    #[serde(default = "default_overdrive_mode")]
    pub overdrive_mode: OverdriveMode,
    #[serde(default = "default_deviance_mode")]
    pub deviance_mode: DevianceMode,
    #[serde(default = "default_know_how_mode")]
    pub know_how_mode: KnowHowMode,
    #[serde(default = "default_sanctuary_mode")]
    pub sanctuary_mode: SanctuaryMode,
    #[serde(default = "default_luck_mode")]
    pub luck_mode: LuckMode,
    #[serde(default = "default_command_mode")]
    pub command_mode: CommandMode,
    #[serde(default = "default_void_behavior")]
    pub void_behavior: VoidBehavior,
    #[serde(default = "default_hazard_move_mode")]
    pub hazard_move_mode: HazardMoveMode,
    pub board_radius_limit: Option<i16>,
    pub disabled_powers: Vec<Power>,
    #[serde(default = "default_turn_order_mode")]
    pub turn_order_mode: TurnOrderMode,
    #[serde(default = "default_board_modify_scope")]
    pub board_modify_scope: BoardModifyScope,
    #[serde(default = "default_board_modify_scope")]
    pub placement_scope: BoardModifyScope,
    #[serde(default)]
    pub sabotage_cooldown_turns: u8,
    #[serde(default)]
    pub avatar_single_power_goal: bool,
    #[serde(default)]
    pub avatar_ability_charges: u8,
    #[serde(default)]
    pub optional_power: bool,
    #[serde(default)]
    pub fresh_hex_mode: FreshHexMode,
    #[serde(default)]
    pub goal_swap_mode: GoalSwapMode,
    #[serde(default)]
    pub greed_reinvention: bool,
    #[serde(default)]
    pub chapters_mode: ChaptersMode,
    #[serde(default)]
    pub side_hustle_mode: SideHustleMode,
    #[serde(default)]
    pub last_lap_finale: bool,
    #[serde(default)]
    pub mid_stride_play: bool,
    #[serde(default)]
    pub market_mode: MarketMode,
    #[serde(default)]
    pub creativity_mode: CreativityMode,
    #[serde(default)]
    pub faith_mode: FaithMode,
    #[serde(default)]
    pub two_player_mode: TwoPlayerMode,
}

impl WireRulesetConfig {
    /// Converts the wire-level camelCase ruleset into the flat core `RulesetConfig`.
    #[must_use]
    pub fn to_core(&self) -> RulesetConfig {
        let mut disabled_mask = 0u16;
        for &p in &self.disabled_powers {
            disabled_mask |= p.bit();
        }
        RulesetConfig {
            command_steps: self.command_steps,
            match_points: self.match_points,
            mismatch_points: self.mismatch_points,
            dead_end_penalty: self.dead_end_penalty,
            void_points: self.void_points,
            allow_negative_scores: self.allow_negative_scores,
            initial_hand_size: self.initial_hand_size,
            luck_draw_count: self.luck_draw_count,
            connectivity_mode: self.connectivity_mode,
            reorient_must_flip: self.reorient_must_flip,
            power_chain_mode: self.power_chain_mode,
            max_chain_depth: self.max_chain_depth,
            command_can_win_on_other_turn: self.command_can_win_on_other_turn,
            stealth_scoring: self.stealth_scoring,
            stealth_allow_revisit_card: self.stealth_allow_revisit_card,
            deck_exhaustion_mode: self.deck_exhaustion_mode,
            void_on_empty_deck: self.void_on_empty_deck,
            greed_chain_limit: self.greed_chain_limit,
            deadlock_mode: self.deadlock_mode,
            placement_overflow_mode: self.placement_overflow_mode,
            infinite_playmat: self.infinite_playmat,
            playmat_rim_mode: self.playmat_rim_mode,
            overdrive_mode: self.overdrive_mode,
            deviance_mode: self.deviance_mode,
            know_how_mode: self.know_how_mode,
            sanctuary_mode: self.sanctuary_mode,
            luck_mode: self.luck_mode,
            command_mode: self.command_mode,
            void_behavior: self.void_behavior,
            hazard_move_mode: self.hazard_move_mode,
            board_radius_limit: self.board_radius_limit,
            disabled_powers_mask: disabled_mask,
            turn_order_mode: self.turn_order_mode,
            board_modify_scope: self.board_modify_scope,
            placement_scope: self.placement_scope,
            sabotage_cooldown_turns: self.sabotage_cooldown_turns,
            avatar_single_power_goal: self.avatar_single_power_goal,
            avatar_ability_charges: self.avatar_ability_charges,
            optional_power: self.optional_power,
            fresh_hex_mode: self.fresh_hex_mode,
            goal_swap_mode: self.goal_swap_mode,
            greed_reinvention: self.greed_reinvention,
            chapters_mode: self.chapters_mode,
            side_hustle_mode: self.side_hustle_mode,
            last_lap_finale: self.last_lap_finale,
            mid_stride_play: self.mid_stride_play,
            market_mode: self.market_mode,
            creativity_mode: self.creativity_mode,
            faith_mode: self.faith_mode,
            two_player_mode: self.two_player_mode,
        }
    }

    /// Converts a flat core `RulesetConfig` into the wire-level camelCase `WireRulesetConfig`.
    #[must_use]
    pub fn from_core(
        cfg: &RulesetConfig,
        id: impl Into<String>,
        name: impl Into<String>,
        description: impl Into<String>,
        target_points_by_player_count: BTreeMap<String, i16>,
    ) -> Self {
        let disabled_powers = Power::ALL
            .into_iter()
            .filter(|&p| cfg.is_power_disabled(p))
            .collect();
        Self {
            id: id.into(),
            name: name.into(),
            description: description.into(),
            command_steps: cfg.command_steps,
            match_points: cfg.match_points,
            mismatch_points: cfg.mismatch_points,
            dead_end_penalty: cfg.dead_end_penalty,
            void_points: cfg.void_points,
            allow_negative_scores: cfg.allow_negative_scores,
            initial_hand_size: cfg.initial_hand_size,
            luck_draw_count: cfg.luck_draw_count,
            target_points_by_player_count,
            connectivity_mode: cfg.connectivity_mode,
            reorient_must_flip: cfg.reorient_must_flip,
            power_chain_mode: cfg.power_chain_mode,
            max_chain_depth: cfg.max_chain_depth,
            command_can_win_on_other_turn: cfg.command_can_win_on_other_turn,
            stealth_scoring: cfg.stealth_scoring,
            stealth_allow_revisit_card: cfg.stealth_allow_revisit_card,
            deck_exhaustion_mode: cfg.deck_exhaustion_mode,
            void_on_empty_deck: cfg.void_on_empty_deck,
            greed_chain_limit: cfg.greed_chain_limit,
            deadlock_mode: cfg.deadlock_mode,
            placement_overflow_mode: cfg.placement_overflow_mode,
            infinite_playmat: cfg.infinite_playmat,
            playmat_rim_mode: cfg.playmat_rim_mode,
            overdrive_mode: cfg.overdrive_mode,
            deviance_mode: cfg.deviance_mode,
            know_how_mode: cfg.know_how_mode,
            sanctuary_mode: cfg.sanctuary_mode,
            luck_mode: cfg.luck_mode,
            command_mode: cfg.command_mode,
            void_behavior: cfg.void_behavior,
            hazard_move_mode: cfg.hazard_move_mode,
            board_radius_limit: cfg.board_radius_limit,
            disabled_powers,
            turn_order_mode: cfg.turn_order_mode,
            board_modify_scope: cfg.board_modify_scope,
            placement_scope: cfg.placement_scope,
            sabotage_cooldown_turns: cfg.sabotage_cooldown_turns,
            avatar_single_power_goal: cfg.avatar_single_power_goal,
            avatar_ability_charges: cfg.avatar_ability_charges,
            optional_power: cfg.optional_power,
            fresh_hex_mode: cfg.fresh_hex_mode,
            goal_swap_mode: cfg.goal_swap_mode,
            greed_reinvention: cfg.greed_reinvention,
            chapters_mode: cfg.chapters_mode,
            side_hustle_mode: cfg.side_hustle_mode,
            last_lap_finale: cfg.last_lap_finale,
            mid_stride_play: cfg.mid_stride_play,
            market_mode: cfg.market_mode,
            creativity_mode: cfg.creativity_mode,
            faith_mode: cfg.faith_mode,
            two_player_mode: cfg.two_player_mode,
        }
    }
}

/// Canonical defaults for all 50 tunable `WireRulesetConfig` fields derived directly from
/// [`RulesetConfig::canonical()`] (consumed by `lablife-codegen` to emit `CANONICAL_RULESET_DEFAULTS`).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesetTunableDefaults {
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
    pub disabled_powers: Vec<Power>,
    pub turn_order_mode: TurnOrderMode,
    pub board_modify_scope: BoardModifyScope,
    pub placement_scope: BoardModifyScope,
    pub sabotage_cooldown_turns: u8,
    pub avatar_single_power_goal: bool,
    pub avatar_ability_charges: u8,
    pub optional_power: bool,
    pub fresh_hex_mode: FreshHexMode,
    pub goal_swap_mode: GoalSwapMode,
    pub greed_reinvention: bool,
    pub chapters_mode: ChaptersMode,
    pub side_hustle_mode: SideHustleMode,
    pub last_lap_finale: bool,
    pub mid_stride_play: bool,
    pub market_mode: MarketMode,
    pub creativity_mode: CreativityMode,
    pub faith_mode: FaithMode,
    pub two_player_mode: TwoPlayerMode,
}

impl RulesetTunableDefaults {
    #[must_use]
    pub fn from_core(cfg: &RulesetConfig) -> Self {
        let w = WireRulesetConfig::from_core(cfg, "", "", "", BTreeMap::new());
        Self {
            command_steps: w.command_steps,
            match_points: w.match_points,
            mismatch_points: w.mismatch_points,
            dead_end_penalty: w.dead_end_penalty,
            void_points: w.void_points,
            allow_negative_scores: w.allow_negative_scores,
            initial_hand_size: w.initial_hand_size,
            luck_draw_count: w.luck_draw_count,
            connectivity_mode: w.connectivity_mode,
            reorient_must_flip: w.reorient_must_flip,
            power_chain_mode: w.power_chain_mode,
            max_chain_depth: w.max_chain_depth,
            command_can_win_on_other_turn: w.command_can_win_on_other_turn,
            stealth_scoring: w.stealth_scoring,
            stealth_allow_revisit_card: w.stealth_allow_revisit_card,
            deck_exhaustion_mode: w.deck_exhaustion_mode,
            void_on_empty_deck: w.void_on_empty_deck,
            greed_chain_limit: w.greed_chain_limit,
            deadlock_mode: w.deadlock_mode,
            placement_overflow_mode: w.placement_overflow_mode,
            infinite_playmat: w.infinite_playmat,
            playmat_rim_mode: w.playmat_rim_mode,
            overdrive_mode: w.overdrive_mode,
            deviance_mode: w.deviance_mode,
            know_how_mode: w.know_how_mode,
            sanctuary_mode: w.sanctuary_mode,
            luck_mode: w.luck_mode,
            command_mode: w.command_mode,
            void_behavior: w.void_behavior,
            hazard_move_mode: w.hazard_move_mode,
            board_radius_limit: w.board_radius_limit,
            disabled_powers: w.disabled_powers,
            turn_order_mode: w.turn_order_mode,
            board_modify_scope: w.board_modify_scope,
            placement_scope: w.placement_scope,
            sabotage_cooldown_turns: w.sabotage_cooldown_turns,
            avatar_single_power_goal: w.avatar_single_power_goal,
            avatar_ability_charges: w.avatar_ability_charges,
            optional_power: w.optional_power,
            fresh_hex_mode: w.fresh_hex_mode,
            goal_swap_mode: w.goal_swap_mode,
            greed_reinvention: w.greed_reinvention,
            chapters_mode: w.chapters_mode,
            side_hustle_mode: w.side_hustle_mode,
            last_lap_finale: w.last_lap_finale,
            mid_stride_play: w.mid_stride_play,
            market_mode: w.market_mode,
            creativity_mode: w.creativity_mode,
            faith_mode: w.faith_mode,
            two_player_mode: w.two_player_mode,
        }
    }

    #[must_use]
    pub fn canonical() -> Self {
        Self::from_core(&RulesetConfig::canonical())
    }
}
