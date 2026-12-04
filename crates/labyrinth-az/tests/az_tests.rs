use burn::prelude::*;
use labyrinth_az::encoder::{
    ACTION_DIM, MAX_PLAYERS, STATE_DIM, encode_actions, encode_state, get_candidate_actions,
};
use labyrinth_az::mcts::{MctsConfig, run_mcts};
use labyrinth_az::model::{LabyrinthNet, LabyrinthNetConfig};
use labyrinth_core::deck::hash_seed;
use labyrinth_core::engine::create_game;
use labyrinth_core::types::RulesetConfig;

#[test]
fn burn_metal_gpu_and_fast_net_exact_parity() {
    let device = Device::default();
    println!("Testing Burn 0.22.1 device: {device:?}");
    let cfg = LabyrinthNetConfig::new();
    let model = LabyrinthNet::new(&cfg, &device);
    let fast = model.to_fast_net();

    let state = create_game("parity-az-1", 4, 7, RulesetConfig::canonical(), None);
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

    let mcts_res = run_mcts(
        &state,
        &fast,
        &MctsConfig {
            simulations: 16,
            ..MctsConfig::default()
        },
        &mut rng,
    );
    let p_sum: f32 = mcts_res.visit_policy.iter().sum();
    assert!((p_sum - 1.0).abs() < 1e-4);
}
