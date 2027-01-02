use crate::error::{AudienceError, AudienceResult};
use lablife_core::{
    AxisAssignment, AxisId, BoardTopology, ChaptersMode, CharmMode, CommandMode, ConfigKey,
    FreshHexMode, GoalSwapMode, HazardMoveMode, LuckMode, PhilosophyMode, RulesetSpec,
    SanctuaryScope, SideHustleMode, StealthMode,
};
use serde::{Deserialize, Serialize};

/// Canonical Playmat radius (`R = 3`, 37 hexes total).
pub const INFINITE_PLAYMAT_RADIUS: i16 = lablife_core::INFINITE_PLAYMAT_RADIUS;

/// Typed board topology variant decoded from [`RulesetAxes::board`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoardKind {
    Open,
    Playmat18,
}

/// Typed sanctuary slot assignment decoded from [`RulesetAxes::sanctuary_slot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SanctuarySlotKind {
    None,
    KnowHow,
    Luck,
    Philosophy,
}

/// Canonical flat 14-axis `v13` ruleset tuple (`RULESET_SCHEMA_VERSION = 4`) shared across
/// audience CQR scoring, Bayesian surrogates, and lab sweep storage.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RulesetAxes {
    pub board: String,
    pub hazard_move: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fresh_hex: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub goal_swap: String,
    pub sanctuary_slot: String,
    pub sanctuary_mode: String,
    pub luck: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub philosophy_mode: String,
    pub command: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stealth_mode: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub charm_mode: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub chapters_mode: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub side_hustle_mode: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub greed_reinvention: String,
    #[serde(default)]
    pub rules_weight: u8,
    #[serde(default, skip_serializing_if = "is_zero_i16")]
    pub target_offset: i16,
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

/// Validates coupled `DefenseSlot` coherence invariants across `sanctuary_slot`,
/// `sanctuary_mode`, `luck`, and `philosophy_mode`.
pub(crate) fn validate_coupled_axis_invariants(
    axes: &RulesetAxes,
    allow_empty_defaults: bool,
) -> AudienceResult<()> {
    let slot = AxisId::SanctuarySlot
        .normalize_sweep_option(&axes.sanctuary_slot)
        .ok_or_else(|| invalid_axis("sanctuary_slot", &axes.sanctuary_slot))?;

    let is_none_mode =
        axes.sanctuary_mode == "none" || (allow_empty_defaults && axes.sanctuary_mode.is_empty());
    let is_active_mode = AxisId::SanctuaryMode
        .normalize_sweep_option(&axes.sanctuary_mode)
        .is_some();

    let eff_luck = if axes.luck.is_empty() && allow_empty_defaults {
        if slot == "luck" {
            "sanctuary"
        } else {
            AxisId::Luck.rules_default()
        }
    } else {
        AxisId::Luck
            .normalize_option(&axes.luck)
            .ok_or_else(|| invalid_axis("luck", &axes.luck))?
    };

    let eff_phil = if axes.philosophy_mode.is_empty() && allow_empty_defaults {
        if slot == "philosophy" {
            "sanctuary"
        } else {
            AxisId::Philosophy.rules_default()
        }
    } else {
        AxisId::Philosophy
            .normalize_option(&axes.philosophy_mode)
            .ok_or_else(|| invalid_axis("philosophy_mode", &axes.philosophy_mode))?
    };

    if slot == "none" {
        if !is_none_mode {
            return Err(AudienceError::InvalidAxisCombination(format!(
                "sanctuary_slot=none requires sanctuary_mode=none, got {}",
                axes.sanctuary_mode
            )));
        }
    } else if is_none_mode {
        return Err(AudienceError::InvalidAxisCombination(format!(
            "sanctuary_slot={slot} requires a non-none sanctuary_mode"
        )));
    } else if !is_active_mode {
        return Err(invalid_axis("sanctuary_mode", &axes.sanctuary_mode));
    }

    if (slot == "luck") != (eff_luck == "sanctuary") {
        return Err(AudienceError::InvalidAxisCombination(format!(
            "luck={eff_luck} requires matching sanctuary_slot=luck (got {slot})"
        )));
    }
    if (slot == "philosophy") != (eff_phil == "sanctuary") {
        return Err(AudienceError::InvalidAxisCombination(format!(
            "philosophy_mode={eff_phil} requires matching sanctuary_slot=philosophy (got {slot})"
        )));
    }

    Ok(())
}

