use anyhow::{Result, anyhow, bail};
use burn::config::Config;
use burn::module::Module;
use burn::nn::{
    Dropout, DropoutConfig, Initializer, LayerNorm, LayerNormConfig, Linear, LinearConfig,
};
use burn::prelude::*;
use burn::tensor::activation::{gelu, log_softmax, sigmoid, softmax, tanh};
use lablife_solo_ai::{
    ACTION_DIM, FastActionSetBlock, INPUT_DIM, RULE_DIM, SOLO_ACTION_HIDDEN_DIM, SOLO_ATTN_HEADS,
    SOLO_HIDDEN_DIM, SOLO_NUM_RES_BLOCKS, SOLO_RULE_HIDDEN_DIM, SoloFastLayerNorm, SoloFastLinear,
    SoloFastNet, SoloFastResBlock,
};

#[derive(Config, Debug)]
pub struct SoloNetConfig {
    #[config(default = "RULE_DIM")]
    pub rule_dim: usize,
    #[config(default = "SOLO_RULE_HIDDEN_DIM")]
    pub rule_hidden_dim: usize,
    #[config(default = "INPUT_DIM")]
    pub input_dim: usize,
    #[config(default = "ACTION_DIM")]
    pub action_dim: usize,
    #[config(default = "SOLO_HIDDEN_DIM")]
    pub hidden_dim: usize,
    #[config(default = "SOLO_ACTION_HIDDEN_DIM")]
    pub action_hidden_dim: usize,
    #[config(default = "SOLO_NUM_RES_BLOCKS")]
    pub num_res_blocks: usize,
}

/// Pre-LN Residual Block with AdaLN-Zero `FiLM` Rule Conditioning.
#[derive(Module, Debug)]
pub struct SoloResBlock {
    ln1: LayerNorm,
    fc1: Linear,
    ln2: LayerNorm,
    film_fc: Linear,
    fc2: Linear,
    dropout: Dropout,
}

impl SoloResBlock {
    pub fn new(dim: usize, rule_hidden_dim: usize, device: &Device) -> Self {
        Self {
            ln1: LayerNormConfig::new(dim).init(device),
            fc1: LinearConfig::new(dim, dim).init(device),
            ln2: LayerNormConfig::new(dim).init(device),
            film_fc: LinearConfig::new(rule_hidden_dim, dim * 2)
                .with_initializer(Initializer::Zeros)
                .init(device),
            fc2: LinearConfig::new(dim, dim).init(device),
            dropout: DropoutConfig::new(0.10).init(),
        }
    }

    pub fn forward(&self, x: Tensor<2>, rule_emb: Tensor<2>, apply_dropout: bool) -> Tensor<2> {
        let [b, d] = x.dims();
        let h = self.ln1.forward(x.clone());
        let h = self.ln2.forward(self.fc1.forward(h));
        let film = self.film_fc.forward(rule_emb);
        let gamma = film.clone().slice([0..b, 0..d]);
        let beta = film.slice([0..b, d..(2 * d)]);
        let h = gelu(h * (gamma + 1.0) + beta);
        let out = self.fc2.forward(h);
        let out = if apply_dropout {
            self.dropout.forward(out)
        } else {
            out
        };
        out + x
    }
}

