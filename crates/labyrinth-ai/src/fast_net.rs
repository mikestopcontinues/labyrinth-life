use crate::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};

pub const HIDDEN_DIM: usize = 320;
pub const ACTION_HIDDEN_DIM: usize = 160;

const LAZ2_MAGIC: &[u8; 4] = b"LAZ2";

/// Pure-Rust IEEE-754 binary16 (f16) encoder for compact WASM weight serialization (~2 MB).
#[inline]
pub fn f32_to_f16(val: f32) -> u16 {
    let bits = val.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let mant = bits & 0x007f_ffff;

    if exp == 255 {
        // Inf or NaN
        return sign | 0x7c00 | if mant != 0 { 0x0200 } else { 0 };
    }
    let new_exp = exp - 127 + 15;
    if new_exp >= 31 {
        return sign | 0x7c00; // overflow -> inf
    }
    if new_exp <= 0 {
        if new_exp < -10 {
            return sign; // underflow -> 0
        }
        let shifted = (mant | 0x0080_0000) >> (14 - new_exp);
        return sign | (shifted as u16);
    }
    let rounded = (mant + 0x0000_1000) >> 13;
    if rounded >= 0x0400 {
        let bumped = new_exp + 1;
        if bumped >= 31 {
            return sign | 0x7c00;
        }
        return sign | ((bumped as u16) << 10);
    }
    sign | ((new_exp as u16) << 10) | (rounded as u16)
}

