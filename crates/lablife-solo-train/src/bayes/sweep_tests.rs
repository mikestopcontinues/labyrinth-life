#![allow(clippy::expect_used, clippy::panic)]

use super::space::{build_solo_multi_mode_space, cell_to_solo_config};
use super::space_map::{
    crowned_v7_anchor_configs, solo_config_to_cell, wave6_champion_seed_configs,
};
use super::status::{BayesStatusSnapshot, status_path_for_db};
use super::sweep_reload::SweepReloadState;
use super::{BayesExploreArgs, run_bayes_explore};
use lablife_audience::solo_space::solo_config_json_to_wave6_key;
use lablife_lab::surrogate::MultiModeSamplerConfig;
use lablife_solo::config::SoloArchetypeConfig;
use lablife_store::solo::{SoloSqliteReader, SoloSqliteWriter};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::AtomicBool;

fn test_sampler() -> MultiModeSamplerConfig {
    MultiModeSamplerConfig {
        screen_budget: 4,
        promote_budget: 2,
        min_per_mode_screen: 1,
        frontier_alpha: 0.65,
    }
}

#[test]
fn single_source_space_matches_audience_wave6_key_and_rejects_controls() {
    let space = build_solo_multi_mode_space().expect("build Wave-6 space");
    assert_eq!(space.enumerate_coherent_cells().len(), 43_200);
    let per_mode: Vec<usize> = (0..4)
        .map(|i| space.enumerate_mode_cells(i).len())
        .collect();
    assert_eq!(per_mode, vec![4_320, 28_512, 2_688, 7_680]);

    let mut samples = crowned_v7_anchor_configs();
    samples.extend(wave6_champion_seed_configs());
    // Sample evenly across every coherent mode slice (64+ cells total across all 4 modes).
    for mode_idx in 0..space.mode_count() {
        let cells = space.enumerate_mode_cells(mode_idx);
        let step = (cells.len() / 20).max(1);
        for cell in cells.into_iter().step_by(step).take(20) {
            samples.push(cell_to_solo_config(&space, cell).expect("decode cell"));
        }
    }
    assert!(samples.len() >= 80);

    for cfg in &samples {
        let expected_cell = solo_config_to_cell(&space, cfg)
            .unwrap_or_else(|| panic!("expected in-grid config `{}`", cfg.label));
        let expected_key = space.key_for_cell(expected_cell).expect("key for cell");
        let cfg_json = serde_json::to_string(cfg).expect("serialize SoloConfig");
        let got_key = solo_config_json_to_wave6_key(&cfg_json)
            .unwrap_or_else(|| panic!("audience parser rejected in-grid config `{}`", cfg.label));
        assert_eq!(
            got_key, expected_key,
            "key mismatch between solo_config_to_cell and audience parser on `{}`",
            cfg.label
        );
    }

    // Rejected control & out-of-grid configs must return None in BOTH implementations.
    let mut rejected = Vec::new();
    let anchors = crowned_v7_anchor_configs();
    let mut ctrl = anchors[0].clone();
    ctrl.is_control = true;
    rejected.push(ctrl);

    let mut bad_mw = anchors
        .iter()
        .find(|c| c.archetype.key() == "usurpers-wake")
        .expect("usurpers anchor")
        .clone();
    if let SoloArchetypeConfig::UsurpersWake { market_width, .. } = &mut bad_mw.archetype {
        *market_width = 2;
    }
    rejected.push(bad_mw);

    let mut bad_dare = anchors
        .iter()
        .find(|c| c.archetype.key() == "shadow-hunt")
        .expect("shadow anchor")
        .clone();
    if let SoloArchetypeConfig::ShadowHunt { dare_bonus, .. } = &mut bad_dare.archetype {
        *dare_bonus = true;
    }
    rejected.push(bad_dare);

    let mut bad_taste = anchors
        .iter()
        .find(|c| c.archetype.key() == "patron-tour")
        .expect("patron anchor")
        .clone();
    if let SoloArchetypeConfig::PatronTour {
        taste_bonus_pts, ..
    } = &mut bad_taste.archetype
    {
        *taste_bonus_pts = 2;
    }
    rejected.push(bad_taste);

    for cfg in &rejected {
        assert!(
            solo_config_to_cell(&space, cfg).is_none(),
            "space_map must reject `{}`",
            cfg.label
        );
        let json = serde_json::to_string(cfg).expect("serialize rejected");
        assert!(
            solo_config_json_to_wave6_key(&json).is_none(),
            "audience parser must reject `{}`",
            cfg.label
        );
    }
}

