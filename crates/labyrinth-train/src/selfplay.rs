use crate::gpu_eval::{GpuEvalServer, LocalBankEval};
use crate::model::FastNet;
use labyrinth_ai::encoder::{
    encode_actions, encode_state, get_candidate_actions, ACTION_DIM, MAX_CANDIDATE_ACTIONS,
    MAX_PLAYERS, STATE_DIM,
};
use labyrinth_ai::fast_net::{f16_to_f32, f32_to_f16};
use labyrinth_ai::heuristic::{choose_ai_action, AiDifficulty};
use labyrinth_ai::mcts::{
    abs_to_ego, run_mcts_with_session, run_mcts_with_session_async, terminal_outcome, MctsConfig,
    MctsSession,
};
use labyrinth_deck::{
    generate_deck, hash_seed, next_rng, DeckGenerationConfig, DeckSpec, RoleCandidate,
};
use labyrinth_rules::engine::{apply_action_mut, create_game, get_acting_player_index};
use labyrinth_rules::types::{
    resolve_deck_cards, BoardModifyScope, CardDef, CommandController, CommandMode,
    ConnectivityMode, DeadlockMode, DeckExhaustionMode, DevianceMode, GamePhase, GameState,
    HazardMoveMode, KnowHowMode, LuckMode, OverdriveMode, PlacementOverflowMode, PlayerId,
    PlaymatRimMode, Power, PowerChainMode, RulesetConfig, SanctuaryMode, StealthScoring,
    TurnOrderMode, VoidBehavior, VoidOnEmptyDeck,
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
            max_steps_per_game: 1100,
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

/// Builds a playable deck for any subset of canonical powers via `labyrinth-deck`.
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

/// 100%-focused v8 domain randomization across ALL 5 player counts (`2P..6P`, 20% each):
/// - `10%` Canonical anchor (`+2/-1`, T=7, `MoveThenPlay`, Open) so Canonical strength stays rock-solid
/// - `90%` v8 Active Standard + Playmat Manifold (post 3-card universal hand-cap fix):
///   - `BoardModifyScope`: ALWAYS `AnyBoard`
///   - `TurnOrderMode`: 82% `ChoicePerTurn`, 9% `MoveThenPlay`, 9% `PlayMovePower`
///   - `Hazards` (`+3` Match): 78% `PhysicalOnly (0/-1/-1)`, 12% `DeadEndOnly (0/-1/0)`, 5% `Canonical`, 5% `AllThree`
///   - `VoidBehavior`: 60% `OptionalSwap` / 40% `ReplaceGoal`
///   - `HazardMoveMode`: 40% `StopOnHazard` / 40% `RicochetWallsStopVoid` / 20% `Ricochet`
///   - `LuckMode`: equal 1/3 each (`DiscardAndDraw` 3-card cap, `Draw2Keep3`, `Draw3Keep3`)
///   - `Sanctuary + KnowHow`: 4% None, 32% `KnowHow::Sanctuary`×3, 32% `Deviance::Sanctuary + KH::RemoveOnly`×3, 32% `Deviance::Sanctuary + KH::RemoveAndDraw`×3
///   - `Command`: 50% `TargetPlayer 5`, 20% `TargetPlayer 3`, 20% `PositionalOnly 3`, 10% `Canonical 5`
///   - `DeckExhaustion`: 85% `ReshuffleThenSuddenDeath`, 15% `SuddenDeathOnly` (`no-reshuffle-sd`)
///   - `Boards`: 72% Open Table, 14% PM9, 9% PM18, 5% PM0
///   - `TargetPoints`: Centered on `[2P=22, 3P=19, 4P=17, 5P=16, 6P=15] ± 3` (`T ∈ [12..26]`) on Choice+Physical-Only Open Table so every Loop 2A/2B ladder has 100% in-distribution support!
pub fn sample_generalist_game_spec(
    round: usize,
    game_idx: usize,
    _canonical_prob: f64,
    _rule_variant_prob: f64,
) -> GameSpec {
    let seed = format!("az8-r{round}-g{game_idx}");
    let mut rng = hash_seed(&format!("spec:{seed}"));
    let mut draw = || -> f64 {
        let (ns, r) = next_rng(rng);
        rng = ns;
        r
    };

    // Equal 2P..6P coverage (20% each)
    let player_count = 2 + ((draw() * 5.0).floor() as usize).min(4);

    // 10% Canonical anchor so Move-First spatial/tactical skill stays rock-solid
    let bucket = draw();
    if bucket < 0.10 {
        return GameSpec {
            seed,
            player_count,
            target_points: 7,
            ruleset: RulesetConfig::canonical(),
            power_subset: None,
        };
    }

    let mut ruleset = RulesetConfig::canonical();
    ruleset.match_points = 3;
    ruleset.board_modify_scope = BoardModifyScope::AnyBoard;

    // 82% ChoicePerTurn, 9% MoveThenPlay, 9% PlayMovePower
    let to_roll = draw();
    ruleset.turn_order_mode = if to_roll < 0.82 {
        TurnOrderMode::ChoicePerTurn
    } else if to_roll < 0.91 {
        TurnOrderMode::MoveThenPlay
    } else {
        TurnOrderMode::PlayMovePower
    };

    // 78% Physical-Only, 12% Dead-End-Only, 5% Canonical, 5% All-Three
    let haz_roll = draw();
    if haz_roll < 0.78 {
        ruleset.mismatch_points = 0;
        ruleset.dead_end_penalty = -1;
        ruleset.void_points = -1;
    } else if haz_roll < 0.90 {
        ruleset.mismatch_points = 0;
        ruleset.dead_end_penalty = -1;
        ruleset.void_points = 0;
    } else if haz_roll < 0.95 {
        ruleset.mismatch_points = -1;
        ruleset.dead_end_penalty = -1;
        ruleset.void_points = 0;
    } else {
        ruleset.mismatch_points = -1;
        ruleset.dead_end_penalty = -1;
        ruleset.void_points = -1;
    }

    // Void Behavior (60% OptionalSwap / 40% ReplaceGoal)
    if draw() < 0.60 {
        ruleset.void_behavior = VoidBehavior::OptionalSwap;
    }

    // Hazard Movement: 40% StopOnHazard, 40% RicochetWallsStopVoid, 20% Ricochet
    let hm_roll = draw();
    ruleset.hazard_move_mode = if hm_roll < 0.40 {
        HazardMoveMode::StopOnHazard
    } else if hm_roll < 0.80 {
        HazardMoveMode::RicochetWallsStopVoid
    } else {
        HazardMoveMode::Ricochet
    };

    // Equal 1/3 LuckMode (all strictly 3-card hand capped!)
    ruleset.luck_mode = match (draw() * 3.0).floor() as usize {
        0 => LuckMode::DiscardAndDraw,
        1 => LuckMode::Draw2Keep3,
        _ => LuckMode::Draw3Keep3,
    };

    // Sanctuary + Know-How: 4% None, 32% KH::Sanctuary, 32% Dev::Sanctuary+KH::RemoveOnly, 32% Dev::Sanctuary+KH::RemoveAndDraw
    let pick_top3_sanc = |d: &mut dyn FnMut() -> f64| -> SanctuaryMode {
        match (d() * 3.0).floor() as usize {
            0 => SanctuaryMode::PerimeterOnly,
            1 => SanctuaryMode::PerimeterAndInhabitants,
            _ => SanctuaryMode::SelfAndPerimeter,
        }
    };
    let sanc_roll = draw();
    if sanc_roll < 0.04 {
        // Canonical Know-How (RemoveOnly) + Deviance
    } else if sanc_roll < 0.36 {
        ruleset.know_how_mode = KnowHowMode::Sanctuary;
        ruleset.sanctuary_mode = pick_top3_sanc(&mut draw);
    } else if sanc_roll < 0.68 {
        ruleset.deviance_mode = DevianceMode::Sanctuary;
        ruleset.know_how_mode = KnowHowMode::RemoveOnly;
        ruleset.sanctuary_mode = pick_top3_sanc(&mut draw);
    } else {
        ruleset.deviance_mode = DevianceMode::Sanctuary;
        ruleset.know_how_mode = KnowHowMode::RemoveAndDraw;
        ruleset.sanctuary_mode = pick_top3_sanc(&mut draw);
    }

    // Command: 50% Target5, 20% Target3, 20% Pos3, 10% Canon5
    let cmd_roll = draw();
    if cmd_roll < 0.50 {
        ruleset.command_controller = CommandController::TargetPlayer;
        ruleset.command_steps = 5;
    } else if cmd_roll < 0.70 {
        ruleset.command_controller = CommandController::TargetPlayer;
        ruleset.command_steps = 3;
    } else if cmd_roll < 0.90 {
        ruleset.command_mode = CommandMode::PositionalOnly;
        ruleset.command_steps = 3;
    }

    // Deck exhaustion: 85% ReshuffleThenSuddenDeath, 15% SuddenDeathOnly (no-reshuffle-sd)
    if draw() < 0.15 {
        ruleset.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;
    }

    // Boards: 72% Open Table, 14% PM9, 9% PM18, 5% PM0
    let bd_roll = draw();
    if bd_roll >= 0.72 {
        ruleset.infinite_playmat = true;
        ruleset.board_radius_limit = Some(labyrinth_rules::hex::INFINITE_PLAYMAT_RADIUS);
        ruleset.playmat_rim_mode = if bd_roll < 0.86 {
            PlaymatRimMode::Half9Loops
        } else if bd_roll < 0.95 {
            PlaymatRimMode::Full18Loops
        } else {
            PlaymatRimMode::NoLoops
        };
    }

    // Target ladder covering T in [12..26] on Choice + Physical/Dead-End Open Table
    // (centered directly on Loop 2A/2B's [2P=22, 3P=19, 4P=17, 5P=16, 6P=15] ± 3!)
    let target_points = if !ruleset.infinite_playmat
        && ruleset.turn_order_mode == TurnOrderMode::ChoicePerTurn
        && ruleset.mismatch_points == 0
    {
        let center: i16 = match player_count {
            2 => 22,
            3 => 19,
            4 => 17,
            5 => 16,
            _ => 15,
        };
        let jitter: i16 = [-3, -2, -1, 0, 0, 1, 2, 3][(draw() * 8.0).floor() as usize];
        (center + jitter).clamp(12, 26)
    } else {
        let pm0_adj: i16 =
            if ruleset.infinite_playmat && ruleset.playmat_rim_mode == PlaymatRimMode::NoLoops {
                -2
            } else {
                0
            };
        let base_t = (v7_target_points(
            player_count,
            ruleset.turn_order_mode,
            ruleset.mismatch_points,
            ruleset.dead_end_penalty,
            ruleset.void_points,
        ) + pm0_adj)
            .clamp(7, 24);
        let jitter: i16 = [-2, -1, 0, 0, 1, 2, 3][(draw() * 7.0).floor() as usize];
        (base_t + jitter).clamp(7, 25)
    };

    GameSpec {
        seed,
        player_count,
        target_points,
        ruleset,
        power_subset: None,
    }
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
        TurnOrderMode::PlayMovePower | TurnOrderMode::PlayThenMove => 0,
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
    let target = (state.target_points.max(1)) as f32;
    let best = state.players.iter().map(|p| p.score).max().unwrap_or(0);
    let mut margins = [0.0f32; MAX_PLAYERS];
    for (i, p) in state.players.iter().enumerate() {
        margins[i] = ((p.score - best) as f32 / target).clamp(-1.5, 0.5);
    }
    margins
}

/// Computes normalized finishing rank in `[0.0, 1.0]` (`1.0` = 1st, `0.0` = last, ties averaged).
/// Gives dense multiplayer gradient signal in 3P..6P games!
fn compute_rank_targets(state: &GameState, abs_outcome: &[f32; MAX_PLAYERS]) -> [f32; MAX_PLAYERS] {
    let n = state.players.len();
    let mut ranks = [0.0f32; MAX_PLAYERS];
    if n <= 1 {
        return ranks;
    }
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
            } else if state.players[i].score > state.players[j].score {
                better += 1.0;
            } else if state.players[i].score == state.players[j].score {
                tied += 1.0;
            }
        }
        ranks[i] = ((better + 0.5 * tied) / denom).clamp(0.0, 1.0);
    }
    ranks
}

