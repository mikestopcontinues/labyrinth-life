#![allow(clippy::too_many_arguments)]

use anyhow::{Context, Result};
use labyrinth_deck::DeckGenerationConfig;
use labyrinth_rules::types::{default_canonical_deck, CardDef};
use labyrinth_solo::config::{
    ArithmeticSubMode, BoardGeometry, CasingBonus, CharmCommandTreatment, ClockCoupling,
    DualCadence, ErosionRule, ExtractionZone, HeistSubMode, HunterMotion, OverpayPenalty,
    RivalSanctuaryMode, SoloArchetypeConfig, SoloConfig,
};
use labyrinth_solo::engine::{apply_action_mut, create_solo_game, get_legal_actions};
use labyrinth_solo::types::{SoloOutcome, SoloPhase, SplitMix64};
use labyrinth_solo_ai::{
    choose_action_with_policy, choose_action_with_q_policy, encode_solo_state_and_actions,
    evaluate_state_lexicographic, f16_to_f32, f32_to_f16, is_progress_value, SoloAgentConfig,
    SoloAgentTier, ACTION_DIM, INPUT_DIM, MAX_CANDIDATE_ACTIONS,
};
#[cfg(any(feature = "metal-train", test))]
use labyrinth_solo_ai::{
    encode_solo_rule_features, run_solo_gumbel_mcts_with_cache, SoloFastNet, SoloFastWorkspace,
    SoloGumbelConfig,
};
use rayon::prelude::*;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;

pub const WAVE1_ARCHETYPE_COUNT: usize = 6;
pub const WAVE1_ARCHETYPE_NAMES: [&str; WAVE1_ARCHETYPE_COUNT] = [
    "shadow-hunt",
    "usurpers-wake",
    "devils-arith",
    "other-you",
    "no-honor",
    "ferryman",
];

const MAX_FULL_PER_GAME: usize = 24;
const MAX_FAST_PER_GAME: usize = 12;
const MAX_OFFPOLICY_PER_GAME: usize = 8;
const SLRB_MAGIC: &[u8; 4] = b"SLRB";

#[derive(Clone)]
pub struct SoloTrainingSample {
    pub input_feat: [f32; INPUT_DIM],
    pub action_feats: Vec<[f32; ACTION_DIM]>,
    pub policy_target: Vec<f32>,
    /// `1.0` for full-search / warm-start moves, `0.0` for fast value-only moves.
    pub policy_weight: f32,
    pub z_target: f32,
    pub win_target: f32,
    pub prog_target: f32,
    pub rem_turns_target: f32,
    pub archetype_idx: u8,
}

#[cfg(any(feature = "metal-train", test))]
#[derive(Debug, Clone, Copy)]
pub struct SoloSelfPlayConfig {
    pub games_per_round: usize,
    pub fast_sims: usize,
    pub full_sims: usize,
    pub full_prob: f64,
    pub max_steps_per_game: usize,
    pub temp_drop_turn: u32,
    pub blend_root_pwin: bool,
}

#[cfg(any(feature = "metal-train", test))]
impl Default for SoloSelfPlayConfig {
    fn default() -> Self {
        Self {
            games_per_round: 240,
            fast_sims: 32,
            full_sims: 128,
            full_prob: 0.35,
            max_steps_per_game: 650,
            temp_drop_turn: 10,
            blend_root_pwin: false,
        }
    }
}

pub struct SoloSelfPlayBatch {
    pub games: usize,
    pub completed: usize,
    pub samples: Vec<SoloTrainingSample>,
    pub full_policy_samples: usize,
    pub avg_turns: f32,
    pub win_rates_by_arch: [f32; WAVE1_ARCHETYPE_COUNT],
}

