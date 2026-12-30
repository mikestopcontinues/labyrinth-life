use lablife_lab::surrogate::{
    EvalFidelity, FactorAxisSpec, ModeSliceSpec, MultiModeBatchConfig, MultiModeCellId,
    MultiModeFactorSpace, MultiModeObservation, MultiModeSpaceSpec, MultiModeSurrogateConfig,
    SoloFactorSpaceSpec, compute_multi_mode_pareto, find_single_knob_neighbors,
    fit_multi_mode_surrogate, select_multi_mode_batch,
};
use std::collections::{BTreeMap, HashSet};

fn two_mode_spec() -> MultiModeSpaceSpec {
    MultiModeSpaceSpec {
        modes: vec![
            ModeSliceSpec {
                mode_id: "shadow-hunt".to_owned(),
                space: SoloFactorSpaceSpec {
                    axes: vec![
                        FactorAxisSpec::new("tempo", ["calm", "brisk"]),
                        FactorAxisSpec::new("difficulty", ["easy", "std", "hard"]),
                        FactorAxisSpec::new("twist", ["off", "on"]),
                    ],
                    forbidden_pairs: vec![(
                        "difficulty".to_owned(),
                        "easy".to_owned(),
                        "twist".to_owned(),
                        "on".to_owned(),
                    )],
                    interactions: vec![(
                        "tempo".to_owned(),
                        "brisk".to_owned(),
                        "twist".to_owned(),
                        "on".to_owned(),
                    )],
                },
            },
            ModeSliceSpec {
                mode_id: "grand-tour".to_owned(),
                space: SoloFactorSpaceSpec {
                    axes: vec![
                        // Reversed order on shared axis `tempo` + extra level `turbo`
                        FactorAxisSpec::new("tempo", ["brisk", "calm", "turbo"]),
                        FactorAxisSpec::new("difficulty", ["std", "hard"]),
                        FactorAxisSpec::new("mapSize", ["compact", "wide"]),
                    ],
                    forbidden_pairs: Vec::new(),
                    interactions: Vec::new(),
                },
            },
        ],
        shared_axes: vec!["tempo".to_owned(), "difficulty".to_owned()],
    }
}

