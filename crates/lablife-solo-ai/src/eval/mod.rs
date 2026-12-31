mod batch;
mod jsd;
mod score;

use crate::agents::{SoloAgentConfig, choose_action_with_policy, is_progress_value};
use crate::encoder::encode_solo_rule_features;
use crate::error::SoloAiError;
use crate::fast_net::{SoloFastNet, SoloFastWorkspace};
use crate::gumbel::{SoloGumbelConfig, run_solo_gumbel_mcts_with_cache};
use lablife_rules::types::{CardDef, Power};
use lablife_solo::config::{SoloArchetypeConfig, SoloConfig};
use lablife_solo::engine::{apply_action_mut, create_solo_game};
use lablife_solo::types::{ArchetypeState, SoloOutcome, SoloPhase, SoloState, SplitMix64};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

pub use batch::play_solo_games_with_net_batched;
pub use jsd::{
    compute_policy_jsd, measure_identity_policy_jsd, measure_identity_policy_jsd_seed,
    measure_identity_policy_jsd_seed_with_net, measure_identity_policy_jsd_with_net,
    measure_paired_crn_policy_jsd, measure_paired_crn_policy_jsd_seed,
    measure_paired_crn_policy_jsd_seed_with_net, measure_paired_crn_policy_jsd_with_net,
    reduce_jsd_samples,
};
pub use score::{
    SOLO_SCORE_VERSION_PREFIX, SOLO_SCREEN_SCORE_VERSION_PREFIX, SoloAblationSignal,
    SoloScoreBreakdown, compute_solo_score, compute_solo_screen_score, paired_win_delta_se,
    summarize_results,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SoloGameResult {
    pub seed: String,
    pub won: bool,
    pub defeat_reason: Option<String>,
    pub turns: u32,
    pub steps: u32,
    pub progress_norm: f32,
    pub zero_exit_rate: f32,
    pub pure_rotary_rate: f32,
    pub stall_rotary_rate: f32,
    pub unique_coord_ratio: f32,
    pub scoring_entries: u32,
    pub unique_scored_coords_cnt: u32,
    pub charm_cmd_offered: u32,
    pub charm_cmd_picked: u32,
    pub sanctuary_uses: u32,
    pub power_offered: [u32; 16],
    pub power_picked: [u32; 16],
    pub clutch: bool,
    /// True hopeless-turn fraction (`est_p_win < 0.05` ONLY; winning closure tracked separately!).
    pub walking_dead_frac: f32,
    pub solved_ahead_frac: f32,
    pub avg_q_gap: f32,
    pub avg_q_consequence: f32,
    pub max_no_progress_streak: u32,
    pub mode_metrics: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SoloEvalSummary {
    pub config_id: String,
    pub archetype: String,
    pub label: String,
    pub agent_tier: String,
    pub num_games: u32,
    pub win_rate: f32,
    pub avg_turns: f32,
    pub avg_progress_norm: f32,
    pub zero_exit_rate: f32,
    pub pure_rotary_rate: f32,
    pub stall_rotary_rate: f32,
    pub unique_coord_ratio: f32,
    pub charm_cmd_pick_rate: f32,
    pub charm_cmd_offer_rate: f32,
    pub sanctuary_use_rate: f32,
    pub clutch_rate: f32,
    pub walking_dead_frac: f32,
    pub avg_q_gap: f32,
    pub avg_max_no_progress: f32,
    pub min_power_pick_rate: f32,
    pub defeat_reasons: BTreeMap<String, u32>,
    pub power_offered: [u32; 16],
    pub power_picked: [u32; 16],
    pub mode_metrics: BTreeMap<String, f64>,
}

pub fn play_solo_game(
    seed: &str,
    config: SoloConfig,
    cards: Arc<[CardDef]>,
    agent: SoloAgentConfig,
    action_seed: u64,
) -> Result<SoloGameResult, SoloAiError> {
    let mut state = create_solo_game(seed, config, cards)?;
    let mut rng = SplitMix64::new(action_seed);

    let mut q_gap_sum = 0.0f32;
    let mut q_cons_sum = 0.0f32;
    let mut decision_count = 0u32;
    let mut hopeless_decisions = 0u32;
    let mut solved_ahead_decisions = 0u32;
    let mut pwin_trace: Vec<(u32, f32)> = Vec::with_capacity(64);

    for _ in 0..700 {
        if matches!(state.phase, SoloPhase::GameOver { .. }) {
            break;
        }
        let dec = choose_action_with_policy(&state, agent, &mut rng);
        if !dec.is_forced {
            q_gap_sum += dec.q_gap;
            q_cons_sum += dec.q_consequence;
            decision_count += 1;
            pwin_trace.push((state.turn, dec.est_p_win));
            if dec.est_p_win < 0.05 {
                hopeless_decisions += 1;
            } else if dec.est_p_win > 0.97 {
                solved_ahead_decisions += 1;
            }
        }
        apply_action_mut(&mut state, dec.action)?;
    }

    let denom = decision_count.max(1) as f32;
    Ok(extract_game_result(
        seed,
        &state,
        if decision_count > 0 {
            q_gap_sum / denom
        } else {
            0.0
        },
        if decision_count > 0 {
            q_cons_sum / denom
        } else {
            0.0
        },
        if decision_count > 0 {
            hopeless_decisions as f32 / denom
        } else {
            0.0
        },
        if decision_count > 0 {
            solved_ahead_decisions as f32 / denom
        } else {
            0.0
        },
        &pwin_trace,
    ))
}

/// Plays a complete solo game using `SoloFastNet` + Observation-Keyed Gumbel-16 MCTS,
/// precomputing `SoloRuleCache` and allocating `SoloFastWorkspace` ONCE per game!
pub fn play_solo_game_with_net(
    seed: &str,
    config: SoloConfig,
    cards: Arc<[CardDef]>,
    net: &SoloFastNet,
    search_cfg: SoloGumbelConfig,
    action_seed: u64,
) -> Result<SoloGameResult, SoloAiError> {
    let rule_feat = encode_solo_rule_features(&config);
    let rule_cache = net.prepare_rule_cache(&rule_feat);
    let mut ws = SoloFastWorkspace::new();
    let mut state = create_solo_game(seed, config, cards)?;
    let mut rng = SplitMix64::new(action_seed);

    let mut q_gap_sum = 0.0f32;
    let mut q_cons_sum = 0.0f32;
    let mut decision_count = 0u32;
    let mut hopeless_decisions = 0u32;
    let mut solved_ahead_decisions = 0u32;
    let mut pwin_trace: Vec<(u32, f32)> = Vec::with_capacity(64);

    for _ in 0..700 {
        if matches!(state.phase, SoloPhase::GameOver { .. }) {
            break;
        }
        let outcome = run_solo_gumbel_mcts_with_cache(
            &state,
            net,
            &rule_cache,
            &mut ws,
            search_cfg,
            &mut rng,
        );
        if !outcome.is_forced {
            q_gap_sum += outcome.q_gap;
            q_cons_sum += outcome.q_consequence;
            decision_count += 1;
            pwin_trace.push((state.turn, outcome.est_p_win));
            if outcome.est_p_win < 0.05 {
                hopeless_decisions += 1;
            } else if outcome.est_p_win > 0.97 {
                solved_ahead_decisions += 1;
            }
        }
        apply_action_mut(&mut state, outcome.action)?;
    }

    let denom = decision_count.max(1) as f32;
    Ok(extract_game_result(
        seed,
        &state,
        if decision_count > 0 {
            q_gap_sum / denom
        } else {
            0.0
        },
        if decision_count > 0 {
            q_cons_sum / denom
        } else {
            0.0
        },
        if decision_count > 0 {
            hopeless_decisions as f32 / denom
        } else {
            0.0
        },
        if decision_count > 0 {
            solved_ahead_decisions as f32 / denom
        } else {
            0.0
        },
        &pwin_trace,
    ))
}

fn extract_game_result(
    seed: &str,
    state: &SoloState,
    avg_q_gap: f32,
    avg_q_consequence: f32,
    walking_dead_frac: f32,
    solved_ahead_frac: f32,
    pwin_trace: &[(u32, f32)],
) -> SoloGameResult {
    let (won, defeat_reason) = match state.phase {
        SoloPhase::GameOver {
            outcome: SoloOutcome::Victory,
        } => (true, None),
        SoloPhase::GameOver {
            outcome: SoloOutcome::Defeat(r),
        } => (false, Some(format!("{r:?}"))),
        SoloPhase::ChooseLead
        | SoloPhase::ChooseTurnOrder
        | SoloPhase::PlayCard { .. }
        | SoloPhase::ChoosePower { .. }
        | SoloPhase::ResolvePower { .. }
        | SoloPhase::Move { .. }
        | SoloPhase::ChooseSwapGoal { .. }
        | SoloPhase::ChooseLuckDiscard { .. } => (false, Some("ActionCapExceeded".into())),
    };

    let cc_off = state.telemetry.power_offered[Power::Charm.index()]
        + state.telemetry.power_offered[Power::Command.index()];
    let cc_pick = state.telemetry.power_picked[Power::Charm.index()]
        + state.telemetry.power_picked[Power::Command.index()];

    let zero_exit_rate = if state.telemetry.total_move_phases > 0 {
        state.telemetry.zero_exit_move_phases as f32 / state.telemetry.total_move_phases as f32
    } else {
        0.0
    };
    let pure_rotary_rate = if state.telemetry.total_move_phases > 0 {
        state.telemetry.pure_rotary_move_phases as f32 / state.telemetry.total_move_phases as f32
    } else {
        0.0
    };
    let stall_rotary_rate = if state.telemetry.total_move_phases > 0 {
        state.telemetry.stall_rotary_move_phases as f32 / state.telemetry.total_move_phases as f32
    } else {
        0.0
    };
    let scoring_entries = state.telemetry.scoring_entries;
    let unique_scored_coords_cnt = state.telemetry.unique_scored_coords.len() as u32;
    let unique_coord_ratio = if scoring_entries > 0 {
        unique_scored_coords_cnt as f32 / scoring_entries as f32
    } else {
        1.0
    };

    // Legacy off-board UsurpersWake without win_race_target always finishes when deck empties,
    // so `low_clock` is only meaningful on First-to-N races and all other archetypes!
    let is_legacy_deckout_wake = matches!(
        state.config.archetype,
        SoloArchetypeConfig::UsurpersWake {
            win_race_target: None,
            ..
        }
    );
    let low_clock = !is_legacy_deckout_wake && state.remaining_clock() <= 3;
    let low_life = match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::TheOtherYou {
                zero_death_burn_cards,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) => *zero_death_burn_cards == 0 && oy.lives <= 1,
        (_, ArchetypeState::ShadowHunt(sh)) => sh.torches <= 1,
        (
            SoloArchetypeConfig::UsurpersWake {
                net_target,
                win_race_target,
                rival_race_target,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            if let Some(wt) = win_race_target {
                let rt = rival_race_target.unwrap_or(*wt) as usize;
                uw.rival_claimed.len() + 2 >= rt
            } else {
                let net = uw.player_claimed.len() as i16 - uw.hazard_debt;
                let margin = (net - uw.rival_claimed.len() as i16).min(net - *net_target);
                margin <= 2
            }
        }
        _ => false,
    };
    let clutch = won && (low_clock || low_life);

    let mut mode_metrics = BTreeMap::new();
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            mode_metrics.insert(
                "tether_violations".into(),
                f64::from(state.telemetry.tether_violations),
            );
            mode_metrics.insert("sync_blocks".into(), f64::from(state.telemetry.sync_blocks));
            mode_metrics.insert(
                "partner_collisions".into(),
                f64::from(state.telemetry.partner_collisions),
            );
            mode_metrics.insert(
                "banked_total".into(),
                (oy.banked_a.len() + oy.banked_b.len()) as f64,
            );
            mode_metrics.insert("synergy_triggers".into(), f64::from(oy.synergy_triggers));
            mode_metrics.insert("goal_swaps".into(), f64::from(oy.goal_swaps));
            mode_metrics.insert("mentor_triggers".into(), f64::from(oy.mentor_triggers));
            mode_metrics.insert(
                "eye_contact_triggers".into(),
                f64::from(oy.eye_contact_triggers),
            );
        }
        ArchetypeState::ShadowHunt(sh) => {
            mode_metrics.insert(
                "hunter_strikes".into(),
                f64::from(state.telemetry.hunter_strikes),
            );
            mode_metrics.insert(
                "hunter_devours".into(),
                f64::from(state.telemetry.hunter_devours),
            );
            mode_metrics.insert(
                "hunter_ambushes".into(),
                f64::from(state.telemetry.hunter_ambushes),
            );
            mode_metrics.insert("points".into(), f64::from(sh.points));
            mode_metrics.insert("dares_scored".into(), f64::from(sh.dares_scored));
            mode_metrics.insert("bounties_scored".into(), f64::from(sh.bounties_scored));
            mode_metrics.insert("gaze_strikes".into(), f64::from(sh.gaze_strikes));
            mode_metrics.insert(
                "blood_scent_strikes".into(),
                f64::from(sh.blood_scent_strikes),
            );
        }
        ArchetypeState::UsurpersWake(uw) => {
            mode_metrics.insert("player_claimed".into(), uw.player_claimed.len() as f64);
            mode_metrics.insert("rival_claimed".into(), uw.rival_claimed.len() as f64);
            mode_metrics.insert("rival_steals".into(), f64::from(uw.rival_steals));
            mode_metrics.insert("rival_denials".into(), f64::from(uw.rival_denials));
            mode_metrics.insert("hazard_debt".into(), f64::from(uw.hazard_debt));
            mode_metrics.insert(
                "obsession_triggers".into(),
                f64::from(uw.obsession_triggers),
            );
            mode_metrics.insert(
                "ended_by_coup".into(),
                if uw.ended_by_coup { 1.0 } else { 0.0 },
            );
            mode_metrics.insert("score_points".into(), f64::from(uw.score_points));
            mode_metrics.insert("spotlight_heists".into(), f64::from(uw.spotlight_heists));
            mode_metrics.insert("spotlight_catches".into(), f64::from(uw.spotlight_catches));
        }
        ArchetypeState::PatronTour(pt) => {
            mode_metrics.insert("points".into(), f64::from(pt.points));
            mode_metrics.insert(
                "banked_commissions".into(),
                pt.banked_commissions.len() as f64,
            );
            mode_metrics.insert("vistas_scored".into(), f64::from(pt.vistas_scored));
            mode_metrics.insert("dual_lens_scored".into(), f64::from(pt.dual_lens_scored));
            mode_metrics.insert("taste_bonuses".into(), f64::from(pt.taste_bonuses));
            mode_metrics.insert("restless_burns".into(), f64::from(pt.restless_burns));
            mode_metrics.insert("diva_selfies".into(), f64::from(pt.diva_selfies));
        }
    }
    // Dramatic-structure telemetry (aligned with SoloCQR v2 contract + Audit Loop 2 L3):
    // - `victory_lap_frac`: fraction of turns in the CONSECUTIVE winning tail where p_win > 0.95
    //   beyond 2 closing turns (`tail_high.saturating_sub(2) / final_turn`).
    // - `late_reversal`: p_win crossed 0.50 in the final third of decisions OR on terminal outcome.
    // - `live_finish`: genuine outcome uncertainty (`p_win in [0.15, 0.85]`) in final 3 turns `[T-2..=T]`.
    // - `close_defeat`: lost with progress_norm >= 0.78 (within ~1 goal/contract/claim of victory!).
    let progress_norm = is_progress_value(state);
    let final_turn = state.telemetry.turns.max(1);
    let mut turn_pwin: Vec<(u32, f32)> = Vec::with_capacity(final_turn as usize);
    let mut live_in_last_3 = false;
    for &(t, pw) in pwin_trace {
        if let Some(last) = turn_pwin.last_mut()
            && last.0 == t
        {
            last.1 = pw;
        } else {
            turn_pwin.push((t, pw));
        }
        if t.saturating_add(2) >= final_turn && (0.15..=0.85).contains(&pw) {
            live_in_last_3 = true;
        }
    }
    let tail_high_turns = if won {
        turn_pwin
            .iter()
            .rev()
            .take_while(|&&(_, pw)| pw > 0.95)
            .count()
    } else {
        0
    };
    let victory_lap_frac =
        f64::from(tail_high_turns.saturating_sub(2) as u32) / f64::from(final_turn);
    let tail_start = (pwin_trace.len() * 2) / 3;
    let internal_reversal = pwin_trace[tail_start..]
        .windows(2)
        .any(|w| (w[0].1 < 0.50 && w[1].1 >= 0.50) || (w[0].1 >= 0.50 && w[1].1 < 0.50));
    let terminal_reversal = pwin_trace
        .last()
        .is_some_and(|&(_, last_pw)| (last_pw < 0.50 && won) || (last_pw >= 0.50 && !won));
    let late_reversal = internal_reversal || terminal_reversal;
    let live_finish = live_in_last_3;
    let close_defeat = !won && progress_norm >= 0.78;

    mode_metrics.insert(
        "cards_eroded".into(),
        f64::from(state.telemetry.cards_eroded),
    );
    mode_metrics.insert(
        "peak_board_cards".into(),
        f64::from(state.telemetry.peak_board_cards),
    );
    mode_metrics.insert("solved_ahead_frac".into(), f64::from(solved_ahead_frac));
    mode_metrics.insert("victory_lap_frac".into(), victory_lap_frac);
    mode_metrics.insert(
        "late_reversal_rate".into(),
        f64::from(u8::from(late_reversal)),
    );
    mode_metrics.insert("live_finish_rate".into(), f64::from(u8::from(live_finish)));
    mode_metrics.insert(
        "close_defeat_rate".into(),
        f64::from(u8::from(close_defeat)),
    );
    mode_metrics.insert("avg_q_consequence".into(), f64::from(avg_q_consequence));
    mode_metrics.insert(
        "two_power_chains".into(),
        state.telemetry.two_power_chain_counts.len() as f64,
    );

    SoloGameResult {
        seed: seed.to_string(),
        won,
        defeat_reason,
        turns: final_turn,
        steps: state.telemetry.total_steps,
        progress_norm,
        zero_exit_rate,
        pure_rotary_rate,
        stall_rotary_rate,
        unique_coord_ratio,
        scoring_entries,
        unique_scored_coords_cnt,
        charm_cmd_offered: cc_off,
        charm_cmd_picked: cc_pick,
        sanctuary_uses: state.telemetry.sanctuary_uses,
        power_offered: state.telemetry.power_offered,
        power_picked: state.telemetry.power_picked,
        clutch,
        walking_dead_frac,
        solved_ahead_frac,
        avg_q_gap,
        avg_q_consequence,
        max_no_progress_streak: state.telemetry.max_no_progress_streak,
        mode_metrics,
    }
}
