use super::AxisId;
use crate::ruleset::{
    BoardTopology, ChaptersMode, CharmMode, CommandMode, DefenseSlot, FreshHexMode, GoalSwapMode,
    HazardMoveMode, LuckMode, PhilosophyMode, RulesetSpec, SanctuaryScope, SideHustleMode,
    StealthMode,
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

/// Top-level `RulesetSpec` camelCase field names owned by `axis`.
#[must_use]
pub const fn axis_owned_spec_keys(axis: AxisId) -> &'static [&'static str] {
    match axis {
        AxisId::Board => &["board"],
        AxisId::HazardMove => &["hazardMove"],
        AxisId::FreshHex => &["freshHex"],
        AxisId::GoalSwap => &["goalSwap"],
        AxisId::SanctuarySlot | AxisId::SanctuaryMode | AxisId::Luck | AxisId::Philosophy => {
            &["defense"]
        }
        AxisId::Command => &["command"],
        AxisId::Stealth => &["stealth"],
        AxisId::Charm => &["charm"],
        AxisId::Chapters => &["chapters"],
        AxisId::SideHustle => &["sideHustle"],
        AxisId::GreedReinvention => &["greedReinvention"],
    }
}

fn parse_scope(value: &str) -> Result<SanctuaryScope, AxisApplyError> {
    match value {
        "self-or-perim" => Ok(SanctuaryScope::SelfOrPerimeter),
        "self-and-perim" => Ok(SanctuaryScope::SelfAndPerimeter),
        "card-only" => Ok(SanctuaryScope::CardOnly),
        "self-or-card" => Ok(SanctuaryScope::SelfOrCard),
        "self-and-card" => Ok(SanctuaryScope::SelfAndCard),
        _ => Err(unknown_value(AxisId::SanctuaryMode, value)),
    }
}

