use super::pack::{ACT_K_PAD, ALL_FILM_OUT_DIM, METAL_MAX_B, METAL_MAX_T, RULE_K_PAD, STATE_K_PAD};
use crate::trainer_guards::{validate_fast_linear_finite, validate_fast_ln_finite};
use anyhow::{Result, anyhow};
use lablife_ai::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};
use lablife_ai::fast_net::{ACTION_HIDDEN_DIM, FastNet, HIDDEN_DIM, RULE_HIDDEN_DIM};
use lablife_nn::{FastLayerNorm, FastLinear, f32_to_f16_sat};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLBuffer, MTLCommandBuffer, MTLComputeCommandEncoder,
    MTLComputePipelineState, MTLDevice, MTLLibrary, MTLResourceOptions,
};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct GemmParams {
    pub(super) m: u32,
    pub(super) n: u32,
    pub(super) k: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct LnParams {
    pub(super) rows: u32,
    pub(super) blk_idx: u32,
    pub(super) eps: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct FusedActLnParams {
    pub(super) rows: u32,
    pub(super) eps1: f32,
    pub(super) eps2: f32,
}

pub(super) struct MetalLinear {
    pub(super) w_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) b_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) k_pad: usize,
    pub(super) n_pad: usize,
}

pub(super) struct MetalLayerNorm {
    pub(super) gamma_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) beta_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) dim: usize,
    pub(super) eps: f32,
}

pub(super) struct MetalResBlock {
    pub(super) ln1: MetalLayerNorm,
    pub(super) fc1: MetalLinear,
    pub(super) ln2: MetalLayerNorm,
    pub(super) fc2: MetalLinear,
}

pub(super) struct MetalWeights {
    pub(super) rule_fc: MetalLinear,
    pub(super) all_film_fc: MetalLinear,
    pub(super) in_fc: MetalLinear,
    pub(super) in_ln: MetalLayerNorm,
    pub(super) res_blocks: Vec<MetalResBlock>,
    pub(super) trunk_ln: MetalLayerNorm,
    pub(super) val_fc1: MetalLinear,
    pub(super) val_fc2: MetalLinear,
    pub(super) state_to_act: MetalLinear,
    pub(super) act_fc1: MetalLinear,
    pub(super) act_ln1: MetalLayerNorm,
    pub(super) attn_ln: MetalLayerNorm,
    pub(super) attn_qkv: MetalLinear,
    pub(super) attn_out: MetalLinear,
    pub(super) act_ffn_ln: MetalLayerNorm,
    pub(super) act_ffn1: MetalLinear,
    pub(super) act_ffn2: MetalLinear,
    pub(super) act_score: MetalLinear,
    pub(super) act_out_w_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) act_out_b_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
}

pub(super) struct MetalPipelines {
    pub(super) gemm_plain: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(super) gemm_gelu: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(super) gemm_resid: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(super) gemm_plain_64x64: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(super) gemm_gelu_64x64: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(super) gemm_resid_64x64: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(super) gemm_plain_16x32: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(super) gemm_gelu_16x32: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(super) gemm_resid_16x32: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(super) gemm_val_fc2_softmax: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(super) gemm_act_score_out: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(super) ln128_plain: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(super) ln512_plain: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(super) ln512_gelu: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(super) ln512_film_gelu: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(super) act_ln1_add_state_gelu_and_attn_ln:
        Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(super) ragged_mha: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
}

pub(super) struct MetalSlot {
    // Host-written FP16 padded inputs & metadata (`MTLStorageModeShared` zero-copy unified memory)
    pub(super) states_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) rule_in_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) rule_owner_u32: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) actions_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) tok_offset_u32: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) tok_len_u32: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) tok_owner_u32: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) player_counts_u32: Retained<ProtocolObject<dyn MTLBuffer>>,

    // Intermediate GPU-only FP16/FP32 activations (`MTLStorageModePrivate` — zero CPU coherency overhead!)
    pub(super) rule_emb_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) ha_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) hb_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) s1_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) s2_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) all_film_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) vh_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) s_proj_f16: Retained<ProtocolObject<dyn MTLBuffer>>,

    pub(super) tokens_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) ln_tokens_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) qkv_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) attn_concat_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) ffn_h_f16: Retained<ProtocolObject<dyn MTLBuffer>>,

    // Host-read outputs (`MTLStorageModeShared` zero-copy unified memory)
    pub(super) v_probs_out_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(super) logits_out_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
}

