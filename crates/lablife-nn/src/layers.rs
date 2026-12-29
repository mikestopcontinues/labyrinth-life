#![allow(clippy::needless_range_loop, clippy::too_many_arguments)]

use crate::error::NnError;
use crate::f16::{
    BinaryCursor, F16_MAX_FINITE, write_f16_slice, write_f32, write_f32_slice, write_u32,
};
use crate::linalg::{fast_gelu, matvec, sgemm_batch};
use crate::swa::average_slices;

/// Transposed linear layer `[out_dim, in_dim]` optimized for contiguous SIMD/BLAS products.
#[derive(Clone, Debug)]
pub struct FastLinear {
    pub in_dim: usize,
    pub out_dim: usize,
    /// Stored transposed as `[out_dim, in_dim]`.
    pub w_t: Vec<f32>,
    pub b: Vec<f32>,
}

impl FastLinear {
    #[inline]
    pub fn forward(&self, x: &[f32], out: &mut [f32]) {
        matvec(&self.w_t, &self.b, x, out, self.in_dim, self.out_dim);
    }

    #[inline]
    pub fn forward_batch<const IN: usize, const OUT: usize>(
        &self,
        xs: &[[f32; IN]],
        outs: &mut [[f32; OUT]],
    ) {
        assert_eq!(IN, self.in_dim);
        assert_eq!(OUT, self.out_dim);
        sgemm_batch::<IN, OUT>(&self.w_t, &self.b, xs, outs);
    }

    pub fn zeros(in_dim: usize, out_dim: usize) -> Self {
        Self {
            in_dim,
            out_dim,
            w_t: vec![0.0f32; out_dim * in_dim],
            b: vec![0.0f32; out_dim],
        }
    }

    /// Deterministic Xavier initialization for tests and warm-start new input heads.
    pub fn xavier_deterministic(in_dim: usize, out_dim: usize, seed: u64) -> Self {
        let scale = (2.0 / ((in_dim + out_dim) as f32)).sqrt();
        let mut s = seed ^ 0x9E37_79B9_7F4A_7C15;
        let mut w_t = Vec::with_capacity(out_dim * in_dim);
        for _ in 0..(out_dim * in_dim) {
            s = s
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let u = (((s >> 32) as f32) / (u32::MAX as f32)) * 2.0 - 1.0;
            w_t.push(u * scale);
        }
        Self {
            in_dim,
            out_dim,
            w_t,
            b: vec![0.0f32; out_dim],
        }
    }

    /// Widens the input dimension of a linear layer using a column mapper, zero-filling new columns.
    #[must_use]
    pub fn widen_inputs(&self, new_in_dim: usize, map_col: impl Fn(usize) -> usize) -> Self {
        let mut new_w_t = vec![0.0f32; self.out_dim * new_in_dim];
        for o in 0..self.out_dim {
            let old_row = &self.w_t[o * self.in_dim..(o + 1) * self.in_dim];
            let new_row = &mut new_w_t[o * new_in_dim..(o + 1) * new_in_dim];
            for (old_c, &val) in old_row.iter().enumerate() {
                let new_c = map_col(old_c);
                if new_c < new_in_dim {
                    new_row[new_c] = val;
                }
            }
        }
        Self {
            in_dim: new_in_dim,
            out_dim: self.out_dim,
            w_t: new_w_t,
            b: self.b.clone(),
        }
    }

    pub fn check_dims(&self, name: &str, exp_in: usize, exp_out: usize) -> Result<(), NnError> {
        if self.in_dim != exp_in || self.out_dim != exp_out {
            return Err(NnError::DimensionMismatch {
                context: format!("linear layer {name}"),
                expected: format!("({exp_in}, {exp_out})"),
                found: format!("({}, {})", self.in_dim, self.out_dim),
            });
        }
        Ok(())
    }

    /// Validates that every weight scalar fits in finite `f16` (`|w| <= F16_MAX_FINITE`) and every
    /// bias scalar is finite.
    pub fn validate_f16_finite(&self, name: &str) -> Result<(), NnError> {
        if let Some((idx, &v)) = self
            .w_t
            .iter()
            .enumerate()
            .find(|(_, v)| !v.is_finite() || v.abs() > F16_MAX_FINITE)
        {
            return Err(NnError::InvalidWeightF16 {
                layer: name.to_owned(),
                index: idx,
                value: v.to_string(),
            });
        }
        if let Some((idx, &v)) = self.b.iter().enumerate().find(|(_, v)| !v.is_finite()) {
            return Err(NnError::NonFiniteParam {
                layer: name.to_owned(),
                param: "b",
                index: idx,
                value: v.to_string(),
            });
        }
        Ok(())
    }