/// Burn `0.22.1` `3×256` Solo `FiLM`-Conditioned Pre-LN `ResNet` with:
/// - 2-layer Rule MLP (`64 -> 64 -> 64`) for `(archetype × sub-rule)` conjunctions
/// - AdaLN-Zero Action-FiLM (`act_film_fc: 64 -> 256`) resolving cross-archetype action overloading
/// - 4-Head Action-Set Self-Attention (`-1e4` mask) + `Dropout(0.10)`
/// - Direct Linear Action Residual Skip (`act_skip: 112 -> 1`)
/// - Shared Dual 1P Value Head (`val_z = tanh`, `pwin_logit -> sigmoid`)
/// - Training-only auxiliary heads (`aux_prog`, `aux_turns`; zero cost in `LLNN` / WASM)
#[derive(Module, Debug)]
pub struct SoloNet {
    rule_fc1: Linear,
    rule_fc2: Linear,
    in_fc: Linear,
    in_ln: LayerNorm,
    res_blocks: Vec<SoloResBlock>,
    trunk_ln: LayerNorm,
    val_fc1: Linear,
    val_dropout: Dropout,
    val_fc2: Linear,
    state_to_act: Linear,
    act_fc1: Linear,
    act_ln1: LayerNorm,
    act_film_fc: Linear,
    attn_ln: LayerNorm,
    attn_qkv: Linear,
    attn_out: Linear,
    attn_dropout: Dropout,
    act_ffn_ln: LayerNorm,
    act_ffn1: Linear,
    act_ffn2: Linear,
    ffn_dropout: Dropout,
    act_score: Linear,
    act_out: Linear,
    act_skip: Linear,
    // Training-only aux heads
    aux_prog_fc1: Linear,
    aux_prog_fc2: Linear,
    aux_turns_fc1: Linear,
    aux_turns_fc2: Linear,
}

impl SoloNet {
    pub fn new(config: &SoloNetConfig, device: &Device) -> Self {
        let d = config.hidden_dim;
        let rd = config.rule_hidden_dim;
        let ad = config.action_hidden_dim;
        let mut res_blocks = Vec::with_capacity(config.num_res_blocks);
        for _ in 0..config.num_res_blocks {
            res_blocks.push(SoloResBlock::new(d, rd, device));
        }
        Self {
            rule_fc1: LinearConfig::new(config.rule_dim, rd).init(device),
            rule_fc2: LinearConfig::new(rd, rd).init(device),
            in_fc: LinearConfig::new(config.input_dim, d).init(device),
            in_ln: LayerNormConfig::new(d).init(device),
            res_blocks,
            trunk_ln: LayerNormConfig::new(d).init(device),
            val_fc1: LinearConfig::new(d, ad).init(device),
            val_dropout: DropoutConfig::new(0.25).init(),
            val_fc2: LinearConfig::new(ad, 2).init(device),
            state_to_act: LinearConfig::new(d, ad).init(device),
            act_fc1: LinearConfig::new(config.action_dim, ad).init(device),
            act_ln1: LayerNormConfig::new(ad).init(device),
            // Small-normal init (`solo-v7` `[CRITICAL-4]`) so `rule_fc` receives policy gradients from Step 1!
            act_film_fc: LinearConfig::new(rd, ad * 2)
                .with_initializer(Initializer::Normal {
                    mean: 0.0,
                    std: 0.02,
                })
                .init(device),
            attn_ln: LayerNormConfig::new(ad).init(device),
            attn_qkv: LinearConfig::new(ad, ad * 3).init(device),
            attn_out: LinearConfig::new(ad, ad).init(device),
            attn_dropout: DropoutConfig::new(0.10).init(),
            act_ffn_ln: LayerNormConfig::new(ad).init(device),
            act_ffn1: LinearConfig::new(ad, ad).init(device),
            act_ffn2: LinearConfig::new(ad, ad).init(device),
            ffn_dropout: DropoutConfig::new(0.10).init(),
            act_score: LinearConfig::new(ad, 64).init(device),
            act_out: LinearConfig::new(64, 1).init(device),
            act_skip: LinearConfig::new(config.action_dim, 1).init(device),
            aux_prog_fc1: LinearConfig::new(d, 64).init(device),
            aux_prog_fc2: LinearConfig::new(64, 1).init(device),
            aux_turns_fc1: LinearConfig::new(d, 64).init(device),
            aux_turns_fc2: LinearConfig::new(64, 1).init(device),
        }
    }

    fn trunk(&self, inputs: Tensor<2>, apply_dropout: bool) -> (Tensor<2>, Tensor<2>) {
        let [batch, _] = inputs.dims();
        let rule_in = inputs.clone().slice([0..batch, 0..RULE_DIM]);
        let r1 = gelu(self.rule_fc1.forward(rule_in));
        let rule_emb = gelu(self.rule_fc2.forward(r1));
        let mut h = gelu(self.in_ln.forward(self.in_fc.forward(inputs)));
        for blk in &self.res_blocks {
            h = blk.forward(h, rule_emb.clone(), apply_dropout);
        }
        (self.trunk_ln.forward(h), rule_emb)
    }

