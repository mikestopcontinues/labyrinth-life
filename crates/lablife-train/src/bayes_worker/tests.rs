use super::moments::build_uncertainty_summary;
use super::protocol::RollingRateTracker;
use super::wal::{
    BayesCellState, BayesWorkerState, WalEntry, append_wal_entry, backfill_legacy_sd_or_draw,
    load_worker_state,
};
use super::*;
use crate::rules_lab::{
    RawCellAccumulator, RulesLabAxes, build_rules_lab_row, count_rules_weight,
    try_build_ruleset_from_axes,
};
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::time::Instant;

#[test]
fn interleaved_6p_3game_block_covers_all_6_seats_for_every_tier() {
    // Agents: [E, C, P, E, C, P] -> tiers [0, 1, 2, 0, 1, 2]
    let tiers = [0usize, 1, 2, 0, 1, 2];
    for block in 0..4usize {
        let mut seen_seats = [[false; 6]; 3];
        for offset in 0..3usize {
            let g = block * 3 + offset;
            let rot = g % 6;
            assert_eq!(g / 3, block);
            #[allow(clippy::needless_range_loop)]
            for seat in 0..6usize {
                let orig_agent = (seat + rot) % 6;
                let tier = tiers[orig_agent];
                assert!(
                    !seen_seats[tier][seat],
                    "tier {tier} played seat {seat} twice in 3-game block {block}"
                );
                seen_seats[tier][seat] = true;
            }
        }
        for (tier, seats) in seen_seats.iter().enumerate() {
            assert!(
                seats.iter().all(|&x| x),
                "tier {tier} missed a seat in 3-game block {block}: {seats:?}"
            );
        }
    }
}

#[test]
fn running_moments_and_block_sizes_are_exact() {
    let mut rm = RunningMoments::default();
    for x in [2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0] {
        rm.push(x);
    }
    // Sample variance = 32 / 7 = 4.57142857...
    let var = rm.sample_variance().expect("var");
    assert!((var - 32.0 / 7.0).abs() < 1e-12);
    let se = rm.se().expect("se");
    assert!((se - (32.0 / 56.0_f64).sqrt()).abs() < 1e-12);

    for p in 2..=6 {
        let bsz = block_size_for_players(p);
        let dup = dup_deal_len_for_players(p);
        assert_eq!(
            bsz % p,
            0,
            "block_size({p})={bsz} must divide evenly by {p}"
        );
        assert_eq!(
            bsz % dup,
            0,
            "block_size({p})={bsz} must divide evenly by dup_deal_len({p})={dup}"
        );
    }
}

