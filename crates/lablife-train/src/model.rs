use anyhow::{Result, anyhow};
use burn::config::Config;
use burn::module::Module;
use burn::nn::{
    Dropout, DropoutConfig, Initializer, LayerNorm, LayerNormConfig, Linear, LinearConfig,
};
use burn::prelude::*;
use burn::tensor::activation::{gelu, log_softmax, sigmoid, softmax};
use lablife_ai::encoder::{ACTION_DIM, MAX_PLAYERS, RULE_DIM, STATE_DIM};
pub use lablife_ai::fast_net::{
    ACTION_HIDDEN_DIM, ATTN_HEAD_DIM, ATTN_HEADS, FastNet, HIDDEN_DIM, NUM_RES_BLOCKS,
    RULE_HIDDEN_DIM,
};
pub use lablife_nn::{FastActionSetBlock, FastLayerNorm, FastLinear, FastResBlock};

#[derive(Config, Debug)]
pub struct LabyrinthNetConfig {
    #[config(default = "RULE_DIM")]
    pub rule_dim: usize,
    #[config(default = "RULE_HIDDEN_DIM")]
    pub rule_hidden_dim: usize,
    #[config(default = "STATE_DIM")]
    pub state_dim: usize,
    #[config(default = "ACTION_DIM")]
    pub action_dim: usize,
    #[config(default = "HIDDEN_DIM")]
    pub hidden_dim: usize,
    #[config(default = "ACTION_HIDDEN_DIM")]
    pub action_hidden_dim: usize,
    #[config(default = "NUM_RES_BLOCKS")]
    pub num_res_blocks: usize,
}

/// Pre-LN Residual Block with `FiLM` Rule Conditioning (AdaLN-Zero initialized):
/// `x + fc2(GELU(ln2(fc1(ln1(x))) * (1 + gamma) + beta))`.
#[derive(Module, Debug)]
pub struct ResBlock {
    ln1: LayerNorm,
    fc1: Linear,
    ln2: LayerNorm,
    film_fc: Linear,
    fc2: Linear,
}

impl ResBlock {
    pub fn new(dim: usize, rule_hidden_dim: usize, device: &Device) -> Self {
        Self {
            ln1: LayerNormConfig::new(dim).init(device),
            fc1: LinearConfig::new(dim, dim).init(device),
            ln2: LayerNormConfig::new(dim).init(device),
            // Zero-initialized so FiLM starts as exact identity (1 + 0, + 0) at Step 0!
            film_fc: LinearConfig::new(rule_hidden_dim, dim * 2)
                .with_initializer(Initializer::Zeros)
                .init(device),
            fc2: LinearConfig::new(dim, dim).init(device),
        }
    }

    pub fn forward(&self, x: Tensor<2>, rule_emb: Tensor<2>) -> Tensor<2> {
        let [b, d] = x.dims();
        let h = self.ln1.forward(x.clone());
        let h = self.ln2.forward(self.fc1.forward(h));
        let film = self.film_fc.forward(rule_emb);
        let gamma = film.clone().slice([0..b, 0..d]);
        let beta = film.slice([0..b, d..(2 * d)]);
        let h = gelu(h * (gamma + 1.0) + beta);
        self.fc2.forward(h) + x
    }
}

/// v5 `6×512` FiLM-Conditioned Pre-LN Residual `AlphaZero` Network with 4-Head Action-Set
/// Self-Attention and training-only multiplayer rank / score-margin / remaining-turns auxiliary heads.
#[derive(Module, Debug)]
pub struct LabyrinthNet {
    rule_fc: Linear,
    in_fc: Linear,
    in_ln: LayerNorm,
    res_blocks: Vec<ResBlock>,
    trunk_ln: LayerNorm,
    val_fc1: Linear,
    val_dropout: Dropout,
    val_fc2: Linear,
    state_to_act: Linear,
    act_fc1: Linear,
    act_ln1: LayerNorm,
    // Action-Set Multi-Head Self-Attention
    attn_ln: LayerNorm,
    attn_qkv: Linear,
    attn_out: Linear,
    act_ffn_ln: LayerNorm,
    act_ffn1: Linear,
    act_ffn2: Linear,
    // Final action scoring
    act_score: Linear,
    act_out: Linear,
    // Training-only auxiliary heads (zero cost in FastNet / WASM)
    aux_rank_fc1: Linear,
    aux_rank_fc2: Linear,
    aux_margin_fc1: Linear,
    aux_margin_fc2: Linear,
    aux_turns_fc1: Linear,
    aux_turns_fc2: Linear,
}

