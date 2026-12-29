use super::spec::TrainingSample;
use lablife_ai::encoder::{
    ACTION_DIM, MAX_CANDIDATE_ACTIONS, MAX_PLAYERS, MP_ENCODER_HASH, STATE_DIM,
};
use lablife_nn::{BinaryCursor, ModelFamily, ReplayShardHeader, f16_to_f32, f32_to_f16};
use lablife_store::io::atomic_write_bytes;
use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;

// --- Self-describing LLRB replay buffer persistence for resumable Round 0 -> Round N training ---

pub(super) const REPLAY_HEADER_BYTES: u64 = ReplayShardHeader::BYTE_LEN as u64;
pub(super) const REPLAY_SAMPLE_FIXED_BYTES: u64 =
    (1 + 2 + 2 + (3 * MAX_PLAYERS + STATE_DIM) * 2 + 2) as u64;
const REPLAY_ACTION_BYTES: u64 = (2 + ACTION_DIM * 2) as u64;

fn encode_replay_samples<'a>(
    samples: impl ExactSizeIterator<Item = &'a TrainingSample>,
) -> std::io::Result<Vec<u8>> {
    let count = u32::try_from(samples.len()).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "replay shard sample count exceeds u32::MAX",
        )
    })?;
    let est_bytes =
        ReplayShardHeader::BYTE_LEN + samples.len() * (STATE_DIM * 2 + 12 * ACTION_DIM * 2 + 64);
    let mut buf: Vec<u8> = Vec::with_capacity(est_bytes);
    ReplayShardHeader::new(
        ModelFamily::MpAz,
        STATE_DIM,
        ACTION_DIM,
        MP_ENCODER_HASH,
        count,
    )
    .write(&mut buf);

    let push_f16 = |b: &mut Vec<u8>, v: f32| {
        b.extend_from_slice(&f32_to_f16(v).to_le_bytes());
    };
    for s in samples {
        buf.push(s.player_count as u8);
        push_f16(&mut buf, s.policy_weight);
        push_f16(&mut buf, s.rem_turns_target);
        for &v in &s.ego_value_target {
            push_f16(&mut buf, v);
        }
        for &v in &s.ego_rank_target {
            push_f16(&mut buf, v);
        }
        for &v in &s.ego_margin_target {
            push_f16(&mut buf, v);
        }
        for &v in &s.state_feat {
            push_f16(&mut buf, v);
        }
        let k = s.action_feats.len() as u16;
        buf.extend_from_slice(&k.to_le_bytes());
        for &p in &s.visit_policy {
            push_f16(&mut buf, p);
        }
        for af in &s.action_feats {
            for &v in af {
                push_f16(&mut buf, v);
            }
        }
    }
    Ok(buf)
}

/// Fast contiguous atomic `LLRB` serialization for any slice of `TrainingSample`s (used by
/// per-round sharded replay persistence with `ModelFamily::MpAz` and `MP_ENCODER_HASH`).
pub fn save_replay_slice(samples: &[TrainingSample], path: &Path) -> std::io::Result<()> {
    let buf = encode_replay_samples(samples.iter())?;
    atomic_write_bytes(path, &buf).map_err(std::io::Error::other)
}

/// Loads per-round replay shards (`replay-r*.lrb`) with `round <= max_round` in ascending round
/// order up to `capacity`, skipping individual corrupt shards instead of dropping the whole buffer,
/// and falling back to legacy monolithic `replay.bin` when no shards exist.
pub fn load_replay_shards(
    dir: &Path,
    legacy_path: &Path,
    max_round: usize,
    capacity: usize,
) -> std::io::Result<VecDeque<TrainingSample>> {
    let mut shards: Vec<(usize, std::path::PathBuf)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if let Some(name) = p.file_name().and_then(|s| s.to_str())
                && let Some(rest) = name.strip_prefix("replay-r")
                && let Some(num_s) = rest.strip_suffix(".lrb")
                && let Ok(r) = num_s.parse::<usize>()
                && r <= max_round
            {
                shards.push((r, p));
            }
        }
    }
    if shards.is_empty() {
        if legacy_path.exists() {
            return load_replay_buffer(legacy_path, capacity);
        }
        return Ok(VecDeque::with_capacity(capacity));
    }
    shards.sort_by_key(|(r, _)| *r);
    let mut out = VecDeque::with_capacity(capacity);
    for (r, sp) in shards {
        match load_replay_buffer(&sp, capacity) {
            Ok(chunk) => {
                for s in chunk {
                    if out.len() >= capacity {
                        out.pop_front();
                    }
                    out.push_back(s);
                }
            }
            Err(e) => {
                eprintln!(
                    "Warning: skipping corrupt replay shard r{r:02} ({}): {e}",
                    sp.display()
                );
            }
        }
    }
    Ok(out)
}

pub fn save_replay_buffer(replay: &VecDeque<TrainingSample>, path: &Path) -> std::io::Result<()> {
    let buf = encode_replay_samples(replay.iter())?;
    atomic_write_bytes(path, &buf).map_err(std::io::Error::other)
}

