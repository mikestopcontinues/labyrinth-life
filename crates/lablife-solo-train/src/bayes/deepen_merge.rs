//! Rung-ladder math, persisted High-seed cell state cache, and exact game-count-weighted
//! sufficient-statistic merging for continuous solo deepening.

use super::snapshot::dataset_eval_to_summary_strict;
use anyhow::{Context, Result};
use lablife_lab::surrogate::{EvalFidelity, MultiModeObservation};
use lablife_rules::types::Power;
use lablife_solo::config::{CharmCommandTreatment, DefenseSlot, SoloConfig};
use lablife_solo_ai::SoloEvalSummary;
use lablife_store::solo::{
    SoloAblationRow, SoloDatasetConfigRow, SoloDatasetEvalRow, SoloDatasetSnapshot, SoloEvalRow,
};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Default maximum primary games per cell for the continuous doubling ladder
/// (`32 -> 96 -> 192 -> 384 -> 768`, with `orc128` scaling `64 -> 128 -> 256 -> 512`).
pub const DEFAULT_MAX_CELL_GAMES: u32 = 768;

/// Maximum single-step delta games added per deepening pass so uncapped runs stay responsive
/// to `SIGTERM` and hot-reloaded `solo-sweep-config.json` edits (`768 -> 1536 -> 2304 -> 3072`).
pub const MAX_DEEPEN_STEP_GAMES: u32 = 768;

const DERIVED_MODE_METRIC_KEYS: [&str; 4] = [
    "power_entropy_norm",
    "worst3_power_pick_rate",
    "sanctuary_pick_rate",
    "know_how_pick_rate",
];

/// Computes the next rung in the capped-step doubling ladder (`96->192->384->768->1536->2304->...`),
/// returning `None` once `cur_games >= max_cell_games`.
#[must_use]
pub fn next_rung_games(cur_games: u32, promote_games: u32, max_cell_games: u32) -> Option<u32> {
    if cur_games >= max_cell_games {
        return None;
    }
    if cur_games < promote_games {
        Some(promote_games.min(max_cell_games))
    } else {
        Some(
            cur_games
                .saturating_add(cur_games.min(MAX_DEEPEN_STEP_GAMES))
                .min(max_cell_games),
        )
    }
}

/// Scales the matched oracle game budget proportionally to `primary_games / promote_games`
/// (e.g., `promote=96, oracle=64` gives `96->64, 192->128, 384->256, 768->512`).
#[must_use]
pub fn target_oracle_games(primary_games: u32, promote_games: u32, base_oracle_games: u32) -> u32 {
    let denom = u64::from(promote_games.max(1));
    let num = u64::from(primary_games) * u64::from(base_oracle_games) + denom / 2;
    (num / denom).max(1).min(u64::from(u32::MAX)) as u32
}

/// In-memory view of one cell's persisted High-seed tier summaries and ablation rows.
#[derive(Debug, Clone, Default)]
pub struct PersistedCellEvalState {
    pub summaries_by_tier: HashMap<String, SoloEvalSummary>,
    pub ablations_by_kind: HashMap<String, SoloAblationRow>,
}

impl PersistedCellEvalState {
    /// Returns the persisted primary High-tier game count for the active engine mode,
    /// failing closed if the DB holds rows from the opposite engine mode (`exp128` vs `az`).
    pub fn primary_games(&self, is_neural: bool) -> Result<Option<u32>> {
        let (expected, opposite) = if is_neural {
            ("az", "exp128")
        } else {
            ("exp128", "az")
        };
        if self.summaries_by_tier.contains_key(opposite)
            && !self.summaries_by_tier.contains_key(expected)
        {
            anyhow::bail!(
                "refusing to mix engine modes during deepening: cell has `{opposite}` rows but runner expects `{expected}`"
            );
        }
        Ok(self.summaries_by_tier.get(expected).map(|s| s.num_games))
    }

