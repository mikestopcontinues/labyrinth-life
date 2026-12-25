use crate::agents::{
    choose_action_with_policy, is_progress_value, SoloAgentConfig, SoloAgentTier,
};
use crate::fast_net::SoloFastNet;
use crate::gumbel::{run_solo_gumbel_mcts, SoloGumbelConfig};
use labyrinth_rules::types::{CardDef, Power};
use labyrinth_solo::config::SoloConfig;
use labyrinth_solo::engine::{apply_action, create_solo_game};
use labyrinth_solo::types::{ArchetypeState, SoloAction, SoloOutcome, SoloPhase, SoloState, SplitMix64};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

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
    pub charm_cmd_offered: u32,
    pub charm_cmd_picked: u32,
    pub sanctuary_uses: u32,
    pub power_offered: [u32; 16],
    pub power_picked: [u32; 16],
    pub clutch: bool,
    pub walking_dead_frac: f32,
    pub avg_q_gap: f32,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SoloScoreBreakdown {
    pub total: f32,
    pub sk: f32,
    pub dr: f32,
    pub tn: f32,
    pub ae: f32,
    pub sf: f32,
    pub mn: f32,
    pub pass_phase0: bool,
    pub notes: String,
}

pub fn play_solo_game(
    seed: &str,
    config: SoloConfig,
    cards: Arc<[CardDef]>,
    agent: SoloAgentConfig,
    action_seed: u64,
) -> Result<SoloGameResult, String> {
    let mut state = create_solo_game(seed, config, cards)?;
    let mut rng = SplitMix64::new(action_seed);

    let mut q_gap_sum = 0.0f32;
    let mut decision_count = 0u32;
    let mut walking_dead_decisions = 0u32;

    for _ in 0..700 {
        if matches!(state.phase, SoloPhase::GameOver { .. }) {
            break;
        }
        let (act, dist, q_gap, p_win) = choose_action_with_policy(&state, agent, &mut rng);
        if dist.len() > 1 {
            q_gap_sum += q_gap;
            decision_count += 1;
            if p_win < 0.03 || p_win > 0.97 {
                walking_dead_decisions += 1;
            }
        }
        state = apply_action(&state, act)?;
    }

    Ok(extract_game_result(
        seed,
        &state,
        if decision_count > 0 {
            q_gap_sum / decision_count as f32
        } else {
            0.0
        },
        if decision_count > 0 {
            walking_dead_decisions as f32 / decision_count as f32
        } else {
            0.0
        },
    ))
}

/// Plays a complete solo game using `SoloFastNet` + Observation-Keyed Gumbel-16 MCTS (`pol` when
/// `search_cfg.sims == 0`, or `az` when `search_cfg.sims > 0`). Uses calibrated `est_p_win` from
/// `val_pwin` for `walking_dead_frac`!
pub fn play_solo_game_with_net(
    seed: &str,
    config: SoloConfig,
    cards: Arc<[CardDef]>,
    net: &SoloFastNet,
    search_cfg: SoloGumbelConfig,
    action_seed: u64,
) -> Result<SoloGameResult, String> {
    let mut state = create_solo_game(seed, config, cards)?;
    let mut rng = SplitMix64::new(action_seed);

    let mut q_gap_sum = 0.0f32;
    let mut decision_count = 0u32;
    let mut walking_dead_decisions = 0u32;

    for _ in 0..700 {
        if matches!(state.phase, SoloPhase::GameOver { .. }) {
            break;
        }
        let outcome = run_solo_gumbel_mcts(&state, net, search_cfg, &mut rng);
        if !outcome.is_forced {
            q_gap_sum += outcome.q_gap;
            decision_count += 1;
            if outcome.est_p_win < 0.03 || outcome.est_p_win > 0.97 {
                walking_dead_decisions += 1;
            }
        }
        state = apply_action(&state, outcome.action)?;
    }

    Ok(extract_game_result(
        seed,
        &state,
        if decision_count > 0 {
            q_gap_sum / decision_count as f32
        } else {
            0.0
        },
        if decision_count > 0 {
            walking_dead_decisions as f32 / decision_count as f32
        } else {
            0.0
        },
    ))
}

