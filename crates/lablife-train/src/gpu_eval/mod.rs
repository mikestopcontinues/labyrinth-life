mod backend;
mod fiber_eval;
mod pool;
mod protocol;
#[cfg(feature = "metal-train")]
mod server_burn;
#[cfg(not(feature = "metal-train"))]
mod server_cpu;
mod server_handle;
#[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
mod server_metal;
#[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
mod slab_queue;

#[cfg(all(
    test,
    feature = "metal-train",
    target_os = "macos",
    target_arch = "aarch64"
))]
mod calib_tests;
#[cfg(test)]
mod tests;

pub use fiber_eval::LocalBankEval;
pub use pool::{BatchHandle, GpuStreamingPool};
pub use protocol::{
    GPU_B_BUCKETS_K4, GPU_B_BUCKETS_K64, GPU_K_BUCKETS, GPU_MAX_BATCH_BY_KB, GpuEvalStats,
    NUM_K_BUCKETS,
};
pub use server_handle::GpuEvalServer;
