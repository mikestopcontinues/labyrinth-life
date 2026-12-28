#![allow(clippy::needless_range_loop)]

use crate::encoder::{ACTION_DIM, INPUT_DIM, MAX_CANDIDATE_ACTIONS, RULE_DIM};
use crate::fast_net::{
    SOLO_ACTION_HIDDEN_DIM, SOLO_ATTN_HEAD_DIM, SOLO_ATTN_HEADS, SOLO_HIDDEN_DIM,
    SOLO_NUM_RES_BLOCKS, SOLO_RULE_HIDDEN_DIM, SoloFastNet, SoloFastWorkspace, SoloNetEval,
    SoloRuleCache, fast_gelu, fast_sigmoid, gelu_in_place,
};
pub use crate::fast_net_scratch::{MAX_SOLO_TRUNK_BATCH, SoloFastBatchWorkspace};
use crate::fast_net_scratch::MAX_BATCH_TOKENS;
use lablife_nn::{axpy_32, dot_f32, softmax_in_place};

#[inline]
fn rule_feat_eq(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.to_bits() == y.to_bits())
}

impl SoloFastNet {
    /// Evaluates the `3×256` `FiLM`-conditioned `ResNet` trunk, dual value head, and optional
    /// `state_to_act` projection across `b <= MAX_SOLO_TRUNK_BATCH` states sharing `rule_cache`
    /// via batched `sgemm_batch` (`FastResBlock::forward_batch_with_shared_film`).
    pub fn eval_trunk_batch(
        &self,
        inputs: &[[f32; INPUT_DIM]],
        rule_cache: &SoloRuleCache,
        need_policy_proj: bool,
        bws: &mut SoloFastBatchWorkspace,
    ) {
        let b = inputs.len();
        assert!(b <= MAX_SOLO_TRUNK_BATCH);
        if b == 0 {
            return;
        }
        self.in_fc
            .forward_batch::<INPUT_DIM, SOLO_HIDDEN_DIM>(inputs, &mut bws.ha[..b]);
        for r in 0..b {
            self.in_ln.forward_in_place(&mut bws.ha[r]);
            gelu_in_place(&mut bws.ha[r]);
        }

        let mut cur_a = true;
        for (bi, blk) in self.res_blocks.iter().enumerate().take(SOLO_NUM_RES_BLOCKS) {
            let film = &rule_cache.block_films[bi];
            if cur_a {
                blk.forward_batch_with_shared_film::<SOLO_HIDDEN_DIM>(
                    b,
                    &bws.ha[..b],
                    film,
                    &mut bws.hb[..b],
                    &mut bws.s1[..b],
                    &mut bws.s2[..b],
                );
            } else {
                blk.forward_batch_with_shared_film::<SOLO_HIDDEN_DIM>(
                    b,
                    &bws.hb[..b],
                    film,
                    &mut bws.ha[..b],
                    &mut bws.s1[..b],
                    &mut bws.s2[..b],
                );
            }
            cur_a = !cur_a;
        }

        self.finish_trunk_heads(b, cur_a, need_policy_proj, bws);
    }