impl LabyrinthNet {
    pub fn new(config: &LabyrinthNetConfig, device: &Device) -> Self {
        let d = config.hidden_dim;
        let rd = config.rule_hidden_dim;
        let ad = config.action_hidden_dim;
        let mut res_blocks = Vec::with_capacity(config.num_res_blocks);
        for _ in 0..config.num_res_blocks {
            res_blocks.push(ResBlock::new(d, rd, device));
        }
        Self {
            rule_fc: LinearConfig::new(config.rule_dim, rd).init(device),
            in_fc: LinearConfig::new(config.state_dim, d).init(device),
            in_ln: LayerNormConfig::new(d).init(device),
            res_blocks,
            trunk_ln: LayerNormConfig::new(d).init(device),
            val_fc1: LinearConfig::new(d, ad).init(device),
            val_dropout: DropoutConfig::new(0.15).init(),
            val_fc2: LinearConfig::new(ad, MAX_PLAYERS).init(device),
            state_to_act: LinearConfig::new(d, ad).init(device),
            act_fc1: LinearConfig::new(config.action_dim, ad).init(device),
            act_ln1: LayerNormConfig::new(ad).init(device),
            attn_ln: LayerNormConfig::new(ad).init(device),
            attn_qkv: LinearConfig::new(ad, ad * 3).init(device),
            attn_out: LinearConfig::new(ad, ad).init(device),
            act_ffn_ln: LayerNormConfig::new(ad).init(device),
            act_ffn1: LinearConfig::new(ad, ad).init(device),
            act_ffn2: LinearConfig::new(ad, ad).init(device),
            act_score: LinearConfig::new(ad, 64).init(device),
            act_out: LinearConfig::new(64, 1).init(device),
            aux_rank_fc1: LinearConfig::new(d, 128).init(device),
            aux_rank_fc2: LinearConfig::new(128, MAX_PLAYERS).init(device),
            aux_margin_fc1: LinearConfig::new(d, 128).init(device),
            aux_margin_fc2: LinearConfig::new(128, MAX_PLAYERS).init(device),
            aux_turns_fc1: LinearConfig::new(d, 64).init(device),
            aux_turns_fc2: LinearConfig::new(64, 1).init(device),
        }
    }

    fn trunk(&self, states: Tensor<2>) -> Tensor<2> {
        let [batch, _] = states.dims();
        let rule_in = states.clone().slice([0..batch, 0..RULE_DIM]);
        let rule_emb = gelu(self.rule_fc.forward(rule_in));
        let mut h = gelu(self.in_ln.forward(self.in_fc.forward(states)));
        for blk in &self.res_blocks {
            h = blk.forward(h, rule_emb.clone());
        }
        self.trunk_ln.forward(h)
    }