    fn action_logits(
        &self,
        h: Tensor<2>,
        rule_emb: Tensor<2>,
        actions: Tensor<3>,
        action_mask: Tensor<2>,
        apply_dropout: bool,
    ) -> Tensor<2> {
        let [batch, k, _] = actions.dims();
        let [_, ad] = self.act_fc1.weight.dims();
        let hd = ad / SOLO_ATTN_HEADS;

        let skip_logits = self.act_skip.forward(actions.clone()).reshape([batch, k]);
        let s_proj = self.state_to_act.forward(h).unsqueeze_dim::<3>(1);
        let a_proj = self.act_ln1.forward(self.act_fc1.forward(actions));
        let act_film = self.act_film_fc.forward(rule_emb);
        let act_gamma = act_film
            .clone()
            .slice([0..batch, 0..ad])
            .unsqueeze_dim::<3>(1);
        let act_beta = act_film
            .slice([0..batch, ad..(2 * ad)])
            .unsqueeze_dim::<3>(1);
        let a_mod = a_proj * (act_gamma + 1.0) + act_beta;
        let mut tokens = gelu(s_proj + a_mod);

        let x_ln = self.attn_ln.forward(tokens.clone());
        let qkv = self.attn_qkv.forward(x_ln);
        let q = qkv
            .clone()
            .slice([0..batch, 0..k, 0..ad])
            .reshape([batch, k, SOLO_ATTN_HEADS, hd])
            .swap_dims(1, 2);
        let k_t = qkv
            .clone()
            .slice([0..batch, 0..k, ad..(2 * ad)])
            .reshape([batch, k, SOLO_ATTN_HEADS, hd])
            .swap_dims(1, 2);
        let v = qkv
            .slice([0..batch, 0..k, (2 * ad)..(3 * ad)])
            .reshape([batch, k, SOLO_ATTN_HEADS, hd])
            .swap_dims(1, 2);

        let scale = 1.0 / (hd as f32).sqrt();
        let scores = q.matmul(k_t.swap_dims(2, 3)) * scale;
        let key_mask: Tensor<4> = action_mask.reshape([batch, 1, 1, k]);
        let neg_large = (key_mask.neg() + 1.0) * (-1e4);
        let attn_w = softmax(scores + neg_large, 3);
        let ctx = attn_w.matmul(v).swap_dims(1, 2).reshape([batch, k, ad]);
        let attn_res = self.attn_out.forward(ctx);
        tokens = tokens
            + if apply_dropout {
                self.attn_dropout.forward(attn_res)
            } else {
                attn_res
            };

        let ffn_in = self.act_ffn_ln.forward(tokens.clone());
        let ffn_out = self.act_ffn2.forward(gelu(self.act_ffn1.forward(ffn_in)));
        tokens = tokens
            + if apply_dropout {
                self.ffn_dropout.forward(ffn_out)
            } else {
                ffn_out
            };

        let score_h = gelu(self.act_score.forward(tokens));
        skip_logits + self.act_out.forward(score_h).reshape([batch, k])
    }

    /// Decoupled policy-only training forward pass (`[B, K]` log-probabilities) used on 100%
    /// `has_pol` batches so zero attention FLOPs are wasted on `policy_weight == 0.0` samples!
    pub fn forward_policy(
        &self,
        inputs: Tensor<2>,
        actions: Tensor<3>,
        action_mask: Tensor<2>,
    ) -> Tensor<2> {
        let (h, rule_emb) = self.trunk(inputs, true);
        let logits = self.action_logits(h, rule_emb, actions, action_mask.clone(), true);
        let neg_large = (action_mask.neg() + 1.0) * (-1e4);
        log_softmax(logits + neg_large, 1)
    }

