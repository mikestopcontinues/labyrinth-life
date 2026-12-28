#![allow(clippy::too_many_arguments)]

#[cfg(any(feature = "metal-train", test))]
use super::SoloSelfPlayConfig;
use super::sampler::sample_solo_v7_config;
use super::{SOLO_V7_ARCHETYPE_COUNT, SoloSelfPlayBatch, SoloTrainingSample};
use anyhow::Result;
use lablife_core::DeckGenerationConfig;
use lablife_rules::types::{CardDef, default_canonical_deck};
use lablife_solo::engine::{apply_action_mut, create_solo_game, get_legal_actions};
use lablife_solo::types::{SoloOutcome, SoloPhase, SplitMix64};
use lablife_solo_ai::{
    ACTION_DIM, INPUT_DIM, MAX_CANDIDATE_ACTIONS, SoloAgentConfig, SoloAgentTier,
    choose_action_with_policy_with_legal, choose_action_with_q_policy_sims_with_legal,
    encode_solo_input_with_rule_feat, encode_solo_rule_features,
    encode_solo_state_and_actions_into, evaluate_state_lexicographic, is_progress_value,
};
#[cfg(any(feature = "metal-train", test))]
use lablife_solo_ai::{
    SoloFastNet, SoloFastWorkspace, SoloFeatureRecording, SoloGumbelConfig,
    run_solo_gumbel_mcts_with_cache,
};
use rayon::prelude::*;
use std::sync::Arc;

const MAX_FULL_PER_GAME: usize = 24;
const MAX_LARGE_FULL_PER_GAME: usize = 14;
const MAX_FAST_PER_GAME: usize = 12;
const MAX_OFFPOLICY_PER_GAME: usize = 12;

struct PendingRec {
    input_feat: [f32; INPUT_DIM],
    action_feats: Vec<[f32; ACTION_DIM]>,
    policy_target: Vec<f32>,
    policy_weight: f32,
    root_pwin: f32,
    turn: u32,
}

fn finalize_game_records(
    pending: Vec<PendingRec>,
    final_turn: u32,
    z_term: f32,
    won_01: f32,
    final_prog: f32,
    arch_idx: u8,
    max_fast_cap: usize,
) -> Vec<SoloTrainingSample> {
    let mut full_recs = Vec::new();
    let mut fast_recs = Vec::new();
    for r in pending {
        if r.policy_weight > 0.5 {
            full_recs.push(r);
        } else {
            fast_recs.push(r);
        }
    }

    let mut out = Vec::with_capacity(MAX_FULL_PER_GAME + max_fast_cap);
    let mut push_spaced = |recs: Vec<PendingRec>, cap: usize| {
        if recs.is_empty() || cap == 0 {
            return;
        }
        let n = recs.len();
        if n <= cap {
            for r in recs {
                out.push(SoloTrainingSample {
                    input_feat: r.input_feat,
                    action_feats: r.action_feats,
                    policy_target: r.policy_target,
                    policy_weight: r.policy_weight,
                    z_target: z_term,
                    win_target: won_01,
                    root_pwin: r.root_pwin.clamp(0.02, 0.98),
                    prog_target: final_prog,
                    rem_turns_target: (final_turn.saturating_sub(r.turn) as f32 / 30.0)
                        .clamp(0.0, 2.0),
                    archetype_idx: arch_idx,
                });
            }
        } else {
            let mut idx_map = vec![false; n];
            for k in 0..cap {
                let i = (k * n) / cap;
                idx_map[i] = true;
            }
            for (i, r) in recs.into_iter().enumerate() {
                if !idx_map[i] {
                    continue;
                }
                out.push(SoloTrainingSample {
                    input_feat: r.input_feat,
                    action_feats: r.action_feats,
                    policy_target: r.policy_target,
                    policy_weight: r.policy_weight,
                    z_target: z_term,
                    win_target: won_01,
                    root_pwin: r.root_pwin.clamp(0.02, 0.98),
                    prog_target: final_prog,
                    rem_turns_target: (final_turn.saturating_sub(r.turn) as f32 / 30.0)
                        .clamp(0.0, 2.0),
                    archetype_idx: arch_idx,
                });
            }
        }
    };
    // Protect Large-K (`PlayCard`/overlay) samples up to `14/game` before filling remaining
    // slots (`24 - kept_large`) with spaced Small-K samples.
    let mut large_full = Vec::new();
    let mut small_full = Vec::new();
    for r in full_recs {
        if r.action_feats.len() > 8 {
            large_full.push(r);
        } else {
            small_full.push(r);
        }
    }
    let kept_large = large_full.len().min(MAX_LARGE_FULL_PER_GAME);
    let small_cap = MAX_FULL_PER_GAME.saturating_sub(kept_large);
    push_spaced(large_full, MAX_LARGE_FULL_PER_GAME);
    push_spaced(small_full, small_cap);
    push_spaced(fast_recs, max_fast_cap);
    out
}

