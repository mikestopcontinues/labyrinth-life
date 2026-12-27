use lablife_audience::RulesetAxes;
use lablife_lab::dup_deal_len_for_players;
use lablife_lab::surrogate::*;

    

    #[test]
    fn empirical_bayes_block_se_is_smooth_and_covers_all_5p_counts() {
        // Verify structural invariant: initial skill steps produce >= 3 duplicate-deal blocks for every p=2..=6
        let init_skill_n = [0usize, 0, 12, 12, 12, 15, 12];
        for (p, &n_init) in init_skill_n.iter().enumerate().skip(2) {
            let blocks = n_init / dup_deal_len_for_players(p);
            assert!(
                blocks >= 3,
                "player count {p}P initial skill step {n_init} gives only {blocks} < 3 blocks",
            );
        }

        // Smooth monotonic shrinkage across B = 1..10 (no discontinuous cliff at B = 3!)
        let mut prev = f64::INFINITY;
        for b in 1..=10 {
            let emp_se = Some((0.25f64 / (b as f64)).sqrt());
            let se = empirical_bayes_block_se(emp_se, b, 0.42, 0.015);
            assert!(se.is_finite() && se > 0.0);
            assert!(se <= prev + 1e-12, "EB SE increased at B={b}: {se} > {prev}");
            prev = se;
        }
        assert!(empirical_bayes_block_se(None, 0, 0.42, 0.015).is_infinite());
    }

    #[test]
    fn sherman_morrison_matches_direct_matrix_inversion() {
        let d = 5;
        let mut xtx = vec![0.0; d * d];
        for i in 0..d {
            xtx[i * d + i] = 2.0 + (i as f64) * 0.3;
        }
        xtx[1] = 0.4;
        xtx[d] = 0.4;
        xtx[2 * d + 4] = -0.3;
        xtx[4 * d + 2] = -0.3;
        let mut cov_sm = cholesky_invert(&xtx, d);

        let row = SparseRow {
            idx: vec![0, 2, 4],
            val: vec![1.0, 0.75, -0.5],
        };
        let noise_var = 0.5;
        sherman_morrison_update(&mut cov_sm, &row, d, noise_var);

        // Direct recomputation of (X^T X + x x^T / noise_var)^{-1}
        let mut xtx2 = xtx.clone();
        for (&ia, &va) in row.idx.iter().zip(row.val.iter()) {
            for (&ib, &vb) in row.idx.iter().zip(row.val.iter()) {
                xtx2[usize::from(ia) * d + usize::from(ib)] += (va * vb) / noise_var;
            }
        }
        let cov_direct = cholesky_invert(&xtx2, d);
        for i in 0..(d * d) {
            assert!(
                (cov_sm[i] - cov_direct[i]).abs() < 1e-10,
                "Sherman-Morrison mismatch at {i}: {} vs {}",
                cov_sm[i],
                cov_direct[i]
            );
        }
    }

    #[test]
    fn cokriging_5p_transfers_information_across_correlated_player_counts() {
        let mu = [70.0, 75.0, 76.0, 77.0, 78.0];
        // Strong 3P-6P correlation (r=0.85), weak 2P correlation (r=0.05)
        let mut sigma = [[0.0; 5]; 5];
        for i in 0..5 {
            sigma[i][i] = 16.0;
            for j in (i + 1)..5 {
                let r = if i == 0 { 0.05 } else { 0.85 };
                sigma[i][j] = r * 16.0;
                sigma[j][i] = r * 16.0;
            }
        }
        // Observe ONLY 4P (idx 2) = 86.0 (+10 above prior) with obs_var = 2.0
        let obs = [None, None, Some(86.0), None, None];
        let obs_var = [f64::INFINITY, f64::INFINITY, 2.0, f64::INFINITY, f64::INFINITY];
        let (pm, pc) = cokriging_update_5p(&mu, &sigma, &obs, &obs_var);

        // 4P moves strongly toward 86.0; 3P/5P/6P move strongly upward (+7.5 pts); 2P barely shifts (+0.4)
        assert!(pm[2] > 84.5 && pm[2] < 86.0);
        assert!(pm[1] > 82.0 && pm[3] > 84.0 && pm[4] > 85.0);
        assert!((pm[0] - 70.0).abs() < 1.0);
        // Posterior variances for 3P/5P/6P drop sharply (> 55% variance reduction!)
        assert!(pc[3][3] < sigma[3][3] * 0.45);
        // Cholesky factor of post_cov must exist cleanly
        assert!(try_cholesky_5x5(&pc).is_some());
    }

    #[test]
    fn bivariate_margin_cokriging_respects_same_match_obs_correlation() {
        // 1. Passing identical observation (`obs_m == obs_g`, `var_obs_m == var_obs_g`, `rho_obs -> 0.95`)
        //    must NOT fabricate fake variance reduction beyond scalar precision `0.020`!
        let (pg_dup, pv_dup) = bivariate_margin_cokriging(
            0.20, 0.04, 0.20, 0.04, 0.92, 0.30, 0.04, 0.30, 0.04, 0.95,
        );
        assert!(
            pv_dup >= 0.019,
            "bivariate co-kriging double-counted same-match luck: pv={pv_dup}"
        );
        assert!(pg_dup <= 0.305, "duplicate obs pushed mean past obs: {pg_dup}");

        // 2. When continuous margin has genuinely lower noise (`0.008` vs `0.04`) with realistic `rho_obs=0.82`
        //    and strong prior correlation (`rho_prior=0.92`), it cleanly reduces posterior variance!
        let (post_g, post_var) = bivariate_margin_cokriging(
            0.20, 0.04, 0.15, 0.03, 0.92, 0.25, 0.04, 0.30, 0.008, 0.82,
        );
        assert!(
            post_var < 0.017,
            "margin co-kriging failed to shrink variance when margin has higher SNR: {post_var}"
        );
        assert!(post_g > 0.24, "high observed margin should lift gap estimate: {post_g}");
    }

    #[test]
    fn hierarchical_ridge_v2_rbf_captures_distinct_per_p_interior_peaks() {
        let spec = FeaturePlanSpec {
            version: 2,
            dim: 9,
            main_end: 9,
            boards: vec!["pm9".to_owned()],
            turns: vec!["move-first".to_owned()],
            hazards: vec![],
            voids: vec![],
            hmoves: vec![],
            lucks: vec![],
            sks: vec![],
            cmds: vec![],
            decks: vec![],
            ladders: vec![],
            move_steps: vec![],
            power_uses: vec![],
            fresh_hexes: vec![],
            goal_swaps: vec![],
            market_modes: vec![],
            chapters_modes: vec![],
            side_hustle_modes: vec![],
            greed_reinventions: vec![],
            last_lap_finales: vec![],
            mid_stride_plays: vec![],
            creativity_modes: vec![],
            faith_modes: vec![],
            two_player_modes: vec![],
            use_cont_target: true,
            cont_target_center: 18.6,
            cont_target_scale: 5.0,
            target_min: 10,
            target_max: 30,
            target_rbf_knots: vec![10.0, 15.0, 20.0, 25.0, 30.0],
            target_rbf_length_scale: 4.5,
            target_rbf_in_z_space: false,
            interactions: vec![],
            target_slope_interactions: vec![],
        };
        let true_peaks: [f64; 7] = [0.0, 0.0, 26.0, 21.0, 18.0, 16.0, 14.0];
        let base_ax = RulesetAxes {
            board: "open".to_owned(),
            turn_order: "choice".to_owned(),
            hazards: "physical-only".to_owned(),
            void_rule: "optional-swap".to_owned(),
            hazard_move: "stop".to_owned(),
            luck: "draw3-keep3".to_owned(),
            sanctuary_slot: "know-how".to_owned(),
            sanctuary_mode: "self-and-perim".to_owned(),
            command: "canon3".to_owned(),
            rules_weight: 2,
            know_how_override: String::new(),
            target_offset: 0,
            deck_exhaustion: String::new(),
            ..Default::default()
        };
        let mut rows = Vec::new();
        let mut obs_meta = Vec::new();
        for &p in &PLAYERS {
            for &t in &[10i16, 14, 18, 22, 26, 30] {
                let mut ax = base_ax.clone();
                if (t - 10) % 8 == 0 {
                    ax.board = "pm9".to_owned();
                }
                let row = eval_feature_sparse_for_cell(&spec, &ax, p, t);
                let dist = f64::from(t) - true_peaks[p];
                let y = 88.0 - 0.18 * dist * dist + if ax.board == "pm9" { -1.5 } else { 0.0 };
                rows.push(row);
                obs_meta.push((format!("cfg-{}", ax.board), p, t, y));
            }
        }
        let obs: Vec<PooledObs<'_>> = obs_meta
            .iter()
            .zip(rows.iter())
            .map(|((ck, p, tgt, y), r)| PooledObs {
                config_key: ck.as_str(),
                base_row: r,
                players: *p,
                target: *tgt,
                y: *y,
                se: 0.4,
            })
            .collect();
        let res = fit_hierarchical_ridge_and_project(&obs, &spec, 5.0, 75.0);
        // Verify each player count independently recovers its OWN interior peak within ±1 point!
        let mut curves: [Vec<(i16, f64)>; 5] = Default::default();
        for (pi, &p) in PLAYERS.iter().enumerate() {
            let fit = &res.per_p_fits[pi];
            assert_eq!(fit.dim, spec.dim);
            let mut best_t = 10i16;
            let mut best_y = f64::NEG_INFINITY;
            for t in 10..=30i16 {
                let row = eval_feature_sparse_for_cell(&spec, &base_ax, p, t);
                let (mu, var) = predict_ridge_sparse(fit, &row);
                assert!(mu.is_finite() && var.is_finite() && var > 0.0);
                curves[pi].push((t, mu));
                if mu > best_y {
                    best_y = mu;
                    best_t = t;
                }
            }
            assert!(
                (f64::from(best_t) - true_peaks[p]).abs() <= 1.0,
                "{p}P recovered peak T={best_t}, expected {}",
                true_peaks[p]
            );
        }
        let mono = solve_monotonic_targets(&curves);
        for w in PLAYERS.windows(2) {
            assert!(
                mono[w[0]] >= mono[w[1]],
                "monotonic DP violated: T[{}]={} < T[{}]={}",
                w[0],
                mono[w[0]],
                w[1],
                mono[w[1]]
            );
        }
    }

    #[test]
    fn solve_monotonic_targets_supports_both_directions_and_guards_empty() {
        // Non-decreasing peaks: higher player counts want higher targets!
        let inc_peaks: [i16; 5] = [12, 15, 18, 22, 26];
        let inc_curves: [Vec<(i16, f64)>; 5] = std::array::from_fn(|pi| {
            (10..=30i16)
                .map(|t| (t, 90.0 - 0.5 * f64::from((t - inc_peaks[pi]).pow(2))))
                .collect()
        });
        let inc = solve_monotonic_targets(&inc_curves);
        for (pi, &p) in PRIMARY_PLAYERS.iter().enumerate() {
            assert_eq!(inc[p], inc_peaks[pi], "failed to recover non-decreasing {p}P");
        }
        assert_eq!(inc[6], inc[5]);
        // Guard against mismatched/empty curve lengths without panicking
        let bad: [Vec<(i16, f64)>; 5] = [vec![(10, 1.0)], vec![], vec![], vec![], vec![]];
        assert_eq!(solve_monotonic_targets(&bad), [0, 0, 24, 20, 18, 16, 16]);
    }

    #[test]
    fn condition_target_curve_1d_eliminates_pothole_evasion() {
        let t_min = 10i16;
        let n_t = 21usize;
        let prior_m = vec![85.0; n_t];
        let prior_v = vec![9.0; n_t]; // tau2 = 6.0, epi = 3.0
        // Measure t = 18 at 77.0 (-8 pts below prior!) with low sampling variance 0.5
        let (pm, pv) = condition_target_curve_1d(t_min, &prior_m, &prior_v, 6.0, &[(18, 77.0, 0.5)]);
        let m18 = pm[(18 - t_min) as usize];
        let m19 = pm[(19 - t_min) as usize];
        let m28 = pm[(28 - t_min) as usize];
        // t = 19 must be dragged down strongly along with t = 18 (no pothole evasion!)
        assert!(m18 < 78.0, "t=18 did not update toward obs: {m18}");
        assert!(
            (m19 - m18).abs() < 1.0 && m19 < 78.5,
            "t=19 evaded t=18 negative residual (pothole evasion!): m18={m18}, m19={m19}"
        );
        // Far-away t = 28 still inherits ruleset-level shift while retaining more uncertainty
        assert!(m28 < 80.5, "far target failed to inherit ruleset residual: {m28}");
        assert!(pv[(19 - t_min) as usize] < prior_v[0] * 0.35);
        assert!(pv[(28 - t_min) as usize] > pv[(19 - t_min) as usize]);
    }

    #[test]
    fn predict_ridge_target_curve_exact_matches_predict_ridge_sparse_bit_for_bit() {
        let boards = vec!["pm18".to_owned()];
        let turns = vec!["play-then-move".to_owned(), "move-first".to_owned()];
        let hazards = vec!["all-three".to_owned()];
        let voids = vec!["auto-replace".to_owned()];
        let hmoves = vec!["ricochet".to_owned()];
        let lucks = vec!["draw3-keep3".to_owned()];
        let sks = vec!["know-how|self-or-perim|".to_owned()];
        let cmds = vec!["hijack3".to_owned()];
        let decks = vec!["no-reshuffle-sd".to_owned()];
        let move_steps = vec!["6".to_owned()];
        let power_uses = vec!["optional".to_owned()];
        let fresh_hexes = vec!["once-per-turn".to_owned()];
        let goal_swaps = vec!["draw2-pick1".to_owned()];
        let slots = vec!["know-how".to_owned()];
        let market_modes = vec!["open-3".to_owned()];
        let chapters_modes = vec!["midlife-50".to_owned(), "three-act-33-66".to_owned()];
        let side_hustle_modes = vec!["luck-only".to_owned()];
        let mid_stride_plays = vec!["on".to_owned()];
        let spec = build_feature_plan_spec(
            &FeaturePlanDomains {
                boards: &boards,
                turns: &turns,
                hazards: &hazards,
                voids: &voids,
                hmoves: &hmoves,
                lucks: &lucks,
                sks: &sks,
                cmds: &cmds,
                decks: &decks,
                move_steps: &move_steps,
                power_uses: &power_uses,
                fresh_hexes: &fresh_hexes,
                goal_swaps: &goal_swaps,
                slots: &slots,
                market_modes: &market_modes,
                chapters_modes: &chapters_modes,
                side_hustle_modes: &side_hustle_modes,
                mid_stride_plays: &mid_stride_plays,
                ..FeaturePlanDomains::default()
            },
            TargetRangeConfig {
                min: 10,
                max: 45,
                coarse_step: 1,
            },
        );
        let dim = spec.dim;
        let mut rng = Mulberry32::new(0x1234_5678);
        let beta: Vec<f64> = (0..dim).map(|_| rng.next_f64() * 2.0 - 1.0).collect();
        // Build a valid SPD covariance matrix `A * A^T + 0.1 I`
        let mut a = vec![0.0f64; dim * 6];
        for v in &mut a {
            *v = rng.next_f64() - 0.5;
        }
        let mut cov_beta = vec![0.0f64; dim * dim];
        for i in 0..dim {
            for j in 0..dim {
                let mut s = if i == j { 0.15 } else { 0.0 };
                for k in 0..6 {
                    s += a[i * 6 + k] * a[j * 6 + k];
                }
                cov_beta[i * dim + j] = s;
            }
        }
        let fit = RidgeFit {
            beta,
            cov_beta,
            dim,
            n_obs: 500,
            tau2: 1.25,
        };
        let ax = RulesetAxes {
            board: "pm18".to_owned(),
            turn_order: "play-then-move".to_owned(),
            hazards: "all-three".to_owned(),
            void_rule: "auto-replace".to_owned(),
            hazard_move: "ricochet".to_owned(),
            luck: "draw3-keep3".to_owned(),
            sanctuary_slot: "know-how".to_owned(),
            sanctuary_mode: "self-or-perim".to_owned(),
            command: "hijack3".to_owned(),
            deck_exhaustion: "no-reshuffle-sd".to_owned(),
            move_steps: "5".to_owned(),
            power_use: "optional".to_owned(),
            fresh_hex: "once-per-turn".to_owned(),
            goal_swap: "draw2-pick1".to_owned(),
            ..RulesetAxes::default()
        };
        let base = precompute_rule_base(&spec, &ax);
        let basis = TargetCurveBasis::new(&spec, 10, 45);
        let mut fast_m = Vec::new();
        let mut fast_v = Vec::new();
        for (pi, &p) in PLAYERS.iter().enumerate() {
            predict_ridge_target_curve_exact(
                &fit,
                &base,
                &spec,
                pi,
                &basis,
                -100.0,
                100.0,
                &mut fast_m,
                &mut fast_v,
            );
            for (ti, t) in (10i16..=45i16).enumerate() {
                let row = eval_feature_sparse_from_base(&spec, &base, p, t);
                let (ref_m, ref_v) = predict_ridge_sparse(&fit, &row);
                assert!(
                    (fast_m[ti] - ref_m.clamp(-100.0, 100.0)).abs() < 1e-11,
                    "mean mismatch p={p} t={t}: {} vs {}",
                    fast_m[ti],
                    ref_m
                );
                assert!(
                    (fast_v[ti] - ref_v.max(1e-8)).abs() < 1e-11,
                    "var mismatch p={p} t={t}: {} vs {}",
                    fast_v[ti],
                    ref_v
                );
            }
        }
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(32))]

        #[test]
        fn weighted_ridge_is_invariant_to_observation_order(
            seed in proptest::prelude::any::<u64>(),
            perm_seed in proptest::prelude::any::<u64>(),
        ) {
            let dim = 5usize;
            let n = 20usize;
            let mut rng = Mulberry32::new(seed as u32 ^ ((seed >> 32) as u32) ^ 0x517c_c1b7);
            let mut rows = Vec::with_capacity(n);
            let mut ys = Vec::with_capacity(n);
            let mut ses = Vec::with_capacity(n);
            for _ in 0..n {
                let mut idx = vec![0u16];
                let mut val = vec![1.0f64];
                for col in 1..dim {
                    if rng.next_f64() < 0.55 {
                        idx.push(col as u16);
                        val.push(rng.next_f64() * 2.0 - 1.0);
                    }
                }
                let y = 10.0 + val.iter().sum::<f64>() * 1.5 + (rng.next_f64() - 0.5);
                let se = 0.15 + rng.next_f64() * 0.6;
                rows.push(SparseRow { idx, val });
                ys.push(y);
                ses.push(se);
            }

            let mut order: Vec<usize> = (0..n).collect();
            let mut prng = Mulberry32::new(perm_seed as u32 ^ ((perm_seed >> 32) as u32) ^ 0x9e37);
            for i in (1..n).rev() {
                let j = ((prng.next_f64() * ((i + 1) as f64)) as usize).min(i);
                order.swap(i, j);
            }
            let p_rows: Vec<SparseRow> = order.iter().map(|&i| rows[i].clone()).collect();
            let p_ys: Vec<f64> = order.iter().map(|&i| ys[i]).collect();
            let p_ses: Vec<f64> = order.iter().map(|&i| ses[i]).collect();

            let row_refs: Vec<&SparseRow> = rows.iter().collect();
            let p_row_refs: Vec<&SparseRow> = p_rows.iter().collect();
            let csr1 = pack_csr_matrix(&row_refs, dim);
            let csr2 = pack_csr_matrix(&p_row_refs, dim);
            let f1 = fit_weighted_ridge_sparse(&csr1, &ys, &ses, 1.0, dim);
            let f2 = fit_weighted_ridge_sparse(&csr2, &p_ys, &p_ses, 1.0, dim);

            proptest::prop_assert!((f1.tau2 - f2.tau2).abs() < 1e-8);
            for c in 0..dim {
                proptest::prop_assert!((f1.beta[c] - f2.beta[c]).abs() < 1e-8);
            }
        }

        #[test]
        fn gp_1d_conditioning_monotonically_reduces_variance_and_handles_duplicates(
            obs_t1 in 10i16..=30i16,
            obs_t2 in 10i16..=30i16,
            obs_y1 in 15.0f64..80.0f64,
            obs_y2 in 15.0f64..80.0f64,
            se1 in 0.2f64..6.0f64,
            se2 in 0.2f64..6.0f64,
        ) {
            let t_min = 10i16;
            let t_max = 30i16;
            let n_t = (t_max - t_min + 1) as usize;
            let prior_m = vec![42.0f64; n_t];
            let prior_v = vec![16.0f64; n_t];
            let obs = vec![(obs_t1, obs_y1, se1), (obs_t2, obs_y2, se2)];
            let (post_m, post_v) = condition_target_curve_1d(
                t_min,
                &prior_m,
                &prior_v,
                4.0,
                &obs,
            );
            for i in 0..n_t {
                proptest::prop_assert!(post_m[i].is_finite());
                proptest::prop_assert!(post_v[i].is_finite() && post_v[i] > 0.0);
                proptest::prop_assert!(
                    post_v[i] <= prior_v[i] + 1e-9,
                    "posterior variance {} exceeded prior variance {}",
                    post_v[i],
                    prior_v[i]
                );
            }
        }

        #[test]
        fn try_cholesky_invert_never_panics_or_emits_nan_on_ill_conditioned_inputs(
            vals in proptest::collection::vec(-5.0f64..5.0f64, 16..=16),
            inject_nan in proptest::prelude::any::<bool>(),
        ) {
            let n = 4usize;
            // Construct arbitrary (possibly indefinite or singular) symmetric matrix
            let mut m = vec![0.0f64; n * n];
            for i in 0..n {
                for j in 0..n {
                    m[i * n + j] = f64::midpoint(vals[i * n + j], vals[j * n + i]);
                }
            }
            if inject_nan {
                m[0] = f64::NAN;
            }
            let inv = cholesky_invert(&m, n);
            proptest::prop_assert_eq!(inv.len(), n * n);
            for &x in &inv {
                proptest::prop_assert!(x.is_finite(), "cholesky_invert emitted non-finite {x}");
            }
        }

        #[test]
        fn solve_monotonic_targets_always_produces_global_monotonic_schedule_in_range(
            utils in proptest::collection::vec(-50.0f64..100.0f64, 50..=50),
        ) {
            let curves: [Vec<(i16, f64)>; 5] = std::array::from_fn(|pi| {
                (0..10usize)
                    .map(|ti| (12 + ti as i16, utils[pi * 10 + ti]))
                    .collect()
            });
            let sched = solve_monotonic_targets(&curves);
            for &p in &PRIMARY_PLAYERS {
                proptest::prop_assert!(sched[p] >= 12 && sched[p] <= 21);
            }
            let non_inc = (0..3).all(|i| sched[PRIMARY_PLAYERS[i]] >= sched[PRIMARY_PLAYERS[i + 1]]);
            let non_dec = (0..3).all(|i| sched[PRIMARY_PLAYERS[i]] <= sched[PRIMARY_PLAYERS[i + 1]]);
            proptest::prop_assert!(
                non_inc || non_dec,
                "schedule {sched:?} violated global monotonicity"
            );
        }
    }

    #[test]
    fn pooled_design_matrix_fit_matches_direct_fit_bit_for_bit() {
        let spec = FeaturePlanSpec {
            version: 2,
            dim: 9,
            main_end: 9,
            boards: vec!["pm9".to_owned()],
            turns: vec!["move-first".to_owned()],
            hazards: vec![],
            voids: vec![],
            hmoves: vec![],
            lucks: vec![],
            sks: vec![],
            cmds: vec![],
            decks: vec![],
            ladders: vec![],
            move_steps: vec![],
            power_uses: vec![],
            fresh_hexes: vec![],
            goal_swaps: vec![],
            market_modes: vec![],
            chapters_modes: vec![],
            side_hustle_modes: vec![],
            greed_reinventions: vec![],
            last_lap_finales: vec![],
            mid_stride_plays: vec![],
            creativity_modes: vec![],
            faith_modes: vec![],
            two_player_modes: vec![],
            use_cont_target: true,
            cont_target_center: 18.6,
            cont_target_scale: 5.0,
            target_min: 10,
            target_max: 30,
            target_rbf_knots: vec![10.0, 15.0, 20.0, 25.0, 30.0],
            target_rbf_length_scale: 4.5,
            target_rbf_in_z_space: false,
            interactions: vec![],
            target_slope_interactions: vec![],
        };
        let base_ax = RulesetAxes {
            board: "open".to_owned(),
            turn_order: "choice".to_owned(),
            hazards: "physical-only".to_owned(),
            void_rule: "optional-swap".to_owned(),
            hazard_move: "stop".to_owned(),
            luck: "draw3-keep3".to_owned(),
            sanctuary_slot: "know-how".to_owned(),
            sanctuary_mode: "perim-only".to_owned(),
            command: "hijack3".to_owned(),
            rules_weight: 8,
            know_how_override: String::new(),
            target_offset: 0,
            deck_exhaustion: String::new(),
            ..Default::default()
        };
        let mut design_rows = Vec::new();
        let mut ys = Vec::new();
        let mut ses = Vec::new();
        let mut r_idx = Vec::new();
        for &p in &PLAYERS {
            for &t in &[12i16, 16, 20, 24, 28] {
                let mut ax = base_ax.clone();
                if (t + p as i16) % 3 == 0 {
                    ax.board = "pm9".to_owned();
                }
                let sp = eval_feature_sparse_for_cell(&spec, &ax, p, t);
                let idx = design_rows.len();
                design_rows.push((format!("cfg-{}", ax.board), sp, p));
                r_idx.push(idx);
                ys.push(84.0 + (idx as f64) * 0.25 - (p as f64) * 0.4);
                ses.push(0.35 + ((idx % 3) as f64) * 0.12);
            }
        }
        let obs: Vec<PooledObs<'_>> = design_rows
            .iter()
            .enumerate()
            .map(|(i, (rk, sp, p))| PooledObs {
                config_key: rk.as_str(),
                base_row: sp,
                players: *p,
                target: 12 + ((i % 5) as i16) * 4,
                y: ys[i],
                se: ses[i],
            })
            .collect();
        let direct = fit_hierarchical_ridge_and_project(&obs, &spec, 6.0, 80.0);
        let design = build_pooled_design_matrix(&design_rows, &spec);
        let shared =
            fit_hierarchical_ridge_from_design(&design, &r_idx, &ys, &ses, &spec, 6.0, 80.0);
        for pi in 0..5 {
            assert_eq!(direct.per_p_fits[pi].dim, shared.per_p_fits[pi].dim);
            for (a, b) in direct.per_p_fits[pi]
                .beta
                .iter()
                .zip(shared.per_p_fits[pi].beta.iter())
            {
                assert!(
                    (a - b).abs() < 1e-11,
                    "beta mismatch at p_idx={pi}: direct={a} shared={b}"
                );
            }
            for (a, b) in direct.per_p_fits[pi]
                .cov_beta
                .iter()
                .zip(shared.per_p_fits[pi].cov_beta.iter())
            {
                assert!(
                    (a - b).abs() < 1e-11,
                    "cov_beta mismatch at p_idx={pi}: direct={a} shared={b}"
                );
            }
        }
    }

    #[test]
    fn cartesian_space_enforces_wave_b_coherence_and_25_seg_key_roundtrip() {
        let sweep_cfg = SweepConfig {
            schema_version: 2,
            updated_at: "2026-12-27T00:00:00Z".to_owned(),
            updated_by: Some("test".to_owned()),
            axes: SweepAxesConfig {
                board: vec!["open".to_owned(), "pm9".to_owned()],
                turn_order: vec!["choice".to_owned()],
                hazards: vec!["physical-only".to_owned()],
                void_rule: vec!["optional-swap".to_owned()],
                hazard_move: vec!["stop".to_owned(), "ricochet".to_owned()],
                luck: vec!["draw2-keep3".to_owned(), "sanctuary".to_owned()],
                sanctuary_slot: vec!["know-how".to_owned(), "luck".to_owned()],
                sanctuary_mode: vec!["self-or-perim".to_owned()],
                know_how_override: vec!["remove-only".to_owned()],
                command: vec!["hijack3".to_owned()],
                deck_exhaustion: vec!["reshuffle".to_owned()],
                goal_swap: vec!["draw2-pick1".to_owned(), "crossroads3".to_owned()],
                market_mode: vec!["blind-deck".to_owned(), "open-3".to_owned()],
                chapters_mode: vec!["off".to_owned(), "three-act-33-66".to_owned()],
                side_hustle_mode: vec!["off".to_owned(), "luck-only".to_owned()],
                greed_reinvention: vec!["off".to_owned(), "on".to_owned()],
                last_lap_finale: vec!["off".to_owned(), "on".to_owned()],
                mid_stride_play: vec!["off".to_owned(), "on".to_owned()],
                creativity_mode: vec!["board-only".to_owned(), "board-or-market".to_owned()],
                faith_mode: vec!["own-goal-only".to_owned(), "table-goal-fallback".to_owned()],
                two_player_mode: vec!["standard".to_owned(), "twin-explorers-sum".to_owned()],
                ..Default::default()
            },
            target_ladders: Vec::new(),
            target_range: TargetRangeConfig::default(),
            constraints: SweepConstraints {
                require_coherent: true,
            },
            sampler: SweepSamplerConfig {
                max_cell_n: 60,
                frontier_alpha: 0.45,
                open_weight: 0.80,
                batch_games: 1000,
            },
        };
        let space = CartesianSpace::from_sweep_config(sweep_cfg).expect("wave-b space");
        assert!(space.feature_plan.dim <= 300);
        assert_eq!(space.feature_plan.axis_domains_map().len(), 20);
        // Hazard/Market combos: blind-deck x {draw2-pick1, crossroads3} x {board-only} = 2
        //                     + open-3 x {draw2-pick1} x {board-only, board-or-market} = 2 -> total 4
        assert_eq!(space.hazard_void_pairs.len(), 4);
        // Luck/Sanctuary combos: (draw2-keep3, know-how) + (sanctuary, luck) = 2 (no dual sanctuary!)
        assert_eq!(space.sk_combos.len(), 2);

        let all = space.enumerate_all();
        assert_eq!(all.len(), space.total_configs);
        for cfg in all.iter().take(64) {
            assert_eq!(cfg.key.split('|').count(), 25, "expected 25-segment key: {}", cfg.key);
            let parsed = space
                .parse_active_key(&cfg.key)
                .expect("roundtrip parse_active_key");
            assert_eq!(parsed.key, cfg.key);
            assert!(
                !(cfg.axes.market_mode != "blind-deck" && cfg.axes.goal_swap == "crossroads3"),
                "illegal OpenMarket+Crossroads3 leaked"
            );
            assert!(
                !(cfg.axes.market_mode == "blind-deck"
                    && cfg.axes.creativity_mode == "board-or-market"),
                "illegal BlindDeck+BoardOrMarket leaked"
            );
            assert_eq!(
                cfg.axes.luck == "sanctuary",
                cfg.axes.sanctuary_slot == "luck",
                "mismatched luck/sanctuary_slot leaked"
            );
        }

        let focus = &all[0];
        let nbrs = space.one_edit_neighbors(focus);
        assert!(!nbrs.is_empty());
        let sweep_val = serde_json::to_value(&space.sweep_cfg).expect("sweep json");
        let api_nbrs = enumerate_active_one_edit_keys(&focus.key, Some(&sweep_val));
        assert!(api_nbrs.len() >= 10, "expected >= 10 1-edit neighbors, got {}", api_nbrs.len());
        for k in &api_nbrs {
            let ax = parse_config_key_axes(k).expect("parse neighbor key");
            assert!(
                lablife_audience::try_build_ruleset_from_axes(&ax).is_ok(),
                "enumerate_active_one_edit_keys emitted incoherent key: {k}"
            );
        }

        // Strict config-key parser rejects bogus values & incoherent combos without silent coercion
        let mut bad_segs: Vec<&str> = focus.key.split('|').collect();
        bad_segs[15] = "blind-deck";
        bad_segs[21] = "board-or-market";
        let bad_key = bad_segs.join("|");
        assert!(parse_config_key_axes_strict(&bad_key).is_err());

        // CartesianSpace allows sanctuary_mode: ["none"] when sanctuary_slot includes "none"
        let mut none_only_cfg = space.sweep_cfg.clone();
        none_only_cfg.axes.sanctuary_slot = vec!["none".to_owned()];
        none_only_cfg.axes.sanctuary_mode = vec!["none".to_owned()];
        none_only_cfg.axes.luck = vec!["draw2-keep3".to_owned()];
        let none_space = CartesianSpace::from_sweep_config(none_only_cfg)
            .expect("sanctuary_slot=none + sanctuary_mode=none valid");
        assert_eq!(none_space.sk_combos.len(), 1);
        assert_eq!(none_space.sk_combos[0].mode, "none");

        // OnDemandSurrogateEngine rejects dimension-mismatched Ridge models loudly
        let bad_model = lablife_lab::store::LoadedSurrogateModel {
            players: 4,
            metric: "turns".to_owned(),
            grand_mean: 40.0,
            fit: lablife_lab::surrogate::RidgeFit {
                beta: vec![0.0; 2],
                cov_beta: vec![0.0; 4],
                dim: 2,
                n_obs: 10,
                tau2: 0.1,
            },
        };
        assert!(
            lablife_lab::OnDemandSurrogateEngine::try_from_parts(
                space.feature_plan.clone(),
                vec![bad_model],
            )
            .is_err()
        );

        // SweepSamplerConfig validation rejects zero batch_games, zero max_cell_n, or non-finite weights
        for mutate in [
            Box::new(|c: &mut SweepConfig| c.sampler.batch_games = 0) as Box<dyn Fn(&mut SweepConfig)>,
            Box::new(|c: &mut SweepConfig| c.sampler.max_cell_n = 0),
            Box::new(|c: &mut SweepConfig| c.sampler.frontier_alpha = f64::NAN),
            Box::new(|c: &mut SweepConfig| c.sampler.open_weight = f64::INFINITY),
            Box::new(|c: &mut SweepConfig| c.sampler.open_weight = -0.1),
        ] {
            let mut bad_cfg = space.sweep_cfg.clone();
            mutate(&mut bad_cfg);
            assert!(
                CartesianSpace::from_sweep_config(bad_cfg).is_err(),
                "invalid sampler config must be rejected"
            );
        }
    }

    #[test]
    fn sparse_ridge_and_hierarchical_ridge_are_invariant_to_unsorted_sparse_rows() {
        let fp = build_feature_plan_spec(
            &FeaturePlanDomains {
                boards: &["pm9".to_owned()],
                turns: &["move-first".to_owned()],
                hmoves: &["stop".to_owned()],
                decks: &["no-reshuffle-sd".to_owned()],
                ..Default::default()
            },
            TargetRangeConfig { min: 18, max: 18, coarse_step: 1 },
        );
        let dim = fp.dim;
        assert!(dim >= 5);
        let sorted_rows = vec![
            SparseRow { idx: vec![0, 1, 3], val: vec![1.0, 0.8, -0.5] },
            SparseRow { idx: vec![0, 2, 4], val: vec![1.0, -0.6, 0.9] },
            SparseRow { idx: vec![0, 1, 2, 3], val: vec![1.0, 0.4, 0.7, 0.2] },
            SparseRow { idx: vec![0, 1, 4], val: vec![1.0, -0.3, 0.5] },
            SparseRow { idx: vec![0, 2, 3, 4], val: vec![1.0, 0.5, -0.8, 0.3] },
            SparseRow { idx: vec![0, 3, 4], val: vec![1.0, 0.9, -0.4] },
            SparseRow { idx: vec![0, 1, 2], val: vec![1.0, -0.7, 0.6] },
            SparseRow { idx: vec![0, 1, 3, 4], val: vec![1.0, 0.2, 0.4, -0.9] },
            SparseRow { idx: vec![0, 2, 3], val: vec![1.0, -0.5, 0.7] },
            SparseRow { idx: vec![0, 1, 2, 4], val: vec![1.0, 0.6, -0.2, 0.8] },
        ];
        // Reverse each row's column order so ia > ib for every pair!
        let unsorted_rows: Vec<SparseRow> = sorted_rows
            .iter()
            .map(|r| SparseRow {
                idx: r.idx.iter().rev().copied().collect(),
                val: r.val.iter().rev().copied().collect(),
            })
            .collect();
        let ys = [2.1, 1.4, 3.3, 0.9, 1.8, 2.5, 1.2, 0.7, 2.9, 3.1];
        let ses = [0.25; 10];

        let sorted_refs: Vec<&SparseRow> = sorted_rows.iter().collect();
        let unsorted_refs: Vec<&SparseRow> = unsorted_rows.iter().collect();
        let csr_sorted = pack_csr_matrix(&sorted_refs, dim);
        let csr_unsorted = pack_csr_matrix(&unsorted_refs, dim);

        let fit_s = fit_weighted_ridge_sparse(&csr_sorted, &ys, &ses, 1.0, dim);
        let fit_u = fit_weighted_ridge_sparse(&csr_unsorted, &ys, &ses, 1.0, dim);
        for (a, b) in fit_s.beta.iter().zip(fit_u.beta.iter()) {
            assert!((a - b).abs() < 1e-11, "ridge beta differed on unsorted row: {a} vs {b}");
        }
        for (a, b) in fit_s.cov_beta.iter().zip(fit_u.cov_beta.iter()) {
            assert!((a - b).abs() < 1e-11, "ridge cov differed on unsorted row: {a} vs {b}");
        }

        // Also test hierarchical ridge for 8 <= n < 12 (n = 10) across paired configs:
        // verifies both unsorted-row invariance AND non-zero cross-P residual covariance Sigma_tau!
        // 5 distinct configs each observed at 2P and 4P with strongly correlated positive/negative residuals (n = 10, in 8..12)
        let cfg_keys = ["c0", "c1", "c2", "c3", "c4"];
        let cfg_resids = [2.5, -2.4, 2.1, -2.2, 2.0];
        let mut obs_s = Vec::new();
        let mut obs_u = Vec::new();
        let mut design_s_rows = Vec::new();
        let mut design_u_rows = Vec::new();
        let mut hy = Vec::new();
        let mut hse = Vec::new();
        for (ci, (&ck, &res)) in cfg_keys.iter().zip(cfg_resids.iter()).enumerate() {
            for &p in &[2usize, 4usize] {
                let y = 10.0 + res;
                let se = 0.2;
                obs_s.push(PooledObs { config_key: ck, base_row: &sorted_rows[ci], players: p, target: 18, y, se });
                obs_u.push(PooledObs { config_key: ck, base_row: &unsorted_rows[ci], players: p, target: 18, y, se });
                design_s_rows.push((ck.to_owned(), sorted_rows[ci].clone(), p));
                design_u_rows.push((ck.to_owned(), unsorted_rows[ci].clone(), p));
                hy.push(y);
                hse.push(se);
            }
        }
        let res_s = fit_hierarchical_ridge_and_project(&obs_s, &fp, 2.0, 10.0);
        let res_u = fit_hierarchical_ridge_and_project(&obs_u, &fp, 2.0, 10.0);
        let idx_all: Vec<usize> = (0..10).collect();
        let dm_s = build_pooled_design_matrix(&design_s_rows, &fp);
        let dm_u = build_pooled_design_matrix(&design_u_rows, &fp);
        let dres_s = fit_hierarchical_ridge_from_design(&dm_s, &idx_all, &hy, &hse, &fp, 2.0, 10.0);
        let dres_u = fit_hierarchical_ridge_from_design(&dm_u, &idx_all, &hy, &hse, &fp, 2.0, 10.0);

        // Unsorted rows produce bit-identical projections and Sigma_tau
        for pi in 0..5 {
            for (a, b) in res_s.per_p_fits[pi].beta.iter().zip(res_u.per_p_fits[pi].beta.iter()) {
                assert!((a - b).abs() < 1e-10, "hierarchical beta mismatch p={pi}: {a} vs {b}");
            }
            for (a, b) in dres_s.per_p_fits[pi].beta.iter().zip(dres_u.per_p_fits[pi].beta.iter()) {
                assert!((a - b).abs() < 1e-10, "design beta mismatch p={pi}: {a} vs {b}");
            }
        }
        // For n=10 (8 <= n < 12), cross-player residual covariance Sigma_tau[0][2] (2P vs 4P) MUST be > 0!
        assert!(
            res_s.sigma_tau[0][2] > 0.05,
            "expected positive 2P-4P Sigma_tau at n=10 (non-zero loo_resids), got {}",
            res_s.sigma_tau[0][2]
        );
        assert!(
            (res_s.sigma_tau[0][2] - dres_s.sigma_tau[0][2]).abs() < 1e-10,
            "direct vs design Sigma_tau diverged: {} vs {}",
            res_s.sigma_tau[0][2],
            dres_s.sigma_tau[0][2]
        );
    }
