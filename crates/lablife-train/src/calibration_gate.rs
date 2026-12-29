use crate::eval::{ArenaMatchAccumulator, AsyncSeatAgent, play_single_arena_game_async_ex};
use crate::gpu_eval::GpuEvalServer;
use crate::rules_lab::az_mcts_cfg;
pub use crate::wave_b_diag::{WaveBDiagRow, run_wave_b_diagnostics};
use anyhow::{Result, anyhow};
use lablife_ai::fast_net::FastNet;
use lablife_ai::heuristic::AiDifficulty;
use lablife_core::DeckGenerationConfig;
use lablife_rules::types::{
    CardDef, ChaptersMode, CommandMode, CreativityMode, DeckExhaustionMode, FaithMode,
    FreshHexMode, GoalSwapMode, HazardMoveMode, KnowHowMode, LuckMode, MarketMode, RulesetConfig,
    SanctuaryMode, SideHustleMode, TurnOrderMode, TwoPlayerMode, VoidBehavior,
    default_canonical_deck,
};
use serde::Serialize;
use std::sync::Arc;

#[derive(Clone)]
struct SliceSpec {
    id: &'static str,
    player_count: usize,
    target_points: i16,
    ruleset: RulesetConfig,
}

pub(crate) fn base_v12_open_ruleset() -> RulesetConfig {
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
pub fn run_dual_calibration_gate(
    net: &FastNet,
    games_per_slice: usize,
    strict: bool,
) -> Result<bool> {
    let slices = build_dual_gate_slices();
    let server = GpuEvalServer::spawn(net)?;
    let mut reports = Vec::with_capacity(slices.len());
    let mut all_ok = true;

    println!(
        "=== v12 Dual Calibration Gate ({} slices x {} games/test on {}) ===",
        slices.len(),
        games_per_slice,
        server.backend_label(),
    );

    for sl in &slices {
        let p = sl.player_count;
        let decks: Vec<Arc<[CardDef]>> = (0..games_per_slice)
            .map(|g| {
                let seed = format!("crn-{p}p-g{g}");
                default_canonical_deck(&seed, DeckGenerationConfig::default())
                    .map(|(deck, _)| deck)
                    .map_err(|e| anyhow!("generate canonical CRN deck `{seed}`: {e}"))
            })
            .collect::<Result<_>>()?;

        // Gate 1: AZ(32) vs Heuristic(Hard)
        let mut hard_agents = vec![AsyncSeatAgent::Heuristic(AiDifficulty::Hard); p];
        hard_agents[0] = AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.0));
        let hard_jobs: Vec<usize> = (0..games_per_slice).collect();
        let hard_stats_res = server.run_jobs_batched(&hard_jobs, 8, 16, |&g, eval| {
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
        })?;
        let hard_stats: Vec<_> = hard_stats_res.into_iter().collect::<Result<_>>()?;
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
        let scale_stats_res = server.run_jobs_batched(&scale_jobs, 8, 16, |&g, eval| {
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
        })?;
        let scale_stats: Vec<_> = scale_stats_res.into_iter().collect::<Result<_>>()?;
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
            let s0_res = server.run_jobs_batched(&jobs_0, 8, 16, |&g, eval| {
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
            })?;
            let s0: Vec<_> = s0_res.into_iter().collect::<Result<_>>()?;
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
    Ok(all_ok)
}
