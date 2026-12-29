use super::episodes::{MAX_FAST_PER_GAME, PendingRec, finalize_game_records};
use super::sampler::sample_solo_v7_config;
use super::{SoloSelfPlayConfig, SoloTrainingSample};
use lablife_rules::types::CardDef;
use lablife_solo::engine::{apply_action_mut, create_solo_game};
use lablife_solo::types::{SoloOutcome, SoloPhase, SoloState, SplitMix64};
use lablife_solo_ai::{
    ACTION_DIM, INPUT_DIM, MAX_CANDIDATE_ACTIONS, MAX_SOLO_TRUNK_BATCH, RULE_DIM, SearchStepStatus,
    SoloFastBatchWorkspace, SoloFastNet, SoloFastWorkspace, SoloFeatureRecording, SoloGumbelConfig,
    SoloNetEval, SoloSearchOutcome, SoloSearchStepper, encode_solo_rule_features,
    evaluate_state_lexicographic, is_progress_value,
};
use std::sync::Arc;

type SelfPlayGameResult = (usize, u8, bool, bool, u32, Vec<SoloTrainingSample>);

struct SelfPlaySlot {
    g: usize,
    arch_idx: u8,
    rule_feat: [f32; RULE_DIM],
    state: SoloState,
    rng: SplitMix64,
    stepper: Option<SoloSearchStepper>,
    pending_is_full: bool,
    steps: usize,
    pending: Vec<PendingRec>,
    done: bool,
}