impl RulesetAxes {
    /// Returns a validated canonical baseline `RulesetAxes` with all 14 fields populated.
    #[must_use]
    pub fn canonical_baseline() -> Self {
        Self {
            board: AxisId::Board.rules_default().to_owned(),
            hazard_move: AxisId::HazardMove.rules_default().to_owned(),
            fresh_hex: AxisId::FreshHex.rules_default().to_owned(),
            goal_swap: AxisId::GoalSwap.rules_default().to_owned(),
            sanctuary_slot: AxisId::SanctuarySlot.rules_default().to_owned(),
            sanctuary_mode: AxisId::SanctuaryMode.rules_default().to_owned(),
            luck: AxisId::Luck.rules_default().to_owned(),
            philosophy_mode: AxisId::Philosophy.rules_default().to_owned(),
            command: AxisId::Command.rules_default().to_owned(),
            stealth_mode: AxisId::Stealth.rules_default().to_owned(),
            charm_mode: AxisId::Charm.rules_default().to_owned(),
            chapters_mode: AxisId::Chapters.rules_default().to_owned(),
            side_hustle_mode: AxisId::SideHustle.rules_default().to_owned(),
            greed_reinvention: AxisId::GreedReinvention.rules_default().to_owned(),
            rules_weight: 0,
            target_offset: 0,
        }
    }

    pub fn board_kind(&self) -> AudienceResult<BoardKind> {
        match AxisId::Board.normalize_sweep_option(&self.board) {
            Some("open") => Ok(BoardKind::Open),
            Some("pm18") => Ok(BoardKind::Playmat18),
            _ => Err(invalid_axis("board", &self.board)),
        }
    }

    pub fn board_topology(&self) -> AudienceResult<BoardTopology> {
        Ok(match self.board_kind()? {
            BoardKind::Open => BoardTopology::Open,
            BoardKind::Playmat18 => BoardTopology::Playmat18,
        })
    }

    pub fn hazard_move_kind(&self) -> AudienceResult<HazardMoveMode> {
        match AxisId::HazardMove.normalize_sweep_option(&self.hazard_move) {
            Some("stop") => Ok(HazardMoveMode::Stop),
            Some("ricochet") => Ok(HazardMoveMode::Ricochet),
            _ => Err(invalid_axis("hazard_move", &self.hazard_move)),
        }
    }

    pub fn fresh_hex_kind(&self) -> AudienceResult<FreshHexMode> {
        let raw = if self.fresh_hex.is_empty() {
            AxisId::FreshHex.rules_default()
        } else {
            &self.fresh_hex
        };
        match AxisId::FreshHex.normalize_sweep_option(raw) {
            Some("off") => Ok(FreshHexMode::Off),
            Some("once-per-turn") => Ok(FreshHexMode::OncePerTurn),
            _ => Err(invalid_axis("fresh_hex", &self.fresh_hex)),
        }
    }

    pub fn goal_swap_kind(&self) -> AudienceResult<GoalSwapMode> {
        let raw = if self.goal_swap.is_empty() {
            AxisId::GoalSwap.rules_default()
        } else {
            &self.goal_swap
        };
        match AxisId::GoalSwap.normalize_sweep_option(raw) {
            Some("blind-top") => Ok(GoalSwapMode::BlindTop),
            Some("draw2-pick1") => Ok(GoalSwapMode::Draw2Pick1),
            Some("draw1-pick-hand") => Ok(GoalSwapMode::Draw1PickHand),
            Some("keep-goal-hand") => Ok(GoalSwapMode::KeepGoalHand),
            _ => Err(invalid_axis("goal_swap", &self.goal_swap)),
        }
    }

