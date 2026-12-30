//! Snapshot reconstruction on resume so Stage A (`Screen`) and Stage B (`High`) observations
//! recover unbiased scores without leaking Stage B's `solo_scores` row into Stage A pairs.

use super::eval_cell::{EvaluatedCellRecord, estimate_obs_se, evaluate_audience_bundle};
use super::space_map::solo_config_to_cell;
use anyhow::{Context, Result};
use lablife_lab::surrogate::{
    EvalFidelity, MultiModeCellId, MultiModeFactorSpace, MultiModeObservation,
};
use lablife_solo::config::SoloConfig;
use lablife_solo_ai::{SoloEvalSummary, SoloScoreBreakdown, compute_solo_score};
use lablife_store::solo::{SoloDatasetConfigRow, SoloDatasetEvalRow};
use std::collections::{BTreeMap, HashMap};

fn dataset_eval_to_summary(row: &SoloDatasetConfigRow, ev: &SoloDatasetEvalRow) -> SoloEvalSummary {
    let defeat_reasons: BTreeMap<String, u32> =
        serde_json::from_str(&ev.defeat_reasons_json).unwrap_or_default();
    let power_offered: [u32; 16] = serde_json::from_str(&ev.power_offered_json)
        .ok()
        .and_then(|v: Vec<u32>| v.try_into().ok())
        .unwrap_or([0; 16]);
    let power_picked: [u32; 16] = serde_json::from_str(&ev.power_picked_json)
        .ok()
        .and_then(|v: Vec<u32>| v.try_into().ok())
        .unwrap_or([0; 16]);
    let mode_metrics: BTreeMap<String, f64> =
        serde_json::from_str(&ev.mode_metrics_json).unwrap_or_default();
    SoloEvalSummary {
        config_id: ev.config_id.clone(),
        archetype: row.archetype.clone(),
        label: row.label.clone(),
        agent_tier: ev.agent_tier.clone(),
        num_games: ev.num_games.max(1) as u32,
        win_rate: ev.win_rate as f32,
        avg_turns: ev.avg_turns as f32,
        avg_progress_norm: ev.avg_progress_norm as f32,
        zero_exit_rate: ev.zero_exit_rate as f32,
        pure_rotary_rate: ev.pure_rotary_rate as f32,
        stall_rotary_rate: ev.stall_rotary_rate.unwrap_or(0.0) as f32,
        unique_coord_ratio: ev.unique_coord_ratio as f32,
        charm_cmd_pick_rate: ev.charm_cmd_pick_rate as f32,
        charm_cmd_offer_rate: ev.charm_cmd_offer_rate as f32,
        sanctuary_use_rate: ev.sanctuary_use_rate as f32,
        clutch_rate: ev.clutch_rate as f32,
        walking_dead_frac: ev.walking_dead_frac as f32,
        avg_q_gap: ev.avg_q_gap as f32,
        avg_max_no_progress: ev.avg_max_no_progress as f32,
        min_power_pick_rate: ev.min_power_pick_rate as f32,
        defeat_reasons,
        power_offered,
        power_picked,
        mode_metrics,
    }
}

