#![allow(clippy::expect_used, clippy::panic)]

use super::deepen_merge::{
    PersistedCellEvalState, merge_eval_summaries, next_rung_games, replace_high_observation,
    target_oracle_games,
};
use super::deepen_select::{DeepenBatchConfig, select_deepen_batch};
use super::eval_cell::{EvalStageParams, evaluate_cell_high, evaluate_cell_screen};
use super::snapshot::reconstruct_from_snapshot;
use super::space::{MODE_SHADOW_HUNT, build_solo_multi_mode_space, cell_to_solo_config};
use super::status::{BayesStatusSnapshot, status_path_for_db};
use super::{BayesExploreArgs, run_bayes_explore};
use crate::deck_mode::{
    SoloDeckMode, build_canonical_cards, eval_tier_range_for_deck_mode, eval_tier_raw_for_deck_mode,
};
use lablife_lab::surrogate::{
    EvalFidelity, MultiModeCellId, MultiModeObservation, MultiModeSamplerConfig,
    MultiModeSurrogateConfig, fit_multi_mode_surrogate,
};
use lablife_solo_ai::{SoloAgentTier, SoloEvalSummary};
use lablife_store::solo::{SoloSqliteReader, SoloSqliteWriter};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::AtomicBool;

fn assert_close(field: &str, a: f64, b: f64, eps: f64) {
    assert!(
        (a - b).abs() <= eps,
        "{field} mismatch: merged={a:.8} single={b:.8} diff={:.8} (eps={eps})",
        (a - b).abs()
    );
}

fn assert_summary_equiv(merged: &SoloEvalSummary, single: &SoloEvalSummary, label: &str) {
    assert_eq!(merged.config_id, single.config_id, "{label}: config_id");
    assert_eq!(merged.agent_tier, single.agent_tier, "{label}: agent_tier");
    assert_eq!(merged.num_games, single.num_games, "{label}: num_games");
    assert_eq!(
        merged.defeat_reasons, single.defeat_reasons,
        "{label}: defeat_reasons exact"
    );
    assert_eq!(
        merged.power_offered, single.power_offered,
        "{label}: power_offered exact"
    );
    assert_eq!(
        merged.power_picked, single.power_picked,
        "{label}: power_picked exact"
    );

    let eps = 1e-5;
    assert_close(
        &format!("{label}.win_rate"),
        f64::from(merged.win_rate),
        f64::from(single.win_rate),
        eps,
    );
    assert_close(
        &format!("{label}.avg_turns"),
        f64::from(merged.avg_turns),
        f64::from(single.avg_turns),
        eps,
    );
    assert_close(
        &format!("{label}.avg_progress_norm"),
        f64::from(merged.avg_progress_norm),
        f64::from(single.avg_progress_norm),
        eps,
    );
    assert_close(
        &format!("{label}.zero_exit_rate"),
        f64::from(merged.zero_exit_rate),
        f64::from(single.zero_exit_rate),
        eps,
    );
    assert_close(
        &format!("{label}.pure_rotary_rate"),
        f64::from(merged.pure_rotary_rate),
        f64::from(single.pure_rotary_rate),
        eps,
    );
    assert_close(
        &format!("{label}.stall_rotary_rate"),
        f64::from(merged.stall_rotary_rate),
        f64::from(single.stall_rotary_rate),
        eps,
    );
    // `SoloEvalRow` stores `unique_coord_ratio` without raw `total_scoring_entries` /
    // `total_unique_coords`, so game-count weighting is exact only when entries/game match.
    let ucr_diff =
        (f64::from(merged.unique_coord_ratio) - f64::from(single.unique_coord_ratio)).abs();
    eprintln!(
        "  [{label}] unique_coord_ratio diff = {ucr_diff:.6} (merged={:.6} vs single={:.6})",
        merged.unique_coord_ratio, single.unique_coord_ratio
    );
    assert!(
        ucr_diff <= 0.02,
        "{label}: unique_coord_ratio drifted by {ucr_diff}"
    );
    assert_close(
        &format!("{label}.charm_cmd_pick_rate"),
        f64::from(merged.charm_cmd_pick_rate),
        f64::from(single.charm_cmd_pick_rate),
        eps,
    );
    assert_close(
        &format!("{label}.charm_cmd_offer_rate"),
        f64::from(merged.charm_cmd_offer_rate),
        f64::from(single.charm_cmd_offer_rate),
        eps,
    );
    assert_close(
        &format!("{label}.sanctuary_use_rate"),
        f64::from(merged.sanctuary_use_rate),
        f64::from(single.sanctuary_use_rate),
        eps,
    );
    assert_close(
        &format!("{label}.clutch_rate"),
        f64::from(merged.clutch_rate),
        f64::from(single.clutch_rate),
        eps,
    );
    assert_close(
        &format!("{label}.walking_dead_frac"),
        f64::from(merged.walking_dead_frac),
        f64::from(single.walking_dead_frac),
        eps,
    );
    assert_close(
        &format!("{label}.avg_q_gap"),
        f64::from(merged.avg_q_gap),
        f64::from(single.avg_q_gap),
        eps,
    );
    assert_close(
        &format!("{label}.avg_max_no_progress"),
        f64::from(merged.avg_max_no_progress),
        f64::from(single.avg_max_no_progress),
        eps,
    );
    assert_close(
        &format!("{label}.min_power_pick_rate"),
        f64::from(merged.min_power_pick_rate),
        f64::from(single.min_power_pick_rate),
        eps,
    );

    let m_keys: HashSet<&String> = merged.mode_metrics.keys().collect();
    let s_keys: HashSet<&String> = single.mode_metrics.keys().collect();
    assert_eq!(m_keys, s_keys, "{label}: mode_metrics keys");
    for k in m_keys {
        assert_close(
            &format!("{label}.mode_metrics[{k}]"),
            merged.mode_metrics[k],
            single.mode_metrics[k],
            eps,
        );
    }
}

