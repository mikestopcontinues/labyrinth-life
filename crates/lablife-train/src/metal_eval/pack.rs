use lablife_ai::encoder::{ACTION_DIM, MAX_CANDIDATE_ACTIONS, RULE_DIM, STATE_DIM};
use lablife_ai::fast_net::{ACTION_HIDDEN_DIM, HIDDEN_DIM, NUM_RES_BLOCKS};

/// Maximum states in one packed Metal batch.
pub const METAL_MAX_B: usize = 2048;
/// Maximum packed action tokens (`sum K_b`) in one Metal batch (supports full `B=1024 @ K=64`).
pub const METAL_MAX_T: usize = 65_536;

const _: () = assert!(
    MAX_CANDIDATE_ACTIONS <= 64,
    "ragged_mha threadgroup Ks/Vs[64][32] requires MAX_CANDIDATE_ACTIONS <= 64"
);
const _: () = assert!(
    METAL_MAX_B.is_multiple_of(64) && METAL_MAX_T.is_multiple_of(64),
    "direct simdgroup_load 64x64 GEMM requires METAL_MAX_B and METAL_MAX_T to be multiples of 64"
);
const _: () = assert!(
    STATE_DIM.is_multiple_of(4)
        && RULE_DIM == 64
        && RULE_K_PAD == 64
        && ACTION_DIM.is_multiple_of(4)
        && HIDDEN_DIM == 512
        && ACTION_HIDDEN_DIM == 128
        && NUM_RES_BLOCKS == 6,
    "Wave 4+ vectorized Metal kernels require exact 4-aligned dims, RULE_DIM=64, HIDDEN=512, ACT=128, 6 ResBlocks"
);

pub const RULE_K_PAD: usize = RULE_DIM.div_ceil(32) * 32;
pub const STATE_K_PAD: usize = STATE_DIM.div_ceil(32) * 32;
pub const ACT_K_PAD: usize = ACTION_DIM.div_ceil(32) * 32;
pub(super) const ALL_FILM_OUT_DIM: usize = NUM_RES_BLOCKS * HIDDEN_DIM * 2;

/// Fast `ARMv8` `AdvSIMD` saturating `f32 -> f16` (`[-65504.0, 65504.0]`) with zero-padding to `dst.len()`.
/// Matches Metal `to_half_sat(float)` (IEEE-754 round-to-nearest-even) across all lanes `0..src.len()`
/// while mapping any `NaN` cleanly to `+0.0` so no non-finite or `FP16_MAX` spike can ever enter the GPU.
#[inline]
unsafe fn pack_chunks8_f32_to_f16_neon(sp: *const f32, dp: *mut u16, chunks8: usize) {
    debug_assert!(chunks8 > 0);
    let max_bits: u32 = 65_504.0f32.to_bits();
    let min_bits: u32 = (-65_504.0f32).to_bits();
    // SAFETY: Caller guarantees `sp` is valid for `chunks8 * 8` f32 reads and `dp` is valid for
    // `chunks8 * 8` u16 writes. Uses base ARMv8.0-A AdvSIMD (`dup`, `ld1`, `fcmeq`, `and`,
    // `fminnm`, `fmaxnm`, `fcvtn`, `fcvtn2`, `st1`). `fcmeq(v, v)` produces all-ones for non-NaN
    // and all-zeros for NaN, mapping NaNs to `+0.0` before clamping to `[-65504.0, +65504.0]`.
    unsafe {
        core::arch::asm!(
            "dup v2.4s, {maxb:w}",
            "dup v3.4s, {minb:w}",
            "2:",
            "ld1 {{v0.4s, v1.4s}}, [{sp}], #32",
            "fcmeq v4.4s, v0.4s, v0.4s",
            "fcmeq v5.4s, v1.4s, v1.4s",
            "and v0.16b, v0.16b, v4.16b",
            "and v1.16b, v1.16b, v5.16b",
            "fminnm v0.4s, v0.4s, v2.4s",
            "fminnm v1.4s, v1.4s, v2.4s",
            "fmaxnm v0.4s, v0.4s, v3.4s",
            "fmaxnm v1.4s, v1.4s, v3.4s",
            "fcvtn  v0.4h, v0.4s",
            "fcvtn2 v0.8h, v1.4s",
            "st1 {{v0.8h}}, [{dp}], #16",
            "subs {rem}, {rem}, #1",
            "b.ne 2b",
            sp = inout(reg) sp => _,
            dp = inout(reg) dp => _,
            rem = inout(reg) chunks8 => _,
            maxb = in(reg) max_bits,
            minb = in(reg) min_bits,
            out("v0") _,
            out("v1") _,
            out("v2") _,
            out("v3") _,
            out("v4") _,
            out("v5") _,
            options(nostack),
        );
    }
}

/// Fast `ARMv8` `AdvSIMD` saturating `f32 -> f16` (`[-65504.0, 65504.0]`) with zero-padding to `dst.len()`.
/// Panics safely if `dst.len() < src.len()`. Guarantees bit-exact IEEE-754 ties-to-even rounding and
/// `NaN -> +0.0` across both bulk 8-wide lanes and any odd tail (`src.len() % 8 != 0`).
#[inline]
pub fn pack_f32_to_f16_sat_padded(src: &[f32], dst: &mut [u16]) {
    let n = src.len();
    // Structural bounds check: panics unconditionally in release builds if `dst.len() < src.len()`.
    let (dst_body, dst_pad) = dst.split_at_mut(n);
    let chunks8 = n / 8;
    if chunks8 > 0 {
        // SAFETY: `dst_body.len() == src.len() == n >= chunks8 * 8`.
        unsafe {
            pack_chunks8_f32_to_f16_neon(src.as_ptr(), dst_body.as_mut_ptr(), chunks8);
        }
    }
    let tail_start = chunks8 * 8;
    let rem_n = n - tail_start;
    if rem_n > 0 {
        // Route any odd tail through the exact same 1-chunk NEON kernel so rounding & NaN handling
        // are 100% invariant across lane position.
        let mut tail_in = [0.0f32; 8];
        let mut tail_out = [0u16; 8];
        tail_in[..rem_n].copy_from_slice(&src[tail_start..]);
        // SAFETY: `tail_in` and `tail_out` both have length 8 (`1 * 8`).
        unsafe {
            pack_chunks8_f32_to_f16_neon(tail_in.as_ptr(), tail_out.as_mut_ptr(), 1);
        }
        dst_body[tail_start..].copy_from_slice(&tail_out[..rem_n]);
    }
    dst_pad.fill(0);
}
