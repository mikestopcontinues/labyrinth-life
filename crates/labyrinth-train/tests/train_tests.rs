use burn::prelude::*;
use labyrinth_ai::encoder::{
    encode_actions, encode_state, get_candidate_actions, ACTION_DIM, MAX_PLAYERS, STATE_DIM,
};
use labyrinth_ai::fast_net::FastNet;
use labyrinth_ai::mcts::{determinize_hidden_info, run_mcts, AlphaZeroTier, MctsConfig};
use labyrinth_deck::hash_seed;
use labyrinth_rules::engine::create_game;
use labyrinth_rules::types::RulesetConfig;
use labyrinth_train::model::{LabyrinthNet, LabyrinthNetConfig};

#[test]
fn burn_metal_gpu_film_fast_net_batched_and_laz4_f16_parity() {
    let device = Device::default();
    println!("Testing Burn 0.22.1 device: {device:?}");
    let cfg = LabyrinthNetConfig::new();
    let model = LabyrinthNet::new(&cfg, &device);
    let fast = model.to_fast_net();

    let mut r_var = RulesetConfig::canonical();
    r_var.match_points = 3;
    r_var.void_points = -1;
    r_var.know_how_mode = labyrinth_rules::types::KnowHowMode::Sanctuary;
    r_var.void_behavior = labyrinth_rules::types::VoidBehavior::OptionalSwap;
    r_var.hazard_move_mode = labyrinth_rules::types::HazardMoveMode::Ricochet;
    let state = create_game("parity-az-v5", 4, 11, r_var, None);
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

    let (burn_v_t, burn_p_t) = model.forward_probs(s_t.clone(), a_t.clone(), am_t.clone(), pm_t.clone());
    let burn_v = burn_v_t.into_data().try_to_vec::<f32>().unwrap();
    let burn_p = burn_p_t.into_data().try_to_vec::<f32>().unwrap();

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
    let lb_v = lb_v_t.into_data().try_to_vec::<f32>().unwrap();
    let lb_p = lb_p_t.into_data().try_to_vec::<f32>().unwrap();
    for i in 0..4 {
        assert!((lb_v[i] - f16_v[i]).abs() < 1e-4, "load_from_fast_net value mismatch");
    }
    for i in 0..k {
        assert!((lb_p[i] - f16_p[i]).abs() < 1e-4, "load_from_fast_net policy mismatch");
    }

    // 5. Verify Root Determinization preserves actor hand, public board/goals, and total card conservation
    let det = determinize_hidden_info(&state, 0, &mut rng);
    assert_eq!(det.players[0].hand, state.players[0].hand);
    assert_eq!(det.board.len(), state.board.len());
    assert_eq!(det.draw_pile.len(), state.draw_pile.len());

    // 6. Verify Policy-Only Novice tier (0 sims) and batched MCTS search tier both produce valid normalized policies
    let novice_res = run_mcts(&state, &reloaded, &AlphaZeroTier::Novice.mcts_config(), &mut rng);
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
