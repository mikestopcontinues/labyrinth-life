use super::GpuEvalServer;
use crate::bayes_worker::dup_deal_len_for_players;
use crate::eval::{ArenaMatchAccumulator, AsyncSeatAgent, play_single_arena_game_async_ex};
use crate::rules_lab::{
    RulesLabAxes, az_mcts_cfg, az_mcts_cfg_skill_clinch, try_build_ruleset_from_axes,
};
use lablife_ai::fast_net::FastNet;
use lablife_core::DeckGenerationConfig;
use lablife_lab::surrogate::{NUM_METRICS, score_cell_ai};
use lablife_rules::types::{RulesetConfig, default_canonical_deck};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

#[test]
#[ignore = "Phase B empirical Tier-2 calibration on v10.laz across 24 diverse configs"]
#[allow(clippy::items_after_statements)]
fn calibrate_phase_b_tier2_multipliers() {
    fn spearman_rho(xs: &[f64], ys: &[f64]) -> f64 {
        let n = xs.len();
        if n < 3 {
            return 1.0;
        }
        let ranks = |v: &[f64]| -> Vec<f64> {
            let mut idx: Vec<usize> = (0..n).collect();
            idx.sort_by(|&a, &b| v[a].total_cmp(&v[b]));
            let mut r = vec![0.0; n];
            let mut i = 0;
            while i < n {
                let mut j = i;
                while j + 1 < n && (v[idx[j + 1]] - v[idx[i]]).abs() < 1e-12 {
                    j += 1;
                }
                let avg_r = 0.5 * ((i + j) as f64);
                for &k in &idx[i..=j] {
                    r[k] = avg_r;
                }
                i = j + 1;
            }
            r
        };
        let rx = ranks(xs);
        let ry = ranks(ys);
        let mx: f64 = rx.iter().sum::<f64>() / (n as f64);
        let my: f64 = ry.iter().sum::<f64>() / (n as f64);
        let mut cov = 0.0;
        let mut vx = 0.0;
        let mut vy = 0.0;
        for i in 0..n {
            let dx = rx[i] - mx;
            let dy = ry[i] - my;
            cov += dx * dy;
            vx += dx * dx;
            vy += dy * dy;
        }
        if vx <= 1e-12 || vy <= 1e-12 {
            1.0
        } else {
            cov / (vx * vy).sqrt()
        }
    }

    #[derive(Clone)]
    struct CalCfg {
        label: &'static str,
        players: usize,
        target: i16,
        ruleset: RulesetConfig,
    }

    let specs: Vec<(&'static str, usize, i16, RulesLabAxes)> = vec![
        (
            "open-ch-5s-opt-fh1-hj3-4p",
            4,
            24,
            RulesLabAxes {
                board: "open".into(),
                turn_order: "choice".into(),
                hazards: "physical-only".into(),
                void_rule: "optional-swap".into(),
                hazard_move: "ricochet-walls-stop-void".into(),
                luck: "draw3-keep3".into(),
                sanctuary_slot: "none".into(),
                sanctuary_mode: "none".into(),
                command: "hijack3".into(),
                know_how_override: "remove-only".into(),
                deck_exhaustion: "no-reshuffle-sd".into(),
                move_steps: "5".into(),
                power_use: "optional".into(),
                fresh_hex: "once-per-turn".into(),
                goal_swap: "crossroads3".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "open-ptm-5s-opt-fh1-c3-4p",
            4,
            24,
            RulesLabAxes {
                board: "open".into(),
                turn_order: "play-then-move".into(),
                hazards: "physical-only".into(),
                void_rule: "optional-swap".into(),
                hazard_move: "stop".into(),
                luck: "top-deck-power".into(),
                sanctuary_slot: "none".into(),
                sanctuary_mode: "none".into(),
                command: "canon3".into(),
                know_how_override: "remove-and-draw".into(),
                deck_exhaustion: "reshuffle".into(),
                move_steps: "5".into(),
                power_use: "optional".into(),
                fresh_hex: "once-per-turn".into(),
                goal_swap: "crossroads3".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "open-ch-5s-opt-fh1-hj3-3p",
            3,
            28,
            RulesLabAxes {
                board: "open".into(),
                turn_order: "choice".into(),
                hazards: "physical-only".into(),
                void_rule: "optional-swap".into(),
                hazard_move: "ricochet".into(),
                luck: "draw3-keep3".into(),
                sanctuary_slot: "none".into(),
                sanctuary_mode: "none".into(),
                command: "hijack3".into(),
                know_how_override: "remove-only".into(),
                deck_exhaustion: "reshuffle".into(),
                move_steps: "5".into(),
                power_use: "optional".into(),
                fresh_hex: "once-per-turn".into(),
                goal_swap: "crossroads3".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "open-ptm-5s-opt-fhex-hj3-2p",
            2,
            34,
            RulesLabAxes {
                board: "open".into(),
                turn_order: "play-then-move".into(),
                hazards: "physical-only".into(),
                void_rule: "optional-swap".into(),
                hazard_move: "stop".into(),
                luck: "top-deck-power".into(),
                sanctuary_slot: "none".into(),
                sanctuary_mode: "none".into(),
                command: "hijack3".into(),
                know_how_override: "remove-only".into(),
                deck_exhaustion: "no-reshuffle-sd".into(),
                move_steps: "5".into(),
                power_use: "optional".into(),
                fresh_hex: "exclude-turn-start".into(),
                goal_swap: "draw2-pick1".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "open-ch-5s-mand-fhoff-c3-4p",
            4,
            18,
            RulesLabAxes {
                board: "open".into(),
                turn_order: "choice".into(),
                hazards: "physical-only".into(),
                void_rule: "optional-swap".into(),
                hazard_move: "ricochet".into(),
                luck: "draw2-keep3".into(),
                sanctuary_slot: "none".into(),
                sanctuary_mode: "none".into(),
                command: "canon3".into(),
                know_how_override: "remove-only".into(),
                deck_exhaustion: "reshuffle".into(),
                move_steps: "5".into(),
                power_use: "mandatory".into(),
                fresh_hex: "off".into(),
                goal_swap: "blind-top".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "open-ptm-5s-mand-fh1-khso-4p",
            4,
            24,
            RulesLabAxes {
                board: "open".into(),
                turn_order: "play-then-move".into(),
                hazards: "physical-only".into(),
                void_rule: "optional-swap".into(),
                hazard_move: "ricochet-walls-stop-void".into(),
                luck: "draw2-keep3".into(),
                sanctuary_slot: "know-how".into(),
                sanctuary_mode: "self-only".into(),
                command: "pos3".into(),
                know_how_override: String::new(),
                deck_exhaustion: "reshuffle".into(),
                move_steps: "5".into(),
                power_use: "mandatory".into(),
                fresh_hex: "once-per-turn".into(),
                goal_swap: "draw2-pick1".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "open-ch-5s-opt-fh1-all3-4p",
            4,
            20,
            RulesLabAxes {
                board: "open".into(),
                turn_order: "choice".into(),
                hazards: "all-three".into(),
                void_rule: "optional-swap".into(),
                hazard_move: "stop".into(),
                luck: "draw3-keep3".into(),
                sanctuary_slot: "none".into(),
                sanctuary_mode: "none".into(),
                command: "hijack3".into(),
                know_how_override: "remove-only".into(),
                deck_exhaustion: "reshuffle".into(),
                move_steps: "5".into(),
                power_use: "optional".into(),
                fresh_hex: "once-per-turn".into(),
                goal_swap: "crossroads3".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "open-ch-5s-opt-fh1-devsp-4p",
            4,
            24,
            RulesLabAxes {
                board: "open".into(),
                turn_order: "choice".into(),
                hazards: "physical-only".into(),
                void_rule: "auto-replace".into(),
                hazard_move: "stop".into(),
                luck: "replace-hand".into(),
                sanctuary_slot: "deviance".into(),
                sanctuary_mode: "self-and-perim".into(),
                command: "pos5".into(),
                know_how_override: "remove-and-draw".into(),
                deck_exhaustion: "no-reshuffle-sd".into(),
                move_steps: "5".into(),
                power_use: "optional".into(),
                fresh_hex: "once-per-turn".into(),
                goal_swap: "blind-top".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "open-mf-5s-mand-fhoff-c5-4p",
            4,
            14,
            RulesLabAxes {
                board: "open".into(),
                turn_order: "move-first".into(),
                hazards: "all-three".into(),
                void_rule: "auto-replace".into(),
                hazard_move: "stop".into(),
                luck: "replace-hand".into(),
                sanctuary_slot: "none".into(),
                sanctuary_mode: "none".into(),
                command: "canon5".into(),
                know_how_override: "remove-only".into(),
                deck_exhaustion: "reshuffle".into(),
                move_steps: "5".into(),
                power_use: "mandatory".into(),
                fresh_hex: "off".into(),
                goal_swap: "blind-top".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "open-ch-5s-opt-fh1-hj3-6p",
            6,
            21,
            RulesLabAxes {
                board: "open".into(),
                turn_order: "choice".into(),
                hazards: "physical-only".into(),
                void_rule: "optional-swap".into(),
                hazard_move: "stop".into(),
                luck: "draw3-keep3".into(),
                sanctuary_slot: "none".into(),
                sanctuary_mode: "none".into(),
                command: "hijack3".into(),
                know_how_override: "remove-only".into(),
                deck_exhaustion: "no-reshuffle-sd".into(),
                move_steps: "5".into(),
                power_use: "optional".into(),
                fresh_hex: "once-per-turn".into(),
                goal_swap: "crossroads3".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "open-ptm-5s-opt-fh1-hj3-5p",
            5,
            22,
            RulesLabAxes {
                board: "open".into(),
                turn_order: "play-then-move".into(),
                hazards: "physical-only".into(),
                void_rule: "optional-swap".into(),
                hazard_move: "ricochet".into(),
                luck: "top-deck-power".into(),
                sanctuary_slot: "none".into(),
                sanctuary_mode: "none".into(),
                command: "hijack3".into(),
                know_how_override: "remove-and-draw".into(),
                deck_exhaustion: "reshuffle".into(),
                move_steps: "5".into(),
                power_use: "optional".into(),
                fresh_hex: "once-per-turn".into(),
                goal_swap: "draw2-pick1".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "open-ch-5s-opt-fhex-pos3-3p",
            3,
            24,
            RulesLabAxes {
                board: "open".into(),
                turn_order: "choice".into(),
                hazards: "physical-only".into(),
                void_rule: "optional-swap".into(),
                hazard_move: "stop".into(),
                luck: "draw2-keep3".into(),
                sanctuary_slot: "know-how".into(),
                sanctuary_mode: "self-or-perim".into(),
                command: "pos3".into(),
                know_how_override: String::new(),
                deck_exhaustion: "no-reshuffle-sd".into(),
                move_steps: "5".into(),
                power_use: "optional".into(),
                fresh_hex: "exclude-turn-start".into(),
                goal_swap: "crossroads3".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "pm18-ch-5s-mand-fh1-hj3-4p",
            4,
            24,
            RulesLabAxes {
                board: "pm18".into(),
                turn_order: "choice".into(),
                hazards: "physical-only".into(),
                void_rule: "optional-swap".into(),
                hazard_move: "ricochet-walls-stop-void".into(),
                luck: "top-deck-power".into(),
                sanctuary_slot: "none".into(),
                sanctuary_mode: "none".into(),
                command: "hijack3".into(),
                know_how_override: "remove-and-draw".into(),
                deck_exhaustion: "no-reshuffle-sd".into(),
                move_steps: "5".into(),
                power_use: "mandatory".into(),
                fresh_hex: "once-per-turn".into(),
                goal_swap: "blind-top".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "pm18-ptm-5s-opt-fh1-c3-3p",
            3,
            28,
            RulesLabAxes {
                board: "pm18".into(),
                turn_order: "play-then-move".into(),
                hazards: "physical-only".into(),
                void_rule: "optional-swap".into(),
                hazard_move: "stop".into(),
                luck: "draw3-keep3".into(),
                sanctuary_slot: "none".into(),
                sanctuary_mode: "none".into(),
                command: "canon3".into(),
                know_how_override: "remove-only".into(),
                deck_exhaustion: "reshuffle".into(),
                move_steps: "5".into(),
                power_use: "optional".into(),
                fresh_hex: "once-per-turn".into(),
                goal_swap: "draw2-pick1".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "pm18-ch-5s-mand-fhoff-all3-6p",
            6,
            16,
            RulesLabAxes {
                board: "pm18".into(),
                turn_order: "choice".into(),
                hazards: "all-three".into(),
                void_rule: "auto-replace".into(),
                hazard_move: "ricochet".into(),
                luck: "replace-hand".into(),
                sanctuary_slot: "none".into(),
                sanctuary_mode: "none".into(),
                command: "canon5".into(),
                know_how_override: "remove-only".into(),
                deck_exhaustion: "reshuffle".into(),
                move_steps: "5".into(),
                power_use: "mandatory".into(),
                fresh_hex: "off".into(),
                goal_swap: "blind-top".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "pm9-ch-5s-opt-fh1-hj3-4p",
            4,
            24,
            RulesLabAxes {
                board: "pm9".into(),
                turn_order: "choice".into(),
                hazards: "physical-only".into(),
                void_rule: "optional-swap".into(),
                hazard_move: "stop".into(),
                luck: "draw3-keep3".into(),
                sanctuary_slot: "none".into(),
                sanctuary_mode: "none".into(),
                command: "hijack3".into(),
                know_how_override: "remove-only".into(),
                deck_exhaustion: "no-reshuffle-sd".into(),
                move_steps: "5".into(),
                power_use: "optional".into(),
                fresh_hex: "once-per-turn".into(),
                goal_swap: "crossroads3".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "pm9-ptm-5s-opt-fh1-khso-2p",
            2,
            34,
            RulesLabAxes {
                board: "pm9".into(),
                turn_order: "play-then-move".into(),
                hazards: "physical-only".into(),
                void_rule: "optional-swap".into(),
                hazard_move: "ricochet".into(),
                luck: "top-deck-power".into(),
                sanctuary_slot: "know-how".into(),
                sanctuary_mode: "self-only".into(),
                command: "hijack3".into(),
                know_how_override: String::new(),
                deck_exhaustion: "no-reshuffle-sd".into(),
                move_steps: "5".into(),
                power_use: "optional".into(),
                fresh_hex: "once-per-turn".into(),
                goal_swap: "draw2-pick1".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "pm9-ch-5s-mand-fhex-pos5-5p",
            5,
            20,
            RulesLabAxes {
                board: "pm9".into(),
                turn_order: "choice".into(),
                hazards: "physical-only".into(),
                void_rule: "auto-replace".into(),
                hazard_move: "ricochet-walls-stop-void".into(),
                luck: "draw2-keep3".into(),
                sanctuary_slot: "deviance".into(),
                sanctuary_mode: "perim-only".into(),
                command: "pos5".into(),
                know_how_override: "remove-only".into(),
                deck_exhaustion: "reshuffle".into(),
                move_steps: "5".into(),
                power_use: "mandatory".into(),
                fresh_hex: "exclude-turn-start".into(),
                goal_swap: "blind-top".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "open-ch-5s-opt-fh1-hj3-2p",
            2,
            36,
            RulesLabAxes {
                board: "open".into(),
                turn_order: "choice".into(),
                hazards: "physical-only".into(),
                void_rule: "optional-swap".into(),
                hazard_move: "stop".into(),
                luck: "draw3-keep3".into(),
                sanctuary_slot: "none".into(),
                sanctuary_mode: "none".into(),
                command: "hijack3".into(),
                know_how_override: "remove-only".into(),
                deck_exhaustion: "no-reshuffle-sd".into(),
                move_steps: "5".into(),
                power_use: "optional".into(),
                fresh_hex: "once-per-turn".into(),
                goal_swap: "crossroads3".into(),
                ..RulesLabAxes::default()
            },
        ),
        (
            "open-ptm-5s-opt-fhoff-c3-6p",
            6,
            18,
            RulesLabAxes {
                board: "open".into(),
                turn_order: "play-then-move".into(),
                hazards: "physical-only".into(),
                void_rule: "optional-swap".into(),
                hazard_move: "stop".into(),
                luck: "draw2-keep3".into(),
                sanctuary_slot: "none".into(),
                sanctuary_mode: "none".into(),
                command: "canon3".into(),
                know_how_override: "remove-only".into(),
                deck_exhaustion: "reshuffle".into(),
                move_steps: "5".into(),
                power_use: "optional".into(),
                fresh_hex: "off".into(),
                goal_swap: "blind-top".into(),
                ..RulesLabAxes::default()
            },
        ),
    ];

    let cfgs: Vec<CalCfg> = specs
        .into_iter()
        .map(|(label, players, target, axes)| CalCfg {
            label,
            players,
            target,
            ruleset: try_build_ruleset_from_axes(&axes).expect("valid cal axes"),
        })
        .collect();

    let v12_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../checkpoints/generalist-v12-clean/alphazero-generalist-v12.llnn");
    let net = if let Ok(bytes) = std::fs::read(&v12_path) {
        FastNet::from_bytes(&bytes).expect("decode v12.llnn")
    } else {
        FastNet::deterministic_random(2026)
    };
    let server = GpuEvalServer::spawn(&net).expect("spawn server");

    let mut crn_decks = HashMap::new();
    for p in [2usize, 3, 4, 5, 6] {
        for d in 0..15usize {
            let seed = format!("cal-crn-{p}p-g{d}");
            let deck = default_canonical_deck(&seed, DeckGenerationConfig::default())
                .expect("crn deck")
                .0;
            crn_decks.insert((p, d), deck);
        }
    }

    #[derive(Clone)]
    struct CalJob {
        ci: usize,
        target: i16,
        ruleset: RulesetConfig,
        deck: Option<Arc<[lablife_rules::types::CardDef]>>,
        game_idx: usize,
        deal_override: Option<usize>,
        collect_full: bool,
        is_6p_mix: bool,
        agents: Vec<AsyncSeatAgent>,
    }

    let pool = server
        .spawn_streaming_pool(10, 320, |job: CalJob, eval| async move {
            let mut stats = play_single_arena_game_async_ex(
                "cal",
                &job.agents,
                &eval,
                job.target,
                &job.ruleset,
                None,
                job.deck,
                job.game_idx,
                job.deal_override,
                job.collect_full,
            )
            .await
            .expect("arena game");
            if job.is_6p_mix {
                stats.permute_agents(&[0, 3, 1, 4, 2, 5]);
            }
            (job.ci, stats)
        })
        .expect("spawn streaming pool");

    // --- PART 1: Sym calibration (12 games x 20 configs = 240 games per variant) ---
    let n_sym = 12usize;
    let sym_variants: Vec<(&str, usize, bool)> = vec![
        ("Sym-32-base", 32, false),
        ("Sym-32-clinch", 32, true),
        ("Sym-24-base", 24, false),
        ("Sym-24-clinch", 24, true),
        ("Sym-16-clinch", 16, true),
    ];
    #[derive(Default)]
    struct SymSummary {
        turns: Vec<f64>,
        sd: Vec<f64>,
        kl: Vec<f64>,
        qs: Vec<f64>,
        late_lc: Vec<f64>,
        loss: Vec<f64>,
        partial_pm: Vec<f64>,
        sec: f64,
        leaves: u64,
    }
    let mut sym_results: Vec<(&str, SymSummary)> = Vec::new();
    for &(name, sims, clinch) in &sym_variants {
        let mcfg = if clinch {
            crate::rules_lab::az_mcts_cfg_skill_clinch(sims, 1, 0.05)
        } else {
            az_mcts_cfg(sims, 1, 0.05)
        };
        let agent = AsyncSeatAgent::AlphaZero(mcfg);
        let mut jobs = Vec::with_capacity(cfgs.len() * n_sym);
        for (ci, c) in cfgs.iter().enumerate() {
            for g in 0..n_sym {
                jobs.push(CalJob {
                    ci,
                    target: c.target,
                    ruleset: c.ruleset.clone(),
                    deck: crn_decks.get(&(c.players, g)).cloned(),
                    game_idx: g,
                    deal_override: None,
                    collect_full: true,
                    is_6p_mix: false,
                    agents: vec![agent; c.players],
                });
            }
        }
        let st0 = server.stats();
        let t0 = Instant::now();
        let res = pool.submit_batch(jobs).join().expect("join batch");
        let sec = t0.elapsed().as_secs_f64();
        let leaves = server.stats().total_leaves - st0.total_leaves;

        let mut accs: Vec<ArenaMatchAccumulator> = cfgs
            .iter()
            .map(|c| ArenaMatchAccumulator::new(c.players))
            .collect();
        for (ci, s) in res {
            accs[ci].push(&s);
        }
        let mut sum = SymSummary {
            sec,
            leaves,
            ..SymSummary::default()
        };
        for (ci, acc) in accs.into_iter().enumerate() {
            let r = acc.finalize();
            let mut m = [0.0f64; NUM_METRICS];
            m[0] = 0.25;
            m[1] = 0.35;
            m[2] = f64::from(r.avg_kl_policy_prior);
            m[3] = f64::from(r.avg_q_spread);
            m[4] = f64::from(r.avg_turns);
            m[5] = f64::from(r.p95_turns);
            m[6] = f64::from(r.turns_cv);
            m[7] = f64::from(r.sd_or_draw_rate);
            m[8] = f64::from(r.avg_late_lead_changes);
            m[9] = f64::from(r.second_half_close_tension);
            m[10] = f64::from(r.midpoint_leader_conversion_lift);
            m[11] = f64::from(r.avg_runner_up_margin);
            m[12] = f64::from(r.unclamped_punished_turn_rate);
            m[13] = f64::from(r.scoring_turn_rate);
            let eq = 1.0 / (cfgs[ci].players as f64);
            m[14] = r
                .physical_seat_win_rates
                .iter()
                .map(|&w| (f64::from(w) - eq).abs())
                .fold(0.0f64, f64::max);
            m[15] = 0.35;
            m[16] = 0.02;
            m[17] = 1.5;
            m[18] = f64::from(r.void_rate_when_goal_live);
            m[19] = f64::from(r.dead_end_dodge_rate);
            m[20] = f64::from(r.avg_dead_ends);
            m[21] = f64::from(r.avg_voids);
            let sc = score_cell_ai(&m, cfgs[ci].players);
            sum.turns.push(m[4]);
            sum.sd.push(m[7]);
            sum.kl.push(m[2]);
            sum.qs.push(m[3]);
            sum.late_lc.push(m[8]);
            sum.loss.push(m[12]);
            sum.partial_pm.push(sc.pm);
        }
        sym_results.push((name, sum));
    }

    let base_s = &sym_results[0].1;
    eprintln!("\n=== PART 1: SYM CALIBRATION (20 diverse v10 configs x {n_sym}g = 240g each) ===");
    for (name, s) in &sym_results {
        let n = cfgs.len() as f64;
        let dt = s
            .turns
            .iter()
            .zip(&base_s.turns)
            .map(|(a, b)| a - b)
            .sum::<f64>()
            / n;
        let dkl = s.kl.iter().zip(&base_s.kl).map(|(a, b)| a - b).sum::<f64>() / n;
        let dqs = s.qs.iter().zip(&base_s.qs).map(|(a, b)| a - b).sum::<f64>() / n;
        let dpm = s
            .partial_pm
            .iter()
            .zip(&base_s.partial_pm)
            .map(|(a, b)| a - b)
            .sum::<f64>()
            / n;
        let mae_pm = s
            .partial_pm
            .iter()
            .zip(&base_s.partial_pm)
            .map(|(a, b)| (a - b).abs())
            .sum::<f64>()
            / n;
        let rho_pm = spearman_rho(&base_s.partial_pm, &s.partial_pm);
        let rho_t = spearman_rho(&base_s.turns, &s.turns);
        let rho_kl = spearman_rho(&base_s.kl, &s.kl);
        eprintln!(
            "  {name:14} | {:.2}s ({:.2}x) | leaves={:7} ({:.2}x) | rho_pm={:.4} rho_T={:.4} rho_KL={:.4} | dPM={:+.2} (MAE={:.2}) dT={:+.2} dKL={:+.4} dQS={:+.4}",
            s.sec,
            base_s.sec / s.sec.max(1e-6),
            s.leaves,
            (base_s.leaves as f64) / (s.leaves.max(1) as f64),
            rho_pm,
            rho_t,
            rho_kl,
            dpm,
            mae_pm,
            dt,
            dkl,
            dqs,
        );
    }

    // --- PART 2: Skill (Ec/Mix) calibration (12 games x 20 configs) ---
    let skill_variants: Vec<(&str, usize, usize)> = vec![
        ("Skill-112/32", 112, 32),
        ("Skill-80/24", 80, 24),
        ("Skill-64/20", 64, 20),
        ("Skill-64/16", 64, 16),
    ];
    #[derive(Default)]
    struct SkillSummary {
        ec: Vec<f64>,
        cp: Vec<f64>,
        sec: f64,
        leaves: u64,
    }
    let mut skill_results: Vec<(&str, SkillSummary)> = Vec::new();
    for &(name, exp_s, clb_s) in &skill_variants {
        let exp0 = AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(exp_s, 1, 0.0));
        let clb0 = AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(clb_s, 1, 0.0));
        let pol0 = AsyncSeatAgent::AlphaZero(az_mcts_cfg(0, 1, 0.0));
        let mut jobs = Vec::new();
        for (ci, c) in cfgs.iter().enumerate() {
            let p = c.players;
            let n_g = if p == 5 { 15 } else { 12 };
            let dup_len = dup_deal_len_for_players(p);
            let agents = match p {
                2 => vec![exp0, clb0],
                3 => vec![exp0, clb0, pol0],
                4 => vec![exp0, clb0, clb0, pol0],
                5 => vec![exp0, clb0, clb0, pol0, pol0],
                _ => vec![exp0, clb0, pol0, exp0, clb0, pol0],
            };
            for g in 0..n_g {
                let deal_idx = g / dup_len;
                jobs.push(CalJob {
                    ci,
                    target: c.target,
                    ruleset: c.ruleset.clone(),
                    deck: crn_decks.get(&(p, deal_idx)).cloned(),
                    game_idx: g,
                    deal_override: Some(deal_idx),
                    collect_full: false,
                    is_6p_mix: p == 6,
                    agents: agents.clone(),
                });
            }
        }
        let st0 = server.stats();
        let t0 = Instant::now();
        let res = pool.submit_batch(jobs).join().expect("join batch");
        let sec = t0.elapsed().as_secs_f64();
        let leaves = server.stats().total_leaves - st0.total_leaves;

        let mut accs: Vec<ArenaMatchAccumulator> = cfgs
            .iter()
            .map(|c| ArenaMatchAccumulator::new(c.players))
            .collect();
        for (ci, s) in res {
            accs[ci].push(&s);
        }
        let mut sum = SkillSummary {
            sec,
            leaves,
            ..SkillSummary::default()
        };
        for (ci, acc) in accs.into_iter().enumerate() {
            let r = acc.finalize();
            let p = cfgs[ci].players;
            let rs = &r.avg_rank_scores;
            let (ec, cp) = match p {
                2 => (2.0 * f64::from(rs[0]) - 1.0, 0.35),
                3 => (
                    (f64::from(rs[0]) - f64::from(rs[1])) / 0.50,
                    (f64::from(rs[1]) - f64::from(rs[2])) / 0.50,
                ),
                4 => {
                    let clb = f64::midpoint(f64::from(rs[1]), f64::from(rs[2]));
                    (
                        (f64::from(rs[0]) - clb) / 0.50,
                        (clb - f64::from(rs[3])) / 0.50,
                    )
                }
                5 => {
                    let clb = f64::midpoint(f64::from(rs[1]), f64::from(rs[2]));
                    let pol = f64::midpoint(f64::from(rs[3]), f64::from(rs[4]));
                    ((f64::from(rs[0]) - clb) / 0.375, (clb - pol) / 0.50)
                }
                _ => {
                    let e = f64::midpoint(f64::from(rs[0]), f64::from(rs[1]));
                    let clb = f64::midpoint(f64::from(rs[2]), f64::from(rs[3]));
                    let pol = f64::midpoint(f64::from(rs[4]), f64::from(rs[5]));
                    ((e - clb) / 0.40, (clb - pol) / 0.40)
                }
            };
            sum.ec.push(ec);
            sum.cp.push(cp);
        }
        skill_results.push((name, sum));
    }

    let base_k = &skill_results[0].1;
    eprintln!(
        "\n=== PART 2: SKILL (EC/MIX) CALIBRATION (20 diverse v10 configs x 12-15g each) ==="
    );
    for (name, s) in &skill_results {
        let n = cfgs.len() as f64;
        let mean_ec = s.ec.iter().sum::<f64>() / n;
        let mean_cp = s.cp.iter().sum::<f64>() / n;
        let dec = s.ec.iter().zip(&base_k.ec).map(|(a, b)| a - b).sum::<f64>() / n;
        let dcp = s.cp.iter().zip(&base_k.cp).map(|(a, b)| a - b).sum::<f64>() / n;
        let rho_ec = spearman_rho(&base_k.ec, &s.ec);
        let rho_cp = spearman_rho(&base_k.cp, &s.cp);
        eprintln!(
            "  {name:14} | {:.2}s ({:.2}x) | leaves={:7} ({:.2}x) | mean_EC={:.3} ({:+.3}) mean_CP={:.3} ({:+.3}) | rho_EC={:.4} rho_CP={:.4}",
            s.sec,
            base_k.sec / s.sec.max(1e-6),
            s.leaves,
            (base_k.leaves as f64) / (s.leaves.max(1) as f64),
            mean_ec,
            dec,
            mean_cp,
            dcp,
            rho_ec,
            rho_cp,
        );
    }

    let _ = cfgs[0].label;
    drop(pool);
    drop(server);
}
