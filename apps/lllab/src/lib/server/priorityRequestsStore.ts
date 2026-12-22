import 'server-only';
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import * as v from 'valibot';
import {
  AxesSchema,
  PriorityRequestsFileSchema,
  type ConfigAxes,
  type PriorityRequest,
} from '~/lib/domain/schemas';
import { semanticPriorityCellKey } from '~/lib/domain/targetOverrides';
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

function normalizeAxesForQueue(axes: ConfigAxes): ConfigAxes {
  return {
    board: axes.board,
    turn_order: axes.turn_order,
    hazards: axes.hazards,
    void_rule: axes.void_rule,
    hazard_move: axes.hazard_move,
    luck: axes.luck,
    sanctuary_slot: axes.sanctuary_slot,
    sanctuary_mode: axes.sanctuary_mode,
    command: axes.command,
    rules_weight: axes.rules_weight,
    know_how_override: axes.know_how_override ?? '',
    deck_exhaustion: axes.deck_exhaustion ?? 'reshuffle',
  };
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

export function enqueuePriorityRequest(
  rawInput: unknown,
  dataDirOverride?: string,
): {
  readonly request: PriorityRequest;
  readonly deduplicated: boolean;
  readonly pendingCount: number;
} {
  const parsed = v.parse(EnqueuePriorityInputSchema, rawInput);
  const axes = normalizeAxesForQueue(parsed.axes);
  const targetCellKey = semanticPriorityCellKey(axes, parsed.players, parsed.target);

  const existing = [...loadPriorityRequests(dataDirOverride)];
  const existingIdx = existing.findIndex(
    (r) => semanticPriorityCellKey(r.axes, r.players, r.target) === targetCellKey,
  );

  const nowIso = new Date().toISOString();
  let request: PriorityRequest;
  let deduplicated = false;

  if (existingIdx >= 0) {
    const prev = existing[existingIdx]!;
    request = {
      ...prev,
      minGames: Math.max(prev.minGames, parsed.minGames),
      requestedAt: nowIso,
    };
    existing[existingIdx] = request;
    deduplicated = true;
  } else {
    request = {
      id: `req-${Date.now()}-${parsed.players}p-${parsed.target}`,
      axes,
      players: parsed.players,
      target: parsed.target,
      minGames: parsed.minGames,
      requestedAt: nowIso,
    };
    existing.push(request);
  }

  const trimmed =
    existing.length > MAX_PENDING_PRIORITY_REQUESTS
      ? existing.slice(existing.length - MAX_PENDING_PRIORITY_REQUESTS)
      : existing;

  const filePath = getPriorityRequestsPath(dataDirOverride);
  mkdirSync(path.dirname(filePath), { recursive: true });
  const tmpPath = `${filePath}.${process.pid}.${Date.now()}.tmp`;
  writeFileSync(tmpPath, `${JSON.stringify({ version: 1, requests: trimmed }, null, 2)}\n`, 'utf8');
  renameSync(tmpPath, filePath);

  return {
    request,
    deduplicated,
    pendingCount: trimmed.length,
  };
}
