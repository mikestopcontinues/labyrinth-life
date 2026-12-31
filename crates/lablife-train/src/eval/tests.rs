use super::*;

#[allow(clippy::too_many_arguments)]
fn make_game_stats(
    wins: Vec<f32>,
    phys_wins: Vec<f32>,
    rank_scores: Vec<f32>,
    turns: u32,
    sd: bool,
    is_draw: bool,
    spread: f32,
    runner_up_margin: f32,
    has_mid: bool,
    mid_leader_won: f32,
    brier_sum: f32,
    brier_cnt: u32,
    tag: u32,
) -> SingleGameStats {
    let n = wins.len();
    let mut power_usage = [0u32; 16];
    let mut power_fizzles = [0u32; 16];
    let mut forced_power_fizzles = [0u32; 16];
    let mut power_offered = [0u32; 16];
    let mut power_chosen = [0u32; 16];
    let mut hand_turns_held = [0u32; 16];
    let mut hand_cards_played = [0u32; 16];
    let mut power_pair_wins = [[0u32; 16]; 16];

    let idx = (tag as usize) % 16;
    let next_idx = (idx + 1) % 16;
    power_usage[idx] = 2 + tag;
    power_fizzles[idx] = tag;
    forced_power_fizzles[idx] = tag / 2;
    power_offered[idx] = 4 + tag;
    power_chosen[idx] = 1 + tag;
    hand_turns_held[idx] = 5 + tag;
    hand_cards_played[idx] = 1 + tag;
    power_pair_wins[idx][next_idx] = 1 + tag;

    SingleGameStats {
        wins,
        phys_wins,
        rank_scores,
        norm_scores: vec![0.5; n],
        turns,
        sd,
        is_draw,
        spread,
        runner_up_margin,
        dead_ends: 1 + tag,
        voids: tag,
        sabotage: 2 * tag,
        lead_changes: 1 + tag,
        late_lead_changes: tag,
        close_tension_2nd: 0.25 + 0.1 * (tag as f32),
        mid_leader_won,
        has_mid,
        avg_ent: 0.4 + 0.05 * (tag as f32),
        avg_kl: 0.1 + 0.02 * (tag as f32),
        overthrow_rate: 0.2 + 0.05 * (tag as f32),
        avg_q_spread: 0.15 + 0.03 * (tag as f32),
        brier_sum,
        brier_cnt,
        sanc_self: tag,
        sanc_perim: tag + 1,
        sanc_card: tag % 2,
        charm_peeks: tag,
        charm_swaps: tag / 2,
        pick_goal_from_hand_actions: tag % 3,
        chapter_pivots: tag,
        side_hustle_triggers: tag / 2,
        greed_reinventions: tag + 1,
        void_swaps: tag,
        void_keeps: tag + 2,
        voluntary_voids_live: tag,
        dead_end_dodges: 2 + tag,
        total_move_turns: 10,
        endowment_loss_turns: tag,
        unclamped_punished_turns: 1 + tag,
        scoring_turns: 4 + tag,
        total_player_turns: 20,
        command_damage_pts: 2 + tag,
        self_move_gain_pts: 10,
        power_usage,
        power_fizzles,
        forced_power_fizzles,
        power_offered,
        power_chosen,
        hand_turns_held,
        hand_cards_played,
        power_pair_wins,
    }
}

