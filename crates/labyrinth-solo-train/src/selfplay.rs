#![allow(clippy::too_many_arguments)]

use anyhow::{Context, Result};
use labyrinth_deck::DeckGenerationConfig;
use labyrinth_rules::types::{default_canonical_deck, CardDef};
use labyrinth_solo::config::{
    CharmCommandTreatment, ClockCoupling, DualCadence, ErosionRule, HunterMotion, HunterRelocation,
    OtherYouSynergy, PatronMotion, PatronScoring, RivalBoardMode, ShadowPredatorMode,
    SoloArchetypeConfig, SoloConfig, StalkerBountyMode, StrikeSeverity, TwinCollisionRule,
    UsurperCoupRule, UsurperObsession,
};
use labyrinth_solo::engine::{apply_action_mut, create_solo_game, get_legal_actions};
use labyrinth_solo::types::{SoloOutcome, SoloPhase, SplitMix64};
use labyrinth_solo_ai::{
    choose_action_with_policy, choose_action_with_q_policy_sims, encode_solo_input,
    encode_solo_state_and_actions, evaluate_state_lexicographic, f16_to_f32, f32_to_f16,
    is_progress_value, SoloAgentConfig, SoloAgentTier, ACTION_DIM, INPUT_DIM,
    MAX_CANDIDATE_ACTIONS,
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

pub const SOLO_V6_ARCHETYPE_COUNT: usize = 4;
pub const SOLO_V6_ARCHETYPE_NAMES: [&str; SOLO_V6_ARCHETYPE_COUNT] = [
    "shadow-hunt",
    "usurpers-wake",
    "patron-tour",
    "other-you",
];

const MAX_FULL_PER_GAME: usize = 24;
const MAX_LARGE_FULL_PER_GAME: usize = 14;
const MAX_FAST_PER_GAME: usize = 12;
const MAX_OFFPOLICY_PER_GAME: usize = 12;
const SLR2_MAGIC: &[u8; 4] = b"SLR2";

#[derive(Clone)]
pub struct SoloTrainingSample {
    pub input_feat: [f32; INPUT_DIM],
    pub action_feats: Vec<[f32; ACTION_DIM]>,
    pub policy_target: Vec<f32>,
    /// `1.0` for full-search / warm-start moves, `0.0` for fast value-only moves.
    pub policy_weight: f32,
    pub z_target: f32,
    /// Pure terminal `{0.0, 1.0}` game outcome (used directly for exact OOS Brier evaluation!).
    pub win_target: f32,
    /// Search-backed root win probability at this state (blended gently during training BCE!).
    pub root_pwin: f32,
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
}

#[cfg(any(feature = "metal-train", test))]
impl Default for SoloSelfPlayConfig {
    fn default() -> Self {
        Self {
            games_per_round: 320,
            fast_sims: 32,
            full_sims: 128,
            full_prob: 0.45,
            max_steps_per_game: 650,
            temp_drop_turn: 10,
        }
    }
}

pub struct SoloSelfPlayBatch {
    pub games: usize,
    pub completed: usize,
    pub samples: Vec<SoloTrainingSample>,
    pub full_policy_samples: usize,
    pub avg_turns: f32,
    pub win_rates_by_arch: [f32; SOLO_V6_ARCHETYPE_COUNT],
}

/// Canonical 4-mode `solo-v6` verbatim-pawn Rung-2 Champions evaluated after every Metal GPU round.
pub fn solo_v6_eval_configs() -> Vec<(u8, SoloConfig)> {
    let mut out = Vec::with_capacity(SOLO_V6_ARCHETYPE_COUNT);

    // 0: Shadow Hunt (Unified Zero-Burn Open-3 Gaze & Dare, no Bounty, t=12, d28, 3 Torches)
    let mut sh = SoloConfig::shadow_hunt_baseline();
    sh.label = "v6-shadow/r2-open3-noburn-t12-d28-l3".into();
    sh.common.clock = ClockCoupling::DeckAsClock { deck_size: 28 };
    sh.common.restless_labyrinth = true;
    if let SoloArchetypeConfig::ShadowHunt {
        hunter_count,
        hunter_motion,
        hunger_ambush,
        strike_severity,
        torches,
        target_points,
        goal_entries_to_bank,
        strike_relocation,
        stalker_signature,
        predator_mode,
        dare_bonus,
        open_goal_count,
        stalker_bounty,
        ..
    } = &mut sh.archetype
    {
        *hunter_count = 1;
        *hunter_motion = HunterMotion::LoudTriggeredOneHex;
        *hunger_ambush = false;
        *strike_severity = StrikeSeverity::OneTorchOnly;
        *torches = 3;
        *target_points = 12;
        *goal_entries_to_bank = 2;
        *strike_relocation = HunterRelocation::StayPutStun1;
        *stalker_signature = true;
        *predator_mode = ShadowPredatorMode::TheGaze;
        *dare_bonus = true;
        *open_goal_count = 3;
        *stalker_bounty = StalkerBountyMode::None;
    }
    out.push((0, sh));

    // 1: Auditor's Spotlight (Zero-BFS ClockworkAdvance Wake Collapse, t=11 vs 6, d28)
    let mut uw = SoloConfig::usurpers_wake_baseline();
    uw.label = "v6-rival/wake-r2-cw-t11-r6-d28".into();
    uw.common.charm_command = CharmCommandTreatment::VerbatimPawn;
    uw.common.erosion = ErosionRule::WakeCollapse;
    uw.common.restless_labyrinth = true;
    uw.common.clock = ClockCoupling::DeckAsClock { deck_size: 28 };
    if let SoloArchetypeConfig::UsurpersWake {
        market_width,
        claim_cap_per_turn,
        obsession,
        coup,
        rival_starting_claims,
        rival_board_mode,
        auditor_spotlight,
        win_race_target,
        rival_race_target,
        ..
    } = &mut uw.archetype
    {
        *market_width = 3;
        *claim_cap_per_turn = Some(1);
        *obsession = UsurperObsession::FixedRedirectDenyStun;
        *coup = UsurperCoupRule::None;
        *rival_starting_claims = 0;
        *rival_board_mode = RivalBoardMode::ClockworkAdvance;
        *auditor_spotlight = true;
        *win_race_target = Some(11);
        *rival_race_target = Some(6);
    }
    out.push((1, uw));

    // 2: The Grand Tour (WanderingCelebrity + Strong Taste +2 + Burn-2, t=15, d30)
    let mut pt = SoloConfig::patron_tour_baseline();
    pt.label = "v6-patron/r2-wander-taste2-t15-d30".into();
    pt.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
    pt.common.restless_labyrinth = true;
    pt.common.erosion = ErosionRule::None;
    if let SoloArchetypeConfig::PatronTour {
        open_commissions,
        target_points,
        motion,
        scoring,
        taste_persona,
        taste_bonus_pts,
        restless_burn_cards,
        ..
    } = &mut pt.archetype
    {
        *open_commissions = 3;
        *target_points = 15;
        *motion = PatronMotion::WanderingCelebrity;
        *scoring = PatronScoring::StrictSightline;
        *taste_persona = true;
        *taste_bonus_pts = 2;
        *restless_burn_cards = 2;
    }
    out.push((2, pt));

    // 3: Harmonic Orbit (`nogap + Mentor`, q=4, 2 Lives, d28)
    let mut oy = SoloConfig::other_you_baseline();
    oy.label = "v6-orbit/r3-nogap-mentor-d28-l2".into();
    oy.common.clock = ClockCoupling::DeckAsClock { deck_size: 28 };
    oy.common.restless_labyrinth = true;
    if let SoloArchetypeConfig::TheOtherYou {
        tether_radius,
        max_sync_gap,
        cadence,
        goal_entries_to_bank,
        goal_quota_each,
        lives,
        choose_lead,
        synergy,
        collision_rule,
        follow_steps,
        mentor_persona,
        spent_reunion,
        ..
    } = &mut oy.archetype
    {
        *tether_radius = None;
        *max_sync_gap = None;
        *cadence = DualCadence::Both5;
        *goal_entries_to_bank = 2;
        *goal_quota_each = 4;
        *lives = 2;
        *choose_lead = true;
        *synergy = OtherYouSynergy::HarmonicOrbit;
        *collision_rule = TwinCollisionRule::LoseLife;
        *follow_steps = 5;
        *mentor_persona = true;
        *spent_reunion = false;
    }
    out.push((3, oy));

    out
}

/// Strictly stratified 4-mode `solo-v6` verbatim-pawn specialist sampler (`arch_idx = game_idx % 4`,
/// 25%/mode covering ALL 4 converged Wave-3.5 champions, 3-rung ladders, co-finalists, off-board
/// control, 25% light deck jitter, and 16% `FiLM` counterfactual ablation calibration!).
pub fn sample_solo_v6_config(round: usize, game_idx: usize) -> (u8, SoloConfig) {
    let arch_idx = (game_idx % SOLO_V6_ARCHETYPE_COUNT) as u8;
    let mut rng = SplitMix64::new(
        0xD1B5_4A32_D192_ED03u64
            .wrapping_add((round as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
            .wrapping_add((game_idx as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)),
    );
    let pick = rng.gen_range_usize(100);
    let mut cfg = match arch_idx {
        0 => {
            // Shadow Hunt: 65% Unified Zero-Burn Open-3 ladder, 20% Open-2 co-variant, 15% W2 1-goal ctrl
            let mut c = SoloConfig::shadow_hunt_baseline();
            c.common.restless_labyrinth = true;
            let (open_n, target, deck, torches, sev, bounty) = if pick < 65 {
                match pick % 4 {
                    0 => (3, 12, 28, 3, StrikeSeverity::OneTorchOnly, StalkerBountyMode::None),
                    1 => (3, 11, 28, 3, StrikeSeverity::OneTorchOnly, StalkerBountyMode::None),
                    2 => (3, 11, 30, 4, StrikeSeverity::OneTorchOnly, StalkerBountyMode::None),
                    _ => (3, 12, 26, 2, StrikeSeverity::OneTorchOnly, StalkerBountyMode::None),
                }
            } else if pick < 85 {
                let b = if pick < 75 {
                    StalkerBountyMode::None
                } else {
                    StalkerBountyMode::DareOnly
                };
                (2, 12, 28, 3, StrikeSeverity::OneTorchOnly, b)
            } else {
                (1, 9, 28, 3, StrikeSeverity::OneTorchBurn2Cards, StalkerBountyMode::None)
            };
            c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
            if let SoloArchetypeConfig::ShadowHunt {
                hunter_count,
                hunter_motion,
                hunger_ambush,
                strike_severity,
                torches: t,
                target_points,
                goal_entries_to_bank,
                strike_relocation,
                stalker_signature,
                predator_mode,
                dare_bonus,
                open_goal_count,
                stalker_bounty,
                ..
            } = &mut c.archetype
            {
                *hunter_count = 1;
                *hunter_motion = HunterMotion::LoudTriggeredOneHex;
                *hunger_ambush = false;
                *strike_severity = sev;
                *t = torches;
                *target_points = target;
                *goal_entries_to_bank = 2;
                *strike_relocation = HunterRelocation::StayPutStun1;
                *stalker_signature = true;
                *predator_mode = ShadowPredatorMode::TheGaze;
                *dare_bonus = true;
                *open_goal_count = open_n;
                *stalker_bounty = bounty;
            }
            c
        }
        1 => {
            // Auditor's Spotlight & Wake: 45% Zero-BFS Wake, 40% Zero-BFS Intact, 15% W2 Off-Board ctrl
            let mut c = SoloConfig::usurpers_wake_baseline();
            if pick < 85 {
                let is_wake = pick < 45;
                let (win_t, riv_t, deck) = if is_wake {
                    match pick % 3 {
                        0 => (11, 6, 28),
                        1 => (11, 5, 28),
                        _ => (12, 6, 28),
                    }
                } else {
                    match pick % 3 {
                        0 => (12, 6, 28),
                        1 => (11, 6, 30),
                        _ => (12, 5, 28),
                    }
                };
                c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
                c.common.erosion = if is_wake {
                    ErosionRule::WakeCollapse
                } else {
                    ErosionRule::None
                };
                c.common.restless_labyrinth = true;
                c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
                if let SoloArchetypeConfig::UsurpersWake {
                    market_width,
                    claim_cap_per_turn,
                    obsession,
                    coup,
                    rival_starting_claims,
                    rival_board_mode,
                    auditor_spotlight,
                    win_race_target,
                    rival_race_target,
                    ..
                } = &mut c.archetype
                {
                    *market_width = 3;
                    *claim_cap_per_turn = Some(1);
                    *obsession = UsurperObsession::FixedRedirectDenyStun;
                    *coup = UsurperCoupRule::None;
                    *rival_starting_claims = 0;
                    *rival_board_mode = RivalBoardMode::ClockworkAdvance;
                    *auditor_spotlight = true;
                    *win_race_target = Some(win_t);
                    *rival_race_target = Some(riv_t);
                }
            } else {
                let r_start = if pick < 93 { 4 } else { 2 };
                if let SoloArchetypeConfig::UsurpersWake {
                    obsession,
                    coup,
                    rival_starting_claims,
                    ..
                } = &mut c.archetype
                {
                    *obsession = UsurperObsession::FixedRedirectDenyStun;
                    *coup = UsurperCoupRule::SimpleCoup {
                        target: 10,
                        margin: 6,
                    };
                    *rival_starting_claims = r_start;
                }
            }
            c
        }
        2 => {
            // The Grand Tour (PatronTour): 60% WanderingCelebrity 3-rung ladder, 30% Sweep60, 10% DualLens
            let mut c = SoloConfig::patron_tour_baseline();
            c.common.restless_labyrinth = true;
            c.common.erosion = ErosionRule::None;
            let (motion, scoring, target, deck, taste, bonus) = if pick < 60 {
                match pick % 4 {
                    0 => (PatronMotion::WanderingCelebrity, PatronScoring::StrictSightline, 15, 30, true, 2),
                    1 => (PatronMotion::WanderingCelebrity, PatronScoring::StrictSightline, 13, 32, true, 2),
                    2 => (PatronMotion::WanderingCelebrity, PatronScoring::StrictSightline, 17, 30, true, 2),
                    _ => (PatronMotion::WanderingCelebrity, PatronScoring::StrictSightline, 14, 30, true, 1),
                }
            } else if pick < 90 {
                match pick % 2 {
                    0 => (PatronMotion::Rotate60Cw, PatronScoring::StrictSightline, 12, 34, true, 1),
                    _ => (PatronMotion::Rotate60Cw, PatronScoring::StrictSightline, 13, 34, true, 2),
                }
            } else {
                (PatronMotion::Rotate60Cw, PatronScoring::DualLens, 13, 34, false, 1)
            };
            c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
            if let SoloArchetypeConfig::PatronTour {
                open_commissions,
                target_points,
                motion: m,
                scoring: sc,
                taste_persona,
                taste_bonus_pts,
                restless_burn_cards,
                ..
            } = &mut c.archetype
            {
                *open_commissions = 3;
                *target_points = target;
                *m = motion;
                *sc = scoring;
                *taste_persona = taste;
                *taste_bonus_pts = bonus;
                *restless_burn_cards = 2;
            }
            c
        }
        _ => {
            // Harmonic Orbit: 45% nogap-mentor ladder, 30% nogap-lead5-shadow3, 10% gap1-lead5-shadow3, 15% W2 gap1
            let mut c = SoloConfig::other_you_baseline();
            c.common.restless_labyrinth = true;
            let (deck, lives, sync_gap, follow, mentor) = if pick < 45 {
                match pick % 3 {
                    0 => (28, 2, None, 5, true),
                    1 => (30, 3, None, 5, true),
                    _ => (32, 4, None, 5, true),
                }
            } else if pick < 75 {
                match pick % 2 {
                    0 => (30, 2, None, 3, false),
                    _ => (32, 3, None, 3, false),
                }
            } else if pick < 85 {
                (32, 3, Some(1), 3, false)
            } else {
                let (d, l) = if pick < 93 { (30, 2) } else { (32, 3) };
                (d, l, Some(1), 5, false)
            };
            c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
            if let SoloArchetypeConfig::TheOtherYou {
                tether_radius,
                max_sync_gap,
                cadence,
                goal_entries_to_bank,
                goal_quota_each,
                lives: lv,
                choose_lead,
                synergy,
                collision_rule,
                follow_steps,
                mentor_persona,
                spent_reunion,
                ..
            } = &mut c.archetype
            {
                *tether_radius = None;
                *max_sync_gap = sync_gap;
                *cadence = DualCadence::Both5;
                *goal_entries_to_bank = 2;
                *goal_quota_each = 4;
                *lv = lives;
                *choose_lead = true;
                *synergy = OtherYouSynergy::HarmonicOrbit;
                *collision_rule = TwinCollisionRule::LoseLife;
                *follow_steps = follow;
                *mentor_persona = mentor;
                *spent_reunion = false;
            }
            c
        }
    };

    // 25% light rule-parameter jitter for generalization across deck sizes
    if rng.gen_range_usize(100) < 25 {
        let mut jittered = cfg.clone();
        if let ClockCoupling::DeckAsClock { ref mut deck_size } = jittered.common.clock {
            let delta: i16 = if rng.gen_range_usize(2) == 0 { -2 } else { 2 };
            *deck_size = (i16::from(*deck_size) + delta).clamp(22, 48) as u8;
        }
        if jittered.validate().is_ok() {
            cfg = jittered;
        }
    }

    // 16% counterfactual ablation calibration so FiLM columns stay well-calibrated during paired
    // CRN `#dead-cc` AND signature-mechanic neural ablations!
    let abl_roll = rng.gen_range_usize(100);
    if abl_roll < 16 {
        let mut ablated = cfg.clone();
        if abl_roll < 8 {
            ablated.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
        } else {
            match arch_idx {
                0 => {
                    if let SoloArchetypeConfig::ShadowHunt {
                        predator_mode,
                        dare_bonus,
                        ..
                    } = &mut ablated.archetype
                    {
                        *predator_mode = ShadowPredatorMode::Classic;
                        *dare_bonus = false;
                    }
                }
                1 => {
                    if let SoloArchetypeConfig::UsurpersWake { obsession, .. } =
                        &mut ablated.archetype
                    {
                        *obsession = UsurperObsession::None;
                    }
                }
                2 => {
                    if let SoloArchetypeConfig::PatronTour {
                        taste_persona,
                        taste_bonus_pts,
                        ..
                    } = &mut ablated.archetype
                    {
                        *taste_persona = false;
                        *taste_bonus_pts = 1;
                    }
                }
                _ => {
                    if let SoloArchetypeConfig::TheOtherYou {
                        mentor_persona,
                        choose_lead,
                        synergy,
                        ..
                    } = &mut ablated.archetype
                    {
                        if *mentor_persona {
                            *mentor_persona = false;
                        } else {
                            *choose_lead = false;
                            *synergy = OtherYouSynergy::None;
                        }
                    }
                }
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
                let _ = blend_root_pwin;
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
                let _ = blend_root_pwin;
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
    // Carbon High `[HIGH-5]`: protect Large-K (`PlayCard`/overlay) samples up to `14/game`
    // before filling remaining slots (`24 - kept_large`) with spaced Small-K samples so
    // `TheOtherYou` (with ChooseLead + 2 Twins' StepMoves) gets full Large-K representation!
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
/// `1,600` (`0.5 * games`) fast off-policy negative games (half `Greedy`, half 25%-perturbed `Ismcts32`,
/// `policy_weight = 0.0`, `k = 0` value-only records -> ~35% smaller `.slrb` shards!) to eliminate
/// value optimism collapse!
/// Orders games as `[first 90% expert + first 90% off-policy || last 10% expert + last 10% off-policy]`
/// so the tail 10% of `replay-r00.slrb` is a leakage-free held-out validation split covering both!
pub fn run_warmstart_ismcts128_batch(games: usize, seed_base: u64) -> Result<SoloSelfPlayBatch> {
    let (cards, _) = default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
        .map_err(|e| anyhow::anyhow!("deck error: {e}"))?;
    let agent = SoloAgentConfig::for_tier(SoloAgentTier::Ismcts128);
    // 1:1 expert:off-policy games (`18` full vs `12` off-policy/game -> ~60/40 sample balance,
    // calibrated base-rate `mean_win ~ 0.54` instead of 86%-expert skew!).
    let neg_games = games;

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
) -> [f32; SOLO_V6_ARCHETYPE_COUNT] {
    let mut g_cnt = [0u32; SOLO_V6_ARCHETYPE_COUNT];
    let mut w_cnt = [0u32; SOLO_V6_ARCHETYPE_COUNT];
    for (ai, _, won, _, _) in per_game {
        let i = (*ai as usize).min(SOLO_V6_ARCHETYPE_COUNT - 1);
        g_cnt[i] += 1;
        if *won {
            w_cnt[i] += 1;
        }
    }
    let mut out = [0.0f32; SOLO_V6_ARCHETYPE_COUNT];
    for i in 0..SOLO_V6_ARCHETYPE_COUNT {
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
    let (arch_idx, cfg) = sample_solo_v6_config(1000, g);
    let seed = format!("solo-ws-neg-{seed_base}-g{g}");
    let Ok(mut state) = create_solo_game(&seed, cfg, cards.clone()) else {
        return (arch_idx, false, false, 0, Vec::new());
    };
    let mut rng = SplitMix64::new(
        seed_base
            .wrapping_mul(0xBF58_476D_1CE4_E5B9)
            .wrapping_add(g as u64 * 257 + 73),
    );
    let use_greedy = (g / SOLO_V6_ARCHETYPE_COUNT).is_multiple_of(2);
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
        let input_feat = encode_solo_input(&state);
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
    let (arch_idx, cfg) = sample_solo_v6_config(0, g);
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
        let dec = choose_action_with_q_policy_sims(&state, 256, 22, agent.c_puct, &mut rng);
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
    let (arch_idx, cfg) = sample_solo_v6_config(round, g);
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
                    power: labyrinth_rules::types::Power::Logic
                        | labyrinth_rules::types::Power::Brawn
                        | labyrinth_rules::types::Power::Deviance
                        | labyrinth_rules::types::Power::Creativity
                        | labyrinth_rules::types::Power::Stealth,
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
            // Carbon High `[CRITICAL-B2]`: guarantee `top_k = 8` (`>= 2` visits/action in Phase 0)
            // on ALL large-K placement/board-mutation phases during fast turns!
            sp_cfg.fast_sims.max(64)
        } else {
            sp_cfg.fast_sims
        };
        // Power-of-2 Gumbel Top-K (`16` full / `8` fast) so Phase 0 ALWAYS gets >= 2 visits/action!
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
        search_cfg.record_features = true;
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
                // Value-only fast self-play record (`k = 0`, ~35% smaller `.slrb` shards!).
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
        false,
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
    let mut arch_games = [0u32; SOLO_V6_ARCHETYPE_COUNT];
    let mut arch_wins = [0u32; SOLO_V6_ARCHETYPE_COUNT];
    let mut samples = Vec::new();
    let mut full_policy_samples = 0usize;

    for (arch_idx, comp, won, turns, mut g_samples) in per_game {
        if comp {
            completed += 1;
        }
        turns_sum += u64::from(turns);
        let ai = (arch_idx as usize).min(SOLO_V6_ARCHETYPE_COUNT - 1);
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

    let mut win_rates_by_arch = [0.0f32; SOLO_V6_ARCHETYPE_COUNT];
    for i in 0..SOLO_V6_ARCHETYPE_COUNT {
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

/// Saves a round's replay slice atomically (`SLR2` compact f16 shard) for crash-safe resumption.
pub fn save_solo_replay_shard(samples: &[SoloTrainingSample], path: &Path) -> Result<()> {
    let tmp = path.with_extension("slrb.tmp");
    let mut buf = Vec::with_capacity(samples.len() * 2048);
    buf.extend_from_slice(SLR2_MAGIC);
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
        buf.extend_from_slice(&s.root_pwin.to_le_bytes());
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
    if raw.len() < 8 || &raw[0..4] != SLR2_MAGIC {
        anyhow::bail!("invalid SLR2 shard header (expected SLR2)");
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
            anyhow::bail!("corrupt SLR2 sample k={k} > {MAX_CANDIDATE_ACTIONS}");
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
        let root_pwin = read_f32_le(&mut cur)?;
        let prog_target = read_f32_le(&mut cur)?;
        let rem_turns_target = read_f32_le(&mut cur)?;
        if cur.is_empty() {
            anyhow::bail!("truncated SLR2 archetype_idx");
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
            root_pwin,
            prog_target,
            rem_turns_target,
            archetype_idx,
        });
    }
    if !cur.is_empty() {
        anyhow::bail!("trailing bytes in SLR2 shard: {}", cur.len());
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
    fn stratified_sampler_and_slrb_roundtrip_work_across_all_4_solo_v6_archetypes() {
        assert_eq!(solo_v6_eval_configs().len(), SOLO_V6_ARCHETYPE_COUNT);
        assert_eq!(SOLO_V6_ARCHETYPE_NAMES.len(), SOLO_V6_ARCHETYPE_COUNT);
        for g in 0..200 {
            let (_, cfg) = sample_solo_v6_config(1, g);
            cfg.validate().expect("sampled solo-v5 config valid");
        }
        let net = SoloFastNet::deterministic_random(99);
        let cfg = SoloSelfPlayConfig {
            games_per_round: 4,
            fast_sims: 4,
            full_sims: 8,
            full_prob: 0.5,
            max_steps_per_game: 120,
            temp_drop_turn: 4,
        };
        let batch = run_solo_selfplay_batch(&net, 1, &cfg).expect("selfplay batch");
        assert_eq!(batch.games, 4);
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
        let (cfgs_fin, abls_fin) = crate::matrix::build_wave2_final_matrix();
        let (cfgs3, abls3) = crate::matrix::build_wave3_matrix();
        let (cfgs35, abls35) = crate::matrix::build_wave35_matrix();
        let (cfgs35_fin, abls35_fin) = crate::matrix::build_wave35_final_matrix();
        let (cfgs4, abls4) = crate::matrix::build_wave4_matrix();
        let (cfgs45, abls45) = crate::matrix::build_wave45_matrix();
        let (cfgs5, abls5) = crate::matrix::build_wave5_matrix();
        assert_eq!(cfgs2.len(), 30);
        assert_eq!(abls2.len(), 30);
        assert_eq!(cfgs25.len(), 16);
        assert_eq!(abls25.len(), 16);
        assert_eq!(cfgs_fin.len(), 21);
        assert_eq!(abls_fin.len(), 25);
        assert_eq!(cfgs3.len(), 28);
        assert_eq!(abls3.len(), 28);
        assert_eq!(cfgs35.len(), 20);
        assert_eq!(abls35.len(), 20);
        assert_eq!(cfgs35_fin.len(), 18);
        assert_eq!(abls35_fin.len(), 22);
        assert_eq!(cfgs4.len(), 24);
        assert_eq!(abls4.len(), 29);
        assert_eq!(cfgs45.len(), 20);
        assert_eq!(abls45.len(), 24);
        assert_eq!(cfgs5.len(), 21);
        assert_eq!(abls5.len(), 26);
        let (cfgs55, abls55) = crate::matrix::build_wave55_matrix();
        assert_eq!(cfgs55.len(), 7);
        assert_eq!(abls55.len(), 13);

        // Verify zero rule collisions within each screening matrix (wave2..wave55)
        for (name, cfgs, abls) in [
            ("wave2", &cfgs2, &abls2),
            ("wave25", &cfgs25, &abls25),
            ("wave2-final", &cfgs_fin, &abls_fin),
            ("wave3", &cfgs3, &abls3),
            ("wave35", &cfgs35, &abls35),
            ("wave35-final", &cfgs35_fin, &abls35_fin),
            ("wave4", &cfgs4, &abls4),
            ("wave45", &cfgs45, &abls45),
            ("wave5", &cfgs5, &abls5),
            ("wave55", &cfgs55, &abls55),
        ] {
            let mut vecs: Vec<(String, [f32; labyrinth_solo_ai::RULE_DIM])> = Vec::new();
            for c in cfgs.iter().chain(abls.iter().map(|a| &a.ablated)) {
                c.validate().expect("wave config valid");
                let rf = labyrinth_solo_ai::encode_solo_rule_features(c);
                for (prev_lbl, prev_rf) in &vecs {
                    let max_diff = rf
                        .iter()
                        .zip(prev_rf.iter())
                        .map(|(a, b)| (a - b).abs())
                        .fold(0.0f32, f32::max);
                    assert!(
                        max_diff > 1e-5,
                        "RULE_DIM collision in {name} between '{}' and '{}'!",
                        prev_lbl,
                        c.label
                    );
                }
                vecs.push((c.label.clone(), rf));
            }
        }

        // Verify bit-for-bit `RULE_DIM` checkpoint parity between Wave-3 Controls and Wave-2 Finalists!
        for (w3_lbl, w2_lbl) in [
            ("w3-rival/ctrl-offboard-r4-d48", "wake-final/r3-obs-simple-r4-d48"),
            ("w3-shadow/ctrl-1goal-t9-d28-l3", "shadow-final/r25-gaze-dare-t9-d28-l3"),
            ("w3-orbit/ctrl-gap1-l2-d30", "other-final/r3-harmonic-orbit-q4-l2-d30"),
        ] {
            let c3 = cfgs3.iter().find(|c| c.label == w3_lbl).expect("w3 ctrl");
            let c2 = cfgs_fin.iter().find(|c| c.label == w2_lbl).expect("w2 ref");
            assert_eq!(
                labyrinth_solo_ai::encode_solo_rule_features(c3),
                labyrinth_solo_ai::encode_solo_rule_features(c2),
                "Wave-3 control '{w3_lbl}' must emit bit-identical RULE_DIM to '{w2_lbl}'"
            );
        }

        // Verify Wave-3.5 delta-from-default bits are exact 0.0 on ALL Wave-3 configs!
        for c in &cfgs3 {
            let rf = labyrinth_solo_ai::encode_solo_rule_features(c);
            if c.archetype.key() == "patron-tour" {
                assert_eq!(rf[40], 0.0, "Wave-3 PatronTour out[40] must be 0.0: {}", c.label);
                assert_eq!(rf[41], 0.0, "Wave-3 PatronTour out[41] must be 0.0: {}", c.label);
            }
            if c.archetype.key() == "usurpers-wake" {
                assert_eq!(rf[57], 0.0, "Wave-3 UsurpersWake out[57] must be 0.0: {}", c.label);
                assert_eq!(rf[58], 0.0, "Wave-3 UsurpersWake out[58] must be 0.0: {}", c.label);
            }
        }

        // Verify Wave-4 new bits are exact 0.0 on ALL legacy Wave-3.5 configs!
        for c in &cfgs35 {
            let rf = labyrinth_solo_ai::encode_solo_rule_features(c);
            match c.archetype.key() {
                "the-other-you" => {
                    assert_eq!(rf[51], 0.0);
                    assert_eq!(rf[52], 0.0);
                    assert_eq!(rf[53], 0.0);
                }
                "shadow-hunt" => {
                    assert_eq!(rf[55], 0.0);
                    assert_eq!(rf[56], 0.0);
                    assert_eq!(rf[57], 0.0);
                }
                "patron-tour" => {
                    assert_eq!(rf[42], 0.0);
                    assert_eq!(rf[43], 0.0);
                    assert_eq!(rf[44], 0.0);
                    assert_eq!(rf[45], 0.0);
                }
                "usurpers-wake" => {
                    assert_eq!(rf[59], 0.0);
                }
                _ => {}
            }
        }

        // Observability invariant across ALL Wave-2 .. Wave-4 configs!
        let (cards, _) =
            default_canonical_deck("w2-obs-test", DeckGenerationConfig::default()).expect("deck");
        let mut rng = SplitMix64::new(777);
        for c in cfgs2
            .iter()
            .chain(cfgs25.iter())
            .chain(cfgs_fin.iter())
            .chain(cfgs3.iter())
            .chain(cfgs35.iter())
            .chain(cfgs35_fin.iter())
            .chain(cfgs4.iter())
            .chain(cfgs45.iter())
        {
            let st = labyrinth_solo::create_solo_game("obs-0", c.clone(), cards.clone())
                .expect("create");
            let mut det = st.clone();
            labyrinth_solo::cards::determinize_hidden_cards(&mut det, &mut rng);
            let s1 = labyrinth_solo_ai::encode_solo_state_features(&st);
            let s2 = labyrinth_solo_ai::encode_solo_state_features(&det);
            assert_eq!(s1, s2, "hidden-info leak in config '{}'", c.label);
            assert_eq!(
                labyrinth_solo_ai::active_obs_hash(&st),
                labyrinth_solo_ai::active_obs_hash(&det),
                "active_obs_hash leak in config '{}'",
                c.label
            );
        }
    }
}
