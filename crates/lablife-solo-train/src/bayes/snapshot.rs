//! Snapshot reconstruction on resume so Stage A (`Screen`) and Stage B (`High`) observations
//! recover bit-exact scores from `screen_*` and canonical High-seed `solo_evaluations` rows.

use super::eval_cell::{
    EvaluatedCellRecord, SCREEN_AUDIENCE_MN_PLACEHOLDER, SCREEN_AUDIENCE_SF_PLACEHOLDER, SeSample,
    estimate_obs_se, evaluate_audience_bundle,
};
use super::space_map::solo_config_to_cell;
use anyhow::{Context, Result};
use lablife_lab::surrogate::{
    EvalFidelity, MultiModeCellId, MultiModeFactorSpace, MultiModeObservation,
};
use lablife_solo::config::SoloConfig;
use lablife_solo_ai::{
    SOLO_SCORE_VERSION_PREFIX, SOLO_SCREEN_SCORE_VERSION_PREFIX, SoloEvalSummary,
    SoloScoreBreakdown, compute_solo_screen_score,
};
use lablife_store::solo::{SoloDatasetConfigRow, SoloDatasetEvalRow, SoloEvalRow};
use std::collections::{BTreeMap, HashMap};

/// Converts Stage A `rnd`/`grd`/`clb32` rows into archived `screen_rnd`/`screen_grd`/`screen_clb32`
/// rows persisted inside the Stage B atomic transaction.
#[must_use]
pub fn archive_screen_rows(rows: &[SoloEvalRow]) -> Vec<SoloEvalRow> {
    let mut out = Vec::with_capacity(3);
    for r in rows {
        let archived_tier = match r.agent_tier.as_str() {
            "rnd" => "screen_rnd",
            "grd" => "screen_grd",
            "clb32" => "screen_clb32",
            _ => continue,
        };
        let mut copy = r.clone();
        archived_tier.clone_into(&mut copy.agent_tier);
        out.push(copy);
    }
    out
}

/// Converts stored `SoloDatasetEvalRow`s (already archived `screen_*` or raw `rnd`/`grd`/`clb32`)
/// into `screen_*` [`SoloEvalRow`]s for a resumed promotion.
#[must_use]
pub fn archive_screen_rows_from_dataset(
    run_id: &str,
    evals: &[SoloDatasetEvalRow],
    config_id: &str,
) -> Vec<SoloEvalRow> {
    let mut by_tier: HashMap<&str, &SoloDatasetEvalRow> = HashMap::new();
    for ev in evals {
        if ev.config_id == config_id {
            by_tier.insert(ev.agent_tier.as_str(), ev);
        }
    }
    let has_archived = by_tier.contains_key("screen_rnd")
        && by_tier.contains_key("screen_grd")
        && by_tier.contains_key("screen_clb32");
    let mapping: [(&str, &str); 3] = if has_archived {
        [
            ("screen_rnd", "screen_rnd"),
            ("screen_grd", "screen_grd"),
            ("screen_clb32", "screen_clb32"),
        ]
    } else {
        [
            ("rnd", "screen_rnd"),
            ("grd", "screen_grd"),
            ("clb32", "screen_clb32"),
        ]
    };
    let mut out = Vec::with_capacity(3);
    for (src_tier, dst_tier) in mapping {
        if let Some(ev) = by_tier.get(src_tier) {
            out.push(SoloEvalRow {
                run_id: run_id.to_owned(),
                config_id: ev.config_id.clone(),
                agent_tier: dst_tier.to_owned(),
                num_games: ev.num_games,
                win_rate: ev.win_rate,
                avg_turns: ev.avg_turns,
                avg_progress_norm: ev.avg_progress_norm,
                zero_exit_rate: ev.zero_exit_rate,
                pure_rotary_rate: ev.pure_rotary_rate,
                stall_rotary_rate: ev.stall_rotary_rate.unwrap_or(0.0),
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
            });
        }
    }
    out
}

