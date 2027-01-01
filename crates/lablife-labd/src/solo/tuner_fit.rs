//! Cached Wave-6 `MultiModeFactorSpace` construction, paired `(Screen, High)` SQLite
//! observation reconstruction, and hierarchical multi-fidelity surrogate fitting for
//! `POST /api/solo/tuner`.

use super::audience::{
    DEFAULT_BASE_MP_BGG, DEFAULT_SOLO_VOTER_SHARE, extra_rules_count_from_config_json,
};
use super::option_perf::compute_solo_option_performance;
use super::screen_score::compute_screen_score_from_rows;
use crate::cache::{LabdCache, SqliteWalStamp, stat_sqlite_wal};
use crate::error::{LabdError, LabdResult};
use crate::option_perf::OptionFamilyPerfWire;
use lablife_audience::solo::{SoloEvalProfileInput, try_evaluate_solo_eval_profile};
use lablife_audience::solo_space::{canonical_solo_wave6_space, solo_config_json_to_wave6_parts};
use lablife_lab::surrogate::{
    EvalFidelity, FactorAxisSpec, ModeSliceSpec, MultiModeCellId, MultiModeFactorSpace,
    MultiModeObservation, MultiModeSpaceSpec, MultiModeSurrogate, MultiModeSurrogateConfig,
    SoloFactorSpaceSpec, fit_multi_mode_surrogate,
};
use lablife_store::solo::{SoloDatasetConfigRow, SoloDatasetEvalRow, SoloSqliteReader};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