fn assert_results_close(a: &ArenaMatchResult, b: &ArenaMatchResult, tol: f32) {
    assert_eq!(a.games, b.games);
    assert_eq!(a.win_rates.len(), b.win_rates.len());
    for i in 0..a.win_rates.len() {
        assert!((a.win_rates[i] - b.win_rates[i]).abs() <= tol);
        assert!((a.physical_seat_win_rates[i] - b.physical_seat_win_rates[i]).abs() <= tol);
        assert!((a.avg_rank_scores[i] - b.avg_rank_scores[i]).abs() <= tol);
    }
    let scalar_pairs = [
        ("avg_turns", a.avg_turns, b.avg_turns),
        ("p95_turns", a.p95_turns, b.p95_turns),
        ("turns_cv", a.turns_cv, b.turns_cv),
        ("sd_rate", a.sd_rate, b.sd_rate),
        ("draw_rate", a.draw_rate, b.draw_rate),
        ("sd_or_draw_rate", a.sd_or_draw_rate, b.sd_or_draw_rate),
        ("avg_spread", a.avg_spread, b.avg_spread),
        (
            "avg_runner_up_margin",
            a.avg_runner_up_margin,
            b.avg_runner_up_margin,
        ),
        ("avg_dead_ends", a.avg_dead_ends, b.avg_dead_ends),
        ("avg_voids", a.avg_voids, b.avg_voids),
        ("avg_sabotage", a.avg_sabotage, b.avg_sabotage),
        ("avg_lead_changes", a.avg_lead_changes, b.avg_lead_changes),
        (
            "avg_late_lead_changes",
            a.avg_late_lead_changes,
            b.avg_late_lead_changes,
        ),
        (
            "second_half_close_tension",
            a.second_half_close_tension,
            b.second_half_close_tension,
        ),
        (
            "midpoint_leader_conversion_lift",
            a.midpoint_leader_conversion_lift,
            b.midpoint_leader_conversion_lift,
        ),
        (
            "avg_policy_entropy",
            a.avg_policy_entropy,
            b.avg_policy_entropy,
        ),
        (
            "avg_kl_policy_prior",
            a.avg_kl_policy_prior,
            b.avg_kl_policy_prior,
        ),
        (
            "prior_top1_overthrown_rate",
            a.prior_top1_overthrown_rate,
            b.prior_top1_overthrown_rate,
        ),
        ("avg_q_spread", a.avg_q_spread, b.avg_q_spread),
        (
            "midgame_value_brier",
            a.midgame_value_brier,
            b.midgame_value_brier,
        ),
        (
            "avg_sanctuary_self",
            a.avg_sanctuary_self,
            b.avg_sanctuary_self,
        ),
        (
            "avg_sanctuary_perimeter",
            a.avg_sanctuary_perimeter,
            b.avg_sanctuary_perimeter,
        ),
        (
            "avg_sanctuary_card",
            a.avg_sanctuary_card,
            b.avg_sanctuary_card,
        ),
        ("avg_charm_peeks", a.avg_charm_peeks, b.avg_charm_peeks),
        ("avg_charm_swaps", a.avg_charm_swaps, b.avg_charm_swaps),
        (
            "avg_pick_goal_from_hand",
            a.avg_pick_goal_from_hand,
            b.avg_pick_goal_from_hand,
        ),
        (
            "avg_chapter_pivots",
            a.avg_chapter_pivots,
            b.avg_chapter_pivots,
        ),
        (
            "avg_side_hustle_triggers",
            a.avg_side_hustle_triggers,
            b.avg_side_hustle_triggers,
        ),
        (
            "avg_greed_reinventions",
            a.avg_greed_reinventions,
            b.avg_greed_reinventions,
        ),
        ("avg_void_swaps", a.avg_void_swaps, b.avg_void_swaps),
        ("avg_void_keeps", a.avg_void_keeps, b.avg_void_keeps),
        (
            "void_rate_when_goal_live",
            a.void_rate_when_goal_live,
            b.void_rate_when_goal_live,
        ),
        (
            "dead_end_dodge_rate",
            a.dead_end_dodge_rate,
            b.dead_end_dodge_rate,
        ),
        (
            "endowment_loss_turn_rate",
            a.endowment_loss_turn_rate,
            b.endowment_loss_turn_rate,
        ),
        (
            "unclamped_punished_turn_rate",
            a.unclamped_punished_turn_rate,
            b.unclamped_punished_turn_rate,
        ),
        (
            "command_damage_ratio",
            a.command_damage_ratio,
            b.command_damage_ratio,
        ),
        (
            "scoring_turn_rate",
            a.scoring_turn_rate,
            b.scoring_turn_rate,
        ),
    ];
    for (name, va, vb) in scalar_pairs {
        assert!((va - vb).abs() <= tol, "mismatch on {name}: {va} vs {vb}");
    }
    assert_eq!(a.power_usage_totals, b.power_usage_totals);
    assert_eq!(a.power_fizzle_totals, b.power_fizzle_totals);
    assert_eq!(a.forced_power_fizzle_totals, b.forced_power_fizzle_totals);
    assert_eq!(a.power_offered_totals, b.power_offered_totals);
    assert_eq!(a.power_chosen_totals, b.power_chosen_totals);
    assert_eq!(a.hand_turns_held_totals, b.hand_turns_held_totals);
    assert_eq!(a.hand_cards_played_totals, b.hand_cards_played_totals);
    assert_eq!(a.power_pair_wins, b.power_pair_wins);
}

