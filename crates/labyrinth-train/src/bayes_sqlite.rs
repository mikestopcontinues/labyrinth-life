//! `sqlx` SQLite WAL publisher for `v9-sweep.sqlite`, schema-identical to
//! `LLLab`'s `v9SqliteLoader.ts` (`meta`, `configs` with split summary/detail JSON,
//! and binary `Float32` BLOB `surrogate_models`).

use anyhow::{Context, Result};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{QueryBuilder, Row, Sqlite, SqlitePool};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct SqliteConfigRow {
    pub key: String,
    pub id: String,
    pub label: String,
    pub board: String,
    pub turn_order: String,
    pub hazards: String,
    pub void_rule: String,
    pub hazard_move: String,
    pub luck: String,
    pub sanctuary_slot: String,
    pub sanctuary_mode: String,
    pub know_how_override: String,
    pub command: String,
    pub deck_exhaustion: String,
    pub target_seg: String,
    pub source: &'static str,
    pub coherent: i32,
    pub ok_all: i32,
    pub joint_pareto_std: i32,
    pub avg_n: i32,
    pub eb246: f64,
    pub eb5: f64,
    pub raw_ai: f64,
    pub coalition: f64,
    pub joint_score: f64,
    pub joint_score_5p: f64,
    pub loss_pct: f64,
    pub ded: f64,
    pub teach_min: f64,
    pub acq_score: f64,
    pub tags_json: String,
    pub axes_json: String,
    pub ai_json: String,
    pub audience_summary_json: String,
    pub bayes_json: String,
    pub detail_json: String,
}