#[tokio::test]
async fn hot_reload_disables_mode_narrows_axis_and_writes_status_fields() {
    let dir = tempfile::Builder::new()
        .prefix("lablife-solo-hotreload-")
        .tempdir()
        .expect("tempdir");
    let db_path = dir.path().join("solo-bayes-wave6.sqlite");
    let cfg_path = dir.path().join("solo-sweep-config.json");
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
    args.seed = 77;
    args.seed_anchors = false;
    args.sweep_config = Some(cfg_path.clone());

    let st1 = run_bayes_explore(args.clone(), &stop)
        .await
        .expect("batch 1")
        .expect("status 1");
    assert_eq!(st1.active_grid_size, 43_200);
    assert_eq!(st1.config_updated_at, None);
    assert_eq!(st1.warning, None);
    assert_eq!(st1.enabled_modes.len(), 4);
    assert!(st1.modes.iter().all(|m| m.enabled));

    let ids_after_b1: HashSet<String> = {
        let w = SoloSqliteWriter::open(&db_path).await.expect("open db");
        let snap = {
            let mut conn = w.pool().acquire().await.expect("conn");
            SoloSqliteReader::read_dataset_snapshot(&mut conn)
                .await
                .expect("snap")
        };
        w.close(false).await;
        snap.configs.into_iter().map(|c| c.config_id).collect()
    };

    // Disable patron-tour & usurpers-wake, narrow shadow-hunt deck_size=26 & the-other-you deck_size=29.
    let space = build_solo_multi_mode_space().expect("space");
    let mut sweep_cfg = space.default_sweep_config(MultiModeSamplerConfig {
        screen_budget: 4,
        promote_budget: 2,
        min_per_mode_screen: 1,
        frontier_alpha: 0.50,
    });
    sweep_cfg.updated_at = "2026-12-31T04:05:00Z".to_owned();
    sweep_cfg.updated_by = "test-lllab".to_owned();
    sweep_cfg.enabled_modes = vec!["shadow-hunt".to_owned(), "the-other-you".to_owned()];
    sweep_cfg
        .modes
        .get_mut("shadow-hunt")
        .expect("shadow")
        .insert("deck_size".to_owned(), vec!["26".to_owned()]);
    sweep_cfg
        .modes
        .get_mut("the-other-you")
        .expect("twin")
        .insert("deck_size".to_owned(), vec!["29".to_owned()]);
    std::fs::write(
        &cfg_path,
        serde_json::to_string_pretty(&sweep_cfg).expect("json"),
    )
    .expect("write sweep config");

    let st2 = run_bayes_explore(args, &stop)
        .await
        .expect("batch 2")
        .expect("status 2");
    assert_eq!(st2.iteration, 2);
    assert_eq!(st2.warning, None);
    assert_eq!(
        st2.config_updated_at.as_deref(),
        Some("2026-12-31T04:05:00Z")
    );
    assert_eq!(
        st2.enabled_modes,
        vec!["shadow-hunt".to_owned(), "the-other-you".to_owned()]
    );
    // shadow-hunt: 4320 / 6 = 720; the-other-you: 2688 / 7 = 384; total = 1104.
    assert_eq!(st2.active_grid_size, 1_104);
    let by_mode: BTreeMap<&str, _> = st2.modes.iter().map(|m| (m.mode_id.as_str(), m)).collect();
    assert!(by_mode["shadow-hunt"].enabled);
    assert_eq!(by_mode["shadow-hunt"].active_cells, 720);
    assert!(by_mode["the-other-you"].enabled);
    assert_eq!(by_mode["the-other-you"].active_cells, 384);
    assert!(!by_mode["usurpers-wake"].enabled);
    assert_eq!(by_mode["usurpers-wake"].active_cells, 0);
    assert!(!by_mode["patron-tour"].enabled);
    assert_eq!(by_mode["patron-tour"].active_cells, 0);

    // Every newly added config must strictly match the reloaded mask.
    let w = SoloSqliteWriter::open(&db_path).await.expect("reopen db");
    let snap = {
        let mut conn = w.pool().acquire().await.expect("conn");
        SoloSqliteReader::read_dataset_snapshot(&mut conn)
            .await
            .expect("snap")
    };
    w.close(false).await;
    let new_cfgs: Vec<_> = snap
        .configs
        .iter()
        .filter(|c| !c.is_control && !ids_after_b1.contains(&c.config_id))
        .collect();
    assert_eq!(new_cfgs.len(), 4);
    for row in new_cfgs {
        assert!(
            row.archetype == "shadow-hunt" || row.archetype == "the-other-you",
            "disabled mode leaked into batch 2: {}",
            row.label
        );
        if row.archetype == "shadow-hunt" {
            assert!(row.label.contains("deck_size=26"), "label={}", row.label);
        } else {
            assert!(row.label.contains("deck_size=29"), "label={}", row.label);
        }
    }

    // Verify persisted JSON matches status sidecar and supports legacy deserialization defaults.
    let parsed: BayesStatusSnapshot = serde_json::from_str(
        &std::fs::read_to_string(status_path_for_db(&db_path)).expect("read status"),
    )
    .expect("parse status");
    assert_eq!(parsed.active_grid_size, 1_104);
    assert_eq!(parsed.enabled_modes, st2.enabled_modes);
}

