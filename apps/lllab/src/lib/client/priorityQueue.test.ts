import { createRoot, flush } from 'solid-js';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ConfigAxes, PriorityRequest } from '~/lib/domain/schemas';
import { semanticPriorityCellKey } from '~/lib/domain/targetOverrides';

const fetchPriorityRequestsMock = vi.fn();
const submitSingleMock = vi.fn();
const submitBatchMock = vi.fn();

vi.mock('~/lib/client/api', () => ({
  fetchPriorityRequests: (...args: unknown[]) => fetchPriorityRequestsMock(...args),
  submitPriorityTargetRequest: (...args: unknown[]) => submitSingleMock(...args),
  submitPriorityTargetRequests: (...args: unknown[]) => submitBatchMock(...args),
}));

import { MAX_PENDING_PRIORITY, usePriorityGpuQueue } from './priorityQueue';

const UNMEASURED_V10_AXES: ConfigAxes = {
  board: 'pm18',
  turn_order: 'play-then-move',
  hazards: 'all-three',
  void_rule: 'optional-swap',
  hazard_move: 'ricochet',
  luck: 'top-deck-power',
  sanctuary_slot: 'none',
  sanctuary_mode: 'none',
  command: 'hijack3',
  rules_weight: 7,
  know_how_override: undefined,
  deck_exhaustion: undefined,
  move_steps: '5',
  power_use: 'optional',
  fresh_hex: 'exclude-turn-start',
  goal_swap: 'crossroads3',
};