/// Round-0 stratified coord-diversified `Ismcts256` warm-start (`3,200` expert games default) PLUS
/// `3,200` fast off-policy negative games (half `Greedy`, half 25%-perturbed `Ismcts32`,
/// `policy_weight = 0.0`, `k = 0` value-only records -> ~35% smaller `LLRB` shards!) to eliminate
/// value optimism collapse!
/// Orders games as `[first 90% expert + first 90% off-policy || last 10% expert + last 10% off-policy]`
/// so the tail 10% of `replay-r00.lrb` is a leakage-free held-out validation split covering both!
pub fn run_warmstart_ismcts128_batch(games: usize, seed_base: u64) -> Result<SoloSelfPlayBatch> {
    let (cards, _) = default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
        .map_err(|e| anyhow::anyhow!("deck error: {e}"))?;
    let agent = SoloAgentConfig::for_tier(SoloAgentTier::Ismcts128);
    let neg_games = games;

    let mut exp_games: Vec<(u8, bool, bool, u32, Vec<SoloTrainingSample>)> = (0..games)
        .into_par_iter()
        .map(|g| play_warmstart_game(g, seed_base, &cards, agent))
        .collect();

    let mut off_games: Vec<(u8, bool, bool, u32, Vec<SoloTrainingSample>)> = (0..neg_games)
        .into_par_iter()
        .map(|g| play_off_policy_negative_game(g, seed_base, &cards))
        .collect();

    let exp_wins = per_arch_win_rates(&exp_games);
    let off_wins = per_arch_win_rates(&off_games);
    println!(
        "  Warm-start expert ({games}g) arch wins:    {:?}",
        exp_wins.map(|w| (w * 100.0).round() / 100.0)
    );
    println!(
        "  Warm-start off-policy ({neg_games}g) arch wins: {:?}",
        off_wins.map(|w| (w * 100.0).round() / 100.0)
    );

    let exp_split = (games * 9) / 10;
    let off_split = (neg_games * 9) / 10;
    let exp_val = exp_games.split_off(exp_split);
    let off_val = off_games.split_off(off_split);

    let mut combined = Vec::with_capacity(games + neg_games);
    let mut ei = exp_games.into_iter();
    let mut oi = off_games.into_iter();
    loop {
        match (ei.next(), oi.next()) {
            (Some(e), Some(o)) => {
                combined.push(e);
                combined.push(o);
            }
            (Some(e), None) => combined.push(e),
            (None, Some(o)) => combined.push(o),
            (None, None) => break,
        }
    }
    combined.extend(exp_val);
    combined.extend(off_val);

    Ok(aggregate_batch(games + neg_games, combined))
}

fn per_arch_win_rates(
    per_game: &[(u8, bool, bool, u32, Vec<SoloTrainingSample>)],
) -> [f32; SOLO_V7_ARCHETYPE_COUNT] {
    let mut g_cnt = [0u32; SOLO_V7_ARCHETYPE_COUNT];
    let mut w_cnt = [0u32; SOLO_V7_ARCHETYPE_COUNT];
    for (ai, _, won, _, _) in per_game {
        let i = (*ai as usize).min(SOLO_V7_ARCHETYPE_COUNT - 1);
        g_cnt[i] += 1;
        if *won {
            w_cnt[i] += 1;
        }
    }
    let mut out = [0.0f32; SOLO_V7_ARCHETYPE_COUNT];
    for i in 0..SOLO_V7_ARCHETYPE_COUNT {
        if g_cnt[i] > 0 {
            out[i] = w_cnt[i] as f32 / g_cnt[i] as f32;
        }
    }
    out
}

