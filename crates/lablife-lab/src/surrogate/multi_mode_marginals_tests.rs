use super::*;
use crate::surrogate::{
    EvalFidelity, FactorAxisSpec, ModeSliceSpec, MultiModeCellId, MultiModeObservation,
    MultiModeSamplerConfig, MultiModeSpaceSpec, MultiModeSurrogateConfig, SoloFactorSpaceSpec,
    estimate_solo_obs_se, fit_multi_mode_surrogate,
};
use std::collections::BTreeMap;

fn test_space() -> MultiModeFactorSpace {
    let spec = MultiModeSpaceSpec {
        modes: vec![ModeSliceSpec {
            mode_id: "m1".to_owned(),
            space: SoloFactorSpaceSpec {
                axes: vec![
                    FactorAxisSpec {
                        name: "primary".to_owned(),
                        levels: vec!["bad".to_owned(), "mid".to_owned(), "good".to_owned()],
                    },
                    FactorAxisSpec {
                        name: "companion".to_owned(),
                        levels: vec!["low".to_owned(), "high".to_owned()],
                    },
                    FactorAxisSpec {
                        name: "nuisance".to_owned(),
                        levels: vec!["n0".to_owned(), "n1".to_owned(), "n2".to_owned()],
                    },
                ],
                forbidden_pairs: Vec::new(),
                interactions: Vec::new(),
            },
        }],
        shared_axes: Vec::new(),
    };
    MultiModeFactorSpace::try_new(&spec).unwrap_or_else(|e| unreachable!("valid space: {e}"))
}

#[test]
fn marginal_axis_posterior_recovers_unconfounded_order_and_tight_covariance() {
    let space = test_space();
    let mut obs = Vec::new();
    for cell in space.enumerate_mode_cells(0) {
        let levels = space
            .cell_axis_levels(cell)
            .unwrap_or_else(|e| unreachable!("valid cell: {e}"));
        let p_eff = match levels.get("primary").map(String::as_str) {
            Some("good") => 8.0,
            Some("mid") => 4.0,
            _ => 0.0,
        };
        let c_eff = match levels.get("companion").map(String::as_str) {
            Some("high") => 10.0,
            _ => 0.0,
        };
        if levels.get("primary").map(String::as_str) == Some("bad")
            && levels.get("companion").map(String::as_str) == Some("low")
        {
            continue;
        }
        obs.push(MultiModeObservation {
            cell: MultiModeCellId {
                mode_idx: 0,
                local_cell_idx: cell.local_cell_idx,
            },
            fidelity: EvalFidelity::High,
            score: 70.0 + p_eff + c_eff,
            score_se: 0.5,
            appeal: 7.2,
            appeal_se: 0.05,
        });
    }
    let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
        .unwrap_or_else(|e| unreachable!("fit: {e}"));
    let axes = surr
        .predict_marginal_axes_for_mode(&space, 0)
        .unwrap_or_else(|e| unreachable!("marginals: {e}"));
    assert_eq!(axes.len(), 3);
    let prim = &axes[0];
    assert_eq!(prim.axis_name, "primary");
    assert_eq!(prim.coherent_counts, vec![6, 6, 6]);
    assert!(prim.level_means[2] > prim.level_means[1] + 2.0);
    assert!(prim.level_means[1] > prim.level_means[0] + 2.0);
    let k = 3;
    let var_gb = prim.cov_matrix[2 * k + 2] + prim.cov_matrix[0] - 2.0 * prim.cov_matrix[2 * k];
    assert!(var_gb.is_finite() && var_gb > 0.0 && var_gb < 100.0);
}

fn make_patron_like_spec(with_forbidden: bool) -> MultiModeSpaceSpec {
    let mut motion_levels = vec!["rotate".to_owned(), "wander".to_owned()];
    let mut selfie_levels = vec!["false".to_owned(), "true".to_owned()];
    let mut forbidden_pairs = Vec::new();
    if with_forbidden {
        motion_levels.push("legacy".to_owned());
        selfie_levels.push("legacy-only".to_owned());
        forbidden_pairs.push((
            "motion".to_owned(),
            "legacy".to_owned(),
            "selfie".to_owned(),
            "false".to_owned(),
        ));
        forbidden_pairs.push((
            "motion".to_owned(),
            "legacy".to_owned(),
            "selfie".to_owned(),
            "true".to_owned(),
        ));
    }
    MultiModeSpaceSpec {
        modes: vec![ModeSliceSpec {
            mode_id: "patron-tour".to_owned(),
            space: SoloFactorSpaceSpec {
                axes: vec![
                    FactorAxisSpec {
                        name: "motion".to_owned(),
                        levels: motion_levels,
                    },
                    FactorAxisSpec {
                        name: "selfie".to_owned(),
                        levels: selfie_levels,
                    },
                    FactorAxisSpec {
                        name: "deck".to_owned(),
                        levels: vec![
                            "20".to_owned(),
                            "22".to_owned(),
                            "24".to_owned(),
                            "26".to_owned(),
                            "28".to_owned(),
                            "30".to_owned(),
                        ],
                    },
                ],
                forbidden_pairs,
                interactions: vec![(
                    "motion".to_owned(),
                    "wander".to_owned(),
                    "selfie".to_owned(),
                    "true".to_owned(),
                )],
            },
        }],
        shared_axes: Vec::new(),
    }
}

