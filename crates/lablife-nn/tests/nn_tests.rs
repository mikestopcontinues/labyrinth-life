use lablife_nn::{
    BinaryCursor, FastLayerNorm, FastLinear, FastResBlock, LLNN_SCHEMA_VERSION,
    LLRB_SCHEMA_VERSION, LlnnHeader, ModelDims, ModelFamily, NnError, ReplayShardHeader, dot_f32,
    dot_f32_scalar, fast_gelu, matvec, sgemm_batch,
};

#[test]
fn replay_shard_header_roundtrip_and_corrupt_rejection() {
    for family in [ModelFamily::MpAz, ModelFamily::SoloAz] {
        let hdr = ReplayShardHeader::new(family, 384, 128, 0xfeed_face_cafe_beef, 1024);
        let mut buf = Vec::new();
        hdr.write(&mut buf);
        assert_eq!(buf.len(), ReplayShardHeader::BYTE_LEN);

        let mut cur = BinaryCursor::new(&buf);
        let parsed = ReplayShardHeader::read(&mut cur).expect("read LLRB header");
        assert!(cur.ensure_eof().is_ok());
        assert_eq!(parsed, hdr);
        assert!(
            parsed
                .validate(family, 384, 128, 0xfeed_face_cafe_beef)
                .is_ok()
        );
    }

    let valid = ReplayShardHeader::new(ModelFamily::MpAz, 384, 128, 0x1122_3344_5566_7788, 50);
    let mut raw = Vec::new();
    valid.write(&mut raw);

    // 1. Wrong magic
    let mut bad_magic = raw.clone();
    bad_magic[0..4].copy_from_slice(b"NOPE");
    assert!(matches!(
        ReplayShardHeader::read(&mut BinaryCursor::new(&bad_magic)),
        Err(NnError::InvalidMagic {
            expected: "LLRB",
            ..
        })
    ));

    // 2. Unsupported schema version
    let mut bad_ver = raw.clone();
    bad_ver[4..8].copy_from_slice(&(LLRB_SCHEMA_VERSION + 1).to_le_bytes());
    assert!(matches!(
        ReplayShardHeader::read(&mut BinaryCursor::new(&bad_ver)),
        Err(NnError::UnsupportedVersion {
            format: "LLRB",
            found,
            expected: LLRB_SCHEMA_VERSION,
        }) if found == LLRB_SCHEMA_VERSION + 1
    ));

    // 3. Unknown family id
    let mut bad_fam = raw.clone();
    bad_fam[8..12].copy_from_slice(&99u32.to_le_bytes());
    assert!(matches!(
        ReplayShardHeader::read(&mut BinaryCursor::new(&bad_fam)),
        Err(NnError::UnknownFamily(99))
    ));

    // 4. Truncated buffer at multiple offsets
    for trunc in [0usize, 3, 4, 8, 16, ReplayShardHeader::BYTE_LEN - 1] {
        assert!(matches!(
            ReplayShardHeader::read(&mut BinaryCursor::new(&raw[..trunc])),
            Err(NnError::ShortBuffer { .. })
        ));
    }

    // 5. Validation mismatches: family, state_dim, action_dim, encoder_hash
    assert!(matches!(
        valid.validate(ModelFamily::SoloAz, 384, 128, 0x1122_3344_5566_7788),
        Err(NnError::FamilyMismatch { .. })
    ));
    assert!(matches!(
        valid.validate(ModelFamily::MpAz, 380, 128, 0x1122_3344_5566_7788),
        Err(NnError::DimensionMismatch { .. })
    ));
    assert!(matches!(
        valid.validate(ModelFamily::MpAz, 384, 112, 0x1122_3344_5566_7788),
        Err(NnError::DimensionMismatch { .. })
    ));
    assert!(matches!(
        valid.validate(ModelFamily::MpAz, 384, 128, 0xdead_beef),
        Err(NnError::EncoderHashMismatch { .. })
    ));
    // Zeroed encoder_hash MUST be rejected on both header and expected side
    let zero_shard = ReplayShardHeader::new(ModelFamily::MpAz, 384, 128, 0, 10);
    assert!(matches!(
        zero_shard.validate(ModelFamily::MpAz, 384, 128, 0x1122_3344_5566_7788),
        Err(NnError::EncoderHashMismatch { found: 0, .. })
    ));
    assert!(matches!(
        valid.validate(ModelFamily::MpAz, 384, 128, 0),
        Err(NnError::EncoderHashMismatch { expected: 0, .. })
    ));
}

