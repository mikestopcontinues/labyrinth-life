use super::{
    BoardModifyScope, ChaptersMode, CommandMode, ConnectivityMode, CreativityMode, DeadlockMode,
    DeckExhaustionMode, DevianceMode, FaithMode, FreshHexMode, GoalSwapMode, HazardMoveMode,
    KnowHowMode, LuckMode, MarketMode, OverdriveMode, PlacementOverflowMode, PlaymatRimMode,
    PowerChainMode, RulesetConfig, RulesetError, SanctuaryMode, SideHustleMode, StealthScoring,
    TurnOrderMode, TwoPlayerMode, VoidBehavior, VoidOnEmptyDeck,
};
use crate::id::INFINITE_PLAYMAT_RADIUS;
use crate::power::Power;
use serde::{Deserialize, Serialize};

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
    #[serde(default)]
    pub two_player_mode: TwoPlayerMode,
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
    #[serde(default)]
    pub creativity: CreativityMode,
    #[serde(default)]
    pub faith: FaithMode,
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
    #[serde(default)]
    pub market: MarketMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AvatarRules {
    pub single_power_goal: bool,
    pub charges: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RawRulesetSpec {
    pub(crate) topology: BoardTopology,
    pub(crate) turn: TurnRules,
    pub(crate) scoring: ScoringRules,
    pub(crate) hazards: HazardRules,
    pub(crate) powers: PowerRules,
    pub(crate) deck: DeckRules,
    pub(crate) avatar: Option<AvatarRules>,
}

impl TryFrom<RawRulesetSpec> for RulesetSpec {
    type Error = RulesetError;

    fn try_from(raw: RawRulesetSpec) -> Result<Self, Self::Error> {
        let unchecked = Self {
            topology: raw.topology,
            turn: raw.turn,
            scoring: raw.scoring,
            hazards: raw.hazards,
            powers: raw.powers,
            deck: raw.deck,
            avatar: raw.avatar,
        };
        Self::try_from_config(&unchecked.to_config())
    }
}

/// Nested algebraic ruleset specification where illegal flag combinations (dual Sanctuary,
/// Playmat rim mode on an Open board, `OpenMarket` + Crossroads3, etc.) cannot be represented.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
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

impl<'de> Deserialize<'de> for RulesetSpec {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawRulesetSpec::deserialize(deserializer)?;
        Self::try_from(raw).map_err(serde::de::Error::custom)
    }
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
            market_mode: self.deck.market,
            creativity_mode: self.powers.creativity,
            faith_mode: self.powers.faith,
            two_player_mode: self.turn.two_player_mode,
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
        if !(1..=12).contains(&cfg.command_steps) {
            return Err(RulesetError::InvalidCommandSteps(cfg.command_steps));
        }
        for (field, value) in [
            ("match_points", cfg.match_points),
            ("mismatch_points", cfg.mismatch_points),
            ("dead_end_penalty", cfg.dead_end_penalty),
            ("void_points", cfg.void_points),
        ] {
            if !(-50..=50).contains(&value) {
                return Err(RulesetError::InvalidScoringDelta { field, value });
            }
        }
        let valid_powers_mask = (1u32 << Power::ALL.len()) - 1;
        if (u32::from(cfg.disabled_powers_mask) & !valid_powers_mask) != 0 {
            return Err(RulesetError::InvalidDisabledPowersMask(
                cfg.disabled_powers_mask,
            ));
        }
        if cfg.sabotage_cooldown_turns > 10 {
            return Err(RulesetError::InvalidSabotageCooldown(
                cfg.sabotage_cooldown_turns,
            ));
        }
        if cfg.max_chain_depth == Some(0) {
            return Err(RulesetError::ZeroChainLimit("max_chain_depth"));
        }
        if cfg.greed_chain_limit == Some(0) {
            return Err(RulesetError::ZeroChainLimit("greed_chain_limit"));
        }
        if cfg.market_mode != MarketMode::BlindDeck
            && cfg.goal_swap_mode == GoalSwapMode::Crossroads3
        {
            return Err(RulesetError::MarketAndCrossroadsConflict);
        }
        if cfg.market_mode == MarketMode::BlindDeck
            && cfg.creativity_mode == CreativityMode::BoardOrMarket
        {
            return Err(RulesetError::CreativityMarketRequiresOpenMarket);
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
            let radius = cfg.board_radius_limit.unwrap_or(INFINITE_PLAYMAT_RADIUS);
            if !(1..=12).contains(&radius) {
                return Err(RulesetError::InvalidPlaymatRadius(radius));
            }
            if cfg.playmat_rim_mode == PlaymatRimMode::SixLoops && radius % 2 == 0 {
                return Err(RulesetError::EvenRadiusSixLoops(radius));
            }
            BoardTopology::Playmat {
                radius,
                rim_mode: cfg.playmat_rim_mode,
                overflow: cfg.placement_overflow_mode,
            }
        } else {
            if let Some(radius) = cfg.board_radius_limit
                && !(1..=24).contains(&radius)
            {
                return Err(RulesetError::InvalidBoardRadiusLimit(radius));
            }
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
                two_player_mode: cfg.two_player_mode,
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
                creativity: cfg.creativity_mode,
                faith: cfg.faith_mode,
                sabotage_cooldown_turns: cfg.sabotage_cooldown_turns,
                disabled_powers_mask: cfg.disabled_powers_mask,
            },
            deck: DeckRules {
                exhaustion: cfg.deck_exhaustion_mode,
                deadlock: cfg.deadlock_mode,
                connectivity: cfg.connectivity_mode,
                board_modify_scope: cfg.board_modify_scope,
                placement_scope: cfg.placement_scope,
                market: cfg.market_mode,
            },
            avatar,
        })
    }
}