fn mk_obs(
    cell: MultiModeCellId,
    fidelity: EvalFidelity,
    score: f64,
    score_se: f64,
) -> MultiModeObservation {
    MultiModeObservation {
        cell,
        fidelity,
        score,
        score_se,
        appeal: 7.3,
        appeal_se: 0.05,
    }
}

fn contrast_var_01(post: &MarginalAxisPosterior) -> f64 {
    let k = post.level_values.len();
    post.cov_matrix[0] + post.cov_matrix[k + 1] - 2.0 * post.cov_matrix[1]
}

#[test]
fn high_only_fit_derives_base_support_and_eliminates_untested_variance() {
    let space = MultiModeFactorSpace::try_new(&make_patron_like_spec(false))
        .unwrap_or_else(|e| unreachable!("{e}"));
    let obs: Vec<_> = space
        .enumerate_mode_cells(0)
        .into_iter()
        .filter_map(|cell| {
            let lvls = space.cell_axis_levels(cell).ok()?;
            (lvls.get("selfie").map(String::as_str) == Some("false")).then(|| {
                let s = if lvls.get("motion").map(String::as_str) == Some("wander") {
                    84.0
                } else {
                    78.0
                };
                mk_obs(cell, EvalFidelity::High, s, 0.5)
            })
        })
        .collect();
    let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
        .unwrap_or_else(|e| unreachable!("{e}"));
    let v_unfilt = contrast_var_01(
        &surr
            .predict_marginal_axes_with_mask(&space, 0, None, None)
            .unwrap_or_else(|e| unreachable!("{e}"))[0],
    );
    let v_filt = contrast_var_01(
        &surr
            .predict_marginal_axes_for_mode(&space, 0)
            .unwrap_or_else(|e| unreachable!("{e}"))[0],
    );
    assert!(
        v_filt < v_unfilt * 0.75,
        "High-only fit should exclude untested companions (filt={v_filt}, unfilt={v_unfilt})"
    );
}

#[test]
fn mixed_fidelity_includes_high_only_companion_and_excludes_untested_companion() {
    let spec = MultiModeSpaceSpec {
        modes: vec![ModeSliceSpec {
            mode_id: "patron-tour".to_owned(),
            space: SoloFactorSpaceSpec {
                axes: vec![
                    FactorAxisSpec {
                        name: "motion".to_owned(),
                        levels: vec!["rotate".to_owned(), "wander".to_owned()],
                    },
                    FactorAxisSpec {
                        name: "selfie".to_owned(),
                        levels: vec!["false".to_owned(), "true".to_owned(), "untested".to_owned()],
                    },
                    FactorAxisSpec {
                        name: "deck".to_owned(),
                        levels: vec![
                            "20".to_owned(),
                            "22".to_owned(),
                            "24".to_owned(),
                            "26".to_owned(),
                            "28".to_owned(),
                            "30".to_owned(),
                        ],
                    },
                ],
                forbidden_pairs: Vec::new(),
                interactions: vec![
                    (
                        "motion".to_owned(),
                        "wander".to_owned(),
                        "selfie".to_owned(),
                        "true".to_owned(),
                    ),
                    (
                        "motion".to_owned(),
                        "wander".to_owned(),
                        "selfie".to_owned(),
                        "untested".to_owned(),
                    ),
                ],
            },
        }],
        shared_axes: Vec::new(),
    };
    let space = MultiModeFactorSpace::try_new(&spec).unwrap_or_else(|e| unreachable!("{e}"));
    let mut obs = Vec::new();
    for cell in space.enumerate_mode_cells(0) {
        let lvls = space
            .cell_axis_levels(cell)
            .unwrap_or_else(|e| unreachable!("{e}"));
        let (selfie, motion, deck) = (
            lvls.get("selfie").map(String::as_str),
            lvls.get("motion").map(String::as_str),
            lvls.get("deck").map(String::as_str),
        );
        let score = if motion == Some("wander") { 84.0 } else { 78.0 };
        if selfie == Some("false") {
            obs.push(mk_obs(cell, EvalFidelity::Screen, score, 0.6));
            if deck == Some("24") {
                obs.push(mk_obs(cell, EvalFidelity::High, score + 2.0, 0.4));
            }
        } else if selfie == Some("true") {
            let hi_score = if motion == Some("wander") { 96.0 } else { 88.0 };
            obs.push(mk_obs(cell, EvalFidelity::High, hi_score, 0.4));
        }
    }
    let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
        .unwrap_or_else(|e| unreachable!("{e}"));

    // High-only cells enter `fused_score_obs` so `selfie=true` is included in the fused support
    // (12 cells averaged per motion level: `selfie in {false, true}` x 6 decks).
    let fused = surr
        .predict_marginal_axes_for_mode(&space, 0)
        .unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(fused[0].coherent_counts, vec![12, 12]);

    // Meanwhile the untested companion (`selfie=untested`) remains excluded so its unestimated
    // interaction variance does not inflate the motion contrast.
    let v_fused = contrast_var_01(&fused[0]);
    let all_mask = vec![vec![true, true], vec![true, true, true], vec![true; 6]];
    let v_with_untested = contrast_var_01(
        &surr
            .predict_marginal_axes_with_mask(&space, 0, Some(&all_mask), None)
            .unwrap_or_else(|e| unreachable!("{e}"))[0],
    );
    assert!(
        v_fused < v_with_untested * 0.50,
        "untested companion must stay excluded from fused marginal (fused={v_fused}, with_untested={v_with_untested})"
    );
    // And `selfie=true` reflects the High-only 88/96 observations above `selfie=false` (mean ~83).
    assert!(
        fused[1].level_means[1] > fused[1].level_means[0] + 5.0,
        "High-only companion mean ({}) should clearly exceed selfie=false ({})",
        fused[1].level_means[1],
        fused[1].level_means[0]
    );
}

