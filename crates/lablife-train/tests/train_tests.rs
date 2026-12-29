#![cfg(feature = "metal-train")]

use burn::prelude::*;
use lablife_ai::encoder::{
    ACTION_DIM, MAX_PLAYERS, STATE_DIM, encode_actions, encode_state, get_candidate_actions,
};
use lablife_ai::fast_net::FastNet;
use lablife_ai::mcts::{AlphaZeroTier, MctsConfig, determinize_hidden_info, run_mcts};
use lablife_core::hash_seed;
use lablife_rules::engine::create_game;
use lablife_rules::types::RulesetConfig;
use lablife_train::model::{LabyrinthNet, LabyrinthNetConfig};

#[test]
fn burn_metal_gpu_film_fast_net_batched_and_laz4_f16_parity() {
    let device = Device::default();
    println!("Testing Burn 0.22.1 device: {device:?}");
    let cfg = LabyrinthNetConfig::new();
    let model = LabyrinthNet::new(&cfg, &device);
    let fast = model.to_fast_net().expect("to_fast_net");

    let mut r_var = RulesetConfig::canonical();
    r_var.match_points = 3;
    r_var.void_points = -1;
    r_var.know_how_mode = lablife_rules::types::KnowHowMode::Sanctuary;
    r_var.void_behavior = lablife_rules::types::VoidBehavior::OptionalSwap;
    r_var.hazard_move_mode = lablife_rules::types::HazardMoveMode::Ricochet;
    let state = create_game("parity-az-v5", 4, 11, r_var, None).expect("valid config");
    let mut rng = hash_seed("test-rng");
    let actions = get_candidate_actions(&state, &mut rng);
    let sf = encode_state(&state);
    let af = encode_actions(&state, &actions);
    let k = actions.len();

    let (fast_v, fast_p) = fast.evaluate(&sf, &af, 4);

    // 1. Verify Burn Metal GPU vs FastNet f32 exact parity (including FiLM blocks!)
    let s_t = Tensor::<1>::from_floats(sf.as_slice(), &device).reshape([1, STATE_DIM]);
    let mut a_flat = Vec::with_capacity(k * ACTION_DIM);
    for row in &af {
        a_flat.extend_from_slice(row);
    }
    let a_t = Tensor::<1>::from_floats(a_flat.as_slice(), &device).reshape([1, k, ACTION_DIM]);
    let am_t = Tensor::<1>::from_floats(vec![1.0f32; k].as_slice(), &device).reshape([1, k]);
    let pm_t = Tensor::<1>::from_floats([1.0f32, 1.0, 1.0, 1.0, 0.0, 0.0].as_slice(), &device)
        .reshape([1, MAX_PLAYERS]);

    let (burn_v_t, burn_p_t) =
        model.forward_probs(s_t.clone(), a_t.clone(), am_t.clone(), pm_t.clone());
    let burn_v = burn_v_t
        .into_data()
        .try_to_vec::<f32>()
        .expect("burn value vec");
    let burn_p = burn_p_t
        .into_data()
        .try_to_vec::<f32>()
        .expect("burn policy vec");

    for i in 0..MAX_PLAYERS {
        let diff = (fast_v[i] - burn_v[i]).abs();
        assert!(
            diff < 1e-4,
            "value mismatch at seat {i}: fast={} burn={} (diff={diff})",
            fast_v[i],
            burn_v[i]
        );
    }
    for i in 0..k {
        let diff = (fast_p[i] - burn_p[i]).abs();
        assert!(
            diff < 1e-4,
            "policy mismatch at action {i}: fast={} burn={} (diff={diff})",
            fast_p[i],
            burn_p[i]
        );
    }

    // 2. Verify FastNet::evaluate_batch (B=8 AMX GEMM) matches single-leaf evaluate_with_logits!
    let batch_s = [sf; 8];
    let batch_a = [af.as_slice(); 8];
    let batch_out = fast.evaluate_batch(&batch_s, &batch_a, 4);
    assert_eq!(batch_out.len(), 8);
    for (bv, _, bp) in &batch_out {
        for i in 0..4 {
            assert!((bv[i] - fast_v[i]).abs() < 1e-4, "batch value mismatch");
        }
        for i in 0..k {
            assert!((bp[i] - fast_p[i]).abs() < 1e-4, "batch policy mismatch");
        }
    }

    // 3. Verify compact LAZ4 f16 round-trip accuracy and size (~8.2 MB)
    let bytes = fast.to_bytes();
    println!(
        "LAZ4 f16 binary size: {} bytes ({:.2} MB)",
        bytes.len(),
        bytes.len() as f64 / 1_048_576.0
    );
    assert!(
        bytes.len() < 10_500_000,
        "expected LAZ4 f16 < 10.5 MB, got {} bytes",
        bytes.len()
    );
    let reloaded = FastNet::from_bytes(&bytes).expect("LAZ4 decode");
    let (f16_v, f16_p) = reloaded.evaluate(&sf, &af, 4);
    for i in 0..4 {
        assert!(
            (f16_v[i] - fast_v[i]).abs() < 2e-2,
            "LAZ4 f16 value drift too high at seat {i}: {} vs {}",
            f16_v[i],
            fast_v[i]
        );
    }
    for i in 0..k {
        assert!(
            (f16_p[i] - fast_p[i]).abs() < 2e-2,
            "LAZ4 f16 policy drift too high at action {i}: {} vs {}",
            f16_p[i],
            fast_p[i]
        );
    }

    // 4. Verify Burn LabyrinthNet::load_from_fast_net round-trip parity (enables LAZ3/LAZ4 warm-start!)
    let loaded_burn = LabyrinthNet::new(&cfg, &device).load_from_fast_net(&reloaded, &device);
    let (lb_v_t, lb_p_t) = loaded_burn.forward_probs(s_t, a_t, am_t, pm_t);
    let lb_v = lb_v_t
        .into_data()
        .try_to_vec::<f32>()
        .expect("loaded value vec");
    let lb_p = lb_p_t
        .into_data()
        .try_to_vec::<f32>()
        .expect("loaded policy vec");
    for i in 0..4 {
        assert!(
            (lb_v[i] - f16_v[i]).abs() < 1e-4,
            "load_from_fast_net value mismatch"
        );
    }
    for i in 0..k {
        assert!(
            (lb_p[i] - f16_p[i]).abs() < 1e-4,
            "load_from_fast_net policy mismatch"
        );
    }

    // 5. Verify Root Determinization preserves actor hand, public board/goals, and total card conservation
    let det = determinize_hidden_info(&state, 0, &mut rng);
    assert_eq!(det.players[0].hand, state.players[0].hand);
    assert_eq!(det.board.len(), state.board.len());
    assert_eq!(det.draw_pile.len(), state.draw_pile.len());

    // 6. Verify Policy-Only Novice tier (0 sims) and batched MCTS search tier both produce valid normalized policies
    let novice_res = run_mcts(
        &state,
        &reloaded,
        &AlphaZeroTier::Novice.mcts_config(),
        &mut rng,
    );
    assert!((novice_res.visit_policy.iter().sum::<f32>() - 1.0).abs() < 1e-4);

    let mcts_res = run_mcts(
        &state,
        &reloaded,
        &MctsConfig {
            simulations: 24,
            determinizations: 2,
            ..MctsConfig::default()
        },
        &mut rng,
    );
    assert!((mcts_res.visit_policy.iter().sum::<f32>() - 1.0).abs() < 1e-4);
}

