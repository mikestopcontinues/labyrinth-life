//! Live multi-mode Solo Bayesian surrogate & interactive configurator (`POST /api/solo/tuner`).

use super::audience::{DEFAULT_BASE_MP_BGG, DEFAULT_SOLO_VOTER_SHARE};
use super::sweep::{load_active_sweep_mask_cached, serialize_wave6_space_meta};
use super::tuner_fit::{MeasuredSoloPillars, encode_mode_levels, load_surrogate_session};
pub use super::tuner_fit::{
    SoloSurrogateCacheKey, SoloSurrogateSession, try_canonical_wave6_multi_mode_space,
};
use super::{resolve_solo_dbs_with_stamps, solo_wave6_mode_def};
use crate::cache::LabdCache;
use crate::config::LabdConfig;
use crate::error::{LabdError, LabdResult};
use lablife_audience::solo::{SoloAudienceResult, try_evaluate_shared_box_uplift};
use lablife_audience::solo_space::SoloWave6ModeDef;
use lablife_lab::surrogate::{MultiModeActiveMask, MultiModeCellId, MultiModeFactorSpace};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloTunerRequest {
    pub dataset: Option<String>,
    pub mode_id: Option<String>,
    pub axes: Option<BTreeMap<String, String>>,
    pub cell_key: Option<String>,
    pub config_id: Option<String>,
    pub baseline_cell_key: Option<String>,
    pub baseline_config_id: Option<String>,
}

struct ForbiddenTarget {
    mode_def: &'static SoloWave6ModeDef,
    levels: BTreeMap<String, String>,
    reason: String,
}

enum ResolvedTarget {
    Cell(MultiModeCellId),
    Forbidden(ForbiddenTarget),
    None,
}

#[derive(Debug, Clone)]
struct EvalResult {
    cell_key: String,
    source: &'static str,
    fidelity: &'static str,
    config_id: Option<String>,
    label: String,
    active_in_sweep: bool,
    solo_score: f64,
    solo_score_sd: f64,
    solo_bgg: f64,
    solo_bgg_sd: f64,
    combined_box_bgg: f64,
    shared_box_uplift: f64,
    win_rate: Option<f64>,
    avg_turns: Option<f64>,
    games_tested: u32,
    pass_phase0: Option<bool>,
    pillars: Option<MeasuredSoloPillars>,
}

fn forbidden_reason_for(
    mode_def: &SoloWave6ModeDef,
    levels: &BTreeMap<String, String>,
) -> Option<String> {
    for &(ax_a, lv_a, ax_b, lv_b) in mode_def.forbidden_pairs {
        if levels.get(ax_a).map(String::as_str) == Some(lv_a)
            && levels.get(ax_b).map(String::as_str) == Some(lv_b)
        {
            let a_def = mode_def.axes.iter().find(|a| a.name == ax_a);
            let b_def = mode_def.axes.iter().find(|a| a.name == ax_b);
            let a_lbl = a_def.map_or(ax_a, |d| d.label);
            let b_lbl = b_def.map_or(ax_b, |d| d.label);
            let lv_a_lbl = a_def
                .and_then(|d| d.options.iter().find(|o| o.value == lv_a))
                .map_or(lv_a, |o| o.label);
            let lv_b_lbl = b_def
                .and_then(|d| d.options.iter().find(|o| o.value == lv_b))
                .map_or(lv_b, |o| o.label);
            return Some(format!(
                "Incompatible combination: {a_lbl} ({lv_a_lbl}) cannot be paired with {b_lbl} ({lv_b_lbl})."
            ));
        }
    }
    None
}

fn build_box_uplift(base_mp_bgg: f64, solo_bgg: f64, voter_share: f64) -> (f64, f64) {
    let safe_base = if base_mp_bgg.is_finite() {
        base_mp_bgg
    } else {
        DEFAULT_BASE_MP_BGG
    };
    let safe_share = if voter_share.is_finite() {
        voter_share.clamp(0.0, 1.0)
    } else {
        DEFAULT_SOLO_VOTER_SHARE
    };
    if !solo_bgg.is_finite() {
        return (safe_base, 0.0);
    }
    let clamped_bgg = solo_bgg.clamp(3.0, 9.2);
    let approval = ((clamped_bgg - 5.2) / 2.6).clamp(0.05, 0.96);
    let proxy = SoloAudienceResult {
        mode_id: "surrogate".to_owned(),
        solo_bgg: clamped_bgg,
        solo_best_pct: 0.0,
        solo_rec_pct: 0.0,
        solo_not_rec_pct: ((1.0 - approval) * 90.0).clamp(2.0, 92.0),
        puzzle_tactician_bgg: clamped_bgg,
        brisk_lunchbreak_bgg: clamped_bgg,
        automa_skeptic_bgg: clamped_bgg,
        bounce_flags: Vec::new(),
    };
    if let Ok(u) = try_evaluate_shared_box_uplift(safe_base, &proxy, safe_share)
        && u.combined_box_bgg.is_finite()
        && u.solo_uplift_delta.is_finite()
    {
        (u.combined_box_bgg, u.solo_uplift_delta)
    } else {
        let combined = (1.0 - safe_share) * safe_base + safe_share * clamped_bgg;
        (combined, combined - safe_base)
    }
}

