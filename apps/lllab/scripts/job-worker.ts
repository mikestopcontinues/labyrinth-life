#!/usr/bin/env -S npx tsx

import { spawn, type ChildProcess } from 'node:child_process';
import {
  appendFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  renameSync,
  writeFileSync,
} from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import * as v from 'valibot';
import {
  FormattedCustomRoleSchema,
  SavedCustomRoleOptionSchema,
  type EvaluateCustomRoleJob,
  type EvaluateCustomRoleResult,
  type GenerateRoleIdeasJob,
  type GenerateRoleIdeasResult,
  type RoleJob,
} from '../src/lib/domain/jobs';
import {
  getJobArtifactsDir,
  getJobsDbPath,
  isPidAlive,
  openJobStore,
  type JobStore,
} from '../src/lib/server/jobStore';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const lllabRoot = path.resolve(scriptDir, '..');
const repoRoot = path.resolve(lllabRoot, '../..');
const defaultDataDir = path.join(os.homedir(), '.local', 'share', 'lablife');

const dataDir = process.env.LABLIFE_DATA_DIR?.trim()
  ? path.resolve(process.env.LABLIFE_DATA_DIR.trim())
  : process.env.LLLAB_DATA_DIR?.trim()
    ? path.resolve(process.env.LLLAB_DATA_DIR.trim())
    : defaultDataDir;

const POLL_MS = 750;
const HEARTBEAT_MS = 3_000;
const EVAL_TIMEOUT_MS = 180_000;

const CustomRoleEvalOutputSchema = v.object({
  ok: v.optional(v.boolean()),
  error: v.optional(v.string()),
  elapsedMs: v.optional(v.number()),
  optionCountOnCard: v.optional(v.number()),
  formatted: v.optional(FormattedCustomRoleSchema),
  savedOption: v.optional(SavedCustomRoleOptionSchema),
});

const GeneratorStatusFileSchema = v.object({
  jobId: v.string(),
  state: v.picklist(['idle', 'running', 'succeeded', 'failed', 'cancelled']),
  phase: v.string(),
  phaseLabel: v.string(),
  completedUnits: v.number(),
  totalUnits: v.number(),
  cardsUpdated: v.optional(v.number()),
  ideasAddedTotal: v.optional(v.number()),
  addedByCard: v.optional(v.record(v.string(), v.number())),
  elapsedMs: v.optional(v.number()),
  error: v.optional(v.string()),
});

const workerLogPath = path.join(dataDir, 'lllab-worker.log');
const stdioIsLogFile = process.env.LLLAB_WORKER_STDIO_IS_LOGFILE === '1';
let stdoutBroken = false;

function isBrokenPipeError(err: unknown): boolean {
  if (!err || typeof err !== 'object' || !('code' in err)) return false;
  const code = (err as { code?: unknown }).code;
  return code === 'EPIPE' || code === 'ERR_STREAM_DESTROYED' || code === 'EOF';
}

process.stdout.on('error', (err) => {
  if (isBrokenPipeError(err)) {
    stdoutBroken = true;
    return;
  }
  throw err;
});

process.stderr.on('error', (err) => {
  if (isBrokenPipeError(err)) return;
  throw err;
});

function log(level: 'INFO' | 'WARN' | 'ERROR', msg: string): void {
  const ts = new Date().toISOString();
  const line = `[${ts}] [${level}] [pid=${process.pid}] ${msg}\n`;
  if (!stdioIsLogFile || stdoutBroken) {
    try {
      mkdirSync(path.dirname(workerLogPath), { recursive: true });
      appendFileSync(workerLogPath, line, 'utf8');
    } catch {
      // best-effort file logging
    }
  }
  if (!stdoutBroken) {
    try {
      process.stdout.write(line);
    } catch (err) {
      if (isBrokenPipeError(err)) {
        stdoutBroken = true;
      }
    }
  }
}

function writeJsonAtomicSync(targetPath: string, value: unknown): void {
  mkdirSync(path.dirname(targetPath), { recursive: true });
  const tmpPath = `${targetPath}.${process.pid}.${Date.now()}.tmp`;
  writeFileSync(tmpPath, `${JSON.stringify(value, null, 2)}\n`, 'utf8');
  renameSync(tmpPath, targetPath);
}

