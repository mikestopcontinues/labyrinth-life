use super::protocol::ReplyPayload;
#[cfg(feature = "metal-train")]
use super::*;
#[cfg(feature = "metal-train")]
use crate::model::{LabyrinthNet, LabyrinthNetConfig};
#[cfg(feature = "metal-train")]
use burn::prelude::Device;
#[cfg(feature = "metal-train")]
use lablife_ai::encoder::{ACTION_DIM, encode_actions, encode_state, get_candidate_actions};
#[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
use lablife_ai::fast_net::FastNet;
#[cfg(feature = "metal-train")]
use lablife_rules::engine::{apply_action_mut, create_game};
#[cfg(feature = "metal-train")]
use lablife_rules::types::RulesetConfig;
#[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
use std::time::Instant;

#[test]
fn reply_payload_softmax_sanitizes_non_finite_logits() {
    let ego = [0.5, 0.5, 0.0, 0.0, 0.0, 0.0];
    let payload = ReplyPayload::Vec(vec![
        (ego, vec![f32::NAN, f32::NAN]),
        (ego, vec![f32::NEG_INFINITY, f32::NEG_INFINITY]),
        (ego, vec![0.0, f32::NAN]),
        (ego, Vec::new()),
    ]);
    let outs = payload.into_eval_outputs();
    assert_eq!(outs[0].2, vec![0.5, 0.5]);
    assert_eq!(outs[1].2, vec![0.5, 0.5]);
    assert_eq!(outs[2].2, vec![1.0, 0.0]);
    assert_eq!(outs[3].2, Vec::<f32>::new());
    for (_, _, priors) in &outs[..3] {
        assert!(priors.iter().all(|p| p.is_finite() && *p >= 0.0));
        assert!((priors.iter().sum::<f32>() - 1.0).abs() < 1e-5);
    }
}

#[cfg(feature = "metal-train")]
#[test]
fn gpu_f16_matches_fast_net_f32_zero_nan_on_late_game_states() {
    let device = Device::default();
    let net = LabyrinthNet::new(&LabyrinthNetConfig::new(), &device)
        .to_fast_net()
        .expect("to_fast_net");
    let server = GpuEvalServer::spawn_f16(&net).expect("spawn f16 server");

    let mut states = Vec::new();
    let mut actions_owned = Vec::new();
    let mut rng = 0xCAFE_BABEu32;

    // Play several games deep into late game so scores, board size, and action counts vary widely
    for g in 0..8usize {
        let mut st = create_game(
            &format!("f16-parity-{g}"),
            4,
            20,
            RulesetConfig::canonical(),
            None,
        )
        .expect("valid f16 parity game");
        for step in 0..140 {
            if matches!(st.phase, lablife_rules::types::GamePhase::GameOver { .. }) {
                break;
            }
            let cands = get_candidate_actions(&st, &mut rng);
            if cands.len() >= 2 && step % 5 == 0 && states.len() < 48 {
                states.push(encode_state(&st));
                actions_owned.push(encode_actions(&st, &cands));
            }
            let (ns, r) = lablife_core::next_rng(rng);
            rng = ns;
            let pick = cands[((r * cands.len() as f64) as usize).min(cands.len() - 1)];
            apply_action_mut(&mut st, pick).expect("apply f16 parity action");
        }
    }
    assert!(states.len() >= 24, "collected {} states", states.len());

    let slices: Vec<&[[f32; ACTION_DIM]]> = actions_owned.iter().map(Vec::as_slice).collect();
    let cpu_out = net.evaluate_batch(&states, &slices, 4);
    let gpu_out = server
        .eval_batch_blocking(&states, &slices, 4)
        .expect("eval_batch_blocking");
    assert_eq!(cpu_out.len(), gpu_out.len());

    let mut max_v_diff = 0.0f32;
    let mut max_p_diff = 0.0f32;
    let mut top1_matches = 0usize;
    for ((cv, cl, cp), (gv, gl, gp)) in cpu_out.iter().zip(gpu_out.iter()) {
        for p in 0..4 {
            assert!(gv[p].is_finite(), "NaN/Inf in GPU f16 value output!");
            max_v_diff = max_v_diff.max((cv[p] - gv[p]).abs());
        }
        for (&a, &b) in cl.iter().zip(gl.iter()) {
            assert!(b.is_finite(), "NaN/Inf in GPU f16 logit output!");
            let _ = a;
        }
        for (&a, &b) in cp.iter().zip(gp.iter()) {
            assert!(b.is_finite(), "NaN/Inf in GPU f16 prior output!");
            max_p_diff = max_p_diff.max((a - b).abs());
        }
        let c_top = cp
            .iter()
            .enumerate()
            .max_by(|x, y| x.1.total_cmp(y.1))
            .map(|x| x.0);
        let g_top = gp
            .iter()
            .enumerate()
            .max_by(|x, y| x.1.total_cmp(y.1))
            .map(|x| x.0);
        if c_top == g_top {
            top1_matches += 1;
        }
    }
    let agree = top1_matches as f32 / cpu_out.len() as f32;
    assert!(
        max_v_diff < 5e-3,
        "GPU f16 value drift too large: {max_v_diff}"
    );
    assert!(
        max_p_diff < 1e-2,
        "GPU f16 prior drift too large: {max_p_diff}"
    );
    assert!(
        agree >= 0.95,
        "GPU f16 top-1 agreement too low: {:.1}%",
        agree * 100.0
    );
}