/// Flat zero-fragmentation GPU batch output (`1` contiguous `logits_flat` buffer instead of `B` Vecs).
pub struct MetalFlatOutputs {
    pub v_probs: Vec<[f32; MAX_PLAYERS]>,
    pub logits_flat: Vec<f32>,
    pub tok_lens: Vec<u16>,
}

/// Number of independent ring-buffer slots per `MetalFastNetEngine` (triple-buffered so CPU
/// packing of slot `k+2` overlaps GPU execution of slots `k` and `k+1`).
pub const METAL_NUM_SLOTS: usize = 3;

/// Non-blocking RAII handle for an in-flight Metal FP16 command buffer executing on one ring slot.
/// Enforces exclusive slot ownership: if dropped early (e.g. during panic unwind), waits for GPU
/// completion before releasing `slot_busy[slot_idx]`, preventing any CPU/GPU `StorageModeShared` race!
pub struct MetalInFlight {
    pub(super) slot_idx: usize,
    pub(super) b_count: usize,
    pub(super) t_count: usize,
    pub(super) tok_lens: Vec<usize>,
    pub(super) cmd_buf: Retained<ProtocolObject<dyn MTLCommandBuffer>>,
    pub(super) slot_busy: Arc<[AtomicBool; METAL_NUM_SLOTS]>,
    pub(super) completed: bool,
}

impl Drop for MetalInFlight {
    fn drop(&mut self) {
        if !self.completed {
            autoreleasepool(|_| {
                self.cmd_buf.waitUntilCompleted();
            });
            self.slot_busy[self.slot_idx].store(false, Ordering::Release);
            self.completed = true;
        }
    }
}

/// Packed leaf input slice for `MetalFastNetEngine::submit_slot`.
#[derive(Clone, Copy)]
pub struct MetalLeafInput<'a> {
    pub state: &'a [f32; STATE_DIM],
    pub actions: &'a [[f32; ACTION_DIM]],
    pub player_count: usize,
}

/// Pre-packed contiguous FP16 slab slice produced on worker CPU cores for zero-conversion bulk copy.
#[derive(Clone, Copy)]
pub struct MetalF16SlabSlice<'a> {
    pub states_f16: &'a [u16],
    pub actions_f16: &'a [u16],
    pub tok_lens: &'a [u16],
    pub player_counts: &'a [u8],
}

pub(super) fn alloc_shared_buf(
    device: &ProtocolObject<dyn MTLDevice>,
    bytes: usize,
) -> Result<Retained<ProtocolObject<dyn MTLBuffer>>> {
    let aligned = bytes.max(64);
    device
        .newBufferWithLength_options(
            aligned,
            MTLResourceOptions::StorageModeShared | MTLResourceOptions::HazardTrackingModeUntracked,
        )
        .ok_or_else(|| anyhow!("allocate Metal shared buffer ({aligned} bytes)"))
}

pub(super) fn alloc_private_buf(
    device: &ProtocolObject<dyn MTLDevice>,
    bytes: usize,
) -> Result<Retained<ProtocolObject<dyn MTLBuffer>>> {
    let aligned = bytes.max(64);
    device
        .newBufferWithLength_options(
            aligned,
            MTLResourceOptions::StorageModePrivate
                | MTLResourceOptions::HazardTrackingModeUntracked,
        )
        .ok_or_else(|| anyhow!("allocate Metal private buffer ({aligned} bytes)"))
}

/// Uploads a read-only weight/norm slice into a GPU-private (`StorageModePrivate`) buffer via
/// a one-shot blit encoder, keeping staging buffers alive until `cmd_buf.waitUntilCompleted()`.
pub(super) fn upload_slice_private<T: Copy>(
    device: &ProtocolObject<dyn MTLDevice>,
    blit: &ProtocolObject<dyn MTLBlitCommandEncoder>,
    staging_keepalive: &mut Vec<Retained<ProtocolObject<dyn MTLBuffer>>>,
    data: &[T],
) -> Result<Retained<ProtocolObject<dyn MTLBuffer>>> {
    let byte_len = std::mem::size_of_val(data).max(64);
    let src = alloc_shared_buf(device, byte_len)?;
    if !data.is_empty() {
        // SAFETY: `src` is freshly allocated with at least `size_of_val(data)` bytes in Shared mode.
        unsafe {
            let dst = src.contents().as_ptr().cast::<T>();
            std::ptr::copy_nonoverlapping(data.as_ptr(), dst, data.len());
        }
    }
    let dst_priv = alloc_private_buf(device, byte_len)?;
    // SAFETY: both `src` and `dst_priv` have length >= `byte_len`, and `src` is held in `staging_keepalive`
    // until the blit command buffer finishes.
    unsafe {
        blit.copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
            &src, 0, &dst_priv, 0, byte_len,
        );
    }
    staging_keepalive.push(src);
    Ok(dst_priv)
}

