use crate::encoder::{
    ACTION_DIM, INPUT_DIM, MAX_CANDIDATE_ACTIONS, RULE_DIM, encode_solo_state_and_actions_into,
};
use crate::fast_net::SoloNetEval;
use crate::gumbel::cache::new_leaf_cache;
use crate::gumbel::obs_hash::{active_obs_hash, fast_leaf_cache_key_128};
use crate::gumbel::tree::{
    LeafDescent, ObsEdge, ObsNode, backprop_path, descend_from_root_edge, expand_and_backprop,
};
use crate::gumbel::{
    SoloFeatureRecording, SoloGumbelConfig, SoloSearchOutcome, finalize_gumbel_root,
    finalize_policy_only_root, halve_active_candidates, init_gumbel_schedule,
    mcts_value_from_heads,
};
use lablife_nn::LeafCache;
use lablife_solo::engine::get_legal_actions;
use lablife_solo::types::{SoloAction, SoloState, SplitMix64};
use std::sync::Arc;

/// Result of advancing a cooperative `SoloSearchStepper` until it either needs a batched neural
/// evaluation or completes the root search.
pub enum SearchStepStatus {
    /// Encoded `k` action feature rows into `leaf_actions_dst[..k]` and awaits `deliver_eval_and_advance`.
    NeedsEval { input: [f32; INPUT_DIM], k: usize },
    /// Root search finished (or root was forced/empty).
    Done(SoloSearchOutcome),
}

struct PendingLeaf {
    node_idx: usize,
    chosen_ei: usize,
    obs_key: u64,
    cache_key: u128,
    legal: Vec<SoloAction>,
}

struct ActiveMcts {
    root_ev: Arc<SoloNetEval>,
    root_v: f32,
    arena: Vec<ObsNode>,
    cache: LeafCache<Arc<SoloNetEval>>,
    gumbels: Vec<f32>,
    active: Vec<usize>,
    phases: usize,
    phase_idx: usize,
    visits_each: usize,
    visit_idx: usize,
    active_pos: usize,
    in_leftover: bool,
    sims_left: usize,
    sim_counter: u64,
    path: Vec<(usize, usize)>,
    pending_leaf: Option<PendingLeaf>,
}

/// Cooperative single-game Gumbel MCTS / neural-policy stepper that yields at every uncached
/// neural network evaluation so multiple games on a worker thread can execute ONE batched
/// `SoloFastNet` trunk + action-token GEMM with zero algorithmic divergence from sequential MCTS!
pub struct SoloSearchStepper {
    cfg: SoloGumbelConfig,
    root_legal: Vec<SoloAction>,
    root_cache_key: u128,
    root_input: Option<[f32; INPUT_DIM]>,
    root_actions: Vec<[f32; ACTION_DIM]>,
    mcts: Option<ActiveMcts>,
}

impl SoloSearchStepper {
    /// Starts a search on `root_state`. Returns `(None, Done)` immediately on forced/empty roots;
    /// otherwise encodes root features into `leaf_actions_dst[..k]` and returns `(Some, NeedsEval)`.
    pub fn start(
        root_state: &SoloState,
        rule_feat: &[f32; RULE_DIM],
        cfg: SoloGumbelConfig,
        leaf_actions_dst: &mut [[f32; ACTION_DIM]],
    ) -> (Option<Self>, SearchStepStatus) {
        let root_legal = get_legal_actions(root_state, MAX_CANDIDATE_ACTIONS);
        if root_legal.is_empty() {
            return (
                None,
                SearchStepStatus::Done(SoloSearchOutcome {
                    action: SoloAction::DeclinePower,
                    improved_policy: Vec::new(),
                    q_gap: 0.0,
                    q_consequence: 0.0,
                    est_p_win: 0.0,
                    root_prior_pwin: 0.0,
                    root_val_z: -1.0,
                    is_forced: true,
                    input_feat: None,
                    action_feats: Vec::new(),
                }),
            );
        }
        if root_legal.len() == 1 {
            let a = root_legal[0];
            return (
                None,
                SearchStepStatus::Done(SoloSearchOutcome {
                    action: a,
                    improved_policy: vec![(a, 1.0)],
                    q_gap: 0.0,
                    q_consequence: 0.0,
                    est_p_win: 0.5,
                    root_prior_pwin: 0.5,
                    root_val_z: 0.0,
                    is_forced: true,
                    input_feat: None,
                    action_feats: Vec::new(),
                }),
            );
        }

        let obs_key = if cfg.sims > 0 {
            active_obs_hash(root_state)
        } else {
            0
        };
        let root_cache_key = if cfg.sims > 0 {
            fast_leaf_cache_key_128(root_state, obs_key, root_legal.len())
        } else {
            0
        };
        let (input, k) = encode_solo_state_and_actions_into(
            root_state,
            &root_legal,
            rule_feat,
            leaf_actions_dst,
        );
        let root_actions = match cfg.record_features {
            SoloFeatureRecording::Full => leaf_actions_dst[..k].to_vec(),
            SoloFeatureRecording::None | SoloFeatureRecording::InputOnly => Vec::new(),
        };
        let root_input = match cfg.record_features {
            SoloFeatureRecording::None => None,
            SoloFeatureRecording::InputOnly | SoloFeatureRecording::Full => Some(input),
        };
        let stepper = Self {
            cfg,
            root_legal,
            root_cache_key,
            root_input,
            root_actions,
            mcts: None,
        };
        (Some(stepper), SearchStepStatus::NeedsEval { input, k })
    }