    fn action_logits(&self, h: Tensor<2>, actions: Tensor<3>, action_mask: Tensor<2>) -> Tensor<2> {
        let [batch, k, _] = actions.dims();
        let [_, ad] = self.act_fc1.weight.dims();
        let hd = ad / ATTN_HEADS;
        debug_assert_eq!(
            hd * ATTN_HEADS,
            ad,
            "action_hidden_dim must be divisible by ATTN_HEADS"
        );

        let s_proj = self.state_to_act.forward(h).unsqueeze_dim::<3>(1);
        let a_proj = self.act_ln1.forward(self.act_fc1.forward(actions));
        let mut tokens = gelu(s_proj + a_proj); // [B, K, AD]

        // 4-Head Self-Attention across candidate actions
        let x_ln = self.attn_ln.forward(tokens.clone());
        let qkv = self.attn_qkv.forward(x_ln); // [B, K, 3*AD]
        let q = qkv
            .clone()
            .slice([0..batch, 0..k, 0..ad])
            .reshape([batch, k, ATTN_HEADS, hd])
            .swap_dims(1, 2); // [B, H, K, HD]
        let k_t = qkv
            .clone()
            .slice([0..batch, 0..k, ad..(2 * ad)])
            .reshape([batch, k, ATTN_HEADS, hd])
            .swap_dims(1, 2); // [B, H, K, HD]
        let v = qkv
            .slice([0..batch, 0..k, (2 * ad)..(3 * ad)])
            .reshape([batch, k, ATTN_HEADS, hd])
            .swap_dims(1, 2); // [B, H, K, HD]

        let scale = 1.0 / (hd as f32).sqrt();
        let scores = q.matmul(k_t.swap_dims(2, 3)) * scale; // [B, H, K, K]
        let key_mask: Tensor<4> = action_mask.reshape([batch, 1, 1, k]);
        // Use -1e4 (not -1e9!) so IEEE-754 f16 (max 65504) never overflows to -inf -> 0*(-inf)=NaN!
        let neg_large = (key_mask.neg() + 1.0) * (-1e4);
        let attn_w = softmax(scores + neg_large, 3);
        let ctx = attn_w.matmul(v).swap_dims(1, 2).reshape([batch, k, ad]);
        tokens = tokens + self.attn_out.forward(ctx);

        // Action FFN + Final Logits
        let ffn_in = self.act_ffn_ln.forward(tokens.clone());
        let ffn_out = self.act_ffn2.forward(gelu(self.act_ffn1.forward(ffn_in)));
        tokens = tokens + ffn_out;

        let score_h = gelu(self.act_score.forward(tokens));
        self.act_out.forward(score_h).reshape([batch, k])
    }

    pub fn forward_batch_with_aux(
        &self,
        states: Tensor<2>,
        actions: Tensor<3>,
        action_mask: Tensor<2>,
        player_mask: Tensor<2>,
    ) -> (Tensor<2>, Tensor<2>, Tensor<2>, Tensor<2>, Tensor<2>) {
        let h = self.trunk(states);

        let v_h = self
            .val_dropout
            .forward(gelu(self.val_fc1.forward(h.clone())));
        let v_raw = self.val_fc2.forward(v_h);
        let neg_large_p = (player_mask.neg() + 1.0) * (-1e4);
        let v_log_probs = log_softmax(v_raw + neg_large_p, 1);

        let logits = self.action_logits(h.clone(), actions, action_mask.clone());
        let neg_large_a = (action_mask.neg() + 1.0) * (-1e4);
        let p_log_probs = log_softmax(logits + neg_large_a, 1);

        let aux_rank = sigmoid(
            self.aux_rank_fc2
                .forward(gelu(self.aux_rank_fc1.forward(h.clone()))),
        );
        let aux_margin = self
            .aux_margin_fc2
            .forward(gelu(self.aux_margin_fc1.forward(h.clone())));
        let aux_turns = self
            .aux_turns_fc2
            .forward(gelu(self.aux_turns_fc1.forward(h)));

        (v_log_probs, p_log_probs, aux_rank, aux_margin, aux_turns)
    }

    pub fn forward_values_and_logits(
        &self,
        states: Tensor<2>,
        actions: Tensor<3>,
        action_mask: Tensor<2>,
        player_mask: Tensor<2>,
    ) -> (Tensor<2>, Tensor<2>) {
        let h = self.trunk(states);

        let v_raw = self.val_fc2.forward(gelu(self.val_fc1.forward(h.clone())));
        let neg_large_p = (player_mask.neg() + 1.0) * (-1e4);
        let v_probs = softmax(v_raw + neg_large_p, 1);

        let logits = self.action_logits(h, actions, action_mask);
        (v_probs, logits)
    }

    pub fn forward_probs(
        &self,
        states: Tensor<2>,
        actions: Tensor<3>,
        action_mask: Tensor<2>,
        player_mask: Tensor<2>,
    ) -> (Tensor<2>, Tensor<2>) {
        let (v_probs, logits) =
            self.forward_values_and_logits(states, actions, action_mask.clone(), player_mask);
        let neg_large_a = (action_mask.neg() + 1.0) * (-1e4);
        let p_probs = softmax(logits + neg_large_a, 1);

        (v_probs, p_probs)
    }