impl SelfPlaySlot {
    fn new(round: usize, g: usize, cards: &Arc<[CardDef]>) -> Result<Self, (usize, u8)> {
        let (arch_idx, cfg) = sample_solo_v7_config(round, g);
        let rule_feat = encode_solo_rule_features(&cfg);
        let seed = format!("solo-sp-r{round}-g{g}");
        let Ok(state) = create_solo_game(&seed, cfg, cards.clone()) else {
            return Err((g, arch_idx));
        };
        let rng = SplitMix64::new(
            0x517C_C1B7_2722_0A95u64
                .wrapping_add((round as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
                .wrapping_add((g as u64).wrapping_mul(1_000_003)),
        );
        Ok(Self {
            g,
            arch_idx,
            rule_feat,
            state,
            rng,
            stepper: None,
            pending_is_full: false,
            steps: 0,
            pending: Vec::with_capacity(64),
            done: false,
        })
    }

    fn next_search_cfg(
        &mut self,
        round: usize,
        sp_cfg: &SoloSelfPlayConfig,
    ) -> (bool, SoloGumbelConfig) {
        let is_full =
            ((self.rng.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)) < sp_cfg.full_prob;
        let is_large_k = matches!(
            self.state.phase,
            SoloPhase::PlayCard { .. }
                | SoloPhase::ResolvePower {
                    power: lablife_rules::types::Power::Logic
                        | lablife_rules::types::Power::Brawn
                        | lablife_rules::types::Power::Deviance
                        | lablife_rules::types::Power::Creativity
                        | lablife_rules::types::Power::Stealth,
                    ..
                }
        );
        let sims = if is_full {
            if round >= 6 {
                sp_cfg.full_sims.max(160)
            } else {
                sp_cfg.full_sims
            }
        } else if is_large_k {
            sp_cfg.fast_sims.max(64)
        } else {
            sp_cfg.fast_sims
        };
        let top_k = if is_full { 16 } else { 8 };
        let noise_scale = if is_full {
            if self.state.turn <= sp_cfg.temp_drop_turn {
                0.30
            } else {
                0.15
            }
        } else if self.state.turn <= sp_cfg.temp_drop_turn {
            0.10
        } else {
            0.0
        };
        let mut search_cfg = SoloGumbelConfig::selfplay_with_k(sims, top_k, noise_scale);
        search_cfg.record_features = if is_full {
            SoloFeatureRecording::Full
        } else {
            SoloFeatureRecording::InputOnly
        };
        (is_full, search_cfg)
    }

    fn apply_outcome(&mut self, out: SoloSearchOutcome, is_full: bool, max_steps: usize) {
        if !out.is_forced
            && let Some(input_feat) = out.input_feat
        {
            if is_full {
                let policy_target: Vec<f32> = out.improved_policy.iter().map(|&(_, p)| p).collect();
                self.pending.push(PendingRec {
                    input_feat,
                    action_feats: out.action_feats,
                    policy_target,
                    policy_weight: 1.0,
                    root_pwin: out.est_p_win,
                    turn: self.state.turn,
                });
            } else {
                self.pending.push(PendingRec {
                    input_feat,
                    action_feats: Vec::new(),
                    policy_target: Vec::new(),
                    policy_weight: 0.0,
                    root_pwin: out.est_p_win,
                    turn: self.state.turn,
                });
            }
        }
        if apply_action_mut(&mut self.state, out.action).is_err() {
            self.done = true;
        } else {
            self.steps += 1;
            if self.steps >= max_steps || matches!(self.state.phase, SoloPhase::GameOver { .. }) {
                self.done = true;
            }
        }
    }

    fn advance_until_eval(
        &mut self,
        round: usize,
        sp_cfg: &SoloSelfPlayConfig,
        leaf_actions_dst: &mut [[f32; ACTION_DIM]],
    ) -> Option<([f32; INPUT_DIM], usize)> {
        while !self.done {
            if self.steps >= sp_cfg.max_steps_per_game
                || matches!(self.state.phase, SoloPhase::GameOver { .. })
            {
                self.done = true;
                return None;
            }
            let (is_full, search_cfg) = self.next_search_cfg(round, sp_cfg);
            let (stepper, status) = SoloSearchStepper::start(
                &self.state,
                &self.rule_feat,
                search_cfg,
                leaf_actions_dst,
            );
            match status {
                SearchStepStatus::NeedsEval { input, k } => {
                    self.stepper = stepper;
                    self.pending_is_full = is_full;
                    return Some((input, k));
                }
                SearchStepStatus::Done(out) => {
                    self.apply_outcome(out, is_full, sp_cfg.max_steps_per_game);
                }
            }
        }
        None
    }

    fn deliver_eval(
        &mut self,
        ev: SoloNetEval,
        round: usize,
        sp_cfg: &SoloSelfPlayConfig,
        leaf_actions_dst: &mut [[f32; ACTION_DIM]],
    ) -> Option<([f32; INPUT_DIM], usize)> {
        if let Some(mut stepper) = self.stepper.take() {
            match stepper.deliver_eval_and_advance(
                ev,
                &self.state,
                &self.rule_feat,
                &mut self.rng,
                leaf_actions_dst,
            ) {
                SearchStepStatus::NeedsEval { input, k } => {
                    self.stepper = Some(stepper);
                    return Some((input, k));
                }
                SearchStepStatus::Done(out) => {
                    let is_full = self.pending_is_full;
                    self.apply_outcome(out, is_full, sp_cfg.max_steps_per_game);
                }
            }
        }
        self.advance_until_eval(round, sp_cfg, leaf_actions_dst)
    }

    fn finish(self) -> SelfPlayGameResult {
        let completed = matches!(self.state.phase, SoloPhase::GameOver { .. });
        let won = matches!(
            self.state.phase,
            SoloPhase::GameOver {
                outcome: SoloOutcome::Victory
            }
        );
        let won_01 = if won { 1.0 } else { 0.0 };
        let z_term = evaluate_state_lexicographic(&self.state);
        let final_prog = is_progress_value(&self.state);
        let samples = finalize_game_records(
            self.pending,
            self.state.turn,
            z_term,
            won_01,
            final_prog,
            self.arch_idx,
            MAX_FAST_PER_GAME,
        );
        (
            self.g,
            self.arch_idx,
            completed,
            won,
            self.state.telemetry.turns.max(1),
            samples,
        )
    }
}

/// Runs a cooperative chunk of up to `MAX_SOLO_TRUNK_BATCH` self-play games on one worker thread,
/// batching `SoloFastNet` trunk + action-token GEMMs across active games.
pub(super) fn play_selfplay_games_batched(
    net: &SoloFastNet,
    round: usize,
    game_indices: &[usize],
    sp_cfg: &SoloSelfPlayConfig,
    cards: &Arc<[CardDef]>,
) -> Vec<SelfPlayGameResult> {
    let mut bws = SoloFastBatchWorkspace::new();
    let mut ws = SoloFastWorkspace::new();
    let mut results = Vec::with_capacity(game_indices.len());
    let mut slot_actions: Vec<Box<[[f32; ACTION_DIM]]>> = (0..MAX_SOLO_TRUNK_BATCH)
        .map(|_| vec![[0.0; ACTION_DIM]; MAX_CANDIDATE_ACTIONS].into_boxed_slice())
        .collect();
    let mut pending_slots: Vec<usize> = Vec::with_capacity(MAX_SOLO_TRUNK_BATCH);
    let mut batch_inputs: Vec<[f32; INPUT_DIM]> = Vec::with_capacity(MAX_SOLO_TRUNK_BATCH);
    let mut batch_ks: Vec<usize> = Vec::with_capacity(MAX_SOLO_TRUNK_BATCH);
    let mut batch_evals: Vec<SoloNetEval> = Vec::with_capacity(MAX_SOLO_TRUNK_BATCH);

    for chunk in game_indices.chunks(MAX_SOLO_TRUNK_BATCH) {
        let mut slots = Vec::with_capacity(chunk.len());
        for &g in chunk {
            match SelfPlaySlot::new(round, g, cards) {
                Ok(slot) => slots.push(slot),
                Err((bad_g, arch_idx)) => {
                    results.push((bad_g, arch_idx, false, false, 0, Vec::new()));
                }
            }
        }

        pending_slots.clear();
        batch_inputs.clear();
        batch_ks.clear();
        for (si, slot) in slots.iter_mut().enumerate() {
            if let Some((inp, k)) = slot.advance_until_eval(round, sp_cfg, &mut slot_actions[si]) {
                pending_slots.push(si);
                batch_inputs.push(inp);
                batch_ks.push(k);
            }
        }

        while !pending_slots.is_empty() {
            let act_slices: Vec<&[[f32; ACTION_DIM]]> = pending_slots
                .iter()
                .zip(batch_ks.iter())
                .map(|(&si, &k)| &slot_actions[si][..k])
                .collect();
            net.evaluate_batch_with_ws(
                &batch_inputs,
                &act_slices,
                &mut bws,
                &mut ws,
                &mut batch_evals,
            );

            let prev_slots = std::mem::take(&mut pending_slots);
            batch_inputs.clear();
            batch_ks.clear();
            for (si, ev) in prev_slots.into_iter().zip(batch_evals.drain(..)) {
                if let Some((inp, k)) =
                    slots[si].deliver_eval(ev, round, sp_cfg, &mut slot_actions[si])
                {
                    pending_slots.push(si);
                    batch_inputs.push(inp);
                    batch_ks.push(k);
                }
            }
        }

        for slot in slots {
            results.push(slot.finish());
        }
    }

    results
}

#[cfg(test)]
mod tests {
    use super::super::episodes::run_solo_selfplay_batch;
    use super::*;

    #[test]
    fn batched_selfplay_completes_all_4_archetypes_with_finite_samples() {
        let net = SoloFastNet::deterministic_random(1234);
        let cfg = SoloSelfPlayConfig {
            games_per_round: 8,
            fast_sims: 4,
            full_sims: 8,
            full_prob: 0.5,
            max_steps_per_game: 300,
            temp_drop_turn: 4,
        };
        let batch = run_solo_selfplay_batch(&net, 1, &cfg).expect("selfplay batch");
        assert_eq!(batch.games, 8);
        assert!(batch.completed >= 4);
        assert!(!batch.samples.is_empty());
        assert!(batch.full_policy_samples > 0);
        for s in &batch.samples {
            assert!(s.z_target.is_finite());
            assert!(
                s.win_target.to_bits() == 0.0f32.to_bits()
                    || s.win_target.to_bits() == 1.0f32.to_bits()
            );
            assert!((0.02..=0.98).contains(&s.root_pwin));
            assert!(s.input_feat.iter().all(|v| v.is_finite()));
            if s.policy_weight > 0.5 {
                let sum: f32 = s.policy_target.iter().sum();
                assert!((sum - 1.0).abs() < 1e-4, "policy sum={sum}");
            }
        }
    }
}
