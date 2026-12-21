#![allow(
    clippy::large_stack_arrays,
    clippy::needless_range_loop,
    clippy::too_many_arguments
)]
use crate::encoder::{
    v4_to_v5_action_col, v4_to_v5_state_col, ACTION_DIM, MAX_CANDIDATE_ACTIONS, MAX_PLAYERS,
    RULE_DIM, STATE_DIM, V4_ACTION_DIM, V4_STATE_DIM, V6_ACTION_DIM,
};

pub const HIDDEN_DIM: usize = 512;
pub const RULE_HIDDEN_DIM: usize = 64;
pub const ACTION_HIDDEN_DIM: usize = 128;
pub const ATTN_HEADS: usize = 4;
pub const ATTN_HEAD_DIM: usize = ACTION_HIDDEN_DIM / ATTN_HEADS; // 32
pub const NUM_RES_BLOCKS: usize = 6;
pub const MAX_LEAF_BATCH: usize = 8;

const LAZ3_MAGIC: &[u8; 4] = b"LAZ3";
const LAZ4_MAGIC: &[u8; 4] = b"LAZ4";

/// Pure-Rust IEEE-754 binary16 (f16) encoder for compact WASM weight serialization (~7.5 MB).
#[inline]
pub fn f32_to_f16(val: f32) -> u16 {
    let bits = val.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let mant = bits & 0x007f_ffff;

    if exp == 255 {
        return sign | 0x7c00 | if mant != 0 { 0x0200 } else { 0 };
    }
    let new_exp = exp - 127 + 15;
    if new_exp >= 31 {
        return sign | 0x7c00;
    }
    if new_exp <= 0 {
        if new_exp < -10 {
            return sign;
        }
        let shifted = (mant | 0x0080_0000) >> (14 - new_exp);
        return sign | (shifted as u16);
    }
    let rounded = (mant + 0x0000_1000) >> 13;
    if rounded >= 0x0400 {
        let bumped = new_exp + 1;
        if bumped >= 31 {
            return sign | 0x7c00;
        }
        return sign | ((bumped as u16) << 10);
    }
    sign | ((new_exp as u16) << 10) | (rounded as u16)
}

/// Pure-Rust IEEE-754 binary16 (f16) decoder.
#[inline]
pub fn f16_to_f32(h: u16) -> f32 {
    let sign = ((h & 0x8000) as u32) << 16;
    let exp = ((h >> 10) & 0x1f) as u32;
    let mant = (h & 0x03ff) as u32;

    if exp == 0 {
        if mant == 0 {
            return f32::from_bits(sign);
        }
        let mut m = mant;
        let mut e = 127i32 - 14;
        while (m & 0x0400) == 0 {
            m <<= 1;
            e -= 1;
        }
        m &= 0x03ff;
        return f32::from_bits(sign | ((e as u32) << 23) | (m << 13));
    }
    if exp == 31 {
        return f32::from_bits(sign | 0x7f80_0000 | (mant << 13));
    }
    f32::from_bits(sign | ((exp + 127 - 15) << 23) | (mant << 13))
}

#[cfg(target_os = "macos")]
#[link(name = "Accelerate", kind = "framework")]
unsafe extern "C" {
    fn cblas_sgemv(
        order: i32,
        trans: i32,
        m: i32,
        n: i32,
        alpha: f32,
        a: *const f32,
        lda: i32,
        x: *const f32,
        incx: i32,
        beta: f32,
        y: *mut f32,
        incy: i32,
    );
    fn cblas_sgemm(
        order: i32,
        transa: i32,
        transb: i32,
        m: i32,
        n: i32,
        k: i32,
        alpha: f32,
        a: *const f32,
        lda: i32,
        b: *const f32,
        ldb: i32,
        beta: f32,
        c: *mut f32,
        ldc: i32,
    );
}

#[cfg(target_os = "macos")]
const CBLAS_ROW_MAJOR: i32 = 101;
#[cfg(target_os = "macos")]
const CBLAS_NO_TRANS: i32 = 111;
#[cfg(target_os = "macos")]
const CBLAS_TRANS: i32 = 112;

/// Hardware-accelerated f32 dot product: explicit ARM64 NEON `vfmaq_f32` on Apple Silicon,
/// with 8-wide portable fallback on WASM / other targets.
#[inline]
fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
    debug_assert_eq!(a.len(), b.len());
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON is mandatory on all aarch64 targets (Apple Silicon).
        unsafe { dot_f32_neon(a, b) }
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        dot_f32_scalar(a, b)
    }
}

#[cfg(target_arch = "aarch64")]
#[inline]
unsafe fn dot_f32_neon(a: &[f32], b: &[f32]) -> f32 {
    use std::arch::aarch64::{vdupq_n_f32, vfmaq_f32, vld1q_f32, vaddq_f32, vaddvq_f32};
    unsafe {
        let len = a.len();
        let pa = a.as_ptr();
        let pb = b.as_ptr();
        let mut acc0 = vdupq_n_f32(0.0);
        let mut acc1 = vdupq_n_f32(0.0);
        let mut acc2 = vdupq_n_f32(0.0);
        let mut acc3 = vdupq_n_f32(0.0);
        let mut i = 0usize;
        while i + 16 <= len {
            acc0 = vfmaq_f32(acc0, vld1q_f32(pa.add(i)), vld1q_f32(pb.add(i)));
            acc1 = vfmaq_f32(acc1, vld1q_f32(pa.add(i + 4)), vld1q_f32(pb.add(i + 4)));
            acc2 = vfmaq_f32(acc2, vld1q_f32(pa.add(i + 8)), vld1q_f32(pb.add(i + 8)));
            acc3 = vfmaq_f32(acc3, vld1q_f32(pa.add(i + 12)), vld1q_f32(pb.add(i + 12)));
            i += 16;
        }
        while i + 4 <= len {
            acc0 = vfmaq_f32(acc0, vld1q_f32(pa.add(i)), vld1q_f32(pb.add(i)));
            i += 4;
        }
        let sum_v = vaddq_f32(vaddq_f32(acc0, acc1), vaddq_f32(acc2, acc3));
        let mut sum = vaddvq_f32(sum_v);
        while i < len {
            sum += *pa.add(i) * *pb.add(i);
            i += 1;
        }
        sum
    }
}

