//! Canonical self-describing `LLRB` replay shard serialization and strict decoding for 1P Solo.

use super::{SOLO_V7_ARCHETYPE_COUNT, SoloTrainingSample};
use anyhow::{Context, Result, anyhow, bail};
use lablife_lab::atomic_io::atomic_write_bytes;
use lablife_nn::{
    BinaryCursor, ModelFamily, ReplayShardHeader, f16_to_f32, write_f16_slice, write_f32,
};
use lablife_solo_ai::encoder::SOLO_ENCODER_HASH;
use lablife_solo_ai::{ACTION_DIM, INPUT_DIM, MAX_CANDIDATE_ACTIONS};
use std::collections::VecDeque;
use std::path::Path;

/// Minimum serialized byte width of a `k = 0` sample:
/// `INPUT_DIM * 2` (`f16` `input_feat`) + `2` (`u16` `k`) + `6 * 4` (`f32` scalars) + `1` (`u8` arch).
const MIN_SAMPLE_BYTES: usize = INPUT_DIM * 2 + 2 + 6 * 4 + 1;
/// Serialized byte width per action entry: `ACTION_DIM * 2` (`f16` features) + `4` (`f32` prob).
const PER_ACTION_BYTES: usize = ACTION_DIM * 2 + 4;
const TRAILER_SCALAR_BYTES: usize = 6 * 4 + 1;

/// Encodes solo training samples into a canonical `LLRB` (`ModelFamily::SoloAz`) byte buffer.
pub fn encode_solo_llrb(samples: &[SoloTrainingSample]) -> Result<Vec<u8>> {
    let count = u32::try_from(samples.len())
        .map_err(|_| anyhow!("solo replay shard sample count exceeds u32::MAX"))?;
    let mut buf = Vec::with_capacity(
        ReplayShardHeader::BYTE_LEN + samples.len().saturating_mul(MIN_SAMPLE_BYTES + 1024),
    );
    ReplayShardHeader::new(
        ModelFamily::SoloAz,
        INPUT_DIM,
        ACTION_DIM,
        SOLO_ENCODER_HASH,
        count,
    )
    .write(&mut buf);

    for s in samples {
        write_f16_slice(&mut buf, &s.input_feat);
        let k = s
            .action_feats
            .len()
            .min(s.policy_target.len())
            .min(MAX_CANDIDATE_ACTIONS);
        buf.extend_from_slice(&(k as u16).to_le_bytes());
        for a in s.action_feats.iter().take(k) {
            write_f16_slice(&mut buf, a);
        }
        for &p in s.policy_target.iter().take(k) {
            write_f32(&mut buf, p);
        }
        write_f32(&mut buf, s.policy_weight);
        write_f32(&mut buf, s.z_target);
        write_f32(&mut buf, s.win_target);
        write_f32(&mut buf, s.root_pwin);
        write_f32(&mut buf, s.prog_target);
        write_f32(&mut buf, s.rem_turns_target);
        buf.push(s.archetype_idx);
    }
    Ok(buf)
}

/// Atomically persists a round's replay slice as a canonical `LLRB` shard via `lablife-lab::atomic_io`.
pub fn save_solo_replay_shard(samples: &[SoloTrainingSample], path: &Path) -> Result<()> {
    let buf = encode_solo_llrb(samples)?;
    atomic_write_bytes(path, &buf)
        .with_context(|| format!("atomic write LLRB shard {}", path.display()))?;
    Ok(())
}

/// Loads all saved `replay-rNN.lrb` shards up to `up_to_round` into a bounded `VecDeque`.
pub fn load_solo_replay_shards(
    dir: &Path,
    up_to_round: usize,
    capacity: usize,
) -> Result<VecDeque<SoloTrainingSample>> {
    let mut buf = VecDeque::with_capacity(capacity);
    for r in 0..=up_to_round {
        let p = dir.join(format!("replay-r{r:02}.lrb"));
        if !p.exists() {
            continue;
        }
        let raw = std::fs::read(&p).with_context(|| format!("read LLRB shard {}", p.display()))?;
        let samples =
            decode_solo_llrb(&raw).with_context(|| format!("decode LLRB shard {}", p.display()))?;
        for s in samples {
            if buf.len() >= capacity {
                buf.pop_front();
            }
            buf.push_back(s);
        }
    }
    Ok(buf)
}