    fn eval_trunk_batch_heterogeneous(
        &self,
        inputs: &[[f32; INPUT_DIM]],
        need_policy_proj: bool,
        bws: &mut SoloFastBatchWorkspace,
    ) {
        let b = inputs.len();
        assert!(b <= MAX_SOLO_TRUNK_BATCH);
        if b == 0 {
            return;
        }
        for r in 0..b {
            bws.rule_in[r].copy_from_slice(&inputs[r][0..RULE_DIM]);
        }
        self.rule_fc1
            .forward_batch::<RULE_DIM, SOLO_RULE_HIDDEN_DIM>(&bws.rule_in[..b], &mut bws.rule_h1[..b]);
        for r in 0..b {
            gelu_in_place(&mut bws.rule_h1[r]);
        }
        self.rule_fc2
            .forward_batch::<SOLO_RULE_HIDDEN_DIM, SOLO_RULE_HIDDEN_DIM>(
                &bws.rule_h1[..b],
                &mut bws.rule_emb[..b],
            );
        for r in 0..b {
            gelu_in_place(&mut bws.rule_emb[r]);
        }
        if need_policy_proj {
            self.act_film_fc
                .forward_batch::<SOLO_RULE_HIDDEN_DIM, { SOLO_ACTION_HIDDEN_DIM * 2 }>(
                    &bws.rule_emb[..b],
                    &mut bws.act_films[..b],
                );
        }

        self.in_fc
            .forward_batch::<INPUT_DIM, SOLO_HIDDEN_DIM>(inputs, &mut bws.ha[..b]);
        for r in 0..b {
            self.in_ln.forward_in_place(&mut bws.ha[r]);
            gelu_in_place(&mut bws.ha[r]);
        }

        let mut cur_a = true;
        for blk in self.res_blocks.iter().take(SOLO_NUM_RES_BLOCKS) {
            if cur_a {
                blk.forward_batch::<SOLO_HIDDEN_DIM, SOLO_RULE_HIDDEN_DIM, { SOLO_HIDDEN_DIM * 2 }>(
                    b,
                    &bws.ha[..b],
                    &bws.rule_emb[..b],
                    &mut bws.hb[..b],
                    &mut bws.s1[..b],
                    &mut bws.s2[..b],
                    &mut bws.block_films[..b],
                );
            } else {
                blk.forward_batch::<SOLO_HIDDEN_DIM, SOLO_RULE_HIDDEN_DIM, { SOLO_HIDDEN_DIM * 2 }>(
                    b,
                    &bws.hb[..b],
                    &bws.rule_emb[..b],
                    &mut bws.ha[..b],
                    &mut bws.s1[..b],
                    &mut bws.s2[..b],
                    &mut bws.block_films[..b],
                );
            }
            cur_a = !cur_a;
        }

        self.finish_trunk_heads(b, cur_a, need_policy_proj, bws);
    }

    fn finish_trunk_heads(
        &self,
        b: usize,
        cur_a: bool,
        need_policy_proj: bool,
        bws: &mut SoloFastBatchWorkspace,
    ) {
        let h_final = if cur_a {
            &mut bws.ha[..b]
        } else {
            &mut bws.hb[..b]
        };
        for r in 0..b {
            self.trunk_ln.forward_in_place(&mut h_final[r]);
        }
        self.val_fc1
            .forward_batch::<SOLO_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM>(h_final, &mut bws.vh[..b]);
        for r in 0..b {
            gelu_in_place(&mut bws.vh[r]);
        }
        self.val_fc2
            .forward_batch::<SOLO_ACTION_HIDDEN_DIM, 2>(&bws.vh[..b], &mut bws.v_raw[..b]);
        if need_policy_proj {
            self.state_to_act
                .forward_batch::<SOLO_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM>(
                    h_final,
                    &mut bws.s_proj[..b],
                );
        }
        for r in 0..b {
            bws.val_out[r] = (bws.v_raw[r][0].tanh(), fast_sigmoid(bws.v_raw[r][1]));
        }
    }

