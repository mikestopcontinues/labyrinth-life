use burn::config::Config;
use burn::module::Module;
use burn::nn::{LayerNorm, LayerNormConfig, Linear, LinearConfig};
use burn::prelude::*;
use burn::tensor::activation::{gelu, log_softmax, sigmoid, softmax};
use labyrinth_ai::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};
pub use labyrinth_ai::fast_net::{
    FastLayerNorm, FastLinear, FastNet, FastResBlock, ACTION_HIDDEN_DIM, ATTN_HEADS, ATTN_HEAD_DIM,
    HIDDEN_DIM, NUM_RES_BLOCKS,
};

#[derive(Config, Debug)]
pub struct LabyrinthNetConfig {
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

/// Pre-LN Residual Block: `x + fc2(GELU(ln2(fc1(ln1(x)))))`.
#[derive(Module, Debug)]
pub struct ResBlock {
    ln1: LayerNorm,
    fc1: Linear,
    ln2: LayerNorm,
    fc2: Linear,
}

impl ResBlock {
    pub fn new(dim: usize, device: &Device) -> Self {
        Self {
            ln1: LayerNormConfig::new(dim).init(device),
            fc1: LinearConfig::new(dim, dim).init(device),
            ln2: LayerNormConfig::new(dim).init(device),
            fc2: LinearConfig::new(dim, dim).init(device),
        }
    }

    pub fn forward(&self, x: Tensor<2>) -> Tensor<2> {
        let h = self.ln1.forward(x.clone());
        let h = gelu(self.ln2.forward(self.fc1.forward(h)));
        self.fc2.forward(h) + x
    }
}

/// v4 `6×512` Pre-LN Residual AlphaZero Network with 4-Head Action-Set Self-Attention
/// and training-only multiplayer rank / score-margin / remaining-turns auxiliary heads.
#[derive(Module, Debug)]
pub struct LabyrinthNet {
    in_fc: Linear,
    in_ln: LayerNorm,
    res_blocks: Vec<ResBlock>,
    trunk_ln: LayerNorm,
    val_fc1: Linear,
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
        let ad = config.action_hidden_dim;
        let mut res_blocks = Vec::with_capacity(config.num_res_blocks);
        for _ in 0..config.num_res_blocks {
            res_blocks.push(ResBlock::new(d, device));
        }
        Self {
            in_fc: LinearConfig::new(config.state_dim, d).init(device),
            in_ln: LayerNormConfig::new(d).init(device),
            res_blocks,
            trunk_ln: LayerNormConfig::new(d).init(device),
            val_fc1: LinearConfig::new(d, ad).init(device),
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
        let mut h = gelu(self.in_ln.forward(self.in_fc.forward(states)));
        for blk in &self.res_blocks {
            h = blk.forward(h);
        }
        self.trunk_ln.forward(h)
    }