fn evaluate_cell(
    session: &SoloSurrogateSession,
    space: &MultiModeFactorSpace,
    mask: Option<&MultiModeActiveMask>,
    cell: MultiModeCellId,
) -> LabdResult<EvalResult> {
    let cell_key = space
        .key_for_cell(cell)
        .map_err(|e| LabdError::Internal(anyhow::anyhow!("key_for_cell: {e}")))?;
    let active_in_sweep = mask.is_none_or(|m| m.is_cell_active(cell));
    if let Some(m) = session.measured_by_cell.get(&cell) {
        return Ok(EvalResult {
            cell_key,
            source: "measured",
            fidelity: m.fidelity,
            config_id: Some(m.config_id.clone()),
            label: m.label.clone(),
            active_in_sweep,
            solo_score: m.solo_score,
            solo_score_sd: m.score_se,
            solo_bgg: m.solo_bgg,
            solo_bgg_sd: m.bgg_se,
            combined_box_bgg: m.combined_box_bgg,
            shared_box_uplift: m.shared_box_uplift,
            win_rate: m.win_rate,
            avg_turns: m.avg_turns,
            games_tested: m.games_tested,
            pass_phase0: Some(m.pass_phase0),
            pillars: Some(m.pillars.clone()),
        });
    }
    let Some(surr) = &session.surrogate else {
        return Err(LabdError::Conflict(
            "surrogate unavailable for untested cell".to_owned(),
        ));
    };
    let post = surr
        .predict_cell(space, cell)
        .map_err(|e| LabdError::Internal(anyhow::anyhow!("predict_cell: {e}")))?;
    let (combined_box_bgg, shared_box_uplift) = build_box_uplift(
        session.base_mp_bgg,
        post.appeal_mean,
        session.solo_voter_share,
    );
    Ok(EvalResult {
        label: format!("est/{cell_key}"),
        cell_key,
        source: "surrogate",
        fidelity: "surrogate",
        config_id: None,
        active_in_sweep,
        solo_score: post.score_mean,
        solo_score_sd: post.score_sd,
        solo_bgg: post.appeal_mean,
        solo_bgg_sd: post.appeal_sd,
        combined_box_bgg,
        shared_box_uplift,
        win_rate: None,
        avg_turns: None,
        games_tested: 0,
        pass_phase0: None,
        pillars: None,
    })
}

fn eval_to_json(ev: &EvalResult) -> Value {
    json!({
        "cellKey": ev.cell_key,
        "source": ev.source,
        "fidelity": ev.fidelity,
        "configId": ev.config_id,
        "label": ev.label,
        "activeInSweep": ev.active_in_sweep,
        "soloScore": ev.solo_score,
        "soloScoreSd": ev.solo_score_sd,
        "soloBgg": ev.solo_bgg,
        "soloBggSd": ev.solo_bgg_sd,
        "combinedBoxBgg": ev.combined_box_bgg,
        "sharedBoxUplift": ev.shared_box_uplift,
        "winRate": ev.win_rate,
        "avgTurns": ev.avg_turns,
        "gamesTested": ev.games_tested,
        "passPhase0": ev.pass_phase0,
        "pillars": ev.pillars,
    })
}