/// Pure-Rust IEEE-754 binary16 (f16) decoder.
#[inline]
pub fn f16_to_f32(h: u16) -> f32 {
    let sign = ((h & 0x8000) as u32) << 16;
    let exp = ((h >> 10) & 0x1f) as u32;
    let mant = (h & 0x03ff) as u32;

    if exp == 0 {
        if mant == 0 {
            return f32::from_bits(sign);
        }
        let mut m = mant;
        let mut e = 127i32 - 14;
        while (m & 0x0400) == 0 {
            m <<= 1;
            e -= 1;
        }
        m &= 0x03ff;
        return f32::from_bits(sign | ((e as u32) << 23) | (m << 13));
    }
    if exp == 31 {
        return f32::from_bits(sign | 0x7f80_0000 | (mant << 13));
    }
    f32::from_bits(sign | ((exp + 127 - 15) << 23) | (mant << 13))
}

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

    fn write_bytes_f16(&self, buf: &mut Vec<u8>) {
        buf.extend_from_slice(&(self.in_dim as u32).to_le_bytes());
        buf.extend_from_slice(&(self.out_dim as u32).to_le_bytes());
        for &v in &self.w_t {
            buf.extend_from_slice(&f32_to_f16(v).to_le_bytes());
        }
        for &v in &self.b {
            buf.extend_from_slice(&v.to_le_bytes());
        }
    }

    fn read_bytes_f16(cursor: &mut &[u8]) -> Result<Self, String> {
        let in_dim = read_u32(cursor)? as usize;
        let out_dim = read_u32(cursor)? as usize;
        let w_t = read_f16_vec(cursor, in_dim * out_dim)?;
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

    fn write_bytes_f16(&self, buf: &mut Vec<u8>) {
        self.fc1.write_bytes_f16(buf);
        self.ln1.write_bytes(buf);
        self.fc2.write_bytes_f16(buf);
        self.ln2.write_bytes(buf);
    }

    fn read_bytes_f16(cursor: &mut &[u8]) -> Result<Self, String> {
        Ok(Self {
            fc1: FastLinear::read_bytes_f16(cursor)?,
            ln1: FastLayerNorm::read_bytes(cursor)?,
            fc2: FastLinear::read_bytes_f16(cursor)?,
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

/// Zero-dependency pure-Rust f32 inference mirror of the 4×320 `LabyrinthNet`.
/// Serializes to compact `LAZ2` (`f16` weights + `f32` biases/LayerNorms, ~2.0 MB).
#[derive(Clone, Debug)]
pub struct FastNet {
    pub in_fc: FastLinear,
    pub in_ln: FastLayerNorm,
    pub res1: FastResBlock,
    pub res2: FastResBlock,
    pub res3: FastResBlock,
    pub res4: FastResBlock,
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
        let mut ha = [0.0f32; HIDDEN_DIM];
        let mut hb = [0.0f32; HIDDEN_DIM];
        let mut scratch = [0.0f32; HIDDEN_DIM];

        self.in_fc.forward(state_feat, &mut ha);
        self.in_ln.forward_in_place(&mut ha);
        gelu_in_place(&mut ha);
        self.res1.forward(&ha, &mut hb, &mut scratch);
        self.res2.forward(&hb, &mut ha, &mut scratch);
        self.res3.forward(&ha, &mut hb, &mut scratch);
        self.res4.forward(&hb, &mut ha, &mut scratch);

        let mut vh = [0.0f32; ACTION_HIDDEN_DIM];
        let mut v_logits = [0.0f32; MAX_PLAYERS];
        self.val_fc1.forward(&ha, &mut vh);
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
        self.state_to_act.forward(&ha, &mut s_proj);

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

    /// Serialize to compact `LAZ2` binary format (`f16` linear weights + `f32` biases/LayerNorms).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(2_200_000);
        buf.extend_from_slice(LAZ2_MAGIC);
        buf.extend_from_slice(&(STATE_DIM as u32).to_le_bytes());
        buf.extend_from_slice(&(ACTION_DIM as u32).to_le_bytes());
        buf.extend_from_slice(&(HIDDEN_DIM as u32).to_le_bytes());
        buf.extend_from_slice(&(ACTION_HIDDEN_DIM as u32).to_le_bytes());
        self.in_fc.write_bytes_f16(&mut buf);
        self.in_ln.write_bytes(&mut buf);
        self.res1.write_bytes_f16(&mut buf);
        self.res2.write_bytes_f16(&mut buf);
        self.res3.write_bytes_f16(&mut buf);
        self.res4.write_bytes_f16(&mut buf);
        self.val_fc1.write_bytes_f16(&mut buf);
        self.val_fc2.write_bytes_f16(&mut buf);
        self.state_to_act.write_bytes_f16(&mut buf);
        self.act_fc1.write_bytes_f16(&mut buf);
        self.act_ln1.write_bytes(&mut buf);
        self.act_fc2.write_bytes_f16(&mut buf);
        self.act_out.write_bytes_f16(&mut buf);
        buf
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 20 || &bytes[..4] != LAZ2_MAGIC {
            return Err("Invalid LAZ2 weights header".to_string());
        }
        let mut cursor = &bytes[4..];
        let s_dim = read_u32(&mut cursor)? as usize;
        let a_dim = read_u32(&mut cursor)? as usize;
        let h_dim = read_u32(&mut cursor)? as usize;
        let ah_dim = read_u32(&mut cursor)? as usize;
        if s_dim != STATE_DIM
            || a_dim != ACTION_DIM
            || h_dim != HIDDEN_DIM
            || ah_dim != ACTION_HIDDEN_DIM
        {
            return Err(format!(
                "LAZ2 dimension mismatch: file has ({s_dim},{a_dim},{h_dim},{ah_dim}), expected ({STATE_DIM},{ACTION_DIM},{HIDDEN_DIM},{ACTION_HIDDEN_DIM})"
            ));
        }
        Ok(Self {
            in_fc: FastLinear::read_bytes_f16(&mut cursor)?,
            in_ln: FastLayerNorm::read_bytes(&mut cursor)?,
            res1: FastResBlock::read_bytes_f16(&mut cursor)?,
            res2: FastResBlock::read_bytes_f16(&mut cursor)?,
            res3: FastResBlock::read_bytes_f16(&mut cursor)?,
            res4: FastResBlock::read_bytes_f16(&mut cursor)?,
            val_fc1: FastLinear::read_bytes_f16(&mut cursor)?,
            val_fc2: FastLinear::read_bytes_f16(&mut cursor)?,
            state_to_act: FastLinear::read_bytes_f16(&mut cursor)?,
            act_fc1: FastLinear::read_bytes_f16(&mut cursor)?,
            act_ln1: FastLayerNorm::read_bytes(&mut cursor)?,
            act_fc2: FastLinear::read_bytes_f16(&mut cursor)?,
            act_out: FastLinear::read_bytes_f16(&mut cursor)?,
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

fn read_f16_vec(cursor: &mut &[u8], len: usize) -> Result<Vec<f32>, String> {
    let byte_len = len * 2;
    if cursor.len() < byte_len {
        return Err(format!("Unexpected EOF reading {len} f16s"));
    }
    let mut out = Vec::with_capacity(len);
    for chunk in cursor[..byte_len].chunks_exact(2) {
        out.push(f16_to_f32(u16::from_le_bytes([chunk[0], chunk[1]])));
    }
    *cursor = &cursor[byte_len..];
    Ok(out)
}
