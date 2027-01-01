use super::buffers::{
    METAL_NUM_SLOTS, MetalPipelines, MetalResBlock, MetalSlot, MetalWeights, build_pipeline,
    upload_all_film_f16, upload_layernorm, upload_linear_f16, upload_slice_private,
};
use crate::trainer_guards::validate_fast_net_finite;
use anyhow::{Result, anyhow, bail};
use lablife_ai::encoder::{ACTION_DIM, MAX_PLAYERS, RULE_DIM, STATE_DIM};
use lablife_ai::fast_net::{
    ACTION_HIDDEN_DIM, FastNet, HIDDEN_DIM, NUM_RES_BLOCKS, RULE_HIDDEN_DIM,
};
use lablife_nn::{FastLayerNorm, FastLinear};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBuffer, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue, MTLCreateSystemDefaultDevice,
    MTLDevice,
};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

const MSL_SOURCE: &str = include_str!("shaders.metal");

/// Native Apple Silicon Metal FP16 Packed-Token Inference Engine with `METAL_NUM_SLOTS`
/// (3) RAII-guarded ring-buffer slots.
pub struct MetalFastNetEngine {
    pub(super) queues: [Retained<ProtocolObject<dyn MTLCommandQueue>>; METAL_NUM_SLOTS],
    pub(super) pipelines: MetalPipelines,
    pub(super) weights: MetalWeights,
    pub(super) slots: [MetalSlot; METAL_NUM_SLOTS],
    pub(super) slot_busy: Arc<[AtomicBool; METAL_NUM_SLOTS]>,
}

fn validate_fast_net_dims(net: &FastNet) -> Result<()> {
    if net.res_blocks.len() != NUM_RES_BLOCKS {
        bail!(
            "MetalFastNetEngine: expected {NUM_RES_BLOCKS} res_blocks, got {}",
            net.res_blocks.len()
        );
    }
    let check_lin = |name: &str, lin: &FastLinear, exp_in: usize, exp_out: usize| -> Result<()> {
        lin.check_dims(name, exp_in, exp_out)
            .map_err(|e| anyhow!("MetalFastNetEngine: {e}"))?;
        if lin.w_t.len() != exp_in * exp_out {
            bail!(
                "MetalFastNetEngine: {name}.w_t len {} != {}",
                lin.w_t.len(),
                exp_in * exp_out
            );
        }
        if lin.b.len() != exp_out {
            bail!(
                "MetalFastNetEngine: {name}.b len {} != {exp_out}",
                lin.b.len()
            );
        }
        Ok(())
    };
    let check_ln = |name: &str, ln: &FastLayerNorm, exp_dim: usize| -> Result<()> {
        ln.check_dim(name, exp_dim)
            .map_err(|e| anyhow!("MetalFastNetEngine: {e}"))
    };

    check_lin("rule_fc", &net.rule_fc, RULE_DIM, RULE_HIDDEN_DIM)?;
    check_lin("in_fc", &net.in_fc, STATE_DIM, HIDDEN_DIM)?;
    check_ln("in_ln", &net.in_ln, HIDDEN_DIM)?;
    for (i, rb) in net.res_blocks.iter().enumerate() {
        check_ln(&format!("res[{i}].ln1"), &rb.ln1, HIDDEN_DIM)?;
        check_lin(&format!("res[{i}].fc1"), &rb.fc1, HIDDEN_DIM, HIDDEN_DIM)?;
        check_ln(&format!("res[{i}].ln2"), &rb.ln2, HIDDEN_DIM)?;
        check_lin(
            &format!("res[{i}].film_fc"),
            &rb.film_fc,
            RULE_HIDDEN_DIM,
            HIDDEN_DIM * 2,
        )?;
        check_lin(&format!("res[{i}].fc2"), &rb.fc2, HIDDEN_DIM, HIDDEN_DIM)?;
    }
    check_ln("trunk_ln", &net.trunk_ln, HIDDEN_DIM)?;
    check_lin("val_fc1", &net.val_fc1, HIDDEN_DIM, ACTION_HIDDEN_DIM)?;
    check_lin("val_fc2", &net.val_fc2, ACTION_HIDDEN_DIM, MAX_PLAYERS)?;
    check_lin(
        "state_to_act",
        &net.state_to_act,
        HIDDEN_DIM,
        ACTION_HIDDEN_DIM,
    )?;
    check_lin("act_fc1", &net.act_fc1, ACTION_DIM, ACTION_HIDDEN_DIM)?;
    check_ln("act_ln1", &net.act_ln1, ACTION_HIDDEN_DIM)?;
    let aset = &net.action_set;
    check_ln("attn_ln", &aset.attn_ln, ACTION_HIDDEN_DIM)?;
    check_lin(
        "attn_qkv",
        &aset.attn_qkv,
        ACTION_HIDDEN_DIM,
        ACTION_HIDDEN_DIM * 3,
    )?;
    check_lin(
        "attn_out",
        &aset.attn_out,
        ACTION_HIDDEN_DIM,
        ACTION_HIDDEN_DIM,
    )?;
    check_ln("act_ffn_ln", &aset.act_ffn_ln, ACTION_HIDDEN_DIM)?;
    check_lin(
        "act_ffn1",
        &aset.act_ffn1,
        ACTION_HIDDEN_DIM,
        ACTION_HIDDEN_DIM,
    )?;
    check_lin(
        "act_ffn2",
        &aset.act_ffn2,
        ACTION_HIDDEN_DIM,
        ACTION_HIDDEN_DIM,
    )?;
    check_lin("act_score", &aset.act_score, ACTION_HIDDEN_DIM, 64)?;
    check_lin("act_out", &aset.act_out, 64, 1)?;
    Ok(())
}

