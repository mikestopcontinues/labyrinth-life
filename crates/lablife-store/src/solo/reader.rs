use super::{
    SoloAblationRow, SoloDatasetConfigRow, SoloDatasetEvalRow, SoloDatasetSnapshot, SoloRunRow,
    SoloSummaryRow, SoloWaveArchRow, SoloWaveEvalRow, SoloWaveSnapshot,
};
use crate::error::StoreResult;
use crate::io::{RunMetadata, open_sqlite_read_only};
use crate::mp::IN_CLAUSE_CHUNK_SIZE;
use sqlx::{QueryBuilder, Row, Sqlite, SqliteConnection, SqlitePool};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Read-only WAL reader and snapshot-transactional (`&mut SqliteConnection`) query helpers for
/// Solo (1P) sweep SQLite databases (`solo-*.sqlite`).
pub struct SoloSqliteReader {
    pool: SqlitePool,
}

impl SoloSqliteReader {
    pub async fn open_read_only(db_path: &Path) -> StoreResult<Self> {
        let pool = open_sqlite_read_only(db_path, 2).await?;
        Ok(Self { pool })
    }

    #[must_use]
    pub const fn from_pool(pool: SqlitePool) -> Self {
        Self { pool }
    }

    #[must_use]
    pub const fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub async fn close(self) {
        self.pool.close().await;
    }

