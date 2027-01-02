use lablife_lab::surrogate::{
    BoardId, CartesianSpace, FactorAxisSpec, FactorInteraction, FactorSpace, MpAxisSpaceAdapter,
    Mulberry32, SoloFactorSpaceAdapter, SoloFactorSpaceSpec, SweepAxesConfig, SweepConfig,
    SweepConstraints, SweepSamplerConfig, TargetRangeConfig, semantic_cell_key,
};
use std::collections::HashSet;

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn mp_full_v13_sweep_config() -> SweepConfig {
    SweepConfig {
        schema_version: 4,
        updated_at: "2026-12-31T00:00:00Z".to_owned(),
        updated_by: Some("factor-space-test".to_owned()),
        axes: SweepAxesConfig {
            board: vec!["open".to_owned(), "pm18".to_owned()],
            hazard_move: vec!["stop".to_owned(), "ricochet".to_owned()],
            fresh_hex: vec!["off".to_owned(), "once-per-turn".to_owned()],
            goal_swap: vec![
                "blind-top".to_owned(),
                "draw2-pick1".to_owned(),
                "draw1-pick-hand".to_owned(),
            ],
            sanctuary_slot: vec![
                "none".to_owned(),
                "know-how".to_owned(),
                "luck".to_owned(),
                "philosophy".to_owned(),
            ],
            sanctuary_mode: vec![
                "self-or-perim".to_owned(),
                "self-and-perim".to_owned(),
                "card-only".to_owned(),
                "self-or-card".to_owned(),
                "self-and-card".to_owned(),
            ],
            luck: vec![
                "draw3-keep3".to_owned(),
                "draw2-keep3".to_owned(),
                "replace-hand".to_owned(),
            ],
            philosophy_mode: vec![
                "discard-blind-top".to_owned(),
                "discard-draw2-pick1".to_owned(),
                "discard-draw1-hand".to_owned(),
                "keep-goal-hand".to_owned(),
            ],
            command: vec![
                "canon5".to_owned(),
                "canon3".to_owned(),
                "hijack3".to_owned(),
            ],
            stealth_mode: vec![
                "white-only".to_owned(),
                "white-or-same-card".to_owned(),
                "same-card-only".to_owned(),
                "local-teleport".to_owned(),
            ],
            charm_mode: vec![
                "flip-only".to_owned(),
                "peek-and-swap".to_owned(),
                "flip-and-peek".to_owned(),
            ],
            chapters_mode: vec![
                "off".to_owned(),
                "midlife-50".to_owned(),
                "late-twist-66".to_owned(),
                "three-act-33-66".to_owned(),
            ],
            side_hustle_mode: vec![
                "off".to_owned(),
                "luck-only".to_owned(),
                "know-how-only".to_owned(),
                "greed-only".to_owned(),
            ],
            greed_reinvention: vec!["off".to_owned(), "on".to_owned()],
        },
        target_range: TargetRangeConfig::default(),
        constraints: SweepConstraints {
            require_coherent: true,
        },
        sampler: SweepSamplerConfig {
            max_cell_n: 60,
            frontier_alpha: 0.45,
            open_weight: 0.75,
            batch_games: 1000,
        },
    }
}

