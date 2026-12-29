use super::config::{AsyncLeafEvaluator, EvalOutput};
use super::session::{MctsNode, actor_val_sum, ego_team_val};
use super::tree::{DecisionTransTable, RootSlotPlan, descend_and_eval_batch_async};
use crate::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};
use lablife_core::next_rng;
use lablife_nn::{
    GumbelHalving, GumbelSigma, HalvingRounding, gumbel_completed_q_policy, gumbel_phase_visits,
    select_gumbel_root_index, select_weighted_index,
};

const GUMBEL_LEAF_CHUNK: usize = 16;

#[inline]
fn next_rng_unit_f32(rng_state: &mut u32) -> f32 {
    let (ns, u) = next_rng(*rng_state);
    *rng_state = ns;
    u as f32
}

#[inline]
fn next_rng_unit_clamped(rng_state: &mut u32) -> f32 {
    next_rng_unit_f32(rng_state).clamp(1e-6, 1.0 - 1e-6)
}

fn sample_gamma_approx(alpha: f32, rng_state: &mut u32) -> f32 {
    let a = alpha.max(0.05);
    if a < 1.0 {
        let (ns, u) = next_rng(*rng_state);
        *rng_state = ns;
        let g = sample_gamma_approx(a + 1.0, rng_state);
        return g * (u.max(1e-9) as f32).powf(1.0 / a);
    }
    let d = a - 1.0 / 3.0;
    let c = 1.0 / (9.0 * d).sqrt();
    loop {
        let (ns1, u1) = next_rng(*rng_state);
        let (ns2, u2) = next_rng(ns1);
        *rng_state = ns2;
        let z =
            ((-2.0 * u1.max(1e-9).ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()) as f32;
        let v = (1.0 + c * z).powi(3);
        if v <= 0.0 {
            continue;
        }
        let (ns3, u) = next_rng(*rng_state);
        *rng_state = ns3;
        let u = u.max(1e-9) as f32;
        if u < 1.0 - 0.0331 * z.powi(4) || u.ln() < 0.5 * z * z + d * (1.0 - v + v.ln()) {
            return d * v;
        }
    }
}

pub(super) fn add_dirichlet_noise(priors: &mut [f32], alpha: f32, eps: f32, rng_state: &mut u32) {
    if priors.len() <= 1 || eps <= 0.0 {
        return;
    }
    let mut noise = Vec::with_capacity(priors.len());
    let mut sum = 0.0f32;
    for _ in 0..priors.len() {
        let g = sample_gamma_approx(alpha, rng_state);
        noise.push(g);
        sum += g;
    }
    let inv = 1.0 / sum.max(1e-9);
    for (p, g) in priors.iter_mut().zip(noise) {
        *p = (1.0 - eps) * (*p) + eps * (g * inv);
    }
}

pub(super) fn select_index_from_weights(
    weights_in: &[f32],
    temperature: f32,
    rng_state: &mut u32,
) -> usize {
    select_weighted_index(weights_in, temperature, || next_rng_unit_f32(rng_state))
}

#[inline]
pub(super) const fn mp_gumbel_sigma(player_count: usize) -> GumbelSigma {
    // Multiplayer-normalized Gumbel AlphaZero transformation (Danihelka et al., ICLR 2022):
    // Win-probability spread scales as ~1/N in N-player games, so scaling by (N * 0.5)
    // gives 3P..6P the exact same sharp policy improvement gain as 2P!
    const C_VISIT: f32 = 50.0;
    const C_SCALE: f32 = 0.25;
    let clamped_players = if player_count > 2 { player_count } else { 2 };
    let mp_scale = (clamped_players as f32) * 0.5;
    GumbelSigma::new(C_VISIT, C_SCALE * mp_scale)
}

#[inline]
pub(super) fn sigma_q(q: f32, max_visits: f32, player_count: usize) -> f32 {
    mp_gumbel_sigma(player_count).scale(q, max_visits)
}

#[inline]
fn root_child_q(
    nodes: &[MctsNode],
    root_idx: usize,
    slot: usize,
    is_twin: bool,
    actor_u: usize,
    fallback: f32,
) -> f32 {
    nodes[root_idx].children[slot]
        .and_then(|c| {
            let cn = &nodes[c];
            (cn.visits > 0)
                .then(|| actor_val_sum(is_twin, &cn.value_sum, actor_u) / (cn.visits as f32))
        })
        .unwrap_or(fallback)
}

#[allow(clippy::too_many_arguments)]
fn beats_all_visited_children(
    nodes: &[MctsNode],
    root_idx: usize,
    lead_s: usize,
    root_logits: &[f32],
    is_twin: bool,
    actor_u: usize,
    eff_sides: usize,
    check_now: Option<(f32, f32)>,
    max_v_fin: f32,
    lead_fin: f32,
) -> bool {
    for (i, &logit_i) in root_logits.iter().enumerate() {
        if i == lead_s {
            continue;
        }
        let Some(ci) = nodes[root_idx].children[i] else {
            continue;
        };
        let cn = &nodes[ci];
        if cn.visits == 0 {
            continue;
        }
        let qi = actor_val_sum(is_twin, &cn.value_sum, actor_u) / (cn.visits as f32);
        if let Some((max_v_now, lead_now)) = check_now
            && logit_i + sigma_q(qi, max_v_now, eff_sides) >= lead_now
        {
            return false;
        }
        if logit_i + sigma_q(qi, max_v_fin, eff_sides) >= lead_fin {
            return false;
        }
    }
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClinchOutcome {
    /// Exact adversarial `[0, 1]` Q-bound clinch (0.00% move flip); stop search immediately
    /// without running any solo-finalist visits that could lower `lead_s` below eliminated children.
    Exact(usize),
    /// Statistical 4*SE clinch on 2-candidate finals; collapses active set to the solo finalist.
    Se(usize),
}

/// Checks deterministic early clinching among `2..=4` active Gumbel candidates:
/// 1) Exact adversarial `[0, 1]` Q-bound clinch (0.00% move flip)
/// 2) Conservative 4*SE clinch on 2-candidate finals evaluated at both `max_v_now` and `max_v_final`.
#[allow(clippy::too_many_arguments)]
fn try_clinch_active_candidates(
    nodes: &[MctsNode],
    root_idx: usize,
    active: &[usize],
    root_logits: &[f32],
    ego_v: &[f32; MAX_PLAYERS],
    actor_u: usize,
    n: usize,
    rem_rounds_left: f32,
    rem_total_f: f32,
) -> Option<ClinchOutcome> {
    let mut best_idx = 0usize;
    let mut best_score = f32::NEG_INFINITY;
    let mut min_v = u32::MAX;
    let mut max_v_now_u = 0u32;
    let mut stats_buf = [(0usize, 0u32, 0.0f32, 0.0f32); 4];
    let is_twin = nodes[root_idx].state.is_twin_explorers;
    let eff_sides = if is_twin { 2 } else { n };
    let root_ego_v = ego_team_val(is_twin, ego_v);

    for (ai, &s) in active.iter().enumerate() {
        let (vv, ss) = nodes[root_idx].children[s].map_or((0u32, 0.0f32), |c| {
            (
                nodes[c].visits,
                actor_val_sum(is_twin, &nodes[c].value_sum, actor_u),
            )
        });
        min_v = min_v.min(vv);
        max_v_now_u = max_v_now_u.max(vv);
        let qq = if vv > 0 { ss / (vv as f32) } else { root_ego_v };
        stats_buf[ai] = (s, vv, ss, qq);
    }
    let max_v_now = max_v_now_u as f32;
    for (ai, &(s, _, _, qq)) in stats_buf[..active.len()].iter().enumerate() {
        let sc = root_logits[s] + sigma_q(qq, max_v_now, eff_sides);
        if sc > best_score {
            best_score = sc;
            best_idx = ai;
        }
    }

    let (lead_s, lead_v, lead_sum, lead_q) = stats_buf[best_idx];
    let (exact_clinched, exact_lead_floor, exact_max_v_final) = if min_v >= 4 {
        let adv_rem = if active.len() == 2 {
            rem_rounds_left
        } else {
            rem_total_f
        };
        let max_v_final = (max_v_now_u as f32) + adv_rem;
        let lead_q_min = lead_sum / ((lead_v as f32) + adv_rem);
        let lead_floor = root_logits[lead_s] + sigma_q(lead_q_min, max_v_final, eff_sides);
        let clinched =
            stats_buf[..active.len()]
                .iter()
                .enumerate()
                .all(|(ai, &(ts, tv, tsum, _))| {
                    ai == best_idx
                        || lead_floor
                            > root_logits[ts]
                                + sigma_q(
                                    (tsum + adv_rem) / ((tv as f32) + adv_rem),
                                    max_v_final,
                                    eff_sides,
                                )
                });
        (clinched, lead_floor, max_v_final)
    } else {
        (false, f32::NEG_INFINITY, max_v_now)
    };

    let max_v_final_2p = (max_v_now_u as f32) + rem_rounds_left;
    let se_clinched = if !exact_clinched && active.len() == 2 && min_v >= 12 {
        let (trail_s, trail_v, _, trail_q) = stats_buf[1 - best_idx];
        let var_l = (lead_q * (1.0 - lead_q)).max(0.02) / (lead_v as f32);
        let var_t = (trail_q * (1.0 - trail_q)).max(0.02) / (trail_v as f32);
        let q_se = (var_l + var_t).sqrt();
        let slope_final = sigma_q(1.0, max_v_final_2p, eff_sides);
        let margin_now = (root_logits[lead_s] + sigma_q(lead_q, max_v_now, eff_sides))
            - (root_logits[trail_s] + sigma_q(trail_q, max_v_now, eff_sides));
        let margin_final = (root_logits[lead_s] + sigma_q(lead_q, max_v_final_2p, eff_sides))
            - (root_logits[trail_s] + sigma_q(trail_q, max_v_final_2p, eff_sides));
        margin_now.min(margin_final) > 4.0 * slope_final * q_se
    } else {
        false
    };

    if !(exact_clinched || se_clinched) {
        return None;
    }

    let (check_v_fin, lead_fin) = if exact_clinched {
        (exact_max_v_final, exact_lead_floor)
    } else {
        (
            max_v_final_2p,
            root_logits[lead_s] + sigma_q(lead_q, max_v_final_2p, eff_sides),
        )
    };
    let lead_now = root_logits[lead_s] + sigma_q(lead_q, max_v_now, eff_sides);
    beats_all_visited_children(
        nodes,
        root_idx,
        lead_s,
        root_logits,
        is_twin,
        actor_u,
        eff_sides,
        Some((max_v_now, lead_now)),
        check_v_fin,
        lead_fin,
    )
    .then_some(if exact_clinched {
        ClinchOutcome::Exact(lead_s)
    } else {
        ClinchOutcome::Se(lead_s)
    })
}

#[allow(clippy::too_many_arguments)]
fn solo_finalist_exact_clinched(
    nodes: &[MctsNode],
    root_idx: usize,
    lead_s: usize,
    root_logits: &[f32],
    actor_u: usize,
    n: usize,
    simulations: usize,
    budget_used: usize,
) -> bool {
    let is_twin = nodes[root_idx].state.is_twin_explorers;
    let eff_sides = if is_twin { 2 } else { n };
    let (lv, lsum) = nodes[root_idx].children[lead_s].map_or((0u32, 0.0f32), |c| {
        (
            nodes[c].visits,
            actor_val_sum(is_twin, &nodes[c].value_sum, actor_u),
        )
    });
    if (lv as usize) < (simulations / 5).max(12) {
        return false;
    }
    let rem_f = (simulations - budget_used) as f32;
    let max_v_fin = (lv as f32) + rem_f;
    let lead_floor =
        root_logits[lead_s] + sigma_q(lsum / ((lv as f32) + rem_f), max_v_fin, eff_sides);
    beats_all_visited_children(
        nodes,
        root_idx,
        lead_s,
        root_logits,
        is_twin,
        actor_u,
        eff_sides,
        None,
        max_v_fin,
        lead_floor,
    )
}

/// Parameters controlling one Gumbel Top-K Sequential Halving run.
#[derive(Clone, Copy)]
pub(super) struct GumbelRunParams {
    pub(super) simulations: usize,
    pub(super) top_k: usize,
    pub(super) c_puct: f32,
    pub(super) fpu_reduction: f32,
    pub(super) gumbel_noise: bool,
    pub(super) can_fast_clinch: bool,
}

/// Gumbel Top-K Sequential Halving (Danihelka et al., ICLR 2022) with per-candidate water-filling,
/// virtual-loss sub-batching, and optional deterministic early clinching.
#[allow(clippy::too_many_arguments)]
pub(super) async fn run_gumbel_halving_async<E>(
    nodes: &mut Vec<MctsNode>,
    root_idx: usize,
    actor_u: usize,
    n: usize,
    ego_v: [f32; MAX_PLAYERS],
    root_logits: &[f32],
    params: GumbelRunParams,
    eval: &E,
    rng_state: &mut u32,
    trans: &mut DecisionTransTable,
) where
    E: AsyncLeafEvaluator<STATE_DIM, ACTION_DIM, Output = EvalOutput>,
{
    let noise_scale = if params.gumbel_noise { 1.0 } else { 0.0 };
    let mut sched = GumbelHalving::new(
        root_logits,
        params.top_k,
        noise_scale,
        HalvingRounding::Floor,
        || next_rng_unit_clamped(rng_state),
    );
    let phases = sched.phases();
    let (mut budget_used, mut cum_target_visits, mut clinched_early) = (0usize, 0u32, false);
    let mut need_slots: Vec<usize> = Vec::with_capacity(GUMBEL_LEAF_CHUNK);
    let mut sub_batch_slots: Vec<usize> = Vec::with_capacity(GUMBEL_LEAF_CHUNK);

    for phase in 0..phases {
        if sched.active().len() <= 1 || budget_used >= params.simulations || clinched_early {
            break;
        }
        let visits_per_cand = gumbel_phase_visits(
            params.simulations,
            budget_used,
            phases - phase,
            sched.active().len(),
        );
        let phase_start_target = cum_target_visits;

        let mut round = 0usize;
        while round < visits_per_cand && budget_used < params.simulations {
            let desired_v = phase_start_target + (round as u32) + 1;
            if params.can_fast_clinch
                && (2..=4).contains(&sched.active().len())
                && round >= 2
                && let Some(clinch) = try_clinch_active_candidates(
                    nodes,
                    root_idx,
                    sched.active(),
                    root_logits,
                    &ego_v,
                    actor_u,
                    n,
                    (visits_per_cand - round) as f32,
                    params.simulations.saturating_sub(budget_used) as f32,
                )
            {
                match clinch {
                    ClinchOutcome::Exact(_) => return,
                    ClinchOutcome::Se(lead_s) => {
                        sched.active_mut().clear();
                        sched.active_mut().push(lead_s);
                        clinched_early = true;
                        break;
                    }
                }
            }

            let active = sched.active();
            need_slots.clear();
            for &s in active {
                if nodes[root_idx].children[s].map_or(0, |c| nodes[c].visits) < desired_v {
                    need_slots.push(s);
                }
            }
            if need_slots.is_empty() {
                budget_used = (budget_used + active.len()).min(params.simulations);
                round += 1;
                continue;
            }

            let all_expanded = need_slots
                .iter()
                .all(|&s| nodes[root_idx].children[s].is_some_and(|c| nodes[c].expanded));
            let phase_end_target = phase_start_target + (visits_per_cand as u32);
            let min_deficit = need_slots
                .iter()
                .map(|&s| {
                    let cv = nodes[root_idx].children[s].map_or(0, |c| nodes[c].visits);
                    phase_end_target.saturating_sub(cv) as usize
                })
                .min()
                .unwrap_or(1);
            let sub_reps =
                if need_slots.len() <= 4 && need_slots.len() == active.len() && all_expanded {
                    let target_vl = (8 / need_slots.len()).clamp(1, 4);
                    let max_by_sims = (params.simulations - budget_used) / active.len();
                    target_vl
                        .min(visits_per_cand - round)
                        .min(min_deficit)
                        .min(max_by_sims)
                        .max(1)
                } else {
                    1
                };

            if sub_reps > 1 {
                sub_batch_slots.clear();
                for _ in 0..sub_reps {
                    sub_batch_slots.extend_from_slice(&need_slots);
                }
                let plan = RootSlotPlan::Explicit(&sub_batch_slots);
                descend_and_eval_batch_async(
                    nodes,
                    root_idx,
                    plan,
                    n,
                    eval,
                    params.c_puct,
                    params.fpu_reduction,
                    rng_state,
                    trans,
                )
                .await;
                budget_used = (budget_used + active.len() * sub_reps).min(params.simulations);
                round += sub_reps;
            } else {
                for chunk in need_slots.chunks(GUMBEL_LEAF_CHUNK) {
                    let rem = params.simulations.saturating_sub(budget_used);
                    if rem == 0 {
                        break;
                    }
                    let take = chunk.len().min(rem);
                    let plan = RootSlotPlan::Explicit(&chunk[..take]);
                    descend_and_eval_batch_async(
                        nodes,
                        root_idx,
                        plan,
                        n,
                        eval,
                        params.c_puct,
                        params.fpu_reduction,
                        rng_state,
                        trans,
                    )
                    .await;
                    budget_used = (budget_used + take).min(params.simulations);
                }
                let cached_satisfied = active.len().saturating_sub(need_slots.len());
                budget_used = (budget_used + cached_satisfied).min(params.simulations);
                round += 1;
            }
        }

        cum_target_visits = phase_start_target + (round as u32);
        if clinched_early {
            break;
        }

        let max_v = sched
            .active()
            .iter()
            .map(|&s| nodes[root_idx].children[s].map_or(0, |c| nodes[c].visits))
            .max()
            .unwrap_or(1) as f32;
        let is_twin_r = nodes[root_idx].state.is_twin_explorers;
        let eff_sides_r = if is_twin_r { 2 } else { n };
        let root_ego_r = ego_team_val(is_twin_r, &ego_v);
        sched.halve(root_logits, max_v, mp_gumbel_sigma(eff_sides_r), |slot| {
            root_child_q(nodes, root_idx, slot, is_twin_r, actor_u, root_ego_r)
        });
    }

    while budget_used < params.simulations && !sched.active().is_empty() {
        let active = sched.active();
        if params.can_fast_clinch
            && active.len() == 1
            && solo_finalist_exact_clinched(
                nodes,
                root_idx,
                active[0],
                root_logits,
                actor_u,
                n,
                params.simulations,
                budget_used,
            )
        {
            break;
        }
        let rem = params.simulations - budget_used;
        let (plan, used) = if active.len() == 1 && rem > 1 {
            let b = rem.min(4);
            (
                RootSlotPlan::Repeated {
                    slot: active[0],
                    count: b,
                },
                b,
            )
        } else if active.len() > 1 && rem >= active.len() {
            let take = active.len().min(GUMBEL_LEAF_CHUNK);
            (RootSlotPlan::Explicit(&active[..take]), take)
        } else {
            let slot = active[budget_used % active.len()];
            (RootSlotPlan::Repeated { slot, count: 1 }, 1)
        };
        descend_and_eval_batch_async(
            nodes,
            root_idx,
            plan,
            n,
            eval,
            params.c_puct,
            params.fpu_reduction,
            rng_state,
            trans,
        )
        .await;
        budget_used += used;
    }
}

/// Builds the completed-Q improved policy distribution and chosen root index for Gumbel search.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_gumbel_root_policy(
    agg_visits: &[f32],
    agg_q_sum: &[f32],
    agg_q_cnt: &[f32],
    root_priors: &[f32],
    root_logits: &[f32],
    ego_v: &[f32; MAX_PLAYERS],
    is_twin_root: bool,
    n: usize,
    temperature: f32,
    rng_state: &mut u32,
) -> (Vec<f32>, usize) {
    let eff_sides_root = if is_twin_root { 2 } else { n };
    let root_ego_v = ego_team_val(is_twin_root, ego_v);
    let (imp_logits, policy) = gumbel_completed_q_policy(
        agg_visits,
        agg_q_sum,
        agg_q_cnt,
        root_priors,
        root_logits,
        root_ego_v,
        mp_gumbel_sigma(eff_sides_root),
    );
    let chosen = select_gumbel_root_index(&imp_logits, &policy, agg_q_cnt, temperature, || {
        next_rng_unit_f32(rng_state)
    });
    (policy, chosen)
}

#[cfg(test)]
#[path = "gumbel_tests.rs"]
mod tests;
