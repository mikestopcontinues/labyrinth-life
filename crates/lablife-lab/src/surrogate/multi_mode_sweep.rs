//! Game-agnostic multi-mode sweep configuration and compiled [`MultiModeActiveMask`] filtering
//! enabled modes and per-axis allowed levels for live exploration control.
//!
//! Contains zero game-specific strings and zero I/O.

use super::factor_space::FactorAxisSpec;
use super::multi_mode_space::{MultiModeCellId, MultiModeFactorSpace};
use crate::error::{LabError, LabResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

/// Exploration batch and fairness knobs persisted inside [`MultiModeSweepConfig`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiModeSamplerConfig {
    pub screen_budget: usize,
    pub promote_budget: usize,
    pub min_per_mode_screen: usize,
    pub frontier_alpha: f64,
}

/// Declarative per-mode & per-axis active search mask paired with sampler controls.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiModeSweepConfig {
    pub schema_version: u32,
    pub updated_at: String,
    pub updated_by: String,
    pub enabled_modes: Vec<String>,
    pub modes: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    pub sampler: MultiModeSamplerConfig,
    /// Optional per-cell deepening ceiling (`None` = use runner default, `Some(0)` = uncapped
    /// progressive doubling, `Some(96..=65_536)` = explicit cap).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_cell_games: Option<u32>,
}

/// Precompiled bitmask over every coherent cell inside a [`MultiModeFactorSpace`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultiModeActiveMask {
    mode_enabled: Vec<bool>,
    enabled_mode_ids: Vec<String>,
    mode_cell_masks: Vec<Vec<bool>>,
    mode_active_counts: Vec<usize>,
    active_cell_count: usize,
}

impl MultiModeActiveMask {
    /// Builds an active mask strictly matching an explicit set of coherent cells.
    ///
    /// Useful for replay evaluation and bounded sub-pool experiments where eligibility must
    /// match an exact subset of `space`.
    #[must_use]
    pub fn from_cell_set(space: &MultiModeFactorSpace, cells: &HashSet<MultiModeCellId>) -> Self {
        let mut mode_enabled = vec![false; space.mode_count()];
        let mut enabled_mode_ids = Vec::new();
        let mut mode_cell_masks = Vec::with_capacity(space.mode_count());
        let mut mode_active_counts = vec![0usize; space.mode_count()];
        let mut active_cell_count = 0usize;

        for mode_idx in 0..space.mode_count() {
            let Some(adapter) = space.mode_adapter(mode_idx) else {
                mode_cell_masks.push(Vec::new());
                continue;
            };
            let sp = adapter.space();
            let mut mask = vec![false; sp.total_size()];
            let mut mode_active = 0usize;
            for local_cell_idx in sp.enumerate_coherent_indices() {
                let cell = MultiModeCellId {
                    mode_idx,
                    local_cell_idx,
                };
                if cells.contains(&cell) {
                    mask[local_cell_idx] = true;
                    mode_active += 1;
                }
            }
            if mode_active > 0 {
                mode_enabled[mode_idx] = true;
                if let Some(mode_id) = space.mode_id(mode_idx) {
                    enabled_mode_ids.push(mode_id.to_owned());
                }
            }
            mode_active_counts[mode_idx] = mode_active;
            active_cell_count += mode_active;
            mode_cell_masks.push(mask);
        }

        Self {
            mode_enabled,
            enabled_mode_ids,
            mode_cell_masks,
            mode_active_counts,
            active_cell_count,
        }
    }

    #[must_use]
    pub fn is_mode_enabled(&self, mode_idx: usize) -> bool {
        self.mode_enabled.get(mode_idx).copied().unwrap_or(false)
    }

    #[must_use]
    pub fn is_cell_active(&self, cell: MultiModeCellId) -> bool {
        self.mode_cell_masks
            .get(cell.mode_idx)
            .and_then(|m| m.get(cell.local_cell_idx))
            .copied()
            .unwrap_or(false)
    }

    #[must_use]
    pub const fn active_cell_count(&self) -> usize {
        self.active_cell_count
    }

