import {
  CANONICAL_RULESET,
  GameSessionClient,
  initEngine,
  PLAYER_COLORS,
  RULESET_PRESETS,
  runSimulation,
} from '@lablife/engine';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { createAiWorkerClient, isAbortError, type WorkerLike } from './aiWorkerClient';
import { createAiWorkerHandler } from './handler';
import {
  mergeSimulationReports,
  type AiWorkerRequest,
  type AiWorkerResponse,
  type BalanceProgress,
} from './protocol';
import { createEngineReadiness } from './readiness';

beforeAll(async () => {
  await initEngine();
});

const createInProcessWorker = () => {
  const messageListeners: ((event: MessageEvent<AiWorkerResponse>) => void)[] = [];
  let terminated = false;

  const handler = createAiWorkerHandler({
    ensureEngineReady: () => initEngine(),
    hasWeights: () => false,
    chooseAction: (replayJson, difficulty, rngSeed) => {
      const session = GameSessionClient.fromReplay(replayJson);
      try {
        return session.chooseAiAction(difficulty, rngSeed, 0);
      } finally {
        session.dispose();
      }
    },
    runSimChunk: runSimulation,
    postMessage: (response) => {
      if (terminated) return;
      const evt = { data: response } as MessageEvent<AiWorkerResponse>;
      for (const listener of messageListeners) {
        listener(evt);
      }
    },
  });

  const worker: WorkerLike = {
    postMessage: (req: AiWorkerRequest) => {
      if (terminated) return;
      void handler.handleMessage(req);
    },
    terminate: () => {
      terminated = true;
    },
    addEventListener: (type, listener) => {
      if (type === 'message') {
        messageListeners.push(listener as (event: MessageEvent<AiWorkerResponse>) => void);
      }
    },
  };

  return { worker, isTerminated: () => terminated };
};

