import type { RulesetSpec } from '@lablife/contract';
import type { AiDifficulty, GameAction, SimulationReport } from '@lablife/engine';
import {
  isAlphaZeroDifficulty,
  type AiWorkerRequest,
  type AiWorkerResponse,
  type BalanceProgress,
} from './protocol';

export type WorkerLike = {
  postMessage: (message: AiWorkerRequest) => void;
  terminate: () => void;
  addEventListener: {
    (type: 'message', listener: (event: MessageEvent<AiWorkerResponse>) => void): void;
    (type: 'error', listener: (event: ErrorEvent) => void): void;
  };
};

export type ChooseAiActionParams = {
  readonly replayJson: string;
  readonly difficulty: AiDifficulty;
  readonly rngSeed: string;
};

export type ChooseAiActionResult = {
  readonly action: GameAction;
  readonly elapsedMs: number;
  readonly hasAlphaZeroWeights: boolean;
  readonly weightLoadError?: string | null;
};

type BalanceBatchParams = {
  readonly games: number;
  readonly playerCount: number;
  readonly difficulty: AiDifficulty;
  readonly rulesetA: RulesetSpec;
  readonly rulesetB: RulesetSpec | null;
  readonly seedPrefix: string;
};

type BalanceBatchResult = {
  readonly reportA: SimulationReport;
  readonly reportB: SimulationReport | null;
  readonly elapsedMs: number;
};

type PendingRequest =
  | {
      readonly kind: 'choose-ai-action';
      readonly resolve: (value: ChooseAiActionResult) => void;
      readonly reject: (reason: unknown) => void;
      readonly cleanupAbort: () => void;
    }
  | {
      readonly kind: 'run-balance-batch';
      readonly resolve: (value: BalanceBatchResult) => void;
      readonly reject: (reason: unknown) => void;
      readonly onProgress?: (progress: BalanceProgress) => void;
      readonly cleanupAbort: () => void;
    };

const createAbortError = (message: string): DOMException => new DOMException(message, 'AbortError');

export const isAbortError = (err: unknown): boolean =>
  err instanceof DOMException && err.name === 'AbortError';

export type AiWorkerClient = {
  readonly warmUp: () => void;
  readonly chooseAiAction: (
    params: ChooseAiActionParams,
    signal?: AbortSignal,
  ) => Promise<ChooseAiActionResult>;
  readonly runBalanceBatch: (
    params: BalanceBatchParams,
    onProgress?: (progress: BalanceProgress) => void,
    signal?: AbortSignal,
  ) => Promise<BalanceBatchResult>;
  readonly dispose: () => void;
};

