#![allow(clippy::needless_range_loop, clippy::too_many_arguments)]

use crate::encoder::{ACTION_DIM, MAX_PLAYERS, RULE_DIM, STATE_DIM};
use crate::fast_net::{
    ACTION_HIDDEN_DIM, FastNet, HIDDEN_DIM, MAX_LEAF_BATCH, MpRuleCache, RULE_HIDDEN_DIM,
    gelu_in_place,
};
use crate::fast_net_scratch::{
    ActionScratch, BatchScratch, FastNetScratch, rule_feat_eq, with_fast_net_scratch,
};

impl FastNet {
    fn finish_batch_heads(
        &self,
        b: usize,
        cur_a: bool,
        action_chunk: &[&[[f32; ACTION_DIM]]],
        player_count: usize,
        batch: &mut BatchScratch,
        action: &mut ActionScratch,
        results: &mut Vec<([f32; MAX_PLAYERS], Vec<f32>, Vec<f32>)>,
    ) {
        let h_final = if cur_a {
            &mut batch.ha[..b]
        } else {
            &mut batch.hb[..b]
        };
        for r in 0..b {
            self.trunk_ln.forward_in_place(&mut h_final[r]);
        }

        self.val_fc1
            .forward_batch::<HIDDEN_DIM, ACTION_HIDDEN_DIM>(h_final, &mut batch.vh[..b]);
        for r in 0..b {
            gelu_in_place(&mut batch.vh[r]);
        }
        self.val_fc2
            .forward_batch::<ACTION_HIDDEN_DIM, MAX_PLAYERS>(
                &batch.vh[..b],
                &mut batch.v_logits[..b],
            );
        self.state_to_act
            .forward_batch::<HIDDEN_DIM, ACTION_HIDDEN_DIM>(h_final, &mut batch.s_projs[..b]);

        for r in 0..b {
            let v_probs = Self::softmax_value(&batch.v_logits[r], player_count);
            let af = action_chunk[r];
            if af.is_empty() {
                results.push((v_probs, Vec::new(), Vec::new()));
            } else {
                let (raw_logits, priors) =
                    self.evaluate_actions_from_proj(&batch.s_projs[r], af, action);
                results.push((v_probs, raw_logits, priors));
            }
        }
    }

    fn run_batch_chunk_shared_film(
        &self,
        sf_chunk: &[[f32; STATE_DIM]],
        action_chunk: &[&[[f32; ACTION_DIM]]],
        player_count: usize,
        films: &[[f32; HIDDEN_DIM * 2]],
        batch: &mut BatchScratch,
        action: &mut ActionScratch,
        results: &mut Vec<([f32; MAX_PLAYERS], Vec<f32>, Vec<f32>)>,
    ) {
        let b = sf_chunk.len();
        self.in_fc
            .forward_batch::<STATE_DIM, HIDDEN_DIM>(sf_chunk, &mut batch.ha[..b]);
        for r in 0..b {
            self.in_ln.forward_in_place(&mut batch.ha[r]);
            gelu_in_place(&mut batch.ha[r]);
        }

        let mut cur_a = true;
        for (blk, film) in self.res_blocks.iter().zip(films.iter()) {
            if cur_a {
                blk.forward_batch_with_shared_film::<HIDDEN_DIM>(
                    b,
                    &batch.ha[..b],
                    film,
                    &mut batch.hb[..b],
                    &mut batch.s1[..b],
                    &mut batch.s2[..b],
                );
            } else {
                blk.forward_batch_with_shared_film::<HIDDEN_DIM>(
                    b,
                    &batch.hb[..b],
                    film,
                    &mut batch.ha[..b],
                    &mut batch.s1[..b],
                    &mut batch.s2[..b],
                );
            }
            cur_a = !cur_a;
        }
        self.finish_batch_heads(b, cur_a, action_chunk, player_count, batch, action, results);
    }

