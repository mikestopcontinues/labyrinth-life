use super::*;
use lablife_rules::{RulesetConfig, engine::create_game};

fn make_child_node(base: &lablife_rules::GameState, visits: u32, actor0_sum: f32) -> MctsNode {
    let mut node = MctsNode::new(base.clone());
    node.visits = visits;
    node.value_sum[0] = actor0_sum;
    node
}

#[test]
fn exact_clinched_checks_eliminated_children_against_adversarial_lead_floor() {
    let state = create_game(
        "gumbel-clinch-bound",
        2,
        7,
        RulesetConfig::canonical(),
        None,
    )
    .expect("valid canonical game");
    let mut root = MctsNode::new(state.clone());
    root.children = vec![Some(1), Some(2), Some(3)];

    // Slot 0 (active lead): logit=10, v=4, sum=3.2 (q=0.8) -> lead_now=20.8,
    //   optimistic lead_fin(v=14)=22.8, adversarial lead_floor(v=14)=13.657.
    // Slot 1 (active trailer): logit=-5, v=4, sum=0.4 (q=0.1) -> trail_ceil(v=14)=6.886
    //   => exact_clinched is TRUE against active trailer.
    // Slot 2 (eliminated child, visited): logit=5, v=2, sum=1.6 (q=0.8) ->
    //   score_now=15.8 < 20.8, score_fin(v=14)=17.8 (beats lead_floor=13.657,
    //   even though it loses to optimistic lead_q=22.8!).
    let mut nodes = vec![
        root,
        make_child_node(&state, 4, 3.2),
        make_child_node(&state, 4, 0.4),
        make_child_node(&state, 2, 1.6),
    ];
    let active = [0usize, 1usize];
    let ego_v = [0.5f32; MAX_PLAYERS];

    let blocked_logits = [10.0f32, -5.0, 5.0];
    assert_eq!(
        try_clinch_active_candidates(
            &nodes,
            0,
            &active,
            &blocked_logits,
            &ego_v,
            0,
            2,
            10.0,
            10.0,
        ),
        None,
        "exact_clinched must NOT trigger when an eliminated child beats adversarial lead_floor"
    );

    // Positive control: once eliminated child is strictly below adversarial lead_floor
    // (-5.0 + 16.0 * 0.8 = 7.8 < 13.657), exact_clinched triggers cleanly.
    let safe_logits = [10.0f32, -5.0, -5.0];
    assert_eq!(
        try_clinch_active_candidates(&nodes, 0, &active, &safe_logits, &ego_v, 0, 2, 10.0, 10.0),
        Some(ClinchOutcome::Exact(0)),
        "exact_clinched should trigger when all visited children lie below adversarial lead_floor"
    );

    // se_clinched (min_v >= 12, exact_clinched == false) continues using lead_q cleanly.
    nodes[1].visits = 12;
    nodes[1].value_sum[0] = 9.6; // q=0.8
    nodes[2].visits = 12;
    nodes[2].value_sum[0] = 1.2; // q=0.1
    let se_logits = [1.0f32, 0.0, -2.0];
    assert_eq!(
        try_clinch_active_candidates(&nodes, 0, &active, &se_logits, &ego_v, 0, 2, 20.0, 20.0),
        Some(ClinchOutcome::Se(0)),
        "se_clinched should still clinch using lead_q when beating all visited children"
    );
}