    /// Decoupled value + training-only aux forward pass (`[B, 448]` trunk-only, zero action attention!)
    /// used on i.i.d. all-replay batches to preserve exact calibrated `val_pwin` / `val_z`!
    pub fn forward_value_and_aux(
        &self,
        inputs: Tensor<2>,
    ) -> (Tensor<2>, Tensor<2>, Tensor<2>, Tensor<2>) {
        let [batch, _] = inputs.dims();
        let (h, _) = self.trunk(inputs, true);

        let vh = self
            .val_dropout
            .forward(gelu(self.val_fc1.forward(h.clone())));
        let v_raw = self.val_fc2.forward(vh);
        let val_z = tanh(v_raw.clone().slice([0..batch, 0..1]));
        let pwin_logit = v_raw.slice([0..batch, 1..2]);

        let aux_prog = sigmoid(
            self.aux_prog_fc2
                .forward(gelu(self.aux_prog_fc1.forward(h.clone()))),
        );
        let aux_turns = self
            .aux_turns_fc2
            .forward(gelu(self.aux_turns_fc1.forward(h)));

        (val_z, pwin_logit, aux_prog, aux_turns)
    }

    /// Training forward pass with residual/value dropout and training-only aux heads.
    /// Returns `(val_z [B,1], pwin_logit [B,1], p_log_probs [B,K], aux_prog [B,1], aux_turns [B,1])`.
    #[allow(dead_code)]
    pub fn forward_train_with_aux(
        &self,
        inputs: Tensor<2>,
        actions: Tensor<3>,
        action_mask: Tensor<2>,
    ) -> (Tensor<2>, Tensor<2>, Tensor<2>, Tensor<2>, Tensor<2>) {
        let [batch, _] = inputs.dims();
        let (h, rule_emb) = self.trunk(inputs, true);

        let vh = self
            .val_dropout
            .forward(gelu(self.val_fc1.forward(h.clone())));
        let v_raw = self.val_fc2.forward(vh);
        let val_z = tanh(v_raw.clone().slice([0..batch, 0..1]));
        let pwin_logit = v_raw.slice([0..batch, 1..2]);

        let logits = self.action_logits(h.clone(), rule_emb, actions, action_mask.clone(), true);
        let neg_large = (action_mask.neg() + 1.0) * (-1e4);
        let p_log_probs = log_softmax(logits + neg_large, 1);

        let aux_prog = sigmoid(
            self.aux_prog_fc2
                .forward(gelu(self.aux_prog_fc1.forward(h.clone()))),
        );
        let aux_turns = self
            .aux_turns_fc2
            .forward(gelu(self.aux_turns_fc1.forward(h)));

        (val_z, pwin_logit, p_log_probs, aux_prog, aux_turns)
    }

    /// Deterministic inference pass (bypasses all dropouts for exact `SoloFastNet` parity!).
    #[cfg(test)]
    pub fn forward_inference(
        &self,
        inputs: Tensor<2>,
        actions: Tensor<3>,
        action_mask: Tensor<2>,
    ) -> (Tensor<2>, Tensor<2>, Tensor<2>) {
        let [batch, _] = inputs.dims();
        let (h, rule_emb) = self.trunk(inputs, false);

        let vh = gelu(self.val_fc1.forward(h.clone()));
        let v_raw = self.val_fc2.forward(vh);
        let val_z = tanh(v_raw.clone().slice([0..batch, 0..1]));
        let val_pwin = sigmoid(v_raw.slice([0..batch, 1..2]));

        let logits = self.action_logits(h, rule_emb, actions, action_mask.clone(), false);
        let neg_large = (action_mask.neg() + 1.0) * (-1e4);
        let priors = softmax(logits + neg_large, 1);
        (val_z, val_pwin, priors)
    }

