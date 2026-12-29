use super::sync_runner::run_arena_match;
use super::types::{
    ANCHOR_EASY_ELO, ANCHOR_HARD_ELO, ANCHOR_MED_ELO, SeatAgent, multiplayer_win_rate_to_elo_delta,
    win_rate_to_elo_delta,
};
use anyhow::{Context, Result};
use lablife_ai::fast_net::FastNet;
use lablife_ai::heuristic::AiDifficulty;
use lablife_ai::mcts::{AlphaZeroTier, MctsConfig, SearchStrategy};
use lablife_rules::types::{DeckExhaustionMode, RulesetConfig};
use lablife_store::io::atomic_write_json;
use serde::{Deserialize, Serialize};

pub fn run_tier_calibration(net: &FastNet, games: usize) -> Result<()> {
    let canon = RulesetConfig::canonical();
    let easy = SeatAgent::Heuristic(AiDifficulty::Easy);
    let med = SeatAgent::Heuristic(AiDifficulty::Medium);
    let hard = SeatAgent::Heuristic(AiDifficulty::Hard);

    println!("\n=== AlphaZero Difficulty Tier Calibration ({games}g/match, Canonical Flat-7) ===");
    println!(
        "{:<12} | {:>5} | {:>4} | {:>8} | {:>8} | {:>8} | {:>7}",
        "Tier", "Sims", "Temp", "vs Easy", "vs Med", "vs Hard", "Est Elo"
    );
    println!("{}", "-".repeat(72));

    for tier in AlphaZeroTier::ALL {
        let cfg = tier.mcts_config();
        let agent = SeatAgent::az_tier(net, tier);
        let re = run_arena_match(
            &format!("cal-e-{}", tier.label()),
            &[agent, easy],
            7,
            &canon,
            None,
            games,
        )?;
        let rm = run_arena_match(
            &format!("cal-m-{}", tier.label()),
            &[agent, med],
            7,
            &canon,
            None,
            games,
        )?;
        let rh = run_arena_match(
            &format!("cal-h-{}", tier.label()),
            &[agent, hard],
            7,
            &canon,
            None,
            games,
        )?;
        let est_elo = 0.25 * (ANCHOR_EASY_ELO + win_rate_to_elo_delta(re.win_rates[0]))
            + 0.40 * (ANCHOR_MED_ELO + win_rate_to_elo_delta(rm.win_rates[0]))
            + 0.35 * (ANCHOR_HARD_ELO + win_rate_to_elo_delta(rh.win_rates[0]));
        println!(
            "{:<12} | {:>2}x{:<2} | {:>4.2} | {:>7.1}% | {:>7.1}% | {:>7.1}% | {:>7.0}",
            tier.label(),
            cfg.simulations(),
            cfg.determinizations(),
            cfg.temperature(),
            re.win_rates[0] * 100.0,
            rm.win_rates[0] * 100.0,
            rh.win_rates[0] * 100.0,
            est_elo,
        );
    }
    Ok(())
}

