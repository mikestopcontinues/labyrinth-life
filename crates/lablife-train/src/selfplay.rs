use crate::gpu_eval::GpuEvalServer;
use crate::model::FastNet;
#[cfg(test)]
use lablife_ai::encoder::encode_state;
use lablife_ai::encoder::{
    ACTION_DIM, MAX_CANDIDATE_ACTIONS, MAX_PLAYERS, STATE_DIM, encode_state_and_actions_legal,
    get_candidate_actions,
};
use lablife_ai::fast_net::{f16_to_f32, f32_to_f16};
use lablife_ai::heuristic::{AiDifficulty, choose_ai_action};
use lablife_ai::mcts::{
    MctsConfig, MctsSession, abs_to_ego, run_mcts_with_session_async, terminal_outcome,
};
use lablife_core::{
    DeckGenerationConfig, DeckSpec, RoleCandidate, generate_deck, hash_seed, next_rng,
};
use lablife_rules::engine::{apply_action_mut, create_game, get_acting_player_index};
use lablife_rules::types::{
    CardDef, ConnectivityMode, DeadlockMode, DeckExhaustionMode, GamePhase, GameState,
    OverdriveMode, PlacementOverflowMode, PlayerId, Power, PowerChainMode, RulesetConfig,
    StealthScoring, TurnOrderMode, VoidOnEmptyDeck, resolve_deck_cards,
};
#[cfg(test)]
use lablife_rules::types::{
    ChaptersMode, CommandMode, CreativityMode, DevianceMode, FaithMode, FreshHexMode, GoalSwapMode,
    KnowHowMode, LuckMode, MarketMode, PlaymatRimMode, RulesetSpec, SanctuaryMode, SideHustleMode,
    TwoPlayerMode, VoidBehavior,
};
use rayon::prelude::*;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;

#[derive(Clone)]
pub struct TrainingSample {
    pub state_feat: [f32; STATE_DIM],
    pub action_feats: Vec<[f32; ACTION_DIM]>,
    pub visit_policy: Vec<f32>,
    /// `1.0` for full playout-cap MCTS moves, `0.0` for fast playout-cap moves (value/aux only).
    pub policy_weight: f32,
    pub ego_value_target: [f32; MAX_PLAYERS],
    pub ego_rank_target: [f32; MAX_PLAYERS],
    pub ego_margin_target: [f32; MAX_PLAYERS],
    pub rem_turns_target: f32,
    pub player_count: usize,
}

#[derive(Debug, Clone)]
pub struct SelfPlayConfig {
    pub games_per_round: usize,
    pub fast_sims: usize,
    pub full_sims: usize,
    pub full_prob: f64,
    pub max_steps_per_game: usize,
    pub temp_drop_turn: u32,
    pub canonical_prob: f64,
    pub rule_variant_prob: f64,
    pub league_prob: f64,
    pub use_gumbel: bool,
    pub gumbel_top_k: usize,
}

