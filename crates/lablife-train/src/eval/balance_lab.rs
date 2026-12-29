use super::sync_runner::run_arena_match;
use super::types::SeatAgent;
use anyhow::{Context, Result, bail};
use lablife_ai::fast_net::FastNet;
use lablife_ai::mcts::{AlphaZeroTier, MctsConfig};
use lablife_lab::atomic_io::atomic_write_json;
use lablife_rules::types::{
    BoardModifyScope, CommandMode, DevianceMode, HazardMoveMode, KnowHowMode, LuckMode,
    PlaymatRimMode, RulesetConfig, SanctuaryMode, TurnOrderMode, VoidBehavior,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BalanceLabRow {
    pub stage: u8,
    pub id: String,
    pub label: String,
    pub category: String,
    pub target_points: i16,
    pub player_count: usize,
    // Structured axis labels for exact ANOVA / Decision-Tree / Interactive Explorer UI
    #[serde(default)]
    pub board_type: String,
    #[serde(default)]
    pub turn_order: String,
    #[serde(default)]
    pub board_scope: String,
    #[serde(default)]
    pub hazards: String,
    #[serde(default)]
    pub void_rule: String,
    #[serde(default)]
    pub hazard_move: String,
    #[serde(default)]
    pub power_pkg: String,
    #[serde(default)]
    pub sanctuary_mode: String,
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

struct LabAxes {
    board_type: String,
    turn_order: String,
    board_scope: String,
    hazards: String,
    void_rule: String,
    hazard_move: String,
    power_pkg: String,
    sanctuary_mode: String,
}

struct LabConfig {
    stage: u8,
    id: String,
    label: String,
    category: String,
    target: i16,
    ruleset: RulesetConfig,
    player_counts: Vec<usize>,
    axes: LabAxes,
}

fn parse_sanctuary_mode(s: &str) -> Result<SanctuaryMode> {
    match s {
        "self-or-perimeter" => Ok(SanctuaryMode::SelfOrPerimeter),
        "self-and-perimeter" => Ok(SanctuaryMode::SelfAndPerimeter),
        "perimeter-and-inhabitants" => Ok(SanctuaryMode::PerimeterAndInhabitants),
        "self-only" => Ok(SanctuaryMode::SelfOnly),
        "perimeter-only" => Ok(SanctuaryMode::PerimeterOnly),
        other => bail!("Unknown sanctuary_mode: {other}"),
    }
}

/// Balance Exploration Lab:
/// - `--stage 1`: Complete 5-Variant Sanctuary Lab (5 Sanctuary modes × 2 slots × 2 turn orders × 2 boards = 40 configs × {2P, 4P, 6P})
/// - `--stage 2`: TRUE 100% Full-Factorial Matrix (2 `TurnOrder` × 2 Scope × 4 Hazards × 2 Void × 2 `HazardMove` × 3 `PowerPkg` × 2 Boards = 384 configs × {2P, 4P, 6P})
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
        cfg: MctsConfig {
            simulations: sims,
            determinizations: dets,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.0,
            temperature: temp,
            use_gumbel: false,
            gumbel_top_k: 16,
            gumbel_noise: false,
            prune_policy_target: false,
            record_features: false,
            fast_argmax_clinch: false,
        },
    };
    // Stage 1 (40 configs) uses high-budget MCTS; Stage 2 (384 full-factorial configs) uses crisp
    // calibrated MCTS so all 1,152 table runs complete cleanly in ~100 min with massive cross-cell power!
    let (exp, clb_vs_exp, clb) = if stage_filter == 2 {
        (mk_az(32, 1, 0.05), mk_az(16, 1, 0.20), mk_az(24, 1, 0.20))
    } else {
        (mk_az(48, 2, 0.05), mk_az(24, 1, 0.20), mk_az(36, 1, 0.20))
    };

    let p_counts = vec![2usize, 4, 6];
    let mut configs: Vec<LabConfig> = Vec::new();

    if stage_filter == 1 {
        let sanc_variants: &[(&str, &str, SanctuaryMode)] = &[
            (
                "self-and-perim",
                "Self + Perimeter",
                SanctuaryMode::SelfAndPerimeter,
            ),
            (
                "perim-inhab",
                "7-Card Perimeter + Inhabitants",
                SanctuaryMode::PerimeterAndInhabitants,
            ),
            ("self-only", "Self Only", SanctuaryMode::SelfOnly),
            ("perim-only", "Perimeter Only", SanctuaryMode::PerimeterOnly),
            (
                "self-or-perim",
                "Self OR Perimeter (Choice)",
                SanctuaryMode::SelfOrPerimeter,
            ),
        ];
        for &(sid, slbl, smode) in sanc_variants {
            for &(slot_id, slot_lbl, is_kh) in &[
                ("kh", "Sanctuary→Know-How", true),
                ("dev", "Sanctuary→Deviance (+KH Draw1/Keep3)", false),
            ] {
                for &(to_id, to_lbl, is_choice, tgt) in &[
                    ("mp", "Move-First", false, 9i16),
                    ("ch", "Choice-Per-Turn", true, 13i16),
                ] {
                    for &(bd_id, bd_lbl, is_pm) in &[
                        ("open", "Standard Play", false),
                        ("pm9", "Play Mat (9L)", true),
                    ] {
                        let mut r = RulesetConfig::canonical();
                        r.match_points = 3;
                        r.mismatch_points = -1;
                        r.dead_end_penalty = -1;
                        r.void_points = -1;
                        r.board_modify_scope = BoardModifyScope::AdjacentToAnyPlayer;
                        if is_choice {
                            r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
                        }
                        if is_kh {
                            r.know_how_mode = KnowHowMode::Sanctuary;
                        } else {
                            r.deviance_mode = DevianceMode::Sanctuary;
                            r.know_how_mode = KnowHowMode::RemoveAndDraw;
                        }
                        r.sanctuary_mode = smode;
                        r.luck_mode = LuckMode::Draw2Keep3;
                        r.command_mode = CommandMode::PositionalOnly;
                        r.command_steps = 3;
                        if is_pm {
                            r.infinite_playmat = true;
                            r.playmat_rim_mode = PlaymatRimMode::Half9Loops;
                            r.board_radius_limit =
                                Some(lablife_rules::hex::INFINITE_PLAYMAT_RADIUS);
                        }
                        configs.push(LabConfig {
                            stage: 1,
                            id: format!("sanc-{sid}-{slot_id}-{to_id}-{bd_id}"),
                            label: format!("{slbl} · {slot_lbl} · {to_lbl} · {bd_lbl}"),
                            category: "SanctuaryLab".to_string(),
                            target: tgt,
                            ruleset: r,
                            player_counts: p_counts.clone(),
                            axes: LabAxes {
                                board_type: bd_id.to_string(),
                                turn_order: to_id.to_string(),
                                board_scope: "adj".to_string(),
                                hazards: "all-3".to_string(),
                                void_rule: "auto-replace".to_string(),
                                hazard_move: "stop".to_string(),
                                power_pkg: if is_kh { "rework-kh" } else { "rework-dev" }
                                    .to_string(),
                                sanctuary_mode: sid.to_string(),
                            },
                        });
                    }
                }
            }
        }
    }

    if stage_filter == 2 {
        let smode = parse_sanctuary_mode(sanctuary_mode_str)?;
        // TRUE 100% FULL FACTORIAL: 2 × 2 × 4 × 2 × 2 × 3 × 2 = 384 exact configs!
        for &(to_id, to_lbl, is_choice) in &[
            ("move-first", "Move-First", false),
            ("choice", "Choice-Per-Turn", true),
        ] {
            for &(sc_id, sc_lbl, is_adj) in &[
                ("any-board", "Any Board", false),
                ("adjacent", "Adjacent Only", true),
            ] {
                for &(hz_id, hz_lbl, mis, de, vp) in &[
                    ("mismatch-only", "Mismatch -1 Only", -1i16, 0i16, 0i16),
                    ("physical-only", "Physical Only (0/-1/-1)", 0, -1, -1),
                    ("canonical", "Canonical (-1/-1/0)", -1, -1, 0),
                    ("all-three", "All Three -1 (-1/-1/-1)", -1, -1, -1),
                ] {
                    let tgt = if is_choice {
                        13i16
                    } else if de < 0 {
                        9i16
                    } else {
                        11i16
                    };
                    for &(vd_id, vd_lbl, vb) in &[
                        (
                            "auto-replace",
                            "Auto-Replace Goal",
                            VoidBehavior::ReplaceGoal,
                        ),
                        (
                            "optional-swap",
                            "Voluntary Void Swap",
                            VoidBehavior::OptionalSwap,
                        ),
                    ] {
                        for &(hm_id, hm_lbl, hm) in &[
                            ("stop", "Stop on Hazard", HazardMoveMode::StopOnHazard),
                            ("ricochet", "Ricochet Bounce", HazardMoveMode::Ricochet),
                        ] {
                            for &(pw_id, pw_lbl) in &[
                                ("canonical", "Canonical 16 Powers"),
                                (
                                    "rework-kh",
                                    "Rework A (Sanctuary→KH + Luck D2K3 + Cmd Pos3)",
                                ),
                                (
                                    "rework-dev",
                                    "Rework B (Sanctuary→Dev + KH Draw1/Keep3 + Luck D2K3 + Cmd Pos3)",
                                ),
                            ] {
                                for &(bd_id, bd_lbl, is_pm) in &[
                                    ("open", "Standard Play", false),
                                    ("playmat", "Play Mat (9L)", true),
                                ] {
                                    let mut r = RulesetConfig::canonical();
                                    r.match_points = 3;
                                    r.mismatch_points = mis;
                                    r.dead_end_penalty = de;
                                    r.void_points = vp;
                                    if is_choice {
                                        r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
                                    }
                                    if is_adj {
                                        r.board_modify_scope =
                                            BoardModifyScope::AdjacentToAnyPlayer;
                                    }
                                    r.void_behavior = vb;
                                    r.hazard_move_mode = hm;
                                    match pw_id {
                                        "rework-kh" => {
                                            r.know_how_mode = KnowHowMode::Sanctuary;
                                            r.sanctuary_mode = smode;
                                            r.luck_mode = LuckMode::Draw2Keep3;
                                            r.command_mode = CommandMode::PositionalOnly;
                                            r.command_steps = 3;
                                        }
                                        "rework-dev" => {
                                            r.deviance_mode = DevianceMode::Sanctuary;
                                            r.know_how_mode = KnowHowMode::RemoveAndDraw;
                                            r.sanctuary_mode = smode;
                                            r.luck_mode = LuckMode::Draw2Keep3;
                                            r.command_mode = CommandMode::PositionalOnly;
                                            r.command_steps = 3;
                                        }
                                        _ => {}
                                    }
                                    if is_pm {
                                        r.infinite_playmat = true;
                                        r.playmat_rim_mode = PlaymatRimMode::Half9Loops;
                                        r.board_radius_limit =
                                            Some(lablife_rules::hex::INFINITE_PLAYMAT_RADIUS);
                                    }
                                    configs.push(LabConfig {
                                        stage: 2,
                                        id: format!(
                                            "ff-{to_id}-{sc_id}-{hz_id}-{vd_id}-{hm_id}-{pw_id}-{bd_id}"
                                        ),
                                        label: format!(
                                            "{to_lbl} · {sc_lbl} · {hz_lbl} · {vd_lbl} · {hm_lbl} · {pw_lbl} · {bd_lbl}"
                                        ),
                                        category: "FullFactorial".to_string(),
                                        target: tgt,
                                        ruleset: r,
                                        player_counts: p_counts.clone(),
                                        axes: LabAxes {
                                            board_type: bd_id.to_string(),
                                            turn_order: to_id.to_string(),
                                            board_scope: sc_id.to_string(),
                                            hazards: hz_id.to_string(),
                                            void_rule: vd_id.to_string(),
                                            hazard_move: hm_id.to_string(),
                                            power_pkg: pw_id.to_string(),
                                            sanctuary_mode: sanctuary_mode_str.to_string(),
                                        },
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let total_runs: usize = configs.iter().map(|c| c.player_counts.len()).sum();
    println!(
        "=== v6 Balance Exploration Lab (Stage {stage_filter}, {} configs / {total_runs} table runs, {games}g/match, sanc={sanctuary_mode_str}) ===",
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
                &format!("v6-ec-{}-{p}p", cfg.id),
                &a_ec,
                cfg.target,
                &cfg.ruleset,
                None,
                games,
            )?;

            let mut a_cn = vec![nov; p];
            a_cn[0] = clb;
            let r_cn = run_arena_match(
                &format!("v6-cn-{}-{p}p", cfg.id),
                &a_cn,
                cfg.target,
                &cfg.ruleset,
                None,
                games,
            )?;

            let a_sym = vec![clb; p];
            let r_sym = run_arena_match(
                &format!("v6-sym-{}-{p}p", cfg.id),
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
            let mut extra = String::new();
            if r_sym.avg_sanctuary_self + r_sym.avg_sanctuary_perimeter > 0.0 {
                use std::fmt::Write as _;
                let _ = write!(
                    extra,
                    " | Sanc S:{:.1}/P:{:.1}",
                    r_sym.avg_sanctuary_self, r_sym.avg_sanctuary_perimeter
                );
            }
            if r_sym.avg_void_swaps + r_sym.avg_void_keeps > 0.0 {
                use std::fmt::Write as _;
                let _ = write!(
                    extra,
                    " | Void Sw:{:.1}/Kp:{:.1}",
                    r_sym.avg_void_swaps, r_sym.avg_void_keeps
                );
            }
            println!(
                "  [{:>3}/{}] {:<42} {p}P | Sc {:>4.1} | E/C {:>4.2}x | C/N {:>3.0}% | {:>4.1}t | LC {:>3.1} | SD {:>3.0}% | Ent {:>4.2}{}",
                idx + 1,
                configs.len(),
                &cfg.id[..cfg.id.len().min(42)],
                gs,
                exp_lift,
                r_cn.win_rates[0] * 100.0,
                r_sym.avg_turns,
                r_sym.avg_lead_changes,
                r_sym.sd_rate * 100.0,
                r_sym.avg_policy_entropy,
                extra,
            );
            rows.push(BalanceLabRow {
                stage: cfg.stage,
                id: cfg.id.clone(),
                label: cfg.label.clone(),
                category: cfg.category.clone(),
                target_points: cfg.target,
                player_count: p,
                board_type: cfg.axes.board_type.clone(),
                turn_order: cfg.axes.turn_order.clone(),
                board_scope: cfg.axes.board_scope.clone(),
                hazards: cfg.axes.hazards.clone(),
                void_rule: cfg.axes.void_rule.clone(),
                hazard_move: cfg.axes.hazard_move.clone(),
                power_pkg: cfg.axes.power_pkg.clone(),
                sanctuary_mode: cfg.axes.sanctuary_mode.clone(),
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
                avg_void_swaps: r_sym.avg_void_swaps,
                avg_void_keeps: r_sym.avg_void_keeps,
            });
        }
        if (idx + 1) % 16 == 0 || idx + 1 == configs.len() {
            atomic_write_json(out_path, &rows, false)
                .with_context(|| format!("flush balance-lab json {}", out_path.display()))?;
        }
    }
    println!(
        "Saved Balance Exploration Lab JSON -> {}",
        out_path.display()
    );
    Ok(())
}
