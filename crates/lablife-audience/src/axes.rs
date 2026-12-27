use crate::error::{AudienceError, AudienceResult};
use lablife_core::{
    BoardModifyScope, ChaptersMode, CommandMode, CreativityMode, DeckExhaustionMode, DevianceMode,
    FaithMode, FreshHexMode, GoalSwapMode, HazardMoveMode, KnowHowMode, LuckMode, MarketMode,
    PlaymatRimMode, RulesetConfig, SanctuaryMode, SideHustleMode, TurnOrderMode, TwoPlayerMode,
    VoidBehavior,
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
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub market_mode: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub chapters_mode: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub side_hustle_mode: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub greed_reinvention: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub last_lap_finale: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mid_stride_play: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub creativity_mode: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub faith_mode: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub two_player_mode: String,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero_i16(v: &i16) -> bool {
    *v == 0
}

fn invalid_axis(axis: &'static str, value: &str) -> AudienceError {
    AudienceError::InvalidAxisValue {
        axis,
        value: value.to_owned(),
    }
}

/// Validates coupled axis coherence invariants shared by ruleset construction (`allow_empty = false`)
/// and direct CQR feature evaluation (`allow_empty = true`).
pub(crate) fn validate_coupled_axis_invariants(
    axes: &RulesetAxes,
    allow_empty_none_sanctuary_mode: bool,
) -> AudienceResult<()> {
    let is_none_mode = axes.sanctuary_mode == "none"
        || (allow_empty_none_sanctuary_mode && axes.sanctuary_mode.is_empty());
    let is_active_mode = matches!(
        axes.sanctuary_mode.as_str(),
        "perim-only" | "perim-inhab" | "self-and-perim" | "self-only" | "self-or-perim"
    );
    if !is_none_mode && !is_active_mode {
        if axes.sanctuary_slot == "none" && axes.sanctuary_mode.is_empty() {
            return Err(AudienceError::InvalidAxisCombination(
                "sanctuary_slot=none requires sanctuary_mode=none, got ".to_owned(),
            ));
        }
        return Err(invalid_axis("sanctuary_mode", &axes.sanctuary_mode));
    }
    if (axes.sanctuary_slot == "luck") != (axes.luck == "sanctuary") {
        return Err(AudienceError::InvalidAxisCombination(format!(
            "luck={} requires matching sanctuary_slot=luck (got {})",
            axes.luck, axes.sanctuary_slot
        )));
    }
    if axes.sanctuary_slot == "know-how" && !axes.know_how_override.is_empty() {
        return Err(AudienceError::InvalidAxisCombination(format!(
            "sanctuary_slot=know-how cannot set know_how_override={}",
            axes.know_how_override
        )));
    }
    match axes.sanctuary_slot.as_str() {
        "none" => {
            if !is_none_mode {
                return Err(AudienceError::InvalidAxisCombination(format!(
                    "sanctuary_slot=none requires sanctuary_mode=none, got {}",
                    axes.sanctuary_mode
                )));
            }
        }
        "know-how" | "deviance" | "luck" => {
            if is_none_mode {
                return Err(AudienceError::InvalidAxisCombination(format!(
                    "sanctuary_slot={} requires a non-none sanctuary_mode",
                    axes.sanctuary_slot
                )));
            }
        }
        other => return Err(invalid_axis("sanctuary_slot", other)),
    }
    let has_open_market = match axes.market_mode.as_str() {
        "" | "blind-deck" => false,
        "open2" | "open-2" | "open3" | "open-3" => true,
        other => return Err(invalid_axis("market_mode", other)),
    };
    if has_open_market && axes.goal_swap == "crossroads3" {
        return Err(AudienceError::InvalidAxisCombination(
            "OpenMarket (open2/open3) cannot be combined with goal_swap=crossroads3".to_owned(),
        ));
    }
    if !has_open_market && axes.creativity_mode == "board-or-market" {
        return Err(AudienceError::InvalidAxisCombination(
            "creativity_mode=board-or-market requires an active OpenMarket (open2/open3)"
                .to_owned(),
        ));
    }
    Ok(())
}

/// Resolves `(neg_mismatch, neg_dead_end, neg_void)` flags for a `hazards` axis string.
pub fn resolve_hazard_channels(hazards: &str) -> AudienceResult<(u8, u8, u8)> {
    match hazards {
        "canonical" => Ok((1, 1, 0)),
        "all-three" => Ok((1, 1, 1)),
        "mismatch-only" => Ok((1, 0, 0)),
        "physical-only" => Ok((0, 1, 1)),
        other => Err(invalid_axis("hazards", other)),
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
            other => Err(invalid_axis("know_how_override", other)),
        },
        "deviance" => match kh_override {
            "" | "default" | "remove-and-draw" => Ok("remove-and-draw"),
            "remove-only" => Ok("remove-only"),
            other => Err(invalid_axis("know_how_override", other)),
        },
        other => Err(invalid_axis("sanctuary_slot", other)),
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
    if !a.market_mode.is_empty() && a.market_mode != "blind-deck" {
        w += 1;
    }
    if !a.chapters_mode.is_empty() && a.chapters_mode != "off" {
        w += 1;
    }
    if !a.side_hustle_mode.is_empty() && a.side_hustle_mode != "off" {
        w += 1;
    }
    if a.greed_reinvention == "on" {
        w += 1;
    }
    if !a.last_lap_finale.is_empty() && a.last_lap_finale != "off" {
        w += 1;
    }
    if a.mid_stride_play == "on" {
        w += 1;
    }
    if a.creativity_mode == "board-or-market" {
        w += 1;
    }
    if a.faith_mode == "table-goal-fallback" {
        w += 1;
    }
    if !a.two_player_mode.is_empty() && a.two_player_mode != "standard" {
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
        other => Err(invalid_axis("sanctuary_mode", other)),
    }
}

fn parse_non_sanctuary_know_how(
    kh_override: &str,
    default_remove_and_draw: bool,
) -> AudienceResult<KnowHowMode> {
    match kh_override {
        "" => Ok(if default_remove_and_draw {
            KnowHowMode::RemoveAndDraw
        } else {
            KnowHowMode::RemoveOnly
        }),
        "remove-only" => Ok(KnowHowMode::RemoveOnly),
        "remove-and-draw" => Ok(KnowHowMode::RemoveAndDraw),
        other => Err(invalid_axis("know_how_override", other)),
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
        other => return Err(invalid_axis("turn_order", other)),
    };

    let (neg_m, neg_d, neg_v) = resolve_hazard_channels(&axes.hazards)?;
    r.mismatch_points = -i16::from(neg_m);
    r.dead_end_penalty = -i16::from(neg_d);
    r.void_points = -i16::from(neg_v);

    r.void_behavior = match axes.void_rule.as_str() {
        "optional-swap" => VoidBehavior::OptionalSwap,
        "auto-replace" => VoidBehavior::ReplaceGoal,
        other => return Err(invalid_axis("void_rule", other)),
    };

    r.hazard_move_mode = match axes.hazard_move.as_str() {
        "ricochet" => HazardMoveMode::Ricochet,
        "ricochet-walls-stop-void" => HazardMoveMode::RicochetWallsStopVoid,
        "stop" => HazardMoveMode::StopOnHazard,
        other => return Err(invalid_axis("hazard_move", other)),
    };

    r.luck_mode = match axes.luck.as_str() {
        "draw2-keep3" => LuckMode::Draw2Keep3,
        "draw3-keep3" => LuckMode::Draw3Keep3,
        "replace-hand" => LuckMode::DiscardAndDraw,
        "top-deck-power" => LuckMode::TopDeckPower,
        "sanctuary" => LuckMode::Sanctuary,
        other => return Err(invalid_axis("luck", other)),
    };

    match axes.sanctuary_slot.as_str() {
        "know-how" => {
            r.know_how_mode = KnowHowMode::Sanctuary;
            if axes.sanctuary_mode != "none" {
                r.sanctuary_mode = parse_sanctuary_mode(&axes.sanctuary_mode)?;
            }
        }
        "deviance" => {
            r.deviance_mode = DevianceMode::Sanctuary;
            r.know_how_mode = parse_non_sanctuary_know_how(&axes.know_how_override, true)?;
            if axes.sanctuary_mode != "none" {
                r.sanctuary_mode = parse_sanctuary_mode(&axes.sanctuary_mode)?;
            }
        }
        "luck" => {
            r.luck_mode = LuckMode::Sanctuary;
            r.know_how_mode = parse_non_sanctuary_know_how(&axes.know_how_override, false)?;
            if axes.sanctuary_mode != "none" {
                r.sanctuary_mode = parse_sanctuary_mode(&axes.sanctuary_mode)?;
            }
        }
        "none" => {
            r.know_how_mode = parse_non_sanctuary_know_how(&axes.know_how_override, false)?;
        }
        other => return Err(invalid_axis("sanctuary_slot", other)),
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
        other => return Err(invalid_axis("command", other)),
    }

    match axes.deck_exhaustion.as_str() {
        "" | "reshuffle" | "reshuffle-sd" => {}
        "no-reshuffle-sd" => r.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly,
        other => return Err(invalid_axis("deck_exhaustion", other)),
    }

    match axes.move_steps.as_str() {
        "" | "5" => {}
        other => return Err(invalid_axis("move_steps", other)),
    }

    r.optional_power = match axes.power_use.as_str() {
        "" | "mandatory" => false,
        "optional" => true,
        other => return Err(invalid_axis("power_use", other)),
    };

    r.fresh_hex_mode = match axes.fresh_hex.as_str() {
        "" | "off" => FreshHexMode::Off,
        "once-per-turn" => FreshHexMode::OncePerTurn,
        "exclude-turn-start" => FreshHexMode::ExcludeTurnStart,
        other => return Err(invalid_axis("fresh_hex", other)),
    };

    r.goal_swap_mode = match axes.goal_swap.as_str() {
        "" | "blind-top" => GoalSwapMode::BlindTop,
        "draw2-pick1" => GoalSwapMode::Draw2Pick1,
        "crossroads3" => GoalSwapMode::Crossroads3,
        other => return Err(invalid_axis("goal_swap", other)),
    };

    r.market_mode = match axes.market_mode.as_str() {
        "" | "blind-deck" => MarketMode::BlindDeck,
        "open2" | "open-2" => MarketMode::Open2,
        "open3" | "open-3" => MarketMode::Open3,
        other => return Err(invalid_axis("market_mode", other)),
    };

    r.chapters_mode = match axes.chapters_mode.as_str() {
        "" | "off" => ChaptersMode::Off,
        "midlife-50" => ChaptersMode::Midlife50,
        "late-twist-66" => ChaptersMode::LateTwist66,
        "three-act-33-66" => ChaptersMode::ThreeAct33_66,
        other => return Err(invalid_axis("chapters_mode", other)),
    };

    r.side_hustle_mode = match axes.side_hustle_mode.as_str() {
        "" | "off" => SideHustleMode::Off,
        "luck-only" => SideHustleMode::LuckOnly,
        "know-how-only" => SideHustleMode::KnowHowOnly,
        "greed-only" => SideHustleMode::GreedOnly,
        other => return Err(invalid_axis("side_hustle_mode", other)),
    };

    r.greed_reinvention = match axes.greed_reinvention.as_str() {
        "" | "off" => false,
        "on" => true,
        other => return Err(invalid_axis("greed_reinvention", other)),
    };

    r.last_lap_finale = match axes.last_lap_finale.as_str() {
        "" | "off" => false,
        "on" | "earliest-tie" => true,
        other => return Err(invalid_axis("last_lap_finale", other)),
    };

    r.mid_stride_play = match axes.mid_stride_play.as_str() {
        "" | "off" => false,
        "on" => true,
        other => return Err(invalid_axis("mid_stride_play", other)),
    };

    r.creativity_mode = match axes.creativity_mode.as_str() {
        "" | "board-only" => CreativityMode::BoardOnly,
        "board-or-market" => CreativityMode::BoardOrMarket,
        other => return Err(invalid_axis("creativity_mode", other)),
    };

    r.faith_mode = match axes.faith_mode.as_str() {
        "" | "own-goal-only" => FaithMode::OwnGoalOnly,
        "table-goal-fallback" => FaithMode::TableGoalFallback,
        other => return Err(invalid_axis("faith_mode", other)),
    };

    r.two_player_mode = match axes.two_player_mode.as_str() {
        "" | "standard" => TwoPlayerMode::Standard,
        "twin-explorers-min" => TwoPlayerMode::TwinExplorersMin,
        "twin-explorers-sum" => TwoPlayerMode::TwinExplorersSum,
        other => return Err(invalid_axis("two_player_mode", other)),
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
        other => return Err(invalid_axis("board", other)),
    }

    validate_coupled_axis_invariants(axes, false)?;
    Ok(r)
}
