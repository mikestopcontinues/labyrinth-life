//! Game-agnostic disjoint-union [`MultiModeFactorSpace`] over multiple named mode slices
//! (e.g. 4 distinct 1P solo modes or multiple game variants) with pooled shared axes, mode
//! intercepts, mode×shared interactions, canonical bijective keys, and 1-edit single-knob
//! neighborhood enumeration.
//!
//! Contains zero game-specific types (`lablife-core` / `lablife-audience` free) and zero I/O.

use super::multi_mode_keys::{escape_key_part, split_escaped, split_escaped_pair};
use super::solo_space::{SoloFactorSpaceAdapter, SoloFactorSpaceSpec};
use super::space_validate::dedup_strings;
use super::types::SparseRow;
use crate::error::{LabError, LabResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// One named mode slice inside a [`MultiModeSpaceSpec`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModeSliceSpec {
    pub mode_id: String,
    pub space: SoloFactorSpaceSpec,
}

/// Declarative specification for a disjoint-union multi-mode factor space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiModeSpaceSpec {
    pub modes: Vec<ModeSliceSpec>,
    #[serde(default)]
    pub shared_axes: Vec<String>,
}

/// Strongly typed coordinate identifying one cell inside a [`MultiModeFactorSpace`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiModeCellId {
    pub mode_idx: usize,
    pub local_cell_idx: usize,
}

/// Single-axis coherent neighbor inside a [`MultiModeFactorSpace`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SingleKnobNeighbor {
    pub axis_name: String,
    pub from_level: String,
    pub to_level: String,
    pub neighbor: MultiModeCellId,
}

#[derive(Debug, Clone)]
struct ModeInteractionCol {
    col: u16,
    a_axis: usize,
    a_level: usize,
    b_axis: usize,
    b_level: usize,
}

#[derive(Debug, Clone)]
struct ModeEncoding {
    mode_id: String,
    adapter: SoloFactorSpaceAdapter,
    axis_to_shared: Vec<Option<usize>>,
    shared_level_map: Vec<Vec<usize>>,
    local_axis_offsets: Vec<usize>,
    mode_shared_inter_offsets: Vec<Option<usize>>,
    interactions: Vec<ModeInteractionCol>,
    sorted_axes: Vec<(String, usize)>,
}

fn checked_add_dim(col: usize, delta: usize) -> LabResult<usize> {
    col.checked_add(delta)
        .ok_or_else(|| LabError::InvalidFactorSpace("feature dim overflow".to_owned()))
}

/// Disjoint-union multi-mode factor space pooling statistical strength across declared
/// `shared_axes` while preserving mode intercepts, mode-specific axes, and mode×shared interactions.
#[derive(Debug, Clone)]
pub struct MultiModeFactorSpace {
    modes: Vec<ModeEncoding>,
    mode_indices: HashMap<String, usize>,
    shared_axes: Vec<String>,
    shared_axis_offsets: Vec<usize>,
    mode_intercept_offset: usize,
    main_end: usize,
    dim: usize,
}