#[test]
fn arena_match_accumulator_computes_exact_summary_math() {
    // 4 games across 3 agents with hand-verifiable turns, wins, ranks, margins, brier, and midpoint lift.
    let games = [
        make_game_stats(
            vec![1.0, 0.0, 0.0],
            vec![1.0, 0.0, 0.0],
            vec![1.0, 0.5, 0.0],
            10,
            false,
            false,
            6.0,
            2.0,
            true,
            1.0,
            0.4,
            2, // per-game brier = 0.2
            1,
        ),
        make_game_stats(
            vec![0.5, 0.5, 0.0],
            vec![0.0, 0.5, 0.5],
            vec![0.75, 0.75, 0.0],
            20,
            true,
            false,
            4.0,
            0.0,
            true,
            0.5,
            0.0,
            0, // skipped from brier_cnt!
            2,
        ),
        make_game_stats(
            vec![0.0, 1.0, 0.0],
            vec![0.0, 0.0, 1.0],
            vec![0.0, 1.0, 0.5],
            30,
            true,
            true, // both sd & draw -> sd_or_draw_sum increments once, not twice!
            8.0,
            4.0,
            false, // skipped from mid_cnt!
            0.0,
            1.2,
            4, // per-game brier = 0.3
            3,
        ),
        make_game_stats(
            vec![0.0, 0.0, 1.0],
            vec![1.0, 0.0, 0.0],
            vec![0.5, 0.0, 1.0],
            20,
            false,
            false,
            2.0,
            2.0,
            true,
            0.0,
            0.5,
            1, // per-game brier = 0.5
            4,
        ),
    ];

    let mut acc = ArenaMatchAccumulator::new(3);
    for g in &games {
        acc.push(g);
    }
    assert!((acc.sd_or_draw_sum - 2.0).abs() < 1e-6);
    let res = acc.finalize();

    assert_eq!(res.games, 4);
    assert!((res.win_rates[0] - 0.375).abs() < 1e-6);
    assert!((res.win_rates[1] - 0.375).abs() < 1e-6);
    assert!((res.win_rates[2] - 0.25).abs() < 1e-6);
    assert!((res.physical_seat_win_rates[0] - 0.5).abs() < 1e-6);
    assert!((res.physical_seat_win_rates[1] - 0.125).abs() < 1e-6);
    assert!((res.physical_seat_win_rates[2] - 0.375).abs() < 1e-6);
    assert!((res.avg_rank_scores[0] - 0.5625).abs() < 1e-6);
    assert!((res.avg_rank_scores[1] - 0.5625).abs() < 1e-6);
    assert!((res.avg_rank_scores[2] - 0.375).abs() < 1e-6);

    // Turns = [10, 20, 30, 20] -> mean = 20, sorted = [10, 20, 20, 30], p95_idx = floor(3.8)=3 -> 30
    // Sample variance = (100 + 0 + 100 + 0) / 3 = 200/3 -> cv = sqrt(200/3) / 20
    assert!((res.avg_turns - 20.0).abs() < 1e-6);
    assert!((res.p95_turns - 30.0).abs() < 1e-6);
    let expected_cv = (200.0f32 / 3.0).sqrt() / 20.0;
    assert!((res.turns_cv - expected_cv).abs() < 1e-6);

    assert!((res.sd_rate - 0.5).abs() < 1e-6);
    assert!((res.draw_rate - 0.25).abs() < 1e-6);
    // Game 1: sd=false, draw=false; Game 2: sd=true, draw=false; Game 3: sd=true, draw=true; Game 4: false, false
    // Exact union is 2/4 = 0.5 (NOT naive 0.5 + 0.25 = 0.75!).
    assert!((res.sd_or_draw_rate - 0.5).abs() < 1e-6);
    assert!((res.avg_spread - 5.0).abs() < 1e-6);
    assert!((res.avg_runner_up_margin - 2.0).abs() < 1e-6);

    // Midpoint lift: 3 games with has_mid (1.0 + 0.5 + 0.0 = 1.5), mean = 0.5, * n(3) = 1.5
    assert!((res.midpoint_leader_conversion_lift - 1.5).abs() < 1e-6);
    // Midgame brier: 3 games with brier_cnt > 0 -> (0.2 + 0.3 + 0.5) / 3 = 1/3
    assert!((res.midgame_value_brier - (1.0 / 3.0)).abs() < 1e-6);

    // Ratio checks across tags 1+2+3+4 = 10, mv_tot = 40, pturn_tot = 80, self_gain_tot = 40
    assert!((res.void_rate_when_goal_live - (10.0 / 40.0 * 100.0)).abs() < 1e-5);
    assert!((res.dead_end_dodge_rate - (18.0 / 40.0 * 100.0)).abs() < 1e-5);
    assert!((res.endowment_loss_turn_rate - (10.0 / 80.0)).abs() < 1e-6);
    assert!((res.scoring_turn_rate - (26.0 / 80.0)).abs() < 1e-6);
    assert!((res.command_damage_ratio - (18.0 / 40.0)).abs() < 1e-6);
    assert_eq!(res.power_usage_totals[1], 3);
    assert_eq!(res.power_usage_totals[4], 6);
    assert_eq!(res.power_pair_wins[2][3], 3);
}