fn play_off_policy_negative_game(
    g: usize,
    seed_base: u64,
    cards: &Arc<[CardDef]>,
) -> (u8, bool, bool, u32, Vec<SoloTrainingSample>) {
    let (arch_idx, cfg) = sample_solo_v7_config(1000, g);
    let seed = format!("solo-ws-neg-{seed_base}-g{g}");
    let Ok(mut state) = create_solo_game(&seed, cfg, cards.clone()) else {
        return (arch_idx, false, false, 0, Vec::new());
    };
    let rule_feat = encode_solo_rule_features(&state.config);
    let mut rng = SplitMix64::new(
        seed_base
            .wrapping_mul(0xBF58_476D_1CE4_E5B9)
            .wrapping_add(g as u64 * 257 + 73),
    );
    let use_greedy = (g / SOLO_V7_ARCHETYPE_COUNT).is_multiple_of(2);
    let agent = if use_greedy {
        SoloAgentConfig::for_tier(SoloAgentTier::Greedy)
    } else {
        SoloAgentConfig::for_tier(SoloAgentTier::Ismcts32)
    };
    let mut pending = Vec::with_capacity(48);

    for _ in 0..650 {
        if matches!(state.phase, SoloPhase::GameOver { .. }) {
            break;
        }
        let legal = get_legal_actions(&state, MAX_CANDIDATE_ACTIONS);
        if legal.is_empty() {
            break;
        }
        if legal.len() == 1 {
            if apply_action_mut(&mut state, legal[0]).is_ok() {
                continue;
            }
            break;
        }
        let (act, p_win) = if !use_greedy && rng.gen_range_usize(4) == 0 {
            (legal[rng.gen_range_usize(legal.len())], 0.35)
        } else {
            let dec = choose_action_with_policy_with_legal(&state, &legal, agent, &mut rng);
            (dec.action, dec.est_p_win)
        };
        let input_feat = encode_solo_input_with_rule_feat(&state, &rule_feat);
        pending.push(PendingRec {
            input_feat,
            action_feats: Vec::new(),
            policy_target: Vec::new(),
            policy_weight: 0.0,
            root_pwin: p_win,
            turn: state.turn,
        });
        if apply_action_mut(&mut state, act).is_err() {
            break;
        }
    }

    let completed = matches!(state.phase, SoloPhase::GameOver { .. });
    let won = matches!(
        state.phase,
        SoloPhase::GameOver {
            outcome: SoloOutcome::Victory
        }
    );
    let won_01 = if won { 1.0 } else { 0.0 };
    let z_term = evaluate_state_lexicographic(&state);
    let final_prog = is_progress_value(&state);
    let samples = finalize_game_records(
        pending,
        state.turn,
        z_term,
        won_01,
        final_prog,
        arch_idx,
        MAX_OFFPOLICY_PER_GAME,
    );
    (arch_idx, completed, won, state.telemetry.turns.max(1), samples)
}

