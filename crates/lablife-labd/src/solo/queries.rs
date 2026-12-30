//! Snapshot-transactional SQLite query loaders for Solo (1P) wave convergence and full dataset
//! snapshots, delegating all SQL to `lablife_store::solo::SoloSqliteReader`.

use super::overlay::extract_common_solo_chips;
use super::overlay_types::{SoloDatasetDbSnap, WaveArchRaw};
use crate::cache::{LabdCache, stat_sqlite_wal};
use crate::error::LabdResult;
use lablife_store::solo::SoloSqliteReader;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

const TIER_ORDER: &[&str] = &[
    "rnd", "grd", "clb32", "exp128", "pol", "az", "orc128", "orc384", "az_orc",
];

fn parse_json_str(raw: &str, fallback: Value) -> Value {
    serde_json::from_str(raw).unwrap_or(fallback)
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
            let snap = SoloSqliteReader::read_wave_snapshot(&mut tx).await?;
            tx.commit().await?;

            let mut evals_by_cfg = snap.evals_by_config;
            let mut out = HashMap::with_capacity(snap.best_by_arch.len());
            for (arch, best) in snap.best_by_arch {
                let mut tiers: Vec<(String, f64, Value)> = evals_by_cfg
                    .remove(&best.config_id)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|e| !e.agent_tier.starts_with("screen_"))
                    .map(|e| {
                        let mm = parse_json_str(&e.mode_metrics_json, json!({}));
                        (e.agent_tier, e.win_rate, mm)
                    })
                    .collect();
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
                        games_per_tier: snap.games_per_tier,
                        config_count: snap.counts_by_arch.get(&arch).copied().unwrap_or(0),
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
            config_jsons: HashMap::new(),
            ablations: Vec::new(),
        })
    };
    let Some((wal_stamp, _)) = stat_sqlite_wal(db_path) else {
        return Ok(empty());
    };
    if let Some(hit) = cache.get_solo_dataset(db_path, wal_stamp) {
        return Ok(hit);
    }

    let Some((
        _,
        post_wal_stamp,
        mtime_iso,
        (pre_wal_stamp, run_json, configs, config_jsons, ablations),
    )) = cache
        .pools
        .open_consistent(db_path, 2, |cp| async move {
            let pre_wal = stat_sqlite_wal(db_path).map(|(w, _)| w);
            let mut tx = cp.pool.begin().await?;
            let snap = SoloSqliteReader::read_dataset_snapshot(&mut tx).await?;
            tx.commit().await?;

            let run_json = snap.run.map(|r| {
                json!({
                    "runId": r.run_id,
                    "startedAt": r.started_at,
                    "gitSha": r.git_sha,
                    "host": r.host,
                    "gamesPerTier": r.games_per_tier,
                    "notes": r.notes,
                })
            });

            let mut evals_by_cfg: HashMap<String, Vec<Value>> = HashMap::new();
            for e in snap.evals {
                if e.agent_tier.starts_with("screen_") {
                    continue;
                }
                evals_by_cfg.entry(e.config_id).or_default().push(json!({
                    "agentTier": e.agent_tier,
                    "numGames": e.num_games,
                    "winRate": e.win_rate,
                    "avgTurns": e.avg_turns,
                    "avgProgressNorm": e.avg_progress_norm,
                    "zeroExitRate": e.zero_exit_rate,
                    "pureRotaryRate": e.pure_rotary_rate,
                    "stallRotaryRate": e.stall_rotary_rate,
                    "uniqueCoordRatio": e.unique_coord_ratio,
                    "charmCmdPickRate": e.charm_cmd_pick_rate,
                    "charmCmdOfferRate": e.charm_cmd_offer_rate,
                    "sanctuaryUseRate": e.sanctuary_use_rate,
                    "clutchRate": e.clutch_rate,
                    "walkingDeadFrac": e.walking_dead_frac,
                    "avgQGap": e.avg_q_gap,
                    "avgMaxNoProgress": e.avg_max_no_progress,
                    "minPowerPickRate": e.min_power_pick_rate,
                    "defeatReasons": parse_json_str(&e.defeat_reasons_json, json!({})),
                    "powerOffered": parse_json_str(&e.power_offered_json, json!([])),
                    "powerPicked": parse_json_str(&e.power_picked_json, json!([])),
                    "modeMetrics": parse_json_str(&e.mode_metrics_json, json!({})),
                }));
            }

            let mut configs = Vec::with_capacity(snap.configs.len());
            let mut config_jsons = HashMap::with_capacity(snap.configs.len());
            for c in snap.configs {
                let common_axes = extract_common_solo_chips(&c.config_json);
                if !c.config_json.is_empty() {
                    config_jsons.insert(c.config_id.clone(), c.config_json);
                }
                let mut tiers = evals_by_cfg.remove(&c.config_id).unwrap_or_default();
                tiers.sort_by_key(|t| {
                    let k = t.get("agentTier").and_then(Value::as_str).unwrap_or("");
                    TIER_ORDER
                        .iter()
                        .position(|&x| x == k)
                        .unwrap_or(TIER_ORDER.len())
                });
                configs.push(json!({
                    "configId": c.config_id,
                    "archetype": c.archetype,
                    "label": c.label,
                    "isControl": c.is_control,
                    "commonAxes": common_axes,
                    "score": {
                        "total": c.total,
                        "sk": c.sk,
                        "dr": c.dr,
                        "tn": c.tn,
                        "ae": c.ae,
                        "sf": c.sf,
                        "mn": c.mn,
                        "passPhase0": c.pass_phase0,
                        "notes": c.notes,
                    },
                    "tiers": tiers,
                }));
            }

            let ablations: Vec<Value> = snap
                .ablations
                .into_iter()
                .map(|a| {
                    json!({
                        "baseConfigId": a.base_config_id,
                        "ablationConfigId": a.ablation_config_id,
                        "ablationKind": a.ablation_kind,
                        "winRateDelta": a.win_rate_delta,
                        "progressDelta": a.progress_delta,
                        "policyJsd": a.policy_jsd,
                        "numSeeds": a.num_seeds,
                    })
                })
                .collect();

            Ok((pre_wal, run_json, configs, config_jsons, ablations))
        })
        .await?
    else {
        return Ok(empty());
    };

    let snap = Arc::new(SoloDatasetDbSnap {
        updated_at: Some(mtime_iso),
        run: run_json,
        configs,
        config_jsons,
        ablations,
    });
    if pre_wal_stamp == Some(post_wal_stamp) {
        cache.set_solo_dataset(db_path.to_path_buf(), post_wal_stamp, Arc::clone(&snap));
    }
    Ok(snap)
}