#[test]
fn disjoint_seed_continuation_matches_single_pass_exact() {
    let space = build_solo_multi_mode_space().expect("space");
    let cards = build_canonical_cards(SoloDeckMode::Canonical)
        .expect("cards")
        .expect("canonical");
    let keys = [
        "shadow-hunt:deck_size=26|goal_entries_to_bank=1|hunter_motion=always-1|open_goal_count=3|stalker_stun_on_match=false|strike_severity=torch-only|target_points=9|torches=3",
        "patron-tour:deck_size=26|diva_selfie=false|motion=wandering|open_commissions=3|restless_burn_cards=1|scoring=panorama-3|target_points=13|taste_persona=false",
    ];
    for key in keys {
        let cell = space.cell_from_key(key).expect("cell");
        let cfg = cell_to_solo_config(&space, cell).expect("cfg");
        let prefix = format!("solo-equiv-{}", cfg.archetype.key());
        let (part1, _) = eval_tier_range_for_deck_mode(
            &cfg,
            Some(&cards),
            SoloAgentTier::Ismcts32,
            0,
            16,
            &prefix,
        )
        .expect("part1 0..16");
        let (part2, _) = eval_tier_range_for_deck_mode(
            &cfg,
            Some(&cards),
            SoloAgentTier::Ismcts32,
            16,
            32,
            &prefix,
        )
        .expect("part2 16..32");
        let merged = merge_eval_summaries(&cfg, &part1, &part2).expect("merge");
        let (single, _) =
            eval_tier_raw_for_deck_mode(&cfg, Some(&cards), SoloAgentTier::Ismcts32, 32, &prefix)
                .expect("single 0..32");
        assert_summary_equiv(&merged, &single, cfg.archetype.key());

        // Negative control: overlapping `[0..16) + [0..16)` must NOT match `[0..32)`.
        let dup_merged = merge_eval_summaries(&cfg, &part1, &part1).expect("dup merge");
        let matches_dup = dup_merged.power_offered == single.power_offered
            && dup_merged.power_picked == single.power_picked;
        assert!(
            !matches_dup,
            "negative control failed on {}: overlapping seeds unexpectedly matched disjoint 0..32",
            cfg.archetype.key()
        );
    }
}

