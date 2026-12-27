#!/usr/bin/env -S npx tsx

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import * as v from 'valibot';
import {
  DEFAULT_POOLED_582_STATS,
  parseAll120Audit,
  parseWritersRoomPayload,
  type PooledModelStats,
  writeJsonAtomically,
} from '../customRoleEvaluator';
import {
  type QueuedGenRequest,
  QueuedGenRequestSchema,
  type QueuedGenStatus,
  QueuedGenStatusSchema,
  refreshWorkingBaselineAuditTopIdeas,
  runQueuedRoleIdeaGeneration,
} from '../queuedRoleGenerator';

function resolveDataDir(): string {
  const configured = process.env.LABLIFE_DATA_DIR?.trim() || process.env.LLLAB_DATA_DIR?.trim();
  return configured
    ? path.resolve(configured)
    : path.join(os.homedir(), '.local', 'share', 'lablife');
}

const DEFAULT_DROP_DIR = path.join(resolveDataDir(), 'audience');

function readArg(flag: string): string | undefined {
  const idx = process.argv.indexOf(flag);
  if (idx >= 0 && idx + 1 < process.argv.length) {
    return process.argv[idx + 1];
  }
  return undefined;
}

const ModelStatPairSchema = v.object({
  mean10: v.number(),
  sd10: v.number(),
});

const PooledStatsEnvelopeSchema = v.looseObject({
  pooledModelCalibrationStats: v.optional(
    v.object({
      grok: ModelStatPairSchema,
      fable: ModelStatPairSchema,
      astra: ModelStatPairSchema,
      carbon: ModelStatPairSchema,
      decision2: ModelStatPairSchema,
    }),
  ),
});

const UnknownRecordSchema = v.record(v.string(), v.unknown());

function readPooledStatsFromAudit(rawAuditText: string): PooledModelStats {
  try {
    const parsed = v.safeParse(PooledStatsEnvelopeSchema, JSON.parse(rawAuditText));
    if (parsed.success && parsed.output.pooledModelCalibrationStats) {
      return parsed.output.pooledModelCalibrationStats;
    }
  } catch {
    // Fall back to default pooled stats
  }
  return DEFAULT_POOLED_582_STATS;
}

function isStatusCancelledOnDisk(statusPath: string | undefined, jobId: string): boolean {
  if (!statusPath || !fs.existsSync(statusPath)) return false;
  try {
    const parsed = v.safeParse(
      QueuedGenStatusSchema,
      JSON.parse(fs.readFileSync(statusPath, 'utf8')),
    );
    return parsed.success && parsed.output.jobId === jobId && parsed.output.state === 'cancelled';
  } catch {
    return false;
  }
}