fn resolve_target_cell(
    session: &SoloSurrogateSession,
    space: &MultiModeFactorSpace,
    req: &SoloTunerRequest,
) -> ResolvedTarget {
    if let Some(ck) = req.cell_key.as_deref()
        && let Some(cell) = space.cell_from_key(ck)
    {
        return ResolvedTarget::Cell(cell);
    }
    if let Some(cid) = req.config_id.as_deref()
        && let Some(&cell) = session.cell_by_config_id.get(cid)
    {
        return ResolvedTarget::Cell(cell);
    }
    if let Some(mode_id) = req.mode_id.as_deref()
        && let Some(mode_def) = solo_wave6_mode_def(mode_id)
    {
        if let Some(axes) = &req.axes
            && !axes.is_empty()
        {
            if let Some(cell) = encode_mode_levels(space, mode_id, axes) {
                return ResolvedTarget::Cell(cell);
            }
            if let Some(reason) = forbidden_reason_for(mode_def, axes) {
                return ResolvedTarget::Forbidden(ForbiddenTarget {
                    mode_def,
                    levels: axes.clone(),
                    reason,
                });
            }
        }
        if let Some(best) = session
            .best_by_mode
            .get(mode_id)
            .and_then(|b| b.score.as_ref())
            && let Some(cell) = space.cell_from_key(&best.cell_key)
        {
            return ResolvedTarget::Cell(cell);
        }
        if let Some(mode_idx) = space.mode_index(mode_id)
            && let Some(first) = space.enumerate_mode_cells(mode_idx).into_iter().next()
        {
            return ResolvedTarget::Cell(first);
        }
    }
    if let Some(best) = session.global_bests.score.as_ref()
        && let Some(cell) = space.cell_from_key(&best.cell_key)
    {
        return ResolvedTarget::Cell(cell);
    }
    space
        .enumerate_coherent_cells()
        .into_iter()
        .next()
        .map_or(ResolvedTarget::None, ResolvedTarget::Cell)
}

fn build_axes_response(
    session: &SoloSurrogateSession,
    space: &MultiModeFactorSpace,
    mask: Option<&MultiModeActiveMask>,
    mode_def: &SoloWave6ModeDef,
    cur_levels: &BTreeMap<String, String>,
    cur_eval: Option<&EvalResult>,
) -> Vec<Value> {
    let mut axes_out = Vec::with_capacity(mode_def.axes.len());
    for ax in mode_def.axes {
        let cur_val = cur_levels.get(ax.name).map_or("", String::as_str);
        let mut options = Vec::with_capacity(ax.options.len());
        for opt in ax.options {
            let is_current = opt.value == cur_val;
            let mut next_levels = cur_levels.clone();
            next_levels.insert(ax.name.to_owned(), opt.value.to_owned());
            if let Some(reason) = forbidden_reason_for(mode_def, &next_levels) {
                options.push(json!({
                    "value": opt.value,
                    "label": opt.label,
                    "hint": opt.hint,
                    "isCurrent": is_current,
                    "coherent": false,
                    "forbiddenReason": reason,
                    "activeInSweep": false,
                }));
                continue;
            }
            let Some(next_cell) = encode_mode_levels(space, mode_def.mode_id, &next_levels) else {
                continue;
            };
            let Ok(ev) = evaluate_cell(session, space, mask, next_cell) else {
                continue;
            };
            let delta_score = cur_eval.map(|c| ev.solo_score - c.solo_score);
            let delta_bgg = cur_eval.map(|c| ev.solo_bgg - c.solo_bgg);
            let delta_wr = match (ev.win_rate, cur_eval.and_then(|c| c.win_rate)) {
                (Some(nw), Some(cw)) => Some(nw - cw),
                _ => None,
            };
            options.push(json!({
                "value": opt.value,
                "label": opt.label,
                "hint": opt.hint,
                "isCurrent": is_current,
                "coherent": true,
                "cellKey": ev.cell_key,
                "source": ev.source,
                "fidelity": ev.fidelity,
                "configId": ev.config_id,
                "activeInSweep": ev.active_in_sweep,
                "soloScore": ev.solo_score,
                "soloScoreSd": ev.solo_score_sd,
                "soloBgg": ev.solo_bgg,
                "soloBggSd": ev.solo_bgg_sd,
                "deltaSoloScore": delta_score,
                "deltaSoloBgg": delta_bgg,
                "winRate": ev.win_rate,
                "deltaWinRate": delta_wr,
            }));
        }
        axes_out.push(json!({
            "name": ax.name,
            "label": ax.label,
            "group": ax.group,
            "description": ax.description,
            "currentValue": cur_val,
            "options": options,
        }));
    }
    axes_out
}

