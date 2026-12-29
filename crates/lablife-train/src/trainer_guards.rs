//! Focused safety, checkpointing, and staging guards shared by `trainer`, `metal_eval`,
//! and `gpu_eval`.

#[cfg(feature = "metal-train")]
use crate::model::{LabyrinthNet, LabyrinthNetConfig};
use anyhow::{Context, Result, anyhow};
#[cfg(feature = "metal-train")]
use burn::module::Module;
use lablife_ai::encoder::ACTION_DIM;
use lablife_ai::fast_net::FastNet;
pub use lablife_nn::{F16_MAX_FINITE, f32_to_f16_sat};
use lablife_nn::{FastLayerNorm, FastLinear};
#[cfg(feature = "metal-train")]
use lablife_store::io::atomic_write_with_tmp;
use std::path::Path;

/// Loads a `FastNet` from an `.llnn`/`.laz` binary weight file (all builds) or a Burn `.bpk`
/// checkpoint (`--features metal-train` only).
pub fn load_fast_net_from_checkpoint(path: &Path) -> Result<FastNet> {
    if matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("laz" | "llnn")
    ) {
        let bytes = std::fs::read(path)
            .with_context(|| format!("read LLNN/LAZ checkpoint {}", path.display()))?;
        return FastNet::from_bytes(&bytes)
            .map_err(|e| anyhow!("parse LLNN/LAZ weights from {}: {e}", path.display()));
    }
    #[cfg(feature = "metal-train")]
    {
        let device = burn::prelude::Device::default();
        let cfg = LabyrinthNetConfig::new();
        let model = LabyrinthNet::new(&cfg, &device)
            .try_load_file(path)
            .map_err(|e| anyhow!("load Burn checkpoint {}: {e}", path.display()))?;
        model.to_fast_net()
    }
    #[cfg(not(feature = "metal-train"))]
    {
        anyhow::bail!(
            "loading Burn `.bpk` checkpoint `{}` requires `--features metal-train` (pass an exported `.llnn`/`.laz` file on CPU-only builds)",
            path.display()
        )
    }
}

/// Validates that every weight scalar fits in finite `f16` (`|w| <= F16_MAX_FINITE`) and every
/// bias scalar in a `FastLinear` layer is finite (delegates to canonical `lablife-nn` validator).
pub fn validate_fast_linear_finite(name: &str, lin: &FastLinear) -> Result<(), String> {
    lin.validate_f16_finite(name).map_err(Into::into)
}

/// Validates that every `gamma`, `beta`, and `eps` scalar in a `FastLayerNorm` layer is finite
/// (delegates to canonical `lablife-nn` validator).
pub fn validate_fast_ln_finite(name: &str, ln: &FastLayerNorm) -> Result<(), String> {
    ln.validate_finite(name).map_err(Into::into)
}

/// Exhaustively validates that every parameter tensor in `FastNet` is finite and `f16`-safe
/// (delegates to canonical `FastNet::validate_finite`).
pub fn validate_fast_net_finite(net: &FastNet) -> Result<(), String> {
    net.validate_finite().map_err(Into::into)
}

/// Validates that training epoch loss scalars are all finite before continuing or saving.
pub fn validate_losses_finite(
    step: usize,
    v_loss: f32,
    p_loss: f32,
    aux_loss: f32,
) -> Result<(), String> {
    if !v_loss.is_finite() || !p_loss.is_finite() || !aux_loss.is_finite() {
        return Err(format!(
            "non-finite training loss at step {step}: v_loss={v_loss}, p_loss={p_loss}, aux_loss={aux_loss}"
        ));
    }
    Ok(())
}

/// Computes LR warmup steps for `round`:
/// - `60` steps on Round 1 when warm-starting from `--init-checkpoint`
/// - `40` steps on the first resumed round when `--resume` starts at `round >= 2`
///   with freshly zeroed `AdamW` moments
/// - `0` steps otherwise.
#[must_use]
pub const fn compute_round_warmup_steps(
    round: usize,
    start_round: usize,
    resumed: bool,
    has_init_checkpoint: bool,
) -> usize {
    if round == 1 && has_init_checkpoint {
        60
    } else if resumed && round == start_round && round >= 2 {
        40
    } else {
        0
    }
}

