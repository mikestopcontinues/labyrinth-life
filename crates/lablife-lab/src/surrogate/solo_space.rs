//! Game-agnostic 1P Solo parameter-space adapter over [`FactorSpace`] + [`FactorFeatureBasis`].
//!
//! Serves as the second real adapter at the declarative [`FactorSpace`] seam (alongside
//! [`super::MpAxisSpaceAdapter`]), demonstrating how any 1P solo sweep or future game (Tabletoss)
//! plugs directly into the shared mixed-radix space and CSR sparse weighted ridge engine without
//! touching `lablife-core` or `lablife-audience`.

use super::factor_space::{FactorAxisSpec, FactorFeatureBasis, FactorInteraction, FactorSpace};
use super::types::RidgeFit;
use crate::error::{LabError, LabResult};
use serde::{Deserialize, Serialize};

/// Declarative specification for a 1P solo (or generic small-space Game #2) parameter sweep.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloFactorSpaceSpec {
    pub axes: Vec<FactorAxisSpec>,
    #[serde(default)]
    pub forbidden_pairs: Vec<(String, String, String, String)>,
    #[serde(default)]
    pub interactions: Vec<(String, String, String, String)>,
}

/// Reusable adapter wrapping [`FactorSpace`] and [`FactorFeatureBasis`] for coherent 1P solo
/// design spaces backed directly by CSR weighted ridge regression.
#[derive(Debug, Clone)]
pub struct SoloFactorSpaceAdapter {
    space: FactorSpace,
    basis: FactorFeatureBasis,
}

impl SoloFactorSpaceAdapter {
    /// Builds a validated solo factor space with optional forbidden level pairs (compiled into
    /// a [`FactorSpace`] coherence predicate) and pairwise interaction terms.
    pub fn try_new(spec: &SoloFactorSpaceSpec) -> LabResult<Self> {
        let base_space = FactorSpace::try_new(spec.axes.clone())?;

        let mut forbidden = Vec::with_capacity(spec.forbidden_pairs.len());
        for (ax_a, lvl_a, ax_b, lvl_b) in &spec.forbidden_pairs {
            let ia = base_space.axis_index(ax_a).ok_or_else(|| {
                LabError::InvalidFactorSpace(format!("unknown forbidden axis `{ax_a}`"))
            })?;
            let ib = base_space.axis_index(ax_b).ok_or_else(|| {
                LabError::InvalidFactorSpace(format!("unknown forbidden axis `{ax_b}`"))
            })?;
            if ia == ib {
                return Err(LabError::InvalidFactorSpace(format!(
                    "forbidden pair must span two distinct axes (got `{ax_a}`)"
                )));
            }
            let la = base_space.lookup_level(ia, lvl_a).ok_or_else(|| {
                LabError::InvalidFactorSpace(format!(
                    "unknown level `{lvl_a}` on forbidden axis `{ax_a}`"
                ))
            })?;
            let lb = base_space.lookup_level(ib, lvl_b).ok_or_else(|| {
                LabError::InvalidFactorSpace(format!(
                    "unknown level `{lvl_b}` on forbidden axis `{ax_b}`"
                ))
            })?;
            forbidden.push((ia, la, ib, lb));
        }

        let space = if forbidden.is_empty() {
            base_space
        } else {
            base_space.with_coherence(move |_sp, coords| {
                !forbidden
                    .iter()
                    .any(|&(ia, la, ib, lb)| coords[ia] == la && coords[ib] == lb)
            })
        };

        let mut interactions = Vec::with_capacity(spec.interactions.len());
        for (ax_a, lvl_a, ax_b, lvl_b) in &spec.interactions {
            let ia = space.axis_index(ax_a).ok_or_else(|| {
                LabError::InvalidFactorSpace(format!("unknown interaction axis `{ax_a}`"))
            })?;
            let ib = space.axis_index(ax_b).ok_or_else(|| {
                LabError::InvalidFactorSpace(format!("unknown interaction axis `{ax_b}`"))
            })?;
            let la = space.lookup_level(ia, lvl_a).ok_or_else(|| {
                LabError::InvalidFactorSpace(format!(
                    "unknown level `{lvl_a}` on interaction axis `{ax_a}`"
                ))
            })?;
            let lb = space.lookup_level(ib, lvl_b).ok_or_else(|| {
                LabError::InvalidFactorSpace(format!(
                    "unknown level `{lvl_b}` on interaction axis `{ax_b}`"
                ))
            })?;
            interactions.push(FactorInteraction {
                a_axis: ia,
                a_level: la,
                b_axis: ib,
                b_level: lb,
            });
        }

        let basis = space.feature_basis(interactions)?;
        Ok(Self { space, basis })
    }

    #[must_use]
    pub const fn space(&self) -> &FactorSpace {
        &self.space
    }

    #[must_use]
    pub const fn basis(&self) -> &FactorFeatureBasis {
        &self.basis
    }

    /// Enumerates all coherent points as coordinate vectors.
    #[must_use]
    pub fn enumerate_coherent_points(&self) -> Vec<Vec<usize>> {
        self.space
            .enumerate_coherent_indices()
            .into_iter()
            .filter_map(|idx| self.space.decode_index(idx))
            .collect()
    }

    /// Encodes a slice of string level values (matching axis order) and validates coherence.
    pub fn encode_coherent_values(&self, values: &[&str]) -> LabResult<Vec<usize>> {
        let coords = self.space.encode_values(values).ok_or_else(|| {
            LabError::InvalidFactorSpace("solo factor values do not match declared axes".to_owned())
        })?;
        if !self.space.is_coherent(&coords) {
            return Err(LabError::InvalidFactorSpace(
                "solo factor combination violates coherence constraints".to_owned(),
            ));
        }
        Ok(coords)
    }

    /// Fits the shared CSR sparse weighted ridge surrogate over observed solo parameter points.
    pub fn fit_metric_surrogate(
        &self,
        observed_coords: &[&[usize]],
        ys: &[f64],
        ses: &[f64],
        base_prior_sd: f64,
    ) -> LabResult<RidgeFit> {
        for coords in observed_coords {
            if !self.space.is_coherent(coords) {
                return Err(LabError::InvalidFactorSpace(
                    "observed solo point is out-of-bounds or incoherent".to_owned(),
                ));
            }
        }
        self.basis
            .fit_ridge(observed_coords, ys, ses, base_prior_sd)
    }

    /// Predicts `(mean, predictive_variance)` at a coherent solo point.
    pub fn predict_metric(&self, fit: &RidgeFit, coords: &[usize]) -> LabResult<(f64, f64)> {
        if !self.space.is_coherent(coords) {
            return Err(LabError::InvalidFactorSpace(
                "prediction solo point is out-of-bounds or incoherent".to_owned(),
            ));
        }
        self.basis.predict_ridge(fit, coords)
    }
}