    pub fn to_fast_net(&self) -> Result<SoloFastNet> {
        let mut res_blocks = Vec::with_capacity(self.res_blocks.len());
        for rb in &self.res_blocks {
            res_blocks.push(res_to_fast(rb)?);
        }
        Ok(SoloFastNet {
            rule_fc1: linear_to_fast(&self.rule_fc1)?,
            rule_fc2: linear_to_fast(&self.rule_fc2)?,
            in_fc: linear_to_fast(&self.in_fc)?,
            in_ln: ln_to_fast(&self.in_ln)?,
            res_blocks,
            trunk_ln: ln_to_fast(&self.trunk_ln)?,
            val_fc1: linear_to_fast(&self.val_fc1)?,
            val_fc2: linear_to_fast(&self.val_fc2)?,
            state_to_act: linear_to_fast(&self.state_to_act)?,
            act_fc1: linear_to_fast(&self.act_fc1)?,
            act_ln1: ln_to_fast(&self.act_ln1)?,
            act_film_fc: linear_to_fast(&self.act_film_fc)?,
            action_set: FastActionSetBlock {
                attn_ln: ln_to_fast(&self.attn_ln)?,
                attn_qkv: linear_to_fast(&self.attn_qkv)?,
                attn_out: linear_to_fast(&self.attn_out)?,
                act_ffn_ln: ln_to_fast(&self.act_ffn_ln)?,
                act_ffn1: linear_to_fast(&self.act_ffn1)?,
                act_ffn2: linear_to_fast(&self.act_ffn2)?,
                act_score: linear_to_fast(&self.act_score)?,
                act_out: linear_to_fast(&self.act_out)?,
            },
            act_skip: linear_to_fast(&self.act_skip)?,
        })
    }

    pub fn load_from_fast_net(mut self, src: &SoloFastNet, device: &Device) -> Result<Self> {
        if self.res_blocks.len() != src.res_blocks.len() {
            bail!(
                "SoloFastNet res_blocks count {} != SoloNet count {}",
                src.res_blocks.len(),
                self.res_blocks.len()
            );
        }
        self.rule_fc1 = load_linear_from_fast(self.rule_fc1, &src.rule_fc1, device)?;
        self.rule_fc2 = load_linear_from_fast(self.rule_fc2, &src.rule_fc2, device)?;
        self.in_fc = load_linear_from_fast(self.in_fc, &src.in_fc, device)?;
        self.in_ln = load_ln_from_fast(self.in_ln, &src.in_ln, device);
        let mut loaded_blocks = Vec::with_capacity(self.res_blocks.len());
        for (rb, frb) in self.res_blocks.into_iter().zip(src.res_blocks.iter()) {
            loaded_blocks.push(SoloResBlock {
                ln1: load_ln_from_fast(rb.ln1, &frb.ln1, device),
                fc1: load_linear_from_fast(rb.fc1, &frb.fc1, device)?,
                ln2: load_ln_from_fast(rb.ln2, &frb.ln2, device),
                film_fc: load_linear_from_fast(rb.film_fc, &frb.film_fc, device)?,
                fc2: load_linear_from_fast(rb.fc2, &frb.fc2, device)?,
                dropout: rb.dropout,
            });
        }
        self.res_blocks = loaded_blocks;
        self.trunk_ln = load_ln_from_fast(self.trunk_ln, &src.trunk_ln, device);
        self.val_fc1 = load_linear_from_fast(self.val_fc1, &src.val_fc1, device)?;
        self.val_fc2 = load_linear_from_fast(self.val_fc2, &src.val_fc2, device)?;
        self.state_to_act = load_linear_from_fast(self.state_to_act, &src.state_to_act, device)?;
        self.act_fc1 = load_linear_from_fast(self.act_fc1, &src.act_fc1, device)?;
        self.act_ln1 = load_ln_from_fast(self.act_ln1, &src.act_ln1, device);
        self.act_film_fc = load_linear_from_fast(self.act_film_fc, &src.act_film_fc, device)?;
        let aset = &src.action_set;
        self.attn_ln = load_ln_from_fast(self.attn_ln, &aset.attn_ln, device);
        self.attn_qkv = load_linear_from_fast(self.attn_qkv, &aset.attn_qkv, device)?;
        self.attn_out = load_linear_from_fast(self.attn_out, &aset.attn_out, device)?;
        self.act_ffn_ln = load_ln_from_fast(self.act_ffn_ln, &aset.act_ffn_ln, device);
        self.act_ffn1 = load_linear_from_fast(self.act_ffn1, &aset.act_ffn1, device)?;
        self.act_ffn2 = load_linear_from_fast(self.act_ffn2, &aset.act_ffn2, device)?;
        self.act_score = load_linear_from_fast(self.act_score, &aset.act_score, device)?;
        self.act_out = load_linear_from_fast(self.act_out, &aset.act_out, device)?;
        self.act_skip = load_linear_from_fast(self.act_skip, &src.act_skip, device)?;
        Ok(self)
    }
}

