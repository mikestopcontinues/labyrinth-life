#![allow(clippy::needless_range_loop)]

use crate::encoder::{ACTION_DIM, MAX_PLAYERS, MP_ENCODER_HASH_ID, RULE_DIM, STATE_DIM};
use crate::error::AiError;
use crate::fast_net::{
    ACTION_HIDDEN_DIM, BinaryCursor, FastActionSetBlock, FastLayerNorm, FastLinear, FastNet,
    FastResBlock, HIDDEN_DIM, LLNN_MAGIC, LlnnHeader, MP_MODEL_DIMS, ModelDims, ModelFamily,
    RULE_HIDDEN_DIM,
};
use lablife_nn::NnError;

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
        self.action_set.validate_f16_finite()?;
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
        self.action_set.write_bytes_f16(buf);
    }

    fn read_layers(cursor: &mut BinaryCursor<'_>, n_blocks: usize) -> Result<Self, AiError> {
        let rule_fc = FastLinear::read_bytes_f16(cursor)?;
        let in_fc = FastLinear::read_bytes_f16(cursor)?;
        let in_ln = FastLayerNorm::read_bytes(cursor)?;
        let mut res_blocks = Vec::with_capacity(n_blocks);
        for _ in 0..n_blocks {
            res_blocks.push(FastResBlock::read_bytes_f16(cursor)?);
        }
        let trunk_ln = FastLayerNorm::read_bytes(cursor)?;
        let val_fc1 = FastLinear::read_bytes_f16(cursor)?;
        let val_fc2 = FastLinear::read_bytes_f16(cursor)?;
        let state_to_act = FastLinear::read_bytes_f16(cursor)?;
        let act_fc1 = FastLinear::read_bytes_f16(cursor)?;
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
            action_set: FastActionSetBlock::read_bytes_f16(cursor)?,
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
        self.action_set.check_dims()?;
        Ok(())
    }

    /// Loads canonical `v13` `LLNN` weights (strictly validating `ModelFamily::MpAz`, dims, and
    /// `MP_ENCODER_HASH`).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AiError> {
        let mut cursor = BinaryCursor::new(bytes);
        let magic = cursor.peek_bytes::<4>()?;
        if &magic == LLNN_MAGIC {
            let hdr = LlnnHeader::read(&mut cursor)?;
            hdr.validate_with_action_dims(
                ModelFamily::MpAz,
                MP_MODEL_DIMS,
                &[],
                MP_ENCODER_HASH_ID.as_u64(),
            )?;
            return Self::read_layers(&mut cursor, hdr.dims.num_blocks);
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
        let action_sets: Vec<&FastActionSetBlock> = nets.iter().map(|m| &m.action_set).collect();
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
            action_set: FastActionSetBlock::average(&action_sets)?,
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
        assert_eq!(MP_ENCODER_HASH_ID, EncoderHash::new(0x419b_39eb_ac5b_8c57));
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
        net_ovf.action_set.act_out.w_t[0] = F16_MAX_FINITE + 10.0;
        let err_ovf = net_ovf
            .validate_finite()
            .expect_err("must reject f16 overflow");
        let ovf_msg = err_ovf.to_string();
        assert!(ovf_msg.contains("f16-overflow") && ovf_msg.contains("act_out.w_t[0]"));

        let mut net_eps = FastNet::deterministic_random(99);
        net_eps.action_set.attn_ln.eps = 0.0;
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
