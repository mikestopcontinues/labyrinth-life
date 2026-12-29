use super::spec::{
    GameSpec, SelfPlayConfig, SelfPlayStats, TrainingSample, build_subset_deck,
    sample_generalist_game_spec,
};
use crate::gpu_eval::{GpuEvalServer, LocalBankEval};
use anyhow::{Result, anyhow};
use lablife_ai::encoder::{
    ACTION_DIM, MAX_CANDIDATE_ACTIONS, MAX_PLAYERS, STATE_DIM, encode_state_and_actions_legal,
    get_candidate_actions,
};
use lablife_ai::fast_net::FastNet;
use lablife_ai::heuristic::{AiDifficulty, choose_ai_action};
use lablife_ai::mcts::{
    MctsConfig, MctsSession, SearchStrategy, abs_to_ego, run_mcts_with_session_async,
    terminal_outcome,
};
use lablife_core::{hash_seed, next_rng};
use lablife_rules::engine::{apply_action_mut, create_game, get_acting_player_index};
use lablife_rules::types::{ConnectivityMode, GamePhase, GameState, PlayerId};
use rayon::prelude::*;
use std::sync::Arc;

pub(super) fn compute_margin_targets(state: &GameState) -> [f32; MAX_PLAYERS] {
    let target = (state.effective_target_points().max(1)) as f32;
    let eff: Vec<i16> = (0..state.players.len())
        .map(|i| lablife_rules::engine::effective_team_score(state, i as u8))
        .collect();
    let best = eff.iter().copied().max().unwrap_or(0);
    let mut margins = [0.0f32; MAX_PLAYERS];
    for (i, &sc) in eff.iter().enumerate() {
        margins[i] = ((sc - best) as f32 / target).clamp(-1.5, 0.5);
    }
    margins
}

/// Computes normalized finishing rank in `[0.0, 1.0]` (`1.0` = 1st, `0.0` = last, ties averaged).
/// Gives dense multiplayer gradient signal in 3P..6P games (and team-aligned ranks in Twin Explorers)!
pub(super) fn compute_rank_targets(
    state: &GameState,
    abs_outcome: &[f32; MAX_PLAYERS],
) -> [f32; MAX_PLAYERS] {
    let n = state.players.len();
    let mut ranks = [0.0f32; MAX_PLAYERS];
    if n <= 1 {
        return ranks;
    }
    let eff: Vec<i16> = (0..n)
        .map(|i| lablife_rules::engine::effective_team_score(state, i as u8))
        .collect();
    let denom = (n - 1) as f32;
    for i in 0..n {
        let mut better = 0.0f32;
        let mut tied = 0.0f32;
        for j in 0..n {
            if i == j {
                continue;
            }
            let wi = abs_outcome[i];
            let wj = abs_outcome[j];
            if (wi - wj).abs() > 1e-4 {
                if wi > wj {
                    better += 1.0;
                }
            } else if eff[i] > eff[j] {
                better += 1.0;
            } else if eff[i] == eff[j] {
                tied += 1.0;
            }
        }
        ranks[i] = ((better + 0.5 * tied) / denom).clamp(0.0, 1.0);
    }
    ranks
}

type SelfPlayGameOutput = (Vec<TrainingSample>, usize, bool, u32, bool);