/// Strict decoder for deepening: fails loudly on corrupt JSON, wrong array lengths, invalid
/// game counts, or missing `stall_rotary_rate` instead of silently zeroing stored rows.
pub(super) fn dataset_eval_to_summary_strict(
    row: &SoloDatasetConfigRow,
    ev: &SoloDatasetEvalRow,
) -> Result<SoloEvalSummary> {
    if ev.num_games <= 0 || ev.num_games > i64::from(u32::MAX) {
        anyhow::bail!(
            "invalid persisted num_games={} for `{}` tier `{}`",
            ev.num_games,
            row.label,
            ev.agent_tier
        );
    }
    let stall_rotary_rate = ev.stall_rotary_rate.ok_or_else(|| {
        anyhow::anyhow!(
            "missing persisted stall_rotary_rate for `{}` tier `{}`",
            row.label,
            ev.agent_tier
        )
    })?;
    let defeat_reasons: BTreeMap<String, u32> = serde_json::from_str(&ev.defeat_reasons_json)
        .with_context(|| {
            format!(
                "corrupt defeat_reasons_json for `{}` tier `{}`",
                row.label, ev.agent_tier
            )
        })?;
    let off_vec: Vec<u32> = serde_json::from_str(&ev.power_offered_json).with_context(|| {
        format!(
            "corrupt power_offered_json for `{}` tier `{}`",
            row.label, ev.agent_tier
        )
    })?;
    let power_offered: [u32; 16] = off_vec.try_into().map_err(|v: Vec<u32>| {
        anyhow::anyhow!(
            "invalid power_offered_json len={} (expected 16) for `{}` tier `{}`",
            v.len(),
            row.label,
            ev.agent_tier
        )
    })?;
    let pick_vec: Vec<u32> = serde_json::from_str(&ev.power_picked_json).with_context(|| {
        format!(
            "corrupt power_picked_json for `{}` tier `{}`",
            row.label, ev.agent_tier
        )
    })?;
    let power_picked: [u32; 16] = pick_vec.try_into().map_err(|v: Vec<u32>| {
        anyhow::anyhow!(
            "invalid power_picked_json len={} (expected 16) for `{}` tier `{}`",
            v.len(),
            row.label,
            ev.agent_tier
        )
    })?;
    let mode_metrics: BTreeMap<String, f64> = serde_json::from_str(&ev.mode_metrics_json)
        .with_context(|| {
            format!(
                "corrupt mode_metrics_json for `{}` tier `{}`",
                row.label, ev.agent_tier
            )
        })?;
    Ok(SoloEvalSummary {
        config_id: ev.config_id.clone(),
        archetype: row.archetype.clone(),
        label: row.label.clone(),
        agent_tier: ev.agent_tier.clone(),
        num_games: ev.num_games as u32,
        win_rate: ev.win_rate as f32,
        avg_turns: ev.avg_turns as f32,
        avg_progress_norm: ev.avg_progress_norm as f32,
        zero_exit_rate: ev.zero_exit_rate as f32,
        pure_rotary_rate: ev.pure_rotary_rate as f32,
        stall_rotary_rate: stall_rotary_rate as f32,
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
    })
}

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

fn is_compatible_score_notes(notes: &str) -> bool {
    let trimmed = notes.trim();
    trimmed
        .strip_prefix(SOLO_SCORE_VERSION_PREFIX)
        .is_some_and(|rest| rest.starts_with(':'))
        || trimmed
            .strip_prefix(SOLO_SCREEN_SCORE_VERSION_PREFIX)
            .is_some_and(|rest| rest.starts_with(':'))
}

/// Fails closed when resuming a SQLite DB whose existing `solo_scores.notes` rows were scored
/// under an older or mismatched scoring formula, preventing silent `Screen`/`High` scale mixing.
pub fn ensure_compatible_score_versions(configs: &[SoloDatasetConfigRow]) -> Result<()> {
    for row in configs {
        if row.is_control {
            continue;
        }
        if !is_compatible_score_notes(&row.notes) {
            anyhow::bail!(
                "refusing to resume DB with incompatible score version on `{}` (notes={:?}); expected `{SOLO_SCREEN_SCORE_VERSION_PREFIX}:...` or `{SOLO_SCORE_VERSION_PREFIX}:...` — start a fresh Wave-6.5 DB (e.g., solo-bayes-wave65.sqlite) instead of mixing score versions",
                row.label,
                row.notes
            );
        }
    }
    Ok(())
}