fn play_warmstart_game(
    g: usize,
    seed_base: u64,
    cards: &Arc<[CardDef]>,
    agent: SoloAgentConfig,
) -> (u8, bool, bool, u32, Vec<SoloTrainingSample>) {
    let (arch_idx, cfg) = sample_solo_v7_config(0, g);
    let seed = format!("solo-ws-{seed_base}-g{g}");
    let Ok(mut state) = create_solo_game(&seed, cfg, cards.clone()) else {
        return (arch_idx, false, false, 0, Vec::new());
    };
    let rule_feat = encode_solo_rule_features(&state.config);
    let mut action_buf = vec![[0.0f32; ACTION_DIM]; MAX_CANDIDATE_ACTIONS];
    let mut rng = SplitMix64::new(
        seed_base
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(g as u64 * 131 + 17),
    );
    let mut pending = Vec::with_capacity(48);

    for _ in 0..650 {
        if matches!(state.phase, SoloPhase::GameOver { .. }) {
            break;
        }
        let legal = get_legal_actions(&state, MAX_CANDIDATE_ACTIONS);
        if legal.is_empty() {
            break;
        }
        if legal.len() == 1 {
            if apply_action_mut(&mut state, legal[0]).is_ok() {
                continue;
            }
            break;
        }
        let dec =
            choose_action_with_q_policy_sims_with_legal(&state, &legal, 256, 22, agent.c_puct, &mut rng);
        let (input_feat, k) =
            encode_solo_state_and_actions_into(&state, &legal, &rule_feat, &mut action_buf);
        let action_feats = action_buf[..k].to_vec();
        let mut policy_target = vec![0.0f32; k];
        for (a, prob) in dec.policy {
            if let Some(pos) = legal.iter().position(|&x| x == a) {
                policy_target[pos] = prob;
            }
        }
        let psum: f32 = policy_target.iter().sum::<f32>().max(1e-8);
        for p in &mut policy_target {
            *p /= psum;
        }
        pending.push(PendingRec {
            input_feat,
            action_feats,
            policy_target,
            policy_weight: 1.0,
            root_pwin: dec.est_p_win,
            turn: state.turn,
        });
        if apply_action_mut(&mut state, dec.action).is_err() {
            break;
        }
    }

    let completed = matches!(state.phase, SoloPhase::GameOver { .. });
    let won = matches!(
        state.phase,
        SoloPhase::GameOver {
            outcome: SoloOutcome::Victory
        }
    );
    let won_01 = if won { 1.0 } else { 0.0 };
    let z_term = evaluate_state_lexicographic(&state);
    let final_prog = is_progress_value(&state);
    let samples = finalize_game_records(
        pending,
        state.turn,
        z_term,
        won_01,
        final_prog,
        arch_idx,
        MAX_FAST_PER_GAME,
    );
    (arch_idx, completed, won, state.telemetry.turns.max(1), samples)
}

/// Runs a parallel Rayon + Apple AMX `SoloFastNet` Observation-Keyed Gumbel-16 self-play batch.
#[cfg(any(feature = "metal-train", test))]
pub fn run_solo_selfplay_batch(
    net: &SoloFastNet,
    round: usize,
    cfg: &SoloSelfPlayConfig,
) -> Result<SoloSelfPlayBatch> {
    let (cards, _) = default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
        .map_err(|e| anyhow::anyhow!("deck error: {e}"))?;

    let per_game: Vec<(u8, bool, bool, u32, Vec<SoloTrainingSample>)> = (0..cfg.games_per_round)
        .into_par_iter()
        .map(|g| play_selfplay_game(net, round, g, cfg, &cards))
        .collect();

    Ok(aggregate_batch(cfg.games_per_round, per_game))
}

