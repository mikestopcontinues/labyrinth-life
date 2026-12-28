use crate::error::{AudienceError, AudienceResult};
use lablife_core::{AxisId, BoardModifyScope, RulesetConfig, apply_axis_value, hazard_channels};
use serde::{Deserialize, Serialize};

/// Canonical Playmat radius (`R = 3`, 37 hexes total).
pub const INFINITE_PLAYMAT_RADIUS: i16 = lablife_core::INFINITE_PLAYMAT_RADIUS;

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
    let is_active_mode = AxisId::SanctuaryMode
        .normalize_sweep_option(&axes.sanctuary_mode)
        .is_some();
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
    match AxisId::SanctuarySlot.normalize_sweep_option(&axes.sanctuary_slot) {
        Some("none") => {
            if !is_none_mode {
                return Err(AudienceError::InvalidAxisCombination(format!(
                    "sanctuary_slot=none requires sanctuary_mode=none, got {}",
                    axes.sanctuary_mode
                )));
            }
        }
        Some("know-how" | "deviance" | "luck") => {
            if is_none_mode {
                return Err(AudienceError::InvalidAxisCombination(format!(
                    "sanctuary_slot={} requires a non-none sanctuary_mode",
                    axes.sanctuary_slot
                )));
            }
        }
        _ => return Err(invalid_axis("sanctuary_slot", &axes.sanctuary_slot)),
    }
    let has_open_market = match AxisId::Market.normalize_sweep_option(&axes.market_mode) {
        Some("blind-deck") => false,
        Some("open-2" | "open-3") => true,
        _ => return Err(invalid_axis("market_mode", &axes.market_mode)),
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
    hazard_channels(hazards).ok_or_else(|| invalid_axis("hazards", hazards))
}

/// Resolves the effective Know-How behavior given `sanctuary_slot` and optional `know_how_override`.
pub fn resolve_effective_know_how<'a>(
    sanctuary_slot: &str,
    kh_override: &'a str,
) -> AudienceResult<&'a str> {
    match sanctuary_slot {
        "know-how" => Ok("sanctuary"),
        "none" | "luck" => match AxisId::KnowHowOverride.normalize_option(kh_override) {
            Some("default" | "remove-only") => Ok("remove-only"),
            Some("remove-and-draw") => Ok("remove-and-draw"),
            _ => Err(invalid_axis("know_how_override", kh_override)),
        },
        "deviance" => match AxisId::KnowHowOverride.normalize_option(kh_override) {
            Some("default" | "remove-and-draw") => Ok("remove-and-draw"),
            Some("remove-only") => Ok("remove-only"),
            _ => Err(invalid_axis("know_how_override", kh_override)),
        },
        other => Err(invalid_axis("sanctuary_slot", other)),
    }
}

fn non_baseline(axis: AxisId, raw: &str) -> bool {
    !raw.is_empty() && axis.normalize_option(raw).unwrap_or(raw) != axis.rules_default()
}

/// Counts non-baseline rule modifications in a `RulesetAxes` configuration using canonical
/// [`AxisId::rules_default`] baselines from `lablife-core`.
#[must_use]
pub fn count_rules_weight(a: &RulesetAxes) -> u8 {
    let mut w = 0u8;
    for (axis, raw) in [
        (AxisId::TurnOrder, a.turn_order.as_str()),
        (AxisId::Hazards, a.hazards.as_str()),
        (AxisId::VoidRule, a.void_rule.as_str()),
        (AxisId::HazardMove, a.hazard_move.as_str()),
        (AxisId::SanctuarySlot, a.sanctuary_slot.as_str()),
        (AxisId::Command, a.command.as_str()),
        (AxisId::PowerUse, a.power_use.as_str()),
        (AxisId::FreshHex, a.fresh_hex.as_str()),
        (AxisId::Market, a.market_mode.as_str()),
        (AxisId::Chapters, a.chapters_mode.as_str()),
        (AxisId::SideHustle, a.side_hustle_mode.as_str()),
        (AxisId::GreedReinvention, a.greed_reinvention.as_str()),
        (AxisId::LastLap, a.last_lap_finale.as_str()),
        (AxisId::MidStride, a.mid_stride_play.as_str()),
        (AxisId::Creativity, a.creativity_mode.as_str()),
        (AxisId::Faith, a.faith_mode.as_str()),
        (AxisId::TwoPlayerMode, a.two_player_mode.as_str()),
    ] {
        if non_baseline(axis, raw) {
            w += 1;
        }
    }
    if a.sanctuary_slot != "luck" && non_baseline(AxisId::Luck, &a.luck) {
        w += 1;
    }
    if a.sanctuary_slot != "know-how"
        && (a.know_how_override == "remove-and-draw"
            || (a.sanctuary_slot == "deviance" && a.know_how_override.is_empty()))
    {
        w += 1;
    }
    if non_baseline(AxisId::DeckExhaustion, &a.deck_exhaustion) {
        w += 1;
    }
    if !a.move_steps.is_empty() && a.move_steps != "5" {
        w += 1;
    }
    if a.void_rule == "optional-swap" && non_baseline(AxisId::GoalSwap, &a.goal_swap) {
        w += 1;
    }
    w
}

