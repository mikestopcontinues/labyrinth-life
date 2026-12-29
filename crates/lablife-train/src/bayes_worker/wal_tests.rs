use super::wal::{
    BayesCellState, BayesWorkerState, commit_batch_to_wal, fast_net_fingerprint,
    flush_and_compact_state, load_worker_state,
};
use super::*;
use crate::eval::ArenaMatchAccumulator;
use crate::rules_lab::{RawCellAccumulator, RulesLabAxes};
use lablife_ai::fast_net::FastNet;
use std::collections::BTreeMap;

fn sample_cell(id: &str, players: usize, target: i16, games: usize) -> BayesCellState {
    let mut cell = BayesCellState {
        id: id.to_owned(),
        label: id.to_owned(),
        axes: RulesLabAxes::default(),
        acc: RawCellAccumulator::new(id.to_owned(), players, target),
        var: CellVarStats::default(),
    };
    cell.acc.sym.games = games;
    cell
}

struct TestTempDir(std::path::PathBuf);

impl TestTempDir {
    fn new(prefix: &str) -> Self {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let base = std::env::temp_dir();
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        loop {
            let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let name = format!("{prefix}-{pid}-{nanos}-{seq}");
            let path = base.join(name);
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(err) => panic!("mkdir {}: {err}", path.display()),
            }
        }
    }
}

