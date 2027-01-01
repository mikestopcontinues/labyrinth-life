import { untrack } from 'svelte';
import {
  fetchPriorityRequests,
  submitPriorityTargetRequest,
  submitPriorityTargetRequests,
} from '~/lib/client/api';
import type { ConfigAxes, PriorityRequest } from '~/lib/domain/schemas';

const PENDING_POLL_INTERVAL_MS = 5000;
export const MAX_PENDING_PRIORITY = 24;

interface PriorityGpuTargetCell {
  readonly players: number;
  readonly target: number;
  readonly cellKey?: string;
}

export interface PriorityGpuQueueHandle {
  readonly pendingRequests: readonly PriorityRequest[];
  readonly pendingPriorityKeys: ReadonlySet<string>;
  readonly requestingCellKeys: ReadonlySet<string>;
  readonly queueError: string | null;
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
 * Svelte 5 Runes controller for on-demand "Test on GPU (16g)" priority requests.
 */
export function usePriorityGpuQueue(
  getSyncTrigger: () => { readonly ready: boolean; readonly genAt: string | null },
): PriorityGpuQueueHandle {
  let priorityRequests = $state.raw<readonly PriorityRequest[]>([]);
  let requestingCellKeys = $state.raw<ReadonlySet<string>>(new Set());
  let queueError = $state<string | null>(null);
  let mutationEpoch = 0;
  let pollSeq = 0;

  function syncFromServer(): void {
    if (typeof window === 'undefined') return;
    const startEpoch = mutationEpoch;
    const seq = ++pollSeq;
    void fetchPriorityRequests()
      .then((reqs) => {
        if (mutationEpoch !== startEpoch || seq !== pollSeq) return;
        if (Array.isArray(reqs)) priorityRequests = capPendingRequests(reqs);
      })
      .catch(() => {});
  }

  $effect(() => {
    const trigger = getSyncTrigger();
    if (!trigger.ready) return;
    untrack(() => {
      syncFromServer();
    });
  });

  $effect(() => {
    if (priorityRequests.length === 0 || typeof window === 'undefined') return undefined;
    const timer = window.setInterval(() => {
      if (!document.hidden) syncFromServer();
    }, PENDING_POLL_INTERVAL_MS);
    return () => {
      window.clearInterval(timer);
    };
  });

  const pendingPriorityKeys = $derived.by<ReadonlySet<string>>(() => {
    const out = new Set<string>();
    for (const r of priorityRequests) {
      out.add(resolveRequestKey(r));
    }
    return out;
  });

  function addRequestingKeys(keys: readonly string[]): void {
    const next = new Set(requestingCellKeys);
    for (const k of keys) next.add(k);
    requestingCellKeys = next;
  }

  function removeRequestingKeys(keys: readonly string[]): void {
    const next = new Set(requestingCellKeys);
    for (const k of keys) next.delete(k);
    requestingCellKeys = next;
  }

  async function requestGpuTest(
    axes: ConfigAxes,
    players: number,
    target: number,
    cellKey?: string,
  ): Promise<void> {
    const trackingKey = cellKey ?? `${players}p:${target}`;
    mutationEpoch += 1;
    queueError = null;
    addRequestingKeys([trackingKey]);
    try {
      const res = await submitPriorityTargetRequest({
        axes,
        players,
        target,
        minGames: 16,
      });
      mutationEpoch += 1;
      priorityRequests = mergePendingRequests(priorityRequests, [res.request]);
    } catch (err) {
      queueError = formatQueueError(err);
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
    queueError = null;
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
      priorityRequests = mergePendingRequests(priorityRequests, res.requests);
    } catch (err) {
      queueError = formatQueueError(err);
    } finally {
      removeRequestingKeys(trackingKeys);
    }
  }

  return {
    get pendingRequests() {
      return priorityRequests;
    },
    get pendingPriorityKeys() {
      return pendingPriorityKeys;
    },
    get requestingCellKeys() {
      return requestingCellKeys;
    },
    get queueError() {
      return queueError;
    },
    requestGpuTest,
    requestGpuTestsBatch,
  };
}
