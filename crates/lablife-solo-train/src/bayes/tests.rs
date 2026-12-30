#![allow(clippy::expect_used, clippy::panic)]

use super::eval_cell::{estimate_obs_se, extra_rules_count_for_config};
use super::snapshot::reconstruct_from_snapshot;
use super::space::{
    MODE_PATRON_TOUR, MODE_SHADOW_HUNT, MODE_THE_OTHER_YOU, MODE_USURPERS_WAKE,
    build_solo_multi_mode_space, cell_to_solo_config,
};
use super::space_map::{crowned_v7_anchor_configs, solo_config_to_cell};
use super::status::{BayesStatusSnapshot, status_path_for_db};
use super::{BayesExploreArgs, run_bayes_explore};
use lablife_lab::surrogate::EvalFidelity;
use lablife_solo::config::{DefenseSlot, ErosionRule, SoloConfig};
use lablife_solo_ai::{SOLO_ENCODER_HASH, encode_solo_rule_features};
use lablife_store::solo::{SoloSqliteReader, SoloSqliteWriter};
use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

const EXPECTED_CROWNED_ARCH_INDICES: [usize; 4] = [0, 1, 4, 7];

#[test]
fn space_counts_validation_no_rule_collisions_and_encoder_hash() {
    assert_eq!(SOLO_ENCODER_HASH, 0xe2b9_57c3_8b25_e161);
    let space = build_solo_multi_mode_space().expect("build 4-mode space");
    assert_eq!(space.mode_count(), 4);

    let mode_ids: Vec<&str> = (0..space.mode_count())
        .map(|i| space.mode_id(i).expect("mode_id"))
        .collect();
    assert_eq!(
        mode_ids,
        vec![
            MODE_SHADOW_HUNT,
            MODE_USURPERS_WAKE,
            MODE_THE_OTHER_YOU,
            MODE_PATRON_TOUR,
        ]
    );

    let cells = space.enumerate_coherent_cells();
    assert!(
        (1_000..=6_000).contains(&cells.len()),
        "expected 1,000..=6,000 coherent cells, got {}",
        cells.len()
    );

    let per_mode: Vec<usize> = (0..4)
        .map(|i| space.enumerate_mode_cells(i).len())
        .collect();
    assert_eq!(per_mode, vec![1_152, 864, 1_080, 1_152]);
    assert_eq!(cells.len(), 4_248);

    let mut seen_config_ids = HashSet::with_capacity(cells.len());
    let mut seen_rule_vecs: HashSet<Vec<u32>> = HashSet::with_capacity(cells.len());
    let mut seen_arch_indices = HashSet::new();

    for cell in cells {
        let cfg = cell_to_solo_config(&space, cell).expect("decode cell");
        cfg.validate().expect("validate decoded SoloConfig");
        let raw_feats = encode_solo_rule_features(&cfg);
        let one_hot_idx: Vec<usize> = raw_feats[..8]
            .iter()
            .enumerate()
            .filter_map(|(i, &v)| (v > 0.5).then_some(i))
            .collect();
        assert_eq!(
            one_hot_idx.len(),
            1,
            "expected 1 active arch slot for {}",
            cfg.label
        );
        seen_arch_indices.insert(one_hot_idx[0]);

        let rt = solo_config_to_cell(&space, &cfg).expect("round-trip cell");
        assert_eq!(rt, cell, "round-trip mismatch for {}", cfg.label);
        assert!(
            seen_config_ids.insert(cfg.config_id()),
            "duplicate config_id for {}",
            cfg.label
        );

        let feats: Vec<u32> = raw_feats.into_iter().map(f32::to_bits).collect();
        assert!(
            seen_rule_vecs.insert(feats),
            "rule encoder collision on {}",
            cfg.label
        );
    }

    let mut arch_sorted: Vec<usize> = seen_arch_indices.into_iter().collect();
    arch_sorted.sort_unstable();
    assert_eq!(arch_sorted, EXPECTED_CROWNED_ARCH_INDICES);
}

#[test]
fn all_crowned_v7_anchors_round_trip_in_space() {
    let space = build_solo_multi_mode_space().expect("build 4-mode space");
    let anchors = crowned_v7_anchor_configs();
    assert_eq!(anchors.len(), 5, "expected 5 crowned v7 anchor configs");

    for anchor in anchors {
        let cell = solo_config_to_cell(&space, &anchor)
            .unwrap_or_else(|| panic!("anchor `{}` missing from factor space", anchor.label));
        let mut decoded = cell_to_solo_config(&space, cell).expect("decode anchor cell");
        decoded.label.clone_from(&anchor.label);
        assert_eq!(
            decoded.config_id(),
            anchor.config_id(),
            "anchor `{}` config_id mismatch after round-trip",
            anchor.label
        );
    }
}

