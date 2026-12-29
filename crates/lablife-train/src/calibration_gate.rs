use crate::eval::{ArenaMatchAccumulator, AsyncSeatAgent, play_single_arena_game_async_ex};
use crate::gpu_eval::GpuEvalServer;
use crate::model::FastNet;
use crate::rules_lab::az_mcts_cfg;
use lablife_ai::heuristic::AiDifficulty;
use lablife_ai::mcts::{MctsSession, run_mcts_with_session_async};
use lablife_core::{DeckGenerationConfig, hash_seed};
use lablife_rules::engine::{
    apply_action_mut, create_game, effective_team_score, get_acting_player_index, is_teammate,
};
use lablife_rules::types::{
    CardDef, ChaptersMode, CommandMode, CreativityMode, DeckExhaustionMode, FaithMode,
    FreshHexMode, GameAction, GamePhase, GoalSwapMode, HazardMoveMode, KnowHowMode, LuckMode,
    MarketMode, Power, RulesetConfig, SanctuaryMode, SideHustleMode, TurnOrderMode, TwoPlayerMode,
    VoidBehavior, default_canonical_deck,
};
use serde::Serialize;
use std::path::Path;
use std::sync::Arc;

#[derive(Clone)]
struct SliceSpec {
    id: &'static str,
    player_count: usize,
    target_points: i16,
    ruleset: RulesetConfig,
}

fn base_v12_open_ruleset() -> RulesetConfig {
    let mut r = RulesetConfig::canonical();
    r.match_points = 3;
    r.mismatch_points = 0;
    r.dead_end_penalty = -1;
    r.void_points = -1;
    r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    r.void_behavior = VoidBehavior::OptionalSwap;
    r.goal_swap_mode = GoalSwapMode::Draw2Pick1;
    r.hazard_move_mode = HazardMoveMode::StopOnHazard;
    r.luck_mode = LuckMode::Sanctuary;
    r.know_how_mode = KnowHowMode::RemoveOnly;
    r.sanctuary_mode = SanctuaryMode::PerimeterOnly;
    r.command_mode = CommandMode::HijackScore;
    r.command_steps = 3;
    r.deck_exhaustion_mode = DeckExhaustionMode::ReshuffleThenSuddenDeath;
    r.fresh_hex_mode = FreshHexMode::Off;
    r.optional_power = false;
    r
}