    #[must_use]
    pub fn active_mode_cell_count(&self, mode_idx: usize) -> usize {
        self.mode_active_counts.get(mode_idx).copied().unwrap_or(0)
    }

    #[must_use]
    pub fn enabled_mode_count(&self) -> usize {
        self.enabled_mode_ids.len()
    }

    #[must_use]
    pub fn enabled_mode_ids(&self) -> &[String] {
        &self.enabled_mode_ids
    }

    #[must_use]
    pub fn active_cells(&self) -> Vec<MultiModeCellId> {
        let mut out = Vec::with_capacity(self.active_cell_count);
        for (mode_idx, mask) in self.mode_cell_masks.iter().enumerate() {
            if !self.is_mode_enabled(mode_idx) {
                continue;
            }
            for (local_cell_idx, &active) in mask.iter().enumerate() {
                if active {
                    out.push(MultiModeCellId {
                        mode_idx,
                        local_cell_idx,
                    });
                }
            }
        }
        out
    }
}

fn validate_sampler_config(sampler: &MultiModeSamplerConfig) -> LabResult<()> {
    if !sampler.frontier_alpha.is_finite() || !(0.0..=1.0).contains(&sampler.frontier_alpha) {
        return Err(LabError::InvalidFactorSpace(format!(
            "sampler.frontierAlpha must be finite in [0, 1], got {}",
            sampler.frontier_alpha
        )));
    }
    if !(1..=64).contains(&sampler.screen_budget) {
        return Err(LabError::InvalidFactorSpace(format!(
            "sampler.screenBudget must be in [1, 64], got {}",
            sampler.screen_budget
        )));
    }
    if sampler.promote_budget > 32 {
        return Err(LabError::InvalidFactorSpace(format!(
            "sampler.promoteBudget must be in [0, 32], got {}",
            sampler.promote_budget
        )));
    }
    if sampler.min_per_mode_screen > 8 {
        return Err(LabError::InvalidFactorSpace(format!(
            "sampler.minPerModeScreen must be in [0, 8], got {}",
            sampler.min_per_mode_screen
        )));
    }
    Ok(())
}

fn validate_max_cell_games(max_cell_games: Option<u32>) -> LabResult<()> {
    match max_cell_games {
        None | Some(0 | 96..=65_536) => Ok(()),
        Some(v) => Err(LabError::InvalidFactorSpace(format!(
            "maxCellGames must be omitted, 0 (uncapped), or in [96, 65536], got {v}"
        ))),
    }
}

impl MultiModeFactorSpace {
    /// Exposes the ordered [`FactorAxisSpec`] definitions for one mode slice.
    #[must_use]
    pub fn mode_axes(&self, mode_idx: usize) -> Option<&[FactorAxisSpec]> {
        self.mode_adapter(mode_idx).map(|a| a.space().axes())
    }

    /// Constructs a full-space default [`MultiModeSweepConfig`] with every mode and axis level
    /// enabled.
    #[must_use]
    pub fn default_sweep_config(&self, sampler: MultiModeSamplerConfig) -> MultiModeSweepConfig {
        let mut enabled_modes = Vec::with_capacity(self.mode_count());
        let mut modes = BTreeMap::new();
        for mode_idx in 0..self.mode_count() {
            let Some(mode_id) = self.mode_id(mode_idx) else {
                continue;
            };
            enabled_modes.push(mode_id.to_owned());
            let mut axes_map = BTreeMap::new();
            if let Some(axes) = self.mode_axes(mode_idx) {
                for ax in axes {
                    axes_map.insert(ax.name.clone(), ax.levels.clone());
                }
            }
            modes.insert(mode_id.to_owned(), axes_map);
        }
        MultiModeSweepConfig {
            schema_version: 1,
            updated_at: String::new(),
            updated_by: "default".to_owned(),
            enabled_modes,
            modes,
            sampler,
            max_cell_games: None,
        }
    }