#[test]
fn factor_space_validates_encodes_decodes_and_samples_deterministically() {
    assert!(FactorSpace::try_new(Vec::new()).is_err());
    assert!(FactorSpace::try_new(vec![FactorAxisSpec::new("", ["a"])]).is_err());
    assert!(FactorSpace::try_new(vec![FactorAxisSpec::new("a", Vec::<&str>::new())]).is_err());
    assert!(
        FactorSpace::try_new(vec![
            FactorAxisSpec::new("dup", ["a", "b"]),
            FactorAxisSpec::new("dup", ["c"]),
        ])
        .is_err()
    );

    let space = FactorSpace::try_new(vec![
        FactorAxisSpec::new("mode", ["hunt", "tour", "hunt"]),
        FactorAxisSpec::new("diff", ["easy", "hard"]),
        FactorAxisSpec::new("timer", ["none", "tight"]),
    ])
    .expect("valid factor space")
    .with_coherence(|sp, coords| {
        let is_tour = sp.level_value(0, coords[0]) == Some("tour");
        let is_tight = sp.level_value(2, coords[2]) == Some("tight");
        !(is_tour && is_tight)
    });

    assert_eq!(space.axis_count(), 3);
    assert_eq!(space.axis_len(0), Some(2));
    assert_eq!(space.total_size(), 8);
    assert_eq!(space.axis_stride(2), Some(4));

    let coherent = space.enumerate_coherent_indices();
    assert_eq!(coherent.len(), 6);
    for &idx in &coherent {
        let coords = space.decode_index(idx).expect("decode index");
        assert_eq!(space.encode_coords(&coords).expect("encode coords"), idx);
        let vals = space.decode_values(idx).expect("decode values");
        assert_eq!(space.encode_values(&vals), Some(coords));
    }
    assert!(space.encode_coords(&[0, 0, 9]).is_err());
    assert!(space.decode_index(8).is_none());

    let origin = space
        .encode_values(&["hunt", "easy", "none"])
        .expect("origin");
    let nbrs = space.one_edit_neighbors(&origin);
    assert_eq!(nbrs.len(), 3);
    let tour_none = space
        .encode_values(&["tour", "easy", "none"])
        .expect("tour none");
    let tour_nbrs = space.one_edit_neighbors(&tour_none);
    assert_eq!(tour_nbrs.len(), 2);

    // Exhaustively sample every coherent point without repeats via coprime fallback
    let mut rng = Mulberry32::new(42);
    let mut seen: HashSet<Vec<usize>> = HashSet::new();
    while let Some(pt) = space.sample_unmeasured(|c| seen.contains(c), || rng.next_f64()) {
        assert!(space.is_coherent(&pt));
        assert!(seen.insert(pt));
    }
    assert_eq!(seen.len(), 6);

    // Reject duplicate-axis and out-of-bounds interactions
    assert!(
        space
            .feature_basis(vec![FactorInteraction {
                a_axis: 0,
                a_level: 1,
                b_axis: 0,
                b_level: 1,
            }])
            .is_err()
    );
    assert!(
        space
            .feature_basis(vec![FactorInteraction {
                a_axis: 0,
                a_level: 5,
                b_axis: 1,
                b_level: 0,
            }])
            .is_err()
    );
}

