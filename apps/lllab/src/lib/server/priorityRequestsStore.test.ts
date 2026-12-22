import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import type { ConfigAxes } from '~/lib/domain/schemas';
import { enqueuePriorityRequest, loadPriorityRequests } from './priorityRequestsStore';

const SAMPLE_AXES: ConfigAxes = {
  board: 'open',
  turn_order: 'choice',
  hazards: 'physical-only',
  void_rule: 'optional-swap',
  hazard_move: 'ricochet',
  luck: 'draw2-keep3',
  sanctuary_slot: 'know-how',
  sanctuary_mode: 'self-and-perim',
  command: 'canon3',
  rules_weight: 2,
};

describe('priorityRequestsStore', () => {
  const dirs: string[] = [];

  afterEach(() => {
    for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
  });

  it('writes priority-requests.json atomically and deduplicates identical (axes, p, target) cells', () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'lllab-prio-'));
    dirs.push(dir);

    expect(loadPriorityRequests(dir)).toEqual([]);

    const first = enqueuePriorityRequest(
      { axes: SAMPLE_AXES, players: 4, target: 21, minGames: 16 },
      dir,
    );
    expect(first.deduplicated).toBe(false);
    expect(first.pendingCount).toBe(1);
    expect(first.request.players).toBe(4);
    expect(first.request.target).toBe(21);

    const dup = enqueuePriorityRequest(
      { axes: SAMPLE_AXES, players: 4, target: 21, minGames: 24 },
      dir,
    );
    expect(dup.deduplicated).toBe(true);
    expect(dup.pendingCount).toBe(1);
    expect(dup.request.minGames).toBe(24);

    const second = enqueuePriorityRequest(
      { axes: SAMPLE_AXES, players: 2, target: 26, minGames: 16 },
      dir,
    );
    expect(second.deduplicated).toBe(false);
    expect(second.pendingCount).toBe(2);

    const loaded = loadPriorityRequests(dir);
    expect(loaded).toHaveLength(2);
    expect(loaded[0]?.minGames).toBe(24);
    expect(loaded[1]?.target).toBe(26);
  });
});
