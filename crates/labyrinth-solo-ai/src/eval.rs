use crate::agents::{
    choose_action_with_policy, choose_action_with_q_policy, is_progress_value, SoloAgentConfig,
    SoloAgentTier,
};
use crate::encoder::encode_solo_rule_features;
use crate::fast_net::{SoloFastNet, SoloFastWorkspace};
use crate::gumbel::{run_solo_gumbel_mcts_with_cache, SoloGumbelConfig};
use labyrinth_rules::types::{CardDef, Power};
use labyrinth_solo::config::{SoloArchetypeConfig, SoloConfig};
use labyrinth_solo::engine::{apply_action_mut, create_solo_game};
use labyrinth_solo::types::{
    ArchetypeState, SoloAction, SoloOutcome, SoloPhase, SoloState, SplitMix64,
};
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

/// Measured paired CRN ablation impact for one rule ablation (e.g., `dead-cc`, `no-erosion`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SoloAblationSignal {
    pub kind: String,
    pub win_delta: f32,
    pub prog_delta: f32,
    pub play_card_jsd: f32,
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
        if decision_count > 0 { q_gap_sum / denom } else { 0.0 },
        if decision_count > 0 { q_cons_sum / denom } else { 0.0 },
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
) -> Result<SoloGameResult, String> {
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
        let outcome =
            run_solo_gumbel_mcts_with_cache(&state, net, &rule_cache, &mut ws, search_cfg, &mut rng);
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
        if decision_count > 0 { q_gap_sum / denom } else { 0.0 },
        if decision_count > 0 { q_cons_sum / denom } else { 0.0 },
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

/// Paired CRN counterfactual `PlayCard` policy JSD using `SoloFastNet` + Gumbel-16 MCTS across
/// competent `AZ(24)` trajectories on mid-game Turns `2, 6, 10, 14` with per-sim paired CRN seeds!
/// Cleans up mid-game counterfactual state when `s_cf.config` disables erosion or a face-up
/// Persona card (`#no-taste`, `#no-mentor`, `#no-obsession`, `#no-stalker`), preserving strict
/// 120-card conservation by returning the removed Persona card to `unseen_reserve`.
fn sanitize_counterfactual_state(s_cf: &mut SoloState, ablated: &SoloConfig) {
    if ablated.common.erosion == labyrinth_solo::config::ErosionRule::None {
        s_cf.primary_triggered_hex = None;
        if let ArchetypeState::OtherYou(oy) = &mut s_cf.mode {
            oy.partner_triggered_hex = None;
        }
    }
    if !ablated.archetype.has_persona() {
        let removed = match &mut s_cf.mode {
            ArchetypeState::PatronTour(pt) => pt.taste_persona.take(),
            ArchetypeState::OtherYou(oy) => oy.mentor_persona.take(),
            ArchetypeState::UsurpersWake(uw) => uw.usurper_persona.take(),
            ArchetypeState::ShadowHunt(sh) => sh.stalker_persona.take(),
            ArchetypeState::DevilsArithmetic(_)
            | ArchetypeState::NoHonor(_)
            | ArchetypeState::Ferryman(_)
            | ArchetypeState::Ouroboros(_) => None,
        };
        if let Some(cid) = removed {
            let mut v = s_cf.unseen_reserve.to_vec();
            v.push(cid);
            s_cf.unseen_reserve = Arc::from(v);
        }
    }
}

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
    let advance_cfg = SoloGumbelConfig::eval_az(24);
    let base_rule_cache = net.prepare_rule_cache(&encode_solo_rule_features(base));
    let abl_rule_cache = net.prepare_rule_cache(&encode_solo_rule_features(ablated));
    let mut ws = SoloFastWorkspace::new();
    let ablated_arc = Arc::new(ablated.clone());
    let mut jsd_sum = 0.0f32;
    let mut samples = 0u32;

    for i in 0..num_seeds {
        let seed = format!("{seed_prefix}:{i}");
        let mut s_base = create_solo_game(&seed, base.clone(), cards.clone())?;
        let mut advance_rng = SplitMix64::new(0x5A17_u64.wrapping_add(u64::from(i) * 131));
        let mut sampled_play_turn = 0u32;

        for step in 0..320u32 {
            if matches!(s_base.phase, SoloPhase::GameOver { .. }) || s_base.turn > 14 {
                break;
            }
            let want_play = SAMPLE_TURNS.contains(&s_base.turn)
                && matches!(s_base.phase, SoloPhase::PlayCard { .. })
                && sampled_play_turn != s_base.turn;

            if want_play {
                sampled_play_turn = s_base.turn;
                let mut s_cf = s_base.clone();
                s_cf.config = ablated_arc.clone();
                sanitize_counterfactual_state(&mut s_cf, ablated);
                let crn_seed = 0x1337_u64
                    .wrapping_add(u64::from(i) * 97)
                    .wrapping_add(u64::from(step) * 31);
                let mut paired_cfg = search_cfg;
                paired_cfg.crn_base_seed = Some(crn_seed);
                let mut rng_b = SplitMix64::new(crn_seed);
                let mut rng_a = SplitMix64::new(crn_seed);
                let out_b = run_solo_gumbel_mcts_with_cache(
                    &s_base,
                    net,
                    &base_rule_cache,
                    &mut ws,
                    paired_cfg,
                    &mut rng_b,
                );
                let out_a = run_solo_gumbel_mcts_with_cache(
                    &s_cf,
                    net,
                    &abl_rule_cache,
                    &mut ws,
                    paired_cfg,
                    &mut rng_a,
                );
                if !out_b.is_forced || !out_a.is_forced {
                    jsd_sum += compute_policy_jsd(&out_b.improved_policy, &out_a.improved_policy);
                    samples += 1;
                }
                apply_action_mut(&mut s_base, out_b.action)?;
            } else {
                let out = run_solo_gumbel_mcts_with_cache(
                    &s_base,
                    net,
                    &base_rule_cache,
                    &mut ws,
                    advance_cfg,
                    &mut advance_rng,
                );
                apply_action_mut(&mut s_base, out.action)?;
            }
        }
    }
    Ok(if samples > 0 {
        jsd_sum / samples as f32
    } else {
        0.0
    })
}