#[test]
fn rung_ladder_and_proportional_oracle_scaling() {
    assert_eq!(next_rung_games(64, 96, 768), Some(96));
    assert_eq!(next_rung_games(96, 96, 768), Some(192));
    assert_eq!(next_rung_games(192, 96, 768), Some(384));
    assert_eq!(next_rung_games(384, 96, 768), Some(768));
    assert_eq!(next_rung_games(768, 96, 768), None);
    assert_eq!(next_rung_games(600, 96, 768), Some(768));

    assert_eq!(target_oracle_games(96, 96, 64), 64);
    assert_eq!(target_oracle_games(192, 96, 64), 128);
    assert_eq!(target_oracle_games(384, 96, 64), 256);
    assert_eq!(target_oracle_games(768, 96, 64), 512);
}

#[test]
fn replace_high_observation_prevents_double_counting() {
    let cell = MultiModeCellId {
        mode_idx: 0,
        local_cell_idx: 0,
    };
    let mut obs = vec![
        MultiModeObservation {
            cell,
            fidelity: EvalFidelity::Screen,
            score: 60.0,
            score_se: 5.0,
            appeal: 7.0,
            appeal_se: 0.1,
        },
        MultiModeObservation {
            cell,
            fidelity: EvalFidelity::High,
            score: 70.0,
            score_se: 3.0,
            appeal: 7.2,
            appeal_se: 0.05,
        },
    ];
    replace_high_observation(
        &mut obs,
        MultiModeObservation {
            cell,
            fidelity: EvalFidelity::High,
            score: 72.0,
            score_se: 2.1,
            appeal: 7.25,
            appeal_se: 0.035,
        },
    );
    assert_eq!(obs.len(), 2, "must replace High obs in place");
    assert_eq!(
        obs.iter()
            .filter(|o| o.fidelity == EvalFidelity::Screen)
            .count(),
        1
    );
    let hi = obs
        .iter()
        .find(|o| o.fidelity == EvalFidelity::High)
        .expect("hi");
    assert!((hi.score_se - 2.1).abs() < 1e-9);
}

