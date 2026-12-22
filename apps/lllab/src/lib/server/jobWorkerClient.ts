import 'server-only';
import { spawn } from 'node:child_process';
import { closeSync, existsSync, mkdirSync, openSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import type {
  EvaluateCustomRoleJob,
  EvaluateCustomRolePayload,
  GenerateRoleIdeasJob,
  RoleJob,
  RoleJobsSnapshot,
} from '~/lib/domain/jobs';
import { getAudienceWorktreeDir, getDataDir } from './dataRoot';
import { getJobArtifactsDir, getJobsDbPath, openJobStore } from './jobStore';

const thisDir = path.dirname(fileURLToPath(import.meta.url));

function resolveWorkerScript(): { workerScript: string; lllabRoot: string; repoRoot: string } {
  const candidates = [
    path.resolve(thisDir, '../../../scripts/job-worker.ts'),
    path.resolve(process.cwd(), 'scripts/job-worker.ts'),
    path.resolve(process.cwd(), 'apps/lllab/scripts/job-worker.ts'),
  ];
  for (const workerScript of candidates) {
    if (existsSync(workerScript)) {
      const lllabRoot = path.resolve(path.dirname(workerScript), '..');
      const repoRoot = path.resolve(lllabRoot, '../..');
      return { workerScript, lllabRoot, repoRoot };
    }
  }
  const fallbackRoot = path.resolve(thisDir, '../../..');
  return {
    workerScript: path.join(fallbackRoot, 'scripts', 'job-worker.ts'),
    lllabRoot: fallbackRoot,
    repoRoot: path.resolve(fallbackRoot, '../..'),
  };
}

function resolveTsxBin(repoRoot: string, lllabRoot: string, audienceWorktree: string): string {
  const candidates = [
    path.join(repoRoot, 'node_modules', '.bin', 'tsx'),
    path.join(lllabRoot, 'node_modules', '.bin', 'tsx'),
    path.join(audienceWorktree, 'node_modules', '.bin', 'tsx'),
  ];
  for (const candidate of candidates) {
    if (existsSync(candidate)) return candidate;
  }
  return 'tsx';
}

export function ensureJobWorkerRunning(): boolean {
  const dataDir = getDataDir();
  const audienceWorktree = getAudienceWorktreeDir();
  const dbPath = getJobsDbPath(dataDir);
  const store = openJobStore(dbPath);
  try {
    const status = store.getWorkerStatus();
    if (status.alive) return true;
  } finally {
    store.close();
  }

  const { workerScript, lllabRoot, repoRoot } = resolveWorkerScript();
  if (!existsSync(workerScript)) {
    throw new Error(`Job worker script missing at ${workerScript}`);
  }

  const logPath = path.join(dataDir, 'lllab-worker.log');
  mkdirSync(path.dirname(logPath), { recursive: true });
  const logFd = openSync(logPath, 'a');
  try {
    const tsxBin = resolveTsxBin(repoRoot, lllabRoot, audienceWorktree);
    const child = spawn(tsxBin, [workerScript], {
      cwd: lllabRoot,
      detached: true,
      stdio: ['ignore', logFd, logFd],
      env: {
        ...process.env,
        LLLAB_DATA_DIR: dataDir,
        LLLAB_AUDIENCE_WORKTREE: audienceWorktree,
        LLLAB_WORKER_STDIO_IS_LOGFILE: '1',
      },
    });
    child.unref();
    return Boolean(child.pid);
  } finally {
    closeSync(logFd);
  }
}

export function listRoleJobsSnapshot(limit = 40): RoleJobsSnapshot {
  const dataDir = getDataDir();
  const store = openJobStore(getJobsDbPath(dataDir));
  try {
    const worker = store.getWorkerStatus();
    if (!worker.alive) {
      store.reconcileOrphanedJobs({ jobStatusDir: getJobArtifactsDir(dataDir) });
    }
    const jobs = store.listJobs(limit);
    return {
      worker: store.getWorkerStatus(),
      jobs,
    };
  } finally {
    store.close();
  }
}

export function enqueueCustomRoleEvaluationJob(input: EvaluateCustomRolePayload): {
  job: EvaluateCustomRoleJob;
  deduplicated: boolean;
} {
  const dataDir = getDataDir();
  const store = openJobStore(getJobsDbPath(dataDir));
  let res: { job: EvaluateCustomRoleJob; deduplicated: boolean };
  try {
    res = store.enqueueEvaluateCustomRole(input);
  } finally {
    store.close();
  }
  ensureJobWorkerRunning();
  return res;
}

export function enqueueQueuedRoleIdeasJob(input: {
  cardIds: readonly string[];
  ideasPerCard?: number;
  activeFlatNamesByCard?: Record<string, string>;
}): {
  job: GenerateRoleIdeasJob;
  deduplicated: boolean;
} {
  const dataDir = getDataDir();
  const store = openJobStore(getJobsDbPath(dataDir));
  let res: { job: GenerateRoleIdeasJob; deduplicated: boolean };
  try {
    res = store.enqueueGenerateRoleIdeas(input);
  } finally {
    store.close();
  }
  ensureJobWorkerRunning();
  return res;
}

export function cancelQueuedOrRunningRoleJob(jobId: string): RoleJob | null {
  const dataDir = getDataDir();
  const store = openJobStore(getJobsDbPath(dataDir));
  try {
    return store.cancelJob(jobId);
  } finally {
    store.close();
  }
}
