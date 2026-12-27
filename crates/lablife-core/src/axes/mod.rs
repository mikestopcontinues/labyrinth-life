mod catalog;

pub use catalog::canonical_axis_catalog;

use crate::id::{ConfigKey, INFINITE_PLAYMAT_RADIUS};
use crate::ruleset::{
    ChaptersMode, CommandMode, CreativityMode, DeckExhaustionMode, DevianceMode, FaithMode,
    FreshHexMode, GoalSwapMode, HazardMoveMode, KnowHowMode, LuckMode, MarketMode, PlaymatRimMode,
    RulesetConfig, SanctuaryMode, SideHustleMode, TurnOrderMode, TwoPlayerMode, VoidBehavior,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Closed set of canonical ruleset competition/tuning axes.
/// Exhaustive ordering (`AxisId::ALL`) guarantees deterministic semantic keys across Rust & TS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum AxisId {
    Board,
    TurnOrder,
    Hazards,
    VoidRule,
    HazardMove,
    Luck,
    SanctuarySlot,
    SanctuaryMode,
    KnowHowOverride,
    Command,
    DeckExhaustion,
    PowerUse,
    FreshHex,
    GoalSwap,
    Chapters,
    SideHustle,
    GreedReinvention,
    LastLap,
    MidStride,
    Market,
    Creativity,
    Faith,
    TwoPlayerMode,
}