#[test]
fn corrupt_sweep_config_retains_last_good_mask_and_sets_warning() {
    let dir = tempfile::Builder::new()
        .prefix("lablife-solo-corrupt-cfg-")
        .tempdir()
        .expect("tempdir");
    let cfg_path = dir.path().join("solo-sweep-config.json");
    let space = build_solo_multi_mode_space().expect("space");
    let mut state = SweepReloadState::new(cfg_path.clone(), test_sampler());

    // Valid initial narrowed config with distinct custom sampler values.
    let custom_sampler = MultiModeSamplerConfig {
        screen_budget: 7,
        promote_budget: 3,
        min_per_mode_screen: 2,
        frontier_alpha: 0.42,
    };
    let mut valid = space.default_sweep_config(custom_sampler);
    valid.updated_at = "2026-12-31T04:10:00Z".to_owned();
    valid.enabled_modes = vec!["shadow-hunt".to_owned()];
    valid
        .modes
        .get_mut("shadow-hunt")
        .expect("shadow")
        .insert("deck_size".to_owned(), vec!["26".to_owned()]);
    std::fs::write(&cfg_path, serde_json::to_string(&valid).expect("json")).expect("write valid");
    state.reload(&space);
    assert!(state.warning.is_none());
    let good_mask = state.active_mask.clone().expect("good mask");
    assert_eq!(good_mask.active_cell_count(), 720);
    assert_eq!(state.sampler, custom_sampler);

    // Corrupt JSON retains last known good mask AND sampler and sets warning.
    std::fs::write(&cfg_path, "{ not valid json").expect("write corrupt");
    state.reload(&space);
    assert!(state.warning.is_some());
    assert_eq!(state.active_mask.as_ref(), Some(&good_mask));
    assert_eq!(state.sampler, custom_sampler);
    assert_eq!(
        state.config_updated_at.as_deref(),
        Some("2026-12-31T04:10:00Z")
    );

    // Unsupported schemaVersion also warns & retains last known good mask and sampler.
    let mut bad_schema = space.default_sweep_config(test_sampler());
    bad_schema.schema_version = 2;
    std::fs::write(&cfg_path, serde_json::to_string(&bad_schema).expect("json"))
        .expect("write bad schema");
    state.reload(&space);
    assert!(
        state
            .warning
            .as_deref()
            .is_some_and(|w| w.contains("schemaVersion 2"))
    );
    assert_eq!(state.active_mask.as_ref(), Some(&good_mask));
    assert_eq!(state.sampler, custom_sampler);

    // Forbidden-pair wipeout (`rotate-60` + `diva_selfie=true` only in patron-tour) also warns & retains.
    let mut wipeout = space.default_sweep_config(test_sampler());
    wipeout.enabled_modes = vec!["patron-tour".to_owned()];
    let pt = wipeout.modes.get_mut("patron-tour").expect("patron");
    pt.insert("motion".to_owned(), vec!["rotate-60".to_owned()]);
    pt.insert("diva_selfie".to_owned(), vec!["true".to_owned()]);
    std::fs::write(&cfg_path, serde_json::to_string(&wipeout).expect("json"))
        .expect("write wipeout");
    state.reload(&space);
    assert!(state.warning.is_some());
    assert_eq!(state.active_mask.as_ref(), Some(&good_mask));
    assert_eq!(state.sampler, custom_sampler);

    // Removing the file cleanly resets to unmasked full space, CLI sampler, and clears warning.
    std::fs::remove_file(&cfg_path).expect("remove cfg");
    state.reload(&space);
    assert!(state.warning.is_none());
    assert!(state.active_mask.is_none());
    assert_eq!(state.sampler, test_sampler());
    assert!(state.config_updated_at.is_none());
}

