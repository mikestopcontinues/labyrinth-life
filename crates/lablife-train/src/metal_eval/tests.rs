use super::*;
use lablife_ai::encoder::{
    ACTION_DIM, MAX_PLAYERS, STATE_DIM, encode_actions, encode_state, get_candidate_actions,
};
use lablife_ai::fast_net::FastNet;
use lablife_rules::engine::{apply_action_mut, create_game};
use lablife_rules::types::{
    CharmMode, CommandMode, DefenseSlot, GamePhase, HazardMoveMode, LuckMode, PhilosophyMode,
    RulesetSpec, SanctuaryScope,
};
use std::time::Instant;

fn load_test_net() -> FastNet {
    FastNet::deterministic_random(2026)
}

#[test]
fn pack_f32_to_f16_sat_padded_matches_reference_and_clamps_nonfinite() {
    let mut src = [0.0f32; STATE_DIM];
    let cases = [
        0.0f32,
        -0.0,
        1.0,
        -1.0,
        0.176_776_7,
        123.456,
        -0.000_05,
        65_504.0,
        -65_504.0,
        100_000.0,
        -999_999.0,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
        std::f32::consts::PI,
        -42.25,
    ];
    for (i, slot) in src.iter_mut().enumerate() {
        *slot = cases[i % cases.len()];
    }
    let mut dst = [0xFFFFu16; STATE_K_PAD];
    pack_f32_to_f16_sat_padded(&src, &mut dst);

    for (i, &x) in src.iter().enumerate() {
        let decoded = lablife_nn::f16_to_f32(dst[i]);
        assert!(decoded.is_finite(), "non-finite f16 at {i} for input {x}");
        if x.is_nan() {
            assert_eq!(dst[i], 0, "NaN at lane {i} must map to exact +0.0 (0x0000)");
        } else {
            let expected = x.clamp(-65_504.0, 65_504.0);
            let tol = (expected.abs() * 1e-3).max(1e-4);
            assert!(
                (decoded - expected).abs() <= tol,
                "mismatch at {i}: in={x} expected={expected} got={decoded}"
            );
        }
    }
    assert!(
        dst[STATE_DIM..].iter().all(|&h| h == 0),
        "tail padding must be zeroed"
    );

    // Verify odd tail length (13 = 8 + 5) matches bulk lane bit-for-bit on NaN & ties-to-even!
    let odd_src = [
        1.5f32,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        1.000_488_3, // exact tie in f16 (1 + 0.5 ULP -> rounds to even 1.0)
        -1.000_488_3,
        0.0,
        -0.0,
        1.000_488_3,
        f32::NAN,
        f32::INFINITY,
        -999_999.0,
        0.176_776_7,
    ];
    let mut odd_dst = [0xFFFFu16; 16];
    pack_f32_to_f16_sat_padded(&odd_src, &mut odd_dst);
    assert_eq!(odd_dst[1], 0, "bulk NaN must be +0.0");
    assert_eq!(odd_dst[9], 0, "tail NaN must be +0.0");
    assert_eq!(
        odd_dst[4], odd_dst[8],
        "bulk vs tail ties-to-even rounding must match bit-for-bit"
    );
    assert_eq!(
        odd_dst[2], odd_dst[10],
        "bulk vs tail +Inf clamp must match"
    );
    assert!(odd_dst[13..].iter().all(|&h| h == 0));
}

#[test]
#[should_panic(expected = "mid > len")]
fn pack_f32_to_f16_sat_padded_panics_when_dst_too_small() {
    let src = [1.0f32; 16];
    let mut dst = [0u16; 8];
    pack_f32_to_f16_sat_padded(&src, &mut dst);
}