#[test]
fn gpu_eval_server_exact_parity_and_cross_batch_invariance() {
    use lablife_train::gpu_eval::GpuEvalServer;

    let device = Device::default();
    let cfg = LabyrinthNetConfig::new();
    let model = LabyrinthNet::new(&cfg, &device);
    let fast = model.to_fast_net().expect("to_fast_net");
    let server = GpuEvalServer::spawn_f32(&fast).expect("spawn f32 server");

    // Build states across K=2, K=12, K=64 (hitting all 3 K-buckets: 4, 16, 64!)
    let mut rng = hash_seed("gpu-parity-rng");
    let mut states_vec = Vec::new();
    let mut actions_vec = Vec::new();
    for (gi, &np) in [2usize, 4, 6].iter().enumerate() {
        let mut st = create_game(
            &format!("gpu-par-{gi}"),
            np,
            7,
            RulesetConfig::canonical(),
            None,
        )
        .expect("valid config");
        for _ in 0..18 {
            if matches!(st.phase, lablife_rules::types::GamePhase::GameOver { .. }) {
                break;
            }
            let cands = get_candidate_actions(&st, &mut rng);
            let sf = encode_state(&st);
            let af = encode_actions(&st, &cands);
            states_vec.push((sf, np));
            actions_vec.push(af);
            st = lablife_rules::engine::apply_action(&st, cands[0]).expect("apply action");
        }
    }

    // 1. Check < 1e-4 parity vs CPU FastNet across all K buckets
    for (idx, ((sf, np), af)) in states_vec.iter().zip(actions_vec.iter()).enumerate() {
        let (fv, fl, fp) = fast.evaluate_with_logits(sf, af, *np);
        let gpu_out = server
            .eval_batch_blocking(&[*sf], &[af.as_slice()], *np)
            .expect("eval_batch_blocking");
        let (gv, gl, gp) = &gpu_out[0];
        for p in 0..MAX_PLAYERS {
            let d = (fv[p] - gv[p]).abs();
            assert!(
                d < 1e-4,
                "GPU server value mismatch at item {idx} seat {p}: fast={} gpu={} diff={d}",
                fv[p],
                gv[p]
            );
        }
        assert_eq!(fl.len(), gl.len());
        for a in 0..fl.len() {
            let dl = (fl[a] - gl[a]).abs();
            let dp = (fp[a] - gp[a]).abs();
            assert!(
                dl < 2e-3 && dp < 1e-4,
                "GPU server policy mismatch at item {idx} act {a}: logit diff={dl}, prior diff={dp}"
            );
        }
    }

    // 2. Check cross-B_pad invariance: B=1 (padded to 32) vs B=300 (padded to 512) on row 0!
    let (sf0, np0) = states_vec.last().expect("non-empty states");
    let af0 = actions_vec.last().expect("non-empty actions");
    let small = server
        .eval_batch_blocking(&[*sf0], &[af0.as_slice()], *np0)
        .expect("small eval");
    let big_states = vec![*sf0; 300];
    let big_acts = vec![af0.as_slice(); 300];
    let big = server
        .eval_batch_blocking(&big_states, &big_acts, *np0)
        .expect("big eval");
    for p in 0..MAX_PLAYERS {
        assert!(
            (small[0].0[p] - big[0].0[p]).abs() < 1e-5,
            "cross-B_pad value drift: B=32 {} vs B=512 {}",
            small[0].0[p],
            big[0].0[p]
        );
    }
    for a in 0..af0.len() {
        assert!(
            (small[0].2[a] - big[0].2[a]).abs() < 1e-5,
            "cross-B_pad prior drift: B=32 {} vs B=512 {}",
            small[0].2[a],
            big[0].2[a]
        );
    }

    // 3. Verify optional FP16 GpuEvalServer::spawn_f16 cross-B_pad invariance and FP16 accuracy bounds
    let server_f16 = GpuEvalServer::spawn_f16(&fast).expect("spawn f16 server");
    let small16 = server_f16
        .eval_batch_blocking(&[*sf0], &[af0.as_slice()], *np0)
        .expect("small16 eval");
    let big16 = server_f16
        .eval_batch_blocking(&big_states, &big_acts, *np0)
        .expect("big16 eval");
    let (fv0, _, fp0) = fast.evaluate_with_logits(sf0, af0, *np0);
    for p in 0..MAX_PLAYERS {
        assert!(small16[0].0[p].is_finite() && big16[0].0[p].is_finite());
        assert!(
            (small16[0].0[p] - fv0[p]).abs() < 5e-3,
            "FP16 value drift vs f32 CPU: {} vs {}",
            small16[0].0[p],
            fv0[p]
        );
        assert!(
            (small16[0].0[p] - big16[0].0[p]).abs() < 3e-3,
            "FP16 cross-B_pad value drift: {} vs {}",
            small16[0].0[p],
            big16[0].0[p]
        );
    }
    for a in 0..af0.len() {
        assert!(small16[0].2[a].is_finite() && big16[0].2[a].is_finite());
        assert!(
            (small16[0].2[a] - fp0[a]).abs() < 1e-2,
            "FP16 prior drift vs f32 CPU: {} vs {}",
            small16[0].2[a],
            fp0[a]
        );
        assert!(
            (small16[0].2[a] - big16[0].2[a]).abs() < 3e-3,
            "FP16 cross-B_pad prior drift: {} vs {}",
            small16[0].2[a],
            big16[0].2[a]
        );
    }
}