#[test]
fn high_score_and_se_updates_move_marginal_means_and_shrink_cov_se() {
    let space = test_space();
    let cells: Vec<_> = space.enumerate_mode_cells(0);
    let build_obs = |promoted_score: f64, hi_games: u32| -> Vec<MultiModeObservation> {
        let (hi_se, hi_ase) = estimate_solo_obs_se(
            EvalFidelity::High,
            0.45,
            hi_games,
            0.48,
            hi_games,
            Some((0.5, hi_games)),
        );
        let (sc_se, sc_ase) = estimate_solo_obs_se(EvalFidelity::Screen, 0.45, 32, 0.45, 32, None);
        cells
            .iter()
            .flat_map(|&cell| {
                let lvls = space
                    .cell_axis_levels(cell)
                    .unwrap_or_else(|e| unreachable!("{e}"));
                let prim = lvls.get("primary").map(String::as_str);
                let base_score = match prim {
                    Some("good") => 78.0,
                    Some("mid") => 74.0,
                    _ => 70.0,
                };
                let mut v = vec![MultiModeObservation {
                    cell,
                    fidelity: EvalFidelity::Screen,
                    score: base_score,
                    score_se: sc_se,
                    appeal: 7.0,
                    appeal_se: sc_ase,
                }];
                if prim == Some("good") {
                    v.push(MultiModeObservation {
                        cell,
                        fidelity: EvalFidelity::High,
                        score: promoted_score,
                        score_se: hi_se,
                        appeal: 7.3,
                        appeal_se: hi_ase,
                    });
                } else if prim == Some("mid") {
                    v.push(MultiModeObservation {
                        cell,
                        fidelity: EvalFidelity::High,
                        score: 76.0,
                        score_se: hi_se,
                        appeal: 7.2,
                        appeal_se: hi_ase,
                    });
                }
                v
            })
            .collect()
    };

    let cfg = MultiModeSurrogateConfig::default();
    let fit_96_lo = fit_multi_mode_surrogate(&space, &build_obs(80.0, 96), &cfg)
        .unwrap_or_else(|e| unreachable!("{e}"));
    let fit_96_hi = fit_multi_mode_surrogate(&space, &build_obs(92.0, 96), &cfg)
        .unwrap_or_else(|e| unreachable!("{e}"));
    let fit_768 = fit_multi_mode_surrogate(&space, &build_obs(80.0, 768), &cfg)
        .unwrap_or_else(|e| unreachable!("{e}"));
    let fit_3072 = fit_multi_mode_surrogate(&space, &build_obs(80.0, 3072), &cfg)
        .unwrap_or_else(|e| unreachable!("{e}"));

    let m_lo = &fit_96_lo
        .predict_marginal_axes_for_mode(&space, 0)
        .unwrap_or_else(|e| unreachable!("{e}"))[0];
    let m_hi = &fit_96_hi
        .predict_marginal_axes_for_mode(&space, 0)
        .unwrap_or_else(|e| unreachable!("{e}"))[0];
    assert!(
        m_hi.level_means[2] > m_lo.level_means[2] + 3.0,
        "raising promoted High score must raise `good` marginal mean ({} vs {})",
        m_hi.level_means[2],
        m_lo.level_means[2]
    );
    // Stage A `score_base` stays completely frozen on Screen rows.
    assert_eq!(
        fit_96_lo.score_base_fit().beta,
        fit_96_hi.score_base_fit().beta
    );

    let p96 = &fit_96_lo
        .predict_marginal_axes_for_mode(&space, 0)
        .unwrap_or_else(|e| unreachable!("{e}"))[0];
    let p768 = &fit_768
        .predict_marginal_axes_for_mode(&space, 0)
        .unwrap_or_else(|e| unreachable!("{e}"))[0];
    let p3072 = &fit_3072
        .predict_marginal_axes_for_mode(&space, 0)
        .unwrap_or_else(|e| unreachable!("{e}"))[0];
    let k = 3;
    let var96 = p96.cov_matrix[2 * k + 2];
    let var768 = p768.cov_matrix[2 * k + 2];
    let var3072 = p3072.cov_matrix[2 * k + 2];
    assert!(
        var768 < var96 && var3072 < var768,
        "deepening High 96->768->3072 must strictly shrink marginal variance: {var96} -> {var768} -> {var3072}"
    );
}