pub fn load_replay_buffer(
    path: &Path,
    capacity: usize,
) -> std::io::Result<VecDeque<TrainingSample>> {
    let raw_file = std::fs::File::open(path)?;
    let file_len = raw_file.metadata()?.len();
    let mut file = std::io::BufReader::new(raw_file);
    let mut hdr_bytes = [0u8; ReplayShardHeader::BYTE_LEN];
    file.read_exact(&mut hdr_bytes)?;
    let mut hdr_cur = BinaryCursor::new(&hdr_bytes);
    let hdr = ReplayShardHeader::read(&mut hdr_cur)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    hdr.validate(ModelFamily::MpAz, STATE_DIM, ACTION_DIM, MP_ENCODER_HASH)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;

    let count = hdr.sample_count as usize;
    let mut rem_bytes = file_len.saturating_sub(REPLAY_HEADER_BYTES);
    let max_possible_samples = (rem_bytes / REPLAY_SAMPLE_FIXED_BYTES) as usize;
    if count > max_possible_samples {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "Corrupt replay buffer header: count={count} exceeds max {max_possible_samples} samples for {file_len}-byte file"
            ),
        ));
    }
    let mut out = VecDeque::with_capacity(capacity.min(count));

    for _ in 0..count {
        rem_bytes = rem_bytes
            .checked_sub(REPLAY_SAMPLE_FIXED_BYTES)
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Truncated replay sample payload",
                )
            })?;
        let mut p_byte = [0u8; 1];
        file.read_exact(&mut p_byte)?;
        let player_count = p_byte[0] as usize;
        if !(1..=MAX_PLAYERS).contains(&player_count) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Corrupt replay sample: invalid player_count={player_count}"),
            ));
        }
        let policy_weight = read_finite_f16_io(&mut file, "policy_weight")?;
        if policy_weight < 0.0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Corrupt replay sample: negative policy_weight={policy_weight}"),
            ));
        }
        let rem_turns_target = read_finite_f16_io(&mut file, "rem_turns_target")?;
        let mut ego_value_target = [0.0f32; MAX_PLAYERS];
        for v in &mut ego_value_target {
            *v = read_finite_f16_io(&mut file, "ego_value_target")?;
        }
        let mut ego_rank_target = [0.0f32; MAX_PLAYERS];
        for v in &mut ego_rank_target {
            *v = read_finite_f16_io(&mut file, "ego_rank_target")?;
        }
        let mut ego_margin_target = [0.0f32; MAX_PLAYERS];
        for v in &mut ego_margin_target {
            *v = read_finite_f16_io(&mut file, "ego_margin_target")?;
        }
        let mut state_feat = [0.0f32; STATE_DIM];
        for v in &mut state_feat {
            *v = read_finite_f16_io(&mut file, "state_feat")?;
        }
        let k = read_u16_io(&mut file)? as usize;
        if k == 0 || k > MAX_CANDIDATE_ACTIONS {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "Corrupt replay sample: action count k={k} out of range 1..={MAX_CANDIDATE_ACTIONS}"
                ),
            ));
        }
        let actions_bytes = (k as u64).saturating_mul(REPLAY_ACTION_BYTES);
        rem_bytes = rem_bytes.checked_sub(actions_bytes).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "Corrupt replay sample: action count k={k} requires {actions_bytes} bytes, only {rem_bytes} remain"
                ),
            )
        })?;
        let mut visit_policy = Vec::with_capacity(k);
        let mut policy_sum = 0.0f32;
        for _ in 0..k {
            let p = read_finite_f16_io(&mut file, "visit_policy")?;
            if p < 0.0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("Corrupt replay sample: negative visit_policy={p}"),
                ));
            }
            policy_sum += p;
            visit_policy.push(p);
        }
        if !policy_sum.is_finite() || policy_sum <= 0.0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Corrupt replay sample: invalid visit_policy sum={policy_sum}"),
            ));
        }
        let mut action_feats = Vec::with_capacity(k);
        for _ in 0..k {
            let mut row = [0.0f32; ACTION_DIM];
            for v in &mut row {
                *v = read_finite_f16_io(&mut file, "action_feats")?;
            }
            action_feats.push(row);
        }
        if out.len() >= capacity {
            out.pop_front();
        }
        out.push_back(TrainingSample {
            state_feat,
            action_feats,
            visit_policy,
            policy_weight,
            ego_value_target,
            ego_rank_target,
            ego_margin_target,
            rem_turns_target,
            player_count,
        });
    }
    Ok(out)
}

fn read_u16_io<R: Read>(r: &mut R) -> std::io::Result<u16> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b)?;
    Ok(u16::from_le_bytes(b))
}

fn read_finite_f16_io<R: Read>(r: &mut R, field: &'static str) -> std::io::Result<f32> {
    let val = f16_to_f32(read_u16_io(r)?);
    if !val.is_finite() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("Corrupt replay sample: non-finite f16 in {field}"),
        ));
    }
    Ok(val)
}
