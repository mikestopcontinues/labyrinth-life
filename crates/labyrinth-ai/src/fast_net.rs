use crate::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};

pub const HIDDEN_DIM: usize = 256;
pub const ACTION_HIDDEN_DIM: usize = 128;

const LAZ_MAGIC: &[u8; 4] = b"LAZ1";

#[derive(Clone, Debug)]
pub struct FastLinear {
    pub in_dim: usize,
    pub out_dim: usize,
    /// Stored transposed as `[out_dim, in_dim]` for contiguous dot products.
    pub w_t: Vec<f32>,
    pub b: Vec<f32>,
}

impl FastLinear {
    #[inline]
    pub fn forward(&self, x: &[f32], out: &mut [f32]) {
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

    fn write_bytes(&self, buf: &mut Vec<u8>) {
        buf.extend_from_slice(&(self.in_dim as u32).to_le_bytes());
        buf.extend_from_slice(&(self.out_dim as u32).to_le_bytes());
        for &v in &self.w_t {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.b {
            buf.extend_from_slice(&v.to_le_bytes());
        }
    }

    fn read_bytes(cursor: &mut &[u8]) -> Result<Self, String> {
        let in_dim = read_u32(cursor)? as usize;
        let out_dim = read_u32(cursor)? as usize;
        let w_t = read_f32_vec(cursor, in_dim * out_dim)?;
        let b = read_f32_vec(cursor, out_dim)?;
        Ok(Self {
            in_dim,
            out_dim,
            w_t,
            b,
        })
    }
}

#[derive(Clone, Debug)]
pub struct FastLayerNorm {
    pub gamma: Vec<f32>,
    pub beta: Vec<f32>,
    pub eps: f32,
}

impl FastLayerNorm {
    #[inline]
    pub fn forward_in_place(&self, x: &mut [f32]) {
        let n = x.len() as f32;
        let mean: f32 = x.iter().sum::<f32>() / n;
        let var: f32 = x.iter().map(|&v| (v - mean) * (v - mean)).sum::<f32>() / n;
        let inv_std = 1.0 / (var + self.eps).sqrt();
        for i in 0..x.len() {
            x[i] = ((x[i] - mean) * inv_std) * self.gamma[i] + self.beta[i];
        }
    }

    fn write_bytes(&self, buf: &mut Vec<u8>) {
        buf.extend_from_slice(&(self.gamma.len() as u32).to_le_bytes());
        buf.extend_from_slice(&self.eps.to_le_bytes());
        for &v in &self.gamma {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.beta {
            buf.extend_from_slice(&v.to_le_bytes());
        }
    }

    fn read_bytes(cursor: &mut &[u8]) -> Result<Self, String> {
        let dim = read_u32(cursor)? as usize;
        let eps = read_f32(cursor)?;
        let gamma = read_f32_vec(cursor, dim)?;
        let beta = read_f32_vec(cursor, dim)?;
        Ok(Self { gamma, beta, eps })
    }
}

#[derive(Clone, Debug)]
pub struct FastResBlock {
    pub fc1: FastLinear,
    pub ln1: FastLayerNorm,
    pub fc2: FastLinear,
    pub ln2: FastLayerNorm,
}

impl FastResBlock {
    #[inline]
    pub fn forward(&self, x: &[f32], out: &mut [f32], scratch: &mut [f32]) {
        self.fc1.forward(x, scratch);
        self.ln1.forward_in_place(scratch);
        gelu_in_place(scratch);
        self.fc2.forward(scratch, out);
        self.ln2.forward_in_place(out);
        for i in 0..out.len() {
            out[i] = fast_gelu(out[i] + x[i]);
        }
    }

    fn write_bytes(&self, buf: &mut Vec<u8>) {
        self.fc1.write_bytes(buf);
        self.ln1.write_bytes(buf);
        self.fc2.write_bytes(buf);
        self.ln2.write_bytes(buf);
    }

    fn read_bytes(cursor: &mut &[u8]) -> Result<Self, String> {
        Ok(Self {
            fc1: FastLinear::read_bytes(cursor)?,
            ln1: FastLayerNorm::read_bytes(cursor)?,
            fc2: FastLinear::read_bytes(cursor)?,
            ln2: FastLayerNorm::read_bytes(cursor)?,
        })
    }
}

#[inline]
pub fn fast_gelu(x: f32) -> f32 {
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
pub fn gelu_in_place(x: &mut [f32]) {
    for v in x.iter_mut() {
        *v = fast_gelu(*v);
    }
}

/// Zero-dependency pure-Rust f32 inference mirror of `LabyrinthNet`.
/// Runs identically on native CPU (Rayon self-play) and `wasm32-unknown-unknown` (browser playtest).
#[derive(Clone, Debug)]
pub struct FastNet {
    pub in_fc: FastLinear,
    pub in_ln: FastLayerNorm,
    pub res1: FastResBlock,
    pub res2: FastResBlock,
    pub val_fc1: FastLinear,
    pub val_fc2: FastLinear,
    pub state_to_act: FastLinear,
    pub act_fc1: FastLinear,
    pub act_ln1: FastLayerNorm,
    pub act_fc2: FastLinear,
    pub act_out: FastLinear,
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

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(1_600_000);
        buf.extend_from_slice(LAZ_MAGIC);
        self.in_fc.write_bytes(&mut buf);
        self.in_ln.write_bytes(&mut buf);
        self.res1.write_bytes(&mut buf);
        self.res2.write_bytes(&mut buf);
        self.val_fc1.write_bytes(&mut buf);
        self.val_fc2.write_bytes(&mut buf);
        self.state_to_act.write_bytes(&mut buf);
        self.act_fc1.write_bytes(&mut buf);
        self.act_ln1.write_bytes(&mut buf);
        self.act_fc2.write_bytes(&mut buf);
        self.act_out.write_bytes(&mut buf);
        buf
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 4 || &bytes[..4] != LAZ_MAGIC {
            return Err("Invalid LAZ1 weights header".to_string());
        }
        let mut cursor = &bytes[4..];
        Ok(Self {
            in_fc: FastLinear::read_bytes(&mut cursor)?,
            in_ln: FastLayerNorm::read_bytes(&mut cursor)?,
            res1: FastResBlock::read_bytes(&mut cursor)?,
            res2: FastResBlock::read_bytes(&mut cursor)?,
            val_fc1: FastLinear::read_bytes(&mut cursor)?,
            val_fc2: FastLinear::read_bytes(&mut cursor)?,
            state_to_act: FastLinear::read_bytes(&mut cursor)?,
            act_fc1: FastLinear::read_bytes(&mut cursor)?,
            act_ln1: FastLayerNorm::read_bytes(&mut cursor)?,
            act_fc2: FastLinear::read_bytes(&mut cursor)?,
            act_out: FastLinear::read_bytes(&mut cursor)?,
        })
    }
}

fn read_u32(cursor: &mut &[u8]) -> Result<u32, String> {
    if cursor.len() < 4 {
        return Err("Unexpected EOF reading u32".to_string());
    }
    let arr: [u8; 4] = cursor[..4].try_into().unwrap();
    *cursor = &cursor[4..];
    Ok(u32::from_le_bytes(arr))
}

fn read_f32(cursor: &mut &[u8]) -> Result<f32, String> {
    Ok(f32::from_bits(read_u32(cursor)?))
}

fn read_f32_vec(cursor: &mut &[u8], len: usize) -> Result<Vec<f32>, String> {
    let byte_len = len * 4;
    if cursor.len() < byte_len {
        return Err(format!("Unexpected EOF reading {len} f32s"));
    }
    let mut out = Vec::with_capacity(len);
    for chunk in cursor[..byte_len].chunks_exact(4) {
        out.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    *cursor = &cursor[byte_len..];
    Ok(out)
}
