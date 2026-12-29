//! Game-agnostic declarative [`FactorSpace`] registry and [`FactorFeatureBasis`] sparse encoder
//! for mixed-radix experimental design spaces backed by CSR weighted ridge regression.
//!
//! This module contains zero game-specific types (`lablife-core` / `lablife-audience` free) and
//! zero I/O so both Labyrinth Life adapters (`MpAxisSpaceAdapter`, `SoloFactorSpaceAdapter`) and
//! future games (Tabletoss, Game #2) share one deep combinatorial space and surrogate seam.

use super::ridge::{fit_weighted_ridge_sparse, pack_csr_matrix, predict_ridge_sparse};
use super::space_validate::{dedup_strings, pick_coprime_stride};
use super::types::{CsrMatrix, RidgeFit, SparseRow};
use crate::error::{LabError, LabResult};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

/// Declarative definition of one discrete factor axis and its ordered categorical levels.
/// Level `0` acts as the treatment-coded reference level in [`FactorFeatureBasis`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FactorAxisSpec {
    pub name: String,
    pub levels: Vec<String>,
}

impl FactorAxisSpec {
    /// Creates an axis specification, deduplicating levels while preserving first-seen order.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        levels: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        let raw: Vec<String> = levels.into_iter().map(Into::into).collect();
        Self {
            name: name.into(),
            levels: dedup_strings(&raw),
        }
    }
}

/// Pairwise indicator interaction `(axis_a == level_a) * (axis_b == level_b)` for a [`FactorFeatureBasis`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FactorInteraction {
    pub a_axis: usize,
    pub a_level: usize,
    pub b_axis: usize,
    pub b_level: usize,
}

type CoherenceFn = Arc<dyn Fn(&FactorSpace, &[usize]) -> bool + Send + Sync>;

#[derive(Clone)]
struct CoherencePredicate(CoherenceFn);

impl fmt::Debug for CoherencePredicate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CoherencePredicate(..)")
    }
}

/// Game-agnostic mixed-radix Cartesian factor space with O(1) level lookup, overflow-checked
/// coordinate encode/decode, optional pluggable coherence predicate, 1-edit neighborhood
/// enumeration, and deterministic coprime-stride sampling.
#[derive(Debug, Clone)]
pub struct FactorSpace {
    axes: Vec<FactorAxisSpec>,
    axis_indices: HashMap<String, usize>,
    level_indices: Vec<HashMap<String, usize>>,
    strides: Vec<usize>,
    total_size: usize,
    coprime_stride: usize,
    coherence: Option<CoherencePredicate>,
}

impl FactorSpace {
    /// Builds and validates a declarative factor space in little-endian radix order
    /// (axis `0` varies fastest; axis `n - 1` varies slowest).
    pub fn try_new(raw_axes: Vec<FactorAxisSpec>) -> LabResult<Self> {
        if raw_axes.is_empty() {
            return Err(LabError::InvalidFactorSpace(
                "FactorSpace requires at least 1 axis".to_owned(),
            ));
        }

        let mut axes = Vec::with_capacity(raw_axes.len());
        let mut axis_indices = HashMap::with_capacity(raw_axes.len());
        let mut level_indices = Vec::with_capacity(raw_axes.len());
        let mut strides = Vec::with_capacity(raw_axes.len());
        let mut total_size = 1usize;

        for (axis_idx, raw_axis) in raw_axes.into_iter().enumerate() {
            if raw_axis.name.is_empty() {
                return Err(LabError::InvalidFactorSpace(format!(
                    "axis {axis_idx} has an empty name"
                )));
            }
            if axis_indices
                .insert(raw_axis.name.clone(), axis_idx)
                .is_some()
            {
                return Err(LabError::InvalidFactorSpace(format!(
                    "duplicate axis name `{}`",
                    raw_axis.name
                )));
            }
            let levels = dedup_strings(&raw_axis.levels);
            if levels.is_empty() {
                return Err(LabError::InvalidFactorSpace(format!(
                    "axis `{}` has no levels",
                    raw_axis.name
                )));
            }
            let mut lookup = HashMap::with_capacity(levels.len());
            for (lvl_idx, lvl) in levels.iter().enumerate() {
                lookup.insert(lvl.clone(), lvl_idx);
            }
            strides.push(total_size);
            total_size = total_size.checked_mul(levels.len()).ok_or_else(|| {
                LabError::InvalidFactorSpace(format!(
                    "FactorSpace total_size overflowed usize at axis `{}`",
                    raw_axis.name
                ))
            })?;
            level_indices.push(lookup);
            axes.push(FactorAxisSpec {
                name: raw_axis.name,
                levels,
            });
        }

        let coprime_stride = pick_coprime_stride(total_size);
        Ok(Self {
            axes,
            axis_indices,
            level_indices,
            strides,
            total_size,
            coprime_stride,
            coherence: None,
        })
    }