impl AxisId {
    pub const ALL: [Self; 23] = [
        Self::Board,
        Self::TurnOrder,
        Self::Hazards,
        Self::VoidRule,
        Self::HazardMove,
        Self::Luck,
        Self::SanctuarySlot,
        Self::SanctuaryMode,
        Self::KnowHowOverride,
        Self::Command,
        Self::DeckExhaustion,
        Self::PowerUse,
        Self::FreshHex,
        Self::GoalSwap,
        Self::Chapters,
        Self::SideHustle,
        Self::GreedReinvention,
        Self::LastLap,
        Self::MidStride,
        Self::Market,
        Self::Creativity,
        Self::Faith,
        Self::TwoPlayerMode,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Board => "board",
            Self::TurnOrder => "turn-order",
            Self::Hazards => "hazards",
            Self::VoidRule => "void-rule",
            Self::HazardMove => "hazard-move",
            Self::Luck => "luck",
            Self::SanctuarySlot => "sanctuary-slot",
            Self::SanctuaryMode => "sanctuary-mode",
            Self::KnowHowOverride => "know-how-override",
            Self::Command => "command",
            Self::DeckExhaustion => "deck-exhaustion",
            Self::PowerUse => "power-use",
            Self::FreshHex => "fresh-hex",
            Self::GoalSwap => "goal-swap",
            Self::Chapters => "chapters",
            Self::SideHustle => "side-hustle",
            Self::GreedReinvention => "greed-reinvention",
            Self::LastLap => "last-lap",
            Self::MidStride => "mid-stride",
            Self::Market => "market",
            Self::Creativity => "creativity",
            Self::Faith => "faith",
            Self::TwoPlayerMode => "two-player-mode",
        }
    }

    pub const fn short_key(self) -> &'static str {
        match self {
            Self::Board => "bd",
            Self::TurnOrder => "to",
            Self::Hazards => "hz",
            Self::VoidRule => "vr",
            Self::HazardMove => "hm",
            Self::Luck => "lk",
            Self::SanctuarySlot => "ss",
            Self::SanctuaryMode => "sm",
            Self::KnowHowOverride => "kh",
            Self::Command => "cm",
            Self::DeckExhaustion => "de",
            Self::PowerUse => "pu",
            Self::FreshHex => "fh",
            Self::GoalSwap => "gs",
            Self::Chapters => "ch",
            Self::SideHustle => "sh",
            Self::GreedReinvention => "gr",
            Self::LastLap => "ll",
            Self::MidStride => "ms",
            Self::Market => "mk",
            Self::Creativity => "cr",
            Self::Faith => "fa",
            Self::TwoPlayerMode => "tp",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == s || a.short_key() == s)
    }

    pub const fn group(self) -> AxisGroup {
        match self {
            Self::Board => AxisGroup::TablePlaymat,
            Self::TurnOrder | Self::LastLap | Self::MidStride | Self::TwoPlayerMode => {
                AxisGroup::TurnSetup
            }
            Self::Hazards | Self::DeckExhaustion | Self::Chapters | Self::Market => {
                AxisGroup::ScoringEndgame
            }
            Self::VoidRule | Self::HazardMove | Self::FreshHex | Self::GoalSwap => {
                AxisGroup::MovementHazards
            }
            Self::Luck
            | Self::SanctuarySlot
            | Self::SanctuaryMode
            | Self::KnowHowOverride
            | Self::Command
            | Self::PowerUse
            | Self::SideHustle
            | Self::GreedReinvention
            | Self::Creativity
            | Self::Faith => AxisGroup::Powers,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum AxisGroup {
    TurnSetup,
    MovementHazards,
    Powers,
    ScoringEndgame,
    TablePlaymat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AxisGroupMeta {
    pub id: AxisGroup,
    pub label: &'static str,
    pub description: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AxisOptionSpec {
    pub value: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AxisSpec {
    pub id: AxisId,
    pub short_key: &'static str,
    pub group: AxisGroup,
    pub label: &'static str,
    pub description: &'static str,
    pub default_value: &'static str,
    pub options: Vec<AxisOptionSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AxisCatalog {
    pub groups: Vec<AxisGroupMeta>,
    pub axes: Vec<AxisSpec>,
}

/// Ordered map of `AxisId -> value` producing deterministic, self-describing `ConfigKey`s
/// with zero positional `|`-index fragility.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxisAssignment {
    pub values: BTreeMap<AxisId, String>,
}

impl AxisAssignment {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, axis: AxisId, value: impl Into<String>) -> &mut Self {
        self.values.insert(axis, value.into());
        self
    }

    pub fn get(&self, axis: AxisId) -> Option<&str> {
        self.values.get(&axis).map(String::as_str)
    }

    /// Deterministic canonical key folded in exact `AxisId::ALL` order (`"bd=open|to=choice|..."`).
    pub fn semantic_key(&self) -> ConfigKey {
        let mut out = String::new();
        for axis in AxisId::ALL {
            if let Some(val) = self.values.get(&axis) {
                if !out.is_empty() {
                    out.push('|');
                }
                let _ = write!(out, "{}={val}", axis.short_key());
            }
        }
        ConfigKey::from(out)
    }

    /// Parses a self-describing `key=value|...` config key produced by `semantic_key()`.
    pub fn parse_semantic_key(key: &str) -> Result<Self, String> {
        let mut out = Self::new();
        if key.trim().is_empty() {
            return Ok(out);
        }
        for part in key.split('|') {
            let Some((k, v)) = part.split_once('=') else {
                return Err(format!("invalid axis segment '{part}' (expected key=value)"));
            };
            let Some(axis) = AxisId::from_id(k) else {
                return Err(format!("unknown axis key '{k}'"));
            };
            out.set(axis, v);
        }
        Ok(out)
    }

    /// Applies all assigned axes onto a `RulesetConfig` cleanly.
    pub fn apply_to_config(&self, cfg: &mut RulesetConfig) -> Result<(), String> {
        for (&axis, val) in &self.values {
            apply_axis_value(cfg, axis, val)?;
        }
        Ok(())
    }
}

pub fn apply_axis_value(cfg: &mut RulesetConfig, axis: AxisId, value: &str) -> Result<(), String> {
    match axis {
        AxisId::Board => match value {
            "open" => {
                cfg.infinite_playmat = false;
                cfg.board_radius_limit = None;
            }
            "pm9" => {
                cfg.infinite_playmat = true;
                cfg.board_radius_limit = Some(INFINITE_PLAYMAT_RADIUS);
                cfg.playmat_rim_mode = PlaymatRimMode::Half9Loops;
            }
            "pm18" => {
                cfg.infinite_playmat = true;
                cfg.board_radius_limit = Some(INFINITE_PLAYMAT_RADIUS);
                cfg.playmat_rim_mode = PlaymatRimMode::Full18Loops;
            }
            _ => return Err(format!("unknown board value '{value}'")),
        },
        AxisId::TurnOrder => {
            cfg.turn_order_mode = match value {
                "choice" | "choice-per-turn" => TurnOrderMode::ChoicePerTurn,
                "move-first" | "move-then-play" => TurnOrderMode::MoveThenPlay,
                "play-first" | "play-then-move" => TurnOrderMode::PlayThenMove,
                _ => return Err(format!("unknown turn-order value '{value}'")),
            };
        }
        AxisId::Hazards => match value {
            "phys0" => {
                cfg.match_points = 3;
                cfg.mismatch_points = 0;
                cfg.dead_end_penalty = -1;
                cfg.void_points = -1;
            }
            "canon" => {
                cfg.match_points = 2;
                cfg.mismatch_points = -1;
                cfg.dead_end_penalty = -1;
                cfg.void_points = 0;
            }
            _ => return Err(format!("unknown hazards value '{value}'")),
        },
        AxisId::VoidRule => {
            cfg.void_behavior = match value {
                "optional-swap" => VoidBehavior::OptionalSwap,
                "replace-goal" => VoidBehavior::ReplaceGoal,
                "keep-goal" => VoidBehavior::KeepGoal,
                _ => return Err(format!("unknown void-rule value '{value}'")),
            };
        }
        AxisId::HazardMove => {
            cfg.hazard_move_mode = match value {
                "stop" | "stop-on-hazard" => HazardMoveMode::StopOnHazard,
                "ricochet" => HazardMoveMode::Ricochet,
                "ricochet-wall" | "ricochet-walls-stop-void" => {
                    HazardMoveMode::RicochetWallsStopVoid
                }
                _ => return Err(format!("unknown hazard-move value '{value}'")),
            };
        }
        AxisId::Luck => {
            cfg.luck_mode = match value {
                "draw3-keep3" => LuckMode::Draw3Keep3,
                "draw2-keep3" => LuckMode::Draw2Keep3,
                "discard-draw" | "discard-and-draw" => LuckMode::DiscardAndDraw,
                "top-deck-power" => LuckMode::TopDeckPower,
                "sanctuary" => {
                    if cfg.deviance_mode == DevianceMode::Sanctuary {
                        cfg.deviance_mode = DevianceMode::SwapCards;
                    }
                    if cfg.know_how_mode == KnowHowMode::Sanctuary {
                        cfg.know_how_mode = KnowHowMode::RemoveOnly;
                    }
                    LuckMode::Sanctuary
                }
                _ => return Err(format!("unknown luck value '{value}'")),
            };
        }
        AxisId::SanctuarySlot => match value {
            "deviance" => {
                cfg.deviance_mode = DevianceMode::Sanctuary;
                if cfg.know_how_mode == KnowHowMode::Sanctuary {
                    cfg.know_how_mode = KnowHowMode::RemoveOnly;
                }
                if cfg.luck_mode == LuckMode::Sanctuary {
                    cfg.luck_mode = LuckMode::Draw3Keep3;
                }
            }
            "know-how" => {
                cfg.deviance_mode = DevianceMode::SwapCards;
                cfg.know_how_mode = KnowHowMode::Sanctuary;
                if cfg.luck_mode == LuckMode::Sanctuary {
                    cfg.luck_mode = LuckMode::Draw3Keep3;
                }
            }
            "luck" => {
                cfg.deviance_mode = DevianceMode::SwapCards;
                if cfg.know_how_mode == KnowHowMode::Sanctuary {
                    cfg.know_how_mode = KnowHowMode::RemoveOnly;
                }
                cfg.luck_mode = LuckMode::Sanctuary;
            }
            "none" => {
                cfg.deviance_mode = DevianceMode::SwapCards;
                if cfg.know_how_mode == KnowHowMode::Sanctuary {
                    cfg.know_how_mode = KnowHowMode::RemoveOnly;
                }
                if cfg.luck_mode == LuckMode::Sanctuary {
                    cfg.luck_mode = LuckMode::Draw3Keep3;
                }
            }
            _ => return Err(format!("unknown sanctuary-slot value '{value}'")),
        },
        AxisId::SanctuaryMode => {
            cfg.sanctuary_mode = match value {
                "perim-inhab" | "perimeter-and-inhabitants" => {
                    SanctuaryMode::PerimeterAndInhabitants
                }
                "perim-only" | "perimeter-only" => SanctuaryMode::PerimeterOnly,
                "self-or-perim" | "self-or-perimeter" => SanctuaryMode::SelfOrPerimeter,
                "self-and-perim" | "self-and-perimeter" => SanctuaryMode::SelfAndPerimeter,
                "self-only" => SanctuaryMode::SelfOnly,
                _ => return Err(format!("unknown sanctuary-mode value '{value}'")),
            };
        }
        AxisId::KnowHowOverride => match value {
            "remove-only" => {
                if cfg.know_how_mode != KnowHowMode::Sanctuary {
                    cfg.know_how_mode = KnowHowMode::RemoveOnly;
                }
            }
            "remove-and-draw" => {
                if cfg.know_how_mode != KnowHowMode::Sanctuary {
                    cfg.know_how_mode = KnowHowMode::RemoveAndDraw;
                }
            }
            _ => return Err(format!("unknown know-how-override value '{value}'")),
        },
        AxisId::Command => match value {
            "canonical" => {
                cfg.command_mode = CommandMode::Canonical;
                cfg.command_steps = 5;
            }
            "hijack-3" | "hijack3" => {
                cfg.command_mode = CommandMode::HijackScore;
                cfg.command_steps = 3;
            }
            "positional-3" | "pos3" => {
                cfg.command_mode = CommandMode::PositionalOnly;
                cfg.command_steps = 3;
            }
            _ => return Err(format!("unknown command value '{value}'")),
        },
        AxisId::DeckExhaustion => {
            cfg.deck_exhaustion_mode = match value {
                "reshuffle-sd" | "reshuffle-then-sudden-death" => {
                    DeckExhaustionMode::ReshuffleThenSuddenDeath
                }
                "no-reshuffle-sd" | "sudden-death-only" => DeckExhaustionMode::SuddenDeathOnly,
                "reshuffle" | "reshuffle-discard" => DeckExhaustionMode::ReshuffleDiscard,
                _ => return Err(format!("unknown deck-exhaustion value '{value}'")),
            };
        }
        AxisId::PowerUse => {
            cfg.optional_power = match value {
                "mandatory" => false,
                "optional" => true,
                _ => return Err(format!("unknown power-use value '{value}'")),
            };
        }
        AxisId::FreshHex => {
            cfg.fresh_hex_mode = match value {
                "off" => FreshHexMode::Off,
                "once-per-turn" => FreshHexMode::OncePerTurn,
                "exclude-start" | "exclude-turn-start" => FreshHexMode::ExcludeTurnStart,
                _ => return Err(format!("unknown fresh-hex value '{value}'")),
            };
        }
        AxisId::GoalSwap => {
            cfg.goal_swap_mode = match value {
                "blind-top" => GoalSwapMode::BlindTop,
                "draw2-pick1" => GoalSwapMode::Draw2Pick1,
                "crossroads3" => GoalSwapMode::Crossroads3,
                _ => return Err(format!("unknown goal-swap value '{value}'")),
            };
        }
        AxisId::Chapters => {
            cfg.chapters_mode = match value {
                "off" => ChaptersMode::Off,
                "midlife-50" => ChaptersMode::Midlife50,
                "late-twist-66" => ChaptersMode::LateTwist66,
                "three-act-33-66" => ChaptersMode::ThreeAct33_66,
                _ => return Err(format!("unknown chapters value '{value}'")),
            };
        }
        AxisId::SideHustle => {
            cfg.side_hustle_mode = match value {
                "off" => SideHustleMode::Off,
                "luck-only" => SideHustleMode::LuckOnly,
                "know-how-only" => SideHustleMode::KnowHowOnly,
                "greed-only" => SideHustleMode::GreedOnly,
                _ => return Err(format!("unknown side-hustle value '{value}'")),
            };
        }
        AxisId::GreedReinvention => {
            cfg.greed_reinvention = match value {
                "off" | "false" => false,
                "on" | "true" => true,
                _ => return Err(format!("unknown greed-reinvention value '{value}'")),
            };
        }
        AxisId::LastLap => {
            cfg.last_lap_finale = match value {
                "off" | "false" => false,
                "on" | "true" | "earliest-tie" => true,
                _ => return Err(format!("unknown last-lap value '{value}'")),
            };
        }
        AxisId::MidStride => {
            cfg.mid_stride_play = match value {
                "off" | "false" => false,
                "on" | "true" => true,
                _ => return Err(format!("unknown mid-stride value '{value}'")),
            };
        }
        AxisId::Market => {
            cfg.market_mode = match value {
                "blind-deck" => MarketMode::BlindDeck,
                "open-2" | "open2" => MarketMode::Open2,
                "open-3" | "open3" => MarketMode::Open3,
                _ => return Err(format!("unknown market value '{value}'")),
            };
        }
        AxisId::Creativity => {
            cfg.creativity_mode = match value {
                "board-only" => CreativityMode::BoardOnly,
                "board-or-market" => CreativityMode::BoardOrMarket,
                _ => return Err(format!("unknown creativity value '{value}'")),
            };
        }
        AxisId::Faith => {
            cfg.faith_mode = match value {
                "own-goal-only" => FaithMode::OwnGoalOnly,
                "table-goal-fallback" => FaithMode::TableGoalFallback,
                _ => return Err(format!("unknown faith value '{value}'")),
            };
        }
        AxisId::TwoPlayerMode => {
            cfg.two_player_mode = match value {
                "standard" => TwoPlayerMode::Standard,
                "twin-explorers-min" => TwoPlayerMode::TwinExplorersMin,
                "twin-explorers-sum" => TwoPlayerMode::TwinExplorersSum,
                _ => return Err(format!("unknown two-player-mode value '{value}'")),
            };
        }
    }
    Ok(())
}