impl Default for SelfPlayConfig {
    fn default() -> Self {
        Self {
            games_per_round: 200,
            fast_sims: 24,
            full_sims: 200,
            full_prob: 0.35,
            max_steps_per_game: 2500,
            temp_drop_turn: 20,
            canonical_prob: 0.30,
            rule_variant_prob: 0.40,
            league_prob: 0.20,
            use_gumbel: true,
            gumbel_top_k: 16,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GameSpec {
    pub seed: String,
    pub player_count: usize,
    pub target_points: i16,
    pub ruleset: RulesetConfig,
    /// Optional explicit subset of powers (`None` = all 16 canonical powers).
    pub power_subset: Option<Vec<Power>>,
}

/// Builds a playable deck for any subset of canonical powers via `lablife-core`.
pub fn build_subset_deck(seed: &str, powers: &[Power]) -> Arc<[CardDef]> {
    let power_ids: Vec<String> = powers.iter().map(|p| p.id().to_string()).collect();
    let mut role_pool = Vec::with_capacity(power_ids.len() * (power_ids.len() - 1) / 2);
    for i in 0..power_ids.len() {
        for j in (i + 1)..power_ids.len() {
            role_pool.push(RoleCandidate {
                id: format!("sp-{i}-{j}"),
                powers: [power_ids[i].clone(), power_ids[j].clone()],
                name: format!("{}/{}", power_ids[i], power_ids[j]),
                canon: true,
            });
        }
    }
    let deck = generate_deck(&DeckSpec {
        seed: seed.to_string(),
        powers: power_ids,
        role_pool,
        config: DeckGenerationConfig::default(),
    })
    .expect("subset deck generation must succeed");
    resolve_deck_cards(&deck).expect("subset powers must resolve")
}

pub fn sample_generalist_game_spec(
    round: usize,
    game_idx: usize,
    _canonical_prob: f64,
    _rule_variant_prob: f64,
) -> GameSpec {
    crate::curriculum::sample_v12_game_spec(round, game_idx)
}

/// Canonical v7 target-point schedule `T(N)` shared by both self-play training and `v7_lab.rs`
/// so every evaluated cell has direct zero-parity-gap training support.
pub fn v7_target_points(
    player_count: usize,
    turn_order: TurnOrderMode,
    mismatch_points: i16,
    dead_end_penalty: i16,
    void_points: i16,
) -> i16 {
    let base: i16 = match player_count {
        2 => 14,
        3 => 13,
        4 => 12,
        5 => 11,
        _ => 9,
    };
    let turn_adj: i16 = match turn_order {
        TurnOrderMode::MoveThenPlay => -2,
        TurnOrderMode::PlayThenMove => 0,
        TurnOrderMode::ChoicePerTurn => 1,
    };
    let haz_adj: i16 = (if mismatch_points == 0 {
        2 // no mismatch tax (physical-only / dead-end-only base)
    } else if void_points < 0 {
        -1 // all-three (-1) or mismatch-void (-1 + 1 = 0)
    } else {
        0 // canonical (0) or mismatch-only (0 + 1 = +1)
    }) + i16::from(dead_end_penalty == 0);
    (base + turn_adj + haz_adj).clamp(7, 18)
}

#[allow(dead_code)]
fn _keep_v7_imports() {
    let _ = (
        OverdriveMode::None,
        DeckExhaustionMode::ReshuffleThenSuddenDeath,
        PlacementOverflowMode::ReplaceToDiscard,
        PowerChainMode::NoRepeatPower,
        StealthScoring::AllEntered,
        DeadlockMode::DrawTie,
        VoidOnEmptyDeck::KeepGoal,
        Power::Gusto,
    );
}

pub struct SelfPlayStats {
    pub games: usize,
    pub completed: usize,
    pub samples: Vec<TrainingSample>,
    pub full_policy_samples: usize,
    pub avg_turns: f32,
    pub sd_rate: f32,
}

fn compute_margin_targets(state: &GameState) -> [f32; MAX_PLAYERS] {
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
fn compute_rank_targets(state: &GameState, abs_outcome: &[f32; MAX_PLAYERS]) -> [f32; MAX_PLAYERS] {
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

/// Runs a full parallel batch of generalist self-play games on the Multi-Model Native Metal FP16
/// GPU eval server! BOTH pure self-play AND league-opponent games execute 100% asynchronously on
/// Metal GPU in ONE unified 11-worker wave (zero CPU `FastNet` bottleneck!), then shuts down the
/// GPU eval server cleanly before Burn backprop begins.
pub fn run_self_play_batch(
    net: &FastNet,
    league: &[FastNet],
    round: usize,
    cfg: &SelfPlayConfig,
) -> SelfPlayStats {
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
    let gpu = GpuEvalServer::spawn_multi(&model_refs);
    let t_run = std::time::Instant::now();

    // Saturate Apple Silicon Metal FP16 in ONE unified wave across 11 CPU workers!
    let workers = 11usize.min(total_games.max(1));
    let fibers_per_bank = total_games.div_ceil(workers).clamp(16, 128);
    let per_game: Vec<(Vec<TrainingSample>, usize, bool, u32, bool)> =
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
        });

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
    SelfPlayStats {
        games: cfg.games_per_round,
        completed,
        samples: all_samples,
        full_policy_samples,
        avg_turns: (turn_sum as f32) / denom,
        sd_rate: (sd_count as f32) / denom,
    }
}

async fn play_one_self_play_game_gpu(
    num_league: usize,
    round: usize,
    game_idx: usize,
    spec: &GameSpec,
    cfg: &SelfPlayConfig,
    gpu_eval: &crate::gpu_eval::LocalBankEval,
) -> (Vec<TrainingSample>, usize, bool, u32, bool) {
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
        .map(|sub| build_subset_deck(&spec.seed, sub));
    let mut state = create_game(
        &spec.seed,
        spec.player_count,
        spec.target_points,
        spec.ruleset.clone(),
        prebuilt,
    )
    .expect("valid self-play game config");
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
        let actor = get_acting_player_index(&state).expect("acting player in active phase");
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
        let mcts_cfg = MctsConfig {
            simulations: if is_full_search {
                cfg.full_sims
            } else {
                cfg.fast_sims
            },
            determinizations: 1,
            c_puct: 1.45,
            fpu_reduction: 0.24,
            dirichlet_alpha: 0.35,
            dirichlet_eps: if is_full_search && !cfg.use_gumbel {
                0.25
            } else {
                0.0
            },
            temperature,
            use_gumbel: cfg.use_gumbel,
            gumbel_top_k: if is_full_search { cfg.gumbel_top_k } else { 8 },
            gumbel_noise: true,
            prune_policy_target: is_full_search && !cfg.use_gumbel,
            record_features: is_current_actor,
            fast_argmax_clinch: false,
        };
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
        apply_action_mut(&mut state, sr.chosen_action).expect("MCTS action must be legal");
        session.advance_after_action_meta(prev_meta, sr.chosen_action, &state);
        steps += 1;
    }

    let n = state.players.len();
    let final_turn = state.turn;
    let abs_margins = compute_margin_targets(&state);
    let Some(abs_outcome) = terminal_outcome(&state) else {
        // Drop unfinished/stalled trajectories rather than polluting replay.bin with fake tie labels!
        return (
            Vec::new(),
            0,
            false,
            final_turn,
            state.telemetry.sudden_death_triggered,
        );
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
    (
        samples,
        kept_full_policy,
        finished,
        final_turn,
        state.telemetry.sudden_death_triggered,
    )
}

/// Optional supervised warm-start batch (off by default — `--warmstart-games 0` for pure emergent RL).
pub fn run_expert_warmstart_batch(
    games: usize,
    canonical_prob: f64,
    rule_variant_prob: f64,
) -> SelfPlayStats {
    let specs: Vec<GameSpec> = (0..games)
        .map(|g| sample_generalist_game_spec(999_000, g, canonical_prob, rule_variant_prob))
        .collect();

    let per_game: Vec<(Vec<TrainingSample>, bool, u32, bool)> = specs
        .into_par_iter()
        .map(|spec| play_one_expert_game(&spec))
        .collect();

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
    SelfPlayStats {
        games,
        completed,
        samples: all_samples,
        full_policy_samples,
        avg_turns: (turn_sum as f32) / denom,
        sd_rate: (sd_count as f32) / denom,
    }
}

fn play_one_expert_game(spec: &GameSpec) -> (Vec<TrainingSample>, bool, u32, bool) {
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
        .map(|sub| build_subset_deck(&spec.seed, sub));
    let mut state = create_game(
        &spec.seed,
        spec.player_count,
        spec.target_points,
        spec.ruleset.clone(),
        prebuilt,
    )
    .expect("valid self-play game config");
    let mut rng_state = hash_seed(&format!("sl:{}", spec.seed));

    let mut trajectory: Vec<PendingRec> = Vec::with_capacity(128);
    let mut steps = 0usize;

    while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 2000 {
        let actor = get_acting_player_index(&state).expect("acting player in active phase");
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

        apply_action_mut(&mut state, chosen).expect("expert action legal");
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

    (
        samples,
        finished,
        final_turn,
        state.telemetry.sudden_death_triggered,
    )
}

// --- Compact binary replay buffer persistence for resumable Round 0 -> Round N training ---

const REPLAY_MAGIC: &[u8; 4] = b"LRB4";
const REPLAY_HEADER_BYTES: u64 = 16;
const REPLAY_SAMPLE_FIXED_BYTES: u64 = (1 + 2 + 2 + (3 * MAX_PLAYERS + STATE_DIM) * 2 + 2) as u64;
const REPLAY_ACTION_BYTES: u64 = (2 + ACTION_DIM * 2) as u64;

static REPLAY_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Fast contiguous serialization for any slice of `TrainingSample`s (used by per-round sharded
/// replay persistence so saving a round writes only ~20k new samples in ~30ms instead of
/// rewriting 240k samples synchronously!).
pub fn save_replay_slice(samples: &[TrainingSample], path: &Path) -> std::io::Result<()> {
    let est_bytes = 16 + samples.len() * (STATE_DIM * 2 + 12 * ACTION_DIM * 2 + 64);
    let mut buf: Vec<u8> = Vec::with_capacity(est_bytes);
    buf.extend_from_slice(REPLAY_MAGIC);
    buf.extend_from_slice(&(STATE_DIM as u32).to_le_bytes());
    buf.extend_from_slice(&(ACTION_DIM as u32).to_le_bytes());
    buf.extend_from_slice(&(samples.len() as u32).to_le_bytes());

    let push_f16 = |b: &mut Vec<u8>, v: f32| {
        b.extend_from_slice(&f32_to_f16(v).to_le_bytes());
    };
    for s in samples {
        buf.push(s.player_count as u8);
        push_f16(&mut buf, s.policy_weight);
        push_f16(&mut buf, s.rem_turns_target);
        for &v in &s.ego_value_target {
            push_f16(&mut buf, v);
        }
        for &v in &s.ego_rank_target {
            push_f16(&mut buf, v);
        }
        for &v in &s.ego_margin_target {
            push_f16(&mut buf, v);
        }
        for &v in &s.state_feat {
            push_f16(&mut buf, v);
        }
        let k = s.action_feats.len() as u16;
        buf.extend_from_slice(&k.to_le_bytes());
        for &p in &s.visit_policy {
            push_f16(&mut buf, p);
        }
        for af in &s.action_feats {
            for &v in af {
                push_f16(&mut buf, v);
            }
        }
    }
    let seq = REPLAY_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp_name = format!(
        ".{}.tmp.{}.{seq}",
        path.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("replay"),
        std::process::id(),
    );
    let tmp = path.parent().map_or_else(
        || std::path::PathBuf::from(&tmp_name),
        |p| p.join(&tmp_name),
    );
    if let Err(e) = std::fs::write(&tmp, &buf) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Loads per-round replay shards (`replay-r*.lrb`) with `round <= max_round` in ascending round
/// order up to `capacity`, skipping individual corrupt shards instead of dropping the whole buffer,
/// and falling back to legacy monolithic `replay.bin` when no shards exist.
pub fn load_replay_shards(
    dir: &Path,
    legacy_path: &Path,
    max_round: usize,
    capacity: usize,
) -> std::io::Result<VecDeque<TrainingSample>> {
    let mut shards: Vec<(usize, std::path::PathBuf)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if let Some(name) = p.file_name().and_then(|s| s.to_str())
                && let Some(rest) = name.strip_prefix("replay-r")
                && let Some(num_s) = rest.strip_suffix(".lrb")
                && let Ok(r) = num_s.parse::<usize>()
                && r <= max_round
            {
                shards.push((r, p));
            }
        }
    }
    if shards.is_empty() {
        if legacy_path.exists() {
            return load_replay_buffer(legacy_path, capacity);
        }
        return Ok(VecDeque::with_capacity(capacity));
    }
    shards.sort_by_key(|(r, _)| *r);
    let mut out = VecDeque::with_capacity(capacity);
    for (r, sp) in shards {
        match load_replay_buffer(&sp, capacity) {
            Ok(chunk) => {
                for s in chunk {
                    if out.len() >= capacity {
                        out.pop_front();
                    }
                    out.push_back(s);
                }
            }
            Err(e) => {
                eprintln!(
                    "Warning: skipping corrupt replay shard r{r:02} ({}): {e}",
                    sp.display()
                );
            }
        }
    }
    Ok(out)
}

pub fn save_replay_buffer(replay: &VecDeque<TrainingSample>, path: &Path) -> std::io::Result<()> {
    let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
    file.write_all(REPLAY_MAGIC)?;
    file.write_all(&(STATE_DIM as u32).to_le_bytes())?;
    file.write_all(&(ACTION_DIM as u32).to_le_bytes())?;
    file.write_all(&(replay.len() as u32).to_le_bytes())?;

    for s in replay {
        file.write_all(&(s.player_count as u8).to_le_bytes())?;
        file.write_all(&f32_to_f16(s.policy_weight).to_le_bytes())?;
        file.write_all(&f32_to_f16(s.rem_turns_target).to_le_bytes())?;
        for &v in &s.ego_value_target {
            file.write_all(&f32_to_f16(v).to_le_bytes())?;
        }
        for &v in &s.ego_rank_target {
            file.write_all(&f32_to_f16(v).to_le_bytes())?;
        }
        for &v in &s.ego_margin_target {
            file.write_all(&f32_to_f16(v).to_le_bytes())?;
        }
        for &v in &s.state_feat {
            file.write_all(&f32_to_f16(v).to_le_bytes())?;
        }
        let k = s.action_feats.len() as u16;
        file.write_all(&k.to_le_bytes())?;
        for &p in &s.visit_policy {
            file.write_all(&f32_to_f16(p).to_le_bytes())?;
        }
        for af in &s.action_feats {
            for &v in af {
                file.write_all(&f32_to_f16(v).to_le_bytes())?;
            }
        }
    }
    file.flush()
}

pub fn load_replay_buffer(
    path: &Path,
    capacity: usize,
) -> std::io::Result<VecDeque<TrainingSample>> {
    let raw_file = std::fs::File::open(path)?;
    let file_len = raw_file.metadata()?.len();
    let mut file = std::io::BufReader::new(raw_file);
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic)?;
    if &magic != REPLAY_MAGIC {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Invalid LRB4 replay buffer header",
        ));
    }
    let s_dim = read_u32_io(&mut file)? as usize;
    let a_dim = read_u32_io(&mut file)? as usize;
    if s_dim != STATE_DIM || a_dim != ACTION_DIM {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Replay buffer dimension mismatch",
        ));
    }
    let count = read_u32_io(&mut file)? as usize;
    let mut rem_bytes = file_len.saturating_sub(REPLAY_HEADER_BYTES);
    let max_possible_samples = (rem_bytes / REPLAY_SAMPLE_FIXED_BYTES) as usize;
    if count > max_possible_samples {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "Corrupt replay buffer header: count={count} exceeds max {max_possible_samples} samples for {file_len}-byte file"
            ),
        ));
    }
    let mut out = VecDeque::with_capacity(capacity.min(count));

    for _ in 0..count {
        rem_bytes = rem_bytes
            .checked_sub(REPLAY_SAMPLE_FIXED_BYTES)
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Truncated replay sample payload",
                )
            })?;
        let mut p_byte = [0u8; 1];
        file.read_exact(&mut p_byte)?;
        let player_count = p_byte[0] as usize;
        if !(1..=MAX_PLAYERS).contains(&player_count) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Corrupt replay sample: invalid player_count={player_count}"),
            ));
        }
        let policy_weight = read_f16_io(&mut file)?;
        let rem_turns_target = read_f16_io(&mut file)?;
        let mut ego_value_target = [0.0f32; MAX_PLAYERS];
        for v in &mut ego_value_target {
            *v = read_f16_io(&mut file)?;
        }
        let mut ego_rank_target = [0.0f32; MAX_PLAYERS];
        for v in &mut ego_rank_target {
            *v = read_f16_io(&mut file)?;
        }
        let mut ego_margin_target = [0.0f32; MAX_PLAYERS];
        for v in &mut ego_margin_target {
            *v = read_f16_io(&mut file)?;
        }
        let mut state_feat = [0.0f32; STATE_DIM];
        for v in &mut state_feat {
            *v = read_f16_io(&mut file)?;
        }
        let k = read_u16_io(&mut file)? as usize;
        if k > MAX_CANDIDATE_ACTIONS {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "Corrupt replay sample: action count k={k} exceeds MAX_CANDIDATE_ACTIONS={MAX_CANDIDATE_ACTIONS}"
                ),
            ));
        }
        let actions_bytes = (k as u64).saturating_mul(REPLAY_ACTION_BYTES);
        rem_bytes = rem_bytes.checked_sub(actions_bytes).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "Corrupt replay sample: action count k={k} requires {actions_bytes} bytes, only {rem_bytes} remain"
                ),
            )
        })?;
        let mut visit_policy = Vec::with_capacity(k);
        for _ in 0..k {
            visit_policy.push(read_f16_io(&mut file)?);
        }
        let mut action_feats = Vec::with_capacity(k);
        for _ in 0..k {
            let mut row = [0.0f32; ACTION_DIM];
            for v in &mut row {
                *v = read_f16_io(&mut file)?;
            }
            action_feats.push(row);
        }
        if out.len() >= capacity {
            out.pop_front();
        }
        out.push_back(TrainingSample {
            state_feat,
            action_feats,
            visit_policy,
            policy_weight,
            ego_value_target,
            ego_rank_target,
            ego_margin_target,
            rem_turns_target,
            player_count,
        });
    }
    Ok(out)
}

