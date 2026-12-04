use crate::model::FastNet;
use labyrinth_ai::encoder::{
    encode_actions, encode_state, get_candidate_actions, ACTION_DIM, MAX_CANDIDATE_ACTIONS,
    MAX_PLAYERS, STATE_DIM,
};
use labyrinth_ai::fast_net::{f16_to_f32, f32_to_f16};
use labyrinth_ai::heuristic::{choose_ai_action, AiDifficulty};
use labyrinth_ai::mcts::{abs_to_ego, run_mcts, terminal_outcome, MctsConfig};
use labyrinth_deck::{
    generate_deck, hash_seed, next_rng, shuffle_in_place, DeckGenerationConfig, DeckSpec,
    RoleCandidate,
};
use labyrinth_rules::engine::{apply_action_mut, create_game, get_acting_player_index};
use labyrinth_rules::types::{
    resolve_deck_cards, CardDef, CommandController, ConnectivityMode, DeadlockMode,
    DeckExhaustionMode, GamePhase, GameState, PlacementOverflowMode, PlayerId, Power,
    PowerChainMode, RulesetConfig, StealthScoring, VoidOnEmptyDeck,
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
}

impl Default for SelfPlayConfig {
    fn default() -> Self {
        Self {
            games_per_round: 320,
            fast_sims: 24,
            full_sims: 160,
            full_prob: 0.25,
            max_steps_per_game: 1800,
            temp_drop_turn: 22,
            canonical_prob: 0.35,
            rule_variant_prob: 0.35,
            league_prob: 0.20,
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

/// Full-flexibility domain randomization across all known dimensions:
/// - `canonical_prob` (35%): Canonical Flat-7 (`2P–6P`, 16 powers, Open Table, `reshuffle-then-sudden-death`)
/// - `rule_variant_prob` (35%): All `RulesetConfig` dimensions (`targets 7..13`, Infinite Play Mat,
///   all 6 exhaustion modes, all 3 connectivity modes, Skyscraper, `steps_per_move` 4..6, scoring deltas,
///   `PowerChainMode`, `StealthScoring`, `CommandController`, `reorient_must_flip`, `command_can_win_on_other_turn`)
/// - remaining (30%): Arbitrary power subsets (`10..=15` powers) + optional `disabled_powers` + ruleset mix!
pub fn sample_generalist_game_spec(
    round: usize,
    game_idx: usize,
    canonical_prob: f64,
    rule_variant_prob: f64,
) -> GameSpec {
    let seed = format!("az3-r{round}-g{game_idx}");
    let mut rng = hash_seed(&format!("spec:{seed}"));
    let mut draw = || -> f64 {
        let (ns, r) = next_rng(rng);
        rng = ns;
        r
    };

    // Cover 2P..6P thoroughly with slight focus on 2P/3P/4P
    let r_p = draw();
    let player_count = if r_p < 0.25 {
        2
    } else if r_p < 0.49 {
        3
    } else if r_p < 0.72 {
        4
    } else if r_p < 0.87 {
        5
    } else {
        6
    };

    let bucket = draw();
    if bucket < canonical_prob {
        return GameSpec {
            seed,
            player_count,
            target_points: 7,
            ruleset: RulesetConfig::canonical(),
            power_subset: None,
        };
    }

    let is_power_subset_bucket = bucket >= canonical_prob + rule_variant_prob;

    // Sample ruleset variations across all known RulesetConfig axes
    let targets = [7i16, 7, 7, 8, 9, 10, 11, 13];
    let target_points = targets[(draw() * targets.len() as f64).floor() as usize];

    let r_mode = draw();
    let mut ruleset = if r_mode < 0.26 {
        RulesetConfig::infinite_playmat()
    } else if r_mode < 0.44 {
        let mut r = RulesetConfig::canonical();
        r.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;
        r
    } else if r_mode < 0.58 {
        let mut r = RulesetConfig::canonical();
        r.deck_exhaustion_mode = DeckExhaustionMode::ArmageddonOnly;
        r
    } else if r_mode < 0.68 {
        let mut r = RulesetConfig::canonical();
        r.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOrArmageddon;
        r
    } else if r_mode < 0.76 {
        let mut r = RulesetConfig::canonical();
        r.deck_exhaustion_mode = DeckExhaustionMode::NoReshuffleDraw;
        r
    } else if r_mode < 0.84 {
        let mut r = RulesetConfig::canonical();
        r.deck_exhaustion_mode = DeckExhaustionMode::ReshuffleDiscard;
        r
    } else {
        RulesetConfig::canonical()
    };

    let r_conn = draw();
    if r_conn < 0.16 {
        ruleset.connectivity_mode = ConnectivityMode::AllCards;
    } else if r_conn < 0.24 {
        ruleset.connectivity_mode = ConnectivityMode::SingleComponent;
    }

    if !ruleset.infinite_playmat && draw() < 0.14 {
        ruleset.board_radius_limit = Some(3);
        ruleset.placement_overflow_mode = PlacementOverflowMode::Stack;
    }

    if draw() < 0.18 {
        ruleset.allow_negative_scores = true;
    }
    if draw() < 0.18 {
        let steps_choices = [4u8, 6u8];
        ruleset.steps_per_move = steps_choices[(draw() * 2.0).floor() as usize];
    }
    if draw() < 0.12 {
        ruleset.match_points = 2;
        ruleset.mismatch_points = -1;
    }
    if draw() < 0.15 {
        ruleset.dead_end_penalty = 0;
    }
    if draw() < 0.14 {
        ruleset.power_chain_mode = if draw() < 0.5 {
            PowerChainMode::NoRepeatSource
        } else {
            PowerChainMode::MaxDepth
        };
    }
    if draw() < 0.14 {
        ruleset.stealth_scoring = StealthScoring::DestinationOnly;
    }
    if draw() < 0.12 {
        ruleset.command_controller = CommandController::TargetPlayer;
    }
    if draw() < 0.12 {
        ruleset.reorient_must_flip = true;
    }
    if draw() < 0.12 {
        ruleset.command_can_win_on_other_turn = false;
    }
    if draw() < 0.10 {
        ruleset.deadlock_mode = DeadlockMode::FallbackPlace;
    }
    if draw() < 0.10 {
        ruleset.void_on_empty_deck = if draw() < 0.5 {
            VoidOnEmptyDeck::DrawDiscard
        } else {
            VoidOnEmptyDeck::NoGoal
        };
    }

    let power_subset = if is_power_subset_bucket {
        // Sample 10..=15 powers (10 powers = 45 cards, 12 = 66, 14 = 91, 15 = 105)
        // Ensure enough cards for initial hands + setup (player_count * 5 + 15 <= M)
        let min_k = if player_count >= 5 { 11usize } else { 10usize };
        let k = min_k + ((draw() * ((16 - min_k) as f64)).floor() as usize);
        let mut all_p = Power::ALL.to_vec();
        shuffle_in_place(&mut all_p, &mut rng);
        all_p.truncate(k.clamp(min_k, 15));
        Some(all_p)
    } else if draw() < 0.10 {
        // Also occasionally disable 1..=2 powers on a full 16-power deck
        let p1 = Power::ALL[(draw() * 16.0).floor() as usize];
        ruleset.disabled_powers_mask |= p1.bit();
        if draw() < 0.5 {
            let p2 = Power::ALL[(draw() * 16.0).floor() as usize];
            ruleset.disabled_powers_mask |= p2.bit();
        }
        None
    } else {
        None
    };

    GameSpec {
        seed,
        player_count,
        target_points,
        ruleset,
        power_subset,
    }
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

/// Runs a full parallel batch of generalist self-play games across all CPU cores using Rayon!
/// Supports KataGo playout-cap randomization and league opponents from past rounds.
pub fn run_self_play_batch(
    net: &FastNet,
    league: &[FastNet],
    round: usize,
    cfg: &SelfPlayConfig,
) -> SelfPlayStats {
    let specs: Vec<GameSpec> = (0..cfg.games_per_round)
        .map(|g| sample_generalist_game_spec(round, g, cfg.canonical_prob, cfg.rule_variant_prob))
        .collect();

    let per_game: Vec<(Vec<TrainingSample>, usize, bool, u32, bool)> = specs
        .into_par_iter()
        .enumerate()
        .map(|(g_idx, spec)| play_one_self_play_game(net, league, round, g_idx, &spec, cfg))
        .collect();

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

fn play_one_self_play_game(
    net: &FastNet,
    league: &[FastNet],
    round: usize,
    game_idx: usize,
    spec: &GameSpec,
    cfg: &SelfPlayConfig,
) -> (Vec<TrainingSample>, usize, bool, u32, bool) {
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
    );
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

    struct PendingRec {
        state_feat: [f32; STATE_DIM],
        action_feats: Vec<[f32; ACTION_DIM]>,
        visit_policy: Vec<f32>,
        policy_weight: f32,
        actor: PlayerId,
        turn: u32,
    }

    let mut trajectory: Vec<PendingRec> = Vec::with_capacity(128);
    let mut full_policy_count = 0usize;
    let mut steps = 0usize;

    while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < cfg.max_steps_per_game {
        let actor = get_acting_player_index(&state).unwrap();
        let is_current_actor = league_opp.is_none() || actor == current_seat;
        let seat_net = if is_current_actor {
            net
        } else {
            league_opp.unwrap()
        };

        // KataGo Playout Cap Randomization:
        // Only record policy targets on full-search moves from the current model!
        let (ns_cap, r_cap) = next_rng(rng_state);
        rng_state = ns_cap;
        let is_full_search = is_current_actor && r_cap < cfg.full_prob;

        let temperature = if state.turn < cfg.temp_drop_turn {
            1.0
        } else {
            0.12
        };
        let mcts_cfg = MctsConfig {
            simulations: if is_full_search {
                cfg.full_sims
            } else {
                cfg.fast_sims
            },
            determinizations: 1,
            c_puct: 1.5,
            dirichlet_alpha: 0.35,
            dirichlet_eps: if is_full_search { 0.25 } else { 0.0 },
            temperature,
        };
        let sr = run_mcts(&state, seat_net, &mcts_cfg, &mut rng_state);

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
                policy_weight: pw,
                actor: sr.root_actor,
                turn: state.turn,
            });
        }

        apply_action_mut(&mut state, sr.chosen_action).expect("MCTS action must be legal");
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

    let samples: Vec<TrainingSample> = trajectory
        .into_iter()
        .map(|rec| TrainingSample {
            state_feat: rec.state_feat,
            action_feats: rec.action_feats,
            visit_policy: rec.visit_policy,
            policy_weight: rec.policy_weight,
            ego_value_target: abs_to_ego(&abs_outcome, rec.actor, n),
            ego_margin_target: abs_to_ego(&abs_margins, rec.actor, n),
            rem_turns_target: ((final_turn.saturating_sub(rec.turn) as f32) / 80.0).clamp(0.0, 2.0),
            player_count: n,
        })
        .collect();

    (
        samples,
        full_policy_count,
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
    );
    let mut rng_state = hash_seed(&format!("sl:{}", spec.seed));

    struct PendingRec {
        state_feat: [f32; STATE_DIM],
        action_feats: Vec<[f32; ACTION_DIM]>,
        visit_policy: Vec<f32>,
        actor: PlayerId,
        turn: u32,
    }

    let mut trajectory: Vec<PendingRec> = Vec::with_capacity(128);
    let mut steps = 0usize;

    while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 2000 {
        let actor = get_acting_player_index(&state).unwrap();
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

    let samples: Vec<TrainingSample> = trajectory
        .into_iter()
        .map(|rec| TrainingSample {
            state_feat: rec.state_feat,
            action_feats: rec.action_feats,
            visit_policy: rec.visit_policy,
            policy_weight: 1.0,
            ego_value_target: abs_to_ego(&abs_outcome, rec.actor, n),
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

// --- Compact binary replay buffer persistence for resumable Round 0 -> Round 10+ training ---

const REPLAY_MAGIC: &[u8; 4] = b"LRB2";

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
            "Invalid LRB2 replay buffer header",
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