describe('usePriorityGpuQueue', () => {
  beforeEach(() => {
    fetchPriorityRequestsMock.mockReset().mockResolvedValue([]);
    submitSingleMock.mockReset();
    submitBatchMock.mockReset();
    vi.stubGlobal('window', {
      setInterval: vi.fn(() => 1),
      clearInterval: vi.fn(),
    });
    vi.stubGlobal('document', { hidden: false });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('canonicalizes undefined axes fields and preserves all v10 axes before calling server RPC', async () => {
    submitSingleMock.mockImplementation(
      async (input: { axes: ConfigAxes; players: number; target: number }) => ({
        request: {
          id: 'req-1',
          axes: input.axes,
          players: input.players,
          target: input.target,
          minGames: 16,
          requestedAt: '2026-12-23T00:00:00Z',
        } satisfies PriorityRequest,
        deduplicated: false,
        pendingCount: 1,
      }),
    );

    const { queue, dispose } = createRoot((d) => ({
      queue: usePriorityGpuQueue(() => ({ ready: true, genAt: 't1' })),
      dispose: d,
    }));

    try {
      flush();
      await queue.requestGpuTest(UNMEASURED_V10_AXES, 2, 30);
      flush();

      expect(submitSingleMock).toHaveBeenCalledTimes(1);
      const sent = submitSingleMock.mock.calls[0]?.[0] as { axes: Record<string, unknown> };
      expect(Object.values(sent.axes).every((v) => v !== undefined)).toBe(true);
      expect(sent.axes['move_steps']).toBe('5');
      expect(sent.axes['power_use']).toBe('optional');
      expect(sent.axes['fresh_hex']).toBe('exclude-turn-start');
      expect(sent.axes['goal_swap']).toBe('crossroads3');
      expect(sent.axes['deck_exhaustion']).toBe('reshuffle');

      const key = semanticPriorityCellKey(UNMEASURED_V10_AXES, 2, 30);
      expect(queue.pendingPriorityKeys().has(key)).toBe(true);
      expect(queue.queueError()).toBeNull();
    } finally {
      dispose();
    }
  });

  it('tracks concurrent rapid clicks independently and surfaces errors instead of swallowing them', async () => {
    const resolvers: Array<() => void> = [];
    submitSingleMock.mockImplementation(
      (input: { axes: ConfigAxes; players: number; target: number }) =>
        new Promise((resolve, reject) => {
          resolvers.push(() => {
            if (input.players === 3) {
              reject(new Error('Disk full'));
            } else {
              resolve({
                request: {
                  id: `req-${input.players}`,
                  axes: input.axes,
                  players: input.players,
                  target: input.target,
                  minGames: 16,
                  requestedAt: '2026-12-23T00:00:00Z',
                },
                deduplicated: false,
                pendingCount: 1,
              });
            }
          });
        }),
    );

    const { queue, dispose } = createRoot((d) => ({
      queue: usePriorityGpuQueue(() => ({ ready: true, genAt: 't1' })),
      dispose: d,
    }));

    try {
      flush();
      const p2 = queue.requestGpuTest(UNMEASURED_V10_AXES, 2, 30);
      const p3 = queue.requestGpuTest(UNMEASURED_V10_AXES, 3, 24);
      flush();

      const k2 = semanticPriorityCellKey(UNMEASURED_V10_AXES, 2, 30);
      const k3 = semanticPriorityCellKey(UNMEASURED_V10_AXES, 3, 24);
      expect(queue.requestingCellKeys().has(k2)).toBe(true);
      expect(queue.requestingCellKeys().has(k3)).toBe(true);

      for (const r of resolvers) r();
      await Promise.all([p2, p3]);
      flush();

      expect(queue.requestingCellKeys().size).toBe(0);
      expect(queue.pendingPriorityKeys().has(k2)).toBe(true);
      expect(queue.pendingPriorityKeys().has(k3)).toBe(false);
      expect(queue.queueError()).toBe('Disk full');
    } finally {
      dispose();
    }
  });

  it('queues batch targets in a single RPC and marks all cells pending', async () => {
    submitBatchMock.mockImplementation(
      async (inputs: Array<{ axes: ConfigAxes; players: number; target: number }>) => ({
        requests: inputs.map((inp, idx) => ({
          id: `batch-${idx}`,
          axes: inp.axes,
          players: inp.players,
          target: inp.target,
          minGames: 16,
          requestedAt: '2026-12-23T00:00:00Z',
        })),
        addedCount: inputs.length,
        deduplicatedCount: 0,
        pendingCount: inputs.length,
      }),
    );

    const { queue, dispose } = createRoot((d) => ({
      queue: usePriorityGpuQueue(() => ({ ready: true, genAt: 't1' })),
      dispose: d,
    }));

    try {
      flush();
      await queue.requestGpuTestsBatch(UNMEASURED_V10_AXES, [
        { players: 2, target: 30 },
        { players: 3, target: 24 },
        { players: 4, target: 21 },
      ]);
      flush();

      expect(submitBatchMock).toHaveBeenCalledTimes(1);
      expect(queue.pendingPriorityKeys().size).toBe(3);
      expect(queue.queueError()).toBeNull();
    } finally {
      dispose();
    }
  });

  it('ignores stale GET /api/priority polls started before the latest mutation and caps local state to 24', async () => {
    let resolveStalePoll!: (reqs: PriorityRequest[]) => void;
    fetchPriorityRequestsMock.mockImplementationOnce(
      () =>
        new Promise<PriorityRequest[]>((resolve) => {
          resolveStalePoll = resolve;
        }),
    );

    submitSingleMock.mockImplementation(
      async (input: { axes: ConfigAxes; players: number; target: number }) => ({
        request: {
          id: `req-${input.players}-${input.target}`,
          axes: input.axes,
          players: input.players,
          target: input.target,
          minGames: 16,
          requestedAt: '2026-12-28T00:00:00Z',
        } satisfies PriorityRequest,
        deduplicated: false,
        pendingCount: 1,
      }),
    );

    const { queue, dispose } = createRoot((d) => ({
      queue: usePriorityGpuQueue(() => ({ ready: true, genAt: 't1' })),
      dispose: d,
    }));

    try {
      // Initial GET /api/priority poll starts before the mutation
      flush();
      expect(fetchPriorityRequestsMock).toHaveBeenCalledTimes(1);

      await queue.requestGpuTest(UNMEASURED_V10_AXES, 2, 30);
      flush();
      const key2 = semanticPriorityCellKey(UNMEASURED_V10_AXES, 2, 30);
      expect(queue.pendingPriorityKeys().has(key2)).toBe(true);

      // Stale poll started before mutation resolves with empty [] -> MUST be ignored!
      resolveStalePoll([]);
      await Promise.resolve();
      await Promise.resolve();
      flush();
      expect(queue.pendingPriorityKeys().has(key2)).toBe(true);

      // Queue 26 more distinct targets -> local pending list caps at MAX_PENDING_PRIORITY (24), keeping newest
      submitBatchMock.mockImplementation(
        async (inputs: Array<{ axes: ConfigAxes; players: number; target: number }>) => ({
          requests: inputs.map((inp) => ({
            id: `req-${inp.players}-${inp.target}`,
            axes: inp.axes,
            players: inp.players,
            target: inp.target,
            minGames: 16,
            requestedAt: '2026-12-28T00:00:00Z',
          })),
          addedCount: inputs.length,
          deduplicatedCount: 0,
          pendingCount: Math.min(MAX_PENDING_PRIORITY, inputs.length),
        }),
      );
      await queue.requestGpuTestsBatch(
        UNMEASURED_V10_AXES,
        Array.from({ length: 20 }, (_, i) => ({ players: 4, target: 10 + i })),
      );
      await queue.requestGpuTestsBatch(
        UNMEASURED_V10_AXES,
        Array.from({ length: 6 }, (_, i) => ({ players: 4, target: 30 + i })),
      );
      flush();
      expect(queue.pendingRequests()).toHaveLength(MAX_PENDING_PRIORITY);
      expect(queue.pendingRequests()[0]?.target).toBe(12);
      expect(queue.pendingRequests()[MAX_PENDING_PRIORITY - 1]?.target).toBe(35);
    } finally {
      dispose();
    }
  });
});