fn read_u16_io<R: Read>(r: &mut R) -> std::io::Result<u16> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b)?;
    Ok(u16::from_le_bytes(b))
}

fn read_u32_io<R: Read>(r: &mut R) -> std::io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_f16_io<R: Read>(r: &mut R) -> std::io::Result<f32> {
    Ok(f16_to_f32(read_u16_io(r)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v12_selfplay_manifold_is_balanced_across_all_active_axes_and_boards() {
        let mut board_open = 0usize;
        let mut board_pm18 = 0usize;
        let mut board_pm9 = 0usize;
        let mut incoherent_hits = 0usize;
        let mut market_open_hits = 0usize;
        let mut chapters_hits = 0usize;
        let mut luck_sanc_hits = 0usize;
        let mut side_hustle_hits = 0usize;
        let mut mid_stride_hits = 0usize;
        let mut last_lap_hits = 0usize;
        let mut twin_hits = 0usize;
        let mut creativity_mkt_hits = 0usize;
        let mut faith_fb_hits = 0usize;
        let mut open_t_min = [i16::MAX; 7];
        let mut open_t_max = [i16::MIN; 7];
        let mut pm9_t_min = [i16::MAX; 7];
        let mut pm9_t_max = [i16::MIN; 7];

        let mut dummy_deck = None;
        for g in 0..5000usize {
            let sp = sample_generalist_game_spec(0, g, 0.0, 1.0);
            let rs = &sp.ruleset;
            assert_eq!(rs.match_points, 3, "v12 must be 100% +3 match");
            assert!(
                RulesetSpec::try_from_config(rs).is_ok(),
                "every v12 curriculum ruleset must satisfy RulesetSpec invariants"
            );
            if !rs.infinite_playmat {
                board_open += 1;
            } else if rs.playmat_rim_mode == PlaymatRimMode::Full18Loops {
                board_pm18 += 1;
            } else if rs.playmat_rim_mode == PlaymatRimMode::Half9Loops {
                board_pm9 += 1;
            } else {
                panic!("unexpected rim mode {:?}", rs.playmat_rim_mode);
            }
            if rs.void_points == 0 && rs.void_behavior == VoidBehavior::OptionalSwap {
                incoherent_hits += 1;
            }
            if rs.market_mode != MarketMode::BlindDeck {
                market_open_hits += 1;
            }
            if rs.chapters_mode != ChaptersMode::Off {
                chapters_hits += 1;
            }
            if rs.luck_mode == LuckMode::Sanctuary {
                luck_sanc_hits += 1;
            }
            if rs.side_hustle_mode != SideHustleMode::Off {
                side_hustle_hits += 1;
            }
            if rs.mid_stride_play {
                mid_stride_hits += 1;
            }
            if rs.last_lap_finale {
                last_lap_hits += 1;
            }
            if sp.player_count == 2 && rs.two_player_mode != TwoPlayerMode::Standard {
                twin_hits += 1;
            }
            if rs.creativity_mode == CreativityMode::BoardOrMarket {
                creativity_mkt_hits += 1;
            }
            if rs.faith_mode == FaithMode::TableGoalFallback {
                faith_fb_hits += 1;
            }
            if rs.two_player_mode == TwoPlayerMode::Standard
                && matches!(
                    rs.turn_order_mode,
                    TurnOrderMode::ChoicePerTurn | TurnOrderMode::PlayThenMove
                )
                && rs.mismatch_points == 0
            {
                if !rs.infinite_playmat {
                    open_t_min[sp.player_count] = open_t_min[sp.player_count].min(sp.target_points);
                    open_t_max[sp.player_count] = open_t_max[sp.player_count].max(sp.target_points);
                } else if rs.playmat_rim_mode == PlaymatRimMode::Half9Loops {
                    pm9_t_min[sp.player_count] = pm9_t_min[sp.player_count].min(sp.target_points);
                    pm9_t_max[sp.player_count] = pm9_t_max[sp.player_count].max(sp.target_points);
                }
            }
            if g < 500 {
                let st = create_game(
                    &sp.seed,
                    sp.player_count,
                    sp.target_points,
                    rs.clone(),
                    dummy_deck.clone(),
                )
                .expect("valid v12 manifold game");
                if dummy_deck.is_none() {
                    dummy_deck = Some(Arc::clone(&st.cards));
                }
                let _feat = encode_state(&st);
            }
        }

        // 75% Open / 12.5% PM18 / 12.5% PM9
        assert!(
            (3550..=3950).contains(&board_open),
            "Open board skew: {board_open}"
        );
        assert!(
            (480..=760).contains(&board_pm18),
            "PM18 board skew: {board_pm18}"
        );
        assert!(
            (480..=760).contains(&board_pm9),
            "PM9 board skew: {board_pm9}"
        );
        assert_eq!(
            incoherent_hits, 0,
            "0-pt void + optional-swap must be skipped"
        );
        assert!(
            market_open_hits >= 2200,
            "OpenMarket under-sampled: {market_open_hits}"
        );
        assert!(
            chapters_hits >= 2600,
            "ChaptersMode under-sampled: {chapters_hits}"
        );
        assert!(
            luck_sanc_hits >= 1600,
            "Luck=Sanctuary under-sampled: {luck_sanc_hits}"
        );
        assert!(
            side_hustle_hits >= 2200,
            "SideHustle under-sampled: {side_hustle_hits}"
        );
        assert!(
            mid_stride_hits >= 1200,
            "MidStride under-sampled: {mid_stride_hits}"
        );
        assert!(
            last_lap_hits >= 1800,
            "LastLap under-sampled: {last_lap_hits}"
        );
        assert!(twin_hits >= 220, "TwinExplorers under-sampled: {twin_hits}");
        assert!(
            creativity_mkt_hits >= 1000,
            "Creativity market under-sampled: {creativity_mkt_hits}"
        );
        assert!(
            faith_fb_hits >= 1800,
            "Faith fallback under-sampled: {faith_fb_hits}"
        );

        let _ = (
            CommandMode::Canonical,
            DevianceMode::SwapCards,
            FreshHexMode::Off,
            GoalSwapMode::BlindTop,
            KnowHowMode::RemoveOnly,
            SanctuaryMode::SelfOrPerimeter,
        );

        let target_ladder = [(2, 24), (3, 20), (4, 18), (5, 16), (6, 15)];
        for (p, t) in target_ladder {
            assert!(
                open_t_min[p] <= t && t <= open_t_max[p],
                "Open {p}P target {t} outside trained [{}, {}]",
                open_t_min[p],
                open_t_max[p]
            );
            assert!(
                pm9_t_min[p] <= t && t <= pm9_t_max[p],
                "PM9 {p}P target {t} outside trained [{}, {}]",
                pm9_t_min[p],
                pm9_t_max[p]
            );
        }
    }

    #[test]
    fn replay_buffer_validates_corrupt_headers_before_allocating_and_uses_unique_temp_files() {
        let tmp = std::env::temp_dir().join(format!("lablife-replay-io-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).expect("mkdir");

        // 1. Valid round-trip with save_replay_slice + load_replay_buffer leaves zero temp files
        let sample = TrainingSample {
            state_feat: [0.25; STATE_DIM],
            action_feats: vec![[0.5; ACTION_DIM]; 3],
            visit_policy: vec![0.5, 0.3, 0.2],
            policy_weight: 1.0,
            ego_value_target: [0.6, 0.4, 0.0, 0.0, 0.0, 0.0],
            ego_rank_target: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            ego_margin_target: [0.2, -0.2, 0.0, 0.0, 0.0, 0.0],
            rem_turns_target: 0.4,
            player_count: 2,
        };
        let valid_path = tmp.join("replay-r00.lrb");
        save_replay_slice(&[sample], &valid_path).expect("save valid slice");
        let loaded = load_replay_buffer(&valid_path, 16).expect("load valid slice");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].action_feats.len(), 3);
        assert_eq!(loaded[0].player_count, 2);

        // Verify no leftover temp files exist
        let leftover_tmps: Vec<_> = std::fs::read_dir(&tmp)
            .expect("readdir")
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(
            leftover_tmps.is_empty(),
            "expected zero leftover temp files"
        );

        // 2. Corrupt header claiming u32::MAX samples on tiny file -> Err(InvalidData), no OOM
        let oom_count_path = tmp.join("corrupt-count.lrb");
        let mut hdr = Vec::new();
        hdr.extend_from_slice(REPLAY_MAGIC);
        hdr.extend_from_slice(&(STATE_DIM as u32).to_le_bytes());
        hdr.extend_from_slice(&(ACTION_DIM as u32).to_le_bytes());
        hdr.extend_from_slice(&u32::MAX.to_le_bytes());
        std::fs::write(&oom_count_path, &hdr).expect("write corrupt count");
        let err_count = load_replay_buffer(&oom_count_path, 1024)
            .err()
            .expect("must reject huge count");
        assert_eq!(err_count.kind(), std::io::ErrorKind::InvalidData);

        // 3. Corrupt sample claiming k = MAX_CANDIDATE_ACTIONS + 1 -> Err(InvalidData) before alloc
        let bad_k_path = tmp.join("corrupt-k.lrb");
        let mut bad_k = std::fs::read(&valid_path).expect("read valid");
        let k_offset = (REPLAY_HEADER_BYTES + REPLAY_SAMPLE_FIXED_BYTES - 2) as usize;
        let bogus_k = (MAX_CANDIDATE_ACTIONS + 1) as u16;
        bad_k[k_offset..k_offset + 2].copy_from_slice(&bogus_k.to_le_bytes());
        std::fs::write(&bad_k_path, &bad_k).expect("write corrupt k");
        let err_k = load_replay_buffer(&bad_k_path, 16)
            .err()
            .expect("must reject k > MAX_CANDIDATE_ACTIONS");
        assert_eq!(err_k.kind(), std::io::ErrorKind::InvalidData);

        // 4. Truncated sample where valid k exceeds remaining file bytes -> Err(InvalidData)
        let trunc_path = tmp.join("trunc-k.lrb");
        let valid_bytes = std::fs::read(&valid_path).expect("read valid");
        std::fs::write(&trunc_path, &valid_bytes[..valid_bytes.len() - 4]).expect("write trunc");
        let err_trunc = load_replay_buffer(&trunc_path, 16)
            .err()
            .expect("must reject truncated action payload");
        assert_eq!(err_trunc.kind(), std::io::ErrorKind::InvalidData);

        // 5. Rename failure (target path is a directory) cleans up its unique temp sibling
        let dir_target = tmp.join("dir-target.lrb");
        std::fs::create_dir_all(&dir_target).expect("mkdir target");
        assert!(save_replay_slice(&[], &dir_target).is_err());
        let leftover_after_err: Vec<_> = std::fs::read_dir(&tmp)
            .expect("readdir")
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(
            leftover_after_err.is_empty(),
            "failed save_replay_slice must clean up temp file"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