#[test]
fn arena_match_accumulator_merge_is_associative_and_matches_monolithic() {
    let games: Vec<SingleGameStats> = (0u32..6)
        .map(|i| {
            let winner = (i as usize) % 4;
            let mut wins = vec![0.0; 4];
            let mut phys = vec![0.0; 4];
            wins[winner] = 1.0;
            phys[(winner + 1) % 4] = 1.0;
            let ranks = vec![
                if winner == 0 { 1.0 } else { 1.0 / 3.0 },
                if winner == 1 { 1.0 } else { 2.0 / 3.0 },
                if winner == 2 { 1.0 } else { 0.0 },
                if winner == 3 { 1.0 } else { 0.5 },
            ];
            make_game_stats(
                wins,
                phys,
                ranks,
                14 + i * 5,
                i % 2 == 0,
                i % 3 == 0,
                2.5 + (i as f32) * 1.5,
                1.0 + (i as f32) * 0.5,
                i != 2,
                if i % 2 == 0 { 1.0 } else { 0.0 },
                0.2 * ((i + 1) as f32),
                if i == 4 { 0 } else { 2 },
                i + 1,
            )
        })
        .collect();

    let build_slice = |slice: &[SingleGameStats]| {
        let mut acc = ArenaMatchAccumulator::new(4);
        for g in slice {
            acc.push(g);
        }
        acc
    };

    let mono = build_slice(&games);
    let a = build_slice(&games[0..2]);
    let b = build_slice(&games[2..4]);
    let c = build_slice(&games[4..6]);

    let mut left_assoc = a.clone();
    left_assoc.merge(&b);
    left_assoc.merge(&c);

    let mut bc = b.clone();
    bc.merge(&c);
    let mut right_assoc = a;
    right_assoc.merge(&bc);

    let mut asym = build_slice(&games[0..1]);
    asym.merge(&build_slice(&games[1..6]));

    assert!((left_assoc.sd_or_draw_sum - mono.sd_or_draw_sum).abs() < 1e-6);
    assert!((right_assoc.sd_or_draw_sum - mono.sd_or_draw_sum).abs() < 1e-6);
    assert!((asym.sd_or_draw_sum - mono.sd_or_draw_sum).abs() < 1e-6);

    let r_mono = mono.finalize();
    let r_left = left_assoc.finalize();
    let r_right = right_assoc.finalize();
    let r_asym = asym.finalize();

    assert_results_close(&r_mono, &r_left, 1e-5);
    assert_results_close(&r_mono, &r_right, 1e-5);
    assert_results_close(&r_mono, &r_asym, 1e-5);

    // Empty accumulator produces finite defaults without NaN or div-by-zero.
    let empty = ArenaMatchAccumulator::new(4).finalize();
    assert_eq!(empty.games, 0);
    assert!(empty.turns_cv.abs() < 1e-6);
    assert!(empty.midgame_value_brier.abs() < 1e-6);
    assert!((empty.midpoint_leader_conversion_lift - 1.0).abs() < 1e-6);
    assert!(empty.avg_turns.is_finite());

    // permute_agents reorders agent-indexed wins/ranks while preserving physical seat wins.
    let mut perm_sample = games[0].clone_for_permute_test();
    perm_sample.permute_agents(&[2, 0, 3, 1]);
    for (got, expected) in perm_sample.wins.iter().zip([0.0f32, 1.0, 0.0, 0.0]) {
        assert!((got - expected).abs() < 1e-6);
    }
    for (got, expected) in perm_sample.phys_wins.iter().zip(&games[0].phys_wins) {
        assert!((got - expected).abs() < 1e-6);
    }
}

