mod core;
mod powers;
mod wave;

use super::{AxisCatalog, AxisGroup, AxisGroupMeta, AxisId, AxisOptionSpec, AxisSpec};
use crate::power::Power;

/// Shared builder helper for constructing an `AxisSpec` with all metadata derived from `AxisId`.
pub(super) fn axis_spec(
    id: AxisId,
    label: &'static str,
    short_label: &'static str,
    description: &'static str,
    default_value: &'static str,
    power_swatch: Option<Power>,
    options: Vec<AxisOptionSpec>,
) -> AxisSpec {
    AxisSpec {
        id,
        short_key: id.short_key(),
        sweep_key: id.sweep_key(),
        group: id.group(),
        sweep_group: id.sweep_group(),
        label,
        short_label,
        description,
        default_value,
        rules_default: id.rules_default(),
        optional_in_sweep: id.optional_in_sweep(),
        power_swatch,
        options,
    }
}

/// Shared builder helper for standard in-sweep options.
pub(super) fn opt(
    value: &'static str,
    label: &'static str,
    hint: &'static str,
    description: &'static str,
    sweep_core: bool,
) -> AxisOptionSpec {
    AxisOptionSpec {
        value,
        label,
        compact_label: None,
        hint,
        description,
        vector: None,
        power_swatch: None,
        sweep_core,
        in_sweep: true,
        aliases: Vec::new(),
    }
}

/// Single canonical catalog of all 23 competition/tuning axes, consumed by `lablife-codegen`,
/// `lablife-audience`, `lablife-lab`, `lablife-labd`, `@lablife/contract`, and `apps/lllab`.
pub fn canonical_axis_catalog() -> AxisCatalog {
    let mut axes = Vec::with_capacity(AxisId::ALL.len());
    axes.extend(core::axes());
    axes.extend(powers::axes());
    axes.extend(wave::axes());

    AxisCatalog {
        groups: canonical_axis_groups(),
        axes,
    }
}

/// Canonical 5 UI groups shared across the 23-axis catalog and the 50-field ruleset catalog.
pub fn canonical_axis_groups() -> Vec<AxisGroupMeta> {
    vec![
        AxisGroupMeta {
            id: AxisGroup::TurnSetup,
            label: "Turn & Setup",
            description: "Turn sequence, opening hand size, mid-stride flow, and endgame cadence.",
        },
        AxisGroupMeta {
            id: AxisGroup::MovementHazards,
            label: "Movement & Hazards",
            description: "Explorer steps, dead-ends, voids, goal swaps, and fresh-hex scoring.",
        },
        AxisGroupMeta {
            id: AxisGroup::Powers,
            label: "Powers",
            description: "Power variants, Sanctuary protection, Side Hustle, and optional power use.",
        },
        AxisGroupMeta {
            id: AxisGroup::ScoringEndgame,
            label: "Scoring & Endgame",
            description: "Match/hazard points, Chapters milestones, Open Market, and deck exhaustion.",
        },
        AxisGroupMeta {
            id: AxisGroup::TablePlaymat,
            label: "Table & Play Mat",
            description: "Open table vs. 37-hex Play Mat, rim loops, radius limits, and maze connectivity.",
        },
    ]
}