#[test]
fn llnn_header_read_and_validate_negative_cases() {
    let dims = ModelDims {
        rule_dim: 64,
        state_dim: 384,
        action_dim: 128,
        hidden_dim: 512,
        rule_hidden_dim: 64,
        action_hidden_dim: 128,
        num_blocks: 6,
    };
    let hdr = LlnnHeader::new(ModelFamily::MpAz, dims, 0xabcd_ef01_2345_6789);
    let mut raw = Vec::new();
    hdr.write(&mut raw);
    assert_eq!(raw.len(), LlnnHeader::BYTE_LEN);

    // Wrong magic
    let mut bad_magic = raw.clone();
    bad_magic[0..4].copy_from_slice(b"LAZ4");
    assert!(matches!(
        LlnnHeader::read(&mut BinaryCursor::new(&bad_magic)),
        Err(NnError::InvalidMagic {
            expected: "LLNN",
            ..
        })
    ));

    // Unsupported version
    let mut bad_ver = raw.clone();
    bad_ver[4..8].copy_from_slice(&(LLNN_SCHEMA_VERSION + 7).to_le_bytes());
    assert!(matches!(
        LlnnHeader::read(&mut BinaryCursor::new(&bad_ver)),
        Err(NnError::UnsupportedVersion {
            format: "LLNN",
            found,
            expected: LLNN_SCHEMA_VERSION,
        }) if found == LLNN_SCHEMA_VERSION + 7
    ));

    // Unknown family
    let mut bad_fam = raw.clone();
    bad_fam[8..12].copy_from_slice(&0u32.to_le_bytes());
    assert!(matches!(
        LlnnHeader::read(&mut BinaryCursor::new(&bad_fam)),
        Err(NnError::UnknownFamily(0))
    ));

    // Truncated at every header field boundary
    for trunc in [0usize, 2, 4, 11, 24, LlnnHeader::BYTE_LEN - 1] {
        assert!(matches!(
            LlnnHeader::read(&mut BinaryCursor::new(&raw[..trunc])),
            Err(NnError::ShortBuffer { .. })
        ));
    }

    // Dimension mismatches via validate_exact and validate_with_action_dims
    let wrong_blocks = ModelDims {
        num_blocks: 4,
        ..dims
    };
    assert!(matches!(
        hdr.validate_exact(ModelFamily::MpAz, wrong_blocks, hdr.encoder_hash),
        Err(NnError::DimensionMismatch { .. })
    ));
    assert!(matches!(
        hdr.validate_with_action_dims(ModelFamily::MpAz, wrong_blocks, &[112], hdr.encoder_hash),
        Err(NnError::DimensionMismatch { .. })
    ));
    let wrong_action = ModelDims {
        action_dim: 96,
        ..dims
    };
    assert!(matches!(
        hdr.validate_with_action_dims(ModelFamily::MpAz, wrong_action, &[112], hdr.encoder_hash),
        Err(NnError::DimensionMismatch { .. })
    ));
    assert!(matches!(
        hdr.validate_with_action_dims(ModelFamily::MpAz, dims, &[112], 0x1234),
        Err(NnError::EncoderHashMismatch { .. })
    ));

    // Zeroed encoder_hash MUST be rejected in both validate_exact and validate_with_action_dims
    let zero_hdr = LlnnHeader::new(ModelFamily::MpAz, dims, 0);
    assert!(matches!(
        zero_hdr.validate_exact(ModelFamily::MpAz, dims, hdr.encoder_hash),
        Err(NnError::EncoderHashMismatch { found: 0, .. })
    ));
    assert!(matches!(
        zero_hdr.validate_with_action_dims(ModelFamily::MpAz, dims, &[112], hdr.encoder_hash),
        Err(NnError::EncoderHashMismatch { found: 0, .. })
    ));
    let widened_zero = LlnnHeader::new(
        ModelFamily::MpAz,
        ModelDims {
            action_dim: 112,
            ..dims
        },
        0,
    );
    assert!(matches!(
        widened_zero.validate_with_action_dims(ModelFamily::MpAz, dims, &[112], hdr.encoder_hash),
        Err(NnError::EncoderHashMismatch { found: 0, .. })
    ));
    assert!(matches!(
        hdr.validate_exact(ModelFamily::MpAz, dims, 0),
        Err(NnError::EncoderHashMismatch { expected: 0, .. })
    ));
}

