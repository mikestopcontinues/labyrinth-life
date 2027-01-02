mod apply;
mod catalog;

pub use apply::{AxisApplyError, apply_axis_value, axis_owned_spec_keys};
pub use catalog::canonical_axis_catalog;

use crate::id::ConfigKey;
use crate::power::Power;
use crate::ruleset::RulesetSpec;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Closed set of the 14 canonical `v13` ruleset axes (`RULESET_SCHEMA_VERSION = 4`).
/// Exhaustive ordering (`AxisId::ALL`) guarantees deterministic semantic keys across Rust & TS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum AxisId {
    Board,
    HazardMove,
    FreshHex,
    GoalSwap,
    SanctuarySlot,
    SanctuaryMode,
    Luck,
    Philosophy,
    Command,
    Stealth,
    Charm,
    Chapters,
    SideHustle,
    GreedReinvention,
}

impl AxisId {
    pub const ALL: [Self; 14] = [
        Self::Board,
        Self::HazardMove,
        Self::FreshHex,
        Self::GoalSwap,
        Self::SanctuarySlot,
        Self::SanctuaryMode,
        Self::Luck,
        Self::Philosophy,
        Self::Command,
        Self::Stealth,
        Self::Charm,
        Self::Chapters,
        Self::SideHustle,
        Self::GreedReinvention,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Board => "board",
            Self::HazardMove => "hazard-move",
            Self::FreshHex => "fresh-hex",
            Self::GoalSwap => "goal-swap",
            Self::SanctuarySlot => "sanctuary-slot",
            Self::SanctuaryMode => "sanctuary-mode",
            Self::Luck => "luck",
            Self::Philosophy => "philosophy",
            Self::Command => "command",
            Self::Stealth => "stealth",
            Self::Charm => "charm",
            Self::Chapters => "chapters",
            Self::SideHustle => "side-hustle",
            Self::GreedReinvention => "greed-reinvention",
        }
    }

    pub const fn short_key(self) -> &'static str {
        match self {
            Self::Board => "bd",
            Self::HazardMove => "hm",
            Self::FreshHex => "fh",
            Self::GoalSwap => "gs",
            Self::SanctuarySlot => "ss",
            Self::SanctuaryMode => "sm",
            Self::Luck => "lk",
            Self::Philosophy => "ph",
            Self::Command => "cm",
            Self::Stealth => "st",
            Self::Charm => "ca",
            Self::Chapters => "ch",
            Self::SideHustle => "sh",
            Self::GreedReinvention => "gr",
        }
    }

    /// Canonical `snake_case` key matching `RulesetAxes`, `SweepAxes`, `mp-sweep.sqlite`, and `LLLab`.
    pub const fn sweep_key(self) -> &'static str {
        match self {
            Self::Board => "board",
            Self::HazardMove => "hazard_move",
            Self::FreshHex => "fresh_hex",
            Self::GoalSwap => "goal_swap",
            Self::SanctuarySlot => "sanctuary_slot",
            Self::SanctuaryMode => "sanctuary_mode",
            Self::Luck => "luck",
            Self::Philosophy => "philosophy_mode",
            Self::Command => "command",
            Self::Stealth => "stealth_mode",
            Self::Charm => "charm_mode",
            Self::Chapters => "chapters_mode",
            Self::SideHustle => "side_hustle_mode",
            Self::GreedReinvention => "greed_reinvention",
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
            Self::HazardMove | Self::FreshHex | Self::GoalSwap => AxisGroup::MovementHazards,
            Self::Chapters => AxisGroup::ScoringEndgame,
            Self::SanctuarySlot
            | Self::SanctuaryMode
            | Self::Luck
            | Self::Philosophy
            | Self::Command
            | Self::Stealth
            | Self::Charm
            | Self::SideHustle
            | Self::GreedReinvention => AxisGroup::Powers,
        }
    }

    pub const fn sweep_group(self) -> SweepAxisGroup {
        match self {
            Self::Board | Self::FreshHex => SweepAxisGroup::Turn,
            Self::HazardMove => SweepAxisGroup::Hazards,
            Self::GoalSwap => SweepAxisGroup::Void,
            Self::SanctuarySlot
            | Self::SanctuaryMode
            | Self::Luck
            | Self::Philosophy
            | Self::Command
            | Self::Stealth
            | Self::Charm
            | Self::SideHustle
            | Self::GreedReinvention => SweepAxisGroup::Powers,
            Self::Chapters => SweepAxisGroup::Endgame,
        }
    }

    /// True for optional expansion axes that default to `rules_default()` when omitted.
    pub const fn optional_in_sweep(self) -> bool {
        matches!(
            self,
            Self::FreshHex
                | Self::GoalSwap
                | Self::Philosophy
                | Self::Stealth
                | Self::Charm
                | Self::Chapters
                | Self::SideHustle
                | Self::GreedReinvention
        )
    }

    /// Canonical baseline matching [`RulesetSpec::canonical()`] verbatim.
    pub const fn rules_default(self) -> &'static str {
        match self {
            Self::Board => "open",
            Self::HazardMove => "stop",
            Self::FreshHex | Self::Chapters | Self::SideHustle => "off",
            Self::GoalSwap => "draw2-pick1",
            Self::SanctuarySlot => "know-how",
            Self::SanctuaryMode => "self-or-perim",
            Self::Luck => "draw3-keep3",
            Self::Philosophy => "discard-blind-top",
            Self::Command => "hijack3",
            Self::Stealth => "white-only",
            Self::Charm => "flip-only",
            Self::GreedReinvention => "on",
        }
    }

    /// Strict canonical normalization for v4 options (zero retired/dead aliases).
    #[must_use]
    pub fn normalize_option(self, raw: &str) -> Option<&'static str> {
        match self {
            Self::Board => match raw {
                "open" => Some("open"),
                "pm18" => Some("pm18"),
                _ => None,
            },
            Self::HazardMove => match raw {
                "stop" => Some("stop"),
                "ricochet" => Some("ricochet"),
                _ => None,
            },
            Self::FreshHex => match raw {
                "off" => Some("off"),
                "once-per-turn" => Some("once-per-turn"),
                _ => None,
            },
            Self::GoalSwap => match raw {
                "blind-top" => Some("blind-top"),
                "draw2-pick1" => Some("draw2-pick1"),
                "draw1-pick-hand" => Some("draw1-pick-hand"),
                "keep-goal-hand" => Some("keep-goal-hand"),
                _ => None,
            },
            Self::SanctuarySlot => match raw {
                "none" => Some("none"),
                "know-how" => Some("know-how"),
                "luck" => Some("luck"),
                "philosophy" => Some("philosophy"),
                _ => None,
            },
            Self::SanctuaryMode => match raw {
                "none" => Some("none"),
                "self-or-perim" | "self-or-perimeter" => Some("self-or-perim"),
                "self-and-perim" | "self-and-perimeter" => Some("self-and-perim"),
                "card-only" => Some("card-only"),
                "self-or-card" => Some("self-or-card"),
                "self-and-card" => Some("self-and-card"),
                _ => None,
            },
            Self::Luck => match raw {
                "draw3-keep3" => Some("draw3-keep3"),
                "draw2-keep3" => Some("draw2-keep3"),
                "replace-hand" => Some("replace-hand"),
                "sanctuary" => Some("sanctuary"),
                _ => None,
            },
            Self::Philosophy => match raw {
                "discard-blind-top" => Some("discard-blind-top"),
                "discard-draw2-pick1" => Some("discard-draw2-pick1"),
                "discard-draw1-hand" => Some("discard-draw1-hand"),
                "keep-goal-hand" => Some("keep-goal-hand"),
                "sanctuary" => Some("sanctuary"),
                _ => None,
            },
            Self::Command => match raw {
                "canon5" => Some("canon5"),
                "canon3" => Some("canon3"),
                "hijack3" => Some("hijack3"),
                _ => None,
            },
            Self::Stealth => match raw {
                "white-only" => Some("white-only"),
                "white-or-same-card" => Some("white-or-same-card"),
                "same-card-only" => Some("same-card-only"),
                "local-teleport" => Some("local-teleport"),
                _ => None,
            },
            Self::Charm => match raw {
                "flip-only" => Some("flip-only"),
                "peek-and-swap" => Some("peek-and-swap"),
                "flip-and-peek" => Some("flip-and-peek"),
                _ => None,
            },
            Self::Chapters => match raw {
                "off" => Some("off"),
                "midlife-50" => Some("midlife-50"),
                "late-twist-66" => Some("late-twist-66"),
                "three-act-33-66" => Some("three-act-33-66"),
                _ => None,
            },
            Self::SideHustle => match raw {
                "off" => Some("off"),
                "luck-only" => Some("luck-only"),
                "know-how-only" => Some("know-how-only"),
                "greed-only" => Some("greed-only"),
                _ => None,
            },
            Self::GreedReinvention => match raw {
                "off" | "false" => Some("off"),
                "on" | "true" => Some("on"),
                _ => None,
            },
        }
    }

    /// True if `canonical` is selectable inside `SweepConfig` grids (excludes algebraic
    /// sentinel values `"none"` / `"sanctuary"` owned by `SanctuarySlot`).
    #[must_use]
    pub fn is_sweep_option(self, canonical: &str) -> bool {
        match self {
            Self::SanctuaryMode => {
                canonical != "none" && self.normalize_option(canonical) == Some(canonical)
            }
            Self::Luck | Self::Philosophy => {
                canonical != "sanctuary" && self.normalize_option(canonical) == Some(canonical)
            }
            Self::Board
            | Self::HazardMove
            | Self::FreshHex
            | Self::GoalSwap
            | Self::SanctuarySlot
            | Self::Command
            | Self::Stealth
            | Self::Charm
            | Self::Chapters
            | Self::SideHustle
            | Self::GreedReinvention => self.normalize_option(canonical) == Some(canonical),
        }
    }

    #[must_use]
    pub fn normalize_sweep_option(self, raw: &str) -> Option<&'static str> {
        let canonical = self.normalize_option(raw)?;
        self.is_sweep_option(canonical).then_some(canonical)
    }

    #[must_use]
    pub fn normalize_or_default(self, raw: &str) -> &'static str {
        self.normalize_option(raw)
            .unwrap_or_else(|| self.rules_default())
    }

    /// Top-level `RulesetSpec` camelCase field names owned by `self`.
    #[must_use]
    pub const fn owned_spec_keys(self) -> &'static [&'static str] {
        axis_owned_spec_keys(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum AxisGroup {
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

/// Ordered map of `AxisId -> value` producing deterministic, self-describing `ConfigKey`s.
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

    /// Deterministic canonical key folded in exact `AxisId::ALL` order (`"bd=open|hm=stop|..."`).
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

    pub fn parse_config_key(key: &ConfigKey) -> Result<Self, AxisApplyError> {
        Self::parse_semantic_key(key.as_str())
    }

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

    /// Applies assigned axes onto a `RulesetSpec` cleanly.
    pub fn apply_to_spec(&self, spec: &mut RulesetSpec) -> Result<(), AxisApplyError> {
        for (&axis, val) in &self.values {
            apply_axis_value(spec, axis, val)?;
        }
        Ok(())
    }
}