    pub fn write_bytes_f16(&self, buf: &mut Vec<u8>) {
        write_u32(buf, self.in_dim as u32);
        write_u32(buf, self.out_dim as u32);
        write_f16_slice(buf, &self.w_t);
        write_f32_slice(buf, &self.b);
    }

    pub fn read_bytes_f16(cursor: &mut BinaryCursor<'_>) -> Result<Self, NnError> {
        let in_dim = cursor.read_u32()? as usize;
        let out_dim = cursor.read_u32()? as usize;
        let len = in_dim
            .checked_mul(out_dim)
            .ok_or(NnError::Overflow("FastLinear weight matrix"))?;
        let w_t = cursor.read_f16_vec(len)?;
        let b = cursor.read_f32_vec(out_dim)?;
        if !w_t.iter().all(|v| v.is_finite()) {
            return Err(NnError::NonFiniteValue("FastLinear.w_t"));
        }
        if !b.iter().all(|v| v.is_finite()) {
            return Err(NnError::NonFiniteValue("FastLinear.b"));
        }
        Ok(Self {
            in_dim,
            out_dim,
            w_t,
            b,
        })
    }

    pub fn average(items: &[&Self]) -> Result<Self, NnError> {
        let first = *items.first().ok_or(NnError::EmptyAverage)?;
        for it in items {
            it.check_dims("FastLinear SWA", first.in_dim, first.out_dim)?;
        }
        let w_slices: Vec<&[f32]> = items.iter().map(|it| it.w_t.as_slice()).collect();
        let b_slices: Vec<&[f32]> = items.iter().map(|it| it.b.as_slice()).collect();
        Ok(Self {
            in_dim: first.in_dim,
            out_dim: first.out_dim,
            w_t: average_slices(&w_slices)?,
            b: average_slices(&b_slices)?,
        })
    }
}

/// Pure-`f32` `LayerNorm` matching Burn's `LayerNorm` semantics.
#[derive(Clone, Debug)]
pub struct FastLayerNorm {
    pub gamma: Vec<f32>,
    pub beta: Vec<f32>,
    pub eps: f32,
}

impl FastLayerNorm {
    pub fn identity(dim: usize) -> Self {
        Self {
            gamma: vec![1.0f32; dim],
            beta: vec![0.0f32; dim],
            eps: 1e-5,
        }
    }

    #[inline]
    pub fn forward_in_place(&self, x: &mut [f32]) {
        let n = x.len() as f32;
        let mean: f32 = x.iter().sum::<f32>() / n;
        let var: f32 = x.iter().map(|&v| (v - mean) * (v - mean)).sum::<f32>() / n;
        let inv_std = 1.0 / (var + self.eps).sqrt();
        for i in 0..x.len() {
            x[i] = ((x[i] - mean) * inv_std) * self.gamma[i] + self.beta[i];
        }
    }

    #[inline]
    pub fn forward_to(&self, x: &[f32], out: &mut [f32]) {
        out.copy_from_slice(x);
        self.forward_in_place(out);
    }

    pub fn check_dim(&self, name: &str, expected: usize) -> Result<(), NnError> {
        if self.gamma.len() != expected || self.beta.len() != expected {
            return Err(NnError::DimensionMismatch {
                context: format!("LayerNorm {name}"),
                expected: expected.to_string(),
                found: format!("({}, {})", self.gamma.len(), self.beta.len()),
            });
        }
        Ok(())
    }

    /// Validates that `eps` is finite and strictly positive, and every `gamma`/`beta` scalar is finite.
    pub fn validate_finite(&self, name: &str) -> Result<(), NnError> {
        if !self.eps.is_finite() || self.eps <= 0.0 {
            return Err(NnError::InvalidLayerNormEpsInLayer {
                layer: name.to_owned(),
                eps: self.eps.to_string(),
            });
        }
        if let Some((idx, &v)) = self.gamma.iter().enumerate().find(|(_, v)| !v.is_finite()) {
            return Err(NnError::NonFiniteParam {
                layer: name.to_owned(),
                param: "gamma",
                index: idx,
                value: v.to_string(),
            });
        }
        if let Some((idx, &v)) = self.beta.iter().enumerate().find(|(_, v)| !v.is_finite()) {
            return Err(NnError::NonFiniteParam {
                layer: name.to_owned(),
                param: "beta",
                index: idx,
                value: v.to_string(),
            });
        }
        Ok(())
    }

    pub fn write_bytes(&self, buf: &mut Vec<u8>) {
        write_u32(buf, self.gamma.len() as u32);
        write_f32(buf, self.eps);
        write_f32_slice(buf, &self.gamma);
        write_f32_slice(buf, &self.beta);
    }