    fn action_logits(
        &self,
        h: Tensor<2>,
        actions: Tensor<3>,
        action_mask: Tensor<2>,
    ) -> Tensor<2> {
        let [batch, k, _] = actions.dims();
        let ad = ACTION_HIDDEN_DIM;

        let s_proj = self.state_to_act.forward(h).unsqueeze_dim::<3>(1);
        let a_proj = self.act_ln1.forward(self.act_fc1.forward(actions));
        let mut tokens = gelu(s_proj + a_proj); // [B, K, AD]

        // 4-Head Self-Attention across candidate actions
        let x_ln = self.attn_ln.forward(tokens.clone());
        let qkv = self.attn_qkv.forward(x_ln); // [B, K, 3*AD]
        let q = qkv
            .clone()
            .slice([0..batch, 0..k, 0..ad])
            .reshape([batch, k, ATTN_HEADS, ATTN_HEAD_DIM])
            .swap_dims(1, 2); // [B, H, K, HD]
        let k_t = qkv
            .clone()
            .slice([0..batch, 0..k, ad..(2 * ad)])
            .reshape([batch, k, ATTN_HEADS, ATTN_HEAD_DIM])
            .swap_dims(1, 2); // [B, H, K, HD]
        let v = qkv
            .slice([0..batch, 0..k, (2 * ad)..(3 * ad)])
            .reshape([batch, k, ATTN_HEADS, ATTN_HEAD_DIM])
            .swap_dims(1, 2); // [B, H, K, HD]

        let scale = 1.0 / (ATTN_HEAD_DIM as f32).sqrt();
        let scores = q.matmul(k_t.swap_dims(2, 3)) * scale; // [B, H, K, K]
        let key_mask: Tensor<4> = action_mask.reshape([batch, 1, 1, k]);
        let neg_large = (key_mask.neg() + 1.0) * (-1e9);
        let attn_w = softmax(scores + neg_large, 3);
        let ctx = attn_w
            .matmul(v)
            .swap_dims(1, 2)
            .reshape([batch, k, ad]);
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

        let v_raw = self.val_fc2.forward(gelu(self.val_fc1.forward(h.clone())));
        let neg_large_p = (player_mask.neg() + 1.0) * (-1e9);
        let v_log_probs = log_softmax(v_raw + neg_large_p, 1);

        let logits = self.action_logits(h.clone(), actions, action_mask.clone());
        let neg_large_a = (action_mask.neg() + 1.0) * (-1e9);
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

    pub fn forward_probs(
        &self,
        states: Tensor<2>,
        actions: Tensor<3>,
        action_mask: Tensor<2>,
        player_mask: Tensor<2>,
    ) -> (Tensor<2>, Tensor<2>) {
        let h = self.trunk(states);

        let v_raw = self.val_fc2.forward(gelu(self.val_fc1.forward(h.clone())));
        let neg_large_p = (player_mask.neg() + 1.0) * (-1e9);
        let v_probs = softmax(v_raw + neg_large_p, 1);

        let logits = self.action_logits(h, actions, action_mask.clone());
        let neg_large_a = (action_mask.neg() + 1.0) * (-1e9);
        let p_probs = softmax(logits + neg_large_a, 1);

        (v_probs, p_probs)
    }

    pub fn to_fast_net(&self) -> FastNet {
        FastNet {
            in_fc: linear_to_fast(&self.in_fc),
            in_ln: ln_to_fast(&self.in_ln),
            res_blocks: self.res_blocks.iter().map(res_to_fast).collect(),
            trunk_ln: ln_to_fast(&self.trunk_ln),
            val_fc1: linear_to_fast(&self.val_fc1),
            val_fc2: linear_to_fast(&self.val_fc2),
            state_to_act: linear_to_fast(&self.state_to_act),
            act_fc1: linear_to_fast(&self.act_fc1),
            act_ln1: ln_to_fast(&self.act_ln1),
            attn_ln: ln_to_fast(&self.attn_ln),
            attn_qkv: linear_to_fast(&self.attn_qkv),
            attn_out: linear_to_fast(&self.attn_out),
            act_ffn_ln: ln_to_fast(&self.act_ffn_ln),
            act_ffn1: linear_to_fast(&self.act_ffn1),
            act_ffn2: linear_to_fast(&self.act_ffn2),
            act_score: linear_to_fast(&self.act_score),
            act_out: linear_to_fast(&self.act_out),
        }
    }
}

fn linear_to_fast(lin: &Linear) -> FastLinear {
    let w_val = lin.weight.val();
    let [in_dim, out_dim] = w_val.dims();
    let raw = w_val.into_data().try_to_vec::<f32>().expect("f32 weights");
    let mut w_t = vec![0.0f32; out_dim * in_dim];
    for i in 0..in_dim {
        for o in 0..out_dim {
            w_t[o * in_dim + i] = raw[i * out_dim + o];
        }
    }
    let b = lin
        .bias
        .as_ref()
        .map(|bi| bi.val().into_data().try_to_vec::<f32>().expect("f32 bias"))
        .unwrap_or_else(|| vec![0.0f32; out_dim]);
    FastLinear {
        in_dim,
        out_dim,
        w_t,
        b,
    }
}

fn ln_to_fast(ln: &LayerNorm) -> FastLayerNorm {
    let gamma = ln
        .gamma
        .val()
        .into_data()
        .try_to_vec::<f32>()
        .expect("gamma");
    let beta = ln
        .beta
        .as_ref()
        .map(|b| b.val().into_data().try_to_vec::<f32>().expect("beta"))
        .unwrap_or_else(|| vec![0.0f32; gamma.len()]);
    FastLayerNorm {
        gamma,
        beta,
        eps: 1e-5,
    }
}

fn res_to_fast(rb: &ResBlock) -> FastResBlock {
    FastResBlock {
        ln1: ln_to_fast(&rb.ln1),
        fc1: linear_to_fast(&rb.fc1),
        ln2: ln_to_fast(&rb.ln2),
        fc2: linear_to_fast(&rb.fc2),
    }
}
