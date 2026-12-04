use labyrinth_ai::encoder::{
    ACTION_DIM, MAX_CANDIDATE_ACTIONS, MAX_PLAYERS, STATE_DIM, encode_actions, encode_state,
    get_candidate_actions,
};
use labyrinth_ai::mcts::{MctsConfig, abs_to_ego, run_mcts, terminal_outcome};
use crate::model::FastNet;
use labyrinth_deck::{hash_seed, next_rng};
use labyrinth_rules::engine::{apply_action_mut, create_game, get_acting_player_index};
use labyrinth_ai::heuristic::{AiDifficulty, choose_ai_action};
use labyrinth_rules::types::{
    ConnectivityMode, DeckExhaustionMode, GamePhase, PlayerId, RulesetConfig,
};
use rayon::prelude::*;

#[derive(Clone)]
pub struct TrainingSample {
    pub state_feat: [f32; STATE_DIM],
    pub action_feats: Vec<[f32; ACTION_DIM]>,
    pub visit_policy: Vec<f32>,
    pub ego_value_target: [f32; MAX_PLAYERS],
    pub player_count: usize,
}

#[derive(Debug, Clone)]
pub struct SelfPlayConfig {
    pub games_per_iter: usize,
    pub mcts_sims: usize,
    pub max_steps_per_game: usize,
    pub temp_drop_turn: u32,
    pub canonical_prob: f64,
}