#[cfg(not(target_arch = "aarch64"))]
#[inline]
fn dot_f32_scalar(a: &[f32], b: &[f32]) -> f32 {
    let mut s0 = 0.0f32;
    let mut s1 = 0.0f32;
    let mut s2 = 0.0f32;
    let mut s3 = 0.0f32;
    let mut s4 = 0.0f32;
    let mut s5 = 0.0f32;
    let mut s6 = 0.0f32;
    let mut s7 = 0.0f32;
    let chunks_a = a.chunks_exact(8);
    let chunks_b = b.chunks_exact(8);
    let rem_a = chunks_a.remainder();
    let rem_b = chunks_b.remainder();
    for (ca, cb) in chunks_a.zip(chunks_b) {
        s0 += ca[0] * cb[0];
        s1 += ca[1] * cb[1];
        s2 += ca[2] * cb[2];
        s3 += ca[3] * cb[3];
        s4 += ca[4] * cb[4];
        s5 += ca[5] * cb[5];
        s6 += ca[6] * cb[6];
        s7 += ca[7] * cb[7];
    }
    let mut sum = ((s0 + s1) + (s2 + s3)) + ((s4 + s5) + (s6 + s7));
    for (&xa, &xb) in rem_a.iter().zip(rem_b.iter()) {
        sum += xa * xb;
    }
    sum
}

#[cfg(all(target_arch = "aarch64", not(target_os = "macos")))]
#[inline]
unsafe fn matvec_4rows_neon(
    w_t: &[f32],
    b: &[f32],
    x: &[f32],
    out: &mut [f32],
    in_dim: usize,
    out_dim: usize,
) {
    use std::arch::aarch64::*;
    unsafe {
        let px = x.as_ptr();
        let pw = w_t.as_ptr();
        let mut o = 0usize;
        while o + 4 <= out_dim {
            let r0 = pw.add(o * in_dim);
            let r1 = pw.add((o + 1) * in_dim);
            let r2 = pw.add((o + 2) * in_dim);
            let r3 = pw.add((o + 3) * in_dim);
            let mut a0 = vdupq_n_f32(0.0);
            let mut a1 = vdupq_n_f32(0.0);
            let mut a2 = vdupq_n_f32(0.0);
            let mut a3 = vdupq_n_f32(0.0);
            let mut i = 0usize;
            while i + 4 <= in_dim {
                let xv0 = vld1q_f32(px.add(i));
                a0 = vfmaq_f32(a0, vld1q_f32(r0.add(i)), xv0);
                a1 = vfmaq_f32(a1, vld1q_f32(r1.add(i)), xv0);
                a2 = vfmaq_f32(a2, vld1q_f32(r2.add(i)), xv0);
                a3 = vfmaq_f32(a3, vld1q_f32(r3.add(i)), xv0);
                i += 4;
            }
            let mut s0 = b[o] + vaddvq_f32(a0);
            let mut s1 = b[o + 1] + vaddvq_f32(a1);
            let mut s2 = b[o + 2] + vaddvq_f32(a2);
            let mut s3 = b[o + 3] + vaddvq_f32(a3);
            while i < in_dim {
                let xi = *px.add(i);
                s0 += *r0.add(i) * xi;
                s1 += *r1.add(i) * xi;
                s2 += *r2.add(i) * xi;
                s3 += *r3.add(i) * xi;
                i += 1;
            }
            out[o] = s0;
            out[o + 1] = s1;
            out[o + 2] = s2;
            out[o + 3] = s3;
            o += 4;
        }
        while o < out_dim {
            out[o] = b[o] + dot_f32_neon(&w_t[o * in_dim..(o + 1) * in_dim], x);
            o += 1;
        }
    }
}

#[derive(Clone, Debug)]
pub struct FastLinear {
    pub in_dim: usize,
    pub out_dim: usize,
    /// Stored transposed as `[out_dim, in_dim]` for contiguous SIMD/BLAS products.
    pub w_t: Vec<f32>,
    pub b: Vec<f32>,
}

impl FastLinear {
    /// Hardware-accelerated matrix-vector product (Apple AMX via Accelerate on macOS, NEON on aarch64, portable SIMD elsewhere).
    #[inline]
    pub fn forward(&self, x: &[f32], out: &mut [f32]) {
        debug_assert_eq!(x.len(), self.in_dim);
        debug_assert_eq!(out.len(), self.out_dim);
        #[cfg(target_os = "macos")]
        {
            out.copy_from_slice(&self.b);
            unsafe {
                cblas_sgemv(
                    CBLAS_ROW_MAJOR,
                    CBLAS_NO_TRANS,
                    self.out_dim as i32,
                    self.in_dim as i32,
                    1.0,
                    self.w_t.as_ptr(),
                    self.in_dim as i32,
                    x.as_ptr(),
                    1,
                    1.0,
                    out.as_mut_ptr(),
                    1,
                );
            }
        }
        #[cfg(all(target_arch = "aarch64", not(target_os = "macos")))]
        unsafe {
            matvec_4rows_neon(&self.w_t, &self.b, x, out, self.in_dim, self.out_dim);
        }
        #[cfg(all(not(target_arch = "aarch64"), not(target_os = "macos")))]
        {
            let in_dim = self.in_dim;
            for o in 0..self.out_dim {
                let row = &self.w_t[o * in_dim..(o + 1) * in_dim];
                out[o] = self.b[o] + dot_f32(row, x);
            }
        }
    }