#[test]
fn screen_only_cells_stay_in_fused_marginal_preventing_frontier_bias() {
    let space = test_space();
    let mut obs = Vec::new();
    for cell in space.enumerate_mode_cells(0) {
        let lvls = space
            .cell_axis_levels(cell)
            .unwrap_or_else(|e| unreachable!("{e}"));
        let prim = lvls.get("primary").map(String::as_str);
        let comp = lvls.get("companion").map(String::as_str);
        let (sc, hi) = match prim {
            Some("bad") => (60.0, (comp == Some("high")).then_some(70.0)),
            Some("mid") => (72.0, Some(72.0)),
            _ => (78.0, Some(78.0)),
        };
        obs.push(mk_obs(cell, EvalFidelity::Screen, sc, 1.5));
        if let Some(h) = hi {
            obs.push(mk_obs(cell, EvalFidelity::High, h, 0.8));
        }
    }
    let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
        .unwrap_or_else(|e| unreachable!("{e}"));
    let prim = &surr
        .predict_marginal_axes_for_mode(&space, 0)
        .unwrap_or_else(|e| unreachable!("{e}"))[0];
    // High-only promotes for `bad` only saw the high-scoring `companion=high` slice (+10),
    // while Screen-only rows kept `bad` anchored low so `mid` still soundly beats `bad`.
    assert!(
        prim.level_means[1] > prim.level_means[0] + 3.0,
        "Screen-only rows must prevent frontier promotion bias (mid={}, bad={})",
        prim.level_means[1],
        prim.level_means[0]
    );
}

#[test]
fn shadow_hunt_active_mask_scoping_zeroes_imbalance_penalty_for_observed_slice() {
    let spec = MultiModeSpaceSpec {
        modes: vec![ModeSliceSpec {
            mode_id: "shadow-hunt".to_owned(),
            space: SoloFactorSpaceSpec {
                axes: vec![
                    FactorAxisSpec {
                        name: "torches".to_owned(),
                        levels: vec!["2".to_owned(), "3".to_owned(), "4".to_owned()],
                    },
                    FactorAxisSpec {
                        name: "open_goal_count".to_owned(),
                        levels: vec!["2".to_owned(), "3".to_owned()],
                    },
                    FactorAxisSpec {
                        name: "stalker_stun_on_match".to_owned(),
                        levels: vec!["false".to_owned(), "true".to_owned()],
                    },
                    FactorAxisSpec {
                        name: "deck_size".to_owned(),
                        levels: vec![
                            "24".to_owned(),
                            "26".to_owned(),
                            "28".to_owned(),
                            "30".to_owned(),
                        ],
                    },
                    FactorAxisSpec {
                        name: "goal_entries_to_bank".to_owned(),
                        levels: vec!["1".to_owned(), "2".to_owned()],
                    },
                    FactorAxisSpec {
                        name: "target_points".to_owned(),
                        levels: vec![
                            "6".to_owned(),
                            "8".to_owned(),
                            "9".to_owned(),
                            "10".to_owned(),
                        ],
                    },
                ],
                forbidden_pairs: Vec::new(),
                interactions: Vec::new(),
            },
        }],
        shared_axes: Vec::new(),
    };
    let space = MultiModeFactorSpace::try_new(&spec).unwrap_or_else(|e| unreachable!("{e}"));
    let mut obs = Vec::new();
    for cell in space.enumerate_mode_cells(0) {
        let lvls = space
            .cell_axis_levels(cell)
            .unwrap_or_else(|e| unreachable!("{e}"));
        let torches = lvls["torches"].as_str();
        let ogc = lvls["open_goal_count"].as_str();
        let stun = lvls["stalker_stun_on_match"].as_str();
        let deck = lvls["deck_size"].as_str();
        let bank = lvls["goal_entries_to_bank"].as_str();
        let tp = lvls["target_points"].as_str();

        let is_active_chassis = torches == "3" && ogc == "3" && stun == "false";
        let inter = if torches == "2" && tp == "8" {
            8.0
        } else if torches == "4" && tp == "9" {
            -8.0
        } else if ogc == "2" && tp == "8" {
            -6.0
        } else if deck == "30" && tp == "10" {
            1.5
        } else {
            0.0
        };
        let deck_eff = match deck {
            "30" => 3.0,
            "28" => 2.5,
            "26" => 1.0,
            _ => 0.0,
        };
        let score = 75.0 + deck_eff + if bank == "2" { 1.0 } else { -1.0 } + inter;

        if is_active_chassis && tp != "6" {
            // All 24 active cells observed at High 768g.
            obs.push(mk_obs(cell, EvalFidelity::High, score, 0.5));
        } else if is_active_chassis && tp == "6" && deck == "24" {
            // Disabled `target_points=6` observed only at `deck_size=24` (genuinely imbalanced).
            obs.push(mk_obs(cell, EvalFidelity::High, score, 0.5));
        } else if !is_active_chassis && tp != "10" && tp != "6" {
            // Historical disabled companion rows only exist for `target_points in {8, 9}`,
            // creating imbalance on `target_points=10` when unscoped!
            obs.push(mk_obs(cell, EvalFidelity::High, score, 0.6));
        }
    }

    let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
        .unwrap_or_else(|e| unreachable!("{e}"));
    let mut cfg = space.default_sweep_config(MultiModeSamplerConfig {
        screen_budget: 12,
        promote_budget: 4,
        min_per_mode_screen: 1,
        frontier_alpha: 0.65,
    });
    let mut sh = BTreeMap::new();
    sh.insert("torches".to_owned(), vec!["3".to_owned()]);
    sh.insert("open_goal_count".to_owned(), vec!["3".to_owned()]);
    sh.insert("stalker_stun_on_match".to_owned(), vec!["false".to_owned()]);
    sh.insert(
        "deck_size".to_owned(),
        vec![
            "24".to_owned(),
            "26".to_owned(),
            "28".to_owned(),
            "30".to_owned(),
        ],
    );
    sh.insert(
        "goal_entries_to_bank".to_owned(),
        vec!["1".to_owned(), "2".to_owned()],
    );
    sh.insert(
        "target_points".to_owned(),
        vec!["8".to_owned(), "9".to_owned(), "10".to_owned()],
    );
    cfg.modes.insert("shadow-hunt".to_owned(), sh);
    let mask = space
        .compile_active_mask(&cfg)
        .unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(mask.active_cell_count(), 24);

    let unscoped = surr
        .predict_marginal_axes_for_mode(&space, 0)
        .unwrap_or_else(|e| unreachable!("{e}"));
    let scoped = surr
        .predict_marginal_axes_for_mode_scoped(&space, 0, Some(&mask))
        .unwrap_or_else(|e| unreachable!("{e}"));

    // Exact HC2-only scoped variance (no imbalance tracker) verifies zero extrapolation penalty.
    let scoped_levels = vec![
        vec![false, true, false],
        vec![false, true],
        vec![true, false],
        vec![true, true, true, true],
        vec![true, true],
        vec![true, true, true, true],
    ];
    let hc2_only = surr
        .predict_marginal_axes_with_mask(&space, 0, Some(&scoped_levels), None)
        .unwrap_or_else(|e| unreachable!("{e}"));

    let tp_unscoped = &unscoped[5];
    let tp_scoped = &scoped[5];
    let tp_hc2 = &hc2_only[5];
    let k = 4;
    // Active levels `8, 9, 10` (indices 1, 2, 3) have ZERO artificial extrapolation penalty.
    for lvl in 1..4 {
        let v_scoped = tp_scoped.cov_matrix[lvl * k + lvl];
        let v_hc2 = tp_hc2.cov_matrix[lvl * k + lvl];
        assert!(
            (v_scoped - v_hc2).abs() < 1e-12,
            "active target_points index {lvl} must have zero extrapolation penalty (scoped={v_scoped}, hc2={v_hc2})"
        );
    }
    // Unscoped `target_points=10` (index 3) had strictly higher variance from disabled companions.
    assert!(
        tp_unscoped.cov_matrix[3 * k + 3] > tp_scoped.cov_matrix[3 * k + 3],
        "unscoped target_points=10 variance ({}) must exceed scoped ({})",
        tp_unscoped.cov_matrix[3 * k + 3],
        tp_scoped.cov_matrix[3 * k + 3]
    );
    // Disabled `target_points=6` (index 0) is genuinely imbalanced on `deck_size=24`, so it
    // retains a strictly positive extrapolation penalty.
    assert!(
        tp_scoped.cov_matrix[0] > tp_hc2.cov_matrix[0],
        "imbalanced level target_points=6 must retain positive extrapolation variance (scoped={}, hc2={})",
        tp_scoped.cov_matrix[0],
        tp_hc2.cov_matrix[0]
    );
}

