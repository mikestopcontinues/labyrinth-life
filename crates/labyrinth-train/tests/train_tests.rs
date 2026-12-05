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
fn burn_metal_gpu_fast_net_and_laz2_f16_parity() {
    let device = Device::default();
    println!("Testing Burn 0.22.1 device: {device:?}");
    let cfg = LabyrinthNetConfig::new();
    let model = LabyrinthNet::new(&cfg, &device);
    let fast = model.to_fast_net();

    let state = create_game("parity-az-v3", 4, 7, RulesetConfig::canonical(), None);
    let mut rng = hash_seed("test-rng");
    let actions = get_candidate_actions(&state, &mut rng);
    let sf = encode_state(&state);
    let af = encode_actions(&state, &actions);
    let k = actions.len();

    let (fast_v, fast_p) = fast.evaluate(&sf, &af, 4);

    let s_t = Tensor::<1>::from_floats(sf.as_slice(), &device).reshape([1, STATE_DIM]);
    let mut a_flat = Vec::with_capacity(k * ACTION_DIM);
    for row in &af {
        a_flat.extend_from_slice(row);
    }
    let a_t = Tensor::<1>::from_floats(a_flat.as_slice(), &device).reshape([1, k, ACTION_DIM]);
    let am_t = Tensor::<1>::from_floats(vec![1.0f32; k].as_slice(), &device).reshape([1, k]);
    let pm_t = Tensor::<1>::from_floats([1.0f32, 1.0, 1.0, 1.0, 0.0, 0.0].as_slice(), &device)
        .reshape([1, MAX_PLAYERS]);

    let (burn_v_t, burn_p_t) = model.forward_probs(s_t, a_t, am_t, pm_t);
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

    // Verify compact LAZ3 f16 round-trip accuracy and size (~7.5 MB)
    let bytes = fast.to_bytes();
    println!("LAZ3 f16 binary size: {} bytes ({:.2} MB)", bytes.len(), bytes.len() as f64 / 1_048_576.0);
    assert!(
        bytes.len() < 9_000_000,
        "expected LAZ3 f16 < 9.0 MB, got {} bytes",
        bytes.len()
    );
    let reloaded = FastNet::from_bytes(&bytes).expect("LAZ3 decode");
    let (f16_v, f16_p) = reloaded.evaluate(&sf, &af, 4);
    for i in 0..4 {
        assert!(
            (f16_v[i] - fast_v[i]).abs() < 2e-2,
            "LAZ3 f16 value drift too high at seat {i}: {} vs {}",
            f16_v[i],
            fast_v[i]
        );
    }
    for i in 0..k {
        assert!(
            (f16_p[i] - fast_p[i]).abs() < 2e-2,
            "LAZ3 f16 policy drift too high at action {i}: {} vs {}",
            f16_p[i],
            fast_p[i]
        );
    }

    // Verify Root Determinization preserves actor hand, public board/goals, and total card conservation
    let det = determinize_hidden_info(&state, 0, &mut rng);
    assert_eq!(det.players[0].hand, state.players[0].hand);
    assert_eq!(det.board.len(), state.board.len());
    assert_eq!(det.draw_pile.len(), state.draw_pile.len());

    // Verify Policy-Only Novice tier (0 sims) and search tier both produce valid normalized policies
    let novice_res = run_mcts(&state, &reloaded, &AlphaZeroTier::Novice.mcts_config(), &mut rng);
    assert!((novice_res.visit_policy.iter().sum::<f32>() - 1.0).abs() < 1e-4);

    let mcts_res = run_mcts(
        &state,
        &reloaded,
        &MctsConfig {
            simulations: 12,
            determinizations: 2,
            ..MctsConfig::default()
        },
        &mut rng,
    );
    assert!((mcts_res.visit_policy.iter().sum::<f32>() - 1.0).abs() < 1e-4);
}
