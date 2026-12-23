import 'server-only';
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import * as v from 'valibot';
import { AxesSchema, PriorityRequestsFileSchema, type PriorityRequest } from '~/lib/domain/schemas';
import {
  canonicalizeAxesForPriorityQueue,
  semanticPriorityCellKey,
} from '~/lib/domain/targetOverrides';
import { getDataDir } from './dataRoot';

export const PRIORITY_REQUESTS_FILENAME = 'priority-requests.json';
const MAX_PENDING_PRIORITY_REQUESTS = 24;

const EnqueuePriorityInputSchema = v.object({
  axes: AxesSchema,
  players: v.pipe(v.number(), v.integer(), v.minValue(2), v.maxValue(6)),
  target: v.pipe(v.number(), v.integer(), v.minValue(3), v.maxValue(50)),
  minGames: v.optional(v.pipe(v.number(), v.integer(), v.minValue(4), v.maxValue(180)), 16),
});

export type EnqueuePriorityInput = v.InferInput<typeof EnqueuePriorityInputSchema>;

const EnqueuePriorityBatchSchema = v.pipe(
  v.array(EnqueuePriorityInputSchema),
  v.minLength(1),
  v.maxLength(MAX_PENDING_PRIORITY_REQUESTS),
);

function writePriorityRequestsFile(
  requests: readonly PriorityRequest[],
  dataDirOverride?: string,
): void {
  const filePath = getPriorityRequestsPath(dataDirOverride);
  mkdirSync(path.dirname(filePath), { recursive: true });
  const tmpPath = `${filePath}.${process.pid}.${Date.now()}.tmp`;
  writeFileSync(tmpPath, `${JSON.stringify({ version: 1, requests }, null, 2)}\n`, 'utf8');
  renameSync(tmpPath, filePath);
}

export function getPriorityRequestsPath(dataDirOverride?: string): string {
  return path.join(dataDirOverride ?? getDataDir(), PRIORITY_REQUESTS_FILENAME);
}

export function loadPriorityRequests(dataDirOverride?: string): readonly PriorityRequest[] {
  const filePath = getPriorityRequestsPath(dataDirOverride);
  if (!existsSync(filePath)) return [];
  try {
    const raw: unknown = JSON.parse(readFileSync(filePath, 'utf8'));
    const parsed = v.safeParse(PriorityRequestsFileSchema, raw);
    return parsed.success ? parsed.output.requests : [];
  } catch {
    return [];
  }
}

export function enqueuePriorityRequestsBatch(
  rawInputs: unknown,
  dataDirOverride?: string,
): {
  readonly requests: readonly PriorityRequest[];
  readonly addedCount: number;
  readonly deduplicatedCount: number;
  readonly pendingCount: number;
} {
  const parsedList = v.parse(EnqueuePriorityBatchSchema, rawInputs);
  const existing = [...loadPriorityRequests(dataDirOverride)];
  const nowMs = Date.now();
  const nowIso = new Date(nowMs).toISOString();

  const touched: PriorityRequest[] = [];
  let addedCount = 0;
  let deduplicatedCount = 0;

  for (let i = 0; i < parsedList.length; i++) {
    const parsed = parsedList[i]!;
    const axes = canonicalizeAxesForPriorityQueue(parsed.axes);
    const targetCellKey = semanticPriorityCellKey(axes, parsed.players, parsed.target);
    const existingIdx = existing.findIndex(
      (r) => semanticPriorityCellKey(r.axes, r.players, r.target) === targetCellKey,
    );

    if (existingIdx >= 0) {
      const prev = existing[existingIdx]!;
      const updated: PriorityRequest = {
        ...prev,
        axes,
        minGames: Math.max(prev.minGames, parsed.minGames),
        requestedAt: nowIso,
      };
      existing[existingIdx] = updated;
      touched.push(updated);
      deduplicatedCount++;
    } else {
      const created: PriorityRequest = {
        id: `req-${nowMs}-${i}-${parsed.players}p-${parsed.target}`,
        axes,
        players: parsed.players,
        target: parsed.target,
        minGames: parsed.minGames,
        requestedAt: nowIso,
      };
      existing.push(created);
      touched.push(created);
      addedCount++;
    }
  }

  const trimmed =
    existing.length > MAX_PENDING_PRIORITY_REQUESTS
      ? existing.slice(existing.length - MAX_PENDING_PRIORITY_REQUESTS)
      : existing;

  writePriorityRequestsFile(trimmed, dataDirOverride);

  return {
    requests: touched,
    addedCount,
    deduplicatedCount,
    pendingCount: trimmed.length,
  };
}

export function enqueuePriorityRequest(
  rawInput: unknown,
  dataDirOverride?: string,
): {
  readonly request: PriorityRequest;
  readonly deduplicated: boolean;
  readonly pendingCount: number;
} {
  const batch = enqueuePriorityRequestsBatch([rawInput], dataDirOverride);
  return {
    request: batch.requests[0]!,
    deduplicated: batch.deduplicatedCount > 0,
    pendingCount: batch.pendingCount,
  };
}