    /// Validates that every parameter tensor across the inference trunk and training-only
    /// auxiliary heads is finite (zero `NaN`/`±Inf`) before persisting checkpoints.
    pub fn validate_finite(&self) -> Result<()> {
        let fast = self.to_fast_net()?;
        crate::trainer_guards::validate_fast_net_finite(&fast).map_err(|e| anyhow!(e))?;
        for (name, lin) in [
            ("aux_rank_fc1", &self.aux_rank_fc1),
            ("aux_rank_fc2", &self.aux_rank_fc2),
            ("aux_margin_fc1", &self.aux_margin_fc1),
            ("aux_margin_fc2", &self.aux_margin_fc2),
            ("aux_turns_fc1", &self.aux_turns_fc1),
            ("aux_turns_fc2", &self.aux_turns_fc2),
        ] {
            let fast_lin = linear_to_fast(lin)?;
            crate::trainer_guards::validate_fast_linear_finite(name, &fast_lin)
                .map_err(|e| anyhow!(e))?;
        }
        Ok(())
    }

    pub fn to_fast_net(&self) -> Result<FastNet> {
        let res_blocks: Vec<FastResBlock> = self
            .res_blocks
            .iter()
            .map(res_to_fast)
            .collect::<Result<_>>()?;
        Ok(FastNet {
            rule_fc: linear_to_fast(&self.rule_fc)?,
            in_fc: linear_to_fast(&self.in_fc)?,
            in_ln: ln_to_fast(&self.in_ln)?,
            res_blocks,
            trunk_ln: ln_to_fast(&self.trunk_ln)?,
            val_fc1: linear_to_fast(&self.val_fc1)?,
            val_fc2: linear_to_fast(&self.val_fc2)?,
            state_to_act: linear_to_fast(&self.state_to_act)?,
            act_fc1: linear_to_fast(&self.act_fc1)?,
            act_ln1: ln_to_fast(&self.act_ln1)?,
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
        })
    }

    /// Loads every shared inference layer directly from a `FastNet` (either native `LAZ4` or an
    /// auto-adapted `LAZ3` v4 checkpoint!), preserving fresh training-only auxiliary heads.
    #[must_use]
    pub fn load_from_fast_net(self, fn_net: &FastNet, device: &Device) -> Self {
        self.load_from_fast_net_dtype(fn_net, device, burn::tensor::FloatDType::F32)
    }

    #[must_use]
    pub fn load_from_fast_net_dtype(
        mut self,
        fn_net: &FastNet,
        device: &Device,
        dtype: burn::tensor::FloatDType,
    ) -> Self {
        self.rule_fc = load_linear_from_fast(self.rule_fc, &fn_net.rule_fc, device, dtype);
        self.in_fc = load_linear_from_fast(self.in_fc, &fn_net.in_fc, device, dtype);
        self.in_ln = load_ln_from_fast(self.in_ln, &fn_net.in_ln, device, dtype);
        assert_eq!(self.res_blocks.len(), fn_net.res_blocks.len());
        self.res_blocks = self
            .res_blocks
            .into_iter()
            .zip(fn_net.res_blocks.iter())
            .map(|(rb, frb)| ResBlock {
                ln1: load_ln_from_fast(rb.ln1, &frb.ln1, device, dtype),
                fc1: load_linear_from_fast(rb.fc1, &frb.fc1, device, dtype),
                ln2: load_ln_from_fast(rb.ln2, &frb.ln2, device, dtype),
                film_fc: load_linear_from_fast(rb.film_fc, &frb.film_fc, device, dtype),
                fc2: load_linear_from_fast(rb.fc2, &frb.fc2, device, dtype),
            })
            .collect();
        self.trunk_ln = load_ln_from_fast(self.trunk_ln, &fn_net.trunk_ln, device, dtype);
        self.val_fc1 = load_linear_from_fast(self.val_fc1, &fn_net.val_fc1, device, dtype);
        self.val_fc2 = load_linear_from_fast(self.val_fc2, &fn_net.val_fc2, device, dtype);
        self.state_to_act =
            load_linear_from_fast(self.state_to_act, &fn_net.state_to_act, device, dtype);
        self.act_fc1 = load_linear_from_fast(self.act_fc1, &fn_net.act_fc1, device, dtype);
        self.act_ln1 = load_ln_from_fast(self.act_ln1, &fn_net.act_ln1, device, dtype);
        let aset = &fn_net.action_set;
        self.attn_ln = load_ln_from_fast(self.attn_ln, &aset.attn_ln, device, dtype);
        self.attn_qkv = load_linear_from_fast(self.attn_qkv, &aset.attn_qkv, device, dtype);
        self.attn_out = load_linear_from_fast(self.attn_out, &aset.attn_out, device, dtype);
        self.act_ffn_ln = load_ln_from_fast(self.act_ffn_ln, &aset.act_ffn_ln, device, dtype);
        self.act_ffn1 = load_linear_from_fast(self.act_ffn1, &aset.act_ffn1, device, dtype);
        self.act_ffn2 = load_linear_from_fast(self.act_ffn2, &aset.act_ffn2, device, dtype);
        self.act_score = load_linear_from_fast(self.act_score, &aset.act_score, device, dtype);
        self.act_out = load_linear_from_fast(self.act_out, &aset.act_out, device, dtype);
        self
    }
}

