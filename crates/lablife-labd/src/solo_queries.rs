//! Snapshot-transactional SQLite query loaders for Solo (1P) wave convergence and full dataset
//! snapshots, with fail-loud error propagation and `SqliteSchemaCaps` table/column gating.

use crate::cache::{LabdCache, stat_sqlite_wal};
use crate::error::LabdResult;
use crate::solo_overlay::extract_common_solo_chips;
use crate::solo_overlay_types::{SoloDatasetDbSnap, WaveArchRaw};
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Row, Sqlite};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

const TIER_ORDER: &[&str] = &[
    "rnd", "grd", "clb32", "exp128", "pol", "az", "orc128", "orc384", "az_orc",
];

fn parse_json_col(r: &sqlx::sqlite::SqliteRow, col: &str, fallback: Value) -> Value {
    r.try_get::<String, _>(col)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(fallback)
}

fn is_oracle_tier(tier: &str) -> bool {
    matches!(tier, "az_orc" | "orc128" | "orc384")
}

fn pick_primary_tier(tiers: &[(String, f64, Value)]) -> Option<&(String, f64, Value)> {
    let imperfect: Vec<&(String, f64, Value)> = tiers
        .iter()
        .filter(|(t, _, _)| !is_oracle_tier(t))
        .collect();
    for preferred in ["az", "pol", "exp128", "clb32"] {
        if let Some(hit) = imperfect.iter().find(|(t, _, _)| t == preferred) {
            return Some(*hit);
        }
    }
    imperfect.last().copied().or_else(|| tiers.last())
}

struct BestArchRow {
    config_id: String,
    label: String,
    total: f64,
    sk: f64,
    dr: f64,
    tn: f64,
    ae: f64,
    sf: f64,
    mn: f64,
}