/// Runs a full parallel batch of generalist self-play games on the Multi-Model Native Metal FP16
/// GPU eval server! BOTH pure self-play AND league-opponent games execute 100% asynchronously on
/// Metal GPU in ONE unified 11-worker wave (zero CPU `FastNet` bottleneck!), then shuts down the
/// GPU eval server cleanly before Burn backprop begins.
pub fn run_self_play_batch(
    net: &FastNet,
    league: &[FastNet],
    round: usize,
    cfg: &SelfPlayConfig,
) -> Result<SelfPlayStats> {
    let mut specs: Vec<(usize, GameSpec)> = (0..cfg.games_per_round)
        .map(|g| {
            (
                g,
                sample_generalist_game_spec(round, g, cfg.canonical_prob, cfg.rule_variant_prob),
            )
        })
        .collect();
    // Schedule heaviest 5P/6P + high-target games first so short 2P games pack the tail evenly!
    specs.sort_by(|a, b| {
        let cm = |c: ConnectivityMode| match c {
            ConnectivityMode::SingleComponent => 4,
            ConnectivityMode::AllCards => 2,
            ConnectivityMode::TouchedOnly => 1,
        };
        let sa = cm(a.1.ruleset.connectivity_mode)
            * (a.1.player_count as i32)
            * (a.1.target_points as i32);
        let sb = cm(b.1.ruleset.connectivity_mode)
            * (b.1.player_count as i32)
            * (b.1.target_points as i32);
        sb.cmp(&sa)
    });

    let done_cnt = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let total_games = specs.len();
    let num_league = league.len();
    let mut model_refs: Vec<&FastNet> = Vec::with_capacity(1 + num_league);
    model_refs.push(net);
    for lnet in league {
        model_refs.push(lnet);
    }
    let gpu = GpuEvalServer::spawn_multi(&model_refs)?;
    let t_run = std::time::Instant::now();

    // Saturate Apple Silicon Metal FP16 in ONE unified wave across 11 CPU workers!
    let workers = 11usize.min(total_games.max(1));
    let fibers_per_bank = total_games.div_ceil(workers).clamp(16, 128);
    let per_game_results: Vec<Result<SelfPlayGameOutput>> =
        gpu.run_jobs_batched(&specs, workers, fibers_per_bank, |(g_idx, spec), eval| {
            let g_idx = *g_idx;
            let spec = spec.clone();
            let dc = Arc::clone(&done_cnt);
            async move {
                let res =
                    play_one_self_play_game_gpu(num_league, round, g_idx, &spec, cfg, &eval).await;
                let d = dc.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                if total_games >= 60
                    && (d.is_multiple_of((total_games / 4).max(1)) || d == total_games)
                {
                    println!("    [self-play R{round:02}] {d}/{total_games} games done");
                }
                res
            }
        })?;
    let per_game: Vec<SelfPlayGameOutput> = per_game_results.into_iter().collect::<Result<_>>()?;

    let st = gpu.stats();
    let wall_s = t_run.elapsed().as_secs_f64().max(1e-6);
    let avg_b = (st.total_leaves as f64) / (st.total_dispatches.max(1) as f64);
    let gpu_pct = 100.0 * (st.total_gpu_us as f64 / 1e6) / wall_s;
    println!(
        "    [self-play GPU R{:02}] {} leaves in {:.1}s ({:.0} evals/s, avg B={:.1}, GPU {:.1}%, {} models)",
        round,
        st.total_leaves,
        wall_s,
        (st.total_leaves as f64) / wall_s,
        avg_b,
        gpu_pct,
        1 + num_league
    );
    drop(gpu);

    let mut all_samples = Vec::new();
    let mut full_policy_samples = 0usize;
    let mut completed = 0usize;
    let mut turn_sum = 0u64;
    let mut sd_count = 0usize;

    for (samples, full_n, finished, turns, had_sd) in per_game {
        all_samples.extend(samples);
        full_policy_samples += full_n;
        if finished {
            completed += 1;
            turn_sum += turns as u64;
            if had_sd {
                sd_count += 1;
            }
        }
    }

    let discarded = cfg.games_per_round.saturating_sub(completed);
    if discarded > 0 {
        println!(
            "    [self-play R{:02}] WARNING: {discarded}/{} games hit max_steps={} and were discarded",
            round, cfg.games_per_round, cfg.max_steps_per_game
        );
    }

    let denom = completed.max(1) as f32;
    Ok(SelfPlayStats {
        games: cfg.games_per_round,
        completed,
        samples: all_samples,
        full_policy_samples,
        avg_turns: (turn_sum as f32) / denom,
        sd_rate: (sd_count as f32) / denom,
    })
}