    /// Updates persisted summaries & ablations in place after a Stage B promotion or deepening.
    pub fn record_outcome(
        &mut self,
        cfg: &SoloConfig,
        eval_rows: &[SoloEvalRow],
        ablation_rows: &[SoloAblationRow],
    ) -> Result<()> {
        let stub = SoloDatasetConfigRow {
            config_id: cfg.config_id(),
            archetype: cfg.archetype.key().to_owned(),
            label: cfg.label.clone(),
            is_control: cfg.is_control,
            config_json: String::new(),
            total: 0.0,
            sk: 0.0,
            dr: 0.0,
            tn: 0.0,
            ae: 0.0,
            sf: 0.0,
            mn: 0.0,
            pass_phase0: false,
            notes: String::new(),
        };
        for ev in eval_rows {
            if ev.agent_tier.starts_with("screen_") {
                continue;
            }
            let ds_ev = SoloDatasetEvalRow {
                config_id: ev.config_id.clone(),
                agent_tier: ev.agent_tier.clone(),
                num_games: ev.num_games,
                win_rate: ev.win_rate,
                avg_turns: ev.avg_turns,
                avg_progress_norm: ev.avg_progress_norm,
                zero_exit_rate: ev.zero_exit_rate,
                pure_rotary_rate: ev.pure_rotary_rate,
                stall_rotary_rate: Some(ev.stall_rotary_rate),
                unique_coord_ratio: ev.unique_coord_ratio,
                charm_cmd_pick_rate: ev.charm_cmd_pick_rate,
                charm_cmd_offer_rate: ev.charm_cmd_offer_rate,
                sanctuary_use_rate: ev.sanctuary_use_rate,
                clutch_rate: ev.clutch_rate,
                walking_dead_frac: ev.walking_dead_frac,
                avg_q_gap: ev.avg_q_gap,
                avg_max_no_progress: ev.avg_max_no_progress,
                min_power_pick_rate: ev.min_power_pick_rate,
                defeat_reasons_json: ev.defeat_reasons_json.clone(),
                power_offered_json: ev.power_offered_json.clone(),
                power_picked_json: ev.power_picked_json.clone(),
                mode_metrics_json: ev.mode_metrics_json.clone(),
            };
            self.summaries_by_tier.insert(
                ev.agent_tier.clone(),
                dataset_eval_to_summary_strict(&stub, &ds_ev)?,
            );
        }
        for abl in ablation_rows {
            self.ablations_by_kind
                .insert(abl.ablation_kind.clone(), abl.clone());
        }
        Ok(())
    }
}

/// Builds the per-`config_id` persisted High-seed evaluation & ablation cache from SQLite,
/// failing loudly if any persisted evaluation row has corrupt JSON or invalid counts.
pub fn load_persisted_eval_states(
    snapshot: &SoloDatasetSnapshot,
) -> Result<HashMap<String, PersistedCellEvalState>> {
    let cfg_by_id: HashMap<&str, &SoloDatasetConfigRow> = snapshot
        .configs
        .iter()
        .filter(|c| !c.is_control)
        .map(|c| (c.config_id.as_str(), c))
        .collect();
    let mut out: HashMap<String, PersistedCellEvalState> = HashMap::new();
    for ev in &snapshot.evals {
        if ev.agent_tier.starts_with("screen_") {
            continue;
        }
        let Some(&cfg_row) = cfg_by_id.get(ev.config_id.as_str()) else {
            continue;
        };
        out.entry(ev.config_id.clone())
            .or_default()
            .summaries_by_tier
            .insert(
                ev.agent_tier.clone(),
                dataset_eval_to_summary_strict(cfg_row, ev)?,
            );
    }
    for abl in &snapshot.ablations {
        if cfg_by_id.contains_key(abl.base_config_id.as_str()) {
            out.entry(abl.base_config_id.clone())
                .or_default()
                .ablations_by_kind
                .insert(abl.ablation_kind.clone(), abl.clone());
        }
    }
    Ok(out)
}

/// Replaces an existing `(cell, High)` observation in place so `MultiModeSurrogate` never
/// double-counts prior seeds as independent replicates.
pub fn replace_high_observation(
    observations: &mut Vec<MultiModeObservation>,
    new_obs: MultiModeObservation,
) {
    if let Some(slot) = observations
        .iter_mut()
        .find(|o| o.cell == new_obs.cell && o.fidelity == EvalFidelity::High)
    {
        *slot = new_obs;
    } else {
        observations.push(new_obs);
    }
}