impl MultiModeFactorSpace {
    /// Validates `spec` and constructs the unified sparse feature layout across all mode slices.
    pub fn try_new(spec: &MultiModeSpaceSpec) -> LabResult<Self> {
        if spec.modes.is_empty() {
            return Err(LabError::InvalidFactorSpace(
                "MultiModeFactorSpace requires at least 1 mode slice".to_owned(),
            ));
        }

        let mut mode_indices = HashMap::with_capacity(spec.modes.len());
        let mut adapters = Vec::with_capacity(spec.modes.len());
        for (m_idx, slice) in spec.modes.iter().enumerate() {
            if slice.mode_id.is_empty() || slice.mode_id.contains(':') {
                return Err(LabError::InvalidFactorSpace(format!(
                    "mode_id `{}` must be non-empty and must not contain `:`",
                    slice.mode_id
                )));
            }
            if mode_indices.insert(slice.mode_id.clone(), m_idx).is_some() {
                return Err(LabError::InvalidFactorSpace(format!(
                    "duplicate mode_id `{}`",
                    slice.mode_id
                )));
            }
            adapters.push(SoloFactorSpaceAdapter::try_new(&slice.space)?);
        }

        let shared_axes = dedup_strings(&spec.shared_axes);
        let mut shared_lookup = HashMap::with_capacity(shared_axes.len());
        let mut shared_levels: Vec<Vec<String>> = vec![Vec::new(); shared_axes.len()];
        for (s_idx, name) in shared_axes.iter().enumerate() {
            if name.is_empty() {
                return Err(LabError::InvalidFactorSpace(
                    "shared_axes contains an empty axis name".to_owned(),
                ));
            }
            let mut found = false;
            for adapter in &adapters {
                if let Some(local_idx) = adapter.space().axis_index(name)
                    && let Some(ax_spec) = adapter.space().axis(local_idx)
                {
                    found = true;
                    shared_levels[s_idx].extend(ax_spec.levels.iter().cloned());
                }
            }
            if !found {
                return Err(LabError::InvalidFactorSpace(format!(
                    "shared axis `{name}` does not exist in any mode slice"
                )));
            }
            shared_levels[s_idx] = dedup_strings(&shared_levels[s_idx]);
            shared_lookup.insert(name.clone(), s_idx);
        }

        let mode_intercept_offset = 1usize;
        let mut col = checked_add_dim(mode_intercept_offset, adapters.len().saturating_sub(1))?;

        let mut shared_axis_offsets = Vec::with_capacity(shared_axes.len());
        let mut shared_level_lookup: Vec<HashMap<String, usize>> =
            Vec::with_capacity(shared_axes.len());
        for lvls in &shared_levels {
            shared_axis_offsets.push(col);
            col = checked_add_dim(col, lvls.len().saturating_sub(1))?;
            shared_level_lookup.push(
                lvls.iter()
                    .enumerate()
                    .map(|(li, lvl)| (lvl.clone(), li))
                    .collect(),
            );
        }

        let mut mode_axis_offsets = Vec::with_capacity(adapters.len());
        let mut mode_axis_to_shared = Vec::with_capacity(adapters.len());
        let mut mode_shared_level_map = Vec::with_capacity(adapters.len());
        for adapter in &adapters {
            let axes = adapter.space().axes();
            let mut local_offsets = Vec::with_capacity(axes.len());
            let mut to_shared = Vec::with_capacity(axes.len());
            let mut lvl_maps = Vec::with_capacity(axes.len());
            for ax in axes {
                if let Some(&s_idx) = shared_lookup.get(&ax.name) {
                    to_shared.push(Some(s_idx));
                    local_offsets.push(0);
                    let mut map = Vec::with_capacity(ax.levels.len());
                    for lvl in &ax.levels {
                        let g = shared_level_lookup[s_idx]
                            .get(lvl)
                            .copied()
                            .ok_or_else(|| {
                                LabError::InvalidFactorSpace(format!(
                                    "missing global shared level `{lvl}` on axis `{}`",
                                    ax.name
                                ))
                            })?;
                        map.push(g);
                    }
                    lvl_maps.push(map);
                } else {
                    to_shared.push(None);
                    local_offsets.push(col);
                    col = checked_add_dim(col, ax.levels.len().saturating_sub(1))?;
                    lvl_maps.push(Vec::new());
                }
            }
            mode_axis_offsets.push(local_offsets);
            mode_axis_to_shared.push(to_shared);
            mode_shared_level_map.push(lvl_maps);
        }
        let main_end = col;

        let mut modes = Vec::with_capacity(adapters.len());
        for (m_idx, (slice, adapter)) in spec.modes.iter().zip(adapters).enumerate() {
            let axes = adapter.space().axes();
            let to_shared = &mode_axis_to_shared[m_idx];
            let mut mode_shared_inter_offsets = vec![None; axes.len()];
            if m_idx > 0 {
                for (a_idx, opt_s) in to_shared.iter().enumerate() {
                    if let Some(s_idx) = *opt_s {
                        let n_non_ref = shared_levels[s_idx].len().saturating_sub(1);
                        if n_non_ref > 0 {
                            mode_shared_inter_offsets[a_idx] = Some(col);
                            col = checked_add_dim(col, n_non_ref)?;
                        }
                    }
                }
            }
            let mut interactions = Vec::with_capacity(adapter.basis().interactions().len());
            for it in adapter.basis().interactions() {
                if col > usize::from(u16::MAX) {
                    return Err(LabError::InvalidFactorSpace(
                        "MultiModeFactorSpace dim exceeds u16 sparse index capacity".to_owned(),
                    ));
                }
                interactions.push(ModeInteractionCol {
                    col: col as u16,
                    a_axis: it.a_axis,
                    a_level: it.a_level,
                    b_axis: it.b_axis,
                    b_level: it.b_level,
                });
                col = checked_add_dim(col, 1)?;
            }
            let mut sorted_axes: Vec<(String, usize)> = axes
                .iter()
                .enumerate()
                .map(|(ai, ax)| (ax.name.clone(), ai))
                .collect();
            sorted_axes.sort_by(|a, b| a.0.cmp(&b.0));
            modes.push(ModeEncoding {
                mode_id: slice.mode_id.clone(),
                adapter,
                axis_to_shared: mode_axis_to_shared[m_idx].clone(),
                shared_level_map: mode_shared_level_map[m_idx].clone(),
                local_axis_offsets: mode_axis_offsets[m_idx].clone(),
                mode_shared_inter_offsets,
                interactions,
                sorted_axes,
            });
        }

        if col > usize::from(u16::MAX) + 1 {
            return Err(LabError::InvalidFactorSpace(format!(
                "MultiModeFactorSpace dim {col} exceeds u16 sparse index capacity"
            )));
        }

        Ok(Self {
            modes,
            mode_indices,
            shared_axes,
            shared_axis_offsets,
            mode_intercept_offset,
            main_end,
            dim: col,
        })
    }

