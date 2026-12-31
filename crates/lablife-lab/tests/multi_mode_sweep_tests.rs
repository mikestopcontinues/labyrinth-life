#![allow(clippy::expect_used)]

use lablife_lab::surrogate::{
    EvalFidelity, FactorAxisSpec, ModeSliceSpec, MultiModeBatchConfig, MultiModeFactorSpace,
    MultiModeObservation, MultiModeSamplerConfig, MultiModeSpaceSpec, MultiModeSurrogateConfig,
    SoloFactorSpaceSpec, fit_multi_mode_surrogate, select_multi_mode_batch,
    select_multi_mode_batch_masked,
};

fn test_space() -> MultiModeFactorSpace {
    let spec = MultiModeSpaceSpec {
        modes: vec![
            ModeSliceSpec {
                mode_id: "alpha".to_owned(),
                space: SoloFactorSpaceSpec {
                    axes: vec![
                        FactorAxisSpec::new("size", ["s", "m", "l"]),
                        FactorAxisSpec::new("speed", ["slow", "fast"]),
                        FactorAxisSpec::new("bonus", ["off", "on"]),
                    ],
                    forbidden_pairs: vec![(
                        "speed".into(),
                        "slow".into(),
                        "bonus".into(),
                        "on".into(),
                    )],
                    interactions: vec![],
                },
            },
            ModeSliceSpec {
                mode_id: "beta".to_owned(),
                space: SoloFactorSpaceSpec {
                    axes: vec![
                        FactorAxisSpec::new("size", ["s", "m"]),
                        FactorAxisSpec::new("mode_flag", ["a", "b"]),
                    ],
                    forbidden_pairs: vec![],
                    interactions: vec![],
                },
            },
        ],
        shared_axes: vec!["size".to_owned()],
    };
    MultiModeFactorSpace::try_new(&spec).expect("valid space")
}

fn default_sampler() -> MultiModeSamplerConfig {
    MultiModeSamplerConfig {
        screen_budget: 4,
        promote_budget: 2,
        min_per_mode_screen: 1,
        frontier_alpha: 0.65,
    }
}

#[test]
fn masked_acquisition_filters_modes_and_axes_and_keeps_historical_training() {
    let space = test_space();
    let alpha_cells = space.enumerate_mode_cells(0);
    let beta_cells = space.enumerate_mode_cells(1);
    let obs = vec![
        MultiModeObservation {
            cell: alpha_cells[0],
            fidelity: EvalFidelity::Screen,
            score: 7.2,
            appeal: 7.4,
            score_se: 0.1,
            appeal_se: 0.1,
        },
        MultiModeObservation {
            cell: beta_cells[0],
            fidelity: EvalFidelity::Screen,
            score: 8.5,
            appeal: 8.6,
            score_se: 0.08,
            appeal_se: 0.08,
        },
        MultiModeObservation {
            cell: beta_cells[1],
            fidelity: EvalFidelity::High,
            score: 8.4,
            appeal: 8.5,
            score_se: 0.05,
            appeal_se: 0.05,
        },
    ];
    let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
        .expect("fit surrogate");
    let bcfg = MultiModeBatchConfig {
        screen_budget: 4,
        promote_budget: 2,
        min_per_mode_screen: 1,
        min_pairs_per_mode: 1,
        frontier_alpha: 0.65,
        ucb_beta: 1.0,
        seed: 42,
    };

    // active_mask = None matches select_multi_mode_batch bit-for-bit.
    let unmasked = select_multi_mode_batch(&space, &surr, &bcfg).expect("unmasked");
    let masked_none = select_multi_mode_batch_masked(&space, &surr, &bcfg, None).expect("none");
    assert_eq!(unmasked, masked_none);

    // Disable `beta` and narrow `alpha.size` to `["l"]` only.
    let mut sweep = space.default_sweep_config(default_sampler());
    sweep.enabled_modes = vec!["alpha".to_owned()];
    sweep
        .modes
        .get_mut("alpha")
        .expect("alpha")
        .insert("size".to_owned(), vec!["l".to_owned()]);
    let mask = space.compile_active_mask(&sweep).expect("compile mask");
    assert_eq!(mask.enabled_mode_count(), 1);
    assert_eq!(mask.enabled_mode_ids(), &["alpha".to_owned()]);
    assert!(mask.is_mode_enabled(0));
    assert!(!mask.is_mode_enabled(1));
    // For size="l", (slow,off), (fast,off), (fast,on) are coherent (3 cells).
    assert_eq!(mask.active_cell_count(), 3);
    assert_eq!(mask.active_mode_cell_count(0), 3);
    assert_eq!(mask.active_mode_cell_count(1), 0);
    assert_eq!(mask.active_cells().len(), 3);

    let sel = select_multi_mode_batch_masked(&space, &surr, &bcfg, Some(&mask)).expect("masked");
    assert_eq!(sel.screen_cells.len(), 3);
    assert_eq!(sel.promote_cells.len(), 0);
    for c in &sel.screen_cells {
        assert_eq!(c.mode_idx, 0);
        assert!(mask.is_cell_active(*c));
        assert_eq!(space.cell_axis_levels(*c).expect("lvls")["size"], "l");
    }
    // Historical observation on disabled `beta` remains intact inside the surrogate.
    assert_eq!(surr.pair_count(1), 0);
}