#[tokio::test]
async fn batch0_anchors_honor_active_sweep_mask() {
    let dir = tempfile::Builder::new()
        .prefix("lablife-solo-batch0-masked-")
        .tempdir()
        .expect("tempdir");
    let db_path = dir.path().join("solo-bayes-wave6.sqlite");
    let cfg_path = dir.path().join("solo-sweep-config.json");
    let space = build_solo_multi_mode_space().expect("space");

    let mut only_shadow = space.default_sweep_config(MultiModeSamplerConfig {
        screen_budget: 1,
        promote_budget: 0,
        min_per_mode_screen: 1,
        frontier_alpha: 0.65,
    });
    only_shadow.updated_at = "2026-12-31T04:15:00Z".to_owned();
    only_shadow.enabled_modes = vec!["shadow-hunt".to_owned()];
    std::fs::write(
        &cfg_path,
        serde_json::to_string(&only_shadow).expect("json"),
    )
    .expect("write only_shadow");

    let stop = AtomicBool::new(false);
    let mut args = BayesExploreArgs::with_defaults(db_path.clone(), None);
    args.threads = 4;
    args.batches = 1;
    args.screen_budget = 0;
    args.promote_budget = 0;
    args.screen_games = 2;
    args.promote_games = 2;
    args.oracle_games = 2;
    args.seed_anchors = true;
    args.sweep_config = Some(cfg_path);

    let st = run_bayes_explore(args, &stop)
        .await
        .expect("masked batch0")
        .expect("status");
    assert_eq!(st.enabled_modes, vec!["shadow-hunt".to_owned()]);
    assert_eq!(st.active_grid_size, 4_320);
    let by_mode: BTreeMap<&str, _> = st.modes.iter().map(|m| (m.mode_id.as_str(), m)).collect();
    assert!(by_mode["shadow-hunt"].screened >= 2);
    assert_eq!(by_mode["usurpers-wake"].screened, 0);
    assert_eq!(by_mode["the-other-you"].screened, 0);
    assert_eq!(by_mode["patron-tour"].screened, 0);
}