async fn play_one_self_play_game_gpu(
    num_league: usize,
    round: usize,
    game_idx: usize,
    spec: &GameSpec,
    cfg: &SelfPlayConfig,
    gpu_eval: &LocalBankEval,
) -> Result<(Vec<TrainingSample>, usize, bool, u32, bool)> {
    struct PendingRec {
        state_feat: [f32; STATE_DIM],
        action_feats: Vec<[f32; ACTION_DIM]>,
        visit_policy: Vec<f32>,
        root_value: [f32; MAX_PLAYERS],
        policy_weight: f32,
        actor: PlayerId,
        turn: u32,
        is_move_or_market: bool,
    }
    const MAX_SAMPLES_PER_GAME: usize = 64;
    const MAX_MOVE_MARKET_PER_GAME: usize = 20;
    const MAX_FULL_PER_GAME: usize = 44;

    let prebuilt = spec
        .power_subset
        .as_ref()
        .map(|sub| build_subset_deck(&spec.seed, sub))
        .transpose()?;
    let mut state = create_game(
        &spec.seed,
        spec.player_count,
        spec.target_points,
        spec.ruleset.clone(),
        prebuilt,
    )
    .map_err(|e| anyhow!("create self-play game `{}`: {e}", spec.seed))?;
    let mut rng_state = hash_seed(&format!("mcts:r{round}:g{game_idx}:{}", spec.seed));

    // Decide whether this is a League game (model 0 vs historical checkpoint model 1..=num_league)
    let (ns_l, r_league) = next_rng(rng_state);
    rng_state = ns_l;
    let use_league = num_league > 0 && r_league < cfg.league_prob;
    let seat_count = state.players.len();
    let eff_temp_drop = (2u32.saturating_mul(seat_count as u32)).clamp(6, 10);
    let (opp_eval, current_seat) = if use_league {
        let (ns1, r1) = next_rng(rng_state);
        let (ns2, r2) = next_rng(ns1);
        rng_state = ns2;
        let opp_idx = (r1 * (num_league as f64)).floor() as usize;
        let seat = (r2 * (seat_count as f64)).floor() as u8;
        let opp_model_id = 1 + opp_idx.min(num_league - 1);
        (Some(gpu_eval.with_model(opp_model_id)), seat)
    } else {
        (None, 0)
    };

    let mut trajectory: Vec<PendingRec> = Vec::with_capacity(128);
    let mut full_policy_count = 0usize;
    let mut steps = 0usize;
    let mut session = MctsSession::new();

    while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < cfg.max_steps_per_game {
        let actor = get_acting_player_index(&state)
            .ok_or_else(|| anyhow!("missing acting player in active self-play phase"))?;
        let is_current_actor =
            opp_eval.is_none() || lablife_rules::engine::is_teammate(&state, actor, current_seat);

        // KataGo Playout Cap Randomization:
        // Only record policy targets on full-search moves from the current model!
        let (ns_cap, r_cap) = next_rng(rng_state);
        rng_state = ns_cap;
        let is_full_search = is_current_actor && r_cap < cfg.full_prob;

        let temperature = if state.turn < eff_temp_drop {
            1.0
        } else {
            0.10
        };
        let simulations = if is_full_search {
            cfg.full_sims
        } else {
            cfg.fast_sims
        };
        let strategy = if cfg.use_gumbel {
            SearchStrategy::Gumbel {
                simulations,
                determinizations: 1,
                top_k: if is_full_search { cfg.gumbel_top_k } else { 8 },
                c_puct: 1.45,
                fpu_reduction: 0.24,
                temperature,
                gumbel_noise: true,
                fast_argmax_clinch: false,
            }
        } else {
            SearchStrategy::Puct {
                simulations,
                determinizations: 1,
                c_puct: 1.45,
                fpu_reduction: 0.24,
                dirichlet_alpha: 0.35,
                dirichlet_eps: if is_full_search { 0.25 } else { 0.0 },
                temperature,
                prune_policy_target: is_full_search,
            }
        };
        let mcts_cfg = MctsConfig::from_strategy(strategy, is_current_actor);
        let active_eval = if let Some(ref opp) = opp_eval
            && !is_current_actor
        {
            opp
        } else {
            gpu_eval
        };
        let sr = run_mcts_with_session_async(
            &state,
            active_eval,
            &mcts_cfg,
            &mut rng_state,
            Some(&mut session),
        )
        .await;

        if sr.action_feats.len() >= 2 && is_current_actor {
            let pw = if is_full_search {
                full_policy_count += 1;
                1.0
            } else {
                0.0
            };
            trajectory.push(PendingRec {
                state_feat: sr.state_feat,
                action_feats: sr.action_feats,
                visit_policy: sr.visit_policy,
                root_value: sr.root_value,
                policy_weight: pw,
                actor: sr.root_actor,
                turn: state.turn,
                is_move_or_market: matches!(
                    state.phase,
                    GamePhase::Move(_) | GamePhase::DraftMarket { .. }
                ),
            });
        }

        let prev_meta = lablife_ai::mcts::SessionPrevMeta::capture(&state);
        apply_action_mut(&mut state, sr.chosen_action)
            .map_err(|e| anyhow!("self-play MCTS action illegal: {e}"))?;
        session.advance_after_action_meta(prev_meta, sr.chosen_action, &state);
        steps += 1;
    }

    let n = state.players.len();
    let final_turn = state.turn;
    let abs_margins = compute_margin_targets(&state);
    let Some(abs_outcome) = terminal_outcome(&state) else {
        // Drop unfinished/stalled trajectories rather than polluting replay.bin with fake tie labels!
        return Ok((
            Vec::new(),
            0,
            false,
            final_turn,
            state.telemetry.sudden_death_triggered,
        ));
    };
    let finished = true;
    let abs_ranks = compute_rank_targets(&state, &abs_outcome);

    // Stratified subsample of at most 64 states per finished game: cap `Move`/`DraftMarket`
    // steps at <= 20 so `PlayCard`/`ChoosePower`/`ResolvePower` always retain >= 44 slots
    // even under `MidStridePlay`, while preserving up to 44 full-policy targets!
    let selected_recs: Vec<PendingRec> = if trajectory.len() <= MAX_SAMPLES_PER_GAME {
        trajectory
    } else {
        let take_spaced = |mut v: Vec<PendingRec>, cap: usize| -> Vec<PendingRec> {
            if v.len() <= cap {
                return v;
            }
            if cap == 0 {
                return Vec::new();
            }
            let len = v.len();
            let mut keep = vec![false; len];
            for k in 0..cap {
                let idx = (k * len) / cap;
                keep[idx] = true;
            }
            let mut out = Vec::with_capacity(cap);
            for (i, item) in v.drain(..).enumerate() {
                if keep[i] {
                    out.push(item);
                }
            }
            out
        };
        let mut core_full = Vec::new();
        let mut core_fast = Vec::new();
        let mut mm_full = Vec::new();
        let mut mm_fast = Vec::new();
        for rec in trajectory {
            match (rec.is_move_or_market, rec.policy_weight > 0.5) {
                (false, true) => core_full.push(rec),
                (false, false) => core_fast.push(rec),
                (true, true) => mm_full.push(rec),
                (true, false) => mm_fast.push(rec),
            }
        }
        let mm_kept_full = take_spaced(mm_full, MAX_MOVE_MARKET_PER_GAME.min(14));
        let mm_rem = MAX_MOVE_MARKET_PER_GAME.saturating_sub(mm_kept_full.len());
        let mm_kept_fast = take_spaced(mm_fast, mm_rem);
        let mm_total = mm_kept_full.len() + mm_kept_fast.len();
        let core_budget = MAX_SAMPLES_PER_GAME.saturating_sub(mm_total);
        let core_full_cap = MAX_FULL_PER_GAME
            .saturating_sub(mm_kept_full.len())
            .min(core_budget);
        let core_kept_full = take_spaced(core_full, core_full_cap);
        let core_fast_cap = core_budget.saturating_sub(core_kept_full.len());
        let core_kept_fast = take_spaced(core_fast, core_fast_cap);
        let mut combined = Vec::with_capacity(MAX_SAMPLES_PER_GAME);
        combined.extend(core_kept_full);
        combined.extend(core_kept_fast);
        combined.extend(mm_kept_full);
        combined.extend(mm_kept_fast);
        combined
    };

    let mut kept_full_policy = 0usize;
    let samples: Vec<TrainingSample> = selected_recs
        .into_iter()
        .map(|rec| {
            let z_ego = abs_to_ego(&abs_outcome, rec.actor, n);
            let mut blended = [0.0f32; MAX_PLAYERS];
            let unif = 1.0 / (n as f32);
            // Stronger MCTS Q-bootstrapping + 0.04 smoothing prevents early/mid-game 0-0 overfitting
            let (q_mix, smooth) = if rec.policy_weight > 0.5 {
                kept_full_policy += 1;
                (0.35f32, 0.04f32)
            } else {
                (0.20f32, 0.04f32)
            };
            for p in 0..n {
                let v = (1.0 - q_mix) * z_ego[p] + q_mix * rec.root_value[p];
                blended[p] = (1.0 - smooth) * v + smooth * unif;
            }
            TrainingSample {
                state_feat: rec.state_feat,
                action_feats: rec.action_feats,
                visit_policy: rec.visit_policy,
                policy_weight: rec.policy_weight,
                ego_value_target: blended,
                ego_rank_target: abs_to_ego(&abs_ranks, rec.actor, n),
                ego_margin_target: abs_to_ego(&abs_margins, rec.actor, n),
                rem_turns_target: ((final_turn.saturating_sub(rec.turn) as f32) / 80.0)
                    .clamp(0.0, 2.0),
                player_count: n,
            }
        })
        .collect();

    let _ = full_policy_count;
    Ok((
        samples,
        kept_full_policy,
        finished,
        final_turn,
        state.telemetry.sudden_death_triggered,
    ))
}