#[test]
fn fast_layer_norm_read_bytes_rejects_invalid_eps_and_matches_reference() {
    for bad_eps in [
        0.0f32,
        -0.0,
        -1e-5,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        let mut ln = FastLayerNorm::identity(4);
        ln.eps = bad_eps;
        let mut buf = Vec::new();
        ln.write_bytes(&mut buf);
        assert!(
            matches!(
                FastLayerNorm::read_bytes(&mut BinaryCursor::new(&buf)),
                Err(NnError::InvalidLayerNormEps(_))
            ),
            "expected InvalidLayerNormEps for eps={bad_eps:?}"
        );
    }

    // Truncated gamma/beta payload rejected cleanly
    let valid_ln = FastLayerNorm {
        gamma: vec![1.2, 0.8, -0.5, 2.0, 0.3],
        beta: vec![0.1, -0.2, 0.4, 0.0, -0.7],
        eps: 1e-5,
    };
    let mut buf = Vec::new();
    valid_ln.write_bytes(&mut buf);
    assert!(matches!(
        FastLayerNorm::read_bytes(&mut BinaryCursor::new(&buf[..buf.len() - 4])),
        Err(NnError::ShortBuffer { .. })
    ));

    // Round-trip + numerical parity against explicit reference
    let mut cur = BinaryCursor::new(&buf);
    let parsed = FastLayerNorm::read_bytes(&mut cur).expect("read valid LayerNorm");
    assert!(cur.ensure_eof().is_ok());

    let x = [1.5f32, -2.25, 0.75, 4.0, -0.5];
    let mean = x.iter().sum::<f32>() / (x.len() as f32);
    let var = x.iter().map(|&v| (v - mean) * (v - mean)).sum::<f32>() / (x.len() as f32);
    let inv_std = 1.0 / (var + parsed.eps).sqrt();
    let expected: Vec<f32> = x
        .iter()
        .enumerate()
        .map(|(i, &v)| ((v - mean) * inv_std) * parsed.gamma[i] + parsed.beta[i])
        .collect();

    let mut out = [0.0f32; 5];
    parsed.forward_to(&x, &mut out);
    for i in 0..5 {
        assert!((out[i] - expected[i]).abs() < 1e-6);
    }
}

