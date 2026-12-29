use super::types::{
    INIT_SKILL_STEP_N, POL0_PROXY_TARGET_N, SYM_SCOUT_GATE_THRESHOLD, SYM_SCOUT_N, SnapshotPlan,
    WeightedCellCandidate, cap_for_players,
};
use crate::bayes_worker::{BayesTaskInput, CellOutput, PendingBayesBatch, block_size_for_players};
use crate::explorer_publish::{
    PriorityRequest, cell_match_counts, is_priority_request_fulfilled, is_valid_priority_request,
    priority_target_games,
};
use lablife_core::fnv1a_32;
use lablife_lab::surrogate::{
    BoardId, CartesianSpace, GridConfig, Mulberry32, PRIMARY_PLAYERS, SweepConfig,
    eval_feature_sparse_for_cell, eval_feature_sparse_from_base, precompute_rule_base,
    quad_form_sparse, resolve_auto_targets, rule_only_key, semantic_cell_key,
    sherman_morrison_update,
};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) struct BuiltBatch {
    pub(super) tasks: Vec<BayesTaskInput>,
    pub(super) sem_keys: HashSet<String>,
    pub(super) summary: String,
}

pub(super) struct InFlightBatch {
    pub(super) batch_id: u64,
    pub(super) summary: String,
    pub(super) sem_keys: HashSet<String>,
    pub(super) pending: PendingBayesBatch,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_batch_from_plan(
    batch_num: u64,
    plan: &SnapshotPlan,
    sweep_cfg: &SweepConfig,
    space: &CartesianSpace,
    board_weights: &HashMap<BoardId, f64>,
    measured: &BTreeMap<String, CellOutput>,
    in_flight_sem_keys: &HashSet<String>,
    pending_scout_refresh: &HashSet<String>,
    newly_measured_rule_keys: &HashSet<String>,
    priority_requests: &[PriorityRequest],
) -> BuiltBatch {
    let mut rng =
        Mulberry32::new(0x51a7_beefu32 ^ ((batch_num as u32).wrapping_mul(1_597_334_677)));
    let max_cell_n = sweep_cfg.sampler.max_cell_n;
    let target_batch_games = sweep_cfg.sampler.batch_games;
    let alpha = sweep_cfg.sampler.frontier_alpha.clamp(0.0, 1.0);
    let mut tasks: Vec<BayesTaskInput> = Vec::new();
    let mut seen_sem: HashSet<String> = HashSet::new();
    let mut planned_eff_games = 0usize;
    let mut priority_count = 0usize;
    let mut picked_by_board: HashMap<BoardId, usize> =
        BoardId::ALL.into_iter().map(|b| (b, 0)).collect();
    let mut cov_eff = plan.d_opt_cov.clone();
    let d_opt_dim = plan.d_opt_dim;

    // 0. Drain any on-demand "Test on GPU" priority requests from LLLab (`priority-requests.json`)
    for req in priority_requests.iter().take(24) {
        if !is_valid_priority_request(req)
            || is_priority_request_fulfilled(req, measured, max_cell_n)
        {
            continue;
        }
        let p = req.players;
        let target = req.target.clamp(3, 50);
        let sk = semantic_cell_key(&req.axes, p, target);
        if in_flight_sem_keys.contains(&sk) || !seen_sem.insert(sk.clone()) {
            continue;
        }
        let req_n = priority_target_games(p, req.min_games, max_cell_n);
        let existing = measured.get(&sk);
        let (cur_sym, cur_ec, cur_cp) = existing.map_or((0, 0, 0), cell_match_counts);
        let cur_pol0 = existing.map_or(0, |e| e.uncertainty.pol0_games);
        let next_sym = cur_sym.max(req_n);
        let next_ec = cur_ec.max(req_n);
        let next_cp = cur_cp.max(req_n);
        let next_pol0 = cur_pol0;
        let add_sym = next_sym.saturating_sub(cur_sym);
        let add_ec = next_ec.saturating_sub(cur_ec);
        let add_cp = if p == 2 {
            next_cp.saturating_sub(cur_cp)
        } else {
            0
        };
        let add_pol0 = next_pol0.saturating_sub(cur_pol0);
        let eff_g = add_sym + add_ec + add_cp + add_pol0.div_ceil(24);
        let bd = BoardId::from_str_opt(&req.axes.board).unwrap_or(BoardId::Open);
        tasks.push(BayesTaskInput {
            id: existing.map_or_else(
                || {
                    format!(
                        "mp-prio-{}-{p}p-t{target}-{}",
                        req.axes.board,
                        fnv1a_32(&sk)
                    )
                },
                |e| e.row.id.clone(),
            ),
            label: existing.map_or_else(
                || format!("{} · {p}P @ {target} pts (GPU Verify)", req.axes.board),
                |e| e.row.label.clone(),
            ),
            axes: req.axes.clone(),
            players: p,
            target,
            add_games: 0,
            target_n: None,
            target_n_sym: Some(next_sym),
            target_n_ec: Some(next_ec),
            target_n_cp: Some(next_cp),
            target_n_pol0: Some(next_pol0),
        });
        if d_opt_dim > 0 && cov_eff.len() == d_opt_dim * d_opt_dim {
            let row_t = eval_feature_sparse_for_cell(&plan.feature_plan, &req.axes, p, target);
            sherman_morrison_update(&mut cov_eff, &row_t, d_opt_dim, 0.35);
        }
        *picked_by_board.entry(bd).or_insert(0) += eff_g;
        planned_eff_games += eff_g;
        priority_count += 1;
    }

    let mut try_add = |c: &GridConfig,
                       p: usize,
                       target: i16,
                       p_ok: f64,
                       is_frontier: bool,
                       cov_mut: &mut [f64]|
     -> usize {
        let sk = semantic_cell_key(&c.axes, p, target);
        if in_flight_sem_keys.contains(&sk) || !seen_sem.insert(sk.clone()) {
            return 0;
        }
        let bsz = block_size_for_players(p);
        let cap_p = cap_for_players(max_cell_n, p);
        let existing = measured.get(&sk);
        let (cur_sym, cur_ec, cur_cp) = existing.map_or((0, 0, 0), cell_match_counts);
        let cur_pol0 = existing.map_or(0, |e| e.uncertainty.pol0_games);

        let (next_sym, next_ec, next_cp, next_pol0) = if cur_sym == 0 {
            // Phase 1: Sym-first micro-scout (3 exact 32-sim Sym games across 2P..=6P; zero pol0 waste)
            (SYM_SCOUT_N.min(cap_p), 0, 0, POL0_PROXY_TARGET_N)
        } else if cur_ec == 0 {
            // Phase 2 gate: never graduate a freshly scouted cell before the surrogate has scored it,
            // and never waste Ec/Cp/Mix skill games on a player count already failing Sym hard gates!
            if pending_scout_refresh.contains(&sk) || p_ok < SYM_SCOUT_GATE_THRESHOLD {
                return 0;
            }
            let init_n = INIT_SKILL_STEP_N[p].min(cap_p);
            let _ = is_frontier;
            (cur_sym.max(init_n), init_n, init_n, cur_pol0)
        } else {
            // Phase 3: Grow Ec/Mix toward cap_p while Neyman-tapering Sym & 2P Cp above 48
            let step = if cur_ec < 24 {
                12
            } else if cur_ec < 60 {
                24
            } else {
                30
            };
            let next_ec = cap_p.min((cur_ec + step).div_ceil(bsz) * bsz);
            if next_ec <= cur_ec {
                return 0;
            }
            let taper = if next_ec <= 48 {
                next_ec
            } else {
                (48 + (next_ec - 48) / 3).div_ceil(bsz) * bsz
            };
            let next_sym = cur_sym.max(taper.min(cap_p));
            let next_cp = if p == 2 {
                cur_cp.max(taper.min(cap_p))
            } else {
                next_ec
            };
            (next_sym, next_ec, next_cp, cur_pol0)
        };

        let add_sym = next_sym.saturating_sub(cur_sym);
        let add_ec = next_ec.saturating_sub(cur_ec);
        let add_cp = if p == 2 {
            next_cp.saturating_sub(cur_cp)
        } else {
            0
        };
        let add_pol0 = next_pol0.saturating_sub(cur_pol0);
        if add_sym == 0 && add_ec == 0 && add_cp == 0 && add_pol0 == 0 {
            return 0;
        }

        // Leaf-weighted effective game cost (`pol0` is ~280x cheaper -> count ~1/24th of a game!)
        let eff_g = add_sym + add_ec + add_cp + add_pol0.div_ceil(24);
        tasks.push(BayesTaskInput {
            id: existing.map_or_else(|| c.id.clone(), |e| e.row.id.clone()),
            label: existing.map_or_else(|| c.label.clone(), |e| e.row.label.clone()),
            axes: c.axes.clone(),
            players: p,
            target,
            add_games: 0,
            target_n: None,
            target_n_sym: Some(next_sym),
            target_n_ec: Some(next_ec),
            target_n_cp: Some(next_cp),
            target_n_pol0: Some(next_pol0),
        });
        if d_opt_dim > 0 && cov_mut.len() == d_opt_dim * d_opt_dim {
            let row_t = eval_feature_sparse_for_cell(&plan.feature_plan, &c.axes, p, target);
            sherman_morrison_update(cov_mut, &row_t, d_opt_dim, 0.35);
        }
        *picked_by_board.entry(c.board).or_insert(0) += eff_g;
        eff_g
    };

    #[allow(clippy::if_not_else)]
    if !plan.is_lazy_mode {
        let mut all_keyed: Vec<(&WeightedCellCandidate, f64)> = Vec::new();
        for &bd in &space.boards {
            let list = &plan.all_exact_by_board[&bd];
            let sum_f: f64 = list.iter().map(|x| x.w_front).sum();
            let sum_e: f64 = list.iter().map(|x| x.w_equal).sum();
            let bw = board_weights.get(&bd).copied().unwrap_or(0.25);
            for cand in list {
                let w = bw
                    * (alpha
                        * if sum_f > 0.0 {
                            cand.w_front / sum_f
                        } else {
                            0.0
                        }
                        + (1.0 - alpha)
                            * if sum_e > 0.0 {
                                cand.w_equal / sum_e
                            } else {
                                0.0
                            });
                if w <= 0.0 {
                    continue;
                }
                let u = rng.next_f64().max(1e-12);
                all_keyed.push((cand, u.ln() / w.max(1e-12)));
            }
        }
        all_keyed.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (cand, _) in all_keyed {
            if planned_eff_games >= target_batch_games {
                break;
            }
            let is_front = cand.w_front > 0.0;
            planned_eff_games += try_add(
                &cand.cfg,
                cand.p,
                cand.target,
                cand.p_ok,
                is_front,
                &mut cov_eff,
            );
        }
    } else {
        // Phase-1 unmeasured scouts run ONLY 3 Sym games (1 match, not 3!), so 2P is actually the
        // CHEAPEST player count to scout (~0.85x leaves vs 4P). Sample `cand_p` uniformly and divide
        // by Phase-1 Sym cost ONCE so `2P` is never mathematically locked out of the 64-way tournament!
        let sym_cost: [f64; 7] = [0.0, 0.0, 0.85, 0.95, 1.00, 1.10, 1.25];
        let sample_p = |r: &mut Mulberry32| -> usize {
            PRIMARY_PLAYERS[(r.next_f64() * 4.0).floor().clamp(0.0, 3.0) as usize]
        };

        for &bd in &space.boards {
            let bw = board_weights.get(&bd).copied().unwrap_or(0.25);
            let board_budget = ((target_batch_games as f64 * bw).round() as usize).max(48);
            let front_budget = ((board_budget as f64) * alpha).round() as usize;
            let mut front_added = 0usize;

            let mut f_keyed: Vec<(&WeightedCellCandidate, f64)> = plan.frontier_by_board[&bd]
                .iter()
                .map(|c| (c, rng.next_f64().max(1e-12).ln() / c.w_front.max(1e-12)))
                .collect();
            f_keyed.sort_by(|a, b| b.1.total_cmp(&a.1));
            for (c, _) in f_keyed {
                if front_added >= front_budget {
                    break;
                }
                let g = try_add(&c.cfg, c.p, c.target, c.p_ok, true, &mut cov_eff);
                front_added += g;
                planned_eff_games += g;
            }

            let eq_budget = board_budget.saturating_sub(front_added);
            let mut eq_added = 0usize;
            let mut m_keyed: Vec<(&WeightedCellCandidate, f64)> = plan.measured_equal_by_board[&bd]
                .iter()
                .map(|c| (c, rng.next_f64().max(1e-12).ln() / c.w_equal.max(1e-12)))
                .collect();
            m_keyed.sort_by(|a, b| b.1.total_cmp(&a.1));
            let mut m_idx = 0usize;
            let w_m: f64 = plan.measured_equal_by_board[&bd]
                .iter()
                .map(|c| c.w_equal)
                .sum();
            let w_u = 4.0 * (plan.u_eff_by_board[&bd] as f64) * plan.avg_unmeas_equal_w[&bd];
            let p_unmeas = if w_u + w_m > 0.0 {
                w_u / (w_u + w_m)
            } else {
                1.0
            };
            let mut excl = plan.measured_keys_by_board[&bd].clone();
            let mut guard = 0usize;
            while eq_added < eq_budget && guard < 400 {
                guard += 1;
                let pick_u = plan.unmeas_board_count[&bd] > 0
                    && (m_idx >= m_keyed.len() || rng.next_f64() < p_unmeas);
                if pick_u {
                    // Intra-batch Sherman-Morrison D-Optimal 64-candidate leverage tournament!
                    let mut best_cand: Option<(GridConfig, usize, i16, f64)> = None;
                    let mut tourney_seen: HashSet<String> = HashSet::with_capacity(64);
                    for _ in 0..64 {
                        let Some(cand_cfg) = space.sample_unmeasured(bd, &excl, &mut rng) else {
                            break;
                        };
                        if newly_measured_rule_keys.contains(&rule_only_key(&cand_cfg.axes))
                            || !tourney_seen.insert(cand_cfg.key.clone())
                        {
                            continue;
                        }
                        let cand_p = sample_p(&mut rng);
                        // Scout each unmeasured config at its OWN rule-aware turns~=46 target (from
                        // the fitted turns surrogate, falling back to rule-aware auto-targets on cold
                        // start) so D-optimal scouting exercises non-zero `z_p` & `Rule x z_p` slopes
                        // and avoids pruning slow/fast rules at an inappropriate canonical target.
                        let cand_t = if plan.turns_n_obs >= 12
                            && plan.turns_beta_by_p[cand_p - 2].len() == plan.feature_plan.dim
                        {
                            let base = precompute_rule_base(&plan.feature_plan, &cand_cfg.axes);
                            let beta = &plan.turns_beta_by_p[cand_p - 2];
                            let mut best_t = space.target_range.min;
                            let mut best_err = f64::INFINITY;
                            for t in space.target_range.min..=space.target_range.max {
                                let r_t = eval_feature_sparse_from_base(
                                    &plan.feature_plan,
                                    &base,
                                    cand_p,
                                    t,
                                );
                                let mut pred_turns = 0.0_f64;
                                for (&idx, &val) in r_t.idx.iter().zip(r_t.val.iter()) {
                                    pred_turns += beta[usize::from(idx)] * val;
                                }
                                let err = (pred_turns - 46.0).abs();
                                if err < best_err {
                                    best_err = err;
                                    best_t = t;
                                }
                            }
                            best_t
                        } else {
                            resolve_auto_targets(
                                &cand_cfg.axes.turn_order,
                                &cand_cfg.axes.hazards,
                                4,
                            )[cand_p]
                                .clamp(space.target_range.min, space.target_range.max)
                        };
                        let lev = if d_opt_dim > 0 && cov_eff.len() == d_opt_dim * d_opt_dim {
                            let r = eval_feature_sparse_for_cell(
                                &plan.feature_plan,
                                &cand_cfg.axes,
                                cand_p,
                                cand_t,
                            );
                            quad_form_sparse(&cov_eff, &r, d_opt_dim)
                        } else {
                            1.0
                        };
                        // Gentle jitter keeps exploration stochastic while biasing strongly toward max leverage / Sym cost
                        let score = (lev / sym_cost[cand_p]) * (0.85 + 0.30 * rng.next_f64());
                        if best_cand.as_ref().is_none_or(|b| score > b.3) {
                            best_cand = Some((cand_cfg, cand_p, cand_t, score));
                        }
                    }
                    if let Some((c, p, t, _)) = best_cand {
                        excl.insert(c.key.clone());
                        let g = try_add(&c, p, t, 0.5, false, &mut cov_eff);
                        eq_added += g;
                        planned_eff_games += g;
                        continue;
                    }
                    if m_idx >= m_keyed.len() {
                        break;
                    }
                }
                if m_idx < m_keyed.len() {
                    let c = m_keyed[m_idx].0;
                    m_idx += 1;
                    let g = try_add(&c.cfg, c.p, c.target, c.p_ok, false, &mut cov_eff);
                    eq_added += g;
                    planned_eff_games += g;
                } else {
                    break;
                }
            }
        }
    }

    let prio_tag = if priority_count > 0 {
        format!(" +{priority_count} priority")
    } else {
        String::new()
    };
    let summary = format!(
        "Batch #{batch_num}: {} cells{prio_tag} ({planned_eff_games} eff-games: O:{} PM18:{} PM9:{})",
        tasks.len(),
        picked_by_board[&BoardId::Open],
        picked_by_board[&BoardId::Pm18],
        picked_by_board[&BoardId::Pm9]
    );
    BuiltBatch {
        tasks,
        sem_keys: seen_sem,
        summary,
    }
}