fn load_linear_from_fast(
    mut lin: Linear,
    src: &FastLinear,
    device: &Device,
    dtype: burn::tensor::FloatDType,
) -> Linear {
    let in_dim = src.in_dim;
    let out_dim = src.out_dim;
    // Transpose `[out_dim, in_dim]` back to Burn's `[in_dim, out_dim]` layout
    let mut w_raw = vec![0.0f32; in_dim * out_dim];
    for o in 0..out_dim {
        for i in 0..in_dim {
            w_raw[i * out_dim + o] = src.w_t[o * in_dim + i];
        }
    }
    lin.weight = lin.weight.map(|old| {
        let req = old.is_require_grad();
        Tensor::<1>::from_floats(w_raw.as_slice(), device)
            .reshape([in_dim, out_dim])
            .cast(dtype)
            .set_require_grad(req)
    });
    if let Some(bias) = lin.bias {
        lin.bias = Some(bias.map(|old| {
            let req = old.is_require_grad();
            Tensor::<1>::from_floats(src.b.as_slice(), device)
                .cast(dtype)
                .set_require_grad(req)
        }));
    }
    lin
}

fn load_ln_from_fast(
    mut ln: LayerNorm,
    src: &FastLayerNorm,
    device: &Device,
    dtype: burn::tensor::FloatDType,
) -> LayerNorm {
    ln.gamma = ln.gamma.map(|old| {
        let req = old.is_require_grad();
        Tensor::<1>::from_floats(src.gamma.as_slice(), device)
            .cast(dtype)
            .set_require_grad(req)
    });
    if let Some(beta) = ln.beta {
        ln.beta = Some(beta.map(|old| {
            let req = old.is_require_grad();
            Tensor::<1>::from_floats(src.beta.as_slice(), device)
                .cast(dtype)
                .set_require_grad(req)
        }));
    }
    ln
}

fn linear_to_fast(lin: &Linear) -> Result<FastLinear> {
    let w_val = lin.weight.val();
    let [in_dim, out_dim] = w_val.dims();
    let raw = w_val
        .into_data()
        .try_to_vec::<f32>()
        .map_err(|e| anyhow!("extract f32 linear weights: {e:?}"))?;
    let mut w_t = vec![0.0f32; out_dim * in_dim];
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
    Ok(FastLinear {
        in_dim,
        out_dim,
        w_t,
        b,
    })
}

fn ln_to_fast(ln: &LayerNorm) -> Result<FastLayerNorm> {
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
    Ok(FastLayerNorm {
        gamma,
        beta,
        eps: 1e-5,
    })
}

fn res_to_fast(rb: &ResBlock) -> Result<FastResBlock> {
    Ok(FastResBlock {
        ln1: ln_to_fast(&rb.ln1)?,
        fc1: linear_to_fast(&rb.fc1)?,
        ln2: ln_to_fast(&rb.ln2)?,
        film_fc: linear_to_fast(&rb.film_fc)?,
        fc2: linear_to_fast(&rb.fc2)?,
    })
}