describe('playtest AI worker', () => {
  it('merges chunked SimulationReports with exact parity against unchunked stats', () => {
    const chunk1 = runSimulation({
      games: 2,
      playerCount: 2,
      difficulties: ['easy', 'easy'],
      ruleset: CANONICAL_RULESET,
      seedPrefix: 'merge-parity-c0',
    });
    const chunk2 = runSimulation({
      games: 2,
      playerCount: 2,
      difficulties: ['easy', 'easy'],
      ruleset: CANONICAL_RULESET,
      seedPrefix: 'merge-parity-c2',
    });

    const merged = mergeSimulationReports([chunk1, chunk2]);
    expect(merged.rulesetId).toBe(chunk1.rulesetId);
    expect(merged.gamesRequested).toBe(4);
    expect(merged.gamesCompleted).toBe(chunk1.gamesCompleted + chunk2.gamesCompleted);
    expect(merged.minTurns).toBe(Math.min(chunk1.minTurns, chunk2.minTurns));
    expect(merged.maxTurns).toBe(Math.max(chunk1.maxTurns, chunk2.maxTurns));
    expect(merged.deadEndsPerGame).toBeCloseTo(
      (chunk1.deadEndsPerGame + chunk2.deadEndsPerGame) / 2,
      10,
    );
    expect(merged.seatWinRates.reduce((a, b) => a + b, 0)).toBeCloseTo(
      merged.gamesCompleted > 0
        ? (merged.gamesCompleted - merged.drawGames) / merged.gamesCompleted
        : 0,
      6,
    );
  });

  it('executes chooseAiAction asynchronously via compact replayJson and returns a legal GameAction', async () => {
    const client = createAiWorkerClient(() => createInProcessWorker().worker);
    const session = GameSessionClient.create({
      seed: 'worker-turn-1',
      players: [
        { name: 'AI 1', control: 'medium', color: PLAYER_COLORS[0] },
        { name: 'AI 2', control: 'medium', color: PLAYER_COLORS[1] },
      ],
      ruleset: RULESET_PRESETS[0].spec,
    });
    try {
      const replayJson = session.toReplayJson();
      const res = await client.chooseAiAction({
        replayJson,
        difficulty: 'medium',
        rngSeed: 'worker-turn-1:0',
      });
      const legal = session.legalActions();
      expect(legal).toContainEqual(res.action);
      expect(res.elapsedMs).toBeGreaterThanOrEqual(0);
    } finally {
      session.dispose();
      client.dispose();
    }
  });

  it('streams Balance Lab progress across A & B rulesets and returns both reports', async () => {
    const client = createAiWorkerClient(() => createInProcessWorker().worker);
    const progressTicks: BalanceProgress[] = [];
    const presetA = RULESET_PRESETS[0];
    const presetB = RULESET_PRESETS[1];

    const result = await client.runBalanceBatch(
      {
        games: 4,
        playerCount: 2,
        difficulty: 'easy',
        rulesetA: presetA.spec,
        rulesetB: presetB.spec,
        seedPrefix: 'worker-lab-test',
      },
      (p) => progressTicks.push(p),
    );

    const labelA = `v13-${presetA.spec.board}-${presetA.spec.command}`;
    const labelB = `v13-${presetB.spec.board}-${presetB.spec.command}`;
    expect(result.reportA.gamesRequested).toBe(4);
    expect(result.reportB?.gamesRequested).toBe(4);
    expect(progressTicks).toEqual([
      { phase: 'A', completed: 2, total: 4, rulesetId: labelA },
      { phase: 'A', completed: 4, total: 4, rulesetId: labelA },
      { phase: 'B', completed: 2, total: 4, rulesetId: labelB },
      { phase: 'B', completed: 4, total: 4, rulesetId: labelB },
    ]);
    client.dispose();
  });

  it('cancels an in-flight Balance Lab batch via AbortSignal', async () => {
    const client = createAiWorkerClient(() => createInProcessWorker().worker);
    const controller = new AbortController();
    const seen: BalanceProgress[] = [];

    const promise = client.runBalanceBatch(
      {
        games: 6,
        playerCount: 2,
        difficulty: 'easy',
        rulesetA: RULESET_PRESETS[0].spec,
        rulesetB: RULESET_PRESETS[1].spec,
        seedPrefix: 'worker-cancel-test',
      },
      (p) => {
        seen.push(p);
        controller.abort();
      },
      controller.signal,
    );

    await expect(promise).rejects.toSatisfy((err: unknown) => isAbortError(err));
    expect(seen.length).toBe(1);
    client.dispose();
  });

  it('terminates the worker immediately when an AlphaZero turn is aborted mid-flight', async () => {
    let terminatedCount = 0;
    let posted = 0;
    const client = createAiWorkerClient(() => ({
      postMessage: () => {
        posted += 1;
      },
      terminate: () => {
        terminatedCount += 1;
      },
      addEventListener: () => {},
    }));

    const session = GameSessionClient.create({
      seed: 'worker-az-cancel',
      players: [
        { name: 'AZ 1', control: 'az-expert', color: PLAYER_COLORS[0] },
        { name: 'AZ 2', control: 'az-expert', color: PLAYER_COLORS[1] },
      ],
      ruleset: RULESET_PRESETS[0].spec,
    });
    const replayJson = session.toReplayJson();
    session.dispose();

    const controller = new AbortController();
    const promise = client.chooseAiAction(
      { replayJson, difficulty: 'az-expert', rngSeed: 'az-abort' },
      controller.signal,
    );
    expect(posted).toBe(1);

    controller.abort();
    await expect(promise).rejects.toSatisfy((err: unknown) => isAbortError(err));
    expect(terminatedCount).toBe(1);
  });

  it('ignores late cancel-batch messages for already-completed request IDs without leaking state', async () => {
    const responses: AiWorkerResponse[] = [];
    const handler = createAiWorkerHandler({
      ensureEngineReady: () => initEngine(),
      hasWeights: () => false,
      chooseAction: (replayJson, difficulty, rngSeed) => {
        const session = GameSessionClient.fromReplay(replayJson);
        try {
          return session.chooseAiAction(difficulty, rngSeed, 0);
        } finally {
          session.dispose();
        }
      },
      runSimChunk: runSimulation,
      postMessage: (response) => {
        responses.push(response);
      },
    });

    const session = GameSessionClient.create({
      seed: 'worker-late-cancel',
      players: [
        { name: 'AI 1', control: 'easy', color: PLAYER_COLORS[0] },
        { name: 'AI 2', control: 'easy', color: PLAYER_COLORS[1] },
      ],
      ruleset: RULESET_PRESETS[0].spec,
    });
    const replayJson = session.toReplayJson();
    session.dispose();

    await handler.handleMessage({
      type: 'choose-ai-action',
      requestId: 42,
      replayJson,
      difficulty: 'easy',
      rngSeed: 'late-1',
    });
    expect(responses[0]?.type).toBe('ai-action-result');

    // Late cancel for finished requestId 42 must NOT linger in cancelledIds
    await handler.handleMessage({ type: 'cancel-batch', requestId: 42 });

    // Reusing requestId 42 later must succeed rather than being falsely cancelled
    await handler.handleMessage({
      type: 'choose-ai-action',
      requestId: 42,
      replayJson,
      difficulty: 'easy',
      rngSeed: 'late-2',
    });
    expect(responses[1]?.type).toBe('ai-action-result');
  });

  it('clears cached weightsReadyPromise on transient weight-fetch failure so next attempt succeeds', async () => {
    let loaded = false;
    let weightAttempts = 0;
    const initWasm = vi.fn(() => Promise.resolve());
    const initAlphaZeroWeights = vi.fn(() => {
      weightAttempts += 1;
      if (weightAttempts === 1) {
        // Simulates initEngine swallowing an HTTP 503/offline failure and resolving with !hasAlphaZeroWeights()
        loaded = false;
        return Promise.resolve();
      }
      if (weightAttempts === 2) {
        return Promise.reject(new Error('transient network timeout'));
      }
      loaded = true;
      return Promise.resolve();
    });

    const ensureEngineReady = createEngineReadiness({
      initWasm,
      initAlphaZeroWeights,
      hasAlphaZeroWeights: () => loaded,
    });

    // Heuristic-only readiness must initialize WASM once without touching AlphaZero weights
    await ensureEngineReady(false);
    expect(initWasm).toHaveBeenCalledTimes(1);
    expect(initAlphaZeroWeights).toHaveBeenCalledTimes(0);

    // Attempt 1: resolves with !hasAlphaZeroWeights() -> cache must be cleared, NOT poisoned
    await ensureEngineReady(true);
    expect(loaded).toBe(false);
    expect(initAlphaZeroWeights).toHaveBeenCalledTimes(1);

    // Attempt 2: rejects -> error propagates and cache is cleared
    await expect(ensureEngineReady(true)).rejects.toThrow('transient network timeout');
    expect(initAlphaZeroWeights).toHaveBeenCalledTimes(2);

    // Attempt 3: succeeds -> weights loaded and cached across subsequent calls
    await ensureEngineReady(true);
    expect(loaded).toBe(true);
    expect(initAlphaZeroWeights).toHaveBeenCalledTimes(3);

    await ensureEngineReady(true);
    expect(initAlphaZeroWeights).toHaveBeenCalledTimes(3);
    expect(initWasm).toHaveBeenCalledTimes(1);
  });

  it('recovers from initial WASM failure in createEngineReadiness and handles worker errors, warmUp, pre-aborted signals, and single-ruleset batches', async () => {
    let wasmAttempts = 0;
    const ensureReady = createEngineReadiness({
      initWasm: () => {
        wasmAttempts += 1;
        if (wasmAttempts === 1) return Promise.reject(new Error('wasm load failed'));
        return Promise.resolve();
      },
      initAlphaZeroWeights: () => Promise.resolve(),
      hasAlphaZeroWeights: () => true,
    });
    await expect(ensureReady(false)).rejects.toThrow('wasm load failed');
    await expect(ensureReady(false)).resolves.toBeUndefined();
    expect(wasmAttempts).toBe(2);

    // Pre-aborted signals reject immediately without posting
    let messageListener: ((event: MessageEvent<AiWorkerResponse>) => void) | null = null;
    let errorListener: ((event: ErrorEvent) => void) | null = null;
    const posted: AiWorkerRequest[] = [];
    let terminated = 0;
    const client = createAiWorkerClient(() => ({
      postMessage: (msg) => {
        posted.push(msg);
      },
      terminate: () => {
        terminated += 1;
      },
      addEventListener: (type, listener) => {
        if (type === 'message') {
          messageListener = listener as (event: MessageEvent<AiWorkerResponse>) => void;
        } else {
          errorListener = listener as (event: ErrorEvent) => void;
        }
      },
    }));

    const warnSpy = vi.spyOn(console, 'warn').mockImplementation(() => {});
    client.warmUp();
    expect(posted[0]).toEqual({ type: 'warm-up', requestId: 0 });
    messageListener!({
      data: {
        type: 'warm-up-ready',
        requestId: 0,
        hasAlphaZeroWeights: false,
        weightLoadError: '404 Not Found from /api/models/mp.alphazero.active',
      },
    } as MessageEvent<AiWorkerResponse>);
    expect(warnSpy).toHaveBeenCalledWith(
      expect.stringContaining('/api/models/mp.alphazero.active'),
    );
    warnSpy.mockRestore();

    const preAborted = new AbortController();
    preAborted.abort();
    await expect(
      client.chooseAiAction(
        { replayJson: '{}', difficulty: 'easy', rngSeed: 's' },
        preAborted.signal,
      ),
    ).rejects.toSatisfy((err: unknown) => isAbortError(err));
    await expect(
      client.runBalanceBatch(
        {
          games: 2,
          playerCount: 2,
          difficulty: 'easy',
          rulesetA: RULESET_PRESETS[0].spec,
          rulesetB: null,
          seedPrefix: 'aborted',
        },
        undefined,
        preAborted.signal,
      ),
    ).rejects.toSatisfy((err: unknown) => isAbortError(err));

    // Worker error/cancelled/unexpected response paths + worker crash reset
    const errReq = client.chooseAiAction({ replayJson: '{}', difficulty: 'easy', rngSeed: 'e1' });
    const req1Id = posted.at(-1)!.requestId;
    messageListener!({
      data: { type: 'error', requestId: req1Id, message: 'engine exploded' },
    } as MessageEvent<AiWorkerResponse>);
    await expect(errReq).rejects.toThrow('engine exploded');

    const cancelReq = client.chooseAiAction({
      replayJson: '{}',
      difficulty: 'easy',
      rngSeed: 'e2',
    });
    const req2Id = posted.at(-1)!.requestId;
    messageListener!({
      data: { type: 'cancelled', requestId: req2Id },
    } as MessageEvent<AiWorkerResponse>);
    await expect(cancelReq).rejects.toSatisfy((err: unknown) => isAbortError(err));

    const crashReq = client.chooseAiAction({ replayJson: '{}', difficulty: 'easy', rngSeed: 'e3' });
    errorListener!({ message: 'worker crashed' } as ErrorEvent);
    await expect(crashReq).rejects.toThrow('worker crashed');
    expect(terminated).toBe(1);

    // Single-ruleset (rulesetB: null) real balance batch through in-process worker
    const singleClient = createAiWorkerClient(() => createInProcessWorker().worker);
    const singleRes = await singleClient.runBalanceBatch({
      games: 2,
      playerCount: 2,
      difficulty: 'easy',
      rulesetA: RULESET_PRESETS[0].spec,
      rulesetB: null,
      seedPrefix: 'single-rs',
    });
    expect(singleRes.reportA.gamesRequested).toBe(2);
    expect(singleRes.reportB).toBeNull();
    expect(mergeSimulationReports([], 'empty', 2).gamesRequested).toBe(0);
    expect(mergeSimulationReports([singleRes.reportA])).toBe(singleRes.reportA);
    singleClient.dispose();
  });

  it('re-warms the replacement worker after aborting an in-flight AlphaZero turn', async () => {
    const posted: AiWorkerRequest[] = [];
    let created = 0;
    let terminated = 0;
    const client = createAiWorkerClient(() => {
      created += 1;
      return {
        postMessage: (msg) => {
          posted.push(msg);
        },
        terminate: () => {
          terminated += 1;
        },
        addEventListener: () => {},
      };
    });

    client.warmUp();
    expect(created).toBe(1);
    expect(posted.filter((m) => m.type === 'warm-up')).toHaveLength(1);

    const ac = new AbortController();
    const req = client.chooseAiAction(
      { replayJson: '{}', difficulty: 'az-club', rngSeed: 'az-abort-rewarm' },
      ac.signal,
    );
    ac.abort();
    await expect(req).rejects.toSatisfy((err: unknown) => isAbortError(err));
    expect(terminated).toBe(1);
    expect(created).toBe(2);
    expect(posted.filter((m) => m.type === 'warm-up')).toHaveLength(2);

    client.dispose();
    expect(terminated).toBe(2);
  });
});