    pub fn sanctuary_slot_kind(&self) -> AudienceResult<SanctuarySlotKind> {
        match AxisId::SanctuarySlot.normalize_sweep_option(&self.sanctuary_slot) {
            Some("none") => Ok(SanctuarySlotKind::None),
            Some("know-how") => Ok(SanctuarySlotKind::KnowHow),
            Some("luck") => Ok(SanctuarySlotKind::Luck),
            Some("philosophy") => Ok(SanctuarySlotKind::Philosophy),
            _ => Err(invalid_axis("sanctuary_slot", &self.sanctuary_slot)),
        }
    }

    pub fn sanctuary_mode_kind(&self) -> AudienceResult<Option<SanctuaryScope>> {
        match AxisId::SanctuaryMode.normalize_option(&self.sanctuary_mode) {
            Some("none") => Ok(None),
            Some("self-or-perim") => Ok(Some(SanctuaryScope::SelfOrPerimeter)),
            Some("self-and-perim") => Ok(Some(SanctuaryScope::SelfAndPerimeter)),
            Some("card-only") => Ok(Some(SanctuaryScope::CardOnly)),
            Some("self-or-card") => Ok(Some(SanctuaryScope::SelfOrCard)),
            Some("self-and-card") => Ok(Some(SanctuaryScope::SelfAndCard)),
            _ => Err(invalid_axis("sanctuary_mode", &self.sanctuary_mode)),
        }
    }

    pub fn luck_kind(&self) -> AudienceResult<Option<LuckMode>> {
        match AxisId::Luck.normalize_option(&self.luck) {
            Some("sanctuary") => Ok(None),
            Some("draw3-keep3") => Ok(Some(LuckMode::Draw3Keep3)),
            Some("draw2-keep3") => Ok(Some(LuckMode::Draw2Keep3)),
            Some("replace-hand") => Ok(Some(LuckMode::ReplaceHand)),
            _ => Err(invalid_axis("luck", &self.luck)),
        }
    }

    pub fn philosophy_kind(&self) -> AudienceResult<Option<PhilosophyMode>> {
        let raw = if self.philosophy_mode.is_empty() {
            if self.sanctuary_slot == "philosophy" {
                "sanctuary"
            } else {
                AxisId::Philosophy.rules_default()
            }
        } else {
            &self.philosophy_mode
        };
        match AxisId::Philosophy.normalize_option(raw) {
            Some("sanctuary") => Ok(None),
            Some("discard-blind-top") => Ok(Some(PhilosophyMode::DiscardBlindTop)),
            Some("discard-draw2-pick1") => Ok(Some(PhilosophyMode::DiscardDraw2Pick1)),
            Some("discard-draw1-hand") => Ok(Some(PhilosophyMode::DiscardDraw1Hand)),
            Some("keep-goal-hand") => Ok(Some(PhilosophyMode::KeepGoalHand)),
            _ => Err(invalid_axis("philosophy_mode", &self.philosophy_mode)),
        }
    }

    pub fn command_kind(&self) -> AudienceResult<CommandMode> {
        match AxisId::Command.normalize_sweep_option(&self.command) {
            Some("canon5") => Ok(CommandMode::Canon5),
            Some("canon3") => Ok(CommandMode::Canon3),
            Some("hijack3") => Ok(CommandMode::Hijack3),
            _ => Err(invalid_axis("command", &self.command)),
        }
    }

    pub fn stealth_kind(&self) -> AudienceResult<StealthMode> {
        let raw = if self.stealth_mode.is_empty() {
            AxisId::Stealth.rules_default()
        } else {
            &self.stealth_mode
        };
        match AxisId::Stealth.normalize_sweep_option(raw) {
            Some("white-only") => Ok(StealthMode::WhiteOnly),
            Some("white-or-same-card") => Ok(StealthMode::WhiteOrSameCard),
            Some("same-card-only") => Ok(StealthMode::SameCardOnly),
            Some("local-teleport") => Ok(StealthMode::LocalTeleport),
            _ => Err(invalid_axis("stealth_mode", &self.stealth_mode)),
        }
    }