    pub fn read_bytes(cursor: &mut BinaryCursor<'_>) -> Result<Self, NnError> {
        let dim = cursor.read_u32()? as usize;
        let eps = cursor.read_f32()?;
        if !eps.is_finite() || eps <= 0.0 {
            return Err(NnError::InvalidLayerNormEps(eps.to_string()));
        }
        let gamma = cursor.read_f32_vec(dim)?;
        let beta = cursor.read_f32_vec(dim)?;
        if !gamma.iter().all(|v| v.is_finite()) {
            return Err(NnError::NonFiniteValue("FastLayerNorm.gamma"));
        }
        if !beta.iter().all(|v| v.is_finite()) {
            return Err(NnError::NonFiniteValue("FastLayerNorm.beta"));
        }
        Ok(Self { gamma, beta, eps })
    }

    pub fn average(items: &[&Self]) -> Result<Self, NnError> {
        let first = *items.first().ok_or(NnError::EmptyAverage)?;
        for it in items {
            it.check_dim("FastLayerNorm SWA", first.gamma.len())?;
        }
        let g_slices: Vec<&[f32]> = items.iter().map(|it| it.gamma.as_slice()).collect();
        let b_slices: Vec<&[f32]> = items.iter().map(|it| it.beta.as_slice()).collect();
        Ok(Self {
            gamma: average_slices(&g_slices)?,
            beta: average_slices(&b_slices)?,
            eps: first.eps,
        })
    }
}

/// Pre-LN Residual Block with `FiLM` Rule Conditioning:
/// `x + fc2(GELU(ln2(fc1(ln1(x))) * (1 + gamma) + beta))`, where `[gamma, beta] = film_fc(rule_emb)`.
#[derive(Clone, Debug)]
pub struct FastResBlock {
    pub ln1: FastLayerNorm,
    pub fc1: FastLinear,
    pub ln2: FastLayerNorm,
    pub film_fc: FastLinear,
    pub fc2: FastLinear,
}

impl FastResBlock {
    /// Forward pass using a precomputed `[gamma, beta]` `FiLM` modulation vector of length `2 * H`.
    #[inline]
    pub fn forward_with_film(
        &self,
        x: &[f32],
        film: &[f32],
        out: &mut [f32],
        s1: &mut [f32],
        s2: &mut [f32],
    ) {
        let h = x.len();
        debug_assert_eq!(film.len(), h * 2);
        debug_assert_eq!(out.len(), h);
        debug_assert_eq!(s1.len(), h);
        debug_assert_eq!(s2.len(), h);
        self.ln1.forward_to(x, s1);
        self.fc1.forward(s1, s2);
        self.ln2.forward_in_place(s2);
        for i in 0..h {
            s2[i] = fast_gelu(s2[i] * (1.0 + film[i]) + film[h + i]);
        }
        self.fc2.forward(s2, out);
        for i in 0..h {
            out[i] += x[i];
        }
    }

    /// Forward pass computing `FiLM` modulation on the fly from `rule_emb`.
    #[inline]
    pub fn forward(
        &self,
        x: &[f32],
        rule_emb: &[f32],
        out: &mut [f32],
        s1: &mut [f32],
        s2: &mut [f32],
        film: &mut [f32],
    ) {
        self.film_fc.forward(rule_emb, film);
        self.forward_with_film(x, film, out, s1, s2);
    }

    /// Batched forward pass across `b` states sharing a single precomputed `[gamma, beta]` `FiLM`
    /// modulation vector of length `2 * H` (skips `film_fc` GEMM across same-ruleset batches).
    #[inline]
    pub fn forward_batch_with_shared_film<const H: usize>(
        &self,
        b: usize,
        xs: &[[f32; H]],
        film: &[f32],
        outs: &mut [[f32; H]],
        s1s: &mut [[f32; H]],
        s2s: &mut [[f32; H]],
    ) {
        debug_assert_eq!(film.len(), H * 2);
        for r in 0..b {
            self.ln1.forward_to(&xs[r], &mut s1s[r]);
        }
        self.fc1.forward_batch::<H, H>(&s1s[..b], &mut s2s[..b]);
        for r in 0..b {
            self.ln2.forward_in_place(&mut s2s[r]);
            let s2 = &mut s2s[r];
            for i in 0..H {
                s2[i] = fast_gelu(s2[i] * (1.0 + film[i]) + film[H + i]);
            }
        }
        self.fc2.forward_batch::<H, H>(&s2s[..b], &mut outs[..b]);
        for r in 0..b {
            for i in 0..H {
                outs[r][i] += xs[r][i];
            }
        }
    }

