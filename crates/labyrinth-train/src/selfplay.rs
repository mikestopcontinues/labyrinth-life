use crate::model::FastNet;
use labyrinth_ai::encoder::{
    encode_actions, encode_state, get_candidate_actions, ACTION_DIM, MAX_CANDIDATE_ACTIONS,
    MAX_PLAYERS, STATE_DIM,
};
use labyrinth_ai::fast_net::{f16_to_f32, f32_to_f16};
use labyrinth_ai::heuristic::{choose_ai_action, AiDifficulty};
use labyrinth_ai::mcts::{
    abs_to_ego, run_mcts_with_session, terminal_outcome, MctsConfig, MctsSession,
};
use labyrinth_deck::{
    generate_deck, hash_seed, next_rng, shuffle_in_place, DeckGenerationConfig, DeckSpec,
    RoleCandidate,
};
use labyrinth_rules::engine::{apply_action_mut, create_game, get_acting_player_index};
use labyrinth_rules::types::{
    resolve_deck_cards, BoardModifyScope, CardDef, CommandController, ConnectivityMode,
    DeadlockMode, DeckExhaustionMode, GamePhase, GameState, PlacementOverflowMode, PlayerId, Power,
    PowerChainMode, RulesetConfig, StealthScoring, TurnOrderMode, VoidOnEmptyDeck,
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
            use_gumbel: false,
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
    let seed = format!("az4-r{round}-g{game_idx}");
    let mut rng = hash_seed(&format!("spec:{seed}"));
    let mut draw = || -> f64 {
        let (ns, r) = next_rng(rng);
        rng = ns;
        r
    };

    // Equal 2P..6P coverage (20% each) so 5P & 6P tables get full representation!
    let player_count = 2 + ((draw() * 5.0).floor() as usize).min(4);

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

    // 15% clean single-variant spotlights so every extended mechanic gets crisp, unentangled
    // gradient signal alongside full multi-axis randomized games!
    if !is_power_subset_bucket && draw() < 0.36 {
        let spot = (draw() * 7.0).floor() as usize;
        let mut r = RulesetConfig::canonical();
        let mut tp = 7i16;
        match spot {
            0 => r.turn_order_mode = TurnOrderMode::ChoicePerTurn,
            1 => r.turn_order_mode = TurnOrderMode::PlayThenMove,
            2 => r.board_modify_scope = BoardModifyScope::AdjacentToAnyPlayer,
            3 => {
                r.avatar_single_power_goal = true;
                r.avatar_ability_charges = 1;
                tp = 7;
            }
            4 => r.sabotage_cooldown_turns = 1,
            5 => r = RulesetConfig::infinite_playmat(),
            _ => {
                r.match_points = 3;
                r.mismatch_points = 0;
                r.void_points = -1;
                tp = 9;
            }
        }
        return GameSpec {
            seed,
            player_count,
            target_points: tp,
            ruleset: r,
            power_subset: None,
        };
    }

    // Sample ruleset variations across ALL known & extended v4 RulesetConfig axes
    let targets = if player_count >= 5 {
        [5i16, 6, 7, 7, 7, 8, 9, 9, 10, 11]
    } else {
        [5i16, 6, 7, 7, 7, 8, 9, 11, 13, 15]
    };
    let mut target_points = targets[(draw() * targets.len() as f64).floor() as usize];

    let r_mode = draw();
    let mut ruleset = if r_mode < 0.24 {
        RulesetConfig::infinite_playmat()
    } else if r_mode < 0.40 {
        let mut r = RulesetConfig::canonical();
        r.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;
        r
    } else if r_mode < 0.52 {
        let mut r = RulesetConfig::canonical();
        r.deck_exhaustion_mode = DeckExhaustionMode::ArmageddonOnly;
        r
    } else if r_mode < 0.62 {
        let mut r = RulesetConfig::canonical();
        r.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOrArmageddon;
        r
    } else if r_mode < 0.70 {
        let mut r = RulesetConfig::canonical();
        r.deck_exhaustion_mode = DeckExhaustionMode::NoReshuffleDraw;
        r
    } else if r_mode < 0.78 {
        let mut r = RulesetConfig::canonical();
        r.deck_exhaustion_mode = DeckExhaustionMode::ReshuffleDiscard;
        r
    } else {
        RulesetConfig::canonical()
    };

    // Extended v4 mechanics: turn action ordering, adjacency scope, avatars, sabotage cooldown, scoring
    let r_to = draw();
    if r_to < 0.20 {
        ruleset.turn_order_mode = TurnOrderMode::PlayThenMove;
    } else if r_to < 0.42 {
        ruleset.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    }

    let r_scope = draw();
    if r_scope < 0.22 {
        ruleset.board_modify_scope = BoardModifyScope::AdjacentToAnyPlayer;
    } else if r_scope < 0.34 {
        ruleset.board_modify_scope = BoardModifyScope::AdjacentToSelf;
    }
    if draw() < 0.16 {
        ruleset.placement_scope = BoardModifyScope::AdjacentToAnyPlayer;
    }

    if draw() < 0.26 {
        ruleset.avatar_single_power_goal = true;
        ruleset.avatar_ability_charges = if draw() < 0.7 { 1 } else { 2 };
    } else if draw() < 0.16 {
        ruleset.avatar_ability_charges = 1;
    }

    if draw() < 0.22 {
        ruleset.sabotage_cooldown_turns = if draw() < 0.65 { 1 } else { 2 };
    }

    let r_conn = draw();
    if r_conn < 0.14 {
        ruleset.connectivity_mode = ConnectivityMode::AllCards;
    } else if r_conn < 0.18 {
        ruleset.connectivity_mode = ConnectivityMode::SingleComponent;
    }

    if !ruleset.infinite_playmat && draw() < 0.16 {
        ruleset.board_radius_limit = Some(if draw() < 0.4 { 2 } else { 3 });
        ruleset.placement_overflow_mode = if draw() < 0.5 {
            PlacementOverflowMode::Stack
        } else {
            PlacementOverflowMode::ReplaceToDiscard
        };
    }

    if draw() < 0.20 {
        ruleset.allow_negative_scores = true;
    }
    if draw() < 0.28 {
        let steps_choices = [3u8, 4u8, 5u8, 6u8];
        ruleset.steps_per_move = steps_choices[(draw() * 4.0).floor() as usize];
    }
    if draw() < 0.22 {
        let p_steps = [3u8, 4u8, 5u8, 6u8];
        ruleset.gusto_steps = p_steps[(draw() * 4.0).floor() as usize];
        ruleset.command_steps = p_steps[(draw() * 4.0).floor() as usize];
    }
    if draw() < 0.24 {
        let match_opts = [1i16, 2, 3];
        let mis_opts = [0i16, -1, -2];
        ruleset.match_points = match_opts[(draw() * 3.0).floor() as usize];
        ruleset.mismatch_points = mis_opts[(draw() * 3.0).floor() as usize];
        // Keep scoring playable (avoid impossible negative-EV grinds where match < |mismatch|)
        if ruleset.match_points + ruleset.mismatch_points < 0 {
            ruleset.mismatch_points = -ruleset.match_points;
        }
    }
    if ruleset.avatar_single_power_goal {
        // Single-power avatar goals match half as often; keep match >= 2, mismatch >= -1, target <= 7
        ruleset.match_points = ruleset.match_points.max(2);
        ruleset.mismatch_points = ruleset.mismatch_points.max(-1);
        target_points = target_points.min(7);
    }
    if draw() < 0.20 {
        let dep = [0i16, -1, -2];
        ruleset.dead_end_penalty = dep[(draw() * 3.0).floor() as usize];
    }
    if draw() < 0.18 {
        let vp = [-1i16, 0, 1];
        ruleset.void_points = vp[(draw() * 3.0).floor() as usize];
    }
    if draw() < 0.22 {
        let hs = [3u8, 4u8, 5u8, 6u8];
        let picked_hs = hs[(draw() * 4.0).floor() as usize];
        // Keep initial hand safe for smaller subset decks
        ruleset.initial_hand_size = if is_power_subset_bucket {
            picked_hs.min(5)
        } else {
            picked_hs
        };
    }
    if draw() < 0.18 {
        let ld = [2u8, 3, 4, 5];
        ruleset.luck_draw_count = ld[(draw() * 4.0).floor() as usize];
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
        ruleset.reorient_must_flip = false;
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
        // Include dedicated low-sabotage/sabotage-free subsets + arbitrary 9..=15 power decks!
        let min_k = if player_count >= 5 { 11usize } else { 9usize };
        if draw() < 0.25 && player_count <= 4 {
            // Sabotage-free (all 9 non-sabotage powers + 0..3 extra)
            let mut non_sab: Vec<Power> = Power::ALL
                .iter()
                .copied()
                .filter(|p| !p.is_sabotage())
                .collect();
            let mut sab: Vec<Power> = Power::ALL
                .iter()
                .copied()
                .filter(|p| p.is_sabotage())
                .collect();
            let extra = ((draw() * 3.0).floor() as usize).min(sab.len());
            shuffle_in_place(&mut sab, &mut rng);
            non_sab.extend_from_slice(&sab[..extra]);
            Some(non_sab)
        } else {
            let k = min_k + ((draw() * ((16 - min_k) as f64)).floor() as usize);
            let mut all_p = Power::ALL.to_vec();
            shuffle_in_place(&mut all_p, &mut rng);
            all_p.truncate(k.clamp(min_k, 15));
            Some(all_p)
        }
    } else if draw() < 0.15 {
        // Also occasionally disable 1..=3 powers on a full 16-power deck
        let cnt = 1 + ((draw() * 3.0).floor() as usize).min(2);
        for _ in 0..cnt {
            let p = Power::ALL[(draw() * 16.0).floor() as usize];
            ruleset.disabled_powers_mask |= p.bit();
        }
        None
    } else {
        None
    };

    // Guard deck size vs initial hand size for safety (need >= player_count * hand + 6 cards)
    if let Some(ref sub) = power_subset {
        let deck_cards = sub.len() * (sub.len() - 1) / 2;
        let max_hand = ((deck_cards.saturating_sub(8)) / player_count).clamp(3, 6) as u8;
        if ruleset.initial_hand_size > max_hand {
            ruleset.initial_hand_size = max_hand;
        }
    }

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

/// Runs a full parallel batch of generalist self-play games across all CPU cores using Rayon!
/// Uses LPT (Longest-Processing-Time-First) scheduling to eliminate tail-core stragglers.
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
    // Schedule heaviest SingleComponent/AllCards + 5P/6P games first so short 2P games pack the Rayon tail evenly!
    specs.sort_by(|a, b| {
        let cm = |c: ConnectivityMode| match c {
            ConnectivityMode::SingleComponent => 4,
            ConnectivityMode::AllCards => 2,
            ConnectivityMode::TouchedOnly => 1,
        };
        let sa = cm(a.1.ruleset.connectivity_mode) * (a.1.player_count as i32) * (a.1.target_points as i32);
        let sb = cm(b.1.ruleset.connectivity_mode) * (b.1.player_count as i32) * (b.1.target_points as i32);
        sb.cmp(&sa)
    });

    let done_cnt = std::sync::atomic::AtomicUsize::new(0);
    let total_games = specs.len();

    let per_game: Vec<(Vec<TrainingSample>, usize, bool, u32, bool)> = specs
        .into_par_iter()
        .map(|(g_idx, spec)| {
            let t0 = std::time::Instant::now();
            let res = play_one_self_play_game(net, league, round, g_idx, &spec, cfg);
            let secs = t0.elapsed().as_secs_f32();
            if secs > 25.0 {
                println!(
                    "    [slow-game {:.1}s] g={} {}P T={} conn={:?} to={:?} av={} steps_fin={} turns={}",
                    secs,
                    g_idx,
                    spec.player_count,
                    spec.target_points,
                    spec.ruleset.connectivity_mode,
                    spec.ruleset.turn_order_mode,
                    spec.ruleset.avatar_single_power_goal,
                    res.2,
                    res.3
                );
            }
            let d = done_cnt.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if total_games >= 60 && (d % (total_games / 4).max(1) == 0 || d == total_games) {
                println!("    [self-play R{:02}] {d}/{total_games} games done", round);
            }
            res
        })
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
        root_value: [f32; MAX_PLAYERS],
        policy_weight: f32,
        actor: PlayerId,
        turn: u32,
    }

    let mut trajectory: Vec<PendingRec> = Vec::with_capacity(128);
    let mut full_policy_count = 0usize;
    let mut steps = 0usize;
    let mut session = MctsSession::new();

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
            use_gumbel: cfg.use_gumbel && is_full_search,
            gumbel_top_k: cfg.gumbel_top_k,
            gumbel_noise: true,
            prune_policy_target: is_full_search && !cfg.use_gumbel,
        };
        let sr = run_mcts_with_session(&state, seat_net, &mcts_cfg, &mut rng_state, Some(&mut session));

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
        .map(|rec| {
            let z_ego = abs_to_ego(&abs_outcome, rec.actor, n);
            let mut blended = [0.0f32; MAX_PLAYERS];
            let unif = 1.0 / (n as f32);
            // TD-lambda value bootstrapping + mild label smoothing prevents value overconfidence
            // (|V-0.5| saturation) while dramatically reducing 3P..6P outcome variance!
            let (q_mix, smooth) = if rec.policy_weight > 0.5 {
                (0.25f32, 0.04f32)
            } else {
                (0.10f32, 0.06f32)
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

const REPLAY_MAGIC: &[u8; 4] = b"LRB3";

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