    /// Attaches a pluggable coherence predicate filtering invalid multi-axis combinations
    /// during enumeration, 1-edit neighborhood generation, and unmeasured sampling.
    #[must_use]
    pub fn with_coherence<F>(mut self, predicate: F) -> Self
    where
        F: Fn(&Self, &[usize]) -> bool + Send + Sync + 'static,
    {
        self.coherence = Some(CoherencePredicate(Arc::new(predicate)));
        self
    }

    #[must_use]
    pub fn axes(&self) -> &[FactorAxisSpec] {
        &self.axes
    }

    #[must_use]
    pub const fn axis_count(&self) -> usize {
        self.axes.len()
    }

    #[must_use]
    pub fn axis_index(&self, name: &str) -> Option<usize> {
        self.axis_indices.get(name).copied()
    }

    #[must_use]
    pub fn axis(&self, axis_idx: usize) -> Option<&FactorAxisSpec> {
        self.axes.get(axis_idx)
    }

    #[must_use]
    pub fn axis_len(&self, axis_idx: usize) -> Option<usize> {
        self.axes.get(axis_idx).map(|a| a.levels.len())
    }

    #[must_use]
    pub fn axis_stride(&self, axis_idx: usize) -> Option<usize> {
        self.strides.get(axis_idx).copied()
    }

    #[must_use]
    pub const fn total_size(&self) -> usize {
        self.total_size
    }

    #[must_use]
    pub const fn coprime_stride(&self) -> usize {
        self.coprime_stride
    }

    /// O(1) lookup mapping `(axis_idx, level_name)` to its level coordinate.
    #[must_use]
    pub fn lookup_level(&self, axis_idx: usize, value: &str) -> Option<usize> {
        self.level_indices.get(axis_idx)?.get(value).copied()
    }

    /// O(1) lookup returning the canonical level string for `(axis_idx, level_idx)`.
    #[must_use]
    pub fn level_value(&self, axis_idx: usize, level_idx: usize) -> Option<&str> {
        self.axes
            .get(axis_idx)?
            .levels
            .get(level_idx)
            .map(String::as_str)
    }

    fn validate_coords(&self, coords: &[usize]) -> LabResult<()> {
        if coords.len() != self.axes.len() {
            return Err(LabError::InvalidFactorSpace(format!(
                "coordinate length {} != axis count {}",
                coords.len(),
                self.axes.len()
            )));
        }
        for (axis_idx, (&lvl, axis)) in coords.iter().zip(self.axes.iter()).enumerate() {
            if lvl >= axis.levels.len() {
                return Err(LabError::InvalidFactorSpace(format!(
                    "coordinate {lvl} out of bounds for axis {axis_idx} (`{}`, len {})",
                    axis.name,
                    axis.levels.len()
                )));
            }
        }
        Ok(())
    }

    /// Returns `true` iff `coords` is in-bounds and passes any attached coherence predicate.
    #[must_use]
    pub fn is_coherent(&self, coords: &[usize]) -> bool {
        if self.validate_coords(coords).is_err() {
            return false;
        }
        match &self.coherence {
            Some(pred) => (pred.0)(self, coords),
            None => true,
        }
    }

    /// Encodes mixed-radix coordinates into a flat index in `0..total_size`.
    pub fn encode_coords(&self, coords: &[usize]) -> LabResult<usize> {
        self.validate_coords(coords)?;
        let mut idx = 0usize;
        for (&lvl, &stride) in coords.iter().zip(self.strides.iter()) {
            let term = lvl.checked_mul(stride).ok_or_else(|| {
                LabError::InvalidFactorSpace("coordinate encoding overflowed usize".to_owned())
            })?;
            idx = idx.checked_add(term).ok_or_else(|| {
                LabError::InvalidFactorSpace("coordinate encoding overflowed usize".to_owned())
            })?;
        }
        Ok(idx)
    }

