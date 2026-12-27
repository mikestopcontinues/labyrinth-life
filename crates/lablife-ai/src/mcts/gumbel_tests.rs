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
        try_clinch_active_candidates(&nodes, 0, &active, &safe_logits, &ego_v, 0, 2, 10.0, 10.0,),
        Some(0),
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
        Some(0),
        "se_clinched should still clinch using lead_q when beating all visited children"
    );
}