#[tokio::test]
async fn exhausted_active_grid_exits_cleanly_in_finite_mode() {
    let dir = tempfile::Builder::new()
        .prefix("lablife-solo-exhausted-")
        .tempdir()
        .expect("tempdir");
    let db_path = dir.path().join("solo-bayes-wave6.sqlite");
    let cfg_path = dir.path().join("solo-sweep-config.json");
    let space = build_solo_multi_mode_space().expect("space");

    // Narrow to exactly 1 coherent Shadow Hunt cell.
    let mut tiny = space.default_sweep_config(test_sampler());
    tiny.updated_at = "2026-12-31T04:12:00Z".to_owned();
    tiny.enabled_modes = vec!["shadow-hunt".to_owned()];
    let sh = tiny.modes.get_mut("shadow-hunt").expect("shadow");
    for levels in sh.values_mut() {
        levels.truncate(1);
    }
    std::fs::write(&cfg_path, serde_json::to_string(&tiny).expect("json")).expect("write tiny");

    let stop = AtomicBool::new(false);
    let mut args = BayesExploreArgs::with_defaults(db_path, None);
    args.threads = 4;
    args.batches = 2;
    args.screen_games = 2;
    args.promote_games = 2;
    args.max_cell_games = args.promote_games;
    args.oracle_games = 2;
    args.seed_anchors = false;
    args.sweep_config = Some(cfg_path);

    let st = run_bayes_explore(args, &stop)
        .await
        .expect("exhausted finite run")
        .expect("status");
    assert_eq!(st.state, "completed");
    assert_eq!(st.active_grid_size, 1);
    assert_eq!(st.iteration, 1);
    assert_eq!(st.modes.iter().map(|m| m.screened).sum::<usize>(), 1);
    assert_eq!(st.modes.iter().map(|m| m.promoted).sum::<usize>(), 1);
}

#[test]
fn status_snapshot_backward_compat_deserializes_missing_wave6_fields() {
    let legacy = r#"{
        "runId": "bayes-explore-old",
        "state": "completed",
        "engineMode": "heuristic",
        "host": "cosmo",
        "updatedAt": "2026-12-30T10:00:00Z",
        "iteration": 61,
        "totalCoherentCells": 4248,
        "baseMpBgg": 7.4,
        "soloVoterShare": 0.22,
        "modes": [{
            "modeId": "shadow-hunt",
            "totalCells": 1152,
            "screened": 252,
            "promoted": 107,
            "calibrationPairs": 107,
            "scoreDeltaMean": 0.0,
            "scoreDeltaSd": 1.0,
            "appealDeltaMean": 0.0,
            "appealDeltaSd": 0.1,
            "inversionRate": 0.0,
            "meanHighMinusClb32": 0.25
        }],
        "paretoHypervolume": 118.9,
        "paretoFrontier": [],
        "portfolio": null
    }"#;
    let parsed: BayesStatusSnapshot = serde_json::from_str(legacy).expect("parse legacy status");
    assert_eq!(parsed.active_grid_size, 0);
    assert_eq!(parsed.config_updated_at, None);
    assert_eq!(parsed.enabled_modes, Vec::<String>::new());
    assert_eq!(parsed.warning, None);
    assert_eq!(parsed.modes[0].active_cells, 0);
    assert!(parsed.modes[0].enabled);
}