#[test]
fn forbidden_pair_fallback_isolates_tested_submatrix_and_avoids_nan() {
    let space = MultiModeFactorSpace::try_new(&make_patron_like_spec(true))
        .unwrap_or_else(|e| unreachable!("{e}"));
    let obs: Vec<_> = space
        .enumerate_mode_cells(0)
        .into_iter()
        .filter_map(|cell| {
            let lvls = space.cell_axis_levels(cell).ok()?;
            let (selfie, motion) = (
                lvls.get("selfie").map(String::as_str),
                lvls.get("motion").map(String::as_str),
            );
            (selfie == Some("false") && motion != Some("legacy")).then(|| {
                let s = if motion == Some("wander") { 85.0 } else { 77.0 };
                mk_obs(cell, EvalFidelity::Screen, s, 0.6)
            })
        })
        .collect();
    let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
        .unwrap_or_else(|e| unreachable!("{e}"));
    let posts = surr
        .predict_marginal_axes_for_mode(&space, 0)
        .unwrap_or_else(|e| unreachable!("{e}"));
    let motion = &posts[0];
    assert_eq!(motion.level_values, vec!["rotate", "wander", "legacy"]);
    assert_eq!(motion.coherent_counts, vec![6, 6, 6]);
    assert!(motion.level_means.iter().all(|m| m.is_finite()));
    let adapter = space
        .mode_adapter(0)
        .unwrap_or_else(|| unreachable!("mode 0"));
    let basis = adapter.basis();
    let sp = adapter.space();
    let marg_fit = surr
        .mode_score_marginal_fit(0)
        .unwrap_or_else(|| unreachable!("marginal fit"));
    let delta_m = surr.mode_score_delta(0).0;
    let mut exact_xbars = Vec::new();
    for (lvl_idx, lvl_name) in ["rotate", "wander"].iter().enumerate() {
        let mut xbar = vec![0.0f64; marg_fit.dim];
        for cell in space.enumerate_mode_cells(0) {
            let lvls = space
                .cell_axis_levels(cell)
                .unwrap_or_else(|e| unreachable!("{e}"));
            if lvls.get("selfie").map(String::as_str) == Some("false")
                && lvls.get("motion").map(String::as_str) == Some(*lvl_name)
            {
                let coords = sp
                    .decode_index(cell.local_cell_idx)
                    .unwrap_or_else(|| unreachable!("coords"));
                let row = basis
                    .encode_coords(&coords)
                    .unwrap_or_else(|e| unreachable!("{e}"));
                for (&c, &v) in row.idx.iter().zip(row.val.iter()) {
                    xbar[usize::from(c)] += v / 6.0;
                }
            }
        }
        let exact_mean = delta_m
            + xbar
                .iter()
                .zip(&marg_fit.beta)
                .map(|(x, b)| x * b)
                .sum::<f64>();
        assert!((motion.level_means[lvl_idx] - exact_mean).abs() < 1e-11);
        exact_xbars.push(xbar);
    }
    let k = motion.level_values.len();
    let expected_cov_beta = surr
        .calibrated_mode_score_marginal_cov(&space, 0)
        .unwrap_or_else(|e| unreachable!("{e}"))
        .unwrap_or_else(|| unreachable!("cov"));
    for i in 0..2 {
        for j in 0..2 {
            let expected_cov: f64 = (0..marg_fit.dim)
                .map(|r| {
                    (0..marg_fit.dim)
                        .map(|c| {
                            exact_xbars[i][r]
                                * expected_cov_beta[r * marg_fit.dim + c]
                                * exact_xbars[j][c]
                        })
                        .sum::<f64>()
                })
                .sum();
            assert!((motion.cov_matrix[i * k + j] - expected_cov).abs() < 1e-11);
        }
    }
    let v_tested = contrast_var_01(motion);
    let v_unfilt = contrast_var_01(
        &surr
            .predict_marginal_axes_with_mask(&space, 0, None, None)
            .unwrap_or_else(|e| unreachable!("{e}"))[0],
    );
    assert!(
        v_tested < v_unfilt * 0.85,
        "tested submatrix must stay isolated (tested={v_tested}, unfilt={v_unfilt})"
    );
}

