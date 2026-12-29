import { createEffect, createMemo, createSignal } from 'solid-js';
import type { ConfigAxes, PriorityRequest } from '~/lib/domain/schemas';
import {
  fetchPriorityRequests,
  submitPriorityTargetRequest,
  submitPriorityTargetRequests,
} from '~/lib/client/api';

const PENDING_POLL_INTERVAL_MS = 5000;
export const MAX_PENDING_PRIORITY = 24;

interface PriorityGpuTargetCell {
  readonly players: number;
  readonly target: number;
  readonly cellKey?: string;
}

export interface PriorityGpuQueueHandle {
  readonly pendingRequests: () => readonly PriorityRequest[];
  readonly pendingPriorityKeys: () => ReadonlySet<string>;
  readonly requestingCellKeys: () => ReadonlySet<string>;
  readonly queueError: () => string | null;
  readonly requestGpuTest: (
    axes: ConfigAxes,
    players: number,
    target: number,
    cellKey?: string,
  ) => Promise<void>;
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

function resolveRequestKey(req: PriorityRequest): string {
  return req.cellKey ?? `${req.id}|${req.players}p|${req.target}`;
}

function capPendingRequests(reqs: readonly PriorityRequest[]): readonly PriorityRequest[] {
  return reqs.length > MAX_PENDING_PRIORITY ? reqs.slice(reqs.length - MAX_PENDING_PRIORITY) : reqs;
}

function mergePendingRequests(
  prev: readonly PriorityRequest[],
  incoming: readonly PriorityRequest[],
): readonly PriorityRequest[] {
  const incomingKeys = new Set(incoming.map(resolveRequestKey));
  const merged = [...prev.filter((r) => !incomingKeys.has(resolveRequestKey(r))), ...incoming];
  return capPendingRequests(merged);
}

/**
 * Shared client controller for on-demand "Test on GPU (16g)" priority requests.
 * Relies on `lablife-labd` to canonicalize axes and emit authoritative Rust `semantic_cell_key`
 * identifiers on both `/api/priority` responses and `TargetCurvePoint.cellKey`, supports
 * concurrent single and batch requests, ignores stale polls started before the latest mutation
 * epoch, caps local optimistic state to `MAX_PENDING_PRIORITY`, and surfaces errors cleanly.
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
      out.add(resolveRequestKey(r));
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

  async function requestGpuTest(
    axes: ConfigAxes,
    players: number,
    target: number,
    cellKey?: string,
  ): Promise<void> {
    const trackingKey = cellKey ?? `${players}p:${target}`;
    mutationEpoch += 1;
    setQueueError(null);
    addRequestingKeys([trackingKey]);
    try {
      const res = await submitPriorityTargetRequest({
        axes,
        players,
        target,
        minGames: 16,
      });
      mutationEpoch += 1;
      setPriorityRequests((prev) => mergePendingRequests(prev, [res.request]));
    } catch (err) {
      setQueueError(formatQueueError(err));
    } finally {
      removeRequestingKeys([trackingKey]);
    }
  }

  async function requestGpuTestsBatch(
    axes: ConfigAxes,
    cells: readonly PriorityGpuTargetCell[],
  ): Promise<void> {
    if (cells.length === 0) return;
    const trackingKeys = cells.map((c) => c.cellKey ?? `${c.players}p:${c.target}`);
    mutationEpoch += 1;
    setQueueError(null);
    addRequestingKeys(trackingKeys);
    try {
      const res = await submitPriorityTargetRequests(
        cells.map((c) => ({
          axes,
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
      removeRequestingKeys(trackingKeys);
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