#[test]
fn fast_res_block_forward_with_film_and_batch_numerical_parity() {
    const H: usize = 24;
    const RH: usize = 12;
    const H2: usize = H * 2;
    const B: usize = 5; // odd batch size

    let mut ln1 = FastLayerNorm::identity(H);
    let mut ln2 = FastLayerNorm::identity(H);
    for i in 0..H {
        ln1.gamma[i] = 0.8 + 0.03 * (i as f32);
        ln1.beta[i] = -0.1 + 0.015 * (i as f32);
        ln2.gamma[i] = 1.1 - 0.02 * (i as f32);
        ln2.beta[i] = 0.05 * ((i as f32).sin());
    }
    let mut fc1 = FastLinear::xavier_deterministic(H, H, 101);
    let mut film_fc = FastLinear::xavier_deterministic(RH, H2, 202);
    let mut fc2 = FastLinear::xavier_deterministic(H, H, 303);
    for i in 0..H {
        fc1.b[i] = ((i as f32) * 0.13).sin() * 0.2;
        fc2.b[i] = ((i as f32) * 0.19).cos() * 0.2;
    }
    for (i, b) in film_fc.b.iter_mut().enumerate().take(H2) {
        *b = ((i as f32) * 0.09).sin() * 0.15;
    }
    let blk = FastResBlock {
        ln1,
        fc1,
        ln2,
        film_fc,
        fc2,
    };
    assert!(blk.check_dims("test_blk", H, RH).is_ok());

    let xs: [[f32; H]; B] = core::array::from_fn(|r| {
        core::array::from_fn(|c| (((r * 17 + c * 7) as f32) * 0.11).sin())
    });
    let rule_embs: [[f32; RH]; B] = core::array::from_fn(|r| {
        core::array::from_fn(|c| (((r * 13 + c * 5 + 1) as f32) * 0.17).cos())
    });

    // Batched forward across B = 5 rows
    let mut batch_outs = [[0.0f32; H]; B];
    let mut s1s = [[0.0f32; H]; B];
    let mut s2s = [[0.0f32; H]; B];
    let mut films = [[0.0f32; H2]; B];
    blk.forward_batch::<H, RH, H2>(
        B,
        &xs,
        &rule_embs,
        &mut batch_outs,
        &mut s1s,
        &mut s2s,
        &mut films,
    );

    // Compare against forward(), forward_with_film(), and explicit scalar reference
    for r in 0..B {
        let mut out_fwd = [0.0f32; H];
        let mut out_film = [0.0f32; H];
        let mut s1 = [0.0f32; H];
        let mut s2 = [0.0f32; H];
        let mut film = [0.0f32; H2];

        blk.forward(
            &xs[r],
            &rule_embs[r],
            &mut out_fwd,
            &mut s1,
            &mut s2,
            &mut film,
        );
        blk.forward_with_film(&xs[r], &film, &mut out_film, &mut s1, &mut s2);

        // Explicit scalar reference
        let mut ref_s1 = [0.0f32; H];
        blk.ln1.forward_to(&xs[r], &mut ref_s1);
        let mut ref_s2 = [0.0f32; H];
        for o in 0..H {
            ref_s2[o] = blk.fc1.b[o] + dot_f32_scalar(&blk.fc1.w_t[o * H..(o + 1) * H], &ref_s1);
        }
        blk.ln2.forward_in_place(&mut ref_s2);
        let mut ref_film = [0.0f32; H2];
        for o in 0..H2 {
            ref_film[o] = blk.film_fc.b[o]
                + dot_f32_scalar(&blk.film_fc.w_t[o * RH..(o + 1) * RH], &rule_embs[r]);
        }
        for i in 0..H {
            ref_s2[i] = fast_gelu(ref_s2[i] * (1.0 + ref_film[i]) + ref_film[H + i]);
        }
        let mut ref_out = [0.0f32; H];
        for o in 0..H {
            ref_out[o] =
                xs[r][o] + blk.fc2.b[o] + dot_f32_scalar(&blk.fc2.w_t[o * H..(o + 1) * H], &ref_s2);
        }

        for i in 0..H {
            assert!(
                (out_fwd[i] - ref_out[i]).abs() < 1e-4,
                "forward vs ref mismatch at r={r} i={i}: {} vs {}",
                out_fwd[i],
                ref_out[i]
            );
            assert!(
                (out_film[i] - out_fwd[i]).abs() < 1e-6,
                "forward_with_film vs forward mismatch at r={r} i={i}"
            );
            assert!(
                (batch_outs[r][i] - ref_out[i]).abs() < 1e-4,
                "forward_batch vs ref mismatch at r={r} i={i}: {} vs {}",
                batch_outs[r][i],
                ref_out[i]
            );
        }
    }

    // Round-trip serialization + SWA average parity
    let mut bytes = Vec::new();
    blk.write_bytes_f16(&mut bytes);
    let mut cur = BinaryCursor::new(&bytes);
    let restored = FastResBlock::read_bytes_f16(&mut cur).expect("read res block");
    assert!(cur.ensure_eof().is_ok());
    let avg = FastResBlock::average(&[&blk, &restored]).expect("swa res block");
    assert!(avg.check_dims("avg_blk", H, RH).is_ok());

    // Shared-FiLM batched forward parity against forward_with_film & forward_batch
    let shared_rule = rule_embs[0];
    let shared_rules = [shared_rule; B];
    let mut shared_film = [0.0f32; H2];
    blk.film_fc.forward(&shared_rule, &mut shared_film);

    let mut out_shared = [[0.0f32; H]; B];
    let mut out_full = [[0.0f32; H]; B];
    blk.forward_batch_with_shared_film::<H>(
        B,
        &xs,
        &shared_film,
        &mut out_shared,
        &mut s1s,
        &mut s2s,
    );
    blk.forward_batch::<H, RH, H2>(
        B,
        &xs,
        &shared_rules,
        &mut out_full,
        &mut s1s,
        &mut s2s,
        &mut films,
    );
    for r in 0..B {
        let mut single = [0.0f32; H];
        let mut s1 = [0.0f32; H];
        let mut s2 = [0.0f32; H];
        blk.forward_with_film(&xs[r], &shared_film, &mut single, &mut s1, &mut s2);
        for i in 0..H {
            assert!(
                (out_shared[r][i] - single[i]).abs() < 1e-4,
                "shared_film batch vs forward_with_film mismatch at r={r} i={i}: {} vs {}",
                out_shared[r][i],
                single[i]
            );
            assert!(
                (out_shared[r][i] - out_full[r][i]).abs() < 1e-4,
                "shared_film batch vs forward_batch mismatch at r={r} i={i}: {} vs {}",
                out_shared[r][i],
                out_full[r][i]
            );
        }
    }
}