fn validate_summary_finite(s: &SoloEvalSummary) -> Result<()> {
    let fields = [
        ("win_rate", s.win_rate),
        ("avg_turns", s.avg_turns),
        ("avg_progress_norm", s.avg_progress_norm),
        ("zero_exit_rate", s.zero_exit_rate),
        ("pure_rotary_rate", s.pure_rotary_rate),
        ("stall_rotary_rate", s.stall_rotary_rate),
        ("unique_coord_ratio", s.unique_coord_ratio),
        ("charm_cmd_pick_rate", s.charm_cmd_pick_rate),
        ("charm_cmd_offer_rate", s.charm_cmd_offer_rate),
        ("sanctuary_use_rate", s.sanctuary_use_rate),
        ("clutch_rate", s.clutch_rate),
        ("walking_dead_frac", s.walking_dead_frac),
        ("avg_q_gap", s.avg_q_gap),
        ("avg_max_no_progress", s.avg_max_no_progress),
        ("min_power_pick_rate", s.min_power_pick_rate),
    ];
    for (name, val) in fields {
        if !val.is_finite() {
            anyhow::bail!(
                "non-finite {name}={val} in summary {} tier {}",
                s.config_id,
                s.agent_tier
            );
        }
    }
    for (k, &v) in &s.mode_metrics {
        if !v.is_finite() {
            anyhow::bail!(
                "non-finite mode_metrics[{k}]={v} in summary {} tier {}",
                s.config_id,
                s.agent_tier
            );
        }
    }
    Ok(())
}

