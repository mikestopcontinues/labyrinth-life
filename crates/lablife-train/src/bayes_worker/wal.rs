use super::CellOutput;
use super::moments::{CellVarStats, build_uncertainty_summary};
use crate::eval::ArenaMatchAccumulator;
use crate::rules_lab::{RawCellAccumulator, RulesLabAxes, build_rules_lab_row};
use anyhow::{Context, Result, bail};
use lablife_ai::fast_net::FastNet;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct BayesCellState {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) axes: RulesLabAxes,
    pub(super) acc: RawCellAccumulator,
    pub(super) var: CellVarStats,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct BayesWorkerState {
    #[serde(default)]
    pub(super) checkpoint_hash: String,
    #[serde(default)]
    pub(super) last_wal_seq: u64,
    pub(super) last_batch_id: u64,
    pub(super) total_games_run: u64,
    pub(super) total_leaves_run: u64,
    pub(super) cells: BTreeMap<String, BayesCellState>,
}

/// Computes a deterministic 64-bit FNV-1a fingerprint over the full canonical `LLNN` weight bytes
/// (`net.to_bytes()`) so any modified trunk, `FiLM` res-block, attention, FFN, or `LayerNorm` tensor
/// changes the fingerprint and a sweep state directory can NEVER silently mix checkpoints.
pub(super) fn fast_net_fingerprint(net: &FastNet) -> String {
    let mut h: u64 = lablife_core::FNV1A_64_OFFSET;
    for b in net.to_bytes() {
        h = lablife_core::fnv1a_64_mix(h, u64::from(b));
    }
    format!("{h:016x}")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct WalEntry {
    #[serde(default)]
    pub(super) wal_seq: u64,
    pub(super) batch_id: u64,
    pub(super) games_run: usize,
    pub(super) leaves_run: u64,
    pub(super) updated_cells: Vec<(String, BayesCellState)>,
}

fn truncate_wal(wal_path: &Path) -> Result<()> {
    if wal_path.exists() {
        let f = OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(wal_path)
            .with_context(|| format!("truncate bayes WAL {}", wal_path.display()))?;
        f.sync_data()
            .with_context(|| format!("fsync truncated bayes WAL {}", wal_path.display()))?;
    }
    Ok(())
}

/// Typed canonical semantic key (`semantic_cell_key(&axes, players, target)`) used to merge
/// duplicate legacy WAL cell entries instead of silently overwriting or splitting games.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CanonicalCellKey(String);

impl CanonicalCellKey {
    fn from_cell(cell: &BayesCellState) -> Self {
        Self(lablife_lab::surrogate::semantic_cell_key(
            &cell.axes,
            cell.acc.players,
            cell.acc.target,
        ))
    }
}

fn cell_total_games_rank(cell: &BayesCellState) -> (usize, usize) {
    (
        cell.acc.sym.games
            + cell.acc.ec.as_ref().map_or(0, |e| e.games)
            + cell.acc.cp.as_ref().map_or(0, |c| c.games),
        cell.var.pol0_by_deal.len(),
    )
}

pub(super) fn backfill_legacy_sd_or_draw(state: &mut BayesWorkerState) -> usize {
    let mut fixed = 0usize;
    for cell in state.cells.values_mut() {
        let sym = &mut cell.acc.sym;
        let min_union = sym.sd_sum.max(sym.draw_sum);
        if min_union > 0.0 && sym.sd_or_draw_sum + 0.5 < min_union {
            sym.sd_or_draw_sum = (sym.sd_sum + sym.draw_sum).min(sym.games as f32);
            fixed += 1;
        }
    }
    fixed
}

fn deduplicate_canonical_cells(state: &mut BayesWorkerState) -> usize {
    // Keep the richer duplicate rather than summing overlapping CRN deal prefixes (`0..min(n1, n2)`),
    // which would otherwise double-count identical deterministic CRN games as independent samples.
    let mut by_canonical: HashMap<CanonicalCellKey, String> =
        HashMap::with_capacity(state.cells.len());
    let mut drop_keys: Vec<String> = Vec::new();
    for (key, cell) in &state.cells {
        let ck = CanonicalCellKey::from_cell(cell);
        if let Some(prev_key) = by_canonical.get(&ck) {
            let prev_rank = state
                .cells
                .get(prev_key)
                .map_or((0, 0), cell_total_games_rank);
            if cell_total_games_rank(cell) > prev_rank {
                drop_keys.push(prev_key.clone());
                by_canonical.insert(ck, key.clone());
            } else {
                drop_keys.push(key.clone());
            }
        } else {
            by_canonical.insert(ck, key.clone());
        }
    }
    let dropped = drop_keys.len();
    for k in drop_keys {
        let _ = state.cells.remove(&k);
    }
    dropped
}

pub(super) fn load_worker_state(
    sidecar_path: &Path,
    wal_path: &Path,
    compact_replayed_wal: bool,
) -> Result<BayesWorkerState> {
    let mut state: BayesWorkerState =
        if sidecar_path.exists() && std::fs::metadata(sidecar_path).is_ok_and(|m| m.len() > 0) {
            let file = File::open(sidecar_path)
                .with_context(|| format!("open bayes sidecar {}", sidecar_path.display()))?;
            let reader = std::io::BufReader::with_capacity(1 << 20, file);
            serde_json::from_reader(reader)
                .with_context(|| format!("parse bayes sidecar {}", sidecar_path.display()))?
        } else {
            BayesWorkerState::default()
        };

    if wal_path.exists() {
        let raw_wal = std::fs::read_to_string(wal_path)
            .with_context(|| format!("read bayes WAL {}", wal_path.display()))?;
        let lines: Vec<&str> = raw_wal.split('\n').collect();
        let last_non_empty = lines.iter().rposition(|l| !l.trim().is_empty());
        let mut replayed = 0usize;
        let mut valid_byte_end = 0usize;
        let mut cur_offset = 0usize;
        let mut truncated_tail = false;
        for (line_idx, raw_line) in lines.iter().enumerate() {
            let line_bytes = raw_line.len() + usize::from(line_idx + 1 < lines.len());
            let trimmed = raw_line.trim();
            if trimmed.is_empty() {
                cur_offset += line_bytes;
                valid_byte_end = cur_offset;
                continue;
            }
            match serde_json::from_str::<WalEntry>(trimmed) {
                Ok(entry) => {
                    let should_replay = if entry.wal_seq > 0 {
                        entry.wal_seq > state.last_wal_seq
                    } else {
                        entry.batch_id > state.last_batch_id
                    };
                    if should_replay {
                        state.last_wal_seq = state.last_wal_seq.max(entry.wal_seq);
                        state.last_batch_id = state.last_batch_id.max(entry.batch_id);
                        state.total_games_run += entry.games_run as u64;
                        state.total_leaves_run += entry.leaves_run;
                        for (k, cell) in entry.updated_cells {
                            state.cells.insert(k, cell);
                        }
                        replayed += 1;
                    }
                    cur_offset += line_bytes;
                    valid_byte_end = cur_offset;
                }
                Err(e) if Some(line_idx) == last_non_empty => {
                    eprintln!(
                        "[bayes-worker] WARNING: recovering torn trailing WAL line {} in {} ({e}); truncating to byte {valid_byte_end}",
                        line_idx + 1,
                        wal_path.display(),
                    );
                    truncated_tail = true;
                    break;
                }
                Err(e) => {
                    bail!(
                        "failed to parse bayes WAL {} line {} (stale schema or corrupt mid-file WAL): {e}",
                        wal_path.display(),
                        line_idx + 1
                    );
                }
            }
        }
        if truncated_tail
            && compact_replayed_wal
            && let Ok(f) = OpenOptions::new().write(true).open(wal_path)
        {
            let _ = f.set_len(valid_byte_end as u64);
            let _ = f.sync_data();
        }
        if replayed > 0 && compact_replayed_wal {
            let dropped_dups = deduplicate_canonical_cells(&mut state);
            if dropped_dups > 0 {
                eprintln!(
                    "[bayes-worker] deduplicated {dropped_dups} duplicate legacy cell keys (kept richer CRN prefix)"
                );
            }
            let backfilled = backfill_legacy_sd_or_draw(&mut state);
            if backfilled > 0 {
                eprintln!(
                    "[bayes-worker] backfilled sd_or_draw_sum on {backfilled} legacy sidecar/WAL cells"
                );
            }
            eprintln!(
                "[bayes-worker] replayed {replayed} WAL batches (now at batch_id={}, {} cells)",
                state.last_batch_id,
                state.cells.len()
            );
            for cell in state.cells.values_mut() {
                cell.acc.prune_empty_accumulators();
            }
            flush_and_compact_state(sidecar_path, wal_path, &state);
        } else {
            for cell in state.cells.values_mut() {
                cell.acc.prune_empty_accumulators();
            }
            let _ = deduplicate_canonical_cells(&mut state);
            let _ = backfill_legacy_sd_or_draw(&mut state);
        }
    } else {
        for cell in state.cells.values_mut() {
            cell.acc.prune_empty_accumulators();
        }
        let _ = deduplicate_canonical_cells(&mut state);
        let _ = backfill_legacy_sd_or_draw(&mut state);
    }
    Ok(state)
}

pub(super) fn flush_and_compact_state(
    sidecar_path: &Path,
    wal_path: &Path,
    state: &BayesWorkerState,
) {
    match lablife_lab::atomic_io::atomic_write_json(sidecar_path, state, false) {
        Ok(()) => {
            if let Err(err) = truncate_wal(wal_path) {
                eprintln!(
                    "[bayes-worker] ERROR: failed to truncate WAL {}: {err:#}",
                    wal_path.display()
                );
            }
        }
        Err(err) => eprintln!(
            "[bayes-worker] ERROR: failed to compact sidecar {}: {err}",
            sidecar_path.display()
        ),
    }
}

pub(super) fn commit_batch_to_wal(
    state: &mut BayesWorkerState,
    wal_path: &Path,
    batch_id: u64,
    games_run: usize,
    leaves_run: u64,
    touched_keys: &mut Vec<String>,
) -> Result<()> {
    state.last_wal_seq += 1;
    let wal_seq = state.last_wal_seq;
    state.last_batch_id = batch_id.max(state.last_batch_id);
    state.total_games_run += games_run as u64;
    state.total_leaves_run += leaves_run;

    touched_keys.sort();
    touched_keys.dedup();
    let updated_cells: Vec<(String, BayesCellState)> = touched_keys
        .iter()
        .filter_map(|k| state.cells.get(k).map(|c| (k.clone(), c.clone())))
        .collect();
    append_wal_entry(
        wal_path,
        &WalEntry {
            wal_seq,
            batch_id,
            games_run,
            leaves_run,
            updated_cells,
        },
    )
}

pub(super) fn append_wal_entry(wal_path: &Path, entry: &WalEntry) -> Result<()> {
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(wal_path)
        .with_context(|| format!("open bayes WAL {} for append", wal_path.display()))?;
    let line = serde_json::to_string(entry).context("serialize WAL entry")?;
    writeln!(f, "{line}")
        .with_context(|| format!("write bayes WAL line to {}", wal_path.display()))?;
    f.sync_data()
        .with_context(|| format!("fsync bayes WAL {}", wal_path.display()))?;
    Ok(())
}

pub(super) fn build_cell_output(
    wave: u8,
    cell_key: &str,
    cell: &BayesCellState,
) -> Option<CellOutput> {
    if cell.acc.sym.games == 0 {
        return None;
    }
    let n_done = cell.acc.effective_games();
    let r_sym = cell.acc.sym.finalize();
    let r_ec = cell
        .acc
        .ec
        .as_ref()
        .filter(|a| a.games > 0)
        .map(ArenaMatchAccumulator::finalize);
    let r_cp = cell
        .acc
        .cp
        .as_ref()
        .filter(|a| a.games > 0)
        .map(ArenaMatchAccumulator::finalize);
    let r_mix = cell
        .acc
        .mix
        .as_ref()
        .filter(|a| a.games > 0)
        .map(ArenaMatchAccumulator::finalize);
    let row = build_rules_lab_row(
        wave,
        &cell.id,
        &cell.label,
        &cell.axes,
        cell.acc.players,
        cell.acc.target,
        n_done,
        r_sym,
        r_ec.as_ref(),
        r_cp.as_ref(),
        r_mix.as_ref(),
    );
    let uncertainty = build_uncertainty_summary(cell_key.to_string(), &cell.acc, &cell.var);
    Some(CellOutput {
        cell_key: cell_key.to_string(),
        row,
        uncertainty,
    })
}

/// Read-only inspection of persisted WAL cells (for dry-runs & parity benchmarks without touching Metal or WAL).
pub fn load_persisted_cells_readonly(
    state_dir: &Path,
    wave: u8,
) -> Result<(u64, u64, u64, Vec<CellOutput>)> {
    let sidecar_path = state_dir.join("bayes-cells.json");
    let wal_path = state_dir.join("bayes-wal.jsonl");
    let state = load_worker_state(&sidecar_path, &wal_path, false)?;
    let cells: Vec<CellOutput> = state
        .cells
        .iter()
        .filter_map(|(k, c)| build_cell_output(wave, k, c))
        .collect();
    Ok((
        state.last_batch_id,
        state.total_games_run,
        state.total_leaves_run,
        cells,
    ))
}