#[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
#[test]
fn native_metal_server_streaming_pool_smoke() {
    use crate::eval::{AsyncSeatAgent, play_single_arena_game_async_ex};
    use crate::rules_lab::{az_mcts_cfg, az_mcts_cfg_skill_clinch};
    use lablife_rules::types::{HazardMoveMode, TurnOrderMode};

    let v12_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../checkpoints/generalist-v12-clean/alphazero-generalist-v12.llnn");
    let net = if let Ok(bytes) = std::fs::read(&v12_path) {
        FastNet::from_bytes(&bytes).expect("decode v12.llnn")
    } else {
        FastNet::deterministic_random(2026)
    };
    let server = GpuEvalServer::spawn(&net).expect("spawn server");
    let pool = server
        .spawn_streaming_pool(4, 32, |gi: usize, eval| async move {
            let mut rs = RulesetConfig::canonical();
            rs.match_points = 3;
            rs.mismatch_points = 0;
            rs.void_points = -1;
            rs.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            rs.hazard_move_mode = HazardMoveMode::Ricochet;
            let agents = vec![
                AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(32, 1, 0.0)),
                AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.05)),
                AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.05)),
                AsyncSeatAgent::AlphaZero(az_mcts_cfg(0, 1, 0.0)),
            ];
            play_single_arena_game_async_ex(
                "metal-smoke",
                &agents,
                &eval,
                18,
                &rs,
                None,
                None,
                gi,
                None,
                true,
            )
            .await
            .expect("arena game")
        })
        .expect("spawn streaming pool");

    let h1 = pool.submit_batch((0..8).collect());
    let h2 = pool.submit_batch((8..16).collect());
    let r1 = h1.join().expect("join batch 1");
    let r2 = h2.join().expect("join batch 2");
    assert_eq!(r1.len(), 8);
    assert_eq!(r2.len(), 8);
    for s in r1.iter().chain(r2.iter()) {
        assert!(s.turns() > 0);
    }
    drop(pool);
    drop(server);
}

#[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
#[test]
#[ignore = "manual end-to-end Native Metal FP16 MCTS throughput benchmark"]
fn bench_native_metal_mcts_end_to_end() {
    use crate::eval::{AsyncSeatAgent, play_single_arena_game_async_ex};
    use crate::rules_lab::{az_mcts_cfg, az_mcts_cfg_skill_clinch};
    use lablife_rules::types::{HazardMoveMode, TurnOrderMode};

    let v12_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../checkpoints/generalist-v12-clean/alphazero-generalist-v12.llnn");
    let net = if let Ok(bytes) = std::fs::read(&v12_path) {
        FastNet::from_bytes(&bytes).expect("decode v12.llnn")
    } else {
        FastNet::deterministic_random(2026)
    };
    let t_init = Instant::now();
    let server = GpuEvalServer::spawn(&net).expect("spawn server");
    eprintln!(
        "[bench-metal] server init in {:.2}s",
        t_init.elapsed().as_secs_f64()
    );
    let pool = server
        .spawn_streaming_pool(8, 320, |gi: usize, eval| async move {
            let mut rs = RulesetConfig::canonical();
            rs.match_points = 3;
            rs.mismatch_points = 0;
            rs.void_points = -1;
            rs.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            rs.hazard_move_mode = HazardMoveMode::Ricochet;
            let agents = if gi.is_multiple_of(2) {
                // Sym 4P Club(32)
                vec![AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.05)); 4]
            } else {
                // Mix 4P Expert(112)/Club(32)/Pol(0)
                vec![
                    AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(112, 1, 0.0)),
                    AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(32, 1, 0.0)),
                    AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(32, 1, 0.0)),
                    AsyncSeatAgent::AlphaZero(az_mcts_cfg(0, 1, 0.0)),
                ]
            };
            play_single_arena_game_async_ex(
                "metal-bench",
                &agents,
                &eval,
                18,
                &rs,
                None,
                None,
                gi,
                None,
                gi.is_multiple_of(2),
            )
            .await
            .expect("arena game")
        })
        .expect("spawn streaming pool");

    let n_games = 256usize;
    let t0 = Instant::now();
    let h = pool.submit_batch((0..n_games).collect());
    let res = h.join().expect("join bench batch");
    let sec = t0.elapsed().as_secs_f64();
    let st = server.stats();
    let avg_b = st.total_leaves as f64 / st.total_dispatches.max(1) as f64;
    eprintln!(
        "[bench-metal] {n_games} 4P Sym+Mix games in {sec:.2}s -> {:.1} g/s | {} leaves @ {:.0} evals/s | avg B={avg_b:.1} | pack={:.2}s gpu={:.2}s wait={:.2}s",
        res.len() as f64 / sec,
        st.total_leaves,
        st.total_leaves as f64 / sec,
        st.total_pack_us as f64 / 1e6,
        st.total_gpu_us as f64 / 1e6,
        st.total_wait_us as f64 / 1e6,
    );
    drop(pool);
    drop(server);
}