#[tokio::test]
async fn invalid_initial_sweep_config_fails_closed_at_startup() {
    let dir = tempfile::Builder::new()
        .prefix("lablife-solo-bad-startup-cfg-")
        .tempdir()
        .expect("tempdir");
    let db_path = dir.path().join("solo-bayes-wave6.sqlite");
    let cfg_path = dir.path().join("solo-sweep-config.json");
    let space = build_solo_multi_mode_space().expect("space");

    // Legacy retired target_points=12 in solo-sweep-config.json must fail closed on cold startup
    // rather than silently falling back to the unmasked full grid.
    let mut bad = space.default_sweep_config(test_sampler());
    bad.enabled_modes = vec!["shadow-hunt".to_owned()];
    bad.modes
        .get_mut("shadow-hunt")
        .expect("shadow")
        .insert("target_points".to_owned(), vec!["12".to_owned()]);
    std::fs::write(&cfg_path, serde_json::to_string(&bad).expect("json")).expect("write bad cfg");

    let stop = AtomicBool::new(false);
    let mut args = BayesExploreArgs::with_defaults(db_path.clone(), None);
    args.threads = 2;
    args.batches = 1;
    args.seed_anchors = false;
    args.sweep_config = Some(cfg_path);

    let err = run_bayes_explore(args, &stop)
        .await
        .expect_err("invalid startup sweep config must fail closed");
    assert!(
        err.to_string().contains("refusing to start bayes-explore"),
        "unexpected error: {err:#}"
    );
    assert!(
        !db_path.exists(),
        "rejected startup must abort before opening/writing SQLite DB"
    );
}

#[test]
fn hot_reload_max_cell_games_uncapped_cap_fallback_and_idle_wake() {
    use super::deepen_merge::{next_rung_games, target_oracle_games};
    use std::sync::Arc;
    use std::time::Duration;

    let dir = tempfile::Builder::new()
        .prefix("lablife-solo-max-games-")
        .tempdir()
        .expect("tempdir");
    let cfg_path = dir.path().join("solo-sweep-config.json");
    let space = build_solo_multi_mode_space().expect("space");
    let mut state = SweepReloadState::new(cfg_path.clone(), test_sampler());

    // None -> falls back to CLI --max-cell-games.
    assert_eq!(state.max_cell_games, None);
    assert_eq!(state.effective_max_cell_games(768, 96), 768);
    assert_eq!(SweepReloadState::wire_max_cell_games(768), 768);

    // Some(1536) -> caps cleanly at 1536 (and clamps safely if promote_games > n).
    let mut cfg = space.default_sweep_config(test_sampler());
    cfg.updated_at = "2027-01-02T17:00:00Z".to_owned();
    cfg.max_cell_games = Some(1536);
    std::fs::write(&cfg_path, serde_json::to_string(&cfg).expect("json")).expect("write 1536");
    state.reload(&space);
    assert_eq!(state.max_cell_games, Some(1536));
    assert_eq!(state.effective_max_cell_games(768, 96), 1536);
    assert_eq!(SweepReloadState::wire_max_cell_games(1536), 1536);
    assert_eq!(next_rung_games(768, 96, 1536), Some(1536));
    assert_eq!(next_rung_games(1536, 96, 1536), None);

    // Some(96) clamps cleanly up to promote_games=192 instead of crashing a live runner.
    cfg.max_cell_games = Some(96);
    cfg.updated_at = "2027-01-02T17:00:30Z".to_owned();
    std::fs::write(&cfg_path, serde_json::to_string(&cfg).expect("json")).expect("write 96");
    state.reload(&space);
    assert_eq!(state.effective_max_cell_games(768, 192), 192);

    // Some(0) -> uncapped u32::MAX on engine side, 0 on status JSON wire, safe doubling & oracle math.
    cfg.max_cell_games = Some(0);
    cfg.updated_at = "2027-01-02T17:01:00Z".to_owned();
    let cfg_path_writer = cfg_path.clone();
    let cfg_json_uncapped = serde_json::to_string(&cfg).expect("json uncapped");
    let stop = Arc::new(AtomicBool::new(false));
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(80));
        std::fs::write(&cfg_path_writer, cfg_json_uncapped).expect("write uncapped");
    });
    assert!(
        state.wait_for_change_or_stop(&stop, Duration::from_millis(40)),
        "bumping maxCellGames to 0 must wake idle waiter"
    );
    writer.join().expect("join writer");
    state.reload(&space);
    let eff = state.effective_max_cell_games(768, 96);
    assert_eq!(eff, u32::MAX);
    assert_eq!(SweepReloadState::wire_max_cell_games(eff), 0);
    assert_eq!(next_rung_games(768, 96, eff), Some(1536));
    assert_eq!(next_rung_games(1536, 96, eff), Some(2304));
    assert_eq!(next_rung_games(2304, 96, eff), Some(3072));
    assert_eq!(next_rung_games(u32::MAX - 100, 96, eff), Some(u32::MAX));
    assert_eq!(next_rung_games(u32::MAX, 96, eff), None);
    assert_eq!(target_oracle_games(1536, 96, 64), 1024);
    assert_eq!(target_oracle_games(u32::MAX, 96, 64), 2_863_311_530);

    // Corrupt edit retains previous max_cell_games; removal resets to None (CLI fallback).
    std::fs::write(&cfg_path, "{broken").expect("write corrupt");
    state.reload(&space);
    assert_eq!(state.max_cell_games, Some(0));
    std::fs::remove_file(&cfg_path).expect("remove cfg");
    state.reload(&space);
    assert_eq!(state.max_cell_games, None);
    assert_eq!(state.effective_max_cell_games(768, 96), 768);

    // Confirm Shadow Hunt deck_size=25 exists and round-trips cleanly.
    let sh25_key = "shadow-hunt:deck_size=25|goal_entries_to_bank=1|hunter_motion=always-1|open_goal_count=3|stalker_stun_on_match=false|strike_severity=torch-only|target_points=9|torches=3";
    let cell = space
        .cell_from_key(sh25_key)
        .expect("shadow-hunt deck_size=25 cell");
    let decoded = cell_to_solo_config(&space, cell).expect("decode deck_size=25");
    assert_eq!(solo_config_to_cell(&space, &decoded), Some(cell));
}