async function main(): Promise<void> {
  const startedAtMs = Date.now();
  const startedAtIso = new Date(startedAtMs).toISOString();
  const rootDir = path.resolve(import.meta.dirname, '../../../..');

  const requestPath = readArg('--request');
  const statusPath = readArg('--status');
  const cardsCsv = readArg('--cards');
  const perCardArg = readArg('--per-card');
  const dryRun = process.argv.includes('--dry-run');

  let request: QueuedGenRequest;
  if (requestPath) {
    const rawReq: unknown = JSON.parse(fs.readFileSync(requestPath, 'utf8'));
    request = v.parse(QueuedGenRequestSchema, rawReq);
  } else if (cardsCsv) {
    const cardIds = cardsCsv
      .split(',')
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    request = v.parse(QueuedGenRequestSchema, {
      jobId: `cli-${String(startedAtMs)}`,
      cardIds,
      ideasPerCard: perCardArg ? Number(perCardArg) : 6,
    });
  } else {
    throw new Error('Provide either --request <request.json> or --cards base-001,base-002.');
  }

  let cancelled = false;
  const writeStatus = (next: QueuedGenStatus): void => {
    if (!statusPath || cancelled) return;
    if (isStatusCancelledOnDisk(statusPath, request.jobId)) {
      cancelled = true;
      return;
    }
    fs.mkdirSync(path.dirname(statusPath), { recursive: true });
    writeJsonAtomically(statusPath, next);
  };

  process.on('SIGTERM', () => {
    cancelled = true;
    if (statusPath && !isStatusCancelledOnDisk(statusPath, request.jobId)) {
      writeJsonAtomically(statusPath, {
        jobId: request.jobId,
        state: 'cancelled',
        pid: process.pid,
        startedAt: startedAtIso,
        updatedAt: new Date().toISOString(),
        finishedAt: new Date().toISOString(),
        cardIds: request.cardIds,
        ideasPerCardTarget: request.ideasPerCard ?? 6,
        phase: 'done',
        phaseLabel: 'Generation cancelled.',
        completedUnits: 0,
        totalUnits: 1,
        elapsedMs: Date.now() - startedAtMs,
      } satisfies QueuedGenStatus);
    }
    process.exit(0);
  });

  const dropWrDefault = path.join(DEFAULT_DROP_DIR, 'role-writers-room-32.json');
  const repoWrDefault = path.join(rootDir, 'data/audience/role-writers-room-32.json');
  const primaryWrPath =
    readArg('--wr-path') ?? (fs.existsSync(dropWrDefault) ? dropWrDefault : repoWrDefault);
  const mirrorWrPath =
    readArg('--also-write-path') ??
    (primaryWrPath === dropWrDefault ? repoWrDefault : dropWrDefault);

  const dropAuditDefault = path.join(DEFAULT_DROP_DIR, 'all-120-roles-deck-audit.json');
  const repoAuditDefault = path.join(rootDir, 'data/audience/all-120-roles-deck-audit.json');
  const auditPath =
    readArg('--audit-path') ??
    (fs.existsSync(dropAuditDefault) ? dropAuditDefault : repoAuditDefault);

  writeStatus({
    jobId: request.jobId,
    state: 'running',
    pid: process.pid,
    startedAt: startedAtIso,
    updatedAt: new Date().toISOString(),
    cardIds: request.cardIds,
    ideasPerCardTarget: request.ideasPerCard ?? 6,
    phase: 'starting',
    phaseLabel: `Preparing Writers’ Room brief for ${String(request.cardIds.length)} queued card${request.cardIds.length === 1 ? '' : 's'}…`,
    completedUnits: 0,
    totalUnits: 10,
  });

  try {
    const rawAuditText = fs.readFileSync(auditPath, 'utf8');
    const all120Audit = parseAll120Audit(rawAuditText);
    const pooledStats = readPooledStatsFromAudit(rawAuditText);
    const initialWrPayload = parseWritersRoomPayload(fs.readFileSync(primaryWrPath, 'utf8'));

    const result = await runQueuedRoleIdeaGeneration({
      request,
      wrPayload: initialWrPayload,
      all120Audit,
      pooledStats,
      onProgress: (patch) => {
        writeStatus({
          jobId: request.jobId,
          state: 'running',
          pid: process.pid,
          startedAt: startedAtIso,
          updatedAt: new Date().toISOString(),
          cardIds: request.cardIds,
          ideasPerCardTarget: request.ideasPerCard ?? 6,
          phase: patch.phase,
          phaseLabel: patch.phaseLabel,
          completedUnits: patch.completedUnits,
          totalUnits: patch.totalUnits,
        });
      },
    });

    if (cancelled || isStatusCancelledOnDisk(statusPath, request.jobId)) {
      return;
    }

    // Re-read latest WR payload right before final upsert in case a single-card custom eval completed concurrently!
    const latestWrOnDisk = parseWritersRoomPayload(fs.readFileSync(primaryWrPath, 'utf8'));
    const latestCardById = new Map(
      [...latestWrOnDisk.cards, ...(latestWrOnDisk.priorClinicCards ?? [])].map((c) => [c.id, c]),
    );

    const mergedWrCards = result.updatedPayload.cards.map((genCard) => {
      const diskCard = latestCardById.get(genCard.id);
      if (!diskCard) return genCard;
      const genFlats = new Set(
        [...genCard.options, ...(genCard.priorOptions ?? [])].map((o) =>
          o.flatName.trim().toLowerCase(),
        ),
      );
      const concurrentExtras = [...diskCard.options, ...(diskCard.priorOptions ?? [])].filter(
        (o) => !genFlats.has(o.flatName.trim().toLowerCase()),
      );
      if (concurrentExtras.length === 0) return genCard;
      let maxNum = [...genCard.options, ...(genCard.priorOptions ?? [])].reduce(
        (m, o) => Math.max(m, o.optionNumber),
        1,
      );
      const reassignedExtras = concurrentExtras.map((o) => ({
        ...o,
        optionNumber: ++maxNum,
      }));
      const opt1 = genCard.options[0]!;
      const rest = [...genCard.options.slice(1), ...reassignedExtras].toSorted(
        (a, b) => (b.composite100 ?? 0) - (a.composite100 ?? 0),
      );
      return { ...genCard, options: [opt1, ...rest] };
    });

    const finalWrPayload = {
      ...result.updatedPayload,
      cards: mergedWrCards,
    };

    if (!dryRun) {
      writeJsonAtomically(primaryWrPath, finalWrPayload);
      if (mirrorWrPath !== primaryWrPath && fs.existsSync(path.dirname(mirrorWrPath))) {
        writeJsonAtomically(mirrorWrPath, finalWrPayload);
      }

      const wbAuditPaths = [
        path.join(DEFAULT_DROP_DIR, 'working-baseline-v1-audit.json'),
        path.join(rootDir, 'data/audience/working-baseline-v1-audit.json'),
      ];
      for (const wbPath of wbAuditPaths) {
        if (fs.existsSync(wbPath)) {
          try {
            const rawWb = v.parse(UnknownRecordSchema, JSON.parse(fs.readFileSync(wbPath, 'utf8')));
            const updatedWb = refreshWorkingBaselineAuditTopIdeas(rawWb, finalWrPayload);
            writeJsonAtomically(wbPath, updatedWb);
          } catch {
            // Non-fatal if working-baseline audit file is mid-write or absent
          }
        }
      }
    }

    const elapsedMs = Date.now() - startedAtMs;
    const doneStatus: QueuedGenStatus = {
      jobId: request.jobId,
      state: 'succeeded',
      pid: process.pid,
      startedAt: startedAtIso,
      updatedAt: new Date().toISOString(),
      finishedAt: new Date().toISOString(),
      cardIds: request.cardIds,
      ideasPerCardTarget: request.ideasPerCard ?? 6,
      phase: 'done',
      phaseLabel: `Added ${String(result.ideasAddedTotal)} new ideas across ${String(result.cardsUpdated)} queued card${result.cardsUpdated === 1 ? '' : 's'}.`,
      completedUnits: 1,
      totalUnits: 1,
      cardsUpdated: result.cardsUpdated,
      ideasAddedTotal: result.ideasAddedTotal,
      addedByCard: result.addedByCard,
      elapsedMs,
    };
    writeStatus(doneStatus);

    process.stdout.write(
      `${JSON.stringify({
        ok: true,
        dryRun,
        jobId: request.jobId,
        cardsUpdated: result.cardsUpdated,
        ideasAddedTotal: result.ideasAddedTotal,
        addedByCard: result.addedByCard,
        elapsedMs,
      })}\n`,
    );
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    writeStatus({
      jobId: request.jobId,
      state: 'failed',
      pid: process.pid,
      startedAt: startedAtIso,
      updatedAt: new Date().toISOString(),
      finishedAt: new Date().toISOString(),
      cardIds: request.cardIds,
      ideasPerCardTarget: request.ideasPerCard ?? 6,
      phase: 'error',
      phaseLabel: `Generation failed: ${message.slice(0, 180)}`,
      completedUnits: 0,
      totalUnits: 1,
      elapsedMs: Date.now() - startedAtMs,
      error: message,
    });
    throw err;
  }
}

main().catch((err: unknown) => {
  const message = err instanceof Error ? err.message : String(err);
  process.stderr.write(`${JSON.stringify({ ok: false, error: message })}\n`);
  process.exitCode = 1;
});