fn check_non_mult4_case<const IN: usize, const OUT: usize>(k: usize, seed: u64) {
    let mut lin = FastLinear::xavier_deterministic(IN, OUT, seed);
    for (o, b) in lin.b.iter_mut().enumerate().take(OUT) {
        *b = ((o as f32) * 0.23 + (seed as f32) * 0.01).sin() * 0.3;
    }

    let xs: Vec<[f32; IN]> = (0..k)
        .map(|r| core::array::from_fn(|c| (((r * 29 + c * 11 + 3) as f32) * 0.091).sin()))
        .collect();
    let mut batch_out = vec![[0.0f32; OUT]; k];
    sgemm_batch::<IN, OUT>(&lin.w_t, &lin.b, &xs, &mut batch_out);

    for (r, x) in xs.iter().enumerate() {
        let mut single_out = [0.0f32; OUT];
        matvec(&lin.w_t, &lin.b, x, &mut single_out, IN, OUT);

        for o in 0..OUT {
            let row = &lin.w_t[o * IN..(o + 1) * IN];
            let dot_fast = dot_f32(row, x);
            let dot_ref = dot_f32_scalar(row, x);
            assert!(
                (dot_fast - dot_ref).abs() < 1e-4,
                "dot_f32 parity failed IN={IN} OUT={OUT} r={r} o={o}: {dot_fast} vs {dot_ref}"
            );
            let expected = lin.b[o] + dot_ref;
            assert!(
                (single_out[o] - expected).abs() < 1e-4,
                "matvec parity failed IN={IN} OUT={OUT} r={r} o={o}: {} vs {expected}",
                single_out[o]
            );
            assert!(
                (batch_out[r][o] - expected).abs() < 1e-4,
                "sgemm_batch parity failed IN={IN} OUT={OUT} k={k} r={r} o={o}: {} vs {expected}",
                batch_out[r][o]
            );
        }
    }
}

#[test]
fn non_multiple_of_4_linalg_parity_dot_matvec_and_sgemm_batch() {
    // Exercise non-multiple-of-4 in_dim (19, 35, 67), out_dim (7, 13), and odd batch k = 5 (plus 0, 1).
    for k in [0usize, 1, 5] {
        check_non_mult4_case::<19, 7>(k, 11);
        check_non_mult4_case::<19, 13>(k, 12);
        check_non_mult4_case::<35, 7>(k, 13);
        check_non_mult4_case::<35, 13>(k, 14);
        check_non_mult4_case::<67, 7>(k, 15);
        check_non_mult4_case::<67, 13>(k, 16);
    }
}