#[test]
fn multi_mode_space_validates_pools_shared_axes_and_roundtrips_keys() {
    assert!(
        MultiModeFactorSpace::try_new(&MultiModeSpaceSpec {
            modes: Vec::new(),
            shared_axes: Vec::new(),
        })
        .is_err()
    );
    let mut dup = two_mode_spec();
    dup.modes[1].mode_id = "shadow-hunt".to_owned();
    assert!(MultiModeFactorSpace::try_new(&dup).is_err());

    let mut bad_colon = two_mode_spec();
    bad_colon.modes[0].mode_id = "shadow:hunt".to_owned();
    assert!(MultiModeFactorSpace::try_new(&bad_colon).is_err());

    let mut unknown_shared = two_mode_spec();
    unknown_shared.shared_axes.push("nonexistent".to_owned());
    assert!(MultiModeFactorSpace::try_new(&unknown_shared).is_err());

    let space = MultiModeFactorSpace::try_new(&two_mode_spec()).expect("multi-mode space");
    assert_eq!(space.mode_count(), 2);
    assert_eq!(space.mode_index("grand-tour"), Some(1));
    assert_eq!(space.shared_axes(), &["tempo", "difficulty"]);

    // Mode 0: 2*3*2 = 12 minus (easy, on)=2 => 10 coherent
    // Mode 1: 3*2*2 = 12 coherent
    let m0 = space.enumerate_mode_cells(0);
    let m1 = space.enumerate_mode_cells(1);
    assert_eq!(m0.len(), 10);
    assert_eq!(m1.len(), 12);
    assert_eq!(space.enumerate_coherent_cells().len(), 22);

    // Global shared level pooling: `tempo=brisk` activates the EXACT same pooled column in both modes
    let m0_brisk = space
        .cell_from_key("shadow-hunt:difficulty=std|tempo=brisk|twist=off")
        .expect("m0 brisk");
    let m1_brisk = space
        .cell_from_key("grand-tour:difficulty=std|mapSize=compact|tempo=brisk")
        .expect("m1 brisk");
    let m0_calm = space
        .cell_from_key("shadow-hunt:difficulty=std|tempo=calm|twist=off")
        .expect("m0 calm");
    let m1_calm = space
        .cell_from_key("grand-tour:difficulty=std|mapSize=compact|tempo=calm")
        .expect("m1 calm");
    let r0_b: HashSet<u16> = space
        .encode_cell(m0_brisk)
        .expect("enc")
        .idx
        .into_iter()
        .collect();
    let r0_c: HashSet<u16> = space
        .encode_cell(m0_calm)
        .expect("enc")
        .idx
        .into_iter()
        .collect();
    let r1_b: HashSet<u16> = space
        .encode_cell(m1_brisk)
        .expect("enc")
        .idx
        .into_iter()
        .collect();
    let r1_c: HashSet<u16> = space
        .encode_cell(m1_calm)
        .expect("enc")
        .idx
        .into_iter()
        .collect();
    let shared_diff_0: HashSet<u16> = r0_b.difference(&r0_c).copied().collect();
    let shared_diff_1: HashSet<u16> = r1_b.difference(&r1_c).copied().collect();
    let common_cols: Vec<u16> = shared_diff_0
        .intersection(&shared_diff_1)
        .copied()
        .collect();
    assert_eq!(
        common_cols.len(),
        1,
        "expected exactly 1 pooled main-effect column for shared `tempo=brisk`"
    );

    // Every coherent cell round-trips key_for_cell <-> cell_from_key and obeys 1-edit symmetry
    for cell in space.enumerate_coherent_cells() {
        let key = space.key_for_cell(cell).expect("key");
        assert_eq!(space.cell_from_key(&key), Some(cell));
        for nbr in space.one_edit_neighbors(cell).expect("nbrs") {
            let back = space.one_edit_neighbors(nbr.neighbor).expect("back");
            assert!(
                back.iter().any(|b| b.neighbor == cell
                    && b.axis_name == nbr.axis_name
                    && b.from_level == nbr.to_level
                    && b.to_level == nbr.from_level),
                "asymmetric 1-edit neighbor for {key}"
            );
        }
    }

    // Key escaping handles delimiter characters (`\`, `|`, `=`) bijectively
    let esc_space = MultiModeFactorSpace::try_new(&MultiModeSpaceSpec {
        modes: vec![ModeSliceSpec {
            mode_id: "m".to_owned(),
            space: SoloFactorSpaceSpec {
                axes: vec![
                    FactorAxisSpec::new("a=1", ["x|y", "p\\q"]),
                    FactorAxisSpec::new("b", ["ok"]),
                ],
                forbidden_pairs: Vec::new(),
                interactions: Vec::new(),
            },
        }],
        shared_axes: Vec::new(),
    })
    .expect("escaped space");
    for c in esc_space.enumerate_coherent_cells() {
        let k = esc_space.key_for_cell(c).expect("esc key");
        assert_eq!(esc_space.cell_from_key(&k), Some(c));
    }
}