#[test]
fn cross_mode_shared_axis_does_not_contaminate_mode_local_marginals() {
    let make_slice = |mode_id: &str, extra_levels: &[&str]| ModeSliceSpec {
        mode_id: mode_id.to_owned(),
        space: SoloFactorSpaceSpec {
            axes: vec![
                FactorAxisSpec {
                    name: "deck_size".to_owned(),
                    levels: vec![
                        "24".to_owned(),
                        "26".to_owned(),
                        "28".to_owned(),
                        "30".to_owned(),
                    ],
                },
                FactorAxisSpec {
                    name: "nuisance".to_owned(),
                    levels: extra_levels.iter().map(|s| (*s).to_owned()).collect(),
                },
            ],
            forbidden_pairs: Vec::new(),
            interactions: Vec::new(),
        },
    };
    let space = MultiModeFactorSpace::try_new(&MultiModeSpaceSpec {
        modes: vec![
            make_slice("mode_a", &["n0", "n1", "n2"]),
            make_slice(
                "mode_b",
                &[
                    "m0", "m1", "m2", "m3", "m4", "m5", "m6", "m7", "m8", "m9", "m10", "m11",
                    "m12", "m13", "m14",
                ],
            ),
        ],
        shared_axes: vec!["deck_size".to_owned()],
    })
    .unwrap_or_else(|e| unreachable!("{e}"));

    let mut obs = Vec::new();
    // Mode A (12 rows): strong +8 slope on shared `deck_size`.
    for cell in space.enumerate_mode_cells(0) {
        let lvls = space
            .cell_axis_levels(cell)
            .unwrap_or_else(|e| unreachable!("{e}"));
        let eff = match lvls["deck_size"].as_str() {
            "24" => 0.0,
            "26" => 2.5,
            "28" => 5.5,
            _ => 8.0,
        };
        obs.push(mk_obs(cell, EvalFidelity::High, 80.0 + eff, 0.6));
    }
    // Mode B (60 rows, 5x larger): strong -8 slope on shared `deck_size`.
    for cell in space.enumerate_mode_cells(1) {
        let lvls = space
            .cell_axis_levels(cell)
            .unwrap_or_else(|e| unreachable!("{e}"));
        let eff = match lvls["deck_size"].as_str() {
            "24" => 8.0,
            "26" => 5.5,
            "28" => 2.5,
            _ => 0.0,
        };
        obs.push(mk_obs(cell, EvalFidelity::High, 80.0 + eff, 0.6));
    }

    let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
        .unwrap_or_else(|e| unreachable!("{e}"));
    let ma = &surr
        .predict_marginal_axes_for_mode_scoped(&space, 0, None)
        .unwrap_or_else(|e| unreachable!("{e}"))[0];
    let mb = &surr
        .predict_marginal_axes_for_mode_scoped(&space, 1, None)
        .unwrap_or_else(|e| unreachable!("{e}"))[0];

    let slope_a = ma.level_means[3] - ma.level_means[0];
    let slope_b = mb.level_means[3] - mb.level_means[0];
    assert!(
        slope_a > 7.5
            && ma.level_means[3] > ma.level_means[2]
            && ma.level_means[2] > ma.level_means[1]
            && ma.level_means[1] > ma.level_means[0],
        "mode_a must retain +8 slope without mode_b contamination: means={:?}",
        ma.level_means
    );
    assert!(
        slope_b < -7.5
            && mb.level_means[0] > mb.level_means[1]
            && mb.level_means[1] > mb.level_means[2]
            && mb.level_means[2] > mb.level_means[3],
        "mode_b must retain -8 slope without mode_a contamination: means={:?}",
        mb.level_means
    );

    // An unobserved mode returns clean NaN-mean untested posteriors without erroring.
    let empty_surr = fit_multi_mode_surrogate(
        &space,
        &obs.into_iter()
            .filter(|o| o.cell.mode_idx == 0)
            .collect::<Vec<_>>(),
        &MultiModeSurrogateConfig::default(),
    )
    .unwrap_or_else(|e| unreachable!("{e}"));
    let empty_b = empty_surr
        .predict_marginal_axes_for_mode_scoped(&space, 1, None)
        .unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(empty_b[0].coherent_counts, vec![0; 4]);
    assert!(empty_b[0].level_means.iter().all(|v| v.is_nan()));
}