#[derive(Debug, Clone)]
pub struct SqliteSurrogateRow {
    pub players: i32,
    pub metric: String,
    pub dim: i32,
    pub n_obs: i32,
    pub tau2: f64,
    pub grand_mean: f64,
    pub beta_f32: Vec<u8>,
    pub cov_upper_f32: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct SqliteTargetCurveRow {
    pub config_key: String,
    pub players: i32,
    pub target: i32,
    pub n: i32,
    pub is_opt: i32,
    pub pm: f64,
    pub se: f64,
    pub ci90_lo: f64,
    pub ci90_hi: f64,
    pub turns: f64,
    pub p95: f64,
    pub sd_pct: f64,
    pub skill: f64,
    pub pacing: f64,
    pub arc: f64,
    pub fairness: f64,
    pub loss_pct: f64,
    pub p_ok: f64,
    pub bgg_delta: f64,
    pub joint_p: f64,
}

#[inline]
fn fnv_mix_bytes(mut h: u64, bytes: &[u8]) -> u64 {
    h = fnv_mix_u64(h, bytes.len() as u64);
    for &b in bytes {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[inline]
fn fnv_mix_u64(h: u64, v: u64) -> u64 {
    (h ^ v).wrapping_mul(0x0000_0100_0000_01b3)
}

fn hash_config_row(c: &SqliteConfigRow) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    h = fnv_mix_bytes(h, c.id.as_bytes());
    h = fnv_mix_bytes(h, c.label.as_bytes());
    h = fnv_mix_bytes(h, c.source.as_bytes());
    h = fnv_mix_u64(h, c.coherent as u64);
    h = fnv_mix_u64(h, c.ok_all as u64);
    h = fnv_mix_u64(h, c.joint_pareto_std as u64);
    h = fnv_mix_u64(h, c.avg_n as u64);
    h = fnv_mix_u64(h, c.eb246.to_bits());
    h = fnv_mix_u64(h, c.eb5.to_bits());
    h = fnv_mix_u64(h, c.raw_ai.to_bits());
    h = fnv_mix_u64(h, c.coalition.to_bits());
    h = fnv_mix_u64(h, c.joint_score.to_bits());
    h = fnv_mix_u64(h, c.joint_score_5p.to_bits());
    h = fnv_mix_u64(h, c.loss_pct.to_bits());
    h = fnv_mix_u64(h, c.ded.to_bits());
    h = fnv_mix_u64(h, c.teach_min.to_bits());
    h = fnv_mix_u64(h, c.acq_score.to_bits());
    h = fnv_mix_bytes(h, c.tags_json.as_bytes());
    h = fnv_mix_bytes(h, c.axes_json.as_bytes());
    h = fnv_mix_bytes(h, c.ai_json.as_bytes());
    h = fnv_mix_bytes(h, c.audience_summary_json.as_bytes());
    h = fnv_mix_bytes(h, c.bayes_json.as_bytes());
    h = fnv_mix_bytes(h, c.detail_json.as_bytes());
    h
}

fn hash_curve_row(h: u64, tc: &SqliteTargetCurveRow) -> u64 {
    let mut h = fnv_mix_u64(h, tc.players as u64);
    h = fnv_mix_u64(h, tc.target as u64);
    h = fnv_mix_u64(h, tc.n as u64);
    h = fnv_mix_u64(h, tc.is_opt as u64);
    h = fnv_mix_u64(h, tc.pm.to_bits());
    h = fnv_mix_u64(h, tc.se.to_bits());
    h = fnv_mix_u64(h, tc.ci90_lo.to_bits());
    h = fnv_mix_u64(h, tc.ci90_hi.to_bits());
    h = fnv_mix_u64(h, tc.turns.to_bits());
    h = fnv_mix_u64(h, tc.p95.to_bits());
    h = fnv_mix_u64(h, tc.sd_pct.to_bits());
    h = fnv_mix_u64(h, tc.skill.to_bits());
    h = fnv_mix_u64(h, tc.pacing.to_bits());
    h = fnv_mix_u64(h, tc.arc.to_bits());
    h = fnv_mix_u64(h, tc.fairness.to_bits());
    h = fnv_mix_u64(h, tc.loss_pct.to_bits());
    h = fnv_mix_u64(h, tc.p_ok.to_bits());
    h = fnv_mix_u64(h, tc.bgg_delta.to_bits());
    fnv_mix_u64(h, tc.joint_p.to_bits())
}

/// Validates that every float bound to SQLite (`configs`, `surrogate_models`, `target_curves`)
/// is finite (no `NaN` or `±Inf`) BEFORE opening the write transaction.
fn validate_snapshot_finite(
    configs: &[SqliteConfigRow],
    surrogates: &[SqliteSurrogateRow],
    target_curves: &[SqliteTargetCurveRow],
) -> Result<()> {
    for c in configs {
        let fields = [
            ("eb246", c.eb246),
            ("eb5", c.eb5),
            ("raw_ai", c.raw_ai),
            ("coalition", c.coalition),
            ("joint_score", c.joint_score),
            ("joint_score_5p", c.joint_score_5p),
            ("loss_pct", c.loss_pct),
            ("ded", c.ded),
            ("teach_min", c.teach_min),
            ("acq_score", c.acq_score),
        ];
        for (name, val) in fields {
            if !val.is_finite() {
                anyhow::bail!("non-finite {name}={val} in SqliteConfigRow key={}", c.key);
            }
        }
    }
    for s in surrogates {
        if !s.tau2.is_finite() || !s.grand_mean.is_finite() {
            anyhow::bail!(
                "non-finite surrogate scalar (tau2={}, grand_mean={}) for p={} metric={}",
                s.tau2,
                s.grand_mean,
                s.players,
                s.metric
            );
        }
        if s.beta_f32.len() % 4 != 0 {
            anyhow::bail!(
                "misaligned beta_f32 blob ({} bytes) for p={} metric={}",
                s.beta_f32.len(),
                s.players,
                s.metric
            );
        }
        for (i, chunk) in s.beta_f32.as_chunks::<4>().0.iter().enumerate() {
            let v = f32::from_le_bytes(*chunk);
            if !v.is_finite() {
                anyhow::bail!(
                    "non-finite beta_f32[{i}]={v} for p={} metric={}",
                    s.players,
                    s.metric
                );
            }
        }
        if let Some(cov) = &s.cov_upper_f32 {
            if cov.len() % 4 != 0 {
                anyhow::bail!(
                    "misaligned cov_upper_f32 blob ({} bytes) for p={} metric={}",
                    cov.len(),
                    s.players,
                    s.metric
                );
            }
            for (i, chunk) in cov.as_chunks::<4>().0.iter().enumerate() {
                let v = f32::from_le_bytes(*chunk);
                if !v.is_finite() {
                    anyhow::bail!(
                        "non-finite cov_upper_f32[{i}]={v} for p={} metric={}",
                        s.players,
                        s.metric
                    );
                }
            }
        }
    }
    for tc in target_curves {
        let fields = [
            ("pm", tc.pm),
            ("se", tc.se),
            ("ci90_lo", tc.ci90_lo),
            ("ci90_hi", tc.ci90_hi),
            ("turns", tc.turns),
            ("p95", tc.p95),
            ("sd_pct", tc.sd_pct),
            ("skill", tc.skill),
            ("pacing", tc.pacing),
            ("arc", tc.arc),
            ("fairness", tc.fairness),
            ("loss_pct", tc.loss_pct),
            ("p_ok", tc.p_ok),
            ("bgg_delta", tc.bgg_delta),
            ("joint_p", tc.joint_p),
        ];
        for (name, val) in fields {
            if !val.is_finite() {
                anyhow::bail!(
                    "non-finite {name}={val} in SqliteTargetCurveRow key={} p={} t={}",
                    tc.config_key,
                    tc.players,
                    tc.target
                );
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishSummary {
    pub seq: i64,
    pub dirty_configs: usize,
    pub dirty_curves: usize,
}

pub struct SweepSqliteWriter {
    pool: SqlitePool,
    publish_seq: i64,
    first_publish_done: bool,
    published_config_hashes: HashMap<String, u64>,
    published_curve_hashes: HashMap<String, u64>,
}

impl SweepSqliteWriter {
    pub async fn open(db_path: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create parent dir for {}", db_path.display()))?;
        }
        let opts = SqliteConnectOptions::new()
            .filename(db_path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(Duration::from_millis(5000))
            .pragma("journal_size_limit", "67108864")
            .pragma("temp_store", "MEMORY");

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .with_context(|| format!("open SQLite WAL db at {}", db_path.display()))?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS meta (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            ) STRICT",
        )
        .execute(&pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS configs (
                key                   TEXT PRIMARY KEY,
                id                    TEXT NOT NULL,
                label                 TEXT NOT NULL,
                board                 TEXT NOT NULL,
                turn_order            TEXT NOT NULL,
                hazards               TEXT NOT NULL,
                void_rule             TEXT NOT NULL,
                hazard_move           TEXT NOT NULL,
                luck                  TEXT NOT NULL,
                sanctuary_slot        TEXT NOT NULL,
                sanctuary_mode        TEXT NOT NULL,
                know_how_override     TEXT NOT NULL,
                command               TEXT NOT NULL,
                deck_exhaustion       TEXT NOT NULL,
                target_seg            TEXT NOT NULL,
                source                TEXT NOT NULL,
                coherent              INTEGER NOT NULL,
                ok_all                INTEGER NOT NULL,
                joint_pareto_std      INTEGER NOT NULL,
                avg_n                 INTEGER NOT NULL,
                eb246                 REAL NOT NULL,
                eb5                   REAL NOT NULL,
                raw_ai                REAL NOT NULL,
                coalition             REAL NOT NULL,
                joint_score           REAL NOT NULL,
                joint_score_5p        REAL NOT NULL,
                loss_pct              REAL NOT NULL,
                ded                   REAL NOT NULL,
                teach_min             REAL NOT NULL,
                acq_score             REAL NOT NULL,
                batch_seq             INTEGER NOT NULL,
                tags_json             TEXT NOT NULL,
                axes_json             TEXT NOT NULL,
                ai_json               TEXT NOT NULL,
                audience_summary_json TEXT NOT NULL,
                bayes_json            TEXT NOT NULL,
                detail_json           TEXT NOT NULL
            ) STRICT",
        )
        .execute(&pool)
        .await?;

        sqlx::query(
            "CREATE INDEX IF NOT EXISTS idx_configs_board_joint5
             ON configs(board, coherent, ok_all, joint_score_5p DESC)",
        )
        .execute(&pool)
        .await?;
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS idx_configs_source_joint5
             ON configs(source, joint_score_5p DESC)",
        )
        .execute(&pool)
        .await?;
        sqlx::query("CREATE INDEX IF NOT EXISTS idx_configs_batch_seq ON configs(batch_seq)")
            .execute(&pool)
            .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS surrogate_models (
                players       INTEGER NOT NULL,
                metric        TEXT NOT NULL,
                dim           INTEGER NOT NULL,
                n_obs         INTEGER NOT NULL,
                tau2          REAL NOT NULL,
                grand_mean    REAL NOT NULL,
                beta_f32      BLOB NOT NULL,
                cov_upper_f32 BLOB,
                PRIMARY KEY (players, metric)
            ) STRICT",
        )
        .execute(&pool)
        .await?;

        // Drop redundant secondary index if present from an older schema, and rebuild `target_curves`
        // if an older table lacks `p95`/`bgg_delta` (it is a pure derived snapshot table).
        sqlx::query("DROP INDEX IF EXISTS idx_target_curves_cfg")
            .execute(&pool)
            .await?;

        let existing_tc_cols: Vec<String> = sqlx::query("PRAGMA table_info(target_curves)")
            .fetch_all(&pool)
            .await?
            .into_iter()
            .filter_map(|r| r.try_get::<String, _>("name").ok())
            .collect();
        if !existing_tc_cols.is_empty()
            && (!existing_tc_cols.iter().any(|c| c == "p95")
                || !existing_tc_cols.iter().any(|c| c == "bgg_delta"))
        {
            sqlx::query("DROP TABLE target_curves").execute(&pool).await?;
        }

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS target_curves (
                config_key TEXT NOT NULL,
                players    INTEGER NOT NULL,
                target     INTEGER NOT NULL,
                n          INTEGER NOT NULL,
                is_opt     INTEGER NOT NULL,
                pm         REAL NOT NULL,
                se         REAL NOT NULL,
                ci90_lo    REAL NOT NULL,
                ci90_hi    REAL NOT NULL,
                turns      REAL NOT NULL,
                p95        REAL NOT NULL,
                sd_pct     REAL NOT NULL,
                skill      REAL NOT NULL,
                pacing     REAL NOT NULL,
                arc        REAL NOT NULL,
                fairness   REAL NOT NULL,
                loss_pct   REAL NOT NULL,
                p_ok       REAL NOT NULL,
                bgg_delta  REAL NOT NULL,
                joint_p    REAL NOT NULL,
                PRIMARY KEY (config_key, players, target)
            ) WITHOUT ROWID, STRICT",
        )
        .execute(&pool)
        .await?;

        let existing_seq: Option<String> =
            sqlx::query("SELECT value FROM meta WHERE key = 'publishSeq'")
                .fetch_optional(&pool)
                .await?
                .and_then(|row| row.try_get::<String, _>(0).ok());
        let publish_seq = existing_seq
            .as_deref()
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);

        Ok(Self {
            pool,
            publish_seq,
            first_publish_done: false,
            published_config_hashes: HashMap::new(),
            published_curve_hashes: HashMap::new(),
        })
    }

    pub async fn publish_snapshot(
        &mut self,
        meta: &[(&str, String)],
        configs: &[SqliteConfigRow],
        surrogates: &[SqliteSurrogateRow],
        target_curves: &[SqliteTargetCurveRow],
        run_passive_checkpoint: bool,
    ) -> Result<PublishSummary> {
        validate_snapshot_finite(configs, surrogates, target_curves)?;
        self.publish_seq += 1;
        let seq = self.publish_seq;

        let mut next_config_hashes: HashMap<String, u64> = HashMap::with_capacity(configs.len());
        let mut dirty_configs: Vec<&SqliteConfigRow> = Vec::new();
        for c in configs {
            let h = hash_config_row(c);
            let unchanged = self.first_publish_done
                && self.published_config_hashes.get(&c.key).copied() == Some(h);
            next_config_hashes.insert(c.key.clone(), h);
            if !unchanged {
                dirty_configs.push(c);
            }
        }
        let removed_config_keys: Vec<String> = if self.first_publish_done {
            self.published_config_hashes
                .keys()
                .filter(|k| !next_config_hashes.contains_key(*k))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };

        // Group & hash target_curves by config_key so unchanged curves are never deleted/reinserted!
        let mut next_curve_hashes: HashMap<String, u64> = HashMap::new();
        for tc in target_curves {
            let entry = next_curve_hashes
                .entry(tc.config_key.clone())
                .or_insert(0xcbf2_9ce4_8422_2325);
            *entry = hash_curve_row(*entry, tc);
        }
        let mut dirty_curve_keys: HashSet<String> = HashSet::new();
        for (k, &h) in &next_curve_hashes {
            let unchanged = self.first_publish_done
                && self.published_curve_hashes.get(k).copied() == Some(h);
            if !unchanged {
                dirty_curve_keys.insert(k.clone());
            }
        }
        let removed_curve_keys: Vec<String> = if self.first_publish_done {
            self.published_curve_hashes
                .keys()
                .filter(|k| !next_curve_hashes.contains_key(*k))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };

        let mut tx = self.pool.begin().await?;

        // Batch-upsert ONLY dirty/new configs in 200-row chunks (200 * 37 = 7,400 < 32,766 limit)
        // cutting tokio-to-sqlite roundtrips by 200x and skipping ~85-95% unchanged rows!
        for chunk in dirty_configs.chunks(200) {
            let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
                "INSERT INTO configs(
                    key, id, label, board, turn_order, hazards, void_rule, hazard_move, luck,
                    sanctuary_slot, sanctuary_mode, know_how_override, command, deck_exhaustion, target_seg,
                    source, coherent, ok_all, joint_pareto_std, avg_n,
                    eb246, eb5, raw_ai, coalition, joint_score, joint_score_5p,
                    loss_pct, ded, teach_min, acq_score, batch_seq,
                    tags_json, axes_json, ai_json, audience_summary_json, bayes_json, detail_json
                ) ",
            );
            qb.push_values(chunk, |mut b, c| {
                b.push_bind(&c.key)
                    .push_bind(&c.id)
                    .push_bind(&c.label)
                    .push_bind(&c.board)
                    .push_bind(&c.turn_order)
                    .push_bind(&c.hazards)
                    .push_bind(&c.void_rule)
                    .push_bind(&c.hazard_move)
                    .push_bind(&c.luck)
                    .push_bind(&c.sanctuary_slot)
                    .push_bind(&c.sanctuary_mode)
                    .push_bind(&c.know_how_override)
                    .push_bind(&c.command)
                    .push_bind(&c.deck_exhaustion)
                    .push_bind(&c.target_seg)
                    .push_bind(c.source)
                    .push_bind(c.coherent)
                    .push_bind(c.ok_all)
                    .push_bind(c.joint_pareto_std)
                    .push_bind(c.avg_n)
                    .push_bind(c.eb246)
                    .push_bind(c.eb5)
                    .push_bind(c.raw_ai)
                    .push_bind(c.coalition)
                    .push_bind(c.joint_score)
                    .push_bind(c.joint_score_5p)
                    .push_bind(c.loss_pct)
                    .push_bind(c.ded)
                    .push_bind(c.teach_min)
                    .push_bind(c.acq_score)
                    .push_bind(seq)
                    .push_bind(&c.tags_json)
                    .push_bind(&c.axes_json)
                    .push_bind(&c.ai_json)
                    .push_bind(&c.audience_summary_json)
                    .push_bind(&c.bayes_json)
                    .push_bind(&c.detail_json);
            });
            qb.push(
                " ON CONFLICT(key) DO UPDATE SET
                    id = excluded.id,
                    label = excluded.label,
                    source = excluded.source,
                    coherent = excluded.coherent,
                    ok_all = excluded.ok_all,
                    joint_pareto_std = excluded.joint_pareto_std,
                    avg_n = excluded.avg_n,
                    eb246 = excluded.eb246,
                    eb5 = excluded.eb5,
                    raw_ai = excluded.raw_ai,
                    coalition = excluded.coalition,
                    joint_score = excluded.joint_score,
                    joint_score_5p = excluded.joint_score_5p,
                    loss_pct = excluded.loss_pct,
                    ded = excluded.ded,
                    teach_min = excluded.teach_min,
                    acq_score = excluded.acq_score,
                    batch_seq = excluded.batch_seq,
                    tags_json = excluded.tags_json,
                    axes_json = excluded.axes_json,
                    ai_json = excluded.ai_json,
                    audience_summary_json = excluded.audience_summary_json,
                    bayes_json = excluded.bayes_json,
                    detail_json = excluded.detail_json",
            );
            qb.build().execute(&mut *tx).await?;
        }