    /// Reads top `limit` solo score rows with optional `clb32` win rate.
    pub async fn read_summary_rows(
        conn: &mut SqliteConnection,
        limit: usize,
    ) -> StoreResult<Vec<SoloSummaryRow>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            "SELECT c.archetype, c.label, s.total, s.sk, s.dr, s.tn, s.ae,
                    (SELECT win_rate FROM solo_evaluations e
                     WHERE e.run_id = s.run_id AND e.config_id = s.config_id AND e.agent_tier = 'clb32'
                     LIMIT 1) AS clb32_win_rate
             FROM solo_scores s
             JOIN solo_configs c ON c.config_id = s.config_id
             ORDER BY s.total DESC
             LIMIT ?",
        )
        .bind(limit as i64)
        .fetch_all(conn)
        .await?;

        let mut out = Vec::with_capacity(rows.len());
        for r in rows {
            out.push(SoloSummaryRow {
                archetype: r.try_get("archetype")?,
                label: r.try_get("label")?,
                total: r.try_get("total")?,
                sk: r.try_get("sk")?,
                dr: r.try_get("dr")?,
                tn: r.try_get("tn")?,
                ae: r.try_get("ae")?,
                clb32_win_rate: r.try_get::<Option<f64>, _>("clb32_win_rate")?,
            });
        }
        Ok(out)
    }

    /// Reads recorded universal `RunMetadata` provenance entries from `runs` (if present).
    pub async fn read_runs(conn: &mut SqliteConnection) -> StoreResult<Vec<RunMetadata>> {
        crate::mp::SweepSqliteReader::read_runs(conn).await
    }

    /// Reads a snapshot-consistent wave convergence summary (best non-control config per
    /// archetype + batched chunked tier evaluations) inside the caller's open connection/tx.
    pub async fn read_wave_snapshot(conn: &mut SqliteConnection) -> StoreResult<SoloWaveSnapshot> {
        let run_row = sqlx::query(
            "SELECT run_id, games_per_tier FROM solo_runs ORDER BY started_at DESC LIMIT 1",
        )
        .fetch_optional(&mut *conn)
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
            .fetch_all(&mut *conn)
            .await?
        } else {
            sqlx::query(
                "SELECT c.config_id, c.archetype, c.label, c.is_control, \
                 s.total, s.sk, s.dr, s.tn, s.ae, s.sf, s.mn \
                 FROM solo_configs c JOIN solo_scores s ON s.config_id = c.config_id \
                 ORDER BY s.total DESC, c.config_id ASC",
            )
            .fetch_all(&mut *conn)
            .await?
        };

        let mut counts_by_arch: HashMap<String, usize> = HashMap::new();
        let mut best_by_arch: HashMap<String, SoloWaveArchRow> = HashMap::new();
        for r in &score_rows {
            let Ok(arch) = r.try_get::<String, _>("archetype") else {
                continue;
            };
            *counts_by_arch.entry(arch.clone()).or_insert(0) += 1;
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
                    SoloWaveArchRow {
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

        let best_ids: Vec<&str> = best_by_arch
            .values()
            .map(|b| b.config_id.as_str())
            .collect();
        let mut evals_by_config: HashMap<String, Vec<SoloWaveEvalRow>> = HashMap::new();
        for chunk in best_ids.chunks(IN_CLAUSE_CHUNK_SIZE) {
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
                for &cid in chunk {
                    sep.push_bind(cid);
                }
            }
            qb.push(")");
            for er in qb.build().fetch_all(&mut *conn).await? {
                let Ok(cid) = er.try_get::<String, _>("config_id") else {
                    continue;
                };
                let Ok(agent_tier) = er.try_get::<String, _>("agent_tier") else {
                    continue;
                };
                let Ok(win_rate) = er.try_get::<f64, _>("win_rate") else {
                    continue;
                };
                let mode_metrics_json = er
                    .try_get::<String, _>("mode_metrics_json")
                    .unwrap_or_else(|_| "{}".to_owned());
                evals_by_config
                    .entry(cid)
                    .or_default()
                    .push(SoloWaveEvalRow {
                        agent_tier,
                        win_rate,
                        mode_metrics_json,
                    });
            }
        }

        Ok(SoloWaveSnapshot {
            games_per_tier,
            counts_by_arch,
            best_by_arch,
            evals_by_config,
        })
    }

    /// Reads a snapshot-consistent full solo dataset (`solo_runs`, `solo_evaluations`,
    /// `solo_configs JOIN solo_scores`, and optional `solo_ablations`) inside the caller's open
    /// connection/tx.
    ///
    /// Preserves read compatibility with historical Phase-0/1 solo SQLite DBs lacking
    /// `pure_rotary_rate`, `stall_rotary_rate`, or the `solo_ablations` table, while failing loud
    /// if `solo_evaluations` is missing or `solo_ablations` exists with a corrupt schema.
    pub async fn read_dataset_snapshot(
        conn: &mut SqliteConnection,
    ) -> StoreResult<SoloDatasetSnapshot> {
        let run_row = sqlx::query(
            "SELECT run_id, started_at, git_sha, host, games_per_tier, notes \
             FROM solo_runs ORDER BY started_at DESC LIMIT 1",
        )
        .fetch_optional(&mut *conn)
        .await?;

        let run = match run_row {
            Some(r) => Some(SoloRunRow {
                run_id: r.try_get("run_id")?,
                started_at: r.try_get("started_at")?,
                git_sha: r.try_get("git_sha")?,
                host: r.try_get("host")?,
                games_per_tier: r.try_get("games_per_tier")?,
                notes: r.try_get("notes")?,
            }),
            None => None,
        };
        let target_run_id = run.as_ref().map(|r| r.run_id.as_str());

        let eval_cols: HashSet<String> = sqlx::query("PRAGMA table_info(solo_evaluations)")
            .fetch_all(&mut *conn)
            .await?
            .into_iter()
            .filter_map(|r| r.try_get::<String, _>("name").ok())
            .collect();
        let rotary_sel = if eval_cols.contains("pure_rotary_rate") {
            "pure_rotary_rate"
        } else {
            "0.0 AS pure_rotary_rate"
        };
        let stall_sel = if eval_cols.contains("stall_rotary_rate") {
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
        if let Some(rid) = target_run_id {
            eval_qb.push(" WHERE run_id = ").push_bind(rid);
        }
        let eval_rows = eval_qb.build().fetch_all(&mut *conn).await?;
        let mut evals = Vec::with_capacity(eval_rows.len());
        for r in &eval_rows {
            evals.push(SoloDatasetEvalRow {
                config_id: r.try_get("config_id")?,
                agent_tier: r.try_get("agent_tier")?,
                num_games: r.try_get("num_games")?,
                win_rate: r.try_get("win_rate")?,
                avg_turns: r.try_get("avg_turns")?,
                avg_progress_norm: r.try_get("avg_progress_norm")?,
                zero_exit_rate: r.try_get("zero_exit_rate")?,
                pure_rotary_rate: r.try_get::<f64, _>("pure_rotary_rate").unwrap_or(0.0),
                stall_rotary_rate: r.try_get::<Option<f64>, _>("stall_rotary_rate")?,
                unique_coord_ratio: r.try_get("unique_coord_ratio")?,
                charm_cmd_pick_rate: r.try_get("charm_cmd_pick_rate")?,
                charm_cmd_offer_rate: r.try_get("charm_cmd_offer_rate")?,
                sanctuary_use_rate: r.try_get("sanctuary_use_rate")?,
                clutch_rate: r.try_get("clutch_rate")?,
                walking_dead_frac: r.try_get("walking_dead_frac")?,
                avg_q_gap: r.try_get("avg_q_gap")?,
                avg_max_no_progress: r.try_get("avg_max_no_progress")?,
                min_power_pick_rate: r.try_get("min_power_pick_rate")?,
                defeat_reasons_json: r
                    .try_get::<String, _>("defeat_reasons_json")
                    .unwrap_or_else(|_| "{}".to_owned()),
                power_offered_json: r
                    .try_get::<String, _>("power_offered_json")
                    .unwrap_or_else(|_| "[]".to_owned()),
                power_picked_json: r
                    .try_get::<String, _>("power_picked_json")
                    .unwrap_or_else(|_| "[]".to_owned()),
                mode_metrics_json: r
                    .try_get::<String, _>("mode_metrics_json")
                    .unwrap_or_else(|_| "{}".to_owned()),
            });
        }

        let score_rows = if let Some(rid) = target_run_id {
            sqlx::query(
                "SELECT c.config_id, c.archetype, c.label, c.is_control, c.config_json, \
                 s.total, s.sk, s.dr, s.tn, s.ae, s.sf, s.mn, s.pass_phase0, s.notes \
                 FROM solo_configs c JOIN solo_scores s ON s.config_id = c.config_id \
                 WHERE s.run_id = ? ORDER BY s.total DESC, c.config_id ASC",
            )
            .bind(rid)
            .fetch_all(&mut *conn)
            .await?
        } else {
            sqlx::query(
                "SELECT c.config_id, c.archetype, c.label, c.is_control, c.config_json, \
                 s.total, s.sk, s.dr, s.tn, s.ae, s.sf, s.mn, s.pass_phase0, s.notes \
                 FROM solo_configs c JOIN solo_scores s ON s.config_id = c.config_id \
                 ORDER BY s.total DESC, c.config_id ASC",
            )
            .fetch_all(&mut *conn)
            .await?
        };
        let mut configs = Vec::with_capacity(score_rows.len());
        for r in &score_rows {
            configs.push(SoloDatasetConfigRow {
                config_id: r.try_get("config_id")?,
                archetype: r.try_get("archetype")?,
                label: r.try_get("label")?,
                is_control: r.try_get::<i64, _>("is_control")? != 0,
                config_json: r.try_get("config_json").unwrap_or_default(),
                total: r.try_get("total")?,
                sk: r.try_get("sk")?,
                dr: r.try_get("dr")?,
                tn: r.try_get("tn")?,
                ae: r.try_get("ae")?,
                sf: r.try_get("sf")?,
                mn: r.try_get("mn")?,
                pass_phase0: r.try_get::<i64, _>("pass_phase0")? != 0,
                notes: r.try_get("notes")?,
            });
        }

        let has_ablations: Option<String> = sqlx::query(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'solo_ablations'",
        )
        .fetch_optional(&mut *conn)
        .await?
        .and_then(|r| r.try_get::<String, _>(0).ok());

        let ablations = if has_ablations.is_some() {
            let ab_rows = if let Some(rid) = target_run_id {
                sqlx::query(
                    "SELECT run_id, base_config_id, ablation_config_id, ablation_kind, \
                     win_rate_delta, progress_delta, policy_jsd, num_seeds FROM solo_ablations \
                     WHERE run_id = ? ORDER BY policy_jsd DESC",
                )
                .bind(rid)
                .fetch_all(&mut *conn)
                .await?
            } else {
                sqlx::query(
                    "SELECT run_id, base_config_id, ablation_config_id, ablation_kind, \
                     win_rate_delta, progress_delta, policy_jsd, num_seeds FROM solo_ablations \
                     ORDER BY policy_jsd DESC",
                )
                .fetch_all(&mut *conn)
                .await?
            };
            let mut out = Vec::with_capacity(ab_rows.len());
            for r in &ab_rows {
                out.push(SoloAblationRow {
                    run_id: r.try_get("run_id")?,
                    base_config_id: r.try_get("base_config_id")?,
                    ablation_config_id: r.try_get("ablation_config_id")?,
                    ablation_kind: r.try_get("ablation_kind")?,
                    win_rate_delta: r.try_get("win_rate_delta")?,
                    progress_delta: r.try_get("progress_delta")?,
                    policy_jsd: r.try_get("policy_jsd")?,
                    num_seeds: r.try_get("num_seeds")?,
                });
            }
            out
        } else {
            Vec::new()
        };

        Ok(SoloDatasetSnapshot {
            run,
            configs,
            evals,
            ablations,
        })
    }
}