#[test]
fn solo_factor_space_adapter_plugs_into_shared_csr_ridge_engine() {
    let spec = SoloFactorSpaceSpec {
        axes: vec![
            FactorAxisSpec::new("archetype", ["shadow-hunt", "grand-tour", "byos-puzzle"]),
            FactorAxisSpec::new("difficulty", ["gentle", "standard", "cruel"]),
            FactorAxisSpec::new("botTempo", ["calm", "brisk"]),
            FactorAxisSpec::new("winCondition", ["win-loss", "crisis-timer"]),
        ],
        forbidden_pairs: vec![
            (
                "archetype".to_owned(),
                "byos-puzzle".to_owned(),
                "winCondition".to_owned(),
                "crisis-timer".to_owned(),
            ),
            (
                "archetype".to_owned(),
                "grand-tour".to_owned(),
                "difficulty".to_owned(),
                "cruel".to_owned(),
            ),
        ],
        interactions: vec![(
            "archetype".to_owned(),
            "shadow-hunt".to_owned(),
            "winCondition".to_owned(),
            "crisis-timer".to_owned(),
        )],
    };
    let adapter = SoloFactorSpaceAdapter::try_new(&spec).expect("solo adapter");
    let pts = adapter.enumerate_coherent_points();
    // Total = 3 * 3 * 2 * 2 = 36
    // Forbidden: (byos-puzzle, crisis-timer) = 3 * 2 = 6; (grand-tour, cruel) = 2 * 2 = 4; disjoint => 26
    assert_eq!(adapter.space().total_size(), 36);
    assert_eq!(pts.len(), 26);

    assert!(
        adapter
            .encode_coherent_values(&["byos-puzzle", "standard", "calm", "crisis-timer"])
            .is_err()
    );
    let target_pt = adapter
        .encode_coherent_values(&["shadow-hunt", "standard", "brisk", "crisis-timer"])
        .expect("coherent target");

    // Synthetic smooth ground-truth rating across all 26 coherent solo points
    let true_bgg = |c: &[usize]| -> f64 {
        let mut y = 6.75;
        y += match c[0] {
            0 => 0.35,
            1 => 0.20,
            _ => -0.35,
        };
        y += match c[1] {
            1 => 0.18,
            2 => -0.10,
            _ => 0.0,
        };
        if c[2] == 1 {
            y += 0.14;
        }
        if c[3] == 1 {
            y += 0.22;
        }
        if c[0] == 0 && c[3] == 1 {
            y += 0.30;
        }
        y
    };

    let pt_refs: Vec<&[usize]> = pts.iter().map(Vec::as_slice).collect();
    let ys: Vec<f64> = pts.iter().map(|c| true_bgg(c)).collect();
    let ses = vec![0.03; pts.len()];

    let fit = adapter
        .fit_metric_surrogate(&pt_refs, &ys, &ses, 0.8)
        .expect("fit solo surrogate");
    assert_eq!(fit.dim, adapter.basis().dim());
    assert_eq!(fit.dim, 1 + 2 + 2 + 1 + 1 + 1); // intercept + main effects + 1 interaction

    let (pred_t, var_t) = adapter.predict_metric(&fit, &target_pt).expect("predict");
    let truth_t = true_bgg(&target_pt);
    assert!(
        (pred_t - truth_t).abs() < 0.08,
        "solo CSR ridge missed target: pred={pred_t:.4}, truth={truth_t:.4}"
    );
    assert!(var_t > 0.0 && var_t.is_finite());

    // Exact bit-for-bit match against calling the underlying CSR weighted ridge primitives directly
    let direct_csr = adapter.basis().pack_csr(&pt_refs).expect("pack csr");
    let direct_fit = lablife_lab::surrogate::fit_weighted_ridge_sparse(
        &direct_csr,
        &ys,
        &ses,
        0.8,
        adapter.basis().main_end(),
    );
    let target_row = adapter.basis().encode_coords(&target_pt).expect("encode");
    let (direct_pred, direct_var) =
        lablife_lab::surrogate::predict_ridge_sparse(&direct_fit, &target_row);
    assert_eq!(pred_t.to_bits(), direct_pred.to_bits());
    assert_eq!(var_t.to_bits(), direct_var.to_bits());

    let mut max_err = 0.0f64;
    for pt in &pts {
        let (p, _) = adapter.predict_metric(&fit, pt).expect("predict all");
        max_err = max_err.max((p - true_bgg(pt)).abs());
    }
    assert!(max_err < 0.12, "unexpected max residual {max_err:.4}");

    // Bad/incoherent prediction request fails loudly
    assert!(adapter.predict_metric(&fit, &[2, 1, 0, 1]).is_err());
    assert!(
        adapter
            .fit_metric_surrogate(&pt_refs, &ys[..ys.len() - 1], &ses, 0.8)
            .is_err()
    );
}