    /// Encodes string level values (aligned with `axes()`) into coordinate indices.
    #[must_use]
    pub fn encode_values(&self, values: &[&str]) -> Option<Vec<usize>> {
        if values.len() != self.axes.len() {
            return None;
        }
        let mut out = Vec::with_capacity(self.axes.len());
        for (axis_idx, &v) in values.iter().enumerate() {
            out.push(self.lookup_level(axis_idx, v)?);
        }
        Some(out)
    }

    /// Decodes a flat index in `0..total_size` into caller-provided `out` without allocation.
    /// Returns `false` if `index >= total_size` or `out.len() != axis_count()`.
    pub fn decode_index_into(&self, mut index: usize, out: &mut [usize]) -> bool {
        if index >= self.total_size || out.len() != self.axes.len() {
            return false;
        }
        for (slot, axis) in out.iter_mut().zip(self.axes.iter()) {
            let len = axis.levels.len();
            *slot = index % len;
            index /= len;
        }
        true
    }

    /// Decodes a flat index in `0..total_size` into an owned coordinate vector.
    #[must_use]
    pub fn decode_index(&self, index: usize) -> Option<Vec<usize>> {
        let mut out = vec![0usize; self.axes.len()];
        self.decode_index_into(index, &mut out).then_some(out)
    }

    /// Decodes a flat index in `0..total_size` into borrowed level strings.
    #[must_use]
    pub fn decode_values(&self, index: usize) -> Option<Vec<&str>> {
        let coords = self.decode_index(index)?;
        let mut out = Vec::with_capacity(coords.len());
        for (axis_idx, lvl) in coords.into_iter().enumerate() {
            out.push(self.level_value(axis_idx, lvl)?);
        }
        Some(out)
    }

    /// Enumerates all coherent flat indices across `0..total_size`.
    #[must_use]
    pub fn enumerate_coherent_indices(&self) -> Vec<usize> {
        let mut out = Vec::new();
        let mut buf = vec![0usize; self.axes.len()];
        for idx in 0..self.total_size {
            if self.decode_index_into(idx, &mut buf) && self.is_coherent(&buf) {
                out.push(idx);
            }
        }
        out
    }

    /// Enumerates all unique coherent single-axis edits around `coords` (excluding `coords`).
    #[must_use]
    pub fn one_edit_neighbors(&self, coords: &[usize]) -> Vec<Vec<usize>> {
        if self.validate_coords(coords).is_err() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut cand = coords.to_vec();
        for (axis_idx, axis) in self.axes.iter().enumerate() {
            let orig = coords[axis_idx];
            for lvl in 0..axis.levels.len() {
                if lvl == orig {
                    continue;
                }
                cand[axis_idx] = lvl;
                if self.is_coherent(&cand) {
                    out.push(cand.clone());
                }
            }
            cand[axis_idx] = orig;
        }
        out
    }

    /// Samples an unmeasured coherent point using 32 uniform probes followed by a bounded
    /// coprime-stride sweep (up to `min(total_size, 4096)` steps).
    pub fn sample_unmeasured(
        &self,
        exclude: impl Fn(&[usize]) -> bool,
        mut next_unit: impl FnMut() -> f64,
    ) -> Option<Vec<usize>> {
        let n = self.total_size;
        if n == 0 {
            return None;
        }
        let draw_idx = |u: f64| -> usize {
            let safe = if u.is_finite() {
                u.clamp(0.0, 1.0 - 1e-12)
            } else {
                0.0
            };
            ((safe * (n as f64)) as usize) % n
        };
        let mut buf = vec![0usize; self.axes.len()];
        for _ in 0..32 {
            let idx = draw_idx(next_unit());
            if self.decode_index_into(idx, &mut buf) && self.is_coherent(&buf) && !exclude(&buf) {
                return Some(buf);
            }
        }
        let start = draw_idx(next_unit());
        let max_scan = n.min(4096);
        let n_u128 = n as u128;
        let stride_u128 = self.coprime_stride as u128;
        let start_u128 = start as u128;
        for step in 0..max_scan {
            let idx = ((start_u128 + (step as u128) * stride_u128) % n_u128) as usize;
            if self.decode_index_into(idx, &mut buf) && self.is_coherent(&buf) && !exclude(&buf) {
                return Some(buf);
            }
        }
        None
    }