#[test]
fn metal_fp16_matches_cpu_fast_net_parity_and_cross_batch_invariance() {
    let net = load_test_net();
    let t0 = Instant::now();
    let engine = MetalFastNetEngine::new(&net).expect("metal engine");
    eprintln!(
        "[metal-fp16] compiled MSL + uploaded 8MB weights in {:.1}ms",
        t0.elapsed().as_secs_f64() * 1000.0
    );

    let mut states: Vec<([f32; STATE_DIM], Vec<[f32; ACTION_DIM]>, usize)> = Vec::new();
    let mut rng = 0xBEEF_1337u32;
    for (gi, (np, hm)) in [
        (2usize, HazardMoveMode::Ricochet),
        (3, HazardMoveMode::Stop),
        (4, HazardMoveMode::Ricochet),
        (5, HazardMoveMode::Stop),
        (6, HazardMoveMode::Ricochet),
    ]
    .into_iter()
    .enumerate()
    {
        let rs = RulesetSpec {
            hazard_move: hm,
            ..RulesetSpec::canonical()
        };
        let mut gs = create_game(&format!("metal-par-{gi}"), np, 18, rs, None).expect("game");
        for step in 0..90 {
            if matches!(gs.phase, GamePhase::GameOver { .. }) {
                break;
            }
            let cands = get_candidate_actions(&gs, &mut rng);
            if step % 3 == 0 {
                let sf = encode_state(&gs);
                let af = encode_actions(&gs, &cands);
                states.push((sf, af, np));
            }
            let pick_idx = (rng as usize) % cands.len();
            rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            apply_action_mut(&mut gs, cands[pick_idx]).expect("apply");
        }
    }

    // Explicitly stress EVERY FlashAttention tile boundary: K = 0, 1, 2, 7, 8, 9, 15, 16, 17, 31, 32, 33, 48, 63, 64!
    let large_base = states
        .iter()
        .max_by_key(|(_, a, _)| a.len())
        .cloned()
        .expect("at least one state");
    for &target_k in &[0usize, 1, 2, 7, 8, 9, 15, 16, 17, 31, 32, 33, 48, 63, 64] {
        let mut acts = Vec::with_capacity(target_k);
        for j in 0..target_k {
            let mut a = large_base.1[j % large_base.1.len()];
            // Perturb slightly per slot so every key/value token is distinct (catches transpose/index bugs!)
            a[j % ACTION_DIM] += ((j as f32) * 0.037).sin() * 0.25;
            acts.push(a);
        }
        states.push((large_base.0, acts, large_base.2));
    }

    let inputs: Vec<MetalLeafInput<'_>> = states
        .iter()
        .map(|(s, a, pc)| MetalLeafInput {
            state: s,
            actions: a,
            player_count: *pc,
        })
        .collect();

    let gpu_out = engine.eval_batch(&inputs).expect("metal eval_batch");
    assert_eq!(gpu_out.len(), states.len());

    // Also verify `submit_slot_f16_slabs` produces BIT-EXACT outputs vs `submit_slot`!
    let mut slab_states = vec![0u16; states.len() * STATE_K_PAD];
    let mut slab_actions = Vec::new();
    let mut slab_lens = Vec::with_capacity(states.len());
    let mut slab_pcs = Vec::with_capacity(states.len());
    for (i, (sf, af, pc)) in states.iter().enumerate() {
        let s_row = &mut slab_states[i * STATE_K_PAD..(i + 1) * STATE_K_PAD];
        pack_f32_to_f16_sat_padded(sf, s_row);
        let mut a_buf = [0u16; ACT_K_PAD];
        for act in af {
            pack_f32_to_f16_sat_padded(act, &mut a_buf);
            slab_actions.extend_from_slice(&a_buf);
        }
        slab_lens.push(af.len() as u16);
        slab_pcs.push(*pc as u8);
    }
    let mid = states.len() / 2;
    let t_mid: usize = slab_lens[..mid].iter().map(|&k| usize::from(k)).sum();
    let slice0 = MetalF16SlabSlice {
        states_f16: &slab_states[..mid * STATE_K_PAD],
        actions_f16: &slab_actions[..t_mid * ACT_K_PAD],
        tok_lens: &slab_lens[..mid],
        player_counts: &slab_pcs[..mid],
    };
    let slice1 = MetalF16SlabSlice {
        states_f16: &slab_states[mid * STATE_K_PAD..],
        actions_f16: &slab_actions[t_mid * ACT_K_PAD..],
        tok_lens: &slab_lens[mid..],
        player_counts: &slab_pcs[mid..],
    };
    let slab_inflight = engine
        .submit_slot_f16_slabs(1, &[slice0, slice1])
        .expect("submit slab");
    let slab_out = engine.finish_slot(slab_inflight).expect("finish slab");
    assert_eq!(slab_out.len(), gpu_out.len());
    for (i, ((gv, gl), (sv, sl))) in gpu_out.iter().zip(slab_out.iter()).enumerate() {
        assert_eq!(gv, sv, "slab value mismatch at item {i}");
        assert_eq!(gl, sl, "slab logits mismatch at item {i}");
    }

    let mut max_v_err = 0.0f32;
    let mut max_p_err = 0.0f32;
    let mut max_l_err = 0.0f32;
    let mut top1_total = 0usize;
    let mut top1_match = 0usize;

    for (i, ((sf, af, pc), (gv, gl))) in states.iter().zip(gpu_out.iter()).enumerate() {
        let (cv, cl, cp) = net.evaluate_with_logits(sf, af, *pc);
        for p in 0..MAX_PLAYERS {
            assert!(gv[p].is_finite(), "NaN/Inf value at item {i} p={p}");
            let err = (gv[p] - cv[p]).abs();
            if err > max_v_err {
                max_v_err = err;
            }
        }
        assert_eq!(gl.len(), cl.len());
        if !gl.is_empty() {
            let gmax = gl.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let gexps: Vec<f32> = gl.iter().map(|&x| (x - gmax).exp()).collect();
            let gsum: f32 = gexps.iter().sum();
            let gp: Vec<f32> = gexps.iter().map(|&e| e / gsum.max(1e-12)).collect();
            for j in 0..gl.len() {
                assert!(gl[j].is_finite(), "NaN/Inf logit at item {i} j={j}");
                max_l_err = max_l_err.max((gl[j] - cl[j]).abs());
                max_p_err = max_p_err.max((gp[j] - cp[j]).abs());
            }
            if gl.len() >= 2 {
                top1_total += 1;
                let ga = gl
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .map(|x| x.0);
                let ca = cl
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .map(|x| x.0);
                if ga == ca {
                    top1_match += 1;
                }
            }
        }
    }

    let top1_pct = 100.0 * (top1_match as f64) / (top1_total.max(1) as f64);
    eprintln!(
        "[metal-fp16] parity over {} states (incl. K=0..=64 edge sweep): max_v_err={max_v_err:.5}, max_p_err={max_p_err:.5}, max_l_err={max_l_err:.5}, top1={top1_match}/{top1_total} ({top1_pct:.2}%)",
        states.len()
    );
    assert!(max_v_err < 4e-3, "value max err too large: {max_v_err}");
    assert!(max_p_err < 1.5e-2, "prior max err too large: {max_p_err}");
    assert!(top1_pct >= 98.5, "top-1 agreement too low: {top1_pct:.2}%");

    // Cross-batch invariance: verify both a small-K state AND the K=64 FlashAttention state!
    for probe_idx in [7.min(states.len() - 2), states.len() - 1] {
        let solo = engine.eval_batch(&[inputs[probe_idx]]).expect("solo eval");
        for p in 0..MAX_PLAYERS {
            assert!(
                (solo[0].0[p] - gpu_out[probe_idx].0[p]).abs() < 1e-5,
                "cross-batch value drift at idx={probe_idx} p={p}: {} vs {}",
                solo[0].0[p],
                gpu_out[probe_idx].0[p]
            );
        }
        for (j, (&a, &b)) in solo[0]
            .1
            .iter()
            .zip(gpu_out[probe_idx].1.iter())
            .enumerate()
        {
            assert!(
                (a - b).abs() < 1e-4,
                "cross-batch logit drift at idx={probe_idx} j={j}: {a} vs {b}"
            );
        }
    }

    // Throughput benchmark: realistic live K=64 pre-packed FP16 slabs (B=512, B=1024) + mixed K!
    let k64_state = states.last().expect("K=64 state");
    assert_eq!(k64_state.1.len(), 64);
    let mut s64 = [0u16; STATE_K_PAD];
    pack_f32_to_f16_sat_padded(&k64_state.0, &mut s64);
    let mut a64 = Vec::with_capacity(64 * ACT_K_PAD);
    let mut a_buf = [0u16; ACT_K_PAD];
    for act in &k64_state.1 {
        pack_f32_to_f16_sat_padded(act, &mut a_buf);
        a64.extend_from_slice(&a_buf);
    }
    for &bs in &[512usize, 1024] {
        let mut b_states = Vec::with_capacity(bs * STATE_K_PAD);
        let mut b_actions = Vec::with_capacity(bs * 64 * ACT_K_PAD);
        for _ in 0..bs {
            b_states.extend_from_slice(&s64);
            b_actions.extend_from_slice(&a64);
        }
        let b_lens = vec![64u16; bs];
        let b_pcs = vec![k64_state.2 as u8; bs];
        let sl = MetalF16SlabSlice {
            states_f16: &b_states,
            actions_f16: &b_actions,
            tok_lens: &b_lens,
            player_counts: &b_pcs,
        };
        let warm = engine.submit_slot_f16_slabs(0, &[sl]).expect("warm submit");
        let _ = engine.finish_slot(warm).expect("warm finish");
        let iters = 30usize;
        let tb = Instant::now();
        let mut prev = engine.submit_slot_f16_slabs(0, &[sl]).expect("submit 0");
        for it in 1..iters {
            let next = engine
                .submit_slot_f16_slabs(it & 1, &[sl])
                .expect("submit next");
            let _ = engine.finish_slot(prev).expect("finish prev");
            prev = next;
        }
        let _ = engine.finish_slot(prev).expect("finish last");
        let sec = tb.elapsed().as_secs_f64();
        let eps = (iters * bs) as f64 / sec;
        eprintln!(
            "[metal-fp16] BENCH K=64 SLAB B={bs:4} (T={:5}): {:.2} ms/batch -> {:7.0} evals/s",
            bs * 64,
            (sec / iters as f64) * 1000.0,
            eps
        );
    }
}

