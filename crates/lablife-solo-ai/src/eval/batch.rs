use crate::encoder::{ACTION_DIM, INPUT_DIM, MAX_CANDIDATE_ACTIONS, encode_solo_rule_features};
use crate::error::SoloAiError;
use crate::eval::{SoloGameResult, extract_game_result};
use crate::fast_net::{SoloFastNet, SoloFastWorkspace, SoloNetEval};
use crate::fast_net_batch::{MAX_SOLO_TRUNK_BATCH, SoloFastBatchWorkspace};
use crate::gumbel::{SearchStepStatus, SoloGumbelConfig, SoloSearchOutcome, SoloSearchStepper};
use lablife_rules::types::CardDef;
use lablife_solo::config::SoloConfig;
use lablife_solo::engine::{apply_action_mut, create_solo_game};
use lablife_solo::types::{SoloPhase, SoloState, SplitMix64};
use std::sync::Arc;

struct GameSlot {
    seed: String,
    state: SoloState,
    rng: SplitMix64,
    stepper: Option<SoloSearchStepper>,
    steps: u32,
    q_gap_sum: f32,
    q_cons_sum: f32,
    decision_count: u32,
    hopeless_decisions: u32,
    solved_ahead_decisions: u32,
    pwin_trace: Vec<(u32, f32)>,
    done: bool,
    err: Option<SoloAiError>,
}

impl GameSlot {
    fn new(
        seed: &str,
        config: SoloConfig,
        cards: Arc<[CardDef]>,
        action_seed: u64,
    ) -> Result<Self, SoloAiError> {
        let state = create_solo_game(seed, config, cards)?;
        Ok(Self {
            seed: seed.to_string(),
            state,
            rng: SplitMix64::new(action_seed),
            stepper: None,
            steps: 0,
            q_gap_sum: 0.0,
            q_cons_sum: 0.0,
            decision_count: 0,
            hopeless_decisions: 0,
            solved_ahead_decisions: 0,
            pwin_trace: Vec::with_capacity(64),
            done: false,
            err: None,
        })
    }

    fn apply_outcome(&mut self, outcome: &SoloSearchOutcome) {
        if !outcome.is_forced {
            self.q_gap_sum += outcome.q_gap;
            self.q_cons_sum += outcome.q_consequence;
            self.decision_count += 1;
            self.pwin_trace.push((self.state.turn, outcome.est_p_win));
            if outcome.est_p_win < 0.05 {
                self.hopeless_decisions += 1;
            } else if outcome.est_p_win > 0.97 {
                self.solved_ahead_decisions += 1;
            }
        }
        if let Err(e) = apply_action_mut(&mut self.state, outcome.action) {
            self.err = Some(e.into());
            self.done = true;
        } else {
            self.steps += 1;
            if self.steps >= 700 || matches!(self.state.phase, SoloPhase::GameOver { .. }) {
                self.done = true;
            }
        }
    }

    /// Advances this game until it either needs a batched neural eval (writing actions into
    /// `leaf_actions_dst`) or finishes.
    fn advance_until_eval(
        &mut self,
        rule_feat: &[f32; crate::encoder::RULE_DIM],
        search_cfg: SoloGumbelConfig,
        leaf_actions_dst: &mut [[f32; ACTION_DIM]],
    ) -> Option<([f32; INPUT_DIM], usize)> {
        while !self.done {
            if self.steps >= 700 || matches!(self.state.phase, SoloPhase::GameOver { .. }) {
                self.done = true;
                return None;
            }
            let (stepper, status) =
                SoloSearchStepper::start(&self.state, rule_feat, search_cfg, leaf_actions_dst);
            match status {
                SearchStepStatus::NeedsEval { input, k } => {
                    self.stepper = stepper;
                    return Some((input, k));
                }
                SearchStepStatus::Done(outcome) => {
                    self.apply_outcome(&outcome);
                }
            }
        }
        None
    }

    fn deliver_eval(
        &mut self,
        ev: SoloNetEval,
        rule_feat: &[f32; crate::encoder::RULE_DIM],
        search_cfg: SoloGumbelConfig,
        leaf_actions_dst: &mut [[f32; ACTION_DIM]],
    ) -> Option<([f32; INPUT_DIM], usize)> {
        if let Some(mut stepper) = self.stepper.take() {
            match stepper.deliver_eval_and_advance(
                ev,
                &self.state,
                rule_feat,
                &mut self.rng,
                leaf_actions_dst,
            ) {
                SearchStepStatus::NeedsEval { input, k } => {
                    self.stepper = Some(stepper);
                    return Some((input, k));
                }
                SearchStepStatus::Done(outcome) => {
                    self.apply_outcome(&outcome);
                }
            }
        }
        self.advance_until_eval(rule_feat, search_cfg, leaf_actions_dst)
    }

    fn finish(self) -> Result<SoloGameResult, SoloAiError> {
        if let Some(e) = self.err {
            return Err(e);
        }
        let denom = self.decision_count.max(1) as f32;
        Ok(extract_game_result(
            &self.seed,
            &self.state,
            if self.decision_count > 0 {
                self.q_gap_sum / denom
            } else {
                0.0
            },
            if self.decision_count > 0 {
                self.q_cons_sum / denom
            } else {
                0.0
            },
            if self.decision_count > 0 {
                self.hopeless_decisions as f32 / denom
            } else {
                0.0
            },
            if self.decision_count > 0 {
                self.solved_ahead_decisions as f32 / denom
            } else {
                0.0
            },
            &self.pwin_trace,
        ))
    }
}

