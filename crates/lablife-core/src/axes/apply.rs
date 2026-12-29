use super::AxisId;
use crate::id::INFINITE_PLAYMAT_RADIUS;
use crate::ruleset::{
    ChaptersMode, CommandMode, CreativityMode, DeckExhaustionMode, DevianceMode, FaithMode,
    FreshHexMode, GoalSwapMode, HazardMoveMode, KnowHowMode, LuckMode, MarketMode, PlaymatRimMode,
    RulesetConfig, SanctuaryMode, SideHustleMode, TurnOrderMode, TwoPlayerMode, VoidBehavior,
};
use thiserror::Error;

/// Typed errors for applying canonical axis values and parsing self-describing `ConfigKey`s.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AxisApplyError {
    #[error("unknown {axis} value '{value}'")]
    UnknownAxisValue { axis: &'static str, value: String },

    #[error("invalid axis segment '{segment}' (expected key=value)")]
    InvalidSemanticSegment { segment: String },

    #[error("unknown axis key '{key}'")]
    UnknownAxisKey { key: String },
}

impl From<AxisApplyError> for String {
    fn from(err: AxisApplyError) -> Self {
        err.to_string()
    }
}

fn unknown_value(axis: AxisId, value: &str) -> AxisApplyError {
    AxisApplyError::UnknownAxisValue {
        axis: axis.id(),
        value: value.to_owned(),
    }
}

/// Canonical `WireRulesetConfig` / `RulesetTunableDefaults` camelCase wire keys owned by an
/// `(AxisId, option_value)` pair. Co-located with [`apply_axis_value`] so `lablife-codegen`
/// derives wire patches directly from `lablife-core` with zero hand-maintained mirror list.
#[must_use]
pub fn axis_owned_wire_keys(axis: AxisId, option_value: &str) -> &'static [&'static str] {
    let norm = axis.normalize_option(option_value).unwrap_or(option_value);
    match axis {
        AxisId::Board => {
            if norm == "open" {
                &["infinitePlaymat", "boardRadiusLimit"]
            } else {
                &["infinitePlaymat", "boardRadiusLimit", "playmatRimMode"]
            }
        }
        AxisId::TurnOrder => &["turnOrderMode"],
        AxisId::Hazards => &["mismatchPoints", "deadEndPenalty", "voidPoints"],
        AxisId::VoidRule => &["voidBehavior"],
        AxisId::HazardMove => &["hazardMoveMode"],
        AxisId::Luck => &["luckMode"],
        AxisId::SanctuarySlot => match norm {
            "deviance" | "none" => &["devianceMode"],
            "know-how" => &["devianceMode", "knowHowMode"],
            "luck" => &["devianceMode", "luckMode"],
            _ => &[],
        },
        AxisId::SanctuaryMode => {
            if norm == "none" {
                &[]
            } else {
                &["sanctuaryMode"]
            }
        }
        AxisId::KnowHowOverride => {
            if norm == "default" {
                &[]
            } else {
                &["knowHowMode"]
            }
        }
        AxisId::Command => &["commandMode", "commandSteps"],
        AxisId::DeckExhaustion => &["deckExhaustionMode"],
        AxisId::PowerUse => &["optionalPower"],
        AxisId::FreshHex => &["freshHexMode"],
        AxisId::GoalSwap => &["goalSwapMode"],
        AxisId::Chapters => &["chaptersMode"],
        AxisId::SideHustle => &["sideHustleMode"],
        AxisId::GreedReinvention => &["greedReinvention"],
        AxisId::LastLap => &["lastLapFinale"],
        AxisId::MidStride => &["midStridePlay"],
        AxisId::Market => &["marketMode"],
        AxisId::Creativity => &["creativityMode"],
        AxisId::Faith => &["faithMode"],
        AxisId::TwoPlayerMode => &["twoPlayerMode"],
    }
}

/// Resolves `(neg_mismatch, neg_dead_end, neg_void)` hazard penalty flags for a `hazards` axis
/// value (accepting both canonical sweep spellings and aliases).
#[must_use]
pub fn hazard_channels(raw: &str) -> Option<(u8, u8, u8)> {
    match AxisId::Hazards.normalize_option(raw)? {
        "canonical" => Some((1, 1, 0)),
        "all-three" => Some((1, 1, 1)),
        "mismatch-only" => Some((1, 0, 0)),
        "physical-only" => Some((0, 1, 1)),
        _ => None,
    }
}