function resolveJuryInvocation(subArgs: readonly string[]): {
  readonly command: string;
  readonly args: readonly string[];
} {
  const configured = process.env.LABLIFE_JURY_BIN?.trim();
  const candidates = [
    ...(configured ? [path.resolve(configured)] : []),
    path.join(repoRoot, 'target', 'release', 'lablife-jury'),
    path.join(repoRoot, 'target', 'debug', 'lablife-jury'),
  ];
  for (const bin of candidates) {
    if (existsSync(bin)) {
      return { command: bin, args: subArgs };
    }
  }
  return {
    command: 'cargo',
    args: ['run', '--release', '--bin', 'lablife-jury', '--', ...subArgs],
  };
}

function runEvaluateCustomRoleJob(
  store: JobStore,
  job: EvaluateCustomRoleJob,
  onChild: (child: ChildProcess | null) => void,
): Promise<void> {
  return new Promise((resolve) => {
    const { command, args } = resolveJuryInvocation([
      'eval-role',
      '--card',
      job.payload.cardId,
      '--text',
      job.payload.customText,
    ]);
    const startedMs = Date.now();

    store.updateJobProgress(job.id, {
      phase: 'scoring',
      phaseLabel: `Evaluating custom text on ${job.payload.cardId} across 5 models…`,
      completedUnits: 0,
      totalUnits: 1,
    });

    const child = spawn(command, [...args], {
      cwd: repoRoot,
      env: {
        ...process.env,
        LABLIFE_DATA_DIR: dataDir,
        LLLAB_DATA_DIR: dataDir,
      },
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    onChild(child);

    let stdout = '';
    let stderr = '';
    let settled = false;

    child.stdout.on('data', (chunk: Buffer) => {
      stdout += chunk.toString('utf8');
    });
    child.stderr.on('data', (chunk: Buffer) => {
      stderr += chunk.toString('utf8');
    });

    const cancelWatcher = setInterval(() => {
      if (store.isJobCancelled(job.id)) {
        log('INFO', `Job ${job.id} cancelled; sending SIGTERM to child ${child.pid ?? '?'}`);
        try {
          child.kill('SIGTERM');
        } catch {
          // ignore
        }
      }
    }, 800);

    const timeoutHandle = setTimeout(() => {
      if (!settled) {
        log('WARN', `Job ${job.id} timed out after ${EVAL_TIMEOUT_MS}ms; terminating child.`);
        try {
          child.kill('SIGTERM');
        } catch {
          // ignore
        }
      }
    }, EVAL_TIMEOUT_MS);

    const finish = (code: number | null, signal: NodeJS.Signals | null) => {
      if (settled) return;
      settled = true;
      clearInterval(cancelWatcher);
      clearTimeout(timeoutHandle);
      onChild(null);

      if (store.isJobCancelled(job.id)) {
        log('INFO', `Job ${job.id} finished in cancelled state.`);
        resolve();
        return;
      }

      if (code !== 0) {
        const detail = (stderr || stdout || `Exited with code ${code ?? 'null'} (${signal ?? ''})`)
          .trim()
          .slice(-400);
        store.failJob(job.id, `Evaluation failed: ${detail}`);
        log('ERROR', `Job ${job.id} failed: ${detail}`);
        resolve();
        return;
      }

      try {
        const lines = stdout
          .split('\n')
          .map((l) => l.trim())
          .filter((l) => l.startsWith('{'));
        const jsonLine = lines.at(-1);
        if (!jsonLine) {
          throw new Error(
            `Evaluator returned no JSON output.${stderr ? ` ${stderr.trim().slice(-240)}` : ''}`,
          );
        }
        const parsed = v.parse(CustomRoleEvalOutputSchema, JSON.parse(jsonLine));
        if (!parsed.ok || !parsed.savedOption || !parsed.formatted) {
          throw new Error(parsed.error ?? 'Evaluator returned an invalid payload.');
        }

        const result: EvaluateCustomRoleResult = {
          cardId: job.payload.cardId,
          savedOption: parsed.savedOption,
          formatted: parsed.formatted,
          elapsedMs: parsed.elapsedMs ?? Date.now() - startedMs,
          optionCountOnCard: parsed.optionCountOnCard ?? 0,
        };
        store.completeJob(job.id, result);
        log(
          'INFO',
          `Job ${job.id} succeeded (${job.payload.cardId}, opt #${result.savedOption.optionNumber}, ${result.elapsedMs}ms).`,
        );
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        store.failJob(job.id, msg);
        log('ERROR', `Job ${job.id} parse failed: ${msg}`);
      }
      resolve();
    };

    child.on('error', (err) => {
      if (settled) return;
      settled = true;
      clearInterval(cancelWatcher);
      clearTimeout(timeoutHandle);
      onChild(null);
      store.failJob(job.id, `Failed to start evaluator: ${err.message}`);
      log('ERROR', `Job ${job.id} spawn error: ${err.message}`);
      resolve();
    });

    child.on('close', finish);
  });
}

function runGenerateRoleIdeasJob(
  store: JobStore,
  job: GenerateRoleIdeasJob,
  onChild: (child: ChildProcess | null) => void,
): Promise<void> {
  return new Promise((resolve) => {
    const artifactsDir = getJobArtifactsDir(dataDir);
    const requestPath = path.join(artifactsDir, `${job.id}-request.json`);
    const statusPath = path.join(artifactsDir, `${job.id}-status.json`);
    const { command, args } = resolveJuryInvocation([
      'gen-roles',
      '--request',
      requestPath,
      '--status',
      statusPath,
    ]);
    const startedMs = Date.now();

    writeJsonAtomicSync(requestPath, {
      jobId: job.id,
      cardIds: job.payload.cardIds,
      ideasPerCard: job.payload.ideasPerCard,
      activeFlatNamesByCard: job.payload.activeFlatNamesByCard ?? {},
    });

    store.updateJobProgress(job.id, {
      phase: 'starting',
      phaseLabel: `Starting 4-writer brainstorm for ${job.payload.cardIds.length} queued card${job.payload.cardIds.length === 1 ? '' : 's'}…`,
      completedUnits: 0,
      totalUnits: 10,
    });

    const child = spawn(command, [...args], {
      cwd: repoRoot,
      env: {
        ...process.env,
        LABLIFE_DATA_DIR: dataDir,
        LLLAB_DATA_DIR: dataDir,
      },
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    onChild(child);

    let stderr = '';
    let settled = false;

    child.stderr.on('data', (chunk: Buffer) => {
      stderr += chunk.toString('utf8');
      if (stderr.length > 8_000) stderr = stderr.slice(-4_000);
    });

    const readStatusFile = () => {
      if (!existsSync(statusPath)) return null;
      try {
        const parsed = v.safeParse(
          GeneratorStatusFileSchema,
          JSON.parse(readFileSync(statusPath, 'utf8')),
        );
        return parsed.success && parsed.output.jobId === job.id ? parsed.output : null;
      } catch {
        return null;
      }
    };

    const syncTimer = setInterval(() => {
      if (store.isJobCancelled(job.id)) {
        log('INFO', `Job ${job.id} cancelled; signalling generator child ${child.pid ?? '?'}`);
        try {
          writeJsonAtomicSync(statusPath, {
            jobId: job.id,
            state: 'cancelled',
            phase: 'done',
            phaseLabel: 'Generation cancelled.',
            completedUnits: 0,
            totalUnits: 1,
          });
        } catch {
          // ignore
        }
        try {
          child.kill('SIGTERM');
        } catch {
          // ignore
        }
        return;
      }

      const st = readStatusFile();
      if (st && st.state === 'running') {
        store.updateJobProgress(job.id, {
          phase: st.phase,
          phaseLabel: st.phaseLabel,
          completedUnits: st.completedUnits,
          totalUnits: st.totalUnits,
        });
      }
    }, 1_000);

    const finish = (code: number | null, signal: NodeJS.Signals | null) => {
      if (settled) return;
      settled = true;
      clearInterval(syncTimer);
      onChild(null);

      if (store.isJobCancelled(job.id)) {
        log('INFO', `Job ${job.id} ended cancelled.`);
        resolve();
        return;
      }

      const st = readStatusFile();
      if (st && st.state === 'succeeded') {
        const result: GenerateRoleIdeasResult = {
          cardsUpdated: st.cardsUpdated ?? job.payload.cardIds.length,
          ideasAddedTotal: st.ideasAddedTotal ?? 0,
          addedByCard: st.addedByCard,
          elapsedMs: st.elapsedMs ?? Date.now() - startedMs,
        };
        store.completeJob(job.id, result);
        log(
          'INFO',
          `Job ${job.id} succeeded (${result.ideasAddedTotal} ideas across ${result.cardsUpdated} cards).`,
        );
        resolve();
        return;
      }

      if (st && st.state === 'cancelled') {
        store.cancelJob(job.id);
        resolve();
        return;
      }

      const errMsg =
        st?.error ??
        (stderr.trim().slice(-400) ||
          `Generator exited with code ${code ?? 'null'} (${signal ?? ''})`);
      store.failJob(job.id, errMsg);
      log('ERROR', `Job ${job.id} failed: ${errMsg}`);
      resolve();
    };

    child.on('error', (err) => {
      if (settled) return;
      settled = true;
      clearInterval(syncTimer);
      onChild(null);
      store.failJob(job.id, `Failed to start idea generator: ${err.message}`);
      log('ERROR', `Job ${job.id} spawn error: ${err.message}`);
      resolve();
    });

    child.on('close', finish);
  });
}

async function main(): Promise<void> {
  // Ignore terminal hangups so the worker survives dev-server/shell restarts cleanly.
  process.on('SIGHUP', () => {});

  const dbPath = getJobsDbPath(dataDir);
  const store = openJobStore(dbPath);
  const startedAt = new Date().toISOString();

  // Single-instance guard: exit quietly if another live worker already owns the heartbeat.
  const existingWorker = store.getWorkerStatus();
  if (
    existingWorker.alive &&
    existingWorker.pid !== null &&
    existingWorker.pid !== process.pid &&
    isPidAlive(existingWorker.pid)
  ) {
    log('INFO', `Another live worker (pid=${existingWorker.pid}) is active; exiting duplicate.`);
    store.close();
    return;
  }

  let currentJobId: string | null = null;
  let activeChild: ChildProcess | null = null;
  let shuttingDown = false;

  const touchHeartbeat = () => {
    try {
      store.upsertWorkerHeartbeat(process.pid, startedAt, currentJobId);
    } catch (err) {
      log('WARN', `Heartbeat write failed: ${err instanceof Error ? err.message : String(err)}`);
    }
  };

  touchHeartbeat();
  const recovered = store.reconcileOrphanedJobs({
    currentWorkerPid: process.pid,
    jobStatusDir: getJobArtifactsDir(dataDir),
  });
  log('INFO', `LLLab job worker started (db=${dbPath}, recoveredOrphans=${recovered}).`);

  const heartbeatTimer = setInterval(touchHeartbeat, HEARTBEAT_MS);

  const runOnce = process.argv.includes('--once');

  const cleanupAndExit = () => {
    clearInterval(heartbeatTimer);
    store.close();
    log('INFO', 'LLLab job worker stopped cleanly.');
  };

  let pollTimer: ReturnType<typeof setTimeout> | null = null;
  let busy = false;

  const scheduleNext = (delayMs: number) => {
    if (shuttingDown) {
      if (!busy) cleanupAndExit();
      return;
    }
    pollTimer = setTimeout(() => {
      pollTimer = null;
      void tick();
    }, delayMs);
  };

  const tick = async () => {
    if (shuttingDown || busy) return;
    const job: RoleJob | null = store.claimNextJob(process.pid);
    if (!job) {
      if (runOnce) {
        cleanupAndExit();
        return;
      }
      scheduleNext(POLL_MS);
      return;
    }

    busy = true;
    currentJobId = job.id;
    touchHeartbeat();
    log('INFO', `Claimed job ${job.id} (kind=${job.kind})`);

    try {
      if (job.kind === 'evaluate_custom_role') {
        await runEvaluateCustomRoleJob(store, job, (child) => {
          activeChild = child;
        });
      } else {
        await runGenerateRoleIdeasJob(store, job, (child) => {
          activeChild = child;
        });
      }
    } finally {
      currentJobId = null;
      busy = false;
      touchHeartbeat();
    }

    if (runOnce || shuttingDown) {
      cleanupAndExit();
      return;
    }
    scheduleNext(50);
  };

  const requestShutdownNow = (sig: NodeJS.Signals) => {
    if (shuttingDown) return;
    shuttingDown = true;
    log('INFO', `Received ${sig}; shutting down worker gracefully.`);
    if (pollTimer) {
      clearTimeout(pollTimer);
      pollTimer = null;
    }
    if (activeChild && !activeChild.killed) {
      try {
        activeChild.kill('SIGTERM');
      } catch {
        // ignore
      }
    } else if (!busy) {
      cleanupAndExit();
    }
  };
  process.on('SIGTERM', () => requestShutdownNow('SIGTERM'));
  process.on('SIGINT', () => requestShutdownNow('SIGINT'));

  void tick();
}

void main();