fn load_linear_from_fast(mut lin: Linear, src: &SoloFastLinear, device: &Device) -> Result<Linear> {
    let in_dim = src.in_dim;
    let out_dim = src.out_dim;
    let expected = in_dim.saturating_mul(out_dim);
    if src.w_t.len() != expected {
        bail!(
            "SoloFastLinear w_t length {} != {}x{}",
            src.w_t.len(),
            in_dim,
            out_dim
        );
    }
    if src.b.len() != out_dim {
        bail!("SoloFastLinear bias length {} != {out_dim}", src.b.len());
    }
    let mut w_raw = vec![0.0f32; expected];
    for o in 0..out_dim {
        for i in 0..in_dim {
            w_raw[i * out_dim + o] = src.w_t[o * in_dim + i];
        }
    }
    lin.weight = lin.weight.map(|old| {
        let req = old.is_require_grad();
        Tensor::<1>::from_floats(w_raw.as_slice(), device)
            .reshape([in_dim, out_dim])
            .set_require_grad(req)
    });
    if let Some(bias) = lin.bias {
        lin.bias = Some(bias.map(|old| {
            let req = old.is_require_grad();
            Tensor::<1>::from_floats(src.b.as_slice(), device).set_require_grad(req)
        }));
    }
    Ok(lin)
}

fn load_ln_from_fast(mut ln: LayerNorm, src: &SoloFastLayerNorm, device: &Device) -> LayerNorm {
    ln.gamma = ln.gamma.map(|old| {
        let req = old.is_require_grad();
        Tensor::<1>::from_floats(src.gamma.as_slice(), device).set_require_grad(req)
    });
    if let Some(beta) = ln.beta {
        ln.beta = Some(beta.map(|old| {
            let req = old.is_require_grad();
            Tensor::<1>::from_floats(src.beta.as_slice(), device).set_require_grad(req)
        }));
    }
    ln
}

fn linear_to_fast(lin: &Linear) -> Result<SoloFastLinear> {
    let w_val = lin.weight.val();
    let [in_dim, out_dim] = w_val.dims();
    let raw = w_val
        .into_data()
        .try_to_vec::<f32>()
        .map_err(|e| anyhow!("extract f32 linear weights: {e:?}"))?;
    let expected = in_dim.saturating_mul(out_dim);
    if raw.len() != expected {
        bail!(
            "linear weight element count {} != {}x{}",
            raw.len(),
            in_dim,
            out_dim
        );
    }
    let mut w_t = vec![0.0f32; expected];
    for i in 0..in_dim {
        for o in 0..out_dim {
            w_t[o * in_dim + i] = raw[i * out_dim + o];
        }
    }
    let b = match lin.bias.as_ref() {
        Some(bi) => bi
            .val()
            .into_data()
            .try_to_vec::<f32>()
            .map_err(|e| anyhow!("extract f32 linear bias: {e:?}"))?,
        None => vec![0.0f32; out_dim],
    };
    if b.len() != out_dim {
        bail!("linear bias length {} != {out_dim}", b.len());
    }
    Ok(SoloFastLinear {
        in_dim,
        out_dim,
        w_t,
        b,
    })
}

