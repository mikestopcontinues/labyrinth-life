mod core;
mod powers;
mod wave;

use super::{RulesetConfig, RulesetTunableDefaults};
use crate::axes::{AxisGroup, AxisGroupMeta, canonical_axis_catalog};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesetSelectOptionSpec {
    pub value: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "control", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum RulesetFieldControl {
    Select {
        options: Vec<RulesetSelectOptionSpec>,
    },
    Boolean,
    #[serde(rename_all = "camelCase")]
    Number {
        min: i16,
        max: i16,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        step: Option<i16>,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        unit: Option<&'static str>,
    },
    #[serde(rename_all = "camelCase")]
    NullableNumber {
        min: i16,
        max: i16,
        null_label: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        unit: Option<&'static str>,
    },
    PowerList,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesetFieldSpec {
    pub wire_key: &'static str,
    pub group: AxisGroup,
    pub label: &'static str,
    pub description: &'static str,
    pub control: RulesetFieldControl,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesetFieldCatalog {
    pub groups: Vec<AxisGroupMeta>,
    pub fields: Vec<RulesetFieldSpec>,
    pub canonical_defaults: RulesetTunableDefaults,
}

pub(super) fn opt(
    value: &'static str,
    label: &'static str,
    description: &'static str,
) -> RulesetSelectOptionSpec {
    RulesetSelectOptionSpec {
        value,
        label,
        description,
    }
}

pub(super) fn select_field(
    wire_key: &'static str,
    group: AxisGroup,
    label: &'static str,
    description: &'static str,
    options: Vec<RulesetSelectOptionSpec>,
) -> RulesetFieldSpec {
    RulesetFieldSpec {
        wire_key,
        group,
        label,
        description,
        control: RulesetFieldControl::Select { options },
    }
}

pub(super) fn bool_field(
    wire_key: &'static str,
    group: AxisGroup,
    label: &'static str,
    description: &'static str,
) -> RulesetFieldSpec {
    RulesetFieldSpec {
        wire_key,
        group,
        label,
        description,
        control: RulesetFieldControl::Boolean,
    }
}

pub(super) fn number_field(
    wire_key: &'static str,
    group: AxisGroup,
    label: &'static str,
    description: &'static str,
    min: i16,
    max: i16,
    unit: Option<&'static str>,
) -> RulesetFieldSpec {
    RulesetFieldSpec {
        wire_key,
        group,
        label,
        description,
        control: RulesetFieldControl::Number {
            min,
            max,
            step: None,
            unit,
        },
    }
}

pub(super) fn nullable_number_field(
    wire_key: &'static str,
    group: AxisGroup,
    label: &'static str,
    description: &'static str,
    bounds: (i16, i16),
    null_label: &'static str,
    unit: Option<&'static str>,
) -> RulesetFieldSpec {
    RulesetFieldSpec {
        wire_key,
        group,
        label,
        description,
        control: RulesetFieldControl::NullableNumber {
            min: bounds.0,
            max: bounds.1,
            null_label,
            unit,
        },
    }
}

/// Single canonical catalog covering all 50 tunable `RulesetConfig` / `WireRulesetConfig` fields,
/// consumed by `lablife-codegen` to emit `@lablife/contract`'s `rulesetFieldCatalog.ts`.
#[must_use]
pub fn canonical_ruleset_field_catalog() -> RulesetFieldCatalog {
    let mut fields = Vec::with_capacity(50);
    fields.extend(core::fields());
    fields.extend(powers::fields());
    fields.extend(wave::fields());

    RulesetFieldCatalog {
        groups: canonical_axis_catalog().groups,
        fields,
        canonical_defaults: RulesetTunableDefaults::from_core(&RulesetConfig::canonical()),
    }
}