    /// Delivers the batched `SoloNetEval` requested by the previous `NeedsEval` and advances
    /// tree simulations until the next uncached leaf or completion.
    pub fn deliver_eval_and_advance(
        &mut self,
        ev: SoloNetEval,
        root_state: &SoloState,
        rule_feat: &[f32; RULE_DIM],
        rng: &mut SplitMix64,
        leaf_actions_dst: &mut [[f32; ACTION_DIM]],
    ) -> SearchStepStatus {
        if self.mcts.is_none() {
            if self.cfg.sims == 0 {
                let root_inp = self.root_input.take();
                return SearchStepStatus::Done(finalize_policy_only_root(
                    &self.root_legal,
                    &ev,
                    root_inp.as_ref(),
                    std::mem::take(&mut self.root_actions),
                ));
            }
            let mut cache = new_leaf_cache(self.cfg.sims);
            let root_ev = Arc::new(ev);
            cache.insert(self.root_cache_key, Arc::clone(&root_ev));
            let root_v = mcts_value_from_heads(root_ev.val_z, root_ev.val_pwin);
            let k = self.root_legal.len();
            let mut arena: Vec<ObsNode> = Vec::with_capacity(self.cfg.sims + 2);
            let root_edges: Vec<ObsEdge> = self
                .root_legal
                .iter()
                .copied()
                .zip(root_ev.priors.iter().copied())
                .map(|(action, prior)| ObsEdge {
                    action,
                    prior,
                    visits: 0,
                    value_sum: 0.0,
                    pwin_sum: 0.0,
                    children: Vec::new(),
                })
                .collect();
            arena.push(ObsNode {
                v_eval: root_v,
                v_sum: root_v,
                pwin_eval: root_ev.val_pwin,
                visits: 1,
                edges: root_edges,
            });
            let (gumbels, active, phases) = init_gumbel_schedule(k, &root_ev.logits, self.cfg, rng);
            let mut m = ActiveMcts {
                root_ev,
                root_v,
                arena,
                cache,
                gumbels,
                active,
                phases,
                phase_idx: 0,
                visits_each: 0,
                visit_idx: 0,
                active_pos: 0,
                in_leftover: false,
                sims_left: self.cfg.sims,
                sim_counter: 0,
                path: Vec::with_capacity(24),
                pending_leaf: None,
            };
            m.begin_phase();
            self.mcts = Some(m);
        } else if let Some(ref mut m) = self.mcts
            && let Some(pl) = m.pending_leaf.take()
        {
            let ev_arc = Arc::new(ev);
            m.cache.insert(pl.cache_key, Arc::clone(&ev_arc));
            expand_and_backprop(
                &mut m.arena,
                &m.path,
                pl.node_idx,
                pl.chosen_ei,
                pl.obs_key,
                pl.legal,
                &ev_arc,
            );
            m.after_sim_complete();
        }

        self.advance_simulations(root_state, rule_feat, rng, leaf_actions_dst)
    }