/// Canonical 6-archetype Wave-1 benchmark configs (exact finalists aligned with Phase-1.5b + Sims!).
pub fn wave1_eval_configs() -> Vec<(u8, SoloConfig)> {
    let mut out = Vec::with_capacity(WAVE1_ARCHETYPE_COUNT);

    // 0: Shadow Hunt (`loud-1hex-t12-e2-d36`, #1 Unified BGG 7.208)
    let mut sh = SoloConfig::shadow_hunt_baseline();
    sh.label = "shadow-hunt/p15-loud-1hex-t12-e2-d36".into();
    sh.common.clock = ClockCoupling::DeckAsClock { deck_size: 36 };
    if let SoloArchetypeConfig::ShadowHunt {
        hunter_motion,
        target_points,
        goal_entries_to_bank,
        ..
    } = &mut sh.archetype
    {
        *hunter_motion = HunterMotion::LoudTriggeredOneHex;
        *target_points = 12;
        *goal_entries_to_bank = 2;
    }
    out.push((0, sh));

    // 1: Usurper's Wake (`base`, #2 Unified BGG 7.106, 0/30 rejects)
    out.push((1, SoloConfig::usurpers_wake_baseline()));

    // 2: Devil's Arithmetic (`p15-restless-345-d26`, #1 SoloScore 89.9, OneLife locked)
    let mut da = SoloConfig::devils_arithmetic_baseline();
    da.label = "devils-arith/p15-restless-345-d26".into();
    da.common.restless_labyrinth = true;
    da.common.clock = ClockCoupling::DeckAsClock { deck_size: 26 };
    if let SoloArchetypeConfig::DevilsArithmetic {
        sub_mode,
        tribute_split,
        overpay_penalty,
        ..
    } = &mut da.archetype
    {
        *sub_mode = ArithmeticSubMode::ExactTribute;
        *tribute_split = [3, 4, 5];
        *overpay_penalty = OverpayPenalty::OneLife;
    }
    out.push((2, da));

    // 3: The Other You (`Both5`, `p15-q3-e2-l4-d38`, Alternate dropped)
    let mut oy = SoloConfig::other_you_baseline();
    oy.label = "other-you/p15-q3-e2-l4-d38".into();
    oy.common.clock = ClockCoupling::DeckAsClock { deck_size: 38 };
    oy.common.restless_labyrinth = true;
    if let SoloArchetypeConfig::TheOtherYou {
        tether_radius,
        cadence,
        goal_entries_to_bank,
        goal_quota_each,
        lives,
        ..
    } = &mut oy.archetype
    {
        *tether_radius = Some(4);
        *cadence = DualCadence::Both5;
        *goal_entries_to_bank = 2;
        *goal_quota_each = 3;
        *lives = 4;
    }
    out.push((3, oy));

    // 4: No Honor Among Thieves (`p1-abyssal-b8-e3-l3-d40`, #1 in Push-Your-Luck Delvers)
    let mut nh = SoloConfig::no_honor_baseline();
    nh.label = "no-honor/p1-abyssal-b8-e3-l3-d40".into();
    nh.common.clock = ClockCoupling::DeckAsClock { deck_size: 40 };
    if let SoloArchetypeConfig::NoHonorAmongThieves {
        sub_mode,
        bank_target,
        escapes,
        lives,
        extraction_zone,
        ..
    } = &mut nh.archetype
    {
        *sub_mode = HeistSubMode::AbyssalWager;
        *bank_target = 8;
        *escapes = 3;
        *lives = 3;
        *extraction_zone = ExtractionZone::OriginReturn;
    }
    out.push((4, nh));

    // 5: The Ferryman (`p15-pm9-quota3`, PM9 halved rejects, +34.4pp dead-cc lift)
    let mut fm = SoloConfig::ferryman_baseline();
    fm.label = "ferryman/p15-pm9-quota3".into();
    fm.common.board = BoardGeometry::PlaymatR3Pm9;
    if let SoloArchetypeConfig::TheFerryman { delivery_quota, .. } = &mut fm.archetype {
        *delivery_quota = 3;
    }
    out.push((5, fm));

    out
}

