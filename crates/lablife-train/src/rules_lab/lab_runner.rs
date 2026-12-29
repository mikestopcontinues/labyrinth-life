use super::RulesLabRow;
use super::promotion::{effective_cell_games, is_coherent_void};
use super::row::evaluate_rules_lab_cell;
use super::wave_specs::{build_wave_specs, load_existing_cells_from_csv};
use anyhow::{Context, Result};
use lablife_ai::fast_net::FastNet;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Runs the High-Precision Base-Game-First Rules Lab:
/// - `wave = 10` (Wave 1A): Exhaustive `3 Luck × 7 Sanctuary × 3 Command × 2 TurnOrder = 126` Open-Table Power Factorial (`N=24` CRN)
/// - `wave = 1`  (Wave 1B): Exhaustive `3 TurnOrder × 4 Hazards × 2 Void × 2 HazardMove × 3 Top Power Pkgs = 144` Open-Table Mechanics Factorial (`N=28` CRN)
/// - `wave = 2`  (Wave 2):  Top 36 Open-Table Survivors promoted from `--from-wave` to `N=80` CRN (`{2P, 4P, 6P}`)
/// - `wave = 3`  (Wave 3):  Top 8 Open-Table Finalists promoted from `--from-wave` to `N=200` CRN across `{2P, 3P, 4P, 5P, 6P}` × `{Open, PM9, PM18, PM0}`!
pub fn run_rules_lab(
    net: &FastNet,
    wave: u8,
    games: usize,
    incoherent_games: Option<usize>,
    from_wave_path: Option<&Path>,
    top_power_pkgs_csv: Option<&str>,
    out_path: &Path,
) -> Result<()> {
    let p_counts: Vec<usize> = if wave == 3 {
        vec![2, 3, 4, 5, 6]
    } else {
        vec![2, 4, 6]
    };

    let specs = build_wave_specs(wave, &p_counts, from_wave_path, top_power_pkgs_csv)?;

    let existing_from_cells: HashSet<(String, usize, i16)> = if matches!(wave, 14 | 15) {
        load_existing_cells_from_csv(from_wave_path)?
    } else {
        HashSet::new()
    };

    let planned_cells: usize = specs
        .iter()
        .map(|sp| {
            p_counts
                .iter()
                .filter(|&&p| {
                    !existing_from_cells.contains(&(sp.id.clone(), p, sp.targets_by_p[p]))
                })
                .count()
        })
        .sum();
    println!(
        "=== High-Precision Rules Lab (Wave {wave}, {} configs / {planned_cells} table runs, {games}g CRN/match, players={p_counts:?}) ===",
        specs.len()
    );

    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("create rules-lab output dir {}", parent.display()))?;
    }

    // Crash-safe strict resume: abort loudly on corrupt non-empty JSON instead of silently wiping prior work!
    let mut rows: Vec<RulesLabRow> = if out_path.exists()
        && std::fs::metadata(out_path)
            .with_context(|| format!("stat resume file {}", out_path.display()))?
            .len()
            > 0
    {
        let raw = std::fs::read_to_string(out_path)
            .with_context(|| format!("read resume file {}", out_path.display()))?;
        let parsed: Vec<RulesLabRow> = serde_json::from_str(&raw).with_context(|| {
            format!(
                "corrupt resume JSON at {} (refusing to overwrite)",
                out_path.display()
            )
        })?;
        // Deduplicate by (id, players), keeping latest entry.
        let mut dedup_idx: HashMap<(String, usize), usize> = HashMap::with_capacity(parsed.len());
        let mut clean = Vec::with_capacity(parsed.len());
        for r in parsed {
            let key = (r.id.clone(), r.players);
            if let Some(&idx) = dedup_idx.get(&key) {
                clean[idx] = r;
            } else {
                dedup_idx.insert(key, clean.len());
                clean.push(r);
            }
        }
        clean
    } else {
        Vec::with_capacity(planned_cells)
    };
    let mut done_keys: HashSet<(String, usize)> =
        rows.iter().map(|r| (r.id.clone(), r.players)).collect();
    if !done_keys.is_empty() {
        println!(
            "  Resuming Wave {wave}: skipping {} already-completed cells from {}",
            done_keys.len(),
            out_path.display()
        );
    }

    // Flatten remaining `(spec, players)` cells into a worklist and process in parallel chunks
    // of 24 cells (~8 configs / ~1,200 games in flight) so Rayon work-stealing eliminates
    // per-match straggler tail stalls while keeping deterministic order & frequent atomic flushes!
    let parallel_cell_chunk: usize = 24;
    let pending_jobs: Vec<(usize, usize, i16, usize)> = specs
        .iter()
        .enumerate()
        .flat_map(|(ci, spec)| {
            let cell_games = effective_cell_games(&spec.axes, games, incoherent_games);
            p_counts
                .iter()
                .filter_map(|&p| {
                    let tgt = spec.targets_by_p[p];
                    if done_keys.contains(&(spec.id.clone(), p))
                        || existing_from_cells.contains(&(spec.id.clone(), p, tgt))
                    {
                        None
                    } else {
                        Some((ci, p, tgt, cell_games))
                    }
                })
                .collect::<Vec<_>>()
        })
        .collect();

    if let Some(ig) = incoherent_games {
        let incoh_jobs = pending_jobs
            .iter()
            .filter(|&&(ci, _, _, _)| !is_coherent_void(&specs[ci].axes))
            .count();
        println!(
            "  Flattened parallel scheduler: {} pending cells (chunk={}, coherent={}g, incoherent={}g on {} cells)",
            pending_jobs.len(),
            parallel_cell_chunk,
            games,
            ig,
            incoh_jobs
        );
    } else {
        println!(
            "  Flattened parallel scheduler: {} pending cells (chunk={}, {}g/match)",
            pending_jobs.len(),
            parallel_cell_chunk,
            games
        );
    }

    for chunk in pending_jobs.chunks(parallel_cell_chunk) {
        let chunk_rows: Vec<(usize, i16, RulesLabRow)> = chunk
            .par_iter()
            .map(
                |&(ci, p, tgt, cell_games)| -> Result<(usize, i16, RulesLabRow)> {
                    let spec = &specs[ci];
                    let row = evaluate_rules_lab_cell(
                        net,
                        wave,
                        &spec.id,
                        &spec.label,
                        &spec.axes,
                        &spec.ruleset,
                        p,
                        tgt,
                        cell_games,
                    )?;
                    Ok((ci, tgt, row))
                },
            )
            .collect::<Result<_>>()?;

        for (ci, tgt, row) in chunk_rows {
            let spec = &specs[ci];
            println!(
                "  [{:>3}/{}] {:<48} {}P T={:<2} | P:{:>4.1} [Sk:{:>2.0} Pc:{:>2.0} Ar:{:>2.0} Fr:{:>2.0}] {} | {:>4.1}t(p95:{:>2.0}) SD:{:>2.0}% | ΔE/C:{:+.2} | VLive:{:.1} DEd:{:.1} Loss:{:.0}%",
                ci + 1,
                specs.len(),
                &spec.id[..spec.id.len().min(48)],
                row.players,
                tgt,
                row.pareto_mean,
                row.pillar_skill,
                row.pillar_pacing,
                row.pillar_arc,
                row.pillar_fairness,
                if row.hard_gate_passed { "OK" } else { "NO" },
                row.avg_turns,
                row.p95_turns,
                row.effective_sd_or_draw_rate() * 100.0,
                row.exp_minus_clb_rank,
                row.void_rate_when_goal_live,
                row.dead_end_dodge_rate,
                row.unclamped_punished_turn_rate * 100.0
            );
            done_keys.insert((row.id.clone(), row.players));
            rows.push(row);
        }
        // Crash-safe atomic flush after every parallel chunk!
        lablife_lab::atomic_io::atomic_write_json(out_path, &rows, true)
            .with_context(|| format!("atomic write {}", out_path.display()))?;
    }
    if !out_path.exists() {
        lablife_lab::atomic_io::atomic_write_json(out_path, &rows, true)
            .with_context(|| format!("atomic write {}", out_path.display()))?;
    }
    println!("Saved Rules Lab JSON -> {}", out_path.display());
    Ok(())
}
