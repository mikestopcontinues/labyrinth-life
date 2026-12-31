use crate::eval::{ArenaMatchAccumulator, AsyncSeatAgent, play_single_arena_game_async_ex};
use crate::gpu_eval::GpuEvalServer;
use crate::rules_lab::az_mcts_cfg;
pub use crate::wave_b_diag::{WaveBDiagRow, run_wave_b_diagnostics};
use anyhow::{Result, anyhow};
use lablife_ai::fast_net::FastNet;
use lablife_ai::heuristic::AiDifficulty;
use lablife_core::DeckGenerationConfig;
use lablife_rules::types::{
    BoardTopology, CardDef, ChaptersMode, CharmMode, CommandMode, DefenseSlot, FreshHexMode,
    GoalSwapMode, HazardMoveMode, LuckMode, PhilosophyMode, RulesetSpec, SanctuaryScope,
    SideHustleMode, StealthMode, default_canonical_deck,
};
use serde::Serialize;
use std::sync::Arc;

#[derive(Clone)]
struct SliceSpec {
    id: &'static str,
    player_count: usize,
    target_points: i16,
    ruleset: RulesetSpec,
}

pub(crate) const fn base_v13_open_ruleset() -> RulesetSpec {
    RulesetSpec {
        board: BoardTopology::Open,
        hazard_move: HazardMoveMode::Stop,
        fresh_hex: FreshHexMode::Off,
        goal_swap: GoalSwapMode::Draw2Pick1,
        defense: DefenseSlot::KnowHow {
            sanctuary: SanctuaryScope::SelfOrPerimeter,
            luck: LuckMode::Draw3Keep3,
            philosophy: PhilosophyMode::DiscardBlindTop,
        },
        command: CommandMode::Hijack3,
        stealth: StealthMode::WhiteOnly,
        charm: CharmMode::FlipOnly,
        chapters: ChaptersMode::Off,
        side_hustle: SideHustleMode::Off,
        greed_reinvention: true,
    }
}