#[test]
fn find_single_knob_neighbors_matches_exact_one_diff_symmetrically() {
    let mk = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|&(k, v)| (k.to_owned(), v.to_owned()))
            .collect()
    };
    let a = mk(&[("board", "open"), ("tempo", "calm"), ("twist", "off")]);
    let b = mk(&[("board", "open"), ("tempo", "brisk"), ("twist", "off")]);
    let c = mk(&[("board", "pm9"), ("tempo", "brisk"), ("twist", "off")]);
    let d = mk(&[("board", "open"), ("tempo", "calm")]); // different key set

    let diffs = find_single_knob_neighbors(
        &a,
        &[
            ("self".to_owned(), a.clone()),
            ("one".to_owned(), b.clone()),
            ("two".to_owned(), c),
            ("diff-keys".to_owned(), d),
        ],
    );
    assert_eq!(diffs.len(), 1);
    assert_eq!(diffs[0].candidate_id, "one");
    assert_eq!(diffs[0].axis_name, "tempo");
    assert_eq!(diffs[0].from_level, "calm");
    assert_eq!(diffs[0].to_level, "brisk");

    let rev = find_single_knob_neighbors(&b, &[("a".to_owned(), a)]);
    assert_eq!(rev.len(), 1);
    assert_eq!(rev[0].from_level, "brisk");
    assert_eq!(rev[0].to_level, "calm");
}

#[test]
fn inverted_mode_residual_model_corrects_high_fidelity_and_reorders_promotion() {
    let mut spec = two_mode_spec();
    // Add a 3rd uncalibrated mode to verify Stage B calibration floor + high uncalibrated SD
    spec.modes.push(ModeSliceSpec {
        mode_id: "twin-sight".to_owned(),
        space: SoloFactorSpaceSpec {
            axes: vec![
                FactorAxisSpec::new("tempo", ["calm", "brisk"]),
                FactorAxisSpec::new("difficulty", ["std", "hard"]),
            ],
            forbidden_pairs: Vec::new(),
            interactions: Vec::new(),
        },
    });
    let space = MultiModeFactorSpace::try_new(&spec).expect("3-mode space");
    let m0 = space.enumerate_mode_cells(0); // genuinely strong: Screen ~70, High ~75 (delta +5)
    let m1 = space.enumerate_mode_cells(1); // inverted: Screen ~85 (+15), High ~60 (delta -25)
    let m2 = space.enumerate_mode_cells(2); // uncalibrated: Screen ~72, 0 High pairs

    let mut obs = Vec::new();
    for (i, &cell) in m0.iter().enumerate() {
        obs.push(MultiModeObservation {
            cell,
            fidelity: EvalFidelity::Screen,
            score: 70.0 + (i as f64) * 0.4,
            score_se: 2.0,
            appeal: 7.20,
            appeal_se: 0.08,
        });
    }
    for (i, &cell) in m1.iter().enumerate() {
        obs.push(MultiModeObservation {
            cell,
            fidelity: EvalFidelity::Screen,
            score: 85.0 + (i as f64) * 0.4,
            score_se: 2.0,
            appeal: 7.60,
            appeal_se: 0.08,
        });
    }
    for &cell in &m2 {
        obs.push(MultiModeObservation {
            cell,
            fidelity: EvalFidelity::Screen,
            score: 72.0,
            score_se: 2.0,
            appeal: 7.25,
            appeal_se: 0.08,
        });
    }
    // 2 paired calibration observations each for Mode 0 (+5) and Mode 1 (-25); 0 for Mode 2
    for &cell in m0.iter().take(2) {
        obs.push(MultiModeObservation {
            cell,
            fidelity: EvalFidelity::High,
            score: 75.0,
            score_se: 1.0,
            appeal: 7.35,
            appeal_se: 0.04,
        });
    }
    for &cell in m1.iter().take(2) {
        obs.push(MultiModeObservation {
            cell,
            fidelity: EvalFidelity::High,
            score: 60.0,
            score_se: 1.0,
            appeal: 6.70,
            appeal_se: 0.04,
        });
    }

    let surr_cfg = MultiModeSurrogateConfig::default();
    let surr = fit_multi_mode_surrogate(&space, &obs, &surr_cfg).expect("fit surrogate");
    let (d0, _) = surr.mode_score_delta(0);
    let (d1, _) = surr.mode_score_delta(1);
    let (_, sd2) = surr.mode_score_delta(2);
    assert!(
        d0 > 2.5 && d0 < 7.0,
        "expected mode 0 delta ~+5, got {d0:.2}"
    );
    assert!(
        d1 < -21.0 && d1 > -28.0,
        "expected mode 1 delta ~-25, got {d1:.2}"
    );
    // Exact Bayesian variance check (no double-counted prior_sd^2):
    // 2 pairs per calibrated mode (se_d = hypot(1.0, 2.0), floor = 2.25), tau^2 = 15^2 = 225, lam_0 = 1e-4
    let w = 1.0_f64 / (1.0 + 4.0 + 2.25 * 2.25);
    let p_m = 1.0 / (225.0 + 1.0 / (2.0 * w));
    let var_mu0 = 1.0 / (1e-4 + 2.0 * p_m);
    let expected_sd2 = (var_mu0 + 225.0).sqrt();
    assert!(
        (sd2 - expected_sd2).abs() < 1e-4,
        "uncalibrated mode 2 SD mismatch (double-counted prior_sd^2?): got {sd2:.6}, expected {expected_sd2:.6}"
    );

    // Unpromoted cells: Mode 0 MUST outrank inverted Mode 1 after discrepancy correction
    let p0 = surr.predict_cell(&space, m0[4]).expect("p0");
    let p1 = surr.predict_cell(&space, m1[4]).expect("p1");
    assert!(
        p0.score_mean > p1.score_mean + 8.0,
        "corrected mode 0 ({:.2}) must beat inverted mode 1 ({:.2})",
        p0.score_mean,
        p1.score_mean
    );
    assert!(
        p0.appeal_mean > p1.appeal_mean + 0.4,
        "corrected mode 0 appeal ({:.2}) must beat inverted mode 1 ({:.2})",
        p0.appeal_mean,
        p1.appeal_mean
    );

    // Promotion batch: mode 2 gets calibration floor (1 pair), remaining slots favor mode 0 over mode 1
    let sel = select_multi_mode_batch(
        &space,
        &surr,
        &MultiModeBatchConfig {
            screen_budget: 0,
            promote_budget: 5,
            min_per_mode_screen: 0,
            min_pairs_per_mode: 1,
            frontier_alpha: 0.90,
            ucb_beta: 0.25,
            seed: 7,
        },
    )
    .expect("select batch");
    assert_eq!(sel.promote_cells.len(), 5);
    assert!(
        sel.promote_cells.iter().any(|c| c.mode_idx == 2),
        "uncalibrated mode 2 must receive calibration pair via min_pairs_per_mode"
    );
    let m0_promos = sel.promote_cells.iter().filter(|c| c.mode_idx == 0).count();
    let m1_promos = sel.promote_cells.iter().filter(|c| c.mode_idx == 1).count();
    assert!(
        m0_promos > m1_promos,
        "strong mode 0 ({m0_promos}) must outrank inverted mode 1 ({m1_promos}) for promotion"
    );
}