    pub fn charm_kind(&self) -> AudienceResult<CharmMode> {
        let raw = if self.charm_mode.is_empty() {
            AxisId::Charm.rules_default()
        } else {
            &self.charm_mode
        };
        match AxisId::Charm.normalize_sweep_option(raw) {
            Some("flip-only") => Ok(CharmMode::FlipOnly),
            Some("peek-and-swap") => Ok(CharmMode::PeekAndSwap),
            Some("flip-and-peek") => Ok(CharmMode::FlipAndPeek),
            _ => Err(invalid_axis("charm_mode", &self.charm_mode)),
        }
    }

    pub fn chapters_kind(&self) -> AudienceResult<ChaptersMode> {
        let raw = if self.chapters_mode.is_empty() {
            AxisId::Chapters.rules_default()
        } else {
            &self.chapters_mode
        };
        match AxisId::Chapters.normalize_sweep_option(raw) {
            Some("off") => Ok(ChaptersMode::Off),
            Some("midlife-50") => Ok(ChaptersMode::Midlife50),
            Some("late-twist-66") => Ok(ChaptersMode::LateTwist66),
            Some("three-act-33-66") => Ok(ChaptersMode::ThreeAct3366),
            _ => Err(invalid_axis("chapters_mode", &self.chapters_mode)),
        }
    }

    pub fn side_hustle_kind(&self) -> AudienceResult<SideHustleMode> {
        let raw = if self.side_hustle_mode.is_empty() {
            AxisId::SideHustle.rules_default()
        } else {
            &self.side_hustle_mode
        };
        match AxisId::SideHustle.normalize_sweep_option(raw) {
            Some("off") => Ok(SideHustleMode::Off),
            Some("luck-only") => Ok(SideHustleMode::LuckOnly),
            Some("know-how-only") => Ok(SideHustleMode::KnowHowOnly),
            Some("greed-only") => Ok(SideHustleMode::GreedOnly),
            _ => Err(invalid_axis("side_hustle_mode", &self.side_hustle_mode)),
        }
    }

    /// Validates all 14 axes + coupled `DefenseSlot` invariants and materializes a `RulesetSpec`.
    pub fn validate(&self) -> AudienceResult<RulesetSpec> {
        try_build_ruleset_from_axes(self)
    }

    /// Projects this validated `RulesetAxes` into a normalized `AxisAssignment` covering all 14 axes.
    pub fn to_axis_assignment(&self) -> AudienceResult<AxisAssignment> {
        Ok(try_build_ruleset_from_axes(self)?.to_axis_assignment())
    }

    /// Returns the deterministic branded [`ConfigKey`] for this validated ruleset configuration.
    pub fn semantic_config_key(&self) -> AudienceResult<ConfigKey> {
        Ok(self.to_axis_assignment()?.semantic_key())
    }
}

fn non_baseline(axis: AxisId, raw: &str) -> bool {
    !raw.is_empty() && axis.normalize_option(raw).unwrap_or(raw) != axis.rules_default()
}

/// Counts non-baseline rule modifications across the 14 `v13` axes using canonical
/// [`AxisId::rules_default`] baselines from `lablife-core`.
#[must_use]
pub fn count_rules_weight(a: &RulesetAxes) -> u8 {
    let mut w = 0u8;
    for (axis, raw) in [
        (AxisId::HazardMove, a.hazard_move.as_str()),
        (AxisId::FreshHex, a.fresh_hex.as_str()),
        (AxisId::GoalSwap, a.goal_swap.as_str()),
        (AxisId::SanctuarySlot, a.sanctuary_slot.as_str()),
        (AxisId::Command, a.command.as_str()),
        (AxisId::Stealth, a.stealth_mode.as_str()),
        (AxisId::Charm, a.charm_mode.as_str()),
        (AxisId::Chapters, a.chapters_mode.as_str()),
        (AxisId::SideHustle, a.side_hustle_mode.as_str()),
        (AxisId::GreedReinvention, a.greed_reinvention.as_str()),
    ] {
        if non_baseline(axis, raw) {
            w += 1;
        }
    }
    if a.sanctuary_slot != "none" && non_baseline(AxisId::SanctuaryMode, &a.sanctuary_mode) {
        w += 1;
    }
    if a.sanctuary_slot != "luck" && non_baseline(AxisId::Luck, &a.luck) {
        w += 1;
    }
    if a.sanctuary_slot != "philosophy" && non_baseline(AxisId::Philosophy, &a.philosophy_mode) {
        w += 1;
    }
    w
}