#[test]
fn mp_axis_space_adapter_preserves_factor_space_and_v13_full_coherent_count() {
    let cfg = mp_full_v13_sweep_config();
    assert_eq!(cfg.target_range.max, 34);
    let space: MpAxisSpaceAdapter =
        CartesianSpace::from_sweep_config(cfg).expect("mp axis space adapter");
    assert_eq!(space.factor_space().axis_count(), 11);
    assert_eq!(
        space.factor_space().axis_stride(10),
        Some(space.per_board_total)
    );
    assert_eq!(space.sk_combos.len(), 107);
    assert_eq!(space.total_configs, 2_958_336);
    assert_eq!(space.factor_space().total_size(), 2_958_336);
    assert_eq!(space.feature_plan.version, 2);
    assert!(space.feature_plan.dim > 0 && space.feature_plan.dim <= 300);

    // Sample & round-trip indices across the full 2,958,336-config space.
    for &bd in &space.boards {
        for idx in [0usize, 1, 13, 107, 4_099, space.per_board_total - 1] {
            let gc = space.decode_index(bd, idx);
            let reparsed = space.parse_active_key(&gc.key).expect("parse active key");
            assert_eq!(reparsed.key, gc.key, "key mismatch at idx={idx}");
            assert_eq!(reparsed.id, gc.id, "id mismatch at idx={idx}");
            assert_eq!(
                semantic_cell_key(&gc.axes, 4, 18),
                semantic_cell_key(&reparsed.axes, 4, 18)
            );
            assert_eq!(gc.key.split('|').count(), 15);
            assert_eq!(semantic_cell_key(&gc.axes, 4, 18).split('|').count(), 16);
        }
    }

    let wrapped = space.decode_index(BoardId::Open, space.per_board_total + 3);
    let direct = space.decode_index(BoardId::Open, 3);
    assert_eq!(wrapped.key, direct.key);

    let first = space.decode_index(BoardId::Open, 0);
    let first_sck = semantic_cell_key(&first.axes, 4, 18);
    assert_eq!(
        first_sck,
        "open|stop|off|blind-top|none|none|draw3-keep3|discard-blind-top|canon5|white-only|flip-only|off|off|off|4|18"
    );
    let _ = fnv1a_64(first_sck.as_bytes());

    // Verify `goal_swap = "keep-goal-hand"` round-trips through `CartesianSpace` with `-gkh` slug.
    let mut kgh_cfg = mp_full_v13_sweep_config();
    kgh_cfg.axes.goal_swap.push("keep-goal-hand".to_owned());
    let kgh_space = CartesianSpace::from_sweep_config(kgh_cfg).expect("kgh space");
    let mut kgh_axes = first.axes.clone();
    kgh_axes.goal_swap = "keep-goal-hand".to_owned();
    let kgh_key = lablife_lab::surrogate::full_key(&kgh_axes, "opt");
    let parsed = kgh_space
        .parse_active_key(&kgh_key)
        .expect("parse keep-goal-hand key");
    assert_eq!(parsed.axes.goal_swap, "keep-goal-hand");
    assert!(
        parsed.id.contains("-gkh-"),
        "expected `-gkh-` slug in `{}`",
        parsed.id
    );
    assert_eq!(
        kgh_space.parse_active_key(&parsed.key).expect("reparse").id,
        parsed.id
    );
    assert_eq!(
        kgh_space
            .parse_active_key(&parsed.key)
            .expect("reparse")
            .key,
        parsed.key
    );

    // Every sweepable `goal_swap` option in the canonical catalog must produce a distinct ID.
    let catalog = lablife_core::canonical_axis_catalog();
    let gs_spec = catalog
        .axes
        .iter()
        .find(|a| a.id == lablife_core::AxisId::GoalSwap)
        .expect("goal_swap catalog entry");
    let mut ids = HashSet::new();
    let mut saw_kgh = false;
    for opt in gs_spec.options.iter().filter(|o| o.in_sweep) {
        if opt.value == "keep-goal-hand" {
            saw_kgh = true;
        }
        let mut ax = first.axes.clone();
        ax.goal_swap = opt.value.to_owned();
        let norm = lablife_lab::surrogate::NormalizedAxes::from_axes(&ax);
        let id = lablife_lab::surrogate::format_config_id(&norm);
        assert!(
            ids.insert(id.clone()),
            "duplicate format_config_id `{id}` for goal_swap=`{}`",
            opt.value
        );
    }
    assert!(
        saw_kgh,
        "expected keep-goal-hand in canonical goal_swap sweep options"
    );
}