fn build_dual_gate_slices() -> Vec<SliceSpec> {
    let base = base_v13_open_ruleset();

    let card_sanc = RulesetSpec {
        defense: DefenseSlot::KnowHow {
            sanctuary: SanctuaryScope::CardOnly,
            luck: LuckMode::Draw3Keep3,
            philosophy: PhilosophyMode::DiscardBlindTop,
        },
        ..base
    };
    let self_or_card_sanc = RulesetSpec {
        defense: DefenseSlot::Luck {
            sanctuary: SanctuaryScope::SelfOrCard,
            philosophy: PhilosophyMode::DiscardDraw2Pick1,
        },
        side_hustle: SideHustleMode::LuckOnly,
        ..base
    };
    let phil_sanc = RulesetSpec {
        defense: DefenseSlot::Philosophy {
            sanctuary: SanctuaryScope::SelfAndCard,
            luck: LuckMode::Draw2Keep3,
        },
        chapters: ChaptersMode::Midlife50,
        ..base
    };
    let charm_peek_swap = RulesetSpec {
        charm: CharmMode::PeekAndSwap,
        goal_swap: GoalSwapMode::Draw1PickHand,
        ..base
    };
    let local_tp = RulesetSpec {
        stealth: StealthMode::LocalTeleport,
        hazard_move: HazardMoveMode::Ricochet,
        charm: CharmMode::FlipAndPeek,
        ..base
    };
    let phil_keep_goal = RulesetSpec {
        defense: DefenseSlot::None {
            luck: LuckMode::Draw3Keep3,
            philosophy: PhilosophyMode::KeepGoalHand,
        },
        chapters: ChaptersMode::LateTwist66,
        side_hustle: SideHustleMode::GreedOnly,
        ..base
    };
    let pm18_combo = RulesetSpec {
        board: BoardTopology::Playmat18,
        defense: DefenseSlot::KnowHow {
            sanctuary: SanctuaryScope::SelfOrCard,
            luck: LuckMode::Draw2Keep3,
            philosophy: PhilosophyMode::DiscardDraw1Hand,
        },
        goal_swap: GoalSwapMode::Draw1PickHand,
        charm: CharmMode::PeekAndSwap,
        stealth: StealthMode::LocalTeleport,
        ..base
    };
    let blind_canon5_5p = RulesetSpec {
        goal_swap: GoalSwapMode::BlindTop,
        defense: DefenseSlot::KnowHow {
            sanctuary: SanctuaryScope::SelfOrPerimeter,
            luck: LuckMode::ReplaceHand,
            philosophy: PhilosophyMode::DiscardBlindTop,
        },
        command: CommandMode::Canon5,
        chapters: ChaptersMode::ThreeAct3366,
        side_hustle: SideHustleMode::KnowHowOnly,
        greed_reinvention: false,
        ..base
    };
    let canon3_blind_6p = RulesetSpec {
        goal_swap: GoalSwapMode::BlindTop,
        fresh_hex: FreshHexMode::OncePerTurn,
        defense: DefenseSlot::KnowHow {
            sanctuary: SanctuaryScope::SelfAndPerimeter,
            luck: LuckMode::Draw3Keep3,
            philosophy: PhilosophyMode::DiscardBlindTop,
        },
        command: CommandMode::Canon3,
        stealth: StealthMode::SameCardOnly,
        ..base
    };
    let canon5_no_greed_4p = RulesetSpec {
        defense: DefenseSlot::None {
            luck: LuckMode::ReplaceHand,
            philosophy: PhilosophyMode::DiscardBlindTop,
        },
        command: CommandMode::Canon5,
        stealth: StealthMode::WhiteOrSameCard,
        greed_reinvention: false,
        ..base
    };

    vec![
        SliceSpec {
            id: "Sanc-CardOnly",
            player_count: 3,
            target_points: 20,
            ruleset: card_sanc,
        },
        SliceSpec {
            id: "LuckSanc-SelfOrCard+SH",
            player_count: 3,
            target_points: 20,
            ruleset: self_or_card_sanc,
        },
        SliceSpec {
            id: "PhilSanc-SelfAndCard+Ch50",
            player_count: 3,
            target_points: 20,
            ruleset: phil_sanc,
        },
        SliceSpec {
            id: "Charm-PeekSwap+VoidHand",
            player_count: 3,
            target_points: 20,
            ruleset: charm_peek_swap,
        },
        SliceSpec {
            id: "Stealth-LocalTP+Ricochet",
            player_count: 4,
            target_points: 18,
            ruleset: local_tp,
        },
        SliceSpec {
            id: "Phil-KeepGoalHand+Ch66",
            player_count: 3,
            target_points: 20,
            ruleset: phil_keep_goal,
        },
        SliceSpec {
            id: "PM18-v13-Combo-2P",
            player_count: 2,
            target_points: 24,
            ruleset: pm18_combo,
        },
        SliceSpec {
            id: "BlindTop-C5-Repl-5P",
            player_count: 5,
            target_points: 16,
            ruleset: blind_canon5_5p,
        },
        SliceSpec {
            id: "Canon3-BlindTop-6P",
            player_count: 6,
            target_points: 16,
            ruleset: canon3_blind_6p,
        },
        SliceSpec {
            id: "Canon5-NoGreed-4P",
            player_count: 4,
            target_points: 18,
            ruleset: canon5_no_greed_4p,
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
    pub baseline_brier: f32,
    pub brier_skill_score: f32,
    pub failed_gates: Vec<&'static str>,
    pub passed: bool,
}

fn brier_skill_score(brier: f32, players: usize) -> (f64, f32) {
    let baseline_brier = ((players - 1) as f64) / ((players * players) as f64);
    let bss = (1.0 - f64::from(brier) / baseline_brier) as f32;
    (baseline_brier, bss)
}

/// Runs the strict `v13` Dual Calibration Gate across every active `v13` mechanic slice (2P..=6P):
/// 1. `v13` (32 sims) vs. `Heuristic(Hard)` rank score >= 0.65
/// 2. Within-`v13` MCTS scaling strictly monotonic (`112 > 32 > 0`) + Brier Skill Score >= 0.25.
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
        "=== v13 Dual Calibration Gate ({} slices x {} games/test on {}) ===",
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
            let rs = sl.ruleset;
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
            let rs = sl.ruleset;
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
            let r32 = scale_res.avg_rank_scores[1];
            let agents_0 = vec![
                AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.0)),
                AsyncSeatAgent::AlphaZero(az_mcts_cfg(0, 1, 0.0)),
            ];
            let jobs_0: Vec<usize> = (0..games_per_slice).collect();
            let s0_res = server.run_jobs_batched(&jobs_0, 8, 16, |&g, eval| {
                let agents = agents_0.clone();
                let rs = sl.ruleset;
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

        let (baseline_brier, brier_skill_score) = brier_skill_score(brier, p);
        let pass_vs_hard = vs_hard_rank >= 0.65;
        let pass_monotonic = if p >= 3 {
            rank_112 > rank_32 && rank_32 > rank_0
        } else {
            rank_112 > rank_32 && rank_0 < 0.50
        };
        let pass_bss = brier_skill_score >= 0.25;
        let passed = pass_vs_hard && pass_monotonic && pass_bss;
        all_ok &= passed;

        println!(
            "  [{:4}] {:28} | vsHard WR={:5.1}% Rank={:.3} | r112={:.3} r32={:.3} r0={:.3} | Brier={:.4} (base={:.4}, BSS={:+.3})",
            if passed { "PASS" } else { "FAIL" },
            sl.id,
            vs_hard_wr * 100.0,
            vs_hard_rank,
            rank_112,
            rank_32,
            rank_0,
            brier,
            baseline_brier,
            brier_skill_score,
        );
        let mut failed_gates = Vec::new();
        if !pass_vs_hard {
            failed_gates.push("vs_hard_rank<0.65");
        }
        if !pass_monotonic {
            failed_gates.push("non_monotonic_mcts");
        }
        if !pass_bss {
            failed_gates.push("bss<0.25");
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
            baseline_brier: baseline_brier as f32,
            brier_skill_score,
            failed_gates,
            passed,
        });
    }

    if strict && !all_ok {
        eprintln!("[dual-gate] FAILED strict calibration gate.");
    }
    println!("{}", serde_json::to_string_pretty(&reports)?);
    Ok(all_ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brier_skill_score_rejects_uniform_4p_predictor_and_covers_all_player_counts() {
        let (base4, bss_uniform4) = brier_skill_score(0.1875, 4);
        assert!((base4 - 0.1875).abs() < 1e-12);
        assert!(bss_uniform4.abs() < 1e-6);
        let (_, bss_weak4) = brier_skill_score(0.16, 4);
        assert!(
            bss_weak4 < 0.25,
            "4P raw 0.16 must fail BSS>=0.25: {bss_weak4}"
        );
        let (_, bss_good4) = brier_skill_score(0.12, 4);
        assert!(
            bss_good4 >= 0.25,
            "4P raw 0.12 should pass BSS>=0.25: {bss_good4}"
        );

        let slices = build_dual_gate_slices();
        assert!(slices.iter().any(|s| s.player_count == 5));
        assert!(slices.iter().any(|s| s.player_count == 6));
        assert!(
            slices
                .iter()
                .any(|s| s.ruleset.goal_swap == GoalSwapMode::BlindTop)
        );
        assert!(slices.iter().any(|s| !s.ruleset.greed_reinvention));
        assert!(
            slices
                .iter()
                .any(|s| s.ruleset.command == CommandMode::Canon5)
        );
        assert!(
            slices
                .iter()
                .any(|s| s.ruleset.command == CommandMode::Canon3)
        );
        assert!(
            slices
                .iter()
                .any(|s| s.ruleset.defense.luck_mode() == Some(LuckMode::ReplaceHand))
        );
    }
}