#[test]
fn decoupled_tau2_pulls_marginal_mean_and_se_toward_deepened_high_cell() {
    let space = test_space();
    let cells = space.enumerate_mode_cells(0);
    // Construct a conflicting-precision dataset: `good` has 5 noisy 96g cells at 75.0 and
    // 1 deepened cell at 87.0 whose game count progresses 96 -> 768 -> 3072.
    // With decoupled `tau2` (NOT frozen at 100.0), deepening pulls `good`'s marginal mean
    // sharply upward toward 87.0 and strictly shrinks its marginal SE.
    let fit_at_games = |deep_games: u32, target_score: f64, all_same_games: bool| {
        let (se_96, ase_96) =
            estimate_solo_obs_se(EvalFidelity::High, 0.45, 96, 0.48, 96, Some((0.5, 96)));
        let (se_deep, ase_deep) = estimate_solo_obs_se(
            EvalFidelity::High,
            0.45,
            deep_games,
            0.48,
            deep_games,
            Some((0.5, deep_games)),
        );
        let obs: Vec<_> = cells
            .iter()
            .map(|&cell| {
                let lvls = space
                    .cell_axis_levels(cell)
                    .unwrap_or_else(|e| unreachable!("{e}"));
                let is_good = lvls["primary"] == "good";
                let is_target_cell =
                    is_good && lvls["companion"] == "high" && lvls["nuisance"] == "n2";
                let (score, score_se, appeal_se) = if is_target_cell {
                    (target_score, se_deep, ase_deep)
                } else if all_same_games {
                    let base = if is_good { 75.5 } else { 74.0 };
                    let bump = if lvls["nuisance"] == "n2" { 0.4 } else { -0.2 };
                    (base + bump, se_deep, ase_deep)
                } else if is_good {
                    (75.0, se_96, ase_96)
                } else {
                    (74.0, se_96, ase_96)
                };
                MultiModeObservation {
                    cell,
                    fidelity: EvalFidelity::High,
                    score,
                    score_se,
                    appeal: 7.2,
                    appeal_se,
                }
            })
            .collect();
        fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
            .unwrap_or_else(|e| unreachable!("{e}"))
    };

    // 1. Conflicting +12 pt outlier: decoupled `tau2` (not frozen at 100.0) lets deepening
    //    `96g -> 768g -> 3072g` pull `good`'s marginal mean sharply toward 87.0.
    let s96 = fit_at_games(96, 87.0, false);
    let s768 = fit_at_games(768, 87.0, false);
    let s3072 = fit_at_games(3072, 87.0, false);

    let tau2_3072 = s3072
        .mode_score_marginal_fit(0)
        .unwrap_or_else(|| unreachable!("mode 0 fit"))
        .tau2;
    assert!(
        tau2_3072 < 25.0,
        "decoupled marginal tau2 must not stay clamped at 100.0 (got {tau2_3072})"
    );
    assert!(
        s3072.score_base_fit().tau2 >= 100.0 - 1e-9,
        "Stage A score_base tau2 must stay untouched"
    );

    let mean_of = |s: &MultiModeSurrogate| {
        s.predict_marginal_axes_for_mode_scoped(&space, 0, None)
            .unwrap_or_else(|e| unreachable!("{e}"))[0]
            .level_means[2]
    };
    let (mean96, mean768, mean3072) = (mean_of(&s96), mean_of(&s768), mean_of(&s3072));
    assert!(
        mean3072 > mean768 && mean768 > mean96 && mean3072 - mean96 > 1.0,
        "deepening High cell must pull marginal mean meaningfully upward: {mean96:.3} -> {mean768:.3} -> {mean3072:.3}"
    );

    // 2. Consistent surface deepening (`96g -> 768g -> 3072g`): decoupled `tau2` shrinks
    //    marginal SE meaningfully as game count rises (unlike `tau2 = 100.0` flattening).
    let se_of = |s: &MultiModeSurrogate| {
        let p = &s
            .predict_marginal_axes_for_mode_scoped(&space, 0, None)
            .unwrap_or_else(|e| unreachable!("{e}"))[0];
        p.cov_matrix[2 * 3 + 2].sqrt()
    };
    let c96 = fit_at_games(96, 75.9, true);
    let c768 = fit_at_games(768, 75.9, true);
    let c3072 = fit_at_games(3072, 75.9, true);
    let (se96, se768, se3072) = (se_of(&c96), se_of(&c768), se_of(&c3072));
    assert!(
        se3072 < se768 && se768 < se96 && se3072 < se96 * 0.45,
        "deepening consistent High cells must substantially shrink marginal SE: {se96:.3} -> {se768:.3} -> {se3072:.3}"
    );
}

