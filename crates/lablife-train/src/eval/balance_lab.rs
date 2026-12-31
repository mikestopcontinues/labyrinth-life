use super::sync_runner::run_arena_match;
use super::types::SeatAgent;
use anyhow::{Context, Result, bail};
use lablife_ai::fast_net::FastNet;
use lablife_ai::mcts::{AlphaZeroTier, MctsConfig, SearchStrategy};
use lablife_rules::types::{
    BoardTopology, ChaptersMode, CharmMode, CommandMode, DefenseSlot, FreshHexMode, GoalSwapMode,
    HazardMoveMode, LuckMode, PhilosophyMode, RulesetSpec, SanctuaryScope, SideHustleMode,
    StealthMode,
};
use lablife_store::io::atomic_write_json;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BalanceLabRow {
    pub stage: u8,
    pub id: String,
    pub label: String,
    pub category: String,
    pub target_points: i16,
    pub player_count: usize,
    #[serde(default)]
    pub board_type: String,
    #[serde(default)]
    pub hazard_move: String,
    #[serde(default)]
    pub goal_swap: String,
    #[serde(default)]
    pub sanctuary_slot: String,
    #[serde(default)]
    pub sanctuary_mode: String,
    #[serde(default)]
    pub charm_mode: String,
    #[serde(default)]
    pub stealth_mode: String,
    pub exp_vs_clb_lift: f32,
    pub clb_vs_nov_lift: f32,
    pub clb_vs_nov_wr: f32,
    pub avg_turns: f32,
    pub avg_lead_changes: f32,
    pub avg_spread: f32,
    pub avg_policy_entropy: f32,
    pub avg_sabotage: f32,
    pub avg_dead_ends: f32,
    pub avg_voids: f32,
    pub sd_rate: f32,
    pub draw_rate: f32,
    #[serde(default)]
    pub sd_or_draw_rate: Option<f32>,
    pub power_entropy: f32,
    pub goldilocks_score: f32,
    #[serde(default)]
    pub avg_sanctuary_self: f32,
    #[serde(default)]
    pub avg_sanctuary_perimeter: f32,
    #[serde(default)]
    pub avg_sanctuary_card: f32,
    #[serde(default)]
    pub avg_void_swaps: f32,
    #[serde(default)]
    pub avg_void_keeps: f32,
}

fn compute_goldilocks_score(
    p: usize,
    exp_clb: f32,
    clb_nov: f32,
    turns: f32,
    lead_changes: f32,
    sd_plus_draw: f32,
    ent: f32,
) -> f32 {
    let band_score = |v: f32, lo: f32, hi: f32, slack: f32| -> f32 {
        if v >= lo && v <= hi {
            1.0
        } else if v < lo {
            (1.0 - (lo - v) / slack).clamp(0.0, 1.0)
        } else {
            (1.0 - (v - hi) / slack).clamp(0.0, 1.0)
        }
    };
    let pf = (p.clamp(2, 6) - 2) as f32;
    let s_turns = band_score(turns, 28.0, 75.0, 35.0);
    let s_exp = band_score(
        exp_clb,
        1.20 + pf * 0.05,
        1.85 + pf * 0.25,
        0.70 + pf * 0.15,
    );
    let s_nov = band_score(
        clb_nov,
        1.30 + pf * 0.22,
        1.72 + pf * 0.52,
        0.50 + pf * 0.20,
    );
    let s_lead = band_score(lead_changes, 2.8, 7.5 + pf * 0.8, 2.8);
    let s_clean = (1.0 - (sd_plus_draw - 0.10).max(0.0) / 0.45).clamp(0.0, 1.0);
    let s_ent = ((ent - 0.58) / 0.12).clamp(0.0, 1.0);

    s_turns * 24.0 + s_exp * 18.0 + s_nov * 16.0 + s_lead * 16.0 + s_clean * 18.0 + s_ent * 8.0
}

struct LabConfig {
    stage: u8,
    id: String,
    label: String,
    category: String,
    target: i16,
    ruleset: RulesetSpec,
    player_counts: Vec<usize>,
}

fn parse_sanctuary_scope(s: &str) -> Result<SanctuaryScope> {
    match s {
        "self-or-perim" => Ok(SanctuaryScope::SelfOrPerimeter),
        "self-and-perim" => Ok(SanctuaryScope::SelfAndPerimeter),
        "card-only" => Ok(SanctuaryScope::CardOnly),
        "self-or-card" => Ok(SanctuaryScope::SelfOrCard),
        "self-and-card" => Ok(SanctuaryScope::SelfAndCard),
        other => bail!("Unknown v13 sanctuary_mode: {other}"),
    }
}