#[test]
fn rolling_rate_tracker_handles_overlap_idle_pause_and_empty_batches() {
    use std::time::Duration;

    let t0 = Instant::now();
    let mut rt = RollingRateTracker::default();

    // Pipelined Batch 1 & Batch 2 overlap: Batch 1 finishes at +20s, Batch 2 finishes at +20.5s.
    rt.on_submit(t0, true);
    rt.on_submit(t0 + Duration::from_secs(1), true);
    let (w1, _, gps1, eps1, ab1) = rt.on_finish(
        t0 + Duration::from_secs(20),
        t0,
        true,
        3000,
        10_000_000,
        10_000,
    );
    assert!((w1 - 20.0).abs() < 1e-6);
    assert!((gps1 - 150.0).abs() < 1e-3);
    assert!((eps1 - 500_000.0).abs() < 1.0);
    assert!((ab1 - 1000.0).abs() < 1e-3);

    let (w2, win2, gps2, eps2, ab2) = rt.on_finish(
        t0 + Duration::from_millis(20_500),
        t0 + Duration::from_secs(1),
        true,
        3000,
        250_000,
        250,
    );
    assert!((w2 - 0.5).abs() < 1e-6);
    assert!((win2 - 20.5).abs() < 1e-6);
    // Combined window: 6000 games / 20.5s ~= 292.68 g/s (NO 6000 g/s sawtooth!)
    assert!((gps2 - 6000.0 / 20.5).abs() < 1e-2);
    assert!((eps2 - 10_250_000.0 / 20.5).abs() < 10.0);
    assert!((ab2 - 1000.0).abs() < 1e-3);

    // Empty 0-game batch must NOT perturb rolling rates or active batch tracking!
    let t_empty = t0 + Duration::from_secs(22);
    rt.on_submit(t_empty, false);
    let (_, win_e, gps_e, eps_e, ab_e) = rt.on_finish(t_empty, t_empty, false, 0, 0, 0);
    assert!((win_e - win2).abs() < 1e-9);
    assert!((gps_e - gps2).abs() < 1e-9);
    assert!((eps_e - eps2).abs() < 1e-9);
    assert!((ab_e - ab2).abs() < 1e-9);

    // Long idle pause (>= 30s) resets stale history and NEVER includes idle sleep in wall_sec!
    let t_resume = t0 + Duration::from_secs(600);
    rt.on_submit(t_resume, true);
    let (w3, win3, gps3, eps3, _) = rt.on_finish(
        t_resume + Duration::from_secs(10),
        t_resume,
        true,
        2000,
        4_000_000,
        4_000,
    );
    assert!(
        (w3 - 10.0).abs() < 1e-6,
        "idle sleep must not leak into wall_sec"
    );
    assert!(
        (win3 - 10.0).abs() < 1e-6,
        "stale pre-pause window must reset"
    );
    assert!((gps3 - 200.0).abs() < 1e-3);
    assert!((eps3 - 400_000.0).abs() < 1.0);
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
fn load_persisted_cells_readonly_never_mutates_sidecar_or_wal() {
    let dir = TestTempDir::new("labyrinth_readonly_wal_test");
    let sidecar = dir.join("bayes-cells.json");
    let wal = dir.join("bayes-wal.jsonl");

    let init_state = BayesWorkerState {
        checkpoint_hash: String::new(),
        last_wal_seq: 0,
        last_batch_id: 1,
        total_games_run: 10,
        total_leaves_run: 1000,
        cells: BTreeMap::new(),
    };
    lablife_lab::atomic_io::atomic_write_json(&sidecar, &init_state, false).expect("write sidecar");
    append_wal_entry(
        &wal,
        &WalEntry {
            wal_seq: 0,
            batch_id: 2,
            games_run: 25,
            leaves_run: 2500,
            updated_cells: Vec::new(),
        },
    )
    .expect("append wal entry");

    let sidecar_before = std::fs::read_to_string(&sidecar).expect("read sidecar");
    let wal_before = std::fs::read_to_string(&wal).expect("read wal");

    let (batch_id, total_games, total_leaves, _) =
        load_persisted_cells_readonly(&dir, 9).expect("load persisted readonly");
    assert_eq!(batch_id, 2);
    assert_eq!(total_games, 35);
    assert_eq!(total_leaves, 3500);

    // CRITICAL: sidecar & WAL must remain byte-for-byte untouched!
    assert_eq!(
        std::fs::read_to_string(&sidecar).expect("read sidecar"),
        sidecar_before
    );
    assert_eq!(std::fs::read_to_string(&wal).expect("read wal"), wal_before);
}

#[test]
fn sweep_config_validation_and_neyman_sym_games_denominator() {
    use lablife_lab::surrogate::{
        CartesianSpace, SweepAxesConfig, SweepConfig, SweepConstraints, SweepSamplerConfig,
        TargetRangeConfig, cell_to_metrics,
    };

    let base_cfg = SweepConfig {
        schema_version: 1,
        updated_at: "2026-12-22T00:00:00Z".to_owned(),
        updated_by: None,
        axes: SweepAxesConfig {
            board: vec!["open".to_owned()],
            turn_order: vec!["choice".to_owned()],
            hazards: vec!["physical-only".to_owned()],
            void_rule: vec!["optional-swap".to_owned()],
            hazard_move: vec!["ricochet".to_owned()],
            luck: vec!["draw2-keep3".to_owned()],
            sanctuary_slot: vec!["deviance".to_owned()],
            sanctuary_mode: vec!["perim-inhab".to_owned()],
            know_how_override: vec!["remove-only".to_owned()],
            command: vec!["canon5".to_owned()],
            deck_exhaustion: vec!["reshuffle-sd".to_owned()],
            ..Default::default()
        },
        target_ladders: Vec::new(),
        target_range: TargetRangeConfig::default(),
        constraints: SweepConstraints {
            require_coherent: true,
        },
        sampler: SweepSamplerConfig {
            max_cell_n: 60,
            frontier_alpha: 0.45,
            open_weight: 0.5,
            batch_games: 1000,
        },
    };
    assert!(CartesianSpace::from_sweep_config(base_cfg.clone()).is_ok());

    let mut bad_cfg = base_cfg.clone();
    bad_cfg.axes.sanctuary_slot = vec!["typo-slot".to_owned()];
    assert!(
        CartesianSpace::from_sweep_config(bad_cfg).is_err(),
        "unknown sanctuary_slot must fail closed"
    );

    let mut bad_mode = base_cfg.clone();
    bad_mode.axes.sanctuary_mode = vec!["none".to_owned()];
    assert!(
        CartesianSpace::from_sweep_config(bad_mode).is_err(),
        "sanctuary_mode=none with active sanctuary_slot must fail closed"
    );

    let mut bad_cmd = base_cfg;
    bad_cmd.axes.command = vec!["canon99".to_owned()];
    assert!(
        CartesianSpace::from_sweep_config(bad_cmd).is_err(),
        "unknown command must fail closed"
    );

    // Verify cell_to_metrics uses `sym_games` (72) rather than `games_per_match` (120)
    // when subtracting null binomial seat SE under Phase 3 Neyman tapering!
    let mut axes = RulesLabAxes {
        board: "open".to_owned(),
        turn_order: "choice".to_owned(),
        hazards: "physical-only".to_owned(),
        void_rule: "optional-swap".to_owned(),
        hazard_move: "ricochet".to_owned(),
        luck: "draw2-keep3".to_owned(),
        sanctuary_slot: "deviance".to_owned(),
        sanctuary_mode: "perim-inhab".to_owned(),
        command: "canon5".to_owned(),
        know_how_override: "remove-only".to_owned(),
        deck_exhaustion: "reshuffle-sd".to_owned(),
        target_offset: 0,
        rules_weight: 0,
        ..Default::default()
    };
    axes.rules_weight = count_rules_weight(&axes);
    assert!(try_build_ruleset_from_axes(&axes).is_ok());

    let mut acc = RawCellAccumulator::new("test-ney".to_owned(), 4, 18);
    acc.sym.games = 72;
    acc.sym.total_phys_wins = vec![25.0, 15.0, 16.0, 16.0];
    let mut r_sym = acc.sym.finalize();
    r_sym.games = 72;
    let row = build_rules_lab_row(
        9, "test-ney", "test-ney", &axes, 4, 18, 120, r_sym, None, None, None,
    );
    let m_72 = cell_to_metrics(&row, 72, None);
    let m_120 = cell_to_metrics(&row, 120, None);
    // Larger null SE at sym_n=72 subtracts more noise than at 120 -> smaller shrunk seat skew!
    assert!(
        m_72[14] < m_120[14],
        "expected sym_n=72 shrunk seat skew ({}) < n=120 ({})",
        m_72[14],
        m_120[14]
    );
}

#[test]
fn wal_recovery_truncates_torn_trailing_line_and_merges_canonical_duplicates() {
    let dir = TestTempDir::new("ll-bayes-wal-crash-test");
    let sidecar = dir.join("bayes-state.json");
    let wal = dir.join("bayes-wal.jsonl");

    let axes_a = RulesLabAxes {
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
        ..Default::default()
    };
    let mut axes_b = axes_a.clone();
    axes_b.deck_exhaustion = String::new(); // canonically identical to "reshuffle"!

    let mut cell_a = BayesCellState {
        id: "legacy-a".to_owned(),
        label: "a".to_owned(),
        axes: axes_a,
        acc: RawCellAccumulator::new("legacy-a".to_owned(), 4, 18),
        var: CellVarStats::default(),
    };
    cell_a.acc.sym.games = 8;
    cell_a.var.sym_turns.push(40.0);
    cell_a.var.sym_turns.push(44.0);

    let mut cell_b = BayesCellState {
        id: "legacy-b".to_owned(),
        label: "b".to_owned(),
        axes: axes_b,
        acc: RawCellAccumulator::new("legacy-b".to_owned(), 4, 18),
        var: CellVarStats::default(),
    };
    cell_b.acc.sym.games = 12;
    cell_b.var.sym_turns.push(42.0);

    let mut init_cells = BTreeMap::new();
    init_cells.insert("legacy-a|4p|t18".to_owned(), cell_a);
    let init_state = BayesWorkerState {
        checkpoint_hash: "test-hash".to_owned(),
        last_wal_seq: 0,
        last_batch_id: 1,
        total_games_run: 8,
        total_leaves_run: 800,
        cells: init_cells,
    };
    lablife_lab::atomic_io::atomic_write_json(&sidecar, &init_state, false).expect("write sidecar");
    append_wal_entry(
        &wal,
        &WalEntry {
            wal_seq: 0,
            batch_id: 2,
            games_run: 12,
            leaves_run: 1200,
            updated_cells: vec![("legacy-b|4p|t18".to_owned(), cell_b)],
        },
    )
    .expect("append wal entry");
    // Simulate mid-write power loss: append a truncated trailing JSON line to the WAL!
    {
        let mut f = OpenOptions::new()
            .append(true)
            .open(&wal)
            .expect("open wal");
        f.write_all(b"{\"batch_id\":3,\"games_run\":10,\"leaves_run\":")
            .expect("write torn tail");
    }

    let recovered = load_worker_state(&sidecar, &wal, true).expect("recover worker state");
    assert_eq!(recovered.last_batch_id, 2);
    assert_eq!(recovered.total_games_run, 20);
    assert_eq!(
        recovered.cells.len(),
        1,
        "canonically identical legacy keys must deduplicate rather than double-count CRN deals"
    );
    let kept = recovered.cells.values().next().expect("kept cell");
    assert_eq!(kept.acc.sym.games, 12);
    assert_eq!(kept.var.sym_turns.count, 1);
}

#[test]
fn legacy_sd_or_draw_backfill_prevents_partial_undercount_after_incremental_batch() {
    let mut state = BayesWorkerState::default();
    let mut cell = BayesCellState {
        id: "v10-legacy-sd".to_owned(),
        label: "legacy-sd".to_owned(),
        axes: RulesLabAxes::default(),
        acc: RawCellAccumulator::new("v10-legacy-sd".to_owned(), 4, 24),
        var: CellVarStats::default(),
    };
    cell.acc.sym.games = 24;
    cell.acc.sym.sd_sum = 5.0;
    cell.acc.sym.draw_sum = 2.0;
    cell.acc.sym.sd_or_draw_sum = 0.0; // legacy pre-Wave-1 sidecar
    // Even BEFORE backfill, a partial increment (e.g., 1 new SD) must NOT collapse to Some(1)
    let mut partial_cell = cell.clone();
    partial_cell.acc.sym.games += 12;
    partial_cell.acc.sym.sd_sum += 1.0;
    partial_cell.acc.sym.sd_or_draw_sum += 1.0;
    let unc_partial =
        build_uncertainty_summary("k1".to_owned(), &partial_cell.acc, &partial_cell.var);
    assert_eq!(
        unc_partial.sd_or_draw_count, None,
        "partial sd_or_draw_sum < max(sd_sum, draw_sum) must fall back to None"
    );

    state.cells.insert("k1".to_owned(), cell);
    let fixed = backfill_legacy_sd_or_draw(&mut state);
    assert_eq!(fixed, 1);
    let c = state.cells.get_mut("k1").expect("cell");
    assert!((c.acc.sym.sd_or_draw_sum - 7.0).abs() < 1e-6);
    // After an incremental batch with 1 new SD, union count preserves historical 7 + 1 = 8!
    c.acc.sym.games += 12;
    c.acc.sym.sd_sum += 1.0;
    c.acc.sym.sd_or_draw_sum += 1.0;
    let unc = build_uncertainty_summary("k1".to_owned(), &c.acc, &c.var);
    assert_eq!(unc.sd_or_draw_count, Some(8));
}

#[test]
fn duplicate_deal_seat_rotation_is_perfectly_balanced_for_2p_through_6p() {
    for p in 2usize..=6usize {
        let bsz = block_size_for_players(p);
        if p == 2 {
            let mut counts = [[0usize; 2]; 2]; // [tier][seat]
            for gi in 0..bsz {
                for (s, seat_counts) in counts.iter_mut().enumerate() {
                    let tier = usize::from((gi + s) % 2 == 0);
                    seat_counts[tier] += 1;
                }
            }
            assert_eq!(counts[0][0], counts[1][0]);
            assert_eq!(counts[0][1], counts[1][1]);
        } else {
            let mut seat_tier = vec![[0usize; 3]; p]; // [seat][E=0, C=1, P=2]
            let base_tiers: Vec<usize> = match p {
                3 => vec![0, 1, 2],
                4 => vec![0, 1, 1, 2],
                5 => vec![0, 1, 1, 2, 2],
                _ => vec![0, 1, 2, 0, 1, 2],
            };
            for gi in 0..bsz {
                let shift = gi % p;
                for seat in 0..p {
                    let tier = base_tiers[(seat + p - shift) % p];
                    seat_tier[seat][tier] += 1;
                }
            }
            for tier in 0..3 {
                let first = seat_tier[0][tier];
                for (seat, st) in seat_tier.iter().enumerate() {
                    assert_eq!(
                        st[tier], first,
                        "p={p} seat={seat} tier={tier} imbalanced across block_size={bsz}"
                    );
                }
            }
        }
    }
}

proptest::proptest! {
    #[test]
    fn running_moments_merge_matches_sequential_push(
        xs in proptest::collection::vec(-100.0f64..100.0f64, 1..25),
        ys in proptest::collection::vec(-100.0f64..100.0f64, 1..25),
    ) {
        let mut a = RunningMoments::default();
        let mut b = RunningMoments::default();
        let mut seq = RunningMoments::default();
        for &x in &xs {
            a.push(x);
            seq.push(x);
        }
        for &y in &ys {
            b.push(y);
            seq.push(y);
        }
        a.merge_from(&b);
        proptest::prop_assert_eq!(a.count, seq.count);
        proptest::prop_assert!((a.sum - seq.sum).abs() < 1e-9);
        proptest::prop_assert!((a.sum_sq - seq.sum_sq).abs() < 1e-7);
        if let (Some(va), Some(vs)) = (a.sample_variance(), seq.sample_variance()) {
            proptest::prop_assert!((va - vs).abs() < 1e-7);
        }
    }
}