#[test]
fn off_slice_only_level_gets_positive_extrapolation_variance_under_active_mask() {
    let spec = MultiModeSpaceSpec {
        modes: vec![ModeSliceSpec {
            mode_id: "shadow-hunt".to_owned(),
            space: SoloFactorSpaceSpec {
                axes: vec![
                    FactorAxisSpec {
                        name: "torches".to_owned(),
                        levels: vec!["2".to_owned(), "3".to_owned(), "4".to_owned()],
                    },
                    FactorAxisSpec {
                        name: "deck_size".to_owned(),
                        levels: vec![
                            "24".to_owned(),
                            "26".to_owned(),
                            "28".to_owned(),
                            "30".to_owned(),
                        ],
                    },
                    FactorAxisSpec {
                        name: "target_points".to_owned(),
                        levels: vec!["8".to_owned(), "9".to_owned(), "10".to_owned()],
                    },
                ],
                forbidden_pairs: Vec::new(),
                interactions: Vec::new(),
            },
        }],
        shared_axes: Vec::new(),
    };
    let space = MultiModeFactorSpace::try_new(&spec).unwrap_or_else(|e| unreachable!("{e}"));
    let mut obs = Vec::new();
    for cell in space.enumerate_mode_cells(0) {
        let lvls = space
            .cell_axis_levels(cell)
            .unwrap_or_else(|e| unreachable!("{e}"));
        let torches = lvls["torches"].as_str();
        let tp = lvls["target_points"].as_str();
        let inter = match (torches, tp) {
            ("2", "8") => 6.0,
            ("2", "9") => -6.0,
            ("4", "8") => -5.0,
            ("4", "9") => 5.0,
            _ => 0.0,
        };
        // `tp in {8, 9}` are fully observed on active slice `torches = 3` and off-slice `{2, 4}`.
        // `tp = 10` is observed ONLY off-slice (`torches = 2`), so in-slice `n_obs == 0`.
        if tp != "10" || torches == "2" {
            obs.push(mk_obs(cell, EvalFidelity::High, 80.0 + inter, 0.5));
        }
    }
    let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
        .unwrap_or_else(|e| unreachable!("{e}"));
    let mut cfg = space.default_sweep_config(MultiModeSamplerConfig {
        screen_budget: 12,
        promote_budget: 4,
        min_per_mode_screen: 1,
        frontier_alpha: 0.65,
    });
    cfg.modes
        .get_mut("shadow-hunt")
        .unwrap_or_else(|| unreachable!("sh"))
        .insert("torches".to_owned(), vec!["3".to_owned()]);
    let mask = space
        .compile_active_mask(&cfg)
        .unwrap_or_else(|e| unreachable!("{e}"));
    let scoped = surr
        .predict_marginal_axes_for_mode_scoped(&space, 0, Some(&mask))
        .unwrap_or_else(|e| unreachable!("{e}"));
    let scoped_levels = vec![vec![false, true, false], vec![true; 4], vec![true; 3]];
    let hc2_only = surr
        .predict_marginal_axes_with_mask(&space, 0, Some(&scoped_levels), None)
        .unwrap_or_else(|e| unreachable!("{e}"));

    let tp_s = &scoped[2];
    let tp_h = &hc2_only[2];
    let k = 3;
    // Active balanced levels `tp=8, 9` (indices 0, 1) keep exact zero extrapolation penalty.
    let pen_8 = tp_s.cov_matrix[0] - tp_h.cov_matrix[0];
    let pen_9 = tp_s.cov_matrix[k + 1] - tp_h.cov_matrix[k + 1];
    assert!(
        pen_8.abs() < 1e-12 && pen_9.abs() < 1e-12,
        "pen_8={pen_8}, pen_9={pen_9}"
    );
    // Off-slice-only `tp=10` (index 2) MUST get strictly positive extrapolation variance.
    let pen_10 = tp_s.cov_matrix[2 * k + 2] - tp_h.cov_matrix[2 * k + 2];
    assert!(
        pen_10 > 0.0 && pen_10 > pen_8,
        "off-slice-only tp=10 must get positive extrapolation variance (pen_10={pen_10}, pen_8={pen_8})"
    );
}

#[test]
fn sparse_mode_uses_conservative_marginal_residual_init_sd() {
    let space = test_space();
    let obs: Vec<_> = space
        .enumerate_mode_cells(0)
        .into_iter()
        .take(6)
        .map(|cell| mk_obs(cell, EvalFidelity::High, 80.0, 1.0))
        .collect();
    let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
        .unwrap_or_else(|e| unreachable!("{e}"));
    let tau2 = surr
        .mode_score_marginal_fit(0)
        .unwrap_or_else(|| unreachable!("mode 0 fit"))
        .tau2;
    assert!(
        (tau2 - 36.0).abs() < 1e-9,
        "sparse mode (n=6 < 12) must use residual_init_sd=6.0 (tau2=36.0), got {tau2}"
    );
}