/// Evaluates `POST /api/solo/tuner` with measured or live surrogate predictions and 1-knob dials.
pub async fn evaluate_solo_tuner_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    req: &SoloTunerRequest,
) -> LabdResult<Value> {
    let space_meta = serialize_wave6_space_meta()?;
    let found = resolve_solo_dbs_with_stamps(cfg);
    let chosen = req
        .dataset
        .as_deref()
        .and_then(|d| found.iter().find(|(k, _, _, _, _)| *k == d))
        .or_else(|| found.first());
    let Some(&(ds_key, _, _, ref db_path, _)) = chosen else {
        return Ok(json!({
            "supported": false,
            "coherent": true,
            "reason": "No Solo SQLite dataset found.",
            "spaceMeta": space_meta,
        }));
    };

    let session = load_surrogate_session(cache, ds_key, db_path).await?;
    if session.surrogate.is_none() {
        return Ok(json!({
            "supported": false,
            "coherent": true,
            "dataset": ds_key,
            "reason": "This dataset has no configs mapped onto the Wave-6 4-mode parameter space.",
            "spaceMeta": space_meta,
        }));
    }

    if let Some(cid) = req.config_id.as_deref()
        && req.cell_key.is_none()
        && req.axes.as_ref().is_none_or(BTreeMap::is_empty)
        && !session.cell_by_config_id.contains_key(cid)
    {
        return Ok(json!({
            "supported": false,
            "coherent": true,
            "dataset": ds_key,
            "modeId": req.mode_id,
            "reason": "This config is a control or outside the Wave-6 4-mode parameter space.",
            "spaceMeta": space_meta,
        }));
    }

    let space = try_canonical_wave6_multi_mode_space()?;
    let mask = load_active_sweep_mask_cached(cfg, cache, space).await;
    let target_cell = match resolve_target_cell(&session, space, req) {
        ResolvedTarget::Cell(c) => c,
        ResolvedTarget::Forbidden(f) => {
            let axes =
                build_axes_response(&session, space, mask.as_ref(), f.mode_def, &f.levels, None);
            return Ok(json!({
                "supported": true,
                "coherent": false,
                "dataset": ds_key,
                "modeId": f.mode_def.mode_id,
                "modeLabel": f.mode_def.label,
                "forbiddenReason": f.reason,
                "axes": axes,
                "jumpTargets": session.best_by_mode.get(f.mode_def.mode_id).cloned().unwrap_or_default(),
                "globalJumpTargets": session.global_bests,
                "spaceMeta": space_meta,
            }));
        }
        ResolvedTarget::None => {
            return Ok(json!({
                "supported": false,
                "coherent": false,
                "dataset": ds_key,
                "reason": "No coherent cell could be resolved.",
                "spaceMeta": space_meta,
            }));
        }
    };

    let mode_id = space
        .mode_id(target_cell.mode_idx)
        .ok_or_else(|| LabdError::Internal(anyhow::anyhow!("invalid mode_idx")))?;
    let mode_def = solo_wave6_mode_def(mode_id)
        .ok_or_else(|| LabdError::Internal(anyhow::anyhow!("unknown Wave-6 mode `{mode_id}`")))?;
    let cur_levels = space
        .cell_axis_levels(target_cell)
        .map_err(|e| LabdError::Internal(anyhow::anyhow!("cell_axis_levels: {e}")))?;
    let selected = evaluate_cell(&session, space, mask.as_ref(), target_cell)?;

    let baseline_cell = req
        .baseline_cell_key
        .as_deref()
        .and_then(|ck| space.cell_from_key(ck))
        .or_else(|| {
            req.baseline_config_id
                .as_deref()
                .and_then(|cid| session.cell_by_config_id.get(cid).copied())
        });
    let baseline =
        baseline_cell.and_then(|bc| evaluate_cell(&session, space, mask.as_ref(), bc).ok());
    let deltas = baseline.as_ref().map(|b| {
        json!({
            "soloScore": selected.solo_score - b.solo_score,
            "soloBgg": selected.solo_bgg - b.solo_bgg,
            "sharedBoxUplift": selected.shared_box_uplift - b.shared_box_uplift,
            "combinedBoxBgg": selected.combined_box_bgg - b.combined_box_bgg,
            "winRate": match (selected.win_rate, b.win_rate) {
                (Some(sw), Some(bw)) => Some(sw - bw),
                _ => None,
            },
        })
    });

    let axes = build_axes_response(
        &session,
        space,
        mask.as_ref(),
        mode_def,
        &cur_levels,
        Some(&selected),
    );
    let jump_targets = session
        .best_by_mode
        .get(mode_id)
        .cloned()
        .unwrap_or_default();

    Ok(json!({
        "supported": true,
        "coherent": true,
        "dataset": ds_key,
        "modeId": mode_id,
        "modeLabel": mode_def.label,
        "baseMpBgg": session.base_mp_bgg,
        "baseMpBggSource": session.base_mp_bgg_source,
        "soloVoterShare": session.solo_voter_share,
        "measuredCellCount": session.measured_by_cell.len(),
        "selected": eval_to_json(&selected),
        "baseline": baseline.as_ref().map(eval_to_json),
        "deltas": deltas,
        "axes": axes,
        "jumpTargets": jump_targets,
        "globalJumpTargets": session.global_bests,
        "spaceMeta": space_meta,
    }))
}
