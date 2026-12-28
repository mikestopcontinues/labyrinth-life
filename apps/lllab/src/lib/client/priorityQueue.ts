import { createEffect, createMemo, createSignal } from 'solid-js';
import type { ConfigAxes, PriorityRequest } from '~/lib/domain/schemas';
import {
  canonicalizeAxesForPriorityQueue,
  semanticPriorityCellKey,
} from '~/lib/domain/targetOverrides';
import {
  fetchPriorityRequests,
  submitPriorityTargetRequest,
  submitPriorityTargetRequests,
} from '~/lib/client/api';

const PENDING_POLL_INTERVAL_MS = 5000;
export const MAX_PENDING_PRIORITY = 24;

export interface PriorityGpuTargetCell {
  readonly players: number;
  readonly target: number;
}

export interface PriorityGpuQueueHandle {
  readonly pendingRequests: () => readonly PriorityRequest[];
  readonly pendingPriorityKeys: () => ReadonlySet<string>;
  readonly requestingCellKeys: () => ReadonlySet<string>;
  readonly queueError: () => string | null;
  readonly requestGpuTest: (axes: ConfigAxes, players: number, target: number) => Promise<void>;
  readonly requestGpuTestsBatch: (
    axes: ConfigAxes,
    cells: readonly PriorityGpuTargetCell[],
  ) => Promise<void>;
}

function formatQueueError(err: unknown): string {
  if (err instanceof Error && err.message.trim().length > 0) {
    return err.message;
  }
  return 'Could not queue GPU test. Please try again.';
}

function capPendingRequests(reqs: readonly PriorityRequest[]): readonly PriorityRequest[] {
  return reqs.length > MAX_PENDING_PRIORITY ? reqs.slice(reqs.length - MAX_PENDING_PRIORITY) : reqs;
}

function mergePendingRequests(
  prev: readonly PriorityRequest[],
  incoming: readonly PriorityRequest[],
): readonly PriorityRequest[] {
  const incomingKeys = new Set(
    incoming.map((r) => semanticPriorityCellKey(r.axes, r.players, r.target)),
  );
  const merged = [
    ...prev.filter((r) => !incomingKeys.has(semanticPriorityCellKey(r.axes, r.players, r.target))),
    ...incoming,
  ];
  return capPendingRequests(merged);
}

/**
 * Shared client controller for on-demand "Test on GPU (16g)" priority requests.
 * Canonicalizes `ConfigAxes` to zero-`undefined` JSON before invoking server functions,
 * supports concurrent single and batch requests, ignores stale polls started before the latest
 * mutation epoch, caps local optimistic state to `MAX_PENDING_PRIORITY` matching `lablife-labd`,
 * surfaces errors instead of swallowing them, and polls lightly while queued requests wait.
 */
export function usePriorityGpuQueue(
  getSyncTrigger: () => { readonly ready: boolean; readonly genAt: string | null },
): PriorityGpuQueueHandle {
  const [priorityRequests, setPriorityRequests] = createSignal<readonly PriorityRequest[]>([]);
  const [requestingCellKeys, setRequestingCellKeys] = createSignal<ReadonlySet<string>>(new Set());
  const [queueError, setQueueError] = createSignal<string | null>(null);
  let mutationEpoch = 0;
  let pollSeq = 0;

  const syncFromServer = () => {
    if (typeof window === 'undefined') return;
    const startEpoch = mutationEpoch;
    const seq = ++pollSeq;
    void fetchPriorityRequests()
      .then((reqs) => {
        if (mutationEpoch !== startEpoch || seq !== pollSeq) return;
        if (Array.isArray(reqs)) setPriorityRequests(capPendingRequests(reqs));
      })
      .catch(() => {});
  };

  createEffect(
    () => getSyncTrigger(),
    ({ ready }) => {
      if (!ready) return;
      syncFromServer();
    },
  );

  // Lightly poll priority-requests.json while there are pending entries so fulfilled items clear promptly.
  createEffect(
    () => priorityRequests().length > 0,
    (hasPending) => {
      if (!hasPending || typeof window === 'undefined') return undefined;
      const timer = window.setInterval(() => {
        if (!document.hidden) syncFromServer();
      }, PENDING_POLL_INTERVAL_MS);
      return () => window.clearInterval(timer);
    },
  );

  const pendingPriorityKeys = createMemo<ReadonlySet<string>>(() => {
    const out = new Set<string>();
    for (const r of priorityRequests()) {
      out.add(semanticPriorityCellKey(r.axes, r.players, r.target));
    }
    return out;
  });

  function addRequestingKeys(keys: readonly string[]) {
    setRequestingCellKeys((prev) => {
      const next = new Set(prev);
      for (const k of keys) next.add(k);
      return next;
    });
  }

  function removeRequestingKeys(keys: readonly string[]) {
    setRequestingCellKeys((prev) => {
      const next = new Set(prev);
      for (const k of keys) next.delete(k);
      return next;
    });
  }

  async function requestGpuTest(axes: ConfigAxes, players: number, target: number): Promise<void> {
    const cleanAxes = canonicalizeAxesForPriorityQueue(axes);
    const cellKey = semanticPriorityCellKey(cleanAxes, players, target);
    mutationEpoch += 1;
    setQueueError(null);
    addRequestingKeys([cellKey]);
    try {
      const res = await submitPriorityTargetRequest({
        axes: cleanAxes,
        players,
        target,
        minGames: 16,
      });
      mutationEpoch += 1;
      setPriorityRequests((prev) => mergePendingRequests(prev, [res.request]));
    } catch (err) {
      setQueueError(formatQueueError(err));
    } finally {
      removeRequestingKeys([cellKey]);
    }
  }

  async function requestGpuTestsBatch(
    axes: ConfigAxes,
    cells: readonly PriorityGpuTargetCell[],
  ): Promise<void> {
    if (cells.length === 0) return;
    const cleanAxes = canonicalizeAxesForPriorityQueue(axes);
    const cellKeys = cells.map((c) => semanticPriorityCellKey(cleanAxes, c.players, c.target));
    mutationEpoch += 1;
    setQueueError(null);
    addRequestingKeys(cellKeys);
    try {
      const res = await submitPriorityTargetRequests(
        cells.map((c) => ({
          axes: cleanAxes,
          players: c.players,
          target: c.target,
          minGames: 16,
        })),
      );
      mutationEpoch += 1;
      setPriorityRequests((prev) => mergePendingRequests(prev, res.requests));
    } catch (err) {
      setQueueError(formatQueueError(err));
    } finally {
      removeRequestingKeys(cellKeys);
    }
  }

  return {
    pendingRequests: priorityRequests,
    pendingPriorityKeys,
    requestingCellKeys,
    queueError,
    requestGpuTest,
    requestGpuTestsBatch,
  };
}