#[test]
fn factor_space_and_solo_adapter_edge_guards() {
    // Radix overflow rejected cleanly
    let huge_levels: Vec<String> = (0..1_024).map(|i| format!("l{i}")).collect();
    let overflow_axes: Vec<FactorAxisSpec> = (0..7)
        .map(|a| FactorAxisSpec::new(format!("a{a}"), huge_levels.iter().cloned()))
        .collect();
    assert!(FactorSpace::try_new(overflow_axes).is_err());

    // Single-level axis has 0 non-reference main-effect columns and 1 intercept column
    let singleton = FactorSpace::try_new(vec![FactorAxisSpec::new("fixed", ["only"])])
        .expect("singleton space");
    assert_eq!(singleton.total_size(), 1);
    let singleton_basis = singleton
        .feature_basis(Vec::new())
        .expect("singleton basis");
    assert_eq!(singleton_basis.dim(), 1);
    assert_eq!(singleton_basis.main_end(), 1);

    // Swapped duplicate interaction deduplicates to a single column
    let two_axis = FactorSpace::try_new(vec![
        FactorAxisSpec::new("x", ["x0", "x1"]),
        FactorAxisSpec::new("y", ["y0", "y1"]),
    ])
    .expect("two-axis space");
    let basis = two_axis
        .feature_basis(vec![
            FactorInteraction {
                a_axis: 0,
                a_level: 1,
                b_axis: 1,
                b_level: 1,
            },
            FactorInteraction {
                a_axis: 1,
                a_level: 1,
                b_axis: 0,
                b_level: 1,
            },
        ])
        .expect("deduped interactions");
    assert_eq!(basis.interactions().len(), 1);
    assert_eq!(basis.dim(), 4);

    // Same-axis forbidden pair rejected loudly in SoloFactorSpaceAdapter
    assert!(
        SoloFactorSpaceAdapter::try_new(&SoloFactorSpaceSpec {
            axes: vec![
                FactorAxisSpec::new("archetype", ["hunt", "tour"]),
                FactorAxisSpec::new("tempo", ["calm", "brisk"]),
            ],
            forbidden_pairs: vec![(
                "archetype".to_owned(),
                "hunt".to_owned(),
                "archetype".to_owned(),
                "tour".to_owned(),
            )],
            interactions: Vec::new(),
        })
        .is_err()
    );

    // fit_ridge rejects negative SE and variance-overflowing / underflowing base_prior_sd
    let pts: [&[usize]; 2] = [&[0, 0], &[1, 1]];
    assert!(
        basis
            .fit_ridge(&pts, &[1.0, 2.0], &[-0.1, 0.1], 1.0)
            .is_err()
    );
    assert!(
        basis
            .fit_ridge(&pts, &[1.0, 2.0], &[0.1, 0.1], 1e200)
            .is_err()
    );
    assert!(
        basis
            .fit_ridge(&pts, &[1.0, 2.0], &[0.1, 0.1], 1e-200)
            .is_err()
    );

    // predict_ridge rejects truncated beta / cov_beta buffers
    let mut bad_fit = basis
        .fit_ridge(&pts, &[1.0, 2.0], &[0.1, 0.1], 1.0)
        .expect("valid fit");
    bad_fit.beta.pop();
    assert!(basis.predict_ridge(&bad_fit, &[0, 0]).is_err());
    let mut bad_cov = basis
        .fit_ridge(&pts, &[1.0, 2.0], &[0.1, 0.1], 1.0)
        .expect("valid fit");
    bad_cov.cov_beta.pop();
    assert!(basis.predict_ridge(&bad_cov, &[0, 0]).is_err());

    // u128 coprime fallback stays overflow-free even when total_size = 10^18
    // (step * coprime_stride exceeds u64::MAX for steps > ~30!)
    let labels: Vec<String> = (0..1_000usize).map(|i| format!("v{i}")).collect();
    let large_space = FactorSpace::try_new(
        (0..6)
            .map(|a| FactorAxisSpec::new(format!("ax{a}"), labels.iter().cloned()))
            .collect(),
    )
    .expect("10^18 factor space");
    assert_eq!(large_space.total_size(), 1_000_000_000_000_000_000);
    let checks = std::cell::Cell::new(0usize);
    let sampled = large_space.sample_unmeasured(
        |_| {
            let n = checks.get();
            checks.set(n + 1);
            n < 96 // reject 32 random probes + 64 coprime fallback steps (> u64::MAX product!)
        },
        || 0.99,
    );
    assert!(sampled.is_some());
    assert!(checks.get() >= 97);
}
