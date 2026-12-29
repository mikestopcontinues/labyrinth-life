mod apply;
mod catalog;

pub use apply::{AxisApplyError, apply_axis_value, axis_owned_wire_keys, hazard_channels};
pub use catalog::canonical_axis_catalog;

use crate::id::ConfigKey;
use crate::power::Power;
use crate::ruleset::RulesetConfig;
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

    /// Canonical `snake_case` key matching `RulesetAxes`, `SweepAxes`, `mp-sweep.sqlite`, and `LLLab`.
    pub const fn sweep_key(self) -> &'static str {
        match self {
            Self::Board => "board",
            Self::TurnOrder => "turn_order",
            Self::Hazards => "hazards",
            Self::VoidRule => "void_rule",
            Self::HazardMove => "hazard_move",
            Self::Luck => "luck",
            Self::SanctuarySlot => "sanctuary_slot",
            Self::SanctuaryMode => "sanctuary_mode",
            Self::KnowHowOverride => "know_how_override",
            Self::Command => "command",
            Self::DeckExhaustion => "deck_exhaustion",
            Self::PowerUse => "power_use",
            Self::FreshHex => "fresh_hex",
            Self::GoalSwap => "goal_swap",
            Self::Chapters => "chapters_mode",
            Self::SideHustle => "side_hustle_mode",
            Self::GreedReinvention => "greed_reinvention",
            Self::LastLap => "last_lap_finale",
            Self::MidStride => "mid_stride_play",
            Self::Market => "market_mode",
            Self::Creativity => "creativity_mode",
            Self::Faith => "faith_mode",
            Self::TwoPlayerMode => "two_player_mode",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|a| a.id() == s || a.short_key() == s || a.sweep_key() == s)
    }

    pub fn from_sweep_key(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.sweep_key() == s)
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

    pub const fn sweep_group(self) -> SweepAxisGroup {
        match self {
            Self::Board
            | Self::TurnOrder
            | Self::PowerUse
            | Self::FreshHex
            | Self::MidStride
            | Self::TwoPlayerMode => SweepAxisGroup::Turn,
            Self::Hazards | Self::HazardMove => SweepAxisGroup::Hazards,
            Self::VoidRule | Self::GoalSwap | Self::Market => SweepAxisGroup::Void,
            Self::Luck
            | Self::Command
            | Self::SanctuarySlot
            | Self::SanctuaryMode
            | Self::KnowHowOverride
            | Self::SideHustle
            | Self::GreedReinvention
            | Self::Creativity
            | Self::Faith => SweepAxisGroup::Powers,
            Self::DeckExhaustion | Self::Chapters | Self::LastLap => SweepAxisGroup::Endgame,
        }
    }

    /// True for optional V10/Wave-A/B sweep axes that default cleanly to `rules_default()` when
    /// omitted from a `SweepConfig` or `RulesetAxes` payload.
    pub const fn optional_in_sweep(self) -> bool {
        matches!(
            self,
            Self::PowerUse
                | Self::FreshHex
                | Self::GoalSwap
                | Self::Market
                | Self::Chapters
                | Self::SideHustle
                | Self::GreedReinvention
                | Self::LastLap
                | Self::MidStride
                | Self::Creativity
                | Self::Faith
                | Self::TwoPlayerMode
        )
    }

    /// Canonical baseline value used for printed-rules weight accounting, empty-segment defaults,
    /// and optional sweep-axis initialization.
    pub const fn rules_default(self) -> &'static str {
        match self {
            Self::Board => "open",
            Self::TurnOrder => "move-first",
            Self::Hazards => "canonical",
            Self::VoidRule => "auto-replace",
            Self::HazardMove => "stop",
            Self::Luck => "replace-hand",
            Self::SanctuarySlot | Self::SanctuaryMode => "none",
            Self::KnowHowOverride => "remove-only",
            Self::Command => "canon5",
            Self::DeckExhaustion => "reshuffle",
            Self::PowerUse => "mandatory",
            Self::FreshHex
            | Self::Chapters
            | Self::SideHustle
            | Self::GreedReinvention
            | Self::LastLap
            | Self::MidStride => "off",
            Self::GoalSwap => "blind-top",
            Self::Market => "blind-deck",
            Self::Creativity => "board-only",
            Self::Faith => "own-goal-only",
            Self::TwoPlayerMode => "standard",
        }
    }

    /// Normalizes a canonical option value or documented legacy/URL alias to the canonical sweep
    /// spelling. Returns `None` for unrecognized values.
    #[must_use]
    pub fn normalize_option(self, raw: &str) -> Option<&'static str> {
        match self {
            Self::Board => match raw {
                "open" => Some("open"),
                "pm9" => Some("pm9"),
                "pm18" => Some("pm18"),
                _ => None,
            },
            Self::TurnOrder => match raw {
                "choice" | "choice-per-turn" => Some("choice"),
                "move-first" | "move-then-play" => Some("move-first"),
                "play-then-move" | "play-first" => Some("play-then-move"),
                _ => None,
            },
            Self::Hazards => match raw {
                "physical-only" | "phys0" => Some("physical-only"),
                "canonical" | "canon" => Some("canonical"),
                "mismatch-only" => Some("mismatch-only"),
                "all-three" => Some("all-three"),
                _ => None,
            },
            Self::VoidRule => match raw {
                "optional-swap" => Some("optional-swap"),
                "auto-replace" | "replace-goal" => Some("auto-replace"),
                "keep-goal" => Some("keep-goal"),
                _ => None,
            },
            Self::HazardMove => match raw {
                "stop" | "stop-on-hazard" => Some("stop"),
                "ricochet" => Some("ricochet"),
                "ricochet-walls-stop-void" | "ricochet-wall" => Some("ricochet-walls-stop-void"),
                _ => None,
            },
            Self::Luck => match raw {
                "draw3-keep3" => Some("draw3-keep3"),
                "draw2-keep3" => Some("draw2-keep3"),
                "replace-hand" | "discard-draw" | "discard-and-draw" => Some("replace-hand"),
                "top-deck-power" => Some("top-deck-power"),
                "sanctuary" => Some("sanctuary"),
                _ => None,
            },
            Self::SanctuarySlot => match raw {
                "none" => Some("none"),
                "know-how" => Some("know-how"),
                "luck" => Some("luck"),
                "deviance" => Some("deviance"),
                _ => None,
            },
            Self::SanctuaryMode => match raw {
                "none" => Some("none"),
                "self-only" => Some("self-only"),
                "perim-only" | "perimeter-only" => Some("perim-only"),
                "self-and-perim" | "self-and-perimeter" => Some("self-and-perim"),
                "perim-inhab" | "perimeter-and-inhabitants" => Some("perim-inhab"),
                "self-or-perim" | "self-or-perimeter" => Some("self-or-perim"),
                _ => None,
            },
            Self::KnowHowOverride => match raw {
                "" | "default" => Some("default"),
                "remove-only" => Some("remove-only"),
                "remove-and-draw" => Some("remove-and-draw"),
                _ => None,
            },
            Self::Command => match raw {
                "canon5" | "canonical" => Some("canon5"),
                "canon3" => Some("canon3"),
                "pos5" => Some("pos5"),
                "pos3" | "positional-3" => Some("pos3"),
                "hijack3" | "hijack-3" => Some("hijack3"),
                _ => None,
            },
            Self::DeckExhaustion => match raw {
                "" | "reshuffle" | "reshuffle-sd" | "reshuffle-then-sudden-death" => {
                    Some("reshuffle")
                }
                "reshuffle-discard" => Some("reshuffle-discard"),
                "no-reshuffle-sd" => Some("no-reshuffle-sd"),
                "sudden-death-only" => Some("sudden-death-only"),
                "no-reshuffle-draw" => Some("no-reshuffle-draw"),
                _ => None,
            },
            Self::PowerUse => match raw {
                "" | "mandatory" => Some("mandatory"),
                "optional" => Some("optional"),
                _ => None,
            },
            Self::FreshHex => match raw {
                "" | "off" => Some("off"),
                "once-per-turn" => Some("once-per-turn"),
                "exclude-turn-start" | "exclude-start" => Some("exclude-turn-start"),
                _ => None,
            },
            Self::GoalSwap => match raw {
                "" | "blind-top" => Some("blind-top"),
                "draw2-pick1" => Some("draw2-pick1"),
                "crossroads3" => Some("crossroads3"),
                _ => None,
            },
            Self::Chapters => match raw {
                "" | "off" => Some("off"),
                "midlife-50" => Some("midlife-50"),
                "late-twist-66" => Some("late-twist-66"),
                "three-act-33-66" => Some("three-act-33-66"),
                _ => None,
            },
            Self::SideHustle => match raw {
                "" | "off" => Some("off"),
                "luck-only" => Some("luck-only"),
                "know-how-only" => Some("know-how-only"),
                "greed-only" => Some("greed-only"),
                _ => None,
            },
            Self::GreedReinvention => match raw {
                "" | "off" | "false" => Some("off"),
                "on" | "true" => Some("on"),
                _ => None,
            },
            Self::LastLap => match raw {
                "" | "off" | "false" => Some("off"),
                "on" | "true" | "earliest-tie" => Some("on"),
                _ => None,
            },
            Self::MidStride => match raw {
                "" | "off" | "false" => Some("off"),
                "on" | "true" => Some("on"),
                _ => None,
            },
            Self::Market => match raw {
                "" | "blind-deck" => Some("blind-deck"),
                "open-2" | "open2" => Some("open-2"),
                "open-3" | "open3" => Some("open-3"),
                _ => None,
            },
            Self::Creativity => match raw {
                "" | "board-only" => Some("board-only"),
                "board-or-market" => Some("board-or-market"),
                _ => None,
            },
            Self::Faith => match raw {
                "" | "own-goal-only" => Some("own-goal-only"),
                "table-goal-fallback" => Some("table-goal-fallback"),
                _ => None,
            },
            Self::TwoPlayerMode => match raw {
                "" | "standard" => Some("standard"),
                "twin-explorers-min" => Some("twin-explorers-min"),
                "twin-explorers-sum" => Some("twin-explorers-sum"),
                _ => None,
            },
        }
    }

    /// Returns true if a canonical option value is selectable inside `SweepConfig` grids.
    #[must_use]
    pub fn is_sweep_option(self, canonical: &str) -> bool {
        match self {
            Self::VoidRule => canonical != "keep-goal",
            Self::SanctuaryMode => canonical != "none",
            Self::KnowHowOverride => canonical != "default",
            Self::DeckExhaustion => matches!(canonical, "reshuffle" | "no-reshuffle-sd"),
            Self::Board
            | Self::TurnOrder
            | Self::Hazards
            | Self::HazardMove
            | Self::Luck
            | Self::SanctuarySlot
            | Self::Command
            | Self::PowerUse
            | Self::FreshHex
            | Self::GoalSwap
            | Self::Chapters
            | Self::SideHustle
            | Self::GreedReinvention
            | Self::LastLap
            | Self::MidStride
            | Self::Market
            | Self::Creativity
            | Self::Faith
            | Self::TwoPlayerMode => self.normalize_option(canonical) == Some(canonical),
        }
    }

    /// Normalizes `raw` and checks that the resulting canonical option is valid in `SweepConfig`.
    #[must_use]
    pub fn normalize_sweep_option(self, raw: &str) -> Option<&'static str> {
        let canonical = self.normalize_option(raw)?;
        self.is_sweep_option(canonical).then_some(canonical)
    }

    /// Normalizes `raw` to its canonical option value, falling back to `self.rules_default()`.
    #[must_use]
    pub fn normalize_or_default(self, raw: &str) -> &'static str {
        self.normalize_option(raw)
            .unwrap_or_else(|| self.rules_default())
    }

    /// Canonical `RulesetTunableDefaults` wire keys owned by `(self, option_value)`.
    #[must_use]
    pub fn owned_wire_keys(self, option_value: &str) -> &'static [&'static str] {
        axis_owned_wire_keys(self, option_value)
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum SweepAxisGroup {
    Turn,
    Hazards,
    Void,
    Powers,
    Endgame,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub compact_label: Option<&'static str>,
    pub hint: &'static str,
    pub description: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub vector: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub power_swatch: Option<Power>,
    pub sweep_core: bool,
    pub in_sweep: bool,
    pub aliases: Vec<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AxisSpec {
    pub id: AxisId,
    pub short_key: &'static str,
    pub sweep_key: &'static str,
    pub group: AxisGroup,
    pub sweep_group: SweepAxisGroup,
    pub label: &'static str,
    pub short_label: &'static str,
    pub description: &'static str,
    pub default_value: &'static str,
    pub rules_default: &'static str,
    pub optional_in_sweep: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub power_swatch: Option<Power>,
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
        ConfigKey::from_internal(out)
    }

    /// Parses a typed `ConfigKey` produced by `semantic_key()`.
    pub fn parse_config_key(key: &ConfigKey) -> Result<Self, AxisApplyError> {
        Self::parse_semantic_key(key.as_str())
    }

    /// Parses a self-describing `key=value|...` config key produced by `semantic_key()`.
    pub fn parse_semantic_key(key: &str) -> Result<Self, AxisApplyError> {
        let mut out = Self::new();
        if key.trim().is_empty() {
            return Ok(out);
        }
        for part in key.split('|') {
            let Some((k, v)) = part.split_once('=') else {
                return Err(AxisApplyError::InvalidSemanticSegment {
                    segment: part.to_owned(),
                });
            };
            let Some(axis) = AxisId::from_id(k) else {
                return Err(AxisApplyError::UnknownAxisKey { key: k.to_owned() });
            };
            out.set(axis, v);
        }
        Ok(out)
    }

    /// Applies all assigned axes onto a `RulesetConfig` cleanly.
    pub fn apply_to_config(&self, cfg: &mut RulesetConfig) -> Result<(), AxisApplyError> {
        for (&axis, val) in &self.values {
            apply_axis_value(cfg, axis, val)?;
        }
        Ok(())
    }
}