/// Swaps the active face-up Persona card (`usurper_persona` / top `rival_claimed` for
/// `LivingObsession`, `stalker_persona` for `ShadowHunt`, `taste_persona` for `PatronTour`, or
/// `mentor_persona` for `TheOtherYou`) in place with a power-disjoint card from `unseen_reserve`,
/// preserving exact CRN reserve indices.
fn swap_persona_in_place(s_cf: &mut SoloState) -> bool {
    let mut res_vec: Vec<labyrinth_rules::types::CardId> =
        s_cf.unseen_reserve.iter().copied().collect();

    // Special case: `LivingObsession` uses top of `rival_claimed` once Rival has stolen >= 1 card!
    if let (
        SoloArchetypeConfig::UsurpersWake {
            obsession: labyrinth_solo::config::UsurperObsession::LivingObsession,
            ..
        },
        ArchetypeState::UsurpersWake(uw),
    ) = (&s_cf.config.archetype, &mut s_cf.mode)
        && let Some(&cur) = uw.rival_claimed.last()
    {
        let cur_mask = s_cf.cards[(cur as usize) - 1].power_mask();
        if let Some(pos) = res_vec
            .iter()
            .position(|&c| (s_cf.cards[(c as usize) - 1].power_mask() & cur_mask) == 0)
            && let Some(last) = uw.rival_claimed.last_mut()
        {
            let alt = res_vec[pos];
            let old = *last;
            *last = alt;
            res_vec[pos] = old;
            s_cf.unseen_reserve = Arc::from(res_vec);
            return true;
        }
        return false;
    }

    // Unified path for ALL 4 Persona archetypes (`Usurper`, `Stalker`, `Patron Taste`, `Orbit Mentor`)!
    let Some((cur, avoid_mask)) = s_cf.active_persona_and_avoid_mask() else {
        return false;
    };
    let cur_mask = s_cf.cards[(cur as usize) - 1].power_mask();
    let pos_opt = res_vec
        .iter()
        .position(|&c| (s_cf.cards[(c as usize) - 1].power_mask() & (cur_mask | avoid_mask)) == 0)
        .or_else(|| {
            res_vec
                .iter()
                .position(|&c| (s_cf.cards[(c as usize) - 1].power_mask() & cur_mask) == 0)
        });
    let Some(pos) = pos_opt else {
        return false;
    };
    let alt = res_vec[pos];
    if let Some(old) = s_cf.set_active_persona(alt) {
        res_vec[pos] = old;
        s_cf.unseen_reserve = Arc::from(res_vec);
        return true;
    }
    false
}

