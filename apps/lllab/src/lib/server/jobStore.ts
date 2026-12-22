import { randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import * as v from 'valibot';
import {
  EvaluateCustomRolePayloadSchema,
  EvaluateCustomRoleResultSchema,
  GenerateRoleIdeasPayloadSchema,
  GenerateRoleIdeasResultSchema,
  RoleJobProgressSchema,
  RoleJobStatusSchema,
  type EvaluateCustomRoleJob,
  type EvaluateCustomRolePayload,
  type EvaluateCustomRoleResult,
  type GenerateRoleIdeasJob,
  type GenerateRoleIdeasResult,
  type RoleJob,
  type RoleJobProgress,
  type RoleJobStatus,
  type WorkerStatus,
} from '../domain/jobs';

export const JOBS_SQLITE_FILENAME = 'lllab-jobs.sqlite';
export const PRIORITY_EVALUATE_CUSTOM = 10;
export const PRIORITY_GENERATE_IDEAS = 0;

const RawJobRowSchema = v.object({
  id: v.string(),
  kind: v.picklist(['evaluate_custom_role', 'generate_role_ideas']),
  status: RoleJobStatusSchema,
  priority: v.number(),
  dedupe_key: v.nullable(v.string()),
  payload_json: v.string(),
  progress_json: v.nullable(v.string()),
  result_json: v.nullable(v.string()),
  error: v.nullable(v.string()),
  worker_pid: v.nullable(v.number()),
  created_at: v.string(),
  started_at: v.nullable(v.string()),
  updated_at: v.string(),
  finished_at: v.nullable(v.string()),
});
type RawJobRow = v.InferOutput<typeof RawJobRowSchema>;

const WorkerHeartbeatRowSchema = v.object({
  pid: v.number(),
  started_at: v.string(),
  heartbeat_at: v.string(),
  current_job_id: v.nullable(v.string()),
});

const LegacyStatusFileSchema = v.object({
  jobId: v.string(),
  state: v.picklist(['idle', 'running', 'succeeded', 'failed', 'cancelled']),
  cardsUpdated: v.optional(v.number()),
  ideasAddedTotal: v.optional(v.number()),
  addedByCard: v.optional(v.record(v.string(), v.number())),
  elapsedMs: v.optional(v.number()),
  error: v.optional(v.string()),
  phaseLabel: v.optional(v.string()),
});

export function isPidAlive(pid: number): boolean {
  if (!Number.isInteger(pid) || pid <= 0) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (err) {
    return (
      err !== null &&
      typeof err === 'object' &&
      'code' in err &&
      (err as { code?: unknown }).code === 'EPERM'
    );
  }
}

function parseJsonSafe<T>(raw: string | null, schema: v.GenericSchema<unknown, T>): T | null {
  if (!raw) return null;
  try {
    const parsed = v.safeParse(schema, JSON.parse(raw));
    return parsed.success ? parsed.output : null;
  } catch {
    return null;
  }
}

function rowToRoleJob(row: RawJobRow): RoleJob | null {
  const progress = parseJsonSafe(row.progress_json, RoleJobProgressSchema);
  const base = {
    id: row.id,
    status: row.status,
    priority: row.priority,
    progress,
    error: row.error,
    workerPid: row.worker_pid,
    createdAt: row.created_at,
    startedAt: row.started_at,
    updatedAt: row.updated_at,
    finishedAt: row.finished_at,
  };

  if (row.kind === 'evaluate_custom_role') {
    const payload = parseJsonSafe(row.payload_json, EvaluateCustomRolePayloadSchema);
    if (!payload) return null;
    const result = parseJsonSafe(row.result_json, EvaluateCustomRoleResultSchema);
    return {
      ...base,
      kind: 'evaluate_custom_role',
      payload,
      result,
    } satisfies EvaluateCustomRoleJob;
  }

  const payload = parseJsonSafe(row.payload_json, GenerateRoleIdeasPayloadSchema);
  if (!payload) return null;
  const result = parseJsonSafe(row.result_json, GenerateRoleIdeasResultSchema);
  return {
    ...base,
    kind: 'generate_role_ideas',
    payload,
    result,
  } satisfies GenerateRoleIdeasJob;
}

function parseRow(raw: unknown): RoleJob | null {
  const parsed = v.safeParse(RawJobRowSchema, raw);
  if (!parsed.success) return null;
  return rowToRoleJob(parsed.output);
}

function ensureSchema(db: DatabaseSync): void {
  db.exec(`
    PRAGMA journal_mode = WAL;
    PRAGMA synchronous = NORMAL;
    PRAGMA busy_timeout = 5000;

    CREATE TABLE IF NOT EXISTS jobs (
      id TEXT PRIMARY KEY,
      kind TEXT NOT NULL,
      status TEXT NOT NULL,
      priority INTEGER NOT NULL DEFAULT 0,
      dedupe_key TEXT,
      payload_json TEXT NOT NULL,
      progress_json TEXT,
      result_json TEXT,
      error TEXT,
      worker_pid INTEGER,
      created_at TEXT NOT NULL,
      started_at TEXT,
      updated_at TEXT NOT NULL,
      finished_at TEXT
    );

    CREATE INDEX IF NOT EXISTS idx_jobs_status_priority_created
      ON jobs (status, priority DESC, created_at ASC);

    CREATE INDEX IF NOT EXISTS idx_jobs_dedupe_active
      ON jobs (dedupe_key, status);

    CREATE TABLE IF NOT EXISTS worker_heartbeat (
      id INTEGER PRIMARY KEY CHECK (id = 1),
      pid INTEGER NOT NULL,
      started_at TEXT NOT NULL,
      heartbeat_at TEXT NOT NULL,
      current_job_id TEXT
    );
  `);
}

export interface JobStore {
  readonly dbPath: string;
  close(): void;
  enqueueEvaluateCustomRole(input: EvaluateCustomRolePayload): {
    job: EvaluateCustomRoleJob;
    deduplicated: boolean;
  };
  enqueueGenerateRoleIdeas(input: {
    cardIds: readonly string[];
    ideasPerCard?: number;
    activeFlatNamesByCard?: Record<string, string>;
  }): { job: GenerateRoleIdeasJob; deduplicated: boolean };
  getJob(id: string): RoleJob | null;
  listJobs(limit?: number): RoleJob[];
  claimNextJob(workerPid: number): RoleJob | null;
  updateJobProgress(id: string, progress: RoleJobProgress): void;
  completeJob(id: string, result: EvaluateCustomRoleResult | GenerateRoleIdeasResult): void;
  failJob(id: string, errorMessage: string): void;
  cancelJob(id: string): RoleJob | null;
  isJobCancelled(id: string): boolean;
  upsertWorkerHeartbeat(pid: number, startedAt: string, currentJobId: string | null): void;
  getWorkerStatus(staleAfterMs?: number): WorkerStatus;
  reconcileOrphanedJobs(options?: { currentWorkerPid?: number; jobStatusDir?: string }): number;
}

export function openJobStore(dbPath: string): JobStore {
  mkdirSync(path.dirname(dbPath), { recursive: true });
  const db = new DatabaseSync(dbPath);
  ensureSchema(db);

  const selectByIdStmt = db.prepare('SELECT * FROM jobs WHERE id = ?');
  const selectActiveByDedupeStmt = db.prepare(
    "SELECT * FROM jobs WHERE dedupe_key = ? AND status IN ('queued', 'running') ORDER BY created_at DESC LIMIT 1",
  );
  const insertJobStmt = db.prepare(`
    INSERT INTO jobs (
      id, kind, status, priority, dedupe_key, payload_json, progress_json,
      result_json, error, worker_pid, created_at, started_at, updated_at, finished_at
    ) VALUES (?, ?, ?, ?, ?, ?, ?, NULL, NULL, NULL, ?, NULL, ?, NULL)
  `);
  const selectNextQueuedStmt = db.prepare(`
    SELECT * FROM jobs
    WHERE status = 'queued'
    ORDER BY priority DESC, created_at ASC
    LIMIT 1
  `);
  const markRunningStmt = db.prepare(`
    UPDATE jobs
    SET status = 'running', worker_pid = ?, started_at = ?, updated_at = ?
    WHERE id = ? AND status = 'queued'
  `);
  const updateProgressStmt = db.prepare(`
    UPDATE jobs
    SET progress_json = ?, updated_at = ?
    WHERE id = ? AND status = 'running'
  `);
  const completeJobStmt = db.prepare(`
    UPDATE jobs
    SET status = 'succeeded', result_json = ?, progress_json = ?, error = NULL, updated_at = ?, finished_at = ?
    WHERE id = ? AND status IN ('running', 'queued')
  `);
  const failJobStmt = db.prepare(`
    UPDATE jobs
    SET status = 'failed', error = ?, updated_at = ?, finished_at = ?
    WHERE id = ? AND status IN ('running', 'queued')
  `);
  const cancelJobStmt = db.prepare(`
    UPDATE jobs
    SET status = 'cancelled', updated_at = ?, finished_at = ?
    WHERE id = ? AND status IN ('queued', 'running')
  `);
  const selectStatusOnlyStmt = db.prepare('SELECT status FROM jobs WHERE id = ?');
  const listJobsStmt = db.prepare(`
    SELECT * FROM jobs
    ORDER BY
      CASE status
        WHEN 'running' THEN 0
        WHEN 'queued' THEN 1
        ELSE 2
      END ASC,
      CASE WHEN status IN ('running', 'queued') THEN -priority ELSE 0 END ASC,
      created_at DESC
    LIMIT ?
  `);
  const selectRunningJobsStmt = db.prepare("SELECT * FROM jobs WHERE status = 'running'");
  const upsertHeartbeatStmt = db.prepare(`
    INSERT INTO worker_heartbeat (id, pid, started_at, heartbeat_at, current_job_id)
    VALUES (1, ?, ?, ?, ?)
    ON CONFLICT(id) DO UPDATE SET
      pid = excluded.pid,
      started_at = excluded.started_at,
      heartbeat_at = excluded.heartbeat_at,
      current_job_id = excluded.current_job_id
  `);
  const selectHeartbeatStmt = db.prepare(
    'SELECT pid, started_at, heartbeat_at, current_job_id FROM worker_heartbeat WHERE id = 1',
  );

  function runImmediate<T>(fn: () => T): T {
    db.exec('BEGIN IMMEDIATE');
    try {
      const out = fn();
      db.exec('COMMIT');
      return out;
    } catch (err) {
      try {
        db.exec('ROLLBACK');
      } catch {
        // ignore rollback error
      }
      throw err;
    }
  }

  return {
    dbPath,

    close() {
      db.close();
    },

    enqueueEvaluateCustomRole(input) {
      const payload = v.parse(EvaluateCustomRolePayloadSchema, input);
      const dedupeKey = `eval:${payload.cardId}:${payload.customText.toLowerCase()}`;

      return runImmediate(() => {
        const existingRaw = selectActiveByDedupeStmt.get(dedupeKey);
        if (existingRaw) {
          const existing = parseRow(existingRaw);
          if (existing?.kind === 'evaluate_custom_role') {
            return { job: existing, deduplicated: true };
          }
        }

        const now = new Date().toISOString();
        const id = `eval-${Date.now()}-${randomUUID().slice(0, 6)}`;
        const progress: RoleJobProgress = {
          phase: 'queued',
          phaseLabel: `Queued custom evaluation for ${payload.cardId}`,
          completedUnits: 0,
          totalUnits: 1,
        };
        insertJobStmt.run(
          id,
          'evaluate_custom_role',
          'queued',
          PRIORITY_EVALUATE_CUSTOM,
          dedupeKey,
          JSON.stringify(payload),
          JSON.stringify(progress),
          now,
          now,
        );
        const created = parseRow(selectByIdStmt.get(id));
        if (created?.kind !== 'evaluate_custom_role') {
          throw new Error('Failed to load newly enqueued evaluate_custom_role job.');
        }
        return { job: created, deduplicated: false };
      });
    },

    enqueueGenerateRoleIdeas(input) {
      const uniqueIds = [...new Set(input.cardIds)];
      const payload = v.parse(GenerateRoleIdeasPayloadSchema, {
        cardIds: uniqueIds,
        ideasPerCard: input.ideasPerCard ?? 6,
        activeFlatNamesByCard: input.activeFlatNamesByCard,
      });
      const sortedIds = [...payload.cardIds].toSorted().join(',');
      const dedupeKey = `qgen:${payload.ideasPerCard}:${sortedIds}`;

      return runImmediate(() => {
        const existingRaw = selectActiveByDedupeStmt.get(dedupeKey);
        if (existingRaw) {
          const existing = parseRow(existingRaw);
          if (existing?.kind === 'generate_role_ideas') {
            return { job: existing, deduplicated: true };
          }
        }

        const now = new Date().toISOString();
        const id = `qgen-${Date.now()}-${randomUUID().slice(0, 6)}`;
        const count = payload.cardIds.length;
        const progress: RoleJobProgress = {
          phase: 'queued',
          phaseLabel: `Queued idea generation for ${count} card${count === 1 ? '' : 's'}`,
          completedUnits: 0,
          totalUnits: 10,
        };
        insertJobStmt.run(
          id,
          'generate_role_ideas',
          'queued',
          PRIORITY_GENERATE_IDEAS,
          dedupeKey,
          JSON.stringify(payload),
          JSON.stringify(progress),
          now,
          now,
        );
        const created = parseRow(selectByIdStmt.get(id));
        if (created?.kind !== 'generate_role_ideas') {
          throw new Error('Failed to load newly enqueued generate_role_ideas job.');
        }
        return { job: created, deduplicated: false };
      });
    },

    getJob(id) {
      return parseRow(selectByIdStmt.get(id));
    },

    listJobs(limit = 40) {
      const rows = listJobsStmt.all(limit);
      const out: RoleJob[] = [];
      for (const raw of rows) {
        const job = parseRow(raw);
        if (job) out.push(job);
      }
      return out;
    },

    claimNextJob(workerPid) {
      return runImmediate(() => {
        const nextRaw = selectNextQueuedStmt.get();
        if (!nextRaw) return null;
        const parsed = parseRow(nextRaw);
        if (!parsed) return null;
        const now = new Date().toISOString();
        markRunningStmt.run(workerPid, now, now, parsed.id);
        return parseRow(selectByIdStmt.get(parsed.id));
      });
    },

    updateJobProgress(id, progress) {
      const validated = v.parse(RoleJobProgressSchema, progress);
      updateProgressStmt.run(JSON.stringify(validated), new Date().toISOString(), id);
    },

    completeJob(id, result) {
      const now = new Date().toISOString();
      const current = parseRow(selectByIdStmt.get(id));
      const doneProgress: RoleJobProgress =
        current?.kind === 'generate_role_ideas' && 'ideasAddedTotal' in result
          ? {
              phase: 'done',
              phaseLabel: `Added ${result.ideasAddedTotal} idea${result.ideasAddedTotal === 1 ? '' : 's'} across ${result.cardsUpdated} card${result.cardsUpdated === 1 ? '' : 's'}.`,
              completedUnits: 1,
              totalUnits: 1,
            }
          : {
              phase: 'done',
              phaseLabel: 'Evaluated and saved to card.',
              completedUnits: 1,
              totalUnits: 1,
            };
      completeJobStmt.run(JSON.stringify(result), JSON.stringify(doneProgress), now, now, id);
    },

    failJob(id, errorMessage) {
      const now = new Date().toISOString();
      failJobStmt.run(errorMessage, now, now, id);
    },

    cancelJob(id) {
      return runImmediate(() => {
        const now = new Date().toISOString();
        cancelJobStmt.run(now, now, id);
        return parseRow(selectByIdStmt.get(id));
      });
    },

    isJobCancelled(id) {
      const raw = selectStatusOnlyStmt.get(id);
      if (!raw || typeof raw !== 'object' || !('status' in raw)) return false;
      return (raw as { status?: unknown }).status === 'cancelled';
    },

    upsertWorkerHeartbeat(pid, startedAt, currentJobId) {
      upsertHeartbeatStmt.run(pid, startedAt, new Date().toISOString(), currentJobId);
    },

    getWorkerStatus(staleAfterMs = 20_000) {
      const raw = selectHeartbeatStmt.get();
      const parsed = v.safeParse(WorkerHeartbeatRowSchema, raw);
      if (!parsed.success) {
        return {
          alive: false,
          pid: null,
          startedAt: null,
          heartbeatAt: null,
          currentJobId: null,
        };
      }
      const hb = parsed.output;
      const hbAgeMs = Date.now() - Date.parse(hb.heartbeat_at);
      const alive = isPidAlive(hb.pid) && (Number.isNaN(hbAgeMs) || hbAgeMs <= staleAfterMs);
      return {
        alive,
        pid: hb.pid,
        startedAt: hb.started_at,
        heartbeatAt: hb.heartbeat_at,
        currentJobId: alive ? hb.current_job_id : null,
      };
    },

    reconcileOrphanedJobs(options) {
      const currentWorkerPid = options?.currentWorkerPid;
      const jobStatusDir = options?.jobStatusDir;
      let recovered = 0;

      runImmediate(() => {
        const rows = selectRunningJobsStmt.all();
        const now = new Date().toISOString();
        for (const raw of rows) {
          const job = parseRow(raw);
          if (!job) continue;
          if (job.workerPid !== null) {
            if (currentWorkerPid !== undefined && job.workerPid === currentWorkerPid) {
              continue;
            }
            if (isPidAlive(job.workerPid)) {
              continue;
            }
          }

          // Check if a generate_role_ideas job actually finished on disk before its worker died.
          if (job.kind === 'generate_role_ideas' && jobStatusDir) {
            const statusFile = path.join(jobStatusDir, `${job.id}-status.json`);
            if (existsSync(statusFile)) {
              try {
                const parsedStatus = v.safeParse(
                  LegacyStatusFileSchema,
                  JSON.parse(readFileSync(statusFile, 'utf8')),
                );
                if (
                  parsedStatus.success &&
                  parsedStatus.output.jobId === job.id &&
                  parsedStatus.output.state === 'succeeded'
                ) {
                  const res: GenerateRoleIdeasResult = {
                    cardsUpdated: parsedStatus.output.cardsUpdated ?? job.payload.cardIds.length,
                    ideasAddedTotal: parsedStatus.output.ideasAddedTotal ?? 0,
                    addedByCard: parsedStatus.output.addedByCard,
                    elapsedMs: parsedStatus.output.elapsedMs,
                  };
                  const doneProg: RoleJobProgress = {
                    phase: 'done',
                    phaseLabel:
                      parsedStatus.output.phaseLabel ??
                      `Added ${res.ideasAddedTotal} ideas across ${res.cardsUpdated} cards.`,
                    completedUnits: 1,
                    totalUnits: 1,
                  };
                  completeJobStmt.run(
                    JSON.stringify(res),
                    JSON.stringify(doneProg),
                    now,
                    now,
                    job.id,
                  );
                  recovered++;
                  continue;
                }
              } catch {
                // Fall through to mark failed
              }
            }
          }

          failJobStmt.run(
            'Background worker stopped before this job completed. You can retry without affecting saved data.',
            now,
            now,
            job.id,
          );
          recovered++;
        }
      });

      return recovered;
    },
  };
}

export function getJobsDbPath(dataDir: string): string {
  return path.join(dataDir, JOBS_SQLITE_FILENAME);
}

export function getJobArtifactsDir(dataDir: string): string {
  return path.join(dataDir, 'audience', 'jobs');
}

export type { RoleJobStatus };