/// Merges two disjoint `SoloEvalSummary` slices via exact game-count-weighted sufficient
/// statistics and exact recomputation of all power-count-derived ratios (`charm_cmd_*`,
/// `min_power_pick_rate`, `power_entropy_norm`, `worst3_power_pick_rate`, and defense pick rate).
///
/// Note: `SoloEvalRow` persists `unique_coord_ratio` without raw `total_scoring_entries` /
/// `total_unique_coords`, so `unique_coord_ratio` uses game-count weighting (exact when scoring
/// entries per game are constant, approximate otherwise).
pub fn merge_eval_summaries(
    cfg: &SoloConfig,
    prev: &SoloEvalSummary,
    delta: &SoloEvalSummary,
) -> Result<SoloEvalSummary> {
    if prev.config_id != delta.config_id {
        anyhow::bail!(
            "cannot merge mismatched config_id: `{}` vs `{}`",
            prev.config_id,
            delta.config_id
        );
    }
    if prev.agent_tier != delta.agent_tier {
        anyhow::bail!(
            "cannot merge mismatched agent_tier on `{}`: `{}` vs `{}`",
            prev.config_id,
            prev.agent_tier,
            delta.agent_tier
        );
    }
    if prev.num_games == 0 || delta.num_games == 0 {
        anyhow::bail!(
            "cannot merge zero-game summary on `{}` tier `{}` (prev={}, delta={})",
            prev.config_id,
            prev.agent_tier,
            prev.num_games,
            delta.num_games
        );
    }
    validate_summary_finite(prev)?;
    validate_summary_finite(delta)?;

    let total_games = prev
        .num_games
        .checked_add(delta.num_games)
        .context("overflow summing num_games during merge")?;
    let n1 = f64::from(prev.num_games);
    let n2 = f64::from(delta.num_games);
    let n = f64::from(total_games);
    let wmean = |a: f32, b: f32| -> f32 { ((f64::from(a) * n1 + f64::from(b) * n2) / n) as f32 };

    let mut defeat_reasons = prev.defeat_reasons.clone();
    for (k, &v) in &delta.defeat_reasons {
        let slot = defeat_reasons.entry(k.clone()).or_insert(0);
        *slot = slot
            .checked_add(v)
            .context("overflow summing defeat_reasons during merge")?;
    }

    let mut power_offered = [0u32; 16];
    let mut power_picked = [0u32; 16];
    for i in 0..16 {
        power_offered[i] = prev.power_offered[i]
            .checked_add(delta.power_offered[i])
            .context("overflow summing power_offered during merge")?;
        power_picked[i] = prev.power_picked[i]
            .checked_add(delta.power_picked[i])
            .context("overflow summing power_picked during merge")?;
    }

    let cc_off =
        power_offered[Power::Charm.index()].saturating_add(power_offered[Power::Command.index()]);
    let cc_pick =
        power_picked[Power::Charm.index()].saturating_add(power_picked[Power::Command.index()]);
    let charm_cmd_pick_rate = if cc_off > 0 {
        (f64::from(cc_pick) / f64::from(cc_off)) as f32
    } else {
        0.0
    };
    let charm_cmd_offer_rate = (f64::from(cc_off) / n) as f32;

    let mut mode_metrics: BTreeMap<String, f64> = BTreeMap::new();
    let mut all_keys: HashSet<&str> = HashSet::new();
    for k in prev.mode_metrics.keys().chain(delta.mode_metrics.keys()) {
        if !DERIVED_MODE_METRIC_KEYS.contains(&k.as_str()) {
            all_keys.insert(k.as_str());
        }
    }
    for k in all_keys {
        let v1 = prev.mode_metrics.get(k).copied().ok_or_else(|| {
            anyhow::anyhow!(
                "cannot merge mismatched mode_metrics key `{k}` on `{}` tier `{}` (missing in prev)",
                prev.config_id,
                prev.agent_tier
            )
        })?;
        let v2 = delta.mode_metrics.get(k).copied().ok_or_else(|| {
            anyhow::anyhow!(
                "cannot merge mismatched mode_metrics key `{k}` on `{}` tier `{}` (missing in delta)",
                prev.config_id,
                prev.agent_tier
            )
        })?;
        mode_metrics.insert(k.to_owned(), (v1 * n1 + v2 * n2) / n);
    }

    let cc_disabled = matches!(
        cfg.common.charm_command,
        CharmCommandTreatment::DeadCharmCommand | CharmCommandTreatment::StripDeck91
    );
    let expected_live: u32 = if cc_disabled { 14 } else { 16 };
    let mut min_rate = 1.0f32;
    let mut live_rates: Vec<f32> = Vec::with_capacity(16);
    let total_picks: u64 = power_picked.iter().map(|&x| u64::from(x)).sum();
    let mut shannon = 0.0f64;
    for i in 0..16 {
        let is_cc = i == Power::Charm.index() || i == Power::Command.index();
        if !(cc_disabled && is_cc) {
            if power_offered[i] > 0 {
                let r = power_picked[i] as f32 / power_offered[i] as f32;
                min_rate = min_rate.min(r);
                live_rates.push(r);
            } else if total_games >= 16 {
                min_rate = 0.0;
                live_rates.push(0.0);
            }
        }
        if power_picked[i] > 0 && total_picks > 0 {
            let p = f64::from(power_picked[i]) / total_picks as f64;
            shannon -= p * p.ln();
        }
    }
    if live_rates.is_empty() {
        min_rate = 0.0;
    }
    live_rates.sort_by(f32::total_cmp);
    let worst3_avg = if live_rates.is_empty() {
        0.0
    } else {
        let k3 = live_rates.len().min(3);
        live_rates[..k3].iter().copied().sum::<f32>() / k3 as f32
    };
    let power_entropy_norm = (shannon / f64::from(expected_live).ln()).clamp(0.0, 1.0);
    mode_metrics.insert("power_entropy_norm".into(), power_entropy_norm);
    mode_metrics.insert("worst3_power_pick_rate".into(), f64::from(worst3_avg));
    let def_idx = Power::KnowHow.index();
    let def_pick_rate = if power_offered[def_idx] > 0 {
        f64::from(power_picked[def_idx]) / f64::from(power_offered[def_idx])
    } else {
        0.0
    };
    let def_metric_key = match cfg.common.defense_slot {
        DefenseSlot::Sanctuary => "sanctuary_pick_rate",
        DefenseSlot::KnowHow => "know_how_pick_rate",
    };
    mode_metrics.insert(def_metric_key.into(), def_pick_rate);

    Ok(SoloEvalSummary {
        config_id: prev.config_id.clone(),
        archetype: prev.archetype.clone(),
        label: prev.label.clone(),
        agent_tier: prev.agent_tier.clone(),
        num_games: total_games,
        win_rate: wmean(prev.win_rate, delta.win_rate),
        avg_turns: wmean(prev.avg_turns, delta.avg_turns),
        avg_progress_norm: wmean(prev.avg_progress_norm, delta.avg_progress_norm),
        zero_exit_rate: wmean(prev.zero_exit_rate, delta.zero_exit_rate),
        pure_rotary_rate: wmean(prev.pure_rotary_rate, delta.pure_rotary_rate),
        stall_rotary_rate: wmean(prev.stall_rotary_rate, delta.stall_rotary_rate),
        unique_coord_ratio: wmean(prev.unique_coord_ratio, delta.unique_coord_ratio)
            .clamp(0.0, 1.0),
        charm_cmd_pick_rate,
        charm_cmd_offer_rate,
        sanctuary_use_rate: wmean(prev.sanctuary_use_rate, delta.sanctuary_use_rate),
        clutch_rate: wmean(prev.clutch_rate, delta.clutch_rate),
        walking_dead_frac: wmean(prev.walking_dead_frac, delta.walking_dead_frac),
        avg_q_gap: wmean(prev.avg_q_gap, delta.avg_q_gap),
        avg_max_no_progress: wmean(prev.avg_max_no_progress, delta.avg_max_no_progress),
        min_power_pick_rate: min_rate,
        defeat_reasons,
        power_offered,
        power_picked,
        mode_metrics,
    })
}