trait SingleGameStatsTestExt {
    fn clone_for_permute_test(&self) -> SingleGameStats;
}

impl SingleGameStatsTestExt for SingleGameStats {
    fn clone_for_permute_test(&self) -> SingleGameStats {
        SingleGameStats {
            wins: self.wins.clone(),
            phys_wins: self.phys_wins.clone(),
            rank_scores: self.rank_scores.clone(),
            norm_scores: self.norm_scores.clone(),
            ..*self
        }
    }
}

/// Deterministic CPU mock `ArenaModelEvaluator` that yields `Poll::Pending` once per batch before
/// resolving via `FastNet`, verifying async suspension/polling produces bit-identical results to
/// the synchronous CPU runner across standard 2P, 2P `CardOnly` sanctuary, and 3P games.
struct YieldingCpuEvaluator<'a> {
    net: &'a lablife_ai::fast_net::FastNet,
    eval_calls: std::sync::atomic::AtomicUsize,
}

impl<'a> YieldingCpuEvaluator<'a> {
    fn new(net: &'a lablife_ai::fast_net::FastNet) -> Self {
        Self {
            net,
            eval_calls: std::sync::atomic::AtomicUsize::new(0),
        }
    }
}

struct YieldOnceThen<T> {
    yielded: bool,
    value: Option<T>,
}

impl<T: Unpin> core::future::Future for YieldOnceThen<T> {
    type Output = T;

    fn poll(
        mut self: core::pin::Pin<&mut Self>,
        cx: &mut core::task::Context<'_>,
    ) -> core::task::Poll<Self::Output> {
        if !self.yielded {
            self.yielded = true;
            cx.waker().wake_by_ref();
            return core::task::Poll::Pending;
        }
        core::task::Poll::Ready(self.value.take().expect("polled after completion"))
    }
}