    /// Batched linear projection across `K` action tokens (`[K, IN] × [OUT, IN]^T + b`).
    /// Dispatches directly to Apple Silicon AMX `cblas_sgemm` on macOS!
    #[inline]
    pub fn forward_batch<const IN: usize, const OUT: usize>(
        &self,
        xs: &[[f32; IN]],
        outs: &mut [[f32; OUT]],
    ) {
        debug_assert_eq!(IN, self.in_dim);
        debug_assert_eq!(OUT, self.out_dim);
        let k = xs.len();
        if k == 0 {
            return;
        }
        #[cfg(target_os = "macos")]
        {
            for row in outs.iter_mut().take(k) {
                row.copy_from_slice(&self.b);
            }
            unsafe {
                cblas_sgemm(
                    CBLAS_ROW_MAJOR,
                    CBLAS_NO_TRANS,
                    CBLAS_TRANS,
                    k as i32,
                    OUT as i32,
                    IN as i32,
                    1.0,
                    xs.as_ptr().cast::<f32>(),
                    IN as i32,
                    self.w_t.as_ptr(),
                    IN as i32,
                    1.0,
                    outs.as_mut_ptr().cast::<f32>(),
                    OUT as i32,
                );
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            for t in 0..k {
                self.forward(&xs[t], &mut outs[t]);
            }
        }
    }

    pub fn zeros(in_dim: usize, out_dim: usize) -> Self {
        Self {
            in_dim,
            out_dim,
            w_t: vec![0.0f32; out_dim * in_dim],
            b: vec![0.0f32; out_dim],
        }
    }

    /// Deterministic small Xavier initialization used for newly introduced input encoders (e.g. `rule_fc`
    /// when warm-starting from a `LAZ3` v4 checkpoint) so downstream zero-initialized `FiLM` layers
    /// immediately receive rich gradients on GPU step 1 while preserving exact v4 outputs at step 0.
    pub fn xavier_deterministic(in_dim: usize, out_dim: usize, seed: u64) -> Self {
        let scale = (2.0 / ((in_dim + out_dim) as f32)).sqrt();
        let mut s = seed ^ 0x9E37_79B9_7F4A_7C15;
        let mut w_t = Vec::with_capacity(out_dim * in_dim);
        for _ in 0..(out_dim * in_dim) {
            s = s
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let u = (((s >> 33) as f32) / (u32::MAX as f32)) * 2.0 - 1.0;
            w_t.push(u * scale);
        }
        Self {
            in_dim,
            out_dim,
            w_t,
            b: vec![0.0f32; out_dim],
        }
    }

    /// Widens the input dimension of a linear layer using a column index mapper, zero-filling all new columns.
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

    fn write_bytes_f16(&self, buf: &mut Vec<u8>) {
        buf.extend_from_slice(&(self.in_dim as u32).to_le_bytes());
        buf.extend_from_slice(&(self.out_dim as u32).to_le_bytes());
        for &v in &self.w_t {
            buf.extend_from_slice(&f32_to_f16(v).to_le_bytes());
        }
        for &v in &self.b {
            buf.extend_from_slice(&v.to_le_bytes());
        }
    }

    fn read_bytes_f16(cursor: &mut &[u8]) -> Result<Self, String> {
        let in_dim = read_u32(cursor)? as usize;
        let out_dim = read_u32(cursor)? as usize;
        let w_t = read_f16_vec(cursor, in_dim * out_dim)?;
        let b = read_f32_vec(cursor, out_dim)?;
        Ok(Self {
            in_dim,
            out_dim,
            w_t,
            b,
        })
    }
}

#[derive(Clone, Debug)]
pub struct FastLayerNorm {
    pub gamma: Vec<f32>,
    pub beta: Vec<f32>,
    pub eps: f32,
}

impl FastLayerNorm {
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

    fn write_bytes(&self, buf: &mut Vec<u8>) {
        buf.extend_from_slice(&(self.gamma.len() as u32).to_le_bytes());
        buf.extend_from_slice(&self.eps.to_le_bytes());
        for &v in &self.gamma {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.beta {
            buf.extend_from_slice(&v.to_le_bytes());
        }
    }

    fn read_bytes(cursor: &mut &[u8]) -> Result<Self, String> {
        let dim = read_u32(cursor)? as usize;
        let eps = read_f32(cursor)?;
        let gamma = read_f32_vec(cursor, dim)?;
        let beta = read_f32_vec(cursor, dim)?;
        Ok(Self { gamma, beta, eps })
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
    #[inline]
    pub fn forward(
        &self,
        x: &[f32; HIDDEN_DIM],
        rule_emb: &[f32; RULE_HIDDEN_DIM],
        out: &mut [f32; HIDDEN_DIM],
        s1: &mut [f32; HIDDEN_DIM],
        s2: &mut [f32; HIDDEN_DIM],
        film: &mut [f32; HIDDEN_DIM * 2],
    ) {
        self.ln1.forward_to(x, s1);
        self.fc1.forward(s1, s2);
        self.ln2.forward_in_place(s2);
        self.film_fc.forward(rule_emb, film);
        for i in 0..HIDDEN_DIM {
            s2[i] = fast_gelu(s2[i] * (1.0 + film[i]) + film[HIDDEN_DIM + i]);
        }
        self.fc2.forward(s2, out);
        for i in 0..HIDDEN_DIM {
            out[i] += x[i];
        }
    }

    #[inline]
    pub fn forward_batch(
        &self,
        b: usize,
        xs: &[[f32; HIDDEN_DIM]],
        rule_embs: &[[f32; RULE_HIDDEN_DIM]],
        outs: &mut [[f32; HIDDEN_DIM]],
        s1s: &mut [[f32; HIDDEN_DIM]],
        s2s: &mut [[f32; HIDDEN_DIM]],
        films: &mut [[f32; HIDDEN_DIM * 2]],
    ) {
        for r in 0..b {
            self.ln1.forward_to(&xs[r], &mut s1s[r]);
        }
        self.fc1
            .forward_batch::<HIDDEN_DIM, HIDDEN_DIM>(&s1s[..b], &mut s2s[..b]);
        self.film_fc
            .forward_batch::<RULE_HIDDEN_DIM, { HIDDEN_DIM * 2 }>(&rule_embs[..b], &mut films[..b]);
        for r in 0..b {
            self.ln2.forward_in_place(&mut s2s[r]);
            let f = &films[r];
            let s2 = &mut s2s[r];
            for i in 0..HIDDEN_DIM {
                s2[i] = fast_gelu(s2[i] * (1.0 + f[i]) + f[HIDDEN_DIM + i]);
            }
        }
        self.fc2
            .forward_batch::<HIDDEN_DIM, HIDDEN_DIM>(&s2s[..b], &mut outs[..b]);
        for r in 0..b {
            for i in 0..HIDDEN_DIM {
                outs[r][i] += xs[r][i];
            }
        }
    }

    fn write_bytes_f16(&self, buf: &mut Vec<u8>) {
        self.ln1.write_bytes(buf);
        self.fc1.write_bytes_f16(buf);
        self.ln2.write_bytes(buf);
        self.film_fc.write_bytes_f16(buf);
        self.fc2.write_bytes_f16(buf);
    }

    fn read_bytes_f16_v4(cursor: &mut &[u8]) -> Result<Self, String> {
        Ok(Self {
            ln1: FastLayerNorm::read_bytes(cursor)?,
            fc1: FastLinear::read_bytes_f16(cursor)?,
            ln2: FastLayerNorm::read_bytes(cursor)?,
            film_fc: FastLinear::zeros(RULE_HIDDEN_DIM, HIDDEN_DIM * 2),
            fc2: FastLinear::read_bytes_f16(cursor)?,
        })
    }

    fn read_bytes_f16_v5(cursor: &mut &[u8]) -> Result<Self, String> {
        Ok(Self {
            ln1: FastLayerNorm::read_bytes(cursor)?,
            fc1: FastLinear::read_bytes_f16(cursor)?,
            ln2: FastLayerNorm::read_bytes(cursor)?,
            film_fc: FastLinear::read_bytes_f16(cursor)?,
            fc2: FastLinear::read_bytes_f16(cursor)?,
        })
    }
}

#[inline]
pub fn fast_gelu(x: f32) -> f32 {
    let z = x * std::f32::consts::FRAC_1_SQRT_2;
    let sign = if z < 0.0 { -1.0 } else { 1.0 };
    let az = z.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * az);
    let poly = t
        * (0.254_829_6
            + t * (-0.284_496_72 + t * (1.421_413_8 + t * (-1.453_152_1 + t * 1.061_405_4))));
    let erf = sign * (1.0 - poly * (-az * az).exp());
    0.5 * x * (1.0 + erf)
}

#[inline]
pub fn gelu_in_place(x: &mut [f32]) {
    for v in x.iter_mut() {
        *v = fast_gelu(*v);
    }
}

/// Pure-Rust f32 inference mirror of the v5 `6×512` FiLM-Conditioned Pre-LN `ResNet` + Action-Set
/// Self-Attention `LabyrinthNet`. Serializes to compact `LAZ4` (`f16` weights + `f32` biases/LayerNorms, ~8.2 MB)
/// and transparently upgrades legacy `LAZ3` v4 checkpoints for zero-regression cross-version warm-starting.
#[derive(Clone, Debug)]
pub struct FastNet {
    pub rule_fc: FastLinear,
    pub in_fc: FastLinear,
    pub in_ln: FastLayerNorm,
    pub res_blocks: Vec<FastResBlock>,
    pub trunk_ln: FastLayerNorm,
    pub val_fc1: FastLinear,
    pub val_fc2: FastLinear,
    pub state_to_act: FastLinear,
    pub act_fc1: FastLinear,
    pub act_ln1: FastLayerNorm,
    // Action-Set Multi-Head Self-Attention block
    pub attn_ln: FastLayerNorm,
    pub attn_qkv: FastLinear,
    pub attn_out: FastLinear,
    pub act_ffn_ln: FastLayerNorm,
    pub act_ffn1: FastLinear,
    pub act_ffn2: FastLinear,
    // Final action scoring head
    pub act_score: FastLinear,
    pub act_out: FastLinear,
}

impl FastNet {
    #[inline]
    fn softmax_value(v_logits: &[f32; MAX_PLAYERS], player_count: usize) -> [f32; MAX_PLAYERS] {
        let mut v_probs = [0.0f32; MAX_PLAYERS];
        let mut v_max = f32::NEG_INFINITY;
        for i in 0..player_count {
            if v_logits[i] > v_max {
                v_max = v_logits[i];
            }
        }
        let mut v_sum = 0.0f32;
        for i in 0..player_count {
            let e = (v_logits[i] - v_max).exp();
            v_probs[i] = e;
            v_sum += e;
        }
        let inv = 1.0 / v_sum.max(1e-12);
        for i in 0..player_count {
            v_probs[i] *= inv;
        }
        v_probs
    }