    /// Validates `cfg` strictly and compiles it into a fast [`MultiModeActiveMask`] over every
    /// coherent cell. Fails loudly on empty/duplicate modes, unknown/missing axes, invalid levels,
    /// out-of-range sampler bounds, or forbidden-pair wipeouts inside any enabled mode.
    pub fn compile_active_mask(
        &self,
        cfg: &MultiModeSweepConfig,
    ) -> LabResult<MultiModeActiveMask> {
        validate_sampler_config(&cfg.sampler)?;
        validate_max_cell_games(cfg.max_cell_games)?;
        if cfg.enabled_modes.is_empty() {
            return Err(LabError::InvalidFactorSpace(
                "enabledModes must contain at least 1 mode".to_owned(),
            ));
        }

        let mut seen_enabled = HashSet::with_capacity(cfg.enabled_modes.len());
        let mut mode_enabled = vec![false; self.mode_count()];
        let mut enabled_mode_ids = Vec::with_capacity(cfg.enabled_modes.len());
        for mode_id in &cfg.enabled_modes {
            if !seen_enabled.insert(mode_id.as_str()) {
                return Err(LabError::InvalidFactorSpace(format!(
                    "duplicate mode_id `{mode_id}` in enabledModes"
                )));
            }
            let mode_idx = self.mode_index(mode_id).ok_or_else(|| {
                LabError::InvalidFactorSpace(format!("unknown mode_id `{mode_id}` in enabledModes"))
            })?;
            mode_enabled[mode_idx] = true;
            enabled_mode_ids.push(mode_id.clone());
        }

        let mut mode_cell_masks = Vec::with_capacity(self.mode_count());
        let mut mode_active_counts = vec![0usize; self.mode_count()];
        let mut total_active = 0usize;

        for mode_idx in 0..self.mode_count() {
            let Some(adapter) = self.mode_adapter(mode_idx) else {
                mode_cell_masks.push(Vec::new());
                continue;
            };
            let sp = adapter.space();
            let mode_id = self.mode_id(mode_idx).unwrap_or("");
            let mut mask = vec![false; sp.total_size()];

            if !mode_enabled[mode_idx] {
                mode_cell_masks.push(mask);
                continue;
            }

            let axis_cfg = cfg.modes.get(mode_id).ok_or_else(|| {
                LabError::InvalidFactorSpace(format!(
                    "enabled mode `{mode_id}` missing from modes configuration"
                ))
            })?;
            for ax_name in axis_cfg.keys() {
                if sp.axis_index(ax_name).is_none() {
                    return Err(LabError::InvalidFactorSpace(format!(
                        "unknown axis `{ax_name}` configured for mode `{mode_id}`"
                    )));
                }
            }

            let mut allowed_by_axis: Vec<Vec<bool>> = Vec::with_capacity(sp.axis_count());
            for (axis_idx, ax) in sp.axes().iter().enumerate() {
                let raw_levels = axis_cfg.get(&ax.name).ok_or_else(|| {
                    LabError::InvalidFactorSpace(format!(
                        "mode `{mode_id}` missing required axis `{}`",
                        ax.name
                    ))
                })?;
                if raw_levels.is_empty() {
                    return Err(LabError::InvalidFactorSpace(format!(
                        "mode `{mode_id}` axis `{}` must enable at least 1 level",
                        ax.name
                    )));
                }
                let mut allowed = vec![false; ax.levels.len()];
                let mut seen_lvl = HashSet::with_capacity(raw_levels.len());
                for lvl in raw_levels {
                    if !seen_lvl.insert(lvl.as_str()) {
                        return Err(LabError::InvalidFactorSpace(format!(
                            "mode `{mode_id}` axis `{}` contains duplicate level `{lvl}`",
                            ax.name
                        )));
                    }
                    let lvl_idx = sp.lookup_level(axis_idx, lvl).ok_or_else(|| {
                        LabError::InvalidFactorSpace(format!(
                            "mode `{mode_id}` axis `{}` contains unknown level `{lvl}`",
                            ax.name
                        ))
                    })?;
                    allowed[lvl_idx] = true;
                }
                allowed_by_axis.push(allowed);
            }

            let mut mode_active = 0usize;
            for local_idx in sp.enumerate_coherent_indices() {
                let Some(coords) = sp.decode_index(local_idx) else {
                    continue;
                };
                if coords
                    .iter()
                    .enumerate()
                    .all(|(ai, &li)| allowed_by_axis[ai][li])
                {
                    mask[local_idx] = true;
                    mode_active += 1;
                }
            }
            if mode_active == 0 {
                return Err(LabError::InvalidFactorSpace(format!(
                    "enabled mode `{mode_id}` has 0 coherent active cells after forbidden-pair filtering"
                )));
            }
            mode_active_counts[mode_idx] = mode_active;
            total_active += mode_active;
            mode_cell_masks.push(mask);
        }

        if total_active == 0 {
            return Err(LabError::InvalidFactorSpace(
                "active sweep mask yields 0 coherent cells".to_owned(),
            ));
        }

        Ok(MultiModeActiveMask {
            mode_enabled,
            enabled_mode_ids,
            mode_cell_masks,
            mode_active_counts,
            active_cell_count: total_active,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surrogate::{ModeSliceSpec, MultiModeSpaceSpec, SoloFactorSpaceSpec};

    fn sample_space() -> MultiModeFactorSpace {
        let spec = MultiModeSpaceSpec {
            modes: vec![ModeSliceSpec {
                mode_id: "shadow-hunt".to_owned(),
                space: SoloFactorSpaceSpec {
                    axes: vec![FactorAxisSpec {
                        name: "deck_size".to_owned(),
                        levels: vec!["24".to_owned(), "30".to_owned()],
                    }],
                    forbidden_pairs: Vec::new(),
                    interactions: Vec::new(),
                },
            }],
            shared_axes: Vec::new(),
        };
        MultiModeFactorSpace::try_new(&spec).unwrap_or_else(|e| unreachable!("{e}"))
    }

    fn sample_sampler() -> MultiModeSamplerConfig {
        MultiModeSamplerConfig {
            screen_budget: 12,
            promote_budget: 4,
            min_per_mode_screen: 1,
            frontier_alpha: 0.65,
        }
    }

    #[test]
    fn max_cell_games_serde_round_trip_and_absent_defaults_none() {
        let space = sample_space();
        let cfg = space.default_sweep_config(sample_sampler());
        assert_eq!(cfg.max_cell_games, None);
        let raw = serde_json::to_value(&cfg).unwrap_or_else(|e| unreachable!("{e}"));
        assert!(raw.get("maxCellGames").is_none());
        let decoded: MultiModeSweepConfig =
            serde_json::from_value(raw).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(decoded.max_cell_games, None);

        for val in [0u32, 96, 3072, 65_536] {
            let mut c = cfg.clone();
            c.max_cell_games = Some(val);
            let json = serde_json::to_value(&c).unwrap_or_else(|e| unreachable!("{e}"));
            assert_eq!(
                json.get("maxCellGames").and_then(serde_json::Value::as_u64),
                Some(u64::from(val))
            );
            let back: MultiModeSweepConfig =
                serde_json::from_value(json).unwrap_or_else(|e| unreachable!("{e}"));
            assert_eq!(back.max_cell_games, Some(val));
            assert!(space.compile_active_mask(&back).is_ok());
        }
    }

    #[test]
    fn max_cell_games_rejects_out_of_range_values() {
        let space = sample_space();
        let base = space.default_sweep_config(sample_sampler());
        assert!(space.compile_active_mask(&base).is_ok());
        for bad in [1u32, 50, 95, 65_537, 100_000] {
            let mut c = base.clone();
            c.max_cell_games = Some(bad);
            let err = space
                .compile_active_mask(&c)
                .err()
                .unwrap_or_else(|| unreachable!("expected error for maxCellGames={bad}"));
            assert!(
                matches!(err, LabError::InvalidFactorSpace(_)),
                "unexpected error variant for {bad}: {err:?}"
            );
        }
    }
}
