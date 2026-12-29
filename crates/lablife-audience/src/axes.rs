use crate::error::{AudienceError, AudienceResult};
use lablife_core::{
    AxisAssignment, AxisId, BoardModifyScope, CommandMode, ConfigKey, HazardMoveMode, LuckMode,
    MarketMode, RulesetConfig, SanctuaryMode, TurnOrderMode, TwoPlayerMode, VoidBehavior,
    apply_axis_value, hazard_channels,
};
use serde::{Deserialize, Serialize};

/// Canonical Playmat radius (`R = 3`, 37 hexes total).
pub const INFINITE_PLAYMAT_RADIUS: i16 = lablife_core::INFINITE_PLAYMAT_RADIUS;

/// Typed board topology variant decoded from [`RulesetAxes::board`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoardKind {
    Open,
    Playmat9,
    Playmat18,
}

/// Typed sanctuary slot assignment decoded from [`RulesetAxes::sanctuary_slot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SanctuarySlotKind {
    None,
    KnowHow,
    Deviance,
    Luck,
}

/// Typed effective Know-How behavior resolved from `(sanctuary_slot, know_how_override)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectiveKnowHow {
    /// Know-How itself is the Sanctuary slot (canonical key segment `""`).
    Sanctuary,
    /// Know-How removes a tile without drawing (`"remove-only"`).
    RemoveOnly,
    /// Know-How removes a tile and draws a replacement (`"remove-and-draw"`).
    RemoveAndDraw,
}

impl EffectiveKnowHow {
    /// Canonical key/surrogate string representation shared with `lablife-lab` (`""` when Sanctuary).
    #[must_use]
    pub const fn as_key_str(self) -> &'static str {
        match self {
            Self::Sanctuary => "",
            Self::RemoveOnly => "remove-only",
            Self::RemoveAndDraw => "remove-and-draw",
        }
    }
}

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

/// Resolves the effective Know-How behavior given `sanctuary_slot` and optional `know_how_override`,
/// returning `""` when `sanctuary_slot == "know-how"` (matching `lablife-lab`'s canonical key schema).
pub fn resolve_effective_know_how(
    sanctuary_slot: &str,
    kh_override: &str,
) -> AudienceResult<&'static str> {
    let eff = match sanctuary_slot {
        "know-how" => EffectiveKnowHow::Sanctuary,
        "none" | "luck" => match AxisId::KnowHowOverride.normalize_option(kh_override) {
            Some("default" | "remove-only") => EffectiveKnowHow::RemoveOnly,
            Some("remove-and-draw") => EffectiveKnowHow::RemoveAndDraw,
            _ => return Err(invalid_axis("know_how_override", kh_override)),
        },
        "deviance" => match AxisId::KnowHowOverride.normalize_option(kh_override) {
            Some("default" | "remove-and-draw") => EffectiveKnowHow::RemoveAndDraw,
            Some("remove-only") => EffectiveKnowHow::RemoveOnly,
            _ => return Err(invalid_axis("know_how_override", kh_override)),
        },
        other => return Err(invalid_axis("sanctuary_slot", other)),
    };
    Ok(eff.as_key_str())
}

impl RulesetAxes {
    /// Returns a validated canonical baseline `RulesetAxes` with all required fields populated.
    #[must_use]
    pub fn canonical_baseline() -> Self {
        Self {
            board: AxisId::Board.rules_default().to_owned(),
            turn_order: AxisId::TurnOrder.rules_default().to_owned(),
            hazards: AxisId::Hazards.rules_default().to_owned(),
            void_rule: AxisId::VoidRule.rules_default().to_owned(),
            hazard_move: AxisId::HazardMove.rules_default().to_owned(),
            luck: AxisId::Luck.rules_default().to_owned(),
            sanctuary_slot: AxisId::SanctuarySlot.rules_default().to_owned(),
            sanctuary_mode: AxisId::SanctuaryMode.rules_default().to_owned(),
            command: AxisId::Command.rules_default().to_owned(),
            rules_weight: 0,
            know_how_override: String::new(),
            deck_exhaustion: AxisId::DeckExhaustion.rules_default().to_owned(),
            target_offset: 0,
            move_steps: "5".to_owned(),
            power_use: AxisId::PowerUse.rules_default().to_owned(),
            fresh_hex: AxisId::FreshHex.rules_default().to_owned(),
            goal_swap: AxisId::GoalSwap.rules_default().to_owned(),
            market_mode: AxisId::Market.rules_default().to_owned(),
            chapters_mode: AxisId::Chapters.rules_default().to_owned(),
            side_hustle_mode: AxisId::SideHustle.rules_default().to_owned(),
            greed_reinvention: AxisId::GreedReinvention.rules_default().to_owned(),
            last_lap_finale: AxisId::LastLap.rules_default().to_owned(),
            mid_stride_play: AxisId::MidStride.rules_default().to_owned(),
            creativity_mode: AxisId::Creativity.rules_default().to_owned(),
            faith_mode: AxisId::Faith.rules_default().to_owned(),
            two_player_mode: AxisId::TwoPlayerMode.rules_default().to_owned(),
        }
    }

