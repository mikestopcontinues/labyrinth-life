#![allow(clippy::needless_range_loop)]

use crate::encoder::{
    ACTION_DIM, MAX_PLAYERS, MP_ENCODER_HASH_ID, RULE_DIM, STATE_DIM, V6_ACTION_DIM, V11_ACTION_DIM,
};
use crate::error::AiError;
use crate::fast_net::{
    ACTION_HIDDEN_DIM, BinaryCursor, FastLayerNorm, FastLinear, FastNet, FastResBlock, HIDDEN_DIM,
    LLNN_MAGIC, LlnnHeader, MP_MODEL_DIMS, ModelDims, ModelFamily, NUM_RES_BLOCKS, RULE_HIDDEN_DIM,
};
use lablife_nn::NnError;

const LAZ4_MAGIC: &[u8; 4] = b"LAZ4";

impl FastNet {
    /// Exhaustively validates that every parameter tensor in `FastNet` is finite (and `f16`-safe
    /// for serialized linear weight matrices) and every `LayerNorm` has finite positive `eps`.
    pub fn validate_finite(&self) -> Result<(), AiError> {
        self.rule_fc.validate_f16_finite("rule_fc")?;
        self.in_fc.validate_f16_finite("in_fc")?;
        self.in_ln.validate_finite("in_ln")?;
        for (i, blk) in self.res_blocks.iter().enumerate() {
            blk.validate_f16_finite(&format!("res_blocks[{i}]"))?;
        }
        self.trunk_ln.validate_finite("trunk_ln")?;
        self.val_fc1.validate_f16_finite("val_fc1")?;
        self.val_fc2.validate_f16_finite("val_fc2")?;
        self.state_to_act.validate_f16_finite("state_to_act")?;
        self.act_fc1.validate_f16_finite("act_fc1")?;
        self.act_ln1.validate_finite("act_ln1")?;
        self.attn_ln.validate_finite("attn_ln")?;
        self.attn_qkv.validate_f16_finite("attn_qkv")?;
        self.attn_out.validate_f16_finite("attn_out")?;
        self.act_ffn_ln.validate_finite("act_ffn_ln")?;
        self.act_ffn1.validate_f16_finite("act_ffn1")?;
        self.act_ffn2.validate_f16_finite("act_ffn2")?;
        self.act_score.validate_f16_finite("act_score")?;
        self.act_out.validate_f16_finite("act_out")?;
        Ok(())
    }

