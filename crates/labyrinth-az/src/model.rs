use crate::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};
use burn::config::Config;
use burn::module::Module;
use burn::nn::{LayerNorm, LayerNormConfig, Linear, LinearConfig};
use burn::prelude::*;
use burn::tensor::activation::{gelu, log_softmax, softmax};

pub const HIDDEN_DIM: usize = 256;
pub const ACTION_HIDDEN_DIM: usize = 128;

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

    /// Batched forward pass on GPU/CPU:
    /// - `states`: `[B, STATE_DIM]`
    /// - `actions`: `[B, K, ACTION_DIM]`
    /// - `action_mask`: `[B, K]` (1.0 = legal candidate, 0.0 = padding)
    /// - `player_mask`: `[B, MAX_PLAYERS]` (1.0 = active seat, 0.0 = unused seat)
    ///
    /// Returns `(value_log_probs [B, 6], policy_log_probs [B, K])`.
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

    /// Exports trained Burn weights into a lock-free pure-f32 CPU mirror for ultra-fast
    /// Rayon parallel MCTS leaf evaluation (~25 microseconds/leaf across 12 M2 Max cores!).
    pub fn to_fast_net(&self) -> FastNet {
        FastNet {
            in_fc: FastLinear::from_burn(&self.in_fc),
            in_ln: FastLayerNorm::from_burn(&self.in_ln),
            res1: FastResBlock::from_burn(&self.res1),
            res2: FastResBlock::from_burn(&self.res2),
            val_fc1: FastLinear::from_burn(&self.val_fc1),
            val_fc2: FastLinear::from_burn(&self.val_fc2),
            state_to_act: FastLinear::from_burn(&self.state_to_act),
            act_fc1: FastLinear::from_burn(&self.act_fc1),
            act_ln1: FastLayerNorm::from_burn(&self.act_ln1),
            act_fc2: FastLinear::from_burn(&self.act_fc2),
            act_out: FastLinear::from_burn(&self.act_out),
        }
    }
}

#[derive(Clone, Debug)]
struct FastLinear {
    in_dim: usize,
    out_dim: usize,
    /// Stored transposed as `[out_dim, in_dim]` for contiguous dot products (LLVM auto-NEON!).
    w_t: Vec<f32>,
    b: Vec<f32>,
}

impl FastLinear {
    fn from_burn(lin: &Linear) -> Self {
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
        Self {
            in_dim,
            out_dim,
            w_t,
            b,
        }
    }

    #[inline]
    fn forward(&self, x: &[f32], out: &mut [f32]) {
        debug_assert_eq!(x.len(), self.in_dim);
        debug_assert_eq!(out.len(), self.out_dim);
        for o in 0..self.out_dim {
            let row = &self.w_t[o * self.in_dim..(o + 1) * self.in_dim];
            let mut acc = self.b[o];
            for i in 0..self.in_dim {
                acc += row[i] * x[i];
            }
            out[o] = acc;
        }
    }
}

#[derive(Clone, Debug)]
struct FastLayerNorm {
    gamma: Vec<f32>,
    beta: Vec<f32>,
    eps: f32,
}

impl FastLayerNorm {
    fn from_burn(ln: &LayerNorm) -> Self {
        let gamma = ln.gamma.val().into_data().try_to_vec::<f32>().expect("gamma");
        let beta = ln
            .beta
            .as_ref()
            .map(|b| b.val().into_data().try_to_vec::<f32>().expect("beta"))
            .unwrap_or_else(|| vec![0.0f32; gamma.len()]);
        Self {
            gamma,
            beta,
            eps: 1e-5,
        }
    }

    #[inline]
    fn forward_in_place(&self, x: &mut [f32]) {
        let n = x.len() as f32;
        let mean: f32 = x.iter().sum::<f32>() / n;
        let var: f32 = x.iter().map(|&v| (v - mean) * (v - mean)).sum::<f32>() / n;
        let inv_std = 1.0 / (var + self.eps).sqrt();
        for i in 0..x.len() {
            x[i] = ((x[i] - mean) * inv_std) * self.gamma[i] + self.beta[i];
        }
    }
}

#[derive(Clone, Debug)]
struct FastResBlock {
    fc1: FastLinear,
    ln1: FastLayerNorm,
    fc2: FastLinear,
    ln2: FastLayerNorm,
}

impl FastResBlock {
    fn from_burn(rb: &ResBlock) -> Self {
        Self {
            fc1: FastLinear::from_burn(&rb.fc1),
            ln1: FastLayerNorm::from_burn(&rb.ln1),
            fc2: FastLinear::from_burn(&rb.fc2),
            ln2: FastLayerNorm::from_burn(&rb.ln2),
        }
    }