    pub fn board_kind(&self) -> AudienceResult<BoardKind> {
        match AxisId::Board.normalize_sweep_option(&self.board) {
            Some("open") => Ok(BoardKind::Open),
            Some("pm9") => Ok(BoardKind::Playmat9),
            Some("pm18") => Ok(BoardKind::Playmat18),
            _ => Err(invalid_axis("board", &self.board)),
        }
    }

    pub fn turn_order_kind(&self) -> AudienceResult<TurnOrderMode> {
        match AxisId::TurnOrder.normalize_sweep_option(&self.turn_order) {
            Some("choice") => Ok(TurnOrderMode::ChoicePerTurn),
            Some("move-first") => Ok(TurnOrderMode::MoveThenPlay),
            Some("play-then-move") => Ok(TurnOrderMode::PlayThenMove),
            _ => Err(invalid_axis("turn_order", &self.turn_order)),
        }
    }

    pub fn hazard_channels(&self) -> AudienceResult<(u8, u8, u8)> {
        resolve_hazard_channels(&self.hazards)
    }

    pub fn void_rule_kind(&self) -> AudienceResult<VoidBehavior> {
        match AxisId::VoidRule.normalize_option(&self.void_rule) {
            Some("optional-swap") => Ok(VoidBehavior::OptionalSwap),
            Some("auto-replace") => Ok(VoidBehavior::ReplaceGoal),
            Some("keep-goal") => Ok(VoidBehavior::KeepGoal),
            _ => Err(invalid_axis("void_rule", &self.void_rule)),
        }
    }

    pub fn hazard_move_kind(&self) -> AudienceResult<HazardMoveMode> {
        match AxisId::HazardMove.normalize_sweep_option(&self.hazard_move) {
            Some("stop") => Ok(HazardMoveMode::StopOnHazard),
            Some("ricochet") => Ok(HazardMoveMode::Ricochet),
            Some("ricochet-walls-stop-void") => Ok(HazardMoveMode::RicochetWallsStopVoid),
            _ => Err(invalid_axis("hazard_move", &self.hazard_move)),
        }
    }

    pub fn luck_kind(&self) -> AudienceResult<LuckMode> {
        match AxisId::Luck.normalize_sweep_option(&self.luck) {
            Some("draw3-keep3") => Ok(LuckMode::Draw3Keep3),
            Some("draw2-keep3") => Ok(LuckMode::Draw2Keep3),
            Some("replace-hand") => Ok(LuckMode::DiscardAndDraw),
            Some("top-deck-power") => Ok(LuckMode::TopDeckPower),
            Some("sanctuary") => Ok(LuckMode::Sanctuary),
            _ => Err(invalid_axis("luck", &self.luck)),
        }
    }

    pub fn sanctuary_slot_kind(&self) -> AudienceResult<SanctuarySlotKind> {
        match AxisId::SanctuarySlot.normalize_sweep_option(&self.sanctuary_slot) {
            Some("none") => Ok(SanctuarySlotKind::None),
            Some("know-how") => Ok(SanctuarySlotKind::KnowHow),
            Some("deviance") => Ok(SanctuarySlotKind::Deviance),
            Some("luck") => Ok(SanctuarySlotKind::Luck),
            _ => Err(invalid_axis("sanctuary_slot", &self.sanctuary_slot)),
        }
    }

    pub fn sanctuary_mode_kind(&self) -> AudienceResult<Option<SanctuaryMode>> {
        match AxisId::SanctuaryMode.normalize_option(&self.sanctuary_mode) {
            Some("none") => Ok(None),
            Some("self-only") => Ok(Some(SanctuaryMode::SelfOnly)),
            Some("perim-only") => Ok(Some(SanctuaryMode::PerimeterOnly)),
            Some("self-and-perim") => Ok(Some(SanctuaryMode::SelfAndPerimeter)),
            Some("perim-inhab") => Ok(Some(SanctuaryMode::PerimeterAndInhabitants)),
            Some("self-or-perim") => Ok(Some(SanctuaryMode::SelfOrPerimeter)),
            _ => Err(invalid_axis("sanctuary_mode", &self.sanctuary_mode)),
        }
    }

