use super::sync_runner::run_arena_match;
use super::types::SeatAgent;
use anyhow::{Context, Result, anyhow};
use lablife_ai::encoder::{encode_actions, encode_state, get_candidate_actions};
use lablife_ai::fast_net::FastNet;
use lablife_ai::heuristic::{AiDifficulty, choose_ai_action};
use lablife_ai::mcts::{AlphaZeroTier, MctsConfig, SearchStrategy, run_mcts_with_session};
use lablife_core::hash_seed;
use lablife_rules::engine::{apply_action_mut, create_game};
use lablife_rules::types::{BoardModifyScope, GamePhase, Power, RulesetConfig, TurnOrderMode};
use lablife_store::io::atomic_write_json;
use serde::{Deserialize, Serialize};
use std::time::Instant;

/// Micro-profiles every component of MCTS (`get_candidate_actions`, `encode_state`,
/// `encode_actions`, `FastNet::evaluate_with_logits`, and full `run_mcts` at 64/256 sims)
/// on realistic mid-game 2P & 4P states so we can optimize throughput empirically before training!
pub fn run_perf_bench(net: &FastNet) -> Result<()> {
    println!("=== Labyrinth-AZ v4 Micro-Profiler & Throughput Benchmark ===");
    for n in [2usize, 4, 6] {
        let mut state = create_game(
            &format!("bench-{n}p"),
            n,
            7,
            RulesetConfig::canonical(),
            None,
        )
        .map_err(|e| anyhow!("create bench {n}P game: {e}"))?;
        let mut rng = 0xCAFE_BABEu32;
        // Advance ~35 actions into a rich mid-game PlayCard state
        for _ in 0..80 {
            if matches!(state.phase, GamePhase::GameOver { .. }) {
                break;
            }
            if matches!(state.phase, GamePhase::PlayCard { .. }) && state.board.len() >= 10 {
                break;
            }
            let act = choose_ai_action(&state, AiDifficulty::Medium, &mut rng);
            apply_action_mut(&mut state, act).map_err(|e| anyhow!("apply bench action: {e}"))?;
        }

        let iters = 100usize;
        let t0 = Instant::now();
        let mut cand = Vec::new();
        for _ in 0..iters {
            cand = get_candidate_actions(&state, &mut rng);
        }
        let cand_us = t0.elapsed().as_micros() as f64 / iters as f64;

        let t1 = Instant::now();
        let mut sf = [0.0f32; lablife_ai::encoder::STATE_DIM];
        for _ in 0..iters {
            sf = encode_state(&state);
        }
        let state_us = t1.elapsed().as_micros() as f64 / iters as f64;

        let t2 = Instant::now();
        let mut af = Vec::new();
        for _ in 0..iters {
            af = encode_actions(&state, &cand);
        }
        let act_us = t2.elapsed().as_micros() as f64 / iters as f64;

        let t2f = Instant::now();
        for _ in 0..iters {
            let _ = lablife_ai::encoder::encode_state_and_actions(&state, &cand);
        }
        let fused_us = t2f.elapsed().as_micros() as f64 / iters as f64;

        let t3 = Instant::now();
        for _ in 0..iters {
            let _ = net.evaluate_with_logits(&sf, &af, n);
        }
        let net_us = t3.elapsed().as_micros() as f64 / iters as f64;

        let batch_sf = [sf; 8];
        let batch_af = [af.as_slice(); 8];
        let t3b = Instant::now();
        for _ in 0..(iters / 4).max(1) {
            let _ = net.evaluate_batch(&batch_sf, &batch_af, n);
        }
        let batch8_us_per_leaf =
            t3b.elapsed().as_micros() as f64 / (((iters / 4).max(1) * 8) as f64);

        let t4 = Instant::now();
        let cfg = MctsConfig::from_strategy(
            SearchStrategy::Puct {
                simulations: 64,
                determinizations: 1,
                c_puct: 1.45,
                fpu_reduction: 0.24,
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.0,
                temperature: 0.0,
                prune_policy_target: false,
            },
            false,
        );
        let _ = run_mcts_with_session(&state, net, &cfg, &mut rng, None);
        let mcts64_ms = t4.elapsed().as_secs_f64() * 1000.0;

        println!(
            "  {n}P (board={}, K={:>2}) | cand {:>5.1}us | enc_st {:>5.1}us | enc_act {:>6.1}us | fused {:>6.1}us | FastNet 1x {:>6.1}us | Batch8 {:>6.1}us/leaf ({:.2}x) | 64-sim MCTS {:>5.1}ms",
            state.board.len(),
            cand.len(),
            cand_us,
            state_us,
            act_us,
            fused_us,
            net_us,
            batch8_us_per_leaf,
            net_us / batch8_us_per_leaf.max(1e-6),
            mcts64_ms
        );
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VariantFunRow {
    pub variant_id: String,
    pub label: String,
    pub player_count: usize,
    pub skill_gap_strong_vs_club: f32,
    pub skill_gap_club_vs_novice: f32,
    pub avg_turns: f32,
    pub avg_lead_changes: f32,
    pub avg_spread: f32,
    pub avg_policy_entropy: f32,
    pub avg_sabotage: f32,
    pub sd_rate: f32,
    pub power_entropy: f32,
}

/// Strategy & Fun Variant Comparison Harness: compares Canonical vs Mike's new game-design
/// variants across Skill Expressiveness, Comeback Tension, Decision Richness, and Pacing!
pub fn run_variant_fun_harness(
    net: &FastNet,
    games: usize,
    out_path: &std::path::Path,
) -> Result<()> {
    type VariantSpec<'a> = (&'a str, &'a str, i16, RulesetConfig, Option<Vec<Power>>);

    let nov = SeatAgent::az_tier(net, AlphaZeroTier::Novice);
    let clb = SeatAgent::az_tier(net, AlphaZeroTier::Club);
    let exp = SeatAgent::az_tier(net, AlphaZeroTier::Expert);

    let low_sab_subset: Vec<Power> = Power::ALL
        .iter()
        .copied()
        .filter(|p| {
            !matches!(
                p,
                Power::Charm | Power::Command | Power::KnowHow | Power::Deviance
            )
        })
        .collect();

    let variants: Vec<VariantSpec<'_>> = vec![
        (
            "canonical",
            "Canonical Flat-7",
            7,
            RulesetConfig::canonical(),
            None,
        ),
        (
            "choice-turn-order",
            "Choice Per Turn (Move/Play)",
            7,
            {
                let mut r = RulesetConfig::canonical();
                r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
                r
            },
            None,
        ),
        (
            "play-then-move",
            "Play First, Then Move",
            7,
            {
                let mut r = RulesetConfig::canonical();
                r.turn_order_mode = TurnOrderMode::PlayThenMove;
                r
            },
            None,
        ),
        (
            "adjacent-modify",
            "Adjacent-Only Board Modify",
            7,
            {
                let mut r = RulesetConfig::canonical();
                r.board_modify_scope = BoardModifyScope::AdjacentToAnyPlayer;
                r
            },
            None,
        ),
        (
            "avatar-abilities",
            "Avatar 1-Power + 1-Time Ability",
            7,
            {
                let mut r = RulesetConfig::canonical();
                r.avatar_single_power_goal = true;
                r.avatar_ability_charges = 1;
                r
            },
            None,
        ),
        (
            "sabotage-cooldown",
            "Sabotage Cooldown (1 Round)",
            7,
            {
                let mut r = RulesetConfig::canonical();
                r.sabotage_cooldown_turns = 1;
                r
            },
            None,
        ),
        (
            "low-sabotage-12p",
            "Low-Sabotage 12-Power Deck",
            7,
            RulesetConfig::canonical(),
            Some(low_sab_subset),
        ),
        (
            "infinite-playmat",
            "Infinite Play Mat (37 Hex)",
            7,
            RulesetConfig::infinite_playmat(),
            None,
        ),
        (
            "scoring-3-0-void-1",
            "High-Reward (+3/0, Void -1, T=9)",
            9,
            {
                let mut r = RulesetConfig::canonical();
                r.match_points = 3;
                r.mismatch_points = 0;
                r.void_points = -1;
                r
            },
            None,
        ),
    ];

    let mut rows = Vec::new();
    println!("=== Strategy & Fun Variant Harness ({games}g/cell) ===");
    for (vid, label, target, rs, sub) in &variants {
        for &p in &[2usize, 4usize] {
            let mut a_exp_vs_clb = vec![clb; p];
            a_exp_vs_clb[0] = exp;
            let r_ec = run_arena_match(
                &format!("vf-ec-{vid}-{p}p"),
                &a_exp_vs_clb,
                *target,
                rs,
                sub.as_deref(),
                games,
            )?;

            let mut a_clb_vs_nov = vec![nov; p];
            a_clb_vs_nov[0] = clb;
            let r_cn = run_arena_match(
                &format!("vf-cn-{vid}-{p}p"),
                &a_clb_vs_nov,
                *target,
                rs,
                sub.as_deref(),
                games,
            )?;

            let a_sym = vec![exp; p];
            let r_sym = run_arena_match(
                &format!("vf-sym-{vid}-{p}p"),
                &a_sym,
                *target,
                rs,
                sub.as_deref(),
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
            let row = VariantFunRow {
                variant_id: (*vid).to_string(),
                label: (*label).to_string(),
                player_count: p,
                skill_gap_strong_vs_club: r_ec.win_rates[0] / fair,
                skill_gap_club_vs_novice: r_cn.win_rates[0] / fair,
                avg_turns: r_sym.avg_turns,
                avg_lead_changes: r_sym.avg_lead_changes,
                avg_spread: r_sym.avg_spread,
                avg_policy_entropy: r_sym.avg_policy_entropy,
                avg_sabotage: r_sym.avg_sabotage,
                sd_rate: r_sym.sd_rate,
                power_entropy: p_ent,
            };
            println!(
                "  {:<20} {p}P | Exp/Clb {:>4.2}x | Clb/Nov {:>4.2}x | Turns {:>4.1} | LeadChg {:>3.1} | Ent {:>4.2} | PwrDiv {:>4.2} | Sab {:>4.1}",
                vid,
                row.skill_gap_strong_vs_club,
                row.skill_gap_club_vs_novice,
                row.avg_turns,
                row.avg_lead_changes,
                row.avg_policy_entropy,
                row.power_entropy,
                row.avg_sabotage,
            );
            rows.push(row);
        }
    }

    atomic_write_json(out_path, &rows, true)
        .with_context(|| format!("write variants json {}", out_path.display()))?;
    println!(
        "Saved Strategy & Fun variant report -> {}",
        out_path.display()
    );
    Ok(())
}

/// Measures raw network policy sharpness (normalized entropy, max prior prob) and mid-game value
/// calibration (`|V - 0.5|`) in `< 50ms` so training logs catch policy stagnation or value overfitting immediately!
pub fn measure_network_health(net: &FastNet) -> Result<(f32, f32, f32)> {
    let canon = RulesetConfig::canonical();
    let mut ent_sum = 0.0f32;
    let mut maxp_sum = 0.0f32;
    let mut v_std_sum = 0.0f32;
    let mut cnt = 0usize;
    for g in 0..32usize {
        let mut st = create_game(&format!("diag-ent-{g}"), 2, 7, canon.clone(), None)
            .map_err(|e| anyhow!("create diag game {g}: {e}"))?;
        let mut rng = hash_seed(&format!("diag-r-{g}"));
        for _ in 0..160 {
            if matches!(st.phase, GamePhase::GameOver { .. }) {
                break;
            }
            if st.turn >= 6 {
                let cand = get_candidate_actions(&st, &mut rng);
                if cand.len() >= 4 {
                    let sf = encode_state(&st);
                    let af = encode_actions(&st, &cand);
                    let (ev, _, priors) = net.evaluate_with_logits(&sf, &af, 2);
                    let h: f32 = priors
                        .iter()
                        .filter(|&&p| p > 1e-6)
                        .map(|&p| -p * p.ln())
                        .sum();
                    let norm_h = h / (priors.len() as f32).ln();
                    let mp = priors.iter().copied().fold(0.0f32, f32::max);
                    ent_sum += norm_h;
                    maxp_sum += mp;
                    v_std_sum += (ev[0] - 0.5).abs();
                    cnt += 1;
                    break;
                }
            }
            let a = choose_ai_action(&st, AiDifficulty::Medium, &mut rng);
            apply_action_mut(&mut st, a).map_err(|e| anyhow!("apply diag action: {e}"))?;
        }
    }
    let d = cnt.max(1) as f32;
    Ok((ent_sum / d, maxp_sum / d, v_std_sum / d))
}

/// Fast A/B search & network diagnostic: isolates raw policy quality, Gumbel vs FPU-PUCT
/// search scaling (`64x2` and `240x2`), and head-to-head checkpoint progression!
pub fn run_search_diagnostics(checkpoints: &[(String, FastNet)], games: usize) -> Result<()> {
    let canon = RulesetConfig::canonical();
    let hard = SeatAgent::Heuristic(AiDifficulty::Hard);
    let med = SeatAgent::Heuristic(AiDifficulty::Medium);

    println!("=== Search & Network Diagnostic ({games}g/match) ===");
    for (name, net) in checkpoints {
        let (norm_ent, max_p, v_spread) = measure_network_health(net)?;
        println!(
            "\n--- Checkpoint: {name} (Raw Policy NormEnt={norm_ent:.3}, MaxP={max_p:.3}, |V-0.5|={v_spread:.3}) ---"
        );

        let mk_cfg = |sims: usize, dets: usize, use_gumbel: bool, top_k: usize| {
            let strategy = if sims == 0 {
                SearchStrategy::Direct { temperature: 0.0 }
            } else if use_gumbel {
                SearchStrategy::Gumbel {
                    simulations: sims,
                    determinizations: dets,
                    top_k,
                    c_puct: 1.4,
                    fpu_reduction: 0.24,
                    temperature: 0.0,
                    gumbel_noise: false,
                    fast_argmax_clinch: false,
                }
            } else {
                SearchStrategy::Puct {
                    simulations: sims,
                    determinizations: dets,
                    c_puct: 1.4,
                    fpu_reduction: 0.24,
                    dirichlet_alpha: 0.35,
                    dirichlet_eps: 0.0,
                    temperature: 0.0,
                    prune_policy_target: false,
                }
            };
            MctsConfig::from_strategy(strategy, false)
        };

        let modes: [(&str, MctsConfig); 5] = [
            ("Policy-Only (0)", mk_cfg(0, 1, false, 16)),
            ("Gumbel-16 @ 64x2", mk_cfg(64, 2, true, 16)),
            ("FPU-PUCT  @ 64x2", mk_cfg(64, 2, false, 16)),
            ("Gumbel-16 @ 240x2", mk_cfg(240, 2, true, 16)),
            ("FPU-PUCT  @ 240x2", mk_cfg(240, 2, false, 16)),
        ];

        for (mlabel, cfg) in &modes {
            let az = SeatAgent::AlphaZero { net, cfg: *cfg };
            let r2h = run_arena_match(
                &format!("dg-{name}-{mlabel}-2h"),
                &[az, hard],
                7,
                &canon,
                None,
                games,
            )?;
            let r4h = run_arena_match(
                &format!("dg-{name}-{mlabel}-4h"),
                &[az, hard, hard, hard],
                7,
                &canon,
                None,
                games,
            )?;
            let r2m = run_arena_match(
                &format!("dg-{name}-{mlabel}-2m"),
                &[az, med],
                7,
                &canon,
                None,
                games,
            )?;
            println!(
                "  {:<18} | 2P vs Med {:>5.1}% | 2P vs Hard {:>5.1}% | 4P vs 3xHard {:>5.1}% (fair 25%)",
                mlabel,
                r2m.win_rates[0] * 100.0,
                r2h.win_rates[0] * 100.0,
                r4h.win_rates[0] * 100.0,
            );
        }

        // Direct head-to-head: FPU-PUCT vs Gumbel-16 on same checkpoint @ 64x2
        let puct = SeatAgent::AlphaZero {
            net,
            cfg: mk_cfg(64, 2, false, 16),
        };
        let gumb = SeatAgent::AlphaZero {
            net,
            cfg: mk_cfg(64, 2, true, 16),
        };
        let h2h = run_arena_match(
            &format!("dg-{name}-puct-vs-gumb"),
            &[puct, gumb],
            7,
            &canon,
            None,
            games,
        )?;
        println!(
            "  H2H 64x2: FPU-PUCT vs Gumbel-16 = {:>5.1}% vs {:>5.1}%",
            h2h.win_rates[0] * 100.0,
            h2h.win_rates[1] * 100.0,
        );
    }

    if checkpoints.len() >= 2 {
        let (n0, net0) = &checkpoints[0];
        let (n1, net1) = &checkpoints[checkpoints.len() - 1];
        let cfg = MctsConfig::from_strategy(
            SearchStrategy::Puct {
                simulations: 64,
                determinizations: 2,
                c_puct: 1.4,
                fpu_reduction: 0.24,
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.0,
                temperature: 0.0,
                prune_policy_target: false,
            },
            false,
        );
        let a0 = SeatAgent::AlphaZero { net: net0, cfg };
        let a1 = SeatAgent::AlphaZero { net: net1, cfg };
        let r = run_arena_match("dg-ckpt-h2h", &[a1, a0], 7, &canon, None, games)?;
        println!(
            "\n=== Checkpoint H2H (FPU-PUCT 64x2): {n1} vs {n0} = {:>5.1}% vs {:>5.1}% ===",
            r.win_rates[0] * 100.0,
            r.win_rates[1] * 100.0,
        );
    }
    Ok(())
}