pub(crate) async fn load_single_wave_convergence_raw(
    db_path: &Path,
    cache: &LabdCache,
) -> LabdResult<Arc<HashMap<String, WaveArchRaw>>> {
    let Some((wal_stamp, _)) = stat_sqlite_wal(db_path) else {
        return Ok(Arc::new(HashMap::new()));
    };
    if let Some(hit) = cache.get_solo_wave(db_path, wal_stamp) {
        return Ok(hit);
    }

    let Some((_, post_wal_stamp, _, (pre_wal_stamp, out))) = cache
        .pools
        .open_consistent(db_path, 2, |cp| async move {
            let pre_wal = stat_sqlite_wal(db_path).map(|(w, _)| w);
            let mut tx = cp.pool.begin().await?;

            let run_row = sqlx::query(
                "SELECT run_id, games_per_tier FROM solo_runs ORDER BY started_at DESC LIMIT 1",
            )
            .fetch_optional(&mut *tx)
            .await?;

            let (run_id, games_per_tier) = match run_row {
                Some(r) => (
                    r.try_get::<String, _>("run_id").ok(),
                    r.try_get::<i64, _>("games_per_tier").unwrap_or(0),
                ),
                None => (None, 0),
            };

            let score_rows = if let Some(ref rid) = run_id {
                sqlx::query(
                    "SELECT c.config_id, c.archetype, c.label, c.is_control, \
                     s.total, s.sk, s.dr, s.tn, s.ae, s.sf, s.mn \
                     FROM solo_configs c JOIN solo_scores s ON s.config_id = c.config_id \
                     WHERE s.run_id = ? ORDER BY s.total DESC, c.config_id ASC",
                )
                .bind(rid)
                .fetch_all(&mut *tx)
                .await?
            } else {
                sqlx::query(
                    "SELECT c.config_id, c.archetype, c.label, c.is_control, \
                     s.total, s.sk, s.dr, s.tn, s.ae, s.sf, s.mn \
                     FROM solo_configs c JOIN solo_scores s ON s.config_id = c.config_id \
                     ORDER BY s.total DESC, c.config_id ASC",
                )
                .fetch_all(&mut *tx)
                .await?
            };

            let mut counts: HashMap<String, usize> = HashMap::new();
            let mut best_by_arch: HashMap<String, BestArchRow> = HashMap::new();
            for r in &score_rows {
                let Ok(arch) = r.try_get::<String, _>("archetype") else {
                    continue;
                };
                *counts.entry(arch.clone()).or_insert(0) += 1;
                if r.try_get::<i64, _>("is_control").unwrap_or(0) != 0 {
                    continue;
                }
                let Ok(total) = r.try_get::<f64, _>("total") else {
                    continue;
                };
                let replace = best_by_arch
                    .get(&arch)
                    .is_none_or(|prev| total > prev.total);
                if replace {
                    best_by_arch.insert(
                        arch,
                        BestArchRow {
                            config_id: r.try_get("config_id")?,
                            label: r.try_get("label")?,
                            total,
                            sk: r.try_get("sk")?,
                            dr: r.try_get("dr")?,
                            tn: r.try_get("tn")?,
                            ae: r.try_get("ae")?,
                            sf: r.try_get("sf")?,
                            mn: r.try_get("mn")?,
                        },
                    );
                }
            }

            // Batched single query replacing the N+1 per-archetype `solo_evaluations` queries.
            let best_ids: Vec<&str> = best_by_arch
                .values()
                .map(|b| b.config_id.as_str())
                .collect();
            let mut evals_by_cfg: HashMap<String, Vec<(String, f64, Value)>> = HashMap::new();
            if !best_ids.is_empty() {
                let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
                    "SELECT config_id, agent_tier, win_rate, mode_metrics_json \
                     FROM solo_evaluations WHERE ",
                );
                if let Some(ref rid) = run_id {
                    qb.push("run_id = ").push_bind(rid).push(" AND ");
                }
                qb.push("config_id IN (");
                {
                    let mut sep = qb.separated(", ");
                    for cid in &best_ids {
                        sep.push_bind(*cid);
                    }
                }
                qb.push(")");
                let eval_rows = qb.build().fetch_all(&mut *tx).await?;
                for er in &eval_rows {
                    let Ok(cid) = er.try_get::<String, _>("config_id") else {
                        continue;
                    };
                    let Ok(tier) = er.try_get::<String, _>("agent_tier") else {
                        continue;
                    };
                    let Ok(win_rate) = er.try_get::<f64, _>("win_rate") else {
                        continue;
                    };
                    let mm = parse_json_col(er, "mode_metrics_json", json!({}));
                    evals_by_cfg
                        .entry(cid)
                        .or_default()
                        .push((tier, win_rate, mm));
                }
            }

            tx.commit().await?;

            let mut out = HashMap::with_capacity(best_by_arch.len());
            for (arch, best) in best_by_arch {
                let mut tiers = evals_by_cfg.remove(&best.config_id).unwrap_or_default();
                let has_neural = tiers.iter().any(|(t, _, _)| t == "az" || t == "pol");
                tiers.sort_by_key(|(t, _, _)| {
                    TIER_ORDER
                        .iter()
                        .position(|&x| x == t)
                        .unwrap_or(TIER_ORDER.len())
                });
                let primary = pick_primary_tier(&tiers);
                out.insert(
                    arch.clone(),
                    WaveArchRaw {
                        eval_family: if has_neural { "neural" } else { "cpu" },
                        games_per_tier,
                        config_count: counts.get(&arch).copied().unwrap_or(0),
                        best_config_label: best.label,
                        best_total: best.total,
                        sk: best.sk,
                        dr: best.dr,
                        tn: best.tn,
                        ae: best.ae,
                        sf: best.sf,
                        mn: best.mn,
                        primary_win_rate: primary.map(|(_, wr, _)| *wr),
                        victory_lap_frac: primary.and_then(|(_, _, mm)| {
                            mm.get("victory_lap_frac").and_then(Value::as_f64)
                        }),
                    },
                );
            }
            Ok((pre_wal, out))
        })
        .await?
    else {
        return Ok(Arc::new(HashMap::new()));
    };

    let arc = Arc::new(out);
    if pre_wal_stamp == Some(post_wal_stamp) {
        cache.set_solo_wave(db_path.to_path_buf(), post_wal_stamp, Arc::clone(&arc));
    }
    Ok(arc)
}