#[tokio::test]
async fn continuous_deepening_advances_rungs_respects_mask_and_avoids_duplicates() {
    let dir = tempfile::Builder::new()
        .prefix("lablife-solo-deepen-")
        .tempdir()
        .expect("tempdir");
    let db_path = dir.path().join("solo-bayes-wave65.sqlite");
    let cfg_path = dir.path().join("solo-sweep-config.json");
    let space = build_solo_multi_mode_space().expect("space");

    // Step 1: evaluate 1 active cell in shadow-hunt AND 1 cell in patron-tour unmasked.
    let sh_cells = space.enumerate_mode_cells(0);
    let pt_cells = space.enumerate_mode_cells(3);
    let active_cell = sh_cells[0];
    let disabled_cell = pt_cells[0];
    let active_lvls = space.cell_axis_levels(active_cell).expect("active lvls");
    let disabled_lvls = space
        .cell_axis_levels(disabled_cell)
        .expect("disabled lvls");

    let mut mask_cfg = space.default_sweep_config(MultiModeSamplerConfig {
        screen_budget: 2,
        promote_budget: 2,
        min_per_mode_screen: 1,
        frontier_alpha: 0.75,
    });
    mask_cfg.updated_at = "2027-01-02T12:00:00Z".to_owned();
    mask_cfg.enabled_modes = vec![MODE_SHADOW_HUNT.to_owned(), "patron-tour".to_owned()];
    for (ax, lv) in &active_lvls {
        mask_cfg
            .modes
            .get_mut(MODE_SHADOW_HUNT)
            .expect("sh")
            .insert(ax.clone(), vec![lv.clone()]);
    }
    for (ax, lv) in &disabled_lvls {
        mask_cfg
            .modes
            .get_mut("patron-tour")
            .expect("pt")
            .insert(ax.clone(), vec![lv.clone()]);
    }
    std::fs::write(&cfg_path, serde_json::to_string(&mask_cfg).expect("json")).expect("write");

    let stop = AtomicBool::new(false);
    let mut args = BayesExploreArgs::with_defaults(db_path.clone(), None);
    args.threads = 4;
    args.batches = 1;
    args.screen_budget = 2;
    args.promote_budget = 2;
    args.screen_games = 2;
    args.promote_games = 2;
    args.max_cell_games = 8;
    args.oracle_games = 2;
    args.seed_anchors = false;
    args.sweep_config = Some(cfg_path.clone());

    let st1 = run_bayes_explore(args.clone(), &stop)
        .await
        .expect("phase 1 batch")
        .expect("status 1");
    assert_eq!(st1.modes.iter().map(|m| m.promoted).sum::<usize>(), 2);
    assert_eq!(st1.deepened_cells, 0);
    assert_eq!(st1.max_cell_games, 8);

    // Step 2: disable patron-tour so only the 1 shadow-hunt cell stays active.
    mask_cfg.enabled_modes = vec![MODE_SHADOW_HUNT.to_owned()];
    mask_cfg.updated_at = "2027-01-02T12:01:00Z".to_owned();
    std::fs::write(&cfg_path, serde_json::to_string(&mask_cfg).expect("json")).expect("write 2");

    // Resume Batch 2: deepens active shadow-hunt 2 -> 4 (NOT idle, NOT patron-tour!).
    let st2 = run_bayes_explore(args.clone(), &stop)
        .await
        .expect("deepen batch 2")
        .expect("status 2");
    assert_eq!(st2.run_id, st1.run_id);
    assert_eq!(st2.iteration, 2);
    assert_eq!(st2.deepened_cells, 1);
    let by_m2: BTreeMap<&str, _> = st2.modes.iter().map(|m| (m.mode_id.as_str(), m)).collect();
    assert_eq!(by_m2["shadow-hunt"].deepened, 1);
    assert_eq!(by_m2["shadow-hunt"].max_high_games, 4);
    assert_eq!(by_m2["patron-tour"].deepened, 0);
    assert_eq!(by_m2["patron-tour"].max_high_games, 2);

    // Resume Batch 3: deepens active shadow-hunt 4 -> 8.
    let st3 = run_bayes_explore(args.clone(), &stop)
        .await
        .expect("deepen batch 3")
        .expect("status 3");
    assert_eq!(st3.run_id, st1.run_id);
    assert_eq!(st3.iteration, 3);
    let by_m3: BTreeMap<&str, _> = st3.modes.iter().map(|m| (m.mode_id.as_str(), m)).collect();
    assert_eq!(by_m3["shadow-hunt"].max_high_games, 8);
    assert_eq!(by_m3["patron-tour"].max_high_games, 2);

    // Verify zero duplicate `(config_id, agent_tier)` rows, `screen_*` untouched at 2, and
    // shrunk observation SE on resumed snapshot.
    let writer = SoloSqliteWriter::open(&db_path).await.expect("open db");
    let snap = {
        let mut conn = writer.pool().acquire().await.expect("conn");
        SoloSqliteReader::read_dataset_snapshot(&mut conn)
            .await
            .expect("snap")
    };
    writer.close(false).await;

    let mut seen_pairs = HashSet::new();
    for ev in &snap.evals {
        assert!(
            seen_pairs.insert((ev.config_id.clone(), ev.agent_tier.clone())),
            "duplicate (config_id, agent_tier): ({}, {})",
            ev.config_id,
            ev.agent_tier
        );
    }
    let sh_id = cell_to_solo_config(&space, active_cell)
        .expect("sh cfg")
        .config_id();
    let pt_id = cell_to_solo_config(&space, disabled_cell)
        .expect("pt cfg")
        .config_id();
    for tier in ["rnd", "grd", "clb32", "exp128", "orc128"] {
        let sh_ev = snap
            .evals
            .iter()
            .find(|e| e.config_id == sh_id && e.agent_tier == tier)
            .expect("sh ev");
        assert_eq!(
            sh_ev.num_games, 8,
            "active shadow-hunt tier {tier} must be 8"
        );
        let pt_ev = snap
            .evals
            .iter()
            .find(|e| e.config_id == pt_id && e.agent_tier == tier)
            .expect("pt ev");
        assert_eq!(
            pt_ev.num_games, 2,
            "disabled patron-tour tier {tier} must stay 2"
        );
    }
    for scr_tier in ["screen_rnd", "screen_grd", "screen_clb32"] {
        let sh_scr = snap
            .evals
            .iter()
            .find(|e| e.config_id == sh_id && e.agent_tier == scr_tier)
            .expect("sh scr");
        assert_eq!(
            sh_scr.num_games, 2,
            "screen archive {scr_tier} must stay untouched at 2"
        );
    }
    for abl in snap.ablations.iter().filter(|a| a.base_config_id == sh_id) {
        assert_eq!(
            abl.num_seeds, 8,
            "active ablation num_seeds must deepen to 8"
        );
    }
    for abl in snap.ablations.iter().filter(|a| a.base_config_id == pt_id) {
        assert_eq!(abl.num_seeds, 2, "disabled ablation num_seeds must stay 2");
    }

    let (obs, _) = reconstruct_from_snapshot(&space, &snap.configs, &snap.evals, 7.40, 0.22)
        .expect("reconstruct");
    let sh_obs = obs
        .iter()
        .find(|o| o.cell == active_cell && o.fidelity == EvalFidelity::High)
        .expect("sh obs");
    let pt_obs = obs
        .iter()
        .find(|o| o.cell == disabled_cell && o.fidelity == EvalFidelity::High)
        .expect("pt obs");
    assert!(
        sh_obs.score_se < pt_obs.score_se || sh_obs.score_se <= 3.0,
        "expected deepened 8-game SE ({:.3}) shrunk relative to 2-game SE ({:.3})",
        sh_obs.score_se,
        pt_obs.score_se
    );

    let parsed: BayesStatusSnapshot = serde_json::from_str(
        &std::fs::read_to_string(status_path_for_db(&db_path)).expect("read status"),
    )
    .expect("parse status");
    assert_eq!(parsed.deepened_cells, 1);
    assert_eq!(parsed.max_cell_games, 8);
}