#[test]
fn cross_mode_pareto_budget_allocation_and_validation_guards() {
    let space = MultiModeFactorSpace::try_new(&two_mode_spec()).expect("space");
    let m0 = space.enumerate_mode_cells(0);
    let m1 = space.enumerate_mode_cells(1);

    // Mode 0 dominates score/appeal frontier overall, while Mode 1 has 1 high-appeal specialist
    let mut cands = Vec::new();
    for (i, &c) in m0.iter().take(5).enumerate() {
        cands.push((c, 80.0 + (i as f64) * 2.0, 7.20 + (i as f64) * 0.05));
    }
    cands.push((m1[0], 78.0, 7.65)); // unique high-appeal Pareto point from Mode 1
    cands.push((m1[1], 70.0, 7.00)); // dominated

    let pareto = compute_multi_mode_pareto(&cands, 60.0, 6.50);
    assert!(pareto.hypervolume > 0.0);
    let front_modes: HashSet<usize> = pareto
        .points
        .iter()
        .filter(|p| p.is_pareto)
        .map(|p| p.cell.mode_idx)
        .collect();
    assert!(front_modes.contains(&0) && front_modes.contains(&1));
    assert!(
        pareto
            .points
            .iter()
            .find(|p| p.cell == m1[1])
            .is_some_and(|p| !p.is_pareto && p.dominated_by_count >= 1)
    );

    // Screening budget enforces min_per_mode_screen floor while letting strong Mode 0 lead
    let mut obs = Vec::new();
    for &c in m0.iter().take(4) {
        obs.push(MultiModeObservation {
            cell: c,
            fidelity: EvalFidelity::Screen,
            score: 88.0,
            score_se: 1.5,
            appeal: 7.55,
            appeal_se: 0.05,
        });
    }
    for &c in m1.iter().take(4) {
        obs.push(MultiModeObservation {
            cell: c,
            fidelity: EvalFidelity::Screen,
            score: 72.0,
            score_se: 1.5,
            appeal: 7.25,
            appeal_se: 0.05,
        });
    }
    let surr =
        fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default()).expect("fit");
    let sel = select_multi_mode_batch(
        &space,
        &surr,
        &MultiModeBatchConfig {
            screen_budget: 6,
            promote_budget: 0,
            min_per_mode_screen: 1,
            min_pairs_per_mode: 0,
            frontier_alpha: 0.90,
            ucb_beta: 0.50,
            seed: 99,
        },
    )
    .expect("screen batch");
    assert_eq!(sel.screen_cells.len(), 6);
    assert!(sel.screen_cells.iter().any(|c| c.mode_idx == 1));
    assert!(sel.screen_cells.iter().filter(|c| c.mode_idx == 0).count() >= 3);

    // All-High fallback uses High directly with zero delta shift
    let high_only = vec![MultiModeObservation {
        cell: m0[0],
        fidelity: EvalFidelity::High,
        score: 81.0,
        score_se: 1.0,
        appeal: 7.45,
        appeal_se: 0.05,
    }];
    let ho_surr =
        fit_multi_mode_surrogate(&space, &high_only, &MultiModeSurrogateConfig::default())
            .expect("high only");
    let ho_post = ho_surr.predict_cell(&space, m0[0]).expect("ho post");
    assert!((ho_post.score_mean - 81.0).abs() < 1e-9);
    assert_eq!(ho_post.score_delta_mean, 0.0);

    // Non-finite observation, negative SE, invalid cell, and invalid batch config rejected
    let mut bad = high_only[0];
    bad.score = f64::NAN;
    assert!(
        fit_multi_mode_surrogate(&space, &[bad], &MultiModeSurrogateConfig::default()).is_err()
    );
    let mut bad_se = high_only[0];
    bad_se.appeal_se = -0.1;
    assert!(
        fit_multi_mode_surrogate(&space, &[bad_se], &MultiModeSurrogateConfig::default()).is_err()
    );
    let mut bad_cell = high_only[0];
    bad_cell.cell = MultiModeCellId {
        mode_idx: 9,
        local_cell_idx: 0,
    };
    assert!(
        fit_multi_mode_surrogate(&space, &[bad_cell], &MultiModeSurrogateConfig::default())
            .is_err()
    );
    assert!(
        select_multi_mode_batch(
            &space,
            &surr,
            &MultiModeBatchConfig {
                screen_budget: 2,
                promote_budget: 0,
                min_per_mode_screen: 0,
                min_pairs_per_mode: 0,
                frontier_alpha: 1.2,
                ucb_beta: 0.5,
                seed: 0,
            },
        )
        .is_err()
    );
}