    /// Evaluates the Action-Set policy head across `b` states (`0..b`) by concatenating their
    /// action tokens into batched GEMM sub-chunks (<= `MAX_BATCH_TOKENS`), running only the
    /// `k_r x k_r` multi-head self-attention per state!
    fn finish_policy_batch(
        &self,
        b: usize,
        action_slices: &[&[[f32; ACTION_DIM]]],
        shared_act_film: Option<&[f32; SOLO_ACTION_HIDDEN_DIM * 2]>,
        bws: &mut SoloFastBatchWorkspace,
        out: &mut Vec<SoloNetEval>,
    ) {
        let mut r_start = 0usize;
        while r_start < b {
            let mut r_end = r_start;
            let mut total_k = 0usize;
            let mut ranges = [(0usize, 0usize); MAX_SOLO_TRUNK_BATCH];
            while r_end < b {
                let k = action_slices[r_end].len().min(MAX_CANDIDATE_ACTIONS);
                if total_k > 0 && total_k + k > MAX_BATCH_TOKENS {
                    break;
                }
                ranges[r_end] = (total_k, k);
                if k > 0 {
                    bws.flat_actions[total_k..total_k + k]
                        .copy_from_slice(&action_slices[r_end][..k]);
                    total_k += k;
                }
                r_end += 1;
            }

            if total_k == 0 {
                for r in r_start..r_end {
                    let (val_z, val_pwin) = bws.val_out[r];
                    out.push(SoloNetEval {
                        val_z,
                        val_pwin,
                        logits: Vec::new(),
                        priors: Vec::new(),
                    });
                }
                r_start = r_end;
                continue;
            }

            self.act_fc1
                .forward_batch::<ACTION_DIM, SOLO_ACTION_HIDDEN_DIM>(
                    &bws.flat_actions[..total_k],
                    &mut bws.tokens[..total_k],
                );
            let skip_b = self.act_skip.b[0];
            let skip_w = &self.act_skip.w_t;
            for r in r_start..r_end {
                let (off, k) = ranges[r];
                if k == 0 {
                    continue;
                }
                let s_proj = &bws.s_proj[r];
                let act_film = shared_act_film.unwrap_or(&bws.act_films[r]);
                for t in off..off + k {
                    bws.skip_logits[t] = skip_b + dot_f32(skip_w, &bws.flat_actions[t]);
                    self.act_ln1.forward_in_place(&mut bws.tokens[t]);
                    for j in 0..SOLO_ACTION_HIDDEN_DIM {
                        let a_mod = bws.tokens[t][j] * (1.0 + act_film[j])
                            + act_film[SOLO_ACTION_HIDDEN_DIM + j];
                        bws.tokens[t][j] = fast_gelu(s_proj[j] + a_mod);
                    }
                    self.attn_ln
                        .forward_to(&bws.tokens[t], &mut bws.ln_tokens[t]);
                }
            }

            self.attn_qkv
                .forward_batch::<SOLO_ACTION_HIDDEN_DIM, { SOLO_ACTION_HIDDEN_DIM * 3 }>(
                    &bws.ln_tokens[..total_k],
                    &mut bws.qkv_buf[..total_k],
                );

            let inv_sqrt_d = 1.0 / (SOLO_ATTN_HEAD_DIM as f32).sqrt();
            for r in r_start..r_end {
                let (off, k) = ranges[r];
                if k == 0 {
                    continue;
                }
                let qkv = &bws.qkv_buf[off..off + k];
                let attn_c = &mut bws.attn_concat[off..off + k];
                for i in 0..k {
                    attn_c[i].fill(0.0);
                    for h in 0..SOLO_ATTN_HEADS {
                        let h_off = h * SOLO_ATTN_HEAD_DIM;
                        let q = &qkv[i][h_off..h_off + SOLO_ATTN_HEAD_DIM];
                        for j in 0..k {
                            let k_vec = &qkv[j][SOLO_ACTION_HIDDEN_DIM + h_off
                                ..SOLO_ACTION_HIDDEN_DIM + h_off + SOLO_ATTN_HEAD_DIM];
                            bws.scores[j] = dot_f32(q, k_vec) * inv_sqrt_d;
                        }
                        softmax_in_place(&mut bws.scores[..k]);
                        let out_slice = &mut attn_c[i][h_off..h_off + SOLO_ATTN_HEAD_DIM];
                        for j in 0..k {
                            let v_vec = &qkv[j][2 * SOLO_ACTION_HIDDEN_DIM + h_off
                                ..2 * SOLO_ACTION_HIDDEN_DIM + h_off + SOLO_ATTN_HEAD_DIM];
                            axpy_32(out_slice, v_vec, bws.scores[j]);
                        }
                    }
                }
            }

            self.attn_out
                .forward_batch::<SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM>(
                    &bws.attn_concat[..total_k],
                    &mut bws.attn_proj[..total_k],
                );
            for t in 0..total_k {
                for d in 0..SOLO_ACTION_HIDDEN_DIM {
                    bws.tokens[t][d] += bws.attn_proj[t][d];
                }
                self.act_ffn_ln
                    .forward_to(&bws.tokens[t], &mut bws.ln_tokens[t]);
            }

            self.act_ffn1
                .forward_batch::<SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM>(
                    &bws.ln_tokens[..total_k],
                    &mut bws.ffn_h[..total_k],
                );
            for t in 0..total_k {
                gelu_in_place(&mut bws.ffn_h[t]);
            }
            self.act_ffn2
                .forward_batch::<SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM>(
                    &bws.ffn_h[..total_k],
                    &mut bws.attn_proj[..total_k],
                );
            for t in 0..total_k {
                for d in 0..SOLO_ACTION_HIDDEN_DIM {
                    bws.tokens[t][d] += bws.attn_proj[t][d];
                }
            }

            self.act_score
                .forward_batch::<SOLO_ACTION_HIDDEN_DIM, 64>(
                    &bws.tokens[..total_k],
                    &mut bws.score_h[..total_k],
                );
            let act_out_b = self.act_out.b[0];
            let act_out_w = &self.act_out.w_t;
            for r in r_start..r_end {
                let (val_z, val_pwin) = bws.val_out[r];
                let (off, k) = ranges[r];
                if k == 0 {
                    out.push(SoloNetEval {
                        val_z,
                        val_pwin,
                        logits: Vec::new(),
                        priors: Vec::new(),
                    });
                    continue;
                }
                let mut logits = Vec::with_capacity(k);
                for t in off..off + k {
                    gelu_in_place(&mut bws.score_h[t]);
                    logits.push(bws.skip_logits[t] + act_out_b + dot_f32(act_out_w, &bws.score_h[t]));
                }
                let mut priors = logits.clone();
                softmax_in_place(&mut priors);
                out.push(SoloNetEval {
                    val_z,
                    val_pwin,
                    logits,
                    priors,
                });
            }

            r_start = r_end;
        }
    }