/// Applies a single `(AxisId, value)` assignment onto an algebraic `RulesetSpec`, preserving
/// `DefenseSlot` invariants by construction.
pub fn apply_axis_value(
    spec: &mut RulesetSpec,
    axis: AxisId,
    value: &str,
) -> Result<(), AxisApplyError> {
    let norm = axis
        .normalize_option(value)
        .ok_or_else(|| unknown_value(axis, value))?;

    match axis {
        AxisId::Board => {
            spec.board = match norm {
                "open" => BoardTopology::Open,
                "pm18" => BoardTopology::Playmat18,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::HazardMove => {
            spec.hazard_move = match norm {
                "stop" => HazardMoveMode::Stop,
                "ricochet" => HazardMoveMode::Ricochet,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::FreshHex => {
            spec.fresh_hex = match norm {
                "off" => FreshHexMode::Off,
                "once-per-turn" => FreshHexMode::OncePerTurn,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::GoalSwap => {
            spec.goal_swap = match norm {
                "blind-top" => GoalSwapMode::BlindTop,
                "draw2-pick1" => GoalSwapMode::Draw2Pick1,
                "draw1-pick-hand" => GoalSwapMode::Draw1PickHand,
                "keep-goal-hand" => GoalSwapMode::KeepGoalHand,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::SanctuarySlot => {
            let scope = spec.defense.sanctuary_scope().unwrap_or_default();
            let luck = spec.defense.luck_mode().unwrap_or_default();
            let philosophy = spec.defense.philosophy_mode().unwrap_or_default();
            spec.defense = match norm {
                "none" => DefenseSlot::None { luck, philosophy },
                "know-how" => DefenseSlot::KnowHow {
                    sanctuary: scope,
                    luck,
                    philosophy,
                },
                "luck" => DefenseSlot::Luck {
                    sanctuary: scope,
                    philosophy,
                },
                "philosophy" => DefenseSlot::Philosophy {
                    sanctuary: scope,
                    luck,
                },
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::SanctuaryMode => {
            if norm == "none" {
                let luck = spec.defense.luck_mode().unwrap_or_default();
                let philosophy = spec.defense.philosophy_mode().unwrap_or_default();
                spec.defense = DefenseSlot::None { luck, philosophy };
            } else {
                let scope = parse_scope(norm)?;
                spec.defense = match spec.defense {
                    DefenseSlot::None { luck, philosophy }
                    | DefenseSlot::KnowHow {
                        luck, philosophy, ..
                    } => DefenseSlot::KnowHow {
                        sanctuary: scope,
                        luck,
                        philosophy,
                    },
                    DefenseSlot::Luck { philosophy, .. } => DefenseSlot::Luck {
                        sanctuary: scope,
                        philosophy,
                    },
                    DefenseSlot::Philosophy { luck, .. } => DefenseSlot::Philosophy {
                        sanctuary: scope,
                        luck,
                    },
                };
            }
        }
        AxisId::Luck => match norm {
            "sanctuary" => {
                let scope = spec.defense.sanctuary_scope().unwrap_or_default();
                let philosophy = spec.defense.philosophy_mode().unwrap_or_default();
                spec.defense = DefenseSlot::Luck {
                    sanctuary: scope,
                    philosophy,
                };
            }
            "draw3-keep3" | "draw2-keep3" | "replace-hand" => {
                let new_luck = match norm {
                    "draw3-keep3" => LuckMode::Draw3Keep3,
                    "draw2-keep3" => LuckMode::Draw2Keep3,
                    "replace-hand" => LuckMode::ReplaceHand,
                    _ => return Err(unknown_value(axis, value)),
                };
                spec.defense = match spec.defense {
                    DefenseSlot::None { philosophy, .. } => DefenseSlot::None {
                        luck: new_luck,
                        philosophy,
                    },
                    DefenseSlot::KnowHow {
                        sanctuary,
                        philosophy,
                        ..
                    }
                    | DefenseSlot::Luck {
                        sanctuary,
                        philosophy,
                    } => DefenseSlot::KnowHow {
                        sanctuary,
                        luck: new_luck,
                        philosophy,
                    },
                    DefenseSlot::Philosophy { sanctuary, .. } => DefenseSlot::Philosophy {
                        sanctuary,
                        luck: new_luck,
                    },
                };
            }
            _ => return Err(unknown_value(axis, value)),
        },
        AxisId::Philosophy => match norm {
            "sanctuary" => {
                let scope = spec.defense.sanctuary_scope().unwrap_or_default();
                let luck = spec.defense.luck_mode().unwrap_or_default();
                spec.defense = DefenseSlot::Philosophy {
                    sanctuary: scope,
                    luck,
                };
            }
            "discard-blind-top"
            | "discard-draw2-pick1"
            | "discard-draw1-hand"
            | "keep-goal-hand" => {
                let new_phil = match norm {
                    "discard-blind-top" => PhilosophyMode::DiscardBlindTop,
                    "discard-draw2-pick1" => PhilosophyMode::DiscardDraw2Pick1,
                    "discard-draw1-hand" => PhilosophyMode::DiscardDraw1Hand,
                    "keep-goal-hand" => PhilosophyMode::KeepGoalHand,
                    _ => return Err(unknown_value(axis, value)),
                };
                spec.defense = match spec.defense {
                    DefenseSlot::None { luck, .. } => DefenseSlot::None {
                        luck,
                        philosophy: new_phil,
                    },
                    DefenseSlot::KnowHow {
                        sanctuary, luck, ..
                    }
                    | DefenseSlot::Philosophy { sanctuary, luck } => DefenseSlot::KnowHow {
                        sanctuary,
                        luck,
                        philosophy: new_phil,
                    },
                    DefenseSlot::Luck { sanctuary, .. } => DefenseSlot::Luck {
                        sanctuary,
                        philosophy: new_phil,
                    },
                };
            }
            _ => return Err(unknown_value(axis, value)),
        },
        AxisId::Command => {
            spec.command = match norm {
                "canon5" => CommandMode::Canon5,
                "canon3" => CommandMode::Canon3,
                "hijack3" => CommandMode::Hijack3,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::Stealth => {
            spec.stealth = match norm {
                "white-only" => StealthMode::WhiteOnly,
                "white-or-same-card" => StealthMode::WhiteOrSameCard,
                "same-card-only" => StealthMode::SameCardOnly,
                "local-teleport" => StealthMode::LocalTeleport,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::Charm => {
            spec.charm = match norm {
                "flip-only" => CharmMode::FlipOnly,
                "peek-and-swap" => CharmMode::PeekAndSwap,
                "flip-and-peek" => CharmMode::FlipAndPeek,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::Chapters => {
            spec.chapters = match norm {
                "off" => ChaptersMode::Off,
                "midlife-50" => ChaptersMode::Midlife50,
                "late-twist-66" => ChaptersMode::LateTwist66,
                "three-act-33-66" => ChaptersMode::ThreeAct3366,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::SideHustle => {
            spec.side_hustle = match norm {
                "off" => SideHustleMode::Off,
                "luck-only" => SideHustleMode::LuckOnly,
                "know-how-only" => SideHustleMode::KnowHowOnly,
                "greed-only" => SideHustleMode::GreedOnly,
                _ => return Err(unknown_value(axis, value)),
            };
        }
        AxisId::GreedReinvention => {
            spec.greed_reinvention = match norm {
                "on" => true,
                "off" => false,
                _ => return Err(unknown_value(axis, value)),
            };
        }
    }
    Ok(())
}