/// Paired CRN counterfactual policy JSD using `SoloFastNet` + Gumbel-16 MCTS across mid-game
/// Turns `2, 6, 10, 14`.
pub fn measure_paired_crn_policy_jsd_with_net(
    base: &SoloConfig,
    ablated: &SoloConfig,
    cards: &Arc<[CardDef]>,
    net: &SoloFastNet,
    search_cfg: SoloGumbelConfig,
    num_seeds: u32,
    seed_prefix: &str,
) -> Result<f32, String> {
    const SAMPLE_TURNS: [u32; 4] = [2, 6, 10, 14];
    let pol_cfg = SoloGumbelConfig::policy_only();
    let ablated_arc = Arc::new(ablated.clone());
    let mut jsd_sum = 0.0f32;
    let mut samples = 0u32;

    for i in 0..num_seeds {
        let seed = format!("{seed_prefix}:{i}");
        let mut s_base = create_solo_game(&seed, base.clone(), cards.clone())?;
        let mut advance_rng = SplitMix64::new(0x5A17_u64.wrapping_add(u64::from(i) * 131));
        let mut sampled_play_turn = 0u32;
        let mut sampled_power_turn = 0u32;

        for step in 0..320u32 {
            if matches!(s_base.phase, SoloPhase::GameOver { .. }) || s_base.turn > 14 {
                break;
            }
            let on_sample_turn = SAMPLE_TURNS.contains(&s_base.turn);
            let want_play = on_sample_turn
                && matches!(s_base.phase, SoloPhase::PlayCard { .. })
                && sampled_play_turn != s_base.turn;
            let want_power = on_sample_turn
                && matches!(s_base.phase, SoloPhase::ChoosePower { .. })
                && sampled_power_turn != s_base.turn;

            if want_play || want_power {
                if want_play {
                    sampled_play_turn = s_base.turn;
                } else {
                    sampled_power_turn = s_base.turn;
                }
                let mut s_cf = s_base.clone();
                s_cf.config = ablated_arc.clone();
                if ablated.common.erosion == labyrinth_solo::config::ErosionRule::None {
                    s_cf.primary_triggered_hex = None;
                    if let ArchetypeState::OtherYou(oy) = &mut s_cf.mode {
                        oy.partner_triggered_hex = None;
                    }
                }
                let crn_seed = 0x1337_u64
                    .wrapping_add(u64::from(i) * 97)
                    .wrapping_add(u64::from(step) * 31);
                let mut rng_b = SplitMix64::new(crn_seed);
                let mut rng_a = SplitMix64::new(crn_seed);
                let out_b = run_solo_gumbel_mcts(&s_base, net, search_cfg, &mut rng_b);
                let out_a = run_solo_gumbel_mcts(&s_cf, net, search_cfg, &mut rng_a);
                if !out_b.is_forced || !out_a.is_forced {
                    jsd_sum += compute_policy_jsd(&out_b.improved_policy, &out_a.improved_policy);
                    samples += 1;
                }
                s_base = apply_action(&s_base, out_b.action)?;
            } else {
                let out = run_solo_gumbel_mcts(&s_base, net, pol_cfg, &mut advance_rng);
                s_base = apply_action(&s_base, out.action)?;
            }
        }
    }
    Ok(if samples > 0 {
        jsd_sum / samples as f32
    } else {
        0.0
    })
}