    #[inline]
    fn forward(&self, x: &[f32], out: &mut [f32], scratch: &mut [f32]) {
        self.fc1.forward(x, scratch);
        self.ln1.forward_in_place(scratch);
        gelu_in_place(scratch);
        self.fc2.forward(scratch, out);
        self.ln2.forward_in_place(out);
        for i in 0..out.len() {
            out[i] = fast_gelu(out[i] + x[i]);
        }
    }
}

#[inline]
fn fast_gelu(x: f32) -> f32 {
    let z = x * std::f32::consts::FRAC_1_SQRT_2;
    let sign = if z < 0.0 { -1.0 } else { 1.0 };
    let az = z.abs();
    let t = 1.0 / (1.0 + 0.3275911 * az);
    let poly = t
        * (0.254829592
            + t * (-0.284496736 + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429))));
    let erf = sign * (1.0 - poly * (-az * az).exp());
    0.5 * x * (1.0 + erf)
}

#[inline]
fn gelu_in_place(x: &mut [f32]) {
    for v in x.iter_mut() {
        *v = fast_gelu(*v);
    }
}

#[derive(Clone, Debug)]
pub struct FastNet {
    in_fc: FastLinear,
    in_ln: FastLayerNorm,
    res1: FastResBlock,
    res2: FastResBlock,
    val_fc1: FastLinear,
    val_fc2: FastLinear,
    state_to_act: FastLinear,
    act_fc1: FastLinear,
    act_ln1: FastLayerNorm,
    act_fc2: FastLinear,
    act_out: FastLinear,
}

impl FastNet {
    pub fn evaluate(
        &self,
        state_feat: &[f32; STATE_DIM],
        action_feats: &[[f32; ACTION_DIM]],
        player_count: usize,
    ) -> ([f32; MAX_PLAYERS], Vec<f32>) {
        let mut h0 = [0.0f32; HIDDEN_DIM];
        let mut h1 = [0.0f32; HIDDEN_DIM];
        let mut h2 = [0.0f32; HIDDEN_DIM];
        let mut scratch = [0.0f32; HIDDEN_DIM];

        self.in_fc.forward(state_feat, &mut h0);
        self.in_ln.forward_in_place(&mut h0);
        gelu_in_place(&mut h0);
        self.res1.forward(&h0, &mut h1, &mut scratch);
        self.res2.forward(&h1, &mut h2, &mut scratch);

        let mut vh = [0.0f32; ACTION_HIDDEN_DIM];
        let mut v_logits = [0.0f32; MAX_PLAYERS];
        self.val_fc1.forward(&h2, &mut vh);
        gelu_in_place(&mut vh);
        self.val_fc2.forward(&vh, &mut v_logits);

        let mut v_probs = [0.0f32; MAX_PLAYERS];
        let mut v_max = f32::NEG_INFINITY;
        for i in 0..player_count {
            if v_logits[i] > v_max {
                v_max = v_logits[i];
            }
        }
        let mut v_sum = 0.0f32;
        for i in 0..player_count {
            let e = (v_logits[i] - v_max).exp();
            v_probs[i] = e;
            v_sum += e;
        }
        for i in 0..player_count {
            v_probs[i] /= v_sum.max(1e-12);
        }

        let mut s_proj = [0.0f32; ACTION_HIDDEN_DIM];
        self.state_to_act.forward(&h2, &mut s_proj);

        let mut logits = Vec::with_capacity(action_feats.len());
        let mut a_proj = [0.0f32; ACTION_HIDDEN_DIM];
        let mut a_h = [0.0f32; 64];
        let mut out_scalar = [0.0f32; 1];

        let mut p_max = f32::NEG_INFINITY;
        for af in action_feats {
            self.act_fc1.forward(af, &mut a_proj);
            self.act_ln1.forward_in_place(&mut a_proj);
            for i in 0..ACTION_HIDDEN_DIM {
                a_proj[i] = fast_gelu(a_proj[i] + s_proj[i]);
            }
            self.act_fc2.forward(&a_proj, &mut a_h);
            gelu_in_place(&mut a_h);
            self.act_out.forward(&a_h, &mut out_scalar);
            let l = out_scalar[0];
            if l > p_max {
                p_max = l;
            }
            logits.push(l);
        }

        let mut p_sum = 0.0f32;
        for l in &mut logits {
            *l = (*l - p_max).exp();
            p_sum += *l;
        }
        for l in &mut logits {
            *l /= p_sum.max(1e-12);
        }

        (v_probs, logits)
    }
}