/// Strictly decodes a canonical `LLRB` (`ModelFamily::SoloAz`) buffer, validating header dims,
/// `SOLO_ENCODER_HASH`, pre-allocation byte bounds, and finiteness of every decoded `f16`/`f32`.
pub fn decode_solo_llrb(raw: &[u8]) -> Result<Vec<SoloTrainingSample>> {
    let mut cur = BinaryCursor::new(raw);
    let hdr = ReplayShardHeader::read(&mut cur).map_err(|e| anyhow!("invalid LLRB header: {e}"))?;
    hdr.validate(
        ModelFamily::SoloAz,
        INPUT_DIM,
        ACTION_DIM,
        SOLO_ENCODER_HASH,
    )
    .map_err(|e| anyhow!("LLRB header validation failed: {e}"))?;

    let n = hdr.sample_count as usize;
    let max_possible = cur.remaining() / MIN_SAMPLE_BYTES;
    if n > max_possible {
        bail!(
            "corrupt LLRB header: sample_count={n} exceeds max possible {max_possible} for {} payload bytes",
            cur.remaining()
        );
    }

    let mut out = Vec::with_capacity(n);
    for idx in 0..n {
        let mut input_feat = [0.0f32; INPUT_DIM];
        read_finite_f16_array(&mut cur, &mut input_feat, "input_feat", idx)?;

        let k = usize::from(u16::from_le_bytes(
            cur.read_bytes::<2>()
                .map_err(|e| anyhow!("truncated LLRB sample {idx} k: {e}"))?,
        ));
        if k > MAX_CANDIDATE_ACTIONS {
            bail!("corrupt LLRB sample {idx}: action count k={k} > {MAX_CANDIDATE_ACTIONS}");
        }
        let required_tail = k
            .checked_mul(PER_ACTION_BYTES)
            .and_then(|v| v.checked_add(TRAILER_SCALAR_BYTES))
            .ok_or_else(|| anyhow!("corrupt LLRB sample {idx}: action payload size overflow"))?;
        if cur.remaining() < required_tail {
            bail!(
                "truncated LLRB sample {idx}: k={k} requires {required_tail} bytes, only {} remain",
                cur.remaining()
            );
        }

        let mut action_feats = Vec::with_capacity(k);
        for _ in 0..k {
            let mut row = [0.0f32; ACTION_DIM];
            read_finite_f16_array(&mut cur, &mut row, "action_feats", idx)?;
            action_feats.push(row);
        }

        let mut policy_target = Vec::with_capacity(k);
        for _ in 0..k {
            let p = read_finite_f32(&mut cur, "policy_target", idx)?;
            if p < 0.0 {
                bail!("corrupt LLRB sample {idx}: negative policy_target={p}");
            }
            policy_target.push(p);
        }

        let policy_weight = read_finite_f32(&mut cur, "policy_weight", idx)?;
        if policy_weight < 0.0 {
            bail!("corrupt LLRB sample {idx}: negative policy_weight={policy_weight}");
        }
        let z_target = read_finite_f32(&mut cur, "z_target", idx)?;
        let win_target = read_finite_f32(&mut cur, "win_target", idx)?;
        let root_pwin = read_finite_f32(&mut cur, "root_pwin", idx)?;
        let prog_target = read_finite_f32(&mut cur, "prog_target", idx)?;
        let rem_turns_target = read_finite_f32(&mut cur, "rem_turns_target", idx)?;
        let archetype_idx = cur
            .read_bytes::<1>()
            .map_err(|e| anyhow!("truncated LLRB sample {idx} archetype_idx: {e}"))?[0];
        if usize::from(archetype_idx) >= SOLO_V7_ARCHETYPE_COUNT {
            bail!(
                "corrupt LLRB sample {idx}: archetype_idx={archetype_idx} >= {SOLO_V7_ARCHETYPE_COUNT}"
            );
        }

        out.push(SoloTrainingSample {
            input_feat,
            action_feats,
            policy_target,
            policy_weight,
            z_target,
            win_target,
            root_pwin,
            prog_target,
            rem_turns_target,
            archetype_idx,
        });
    }

    cur.ensure_eof()
        .map_err(|e| anyhow!("corrupt LLRB shard trailer: {e}"))?;
    Ok(out)
}