        if self.first_publish_done {
            for chunk in removed_config_keys.chunks(500) {
                let mut qb: QueryBuilder<Sqlite> =
                    QueryBuilder::new("DELETE FROM configs WHERE key IN (");
                let mut sep = qb.separated(", ");
                for k in chunk {
                    sep.push_bind(k);
                }
                sep.push_unseparated(")");
                qb.build().execute(&mut *tx).await?;
            }
        } else {
            sqlx::query("DELETE FROM configs WHERE batch_seq < ?")
                .bind(seq)
                .execute(&mut *tx)
                .await?;
        }

        sqlx::query("DELETE FROM surrogate_models")
            .execute(&mut *tx)
            .await?;

        for s in surrogates {
            sqlx::query(
                "INSERT INTO surrogate_models(players, metric, dim, n_obs, tau2, grand_mean, beta_f32, cov_upper_f32)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(s.players)
            .bind(&s.metric)
            .bind(s.dim)
            .bind(s.n_obs)
            .bind(s.tau2)
            .bind(s.grand_mean)
            .bind(&s.beta_f32)
            .bind(s.cov_upper_f32.as_deref())
            .execute(&mut *tx)
            .await?;
        }

        if self.first_publish_done {
            let mut keys_to_purge: Vec<&str> = Vec::with_capacity(
                removed_curve_keys.len() + dirty_curve_keys.len(),
            );
            for k in &removed_curve_keys {
                keys_to_purge.push(k.as_str());
            }
            for k in &dirty_curve_keys {
                keys_to_purge.push(k.as_str());
            }
            for chunk in keys_to_purge.chunks(500) {
                let mut qb: QueryBuilder<Sqlite> =
                    QueryBuilder::new("DELETE FROM target_curves WHERE config_key IN (");
                let mut sep = qb.separated(", ");
                for &k in chunk {
                    sep.push_bind(k);
                }
                sep.push_unseparated(")");
                qb.build().execute(&mut *tx).await?;
            }
        } else {
            sqlx::query("DELETE FROM target_curves")
                .execute(&mut *tx)
                .await?;
        }

        let dirty_curves: Vec<&SqliteTargetCurveRow> = if self.first_publish_done {
            target_curves
                .iter()
                .filter(|tc| dirty_curve_keys.contains(&tc.config_key))
                .collect()
        } else {
            target_curves.iter().collect()
        };

        for chunk in dirty_curves.chunks(400) {
            let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
                "INSERT INTO target_curves(
                    config_key, players, target, n, is_opt, pm, se, ci90_lo, ci90_hi,
                    turns, p95, sd_pct, skill, pacing, arc, fairness, loss_pct, p_ok, bgg_delta, joint_p
                ) ",
            );
            qb.push_values(chunk, |mut b, tc| {
                b.push_bind(&tc.config_key)
                    .push_bind(tc.players)
                    .push_bind(tc.target)
                    .push_bind(tc.n)
                    .push_bind(tc.is_opt)
                    .push_bind(tc.pm)
                    .push_bind(tc.se)
                    .push_bind(tc.ci90_lo)
                    .push_bind(tc.ci90_hi)
                    .push_bind(tc.turns)
                    .push_bind(tc.p95)
                    .push_bind(tc.sd_pct)
                    .push_bind(tc.skill)
                    .push_bind(tc.pacing)
                    .push_bind(tc.arc)
                    .push_bind(tc.fairness)
                    .push_bind(tc.loss_pct)
                    .push_bind(tc.p_ok)
                    .push_bind(tc.bgg_delta)
                    .push_bind(tc.joint_p);
            });
            qb.build().execute(&mut *tx).await?;
        }

        let upsert_meta_sql = "INSERT INTO meta(key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value";
        for (k, v) in meta {
            sqlx::query(upsert_meta_sql)
                .bind(*k)
                .bind(v)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query(upsert_meta_sql)
            .bind("publishSeq")
            .bind(seq.to_string())
            .execute(&mut *tx)
            .await?;

        let dirty_config_count = dirty_configs.len();
        let dirty_curve_count = dirty_curves.len();
        tx.commit().await?;

        self.published_config_hashes = next_config_hashes;
        self.published_curve_hashes = next_curve_hashes;
        self.first_publish_done = true;

        if run_passive_checkpoint {
            let _ = sqlx::query("PRAGMA wal_checkpoint(PASSIVE)")
                .execute(&self.pool)
                .await;
        }
        Ok(PublishSummary {
            seq,
            dirty_configs: dirty_config_count,
            dirty_curves: dirty_curve_count,
        })
    }

    pub async fn close(self, truncate_wal: bool) {
        if truncate_wal {
            let _ = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
                .execute(&self.pool)
                .await;
        }
        self.pool.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_config(key: &str, avg_n: i32, joint: f64) -> SqliteConfigRow {
        SqliteConfigRow {
            key: key.to_string(),
            id: key.to_string(),
            label: format!("Label {key}"),
            board: "open".to_string(),
            turn_order: "choice".to_string(),
            hazards: "physical-only".to_string(),
            void_rule: "optional-swap".to_string(),
            hazard_move: "ricochet".to_string(),
            luck: "draw2-keep3".to_string(),
            sanctuary_slot: "none".to_string(),
            sanctuary_mode: "none".to_string(),
            know_how_override: "canonical".to_string(),
            command: "canonical".to_string(),
            deck_exhaustion: "reshuffle".to_string(),
            target_seg: "opt".to_string(),
            source: "measured",
            coherent: 1,
            ok_all: 1,
            joint_pareto_std: 0,
            avg_n,
            eb246: joint,
            eb5: joint,
            raw_ai: joint,
            coalition: 80.0,
            joint_score: joint,
            joint_score_5p: joint,
            loss_pct: 12.0,
            ded: 5.0,
            teach_min: 5.0,
            acq_score: 0.5,
            tags_json: "[]".to_string(),
            axes_json: "{}".to_string(),
            ai_json: "{}".to_string(),
            audience_summary_json: "{}".to_string(),
            bayes_json: "{}".to_string(),
            detail_json: "{}".to_string(),
        }
    }

    fn sample_curve(key: &str, target: i32, pm: f64) -> SqliteTargetCurveRow {
        SqliteTargetCurveRow {
            config_key: key.to_string(),
            players: 4,
            target,
            n: 10,
            is_opt: 1,
            pm,
            se: 1.5,
            ci90_lo: pm - 2.4,
            ci90_hi: pm + 2.4,
            turns: 42.0,
            p95: 55.0,
            sd_pct: 1.0,
            skill: 0.4,
            pacing: 0.9,
            arc: 0.85,
            fairness: 0.95,
            loss_pct: 12.0,
            p_ok: 0.98,
            bgg_delta: 0.2,
            joint_p: pm,
        }
    }

    #[tokio::test]
    async fn incremental_publish_matches_exact_snapshot() {
        let dir = std::env::temp_dir().join(format!(
            "ll-bayes-sqlite-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let db_path = dir.join("test.sqlite");
        let mut writer = SweepSqliteWriter::open(&db_path).await.expect("open db");

        // Publish #1 (initial full write): k1, k2, k3
        let cfgs1 = vec![
            sample_config("k1", 10, 82.0),
            sample_config("k2", 20, 85.0),
            sample_config("k3", 30, 88.0),
        ];
        let curves1 = vec![
            sample_curve("k1", 18, 82.0),
            sample_curve("k2", 20, 85.0),
            sample_curve("k3", 22, 88.0),
        ];
        let pub1 = writer
            .publish_snapshot(&[("batch", "1".to_string())], &cfgs1, &[], &curves1, false)
            .await
            .expect("publish 1");
        assert_eq!(pub1.seq, 1);
        assert_eq!(pub1.dirty_configs, 3);
        assert_eq!(pub1.dirty_curves, 3);

        // Publish #2 (incremental): k1 unchanged, k2 modified, k3 removed, k4 added.
        let cfgs2 = vec![
            sample_config("k1", 10, 82.0),
            sample_config("k2", 24, 86.5),
            sample_config("k4", 12, 90.0),
        ];
        let curves2 = vec![
            sample_curve("k1", 18, 82.0),
            sample_curve("k2", 20, 86.5),
            sample_curve("k2", 22, 86.0),
            sample_curve("k4", 20, 90.0),
        ];
        let pub2 = writer
            .publish_snapshot(&[("batch", "2".to_string())], &cfgs2, &[], &curves2, false)
            .await
            .expect("publish 2");
        assert_eq!(pub2.seq, 2);
        assert_eq!(pub2.dirty_configs, 2);
        assert_eq!(pub2.dirty_curves, 3);

        // Publish #3 (identical snapshot): 0 dirty configs and 0 dirty curves!
        let pub3 = writer
            .publish_snapshot(&[("batch", "3".to_string())], &cfgs2, &[], &curves2, false)
            .await
            .expect("publish 3");
        assert_eq!(pub3.seq, 3);
        assert_eq!(pub3.dirty_configs, 0);
        assert_eq!(pub3.dirty_curves, 0);

        // Verify configs table contents and that k1 was NOT rewritten (batch_seq stays 1) while k2/k4 have seq 2 and k3 is gone.
        let rows: Vec<(String, i32, f64, i64)> = sqlx::query_as(
            "SELECT key, avg_n, joint_score, batch_seq FROM configs ORDER BY key",
        )
        .fetch_all(&writer.pool)
        .await
        .expect("query configs");
        assert_eq!(
            rows,
            vec![
                ("k1".to_string(), 10, 82.0, 1),
                ("k2".to_string(), 24, 86.5, 2),
                ("k4".to_string(), 12, 90.0, 2),
            ]
        );

        let curve_rows: Vec<(String, i32, f64)> = sqlx::query_as(
            "SELECT config_key, target, pm FROM target_curves ORDER BY config_key, target",
        )
        .fetch_all(&writer.pool)
        .await
        .expect("query curves");
        assert_eq!(
            curve_rows,
            vec![
                ("k1".to_string(), 18, 82.0),
                ("k2".to_string(), 20, 86.5),
                ("k2".to_string(), 22, 86.0),
                ("k4".to_string(), 20, 90.0),
            ]
        );

        writer.close(true).await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn publish_snapshot_rejects_non_finite_floats_before_writing() {
        let dir = std::env::temp_dir().join(format!(
            "ll-bayes-sqlite-nan-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let db_path = dir.join("test.sqlite");
        let mut writer = SweepSqliteWriter::open(&db_path).await.expect("open db");

        let mut bad_cfg = sample_config("bad", 10, f64::NAN);
        bad_cfg.joint_score = f64::NAN;
        assert!(
            writer
                .publish_snapshot(&[], &[bad_cfg], &[], &[], false)
                .await
                .is_err(),
            "NaN in SqliteConfigRow must be rejected before transaction"
        );

        let bad_surr = SqliteSurrogateRow {
            players: 4,
            metric: "turns".to_string(),
            dim: 2,
            n_obs: 10,
            tau2: 0.1,
            grand_mean: 40.0,
            beta_f32: [1.0f32.to_le_bytes(), f32::INFINITY.to_le_bytes()].concat(),
            cov_upper_f32: None,
        };
        assert!(
            writer
                .publish_snapshot(&[], &[], &[bad_surr], &[], false)
                .await
                .is_err(),
            "Inf in surrogate beta_f32 blob must be rejected"
        );

        let mut bad_curve = sample_curve("k1", 18, 82.0);
        bad_curve.bgg_delta = f64::NEG_INFINITY;
        assert!(
            writer
                .publish_snapshot(&[], &[], &[], &[bad_curve], false)
                .await
                .is_err(),
            "-Inf in target_curves must be rejected"
        );

        // Publish sequence must remain 0 because no rejected write mutated state.
        assert_eq!(writer.publish_seq, 0);

        writer.close(true).await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Real end-to-end Rust -> SQLite -> `LLLab` TypeScript cross-boundary contract test:
    /// writes a live v2 SQLite DB with all 16 axes + `targetRbfInZSpace=true` + packed f32 BLOBs
    /// and verifies `v9SqliteLoader` + `onDemandSurrogate` match Rust numerically!
    #[tokio::test]
    async fn rust_to_lllab_sqlite_contract_parity() {
        use crate::bayes_surrogate::{
            CartesianSpace, METRIC_BOUNDS, METRIC_DEFAULTS, METRIC_NAMES, NUM_METRICS, PLAYERS,
            RidgeFit, SweepAxesConfig, SweepConfig, SweepConstraints, SweepSamplerConfig,
            TargetRangeConfig, eval_feature_sparse_for_cell, full_key, pack_beta_f32,
            pack_cov_upper_f32, predict_ridge_sparse, score_cell_ai,
        };
        use crate::v7_lab::{V7Axes, count_rules_weight};

        let dir = std::env::temp_dir().join(format!(
            "ll-rust-ts-contract-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let db_path = dir.join("contract.sqlite");
        let expected_path = dir.join("expected.json");

        let sweep_cfg = SweepConfig {
            schema_version: 1,
            updated_at: "2026-12-23T00:00:00Z".to_owned(),
            updated_by: Some("contract-test".to_owned()),
            axes: SweepAxesConfig {
                board: vec!["open".to_owned(), "pm9".to_owned()],
                turn_order: vec!["choice".to_owned(), "play-then-move".to_owned()],
                hazards: vec!["physical-only".to_owned(), "canonical".to_owned()],
                void_rule: vec!["optional-swap".to_owned(), "auto-replace".to_owned()],
                hazard_move: vec!["ricochet".to_owned(), "stop".to_owned()],
                luck: vec!["draw2-keep3".to_owned(), "top-deck-power".to_owned()],
                sanctuary_slot: vec!["none".to_owned(), "deviance".to_owned()],
                sanctuary_mode: vec!["perim-inhab".to_owned()],
                know_how_override: vec!["remove-only".to_owned(), "remove-and-draw".to_owned()],
                command: vec!["canon5".to_owned(), "hijack3".to_owned()],
                deck_exhaustion: vec!["reshuffle".to_owned(), "no-reshuffle-sd".to_owned()],
                target_ladders: Vec::new(),
                move_steps: vec!["5".to_owned()],
                power_use: vec!["mandatory".to_owned(), "optional".to_owned()],
                fresh_hex: vec!["off".to_owned(), "once-per-turn".to_owned()],
                goal_swap: vec!["blind-top".to_owned(), "crossroads3".to_owned()],
            },
            target_ladders: Vec::new(),
            target_range: TargetRangeConfig {
                min: 12,
                max: 30,
                coarse_step: 3,
            },
            constraints: SweepConstraints {
                require_coherent: true,
            },
            sampler: SweepSamplerConfig {
                max_cell_n: 60,
                frontier_alpha: 0.45,
                open_weight: 0.05,
                batch_games: 1000,
            },
        };

        let space = CartesianSpace::from_sweep_config(sweep_cfg.clone()).expect("space");
        let fp = space.feature_plan;
        let dim = fp.dim;

        let mut ax = V7Axes {
            board: "pm9".to_owned(),
            turn_order: "play-then-move".to_owned(),
            hazards: "physical-only".to_owned(),
            void_rule: "optional-swap".to_owned(),
            hazard_move: "ricochet".to_owned(),
            luck: "top-deck-power".to_owned(),
            sanctuary_slot: "deviance".to_owned(),
            sanctuary_mode: "perim-inhab".to_owned(),
            command: "hijack3".to_owned(),
            know_how_override: "remove-and-draw".to_owned(),
            deck_exhaustion: "no-reshuffle-sd".to_owned(),
            move_steps: "5".to_owned(),
            power_use: "optional".to_owned(),
            fresh_hex: "once-per-turn".to_owned(),
            goal_swap: "crossroads3".to_owned(),
            ..Default::default()
        };
        ax.rules_weight = count_rules_weight(&ax);
        let fixed_ladder = "0-to-2p24-3p20-4p18-5p16-6p15";
        let config_key = full_key(&ax, fixed_ladder);
        let targets = [0i16, 0, 24, 20, 18, 16, 15];

        // Build clean deterministic surrogates for all 5 player counts x 22 metrics + aud:coalition
        let mut cov = vec![0.0f64; dim * dim];
        for i in 0..dim {
            cov[i * dim + i] = 1e-6;
        }
        let cov_blob = Some(pack_cov_upper_f32(&cov, dim));

        let mut surrogates = Vec::new();
        let mut fits: Vec<Vec<RidgeFit>> = Vec::new();
        for &p in &PLAYERS {
            let mut p_fits = Vec::with_capacity(NUM_METRICS);
            for mi in 0..NUM_METRICS {
                let mut beta = vec![0.0f64; dim];
                beta[0] = METRIC_DEFAULTS[mi];
                if mi == 4 {
                    beta[0] = 40.0 + (p as f64) * 1.5;
                    if dim > 2 {
                        beta[1] = -2.0;
                    }
                } else if mi == 11 {
                    // Exercise player-count-normalized `ru_knee` (0.36 at 2P .. 0.22 at 6P) across Rust <-> TS!
                    beta[0] = 0.30;
                }
                let fit = RidgeFit {
                    beta: beta.clone(),
                    cov_beta: cov.clone(),
                    dim,
                    n_obs: 64,
                    tau2: 1e-6,
                };
                surrogates.push(SqliteSurrogateRow {
                    players: p as i32,
                    metric: METRIC_NAMES[mi].to_owned(),
                    dim: dim as i32,
                    n_obs: 64,
                    tau2: 1e-6,
                    grand_mean: beta[0],
                    beta_f32: pack_beta_f32(&beta),
                    cov_upper_f32: cov_blob.clone(),
                });
                p_fits.push(fit);
            }
            fits.push(p_fits);
        }
        let mut aud_beta = vec![0.0f64; dim];
        aud_beta[0] = 7.6;
        surrogates.push(SqliteSurrogateRow {
            players: 0,
            metric: "aud:coalition".to_owned(),
            dim: dim as i32,
            n_obs: 64,
            tau2: 1e-6,
            grand_mean: 7.6,
            beta_f32: pack_beta_f32(&aud_beta),
            cov_upper_f32: None,
        });

        let mut cells_expected = Vec::new();
        for (pi, &p) in PLAYERS.iter().enumerate() {
            let t = targets[p];
            let sp = eval_feature_sparse_for_cell(&fp, &ax, p, t);
            let mut m = [0.0f64; NUM_METRICS];
            for mi in 0..NUM_METRICS {
                let (mean, _) = predict_ridge_sparse(&fits[pi][mi], &sp);
                let (lo, hi) = METRIC_BOUNDS[mi];
                m[mi] = mean.clamp(lo, hi);
            }
            let (turns_mean, turns_var) = predict_ridge_sparse(&fits[pi][4], &sp);
            let ai = score_cell_ai(&m, p);
            cells_expected.push(serde_json::json!({
                "players": p,
                "target": t,
                "sparseIdx": sp.idx,
                "sparseVal": sp.val,
                "turnsMean": turns_mean,
                "turnsVar": turns_var,
                "aiPm": ai.pm,
                "aiSk": ai.sk,
                "aiPc": ai.pc,
                "aiAr": ai.ar,
                "aiFr": ai.fr,
                "aiOk": ai.ok,
            }));
        }

        let expected_json = serde_json::json!({
            "configKey": config_key,
            "expectedRulesWeight": ax.rules_weight,
            "expectedDim": fp.dim,
            "expectedMainEnd": fp.main_end,
            "cells": cells_expected,
        });
        std::fs::write(
            &expected_path,
            serde_json::to_string_pretty(&expected_json).expect("serialize expected"),
        )
        .expect("write expected");

        let mut writer = SweepSqliteWriter::open(&db_path).await.expect("open db");
        let meta = vec![
            ("schemaVersion", "3".to_owned()),
            ("epoch", "v10-contract".to_owned()),
            ("model", "contract-test.laz".to_owned()),
            ("generatedAt", "2026-12-23T00:00:00Z".to_owned()),
            ("totalCartesianConfigs", "100".to_owned()),
            ("standardPlayCoherentPassing", "10".to_owned()),
            (
                "activeSweepConfigJson",
                serde_json::to_string(&sweep_cfg).expect("sweep json"),
            ),
            (
                "featurePlanJson",
                serde_json::to_string(&fp).expect("fp json"),
            ),
            ("bggGradByPJson", "{}".to_owned()),
            ("cohortIdsJson", "[]".to_owned()),
        ];
        writer
            .publish_snapshot(&meta, &[], &surrogates, &[], true)
            .await
            .expect("publish contract db");
        writer.close(true).await;

        let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(std::path::Path::parent)
            .expect("repo root");
        if repo_root.join("node_modules").exists() {
            let status = std::process::Command::new("pnpm")
                .args([
                    "--filter",
                    "@labyrinth-life/lllab",
                    "exec",
                    "vitest",
                    "run",
                    "src/lib/server/rustContract.test.ts",
                ])
                .current_dir(repo_root)
                .env("LLLAB_CONTRACT_DB", &db_path)
                .env("LLLAB_CONTRACT_EXPECTED", &expected_path)
                .status()
                .expect("spawn vitest rustContract.test.ts");
            assert!(
                status.success(),
                "Rust -> SQLite -> LLLab cross-boundary contract test failed!"
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