    /// Serializes to the canonical self-describing `LLNN` binary envelope (`f16` weights + `f32`
    /// biases/LayerNorms + `MP_ENCODER_HASH`).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(9_000_000);
        let dims = ModelDims {
            num_blocks: self.res_blocks.len(),
            ..MP_MODEL_DIMS
        };
        LlnnHeader::new(ModelFamily::MpAz, dims, MP_ENCODER_HASH_ID.as_u64()).write(&mut buf);
        self.write_layers(&mut buf);
        buf
    }

    fn write_layers(&self, buf: &mut Vec<u8>) {
        self.rule_fc.write_bytes_f16(buf);
        self.in_fc.write_bytes_f16(buf);
        self.in_ln.write_bytes(buf);
        for blk in &self.res_blocks {
            blk.write_bytes_f16(buf);
        }
        self.trunk_ln.write_bytes(buf);
        self.val_fc1.write_bytes_f16(buf);
        self.val_fc2.write_bytes_f16(buf);
        self.state_to_act.write_bytes_f16(buf);
        self.act_fc1.write_bytes_f16(buf);
        self.act_ln1.write_bytes(buf);
        self.attn_ln.write_bytes(buf);
        self.attn_qkv.write_bytes_f16(buf);
        self.attn_out.write_bytes_f16(buf);
        self.act_ffn_ln.write_bytes(buf);
        self.act_ffn1.write_bytes_f16(buf);
        self.act_ffn2.write_bytes_f16(buf);
        self.act_score.write_bytes_f16(buf);
        self.act_out.write_bytes_f16(buf);
    }

    fn read_layers(
        cursor: &mut BinaryCursor<'_>,
        n_blocks: usize,
        a_dim: usize,
    ) -> Result<Self, AiError> {
        let mut rule_fc = FastLinear::read_bytes_f16(cursor)?;
        let mut in_fc = FastLinear::read_bytes_f16(cursor)?;
        if a_dim < ACTION_DIM {
            // Zero stale weights on newly activated v12 FiLM & state-block columns so v11 -> v12
            // warm-start is mathematically zero-shift across rule_fc, in_fc, and act_fc1!
            const V12_RECLAIMED_RULE_COLS: [usize; 10] = [17, 19, 20, 22, 23, 38, 40, 42, 47, 63];
            for r in 0..rule_fc.out_dim {
                let row = r * rule_fc.in_dim;
                for &c in &V12_RECLAIMED_RULE_COLS {
                    if c < rule_fc.in_dim {
                        rule_fc.w_t[row + c] = 0.0;
                    }
                }
            }
            for r in 0..in_fc.out_dim {
                let row = r * in_fc.in_dim;
                for &c in &V12_RECLAIMED_RULE_COLS {
                    if c < in_fc.in_dim {
                        in_fc.w_t[row + c] = 0.0;
                    }
                }
                for c in 232..288.min(in_fc.in_dim) {
                    in_fc.w_t[row + c] = 0.0;
                }
            }
        }
        let in_ln = FastLayerNorm::read_bytes(cursor)?;
        let mut res_blocks = Vec::with_capacity(n_blocks);
        for _ in 0..n_blocks {
            res_blocks.push(FastResBlock::read_bytes_f16(cursor)?);
        }
        let trunk_ln = FastLayerNorm::read_bytes(cursor)?;
        let val_fc1 = FastLinear::read_bytes_f16(cursor)?;
        let val_fc2 = FastLinear::read_bytes_f16(cursor)?;
        let state_to_act = FastLinear::read_bytes_f16(cursor)?;
        let act_fc1_raw = FastLinear::read_bytes_f16(cursor)?;
        let act_fc1 = if a_dim < ACTION_DIM {
            act_fc1_raw.widen_inputs(ACTION_DIM, |c| c)
        } else {
            act_fc1_raw
        };
        let net = Self {
            rule_fc,
            in_fc,
            in_ln,
            res_blocks,
            trunk_ln,
            val_fc1,
            val_fc2,
            state_to_act,
            act_fc1,
            act_ln1: FastLayerNorm::read_bytes(cursor)?,
            attn_ln: FastLayerNorm::read_bytes(cursor)?,
            attn_qkv: FastLinear::read_bytes_f16(cursor)?,
            attn_out: FastLinear::read_bytes_f16(cursor)?,
            act_ffn_ln: FastLayerNorm::read_bytes(cursor)?,
            act_ffn1: FastLinear::read_bytes_f16(cursor)?,
            act_ffn2: FastLinear::read_bytes_f16(cursor)?,
            act_score: FastLinear::read_bytes_f16(cursor)?,
            act_out: FastLinear::read_bytes_f16(cursor)?,
        };
        cursor.ensure_eof()?;
        net.validate_layer_dims()?;
        Ok(net)
    }

    fn validate_layer_dims(&self) -> Result<(), NnError> {
        self.rule_fc
            .check_dims("rule_fc", RULE_DIM, RULE_HIDDEN_DIM)?;
        self.in_fc.check_dims("in_fc", STATE_DIM, HIDDEN_DIM)?;
        self.in_ln.check_dim("in_ln", HIDDEN_DIM)?;
        for (i, blk) in self.res_blocks.iter().enumerate() {
            blk.check_dims(&format!("res[{i}]"), HIDDEN_DIM, RULE_HIDDEN_DIM)?;
        }
        self.trunk_ln.check_dim("trunk_ln", HIDDEN_DIM)?;
        self.val_fc1
            .check_dims("val_fc1", HIDDEN_DIM, ACTION_HIDDEN_DIM)?;
        self.val_fc2
            .check_dims("val_fc2", ACTION_HIDDEN_DIM, MAX_PLAYERS)?;
        self.state_to_act
            .check_dims("state_to_act", HIDDEN_DIM, ACTION_HIDDEN_DIM)?;
        self.act_fc1
            .check_dims("act_fc1", ACTION_DIM, ACTION_HIDDEN_DIM)?;
        self.act_ln1.check_dim("act_ln1", ACTION_HIDDEN_DIM)?;
        self.attn_ln.check_dim("attn_ln", ACTION_HIDDEN_DIM)?;
        self.attn_qkv
            .check_dims("attn_qkv", ACTION_HIDDEN_DIM, ACTION_HIDDEN_DIM * 3)?;
        self.attn_out
            .check_dims("attn_out", ACTION_HIDDEN_DIM, ACTION_HIDDEN_DIM)?;
        self.act_ffn_ln.check_dim("act_ffn_ln", ACTION_HIDDEN_DIM)?;
        self.act_ffn1
            .check_dims("act_ffn1", ACTION_HIDDEN_DIM, ACTION_HIDDEN_DIM)?;
        self.act_ffn2
            .check_dims("act_ffn2", ACTION_HIDDEN_DIM, ACTION_HIDDEN_DIM)?;
        self.act_score
            .check_dims("act_score", ACTION_HIDDEN_DIM, 64)?;
        self.act_out.check_dims("act_out", 64, 1)?;
        Ok(())
    }

    /// Loads canonical `LLNN` weights (strictly validating `ModelFamily::MpAz`, dims, and
    /// `MP_ENCODER_HASH`) or existing `LAZ4` checkpoints (`v9`/`v10`/`v11`), widening `act_fc1`
    /// cleanly when upgrading action feature dimensions.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AiError> {
        let mut cursor = BinaryCursor::new(bytes);
        let magic = cursor.peek_bytes::<4>()?;
        if &magic == LLNN_MAGIC {
            let hdr = LlnnHeader::read(&mut cursor)?;
            hdr.validate_with_action_dims(
                ModelFamily::MpAz,
                MP_MODEL_DIMS,
                &[V6_ACTION_DIM, V11_ACTION_DIM],
                MP_ENCODER_HASH_ID.as_u64(),
            )?;
            return Self::read_layers(&mut cursor, hdr.dims.num_blocks, hdr.dims.action_dim);
        }
        if &magic == LAZ4_MAGIC {
            let _ = cursor.read_bytes::<4>()?;
            let r_dim = cursor.read_u32()? as usize;
            let s_dim = cursor.read_u32()? as usize;
            let a_dim = cursor.read_u32()? as usize;
            let h_dim = cursor.read_u32()? as usize;
            let rh_dim = cursor.read_u32()? as usize;
            let ah_dim = cursor.read_u32()? as usize;
            let n_blocks = cursor.read_u32()? as usize;
            if r_dim != RULE_DIM
                || s_dim != STATE_DIM
                || (a_dim != ACTION_DIM && a_dim != V11_ACTION_DIM && a_dim != V6_ACTION_DIM)
                || h_dim != HIDDEN_DIM
                || rh_dim != RULE_HIDDEN_DIM
                || ah_dim != ACTION_HIDDEN_DIM
                || n_blocks != NUM_RES_BLOCKS
            {
                return Err(AiError::Laz4DimensionMismatch {
                    found: format!(
                        "({r_dim},{s_dim},{a_dim},{h_dim},{rh_dim},{ah_dim},{n_blocks})"
                    ),
                    expected: format!(
                        "({RULE_DIM},{STATE_DIM},{ACTION_DIM}|{V11_ACTION_DIM}|{V6_ACTION_DIM},{HIDDEN_DIM},{RULE_HIDDEN_DIM},{ACTION_HIDDEN_DIM},{NUM_RES_BLOCKS})"
                    ),
                });
            }
            return Self::read_layers(&mut cursor, n_blocks, a_dim);
        }
        Err(AiError::InvalidWeightsHeader { got: magic })
    }

    /// Stochastic Weight Averaging (SWA): averages weights across multiple converged checkpoints
    /// for lower variance and higher peak Elo at zero inference cost.
    pub fn average(nets: &[&FastNet]) -> Result<FastNet, AiError> {
        let first = *nets.first().ok_or(AiError::EmptySwaBatch)?;
        let n_blocks = first.res_blocks.len();
        for net in nets {
            if net.res_blocks.len() != n_blocks {
                return Err(AiError::ResBlockCountMismatch {
                    expected: n_blocks,
                    found: net.res_blocks.len(),
                });
            }
        }
        let avg_lin = |f: fn(&FastNet) -> &FastLinear| -> Result<FastLinear, NnError> {
            let v: Vec<&FastLinear> = nets.iter().map(|m| f(m)).collect();
            FastLinear::average(&v)
        };
        let avg_ln = |f: fn(&FastNet) -> &FastLayerNorm| -> Result<FastLayerNorm, NnError> {
            let v: Vec<&FastLayerNorm> = nets.iter().map(|m| f(m)).collect();
            FastLayerNorm::average(&v)
        };
        let mut res_blocks = Vec::with_capacity(n_blocks);
        for i in 0..n_blocks {
            let v: Vec<&FastResBlock> = nets.iter().map(|m| &m.res_blocks[i]).collect();
            res_blocks.push(FastResBlock::average(&v)?);
        }
        Ok(FastNet {
            rule_fc: avg_lin(|m| &m.rule_fc)?,
            in_fc: avg_lin(|m| &m.in_fc)?,
            in_ln: avg_ln(|m| &m.in_ln)?,
            res_blocks,
            trunk_ln: avg_ln(|m| &m.trunk_ln)?,
            val_fc1: avg_lin(|m| &m.val_fc1)?,
            val_fc2: avg_lin(|m| &m.val_fc2)?,
            state_to_act: avg_lin(|m| &m.state_to_act)?,
            act_fc1: avg_lin(|m| &m.act_fc1)?,
            act_ln1: avg_ln(|m| &m.act_ln1)?,
            attn_ln: avg_ln(|m| &m.attn_ln)?,
            attn_qkv: avg_lin(|m| &m.attn_qkv)?,
            attn_out: avg_lin(|m| &m.attn_out)?,
            act_ffn_ln: avg_ln(|m| &m.act_ffn_ln)?,
            act_ffn1: avg_lin(|m| &m.act_ffn1)?,
            act_ffn2: avg_lin(|m| &m.act_ffn2)?,
            act_score: avg_lin(|m| &m.act_score)?,
            act_out: avg_lin(|m| &m.act_out)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::encoder::{MP_ENCODER_HASH, MP_ENCODER_HASH_ID};
    use crate::error::AiError;
    use crate::fast_net::{F16_MAX_FINITE, FastNet, f16_to_f32, f32_to_f16_sat};
    use lablife_core::EncoderHash;
    use lablife_nn::NnError;

    #[test]
    fn fast_net_validate_finite_and_reexports_work() {
        assert_eq!(MP_ENCODER_HASH_ID, EncoderHash::new(0xdadb_4720_b656_310e));
        assert_eq!(MP_ENCODER_HASH, MP_ENCODER_HASH_ID.as_u64());

        let mut net = FastNet::deterministic_random(99);
        assert!(net.validate_finite().is_ok());

        net.res_blocks[4].film_fc.w_t[7] = f32::NAN;
        let err = net.validate_finite().expect_err("must reject NaN film_fc");
        assert!(matches!(
            err,
            AiError::Nn(NnError::InvalidWeightF16 { index: 7, .. })
        ));
        assert!(
            err.to_string().contains("res_blocks[4].film_fc.w_t[7]"),
            "got: {err}"
        );

        let mut net_ovf = FastNet::deterministic_random(99);
        net_ovf.act_out.w_t[0] = F16_MAX_FINITE + 10.0;
        let err_ovf = net_ovf
            .validate_finite()
            .expect_err("must reject f16 overflow");
        let ovf_msg = err_ovf.to_string();
        assert!(ovf_msg.contains("f16-overflow") && ovf_msg.contains("act_out.w_t[0]"));

        let mut net_eps = FastNet::deterministic_random(99);
        net_eps.attn_ln.eps = 0.0;
        assert!(
            net_eps
                .validate_finite()
                .expect_err("must reject eps=0")
                .to_string()
                .contains("attn_ln")
        );

        assert_eq!(f32_to_f16_sat(f32::NAN), 0);
        assert_eq!(f16_to_f32(f32_to_f16_sat(90_000.0)), F16_MAX_FINITE);
    }
}