fn extract_game_result(
    seed: &str,
    state: &SoloState,
    avg_q_gap: f32,
    walking_dead_frac: f32,
) -> SoloGameResult {
    let (won, defeat_reason) = match state.phase {
        SoloPhase::GameOver {
            outcome: SoloOutcome::Victory,
        } => (true, None),
        SoloPhase::GameOver {
            outcome: SoloOutcome::Defeat(r),
        } => (false, Some(format!("{r:?}"))),
        SoloPhase::SetupAssignTributes
        | SoloPhase::ChooseTurnOrder
        | SoloPhase::PlayCard { .. }
        | SoloPhase::ChoosePower { .. }
        | SoloPhase::ResolvePower { .. }
        | SoloPhase::Move { .. }
        | SoloPhase::ChooseSwapGoal { .. }
        | SoloPhase::ChooseLuckDiscard { .. }
        | SoloPhase::ChooseOuroborosRewardRotate
        | SoloPhase::ChooseCasingTheft { .. }
        | SoloPhase::ChoosePeekOrder { .. } => (false, Some("ActionCapExceeded".into())),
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
    let unique_coord_ratio = if state.telemetry.scoring_entries > 0 {
        state.telemetry.unique_scored_coords.len() as f32 / state.telemetry.scoring_entries as f32
    } else {
        0.0
    };

    let low_clock = state.remaining_clock() <= 3;
    let low_life = match &state.mode {
        ArchetypeState::OtherYou(oy) => oy.lives <= 1,
        ArchetypeState::ShadowHunt(sh) => sh.torches <= 1,
        ArchetypeState::DevilsArithmetic(da) => da.lives <= 1,
        ArchetypeState::NoHonor(nh) => nh.lives <= 1 || nh.escapes_remaining <= 1,
        ArchetypeState::Ferryman(f) => f.travel_allowance <= 1,
        ArchetypeState::Ouroboros(ob) => ob.lives <= 1,
        ArchetypeState::UsurpersWake(uw) => {
            (uw.player_claimed.len() as i16 - uw.rival_claimed.len() as i16).abs() <= 1
        }
    };
    let clutch = won && (low_clock || low_life);

    let mut mode_metrics = BTreeMap::new();
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            mode_metrics.insert("tether_violations".into(), f64::from(state.telemetry.tether_violations));
            mode_metrics.insert("sync_blocks".into(), f64::from(state.telemetry.sync_blocks));
            mode_metrics.insert("partner_collisions".into(), f64::from(state.telemetry.partner_collisions));
            mode_metrics.insert("banked_total".into(), (oy.banked_a.len() + oy.banked_b.len()) as f64);
        }
        ArchetypeState::ShadowHunt(sh) => {
            mode_metrics.insert("hunter_strikes".into(), f64::from(state.telemetry.hunter_strikes));
            mode_metrics.insert("hunter_devours".into(), f64::from(state.telemetry.hunter_devours));
            mode_metrics.insert("hunter_ambushes".into(), f64::from(state.telemetry.hunter_ambushes));
            mode_metrics.insert("points".into(), f64::from(sh.points));
        }
        ArchetypeState::DevilsArithmetic(da) => {
            mode_metrics.insert("overpay_events".into(), f64::from(da.overpay_events));
            mode_metrics.insert("tributes_left".into(), f64::from(da.tribute_counts.iter().sum::<u8>()));
            mode_metrics.insert("contradiction_sum".into(), f64::from(da.contradiction_scores.iter().sum::<u8>()));
        }
        ArchetypeState::NoHonor(nh) => {
            mode_metrics.insert("busts".into(), f64::from(nh.busts));
            mode_metrics.insert("max_haul_seen".into(), f64::from(nh.max_haul_seen));
            mode_metrics.insert("bank_len".into(), nh.bank.len() as f64);
            mode_metrics.insert("bank_points".into(), f64::from(nh.bank_points));
            mode_metrics.insert("cash_outs".into(), nh.cash_out_sizes.len() as f64);
        }
        ArchetypeState::UsurpersWake(uw) => {
            mode_metrics.insert("player_claimed".into(), uw.player_claimed.len() as f64);
            mode_metrics.insert("rival_claimed".into(), uw.rival_claimed.len() as f64);
            mode_metrics.insert("rival_steals".into(), f64::from(uw.rival_steals));
            mode_metrics.insert("rival_denials".into(), f64::from(uw.rival_denials));
            mode_metrics.insert("hazard_debt".into(), f64::from(uw.hazard_debt));
        }
        ArchetypeState::Ferryman(f) => {
            mode_metrics.insert("delivered_fares".into(), f.delivered_fares.len() as f64);
            mode_metrics.insert("total_pickups".into(), f64::from(f.total_pickups));
            mode_metrics.insert("total_validations".into(), f64::from(f.total_validations));
            mode_metrics.insert("allowance_left".into(), f64::from(f.travel_allowance));
        }
        ArchetypeState::Ouroboros(ob) => {
            mode_metrics.insert("circuit_complete".into(), if ob.circuit_complete { 1.0 } else { 0.0 });
            mode_metrics.insert("circuit_length_cards".into(), f64::from(ob.circuit_length_cards));
            mode_metrics.insert("scoring_entries".into(), f64::from(state.telemetry.scoring_entries));
        }
    }
    mode_metrics.insert("cards_eroded".into(), f64::from(state.telemetry.cards_eroded));
    mode_metrics.insert("peak_board_cards".into(), f64::from(state.telemetry.peak_board_cards));

    SoloGameResult {
        seed: seed.to_string(),
        won,
        defeat_reason,
        turns: state.telemetry.turns.max(1),
        steps: state.telemetry.total_steps,
        progress_norm: is_progress_value(state),
        zero_exit_rate,
        pure_rotary_rate,
        stall_rotary_rate,
        unique_coord_ratio,
        charm_cmd_offered: cc_off,
        charm_cmd_picked: cc_pick,
        sanctuary_uses: state.telemetry.sanctuary_uses,
        power_offered: state.telemetry.power_offered,
        power_picked: state.telemetry.power_picked,
        clutch,
        walking_dead_frac,
        avg_q_gap,
        max_no_progress_streak: state.telemetry.max_no_progress_streak,
        mode_metrics,
    }
}