#[test]
fn metal_fp16_multi_ruleset_film_dedup_and_small_vs_large_gemm_parity() {
    let device = burn::prelude::Device::default();
    let mut net =
        crate::model::LabyrinthNet::new(&crate::model::LabyrinthNetConfig::new(), &device)
            .to_fast_net()
            .expect("to_fast_net");
    for blk in &mut net.res_blocks {
        for (i, w) in blk.film_fc.w_t.iter_mut().enumerate() {
            *w = ((i % 19) as f32 - 9.0) * 0.012;
        }
    }
    let Some(engine) = MetalFastNetEngine::try_new(&net).expect("try_new") else {
        return;
    };

    // Construct 12 distinct ruleset encodings interleaved across small-M (B=96 <= 256 -> 16x32)
    // and large-M (B=320 > 256 -> 32x64) batches and verify exact parity against FP32 FastNet!
    let mut rulesets = Vec::new();
    for r in 0..12usize {
        let cmd = if (r % 2) == 0 {
            CommandMode::Canon5
        } else {
            CommandMode::Hijack3
        };
        let hm = if (r & 1) != 0 {
            HazardMoveMode::Ricochet
        } else {
            HazardMoveMode::Stop
        };
        let defense = if (r & 2) != 0 {
            DefenseSlot::KnowHow {
                sanctuary: SanctuaryScope::CardOnly,
                luck: LuckMode::Draw3Keep3,
                philosophy: PhilosophyMode::DiscardBlindTop,
            }
        } else {
            DefenseSlot::None {
                luck: LuckMode::Draw2Keep3,
                philosophy: PhilosophyMode::DiscardDraw2Pick1,
            }
        };
        let charm = if (r & 4) != 0 {
            CharmMode::PeekAndSwap
        } else {
            CharmMode::FlipOnly
        };
        rulesets.push(RulesetSpec {
            command: cmd,
            hazard_move: hm,
            defense,
            charm,
            ..RulesetSpec::canonical()
        });
    }
    let mut pool = Vec::new();
    for (ri, rs) in rulesets.iter().enumerate() {
        let st =
            create_game(&format!("dedup-{ri}"), 2 + (ri % 3), 20, *rs, None).expect("valid game");
        let mut rng = 1000 + ri as u32;
        let cands = get_candidate_actions(&st, &mut rng);
        let sf = encode_state(&st);
        let af = encode_actions(&st, &cands);
        pool.push((sf, af, st.players.len()));
    }

    for &batch_b in &[96usize, 320usize, 960usize] {
        let batch_items: Vec<MetalLeafInput<'_>> = (0..batch_b)
            .map(|i| {
                let (sf, af, pc) = &pool[(i * 7 + (i / 12)) % pool.len()];
                MetalLeafInput {
                    state: sf,
                    actions: af,
                    player_count: *pc,
                }
            })
            .collect();
        let out = engine.eval_batch(&batch_items).expect("eval_batch");
        assert_eq!(out.len(), batch_b);
        for (i, (inp, (gv, gl))) in batch_items.iter().zip(out.iter()).enumerate() {
            let (cv, cl, _) = net.evaluate_with_logits(inp.state, inp.actions, inp.player_count);
            for p in 0..MAX_PLAYERS {
                let err = (gv[p] - cv[p]).abs();
                assert!(
                    err < 0.015,
                    "B={batch_b} item {i} p={p} val err {err} (gpu={} cpu={})",
                    gv[p],
                    cv[p]
                );
            }
            assert_eq!(gl.len(), cl.len());
            for (j, (&a, &b)) in gl.iter().zip(cl.iter()).enumerate() {
                let err = (a - b).abs();
                assert!(
                    err < 0.10,
                    "B={batch_b} item {i} act {j} logit err {err} (gpu={a} cpu={b})"
                );
            }
        }
    }
}