fn ln_to_fast(ln: &LayerNorm) -> Result<SoloFastLayerNorm> {
    let gamma = ln
        .gamma
        .val()
        .into_data()
        .try_to_vec::<f32>()
        .map_err(|e| anyhow!("extract f32 LayerNorm gamma: {e:?}"))?;
    let beta = match ln.beta.as_ref() {
        Some(b) => b
            .val()
            .into_data()
            .try_to_vec::<f32>()
            .map_err(|e| anyhow!("extract f32 LayerNorm beta: {e:?}"))?,
        None => vec![0.0f32; gamma.len()],
    };
    if beta.len() != gamma.len() {
        bail!(
            "LayerNorm beta length {} != gamma length {}",
            beta.len(),
            gamma.len()
        );
    }
    Ok(SoloFastLayerNorm {
        gamma,
        beta,
        eps: 1e-5,
    })
}

fn res_to_fast(rb: &SoloResBlock) -> Result<SoloFastResBlock> {
    Ok(SoloFastResBlock {
        ln1: ln_to_fast(&rb.ln1)?,
        fc1: linear_to_fast(&rb.fc1)?,
        ln2: ln_to_fast(&rb.ln2)?,
        film_fc: linear_to_fast(&rb.film_fc)?,
        fc2: linear_to_fast(&rb.fc2)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lablife_core::DeckGenerationConfig;
    use lablife_rules::types::default_canonical_deck;
    use lablife_solo::config::SoloConfig;
    use lablife_solo_ai::encode_solo_state_and_actions;

    #[test]
    #[ignore = "uses Mac Metal GPU; run when GPU is free from 2P-6P Explorer"]
    fn burn_f32_and_llnn_f16_parity_against_solo_fast_net() {
        let device = Device::default();
        let cfg = SoloNetConfig::new();
        let model = SoloNet::new(&cfg, &device);
        let fast = model.to_fast_net().expect("to_fast_net");
        let bytes = fast.to_bytes();
        let loaded = SoloFastNet::from_bytes(&bytes).expect("LLNN decode");

        let (cards, _) =
            default_canonical_deck("solo-burn-parity", DeckGenerationConfig::default())
                .expect("deck");
        let st =
            lablife_solo::create_solo_game("parity-0", SoloConfig::usurpers_wake_baseline(), cards)
                .expect("state");
        let legal = lablife_solo::get_legal_actions(&st, 12);
        let (inp, acts) = encode_solo_state_and_actions(&st, &legal);
        let k = acts.len();

        let mut act_flat = Vec::with_capacity(k * ACTION_DIM);
        for a in &acts {
            act_flat.extend_from_slice(a);
        }
        let inputs_t = Tensor::<1>::from_floats(inp.as_slice(), &device).reshape([1, INPUT_DIM]);
        let actions_t =
            Tensor::<1>::from_floats(act_flat.as_slice(), &device).reshape([1, k, ACTION_DIM]);
        let mask_t = Tensor::<1>::from_floats(vec![1.0f32; k].as_slice(), &device).reshape([1, k]);

        let (vz_t, vp_t, pr_t) = model.forward_inference(inputs_t, actions_t, mask_t);
        let b_vz = vz_t.into_data().try_to_vec::<f32>().expect("vz")[0];
        let b_vp = vp_t.into_data().try_to_vec::<f32>().expect("vp")[0];
        let b_pr = pr_t.into_data().try_to_vec::<f32>().expect("pr");

        let f_ev = fast.evaluate_with_logits(&inp, &acts);
        assert!(
            (b_vz - f_ev.val_z).abs() < 1e-4,
            "Burn vs F32 val_z: {b_vz} vs {}",
            f_ev.val_z
        );
        assert!(
            (b_vp - f_ev.val_pwin).abs() < 1e-4,
            "Burn vs F32 val_pwin: {b_vp} vs {}",
            f_ev.val_pwin
        );
        for i in 0..k {
            assert!(
                (b_pr[i] - f_ev.priors[i]).abs() < 1e-4,
                "Burn vs F32 prior[{i}]: {} vs {}",
                b_pr[i],
                f_ev.priors[i]
            );
        }

        let q_ev = loaded.evaluate_with_logits(&inp, &acts);
        assert!((b_vz - q_ev.val_z).abs() < 5e-3);
        assert!((b_vp - q_ev.val_pwin).abs() < 3e-3);
        for i in 0..k {
            assert!((b_pr[i] - q_ev.priors[i]).abs() < 1e-2);
        }
    }
}