/// Strictly stratified Wave-1 generalist sampler (`arch_idx = game_idx % 6` first, then sub-variant
/// + 30% light parameter jitter validated via `cfg.validate()`).
pub fn sample_wave1_solo_config(round: usize, game_idx: usize) -> (u8, SoloConfig) {
    let arch_idx = (game_idx % WAVE1_ARCHETYPE_COUNT) as u8;
    let mut rng = SplitMix64::new(
        0xD1B5_4A32_D192_ED03u64
            .wrapping_add((round as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
            .wrapping_add((game_idx as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)),
    );
    let pick = rng.gen_range_usize(100);
    let mut cfg = match arch_idx {
        0 => {
            // Shadow Hunt: 55% loud-1hex-d36, 20% loud-1hex-d40, 25% wallhalf-d36
            let mut c = SoloConfig::shadow_hunt_baseline();
            let (motion, deck) = if pick < 55 {
                (HunterMotion::LoudTriggeredOneHex, 36)
            } else if pick < 75 {
                (HunterMotion::LoudTriggeredOneHex, 40)
            } else {
                (HunterMotion::WallPhaseHalfPerTurn, 36)
            };
            c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
            if let SoloArchetypeConfig::ShadowHunt {
                hunter_motion,
                target_points,
                goal_entries_to_bank,
                ..
            } = &mut c.archetype
            {
                *hunter_motion = motion;
                *target_points = 12;
                *goal_entries_to_bank = 2;
            }
            c
        }
        1 => {
            // Usurper's Wake: 50% base, 25% sanc-freeze, 25% cap-1
            let mut c = SoloConfig::usurpers_wake_baseline();
            if (50..75).contains(&pick)
                && let SoloArchetypeConfig::UsurpersWake {
                    rival_sanctuary, ..
                } = &mut c.archetype
            {
                *rival_sanctuary = RivalSanctuaryMode::Freeze;
            } else if pick >= 75
                && let SoloArchetypeConfig::UsurpersWake {
                    claim_cap_per_turn, ..
                } = &mut c.archetype
            {
                *claim_cap_per_turn = Some(1);
            }
            c
        }
        2 => {
            // Devil's Arithmetic (Restless + OneLife locked!): 50% d26, 35% d24, 15% 4-4-4 d26
            let mut c = SoloConfig::devils_arithmetic_baseline();
            c.common.restless_labyrinth = true;
            let (split, deck) = if pick < 50 {
                ([3, 4, 5], 26)
            } else if pick < 85 {
                ([3, 4, 5], 24)
            } else {
                ([4, 4, 4], 26)
            };
            c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
            if let SoloArchetypeConfig::DevilsArithmetic {
                sub_mode,
                tribute_split,
                overpay_penalty,
                ..
            } = &mut c.archetype
            {
                *sub_mode = ArithmeticSubMode::ExactTribute;
                *tribute_split = split;
                *overpay_penalty = OverpayPenalty::OneLife;
            }
            c
        }
        3 => {
            // The Other You (`Both5` ONLY!): 45% d38, 35% d42, 20% tether3-d42
            let mut c = SoloConfig::other_you_baseline();
            c.common.restless_labyrinth = true;
            let (deck, tether) = if pick < 45 {
                (38, Some(4))
            } else if pick < 80 {
                (42, Some(4))
            } else {
                (42, Some(3))
            };
            c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
            if let SoloArchetypeConfig::TheOtherYou {
                tether_radius,
                cadence,
                goal_entries_to_bank,
                goal_quota_each,
                lives,
                ..
            } = &mut c.archetype
            {
                *tether_radius = tether;
                *cadence = DualCadence::Both5;
                *goal_entries_to_bank = 2;
                *goal_quota_each = 3;
                *lives = 4;
            }
            c
        }
        4 => {
            // No Honor: 50% abyssal-b8-d40, 30% bank7-d36, 20% bank7-peek2-d36
            let mut c = SoloConfig::no_honor_baseline();
            if pick < 50 {
                c.common.clock = ClockCoupling::DeckAsClock { deck_size: 40 };
                if let SoloArchetypeConfig::NoHonorAmongThieves {
                    sub_mode,
                    bank_target,
                    escapes,
                    lives,
                    extraction_zone,
                    ..
                } = &mut c.archetype
                {
                    *sub_mode = HeistSubMode::AbyssalWager;
                    *bank_target = 8;
                    *escapes = 3;
                    *lives = 3;
                    *extraction_zone = ExtractionZone::OriginReturn;
                }
            } else {
                c.common.clock = ClockCoupling::DeckAsClock { deck_size: 36 };
                if let SoloArchetypeConfig::NoHonorAmongThieves {
                    sub_mode,
                    bank_target,
                    escapes,
                    lives,
                    casing_bonus,
                    extraction_zone,
                } = &mut c.archetype
                {
                    *sub_mode = HeistSubMode::HaulExtraction;
                    *bank_target = 7;
                    *escapes = 3;
                    *lives = 3;
                    *extraction_zone = ExtractionZone::VoidLeap;
                    if pick >= 80 {
                        *casing_bonus = CasingBonus::PeekTop2Reorder;
                    }
                }
            }
            c
        }
        _ => {
            // The Ferryman: 75% PM9 quota-3, 25% Open quota-3
            let mut c = SoloConfig::ferryman_baseline();
            if pick < 75 {
                c.common.board = BoardGeometry::PlaymatR3Pm9;
            }
            if let SoloArchetypeConfig::TheFerryman { delivery_quota, .. } = &mut c.archetype {
                *delivery_quota = 3;
            }
            c
        }
    };

    // 30% light rule-parameter jitter for generalization across deck sizes
    if rng.gen_range_usize(10) < 3 {
        let mut jittered = cfg.clone();
        if let ClockCoupling::DeckAsClock { ref mut deck_size } = jittered.common.clock {
            let delta: i16 = if rng.gen_range_usize(2) == 0 { -2 } else { 2 };
            *deck_size = (i16::from(*deck_size) + delta).clamp(22, 48) as u8;
        }
        if jittered.validate().is_ok() {
            cfg = jittered;
        }
    }

    // 12% counterfactual ablation calibration (DeadCharmCommand, Erosion::None, restless=false,
    // tether=None) so FiLM columns stay well-calibrated during paired CRN neural ablations!
    let abl_roll = rng.gen_range_usize(100);
    if abl_roll < 12 {
        let mut ablated = cfg.clone();
        if abl_roll < 6 {
            ablated.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
        } else {
            match arch_idx {
                1 => ablated.common.erosion = ErosionRule::None,
                2 => ablated.common.restless_labyrinth = false,
                3 => {
                    if let SoloArchetypeConfig::TheOtherYou {
                        tether_radius,
                        max_sync_gap,
                        ..
                    } = &mut ablated.archetype
                    {
                        *tether_radius = None;
                        *max_sync_gap = None;
                    }
                }
                _ => ablated.common.charm_command = CharmCommandTreatment::DeadCharmCommand,
            }
        }
        if ablated.validate().is_ok() {
            cfg = ablated;
        }
    }

    (arch_idx, cfg)
}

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
    blend_root_pwin: bool,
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
                // Keep win_target strictly pure terminal {0.0, 1.0} (proper scoring rule for BCE
                // calibration and zero OOS Brier self-leakage!).
                let _ = (blend_root_pwin, r.root_pwin);
                out.push(SoloTrainingSample {
                    input_feat: r.input_feat,
                    action_feats: r.action_feats,
                    policy_target: r.policy_target,
                    policy_weight: r.policy_weight,
                    z_target: z_term,
                    win_target: won_01,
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
                let _ = (blend_root_pwin, r.root_pwin);
                out.push(SoloTrainingSample {
                    input_feat: r.input_feat,
                    action_feats: r.action_feats,
                    policy_target: r.policy_target,
                    policy_weight: r.policy_weight,
                    z_target: z_term,
                    win_target: won_01,
                    prog_target: final_prog,
                    rem_turns_target: (final_turn.saturating_sub(r.turn) as f32 / 30.0)
                        .clamp(0.0, 2.0),
                    archetype_idx: arch_idx,
                });
            }
        }
    };
    push_spaced(full_recs, MAX_FULL_PER_GAME);
    push_spaced(fast_recs, max_fast_cap);
    out
}