pub fn summarize_results(
    cfg: &SoloConfig,
    tier: SoloAgentTier,
    results: &[SoloGameResult],
) -> SoloEvalSummary {
    let n = results.len().max(1) as f32;
    let mut win_cnt = 0u32;
    let mut turns_sum = 0.0f32;
    let mut prog_sum = 0.0f32;
    let mut zero_sum = 0.0f32;
    let mut rotary_sum = 0.0f32;
    let mut stall_sum = 0.0f32;
    let mut uniq_sum = 0.0f32;
    let mut cc_off = 0u32;
    let mut cc_pick = 0u32;
    let mut sanc_sum = 0u32;
    let mut clutch_cnt = 0u32;
    let mut wd_sum = 0.0f32;
    let mut q_gap_sum = 0.0f32;
    let mut noprog_sum = 0.0f32;
    let mut defeat_reasons = BTreeMap::new();
    let mut power_offered = [0u32; 16];
    let mut power_picked = [0u32; 16];
    let mut mode_sums: BTreeMap<String, f64> = BTreeMap::new();

    for r in results {
        if r.won {
            win_cnt += 1;
        }
        if let Some(ref dr) = r.defeat_reason {
            *defeat_reasons.entry(dr.clone()).or_insert(0) += 1;
        }
        turns_sum += r.turns as f32;
        prog_sum += r.progress_norm;
        zero_sum += r.zero_exit_rate;
        rotary_sum += r.pure_rotary_rate;
        stall_sum += r.stall_rotary_rate;
        uniq_sum += r.unique_coord_ratio;
        cc_off += r.charm_cmd_offered;
        cc_pick += r.charm_cmd_picked;
        sanc_sum += r.sanctuary_uses;
        if r.clutch {
            clutch_cnt += 1;
        }
        wd_sum += r.walking_dead_frac;
        q_gap_sum += r.avg_q_gap;
        noprog_sum += r.max_no_progress_streak as f32;
        for i in 0..16 {
            power_offered[i] += r.power_offered[i];
            power_picked[i] += r.power_picked[i];
        }
        for (k, v) in &r.mode_metrics {
            *mode_sums.entry(k.clone()).or_insert(0.0) += *v;
        }
    }

    let mode_metrics = mode_sums
        .into_iter()
        .map(|(k, v)| (k, v / f64::from(n)))
        .collect();

    let mut min_rate = 1.0f32;
    let mut any_offered = false;
    for i in 0..16 {
        if power_offered[i] > 0 {
            any_offered = true;
            let r = power_picked[i] as f32 / power_offered[i] as f32;
            min_rate = min_rate.min(r);
        }
    }
    if !any_offered {
        min_rate = 0.0;
    }

    SoloEvalSummary {
        config_id: cfg.config_id(),
        archetype: cfg.archetype.key().to_string(),
        label: cfg.label.clone(),
        agent_tier: tier.as_str().to_string(),
        num_games: results.len() as u32,
        win_rate: win_cnt as f32 / n,
        avg_turns: turns_sum / n,
        avg_progress_norm: prog_sum / n,
        zero_exit_rate: zero_sum / n,
        pure_rotary_rate: rotary_sum / n,
        stall_rotary_rate: stall_sum / n,
        unique_coord_ratio: uniq_sum / n,
        charm_cmd_pick_rate: if cc_off > 0 {
            cc_pick as f32 / cc_off as f32
        } else {
            0.0
        },
        charm_cmd_offer_rate: cc_off as f32 / n,
        sanctuary_use_rate: sanc_sum as f32 / n,
        clutch_rate: clutch_cnt as f32 / n,
        walking_dead_frac: wd_sum / n,
        avg_q_gap: q_gap_sum / n,
        avg_max_no_progress: noprog_sum / n,
        min_power_pick_rate: min_rate,
        defeat_reasons,
        power_offered,
        power_picked,
        mode_metrics,
    }
}