/// Converts a 14-axis `RulesetAxes` tuple into a validated algebraic `RulesetSpec` (`v4`).
pub fn try_build_ruleset_from_axes(axes: &RulesetAxes) -> AudienceResult<RulesetSpec> {
    validate_coupled_axis_invariants(axes, true)?;

    let mut assignment = AxisAssignment::new();
    let default_if_empty = |axis: AxisId, raw: &str| -> AudienceResult<&'static str> {
        let s = if raw.is_empty() {
            axis.rules_default()
        } else {
            raw
        };
        axis.normalize_option(s)
            .ok_or_else(|| invalid_axis(axis.sweep_key(), raw))
    };

    assignment.set(
        AxisId::Board,
        AxisId::Board
            .normalize_sweep_option(&axes.board)
            .ok_or_else(|| invalid_axis("board", &axes.board))?,
    );
    assignment.set(
        AxisId::HazardMove,
        AxisId::HazardMove
            .normalize_sweep_option(&axes.hazard_move)
            .ok_or_else(|| invalid_axis("hazard_move", &axes.hazard_move))?,
    );
    assignment.set(
        AxisId::FreshHex,
        default_if_empty(AxisId::FreshHex, &axes.fresh_hex)?,
    );
    assignment.set(
        AxisId::GoalSwap,
        default_if_empty(AxisId::GoalSwap, &axes.goal_swap)?,
    );
    let slot = AxisId::SanctuarySlot
        .normalize_sweep_option(&axes.sanctuary_slot)
        .ok_or_else(|| invalid_axis("sanctuary_slot", &axes.sanctuary_slot))?;
    assignment.set(AxisId::SanctuarySlot, slot);
    let sm = if axes.sanctuary_mode.is_empty() && slot == "none" {
        "none"
    } else {
        AxisId::SanctuaryMode
            .normalize_option(&axes.sanctuary_mode)
            .ok_or_else(|| invalid_axis("sanctuary_mode", &axes.sanctuary_mode))?
    };
    assignment.set(AxisId::SanctuaryMode, sm);
    let lk = if axes.luck.is_empty() {
        if slot == "luck" {
            "sanctuary"
        } else {
            AxisId::Luck.rules_default()
        }
    } else {
        AxisId::Luck
            .normalize_option(&axes.luck)
            .ok_or_else(|| invalid_axis("luck", &axes.luck))?
    };
    assignment.set(AxisId::Luck, lk);
    let ph = if axes.philosophy_mode.is_empty() {
        if slot == "philosophy" {
            "sanctuary"
        } else {
            AxisId::Philosophy.rules_default()
        }
    } else {
        AxisId::Philosophy
            .normalize_option(&axes.philosophy_mode)
            .ok_or_else(|| invalid_axis("philosophy_mode", &axes.philosophy_mode))?
    };
    assignment.set(AxisId::Philosophy, ph);
    assignment.set(
        AxisId::Command,
        AxisId::Command
            .normalize_sweep_option(&axes.command)
            .ok_or_else(|| invalid_axis("command", &axes.command))?,
    );
    assignment.set(
        AxisId::Stealth,
        default_if_empty(AxisId::Stealth, &axes.stealth_mode)?,
    );
    assignment.set(
        AxisId::Charm,
        default_if_empty(AxisId::Charm, &axes.charm_mode)?,
    );
    assignment.set(
        AxisId::Chapters,
        default_if_empty(AxisId::Chapters, &axes.chapters_mode)?,
    );
    assignment.set(
        AxisId::SideHustle,
        default_if_empty(AxisId::SideHustle, &axes.side_hustle_mode)?,
    );
    assignment.set(
        AxisId::GreedReinvention,
        default_if_empty(AxisId::GreedReinvention, &axes.greed_reinvention)?,
    );

    RulesetSpec::try_from_axis_assignment(&assignment)
        .map_err(|e| AudienceError::InvalidAxisCombination(e.to_string()))
}