impl
    lablife_ai::mcts::AsyncLeafEvaluator<
        { lablife_ai::encoder::STATE_DIM },
        { lablife_ai::encoder::ACTION_DIM },
    > for &YieldingCpuEvaluator<'_>
{
    type Output = lablife_ai::mcts::EvalOutput;

    fn eval_batch<'a>(
        &'a self,
        states: &'a [[f32; lablife_ai::encoder::STATE_DIM]],
        actions: &'a [&'a [[f32; lablife_ai::encoder::ACTION_DIM]]],
        player_count: usize,
    ) -> impl core::future::Future<Output = Vec<lablife_ai::mcts::EvalOutput>> + 'a {
        self.eval_calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let out = self
            .net
            .evaluate_batch_with_rule_cache(states, actions, player_count, None);
        YieldOnceThen {
            yielded: false,
            value: Some(out),
        }
    }
}

impl crate::eval_dispatch::ArenaModelEvaluator for &YieldingCpuEvaluator<'_> {
    type ModelEval<'a>
        = Self
    where
        Self: 'a;

    fn for_model(&self, model_id: usize) -> Self::ModelEval<'_> {
        assert_eq!(model_id, 0);
        *self
    }
}

fn block_on_yielding<F: core::future::Future>(fut: F) -> F::Output {
    let mut cx = core::task::Context::from_waker(core::task::Waker::noop());
    let mut pinned = core::pin::pin!(fut);
    loop {
        if let core::task::Poll::Ready(out) = pinned.as_mut().poll(&mut cx) {
            return out;
        }
    }
}

#[test]
fn sync_and_async_arena_runners_match_identically_across_2p_card_only_and_3p() {
    use lablife_ai::mcts::{MctsConfig, SearchStrategy};
    use lablife_rules::types::{
        DefenseSlot, LuckMode, PhilosophyMode, RulesetSpec, SanctuaryScope,
    };

    let net = lablife_ai::fast_net::FastNet::deterministic_random(1337);
    let cfg = MctsConfig::from_strategy(
        SearchStrategy::Gumbel {
            simulations: 4,
            determinizations: 1,
            top_k: 8,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            temperature: 0.0,
            gumbel_noise: false,
            fast_argmax_clinch: false,
        },
        false,
    );

    let card_only_rs = RulesetSpec {
        defense: DefenseSlot::KnowHow {
            sanctuary: SanctuaryScope::CardOnly,
            luck: LuckMode::Draw3Keep3,
            philosophy: PhilosophyMode::DiscardBlindTop,
        },
        ..RulesetSpec::canonical()
    };

    let cases: [(&str, usize, i16, RulesetSpec); 3] = [
        ("crn-2p-canon", 2, 6, RulesetSpec::canonical()),
        ("crn-2p-card-only", 2, 6, card_only_rs),
        ("crn-3p-canon", 3, 5, RulesetSpec::canonical()),
    ];

    for (label, players, target, rs) in cases {
        let sync_agents = vec![SeatAgent::AlphaZero { net: &net, cfg }; players];
        let async_agents = vec![AsyncSeatAgent::AlphaZero(cfg); players];
        let games = 2usize;

        let sync_res =
            run_arena_match(label, &sync_agents, target, &rs, None, games).expect("sync arena");

        let mock_eval = YieldingCpuEvaluator::new(&net);
        let mock_ref = &mock_eval;
        let mut async_acc = ArenaMatchAccumulator::new(players);
        for g in 0..games {
            let st = block_on_yielding(play_single_arena_game_async(
                label,
                &async_agents,
                &mock_ref,
                target,
                &rs,
                None,
                g,
            ))
            .expect("async arena");
            async_acc.push(&st);
        }
        let async_res = async_acc.finalize();

        assert!(
            mock_eval
                .eval_calls
                .load(std::sync::atomic::Ordering::Relaxed)
                > 0,
            "{label}: mock ArenaModelEvaluator must be exercised"
        );
        assert_results_close(&sync_res, &async_res, 1e-6);
    }
}