pub const SCREEN_AUDIENCE_SF_PLACEHOLDER: f64 = 75.0;
pub const SCREEN_AUDIENCE_MN_PLACEHOLDER: f64 = 65.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoloSurrogateCacheKey {
    pub db_path: PathBuf,
    pub wal_stamp: SqliteWalStamp,
    pub mp_base_bgg_bits: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasuredSoloPillars {
    pub sk: f64,
    pub dr: f64,
    pub tn: f64,
    pub ae: f64,
    pub sf: f64,
    pub mn: f64,
}

#[derive(Debug, Clone)]
pub struct MeasuredSoloCell {
    pub config_id: String,
    pub label: String,
    pub fidelity: &'static str,
    pub solo_score: f64,
    pub score_se: f64,
    pub solo_bgg: f64,
    pub bgg_se: f64,
    pub combined_box_bgg: f64,
    pub shared_box_uplift: f64,
    pub win_rate: Option<f64>,
    pub avg_turns: Option<f64>,
    pub games_tested: u32,
    pub pass_phase0: bool,
    pub pillars: MeasuredSoloPillars,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloJumpTargetDto {
    pub mode_id: String,
    pub cell_key: String,
    pub config_id: String,
    pub label: String,
    pub solo_score: f64,
    pub solo_bgg: f64,
    pub fidelity: &'static str,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloJumpTargets {
    #[serde(rename = "bestScore")]
    pub score: Option<SoloJumpTargetDto>,
    #[serde(rename = "bestAppeal")]
    pub appeal: Option<SoloJumpTargetDto>,
    #[serde(rename = "bestTradeoff")]
    pub tradeoff: Option<SoloJumpTargetDto>,
}

/// Fitted Wave-6 surrogate and measured cell lookup cached per Solo SQLite WAL state.
pub struct SoloSurrogateSession {
    pub dataset_key: String,
    pub base_mp_bgg: f64,
    pub base_mp_bgg_source: &'static str,
    pub solo_voter_share: f64,
    pub surrogate: Option<MultiModeSurrogate>,
    pub measured_by_cell: HashMap<MultiModeCellId, MeasuredSoloCell>,
    pub cell_by_config_id: HashMap<String, MultiModeCellId>,
    pub best_by_mode: HashMap<String, SoloJumpTargets>,
    pub global_bests: SoloJumpTargets,
    pub option_performance: BTreeMap<String, BTreeMap<String, OptionFamilyPerfWire>>,
}

/// Builds and caches the canonical Wave-6.5 `MultiModeFactorSpace` (`42,480` coherent cells).
pub fn try_canonical_wave6_multi_mode_space() -> LabdResult<&'static MultiModeFactorSpace> {
    static SPACE: OnceLock<Result<MultiModeFactorSpace, String>> = OnceLock::new();
    let res = SPACE.get_or_init(|| {
        let def = canonical_solo_wave6_space();
        let modes = def
            .modes
            .iter()
            .map(|m| ModeSliceSpec {
                mode_id: m.mode_id.to_owned(),
                space: SoloFactorSpaceSpec {
                    axes: m
                        .axes
                        .iter()
                        .map(|ax| FactorAxisSpec {
                            name: ax.name.to_owned(),
                            levels: ax.options.iter().map(|o| o.value.to_owned()).collect(),
                        })
                        .collect(),
                    forbidden_pairs: m
                        .forbidden_pairs
                        .iter()
                        .map(|&(a, la, b, lb)| {
                            (a.to_owned(), la.to_owned(), b.to_owned(), lb.to_owned())
                        })
                        .collect(),
                    interactions: m
                        .interactions
                        .iter()
                        .map(|&(a, la, b, lb)| {
                            (a.to_owned(), la.to_owned(), b.to_owned(), lb.to_owned())
                        })
                        .collect(),
                },
            })
            .collect();
        let spec = MultiModeSpaceSpec {
            modes,
            shared_axes: def.shared_axes.iter().map(|&s| s.to_owned()).collect(),
        };
        MultiModeFactorSpace::try_new(&spec).map_err(|e| e.to_string())
    });
    res.as_ref()
        .map_err(|msg| LabdError::Internal(anyhow::anyhow!("invalid Wave-6 space: {msg}")))
}

pub(super) fn encode_mode_levels(
    space: &MultiModeFactorSpace,
    mode_id: &str,
    levels: &BTreeMap<String, String>,
) -> Option<MultiModeCellId> {
    let mode_idx = space.mode_index(mode_id)?;
    let adapter = space.mode_adapter(mode_idx)?;
    let sp = adapter.space();
    let vals: Vec<&str> = sp
        .axes()
        .iter()
        .map(|ax| levels.get(&ax.name).map(String::as_str))
        .collect::<Option<Vec<_>>>()?;
    let coords = sp.encode_values(&vals)?;
    if !sp.is_coherent(&coords) {
        return None;
    }
    let local_cell_idx = sp.encode_coords(&coords).ok()?;
    Some(MultiModeCellId {
        mode_idx,
        local_cell_idx,
    })
}

fn binomial_var(p: f64, n: u32) -> f64 {
    let pc = p.clamp(0.0, 1.0);
    (pc * (1.0 - pc) + 0.01) / n.max(1) as f64
}

#[must_use]
pub fn estimate_obs_se(
    is_high: bool,
    clb_wr: f64,
    clb_games: u32,
    pri_wr: f64,
    pri_games: u32,
    orc: Option<(f64, u32)>,
) -> (f64, f64) {
    let clb_var = binomial_var(clb_wr, clb_games);
    if is_high {
        let pri_var = binomial_var(pri_wr, pri_games);
        let orc_var = orc.map_or(pri_var, |(owr, og)| binomial_var(owr, og.max(1)));
        let comb_se = (0.35 * clb_var + 0.45 * pri_var + 0.20 * orc_var).sqrt();
        (
            (50.0 * comb_se + 0.4).clamp(0.8, 12.0),
            (0.60 * comb_se + 0.015).clamp(0.02, 0.30),
        )
    } else {
        let clb_se = clb_var.sqrt();
        (
            (55.0 * clb_se + 0.6).clamp(1.5, 18.0),
            (0.75 * clb_se + 0.025).clamp(0.03, 0.45),
        )
    }
}

fn tradeoff_utility(score: f64, bgg: f64) -> f64 {
    0.5 * (score / 100.0) + 0.5 * ((bgg - 5.0) / 3.5)
}

fn update_jump_targets(targets: &mut SoloJumpTargets, cand: &SoloJumpTargetDto) {
    let is_high = cand.fidelity == "high";
    let better_score = targets.score.as_ref().is_none_or(|cur| {
        cand.solo_score > cur.solo_score + 1e-9
            || ((cand.solo_score - cur.solo_score).abs() <= 1e-9
                && is_high
                && cur.fidelity != "high")
    });
    if better_score {
        targets.score = Some(cand.clone());
    }
    let better_appeal = targets.appeal.as_ref().is_none_or(|cur| {
        cand.solo_bgg > cur.solo_bgg + 1e-9
            || ((cand.solo_bgg - cur.solo_bgg).abs() <= 1e-9 && is_high && cur.fidelity != "high")
    });
    if better_appeal {
        targets.appeal = Some(cand.clone());
    }
    let cand_u = tradeoff_utility(cand.solo_score, cand.solo_bgg);
    let better_tradeoff = targets.tradeoff.as_ref().is_none_or(|cur| {
        let cur_u = tradeoff_utility(cur.solo_score, cur.solo_bgg);
        cand_u > cur_u + 1e-9
            || ((cand_u - cur_u).abs() <= 1e-9 && is_high && cur.fidelity != "high")
    });
    if better_tradeoff {
        targets.tradeoff = Some(cand.clone());
    }
}

fn is_finite_pillars(sk: f64, dr: f64, tn: f64, ae: f64, sf: f64, mn: f64) -> bool {
    sk.is_finite()
        && dr.is_finite()
        && tn.is_finite()
        && ae.is_finite()
        && sf.is_finite()
        && mn.is_finite()
}

/// Reconstructs true paired `(Screen, High)` observations matching `lablife-solo-train`'s
/// `bayes/snapshot.rs` so the hierarchical `Screen -> High` discrepancy model calibrates
/// systematic inversions and uncertainty across modes.
fn fit_session_from_rows(
    space: &MultiModeFactorSpace,
    dataset_key: String,
    configs: &[SoloDatasetConfigRow],
    evals: &[SoloDatasetEvalRow],
    base_mp_bgg: f64,
    base_mp_bgg_source: &'static str,
) -> SoloSurrogateSession {
    let solo_voter_share = DEFAULT_SOLO_VOTER_SHARE;
    let safe_base_mp = if base_mp_bgg.is_finite() {
        base_mp_bgg
    } else {
        DEFAULT_BASE_MP_BGG
    };

    let mut evals_by_cfg: HashMap<&str, HashMap<&str, &SoloDatasetEvalRow>> = HashMap::new();
    for ev in evals {
        evals_by_cfg
            .entry(ev.config_id.as_str())
            .or_default()
            .insert(ev.agent_tier.as_str(), ev);
    }

    let mut observations = Vec::new();
    let mut measured_by_cell: HashMap<MultiModeCellId, MeasuredSoloCell> = HashMap::new();
    let mut cell_by_config_id: HashMap<String, MultiModeCellId> = HashMap::new();
    let mut best_by_mode: HashMap<String, SoloJumpTargets> = HashMap::new();
    let mut global_bests = SoloJumpTargets::default();

    for row in configs {
        if row.is_control || !row.total.is_finite() {
            continue;
        }
        let Some((mode_id, levels)) = solo_config_json_to_wave6_parts(&row.config_json) else {
            continue;
        };
        let Some(cell) = encode_mode_levels(space, mode_id, &levels) else {
            continue;
        };
        let Some(tier_map) = evals_by_cfg.get(row.config_id.as_str()) else {
            continue;
        };

        let high_ev = tier_map
            .get("az")
            .or_else(|| tier_map.get("exp128"))
            .copied();
        let orc_ev = tier_map
            .get("az_orc")
            .or_else(|| tier_map.get("orc128"))
            .copied();
        let extra_rules_count =
            extra_rules_count_from_config_json(mode_id, &row.config_json).unwrap_or(0);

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
            let sc = compute_screen_score_from_rows(rnd_r, grd_r, clb_r);
            let clb_wr = clb_r.win_rate.clamp(0.0, 1.0);
            let clb_games = clb_r.num_games.max(1) as u32;
            let input = SoloEvalProfileInput {
                archetype: mode_id.to_owned(),
                label: row.label.clone(),
                sk: sc.sk,
                dr: sc.dr,
                tn: sc.tn,
                ae: sc.ae,
                sf: SCREEN_AUDIENCE_SF_PLACEHOLDER,
                mn: SCREEN_AUDIENCE_MN_PLACEHOLDER,
                win_rate: clb_wr,
                avg_turns: clb_r.avg_turns.clamp(6.0, 50.0),
                pure_rotary_rate: clb_r.pure_rotary_rate.clamp(0.0, 1.0),
                stall_rotary_rate: clb_r.stall_rotary_rate.unwrap_or(0.0).clamp(0.0, 1.0),
                extra_rules_count,
            };
            if sc.total.is_finite()
                && let Ok(bundle) =
                    try_evaluate_solo_eval_profile(&input, safe_base_mp, solo_voter_share)
                && bundle.audience.solo_bgg.is_finite()
                && bundle.uplift.combined_box_bgg.is_finite()
                && bundle.uplift.solo_uplift_delta.is_finite()
            {
                let (score_se, appeal_se) =
                    estimate_obs_se(false, clb_wr, clb_games, clb_wr, clb_games, None);
                observations.push(MultiModeObservation {
                    cell,
                    fidelity: EvalFidelity::Screen,
                    score: sc.total,
                    score_se,
                    appeal: bundle.audience.solo_bgg,
                    appeal_se,
                });
                if high_ev.is_none() {
                    cell_by_config_id.insert(row.config_id.clone(), cell);
                    measured_by_cell.entry(cell).or_insert(MeasuredSoloCell {
                        config_id: row.config_id.clone(),
                        label: row.label.clone(),
                        fidelity: "screen",
                        solo_score: sc.total,
                        score_se,
                        solo_bgg: bundle.audience.solo_bgg,
                        bgg_se: appeal_se,
                        combined_box_bgg: bundle.uplift.combined_box_bgg,
                        shared_box_uplift: bundle.uplift.solo_uplift_delta,
                        win_rate: clb_r.win_rate.is_finite().then_some(clb_r.win_rate),
                        avg_turns: clb_r.avg_turns.is_finite().then_some(clb_r.avg_turns),
                        games_tested: clb_games,
                        pass_phase0: row.pass_phase0,
                        pillars: MeasuredSoloPillars {
                            sk: sc.sk,
                            dr: sc.dr,
                            tn: sc.tn,
                            ae: sc.ae,
                            sf: 0.0,
                            mn: 0.0,
                        },
                    });
                }
            }
        }

        if let Some(hv) = high_ev
            && is_finite_pillars(row.sk, row.dr, row.tn, row.ae, row.sf, row.mn)
        {
            let clb_hi = tier_map.get("clb32").copied();
            let clb_wr = clb_hi.map_or(hv.win_rate, |c| c.win_rate).clamp(0.0, 1.0);
            let clb_games = clb_hi.map_or(hv.num_games, |c| c.num_games).max(1) as u32;
            let pri_games = hv.num_games.max(1) as u32;
            let orc_meta = orc_ev.map(|o| (o.win_rate, o.num_games.max(1) as u32));
            let input = SoloEvalProfileInput {
                archetype: mode_id.to_owned(),
                label: row.label.clone(),
                sk: row.sk,
                dr: row.dr,
                tn: row.tn,
                ae: row.ae,
                sf: row.sf,
                mn: row.mn,
                win_rate: clb_wr,
                avg_turns: hv.avg_turns.clamp(6.0, 50.0),
                pure_rotary_rate: hv.pure_rotary_rate.clamp(0.0, 1.0),
                stall_rotary_rate: hv.stall_rotary_rate.unwrap_or(0.0).clamp(0.0, 1.0),
                extra_rules_count,
            };
            if let Ok(bundle) =
                try_evaluate_solo_eval_profile(&input, safe_base_mp, solo_voter_share)
                && bundle.audience.solo_bgg.is_finite()
                && bundle.uplift.combined_box_bgg.is_finite()
                && bundle.uplift.solo_uplift_delta.is_finite()
            {
                let (score_se, appeal_se) =
                    estimate_obs_se(true, clb_wr, clb_games, hv.win_rate, pri_games, orc_meta);
                observations.push(MultiModeObservation {
                    cell,
                    fidelity: EvalFidelity::High,
                    score: row.total,
                    score_se,
                    appeal: bundle.audience.solo_bgg,
                    appeal_se,
                });
                cell_by_config_id.insert(row.config_id.clone(), cell);
                measured_by_cell.insert(
                    cell,
                    MeasuredSoloCell {
                        config_id: row.config_id.clone(),
                        label: row.label.clone(),
                        fidelity: "high",
                        solo_score: row.total,
                        score_se,
                        solo_bgg: bundle.audience.solo_bgg,
                        bgg_se: appeal_se,
                        combined_box_bgg: bundle.uplift.combined_box_bgg,
                        shared_box_uplift: bundle.uplift.solo_uplift_delta,
                        win_rate: hv.win_rate.is_finite().then_some(hv.win_rate),
                        avg_turns: hv.avg_turns.is_finite().then_some(hv.avg_turns),
                        games_tested: pri_games,
                        pass_phase0: row.pass_phase0,
                        pillars: MeasuredSoloPillars {
                            sk: row.sk,
                            dr: row.dr,
                            tn: row.tn,
                            ae: row.ae,
                            sf: row.sf,
                            mn: row.mn,
                        },
                    },
                );
            }
        }
    }

    for (&cell, m) in &measured_by_cell {
        let Ok(cell_key) = space.key_for_cell(cell) else {
            continue;
        };
        let Some(mode_id) = space.mode_id(cell.mode_idx) else {
            continue;
        };
        let dto = SoloJumpTargetDto {
            mode_id: mode_id.to_owned(),
            cell_key,
            config_id: m.config_id.clone(),
            label: m.label.clone(),
            solo_score: m.solo_score,
            solo_bgg: m.solo_bgg,
            fidelity: m.fidelity,
        };
        update_jump_targets(best_by_mode.entry(mode_id.to_owned()).or_default(), &dto);
        update_jump_targets(&mut global_bests, &dto);
    }

    let surrogate = if observations.is_empty() {
        None
    } else {
        fit_multi_mode_surrogate(space, &observations, &MultiModeSurrogateConfig::default()).ok()
    };
    let option_performance = surrogate.as_ref().map_or_else(BTreeMap::new, |surr| {
        compute_solo_option_performance(space, surr, &measured_by_cell)
    });

    SoloSurrogateSession {
        dataset_key,
        base_mp_bgg: safe_base_mp,
        base_mp_bgg_source,
        solo_voter_share,
        surrogate,
        measured_by_cell,
        cell_by_config_id,
        best_by_mode,
        global_bests,
        option_performance,
    }
}