#[test]
fn compile_active_mask_rejects_wipeouts_duplicates_unknowns_and_bad_sampler() {
    let space = test_space();

    // Forbidden-pair wipeout: alpha (speed=slow, bonus=on) has 0 coherent cells.
    let mut wipeout = space.default_sweep_config(default_sampler());
    let a = wipeout.modes.get_mut("alpha").expect("alpha");
    a.insert("speed".to_owned(), vec!["slow".to_owned()]);
    a.insert("bonus".to_owned(), vec!["on".to_owned()]);
    assert!(space.compile_active_mask(&wipeout).is_err());

    let mut empty_modes = space.default_sweep_config(default_sampler());
    empty_modes.enabled_modes.clear();
    assert!(space.compile_active_mask(&empty_modes).is_err());

    let mut dup_modes = space.default_sweep_config(default_sampler());
    dup_modes.enabled_modes.push("alpha".to_owned());
    assert!(space.compile_active_mask(&dup_modes).is_err());

    let mut unknown_mode = space.default_sweep_config(default_sampler());
    unknown_mode.enabled_modes.push("gamma".to_owned());
    assert!(space.compile_active_mask(&unknown_mode).is_err());

    let mut bad_lvl = space.default_sweep_config(default_sampler());
    bad_lvl
        .modes
        .get_mut("beta")
        .expect("beta")
        .insert("size".to_owned(), vec!["xl".to_owned()]);
    assert!(space.compile_active_mask(&bad_lvl).is_err());

    let mut missing_axis = space.default_sweep_config(default_sampler());
    missing_axis
        .modes
        .get_mut("beta")
        .expect("beta")
        .remove("mode_flag");
    assert!(space.compile_active_mask(&missing_axis).is_err());

    let mut bad_alpha = space.default_sweep_config(default_sampler());
    bad_alpha.sampler.frontier_alpha = 1.2;
    assert!(space.compile_active_mask(&bad_alpha).is_err());

    let mut zero_screen = space.default_sweep_config(default_sampler());
    zero_screen.sampler.screen_budget = 0;
    assert!(space.compile_active_mask(&zero_screen).is_err());

    let mut huge_promo = space.default_sweep_config(default_sampler());
    huge_promo.sampler.promote_budget = 33;
    assert!(space.compile_active_mask(&huge_promo).is_err());

    let mut huge_floor = space.default_sweep_config(default_sampler());
    huge_floor.sampler.min_per_mode_screen = 9;
    assert!(space.compile_active_mask(&huge_floor).is_err());
}
