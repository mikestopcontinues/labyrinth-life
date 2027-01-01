import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ConfigAxes, PriorityRequest } from '~/lib/domain/schemas';

const fetchPriorityRequestsMock = vi.fn();
const submitSingleMock = vi.fn();
const submitBatchMock = vi.fn();

vi.mock('~/lib/client/api', () => ({
  fetchPriorityRequests: (...args: unknown[]) => fetchPriorityRequestsMock(...args),
  submitPriorityTargetRequest: (...args: unknown[]) => submitSingleMock(...args),
  submitPriorityTargetRequests: (...args: unknown[]) => submitBatchMock(...args),
}));

import { MAX_PENDING_PRIORITY, usePriorityGpuQueue } from './priorityQueue.svelte';

const UNMEASURED_V13_AXES: ConfigAxes = {
  board: 'pm18',
  hazard_move: 'ricochet',
  fresh_hex: 'once-per-turn',
  goal_swap: 'draw2-pick1',
  sanctuary_slot: 'none',
  sanctuary_mode: 'none',
  luck: 'draw2-keep3',
  philosophy_mode: 'discard-blind-top',
  command: 'hijack3',
  stealth_mode: 'local-teleport',
  charm_mode: 'peek-and-swap',
  chapters_mode: 'off',
  side_hustle_mode: 'off',
  greed_reinvention: 'on',
  rules_weight: 7,
};

function mockCellKey(players: number, target: number): string {
  return `pm18|play-then-move|${players}|${target}`;
}