/// Round-0 stratified Top-16 widened `Ismcts128` warm-start (`600` expert games default) PLUS
/// `420` (`0.7 * games`) fast off-policy negative games (half `Greedy`, half 25%-perturbed `Ismcts32`,
/// `policy_weight = 0.0`, `8` spaced value-only states/game) to eliminate value optimism collapse!
/// Orders games as `[first 90% expert + first 90% off-policy || last 10% expert + last 10% off-policy]`
/// so the tail 10% of `replay-r00.slrb` is a leakage-free held-out validation split covering both!
pub fn run_warmstart_ismcts128_batch(games: usize, seed_base: u64) -> Result<SoloSelfPlayBatch> {
    let (cards, _) = default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
        .map_err(|e| anyhow::anyhow!("deck error: {e}"))?;
    let agent = SoloAgentConfig::for_tier(SoloAgentTier::Ismcts128);
    let neg_games = (games * 7) / 10;

    let mut exp_games: Vec<(u8, bool, bool, u32, Vec<SoloTrainingSample>)> = (0..games)
        .into_par_iter()
        .map(|g| play_warmstart_game(g, seed_base, &cards, agent))
        .collect();

    let mut off_games: Vec<(u8, bool, bool, u32, Vec<SoloTrainingSample>)> = (0..neg_games)
        .into_par_iter()
        .map(|g| play_off_policy_negative_game(g, seed_base, &cards))
        .collect();

    // Print separate expert vs off-policy win rates for immediate sanity inspection.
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

    // Interleave train expert & train off-policy games cleanly (zero tail skew!) and place
    // the held-out 10% (both expert and off-policy) strictly at the end for leakage-free gating.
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
) -> [f32; WAVE1_ARCHETYPE_COUNT] {
    let mut g_cnt = [0u32; WAVE1_ARCHETYPE_COUNT];
    let mut w_cnt = [0u32; WAVE1_ARCHETYPE_COUNT];
    for (ai, _, won, _, _) in per_game {
        let i = (*ai as usize).min(WAVE1_ARCHETYPE_COUNT - 1);
        g_cnt[i] += 1;
        if *won {
            w_cnt[i] += 1;
        }
    }
    let mut out = [0.0f32; WAVE1_ARCHETYPE_COUNT];
    for i in 0..WAVE1_ARCHETYPE_COUNT {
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
    let (arch_idx, cfg) = sample_wave1_solo_config(1000, g);
    let seed = format!("solo-ws-neg-{seed_base}-g{g}");
    let Ok(mut state) = create_solo_game(&seed, cfg, cards.clone()) else {
        return (arch_idx, false, false, 0, Vec::new());
    };
    let mut rng = SplitMix64::new(
        seed_base
            .wrapping_mul(0xBF58_476D_1CE4_E5B9)
            .wrapping_add(g as u64 * 257 + 73),
    );
    let use_greedy = (g / WAVE1_ARCHETYPE_COUNT).is_multiple_of(2);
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
            let dec = choose_action_with_policy(&state, agent, &mut rng);
            (dec.action, dec.est_p_win)
        };
        let k = legal.len();
        let (input_feat, action_feats) = encode_solo_state_and_actions(&state, &legal);
        let policy_target = vec![1.0 / k as f32; k];
        pending.push(PendingRec {
            input_feat,
            action_feats,
            policy_target,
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
        false,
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
    let (arch_idx, cfg) = sample_wave1_solo_config(0, g);
    let seed = format!("solo-ws-{seed_base}-g{g}");
    let Ok(mut state) = create_solo_game(&seed, cfg, cards.clone()) else {
        return (arch_idx, false, false, 0, Vec::new());
    };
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
        let dec = choose_action_with_q_policy(&state, agent, &mut rng);
        let k = legal.len();
        let (input_feat, action_feats) = encode_solo_state_and_actions(&state, &legal);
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
        false,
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
    let (arch_idx, cfg) = sample_wave1_solo_config(round, g);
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
        let sims = if is_full {
            sp_cfg.full_sims
        } else {
            sp_cfg.fast_sims
        };
        let noise_scale = if is_full {
            0.45
        } else if state.turn <= sp_cfg.temp_drop_turn {
            0.20
        } else {
            0.0
        };
        let search_cfg = SoloGumbelConfig::selfplay(sims, noise_scale);
        let out =
            run_solo_gumbel_mcts_with_cache(&state, net, &rule_cache, &mut ws, search_cfg, &mut rng);
        if !out.is_forced
            && let Some(input_feat) = out.input_feat
        {
            let policy_target: Vec<f32> = out.improved_policy.iter().map(|&(_, p)| p).collect();
            pending.push(PendingRec {
                input_feat,
                action_feats: out.action_feats,
                policy_target,
                policy_weight: if is_full { 1.0 } else { 0.0 },
                root_pwin: out.est_p_win,
                turn: state.turn,
            });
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
        sp_cfg.blend_root_pwin,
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
    let mut arch_games = [0u32; WAVE1_ARCHETYPE_COUNT];
    let mut arch_wins = [0u32; WAVE1_ARCHETYPE_COUNT];
    let mut samples = Vec::new();
    let mut full_policy_samples = 0usize;

    for (arch_idx, comp, won, turns, mut g_samples) in per_game {
        if comp {
            completed += 1;
        }
        turns_sum += u64::from(turns);
        let ai = (arch_idx as usize).min(WAVE1_ARCHETYPE_COUNT - 1);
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

    let mut win_rates_by_arch = [0.0f32; WAVE1_ARCHETYPE_COUNT];
    for i in 0..WAVE1_ARCHETYPE_COUNT {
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

/// Saves a round's replay slice atomically (`SLRB` compact f16 shard) for crash-safe resumption.
pub fn save_solo_replay_shard(samples: &[SoloTrainingSample], path: &Path) -> Result<()> {
    let tmp = path.with_extension("slrb.tmp");
    let mut buf = Vec::with_capacity(samples.len() * 2048);
    buf.extend_from_slice(SLRB_MAGIC);
    buf.extend_from_slice(&(samples.len() as u32).to_le_bytes());
    for s in samples {
        for &v in &s.input_feat {
            buf.extend_from_slice(&f32_to_f16(v).to_le_bytes());
        }
        let k = s.action_feats.len().min(MAX_CANDIDATE_ACTIONS) as u16;
        buf.extend_from_slice(&k.to_le_bytes());
        for a in s.action_feats.iter().take(usize::from(k)) {
            for &v in a {
                buf.extend_from_slice(&f32_to_f16(v).to_le_bytes());
            }
        }
        for &p in s.policy_target.iter().take(usize::from(k)) {
            buf.extend_from_slice(&p.to_le_bytes());
        }
        buf.extend_from_slice(&s.policy_weight.to_le_bytes());
        buf.extend_from_slice(&s.z_target.to_le_bytes());
        buf.extend_from_slice(&s.win_target.to_le_bytes());
        buf.extend_from_slice(&s.prog_target.to_le_bytes());
        buf.extend_from_slice(&s.rem_turns_target.to_le_bytes());
        buf.push(s.archetype_idx);
    }
    let mut f = std::fs::File::create(&tmp)
        .with_context(|| format!("create {}", tmp.display()))?;
    f.write_all(&buf)?;
    f.sync_all()?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Loads all saved `replay-rNN.slrb` shards up to `up_to_round` into a bounded `VecDeque`.
pub fn load_solo_replay_shards(
    dir: &Path,
    up_to_round: usize,
    capacity: usize,
) -> Result<VecDeque<SoloTrainingSample>> {
    let mut buf = VecDeque::with_capacity(capacity);
    for r in 0..=up_to_round {
        let p = dir.join(format!("replay-r{r:02}.slrb"));
        if !p.exists() {
            continue;
        }
        let mut raw = Vec::new();
        std::fs::File::open(&p)?.read_to_end(&mut raw)?;
        let samples = decode_slrb(&raw)?;
        for s in samples {
            if buf.len() >= capacity {
                buf.pop_front();
            }
            buf.push_back(s);
        }
    }
    Ok(buf)
}

fn decode_slrb(raw: &[u8]) -> Result<Vec<SoloTrainingSample>> {
    if raw.len() < 8 || &raw[0..4] != SLRB_MAGIC {
        anyhow::bail!("invalid SLRB shard header");
    }
    let mut cur = &raw[4..];
    let n = read_u32_be_or_le(&mut cur)? as usize;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let mut input_feat = [0.0f32; INPUT_DIM];
        for dst in &mut input_feat {
            *dst = f16_to_f32(read_u16_le(&mut cur)?);
        }
        let k = usize::from(read_u16_le(&mut cur)?);
        if k > MAX_CANDIDATE_ACTIONS {
            anyhow::bail!("corrupt SLRB sample k={k} > {MAX_CANDIDATE_ACTIONS}");
        }
        let mut action_feats = Vec::with_capacity(k);
        for _ in 0..k {
            let mut a = [0.0f32; ACTION_DIM];
            for dst in &mut a {
                *dst = f16_to_f32(read_u16_le(&mut cur)?);
            }
            action_feats.push(a);
        }
        let mut policy_target = Vec::with_capacity(k);
        for _ in 0..k {
            policy_target.push(read_f32_le(&mut cur)?);
        }
        let policy_weight = read_f32_le(&mut cur)?;
        let z_target = read_f32_le(&mut cur)?;
        let win_target = read_f32_le(&mut cur)?;
        let prog_target = read_f32_le(&mut cur)?;
        let rem_turns_target = read_f32_le(&mut cur)?;
        if cur.is_empty() {
            anyhow::bail!("truncated SLRB archetype_idx");
        }
        let archetype_idx = cur[0];
        cur = &cur[1..];
        out.push(SoloTrainingSample {
            input_feat,
            action_feats,
            policy_target,
            policy_weight,
            z_target,
            win_target,
            prog_target,
            rem_turns_target,
            archetype_idx,
        });
    }
    if !cur.is_empty() {
        anyhow::bail!("trailing bytes in SLRB shard: {}", cur.len());
    }
    Ok(out)
}

fn read_u16_le(cur: &mut &[u8]) -> Result<u16> {
    if cur.len() < 2 {
        anyhow::bail!("unexpected EOF reading u16");
    }
    let v = u16::from_le_bytes([cur[0], cur[1]]);
    *cur = &cur[2..];
    Ok(v)
}

fn read_u32_be_or_le(cur: &mut &[u8]) -> Result<u32> {
    if cur.len() < 4 {
        anyhow::bail!("unexpected EOF reading u32");
    }
    let v = u32::from_le_bytes([cur[0], cur[1], cur[2], cur[3]]);
    *cur = &cur[4..];
    Ok(v)
}

fn read_f32_le(cur: &mut &[u8]) -> Result<f32> {
    Ok(f32::from_bits(read_u32_be_or_le(cur)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stratified_sampler_and_slrb_roundtrip_work_across_all_6_wave1_archetypes() {
        assert_eq!(wave1_eval_configs().len(), WAVE1_ARCHETYPE_COUNT);
        assert_eq!(WAVE1_ARCHETYPE_NAMES.len(), WAVE1_ARCHETYPE_COUNT);
        let net = SoloFastNet::deterministic_random(99);
        let cfg = SoloSelfPlayConfig {
            games_per_round: 6,
            fast_sims: 4,
            full_sims: 8,
            full_prob: 0.5,
            max_steps_per_game: 120,
            temp_drop_turn: 4,
            blend_root_pwin: false,
        };
        let batch = run_solo_selfplay_batch(&net, 1, &cfg).expect("selfplay batch");
        assert_eq!(batch.games, 6);
        assert!(!batch.samples.is_empty(), "expected non-empty self-play samples");

        let dir = std::env::temp_dir().join("labyrinth-solo-slrb-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let shard = dir.join("replay-r00.slrb");
        save_solo_replay_shard(&batch.samples, &shard).expect("save shard");
        let loaded = load_solo_replay_shards(&dir, 0, 10_000).expect("load shard");
        assert_eq!(loaded.len(), batch.samples.len());
        assert_eq!(loaded[0].archetype_idx, batch.samples[0].archetype_idx);
        assert!((loaded[0].z_target - batch.samples[0].z_target).abs() < 1e-6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wave2_matrix_has_zero_rule_collisions_and_zero_hidden_leaks() {
        let (cfgs2, abls2) = crate::matrix::build_wave2_matrix();
        let (cfgs25, abls25) = crate::matrix::build_wave25_matrix();
        assert_eq!(cfgs2.len(), 30);
        assert_eq!(abls2.len(), 30);
        assert_eq!(cfgs25.len(), 16);
        assert_eq!(abls25.len(), 16);
        let cfgs: Vec<SoloConfig> = cfgs2.into_iter().chain(cfgs25).collect();
        let abls: Vec<_> = abls2.into_iter().chain(abls25).collect();

        let mut vecs: Vec<(String, [f32; labyrinth_solo_ai::RULE_DIM])> = Vec::new();
        for c in cfgs.iter().chain(abls.iter().map(|a| &a.ablated)) {
            c.validate().expect("wave2 config valid");
            let rf = labyrinth_solo_ai::encode_solo_rule_features(c);
            for (prev_lbl, prev_rf) in &vecs {
                let max_diff = rf
                    .iter()
                    .zip(prev_rf.iter())
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0f32, f32::max);
                assert!(
                    max_diff > 1e-5,
                    "RULE_DIM collision between '{}' and '{}'!",
                    prev_lbl,
                    c.label
                );
            }
            vecs.push((c.label.clone(), rf));
        }

        // Observability invariant across ALL 30 Wave-2 configs: determinize_hidden_cards MUST NOT alter encoded state!
        let (cards, _) =
            default_canonical_deck("w2-obs-test", DeckGenerationConfig::default()).expect("deck");
        let mut rng = SplitMix64::new(777);
        for c in &cfgs {
            let st = labyrinth_solo::create_solo_game("obs-0", c.clone(), cards.clone())
                .expect("create");
            let mut det = st.clone();
            labyrinth_solo::cards::determinize_hidden_cards(&mut det, &mut rng);
            let s1 = labyrinth_solo_ai::encode_solo_state_features(&st);
            let s2 = labyrinth_solo_ai::encode_solo_state_features(&det);
            assert_eq!(s1, s2, "hidden-info leak in Wave-2 config '{}'", c.label);
            assert_eq!(
                labyrinth_solo_ai::active_obs_hash(&st),
                labyrinth_solo_ai::active_obs_hash(&det),
                "active_obs_hash leak in Wave-2 config '{}'",
                c.label
            );
        }
    }
}
