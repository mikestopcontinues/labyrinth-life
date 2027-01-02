#![allow(clippy::expect_used, clippy::panic)]

use super::deepen::deepen_cell_high;
use super::deepen_merge::{
    PersistedCellEvalState, load_persisted_eval_states, merge_eval_summaries, next_rung_games,
    replace_high_observation, target_oracle_games,
};
use super::deepen_select::{DeepenBatchConfig, select_deepen_batch};
use super::eval_cell::{EvalStageParams, evaluate_cell_high, evaluate_cell_screen};
use super::snapshot::{dataset_eval_to_summary_strict, reconstruct_from_snapshot};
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

fn assert_summary_equiv(
    merged: &SoloEvalSummary,
    single: &SoloEvalSummary,
    label: &str,
    ucr_eps: f64,
) {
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
        ucr_diff <= ucr_eps,
        "{label}: unique_coord_ratio drifted by {ucr_diff} (eps={ucr_eps})"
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
        assert_summary_equiv(&merged, &single, cfg.archetype.key(), 0.02);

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
        st.record_outcome(&cfg, &hi.eval_rows, &hi.ablation_rows)
            .expect("record outcome");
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

#[test]
fn promote_then_deepen_matches_single_high_eval_both_deck_modes() {
    let space = build_solo_multi_mode_space().expect("space");
    let cell = space.enumerate_mode_cells(0)[0];
    let cfg = cell_to_solo_config(&space, cell).expect("cfg");

    for deck_mode in [SoloDeckMode::Canonical, SoloDeckMode::PerSeed] {
        let cards = build_canonical_cards(deck_mode).expect("cards");
        let base_params = EvalStageParams {
            run_id: "r",
            games: 2,
            az_sims: 4,
            oracle_games: 2,
            base_mp_bgg: 7.40,
            solo_voter_share: 0.22,
        };
        let promo = evaluate_cell_high(&space, cell, cards.as_ref(), None, &[], &base_params)
            .expect("promo 2");
        let mut st = PersistedCellEvalState::default();
        st.record_outcome(&cfg, &promo.eval_rows, &promo.ablation_rows)
            .expect("record promo");
        let deepened = deepen_cell_high(&space, cell, 4, cards.as_ref(), None, &st, &base_params)
            .expect("deepen 2->4");
        let single_params = EvalStageParams {
            games: 4,
            oracle_games: 4,
            ..base_params
        };
        let single = evaluate_cell_high(&space, cell, cards.as_ref(), None, &[], &single_params)
            .expect("single 4");

        let mut st_deep = PersistedCellEvalState::default();
        st_deep
            .record_outcome(
                &cfg,
                &deepened.cell_outcome.eval_rows,
                &deepened.cell_outcome.ablation_rows,
            )
            .expect("record deep");
        let mut st_single = PersistedCellEvalState::default();
        st_single
            .record_outcome(&cfg, &single.eval_rows, &single.ablation_rows)
            .expect("record single");

        for tier in ["rnd", "grd", "clb32", "exp128", "orc128"] {
            // At n = 2+2 games, ratio-of-sums vs game-count-weighted mean of ratios can differ by
            // ~1/48 (e.g. `(1.0 + 7/8)/2 = 0.9375` vs `11/12 = 0.9167`) because `solo_evaluations`
            // omits raw `total_scoring_entries`; every exact metric stays within `1e-5` / bit-exact.
            assert_summary_equiv(
                &st_deep.summaries_by_tier[tier],
                &st_single.summaries_by_tier[tier],
                &format!("{}-{tier}", deck_mode.as_str()),
                0.05,
            );
        }
        assert_eq!(
            st_deep.ablations_by_kind.len(),
            st_single.ablations_by_kind.len()
        );
        for (kind, d_abl) in &st_deep.ablations_by_kind {
            let s_abl = &st_single.ablations_by_kind[kind];
            assert_eq!(d_abl.num_seeds, s_abl.num_seeds);
            assert_close(
                &format!("{kind}.wr_delta"),
                d_abl.win_rate_delta,
                s_abl.win_rate_delta,
                1e-5,
            );
            assert_close(
                &format!("{kind}.prog_delta"),
                d_abl.progress_delta,
                s_abl.progress_delta,
                1e-5,
            );
            assert_close(
                &format!("{kind}.policy_jsd"),
                d_abl.policy_jsd,
                s_abl.policy_jsd,
                1e-5,
            );
        }
    }
}

#[tokio::test]
async fn resume_rejects_mismatched_deck_mode_and_preserves_db_rows() {
    let dir = tempfile::Builder::new()
        .prefix("lablife-solo-prov-mismatch-")
        .tempdir()
        .expect("tempdir");
    let db_path = dir.path().join("solo-bayes-wave65.sqlite");
    let stop = AtomicBool::new(false);

    let mut args = BayesExploreArgs::with_defaults(db_path.clone(), None);
    args.threads = 4;
    args.batches = 1;
    args.screen_budget = 1;
    args.promote_budget = 1;
    args.min_per_mode_screen = 1;
    args.min_pairs_per_mode = 1;
    args.screen_games = 2;
    args.promote_games = 2;
    args.max_cell_games = 4;
    args.oracle_games = 2;
    args.deck_mode = SoloDeckMode::PerSeed;
    args.seed_anchors = false;

    let st1 = run_bayes_explore(args.clone(), &stop)
        .await
        .expect("initial per-seed run")
        .expect("status");

    let (notes_before, eval_count_before) = {
        let w = SoloSqliteWriter::open(&db_path).await.expect("open");
        let snap = {
            let mut conn = w.pool().acquire().await.expect("conn");
            SoloSqliteReader::read_dataset_snapshot(&mut conn)
                .await
                .expect("snap")
        };
        w.close(false).await;
        (snap.run.expect("run").notes, snap.evals.len())
    };

    let mut wrong_args = args;
    wrong_args.deck_mode = SoloDeckMode::Canonical;
    let err = run_bayes_explore(wrong_args, &stop)
        .await
        .expect_err("mismatched deck_mode must fail closed");
    assert!(err.to_string().contains("deck_mode mismatch"), "err={err}");

    let (run_after, eval_count_after) = {
        let w = SoloSqliteWriter::open(&db_path).await.expect("reopen");
        let snap = {
            let mut conn = w.pool().acquire().await.expect("conn");
            SoloSqliteReader::read_dataset_snapshot(&mut conn)
                .await
                .expect("snap")
        };
        w.close(false).await;
        (snap.run.expect("run"), snap.evals.len())
    };
    assert_eq!(run_after.run_id, st1.run_id);
    assert_eq!(
        run_after.notes, notes_before,
        "solo_runs.notes must stay untouched"
    );
    assert_eq!(eval_count_after, eval_count_before);
}

#[test]
fn strict_decode_rejects_corrupt_json_and_unmatched_mode_metrics() {
    let space = build_solo_multi_mode_space().expect("space");
    let cell = space.enumerate_mode_cells(0)[0];
    let cfg = cell_to_solo_config(&space, cell).expect("cfg");
    let cfg_row = lablife_store::solo::SoloDatasetConfigRow {
        config_id: cfg.config_id(),
        archetype: cfg.archetype.key().to_owned(),
        label: cfg.label.clone(),
        is_control: false,
        config_json: String::new(),
        total: 0.0,
        sk: 0.0,
        dr: 0.0,
        tn: 0.0,
        ae: 0.0,
        sf: 0.0,
        mn: 0.0,
        pass_phase0: false,
        notes: String::new(),
    };
    let bad_ev = lablife_store::solo::SoloDatasetEvalRow {
        config_id: cfg.config_id(),
        agent_tier: "rnd".to_owned(),
        num_games: 2,
        win_rate: 0.0,
        avg_turns: 8.0,
        avg_progress_norm: 0.2,
        zero_exit_rate: 0.0,
        pure_rotary_rate: 0.0,
        stall_rotary_rate: Some(0.0),
        unique_coord_ratio: 1.0,
        charm_cmd_pick_rate: 0.5,
        charm_cmd_offer_rate: 1.0,
        sanctuary_use_rate: 0.0,
        clutch_rate: 0.0,
        walking_dead_frac: 0.0,
        avg_q_gap: 0.0,
        avg_max_no_progress: 0.0,
        min_power_pick_rate: 0.0,
        defeat_reasons_json: "{broken".to_owned(),
        power_offered_json: "[]".to_owned(),
        power_picked_json: "[]".to_owned(),
        mode_metrics_json: "{}".to_owned(),
    };
    assert!(
        dataset_eval_to_summary_strict(&cfg_row, &bad_ev).is_err(),
        "corrupt JSON must fail strict decode"
    );

    let snap = lablife_store::solo::SoloDatasetSnapshot {
        run: None,
        configs: vec![cfg_row],
        evals: vec![bad_ev],
        ablations: Vec::new(),
    };
    assert!(
        load_persisted_eval_states(&snap).is_err(),
        "load_persisted_eval_states must fail closed on corrupt eval row"
    );

    let cards = build_canonical_cards(SoloDeckMode::Canonical)
        .expect("cards")
        .expect("canonical");
    let (p1, _) =
        eval_tier_range_for_deck_mode(&cfg, Some(&cards), SoloAgentTier::Random, 0, 2, "mm")
            .expect("p1");
    let (mut p2, _) =
        eval_tier_range_for_deck_mode(&cfg, Some(&cards), SoloAgentTier::Random, 2, 4, "mm")
            .expect("p2");
    p2.mode_metrics
        .insert("extra_only_in_delta".to_owned(), 1.0);
    assert!(
        merge_eval_summaries(&cfg, &p1, &p2)
            .expect_err("one-sided mode_metrics key must fail")
            .to_string()
            .contains("mismatched mode_metrics key")
    );
}

#[test]
fn deepen_backfills_missing_oracle_tier() {
    let space = build_solo_multi_mode_space().expect("space");
    let cell = space.enumerate_mode_cells(0)[0];
    let cfg = cell_to_solo_config(&space, cell).expect("cfg");
    let cards = build_canonical_cards(SoloDeckMode::Canonical)
        .expect("cards")
        .expect("canonical");
    let params = EvalStageParams {
        run_id: "r",
        games: 2,
        az_sims: 4,
        oracle_games: 2,
        base_mp_bgg: 7.40,
        solo_voter_share: 0.22,
    };
    let promo = evaluate_cell_high(&space, cell, Some(&cards), None, &[], &params).expect("promo");
    let mut st = PersistedCellEvalState::default();
    st.record_outcome(&cfg, &promo.eval_rows, &promo.ablation_rows)
        .expect("record");
    st.summaries_by_tier.remove("orc128");
    let deepened = deepen_cell_high(&space, cell, 4, Some(&cards), None, &st, &params)
        .expect("deepen must backfill missing orc128");
    assert_eq!(deepened.delta_oracle_games, 4);
    assert!(
        deepened
            .cell_outcome
            .eval_rows
            .iter()
            .any(|e| e.agent_tier == "orc128" && e.num_games == 4)
    );
}

#[tokio::test]
#[ignore = "read-only live Wave 6.5 positive control; set LABLIFE_VERIFY_WAVE65_DB"]
async fn replay_live_wave65_rnd_matches_stored_bit_for_bit() {
    let db_path = std::path::PathBuf::from(
        std::env::var("LABLIFE_VERIFY_WAVE65_DB").expect("set LABLIFE_VERIFY_WAVE65_DB"),
    );
    let reader = SoloSqliteReader::open_read_only(&db_path)
        .await
        .expect("open wave65 ro");
    let snap = {
        let mut conn = reader.pool().acquire().await.expect("conn");
        SoloSqliteReader::read_dataset_snapshot(&mut conn)
            .await
            .expect("snap")
    };
    reader.close().await;

    let ev = snap
        .evals
        .iter()
        .find(|e| e.agent_tier == "rnd" && e.num_games == 96)
        .expect("find rnd 96 row");
    let cfg_row = snap
        .configs
        .iter()
        .find(|c| c.config_id == ev.config_id && !c.is_control)
        .expect("find cfg row");
    let stored = dataset_eval_to_summary_strict(cfg_row, ev).expect("strict decode");
    let cfg: lablife_solo::config::SoloConfig =
        serde_json::from_str(&cfg_row.config_json).expect("decode SoloConfig");
    let prefix = super::eval_cell::mode_seed_prefix("high", cfg.archetype.key());
    let (replayed, _) =
        eval_tier_range_for_deck_mode(&cfg, None, SoloAgentTier::Random, 0, 96, &prefix)
            .expect("replay rnd 0..96 per-seed");

    assert_eq!(
        replayed.power_offered, stored.power_offered,
        "power_offered bit-exact"
    );
    assert_eq!(
        replayed.power_picked, stored.power_picked,
        "power_picked bit-exact"
    );
    assert_eq!(
        replayed.defeat_reasons, stored.defeat_reasons,
        "defeat_reasons bit-exact"
    );
    assert_close(
        "win_rate",
        f64::from(replayed.win_rate),
        f64::from(stored.win_rate),
        1e-6,
    );
    assert_close(
        "avg_turns",
        f64::from(replayed.avg_turns),
        f64::from(stored.avg_turns),
        1e-6,
    );
    eprintln!(
        "LIVE WAVE 6.5 REPLAY OK: {} ({}) power_offered/power_picked/defeat_reasons BIT-EXACT!",
        cfg_row.label, cfg_row.config_id
    );
}

#[tokio::test]
async fn resume_rejects_legacy_wave6_and_non_bayes_runs_before_insert_run() {
    let space = build_solo_multi_mode_space().expect("space");
    let cell = space.enumerate_mode_cells(0)[0];
    let cfg = cell_to_solo_config(&space, cell).expect("cfg");
    let stop = AtomicBool::new(false);

    for (run_id, score_notes, expected_substr) in [
        (
            "bayes-explore-legacy-w6",
            "v3-stabilized: SK+DR+TN+AE+SF+MN",
            "incompatible score version",
        ),
        (
            "wave5-sweep-run",
            "v3.5-rebalanced: SK(gated)+DR+TN+AE+SF+MN",
            "non-bayes-explore DB",
        ),
    ] {
        let dir = tempfile::Builder::new()
            .prefix("lablife-solo-legacy-reject-")
            .tempdir()
            .expect("tempdir");
        let db_path = dir.path().join("legacy.sqlite");
        let writer = SoloSqliteWriter::open(&db_path).await.expect("open db");
        let orig_notes = "Cross-Mode Solo Bayes Explorer | engine=heuristic | deck=per-seed | model=none(heuristic)";
        let meta =
            lablife_store::io::RunMetadata::capture("test", run_id, None, Some("1".to_owned()));
        writer
            .insert_run(run_id, &meta, 96, orig_notes)
            .await
            .expect("insert legacy run");
        let cfg_row = super::eval_cell::to_config_row(&cfg).expect("cfg row");
        let score_row = lablife_store::solo::SoloScoreRow {
            run_id: run_id.to_owned(),
            config_id: cfg.config_id(),
            total: 70.0,
            sk: 70.0,
            dr: 70.0,
            tn: 70.0,
            ae: 70.0,
            sf: 70.0,
            mn: 70.0,
            pass_phase0: true,
            notes: score_notes.to_owned(),
        };
        writer
            .upsert_cell_atomic(&cfg_row, &[], &score_row, &[])
            .await
            .expect("insert legacy cell");
        writer.close(false).await;

        let mut args = BayesExploreArgs::with_defaults(db_path.clone(), None);
        args.batches = 1;
        args.deck_mode = SoloDeckMode::PerSeed;
        args.seed_anchors = false;
        let err = run_bayes_explore(args, &stop)
            .await
            .expect_err("incompatible DB must fail before insert_run");
        assert!(
            err.to_string().contains(expected_substr),
            "expected `{expected_substr}` in `{err}`"
        );

        let reader = SoloSqliteReader::open_read_only(&db_path)
            .await
            .expect("reopen ro");
        let snap = {
            let mut conn = reader.pool().acquire().await.expect("conn");
            SoloSqliteReader::read_dataset_snapshot(&mut conn)
                .await
                .expect("snap")
        };
        reader.close().await;
        let run_after = snap.run.expect("run row");
        assert_eq!(run_after.run_id, run_id);
        assert_eq!(
            run_after.notes, orig_notes,
            "solo_runs.notes must remain untouched on rejected resume"
        );
    }
}

#[test]
fn mid_deepen_mask_change_triggers_replan_instead_of_idle() {
    let dir = tempfile::Builder::new()
        .prefix("lablife-solo-replan-")
        .tempdir()
        .expect("tempdir");
    let cfg_path = dir.path().join("solo-sweep-config.json");
    let space = build_solo_multi_mode_space().expect("space");
    let sampler = MultiModeSamplerConfig {
        screen_budget: 1,
        promote_budget: 1,
        min_per_mode_screen: 1,
        frontier_alpha: 0.75,
    };
    let mut cfg_a = space.default_sweep_config(sampler);
    cfg_a.enabled_modes = vec![MODE_SHADOW_HUNT.to_owned()];
    std::fs::write(&cfg_path, serde_json::to_string(&cfg_a).expect("json a")).expect("write a");

    let mut state = super::sweep_reload::SweepReloadState::new(cfg_path.clone(), sampler);
    state.reload(&space);
    let prev_mask = state.active_mask.clone();
    state.reload(&space);
    assert_eq!(
        state.active_mask, prev_mask,
        "unchanged config must not trigger replan"
    );

    let mut cfg_b = cfg_a;
    cfg_b.enabled_modes = vec!["patron-tour".to_owned()];
    std::fs::write(&cfg_path, serde_json::to_string(&cfg_b).expect("json b")).expect("write b");
    state.reload(&space);
    let replan = state.active_mask != prev_mask;
    assert!(
        replan,
        "mask change must trigger replan instead of idle wait"
    );
}