pub(super) fn upload_linear_f16(
    device: &ProtocolObject<dyn MTLDevice>,
    blit: &ProtocolObject<dyn MTLBlitCommandEncoder>,
    staging_keepalive: &mut Vec<Retained<ProtocolObject<dyn MTLBuffer>>>,
    lin: &FastLinear,
) -> Result<MetalLinear> {
    validate_fast_linear_finite("upload_linear_f16", lin)
        .map_err(|e| anyhow!("MetalFastNetEngine: {e}"))?;
    let k_pad = lin.in_dim.div_ceil(32) * 32;
    let n_pad = lin.out_dim.div_ceil(32) * 32;
    // FastLinear stores w_t as `[out_dim, in_dim]`. Transpose to `[k_pad, n_pad]` FP16 once on upload!
    let mut w_f16 = vec![0u16; k_pad * n_pad];
    for n in 0..lin.out_dim {
        let row = &lin.w_t[n * lin.in_dim..(n + 1) * lin.in_dim];
        for (k, &v) in row.iter().enumerate() {
            w_f16[k * n_pad + n] = f32_to_f16_sat(v);
        }
    }
    let mut b_f32 = vec![0.0f32; n_pad];
    b_f32[..lin.out_dim].copy_from_slice(&lin.b);
    Ok(MetalLinear {
        w_f16: upload_slice_private(device, blit, staging_keepalive, &w_f16)?,
        b_f32: upload_slice_private(device, blit, staging_keepalive, &b_f32)?,
        k_pad,
        n_pad,
    })
}

/// Concatenates all 6 `res_blocks[0..6].film_fc` layers along `N` into ONE `[64, 6144]` FP16 GEMM.
pub(super) fn upload_all_film_f16(
    device: &ProtocolObject<dyn MTLDevice>,
    blit: &ProtocolObject<dyn MTLBlitCommandEncoder>,
    staging_keepalive: &mut Vec<Retained<ProtocolObject<dyn MTLBuffer>>>,
    net: &FastNet,
) -> Result<MetalLinear> {
    let k_pad = RULE_HIDDEN_DIM.div_ceil(32) * 32;
    let per_blk_n = HIDDEN_DIM * 2;
    let n_pad = ALL_FILM_OUT_DIM;
    let mut w_f16 = vec![0u16; k_pad * n_pad];
    let mut b_f32 = vec![0.0f32; n_pad];
    for (bi, rb) in net.res_blocks.iter().enumerate() {
        validate_fast_linear_finite("all_film_fc", &rb.film_fc)
            .map_err(|e| anyhow!("MetalFastNetEngine: {e}"))?;
        let n_off = bi * per_blk_n;
        for n_local in 0..per_blk_n {
            let row = &rb.film_fc.w_t[n_local * RULE_HIDDEN_DIM..(n_local + 1) * RULE_HIDDEN_DIM];
            let n_glob = n_off + n_local;
            for (k, &v) in row.iter().enumerate() {
                w_f16[k * n_pad + n_glob] = f32_to_f16_sat(v);
            }
            b_f32[n_glob] = rb.film_fc.b[n_local];
        }
    }
    Ok(MetalLinear {
        w_f16: upload_slice_private(device, blit, staging_keepalive, &w_f16)?,
        b_f32: upload_slice_private(device, blit, staging_keepalive, &b_f32)?,
        k_pad,
        n_pad,
    })
}

pub(super) fn upload_layernorm(
    device: &ProtocolObject<dyn MTLDevice>,
    blit: &ProtocolObject<dyn MTLBlitCommandEncoder>,
    staging_keepalive: &mut Vec<Retained<ProtocolObject<dyn MTLBuffer>>>,
    ln: &FastLayerNorm,
) -> Result<MetalLayerNorm> {
    validate_fast_ln_finite("upload_layernorm", ln)
        .map_err(|e| anyhow!("MetalFastNetEngine: {e}"))?;
    Ok(MetalLayerNorm {
        gamma_f32: upload_slice_private(device, blit, staging_keepalive, &ln.gamma)?,
        beta_f32: upload_slice_private(device, blit, staging_keepalive, &ln.beta)?,
        dim: ln.gamma.len(),
        eps: ln.eps,
    })
}