fn apply_validated_axis(
    cfg: &mut RulesetConfig,
    axis: AxisId,
    raw: &str,
    sweep_only: bool,
) -> AudienceResult<()> {
    let norm = if sweep_only {
        axis.normalize_sweep_option(raw)
    } else {
        axis.normalize_option(raw)
    }
    .ok_or_else(|| invalid_axis(axis.sweep_key(), raw))?;
    apply_axis_value(cfg, axis, norm).map_err(|_| invalid_axis(axis.sweep_key(), raw))
}

/// Converts a `RulesetAxes` tuple into a validated concrete `RulesetConfig` via `lablife-core`.
pub fn try_build_ruleset_from_axes(axes: &RulesetAxes) -> AudienceResult<RulesetConfig> {
    let mut r = RulesetConfig::canonical();
    r.match_points = 3;
    r.board_modify_scope = BoardModifyScope::AnyBoard;

    if !matches!(axes.move_steps.as_str(), "" | "5") {
        return Err(invalid_axis("move_steps", &axes.move_steps));
    }

    for (axis, raw, sweep_only) in [
        (AxisId::Board, axes.board.as_str(), true),
        (AxisId::TurnOrder, axes.turn_order.as_str(), true),
        (AxisId::Hazards, axes.hazards.as_str(), true),
        (AxisId::VoidRule, axes.void_rule.as_str(), true),
        (AxisId::HazardMove, axes.hazard_move.as_str(), true),
        (AxisId::Luck, axes.luck.as_str(), true),
        (AxisId::Command, axes.command.as_str(), true),
        (AxisId::DeckExhaustion, axes.deck_exhaustion.as_str(), false),
        (AxisId::PowerUse, axes.power_use.as_str(), true),
        (AxisId::FreshHex, axes.fresh_hex.as_str(), true),
        (AxisId::GoalSwap, axes.goal_swap.as_str(), true),
        (AxisId::Market, axes.market_mode.as_str(), true),
        (AxisId::Chapters, axes.chapters_mode.as_str(), true),
        (AxisId::SideHustle, axes.side_hustle_mode.as_str(), true),
        (
            AxisId::GreedReinvention,
            axes.greed_reinvention.as_str(),
            true,
        ),
        (AxisId::LastLap, axes.last_lap_finale.as_str(), true),
        (AxisId::MidStride, axes.mid_stride_play.as_str(), true),
        (AxisId::Creativity, axes.creativity_mode.as_str(), true),
        (AxisId::Faith, axes.faith_mode.as_str(), true),
        (AxisId::TwoPlayerMode, axes.two_player_mode.as_str(), true),
    ] {
        apply_validated_axis(&mut r, axis, raw, sweep_only)?;
    }

    validate_coupled_axis_invariants(axes, false)?;

    // Apply coupled Sanctuary × Luck × Know-How × SanctuaryMode in canonical order.
    let saved_luck = r.luck_mode;
    apply_validated_axis(&mut r, AxisId::SanctuarySlot, &axes.sanctuary_slot, true)?;
    if axes.sanctuary_slot != "luck" {
        r.luck_mode = saved_luck;
    }
    if axes.sanctuary_slot != "know-how" {
        apply_validated_axis(
            &mut r,
            AxisId::KnowHowOverride,
            &axes.know_how_override,
            false,
        )?;
    }
    if axes.sanctuary_slot != "none" {
        apply_validated_axis(&mut r, AxisId::SanctuaryMode, &axes.sanctuary_mode, true)?;
    }

    Ok(r)
}