    fn run_batch_chunk_local_film(
        &self,
        sf_chunk: &[[f32; STATE_DIM]],
        action_chunk: &[&[[f32; ACTION_DIM]]],
        player_count: usize,
        batch: &mut BatchScratch,
        action: &mut ActionScratch,
        results: &mut Vec<([f32; MAX_PLAYERS], Vec<f32>, Vec<f32>)>,
    ) {
        let b = sf_chunk.len();
        self.in_fc
            .forward_batch::<STATE_DIM, HIDDEN_DIM>(sf_chunk, &mut batch.ha[..b]);
        for r in 0..b {
            self.in_ln.forward_in_place(&mut batch.ha[r]);
            gelu_in_place(&mut batch.ha[r]);
        }

        let mut cur_a = true;
        for (bi, blk) in self.res_blocks.iter().enumerate() {
            let film = &batch.local_films[bi];
            if cur_a {
                blk.forward_batch_with_shared_film::<HIDDEN_DIM>(
                    b,
                    &batch.ha[..b],
                    film,
                    &mut batch.hb[..b],
                    &mut batch.s1[..b],
                    &mut batch.s2[..b],
                );
            } else {
                blk.forward_batch_with_shared_film::<HIDDEN_DIM>(
                    b,
                    &batch.hb[..b],
                    film,
                    &mut batch.ha[..b],
                    &mut batch.s1[..b],
                    &mut batch.s2[..b],
                );
            }
            cur_a = !cur_a;
        }
        self.finish_batch_heads(b, cur_a, action_chunk, player_count, batch, action, results);
    }

    fn populate_local_films(&self, rule_feat: &[f32], batch: &mut BatchScratch) {
        batch.local_rule_feat.copy_from_slice(rule_feat);
        self.rule_fc
            .forward(&batch.local_rule_feat, &mut batch.local_rule_h);
        gelu_in_place(&mut batch.local_rule_h);
        if batch.local_films.len() < self.res_blocks.len() {
            batch
                .local_films
                .resize(self.res_blocks.len(), [0.0f32; HIDDEN_DIM * 2]);
        }
        for (blk, film) in self.res_blocks.iter().zip(batch.local_films.iter_mut()) {
            blk.film_fc.forward(&batch.local_rule_h, film);
        }
    }

    fn run_batch_chunk_heterogeneous(
        &self,
        sf_chunk: &[[f32; STATE_DIM]],
        action_chunk: &[&[[f32; ACTION_DIM]]],
        player_count: usize,
        batch: &mut BatchScratch,
        action: &mut ActionScratch,
        results: &mut Vec<([f32; MAX_PLAYERS], Vec<f32>, Vec<f32>)>,
    ) {
        let b = sf_chunk.len();
        for r in 0..b {
            batch.rule_in[r].copy_from_slice(&sf_chunk[r][0..RULE_DIM]);
        }
        self.rule_fc.forward_batch::<RULE_DIM, RULE_HIDDEN_DIM>(
            &batch.rule_in[..b],
            &mut batch.rule_embs[..b],
        );
        for r in 0..b {
            gelu_in_place(&mut batch.rule_embs[r]);
        }

        self.in_fc
            .forward_batch::<STATE_DIM, HIDDEN_DIM>(sf_chunk, &mut batch.ha[..b]);
        for r in 0..b {
            self.in_ln.forward_in_place(&mut batch.ha[r]);
            gelu_in_place(&mut batch.ha[r]);
        }

        let mut cur_a = true;
        for blk in &self.res_blocks {
            if cur_a {
                blk.forward_batch::<HIDDEN_DIM, RULE_HIDDEN_DIM, { HIDDEN_DIM * 2 }>(
                    b,
                    &batch.ha[..b],
                    &batch.rule_embs[..b],
                    &mut batch.hb[..b],
                    &mut batch.s1[..b],
                    &mut batch.s2[..b],
                    &mut batch.films[..b],
                );
            } else {
                blk.forward_batch::<HIDDEN_DIM, RULE_HIDDEN_DIM, { HIDDEN_DIM * 2 }>(
                    b,
                    &batch.hb[..b],
                    &batch.rule_embs[..b],
                    &mut batch.ha[..b],
                    &mut batch.s1[..b],
                    &mut batch.s2[..b],
                    &mut batch.films[..b],
                );
            }
            cur_a = !cur_a;
        }
        self.finish_batch_heads(b, cur_a, action_chunk, player_count, batch, action, results);
    }