pub(super) fn build_pipeline(
    device: &ProtocolObject<dyn MTLDevice>,
    lib: &ProtocolObject<dyn MTLLibrary>,
    name: &str,
) -> Result<Retained<ProtocolObject<dyn MTLComputePipelineState>>> {
    let ns = NSString::from_str(name);
    let func = lib
        .newFunctionWithName(&ns)
        .ok_or_else(|| anyhow!("MSL function `{name}` not found"))?;
    device
        .newComputePipelineStateWithFunction_error(&func)
        .map_err(|e| anyhow!("build Metal pipeline `{name}` failed: {e:?}"))
}

pub(super) fn set_params<T: Copy>(
    enc: &ProtocolObject<dyn MTLComputeCommandEncoder>,
    val: &T,
    idx: usize,
) {
    // SAFETY: `val` is a plain `#[repr(C)] Copy` struct valid for the duration of `setBytes`.
    unsafe {
        let ptr = NonNull::from(val).cast::<c_void>();
        enc.setBytes_length_atIndex(ptr, std::mem::size_of::<T>(), idx);
    }
}

pub(super) fn set_buf(
    enc: &ProtocolObject<dyn MTLComputeCommandEncoder>,
    buf: &ProtocolObject<dyn MTLBuffer>,
    idx: usize,
) {
    // SAFETY: buffer lifetime is guaranteed until `waitUntilCompleted` on the owning command buffer.
    unsafe {
        enc.setBuffer_offset_atIndex(Some(buf), 0, idx);
    }
}

impl MetalSlot {
    pub(super) fn new(device: &ProtocolObject<dyn MTLDevice>) -> Result<Self> {
        Ok(Self {
            states_f16: alloc_shared_buf(device, METAL_MAX_B * STATE_K_PAD * 2)?,
            rule_in_f16: alloc_shared_buf(device, METAL_MAX_B * RULE_K_PAD * 2)?,
            rule_owner_u32: alloc_shared_buf(device, METAL_MAX_B * 4)?,
            actions_f16: alloc_shared_buf(device, METAL_MAX_T * ACT_K_PAD * 2)?,
            tok_offset_u32: alloc_shared_buf(device, METAL_MAX_B * 4)?,
            tok_len_u32: alloc_shared_buf(device, METAL_MAX_B * 4)?,
            tok_owner_u32: alloc_shared_buf(device, METAL_MAX_T * 4)?,
            player_counts_u32: alloc_shared_buf(device, METAL_MAX_B * 4)?,

            rule_emb_f16: alloc_private_buf(device, METAL_MAX_B * RULE_HIDDEN_DIM * 2)?,
            ha_f16: alloc_private_buf(device, METAL_MAX_B * HIDDEN_DIM * 2)?,
            hb_f16: alloc_private_buf(device, METAL_MAX_B * HIDDEN_DIM * 2)?,
            s1_f16: alloc_private_buf(device, METAL_MAX_B * HIDDEN_DIM * 2)?,
            s2_f16: alloc_private_buf(device, METAL_MAX_B * HIDDEN_DIM * 2)?,
            all_film_f16: alloc_private_buf(device, METAL_MAX_B * ALL_FILM_OUT_DIM * 2)?,
            vh_f16: alloc_private_buf(device, METAL_MAX_B * ACTION_HIDDEN_DIM * 2)?,
            s_proj_f16: alloc_private_buf(device, METAL_MAX_B * ACTION_HIDDEN_DIM * 2)?,

            tokens_f16: alloc_private_buf(device, METAL_MAX_T * ACTION_HIDDEN_DIM * 2)?,
            ln_tokens_f16: alloc_private_buf(device, METAL_MAX_T * ACTION_HIDDEN_DIM * 2)?,
            qkv_f16: alloc_private_buf(device, METAL_MAX_T * (ACTION_HIDDEN_DIM * 3) * 2)?,
            attn_concat_f16: alloc_private_buf(device, METAL_MAX_T * ACTION_HIDDEN_DIM * 2)?,
            ffn_h_f16: alloc_private_buf(device, METAL_MAX_T * ACTION_HIDDEN_DIM * 2)?,

            v_probs_out_f32: alloc_shared_buf(device, METAL_MAX_B * MAX_PLAYERS * 4)?,
            logits_out_f32: alloc_shared_buf(device, METAL_MAX_T * 4)?,
        })
    }
}
