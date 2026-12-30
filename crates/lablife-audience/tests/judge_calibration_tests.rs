use lablife_audience::{
    HumanRaterLabel, JudgeCalibrationConfig, JudgeItemScore, RaterAlignMode,
    try_fit_loco_judge_calibration,
};
use std::collections::BTreeMap;

fn lcg(state: &mut u64) -> f64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (((*state >> 33) as f64) / (u32::MAX as f64)) * 2.0 - 1.0
}

#[test]
fn recovers_oracle_judge_and_zeroes_inverted_judge_with_simplex_weights() {
    let judges = vec![
        "oracle".to_owned(),
        "noisy".to_owned(),
        "inverted".to_owned(),
    ];
    let mut rng = 12345_u64;
    let mut items = Vec::new();
    let mut labels = Vec::new();

    for i in 0..36 {
        let truth = 1.0 + ((i % 5) as f64);
        let noise = lcg(&mut rng) * 1.4;
        let oracle_score = 4.0 + truth * 1.2;
        let noisy_score = 6.0 + noise;
        let inv_score = 10.0 - truth * 1.2;
        let cat = if i % 2 == 0 { "deadpan" } else { "absurdist" };
        items.push(JudgeItemScore {
            item_id: format!("item-{i:02}"),
            group_id: format!("card-{:02}", i / 2),
            scores: vec![oracle_score, noisy_score, inv_score],
            category: Some(cat.to_owned()),
            baseline_score: Some(3.0 + lcg(&mut rng) * 1.5),
        });
        labels.push(HumanRaterLabel {
            item_id: format!("item-{i:02}"),
            rater_id: "mike".to_owned(),
            rating: truth,
        });
        labels.push(HumanRaterLabel {
            item_id: format!("item-{i:02}"),
            rater_id: "alvaro".to_owned(),
            rating: (truth + 0.3).clamp(1.0, 5.0),
        });
    }
    for u in 36..40 {
        items.push(JudgeItemScore {
            item_id: format!("item-{u:02}"),
            group_id: format!("card-{:02}", u / 2),
            scores: vec![7.0, 6.0, 7.0],
            category: Some("deadpan".to_owned()),
            baseline_score: None,
        });
    }

    let mut rater_weights = BTreeMap::new();
    rater_weights.insert("mike".to_owned(), 0.6);
    rater_weights.insert("alvaro".to_owned(), 0.4);
    let cfg = JudgeCalibrationConfig {
        rater_weights,
        align_mode: RaterAlignMode::MeanOffset,
        lambda_grid: vec![0.01, 0.1, 1.0, 10.0],
        ..Default::default()
    };

    let rep = try_fit_loco_judge_calibration(&judges, &items, &labels, &cfg).expect("calibration");
    assert_eq!(rep.n_total_items, 40);
    assert_eq!(rep.n_labeled_items, 36);
    assert_eq!(rep.n_groups, 18);

    let w_sum: f64 = rep.full_fit_weights.iter().sum();
    assert!(
        (w_sum - 1.0).abs() < 1e-3,
        "weights must sum to 1, got {w_sum}"
    );
    assert!(rep.full_fit_weights.iter().all(|&w| w >= 0.0));
    assert!(rep.full_fit_weights[0] > 0.90);
    assert!(rep.full_fit_weights[2] < 0.02);

    // Sensitivity rows carry mean_fold_weights summing to 1.0
    for row in &rep.lambda_sensitivity {
        let s: f64 = row.mean_fold_weights.iter().sum();
        assert!((s - 1.0).abs() < 1e-3);
    }

    assert!(rep.loco_overall_concordance_pct.unwrap_or(0.0) > 99.0);
    assert!(rep.loco_spearman_rho.unwrap_or(0.0) > 0.98);
    // Fold-varying (mean_-g, sd_-g) splits cross-card ties on identical truth levels (so
    // un-clamped oof_z hits oracle_tau = 0.9434 rather than artificially clamped 1.0/5.0 ties).
    assert!(
        rep.loco_kendall_tau_b.unwrap_or(0.0) > 0.90,
        "tau={:?}, oracle_tau={:?}",
        rep.loco_kendall_tau_b,
        rep.per_judge_metrics[0].kendall_tau_b,
    );
    assert_eq!(
        rep.loco_kendall_tau_b,
        rep.per_judge_metrics[0].kendall_tau_b
    );
    assert!(rep.loco_per_rater_concordance_pct.contains_key("mike"));
    assert!(rep.loco_per_rater_concordance_pct.contains_key("alvaro"));
    assert!(
        rep.per_judge_metrics[0]
            .pairwise_concordance_pct
            .unwrap_or(0.0)
            > 99.0
    );
    assert!(
        rep.per_judge_metrics[2]
            .pairwise_concordance_pct
            .unwrap_or(100.0)
            < 1.0
    );
    assert!(rep.per_judge_metrics[2].spearman_rho.unwrap_or(0.0) < -0.95);
    assert!(
        rep.category_ppi_residuals
            .iter()
            .any(|c| c.category == "deadpan" && c.n_unlabeled == 4 && c.ppi_estimate.is_some())
    );
    let cmp = rep.paired_comparator.expect("paired comparator");
    assert!(cmp.delta_concordance_pct > 20.0);
    assert!(cmp.bootstrap_se_pct.is_some());
    assert!(
        cmp.bootstrap_ci95_pct
            .is_some_and(|[lo, hi]| lo > 0.0 && hi > lo)
    );
    assert!(cmp.bootstrap_p_two_sided.is_some_and(|p| p < 0.05));
    assert!(cmp.refit_pair_wins > cmp.baseline_pair_wins);
    assert!(
        rep.oof_predictions
            .iter()
            .all(|p| cfg.lambda_grid.contains(&p.fold_lambda))
    );
}