    /// Batched MCTS leaf evaluation with an optional precomputed `MpRuleCache`.
    /// Shares a single `MpRuleCache` across consecutive or all rows with identical `rule_feat`
    /// (100% of single-game / MCTS batches), falling back to per-row `FiLM` on heterogeneous chunks.
    pub fn evaluate_batch_with_rule_cache(
        &self,
        state_feats: &[[f32; STATE_DIM]],
        action_slices: &[&[[f32; ACTION_DIM]]],
        player_count: usize,
        rule_cache: Option<&MpRuleCache>,
    ) -> Vec<([f32; MAX_PLAYERS], Vec<f32>, Vec<f32>)> {
        debug_assert_eq!(state_feats.len(), action_slices.len());
        let total = state_feats.len();
        if total == 0 {
            return Vec::new();
        }
        if total == 1 {
            return vec![with_fast_net_scratch(|scratch| {
                let FastNetScratch { single, action, .. } = scratch;
                self.evaluate_single_in_scratch(
                    &state_feats[0],
                    action_slices[0],
                    player_count,
                    rule_cache,
                    single,
                    action,
                )
            })];
        }

        let valid_ext = rule_cache.filter(|c| c.films.len() == self.res_blocks.len());
        with_fast_net_scratch(|scratch| {
            let FastNetScratch {
                single,
                batch,
                action,
            } = scratch;
            let mut results = Vec::with_capacity(total);
            let mut local_ready = false;
            let mut offset = 0usize;
            while offset < total {
                let max_b = (total - offset).min(MAX_LEAF_BATCH);
                let first_rule = &state_feats[offset][0..RULE_DIM];
                let mut same_run = 1usize;
                while same_run < max_b
                    && rule_feat_eq(&state_feats[offset + same_run][0..RULE_DIM], first_rule)
                {
                    same_run += 1;
                }

                if same_run >= 2 {
                    let sf_chunk = &state_feats[offset..offset + same_run];
                    let act_chunk = &action_slices[offset..offset + same_run];
                    if let Some(ext) = valid_ext.filter(|c| c.matches_rule_feat(first_rule)) {
                        self.run_batch_chunk_shared_film(
                            sf_chunk,
                            act_chunk,
                            player_count,
                            &ext.films,
                            batch,
                            action,
                            &mut results,
                        );
                    } else {
                        if !(local_ready && rule_feat_eq(&batch.local_rule_feat, first_rule)) {
                            self.populate_local_films(first_rule, batch);
                            local_ready = true;
                        }
                        self.run_batch_chunk_local_film(
                            sf_chunk,
                            act_chunk,
                            player_count,
                            batch,
                            action,
                            &mut results,
                        );
                    }
                    offset += same_run;
                } else if max_b == 1 {
                    let ext_match = valid_ext.filter(|c| c.matches_rule_feat(first_rule));
                    if ext_match.is_none()
                        && local_ready
                        && rule_feat_eq(&batch.local_rule_feat, first_rule)
                    {
                        self.run_batch_chunk_local_film(
                            &state_feats[offset..=offset],
                            &action_slices[offset..=offset],
                            player_count,
                            batch,
                            action,
                            &mut results,
                        );
                    } else {
                        results.push(self.evaluate_single_in_scratch(
                            &state_feats[offset],
                            action_slices[offset],
                            player_count,
                            ext_match,
                            single,
                            action,
                        ));
                    }
                    offset += 1;
                } else {
                    // Heterogeneous rows: batch until right before any >=2 run of identical rules.
                    let mut het = 1usize;
                    while het < max_b {
                        if het + 1 < max_b
                            && rule_feat_eq(
                                &state_feats[offset + het][0..RULE_DIM],
                                &state_feats[offset + het + 1][0..RULE_DIM],
                            )
                        {
                            break;
                        }
                        het += 1;
                    }
                    if het == 1 {
                        let ext_match = valid_ext.filter(|c| c.matches_rule_feat(first_rule));
                        results.push(self.evaluate_single_in_scratch(
                            &state_feats[offset],
                            action_slices[offset],
                            player_count,
                            ext_match,
                            single,
                            action,
                        ));
                    } else {
                        self.run_batch_chunk_heterogeneous(
                            &state_feats[offset..offset + het],
                            &action_slices[offset..offset + het],
                            player_count,
                            batch,
                            action,
                            &mut results,
                        );
                    }
                    offset += het;
                }
            }
            results
        })
    }

    /// Batched MCTS leaf evaluation running the `6×512` `FiLM`-`ResNet` trunk, value head,
    /// and `state_to_act` across up to `MAX_LEAF_BATCH` leaves per batched GEMM call.
    pub fn evaluate_batch(
        &self,
        state_feats: &[[f32; STATE_DIM]],
        action_slices: &[&[[f32; ACTION_DIM]]],
        player_count: usize,
    ) -> Vec<([f32; MAX_PLAYERS], Vec<f32>, Vec<f32>)> {
        self.evaluate_batch_with_rule_cache(state_feats, action_slices, player_count, None)
    }
}
