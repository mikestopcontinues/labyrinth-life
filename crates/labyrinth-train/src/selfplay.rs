use crate::gpu_eval::GpuEvalServer;
use crate::model::FastNet;
use labyrinth_ai::encoder::{
    encode_state_and_actions_legal, get_candidate_actions, ACTION_DIM, MAX_CANDIDATE_ACTIONS,
    MAX_PLAYERS, STATE_DIM,
};
#[cfg(test)]
use labyrinth_ai::encoder::encode_state;
use labyrinth_ai::fast_net::{f16_to_f32, f32_to_f16};
use labyrinth_ai::heuristic::{choose_ai_action, AiDifficulty};
use labyrinth_ai::mcts::{
    abs_to_ego, run_mcts_with_session_async, terminal_outcome, MctsConfig, MctsSession,
};
use labyrinth_deck::{
    generate_deck, hash_seed, next_rng, DeckGenerationConfig, DeckSpec, RoleCandidate,
};
use labyrinth_rules::engine::{apply_action_mut, create_game, get_acting_player_index};
use labyrinth_rules::types::{
    resolve_deck_cards, BoardModifyScope, CardDef, CommandMode, ConnectivityMode, DeadlockMode,
    DeckExhaustionMode, DevianceMode, FreshHexMode, GamePhase, GameState, GoalSwapMode,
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

/// 100%-balanced v11 broad stratified domain randomization across ALL 5 player counts (`2P..6P`, 20% each):
/// - Zero Classic `T=7` anchor (`0%`), zero pruned variants (`6/7-step`, `pm0`, `play-move-power`, `hijack4`, `target*`, `zero-stakes`/`dead-end-only`/`void-only`/`mismatch-void`)
/// - **Boards:** `80%` Open Table, `10%` PM18 (`Full18Loops`), `10%` PM9 (`Half9Loops`)
/// - **Stratified equal-per-axis** across every surviving active rule option:
///   - `TurnOrderMode`: 1/3 each (`MoveThenPlay`, `PlayThenMove`, `ChoicePerTurn`)
///   - `Hazards` (`+3` Match): 25% each (`PhysicalOnly`, `Canonical`, `MismatchOnly`, `AllThree`)
///   - `VoidBehavior` & `GoalSwapMode`: skips incoherent `0-pt void + OptionalSwap`; on negative-void hazards (`PhysicalOnly`/`AllThree`), 50% `ReplaceGoal` / 50% `OptionalSwap` (1/3 each `BlindTop`, `Draw2Pick1`, `Crossroads3`)
///   - `HazardMoveMode`: 1/3 each (`StopOnHazard`, `RicochetWallsStopVoid`, `Ricochet`)
///   - `LuckMode`: 25% each (`DiscardAndDraw`, `Draw2Keep3`, `Draw3Keep3`, `TopDeckPower`)
///   - `Sanctuary + KnowHow`: 1/3 `None` (50/50 `RemoveOnly`/`RemoveAndDraw`), 1/3 `KnowHow::Sanctuary` (20% each of ALL 5 `SanctuaryMode`s including `SelfOrPerimeter`), 1/3 `Deviance::Sanctuary` (20% each of ALL 5 modes x 50/50 `RemoveOnly`/`RemoveAndDraw`)
///   - `Command`: 20% each (`Canon5`, `Canon3`, `Pos5`, `Pos3`, `Hijack3`)
///   - `optional_power`: 50% `false` / 50% `true`
///   - `FreshHexMode`: 1/3 each (`Off`, `OncePerTurn`, `ExcludeTurnStart`)
///   - `DeckExhaustion`: 50% `ReshuffleThenSuddenDeath` / 50% `SuddenDeathOnly`
///   - `TargetPoints`: wide rule-aware coverage across `[10..40]` (up to `38` on 2P fast rules, shifted smoothly down on slower `MoveThenPlay`/`-1 mismatch` rules).
pub fn sample_generalist_game_spec(
    round: usize,
    game_idx: usize,
    _canonical_prob: f64,
    _rule_variant_prob: f64,
) -> GameSpec {
    let seed = format!("az11-r{round}-g{game_idx}");
    let mut rng = hash_seed(&format!("spec:{seed}"));
    let mut draw = || -> f64 {
        let (ns, r) = next_rng(rng);
        rng = ns;
        r
    };

    // Equal 2P..6P coverage (20% each)
    let player_count = 2 + ((draw() * 5.0).floor() as usize).min(4);

    let mut ruleset = RulesetConfig::canonical();
    ruleset.match_points = 3;
    ruleset.board_modify_scope = BoardModifyScope::AnyBoard;

    // Equal 1/3 each: MoveThenPlay, PlayThenMove, ChoicePerTurn
    ruleset.turn_order_mode = match (draw() * 3.0).floor() as usize {
        0 => TurnOrderMode::MoveThenPlay,
        1 => TurnOrderMode::PlayThenMove,
        _ => TurnOrderMode::ChoicePerTurn,
    };

    // Equal 50/50 optional power activation
    ruleset.optional_power = draw() < 0.50;

    // Equal 25% each across the 4 surviving hazard profiles
    match (draw() * 4.0).floor() as usize {
        0 => {
            // physical-only (0/-1/-1)
            ruleset.mismatch_points = 0;
            ruleset.dead_end_penalty = -1;
            ruleset.void_points = -1;
        }
        1 => {
            // canonical (-1/-1/0)
            ruleset.mismatch_points = -1;
            ruleset.dead_end_penalty = -1;
            ruleset.void_points = 0;
        }
        2 => {
            // mismatch-only (-1/0/0)
            ruleset.mismatch_points = -1;
            ruleset.dead_end_penalty = 0;
            ruleset.void_points = 0;
        }
        _ => {
            // all-three (-1/-1/-1)
            ruleset.mismatch_points = -1;
            ruleset.dead_end_penalty = -1;
            ruleset.void_points = -1;
        }
    }

    // Coherent VoidBehavior: only allow OptionalSwap when void_points < 0 (50/50);
    // under OptionalSwap, sample GoalSwapMode equally (1/3 each).
    if ruleset.void_points < 0 && draw() < 0.50 {
        ruleset.void_behavior = VoidBehavior::OptionalSwap;
        ruleset.goal_swap_mode = match (draw() * 3.0).floor() as usize {
            0 => GoalSwapMode::BlindTop,
            1 => GoalSwapMode::Draw2Pick1,
            _ => GoalSwapMode::Crossroads3,
        };
    } else {
        ruleset.void_behavior = VoidBehavior::ReplaceGoal;
        ruleset.goal_swap_mode = GoalSwapMode::BlindTop;
    }

    // Equal 1/3 each: StopOnHazard, RicochetWallsStopVoid, Ricochet
    ruleset.hazard_move_mode = match (draw() * 3.0).floor() as usize {
        0 => HazardMoveMode::StopOnHazard,
        1 => HazardMoveMode::RicochetWallsStopVoid,
        _ => HazardMoveMode::Ricochet,
    };

    // Equal 25% each: DiscardAndDraw, Draw2Keep3, Draw3Keep3, TopDeckPower
    ruleset.luck_mode = match (draw() * 4.0).floor() as usize {
        0 => LuckMode::DiscardAndDraw,
        1 => LuckMode::Draw2Keep3,
        2 => LuckMode::Draw3Keep3,
        _ => LuckMode::TopDeckPower,
    };

    // Stratified 1/3 each Sanctuary slot (None / Know-How / Deviance),
    // with ALL 5 SanctuaryModes at 20% each (fixing v10's 0% SelfOrPerimeter blind spot!)
    let pick_5_sanc = |d: &mut dyn FnMut() -> f64| -> SanctuaryMode {
        match (d() * 5.0).floor() as usize {
            0 => SanctuaryMode::PerimeterOnly,
            1 => SanctuaryMode::PerimeterAndInhabitants,
            2 => SanctuaryMode::SelfAndPerimeter,
            3 => SanctuaryMode::SelfOrPerimeter,
            _ => SanctuaryMode::SelfOnly,
        }
    };
    match (draw() * 3.0).floor() as usize {
        0 => {
            ruleset.know_how_mode = if draw() < 0.50 {
                KnowHowMode::RemoveOnly
            } else {
                KnowHowMode::RemoveAndDraw
            };
        }
        1 => {
            ruleset.know_how_mode = KnowHowMode::Sanctuary;
            ruleset.sanctuary_mode = pick_5_sanc(&mut draw);
        }
        _ => {
            ruleset.deviance_mode = DevianceMode::Sanctuary;
            ruleset.know_how_mode = if draw() < 0.50 {
                KnowHowMode::RemoveOnly
            } else {
                KnowHowMode::RemoveAndDraw
            };
            ruleset.sanctuary_mode = pick_5_sanc(&mut draw);
        }
    }

    // Equal 20% each across all 5 surviving Command variants: canon5, canon3, pos5, pos3, hijack3
    match (draw() * 5.0).floor() as usize {
        0 => {
            ruleset.command_mode = CommandMode::Canonical;
            ruleset.command_steps = 5;
        }
        1 => {
            ruleset.command_mode = CommandMode::Canonical;
            ruleset.command_steps = 3;
        }
        2 => {
            ruleset.command_mode = CommandMode::PositionalOnly;
            ruleset.command_steps = 5;
        }
        3 => {
            ruleset.command_mode = CommandMode::PositionalOnly;
            ruleset.command_steps = 3;
        }
        _ => {
            ruleset.command_mode = CommandMode::HijackScore;
            ruleset.command_steps = 3;
        }
    }

    // Equal 1/3 each FreshHexMode: Off, OncePerTurn, ExcludeTurnStart
    ruleset.fresh_hex_mode = match (draw() * 3.0).floor() as usize {
        0 => FreshHexMode::Off,
        1 => FreshHexMode::OncePerTurn,
        _ => FreshHexMode::ExcludeTurnStart,
    };

    // Equal 50/50 DeckExhaustion: ReshuffleThenSuddenDeath vs SuddenDeathOnly
    if draw() < 0.50 {
        ruleset.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;
    }

    // Boards: 80% Open Table, 10% PM18 (Full18Loops), 10% PM9 (Half9Loops)
    let bd_roll = draw();
    if bd_roll >= 0.80 {
        ruleset.infinite_playmat = true;
        ruleset.board_radius_limit = Some(labyrinth_rules::hex::INFINITE_PLAYMAT_RADIUS);
        ruleset.playmat_rim_mode = if bd_roll < 0.90 {
            PlaymatRimMode::Full18Loops
        } else {
            PlaymatRimMode::Half9Loops
        };
    }

    // Wide rule-aware target points covering the full [10..40] Sweep Designer manifold while
    // respecting the physical single-deck supply ceiling under `SuddenDeathOnly` (`no-reshuffle-sd`).
    // Uncapped targets under `no-reshuffle-sd` trigger ~45% forced Sudden Death (~24% overall SD),
    // which collapses value spread `|V|` and degrades OOS Brier; capping `SuddenDeathOnly` targets
    // to achievable single-deck scores keeps SD ~5-8% while preserving full 2P T=31..38 support on Reshuffle!
    let is_fast_turn = matches!(
        ruleset.turn_order_mode,
        TurnOrderMode::ChoicePerTurn | TurnOrderMode::PlayThenMove
    );
    let is_fast_scoring = is_fast_turn && ruleset.mismatch_points == 0;
    let is_sd_only = ruleset.deck_exhaustion_mode == DeckExhaustionMode::SuddenDeathOnly;

    let (lo, hi): (i16, i16) = if is_sd_only {
        if is_fast_scoring {
            match player_count {
                2 => (14, 26),
                3 => (12, 22),
                4 => (11, 19),
                5 => (10, 17),
                _ => (10, 16),
            }
        } else if is_fast_turn {
            match player_count {
                2 => (12, 22),
                3 => (11, 19),
                4 => (10, 16),
                5 => (10, 15),
                _ => (10, 14),
            }
        } else {
            match player_count {
                2 => (10, 18),
                3 => (10, 16),
                4 => (10, 14),
                5 => (10, 13),
                _ => (10, 12),
            }
        }
    } else if is_fast_scoring {
        match player_count {
            2 => (22, 38),
            3 => (18, 33),
            4 => (15, 28),
            5 => (13, 25),
            _ => (12, 22),
        }
    } else if is_fast_turn {
        // Choice / PlayThenMove with -1 mismatch on Reshuffle still reaches T=30..36 cleanly on 2P
        match player_count {
            2 => (18, 36),
            3 => (14, 29),
            4 => (12, 24),
            5 => (11, 21),
            _ => (10, 19),
        }
    } else {
        // MoveThenPlay on Reshuffle
        match player_count {
            2 => (16, 32),
            3 => (12, 25),
            4 => (11, 21),
            5 => (10, 18),
            _ => (10, 16),
        }
    };
    let span = (hi - lo + 1).max(1) as f64;
    let target_points = (lo + (draw() * span).floor() as i16).clamp(10, 40);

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
    let per_game: Vec<(Vec<TrainingSample>, usize, bool, u32, bool)> = gpu.run_jobs_batched(
        &specs,
        workers,
        fibers_per_bank,
        |(g_idx, spec), eval| {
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
        },
    );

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

    // Decide whether this is a League game (model 0 vs historical checkpoint model 1..=num_league)
    let (ns_l, r_league) = next_rng(rng_state);
    rng_state = ns_l;
    let use_league = num_league > 0 && r_league < cfg.league_prob;
    let (opp_eval, current_seat) = if use_league {
        let (ns1, r1) = next_rng(rng_state);
        let (ns2, r2) = next_rng(ns1);
        rng_state = ns2;
        let opp_idx = (r1 * (num_league as f64)).floor() as usize;
        let seat = (r2 * (spec.player_count as f64)).floor() as u8;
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
        let is_current_actor = opp_eval.is_none() || actor == current_seat;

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
            });
        }

        let prev_meta = labyrinth_ai::mcts::SessionPrevMeta::capture(&state);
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
    let tmp = path.with_extension("lrb.tmp");
    std::fs::write(&tmp, &buf)?;
    std::fs::rename(&tmp, path)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v11_selfplay_manifold_is_balanced_across_all_active_axes_and_boards() {
        let mut board_open = 0usize;
        let mut board_pm18 = 0usize;
        let mut board_pm9 = 0usize;
        let mut to_counts = [0usize; 3]; // MoveThenPlay, PlayThenMove, ChoicePerTurn
        let mut hz_counts = [0usize; 4]; // physical, canonical, mismatch-only, all-three
        let mut cmd_counts = [0usize; 5]; // canon5, canon3, pos5, pos3, hijack3
        let mut sanc_slot_counts = [0usize; 3]; // none, know-how, deviance
        let mut sanc_mode_counts = [0usize; 5]; // perim-only, perim-inhab, self-and-perim, self-or-perim, self-only
        let mut luck_counts = [0usize; 4];
        let mut optional_power_hits = 0usize;
        let mut fresh_hex_hits = 0usize;
        let mut goal_swap_hits = 0usize;
        let mut no_reshuffle_hits = 0usize;
        let mut incoherent_hits = 0usize;

        let mut col5_high = 0usize;
        let mut col51_self_or_perim = 0usize;
        let mut open_t_min = [i16::MAX; 7];
        let mut open_t_max = [i16::MIN; 7];
        let mut pm9_t_min = [i16::MAX; 7];
        let mut pm9_t_max = [i16::MIN; 7];

        let mut dummy_deck = None;
        for g in 0..5000usize {
            let sp = sample_generalist_game_spec(0, g, 0.0, 1.0);
            let rs = &sp.ruleset;
            assert_eq!(rs.match_points, 3, "v11 must be 100% +3 match (no Classic T=7 anchor)");
            if !rs.infinite_playmat {
                board_open += 1;
            } else if rs.playmat_rim_mode == PlaymatRimMode::Full18Loops {
                board_pm18 += 1;
            } else if rs.playmat_rim_mode == PlaymatRimMode::Half9Loops {
                board_pm9 += 1;
            } else {
                panic!("unexpected rim mode {:?}", rs.playmat_rim_mode);
            }
            match rs.turn_order_mode {
                TurnOrderMode::MoveThenPlay => to_counts[0] += 1,
                TurnOrderMode::PlayThenMove => to_counts[1] += 1,
                TurnOrderMode::ChoicePerTurn => to_counts[2] += 1,
            }
            match (rs.mismatch_points, rs.dead_end_penalty, rs.void_points) {
                (0, -1, -1) => hz_counts[0] += 1,
                (-1, -1, 0) => hz_counts[1] += 1,
                (-1, 0, 0) => hz_counts[2] += 1,
                (-1, -1, -1) => hz_counts[3] += 1,
                other => panic!("unexpected hazard tuple {other:?}"),
            }
            if rs.void_points == 0 && rs.void_behavior == VoidBehavior::OptionalSwap {
                incoherent_hits += 1;
            }
            match (rs.command_mode, rs.command_steps) {
                (CommandMode::Canonical, 5) => cmd_counts[0] += 1,
                (CommandMode::Canonical, 3) => cmd_counts[1] += 1,
                (CommandMode::PositionalOnly, 5) => cmd_counts[2] += 1,
                (CommandMode::PositionalOnly, 3) => cmd_counts[3] += 1,
                (CommandMode::HijackScore, 3) => cmd_counts[4] += 1,
                other => panic!("unexpected command {other:?}"),
            }
            if rs.know_how_mode == KnowHowMode::Sanctuary {
                sanc_slot_counts[1] += 1;
            } else if rs.deviance_mode == DevianceMode::Sanctuary {
                sanc_slot_counts[2] += 1;
            } else {
                sanc_slot_counts[0] += 1;
            }
            if rs.know_how_mode == KnowHowMode::Sanctuary
                || rs.deviance_mode == DevianceMode::Sanctuary
            {
                match rs.sanctuary_mode {
                    SanctuaryMode::PerimeterOnly => sanc_mode_counts[0] += 1,
                    SanctuaryMode::PerimeterAndInhabitants => sanc_mode_counts[1] += 1,
                    SanctuaryMode::SelfAndPerimeter => sanc_mode_counts[2] += 1,
                    SanctuaryMode::SelfOrPerimeter => sanc_mode_counts[3] += 1,
                    SanctuaryMode::SelfOnly => sanc_mode_counts[4] += 1,
                }
            }
            match rs.luck_mode {
                LuckMode::DiscardAndDraw | LuckMode::Sanctuary => luck_counts[0] += 1,
                LuckMode::Draw2Keep3 => luck_counts[1] += 1,
                LuckMode::Draw3Keep3 => luck_counts[2] += 1,
                LuckMode::TopDeckPower => luck_counts[3] += 1,
            }
            if rs.optional_power {
                optional_power_hits += 1;
            }
            if rs.fresh_hex_mode != FreshHexMode::Off {
                fresh_hex_hits += 1;
            }
            if rs.void_behavior == VoidBehavior::OptionalSwap
                && rs.goal_swap_mode != GoalSwapMode::BlindTop
            {
                goal_swap_hits += 1;
            }
            if rs.deck_exhaustion_mode == DeckExhaustionMode::SuddenDeathOnly {
                no_reshuffle_hits += 1;
            }
            if matches!(
                rs.turn_order_mode,
                TurnOrderMode::ChoicePerTurn | TurnOrderMode::PlayThenMove
            ) && rs.mismatch_points == 0
            {
                if !rs.infinite_playmat {
                    open_t_min[sp.player_count] = open_t_min[sp.player_count].min(sp.target_points);
                    open_t_max[sp.player_count] = open_t_max[sp.player_count].max(sp.target_points);
                } else if rs.playmat_rim_mode == PlaymatRimMode::Half9Loops {
                    pm9_t_min[sp.player_count] = pm9_t_min[sp.player_count].min(sp.target_points);
                    pm9_t_max[sp.player_count] = pm9_t_max[sp.player_count].max(sp.target_points);
                }
            }
            if g < 800 {
                let st = create_game(
                    &sp.seed,
                    sp.player_count,
                    sp.target_points,
                    rs.clone(),
                    dummy_deck.clone(),
                )
                .expect("valid v11 manifold game");
                if dummy_deck.is_none() {
                    dummy_deck = Some(Arc::clone(&st.cards));
                }
                let feat = encode_state(&st);
                if feat[5] > 2.01 {
                    col5_high += 1;
                }
                if feat[51] > 0.5 {
                    col51_self_or_perim += 1;
                }
            }
        }

        // 80% Open / 10% PM18 / 10% PM9
        assert!((3800..=4200).contains(&board_open), "Open board skew: {board_open}");
        assert!((380..=620).contains(&board_pm18), "PM18 board skew: {board_pm18}");
        assert!((380..=620).contains(&board_pm9), "PM9 board skew: {board_pm9}");
        assert_eq!(incoherent_hits, 0, "0-pt void + optional-swap must be skipped in v11");

        // Balanced stratified equal-per-axis assertions
        for c in to_counts {
            assert!((1450..=1900).contains(&c), "turn_order imbalance: {to_counts:?}");
        }
        for c in hz_counts {
            assert!((1050..=1450).contains(&c), "hazards imbalance: {hz_counts:?}");
        }
        for c in cmd_counts {
            assert!((820..=1180).contains(&c), "command imbalance: {cmd_counts:?}");
        }
        for c in sanc_slot_counts {
            assert!((1450..=1900).contains(&c), "sanctuary_slot imbalance: {sanc_slot_counts:?}");
        }
        for c in sanc_mode_counts {
            assert!((520..=820).contains(&c), "sanctuary_mode imbalance (all 5 modes!): {sanc_mode_counts:?}");
        }
        for c in luck_counts {
            assert!((1050..=1450).contains(&c), "luck imbalance: {luck_counts:?}");
        }
        assert!((2250..=2750).contains(&optional_power_hits), "optional_power: {optional_power_hits}");
        assert!((3000..=3650).contains(&fresh_hex_hits), "fresh_hex: {fresh_hex_hits}");
        assert!(goal_swap_hits >= 650, "goal_swap under-sampled: {goal_swap_hits}");
        assert!((2250..=2750).contains(&no_reshuffle_hits), "no_reshuffle: {no_reshuffle_hits}");
        // SuddenDeathOnly (50% of games) is capped at <=26 by single-deck supply; Reshuffle 2P/3P carries T=31..38
        assert!(col5_high >= 20, "Encoder col 5 (target > 30) under-represented: {col5_high}");
        assert!(col51_self_or_perim >= 60, "Encoder col 51 (SelfOrPerimeter) under-represented: {col51_self_or_perim}");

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
        assert!(open_t_max[2] >= 36, "2P 5-step max target too low: {}", open_t_max[2]);
    }
}