#[test]
fn loco_grouping_prevents_leakage_under_zscore_unequal_weights_and_constant_judge() {
    let judges = vec!["j1".to_owned(), "j2".to_owned(), "const".to_owned()];
    let items = vec![
        JudgeItemScore {
            item_id: "c1-a".to_owned(),
            group_id: "card-1".to_owned(),
            scores: vec![1.0, 10.0, 7.0],
            category: None,
            baseline_score: None,
        },
        JudgeItemScore {
            item_id: "c1-b".to_owned(),
            group_id: "card-1".to_owned(),
            scores: vec![1.0, 10.0, 7.0],
            category: None,
            baseline_score: None,
        },
        JudgeItemScore {
            item_id: "c2-a".to_owned(),
            group_id: "card-2".to_owned(),
            scores: vec![5.0, 5.0, 7.0],
            category: None,
            baseline_score: None,
        },
        JudgeItemScore {
            item_id: "c3-a".to_owned(),
            group_id: "card-3".to_owned(),
            scores: vec![9.0, 1.0, 7.0],
            category: None,
            baseline_score: None,
        },
        JudgeItemScore {
            item_id: "c4-a".to_owned(),
            group_id: "card-4".to_owned(),
            scores: vec![7.0, 3.0, 7.0],
            category: None,
            baseline_score: None,
        },
    ];
    let labels = vec![
        HumanRaterLabel {
            item_id: "c1-a".to_owned(),
            rater_id: "r1".to_owned(),
            rating: 1.0,
        },
        HumanRaterLabel {
            item_id: "c1-a".to_owned(),
            rater_id: "r2".to_owned(),
            rating: 1.5,
        },
        HumanRaterLabel {
            item_id: "c1-b".to_owned(),
            rater_id: "r1".to_owned(),
            rating: 1.0,
        },
        HumanRaterLabel {
            item_id: "c1-b".to_owned(),
            rater_id: "r2".to_owned(),
            rating: 1.5,
        },
        HumanRaterLabel {
            item_id: "c2-a".to_owned(),
            rater_id: "r1".to_owned(),
            rating: 3.0,
        },
        HumanRaterLabel {
            item_id: "c2-a".to_owned(),
            rater_id: "r2".to_owned(),
            rating: 3.5,
        },
        HumanRaterLabel {
            item_id: "c3-a".to_owned(),
            rater_id: "r1".to_owned(),
            rating: 5.0,
        },
        HumanRaterLabel {
            item_id: "c3-a".to_owned(),
            rater_id: "r2".to_owned(),
            rating: 4.5,
        },
        HumanRaterLabel {
            item_id: "c4-a".to_owned(),
            rater_id: "r1".to_owned(),
            rating: 4.0,
        },
        HumanRaterLabel {
            item_id: "c4-a".to_owned(),
            rater_id: "r2".to_owned(),
            rating: 4.0,
        },
    ];
    let mut rater_weights = BTreeMap::new();
    rater_weights.insert("r1".to_owned(), 0.7);
    rater_weights.insert("r2".to_owned(), 0.3);
    let cfg = JudgeCalibrationConfig {
        rater_weights,
        align_mode: RaterAlignMode::ZScore,
        lambda_grid: vec![0.1, 1.0, 10.0],
        ..Default::default()
    };
    let rep_a = try_fit_loco_judge_calibration(&judges, &items, &labels, &cfg).expect("a");
    let mut labels_flipped = labels.clone();
    for l in &mut labels_flipped[0..4] {
        l.rating = 5.0;
    }
    let rep_b = try_fit_loco_judge_calibration(&judges, &items, &labels_flipped, &cfg).expect("b");

    // Held-out card-1 OOF prediction AND fold_lambda are bit-exact despite card-1 label flip
    for id in ["c1-a", "c1-b"] {
        let pa = rep_a
            .oof_predictions
            .iter()
            .find(|p| p.item_id == id)
            .expect("pa");
        let pb = rep_b
            .oof_predictions
            .iter()
            .find(|p| p.item_id == id)
            .expect("pb");
        assert_eq!(pa.oof_rating_pred.to_bits(), pb.oof_rating_pred.to_bits());
        assert_eq!(pa.fold_lambda.to_bits(), pb.fold_lambda.to_bits());
    }
    // Fold-invariant raw consensus on OTHER groups (card-2, card-3, card-4) MUST NOT move!
    for id in ["c2-a", "c3-a", "c4-a"] {
        let pa = rep_a
            .oof_predictions
            .iter()
            .find(|p| p.item_id == id)
            .expect("pa");
        let pb = rep_b
            .oof_predictions
            .iter()
            .find(|p| p.item_id == id)
            .expect("pb");
        assert_eq!(pa.human_consensus.to_bits(), pb.human_consensus.to_bits());
    }
    // Constant judge has sd=0 and produces finite outputs
    assert_eq!(rep_a.pooled_norm_stats[2].sd, 0.0);
    assert!(rep_a.per_judge_metrics[2].rmse_on_rating_scale.is_finite());

    // All-tied human ratings produce None pairwise concordance instead of NaN
    let tied: Vec<HumanRaterLabel> = labels
        .into_iter()
        .map(|mut l| {
            l.rating = 3.0;
            l
        })
        .collect();
    let rep_tied = try_fit_loco_judge_calibration(&judges, &items, &tied, &cfg).expect("tied");
    assert_eq!(rep_tied.loco_n_pairs, 0);
    assert!(rep_tied.loco_overall_concordance_pct.is_none());
}