/// Applies a single `(AxisId, value)` assignment onto a `RulesetConfig`, accepting both canonical
/// sweep spellings and registered aliases via [`AxisId::normalize_option`].
pub fn apply_axis_value(
    cfg: &mut RulesetConfig,
    axis: AxisId,
    value: &str,
) -> Result<(), AxisApplyError> {
    let norm = axis
        .normalize_option(value)
        .ok_or_else(|| unknown_value(axis, value))?;

    match axis {
        AxisId::Board => match norm {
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
            _ => return Err(unknown_value(axis, value)),
        },
        AxisId::TurnOrder => {
            cfg.turn_order_mode = match norm {
                "choice" => TurnOrderMode::ChoicePerTurn,
                "move-first" => TurnOrderMode::MoveThenPlay,
                "play-then-move" => TurnOrderMode::PlayThenMove,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::Hazards => {
            let Some((neg_m, neg_d, neg_v)) = hazard_channels(norm) else {
                return Err(unknown_value(axis, value));
            };
            cfg.mismatch_points = -i16::from(neg_m);
            cfg.dead_end_penalty = -i16::from(neg_d);
            cfg.void_points = -i16::from(neg_v);
        }
        AxisId::VoidRule => {
            cfg.void_behavior = match norm {
                "optional-swap" => VoidBehavior::OptionalSwap,
                "auto-replace" => VoidBehavior::ReplaceGoal,
                "keep-goal" => VoidBehavior::KeepGoal,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::HazardMove => {
            cfg.hazard_move_mode = match norm {
                "stop" => HazardMoveMode::StopOnHazard,
                "ricochet" => HazardMoveMode::Ricochet,
                "ricochet-walls-stop-void" => HazardMoveMode::RicochetWallsStopVoid,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::Luck => {
            cfg.luck_mode = match norm {
                "draw3-keep3" => LuckMode::Draw3Keep3,
                "draw2-keep3" => LuckMode::Draw2Keep3,
                "replace-hand" => LuckMode::DiscardAndDraw,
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
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::SanctuarySlot => match norm {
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
            _ => return Err(unknown_value(axis, value)),
        },
        AxisId::SanctuaryMode => match norm {
            "none" => {}
            "perim-inhab" => cfg.sanctuary_mode = SanctuaryMode::PerimeterAndInhabitants,
            "perim-only" => cfg.sanctuary_mode = SanctuaryMode::PerimeterOnly,
            "self-or-perim" => cfg.sanctuary_mode = SanctuaryMode::SelfOrPerimeter,
            "self-and-perim" => cfg.sanctuary_mode = SanctuaryMode::SelfAndPerimeter,
            "self-only" => cfg.sanctuary_mode = SanctuaryMode::SelfOnly,
            _ => return Err(unknown_value(axis, value)),
        },
        AxisId::KnowHowOverride => match norm {
            "default" => {
                if cfg.know_how_mode != KnowHowMode::Sanctuary {
                    cfg.know_how_mode = if cfg.deviance_mode == DevianceMode::Sanctuary {
                        KnowHowMode::RemoveAndDraw
                    } else {
                        KnowHowMode::RemoveOnly
                    };
                }
            }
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
            _ => return Err(unknown_value(axis, value)),
        },
        AxisId::Command => match norm {
            "canon5" => {
                cfg.command_mode = CommandMode::Canonical;
                cfg.command_steps = 5;
            }
            "canon3" => {
                cfg.command_mode = CommandMode::Canonical;
                cfg.command_steps = 3;
            }
            "pos5" => {
                cfg.command_mode = CommandMode::PositionalOnly;
                cfg.command_steps = 5;
            }
            "pos3" => {
                cfg.command_mode = CommandMode::PositionalOnly;
                cfg.command_steps = 3;
            }
            "hijack3" => {
                cfg.command_mode = CommandMode::HijackScore;
                cfg.command_steps = 3;
            }
            _ => return Err(unknown_value(axis, value)),
        },
        AxisId::DeckExhaustion => {
            cfg.deck_exhaustion_mode = match norm {
                "reshuffle" => DeckExhaustionMode::ReshuffleThenSuddenDeath,
                "reshuffle-discard" => DeckExhaustionMode::ReshuffleDiscard,
                "no-reshuffle-sd" | "sudden-death-only" => DeckExhaustionMode::SuddenDeathOnly,
                "no-reshuffle-draw" => DeckExhaustionMode::NoReshuffleDraw,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::PowerUse => {
            cfg.optional_power = match norm {
                "mandatory" => false,
                "optional" => true,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::FreshHex => {
            cfg.fresh_hex_mode = match norm {
                "off" => FreshHexMode::Off,
                "once-per-turn" => FreshHexMode::OncePerTurn,
                "exclude-turn-start" => FreshHexMode::ExcludeTurnStart,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::GoalSwap => {
            cfg.goal_swap_mode = match norm {
                "blind-top" => GoalSwapMode::BlindTop,
                "draw2-pick1" => GoalSwapMode::Draw2Pick1,
                "crossroads3" => GoalSwapMode::Crossroads3,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::Chapters => {
            cfg.chapters_mode = match norm {
                "off" => ChaptersMode::Off,
                "midlife-50" => ChaptersMode::Midlife50,
                "late-twist-66" => ChaptersMode::LateTwist66,
                "three-act-33-66" => ChaptersMode::ThreeAct33_66,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::SideHustle => {
            cfg.side_hustle_mode = match norm {
                "off" => SideHustleMode::Off,
                "luck-only" => SideHustleMode::LuckOnly,
                "know-how-only" => SideHustleMode::KnowHowOnly,
                "greed-only" => SideHustleMode::GreedOnly,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::GreedReinvention => {
            cfg.greed_reinvention = match norm {
                "off" => false,
                "on" => true,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::LastLap => {
            cfg.last_lap_finale = match norm {
                "off" => false,
                "on" => true,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::MidStride => {
            cfg.mid_stride_play = match norm {
                "off" => false,
                "on" => true,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::Market => {
            cfg.market_mode = match norm {
                "blind-deck" => MarketMode::BlindDeck,
                "open-2" => MarketMode::Open2,
                "open-3" => MarketMode::Open3,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::Creativity => {
            cfg.creativity_mode = match norm {
                "board-only" => CreativityMode::BoardOnly,
                "board-or-market" => CreativityMode::BoardOrMarket,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::Faith => {
            cfg.faith_mode = match norm {
                "own-goal-only" => FaithMode::OwnGoalOnly,
                "table-goal-fallback" => FaithMode::TableGoalFallback,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::TwoPlayerMode => {
            cfg.two_player_mode = match norm {
                "standard" => TwoPlayerMode::Standard,
                "twin-explorers-min" => TwoPlayerMode::TwinExplorersMin,
                "twin-explorers-sum" => TwoPlayerMode::TwinExplorersSum,
                _ => return Err(unknown_value(axis, value)),
            };
        }
    }
    Ok(())
}
