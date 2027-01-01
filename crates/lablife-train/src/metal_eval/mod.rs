//! Native Apple Silicon Metal FP16 Packed-Token Inference Engine (`objc2-metal`).
//!
//! Replaces Burn/wgpu F32 padded `[B, K_bucket, 128]` inference on macOS with a single-encoder,
//! zero-copy `MTLStorageModeShared` Metal pipeline:
//! - FP16 weights (~8.0 MB total, resident in M2 Max SLC) with FP32-accumulated `simdgroup_matrix<half, 8, 8>` GEMMs
//! - Packed ragged action tokens `[T, 128]` (`T = sum K_b`, ZERO K-bucket padding or K-bucket switching!)
//! - Fused FP32 `LayerNorm` / `FiLM` / GELU / Residual kernels and 1-simdgroup-per-(state, head) `FlashAttention` MHA
//! - Triple-buffered ring slots (`Slot 0` / `Slot 1` / `Slot 2`) so CPU packing overlaps GPU execution.

#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

mod buffers;
mod dedup;
mod encode_slot;
mod engine_exec;
mod engine_init;
mod pack;

#[cfg(test)]
mod tests;

pub use buffers::{
    METAL_NUM_SLOTS, MetalF16SlabSlice, MetalFlatOutputs, MetalInFlight, MetalLeafInput,
};
pub use engine_init::MetalFastNetEngine;
pub use pack::{
    ACT_K_PAD, METAL_MAX_B, METAL_MAX_T, RULE_K_PAD, STATE_K_PAD, pack_f32_to_f16_sat_padded,
};
