import 'server-only';
import { statSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import * as v from 'valibot';
import {
  AiMetricsSchema,
  AudienceMetricsSchema,
  AxesSchema,
  BayesRecordSchema,
  BayesianRunSchema,
  CohortScoreSchema,
  PlayerCellSchema,
  PollEntrySchema,
  TargetOptSchema,
  type JointConfigDetail,
  type JointDataset,
  type JointRecord,
  type TargetCurvePoint,
} from '~/lib/domain/schemas';
import { SweepConfigSchema, type SweepConfig } from '~/lib/domain/sweep';
import { getDataDir, safeResolve } from './dataRoot';
import {
  computeCqrModelFingerprint,
  enrichRecordWithCqr,
  getLoadedCqrRuntimeModel,
} from './cqrRuntimeScorer';
import {
  enumerateActiveOneEditKeys,
  modelMapKey,
  parseConfigKey,
  scoreConfigOnDemand,
  synthesizeTargetCurvesAndOpt,
  unpackFloat32Blob,
  type BggGradMetric,
  type FeaturePlanSpec,
  type SurrogateContext,
  type SurrogateModelEntry,
} from './onDemandSurrogate';

export const V9_SQLITE_FILENAME = 'v9-sweep.sqlite';
export const MAX_UI_SUMMARY_RECORDS = 5_000;
export const MAX_CLIENT_SUMMARY_RECORDS = 500;

const EMPTY_CELLS: JointRecord['cells'] = [];
const EMPTY_STRINGS: string[] = [];
const EMPTY_COHORTS: JointRecord['audience']['cohorts'] = [];
const EMPTY_POLL: JointRecord['audience']['poll'] = [];

const MetaRowSchema = v.object({
  key: v.string(),
  value: v.string(),
});

const SeqRowSchema = v.object({
  value: v.string(),
});

const CountRowSchema = v.object({
  coh: v.number(),
  pass: v.number(),
});

const RawSummaryRowSchema = v.object({
  key: v.string(),
  id: v.string(),
  label: v.string(),
  coherent: v.number(),
  ok_all: v.number(),
  joint_pareto_std: v.number(),
  joint_score: v.number(),
  joint_score_5p: v.number(),
  tags_json: v.string(),
  axes_json: v.string(),
  ai_json: v.string(),
  audience_summary_json: v.string(),
  bayes_json: v.string(),
  detail_json: v.optional(v.string()),
});

type RawSummaryRow = v.InferOutput<typeof RawSummaryRowSchema>;

const RawSurrogateRowSchema = v.object({
  players: v.number(),
  metric: v.string(),
  dim: v.number(),
  n_obs: v.number(),
  tau2: v.number(),
  grand_mean: v.number(),
  beta_f32: v.instance(Uint8Array),
  cov_upper_f32: v.nullable(v.instance(Uint8Array)),
});

type RawSurrogateRow = v.InferOutput<typeof RawSurrogateRowSchema>;

const DetailRowSchema = v.object({
  key: v.string(),
  detail_json: v.string(),
});

const AudienceSummaryPayloadSchema = v.omit(AudienceMetricsSchema, [
  'frictions',
  'cohorts',
  'poll',
]);

const ConfigDetailPayloadSchema = v.object({
  cells: v.array(PlayerCellSchema),
  cohorts: v.array(CohortScoreSchema),
  poll: v.array(PollEntrySchema),
  frictions: v.array(v.string()),
  targetOpt: v.optional(TargetOptSchema),
});

const RawTargetCurveRowSchema = v.object({
  config_key: v.string(),
  players: v.number(),
  target: v.number(),
  n: v.number(),
  is_opt: v.number(),
  pm: v.number(),
  se: v.number(),
  ci90_lo: v.number(),
  ci90_hi: v.number(),
  turns: v.number(),
  p95: v.optional(v.nullable(v.number())),
  sd_pct: v.number(),
  skill: v.number(),
  pacing: v.number(),
  arc: v.number(),
  fairness: v.number(),
  loss_pct: v.number(),
  p_ok: v.number(),
  bgg_delta: v.optional(v.nullable(v.number())),
  joint_p: v.number(),
});

const PragmaColRowSchema = v.object({
  name: v.string(),
});

const FeatureInteractionSchema = v.object({
  aAxis: v.string(),
  aVal: v.string(),
  bAxis: v.string(),
  bVal: v.string(),
});

const TargetSlopeInteractionSchema = v.object({
  axis: v.string(),
  val: v.string(),
});

const FeaturePlanSchema = v.object({
  version: v.union([v.literal(1), v.literal(2)]),
  dim: v.number(),
  mainEnd: v.number(),
  boards: v.array(v.string()),
  turns: v.array(v.string()),
  hazards: v.array(v.string()),
  voids: v.array(v.string()),
  hmoves: v.array(v.string()),
  lucks: v.array(v.string()),
  sks: v.array(v.string()),
  cmds: v.array(v.string()),
  decks: v.array(v.string()),
  ladders: v.array(v.string()),
  moveSteps: v.optional(v.array(v.string())),
  powerUses: v.optional(v.array(v.string())),
  freshHexes: v.optional(v.array(v.string())),
  goalSwaps: v.optional(v.array(v.string())),
  useContTarget: v.boolean(),
  contTargetCenter: v.number(),
  contTargetScale: v.number(),
  targetMin: v.optional(v.number()),
  targetMax: v.optional(v.number()),
  targetRbfKnots: v.optional(v.array(v.number())),
  targetRbfLengthScale: v.optional(v.number()),
  targetRbfInZSpace: v.optional(v.boolean()),
  interactions: v.array(FeatureInteractionSchema),
  targetSlopeInteractions: v.optional(v.array(TargetSlopeInteractionSchema)),
});

const BggGradEntrySchema = v.object({
  turns: v.optional(v.number(), 0),
  sd_plus_draw: v.optional(v.number(), 0),
  unclamp_loss: v.optional(v.number(), 0),
  void_live: v.optional(v.number(), 0),
  ded: v.optional(v.number(), 0),
  max_fizzle: v.optional(v.number(), 0),
  dead_ends: v.optional(v.number(), 0),
  voids: v.optional(v.number(), 0),
  skill_lift: v.optional(v.number(), 0),
  scoring_rate: v.optional(v.number(), 0),
});

const BggGradByPJsonSchema = v.record(v.string(), BggGradEntrySchema);

export interface LoadedV9SqliteSnapshot {
  readonly publishSeq: string;
  readonly dbPath: string;
  readonly dbIno: number;
  readonly dataset: JointDataset;
  readonly summaryRecords: readonly JointRecord[];
  readonly byKey: ReadonlyMap<string, JointRecord>;
  readonly surrogateCtx: SurrogateContext | null;
  readonly activeSweepConfig: SweepConfig | null;
  readonly hasTargetCurvesTable: boolean;
  readonly cqrModelFingerprint: string | null;
  readonly totalCoherentConfigs: number;
  readonly totalPassingConfigs: number;
  readonly mtimeIso: string;
  readonly size: number;
}

let cachedDb: { path: string; ino: number; db: DatabaseSync } | null = null;
let cachedSnapshot: LoadedV9SqliteSnapshot | null = null;
const parsedRowCache = new Map<string, { sig: string; rec: JointRecord }>();

function openReaderDb(dbPath: string): { db: DatabaseSync; ino: number } | null {
  let st: ReturnType<typeof statSync>;
  try {
    st = statSync(dbPath);
  } catch {
    return null;
  }

  if (cachedDb && cachedDb.path === dbPath && cachedDb.ino === st.ino) {
    return { db: cachedDb.db, ino: st.ino };
  }

  if (cachedDb) {
    try {
      cachedDb.db.close();
    } catch {
      // ignore close errors on rotated db
    }
    cachedDb = null;
    cachedSnapshot = null;
  }

  // CRITICAL WAL Safety: never pass { readOnly: true } (locks out WAL writers on -shm)
  // and never pass { timeout } (not in @types/node@22). Use PRAGMAs immediately instead.
  const db = new DatabaseSync(dbPath);
  db.exec('PRAGMA query_only = ON; PRAGMA busy_timeout = 5000;');
  cachedDb = { path: dbPath, ino: st.ino, db };
  return { db, ino: st.ino };
}

function getDbSizeAndMtime(dbPath: string): { size: number; mtimeIso: string } {
  let size = 0;
  let maxMtimeMs = 0;
  for (const p of [dbPath, `${dbPath}-wal`]) {
    try {
      const st = statSync(p);
      size += st.size;
      if (st.mtimeMs > maxMtimeMs) maxMtimeMs = st.mtimeMs;
    } catch {
      // -wal may not exist right after TRUNCATE checkpoint
    }
  }
  return {
    size,
    mtimeIso: new Date(maxMtimeMs || Date.now()).toISOString(),
  };
}

function parseSummaryRow(row: RawSummaryRow): JointRecord {
  const tagsRaw: unknown = JSON.parse(row.tags_json);
  const tags = Array.isArray(tagsRaw) ? tagsRaw.map(String) : [];
  const axes = v.parse(AxesSchema, JSON.parse(row.axes_json));
  const ai = v.parse(AiMetricsSchema, JSON.parse(row.ai_json));
  const audienceSummary = v.parse(
    AudienceSummaryPayloadSchema,
    JSON.parse(row.audience_summary_json),
  );
  const bayes = row.bayes_json ? v.parse(BayesRecordSchema, JSON.parse(row.bayes_json)) : undefined;

  return {
    key: row.key,
    id: row.id,
    label: row.label,
    tags,
    axes,
    coherent: row.coherent !== 0,
    okAll: row.ok_all !== 0,
    ai,
    cellCount: 5,
    cells: EMPTY_CELLS,
    audience: {
      ...audienceSummary,
      frictions: EMPTY_STRINGS,
      cohorts: EMPTY_COHORTS,
      poll: EMPTY_POLL,
    },
    jointScore: row.joint_score,
    jointScore5p: row.joint_score_5p,
    jointParetoStd: row.joint_pareto_std !== 0,
    bayes,
  };
}

function tryParseSummaryRow(row: RawSummaryRow): JointRecord | null {
  try {
    return parseSummaryRow(row);
  } catch {
    return null;
  }
}

function parseDetailJson(key: string, detailJson: string): JointConfigDetail | null {
  try {
    const parsed = v.safeParse(ConfigDetailPayloadSchema, JSON.parse(detailJson));
    if (!parsed.success) return null;
    return {
      key,
      cells: parsed.output.cells,
      cohorts: parsed.output.cohorts,
      poll: parsed.output.poll,
      frictions: parsed.output.frictions,
      ...(parsed.output.targetOpt ? { targetOpt: parsed.output.targetOpt } : {}),
    };
  } catch {
    return null;
  }
}

function queryTargetCurvesByKeys(
  db: DatabaseSync,
  keys: readonly string[],
): Map<string, TargetCurvePoint[]> {
  const byKey = new Map<string, TargetCurvePoint[]>();
  if (keys.length === 0) return byKey;
  const colRows = v.parse(
    v.array(PragmaColRowSchema),
    db.prepare(`PRAGMA table_info(target_curves)`).all(),
  );
  const colNames = new Set(colRows.map((c) => c.name));
  const p95Expr = colNames.has('p95') ? 'p95' : 'NULL AS p95';
  const bggDeltaExpr = colNames.has('bgg_delta') ? 'bgg_delta' : 'NULL AS bgg_delta';

  const placeholders = keys.map(() => '?').join(',');
  const rows = v.parse(
    v.array(RawTargetCurveRowSchema),
    db
      .prepare(
        `
        SELECT
          config_key, players, target, n, is_opt,
          pm, se, ci90_lo, ci90_hi,
          turns, ${p95Expr}, sd_pct, skill, pacing, arc, fairness, loss_pct, p_ok, ${bggDeltaExpr}, joint_p
        FROM target_curves
        WHERE config_key IN (${placeholders})
        ORDER BY config_key, players, target
        `,
      )
      .all(...keys),
  );
  for (const r of rows) {
    const pt: TargetCurvePoint = {
      players: r.players,
      target: r.target,
      n: r.n,
      isOpt: r.is_opt !== 0,
      pm: r.pm,
      se: r.se,
      ci90Lo: r.ci90_lo,
      ci90Hi: r.ci90_hi,
      turns: r.turns,
      ...(typeof r.p95 === 'number' ? { p95: r.p95 } : {}),
      sdPct: r.sd_pct,
      skill: r.skill,
      pacing: r.pacing,
      arc: r.arc,
      fairness: r.fairness,
      lossPct: r.loss_pct,
      pOk: r.p_ok,
      ...(typeof r.bgg_delta === 'number' ? { bggDelta: r.bgg_delta } : {}),
      jointP: r.joint_p,
    };
    const arr = byKey.get(r.config_key);
    if (arr) arr.push(pt);
    else byKey.set(r.config_key, [pt]);
  }
  return byKey;
}

function attachTargetCurvesToDetail(
  detail: JointConfigDetail,
  curvesFromDb: readonly TargetCurvePoint[] | undefined,
  snap: LoadedV9SqliteSnapshot,
): JointConfigDetail {
  if (curvesFromDb && curvesFromDb.length > 0) {
    return { ...detail, targetCurves: curvesFromDb };
  }
  if (!detail.targetCurves && snap.surrogateCtx && snap.surrogateCtx.featurePlan.version === 2) {
    const parsed = parseConfigKey(detail.key, snap.activeSweepConfig);
    if (parsed) {
      const synth = synthesizeTargetCurvesAndOpt(parsed.axes, snap.surrogateCtx, detail.key);
      return {
        ...detail,
        targetOpt: detail.targetOpt ?? synth.targetOpt,
        targetCurves: synth.targetCurves,
      };
    }
  }
  return detail;
}

export function getV9SqlitePath(): string | null {
  return safeResolve(getDataDir(), V9_SQLITE_FILENAME);
}

export function loadV9SqliteSnapshot(dbPathOverride?: string): LoadedV9SqliteSnapshot | null {
  const dbPath = dbPathOverride ?? getV9SqlitePath();
  if (!dbPath) return null;

  const opened = openReaderDb(dbPath);
  if (!opened) return null;
  const { db, ino } = opened;

  // Ultra-fast PK check (< 0.03 ms) against publishSeq instead of mtimeMs (WAL writes to -wal).
  let publishSeq = '0';
  try {
    const rawSeq = db.prepare(`SELECT value FROM meta WHERE key = 'publishSeq'`).get();
    const parsedSeq = v.safeParse(SeqRowSchema, rawSeq);
    publishSeq = parsedSeq.success ? parsedSeq.output.value : '0';
  } catch {
    return null;
  }

  if (
    cachedSnapshot &&
    cachedSnapshot.dbPath === dbPath &&
    cachedSnapshot.dbIno === ino &&
    cachedSnapshot.publishSeq === publishSeq
  ) {
    return cachedSnapshot;
  }

  // Atomic MVCC read snapshot across meta + configs + surrogate_models
  db.exec('BEGIN DEFERRED');
  let metaRows: v.InferOutput<typeof MetaRowSchema>[] = [];
  let summaryRows: RawSummaryRow[] = [];
  let surrogateRows: RawSurrogateRow[] = [];
  let hasTargetCurvesTable = false;
  let totalCoherentConfigs = 0;
  let totalPassingConfigs = 0;
  try {
    metaRows = v.parse(v.array(MetaRowSchema), db.prepare(`SELECT key, value FROM meta`).all());
    const rawCountRow = db
      .prepare(
        `SELECT COUNT(*) AS coh, COALESCE(SUM(CASE WHEN ok_all = 1 THEN 1 ELSE 0 END), 0) AS pass FROM configs WHERE coherent = 1`,
      )
      .get();
    const parsedCounts = v.safeParse(CountRowSchema, rawCountRow);
    if (parsedCounts.success) {
      totalCoherentConfigs = parsedCounts.output.coh;
      totalPassingConfigs = parsedCounts.output.pass;
    }
    hasTargetCurvesTable = Boolean(
      db
        .prepare(
          `SELECT 1 AS present FROM sqlite_master WHERE type = 'table' AND name = 'target_curves'`,
        )
        .get(),
    );

    // Use covering index idx_configs_source_joint5 (source, joint_score_5p DESC) instead of a
    // full-table sort across 16k+ rows with detail_json:
    // 1) All joint_pareto_std = 1 rows
    // 2) Top measured rows ordered by joint_score_5p DESC (uses idx_configs_source_joint5)
    // 3) Top surrogate rows only if measured count is below MAX_UI_SUMMARY_RECORDS
    const paretoRows = v.parse(
      v.array(RawSummaryRowSchema),
      db
        .prepare(
          `
          SELECT
            key, id, label, coherent, ok_all, joint_pareto_std,
            joint_score, joint_score_5p,
            tags_json, axes_json, ai_json, audience_summary_json, bayes_json
          FROM configs
          WHERE joint_pareto_std = 1
          `,
        )
        .all(),
    );
    const measuredRows = v.parse(
      v.array(RawSummaryRowSchema),
      db
        .prepare(
          `
          SELECT
            key, id, label, coherent, ok_all, joint_pareto_std,
            joint_score, joint_score_5p,
            tags_json, axes_json, ai_json, audience_summary_json, bayes_json
          FROM configs
          WHERE source = 'measured'
          ORDER BY joint_score_5p DESC
          LIMIT ?
          `,
        )
        .all(MAX_UI_SUMMARY_RECORDS),
    );
    const seenRowKeys = new Set<string>();
    const combined: RawSummaryRow[] = [];
    for (const r of paretoRows) {
      if (!seenRowKeys.has(r.key)) {
        seenRowKeys.add(r.key);
        combined.push(r);
      }
    }
    for (const r of measuredRows) {
      if (combined.length >= MAX_UI_SUMMARY_RECORDS) break;
      if (!seenRowKeys.has(r.key)) {
        seenRowKeys.add(r.key);
        combined.push(r);
      }
    }
    if (combined.length < MAX_UI_SUMMARY_RECORDS) {
      const remaining = MAX_UI_SUMMARY_RECORDS - combined.length;
      const surrRows = v.parse(
        v.array(RawSummaryRowSchema),
        db
          .prepare(
            `
            SELECT
              key, id, label, coherent, ok_all, joint_pareto_std,
              joint_score, joint_score_5p,
              tags_json, axes_json, ai_json, audience_summary_json, bayes_json
            FROM configs
            WHERE source != 'measured'
            ORDER BY joint_score_5p DESC
            LIMIT ?
            `,
          )
          .all(remaining),
      );
      for (const r of surrRows) {
        if (!seenRowKeys.has(r.key)) {
          seenRowKeys.add(r.key);
          combined.push(r);
        }
      }
    }
    summaryRows = combined;

    surrogateRows = v.parse(
      v.array(RawSurrogateRowSchema),
      db
        .prepare(
          `
          SELECT players, metric, dim, n_obs, tau2, grand_mean, beta_f32, cov_upper_f32
          FROM surrogate_models
          `,
        )
        .all(),
    );

    db.exec('COMMIT');
  } catch (err) {
    try {
      db.exec('ROLLBACK');
    } catch {
      // ignore rollback error
    }
    throw err;
  }

  const meta = new Map(metaRows.map((r) => [r.key, r.value]));

  // Parse rows incrementally without running 5-head GBDT CQR inference on all 5,000 rows:
  // CQR enrichment is applied lazily only to the bounded UI subset (~800 records) and on-demand neighbors.
  const summaryRecords: JointRecord[] = [];
  const liveKeys = new Set<string>();
  let skippedInvalidRows = 0;
  for (const row of summaryRows) {
    liveKeys.add(row.key);
    const sig = `${row.coherent}|${row.ok_all}|${row.joint_pareto_std}|${row.joint_score}|${row.joint_score_5p}|${row.tags_json}|${row.ai_json}|${row.audience_summary_json}|${row.bayes_json}`;
    const hit = parsedRowCache.get(row.key);
    if (hit && hit.sig === sig) {
      summaryRecords.push(hit.rec);
      continue;
    }
    const parsed = tryParseSummaryRow(row);
    if (!parsed) {
      skippedInvalidRows += 1;
      continue;
    }
    parsedRowCache.set(row.key, { sig, rec: parsed });
    summaryRecords.push(parsed);
  }
  if (skippedInvalidRows > 0) {
    console.warn(
      `[v9SqliteLoader] Skipped ${String(skippedInvalidRows)} legacy SQLite rows with pruned/invalid axis values.`,
    );
  }
  if (parsedRowCache.size > MAX_UI_SUMMARY_RECORDS * 2) {
    for (const k of parsedRowCache.keys()) {
      if (!liveKeys.has(k)) parsedRowCache.delete(k);
    }
  }
  const byKey = new Map(summaryRecords.map((r) => [r.key, r]));

  const bayesianRunRaw = meta.get('bayesianRunJson');
  const bayesianRun = bayesianRunRaw
    ? v.parse(BayesianRunSchema, JSON.parse(bayesianRunRaw))
    : undefined;

  const activeSweepRaw = meta.get('activeSweepConfigJson');
  let activeSweepConfig: SweepConfig | null = null;
  if (activeSweepRaw) {
    try {
      const parsedSweep = v.safeParse(SweepConfigSchema, JSON.parse(activeSweepRaw));
      if (parsedSweep.success) {
        activeSweepConfig = parsedSweep.output;
      } else {
        console.warn('[v9SqliteLoader] Failed to parse activeSweepConfigJson:', parsedSweep.issues);
      }
    } catch (err) {
      console.warn('[v9SqliteLoader] Invalid activeSweepConfigJson JSON:', err);
    }
  }

  let surrogateCtx: SurrogateContext | null = null;
  const featurePlanRaw = meta.get('featurePlanJson');
  if (featurePlanRaw && surrogateRows.length > 0) {
    try {
      const featurePlan: FeaturePlanSpec = v.parse(FeaturePlanSchema, JSON.parse(featurePlanRaw));
      const bggGradRaw = meta.get('bggGradByPJson');
      const bggGradByP: Record<number, Record<BggGradMetric, number>> = {};
      if (bggGradRaw) {
        const parsedGrad = v.safeParse(BggGradByPJsonSchema, JSON.parse(bggGradRaw));
        if (parsedGrad.success) {
          for (const [k, val] of Object.entries(parsedGrad.output)) {
            const pNum = Number(k);
            if (Number.isFinite(pNum)) bggGradByP[pNum] = val;
          }
        } else {
          console.warn('[v9SqliteLoader] Failed to parse bggGradByPJson:', parsedGrad.issues);
        }
      }
      const cohortIdsRaw = meta.get('cohortIdsJson');
      const cohortIds = cohortIdsRaw ? v.parse(v.array(v.string()), JSON.parse(cohortIdsRaw)) : [];

      const models = new Map<string, SurrogateModelEntry>();
      for (const s of surrogateRows) {
        models.set(modelMapKey(s.players, s.metric), {
          players: s.players,
          metric: s.metric,
          dim: s.dim,
          nObs: s.n_obs,
          tau2: s.tau2,
          grandMean: s.grand_mean,
          beta: unpackFloat32Blob(s.beta_f32),
          covUpper: s.cov_upper_f32 ? unpackFloat32Blob(s.cov_upper_f32) : null,
        });
      }
      surrogateCtx = {
        featurePlan,
        models,
        bggGradByP,
        cohortIds,
        activeSweepConfig,
      };
    } catch (err) {
      console.warn('[v9SqliteLoader] Failed to hydrate surrogate context:', err);
      surrogateCtx = null;
    }
  }

  const totalCartesian = Number(meta.get('totalCartesianConfigs') ?? summaryRecords.length);
  const stdPassing = Number(meta.get('standardPlayCoherentPassing') ?? 0);
  const { size, mtimeIso } = getDbSizeAndMtime(dbPath);

  const dataset: JointDataset = {
    schemaVersion: Number(meta.get('schemaVersion') ?? 3),
    epoch: meta.get('epoch') ?? 'v9-bayesian',
    model: meta.get('model') ?? 'alphazero-generalist-v9.laz',
    generatedAt: meta.get('generatedAt') ?? mtimeIso,
    totalConfigs: Number.isFinite(totalCartesian) ? totalCartesian : summaryRecords.length,
    standardPlayCoherentPassing: Number.isFinite(stdPassing) ? stdPassing : 0,
    bayesianRun,
    records: summaryRecords,
  };

  const cqrModelFingerprint =
    meta.get('cqrModelFingerprint') ?? meta.get('cqrFeatureSpecHash') ?? null;

  cachedSnapshot = {
    publishSeq,
    dbPath,
    dbIno: ino,
    dataset,
    summaryRecords,
    byKey,
    surrogateCtx,
    activeSweepConfig,
    hasTargetCurvesTable,
    cqrModelFingerprint,
    totalCoherentConfigs,
    totalPassingConfigs,
    mtimeIso,
    size,
  };
  return cachedSnapshot;
}

function queryRowsByKeys(
  db: DatabaseSync,
  keys: readonly string[],
  includeDetail: boolean,
): RawSummaryRow[] {
  if (keys.length === 0) return [];
  const placeholders = keys.map(() => '?').join(',');
  const detailCol = includeDetail ? ', detail_json' : '';
  const sql = `
    SELECT
      key, id, label, coherent, ok_all, joint_pareto_std,
      joint_score, joint_score_5p,
      tags_json, axes_json, ai_json, audience_summary_json, bayes_json${detailCol}
    FROM configs
    WHERE key IN (${placeholders})
  `;
  return v.parse(v.array(RawSummaryRowSchema), db.prepare(sql).all(...keys));
}

/**
 * Reads `detail_json` for materialized keys from SQLite, and synthesizes any
 * unmaterialized key on demand via the persisted ridge surrogate models.
 */
export function fetchV9SqliteConfigDetails(
  keys: readonly string[],
  dbPathOverride?: string,
): Record<string, JointConfigDetail> {
  const snap = loadV9SqliteSnapshot(dbPathOverride);
  if (!snap || keys.length === 0) return {};
  const opened = openReaderDb(snap.dbPath);
  if (!opened) return {};

  const uniqueKeys = [...new Set(keys.filter((k) => k.length > 0))].slice(0, 32);
  if (uniqueKeys.length === 0) return {};

  const out: Record<string, JointConfigDetail> = {};
  const placeholders = uniqueKeys.map(() => '?').join(',');
  const rows = v.parse(
    v.array(DetailRowSchema),
    opened.db
      .prepare(`SELECT key, detail_json FROM configs WHERE key IN (${placeholders})`)
      .all(...uniqueKeys),
  );

  const curvesByKey = snap.hasTargetCurvesTable
    ? queryTargetCurvesByKeys(opened.db, uniqueKeys)
    : new Map<string, TargetCurvePoint[]>();

  for (const r of rows) {
    const parsed = parseDetailJson(r.key, r.detail_json);
    if (parsed) {
      out[r.key] = attachTargetCurvesToDetail(parsed, curvesByKey.get(r.key), snap);
    }
  }

  if (snap.surrogateCtx) {
    for (const k of uniqueKeys) {
      if (out[k]) continue;
      const scored = scoreConfigOnDemand(k, snap.surrogateCtx);
      if (scored) {
        out[k] = attachTargetCurvesToDetail(scored.detail, curvesByKey.get(k), snap);
      }
    }
  }

  return out;
}

/**
 * Fetches focus keys + all active-sweep 1-edit neighbors from SQLite (`configs`),
 * synthesizing any unmaterialized neighbors on demand via `onDemandSurrogate` in `< 3 ms`.
 */
export function fetchV9SqliteTunerNeighborhood(
  focusKeys: readonly string[],
  dbPathOverride?: string,
): {
  readonly records: JointRecord[];
  readonly details: Record<string, JointConfigDetail>;
} {
  const snap = loadV9SqliteSnapshot(dbPathOverride);
  if (!snap) return { records: [], details: {} };
  const opened = openReaderDb(snap.dbPath);
  if (!opened) return { records: [], details: {} };

  const cleanFocus = [...new Set(focusKeys.filter((k) => k.length > 0))].slice(0, 4);
  if (cleanFocus.length === 0) return { records: [], details: {} };

  const wantedSet = new Set<string>();
  for (const fk of cleanFocus) {
    wantedSet.add(fk);
    for (const nk of enumerateActiveOneEditKeys(fk, snap.activeSweepConfig)) {
      wantedSet.add(nk);
    }
  }
  const wantedKeys = [...wantedSet].slice(0, 160);
  const focusSet = new Set(cleanFocus);

  const rows = queryRowsByKeys(opened.db, wantedKeys, true);
  const curvesByKey = snap.hasTargetCurvesTable
    ? queryTargetCurvesByKeys(opened.db, cleanFocus)
    : new Map<string, TargetCurvePoint[]>();
  const cqrModel = getLoadedCqrRuntimeModel();
  const activeFingerprint = cqrModel ? computeCqrModelFingerprint(cqrModel) : null;
  const canTrustPersistedCqr =
    activeFingerprint !== null &&
    (snap.cqrModelFingerprint === activeFingerprint ||
      snap.cqrModelFingerprint === cqrModel?.featureSpecHash);
  const records: JointRecord[] = [];
  const details: Record<string, JointConfigDetail> = {};
  const foundKeys = new Set<string>();

  for (const row of rows) {
    const parsed = tryParseSummaryRow(row);
    if (!parsed) continue;
    foundKeys.add(row.key);
    const hasCompleteCqr =
      parsed.audience.cqrBgg !== undefined &&
      parsed.audience.cqr80 !== undefined &&
      parsed.audience.cqr90 !== undefined &&
      parsed.audience.probBgg750 !== undefined &&
      parsed.audience.probBgg785 !== undefined;
    records.push(
      canTrustPersistedCqr && hasCompleteCqr ? parsed : enrichRecordWithCqr(parsed, cqrModel),
    );
    if (focusSet.has(row.key) && row.detail_json) {
      const det = parseDetailJson(row.key, row.detail_json);
      if (det) details[row.key] = attachTargetCurvesToDetail(det, curvesByKey.get(row.key), snap);
    }
  }

  if (snap.surrogateCtx) {
    for (const k of wantedKeys) {
      if (foundKeys.has(k)) continue;
      const scored = scoreConfigOnDemand(k, snap.surrogateCtx);
      if (!scored) continue;
      records.push(enrichRecordWithCqr(scored.record, cqrModel));
      if (focusSet.has(k)) {
        details[k] = attachTargetCurvesToDetail(scored.detail, curvesByKey.get(k), snap);
      }
    }
  }

  return { records, details };
}