    pub fn effective_know_how(&self) -> AudienceResult<EffectiveKnowHow> {
        match resolve_effective_know_how(&self.sanctuary_slot, &self.know_how_override)? {
            "" => Ok(EffectiveKnowHow::Sanctuary),
            "remove-only" => Ok(EffectiveKnowHow::RemoveOnly),
            "remove-and-draw" => Ok(EffectiveKnowHow::RemoveAndDraw),
            other => Err(invalid_axis("know_how_override", other)),
        }
    }

    pub fn command_kind(&self) -> AudienceResult<(CommandMode, u8)> {
        match AxisId::Command.normalize_sweep_option(&self.command) {
            Some("canon5") => Ok((CommandMode::Canonical, 5)),
            Some("canon3") => Ok((CommandMode::Canonical, 3)),
            Some("pos5") => Ok((CommandMode::PositionalOnly, 5)),
            Some("pos3") => Ok((CommandMode::PositionalOnly, 3)),
            Some("hijack3") => Ok((CommandMode::HijackScore, 3)),
            _ => Err(invalid_axis("command", &self.command)),
        }
    }

    pub fn market_kind(&self) -> AudienceResult<MarketMode> {
        match AxisId::Market.normalize_sweep_option(&self.market_mode) {
            Some("blind-deck") => Ok(MarketMode::BlindDeck),
            Some("open-2") => Ok(MarketMode::Open2),
            Some("open-3") => Ok(MarketMode::Open3),
            _ => Err(invalid_axis("market_mode", &self.market_mode)),
        }
    }

    pub fn two_player_kind(&self) -> AudienceResult<TwoPlayerMode> {
        match AxisId::TwoPlayerMode.normalize_sweep_option(&self.two_player_mode) {
            Some("standard") => Ok(TwoPlayerMode::Standard),
            Some("twin-explorers-min") => Ok(TwoPlayerMode::TwinExplorersMin),
            Some("twin-explorers-sum") => Ok(TwoPlayerMode::TwinExplorersSum),
            _ => Err(invalid_axis("two_player_mode", &self.two_player_mode)),
        }
    }

    /// Validates all axes + coupled coherence invariants and materializes a concrete `RulesetConfig`.
    pub fn validate(&self) -> AudienceResult<RulesetConfig> {
        try_build_ruleset_from_axes(self)
    }

    /// Projects this validated `RulesetAxes` into a normalized `AxisAssignment` covering all 23 axes.
    pub fn to_axis_assignment(&self) -> AudienceResult<AxisAssignment> {
        let _ = try_build_ruleset_from_axes(self)?;
        let mut assignment = AxisAssignment::new();
        for (axis, raw) in [
            (AxisId::Board, self.board.as_str()),
            (AxisId::TurnOrder, self.turn_order.as_str()),
            (AxisId::Hazards, self.hazards.as_str()),
            (AxisId::VoidRule, self.void_rule.as_str()),
            (AxisId::HazardMove, self.hazard_move.as_str()),
            (AxisId::Luck, self.luck.as_str()),
            (AxisId::SanctuarySlot, self.sanctuary_slot.as_str()),
            (AxisId::SanctuaryMode, self.sanctuary_mode.as_str()),
            (AxisId::KnowHowOverride, self.know_how_override.as_str()),
            (AxisId::Command, self.command.as_str()),
            (AxisId::DeckExhaustion, self.deck_exhaustion.as_str()),
            (AxisId::PowerUse, self.power_use.as_str()),
            (AxisId::FreshHex, self.fresh_hex.as_str()),
            (AxisId::GoalSwap, self.goal_swap.as_str()),
            (AxisId::Chapters, self.chapters_mode.as_str()),
            (AxisId::SideHustle, self.side_hustle_mode.as_str()),
            (AxisId::GreedReinvention, self.greed_reinvention.as_str()),
            (AxisId::LastLap, self.last_lap_finale.as_str()),
            (AxisId::MidStride, self.mid_stride_play.as_str()),
            (AxisId::Market, self.market_mode.as_str()),
            (AxisId::Creativity, self.creativity_mode.as_str()),
            (AxisId::Faith, self.faith_mode.as_str()),
            (AxisId::TwoPlayerMode, self.two_player_mode.as_str()),
        ] {
            let norm = axis
                .normalize_option(raw)
                .ok_or_else(|| invalid_axis(axis.sweep_key(), raw))?;
            assignment.set(axis, norm);
        }
        Ok(assignment)
    }

    /// Returns the deterministic branded [`ConfigKey`] for this validated ruleset configuration.
    pub fn semantic_config_key(&self) -> AudienceResult<ConfigKey> {
        Ok(self.to_axis_assignment()?.semantic_key())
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