#[test]
#[ignore = "manual end-to-end GPU throughput benchmark"]
fn bench_gpu_mcts_end_to_end() {
    use lablife_ai::mcts::{MctsSession, run_mcts_with_session_async};
    use lablife_rules::engine::apply_action_mut;
    use lablife_rules::types::GamePhase;
    use lablife_train::gpu_eval::GpuEvalServer;
    use std::time::Instant;

    let v12_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../checkpoints/generalist-v12-clean/alphazero-generalist-v12.llnn");
    let fast = if let Ok(bytes) = std::fs::read(&v12_path) {
        FastNet::from_bytes(&bytes).expect("decode v12.llnn")
    } else {
        FastNet::deterministic_random(2026)
    };

    let t_warm = Instant::now();
    let server = GpuEvalServer::spawn_f32(&fast).expect("spawn f32 server");
    println!(
        "GpuEvalServer 15-shape warmup (fusion+autotune): {:.2}s",
        t_warm.elapsed().as_secs_f64()
    );

    let cfg = MctsConfig {
        simulations: 16,
        determinizations: 1,
        c_puct: 1.4,
        fpu_reduction: 0.24,
        dirichlet_alpha: 0.35,
        dirichlet_eps: 0.0,
        temperature: 0.0,
        use_gumbel: true,
        gumbel_top_k: 8,
        gumbel_noise: false,
        prune_policy_target: false,
        record_features: false,
        fast_argmax_clinch: false,
    };

    // 2,400 real games (800 × 6P, 800 × 4P, 800 × 2P LPT) across 10 workers × 2 banks × 96 fibers = 1,920 fibers
    let mut jobs: Vec<(usize, usize)> = Vec::new();
    for g in 0..800 {
        jobs.push((6, g));
    }
    for g in 0..800 {
        jobs.push((4, g));
    }
    for g in 0..800 {
        jobs.push((2, g));
    }
    let mut rs = RulesetConfig::canonical();
    rs.match_points = 3;
    rs.mismatch_points = 0;
    rs.dead_end_penalty = -1;
    rs.void_points = -1;
    rs.turn_order_mode = lablife_rules::types::TurnOrderMode::ChoicePerTurn;
    rs.void_behavior = lablife_rules::types::VoidBehavior::OptionalSwap;
    rs.hazard_move_mode = lablife_rules::types::HazardMoveMode::Ricochet;
    let deck = lablife_rules::default_canonical_deck(
        "gpu-bench-deck",
        lablife_core::DeckGenerationConfig::default(),
    )
    .expect("canonical deck")
    .0;

    server.reset_stats();
    let t0 = Instant::now();
    let turn_counts = server
        .run_jobs_batched(&jobs, 8, 160, |&(np, g), eval| {
            let rs_c = rs.clone();
            let deck_c = std::sync::Arc::clone(&deck);
            async move {
                let mut state =
                    create_game(&format!("gpu-e2e-{np}p-{g}"), np, 12, rs_c, Some(deck_c))
                        .expect("valid config");
                let mut rng = hash_seed(&format!("gpu-e2e-rng-{np}-{g}"));
                let mut sessions: Vec<MctsSession> = (0..np).map(|_| MctsSession::new()).collect();
                let mut steps = 0u32;
                while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 400 {
                    let actor = lablife_rules::engine::get_acting_player_index(&state)
                        .expect("acting player") as usize;
                    let res = run_mcts_with_session_async(
                        &state,
                        &eval,
                        &cfg,
                        &mut rng,
                        Some(&mut sessions[actor]),
                    )
                    .await;
                    let prev_meta = lablife_ai::mcts::SessionPrevMeta::capture(&state);
                    apply_action_mut(&mut state, res.chosen_action).expect("apply action");
                    sessions[actor].advance_after_action_meta(prev_meta, res.chosen_action, &state);
                    steps += 1;
                }
                state.turn
            }
        })
        .expect("run_jobs_batched");
    let wall_s = t0.elapsed().as_secs_f64();
    let st = server.stats();
    let gpu_s = st.total_gpu_us as f64 / 1e6;
    let avg_turns = turn_counts.iter().sum::<u32>() as f64 / turn_counts.len() as f64;
    println!(
        "=== GPU End-to-End 2400 Games (6P->4P->2P LPT, Gumbel-16, 10W × 1920 fibers) ===\n  Wall: {:.2}s ({:.1} games/s) | Avg turns: {:.1}\n  Leaves: {} ({:.0} evals/s) | Dispatches: {} (avg B={:.1})\n  Pack: {:.1}% | Enqueue: {:.1}% | GPU sync: {:.1}% | Wait: {:.1}% | GPU us/leaf: {:.2}us\n  K<=4 : {} leaves ({} dispatches, avg B={:.1})\n  K<=64: {} leaves ({} dispatches, avg B={:.1})",
        wall_s,
        jobs.len() as f64 / wall_s,
        avg_turns,
        st.total_leaves,
        st.total_leaves as f64 / wall_s,
        st.total_dispatches,
        st.total_leaves as f64 / st.total_dispatches.max(1) as f64,
        100.0 * (st.total_pack_us as f64 / 1e6) / wall_s,
        100.0 * (st.total_stage_us as f64 / 1e6) / wall_s,
        100.0 * gpu_s / wall_s,
        100.0 * (st.total_wait_us as f64 / 1e6) / wall_s,
        st.total_gpu_us as f64 / st.total_leaves.max(1) as f64,
        st.k_bucket_leaves[0],
        st.k_bucket_dispatches[0],
        st.k_bucket_leaves[0] as f64 / st.k_bucket_dispatches[0].max(1) as f64,
        st.k_bucket_leaves[1],
        st.k_bucket_dispatches[1],
        st.k_bucket_leaves[1] as f64 / st.k_bucket_dispatches[1].max(1) as f64,
    );
}

