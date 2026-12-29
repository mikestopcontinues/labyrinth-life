use crate::eval::RoundEvalReport;
use crate::model::{FastNet, LabyrinthNet, LabyrinthNetConfig};
use crate::trainer_guards::save_bpk_atomic;
use burn::prelude::*;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct TrainConfig {
    /// Minimum/target number of rounds to train (e.g., `10` for Round 0 -> Round 10).
    pub rounds: usize,
    /// Optional upper bound when `--stop-on-plateau` is enabled to keep pushing until saturation.
    pub max_rounds: usize,
    pub stop_on_plateau: bool,
    pub plateau_min_gain_elo: f32,
    pub plateau_patience: usize,
    pub resume: bool,
    pub games_per_round: usize,
    pub fast_sims: usize,
    pub full_sims: usize,
    pub full_prob: f64,
    pub batch_size: usize,
    pub train_steps_per_round: usize,
    pub replay_capacity: usize,
    pub learning_rate: f64,
    pub weight_decay: f32,
    pub eval_sims: usize,
    pub eval_games: usize,
    pub checkpoint_dir: PathBuf,
    /// Optional Burn `.bpk` checkpoint to initialize Round 00 weights from (with a fresh replay buffer).
    pub init_checkpoint: Option<PathBuf>,
    /// `0` by default for pure emergent strategy (Tabula Rasa from Round 0).
    pub warmstart_games: usize,
    pub warmstart_steps: usize,
}

impl Default for TrainConfig {
    fn default() -> Self {
        Self {
            rounds: 12,
            max_rounds: 24,
            stop_on_plateau: false,
            plateau_min_gain_elo: 15.0,
            plateau_patience: 2,
            resume: false,
            games_per_round: 200,
            fast_sims: 24,
            full_sims: 200,
            full_prob: 0.35,
            batch_size: 256,
            train_steps_per_round: 220,
            replay_capacity: 240_000,
            learning_rate: 1.6e-4,
            weight_decay: 1e-3,
            eval_sims: 48,
            eval_games: 20,
            checkpoint_dir: PathBuf::from("checkpoints/generalist-v12-film"),
            init_checkpoint: None,
            warmstart_games: 0,
            warmstart_steps: 400,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct TrainingState {
    pub(super) completed_round: usize,
    pub(super) best_round: usize,
    pub(super) best_combined_elo: f32,
    pub(super) plateau_streak: usize,
    pub(super) total_games_played: usize,
    pub(super) total_samples_seen: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct RoundMetricsRecord {
    pub(super) round: usize,
    pub(super) games_this_round: usize,
    pub(super) completed_games: usize,
    pub(super) new_samples: usize,
    pub(super) full_policy_samples: usize,
    pub(super) replay_size: usize,
    pub(super) avg_turns: f32,
    pub(super) sd_rate: f32,
    pub(super) v_loss: f32,
    pub(super) p_loss: f32,
    pub(super) aux_loss: f32,
    pub(super) lr: f64,
    pub(super) sp_sec: f32,
    pub(super) gpu_sec: f32,
    pub(super) eval_sec: f32,
    pub(super) is_new_best: bool,
    pub(super) eval: RoundEvalReport,
}

pub fn save_checkpoint(model: &LabyrinthNet, path: &Path) {
    save_bpk_atomic(model, path).unwrap_or_else(|e| panic!("{e}"));
}

pub fn load_fast_net_from_checkpoint(path: &Path) -> FastNet {
    if matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("laz" | "llnn")
    ) {
        let bytes = std::fs::read(path).expect("read LLNN/LAZ file");
        return FastNet::from_bytes(&bytes).expect("parse LLNN/LAZ weights");
    }
    let device = Device::default();
    let cfg = LabyrinthNetConfig::new();
    let model = LabyrinthNet::new(&cfg, &device).load_file(path);
    model.to_fast_net()
}

pub(super) fn load_league_checkpoints(
    dir: &Path,
    up_to_round: usize,
    round: usize,
) -> Vec<FastNet> {
    let mut nets = Vec::new();
    // Sample 2 historical checkpoints per round (latest + rotating older anchor) so self-play
    // maintains full historical opponent diversity across rounds while keeping <= 3 simultaneous
    // Metal models in SLC (2.5x larger per-model GPU batches, zero SLC weight thrashing!).
    let mut picked: Vec<usize> = Vec::with_capacity(2);
    picked.push(up_to_round);
    if up_to_round > 0 {
        let older_idx = round % up_to_round;
        if older_idx != up_to_round {
            picked.push(older_idx);
        }
    }
    for r in picked {
        let p = dir.join(format!("round-{r:02}.bpk"));
        if p.exists() {
            nets.push(load_fast_net_from_checkpoint(&p));
        }
    }
    nets
}

pub(super) fn append_metrics_jsonl(path: &Path, rec: &RoundMetricsRecord) {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .expect("open metrics.jsonl");
    let line = serde_json::to_string(rec).expect("serialize metrics");
    writeln!(file, "{line}").expect("write metrics.jsonl");
}
