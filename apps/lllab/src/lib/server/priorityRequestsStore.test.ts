import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import type { ConfigAxes } from '~/lib/domain/schemas';
import {
  enqueuePriorityRequest,
  enqueuePriorityRequestsBatch,
  loadPriorityRequests,
} from './priorityRequestsStore';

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

const V10_AXES: ConfigAxes = {
  board: 'open',
  turn_order: 'play-then-move',
  hazards: 'all-three',
  void_rule: 'optional-swap',
  hazard_move: 'stop',
  luck: 'top-deck-power',
  sanctuary_slot: 'none',
  sanctuary_mode: 'none',
  command: 'hijack3',
  rules_weight: 6,
  know_how_override: undefined,
  deck_exhaustion: undefined,
  move_steps: '7',
  power_use: 'optional',
  fresh_hex: 'once-per-turn',
  goal_swap: 'draw2-pick1',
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

  it('preserves v10 axes in priority-requests.json and distinguishes configs differing only on v10 axes', () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'lllab-prio-v10-'));
    dirs.push(dir);

    const batch = enqueuePriorityRequestsBatch(
      [
        { axes: V10_AXES, players: 2, target: 30, minGames: 16 },
        { axes: V10_AXES, players: 3, target: 26, minGames: 16 },
        {
          axes: { ...V10_AXES, move_steps: '5', goal_swap: 'crossroads3' },
          players: 2,
          target: 30,
          minGames: 16,
        },
      ],
      dir,
    );
    expect(batch.addedCount).toBe(3);
    expect(batch.deduplicatedCount).toBe(0);
    expect(batch.pendingCount).toBe(3);

    const loaded = loadPriorityRequests(dir);
    expect(loaded).toHaveLength(3);
    expect(loaded[0]?.axes.move_steps).toBe('7');
    expect(loaded[0]?.axes.power_use).toBe('optional');
    expect(loaded[0]?.axes.fresh_hex).toBe('once-per-turn');
    expect(loaded[0]?.axes.goal_swap).toBe('draw2-pick1');
    expect(loaded[0]?.axes.know_how_override).toBe('remove-only');
    expect(loaded[0]?.axes.deck_exhaustion).toBe('reshuffle');
    expect(loaded[2]?.axes.move_steps).toBe('5');
    expect(loaded[2]?.axes.goal_swap).toBe('crossroads3');
  });
});