    #[must_use]
    pub const fn mode_count(&self) -> usize {
        self.modes.len()
    }

    #[must_use]
    pub fn mode_id(&self, mode_idx: usize) -> Option<&str> {
        self.modes.get(mode_idx).map(|m| m.mode_id.as_str())
    }

    #[must_use]
    pub fn mode_index(&self, mode_id: &str) -> Option<usize> {
        self.mode_indices.get(mode_id).copied()
    }

    #[must_use]
    pub fn mode_adapter(&self, mode_idx: usize) -> Option<&SoloFactorSpaceAdapter> {
        self.modes.get(mode_idx).map(|m| &m.adapter)
    }

    #[must_use]
    pub fn shared_axes(&self) -> &[String] {
        &self.shared_axes
    }

    #[must_use]
    pub const fn dim(&self) -> usize {
        self.dim
    }

    #[must_use]
    pub const fn main_end(&self) -> usize {
        self.main_end
    }

    #[must_use]
    pub fn enumerate_mode_cells(&self, mode_idx: usize) -> Vec<MultiModeCellId> {
        let Some(mode) = self.modes.get(mode_idx) else {
            return Vec::new();
        };
        mode.adapter
            .space()
            .enumerate_coherent_indices()
            .into_iter()
            .map(|local_cell_idx| MultiModeCellId {
                mode_idx,
                local_cell_idx,
            })
            .collect()
    }

    #[must_use]
    pub fn enumerate_coherent_cells(&self) -> Vec<MultiModeCellId> {
        let mut out = Vec::new();
        for m_idx in 0..self.modes.len() {
            out.extend(self.enumerate_mode_cells(m_idx));
        }
        out
    }

    fn decode_coherent_cell(
        &self,
        cell: MultiModeCellId,
    ) -> LabResult<(&ModeEncoding, Vec<usize>)> {
        let mode = self.modes.get(cell.mode_idx).ok_or_else(|| {
            LabError::InvalidFactorSpace(format!("mode_idx {} out of bounds", cell.mode_idx))
        })?;
        let coords = mode
            .adapter
            .space()
            .decode_index(cell.local_cell_idx)
            .ok_or_else(|| {
                LabError::InvalidFactorSpace(format!(
                    "local_cell_idx {} out of bounds for mode `{}`",
                    cell.local_cell_idx, mode.mode_id
                ))
            })?;
        if !mode.adapter.space().is_coherent(&coords) {
            return Err(LabError::InvalidFactorSpace(format!(
                "cell ({}, {}) violates mode `{}` coherence constraints",
                cell.mode_idx, cell.local_cell_idx, mode.mode_id
            )));
        }
        Ok((mode, coords))
    }

    #[must_use]
    pub fn is_valid_cell(&self, cell: MultiModeCellId) -> bool {
        self.decode_coherent_cell(cell).is_ok()
    }

    /// Formats the canonical bijective key `"{mode_id}:{sorted axis=level|...}"`.
    pub fn key_for_cell(&self, cell: MultiModeCellId) -> LabResult<String> {
        let (mode, coords) = self.decode_coherent_cell(cell)?;
        let mut key = String::with_capacity(mode.mode_id.len() + 64);
        key.push_str(&mode.mode_id);
        key.push(':');
        for (pos, (axis_name, axis_idx)) in mode.sorted_axes.iter().enumerate() {
            if pos > 0 {
                key.push('|');
            }
            let lvl = mode
                .adapter
                .space()
                .level_value(*axis_idx, coords[*axis_idx])
                .ok_or_else(|| {
                    LabError::InvalidFactorSpace(format!(
                        "missing level value on axis `{axis_name}`"
                    ))
                })?;
            key.push_str(&escape_key_part(axis_name));
            key.push('=');
            key.push_str(&escape_key_part(lvl));
        }
        Ok(key)
    }