#[cfg(any(feature = "metal-train", test))]
fn play_selfplay_game(
    net: &SoloFastNet,
    round: usize,
    g: usize,
    sp_cfg: &SoloSelfPlayConfig,
    cards: &Arc<[CardDef]>,
) -> (u8, bool, bool, u32, Vec<SoloTrainingSample>) {
    let (arch_idx, cfg) = sample_solo_v7_config(round, g);
    let rule_cache = net.prepare_rule_cache(&encode_solo_rule_features(&cfg));
    let mut ws = SoloFastWorkspace::new();
    let seed = format!("solo-sp-r{round}-g{g}");
    let Ok(mut state) = create_solo_game(&seed, cfg, cards.clone()) else {
        return (arch_idx, false, false, 0, Vec::new());
    };
    let mut rng = SplitMix64::new(
        0x517C_C1B7_2722_0A95u64
            .wrapping_add((round as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
            .wrapping_add((g as u64).wrapping_mul(1_000_003)),
    );
    let mut pending = Vec::with_capacity(64);

    for _ in 0..sp_cfg.max_steps_per_game {
        if matches!(state.phase, SoloPhase::GameOver { .. }) {
            break;
        }
        let is_full = ((rng.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)) < sp_cfg.full_prob;
        let is_large_k = matches!(
            state.phase,
            SoloPhase::PlayCard { .. }
                | SoloPhase::ResolvePower {
                    power: lablife_rules::types::Power::Logic
                        | lablife_rules::types::Power::Brawn
                        | lablife_rules::types::Power::Deviance
                        | lablife_rules::types::Power::Creativity
                        | lablife_rules::types::Power::Stealth,
                    ..
                }
        );
        let sims = if is_full {
            if round >= 6 {
                sp_cfg.full_sims.max(160)
            } else {
                sp_cfg.full_sims
            }
        } else if is_large_k {
            sp_cfg.fast_sims.max(64)
        } else {
            sp_cfg.fast_sims
        };
        let top_k = if is_full { 16 } else { 8 };
        let noise_scale = if is_full {
            if state.turn <= sp_cfg.temp_drop_turn {
                0.30
            } else {
                0.15
            }
        } else if state.turn <= sp_cfg.temp_drop_turn {
            0.10
        } else {
            0.0
        };
        let mut search_cfg = SoloGumbelConfig::selfplay_with_k(sims, top_k, noise_scale);
        search_cfg.record_features = if is_full {
            SoloFeatureRecording::Full
        } else {
            SoloFeatureRecording::InputOnly
        };
        let out =
            run_solo_gumbel_mcts_with_cache(&state, net, &rule_cache, &mut ws, search_cfg, &mut rng);
        if !out.is_forced
            && let Some(input_feat) = out.input_feat
        {
            if is_full {
                let policy_target: Vec<f32> = out.improved_policy.iter().map(|&(_, p)| p).collect();
                pending.push(PendingRec {
                    input_feat,
                    action_feats: out.action_feats,
                    policy_target,
                    policy_weight: 1.0,
                    root_pwin: out.est_p_win,
                    turn: state.turn,
                });
            } else {
                pending.push(PendingRec {
                    input_feat,
                    action_feats: Vec::new(),
                    policy_target: Vec::new(),
                    policy_weight: 0.0,
                    root_pwin: out.est_p_win,
                    turn: state.turn,
                });
            }
        }
        if apply_action_mut(&mut state, out.action).is_err() {
            break;
        }
    }

    let completed = matches!(state.phase, SoloPhase::GameOver { .. });
    let won = matches!(
        state.phase,
        SoloPhase::GameOver {
            outcome: SoloOutcome::Victory
        }
    );
    let won_01 = if won { 1.0 } else { 0.0 };
    let z_term = evaluate_state_lexicographic(&state);
    let final_prog = is_progress_value(&state);
    let samples = finalize_game_records(
        pending,
        state.turn,
        z_term,
        won_01,
        final_prog,
        arch_idx,
        MAX_FAST_PER_GAME,
    );
    (arch_idx, completed, won, state.telemetry.turns.max(1), samples)
}

fn aggregate_batch(
    games: usize,
    per_game: Vec<(u8, bool, bool, u32, Vec<SoloTrainingSample>)>,
) -> SoloSelfPlayBatch {
    let mut completed = 0usize;
    let mut turns_sum = 0u64;
    let mut arch_games = [0u32; SOLO_V7_ARCHETYPE_COUNT];
    let mut arch_wins = [0u32; SOLO_V7_ARCHETYPE_COUNT];
    let mut samples = Vec::new();
    let mut full_policy_samples = 0usize;

    for (arch_idx, comp, won, turns, mut g_samples) in per_game {
        if comp {
            completed += 1;
        }
        turns_sum += u64::from(turns);
        let ai = (arch_idx as usize).min(SOLO_V7_ARCHETYPE_COUNT - 1);
        arch_games[ai] += 1;
        if won {
            arch_wins[ai] += 1;
        }
        for s in &g_samples {
            if s.policy_weight > 0.5 {
                full_policy_samples += 1;
            }
        }
        samples.append(&mut g_samples);
    }

    let mut win_rates_by_arch = [0.0f32; SOLO_V7_ARCHETYPE_COUNT];
    for i in 0..SOLO_V7_ARCHETYPE_COUNT {
        if arch_games[i] > 0 {
            win_rates_by_arch[i] = arch_wins[i] as f32 / arch_games[i] as f32;
        }
    }

    SoloSelfPlayBatch {
        games,
        completed,
        samples,
        full_policy_samples,
        avg_turns: if games > 0 {
            turns_sum as f32 / games as f32
        } else {
            0.0
        },
        win_rates_by_arch,
    }
}