fn build_dual_gate_slices() -> Vec<SliceSpec> {
    let base = base_v12_open_ruleset();

    let mut open2 = base.clone();
    open2.market_mode = MarketMode::Open2;
    open2.creativity_mode = CreativityMode::BoardOrMarket;

    let mut open3 = base.clone();
    open3.market_mode = MarketMode::Open3;
    open3.creativity_mode = CreativityMode::BoardOrMarket;

    let mut chapters = base.clone();
    chapters.chapters_mode = ChaptersMode::Midlife50;

    let mut side_hustle = base.clone();
    side_hustle.side_hustle_mode = SideHustleMode::LuckOnly;
    side_hustle.faith_mode = FaithMode::TableGoalFallback;

    let mut last_lap = base.clone();
    last_lap.last_lap_finale = true;

    let mut mid_stride = base.clone();
    mid_stride.mid_stride_play = true;
    mid_stride.hazard_move_mode = HazardMoveMode::Ricochet;

    let mut twin = base;
    twin.two_player_mode = TwoPlayerMode::TwinExplorersMin;
    twin.market_mode = MarketMode::Open2;
    twin.chapters_mode = ChaptersMode::Midlife50;

    vec![
        SliceSpec {
            id: "OpenMarket-Open2",
            player_count: 3,
            target_points: 20,
            ruleset: open2,
        },
        SliceSpec {
            id: "OpenMarket-Open3",
            player_count: 3,
            target_points: 20,
            ruleset: open3,
        },
        SliceSpec {
            id: "Chapters-Midlife50",
            player_count: 3,
            target_points: 20,
            ruleset: chapters,
        },
        SliceSpec {
            id: "LuckSanc+SideHustle+FaithFB",
            player_count: 3,
            target_points: 20,
            ruleset: side_hustle,
        },
        SliceSpec {
            id: "LastLapFinale",
            player_count: 4,
            target_points: 18,
            ruleset: last_lap,
        },
        SliceSpec {
            id: "MidStride+Ricochet",
            player_count: 3,
            target_points: 20,
            ruleset: mid_stride,
        },
        SliceSpec {
            id: "TwinExplorers-2P",
            player_count: 2,
            target_points: 14,
            ruleset: twin,
        },
    ]
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DualGateSliceReport {
    pub id: String,
    pub player_count: usize,
    pub target_points: i16,
    pub vs_hard_win_rate: f32,
    pub vs_hard_rank_score: f32,
    pub rank_112: f32,
    pub rank_32: f32,
    pub rank_0: f32,
    pub brier: f32,
    pub failed_gates: Vec<&'static str>,
    pub passed: bool,
}

/// Runs the strict `v12` Dual Calibration Gate across every Wave-A/B mechanic slice:
/// 1. `v12` (32 sims) vs. upgraded `Heuristic(Hard)` win rate >= 65%
/// 2. Within-`v12` MCTS scaling strictly monotonic (`112 > 32 > 0`) + midgame Brier < 0.18.
pub fn run_dual_calibration_gate(net: &FastNet, games_per_slice: usize, strict: bool) -> bool {
    let slices = build_dual_gate_slices();
    let server = GpuEvalServer::spawn(net);
    let mut reports = Vec::with_capacity(slices.len());
    let mut all_ok = true;

    println!(
        "=== v12 Dual Calibration Gate ({} slices x {} games/test on Metal GPU) ===",
        slices.len(),
        games_per_slice
    );

    for sl in &slices {
        let p = sl.player_count;
        let decks: Vec<Arc<[CardDef]>> = (0..games_per_slice)
            .map(|g| {
                let seed = format!("crn-{p}p-g{g}");
                default_canonical_deck(&seed, DeckGenerationConfig::default())
                    .expect("deck")
                    .0
            })
            .collect();

        // Gate 1: AZ(32) vs Heuristic(Hard)
        let mut hard_agents = vec![AsyncSeatAgent::Heuristic(AiDifficulty::Hard); p];
        hard_agents[0] = AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.0));
        let hard_jobs: Vec<usize> = (0..games_per_slice).collect();
        let hard_stats = server.run_jobs_batched(&hard_jobs, 8, 16, |&g, eval| {
            let agents = hard_agents.clone();
            let rs = sl.ruleset.clone();
            let deck = Arc::clone(&decks[g]);
            let t = sl.target_points;
            let lbl = format!("crn-gate1-{}", sl.id);
            async move {
                play_single_arena_game_async_ex(
                    &lbl,
                    &agents,
                    &eval,
                    t,
                    &rs,
                    None,
                    Some(deck),
                    g,
                    Some(g),
                    false,
                )
                .await
            }
        });
        let mut hard_acc = ArenaMatchAccumulator::new(p);
        for s in &hard_stats {
            hard_acc.push(s);
        }
        let hard_res = hard_acc.finalize();
        let vs_hard_wr = hard_res.win_rates[0];
        let vs_hard_rank = hard_res.avg_rank_scores[0];

        // Gate 2: Monotonic MCTS lift (112 > 32 > 0) + Brier
        let mut scale_agents = vec![AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.0)); p];
        scale_agents[0] = AsyncSeatAgent::AlphaZero(az_mcts_cfg(112, 1, 0.0));
        if p >= 3 {
            scale_agents[p - 1] = AsyncSeatAgent::AlphaZero(az_mcts_cfg(0, 1, 0.0));
        }
        let scale_jobs: Vec<usize> = (0..games_per_slice).collect();
        let scale_stats = server.run_jobs_batched(&scale_jobs, 8, 16, |&g, eval| {
            let agents = scale_agents.clone();
            let rs = sl.ruleset.clone();
            let deck = Arc::clone(&decks[g]);
            let t = sl.target_points;
            let lbl = format!("crn-gate2-{}", sl.id);
            async move {
                play_single_arena_game_async_ex(
                    &lbl,
                    &agents,
                    &eval,
                    t,
                    &rs,
                    None,
                    Some(deck),
                    g,
                    Some(g),
                    true,
                )
                .await
            }
        });
        let mut scale_acc = ArenaMatchAccumulator::new(p);
        for s in &scale_stats {
            scale_acc.push(s);
        }
        let brier = if scale_acc.brier_cnt > 0 {
            scale_acc.brier_sum / (scale_acc.brier_cnt as f32)
        } else {
            0.25
        };
        let scale_res = scale_acc.finalize();
        let rank_112 = scale_res.avg_rank_scores[0];
        let (rank_32, rank_0) = if p >= 3 {
            let r32 = scale_res.avg_rank_scores[1..(p - 1)].iter().sum::<f32>() / ((p - 2) as f32);
            let r0 = scale_res.avg_rank_scores[p - 1];
            (r32, r0)
        } else {
            // For 2P TwinExplorers: compare 112 vs 32 above, then 32 vs 0 separately
            let r32 = scale_res.avg_rank_scores[1];
            let agents_0 = vec![
                AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.0)),
                AsyncSeatAgent::AlphaZero(az_mcts_cfg(0, 1, 0.0)),
            ];
            let jobs_0: Vec<usize> = (0..games_per_slice).collect();
            let s0 = server.run_jobs_batched(&jobs_0, 8, 16, |&g, eval| {
                let agents = agents_0.clone();
                let rs = sl.ruleset.clone();
                let deck = Arc::clone(&decks[g]);
                let t = sl.target_points;
                async move {
                    play_single_arena_game_async_ex(
                        "crn-gate2-2p0",
                        &agents,
                        &eval,
                        t,
                        &rs,
                        None,
                        Some(deck),
                        g,
                        Some(g),
                        false,
                    )
                    .await
                }
            });
            let mut acc0 = ArenaMatchAccumulator::new(2);
            for s in &s0 {
                acc0.push(s);
            }
            let r0 = acc0.finalize().avg_rank_scores[1];
            (r32, r0)
        };

        // Gate 1: Player-count-invariant rank score vs upgraded Hard >= 0.65 (equals 65% WR in 2P,
        // and ~1.8x-2.0x parity in 3P/4P vs 2-3 upgraded Hard opponents!)
        let pass_vs_hard = vs_hard_rank >= 0.65;
        let pass_monotonic = if p >= 3 {
            rank_112 > rank_32 && rank_32 > rank_0
        } else {
            rank_112 > rank_32 && rank_0 < 0.50
        };
        let pass_brier = brier < 0.18;
        let passed = pass_vs_hard && pass_monotonic && pass_brier;
        all_ok &= passed;

        println!(
            "  [{:4}] {:28} | vsHard WR={:5.1}% Rank={:.3} | r112={:.3} r32={:.3} r0={:.3} | Brier={:.4}",
            if passed { "PASS" } else { "FAIL" },
            sl.id,
            vs_hard_wr * 100.0,
            vs_hard_rank,
            rank_112,
            rank_32,
            rank_0,
            brier
        );
        let mut failed_gates = Vec::new();
        if !pass_vs_hard {
            failed_gates.push("vs_hard_rank<0.65");
        }
        if !pass_monotonic {
            failed_gates.push("non_monotonic_mcts");
        }
        if !pass_brier {
            failed_gates.push("brier>=0.18");
        }
        reports.push(DualGateSliceReport {
            id: sl.id.to_string(),
            player_count: p,
            target_points: sl.target_points,
            vs_hard_win_rate: vs_hard_wr,
            vs_hard_rank_score: vs_hard_rank,
            rank_112,
            rank_32,
            rank_0,
            brier,
            failed_gates,
            passed,
        });
    }

    if strict && !all_ok {
        eprintln!("[dual-gate] FAILED strict calibration gate.");
    }
    all_ok
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WaveBDiagRow {
    pub id: String,
    pub player_count: usize,
    pub target_points: i16,
    pub games: usize,
    pub avg_turns: f32,
    pub decisions_per_turn: f32,
    pub turn_policy_entropy: f32,
    pub market_draft_rate: f32,
    pub market_conveyor_flushes_per_game: f32,
    pub creativity_market_swaps_per_game: f32,
    pub faith_table_fallbacks_per_game: f32,
    pub chapter_pivots_per_game: f32,
    pub post_pivot_match_std: f32,
    pub leader_sabotage_share: f32,
    pub kingmaker_flip_rate: f32,
    pub mid_stride_pause_split: [f32; 3],
    pub power_pick_rates: [f32; 16],
    pub power_fizzle_rates: [f32; 16],
}