    /// Evaluates the Action-Set Multi-Head Self-Attention policy head from an already-projected
    /// state embedding `s_proj` (`ACTION_HIDDEN_DIM`) and `K` candidate action feature vectors.
    fn evaluate_actions_from_proj(
        &self,
        s_proj: &[f32; ACTION_HIDDEN_DIM],
        action_feats: &[[f32; ACTION_DIM]],
    ) -> (Vec<f32>, Vec<f32>) {
        let k = action_feats.len();
        if k == 0 {
            return (Vec::new(), Vec::new());
        }

        // 1. Project Candidate Actions into Action-Set Token Space (K × 128) via batched GEMM
        let mut tokens = [[0.0f32; ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS];
        self.act_fc1
            .forward_batch::<ACTION_DIM, ACTION_HIDDEN_DIM>(action_feats, &mut tokens[..k]);
        for i in 0..k {
            self.act_ln1.forward_in_place(&mut tokens[i]);
            for j in 0..ACTION_HIDDEN_DIM {
                tokens[i][j] = fast_gelu(tokens[i][j] + s_proj[j]);
            }
        }

        // 2. Action-Set Multi-Head Self-Attention (4 heads × 32 dim) with batched QKV & Out projections
        let mut ln_tokens = [[0.0f32; ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS];
        for i in 0..k {
            self.attn_ln.forward_to(&tokens[i], &mut ln_tokens[i]);
        }
        let mut qkv_buf = [[0.0f32; ACTION_HIDDEN_DIM * 3]; MAX_CANDIDATE_ACTIONS];
        self.attn_qkv
            .forward_batch::<ACTION_HIDDEN_DIM, { ACTION_HIDDEN_DIM * 3 }>(
                &ln_tokens[..k],
                &mut qkv_buf[..k],
            );

        let inv_sqrt_d = 1.0 / (ATTN_HEAD_DIM as f32).sqrt();
        let mut attn_concat = [[0.0f32; ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS];
        let mut scores = [0.0f32; MAX_CANDIDATE_ACTIONS];

        for i in 0..k {
            for h in 0..ATTN_HEADS {
                let h_off = h * ATTN_HEAD_DIM;
                let q = &qkv_buf[i][h_off..h_off + ATTN_HEAD_DIM];
                let mut smax = f32::NEG_INFINITY;
                for j in 0..k {
                    let k_vec = &qkv_buf[j]
                        [ACTION_HIDDEN_DIM + h_off..ACTION_HIDDEN_DIM + h_off + ATTN_HEAD_DIM];
                    let sc = dot_f32(q, k_vec) * inv_sqrt_d;
                    scores[j] = sc;
                    if sc > smax {
                        smax = sc;
                    }
                }
                let mut ssum = 0.0f32;
                for j in 0..k {
                    let e = (scores[j] - smax).exp();
                    scores[j] = e;
                    ssum += e;
                }
                let inv_s = 1.0 / ssum.max(1e-12);
                let out_slice = &mut attn_concat[i][h_off..h_off + ATTN_HEAD_DIM];
                for j in 0..k {
                    let w = scores[j] * inv_s;
                    let v_vec = &qkv_buf[j][2 * ACTION_HIDDEN_DIM + h_off
                        ..2 * ACTION_HIDDEN_DIM + h_off + ATTN_HEAD_DIM];
                    for d in 0..ATTN_HEAD_DIM {
                        out_slice[d] += w * v_vec[d];
                    }
                }
            }
        }

        let mut attn_proj = [[0.0f32; ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS];
        self.attn_out
            .forward_batch::<ACTION_HIDDEN_DIM, ACTION_HIDDEN_DIM>(
                &attn_concat[..k],
                &mut attn_proj[..k],
            );
        for i in 0..k {
            for d in 0..ACTION_HIDDEN_DIM {
                tokens[i][d] += attn_proj[i][d];
            }
            self.act_ffn_ln.forward_to(&tokens[i], &mut ln_tokens[i]);
        }

        // 3. Batched Action FFN + Final Policy Logits
        let mut ffn_h = [[0.0f32; ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS];
        self.act_ffn1
            .forward_batch::<ACTION_HIDDEN_DIM, ACTION_HIDDEN_DIM>(
                &ln_tokens[..k],
                &mut ffn_h[..k],
            );
        for i in 0..k {
            gelu_in_place(&mut ffn_h[i]);
        }
        self.act_ffn2
            .forward_batch::<ACTION_HIDDEN_DIM, ACTION_HIDDEN_DIM>(
                &ffn_h[..k],
                &mut attn_proj[..k],
            );
        for i in 0..k {
            for d in 0..ACTION_HIDDEN_DIM {
                tokens[i][d] += attn_proj[i][d];
            }
        }

        let mut score_h = [[0.0f32; 64]; MAX_CANDIDATE_ACTIONS];
        self.act_score
            .forward_batch::<ACTION_HIDDEN_DIM, 64>(&tokens[..k], &mut score_h[..k]);
        let mut raw_logits = Vec::with_capacity(k);
        let mut p_max = f32::NEG_INFINITY;
        let mut out_scalar = [0.0f32; 1];
        for i in 0..k {
            gelu_in_place(&mut score_h[i]);
            self.act_out.forward(&score_h[i], &mut out_scalar);
            let l = out_scalar[0];
            if l > p_max {
                p_max = l;
            }
            raw_logits.push(l);
        }

        let mut priors = Vec::with_capacity(k);
        let mut p_sum = 0.0f32;
        for &l in &raw_logits {
            let e = (l - p_max).exp();
            priors.push(e);
            p_sum += e;
        }
        let inv_p = 1.0 / p_sum.max(1e-12);
        for p in &mut priors {
            *p *= inv_p;
        }
        (raw_logits, priors)
    }

    /// Evaluates `(v_probs, raw_policy_logits, policy_priors)` for a single state and up to 64 candidate actions.
    pub fn evaluate_with_logits(
        &self,
        state_feat: &[f32; STATE_DIM],
        action_feats: &[[f32; ACTION_DIM]],
        player_count: usize,
    ) -> ([f32; MAX_PLAYERS], Vec<f32>, Vec<f32>) {
        let mut rule_emb = [0.0f32; RULE_HIDDEN_DIM];
        self.rule_fc.forward(&state_feat[0..RULE_DIM], &mut rule_emb);
        gelu_in_place(&mut rule_emb);

        let mut ha = [0.0f32; HIDDEN_DIM];
        let mut hb = [0.0f32; HIDDEN_DIM];
        let mut s1 = [0.0f32; HIDDEN_DIM];
        let mut s2 = [0.0f32; HIDDEN_DIM];
        let mut film = [0.0f32; HIDDEN_DIM * 2];

        self.in_fc.forward(state_feat, &mut ha);
        self.in_ln.forward_in_place(&mut ha);
        gelu_in_place(&mut ha);

        let mut cur_a = true;
        for blk in &self.res_blocks {
            if cur_a {
                blk.forward(&ha, &rule_emb, &mut hb, &mut s1, &mut s2, &mut film);
            } else {
                blk.forward(&hb, &rule_emb, &mut ha, &mut s1, &mut s2, &mut film);
            }
            cur_a = !cur_a;
        }
        let h_final = if cur_a { &mut ha } else { &mut hb };
        self.trunk_ln.forward_in_place(h_final);

        let mut vh = [0.0f32; ACTION_HIDDEN_DIM];
        let mut v_logits = [0.0f32; MAX_PLAYERS];
        self.val_fc1.forward(h_final, &mut vh);
        gelu_in_place(&mut vh);
        self.val_fc2.forward(&vh, &mut v_logits);
        let v_probs = Self::softmax_value(&v_logits, player_count);

        if action_feats.is_empty() {
            return (v_probs, Vec::new(), Vec::new());
        }

        let mut s_proj = [0.0f32; ACTION_HIDDEN_DIM];
        self.state_to_act.forward(h_final, &mut s_proj);
        let (raw_logits, priors) = self.evaluate_actions_from_proj(&s_proj, action_feats);
        (v_probs, raw_logits, priors)
    }

    /// Batched MCTS leaf evaluation: runs the entire `6×512` FiLM-ResNet trunk, value head,
    /// and `state_to_act` across up to `MAX_LEAF_BATCH` leaves per Apple AMX `cblas_sgemm` call!
    pub fn evaluate_batch(
        &self,
        state_feats: &[[f32; STATE_DIM]],
        action_slices: &[&[[f32; ACTION_DIM]]],
        player_count: usize,
    ) -> Vec<([f32; MAX_PLAYERS], Vec<f32>, Vec<f32>)> {
        debug_assert_eq!(state_feats.len(), action_slices.len());
        let total = state_feats.len();
        if total == 0 {
            return Vec::new();
        }
        if total == 1 {
            return vec![self.evaluate_with_logits(&state_feats[0], action_slices[0], player_count)];
        }

        let mut results = Vec::with_capacity(total);
        let mut rule_in = [[0.0f32; RULE_DIM]; MAX_LEAF_BATCH];
        let mut rule_embs = [[0.0f32; RULE_HIDDEN_DIM]; MAX_LEAF_BATCH];
        let mut ha = [[0.0f32; HIDDEN_DIM]; MAX_LEAF_BATCH];
        let mut hb = [[0.0f32; HIDDEN_DIM]; MAX_LEAF_BATCH];
        let mut s1 = [[0.0f32; HIDDEN_DIM]; MAX_LEAF_BATCH];
        let mut s2 = [[0.0f32; HIDDEN_DIM]; MAX_LEAF_BATCH];
        let mut films = [[0.0f32; HIDDEN_DIM * 2]; MAX_LEAF_BATCH];
        let mut vh = [[0.0f32; ACTION_HIDDEN_DIM]; MAX_LEAF_BATCH];
        let mut v_logits = [[0.0f32; MAX_PLAYERS]; MAX_LEAF_BATCH];
        let mut s_projs = [[0.0f32; ACTION_HIDDEN_DIM]; MAX_LEAF_BATCH];

        let mut offset = 0usize;
        while offset < total {
            let b = (total - offset).min(MAX_LEAF_BATCH);
            let sf_chunk = &state_feats[offset..offset + b];

            for r in 0..b {
                rule_in[r].copy_from_slice(&sf_chunk[r][0..RULE_DIM]);
            }
            self.rule_fc
                .forward_batch::<RULE_DIM, RULE_HIDDEN_DIM>(&rule_in[..b], &mut rule_embs[..b]);
            for r in 0..b {
                gelu_in_place(&mut rule_embs[r]);
            }

            self.in_fc
                .forward_batch::<STATE_DIM, HIDDEN_DIM>(sf_chunk, &mut ha[..b]);
            for r in 0..b {
                self.in_ln.forward_in_place(&mut ha[r]);
                gelu_in_place(&mut ha[r]);
            }

            let mut cur_a = true;
            for blk in &self.res_blocks {
                if cur_a {
                    blk.forward_batch(
                        b,
                        &ha[..b],
                        &rule_embs[..b],
                        &mut hb[..b],
                        &mut s1[..b],
                        &mut s2[..b],
                        &mut films[..b],
                    );
                } else {
                    blk.forward_batch(
                        b,
                        &hb[..b],
                        &rule_embs[..b],
                        &mut ha[..b],
                        &mut s1[..b],
                        &mut s2[..b],
                        &mut films[..b],
                    );
                }
                cur_a = !cur_a;
            }
            let h_final = if cur_a { &mut ha[..b] } else { &mut hb[..b] };
            for r in 0..b {
                self.trunk_ln.forward_in_place(&mut h_final[r]);
            }

            self.val_fc1
                .forward_batch::<HIDDEN_DIM, ACTION_HIDDEN_DIM>(h_final, &mut vh[..b]);
            for r in 0..b {
                gelu_in_place(&mut vh[r]);
            }
            self.val_fc2
                .forward_batch::<ACTION_HIDDEN_DIM, MAX_PLAYERS>(&vh[..b], &mut v_logits[..b]);
            self.state_to_act
                .forward_batch::<HIDDEN_DIM, ACTION_HIDDEN_DIM>(h_final, &mut s_projs[..b]);

            for r in 0..b {
                let v_probs = Self::softmax_value(&v_logits[r], player_count);
                let af = action_slices[offset + r];
                if af.is_empty() {
                    results.push((v_probs, Vec::new(), Vec::new()));
                } else {
                    let (raw_logits, priors) = self.evaluate_actions_from_proj(&s_projs[r], af);
                    results.push((v_probs, raw_logits, priors));
                }
            }
            offset += b;
        }
        results
    }

    /// Convenience wrapper returning `(v_probs, policy_priors)`.
    #[inline]
    pub fn evaluate(
        &self,
        state_feat: &[f32; STATE_DIM],
        action_feats: &[[f32; ACTION_DIM]],
        player_count: usize,
    ) -> ([f32; MAX_PLAYERS], Vec<f32>) {
        let (v, _, p) = self.evaluate_with_logits(state_feat, action_feats, player_count);
        (v, p)
    }

    /// Serialize to self-describing `LAZ4` binary format (`f16` linear weights + `f32` biases/LayerNorms).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(9_000_000);
        buf.extend_from_slice(LAZ4_MAGIC);
        buf.extend_from_slice(&(RULE_DIM as u32).to_le_bytes());
        buf.extend_from_slice(&(STATE_DIM as u32).to_le_bytes());
        buf.extend_from_slice(&(ACTION_DIM as u32).to_le_bytes());
        buf.extend_from_slice(&(HIDDEN_DIM as u32).to_le_bytes());
        buf.extend_from_slice(&(RULE_HIDDEN_DIM as u32).to_le_bytes());
        buf.extend_from_slice(&(ACTION_HIDDEN_DIM as u32).to_le_bytes());
        buf.extend_from_slice(&(self.res_blocks.len() as u32).to_le_bytes());
        self.rule_fc.write_bytes_f16(&mut buf);
        self.in_fc.write_bytes_f16(&mut buf);
        self.in_ln.write_bytes(&mut buf);
        for blk in &self.res_blocks {
            blk.write_bytes_f16(&mut buf);
        }
        self.trunk_ln.write_bytes(&mut buf);
        self.val_fc1.write_bytes_f16(&mut buf);
        self.val_fc2.write_bytes_f16(&mut buf);
        self.state_to_act.write_bytes_f16(&mut buf);
        self.act_fc1.write_bytes_f16(&mut buf);
        self.act_ln1.write_bytes(&mut buf);
        self.attn_ln.write_bytes(&mut buf);
        self.attn_qkv.write_bytes_f16(&mut buf);
        self.attn_out.write_bytes_f16(&mut buf);
        self.act_ffn_ln.write_bytes(&mut buf);
        self.act_ffn1.write_bytes_f16(&mut buf);
        self.act_ffn2.write_bytes_f16(&mut buf);
        self.act_score.write_bytes_f16(&mut buf);
        self.act_out.write_bytes_f16(&mut buf);
        buf
    }

    /// Loads native `LAZ4` weights OR transparently adapts a `LAZ3` v4 checkpoint (`352/84`) into
    /// v5 (`384/96` + `FiLM`) with zero-regression column mapping and AdaLN-Zero `FiLM` initialization.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 24 {
            return Err("LAZ weights buffer too short".to_string());
        }
        if &bytes[..4] == LAZ4_MAGIC {
            if bytes.len() < 32 {
                return Err("Invalid LAZ4 weights header".to_string());
            }
            let mut cursor = &bytes[4..];
            let r_dim = read_u32(&mut cursor)? as usize;
            let s_dim = read_u32(&mut cursor)? as usize;
            let a_dim = read_u32(&mut cursor)? as usize;
            let h_dim = read_u32(&mut cursor)? as usize;
            let rh_dim = read_u32(&mut cursor)? as usize;
            let ah_dim = read_u32(&mut cursor)? as usize;
            let n_blocks = read_u32(&mut cursor)? as usize;
            if r_dim != RULE_DIM
                || s_dim != STATE_DIM
                || (a_dim != ACTION_DIM && a_dim != V6_ACTION_DIM)
                || h_dim != HIDDEN_DIM
                || rh_dim != RULE_HIDDEN_DIM
                || ah_dim != ACTION_HIDDEN_DIM
                || n_blocks != NUM_RES_BLOCKS
            {
                return Err(format!(
                    "LAZ4 dimension mismatch: file has ({r_dim},{s_dim},{a_dim},{h_dim},{rh_dim},{ah_dim},{n_blocks}), expected ({RULE_DIM},{STATE_DIM},{ACTION_DIM}|{V6_ACTION_DIM},{HIDDEN_DIM},{RULE_HIDDEN_DIM},{ACTION_HIDDEN_DIM},{NUM_RES_BLOCKS})"
                ));
            }
            let rule_fc = FastLinear::read_bytes_f16(&mut cursor)?;
            let in_fc = FastLinear::read_bytes_f16(&mut cursor)?;
            let in_ln = FastLayerNorm::read_bytes(&mut cursor)?;
            let mut res_blocks = Vec::with_capacity(n_blocks);
            for _ in 0..n_blocks {
                res_blocks.push(FastResBlock::read_bytes_f16_v5(&mut cursor)?);
            }
            let trunk_ln = FastLayerNorm::read_bytes(&mut cursor)?;
            let val_fc1 = FastLinear::read_bytes_f16(&mut cursor)?;
            let val_fc2 = FastLinear::read_bytes_f16(&mut cursor)?;
            let state_to_act = FastLinear::read_bytes_f16(&mut cursor)?;
            let act_fc1_raw = FastLinear::read_bytes_f16(&mut cursor)?;
            let act_fc1 = if a_dim == V6_ACTION_DIM {
                act_fc1_raw.widen_inputs(ACTION_DIM, |c| c)
            } else {
                act_fc1_raw
            };
            return Ok(Self {
                rule_fc,
                in_fc,
                in_ln,
                res_blocks,
                trunk_ln,
                val_fc1,
                val_fc2,
                state_to_act,
                act_fc1,
                act_ln1: FastLayerNorm::read_bytes(&mut cursor)?,
                attn_ln: FastLayerNorm::read_bytes(&mut cursor)?,
                attn_qkv: FastLinear::read_bytes_f16(&mut cursor)?,
                attn_out: FastLinear::read_bytes_f16(&mut cursor)?,
                act_ffn_ln: FastLayerNorm::read_bytes(&mut cursor)?,
                act_ffn1: FastLinear::read_bytes_f16(&mut cursor)?,
                act_ffn2: FastLinear::read_bytes_f16(&mut cursor)?,
                act_score: FastLinear::read_bytes_f16(&mut cursor)?,
                act_out: FastLinear::read_bytes_f16(&mut cursor)?,
            });
        }

        if &bytes[..4] == LAZ3_MAGIC {
            let mut cursor = &bytes[4..];
            let s_dim = read_u32(&mut cursor)? as usize;
            let a_dim = read_u32(&mut cursor)? as usize;
            let h_dim = read_u32(&mut cursor)? as usize;
            let ah_dim = read_u32(&mut cursor)? as usize;
            let n_blocks = read_u32(&mut cursor)? as usize;
            if s_dim != V4_STATE_DIM
                || a_dim != V4_ACTION_DIM
                || h_dim != HIDDEN_DIM
                || ah_dim != ACTION_HIDDEN_DIM
                || n_blocks != NUM_RES_BLOCKS
            {
                return Err(format!(
                    "LAZ3 dimension mismatch: file has ({s_dim},{a_dim},{h_dim},{ah_dim},{n_blocks}), expected ({V4_STATE_DIM},{V4_ACTION_DIM},{HIDDEN_DIM},{ACTION_HIDDEN_DIM},{NUM_RES_BLOCKS})"
                ));
            }
            let in_fc_v4 = FastLinear::read_bytes_f16(&mut cursor)?;
            let in_fc = in_fc_v4.widen_inputs(STATE_DIM, v4_to_v5_state_col);
            let in_ln = FastLayerNorm::read_bytes(&mut cursor)?;
            let mut res_blocks = Vec::with_capacity(n_blocks);
            for _ in 0..n_blocks {
                res_blocks.push(FastResBlock::read_bytes_f16_v4(&mut cursor)?);
            }
            let trunk_ln = FastLayerNorm::read_bytes(&mut cursor)?;
            let val_fc1 = FastLinear::read_bytes_f16(&mut cursor)?;
            let val_fc2 = FastLinear::read_bytes_f16(&mut cursor)?;
            let state_to_act = FastLinear::read_bytes_f16(&mut cursor)?;
            let act_fc1_v4 = FastLinear::read_bytes_f16(&mut cursor)?;
            let act_fc1 = act_fc1_v4.widen_inputs(ACTION_DIM, v4_to_v5_action_col);
            return Ok(Self {
                rule_fc: FastLinear::xavier_deterministic(RULE_DIM, RULE_HIDDEN_DIM, 202_605),
                in_fc,
                in_ln,
                res_blocks,
                trunk_ln,
                val_fc1,
                val_fc2,
                state_to_act,
                act_fc1,
                act_ln1: FastLayerNorm::read_bytes(&mut cursor)?,
                attn_ln: FastLayerNorm::read_bytes(&mut cursor)?,
                attn_qkv: FastLinear::read_bytes_f16(&mut cursor)?,
                attn_out: FastLinear::read_bytes_f16(&mut cursor)?,
                act_ffn_ln: FastLayerNorm::read_bytes(&mut cursor)?,
                act_ffn1: FastLinear::read_bytes_f16(&mut cursor)?,
                act_ffn2: FastLinear::read_bytes_f16(&mut cursor)?,
                act_score: FastLinear::read_bytes_f16(&mut cursor)?,
                act_out: FastLinear::read_bytes_f16(&mut cursor)?,
            });
        }

        Err("Invalid LAZ weights header (expected LAZ4 or LAZ3)".to_string())
    }

    /// Stochastic Weight Averaging (SWA): averages weights across multiple converged checkpoints
    /// for lower variance and higher peak Elo at zero inference cost.
    pub fn average(nets: &[&FastNet]) -> FastNet {
        assert!(!nets.is_empty(), "average requires at least one FastNet");
        let avg_vec = |slices: Vec<&[f32]>| -> Vec<f32> {
            let n = slices.len() as f32;
            let len = slices[0].len();
            let mut out = vec![0.0f32; len];
            for s in slices {
                for (o, &v) in out.iter_mut().zip(s.iter()) {
                    *o += v;
                }
            }
            for o in &mut out {
                *o /= n;
            }
            out
        };
        let avg_lin = |f: fn(&FastNet) -> &FastLinear| -> FastLinear {
            let first = f(nets[0]);
            FastLinear {
                in_dim: first.in_dim,
                out_dim: first.out_dim,
                w_t: avg_vec(nets.iter().map(|m| f(m).w_t.as_slice()).collect()),
                b: avg_vec(nets.iter().map(|m| f(m).b.as_slice()).collect()),
            }
        };
        let avg_ln = |f: fn(&FastNet) -> &FastLayerNorm| -> FastLayerNorm {
            let first = f(nets[0]);
            FastLayerNorm {
                gamma: avg_vec(nets.iter().map(|m| f(m).gamma.as_slice()).collect()),
                beta: avg_vec(nets.iter().map(|m| f(m).beta.as_slice()).collect()),
                eps: first.eps,
            }
        };
        let mut res_blocks = Vec::with_capacity(nets[0].res_blocks.len());
        for i in 0..nets[0].res_blocks.len() {
            res_blocks.push(FastResBlock {
                ln1: FastLayerNorm {
                    gamma: avg_vec(nets.iter().map(|m| m.res_blocks[i].ln1.gamma.as_slice()).collect()),
                    beta: avg_vec(nets.iter().map(|m| m.res_blocks[i].ln1.beta.as_slice()).collect()),
                    eps: nets[0].res_blocks[i].ln1.eps,
                },
                fc1: FastLinear {
                    in_dim: nets[0].res_blocks[i].fc1.in_dim,
                    out_dim: nets[0].res_blocks[i].fc1.out_dim,
                    w_t: avg_vec(nets.iter().map(|m| m.res_blocks[i].fc1.w_t.as_slice()).collect()),
                    b: avg_vec(nets.iter().map(|m| m.res_blocks[i].fc1.b.as_slice()).collect()),
                },
                ln2: FastLayerNorm {
                    gamma: avg_vec(nets.iter().map(|m| m.res_blocks[i].ln2.gamma.as_slice()).collect()),
                    beta: avg_vec(nets.iter().map(|m| m.res_blocks[i].ln2.beta.as_slice()).collect()),
                    eps: nets[0].res_blocks[i].ln2.eps,
                },
                film_fc: FastLinear {
                    in_dim: nets[0].res_blocks[i].film_fc.in_dim,
                    out_dim: nets[0].res_blocks[i].film_fc.out_dim,
                    w_t: avg_vec(nets.iter().map(|m| m.res_blocks[i].film_fc.w_t.as_slice()).collect()),
                    b: avg_vec(nets.iter().map(|m| m.res_blocks[i].film_fc.b.as_slice()).collect()),
                },
                fc2: FastLinear {
                    in_dim: nets[0].res_blocks[i].fc2.in_dim,
                    out_dim: nets[0].res_blocks[i].fc2.out_dim,
                    w_t: avg_vec(nets.iter().map(|m| m.res_blocks[i].fc2.w_t.as_slice()).collect()),
                    b: avg_vec(nets.iter().map(|m| m.res_blocks[i].fc2.b.as_slice()).collect()),
                },
            });
        }
        FastNet {
            rule_fc: avg_lin(|m| &m.rule_fc),
            in_fc: avg_lin(|m| &m.in_fc),
            in_ln: avg_ln(|m| &m.in_ln),
            res_blocks,
            trunk_ln: avg_ln(|m| &m.trunk_ln),
            val_fc1: avg_lin(|m| &m.val_fc1),
            val_fc2: avg_lin(|m| &m.val_fc2),
            state_to_act: avg_lin(|m| &m.state_to_act),
            act_fc1: avg_lin(|m| &m.act_fc1),
            act_ln1: avg_ln(|m| &m.act_ln1),
            attn_ln: avg_ln(|m| &m.attn_ln),
            attn_qkv: avg_lin(|m| &m.attn_qkv),
            attn_out: avg_lin(|m| &m.attn_out),
            act_ffn_ln: avg_ln(|m| &m.act_ffn_ln),
            act_ffn1: avg_lin(|m| &m.act_ffn1),
            act_ffn2: avg_lin(|m| &m.act_ffn2),
            act_score: avg_lin(|m| &m.act_score),
            act_out: avg_lin(|m| &m.act_out),
        }
    }
}

fn read_u32(cursor: &mut &[u8]) -> Result<u32, String> {
    if cursor.len() < 4 {
        return Err("Unexpected EOF reading u32".to_string());
    }
    let arr = [cursor[0], cursor[1], cursor[2], cursor[3]];
    *cursor = &cursor[4..];
    Ok(u32::from_le_bytes(arr))
}

fn read_f32(cursor: &mut &[u8]) -> Result<f32, String> {
    Ok(f32::from_bits(read_u32(cursor)?))
}

fn read_f32_vec(cursor: &mut &[u8], len: usize) -> Result<Vec<f32>, String> {
    let byte_len = len * 4;
    if cursor.len() < byte_len {
        return Err(format!("Unexpected EOF reading {len} f32s"));
    }
    let mut out = Vec::with_capacity(len);
    for chunk in cursor[..byte_len].as_chunks::<4>().0 {
        out.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    *cursor = &cursor[byte_len..];
    Ok(out)
}

fn read_f16_vec(cursor: &mut &[u8], len: usize) -> Result<Vec<f32>, String> {
    let byte_len = len * 2;
    if cursor.len() < byte_len {
        return Err(format!("Unexpected EOF reading {len} f16s"));
    }
    let mut out = Vec::with_capacity(len);
    for chunk in cursor[..byte_len].as_chunks::<2>().0 {
        out.push(f16_to_f32(u16::from_le_bytes([chunk[0], chunk[1]])));
    }
    *cursor = &cursor[byte_len..];
    Ok(out)
}