/// Jensen-Shannon divergence between two action distributions (in `[0, ln 2]`).
pub fn compute_policy_jsd(p: &[(SoloAction, f32)], q: &[(SoloAction, f32)]) -> f32 {
    let mut keys: Vec<SoloAction> = Vec::with_capacity(p.len() + q.len());
    for &(a, _) in p {
        if !keys.contains(&a) {
            keys.push(a);
        }
    }
    for &(a, _) in q {
        if !keys.contains(&a) {
            keys.push(a);
        }
    }
    let prob = |list: &[(SoloAction, f32)], act: SoloAction| -> f32 {
        list.iter().find(|(a, _)| *a == act).map_or(0.0, |x| x.1)
    };
    let mut jsd = 0.0f32;
    for a in keys {
        let pa = prob(p, a);
        let qa = prob(q, a);
        let m = f32::midpoint(pa, qa);
        if pa > 1e-8 && m > 1e-8 {
            jsd += 0.5 * pa * (pa / m).ln();
        }
        if qa > 1e-8 && m > 1e-8 {
            jsd += 0.5 * qa * (qa / m).ln();
        }
    }
    jsd.max(0.0)
}

/// Measures paired CRN counterfactual policy divergence (`JSD`) between `base` and `ablated`
/// configs across `num_seeds` identical 120-card trajectories, sampling mid-game states at
/// Turns `2, 6, 10, 14` (cloning `s_t` and swapping `config` to `ablated` with matched CRN RNG
/// seeds so late-activating rules like Tether, `WakeCollapse`, and Restless Labyrinth produce true
/// mid-game causal policy divergence!).
pub fn measure_paired_crn_policy_jsd(
    base: &SoloConfig,
    ablated: &SoloConfig,
    cards: &Arc<[CardDef]>,
    agent: SoloAgentConfig,
    num_seeds: u32,
    seed_prefix: &str,
) -> Result<f32, String> {
    const SAMPLE_TURNS: [u32; 4] = [2, 6, 10, 14];
    let greedy = SoloAgentConfig::for_tier(SoloAgentTier::Greedy);
    let ablated_arc = Arc::new(ablated.clone());
    let mut jsd_sum = 0.0f32;
    let mut samples = 0u32;

    for i in 0..num_seeds {
        let seed = format!("{seed_prefix}:{i}");
        let mut s_base = create_solo_game(&seed, base.clone(), cards.clone())?;
        let mut advance_rng = SplitMix64::new(0x5A17_u64.wrapping_add(u64::from(i) * 131));
        let mut sampled_play_turn = 0u32;
        let mut sampled_power_turn = 0u32;

        for step in 0..320u32 {
            if matches!(s_base.phase, SoloPhase::GameOver { .. }) || s_base.turn > 14 {
                break;
            }
            let on_sample_turn = SAMPLE_TURNS.contains(&s_base.turn);
            let want_play = on_sample_turn
                && matches!(s_base.phase, SoloPhase::PlayCard { .. })
                && sampled_play_turn != s_base.turn;
            let want_power = on_sample_turn
                && matches!(s_base.phase, SoloPhase::ChoosePower { .. })
                && sampled_power_turn != s_base.turn;

            if want_play || want_power {
                if want_play {
                    sampled_play_turn = s_base.turn;
                } else {
                    sampled_power_turn = s_base.turn;
                }
                let mut s_cf = s_base.clone();
                s_cf.config = ablated_arc.clone();
                if ablated.common.erosion == labyrinth_solo::config::ErosionRule::None {
                    s_cf.primary_triggered_hex = None;
                    if let ArchetypeState::OtherYou(oy) = &mut s_cf.mode {
                        oy.partner_triggered_hex = None;
                    }
                }
                let crn_seed = 0x1337_u64
                    .wrapping_add(u64::from(i) * 97)
                    .wrapping_add(u64::from(step) * 31);
                let mut rng_b = SplitMix64::new(crn_seed);
                let mut rng_a = SplitMix64::new(crn_seed);
                let (act_b, dist_b, _, _) = choose_action_with_policy(&s_base, agent, &mut rng_b);
                let (_, dist_a, _, _) = choose_action_with_policy(&s_cf, agent, &mut rng_a);
                if dist_b.len() > 1 || dist_a.len() > 1 {
                    jsd_sum += compute_policy_jsd(&dist_b, &dist_a);
                    samples += 1;
                }
                s_base = apply_action(&s_base, act_b)?;
            } else {
                let (act, _, _, _) = choose_action_with_policy(&s_base, greedy, &mut advance_rng);
                s_base = apply_action(&s_base, act)?;
            }
        }
    }
    Ok(if samples > 0 {
        jsd_sum / samples as f32
    } else {
        0.0
    })
}