#[test]
fn metal_try_new_rejects_non_finite_weights() {
    let mut net = FastNet::deterministic_random(7);
    net.res_blocks[2].film_fc.w_t[0] = f32::NAN;
    let Err(err) = MetalFastNetEngine::try_new(&net) else {
        panic!("non-finite weights must be rejected");
    };
    assert!(
        err.to_string().contains("non-finite"),
        "unexpected error: {err:#}"
    );
}

#[test]
fn metal_three_slot_ring_wraparound_and_early_drop_release_exclusively() {
    let net = load_test_net();
    let Some(engine) = MetalFastNetEngine::try_new(&net).expect("try_new") else {
        return;
    };
    let s0 = [0.25f32; STATE_DIM];
    let s1 = [-0.5f32; STATE_DIM];
    let s2 = [0.75f32; STATE_DIM];
    let a0 = [[0.1f32; ACTION_DIM]; 3];
    let a1 = [[0.2f32; ACTION_DIM]; 5];
    let a2 = [[-0.15f32; ACTION_DIM]; 4];
    let inp0 = [MetalLeafInput {
        state: &s0,
        actions: &a0,
        player_count: 2,
    }];
    let inp1 = [MetalLeafInput {
        state: &s1,
        actions: &a1,
        player_count: 3,
    }];
    let inp2 = [MetalLeafInput {
        state: &s2,
        actions: &a2,
        player_count: 4,
    }];

    let ref0 = engine.eval_batch(&inp0).expect("ref0");
    let ref1 = engine.eval_batch(&inp1).expect("ref1");
    let ref2 = engine.eval_batch(&inp2).expect("ref2");

    assert_eq!(engine.next_free_slot(0), Some(0));
    let f0 = engine.submit_slot(0, &inp0).expect("submit slot 0");
    assert_eq!(engine.next_free_slot(0), Some(1));
    let f1 = engine.submit_slot(1, &inp1).expect("submit slot 1");
    assert_eq!(engine.next_free_slot(1), Some(2));
    let f2 = engine.submit_slot(2, &inp2).expect("submit slot 2");
    assert_eq!(engine.next_free_slot(0), None);

    // Dropping an uncompleted `MetalInFlight` must wait for GPU completion and release slot 0.
    drop(f0);
    assert_eq!(engine.next_free_slot(0), Some(0));
    assert_eq!(engine.next_free_slot(1), Some(0));

    // Reuse slot 0 while slots 1 and 2 are still in flight (wraparound safety).
    let f0_again = engine.submit_slot(0, &inp0).expect("resubmit slot 0");
    let out1 = engine.finish_slot(f1).expect("finish slot 1");
    let out2 = engine.finish_slot(f2).expect("finish slot 2");
    let out0 = engine.finish_slot(f0_again).expect("finish slot 0");
    assert_eq!(engine.next_free_slot(0), Some(0));

    assert_eq!(out0, ref0);
    assert_eq!(out1, ref1);
    assert_eq!(out2, ref2);
}