    fn advance_simulations(
        &mut self,
        root_state: &SoloState,
        rule_feat: &[f32; RULE_DIM],
        rng: &mut SplitMix64,
        leaf_actions_dst: &mut [[f32; ACTION_DIM]],
    ) -> SearchStepStatus {
        let Some(ref mut m) = self.mcts else {
            return SearchStepStatus::Done(SoloSearchOutcome {
                action: SoloAction::DeclinePower,
                improved_policy: Vec::new(),
                q_gap: 0.0,
                q_consequence: 0.0,
                est_p_win: 0.0,
                root_prior_pwin: 0.0,
                root_val_z: -1.0,
                is_forced: true,
                input_feat: None,
                action_feats: Vec::new(),
            });
        };

        while m.sims_left > 0 && !m.active.is_empty() {
            let root_ei = if m.in_leftover {
                m.active[m.sims_left % m.active.len()]
            } else {
                m.active[m.active_pos]
            };
            m.sims_left -= 1;
            m.sim_counter += 1;

            let mut local_crn_rng;
            let sim_rng: &mut SplitMix64 = if let Some(base) = self.cfg.crn_base_seed {
                local_crn_rng =
                    SplitMix64::new(base ^ m.sim_counter.wrapping_mul(0x9E37_79B9_7F4A_7C15));
                &mut local_crn_rng
            } else {
                &mut *rng
            };

            let mut input = [0.0f32; INPUT_DIM];
            match descend_from_root_edge(
                root_state,
                root_ei,
                rule_feat,
                self.cfg.c_puct,
                self.cfg.oracle_perfect_info,
                &m.arena,
                &mut m.cache,
                &mut m.path,
                &mut input,
                leaf_actions_dst,
                sim_rng,
            ) {
                LeafDescent::Terminal { leaf_v, leaf_pwin } => {
                    backprop_path(&mut m.arena, &m.path, leaf_v, leaf_pwin);
                    m.after_sim_complete();
                }
                LeafDescent::Cached {
                    node_idx,
                    chosen_ei,
                    obs_key,
                    legal,
                    ev,
                } => {
                    expand_and_backprop(
                        &mut m.arena,
                        &m.path,
                        node_idx,
                        chosen_ei,
                        obs_key,
                        legal,
                        &ev,
                    );
                    m.after_sim_complete();
                }
                LeafDescent::NeedsEval {
                    node_idx,
                    chosen_ei,
                    obs_key,
                    cache_key,
                    legal,
                    k,
                } => {
                    m.pending_leaf = Some(PendingLeaf {
                        node_idx,
                        chosen_ei,
                        obs_key,
                        cache_key,
                        legal,
                    });
                    return SearchStepStatus::NeedsEval { input, k };
                }
            }
        }

        let root_inp = self.root_input.take();
        SearchStepStatus::Done(finalize_gumbel_root(
            &self.root_legal,
            &m.arena,
            &m.root_ev,
            m.root_v,
            &m.gumbels,
            &m.active,
            self.cfg,
            rng,
            root_inp.as_ref(),
            std::mem::take(&mut self.root_actions),
        ))
    }
}

impl ActiveMcts {
    fn begin_phase(&mut self) {
        if self.phase_idx >= self.phases || self.sims_left == 0 || self.active.is_empty() {
            self.in_leftover = true;
            return;
        }
        let phases_rem = self.phases - self.phase_idx;
        let phase_budget = if self.phase_idx + 1 == self.phases {
            self.sims_left
        } else {
            (self.sims_left / phases_rem).max(self.active.len())
        };
        self.visits_each = (phase_budget / self.active.len()).max(1);
        self.visit_idx = 0;
        self.active_pos = 0;
    }

    fn after_sim_complete(&mut self) {
        if self.in_leftover {
            return;
        }
        self.active_pos += 1;
        let completed_full_round = self.active_pos >= self.active.len();
        if completed_full_round || self.sims_left == 0 {
            self.active_pos = 0;
            if completed_full_round {
                self.visit_idx += 1;
            }
            if self.visit_idx >= self.visits_each || self.sims_left == 0 {
                if completed_full_round && self.active.len() > 1 && self.phase_idx + 1 < self.phases
                {
                    halve_active_candidates(
                        &self.arena,
                        self.root_v,
                        &self.root_ev.logits,
                        &self.gumbels,
                        &mut self.active,
                    );
                }
                self.phase_idx += 1;
                self.begin_phase();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_round_exhausting_sims_does_not_halve_active_candidates() {
        let edges = (0..4)
            .map(|i| ObsEdge {
                action: SoloAction::DeclinePower,
                prior: 0.25,
                visits: 1,
                value_sum: (i as f32) * 0.1,
                pwin_sum: 0.5,
                children: Vec::new(),
            })
            .collect();
        let root = ObsNode {
            v_eval: 0.0,
            v_sum: 0.0,
            pwin_eval: 0.5,
            visits: 4,
            edges,
        };
        let mut m = ActiveMcts {
            arena: vec![root],
            cache: new_leaf_cache(16),
            root_ev: Arc::new(SoloNetEval {
                val_z: 0.0,
                val_pwin: 0.5,
                logits: vec![0.0; 4],
                priors: vec![0.25; 4],
            }),
            root_v: 0.0,
            gumbels: vec![0.1, 0.2, 0.3, 0.4],
            active: vec![0, 1, 2, 3],
            phases: 2,
            phase_idx: 0,
            sims_left: 2,
            sim_counter: 0,
            visits_each: 1,
            visit_idx: 0,
            active_pos: 0,
            in_leftover: false,
            path: Vec::new(),
            pending_leaf: None,
        };
        // Simulate 2 out of 4 active candidates (sims_left reaches 0 mid-round).
        m.sims_left -= 1;
        m.after_sim_complete();
        assert_eq!(m.active.len(), 4);
        m.sims_left -= 1;
        m.after_sim_complete();
        assert_eq!(
            m.active.len(),
            4,
            "exhausting sims mid-round must not halve active candidates asymmetrically"
        );
    }
}