    /// Constructs a generic treatment-coded sparse feature basis (intercept + non-reference
    /// level indicators + optional pairwise interactions) ready for CSR weighted ridge regression.
    pub fn feature_basis(
        &self,
        raw_interactions: Vec<FactorInteraction>,
    ) -> LabResult<FactorFeatureBasis> {
        let mut axis_lens = Vec::with_capacity(self.axes.len());
        let mut axis_offsets = Vec::with_capacity(self.axes.len());
        let mut col = 1usize;
        for axis in &self.axes {
            let len = axis.levels.len();
            axis_lens.push(len);
            axis_offsets.push(col);
            col = col.checked_add(len.saturating_sub(1)).ok_or_else(|| {
                LabError::InvalidFactorSpace("feature basis dim overflowed usize".to_owned())
            })?;
        }
        let main_end = col;

        let mut seen = HashSet::new();
        let mut interactions = Vec::with_capacity(raw_interactions.len());
        for raw in raw_interactions {
            if raw.a_axis >= self.axes.len() || raw.b_axis >= self.axes.len() {
                return Err(LabError::InvalidFactorSpace(format!(
                    "interaction axis out of bounds: ({}, {}) for {} axes",
                    raw.a_axis,
                    raw.b_axis,
                    self.axes.len()
                )));
            }
            if raw.a_axis == raw.b_axis {
                return Err(LabError::InvalidFactorSpace(format!(
                    "interaction must span two distinct axes (got axis {})",
                    raw.a_axis
                )));
            }
            if raw.a_level >= axis_lens[raw.a_axis] || raw.b_level >= axis_lens[raw.b_axis] {
                return Err(LabError::InvalidFactorSpace(format!(
                    "interaction level out of bounds: ({}:{}, {}:{})",
                    raw.a_axis, raw.a_level, raw.b_axis, raw.b_level
                )));
            }
            let canon = if raw.a_axis < raw.b_axis {
                raw
            } else {
                FactorInteraction {
                    a_axis: raw.b_axis,
                    a_level: raw.b_level,
                    b_axis: raw.a_axis,
                    b_level: raw.a_level,
                }
            };
            if seen.insert(canon) {
                interactions.push(canon);
            }
        }

        let dim = main_end.checked_add(interactions.len()).ok_or_else(|| {
            LabError::InvalidFactorSpace("feature basis dim overflowed usize".to_owned())
        })?;
        if dim > usize::from(u16::MAX) + 1 {
            return Err(LabError::InvalidFactorSpace(format!(
                "feature basis dim {dim} exceeds u16 sparse index capacity"
            )));
        }

        Ok(FactorFeatureBasis {
            axis_lens,
            axis_offsets,
            main_end,
            interactions,
            dim,
        })
    }
}

/// Game-agnostic sparse treatment-coded feature encoder matching [`super::ridge`] CSR contracts.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FactorFeatureBasis {
    axis_lens: Vec<usize>,
    axis_offsets: Vec<usize>,
    main_end: usize,
    interactions: Vec<FactorInteraction>,
    dim: usize,
}

impl FactorFeatureBasis {
    #[must_use]
    pub const fn dim(&self) -> usize {
        self.dim
    }

    #[must_use]
    pub const fn main_end(&self) -> usize {
        self.main_end
    }

    #[must_use]
    pub fn interactions(&self) -> &[FactorInteraction] {
        &self.interactions
    }

