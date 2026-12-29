#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

//! Pure-Rust, zero-Burn, `wasm32`-safe neural runtime shared by 2P–6P (`lablife-ai`) and
//! 1P Solo (`lablife-solo-ai`):
//! - IEEE-754 `f16` serialization & little-endian cursor (`f16`)
//! - Unified Accelerate / ARM64 NEON / `x86_64` AVX2+FMA / scalar linear algebra (`linalg`)
//! - Shared `FastLinear`, `FastLayerNorm`, and Pre-LN `FiLM` `FastResBlock` (`layers`)
//! - Self-describing `LLNN` weight and `LLRB` replay-shard envelopes (`envelope`)
//! - Declarative compile-time `FeatureSchema` + `FeatureWriter` (`features`)
//! - Shared Gumbel math, `LeafCache`, and SWA slice averaging (`search`, `swa`)

pub mod action_set;
pub mod envelope;
pub mod error;
pub mod f16;
pub mod features;
pub mod layers;
pub mod linalg;
pub mod search;
pub mod swa;

pub use action_set::{
    ACTION_SET_DIM, ACTION_SET_HEAD_DIM, ACTION_SET_HEADS, ACTION_SET_SCORE_DIM, ActionSetScratch,
    FastActionSetBlock,
};

pub use envelope::{
    LLNN_MAGIC, LLNN_SCHEMA_VERSION, LLRB_MAGIC, LLRB_SCHEMA_VERSION, LlnnHeader, ModelDims,
    ModelFamily, ReplayShardHeader,
};
pub use error::NnError;
pub use f16::{
    BinaryCursor, F16_MAX_FINITE, f16_to_f32, f32_to_f16, f32_to_f16_sat, write_f16_slice,
    write_f32, write_f32_slice, write_u32, write_u64,
};
pub use features::{FeatureGroup, FeatureSchema, FeatureWriter};
pub use layers::{FastLayerNorm, FastLinear, FastResBlock};
pub use linalg::{
    axpy_32, dot_f32, dot_f32_scalar, fast_gelu, fast_sigmoid, gelu_in_place, matvec, sgemm_batch,
    softmax_from_logits, softmax_in_place,
};
pub use search::{
    AsyncLeafEvaluator, GumbelHalving, GumbelSigma, HalvingRounding, LeafCache,
    gumbel_completed_q_policy, gumbel_phase_count, gumbel_phase_visits, gumbel_sigma_scaled,
    gumbel_v_mix, poll_ready_once, sample_gumbel_from_unit, select_gumbel_root_index,
    select_weighted_index,
};
pub use swa::average_slices;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f16_roundtrip_normal_subnormal_and_special_values() {
        for &v in &[
            0.0f32, -0.0, 1.0, -1.0, 0.5, 3.140_625, -42.5, 65504.0, -65504.0,
        ] {
            let h = f32_to_f16(v);
            let back = f16_to_f32(h);
            assert!(
                (v - back).abs() <= v.abs() * 1e-3 + 1e-6,
                "f16 roundtrip drift for {v}: got {back}"
            );
        }
        // Subnormal preserves sign & small magnitude
        let sub = f16_to_f32(f32_to_f16(1e-5));
        assert!(sub > 0.0 && sub < 1e-4);
        // Infinity & NaN
        assert!(f16_to_f32(f32_to_f16(f32::INFINITY)).is_infinite());
        assert!(f16_to_f32(f32_to_f16(f32::NEG_INFINITY)).is_infinite());
        assert!(f16_to_f32(f32_to_f16(f32::NAN)).is_nan());
    }

    #[test]
    fn f32_to_f16_sat_maps_nan_to_zero_and_clamps_overflow_to_finite_bounds() {
        // Every NaN variant maps to exact +0.0 (0x0000).
        for nan in [
            f32::NAN,
            -f32::NAN,
            f32::from_bits(0x7fc0_1234),
            f32::from_bits(0xff80_0001),
        ] {
            assert_eq!(f32_to_f16_sat(nan), 0x0000, "NaN must map to +0.0");
        }
        // Values exceeding f16 range (including the 65520.0 round-to-inf boundary and ±Inf) saturate cleanly.
        let max_bits = f32_to_f16(F16_MAX_FINITE);
        let min_bits = f32_to_f16(-F16_MAX_FINITE);
        assert_eq!(max_bits, 0x7bff);
        assert_eq!(min_bits, 0xfbff);
        for &hi in &[65_504.0f32, 65_520.0, 100_000.0, f32::MAX, f32::INFINITY] {
            let h = f32_to_f16_sat(hi);
            assert_eq!(h, max_bits, "overflow positive {hi} must clamp to +65504");
            assert_eq!(f16_to_f32(h), F16_MAX_FINITE);
        }
        for &lo in &[
            -65_504.0f32,
            -65_520.0,
            -100_000.0,
            f32::MIN,
            f32::NEG_INFINITY,
        ] {
            let h = f32_to_f16_sat(lo);
            assert_eq!(h, min_bits, "overflow negative {lo} must clamp to -65504");
            assert_eq!(f16_to_f32(h), -F16_MAX_FINITE);
        }
        // In-range finite values match f32_to_f16 bit-for-bit.
        for &v in &[
            0.0f32,
            -0.0,
            1.0,
            -1.0,
            1e-5,
            -0.176_776_7,
            123.456,
            -4096.5,
        ] {
            assert_eq!(f32_to_f16_sat(v), f32_to_f16(v));
            assert!(f16_to_f32(f32_to_f16_sat(v)).is_finite());
        }
    }

    #[test]
    fn simd_dot_matvec_and_sgemm_match_scalar_reference() {
        let a: Vec<f32> = (0..131).map(|i| ((i as f32) * 0.137).sin()).collect();
        let b: Vec<f32> = (0..131).map(|i| ((i as f32) * 0.271).cos()).collect();
        let d_fast = dot_f32(&a, &b);
        let d_ref = dot_f32_scalar(&a, &b);
        assert!(
            (d_fast - d_ref).abs() < 1e-4,
            "dot_f32 parity failed: {d_fast} vs {d_ref}"
        );

        let lin = FastLinear::xavier_deterministic(64, 32, 777);
        let xs: Vec<[f32; 64]> = (0..7)
            .map(|r| core::array::from_fn(|c| (((r * 64 + c) as f32) * 0.07).sin()))
            .collect();
        let mut batch_out = vec![[0.0f32; 32]; xs.len()];
        lin.forward_batch::<64, 32>(&xs, &mut batch_out);
        for (r, x) in xs.iter().enumerate() {
            let mut single_out = [0.0f32; 32];
            lin.forward(x, &mut single_out);
            for o in 0..32 {
                let expected = lin.b[o] + dot_f32_scalar(&lin.w_t[o * 64..(o + 1) * 64], x);
                assert!((single_out[o] - expected).abs() < 1e-4);
                assert!((batch_out[r][o] - expected).abs() < 1e-4);
            }
        }

        let mut dst = [1.0f32; 32];
        let src: [f32; 32] = core::array::from_fn(|i| i as f32 * 0.25);
        axpy_32(&mut dst, &src, 0.5);
        for i in 0..32 {
            assert!((dst[i] - (1.0 + 0.5 * src[i])).abs() < 1e-6);
        }
    }

    #[test]
    fn llnn_envelope_roundtrip_and_strict_mismatch_rejection() {
        let dims = ModelDims {
            rule_dim: 64,
            state_dim: 384,
            action_dim: 112,
            hidden_dim: 512,
            rule_hidden_dim: 64,
            action_hidden_dim: 128,
            num_blocks: 6,
        };
        let hdr = LlnnHeader::new(ModelFamily::MpAz, dims, 0x1234_5678_9abc_def0);
        let mut buf = Vec::new();
        hdr.write(&mut buf);
        assert_eq!(buf.len(), LlnnHeader::BYTE_LEN);

        let mut cur = BinaryCursor::new(&buf);
        let parsed = LlnnHeader::read(&mut cur).expect("read LLNN header");
        assert!(cur.is_empty());
        assert_eq!(parsed, hdr);
        assert!(
            parsed
                .validate_exact(ModelFamily::MpAz, dims, 0x1234_5678_9abc_def0)
                .is_ok()
        );

        // Reject wrong family
        assert!(matches!(
            parsed.validate_exact(ModelFamily::SoloAz, dims, 0x1234_5678_9abc_def0),
            Err(NnError::FamilyMismatch { .. })
        ));
        // Reject wrong encoder_hash
        assert!(matches!(
            parsed.validate_exact(ModelFamily::MpAz, dims, 0xdead_beef),
            Err(NnError::EncoderHashMismatch { .. })
        ));
        // Allow widening action_dim (112 -> 128) via validate_with_action_dims
        let wider = ModelDims {
            action_dim: 128,
            ..dims
        };
        assert!(
            parsed
                .validate_with_action_dims(ModelFamily::MpAz, wider, &[112], 0x9999)
                .is_ok()
        );
    }

    #[test]
    fn feature_schema_and_writer_are_deterministic_and_exact() {
        const SCHEMA_A: FeatureSchema = FeatureSchema::new(
            1,
            &[
                FeatureGroup {
                    name: "rule",
                    len: 4,
                },
                FeatureGroup {
                    name: "board",
                    len: 3,
                },
            ],
        );
        const SCHEMA_B: FeatureSchema = FeatureSchema::new(
            1,
            &[
                FeatureGroup {
                    name: "rule",
                    len: 4,
                },
                FeatureGroup {
                    name: "board_v2",
                    len: 3,
                },
            ],
        );
        assert_eq!(SCHEMA_A.total_dim(), 7);
        assert_ne!(SCHEMA_A.schema_hash(), SCHEMA_B.schema_hash());

        let mut buf = [0.0f32; 7];
        let mut w = FeatureWriter::new(&mut buf);
        w.push(0.5);
        w.push_bool(true);
        w.push_slice(&[2.0, 3.0]);
        w.push_one_hot(1, 3);
        w.finish();
        assert_eq!(buf, [0.5, 1.0, 2.0, 3.0, 0.0, 1.0, 0.0]);
    }

    #[test]
    fn swa_and_res_block_and_leaf_cache_behave_cleanly() {
        let a = FastLinear::xavier_deterministic(8, 4, 1);
        let b = FastLinear::xavier_deterministic(8, 4, 2);
        let avg = FastLinear::average(&[&a, &b]).expect("swa");
        for i in 0..avg.w_t.len() {
            assert!((avg.w_t[i] - f32::midpoint(a.w_t[i], b.w_t[i])).abs() < 1e-6);
        }

        let mut cache: LeafCache<f32> = LeafCache::new(2);
        assert_eq!(cache.get(1), None);
        cache.insert(1, 0.42);
        cache.insert(2, 0.99);
        assert_eq!(cache.get(1), Some(&0.42));
        assert_eq!(cache.hits(), 1);
        assert_eq!(cache.misses(), 1);
        cache.insert(3, 0.5);
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn xavier_deterministic_is_symmetric_and_loaders_reject_non_finite_values() {
        let lin = FastLinear::xavier_deterministic(64, 64, 12345);
        let scale = (2.0 / 128.0_f32).sqrt();
        let pos = lin.w_t.iter().filter(|&&w| w > 0.0).count();
        let neg = lin.w_t.iter().filter(|&&w| w < 0.0).count();
        assert!(
            pos > 1500 && neg > 1500,
            "expected symmetric weights, got pos={pos}, neg={neg}"
        );
        assert!(
            lin.w_t
                .iter()
                .all(|&w| w.is_finite() && w.abs() <= scale + 1e-6)
        );

        // FastLinear::read_bytes_f16 rejects NaN/Inf in w_t and b
        let mut bad_w = FastLinear::zeros(2, 2);
        bad_w.w_t[0] = f32::NAN;
        let mut buf = Vec::new();
        bad_w.write_bytes_f16(&mut buf);
        assert!(matches!(
            FastLinear::read_bytes_f16(&mut BinaryCursor::new(&buf)),
            Err(NnError::NonFiniteValue("FastLinear.w_t"))
        ));

        let mut bad_b = FastLinear::zeros(2, 2);
        bad_b.b[1] = f32::INFINITY;
        buf.clear();
        bad_b.write_bytes_f16(&mut buf);
        assert!(matches!(
            FastLinear::read_bytes_f16(&mut BinaryCursor::new(&buf)),
            Err(NnError::NonFiniteValue("FastLinear.b"))
        ));

        // FastLayerNorm::read_bytes rejects NaN/Inf in gamma and beta
        let mut bad_g = FastLayerNorm::identity(2);
        bad_g.gamma[0] = f32::NEG_INFINITY;
        buf.clear();
        bad_g.write_bytes(&mut buf);
        assert!(matches!(
            FastLayerNorm::read_bytes(&mut BinaryCursor::new(&buf)),
            Err(NnError::NonFiniteValue("FastLayerNorm.gamma"))
        ));

        let mut bad_beta = FastLayerNorm::identity(2);
        bad_beta.beta[1] = f32::NAN;
        buf.clear();
        bad_beta.write_bytes(&mut buf);
        assert!(matches!(
            FastLayerNorm::read_bytes(&mut BinaryCursor::new(&buf)),
            Err(NnError::NonFiniteValue("FastLayerNorm.beta"))
        ));

        // softmax_in_place falls back cleanly on all non-finite combinations
        for mut logits in [
            vec![f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY],
            vec![f32::NAN, f32::NAN],
            vec![f32::INFINITY, 1.0, 2.0],
            vec![1.0, f32::NAN, f32::NEG_INFINITY],
        ] {
            softmax_in_place(&mut logits);
            assert!(logits.iter().all(|v| v.is_finite() && *v >= 0.0));
            let sum: f32 = logits.iter().sum();
            assert!(
                (sum - 1.0).abs() < 1e-5,
                "softmax sum drifted: {sum} for {logits:?}"
            );
        }
    }

    #[test]
    fn layer_validators_accept_valid_and_reject_nonfinite_overflow_and_bad_eps() {
        // FastLinear: valid at exact ±F16_MAX_FINITE bounds
        let mut lin = FastLinear::xavier_deterministic(4, 3, 7);
        lin.w_t[0] = F16_MAX_FINITE;
        lin.w_t[1] = -F16_MAX_FINITE;
        assert!(lin.validate_f16_finite("fc").is_ok());

        for &bad_w in &[
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            F16_MAX_FINITE + 1.0,
            -70_000.0,
        ] {
            let mut l = FastLinear::zeros(2, 2);
            l.w_t[3] = bad_w;
            let err = l
                .validate_f16_finite("proj")
                .expect_err("bad weight must fail");
            assert!(matches!(err, NnError::InvalidWeightF16 { index: 3, .. }));
            assert!(
                err.to_string().contains("proj.w_t[3]"),
                "unexpected err: {err}"
            );
        }
        for &bad_b in &[f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut l = FastLinear::zeros(2, 2);
            l.b[1] = bad_b;
            let err = l
                .validate_f16_finite("proj")
                .expect_err("bad bias must fail");
            assert!(matches!(
                err,
                NnError::NonFiniteParam {
                    param: "b",
                    index: 1,
                    ..
                }
            ));
            assert!(
                err.to_string().contains("proj.b[1]"),
                "unexpected err: {err}"
            );
        }

        // FastLayerNorm: valid identity vs bad eps / gamma / beta
        let ln = FastLayerNorm::identity(4);
        assert!(ln.validate_finite("ln").is_ok());
        for &bad_eps in &[0.0, -1e-5, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut bad = FastLayerNorm::identity(4);
            bad.eps = bad_eps;
            let err = bad
                .validate_finite("ln_eps")
                .expect_err("non-positive or non-finite eps must fail");
            assert!(matches!(err, NnError::InvalidLayerNormEpsInLayer { .. }));
            assert!(err.to_string().contains("ln_eps"), "unexpected err: {err}");
        }
        let mut bad_g = FastLayerNorm::identity(4);
        bad_g.gamma[2] = f32::INFINITY;
        assert!(
            bad_g
                .validate_finite("ln_g")
                .expect_err("inf gamma")
                .to_string()
                .contains("ln_g.gamma[2]")
        );
        let mut bad_beta = FastLayerNorm::identity(4);
        bad_beta.beta[1] = f32::NAN;
        assert!(
            bad_beta
                .validate_finite("ln_b")
                .expect_err("nan beta")
                .to_string()
                .contains("ln_b.beta[1]")
        );

        // FastResBlock: delegates across all 5 sublayers
        let make_block = || FastResBlock {
            ln1: FastLayerNorm::identity(4),
            fc1: FastLinear::xavier_deterministic(4, 4, 1),
            ln2: FastLayerNorm::identity(4),
            film_fc: FastLinear::zeros(2, 8),
            fc2: FastLinear::xavier_deterministic(4, 4, 2),
        };
        assert!(make_block().validate_f16_finite("res[0]").is_ok());

        let mut b1 = make_block();
        b1.ln1.eps = 0.0;
        assert!(
            b1.validate_f16_finite("res[0]")
                .expect_err("ln1")
                .to_string()
                .contains("res[0].ln1")
        );

        let mut b2 = make_block();
        b2.fc1.w_t[0] = 65_520.0;
        assert!(
            b2.validate_f16_finite("res[1]")
                .expect_err("fc1")
                .to_string()
                .contains("res[1].fc1.w_t[0]")
        );

        let mut b3 = make_block();
        b3.ln2.eps = f32::NAN;
        assert!(
            b3.validate_f16_finite("res[2]")
                .expect_err("ln2")
                .to_string()
                .contains("res[2].ln2")
        );

        let mut b4 = make_block();
        b4.film_fc.w_t[5] = f32::NAN;
        assert!(
            b4.validate_f16_finite("res[3]")
                .expect_err("film_fc")
                .to_string()
                .contains("res[3].film_fc.w_t[5]")
        );

        let mut b5 = make_block();
        b5.fc2.b[2] = f32::NEG_INFINITY;
        assert!(
            b5.validate_f16_finite("res[4]")
                .expect_err("fc2")
                .to_string()
                .contains("res[4].fc2.b[2]")
        );
    }
}
