//! Focused safety, checkpointing, and staging guards shared by `trainer`, `metal_eval`,
//! and `gpu_eval`.

use crate::model::LabyrinthNet;
use anyhow::{Context, Result, anyhow};
use burn::module::Module;
use lablife_ai::encoder::ACTION_DIM;
use lablife_ai::fast_net::{FastLayerNorm, FastLinear, FastNet, f32_to_f16};
use lablife_lab::atomic_io::unique_sibling_tmp_path;
use std::path::Path;

/// Maximum finite magnitude representable in IEEE-754 binary16 (`f16`).
pub const F16_MAX_FINITE: f32 = 65_504.0;

/// Saturating finite-safe IEEE-754 binary16 (`f16`) encoder mirroring `lablife_nn::f32_to_f16_sat`
/// (maps `NaN -> +0.0` and clamps all other inputs to `[-65504.0, 65504.0]` so GPU uploads never
/// emit `f16` `NaN` or `±Inf`).
#[inline]
#[must_use]
pub fn f32_to_f16_sat(x: f32) -> u16 {
    if x.is_nan() {
        return 0;
    }
    f32_to_f16(x.clamp(-F16_MAX_FINITE, F16_MAX_FINITE))
}

/// Validates that every weight scalar fits in finite `f16` (`|w| <= F16_MAX_FINITE`) and every
/// bias scalar in a `FastLinear` layer is finite.
pub fn validate_fast_linear_finite(name: &str, lin: &FastLinear) -> Result<(), String> {
    if let Some((idx, &v)) = lin
        .w_t
        .iter()
        .enumerate()
        .find(|(_, v)| !v.is_finite() || v.abs() > F16_MAX_FINITE)
    {
        return Err(format!(
            "non-finite or f16-overflow weight {v} in {name}.w_t[{idx}]"
        ));
    }
    if let Some((idx, &v)) = lin.b.iter().enumerate().find(|(_, v)| !v.is_finite()) {
        return Err(format!("non-finite bias {v} in {name}.b[{idx}]"));
    }
    Ok(())
}

/// Validates that every `gamma`, `beta`, and `eps` scalar in a `FastLayerNorm` layer is finite.
pub fn validate_fast_ln_finite(name: &str, ln: &FastLayerNorm) -> Result<(), String> {
    if !ln.eps.is_finite() || ln.eps <= 0.0 {
        return Err(format!("invalid non-finite/non-positive eps {} in {name}", ln.eps));
    }
    if let Some((idx, &v)) = ln.gamma.iter().enumerate().find(|(_, v)| !v.is_finite()) {
        return Err(format!("non-finite gamma {v} in {name}.gamma[{idx}]"));
    }
    if let Some((idx, &v)) = ln.beta.iter().enumerate().find(|(_, v)| !v.is_finite()) {
        return Err(format!("non-finite beta {v} in {name}.beta[{idx}]"));
    }
    Ok(())
}