/// Runs a full parallel batch of generalist self-play games on the 4-shape Metal GPU eval server!
/// Uses LPT scheduling + 10 CPU workers × 2 banks double-buffering to saturate the Metal GPU at
/// 30k–39k evals/s, then shuts down the GPU eval server cleanly before Burn backprop begins.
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
    let gpu = GpuEvalServer::spawn(net);
    let t_run = std::time::Instant::now();

    let per_game: Vec<(Vec<TrainingSample>, usize, bool, u32, bool)> = gpu.run_jobs_batched(
        &specs,
        10,
        24,
        |(g_idx, spec), eval| {
            let g_idx = *g_idx;
            let spec = spec.clone();
            let dc = Arc::clone(&done_cnt);
            async move {
                let res =
                    play_one_self_play_game_async(league, round, g_idx, &spec, cfg, &eval).await;
                let d = dc.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                if total_games >= 60 && (d.is_multiple_of((total_games / 4).max(1)) || d == total_games) {
                    println!("    [self-play R{round:02}] {d}/{total_games} games done");
                }
                res
            }
        },
    );

    let st = gpu.stats();
    let wall_s = t_run.elapsed().as_secs_f64().max(1e-6);
    let avg_b = (st.total_leaves as f64) / (st.total_dispatches.max(1) as f64);
    let gpu_pct = 100.0 * (st.total_gpu_us as f64 / 1e6) / wall_s;
    println!(
        "    [self-play GPU R{:02}] {} leaves in {:.1}s ({:.0} evals/s, avg B={:.1}, GPU {:.1}%)",
        round,
        st.total_leaves,
        wall_s,
        (st.total_leaves as f64) / wall_s,
        avg_b,
        gpu_pct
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

async fn play_one_self_play_game_async(
    league: &[FastNet],
    round: usize,
    game_idx: usize,
    spec: &GameSpec,
    cfg: &SelfPlayConfig,
    gpu_eval: &LocalBankEval,
) -> (Vec<TrainingSample>, usize, bool, u32, bool) {
    struct PendingRec {
        state_feat: [f32; STATE_DIM],
        action_feats: Vec<[f32; ACTION_DIM]>,
        visit_policy: Vec<f32>,
        root_value: [f32; MAX_PLAYERS],
        policy_weight: f32,
        actor: PlayerId,
        turn: u32,
    }
    const MAX_SAMPLES_PER_GAME: usize = 64;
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

    // Decide whether this is a League game (current model vs historical checkpoint seats)
    let (ns_l, r_league) = next_rng(rng_state);
    rng_state = ns_l;
    let use_league = !league.is_empty() && r_league < cfg.league_prob;
    let (league_opp, current_seat) = if use_league {
        let (ns1, r1) = next_rng(rng_state);
        let (ns2, r2) = next_rng(ns1);
        rng_state = ns2;
        let opp_idx = (r1 * (league.len() as f64)).floor() as usize;
        let seat = (r2 * (spec.player_count as f64)).floor() as u8;
        (Some(&league[opp_idx.min(league.len() - 1)]), seat)
    } else {
        (None, 0)
    };

    let mut trajectory: Vec<PendingRec> = Vec::with_capacity(128);
    let mut full_policy_count = 0usize;
    let mut steps = 0usize;
    let mut session = MctsSession::new();

    while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < cfg.max_steps_per_game {
        let actor = get_acting_player_index(&state).expect("acting player in active phase");
        let is_current_actor = league_opp.is_none() || actor == current_seat;

        // KataGo Playout Cap Randomization:
        // Only record policy targets on full-search moves from the current model!
        let (ns_cap, r_cap) = next_rng(rng_state);
        rng_state = ns_cap;
        let is_full_search = is_current_actor && r_cap < cfg.full_prob;

        let temperature = if state.turn < cfg.temp_drop_turn {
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
            dirichlet_eps: if is_full_search && !cfg.use_gumbel { 0.25 } else { 0.0 },
            temperature,
            use_gumbel: cfg.use_gumbel,
            gumbel_top_k: if is_full_search { cfg.gumbel_top_k } else { 8 },
            gumbel_noise: true,
            prune_policy_target: is_full_search && !cfg.use_gumbel,
        };
        let sr = if let Some(opp_net) = league_opp.filter(|_| !is_current_actor) {
            run_mcts_with_session(
                &state,
                opp_net,
                &mcts_cfg,
                &mut rng_state,
                Some(&mut session),
            )
        } else {
            run_mcts_with_session_async(
                &state,
                gpu_eval,
                &mcts_cfg,
                &mut rng_state,
                Some(&mut session),
            )
            .await
        };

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
            });
        }

        let prev_snapshot = state.clone();
        apply_action_mut(&mut state, sr.chosen_action).expect("MCTS action must be legal");
        session.advance_after_action(&prev_snapshot, sr.chosen_action, &state);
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

    // Uniformly subsample at most 64 states per finished game (4x distinct game diversity in replay
    // buffer, preventing static-trajectory value memorization while keeping up to 44 full-policy targets!)
    let selected_recs: Vec<PendingRec> = if trajectory.len() <= MAX_SAMPLES_PER_GAME {
        trajectory
    } else {
        let mut full_recs = Vec::new();
        let mut fast_recs = Vec::new();
        for rec in trajectory {
            if rec.policy_weight > 0.5 {
                full_recs.push(rec);
            } else {
                fast_recs.push(rec);
            }
        }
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
        let kept_full = take_spaced(full_recs, MAX_FULL_PER_GAME);
        let rem_cap = MAX_SAMPLES_PER_GAME.saturating_sub(kept_full.len());
        let kept_fast = take_spaced(fast_recs, rem_cap);
        let mut combined = Vec::with_capacity(kept_full.len() + kept_fast.len());
        combined.extend(kept_full);
        combined.extend(kept_fast);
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
                rem_turns_target: ((final_turn.saturating_sub(rec.turn) as f32) / 80.0).clamp(0.0, 2.0),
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

            trajectory.push(PendingRec {
                state_feat: encode_state(&state),
                action_feats: encode_actions(&state, &cand),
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
    let mut file = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic)?;
    if &magic != REPLAY_MAGIC {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Invalid LRB3 replay buffer header",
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
    let mut out = VecDeque::with_capacity(capacity.max(count));

    for _ in 0..count {
        let mut p_byte = [0u8; 1];
        file.read_exact(&mut p_byte)?;
        let player_count = p_byte[0] as usize;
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