#[test]
fn extra_rules_count_and_se_sanity() {
    let mut cfg = SoloConfig::shadow_hunt_baseline();
    cfg.common.erosion = ErosionRule::None;
    cfg.common.restless_labyrinth = false;
    cfg.common.defense_slot = DefenseSlot::KnowHow;
    assert_eq!(extra_rules_count_for_config(&cfg), 0);

    cfg.common.erosion = ErosionRule::WakeCollapse;
    cfg.common.restless_labyrinth = true;
    cfg.common.defense_slot = DefenseSlot::Sanctuary;
    assert_eq!(extra_rules_count_for_config(&cfg), 3);

    let (scr_s, scr_a) = estimate_obs_se(EvalFidelity::Screen, 0.5, 24);
    let (hi_s, hi_a) = estimate_obs_se(EvalFidelity::High, 0.5, 64);
    assert!(scr_s > hi_s && hi_s > 0.0 && scr_s.is_finite());
    assert!(scr_a > hi_a && hi_a > 0.0 && scr_a.is_finite());
}

#[tokio::test]
async fn bayes_explore_two_mini_batches_resume_and_status_sidecar() {
    let t0 = Instant::now();
    let dir = tempfile::Builder::new()
        .prefix("lablife-solo-bayes-smoke-")
        .tempdir()
        .expect("tempdir");
    let db_path = dir.path().join("solo-bayes.sqlite");
    let stop = AtomicBool::new(false);

    let mut args = BayesExploreArgs::with_defaults(db_path.clone(), None);
    args.threads = 4;
    args.batches = 1;
    args.screen_budget = 4;
    args.promote_budget = 2;
    args.min_per_mode_screen = 1;
    args.min_pairs_per_mode = 1;
    args.screen_games = 2;
    args.promote_games = 2;
    args.oracle_games = 2;
    args.seed = 42;

    let st1 = run_bayes_explore(args.clone(), &stop)
        .await
        .expect("batch 1")
        .expect("batch 1 status");
    assert_eq!(st1.iteration, 1);
    assert_eq!(st1.total_coherent_cells, 4_248);
    assert!(st1.run_id.starts_with("bayes-explore"));
    assert!(!st1.pareto_frontier.is_empty());
    assert!(st1.portfolio.is_some());
    let screened_1: usize = st1.modes.iter().map(|m| m.screened).sum();
    let promoted_1: usize = st1.modes.iter().map(|m| m.promoted).sum();
    assert_eq!(screened_1, 4);
    assert_eq!(promoted_1, 2);

    // Resume into the same SQLite DB for batch 2 and verify run_id reuse & growth.
    let st2 = run_bayes_explore(args.clone(), &stop)
        .await
        .expect("batch 2 resume")
        .expect("batch 2 status");
    assert_eq!(st2.run_id, st1.run_id, "resume must preserve run_id");
    let screened_2: usize = st2.modes.iter().map(|m| m.screened).sum();
    let promoted_2: usize = st2.modes.iter().map(|m| m.promoted).sum();
    assert!(
        screened_2 > screened_1,
        "expected screened growth {screened_1} -> {screened_2}"
    );
    assert!(
        promoted_2 > promoted_1,
        "expected promoted growth {promoted_1} -> {promoted_2}"
    );

    let status_file = status_path_for_db(&db_path);
    assert!(status_file.exists(), "solo-bayes-status.json must exist");
    let parsed: BayesStatusSnapshot =
        serde_json::from_str(&std::fs::read_to_string(&status_file).expect("read status"))
            .expect("parse status json");
    assert_eq!(parsed.run_id, st2.run_id);

    // Inspect persisted SQLite snapshot directly: Screen (`clb32`), High (`exp128`/`orc128`), ablations.
    let writer = SoloSqliteWriter::open(&db_path).await.expect("reopen db");
    let snap = {
        let mut conn = writer.pool().acquire().await.expect("acquire conn");
        SoloSqliteReader::read_dataset_snapshot(&mut conn)
            .await
            .expect("read snapshot")
    };
    writer.close(false).await;

    let tiers: HashSet<&str> = snap.evals.iter().map(|e| e.agent_tier.as_str()).collect();
    assert!(tiers.contains("rnd"));
    assert!(tiers.contains("grd"));
    assert!(tiers.contains("clb32"));
    assert!(tiers.contains("exp128"));
    assert!(tiers.contains("orc128"));
    assert!(!snap.ablations.is_empty(), "expected paired CRN ablations");

    // Confirm resume reconstruction emits paired Screen + High observations with distinct scores.
    let space = build_solo_multi_mode_space().expect("space");
    let (obs, records) = reconstruct_from_snapshot(
        &space,
        &snap.configs,
        &snap.evals,
        args.base_mp_bgg,
        args.solo_voter_share,
    )
    .expect("reconstruct");
    let n_scr = obs
        .iter()
        .filter(|o| o.fidelity == EvalFidelity::Screen)
        .count();
    let n_hi = obs
        .iter()
        .filter(|o| o.fidelity == EvalFidelity::High)
        .count();
    assert_eq!(n_scr, screened_2);
    assert_eq!(n_hi, promoted_2);
    assert_eq!(records.len(), screened_2);

    let elapsed = t0.elapsed();
    assert!(
        elapsed.as_secs() < 30,
        "2 mini batches took {:.1}s",
        elapsed.as_secs_f32()
    );
}