    /// Parses a canonical key back into a coherent [`MultiModeCellId`].
    #[must_use]
    pub fn cell_from_key(&self, key: &str) -> Option<MultiModeCellId> {
        let (mode_id, rest) = key.split_once(':')?;
        let mode_idx = *self.mode_indices.get(mode_id)?;
        let mode = self.modes.get(mode_idx)?;
        let sp = mode.adapter.space();
        let pairs = split_escaped(rest, '|');
        if pairs.len() != sp.axis_count() {
            return None;
        }
        let mut coords = vec![0usize; sp.axis_count()];
        let mut seen = HashSet::with_capacity(sp.axis_count());
        for pair in pairs {
            let (ax, lvl) = split_escaped_pair(&pair, '=')?;
            let axis_idx = sp.axis_index(&ax)?;
            if !seen.insert(axis_idx) {
                return None;
            }
            coords[axis_idx] = sp.lookup_level(axis_idx, &lvl)?;
        }
        if !sp.is_coherent(&coords) {
            return None;
        }
        let local_cell_idx = sp.encode_coords(&coords).ok()?;
        Some(MultiModeCellId {
            mode_idx,
            local_cell_idx,
        })
    }

    /// Extracts sorted `axis_name -> level_value` pairs for a valid cell.
    pub fn cell_axis_levels(&self, cell: MultiModeCellId) -> LabResult<BTreeMap<String, String>> {
        let (mode, coords) = self.decode_coherent_cell(cell)?;
        let mut out = BTreeMap::new();
        for (axis_name, axis_idx) in &mode.sorted_axes {
            let lvl = mode
                .adapter
                .space()
                .level_value(*axis_idx, coords[*axis_idx])
                .ok_or_else(|| {
                    LabError::InvalidFactorSpace(format!(
                        "missing level value on axis `{axis_name}`"
                    ))
                })?;
            out.insert(axis_name.clone(), lvl.to_owned());
        }
        Ok(out)
    }

    /// Encodes a valid cell into its deterministic sorted sparse indicator row.
    pub fn encode_cell(&self, cell: MultiModeCellId) -> LabResult<SparseRow> {
        let (mode, coords) = self.decode_coherent_cell(cell)?;
        let mut entries: Vec<(u16, f64)> =
            Vec::with_capacity(2 + coords.len() * 2 + mode.interactions.len());
        entries.push((0u16, 1.0));
        if cell.mode_idx > 0 {
            entries.push(((self.mode_intercept_offset + cell.mode_idx - 1) as u16, 1.0));
        }
        for (a_idx, &local_lvl) in coords.iter().enumerate() {
            if let Some(s_idx) = mode.axis_to_shared[a_idx] {
                let g_lvl = mode.shared_level_map[a_idx][local_lvl];
                if g_lvl > 0 {
                    entries.push(((self.shared_axis_offsets[s_idx] + g_lvl - 1) as u16, 1.0));
                    if let Some(inter_off) = mode.mode_shared_inter_offsets[a_idx] {
                        entries.push(((inter_off + g_lvl - 1) as u16, 1.0));
                    }
                }
            } else if local_lvl > 0 {
                entries.push(((mode.local_axis_offsets[a_idx] + local_lvl - 1) as u16, 1.0));
            }
        }
        for it in &mode.interactions {
            if coords[it.a_axis] == it.a_level && coords[it.b_axis] == it.b_level {
                entries.push((it.col, 1.0));
            }
        }
        entries.sort_unstable_by_key(|&(c, _)| c);
        Ok(SparseRow {
            idx: entries.iter().map(|&(c, _)| c).collect(),
            val: entries.iter().map(|&(_, v)| v).collect(),
        })
    }

    /// Enumerates all coherent 1-edit single-knob neighbors within the same mode slice,
    /// sorted deterministically by `(axis_name, to_level, neighbor.local_cell_idx)`.
    pub fn one_edit_neighbors(&self, cell: MultiModeCellId) -> LabResult<Vec<SingleKnobNeighbor>> {
        let (mode, coords) = self.decode_coherent_cell(cell)?;
        let sp = mode.adapter.space();
        let mut out = Vec::new();
        for nbr_coords in sp.one_edit_neighbors(&coords) {
            let Some((axis_idx, old_lvl, new_lvl)) = coords
                .iter()
                .zip(nbr_coords.iter())
                .enumerate()
                .find_map(|(i, (&o, &n))| (o != n).then_some((i, o, n)))
            else {
                continue;
            };
            let axis_name = sp.axis(axis_idx).map_or("", |a| a.name.as_str()).to_owned();
            let from_level = sp.level_value(axis_idx, old_lvl).unwrap_or("").to_owned();
            let to_level = sp.level_value(axis_idx, new_lvl).unwrap_or("").to_owned();
            let local_cell_idx = sp.encode_coords(&nbr_coords)?;
            out.push(SingleKnobNeighbor {
                axis_name,
                from_level,
                to_level,
                neighbor: MultiModeCellId {
                    mode_idx: cell.mode_idx,
                    local_cell_idx,
                },
            });
        }
        out.sort_by(|a, b| {
            a.axis_name
                .cmp(&b.axis_name)
                .then_with(|| a.to_level.cmp(&b.to_level))
                .then_with(|| a.neighbor.local_cell_idx.cmp(&b.neighbor.local_cell_idx))
        });
        Ok(out)
    }
}