export const createAiWorkerClient = (createWorker: () => WorkerLike): AiWorkerClient => {
  let worker: WorkerLike | null = null;
  let nextRequestId = 1;
  let wantsWarmUp = false;
  let disposed = false;
  const pending = new Map<number, PendingRequest>();

  const rejectAllPending = (err: unknown) => {
    const entries = Array.from(pending.values());
    pending.clear();
    for (const entry of entries) {
      entry.cleanupAbort();
      entry.reject(err);
    }
  };

  const resetWorker = (reason?: unknown) => {
    if (worker) {
      worker.terminate();
      worker = null;
    }
    if (pending.size > 0) {
      rejectAllPending(reason ?? createAbortError('Worker reset'));
    }
  };

  const ensureWorker = (): WorkerLike => {
    if (worker) return worker;
    const w = createWorker();
    w.addEventListener('message', (event) => {
      const msg = event.data;
      if (msg.type === 'warm-up-ready') {
        if (!msg.hasAlphaZeroWeights && msg.weightLoadError) {
          console.warn(
            `[lablife-playtest] AlphaZero weights unavailable (${msg.weightLoadError}); falling back to heuristic search.`,
          );
        }
        return;
      }

      const entry = pending.get(msg.requestId);
      if (!entry) return;

      if (msg.type === 'balance-progress') {
        if (entry.kind === 'run-balance-batch') {
          entry.onProgress?.(msg.progress);
        }
        return;
      }

      pending.delete(msg.requestId);
      entry.cleanupAbort();

      if (msg.type === 'cancelled') {
        entry.reject(createAbortError('Worker request cancelled'));
        return;
      }
      if (msg.type === 'error') {
        entry.reject(new Error(msg.message));
        return;
      }
      if (msg.type === 'ai-action-result' && entry.kind === 'choose-ai-action') {
        entry.resolve({
          action: msg.action,
          elapsedMs: msg.elapsedMs,
          hasAlphaZeroWeights: msg.hasAlphaZeroWeights,
          weightLoadError: msg.weightLoadError ?? null,
        });
        return;
      }
      if (msg.type === 'balance-result' && entry.kind === 'run-balance-batch') {
        entry.resolve({
          reportA: msg.reportA,
          reportB: msg.reportB,
          elapsedMs: msg.elapsedMs,
        });
        return;
      }

      entry.reject(new Error(`Unexpected worker response type: ${msg.type}`));
    });

    w.addEventListener('error', (event) => {
      const msg = event.message || 'AI worker crashed unexpectedly.';
      resetWorker(new Error(msg));
    });

    worker = w;
    return w;
  };

  const warmUp = () => {
    if (disposed) return;
    wantsWarmUp = true;
    const w = ensureWorker();
    w.postMessage({ type: 'warm-up', requestId: 0 });
  };

  const chooseAiAction = (
    params: ChooseAiActionParams,
    signal?: AbortSignal,
  ): Promise<ChooseAiActionResult> => {
    if (signal?.aborted) {
      return Promise.reject(createAbortError('AI turn cancelled'));
    }

    const requestId = nextRequestId++;
    const w = ensureWorker();

    return new Promise<ChooseAiActionResult>((resolve, reject) => {
      const onAbort = () => {
        const current = pending.get(requestId);
        if (!current) return;
        pending.delete(requestId);
        current.cleanupAbort();
        current.reject(createAbortError('AI turn cancelled'));

        // Hard-cancel heavy AlphaZero MCTS in-flight so CPU frees immediately, then re-warm
        // the replacement worker so the next AI turn doesn't pay multi-MB LLNN reload latency.
        if (isAlphaZeroDifficulty(params.difficulty)) {
          resetWorker(createAbortError('AI turn cancelled'));
          if (wantsWarmUp && !disposed) {
            warmUp();
          }
        } else {
          w.postMessage({ type: 'cancel-batch', requestId });
        }
      };

      const cleanupAbort = () => {
        signal?.removeEventListener('abort', onAbort);
      };
      signal?.addEventListener('abort', onAbort, { once: true });

      pending.set(requestId, {
        kind: 'choose-ai-action',
        resolve,
        reject,
        cleanupAbort,
      });

      w.postMessage({
        type: 'choose-ai-action',
        requestId,
        replayJson: params.replayJson,
        difficulty: params.difficulty,
        rngSeed: params.rngSeed,
      });
    });
  };

  const runBalanceBatch = (
    params: BalanceBatchParams,
    onProgress?: (progress: BalanceProgress) => void,
    signal?: AbortSignal,
  ): Promise<BalanceBatchResult> => {
    if (signal?.aborted) {
      return Promise.reject(createAbortError('Balance Lab batch cancelled'));
    }

    const requestId = nextRequestId++;
    const w = ensureWorker();

    return new Promise<BalanceBatchResult>((resolve, reject) => {
      const onAbort = () => {
        const current = pending.get(requestId);
        if (!current) return;
        pending.delete(requestId);
        current.cleanupAbort();
        current.reject(createAbortError('Balance Lab batch cancelled'));

        if (isAlphaZeroDifficulty(params.difficulty)) {
          resetWorker(createAbortError('Balance Lab batch cancelled'));
        } else {
          w.postMessage({ type: 'cancel-batch', requestId });
        }
      };

      const cleanupAbort = () => {
        signal?.removeEventListener('abort', onAbort);
      };
      signal?.addEventListener('abort', onAbort, { once: true });

      pending.set(requestId, {
        kind: 'run-balance-batch',
        resolve,
        reject,
        onProgress,
        cleanupAbort,
      });

      w.postMessage({
        type: 'run-balance-batch',
        requestId,
        games: params.games,
        playerCount: params.playerCount,
        difficulty: params.difficulty,
        rulesetA: params.rulesetA,
        rulesetB: params.rulesetB,
        seedPrefix: params.seedPrefix,
      });
    });
  };

  const dispose = () => {
    disposed = true;
    wantsWarmUp = false;
    resetWorker(createAbortError('AI worker disposed'));
  };

  return { warmUp, chooseAiAction, runBalanceBatch, dispose };
};

let defaultClient: AiWorkerClient | null = null;

export const getAiWorkerClient = (): AiWorkerClient => {
  defaultClient ??= createAiWorkerClient(
    () => new Worker(new URL('./aiWorker.ts', import.meta.url), { type: 'module' }),
  );
  return defaultClient;
};