    /// Evaluates a same-ruleset batch of states (sharing `rule_cache`) into `out`, running
    /// batched `sgemm_batch` across both the `3×256` trunk and concatenated action-token projections.
    pub fn evaluate_batch_shared_film_into(
        &self,
        inputs: &[[f32; INPUT_DIM]],
        action_slices: &[&[[f32; ACTION_DIM]]],
        rule_cache: &SoloRuleCache,
        bws: &mut SoloFastBatchWorkspace,
        ws: &mut SoloFastWorkspace,
        out: &mut Vec<SoloNetEval>,
    ) {
        debug_assert_eq!(inputs.len(), action_slices.len());
        out.clear();
        let total = inputs.len();
        if total == 0 {
            return;
        }
        if total == 1 {
            out.push(self.evaluate_with_rule_cache_ws(&inputs[0], action_slices[0], rule_cache, ws));
            return;
        }
        let mut offset = 0usize;
        while offset < total {
            let b = (total - offset).min(MAX_SOLO_TRUNK_BATCH);
            let in_chunk = &inputs[offset..offset + b];
            let act_chunk = &action_slices[offset..offset + b];
            let need_pol = act_chunk.iter().any(|s| !s.is_empty());
            self.eval_trunk_batch(in_chunk, rule_cache, need_pol, bws);
            self.finish_policy_batch(b, act_chunk, Some(&rule_cache.act_film), bws, out);
            offset += b;
        }
    }