fn read_finite_f16_array<const N: usize>(
    cur: &mut BinaryCursor<'_>,
    dst: &mut [f32; N],
    field: &'static str,
    sample_idx: usize,
) -> Result<()> {
    for (i, slot) in dst.iter_mut().enumerate() {
        let bits = u16::from_le_bytes(
            cur.read_bytes::<2>()
                .map_err(|e| anyhow!("truncated LLRB sample {sample_idx} {field}[{i}]: {e}"))?,
        );
        let val = f16_to_f32(bits);
        if !val.is_finite() {
            bail!("corrupt LLRB sample {sample_idx}: non-finite f16 in {field}[{i}]");
        }
        *slot = val;
    }
    Ok(())
}

fn read_finite_f32(
    cur: &mut BinaryCursor<'_>,
    field: &'static str,
    sample_idx: usize,
) -> Result<f32> {
    let val = cur
        .read_f32()
        .map_err(|e| anyhow!("truncated LLRB sample {sample_idx} {field}: {e}"))?;
    if !val.is_finite() {
        bail!("corrupt LLRB sample {sample_idx}: non-finite f32 in {field}");
    }
    Ok(val)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selfplay::{
        SOLO_V7_ARCHETYPE_COUNT, SOLO_V7_ARCHETYPE_NAMES, SoloSelfPlayConfig,
        run_solo_selfplay_batch, sample_solo_v7_config, solo_v7_eval_configs,
    };
    use lablife_solo_ai::SoloFastNet;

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

    fn sample_fixture() -> SoloTrainingSample {
        let mut input_feat = [0.0f32; INPUT_DIM];
        input_feat[0] = 1.0;
        input_feat[INPUT_DIM - 1] = -0.5;
        let mut act0 = [0.0f32; ACTION_DIM];
        act0[0] = 0.25;
        let mut act1 = [0.0f32; ACTION_DIM];
        act1[1] = 0.75;
        SoloTrainingSample {
            input_feat,
            action_feats: vec![act0, act1],
            policy_target: vec![0.6, 0.4],
            policy_weight: 1.0,
            z_target: 0.5,
            win_target: 1.0,
            root_pwin: 0.72,
            prog_target: 0.85,
            rem_turns_target: 0.3,
            archetype_idx: 2,
        }
    }

    #[test]
    fn stratified_sampler_and_llrb_roundtrip_work_across_all_4_solo_v7_archetypes() {
        assert_eq!(solo_v7_eval_configs().len(), SOLO_V7_ARCHETYPE_COUNT);
        assert_eq!(SOLO_V7_ARCHETYPE_NAMES.len(), SOLO_V7_ARCHETYPE_COUNT);
        for g in 0..200 {
            let (_, cfg) = sample_solo_v7_config(1, g);
            cfg.validate().expect("sampled solo-v7 config valid");
        }
        let net = SoloFastNet::deterministic_random(99);
        let cfg = SoloSelfPlayConfig {
            games_per_round: 4,
            fast_sims: 4,
            full_sims: 8,
            full_prob: 0.5,
            max_steps_per_game: 120,
            temp_drop_turn: 4,
        };
        let batch = run_solo_selfplay_batch(&net, 1, &cfg).expect("selfplay batch");
        assert_eq!(batch.games, 4);
        assert!(
            !batch.samples.is_empty(),
            "expected non-empty self-play samples"
        );

        let dir = TestTempDir::new("lablife-solo-llrb-test");
        let shard = dir.0.join("replay-r00.lrb");
        save_solo_replay_shard(&batch.samples, &shard).expect("save shard");

        // Ensure atomic write left zero sibling `.tmp.` files behind
        let leftovers: Vec<_> = std::fs::read_dir(&dir.0)
            .expect("readdir")
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "leftover tmp files: {leftovers:?}");

        let loaded = load_solo_replay_shards(&dir.0, 0, 10_000).expect("load shard");
        assert_eq!(loaded.len(), batch.samples.len());
        assert_eq!(loaded[0].archetype_idx, batch.samples[0].archetype_idx);
        assert!((loaded[0].z_target - batch.samples[0].z_target).abs() < 1e-6);
    }

    #[test]
    fn llrb_rejects_corrupt_header_wrong_hash_and_oom_count() {
        let valid = encode_solo_llrb(&[sample_fixture()]).expect("encode");
        assert_eq!(decode_solo_llrb(&valid).expect("decode valid").len(), 1);

        // Bad magic (legacy SLR2 must be rejected)
        let mut bad_magic = valid.clone();
        bad_magic[0..4].copy_from_slice(b"SLR2");
        assert!(decode_solo_llrb(&bad_magic).is_err());

        // Wrong family (`MpAz` instead of `SoloAz`)
        let mut bad_family = valid.clone();
        bad_family[8..12].copy_from_slice(&(ModelFamily::MpAz as u32).to_le_bytes());
        assert!(decode_solo_llrb(&bad_family).is_err());

        // Wrong state_dim (`INPUT_DIM - 1`)
        let mut bad_dim = valid.clone();
        bad_dim[12..16].copy_from_slice(&((INPUT_DIM - 1) as u32).to_le_bytes());
        assert!(decode_solo_llrb(&bad_dim).is_err());

        // Wrong encoder_hash
        let mut bad_hash = valid.clone();
        bad_hash[20..28].copy_from_slice(&(SOLO_ENCODER_HASH ^ 0x1).to_le_bytes());
        assert!(decode_solo_llrb(&bad_hash).is_err());

        // Zero encoder_hash
        let mut zero_hash = valid.clone();
        zero_hash[20..28].copy_from_slice(&0u64.to_le_bytes());
        assert!(decode_solo_llrb(&zero_hash).is_err());

        // Corrupt sample_count = u32::MAX on tiny file -> rejected before allocation (no OOM)
        let mut oom_buf = Vec::new();
        ReplayShardHeader::new(
            ModelFamily::SoloAz,
            INPUT_DIM,
            ACTION_DIM,
            SOLO_ENCODER_HASH,
            u32::MAX,
        )
        .write(&mut oom_buf);
        assert!(decode_solo_llrb(&oom_buf).is_err());

        // Corrupt action count k > MAX_CANDIDATE_ACTIONS
        let mut bad_k = valid.clone();
        let k_off = ReplayShardHeader::BYTE_LEN + INPUT_DIM * 2;
        bad_k[k_off..k_off + 2]
            .copy_from_slice(&((MAX_CANDIDATE_ACTIONS + 1) as u16).to_le_bytes());
        assert!(decode_solo_llrb(&bad_k).is_err());

        // Truncated payload & trailing garbage byte
        assert!(decode_solo_llrb(&valid[..valid.len() - 3]).is_err());
        let mut trailing = valid.clone();
        trailing.push(0xAB);
        assert!(decode_solo_llrb(&trailing).is_err());

        // Out-of-bounds archetype_idx (>= SOLO_V7_ARCHETYPE_COUNT)
        for bad_arch in [SOLO_V7_ARCHETYPE_COUNT as u8, 255u8] {
            let mut s = sample_fixture();
            s.archetype_idx = bad_arch;
            let raw = encode_solo_llrb(&[s]).expect("encode");
            assert!(
                decode_solo_llrb(&raw).is_err(),
                "expected rejection for out-of-bounds archetype_idx={bad_arch}"
            );
        }
    }

    #[test]
    fn llrb_rejects_non_finite_f16_and_f32_fields() {
        type SampleMutator = fn(&mut SoloTrainingSample);
        let base = sample_fixture();

        // Non-finite f16 in input_feat (NaN and +Inf)
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut s = base.clone();
            s.input_feat[7] = bad;
            let raw = encode_solo_llrb(&[s]).expect("encode");
            assert!(
                decode_solo_llrb(&raw).is_err(),
                "expected rejection for input_feat={bad}"
            );
        }

        // Non-finite f16 in action_feats
        for bad in [f32::NAN, f32::INFINITY] {
            let mut s = base.clone();
            s.action_feats[1][5] = bad;
            let raw = encode_solo_llrb(&[s]).expect("encode");
            assert!(
                decode_solo_llrb(&raw).is_err(),
                "expected rejection for action_feats={bad}"
            );
        }

        // Non-finite f32 in every scalar/policy target field
        let cases: [(&str, SampleMutator); 8] = [
            ("policy_target", |s| s.policy_target[0] = f32::NAN),
            ("policy_target_neg", |s| s.policy_target[0] = -0.1),
            ("policy_weight", |s| s.policy_weight = f32::INFINITY),
            ("z_target", |s| s.z_target = f32::NAN),
            ("win_target", |s| s.win_target = f32::NEG_INFINITY),
            ("root_pwin", |s| s.root_pwin = f32::NAN),
            ("prog_target", |s| s.prog_target = f32::INFINITY),
            ("rem_turns_target", |s| s.rem_turns_target = f32::NAN),
        ];
        for (label, mutate) in cases {
            let mut s = base.clone();
            mutate(&mut s);
            let raw = encode_solo_llrb(&[s]).expect("encode");
            assert!(
                decode_solo_llrb(&raw).is_err(),
                "expected rejection for corrupt {label}"
            );
        }
    }
}