#[tokio::test]
async fn uncapped_sweep_config_deepens_past_cli_cap_and_emits_zero_wire_cap() {
    let dir = tempfile::Builder::new()
        .prefix("lablife-solo-uncapped-e2e-")
        .tempdir()
        .expect("tempdir");
    let db_path = dir.path().join("solo-bayes-wave65.sqlite");
    let cfg_path = dir.path().join("solo-sweep-config.json");
    let space = build_solo_multi_mode_space().expect("space");

    let mut cfg = space.default_sweep_config(MultiModeSamplerConfig {
        screen_budget: 1,
        promote_budget: 1,
        min_per_mode_screen: 1,
        frontier_alpha: 0.75,
    });
    cfg.updated_at = "2027-01-02T17:10:00Z".to_owned();
    cfg.enabled_modes = vec!["shadow-hunt".to_owned()];
    for levels in cfg.modes.get_mut("shadow-hunt").expect("sh").values_mut() {
        levels.truncate(1);
    }
    cfg.max_cell_games = Some(0);
    std::fs::write(&cfg_path, serde_json::to_string(&cfg).expect("json")).expect("write");

    let stop = AtomicBool::new(false);
    let mut args = BayesExploreArgs::with_defaults(db_path, None);
    args.threads = 4;
    args.batches = 2;
    args.screen_games = 2;
    args.promote_games = 2;
    args.max_cell_games = 2;
    args.oracle_games = 2;
    args.seed_anchors = false;
    args.sweep_config = Some(cfg_path);

    let st = run_bayes_explore(args, &stop)
        .await
        .expect("uncapped run")
        .expect("status");
    assert_eq!(
        st.iteration, 2,
        "must deepen past CLI cap=2 when maxCellGames=0"
    );
    assert_eq!(
        st.max_cell_games, 0,
        "status wire must emit 0 when uncapped"
    );
    let sh = st
        .modes
        .iter()
        .find(|m| m.mode_id == "shadow-hunt")
        .expect("sh");
    assert_eq!(sh.max_high_games, 4);
}
