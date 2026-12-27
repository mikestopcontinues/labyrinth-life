#[inline]
pub(super) unsafe fn dot_f32_neon(a: &[f32], b: &[f32]) -> f32 {
    use std::arch::aarch64::{vaddq_f32, vaddvq_f32, vdupq_n_f32, vfmaq_f32, vld1q_f32};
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

#[cfg(not(target_os = "macos"))]
#[inline]
pub(super) unsafe fn matvec_4rows_neon(
    w_t: &[f32],
    b: &[f32],
    x: &[f32],
    out: &mut [f32],
    in_dim: usize,
    out_dim: usize,
) {
    use std::arch::aarch64::{vaddvq_f32, vdupq_n_f32, vfmaq_f32, vld1q_f32};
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

#[inline]
pub(super) unsafe fn axpy_32_neon(dst: &mut [f32], src: &[f32], w: f32) {
    use std::arch::aarch64::{vdupq_n_f32, vfmaq_f32, vld1q_f32, vst1q_f32};
    unsafe {
        let vw = vdupq_n_f32(w);
        let pd = dst.as_mut_ptr();
        let ps = src.as_ptr();
        for off in [0usize, 4, 8, 12, 16, 20, 24, 28] {
            let d = vld1q_f32(pd.add(off));
            let s = vld1q_f32(ps.add(off));
            vst1q_f32(pd.add(off), vfmaq_f32(d, s, vw));
        }
    }
}