#[test]
fn select_deepen_batch_blends_frontier_and_coverage_and_fails_on_engine_mismatch() {
    let space = build_solo_multi_mode_space().expect("space");
    let cards = build_canonical_cards(SoloDeckMode::Canonical)
        .expect("cards")
        .expect("canonical");
    let sh_cells = space.enumerate_mode_cells(0);
    let pt_cells = space.enumerate_mode_cells(3);
    let params = EvalStageParams {
        run_id: "r",
        games: 2,
        az_sims: 4,
        oracle_games: 2,
        base_mp_bgg: 7.40,
        solo_voter_share: 0.22,
    };

    let mut obs = Vec::new();
    let mut records = HashMap::new();
    let mut states = HashMap::new();
    for cell in [sh_cells[0], sh_cells[1], sh_cells[2], pt_cells[0]] {
        let cfg = cell_to_solo_config(&space, cell).expect("cfg");
        let scr = evaluate_cell_screen(&space, cell, Some(&cards), &params).expect("scr");
        obs.push(scr.observation);
        let hi = evaluate_cell_high(&space, cell, Some(&cards), None, &[], &params).expect("hi");
        let mut st = PersistedCellEvalState::default();
        st.record_outcome(&cfg, &hi.eval_rows, &hi.ablation_rows);
        states.insert(cfg.config_id(), st);
        obs.push(hi.observation);
        records.insert(cell, hi.record);
    }

    // Engine mismatch fails closed (DB has `exp128`, runner requests `is_neural = true`).
    let err = states
        .values()
        .next()
        .expect("state")
        .primary_games(true)
        .expect_err("engine mismatch must fail closed");
    assert!(err.to_string().contains("refusing to mix engine modes"));

    let sur = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
        .expect("surrogate");
    let picked = select_deepen_batch(
        &space,
        &sur,
        &records,
        &states,
        None,
        &DeepenBatchConfig {
            budget: 4,
            promote_games: 2,
            max_cell_games: 8,
            frontier_alpha: 0.75,
            seed: 9,
            is_neural: false,
        },
    )
    .expect("select deepen batch");
    assert_eq!(picked.len(), 4);
    assert!(picked.iter().all(|&(_, next_n)| next_n == 4));
    assert!(
        picked.iter().any(|&(c, _)| c == pt_cells[0]),
        "coverage/mode frontier should include under-sampled patron-tour cell"
    );
}
