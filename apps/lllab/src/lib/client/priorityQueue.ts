import { createEffect, createMemo, createSignal, onCleanup } from 'solid-js';
import type { ConfigAxes, PriorityRequest } from '~/lib/domain/schemas';
import {
  canonicalizeAxesForPriorityQueue,
  semanticPriorityCellKey,
} from '~/lib/domain/targetOverrides';
import {
  fetchPriorityRequests,
  submitPriorityTargetRequest,
  submitPriorityTargetRequests,
} from '~/lib/server/rpc';

const PENDING_POLL_INTERVAL_MS = 5000;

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

/**
 * Shared client controller for on-demand "Test on GPU (16g)" priority requests.
 * Canonicalizes `ConfigAxes` to zero-`undefined` JSON before invoking server functions,
 * supports concurrent single and batch requests, surfaces errors instead of swallowing them,
 * and polls lightly while queued requests are waiting for the GPU daemon to pick them up.
 */
export function usePriorityGpuQueue(
  getSyncTrigger: () => { readonly ready: boolean; readonly genAt: string | null },
): PriorityGpuQueueHandle {
  const [priorityRequests, setPriorityRequests] = createSignal<readonly PriorityRequest[]>([]);
  const [requestingCellKeys, setRequestingCellKeys] = createSignal<ReadonlySet<string>>(new Set());
  const [queueError, setQueueError] = createSignal<string | null>(null);

  const syncFromServer = () => {
    if (typeof window === 'undefined') return;
    void fetchPriorityRequests()
      .then((reqs) => {
        if (Array.isArray(reqs)) setPriorityRequests(reqs);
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
      if (!hasPending || typeof window === 'undefined') return;
      const timer = window.setInterval(() => {
        if (!document.hidden) syncFromServer();
      }, PENDING_POLL_INTERVAL_MS);
      onCleanup(() => window.clearInterval(timer));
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
    setQueueError(null);
    addRequestingKeys([cellKey]);
    try {
      const res = await submitPriorityTargetRequest({
        axes: cleanAxes,
        players,
        target,
        minGames: 16,
      });
      setPriorityRequests((prev) => [
        ...prev.filter((r) => semanticPriorityCellKey(r.axes, r.players, r.target) !== cellKey),
        res.request,
      ]);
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
      const updatedKeySet = new Set(cellKeys);
      setPriorityRequests((prev) => [
        ...prev.filter(
          (r) => !updatedKeySet.has(semanticPriorityCellKey(r.axes, r.players, r.target)),
        ),
        ...res.requests,
      ]);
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