pub fn run_balance_sweep(net: &FastNet, sims: usize, games_per_cell: usize) -> Result<()> {
    let modes: Vec<(&str, RulesetConfig)> = vec![
        ("canonical", RulesetConfig::canonical()),
        ("infinite-playmat", RulesetConfig::infinite_playmat()),
        ("sudden-death-only", {
            let mut r = RulesetConfig::canonical();
            r.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;
            r
        }),
    ];

    println!(
        "\n=== Stage 3 AlphaZero Balance Telemetry ({sims} MCTS sims, {games_per_cell} games/cell) ==="
    );

    for (mode_name, ruleset) in &modes {
        println!("\n-- Mode: {mode_name} --");
        for target in [7i16, 8, 9, 11] {
            if *mode_name == "sudden-death-only" && target > 8 {
                continue;
            }
            if *mode_name == "infinite-playmat" && target > 8 {
                continue;
            }
            println!("  [Target = {target}]");
            for p in 2..=6 {
                let agents = vec![SeatAgent::az_eval(net, sims, 1); p];
                let res = run_arena_match(
                    &format!("sw-{mode_name}"),
                    &agents,
                    target,
                    ruleset,
                    None,
                    games_per_cell,
                )?;
                let tp = res.avg_turns / (p as f32);
                println!(
                    "    {p}P | total {:>5.1}t ({:>4.1}/p) | SD {:>3.0}% | spread {:>4.1} | deadEnd {:>4.1} | void {:>3.1} | sabPwr {:>4.1}",
                    res.avg_turns,
                    tp,
                    res.sd_rate * 100.0,
                    res.avg_spread,
                    res.avg_dead_ends,
                    res.avg_voids,
                    res.avg_sabotage,
                );
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchScalePoint {
    pub label: String,
    pub total_sims: usize,
    pub vs_easy: f32,
    pub vs_med: f32,
    pub vs_hard: f32,
    pub elo: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HorizonPoint {
    pub target_points: i16,
    pub matchup: String,
    pub win_rate: f32,
    pub avg_turns: f32,
    pub elo_delta: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerCountPoint {
    pub player_count: usize,
    pub matchup: String,
    pub strong_win_rate: f32,
    pub fair_share: f32,
    pub lift_ratio: f32,
    pub implied_elo_delta: f32,
    pub avg_turns: f32,
    pub avg_sabotage: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MixedTableResult {
    pub label: String,
    pub seats: Vec<String>,
    pub win_rates: Vec<f32>,
    pub avg_turns: f32,
    pub avg_sabotage: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairwiseMatrix {
    pub labels: Vec<String>,
    /// Row i vs Col j: win rate of Row i in 2P Canonical Flat-7.
    pub win_rates: Vec<Vec<f32>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapabilityStudyReport {
    pub games_per_match: usize,
    pub search_scaling: Vec<SearchScalePoint>,
    pub horizon_scaling: Vec<HorizonPoint>,
    pub player_count_compression: Vec<PlayerCountPoint>,
    pub mixed_tables: Vec<MixedTableResult>,
    pub pairwise_2p: PairwiseMatrix,
}

/// Runs a comprehensive empirical study disentangling game-intrinsic skill normalization
/// (horizon luck, multiplayer bash-the-leader, player count) from search/network ceilings.
pub fn run_capability_study(net: &FastNet, games: usize, out_path: &std::path::Path) -> Result<()> {
    let canon = RulesetConfig::canonical();
    let easy = SeatAgent::Heuristic(AiDifficulty::Easy);
    let med = SeatAgent::Heuristic(AiDifficulty::Medium);
    let hard = SeatAgent::Heuristic(AiDifficulty::Hard);
    let az_nov = SeatAgent::az_tier(net, AlphaZeroTier::Novice);
    let az_cas = SeatAgent::az_tier(net, AlphaZeroTier::Casual);
    let az_clb = SeatAgent::az_tier(net, AlphaZeroTier::Club);
    let az_exp = SeatAgent::az_tier(net, AlphaZeroTier::Expert);

    println!("=== Running Capability & Skill-Normalization Study ({games}g/match) ===");

    // 1. Search-budget scaling (0 -> 768 total sims)
    println!("[1/5] Search-budget scaling (0..768 sims)...");
    let mk_cfg = |simulations: usize, determinizations: usize, temperature: f32| {
        let strategy = if simulations == 0 {
            SearchStrategy::Direct { temperature }
        } else {
            SearchStrategy::Puct {
                simulations,
                determinizations,
                c_puct: 1.4,
                fpu_reduction: 0.24,
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.0,
                temperature,
                prune_policy_target: false,
            }
        };
        MctsConfig::from_strategy(strategy, false)
    };
    let budgets: Vec<(&str, MctsConfig)> = vec![
        ("0 (Policy T=1.0)", mk_cfg(0, 1, 1.0)),
        ("0 (Policy Greedy)", mk_cfg(0, 1, 0.0)),
        ("12x1 (12)", mk_cfg(12, 1, 0.0)),
        ("48x1 (48)", mk_cfg(48, 1, 0.0)),
        ("96x2 (192)", mk_cfg(96, 2, 0.0)),
        ("240x2 (480)", mk_cfg(240, 2, 0.0)),
        ("384x2 (768)", mk_cfg(384, 2, 0.0)),
    ];
    let mut search_scaling = Vec::new();
    for (lbl, cfg) in budgets {
        let a = SeatAgent::AlphaZero { net, cfg };
        let re = run_arena_match(&format!("sc-e-{lbl}"), &[a, easy], 7, &canon, None, games)?;
        let rm = run_arena_match(&format!("sc-m-{lbl}"), &[a, med], 7, &canon, None, games)?;
        let rh = run_arena_match(&format!("sc-h-{lbl}"), &[a, hard], 7, &canon, None, games)?;
        let elo = 0.25 * (ANCHOR_EASY_ELO + win_rate_to_elo_delta(re.win_rates[0]))
            + 0.40 * (ANCHOR_MED_ELO + win_rate_to_elo_delta(rm.win_rates[0]))
            + 0.35 * (ANCHOR_HARD_ELO + win_rate_to_elo_delta(rh.win_rates[0]));
        println!(
            "  {:<18} | E:{:>5.1}% M:{:>5.1}% H:{:>5.1}% | Elo {:>4.0}",
            lbl,
            re.win_rates[0] * 100.0,
            rm.win_rates[0] * 100.0,
            rh.win_rates[0] * 100.0,
            elo
        );
        search_scaling.push(SearchScalePoint {
            label: lbl.to_string(),
            total_sims: cfg.simulations() * cfg.determinizations(),
            vs_easy: re.win_rates[0],
            vs_med: rm.win_rates[0],
            vs_hard: rh.win_rates[0],
            elo,
        });
    }

    // 2. Horizon / Game-length scaling (Target 7 vs 11 vs 15, 2P)
    println!("[2/5] Horizon scaling (Target = 7, 11, 15)...");
    let mut horizon_scaling = Vec::new();
    let horizon_pairs: Vec<(&str, SeatAgent<'_>, SeatAgent<'_>)> = vec![
        ("AZ-Expert vs Easy", az_exp, easy),
        ("AZ-Expert vs Medium", az_exp, med),
        ("AZ-Expert vs Hard", az_exp, hard),
        ("Hard vs Easy", hard, easy),
        ("Hard vs Medium", hard, med),
        ("Medium vs Easy", med, easy),
    ];
    for target in [7i16, 11, 15] {
        for (name, a, b) in &horizon_pairs {
            let res = run_arena_match(
                &format!("hor-{name}-T{target}"),
                &[*a, *b],
                target,
                &canon,
                None,
                games,
            )?;
            horizon_scaling.push(HorizonPoint {
                target_points: target,
                matchup: (*name).to_string(),
                win_rate: res.win_rates[0],
                avg_turns: res.avg_turns,
                elo_delta: win_rate_to_elo_delta(res.win_rates[0]),
            });
        }
    }

    // 3. Player-count skill compression (2P..6P, Flat-7): 1 Strong vs (N-1) Weak
    println!("[3/5] Player-count skill compression (2P..6P)...");
    let mut player_count_compression = Vec::new();
    let pc_matchups: Vec<(&str, SeatAgent<'_>, SeatAgent<'_>)> = vec![
        ("1x AZ-Expert vs Easy", az_exp, easy),
        ("1x AZ-Expert vs Medium", az_exp, med),
        ("1x AZ-Expert vs Hard", az_exp, hard),
        ("1x Hard vs Easy", hard, easy),
        ("1x Hard vs Medium", hard, med),
        ("1x Medium vs Easy", med, easy),
    ];
    for p in 2..=6 {
        for (name, strong, weak) in &pc_matchups {
            let mut agents = Vec::with_capacity(p);
            agents.push(*strong);
            for _ in 1..p {
                agents.push(*weak);
            }
            let res = run_arena_match(&format!("pc-{name}-{p}p"), &agents, 7, &canon, None, games)?;
            let fair = 1.0 / (p as f32);
            let wr = res.win_rates[0];
            player_count_compression.push(PlayerCountPoint {
                player_count: p,
                matchup: (*name).to_string(),
                strong_win_rate: wr,
                fair_share: fair,
                lift_ratio: wr / fair,
                implied_elo_delta: multiplayer_win_rate_to_elo_delta(wr, p),
                avg_turns: res.avg_turns,
                avg_sabotage: res.avg_sabotage,
            });
        }
    }

    // 4. Mixed-capability tables (seat-rotated)
    println!("[4/5] Mixed-capability tables...");
    let mixed_specs: Vec<(&str, Vec<(&str, SeatAgent<'_>)>)> = vec![
        (
            "4P Full Spectrum",
            vec![
                ("Easy", easy),
                ("Medium", med),
                ("Hard", hard),
                ("AZ-Expert", az_exp),
            ],
        ),
        (
            "4P AlphaZero Ladder",
            vec![
                ("AZ-Novice", az_nov),
                ("AZ-Casual", az_cas),
                ("AZ-Club", az_clb),
                ("AZ-Expert", az_exp),
            ],
        ),
        (
            "5P All Capabilities",
            vec![
                ("Easy", easy),
                ("AZ-Casual", az_cas),
                ("Medium", med),
                ("Hard", hard),
                ("AZ-Expert", az_exp),
            ],
        ),
        (
            "4P 2x Strong vs 2x Med",
            vec![
                ("AZ-Expert", az_exp),
                ("Hard", hard),
                ("Medium A", med),
                ("Medium B", med),
            ],
        ),
        (
            "6P Mixed Table",
            vec![
                ("Easy", easy),
                ("AZ-Novice", az_nov),
                ("Medium", med),
                ("AZ-Club", az_clb),
                ("Hard", hard),
                ("AZ-Expert", az_exp),
            ],
        ),
    ];
    let mut mixed_tables = Vec::new();
    let mix_games = (games * 3 / 2).max(36);
    for (label, seats) in mixed_specs {
        let names: Vec<String> = seats.iter().map(|(s, _)| (*s).to_string()).collect();
        let agents: Vec<SeatAgent<'_>> = seats.iter().map(|(_, a)| *a).collect();
        let res = run_arena_match(&format!("mix-{label}"), &agents, 7, &canon, None, mix_games)?;
        println!(
            "  {:<24} | {:?}",
            label,
            names
                .iter()
                .zip(res.win_rates.iter())
                .map(|(n, w)| format!("{n}:{:.0}%", w * 100.0))
                .collect::<Vec<_>>()
        );
        mixed_tables.push(MixedTableResult {
            label: label.to_string(),
            seats: names,
            win_rates: res.win_rates,
            avg_turns: res.avg_turns,
            avg_sabotage: res.avg_sabotage,
        });
    }

    // 5. Full 2P pairwise matrix (7x7)
    println!("[5/5] 2P pairwise round-robin matrix (7x7)...");
    let roster: Vec<(&str, SeatAgent<'_>)> = vec![
        ("Easy", easy),
        ("AZ-Novice", az_nov),
        ("AZ-Casual", az_cas),
        ("Medium", med),
        ("AZ-Club", az_clb),
        ("Hard", hard),
        ("AZ-Expert", az_exp),
    ];
    let k = roster.len();
    let mut mat = vec![vec![0.5f32; k]; k];
    for i in 0..k {
        for j in (i + 1)..k {
            let res = run_arena_match(
                &format!("rr-{}-vs-{}", roster[i].0, roster[j].0),
                &[roster[i].1, roster[j].1],
                7,
                &canon,
                None,
                games,
            )?;
            mat[i][j] = res.win_rates[0];
            mat[j][i] = res.win_rates[1];
        }
    }

    let report = CapabilityStudyReport {
        games_per_match: games,
        search_scaling,
        horizon_scaling,
        player_count_compression,
        mixed_tables,
        pairwise_2p: PairwiseMatrix {
            labels: roster.into_iter().map(|(s, _)| s.to_string()).collect(),
            win_rates: mat,
        },
    };

    atomic_write_json(out_path, &report, true)
        .with_context(|| format!("write capability study json {}", out_path.display()))?;
    println!("Saved capability study JSON -> {}", out_path.display());
    Ok(())
}