    /// Encodes a validated coordinate slice into a sorted sparse indicator row.
    pub fn encode_coords(&self, coords: &[usize]) -> LabResult<SparseRow> {
        if coords.len() != self.axis_lens.len() {
            return Err(LabError::InvalidFactorSpace(format!(
                "coordinate length {} != basis axis count {}",
                coords.len(),
                self.axis_lens.len()
            )));
        }
        let mut idx = Vec::with_capacity(1 + coords.len() + self.interactions.len());
        let mut val = Vec::with_capacity(1 + coords.len() + self.interactions.len());
        idx.push(0u16);
        val.push(1.0);
        for (axis_idx, (&lvl, &len)) in coords.iter().zip(self.axis_lens.iter()).enumerate() {
            if lvl >= len {
                return Err(LabError::InvalidFactorSpace(format!(
                    "coordinate {lvl} out of bounds for axis {axis_idx} (len {len})"
                )));
            }
            if lvl > 0 {
                idx.push((self.axis_offsets[axis_idx] + lvl - 1) as u16);
                val.push(1.0);
            }
        }
        for (i, it) in self.interactions.iter().enumerate() {
            if coords[it.a_axis] == it.a_level && coords[it.b_axis] == it.b_level {
                idx.push((self.main_end + i) as u16);
                val.push(1.0);
            }
        }
        Ok(SparseRow { idx, val })
    }

    /// Encodes a batch of coordinate slices directly into a [`CsrMatrix`].
    pub fn pack_csr(&self, coords_list: &[&[usize]]) -> LabResult<CsrMatrix> {
        let mut rows = Vec::with_capacity(coords_list.len());
        for coords in coords_list {
            rows.push(self.encode_coords(coords)?);
        }
        let refs: Vec<&SparseRow> = rows.iter().collect();
        Ok(pack_csr_matrix(&refs, self.dim))
    }

    /// Fits the shared CSR sparse weighted ridge surrogate directly over generic factor coordinates.
    pub fn fit_ridge(
        &self,
        coords_list: &[&[usize]],
        ys: &[f64],
        ses: &[f64],
        base_prior_sd: f64,
    ) -> LabResult<RidgeFit> {
        if coords_list.len() != ys.len() || coords_list.len() != ses.len() {
            return Err(LabError::InvalidFactorSpace(format!(
                "observation length mismatch: coords={}, ys={}, ses={}",
                coords_list.len(),
                ys.len(),
                ses.len()
            )));
        }
        let base_tau2 = base_prior_sd * base_prior_sd;
        if !base_prior_sd.is_finite()
            || base_prior_sd <= 0.0
            || !base_tau2.is_finite()
            || base_tau2 <= 0.0
        {
            return Err(LabError::InvalidFactorSpace(format!(
                "base_prior_sd must be finite and > 0 with finite non-zero variance, got {base_prior_sd}"
            )));
        }
        if ys.iter().chain(ses.iter()).any(|v| !v.is_finite()) {
            return Err(LabError::InvalidFactorSpace(
                "ridge observations contain non-finite y or se".to_owned(),
            ));
        }
        if ses.iter().any(|&se| se < 0.0) {
            return Err(LabError::InvalidFactorSpace(
                "ridge observations contain negative se".to_owned(),
            ));
        }
        let csr = self.pack_csr(coords_list)?;
        Ok(fit_weighted_ridge_sparse(
            &csr,
            ys,
            ses,
            base_prior_sd,
            self.main_end,
        ))
    }

    /// Predicts `(mean, predictive_variance)` at `coords` using a fitted [`RidgeFit`].
    pub fn predict_ridge(&self, fit: &RidgeFit, coords: &[usize]) -> LabResult<(f64, f64)> {
        if fit.dim != self.dim {
            return Err(LabError::DimensionMismatch {
                metric: "factor_space_ridge".to_owned(),
                players: 0,
                model_dim: fit.dim,
                expected_dim: self.dim,
            });
        }
        let expected_cov = self.dim.checked_mul(self.dim).ok_or_else(|| {
            LabError::InvalidFactorSpace("covariance matrix size overflowed usize".to_owned())
        })?;
        if fit.beta.len() != self.dim || fit.cov_beta.len() != expected_cov {
            return Err(LabError::InvalidFactorSpace(format!(
                "ridge fit buffer mismatch: beta={} (expected {}), cov_beta={} (expected {expected_cov})",
                fit.beta.len(),
                self.dim,
                fit.cov_beta.len()
            )));
        }
        let row = self.encode_coords(coords)?;
        Ok(predict_ridge_sparse(fit, &row))
    }
}