/// Plays a batch of same-ruleset solo games cooperatively on one thread (zero Rayon, `wasm32`-safe),
/// sharing one `SoloRuleCache` and executing batched `SoloFastNet` trunk + action-token GEMMs
/// across up to `MAX_SOLO_TRUNK_BATCH` (16) concurrent games at every neural evaluation!
pub fn play_solo_games_with_net_batched(
    jobs: &[(String, u64)],
    config: &SoloConfig,
    cards: &Arc<[CardDef]>,
    net: &SoloFastNet,
    search_cfg: SoloGumbelConfig,
) -> Result<Vec<SoloGameResult>, SoloAiError> {
    if jobs.is_empty() {
        return Ok(Vec::new());
    }
    let rule_feat = encode_solo_rule_features(config);
    let rule_cache = net.prepare_rule_cache(&rule_feat);
    let mut bws = SoloFastBatchWorkspace::new();
    let mut ws = SoloFastWorkspace::new();
    let mut all_results = Vec::with_capacity(jobs.len());

    // Heap-backed action buffers per active slot (avoids stack bloat on worker threads / wasm32).
    let mut slot_actions: Vec<Box<[[f32; ACTION_DIM]]>> = (0..MAX_SOLO_TRUNK_BATCH)
        .map(|_| vec![[0.0; ACTION_DIM]; MAX_CANDIDATE_ACTIONS].into_boxed_slice())
        .collect();
    let mut pending_slots: Vec<usize> = Vec::with_capacity(MAX_SOLO_TRUNK_BATCH);
    let mut batch_inputs: Vec<[f32; INPUT_DIM]> = Vec::with_capacity(MAX_SOLO_TRUNK_BATCH);
    let mut batch_ks: Vec<usize> = Vec::with_capacity(MAX_SOLO_TRUNK_BATCH);
    let mut batch_evals: Vec<SoloNetEval> = Vec::with_capacity(MAX_SOLO_TRUNK_BATCH);

    for chunk in jobs.chunks(MAX_SOLO_TRUNK_BATCH) {
        let mut slots = Vec::with_capacity(chunk.len());
        for (seed, act_seed) in chunk {
            slots.push(GameSlot::new(
                seed,
                config.clone(),
                cards.clone(),
                *act_seed,
            )?);
        }

        pending_slots.clear();
        batch_inputs.clear();
        batch_ks.clear();
        for (si, slot) in slots.iter_mut().enumerate() {
            if let Some((inp, k)) =
                slot.advance_until_eval(&rule_cache.rule_feat, search_cfg, &mut slot_actions[si])
            {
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
            net.evaluate_batch_shared_film_into(
                &batch_inputs,
                &act_slices,
                &rule_cache,
                &mut bws,
                &mut ws,
                &mut batch_evals,
            );

            let prev_slots = std::mem::take(&mut pending_slots);
            batch_inputs.clear();
            batch_ks.clear();
            for (si, ev) in prev_slots.into_iter().zip(batch_evals.drain(..)) {
                if let Some((inp, k)) = slots[si].deliver_eval(
                    ev,
                    &rule_cache.rule_feat,
                    search_cfg,
                    &mut slot_actions[si],
                ) {
                    pending_slots.push(si);
                    batch_inputs.push(inp);
                    batch_ks.push(k);
                }
            }
        }

        for slot in slots {
            all_results.push(slot.finish()?);
        }
    }

    Ok(all_results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::play_solo_game_with_net;
    use lablife_core::DeckGenerationConfig;
    use lablife_rules::types::default_canonical_deck;

    #[test]
    fn batched_cooperative_games_match_scalar_across_all_4_archetypes() {
        let (cards, _) =
            default_canonical_deck("solo-coop-parity", DeckGenerationConfig::default())
                .expect("deck");
        let net = SoloFastNet::deterministic_random(5511);
        let configs = [
            SoloConfig::other_you_baseline(),
            SoloConfig::shadow_hunt_baseline(),
            SoloConfig::usurpers_wake_baseline(),
            SoloConfig::patron_tour_baseline(),
        ];

        for search_cfg in [
            SoloGumbelConfig::policy_only(),
            SoloGumbelConfig::eval_az(8),
        ] {
            for cfg in &configs {
                let jobs: Vec<(String, u64)> = (0..4u32)
                    .map(|i| (format!("coop:{}:{i}", cfg.label), 1001 + u64::from(i) * 37))
                    .collect();
                let batched =
                    play_solo_games_with_net_batched(&jobs, cfg, &cards, &net, search_cfg)
                        .expect("batched games");
                assert_eq!(batched.len(), jobs.len());
                for ((seed, act_seed), b_res) in jobs.iter().zip(batched.iter()) {
                    let s_res = play_solo_game_with_net(
                        seed,
                        cfg.clone(),
                        cards.clone(),
                        &net,
                        search_cfg,
                        *act_seed,
                    )
                    .expect("scalar game");
                    assert_eq!(
                        b_res.won, s_res.won,
                        "won mismatch on {} seed={seed} sims={}",
                        cfg.label, search_cfg.sims
                    );
                    assert_eq!(
                        b_res.turns, s_res.turns,
                        "turns mismatch on {} seed={seed} sims={}",
                        cfg.label, search_cfg.sims
                    );
                    assert_eq!(
                        b_res.steps, s_res.steps,
                        "steps mismatch on {} seed={seed} sims={}",
                        cfg.label, search_cfg.sims
                    );
                    assert!(
                        (b_res.progress_norm - s_res.progress_norm).abs() < 1e-4,
                        "progress mismatch on {} seed={seed}",
                        cfg.label
                    );
                }
            }
        }
    }
}