/// `v13` Balance Exploration Lab:
/// - `--stage 1`: 5 `SanctuaryScope`s × 3 active `DefenseSlot`s × 2 `BoardTopology` = 30 configs.
/// - `--stage 2`: Focused `v13` mechanics factorial (`HazardMove` × `GoalSwap` × `Charm` × `Stealth` × `BoardTopology`).
pub fn run_balance_lab(
    net: &FastNet,
    stage_filter: u8,
    games: usize,
    sanctuary_mode_str: &str,
    out_path: &std::path::Path,
) -> Result<()> {
    let nov = SeatAgent::az_tier(net, AlphaZeroTier::Novice);
    let mk_az = |sims: usize, dets: usize, temp: f32| SeatAgent::AlphaZero {
        net,
        cfg: MctsConfig::from_strategy(
            SearchStrategy::Puct {
                simulations: sims,
                determinizations: dets,
                c_puct: 1.4,
                fpu_reduction: 0.24,
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.0,
                temperature: temp,
                prune_policy_target: false,
            },
            false,
        ),
    };
    let (exp, clb_vs_exp, clb) = if stage_filter == 2 {
        (mk_az(32, 1, 0.05), mk_az(16, 1, 0.20), mk_az(24, 1, 0.20))
    } else {
        (mk_az(48, 2, 0.05), mk_az(24, 1, 0.20), mk_az(36, 1, 0.20))
    };

    let p_counts = vec![2usize, 4, 5];
    let mut configs: Vec<LabConfig> = Vec::new();

    if stage_filter == 1 {
        let scopes = [
            SanctuaryScope::SelfOrPerimeter,
            SanctuaryScope::SelfAndPerimeter,
            SanctuaryScope::CardOnly,
            SanctuaryScope::SelfOrCard,
            SanctuaryScope::SelfAndCard,
        ];
        for scope in scopes {
            for slot in ["know-how", "luck", "philosophy"] {
                let defense = match slot {
                    "know-how" => DefenseSlot::KnowHow {
                        sanctuary: scope,
                        luck: LuckMode::Draw3Keep3,
                        philosophy: PhilosophyMode::DiscardBlindTop,
                    },
                    "luck" => DefenseSlot::Luck {
                        sanctuary: scope,
                        philosophy: PhilosophyMode::DiscardDraw2Pick1,
                    },
                    _ => DefenseSlot::Philosophy {
                        sanctuary: scope,
                        luck: LuckMode::Draw2Keep3,
                    },
                };
                for board in [BoardTopology::Open, BoardTopology::Playmat18] {
                    let rs = RulesetSpec {
                        board,
                        defense,
                        ..RulesetSpec::canonical()
                    };
                    configs.push(LabConfig {
                        stage: 1,
                        id: format!(
                            "v13-sanc-{slot}-{}-{}",
                            scope.as_axis_str(),
                            board.as_axis_str()
                        ),
                        label: format!("{slot}:{} · {}", scope.as_axis_str(), board.as_axis_str()),
                        category: "V13SanctuaryLab".to_string(),
                        target: 18,
                        ruleset: rs,
                        player_counts: p_counts.clone(),
                    });
                }
            }
        }
    }

    if stage_filter == 2 {
        let scope = parse_sanctuary_scope(sanctuary_mode_str)?;
        for hm in [HazardMoveMode::Stop, HazardMoveMode::Ricochet] {
            for gs in [
                GoalSwapMode::BlindTop,
                GoalSwapMode::Draw2Pick1,
                GoalSwapMode::Draw1PickHand,
            ] {
                for ch in [
                    CharmMode::FlipOnly,
                    CharmMode::PeekAndSwap,
                    CharmMode::FlipAndPeek,
                ] {
                    for st in [
                        StealthMode::WhiteOnly,
                        StealthMode::SameCardOnly,
                        StealthMode::LocalTeleport,
                    ] {
                        for board in [BoardTopology::Open, BoardTopology::Playmat18] {
                            let rs = RulesetSpec {
                                board,
                                hazard_move: hm,
                                fresh_hex: FreshHexMode::OncePerTurn,
                                goal_swap: gs,
                                defense: DefenseSlot::KnowHow {
                                    sanctuary: scope,
                                    luck: LuckMode::Draw3Keep3,
                                    philosophy: PhilosophyMode::DiscardDraw2Pick1,
                                },
                                command: CommandMode::Hijack3,
                                stealth: st,
                                charm: ch,
                                chapters: ChaptersMode::Midlife50,
                                side_hustle: SideHustleMode::Off,
                                greed_reinvention: true,
                            };
                            configs.push(LabConfig {
                                stage: 2,
                                id: format!(
                                    "v13-ff-{}-{}-{}-{}-{}",
                                    hm.as_axis_str(),
                                    gs.as_axis_str(),
                                    ch.as_axis_str(),
                                    st.as_axis_str(),
                                    board.as_axis_str()
                                ),
                                label: format!(
                                    "{} · {} · {} · {} · {}",
                                    hm.as_axis_str(),
                                    gs.as_axis_str(),
                                    ch.as_axis_str(),
                                    st.as_axis_str(),
                                    board.as_axis_str()
                                ),
                                category: "V13Factorial".to_string(),
                                target: 18,
                                ruleset: rs,
                                player_counts: p_counts.clone(),
                            });
                        }
                    }
                }
            }
        }
    }

    let total_runs: usize = configs.iter().map(|c| c.player_counts.len()).sum();
    println!(
        "=== v13 Balance Exploration Lab (Stage {stage_filter}, {} configs / {total_runs} table runs, {games}g/match, sanc={sanctuary_mode_str}) ===",
        configs.len()
    );
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("create balance-lab output dir {}", parent.display()))?;
    }
    let mut rows = Vec::with_capacity(total_runs);

    for (idx, cfg) in configs.iter().enumerate() {
        for &p in &cfg.player_counts {
            let mut a_ec = vec![clb_vs_exp; p];
            a_ec[0] = exp;
            let r_ec = run_arena_match(
                &format!("v13-ec-{}-{p}p", cfg.id),
                &a_ec,
                cfg.target,
                &cfg.ruleset,
                None,
                games,
            )?;

            let mut a_cn = vec![nov; p];
            a_cn[0] = clb;
            let r_cn = run_arena_match(
                &format!("v13-cn-{}-{p}p", cfg.id),
                &a_cn,
                cfg.target,
                &cfg.ruleset,
                None,
                games,
            )?;

            let a_sym = vec![clb; p];
            let r_sym = run_arena_match(
                &format!("v13-sym-{}-{p}p", cfg.id),
                &a_sym,
                cfg.target,
                &cfg.ruleset,
                None,
                games,
            )?;

            let total_p: f32 = r_sym.power_usage_totals.iter().sum::<u64>() as f32;
            let active_p = r_sym
                .power_usage_totals
                .iter()
                .filter(|&&c| c > 0)
                .count()
                .max(2) as f32;
            let p_ent = if total_p > 0.0 {
                let h: f32 = r_sym
                    .power_usage_totals
                    .iter()
                    .filter(|&&c| c > 0)
                    .map(|&c| {
                        let pr = (c as f32) / total_p;
                        -pr * pr.ln()
                    })
                    .sum();
                h / active_p.ln()
            } else {
                0.0
            };

            let fair = 1.0 / (p as f32);
            let exp_lift = r_ec.win_rates[0] / fair;
            let clb_lift = r_cn.win_rates[0] / fair;
            let gs = compute_goldilocks_score(
                p,
                exp_lift,
                clb_lift,
                r_sym.avg_turns,
                r_sym.avg_lead_changes,
                r_sym.sd_or_draw_rate,
                r_sym.avg_policy_entropy,
            );
            rows.push(BalanceLabRow {
                stage: cfg.stage,
                id: cfg.id.clone(),
                label: cfg.label.clone(),
                category: cfg.category.clone(),
                target_points: cfg.target,
                player_count: p,
                board_type: cfg.ruleset.board.as_axis_str().to_string(),
                hazard_move: cfg.ruleset.hazard_move.as_axis_str().to_string(),
                goal_swap: cfg.ruleset.goal_swap.as_axis_str().to_string(),
                sanctuary_slot: cfg.ruleset.defense.slot_key().to_string(),
                sanctuary_mode: cfg.ruleset.defense.sanctuary_axis_str().to_string(),
                charm_mode: cfg.ruleset.charm.as_axis_str().to_string(),
                stealth_mode: cfg.ruleset.stealth.as_axis_str().to_string(),
                exp_vs_clb_lift: exp_lift,
                clb_vs_nov_lift: clb_lift,
                clb_vs_nov_wr: r_cn.win_rates[0],
                avg_turns: r_sym.avg_turns,
                avg_lead_changes: r_sym.avg_lead_changes,
                avg_spread: r_sym.avg_spread,
                avg_policy_entropy: r_sym.avg_policy_entropy,
                avg_sabotage: r_sym.avg_sabotage,
                avg_dead_ends: r_sym.avg_dead_ends,
                avg_voids: r_sym.avg_voids,
                sd_rate: r_sym.sd_rate,
                draw_rate: r_sym.draw_rate,
                sd_or_draw_rate: Some(r_sym.sd_or_draw_rate),
                power_entropy: p_ent,
                goldilocks_score: gs,
                avg_sanctuary_self: r_sym.avg_sanctuary_self,
                avg_sanctuary_perimeter: r_sym.avg_sanctuary_perimeter,
                avg_sanctuary_card: r_sym.avg_sanctuary_card,
                avg_void_swaps: r_sym.avg_void_swaps,
                avg_void_keeps: r_sym.avg_void_keeps,
            });
        }
        if (idx + 1) % 10 == 0 || idx + 1 == configs.len() {
            atomic_write_json(out_path, &rows, false)
                .with_context(|| format!("flush balance-lab json {}", out_path.display()))?;
        }
    }
    println!(
        "Saved v13 Balance Exploration Lab JSON -> {}",
        out_path.display()
    );
    Ok(())
}