    /// Evaluates an arbitrary batch of states (homogeneous or mixed rulesets) into `out`.
    /// Contiguous same-rule runs automatically share one cached `SoloRuleCache` and execute
    /// `FastResBlock::forward_batch_with_shared_film`, while mixed runs use batched `FiLM`.
    pub fn evaluate_batch_with_ws(
        &self,
        inputs: &[[f32; INPUT_DIM]],
        action_slices: &[&[[f32; ACTION_DIM]]],
        bws: &mut SoloFastBatchWorkspace,
        ws: &mut SoloFastWorkspace,
        out: &mut Vec<SoloNetEval>,
    ) {
        debug_assert_eq!(inputs.len(), action_slices.len());
        out.clear();
        let total = inputs.len();
        if total == 0 {
            return;
        }
        let mut offset = 0usize;
        while offset < total {
            let max_b = (total - offset).min(MAX_SOLO_TRUNK_BATCH);
            let first_rule = &inputs[offset][0..RULE_DIM];
            let mut same_run = 1usize;
            while same_run < max_b
                && rule_feat_eq(&inputs[offset + same_run][0..RULE_DIM], first_rule)
            {
                same_run += 1;
            }
            if same_run >= 2 || max_b == 1 {
                let cache_hit = bws
                    .local_rule_cache
                    .as_ref()
                    .is_some_and(|c| rule_feat_eq(&c.rule_feat, first_rule));
                if !cache_hit {
                    let mut rf = [0.0f32; RULE_DIM];
                    rf.copy_from_slice(first_rule);
                    bws.local_rule_cache = Some(self.prepare_rule_cache(&rf));
                }
                let rc = bws.local_rule_cache.take().unwrap_or_else(|| {
                    let mut rf = [0.0f32; RULE_DIM];
                    rf.copy_from_slice(first_rule);
                    self.prepare_rule_cache(&rf)
                });
                let in_chunk = &inputs[offset..offset + same_run];
                let act_chunk = &action_slices[offset..offset + same_run];
                if same_run == 1 {
                    out.push(self.evaluate_with_rule_cache_ws(&in_chunk[0], act_chunk[0], &rc, ws));
                } else {
                    let need_pol = act_chunk.iter().any(|s| !s.is_empty());
                    self.eval_trunk_batch(in_chunk, &rc, need_pol, bws);
                    self.finish_policy_batch(same_run, act_chunk, Some(&rc.act_film), bws, out);
                }
                bws.local_rule_cache = Some(rc);
                offset += same_run;
            } else {
                let mut het = 1usize;
                while het < max_b {
                    if het + 1 < max_b
                        && rule_feat_eq(
                            &inputs[offset + het][0..RULE_DIM],
                            &inputs[offset + het + 1][0..RULE_DIM],
                        )
                    {
                        break;
                    }
                    het += 1;
                }
                let in_chunk = &inputs[offset..offset + het];
                let act_chunk = &action_slices[offset..offset + het];
                let need_pol = act_chunk.iter().any(|s| !s.is_empty());
                self.eval_trunk_batch_heterogeneous(in_chunk, need_pol, bws);
                self.finish_policy_batch(het, act_chunk, None, bws, out);
                offset += het;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batched_solo_fast_net_matches_scalar_within_fp32_gemm_tolerance() {
        let net = SoloFastNet::deterministic_random(7331);
        let mut inputs = Vec::with_capacity(20);
        let mut actions_owned: Vec<Vec<[f32; ACTION_DIM]>> = Vec::with_capacity(20);
        for i in 0..20usize {
            let mut inp = [0.0f32; INPUT_DIM];
            let rule_slot = if i < 9 {
                0
            } else if i < 14 {
                i
            } else {
                1
            };
            inp[rule_slot % RULE_DIM] = 1.0;
            inp[RULE_DIM + (i * 7) % 128] = 0.75;
            inp[RULE_DIM + (i * 13 + 3) % 128] = -0.35;
            inputs.push(inp);

            // Include large-K (48) so MAX_BATCH_TOKENS sub-chunk splitting is also exercised!
            let k = if i % 5 == 0 {
                0
            } else if i == 3 || i == 4 || i == 6 || i == 7 || i == 8 || i == 11 {
                48
            } else {
                (i % 7) + 2
            };
            let mut acts = Vec::with_capacity(k);
            for a in 0..k {
                let mut af = [0.0f32; ACTION_DIM];
                af[(i + a * 5) % ACTION_DIM] = 1.0;
                af[(i * 3 + a) % ACTION_DIM] = -0.5;
                acts.push(af);
            }
            actions_owned.push(acts);
        }
        let action_slices: Vec<&[[f32; ACTION_DIM]]> =
            actions_owned.iter().map(Vec::as_slice).collect();

        let mut bws = SoloFastBatchWorkspace::new();
        let mut ws = SoloFastWorkspace::new();
        let mut batch_out = Vec::new();
        net.evaluate_batch_with_ws(&inputs, &action_slices, &mut bws, &mut ws, &mut batch_out);
        assert_eq!(batch_out.len(), inputs.len());

        for i in 0..inputs.len() {
            let scalar = net.evaluate_with_logits(&inputs[i], action_slices[i]);
            assert!(
                (batch_out[i].val_z - scalar.val_z).abs() < 1e-5,
                "row {i} val_z diff: {} vs {}",
                batch_out[i].val_z,
                scalar.val_z
            );
            assert!(
                (batch_out[i].val_pwin - scalar.val_pwin).abs() < 1e-5,
                "row {i} val_pwin diff: {} vs {}",
                batch_out[i].val_pwin,
                scalar.val_pwin
            );
            assert_eq!(batch_out[i].logits.len(), scalar.logits.len());
            for (a, (&bl, &sl)) in batch_out[i]
                .logits
                .iter()
                .zip(scalar.logits.iter())
                .enumerate()
            {
                assert!(
                    (bl - sl).abs() < 1e-5,
                    "row {i} logit[{a}] diff: {bl} vs {sl}"
                );
            }
        }

        let mut rf0 = [0.0f32; RULE_DIM];
        rf0.copy_from_slice(&inputs[0][0..RULE_DIM]);
        let rc0 = net.prepare_rule_cache(&rf0);
        let mut shared_out = Vec::new();
        net.evaluate_batch_shared_film_into(
            &inputs[..9],
            &action_slices[..9],
            &rc0,
            &mut bws,
            &mut ws,
            &mut shared_out,
        );
        assert_eq!(shared_out.len(), 9);
        for i in 0..9 {
            let scalar = net.evaluate_with_logits(&inputs[i], action_slices[i]);
            assert!((shared_out[i].val_z - scalar.val_z).abs() < 1e-5);
            assert!((shared_out[i].val_pwin - scalar.val_pwin).abs() < 1e-5);
        }
    }
}