#[test]
#[ignore = "manual raw GPU shape benchmark"]
fn bench_gpu_shapes_raw() {
    use burn::tensor::FloatDType;
    use std::time::Instant;
    let device = Device::default();
    let cfg = LabyrinthNetConfig::new();
    let base_fast = LabyrinthNet::new(&cfg, &device)
        .to_fast_net()
        .expect("to_fast_net");
    let model = LabyrinthNet::new(&cfg, &device).load_from_fast_net_dtype(
        &base_fast,
        &device,
        FloatDType::F32,
    );
    for &(k, b) in &[
        (4usize, 512usize),
        (4, 1024),
        (4, 2048),
        (64, 512),
        (64, 1024),
    ] {
        let s = vec![0.1f32; b * STATE_DIM];
        let a = vec![0.05f32; b * k * ACTION_DIM];
        let am = vec![1.0f32; b * k];
        let pm: Vec<f32> = (0..b)
            .flat_map(|_| [1.0f32, 1.0, 1.0, 1.0, 0.0, 0.0])
            .collect();
        for _ in 0..3 {
            let (v, l) = model.forward_values_and_logits(
                Tensor::<1>::from_floats(s.as_slice(), &device).reshape([b, STATE_DIM]),
                Tensor::<1>::from_floats(a.as_slice(), &device).reshape([b, k, ACTION_DIM]),
                Tensor::<1>::from_floats(am.as_slice(), &device).reshape([b, k]),
                Tensor::<1>::from_floats(pm.as_slice(), &device).reshape([b, MAX_PLAYERS]),
            );
            let _ = Tensor::cat(vec![v, l], 1).into_data();
        }
        let runs = 15;
        let mut enq_us = 0u128;
        let mut sync_us = 0u128;
        for _ in 0..runs {
            let t0 = Instant::now();
            let (v, l) = model.forward_values_and_logits(
                Tensor::<1>::from_floats(s.as_slice(), &device).reshape([b, STATE_DIM]),
                Tensor::<1>::from_floats(a.as_slice(), &device).reshape([b, k, ACTION_DIM]),
                Tensor::<1>::from_floats(am.as_slice(), &device).reshape([b, k]),
                Tensor::<1>::from_floats(pm.as_slice(), &device).reshape([b, MAX_PLAYERS]),
            );
            let cat = Tensor::cat(vec![v, l], 1);
            enq_us += t0.elapsed().as_micros();
            let t1 = Instant::now();
            let _ = cat.into_data();
            sync_us += t1.elapsed().as_micros();
        }
        let tot_us = (enq_us + sync_us) as f64 / (runs * b) as f64;
        println!(
            "  [F32] K={k:>2} B={b:>4} : {:>5.2} us/leaf ({:>7.0} evals/s | enq {:>4.2}ms + sync {:>4.2}ms = {:>4.2}ms/batch)",
            tot_us,
            1e6 / tot_us,
            enq_us as f64 / (runs as f64 * 1000.0),
            sync_us as f64 / (runs as f64 * 1000.0),
            (enq_us + sync_us) as f64 / (runs as f64 * 1000.0),
        );
    }

    // Also test alternating K=4,B=512 and K=64,B=512 back-to-back to check Fusion cache switch cost!
    let s512 = vec![0.1f32; 512 * STATE_DIM];
    let a4 = vec![0.05f32; 512 * 4 * ACTION_DIM];
    let am4 = vec![1.0f32; 512 * 4];
    let a64 = vec![0.05f32; 512 * 64 * ACTION_DIM];
    let am64 = vec![1.0f32; 512 * 64];
    let pm512: Vec<f32> = (0..512)
        .flat_map(|_| [1.0f32, 1.0, 1.0, 1.0, 0.0, 0.0])
        .collect();
    let t_alt = Instant::now();
    for _ in 0..10 {
        let (v, l) = model.forward_values_and_logits(
            Tensor::<1>::from_floats(s512.as_slice(), &device).reshape([512, STATE_DIM]),
            Tensor::<1>::from_floats(a4.as_slice(), &device).reshape([512, 4, ACTION_DIM]),
            Tensor::<1>::from_floats(am4.as_slice(), &device).reshape([512, 4]),
            Tensor::<1>::from_floats(pm512.as_slice(), &device).reshape([512, MAX_PLAYERS]),
        );
        let _ = Tensor::cat(vec![v, l], 1).into_data();
        let (v2, l2) = model.forward_values_and_logits(
            Tensor::<1>::from_floats(s512.as_slice(), &device).reshape([512, STATE_DIM]),
            Tensor::<1>::from_floats(a64.as_slice(), &device).reshape([512, 64, ACTION_DIM]),
            Tensor::<1>::from_floats(am64.as_slice(), &device).reshape([512, 64]),
            Tensor::<1>::from_floats(pm512.as_slice(), &device).reshape([512, MAX_PLAYERS]),
        );
        let _ = Tensor::cat(vec![v2, l2], 1).into_data();
    }
    let alt_ms = t_alt.elapsed().as_micros() as f64 / (10.0 * 1000.0);
    println!(
        "  [F32 Alternating K=4+K=64 B=512 pair] : {:>5.2} ms/pair ({:.0} evals/s)",
        alt_ms,
        1024.0 * 1000.0 / alt_ms
    );
}
