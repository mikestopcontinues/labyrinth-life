use labyrinth_ai::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};
pub use labyrinth_ai::fast_net::{ACTION_HIDDEN_DIM, FastLayerNorm, FastLinear, FastNet, FastResBlock, HIDDEN_DIM};
use burn::config::Config;
use burn::module::Module;
use burn::nn::{LayerNorm, LayerNormConfig, Linear, LinearConfig};
use burn::prelude::*;
use burn::tensor::activation::{gelu, log_softmax, softmax};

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
}

#[derive(Module, Debug)]
pub struct ResBlock {
    fc1: Linear,
    ln1: LayerNorm,
    fc2: Linear,
    ln2: LayerNorm,
}

impl ResBlock {
    pub fn new(dim: usize, device: &Device) -> Self {
        Self {
            fc1: LinearConfig::new(dim, dim).init(device),
            ln1: LayerNormConfig::new(dim).init(device),
            fc2: LinearConfig::new(dim, dim).init(device),
            ln2: LayerNormConfig::new(dim).init(device),
        }
    }

    pub fn forward(&self, x: Tensor<2>) -> Tensor<2> {
        let h = gelu(self.ln1.forward(self.fc1.forward(x.clone())));
        let h = self.ln2.forward(self.fc2.forward(h));
        gelu(h + x)
    }
}

#[derive(Module, Debug)]
pub struct LabyrinthNet {
    in_fc: Linear,
    in_ln: LayerNorm,
    res1: ResBlock,
    res2: ResBlock,
    val_fc1: Linear,
    val_fc2: Linear,
    state_to_act: Linear,
    act_fc1: Linear,
    act_ln1: LayerNorm,
    act_fc2: Linear,
    act_out: Linear,
}

impl LabyrinthNet {
    pub fn new(config: &LabyrinthNetConfig, device: &Device) -> Self {
        let d = config.hidden_dim;
        let ad = config.action_hidden_dim;
        Self {
            in_fc: LinearConfig::new(config.state_dim, d).init(device),
            in_ln: LayerNormConfig::new(d).init(device),
            res1: ResBlock::new(d, device),
            res2: ResBlock::new(d, device),
            val_fc1: LinearConfig::new(d, ad).init(device),
            val_fc2: LinearConfig::new(ad, MAX_PLAYERS).init(device),
            state_to_act: LinearConfig::new(d, ad).init(device),
            act_fc1: LinearConfig::new(config.action_dim, ad).init(device),
            act_ln1: LayerNormConfig::new(ad).init(device),
            act_fc2: LinearConfig::new(ad, 64).init(device),
            act_out: LinearConfig::new(64, 1).init(device),
        }
    }

    pub fn forward_batch(
        &self,
        states: Tensor<2>,
        actions: Tensor<3>,
        action_mask: Tensor<2>,
        player_mask: Tensor<2>,
    ) -> (Tensor<2>, Tensor<2>) {
        let [batch, k, _] = actions.dims();

        let h = gelu(self.in_ln.forward(self.in_fc.forward(states)));
        let h = self.res1.forward(h);
        let h = self.res2.forward(h);

        let v_raw = self.val_fc2.forward(gelu(self.val_fc1.forward(h.clone())));
        let neg_large_p = (player_mask.neg() + 1.0) * (-1e9);
        let v_log_probs = log_softmax(v_raw + neg_large_p, 1);

        let s_proj = self.state_to_act.forward(h).unsqueeze_dim::<3>(1);
        let a_proj = self.act_ln1.forward(self.act_fc1.forward(actions));
        let combined = gelu(s_proj + a_proj);
        let a_h = gelu(self.act_fc2.forward(combined));
        let logits: Tensor<2> = self.act_out.forward(a_h).reshape([batch, k]);
        let neg_large_a = (action_mask.neg() + 1.0) * (-1e9);
        let p_log_probs = log_softmax(logits + neg_large_a, 1);

        (v_log_probs, p_log_probs)
    }

    pub fn forward_probs(
        &self,
        states: Tensor<2>,
        actions: Tensor<3>,
        action_mask: Tensor<2>,
        player_mask: Tensor<2>,
    ) -> (Tensor<2>, Tensor<2>) {
        let [batch, k, _] = actions.dims();
        let h = gelu(self.in_ln.forward(self.in_fc.forward(states)));
        let h = self.res1.forward(h);
        let h = self.res2.forward(h);

        let v_raw = self.val_fc2.forward(gelu(self.val_fc1.forward(h.clone())));
        let neg_large_p = (player_mask.neg() + 1.0) * (-1e9);
        let v_probs = softmax(v_raw + neg_large_p, 1);

        let s_proj = self.state_to_act.forward(h).unsqueeze_dim::<3>(1);
        let a_proj = self.act_ln1.forward(self.act_fc1.forward(actions));
        let combined = gelu(s_proj + a_proj);
        let a_h = gelu(self.act_fc2.forward(combined));
        let logits: Tensor<2> = self.act_out.forward(a_h).reshape([batch, k]);
        let neg_large_a = (action_mask.neg() + 1.0) * (-1e9);
        let p_probs = softmax(logits + neg_large_a, 1);

        (v_probs, p_probs)
    }

    pub fn to_fast_net(&self) -> FastNet {
        FastNet {
            in_fc: linear_to_fast(&self.in_fc),
            in_ln: ln_to_fast(&self.in_ln),
            res1: res_to_fast(&self.res1),
            res2: res_to_fast(&self.res2),
            val_fc1: linear_to_fast(&self.val_fc1),
            val_fc2: linear_to_fast(&self.val_fc2),
            state_to_act: linear_to_fast(&self.state_to_act),
            act_fc1: linear_to_fast(&self.act_fc1),
            act_ln1: ln_to_fast(&self.act_ln1),
            act_fc2: linear_to_fast(&self.act_fc2),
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
    let gamma = ln.gamma.val().into_data().try_to_vec::<f32>().expect("gamma");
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
        fc1: linear_to_fast(&rb.fc1),
        ln1: ln_to_fast(&rb.ln1),
        fc2: linear_to_fast(&rb.fc2),
        ln2: ln_to_fast(&rb.ln2),
    }
}