/// Exhaustively validates that every parameter tensor in `FastNet` is finite.
pub fn validate_fast_net_finite(net: &FastNet) -> Result<(), String> {
    validate_fast_linear_finite("rule_fc", &net.rule_fc)?;
    validate_fast_linear_finite("in_fc", &net.in_fc)?;
    validate_fast_ln_finite("in_ln", &net.in_ln)?;
    for (i, rb) in net.res_blocks.iter().enumerate() {
        validate_fast_ln_finite(&format!("res_blocks[{i}].ln1"), &rb.ln1)?;
        validate_fast_linear_finite(&format!("res_blocks[{i}].fc1"), &rb.fc1)?;
        validate_fast_ln_finite(&format!("res_blocks[{i}].ln2"), &rb.ln2)?;
        validate_fast_linear_finite(&format!("res_blocks[{i}].film_fc"), &rb.film_fc)?;
        validate_fast_linear_finite(&format!("res_blocks[{i}].fc2"), &rb.fc2)?;
    }
    validate_fast_ln_finite("trunk_ln", &net.trunk_ln)?;
    validate_fast_linear_finite("val_fc1", &net.val_fc1)?;
    validate_fast_linear_finite("val_fc2", &net.val_fc2)?;
    validate_fast_linear_finite("state_to_act", &net.state_to_act)?;
    validate_fast_linear_finite("act_fc1", &net.act_fc1)?;
    validate_fast_ln_finite("act_ln1", &net.act_ln1)?;
    validate_fast_ln_finite("attn_ln", &net.attn_ln)?;
    validate_fast_linear_finite("attn_qkv", &net.attn_qkv)?;
    validate_fast_linear_finite("attn_out", &net.attn_out)?;
    validate_fast_ln_finite("act_ffn_ln", &net.act_ffn_ln)?;
    validate_fast_linear_finite("act_ffn1", &net.act_ffn1)?;
    validate_fast_linear_finite("act_ffn2", &net.act_ffn2)?;
    validate_fast_linear_finite("act_score", &net.act_score)?;
    validate_fast_linear_finite("act_out", &net.act_out)?;
    Ok(())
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
pub fn save_bpk_atomic(model: &LabyrinthNet, path: &Path) -> Result<()> {
    model
        .validate_finite()
        .map_err(|e| anyhow!("refusing to save non-finite checkpoint {}: {e}", path.display()))?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("create checkpoint dir {}", parent.display()))?;
    }
    let tmp = unique_sibling_tmp_path(path, ".bpk");
    let save_res = (|| -> Result<()> {
        model
            .clone()
            .save_file(&tmp)
            .map_err(|e| anyhow!("save burnpack temp {}: {e}", tmp.display()))?;
        std::fs::File::open(&tmp)
            .and_then(|f| f.sync_all())
            .with_context(|| format!("fsync burnpack temp {}", tmp.display()))?;
        Ok(())
    })();
    if let Err(err) = save_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err).with_context(|| format!("rename burnpack to {}", path.display()));
    }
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
    use crate::model::LabyrinthNetConfig;
    use burn::prelude::Device;
    use lablife_ai::fast_net::f16_to_f32;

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
        assert!(err.contains("res_blocks[4].film_fc.w_t[7]"), "unexpected err: {err}");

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
        assert_eq!(f16_to_f32(f32_to_f16_sat(f32::NEG_INFINITY)), -F16_MAX_FINITE);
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

    #[test]
    fn save_bpk_atomic_succeeds_cleanly_and_refuses_corrupt_weights_without_clobbering() {
        let dir = std::env::temp_dir().join(format!(
            "lablife-train-bpk-atomic-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let bpk_path = dir.join("best.bpk");

        let device = Device::default();
        let cfg = LabyrinthNetConfig::new();
        let good_model = LabyrinthNet::new(&cfg, &device);
        save_bpk_atomic(&good_model, &bpk_path).expect("atomic save valid bpk");

        let good_bytes = std::fs::read(&bpk_path).expect("read saved bpk");
        assert_ne!(good_bytes.len(), 0);
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .expect("readdir")
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");

        // Inject NaN into a res_block weight via FastNet round-trip and verify save_bpk_atomic
        // fails loudly WITHOUT touching or tearing the existing valid best.bpk!
        let mut corrupt_fast = good_model.to_fast_net();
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
        let mut overflow_fast = good_model.to_fast_net();
        overflow_fast.res_blocks[0].fc1.w_t[0] = 70_000.0;
        let overflow_err = validate_fast_net_finite(&overflow_fast)
            .expect_err("f16-overflow weight must be rejected before serialization");
        assert!(overflow_err.contains("f16-overflow"));
        assert_eq!(
            std::fs::read(&bpk_path).expect("re-read best.bpk"),
            good_bytes,
            "existing valid best.bpk must remain byte-for-byte intact on rejected save"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