/// Optional supervised warm-start batch (off by default — `--warmstart-games 0` for pure emergent RL).
pub fn run_expert_warmstart_batch(
    games: usize,
    canonical_prob: f64,
    rule_variant_prob: f64,
) -> Result<SelfPlayStats> {
    let specs: Vec<GameSpec> = (0..games)
        .map(|g| sample_generalist_game_spec(999_000, g, canonical_prob, rule_variant_prob))
        .collect();

    let per_game: Vec<(Vec<TrainingSample>, bool, u32, bool)> = specs
        .into_par_iter()
        .map(|spec| play_one_expert_game(&spec))
        .collect::<Result<_>>()?;

    let mut all_samples = Vec::new();
    let mut completed = 0usize;
    let mut turn_sum = 0u64;
    let mut sd_count = 0usize;

    for (samples, finished, turns, had_sd) in per_game {
        all_samples.extend(samples);
        if finished {
            completed += 1;
            turn_sum += turns as u64;
            if had_sd {
                sd_count += 1;
            }
        }
    }

    let full_policy_samples = all_samples.len();
    let denom = completed.max(1) as f32;
    Ok(SelfPlayStats {
        games,
        completed,
        samples: all_samples,
        full_policy_samples,
        avg_turns: (turn_sum as f32) / denom,
        sd_rate: (sd_count as f32) / denom,
    })
}

