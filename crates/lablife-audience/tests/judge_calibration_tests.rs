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
            group_id: format!("card-{:02}", i / 2), // 18 groups x 2 items each
            scores: vec![oracle_score, noisy_score, inv_score],
            category: Some(cat.to_owned()),
            baseline_score: Some(3.0 + lcg(&mut rng) * 1.5),
        });
        labels.push(HumanRaterLabel {
            item_id: format!("item-{i:02}"),
            rater_id: "mike".to_owned(),
            rating: truth,
        });
        // Alvaro has +0.5 leniency shift clamped to [1, 5]
        labels.push(HumanRaterLabel {
            item_id: format!("item-{i:02}"),
            rater_id: "alvaro".to_owned(),
            rating: (truth + 0.3).clamp(1.0, 5.0),
        });
    }
    // Add 4 unlabeled items to exercise PPI++ unlabeled pool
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

    // Weights lie on the probability simplex and concentrate strongly on the oracle judge
    let w_sum: f64 = rep.full_fit_weights.iter().sum();
    assert!(
        (w_sum - 1.0).abs() < 1e-3,
        "weights must sum to 1, got {w_sum}"
    );
    assert!(rep.full_fit_weights.iter().all(|&w| w >= 0.0));
    assert!(
        rep.full_fit_weights[0] > 0.90,
        "oracle judge should dominate simplex weights, got {:?}",
        rep.full_fit_weights
    );
    assert!(
        rep.full_fit_weights[2] < 0.02,
        "inverted judge should be pushed to ~0, got {:?}",
        rep.full_fit_weights
    );

    // Out-of-sample LOCO concordance & Spearman should be near perfect and beat random baseline
    assert!(rep.loco_overall_concordance_pct.unwrap_or(0.0) > 99.0);
    assert!(rep.loco_spearman_rho.unwrap_or(0.0) > 0.98);
    assert!(rep.loco_kendall_tau_b.unwrap_or(0.0) > 0.95);
    assert!(rep.loco_per_rater_concordance_pct.contains_key("mike"));
    assert!(rep.loco_per_rater_concordance_pct.contains_key("alvaro"));
    assert_eq!(rep.per_judge_metrics.len(), 3);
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
    assert_eq!(rep.category_ppi_residuals.len(), 2);
    assert!(
        rep.category_ppi_residuals
            .iter()
            .any(|c| c.category == "deadpan" && c.n_unlabeled == 4 && c.ppi_estimate.is_some())
    );
    let cmp = rep.paired_comparator.expect("paired comparator");
    assert!(cmp.delta_concordance_pct > 20.0);
    assert!(cmp.mcnemar_b_refit_wins > cmp.mcnemar_c_baseline_wins);
    assert!(cmp.mcnemar_exact_p < 0.01);
}

#[test]
fn loco_grouping_prevents_card_leakage_and_ties_are_skipped_cleanly() {
    let judges = vec!["j1".to_owned(), "j2".to_owned()];
    // Put two items with identical group signal in each card group; when the card is held out,
    // an arbitrary label flip strictly inside the held-out card must not leak into its own fold.
    let items = vec![
        JudgeItemScore {
            item_id: "c1-a".to_owned(),
            group_id: "card-1".to_owned(),
            scores: vec![1.0, 10.0],
            category: None,
            baseline_score: None,
        },
        JudgeItemScore {
            item_id: "c1-b".to_owned(),
            group_id: "card-1".to_owned(),
            scores: vec![1.0, 10.0],
            category: None,
            baseline_score: None,
        },
        JudgeItemScore {
            item_id: "c2-a".to_owned(),
            group_id: "card-2".to_owned(),
            scores: vec![5.0, 5.0],
            category: None,
            baseline_score: None,
        },
        JudgeItemScore {
            item_id: "c3-a".to_owned(),
            group_id: "card-3".to_owned(),
            scores: vec![9.0, 1.0],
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
    ];
    let cfg = JudgeCalibrationConfig::default();
    let rep_a = try_fit_loco_judge_calibration(&judges, &items, &labels, &cfg).expect("a");
    let mut labels_flipped = labels.clone();
    // Mutate BOTH raters strictly inside held-out card-1 (MeanOffset alignment is fit per fold!)
    for l in &mut labels_flipped[0..4] {
        l.rating = 5.0;
    }
    let rep_b = try_fit_loco_judge_calibration(&judges, &items, &labels_flipped, &cfg).expect("b");

    // Because BOTH c1-a and c1-b are held out together in group `card-1`, their OOF predictions
    // MUST remain bit-for-bit identical even when their ratings change!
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
        assert_eq!(
            pa.oof_rating_pred.to_bits(),
            pb.oof_rating_pred.to_bits(),
            "card-1 leaked across train/val for {id}"
        );
    }

    // All-tied human ratings produce None pairwise concordance instead of NaN
    let tied_labels: Vec<HumanRaterLabel> = labels
        .into_iter()
        .map(|mut l| {
            l.rating = 3.0;
            l
        })
        .collect();
    let rep_tied =
        try_fit_loco_judge_calibration(&judges, &items, &tied_labels, &cfg).expect("tied");
    assert_eq!(rep_tied.loco_n_pairs, 0);
    assert!(rep_tied.loco_overall_concordance_pct.is_none());
}

#[test]
fn judge_calibration_rejects_invalid_and_non_finite_inputs() {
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
            rating: 4.0,
        },
    ];
    let cfg = JudgeCalibrationConfig::default();

    assert!(try_fit_loco_judge_calibration(&[], &items, &labels, &cfg).is_err());
    assert!(try_fit_loco_judge_calibration(&judges, &[], &labels, &cfg).is_err());
    assert!(try_fit_loco_judge_calibration(&judges, &items, &[], &cfg).is_err());
    // Fewer than 3 groups rejected loudly
    assert!(try_fit_loco_judge_calibration(&judges, &items, &labels, &cfg).is_err());

    let mut nan_items = items.clone();
    nan_items[0].scores[0] = f64::NAN;
    assert!(try_fit_loco_judge_calibration(&judges, &nan_items, &labels, &cfg).is_err());

    let mut inf_items = items;
    inf_items[0].baseline_score = Some(f64::INFINITY);
    assert!(try_fit_loco_judge_calibration(&judges, &inf_items, &labels, &cfg).is_err());

    let mut bad_labels = labels;
    bad_labels[0].rating = 6.0;
    assert!(try_fit_loco_judge_calibration(&judges, &nan_items, &bad_labels, &cfg).is_err());
}