#[test]
fn judge_calibration_rejects_invalid_duplicate_mismatch_and_non_finite_inputs() {
    let judges = vec!["j1".to_owned()];
    let items = vec![
        JudgeItemScore {
            item_id: "i1".to_owned(),
            group_id: "g1".to_owned(),
            scores: vec![1.0],
            category: None,
            baseline_score: None,
        },
        JudgeItemScore {
            item_id: "i2".to_owned(),
            group_id: "g2".to_owned(),
            scores: vec![2.0],
            category: None,
            baseline_score: None,
        },
        JudgeItemScore {
            item_id: "i3".to_owned(),
            group_id: "g3".to_owned(),
            scores: vec![3.0],
            category: None,
            baseline_score: None,
        },
    ];
    let labels = vec![
        HumanRaterLabel {
            item_id: "i1".to_owned(),
            rater_id: "r".to_owned(),
            rating: 2.0,
        },
        HumanRaterLabel {
            item_id: "i2".to_owned(),
            rater_id: "r".to_owned(),
            rating: 3.0,
        },
        HumanRaterLabel {
            item_id: "i3".to_owned(),
            rater_id: "r".to_owned(),
            rating: 4.0,
        },
    ];
    let cfg = JudgeCalibrationConfig::default();

    // Base 3-group fixture must succeed so every negative check isolates its own guard.
    assert!(try_fit_loco_judge_calibration(&judges, &items, &labels, &cfg).is_ok());

    let empty_j = try_fit_loco_judge_calibration(&[], &items, &labels, &cfg)
        .expect_err("empty judges")
        .to_string();
    assert!(empty_j.contains("at least 1 judge"), "{empty_j}");

    let empty_i = try_fit_loco_judge_calibration(&judges, &[], &labels, &cfg)
        .expect_err("empty items")
        .to_string();
    assert!(empty_i.contains("at least 1 scored item"), "{empty_i}");

    let empty_l = try_fit_loco_judge_calibration(&judges, &items, &[], &cfg)
        .expect_err("empty labels")
        .to_string();
    assert!(empty_l.contains("at least 1 human label"), "{empty_l}");

    let too_few = try_fit_loco_judge_calibration(&judges, &items[..2], &labels[..2], &cfg)
        .expect_err("fewer than 3 groups")
        .to_string();
    assert!(
        too_few.contains("at least 3 distinct labeled groups"),
        "{too_few}"
    );

    let mut nan_items = items.clone();
    nan_items[0].scores[0] = f64::NAN;
    let nan_err = try_fit_loco_judge_calibration(&judges, &nan_items, &labels, &cfg)
        .expect_err("NaN score")
        .to_string();
    assert!(nan_err.contains("item.scores"), "{nan_err}");

    let mut inf_items = items.clone();
    inf_items[0].baseline_score = Some(f64::INFINITY);
    let inf_err = try_fit_loco_judge_calibration(&judges, &inf_items, &labels, &cfg)
        .expect_err("Inf baseline_score")
        .to_string();
    assert!(inf_err.contains("item.baselineScore"), "{inf_err}");

    let mut bad_labels = labels.clone();
    bad_labels[0].rating = 6.0;
    let bound_err = try_fit_loco_judge_calibration(&judges, &items, &bad_labels, &cfg)
        .expect_err("rating out of bounds")
        .to_string();
    assert!(
        bound_err.contains("human rating 6 outside [1, 5]"),
        "{bound_err}"
    );

    let mut dup_labels = labels.clone();
    dup_labels.push(labels[0].clone());
    let dup_err = try_fit_loco_judge_calibration(&judges, &items, &dup_labels, &cfg)
        .expect_err("duplicate (item_id, rater_id)")
        .to_string();
    assert!(
        dup_err.contains("duplicate human label for (i1, r)"),
        "{dup_err}"
    );

    let mut bad_len_items = items;
    bad_len_items[0].scores.push(9.0);
    let len_err = try_fit_loco_judge_calibration(&judges, &bad_len_items, &labels, &cfg)
        .expect_err("score length mismatch")
        .to_string();
    assert!(
        len_err.contains("item.scores") && len_err.contains('2') && len_err.contains('1'),
        "{len_err}"
    );
}