/// Neural `SoloFastNet` + Gumbel-16 paired CRN Persona sensitivity (`identity_policy_jsd`).
pub fn measure_identity_policy_jsd_with_net(
    cfg: &SoloConfig,
    cards: &Arc<[CardDef]>,
    net: &SoloFastNet,
    search_cfg: SoloGumbelConfig,
    num_seeds: u32,
    seed_prefix: &str,
) -> Result<f32, String> {
    const SAMPLE_TURNS: [u32; 4] = [2, 6, 10, 14];
    let advance_cfg = SoloGumbelConfig::eval_az(24);
    let rule_cache = net.prepare_rule_cache(&encode_solo_rule_features(cfg));
    let mut ws = SoloFastWorkspace::new();
    let mut jsd_sum = 0.0f32;
    let mut samples = 0u32;

    for i in 0..num_seeds {
        let seed = format!("{seed_prefix}:{i}");
        let mut s_base = create_solo_game(&seed, cfg.clone(), cards.clone())?;
        let mut advance_rng = SplitMix64::new(0x9E37_u64.wrapping_add(u64::from(i) * 137));
        let mut sampled_play_turn = 0u32;

        for step in 0..320u32 {
            if matches!(s_base.phase, SoloPhase::GameOver { .. }) || s_base.turn > 14 {
                break;
            }
            let want_play = SAMPLE_TURNS.contains(&s_base.turn)
                && matches!(s_base.phase, SoloPhase::PlayCard { .. })
                && sampled_play_turn != s_base.turn;

            if want_play {
                sampled_play_turn = s_base.turn;
                let mut s_cf = s_base.clone();
                if swap_persona_in_place(&mut s_cf) {
                    let crn_seed = 0x4242_u64
                        .wrapping_add(u64::from(i) * 101)
                        .wrapping_add(u64::from(step) * 29);
                    let mut paired_cfg = search_cfg;
                    paired_cfg.crn_base_seed = Some(crn_seed);
                    let mut rng_b = SplitMix64::new(crn_seed);
                    let mut rng_a = SplitMix64::new(crn_seed);
                    let out_b = run_solo_gumbel_mcts_with_cache(
                        &s_base,
                        net,
                        &rule_cache,
                        &mut ws,
                        paired_cfg,
                        &mut rng_b,
                    );
                    let out_a = run_solo_gumbel_mcts_with_cache(
                        &s_cf,
                        net,
                        &rule_cache,
                        &mut ws,
                        paired_cfg,
                        &mut rng_a,
                    );
                    if !out_b.is_forced || !out_a.is_forced {
                        jsd_sum += compute_policy_jsd(&out_b.improved_policy, &out_a.improved_policy);
                        samples += 1;
                    }
                    apply_action_mut(&mut s_base, out_b.action)?;
                    continue;
                }
            }
            let out = run_solo_gumbel_mcts_with_cache(
                &s_base,
                net,
                &rule_cache,
                &mut ws,
                advance_cfg,
                &mut advance_rng,
            );
            apply_action_mut(&mut s_base, out.action)?;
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
        SoloPhase::SetupAssignTributes
        | SoloPhase::ChooseLead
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
        (_, ArchetypeState::DevilsArithmetic(da)) => da.lives <= 1,
        (
            SoloArchetypeConfig::NoHonorAmongThieves { sub_mode, .. },
            ArchetypeState::NoHonor(nh),
        ) => {
            *sub_mode != labyrinth_solo::config::HeistSubMode::WatchmanSpotlight
                && (nh.lives <= 1 || nh.escapes_remaining <= 1)
        }
        (_, ArchetypeState::Ferryman(f)) => f.travel_allowance <= 1,
        (_, ArchetypeState::Ouroboros(ob)) => ob.lives <= 1,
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
        ArchetypeState::DevilsArithmetic(da) => {
            mode_metrics.insert("overpay_events".into(), f64::from(da.overpay_events));
            mode_metrics.insert(
                "tributes_left".into(),
                f64::from(da.tribute_counts.iter().sum::<u8>()),
            );
            mode_metrics.insert(
                "contradiction_sum".into(),
                f64::from(da.contradiction_scores.iter().sum::<u8>()),
            );
        }
        ArchetypeState::NoHonor(nh) => {
            mode_metrics.insert("busts".into(), f64::from(nh.busts));
            mode_metrics.insert("max_haul_seen".into(), f64::from(nh.max_haul_seen));
            mode_metrics.insert("bank_len".into(), nh.bank.len() as f64);
            mode_metrics.insert("bank_points".into(), f64::from(nh.bank_points));
            mode_metrics.insert("cash_outs".into(), nh.cash_out_sizes.len() as f64);
            mode_metrics.insert(
                "watchman_confiscations".into(),
                f64::from(nh.watchman_confiscations),
            );
            let avg_co = if nh.cash_out_sizes.is_empty() {
                0.0
            } else {
                nh.cash_out_sizes.iter().map(|&x| f64::from(x)).sum::<f64>()
                    / nh.cash_out_sizes.len() as f64
            };
            mode_metrics.insert("avg_cashout_size".into(), avg_co);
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
        ArchetypeState::Ferryman(f) => {
            mode_metrics.insert("delivered_fares".into(), f.delivered_fares.len() as f64);
            mode_metrics.insert("total_pickups".into(), f64::from(f.total_pickups));
            mode_metrics.insert("total_validations".into(), f64::from(f.total_validations));
            mode_metrics.insert("allowance_left".into(), f64::from(f.travel_allowance));
        }
        ArchetypeState::Ouroboros(ob) => {
            mode_metrics.insert(
                "circuit_complete".into(),
                if ob.circuit_complete { 1.0 } else { 0.0 },
            );
            mode_metrics.insert(
                "circuit_length_cards".into(),
                f64::from(ob.circuit_length_cards),
            );
            mode_metrics.insert(
                "scoring_entries".into(),
                f64::from(state.telemetry.scoring_entries),
            );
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
        turn_pwin.iter().rev().take_while(|&&(_, pw)| pw > 0.95).count()
    } else {
        0
    };
    let victory_lap_frac = f64::from(tail_high_turns.saturating_sub(2) as u32) / f64::from(final_turn);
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

    mode_metrics.insert("cards_eroded".into(), f64::from(state.telemetry.cards_eroded));
    mode_metrics.insert(
        "peak_board_cards".into(),
        f64::from(state.telemetry.peak_board_cards),
    );
    mode_metrics.insert("solved_ahead_frac".into(), f64::from(solved_ahead_frac));
    mode_metrics.insert("victory_lap_frac".into(), victory_lap_frac);
    mode_metrics.insert("late_reversal_rate".into(), f64::from(u8::from(late_reversal)));
    mode_metrics.insert("live_finish_rate".into(), f64::from(u8::from(live_finish)));
    mode_metrics.insert("close_defeat_rate".into(), f64::from(u8::from(close_defeat)));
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
    let mut total_scoring_entries = 0u32;
    let mut total_unique_coords = 0u32;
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
        total_scoring_entries += r.scoring_entries;
        total_unique_coords += r.unique_scored_coords_cnt;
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

    let mut mode_metrics: BTreeMap<String, f64> = mode_sums
        .into_iter()
        .map(|(k, v)| (k, v / f64::from(n)))
        .collect();

    // Aggregate repeat-scoring ratio (never penalizes 0-score games for "0 unique coords"!).
    let unique_coord_ratio = if total_scoring_entries <= 1 {
        1.0
    } else {
        (total_unique_coords as f32 / total_scoring_entries as f32).clamp(0.0, 1.0)
    };

    // Normalized Shannon entropy across expected live powers (14 for DeadCC/Strip91, else 16)
    // + min pick rate + worst-3 conditional pick rates (Audit Loop 2 L2!).
    let cc_disabled = matches!(
        cfg.common.charm_command,
        labyrinth_solo::config::CharmCommandTreatment::DeadCharmCommand
            | labyrinth_solo::config::CharmCommandTreatment::StripDeck91
    );
    let expected_live: u32 = if cc_disabled { 14 } else { 16 };
    let mut min_rate = 1.0f32;
    let mut live_rates: Vec<f32> = Vec::with_capacity(16);
    let total_picks: u32 = power_picked.iter().sum();
    let mut shannon = 0.0f64;
    for i in 0..16 {
        let is_cc = i == Power::Charm.index() || i == Power::Command.index();
        let is_expected_live = !(cc_disabled && is_cc);
        if is_expected_live {
            if power_offered[i] > 0 {
                let r = power_picked[i] as f32 / power_offered[i] as f32;
                min_rate = min_rate.min(r);
                live_rates.push(r);
            } else if results.len() >= 16 {
                min_rate = 0.0;
                live_rates.push(0.0);
            }
        }
        if power_picked[i] > 0 && total_picks > 0 {
            let p = f64::from(power_picked[i]) / f64::from(total_picks);
            shannon -= p * p.ln();
        }
    }
    if live_rates.is_empty() {
        min_rate = 0.0;
    }
    live_rates.sort_by(f32::total_cmp);
    let worst3_avg = if live_rates.is_empty() {
        0.0
    } else {
        let k3 = live_rates.len().min(3);
        live_rates[..k3].iter().copied().sum::<f32>() / k3 as f32
    };
    let power_entropy_norm = (shannon / f64::from(expected_live).ln()).clamp(0.0, 1.0);
    mode_metrics.insert("power_entropy_norm".into(), power_entropy_norm);
    mode_metrics.insert("worst3_power_pick_rate".into(), f64::from(worst3_avg));
    let sanc_idx = Power::KnowHow.index();
    let sanc_pick_rate = if power_offered[sanc_idx] > 0 {
        f64::from(power_picked[sanc_idx]) / f64::from(power_offered[sanc_idx])
    } else {
        0.0
    };
    mode_metrics.insert("sanctuary_pick_rate".into(), sanc_pick_rate);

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
        unique_coord_ratio,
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

/// Measures paired CRN counterfactual `PlayCard` policy divergence (`JSD`) between `base` and
/// `ablated` configs across `num_seeds` competent `Ismcts32` trajectories on Turns `2, 6, 10, 14`,
/// using widened `Ismcts128` (`choose_action_with_q_policy`) + per-sim paired CRN sub-seeds so
/// RNG streams NEVER desync even when rollout lengths differ!
pub fn measure_paired_crn_policy_jsd(
    base: &SoloConfig,
    ablated: &SoloConfig,
    cards: &Arc<[CardDef]>,
    agent: SoloAgentConfig,
    num_seeds: u32,
    seed_prefix: &str,
) -> Result<f32, String> {
    const SAMPLE_TURNS: [u32; 4] = [2, 6, 10, 14];
    let adv_agent = SoloAgentConfig::for_tier(SoloAgentTier::Ismcts32);
    let ablated_arc = Arc::new(ablated.clone());
    let mut jsd_sum = 0.0f32;
    let mut samples = 0u32;

    for i in 0..num_seeds {
        let seed = format!("{seed_prefix}:{i}");
        let mut s_base = create_solo_game(&seed, base.clone(), cards.clone())?;
        let mut advance_rng = SplitMix64::new(0x5A17_u64.wrapping_add(u64::from(i) * 131));
        let mut sampled_play_turn = 0u32;

        for step in 0..320u32 {
            if matches!(s_base.phase, SoloPhase::GameOver { .. }) || s_base.turn > 14 {
                break;
            }
            let want_play = SAMPLE_TURNS.contains(&s_base.turn)
                && matches!(s_base.phase, SoloPhase::PlayCard { .. })
                && sampled_play_turn != s_base.turn;

            if want_play {
                sampled_play_turn = s_base.turn;
                let mut s_cf = s_base.clone();
                s_cf.config = ablated_arc.clone();
                sanitize_counterfactual_state(&mut s_cf, ablated);
                let crn_seed = 0x1337_u64
                    .wrapping_add(u64::from(i) * 97)
                    .wrapping_add(u64::from(step) * 31);
                let paired_agent = agent.with_crn_seed(crn_seed);
                let mut rng_b = SplitMix64::new(crn_seed);
                let mut rng_a = SplitMix64::new(crn_seed);
                let dec_b = choose_action_with_q_policy(&s_base, paired_agent, &mut rng_b);
                let dec_a = choose_action_with_q_policy(&s_cf, paired_agent, &mut rng_a);
                if !dec_b.is_forced || !dec_a.is_forced {
                    jsd_sum += compute_policy_jsd(&dec_b.policy, &dec_a.policy);
                    samples += 1;
                }
                apply_action_mut(&mut s_base, dec_b.action)?;
            } else {
                let dec = choose_action_with_policy(&s_base, adv_agent, &mut advance_rng);
                apply_action_mut(&mut s_base, dec.action)?;
            }
        }
    }
    Ok(if samples > 0 {
        jsd_sum / samples as f32
    } else {
        0.0
    })
}

/// Measures whether changing the face-up Persona card (`usurper_persona` or `stalker_persona`)
/// to a power-disjoint card from `unseen_reserve` causally changes `PlayCard` policy (`JSD`)
/// on identical mid-game board states using paired per-sim CRN seeds!
pub fn measure_identity_policy_jsd(
    cfg: &SoloConfig,
    cards: &Arc<[CardDef]>,
    agent: SoloAgentConfig,
    num_seeds: u32,
    seed_prefix: &str,
) -> Result<f32, String> {
    const SAMPLE_TURNS: [u32; 4] = [2, 6, 10, 14];
    let adv_agent = SoloAgentConfig::for_tier(SoloAgentTier::Ismcts32);
    let mut jsd_sum = 0.0f32;
    let mut samples = 0u32;

    for i in 0..num_seeds {
        let seed = format!("{seed_prefix}:{i}");
        let mut s_base = create_solo_game(&seed, cfg.clone(), cards.clone())?;
        let mut advance_rng = SplitMix64::new(0x9E37_u64.wrapping_add(u64::from(i) * 137));
        let mut sampled_play_turn = 0u32;

        for step in 0..320u32 {
            if matches!(s_base.phase, SoloPhase::GameOver { .. }) || s_base.turn > 14 {
                break;
            }
            let want_play = SAMPLE_TURNS.contains(&s_base.turn)
                && matches!(s_base.phase, SoloPhase::PlayCard { .. })
                && sampled_play_turn != s_base.turn;

            if want_play {
                sampled_play_turn = s_base.turn;
                let mut s_cf = s_base.clone();
                if swap_persona_in_place(&mut s_cf) {
                    let crn_seed = 0x4242_u64
                        .wrapping_add(u64::from(i) * 101)
                        .wrapping_add(u64::from(step) * 29);
                    let paired_agent = agent.with_crn_seed(crn_seed);
                    let mut rng_b = SplitMix64::new(crn_seed);
                    let mut rng_a = SplitMix64::new(crn_seed);
                    let dec_b = choose_action_with_q_policy(&s_base, paired_agent, &mut rng_b);
                    let dec_a = choose_action_with_q_policy(&s_cf, paired_agent, &mut rng_a);
                    if !dec_b.is_forced || !dec_a.is_forced {
                        jsd_sum += compute_policy_jsd(&dec_b.policy, &dec_a.policy);
                        samples += 1;
                    }
                    apply_action_mut(&mut s_base, dec_b.action)?;
                    continue;
                }
            }
            let dec = choose_action_with_policy(&s_base, adv_agent, &mut advance_rng);
            apply_action_mut(&mut s_base, dec.action)?;
        }
    }
    Ok(if samples > 0 {
        jsd_sum / samples as f32
    } else {
        0.0
    })
}

/// Audited `SoloScore` v2 in `[0, 100]` (`SK=25%, DR=20%, TN=20%, AE=15%, SF=10%, MN=10%`):
/// - `SK`: solvability-gated `rnd_ok`, upgraded 1-turn macro `Greedy`, 35% weight on `Clb32 -> Exp/AZ`,
///   and penalty for negative inversions.
/// - `DR`: `Q_best - Q_median` consequence + healthy `Q_gap` + 16-power Shannon entropy + `Charm/Command` band.
/// - `TN`: dual accessibility (`W_clb32 in [22%, 58%]`) + mastery (`W_best in [50%, 85%]`) +
///   non-tautological `clutch_rate` + true `hopeless_frac (< 5% p_win)` ONLY.
/// - `AE`: aggregate repeat-scoring ratio (zero penalty on 0-score losses) + true `stall_rotary_rate <= 8%`.
/// - `SF`: matched-budget paired CRN Oracle (`Orc128` vs `Exp128`, or `AZ_orc` vs `AZ`) — zero compute confound!
/// - `MN`: mean causal significance across ALL tested ablations (no 50.0 free pass when un-ablated!).
pub fn compute_solo_score(
    rnd: &SoloEvalSummary,
    grd: &SoloEvalSummary,
    clb: &SoloEvalSummary,
    exp: Option<&SoloEvalSummary>,
    orc: Option<&SoloEvalSummary>,
    ablations: &[SoloAblationSignal],
) -> SoloScoreBreakdown {
    let best = exp.unwrap_or(clb);

    // SK (25%): solvability-gated random floor + monotonic progression across all tiers.
    let solv_gate = (best.win_rate / 0.35).clamp(0.0, 1.0);
    let rnd_ok = (1.0 - (rnd.win_rate / 0.15).clamp(0.0, 1.0)) * 25.0 * solv_gate;
    let grd_lift = ((grd.win_rate - rnd.win_rate) / 0.20).clamp(0.0, 1.0) * 10.0
        + ((grd.avg_progress_norm - rnd.avg_progress_norm) / 0.20).clamp(0.0, 1.0) * 10.0;
    let clb_lift = ((clb.win_rate - grd.win_rate) / 0.25).clamp(0.0, 1.0) * 15.0
        + ((clb.avg_progress_norm - grd.avg_progress_norm) / 0.15).clamp(0.0, 1.0) * 5.0;
    let sk = if let Some(e) = exp {
        let exp_lift = ((e.win_rate - clb.win_rate) / 0.22).clamp(0.0, 1.0) * 28.0
            + ((e.avg_progress_norm - clb.avg_progress_norm) / 0.12).clamp(0.0, 1.0) * 7.0;
        let inv_pen = ((clb.win_rate - e.win_rate - 0.03).max(0.0) / 0.15).clamp(0.0, 1.0) * 20.0;
        (rnd_ok + grd_lift + clb_lift + exp_lift - inv_pen).clamp(0.0, 100.0)
    } else {
        ((rnd_ok + grd_lift + clb_lift) * (100.0 / 65.0)).clamp(0.0, 100.0)
    };

    // DR (20%): Charm/Command pick band + decision consequence (Q_best - Q_med) + 16-power entropy!
    let cc = best.charm_cmd_pick_rate;
    let cc_score = if (0.28..=0.72).contains(&cc) {
        35.0
    } else {
        (1.0 - ((cc - 0.50).abs() - 0.22).max(0.0) / 0.30).clamp(0.0, 1.0) * 35.0
    };
    let q_cons = best
        .mode_metrics
        .get("avg_q_consequence")
        .copied()
        .unwrap_or(f64::from(best.avg_q_gap)) as f32;
    let cons_score = (q_cons / 0.18).clamp(0.0, 1.0) * 23.0;
    // Healthy Q_gap band [0.02, 0.22] rewards real tactical stakes without trivial autopilot blowouts.
    let gap_score = if (0.02..=0.22).contains(&best.avg_q_gap) {
        12.0
    } else if best.avg_q_gap < 0.02 {
        (best.avg_q_gap / 0.02).clamp(0.0, 1.0) * 12.0
    } else {
        (1.0 - ((best.avg_q_gap - 0.22) / 0.35).clamp(0.0, 1.0)) * 12.0
    };
    let p_ent = best
        .mode_metrics
        .get("power_entropy_norm")
        .copied()
        .unwrap_or(0.0) as f32;
    let div_score = ((p_ent - 0.55) / 0.35).clamp(0.0, 1.0) * 20.0
        + (best.min_power_pick_rate / 0.20).clamp(0.0, 1.0) * 10.0;
    let dr = (cc_score + cons_score + gap_score + div_score).clamp(0.0, 100.0);

    // TN (20%): aligned 1P mastery [55%, 85%] + human accessibility [22%, 55%] + turns +
    // hopeless drag + explicit victory-lap penalty + true live-uncertainty finish + clutch!
    let w = best.win_rate;
    let w_score = if (0.55..=0.85).contains(&w) {
        30.0
    } else {
        (1.0 - ((w - 0.70).abs() - 0.15).max(0.0) / 0.40).clamp(0.0, 1.0) * 30.0
    };
    let cw = clb.win_rate;
    let club_access = if (0.22..=0.55).contains(&cw) {
        25.0
    } else {
        (1.0 - ((cw - 0.385).abs() - 0.165).max(0.0) / 0.30).clamp(0.0, 1.0) * 25.0
    };
    let turn_score = if (11.0..=22.0).contains(&best.avg_turns) {
        15.0
    } else {
        (1.0 - ((best.avg_turns - 16.5).abs() - 5.5).max(0.0) / 14.0).clamp(0.0, 1.0) * 15.0
    };
    let hopeless_score = (1.0 - (best.walking_dead_frac / 0.25).clamp(0.0, 1.0)) * 12.0;
    let vlap = best
        .mode_metrics
        .get("victory_lap_frac")
        .copied()
        .unwrap_or(0.0) as f32;
    let victory_lap_score = (1.0 - (vlap / 0.20).clamp(0.0, 1.0)) * 8.0;
    let live_finish = best
        .mode_metrics
        .get("live_finish_rate")
        .copied()
        .unwrap_or(0.0) as f32;
    let drama_score = (live_finish / 0.45).clamp(0.0, 1.0) * 5.0
        + (best.clutch_rate / 0.25).clamp(0.0, 1.0) * 5.0;
    let tn = (w_score
        + club_access
        + turn_score
        + hopeless_score
        + victory_lap_score
        + drama_score)
        .clamp(0.0, 100.0);

    // AE (15%): aggregate unique scored coords + true stall_rotary <= 8% + raw rotary hinge + streaks.
    let uniq_score = (best.unique_coord_ratio / 0.65).clamp(0.0, 1.0) * 40.0;
    let stall_rot_score = (1.0 - (best.stall_rotary_rate / 0.08).clamp(0.0, 1.0)) * 25.0;
    let raw_rot_hinge =
        (1.0 - ((best.pure_rotary_rate - 0.28).max(0.0) / 0.18).clamp(0.0, 1.0)) * 15.0;
    let noprog_score = (1.0 - (best.avg_max_no_progress / 8.0).clamp(0.0, 1.0)) * 20.0;
    let ae = (uniq_score + stall_rot_score + raw_rot_hinge + noprog_score).clamp(0.0, 100.0);

    // SF (10%): matched-budget Oracle solvability + blind-luck agency gap!
    let sf = if let Some(o) = orc {
        let solv = ((o.win_rate - 0.50) / 0.45).clamp(0.0, 1.0) * 65.0;
        let luck_gap = (o.win_rate - best.win_rate).max(0.0);
        let agency = (1.0 - ((luck_gap - 0.22).max(0.0) / 0.30).clamp(0.0, 1.0)) * 35.0;
        (solv + agency).clamp(0.0, 100.0)
    } else {
        (best.win_rate * 50.0).clamp(0.0, 50.0)
    };

    // MN (10%): mean causal impact across ALL tested ablations (zero free pass if un-ablated,
    // and 50/50 outcome-shift + PlayCard JSD so pure numeric nerfs with JSD=0 never score 100!).
    let mn = if ablations.is_empty() {
        0.0
    } else {
        let sum_sig: f32 = ablations
            .iter()
            .map(|a| {
                let outcome = (a.win_delta.abs() / 0.12)
                    .max(a.prog_delta.abs() / 0.10)
                    .clamp(0.0, 1.0);
                let causal_jsd = (a.play_card_jsd / 0.05).clamp(0.0, 1.0);
                (0.50 * outcome + 0.50 * causal_jsd) * 100.0
            })
            .sum();
        (sum_sig / ablations.len() as f32).clamp(0.0, 100.0)
    };

    let total = 0.25 * sk + 0.20 * dr + 0.20 * tn + 0.15 * ae + 0.10 * sf + 0.10 * mn;
    let pass_phase0 = best.avg_progress_norm > 0.35
        && best.stall_rotary_rate <= 0.08
        && clb.win_rate >= 0.20
        && rnd.win_rate <= 0.18;
    let notes = if orc.is_some() && !ablations.is_empty() {
        "v2-audited: SK(gated)+DR(Q_cons+entropy)+TN(dual-band+hopeless)+AE(agg)+SF(matched-orc)+MN(mean-CRN)".into()
    } else if !ablations.is_empty() {
        "v2-audited: SK+DR+TN+AE+MN(mean-CRN) [matched-oracle pending]".into()
    } else {
        "v2-audited: preliminary [ablations & matched-oracle pending]".into()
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