/// Reconstructs `MultiModeObservation`s and `EvaluatedCellRecord`s from an existing SQLite
/// snapshot on resume.
///
/// Stage A (`Screen`) prefers archived `screen_rnd`/`screen_grd`/`screen_clb32` when present
/// (falling back to `rnd`/`grd`/`clb32` on screened-only cells) and recomputes via
/// [`compute_solo_screen_score`] with neutral `SF`/`MN` placeholders for `1P BGG`.
/// Stage B (`High`) reads the canonical CRN-aligned `solo_scores` row plus `clb32.win_rate`.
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
    ensure_compatible_score_versions(configs)?;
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
        let orc_ev = tier_map.get("az_orc").or_else(|| tier_map.get("orc128"));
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

        let screen_triple = match (
            tier_map.get("screen_rnd"),
            tier_map.get("screen_grd"),
            tier_map.get("screen_clb32"),
        ) {
            (Some(r), Some(g), Some(c)) => Some((*r, *g, *c)),
            _ if high_ev.is_none() => match (
                tier_map.get("rnd"),
                tier_map.get("grd"),
                tier_map.get("clb32"),
            ) {
                (Some(r), Some(g), Some(c)) => Some((*r, *g, *c)),
                _ => None,
            },
            _ => None,
        };

        if let Some((rnd_r, grd_r, clb_r)) = screen_triple {
            let rnd_s = dataset_eval_to_summary(row, rnd_r);
            let grd_s = dataset_eval_to_summary(row, grd_r);
            let clb_s = dataset_eval_to_summary(row, clb_r);
            let screen_bd = compute_solo_screen_score(&rnd_s, &grd_s, &clb_s);
            let bundle = evaluate_audience_bundle(
                &cfg,
                &screen_bd,
                Some(SCREEN_AUDIENCE_SF_PLACEHOLDER),
                Some(SCREEN_AUDIENCE_MN_PLACEHOLDER),
                clb_r.win_rate,
                clb_r.avg_turns,
                clb_r.pure_rotary_rate,
                clb_r.stall_rotary_rate.unwrap_or(0.0),
                base_mp_bgg,
                solo_voter_share,
            )
            .with_context(|| format!("reconstruct Screen audience for {}", row.label))?;
            let clb_games = clb_r.num_games.max(1) as u32;
            let (score_se, appeal_se) = estimate_obs_se(SeSample {
                fidelity: EvalFidelity::Screen,
                clb_win_rate: clb_r.win_rate,
                clb_games,
                primary_win_rate: clb_r.win_rate,
                primary_games: clb_games,
                oracle_win_rate: None,
                oracle_games: 0,
            });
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
                    high_minus_clb32: None,
                    is_inverted: None,
                    high_games: None,
                },
            );
        }

        if let Some(hv) = high_ev {
            let clb_hi = tier_map.get("clb32").copied();
            let human_wr = clb_hi.map_or(hv.win_rate, |c| c.win_rate);
            let clb_games = clb_hi.map_or(hv.num_games, |c| c.num_games).max(1) as u32;
            let bundle = evaluate_audience_bundle(
                &cfg,
                &stored_score_bd,
                None,
                None,
                human_wr,
                hv.avg_turns,
                hv.pure_rotary_rate,
                hv.stall_rotary_rate.unwrap_or(0.0),
                base_mp_bgg,
                solo_voter_share,
            )
            .with_context(|| format!("reconstruct High audience for {}", row.label))?;
            let (score_se, appeal_se) = estimate_obs_se(SeSample {
                fidelity: EvalFidelity::High,
                clb_win_rate: human_wr,
                clb_games,
                primary_win_rate: hv.win_rate,
                primary_games: hv.num_games.max(1) as u32,
                oracle_win_rate: orc_ev.map(|o| o.win_rate),
                oracle_games: orc_ev.map_or(0, |o| o.num_games.max(1) as u32),
            });
            let high_minus_clb32 = clb_hi.map(|c| hv.win_rate - c.win_rate);
            let is_inverted = clb_hi.map(|c| hv.win_rate < c.win_rate);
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
                    high_minus_clb32,
                    is_inverted,
                    high_games: Some(hv.num_games.max(1) as u32),
                },
            );
        }
    }

    Ok((obs, records))
}