fn play_one_expert_game(spec: &GameSpec) -> Result<(Vec<TrainingSample>, bool, u32, bool)> {
    struct PendingRec {
        state_feat: [f32; STATE_DIM],
        action_feats: Vec<[f32; ACTION_DIM]>,
        visit_policy: Vec<f32>,
        actor: PlayerId,
        turn: u32,
    }

    let prebuilt = spec
        .power_subset
        .as_ref()
        .map(|sub| build_subset_deck(&spec.seed, sub))
        .transpose()?;
    let mut state = create_game(
        &spec.seed,
        spec.player_count,
        spec.target_points,
        spec.ruleset.clone(),
        prebuilt,
    )
    .map_err(|e| anyhow!("create warmstart game `{}`: {e}", spec.seed))?;
    let mut rng_state = hash_seed(&format!("sl:{}", spec.seed));

    let mut trajectory: Vec<PendingRec> = Vec::with_capacity(128);
    let mut steps = 0usize;

    while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 2000 {
        let actor = get_acting_player_index(&state)
            .ok_or_else(|| anyhow!("missing acting player in active warmstart phase"))?;
        let mut cand = get_candidate_actions(&state, &mut rng_state);
        let chosen = if cand.len() == 1 {
            cand[0]
        } else {
            let expert = choose_ai_action(&state, AiDifficulty::Hard, &mut rng_state);
            let idx = if let Some(pos) = cand.iter().position(|&a| a == expert) {
                pos
            } else if cand.len() >= MAX_CANDIDATE_ACTIONS {
                cand[MAX_CANDIDATE_ACTIONS - 1] = expert;
                MAX_CANDIDATE_ACTIONS - 1
            } else {
                cand.push(expert);
                cand.len() - 1
            };
            let k = cand.len();
            let smooth = 0.06f32;
            let other_p = smooth / ((k - 1).max(1) as f32);
            let mut pol = vec![other_p; k];
            pol[idx] = 1.0 - smooth;

            let (state_feat, action_feats) = encode_state_and_actions_legal(&state, &cand);
            trajectory.push(PendingRec {
                state_feat,
                action_feats,
                visit_policy: pol,
                actor,
                turn: state.turn,
            });
            expert
        };

        apply_action_mut(&mut state, chosen)
            .map_err(|e| anyhow!("warmstart expert action illegal: {e}"))?;
        steps += 1;
    }

    let n = state.players.len();
    let final_turn = state.turn;
    let abs_margins = compute_margin_targets(&state);
    let (finished, abs_outcome) = if let Some(tv) = terminal_outcome(&state) {
        (true, tv)
    } else {
        let best = state.players.iter().map(|p| p.score).max().unwrap_or(0);
        let leaders: Vec<usize> = state
            .players
            .iter()
            .enumerate()
            .filter(|(_, p)| p.score == best)
            .map(|(i, _)| i)
            .collect();
        let mut vals = [0.0f32; MAX_PLAYERS];
        let share = 1.0 / (leaders.len().max(1) as f32);
        for i in leaders {
            vals[i] = share;
        }
        (false, vals)
    };

    let abs_ranks = compute_rank_targets(&state, &abs_outcome);

    let samples: Vec<TrainingSample> = trajectory
        .into_iter()
        .map(|rec| TrainingSample {
            state_feat: rec.state_feat,
            action_feats: rec.action_feats,
            visit_policy: rec.visit_policy,
            policy_weight: 1.0,
            ego_value_target: abs_to_ego(&abs_outcome, rec.actor, n),
            ego_rank_target: abs_to_ego(&abs_ranks, rec.actor, n),
            ego_margin_target: abs_to_ego(&abs_margins, rec.actor, n),
            rem_turns_target: ((final_turn.saturating_sub(rec.turn) as f32) / 80.0).clamp(0.0, 2.0),
            player_count: n,
        })
        .collect();

    Ok((
        samples,
        finished,
        final_turn,
        state.telemetry.sudden_death_triggered,
    ))
}
