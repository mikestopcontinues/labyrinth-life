use super::accumulator::{AshaCheckpointSidecar, RawCellAccumulator, asha_cell_key};
use super::asha_select::select_asha_survivors;
use super::axes::{RulesLabSpec, az_mcts_cfg, count_rules_weight, make_spec};
use super::row::build_rules_lab_row;
use super::{RulesLabRow, SpecInput};
use crate::eval::{ArenaMatchAccumulator, AsyncSeatAgent, SingleGameStats};
use crate::gpu_eval::GpuEvalServer;
use anyhow::{Context, Result, anyhow, bail};
use lablife_ai::fast_net::FastNet;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AshaMatchKind {
    Mix,
    Ec,
    Sym,
    Cp,
}

impl AshaMatchKind {
    fn label(self) -> &'static str {
        match self {
            Self::Sym => "crn-sym",
            Self::Ec => "crn-ec",
            Self::Cp => "crn-cp",
            Self::Mix => "crn-mix",
        }
    }
}

struct AshaGameJob {
    spec_idx: usize,
    players: usize,
    target: i16,
    kind: AshaMatchKind,
    game_idx: usize,
}

/// Runs continuous-streaming GPU-batched prefix-preserving CRN ASHA over any JSON spec list!
/// - Persists exact `RawCellAccumulator` sidecar at `<out>.acc.json` after every rung.
/// - Reuses `0..prev_n` CRN games identically when advancing to `next_n` (only runs `prev_n..next_n`!).
/// - Schedules all incremental games LPT (`6P -> 4P -> 2P`, longest matches first) across 10 CPU
///   workers × 2 banks × 96 fibers (`1,920` concurrent games) feeding the 4-shape Metal `f32` GPU server.
#[allow(clippy::too_many_arguments)]
pub fn run_asha_sweep(
    net: &FastNet,
    spec_file: &Path,
    wave: u8,
    players: &[usize],
    rungs: &[usize],
    keep_counts: &[usize],
    workers: usize,
    fibers_per_bank: usize,
    out_path: &Path,
) -> Result<()> {
    if rungs.is_empty() {
        bail!("at least one ASHA rung required");
    }
    if players.is_empty() {
        bail!("at least one player count required");
    }
    for w in rungs.windows(2) {
        if w[1] <= w[0] {
            bail!("ASHA rungs must be strictly increasing: {rungs:?}");
        }
    }
    for &rung_n in rungs {
        for &p in players {
            if !rung_n.is_multiple_of(p) {
                bail!(
                    "ASHA rung N={rung_n} must be divisible by player count {p} for exact seat rotation balance"
                );
            }
        }
    }

    let raw_specs = std::fs::read_to_string(spec_file)
        .with_context(|| format!("read spec file {}", spec_file.display()))?;
    let inputs: Vec<SpecInput> = serde_json::from_str(&raw_specs)
        .with_context(|| format!("parse spec file {}", spec_file.display()))?;

    let mut specs: Vec<RulesLabSpec> = Vec::with_capacity(inputs.len());
    let mut seen_ids = HashSet::new();
    for inp in inputs {
        let (mut ax, ov, wave_a, id_suffix, label_suffix) = match inp {
            SpecInput::Axes(a) => (a, None, None, None, None),
            SpecInput::Custom {
                axes,
                targets_override,
                wave_a,
                id_suffix,
                label_suffix,
            } => (axes, targets_override, wave_a, id_suffix, label_suffix),
        };
        // Normalize rules_weight to match rules_lab::count_rules_weight canonical schema!
        ax.rules_weight = count_rules_weight(&ax);
        let mut sp = make_spec(ax)?;
        if let Some(wa) = wave_a {
            wa.apply_to(&mut sp.ruleset);
        }
        if let Some(sfx) = id_suffix
            && !sfx.is_empty()
        {
            sp.id.push('-');
            sp.id.push_str(&sfx);
        }
        if let Some(lsfx) = label_suffix
            && !lsfx.is_empty()
        {
            sp.label.push_str(" · ");
            sp.label.push_str(&lsfx);
        }
        if let Some(map) = ov {
            let mut applied: Vec<(usize, i16)> = Vec::new();
            for (p_str, t) in map {
                if let Ok(p) = p_str.parse::<usize>()
                    && p < sp.targets_by_p.len()
                {
                    sp.targets_by_p[p] = t;
                    applied.push((p, t));
                }
            }
            if !applied.is_empty() {
                applied.sort_by_key(|&(p, _)| p);
                let suffix = applied
                    .iter()
                    .map(|(p, t)| format!("{p}p{t}"))
                    .collect::<Vec<_>>()
                    .join("-");
                {
                    use std::fmt::Write as _;
                    let _ = write!(sp.id, "-to-{suffix}");
                    let _ = write!(sp.label, " [{suffix}]");
                }
            }
        }
        if seen_ids.insert(sp.id.clone()) {
            specs.push(sp);
        }
    }

    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("create asha output dir {}", parent.display()))?;
    }
    let acc_path = Path::new(&format!("{}.acc.json", out_path.display())).to_path_buf();

    let mut sidecar: AshaCheckpointSidecar =
        if acc_path.exists() && std::fs::metadata(&acc_path).is_ok_and(|m| m.len() > 0) {
            let raw = std::fs::read_to_string(&acc_path)
                .with_context(|| format!("read asha acc sidecar {}", acc_path.display()))?;
            let loaded: AshaCheckpointSidecar = serde_json::from_str(&raw)
                .with_context(|| format!("parse asha acc sidecar {}", acc_path.display()))?;
            println!(
                "Resumed {} cell accumulators ({} recorded rung promotions) from {}",
                loaded.accumulators.len(),
                loaded.rung_survivors.len(),
                acc_path.display()
            );
            loaded
        } else {
            AshaCheckpointSidecar::default()
        };
    let id_to_spec_idx: HashMap<String, usize> = specs
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.clone(), i))
        .collect();

    println!(
        "=== Labyrinth-AZ CRN ASHA Sweep ===\n  Specs: {} | Players: {:?} | Rungs: {:?} | Keep: {:?} | Workers: {} × 2 × {} fibers",
        specs.len(),
        players,
        rungs,
        keep_counts,
        workers,
        fibers_per_bank
    );

    let t_warm = std::time::Instant::now();
    let server = GpuEvalServer::spawn(net)?;
    println!(
        "  {} GpuEvalServer warmed up in {:.2}s",
        server.backend_label(),
        t_warm.elapsed().as_secs_f64()
    );

    let club_sym = AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.05));
    let exp0 = AsyncSeatAgent::AlphaZero(az_mcts_cfg(112, 1, 0.0));
    let clb0 = AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.0));
    let pol0 = AsyncSeatAgent::AlphaZero(az_mcts_cfg(0, 1, 0.0));

    let max_rung_n = rungs.iter().copied().max().unwrap_or(0);
    let mut crn_decks: HashMap<(usize, usize), Arc<[lablife_rules::types::CardDef]>> =
        HashMap::new();
    for &p in players {
        for g in 0..max_rung_n {
            let seed = format!("crn-{p}p-g{g}");
            let (deck, _) = lablife_rules::types::default_canonical_deck(
                &seed,
                lablife_core::DeckGenerationConfig::default(),
            )
            .map_err(|e| anyhow!("generate canonical CRN deck `{seed}`: {e}"))?;
            crn_decks.insert((p, g), deck);
        }
    }

    let mut active_indices: Vec<usize> = (0..specs.len()).collect();

    for (ri, &rung_n) in rungs.iter().enumerate() {
        let mut jobs: Vec<AshaGameJob> = Vec::new();
        for &si in &active_indices {
            let sp = &specs[si];
            for &p in players {
                let tgt = sp.targets_by_p[p];
                let key = asha_cell_key(&sp.id, p, tgt);
                let acc = sidecar
                    .accumulators
                    .entry(key)
                    .or_insert_with(|| RawCellAccumulator::new(sp.id.clone(), p, tgt));
                for g in acc.sym.games..rung_n {
                    jobs.push(AshaGameJob {
                        spec_idx: si,
                        players: p,
                        target: tgt,
                        kind: AshaMatchKind::Sym,
                        game_idx: g,
                    });
                }
                if p == 2 {
                    let ec_done = acc.ec.as_ref().map_or(0, |a| a.games);
                    for g in ec_done..rung_n {
                        jobs.push(AshaGameJob {
                            spec_idx: si,
                            players: 2,
                            target: tgt,
                            kind: AshaMatchKind::Ec,
                            game_idx: g,
                        });
                    }
                    let cp_done = acc.cp.as_ref().map_or(0, |a| a.games);
                    for g in cp_done..rung_n {
                        jobs.push(AshaGameJob {
                            spec_idx: si,
                            players: 2,
                            target: tgt,
                            kind: AshaMatchKind::Cp,
                            game_idx: g,
                        });
                    }
                } else {
                    let mix_done = acc.mix.as_ref().map_or(0, |a| a.games);
                    for g in mix_done..rung_n {
                        jobs.push(AshaGameJob {
                            spec_idx: si,
                            players: p,
                            target: tgt,
                            kind: AshaMatchKind::Mix,
                            game_idx: g,
                        });
                    }
                }
            }
        }

        // Fixed LPT ordering: sort by estimated total GPU leaves descending (2P Ec=72 sims/turn first,
        // 6P/3P/4P Mix next, Sym middle, 2P Cp=16 sims/turn dead last for tight tail packing!).
        let est_leaves = |j: &AshaGameJob| -> u32 {
            let sims_per_turn: u32 = match j.kind {
                AshaMatchKind::Ec => 72,
                AshaMatchKind::Mix => match j.players {
                    6 | 3 => 48,
                    4 => 44,
                    _ => 36,
                },
                AshaMatchKind::Sym => 32,
                AshaMatchKind::Cp => 16,
            };
            let est_turns: u32 = match j.players {
                2 => 34,
                3 => 38,
                4 => 40,
                5 => 42,
                _ => 44,
            };
            sims_per_turn * est_turns
        };
        jobs.sort_by(|a, b| {
            est_leaves(b)
                .cmp(&est_leaves(a))
                .then(b.players.cmp(&a.players))
                .then(a.spec_idx.cmp(&b.spec_idx))
                .then(a.game_idx.cmp(&b.game_idx))
        });

        println!(
            "\n--- ASHA Rung {}/{} (N={}, active={} configs, {} incremental games) ---",
            ri + 1,
            rungs.len(),
            rung_n,
            active_indices.len(),
            jobs.len()
        );

        if !jobs.is_empty() {
            server.reset_stats();
            let t0 = std::time::Instant::now();
            let results_res: Vec<Result<SingleGameStats>> =
                server.run_jobs_batched(&jobs, workers, fibers_per_bank, |job, eval| {
                    let sp = &specs[job.spec_idx];
                    let rs = sp.ruleset.clone();
                    let p = job.players;
                    let tgt = job.target;
                    let g = job.game_idx;
                    let label = job.kind.label();
                    let collect_full = job.kind == AshaMatchKind::Sym;
                    let deck = crn_decks.get(&(p, g)).cloned();
                    let agents: Vec<AsyncSeatAgent> = match job.kind {
                        AshaMatchKind::Sym => vec![club_sym; p],
                        AshaMatchKind::Ec => vec![exp0, clb0],
                        AshaMatchKind::Cp => vec![clb0, pol0],
                        AshaMatchKind::Mix => match p {
                            3 => vec![exp0, clb0, pol0],
                            4 => vec![exp0, clb0, clb0, pol0],
                            5 => vec![exp0, clb0, clb0, pol0, pol0],
                            _ => vec![exp0, exp0, clb0, clb0, pol0, pol0],
                        },
                    };
                    async move {
                        crate::eval::play_single_arena_game_async_ex(
                            label,
                            &agents,
                            &eval,
                            tgt,
                            &rs,
                            None,
                            deck,
                            g,
                            None,
                            collect_full,
                        )
                        .await
                    }
                })?;
            let results: Vec<SingleGameStats> = results_res.into_iter().collect::<Result<_>>()?;

            let wall_s = t0.elapsed().as_secs_f64();
            let gs = server.stats();
            println!(
                "  Rung N={} complete in {:.1}s ({:.1} games/s | {} leaves @ {:.0} evals/s | avg B={:.1} | Stage {:.1}% Sync {:.1}% Wait {:.1}% | K4:{:.0}% K64:{:.0}%)",
                rung_n,
                wall_s,
                jobs.len() as f64 / wall_s.max(1e-6),
                gs.total_leaves,
                gs.total_leaves as f64 / wall_s.max(1e-6),
                gs.total_leaves as f64 / gs.total_dispatches.max(1) as f64,
                100.0 * (gs.total_stage_us as f64 / 1e6) / wall_s.max(1e-6),
                100.0 * (gs.total_gpu_us as f64 / 1e6) / wall_s.max(1e-6),
                100.0 * (gs.total_wait_us as f64 / 1e6) / wall_s.max(1e-6),
                100.0 * gs.k_bucket_leaves[0] as f64 / gs.total_leaves.max(1) as f64,
                100.0 * gs.k_bucket_leaves[1] as f64 / gs.total_leaves.max(1) as f64,
            );

            for (job, res) in jobs.iter().zip(results.iter()) {
                let sp = &specs[job.spec_idx];
                let key = asha_cell_key(&sp.id, job.players, job.target);
                let acc = sidecar
                    .accumulators
                    .get_mut(&key)
                    .ok_or_else(|| anyhow!("missing ASHA accumulator for cell `{key}`"))?;
                match job.kind {
                    AshaMatchKind::Sym => acc.sym.push(res),
                    AshaMatchKind::Ec => acc.ec_mut().push(res),
                    AshaMatchKind::Cp => acc.cp_mut().push(res),
                    AshaMatchKind::Mix => acc.mix_mut().push(res),
                }
            }
            lablife_lab::atomic_io::atomic_write_json(&acc_path, &sidecar, true)
                .with_context(|| format!("atomic write {}", acc_path.display()))?;
        }

        // Rebuild full RulesLabRow list across all evaluated specs so out_path is always up-to-date
        let mut all_rows: Vec<RulesLabRow> = Vec::new();
        let mut rows_by_spec: HashMap<usize, Vec<RulesLabRow>> = HashMap::new();
        for (si, sp) in specs.iter().enumerate() {
            for &p in players {
                let tgt = sp.targets_by_p[p];
                let key = asha_cell_key(&sp.id, p, tgt);
                let Some(acc) = sidecar.accumulators.get(&key) else {
                    continue;
                };
                let n_done = acc.completed_games();
                if n_done == 0 {
                    continue;
                }
                let r_sym = acc.sym.finalize();
                let r_ec = acc.ec.as_ref().map(ArenaMatchAccumulator::finalize);
                let r_cp = acc.cp.as_ref().map(ArenaMatchAccumulator::finalize);
                let r_mix = acc.mix.as_ref().map(ArenaMatchAccumulator::finalize);
                let row = build_rules_lab_row(
                    wave,
                    &sp.id,
                    &sp.label,
                    &sp.axes,
                    p,
                    tgt,
                    n_done,
                    r_sym,
                    r_ec.as_ref(),
                    r_cp.as_ref(),
                    r_mix.as_ref(),
                );
                rows_by_spec.entry(si).or_default().push(row.clone());
                all_rows.push(row);
            }
        }
        lablife_lab::atomic_io::atomic_write_json(out_path, &all_rows, true)
            .with_context(|| format!("atomic write {}", out_path.display()))?;

        // Print top-10 leaderboard for this rung
        let mut lb: Vec<(usize, f32, f32, usize, bool)> = active_indices
            .iter()
            .filter_map(|&si| {
                let arr = rows_by_spec.get(&si)?;
                let mean_p = arr.iter().map(|r| r.pareto_mean).sum::<f32>() / (arr.len() as f32);
                let min_p = arr
                    .iter()
                    .map(|r| r.pareto_mean)
                    .fold(f32::INFINITY, f32::min);
                let ok = arr.iter().all(|r| r.hard_gate_passed);
                Some((si, mean_p, min_p, arr[0].games_per_match, ok))
            })
            .collect();
        lb.sort_by(|a, b| b.4.cmp(&a.4).then(b.1.total_cmp(&a.1)));
        println!("  Top 10 after Rung N={rung_n}:");
        for (rank, (si, mp, mnp, n_g, ok)) in lb.iter().take(10).enumerate() {
            println!(
                "    #{:<2} {:<56} | P:{:>5.2} (min {:>5.2}) | N={:<3} | {}",
                rank + 1,
                &specs[*si].id[..specs[*si].id.len().min(56)],
                mp,
                mnp,
                n_g,
                if *ok { "OK" } else { "NO" }
            );
        }

        if ri + 1 < rungs.len() {
            // Idempotent crash-resume: replay exact persisted survivors if this rung already completed!
            if let Some(saved_ids) = sidecar.rung_survivors.get(ri) {
                active_indices = saved_ids
                    .iter()
                    .filter_map(|id| id_to_spec_idx.get(id).copied())
                    .collect();
                println!(
                    "  Replayed {} persisted survivors for Rung N={}",
                    active_indices.len(),
                    rungs[ri + 1]
                );
            } else {
                let keep_k = keep_counts.get(ri).copied().unwrap_or(active_indices.len());
                active_indices =
                    select_asha_survivors(&active_indices, &specs, &rows_by_spec, rung_n, keep_k);
                let survivor_ids: Vec<String> = active_indices
                    .iter()
                    .map(|&si| specs[si].id.clone())
                    .collect();
                sidecar.rung_survivors.push(survivor_ids);
                lablife_lab::atomic_io::atomic_write_json(&acc_path, &sidecar, true)
                    .with_context(|| format!("atomic write {}", acc_path.display()))?;
                println!(
                    "  Promoted {} survivors to Rung N={}",
                    active_indices.len(),
                    rungs[ri + 1]
                );
            }
        }
    }

    println!(
        "Saved ASHA sweep results -> {} (accumulators -> {})",
        out_path.display(),
        acc_path.display()
    );
    Ok(())
}