#[test]
fn rank_metrics_use_oof_z_without_loo_fold_mean_subtraction_bias() {
    let judges = vec!["neg_noisy".to_owned()];
    let ratings = [5.0, 4.0, 3.0, 2.0, 1.0, 5.0, 4.0, 2.0];
    let scores = [3.0, 2.0, 4.0, 5.0, 4.0, 1.0, 3.0, 3.0];
    let items: Vec<JudgeItemScore> = scores
        .iter()
        .enumerate()
        .map(|(i, &s)| JudgeItemScore {
            item_id: format!("i{i}"),
            group_id: format!("g{i}"),
            scores: vec![s],
            category: None,
            // Strictly distinct baseline values so paired tie-skipping matches overall pairs.
            baseline_score: Some(i as f64),
        })
        .collect();
    let labels: Vec<HumanRaterLabel> = ratings
        .iter()
        .enumerate()
        .map(|(i, &y)| HumanRaterLabel {
            item_id: format!("i{i}"),
            rater_id: "r1".to_owned(),
            rating: y,
        })
        .collect();
    let cfg = JudgeCalibrationConfig::default();

    let rep = try_fit_loco_judge_calibration(&judges, &items, &labels, &cfg).expect("neg fit");
    assert_eq!(rep.full_fit_slope, 0.0);
    // Confirm oof_rating_pred really equals the anti-correlated LOO fold mean (26 - y_i) / 7.
    for p in &rep.oof_predictions {
        let expected = (((26.0 - p.human_consensus) / 7.0) * 10_000.0).round() / 10_000.0;
        assert!((p.oof_rating_pred - expected).abs() <= 1e-4, "{p:?}");
    }
    let conc = rep
        .loco_overall_concordance_pct
        .expect("overall concordance");
    let rho = rep.loco_spearman_rho.expect("overall rho");
    assert!(
        conc > 10.0,
        "expected oof_z concordance > 10%, got {conc}% (fold-mean trap gives 0%)"
    );
    assert!(
        rho > -0.9,
        "expected oof_z rho > -0.9, got {rho} (fold-mean trap gives -1.0)"
    );
    assert_eq!(
        rep.loco_overall_concordance_pct,
        rep.per_judge_metrics[0].pairwise_concordance_pct
    );
    assert_eq!(rep.loco_spearman_rho, rep.per_judge_metrics[0].spearman_rho);
    assert_eq!(
        rep.loco_kendall_tau_b,
        rep.per_judge_metrics[0].kendall_tau_b
    );
    assert_eq!(
        rep.loco_per_rater_concordance_pct.get("r1").copied(),
        rep.loco_overall_concordance_pct
    );
    assert_eq!(
        rep.paired_comparator
            .as_ref()
            .and_then(|c| c.refit_loco_concordance_pct),
        rep.loco_overall_concordance_pct
    );
    for row in &rep.lambda_sensitivity {
        assert_eq!(
            row.loco_pairwise_concordance_pct,
            rep.loco_overall_concordance_pct
        );
        assert_eq!(row.loco_spearman_rho, rep.loco_spearman_rho);
    }
    assert!(rep.loco_rmse.is_finite() && rep.loco_rmse > 0.0);

    // Constant judge has tied oof_z == 0: rank metrics must be None, never 0% / -1.0.
    let const_items: Vec<JudgeItemScore> = (0..5)
        .map(|i| JudgeItemScore {
            item_id: format!("c{i}"),
            group_id: format!("cg{i}"),
            scores: vec![5.0],
            category: None,
            baseline_score: None,
        })
        .collect();
    let const_labels: Vec<HumanRaterLabel> = (0..5)
        .map(|i| HumanRaterLabel {
            item_id: format!("c{i}"),
            rater_id: "r1".to_owned(),
            rating: 1.0 + (i as f64),
        })
        .collect();
    let const_rep =
        try_fit_loco_judge_calibration(&["const".to_owned()], &const_items, &const_labels, &cfg)
            .expect("const fit");
    assert_eq!(const_rep.full_fit_slope, 0.0);
    assert_eq!(const_rep.loco_n_pairs, 0);
    assert!(const_rep.loco_overall_concordance_pct.is_none());
    assert!(const_rep.loco_spearman_rho.is_none());
    assert!(const_rep.loco_kendall_tau_b.is_none());
    assert!(const_rep.loco_per_rater_concordance_pct.is_empty());
}