describe('usePriorityGpuQueue (Svelte 5 Runes)', () => {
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

  it('tracks authoritative Rust cellKey returned from server RPC', async () => {
    const expectedKey = mockCellKey(2, 30);
    submitSingleMock.mockImplementation(
      (input: { axes: ConfigAxes; players: number; target: number }) =>
        Promise.resolve({
          request: {
            id: 'req-1',
            axes: input.axes,
            players: input.players,
            target: input.target,
            minGames: 16,
            requestedAt: '2026-12-23T00:00:00Z',
            cellKey: mockCellKey(input.players, input.target),
          } satisfies PriorityRequest,
          deduplicated: false,
          pendingCount: 1,
        }),
    );

    let queue!: ReturnType<typeof usePriorityGpuQueue>;
    const stop = $effect.root(() => {
      queue = usePriorityGpuQueue(() => ({ ready: true, genAt: 't1' }));
    });

    try {
      flushSync();
      await queue.requestGpuTest(UNMEASURED_V13_AXES, 2, 30, expectedKey);
      flushSync();

      expect(submitSingleMock).toHaveBeenCalledTimes(1);
      expect(queue.pendingPriorityKeys.has(expectedKey)).toBe(true);
      expect(queue.queueError).toBeNull();
    } finally {
      stop();
    }
  });

  it('tracks concurrent rapid clicks independently and surfaces errors cleanly', async () => {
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
                  cellKey: mockCellKey(input.players, input.target),
                },
                deduplicated: false,
                pendingCount: 1,
              });
            }
          });
        }),
    );

    let queue!: ReturnType<typeof usePriorityGpuQueue>;
    const stop = $effect.root(() => {
      queue = usePriorityGpuQueue(() => ({ ready: true, genAt: 't1' }));
    });

    try {
      flushSync();
      const k2 = mockCellKey(2, 30);
      const k3 = mockCellKey(3, 24);
      const p2 = queue.requestGpuTest(UNMEASURED_V13_AXES, 2, 30, k2);
      const p3 = queue.requestGpuTest(UNMEASURED_V13_AXES, 3, 24, k3);
      flushSync();

      expect(queue.requestingCellKeys.has(k2)).toBe(true);
      expect(queue.requestingCellKeys.has(k3)).toBe(true);

      for (const r of resolvers) r();
      await Promise.all([p2, p3]);
      flushSync();

      expect(queue.requestingCellKeys.size).toBe(0);
      expect(queue.pendingPriorityKeys.has(k2)).toBe(true);
      expect(queue.pendingPriorityKeys.has(k3)).toBe(false);
      expect(queue.queueError).toBe('Disk full');
    } finally {
      stop();
    }
  });

  it('queues batch targets in a single RPC and caps local state to MAX_PENDING_PRIORITY', async () => {
    let resolveStalePoll!: (reqs: PriorityRequest[]) => void;
    fetchPriorityRequestsMock.mockImplementationOnce(
      () =>
        new Promise<PriorityRequest[]>((resolve) => {
          resolveStalePoll = resolve;
        }),
    );

    submitSingleMock.mockImplementation(
      (input: { axes: ConfigAxes; players: number; target: number }) =>
        Promise.resolve({
          request: {
            id: `req-${input.players}-${input.target}`,
            axes: input.axes,
            players: input.players,
            target: input.target,
            minGames: 16,
            requestedAt: '2026-12-28T00:00:00Z',
            cellKey: mockCellKey(input.players, input.target),
          } satisfies PriorityRequest,
          deduplicated: false,
          pendingCount: 1,
        }),
    );

    submitBatchMock.mockImplementation(
      (inputs: Array<{ axes: ConfigAxes; players: number; target: number }>) =>
        Promise.resolve({
          requests: inputs.map((inp) => ({
            id: `req-${inp.players}-${inp.target}`,
            axes: inp.axes,
            players: inp.players,
            target: inp.target,
            minGames: 16,
            requestedAt: '2026-12-28T00:00:00Z',
            cellKey: mockCellKey(inp.players, inp.target),
          })),
          addedCount: inputs.length,
          deduplicatedCount: 0,
          pendingCount: Math.min(MAX_PENDING_PRIORITY, inputs.length),
        }),
    );

    let queue!: ReturnType<typeof usePriorityGpuQueue>;
    const stop = $effect.root(() => {
      queue = usePriorityGpuQueue(() => ({ ready: true, genAt: 't1' }));
    });

    try {
      flushSync();
      const key2 = mockCellKey(2, 30);
      await queue.requestGpuTest(UNMEASURED_V13_AXES, 2, 30, key2);
      resolveStalePoll([]);
      await Promise.resolve();
      await Promise.resolve();
      flushSync();
      expect(queue.pendingPriorityKeys.has(key2)).toBe(true);

      await queue.requestGpuTestsBatch(
        UNMEASURED_V13_AXES,
        Array.from({ length: 20 }, (_, i) => ({
          players: 4,
          target: 10 + i,
          cellKey: mockCellKey(4, 10 + i),
        })),
      );
      await queue.requestGpuTestsBatch(
        UNMEASURED_V13_AXES,
        Array.from({ length: 6 }, (_, i) => ({
          players: 4,
          target: 30 + i,
          cellKey: mockCellKey(4, 30 + i),
        })),
      );
      flushSync();
      expect(queue.pendingRequests).toHaveLength(MAX_PENDING_PRIORITY);
      expect(queue.pendingRequests[0]?.target).toBe(12);
      expect(queue.pendingRequests[MAX_PENDING_PRIORITY - 1]?.target).toBe(35);
    } finally {
      stop();
    }
  });

  it('handles ready=false, overlapping polls, interval cleanup, empty batch, and deduplication', async () => {
    const intervals: { readonly cb: () => void; readonly id: number }[] = [];
    const clearIntervalSpy = vi.fn();
    vi.stubGlobal('window', {
      setInterval: vi.fn((cb: () => void) => {
        const id = intervals.length + 1;
        intervals.push({ cb, id });
        return id;
      }),
      clearInterval: clearIntervalSpy,
    });

    let resolvePoll1!: (reqs: unknown) => void;
    let resolvePoll2!: (reqs: unknown) => void;
    fetchPriorityRequestsMock
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            resolvePoll1 = resolve;
          }),
      )
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            resolvePoll2 = resolve;
          }),
      )
      .mockResolvedValueOnce('not-an-array')
      .mockRejectedValueOnce(new Error('transient offline'));

    let trigger = $state.raw<{ readonly ready: boolean; readonly genAt: string | null }>({
      ready: false,
      genAt: null,
    });
    let queue!: ReturnType<typeof usePriorityGpuQueue>;
    const stop = $effect.root(() => {
      queue = usePriorityGpuQueue(() => trigger);
    });

    try {
      flushSync();
      expect(fetchPriorityRequestsMock).not.toHaveBeenCalled();

      trigger = { ready: true, genAt: 'g1' };
      flushSync();
      trigger = { ready: true, genAt: 'g2' };
      flushSync();
      expect(fetchPriorityRequestsMock).toHaveBeenCalledTimes(2);

      resolvePoll2([
        {
          id: 'srv-1',
          axes: UNMEASURED_V13_AXES,
          players: 4,
          target: 22,
          minGames: 16,
          requestedAt: '2026-12-28T00:00:00Z',
          cellKey: mockCellKey(4, 22),
        },
      ]);
      await Promise.resolve();
      await Promise.resolve();
      flushSync();
      expect(queue.pendingRequests).toHaveLength(1);
      expect(intervals).toHaveLength(1);

      resolvePoll1([]);
      await Promise.resolve();
      await Promise.resolve();
      flushSync();
      expect(queue.pendingRequests).toHaveLength(1);

      vi.stubGlobal('document', { hidden: true });
      intervals[0]!.cb();
      expect(fetchPriorityRequestsMock).toHaveBeenCalledTimes(2);

      vi.stubGlobal('document', { hidden: false });
      intervals[0]!.cb();
      await Promise.resolve();
      await Promise.resolve();
      intervals[0]!.cb();
      await Promise.resolve();
      await Promise.resolve();
      expect(fetchPriorityRequestsMock).toHaveBeenCalledTimes(4);

      await queue.requestGpuTestsBatch(UNMEASURED_V13_AXES, []);
      expect(submitBatchMock).not.toHaveBeenCalled();

      submitSingleMock.mockRejectedValueOnce(new Error('   '));
      await queue.requestGpuTest(UNMEASURED_V13_AXES, 2, 24);
      expect(queue.queueError).toBe('Could not queue GPU test. Please try again.');

      submitBatchMock.mockRejectedValueOnce('network dropped');
      await queue.requestGpuTestsBatch(UNMEASURED_V13_AXES, [{ players: 3, target: 20 }]);
      expect(queue.queueError).toBe('Could not queue GPU test. Please try again.');
    } finally {
      stop();
    }
    expect(clearIntervalSpy).toHaveBeenCalledWith(1);
  });
});