impl std::ops::Deref for TestTempDir {
    type Target = std::path::Path;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Drop for TestTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn out_of_order_finish_batch_across_compaction_recovers_both_batches() {
    let dir = TestTempDir::new("labyrinth_ooo_wal_seq_test");
    let sidecar = dir.join("bayes-cells.json");
    let wal = dir.join("bayes-wal.jsonl");

    // Start from baseline batch 100 compacted cleanly.
    let mut live_state = BayesWorkerState {
        checkpoint_hash: "test-hash".to_owned(),
        last_wal_seq: 100,
        last_batch_id: 100,
        total_games_run: 1000,
        total_leaves_run: 100_000,
        cells: BTreeMap::new(),
    };
    flush_and_compact_state(&sidecar, &wal, &live_state);

    // Batches 101 and 102 run concurrently; batch 102 finishes FIRST, then compaction runs!
    live_state.cells.insert(
        "cell-102|4p|t18".to_owned(),
        sample_cell("cell-102", 4, 18, 12),
    );
    let mut keys_102 = vec!["cell-102|4p|t18".to_owned()];
    commit_batch_to_wal(&mut live_state, &wal, 102, 12, 12_000, &mut keys_102)
        .expect("commit batch 102");
    assert_eq!(live_state.last_wal_seq, 101);
    assert_eq!(live_state.last_batch_id, 102);

    flush_and_compact_state(&sidecar, &wal, &live_state);

    // Batch 101 finishes AFTER batch 102 compacted (lower batch_id, higher wal_seq=102)!
    live_state.cells.insert(
        "cell-101|3p|t16".to_owned(),
        sample_cell("cell-101", 3, 16, 18),
    );
    let mut keys_101 = vec!["cell-101|3p|t16".to_owned()];
    commit_batch_to_wal(&mut live_state, &wal, 101, 18, 18_000, &mut keys_101)
        .expect("commit batch 101");
    assert_eq!(live_state.last_wal_seq, 102);
    assert_eq!(live_state.last_batch_id, 102);

    // Simulate process crash before next compaction and reload from sidecar + WAL:
    // BOTH batch 102 (in sidecar) AND batch 101 (in WAL) must be present!
    let recovered = load_worker_state(&sidecar, &wal, true).expect("recover state");
    assert_eq!(recovered.last_wal_seq, 102);
    assert_eq!(recovered.last_batch_id, 102);
    assert_eq!(recovered.total_games_run, 1030);
    assert_eq!(recovered.total_leaves_run, 130_000);
    assert_eq!(
        recovered
            .cells
            .get("cell-102|4p|t18")
            .expect("batch 102 cell recovered")
            .acc
            .sym
            .games,
        12
    );
    assert_eq!(
        recovered
            .cells
            .get("cell-101|3p|t16")
            .expect("out-of-order batch 101 cell recovered")
            .acc
            .sym
            .games,
        18
    );
}

#[test]
fn out_of_order_uncompacted_wal_entries_both_replay_cleanly() {
    let dir = TestTempDir::new("labyrinth_ooo_wal_uncompacted_test");
    let sidecar = dir.join("bayes-cells.json");
    let wal = dir.join("bayes-wal.jsonl");

    let mut live_state = BayesWorkerState {
        checkpoint_hash: "test-hash".to_owned(),
        last_wal_seq: 0,
        last_batch_id: 50,
        total_games_run: 500,
        total_leaves_run: 50_000,
        cells: BTreeMap::new(),
    };
    flush_and_compact_state(&sidecar, &wal, &live_state);

    // Without any intermediate compaction, batch 52 appends before batch 51.
    live_state.cells.insert(
        "cell-52|2p|t22".to_owned(),
        sample_cell("cell-52", 2, 22, 10),
    );
    let mut keys_52 = vec!["cell-52|2p|t22".to_owned()];
    commit_batch_to_wal(&mut live_state, &wal, 52, 10, 5_000, &mut keys_52)
        .expect("commit batch 52");

    live_state.cells.insert(
        "cell-51|5p|t14".to_owned(),
        sample_cell("cell-51", 5, 14, 15),
    );
    let mut keys_51 = vec!["cell-51|5p|t14".to_owned()];
    commit_batch_to_wal(&mut live_state, &wal, 51, 15, 7_500, &mut keys_51)
        .expect("commit batch 51");

    let recovered = load_worker_state(&sidecar, &wal, false).expect("recover state");
    assert_eq!(recovered.last_wal_seq, 2);
    assert_eq!(recovered.last_batch_id, 52);
    assert_eq!(recovered.total_games_run, 525);
    assert!(recovered.cells.contains_key("cell-52|2p|t22"));
    assert!(recovered.cells.contains_key("cell-51|5p|t14"));
}

#[test]
fn fast_net_fingerprint_changes_when_res_block_or_attention_weights_mutate() {
    let base = FastNet::deterministic_random(12345);
    let base_fp = fast_net_fingerprint(&base);
    assert_eq!(base_fp, fast_net_fingerprint(&base));
    assert_eq!(base_fp.len(), 16);

    // Mutate a deep res_block weight (previously omitted by partial 5-tensor hash!)
    let mut mutated_rb = base.clone();
    mutated_rb.res_blocks[3].fc1.w_t[42] += 0.25;
    assert_ne!(
        fast_net_fingerprint(&mutated_rb),
        base_fp,
        "mutating res_blocks[3].fc1 weight must change fast_net_fingerprint"
    );

    // Also verify FiLM, attention, and LayerNorm changes are detected!
    let mut mutated_film = base.clone();
    mutated_film.res_blocks[5].film_fc.w_t[0] += 0.25;
    assert_ne!(fast_net_fingerprint(&mutated_film), base_fp);

    let mut mutated_attn = base.clone();
    mutated_attn.attn_qkv.w_t[7] += 0.25;
    assert_ne!(fast_net_fingerprint(&mutated_attn), base_fp);

    let mut mutated_ln = base;
    mutated_ln.act_ffn_ln.gamma[1] += 0.25;
    assert_ne!(fast_net_fingerprint(&mutated_ln), base_fp);
}

#[test]
fn sparse_raw_cell_accumulator_omits_empty_matches_and_prunes_legacy_sidecars() {
    let dir = TestTempDir::new("ll-sparse-sidecar");
    let sidecar = dir.join("bayes-cells.json");
    let wal = dir.join("bayes-wal.jsonl");

    // Fresh 2P Sym-only scout cell must serialize WITHOUT `ec`, `cp`, `mix`, or empty `var` fields.
    let mut fresh = BayesCellState {
        id: "cfg-2p-scout".to_owned(),
        label: "cfg-2p-scout".to_owned(),
        axes: RulesLabAxes {
            board: "open".to_owned(),
            turn_order: "choice".to_owned(),
            hazards: "physical-only".to_owned(),
            void_rule: "optional-swap".to_owned(),
            hazard_move: "ricochet".to_owned(),
            luck: "draw2-keep3".to_owned(),
            sanctuary_slot: "none".to_owned(),
            sanctuary_mode: "none".to_owned(),
            command: "canon5".to_owned(),
            know_how_override: "remove-only".to_owned(),
            deck_exhaustion: "reshuffle".to_owned(),
            target_offset: 0,
            rules_weight: 0,
            ..Default::default()
        },
        acc: RawCellAccumulator::new("cfg-2p-scout".to_owned(), 2, 26),
        var: CellVarStats::default(),
    };
    fresh.acc.sym.games = 3;
    fresh.var.sym_turns.push(36.0);
    let sparse_json = serde_json::to_string(&fresh).expect("serialize sparse");
    assert!(!sparse_json.contains("\"ec\""));
    assert!(!sparse_json.contains("\"cp\""));
    assert!(!sparse_json.contains("\"mix\""));
    assert!(!sparse_json.contains("\"ec_gap_blocks\""));
    assert!(!sparse_json.contains("\"pol0_by_deal\""));

    // Legacy sidecar with zero-game `ec`/`cp` accumulators must deserialize cleanly,
    // prune empty accumulators in RAM, and shrink dramatically on re-serialization.
    let mut legacy = fresh.clone();
    legacy.acc.ec = Some(ArenaMatchAccumulator::new(2));
    legacy.acc.cp = Some(ArenaMatchAccumulator::new(2));
    let mut legacy_val = serde_json::to_value(&legacy).expect("to_value");
    legacy_val["acc"]["ec"] =
        serde_json::to_value(ArenaMatchAccumulator::new(2)).expect("ec value");
    legacy_val["acc"]["cp"] =
        serde_json::to_value(ArenaMatchAccumulator::new(2)).expect("cp value");
    let legacy_state = serde_json::json!({
        "last_batch_id": 5,
        "total_games_run": 3,
        "total_leaves_run": 100,
        "checkpoint_hash": "test-hash",
        "cells": { "k1": legacy_val }
    });
    let legacy_str = serde_json::to_string(&legacy_state).expect("legacy json");
    std::fs::write(&sidecar, &legacy_str).expect("write legacy sidecar");

    let loaded = load_worker_state(&sidecar, &wal, false).expect("load legacy sidecar");
    let loaded_cell = loaded.cells.get("k1").expect("loaded cell");
    assert_eq!(loaded_cell.acc.sym.games, 3);
    assert!(loaded_cell.acc.ec.is_none());
    assert!(loaded_cell.acc.cp.is_none());
    assert!(loaded_cell.acc.mix.is_none());

    let compacted_str = serde_json::to_string(&loaded).expect("compacted json");
    assert!(
        compacted_str.len() * 2 < legacy_str.len(),
        "expected >2x shrinkage for 2P Sym-only scout (legacy={}, compacted={})",
        legacy_str.len(),
        compacted_str.len()
    );
}
