import { spawn } from 'node:child_process';
import { existsSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, describe, expect, it } from 'vitest';
import { getJobArtifactsDir, getJobsDbPath, openJobStore } from './jobStore';

const tempDirs: string[] = [];

function makeTempDir(): string {
  const dir = mkdtempSync(path.join(os.tmpdir(), 'lllab-jobstore-'));
  tempDirs.push(dir);
  return dir;
}

afterEach(() => {
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop()!;
    rmSync(dir, { recursive: true, force: true });
  }
});

describe('jobStore', () => {
  it('enqueues with priority ordering (evaluate_custom_role ahead of generate_role_ideas) and deduplicates active jobs', () => {
    const dir = makeTempDir();
    const store = openJobStore(getJobsDbPath(dir));
    try {
      const gen1 = store.enqueueGenerateRoleIdeas({
        cardIds: ['base-002', 'base-001'],
        ideasPerCard: 6,
      });
      expect(gen1.deduplicated).toBe(false);
      expect(gen1.job.status).toBe('queued');

      // Same card set in different order deduplicates while active
      const genDup = store.enqueueGenerateRoleIdeas({
        cardIds: ['base-001', 'base-002'],
        ideasPerCard: 6,
      });
      expect(genDup.deduplicated).toBe(true);
      expect(genDup.job.id).toBe(gen1.job.id);

      // Fast custom eval jumps ahead of queued batch idea gen
      const eval1 = store.enqueueEvaluateCustomRole({
        cardId: 'base-010',
        customText: 'the chief hallway inspector',
      });
      expect(eval1.deduplicated).toBe(false);

      const evalDup = store.enqueueEvaluateCustomRole({
        cardId: 'base-010',
        customText: '  THE CHIEF HALLWAY INSPECTOR ',
      });
      expect(evalDup.deduplicated).toBe(true);
      expect(evalDup.job.id).toBe(eval1.job.id);

      const claimed1 = store.claimNextJob(process.pid);
      expect(claimed1?.id).toBe(eval1.job.id);
      expect(claimed1?.status).toBe('running');

      const claimed2 = store.claimNextJob(process.pid);
      expect(claimed2?.id).toBe(gen1.job.id);
      expect(claimed2?.status).toBe('running');

      expect(store.claimNextJob(process.pid)).toBeNull();
    } finally {
      store.close();
    }
  });

  it('persists progress, completion results, cancellation, and worker heartbeats across reopen', () => {
    const dir = makeTempDir();
    const dbPath = getJobsDbPath(dir);
    const store1 = openJobStore(dbPath);
    let evalId = '';
    let cancelId = '';

    try {
      const e = store1.enqueueEvaluateCustomRole({
        cardId: 'base-042',
        customText: 'a suspiciously calm minotaur',
      });
      evalId = e.job.id;
      const c = store1.enqueueGenerateRoleIdeas({ cardIds: ['base-042'], ideasPerCard: 4 });
      cancelId = c.job.id;

      store1.upsertWorkerHeartbeat(process.pid, new Date().toISOString(), evalId);
      const claimed = store1.claimNextJob(process.pid);
      expect(claimed?.id).toBe(evalId);

      store1.updateJobProgress(evalId, {
        phase: 'scoring',
        phaseLabel: 'Scoring across 5 models…',
        completedUnits: 1,
        totalUnits: 2,
      });

      store1.completeJob(evalId, {
        cardId: 'base-042',
        elapsedMs: 1234,
        optionCountOnCard: 7,
        formatted: {
          flatName: 'a suspiciously calm minotaur',
          printName: 'a suspiciously calm\nminotaur',
          minClearanceMm: 1.8,
          lineCount: 2,
          preservedExplicitLineBreaks: false,
        },
        savedOption: {
          optionNumber: 7,
          isOriginal: false,
          isUserCustom: true,
          flatName: 'a suspiciously calm minotaur',
          printName: 'a suspiciously calm\nminotaur',
          minClearanceMm: 1.8,
          composite100: 78.4,
          deltaVsOriginal100: 9.2,
          meanPunch10: 8.1,
          meanAppeal10: 7.9,
          raw10: { grok: 8.0, fable: 8.2, astra: 7.8, carbon: 7.9, decision2: 8.1 },
          notes: { grok: 'Crisp.' },
        },
      });

      const cancelled = store1.cancelJob(cancelId);
      expect(cancelled?.status).toBe('cancelled');
      expect(store1.isJobCancelled(cancelId)).toBe(true);
    } finally {
      store1.close();
    }

    // Reopen fresh connection (simulating Vite SSR restart)
    const store2 = openJobStore(dbPath);
    try {
      const done = store2.getJob(evalId);
      expect(done?.status).toBe('succeeded');
      expect(
        done?.kind === 'evaluate_custom_role' ? done.result?.savedOption.optionNumber : null,
      ).toBe(7);
      const cancelled = store2.getJob(cancelId);
      expect(cancelled?.status).toBe('cancelled');
      const ws = store2.getWorkerStatus();
      expect(ws.alive).toBe(true);
      expect(ws.pid).toBe(process.pid);
    } finally {
      store2.close();
    }
  });

  it('recovers orphaned running jobs by promoting disk-succeeded runs and failing dead incomplete ones', () => {
    const dir = makeTempDir();
    const store = openJobStore(getJobsDbPath(dir));
    try {
      const doneGen = store.enqueueGenerateRoleIdeas({ cardIds: ['base-001'], ideasPerCard: 6 });
      const deadEval = store.enqueueEvaluateCustomRole({
        cardId: 'base-002',
        customText: 'half finished role',
      });

      // Claim both with a guaranteed non-existent PID
      const deadPid = 999_999;
      store.claimNextJob(deadPid);
      store.claimNextJob(deadPid);

      const artifactsDir = getJobArtifactsDir(dir);
      mkdirSync(artifactsDir, { recursive: true });
      writeFileSync(
        path.join(artifactsDir, `${doneGen.job.id}-status.json`),
        JSON.stringify({
          jobId: doneGen.job.id,
          state: 'succeeded',
          cardsUpdated: 1,
          ideasAddedTotal: 6,
          addedByCard: { 'base-001': 6 },
          elapsedMs: 4200,
          phaseLabel: 'Added 6 new ideas across 1 queued card.',
        }),
        'utf8',
      );

      const recovered = store.reconcileOrphanedJobs({ jobStatusDir: artifactsDir });
      expect(recovered).toBe(2);

      const genAfter = store.getJob(doneGen.job.id);
      expect(genAfter?.status).toBe('succeeded');
      expect(
        genAfter?.kind === 'generate_role_ideas' ? genAfter.result?.ideasAddedTotal : null,
      ).toBe(6);

      const evalAfter = store.getJob(deadEval.job.id);
      expect(evalAfter?.status).toBe('failed');
      expect(evalAfter?.error).toContain('Background worker stopped');
    } finally {
      store.close();
    }
  });

  it('survives a closed stdout pipe (EPIPE) without crashing and logs to lllab-worker.log', async () => {
    const dir = makeTempDir();
    const lllabRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../..');
    const workerScript = path.join(lllabRoot, 'scripts', 'job-worker.ts');
    const tsxCandidates = [
      path.resolve(lllabRoot, '../../node_modules/.bin/tsx'),
      path.join(lllabRoot, 'node_modules/.bin/tsx'),
    ];
    const tsxBin = tsxCandidates.find((p) => existsSync(p)) ?? 'tsx';

    const exitCode = await new Promise<number | null>((resolve, reject) => {
      const child = spawn(tsxBin, [workerScript, '--once'], {
        cwd: lllabRoot,
        stdio: ['ignore', 'pipe', 'pipe'],
        env: {
          ...process.env,
          LLLAB_DATA_DIR: dir,
        },
      });
      // Immediately break stdout/stderr pipes to simulate parent task/terminal disconnect
      child.stdout.destroy();
      child.stderr.destroy();
      child.on('error', reject);
      child.on('close', (code) => resolve(code));
    });

    expect(exitCode).toBe(0);
    const logContent = readFileSync(path.join(dir, 'lllab-worker.log'), 'utf8');
    expect(logContent).toContain('LLLab job worker started');
    expect(logContent).toContain('LLLab job worker stopped cleanly.');
  }, 15_000);
});
