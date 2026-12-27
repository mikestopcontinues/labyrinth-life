use crate::error::{AudienceError, AudienceResult};
use lablife_core::{
    BoardModifyScope, CommandMode, DeckExhaustionMode, DevianceMode, FreshHexMode, GoalSwapMode,
    HazardMoveMode, KnowHowMode, LuckMode, PlaymatRimMode, RulesetConfig, SanctuaryMode,
    TurnOrderMode, VoidBehavior,
};
use serde::{Deserialize, Serialize};

/// Canonical Playmat radius (`R = 3`, 37 hexes total).
pub const INFINITE_PLAYMAT_RADIUS: i16 = 3;

/// Canonical flat ruleset axis tuple shared across audience CQR scoring, Bayesian surrogates,
/// and lab sweep storage.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RulesetAxes {
    pub board: String,
    pub turn_order: String,
    pub hazards: String,
    pub void_rule: String,
    pub hazard_move: String,
    pub luck: String,
    pub sanctuary_slot: String,
    pub sanctuary_mode: String,
    pub command: String,
    pub rules_weight: u8,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub know_how_override: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub deck_exhaustion: String,
    #[serde(default, skip_serializing_if = "is_zero_i16")]
    pub target_offset: i16,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub move_steps: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub power_use: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fresh_hex: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub goal_swap: String,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero_i16(v: &i16) -> bool {
    *v == 0
}

/// Resolves `(neg_mismatch, neg_dead_end, neg_void)` flags for a `hazards` axis string.
pub fn resolve_hazard_channels(hazards: &str) -> AudienceResult<(u8, u8, u8)> {
    match hazards {
        "canonical" => Ok((1, 1, 0)),
        "all-three" => Ok((1, 1, 1)),
        "mismatch-only" => Ok((1, 0, 0)),
        "physical-only" => Ok((0, 1, 1)),
        other => Err(AudienceError::InvalidAxisValue {
            axis: "hazards",
            value: other.to_owned(),
        }),
    }
}

/// Resolves the effective Know-How behavior given `sanctuary_slot` and optional `know_how_override`.
pub fn resolve_effective_know_how<'a>(
    sanctuary_slot: &str,
    kh_override: &'a str,
) -> AudienceResult<&'a str> {
    match sanctuary_slot {
        "know-how" => Ok("sanctuary"),
        "none" | "luck" => match kh_override {
            "" | "default" | "remove-only" => Ok("remove-only"),
            "remove-and-draw" => Ok("remove-and-draw"),
            other => Err(AudienceError::InvalidAxisValue {
                axis: "know_how_override",
                value: other.to_owned(),
            }),
        },
        "deviance" => match kh_override {
            "" | "default" | "remove-and-draw" => Ok("remove-and-draw"),
            "remove-only" => Ok("remove-only"),
            other => Err(AudienceError::InvalidAxisValue {
                axis: "know_how_override",
                value: other.to_owned(),
            }),
        },
        other => Err(AudienceError::InvalidAxisValue {
            axis: "sanctuary_slot",
            value: other.to_owned(),
        }),
    }
}

/// Counts non-baseline rule modifications in a `RulesetAxes` configuration.
#[must_use]
pub fn count_rules_weight(a: &RulesetAxes) -> u8 {
    let mut w = 0u8;
    if a.turn_order != "move-first" {
        w += 1;
    }
    if a.hazards != "canonical" {
        w += 1;
    }
    if a.void_rule != "auto-replace" {
        w += 1;
    }
    if a.hazard_move != "stop" {
        w += 1;
    }
    if a.luck != "replace-hand" && a.sanctuary_slot != "luck" {
        w += 1;
    }
    if a.sanctuary_slot != "none" {
        w += 1;
    }
    if a.sanctuary_slot != "know-how"
        && (a.know_how_override == "remove-and-draw"
            || (a.sanctuary_slot == "deviance" && a.know_how_override.is_empty()))
    {
        w += 1;
    }
    if a.command != "canon5" {
        w += 1;
    }
    if a.deck_exhaustion == "no-reshuffle-sd" {
        w += 1;
    }
    if !a.move_steps.is_empty() && a.move_steps != "5" {
        w += 1;
    }
    if a.power_use == "optional" {
        w += 1;
    }
    if !a.fresh_hex.is_empty() && a.fresh_hex != "off" {
        w += 1;
    }
    if a.void_rule == "optional-swap" && !a.goal_swap.is_empty() && a.goal_swap != "blind-top" {
        w += 1;
    }
    w
}