pub(crate) async fn load_solo_dataset_db_snap(
    db_path: &Path,
    cache: &LabdCache,
) -> LabdResult<Arc<SoloDatasetDbSnap>> {
    let empty = || {
        Arc::new(SoloDatasetDbSnap {
            updated_at: None,
            run: None,
            configs: Vec::new(),
            ablations: Vec::new(),
        })
    };
    let Some((wal_stamp, _)) = stat_sqlite_wal(db_path) else {
        return Ok(empty());
    };
    if let Some(hit) = cache.get_solo_dataset(db_path, wal_stamp) {
        return Ok(hit);
    }

    let Some((_, post_wal_stamp, mtime_iso, (pre_wal_stamp, run_json, configs, ablations))) = cache
        .pools
        .open_consistent(db_path, 2, |cp| async move {
            let pre_wal = stat_sqlite_wal(db_path).map(|(w, _)| w);
            let mut tx = cp.pool.begin().await?;

            let run_row = sqlx::query(
                "SELECT run_id, started_at, git_sha, host, games_per_tier, notes \
                 FROM solo_runs ORDER BY started_at DESC LIMIT 1",
            )
            .fetch_optional(&mut *tx)
            .await?;

            let (run_json, target_run_id) = if let Some(r) = run_row {
                let rid: String = r.try_get("run_id")?;
                let obj = json!({
                    "runId": rid,
                    "startedAt": r.try_get::<String, _>("started_at")?,
                    "gitSha": r.try_get::<String, _>("git_sha")?,
                    "host": r.try_get::<String, _>("host")?,
                    "gamesPerTier": r.try_get::<i64, _>("games_per_tier")?,
                    "notes": r.try_get::<String, _>("notes")?,
                });
                (Some(obj), Some(rid))
            } else {
                (None, None)
            };

            let rotary_sel = if cp.caps.has_pure_rotary_rate() {
                "pure_rotary_rate"
            } else {
                "0.0 AS pure_rotary_rate"
            };
            let stall_sel = if cp.caps.has_stall_rotary_rate() {
                "stall_rotary_rate"
            } else {
                "NULL AS stall_rotary_rate"
            };

            let mut eval_qb: QueryBuilder<Sqlite> = QueryBuilder::new(
                "SELECT config_id, agent_tier, num_games, win_rate, avg_turns, avg_progress_norm, \
                 zero_exit_rate, ",
            );
            eval_qb.push(rotary_sel);
            eval_qb.push(", ");
            eval_qb.push(stall_sel);
            eval_qb.push(
                ", unique_coord_ratio, \
                 charm_cmd_pick_rate, charm_cmd_offer_rate, sanctuary_use_rate, \
                 clutch_rate, walking_dead_frac, avg_q_gap, avg_max_no_progress, \
                 min_power_pick_rate, defeat_reasons_json, power_offered_json, power_picked_json, mode_metrics_json \
                 FROM solo_evaluations",
            );
            if let Some(ref rid) = target_run_id {
                eval_qb.push(" WHERE run_id = ").push_bind(rid);
            }
            let eval_rows = eval_qb.build().fetch_all(&mut *tx).await?;
            let mut evals_by_cfg: HashMap<String, Vec<Value>> = HashMap::new();
            for r in &eval_rows {
                let cid: String = r.try_get("config_id")?;
                evals_by_cfg.entry(cid).or_default().push(json!({
                    "agentTier": r.try_get::<String, _>("agent_tier")?,
                    "numGames": r.try_get::<i64, _>("num_games")?,
                    "winRate": r.try_get::<f64, _>("win_rate")?,
                    "avgTurns": r.try_get::<f64, _>("avg_turns")?,
                    "avgProgressNorm": r.try_get::<f64, _>("avg_progress_norm")?,
                    "zeroExitRate": r.try_get::<f64, _>("zero_exit_rate")?,
                    "pureRotaryRate": r.try_get::<f64, _>("pure_rotary_rate").unwrap_or(0.0),
                    "stallRotaryRate": r.try_get::<Option<f64>, _>("stall_rotary_rate").ok().flatten(),
                    "uniqueCoordRatio": r.try_get::<f64, _>("unique_coord_ratio")?,
                    "charmCmdPickRate": r.try_get::<f64, _>("charm_cmd_pick_rate")?,
                    "charmCmdOfferRate": r.try_get::<f64, _>("charm_cmd_offer_rate")?,
                    "sanctuaryUseRate": r.try_get::<f64, _>("sanctuary_use_rate")?,
                    "clutchRate": r.try_get::<f64, _>("clutch_rate")?,
                    "walkingDeadFrac": r.try_get::<f64, _>("walking_dead_frac")?,
                    "avgQGap": r.try_get::<f64, _>("avg_q_gap")?,
                    "avgMaxNoProgress": r.try_get::<f64, _>("avg_max_no_progress")?,
                    "minPowerPickRate": r.try_get::<f64, _>("min_power_pick_rate")?,
                    "defeatReasons": parse_json_col(r, "defeat_reasons_json", json!({})),
                    "powerOffered": parse_json_col(r, "power_offered_json", json!([])),
                    "powerPicked": parse_json_col(r, "power_picked_json", json!([])),
                    "modeMetrics": parse_json_col(r, "mode_metrics_json", json!({})),
                }));
            }

            let score_rows = if let Some(ref rid) = target_run_id {
                sqlx::query(
                    "SELECT c.config_id, c.archetype, c.label, c.is_control, c.config_json, \
                     s.total, s.sk, s.dr, s.tn, s.ae, s.sf, s.mn, s.pass_phase0, s.notes \
                     FROM solo_configs c JOIN solo_scores s ON s.config_id = c.config_id \
                     WHERE s.run_id = ? ORDER BY s.total DESC, c.config_id ASC",
                )
                .bind(rid)
                .fetch_all(&mut *tx)
                .await?
            } else {
                sqlx::query(
                    "SELECT c.config_id, c.archetype, c.label, c.is_control, c.config_json, \
                     s.total, s.sk, s.dr, s.tn, s.ae, s.sf, s.mn, s.pass_phase0, s.notes \
                     FROM solo_configs c JOIN solo_scores s ON s.config_id = c.config_id \
                     ORDER BY s.total DESC, c.config_id ASC",
                )
                .fetch_all(&mut *tx)
                .await?
            };
            let mut configs = Vec::with_capacity(score_rows.len());
            for r in &score_rows {
                let cid: String = r.try_get("config_id")?;
                let cfg_json: String = r.try_get("config_json").unwrap_or_default();
                let common_axes = extract_common_solo_chips(&cfg_json);
                let mut tiers = evals_by_cfg.remove(&cid).unwrap_or_default();
                tiers.sort_by_key(|t| {
                    let k = t.get("agentTier").and_then(Value::as_str).unwrap_or("");
                    TIER_ORDER
                        .iter()
                        .position(|&x| x == k)
                        .unwrap_or(TIER_ORDER.len())
                });
                configs.push(json!({
                    "configId": cid,
                    "archetype": r.try_get::<String, _>("archetype")?,
                    "label": r.try_get::<String, _>("label")?,
                    "isControl": r.try_get::<i64, _>("is_control")? != 0,
                    "commonAxes": common_axes,
                    "score": {
                        "total": r.try_get::<f64, _>("total")?,
                        "sk": r.try_get::<f64, _>("sk")?,
                        "dr": r.try_get::<f64, _>("dr")?,
                        "tn": r.try_get::<f64, _>("tn")?,
                        "ae": r.try_get::<f64, _>("ae")?,
                        "sf": r.try_get::<f64, _>("sf")?,
                        "mn": r.try_get::<f64, _>("mn")?,
                        "passPhase0": r.try_get::<i64, _>("pass_phase0")? != 0,
                        "notes": r.try_get::<String, _>("notes")?,
                    },
                    "tiers": tiers,
                }));
            }

            let ablations = if cp.caps.has_solo_ablations() {
                let ab_rows = if let Some(ref rid) = target_run_id {
                    sqlx::query(
                        "SELECT base_config_id, ablation_config_id, ablation_kind, win_rate_delta, \
                         progress_delta, policy_jsd, num_seeds FROM solo_ablations \
                         WHERE run_id = ? ORDER BY policy_jsd DESC",
                    )
                    .bind(rid)
                    .fetch_all(&mut *tx)
                    .await?
                } else {
                    sqlx::query(
                        "SELECT base_config_id, ablation_config_id, ablation_kind, win_rate_delta, \
                         progress_delta, policy_jsd, num_seeds FROM solo_ablations ORDER BY policy_jsd DESC",
                    )
                    .fetch_all(&mut *tx)
                    .await?
                };
                ab_rows
                    .iter()
                    .filter_map(|r| {
                        Some(json!({
                            "baseConfigId": r.try_get::<String, _>("base_config_id").ok()?,
                            "ablationConfigId": r.try_get::<String, _>("ablation_config_id").ok()?,
                            "ablationKind": r.try_get::<String, _>("ablation_kind").ok()?,
                            "winRateDelta": r.try_get::<f64, _>("win_rate_delta").ok()?,
                            "progressDelta": r.try_get::<f64, _>("progress_delta").ok()?,
                            "policyJsd": r.try_get::<f64, _>("policy_jsd").ok()?,
                            "numSeeds": r.try_get::<i64, _>("num_seeds").ok()?,
                        }))
                    })
                    .collect()
            } else {
                Vec::new()
            };

            tx.commit().await?;
            Ok((pre_wal, run_json, configs, ablations))
        })
        .await?
    else {
        return Ok(empty());
    };

    let snap = Arc::new(SoloDatasetDbSnap {
        updated_at: Some(mtime_iso),
        run: run_json,
        configs,
        ablations,
    });
    if pre_wal_stamp == Some(post_wal_stamp) {
        cache.set_solo_dataset(db_path.to_path_buf(), post_wal_stamp, Arc::clone(&snap));
    }
    Ok(snap)
}
