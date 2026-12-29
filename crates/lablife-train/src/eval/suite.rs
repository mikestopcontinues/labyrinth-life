use super::types::{
    ANCHOR_EASY_ELO, ANCHOR_HARD_ELO, ANCHOR_MED_ELO, AsyncSeatAgent,
    multiplayer_win_rate_to_elo_delta, win_rate_to_elo_delta,
};
use crate::gpu_eval::{GpuEvalServer, LocalBankEval};
use anyhow::{Result, anyhow};
use lablife_ai::fast_net::FastNet;
use lablife_ai::heuristic::{AiDifficulty, choose_ai_action};
use lablife_ai::mcts::{MctsConfig, MctsSession, run_mcts_with_session_async};
use lablife_core::hash_seed;
use lablife_rules::engine::{apply_action_mut, create_game, get_acting_player_index};
use lablife_rules::types::{
    CommandMode, DeckExhaustionMode, DevianceMode, FreshHexMode, GamePhase, GoalSwapMode,
    HazardMoveMode, KnowHowMode, LuckMode, PlaymatRimMode, RulesetConfig, SanctuaryMode,
    TurnOrderMode, VoidBehavior,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoundEvalReport {
    pub canon_2p_vs_easy: f32,
    pub canon_2p_vs_med: f32,
    pub canon_2p_vs_hard: f32,
    pub canon_4p_vs_med: f32,
    pub canon_4p_vs_hard: f32,
    #[serde(default)]
    pub canon_5p_vs_hard: f32,
    pub vs_prev_best_2p: Option<f32>,
    pub ood_sub_a_2p_vs_hard: f32,
    pub ood_sub_b_2p_vs_hard: f32,
    pub ood_playmat_3p_vs_hard: f32,
    pub ood_sd_4p_vs_med: f32,
    pub ood_skyscraper_3p_vs_med: f32,
    #[serde(default)]
    pub ood_choice_adj_2p_vs_hard: f32,
    #[serde(default)]
    pub ood_avatar_3p_vs_hard: f32,
    /// Anchored Elo (`Stage-1 Medium = 1500`, `Hard ≈ 1680`) on Canonical Flat-7 suite.
    pub canon_elo: f32,
    /// Anchored Elo across the held-out OOD Robustness suite (power subsets + rule variants).
    pub ood_elo: f32,
    /// Weighted combined Elo (55% Canonical + 45% OOD) used for best-checkpoint gating & plateau detection.
    pub combined_elo: f32,
}

struct EvalSuiteJob {
    match_id: usize,
    label: &'static str,
    agents: Vec<AsyncSeatAgent>,
    target: i16,
    ruleset: RulesetConfig,
    game_idx: usize,
}

type EvalMatchDef = (
    usize,
    &'static str,
    Vec<AsyncSeatAgent>,
    i16,
    RulesetConfig,
    usize,
);

pub fn evaluate_round_suite(
    net: &FastNet,
    prev_best: Option<&FastNet>,
    sims: usize,
    games_per_match: usize,
) -> Result<RoundEvalReport> {
    let az_cfg = MctsConfig {
        simulations: sims,
        determinizations: 1,
        c_puct: 1.45,
        fpu_reduction: 0.24,
        dirichlet_alpha: 0.35,
        dirichlet_eps: 0.0,
        temperature: 0.0,
        use_gumbel: true,
        gumbel_top_k: 16,
        gumbel_noise: false,
        prune_policy_target: false,
        record_features: false,
        fast_argmax_clinch: true,
    };
    let az = AsyncSeatAgent::AlphaZeroModel(az_cfg, 0);
    let pb_agent = AsyncSeatAgent::AlphaZeroModel(az_cfg, 1);
    let easy = AsyncSeatAgent::Heuristic(AiDifficulty::Easy);
    let med = AsyncSeatAgent::Heuristic(AiDifficulty::Medium);
    let hard = AsyncSeatAgent::Heuristic(AiDifficulty::Hard);

    let canon = RulesetConfig::canonical();
    // Stratified v11 Broad Anchor Suite covering ALL 5 player counts (2P..6P), Open + PM9 + PM18,
    // and every previously starved active axis (pos3/5, self-or-perim, mismatch-only, move-first, no-reshuffle-sd)!
    let mut v11_open_ch = RulesetConfig::canonical();
    v11_open_ch.match_points = 3;
    v11_open_ch.mismatch_points = 0;
    v11_open_ch.dead_end_penalty = -1;
    v11_open_ch.void_points = -1;
    v11_open_ch.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    v11_open_ch.optional_power = true;
    v11_open_ch.void_behavior = VoidBehavior::OptionalSwap;
    v11_open_ch.goal_swap_mode = GoalSwapMode::Draw2Pick1;
    v11_open_ch.fresh_hex_mode = FreshHexMode::OncePerTurn;
    v11_open_ch.hazard_move_mode = HazardMoveMode::Ricochet;
    v11_open_ch.luck_mode = LuckMode::TopDeckPower;
    v11_open_ch.command_mode = CommandMode::HijackScore;
    v11_open_ch.command_steps = 3;

    let mut v11_pos_sanc = RulesetConfig::canonical();
    v11_pos_sanc.match_points = 3;
    v11_pos_sanc.mismatch_points = -1;
    v11_pos_sanc.dead_end_penalty = -1;
    v11_pos_sanc.void_points = 0;
    v11_pos_sanc.turn_order_mode = TurnOrderMode::PlayThenMove;
    v11_pos_sanc.optional_power = true;
    v11_pos_sanc.void_behavior = VoidBehavior::ReplaceGoal;
    v11_pos_sanc.hazard_move_mode = HazardMoveMode::StopOnHazard;
    v11_pos_sanc.luck_mode = LuckMode::Draw2Keep3;
    v11_pos_sanc.know_how_mode = KnowHowMode::Sanctuary;
    v11_pos_sanc.sanctuary_mode = SanctuaryMode::SelfOrPerimeter;
    v11_pos_sanc.command_mode = CommandMode::PositionalOnly;
    v11_pos_sanc.command_steps = 3;

    let mut v11_pm9_3p = RulesetConfig::canonical();
    v11_pm9_3p.match_points = 3;
    v11_pm9_3p.mismatch_points = 0;
    v11_pm9_3p.dead_end_penalty = -1;
    v11_pm9_3p.void_points = -1;
    v11_pm9_3p.infinite_playmat = true;
    v11_pm9_3p.board_radius_limit = Some(lablife_rules::hex::INFINITE_PLAYMAT_RADIUS);
    v11_pm9_3p.playmat_rim_mode = PlaymatRimMode::Half9Loops;
    v11_pm9_3p.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    v11_pm9_3p.optional_power = true;
    v11_pm9_3p.void_behavior = VoidBehavior::OptionalSwap;
    v11_pm9_3p.goal_swap_mode = GoalSwapMode::Crossroads3;
    v11_pm9_3p.fresh_hex_mode = FreshHexMode::ExcludeTurnStart;
    v11_pm9_3p.hazard_move_mode = HazardMoveMode::RicochetWallsStopVoid;
    v11_pm9_3p.deviance_mode = DevianceMode::Sanctuary;
    v11_pm9_3p.know_how_mode = KnowHowMode::RemoveOnly;
    v11_pm9_3p.sanctuary_mode = SanctuaryMode::PerimeterAndInhabitants;
    v11_pm9_3p.command_mode = CommandMode::PositionalOnly;
    v11_pm9_3p.command_steps = 5;
    v11_pm9_3p.luck_mode = LuckMode::Draw3Keep3;

    let mut v11_mm_mf_4p = RulesetConfig::canonical();
    v11_mm_mf_4p.match_points = 3;
    v11_mm_mf_4p.mismatch_points = -1;
    v11_mm_mf_4p.dead_end_penalty = 0;
    v11_mm_mf_4p.void_points = 0;
    v11_mm_mf_4p.turn_order_mode = TurnOrderMode::MoveThenPlay;
    v11_mm_mf_4p.void_behavior = VoidBehavior::ReplaceGoal;
    v11_mm_mf_4p.hazard_move_mode = HazardMoveMode::StopOnHazard;
    v11_mm_mf_4p.luck_mode = LuckMode::DiscardAndDraw;
    v11_mm_mf_4p.know_how_mode = KnowHowMode::RemoveAndDraw;
    v11_mm_mf_4p.command_mode = CommandMode::Canonical;
    v11_mm_mf_4p.command_steps = 3;
    v11_mm_mf_4p.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;

    let mut v11_pm18_3p = RulesetConfig::canonical();
    v11_pm18_3p.match_points = 3;
    v11_pm18_3p.mismatch_points = -1;
    v11_pm18_3p.dead_end_penalty = -1;
    v11_pm18_3p.void_points = -1;
    v11_pm18_3p.infinite_playmat = true;
    v11_pm18_3p.board_radius_limit = Some(lablife_rules::hex::INFINITE_PLAYMAT_RADIUS);
    v11_pm18_3p.playmat_rim_mode = PlaymatRimMode::Full18Loops;
    v11_pm18_3p.turn_order_mode = TurnOrderMode::PlayThenMove;
    v11_pm18_3p.void_behavior = VoidBehavior::OptionalSwap;
    v11_pm18_3p.hazard_move_mode = HazardMoveMode::Ricochet;
    v11_pm18_3p.know_how_mode = KnowHowMode::Sanctuary;
    v11_pm18_3p.sanctuary_mode = SanctuaryMode::PerimeterOnly;
    v11_pm18_3p.command_mode = CommandMode::Canonical;
    v11_pm18_3p.command_steps = 5;
    v11_pm18_3p.luck_mode = LuckMode::Draw2Keep3;

    let mut v11_all3_5p = RulesetConfig::canonical();
    v11_all3_5p.match_points = 3;
    v11_all3_5p.mismatch_points = -1;
    v11_all3_5p.dead_end_penalty = -1;
    v11_all3_5p.void_points = -1;
    v11_all3_5p.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    v11_all3_5p.optional_power = true;
    v11_all3_5p.void_behavior = VoidBehavior::OptionalSwap;
    v11_all3_5p.goal_swap_mode = GoalSwapMode::Draw2Pick1;
    v11_all3_5p.hazard_move_mode = HazardMoveMode::Ricochet;
    v11_all3_5p.know_how_mode = KnowHowMode::Sanctuary;
    v11_all3_5p.sanctuary_mode = SanctuaryMode::SelfAndPerimeter;
    v11_all3_5p.command_mode = CommandMode::PositionalOnly;
    v11_all3_5p.command_steps = 3;
    v11_all3_5p.luck_mode = LuckMode::Draw2Keep3;

    let mut v11_dev_6p = RulesetConfig::canonical();
    v11_dev_6p.match_points = 3;
    v11_dev_6p.mismatch_points = 0;
    v11_dev_6p.dead_end_penalty = -1;
    v11_dev_6p.void_points = -1;
    v11_dev_6p.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    v11_dev_6p.optional_power = true;
    v11_dev_6p.void_behavior = VoidBehavior::OptionalSwap;
    v11_dev_6p.goal_swap_mode = GoalSwapMode::Draw2Pick1;
    v11_dev_6p.deviance_mode = DevianceMode::Sanctuary;
    v11_dev_6p.know_how_mode = KnowHowMode::RemoveAndDraw;
    v11_dev_6p.sanctuary_mode = SanctuaryMode::SelfOnly;
    v11_dev_6p.command_mode = CommandMode::HijackScore;
    v11_dev_6p.command_steps = 3;
    v11_dev_6p.luck_mode = LuckMode::Draw3Keep3;
    v11_dev_6p.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;

    // Run ALL 13–14 round-eval matches concurrently in ONE Multi-Model Native Metal FP16 pass!
    let games_2p = games_per_match.max(2).div_ceil(2) * 2;
    let games_4p = games_per_match.div_ceil(4) * 4;
    let games_5p = games_per_match.max(15).div_ceil(5) * 5;
    let ood_games = (games_per_match * 3 / 4).max(12).div_ceil(12) * 12;
    let ood_games_5p = (games_per_match * 3 / 4).max(15).div_ceil(5) * 5;

    let match_defs: Vec<EvalMatchDef> = vec![
        (0, "eval-2e", vec![az, easy], 7, canon.clone(), games_2p),
        (1, "eval-2m", vec![az, med], 7, canon.clone(), games_2p),
        (2, "eval-2h", vec![az, hard], 7, canon.clone(), games_2p),
        (
            3,
            "eval-4m",
            vec![az, med, med, med],
            7,
            canon.clone(),
            games_4p,
        ),
        (
            4,
            "eval-4h",
            vec![az, hard, hard, hard],
            7,
            canon.clone(),
            games_4p,
        ),
        (
            5,
            "eval-5h",
            vec![az, hard, hard, hard, hard],
            7,
            canon,
            games_5p,
        ),
        (
            6,
            "v11-open-ch-2p",
            vec![az, hard],
            30,
            v11_open_ch.clone(),
            ood_games,
        ),
        (
            7,
            "v11-pos-sanc-2p",
            vec![az, hard],
            28,
            v11_pos_sanc,
            ood_games,
        ),
        (
            8,
            "v11-pm9-3p",
            vec![az, hard, hard],
            22,
            v11_pm9_3p,
            ood_games,
        ),
        (
            9,
            "v11-mm-mf-4p",
            vec![az, hard, hard, hard],
            18,
            v11_mm_mf_4p,
            ood_games,
        ),
        (
            10,
            "v11-pm18-3p",
            vec![az, hard, hard],
            22,
            v11_pm18_3p,
            ood_games,
        ),
        (
            11,
            "v11-all3-5p",
            vec![az, hard, hard, hard, hard],
            18,
            v11_all3_5p,
            ood_games_5p,
        ),
        (
            12,
            "v11-dev-6p",
            vec![az, hard, hard, hard, hard, hard],
            17,
            v11_dev_6p,
            ood_games,
        ),
    ];

    let mut jobs: Vec<EvalSuiteJob> = Vec::with_capacity(320);
    for (mid, label, agents, target, ruleset, cnt) in match_defs {
        for g in 0..cnt {
            jobs.push(EvalSuiteJob {
                match_id: mid,
                label,
                agents: agents.clone(),
                target,
                ruleset: ruleset.clone(),
                game_idx: g,
            });
        }
    }
    if prev_best.is_some() {
        for g in 0..games_2p {
            jobs.push(EvalSuiteJob {
                match_id: 13,
                label: "eval-prev",
                agents: vec![az, pb_agent],
                target: 30,
                ruleset: v11_open_ch.clone(),
                game_idx: g,
            });
        }
    }

    let mut model_refs = vec![net];
    if let Some(pb) = prev_best {
        model_refs.push(pb);
    }
    let gpu = GpuEvalServer::spawn_multi(&model_refs)?;
    let workers = 11usize.min(jobs.len().max(1));
    let fibers_per_bank = jobs.len().div_ceil(workers * 2).clamp(8, 64);

    let results_res: Vec<Result<(usize, f32)>> =
        gpu.run_jobs_batched(&jobs, workers, fibers_per_bank, |job, eval| {
            let match_id = job.match_id;
            let label = job.label;
            let agents = job.agents.clone();
            let target = job.target;
            let ruleset = job.ruleset.clone();
            let g = job.game_idx;
            async move {
                let win0 =
                    play_eval_suite_game_gpu(label, &agents, &eval, target, &ruleset, g).await?;
                Ok((match_id, win0))
            }
        })?;
    drop(gpu);
    let results: Vec<(usize, f32)> = results_res.into_iter().collect::<Result<_>>()?;

    let mut win_sums = [0.0f32; 14];
    let mut cnts = [0usize; 14];
    for (mid, w0) in results {
        win_sums[mid] += w0;
        cnts[mid] += 1;
    }
    let wr = |mid: usize| -> f32 { win_sums[mid] / (cnts[mid].max(1) as f32) };

    let vs_prev_best_2p = if prev_best.is_some() {
        Some(wr(13))
    } else {
        None
    };

    // Anchored Elo calculation
    let elo_2e = ANCHOR_EASY_ELO + win_rate_to_elo_delta(wr(0));
    let elo_2m = ANCHOR_MED_ELO + win_rate_to_elo_delta(wr(1));
    let elo_2h = ANCHOR_HARD_ELO + win_rate_to_elo_delta(wr(2));
    let elo_4m = ANCHOR_MED_ELO + multiplayer_win_rate_to_elo_delta(wr(3), 4);
    let elo_4h = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(wr(4), 4);
    let elo_5h = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(wr(5), 5);
    let canon_elo = 0.08 * elo_2e
        + 0.20 * elo_2m
        + 0.27 * elo_2h
        + 0.13 * elo_4m
        + 0.17 * elo_4h
        + 0.15 * elo_5h;

    let elo_suba = ANCHOR_HARD_ELO + win_rate_to_elo_delta(wr(6));
    let elo_subb = ANCHOR_HARD_ELO + win_rate_to_elo_delta(wr(7));
    let elo_pm = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(wr(8), 3);
    let elo_sd = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(wr(9), 4);
    let elo_sky = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(wr(10), 3);
    let elo_ca = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(wr(11), 5);
    let elo_av = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(wr(12), 6);
    let ood_elo = 0.15 * elo_suba
        + 0.15 * elo_subb
        + 0.14 * elo_pm
        + 0.14 * elo_sd
        + 0.14 * elo_sky
        + 0.14 * elo_ca
        + 0.14 * elo_av;

    let combined_elo = 0.15 * canon_elo + 0.85 * ood_elo;

    Ok(RoundEvalReport {
        canon_2p_vs_easy: wr(0),
        canon_2p_vs_med: wr(1),
        canon_2p_vs_hard: wr(2),
        canon_4p_vs_med: wr(3),
        canon_4p_vs_hard: wr(4),
        canon_5p_vs_hard: wr(5),
        vs_prev_best_2p,
        ood_sub_a_2p_vs_hard: wr(6),
        ood_sub_b_2p_vs_hard: wr(7),
        ood_playmat_3p_vs_hard: wr(8),
        ood_sd_4p_vs_med: wr(9),
        ood_skyscraper_3p_vs_med: wr(10),
        ood_choice_adj_2p_vs_hard: wr(11),
        ood_avatar_3p_vs_hard: wr(12),
        canon_elo,
        ood_elo,
        combined_elo,
    })
}

async fn play_eval_suite_game_gpu(
    label: &str,
    agents: &[AsyncSeatAgent],
    eval: &LocalBankEval,
    target_points: i16,
    ruleset: &RulesetConfig,
    g: usize,
) -> Result<f32> {
    let n = agents.len();
    let seed = format!("arena-{label}-{n}p-T{target_points}-{g}");
    let mut state = create_game(&seed, n, target_points, ruleset.clone(), None)
        .map_err(|e| anyhow!("create eval suite game `{seed}`: {e}"))?;
    let mut rng = hash_seed(&format!("play:{seed}:g{g}"));
    let rot = g % n;
    let mut sessions: Vec<MctsSession> = (0..state.players.len())
        .map(|_| MctsSession::new())
        .collect();
    let mut steps = 0usize;

    while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 3500 {
        let actor = get_acting_player_index(&state)
            .ok_or_else(|| anyhow!("missing acting player in active eval suite phase"))?
            as usize;
        let team = if state.is_twin_explorers {
            actor % 2
        } else {
            actor
        };
        let orig_agent_idx = (team + rot) % n;
        let action = match agents[orig_agent_idx] {
            AsyncSeatAgent::Heuristic(diff) => choose_ai_action(&state, diff, &mut rng),
            AsyncSeatAgent::AlphaZero(cfg) => {
                run_mcts_with_session_async(
                    &state,
                    eval,
                    &cfg,
                    &mut rng,
                    Some(&mut sessions[actor]),
                )
                .await
                .chosen_action
            }
            AsyncSeatAgent::AlphaZeroModel(cfg, model_id) => {
                let m_eval = eval.with_model(model_id);
                run_mcts_with_session_async(
                    &state,
                    &m_eval,
                    &cfg,
                    &mut rng,
                    Some(&mut sessions[actor]),
                )
                .await
                .chosen_action
            }
        };
        let prev_meta = lablife_ai::mcts::SessionPrevMeta::capture(&state);
        apply_action_mut(&mut state, action)
            .map_err(|e| anyhow!("eval suite arena action illegal: {e}"))?;
        sessions[actor].advance_after_action_meta(prev_meta, action, &state);
        for (si, sess) in sessions.iter_mut().enumerate() {
            if si != actor {
                sess.clear();
            }
        }
        steps += 1;
    }

    let outcome = lablife_ai::mcts::terminal_outcome(&state).unwrap_or_else(|| {
        let best = state.players.iter().map(|p| p.score).max().unwrap_or(0);
        let leaders: Vec<usize> = state
            .players
            .iter()
            .enumerate()
            .filter(|(_, p)| p.score == best)
            .map(|(i, _)| i)
            .collect();
        let mut vals = [0.0f32; lablife_ai::encoder::MAX_PLAYERS];
        let share = 1.0 / (leaders.len().max(1) as f32);
        for i in leaders {
            vals[i] = share;
        }
        vals
    });
    // Seat for original agent 0 under `orig_agent_idx = (seat + rot) % n` is `(n - rot) % n`
    let seat0 = (n - rot) % n;
    Ok(if state.is_twin_explorers {
        outcome[seat0] + outcome[seat0 ^ 2]
    } else {
        outcome[seat0]
    })
}