    /// Batched forward pass across `b` states (`H2` must equal `2 * H`).
    #[inline]
    pub fn forward_batch<const H: usize, const RH: usize, const H2: usize>(
        &self,
        b: usize,
        xs: &[[f32; H]],
        rule_embs: &[[f32; RH]],
        outs: &mut [[f32; H]],
        s1s: &mut [[f32; H]],
        s2s: &mut [[f32; H]],
        films: &mut [[f32; H2]],
    ) {
        debug_assert_eq!(H2, H * 2);
        for r in 0..b {
            self.ln1.forward_to(&xs[r], &mut s1s[r]);
        }
        self.fc1.forward_batch::<H, H>(&s1s[..b], &mut s2s[..b]);
        self.film_fc
            .forward_batch::<RH, H2>(&rule_embs[..b], &mut films[..b]);
        for r in 0..b {
            self.ln2.forward_in_place(&mut s2s[r]);
            let f = &films[r];
            let s2 = &mut s2s[r];
            for i in 0..H {
                s2[i] = fast_gelu(s2[i] * (1.0 + f[i]) + f[H + i]);
            }
        }
        self.fc2.forward_batch::<H, H>(&s2s[..b], &mut outs[..b]);
        for r in 0..b {
            for i in 0..H {
                outs[r][i] += xs[r][i];
            }
        }
    }

    pub fn check_dims(
        &self,
        prefix: &str,
        hidden_dim: usize,
        rule_hidden_dim: usize,
    ) -> Result<(), NnError> {
        self.ln1.check_dim(&format!("{prefix}.ln1"), hidden_dim)?;
        self.fc1
            .check_dims(&format!("{prefix}.fc1"), hidden_dim, hidden_dim)?;
        self.ln2.check_dim(&format!("{prefix}.ln2"), hidden_dim)?;
        self.film_fc.check_dims(
            &format!("{prefix}.film_fc"),
            rule_hidden_dim,
            hidden_dim * 2,
        )?;
        self.fc2
            .check_dims(&format!("{prefix}.fc2"), hidden_dim, hidden_dim)?;
        Ok(())
    }

    /// Validates that all five sublayers (`ln1`, `fc1`, `ln2`, `film_fc`, `fc2`) are finite and `f16`-safe.
    pub fn validate_f16_finite(&self, prefix: &str) -> Result<(), NnError> {
        self.ln1.validate_finite(&format!("{prefix}.ln1"))?;
        self.fc1.validate_f16_finite(&format!("{prefix}.fc1"))?;
        self.ln2.validate_finite(&format!("{prefix}.ln2"))?;
        self.film_fc
            .validate_f16_finite(&format!("{prefix}.film_fc"))?;
        self.fc2.validate_f16_finite(&format!("{prefix}.fc2"))?;
        Ok(())
    }

    pub fn write_bytes_f16(&self, buf: &mut Vec<u8>) {
        self.ln1.write_bytes(buf);
        self.fc1.write_bytes_f16(buf);
        self.ln2.write_bytes(buf);
        self.film_fc.write_bytes_f16(buf);
        self.fc2.write_bytes_f16(buf);
    }

    pub fn read_bytes_f16(cursor: &mut BinaryCursor<'_>) -> Result<Self, NnError> {
        Ok(Self {
            ln1: FastLayerNorm::read_bytes(cursor)?,
            fc1: FastLinear::read_bytes_f16(cursor)?,
            ln2: FastLayerNorm::read_bytes(cursor)?,
            film_fc: FastLinear::read_bytes_f16(cursor)?,
            fc2: FastLinear::read_bytes_f16(cursor)?,
        })
    }

    pub fn average(items: &[&Self]) -> Result<Self, NnError> {
        let ln1s: Vec<&FastLayerNorm> = items.iter().map(|b| &b.ln1).collect();
        let fc1s: Vec<&FastLinear> = items.iter().map(|b| &b.fc1).collect();
        let ln2s: Vec<&FastLayerNorm> = items.iter().map(|b| &b.ln2).collect();
        let films: Vec<&FastLinear> = items.iter().map(|b| &b.film_fc).collect();
        let fc2s: Vec<&FastLinear> = items.iter().map(|b| &b.fc2).collect();
        Ok(Self {
            ln1: FastLayerNorm::average(&ln1s)?,
            fc1: FastLinear::average(&fc1s)?,
            ln2: FastLayerNorm::average(&ln2s)?,
            film_fc: FastLinear::average(&films)?,
            fc2: FastLinear::average(&fc2s)?,
        })
    }
}