/// Phase-1.5 calibrated `SoloScore` in `[0, 100]` (`SK=25%, DR=20%, TN=20%, AE=15%, SF=10%, MN=10%`).
/// Integrates Carbon High + Sims findings:
/// - `AE` scores on `stall_rotary_rate` (`idle >= 2`, hinge above `8%`) + raw `pure_rotary_rate > 28%` guard.
/// - `TN` applies a steep accessibility hinge when `W_clb32 < 18%`.
/// - `SF` uses real `Orc384` solvability (penalizing both `< 45%` unsolvable and `W_orc - W_e128 > 35pp` luck gaps!).
/// - `MN` uses paired CRN `ablate_jsd` + `win_rate_delta`.
pub fn compute_solo_score(
    rnd: &SoloEvalSummary,
    grd: &SoloEvalSummary,
    clb: &SoloEvalSummary,
    exp: Option<&SoloEvalSummary>,
    orc: Option<&SoloEvalSummary>,
    ablate_jsd: Option<f32>,
) -> SoloScoreBreakdown {
    let best = exp.unwrap_or(clb);

    // SK (25%): skill progression gaps & low random win rate.
    let rnd_ok = (1.0 - (rnd.win_rate / 0.15).clamp(0.0, 1.0)) * 30.0;
    let grd_prog = ((grd.avg_progress_norm - rnd.avg_progress_norm) / 0.20).clamp(0.0, 1.0) * 25.0;
    let clb_gap = ((clb.avg_progress_norm - grd.avg_progress_norm) / 0.15).clamp(0.0, 1.0) * 20.0
        + ((clb.win_rate - grd.win_rate) / 0.20).clamp(0.0, 1.0) * 15.0;
    let exp_gap = exp.map_or(10.0, |e| {
        (((e.win_rate - clb.win_rate) / 0.15).clamp(0.0, 1.0) * 6.0)
            + (((e.avg_progress_norm - clb.avg_progress_norm) / 0.10).clamp(0.0, 1.0) * 4.0)
    });
    let sk = (rnd_ok + grd_prog + clb_gap + exp_gap).clamp(0.0, 100.0);

    // DR (20%): Q-gap + Charm/Command pick rate in [28%, 72%] + power diversity.
    let cc = best.charm_cmd_pick_rate;
    let cc_score = if (0.28..=0.72).contains(&cc) {
        45.0
    } else {
        (1.0 - ((cc - 0.50).abs() - 0.22).max(0.0) / 0.30).clamp(0.0, 1.0) * 45.0
    };
    let q_score = (best.avg_q_gap / 0.18).clamp(0.0, 1.0) * 35.0;
    let div_score = (best.min_power_pick_rate / 0.25).clamp(0.0, 1.0) * 20.0;
    let dr = (cc_score + q_score + div_score).clamp(0.0, 100.0);

    // TN (20%): win-rate sweet spot [45%, 75%], turns [12, 24], low walking-dead, + W_clb32 >= 18% gate.
    let w = best.win_rate;
    let w_score = if (0.45..=0.75).contains(&w) {
        45.0
    } else {
        (1.0 - ((w - 0.60).abs() - 0.15).max(0.0) / 0.45).clamp(0.0, 1.0) * 45.0
    };
    let turn_score = if (11.0..=24.0).contains(&best.avg_turns) {
        25.0
    } else {
        (1.0 - ((best.avg_turns - 17.5).abs() - 6.5).max(0.0) / 14.0).clamp(0.0, 1.0) * 25.0
    };
    let wd_score = (1.0 - best.walking_dead_frac).clamp(0.0, 1.0) * 15.0;
    let club_access = (clb.win_rate / 0.18).clamp(0.0, 1.0) * 15.0;
    let tn = (w_score + turn_score + wd_score + club_access).clamp(0.0, 100.0);

    // AE (15%): unique scored coords >= 65%, true stall_rotary_rate <= 8%, raw pure_rotary hinge > 28%, no stalling.
    let uniq_score = (best.unique_coord_ratio / 0.65).clamp(0.0, 1.0) * 40.0;
    let stall_rot_score = (1.0 - (best.stall_rotary_rate / 0.08).clamp(0.0, 1.0)) * 25.0;
    let raw_rot_hinge =
        (1.0 - ((best.pure_rotary_rate - 0.28).max(0.0) / 0.18).clamp(0.0, 1.0)) * 15.0;
    let noprog_score = (1.0 - (best.avg_max_no_progress / 8.0).clamp(0.0, 1.0)) * 20.0;
    let ae = (uniq_score + stall_rot_score + raw_rot_hinge + noprog_score).clamp(0.0, 100.0);

    // SF (10%): real Orc384 solvability + blind-luck gap guard (`W_orc - W_e128 <= 35pp`).
    let sf = if let Some(o) = orc {
        let solv = ((o.win_rate - 0.45) / 0.45).clamp(0.0, 1.0) * 70.0;
        let luck_gap = (o.win_rate - best.win_rate).max(0.0);
        let agency = (1.0 - ((luck_gap - 0.35).max(0.0) / 0.30).clamp(0.0, 1.0)) * 30.0;
        (solv + agency).clamp(0.0, 100.0)
    } else {
        (best.win_rate.max(best.avg_progress_norm) * 100.0).clamp(0.0, 100.0)
    };

    // MN (10%): paired CRN JSD shift under ablation (target >= 0.08).
    let mn = ablate_jsd.map_or(50.0, |j| (j / 0.10).clamp(0.0, 1.0) * 100.0);

    let total = 0.25 * sk + 0.20 * dr + 0.20 * tn + 0.15 * ae + 0.10 * sf + 0.10 * mn;
    let pass_phase0 = best.avg_progress_norm > 0.25
        && best.stall_rotary_rate <= 0.08
        && clb.win_rate >= 0.18
        && rnd.win_rate <= 0.20;
    let notes = if orc.is_some() && ablate_jsd.is_some() {
        "phase1.5: calibrated SK+DR+TN+AE(stall_rotary)+SF(Orc384)+MN(CRN-JSD)".into()
    } else if exp.is_some() {
        "phase1: SK uses Rnd->Grd->Clb32->Exp128 (CRN ablation pending)".into()
    } else {
        "phase0: SK uses Rnd->Grd->Clb32".into()
    };

    SoloScoreBreakdown {
        total,
        sk,
        dr,
        tn,
        ae,
        sf,
        mn,
        pass_phase0,
        notes,
    }
}