/// Reconstructs `MultiModeObservation`s and `EvaluatedCellRecord`s from an existing SQLite
/// snapshot on resume.
///
/// When both Stage A (`Screen`) and Stage B (`High`) rows exist for a cell, `solo_scores` holds
/// the Stage B score, so Stage A's observation score is recomputed from the preserved Stage A
/// `rnd`/`grd`/`clb32`(+`pol`) `solo_evaluations` rows to avoid zeroing out `delta = High - Screen`.
pub fn reconstruct_from_snapshot(
    space: &MultiModeFactorSpace,
    configs: &[SoloDatasetConfigRow],
    evals: &[SoloDatasetEvalRow],
    base_mp_bgg: f64,
    solo_voter_share: f64,
) -> Result<(
    Vec<MultiModeObservation>,
    HashMap<MultiModeCellId, EvaluatedCellRecord>,
)> {
    let mut evals_by_cfg: HashMap<&str, HashMap<&str, &SoloDatasetEvalRow>> = HashMap::new();
    for ev in evals {
        evals_by_cfg
            .entry(ev.config_id.as_str())
            .or_default()
            .insert(ev.agent_tier.as_str(), ev);
    }

    let mut obs = Vec::new();
    let mut records = HashMap::new();
    for row in configs {
        if row.is_control {
            continue;
        }
        let Ok(cfg) = serde_json::from_str::<SoloConfig>(&row.config_json) else {
            continue;
        };
        let Some(cell) = solo_config_to_cell(space, &cfg) else {
            continue;
        };
        let Some(tier_map) = evals_by_cfg.get(row.config_id.as_str()) else {
            continue;
        };

        let high_ev = tier_map.get("az").or_else(|| tier_map.get("exp128"));
        let stored_score_bd = SoloScoreBreakdown {
            total: row.total as f32,
            sk: row.sk as f32,
            dr: row.dr as f32,
            tn: row.tn as f32,
            ae: row.ae as f32,
            sf: row.sf as f32,
            mn: row.mn as f32,
            pass_phase0: row.pass_phase0,
            notes: row.notes.clone(),
        };

        if let Some(screen_ev) = tier_map.get("pol").or_else(|| tier_map.get("clb32")) {
            let screen_score_opt = if high_ev.is_some() {
                match (
                    tier_map.get("rnd"),
                    tier_map.get("grd"),
                    tier_map.get("clb32"),
                ) {
                    (Some(rnd_r), Some(grd_r), Some(clb_r)) => {
                        let rnd_s = dataset_eval_to_summary(row, rnd_r);
                        let grd_s = dataset_eval_to_summary(row, grd_r);
                        let clb_s = dataset_eval_to_summary(row, clb_r);
                        let pol_s = tier_map.get("pol").map(|p| dataset_eval_to_summary(row, p));
                        Some(compute_solo_score(
                            &rnd_s,
                            &grd_s,
                            &clb_s,
                            pol_s.as_ref(),
                            None,
                            &[],
                        ))
                    }
                    _ => None,
                }
            } else {
                Some(stored_score_bd.clone())
            };

            if let Some(screen_bd) = screen_score_opt {
                let bundle = evaluate_audience_bundle(
                    &cfg,
                    &screen_bd,
                    screen_ev.win_rate,
                    screen_ev.avg_turns,
                    screen_ev.pure_rotary_rate,
                    screen_ev.stall_rotary_rate.unwrap_or(0.0),
                    base_mp_bgg,
                    solo_voter_share,
                )
                .with_context(|| format!("reconstruct Screen audience for {}", row.label))?;
                let (score_se, appeal_se) = estimate_obs_se(
                    EvalFidelity::Screen,
                    screen_ev.win_rate,
                    screen_ev.num_games.max(1) as u32,
                );
                obs.push(MultiModeObservation {
                    cell,
                    fidelity: EvalFidelity::Screen,
                    score: f64::from(screen_bd.total),
                    score_se,
                    appeal: bundle.audience.solo_bgg,
                    appeal_se,
                });
                records.insert(
                    cell,
                    EvaluatedCellRecord {
                        cell,
                        config_id: row.config_id.clone(),
                        archetype: row.archetype.clone(),
                        label: row.label.clone(),
                        fidelity: EvalFidelity::Screen,
                        score: f64::from(screen_bd.total),
                        audience: bundle.audience,
                    },
                );
            }
        }

        if let Some(hv) = high_ev {
            let bundle = evaluate_audience_bundle(
                &cfg,
                &stored_score_bd,
                hv.win_rate,
                hv.avg_turns,
                hv.pure_rotary_rate,
                hv.stall_rotary_rate.unwrap_or(0.0),
                base_mp_bgg,
                solo_voter_share,
            )
            .with_context(|| format!("reconstruct High audience for {}", row.label))?;
            let (score_se, appeal_se) =
                estimate_obs_se(EvalFidelity::High, hv.win_rate, hv.num_games.max(1) as u32);
            obs.push(MultiModeObservation {
                cell,
                fidelity: EvalFidelity::High,
                score: row.total,
                score_se,
                appeal: bundle.audience.solo_bgg,
                appeal_se,
            });
            records.insert(
                cell,
                EvaluatedCellRecord {
                    cell,
                    config_id: row.config_id.clone(),
                    archetype: row.archetype.clone(),
                    label: row.label.clone(),
                    fidelity: EvalFidelity::High,
                    score: row.total,
                    audience: bundle.audience,
                },
            );
        }
    }

    Ok((obs, records))
}