impl MetalFastNetEngine {
    pub fn try_new(net: &FastNet) -> Result<Option<Self>> {
        // Exhaustively validate EVERY tensor dimension against hardcoded MSL kernel & buffer strides
        // so mismatched custom networks fail cleanly at startup instead of causing GPU OOB writes!
        validate_fast_net_dims(net)?;
        validate_fast_net_finite(net).map_err(|e| anyhow!("MetalFastNetEngine: {e}"))?;

        autoreleasepool(|_| {
            let Some(device) = MTLCreateSystemDefaultDevice() else {
                return Ok(None);
            };
            let Some(queue0) = device.newCommandQueue() else {
                return Ok(None);
            };
            let Some(queue1) = device.newCommandQueue() else {
                return Ok(None);
            };
            let Some(queue2) = device.newCommandQueue() else {
                return Ok(None);
            };

            let src = NSString::from_str(MSL_SOURCE);
            let lib = device
                .newLibraryWithSource_options_error(&src, None)
                .map_err(|e| anyhow!("compile Metal MSL library failed: {e:?}"))?;

            let pipelines = MetalPipelines {
                gemm_plain: build_pipeline(&device, &lib, "gemm_f16_plain")?,
                gemm_gelu: build_pipeline(&device, &lib, "gemm_f16_gelu")?,
                gemm_resid: build_pipeline(&device, &lib, "gemm_f16_resid")?,
                gemm_plain_64x64: build_pipeline(&device, &lib, "gemm_f16_plain_64x64")?,
                gemm_gelu_64x64: build_pipeline(&device, &lib, "gemm_f16_gelu_64x64")?,
                gemm_resid_64x64: build_pipeline(&device, &lib, "gemm_f16_resid_64x64")?,
                gemm_plain_16x32: build_pipeline(&device, &lib, "gemm_f16_plain_16x32")?,
                gemm_gelu_16x32: build_pipeline(&device, &lib, "gemm_f16_gelu_16x32")?,
                gemm_resid_16x32: build_pipeline(&device, &lib, "gemm_f16_resid_16x32")?,
                gemm_val_fc2_softmax: build_pipeline(&device, &lib, "gemm_val_fc2_softmax_f32")?,
                gemm_act_score_out: build_pipeline(&device, &lib, "gemm_act_score_out_f32")?,
                ln128_plain: build_pipeline(&device, &lib, "layernorm_128_f16_plain")?,
                ln512_plain: build_pipeline(&device, &lib, "layernorm_512_f16_plain")?,
                ln512_gelu: build_pipeline(&device, &lib, "layernorm_512_f16_gelu")?,
                ln512_film_gelu: build_pipeline(&device, &lib, "layernorm_512_film_gelu_f16")?,
                act_ln1_add_state_gelu_and_attn_ln: build_pipeline(
                    &device,
                    &lib,
                    "act_ln1_add_state_gelu_and_attn_ln_f16",
                )?,
                ragged_mha: build_pipeline(&device, &lib, "ragged_mha_4h_32d_f16")?,
            };

            let blit_cmd = queue0
                .commandBuffer()
                .ok_or_else(|| anyhow!("allocate Metal blit command buffer"))?;
            let blit = blit_cmd
                .blitCommandEncoder()
                .ok_or_else(|| anyhow!("create Metal blit encoder"))?;
            let mut staging_keepalive: Vec<Retained<ProtocolObject<dyn MTLBuffer>>> =
                Vec::with_capacity(96);

            let mut res_blocks = Vec::with_capacity(net.res_blocks.len());
            for rb in &net.res_blocks {
                res_blocks.push(MetalResBlock {
                    ln1: upload_layernorm(&device, &blit, &mut staging_keepalive, &rb.ln1)?,
                    fc1: upload_linear_f16(&device, &blit, &mut staging_keepalive, &rb.fc1)?,
                    ln2: upload_layernorm(&device, &blit, &mut staging_keepalive, &rb.ln2)?,
                    fc2: upload_linear_f16(&device, &blit, &mut staging_keepalive, &rb.fc2)?,
                });
            }

            let weights = MetalWeights {
                rule_fc: upload_linear_f16(&device, &blit, &mut staging_keepalive, &net.rule_fc)?,
                all_film_fc: upload_all_film_f16(&device, &blit, &mut staging_keepalive, net)?,
                in_fc: upload_linear_f16(&device, &blit, &mut staging_keepalive, &net.in_fc)?,
                in_ln: upload_layernorm(&device, &blit, &mut staging_keepalive, &net.in_ln)?,
                res_blocks,
                trunk_ln: upload_layernorm(&device, &blit, &mut staging_keepalive, &net.trunk_ln)?,
                val_fc1: upload_linear_f16(&device, &blit, &mut staging_keepalive, &net.val_fc1)?,
                val_fc2: upload_linear_f16(&device, &blit, &mut staging_keepalive, &net.val_fc2)?,
                state_to_act: upload_linear_f16(
                    &device,
                    &blit,
                    &mut staging_keepalive,
                    &net.state_to_act,
                )?,
                act_fc1: upload_linear_f16(&device, &blit, &mut staging_keepalive, &net.act_fc1)?,
                act_ln1: upload_layernorm(&device, &blit, &mut staging_keepalive, &net.act_ln1)?,
                attn_ln: upload_layernorm(
                    &device,
                    &blit,
                    &mut staging_keepalive,
                    &net.action_set.attn_ln,
                )?,
                attn_qkv: upload_linear_f16(
                    &device,
                    &blit,
                    &mut staging_keepalive,
                    &net.action_set.attn_qkv,
                )?,
                attn_out: upload_linear_f16(
                    &device,
                    &blit,
                    &mut staging_keepalive,
                    &net.action_set.attn_out,
                )?,
                act_ffn_ln: upload_layernorm(
                    &device,
                    &blit,
                    &mut staging_keepalive,
                    &net.action_set.act_ffn_ln,
                )?,
                act_ffn1: upload_linear_f16(
                    &device,
                    &blit,
                    &mut staging_keepalive,
                    &net.action_set.act_ffn1,
                )?,
                act_ffn2: upload_linear_f16(
                    &device,
                    &blit,
                    &mut staging_keepalive,
                    &net.action_set.act_ffn2,
                )?,
                act_score: upload_linear_f16(
                    &device,
                    &blit,
                    &mut staging_keepalive,
                    &net.action_set.act_score,
                )?,
                act_out_w_f32: upload_slice_private(
                    &device,
                    &blit,
                    &mut staging_keepalive,
                    &net.action_set.act_out.w_t,
                )?,
                act_out_b_f32: upload_slice_private(
                    &device,
                    &blit,
                    &mut staging_keepalive,
                    &net.action_set.act_out.b,
                )?,
            };
            blit.endEncoding();
            blit_cmd.commit();
            blit_cmd.waitUntilCompleted();
            if let Some(err) = blit_cmd.error() {
                bail!("Metal weight upload blit failed: {err:?}");
            }
            drop(staging_keepalive);

            let slots = [
                MetalSlot::new(&device)?,
                MetalSlot::new(&device)?,
                MetalSlot::new(&device)?,
            ];
            let slot_busy = Arc::new(std::array::from_fn(|_| AtomicBool::new(false)));
            Ok(Some(Self {
                queues: [queue0, queue1, queue2],
                pipelines,
                weights,
                slots,
                slot_busy,
            }))
        })
    }

    pub fn new(net: &FastNet) -> Result<Self> {
        Self::try_new(net)?.ok_or_else(|| anyhow!("no Apple Silicon Metal GPU device found"))
    }
}