#[test]
fn exact_clinched_at_two_active_stops_immediately_without_solo_finalist_visits() {
    use super::super::config::{EvalOutput, poll_ready_once};
    use crate::encoder::{ACTION_DIM, STATE_DIM};
    use lablife_rules::engine::get_legal_actions;
    use std::cell::Cell;

    struct AdversarialZeroEval {
        calls: Cell<usize>,
    }

    impl AsyncLeafEvaluator<STATE_DIM, ACTION_DIM> for AdversarialZeroEval {
        type Output = EvalOutput;

        fn eval_batch<'a>(
            &'a self,
            states: &'a [[f32; STATE_DIM]],
            actions: &'a [&'a [[f32; ACTION_DIM]]],
            _player_count: usize,
        ) -> impl core::future::Future<Output = Vec<EvalOutput>> + 'a {
            self.calls.set(self.calls.get() + states.len());
            let out = actions
                .iter()
                .map(|acts| {
                    let k = acts.len();
                    let uniform = if k > 0 { 1.0 / (k as f32) } else { 0.0 };
                    // Worst-case adversarial 0.0 win probability for acting player 0!
                    ([0.0f32; MAX_PLAYERS], vec![0.0; k], vec![uniform; k])
                })
                .collect();
            async move { out }
        }
    }

    let state = create_game(
        "gumbel-exact-stop-immediate",
        2,
        7,
        RulesetConfig::canonical(),
        None,
    )
    .expect("valid canonical game");
    let legal = get_legal_actions(&state, 8);
    assert!(
        legal.len() >= 3,
        "setup goal phase must offer at least 3 legal actions"
    );

    let mut root = MctsNode::new(state.clone());
    root.actions = legal[..3].to_vec();
    root.children = vec![Some(1), Some(2), Some(3)];
    root.expanded = true;
    root.visits = 11;

    // Pre-populated subtree mimicking the final 2-candidate halving phase (`gumbel_top_k = 2`
    // picks active = [0, 1] by logit, while slot 2 is an already-visited eliminated child):
    // - Slot 0 (active lead): logit=10.0, v=4, sum=3.2 (q=0.8).
    //   With simulations=32 -> visits_per_cand=16; at round=2, rem_rounds_left=14, max_v_final=18:
    //   lead_floor = 10.0 + (50+18)*0.25*(3.2/18) = 13.022.
    // - Slot 1 (active trailer): logit=-5.0, v=4, sum=0.4 (q=0.1).
    //   trail_ceil = -5.0 + 17.0*(14.4/18) = 8.6 < 13.022 -> exact_clinched fires!
    // - Slot 2 (eliminated child): logit=-5.5 (< -5.0), v=2, sum=2.0 (q=1.0).
    //   score_now=8.0 < 20.8 and score_fin(v=18)=11.5 < 13.022 -> beats_all_visited_children == true!
    // Crucially, if run_gumbel_halving_async fell through into the solo-finalist loop with 28
    // remaining simulations returning adversarial 0.0 (lv=4 < 12 so solo_finalist_exact_clinched
    // is false!), slot 0 would drop to 10.0 + 20.5*(3.2/32) = 12.05 < slot 2's 15.0 and FLIP!
    let mut lead_child = make_child_node(&state, 4, 3.2);
    lead_child.terminal_values = Some([0.0; MAX_PLAYERS]);
    lead_child.expanded = true;
    let trail_child = make_child_node(&state, 4, 0.4);
    let elim_child = make_child_node(&state, 2, 2.0);
    let mut nodes = vec![root, lead_child, trail_child, elim_child];

    let root_logits = [10.0f32, -5.0, -5.5];
    let root_priors = [0.9999f32, 0.00005, 0.00005];
    let ego_v = [0.5f32; MAX_PLAYERS];
    let params = GumbelRunParams {
        simulations: 32,
        top_k: 2,
        c_puct: 1.4,
        fpu_reduction: 0.24,
        gumbel_noise: false,
        can_fast_clinch: true,
    };
    let eval = AdversarialZeroEval {
        calls: Cell::new(0),
    };
    let mut rng = 42u32;
    let mut trans = DecisionTransTable::new(256);

    poll_ready_once(run_gumbel_halving_async(
        &mut nodes,
        0,
        0,
        2,
        ego_v,
        &root_logits,
        params,
        &eval,
        &mut rng,
        &mut trans,
    ));

    assert_eq!(
        nodes[1].visits, 4,
        "exact_clinched must skip the solo-finalist loop so lead_s gets 0 extra visits"
    );
    assert_eq!(
        eval.calls.get(),
        0,
        "exact_clinched must not dispatch any extra leaf evaluations"
    );

    let visits = [
        nodes[1].visits as f32,
        nodes[2].visits as f32,
        nodes[3].visits as f32,
    ];
    let q_sum = [
        nodes[1].value_sum[0],
        nodes[2].value_sum[0],
        nodes[3].value_sum[0],
    ];
    let (_, chosen) = build_gumbel_root_policy(
        &visits,
        &q_sum,
        &visits,
        &root_priors,
        &root_logits,
        &ego_v,
        false,
        2,
        0.0,
        &mut rng,
    );
    assert_eq!(
        chosen, 0,
        "lead_s must remain the strict argmax winner with 0.00% adversarial flip"
    );
}

#[test]
fn build_gumbel_root_policy_handles_all_neg_inf_logits_without_nan() {
    let visits = [1.0f32, 1.0, 1.0];
    let q_sum = [0.5f32, 0.4, 0.3];
    let q_cnt = [1.0f32, 1.0, 1.0];
    let priors = [1.0 / 3.0; 3];
    let neg_inf_logits = [f32::NEG_INFINITY; 3];
    let ego_v = [0.5f32; MAX_PLAYERS];
    let mut rng = 77u32;

    let (policy, chosen) = build_gumbel_root_policy(
        &visits,
        &q_sum,
        &q_cnt,
        &priors,
        &neg_inf_logits,
        &ego_v,
        false,
        2,
        0.0,
        &mut rng,
    );
    assert_eq!(policy.len(), 3);
    assert!(policy.iter().all(|p| p.is_finite() && *p > 0.0));
    let sum: f32 = policy.iter().sum();
    assert!((sum - 1.0).abs() < 1e-5, "policy must sum to 1, got {sum}");
    assert!(chosen < 3);
}

#[test]
fn select_index_from_weights_guards_non_finite_and_large_counts() {
    let mut rng = 99u32;
    assert_eq!(
        select_index_from_weights(&[f32::NAN, f32::NAN], 1.0, &mut rng),
        0
    );
    assert_eq!(
        select_index_from_weights(&[f32::INFINITY, f32::NEG_INFINITY], 1.0, &mut rng),
        0
    );
    assert_eq!(
        select_index_from_weights(&[0.0, 0.0, 0.0], 1.0, &mut rng),
        0
    );
    assert_eq!(select_index_from_weights(&[1.0, 500.0], 0.06, &mut rng), 1);
}