impl Default for SelfPlayConfig {
    fn default() -> Self {
        Self {
            games_per_iter: 48,
            mcts_sims: 32,
            max_steps_per_game: 1800,
            temp_drop_turn: 20,
            canonical_prob: 0.50,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GameSpec {
    pub seed: String,
    pub player_count: usize,
    pub target_points: i16,
    pub ruleset: RulesetConfig,
}

/// Samples a domain-randomized game configuration:
/// - 50% Canonical Flat-7 (`reshuffle-then-sudden-death`, Open Table, 2P..6P)
/// - 50% Generalist variations (Infinite Play Mat with 6 corner voids, SuddenDeathOnly,
///   ArmageddonOnly, AllCards connectivity, targets 7..=13, 2P..6P).
pub fn sample_generalist_game_spec(iter: usize, game_idx: usize, canonical_prob: f64) -> GameSpec {
    let seed = format!("az-i{iter}-g{game_idx}");
    let mut rng = hash_seed(&format!("spec:{seed}"));
    let mut draw = || -> f64 {
        let (ns, r) = next_rng(rng);
        rng = ns;
        r
    };

    // Slightly favor 2P, 3P, 4P while covering 5P & 6P thoroughly
    let r_p = draw();
    let player_count = if r_p < 0.26 {
        2
    } else if r_p < 0.50 {
        3
    } else if r_p < 0.72 {
        4
    } else if r_p < 0.87 {
        5
    } else {
        6
    };

    if draw() < canonical_prob {
        return GameSpec {
            seed,
            player_count,
            target_points: 7,
            ruleset: RulesetConfig::canonical(),
        };
    }

    // Domain-randomized variant (always target >= 7)
    let targets = [7i16, 7, 8, 9, 10, 11, 13];
    let target_points = targets[(draw() * targets.len() as f64).floor() as usize];

    let r_mode = draw();
    let mut ruleset = if r_mode < 0.35 {
        RulesetConfig::infinite_playmat()
    } else if r_mode < 0.65 {
        let mut r = RulesetConfig::canonical();
        r.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;
        r
    } else if r_mode < 0.85 {
        let mut r = RulesetConfig::canonical();
        r.deck_exhaustion_mode = DeckExhaustionMode::ArmageddonOnly;
        r
    } else {
        RulesetConfig::canonical()
    };

    if draw() < 0.20 {
        ruleset.connectivity_mode = ConnectivityMode::AllCards;
    }
    if draw() < 0.15 {
        ruleset.allow_negative_scores = true;
    }

    GameSpec {
        seed,
        player_count,
        target_points,
        ruleset,
    }
}

pub struct SelfPlayStats {
    pub games: usize,
    pub completed: usize,
    pub samples: Vec<TrainingSample>,
    pub avg_turns: f32,
    pub sd_rate: f32,
}

/// Runs a full parallel batch of generalist self-play games across all CPU cores using Rayon!
pub fn run_self_play_batch(
    net: &FastNet,
    iter: usize,
    cfg: &SelfPlayConfig,
) -> SelfPlayStats {
    let specs: Vec<GameSpec> = (0..cfg.games_per_iter)
        .map(|g| sample_generalist_game_spec(iter, g, cfg.canonical_prob))
        .collect();

    let per_game: Vec<(Vec<TrainingSample>, bool, u32, bool)> = specs
        .into_par_iter()
        .map(|spec| play_one_self_play_game(net, &spec, cfg))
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

    let denom = completed.max(1) as f32;
    SelfPlayStats {
        games: cfg.games_per_iter,
        completed,
        samples: all_samples,
        avg_turns: (turn_sum as f32) / denom,
        sd_rate: (sd_count as f32) / denom,
    }
}

fn play_one_self_play_game(
    net: &FastNet,
    spec: &GameSpec,
    cfg: &SelfPlayConfig,
) -> (Vec<TrainingSample>, bool, u32, bool) {
    let mut state = create_game(
        &spec.seed,
        spec.player_count,
        spec.target_points,
        spec.ruleset.clone(),
        None,
    );
    let mut rng_state = hash_seed(&format!("mcts:{}", spec.seed));

    struct PendingRec {
        state_feat: [f32; STATE_DIM],
        action_feats: Vec<[f32; ACTION_DIM]>,
        visit_policy: Vec<f32>,
        actor: PlayerId,
    }

    let mut trajectory: Vec<PendingRec> = Vec::with_capacity(128);
    let mut steps = 0usize;

    while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < cfg.max_steps_per_game {
        let temperature = if state.turn < cfg.temp_drop_turn {
            1.0
        } else {
            0.15
        };
        let mcts_cfg = MctsConfig {
            simulations: cfg.mcts_sims,
            c_puct: 1.5,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.25,
            temperature,
        };
        let sr = run_mcts(&state, net, &mcts_cfg, &mut rng_state);

        // Only record non-trivial decision points (2+ legal actions)
        if sr.action_feats.len() >= 2 {
            trajectory.push(PendingRec {
                state_feat: sr.state_feat,
                action_feats: sr.action_feats,
                visit_policy: sr.visit_policy,
                actor: sr.root_actor,
            });
        }

        apply_action_mut(&mut state, sr.chosen_action).expect("MCTS action must be legal");
        steps += 1;
    }

    let n = state.players.len();
    let (finished, abs_outcome) = if let Some(tv) = terminal_outcome(&state) {
        (true, tv)
    } else {
        // Fallback score-based soft outcome if a Playmat game hits max_steps_per_game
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
            ego_value_target: abs_to_ego(&abs_outcome, rec.actor, n),
            player_count: n,
        })
        .collect();

    (
        samples,
        finished,
        state.turn,
        state.telemetry.sudden_death_triggered,
    )
}

/// Generates supervised warm-start games (AlphaGo SL phase) using Stage-1 `Hard` AI across
/// the exact same domain-randomized generalist distribution (`2P..6P`, Flat-7 & targets 7..13,
/// Open Table & Infinite Play Mat).
pub fn run_expert_warmstart_batch(games: usize, canonical_prob: f64) -> SelfPlayStats {
    let specs: Vec<GameSpec> = (0..games)
        .map(|g| sample_generalist_game_spec(999_000, g, canonical_prob))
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

    let denom = completed.max(1) as f32;
    SelfPlayStats {
        games,
        completed,
        samples: all_samples,
        avg_turns: (turn_sum as f32) / denom,
        sd_rate: (sd_count as f32) / denom,
    }
}

fn play_one_expert_game(spec: &GameSpec) -> (Vec<TrainingSample>, bool, u32, bool) {
    let mut state = create_game(
        &spec.seed,
        spec.player_count,
        spec.target_points,
        spec.ruleset.clone(),
        None,
    );
    let mut rng_state = hash_seed(&format!("sl:{}", spec.seed));

    struct PendingRec {
        state_feat: [f32; STATE_DIM],
        action_feats: Vec<[f32; ACTION_DIM]>,
        visit_policy: Vec<f32>,
        actor: PlayerId,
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
            } else {
                if cand.len() >= MAX_CANDIDATE_ACTIONS {
                    cand[MAX_CANDIDATE_ACTIONS - 1] = expert;
                    MAX_CANDIDATE_ACTIONS - 1
                } else {
                    cand.push(expert);
                    cand.len() - 1
                }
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
            });
            expert
        };

        apply_action_mut(&mut state, chosen).expect("expert action legal");
        steps += 1;
    }

    let n = state.players.len();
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
            ego_value_target: abs_to_ego(&abs_outcome, rec.actor, n),
            player_count: n,
        })
        .collect();

    (
        samples,
        finished,
        state.turn,
        state.telemetry.sudden_death_triggered,
    )
}