/// Validates finite weights and atomically persists a Burn `.bpk` checkpoint via a unique
/// sibling temp `.bpk` path (`save_file` -> `sync_all` -> `rename`), cleaning up the temp file
/// on any failure so existing checkpoints (like `best.bpk`) can never be torn or poisoned.
#[cfg(feature = "metal-train")]
pub fn save_bpk_atomic(model: &LabyrinthNet, path: &Path) -> Result<()> {
    model.validate_finite().map_err(|e| {
        anyhow!(
            "refusing to save non-finite checkpoint {}: {e}",
            path.display()
        )
    })?;
    atomic_write_with_tmp(path, ".bpk", |tmp| {
        model
            .clone()
            .save_file(tmp)
            .map_err(|e| anyhow!("save burnpack temp {}: {e}", tmp.display()))
    })?;
    Ok(())
}

/// Copies active action feature rows (`0..k`) into `actions_row`, sets `mask_row`, and explicitly
/// zeroes all inactive tail slots (`k..k_pad`) so stale previous-batch features never leak into
/// Burn's padded action tensors.
#[inline]
pub fn pack_row_actions_and_zero_tail(
    actions_row: &mut [f32],
    mask_row: &mut [f32],
    actions: &[[f32; ACTION_DIM]],
) {
    let k = actions.len();
    debug_assert_eq!(actions_row.len(), mask_row.len() * ACTION_DIM);
    debug_assert!(k <= mask_row.len());
    if k == 0 {
        mask_row[0] = 1.0;
    } else {
        for (j, act) in actions.iter().enumerate() {
            let off = j * ACTION_DIM;
            actions_row[off..off + ACTION_DIM].copy_from_slice(act);
            mask_row[j] = 1.0;
        }
    }
    actions_row[k * ACTION_DIM..].fill(0.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use lablife_nn::f16_to_f32;

    #[test]
    fn compute_round_warmup_steps_covers_init_and_resume_cases() {
        assert_eq!(compute_round_warmup_steps(1, 1, false, true), 60);
        assert_eq!(compute_round_warmup_steps(2, 1, false, true), 0);
        assert_eq!(compute_round_warmup_steps(1, 1, false, false), 0);
        assert_eq!(compute_round_warmup_steps(2, 2, true, false), 40);
        assert_eq!(compute_round_warmup_steps(6, 6, true, false), 40);
        assert_eq!(compute_round_warmup_steps(7, 6, true, false), 0);
        assert_eq!(compute_round_warmup_steps(1, 1, true, false), 0);
    }

    #[test]
    fn validate_losses_finite_rejects_nan_and_inf() {
        assert!(validate_losses_finite(32, 0.5, 1.2, 0.08).is_ok());
        assert!(validate_losses_finite(32, f32::NAN, 1.2, 0.08).is_err());
        assert!(validate_losses_finite(32, 0.5, f32::INFINITY, 0.08).is_err());
        assert!(validate_losses_finite(32, 0.5, 1.2, f32::NEG_INFINITY).is_err());
    }

    #[test]
    fn validate_fast_net_finite_detects_non_finite_res_block_and_ln() {
        let mut net = FastNet::deterministic_random(99);
        assert!(validate_fast_net_finite(&net).is_ok());

        net.res_blocks[4].film_fc.w_t[7] = f32::NAN;
        let err = validate_fast_net_finite(&net).expect_err("must reject NaN film_fc");
        assert!(
            err.contains("res_blocks[4].film_fc.w_t[7]"),
            "unexpected err: {err}"
        );

        let mut net2 = FastNet::deterministic_random(99);
        net2.attn_ln.gamma[3] = f32::INFINITY;
        let err2 = validate_fast_net_finite(&net2).expect_err("must reject Inf attn_ln");
        assert!(err2.contains("attn_ln.gamma[3]"), "unexpected err: {err2}");
    }

    #[test]
    fn f32_to_f16_sat_clamps_nonfinite_and_overflow() {
        assert_eq!(f32_to_f16_sat(f32::NAN), 0);
        assert_eq!(f16_to_f32(f32_to_f16_sat(90_000.0)), F16_MAX_FINITE);
        assert_eq!(f16_to_f32(f32_to_f16_sat(f32::INFINITY)), F16_MAX_FINITE);
        assert_eq!(f16_to_f32(f32_to_f16_sat(-90_000.0)), -F16_MAX_FINITE);
        assert_eq!(
            f16_to_f32(f32_to_f16_sat(f32::NEG_INFINITY)),
            -F16_MAX_FINITE
        );
    }

    #[test]
    fn pack_row_actions_and_zero_tail_clears_all_inactive_slots() {
        let k_pad = 4;
        let mut actions_row = vec![99.0f32; k_pad * ACTION_DIM];
        let mut mask_row = vec![0.0f32; k_pad];
        let a0 = [1.5f32; ACTION_DIM];
        let a1 = [-2.25f32; ACTION_DIM];

        pack_row_actions_and_zero_tail(&mut actions_row, &mut mask_row, &[a0, a1]);
        assert_eq!(mask_row, vec![1.0, 1.0, 0.0, 0.0]);
        assert_eq!(&actions_row[..ACTION_DIM], &a0);
        assert_eq!(&actions_row[ACTION_DIM..2 * ACTION_DIM], &a1);
        assert!(
            actions_row[2 * ACTION_DIM..].iter().all(|&v| v == 0.0),
            "inactive action slots must be zeroed"
        );

        // k == 0 must still zero slot 0 even though mask_row[0] = 1.0!
        let mut actions_empty = vec![77.0f32; k_pad * ACTION_DIM];
        let mut mask_empty = vec![0.0f32; k_pad];
        pack_row_actions_and_zero_tail(&mut actions_empty, &mut mask_empty, &[]);
        assert_eq!(mask_empty, vec![1.0, 0.0, 0.0, 0.0]);
        assert!(actions_empty.iter().all(|&v| v == 0.0));
    }

    #[cfg(not(feature = "metal-train"))]
    #[test]
    fn load_fast_net_rejects_bpk_without_metal_train_feature() {
        let err = load_fast_net_from_checkpoint(Path::new("nonexistent.bpk"))
            .expect_err("bpk loading must fail without metal-train");
        assert!(err.to_string().contains("--features metal-train"));
    }

    #[cfg(feature = "metal-train")]
    #[test]
    fn save_bpk_atomic_succeeds_cleanly_and_refuses_corrupt_weights_without_clobbering() {
        use burn::prelude::Device;

        struct TestTempDir(std::path::PathBuf);
        impl TestTempDir {
            fn new(prefix: &str) -> Self {
                static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let base = std::env::temp_dir();
                let pid = std::process::id();
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos());
                loop {
                    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let name = format!("{prefix}-{pid}-{nanos}-{seq}");
                    let path = base.join(name);
                    match std::fs::create_dir(&path) {
                        Ok(()) => return Self(path),
                        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                        Err(err) => panic!("mkdir {}: {err}", path.display()),
                    }
                }
            }
        }
        impl Drop for TestTempDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let dir = TestTempDir::new("lablife-train-bpk-atomic-test");
        let bpk_path = dir.0.join("best.bpk");

        let device = Device::default();
        let cfg = LabyrinthNetConfig::new();
        let good_model = LabyrinthNet::new(&cfg, &device);
        save_bpk_atomic(&good_model, &bpk_path).expect("atomic save valid bpk");

        let good_bytes = std::fs::read(&bpk_path).expect("read saved bpk");
        assert_ne!(good_bytes.len(), 0);
        let leftovers: Vec<_> = std::fs::read_dir(&dir.0)
            .expect("readdir")
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");

        // Inject NaN into a res_block weight via FastNet round-trip and verify save_bpk_atomic
        // fails loudly WITHOUT touching or tearing the existing valid best.bpk!
        let mut corrupt_fast = good_model.to_fast_net().expect("to_fast_net");
        corrupt_fast.res_blocks[1].fc2.w_t[0] = f32::NAN;
        let corrupt_model =
            LabyrinthNet::new(&cfg, &device).load_from_fast_net(&corrupt_fast, &device);
        let err = save_bpk_atomic(&corrupt_model, &bpk_path)
            .expect_err("non-finite checkpoint must be rejected");
        assert!(
            err.to_string().contains("non-finite"),
            "unexpected error: {err}"
        );
        // Also reject finite f16-overflow weights (> 65504.0) before LLNN/LAZ4 export!
        let mut overflow_fast = good_model.to_fast_net().expect("to_fast_net");
        overflow_fast.res_blocks[0].fc1.w_t[0] = 70_000.0;
        let overflow_err = validate_fast_net_finite(&overflow_fast)
            .expect_err("f16-overflow weight must be rejected before serialization");
        assert!(overflow_err.contains("f16-overflow"));
        assert_eq!(
            std::fs::read(&bpk_path).expect("re-read best.bpk"),
            good_bytes,
            "existing valid best.bpk must remain byte-for-byte intact on rejected save"
        );
    }
}