pub(super) async fn load_surrogate_session(
    cache: &LabdCache,
    ds_key: &str,
    db_path: &Path,
) -> LabdResult<Arc<SoloSurrogateSession>> {
    let mp_opt = cache.cached_mp_default_bgg();
    let (base_mp_bgg, base_mp_source) = match mp_opt {
        Some(v) if v.is_finite() => (v, "mp-snapshot"),
        _ => (DEFAULT_BASE_MP_BGG, "studio-baseline"),
    };
    let Some((wal_stamp, _)) = stat_sqlite_wal(db_path) else {
        return Ok(Arc::new(SoloSurrogateSession {
            dataset_key: ds_key.to_owned(),
            base_mp_bgg,
            base_mp_bgg_source: base_mp_source,
            solo_voter_share: DEFAULT_SOLO_VOTER_SHARE,
            surrogate: None,
            measured_by_cell: HashMap::new(),
            cell_by_config_id: HashMap::new(),
            best_by_mode: HashMap::new(),
            global_bests: SoloJumpTargets::default(),
            option_performance: BTreeMap::new(),
        }));
    };
    let key = SoloSurrogateCacheKey {
        db_path: db_path.to_path_buf(),
        wal_stamp,
        mp_base_bgg_bits: base_mp_bgg.to_bits(),
    };
    if let Some(hit) = cache.get_solo_surrogate(&key) {
        return Ok(hit);
    }
    let _rebuild_guard = cache.lock_solo_surrogate_rebuild().await;
    let Some((fresh_wal, _)) = stat_sqlite_wal(db_path) else {
        return Err(LabdError::NotFound(format!(
            "solo dataset database missing: {}",
            db_path.display()
        )));
    };
    let fresh_key = SoloSurrogateCacheKey {
        db_path: db_path.to_path_buf(),
        wal_stamp: fresh_wal,
        mp_base_bgg_bits: base_mp_bgg.to_bits(),
    };
    if let Some(hit) = cache.get_solo_surrogate(&fresh_key) {
        return Ok(hit);
    }
    let space = try_canonical_wave6_multi_mode_space()?;
    let Some((_, post_wal_stamp, _, (pre_wal, snap))) = cache
        .pools
        .open_consistent(db_path, 2, |cp| async move {
            let pre = stat_sqlite_wal(db_path).map(|(w, _)| w);
            let mut tx = cp.pool.begin().await?;
            let ds = SoloSqliteReader::read_dataset_snapshot(&mut tx).await?;
            tx.commit().await?;
            Ok((pre, ds))
        })
        .await?
    else {
        return Err(LabdError::NotFound(format!(
            "solo dataset database missing: {}",
            db_path.display()
        )));
    };
    let ds_owned = ds_key.to_owned();
    let session = tokio::task::spawn_blocking(move || {
        fit_session_from_rows(
            space,
            ds_owned,
            &snap.configs,
            &snap.evals,
            base_mp_bgg,
            base_mp_source,
        )
    })
    .await
    .map_err(|e| LabdError::Internal(anyhow::anyhow!("solo surrogate fit failed: {e}")))?;
    let arc = Arc::new(session);
    if pre_wal == Some(post_wal_stamp) {
        cache.set_solo_surrogate(
            SoloSurrogateCacheKey {
                db_path: db_path.to_path_buf(),
                wal_stamp: post_wal_stamp,
                mp_base_bgg_bits: base_mp_bgg.to_bits(),
            },
            Arc::clone(&arc),
        );
    }
    Ok(arc)
}