#[test]
fn validator_pass1_guards_level_fill_blup_mismatch_overflow_and_nan_pareto() {
    // 1. Level-fill floor allocation: 3 modes, budget=2, floor=2 => [1, 1, 0] (not [2, 0, 0])
    let mut spec3 = two_mode_spec();
    spec3.modes.push(ModeSliceSpec {
        mode_id: "third".to_owned(),
        space: SoloFactorSpaceSpec {
            axes: vec![FactorAxisSpec::new("tempo", ["calm", "brisk"])],
            forbidden_pairs: Vec::new(),
            interactions: Vec::new(),
        },
    });
    let space3 = MultiModeFactorSpace::try_new(&spec3).expect("space3");
    let m0 = space3.enumerate_mode_cells(0);
    let m1 = space3.enumerate_mode_cells(1);
    let m2 = space3.enumerate_mode_cells(2);
    let obs_dom = vec![
        MultiModeObservation {
            cell: m0[0],
            fidelity: EvalFidelity::Screen,
            score: 95.0,
            score_se: 1.0,
            appeal: 7.9,
            appeal_se: 0.05,
        },
        MultiModeObservation {
            cell: m1[0],
            fidelity: EvalFidelity::Screen,
            score: 70.0,
            score_se: 1.0,
            appeal: 7.1,
            appeal_se: 0.05,
        },
        MultiModeObservation {
            cell: m2[0],
            fidelity: EvalFidelity::Screen,
            score: 60.0,
            score_se: 1.0,
            appeal: 6.9,
            appeal_se: 0.05,
        },
    ];
    let surr3 = fit_multi_mode_surrogate(&space3, &obs_dom, &MultiModeSurrogateConfig::default())
        .expect("surr3");
    let lf = select_multi_mode_batch(
        &space3,
        &surr3,
        &MultiModeBatchConfig {
            screen_budget: 2,
            promote_budget: 0,
            min_per_mode_screen: 2,
            min_pairs_per_mode: 0,
            frontier_alpha: 1.0,
            ucb_beta: 0.0,
            seed: 5,
        },
    )
    .expect("level fill");
    let mut counts = [0usize; 3];
    for c in lf.screen_cells {
        counts[c.mode_idx] += 1;
    }
    assert_eq!(counts.iter().sum::<usize>(), 2);
    assert!(
        counts.iter().all(|&c| c <= 1),
        "level-fill must grant 1 slot per mode before 2nd slot: got {counts:?}"
    );

    // 2. EB/BLUP posterior on screened-but-unpromoted cell tracks direct observation tightly
    let breakout = m0[0];
    let obs_blup = vec![
        MultiModeObservation {
            cell: breakout,
            fidelity: EvalFidelity::Screen,
            score: 92.0,
            score_se: 0.5,
            appeal: 7.80,
            appeal_se: 0.02,
        },
        MultiModeObservation {
            cell: m0[1],
            fidelity: EvalFidelity::Screen,
            score: 50.0,
            score_se: 0.5,
            appeal: 6.50,
            appeal_se: 0.02,
        },
    ];
    let surr_blup =
        fit_multi_mode_surrogate(&space3, &obs_blup, &MultiModeSurrogateConfig::default())
            .expect("blup");
    let p_break = surr_blup.predict_cell(&space3, breakout).expect("p_break");
    assert!(
        (p_break.score_mean - 92.0).abs() < 1.0,
        "BLUP posterior should track low-SE direct Screen observation, got {:.2}",
        p_break.score_mean
    );
    // Kackar-Harville attenuation shrinks base_score_sd tightly around se_screen = 0.5
    assert!(
        p_break.base_score_sd < 0.6,
        "expected attenuated base_score_sd < 0.6 for se_screen=0.5, got {:.4}",
        p_break.base_score_sd
    );
    // Screened cell High SD includes cell-level noise floor (> epistemic mode delta SD)
    assert!(p_break.score_sd > p_break.score_delta_sd);

    // 3. Space mismatch in predict_cell returns Err(DimensionMismatch)
    let space2 = MultiModeFactorSpace::try_new(&two_mode_spec()).expect("space2");
    assert!(surr3.predict_cell(&space2, m0[0]).is_err());
    // Out-of-bounds mode_idx with matching dim handled without panic (fails cell validation)
    let bad_mode = MultiModeCellId {
        mode_idx: 5,
        local_cell_idx: 0,
    };
    assert!(surr3.predict_cell(&space3, bad_mode).is_err());
    let (ood_m, ood_sd) = surr3.mode_score_delta(99);
    assert!(ood_m.is_finite() && ood_sd.is_finite());

    // 4. Extreme finite prior_sd / noise_floor overflow rejected; extreme SE clamped cleanly
    let bad_cfg = MultiModeSurrogateConfig {
        score_prior_sd: 1e200,
        ..Default::default()
    };
    assert!(fit_multi_mode_surrogate(&space3, &obs_dom, &bad_cfg).is_err());
    let bad_cfg2 = MultiModeSurrogateConfig {
        score_delta_noise_floor: 1e200,
        ..Default::default()
    };
    assert!(fit_multi_mode_surrogate(&space3, &obs_dom, &bad_cfg2).is_err());
    let huge_se = vec![MultiModeObservation {
        cell: m0[0],
        fidelity: EvalFidelity::Screen,
        score: 75.0,
        score_se: 1e200,
        appeal: 7.3,
        appeal_se: 1e200,
    }];
    let huge_surr =
        fit_multi_mode_surrogate(&space3, &huge_se, &MultiModeSurrogateConfig::default())
            .expect("huge se clamped");
    assert!(
        huge_surr
            .predict_cell(&space3, m0[0])
            .expect("pred")
            .score_mean
            .is_finite()
    );

    // 5. pareto_mask drops NaN candidates and never lets them dominate finite points
    let nan_pareto =
        compute_multi_mode_pareto(&[(m0[0], f64::NAN, 8.0), (m0[1], 75.0, 7.30)], 50.0, 6.0);
    assert!(!nan_pareto.points[0].is_pareto && nan_pareto.points[1].is_pareto);
    assert_eq!(nan_pareto.points[1].dominated_by_count, 0);

    // 6. min_need water-fill: pair_counts=[1,1,1], floor=2, budget=3 => all 3 modes get 2nd pair
    let mk_obs = |cell, fidelity, score| MultiModeObservation {
        cell,
        fidelity,
        score,
        score_se: 0.5,
        appeal: 7.4,
        appeal_se: 0.03,
    };
    let mut obs_p = Vec::new();
    for cells in [&m0, &m1, &m2] {
        let sc = if cells[0].mode_idx == 0 { 95.0 } else { 60.0 };
        obs_p.push(mk_obs(cells[0], EvalFidelity::Screen, sc));
        obs_p.push(mk_obs(cells[0], EvalFidelity::High, sc));
        obs_p.push(mk_obs(cells[1], EvalFidelity::Screen, sc));
    }
    // Give mode 0 two extra high-scoring promotion candidates so Pass 2 alone would pick {0}
    // without Pass 1's min_need water-filling floor.
    obs_p.push(mk_obs(m0[2], EvalFidelity::Screen, 95.0));
    obs_p.push(mk_obs(m0[3], EvalFidelity::Screen, 95.0));
    let sp = fit_multi_mode_surrogate(&space3, &obs_p, &MultiModeSurrogateConfig::default())
        .expect("sp");
    let cfg = MultiModeBatchConfig {
        screen_budget: 0,
        promote_budget: 3,
        min_per_mode_screen: 0,
        min_pairs_per_mode: 2,
        frontier_alpha: 1.0,
        ucb_beta: 0.0,
        seed: 1,
    };
    let sel_p = select_multi_mode_batch(&space3, &sp, &cfg).expect("sel_p");
    let p_modes: HashSet<usize> = sel_p.promote_cells.iter().map(|c| c.mode_idx).collect();
    assert_eq!(p_modes, HashSet::from([0, 1, 2]));
}
