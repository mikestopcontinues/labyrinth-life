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

fn mp_fixture_sweep_config() -> SweepConfig {
    SweepConfig {
        schema_version: 2,
        updated_at: "2026-12-29T00:00:00Z".to_owned(),
        updated_by: Some("factor-space-test".to_owned()),
        axes: SweepAxesConfig {
            board: vec!["open".to_owned(), "pm9".to_owned()],
            turn_order: vec!["choice".to_owned(), "move-first".to_owned()],
            hazards: vec!["physical-only".to_owned(), "canonical".to_owned()],
            void_rule: vec!["optional-swap".to_owned(), "auto-replace".to_owned()],
            hazard_move: vec!["ricochet".to_owned(), "stop".to_owned()],
            luck: vec!["draw2-keep3".to_owned(), "sanctuary".to_owned()],
            sanctuary_slot: vec!["know-how".to_owned(), "luck".to_owned()],
            sanctuary_mode: vec!["perim-only".to_owned(), "self-and-perim".to_owned()],
            know_how_override: vec!["remove-only".to_owned()],
            command: vec!["canon5".to_owned(), "canon3".to_owned()],
            deck_exhaustion: vec!["reshuffle".to_owned()],
            target_ladders: Vec::new(),
            move_steps: vec!["5".to_owned()],
            power_use: vec!["mandatory".to_owned()],
            fresh_hex: vec!["off".to_owned()],
            goal_swap: vec!["blind-top".to_owned(), "crossroads3".to_owned()],
            market_mode: vec!["blind-deck".to_owned(), "open-3".to_owned()],
            chapters_mode: vec!["off".to_owned()],
            side_hustle_mode: vec!["off".to_owned()],
            greed_reinvention: vec!["off".to_owned()],
            last_lap_finale: vec!["off".to_owned()],
            mid_stride_play: vec!["off".to_owned()],
            creativity_mode: vec!["board-only".to_owned(), "board-or-market".to_owned()],
            faith_mode: vec!["own-goal-only".to_owned()],
            two_player_mode: vec!["standard".to_owned()],
        },
        target_ladders: Vec::new(),
        target_range: TargetRangeConfig {
            min: 12,
            max: 24,
            coarse_step: 3,
        },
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
fn mp_axis_space_adapter_preserves_factor_space_and_live_key_hashes() {
    let cfg = mp_fixture_sweep_config();
    let space: MpAxisSpaceAdapter =
        CartesianSpace::from_sweep_config(cfg).expect("mp axis space adapter");
    assert_eq!(space.factor_space().axis_count(), 17);
    assert_eq!(
        space.factor_space().axis_stride(16),
        Some(space.per_board_total)
    );
    assert_eq!(space.factor_space().total_size(), space.total_configs);

    // Every flat index round-trips through decode_index -> parse_active_key
    let all = space.enumerate_all();
    assert_eq!(all.len(), space.total_configs);
    for (idx, gc) in all.iter().enumerate() {
        let reparsed = space.parse_active_key(&gc.key).expect("parse active key");
        assert_eq!(reparsed.key, gc.key, "key mismatch at idx={idx}");
        assert_eq!(reparsed.id, gc.id, "id mismatch at idx={idx}");
        let sck_a = semantic_cell_key(&gc.axes, 4, 18);
        let sck_b = semantic_cell_key(&reparsed.axes, 4, 18);
        assert_eq!(sck_a, sck_b, "semantic_cell_key mismatch at idx={idx}");
    }

    // Wrapped per-board index still decodes cleanly inside the board slice
    let wrapped = space.decode_index(BoardId::Open, space.per_board_total + 3);
    let direct = space.decode_index(BoardId::Open, 3);
    assert_eq!(wrapped.key, direct.key);

    // Verify exact pre-refactor 16-radix decode order (HEAD 23e72c9) matches FactorSpace identically
    for &bd in &space.boards {
        for idx in 0..space.per_board_total {
            let mut rem = idx;
            let mut take = |len: usize| -> usize {
                let i = rem % len;
                rem /= len;
                i
            };
            let i_tp = take(space.two_player_modes.len());
            let i_fa = take(space.faith_modes.len());
            let i_mid = take(space.mid_stride_plays.len());
            let i_ll = take(space.last_lap_finales.len());
            let i_gr = take(space.greed_reinventions.len());
            let i_sh = take(space.side_hustle_modes.len());
            let i_ch = take(space.chapters_modes.len());
            let i_fh = take(space.fresh_hexes.len());
            let i_pu = take(space.power_uses.len());
            let i_ms = take(space.move_steps.len());
            let i_deck = take(space.decks.len());
            let i_cmd = take(space.cmds.len());
            let i_sk = take(space.sk_combos.len());
            let i_hm = take(space.hmoves.len());
            let i_hv = take(space.hazard_void_pairs.len());
            let i_turn = take(space.turns.len());
            let got = space.decode_index(bd, idx);
            assert_eq!(got.axes.two_player_mode, space.two_player_modes[i_tp]);
            assert_eq!(got.axes.faith_mode, space.faith_modes[i_fa]);
            assert_eq!(got.axes.mid_stride_play, space.mid_stride_plays[i_mid]);
            assert_eq!(got.axes.last_lap_finale, space.last_lap_finales[i_ll]);
            assert_eq!(got.axes.greed_reinvention, space.greed_reinventions[i_gr]);
            assert_eq!(got.axes.side_hustle_mode, space.side_hustle_modes[i_sh]);
            assert_eq!(got.axes.chapters_mode, space.chapters_modes[i_ch]);
            assert_eq!(got.axes.fresh_hex, space.fresh_hexes[i_fh]);
            assert_eq!(got.axes.power_use, space.power_uses[i_pu]);
            assert_eq!(got.axes.move_steps, space.move_steps[i_ms]);
            assert_eq!(got.axes.command, space.cmds[i_cmd]);
            assert_eq!(got.axes.luck, space.sk_combos[i_sk].luck);
            assert_eq!(got.axes.hazard_move, space.hmoves[i_hm]);
            assert_eq!(got.axes.hazards, space.hazard_void_pairs[i_hv].hazards);
            assert_eq!(got.axes.turn_order, space.turns[i_turn]);
            assert_eq!(got.axes.deck_exhaustion, ""); // "reshuffle" compacts to ""
            assert_eq!(i_deck, 0);
        }
    }

    // Deterministically check FeaturePlanSpec + semantic_cell_key hashes match canonical baseline
    let fp_json = serde_json::to_string(&space.feature_plan).expect("serialize feature_plan");
    let fp_hash = fnv1a_64(fp_json.as_bytes());
    let first_sck = semantic_cell_key(&all[0].axes, 4, 18);
    let sck_hash = fnv1a_64(first_sck.as_bytes());

    assert_eq!(space.feature_plan.version, 2);
    assert!(space.feature_plan.dim > 0 && space.feature_plan.dim <= 300);
    assert_eq!(
        first_sck,
        "open|choice|physical-only|optional-swap|ricochet|draw2-keep3|know-how|perim-only|canon5||reshuffle|5|mandatory|off|blind-top|blind-deck|off|off|off|off|off|board-only|own-goal-only|standard|4|18",
        "semantic_cell_key format drifted"
    );
    assert_eq!(sck_hash, 0xd73e_91ab_b452_668a);
    assert_eq!(space.feature_plan.dim, 57);
    assert_eq!(
        fp_hash, 0xc6ea_5e3b_553b_ecf8,
        "FeaturePlanSpec hash drifted from canonical baseline"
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