fn parse_sanctuary_mode(mode: &str) -> AudienceResult<SanctuaryMode> {
    match mode {
        "perim-only" => Ok(SanctuaryMode::PerimeterOnly),
        "perim-inhab" => Ok(SanctuaryMode::PerimeterAndInhabitants),
        "self-and-perim" => Ok(SanctuaryMode::SelfAndPerimeter),
        "self-only" => Ok(SanctuaryMode::SelfOnly),
        "self-or-perim" => Ok(SanctuaryMode::SelfOrPerimeter),
        other => Err(AudienceError::InvalidAxisValue {
            axis: "sanctuary_mode",
            value: other.to_owned(),
        }),
    }
}

/// Converts a `RulesetAxes` tuple into a validated concrete `RulesetConfig`.
pub fn try_build_ruleset_from_axes(axes: &RulesetAxes) -> AudienceResult<RulesetConfig> {
    let mut r = RulesetConfig::canonical();
    r.match_points = 3;
    r.board_modify_scope = BoardModifyScope::AnyBoard;

    r.turn_order_mode = match axes.turn_order.as_str() {
        "move-first" => TurnOrderMode::MoveThenPlay,
        "play-then-move" => TurnOrderMode::PlayThenMove,
        "choice" => TurnOrderMode::ChoicePerTurn,
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "turn_order",
                value: other.to_owned(),
            });
        }
    };

    let (neg_m, neg_d, neg_v) = resolve_hazard_channels(&axes.hazards)?;
    r.mismatch_points = -i16::from(neg_m);
    r.dead_end_penalty = -i16::from(neg_d);
    r.void_points = -i16::from(neg_v);

    r.void_behavior = match axes.void_rule.as_str() {
        "optional-swap" => VoidBehavior::OptionalSwap,
        "auto-replace" => VoidBehavior::ReplaceGoal,
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "void_rule",
                value: other.to_owned(),
            });
        }
    };

    r.hazard_move_mode = match axes.hazard_move.as_str() {
        "ricochet" => HazardMoveMode::Ricochet,
        "ricochet-walls-stop-void" => HazardMoveMode::RicochetWallsStopVoid,
        "stop" => HazardMoveMode::StopOnHazard,
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "hazard_move",
                value: other.to_owned(),
            });
        }
    };

    r.luck_mode = match axes.luck.as_str() {
        "draw2-keep3" => LuckMode::Draw2Keep3,
        "draw3-keep3" => LuckMode::Draw3Keep3,
        "replace-hand" => LuckMode::DiscardAndDraw,
        "top-deck-power" => LuckMode::TopDeckPower,
        "sanctuary" => LuckMode::Sanctuary,
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "luck",
                value: other.to_owned(),
            });
        }
    };

    match axes.sanctuary_slot.as_str() {
        "know-how" => {
            if axes.sanctuary_mode == "none" {
                return Err(AudienceError::InvalidAxisCombination(
                    "sanctuary_slot=know-how requires a non-none sanctuary_mode".to_owned(),
                ));
            }
            if !axes.know_how_override.is_empty() {
                return Err(AudienceError::InvalidAxisCombination(format!(
                    "sanctuary_slot=know-how cannot set know_how_override={}",
                    axes.know_how_override
                )));
            }
            r.know_how_mode = KnowHowMode::Sanctuary;
            r.sanctuary_mode = parse_sanctuary_mode(&axes.sanctuary_mode)?;
        }
        "deviance" => {
            if axes.sanctuary_mode == "none" {
                return Err(AudienceError::InvalidAxisCombination(
                    "sanctuary_slot=deviance requires a non-none sanctuary_mode".to_owned(),
                ));
            }
            r.deviance_mode = DevianceMode::Sanctuary;
            r.know_how_mode = match axes.know_how_override.as_str() {
                "remove-only" => KnowHowMode::RemoveOnly,
                "" | "remove-and-draw" => KnowHowMode::RemoveAndDraw,
                other => {
                    return Err(AudienceError::InvalidAxisValue {
                        axis: "know_how_override",
                        value: other.to_owned(),
                    });
                }
            };
            r.sanctuary_mode = parse_sanctuary_mode(&axes.sanctuary_mode)?;
        }
        "luck" => {
            if axes.sanctuary_mode == "none" {
                return Err(AudienceError::InvalidAxisCombination(
                    "sanctuary_slot=luck requires a non-none sanctuary_mode".to_owned(),
                ));
            }
            if axes.luck != "sanctuary" {
                return Err(AudienceError::InvalidAxisCombination(format!(
                    "sanctuary_slot=luck requires luck=sanctuary, got {}",
                    axes.luck
                )));
            }
            r.luck_mode = LuckMode::Sanctuary;
            r.know_how_mode = match axes.know_how_override.as_str() {
                "" | "remove-only" => KnowHowMode::RemoveOnly,
                "remove-and-draw" => KnowHowMode::RemoveAndDraw,
                other => {
                    return Err(AudienceError::InvalidAxisValue {
                        axis: "know_how_override",
                        value: other.to_owned(),
                    });
                }
            };
            r.sanctuary_mode = parse_sanctuary_mode(&axes.sanctuary_mode)?;
        }
        "none" => {
            if axes.sanctuary_mode != "none" {
                return Err(AudienceError::InvalidAxisCombination(format!(
                    "sanctuary_slot=none requires sanctuary_mode=none, got {}",
                    axes.sanctuary_mode
                )));
            }
            r.know_how_mode = match axes.know_how_override.as_str() {
                "" | "remove-only" => KnowHowMode::RemoveOnly,
                "remove-and-draw" => KnowHowMode::RemoveAndDraw,
                other => {
                    return Err(AudienceError::InvalidAxisValue {
                        axis: "know_how_override",
                        value: other.to_owned(),
                    });
                }
            };
        }
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "sanctuary_slot",
                value: other.to_owned(),
            });
        }
    }

    match axes.command.as_str() {
        "canon5" => r.command_steps = 5,
        "canon3" => r.command_steps = 3,
        "pos3" => {
            r.command_mode = CommandMode::PositionalOnly;
            r.command_steps = 3;
        }
        "pos5" => {
            r.command_mode = CommandMode::PositionalOnly;
            r.command_steps = 5;
        }
        "hijack3" => {
            r.command_mode = CommandMode::HijackScore;
            r.command_steps = 3;
        }
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "command",
                value: other.to_owned(),
            });
        }
    }

    match axes.deck_exhaustion.as_str() {
        "" | "reshuffle" | "reshuffle-sd" => {}
        "no-reshuffle-sd" => r.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly,
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "deck_exhaustion",
                value: other.to_owned(),
            });
        }
    }

    match axes.move_steps.as_str() {
        "" | "5" => {}
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "move_steps",
                value: other.to_owned(),
            });
        }
    }

    r.optional_power = match axes.power_use.as_str() {
        "" | "mandatory" => false,
        "optional" => true,
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "power_use",
                value: other.to_owned(),
            });
        }
    };

    r.fresh_hex_mode = match axes.fresh_hex.as_str() {
        "" | "off" => FreshHexMode::Off,
        "once-per-turn" => FreshHexMode::OncePerTurn,
        "exclude-turn-start" => FreshHexMode::ExcludeTurnStart,
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "fresh_hex",
                value: other.to_owned(),
            });
        }
    };

    r.goal_swap_mode = match axes.goal_swap.as_str() {
        "" | "blind-top" => GoalSwapMode::BlindTop,
        "draw2-pick1" => GoalSwapMode::Draw2Pick1,
        "crossroads3" => GoalSwapMode::Crossroads3,
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "goal_swap",
                value: other.to_owned(),
            });
        }
    };

    match axes.board.as_str() {
        "open" => {}
        "pm9" => {
            r.infinite_playmat = true;
            r.board_radius_limit = Some(INFINITE_PLAYMAT_RADIUS);
            r.playmat_rim_mode = PlaymatRimMode::Half9Loops;
        }
        "pm18" => {
            r.infinite_playmat = true;
            r.board_radius_limit = Some(INFINITE_PLAYMAT_RADIUS);
            r.playmat_rim_mode = PlaymatRimMode::Full18Loops;
        }
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "board",
                value: other.to_owned(),
            });
        }
    }

    Ok(r)
}