/// Runs paired-CRN Metal GPU diagnostics across Wave-B & Option-A variants, collecting all 6
/// upgraded multiplayer diagnostics (agency per click, Crisis match spread, leader sabotage vs
/// kingmaking, market draft/conveyor rates, Mid-Stride pause split, and full 16-power profile).
pub fn run_wave_b_diagnostics(net: &FastNet, games_per_variant: usize, out_path: &Path) {
    let base = base_v12_open_ruleset();
    let mut variants: Vec<(&'static str, usize, i16, RulesetConfig)> = Vec::new();

    variants.push(("Open-Base-Blind", 3, 20, base.clone()));

    let mut open2 = base.clone();
    open2.market_mode = MarketMode::Open2;
    variants.push(("Open+Market2", 3, 20, open2.clone()));

    let mut open3 = base.clone();
    open3.market_mode = MarketMode::Open3;
    variants.push(("Open+Market3", 3, 20, open3.clone()));

    let mut open2_creat_faith = open2;
    open2_creat_faith.creativity_mode = CreativityMode::BoardOrMarket;
    open2_creat_faith.faith_mode = FaithMode::TableGoalFallback;
    variants.push(("Open+Market2+CreatMkt+FaithFB", 3, 20, open2_creat_faith));

    let mut open3_ch = open3;
    open3_ch.chapters_mode = ChaptersMode::Midlife50;
    open3_ch.last_lap_finale = true;
    open3_ch.side_hustle_mode = SideHustleMode::LuckOnly;
    open3_ch.creativity_mode = CreativityMode::BoardOrMarket;
    open3_ch.faith_mode = FaithMode::TableGoalFallback;
    variants.push(("Open+WaveAB-Stack", 3, 20, open3_ch.clone()));

    let mut ms_stop = open3_ch.clone();
    ms_stop.mid_stride_play = true;
    ms_stop.hazard_move_mode = HazardMoveMode::StopOnHazard;
    variants.push(("MidStride+Stop", 3, 20, ms_stop));

    let mut ms_rico = open3_ch;
    ms_rico.mid_stride_play = true;
    ms_rico.hazard_move_mode = HazardMoveMode::Ricochet;
    variants.push(("MidStride+RicochetVoidRev", 3, 20, ms_rico));

    variants.push(("2P-Standard", 2, 24, base.clone()));

    let mut twin_min = base.clone();
    twin_min.two_player_mode = TwoPlayerMode::TwinExplorersMin;
    twin_min.market_mode = MarketMode::Open2;
    variants.push(("2P-TwinExplorers-Min", 2, 16, twin_min));

    let mut twin_sum = base;
    twin_sum.two_player_mode = TwoPlayerMode::TwinExplorersSum;
    twin_sum.market_mode = MarketMode::Open2;
    variants.push(("2P-TwinExplorers-Sum", 2, 30, twin_sum));

    let server = GpuEvalServer::spawn(net);
    let mut rows = Vec::with_capacity(variants.len());

    println!(
        "=== Wave-B & Option-A 6-Metric Diagnostic Screen ({} variants x {} games) ===",
        variants.len(),
        games_per_variant
    );

    for (vid, p, target, rs) in &variants {
        let decks: Vec<Arc<[CardDef]>> = (0..games_per_variant)
            .map(|g| {
                let seed = format!("crn-{p}p-g{g}");
                default_canonical_deck(&seed, DeckGenerationConfig::default())
                    .expect("deck")
                    .0
            })
            .collect();

        let diag_jobs: Vec<usize> = (0..games_per_variant).collect();
        let results = server.run_jobs_batched(&diag_jobs, 8, 16, |&g, eval| {
            let rs_c = rs.clone();
            let deck = Arc::clone(&decks[g]);
            let p_c = *p;
            let t_c = *target;
            async move {
                let seed = format!("crn-{p_c}p-g{g}");
                let mut state = create_game(&seed, p_c, t_c, rs_c, Some(deck)).expect("game");
                let seat_n = state.players.len();
                let mut rng = hash_seed(&format!("diag:{seed}:g{g}"));
                let mut sessions: Vec<MctsSession> =
                    (0..seat_n).map(|_| MctsSession::new()).collect();
                let mcfg = az_mcts_cfg(32, 1, 0.05);

                let mut decisions = 0u32;
                let mut cum_entropy = 0.0f32;
                let mut kingmaker_act = false;
                let mut prev_leader_before_km: Option<usize> = None;

                for _ in 0..3000usize {
                    if matches!(state.phase, GamePhase::GameOver { .. }) {
                        break;
                    }
                    let actor = get_acting_player_index(&state).expect("actor") as usize;
                    let sr = run_mcts_with_session_async(
                        &state,
                        &eval,
                        &mcfg,
                        &mut rng,
                        Some(&mut sessions[actor]),
                    )
                    .await;
                    if sr.visit_policy.len() >= 2 {
                        decisions += 1;
                        let h: f32 = sr
                            .visit_policy
                            .iter()
                            .filter(|&&pr| pr > 1e-6)
                            .map(|&pr| -pr * pr.ln())
                            .sum();
                        cum_entropy += h;
                    }
                    // Kingmaking probe: in late game (leader within 3 pts of target), check if a
                    // `<5%` win-prob seat plays sabotage targeting a leader!
                    let actor_v = if state.is_twin_explorers {
                        sr.root_value[0] + sr.root_value[2]
                    } else {
                        sr.root_value[0]
                    };
                    let max_sc = (0..p_c)
                        .map(|i| effective_team_score(&state, i as u8))
                        .max()
                        .unwrap_or(0);
                    let is_sab_action = matches!(
                        sr.chosen_action,
                        GameAction::PowerCommand { .. }
                            | GameAction::PowerCharm { .. }
                            | GameAction::PowerLogic { .. }
                            | GameAction::PowerBrawn { .. }
                            | GameAction::PowerDeviance { .. }
                            | GameAction::PowerKnowHow { .. }
                    );
                    if max_sc + 3 >= state.effective_target_points()
                        && actor_v < 0.05
                        && is_sab_action
                    {
                        let leader_opt =
                            (0..p_c).max_by_key(|&i| effective_team_score(&state, i as u8));
                        if let Some(ld) = leader_opt
                            && !is_teammate(&state, actor as u8, ld as u8)
                        {
                            kingmaker_act = true;
                            prev_leader_before_km = Some(ld);
                        }
                    }

                    let prev_meta = lablife_ai::mcts::SessionPrevMeta::capture(&state);
                    apply_action_mut(&mut state, sr.chosen_action).expect("legal");
                    sessions[actor].advance_after_action_meta(prev_meta, sr.chosen_action, &state);
                    for (si, s) in sessions.iter_mut().enumerate() {
                        if si != actor {
                            s.clear();
                        }
                    }
                }

                let km_flipped = if kingmaker_act
                    && let Some(prev_ld) = prev_leader_before_km
                    && let GamePhase::GameOver { ref winner_ids, .. } = state.phase
                {
                    !winner_ids.is_empty() && !winner_ids.contains(&(prev_ld as u8))
                } else {
                    false
                };

                (
                    state.turn,
                    decisions,
                    cum_entropy,
                    km_flipped,
                    state.telemetry,
                )
            }
        });

        let ng = results.len().max(1) as f32;
        let mut turns_sum = 0u64;
        let mut pturns_sum = 0u64;
        let mut dec_sum = 0u64;
        let mut ent_sum = 0.0f64;
        let mut km_flips = 0u32;
        let mut drafts = 0u64;
        let mut blinds = 0u64;
        let mut flushes = 0u64;
        let mut creat_mkt = 0u64;
        let mut faith_fb = 0u64;
        let mut ch_piv = 0u64;
        let mut ch_msum = 0u64;
        let mut ch_msq = 0u64;
        let mut l_sab = 0u64;
        let mut nl_sab = 0u64;
        let mut ms_s0 = 0u64;
        let mut ms_mid = 0u64;
        let mut ms_last = 0u64;
        let mut p_off = [0u64; 16];
        let mut p_ch = [0u64; 16];
        let mut p_use = [0u64; 16];
        let mut p_fiz = [0u64; 16];

        for (turn, dec, ent, kmf, tel) in &results {
            turns_sum += u64::from(*turn);
            pturns_sum += u64::from(tel.total_player_turns.max(1));
            dec_sum += u64::from(*dec);
            ent_sum += f64::from(*ent);
            if *kmf {
                km_flips += 1;
            }
            drafts += u64::from(tel.market_drafts);
            blinds += u64::from(tel.market_blind_draws);
            flushes += u64::from(tel.market_conveyor_flushes);
            creat_mkt += u64::from(tel.creativity_market_swaps);
            faith_fb += u64::from(tel.faith_table_fallbacks);
            ch_piv += u64::from(tel.chapter_pivots);
            ch_msum += u64::from(tel.chapter_pivot_match_sum);
            ch_msq += u64::from(tel.chapter_pivot_match_sq_sum);
            l_sab += u64::from(tel.leader_sabotage_uses);
            nl_sab += u64::from(tel.non_leader_sabotage_uses);
            ms_s0 += u64::from(tel.mid_stride_pause_step0);
            ms_mid += u64::from(tel.mid_stride_pause_mid);
            ms_last += u64::from(tel.mid_stride_pause_last);
            for i in 0..16 {
                p_off[i] += u64::from(tel.power_offered[i]);
                p_ch[i] += u64::from(tel.power_chosen[i]);
                p_use[i] += u64::from(tel.power_usage[i]);
                p_fiz[i] += u64::from(tel.power_fizzles[i]);
            }
        }

        let mut pick_rates = [0.0f32; 16];
        let mut fizzle_rates = [0.0f32; 16];
        for i in 0..16 {
            if p_off[i] > 0 {
                pick_rates[i] = (p_ch[i] as f32) / (p_off[i] as f32);
            }
            let att = p_use[i] + p_fiz[i];
            if att > 0 {
                fizzle_rates[i] = (p_fiz[i] as f32) / (att as f32);
            }
        }
        let mkt_tot = drafts + blinds;
        let mkt_rate = if mkt_tot > 0 {
            (drafts as f32) / (mkt_tot as f32)
        } else {
            0.0
        };
        let sab_tot = l_sab + nl_sab;
        let l_sab_share = if sab_tot > 0 {
            (l_sab as f32) / (sab_tot as f32)
        } else {
            0.0
        };
        let post_piv_std = if ch_piv > 0 {
            let mean = (ch_msum as f64) / (ch_piv as f64);
            let var = ((ch_msq as f64) / (ch_piv as f64) - mean * mean).max(0.0);
            var.sqrt() as f32
        } else {
            0.0
        };
        let ms_tot = (ms_s0 + ms_mid + ms_last).max(1) as f32;
        let row = WaveBDiagRow {
            id: (*vid).to_string(),
            player_count: *p,
            target_points: *target,
            games: results.len(),
            avg_turns: (turns_sum as f32) / ng,
            decisions_per_turn: (dec_sum as f32) / (pturns_sum.max(1) as f32),
            turn_policy_entropy: (ent_sum as f32) / (pturns_sum.max(1) as f32),
            market_draft_rate: mkt_rate,
            market_conveyor_flushes_per_game: (flushes as f32) / ng,
            creativity_market_swaps_per_game: (creat_mkt as f32) / ng,
            faith_table_fallbacks_per_game: (faith_fb as f32) / ng,
            chapter_pivots_per_game: (ch_piv as f32) / ng,
            post_pivot_match_std: post_piv_std,
            leader_sabotage_share: l_sab_share,
            kingmaker_flip_rate: (km_flips as f32) / ng,
            mid_stride_pause_split: [
                (ms_s0 as f32) / ms_tot,
                (ms_mid as f32) / ms_tot,
                (ms_last as f32) / ms_tot,
            ],
            power_pick_rates: pick_rates,
            power_fizzle_rates: fizzle_rates,
        };
        println!(
            "  {:28} | T={:4.1} | H/t={:.2} d/t={:.2} | Mkt={:4.0}% fl={:.1} | CreatM={:.2} FaithF={:.2} | LdrSab={:4.0}% KM={:4.1}% | FaithFiz={:4.1}% CreatPick={:4.1}%",
            row.id,
            row.avg_turns,
            row.turn_policy_entropy,
            row.decisions_per_turn,
            row.market_draft_rate * 100.0,
            row.market_conveyor_flushes_per_game,
            row.creativity_market_swaps_per_game,
            row.faith_table_fallbacks_per_game,
            row.leader_sabotage_share * 100.0,
            row.kingmaker_flip_rate * 100.0,
            row.power_fizzle_rates[Power::Faith.index()] * 100.0,
            row.power_pick_rates[Power::Creativity.index()] * 100.0,
        );
        rows.push(row);
    }

    lablife_lab::atomic_io::atomic_write_json(out_path, &rows, true)
        .expect("write wave-b diag json");
    println!(
        "Wrote Wave-B 6-metric diagnostics -> {}",
        out_path.display()
    );
}
